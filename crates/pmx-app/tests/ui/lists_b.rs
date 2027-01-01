//! Прежний вид Sabi ведёт себя как PMX Editor: кости, морфы, рамки и физика.

use super::*;
use eframe::egui::Event;
use mmd_format::pmx::{
    BoneOffset, GroupOffset, IkLimit, IkLink, JointKind, MaterialOp, SoftBody, SoftBodyAnchor, SoftBodyFlags, UvOffset, VertexOffset,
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
    let fixture = Fixture::new("копии-костей-с-именем");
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
    // Отменённая кнопка оставляет выбранной только первую строку.
    command_key(&mut harness, Key::A);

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

/// Прячет ли маска вершины.
fn masked(harness: &Harness<'_, App>) -> Vec<bool> {
    harness.state().hidden().1.to_vec()
}

#[test]
fn a_soft_body_without_a_material_leaves_the_view_as_it_is() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("тело-без-материала", |p| {
        with_soft_bodies(p);
        p.soft_bodies[1].material = -1;
    });
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    press(&mut harness, Role::Tab, "Мягкие тела");
    enter(&mut harness, "Мягкие тела: номер", "1");
    press(&mut harness, Role::CheckBox, "Материал");
    assert_eq!(masked(&harness), [false; 4], "материала нет — видно всё, что и было");
    enter(&mut harness, "Мягкие тела: номер", "0");
    let only_first = [false, false, false, true];
    assert_eq!(masked(&harness), only_first);
    enter(&mut harness, "Мягкие тела: номер", "1");
    assert_eq!(masked(&harness), only_first);
    enter(&mut harness, "Мягкие тела: номер", "0");
    pick(&mut harness, "Материал мягкого тела", "-");
    assert_eq!(masked(&harness), only_first);
    press(&mut harness, Role::CheckBox, "Материал");
    assert_eq!(masked(&harness), [false; 4]);
    // Отметки материалов при этом остались.
    press(&mut harness, Role::CheckBox, "Материал");
    assert_eq!(masked(&harness), only_first);
}

/// Закрыта ли подпись: такие подписи серые и меню у них нет.
fn closed(harness: &Harness<'_, App>, caption: &str) -> Vec<bool> {
    harness.get_all_by_role_and_label(Role::Label, caption).map(|node| node.accesskit_node().is_disabled()).collect()
}

/// Открылось ли меню ряда чисел у подписи, которая `n`-я среди таких же. Меню остаётся открытым.
fn row_menu(harness: &mut Harness<'_, App>, caption: &str, n: usize) -> bool {
    let spot = harness.get_all_by_label(caption).nth(n).unwrap().rect().center();
    clicks(harness, spot, 1, Modifiers::NONE, eframe::egui::PointerButton::Secondary);
    harness.query_by_label("Вставить вектор").is_some()
}

#[test]
fn captions_of_an_offset_work_only_for_their_kind_of_morph() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("подписи-смещений", |p| {
        let bone = BoneOffset { bone: 1, translation: [1.0, 2.0, 3.0], rotation: [0.0, 0.0, 0.0, 1.0] };
        p.morphs = vec![
            morph("в", MorphOffsets::Vertex(vec![VertexOffset { vertex: 2, offset: [1.0, 2.0, 3.0] }])),
            morph("к", MorphOffsets::Bone(vec![bone])),
            morph("г", group(&[0])),
        ];
    });
    let mut harness = open(&fixture.path, "morphs");
    legacy(&mut harness);
    press(&mut harness, Role::Tab, "Морф");
    for (line, wanted) in [("0 : V | в", [false, true]), ("1 : B | к", [false, false]), ("2 : G | г", [true, true])] {
        row(&mut harness, line, false);
        shot(&mut harness, &format!("подписи-смещений-{}", &line[..1]));
        assert_eq!(closed(&harness, "X Y Z:"), wanted, "{line}");
        for (n, closed) in wanted.into_iter().enumerate() {
            assert_eq!(row_menu(&mut harness, "X Y Z:", n), !closed, "{line}, подпись {n}");
            harness.key_press(Key::Escape);
            harness.run();
        }
    }
}

#[test]
fn a_morph_without_offsets_keeps_the_fields_of_its_kind_open() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("морф-без-строк", |p| {
        let bone = |bone, x| BoneOffset { bone, translation: [x, 0.0, 0.0], rotation: [0.0, 0.0, 0.0, 1.0] };
        p.morphs.push(morph("к", MorphOffsets::Bone(vec![bone(1, 7.0), bone(0, 8.0)])));
        p.morphs.push(morph("м", MorphOffsets::Material(Vec::new())));
    });
    let mut harness = open(&fixture.path, "morphs");
    legacy(&mut harness);
    press(&mut harness, Role::Tab, "Морф");
    let open_field = |h: &Harness<'_, App>, field: &str| !h.get_by_role_and_label(Role::TextInput, field).accesskit_node().is_disabled();
    row(&mut harness, "0 : V | улыбка", false);
    assert_eq!(value(&harness, "Цель смещения"), "-1");
    assert!(open_field(&harness, "Цель смещения") && open_field(&harness, "Смещение Z"));
    assert!(!open_field(&harness, "Смещение W") && !open_field(&harness, "Поворот X") && !open_field(&harness, "Воздействие"));
    enter(&mut harness, "Смещение X", "5");
    enter(&mut harness, "Цель смещения", "1");
    assert!(pmx(&harness).morphs[0].offsets.is_empty() && !is_dirty(&harness));
    shot(&mut harness, "пустой-морф");
    row(&mut harness, "2 : M | м", false);
    assert!(enabled(&harness, "Изм.") && !open_field(&harness, "Смещение X"));

    // У нескольких выбранных видны числа первой строки первого морфа, но поля закрыты.
    row(&mut harness, "1 : B | к", false);
    row(&mut harness, "1 : 0 | центр", false);
    assert_eq!(value(&harness, "Смещение X"), "8");
    row(&mut harness, "2 : M | м", true);
    shot(&mut harness, "несколько-морфов");
    assert_eq!((value(&harness, "Цель смещения"), value(&harness, "Смещение X")), ("1".into(), "7".into()));
    assert!(!open_field(&harness, "Цель смещения") && !open_field(&harness, "Смещение X"));
}

#[test]
fn limits_of_a_joint_are_closed_as_in_the_old_editor() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("пределы-видов", |p| {
        p.header.version = 2.1;
        let joint = |kind| Joint { name: "п".into(), kind, ..Joint::default() };
        p.joints = [JointKind::PointToPoint, JointKind::ConeTwist, JointKind::Slider, JointKind::Hinge].map(joint).to_vec();
    });
    let mut harness = open(&fixture.path, "joints");
    legacy(&mut harness);
    press(&mut harness, Role::Tab, "Привязки");
    for (n, wanted) in [[true, true], [false, false], [false, false], [true, false]].into_iter().enumerate() {
        enter(&mut harness, "Привязки: номер", &n.to_string());
        shot(&mut harness, &format!("пределы-{n}"));
        for letter in ["x", "y", "z"] {
            assert_eq!(closed(&harness, letter), wanted, "привязка {n}, {letter}");
            for (row, closed) in wanted.into_iter().enumerate() {
                assert_eq!(row_menu(&mut harness, letter, row), !closed, "привязка {n}, {letter}, ряд {row}");
                harness.key_press(Key::Escape);
                harness.run();
            }
        }
    }
}

#[test]
fn closed_numbers_of_a_bone_can_be_copied_but_not_replaced() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("закрытые-числа", |p| {
        p.bones[1].flags |= BoneFlags::FIXED_AXIS;
        p.bones[1].fixed_axis = [0.0, 1.0, 0.0];
    });
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    row(&mut harness, "1 : голова", false);
    press(&mut harness, Role::RadioButton, "Кость:");
    press(&mut harness, Role::Button, "Лимит:");
    let before = pmx(&harness).bones[1].clone();
    assert!(before.flags.contains(BoneFlags::TAIL_IS_BONE) && !before.flags.contains(BoneFlags::FIXED_AXIS));
    for caption in ["Поз.:", "Смещ.:", "Лимит:"] {
        assert!(row_menu(&mut harness, caption, 0), "{caption}");
        press(&mut harness, Role::Button, "Копировать");
        if caption != "Поз.:" {
            continue;
        }
        for closed in ["Смещ.:", "Лимит:"] {
            for title in ["Вставить вектор", "Вставить из буфера"] {
                assert!(row_menu(&mut harness, closed, 0));
                press(&mut harness, Role::Button, title);
                harness.event(Event::Paste("4,5,6".to_owned()));
                harness.run();
            }
        }
        let now = &pmx(&harness).bones[1];
        assert_eq!((now.tail_offset, now.fixed_axis, now.flags), (before.tail_offset, before.fixed_axis, before.flags));
    }
    // Последней скопирована ось.
    row_menu(&mut harness, "Поз.:", 0);
    press(&mut harness, Role::Button, "Вставить вектор");
    assert_eq!(pmx(&harness).bones[1].position, [0.0, 1.0, 0.0]);
}

/// Открыть меню на пустом месте списка, под строкой `last`.
fn bare_menu(harness: &mut Harness<'_, App>, last: &str) {
    let spot = harness.get_by_role_and_label(Role::ListBoxOption, last).rect().center() + eframe::egui::vec2(0.0, 30.0);
    clicks(harness, spot, 1, Modifiers::NONE, eframe::egui::PointerButton::Secondary);
}

#[test]
fn menus_open_below_the_rows_of_a_list() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("меню-пустого-места", |p| {
        with_ik(p, &[1]);
        with_soft_bodies(p);
    });
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    let close = |h: &mut Harness<'_, App>| {
        h.key_press(Key::Escape);
        h.run();
    };
    for (tab, last, list, title) in [
        ("Каркасы", "1 : G1 | тело головы  - [ голова ]", List::Bodies, "Имя из связанной кости"),
        ("Привязки", "0 : шея | тело центра -> тело головы", List::Joints, "Имя из названия тела Б"),
    ] {
        press(&mut harness, Role::Tab, tab);
        bare_menu(&mut harness, last);
        shot(&mut harness, "меню-пустого-места");
        assert!(enabled(&harness, title) && !enabled(&harness, "Удалить"), "{tab}");
        press(&mut harness, Role::Button, title);
        assert!(harness.state().selected_all(list).is_empty() && !is_dirty(&harness));
    }
    press(&mut harness, Role::Tab, "Кости");
    bare_menu(&mut harness, "4 : цепь");
    assert!(!enabled(&harness, "Копировать номер") && enabled(&harness, "Выбрать всё"));
    close(&mut harness);
    // Кость не выбрана, а меню у списка звеньев есть.
    let links = harness.get_by_role_and_label(Role::Button, "→0").rect().left_center() - eframe::egui::vec2(120.0, 0.0);
    clicks(&mut harness, links, 1, Modifiers::NONE, eframe::egui::PointerButton::Secondary);
    assert!(!enabled(&harness, "Добавить из индекса") && enabled(&harness, "Выбрать всё"));
    press(&mut harness, Role::Button, "Выбрать всё");

    // Без выбора вопроса о копии материала нет.
    press(&mut harness, Role::Tab, "Материалы");
    bare_menu(&mut harness, "1 : кожа");
    press(&mut harness, Role::Button, "Дублировать");
    press(&mut harness, Role::Button, "Всё");
    assert!(harness.query_by_label_contains("Дублировать выбранные части").is_none());
    assert_eq!(pmx(&harness).materials.len(), 2);

    // В пустом списке смещений меню тоже есть.
    press(&mut harness, Role::Tab, "Морф");
    row(&mut harness, "0 : V | улыбка", false);
    let list = harness.get_by_role_and_label(Role::Button, "Смещения: В начало").rect().center_top() - eframe::egui::vec2(0.0, 40.0);
    clicks(&mut harness, list, 1, Modifiers::NONE, eframe::egui::PointerButton::Secondary);
    assert!(enabled(&harness, "Дублировать") && enabled(&harness, "Копировать номер") && !enabled(&harness, "Удалить"));
    press(&mut harness, Role::Button, "Дублировать");
    assert!(!is_dirty(&harness));
    clicks(&mut harness, list, 1, Modifiers::NONE, eframe::egui::PointerButton::Secondary);
    press(&mut harness, Role::Button, "Создать");
    assert_eq!(pmx(&harness).morphs[0].offsets.len(), 1);

    press(&mut harness, Role::Tab, "Контроллеры");
    row(&mut harness, "0 : [Root]", false);
    bare_menu(&mut harness, "0 : B0 | центр");
    assert!(enabled(&harness, "Копировать номер") && !enabled(&harness, "Удалить"));
}

/// Нажать на строке и вести мышь до точки; кнопка остаётся нажатой.
fn lead(harness: &mut Harness<'_, App>, from: &str, to: eframe::egui::Pos2, keys: Modifiers) {
    let from = harness.get_by_role_and_label(Role::ListBoxOption, from).rect().center();
    harness.hover_at(from);
    harness.run();
    let button = eframe::egui::PointerButton::Primary;
    harness.event(Event::ModifiersChanged(keys));
    harness.event(Event::PointerButton { pos: from, button, pressed: true, modifiers: keys });
    harness.run();
    for step in 1..=4 {
        harness.event(Event::PointerMoved(from + (to - from) * (step as f32 / 4.0)));
        harness.run();
    }
}

fn release(harness: &mut Harness<'_, App>, at: eframe::egui::Pos2, keys: Modifiers) {
    let button = eframe::egui::PointerButton::Primary;
    harness.event(Event::PointerButton { pos: at, button, pressed: false, modifiers: keys });
    harness.event(Event::ModifiersChanged(Modifiers::NONE));
    harness.run();
}

/// Провести мышью от строки до строки.
fn sweep(harness: &mut Harness<'_, App>, from: &str, to: &str, keys: Modifiers) {
    let to = harness.get_by_role_and_label(Role::ListBoxOption, to).rect().center();
    lead(harness, from, to, keys);
    release(harness, to, keys);
}

#[test]
fn rows_are_chosen_by_dragging_over_them() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("ведение", |p| {
        with_ik(p, &[3, 2, 1, 0]);
        p.morphs[0].offsets = MorphOffsets::Vertex([0, 1, 2].map(|vertex| VertexOffset { vertex, offset: [0.0; 3] }).to_vec());
    });
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    let bones = |h: &Harness<'_, App>| h.state().selected_all(List::Bones);
    // Пока кнопка нажата, строки только подсвечены.
    let last = harness.get_by_role_and_label(Role::ListBoxOption, "3 : кисть").rect().center();
    lead(&mut harness, "1 : голова", last, Modifiers::NONE);
    shot(&mut harness, "ведение");
    let node = harness.get_by_role_and_label(Role::ListBoxOption, "2 : рука").accesskit_node();
    assert_eq!(node.toggled(), Some(eframe::egui::accesskit::Toggled::True));
    assert_eq!(bones(&harness), Vec::<usize>::new());
    release(&mut harness, last, Modifiers::NONE);
    assert_eq!(bones(&harness), [1, 2, 3]);
    sweep(&mut harness, "4 : цепь", "3 : кисть", Modifiers::NONE);
    assert_eq!(bones(&harness), [3, 4]);
    // С Ctrl пройденное добавляется, а от выбранной строки — снимается.
    sweep(&mut harness, "0 : центр", "1 : голова", Modifiers::COMMAND);
    assert_eq!(bones(&harness), [0, 1, 3, 4]);
    sweep(&mut harness, "1 : голова", "3 : кисть", Modifiers::COMMAND);
    assert_eq!(bones(&harness), [0, 4]);
    row(&mut harness, "1 : голова", false);
    sweep(&mut harness, "2 : рука", "3 : кисть", Modifiers::SHIFT);
    assert_eq!(bones(&harness), [1, 2, 3], "с Shift — от прежней строки");

    row(&mut harness, "4 : цепь", false);
    sweep(&mut harness, "1 : 2 | рука", "2 : 1 | голова", Modifiers::NONE);
    harness.key_press(Key::Delete);
    harness.run();
    assert_eq!(pmx(&harness).bones[4].ik.links.iter().map(|l| l.bone).collect::<Vec<_>>(), [3, 0]);

    // В списках вершин и смещений выбор переходит на строку под указателем, и сразу.
    press(&mut harness, Role::Tab, "Вершины");
    let last = harness.get_by_role_and_label(Role::ListBoxOption, "2 : (5, 10, 0)").rect().center();
    lead(&mut harness, "0 : (-5, 0, 0)", last, Modifiers::NONE);
    assert_eq!(harness.state().selected_vertices(), [2]);
    release(&mut harness, last, Modifiers::NONE);
    assert_eq!(harness.state().selected_vertices(), [2]);
    sweep(&mut harness, "1 : (-5, 10, 0)", "0 : (-5, 0, 0)", Modifiers::SHIFT);
    assert_eq!(harness.state().selected_vertices(), [0, 1, 2]);
    press(&mut harness, Role::Tab, "Морф");
    row(&mut harness, "0 : V | улыбка", false);
    sweep(&mut harness, "0 : 0 (0, 0, 0)", "2 : 2 (0, 0, 0)", Modifiers::NONE);
    assert_eq!(value(&harness, "Смещения: номер"), "2");
}

#[test]
fn a_list_scrolls_while_rows_are_dragged_past_its_edge() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("ведение-за-край", |p| {
        p.bones.extend((2..200).map(|i| Bone { name: format!("к{i}"), ..Bone::default() }));
    });
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    let below = harness.get_by_role_and_label(Role::Button, "Кости: В начало").rect().center();
    lead(&mut harness, "1 : голова", below, Modifiers::NONE);
    for _ in 0..40 {
        harness.step();
    }
    release(&mut harness, below, Modifiers::NONE);
    let chosen = harness.state().selected_all(List::Bones);
    assert_eq!(chosen[0], 1);
    assert!(chosen.len() > 40 && chosen.windows(2).all(|w| w[1] == w[0] + 1), "{}", chosen.len());
    let last = *chosen.last().unwrap();
    harness.get_by_role_and_label(Role::ListBoxOption, &format!("{last} : к{last}"));
}

#[test]
fn the_offset_menu_works_on_the_first_of_several_morphs() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("смещения-нескольких", |p| {
        p.morphs = vec![morph("а", group(&[2, 1])), morph("б", group(&[0])), morph("в", group(&[]))];
    });
    let mut harness = open(&fixture.path, "morphs");
    legacy(&mut harness);
    press(&mut harness, Role::Tab, "Морф");
    row(&mut harness, "0 : G | а", false);
    row(&mut harness, "1 : G | б", true);
    shot(&mut harness, "смещения-нескольких");
    let targets = |h: &Harness<'_, App>| {
        let all = pmx(h).morphs.iter().map(|m| match &m.offsets {
            MorphOffsets::Group(rows) => rows.iter().map(|o| o.morph).collect(),
            _ => Vec::new(),
        });
        all.collect::<Vec<_>>()
    };
    menu(&mut harness, "1 : 1 | G | б [ 1 ]");
    press(&mut harness, Role::Button, "Удалить");
    assert_eq!(targets(&harness), [vec![2], vec![0], vec![]]);
    row(&mut harness, "0 : 2 | G | в [ 1 ]", false);
    command_key(&mut harness, Key::D);
    assert_eq!(targets(&harness), [vec![2, 2], vec![0], vec![]]);
}

#[test]
fn links_are_closed_while_several_bones_are_chosen() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("звенья-нескольких", |p| with_ik(p, &[3, 2]));
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    row(&mut harness, "4 : цепь", false);
    row(&mut harness, "0 : 3 | кисть", false);
    let shut = |h: &Harness<'_, App>| h.get_by_role_and_label(Role::ListBoxOption, "0 : 3 | кисть").accesskit_node().is_disabled();
    assert!(!shut(&harness));
    // Поля показывают верхнюю из выбранных костей, поэтому к цепи добавляется кость ниже неё.
    press(&mut harness, Role::Button, "Кости: Добавить");
    row(&mut harness, "4 : цепь", false);
    row(&mut harness, "5 : Новая кость1", true);
    assert!(shut(&harness));
    shot(&mut harness, "звенья-нескольких");
    let spot = harness.get_by_role_and_label(Role::ListBoxOption, "0 : 3 | кисть").rect().center();
    clicks(&mut harness, spot, 1, Modifiers::NONE, eframe::egui::PointerButton::Secondary);
    assert!(harness.query_by_label("Добавить из индекса").is_none(), "меню закрыто");
    clicks(&mut harness, spot, 2, Modifiers::NONE, eframe::egui::PointerButton::Primary);
    assert_eq!(harness.state().selected_all(List::Bones), [4, 5], "к кости звена не перешли");
    assert_eq!(pmx(&harness).bones[4].ik.links.len(), 2);
}

/// Точки снимка на месте `[x, y, ширина, высота]` страницы. Её начало видно по полю `field`, которое стоит в `from`.
fn pixels(harness: &mut Harness<'_, App>, (field, from): (&str, [f32; 2]), [x, y, w, h]: [f32; 4]) -> Vec<[u8; 3]> {
    let page = harness.get_by_role_and_label(Role::TextInput, field).rect().min - eframe::egui::Vec2::from(from);
    let image = harness.render().unwrap();
    let (left, top) = ((page.x + x).round() as u32, (page.y + y).round() as u32);
    let spots = (0..h as u32).flat_map(|dy| (0..w as u32).map(move |dx| (left + dx, top + dy)));
    spots.map(|(x, y)| image.get_pixel(x, y).0).map(|[r, g, b, _]| [r, g, b]).collect()
}

/// Чёрная ли надпись на этом месте: серая так темна не бывает.
fn black(harness: &mut Harness<'_, App>, origin: (&str, [f32; 2]), at: [f32; 4]) -> bool {
    pixels(harness, origin, at).iter().any(|p| p[1] < 70)
}

/// Поле имени на большинстве страниц.
const NAME: (&str, [f32; 2]) = ("Имя", [237.0, 14.0]);

#[test]
fn titles_of_closed_boxes_are_grey() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("серые-рамки", |p| {
        p.header.version = 2.1;
        with_ik(p, &[1]);
        p.morphs = vec![morph("а", group(&[1])), morph("б", group(&[0]))];
        let joint = |kind| Joint { name: "п".into(), kind, ..Joint::default() };
        p.joints = [JointKind::SixDof, JointKind::PointToPoint, JointKind::Hinge].map(joint).to_vec();
    });
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    let ik = [419.0, 66.0, 40.0, 13.0];
    for (line, wanted) in [("4 : цепь", true), ("1 : голова", false)] {
        row(&mut harness, line, false);
        shot(&mut harness, &format!("рамка-ик-{wanted}"));
        assert_eq!(black(&mut harness, NAME, ik), wanted, "{line}");
    }

    press(&mut harness, Role::Tab, "Морф");
    let (offset, number) = ([398.0, 133.0, 40.0, 13.0], [180.0, 80.0, 40.0, 13.0]);
    row(&mut harness, "0 : G | а", false);
    assert!(black(&mut harness, NAME, offset) && black(&mut harness, NAME, number));
    row(&mut harness, "1 : G | б", true);
    assert!(!black(&mut harness, NAME, offset));
    assert!(black(&mut harness, NAME, number), "подпись «Номер:» лежит вне рамки");

    press(&mut harness, Role::Tab, "Привязки");
    let (limits, springs) = ([195.0, 153.0, 40.0, 13.0], [195.0, 229.0, 40.0, 13.0]);
    assert!(black(&mut harness, NAME, limits) && black(&mut harness, NAME, springs), "ничего не выбрано");
    for (n, wanted) in [(true, false), (false, false), (true, true)].into_iter().enumerate() {
        enter(&mut harness, "Привязки: номер", &n.to_string());
        shot(&mut harness, &format!("рамки-привязки-{n}"));
        assert_eq!((black(&mut harness, NAME, limits), black(&mut harness, NAME, springs)), wanted, "привязка {n}");
    }
}

#[test]
fn the_count_of_frames_stands_beside_its_caption() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("всего-рамок");
    let mut harness = open(&fixture.path, "frames");
    legacy(&mut harness);
    press(&mut harness, Role::Tab, "Контроллеры");
    shot(&mut harness, "всего-рамок");
    let origin = ("Контроллеры: номер", [10.0, 32.0]);
    assert!(black(&mut harness, origin, [10.0, 15.0, 36.0, 13.0]), "подпись «Всего:»");
    assert!(!black(&mut harness, origin, [70.0, 37.0, 100.0, 12.0]), "рядом с полем номера пусто");
}

#[test]
fn tab_goes_through_the_points_of_sdef() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("обход-sdef", |p| {
        let [c, r0, r1] = [[0.0; 3]; 3];
        p.vertices[0].skinning = mmd_format::pmx::Skinning::Sdef { bones: [0, 1], weight: 0.5, c, r0, r1 };
    });
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    press(&mut harness, Role::Tab, "Вершины");
    enter(&mut harness, "Вершины: номер", "0");
    press(&mut harness, Role::CheckBox, "SDEF");
    harness.get_by_role_and_label(Role::TextInput, "SDEF C X").focus();
    harness.run();
    let here = |h: &Harness<'_, App>| {
        let found = h.query_all(egui_kittest::kittest::By::new().predicate(|n| n.is_focused())).next();
        found.and_then(|n| n.accesskit_node().label()).unwrap_or_default()
    };
    let mut passed = vec![here(&harness)];
    for _ in 0..9 {
        harness.key_press(Key::Tab);
        harness.run();
        passed.push(here(&harness));
    }
    let points = ["C", "R0", "R1"].into_iter().flat_map(|point| ["X", "Y", "Z"].map(|axis| format!("SDEF {point} {axis}")));
    assert_eq!(passed, points.chain(["SDEF".to_owned()]).collect::<Vec<_>>());
}

#[test]
fn kinds_of_a_body_are_underlined_with_their_colours() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("черты-тел");
    let mut harness = open(&fixture.path, "bodies");
    legacy(&mut harness);
    press(&mut harness, Role::Tab, "Каркасы");
    row(&mut harness, "0 : G1 | тело центра  - [ центр ]", false);
    shot(&mut harness, "черты-тел");
    let mut seen = Vec::new();
    for (x, w) in [(270.0, 60.0), (362.0, 55.0), (449.0, 120.0)] {
        let line = pixels(&mut harness, NAME, [x, 66.0, w, 2.0]);
        assert!(line.iter().all(|p| *p == line[0]), "черта сплошная");
        let around = [[x, 68.0, w, 2.0], [x, 48.0, w, 2.0]].map(|at| pixels(&mut harness, NAME, at));
        assert!(around.iter().flatten().all(|p| *p != line[0]), "вокруг — обычный фон");
        seen.push(line[0]);
    }
    seen.dedup();
    assert_eq!(seen.len(), 3);
}

#[test]
fn captions_of_a_joint_stay_from_the_last_one_shown() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("подписи-привязок", |p| {
        p.header.version = 2.1;
        let joint = |kind| Joint { name: "п".into(), kind, ..Joint::default() };
        p.joints = [JointKind::Spring6Dof, JointKind::ConeTwist].map(joint).to_vec();
    });
    let mut harness = open(&fixture.path, "joints");
    legacy(&mut harness);
    press(&mut harness, Role::Tab, "Привязки");
    let captions = |h: &Harness<'_, App>| {
        ["Движ.:", "Движ:", "Вращ:", "fc :", "MtA :"].map(|text| h.query_all_by_role_and_label(Role::Label, text).next().is_some())
    };
    assert_eq!(captions(&harness), [true, false, false, false, false]);
    shot(&mut harness, "привязки-до-выбора");
    enter(&mut harness, "Привязки: номер", "0");
    assert_eq!(captions(&harness), [false, true, true, false, false]);
    enter(&mut harness, "Привязки: номер", "1");
    assert_eq!(captions(&harness), [false, false, false, true, true]);
    let line = harness.get_all_by_role(Role::ListBoxOption).nth(1).unwrap().rect().center();
    clicks(&mut harness, line, 1, Modifiers::COMMAND, eframe::egui::PointerButton::Primary);
    assert_eq!(harness.state().selected(List::Joints), None);
    assert_eq!(captions(&harness), [false, false, false, true, true]);
}

/// Поле, его левый край на странице и ширина.
type Place = (Role, &'static str, f32, f32);

#[test]
fn fields_stand_where_the_old_editor_had_them() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("места-полей", with_soft_bodies);
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    // Левый край и ширина; поле имени стоит в 237, а у мягких тел — в 262.
    let pages: [(&str, &str, f32, &[Place]); 3] = [
        (
            "Кости",
            "1 : голова",
            237.0,
            &[(Role::TextInput, "Коэффициент", 372.0, 32.0), (Role::TextInput, "Порядок деформации", 518.0, 53.0)],
        ),
        (
            "Привязки",
            "",
            237.0,
            &[
                (Role::ComboBox, "Кость для привязки", 508.0, 108.0),
                (Role::Button, "← Позиция кости", 508.0, 109.0),
                (Role::Button, "← Сбросить", 510.0, 107.0),
                (Role::ComboBox, "Направление оси", 551.0, 75.0),
            ],
        ),
        ("Мягкие тела", "", 262.0, &[(Role::ComboBox, "Вид мягкого тела", 517.0, 91.0), (Role::CheckBox, "Материал", 500.0, 76.0)]),
    ];
    for (page, line, name, fields) in pages {
        press(&mut harness, Role::Tab, page);
        match line {
            "" => enter(&mut harness, &format!("{page}: номер"), "0"),
            line => row(&mut harness, line, false),
        }
        shot(&mut harness, &format!("места-{page}"));
        let left = harness.get_by_role_and_label(Role::TextInput, "Имя").rect().left() - name;
        for (role, label, x, w) in fields {
            let rect = harness.get_by_role_and_label(*role, label).rect();
            // У поля ввода виден только текст: слева и справа от него по три точки.
            let w = if *role == Role::TextInput { w - 6.0 } else { *w };
            assert!(
                (rect.left() - left - x).abs() < 1.5 && (rect.width() - w).abs() < 1.5,
                "{label}: {} {}",
                rect.left() - left,
                rect.width()
            );
        }
    }
}

#[test]
fn a_row_pasted_at_a_switch_gives_several_bones_only_the_switch() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("вставка-признака", |p| {
        p.bones[0].flags |= BoneFlags::FIXED_AXIS;
        p.bones[0].flags.set(BoneFlags::TAIL_IS_BONE, false);
        p.bones[0].position = [4.0, 5.0, 6.0];
        p.bones[1].flags |= BoneFlags::TAIL_IS_BONE;
        p.bones[1].flags.set(BoneFlags::FIXED_AXIS, false);
    });
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    row(&mut harness, "0 : центр", false);
    row_menu(&mut harness, "Поз.:", 0);
    press(&mut harness, Role::Button, "Копировать");
    row(&mut harness, "1 : голова", true);
    let before = pmx(&harness).bones.clone();
    for caption in ["Смещ.:", "Лимит:"] {
        assert!(row_menu(&mut harness, caption, 0));
        press(&mut harness, Role::Button, "Вставить вектор");
    }
    let now = &pmx(&harness).bones;
    for (bone, was) in now.iter().zip(&before) {
        assert_eq!((bone.tail_offset, bone.fixed_axis), (was.tail_offset, was.fixed_axis), "числа в модель не попали");
        assert!(bone.flags.contains(BoneFlags::FIXED_AXIS) && !bone.flags.contains(BoneFlags::TAIL_IS_BONE));
    }
    assert_eq!((value(&harness, "Смещение хвоста X"), value(&harness, "Ось Z")), ("4".into(), "6".into()), "а в полях видны");
    // Набранное в поле идёт в модель одно, без вставленных соседей.
    let tails = before.iter().map(|b| b.tail_offset).collect::<Vec<_>>();
    fill(&mut harness, "Смещение хвоста X", "9");
    let now = &pmx(&harness).bones;
    assert!(now.iter().zip(&tails).all(|(bone, was)| bone.tail_offset == [9.0, was[1], was[2]]));
    // У другого выбора поля снова свои, а одной кости числа вставляются как обычно.
    row(&mut harness, "0 : центр", false);
    assert_ne!(value(&harness, "Ось Z"), "6");
    row_menu(&mut harness, "Лимит:", 0);
    press(&mut harness, Role::Button, "Вставить вектор");
    assert_eq!(pmx(&harness).bones[0].fixed_axis, [4.0, 5.0, 6.0]);
}

#[test]
fn a_number_typed_over_itself_goes_to_every_chosen_row() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("то-же-число", |p| {
        with_soft_bodies(p);
        p.rigid_bodies.push(p.rigid_bodies[0].clone());
        p.rigid_bodies[2].name = "третье".into();
        for (body, mass) in p.rigid_bodies.iter_mut().zip([1.0, 5.0, 7.0]) {
            (body.mass, body.friction) = (mass, mass);
        }
        (p.soft_bodies[1].vcf, p.soft_bodies[1].total_mass) = (p.soft_bodies[0].vcf + 3.0, 9.0);
        p.soft_bodies[0].total_mass = 1.0;
        let rows = [1.0, 2.0].map(|x| VertexOffset { vertex: 0, offset: [x, x, x] });
        p.morphs[0].offsets = MorphOffsets::Vertex(rows.to_vec());
    });
    let mut harness = open(&fixture.path, "bodies");
    legacy(&mut harness);
    press(&mut harness, Role::Tab, "Каркасы");
    row(&mut harness, "0 : G1 | тело центра  - [ центр ]", false);
    row(&mut harness, "2 : G1 | третье  - [ центр ]", true);
    let masses = |h: &Harness<'_, App>| pmx(h).rigid_bodies.iter().map(|b| b.mass).collect::<Vec<_>>();
    // Просто побывали в поле: правки нет.
    harness.get_by_role_and_label(Role::TextInput, "Масса").focus();
    harness.run();
    harness.key_press(Key::Enter);
    harness.run();
    assert_eq!(masses(&harness), [1.0, 5.0, 7.0]);
    fill(&mut harness, "Масса", "1");
    assert_eq!(masses(&harness), [1.0, 5.0, 1.0]);
    assert_eq!(pmx(&harness).rigid_bodies[2].friction, 7.0, "остальные числа у каждого свои");
    undo(&mut harness);
    assert_eq!(masses(&harness), [1.0, 5.0, 7.0], "это обычный шаг истории");
    fill(&mut harness, "Имя", "тело центра");
    assert_eq!(pmx(&harness).rigid_bodies[2].name, "тело центра");

    press(&mut harness, Role::Tab, "Мягкие тела");
    enter(&mut harness, "Мягкие тела: номер", "0");
    command_key(&mut harness, Key::A);
    assert_eq!(harness.state().selected_all(List::SoftBodies), [0, 1]);
    fill(&mut harness, "Общая масса", "1");
    assert_eq!(pmx(&harness).soft_bodies[1].total_mass, 1.0);
    press(&mut harness, Role::Button, "Ещё ↓");
    let (same, other) = (pmx(&harness).soft_bodies[0].vcf, pmx(&harness).soft_bodies[1].vcf);
    fill(&mut harness, "VCF", &same.to_string());
    assert_eq!(pmx(&harness).soft_bodies[1].vcf, other, "число ждёт Enter");
    harness.key_press(Key::Enter);
    harness.run();
    assert_eq!(pmx(&harness).soft_bodies[1].vcf, same);

    press(&mut harness, Role::Tab, "Морф");
    enter(&mut harness, "Морф: номер", "0");
    row(&mut harness, "1 : 0 (2, 2, 2)", true);
    fill(&mut harness, "Смещение X", "1");
    let MorphOffsets::Vertex(rows) = &pmx(&harness).morphs[0].offsets else { panic!("вид сменился") };
    assert_eq!([rows[0].offset, rows[1].offset], [[1.0; 3], [1.0, 2.0, 2.0]]);
}

/// Края списка рамок и списка их состава.
fn frame_lists(harness: &Harness<'_, App>) -> [f32; 4] {
    let frames = harness.get_by_role_and_label(Role::ListBoxOption, "0 : [Root]").rect();
    let items = harness.get_by_role_and_label(Role::ListBoxOption, "0 : B0 | центр").rect();
    [frames.left(), frames.right(), items.left(), items.right()].map(f32::round)
}

#[test]
fn both_lists_of_the_frame_page_share_the_width() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("половины-рамок");
    let mut harness = open(&fixture.path, "frames");
    legacy(&mut harness);
    press(&mut harness, Role::Tab, "Контроллеры");
    row(&mut harness, "0 : [Root]", false);
    let usual = frame_lists(&harness);
    shot(&mut harness, "половины-рамок-0");
    let jump = harness.get_by_role_and_label(Role::TextInput, "Контроллеры: номер").rect().min;
    let page = jump - eframe::egui::vec2(10.0, 32.0);
    // Колонку с формой растягивают за её край.
    let edge = eframe::egui::pos2(page.x - 2.0 + 651.0, page.y + 400.0);
    drag(&mut harness, edge, edge + eframe::egui::vec2(200.0, 0.0));
    let wide = frame_lists(&harness);
    shot(&mut harness, "половины-рамок-1");
    assert!(wide[3] > usual[3] + 150.0, "{usual:?} {wide:?}");
    assert!(wide[1] < wide[2], "списки не перекрываются: {wide:?}");
    let grown = [wide[1] - usual[1], wide[3] - wide[2] - (usual[3] - usual[2])];
    assert!((grown[0] / (grown[0] + grown[1]) - 186.0 / 386.0).abs() < 0.02, "{grown:?}");

    // Границу ведут мышью; списки меняются, когда её отпустят.
    let border = eframe::egui::pos2(page.x + 186.0 + grown[0] + 2.0, page.y + 150.0);
    let to = border - eframe::egui::vec2(60.0, 0.0);
    harness.hover_at(border);
    harness.run();
    harness.drag_at(border);
    harness.run();
    harness.hover_at(to);
    harness.run();
    assert_eq!(frame_lists(&harness), wide);
    shot(&mut harness, "половины-рамок-2");
    harness.drop_at(to);
    harness.run();
    let moved = frame_lists(&harness);
    assert_eq!(moved, [wide[0], wide[1] - 60.0, wide[2] - 60.0, wide[3]]);
    // До самых краёв: половины остаются, хотя бы узкие.
    for (n, by) in [-2000.0, 2000.0].into_iter().enumerate() {
        let list = harness.get_by_role_and_label(Role::TextInput, "Состав рамки: номер").rect().left();
        let border = eframe::egui::pos2(list - 18.0, page.y + 150.0);
        drag(&mut harness, border, border + eframe::egui::vec2(by, 0.0));
        shot(&mut harness, &format!("половины-рамок-{}", n + 3));
        let list = harness.get_by_role_and_label(Role::TextInput, "Состав рамки: номер").rect().left();
        assert!((list - border.x).abs() > 50.0 && list > page.x, "граница сдвинулась: {list}");
    }
}

#[test]
fn limits_of_an_unchosen_link_are_empty_but_not_grey() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("звено-не-выбрано", |p| with_ik(p, &[3, 2]));
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    row(&mut harness, "4 : цепь", false);
    shot(&mut harness, "звено-не-выбрано");
    let shut = |h: &Harness<'_, App>| h.get_by_role_and_label(Role::TextInput, "Предел X от").accesskit_node().is_disabled();
    let caption = [417.0, 134.0, 30.0, 13.0];
    assert!(!shut(&harness) && enabled(&harness, "Лим. Угла") && enabled(&harness, "→0"));
    assert!(black(&mut harness, NAME, caption));
    assert_eq!(value(&harness, "Предел X от"), "");
    let before = pmx(&harness).clone();
    enter(&mut harness, "Предел X от", "5");
    press(&mut harness, Role::Button, "Лим. Угла");
    press(&mut harness, Role::Button, "→0");
    assert_eq!(*pmx(&harness), before, "введённое пропадает");
    // У обычной кости закрыта вся группа, у нескольких костей — звенья.
    row(&mut harness, "1 : голова", false);
    assert!(shut(&harness) && !enabled(&harness, "→0") && !black(&mut harness, NAME, caption));
    row(&mut harness, "4 : цепь", false);
    press(&mut harness, Role::Button, "Кости: Добавить");
    row(&mut harness, "4 : цепь", false);
    row(&mut harness, "5 : Новая кость1", true);
    assert!(shut(&harness));
}

#[test]
fn the_sdef_switch_opens_its_fields_for_any_vertex() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("поля-sdef", |p| {
        p.vertices[2].skinning = mmd_format::pmx::Skinning::Bdef2 { bones: [0, 1], weight: 0.5 };
    });
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    press(&mut harness, Role::Tab, "Вершины");
    enter(&mut harness, "Вершины: номер", "0");
    press(&mut harness, Role::CheckBox, "SDEF");
    let shut = |h: &Harness<'_, App>| h.get_by_role_and_label(Role::TextInput, "SDEF C X").accesskit_node().is_disabled();
    shot(&mut harness, "поля-sdef");
    assert!(!shut(&harness));
    enter(&mut harness, "SDEF C X", "3");
    assert_eq!(value(&harness, "SDEF C X"), "3");
    enter(&mut harness, "Вершины: номер", "1");
    assert!(!shut(&harness), "вершина того же вида");
    enter(&mut harness, "Вершины: номер", "2");
    assert!(shut(&harness), "вид другой");
    enter(&mut harness, "Вершины: номер", "0");
    assert!(shut(&harness), "снова другой");
    for _ in 0..2 {
        press(&mut harness, Role::CheckBox, "SDEF");
    }
    assert!(!shut(&harness));
    pick(&mut harness, "Вид привязки", "BDEF2");
    assert!(shut(&harness));
    pick(&mut harness, "Вид привязки", "SDEF");
    assert!(!shut(&harness));
    assert_eq!(value(&harness, "SDEF C X"), "3");
}

#[test]
fn nothing_is_chosen_among_offsets_after_pasting_numbers() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("вставка-смещений", |p| {
        p.morphs = vec![morph("а", group(&[1])), morph("б", group(&[])), morph("в", group(&[]))];
        let MorphOffsets::Group(rows) = &mut p.morphs[0].offsets else { unreachable!() };
        rows[0].ratio = 0.25;
    });
    let mut harness = open(&fixture.path, "morphs");
    legacy(&mut harness);
    press(&mut harness, Role::Tab, "Морф");
    row(&mut harness, "2 : G | в", false);
    command_key(&mut harness, Key::X);
    let ratios = |h: &Harness<'_, App>, n: usize| {
        let MorphOffsets::Group(rows) = &pmx(h).morphs[n].offsets else { unreachable!() };
        rows.iter().map(|o| (o.morph, o.ratio)).collect::<Vec<_>>()
    };
    row(&mut harness, "0 : G | а", false);
    assert_eq!(value(&harness, "Воздействие"), "0.25");
    menu(&mut harness, "0 : 1 | G | б [ 0.25 ]");
    press(&mut harness, Role::Button, "Вставить");
    harness.run();
    let pasted = ratios(&harness, 0);
    assert_eq!(pasted.iter().map(|r| r.0).collect::<Vec<_>>(), [1, 2]);
    shot(&mut harness, "вставка-смещений");
    assert_eq!((value(&harness, "Воздействие"), value(&harness, "Цель смещения")), ("0.25".into(), "1".into()), "прежние числа видны");
    enter(&mut harness, "Воздействие", "0.5");
    assert_eq!(ratios(&harness, 0), pasted, "правка никуда не пишется");
    row(&mut harness, &format!("1 : 2 | G | в [ {} ]", pasted[1].1), false);
    enter(&mut harness, "Воздействие", "0.5");
    assert_eq!(ratios(&harness, 0), [(1, 0.25), (2, 0.5)]);

    // В пустом морфе строка 0 тоже не выбирается сама, пока его не покажут снова.
    row(&mut harness, "1 : G | б", false);
    let spot = harness.get_by_role_and_label(Role::TextInput, "Смещения: номер").rect().center() + eframe::egui::vec2(20.0, 60.0);
    clicks(&mut harness, spot, 1, Modifiers::NONE, eframe::egui::PointerButton::Secondary);
    press(&mut harness, Role::Button, "Вставить");
    harness.run();
    let pasted = ratios(&harness, 1);
    assert_eq!(pasted.len(), 1);
    enter(&mut harness, "Воздействие", "0.5");
    assert_eq!(ratios(&harness, 1), pasted);
    row(&mut harness, "0 : G | а", false);
    row(&mut harness, "1 : G | б", false);
    enter(&mut harness, "Воздействие", "0.5");
    assert_eq!(ratios(&harness, 1), [(2, 0.5)]);
}

#[test]
fn several_frames_below_a_system_one_keep_the_up_item_black() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("поднять-рамки", |p| with_frames(p, &["а", "б"]));
    let mut harness = open(&fixture.path, "frames");
    legacy(&mut harness);
    press(&mut harness, Role::Tab, "Контроллеры");
    let first = frame_names(&harness);
    row(&mut harness, "2 : а", false);
    menu(&mut harness, "2 : а");
    assert!(!enabled(&harness, "Поднять"), "одна рамка");
    harness.key_press(Key::Escape);
    harness.run();
    row(&mut harness, "3 : б", true);
    menu(&mut harness, "3 : б");
    assert!(enabled(&harness, "Поднять"));
    press(&mut harness, Role::Button, "Поднять");
    assert_eq!(frame_names(&harness), first, "двигаться некуда");
    row(&mut harness, "1 : [表情]", true);
    menu(&mut harness, "3 : б");
    assert!(!enabled(&harness, "Поднять"), "среди выбранных системная");
}

/// Какие строки выбраны в списке открытой вкладки прежнего вида, по порядку.
fn chosen_rows(harness: &Harness<'_, App>) -> Vec<String> {
    let rows = harness.query_all(egui_kittest::kittest::By::new().role(Role::ListBoxOption));
    let rows = rows.filter(|n| n.accesskit_node().toggled() == Some(eframe::egui::accesskit::Toggled::True));
    rows.filter_map(|n| n.accesskit_node().label()).collect()
}

#[test]
fn undone_rows_join_the_choice() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("отмена-добавляет", |p| {
        for name in ["рука", "кисть"] {
            p.bones.push(Bone { name: name.into(), ..Bone::default() });
        }
    });
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    // Одна кость.
    row(&mut harness, "1 : голова", false);
    fill(&mut harness, "Позиция Y", "9");
    row(&mut harness, "3 : кисть", false);
    command_key(&mut harness, Key::Z);
    assert_eq!(chosen_rows(&harness), ["1 : голова", "3 : кисть"]);

    // Поле раздаёт число нескольким, и каждая кость — своя правка, даже если у неё число прежнее.
    row(&mut harness, "0 : центр", false);
    row(&mut harness, "2 : рука", true);
    fill(&mut harness, "Родитель", "1");
    row(&mut harness, "3 : кисть", false);
    command_key(&mut harness, Key::Z);
    assert_eq!(chosen_rows(&harness), ["0 : центр", "2 : рука", "3 : кисть"]);
    row(&mut harness, "3 : кисть", false);
    command_key(&mut harness, Key::Y);
    assert_eq!(chosen_rows(&harness), ["0 : центр", "2 : рука", "3 : кисть"]);

    // Переключатель тоже достаётся каждой.
    row(&mut harness, "0 : центр", false);
    row(&mut harness, "1 : голова", true);
    press(&mut harness, Role::Button, "За физ.");
    row(&mut harness, "3 : кисть", false);
    command_key(&mut harness, Key::Z);
    assert_eq!(chosen_rows(&harness), ["0 : центр", "1 : голова", "3 : кисть"]);
}

#[test]
fn an_undone_button_leaves_the_first_chosen_row() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("отмена-кнопки", |p| {
        let mut more = p.joints[0].clone();
        more.linear_upper = [3.0; 3];
        for name in ["второе", "третье"] {
            more.name = name.into();
            p.joints.push(more.clone());
        }
    });
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    press(&mut harness, Role::Tab, "Привязки");
    enter(&mut harness, "Привязки: номер", "1");
    command_key(&mut harness, Key::A);
    press(&mut harness, Role::Button, "Сбросить ↑");
    assert_eq!(pmx(&harness).joints[1].linear_upper, [0.0; 3]);
    assert_eq!(chosen_rows(&harness).len(), 3);
    command_key(&mut harness, Key::Z);
    assert_eq!(pmx(&harness).joints[1].linear_upper, [3.0; 3]);
    assert_eq!(chosen_rows(&harness).len(), 1, "список перечитан: осталась первая строка");
    assert_eq!(harness.state().selected_all(List::Joints), [0]);
}

#[test]
fn undone_frames_leave_the_last_one_alone() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("отмена-рамок", |p| with_frames(p, &["один", "два", "три"]));
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    press(&mut harness, Role::Tab, "Контроллеры");
    let count = pmx(&harness).display_frames.len();
    let label = |h: &Harness<'_, App>, n: usize| {
        let rows = h.query_all(egui_kittest::kittest::By::new().role(Role::ListBoxOption));
        rows.filter_map(|r| r.accesskit_node().label()).find(|l| l.starts_with(&format!("{n} "))).unwrap()
    };
    let [a, b, c] = [3, 2, 1].map(|back| label(&harness, count - back));
    row(&mut harness, &a, false);
    row(&mut harness, &b, true);
    fill(&mut harness, "Имя", "новая");
    row(&mut harness, &c, false);
    command_key(&mut harness, Key::Z);
    assert_eq!(harness.state().selected_all(List::Frames), [count - 2]);
}

#[test]
fn tab_goes_through_the_opened_settings_of_a_soft_body() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("обход-мягких", |p| {
        p.header.version = 2.1;
        pmx_doc::softbody::create(p, 0, pmx_doc::softbody::Preset::Cloth);
    });
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    press(&mut harness, Role::Tab, "Мягкие тела");
    enter(&mut harness, "Мягкие тела: номер", "0");
    press(&mut harness, Role::Button, "Ещё ↓");
    shot(&mut harness, "обход-мягких");

    // Поля с текстом держат фокус сами, а дорожка видна по тому, что слушается стрелок.
    let here = |h: &Harness<'_, App>| {
        let found = h.query_all(egui_kittest::kittest::By::new().predicate(|n| n.is_focused())).next();
        found.and_then(|n| n.accesskit_node().label()).unwrap_or_else(|| "-".to_owned())
    };
    let tab = |h: &mut Harness<'_, App>| {
        h.key_press(Key::Tab);
        h.run();
        here(h)
    };
    harness.get_by_role_and_label(Role::TextInput, "Длина связи").focus();
    harness.run();
    let sliders =
        ["VCF", "DP", "DG", "LF", "PR", "VC", "DF", "MT", "CHR", "KHR", "SHR", "AHR", "V_IT", "P_IT", "D_IT", "LST", "AST", "VST"];
    // Список «Aero» и дорожки фокуса не держат; кластеры закрыты, и Tab их пропускает.
    let mut wanted = vec!["-".to_owned(), "Пересечение ссылок".to_owned()];
    wanted.extend(sliders.iter().flat_map(|name| ["-".to_owned(), (*name).to_owned()]));
    wanted.extend(["Сброс", "Вкл. отраж"].map(str::to_owned));
    let passed: Vec<String> = wanted.iter().map(|_| tab(&mut harness)).collect();
    assert_eq!(passed, wanted);

    // Стрелки на дорожке двигают её на одно деление, PageDown — на пять.
    let before = pmx(&harness).soft_bodies[0].clone();
    harness.get_by_role_and_label(Role::TextInput, "AHR").focus();
    harness.run();
    assert_eq!(tab(&mut harness), "-");
    for key in [Key::ArrowRight, Key::ArrowRight, Key::ArrowLeft, Key::PageDown] {
        harness.key_press(key);
        harness.run();
    }
    let after = &pmx(&harness).soft_bodies[0];
    assert_eq!((after.v_it, after.ahr), ((before.v_it + 1).clamp(0, 10).saturating_add(5).min(10), before.ahr));

    // С открытыми кластерами обходятся и они; панель начинается сразу после кнопки «Ещё».
    press(&mut harness, Role::Button, "Вкл. отраж");
    harness.get_by_role_and_label(Role::Button, "↑Закрыть").focus();
    harness.run();
    let passed: Vec<String> = (0..4).map(|_| tab(&mut harness)).collect();
    assert_eq!(passed, ["B-Link", "Длина связи", "Кластер", "Число кластеров"]);
    harness.get_by_role_and_label(Role::TextInput, "AHR").focus();
    harness.run();
    let passed: Vec<String> = (0..4).map(|_| tab(&mut harness)).collect();
    assert_eq!(passed, ["-", "SRHR_CL", "-", "SKHR_CL"]);
}

#[test]
fn ticks_of_the_frame_page_and_pin_buttons_stand_as_in_the_old_editor() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("места-мелочей", |p| {
        with_frames(p, &["один"]);
        with_soft_bodies(p);
    });
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    press(&mut harness, Role::Tab, "Контроллеры");
    let left = |h: &Harness<'_, App>, role, label: &str| {
        let r = h.get_by_role_and_label(role, label).rect();
        (r.left(), r.width())
    };
    let (hidden, off) = (left(&harness, Role::CheckBox, "Скрытая"), left(&harness, Role::CheckBox, "Отключена"));
    assert_eq!((off.0 - hidden.0, hidden.1, off.1), (66.0, 70.0, 82.0));
    shot(&mut harness, "места-рамок");
    press(&mut harness, Role::Tab, "Мягкие тела");
    enter(&mut harness, "Мягкие тела: номер", "0");
    let (clear, choose) = (left(&harness, Role::Button, "Сброс"), left(&harness, Role::Button, "Выбор"));
    assert_eq!((clear.1, choose.0 - clear.0, choose.1), (60.0, 60.0, 55.0), "вплотную");
    shot(&mut harness, "места-мягких");
}
