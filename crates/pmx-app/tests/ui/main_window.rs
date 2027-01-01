//! Прежний вид Sabi ведёт себя как PMX Editor: main_window.

use super::*;
use eframe::egui::{Event, OutputCommand, ViewportCommand};
use pmx_doc::ops::List;

/// Пройти по меню: каждый пункт открывается щелчком. Останавливается через кадр после последнего.
fn walk(harness: &mut Harness<'_, App>, path: &[&str]) {
    for (n, title) in path.iter().enumerate() {
        if n > 0 {
            harness.run();
        }
        harness.get_all_by_role_and_label(Role::Button, title).last().unwrap().click();
        harness.step();
    }
}

fn copied(harness: &Harness<'_, App>) -> Option<String> {
    harness.output().platform_output.commands.iter().find_map(|command| match command {
        OutputCommand::CopyText(text) => Some(text.clone()),
        _ => None,
    })
}

fn steps(harness: &Harness<'_, App>) -> usize {
    harness.state().document().unwrap().undo_steps()
}

/// Заголовок, который окно получило за несколько ближайших кадров.
fn title(harness: &mut Harness<'_, App>) -> Option<String> {
    let mut found = None;
    for _ in 0..4 {
        harness.step();
        for command in harness.output().viewport_output.values().flat_map(|v| &v.commands) {
            if let ViewportCommand::Title(title) = command {
                found = Some(title.clone());
            }
        }
    }
    found
}

/// Открыта вкладка, в списке которой есть эта строка.
fn listed(harness: &Harness<'_, App>, row: &str) -> bool {
    harness.query_by_role_and_label(Role::ListBoxOption, row).is_some()
}

/// Открыть другой файл той же программой.
fn reopen(harness: &mut Harness<'_, App>, path: &Path) {
    let ctx = harness.ctx.clone();
    harness.state_mut().open(path.to_owned(), &ctx);
    wait(harness);
}

/// Принять файл через «Параметры импорта» с тем, что там выбрано.
fn import(harness: &mut Harness<'_, App>, path: &Path) {
    harness.state_mut().import_files(vec![path.to_owned()], false);
    harness.run_steps(3);
    harness.get_all_by_label("OK").last().unwrap().click();
    harness.run_steps(5);
}

#[test]
fn the_csv_menu_copies_and_pastes_the_whole_model() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("csv-целиком");
    let mut harness = open(&fixture.path, "info");
    legacy(&mut harness);
    walk(&mut harness, &["Файл", "Формат CSV", "Копировать"]);
    let text = copied(&harness).expect("на вкладке без списка копируется вся модель");
    assert!(text.contains("улыбка") && text.contains("тело головы") && text.contains("кожа"), "{text}");
    assert_eq!(text, pmx_doc::csv::model(pmx(&harness)));

    let before = pmx(&harness).clone();
    harness.run();
    walk(&mut harness, &["Файл", "Формат CSV", "Вставить"]);
    harness.event(Event::Paste(text.replace("кожа", "сталь").replace("тело головы", "тело шляпы")));
    harness.run();
    let p = pmx(&harness);
    assert!(p.materials.iter().any(|m| m.name == "сталь") && p.rigid_bodies.iter().any(|b| b.name == "тело шляпы"));
    assert_eq!(steps(&harness), 1, "всё вставлено одним шагом");
    undo(&mut harness);
    assert_eq!(*pmx(&harness), before);
}

#[test]
fn loading_csv_from_a_list_takes_only_rows_of_that_list() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("csv-в-список");
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    let text = pmx_doc::csv::model(pmx(&harness)).replace("голова", "шляпа").replace("кожа", "сталь");
    let file = fixture.dir.join("строки.csv");
    fs::write(&file, pmx_doc::csv::to_file_bytes(&text)).unwrap();
    harness.state_mut().load_rows(&file);
    harness.run();
    let p = pmx(&harness);
    assert!(p.bones.iter().any(|b| b.name == "шляпа"));
    assert!(p.materials.iter().all(|m| m.name != "сталь"), "материалы из файла не берутся");
    let last = p.bones.len() - 1;
    assert_eq!(harness.state().selected_all(List::Bones), [last], "выбрана последняя строка списка");
    assert_eq!(steps(&harness), 1);
}

#[test]
fn a_file_imported_as_new_is_opened_like_from_the_menu() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("импорт-как-новый");
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    let other = fixture.dir.join("другая.pmx");
    fs::copy(&fixture.path, &other).unwrap();
    harness.state_mut().import_files(vec![other.clone()], false);
    harness.run_steps(3);
    harness.get_all_by_label("OK").last().unwrap().click();
    assert_eq!(title(&mut harness).as_deref(), Some("Sabi - другая.pmx"));
    assert_eq!(harness.state().document().unwrap().path(), Some(other.as_path()));
    assert!(harness.state().settings().recent.contains(&other));

    // Поверх PMD писать PMX нельзя: имя спросят, хотя в заголовке стоит он сам.
    let pmd = fixture.dir.join("старая.pmd");
    fs::write(&pmd, sample_pmd().to_bytes()).unwrap();
    import(&mut harness, &pmd);
    assert_eq!(harness.state().document().unwrap().path(), None);
    assert_eq!(pmx(&harness).bones.len(), 2);
}

#[test]
fn the_title_names_any_opened_file() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("заголовок");
    let pmd = fixture.dir.join("старая.pmd");
    fs::write(&pmd, sample_pmd().to_bytes()).unwrap();
    let mut harness = open(&pmd, "bones");
    harness.state_mut().join_windows(true);
    let ctx = harness.ctx.clone();
    harness.state_mut().run_command("Вид как в PMX Editor", &ctx);
    assert_eq!(title(&mut harness).as_deref(), Some("Sabi - старая.pmd"));
    run(&mut harness, "Создать");
    harness.get_by_role_and_label(Role::Button, "OK").click();
    assert_eq!(title(&mut harness).as_deref(), Some("Sabi"), "у новой модели файла нет");
}

#[test]
fn the_camera_goes_home_when_a_file_is_opened_but_not_for_a_new_model() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("камера-домой");
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    reopen(&mut harness, &fixture.path);
    let home = harness.state().camera_place(0);
    let away = |harness: &mut Harness<'_, App>| {
        let ctx = harness.ctx.clone();
        harness.state_mut().answer_plugin(&["look", "5,12,-30,0,10,0,0,1,0"], &ctx).unwrap();
        harness.run();
        let place = harness.state().camera_place(0);
        assert_ne!(place, home);
        place
    };
    away(&mut harness);
    reopen(&mut harness, &fixture.path);
    assert_eq!(harness.state().camera_place(0), home);

    let place = away(&mut harness);
    run(&mut harness, "Создать");
    press(&mut harness, Role::Button, "OK");
    assert_eq!(harness.state().camera_place(0), place);

    // Из архива модель тоже приходит с камерой в начальном положении.
    reopen(&mut harness, &fixture.path);
    away(&mut harness);
    run(&mut harness, "Архив…");
    click(&mut harness, "Заменить");
    assert_eq!(harness.state().camera_place(0), home);
}

#[test]
fn a_new_model_leaves_the_archive_alone() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("архив-и-новая");
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    reopen(&mut harness, &fixture.path);
    run(&mut harness, "Отложить в архив");
    run(&mut harness, "Создать");
    press(&mut harness, Role::Button, "OK");
    run(&mut harness, "Архив…");
    let rows = harness.get_all_by_role(Role::ListBoxOption).filter_map(|n| n.accesskit_node().label()).filter(|l| l.contains(" | "));
    let rows: Vec<String> = rows.collect();
    assert_eq!(rows.len(), 2, "{rows:?}");
    assert!(rows.iter().all(|l| l.ends_with("образец")), "{rows:?}");
}

#[test]
fn an_effect_beside_the_model_is_taken() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("эффект-рядом");
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    assert!(harness.state().effect_files().is_empty());
    let (fx, cfx) = (fixture.path.with_extension("fx"), fixture.path.with_extension("cfx"));
    fs::write(&cfx, "technique T {}").unwrap();
    reopen(&mut harness, &fixture.path);
    assert_eq!(harness.state().effect_files(), [cfx]);
    fs::write(&fx, "technique T {}").unwrap();
    reopen(&mut harness, &fixture.path);
    assert_eq!(harness.state().effect_files(), std::slice::from_ref(&fx), ".fx важнее");
    // У другой модели своего эффекта нет: остаётся выбранный.
    let other = fixture.dir.join("другая.pmx");
    fs::copy(&fixture.path, &other).unwrap();
    reopen(&mut harness, &other);
    assert_eq!(harness.state().effect_files(), [fx]);
}

#[test]
fn undo_in_the_main_window_shows_what_it_changed() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("отмена-показывает");
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    let pick = |harness: &mut Harness<'_, App>, row: &str| {
        harness.get_by_role_and_label(Role::ListBoxOption, row).click();
        harness.run();
    };
    pick(&mut harness, "1 : голова");
    fill(&mut harness, "Позиция Y", "9");
    pick(&mut harness, "0 : центр");
    press(&mut harness, Role::Tab, "Инфо");
    assert!(!listed(&harness, "1 : голова"));
    command_key(&mut harness, Key::Z);
    assert!(listed(&harness, "1 : голова"), "открыта вкладка костей");
    assert_eq!(pmx(&harness).bones[1].position[1], 8.0);
    assert_eq!(harness.state().selected(List::Bones), Some(1), "выбрана изменённая кость");
    shot(&mut harness, "main_undo_tab");

    // Возврат ведёт туда же.
    press(&mut harness, Role::Tab, "Инфо");
    command_key(&mut harness, Key::Y);
    assert!(listed(&harness, "1 : голова"));

    // Пока последний щелчок был в 3D-виде, вкладка не меняется.
    press(&mut harness, Role::Tab, "Инфо");
    in_view(&mut harness);
    command_key(&mut harness, Key::Z);
    assert_eq!(pmx(&harness).bones[1].position[1], 8.0);
    assert!(!listed(&harness, "1 : голова"));
}

#[test]
fn undo_of_a_removed_body_opens_the_list_of_bodies() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("отмена-удаления");
    let mut harness = open(&fixture.path, "bodies");
    legacy(&mut harness);
    harness.state_mut().select(List::Bodies, Some(1));
    harness.run();
    run(&mut harness, "Удалить выбранное");
    assert_eq!(pmx(&harness).rigid_bodies.len(), 1);
    press(&mut harness, Role::Tab, "Инфо");
    command_key(&mut harness, Key::Z);
    assert_eq!(pmx(&harness).rigid_bodies.len(), 2);
    assert!(harness.query_all_by_label_contains("тело головы").next().is_some(), "открыт список тел");

    // Удалённый материал — правка всей модели: вкладка прежняя.
    press(&mut harness, Role::Tab, "Материалы");
    harness.state_mut().select(List::Materials, Some(1));
    run(&mut harness, "Удалить выбранное");
    assert_eq!(pmx(&harness).materials.len(), 1);
    press(&mut harness, Role::Tab, "Кости");
    command_key(&mut harness, Key::Z);
    assert_eq!(pmx(&harness).materials.len(), 2);
    assert!(listed(&harness, "1 : голова"));
}

#[test]
fn undo_of_the_whole_model_keeps_the_tab() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("отмена-всей-модели");
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    let text = pmx_doc::csv::model(pmx(&harness)).replace("кожа", "сталь");
    let file = fixture.dir.join("модель.csv");
    fs::write(&file, pmx_doc::csv::to_file_bytes(&text)).unwrap();
    harness.state_mut().import_csv(file);
    harness.run();
    command_key(&mut harness, Key::Z);
    assert!(pmx(&harness).materials.iter().all(|m| m.name != "сталь"));
    assert!(listed(&harness, "1 : голова"));
}

#[test]
fn keys_of_the_view_do_nothing_in_the_main_window() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("клавиши-окон");
    let mut harness = open(&fixture.path, "info");
    legacy(&mut harness);
    let bone = at(&harness, [0.0, 8.0, 0.0]);
    // B показывает и выбирает кости, но только когда щёлкали в 3D-виде.
    press(&mut harness, Role::Tab, "Инфо");
    harness.key_press(Key::B);
    harness.run();
    drag(&mut harness, bone, bone);
    assert_eq!(harness.state().selected(List::Bones), None, "в главном окне буква ничего не включает");
    harness.key_press(Key::B);
    harness.run();
    drag(&mut harness, bone, bone);
    assert_eq!(harness.state().selected(List::Bones), Some(1));
}

#[test]
fn keys_that_pmx_editor_never_had_do_nothing() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("лишние-клавиши");
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    harness.get_by_role_and_label(Role::ListBoxOption, "1 : голова").click();
    harness.run();
    fill(&mut harness, "Позиция Y", "9");
    harness.get_by_role_and_label(Role::ListBoxOption, "1 : голова").click();
    harness.run();
    command_key(&mut harness, Key::Z);
    harness.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z);
    harness.run();
    assert_eq!(pmx(&harness).bones[1].position[1], 8.0, "Ctrl+Shift+Z ничего не возвращает");
    harness.key_press(Key::Escape);
    harness.run();
    assert_eq!(harness.state().selected(List::Bones), Some(1), "Escape выбора не снимает");
}

#[test]
fn the_file_version_is_a_setting_and_not_an_edit() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("версия-записи", |p| p.header.additional_uv_count = 2);
    let mut harness = open(&fixture.path, "info");
    legacy(&mut harness);
    run(&mut harness, "Версия файла 2.1");
    assert_eq!((pmx(&harness).header.version, steps(&harness), is_dirty(&harness)), (2.0, 0, false), "сама модель не тронута");
    walk(&mut harness, &["Файл", "Формат сохранения", "Версия PMX"]);
    harness.run();
    shot(&mut harness, "main_version_menu");
    (0..3).for_each(|_| harness.key_press(Key::Escape));
    harness.run();
    // Выбор действует и на модели, открытые потом.
    reopen(&mut harness, &fixture.path);
    for (command, version) in [(None, 2.1), (Some("Версия файла 2.0"), 2.0), (Some("Версия файла: автовыбор"), 2.0)]
    {
        if let Some(command) = command {
            run(&mut harness, command);
        }
        let path = fixture.dir.join("запись.pmx");
        assert!(harness.state_mut().save_as(path.clone()));
        let saved = Pmx::load(&path).unwrap();
        assert_eq!((saved.header.version, saved.header.additional_uv_count), (version, 0));
        assert_eq!((steps(&harness), is_dirty(&harness)), (0, false), "запись не оставляет шага отмены");
    }
}
