//! Прежний вид Sabi ведёт себя как PMX Editor: кости, морфы, рамки и физика.

use super::*;
use eframe::egui::Event;
use mmd_format::pmx::{
    GroupOffset, IkLimit, IkLink, JointKind, MaterialOp, SoftBody, SoftBodyAnchor, SoftBodyFlags, UvOffset, VertexOffset,
};
use pmx_doc::ops::List;

/// Щёлкнуть по строке списка; `more` — с Ctrl, то есть в придачу к выбранным.
fn row(harness: &mut Harness<'_, App>, label: &str, more: bool) {
    let keys = if more { Modifiers::COMMAND } else { Modifiers::NONE };
    harness.get_by_role_and_label(Role::ListBoxOption, label).click_modifiers(keys);
    harness.run();
}

fn enter(harness: &mut Harness<'_, App>, field: &str, text: &str) {
    fill(harness, field, text);
    harness.key_press(Key::Enter);
    harness.run();
}

fn value(harness: &Harness<'_, App>, field: &str) -> String {
    harness.get_by_role_and_label(Role::TextInput, field).value().unwrap_or_default()
}

fn names(harness: &Harness<'_, App>) -> Vec<String> {
    pmx(harness).bones.iter().map(|b| b.name.clone()).collect()
}

/// Модель, у которой последняя кость — IK со звеньями `links`.
fn with_ik(p: &mut Pmx, links: &[i32]) {
    for name in ["рука", "кисть", "цепь"] {
        p.bones.push(Bone { name: name.into(), ..Bone::default() });
    }
    let chain = p.bones.last_mut().unwrap();
    chain.flags |= BoneFlags::IK;
    chain.ik.links = links.iter().map(|bone| IkLink { bone: *bone, limit: None }).collect();
}

#[test]
fn plus_adds_to_the_end_with_the_values_of_the_old_editor() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("плюс", |p| p.header.version = 2.1);
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    row(&mut harness, "0 : центр", false);
    for _ in 0..2 {
        press(&mut harness, Role::Button, "Кости: Добавить");
        row(&mut harness, "0 : центр", false);
    }
    assert_eq!(names(&harness), ["центр", "голова", "Новая кость1", "Новая кость2"]);
    let bone = &pmx(&harness).bones[2];
    assert_eq!((bone.parent, bone.position, bone.tail_offset, bone.name_en.as_str()), (-1, [0.0; 3], [0.0; 3], ""));

    press(&mut harness, Role::Tab, "Каркасы");
    row(&mut harness, "0 : G1 | тело центра  - [ центр ]", false);
    press(&mut harness, Role::Button, "Каркасы: Добавить");
    assert_eq!(harness.state().selected(List::Bodies), Some(2));
    let body = &pmx(&harness).rigid_bodies[2];
    assert_eq!((body.name.as_str(), body.bone, body.size), ("Новый каркас1", 0, [2.0; 3]));

    press(&mut harness, Role::Tab, "Контроллеры");
    press(&mut harness, Role::Button, "Контроллеры: Добавить");
    assert_eq!(pmx(&harness).display_frames.last().unwrap().name, "Новый");

    press(&mut harness, Role::Tab, "Мягкие тела");
    press(&mut harness, Role::Button, "Мягкие тела: Добавить");
    let soft = &pmx(&harness).soft_bodies[0];
    assert_eq!((soft.name.as_str(), soft.margin), ("Новое мягкое тело1", 0.05));
    assert_eq!(soft.flags, SoftBodyFlags::B_LINK | SoftBodyFlags::LINK_CROSS);
}

#[test]
fn soft_body_numbers_are_typed_past_the_slider() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("мягкие-числа", |p| {
        p.header.version = 2.1;
        pmx_doc::softbody::create(p, 0, pmx_doc::softbody::Preset::Cloth);
    });
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    press(&mut harness, Role::Tab, "Мягкие тела");
    enter(&mut harness, "Мягкие тела: номер", "0");
    press(&mut harness, Role::Button, "Ещё ↓");
    let before = pmx(&harness).soft_bodies[0].clone();
    fill(&mut harness, "VCF", "5.5");
    assert_eq!(pmx(&harness).soft_bodies[0].vcf, before.vcf, "число ждёт Enter");
    harness.key_press(Key::Enter);
    harness.run();
    enter(&mut harness, "DG", "0.0003");
    enter(&mut harness, "P_IT", "25");
    enter(&mut harness, "V_IT", "2.5");
    shot(&mut harness, "мягкие-числа");
    let body = &pmx(&harness).soft_bodies[0];
    assert_eq!((body.vcf, body.dg, body.p_it, body.v_it), (5.5, 0.0003, 25, before.v_it));
    assert_eq!((value(&harness, "VCF").as_str(), value(&harness, "P_IT").as_str()), ("5.50", "25"));
    assert!(harness.get_by_role_and_label(Role::TextInput, "SRHR_CL").accesskit_node().is_disabled());
    // Середина ползунка: сто делений от нуля до единицы.
    press(&mut harness, Role::Slider, "MT");
    let mt = pmx(&harness).soft_bodies[0].mt;
    assert!((mt - 0.5).abs() < 0.02 && ((mt * 100.0).round() - mt * 100.0).abs() < 1e-4, "{mt}");
}

#[test]
fn a_vertex_morph_turns_into_a_uv_one_and_back() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("вид-морфа", |p| {
        p.morphs[0].offsets = MorphOffsets::Vertex(vec![VertexOffset { vertex: 2, offset: [1.0, 2.0, 3.0] }]);
    });
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    press(&mut harness, Role::Tab, "Морф");
    enter(&mut harness, "Морф: номер", "0");
    press(&mut harness, Role::Button, "<< Изм.");
    assert!(matches!(pmx(&harness).morphs[0].offsets, MorphOffsets::Vertex(_)), "вид ещё не выбран");
    pick(&mut harness, "Новый вид морфа", "UV:UV");
    press(&mut harness, Role::Button, "<< Изм.");
    let rows = vec![UvOffset { vertex: 2, offset: [1.0, 2.0, 3.0, 0.0] }];
    assert_eq!(pmx(&harness).morphs[0].offsets, MorphOffsets::Uv { channel: 0, offsets: rows });
    pick(&mut harness, "Новый вид морфа", "V:Вершина");
    press(&mut harness, Role::Button, "<< Изм.");
    assert_eq!(pmx(&harness).morphs[0].offsets, MorphOffsets::Vertex(vec![VertexOffset { vertex: 2, offset: [1.0, 2.0, 3.0] }]));
}

#[test]
fn removed_bodies_and_bones_leave_empty_references() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("пустые-ссылки", |p| with_ik(p, &[1]));
    let mut harness = open(&fixture.path, "bodies");
    legacy(&mut harness);
    press(&mut harness, Role::Tab, "Каркасы");
    row(&mut harness, "0 : G1 | тело центра  - [ центр ]", false);
    press(&mut harness, Role::Button, "Каркасы: Удалить");
    let p = pmx(&harness);
    assert_eq!((p.rigid_bodies.len(), p.joints.len(), p.joints[0].body_a, p.joints[0].body_b), (1, 1, -1, 0));
    assert!(harness.query_by_label_contains("Заодно удалено").is_none());

    press(&mut harness, Role::Tab, "Кости");
    row(&mut harness, "1 : голова", false);
    press(&mut harness, Role::Button, "Кости: Удалить");
    let p = pmx(&harness);
    assert_eq!((p.rigid_bodies[0].bone, p.bones[3].ik.links.len()), (-1, 0));
}

#[test]
fn names_and_ik_go_to_every_chosen_row() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("всем-выбранным", |p| with_ik(p, &[1]));
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    row(&mut harness, "2 : рука", false);
    row(&mut harness, "4 : цепь", true);
    press(&mut harness, Role::Button, "ИК");
    enter(&mut harness, "Имя", "общая");
    enter(&mut harness, "Повторы IK", "15");
    enter(&mut harness, "Цель IK", "3");
    enter(&mut harness, "Родитель", "2");
    assert_eq!(names(&harness), ["центр", "голова", "общая", "кисть", "общая"]);
    let p = pmx(&harness);
    assert_eq!([2, 4].map(|i| (p.bones[i].ik.loop_count, p.bones[i].ik.target, p.bones[i].parent)), [(15, 3, 2); 2]);
    assert_eq!(p.bones[4].ik.links.len(), 1, "звенья у каждой свои");
}

#[test]
fn the_limits_of_a_link_survive_the_switch() {
    let Some(_gpu) = gpu_slot() else { return };
    let limit = |x: f32| IkLimit { lower: [-x, 0.0, 0.0], upper: [x, 0.0, 0.0] };
    let fixture = Fixture::with("пределы-звена", |p| {
        with_ik(p, &[3, 2]);
        let links = &mut p.bones[4].ik.links;
        (links[0].limit, links[1].limit) = (Some(limit(1.0)), Some(limit(0.5)));
    });
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    row(&mut harness, "4 : цепь", false);
    shot(&mut harness, "звенья");
    row(&mut harness, "0 : 3 | кисть", false);
    row(&mut harness, "1 : 2 | рука", true);
    let limits = |h: &Harness<'_, App>| pmx(h).bones[4].ik.links.iter().map(|l| l.limit).collect::<Vec<_>>();
    press(&mut harness, Role::Button, "Лим. Угла");
    assert_eq!(limits(&harness), [None, None]);
    press(&mut harness, Role::Button, "Лим. Угла");
    assert_eq!(limits(&harness), [Some(limit(1.0)), Some(limit(0.5))], "у каждого звена свои числа");

    // Поля открыты и при выключенных пределах.
    row(&mut harness, "1 : 2 | рука", false);
    press(&mut harness, Role::Button, "Лим. Угла");
    assert!(!value(&harness, "Предел X до").is_empty());
    enter(&mut harness, "Предел Y до", "90");
    assert_eq!(limits(&harness)[1], None);
    shot(&mut harness, "пределы-звена");
    press(&mut harness, Role::Button, "Лим. Угла");
    let kept = limits(&harness)[1].unwrap();
    assert!((kept.upper[0] - 0.5).abs() < 1e-6 && (kept.upper[1].to_degrees() - 90.0).abs() < 1e-3);
    press(&mut harness, Role::Button, "Лим. Угла");
    press(&mut harness, Role::Button, "→0");
    press(&mut harness, Role::Button, "Лим. Угла");
    assert_eq!(limits(&harness), [Some(limit(1.0)), Some(limit(0.0))]);
}

#[test]
fn pasted_links_are_sorted_and_not_repeated() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("вставка-звеньев", |p| with_ik(p, &[1]));
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    row(&mut harness, "0 : центр", false);
    for more in ["1 : голова", "3 : кисть"] {
        row(&mut harness, more, true);
    }
    command_key(&mut harness, Key::X);
    row(&mut harness, "4 : цепь", false);
    harness.get_by_role_and_label(Role::ListBoxOption, "0 : 1 | голова").click_secondary();
    harness.run();
    press(&mut harness, Role::Button, "Добавить из индекса");
    assert_eq!(pmx(&harness).bones[4].ik.links.iter().map(|l| l.bone).collect::<Vec<_>>(), [3, 1, 0]);
}

#[test]
fn copies_of_a_bone_keep_its_name() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("копии-костей");
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    row(&mut harness, "0 : центр", false);
    command_key(&mut harness, Key::D);
    assert_eq!(names(&harness), ["центр", "центр", "голова"]);
    undo(&mut harness);
    row(&mut harness, "0 : центр", false);
    command_key(&mut harness, Key::L);
    let p = pmx(&harness);
    assert_eq!((names(&harness)[1].as_str(), p.bones[1].parent), ("+центр", 0));
    assert!(!p.bones[0].flags.contains(BoneFlags::TAIL_IS_BONE) && p.bones[0].tail_offset == [0.0, 5.0, 0.0]);
}

fn morph(name: &str, offsets: MorphOffsets) -> Morph {
    Morph { name: name.into(), name_en: String::new(), panel: MorphPanel::Other, offsets }
}

fn group(targets: &[i32]) -> MorphOffsets {
    MorphOffsets::Group(targets.iter().map(|m| GroupOffset { morph: *m, ratio: 1.0 }).collect())
}

fn morph_names(harness: &Harness<'_, App>) -> Vec<String> {
    pmx(harness).morphs.iter().map(|m| m.name.clone()).collect()
}

/// Доступен ли пункт открытого меню.
fn enabled(harness: &Harness<'_, App>, title: &str) -> bool {
    !harness.get_by_role_and_label(Role::Button, title).accesskit_node().is_disabled()
}

/// Открыть меню правой кнопки у строки списка.
fn menu(harness: &mut Harness<'_, App>, label: &str) {
    harness.get_by_role_and_label(Role::ListBoxOption, label).click_secondary();
    harness.run();
}

#[test]
fn names_beside_closed_fields_stay_and_switches_keep_the_numbers() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("имена-у-полей", |p| {
        with_ik(p, &[1]);
        // У этой кости хвост задан смещением, а наследование и IK выключены.
        p.bones[2].parent = 1;
    });
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    row(&mut harness, "2 : рука", false);
    shot(&mut harness, "имена-у-полей");
    let closed = |h: &Harness<'_, App>, label: &str| {
        h.get_all_by_role_and_label(Role::Label, label).filter(|n| n.accesskit_node().is_disabled()).count()
    };
    assert_eq!(closed(&harness, "-"), 4, "хвост, источник, цель и звено IK");
    press(&mut harness, Role::RadioButton, "Кость:");
    enter(&mut harness, "Кость хвоста", "1");
    press(&mut harness, Role::RadioButton, "Смещ.:");
    assert_eq!((closed(&harness, "-"), closed(&harness, "голова")), (3, 1));

    press(&mut harness, Role::Button, "Лимит:");
    press(&mut harness, Role::Button, "ИК");
    let bone = &pmx(&harness).bones[2];
    assert!(bone.flags.contains(BoneFlags::FIXED_AXIS | BoneFlags::IK));
    assert_eq!((bone.fixed_axis, bone.ik.loop_count, bone.ik.limit_angle), ([0.0; 3], 0, 1.0));
    shot(&mut harness, "новый-ик");
}

#[test]
fn copies_of_morphs_stand_where_the_old_editor_puts_them() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("копии-морфов", |p| p.morphs.push(morph("б", group(&[0]))));
    let mut harness = open(&fixture.path, "morphs");
    legacy(&mut harness);
    press(&mut harness, Role::Tab, "Морф");
    row(&mut harness, "0 : V | улыбка", false);
    command_key(&mut harness, Key::D);
    assert_eq!(morph_names(&harness), ["улыбка", "улыбка", "б"]);
    assert_eq!(pmx(&harness).display_frames[1].items, [FrameItem::Morph(0), FrameItem::Morph(1)]);
    assert_eq!(harness.state().selected(List::Morphs), Some(1));
    undo(&mut harness);

    row(&mut harness, "0 : V | улыбка", false);
    row(&mut harness, "1 : G | б", true);
    command_key(&mut harness, Key::D);
    assert_eq!(morph_names(&harness), ["улыбка", "б", "улыбка", "б"]);
    assert_eq!(pmx(&harness).display_frames[1].items, [FrameItem::Morph(0), FrameItem::Morph(2)]);
    assert_eq!(harness.state().selected_all(List::Morphs), [2, 3]);
}

#[test]
fn a_new_morph_is_empty_and_gets_one_row_at_a_time() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("пустой-морф");
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    row(&mut harness, "1 : голова", false);
    run(&mut harness, "Выбрать всё");
    press(&mut harness, Role::Tab, "Морф");
    row(&mut harness, "0 : V | улыбка", false);
    press(&mut harness, Role::Button, "Смещения: Добавить");
    let one = vec![VertexOffset { vertex: 0, offset: [0.0; 3] }];
    assert_eq!(pmx(&harness).morphs[0].offsets, MorphOffsets::Vertex(one), "вершины из 3D-вида не берутся");
    assert!(harness.query_by_label_contains("Добавлено строк").is_none());

    menu(&mut harness, "0 : V | улыбка");
    press(&mut harness, Role::Button, "Создать морф");
    press(&mut harness, Role::Button, "Кость");
    let new = &pmx(&harness).morphs[1];
    assert_eq!((new.name.as_str(), &new.offsets, new.panel), ("Новый морф1", &MorphOffsets::Bone(Vec::new()), MorphPanel::Other));
    press(&mut harness, Role::Button, "Смещения: Добавить");
    assert!(matches!(&pmx(&harness).morphs[1].offsets, MorphOffsets::Bone(rows) if rows.len() == 1 && rows[0].bone == 0));
}

#[test]
fn the_target_goes_to_every_chosen_offset() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("цель-строк", |p| {
        p.morphs.push(morph("группа", group(&[0, 9, 0])));
        p.morphs.push(morph("б", MorphOffsets::Uv { channel: 0, offsets: vec![UvOffset { vertex: 0, offset: [0.0; 4] }] }));
        p.morphs.push(morph("м", MorphOffsets::Material(vec![pmx_doc::morphs::neutral_material(MaterialOp::Multiply)])));
    });
    let mut harness = open(&fixture.path, "morphs");
    legacy(&mut harness);
    press(&mut harness, Role::Tab, "Морф");
    row(&mut harness, "1 : G | группа", false);
    // Строка со ссылкой в никуда пустая.
    row(&mut harness, "1", false);
    row(&mut harness, "2 : 0 | V | улыбка [ 1 ]", true);
    shot(&mut harness, "цель-строк");
    enter(&mut harness, "Цель смещения", "2");
    assert_eq!(pmx(&harness).morphs[1].offsets, group(&[0, 2, 2]));

    row(&mut harness, "2 : UV | б", false);
    assert_eq!(harness.get_all_by_label("X Y Z:").count(), 2);
    row(&mut harness, "3 : M | м", false);
    harness.get_by_role_and_label(Role::ListBoxOption, "0 : -1 | [Квад] #Все");
}

#[test]
fn the_new_kind_is_forgotten_with_the_choice_and_goes_to_the_first() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("вид-первого", |p| p.morphs.push(morph("б", MorphOffsets::Vertex(Vec::new()))));
    let mut harness = open(&fixture.path, "morphs");
    legacy(&mut harness);
    press(&mut harness, Role::Tab, "Морф");
    row(&mut harness, "0 : V | улыбка", false);
    pick(&mut harness, "Новый вид морфа", "U2:UV2");
    row(&mut harness, "1 : V | б", true);
    press(&mut harness, Role::Button, "<< Изм.");
    let kinds = |h: &Harness<'_, App>| pmx(h).morphs.iter().map(|m| m.offsets.kind_byte()).collect::<Vec<_>>();
    assert_eq!(kinds(&harness), [1, 1]);
    pick(&mut harness, "Новый вид морфа", "U2:UV2");
    press(&mut harness, Role::Button, "<< Изм.");
    assert_eq!(kinds(&harness), [5, 1]);
}

#[test]
fn the_morph_menu_gathers_groups_like_the_old_one() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("меню-морфов", |p| {
        p.header.version = 2.1;
        p.morphs.push(morph("г", group(&[0])));
        p.morphs.push(morph("т", MorphOffsets::Flip(Vec::new())));
    });
    let mut harness = open(&fixture.path, "morphs");
    legacy(&mut harness);
    press(&mut harness, Role::Tab, "Морф");
    let (to_group, to_flip) = ("Присоединить к группе", "Присоединить к переключению");
    let can = |h: &mut Harness<'_, App>, rows: &[&str]| {
        for (n, label) in rows.iter().enumerate() {
            row(h, label, n > 0);
        }
        menu(h, rows[0]);
        let found = (enabled(h, to_group), enabled(h, to_flip));
        h.key_press(Key::Escape);
        h.run();
        found
    };
    let (face, group_row, flip) = ("0 : V | улыбка", "1 : G | г", "2 : T | т");
    assert_eq!(can(&mut harness, &[group_row]), (false, true));
    assert_eq!(can(&mut harness, &[flip]), (true, true));
    assert_eq!(can(&mut harness, &[face, group_row]), (false, true));
    assert_eq!(can(&mut harness, &[face, flip]), (true, true));

    row(&mut harness, face, false);
    row(&mut harness, group_row, true);
    menu(&mut harness, face);
    shot(&mut harness, "меню-морфов");
    for title in ["Сохранить CSV", "Вставить CSV"] {
        assert!(enabled(&harness, title));
    }
    press(&mut harness, Role::Button, to_flip);
    let made = pmx(&harness).morphs.last().unwrap();
    let rows = [0, 1].map(|morph| GroupOffset { morph, ratio: 1.0 });
    assert_eq!((made.name.as_str(), &made.offsets), ("Новый морф1", &MorphOffsets::Flip(rows.to_vec())));
    assert_eq!(pmx(&harness).display_frames[1].items, [FrameItem::Morph(0)]);
}

#[test]
fn physics_menus_add_only_beside_a_single_row() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("меню-физики", |p| p.joints.push(Joint { name: "пояс".into(), ..Joint::default() }));
    let mut harness = open(&fixture.path, "joints");
    legacy(&mut harness);
    press(&mut harness, Role::Tab, "Привязки");
    let first = "0 : шея | тело центра -> тело головы";
    row(&mut harness, first, false);
    menu(&mut harness, first);
    assert!(enabled(&harness, "Добавить") && enabled(&harness, "Добавить снизу"));
    harness.key_press(Key::Escape);
    harness.run();
    command_key(&mut harness, Key::A);
    menu(&mut harness, first);
    shot(&mut harness, "меню-физики");
    assert!(!enabled(&harness, "Добавить") && !enabled(&harness, "Добавить снизу"));
    for title in ["Сохранить CSV", "Загрузить CSV"] {
        assert!(enabled(&harness, title));
    }
}

/// Что показано в выпадающем списке.
fn shown(harness: &Harness<'_, App>, combo: &str) -> String {
    harness.get_by_role_and_label(Role::ComboBox, combo).value().unwrap_or_default()
}

fn frame_names(harness: &Harness<'_, App>) -> Vec<String> {
    pmx(harness).display_frames.iter().map(|f| f.name.clone()).collect()
}

/// Ещё рамки вслед за системными.
fn with_frames(p: &mut Pmx, names: &[&str]) {
    p.display_frames.extend(names.iter().map(|name| DisplayFrame { name: (*name).into(), ..DisplayFrame::default() }));
}

#[test]
fn system_frames_are_neither_moved_nor_removed() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("системные-рамки", |p| with_frames(p, &["а", "б", "в"]));
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    press(&mut harness, Role::Tab, "Контроллеры");
    let first = frame_names(&harness);
    assert_eq!((first.len(), pmx(&harness).display_frames[1].special), (5, true));
    row(&mut harness, "0 : [Root]", false);
    for button in ["Удалить", "Опустить", "В конец"] {
        press(&mut harness, Role::Button, &format!("Контроллеры: {button}"));
        assert_eq!(frame_names(&harness), first, "{button}");
    }
    row(&mut harness, "2 : а", false);
    for button in ["Поднять", "В начало"] {
        press(&mut harness, Role::Button, &format!("Контроллеры: {button}"));
        assert_eq!(frame_names(&harness), first, "{button}");
    }
    row(&mut harness, "4 : в", false);
    press(&mut harness, Role::Button, "Контроллеры: В начало");
    assert_eq!(frame_names(&harness)[2..], ["в", "а", "б"]);
    assert_eq!(harness.state().selected_all(List::Frames), [2]);
    // Из выбранных системная пропускается.
    row(&mut harness, "0 : [Root]", false);
    row(&mut harness, "3 : а", true);
    press(&mut harness, Role::Button, "Контроллеры: Удалить");
    assert_eq!(frame_names(&harness), [first[0].as_str(), first[1].as_str(), "в", "б"]);
}

#[test]
fn the_masks_of_the_frame_page_keep_their_choice() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("маски-рамок", |p| {
        p.morphs.push(morph("г", group(&[0])));
        p.morphs.push(morph("к", MorphOffsets::Bone(Vec::new())));
        with_frames(p, &["а"]);
    });
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    press(&mut harness, Role::Tab, "Контроллеры");
    row(&mut harness, "2 : а", false);
    let offered = |h: &mut Harness<'_, App>| {
        press(h, Role::ComboBox, "Морф в рамку");
        let found = ["1 : г", "2 : к"].map(|name| h.query_all_by_label(name).count() > 0);
        h.key_press(Key::Escape);
        h.run();
        found
    };
    press(&mut harness, Role::CheckBox, "Тип:");
    assert_eq!((shown(&harness, "Маска: Тип:"), offered(&mut harness)), (String::new(), [true, true]));
    pick(&mut harness, "Маска: Тип:", "Кость");
    assert_eq!(offered(&mut harness), [false, true]);
    press(&mut harness, Role::CheckBox, "Тип:");
    assert_eq!((shown(&harness, "Маска: Тип:"), offered(&mut harness)), ("Кость".to_owned(), [true, true]));
    pick(&mut harness, "Маска: Группа:", "Губы");
    assert_eq!(offered(&mut harness), [true, true], "список открыт и без галочки, но не отбирает");
    shot(&mut harness, "маски-рамок");
}

#[test]
fn numbers_are_pasted_into_a_frame_once_and_by_the_majority() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("номера-рамок", |p| {
        with_ik(p, &[]);
        p.morphs.push(morph("б", group(&[])));
        with_frames(p, &["а", "пустая"]);
        p.display_frames[2].items = vec![FrameItem::Bone(2), FrameItem::Morph(0), FrameItem::Morph(1)];
        p.display_frames[1].items = Vec::new();
    });
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    row(&mut harness, "2 : рука", false);
    row(&mut harness, "3 : кисть", true);
    command_key(&mut harness, Key::X);
    press(&mut harness, Role::Tab, "Контроллеры");
    row(&mut harness, "3 : пустая", false);
    let list = |h: &Harness<'_, App>| pmx(h).display_frames[3].items.clone();
    pick(&mut harness, "Кость в рамку", "4 : цепь");
    harness.get_all_by_label("Добав.").last().unwrap().click();
    harness.run();
    assert_eq!(list(&harness), [FrameItem::Bone(4)]);
    let chosen = harness.get_by_role_and_label(Role::ListBoxOption, "0 : B4 | цепь").accesskit_node().is_selected();
    assert_ne!(chosen, Some(true), "добавленное не выбирается");
    menu(&mut harness, "0 : B4 | цепь");
    press(&mut harness, Role::Button, "Вставить индекс");
    assert_eq!(list(&harness), [FrameItem::Bone(4), FrameItem::Bone(3)], "кость 2 уже стоит в другой рамке");

    // Костей меньше, чем морфов: копируются морфы.
    row(&mut harness, "2 : а", false);
    row(&mut harness, "0 : B2 | рука", false);
    row(&mut harness, "1 : M0 | улыбка", true);
    row(&mut harness, "2 : M1 | б", true);
    menu(&mut harness, "0 : B2 | рука");
    press(&mut harness, Role::Button, "Копировать номер");
    press(&mut harness, Role::Button, "Состав рамки: Удалить");
    row(&mut harness, "3 : пустая", false);
    menu(&mut harness, "0 : B4 | цепь");
    press(&mut harness, Role::Button, "Вставить индекс");
    assert_eq!(list(&harness)[2..], [FrameItem::Morph(0), FrameItem::Morph(1)]);
}

#[test]
fn names_by_links_leave_the_english_ones() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("имена-по-связям", |p| {
        p.bones[0].name_en = "center".into();
        (p.rigid_bodies[0].name_en, p.rigid_bodies[1].name_en, p.joints[0].name_en) = ("own".into(), "second".into(), "joint".into());
    });
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    press(&mut harness, Role::Tab, "Каркасы");
    row(&mut harness, "0 : G1 | тело центра  - [ центр ]", false);
    command_key(&mut harness, Key::N);
    let body = &pmx(&harness).rigid_bodies[0];
    assert_eq!((body.name.as_str(), body.name_en.as_str()), ("центр", "own"));
    press(&mut harness, Role::Tab, "Привязки");
    enter(&mut harness, "Привязки: номер", "0");
    row(&mut harness, "0 : шея | центр -> тело головы", false);
    command_key(&mut harness, Key::N);
    let joint = &pmx(&harness).joints[0];
    assert_eq!((joint.name.as_str(), joint.name_en.as_str()), ("тело головы", "joint"));
}

#[test]
fn buttons_and_pasted_rows_even_out_every_chosen_joint() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("все-привязки", |p| {
        p.header.version = 2.1;
        p.bones[1].position = [1.0, 2.0, 3.0];
        let joint = |kind, position| Joint { name: "п".into(), kind, position, ..Joint::default() };
        p.joints = vec![joint(JointKind::Hinge, [1.0, 2.0, 3.0]), joint(JointKind::Slider, [1.0, 9.0, 9.0])];
    });
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    press(&mut harness, Role::Tab, "Привязки");
    let places = |h: &Harness<'_, App>| pmx(h).joints.iter().map(|j| j.position).collect::<Vec<_>>();
    let was = places(&harness);
    enter(&mut harness, "Привязки: номер", "0");
    command_key(&mut harness, Key::A);
    press(&mut harness, Role::Button, "← Позиция кости");
    assert_eq!((places(&harness), shown(&harness, "Кость для привязки")), (was.clone(), String::new()), "кость не выбрана");
    pick(&mut harness, "Кость для привязки", "1 : голова");
    press(&mut harness, Role::Button, "← Позиция кости");
    assert_eq!(places(&harness), [[1.0, 2.0, 3.0]; 2]);
    undo(&mut harness);

    // Ряд из меню подписи — всем целиком, хотя у первой привязки он такой и был.
    for title in ["Копировать", "Вставить вектор"] {
        harness.get_by_label("Поз.:").click_secondary();
        harness.run();
        press(&mut harness, Role::Button, title);
    }
    assert_eq!(places(&harness), [[1.0, 2.0, 3.0]; 2]);
    undo(&mut harness);
    harness.get_by_label("Поз.:").click_secondary();
    harness.run();
    press(&mut harness, Role::Button, "Вставить из буфера");
    harness.event(Event::Paste("7".to_owned()));
    harness.run();
    assert_eq!(places(&harness), [[7.0, 2.0, 3.0]; 2], "из буфера пришло одно число");

    // Направление у каждого вида своё.
    pick(&mut harness, "Направление оси", "-X");
    let turns: Vec<_> = pmx(&harness).joints.iter().map(|j| j.rotation.map(|a| a.to_degrees().round())).collect();
    assert_eq!(turns, [[0.0, 90.0, 0.0], [0.0, 180.0, 0.0]]);
    assert_eq!(shown(&harness, "Направление оси"), "-X");
    shot(&mut harness, "все-привязки");
}

#[test]
fn a_pasted_place_goes_to_every_chosen_bone_and_body() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("все-кости", |p| p.bones[1].position = [4.0, 8.0, 0.0]);
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    for (page, number) in [("Кости", "Кости: номер"), ("Каркасы", "Каркасы: номер")] {
        press(&mut harness, Role::Tab, page);
        enter(&mut harness, number, "0");
        command_key(&mut harness, Key::A);
        // Вставляется то же, что у первого уже стоит.
        for title in ["Копировать", "Вставить вектор"] {
            harness.get_by_label("Поз.:").click_secondary();
            harness.run();
            press(&mut harness, Role::Button, title);
        }
    }
    let p = pmx(&harness);
    assert_eq!((p.bones[0].position, p.bones[1].position), ([0.0; 3], [0.0; 3]));
    assert_eq!((p.rigid_bodies[0].position, p.rigid_bodies[1].position), ([0.0, 2.0, 0.0], [0.0, 2.0, 0.0]));
}

/// Два мягких тела на первом материале.
fn with_soft_bodies(p: &mut Pmx) {
    p.header.version = 2.1;
    let body = |name: &str, material| SoftBody { name: name.into(), material, ..pmx_doc::softbody::fresh() };
    p.soft_bodies = vec![body("м", 0), body("н", 0)];
}

#[test]
fn anchors_and_pins_go_to_every_chosen_soft_body() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("анкеры-всем", with_soft_bodies);
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    press(&mut harness, Role::Tab, "Мягкие тела");
    enter(&mut harness, "Мягкие тела: номер", "0");
    command_key(&mut harness, Key::A);
    let anchors = |h: &Harness<'_, App>| {
        let of = |b: &SoftBody| b.anchors.iter().map(|a| (a.rigid_body, a.vertex)).collect::<Vec<_>>();
        pmx(h).soft_bodies.iter().map(of).collect::<Vec<_>>()
    };
    let pins = |h: &Harness<'_, App>| pmx(h).soft_bodies.iter().map(|b| b.pins.clone()).collect::<Vec<_>>();
    assert!(enabled(&harness, "Доб.") && enabled(&harness, "Обн.") && enabled(&harness, "Сброс") && enabled(&harness, "Добавить"));
    assert_eq!(shown(&harness, "Каркас анкера"), "");
    fill(&mut harness, "Вершина анкера", "1");
    press(&mut harness, Role::Button, "Доб.");
    pick(&mut harness, "Каркас анкера", "-");
    press(&mut harness, Role::Button, "Доб.");
    assert_eq!(anchors(&harness), [vec![], vec![]], "тело не выбрано");
    pick(&mut harness, "Каркас анкера", "1 : тело головы");
    for _ in 0..2 {
        press(&mut harness, Role::Button, "Доб.");
    }
    assert_eq!(anchors(&harness), [[(1, 1)]; 2], "повтор не добавляется");
    shot(&mut harness, "анкеры-всем");

    // Номера закреплённых: по порядку, без повторов и без вершины анкера.
    harness.get_by_role_and_label(Role::TextInput, "Закреплённые вершины").focus();
    harness.run();
    harness.get_by_role_and_label(Role::TextInput, "Закреплённые вершины").type_text("3, 2,1,2,999,-4");
    harness.run();
    assert_eq!(pins(&harness), [Vec::<u32>::new(), Vec::new()], "ждёт Enter");
    harness.key_press(Key::Enter);
    harness.run();
    assert_eq!(pins(&harness), [[2, 3]; 2]);
    press(&mut harness, Role::Button, "Сброс");
    assert_eq!(pins(&harness), [Vec::<u32>::new(), Vec::new()]);
}

#[test]
fn presets_and_reset_set_the_whole_config_of_every_soft_body() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("шаблоны-всем", |p| {
        with_soft_bodies(p);
        // У первого значения шаблона уже стоят, а у второго всё другое.
        (p.soft_bodies[0].dg, p.soft_bodies[0].lf) = (0.0003, 0.004);
        let other = &mut p.soft_bodies[1];
        (other.flags, other.aero_model, other.dp, other.total_mass) = (SoftBodyFlags::CLUSTER, 3, 0.7, 5.0);
    });
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    press(&mut harness, Role::Tab, "Мягкие тела");
    enter(&mut harness, "Мягкие тела: номер", "0");
    press(&mut harness, Role::Button, "Ещё ↓");
    command_key(&mut harness, Key::A);
    let config = |h: &Harness<'_, App>, i: usize| {
        let b = &pmx(h).soft_bodies[i];
        (b.flags, b.aero_model, b.dg, b.lf, b.dp, b.total_mass)
    };
    // Меню шаблонов — у подписи; копируется одна строка файла шаблонов.
    harness.get_by_label("Шаблоны:").click_secondary();
    harness.run();
    harness.get_by_role_and_label(Role::Button, "Копировать").click();
    harness.step();
    let copied = harness.output().platform_output.commands.iter().find_map(|command| match command {
        eframe::egui::OutputCommand::CopyText(text) => Some(text.clone()),
        _ => None,
    });
    assert_eq!(copied, Some(pmx_doc::softbody::template(&pmx(&harness).soft_bodies[0])));
    harness.run();
    assert_eq!(shown(&harness, "Шаблон мягкого тела"), "");
    pick(&mut harness, "Шаблон мягкого тела", "Ткань : Падение");
    assert_eq!(config(&harness, 0), (SoftBodyFlags::B_LINK, 1, 0.0003, 0.004, 0.0, 1.0));
    assert_eq!(config(&harness, 1), (SoftBodyFlags::B_LINK, 1, 0.0003, 0.004, 0.0, 5.0));
    shot(&mut harness, "шаблоны-всем");
    // Кнопок «Сброс» две: у закреплённых вершин и у настроек.
    let lowest = harness.get_all_by_role_and_label(Role::Button, "Сброс").max_by(|a, b| a.rect().top().total_cmp(&b.rect().top()));
    lowest.unwrap().click();
    harness.run();
    let usual = SoftBodyFlags::B_LINK | SoftBodyFlags::LINK_CROSS;
    assert_eq!(config(&harness, 0), (usual, 0, 0.0, 0.0, 0.0, 1.0));
    assert_eq!(config(&harness, 1), (usual, 0, 0.0, 0.0, 0.0, 5.0));
    press(&mut harness, Role::Button, "↑Закрыть");
    harness.get_by_role_and_label(Role::Button, "↓Ещё");
}

#[test]
fn an_anchor_is_shown_in_the_view_only_with_its_kind_on() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("анкер-в-виде", |p| {
        with_soft_bodies(p);
        p.soft_bodies[0].anchors = vec![SoftBodyAnchor { rigid_body: 1, vertex: 2, near: false }];
    });
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    press(&mut harness, Role::Tab, "Мягкие тела");
    enter(&mut harness, "Мягкие тела: номер", "0");
    for (on, wanted) in [(false, vec![]), (true, vec![2])] {
        for kind in ["Работать с вершинами", "Работать с телами"] {
            if harness.state().is_command_on(kind) != on {
                run(&mut harness, kind);
            }
        }
        row(&mut harness, "0 : тело головы - 2", false);
        assert_eq!(harness.state().selected_vertices(), wanted);
        assert_eq!(harness.state().selected_all(List::Bodies).len(), usize::from(on));
    }
}

#[test]
fn the_material_of_a_soft_body_goes_to_every_chosen_one() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("материал-всем", with_soft_bodies);
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    press(&mut harness, Role::Tab, "Мягкие тела");
    enter(&mut harness, "Мягкие тела: номер", "0");
    command_key(&mut harness, Key::A);
    pick(&mut harness, "Материал мягкого тела", "-");
    assert!(pmx(&harness).soft_bodies.iter().all(|b| b.material == -1));
}

/// Морф материалов с тремя разными строками, у каждой `diffuse[0]` своё.
fn tints(p: &mut Pmx) {
    p.morphs = vec![morph("блеск", MorphOffsets::Material(Vec::new()))];
    for _ in 0..3 {
        pmx_doc::ops::classic::add_offset(p, 0);
    }
    let MorphOffsets::Material(rows) = &mut p.morphs[0].offsets else { unreachable!() };
    for (n, row) in rows.iter_mut().enumerate() {
        (row.material, row.op, row.diffuse[0]) = (n as i32 - 1, MaterialOp::Add, 0.25 * n as f32);
    }
}

fn offset_rows(harness: &Harness<'_, App>) -> Vec<(i32, MaterialOp, f32, f32)> {
    let MorphOffsets::Material(rows) = &pmx(harness).morphs[0].offsets else { unreachable!() };
    rows.iter().map(|r| (r.material, r.op, r.diffuse[0], r.toon[3])).collect()
}

#[test]
fn several_material_offsets_are_edited_from_a_clean_sheet() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("материал-морфа", tints);
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    press(&mut harness, Role::Tab, "Морф");
    enter(&mut harness, "Морф: номер", "0");
    // Одна строка: окно показывает её числа, «Сброс» их возвращает.
    enter(&mut harness, "Смещения: номер", "2");
    press(&mut harness, Role::Button, "Изм.");
    assert_eq!(value(&harness, "Рассеян: X"), "0.5");
    press(&mut harness, Role::Button, "-> 0 <-");
    press(&mut harness, Role::Button, "Сброс");
    press(&mut harness, Role::Button, "OK");
    let before = offset_rows(&harness);
    assert_eq!(before[2], (1, MaterialOp::Add, 0.5, 1.0));
    // Две: обычные числа вместо чужих, и «OK» пишет их все.
    row(&mut harness, "1 : 0 | [Добав] ткань", false);
    row(&mut harness, "2 : 1 | [Добав] кожа", true);
    press(&mut harness, Role::Button, "Изм.");
    assert!(harness.query_by_label_contains("- несколько строк").is_some());
    shot(&mut harness, "материал-морфа-несколько");
    assert_eq!(value(&harness, "Рассеян: X"), "1");
    press(&mut harness, Role::Button, "OK");
    let usual = |material| (material, MaterialOp::Multiply, 1.0, 1.0);
    assert_eq!(offset_rows(&harness), [before[0], usual(0), usual(1)]);
}

#[test]
fn joined_morphs_leave_nothing_chosen_and_say_nothing() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("объединить-морфы", |p| p.morphs = ["а", "б", "в"].map(|n| morph(n, group(&[]))).to_vec());
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    press(&mut harness, Role::Tab, "Морф");
    enter(&mut harness, "Морф: номер", "0");
    command_key(&mut harness, Key::A);
    run(&mut harness, "Объединить, складывая");
    assert_eq!(morph_names(&harness), ["а"]);
    assert!(harness.state().selected_all(List::Morphs).is_empty());
    assert!(harness.query_by_label_contains("Присоединено").is_none());
}

#[test]
fn only_the_first_copied_offset_stays_chosen() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("копии-смещений", tints);
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    press(&mut harness, Role::Tab, "Морф");
    enter(&mut harness, "Морф: номер", "0");
    row(&mut harness, "1 : 0 | [Добав] ткань", false);
    row(&mut harness, "2 : 1 | [Добав] кожа", true);
    menu(&mut harness, "2 : 1 | [Добав] кожа");
    press(&mut harness, Role::Button, "Дублировать");
    assert_eq!(offset_rows(&harness).iter().map(|r| r.0).collect::<Vec<_>>(), [-1, 0, 0, 1, 1]);
    assert_eq!(value(&harness, "Смещения: номер"), "1");
    // Правая кнопка в этом списке выбирает одну строку под указателем.
    row(&mut harness, "2 : 0 | [Добав] ткань", true);
    menu(&mut harness, "4 : 1 | [Добав] кожа");
    assert_eq!(value(&harness, "Смещения: номер"), "4");
}

#[test]
fn the_right_button_keeps_the_chosen_links_and_anchors() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("правая-кнопка", |p| {
        with_ik(p, &[0, 1, 2]);
        with_soft_bodies(p);
        p.soft_bodies[0].anchors = [0, 1].map(|vertex| SoftBodyAnchor { rigid_body: 1, vertex, near: false }).to_vec();
    });
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    row(&mut harness, "4 : цепь", false);
    row(&mut harness, "0 : 0 | центр", false);
    menu(&mut harness, "2 : 2 | рука");
    press(&mut harness, Role::Button, "Удалить");
    assert_eq!(pmx(&harness).bones[4].ik.links.iter().map(|l| l.bone).collect::<Vec<_>>(), [1, 2]);

    press(&mut harness, Role::Tab, "Мягкие тела");
    enter(&mut harness, "Мягкие тела: номер", "0");
    row(&mut harness, "0 : тело головы - 0", false);
    menu(&mut harness, "1 : тело головы - 1");
    press(&mut harness, Role::Button, "Удалить");
    assert_eq!(pmx(&harness).soft_bodies[0].anchors.iter().map(|a| a.vertex).collect::<Vec<_>>(), [1]);
}

#[test]
fn the_help_about_joints_is_seen_whenever_the_window_is_tall() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("справка-привязок");
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    press(&mut harness, Role::Tab, "Привязки");
    harness.get_by_label("Виды привязок");
    press(&mut harness, Role::Button, "Помощь ↓");
    harness.get_by_role_and_label(Role::Button, "Помощь ↓");
    harness.get_by_label("Виды привязок");
    shot(&mut harness, "справка-привязок");
}

#[test]
fn the_bone_type_window_opens_at_the_pointer_and_leaves_one_bone() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("тип-у-мыши", |p| with_ik(p, &[]));
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    for (from, to) in [("1 : голова", "2 : рука"), ("2 : рука", "3 : кисть")] {
        row(&mut harness, from, false);
        row(&mut harness, to, true);
        menu(&mut harness, to);
        let place = harness.get_by_label("Тип…").rect().center();
        press(&mut harness, Role::Button, "Тип…");
        let corner = harness.get_by_role_and_label(Role::ComboBox, "Тип кости").rect().min;
        let way = corner - place;
        assert!((0.0..40.0).contains(&way.x) && (0.0..60.0).contains(&way.y), "{way}");
        shot(&mut harness, "тип-у-мыши");
        press(&mut harness, Role::ComboBox, "Тип кости");
        harness.get_all_by_label("Скрытая").last().unwrap().click();
        harness.run();
        press(&mut harness, Role::Button, "OK");
    }
    let hidden = |b: &Bone| !b.flags.contains(BoneFlags::VISIBLE);
    assert_eq!(pmx(&harness).bones.iter().map(hidden).collect::<Vec<_>>(), [false, true, true, true, false]);
    assert_eq!(harness.state().selected_all(List::Bones), [2]);
}
