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
