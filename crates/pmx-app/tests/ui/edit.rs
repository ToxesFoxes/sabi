//! Прежний вид Sabi ведёт себя как PMX Editor: edit.

use super::*;
use mmd_format::pmx::{BodyMode, BodyShape, MaterialFlags, NONE, Skinning, SoftBodyFlags};
use pmx_doc::ops::List;

/// Открыть «Создание примитивов» на нужной вкладке.
fn primitives(h: &mut Harness<'_, App>, tab: &str) {
    run(h, "Создать фигуру…");
    press(h, Role::Tab, tab);
}

fn value(h: &Harness<'_, App>, name: &str) -> String {
    h.get_by_role_and_label(Role::TextInput, name).value().unwrap_or_default()
}

fn is_on(h: &Harness<'_, App>, label: &str) -> bool {
    let nodes: Vec<_> = h.get_all_by_role_and_label(Role::CheckBox, label).collect();
    nodes.last().unwrap().accesskit_node().toggled() == Some(eframe::egui::accesskit::Toggled::True)
}

fn blocked(h: &Harness<'_, App>, role: Role, label: &str) -> bool {
    h.get_all_by_role_and_label(role, label).last().unwrap().accesskit_node().is_disabled()
}

#[test]
fn the_primitives_window_opens_like_that_of_pmx_editor() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("примитивы-окно");
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    let h = &mut harness;
    run(h, "Создать фигуру…");
    assert_eq!(value(h, "Имя фигуры"), "Текст", "первой открыта вкладка «Текст»");
    for (label, on) in [("Новый", true), ("Контур", true), ("Кость", true), ("Каркас", false), ("Имя(авто)", true)]
    {
        assert_eq!(is_on(h, label), on, "{label}");
    }
    assert_eq!(value(h, "Место фигуры Y"), "0.0");
    let row = format!("00 : {}", pmx(h).materials[0].name);
    assert!(blocked(h, Role::ListBoxOption, &row) && blocked(h, Role::TextInput, "Имя фигуры"));
    #[cfg(windows)]
    assert!(h.query_by_label("Microsoft Sans Serif / 28").is_some());
    let numbers = |h: &Harness<'_, App>| ["Отклон:", "Толщина:"].map(|t| value(h, &format!("Фигура, {t}")));
    assert_eq!(numbers(h), ["5.0", "0.2"]);
    shot(h, "примитивы-текст");
    // Пустой текст не создаёт ничего.
    let before = pmx(h).clone();
    press(h, Role::Button, "Создать");
    assert_eq!(pmx(h), &before);

    // Имя повторяет вкладку, а со своим именем вкладки ходят свободно; числа вкладок не теряются.
    for (tab, shown) in [
        ("Плоскость", &[("Ширина:", "10.0"), ("Делений v:", "10")][..]),
        ("Куб", &[("Ширина:", "10.0"), ("Высота:", "10.0"), ("Глубина:", "10.0")]),
        ("Сфера", &[("Радиус:", "5.0"), ("Делений↔ :", "12"), ("Делений↕ :", "8")]),
        ("Цилиндр", &[("Расширение:", "5.0"), ("Сужение:", "5.0"), ("Делений↕ :", "12"), ("Делений↔ :", "8")]),
        ("Торус", &[("Внешн размер:", "1.0"), ("Внутр размер:", "5.0"), ("Делений↔ :", "8"), ("Делений↕ :", "12")]),
        ("Верёвка", &[("Длина:", "10.0"), ("Делений:", "5")]),
    ] {
        press(h, Role::Tab, tab);
        assert_eq!(value(h, "Имя фигуры"), tab);
        for (title, text) in shown {
            assert_eq!(value(h, &format!("Фигура, {title}")), *text, "{tab}: {title}");
        }
        shot(h, &format!("примитивы-{tab}"));
    }
    press(h, Role::Tab, "Куб");
    fill(h, "Фигура, Высота:", "3");
    press(h, Role::CheckBox, "Имя(авто)");
    fill(h, "Имя фигуры", "ящик");
    press(h, Role::Tab, "Сфера");
    press(h, Role::Tab, "Куб");
    assert_eq!((value(h, "Имя фигуры"), value(h, "Фигура, Высота:")), ("ящик".into(), "3.0".into()));

    // Без «Нового» работает список, а «Контур» гаснет. Выбор в нём — только этого окна.
    press(h, Role::CheckBox, "Новый");
    assert!(blocked(h, Role::CheckBox, "Контур") && !blocked(h, Role::ListBoxOption, &row));
    let chosen = h.state().selected(List::Materials);
    let materials = pmx(h).materials.len();
    press(h, Role::Button, "Создать");
    assert_eq!(pmx(h).materials.len(), materials + 1, "строка не выбрана — материал новый");
    let faces = pmx(h).materials[1].index_count;
    press(h, Role::ListBoxOption, &format!("01 : {}", pmx(h).materials[1].name.clone()));
    press(h, Role::Button, "Создать");
    assert_eq!((pmx(h).materials.len(), pmx(h).materials[1].index_count), (materials + 1, faces + 36));
    assert_eq!(h.state().selected(List::Materials), chosen);
    shot(h, "примитивы-список");
}

#[test]
fn the_primitives_window_counts_with_arrows_keys_and_wheel() {
    use eframe::egui::{Event, MouseWheelSource, MouseWheelUnit, TouchPhase, vec2};
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("примитивы-стрелки");
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    let h = &mut harness;
    primitives(h, "Сфера");
    let (radius, slices) = ("Фигура, Радиус:", "Фигура, Делений↔ :");
    press(h, Role::Button, "Фигура, Радиус: +");
    assert_eq!(value(h, radius), "6.0");
    press(h, Role::Button, "Фигура, Радиус: -");
    press(h, Role::Button, "Фигура, Радиус: -");
    assert_eq!(value(h, radius), "4.0");
    h.key_press(Key::ArrowUp);
    h.run();
    assert_eq!(value(h, radius), "5.0");
    // Шаг — от набранного, даже если его ещё не приняли; меньше наименьшего не бывает.
    h.key_press(Key::Enter);
    h.run();
    fill(h, radius, "7.5");
    h.key_press(Key::ArrowDown);
    h.run();
    assert_eq!(value(h, radius), "6.5");
    fill(h, slices, "1");
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(value(h, slices), "3");
    let spot = h.get_by_role_and_label(Role::TextInput, slices).rect().center();
    h.hover_at(spot);
    h.run();
    let (unit, phase) = (MouseWheelUnit::Line, TouchPhase::Move);
    h.event(Event::MouseWheel { unit, delta: vec2(0.0, 1.0), phase, modifiers: Modifiers::NONE, source: MouseWheelSource::Wheel });
    h.run();
    assert_eq!(value(h, slices), "6", "щелчок колеса — три шага");
    // Предела в 512 нет.
    fill(h, slices, "600");
    h.key_press(Key::Enter);
    h.run();
    let first = pmx(h).vertices.len();
    press(h, Role::Button, "Создать");
    assert_eq!(pmx(h).vertices.len() - first, 600 * 7 + 2);
    press(h, Role::Tab, "Текст");
    press(h, Role::Button, "Фигура, Толщина: +");
    assert_eq!(value(h, "Фигура, Толщина:"), "0.3");
}

#[test]
fn primitives_are_made_and_selected_like_in_pmx_editor() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("примитивы-создание");
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    let h = &mut harness;
    let start = pmx(h).clone();
    let chosen = h.state().selected(List::Materials);
    primitives(h, "Цилиндр");
    press(h, Role::CheckBox, "Каркас");
    fill(h, "Место фигуры Y", "2");
    press(h, Role::Button, "Создать");
    let p = pmx(h).clone();
    let first = start.vertices.len();
    // Выбраны новые вершины, кость и тело, а вкладка и материал остались прежними.
    assert_eq!(h.state().selected_vertices(), (first..p.vertices.len()).collect::<Vec<_>>());
    assert_eq!(h.state().selected(List::Bones), Some(start.bones.len()));
    assert_eq!(h.state().selected(List::Bodies), Some(start.rigid_bodies.len()));
    assert_eq!(h.state().selected(List::Materials), chosen);
    let (bone, body, material) = (p.bones.last().unwrap(), p.rigid_bodies.last().unwrap(), p.materials.last().unwrap());
    assert_eq!((bone.name.as_str(), bone.parent, bone.position), ("Цилиндр", NONE, [0.0, 2.0, 0.0]));
    assert_eq!(p.display_frames, start.display_frames);
    assert_eq!((body.shape, body.mode, body.position), (BodyShape::Capsule, BodyMode::Dynamic, [0.0, 2.0, 0.0]));
    assert_eq!((material.name.as_str(), material.flags, material.ambient), ("Цилиндр", MaterialFlags::EDGE, [1.0; 3]));
    // Ось цилиндра — Z.
    let far = p.vertices[first..].iter().map(|v| v.position[2]).fold(f32::MIN, f32::max);
    assert_eq!(far, 5.0);
    shot(h, "примитивы-создано");
    undo(h);
    assert_eq!(pmx(h), &start);

    // Плоскость Y-Z без развёртки, кости и имени.
    press(h, Role::Tab, "Плоскость");
    for label in ["Кость", "Каркас", "Контур", "UV", "Имя(авто)"] {
        press(h, Role::CheckBox, label);
    }
    press(h, Role::RadioButton, "Y - Z");
    h.get_by_role_and_label(Role::TextInput, "Имя фигуры").focus();
    h.run();
    h.key_press(Key::Backspace);
    h.run();
    press(h, Role::Button, "Создать");
    let p = pmx(h);
    assert_eq!((p.vertices.len(), p.bones.len(), p.rigid_bodies.len()), (first + 121, start.bones.len(), start.rigid_bodies.len()));
    let corner = &p.vertices[first];
    assert_eq!((corner.position, corner.normal), ([0.0, 7.0, -5.0], [1.0, 0.0, 0.0]));
    assert!(p.vertices[first..].iter().all(|v| v.uv == [0.0; 2] && v.skinning == Skinning::Bdef1 { bone: 0 }));
    let material = p.materials.last().unwrap();
    assert_eq!((material.name.as_str(), material.flags), ("Новый материал1", MaterialFlags::empty()));
    undo(h);

    // Верёвка: линии, мягкое тело и кость на верхнем конце.
    press(h, Role::CheckBox, "Кость");
    press(h, Role::Tab, "Верёвка");
    assert!(is_on(h, "Добавить мягкое тело"));
    press(h, Role::Button, "Создать");
    let p = pmx(h);
    assert_eq!((p.vertices.len(), p.faces.len()), (first + 6, start.faces.len() + 15));
    assert_eq!((p.bones.last().unwrap().name.as_str(), p.bones.last().unwrap().position), ("Новая кость1", [0.0, 12.0, 0.0]));
    assert_eq!(p.materials.last().unwrap().flags, MaterialFlags::LINES);
    let soft = p.soft_bodies.last().unwrap();
    assert_eq!((&soft.pins, soft.flags), (&vec![first as u32], SoftBodyFlags::empty()));
}

#[cfg(windows)]
#[test]
fn text_is_built_from_the_font_of_windows() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("примитивы-буквы");
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    let h = &mut harness;
    run(h, "Создать фигуру…");
    let first = pmx(h).vertices.len();
    fill(h, "Буквы", "lo");
    press(h, Role::CheckBox, "Каркас");
    press(h, Role::Button, "Создать");
    let p = pmx(h);
    let high = p.vertices[first..].iter().map(|v| v.position[1]).fold(f32::MIN, f32::max);
    // Высота строки — 28 / 9; «l» занимает 0,63229 её.
    assert!((high - 0.63229 * 28.0 / 9.0).abs() < 0.01, "{high}");
    let body = p.rigid_bodies.last().unwrap();
    assert!(body.shape == BodyShape::Box && (body.size[2] - 0.1).abs() < 1e-6 && (body.position[2] + 0.1).abs() < 1e-6, "{body:?}");
    shot(h, "примитивы-буквы");
}

#[test]
fn control_click_on_uv_apply_repeats_u() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("примитивы-uv");
    let mut harness = open(&fixture.path, "vertices");
    legacy(&mut harness);
    let h = &mut harness;
    run(h, "Параметры объекта…");
    press(h, Role::Tab, "UV");
    fill(h, "Значение U", "0.256");
    h.key_press(Key::Enter);
    h.run();
    let button = h.get_by_role_and_label(Role::Button, "Прим").rect().center();
    let again = |h: &mut Harness<'_, App>| {
        clicks(h, button, 1, Modifiers::COMMAND, eframe::egui::PointerButton::Secondary);
        ["Значение U", "Значение V"].map(|name| value(h, name))
    };
    assert_eq!(again(h), ["0.26", "0.26"], "в «Движ» — не другой знак");
    // В «Вращ» поля V нет: оно остаётся нулём.
    h.get_by_role_and_label(Role::ComboBox, "Действие с UV").click();
    h.run();
    h.get_all_by_label("Вращ").last().unwrap().click();
    h.run();
    fill(h, "Значение U", "30.123");
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(again(h), ["30.12", "0.00"]);
}

/// Ручка встаёт посередине нового, и за неё сразу можно взяться.
#[test]
fn a_new_primitive_is_taken_by_the_handle() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("примитивы-ручка");
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    let h = &mut harness;
    primitives(h, "Сфера");
    fill(h, "Фигура, Радиус:", "1");
    fill(h, "Место фигуры X", "7");
    fill(h, "Место фигуры Y", "4");
    let first = pmx(h).vertices.len();
    press(h, Role::Button, "Создать");
    run(h, "Создать фигуру…");
    shot(h, "примитивы-ручка");
    let middle = at(h, [7.0, 4.0, 0.0]);
    drag(h, middle, middle + eframe::egui::vec2(40.0, 0.0));
    let vertex = pmx(h).vertices[first].position;
    assert!(vertex[0] > 7.5 && near(vertex, [vertex[0], 4.0, 1.0], 0.01), "{vertex:?}");
}

const RIGHT: eframe::egui::PointerButton = eframe::egui::PointerButton::Secondary;
const LEFT: eframe::egui::PointerButton = eframe::egui::PointerButton::Primary;

/// Выбрать строку в меню окна.
fn from_menu(h: &mut Harness<'_, App>, menu: &str, row: &str) {
    press(h, Role::Button, menu);
    press_row(h, row);
}

/// Строка меню с галочкой — флажок, без неё — кнопка.
fn press_row(h: &mut Harness<'_, App>, row: &str) {
    h.get_all_by_label(row).last().unwrap().click();
    h.run();
}

fn answer(h: &mut Harness<'_, App>, question: &str, reply: &str) {
    assert_eq!(h.state().asked(), Some(question));
    press(h, Role::Button, reply);
}

/// Ctrl и Shift с правой кнопкой меняют числа у кнопок, а у подписей «Отсчёт» и «Начал» открывают то же меню.
#[test]
fn origin_captions_of_the_object_window_only_have_the_menu() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("объект-отсчёт");
    let mut harness = open(&fixture.path, "vertices");
    legacy(&mut harness);
    let h = &mut harness;
    run(h, "Параметры объекта…");
    press(h, Role::Tab, "Цифр");
    fill(h, "Отсчёт X", "3");
    h.key_press(Key::Enter);
    h.run();
    let caption = h.get_by_role_and_label(Role::Label, "Отсчёт").rect().center();
    for keys in [Modifiers::SHIFT, Modifiers::COMMAND] {
        clicks(h, caption, 1, keys, RIGHT);
        assert_eq!(value(h, "Отсчёт X"), "3.00");
        assert!(h.query_by_label("Копировать").is_some(), "{keys:?}: меню");
        h.key_press(Key::Escape);
        h.run();
    }
    press(h, Role::Tab, "Норм");
    shot(h, "объект-норм");
}

/// Найденное начало UV действует точно, а в полях стоит с двумя знаками — и таким остаётся без «Авто».
#[test]
fn the_uv_origin_is_shown_with_two_decimals() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("объект-начало", |p| {
        for (v, u) in p.vertices.iter_mut().zip([0.1, 0.123_45, 0.2, 0.3]) {
            v.uv = [u, u];
        }
    });
    let mut harness = open(&fixture.path, "vertices");
    legacy(&mut harness);
    let h = &mut harness;
    h.state_mut().pick_vertices([0, 1]);
    run(h, "Параметры объекта…");
    press(h, Role::Tab, "UV");
    pull_grip(h, "Тянуть: UV Движ U", eframe::egui::vec2(-10.0, 0.0));
    assert_eq!(value(h, "Начало U"), "0.00", "движению начало не нужно");
    undo(h);
    press(h, Role::Button, "Правка");
    press(h, Role::Button, "UV");
    press(h, Role::Button, "Отразить");
    press(h, Role::Button, "U");
    // Середина — 0.111725: точки меняются местами без сдвига.
    let us = [0, 1].map(|v| pmx(h).vertices[v].uv[0]);
    assert!((us[0] - 0.123_45).abs() < 1e-5 && (us[1] - 0.1).abs() < 1e-5, "{us:?}");
    assert_eq!(value(h, "Начало U"), "0.11");
}

/// Ctrl+E меняет шесть вещей в показе и возвращает только их.
#[test]
fn vertex_editing_mode_returns_only_what_it_changed() {
    use pmx_app::settings::{Display, OldMode};
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("объект-режим");
    let mut harness = open(&fixture.path, "vertices");
    legacy(&mut harness);
    let h = &mut harness;
    run(h, "Параметры объекта…");
    let show = |h: &Harness<'_, App>| *h.state().settings().show();
    let before = show(h);
    from_menu(h, "Правка", "Режим редактирования вершин");
    let mut wanted = before;
    (wanted.background, wanted.old.mode, wanted.old.faces) = (Some([0.0; 3]), OldMode::Wire, false);
    (wanted.points, wanted.marks) = (true, true);
    assert!(show(h) == wanted, "{:?}", show(h));
    shot(h, "объект-режим");
    run(h, "Показывать нормали");
    from_menu(h, "Правка", "Режим редактирования вершин");
    let after = show(h);
    assert_ne!(after.normals, before.normals, "включённое тем временем остаётся");
    let mut old = after.old;
    old.chosen_normals = before.old.chosen_normals;
    assert!(Display { normals: before.normals, old, ..after } == before);
}

#[test]
fn mirror_questions_are_those_of_pmx_editor() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("объект-вопросы");
    let mut harness = open(&fixture.path, "vertices");
    legacy(&mut harness);
    let h = &mut harness;
    run(h, "Параметры объекта…");
    let ask = |h: &mut Harness<'_, App>, row: &str| {
        from_menu(h, "Правка", "Зеркальное отображение");
        press_row(h, row);
    };
    ask(h, "Сброс");
    answer(h, "Сброс зеркального изображения между вершинами на форму текущего. Продолжить?", "Да");
    ask(h, "Диапазон…");
    fill(h, "Расстояние определения зеркальности", "0.5");
    press(h, Role::Button, "OK");
    let question = "Затем зеркальные связи будут построены заново. Продолжить? (Для проверки по региону это не нужно.)";
    answer(h, question, "Нет");
    ask(h, "Проверять регион");
    assert!(h.state().asked().unwrap().starts_with("Регион зеркальных объектов определяется прямо перед правкой."));
}

/// Alt с правой кнопкой бросает начатое не во всех режимах.
#[test]
fn alt_right_click_keeps_the_bone_chain() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("расширенное-alt");
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    let h = &mut harness;
    run(h, "Построение щелчками…");
    press(h, Role::Button, "Пуск");
    let [a, b, empty] = [[5.6, 3.0, 0.0], [7.0, 3.0, 0.0], [7.0, 6.0, 0.0]].map(|p| at(h, p));
    let row = |h: &Harness<'_, App>, text: &str| h.query_by_role_and_label(Role::ListBoxOption, text).is_some();
    let corner = pmx(h).vertices.len().to_string();
    clicks(h, a, 1, Modifiers::NONE, LEFT);
    assert!(row(h, &corner));
    clicks(h, empty, 1, Modifiers::ALT, RIGHT);
    assert!(!row(h, &corner));
    press(h, Role::Tab, "Кость");
    clicks(h, a, 1, Modifiers::NONE, LEFT);
    clicks(h, b, 1, Modifiers::NONE, LEFT);
    assert!(row(h, "Новая кость1") && row(h, "Новая кость2"));
    clicks(h, empty, 1, Modifiers::ALT, RIGHT);
    assert!(row(h, "Новая кость1") && row(h, "Новая кость2"));
}

/// Место курсора видно и до «Пуска», а набранное в окне действует только с Enter.
#[test]
fn the_building_window_takes_numbers_on_enter() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("расширенное-числа");
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    let h = &mut harness;
    run(h, "Построение щелчками…");
    let spot = at(h, [5.6, 3.0, 0.0]);
    let seen = |h: &mut Harness<'_, App>| {
        h.hover_at(spot);
        h.run();
        let label = h.get_by_label_contains("( ").accesskit_node();
        label.value().or(label.label()).unwrap()
    };
    // Плоскость курсора повёрнута к зрителю и проходит через центр.
    let first = seen(h);
    assert_ne!(first, "( 0, 0, 0 )");
    fill(h, "Центр курсора Z", "5");
    h.key_press(Key::Tab);
    h.run();
    assert_eq!(value(h, "Центр курсора Z"), "5.0");
    assert_eq!(seen(h), first, "ещё не приняли");
    // Enter в любом поле ряда принимает его целиком.
    h.get_by_role_and_label(Role::TextInput, "Центр курсора X").focus();
    h.run();
    h.key_press(Key::Enter);
    h.run();
    assert_ne!(seen(h), first);
    // Не принятое забывается вместе с закрытым окном.
    fill(h, "Центр курсора Y", "7");
    h.key_press(Key::Tab);
    h.run();
    for _ in 0..2 {
        run(h, "Построение щелчками…");
    }
    assert_eq!(["Центр курсора Y", "Центр курсора Z"].map(|name| value(h, name)), ["0.0", "5.0"]);

    press(h, Role::Tab, "Физ - Прив");
    press(h, Role::RadioButton, "Добав. каркас");
    press(h, Role::Button, "Пуск");
    fill(h, "Размер каркаса X", "2");
    h.key_press(Key::Tab);
    h.run();
    clicks(h, spot, 1, Modifiers::NONE, LEFT);
    assert_eq!(pmx(h).rigid_bodies.last().unwrap().size[0], 1.0);
    undo(h);
    h.get_by_role_and_label(Role::TextInput, "Размер каркаса X").focus();
    h.run();
    h.key_press(Key::Enter);
    h.run();
    clicks(h, spot, 1, Modifiers::NONE, LEFT);
    assert_eq!(pmx(h).rigid_bodies.last().unwrap().size[0], 2.0);
}

/// Помощник берёт только виды, чьи кнопки нажаты, и забывает собранное вместе с моделью.
#[test]
fn the_selection_helper_takes_enabled_kinds_and_forgets_the_model() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("помощник-виды");
    let mut harness = open(&fixture.path, "vertices");
    legacy(&mut harness);
    let h = &mut harness;
    run(h, "Работать с костями");
    h.state_mut().pick_vertices([0, 1]);
    h.state_mut().select_many(List::Bones, &[1]);
    run(h, "Работать с вершинами");
    run(h, "Наборы выбора…");
    // Строки меню доступны всегда и без набора ничего не делают.
    for row in ["Имя", "Поднять", "Опустить", "Удалить"] {
        press(h, Role::Button, "Правка ▾");
        assert!(!blocked(h, Role::Button, row), "{row}");
        press(h, Role::Button, row);
        assert_eq!(h.state().asked(), None);
    }
    shot(h, "помощник-виды");
    // «Всё» показывает собранное: ставит его в 3D-вид.
    let taken = |h: &mut Harness<'_, App>| {
        press(h, Role::Button, "Всё");
        (h.state().selected_vertices(), h.state().selected_all(List::Bones))
    };
    press(h, Role::Button, "Загрузить");
    assert_eq!(taken(h), (vec![], vec![1]));
    run(h, "Работать с вершинами");
    h.state_mut().pick_vertices([0, 1]);
    press(h, Role::Button, "Загрузить");
    assert_eq!(taken(h), (vec![0, 1], vec![1]));
    // С Ctrl отнимают от выбранного сейчас, а выключенный вид идёт пустым.
    run(h, "Работать с костями");
    h.state_mut().pick_vertices([0, 1, 2]);
    h.state_mut().select_many(List::Bones, &[0, 1]);
    h.run();
    let all = h.get_all_by_role_and_label(Role::Button, "Всё").last().unwrap().rect().center();
    clicks(h, all, 1, Modifiers::COMMAND, LEFT);
    assert_eq!((h.state().selected_vertices(), h.state().selected_all(List::Bones)), (vec![2], vec![]));
    h.state_mut().new_model();
    h.run();
    h.state_mut().select(List::Bones, Some(0));
    assert_eq!(taken(h), (vec![], vec![]));
}
