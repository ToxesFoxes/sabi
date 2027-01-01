//! Прежний вид Sabi ведёт себя как PMX Editor: main_window.

use super::*;
use eframe::egui::{Event, OutputCommand, ViewportCommand};
use pmx_app::settings::{Layout, Settings};
use pmx_doc::ops::List;

/// Пройти по меню: каждый пункт открывается щелчком. Останавливается через кадр после последнего.
fn walk(harness: &mut Harness<'_, App>, path: &[&str]) {
    for (n, title) in path.iter().enumerate() {
        if n > 0 {
            harness.run();
        }
        // Пункт с отметкой — флажок.
        let rows = [Role::Button, Role::CheckBox].map(|role| harness.query_all_by_role_and_label(role, title).last());
        rows.into_iter().flatten().last().unwrap_or_else(|| panic!("нет пункта «{title}»")).click();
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

/// Настройки человека, работающего в прежнем виде.
fn old_settings(fixture: &Fixture, edit: impl FnOnce(&mut Settings)) -> PathBuf {
    let file = fixture.dir.join("settings.json");
    let mut settings = Settings { layout: Layout::Legacy, welcomed: true, check_updates: false, ..Settings::default() };
    edit(&mut settings);
    settings.save(&file).unwrap();
    file
}

/// Отмечен ли пункт открытого меню.
fn is_marked(harness: &Harness<'_, App>, row: &str) -> bool {
    let row = harness.get_all_by_role_and_label(Role::CheckBox, row).last().unwrap();
    row.accesskit_node().toggled() == Some(eframe::egui::accesskit::Toggled::True)
}

#[test]
fn replacing_vertices_from_a_file_leaves_no_options_in_the_import_window() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("окно-импорта");
    let mut harness = open(&fixture.path, "info");
    legacy(&mut harness);
    harness.state_mut().import_files(vec![fixture.path.clone()], false);
    harness.run_steps(3);
    shot(&mut harness, "main_import");
    let off = |h: &Harness<'_, App>, role, name: &str| h.get_by_role_and_label(role, name).accesskit_node().is_disabled();
    let left = |h: &Harness<'_, App>, role, name: &str| h.get_by_role_and_label(role, name).rect().left();
    assert_eq!(left(&harness, Role::CheckBox, "Контур") - left(&harness, Role::RadioButton, "Другое"), 123.0);
    for (way, sized) in [("Новый", true), ("Добавить", true), ("Поз. Верш/Норм", false), ("Вершины UV", false)]
    {
        press(&mut harness, Role::RadioButton, way);
        assert_eq!(off(&harness, Role::CheckBox, "Контур"), !sized, "{way}");
        assert_eq!(off(&harness, Role::RadioButton, "10 раз"), !sized, "{way}");
    }
}

#[test]
fn nothing_is_written_beside_the_model_and_lost_edits_are_offered_in_a_box() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("копия-в-настройках");
    let home = fixture.dir.join("дом");
    fs::create_dir_all(&home).unwrap();
    let settings = home.join("settings.json");
    fs::rename(old_settings(&fixture, |_| {}), &settings).unwrap();
    let is_copy = |f: &fs::DirEntry| f.file_name().to_string_lossy().ends_with(".autosave.pmx");
    let copies = || fs::read_dir(home.join("spare")).map_or(0, |found| found.flatten().filter(is_copy).count());
    std::thread::sleep(Duration::from_millis(50));
    let mut harness = open_with_settings(&fixture.path, &settings);
    // В проверках 3D-окно стоит поверх главного.
    harness.state_mut().join_windows(true);
    harness.run();
    press(&mut harness, Role::Tab, "Кости");
    harness.get_by_role_and_label(Role::ListBoxOption, "1 : голова").click();
    harness.run();
    fill(&mut harness, "Позиция Y", "9");
    harness.state_mut().write_spare_copy();
    (0..200).take_while(|_| copies() == 0).for_each(|_| std::thread::sleep(Duration::from_millis(10)));
    assert_eq!(copies(), 1);
    assert!(!fixture.path.with_extension("autosave.pmx").exists());
    drop(harness);

    for (answer, height, left) in [("Да", 9.0, 1), ("Нет", 8.0, 0)] {
        let mut harness = open_with_settings(&fixture.path, &settings);
        assert!(harness.state().asked().is_some_and(|text| text.contains("запасная копия")));
        assert!(harness.query_by_label("Вернуть правки").is_none(), "окна нового вида нет");
        shot(&mut harness, "main_spare_copy");
        press(&mut harness, Role::Button, answer);
        assert_eq!(pmx(&harness).bones[1].position[1], height);
        assert_eq!((is_dirty(&harness), copies()), (answer == "Да", left));
        assert_eq!(harness.state().asked(), None);
    }
}

#[test]
fn the_old_look_starts_with_its_windows_and_no_welcome() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("первый-запуск");
    let settings = old_settings(&fixture, |s| s.welcomed = false);
    let harness = open_with_settings(&fixture.path, &settings);
    assert!(harness.query_by_label("Начать работу").is_none());
    assert!(harness.query_all_by_label("Операция:").next().is_some(), "3D-окно открыто сразу");
}

#[test]
fn marks_of_the_menus_start_anew_every_time() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("отметки-меню");
    let settings = old_settings(&fixture, |s| {
        s.habits.no_jumps = true;
        s.watch_textures = true;
    });
    let mut harness = open_with_settings(&fixture.path, &settings);
    assert!(!harness.state().settings().habits.no_jumps && !harness.state().settings().watch_textures);
    run(&mut harness, "Версия файла 2.1");
    assert!(!harness.state().settings().habits.fits_version);
    drop(harness);
    let mut harness = open_with_settings(&fixture.path, &settings);
    assert!(harness.state().settings().habits.fits_version);
    // Новый вид помнит свои.
    run(&mut harness, "Вид как в PMX Editor");
    let now = harness.state().settings();
    assert!(now.layout == Layout::New && now.habits.no_jumps && now.watch_textures);
    let written = Settings::load(&settings);
    assert!(written.habits.no_jumps && written.watch_textures);
}

#[test]
fn slow_lists_are_asked_about_once() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("медленные-списки");
    let mut harness = open(&fixture.path, "info");
    legacy(&mut harness);
    let path = |row| ["Правка", "Списки", "Отображать выделение", row];
    // Отказ ничего не запоминает.
    for (answer, on) in [("Нет", false), ("Да", true)] {
        walk(&mut harness, &path("Вершин"));
        harness.run();
        press(&mut harness, Role::Button, answer);
        assert_eq!(harness.state().settings().habits.lists_follow[0], on);
    }
    for (row, n, on) in [("Полигонов", 1, true), ("Вершин", 0, false), ("Вершин", 0, true)] {
        walk(&mut harness, &path(row));
        harness.run();
        assert_eq!(harness.state().asked(), None);
        assert_eq!(harness.state().settings().habits.lists_follow[n], on, "{row}");
    }
}

#[test]
fn menu_rows_show_and_hide_the_tag_editor_and_the_view() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("окна-из-меню");
    let settings = old_settings(&fixture, |_| {});
    let mut harness = open_with_settings(&fixture.path, &settings);
    let tags = |h: &Harness<'_, App>| h.query_by_role_and_label(Role::TextInput, "Имя тега").is_some();
    let view = |h: &Harness<'_, App>| h.query_all_by_label("Операция:").next().is_some();
    // В проверках 3D-окно стоит поверх главного.
    harness.state_mut().join_windows(true);
    harness.run();
    for shown in [true, false] {
        walk(&mut harness, &["Правка", "Редактор тегов…"]);
        harness.run_steps(4);
        assert_eq!(tags(&harness), shown);
        walk(&mut harness, &["Правка"]);
        harness.run();
        assert_eq!(is_marked(&harness, "Редактор тегов…"), shown);
        if shown {
            shot(&mut harness, "main_tags_marked");
        }
        harness.key_press(Key::Escape);
        harness.run();
    }
    // Своё 3D-окно есть, только когда окна порознь.
    drop(harness);
    let mut harness = open_with_settings(&fixture.path, &settings);
    for shown in [false, true] {
        run(&mut harness, "3D-окно");
        harness.run_steps(4);
        assert_eq!(view(&harness), shown);
        harness.get_by_role_and_label(Role::Button, "Вид").click_accesskit();
        harness.run();
        assert_eq!(is_marked(&harness, "3D Редактор PMX…"), shown);
        harness.get_by_role_and_label(Role::Button, "Вид").click_accesskit();
        harness.run();
    }
}

#[test]
fn several_tables_are_taken_in_one_step() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("несколько-csv");
    let mut harness = open(&fixture.path, "info");
    legacy(&mut harness);
    let before = pmx(&harness).clone();
    let text = pmx_doc::csv::model(&before);
    let files: Vec<PathBuf> = [("а.csv", "кожа", "сталь"), ("б.csv", "голова", "шляпа")]
        .into_iter()
        .map(|(name, from, to)| {
            let file = fixture.dir.join(name);
            fs::write(&file, pmx_doc::csv::to_file_bytes(&text.replace(from, to))).unwrap();
            file
        })
        .collect();
    harness.state_mut().import_files(files, false);
    harness.run();
    let p = pmx(&harness);
    assert!(p.materials.iter().any(|m| m.name == "сталь") && p.bones.iter().any(|b| b.name == "шляпа"));
    assert_eq!(steps(&harness), 1);
    undo(&mut harness);
    assert_eq!(*pmx(&harness), before);
}

#[test]
fn file_windows_offer_the_formats_of_pmx_editor() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("виды-файлов");
    let mut harness = open(&fixture.path, "info");
    legacy(&mut harness);
    let titles = |kinds: Vec<(String, Vec<String>)>| kinds.into_iter().map(|(title, _)| title).collect::<Vec<_>>();
    let (import, export) = (harness.state().import_kinds(), harness.state().export_kinds());
    assert_eq!(import[0].1, ["pmx", "pmd", "x", "psk"]);
    let obj = "Alias Wavefront OBJ File (*.obj)";
    let wanted = ["PMX／PMD／X／PSK (*.pmx;*.pmd;*.x;*.psk)", "BMP (*.bmp)", "JPG (*.jpg)", "PNG (*.png)", obj, "Все файлы"];
    assert_eq!(titles(import), wanted);
    assert_eq!(titles(export), ["PMX／PMD／X (*.pmx;*.pmd;*.x)", obj, "Все файлы"]);
    // Чего экспорт не умеет, то он пропускает без окна.
    harness.state_mut().export_file(fixture.dir.join("модель.txt"));
    harness.run();
    assert!(harness.query_by_label("Регулировка размера").is_none());
    harness.state_mut().export_file(fixture.dir.join("модель.x"));
    harness.run();
    assert!(harness.query_by_label("Регулировка размера").is_some());
}

#[test]
fn a_motion_dropped_on_the_main_window_does_nothing() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("брошенное-движение");
    let mut harness = open(&fixture.path, "info");
    legacy(&mut harness);
    for name in ["танец.vmd", "поза.vpd"] {
        let file = fixture.dir.join(name);
        fs::write(&file, "не движение").unwrap();
        harness.state_mut().import_files(vec![file], false);
        harness.run();
        assert_eq!(harness.state().last_error(), None, "{name} даже не читают");
    }
}

#[test]
fn export_to_pmd_says_nothing_about_what_was_left_out() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("экспорт-молча", |p| p.bones[1].name = "очень длинное имя этой кости".into());
    let mut harness = open(&fixture.path, "info");
    let file = fixture.dir.join("модель.pmd");
    assert!(harness.state_mut().export(file.clone()));
    harness.run();
    click(&mut harness, "Хорошо");
    legacy(&mut harness);
    assert!(harness.state_mut().export(file));
    harness.run();
    assert!(harness.query_by_label("Хорошо").is_none());
}

#[test]
fn the_title_of_the_view_names_the_mode() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("режим-в-заголовке");
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    assert_eq!(harness.state().view_title(), "3D Редактор PMX");
    for (command, mode) in [("Кисть весов", "-Рисование веса/UV-"), ("Нож", "-Правка ножом-")] {
        run(&mut harness, command);
        if command == "Кисть весов" {
            press(&mut harness, Role::Button, "Пуск");
        }
        assert_eq!(harness.state().view_title(), format!("3D Редактор PMX {mode}"));
        if command == "Кисть весов" {
            press(&mut harness, Role::Button, "Пуск");
        } else {
            run(&mut harness, command);
        }
        assert_eq!(harness.state().view_title(), "3D Редактор PMX");
    }
    harness.get_by_role_and_label(Role::ListBoxOption, "1 : голова").click();
    harness.run();
    fill(&mut harness, "Позиция Y", "9");
    run(&mut harness, "Нож");
    assert_eq!(harness.state().view_title(), "3D Редактор PMX -Правка ножом- *");
}

#[test]
fn a_copy_of_the_program_takes_a_pmd_file_too() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("копия-pmd");
    let pmd = fixture.dir.join("старая.pmd");
    fs::write(&pmd, sample_pmd().to_bytes()).unwrap();
    let mut harness = open(&pmd, "bones");
    legacy(&mut harness);
    harness.get_all_by_role(Role::ListBoxOption).next().unwrap().click();
    harness.run();
    fill(&mut harness, "Позиция Y", "9");
    walk(&mut harness, &["Файл", "Открыть копию программы…"]);
    harness.run();
    assert!(harness.state().asked().is_some_and(|text| text.contains("сохранённый файл")), "{:?}", harness.state().asked());
}
