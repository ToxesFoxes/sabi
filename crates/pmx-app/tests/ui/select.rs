//! Прежний вид Sabi ведёт себя как PMX Editor: select.

use super::transform::{drop_file, enter, widen};
use super::*;
use eframe::egui::{PointerButton, pos2};
use mmd_format::pmx::{BoneFlags, Skinning};

fn masked(harness: &Harness<'_, App>) -> usize {
    harness.state().hidden().1.iter().filter(|m| **m).count()
}

fn hidden(harness: &Harness<'_, App>) -> Vec<bool> {
    harness.state().hidden().0.to_vec()
}

fn radio(harness: &Harness<'_, App>, name: &str) -> bool {
    let radio = harness.get_all_by_role_and_label(Role::RadioButton, name).last().unwrap();
    radio.accesskit_node().toggled() == Some(eframe::egui::accesskit::Toggled::True)
}

fn ticked(harness: &Harness<'_, App>, name: &str) -> bool {
    harness.get_by_role_and_label(Role::CheckBox, name).accesskit_node().toggled() == Some(eframe::egui::accesskit::Toggled::True)
}

#[test]
fn a_bone_painted_over_gets_its_weight_back() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("кисть-прежняя-кость");
    let mut harness = open(&fixture.path, "vertices");
    legacy(&mut harness);
    harness.state_mut().pick_vertices([]);
    run(&mut harness, "Кисть весов");
    press(&mut harness, Role::Button, "Пуск");
    let bone = at(&harness, pmx(&harness).bones[1].position);
    clicks(&mut harness, bone, 1, Modifiers::SHIFT, PointerButton::Primary);
    let place = at(&harness, pmx(&harness).vertices[0].position);
    let skin = |h: &Harness<'_, App>| pmx(h).vertices[0].skinning;
    press(&mut harness, Role::Button, "100");
    clicks(&mut harness, place, 1, Modifiers::NONE, PointerButton::Primary);
    assert_eq!(skin(&harness), Skinning::Bdef1 { bone: 1 });
    press(&mut harness, Role::Button, "50");
    clicks(&mut harness, place, 1, Modifiers::NONE, PointerButton::Primary);
    assert_eq!(skin(&harness), Skinning::Bdef2 { bones: [1, 0], weight: 0.5 }, "вес вернулся прежней кости");
    // Отмена возвращает вершину вместе с костью без веса.
    undo(&mut harness);
    assert_eq!(skin(&harness), Skinning::Bdef1 { bone: 1 });
    clicks(&mut harness, place, 1, Modifiers::NONE, PointerButton::Primary);
    assert_eq!(skin(&harness), Skinning::Bdef2 { bones: [1, 0], weight: 0.5 });
}

#[test]
fn showing_all_vertices_keeps_the_mask_window() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("показать-все");
    let mut harness = open(&fixture.path, "info");
    legacy(&mut harness);
    run(&mut harness, "Маскировка…");
    press(&mut harness, Role::CheckBox, "1: кожа");
    assert_eq!((hidden(&harness), masked(&harness)), (vec![false, true], 1));
    harness.state_mut().pick_vertices([0]);
    run(&mut harness, "Скрыть выбранное");
    assert_eq!(masked(&harness), 2);
    run(&mut harness, "Показать всё скрытое");
    assert_eq!((hidden(&harness), masked(&harness)), (vec![false, true], 1), "снято только скрытое выделением");
    assert!(radio(&harness, "Матер") && !ticked(&harness, "1: кожа"));
    press(&mut harness, Role::RadioButton, "Нормально");
    harness.state_mut().pick_vertices([0]);
    run(&mut harness, "Скрыть выбранное");
    run(&mut harness, "Показать всё скрытое");
    assert_eq!((hidden(&harness), masked(&harness)), (vec![false, false], 0));
}

#[test]
fn what_is_left_after_erasing_ticked_materials_stays_in_sight() {
    let Some(_gpu) = gpu_slot() else { return };
    // Удаляют первый или последний материал: старый номер неотмеченного есть в новом списке или нет.
    for (erased, off, left, all) in [("0: ткань", "1: кожа", "0: кожа", true), ("1: кожа", "0: ткань", "0: ткань", false)]
    {
        let fixture = Fixture::new(&format!("удалить-материал-{all}"));
        let mut harness = open(&fixture.path, "info");
        legacy(&mut harness);
        run(&mut harness, "Маскировка…");
        press(&mut harness, Role::CheckBox, off);
        harness.get_by_role_and_label(Role::CheckBox, erased).click_secondary();
        harness.run();
        press(&mut harness, Role::Button, "Удалить выбранный материал");
        press(&mut harness, Role::Button, "Да");
        assert_eq!(pmx(&harness).materials.len(), 1);
        assert_eq!(hidden(&harness), [!all]);
        assert_eq!(masked(&harness) == 0, all);
        assert_eq!((radio(&harness, "Нормально"), radio(&harness, "Матер")), (all, !all));
        press(&mut harness, Role::RadioButton, "Матер");
        assert!(!ticked(&harness, left), "отметки сняты");
        assert_eq!(hidden(&harness), [true]);
    }
}

#[test]
fn the_decal_range_changes_only_on_ok() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("область-декали");
    let mut harness = open(&fixture.path, "info");
    legacy(&mut harness);
    let title = "Область декали…";
    let value = |h: &Harness<'_, App>, name: &str| h.get_by_role_and_label(Role::TextInput, name).value().unwrap_or_default();
    run(&mut harness, title);
    enter(&mut harness, "Область U-", "0.25");
    shot(&mut harness, "декаль-пусто");
    press(&mut harness, Role::Button, "Отмена");
    assert!(!harness.state().is_command_on(title));
    run(&mut harness, title);
    assert_eq!(value(&harness, "Область U-"), "0", "«Отмена» бросает набранное");

    // Картинку бросают в окно; после «OK» она остаётся и на следующий раз.
    let file = fixture.dir.join("декаль.png");
    image::RgbImage::from_pixel(8, 8, image::Rgb([200, 40, 40])).save(&file).unwrap();
    drop_file(&mut harness, &file);
    let red = |h: &mut Harness<'_, App>| {
        let at = h.get_by_role_and_label(Role::Image, "Область на картинке").rect().center();
        h.render().unwrap().get_pixel(at.x as u32, at.y as u32).0[..3] == [200, 40, 40]
    };
    assert!(red(&mut harness));

    // Рамка видна, пока её тянут, а поля меняются, когда отпустили.
    let inner = harness.get_by_role_and_label(Role::Image, "Область на картинке").rect().shrink(1.0);
    let (from, to) = (inner.min + vec2(32.0, 18.0), inner.min + vec2(160.0, 99.0));
    harness.hover_at(from);
    harness.run();
    harness.drag_at(from);
    harness.run();
    harness.hover_at(to);
    harness.run();
    assert_eq!(value(&harness, "Область U+"), "1");
    shot(&mut harness, "декаль-рамка");
    harness.drop_at(to);
    harness.run();
    assert_eq!(["U-", "V-", "U+", "V+"].map(|n| value(&harness, &format!("Область {n}"))), ["0.1", "0.09090909", "0.5", "0.5"]);

    let before = inner;
    widen(&mut harness, inner.min - vec2(13.0, 38.0) + vec2(345.0, 130.0));
    let after = harness.get_by_role_and_label(Role::Image, "Область на картинке").rect().shrink(1.0);
    assert!((after.width() - before.width() - 80.0).abs() < 4.0, "{before:?} {after:?}");
    shot(&mut harness, "декаль-шире");
    press(&mut harness, Role::Button, "OK");
    run(&mut harness, title);
    assert_eq!(value(&harness, "Область U-"), "0.1");
    assert!(red(&mut harness), "картинка запомнена");
}

#[test]
fn the_mask_window_stretches_its_lists() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("маска-шире");
    let mut harness = open(&fixture.path, "info");
    legacy(&mut harness);
    run(&mut harness, "Маскировка…");
    let line = |h: &Harness<'_, App>| h.get_by_role_and_label(Role::CheckBox, "0: ткань").rect();
    let before = line(&harness);
    widen(&mut harness, before.min - vec2(14.0, 119.0) + vec2(209.0, 200.0));
    shot(&mut harness, "маскировка-шире");
    let after = line(&harness);
    assert!((after.width() - before.width() - 80.0).abs() < 4.0, "{before:?} {after:?}");
}

/// Окно анкеров с капсулой у первой кости.
fn with_anchor(fixture: &Fixture) -> Harness<'static, App> {
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    harness.key_press(Key::F10);
    harness.run();
    press(&mut harness, Role::Button, "Анкеры: Файл");
    press(&mut harness, Role::Button, "Инициализация");
    right_click_row(&mut harness, "0 : центр");
    press(&mut harness, Role::Button, "Добавить");
    press(&mut harness, Role::Button, "Капсула");
    harness
}

fn first(harness: &Harness<'_, App>) -> pmx_doc::anchors::Anchor {
    harness.state().document().unwrap().anchors()[0].clone()
}

#[test]
fn the_anchor_window_stretches_its_tree_and_colours_the_bones() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("анкеры-шире", |p| p.bones[1].flags |= BoneFlags::IK);
    let mut harness = with_anchor(&fixture);
    let row = |h: &Harness<'_, App>| h.get_by_role_and_label(Role::TreeItem, "1 : голова").rect();
    let name = |h: &Harness<'_, App>| h.get_by_role_and_label(Role::TextInput, "Имя анкера").rect();
    let (before, field) = (row(&harness), name(&harness));
    // Значок кости IK оранжевый, как в списке костей.
    let icon = pos2(before.left() + 4.0 + 19.0 + 23.0, before.center().y);
    assert_eq!(harness.render().unwrap().get_pixel(icon.x as u32, icon.y as u32).0[..3], [255, 97, 0]);
    let corner = field.min - vec2(312.0, 67.0);
    widen(&mut harness, corner + vec2(611.0, 200.0));
    shot(&mut harness, "анкеры-шире");
    assert!((row(&harness).width() - before.width() - 80.0).abs() < 4.0);
    let moved = name(&harness);
    assert!((moved.left() - field.left() - 80.0).abs() < 4.0 && (moved.width() - field.width()).abs() < 1.0);
}

#[test]
fn an_anchor_point_is_pasted_from_the_menu_and_set_by_enter() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("анкеры-вектор", |p| p.bones[1].position = [1.5, 8.0, -2.0]);
    let mut harness = with_anchor(&fixture);
    harness.get_by_role_and_label(Role::ListBoxOption, "1 : голова").click();
    harness.run();
    harness.get_by_label("Поз.:").click_secondary();
    harness.run();
    press(&mut harness, Role::Button, "Копировать");
    let row = format!("{} [", first(&harness).name);
    let items = harness.get_all_by_role(Role::TreeItem);
    let row = items.filter_map(|n| n.accesskit_node().label()).find(|l| l.contains(&row)).unwrap();
    harness.get_by_role_and_label(Role::TreeItem, &row).click();
    harness.run();
    harness.get_by_role_and_label(Role::ComboBox, "Вершина анкера").click();
    harness.run();
    harness.get_all_by_label("2").find(|n| !n.accesskit_node().is_disabled()).unwrap().click();
    harness.run();
    let value = |h: &Harness<'_, App>, k: &str| {
        h.get_by_role_and_label(Role::TextInput, &format!("Вершина анкера: {k}")).value().unwrap_or_default()
    };
    let before = first(&harness).points[1];
    for letter in ["x :", "y :", "z :"] {
        harness.get_by_label(letter).click_secondary();
        harness.run();
        assert!(harness.query_by_role_and_label(Role::Button, "Вставить вектор (только вход)").is_some(), "меню у «{letter}»");
        shot(&mut harness, "анкеры-меню-вектора");
        press(&mut harness, Role::Button, "Вставить вектор");
    }
    assert_eq!(["X", "Y", "Z"].map(|k| value(&harness, k)), ["1.5", "8", "-2"]);
    assert_eq!(first(&harness).points[1], before, "пока не нажали Enter, точка на месте");
    harness.get_by_role_and_label(Role::TextInput, "Вершина анкера: Y").focus();
    harness.run();
    harness.key_press(Key::Enter);
    harness.run();
    assert_eq!(first(&harness).points[1], [1.5, 8.0, -2.0], "Enter в одном поле применяет все три");
    // Текст из буфера расходится по полям и тоже ждёт Enter.
    harness.get_by_label("x :").click_secondary();
    harness.run();
    press(&mut harness, Role::Button, "Вставить из буфера");
    harness.event(eframe::egui::Event::Paste("1,2,3".to_owned()));
    harness.run();
    assert_eq!(["X", "Y", "Z"].map(|k| value(&harness, k)), ["1", "2", "3"]);
    assert_eq!(first(&harness).points[1], [1.5, 8.0, -2.0]);
    harness.key_press(Key::Enter);
    harness.run();
    assert_eq!(first(&harness).points[1], [1.0, 2.0, 3.0]);
}

#[test]
fn anchor_materials_take_over_the_mask_window() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("анкеры-маска");
    let mut harness = with_anchor(&fixture);
    let field = |harness: &mut Harness<'_, App>| press(harness, Role::Button, "Материалы анкера: меню");
    let menu = |harness: &mut Harness<'_, App>| {
        let spot = harness.get_by_role_and_label(Role::Button, "Материалы анкера: меню").rect().center();
        clicks(harness, spot, 1, Modifiers::NONE, PointerButton::Secondary);
    };
    let live = |harness: &Harness<'_, App>, item: &str| !harness.get_by_role_and_label(Role::Button, item).accesskit_node().is_disabled();
    const ROWS: [&str; 4] = ["Применить", "Добавить", "Применить исключенные", "Добавить исключенные"];
    field(&mut harness);
    menu(&mut harness);
    assert!(ROWS.iter().all(|row| live(&harness, row)));
    harness.key_press(Key::Escape);
    harness.run();
    enter(&mut harness, "Материалы анкера", "1");
    assert_eq!(first(&harness).materials, [1]);

    // Маска была по костям: строки меню закрыты, а «Показать» включает материалы.
    run(&mut harness, "Маскировка…");
    press(&mut harness, Role::RadioButton, "Вес");
    assert_eq!(masked(&harness), 4);
    run(&mut harness, "Маскировка…");
    menu(&mut harness);
    assert!(ROWS.iter().all(|row| !live(&harness, row)));
    press(&mut harness, Role::Button, "Показать");
    assert_eq!((hidden(&harness), masked(&harness)), (vec![true, false], 1));
    run(&mut harness, "Маскировка…");
    assert!(radio(&harness, "Матер") && !ticked(&harness, "0: ткань") && ticked(&harness, "1: кожа"));
}
