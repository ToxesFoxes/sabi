use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use mmd_format::pmx::*;
use pmx_script::*;

fn model() -> Pmx {
    let mut p = pmx_doc::merge::blank();
    for x in 0..4 {
        p.vertices.push(Vertex { position: [x as f32, 0.0, 0.0], ..Vertex::default() });
    }
    p.faces = vec![0, 1, 2, 1, 2, 3];
    p.materials.push(Material { name: "ткань".into(), index_count: 6, ..Material::default() });
    p.bones.push(Bone { name: "腕".into(), parent: 0, ..Bone::default() });
    p
}

fn script(source: &str) -> Result<Outcome, String> {
    let selection = Selection { vertices: vec![1, 2], lists: [("bones", vec![1])].into() };
    let ask = [Parameter { name: "высота".into(), title: String::new(), value: Value::Number(2.5) }];
    run_script(source, &ask, model(), selection, Arc::new(AtomicBool::new(false)))
}

#[test]
fn a_script_reads_and_changes_the_model() {
    let done = script(
        r#"
        for i in selected("vertices") { let p = position(i); p[1] += высота; set_position(i, p); }
        let b = get("bones", 1); b.name = "腕2"; b.position = [1, 2, 3]; set("bones", 1, b);
        let n = add("bones", #{ name: "новая", parent: find("bones", "腕2"), position: [0, 5, 0] });
        select("bones", [n]);
        let i = info(); i.comment = "из сценария"; set_info(i);
        print(`костей ${count("bones")}, граней ${faces(0).len()}`);
        let t = add("textures", "a.png");
        set("materials", 0, #{ texture: t, index_count: 999 });
        "#,
    )
    .unwrap();
    let p = &done.pmx;
    assert_eq!([p.vertices[0].position[1], p.vertices[1].position[1], p.vertices[2].position[1]], [0.0, 2.5, 2.5]);
    assert_eq!((p.bones[1].name.as_str(), p.bones[1].position), ("腕2", [1.0, 2.0, 3.0]));
    assert_eq!((p.bones[2].name.as_str(), p.bones[2].parent, p.bones[2].flags), ("новая", 1, Bone::default().flags));
    assert_eq!((p.info.comment.as_str(), done.log.as_slice()), ("из сценария", &["костей 3, граней 2".to_owned()][..]));
    assert_eq!((p.materials[0].texture, p.materials[0].index_count, p.materials[0].name.as_str()), (0, 6, "ткань"));
    assert_eq!(done.selection.unwrap().lists["bones"], [2]);
}

#[test]
fn removing_keeps_references_and_mistakes_are_explained() {
    let done = script(r#"remove("bones", [0]); set_faces(0, [[0, 1, 3]]); recompute_normals();"#).unwrap();
    assert_eq!((done.pmx.bones.len(), done.pmx.bones[0].parent, done.pmx.faces.as_slice()), (1, -1, &[0, 1, 3][..]));
    for (source, said) in [
        ("let x = 1;\nget(\"bones\", 77);", "нет объекта №77"),
        ("get(\"кости\", 0);", "нет списка «кости»"),
        ("set(\"bones\", 0, #{ nome: \"x\" });", "нет поля «nome»"),
        ("add(\"bones\", #{ parent: \"x\" });", "строка 1"),
        ("set_faces(0, [[0, 1, 99]]);", "три номера"),
        ("let x = ;", "строка 1"),
    ] {
        let error = script(source).unwrap_err();
        assert!(error.contains(said), "{source}: {error}");
    }
    assert!(script("get(\"bones\", 77);").unwrap_err().starts_with("строка 1"));
}

#[test]
fn an_endless_script_is_stopped_and_bad_links_are_reported() {
    let cancel = Arc::new(AtomicBool::new(false));
    let flag = cancel.clone();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(100));
        flag.store(true, std::sync::atomic::Ordering::Relaxed);
    });
    assert_eq!(run_script("loop { }", &[], model(), Selection::default(), cancel).unwrap_err(), "сценарий остановлен");
    let done = script(r#"let b = get("bones", 1); b.parent = 50; set("bones", 1, b);"#).unwrap();
    assert!(done.log[0].starts_with('⚠'), "{:?}", done.log);
}

fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("pmx-script-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn plugins_are_described_and_an_outside_program_changes_the_model() {
    let dir = temp("plugins");
    std::fs::write(dir.join("а.rhai"), "// name: Сдвиг\n// description: Двигает\n// ask: шаг = 1.5 \"Шаг, единиц\"\n// ask: всё = true\n\nprint(шаг);\n// name: не описание\n").unwrap();
    // «Программа» — копирование готового файла поверх временного.
    let mut changed = model();
    changed.info.name = "после программы".into();
    changed.save(dir.join("готово.pmx")).unwrap();
    let (command, arguments) =
        if cfg!(windows) { ("cmd", "argument = /c\nargument = copy\nargument = /y") } else { ("cp", "argument = -f") };
    std::fs::write(
        dir.join("б.plugin"),
        format!("name = Программа\ncommand = {command}\n{arguments}\nargument = готово.pmx\nargument = {{model}}\n"),
    )
    .unwrap();
    std::fs::write(dir.join("в.plugin"), "name = Без программы\n").unwrap();
    let (found, problems) = discover(&dir);
    assert_eq!((found.len(), problems.len()), (2, 1));
    let shift = found.iter().find(|p| p.name == "Сдвиг").unwrap();
    assert_eq!(
        shift.parameters,
        [
            Parameter { name: "шаг".into(), title: "Шаг, единиц".into(), value: Value::Number(1.5) },
            Parameter { name: "всё".into(), title: "всё".into(), value: Value::Flag(true) },
        ]
    );
    let go = |plugin: &Plugin| run(plugin, model(), Selection::default(), Some(&dir), Arc::new(AtomicBool::new(false)));
    assert_eq!(go(shift).unwrap().log, ["1.5"]);
    let program = found.iter().find(|p| p.name == "Программа").unwrap();
    assert_eq!(go(program).unwrap().pmx.info.name, "после программы");
    let missing =
        Plugin { kind: Kind::Program { command: "нет-такой-программы".into(), arguments: vec![] }, ..program.clone() };
    assert!(go(&missing).unwrap_err().contains("не удалось запустить"));
    assert!(
        std::fs::read_dir(&dir).unwrap().flatten().all(|e| !e.file_name().to_string_lossy().starts_with('~')),
        "временные файлы убраны"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Плагины, которые едут с редактором, должны работать на настоящей модели.
#[test]
fn bundled_plugins_run() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins");
    let (found, problems) = discover(&folder);
    assert!(problems.is_empty(), "{problems:?}");
    assert!(found.len() >= 6, "{}", found.len());
    for plugin in &found {
        let all: Vec<usize> = (0..4).collect();
        let selection = Selection { vertices: all, lists: [("materials", vec![0]), ("bones", vec![0, 1])].into() };
        let done = run(plugin, model(), selection, None, Arc::new(AtomicBool::new(false)));
        assert!(done.is_ok(), "{}: {done:?}", plugin.name);
        assert!(!plugin.description.is_empty(), "{}", plugin.name);
    }
}
