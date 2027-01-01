//! Прежний вид Sabi Dance ведёт себя как MMD: panels.

use super::*;
use mmd_scene::{BoneRef, Channel, Curve, LINEAR, NO_BONE};

const A: [Curve; 4] = [[10, 20, 100, 110], [30, 10, 90, 120], [5, 50, 60, 70], [64, 0, 64, 127]];

/// Ключ первой кости с такими кривыми; он остаётся выбранным.
fn key(h: &mut Harness<App>, frame: f32, curves: [Curve; 4]) {
    let studio = h.state_mut().studio_mut();
    studio.seek(frame);
    studio.select_bone(0, false);
    studio.smooth = false;
    studio.register_bones(Some(curves));
    (0..2).for_each(|_| h.step());
}

fn choose_key(h: &mut Harness<App>, frame: u32) {
    h.state_mut().studio_mut().select_key(&[Channel::Bone(0)], frame, false);
    (0..2).for_each(|_| h.step());
}

fn curves(h: &Harness<App>, frame: u32) -> [Curve; 4] {
    h.state().studio().model().unwrap().bones[0].get(frame).unwrap().value.curves
}

fn pick(h: &mut Harness<App>, list: &str, item: &str) {
    h.get_by_role_and_label(Role::ComboBox, list).click();
    (0..2).for_each(|_| h.step());
    click(h, item);
}

/// Кнопка панели кривой: «копир.» и «встав.» есть и у шкалы, и у костей.
fn button<'a>(h: &'a Harness<App>, text: &'a str) -> egui_kittest::Node<'a> {
    let canvas = h.get_by_label("кривая сглаживания").rect();
    let own = |r: Rect| r.left() > canvas.right() && r.left() < canvas.right() + 20.0 && r.top() > canvas.top();
    h.query_all_by_role_and_label(Role::Button, text).find(|n| own(n.rect())).unwrap()
}

fn able(h: &Harness<App>) -> [bool; 3] {
    ["копир.", "встав.", "прямая"].map(|b| !button(h, b).accesskit_node().is_disabled())
}

fn push(h: &mut Harness<App>, text: &str) {
    button(h, text).click();
    (0..2).for_each(|_| h.step());
}

#[test]
fn auto_of_the_old_look_leaves_the_curve_panel_to_chosen_keys() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("авто у кривых");
    let mut h = with_model(&folder, Look::Legacy);
    assert!(h.state().settings().auto_curve);
    key(&mut h, 5.0, A);
    pick(&mut h, "какая кривая", "ось X");
    let canvas = h.get_by_label("кривая сглаживания").rect();
    let at = |x: f32, y: f32| canvas.left_top() + egui::vec2(x, 127.0 - y);
    // Мимо крестика не берётся, а взятый идёт под указателем.
    pull(&mut h, at(16.0, 20.0), at(50.0, 60.0));
    assert_eq!(curves(&h, 5), A);
    pull(&mut h, at(13.0, 17.0), at(50.0, 60.0));
    assert_eq!(curves(&h, 5)[0], [50, 60, 100, 110]);
    pull(&mut h, at(100.0, 110.0), at(300.0, 300.0));
    assert_eq!((curves(&h, 5)[0], curves(&h, 5)[1]), ([50, 60, 127, 127], A[1]));
    push(&mut h, "прямая");
    assert_eq!(curves(&h, 5)[0], LINEAR);
    // Кривая синяя, а от углов к крестикам идут чёрные линии.
    h.hover_at(pos2(5.0, 5.0));
    h.step();
    let picture = h.render().unwrap();
    let dot = |x: f32, y: f32| picture.get_pixel(at(x, y).x as u32, at(x, y).y as u32).0;
    let dark = |p: [u8; 4]| p[..3].iter().all(|c| *c < 90);
    assert!(dark(dot(10.0, 10.0)) && dark(dot(117.0, 117.0)), "{:?} {:?}", dot(10.0, 10.0), dot(117.0, 117.0));
    let middle = [62.0, 63.0, 64.0, 65.0, 66.0].map(|y| dot(64.0, y));
    assert!(middle.iter().any(|p| p[2] > 200 && p[0] < 160), "{middle:?}");
    #[cfg(windows)]
    {
        choose_key(&mut h, 5);
        pick(&mut h, "какая кривая", "ось Y");
        shot_of(&mut h, "кривая одна");
    }
    // Запись сглаживает сама.
    let studio = h.state_mut().studio_mut();
    studio.seek(9.0);
    studio.change_bones(|b| b.position.x = 4.0);
    run(&mut h, Command::Register);
    assert_eq!(curves(&h, 9), [[64, 0, 64, 127], LINEAR, LINEAR, LINEAR]);
    // При проигрывании крестик не взять.
    pick(&mut h, "какая кривая", "ось X");
    run(&mut h, Command::Play);
    pull(&mut h, at(64.0, 0.0), at(20.0, 20.0));
    run(&mut h, Command::Play);
    assert_eq!(curves(&h, 9)[0], [64, 0, 64, 127]);
}

#[test]
fn every_axis_is_copied_to_itself_and_buttons_know_when() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("копия кривых");
    let mut h = with_model(&folder, Look::Legacy);
    h.state_mut().studio_mut().clear_key_selection();
    h.step();
    assert_eq!(able(&h), [true, false, false], "ключей не выбрано");
    push(&mut h, "копир.");
    key(&mut h, 5.0, A);
    key(&mut h, 9.0, [LINEAR; 4]);
    assert_eq!(able(&h), [true, false, true], "без ключей ничего не скопировалось");
    choose_key(&mut h, 5);
    pick(&mut h, "какая кривая", "всё сразу");
    assert_eq!(able(&h), [true, false, true], "оси одного ключа могут быть разными");
    push(&mut h, "копир.");
    choose_key(&mut h, 9);
    push(&mut h, "встав.");
    assert_eq!(curves(&h, 9), A);
    // Из одной строки — одна кривая для всех осей.
    pick(&mut h, "какая кривая", "ось Y");
    push(&mut h, "копир.");
    pick(&mut h, "какая кривая", "всё сразу");
    push(&mut h, "встав.");
    assert_eq!(curves(&h, 9), [A[1]; 4]);
    // Ключи разные — копировать нечего.
    h.state_mut().studio_mut().select_range(mmd_scene::RangeKind::AllBones, 5, 9, false);
    (0..2).for_each(|_| h.step());
    assert_eq!(able(&h), [false, true, true]);
    pick(&mut h, "какая кривая", "ось Y");
    assert_eq!(able(&h), [true, true, true], "по этой оси одинаковые");
}

#[test]
fn choosing_bones_by_a_button_presses_select() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("выбор кнопкой");
    let mut h = with_model(&folder, Look::Legacy);
    let select = |h: &Harness<App>| h.state().checked(Command::ToolSelect) == Some(true);
    run(&mut h, Command::ToolRotate);
    click(&mut h, "все");
    assert!(select(&h));
    run(&mut h, Command::ToolMove);
    h.state_mut().studio_mut().model_mut().unwrap().now.changed[1] = true;
    click(&mut h, "незапис.");
    assert!(select(&h));
    let m = h.state().studio().model().unwrap();
    assert_eq!((&m.selected[..], m.active), (&[false, true, false][..], NO_BONE));
    // Без главной кости поля ничего не правят, а стрелка начинает с первой.
    let before = m.now.bones.clone();
    enter(&mut h, "место X", "5");
    assert_eq!(h.state().studio().model().unwrap().now.bones, before);
    run(&mut h, Command::NextBone);
    assert_eq!(h.state().studio().model().unwrap().active, 0);
    // Новый вид инструмент не трогает.
    run(&mut h, Command::SelectChanged);
    run(&mut h, Command::ModernView);
    run(&mut h, Command::ToolMove);
    run(&mut h, Command::SelectAllBones);
    assert!(!select(&h));
}

#[test]
fn the_camera_is_reset_and_tied_as_in_mmd() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("сброс камеры");
    // Первая кость не «センター».
    let path = folder.file("образец.pmx");
    sample(&path);
    let mut pmx = Pmx::from_bytes(&std::fs::read(&path).unwrap()).unwrap();
    (pmx.bones[0].name, pmx.bones[1].name) = ("全ての親".into(), "センター".into());
    std::fs::write(&path, pmx.to_bytes().unwrap()).unwrap();
    let settings = Settings { language: "ru".into(), look: Look::Legacy, ..Settings::default() };
    let mut h = window(&folder, vec![path], &settings);
    run(&mut h, Command::ToStage);
    let model = h.state().studio().project.models[0].id;
    let camera = |h: &Harness<App>| h.state().studio().project.camera_now;
    let reset = |h: &mut Harness<App>| {
        // «Сбросить» есть и у света: у камеры она левее.
        let buttons = h.query_all_by_role_and_label(Role::Button, "сбросить");
        buttons.min_by(|a, b| a.rect().left().total_cmp(&b.rect().left())).unwrap().click();
        (0..2).for_each(|_| h.step());
    };
    let now = &mut h.state_mut().studio_mut().project.camera_now;
    (now.target, now.rotation, now.distance) = (Vec3::ONE, Vec3::ONE, -7.0);
    (now.fov, now.flat) = (50.0, true);
    reset(&mut h);
    let now = camera(&h);
    assert_eq!((now.target, now.rotation, now.distance), (Vec3::new(0.0, 10.0, 0.0), Vec3::ZERO, -45.0));
    assert_eq!((now.fov, now.flat), (50.0, true), "угол обзора и перспектива остаются");
    pick(&mut h, "за какой моделью", "sample");
    let root = BoneRef { model, bone: 0 };
    assert_eq!(camera(&h).follow, Some(root));
    h.state_mut().studio_mut().project.camera_now.target = Vec3::ONE;
    reset(&mut h);
    let now = camera(&h);
    assert_eq!((now.target, now.distance, now.follow), (Vec3::ZERO, 0.0, Some(root)));
    // Аксессуар тоже вешается на первую кость.
    let (vac, ctx) = (shield(&folder), h.ctx.clone());
    h.state_mut().load(&vac, true, &ctx);
    wait(&mut h);
    let parent = |h: &Harness<App>| h.state().studio().project.accessories[0].now.parent;
    pick(&mut h, "на какой модели", "земля");
    assert_eq!(parent(&h), None);
    pick(&mut h, "на какой модели", "sample");
    assert_eq!(parent(&h), Some(root));
}
