//! Обмен с файлами MMD: проекты `.pmm`, движения `.vmd`, позы `.vpd`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use glam::{Quat, Vec3};
use mmd_format::pmm::{self, Keys, Pmm, Skeleton};
use mmd_format::text::{FixedText, encode_sjis};
use mmd_format::vmd::{self, Vmd};
use mmd_format::vpd::{Vpd, VpdBone};

use crate::asset::Asset;
use crate::project::*;
use crate::stage::PhysicsMode;
use crate::studio::{Studio, Target};
use crate::track::{Blend, Key, Track};

/// Первая строка таблицы внешних родителей проекта MMD: «root».
const ROOT: i32 = -1;
/// Внешний родитель «земля»: он записан на месте модели.
const GROUND: i32 = -2;

/// Файл проекта ссылается на то, чего нет на диске.
#[derive(Clone, Debug)]
pub struct Missing {
    pub path: PathBuf,
    /// Аксессуар, а не модель.
    pub accessory: bool,
    /// Почему файл не подошёл, если он есть.
    pub reason: Option<String>,
    /// Файл прочитан, но кости или морфы в нём не те, с которыми сохранён проект.
    pub differs: bool,
    /// Файл уже указан вместо прежнего.
    pub again: bool,
    /// Имя модели, если проект прежнего вида: о ней MMD спрашивает иначе.
    pub old: Option<String>,
}

/// Что делать с ненайденным файлом.
#[derive(Clone, Debug)]
pub enum Resolution {
    Use(PathBuf),
    /// Взять модель, какая есть: ключи лягут по именам костей.
    Fit,
    Skip,
    Cancel,
}

/// Открытый проект и на чём он был оставлен.
pub struct Opened {
    pub project: Project,
    pub frame: u32,
    pub target: Target,
    /// Нажатая кнопка правки костей: 0 — выбор, 1 — рамка, 2 — никакая, 3 — поворот, 4 — сдвиг.
    pub bone_tool: i32,
    pub desk: Desk,
    /// Что в проекте не удалось перенести.
    pub notes: Vec<String>,
}

/// Окно MMD, каким оно записано в проекте.
#[derive(Clone, Debug, PartialEq)]
pub struct Desk {
    /// Раскрытые панели: камера, свет, аксессуары, кости, морфы, тень.
    pub panels: [bool; 6],
    /// Ширина шкалы кадров в точках.
    pub wide: i32,
    /// Первый кадр, который видно на шкале.
    pub first: u32,
    /// Модель, которую правили последней: она записана, и когда правят камеру.
    pub model: Option<Id>,
    pub accessory: Option<Id>,
}

impl Desk {
    /// Записать окно в файл проекта.
    pub fn put(&self, project: &Project, pmm: &mut Pmm) {
        (pmm.layout.panels, pmm.layout.timeline_width) = (self.panels.map(flag), self.wide);
        pmm.playback.scroll = self.first as i32;
        pmm.layout.selected_model = project.models.iter().position(|m| Some(m.id) == self.model).unwrap_or(0) as u8;
        pmm.selected_accessory = project.listed().iter().position(|a| Some(a.id) == self.accessory).unwrap_or(0) as u8;
    }
}

fn flag(value: bool) -> u8 {
    u8::from(value)
}

fn quat(q: [f32; 4]) -> Quat {
    let q = Quat::from_array(q);
    if q.is_finite() && q.length_squared() > 1e-12 { q.normalize() } else { Quat::IDENTITY }
}

/// Файл в папке по частям пути. В проекте пути хранятся в Shift-JIS, и вместо знаков, которых там нет
/// (упрощённые иероглифы, корейский), стоят вопросы: на их месте подходит любой знак.
fn guess(dir: &Path, parts: &[&str]) -> Option<PathBuf> {
    let (part, rest) = parts.split_first()?;
    if !part.contains('?') {
        let next = dir.join(part);
        return if rest.is_empty() { next.is_file().then_some(next) } else { next.is_dir().then(|| guess(&next, rest))? };
    }
    let fits = |name: &str| {
        let mut name = name.chars();
        part.chars().all(|p| name.next().is_some_and(|n| if p == '?' { !fits_sjis(n) } else { n.to_lowercase().eq(p.to_lowercase()) }))
            && name.next().is_none()
    };
    let mut all: Vec<PathBuf> =
        std::fs::read_dir(dir).ok()?.flatten().filter(|e| fits(&e.file_name().to_string_lossy())).map(|e| e.path()).collect();
    all.sort();
    all.iter().find_map(|next| if rest.is_empty() { next.is_file().then(|| next.clone()) } else { guess(next, rest) })
}

fn fits_sjis(c: char) -> bool {
    mmd_format::text::fits_sjis(c.encode_utf8(&mut [0; 4]), 2)
}

/// Где искать файл, которого нет по записанному пути: MMD считает папку `UserFile`
/// общей для всех, а людям привычно класть модель рядом с проектом.
pub fn find_file(saved: &str, project: Option<&Path>) -> Option<PathBuf> {
    let path = PathBuf::from(saved);
    if path.is_file() {
        return Some(path);
    }
    let parts: Vec<&str> = saved.split(['\\', '/']).filter(|p| !p.is_empty()).collect();
    // Буква диска и корень: дальше путь можно искать по частям.
    if let Some((disk, rest)) = parts.split_first()
        && disk.ends_with(':')
        && let Some(found) = guess(Path::new(&format!("{disk}/")), rest)
    {
        return Some(found);
    }
    let folder = project?.parent()?;
    let mut base = Some(folder);
    // Самое длинное окончание пути, которое нашлось у самой близкой папки.
    while let Some(dir) = base {
        for from in (0..parts.len()).skip(1) {
            if let Some(found) = guess(dir, &parts[from..]) {
                return Some(found);
            }
        }
        if dir.join("UserFile").is_dir() {
            break;
        }
        base = dir.parent();
    }
    None
}

fn load(
    saved: &str,
    accessory: bool,
    old: Option<&str>,
    project: Option<&Path>,
    fits: &dyn Fn(&Asset) -> bool,
    resolve: &mut dyn FnMut(&Missing) -> Resolution,
) -> Result<Option<std::sync::Arc<Asset>>, String> {
    let mut found = find_file(saved, project);
    let (mut reason, mut again) = (None, false);
    loop {
        let mut other = None;
        if let Some(path) = &found {
            match Asset::load(path) {
                Ok(asset) if fits(&asset) => return Ok(Some(asset)),
                Ok(asset) => other = Some(asset),
                Err(e) => reason = Some(e),
            }
        }
        let path = found.take().unwrap_or_else(|| saved.into());
        match resolve(&Missing { path, accessory, reason: reason.take(), differs: other.is_some(), again, old: old.map(str::to_owned) }) {
            Resolution::Use(path) => (found, again) = (Some(path), true),
            Resolution::Fit if other.is_some() => return Ok(other),
            Resolution::Fit => {}
            Resolution::Skip => return Ok(None),
            Resolution::Cancel => return Err("открытие проекта отменено".to_owned()),
        }
    }
}

fn track<T: Blend, K: Clone>(rest: T, keys: &[(u32, K)], convert: impl Fn(&K) -> (T, bool)) -> Track<T> {
    let mut track = Track::new(rest);
    for (frame, key) in keys {
        let (value, selected) = convert(key);
        track.insert(*frame, Key { value, selected });
    }
    track
}

/// Те же ли в модели кости и морфы, что при сохранении: MMD сверяет число и имена по порядку.
fn same(source: &pmm::Model, asset: &Asset) -> bool {
    let equal = |saved: &[pmm::ShortText], names: Vec<&str>| {
        saved.len() == names.len() && saved.iter().zip(names).all(|(s, n)| *s == pmm::ShortText::part(n) || s.text() == n)
    };
    // У PMD первым в списке морфов стоит «base», которого в PMX нет.
    let morphs = match source.morphs.split_first() {
        Some((first, rest)) if first.text() == "base" => rest,
        _ => &source.morphs[..],
    };
    equal(&source.bones, asset.pmx.bones.iter().map(|b| b.name.as_str()).collect())
        && equal(morphs, asset.pmx.morphs.iter().map(|m| m.name.as_str()).collect())
}

/// Где в модели лежат кости или морфы с именами из проекта. В проекте имена обрезаны, поэтому сперва сверяется
/// место, потом обрезанное имя, и только затем ищется похожее.
fn places(saved: &[pmm::ShortText], names: &[&str], like: impl Fn(&str) -> Option<usize>) -> Vec<Option<usize>> {
    let short: Vec<pmm::ShortText> = names.iter().map(|n| pmm::ShortText::part(n)).collect();
    let find = |(i, name): (usize, &pmm::ShortText)| {
        let text = name.text();
        if short.get(i) == Some(name) || names.get(i).is_some_and(|n| *n == text) {
            return Some(i);
        }
        if name.0.is_empty() {
            return None;
        }
        short.iter().position(|s| s == name).or_else(|| like(&text))
    };
    saved.iter().enumerate().map(find).collect()
}

/// Из чего состоит модель: этого нет в проектах прежнего вида.
fn skeleton(path: &Path) -> Result<Skeleton, String> {
    let data = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if mmd_format::pmd::is_pmd(&data) {
        return Ok(Skeleton::of(&mmd_format::pmd::Pmd::from_bytes(&data).map_err(|e| e.to_string())?));
    }
    // Старые проекты знали только PMD, но модель с тех пор могли перевести в PMX.
    let pmx = mmd_format::pmx::Pmx::from_bytes_to_show(&data).map_err(|e| e.to_string())?;
    let base = "base".to_owned();
    Ok(Skeleton {
        name: pmx.info.name.clone(),
        name_en: pmx.info.name_en.clone(),
        bones: pmx.bones.iter().map(|b| b.name.clone()).collect(),
        morphs: std::iter::once(base).chain(pmx.morphs.iter().map(|m| m.name.clone())).collect(),
        ik: (0..).zip(&pmx.bones).filter(|(_, b)| b.flags.contains(mmd_format::pmx::BoneFlags::IK)).map(|(i, _)| i).collect(),
    })
}

impl Project {
    /// Открыть проект MMD любого вида.
    pub fn open(data: &[u8], place: Option<&Path>, resolve: &mut dyn FnMut(&Missing) -> Resolution) -> Result<Opened, String> {
        if !Pmm::is_old(data) {
            return Self::from_pmm(&Pmm::from_bytes(data).map_err(|e| e.to_string())?, place, resolve);
        }
        // Модели нужны уже при чтении. Ответ о каждой помнится, чтобы не спрашивать дважды.
        let mut known: HashMap<PathBuf, PathBuf> = HashMap::new();
        let pmm = Pmm::from_old(data, &mut |name, saved| match load(saved, false, Some(name), place, &|_| true, resolve)? {
            Some(asset) => {
                known.insert(saved.into(), asset.path.clone());
                skeleton(&asset.path)
            }
            None => Err(format!("проект старого вида, без модели «{saved}» его не прочитать")),
        })
        .map_err(|e| e.to_string())?;
        Self::from_pmm(&pmm, place, &mut |missing| match known.get(&missing.path) {
            // Проект прежнего вида читается прямо по модели.
            _ if missing.differs => Resolution::Fit,
            Some(path) if missing.reason.is_none() => Resolution::Use(path.clone()),
            _ => resolve(missing),
        })
    }

    /// Открыть проект MMD. `place` — путь файла: по нему ищутся модели, переехавшие вместе с проектом.
    pub fn from_pmm(pmm: &Pmm, place: Option<&Path>, resolve: &mut dyn FnMut(&Missing) -> Resolution) -> Result<Opened, String> {
        let mut project = Project::default();
        let mut notes = Vec::new();
        // Номер модели в файле → номер в сцене. Модели ссылаются друг на друга, поэтому сначала открываются все.
        let mut ids: HashMap<i32, Id> = HashMap::new();
        let mut loaded = Vec::new();
        let mut sorted: Vec<&pmm::Model> = pmm.models.iter().collect();
        sorted.sort_by_key(|m| m.draw_order);
        for source in sorted {
            if let Some(asset) = load(&source.path.text(), false, None, place, &|asset| same(source, asset), resolve)? {
                let id = project.add_model(asset);
                ids.insert(source.index.into(), id);
                loaded.push((id, source));
            }
        }
        let mut by_order: Vec<(u8, Id)> = loaded.iter().map(|(id, m)| (m.calculate_order, *id)).collect();
        by_order.sort();
        project.order = by_order.into_iter().map(|(_, id)| id).collect();

        // Номер кости в файле → кость модели на диске: файл модели мог измениться.
        let bone_maps: HashMap<Id, Vec<Option<usize>>> = loaded
            .iter()
            .map(|(id, source)| {
                let asset = &project.model(*id).expect("только что добавлена").asset;
                let names: Vec<&str> = asset.pmx.bones.iter().map(|b| b.name.as_str()).collect();
                (*id, places(&source.bones, &names, |name| asset.bone(name)))
            })
            .collect();
        let bone_ref = |[model, bone]: [i32; 2]| -> Option<BoneRef> {
            let model = *ids.get(&model)?;
            let bone = (*bone_maps[&model].get(usize::try_from(bone).ok()?)?)?;
            Some(BoneRef { model, bone })
        };

        let outer = |at: [i32; 2]| if at[0] == GROUND { Outer::World } else { bone_ref(at).map_or(Outer::Own, Outer::Bone) };

        for (id, source) in &loaded {
            let bones = &bone_maps[id];
            let model = project.model_mut(*id).expect("только что добавлена");
            let asset = model.asset.clone();
            let lost: Vec<String> = source
                .bones
                .iter()
                .zip(bones)
                .filter(|(_, b)| b.is_none())
                .map(|(name, _)| name.text())
                .filter(|n| !n.is_empty())
                .collect();
            if !lost.is_empty() {
                notes.push(format!("{}: в модели больше нет костей: {}", source.name.text(), lost.join(", ")));
            }
            model.name = source.name.text();
            // Пустое английское имя MMD пишет как «Null_00»: такое слово вместо имени модели не показываем.
            if !asset.pmx.info.name_en.is_empty() {
                model.name_en = source.name_en.text();
            }
            let value = |k: &pmm::BoneKey| BoneValue {
                position: k.position.into(),
                rotation: quat(k.rotation),
                curves: k.curves,
                physics_off: k.physics_off != 0,
            };
            for (keys, bone) in source.bone_keys.chains().iter().zip(bones) {
                if let Some(bone) = bone {
                    model.bones[*bone] = track(BoneValue::default(), keys, |k| (value(k), k.selected != 0));
                }
            }
            let names: Vec<&str> = asset.pmx.morphs.iter().map(|m| m.name.as_str()).collect();
            let morphs = places(&source.morphs, &names, |name| asset.morph(name));
            for (keys, morph) in source.morph_keys.chains().iter().zip(&morphs) {
                if let Some(morph) = morph {
                    model.morphs[*morph] = track(0.0, keys, |k| (k.weight, k.selected != 0));
                }
            }
            let own = |bone: i32| usize::try_from(bone).ok().and_then(|b| bones.get(b).copied().flatten());
            let show = |visible: u8, ik: &[u8], parents: &mut dyn Iterator<Item = [i32; 2]>| {
                let mut value = model.show.rest().clone();
                value.visible = visible != 0;
                for (bone, on) in source.ik.iter().zip(ik) {
                    if let Some(slot) = own(*bone).and_then(|b| asset.ik.iter().position(|i| *i == b)) {
                        value.ik[slot] = *on != 0;
                    }
                }
                for (bone, parent) in source.parentable.iter().zip(parents) {
                    if *bone == ROOT {
                        value.root = outer(parent);
                    } else if let Some(slot) = own(*bone).and_then(|b| asset.slot(b)) {
                        value.parents[slot] = outer(parent);
                    }
                }
                value
            };
            let chain = source.show_keys.chains().into_iter().next().unwrap_or_default();
            let shows =
                track(model.show.rest().clone(), &chain, |k| (show(k.visible, &k.ik, &mut k.parents.iter().copied()), k.selected != 0));
            let show_now = show(source.visible, &source.ik_now, &mut source.parents_now.iter().map(|p| [p.model, p.bone]));
            model.show = shows;
            model.now.show = show_now;
            for (now, bone) in source.bones_now.iter().zip(bones) {
                if let Some(bone) = bone {
                    let value = &mut model.now.bones[*bone];
                    (value.position, value.rotation, value.physics_off) = (now.position.into(), quat(now.rotation), now.physics_off != 0);
                    model.now.changed[*bone] = now.changed != 0;
                    model.selected[*bone] = now.row_selected != 0;
                }
            }
            for (weight, morph) in source.morphs_now.iter().zip(&morphs) {
                if let Some(morph) = morph {
                    model.now.morphs[*morph] = *weight;
                }
            }
            model.active = own(source.selected_bone).unwrap_or(0);
            for (panel, chosen) in source.selected_morphs.iter().enumerate() {
                let morph = usize::try_from(*chosen).ok().and_then(|m| morphs.get(m).copied().flatten());
                model.panel_morphs[panel] = morph.filter(|m| asset.panels[panel].contains(m)).or(model.panel_morphs[panel]);
            }
            for (open, saved) in model.open.iter_mut().zip(source.open_rows.iter().skip(2)) {
                *open = *saved != 0;
            }
            (model.edge_width, model.additive, model.self_shadow) = (source.edge_width, source.additive != 0, source.self_shadow != 0);
        }

        // У следящей камеры третье число места и есть расстояние.
        let apart = |follow: Option<BoneRef>, [x, y, z]: [f32; 3], distance: f32| match follow {
            Some(_) => (Vec3::new(x, y, 0.0), z),
            None => (Vec3::new(x, y, z), distance),
        };
        let camera = |k: &pmm::CameraKey| CameraValue {
            target: apart(bone_ref(k.follow), k.position, k.distance).0,
            rotation: k.rotation.into(),
            distance: apart(bone_ref(k.follow), k.position, k.distance).1,
            fov: k.fov as f32,
            flat: k.flat != 0,
            follow: bone_ref(k.follow),
            curves: k.curves,
        };
        let first = |keys: Vec<Vec<(u32, pmm::CameraKey)>>| keys.into_iter().next().unwrap_or_default();
        project.camera = track(CameraValue::default(), &first(pmm.camera_keys.chains()), |k| (camera(k), k.selected != 0));
        project.light = track(LightValue::default(), &pmm.light_keys.chains()[0], |k| {
            (LightValue { color: k.color.into(), direction: k.direction.into() }, k.selected != 0)
        });
        project.gravity = track(GravityValue::default(), &pmm.gravity_keys.chains()[0], |k| {
            let value = GravityValue { acceleration: k.acceleration, direction: k.direction.into(), noise: k.noise, noisy: k.noisy != 0 };
            (value, k.selected != 0)
        });
        project.shadow = track(ShadowValue::default(), &pmm.shadow_keys.chains()[0], |k| {
            (ShadowValue { mode: k.mode, distance: k.distance }, k.selected != 0)
        });
        let place_value = |p: &pmm::Placement| PlaceValue {
            visible: p.look & 1 != 0,
            opacity: f32::from(100 - (p.look >> 1).min(100)) / 100.0,
            shadow: p.shadow != 0,
            parent: bone_ref(p.parent),
            position: p.position.into(),
            rotation: p.rotation.into(),
            scale: p.scale,
        };
        let mut accessories: Vec<&pmm::Accessory> = pmm.accessories.iter().collect();
        accessories.sort_by_key(|a| a.index);
        let mut drawn = Vec::new();
        let mut nows = Vec::new();
        let mut chosen = None;
        for source in accessories {
            let Some(asset) = load(&source.path.text(), true, None, place, &|_| true, resolve)? else { continue };
            let id = project.add_accessory(asset);
            drawn.push((source.draw_order, id));
            let target = project.accessory_mut(id).expect("только что добавлен");
            target.name = source.name.text();
            target.additive = source.additive != 0;
            let keys = source.keys.chains().into_iter().next().unwrap_or_default();
            target.track = track(PlaceValue::default(), &keys, |k| (place_value(&k.place), k.selected != 0));
            nows.push((id, place_value(&source.now)));
            if source.index == pmm.selected_accessory {
                chosen = Some(id);
            }
        }

        project.accessories.sort_by_key(|a| drawn.iter().find(|(_, id)| *id == a.id).map(|(order, _)| *order));

        let p = &pmm.playback;
        let sound = |on: bool, path: &FixedText<256>| {
            let text = path.text();
            (on && !text.is_empty()).then(|| find_file(&text, place).unwrap_or_else(|| text.into()))
        };
        let backdrop = |b: &pmm::Backdrop, on: bool| Backdrop {
            path: sound(true, &b.path),
            shown: on && !b.path.text().is_empty(),
            x: b.x,
            y: b.y,
            scale: if b.scale > 0.0 { b.scale } else { 1.0 },
        };
        let tail = pmm.tail.as_ref();
        project.settings = Settings {
            size: [pmm.layout.width, pmm.layout.height].map(|v| v.clamp(16, 16384) as u32),
            sound: sound(p.sound_on != 0, &p.sound),
            video: backdrop(&p.video, p.video_on != 0),
            picture: backdrop(&p.picture, p.picture_on != 0),
            information: p.information != 0,
            axes: p.axes != 0,
            ground_shadow: p.ground_shadow != 0,
            ground_shadow_brightness: p.ground_shadow_brightness,
            ground_shadow_clear: p.ground_shadow_clear != 0,
            self_shadow: pmm.shadow_on != 0,
            black_background: tail.is_some_and(|t| t.black_background != 0),
            edge_color: tail.map_or([0; 3], |t| t.edge_color.map(|v| v.clamp(0, 255) as u8)),
            fps_limit: (p.fps > 0.0 && p.fps < 1000.0).then_some(p.fps as u32),
            physics: match p.physics_mode {
                0 => PhysicsMode::Never,
                1 => PhysicsMode::Anytime,
                3 => PhysicsMode::Trace,
                _ => PhysicsMode::OnOff,
            },
            floor: tail.is_none_or(|t| t.floor != 0),
            repeat: p.repeat != 0,
            start_here: p.start_here != 0,
            stop_here: p.stop_here != 0,
            from: p.from.max(0) as u32,
            to: p.to.max(0) as u32,
            accessories_after: p.accessories_after.max(0) as usize,
            capture: p.capture_mode.clamp(0, 3) as u8,
            tracking: tail.is_some_and(|t| t.camera_follows != 0),
            pivot: match p.tracking {
                1 => Pivot::Model,
                2 => Pivot::Bone,
                _ => Pivot::Origin,
            },
        };
        let frame = p.frame.max(0) as u32;
        // Нынешнее положение в файле лежит отдельно от ключей: незаписанные правки возвращаются вместе с проектом.
        project.seek_stage(frame as f32, false);
        let now = &pmm.camera_now;
        (project.camera_now.target, project.camera_now.distance) = apart(project.camera_now.follow, now.eye, now.target[2]);
        project.camera_now.rotation = now.rotation.into();
        // При правке модели место камеры отсчитано от точки вращения в осях самой камеры. Точка пока в начале
        // координат: где кость, станет известно после расчёта позы.
        let [x, y, distance] = now.target;
        let (editing, set) = (pmm.layout.camera_mode == 0, &project.settings);
        if editing && set.tracking && set.pivot != Pivot::Origin {
            // Камера идёт за ключами: где была точка вращения, уже не важно.
            project.camera_now = project.camera.at(frame as f32);
        } else if editing && project.camera_now.follow.is_none() && (x != 0.0 || y != 0.0) {
            project.camera_now.target = project.camera_now.turn() * Vec3::new(x, y, 0.0);
            project.camera_now.distance = distance;
        }
        project.camera_now.flat = now.flat != 0;
        project.camera_now.fov = pmm.layout.fov;
        project.light_now = LightValue { color: pmm.light_now.color.into(), direction: pmm.light_now.direction.into() };
        let now = &p.gravity;
        project.gravity_now =
            GravityValue { acceleration: now.acceleration, direction: now.direction.into(), noise: now.noise, noisy: now.noisy != 0 };
        for (id, now) in nows {
            if let Some(accessory) = project.accessory_mut(id) {
                accessory.now = now;
            }
        }
        let model = ids.get(&i32::from(pmm.layout.selected_model)).copied();
        let target = match model {
            Some(id) if pmm.layout.camera_mode == 0 => Target::Model(id),
            _ => Target::Stage,
        };
        let desk = Desk {
            panels: pmm.layout.panels.map(|open| open != 0),
            wide: pmm.layout.timeline_width,
            first: p.scroll.max(0) as u32,
            model,
            accessory: chosen,
        };
        Ok(Opened { project, frame, target, bone_tool: p.bone_tool, desk, notes })
    }

    /// Собрать проект MMD.
    pub fn to_pmm(&self, frame: u32, target: Target) -> Pmm {
        self.to_pmm_with(frame, target, &Path::to_owned)
    }

    /// То же, но файлы записаны под теми путями, какие назовёт `place`.
    pub fn to_pmm_with(&self, frame: u32, target: Target, place: &dyn Fn(&Path) -> PathBuf) -> Pmm {
        // MMD отбрасывает дробь, и прочитанные 59 % записывает как 58: 0,59 × 100 в его числах чуть меньше.
        let percent = |opacity: f32| (opacity.clamp(0.0, 1.0) * 100.0).round() as u8;
        let index = |id: Id| self.models.iter().position(|m| m.id == id);
        let link = |parent: Option<BoneRef>| match parent.and_then(|p| Some((index(p.model)?, p.bone))) {
            Some((model, bone)) => [model as i32, bone as i32],
            None => [-1, 0],
        };
        let outer = |parent: &Outer| if *parent == Outer::World { [GROUND, 0] } else { link(parent.bone()) };
        // Папку модели MMD ищет по обратной косой черте.
        let path = |p: &Path| FixedText::<256>::new(&place(p).to_string_lossy().replace('/', "\\"));
        let models = self
            .models
            .iter()
            .enumerate()
            .map(|(number, m)| {
                let asset = &m.asset;
                let parentable: Vec<i32> = [ROOT].into_iter().chain(asset.parentable.iter().map(|b| *b as i32)).collect();
                let show = |v: &ShowValue, selected| pmm::ShowKey {
                    visible: flag(v.visible),
                    ik: v.ik.iter().map(|v| flag(*v)).collect(),
                    parents: [v.root].iter().chain(&v.parents).map(outer).collect(),
                    selected,
                };
                let bones = m.bones.iter().map(|t| {
                    let key = |(f, k): (u32, &Key<BoneValue>)| {
                        let v = &k.value;
                        let key = pmm::BoneKey {
                            curves: v.curves,
                            position: v.position.to_array(),
                            rotation: v.rotation.to_array(),
                            selected: flag(k.selected),
                            physics_off: flag(v.physics_off),
                        };
                        (f, key)
                    };
                    t.keys().map(key).collect()
                });
                let morphs = m
                    .morphs
                    .iter()
                    .map(|t| t.keys().map(|(f, k)| (f, pmm::MorphKey { weight: k.value, selected: flag(k.selected) })).collect());
                // Служебный морф PMD стоит первым и сдвигает номера остальных.
                let base = asset.base.as_deref();
                let morphs = base.iter().map(|_| vec![(0, pmm::MorphKey { weight: 0.0, selected: 0 })]).chain(morphs);
                let shift = i32::from(base.is_some());
                let mut open_rows: Vec<u8> = [0, 0].into_iter().chain(m.open.iter().map(|o| flag(*o))).collect();
                // Число групп — один байт. Когда их больше, MMD пишет остаток и столько же строк.
                open_rows.truncate(open_rows.len() % 256);
                pmm::Model {
                    index: number as u8,
                    name: pmm::ShortText::new(&m.name),
                    name_en: pmm::ShortText::new(&m.name_en),
                    path: path(&asset.path),
                    top_rows: open_rows.len() as u8,
                    bones: asset.pmx.bones.iter().map(|b| pmm::ShortText::part(&b.name)).collect(),
                    morphs: base.into_iter().chain(asset.pmx.morphs.iter().map(|b| b.name.as_str())).map(pmm::ShortText::part).collect(),
                    ik: asset.ik.iter().map(|b| *b as i32).collect(),
                    draw_order: number as u8 + 1,
                    visible: flag(m.now.show.visible),
                    selected_bone: m.active as i32,
                    selected_morphs: m.panel_morphs.map(|m| m.map_or(-1, |m| m as i32 + shift)),
                    open_rows,
                    scroll: 0,
                    last_frame: m.last_frame() as i32,
                    bone_keys: Keys::link(bones.collect()),
                    morph_keys: Keys::link(morphs.collect()),
                    show_keys: Keys::link(vec![m.show.keys().map(|(f, k)| (f, show(&k.value, flag(k.selected)))).collect()]),
                    bones_now: m
                        .now
                        .bones
                        .iter()
                        .enumerate()
                        .map(|(i, b)| pmm::BoneNow {
                            position: b.position.to_array(),
                            rotation: b.rotation.to_array(),
                            changed: flag(m.now.changed[i]),
                            physics_off: flag(b.physics_off),
                            row_selected: flag(m.selected[i]),
                        })
                        .collect(),
                    morphs_now: base.iter().map(|_| 0.0).chain(m.now.morphs.iter().copied()).collect(),
                    ik_now: m.now.show.ik.iter().map(|v| flag(*v)).collect(),
                    parents_now: [m.now.show.root]
                        .iter()
                        .chain(&m.now.show.parents)
                        .map(outer)
                        .enumerate()
                        .map(|(slot, [model, bone])| {
                            let (from, to) = span(&m.show, frame, |show| if slot == 0 { show.root } else { show.parents[slot - 1] });
                            pmm::ParentNow { from, to, model, bone }
                        })
                        .collect(),
                    parentable,
                    additive: flag(m.additive),
                    edge_width: m.edge_width,
                    self_shadow: flag(m.self_shadow),
                    calculate_order: self.order.iter().position(|id| *id == m.id).unwrap_or(number) as u8 + 1,
                }
            })
            .collect();
        let place = |v: &PlaceValue| pmm::Placement {
            look: flag(v.visible) | (100 - percent(v.opacity)) << 1,
            parent: link(v.parent),
            position: v.position.to_array(),
            rotation: v.rotation.to_array(),
            scale: v.scale,
            shadow: flag(v.shadow),
        };
        let accessories: Vec<pmm::Accessory> = self
            .listed()
            .into_iter()
            .enumerate()
            .map(|(number, a)| pmm::Accessory {
                index: number as u8,
                name: FixedText::new(&a.name),
                path: path(&a.asset.path),
                draw_order: self.accessories.iter().position(|o| o.id == a.id).unwrap_or(number) as u8,
                keys: Keys::link(vec![
                    a.track.keys().map(|(f, k)| (f, pmm::AccessoryKey { place: place(&k.value), selected: flag(k.selected) })).collect(),
                ]),
                now: place(&a.now),
                additive: flag(a.additive),
            })
            .collect();
        let s = &self.settings;
        let camera = &self.camera_now;
        let backdrop = |b: &Backdrop| pmm::Backdrop {
            x: b.x,
            y: b.y,
            scale: if b.path.is_some() { b.scale } else { 0.0 },
            path: b.path.as_deref().map(path).unwrap_or_else(|| FixedText::new("")),
        };
        let gravity = &self.gravity_now;
        Pmm {
            magic: Pmm::magic(),
            layout: pmm::Layout {
                width: s.size[0] as i32,
                height: s.size[1] as i32,
                timeline_width: 250,
                fov: camera.fov,
                camera_mode: flag(target == Target::Stage),
                panels: [1; 6],
                selected_model: match target {
                    Target::Model(id) => index(id).unwrap_or(0) as u8,
                    Target::Stage => 0,
                },
            },
            models,
            camera_keys: Keys::link(vec![
                self.camera
                    .keys()
                    .map(|(f, k)| {
                        let v = &k.value;
                        let key = pmm::CameraKey {
                            distance: v.distance,
                            position: v.stored(),
                            rotation: v.rotation.to_array(),
                            follow: link(v.follow),
                            curves: v.curves,
                            flat: flag(v.flat),
                            fov: v.fov.round() as i32,
                            selected: flag(k.selected),
                        };
                        (f, key)
                    })
                    .collect(),
            ]),
            camera_now: pmm::CameraNow {
                eye: camera.stored(),
                target: match target {
                    Target::Model(_) if camera.follow.is_none() => {
                        let place = camera.turn().inverse() * (camera.target - self.pivot);
                        [place.x, place.y, place.z + camera.distance]
                    }
                    // У следящей первые два числа повторены, как и расстояние.
                    _ if camera.follow.is_some() => camera.stored(),
                    _ => [0.0, 0.0, camera.distance],
                },
                rotation: camera.rotation.to_array(),
                flat: flag(camera.flat),
            },
            light_keys: Keys::link(vec![
                self.light
                    .keys()
                    .map(|(f, k)| {
                        let v = &k.value;
                        (f, pmm::LightKey { color: v.color.to_array(), direction: v.direction.to_array(), selected: flag(k.selected) })
                    })
                    .collect(),
            ]),
            light_now: pmm::LightNow { color: self.light_now.color.to_array(), direction: self.light_now.direction.to_array() },
            selected_accessory: 0,
            accessory_scroll: 0,
            accessory_names: accessories.iter().map(|a| a.name).collect(),
            accessories,
            playback: pmm::Playback {
                frame: frame as i32,
                scroll: frame.saturating_sub(13) as i32,
                scroll_length: self.last_frame() as i32,
                bone_tool: 2,
                tracking: s.pivot as u8,
                repeat: flag(s.repeat),
                stop_here: flag(s.stop_here),
                start_here: flag(s.start_here),
                from: s.from as i32,
                to: s.to as i32,
                sound_on: flag(s.sound.is_some()),
                sound: s.sound.as_deref().map(path).unwrap_or_else(|| FixedText::new("")),
                video: backdrop(&s.video),
                video_on: i32::from(s.video.shown),
                picture: backdrop(&s.picture),
                picture_on: flag(s.picture.shown),
                information: flag(s.information),
                axes: flag(s.axes),
                ground_shadow: flag(s.ground_shadow),
                fps: s.fps_limit.map_or(1000.0, |v| v as f32),
                capture_mode: s.capture.into(),
                accessories_after: s.accessories_after as i32,
                ground_shadow_brightness: s.ground_shadow_brightness,
                ground_shadow_clear: flag(s.ground_shadow_clear),
                physics_mode: match s.physics {
                    PhysicsMode::Never => 0,
                    PhysicsMode::Anytime => 1,
                    PhysicsMode::OnOff => 2,
                    PhysicsMode::Trace => 3,
                },
                gravity: pmm::GravityNow {
                    acceleration: gravity.acceleration,
                    noise: gravity.noise,
                    direction: gravity.direction.to_array(),
                    noisy: flag(gravity.noisy),
                },
            },
            gravity_keys: Keys::link(vec![
                self.gravity
                    .keys()
                    .map(|(f, k)| {
                        let v = &k.value;
                        let key = pmm::GravityKey {
                            noisy: flag(v.noisy),
                            noise: v.noise,
                            acceleration: v.acceleration,
                            direction: v.direction.to_array(),
                            selected: flag(k.selected),
                        };
                        (f, key)
                    })
                    .collect(),
            ]),
            shadow_on: flag(s.self_shadow),
            shadow_distance: self.shadow_now.distance,
            shadow_keys: Keys::link(vec![
                self.shadow
                    .keys()
                    .map(|(f, k)| (f, pmm::ShadowKey { mode: k.value.mode, distance: k.value.distance, selected: flag(k.selected) }))
                    .collect(),
            ]),
            tail: Some(pmm::Tail {
                edge_color: s.edge_color.map(i32::from),
                black_background: flag(s.black_background),
                follow: link(camera.follow),
                matrix: glam::Mat4::IDENTITY.to_cols_array(),
                camera_follows: flag(s.tracking),
                unknown: 0,
                floor: flag(s.floor),
                frame_field: 0,
            }),
            // Список «выбор отрезка» каждой модели.
            trailing: [1].into_iter().chain((0..self.models.len() as u8).flat_map(|i| [i, 3, 0, 0, 0])).collect(),
        }
    }
}

// ─────────────────────────────── движения и позы ───────────────────────────────

/// Кривые камеры VMD: у каждой кривой x1, x2, y1, y2.
fn camera_curves(table: &[u8; 24]) -> [Curve; 6] {
    std::array::from_fn(|c| [table[c * 4], table[c * 4 + 2], table[c * 4 + 1], table[c * 4 + 3]])
}

fn camera_table(curves: &[Curve; 6]) -> [u8; 24] {
    let mut table = [0; 24];
    for (c, [x1, y1, x2, y2]) in curves.iter().enumerate() {
        table[c * 4..c * 4 + 4].copy_from_slice(&[*x1, *x2, *y1, *y2]);
    }
    table
}

fn finite3(v: [f32; 3]) -> Vec3 {
    let v = Vec3::from(v);
    if v.is_finite() { v } else { Vec3::ZERO }
}

/// Записать загруженный ключ. В MMD он остаётся выбранным.
fn put_loaded<T: crate::track::Blend>(track: &mut crate::track::Track<T>, frame: u32, value: T, selected: bool) {
    track.set(frame, value);
    if selected {
        track.select(true, |f| f == frame);
    }
}

impl Studio {
    /// Влить движение, начиная с текущего кадра. Возвращает, сколько костей и морфов нашлось.
    /// Движение камеры идёт в камеру и свет, что бы ни правилось; у MMD — только при правке камеры.
    pub fn load_vmd(&mut self, vmd: &Vmd) -> (usize, usize) {
        let (at, classic) = (self.at(), self.classic);
        let of_camera = !classic && (vmd.is_camera_motion() || vmd.model_name() == "カメラ・照明");
        if self.target == Target::Stage || of_camera {
            let p = &mut self.project;
            for k in vmd.cameras.iter().flatten() {
                let value = CameraValue {
                    target: finite3(k.position),
                    rotation: finite3(k.rotation),
                    distance: k.distance,
                    fov: k.fov as f32,
                    flat: k.orthographic != 0,
                    follow: None,
                    curves: camera_curves(&k.interpolation),
                };
                put_loaded(&mut p.camera, at + k.frame, value, classic);
            }
            for k in vmd.lights.iter().flatten() {
                put_loaded(&mut p.light, at + k.frame, LightValue { color: finite3(k.color), direction: finite3(k.direction) }, classic);
            }
            for k in vmd.shadows.iter().flatten() {
                put_loaded(&mut p.shadow, at + k.frame, ShadowValue { mode: k.mode, distance: k.distance }, classic);
            }
            // Аксессуаров в движении нет, и незаписанные их места MMD не трогает.
            if classic {
                self.project.seek_view(self.frame, classic);
            } else {
                self.refresh();
            }
            return (0, 0);
        }
        // По правилам MMD выбранными остаются одни загруженные ключи; у сцены к ним добавляется прежний выбор.
        if classic {
            self.clear_key_selection();
        }
        let Some(m) = self.model_mut() else { return (0, 0) };
        let mut bones = std::collections::HashSet::new();
        let mut morphs = std::collections::HashSet::new();
        for k in &vmd.bones {
            if let Some(bone) = m.asset.bone(&k.name.text()) {
                let value = BoneValue {
                    position: finite3(k.position),
                    rotation: quat(k.rotation),
                    curves: if classic { k.curves_by_rows() } else { k.curves() },
                    physics_off: k.physics_off(),
                };
                if classic {
                    crate::edit::insert_fitted(m, bone, at + k.frame, value);
                } else {
                    m.bones[bone].set(at + k.frame, value);
                }
                bones.insert(bone);
            }
        }
        for k in &vmd.morphs {
            if let Some(morph) = m.asset.morph(&k.name.text()) {
                put_loaded(&mut m.morphs[morph], at + k.frame, if k.weight.is_finite() { k.weight } else { 0.0 }, classic);
                morphs.insert(morph);
            }
        }
        for k in vmd.ik.iter().flatten() {
            // Новый ключ по правилам MMD начинается с исходного: все IK включены, чужих родителей нет.
            let fresh = classic && m.show.get(at + k.frame).is_none();
            let mut value = if fresh { ShowValue::fresh(&m.asset) } else { m.show.at((at + k.frame) as f32) };
            value.visible = k.visible != 0;
            for (name, on) in &k.states {
                if let Some(slot) = m.asset.bone(&name.text()).and_then(|b| m.asset.ik.iter().position(|i| *i == b)) {
                    value.ik[slot] = *on != 0;
                }
            }
            put_loaded(&mut m.show, at + k.frame, value, classic);
        }
        self.refresh();
        (bones.len(), morphs.len())
    }

    /// Применить позу к модели: кости и морфы меняются, но ключами не записываются.
    /// Возвращает, скольких костей у модели не нашлось.
    pub fn load_vpd(&mut self, vpd: &Vpd) -> usize {
        let classic = self.classic;
        let Some(m) = self.model_mut() else { return 0 };
        let mut lost = 0;
        for bone in &vpd.bones {
            match m.asset.bone(&bone.name) {
                Some(b) => {
                    (m.now.bones[b].position, m.now.bones[b].rotation) = (finite3(bone.translation), quat(bone.rotation));
                    if classic {
                        m.now.bones[b].rotation = m.asset.fitted(b, m.now.bones[b].rotation);
                    }
                    m.now.changed[b] = true;
                    m.selected[b] = true;
                }
                None => lost += 1,
            }
        }
        // О морфах в файле позы MMD не знает.
        for (name, weight) in vpd.morphs.iter().filter(|_| !classic) {
            if let Some(morph) = m.asset.morph(name) {
                m.now.morphs[morph] = *weight;
            }
        }
        lost
    }

    /// Поза выбранных костей, как её сохраняет MMD.
    pub fn save_vpd(&self) -> Option<Vpd> {
        self.save_vpd_with(&[])
    }

    /// То же, но кости, которые держит физика, пишутся там, где она их держит.
    pub fn save_vpd_with(&self, found: &[crate::stage::Found]) -> Option<Vpd> {
        let m = self.model()?;
        let bones = m.selected_bones().map(|b| {
            let now = found.iter().find(|f| f.bone == b).map(|f| (f.position, f.rotation));
            let (position, rotation) = now.unwrap_or((m.now.bones[b].position, m.now.bones[b].rotation));
            VpdBone { name: m.asset.pmx.bones[b].name.clone(), translation: position.to_array(), rotation: rotation.to_array() }
        });
        let bones: Vec<_> = bones.collect();
        let file = || m.asset.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        // MMD подписывает позу именем модели и пишет одни кости.
        let model = if self.classic { format!("{}.osm", m.name) } else { file() };
        let morphs = m.asset.pmx.morphs.iter().zip(&m.now.morphs).filter(|(_, w)| **w != 0.0 && !self.classic);
        let morphs = morphs.map(|(m, w)| (m.name.clone(), *w)).collect();
        (!bones.is_empty()).then_some(Vpd { model, bones, morphs })
    }
}

fn name_bytes(name: &str) -> Vec<u8> {
    let mut bytes = encode_sjis(name, 20);
    bytes.resize(20, 0);
    bytes
}

/// Выбранные ключи модели отдельным движением; кадры считаются от первого из них, как в MMD.
/// `None` — ничего не выбрано.
pub fn model_vmd(model: &Model) -> Option<Vmd> {
    let mut vmd = Vmd { model_name: name_bytes(&model.name), ..Vmd::default() };
    for (track, bone) in model.bones.iter().zip(&model.asset.pmx.bones) {
        vmd.bones.extend(track.selected().map(|(frame, v)| vmd::BoneKey {
            name: FixedText::cut(&bone.name),
            frame,
            position: v.position.to_array(),
            rotation: v.rotation.to_array(),
            interpolation: vmd::BoneKey::pack(v.curves, v.physics_off),
        }));
    }
    for (track, morph) in model.morphs.iter().zip(&model.asset.pmx.morphs) {
        vmd.morphs.extend(track.selected().map(|(frame, v)| vmd::MorphKey { name: FixedText::cut(&morph.name), frame, weight: *v }));
    }
    let ik = model.show.selected().map(|(frame, v)| vmd::IkKey {
        frame,
        visible: flag(v.visible),
        states: model.asset.ik.iter().zip(&v.ik).map(|(b, on)| (FixedText::cut(&model.asset.pmx.bones[*b].name), flag(*on))).collect(),
    });
    vmd.ik = Some(ik.collect());
    let frames =
        vmd.bones.iter().map(|k| k.frame).chain(vmd.morphs.iter().map(|k| k.frame)).chain(vmd.ik.iter().flatten().map(|k| k.frame));
    let first = frames.min()?;
    vmd.bones.iter_mut().for_each(|k| k.frame -= first);
    vmd.morphs.iter_mut().for_each(|k| k.frame -= first);
    vmd.ik.iter_mut().flatten().for_each(|k| k.frame -= first);
    Some(vmd)
}

/// То же для камеры, света и тени.
pub fn camera_vmd(project: &Project) -> Option<Vmd> {
    let cameras = project.camera.selected().map(|(frame, v)| vmd::CameraKey {
        frame,
        distance: v.distance,
        position: v.stored(),
        rotation: v.rotation.to_array(),
        interpolation: camera_table(&v.curves),
        fov: v.fov.round() as u32,
        orthographic: flag(v.flat),
    });
    let lights =
        project.light.selected().map(|(frame, v)| vmd::LightKey { frame, color: v.color.to_array(), direction: v.direction.to_array() });
    let shadows = project.shadow.selected().map(|(frame, v)| vmd::ShadowKey { frame, mode: v.mode, distance: v.distance });
    let mut vmd = Vmd {
        model_name: name_bytes("カメラ・照明"),
        cameras: Some(cameras.collect()),
        lights: Some(lights.collect()),
        shadows: Some(shadows.collect()),
        ..Vmd::default()
    };
    let (c, l, s) = (vmd.cameras.as_mut()?, vmd.lights.as_mut()?, vmd.shadows.as_mut()?);
    let first = c.iter().map(|k| k.frame).chain(l.iter().map(|k| k.frame)).chain(s.iter().map(|k| k.frame)).min()?;
    c.iter_mut().for_each(|k| k.frame -= first);
    l.iter_mut().for_each(|k| k.frame -= first);
    s.iter_mut().for_each(|k| k.frame -= first);
    Some(vmd)
}

/// Кадры, на которых нынешняя привязка началась и сменится: ключи, которые её не меняют, не в счёт. Ноль — таких нет.
fn span(track: &Track<ShowValue>, frame: u32, outer: impl Fn(&ShowValue) -> Outer) -> (i32, i32) {
    let (mut from, mut held) = (0, outer(track.rest()));
    for (at, key) in track.keys() {
        let next = outer(&key.value);
        if at > frame && next != held {
            return (from, at as i32);
        }
        if next != held {
            (from, held) = (at as i32, next);
        }
    }
    (from, 0)
}
