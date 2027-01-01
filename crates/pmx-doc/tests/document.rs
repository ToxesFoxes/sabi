use std::fs;
use std::path::PathBuf;

use mmd_format::pmx::{Bone, Material, Pmx, Vertex};
use pmx_doc::{Document, DocumentSaveError, Sections};

fn model() -> Pmx {
    let mut p = Pmx::default();
    p.info.name = "модель".into();
    p.vertices.resize(3, Vertex::default());
    p.faces = vec![0, 1, 2];
    p.materials.push(Material { name: "ткань".into(), index_count: 3, ..Material::default() });
    p.materials.push(Material { name: "кожа".into(), ..Material::default() });
    p.bones.push(Bone { name: "центр".into(), ..Bone::default() });
    p
}

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("pmx-doc-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn undo_and_redo_restore_exact_states() {
    let original = model();
    let mut doc = Document::new(original.clone(), None);
    assert!(!doc.is_dirty());
    assert!(!doc.undo());

    doc.edit("Переименовать материал", Sections::MATERIALS, |p| p.materials[0].name = "шёлк".into());
    let after_first = doc.pmx().clone();
    doc.edit("Удалить материал и грани", Sections::MATERIALS | Sections::FACES, |p| {
        p.materials.remove(0);
        p.faces.clear();
    });
    let after_second = doc.pmx().clone();
    assert!(doc.is_dirty());
    assert_eq!(doc.undo_label(), Some("Удалить материал и грани"));

    assert!(doc.undo());
    assert_eq!(*doc.pmx(), after_first);
    assert_eq!(doc.redo_label(), Some("Удалить материал и грани"));
    assert!(doc.undo());
    assert_eq!(*doc.pmx(), original);
    assert!(!doc.is_dirty(), "после отмены всех правок документ совпадает с исходным");

    assert!(doc.redo());
    assert!(doc.redo());
    assert_eq!(*doc.pmx(), after_second);
    assert!(!doc.redo());
}

#[test]
fn a_new_edit_discards_the_redo_branch() {
    let mut doc = Document::new(model(), None);
    doc.edit("А", Sections::INFO, |p| p.info.name = "А".into());
    doc.undo();
    doc.edit("Б", Sections::INFO, |p| p.info.name = "Б".into());
    assert_eq!(doc.redo_label(), None);
    assert!(!doc.redo());
    assert_eq!(doc.pmx().info.name, "Б");
}

#[test]
fn edits_that_change_nothing_leave_no_history() {
    let mut doc = Document::new(model(), None);
    doc.edit("Ничего", Sections::ALL, |p| p.info.name = "модель".into());
    assert_eq!(doc.undo_label(), None);
    assert!(!doc.is_dirty());
    assert!(doc.take_changes().is_empty());
}

#[test]
fn only_really_changed_sections_are_reported_and_stored() {
    let mut doc = Document::new(model(), None);
    // Правка объявляет все разделы, но трогает один.
    doc.edit("Цвет", Sections::ALL, |p| p.materials[1].diffuse = [0.5, 0.25, 0.0, 1.0]);
    assert_eq!(doc.take_changes(), Sections::MATERIALS);
    assert!(doc.take_changes().is_empty());
    doc.undo();
    assert_eq!(doc.take_changes(), Sections::MATERIALS);
}

#[test]
fn merged_edits_form_one_step_until_sealed() {
    let mut doc = Document::new(model(), None);
    for (i, alpha) in [0.9, 0.7, 0.5].into_iter().enumerate() {
        doc.edit_merged("Прозрачность", Sections::MATERIALS, 7, |p| p.materials[0].diffuse[3] = alpha);
        assert_eq!(doc.pmx().materials[0].diffuse[3], alpha, "шаг {i}");
    }
    // Другое поле — другой ключ и новый шаг.
    doc.edit_merged("Толщина контура", Sections::MATERIALS, 8, |p| p.materials[0].edge_size = 2.0);
    // Тот же ключ после завершения серии — тоже новый шаг.
    doc.seal();
    doc.edit_merged("Толщина контура", Sections::MATERIALS, 8, |p| p.materials[0].edge_size = 3.0);

    assert!(doc.undo());
    assert_eq!(doc.pmx().materials[0].edge_size, 2.0);
    assert!(doc.undo());
    assert_eq!(doc.pmx().materials[0].edge_size, 1.0);
    assert_eq!(doc.pmx().materials[0].diffuse[3], 0.5);
    assert!(doc.undo());
    assert_eq!(doc.pmx().materials[0].diffuse[3], 1.0, "три движения ползунка отменяются разом");
    assert!(!doc.undo());
}

#[test]
fn merging_does_not_continue_across_an_undo() {
    let mut doc = Document::new(model(), None);
    doc.edit_merged("Имя", Sections::BONES, 1, |p| p.bones[0].name = "а".into());
    doc.edit_merged("Имя", Sections::BONES, 1, |p| p.bones[0].name = "аб".into());
    doc.undo();
    doc.edit_merged("Имя", Sections::BONES, 1, |p| p.bones[0].name = "в".into());
    doc.edit_merged("Имя", Sections::BONES, 1, |p| p.bones[0].name = "вг".into());
    assert!(doc.undo());
    assert_eq!(doc.pmx().bones[0].name, "центр");
}

#[test]
fn saving_tracks_dirtiness_and_keeps_a_backup_of_the_previous_file() {
    let dir = temp_dir("save");
    let path = dir.join("модель.pmx");
    let backup = dir.join("модель.pmx.bak");

    let mut doc = Document::new(model(), None);
    assert!(matches!(doc.save(), Err(DocumentSaveError::NoPath)));

    // Первое сохранение в новый файл: копировать ещё нечего.
    doc.save_as(&path).unwrap();
    assert!(!backup.exists());
    assert!(!doc.is_dirty());
    assert_eq!(Pmx::load(&path).unwrap(), *doc.pmx());

    doc.edit("Имя", Sections::INFO, |p| p.info.name = "вторая".into());
    assert!(doc.is_dirty());
    doc.save().unwrap();
    assert!(!doc.is_dirty());
    assert_eq!(Pmx::load(&path).unwrap().info.name, "вторая");

    // Отмена после сохранения снова делает документ изменённым, повтор — чистым.
    doc.undo();
    assert!(doc.is_dirty());
    doc.redo();
    assert!(!doc.is_dirty());

    // Документ, открытый из существующего файла, перед первой записью оставляет его копию.
    let before = fs::read(&path).unwrap();
    let mut reopened = Document::new(Pmx::load(&path).unwrap(), Some(path.clone()));
    reopened.edit("Имя", Sections::INFO, |p| p.info.name = "третья".into());
    reopened.save().unwrap();
    assert_eq!(fs::read(&backup).unwrap(), before, "в копии лежит файл, каким он был до сохранения");
    assert_eq!(Pmx::load(&path).unwrap().info.name, "третья");

    // Повторные сохранения в том же сеансе копию не перезаписывают.
    reopened.edit("Имя", Sections::INFO, |p| p.info.name = "четвёртая".into());
    reopened.save().unwrap();
    assert_eq!(fs::read(&backup).unwrap(), before);

    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_failed_save_keeps_the_document_dirty_and_the_file_intact() {
    let dir = temp_dir("fail");
    let path = dir.join("модель.pmx");
    let mut doc = Document::new(model(), None);
    doc.save_as(&path).unwrap();
    let on_disk = fs::read(&path).unwrap();

    // Мягкое тело при версии 2.0 записать нельзя: сохранение обязано отказаться.
    doc.edit("Мягкое тело", Sections::SOFT_BODIES, |p| p.soft_bodies.push(Default::default()));
    assert!(matches!(doc.save(), Err(DocumentSaveError::Save(_))));
    assert!(doc.is_dirty());
    assert_eq!(fs::read(&path).unwrap(), on_disk);

    fs::remove_dir_all(&dir).unwrap();
}

// ───────────────────────── настоящие модели ─────────────────────────

fn collect_pmx(dir: &std::path::Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            let name = entry.file_name();
            if name != "target" && name != ".git" && name != "_re" && name != "scratchpad" {
                collect_pmx(&path, out);
            }
        } else if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("pmx")) {
            out.push(path);
        }
    }
}

/// На каждой настоящей модели: правка сохраняется ровно такой, какой сделана,
/// а после отмены сохранение даёт исходный файл байт в байт. Сами модели не
/// трогаются — запись идёт во временную папку.
#[test]
fn real_models_survive_an_edit_save_undo_cycle() {
    let root = std::env::var_os("PMX_TEST_MODELS")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.."));
    let mut files = Vec::new();
    collect_pmx(&root, &mut files);
    files.sort();
    let dir = temp_dir("real");

    let mut checked = 0;
    for file in &files {
        let original_bytes = fs::read(file).unwrap();
        let Ok(original) = Pmx::from_bytes(&original_bytes) else { continue };
        if original.materials.is_empty() || original.bones.is_empty() {
            continue;
        }
        let target = dir.join(format!("{checked}.pmx"));
        let mut doc = Document::new(original.clone(), None);

        doc.edit("Имя материала", Sections::MATERIALS, |p| p.materials[0].name_en.push_str(" (правка)"));
        doc.edit("Цвет и имя кости", Sections::MATERIALS | Sections::BONES, |p| {
            p.materials[0].diffuse = [0.25, 0.5, 0.75, 0.5];
            p.bones[0].name.push('!');
        });
        doc.save_as(&target).unwrap();

        let mut expected = original.clone();
        expected.materials[0].name_en.push_str(" (правка)");
        expected.materials[0].diffuse = [0.25, 0.5, 0.75, 0.5];
        expected.bones[0].name.push('!');
        let saved = Pmx::load(&target).unwrap();
        assert!(saved == expected, "{}: сохранённая модель отличается от ожидаемой", file.display());

        assert!(doc.undo() && doc.undo());
        doc.save().unwrap();
        assert!(fs::read(&target).unwrap() == original_bytes, "{}: после отмены файл не совпал с исходным", file.display());
        assert_eq!(fs::read(file).unwrap(), original_bytes, "исходная модель не должна меняться");
        checked += 1;
    }
    println!("проверено моделей: {checked} из {}", files.len());
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_held_edit_stays_one_step_however_long_the_pause() {
    let mut doc = Document::new(Pmx::default(), None);
    doc.edit_held("Переместить", Sections::INFO, 7, |p| p.info.name = "а".into());
    // Пауза длиннее окна, в котором сливаются обычные правки.
    std::thread::sleep(std::time::Duration::from_millis(1300));
    doc.edit_held("Переместить", Sections::INFO, 7, |p| p.info.name = "б".into());
    // После `seal` та же серия уже не продолжается.
    doc.seal();
    doc.edit_held("Переместить", Sections::INFO, 7, |p| p.info.name = "в".into());
    assert!(doc.undo());
    assert_eq!(doc.pmx().info.name, "б");
    assert!(doc.undo());
    assert_eq!(doc.pmx().info.name, "", "две первые правки отменяются разом");
    assert!(!doc.undo());
}

#[test]
fn an_amendment_joins_the_last_step_and_is_undone_with_it() {
    let mut doc = Document::new(model(), None);
    doc.edit("Имя кости", Sections::BONES, |p| p.bones[0].name = "новое".into());
    doc.amend("Ещё", Sections::BONES, |p| p.bones[0].layer = 3);
    assert_eq!(doc.undo_label(), Some("Имя кости"));
    assert!(doc.undo());
    assert_eq!(*doc.pmx(), model());
    assert!(!doc.undo(), "шаг был один");
    assert!(doc.redo());
    assert_eq!((doc.pmx().bones[0].name.as_str(), doc.pmx().bones[0].layer), ("новое", 3));

    // Раздел, которого последний шаг не сохранял, дополнить нельзя: получается свой шаг.
    doc.amend("Имя материала", Sections::MATERIALS, |p| p.materials[0].name = "шёлк".into());
    assert_eq!(doc.undo_label(), Some("Имя материала"));
    assert!(doc.undo());
    assert_eq!(doc.pmx().materials[0].name, "ткань");
    assert_eq!(doc.pmx().bones[0].layer, 3);

    // А `extend` добирает недостающий раздел в тот же шаг.
    doc.extend("Имя материала", Sections::ALL, |p| p.materials[0].name = "лён".into());
    doc.extend("Ещё раз", Sections::ALL, |p| p.materials[0].name = "лён, другой".into());
    assert_eq!(doc.undo_steps(), 2, "первая правка после отмены — свой шаг, вторая вошла в неё");
    assert!(doc.undo());
    assert_eq!(doc.pmx().materials[0].name, "ткань");
    let mut doc = Document::new(model(), None);
    doc.edit("Имя кости", Sections::BONES, |p| p.bones[0].name = "новое".into());
    doc.extend("Имя материала", Sections::ALL, |p| p.materials[0].name = "лён".into());
    assert!(doc.undo());
    assert_eq!(*doc.pmx(), model(), "оба раздела вернулись разом");
}

#[test]
fn any_step_of_the_history_can_be_reached() {
    let mut doc = Document::new(model(), None);
    let mut states = vec![doc.pmx().clone()];
    doc.edit("Переименовать", Sections::INFO, |p| p.info.name = "б".into());
    states.push(doc.pmx().clone());
    doc.edit("Добавить кости", Sections::BONES, |p| {
        p.bones.insert(0, Bone { name: "рука".into(), ..Bone::default() });
        p.bones.insert(1, Bone { name: "нога".into(), ..Bone::default() });
    });
    states.push(doc.pmx().clone());
    doc.edit("Удалить материал", Sections::MATERIALS | Sections::FACES, |p| drop(p.materials.remove(0)));
    states.push(doc.pmx().clone());
    for steps in [1, 3, 0, 2, 0, 3] {
        doc.go_to(steps);
        assert_eq!((doc.undo_steps(), doc.pmx()), (steps, &states[steps]));
        assert_eq!(doc.first_state(), states[0]);
        // Список шагов от того, где мы сейчас, не зависит.
        let steps: Vec<_> = doc.steps().map(|s| (s.label.to_owned(), s.touched.name.clone(), s.touched.count)).collect();
        let expected = [("Переименовать", "", 0), ("Добавить кости", "рука", 2), ("Удалить материал", "ткань", 1)];
        assert_eq!(steps, expected.map(|(label, name, count)| (label.to_owned(), name.to_owned(), count)));
    }
    assert!(!doc.go_to(99) && !doc.go_to(3), "дальше последнего шага идти некуда");
}

#[test]
fn a_discarded_branch_is_handed_over() {
    let mut doc = Document::new(model(), None);
    doc.keep_branches(2);
    for name in ["а", "б", "в"] {
        doc.edit(name, Sections::INFO, |p| p.info.name = name.into());
    }
    doc.edit("кость", Sections::BONES, |p| p.bones[0].name = "низ".into());
    let end = doc.pmx().clone();
    // Один отменённый шаг — обычное дело, о нём не вспоминают.
    doc.go_to(3);
    doc.edit("кость", Sections::BONES, |p| p.bones[0].name = "низ".into());
    assert!(doc.take_branch().is_none());
    doc.go_to(1);
    // Правка без изменений ничего не стирает.
    doc.edit("пусто", Sections::ALL, |_| ());
    assert!(doc.take_branch().is_none() && doc.redo_label().is_some());
    doc.edit("иначе", Sections::BONES, |p| p.bones.clear());
    let branch = doc.take_branch().unwrap();
    assert_eq!((branch.label.as_str(), branch.steps), ("кость", 4));
    assert_eq!(branch.pmx, end);
}

#[test]
fn a_step_knows_its_only_object_and_whether_it_took_the_whole_model() {
    let bone = |name: &str| Bone { name: name.into(), ..Bone::default() };
    let pmx = Pmx { bones: vec![bone("а"), bone("б"), bone("в")], ..Pmx::default() };
    let mut doc = Document::new(pmx, None);
    doc.edit("одна", Sections::BONES, |p| p.bones[1].layer = 1);
    doc.edit("две", Sections::BONES, |p| (p.bones[0].layer, p.bones[2].layer) = (2, 2));
    doc.edit("новая", Sections::BONES, |p| p.bones.push(Bone::default()));
    doc.edit("всё", Sections::ALL, |p| p.bones[2].layer = 3);
    let steps: Vec<_> = doc.steps().map(|s| (s.touched.only, s.whole)).collect();
    assert_eq!(steps, [(Some(1), false), (None, false), (None, false), (Some(2), true)]);
}

#[test]
fn the_format_of_the_file_is_set_without_a_step() {
    let mut doc = Document::new(Pmx::default(), None);
    doc.set_format(2.1, 3);
    assert_eq!((doc.pmx().header.version, doc.pmx().header.additional_uv_count), (2.1, 3));
    assert_eq!((doc.undo_steps(), doc.is_dirty()), (0, false));
}
