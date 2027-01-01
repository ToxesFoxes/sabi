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

/// Образец с вершиной, у которой нет граней.
fn with_loose(name: &str) -> Fixture {
    Fixture::with(name, |p| {
        let position = [0.0, 20.0, 0.0];
        p.vertices.push(mmd_format::pmx::Vertex { position, ..Default::default() });
    })
}

fn hidden_vertices(harness: &Harness<'_, App>) -> Vec<usize> {
    harness.state().hidden().1.iter().enumerate().filter(|(_, m)| **m).map(|(i, _)| i).collect()
}

fn reopen(harness: &mut Harness<'_, App>, fixture: &Fixture) {
    let ctx = harness.ctx.clone();
    harness.state_mut().open(fixture.path.clone(), &ctx);
    for _ in 0..1000 {
        harness.step();
        if !harness.state().is_loading() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    harness.run();
}

#[test]
fn vertices_without_faces_are_masked_from_the_start() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = with_loose("вершина-без-граней");
    let mut harness = open(&fixture.path, "info");
    assert_eq!(masked(&harness), 0, "новый вид их показывает");
    legacy(&mut harness);
    assert_eq!(hidden_vertices(&harness), [4]);
    run(&mut harness, "Маскировка…");
    press(&mut harness, Role::RadioButton, "Нормально");
    assert_eq!(masked(&harness), 0);
    press(&mut harness, Role::RadioButton, "Матер");
    assert_eq!(hidden_vertices(&harness), [4]);
    run(&mut harness, "Вид как в PMX Editor");
    assert_eq!(masked(&harness), 0);
    run(&mut harness, "Вид как в PMX Editor");
    assert_eq!(hidden_vertices(&harness), [4]);
}

#[test]
fn a_vertex_placed_by_the_builder_stays_in_sight() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = with_loose("вершина-построителя");
    let mut harness = open(&fixture.path, "info");
    legacy(&mut harness);
    run(&mut harness, "Построение щелчками…");
    press(&mut harness, Role::Button, "Пуск");
    let spot = at(&harness, [5.6, 3.0, 0.0]);
    clicks(&mut harness, spot, 1, Modifiers::NONE, PointerButton::Primary);
    harness.run();
    assert_eq!(pmx(&harness).vertices.len(), 6);
    assert_eq!(hidden_vertices(&harness), [4], "новая вершина видна, прежняя без граней скрыта");
}

#[test]
fn the_mask_range_follows_every_digit() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("маска-от-до");
    let mut harness = open(&fixture.path, "info");
    legacy(&mut harness);
    run(&mut harness, "Маскировка…");
    press(&mut harness, Role::RadioButton, "↔");
    assert_eq!(hidden_vertices(&harness), [1, 2, 3]);
    fill(&mut harness, "Маска: до вершины", "2");
    assert_eq!(hidden_vertices(&harness), [3], "без Enter");
    harness.get_by_role_and_label(Role::TextInput, "Маска: до вершины").type_text("x");
    harness.run();
    assert_eq!(hidden_vertices(&harness), [3], "не число маску не меняет");
}

#[test]
fn another_model_opens_with_the_same_mask() {
    let Some(_gpu) = gpu_slot() else { return };
    let (fixture, other) = (Fixture::new("маска-первая"), Fixture::new("маска-вторая"));
    let small = Fixture::with("маска-меньше", |p| {
        p.materials.truncate(1);
        p.faces.truncate(3);
    });
    let mut harness = open(&fixture.path, "info");
    legacy(&mut harness);
    run(&mut harness, "Маскировка…");
    press(&mut harness, Role::CheckBox, "1: кожа");
    reopen(&mut harness, &other);
    assert_eq!((hidden(&harness), hidden_vertices(&harness)), (vec![false, true], vec![3]));
    assert!(radio(&harness, "Матер") && !ticked(&harness, "1: кожа"));
    // Материала с таким номером нет: видно всё.
    reopen(&mut harness, &small);
    assert!(radio(&harness, "Нормально"));
    assert_eq!((hidden(&harness), masked(&harness)), (vec![false], 0));
    // Отметки костей тоже переходят.
    reopen(&mut harness, &other);
    press(&mut harness, Role::RadioButton, "Вес");
    press(&mut harness, Role::CheckBox, "0: центр");
    assert_eq!(masked(&harness), 0);
    reopen(&mut harness, &fixture);
    assert!(radio(&harness, "Вес") && ticked(&harness, "0: центр"));
    assert_eq!(masked(&harness), 0);
}

#[test]
fn a_weak_mask_sees_bones_of_zero_weight() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("маска-нулевой-вес", |p| {
        p.vertices[1].skinning = Skinning::Bdef2 { bones: [0, 1], weight: 1.0 };
        p.vertices[2].skinning = Skinning::Bdef4 { bones: [0, 1, 1, 0], weights: [0.4, 0.3, 0.3, 0.0] };
    });
    let mut harness = open(&fixture.path, "info");
    legacy(&mut harness);
    run(&mut harness, "Маскировка…");
    press(&mut harness, Role::RadioButton, "Вес");
    press(&mut harness, Role::CheckBox, "1: голова");
    let bar = harness.get_all_by_role_and_label(Role::Button, "Правка").last().unwrap().rect().center();
    assert_eq!(masked(&harness), 4, "две доли одной кости не складываются");
    let menu =
        harness.get_all_by_label("Кости").map(|n| n.rect()).find(|r| (r.center().y - bar.y).abs() < 4.0 && r.left() > bar.x).unwrap();
    clicks(&mut harness, menu.center(), 1, Modifiers::NONE, PointerButton::Primary);
    shot(&mut harness, "маска-кости");
    click(&mut harness, "Включать под влиянием");
    assert_eq!(hidden_vertices(&harness), [0, 3]);
}

#[test]
fn a_split_material_is_always_named_the_same() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("новый-материал", |p| {
        p.materials[1].name = "Новый".into();
        p.materials[0].index_count = 6;
        p.faces.extend([0, 1, 3]);
    });
    let mut harness = open(&fixture.path, "info");
    legacy(&mut harness);
    run(&mut harness, "Маскировка…");
    press(&mut harness, Role::CheckBox, "1: Новый");
    harness.state_mut().pick_vertices([0, 1, 2]);
    harness.run();
    harness.get_by_role_and_label(Role::CheckBox, "0: ткань").click_secondary();
    harness.run();
    press(&mut harness, Role::Button, "Разделить на новый материал");
    press(&mut harness, Role::Button, "Да");
    let names: Vec<&str> = pmx(&harness).materials.iter().map(|m| m.name.as_str()).collect();
    assert_eq!(names.iter().filter(|n| **n == "Новый").count(), 2, "{names:?}");
}

/// Окно рисования веса с включённой кистью.
fn painting(fixture: &Fixture) -> Harness<'static, App> {
    let mut harness = open(&fixture.path, "info");
    legacy(&mut harness);
    harness.state_mut().pick_vertices([]);
    run(&mut harness, "Кисть весов");
    press(&mut harness, Role::Button, "Пуск");
    harness
}

#[test]
fn typed_weights_are_painted_as_they_are() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("веса-как-есть", |p| {
        let extra = p.bones[1].clone();
        p.bones.push(extra);
    });
    let mut harness = painting(&fixture);
    press(&mut harness, Role::Button, "Четыре кости сразу");
    for (n, name) in [(2, "1 : голова"), (3, "2 : голова")] {
        harness.get_by_role_and_label(Role::ComboBox, &format!("Кость {n} из четырёх")).click();
        harness.run();
        harness.get_all_by_label(&name.replace(" : ", ":")).last().unwrap().click();
        harness.run();
    }
    for (n, share) in [(1, "100"), (2, "50"), (3, "25")] {
        enter(&mut harness, &format!("Доля {n} из четырёх"), share);
    }
    let place = at(&harness, pmx(&harness).vertices[0].position);
    clicks(&mut harness, place, 1, Modifiers::NONE, PointerButton::Primary);
    let Skinning::Bdef4 { bones, weights } = pmx(&harness).vertices[0].skinning else { panic!("не BDEF4") };
    assert_eq!((&bones[..3], weights), (&[0, 1, 2][..], [1.0, 0.5, 0.25, 0.0]));
}

#[test]
fn shift_click_past_the_bones_drops_the_bone() {
    use pmx_doc::ops::List;
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("кость-мимо");
    let mut harness = painting(&fixture);
    let bone = at(&harness, pmx(&harness).bones[1].position);
    clicks(&mut harness, bone, 1, Modifiers::SHIFT, PointerButton::Primary);
    assert_eq!(harness.state().selected_all(List::Bones), [1]);
    let past = at(&harness, pmx(&harness).vertices[0].position);
    clicks(&mut harness, past, 1, Modifiers::SHIFT, PointerButton::Primary);
    assert!(harness.state().selected_all(List::Bones).is_empty());
}

#[test]
fn going_up_remembers_the_bone_left_below() {
    use pmx_doc::ops::List;
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("кость-вверх-вниз", |p| {
        let second = mmd_format::pmx::Bone { name: "рука".into(), ..p.bones[1].clone() };
        p.bones.push(second);
    });
    let mut harness = painting(&fixture);
    let now = |h: &Harness<'_, App>| h.state().selected_all(List::Bones);
    harness.get_by_role_and_label(Role::ComboBox, "Дочерние кости").click();
    harness.run();
    harness.get_all_by_label("2 : рука").last().unwrap().click();
    harness.run();
    press(&mut harness, Role::Button, "↓");
    assert_eq!(now(&harness), [2]);
    press(&mut harness, Role::Button, "↑");
    assert_eq!(now(&harness), [0]);
    press(&mut harness, Role::Button, "↓");
    assert_eq!(now(&harness), [2], "вниз — туда, откуда пришли");
}

#[test]
fn the_uv_caption_resets_and_negates_with_keys() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("значение-uv");
    let mut harness = open(&fixture.path, "info");
    legacy(&mut harness);
    run(&mut harness, "Кисть весов");
    press(&mut harness, Role::Button, "Дополнительные UV");
    let row = |h: &Harness<'_, App>| {
        ["X", "Y", "Z", "W"].map(|k| h.get_by_role_and_label(Role::TextInput, &format!("Значение UV {k}")).value().unwrap_or_default())
    };
    enter(&mut harness, "Значение UV X", "0.5");
    // Набранное без Enter тоже считается.
    fill(&mut harness, "Значение UV Y", "0.25");
    let caption = harness.get_by_role_and_label(Role::Label, "Значение UV:").rect().center();
    clicks(&mut harness, caption, 1, Modifiers::COMMAND, PointerButton::Secondary);
    assert_eq!(row(&harness), ["-0.5", "-0.25", "0", "-1"]);
    assert!(harness.query_by_role_and_label(Role::Button, "Вставить вектор").is_some(), "меню открывается как обычно");
    shot(&mut harness, "значение-uv");
    harness.key_press(Key::Escape);
    harness.run();
    clicks(&mut harness, caption, 1, Modifiers::SHIFT, PointerButton::Secondary);
    assert_eq!(row(&harness), ["0", "0", "0", "1"]);
}

#[test]
fn a_qdef_model_asks_before_it_is_saved_as_2_0() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("qdef-в-2-0", |p| p.vertices[0].skinning = Skinning::Bdef2 { bones: [0, 1], weight: 0.5 });
    let mut harness = painting(&fixture);
    run(&mut harness, "Версия файла 2.0");
    press(&mut harness, Role::Button, "-QDEF-");
    press(&mut harness, Role::Button, "75");
    let place = at(&harness, pmx(&harness).vertices[0].position);
    clicks(&mut harness, place, 1, Modifiers::NONE, PointerButton::Primary);
    assert!(matches!(pmx(&harness).vertices[0].skinning, Skinning::Qdef { .. }));
    assert_eq!(pmx(&harness).header.version, 2.0, "кисть версию не трогает");
    for (answer, version) in [("Да", 2.0), ("Нет", 2.1)] {
        let path = fixture.dir.join(format!("{version}.pmx"));
        assert!(!harness.state_mut().save_as(path.clone()), "сначала вопрос");
        harness.run();
        shot(&mut harness, "qdef-вопрос");
        assert!(!path.exists());
        press(&mut harness, Role::Button, answer);
        let saved = Pmx::load(&path).unwrap();
        assert_eq!(saved.header.version, version);
        assert_eq!(matches!(saved.vertices[0].skinning, Skinning::Bdef4 { .. }), version == 2.0);
        assert!(matches!(pmx(&harness).vertices[0].skinning, Skinning::Qdef { .. }), "открытая модель остаётся как была");
        if version > 2.0 {
            press(&mut harness, Role::Button, "OK");
        }
    }
}

#[test]
fn a_mirrored_anchor_gets_a_free_number() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("анкер-зеркало");
    let mut harness = with_anchor(&fixture);
    let name = first(&harness).name;
    let row = harness.get_all_by_role(Role::TreeItem).filter_map(|n| n.accesskit_node().label()).find(|l| l.contains(&name)).unwrap();
    right_click_row(&mut harness, &row);
    press(&mut harness, Role::Button, "Добавить отражение");
    let list = harness.state().document().unwrap().anchors();
    assert_eq!((name.as_str(), list[1].name.as_str()), ("центрA1", "M-центрA1"));
}
