//! Прежний вид Sabi ведёт себя как PMX Editor: кости, морфы, рамки и физика.

use super::*;
use mmd_format::pmx::{GroupOffset, IkLimit, IkLink, MaterialOp, SoftBodyFlags, UvOffset, VertexOffset};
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
