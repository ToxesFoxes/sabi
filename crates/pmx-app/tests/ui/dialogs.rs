//! Прежний вид Sabi ведёт себя как PMX Editor: dialogs.

#[allow(unused_imports)]
use super::*;

fn value(h: &Harness<'_, App>, name: &str) -> String {
    h.get_by_role_and_label(Role::TextInput, name).value().unwrap_or_default()
}

/// Ответить на вопрос или закрыть сообщение с этим текстом.
fn answer(h: &mut Harness<'_, App>, text: &str, button: &str) {
    assert_eq!(h.state().asked(), Some(text));
    press(h, Role::Button, button);
}

#[test]
fn tags_are_written_and_erased_like_in_pmx_editor() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("теги", |p| p.info.comment_en = "a\r\n<README>x</readme> b\r\n<readme></readme>".into());
    let mut harness = open(&fixture.path, "materials");
    legacy(&mut harness);
    let h = &mut harness;
    h.state_mut().select(List::Materials, Some(0));
    run(h, "Теги модели…");
    assert!(h.get_by_role_and_label(Role::RadioButton, "Материал").accesskit_node().is_disabled());
    let before = pmx(h).clone();

    press(h, Role::Button, "Очистить");
    answer(h, "Удалить из текста все такие теги?", "Нет");
    assert_eq!(pmx(h), &before);
    press(h, Role::Button, "Очистить");
    answer(h, "Удалить из текста все такие теги?", "Да");
    answer(h, "Теги удалены.", "OK");
    assert_eq!(pmx(h).info.comment_en, "a\r\n b\r\n");
    press(h, Role::Button, "Очистить");
    answer(h, "Такого тега в тексте нет.", "OK");

    // Строка тега следует за набранным без Enter, а знаки в имени любые.
    fill(h, "Имя тега", "a<b");
    fill(h, "Значение тега", "текст");
    assert_eq!(value(h, "Готовая строка"), "<a<b>текст</a<b>");
    shot(h, "теги-поля");
    let line = h.get_by_role_and_label(Role::TextInput, "Готовая строка").rect().left_center() + eframe::egui::vec2(20.0, 0.0);
    h.hover_at(line);
    h.run();
    for pressed in [true, false, true, false] {
        let click = eframe::egui::Event::PointerButton {
            pos: line,
            button: eframe::egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        h.input_mut().events.push(click);
    }
    // Один кадр: скопированное видно только в нём.
    h.step();
    let copied = h
        .output()
        .platform_output
        .commands
        .iter()
        .any(|c| matches!(c, eframe::egui::OutputCommand::CopyText(t) if t == "<a<b>текст</a<b>"));
    assert!(copied, "двойной щелчок копирует строку");
    h.run();
    press(h, Role::RadioButton, "Комменты (JP)");
    press(h, Role::Button, "Добавить теги");
    answer(h, "Выполнено.", "OK");
    assert_eq!(pmx(h).info.comment, "\r\n<a<b>текст</a<b>");

    // Стрелка берёт значение из списка, в котором ничего нет.
    press(h, Role::Button, "↑");
    assert_eq!(value(h, "Значение тега"), "");
    h.get_by_role_and_label(Role::TextInput, "Имя тега").focus();
    h.run();
    command_key(h, Key::A);
    h.key_press(Key::Backspace);
    h.run();
    assert_eq!(value(h, "Готовая строка"), "");
    let before = pmx(h).clone();
    press(h, Role::Button, "Очистить");
    assert_eq!(h.state().asked(), None, "без имени стирать нечего");
    press(h, Role::Button, "Добавить теги");
    answer(h, "Параметры заданы неверно.", "OK");
    assert_eq!(pmx(h), &before);

    assert!(h.state().is_command_on("Теги модели…"));
    run(h, "Теги модели…");
    assert!(h.query_by_role_and_label(Role::TextInput, "Имя тега").is_none(), "пункт меню и закрывает окно");
}

/// Открыть или добавить файл через окно импорта.
fn import(h: &mut Harness<'_, App>, path: &Path, way: &str) {
    h.state_mut().import_files(vec![path.to_owned()], false);
    h.run();
    press(h, Role::RadioButton, way);
    press(h, Role::Button, "OK");
}

/// Что показывает окно «прочти меня», если оно открыто.
fn paper(h: &Harness<'_, App>) -> Option<String> {
    h.query_by_role_and_label(Role::TextInput, "Текст файла").map(|n| n.value().unwrap_or_default())
}

#[test]
fn the_readme_of_a_model_is_shown_when_it_is_taken() {
    let Some(_gpu) = gpu_slot() else { return };
    let plain = Fixture::new("без-прочти");
    let tags = "<readme>прочти.txt</readme><readme>нет.txt</readme><readme>пуск.EXE</readme>\r\n<readme>вид.html</readme>";
    let fixture = Fixture::with("прочти", |p| p.info.comment_en = tags.into());
    std::fs::write(fixture.dir.join("пуск.EXE"), "").unwrap();
    std::fs::write(fixture.dir.join("вид.html"), "").unwrap();
    let mut harness = open(&plain.path, "info");
    legacy(&mut harness);
    let h = &mut harness;
    for way in ["Новый", "Добавить", "Вершины UV"] {
        std::fs::write(fixture.dir.join("прочти.txt"), mmd_format::text::encode_sjis_text("初音\r\nミク").unwrap()).unwrap();
        import(h, &fixture.path, way);
        assert_eq!(paper(h).unwrap(), "初音\nミク", "{way}");
        assert_eq!(h.state().asked(), None, "второй файл ждёт, пока закроют первый");
        if way == "Новый" {
            shot(h, "прочти-меня");
            // Тот же файл в другой кодировке: сам он перечитывается.
            std::fs::write(fixture.dir.join("прочти.txt"), "привет").unwrap();
            h.get_by(|n| n.role() == Role::ComboBox && n.value().as_deref() == Some("ShiftJIS")).click();
            h.run();
            h.get_by_label("UTF8").click();
            h.run();
            assert_eq!(paper(h).unwrap(), "привет");
        }
        press(h, Role::Button, "OK");
        assert!(paper(h).is_none());
        let page = fixture.dir.join("вид.html");
        let question =
            format!("В теге <readme> указан не текстовый файл.\n\n{}\n\nОткрыть его? ※Файл может оказаться вредоносным.", page.display());
        answer(h, &question, "Нет");
        assert_eq!((h.state().asked(), h.state().last_error()), (None, None), "о программах не спрашивают");
    }
    // Открытие файла идёт в фоне, но кончается тем же.
    let ctx = h.ctx.clone();
    h.state_mut().open(fixture.path.clone(), &ctx);
    while h.state().is_loading() {
        h.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    h.run();
    assert!(paper(h).is_some());
}

/// Строка меню «Правка» главного окна: сначала подменю, потом пункт.
fn edit_row(h: &mut Harness<'_, App>, list: &str, row: &str) {
    for label in ["Правка", list, row] {
        press(h, Role::Button, label);
    }
}

#[test]
fn a_number_is_asked_in_the_box_of_pmx_editor() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("число");
    let mut harness = open(&fixture.path, "info");
    legacy(&mut harness);
    let h = &mut harness;
    h.state_mut().pick_vertices(0..2);
    let edge = |h: &Harness<'_, App>| pmx(h).vertices[0].edge_scale;
    let places = |h: &Harness<'_, App>, title: &str| {
        let text = h.get_by_role_and_label(Role::TextInput, title).rect();
        let button = |name| {
            let r = h.get_by_role_and_label(Role::Button, name).rect();
            let at = r.min - text.min;
            [at.x, at.y, r.width(), r.height()].map(f32::round)
        };
        (text.width().round(), button("OK"), button("Отмена"))
    };
    let title = "Множитель контура";
    run(h, "Толщина контура вершин…");
    assert_eq!(value(h, title), "1.0");
    assert_eq!(places(h, title), (140.0, [14.0, 35.0, 60.0, 23.0], [80.0, 35.0, 60.0, 23.0]));
    shot(h, "вопрос-контур");
    // Предложенное выделено: набранное его заменяет. Escape окошко не закрывает.
    h.get_by_role_and_label(Role::TextInput, title).type_text("-2,5");
    h.run();
    h.key_press(Key::Escape);
    h.run();
    assert_eq!(value(h, title), "-2,5");
    h.key_press(Key::Enter);
    h.run();
    assert_eq!((edge(h), h.state().asked()), (-2.5, None), "отрицательное тоже годится");
    run(h, "Толщина контура вершин…");
    h.get_by_role_and_label(Role::TextInput, title).type_text("много");
    h.key_press(Key::Enter);
    h.run();
    assert_eq!((edge(h), h.state().asked()), (-2.5, None));
    // Tab доходит до «Отмены», и Enter нажимает её.
    run(h, "Толщина контура вершин…");
    h.get_by_role_and_label(Role::TextInput, title).type_text("7");
    h.run();
    for key in [Key::Tab, Key::Tab, Key::Enter] {
        h.key_press(key);
        h.run();
    }
    assert_eq!((edge(h), h.state().asked()), (-2.5, None));

    let title = "Наибольшее расстояние";
    run(h, "Слить близкие вершины…");
    assert_eq!(places(h, title), (255.0, [129.0, 35.0, 60.0, 23.0], [195.0, 35.0, 60.0, 23.0]));
    shot(h, "вопрос-расстояние");
    press(h, Role::Button, "Отмена");
    h.state_mut().select(List::Bones, Some(0));
    run(h, "Сила сглаживания веса…");
    assert_eq!(places(h, "Коэффициент сглаживания"), (285.0, [159.0, 35.0, 60.0, 23.0], [225.0, 35.0, 60.0, 23.0]));
    shot(h, "вопрос-сглаживание");
    press(h, Role::Button, "Отмена");

    // Одно число и у наших команд спрашивает такое же окошко.
    run(h, "Размер модели…");
    assert_eq!(value(h, "Размер модели"), "1");
    shot(h, "вопрос-размер");
    h.get_by_role_and_label(Role::TextInput, "Размер модели").type_text("2");
    press(h, Role::Button, "OK");
    assert_eq!(pmx(h).vertices[1].position, [-10.0, 20.0, 0.0]);
}

#[test]
fn repairs_of_the_edit_menu_count_like_pmx_editor() {
    use mmd_format::pmx::Skinning;
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("починка", |p| {
        p.vertices[0].skinning = Skinning::Bdef2 { bones: [8, 9], weight: 0.25 };
        p.vertices[1].normal = [0.0, 0.0, -1.05];
        p.vertices[2].normal = [0.0, 0.0, -2.0];
        p.vertices[3].normal = [0.0; 3];
    });
    let mut harness = open(&fixture.path, "info");
    legacy(&mut harness);
    let h = &mut harness;
    edit_row(h, "Вершины", "Исправить кости");
    answer(h, "Вы хотите исправить кости без ссылок?", "Да");
    answer(h, "2 исправлено веса костей", "OK");
    assert_eq!(pmx(h).vertices[0].skinning, Skinning::Bdef2 { bones: [0, 0], weight: 0.25 });

    let question = "Проверить нормали вершин? (Вы можете отрегулировать длину вектора во время осмотра)";
    edit_row(h, "Вершины", "Исправить нормали");
    answer(h, question, "Да");
    answer(h, "Ошибок нормалей 1 найдено. Исправить?", "Нет");
    let normals = [1, 2, 3].map(|v| pmx(h).vertices[v].normal);
    assert_eq!(normals, [[0.0, 0.0, -1.05], [0.0, 0.0, -1.0], [0.0; 3]], "длину правят молча");
    edit_row(h, "Вершины", "Исправить нормали");
    answer(h, question, "Да");
    answer(h, "Ошибок нормалей 1 найдено. Исправить?", "Да");
    answer(h, "Исправлено.", "OK");
    assert_eq!(pmx(h).vertices[3].normal, [0.0, 0.0, -1.0]);
    edit_row(h, "Вершины", "Исправить нормали");
    answer(h, question, "Да");
    answer(h, "Ошибки нормалей не могут быть проверены.", "OK");
}

#[test]
fn similar_objects_are_merged_like_in_pmx_editor_but_not_unnamed_ones() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("слияния", |p| {
        p.materials[1].ambient = [0.75, 0.0, 0.0];
        p.bones.iter_mut().for_each(|b| b.name = "кость".into());
        p.morphs.push(p.morphs[0].clone());
        // Безымянные объекты одноимёнными не считаются.
        let (mut bone, mut morph) = (p.bones[0].clone(), p.morphs[0].clone());
        (bone.name, morph.name) = Default::default();
        p.bones.extend([bone.clone(), bone]);
        p.morphs.extend([morph.clone(), morph]);
    });
    let mut harness = open(&fixture.path, "info");
    legacy(&mut harness);
    let h = &mut harness;
    edit_row(h, "Материалы", "Объединить схожие");
    answer(h, "Объединить похожие материалы?", "Да");
    answer(h, "Похожий материал не найден.", "OK");
    for (typed, left) in [("буквы", 2), ("0.25", 2), ("0.3", 1)] {
        edit_row(h, "Материалы", "Объединить с похожим цветом");
        h.get_by_role_and_label(Role::TextInput, "Объединить материалы с похожим цветом?").type_text(typed);
        h.key_press(Key::Enter);
        h.run();
        if left == 2 {
            answer(h, "Похожий материал не найден.", "OK");
        }
        assert_eq!(pmx(h).materials.len(), left, "{typed}");
    }

    edit_row(h, "Кости", "Объединить с похожим именем");
    answer(h, "Кости с похожим именем 2 найдено. Объединить?", "Да");
    assert_eq!(pmx(h).bones.len(), 3);
    edit_row(h, "Морфы", "Объединить со схожим именем");
    answer(h, "Морфы с одинаковым именем: 2. Объединить? (Сливаются только морфы одного вида)", "Да");
    assert_eq!((pmx(h).morphs.len(), h.state().asked()), (3, None));
    edit_row(h, "Кости", "Объединить с похожим именем");
    edit_row(h, "Морфы", "Объединить со схожим именем");
    assert_eq!((pmx(h).bones.len(), pmx(h).morphs.len(), h.state().asked()), (3, 3, None), "объединять больше нечего");
}

#[test]
fn bone_rows_of_the_edit_menu_follow_pmx_editor() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("концы", |p| {
        let tip = Bone { name: "腕先".into(), parent: 0, position: [0.0, 12.0, 0.0], tail_offset: [0.0, 0.0, -1.0], ..Bone::default() };
        p.bones.push(tip);
        p.vertices[0].skinning = mmd_format::pmx::Skinning::Bdef1 { bone: 2 };
        for bone in &mut p.bones[..2] {
            bone.flags.set(BoneFlags::TAIL_IS_BONE, true);
            bone.tail_bone = 2;
        }
        p.bones[1].name = "左つま先".into();
    });
    let mut harness = open(&fixture.path, "info");
    legacy(&mut harness);
    let h = &mut harness;
    let toe = pmx(h).bones[1].clone();
    edit_row(h, "Кости", "Скрыть");
    let question = "Скрыть кости «…先»?\n※ Они же перестанут показывать на другие кости. Носки «(左右)つま先» остаются как есть.";
    shot(h, "скрыть-концы");
    answer(h, question, "Да");
    assert_eq!(pmx(h).bones[1], toe, "носок не тронут");
    let tip = &pmx(h).bones[2];
    assert_eq!((tip.flags.contains(BoneFlags::VISIBLE), tip.tail_offset), (false, [0.0, 0.0, -1.0]));
    assert!(!tip.flags.contains(BoneFlags::TAIL_IS_BONE));

    let question =
        "Заменить смещением кости «…先» — скрытые и не нужные ни как родитель, ни как источник, ни для IK? (Сами кости будут удалены)";
    edit_row(h, "Кости", "Убрать с привязок со смещением");
    answer(h, question, "Да");
    answer(h, "1 костей изменено.", "OK");
    assert_eq!(pmx(h).bones.len(), 2, "вершина кость не удержала");

    edit_row(h, "Кости", "Добавить к привязкам со смещением");
    answer(h, "Вернуть вместо смещений скрытые кости «…先»?", "Да");
    answer(h, "2 добавлено костей.", "OK");
    let name = pmx(h).bones[0].name.clone();
    assert_eq!(pmx(h).bones[2].name, format!("{name}Цель"));

    edit_row(h, "Кости", "Сортировать");
    answer(h, "Все кости уже на одном уровне деформации.", "OK");
    for question in ["Добавить общую родительскую кость?", "Уже существует. Добавить?"] {
        edit_row(h, "Кости", "Добавить главную");
        answer(h, question, "Да");
        assert_eq!(pmx(h).bones[0].name, "Все родители");
    }

    let single = Fixture::with("одна-кость", |p| {
        p.bones.truncate(1);
        p.bones[0].tail_bone = -1;
    });
    let mut harness = open(&single.path, "info");
    legacy(&mut harness);
    edit_row(&mut harness, "Кости", "Сортировать");
    assert_eq!(harness.state().asked(), None, "одну кость сортировать нечего");
}

#[test]
fn materials_are_chosen_by_the_mask_only_while_it_works_by_materials() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("по-маске");
    let mut harness = open(&fixture.path, "info");
    legacy(&mut harness);
    let h = &mut harness;
    edit_row(h, "Материалы", "Выбрать по маске");
    assert_eq!(h.state().selected_all(List::Materials), [0, 1]);
    assert!(h.query_by_role_and_label(Role::TextInput, "Имя материала").is_none(), "вкладка прежняя");
    h.state_mut().select(List::Materials, Some(1));
    run(h, "Маскировка…");
    press(h, Role::RadioButton, "Нормально");
    run(h, "Маскировка…");
    edit_row(h, "Материалы", "Выбрать по маске");
    assert_eq!(h.state().selected_all(List::Materials), [1]);
}

#[test]
fn bodies_joints_and_operation_bones_are_made_like_in_pmx_editor() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("на-костях", |p| {
        p.bones[1].name_en = "head".into();
        (p.bones[1].layer, p.bones[1].inherit_ratio) = (2, 1.0);
    });
    let mut harness = open(&fixture.path, "info");
    legacy(&mut harness);
    let h = &mut harness;
    h.state_mut().select(List::Bones, Some(1));
    let (name, frames) = (pmx(h).bones[1].name.clone(), pmx(h).display_frames.iter().map(|f| f.items.len()).sum::<usize>());
    let ctx = h.ctx.clone();
    assert!(h.state_mut().run_command("Тела и соединения на костях", &ctx));
    h.run();
    while let Some(button) = h.state().asked().map(|_| "Да") {
        press(h, Role::Button, button);
    }
    let (body, joint) = (pmx(h).rigid_bodies.last().unwrap(), pmx(h).joints.last().unwrap());
    assert_eq!((&body.name, body.name_en.as_str(), &joint.name, joint.name_en.as_str()), (&name, "", &name, ""));

    run(h, "Операционные кости");
    answer(h, "Добавить к выбранным костям операционные?\nКости, которые уже наследуют движение, останутся как есть.", "Да");
    let p = pmx(h);
    assert_eq!((p.bones[1].name.clone(), p.bones[1].layer, p.bones[2].layer), (format!("{name}_op"), 0, 2));
    assert_eq!(p.display_frames.iter().map(|f| f.items.len()).sum::<usize>(), frames, "в рамки рычаг не попадает");
}

#[test]
fn faces_cut_into_a_new_material_part_at_every_corner() {
    let Some(_gpu) = gpu_slot() else { return };
    // Две выбранные грани сходятся в вершине, общей с третьей.
    let fixture = Fixture::with("усечь", |p| {
        p.vertices.push(Vertex { position: [9.0, 9.0, 0.0], ..p.vertices[3].clone() });
        p.faces = vec![0, 1, 2, 0, 2, 3, 0, 3, 4];
        p.materials.truncate(1);
        p.materials[0].index_count = 9;
    });
    let mut harness = open(&fixture.path, "info");
    legacy(&mut harness);
    let h = &mut harness;
    view::only_kinds(h, [true, true, false, false, false]);
    h.state_mut().pick_vertices(0..4);
    run(h, "Усечь, оторвав вершины");
    answer(h, "Отделение полигонов (и вершин) в новый материал. Продолжить?", "Да");
    // Общие с третьей гранью — 0 и 3; нулевая стоит в двух выбранных гранях.
    assert_eq!(pmx(h).vertices.len(), 5 + 3);
    assert_eq!(pmx(h).faces, [0, 3, 4, 5, 1, 2, 6, 2, 7]);
}

#[test]
fn saving_under_another_extension_and_failures_speak_like_pmx_editor() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("расширение");
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    let h = &mut harness;
    let other = fixture.dir.join("модель.dat");
    let question = "Расширение файла — не .pmx. Всё равно сохранить?";
    for (button, saved) in [("Нет", false), ("Да", true)] {
        assert!(!h.state_mut().save_chosen(other.clone()));
        h.run();
        assert!(!other.exists());
        answer(h, question, button);
        assert_eq!(other.exists(), saved);
    }
    assert!(h.state_mut().save_chosen(fixture.dir.join("модель.PMX")), "регистр неважен");

    let failed = |h: &mut Harness<'_, App>, text: &str| {
        h.run();
        let error = h.state().last_error().unwrap_or_default().to_owned();
        assert!(error.starts_with(text), "{error}");
        press(h, Role::Button, "OK");
    };
    let nowhere = fixture.dir.join("нет такой папки").join("файл.pmx");
    assert!(!h.state_mut().save_chosen(nowhere.clone()));
    failed(h, "Не удалось сохранить\n");
    assert!(!h.state_mut().export_csv(nowhere.clone()));
    failed(h, "Не удалось сохранить.\n");
    h.state_mut().import_csv(nowhere.clone());
    failed(h, "Не удалось сохранить.\n");
    h.state_mut().load_rows(&nowhere);
    failed(h, "Не удалось добавить или обновить.\n");

    // Меню списка берёт из файла только его строки.
    let table = fixture.dir.join("всё.csv");
    assert!(h.state_mut().export_csv(table.clone()));
    let text = pmx_doc::csv::from_file_bytes(&std::fs::read(&table).unwrap());
    let (bone, body) = (pmx(h).bones[0].name.clone(), pmx(h).rigid_bodies[0].name.clone());
    let text = text.replace(&format!("\"{bone}\""), "\"новая\"").replace(&format!("\"{body}\""), "\"новое\"");
    std::fs::write(&table, pmx_doc::csv::to_file_bytes(&text)).unwrap();
    let (bones, bodies) = (pmx(h).bones.len(), pmx(h).rigid_bodies.len());
    h.state_mut().load_rows(&table);
    h.run();
    assert_eq!((pmx(h).bones.len(), pmx(h).rigid_bodies.len()), (bones + 1, bodies));
}

#[test]
fn the_material_morph_editor_holds_the_rest_of_the_program() {
    use mmd_format::pmx::{MaterialOp, MorphOffsets};
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("морф-материала", |p| {
        let mut made = p.clone();
        made.morphs[0].offsets = MorphOffsets::Material(Vec::new());
        pmx_doc::ops::classic::add_offset(&mut made, 0);
        p.morphs[0] = made.morphs[0].clone();
    });
    let mut harness = open(&fixture.path, "morphs");
    legacy(&mut harness);
    let h = &mut harness;
    h.state_mut().select(List::Morphs, Some(0));
    h.run();
    run(h, "Открыть редактор морфа");
    assert_eq!(h.query_all_by_role_and_label(Role::Button, "Сброс").count(), 1);
    shot(h, "материал-морфа");
    press(h, Role::Button, "-> 0 <-");
    press(h, Role::RadioButton, "Добав");
    // Клавиши главного окна ждут, пока открыто окошко.
    let before = h.state().selected_all(List::Morphs);
    h.key_press(Key::Delete);
    h.run();
    assert_eq!((pmx(h).morphs.len(), h.state().selected_all(List::Morphs), h.state().asked()), (1, before, None));
    assert!(!is_dirty(h));
    press(h, Role::Button, "OK");
    let MorphOffsets::Material(rows) = &pmx(h).morphs[0].offsets else { panic!() };
    assert_eq!((rows[0].op, rows[0].diffuse), (MaterialOp::Add, [0.0; 4]));
}

fn off(h: &Harness<'_, App>, role: Role, name: &str) -> bool {
    h.get_by_role_and_label(role, name).accesskit_node().is_disabled()
}

#[test]
fn the_import_and_export_windows_open_the_fields_of_pmx_editor() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("окна-импорта");
    let mut harness = open(&fixture.path, "info");
    legacy(&mut harness);
    let h = &mut harness;
    h.state_mut().import_files(vec![fixture.path.clone()], false);
    h.run();
    press(h, Role::RadioButton, "Добавить");
    let checks = ["Автоименование костей", "Выравнивание костей"];
    assert!(checks.iter().all(|c| !off(h, Role::CheckBox, c)), "кости выравнивают у любых файлов, не только .x");
    assert!(!off(h, Role::RadioButton, "10 раз"));
    shot(h, "импорт-добавить");
    press(h, Role::RadioButton, "Поз. Верш/Норм");
    assert!(checks.iter().all(|c| off(h, Role::CheckBox, c)) && !off(h, Role::RadioButton, "10 раз"));
    press(h, Role::Button, "Отмена");

    h.state_mut().export_file(fixture.dir.join("другой.pmx"));
    h.run();
    for name in ["Выбрать", "10х", "1／10х"] {
        assert!(h.query_by_role_and_label(Role::RadioButton, name).is_some(), "{name}");
    }
    assert!(h.query_by_role_and_label(Role::CheckBox, "Грань").is_some());
    shot(h, "экспорт-окно");
    press(h, Role::Button, "Cancel");
}

#[test]
fn opening_an_x_file_asks_for_its_size() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("размер-x", |p| p.materials[0].edge_size = 1.0);
    let mut harness = open(&fixture.path, "info");
    let x = fixture.dir.join("ящик.x");
    assert!(harness.state_mut().export(x.clone()));
    let tall = |h: &Harness<'_, App>| pmx(h).vertices.iter().map(|v| v.position[1]).fold(0.0, f32::max);
    let was = tall(&harness);
    legacy(&mut harness);
    let h = &mut harness;
    let take = |h: &mut Harness<'_, App>| {
        let ctx = h.ctx.clone();
        h.state_mut().open(x.clone(), &ctx);
        h.run();
        assert!(off(h, Role::RadioButton, "Новый") && off(h, Role::RadioButton, "Добавить"));
        assert!(
            h.get_by_role_and_label(Role::RadioButton, "10 раз").accesskit_node().toggled() == Some(eframe::egui::accesskit::Toggled::True)
        );
    };
    let wait = |h: &mut Harness<'_, App>| {
        for _ in 0..500 {
            h.step();
            if !h.state().is_loading() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        h.run();
    };
    take(h);
    shot(h, "размер-x");
    press_now(h, "OK");
    wait(h);
    assert!((tall(h) - was).abs() < 1e-3, "десять раз — то же, что в файле на диске до записи: {}", tall(h));
    assert!(pmx(h).materials.iter().all(|m| m.edge_size == 10.0), "без галочки контур растёт");
    take(h);
    press_now(h, "Отмена");
    wait(h);
    assert!((tall(h) - was / 10.0).abs() < 1e-3, "отказ — размер 1: {}", tall(h));
}

#[test]
fn small_windows_forget_their_state_and_hold_the_program() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("мелкие-заново", |p| p.materials[1].index_count = 3);
    let mut harness = open(&fixture.path, "materials");
    legacy(&mut harness);
    let h = &mut harness;
    run(h, "Имена…");
    press(h, Role::RadioButton, "Мат.");
    run(h, "Закрыть дополнительные окна");
    run(h, "Имена…");
    shot(h, "имена-заново");
    let chosen = |h: &Harness<'_, App>, name: &str| {
        h.get_by_role_and_label(Role::RadioButton, name).accesskit_node().toggled() == Some(eframe::egui::accesskit::Toggled::True)
    };
    assert!(chosen(h, "Кости") && !chosen(h, "Мат."));
}

#[test]
fn a_long_edit_shows_the_state_window_first() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("состояние", |p| {
        let near = p.vertices[0].clone();
        p.vertices.push(near);
    });
    let mut harness = open(&fixture.path, "info");
    legacy(&mut harness);
    let h = &mut harness;
    h.state_mut().pick_vertices(0..5);
    run(h, "Слить близкие вершины…");
    press_now(h, "OK");
    let mut seen = false;
    for _ in 0..3 {
        if h.state().busy_with() == Some("Обработка") && !seen {
            seen = true;
            assert_eq!(pmx(h).vertices.len(), 5, "пока окошко показывают, правки ещё нет");
            h.step();
            shot(h, "состояние");
        }
        h.step();
    }
    h.run();
    assert!(seen);
    assert_eq!((h.state().busy_with(), pmx(h).vertices.len()), (None, 4));
}

#[test]
fn old_texts_of_questions_and_buttons_are_back() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("тексты", |p| p.display_frames[1].items.clear());
    let mut harness = open(&fixture.path, "info");
    legacy(&mut harness);
    let h = &mut harness;
    edit_row(h, "Морфы", "Нормализовать");
    answer(h, "Нормализовать рамку «表情»? (Только морфы вершин)", "Да");
    answer(h, "Лишних записей: 0, недостающих: 1 было исправлено.", "OK");
}

#[test]
fn all_weights_are_normalized_like_in_pmx_editor() {
    use mmd_format::pmx::Skinning;
    let Some(_gpu) = gpu_slot() else { return };
    let four = Skinning::Bdef4 { bones: [0, 1, 1, 0], weights: [0.1, 0.5, 0.2, 0.0] };
    let fixture = Fixture::with("нормализация-весов", |p| {
        p.bones[0].position = [4.0, 0.0, 0.0];
        p.vertices[0].skinning = four;
        p.vertices[1].skinning = Skinning::Bdef2 { bones: [0, 1], weight: 0.25 };
        p.vertices[2].skinning = Skinning::Sdef { bones: [1, 0], weight: 0.75, c: [9.0; 3], r0: [1.0, 0.0, 0.0], r1: [2.0, 0.0, 0.0] };
    });
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    let h = &mut harness;
    press(h, Role::Button, "Правка");
    press(h, Role::Button, "Вершины");
    press(h, Role::CheckBox, "Нормализировать вес");
    edit_row(h, "Вершины", "Нормализовать");
    answer(h, "Нормализовать все данные веса вершин?", "Да");
    answer(h, "Выполнено.", "OK");
    let now = |h: &Harness<'_, App>, v: usize| pmx(h).vertices[v].skinning;
    assert_eq!(now(h, 0), Skinning::Bdef4 { bones: [1, 1, 0, 0], weights: [0.5, 0.2, 0.1, 0.0] });
    assert_eq!(now(h, 1), Skinning::Bdef2 { bones: [1, 0], weight: 0.75 });
    let Skinning::Sdef { bones, weight, c, r0, r1 } = now(h, 2) else { panic!() };
    assert_eq!((bones, weight, r0, r1), ([0, 1], 0.25, [2.0, 0.0, 0.0], [1.0, 0.0, 0.0]));
    assert!(c[0] < 5.0, "центр встал на ось костей: {c:?}");

    press(h, Role::Button, "Правка");
    press(h, Role::Button, "Вершины");
    press(h, Role::CheckBox, "Нормализировать вес");
    edit_row(h, "Вершины", "Нормализовать");
    answer(h, "Нормализовать все данные веса вершин?", "Да");
    answer(h, "Выполнено.", "OK");
    let Skinning::Bdef4 { bones, weights } = now(h, 0) else { panic!() };
    assert_eq!(bones, [1, 1, 0, 0]);
    assert!((weights.iter().sum::<f32>() - 1.0).abs() < 1e-5, "{weights:?}");
}

#[test]
fn an_added_model_joins_frames_and_bones_by_name() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("добавить-по-именам", |p| {
        p.bones.push(Bone { name: "голова".into(), ..Bone::default() });
    });
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    let h = &mut harness;
    h.state_mut().import_files(vec![fixture.path.clone()], false);
    h.run();
    press(h, Role::RadioButton, "Добавить");
    press(h, Role::CheckBox, "Слияние похожих костей");
    press(h, Role::Button, "OK");
    let p = pmx(h);
    assert_eq!((p.bones.len(), p.display_frames.len()), (6, 2));
    assert_eq!(p.display_frames[0].items, [0, 3].map(mmd_format::pmx::FrameItem::Bone));
    undo(h);

    h.state_mut().import_files(vec![fixture.path.clone()], false);
    h.run();
    press(h, Role::RadioButton, "Добавить");
    press(h, Role::Button, "OK");
    assert_eq!(pmx(h).bones.iter().map(|b| b.name.as_str()).collect::<Vec<_>>(), ["центр", "голова"]);
}

#[test]
fn a_morph_split_by_the_mask_keeps_its_names() {
    use mmd_format::pmx::{MorphOffsets, VertexOffset};
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("разделить-морф", |p| {
        p.morphs[0].offsets = MorphOffsets::Vertex(vec![VertexOffset { vertex: 1, offset: [1.0; 3] }]);
    });
    let mut harness = open(&fixture.path, "vertices");
    legacy(&mut harness);
    let h = &mut harness;
    run(h, "Маскировка…");
    press(h, Role::RadioButton, "Морф");
    press(h, Role::CheckBox, "0: улыбка");
    h.state_mut().pick_vertices([0, 1]);
    h.run();
    h.get_by_role_and_label(Role::CheckBox, "0: улыбка").click_secondary();
    h.run();
    press(h, Role::Button, "Разделить на новый морф");
    answer(h, "Разделение выделенного диапазона в новой вершине морфом. Продолжить?", "Да");
    let halves: Vec<_> = pmx(h).morphs.iter().map(|m| (m.name.as_str(), m.name_en.as_str(), m.offsets.len())).collect();
    assert_eq!(halves, [("улыбка", "smile", 0), ("улыбка", "smile", 1)]);
}

#[test]
fn colours_of_the_material_morph_are_copied_from_their_captions() {
    use mmd_format::pmx::MorphOffsets;
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("ряды-материала", |p| {
        p.morphs[0].offsets = MorphOffsets::Material(Vec::new());
        pmx_doc::ops::classic::add_offset(p, 0);
        let MorphOffsets::Material(rows) = &mut p.morphs[0].offsets else { unreachable!() };
        (rows[0].diffuse, rows[0].specular, rows[0].edge_color) = ([0.1, 0.2, 0.3, 0.4], [0.5, 0.6, 0.7], [0.0; 4]);
    });
    let mut harness = open(&fixture.path, "morphs");
    legacy(&mut harness);
    let h = &mut harness;
    h.state_mut().select(List::Morphs, Some(0));
    h.run();
    run(h, "Открыть редактор морфа");
    let from = |h: &mut Harness<'_, App>, caption: &str, title: &str| {
        h.get_by_label(caption).click_secondary();
        h.run();
        press(h, Role::Button, title);
    };
    from(h, "Рассеян:", "Копировать");
    from(h, "Цвет:", "Вставить вектор");
    // Из трёх чисел четвёртое поле берёт ноль или остаётся как есть.
    from(h, "Блик:", "Копировать");
    from(h, "Тун:", "Вставить вектор");
    from(h, "Рассеян:", "Вставить вектор (только вход)");
    h.get_by_label("Сфера:").click_secondary();
    h.run();
    shot(h, "материал-морфа-меню");
    press(h, Role::Button, "Вставить вектор (только вход)");
    press(h, Role::Button, "OK");
    let MorphOffsets::Material(rows) = &pmx(h).morphs[0].offsets else { panic!() };
    let m = &rows[0];
    assert_eq!((m.edge_color, m.toon), ([0.1, 0.2, 0.3, 0.4], [0.5, 0.6, 0.7, 0.0]));
    assert_eq!((m.diffuse, m.sphere), ([0.5, 0.6, 0.7, 0.4], [0.5, 0.6, 0.7, 1.0]));
}

#[test]
fn loaded_csv_follows_the_rules_of_the_look() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("правила-csv", |p| p.header.version = 2.0);
    let file = fixture.dir.join("часть.csv");
    std::fs::write(&file, "Header,2,0,0\r\nIKLink,\"центр\",\"голова\",0,0,0,0,0,0,0\r\n").unwrap();
    let mut harness = open(&fixture.path, "bones");
    harness.state_mut().import_csv(file.clone());
    harness.run();
    let found = |h: &Harness<'_, App>| (pmx(h).header.version, pmx(h).bones[0].ik.links.len());
    assert_eq!(found(&harness), (2.0, 1));
    undo(&mut harness);
    legacy(&mut harness);
    harness.state_mut().import_csv(file);
    harness.run();
    assert_eq!(found(&harness), (2.1, 0));
}

/// Щёлкнуть по строке списка с этими клавишами.
fn row(h: &mut Harness<'_, App>, label: &str, keys: Modifiers) {
    h.get_by_role_and_label(Role::ListBoxOption, label).click_modifiers(keys);
    h.run();
}

#[test]
fn vertex_rows_are_copied_from_the_list_and_not_from_the_3d_window() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("csv-вершин");
    let mut harness = open(&fixture.path, "vertices");
    legacy(&mut harness);
    let h = &mut harness;
    assert_eq!(h.state().copy_rows(), None);
    row(h, "1 : (-5, 10, 0)", Modifiers::NONE);
    // Список за выбором нескольких вершин не следует, и снятый в 3D-окне выбор в нём остаётся.
    for chosen in [&[0, 2, 3][..], &[]] {
        h.state_mut().pick_vertices(chosen.iter().copied());
        h.run();
        let text = h.state().copy_rows().unwrap();
        let rows: Vec<&str> = text.lines().filter(|l| !l.starts_with(';')).collect();
        assert!(rows.len() == 1 && rows[0].starts_with("Vertex,1,"), "{text}");
    }
}

#[test]
fn bones_pasted_into_the_list_are_raised_to_their_parents() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("уровни-csv", |p| p.bones[0].layer = 3);
    let mut harness = open(&fixture.path, "bones");
    harness.state_mut().select(List::Bones, Some(1));
    harness.run();
    let text = harness.state().copy_rows().unwrap();
    harness.state_mut().paste_rows(&text);
    harness.run();
    assert_eq!(pmx(&harness).bones[1].layer, 0);
    legacy(&mut harness);
    harness.state_mut().paste_rows(&text);
    harness.run();
    assert_eq!(pmx(&harness).bones[1].layer, 3);
}

#[test]
fn the_archive_takes_the_top_one_of_the_chosen_rows() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("архив-верхняя");
    let mut harness = open(&fixture.path, "info");
    legacy(&mut harness);
    let h = &mut harness;
    for name in ["первая", "вторая", "третья"] {
        fill(h, "Имя", name);
        h.key_press(Key::Enter);
        h.run();
        run(h, "Отложить в архив");
    }
    run(h, "Архив…");
    let click = |h: &mut Harness<'_, App>, name: &str, keys: Modifiers| {
        let wanted = format!(" | {name}");
        let found = |n: &egui_kittest::Node<'_>| n.accesskit_node().label().is_some_and(|l| l.ends_with(&wanted));
        h.get_all_by_role(Role::ListBoxOption).find(found).unwrap().click_modifiers(keys);
        h.run_steps(3);
    };
    let chosen = |h: &Harness<'_, App>| -> Vec<bool> {
        let rows = h.query_all_by_role(Role::ListBoxOption).filter(|n| n.accesskit_node().label().is_some_and(|l| l.contains(" | ")));
        rows.map(|n| n.accesskit_node().toggled() == Some(eframe::egui::accesskit::Toggled::True)).collect()
    };
    // Ряд с Shift отсчитывается от первоначальной строки.
    click(h, "вторая", Modifiers::NONE);
    click(h, "третья", Modifiers::SHIFT);
    click(h, "первая", Modifiers::SHIFT);
    assert_eq!(chosen(h), [true, true, false]);
    // Сняли выбор со всех: удалять и заменять нечем.
    click(h, "первая", Modifiers::NONE);
    click(h, "первая", Modifiers::COMMAND);
    assert_eq!(chosen(h), [false; 3]);
    h.key_press(Key::Delete);
    h.run_steps(3);
    assert_eq!(h.state().asked(), None);
    press(h, Role::Button, "Заменить");
    assert_eq!((pmx(h).info.name.as_str(), chosen(h).len()), ("третья", 0), "окно закрылось, модель прежняя");

    run(h, "Архив…");
    click(h, "вторая", Modifiers::NONE);
    click(h, "третья", Modifiers::COMMAND);
    press(h, Role::Button, "Заменить");
    assert_eq!(pmx(h).info.name, "вторая");
}

#[test]
fn going_back_from_a_jump_is_always_black_in_the_menu() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("отмена-перехода");
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    let h = &mut harness;
    press(h, Role::Button, "Правка");
    press(h, Role::Button, "Списки");
    assert!(!off(h, Role::Button, "Отмена перехода"));
    press(h, Role::Button, "Отмена перехода");
    assert!(!is_dirty(h));
}

#[test]
fn unsaved_changes_are_asked_about_in_the_words_of_the_action() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("вопросы-о-правках");
    let mut harness = open(&fixture.path, "info");
    legacy(&mut harness);
    let h = &mut harness;
    fill(h, "Имя", "другая");
    h.key_press(Key::Enter);
    h.run();
    assert!(is_dirty(h));
    run(h, "Открыть…");
    answer(h, "Есть несохранённые изменения, продолжить?", "Отмена");
    run(h, "Выход");
    answer(h, "Все несохранённые изменения будут потеряны. Продолжить?", "Отмена");
    h.state_mut().import_files(vec![fixture.path.clone()], false);
    h.run();
    press(h, Role::RadioButton, "Новый");
    press(h, Role::Button, "OK");
    answer(h, "Несохранённые изменения будут потеряны. Продолжить?", "Отмена");
    assert_eq!(pmx(h).info.name, "другая");
}

#[test]
fn the_name_dictionary_is_that_of_pmx_editor() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("словарь-имён", |p| {
        for (bone, name) in p.bones.iter_mut().zip(["全ての親", "左親指１"]) {
            bone.name = name.into();
        }
        p.morphs[0].name = "まばたき".into();
    });
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    let h = &mut harness;
    run(h, "Имена…");
    press(h, Role::RadioButton, "Послед.");
    press(h, Role::RadioButton, "EN");
    let found = |h: &mut Harness<'_, App>, list: &str| {
        press(h, Role::RadioButton, list);
        press(h, Role::Button, "Словарь");
        press(h, Role::Button, "Да");
        value(h, "Имена по строкам").lines().map(str::to_owned).collect::<Vec<_>>()
    };
    assert_eq!(found(h, "Кости"), ["全ての親", "thumb1_L"], "незнакомое имя остаётся как есть");
    assert_eq!(found(h, "Морф"), ["blink"]);
}

/// Щёлкнуть в архиве по последней копии с этим именем модели.
fn kept_last(h: &mut Harness<'_, App>, name: &str) {
    let wanted = format!(" | {name}");
    let found = |n: &egui_kittest::Node<'_>| n.accesskit_node().label().is_some_and(|l| l.ends_with(&wanted));
    h.get_all_by_role(Role::ListBoxOption).rfind(found).unwrap().click();
    h.run_steps(3);
}

/// Щёлкнуть в архиве по копии с этим именем модели.
fn kept_row(h: &mut Harness<'_, App>, name: &str, keys: Modifiers) {
    let wanted = format!(" | {name}");
    let found = |n: &egui_kittest::Node<'_>| n.accesskit_node().label().is_some_and(|l| l.ends_with(&wanted));
    h.get_all_by_role(Role::ListBoxOption).find(found).unwrap().click_modifiers(keys);
    h.run_steps(3);
}

#[test]
fn a_model_from_the_archive_brings_its_own_anchors() {
    use pmx_doc::anchors::{Anchor, Shape, file};
    let Some(_gpu) = gpu_slot() else { return };
    let with_anchors = |name: &str, count: usize| {
        let fixture = Fixture::with(name, |p| p.info.name = name.into());
        let anchor = |n: usize| Anchor { name: format!("{name}{n}"), ..Anchor::new(Shape::Sphere, vec![[0.0; 3], [1.0, 0.0, 0.0]]) };
        let list: Vec<Anchor> = (0..count).map(anchor).collect();
        let model = Pmx::load(&fixture.path).unwrap();
        std::fs::write(fixture.path.with_extension("psk"), file::write(&model, &list, false)).unwrap();
        fixture
    };
    let (first, second, third) = (with_anchors("первая", 1), with_anchors("вторая", 2), with_anchors("новая", 3));
    let settings = first.dir.join("settings.json");
    let mut chosen = pmx_app::settings::Settings { welcomed: true, ..Default::default() };
    chosen.habits.archive_fresh = false;
    chosen.save(&settings).unwrap();
    let mut harness = open_with_settings(&first.path, &settings);
    legacy(&mut harness);
    let h = &mut harness;
    let ctx = h.ctx.clone();
    let load = |h: &mut Harness<'_, App>, path: &Path| {
        h.state_mut().open(path.to_owned(), &ctx);
        wait(h);
    };
    let names = |h: &Harness<'_, App>| -> Vec<String> { h.state().document().unwrap().anchors().iter().map(|a| a.name.clone()).collect() };
    load(h, &first.path);
    run(h, "Отложить в архив");
    // Правка после этого видна и в копии: анкеры у неё общие с открытой моделью.
    assert_eq!(names(h), ["первая0"]);
    h.state_mut().import_files(vec![third.path.with_extension("psk")], false);
    h.run();
    let edited = ["новая0", "новая1", "новая2"];
    assert_eq!(names(h), edited);
    load(h, &second.path);
    assert_eq!(names(h), ["вторая0", "вторая1"]);

    run(h, "Архив…");
    // Первой в архиве стоит копия, отложенная при открытии: у неё анкеров нет.
    let rows = |h: &Harness<'_, App>| {
        h.get_all_by_role(Role::ListBoxOption).filter(|n| n.accesskit_node().label().is_some_and(|l| l.ends_with(" | первая"))).count()
    };
    let (count, steps) = (rows(h), h.state().document().unwrap().undo_steps());
    kept_last(h, "первая");
    press(h, Role::Button, "Заменить");
    assert_eq!((pmx(h).info.name.as_str(), names(h)), ("первая", edited.map(str::to_owned).to_vec()));
    assert_eq!(h.state().document().unwrap().undo_steps(), steps + 1);
    undo(h);
    assert_eq!((pmx(h).info.name.as_str(), names(h).len()), ("вторая", 2));

    assert!(count > 1);
    run(h, "Архив…");
    kept_row(h, "первая", Modifiers::NONE);
    press(h, Role::Button, "Заменить");
    assert_eq!((pmx(h).info.name.as_str(), names(h).len()), ("первая", 0), "анкеров у копии не было");

    // Копия второй модели отложена уже с анкерами.
    run(h, "Архив…");
    kept_last(h, "вторая");
    press(h, Role::Button, "Заменить");
    assert_eq!(names(h), ["вторая0", "вторая1"]);
}

#[test]
fn shift_in_a_list_counts_from_the_row_ctrl_has_freed() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("архив-отсчёт");
    let mut harness = open(&fixture.path, "info");
    legacy(&mut harness);
    let h = &mut harness;
    for name in ["а", "б", "в", "г"] {
        fill(h, "Имя", name);
        h.key_press(Key::Enter);
        h.run();
        run(h, "Отложить в архив");
    }
    run(h, "Архив…");
    for (name, keys) in [("а", Modifiers::NONE), ("г", Modifiers::COMMAND), ("г", Modifiers::COMMAND), ("в", Modifiers::SHIFT)] {
        kept_row(h, name, keys);
    }
    let rows = h.query_all_by_role(Role::ListBoxOption).filter(|n| n.accesskit_node().label().is_some_and(|l| l.contains(" | ")));
    let chosen: Vec<bool> = rows.map(|n| n.accesskit_node().toggled() == Some(eframe::egui::accesskit::Toggled::True)).collect();
    assert_eq!(chosen, [false, false, true, true]);

    press(h, Role::Button, "Архив: Правка");
    press(h, Role::Button, "Очистить список");
    answer(h, "Инициализировать список?", "Да");
    assert!(h.query_all_by_role(Role::ListBoxOption).all(|n| n.accesskit_node().label().is_none_or(|l| !l.contains(" | "))));
}

#[test]
fn morphs_of_merged_materials_follow_the_merged_one() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("морф-слитого", |p| {
        let row = mmd_format::pmx::MaterialOffset { material: 1, ..pmx_doc::morphs::neutral_material(mmd_format::pmx::MaterialOp::Add) };
        p.morphs[0].offsets = MorphOffsets::Material(vec![row]);
    });
    let mut harness = open(&fixture.path, "materials");
    let target = |h: &Harness<'_, App>| match &pmx(h).morphs[0].offsets {
        MorphOffsets::Material(rows) => rows[0].material,
        _ => panic!(),
    };
    run(&mut harness, "Объединить все материалы");
    assert_eq!(target(&harness), 0);
    undo(&mut harness);
    legacy(&mut harness);
    run(&mut harness, "Объединить все материалы");
    assert_eq!((target(&harness), pmx(&harness).materials.len()), (0, 1));
}

#[test]
fn bones_loaded_from_a_skeleton_file_settle_the_weights() {
    use mmd_format::pmx::Skinning;
    use pmx_doc::anchors::file;
    let Some(_gpu) = gpu_slot() else { return };
    let loose = Skinning::Bdef2 { bones: [0, 1], weight: 0.25 };
    let fixture = Fixture::with("кости-из-psk", |p| {
        p.vertices[0].skinning = loose;
        p.vertices[1].skinning = Skinning::Sdef { bones: [0, 1], weight: 0.5, c: [9.0; 3], r0: [0.0; 3], r1: [0.0; 3] };
    });
    let psk = fixture.path.with_extension("psk");
    std::fs::write(&psk, file::write(&Pmx::load(&fixture.path).unwrap(), &[], true)).unwrap();
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    let h = &mut harness;
    let load = |h: &mut Harness<'_, App>, clear: bool| {
        h.state_mut().import_files(vec![psk.clone()], false);
        h.run();
        if clear {
            press(h, Role::CheckBox, "Убрать прежние кости");
        }
        press(h, Role::Button, "OK");
    };
    load(h, false);
    assert_eq!(pmx(h).vertices[0].skinning, loose, "без очистки костей привязки не меняются");
    load(h, true);
    assert_eq!(pmx(h).vertices[0].skinning, Skinning::Bdef2 { bones: [1, 0], weight: 0.75 });
    let Skinning::Sdef { c, .. } = pmx(h).vertices[1].skinning else { panic!() };
    assert_eq!(c[0], 0.0, "{c:?}");
    undo(h);
    assert_eq!(pmx(h).vertices[0].skinning, loose);
}

#[test]
fn a_posed_copy_in_the_archive_has_posed_anchors() {
    use pmx_doc::anchors::{Anchor, Shape, file};
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = transform::movable("архив-позы");
    let mut anchor = Anchor::new(Shape::Sphere, vec![[1.0, 0.0, 0.0], [3.0, 0.0, 0.0]]);
    anchor.bone = 0;
    let text = file::write(&Pmx::load(&fixture.path).unwrap(), &[anchor], false);
    std::fs::write(fixture.path.with_extension("psk"), text).unwrap();
    let mut harness = open(&fixture.path, "info");
    legacy(&mut harness);
    let h = &mut harness;
    let ctx = h.ctx.clone();
    h.state_mut().open(fixture.path.clone(), &ctx);
    wait(h);
    let first = |h: &Harness<'_, App>| h.state().document().unwrap().anchors()[0].points[0];
    assert_eq!(first(h), [1.0, 0.0, 0.0]);
    run(h, "Трансформации");
    h.state_mut().transform_mut().unwrap().set_pose(0, [0.0, 5.0, 0.0], [0.0, 0.0, 0.0, 1.0]);
    h.run();
    press(h, Role::Button, "Трансформации: Файл");
    press(h, Role::Button, "Добавить");
    h.run();
    assert_eq!(first(h), [1.0, 0.0, 0.0], "у открытой модели анкеры на месте");
    // Окно трансформации закрыло бы собой архив.
    run(h, "Трансформации");
    run(h, "Архив…");
    kept_last(h, "образец");
    press(h, Role::Button, "Заменить");
    let now = first(h);
    assert!((now[1] - 5.0).abs() < 1e-3 && (now[0] - 1.0).abs() < 1e-3, "{now:?}");
}

#[test]
fn emptied_materials_and_morphs_go_with_the_vertices() {
    use mmd_format::pmx::{Material, SoftBody};
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("опустевшие", |p| {
        p.header.version = 2.1;
        p.materials.insert(0, Material { name: "пустой".into(), ..Material::default() });
        p.soft_bodies = [0, 1].map(|material| SoftBody { material, ..SoftBody::default() }).to_vec();
        let mut bare = p.morphs[0].clone();
        bare.name = "без строк".into();
        p.morphs[0].offsets = MorphOffsets::Vertex(vec![mmd_format::pmx::VertexOffset { vertex: 1, offset: [1.0; 3] }]);
        p.morphs.insert(0, bare);
        p.display_frames[1].items = vec![FrameItem::Morph(0), FrameItem::Morph(1)];
        // Вершина без граней: её удаление сетку не меняет.
        p.vertices.push(p.vertices[0].clone());
    });
    let mut harness = open(&fixture.path, "materials");
    let counts = |h: &Harness<'_, App>| {
        let p = pmx(h);
        (p.vertices.len(), p.materials.len(), p.soft_bodies.len(), p.morphs.len(), p.display_frames[1].items.len())
    };
    let (before, whole) = (pmx(&harness).clone(), (5, 3, 2, 2, 2));
    assert_eq!(counts(&harness), whole);
    let erase = |h: &mut Harness<'_, App>| {
        in_view(h);
        h.state_mut().pick_vertices([4]);
        h.run();
        h.key_press_modifiers(Modifiers::SHIFT, Key::Delete);
        h.run();
        press(h, Role::Button, "Да");
    };
    legacy(&mut harness);
    let h = &mut harness;
    erase(h);
    assert_eq!(counts(h), (4, 2, 1, 1, 1));
    assert_eq!((pmx(h).soft_bodies[0].material, &pmx(h).display_frames[1].items[..]), (0, &[FrameItem::Morph(0)][..]));
    undo(h);
    assert_eq!(pmx(h), &before, "один шаг отмены");

    for command in ["Собрать в одну вершину", "Слить близкие вершины…"] {
        h.state_mut().pick_vertices([0, 4]);
        h.run();
        run(h, command);
        if command.ends_with('…') {
            press(h, Role::Button, "OK");
            h.run();
        }
        assert_eq!(counts(h), (4, 2, 1, 1, 1), "{command}");
        undo(h);
        assert_eq!(pmx(h), &before, "{command}");
    }

    view::only_kinds(h, [false, true, false, false, false]);
    h.state_mut().pick_vertices([0, 1, 2]);
    h.run();
    let faces = h.state().document().unwrap().revision();
    run(h, "Оторвать грани");
    assert!(h.state().document().unwrap().revision() != faces);
    assert_eq!((pmx(h).materials.len(), pmx(h).soft_bodies.len(), pmx(h).morphs.len()), (2, 1, 1));
}

#[test]
fn export_to_pmx_follows_the_saving_format() {
    use mmd_format::pmx::Skinning;
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("экспорт-версия", |p| {
        p.header.version = 2.1;
        p.header.additional_uv_count = 2;
        p.vertices[0].skinning = Skinning::Qdef { bones: [0, 1, 0, 0], weights: [0.5, 0.5, 0.0, 0.0] };
    });
    let mut harness = open(&fixture.path, "info");
    legacy(&mut harness);
    let h = &mut harness;
    let path = fixture.dir.join("другая.pmx");
    let export = |h: &mut Harness<'_, App>| {
        let _ = fs::remove_file(&path);
        h.state_mut().export_file(path.clone());
        h.run();
        press(h, Role::Button, "OK");
    };
    let saved = || {
        let p = Pmx::load(&path).unwrap();
        (p.header.version, p.header.additional_uv_count, matches!(p.vertices[0].skinning, Skinning::Qdef { .. }))
    };
    export(h);
    assert_eq!(saved(), (2.1, 0, true));

    run(h, "Версия файла 2.0");
    let question = "При сохранении в PMX 2.0 будет заменено следующее. Продолжить?\n\nВес вершин: QDEF -> BDEF4";
    export(h);
    assert!(!path.exists());
    answer(h, question, "Да");
    assert_eq!(saved(), (2.0, 0, false));
    export(h);
    answer(h, question, "Нет");
    answer(h, "Модель будет сохранена как PMX 2.1.", "OK");
    assert_eq!(saved(), (2.1, 0, true));

    // Без частей из 2.1 автовыбор пишет 2.0, а заголовок самой модели не меняется.
    run(h, "Версия файла: автовыбор");
    h.state_mut().pick_vertices([0]);
    h.run();
    run(h, "Привязка BDEF");
    while h.state().asked().is_some() {
        let button = if h.query_by_role_and_label(Role::Button, "Да").is_some() { "Да" } else { "OK" };
        press(h, Role::Button, button);
    }
    export(h);
    assert_eq!((saved(), pmx(h).header.version), ((2.0, 0, false), 2.1));
}

#[test]
fn numbers_copied_in_the_form_and_in_the_view_are_the_same() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("один-ряд", |p| p.bones[1].position = [1.0, 2.5, -3.0]);
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    view::only_kinds(&mut harness, [true, false, false, false, false]);
    let h = &mut harness;
    let place = |h: &Harness<'_, App>| pmx(h).vertices[0].position;
    let menu = |h: &mut Harness<'_, App>, bone: &str, row: &str| {
        h.get_by_label(bone).click();
        h.run();
        h.get_by_label("Поз.:").click_secondary();
        h.run();
        click(h, row);
    };
    h.state_mut().pick_vertices([0]);
    h.run();
    // Пока ничего не копировали, двигать некуда.
    let start = place(h);
    run(h, "Поставить в скопированное место");
    assert_eq!(place(h), start);
    menu(h, "1 : голова", "Копировать");
    run(h, "Поставить в скопированное место");
    assert_eq!(place(h), [1.0, 2.5, -3.0]);

    let clipboard = |h: &mut Harness<'_, App>, text: &str| {
        run(h, "Поставить в место из буфера");
        h.event(eframe::egui::Event::Paste(text.to_owned()));
        h.run();
    };
    for (text, wanted) in [
        ("1 2 3", [1.0, 2.0, 3.0]),
        // Трёх чисел нет: всё остаётся на месте.
        ("7, 8", [1.0, 2.0, 3.0]),
        ("посторонний текст", [1.0, 2.0, 3.0]),
        ("4,5,6,7,8", [4.0, 5.0, 6.0]),
    ] {
        clipboard(h, text);
        assert_eq!(place(h), wanted, "{text}");
    }
    // Число из буфера вставляется и в поля, как и место, скопированное в 3D-окне.
    menu(h, "0 : центр", "Вставить вектор");
    assert_eq!(pmx(h).bones[0].position, [4.0, 5.0, 6.0]);
    h.state_mut().pick_vertices([1]);
    h.run();
    let from = pmx(h).vertices[1].position;
    run(h, "Скопировать место");
    menu(h, "0 : центр", "Вставить вектор");
    assert_eq!(pmx(h).bones[0].position, from);

    // В буфере нет текста: ответа нет, и берутся прежние числа.
    h.state_mut().pick_vertices([0]);
    h.run();
    run(h, "Поставить в место из буфера");
    assert_eq!(place(h), [4.0, 5.0, 6.0]);
    std::thread::sleep(std::time::Duration::from_millis(600));
    h.run();
    assert_eq!(place(h), from);
}

#[test]
fn the_material_tick_of_soft_bodies_goes_off_with_a_new_model() {
    use mmd_format::pmx::SoftBody;
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("галочка-материала", |p| {
        p.header.version = 2.1;
        p.soft_bodies.push(SoftBody { material: 0, ..SoftBody::default() });
    });
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    let h = &mut harness;
    let hides = |h: &Harness<'_, App>| h.state().hidden().0.contains(&true) || h.state().hidden().1.contains(&true);
    press(h, Role::Tab, "Мягкие тела");
    h.state_mut().select(List::SoftBodies, Some(0));
    h.run();
    press(h, Role::CheckBox, "Материал");
    assert!(hides(h));
    let ctx = h.ctx.clone();
    h.state_mut().open(fixture.path.clone(), &ctx);
    wait(h);
    assert!(!hides(h), "новая модель видна целиком");
    press(h, Role::Tab, "Мягкие тела");
    h.state_mut().select(List::SoftBodies, Some(0));
    h.run();
    assert!(!hides(h));
}

/// Эффект, у которого модель пурпурная, а контур зелёный: таких цветов в образце нет.
#[cfg(windows)]
const PINK_WITH_GREEN_EDGE: &str = "float4x4 m : WORLDVIEWPROJECTION;
    float4 vs(float4 p : POSITION) : POSITION { return mul(p, m); }
    float4 wide(float4 p : POSITION, float3 n : NORMAL) : POSITION { return mul(float4(p.xyz * 1.5 - n * 0.5, 1), m); }
    float4 pink() : COLOR { return float4(1, 0, 1, 1); }
    float4 green() : COLOR { return float4(0, 1, 0, 1); }
    technique Main < string MMDPass = \"object\"; > { pass P { CullMode = NONE; VertexShader = compile vs_2_0 vs(); PixelShader = compile ps_2_0 pink(); } }
    technique Edge < string MMDPass = \"edge\"; > { pass P { CullMode = NONE; VertexShader = compile vs_2_0 wide(); PixelShader = compile ps_2_0 green(); } }";

/// Сколько в окне чисто пурпурного и чисто зелёного.
#[cfg(windows)]
fn pink_and_green(h: &mut Harness<'_, App>) -> [usize; 2] {
    h.step();
    let image = h.render().unwrap();
    [[1, 0, 1], [0, 1, 0]].map(|own| image.pixels().filter(|p| (0..3).all(|k| if own[k] == 1 { p[k] > 240 } else { p[k] < 15 })).count())
}

/// Шагать, пока не станет как надо; сборка эффекта и слежение за файлом идут не сразу.
#[cfg(windows)]
fn until(h: &mut Harness<'_, App>, what: &str, ready: impl Fn(&mut Harness<'_, App>) -> bool) {
    for _ in 0..300 {
        h.step();
        if ready(h) {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("не дождались: {what}; {:?}", h.state().last_error());
}

/// Подключить эффект через «Параметры эффекта» и дождаться, когда он нарисует модель.
#[cfg(windows)]
fn connect(h: &mut Harness<'_, App>, fixture: &Fixture, effect: &Path, edge: bool) {
    let file = fixture.dir.join("взятый.xml");
    fs::write(&file, pmx_app::FxInfo { enable: true, watch: true, edge, path: Some(effect.to_owned()) }.to_xml()).unwrap();
    run(h, "Эффекты (.fx)…");
    h.state_mut().load_fx(&file);
    h.run();
    press_now(h, "OK");
    until(h, "эффект рисует", |h| pink_and_green(h)[0] > 2000);
}

#[test]
#[cfg(windows)]
fn a_watched_effect_goes_off_with_its_file_and_survives_a_new_name() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("эффект-пропал");
    let (effect, other) = (fixture.dir.join("красный.fx"), fixture.dir.join("другое имя.fx"));
    fs::write(&effect, PINK_WITH_GREEN_EDGE).unwrap();
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    let h = &mut harness;
    connect(h, &fixture, &effect, true);
    fs::rename(&effect, &other).unwrap();
    // Слежение смотрит на файл раз в секунду.
    let wait = std::time::Instant::now();
    while wait.elapsed() < Duration::from_millis(2500) {
        h.step();
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(h.state().last_error().is_none(), "{:?}", h.state().last_error());
    assert!(h.state().is_command_on("Рисовать эффекты"));
    assert!(pink_and_green(h)[0] > 2000);
    assert_eq!(h.state().effect_files(), std::slice::from_ref(&other));
    // Слежение идёт и дальше: перемены видны, а эффекты включаются снова.
    fs::write(&other, PINK_WITH_GREEN_EDGE.replace("float4(1, 0, 1, 1)", "float4(0, 1, 0, 1)")).unwrap();
    until(h, "эффект собран заново", |h| pink_and_green(h)[1] > 2000);
    run(h, "Рисовать эффекты");
    run(h, "Рисовать эффекты");
    until(h, "эффект рисует снова", |h| pink_and_green(h)[1] > 2000);
    assert!(h.state().last_error().is_none(), "{:?}", h.state().last_error());
    fs::remove_file(&other).unwrap();
    until(h, "эффекты выключены", |h| !h.state().is_command_on("Рисовать эффекты"));
    h.run_steps(3);
    assert!(h.state().last_error().is_none(), "{:?}", h.state().last_error());
    assert!(pink_and_green(h)[1] < 2000);
    // Подключён по-прежнему тот же файл, а его нет.
    run(h, "Рисовать эффекты");
    assert_eq!(h.state().last_error(), Some("Не удалось включить рисование с эффектом."));
    assert!(!h.state().is_command_on("Рисовать эффекты"));
}

#[test]
#[cfg(windows)]
fn the_edge_tick_of_the_effect_waits_for_ok_and_outlives_turning_effects_off() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("контур-эффекта", |p| p.materials.iter_mut().for_each(|m| m.flags.0 |= 0x10));
    let effect = fixture.dir.join("контур.fx");
    fs::write(&effect, PINK_WITH_GREEN_EDGE).unwrap();
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    let h = &mut harness;
    connect(h, &fixture, &effect, false);
    shot(h, "контур-эффекта");
    let green = pink_and_green(h)[1];
    assert!(green > 500, "{green}");
    run(h, "Рисовать эффекты");
    run(h, "Рисовать эффекты");
    until(h, "эффект рисует снова", |h| pink_and_green(h)[0] > 2000);
    assert!(pink_and_green(h)[1] > green / 2);
    // Поставленная галочка до OK ничего не меняет.
    let file = fixture.dir.join("с контуром.xml");
    fs::write(&file, pmx_app::FxInfo { enable: true, watch: true, edge: true, path: Some(effect) }.to_xml()).unwrap();
    run(h, "Эффекты (.fx)…");
    let before = pink_and_green(h)[1];
    h.state_mut().load_fx(&file);
    h.run_steps(3);
    assert_eq!(pink_and_green(h)[1], before);
    press_now(h, "OK");
    until(h, "контур обычный", |h| matches!(pink_and_green(h), [pink, edge] if pink > 2000 && edge < green / 4));
}

#[test]
fn a_typed_effect_that_does_not_exist_is_told_about() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("эффекта-нет");
    let effect = fixture.dir.join("есть.fx");
    fs::write(&effect, "technique T {}").unwrap();
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    let h = &mut harness;
    h.state_mut().add_effect(effect.clone(), None);
    run(h, "Эффекты (.fx)…");
    fill(h, "Файл эффекта", "нет такого.fx");
    assert!(value(h, "Файл эффекта").contains("нет такого.fx"), "{}", value(h, "Файл эффекта"));
    press(h, Role::Button, "OK");
    assert_eq!(h.state().last_error(), Some("Файл эффекта не найден."));
    assert!(!h.state().is_command_on("Рисовать эффекты"));
    press(h, Role::Button, "OK");
    // Набранное остаётся в окне, а подключённый файл — прежним.
    assert_eq!(h.state().effect_files(), [effect]);
    run(h, "Эффекты (.fx)…");
    assert!(value(h, "Файл эффекта").contains("нет такого.fx"));
}

/// Эффект из стандартных настроек подключается при запуске, а выключенный — при первом включении.
#[test]
fn the_saved_effect_is_used_from_the_start() {
    let Some(_gpu) = gpu_slot() else { return };
    for enable in [true, false] {
        let fixture = Fixture::new("эффект-запуск");
        let effect = fixture.dir.join("свой.fx");
        fs::write(&effect, "technique T {}").unwrap();
        let settings = fixture.dir.join("settings.json");
        let mut harness = open_with_settings(&fixture.path, &settings);
        legacy(&mut harness);
        harness.run();
        drop(harness);
        let folder = fixture.dir.join("ViewSetting");
        fs::create_dir_all(&folder).unwrap();
        let info = pmx_app::FxInfo { enable, watch: true, edge: true, path: Some(effect.clone()) };
        fs::write(folder.join("fx.xml"), info.to_xml()).unwrap();
        let mut harness = open_with_settings(&fixture.path, &settings);
        let h = &mut harness;
        assert_eq!(h.state().is_command_on("Рисовать эффекты"), enable);
        if !enable {
            run(h, "Рисовать эффекты");
        }
        assert!(h.state().is_command_on("Рисовать эффекты"));
        assert_eq!(h.state().effect_files(), [effect]);
    }
}

#[test]
fn nearest_vertices_need_the_button_of_vertices() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("ближние-грани", |p| {
        for (v, z) in p.vertices.iter_mut().zip([-40.0, 0.0, 50.0, 50.0]) {
            v.position[2] = z;
        }
    });
    let mut harness = open(&fixture.path, "info");
    legacy(&mut harness);
    let h = &mut harness;
    for (kinds, left) in [([false, true, false, false, false], 4), ([true, true, false, false, false], 1)] {
        super::view::only_kinds(h, kinds);
        h.state_mut().pick_vertices(0..4);
        run(h, "Оставить самое близкое");
        assert_eq!(h.state().selected_vertices().len(), left, "{kinds:?}");
    }
}
