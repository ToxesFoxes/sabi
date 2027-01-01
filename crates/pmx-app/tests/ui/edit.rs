//! Прежний вид Sabi ведёт себя как PMX Editor: edit.

use super::*;
use mmd_format::pmx::{BodyMode, BodyShape, MaterialFlags, NONE, Skinning, SoftBody, SoftBodyFlags, VertexOffset};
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
        ("Торус", &[("Внутр размер:", "1.0"), ("Внешн размер:", "5.0"), ("Делений↔ :", "8"), ("Делений↕ :", "12")]),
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

/// Окна второго вида: свои подсказки, общие наборы помощника, а после закрытия дочерние окна сами не возвращаются.
#[test]
fn the_second_window_shares_the_sets_and_forgets_its_dialogs() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("второе-наборы");
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    let h = &mut harness;
    run(h, "Дополнительное окно");
    assert!(h.query_by_label("Дополнительное: Кости (B)").is_none(), "клавиш в подсказках нет");
    let add = |h: &mut Harness<'_, App>, name: &str| {
        press(h, Role::Button, "Загрузить");
        press(h, Role::Button, " + ");
        h.run();
        shot(h, "второе-имя");
        press(h, Role::Button, "OK");
        assert!(h.state().settings().guide_sets.iter().any(|s| s.name == name), "{name}");
        assert_eq!(h.state().second().map(|s| s.settings().guide_sets.clone()), Some(h.state().settings().guide_sets.clone()));
    };
    h.state_mut().second_mut().unwrap().pick_vertices([0, 1]);
    press(h, Role::Button, "Дополнительное: Помощник выделения");
    add(h, "Пресет1");
    // Окно закрыли и открыли: помощник остаётся закрытым.
    run(h, "Дополнительное окно");
    run(h, "Дополнительное окно");
    assert!(h.state().is_second_shown() && h.query_by_label("Готовый набор").is_none());
    h.state_mut().pick_vertices([2]);
    run(h, "Наборы выбора…");
    add(h, "Пресет2");
    shot(h, "второе-помощник");
}

/// Показ второго окна начинается со стандартного, а не с главного окна, и сохраняется отдельно по просьбе.
#[test]
fn the_second_window_keeps_a_look_of_its_own() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("второе-показ");
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    let h = &mut harness;
    run(h, "Параметры отображения…");
    press(h, Role::CheckBox, "Норм");
    run(h, "Параметры отображения…");
    let normals = |h: &Harness<'_, App>| (h.state().settings().old_display.normals, second_normals(h));
    fn second_normals(h: &Harness<'_, App>) -> bool {
        h.state().second().unwrap().settings().old_display.normals
    }
    run(h, "Дополнительное окно");
    assert_eq!(normals(h), (true, false));

    press(h, Role::Button, "Дополнительное: Параметры отображения");
    press(h, Role::CheckBox, "Норм");
    press(h, Role::CheckBox, "Каркас1");
    assert_eq!(h.state().settings().second_show, None, "сама перемена не запоминается");
    press(h, Role::Button, "Файл");
    press(h, Role::Button, "Сохранить");
    press(h, Role::Button, "Да");
    let saved = h.state().settings().second_show.clone().unwrap();
    assert!(saved.display.normals && saved.bodies && !saved.bones && !saved.display.points);
    press(h, Role::CheckBox, "Норм");
    run(h, "Закрыть добавочные виды");
    run(h, "Дополнительное окно");
    assert!(second_normals(h), "новое окно берёт сохранённое");
}

/// Кость, выбранная во втором окне, выбирается и в «Трансформации».
#[test]
fn bones_chosen_in_the_second_window_reach_the_transform_window() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("второе-кости");
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    let h = &mut harness;
    run(h, "Трансформации");
    run(h, "Дополнительное окно");
    let there = |h: &Harness<'_, App>| h.state().transform().unwrap().selected_all(List::Bones);
    let choose = |h: &mut Harness<'_, App>, bones: &[usize]| {
        h.state_mut().second_mut().unwrap().select_many(List::Bones, bones);
        h.run();
    };
    choose(h, &[1]);
    assert_eq!((h.state().selected_all(List::Bones), there(h)), (vec![1], vec![1]));
    // «Удерживать выделение костей» окна «Трансформации» пустой выбор не принимает.
    let ctx = h.ctx.clone();
    assert!(h.state_mut().transform_mut().unwrap().run_command("Удерживать выбор костей", &ctx));
    choose(h, &[]);
    assert_eq!((h.state().selected_all(List::Bones), there(h)), (vec![], vec![1]));
}

/// Ячейка памяти держит только включённые виды, грани отдельно от вершин, а материалов не касается.
#[test]
fn memory_cells_keep_the_kinds_that_are_switched_on() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("ячейки");
    let mut harness = open(&fixture.path, "vertices");
    legacy(&mut harness);
    let h = &mut harness;
    run(h, "Параметры объекта…");
    let ready = |h: &Harness<'_, App>, n: usize| !blocked(h, Role::Button, &format!("Выбрать из ячейки {n}"));
    let with = |h: &mut Harness<'_, App>, label: &str, keys: Modifiers| {
        let at = h.get_by_role_and_label(Role::Button, label).rect().center();
        clicks(h, at, 1, keys, LEFT);
    };
    h.state_mut().pick_vertices([0, 1]);
    h.state_mut().select_many(List::Bones, &[1]);
    h.state_mut().select_many(List::Materials, &[0]);
    h.run();
    press(h, Role::Button, "Запомнить в ячейку 1");
    // Кости выключены: в ячейке их нет, и чтение снимает их выбор, а материал не трогает.
    h.state_mut().pick_vertices([2]);
    h.state_mut().select_many(List::Materials, &[1]);
    h.run();
    press(h, Role::Button, "Выбрать из ячейки 1");
    let now = |h: &Harness<'_, App>| (h.state().selected_vertices(), h.state().selected_all(List::Bones));
    assert_eq!((now(h), h.state().selected_all(List::Materials)), ((vec![0, 1], vec![]), vec![1]));
    h.state_mut().pick_vertices([1, 2]);
    h.run();
    with(h, "Выбрать из ячейки 1", Modifiers::SHIFT);
    assert_eq!(now(h).0, [0, 1, 2]);
    with(h, "Выбрать из ячейки 1", Modifiers::COMMAND);
    assert_eq!(now(h).0, [2]);
    // Пустой выбор ячейку не трогает, а с Ctrl очищает.
    h.state_mut().pick_vertices([]);
    h.run();
    press(h, Role::Button, "Запомнить в ячейку 1");
    assert!(ready(h, 1) && !ready(h, 2));
    with(h, "Запомнить в ячейку 1", Modifiers::COMMAND);
    assert!(!ready(h, 1));
}

/// Окно отражения весов помнит вершины и число последнего законченного расчёта.
#[test]
fn the_weight_mirror_window_takes_its_vertices_at_once() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture =
        Fixture::with("отражение-окно", |p| p.vertices[1].skinning = Skinning::Bdef2 { bones: [1, 0], weight: 0.75 });
    let mut harness = open(&fixture.path, "vertices");
    legacy(&mut harness);
    let h = &mut harness;
    let at = pmx(h).vertices[1].position;
    let other = pmx(h).vertices.iter().position(|v| v.position[0] == -at[0] && v.position[1] == at[1]).unwrap();
    h.state_mut().pick_vertices([other]);
    run(h, "Отразить веса");
    assert!(!blocked(h, Role::Button, "Отмена"));
    shot(h, "отражение-окно");
    // Закрытое без расчёта окно набранного не помнит.
    fill(h, "Число соседей", "3");
    h.get_by_label("Close window").click();
    h.run();
    run(h, "Отразить веса");
    assert_eq!(value(h, "Число соседей"), "1");
    fill(h, "Число соседей", "2");
    // Выбор, сменившийся при открытом окне, расчёта не меняет.
    h.state_mut().pick_vertices([1]);
    press_now(h, "Пуск");
    for _ in 0..200 {
        h.step();
        if h.query_by_label("Пуск").is_none() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    h.run();
    assert_ne!(pmx(h).vertices[other].skinning, Skinning::Bdef1 { bone: 0 });
    assert_eq!(pmx(h).vertices[1].skinning, Skinning::Bdef2 { bones: [1, 0], weight: 0.75 });
    run(h, "Отразить веса");
    assert_eq!(value(h, "Число соседей"), "2");
}

/// Отчёт собирается при открытии окна и по кнопкам, а не за каждой правкой.
#[test]
fn the_check_window_prints_the_report_of_pmx_editor() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("отчёт", |p| {
        p.bones[1].name = p.bones[0].name.clone();
        p.textures = vec!["рядом.png".into(), "нет.png".into()];
        (p.materials[0].texture, p.materials[1].texture) = (0, 1);
    });
    std::fs::write(fixture.dir.join("рядом.png"), "есть").unwrap();
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    let h = &mut harness;
    run(h, "Проверка модели");
    shot(h, "отчёт");
    let text = value(h, "Замечания");
    for part in [
        "■ Формат\nДобавочных UV: 0 | ... ○ OK\n\n■ Модель\n",
        "Без текстуры : 1 | ... × Надо исправить текстуру у материалов.\n(1)\n",
        "Одинаковых имён : 1 | ... × Надо исправить одинаковые имена костей.\n(1)\n",
        "\n■ Привязки\n",
    ] {
        assert!(text.contains(part), "{part}\n{text}");
    }
    // Окно открывается больше своей основы 454×411: OK стоит у правого нижнего угла.
    let place = h.get_by_role_and_label(Role::TextInput, "Замечания").rect().min;
    let ok = h.get_by_role_and_label(Role::Button, "OK").rect().min - place;
    assert!(ok.x > 440.0 && ok.y > 430.0, "{ok:?}");

    h.state_mut().select(List::Bones, Some(1));
    h.run();
    press(h, Role::Button, "Кости: Удалить");
    assert_eq!(value(h, "Замечания"), text, "до кнопки отчёт прежний");
    press(h, Role::Button, "Проверить");
    let after = value(h, "Замечания");
    assert!(after != text && after.contains("Количество : 1 | ... ○ OK"), "{after}");
    press(h, Role::Button, "○");
    let bad = value(h, "Замечания");
    assert!(!bad.contains("○") && !bad.contains("■ Формат") && bad.contains("Без текстуры : 1"), "{bad}");
    press(h, Role::Button, "×");
    assert!(!value(h, "Замечания").contains("×"));
}

/// Файл позы с такими костями: имя, сдвиг и поворот.
fn pose_file(fixture: &Fixture, name: &str, bones: &[(&str, [f32; 3])]) -> PathBuf {
    let bone = |(name, translation): &(&str, [f32; 3])| mmd_format::vpd::VpdBone {
        name: (*name).into(),
        translation: *translation,
        rotation: [0.0, 0.0, 0.0, 1.0],
    };
    let path = fixture.dir.join(name);
    let vpd = mmd_format::vpd::Vpd { bones: bones.iter().map(bone).collect(), ..Default::default() };
    fs::write(&path, vpd.to_bytes()).unwrap();
    path
}

/// Увеличить выбранную в «Трансформациях» кость в `by` раз.
fn grow(harness: &mut Harness<'_, App>, bone: &str, by: &str) {
    press(harness, Role::ListBoxOption, bone);
    press(harness, Role::Tab, "Размер");
    for axis in ["X", "Y", "Z"] {
        fill(harness, &format!("Размер {axis}"), by);
    }
    press(harness, Role::Button, "ОК");
}

/// Сдвиг по X и размер кости в «Трансформациях».
fn stands(harness: &Harness<'_, App>, bone: usize) -> (f32, f32) {
    let shift = harness.state().transform().unwrap().shift_of(bone);
    (shift.translation.x, shift.scale.x)
}

#[test]
fn a_pose_file_moves_only_its_own_bones() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = transform::movable("правка-поза-из-файла");
    let mut harness = transform::transforming(&fixture);
    grow(&mut harness, "0 : центр", "2");
    let still = [0.0, 0.0, 0.0, 1.0];
    let child = harness.state_mut().transform_mut().unwrap();
    child.set_pose(1, [5.0, 0.0, 0.0], still);
    child.set_morph_weight(0, 1.0);
    child.load_pose(pose_file(&fixture, "поза.vpd", &[("центр", [3.0, 0.0, 0.0])]));
    harness.run();
    assert_eq!((stands(&harness, 0), stands(&harness, 1)), ((3.0, 2.0), (5.0, 1.0)));
    assert_eq!(harness.state().transform().unwrap().morph_weight(0), 0.0, "морфы, которых нет в файле, обнуляются");

    // Вне «Трансформаций» файл задаёт всю позу.
    harness.state_mut().set_physics(false);
    harness.state_mut().enter_pose();
    harness.state_mut().set_pose(1, [5.0, 0.0, 0.0], still);
    harness.state_mut().load_pose(fixture.dir.join("поза.vpd"));
    harness.run();
    assert_eq!(harness.state().pose_of(0).unwrap().0[0], 3.0);
    assert!(harness.state().pose_of(1).is_none_or(|p| p.0 == [0.0; 3]));
}

#[test]
fn a_broken_pose_file_is_named_only_when_chosen_in_the_slider_menu() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = transform::movable("правка-чужая-поза");
    let mut harness = transform::transforming(&fixture);
    let bad = fixture.dir.join("чужая.vpd");
    fs::write(&bad, "просто текст").unwrap();
    let child = harness.state_mut().transform_mut().unwrap();
    child.load_pose(bad.clone());
    assert_eq!(child.last_error(), None);
    child.stage_drop(vec![bad.clone()]);
    harness.run();
    assert_eq!(harness.state().transform().unwrap().last_error(), None);

    transform::choose(&mut harness, transform::LOOK, "Управление позами...");
    let over = harness.get_by_role_and_label(Role::Button, "Поза А").rect().center();
    harness.event(eframe::egui::Event::PointerMoved(over));
    harness.step();
    transform::drop_file(&mut harness, &bad);
    assert_eq!(harness.state().transform().unwrap().last_error(), None);

    // Обычный вид о таком файле говорит.
    harness.state_mut().load_pose(bad);
    assert!(harness.state().last_error().is_some());
}

/// Движение первой кости до 30-го кадра, в котором ключи чужой кости идут до 90-го.
fn long_motion(fixture: &Fixture, change: impl FnOnce(&mut mmd_format::vmd::Vmd)) -> PathBuf {
    let path = transform::motion(fixture, "one.vmd", 3.0);
    let mut vmd = mmd_format::vmd::Vmd::from_bytes(&fs::read(&path).unwrap()).unwrap();
    let alien = mmd_format::vmd::BoneKey { name: "чужая".into(), frame: 90, ..vmd.bones[0] };
    vmd.bones.push(alien);
    change(&mut vmd);
    fs::write(&path, vmd.to_bytes()).unwrap();
    path
}

fn switch(harness: &mut Harness<'_, App>, button: &str) {
    press(harness, Role::Button, &format!("Трансформации: {button}"));
}

#[test]
fn a_new_round_starts_from_the_first_frame_with_bodies_in_place() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("правка-круг", |p| {
        p.bones[0].flags |= mmd_format::pmx::BoneFlags::MOVABLE;
        p.joints.clear();
    });
    transform::standard_list(&fixture, &[&long_motion(&fixture, |_| {})]);
    let mut harness = transform::transforming(&fixture);
    switch(&mut harness, "Физика");
    switch(&mut harness, "Движения");
    let body = |harness: &Harness<'_, App>| harness.state().transform().unwrap().shown_body(1).unwrap();
    let frames = |harness: &Harness<'_, App>| harness.state().transform().unwrap().stage_counter();
    transform::next_frame(&mut harness, 31);
    assert!((transform::moved(&harness) - 3.0).abs() < 1e-3, "{}", transform::moved(&harness));
    let counter = frames(&harness);
    assert!(counter.is_none_or(|text| text.ends_with("Frame : 31")), "показан последний кадр");
    transform::next_frame(&mut harness, 1);
    assert_eq!(transform::moved(&harness), 0.0, "ключи костей, которых в модели нет, круг не продлевают");
    let at = body(&harness);
    assert!((at[0].abs() < 1e-3) && (at[1] - 8.0).abs() < 1e-3, "тело встало по первому кадру: {at:?}");
    transform::next_frame(&mut harness, 1);
    assert!((transform::moved(&harness) - 0.1).abs() < 1e-3);

    // «В начало» меняет только номер кадра: поза остаётся до следующего.
    transform::next_frame(&mut harness, 9);
    let (x, at) = (transform::moved(&harness), body(&harness));
    assert!((x - 1.0).abs() < 1e-3, "{x}");
    harness.key_press_modifiers(Modifiers::COMMAND, Key::I);
    harness.run();
    assert_eq!((transform::moved(&harness), body(&harness)), (x, at));
    transform::next_frame(&mut harness, 1);
    assert_eq!(transform::moved(&harness), 0.0);
    assert!(body(&harness)[1] < 7.0, "тела на места не возвращаются");
}

#[test]
fn ik_keys_of_a_motion_switch_the_ik_for_good() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("правка-ключи-ИК", |p| {
        use mmd_format::pmx::BoneFlags as F;
        let both = F::MOVABLE | F::ROTATABLE;
        p.bones[0].flags |= both;
        let mut add = |name: &str, parent, position| {
            p.bones.push(Bone { name: name.into(), parent, position, ..Bone::default() });
            p.bones.last_mut().unwrap().flags |= both;
        };
        add("бедро", -1, [0.0, 8.0, 0.0]);
        add("голень", 2, [0.0, 4.0, -0.2]);
        add("стопа", 3, [0.0, 0.0, 0.0]);
        add("ИК", 0, [0.0, 0.0, 0.0]);
        let link = |bone| mmd_format::pmx::IkLink { bone, limit: None };
        p.bones[5].flags |= F::IK;
        p.bones[5].ik = mmd_format::pmx::Ik { target: 4, loop_count: 40, limit_angle: 1.0, links: vec![link(3), link(2)] };
    });
    let path = long_motion(&fixture, |vmd| {
        let key = |frame, on| mmd_format::vmd::IkKey { frame, visible: 1, states: vec![("ИК".into(), on)] };
        vmd.ik = Some(vec![key(10, 0), key(40, 1)]);
    });
    transform::standard_list(&fixture, &[&path]);
    let mut harness = transform::transforming(&fixture);
    let foot = |harness: &Harness<'_, App>| harness.state().transform().unwrap().posed_bone(4).unwrap()[0];
    harness.state_mut().transform_mut().unwrap().set_pose(5, [2.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]);
    harness.run();
    assert!(foot(&harness) > 1.5, "{}", foot(&harness));
    switch(&mut harness, "Движения");
    transform::next_frame(&mut harness, 10);
    assert!(foot(&harness) > 1.5, "до первого ключа ИК включён: {}", foot(&harness));
    transform::next_frame(&mut harness, 1);
    assert_eq!(foot(&harness), 0.0);
    // Движение выключили, а ИК остался таким, каким оно его сделало.
    switch(&mut harness, "Движения");
    assert_eq!(foot(&harness), 0.0);
    // Ключи ИК продлевают круг: после сорокового кадра ИК снова включён.
    switch(&mut harness, "Движения");
    transform::next_frame(&mut harness, 30);
    assert!(foot(&harness) > 1.5, "{}", foot(&harness));
}

#[test]
fn a_bone_that_was_only_scaled_still_follows_the_motion() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = transform::movable("правка-размер-движение");
    transform::standard_list(&fixture, &[&transform::motion(&fixture, "one.vmd", 3.0)]);
    let mut harness = transform::transforming(&fixture);
    grow(&mut harness, "0 : центр", "2");
    switch(&mut harness, "Движения");
    transform::next_frame(&mut harness, 11);
    let (x, size) = stands(&harness, 0);
    assert!((x - 1.0).abs() < 1e-3 && size == 2.0, "{x} {size}");
    // Без движения кость ставят рукой, но оно её потом ведёт снова.
    switch(&mut harness, "Движения");
    harness.state_mut().transform_mut().unwrap().set_pose(0, [7.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0]);
    harness.run();
    assert_eq!(stands(&harness, 0), (7.0, 2.0));
    switch(&mut harness, "Движения");
    transform::next_frame(&mut harness, 1);
    let (x, size) = stands(&harness, 0);
    assert!((x - 1.1).abs() < 1e-3 && size == 2.0, "{x} {size}");

    // Сброшенную кость ведёт движение, а сдвинутую рукой — уже нет, сколько её ни увеличивай.
    // Сам сброс — тоже правка позы и ведёт движение на кадр вперёд.
    press(&mut harness, Role::Button, "Сброс");
    transform::next_frame(&mut harness, 1);
    let (x, size) = stands(&harness, 0);
    assert!((x - 1.3).abs() < 1e-3 && size == 1.0, "{x} {size}");
    harness.state_mut().transform_mut().unwrap().set_pose(0, [7.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0]);
    grow(&mut harness, "0 : центр", "2");
    transform::next_frame(&mut harness, 1);
    assert_eq!(stands(&harness, 0), (7.0, 2.0));
}

#[test]
fn bodies_without_bones_go_with_the_first_bone() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("правка-тела-без-костей", |p| {
        p.bones[0].flags |= mmd_format::pmx::BoneFlags::MOVABLE;
        p.rigid_bodies.push(RigidBody { bone: -1, position: [20.0, 60.0, 0.0], ..p.rigid_bodies[0].clone() });
        p.joints.push(Joint { body_a: 2, body_b: -1, position: [20.0, 61.0, 0.0], ..Joint::default() });
        p.joints.push(Joint { body_a: -1, body_b: 2, position: [20.0, 62.0, 0.0], ..Joint::default() });
    });
    let mut harness = transform::transforming(&fixture);
    harness.state_mut().transform_mut().unwrap().set_pose(0, [5.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0]);
    harness.run();
    for physics in [false, true] {
        if physics {
            switch(&mut harness, "Физика");
            transform::next_frame(&mut harness, 2);
        }
        let child = harness.state().transform().unwrap();
        let posed = child.posed_model().unwrap();
        let close = |a: [f32; 3], x: f32| assert!((a[0] - x).abs() < 1e-3, "физика {physics}: {a:?}");
        close(child.shown_body(2).unwrap(), 25.0);
        close(posed.rigid_bodies[2].position, 25.0);
        close(posed.joints[1].position, 25.0);
        // Соединение без первого тела остаётся где было.
        close(posed.joints[2].position, 20.0);
        assert_eq!((posed.rigid_bodies[2].bone, posed.joints[1].body_b, posed.joints[2].body_b), (-1, -1, 2));
    }
}

#[test]
fn the_physics_of_the_transform_window_is_that_of_pmx_editor() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("правка-физика", |p| {
        let free = RigidBody { linear_damping: 0.0, angular_damping: 0.0, collision_mask: 0, mass: 1.0, ..p.rigid_bodies[1].clone() };
        p.rigid_bodies[0].collision_mask = 0;
        p.joints.clear();
        p.rigid_bodies[1] = RigidBody { linear_damping: 0.9, ..free.clone() };
        p.rigid_bodies.push(RigidBody { position: [20.0, 60.0, 0.0], bone: -1, ..free });
        // Пределы сдвига у точечного соединения ничего не значат.
        p.joints.push(Joint {
            kind: mmd_format::pmx::JointKind::PointToPoint,
            body_a: 0,
            body_b: 1,
            position: [0.0, 2.0, 0.0],
            linear_lower: [1.0; 3],
            linear_upper: [-1.0; 3],
            ..Joint::default()
        });
        p.header.version = 2.1;
    });
    let mut harness = transform::transforming(&fixture);
    switch(&mut harness, "Физика");
    let body = |harness: &Harness<'_, App>, body: usize| harness.state().transform().unwrap().shown_body(body).unwrap();
    transform::next_frame(&mut harness, 15);
    // Ускорение — 9,81 на множитель 10: по пройденному пути видно, сколько было шагов и какое оно.
    // На 30 кадрах в секунду каждый кадр — два шага по одной шестидесятой, и ещё один тела делают при включении.
    let way = (60.0 - body(&harness, 2)[1]) * 60.0 * 60.0 * 2.0;
    let steps = ((way / 98.1 + 0.25).sqrt() - 0.5).round();
    assert_eq!(steps, 31.0);
    let pull = way / (steps * (steps + 1.0));
    assert!((pull - 98.1).abs() < 0.03, "{pull}");
    let held = body(&harness, 1);
    let far = (held[0].powi(2) + (held[1] - 2.0).powi(2) + held[2].powi(2)).sqrt();
    assert!((far - 6.0).abs() < 0.3, "соединение держит: {held:?}");
}

/// Без кости гаснут только поворот и сдвиг; остальные кнопки нажимаются и ничего не двигают.
#[test]
fn the_transform_window_without_a_bone_keeps_its_buttons() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = transform::movable("трансформации-без-кости");
    let mut harness = transform::transforming(&fixture);
    let h = &mut harness;
    h.state_mut().transform_mut().unwrap().select(List::Bones, None);
    h.run();
    let origin = pmx(h).bones.len();
    let still = |h: &Harness<'_, App>| {
        let own = h.state().transform().unwrap();
        (0..origin).all(|b| own.pose_of(b).is_none_or(|p| p.0 == [0.0; 3]) && own.shift_of(b).scale.x == 1.0)
    };
    let mirror = "Трансформации: Отразить позу на парную кость";
    assert!(!blocked(h, Role::Button, "Сброс") && !blocked(h, Role::Button, mirror));
    press(h, Role::Button, "Сброс");
    press(h, Role::Button, mirror);
    assert!(h.state().transform().unwrap().last_error().is_none());
    press(h, Role::Tab, "Размер");
    assert!(!blocked(h, Role::Button, "ОК") && !blocked(h, Role::CheckBox, "Добавить к текущ."));
    fill(h, "Размер X", "2");
    press(h, Role::Button, "ОК");
    assert!(still(h));
    shot(h, "трансформации-размер-без-кости");
    // «Сброс» страницы ставит X во все три поля и без кости.
    h.get_all_by_role_and_label(Role::Button, "Сброс").next().unwrap().click();
    h.run();
    assert_eq!(value(h, "Размер Z").parse::<f32>().unwrap(), 2.0);
    press(h, Role::Tab, "Значения");
    assert!(blocked(h, Role::Button, "Вращ") && blocked(h, Role::Button, "Движ"));
    press(h, Role::Button, "Огранич.");
    assert!(!blocked(h, Role::Button, "Вращ") && !blocked(h, Role::Button, "Движ"));
    press(h, Role::Button, "Движ");
    assert!(still(h));
}

#[test]
fn a_pose_is_mirrored_only_onto_a_bone_with_the_other_sign() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("трансформации-пара", |p| {
        for (name, x) in [("前左髪", 2.0), ("前右髪", -2.0), ("足左", 3.0), ("足右", -3.0)] {
            p.bones.push(mmd_format::pmx::Bone { name: name.into(), parent: 0, position: [x, 6.0, 0.0], ..Default::default() });
        }
    });
    let mut harness = transform::transforming(&fixture);
    let h = &mut harness;
    let pose = |h: &Harness<'_, App>, bone| h.state().transform().unwrap().pose_of(bone).map_or([0.0; 3], |p| p.0);
    let mirror = "Трансформации: Отразить позу на парную кость";
    for (bone, row) in [(2, "2 : 前左髪"), (4, "4 : 足左")] {
        h.state_mut().transform_mut().unwrap().set_pose(bone, [1.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0]);
        press(h, Role::ListBoxOption, row);
        if bone == 4 {
            press(h, Role::Button, mirror);
            assert_eq!(pose(h, 5), [-1.0, 0.0, 0.0]);
        } else {
            press(h, Role::Button, mirror);
            assert_eq!(h.state().transform().unwrap().last_error(), Some("Парная кость не найдена."));
            assert_eq!(pose(h, 3), [0.0; 3], "знак в середине имени не считается");
            press(h, Role::Button, "OK");
        }
    }
}

/// Окно «Расширенное редактирование» ставит типу нулевую кость и нулевую долю и не трогает ось.
#[test]
fn bone_types_of_the_building_window_have_their_own_numbers() {
    use mmd_format::pmx::BoneFlags;
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("расширенное-типы", |p| {
        p.bones[0].flags |= BoneFlags::TAIL_IS_BONE | BoneFlags::FIXED_AXIS;
        (p.bones[0].tail_bone, p.bones[0].fixed_axis) = (1, [1.0, 0.0, 0.0]);
    });
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    let h = &mut harness;
    run(h, "Построение щелчками…");
    press(h, Role::Tab, "Кость");
    press(h, Role::RadioButton, "Тип:");
    press(h, Role::Button, "Пуск");
    let spot = at(h, pmx(h).bones[0].position);
    for (kind, parent, ratio) in [("8 : Кручения", NONE, 1.0), ("5 : Под влиянием вращения", 0, 1.0), ("9 : Вращение связи", 0, 0.0)]
    {
        press(h, Role::ComboBox, "Тип кости");
        h.get_all_by_label_contains(kind).last().unwrap().click();
        h.run();
        clicks(h, spot, 1, Modifiers::NONE, LEFT);
        let bone = &pmx(h).bones[0];
        assert_eq!(bone.flags.contains(BoneFlags::FIXED_AXIS), kind.ends_with("Кручения"));
        assert_eq!(bone.flags.contains(BoneFlags::INHERIT_ROTATION), !kind.ends_with("Кручения"));
        if !kind.ends_with("Кручения") {
            assert_eq!((bone.inherit_parent, bone.inherit_ratio), (parent, ratio), "{kind}");
        }
        assert_eq!(bone.fixed_axis, [1.0, 0.0, 0.0], "{kind}");
    }
}

#[test]
fn a_new_material_of_the_building_window_multiplies_its_sphere() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("расширенное-материал");
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    let h = &mut harness;
    run(h, "Построение щелчками…");
    press(h, Role::Button, "Создать");
    let p = pmx(h);
    assert_eq!((p.materials.len(), p.materials[2].sphere_mode), (3, mmd_format::pmx::SphereMode::Multiply));
}

/// Распыление слабеет от середины к краю, а не по списку: вершины на одном месте получают поровну.
#[test]
fn a_fading_spray_weakens_towards_the_edge() {
    use eframe::egui::{Event, vec2};
    use pmx_doc::weights::weight_of;
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("распыление-затухание", |p| {
        let place = p.vertices[0].position;
        for _ in 0..2 {
            let twin = p.vertices[0].clone();
            p.vertices.push(mmd_format::pmx::Vertex { position: place, ..twin });
        }
        let last = p.vertices.len() as u32;
        p.faces.extend([last - 2, 1, 2, last - 1, 1, 2]);
        p.materials[1].index_count += 6;
    });
    let mut harness = open(&fixture.path, "info");
    legacy(&mut harness);
    let h = &mut harness;
    h.state_mut().pick_vertices([]);
    run(h, "Кисть весов");
    press(h, Role::Button, "Пуск");
    let head = at(h, pmx(h).bones[1].position);
    clicks(h, head, 1, Modifiers::SHIFT, LEFT);
    press(h, Role::Button, "Кисть, слабеющая к краю");
    press(h, Role::Button, "25");
    press(h, Role::Button, "Вкл");
    let spot = at(h, pmx(h).vertices[0].position) + vec2(8.0, 0.0);
    h.hover_at(spot);
    h.run();
    let button = |pressed| Event::PointerButton { pos: spot, button: LEFT, pressed, modifiers: Modifiers::NONE };
    h.event(button(true));
    for _ in 0..3 {
        h.step();
    }
    h.event(button(false));
    h.run();
    let [a, b, c] = [0, 4, 5].map(|v| weight_of(&pmx(h).vertices[v].skinning, 1));
    assert!(a < 1.0 && a > 0.0 && a == b && b == c, "{a} {b} {c}");
}

/// Фиксы забывают вместе с убранным движением, а не при загрузке другого и не с новой моделью.
#[test]
fn the_list_of_fixes_outlives_another_motion_and_another_model() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = transform::movable("проигрыватель-история");
    let mut harness = open_with_settings(&fixture.path, &fixture.dir.join("settings.json"));
    legacy(&mut harness);
    let h = &mut harness;
    let player = "Проигрыватель движений: подчинённый";
    run(h, player);
    let (one, two) = (transform::motion(&fixture, "one.vmd", 3.0), transform::motion(&fixture, "two.vmd", 9.0));
    let load = |h: &mut Harness<'_, App>, path: &PathBuf| {
        let ctx = h.ctx.clone();
        h.state_mut().player_mut().unwrap().player_drop(path.clone(), &ctx);
        h.run();
    };
    let fix = |h: &mut Harness<'_, App>| {
        press(h, Role::Button, "Проигрыватель: Правка");
        press(h, Role::Button, "Обновить фикс");
        for _ in 0..200 {
            h.step();
        }
        h.run();
    };
    let rows = |h: &Harness<'_, App>| {
        let all: Vec<_> = h.query_all_by_role(Role::ListBoxOption).filter_map(|n| n.accesskit_node().label()).collect();
        all.iter().filter_map(|l| Some(l.split_once(" | ")?.0.to_owned())).filter(|l| l.starts_with("Fix")).collect::<Vec<_>>()
    };
    press(h, Role::Button, "Проигрыватель: Правка");
    press(h, Role::Button, "История фиксов...");
    load(h, &one);
    fix(h);
    assert_eq!(rows(h), ["Fix1"]);
    load(h, &two);
    assert_eq!(rows(h), ["Fix1"]);
    fix(h);
    assert_eq!(rows(h), ["Fix2", "Fix1"]);
    run(h, player);
    assert_eq!(rows(h), ["Fix2", "Fix1"], "модель взята заново");
    // Файла движения сейчас нет, но оно не убрано.
    fs::remove_file(&two).unwrap();
    run(h, player);
    assert_eq!(rows(h), ["Fix2", "Fix1"]);
    press(h, Role::Button, "Проигрыватель: Файл");
    press(h, Role::Button, "Выгрузить движения VMD");
    press(h, Role::Button, "Да");
    assert_eq!(rows(h), Vec::<String>::new());
}

/// Новый поворот идёт после прежнего: вокруг осей, неподвижных относительно родителя.
#[test]
fn typed_turns_go_around_the_axes_of_the_parent() {
    use pmx_render::glam::Quat;
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = transform::movable("правка-поворот-по-осям");
    let mut harness = transform::transforming(&fixture);
    let h = &mut harness;
    press(h, Role::ListBoxOption, "0 : центр");
    press(h, Role::Tab, "Значения");
    for (axis, angle) in [("X", "40"), ("Y", "70"), ("Z", "20")] {
        fill(h, &format!("Вращ {axis}"), angle);
    }
    press(h, Role::Button, "Вращ");
    let [x, y, z] = [40.0f32, 70.0, 20.0].map(f32::to_radians);
    let wanted = Quat::from_rotation_y(y) * Quat::from_rotation_x(x) * Quat::from_rotation_z(z);
    let turned = h.state().transform().unwrap().shift_of(0).rotation;
    assert!(turned.angle_between(wanted) < 1e-3, "{turned} вместо {wanted}");
}

/// Движение для первой кости и морфа «по ключу»; два других морфа и вторая кость ключей не имеют.
fn led_model(name: &str) -> (Fixture, Harness<'static, App>) {
    let fixture = Fixture::with(name, |p| {
        p.bones.iter_mut().for_each(|b| b.flags |= mmd_format::pmx::BoneFlags::MOVABLE | mmd_format::pmx::BoneFlags::ROTATABLE);
        for (name, z) in [("по ключу", 3.0), ("без ключа", 5.0)] {
            let row = mmd_format::pmx::BoneOffset { bone: 1, translation: [0.0, 0.0, z], rotation: [0.0, 0.0, 0.0, 1.0] };
            p.morphs.push(Morph { name: name.into(), offsets: MorphOffsets::Bone(vec![row]), ..p.morphs[0].clone() });
        }
    });
    let path = long_motion(&fixture, |vmd| {
        vmd.morphs.push(mmd_format::vmd::MorphKey { name: "по ключу".into(), frame: 0, weight: 1.0 });
    });
    transform::standard_list(&fixture, &[&path]);
    let harness = transform::transforming(&fixture);
    (fixture, harness)
}

#[test]
fn a_motion_takes_over_bones_and_morphs_without_keys() {
    let Some(_gpu) = gpu_slot() else { return };
    let (_fixture, mut harness) = led_model("правка-движение-без-ключей");
    let h = &mut harness;
    let still = [0.0, 0.0, 0.0, 1.0];
    let depth = |h: &Harness<'_, App>| h.state().transform().unwrap().posed_bone(1).unwrap()[2];
    let child = h.state_mut().transform_mut().unwrap();
    child.set_pose(0, [7.0, 0.0, 0.0], still);
    child.set_pose(1, [2.0, 0.0, 0.0], still);
    child.set_morph_weight(2, 1.0);
    h.run();
    assert_eq!(depth(h), 5.0);

    // Исключённое стоит, как его поставили, а остальное берётся из движения.
    switch(h, "Движения");
    transform::next_frame(h, 11);
    assert_eq!((stands(h, 0).0, stands(h, 1).0, depth(h)), (7.0, 2.0, 8.0));

    // Без исключения кость без ключей встаёт на место, а ползунок морфа без ключей не действует.
    transform::choose(h, transform::MODE, "Отключить расчёт деформации");
    transform::next_frame(h, 1);
    let x = stands(h, 0).0;
    assert!((x - 1.1).abs() < 1e-3, "{x}");
    assert_eq!((stands(h, 1).0, depth(h)), (0.0, 3.0));

    // Движение выключили: картинка ждёт правки, кости остались в последней позе, а морфы снова слушаются ползунков.
    switch(h, "Движения");
    h.run();
    assert!((stands(h, 0).0 - x).abs() < 1e-3, "{}", stands(h, 0).0);
    assert_eq!((stands(h, 1).0, depth(h)), (0.0, 3.0));
    h.state_mut().transform_mut().unwrap().set_morph_weight(2, 0.5);
    h.run();
    assert_eq!((stands(h, 1).0, depth(h)), (0.0, 2.5));
    h.state_mut().transform_mut().unwrap().set_morph_weight(2, 0.0);
    h.run();
    assert_eq!(depth(h), 0.0, "морф из движения не застревает");
}

#[test]
fn editing_the_pose_steps_a_paused_motion() {
    let Some(_gpu) = gpu_slot() else { return };
    let (_fixture, mut harness) = led_model("правка-шаг-движения");
    let h = &mut harness;
    switch(h, "Движения");
    transform::next_frame(h, 1);
    assert_eq!(stands(h, 0).0, 0.0);
    // Правка показывает следующий кадр, а простое ожидание ничего не двигает.
    h.state_mut().transform_mut().unwrap().set_morph_weight(2, 0.5);
    h.run();
    h.run();
    assert!((stands(h, 0).0 - 0.1).abs() < 1e-3, "{}", stands(h, 0).0);
    // И тогда, когда рука каждый раз ставит кость в одно и то же место.
    for shown in [0.2, 0.3] {
        h.state_mut().transform_mut().unwrap().set_pose(1, [2.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0]);
        h.run();
        assert!((stands(h, 0).0 - shown).abs() < 1e-3, "{} вместо {shown}", stands(h, 0).0);
    }
    // Сами переключатели движение не двигают.
    transform::choose(h, transform::MODE, "Отключить расчёт деформации");
    transform::next_frame(h, 1);
    assert!((stands(h, 0).0 - 0.4).abs() < 1e-3, "{}", stands(h, 0).0);
}

/// Имена файлов сравниваются с именами модели целиком, а из одноимённых двигается только первый.
#[test]
fn motions_and_poses_find_bones_by_their_whole_names() {
    let Some(_gpu) = gpu_slot() else { return };
    let (long, short) = ("とても長い名前のボーン", "とても長い名前");
    let fixture = Fixture::with("правка-целые-имена", |p| {
        for name in [long, "центр"] {
            p.bones.push(Bone { name: name.into(), ..Bone::default() });
        }
        for name in [long, "улыбка"] {
            p.morphs.push(Morph { name: name.into(), ..p.morphs[0].clone() });
        }
    });
    let path = long_motion(&fixture, |vmd| {
        vmd.bones.push(mmd_format::vmd::BoneKey { name: short.into(), position: [5.0, 0.0, 0.0], ..vmd.bones[0] });
        vmd.morphs = [short, "улыбка"].map(|name| mmd_format::vmd::MorphKey { name: name.into(), frame: 0, weight: 1.0 }).to_vec();
    });
    transform::standard_list(&fixture, &[&path]);
    let mut harness = transform::transforming(&fixture);
    let h = &mut harness;
    switch(h, "Движения");
    transform::next_frame(h, 31);
    assert_eq!([0, 2, 3].map(|b| stands(h, b).0), [3.0, 0.0, 0.0]);
    press(h, Role::Button, "Трансформации: Движения");
    h.run();

    let shift = [7.0, 0.0, 0.0];
    let vpd = pose_file(&fixture, "короткие.vpd", &[(short, shift)]);
    h.state_mut().transform_mut().unwrap().load_pose(vpd);
    h.run();
    assert_eq!(stands(h, 2).0, 0.0);
    let vpd = pose_file(&fixture, "целые.vpd", &[(long, shift), ("центр", shift)]);
    h.state_mut().transform_mut().unwrap().load_pose(vpd);
    h.run();
    assert_eq!([0, 2, 3].map(|b| stands(h, b).0), [7.0, 7.0, 0.0]);

    // Обычный вид узнаёт длинное имя и целым, и обрезанным по целым знакам: половину знака в текст позы не записать.
    harness.state_mut().set_physics(false);
    harness.state_mut().enter_pose();
    for name in [short, long] {
        let vpd = pose_file(&fixture, "обрезок.vpd", &[(name, shift)]);
        harness.state_mut().load_pose(vpd);
        harness.run();
        assert_eq!(harness.state().pose_of(2).unwrap().0, shift, "{name}");
    }
}

/// Короткий путь из любого списка движений считается от папки обычного списка.
#[test]
fn short_paths_of_a_motion_list_start_at_the_standard_one() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = transform::movable("правка-короткие-пути");
    let own = transform::motion(&fixture, "one.vmd", 3.0);
    let folder = fixture.dir.join("чужие");
    fs::create_dir(&folder).unwrap();
    fs::copy(&own, folder.join("one.vmd")).unwrap();
    fs::copy(&own, folder.join("two.vmd")).unwrap();
    let list = folder.join("список.txt");
    fs::write(&list, format!("one.vmd\r\ntwo.vmd\r\n{}\r\n", folder.join("two.vmd").display())).unwrap();
    let mut harness = transform::transforming(&fixture);
    let child = harness.state_mut().transform_mut().unwrap();
    child.load_clips(list);
    let saved = fixture.dir.join("записан.txt");
    child.save_clips(saved.clone(), "не вышло");
    let text = mmd_format::text::decode_any(&fs::read(saved).unwrap());
    assert_eq!(text.lines().collect::<Vec<_>>(), [own.display().to_string(), folder.join("two.vmd").display().to_string()]);
}

/// «Морф кости к нормали» не меняет показанную позу: поворот морфа идёт после поворота кости.
#[test]
fn a_bone_morph_written_into_the_pose_leaves_the_bone_in_place() {
    use pmx_render::glam::Quat;
    let Some(_gpu) = gpu_slot() else { return };
    let (own, first, second) = (Quat::from_rotation_x(0.9), Quat::from_rotation_y(0.7), Quat::from_rotation_z(0.5));
    let fixture = Fixture::with("правка-морф-в-позу", |p| {
        for (name, turn) in [("первый", first), ("второй", second)] {
            let row = mmd_format::pmx::BoneOffset { bone: 0, translation: [1.0, 0.0, 0.0], rotation: turn.to_array() };
            p.morphs.push(Morph { name: name.into(), offsets: MorphOffsets::Bone(vec![row]), ..p.morphs[0].clone() });
        }
    });
    let mut harness = transform::transforming(&fixture);
    let h = &mut harness;
    let child = h.state_mut().transform_mut().unwrap();
    child.set_pose(0, [0.0; 3], own.to_array());
    child.set_morph_weight(1, 1.0);
    child.set_morph_weight(2, 1.0);
    h.run();
    let head = |h: &Harness<'_, App>| h.state().transform().unwrap().posed_bone(1).unwrap();
    let before = head(h);
    press(h, Role::Button, "Трансформации: Правка");
    press(h, Role::Button, "Морф кости к нормали");
    press(h, Role::Button, "Да");
    h.run();
    let child = h.state().transform().unwrap();
    assert_eq!((child.morph_weight(1), child.morph_weight(2)), (0.0, 0.0));
    let shift = child.shift_of(0);
    assert!(shift.rotation.angle_between(second * first * own) < 1e-3 && (shift.translation.x - 2.0).abs() < 1e-5, "{shift:?}");
    let after = head(h);
    assert!((0..3).all(|a| (after[a] - before[a]).abs() < 1e-3), "{before:?} → {after:?}");
}

/// Тела стоят сами по себе: привязок нет, а последнее тело свободно падает и стоит без кости.
fn falling(name: &str, change: impl FnOnce(&mut Pmx)) -> Fixture {
    Fixture::with(name, |p| {
        p.bones[0].flags |= mmd_format::pmx::BoneFlags::MOVABLE | mmd_format::pmx::BoneFlags::ROTATABLE;
        p.joints.clear();
        p.rigid_bodies.push(RigidBody { bone: -1, position: [20.0, 60.0, 0.0], collision_mask: 0, ..p.rigid_bodies[1].clone() });
        change(p);
    })
}

/// Где в «Трансформациях» показано свободное тело.
fn faller(h: &Harness<'_, App>) -> [f32; 3] {
    h.state().transform().unwrap().shown_body(2).unwrap()
}

/// Кость 1 стоит на месте кости 2 и перенимает её поворот.
fn influenced(name: &str) -> Fixture {
    use mmd_format::pmx::BoneFlags as F;
    Fixture::with(name, |p| {
        p.bones[1].flags |= F::ROTATABLE | F::MOVABLE | F::INHERIT_ROTATION;
        (p.bones[1].inherit_parent, p.bones[1].inherit_ratio, p.bones[1].layer) = (2, 1.0, 1);
        p.bones.push(Bone { name: "источник".into(), parent: 0, position: p.bones[1].position, ..Bone::default() });
        p.bones[2].flags |= F::ROTATABLE;
    })
}

/// Кольцо крутит кость вокруг себя самого: в ось входит и то, что дало влияние.
#[test]
fn a_ring_turns_an_influenced_bone_around_itself() {
    use pmx_render::glam::{Quat, Vec3};
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = influenced("правка-кольцо");
    let mut harness = transform::transforming(&fixture);
    let h = &mut harness;
    let quarter = Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
    h.state_mut().transform_mut().unwrap().set_pose(2, [0.0; 3], quarter.to_array());
    press(h, Role::ListBoxOption, "1 : голова");
    shot(h, "трансформации-кольцо");
    let middle = h.state().transform().unwrap().screen_point([0.0, 8.0, 0.0]).unwrap();
    let ring = middle + eframe::egui::vec2(1.0, -1.0) * 60.5 * std::f32::consts::FRAC_1_SQRT_2;
    drag(h, ring, ring + eframe::egui::vec2(8.0, 0.0));
    let (axis, angle) = h.state().transform().unwrap().shift_of(1).rotation.to_axis_angle();
    assert!(angle > 0.1 && axis.dot(Vec3::Z).abs() > 0.999, "{axis} {angle}");
}

/// Кость идёт за серединой ручки: сдвигом, который не трогает её поворота, или поворотом предка вокруг него самого.
#[test]
fn a_bone_follows_the_middle_of_the_handle() {
    use pmx_render::glam::{Quat, Vec3};
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = influenced("правка-середина-влияние");
    let mut harness = transform::transforming(&fixture);
    let h = &mut harness;
    h.state_mut().transform_mut().unwrap().set_pose(2, [0.0; 3], Quat::from_rotation_z(0.1).to_array());
    press(h, Role::ListBoxOption, "1 : голова");
    let from = h.state().transform().unwrap().screen_point([0.0, 8.0, 0.0]).unwrap();
    drag(h, from, from + eframe::egui::vec2(40.0, 0.0));
    let (shift, place) = (h.state().transform().unwrap().shift_of(1), h.state().transform().unwrap().posed_bone(1).unwrap());
    assert!(shift.rotation.angle_between(Quat::IDENTITY) < 1e-3, "унаследованный поворот не копится: {shift:?}");
    assert!(place[0] > 0.5 && (place[0] - shift.translation.x).abs() < 1e-3, "сама кость идёт за мышью: {place:?}");

    let fixture = transform::movable("правка-середина-предок");
    let mut harness = transform::transforming(&fixture);
    let h = &mut harness;
    let own = Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
    h.state_mut().transform_mut().unwrap().set_pose(0, [0.0; 3], own.to_array());
    press(h, Role::ListBoxOption, "1 : голова");
    let from = h.state().transform().unwrap().screen_point([0.0, 8.0, 0.0]).unwrap();
    h.hover_at(from);
    h.run();
    h.drag_at(from);
    h.run();
    h.hover_at(from + eframe::egui::vec2(40.0, 0.0));
    h.run();
    let (axis, angle) = (h.state().transform().unwrap().shift_of(0).rotation * own.inverse()).to_axis_angle();
    assert!(angle > 0.05 && axis.dot(Vec3::Z).abs() > 0.99, "{axis} {angle}");
    let place = h.state().transform().unwrap().posed_bone(1).unwrap();
    assert!(place[0] > 0.3 && place[2].abs() < 0.05, "кость идёт за мышью: {place:?}");

    // С Shift сама кость смотрит туда же, куда смотрела, хотя предок под ней поворачивается.
    h.state_mut().transform_mut().unwrap().set_pose(1, [0.0; 3], Quat::from_rotation_x(0.5).to_array());
    h.run();
    let turns = |h: &Harness<'_, App>| [0, 1].map(|bone| h.state().transform().unwrap().shift_of(bone).rotation);
    let before = turns(h);
    h.event(eframe::egui::Event::ModifiersChanged(Modifiers::SHIFT));
    h.hover_at(from + eframe::egui::vec2(80.0, 0.0));
    h.run();
    let after = turns(h);
    assert!(before[0].angle_between(after[0]) > 0.05, "{before:?} → {after:?}");
    assert!((before[0] * before[1]).angle_between(after[0] * after[1]) < 1e-3, "{before:?} → {after:?}");
    h.event(eframe::egui::Event::ModifiersChanged(Modifiers::NONE));
    h.drop_at(from);
}

/// Отражение, файл позы, сброс и отмена меняют только кости: тела догоняют их сами.
#[test]
fn changing_the_pose_leaves_the_bodies_where_they_are() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = falling("правка-тела-на-лету", |p| {
        for name in ["左腕", "右腕"] {
            p.bones.push(Bone { name: name.into(), parent: 0, ..Bone::default() });
        }
    });
    let pose = pose_file(&fixture, "поза.vpd", &[("центр", [3.0, 0.0, 0.0])]);
    let mut harness = transform::transforming(&fixture);
    let h = &mut harness;
    press(h, Role::ListBoxOption, "2 : 左腕");
    switch(h, "Физика");
    transform::next_frame(h, 10);
    let mut low = faller(h)[1];
    assert!(low < 59.0, "{low}");
    let mut check = |h: &Harness<'_, App>, what: &str| {
        let now = faller(h)[1];
        assert!(now < low, "{what}: {low} → {now}");
        low = now;
    };
    h.state_mut().transform_mut().unwrap().load_pose(pose);
    h.run();
    check(h, "файл позы");
    switch(h, "Отразить позу на парную кость");
    check(h, "отражение");
    switch(h, "Сбросить всё");
    check(h, "сброс");
    switch(h, "Отменить");
    check(h, "отмена");
}

/// Включённая физика начинается с исходных мест модели, а показанное до следующей правки стоит.
#[test]
fn physics_starts_from_the_rest_of_the_model() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = falling("правка-пуск-физики", |_| {});
    let mut harness = transform::transforming(&fixture);
    let h = &mut harness;
    h.state_mut().transform_mut().unwrap().set_pose(0, [5.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0]);
    h.run();
    assert!((faller(h)[0] - 25.0).abs() < 1e-3);
    switch(h, "Физика");
    h.run();
    assert_eq!(faller(h), [25.0, 60.0, 0.0], "картинка ждёт следующей правки");
    transform::next_frame(h, 1);
    let at = faller(h);
    assert!((at[0] - 20.0).abs() < 1e-3 && at[1] < 60.0 && at[1] > 59.0, "{at:?}");

    // Запуск воспроизведения ставит тела по позе, хотя физика уже включена.
    transform::next_frame(h, 20);
    assert!(faller(h)[1] < 45.0, "{:?}", faller(h));
    h.key_press(Key::P);
    h.step();
    h.step();
    let at = faller(h);
    assert!((at[0] - 25.0).abs() < 1e-3 && at[1] > 50.0, "{at:?}");
}

/// Правка между кадрами воспроизведения ждёт следующего кадра и физику не ускоряет.
#[test]
fn an_edit_during_playback_waits_for_the_next_frame() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = falling("правка-во-время-игры", |_| {});
    let mut harness = transform::transforming(&fixture);
    let h = &mut harness;
    press(h, Role::ListBoxOption, "0 : центр");
    h.key_press(Key::P);
    for _ in 0..3 {
        h.step();
    }
    let soon = |h: &mut Harness<'_, App>| {
        let now = h.ctx.input(|i| i.time);
        h.input_mut().time = Some(now + 1e-4);
        h.step();
    };
    soon(h);
    let (before, bone) = (faller(h), h.state().transform().unwrap().posed_bone(0).unwrap());
    for x in [1.0, 2.0, 3.0] {
        h.state_mut().transform_mut().unwrap().set_pose(0, [x, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0]);
        soon(h);
        assert_eq!((faller(h), h.state().transform().unwrap().posed_bone(0).unwrap()), (before, bone), "{x}");
    }
    h.input_mut().time = None;
    h.step();
    assert_eq!(h.state().transform().unwrap().posed_bone(0).unwrap()[0], 3.0);
    assert!(faller(h)[1] < before[1]);
    h.key_press(Key::P);
    h.step();
}

/// Проигрыватель с движением, в котором первая кость сразу стоит на `start`, и более длинной камерой.
fn playing(fixture: &Fixture, start: f32) -> Harness<'static, App> {
    playing_as("подчинённый", fixture, start)
}

fn playing_as(mode: &str, fixture: &Fixture, start: f32) -> Harness<'static, App> {
    use mmd_format::vmd::{CameraKey, LightKey, Vmd};
    let motion = long_motion(fixture, |vmd| vmd.bones[0].position = [start, 0.0, 0.0]);
    let camera = CameraKey {
        frame: 90,
        distance: -45.0,
        position: [0.0, 10.0, 0.0],
        rotation: [0.0; 3],
        interpolation: [20; 24],
        fov: 40,
        orthographic: 0,
    };
    let light = LightKey { frame: 0, color: [0.9, 0.1, 0.2], direction: [0.0, -1.0, 0.0] };
    let (filming, lit) = (fixture.dir.join("камера.vmd"), fixture.dir.join("свет.vmd"));
    fs::write(&filming, Vmd { cameras: Some(vec![camera]), ..Vmd::default() }.to_bytes()).unwrap();
    fs::write(&lit, Vmd { lights: Some(vec![light]), ..Vmd::default() }.to_bytes()).unwrap();
    let mut harness = open_with_settings(&fixture.path, &fixture.dir.join("settings.json"));
    legacy(&mut harness);
    run(&mut harness, &format!("Проигрыватель движений: {mode}"));
    let ctx = harness.ctx.clone();
    for path in [motion, filming, lit] {
        harness.state_mut().player_mut().unwrap().player_drop(path, &ctx);
        harness.run();
    }
    harness
}

fn make_fix(h: &mut Harness<'_, App>) {
    press(h, Role::Button, "Проигрыватель: Правка");
    press(h, Role::Button, "Обновить фикс");
    for _ in 0..200 {
        h.step();
    }
    h.run();
}

#[test]
fn a_fix_starts_from_the_rest_of_the_model_and_leaves_the_limits() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = falling("проигрыватель-начало-фикса", |_| {});
    let mut harness = playing(&fixture, 50.0);
    let h = &mut harness;
    let ends = ["Начало воспроизведения", "Конец воспроизведения"];
    assert_eq!(ends.map(|name| value(h, name)), ["0", "90"]);
    make_fix(h);
    assert_eq!(ends.map(|name| value(h, name)), ["0", "90"], "показ создания границ не меняет");
    let fixed = fixture.dir.join("фикс.vmd");
    assert!(h.state().player().unwrap().write_fix(&fixed));
    let keys = mmd_format::vmd::Vmd::from_bytes(&fs::read(&fixed).unwrap()).unwrap().bones;
    let first = keys.iter().find(|k| k.name.text() == "голова" && k.frame == 0).unwrap();
    assert!((first.position[0] + 50.0).abs() < 0.1, "тело осталось на исходном месте: {:?}", first.position);

    // Камера границ не продлевает: правый двойной щелчок меряет только движение костей и морфов.
    let wave = h.get_by_role_and_label(Role::Button, "Вернуть границы").rect().center();
    clicks(h, wave, 2, Modifiers::NONE, RIGHT);
    assert_eq!(ends.map(|name| value(h, name)), ["0", "30"]);
}

#[test]
fn light_stays_when_its_motion_is_unloaded() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = transform::movable("проигрыватель-свет");
    let mut harness = playing(&fixture, 0.0);
    let h = &mut harness;
    let light = |h: &Harness<'_, App>| {
        let text = h.state().player().unwrap().view_text();
        text.lines().filter(|l| l.contains("<Light")).map(str::to_owned).collect::<Vec<_>>()
    };
    if !is_on(h, "Режиссёр") {
        press(h, Role::CheckBox, "Режиссёр");
    }
    fill(h, "Показанный кадр", "1");
    h.key_press(Key::Enter);
    h.run();
    let led = light(h);
    assert!(led.iter().any(|l| l.contains("<LightDirY>-1<")), "{led:?}");
    press(h, Role::Button, "Проигрыватель: Файл");
    press(h, Role::Button, "Выгрузить движения VMD");
    press(h, Role::Button, "Да");
    assert_eq!(light(h), led);
}

/// Пока показан фикс, галочка «Каркасы и Привязки» ничего не рисует.
#[test]
fn bodies_are_hidden_while_a_fix_is_shown() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = falling("проигрыватель-каркасы", |_| {});
    let mut harness = playing(&fixture, 0.0);
    let h = &mut harness;
    let pictures = |h: &mut Harness<'_, App>, name: &str| {
        [(); 2].map(|()| {
            press(h, Role::Button, "Проигрыватель: Вид");
            press(h, Role::CheckBox, "Каркасы и Привязки");
            let on = h.state().player().unwrap().view_text().contains("<ShowPhysicsObject>true");
            shot(h, &format!("{name}-{on}"));
            h.render().unwrap().into_raw()
        })
    };
    let [on, off] = pictures(h, "каркасы");
    assert!(on != off, "без фикса тела видны");
    make_fix(h);
    let [on, off] = pictures(h, "каркасы-фикс");
    assert!(on == off, "с фиксом их нет");
}

fn hidden(h: &Harness<'_, App>) -> Vec<bool> {
    h.state().hidden().0.to_vec()
}

/// Три материала по одной грани, у среднего есть английское имя.
fn three_materials(name: &str) -> Fixture {
    Fixture::with(name, |p| {
        p.materials.push(Material { name: "волосы".into(), name_en: "hair".into(), ..p.materials[1].clone() });
        p.faces.extend([0, 1, 3]);
    })
}

#[test]
fn hidden_materials_stay_hidden_when_faces_get_a_new_one() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = three_materials("усечение-скрытые");
    let mut harness = open(&fixture.path, "info");
    legacy(&mut harness);
    let h = &mut harness;
    view::only_kinds(h, [true, true, false, false, false]);
    run(h, "Маскировка…");
    press(h, Role::CheckBox, "0: ткань");
    assert_eq!(hidden(h), [true, false, false]);
    h.state_mut().pick_vertices([0, 1, 3]);
    h.run();
    run(h, "Усечь в новый материал");
    answer(h, "Удаление выбранных граней на новый материал?", "Да");
    assert_eq!(pmx(h).materials.len(), 4);
    assert_eq!(pmx(h).materials[3].name_en, "hair", "английское имя — от исходного материала");
    assert_eq!(hidden(h), [true, false, false, false]);
    assert!(!is_on(h, "0: ткань") && is_on(h, &format!("3: {}", pmx(h).materials[3].name)));
    undo(h);
    assert_eq!(hidden(h), [true, false, false]);
    h.key_press_modifiers(Modifiers::COMMAND, Key::Y);
    h.run();
    assert_eq!(hidden(h), [true, false, false, false]);
}

#[test]
fn a_returned_material_does_not_shift_the_hidden_ones() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = three_materials("отмена-удаления-скрытые");
    let mut harness = open(&fixture.path, "materials");
    legacy(&mut harness);
    let h = &mut harness;
    run(h, "Маскировка…");
    press(h, Role::CheckBox, "2: волосы");
    h.get_by_role_and_label(Role::ListBoxOption, "0 : ткань").click_secondary();
    h.run();
    press(h, Role::Button, "Удалить");
    press(h, Role::Button, "Да");
    assert_eq!(hidden(h), [false, true]);
    undo(h);
    assert_eq!(hidden(h), [false, false, true]);
}

/// Отделяют первый материал целиком, а последний скрыт: новый виден, последний — по-прежнему нет.
#[test]
fn a_whole_material_is_split_off_and_stays_in_sight() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = three_materials("отделить-целиком");
    let mut harness = open(&fixture.path, "info");
    legacy(&mut harness);
    let h = &mut harness;
    run(h, "Маскировка…");
    press(h, Role::CheckBox, "1: кожа");
    press(h, Role::CheckBox, "2: волосы");
    h.state_mut().pick_vertices([0, 1, 2]);
    h.run();
    h.get_by_role_and_label(Role::CheckBox, "0: ткань").click_secondary();
    h.run();
    press(h, Role::Button, "Разделить на новый материал");
    answer(h, "Разбивка выделения в новый материал. Продолжить?", "Да");
    let found: Vec<_> = pmx(h).materials.iter().map(|m| (m.name.as_str(), m.name_en.as_str(), m.index_count)).collect();
    assert_eq!(found, [("ткань", "cloth", 0), ("Новый", "cloth", 3), ("кожа", "skin", 3), ("волосы", "hair", 3)]);
    assert_eq!(hidden(h), [false, false, true, true]);
    assert!(is_on(h, "1: Новый") && !is_on(h, "3: волосы"));
}

/// После паузы и перемотки тела продолжают оттуда, где их видно, а не с исходных мест.
#[test]
fn resumed_playback_keeps_the_bodies_where_they_are_shown() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = falling("проигрыватель-пауза", |p| p.rigid_bodies[1].collision_mask = 0);
    let mut harness = playing(&fixture, 0.0);
    let h = &mut harness;
    fn player(h: &mut Harness<'_, App>, act: fn(&mut App)) {
        act(h.state_mut().player_mut().unwrap());
    }
    let head = |h: &Harness<'_, App>| h.state().player().unwrap().posed_bone(1).unwrap()[1];
    player(h, App::player_start);
    (0..40).for_each(|_| h.step());
    let fallen = head(h);
    assert!(fallen < 4.0, "{fallen}");
    player(h, App::player_stop);
    h.run();
    let paused = head(h);
    player(h, App::player_start);
    (0..3).for_each(|_| h.step());
    let resumed = head(h);
    assert!(resumed <= paused && resumed > paused - 12.0, "{paused} → {resumed}");

    // Время почти стоит, чтобы движение не кончилось, пока набирают номер кадра.
    let soon = |h: &mut Harness<'_, App>| {
        let now = h.ctx.input(|i| i.time);
        h.input_mut().time = Some(now + 0.02);
        h.step();
    };
    h.get_by_role_and_label(Role::TextInput, "Показанный кадр").focus();
    soon(h);
    h.get_by_role_and_label(Role::TextInput, "Показанный кадр").type_text("1");
    soon(h);
    h.key_press(Key::Enter);
    (0..3).for_each(|_| soon(h));
    assert!(value(h, "Показанный кадр").parse::<u32>().unwrap() < 10, "перемотано");
    let sought = head(h);
    assert!(sought <= resumed, "{resumed} → {sought}");
    h.input_mut().time = None;
    player(h, App::player_stop);
}

#[test]
fn the_physics_window_puts_the_bodies_home_without_touching_the_picture() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = falling("физика-обновить", |_| {});
    let mut harness = transform::transforming(&fixture);
    let h = &mut harness;
    h.state_mut().transform_mut().unwrap().set_pose(0, [5.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0]);
    h.run();
    switch(h, "Физика");
    transform::choose(h, transform::MODE, "Параметры физики...");
    for reset in [false, true] {
        transform::next_frame(h, 20);
        let shown = faller(h);
        assert!(shown[1] < 50.0, "{shown:?}");
        if reset {
            press(h, Role::Button, "Правка");
            h.key_press(Key::I);
            h.run();
            assert_eq!(h.state().transform().unwrap().asked(), Some("Это вызовет сброс физики. Продолжить?"));
            press(h, Role::Button, "Да");
        } else {
            press(h, Role::Button, "Обновить");
        }
        h.run();
        assert_eq!(faller(h), shown, "картинка ждёт следующего расчёта");
        transform::next_frame(h, 1);
        let at = faller(h);
        assert!((at[0] - 20.0).abs() < 1e-3 && at[1] > 59.0 && at[1] < 60.0, "сброс {reset}: {at:?}");
    }
}

/// Настройки на паузе только запоминаются: картинка и физика ждут следующего расчёта.
#[test]
fn settings_of_a_paused_transform_window_wait_for_the_next_frame() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = falling("пауза-настройки", |_| {});
    transform::standard_list(&fixture, &[&transform::motion(&fixture, "one.vmd", 3.0)]);
    let mut harness = transform::transforming(&fixture);
    let h = &mut harness;
    switch(h, "Физика");
    switch(h, "Движения");
    transform::next_frame(h, 11);
    let shown = (stands(h, 0), faller(h));
    assert!((shown.0.0 - 1.0).abs() < 1e-3, "{shown:?}");
    transform::choose(h, transform::MODE, "Параметры физики...");
    for way in ["-0.5", "0.5", "1"] {
        fill(h, "Тяжесть Y", way);
        h.key_press(Key::Enter);
        h.run();
        assert_eq!((stands(h, 0), faller(h)), shown, "тяжесть {way}");
    }
    switch(h, "Движения");
    h.run();
    assert_eq!((stands(h, 0), faller(h)), shown, "движение выключено");
    switch(h, "Физика");
    h.run();
    assert_eq!((stands(h, 0), faller(h)), shown, "физика выключена");
}

fn seek(h: &mut Harness<'_, App>, frame: &str) {
    fill(h, "Показанный кадр", frame);
    h.key_press(Key::Enter);
    h.run();
}

/// После загрузки движения тела летят с исходных мест уже на первом кадре, а камера и свет картинку не трогают.
#[test]
fn a_loaded_motion_counts_its_first_frame_with_physics() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = falling("проигрыватель-первый-кадр", |_| {});
    let mut harness = playing(&fixture, 0.0);
    let h = &mut harness;
    let height = |h: &Harness<'_, App>| h.state().player().unwrap().shown_body(2).unwrap()[1];
    let fallen = height(h);
    assert!(fallen < 59.999 && fallen > 59.5, "{fallen}");
    let again = transform::motion(&fixture, "two.vmd", 9.0);
    transform::drop_to_player(h, again.clone());
    assert_eq!(height(h), fallen, "снова с исходных мест");

    press(h, Role::Button, "Проигрыватель: Вид");
    press(h, Role::CheckBox, "Включить физику");
    transform::drop_to_player(h, again);
    assert_eq!(height(h), 60.0, "физика выключена");
}

#[test]
fn a_loaded_camera_or_light_waits_for_the_next_frame() {
    use mmd_format::vmd::{LightKey, Vmd};
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = transform::movable("проигрыватель-ждёт-кадра");
    let mut harness = playing(&fixture, 0.0);
    let h = &mut harness;
    if !is_on(h, "Режиссёр") {
        press(h, Role::CheckBox, "Режиссёр");
    }
    seek(h, "20");
    let seen = |h: &Harness<'_, App>| {
        let player = h.state().player().unwrap();
        (player.posed_bone(0).unwrap(), player.view_text())
    };
    let before = seen(h);
    assert!((before.0[0] - 2.0).abs() < 1e-3, "{:?}", before.0);
    let light = LightKey { frame: 120, color: [0.1, 0.2, 0.9], direction: [1.0, 0.0, 0.0] };
    let path = fixture.dir.join("другой.vmd");
    fs::write(&path, Vmd { lights: Some(vec![light]), ..Vmd::default() }.to_bytes()).unwrap();
    transform::drop_to_player(h, path);
    assert_eq!(seen(h), before, "картинка прежняя");
    assert_eq!((value(h, "Показанный кадр"), value(h, "Конец воспроизведения")), ("0".into(), "120".into()));
    seek(h, "1");
    assert!(seen(h).1.contains("<LightDirX>1<"), "{}", seen(h).1);

    // Движение ставит модель на первый кадр, а свет и тут ждёт.
    seek(h, "20");
    h.state_mut().player_mut().unwrap().put_view(&before.1);
    let motion = fixture.dir.join("one.vmd");
    transform::drop_to_player(h, motion);
    assert_eq!(seen(h).0[0], 0.0);
    assert!(!seen(h).1.contains("<LightDirX>1<"));
}

#[test]
fn switching_a_ready_fix_waits_for_the_next_frame() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = falling("проигрыватель-смена-фикса", |p| p.rigid_bodies[1].collision_mask = 0);
    let mut harness = playing(&fixture, 0.0);
    let h = &mut harness;
    make_fix(h);
    seek(h, "20");
    let head = |h: &Harness<'_, App>| h.state().player().unwrap().posed_bone(1).unwrap()[1];
    let fallen = head(h);
    assert!(fallen < 4.0, "{fallen}");
    let switch = |h: &mut Harness<'_, App>| {
        press(h, Role::Button, "Проигрыватель: Правка");
        press(h, Role::CheckBox, "Фикс движений");
    };
    switch(h);
    assert_eq!(head(h), fallen, "фикс выключен, а картинка прежняя");
    seek(h, "19");
    let still = head(h);
    assert!((still - 8.0).abs() < 1e-3, "{still}");
    switch(h);
    assert_eq!(head(h), still);
    seek(h, "20");
    assert!((head(h) - fallen).abs() < 1e-4);
}

/// Фикс помнит и вершины мягких тел: один и тот же кадр всегда показывает ткань одинаково.
#[test]
fn a_fix_keeps_the_cloth_of_every_frame() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = falling("проигрыватель-фикс-ткани", falling_cloth);
    let mut harness = playing(&fixture, 0.0);
    let h = &mut harness;
    make_fix(h);
    let vertex = cloth_height;
    let rest = pmx(h).vertices[1].position[1];
    seek(h, "20");
    let low = vertex(h);
    seek(h, "10");
    let middle = vertex(h);
    assert!(low < middle - 1.0 && middle < rest - 1.0, "ткань падает: {rest} {middle} {low}");
    seek(h, "20");
    assert_eq!(vertex(h), low);

    // Без физики фикс двигает кости, а ткань идёт за ними.
    let head = |h: &Harness<'_, App>| h.state().player().unwrap().posed_bone(1).unwrap()[1];
    let fallen = head(h);
    let physics = |h: &mut Harness<'_, App>| {
        press(h, Role::Button, "Проигрыватель: Вид");
        press(h, Role::CheckBox, "Включить физику");
    };
    physics(h);
    seek(h, "19");
    seek(h, "20");
    assert!((vertex(h) - rest).abs() < 1e-3, "{rest} {}", vertex(h));
    assert_eq!(head(h), fallen);
    physics(h);
    seek(h, "19");
    seek(h, "20");
    assert_eq!(vertex(h), low);
}

/// Тело, которое ничего не держит, и такая же ткань: обе падают, пока считается физика.
fn falling_cloth(p: &mut Pmx) {
    p.header.version = 2.1;
    p.rigid_bodies[1].collision_mask = 0;
    p.soft_bodies.push(SoftBody { material: 0, collision_mask: 0, ..SoftBody::default() });
}

/// Высота одной из вершин ткани в показанной позе проигрывателя.
fn cloth_height(h: &Harness<'_, App>) -> f32 {
    h.state().player().unwrap().posed_model().unwrap().vertices[1].position[1]
}

/// Фикс, посчитанный для другой модели, не ставит её ткань на вершины новой.
#[test]
fn a_fix_of_another_model_leaves_its_cloth_out() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = falling("проигрыватель-фикс-чужой", falling_cloth);
    let mut harness = playing_as("независимый", &fixture, 0.0);
    let h = &mut harness;
    make_fix(h);
    seek(h, "20");
    let (low, rest) = (cloth_height(h), pmx(h).vertices[1].position[1]);
    assert!(low < rest - 1.0, "{rest} {low}");

    let take = |h: &mut Harness<'_, App>, name: &str, change: fn(&mut Pmx)| {
        let (path, ctx) = (fixture.dir.join(name), h.ctx.clone());
        let mut other = pmx(h).clone();
        change(&mut other);
        other.save(&path).unwrap();
        h.state_mut().player_mut().unwrap().player_drop(path, &ctx);
        for _ in 0..1000 {
            h.step();
            if !h.state().player().unwrap().is_loading() {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        h.run();
        press(h, Role::Button, "Проигрыватель: Правка");
        press(h, Role::CheckBox, "Фикс движений");
    };
    // Без мягкого тела от фикса остаются кости, и считать его заново незачем.
    take(h, "без-ткани.pmx", |p| p.soft_bodies.clear());
    seek(h, "20");
    assert!((cloth_height(h) - rest).abs() < 1e-3, "{}", cloth_height(h));
    assert!(h.state().player().unwrap().posed_bone(1).unwrap()[1] < 4.0);

    // С другой тканью фикс считают заново, уже для неё.
    take(h, "другая-ткань.pmx", |p| p.vertices.iter_mut().for_each(|v| v.position[1] += 50.0));
    (0..200).for_each(|_| h.step());
    h.run();
    seek(h, "20");
    assert!((cloth_height(h) - low - 50.0).abs() < 0.1, "{low} {}", cloth_height(h));
}

/// После паузы ткань продолжает оттуда, где висит, а после перемотки на паузе — с позы, которую видно.
#[test]
fn resumed_playback_keeps_the_cloth_where_it_hangs() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = falling("проигрыватель-пауза-ткани", falling_cloth);
    let mut harness = playing(&fixture, 0.0);
    let h = &mut harness;
    fn player(h: &mut Harness<'_, App>, act: fn(&mut App)) {
        act(h.state_mut().player_mut().unwrap());
    }
    let rest = pmx(h).vertices[1].position[1];
    player(h, App::player_start);
    (0..5).for_each(|_| h.step());
    player(h, App::player_stop);
    h.run();
    let paused = cloth_height(h);
    assert!(paused < rest - 4.0, "{rest} {paused}");
    player(h, App::player_start);
    let started = cloth_height(h);
    (0..3).for_each(|_| h.step());
    let resumed = cloth_height(h);
    assert!(started <= paused && resumed < paused, "{paused} → {started} → {resumed}");

    // Перемотка на ходу ткань тоже не трогает. Время почти стоит, чтобы движение не кончилось.
    let soon = |h: &mut Harness<'_, App>| {
        let now = h.ctx.input(|i| i.time);
        h.input_mut().time = Some(now + 0.02);
        h.step();
    };
    h.get_by_role_and_label(Role::TextInput, "Показанный кадр").focus();
    soon(h);
    h.get_by_role_and_label(Role::TextInput, "Показанный кадр").type_text("1");
    soon(h);
    h.key_press(Key::Enter);
    (0..3).for_each(|_| soon(h));
    assert!(value(h, "Показанный кадр").parse::<u32>().unwrap() < 10, "перемотано");
    assert!(cloth_height(h) < resumed, "{resumed} → {}", cloth_height(h));
    player(h, App::player_stop);
    h.input_mut().time = None;
    h.run();

    // Кадр, поставленный на паузе, считается без физики: ткань на нём в позе и падает уже с неё.
    seek(h, "5");
    assert!((cloth_height(h) - rest).abs() < 1e-3);
    player(h, App::player_start);
    (0..2).for_each(|_| soon(h));
    let again = cloth_height(h);
    assert!(again < rest && again > rest - 4.0, "{rest} {again}");

    // Доигранное движение идёт с начала, и ткань встаёт по первому кадру.
    h.input_mut().time = None;
    (0..40).for_each(|_| h.step());
    assert!(cloth_height(h) < rest - 20.0, "{rest} {}", cloth_height(h));
    player(h, App::player_start);
    (0..2).for_each(|_| soon(h));
    let anew = cloth_height(h);
    assert!(anew < rest && anew > rest - 4.0, "{rest} {anew}");
    h.input_mut().time = None;
    player(h, App::player_stop);
}

#[test]
fn repeat_keeps_a_single_frame_playing() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = transform::movable("проигрыватель-один-кадр");
    let mut harness = playing(&fixture, 0.0);
    let h = &mut harness;
    for name in ["Начало воспроизведения", "Конец воспроизведения"] {
        transform::enter(h, name, "10");
    }
    let plays = |h: &mut Harness<'_, App>| {
        h.state_mut().player_mut().unwrap().player_start();
        h.run_steps(12);
        h.query_by_role_and_label(Role::Button, "⏹").is_some()
    };
    assert!(!plays(h), "без «Повтора» кадр кончился");
    press(h, Role::CheckBox, "Повтор");
    assert!(plays(h));
    assert_eq!(value(h, "Показанный кадр"), "10");
    h.state_mut().player_mut().unwrap().player_stop();
}

/// IK, все звенья которого ведёт физика, проигрыватель не считает и на паузе, когда физика стоит.
#[test]
fn the_player_leaves_ik_of_physics_alone_without_physics_too() {
    use mmd_format::pmx::BoneFlags as F;
    let Some(_gpu) = gpu_slot() else { return };
    for led in [false, true] {
        let fixture = Fixture::with(&format!("проигрыватель-ИК-{led}"), |p| {
            let both = F::MOVABLE | F::ROTATABLE;
            p.bones[0].flags |= both;
            for (name, parent, position) in
                [("бедро", -1, [0.0, 8.0, 0.0]), ("голень", 2, [0.0, 4.0, -0.2]), ("стопа", 3, [0.0; 3]), ("ИК", 0, [0.0; 3])]
            {
                p.bones.push(Bone { name: name.into(), parent, position, ..Bone::default() });
                p.bones.last_mut().unwrap().flags |= both;
            }
            let link = |bone| mmd_format::pmx::IkLink { bone, limit: None };
            p.bones[5].flags |= F::IK;
            p.bones[5].ik = mmd_format::pmx::Ik { target: 4, loop_count: 40, limit_angle: 1.0, links: vec![link(3), link(2)] };
            if led {
                for bone in [2, 3] {
                    p.rigid_bodies.push(RigidBody { bone, collision_mask: 0, ..p.rigid_bodies[1].clone() });
                }
            }
        });
        let mut harness = playing(&fixture, 0.0);
        let h = &mut harness;
        seek(h, "20");
        let foot = h.state().player().unwrap().posed_bone(4).unwrap()[0];
        assert_eq!(foot.abs() < 1e-3, led, "{foot}");
    }
}

#[test]
fn the_frame_counter_comes_with_the_drawing_time() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = transform::movable("трансформации-время-прорисовки");
    let mut harness = transform::transforming(&fixture);
    let h = &mut harness;
    for _ in 0..2 {
        press(h, Role::Button, transform::MODE);
        press(h, Role::Button, "FPS");
        press(h, Role::CheckBox, "Показывать FPS");
    }
    press(h, Role::Button, transform::MODE);
    press(h, Role::Button, "FPS");
    assert!(is_on(h, "Время прорисовки"));
    h.key_press(Key::Escape);
    h.run();
    h.get_by_role_and_label(Role::Button, "Трансформации: Воспроизведение").click();
    h.run_steps(2);
    let text = h.state().transform().unwrap().stage_counter().unwrap();
    assert!(text.contains("(max:"), "{text}");
}

fn sculpted<'a>(h: &'a mut Harness<'_, App>, side: usize) -> &'a mut App {
    h.state_mut().sculpted().expect("редактор открыт")[side]
}

/// Готовый морф открывается с маской по нему; Ctrl+J показывает все вершины, а не только его.
#[test]
fn the_morph_editor_shows_every_vertex() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("морф-все-вершины", |p| {
        p.morphs[0].offsets = MorphOffsets::Vertex(vec![VertexOffset { vertex: 1, offset: [0.0, 1.0, 0.0] }]);
    });
    let mut harness = open(&fixture.path, "morphs");
    legacy(&mut harness);
    let h = &mut harness;
    h.state_mut().select(List::Morphs, Some(0));
    h.run();
    run(h, "Открыть редактор морфа");
    assert_eq!(sculpted(h, 0).hidden().1, [true, false, true, true]);
    h.key_press_modifiers(Modifiers::COMMAND, Key::J);
    h.run();
    assert_eq!(sculpted(h, 0).hidden().1, [false; 4]);
}

/// «Показать только выбранное» показывает и те выбранные вершины, что были скрыты.
#[test]
fn narrowing_shows_chosen_vertices_that_were_hidden() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("сузить-скрытые");
    let mut harness = open(&fixture.path, "vertices");
    legacy(&mut harness);
    let h = &mut harness;
    for chosen in [vec![0], vec![0, 1]] {
        h.state_mut().pick_vertices([1, 2]);
        run_command(h, "Показать только выбранное");
        h.run();
        assert_eq!(h.state().hidden().1, [true, false, false, true]);
        h.state_mut().pick_vertices(chosen.clone());
        run_command(h, "Показать только выбранное");
        h.run();
        let shown: Vec<usize> = (0..4).filter(|v| !h.state().hidden().1[*v]).collect();
        assert_eq!((shown, h.state().selected_vertices()), (chosen.clone(), chosen));
    }
}

/// Строки «Центра вращения камеры» в меню значка камеры последнего из открытых видов.
fn turn_rows(h: &mut Harness<'_, App>, view: usize) -> Vec<String> {
    let sign: Vec<_> = h.get_all_by_role_and_label(Role::Button, "Камера: сдвиг 0").collect();
    sign[view].click_secondary();
    h.run_steps(3);
    assert!(h.query_by_label("Управление камерой").is_some(), "меню открыто");
    if h.query_all_by_label("Центр вращения камеры").next().is_none() {
        shot(h, "меню-камеры-без-центра");
        h.key_press(Key::Escape);
        h.run_steps(3);
        return Vec::new();
    }
    let before: Vec<String> = labels(h);
    h.get_all_by_label("Центр вращения камеры").last().unwrap().click();
    h.run_steps(3);
    shot(h, &format!("меню-камеры-{view}"));
    let mut rows = labels(h);
    for label in before {
        if let Some(at) = rows.iter().position(|r| *r == label) {
            rows.remove(at);
        }
    }
    h.key_press(Key::Escape);
    h.run_steps(3);
    h.key_press(Key::Escape);
    h.run_steps(3);
    rows
}

fn labels(h: &Harness<'_, App>) -> Vec<String> {
    h.get_all_by_role(Role::Button).filter_map(|n| n.accesskit_node().label()).collect()
}

#[test]
fn only_some_windows_have_the_turning_centre_in_the_camera_menu() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = transform::movable("центр-вращения-в-меню");
    let all = ["Сброс", "Вершина", "Кость", "Полигон"];
    let mut harness = open(&fixture.path, "vertices");
    legacy(&mut harness);
    let h = &mut harness;
    assert_eq!(turn_rows(h, 0), all);
    run(h, "Дополнительное окно");
    assert_eq!(turn_rows(h, 1), ["Сброс", "Прикрепить к вершине", "К кости", "К полигону"]);
    run(h, "Дополнительное окно");
    run(h, "Собрать морф правкой…");
    let count = h.get_all_by_role_and_label(Role::Button, "Камера: сдвиг 0").count();
    assert_eq!(turn_rows(h, count - 2), all[..2]);
    assert!(turn_rows(h, count - 1).is_empty());
    drop(harness);

    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    run(&mut harness, "Отложить в архив");
    run(&mut harness, "Архив…");
    harness.run_steps(6);
    for h in [&mut harness, &mut transform::transforming(&fixture)] {
        let count = h.get_all_by_role_and_label(Role::Button, "Камера: сдвиг 0").count();
        assert!(count > 1 && turn_rows(h, count - 1).is_empty());
    }
}

/// Номера вершин из одного морфа вставляются в другой, вершинный или UV, со сдвигом ноль.
#[test]
fn vertex_numbers_are_pasted_into_another_morph() {
    use mmd_format::pmx::{IkLink, MorphPanel, UvOffset};
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("номера-вершин-морфа", |p| {
        let morph = |name: &str, offsets| Morph { name: name.into(), name_en: String::new(), panel: MorphPanel::Other, offsets };
        let row = |vertex| VertexOffset { vertex, offset: [1.0, 0.0, 0.0] };
        p.morphs = vec![
            morph("источник", MorphOffsets::Vertex(vec![row(2), row(3)])),
            morph("приёмник", MorphOffsets::Vertex(vec![row(0)])),
            morph("развёртка", MorphOffsets::Uv { channel: 0, offsets: vec![UvOffset { vertex: 0, offset: [0.0; 4] }] }),
        ];
        p.bones[0].flags |= mmd_format::pmx::BoneFlags::IK;
        p.bones[0].ik.links = vec![IkLink { bone: 1, limit: None }];
    });
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    let h = &mut harness;
    let row = |h: &mut Harness<'_, App>, text: &str| {
        let rows = h.get_all_by_role(Role::ListBoxOption).filter_map(|n| n.accesskit_node().label());
        let rows: Vec<String> = rows.collect();
        let found = rows.iter().find(|l| l.contains(text)).unwrap_or_else(|| panic!("нет строки «{text}»: {rows:?}")).clone();
        h.get_by_label(&found).click();
        h.run();
    };
    // Сначала скопированы кости: номера вершин должны их заменить.
    h.state_mut().select(List::Bones, Some(0));
    h.run();
    command_key(h, Key::X);
    press(h, Role::Tab, "Морф");
    row(h, "источник");
    row(h, "0 : 2");
    command_key(h, Key::A);
    command_key(h, Key::X);
    let before = pmx(h).clone();
    row(h, "приёмник");
    row(h, "0 : 0");
    command_key(h, Key::V);
    h.run();
    let zero = |vertex| VertexOffset { vertex, offset: [0.0; 3] };
    assert_eq!(pmx(h).morphs[1].offsets, MorphOffsets::Vertex(vec![VertexOffset { vertex: 0, offset: [1.0, 0.0, 0.0] }, zero(2), zero(3)]));
    undo(h);
    assert_eq!(*pmx(h), before, "одна отмена убирает обе строки");
    row(h, "развёртка");
    row(h, "0 : 0");
    command_key(h, Key::V);
    h.run();
    let flat = |vertex| UvOffset { vertex, offset: [0.0; 4] };
    assert_eq!(pmx(h).morphs[2].offsets, MorphOffsets::Uv { channel: 0, offsets: vec![flat(0), flat(2), flat(3)] });
    // Звеньям IK вершины не подходят.
    press(h, Role::Tab, "Кости");
    row(h, "0 : центр");
    row(h, "0 : 1 |");
    command_key(h, Key::V);
    h.run();
    assert_eq!(pmx(h).bones[0].ik.links.len(), 1);
    row(h, "0 : центр");
    command_key(h, Key::X);
    row(h, "0 : 1 |");
    command_key(h, Key::V);
    h.run();
    assert_eq!(pmx(h).bones[0].ik.links.len(), 2, "а номера костей вставляются");
}

/// Щёлкнуть по списку мимо строк: чуть выше кнопок под ним.
fn click_blank(h: &mut Harness<'_, App>, button: &str) {
    let at = h.get_by_role_and_label(Role::Button, button).rect().center_top() - eframe::egui::vec2(0.0, 12.0);
    h.hover_at(at);
    h.run();
    for pressed in [true, false] {
        let button = eframe::egui::PointerButton::Primary;
        h.event(eframe::egui::Event::PointerButton { pos: at, button, pressed, modifiers: Modifiers::NONE });
        h.run();
    }
}

#[test]
fn an_empty_list_takes_the_keys_when_clicked() {
    use mmd_format::pmx::{DisplayFrame, FrameItem, GroupOffset, MorphPanel};
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("пустой-список", |p| {
        let morph = |name: &str, offsets| Morph { name: name.into(), name_en: String::new(), panel: MorphPanel::Other, offsets };
        p.morphs = vec![morph("а", MorphOffsets::Vertex(Vec::new())), morph("группа", MorphOffsets::Group(Vec::new()))];
        p.display_frames.iter_mut().for_each(|f| f.items.clear());
        p.display_frames.push(DisplayFrame { name: "пустая".into(), name_en: String::new(), special: false, items: Vec::new() });
    });
    let mut h = open(&fixture.path, "morphs");
    legacy(&mut h);
    let row = |h: &mut Harness<'_, App>, name: &str| {
        h.get_by(|n| n.role() == Role::ListBoxOption && n.label().is_some_and(|l| l.ends_with(name))).click();
        h.run();
    };
    let group = |h: &Harness<'_, App>| match &pmx(h).morphs[1].offsets {
        MorphOffsets::Group(all) => all.iter().map(|o: &GroupOffset| o.morph).collect::<Vec<_>>(),
        _ => panic!("не группа"),
    };
    row(&mut h, "| а");
    command_key(&mut h, Key::X);
    row(&mut h, "| группа");
    click_blank(&mut h, "Смещения: В начало");
    command_key(&mut h, Key::V);
    h.run();
    assert_eq!(group(&h), [0]);

    // Под строками неполного списка — то же, а выбор от такого щелчка не меняется.
    row(&mut h, "| а");
    row(&mut h, "| группа");
    row(&mut h, "0 : 0 | V | а [ 1 ]");
    click_blank(&mut h, "Смещения: В начало");
    command_key(&mut h, Key::D);
    h.run();
    assert_eq!(group(&h), [0, 0]);
    row(&mut h, "| а");
    click_blank(&mut h, "Морф: В начало");
    assert_eq!(h.state().selected_all(List::Morphs), [0]);

    press(&mut h, Role::Tab, "Кости");
    row(&mut h, "голова");
    command_key(&mut h, Key::X);
    press(&mut h, Role::Tab, "Контроллеры");
    row(&mut h, "пустая");
    click_blank(&mut h, "Состав рамки: В начало");
    command_key(&mut h, Key::V);
    h.run();
    assert!(matches!(pmx(&h).display_frames.last().unwrap().items[..], [FrameItem::Bone(1)]));
}

/// На каждом круге «Повтора» тела встают и оседают так же, как перед самым запуском: четыре шага, а пятый — сам кадр.
#[test]
fn every_round_of_the_repeat_settles_the_bodies_like_the_start() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = falling("проигрыватель-круг", |_| {});
    let mut harness = playing(&fixture, 0.0);
    let h = &mut harness;
    fill(h, "Начало воспроизведения", "0");
    fill(h, "Конец воспроизведения", "0");
    press(h, Role::CheckBox, "Повтор");
    let height = |h: &Harness<'_, App>| h.state().player().unwrap().shown_body(2).unwrap()[1];
    h.state_mut().player_mut().unwrap().player_start();
    h.step();
    let first = height(h);
    // Каждый шаг тело разгоняется: за пять шагов 1 + 2 + 3 + 4 + 5 долей, за шесть было бы ещё 6.
    let fallen = (60.0 - first) / (98.1 / 3600.0);
    assert!((14.0..16.0).contains(&fallen), "{fallen}");
    for round in 0..3 {
        h.step();
        assert_eq!(height(h), first, "круг {round}");
    }
    h.state_mut().player_mut().unwrap().player_stop();
}
