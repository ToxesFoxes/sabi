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
