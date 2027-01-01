//! Прежний вид Sabi ведёт себя как PMX Editor: кости, морфы, рамки и физика.

use super::*;
use mmd_format::pmx::{IkLimit, IkLink, SoftBodyFlags, UvOffset, VertexOffset};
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
    let rows = vec![UvOffset { vertex: 2, offset: [1.0, 2.0, 3.0, 0.0] }];
    assert_eq!(pmx(&harness).morphs[0].offsets, MorphOffsets::Uv { channel: 0, offsets: rows });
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
