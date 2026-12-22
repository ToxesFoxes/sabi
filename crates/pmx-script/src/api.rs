//! Функции, доступные сценариям.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use mmd_format::pmx::*;
use pmx_doc::ops::{self, List, Remap};
use pmx_doc::{assist, cleanup};
use rhai::serde::{from_dynamic, to_dynamic};
use rhai::{Array, Dynamic, Engine, EvalAltResult, INT, Map, Position, Scope};

use crate::{LISTS, Outcome, Parameter, Selection, Value};

type Failure = Box<EvalAltResult>;

struct State {
    pmx: Pmx,
    selection: Selection,
    chosen: bool,
    log: Vec<String>,
}

type Shared = Arc<Mutex<State>>;

fn fail<T>(message: impl Into<String>) -> Result<T, Failure> {
    Err(Box::new(EvalAltResult::ErrorRuntime(Dynamic::from(message.into()), Position::NONE)))
}

fn list(name: &str) -> Result<List, Failure> {
    match LISTS.iter().find(|(_, n)| *n == name) {
        Some((list, _)) => Ok(*list),
        None => fail(format!("нет списка «{name}»; есть vertices, {}", LISTS.map(|l| l.1).join(", "))),
    }
}

fn at(index: INT, count: usize, what: &str) -> Result<usize, Failure> {
    match usize::try_from(index).ok().filter(|i| *i < count) {
        Some(index) => Ok(index),
        None => fail(format!("{what}: нет объекта №{index}, всего их {count}")),
    }
}

fn point<const N: usize>(values: Array) -> Result<[f32; N], Failure> {
    let numbers: Vec<f32> = values.iter().filter_map(|v| v.as_float().or_else(|_| v.as_int().map(|i| i as f32)).ok()).collect();
    match <[f32; N]>::try_from(numbers) {
        Ok(found) => Ok(found),
        Err(_) => fail(format!("нужно {N} чисел")),
    }
}

/// Прочитать элемент списка как набор полей.
fn read(p: &Pmx, name: &str, index: INT) -> Result<Dynamic, Failure> {
    if name == "vertices" {
        return to_dynamic(&p.vertices[at(index, p.vertices.len(), name)?]);
    }
    let list = list(name)?;
    let i = at(index, list.len(p), name)?;
    match list {
        List::Textures => to_dynamic(&p.textures[i]),
        List::Materials => to_dynamic(&p.materials[i]),
        List::Bones => to_dynamic(&p.bones[i]),
        List::Morphs => to_dynamic(&p.morphs[i]),
        List::Frames => to_dynamic(&p.display_frames[i]),
        List::Bodies => to_dynamic(&p.rigid_bodies[i]),
        List::Joints => to_dynamic(&p.joints[i]),
        List::SoftBodies => to_dynamic(&p.soft_bodies[i]),
    }
}

/// Дополнить набор полей значениями образца: сценарию достаточно назвать нужные.
fn complete(value: Dynamic, sample: &Dynamic) -> Result<Dynamic, Failure> {
    let (Some(sample), true) = (sample.read_lock::<Map>(), value.is_map()) else { return Ok(value) };
    let mut given = value.cast::<Map>();
    if let Some(unknown) = given.keys().find(|k| !sample.contains_key(k.as_str())) {
        return fail(format!("нет поля «{unknown}»; есть {}", sample.keys().map(|k| k.as_str()).collect::<Vec<_>>().join(", ")));
    }
    for (key, default) in sample.iter() {
        match given.get_mut(key) {
            // Целое там, где поле дробное, — обычная запись «1» вместо «1.0».
            Some(have) => match (have.as_int(), default.is_float()) {
                (Ok(number), true) => *have = Dynamic::from_float(number as f32),
                _ if default.is_array() && have.is_array() => {
                    let float = default.read_lock::<Array>().is_some_and(|a| a.first().is_some_and(Dynamic::is_float));
                    if let (true, Some(mut items)) = (float, have.write_lock::<Array>()) {
                        for item in items.iter_mut() {
                            if let Ok(number) = item.as_int() {
                                *item = Dynamic::from_float(number as f32);
                            }
                        }
                    }
                }
                _ => {}
            },
            None => {
                given.insert(key.clone(), default.clone());
            }
        }
    }
    Ok(Dynamic::from_map(given))
}

fn write(p: &mut Pmx, name: &str, index: INT, value: Dynamic) -> Result<(), Failure> {
    let value = complete(value, &read(p, name, index)?)?;
    let i = index as usize;
    if name == "vertices" {
        p.vertices[i] = from_dynamic(&value)?;
        return Ok(());
    }
    match list(name)? {
        List::Textures => p.textures[i] = from_dynamic(&value)?,
        List::Materials => {
            // Число граней принадлежит сетке: сценарий его не портит.
            let count = p.materials[i].index_count;
            p.materials[i] = Material { index_count: count, ..from_dynamic(&value)? };
        }
        List::Bones => p.bones[i] = from_dynamic(&value)?,
        List::Morphs => p.morphs[i] = from_dynamic(&value)?,
        List::Frames => p.display_frames[i] = from_dynamic(&value)?,
        List::Bodies => p.rigid_bodies[i] = from_dynamic(&value)?,
        List::Joints => p.joints[i] = from_dynamic(&value)?,
        List::SoftBodies => p.soft_bodies[i] = from_dynamic(&value)?,
    }
    Ok(())
}

fn append(p: &mut Pmx, name: &str, value: Dynamic) -> Result<INT, Failure> {
    if name == "vertices" {
        p.vertices.push(Vertex::default());
    } else {
        match list(name)? {
            List::Materials => p.materials.push(Material::default()),
            other => {
                let end = other.len(p);
                ops::add(p, other, end, None);
            }
        }
    }
    let index = if name == "vertices" { p.vertices.len() } else { list(name)?.len(p) } as INT - 1;
    match write(p, name, index, value) {
        Ok(()) => Ok(index),
        Err(e) => {
            // Неудачная заготовка в модели не остаётся.
            match name {
                "vertices" => drop(p.vertices.pop()),
                _ => drop(ops::remove(p, list(name)?, &[index as usize])),
            }
            Err(e)
        }
    }
}

fn indices(values: Array) -> Vec<usize> {
    values.iter().filter_map(|v| v.as_int().ok()).filter_map(|v| usize::try_from(v).ok()).collect()
}

fn numbers(values: &[usize]) -> Array {
    values.iter().map(|v| Dynamic::from_int(*v as INT)).collect()
}

/// После удаления выбор едет за своими объектами.
fn follow(chosen: &mut Vec<usize>, map: &Remap) {
    *chosen = chosen.iter().filter_map(|i| map.of(*i)).collect();
}

pub(crate) fn run(
    source: &str,
    parameters: &[Parameter],
    pmx: Pmx,
    selection: Selection,
    cancel: Arc<AtomicBool>,
) -> Result<Outcome, String> {
    let shared: Shared = Arc::new(Mutex::new(State { pmx, selection, chosen: false, log: Vec::new() }));
    let mut engine = Engine::new();
    engine.set_max_expr_depths(128, 64);
    engine.on_progress(move |_| cancel.load(Ordering::Relaxed).then(|| Dynamic::from("остановлен".to_owned())));

    /// Функция сценария, которой нужен доступ к модели.
    macro_rules! function {
        ($name:literal, |$state:ident $(, $arg:ident: $kind:ty)*| $body:expr) => {{
            let shared = shared.clone();
            engine.register_fn($name, move |$($arg: $kind),*| {
                let mut guard = shared.lock().unwrap_or_else(|e| e.into_inner());
                let $state = &mut *guard;
                $body
            });
        }};
    }
    let shown = shared.clone();
    engine.on_print(move |text| shown.lock().unwrap_or_else(|e| e.into_inner()).log.push(text.to_owned()));

    function!("count", |s, name: &str| (|| -> Result<INT, Failure> {
        Ok(if name == "vertices" { s.pmx.vertices.len() } else { list(name)?.len(&s.pmx) } as INT)
    })());
    function!("get", |s, name: &str, index: INT| read(&s.pmx, name, index));
    function!("set", |s, name: &str, index: INT, value: Dynamic| write(&mut s.pmx, name, index, value));
    function!("add", |s, name: &str, value: Dynamic| append(&mut s.pmx, name, value));
    function!("remove", |s, name: &str, values: Array| (|| -> Result<(), Failure> {
        let gone = indices(values);
        if name == "vertices" {
            let (map, _) = ops::remove_vertices(&mut s.pmx, &gone);
            follow(&mut s.selection.vertices, &map);
        } else {
            let (map, _) = ops::remove(&mut s.pmx, list(name)?, &gone);
            if let Some(chosen) = s.selection.lists.get_mut(name) {
                follow(chosen, &map);
            }
        }
        Ok(())
    })());
    function!("find", |s, name: &str, wanted: &str| (|| -> Result<INT, Failure> {
        let list = list(name)?;
        let found = match list {
            List::Textures => s.pmx.textures.iter().position(|t| t == wanted),
            _ => pmx_doc::names::names(&s.pmx, list, pmx_doc::names::Language::Japanese).iter().position(|n| n == wanted),
        };
        Ok(found.map_or(-1, |i| i as INT))
    })());
    function!("info", |s| to_dynamic(&s.pmx.info));
    function!("set_info", |s, value: Dynamic| (|| -> Result<(), Failure> {
        let sample = to_dynamic(&s.pmx.info)?;
        s.pmx.info = from_dynamic(&complete(value, &sample)?)?;
        Ok(())
    })());
    function!("position", |s, index: INT| (|| -> Result<Array, Failure> {
        let i = at(index, s.pmx.vertices.len(), "vertices")?;
        Ok(s.pmx.vertices[i].position.map(Dynamic::from_float).to_vec())
    })());
    function!("set_position", |s, index: INT, place: Array| (|| -> Result<(), Failure> {
        let i = at(index, s.pmx.vertices.len(), "vertices")?;
        s.pmx.vertices[i].position = point(place)?;
        Ok(())
    })());
    function!("faces", |s, material: INT| (|| -> Result<Array, Failure> {
        let m = at(material, s.pmx.materials.len(), "materials")?;
        let range = ops::uv::material_faces(&s.pmx, m);
        Ok(s.pmx.faces[range].as_chunks::<3>().0.iter().map(|f| Dynamic::from_array(numbers(&f.map(|v| v as usize)))).collect())
    })());
    function!("set_faces", |s, material: INT, faces: Array| (|| -> Result<(), Failure> {
        let m = at(material, s.pmx.materials.len(), "materials")?;
        let mut flat = Vec::new();
        for face in faces {
            let corners = face.into_array().map(indices).unwrap_or_default();
            if corners.len() != 3 || corners.iter().any(|v| *v >= s.pmx.vertices.len()) {
                return fail("грань — это три номера имеющихся вершин");
            }
            flat.extend(corners.iter().map(|v| *v as u32));
        }
        let range = ops::uv::material_faces(&s.pmx, m);
        s.pmx.materials[m].index_count = flat.len() as i32;
        s.pmx.faces.splice(range, flat);
        Ok(())
    })());
    function!("selected", |s, name: &str| (|| -> Result<Array, Failure> {
        if name == "vertices" {
            return Ok(numbers(&s.selection.vertices));
        }
        list(name)?;
        Ok(s.selection.lists.get(name).map(|l| numbers(l)).unwrap_or_default())
    })());
    function!("select", |s, name: &str, values: Array| (|| -> Result<(), Failure> {
        s.chosen = true;
        if name == "vertices" {
            s.selection.vertices = indices(values);
        } else {
            let list = list(name)?;
            let key = LISTS.iter().find(|(l, _)| *l == list).map_or("", |l| l.1);
            s.selection.lists.insert(key, indices(values));
        }
        Ok(())
    })());
    function!("clean", |s| cleanup::auto(&mut s.pmx).lines().into_iter().map(Dynamic::from).collect::<Array>());
    function!("fix_all", |s| assist::fix_all(&mut s.pmx).into_iter().map(|c| Dynamic::from(c.to_owned())).collect::<Array>());
    function!("check", |s| {
        let tell = |i: Issue| Dynamic::from(format!("{}: {}", i.code, i.message));
        check(&s.pmx).into_iter().filter(|i| i.severity != Severity::Info).map(tell).collect::<Array>()
    });
    function!("recompute_normals", |s| {
        let all: Vec<usize> = (0..s.pmx.vertices.len()).collect();
        ops::mesh::recompute_normals(&mut s.pmx, &all) as INT
    });

    let mut scope = Scope::new();
    for p in parameters {
        match &p.value {
            Value::Number(v) => scope.push(p.name.clone(), *v),
            Value::Flag(v) => scope.push(p.name.clone(), *v),
            Value::Text(v) => scope.push(p.name.clone(), v.clone()),
        };
    }
    let result = engine.run_with_scope(&mut scope, source);
    drop(engine);
    if let Err(e) = result {
        let place = e.position().line().map(|l| format!("строка {l}: ")).unwrap_or_default();
        return Err(match e.unwrap_inner() {
            EvalAltResult::ErrorTerminated(..) => "сценарий остановлен".to_owned(),
            EvalAltResult::ErrorRuntime(message, _) => format!("{place}{message}"),
            other => format!("{place}{other}"),
        });
    }
    let state = Arc::try_unwrap(shared).map_err(|_| "сценарий не завершился".to_owned())?.into_inner().unwrap_or_else(|e| e.into_inner());
    // Сценарий мог оставить ссылки в никуда: такая модель уронила бы MMD.
    let broken: Vec<Issue> = check(&state.pmx).into_iter().filter(|i| i.severity == Severity::Error).collect();
    let mut log = state.log;
    log.extend(broken.iter().take(5).map(|i| format!("⚠ {}", i.message)));
    Ok(Outcome { pmx: state.pmx, selection: state.chosen.then_some(state.selection), log })
}
