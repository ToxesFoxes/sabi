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

/// Нажать или отпустить левую кнопку мыши в этой точке.
fn mouse(h: &mut Harness<App>, at: Pos2, pressed: bool) {
    h.hover_at(at);
    h.step();
    h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
    (0..3).for_each(|_| h.step());
}

fn tap(h: &mut Harness<App>, at: Pos2) {
    rest(h);
    mouse(h, at, true);
    mouse(h, at, false);
}

fn box_of(h: &Harness<App>, field: &str) -> Rect {
    h.get_by_role_and_label(Role::TextInput, field).rect()
}

fn shown(h: &Harness<App>, field: &str) -> String {
    h.get_by_role_and_label(Role::TextInput, field).value().unwrap_or_default()
}

fn place(h: &Harness<App>) -> Vec3 {
    h.state().studio().model().unwrap().now.bones[0].position
}

/// Набрать текст вместо прежнего и не уходить из поля.
fn fill(h: &mut Harness<App>, field: &str, text: &str) {
    let at = box_of(h, field).center();
    tap(h, at);
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.step();
    h.event(egui::Event::Text(text.to_owned()));
    (0..2).for_each(|_| h.step());
}

fn strike(h: &mut Harness<App>, key: Key) {
    h.key_press(key);
    (0..3).for_each(|_| h.step());
}

#[test]
fn numbers_are_read_and_left_as_in_mmd() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("поля чисел");
    let mut h = with_model(&folder, Look::Legacy);
    h.state_mut().studio_mut().select_bone(0, false);
    h.step();
    for (text, value) in [("12abc", 12.0), ("1,5", 1.0), (" -2.5", -2.5), ("буквы", 0.0), ("4", 4.0)] {
        enter(&mut h, "место X", text);
        assert_eq!(place(&h).x, value, "«{text}»");
    }
    fill(&mut h, "место X", "5");
    h.key_press(Key::Backspace);
    strike(&mut h, Key::Enter);
    assert_eq!(place(&h).x, 0.0, "пустое поле — ноль");
    // Escape ничего не отменяет и из поля не уводит.
    fill(&mut h, "место X", "6");
    strike(&mut h, Key::Escape);
    assert_eq!((place(&h).x, shown(&h, "место X").as_str()), (0.0, "6"));
    strike(&mut h, Key::Enter);
    assert_eq!(place(&h).x, 6.0);
    // Другое поле принимает набранное в прежнем, в какую бы сторону ни шли.
    fill(&mut h, "место X", "7");
    fill(&mut h, "место Y", "8");
    assert_eq!(place(&h), Vec3::new(7.0, 0.0, 0.0));
    let first = box_of(&h, "место X").center();
    tap(&mut h, first);
    assert_eq!(place(&h), Vec3::new(7.0, 8.0, 0.0));
    // Щелчок мимо полей не принимает ничего.
    fill(&mut h, "место X", "9");
    let select = h.query_all_by_role_and_label(Role::Button, "выбор").next().unwrap().rect().center();
    tap(&mut h, select);
    h.step();
    assert_eq!((place(&h).x, shown(&h, "место X").as_str()), (7.0, "7.00"));
    // Кадр, набранный перед переходом в поле кости, не смешивает позы двух кадров.
    run(&mut h, Command::Register);
    fill(&mut h, "кадр", "20");
    let first = box_of(&h, "место X").center();
    tap(&mut h, first);
    assert_eq!(h.state().studio().at(), 20);
    enter(&mut h, "место X", "1");
    run(&mut h, Command::Register);
    fill(&mut h, "кадр", "0");
    tap(&mut h, first);
    strike(&mut h, Key::Enter);
    assert_eq!((h.state().studio().at(), place(&h).x), (0, 7.0));
}

#[test]
fn a_click_puts_the_cursor_and_tab_chooses_everything() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("курсор в поле");
    let mut h = with_model(&folder, Look::Legacy);
    h.state_mut().studio_mut().select_bone(0, false);
    enter(&mut h, "место X", "5");
    let end = box_of(&h, "место X").right_center() - vec2(1.0, 0.0);
    tap(&mut h, end);
    h.event(egui::Event::Text("9".to_owned()));
    h.step();
    assert_eq!(shown(&h, "место X"), "5.009");
    strike(&mut h, Key::Tab);
    h.event(egui::Event::Text("3".to_owned()));
    h.step();
    assert_eq!(shown(&h, "место Y"), "3", "после Tab набранное заменяет всё");
    strike(&mut h, Key::Enter);
    assert!((place(&h) - Vec3::new(5.009, 3.0, 0.0)).length() < 1e-4, "{}", place(&h));
}

#[test]
fn letters_beside_numbers_reset_them() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("кнопки с буквами");
    let mut h = with_model(&folder, Look::Legacy);
    h.state_mut().studio_mut().select_bone(0, false);
    enter(&mut h, "место X", "5");
    enter(&mut h, "место Y", "6");
    enter(&mut h, "угол Y", "30");
    let m = h.state_mut().studio_mut().model_mut().unwrap();
    m.now.changed.fill(false);
    // Тянуть букву бесполезно.
    let letter = h.get_by_role_and_label(Role::Button, "место X").rect().center();
    pull(&mut h, letter, letter + vec2(40.0, 0.0));
    assert_eq!(place(&h), Vec3::new(5.0, 6.0, 0.0));
    click(&mut h, "место X");
    assert_eq!(place(&h), Vec3::new(0.0, 6.0, 0.0));
    assert!(h.state().studio().model().unwrap().now.changed[0]);
    click(&mut h, "угол Y");
    assert!(h.state().studio().model().unwrap().now.bones[0].rotation.is_near_identity());
    run(&mut h, Command::Undo);
    assert!(!h.state().studio().model().unwrap().now.bones[0].rotation.is_near_identity());
    // Буквы MMD темнее наших прежних.
    h.hover_at(pos2(5.0, 5.0));
    h.step();
    let picture = h.render().unwrap();
    for (name, color) in [("место X", [150, 0, 0]), ("место Y", [0, 100, 0]), ("место Z", [0, 0, 150])] {
        let r = h.get_by_role_and_label(Role::Button, name).rect().shrink(2.0);
        let dots = (r.left() as u32..r.right() as u32).flat_map(|x| (r.top() as u32..r.bottom() as u32).map(move |y| (x, y)));
        let near = |p: [u8; 4]| (0..3).all(|i| p[i].abs_diff(color[i]) < 12);
        assert!(dots.into_iter().any(|(x, y)| near(picture.get_pixel(x, y).0)), "{name}");
    }
    #[cfg(windows)]
    shot_of(&mut h, "числа модели");
    // У камеры то же самое, а следящая расстояния не держит, но поле доступно.
    run(&mut h, Command::ToStage);
    h.state_mut().studio_mut().project.camera_now.rotation = Vec3::splat(0.5);
    h.state_mut().studio_mut().stage_rows.clear();
    h.step();
    click(&mut h, "угол X");
    click(&mut h, "расстояние");
    click(&mut h, "место Y");
    let now = h.state().studio().project.camera_now;
    assert_eq!((now.rotation.x, now.distance, now.target.y), (0.0, 0.0, 0.0));
    assert!(now.rotation.y != 0.0);
    assert_eq!(h.state().studio().stage_rows, [Channel::Camera]);
    pick(&mut h, "за какой моделью", "sample");
    enter(&mut h, "место Z", "4");
    enter(&mut h, "расстояние", "15");
    assert_eq!(h.state().studio().project.camera_now.place(), [0.0, 0.0, 4.0]);
    assert_eq!(shown(&h, "расстояние"), "0.00");
    #[cfg(windows)]
    shot_of(&mut h, "числа камеры");
}

#[test]
fn fields_take_more_than_sliders_do() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("без пределов");
    let mut h = with_model(&folder, Look::Legacy);
    run(&mut h, Command::ToStage);
    enter(&mut h, "угол обзора", "150.9");
    enter(&mut h, "свет R", "300");
    enter(&mut h, "свет G", "-5");
    enter(&mut h, "направление света X", "2.0");
    enter(&mut h, "направление света Y", "-5");
    enter(&mut h, "дальность теней", "12000");
    let p = &h.state().studio().project;
    assert_eq!(p.camera_now.fov, 150.0);
    assert_eq!((p.light_now.color.x, p.light_now.color.y), (300.0 / 256.0, -5.0 / 256.0));
    assert_eq!((p.light_now.direction.x, p.light_now.direction.y), (2.0, -5.0));
    assert!((p.shadow_now.distance + 0.02).abs() < 1e-6, "{}", p.shadow_now.distance);
    assert_eq!((shown(&h, "свет R").as_str(), shown(&h, "свет G").as_str()), ("300", "-5"));
    // Нулевой угол картинку не ломает.
    enter(&mut h, "угол обзора", "0");
    assert_eq!(h.state().studio().project.camera_now.fov, 0.0);
    assert!(h.render().is_ok());
}

#[test]
fn sliders_step_by_a_fifth_towards_the_pointer() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("ползунки");
    let mut h = with_model(&folder, Look::Legacy);
    run(&mut h, Command::ToStage);
    let bar = |h: &Harness<App>, name: &str| h.get_by_role_and_label(Role::Slider, name).rect();
    let fov = |h: &Harness<App>| h.state().studio().project.camera_now.fov;
    let r = bar(&h, "угол обзора, ползунок");
    let (near, far) = (r.left_center() + vec2(11.0, 0.0), r.right_center() - vec2(11.0, 0.0));
    tap(&mut h, far);
    assert_eq!(fov(&h), 54.0);
    tap(&mut h, near);
    assert_eq!(fov(&h), 30.0);
    // Удержанный шаг повторяется и останавливается у края.
    rest(&mut h);
    mouse(&mut h, far, true);
    assert_eq!(fov(&h), 54.0);
    (0..60).for_each(|_| h.step());
    assert_eq!(fov(&h), 125.0);
    mouse(&mut h, far, false);
    // Бегунок, взятый за край, стоит, пока его не повели.
    enter(&mut h, "угол обзора", "63");
    let edge = r.center() + vec2(3.0, 0.0);
    rest(&mut h);
    mouse(&mut h, edge, true);
    assert_eq!(fov(&h), 63.0);
    mouse(&mut h, edge, false);
    for (name, slider, value) in [("свет R", "свет R, ползунок", "205"), ("дальность теней", "дальность теней, ползунок", "9999")]
    {
        let far = bar(&h, slider).right_center() - vec2(12.0, 0.0);
        tap(&mut h, far);
        assert_eq!(shown(&h, name), value);
    }
    let r = bar(&h, "направление света X, ползунок");
    tap(&mut h, r.right_center() - vec2(12.0, 0.0));
    assert!((h.state().studio().project.light_now.direction.x + 0.1).abs() < 1e-6);
    let r = bar(&h, "громкость");
    tap(&mut h, r.center_bottom() - vec2(0.0, 11.0));
    assert!((h.state().settings().volume - 0.8).abs() < 1e-6);
}

#[test]
fn faces_walk_in_a_circle_by_hundredths() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("морфы по кругу");
    let path = folder.file("образец.pmx");
    sample(&path);
    let mut pmx = Pmx::from_bytes(&std::fs::read(&path).unwrap()).unwrap();
    for name in ["笑い", "ウィンク"] {
        pmx.morphs.push(Morph {
            name: name.into(),
            name_en: name.into(),
            panel: MorphPanel::Eye,
            offsets: MorphOffsets::Vertex(Vec::new()),
        });
    }
    std::fs::write(&path, pmx.to_bytes().unwrap()).unwrap();
    let settings = Settings { language: "ru".into(), look: Look::Legacy, ..Settings::default() };
    let mut h = window(&folder, vec![path], &settings);
    let eye = |h: &Harness<App>| h.state().studio().model().unwrap().panel_morphs[mmd_scene::Panel::Eye as usize];
    // Кнопки глаз — самые верхние из левых.
    let arrow = |h: &mut Harness<App>, text: &str| {
        let order = |r: Rect| (r.top() + r.left()) as i32;
        let found = h.query_all_by_role_and_label(Role::Button, text).min_by_key(|n| order(n.rect())).unwrap();
        found.click();
        (0..2).for_each(|_| h.step());
    };
    let first = eye(&h).unwrap();
    assert_eq!(first, 0);
    for (text, now) in [("<<", 5), ("<<", 4), (">>", 5), (">>", 0), (">>", 4)] {
        arrow(&mut h, text);
        assert_eq!(eye(&h), Some(now), "{text}");
    }
    h.state_mut().studio_mut().model_mut().unwrap().panel_morphs[mmd_scene::Panel::Eye as usize] = None;
    h.step();
    for text in ["<<", ">>"] {
        arrow(&mut h, text);
        assert_eq!(eye(&h), None, "без морфа кнопки молчат");
    }
    // Вес: четыре знака, у ползунка — сотые.
    h.state_mut().studio_mut().model_mut().unwrap().panel_morphs[mmd_scene::Panel::Eye as usize] = Some(0);
    h.step();
    enter(&mut h, "глаза", "0.48376");
    assert_eq!(shown(&h, "глаза"), "0.4838");
    let weight = |h: &Harness<App>| h.state().studio().model().unwrap().now.morphs[0];
    let r = h.get_by_role_and_label(Role::Slider, "глаза: сила").rect();
    tap(&mut h, r.right_center() - vec2(12.0, 0.0));
    assert_eq!(weight(&h), 0.68);
    run(&mut h, Command::Undo);
    assert!((weight(&h) - 0.48376).abs() < 1e-6, "один щелчок — одна отмена");
    #[cfg(windows)]
    shot_of(&mut h, "мимика");
}

#[test]
fn hidden_bones_are_not_offered_and_a_freed_camera_stands_before_the_bone() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("скрытые кости");
    let path = folder.file("образец.pmx");
    sample(&path);
    let mut pmx = Pmx::from_bytes(&std::fs::read(&path).unwrap()).unwrap();
    pmx.bones[1].flags.set(BoneFlags::VISIBLE, false);
    std::fs::write(&path, pmx.to_bytes().unwrap()).unwrap();
    let settings = Settings { language: "ru".into(), look: Look::Legacy, ..Settings::default() };
    let mut h = window(&folder, vec![path], &settings);
    let id = h.state().studio().project.models[0].id;
    run(&mut h, Command::ToStage);
    pick(&mut h, "за какой моделью", "sample");
    h.get_by_role_and_label(Role::ComboBox, "за какой костью").click();
    (0..2).for_each(|_| h.step());
    assert!(h.query_by_role_and_label(Role::Button, "head").is_none(), "скрытой кости в списке нет");
    click(&mut h, "hair");
    let camera = |h: &Harness<App>| h.state().studio().project.camera_now;
    assert_eq!(camera(&h).follow, Some(BoneRef { model: id, bone: 2 }));
    h.state_mut().studio_mut().project.camera_now.rotation = Vec3::splat(0.3);
    // Волосы качает физика, а корень стоит.
    pick(&mut h, "за какой костью", "center");
    pick(&mut h, "за какой моделью", "нет");
    let now = camera(&h);
    assert_eq!((now.follow, now.rotation, now.distance), (None, Vec3::ZERO, -20.0));
    assert!((now.target - Vec3::new(0.0, 4.0, 0.0)).length() < 1e-4, "{}", now.target);
    // У аксессуара список такой же.
    let (vac, ctx) = (shield(&folder), h.ctx.clone());
    h.state_mut().load(&vac, true, &ctx);
    wait(&mut h);
    pick(&mut h, "на какой модели", "sample");
    pick(&mut h, "на какой кости", "hair");
    assert_eq!(h.state().studio().project.accessories[0].now.parent, Some(BoneRef { model: id, bone: 2 }));
}

#[test]
fn view_buttons_leave_a_led_view_alone() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("ведомый вид");
    let mut h = with_model(&folder, Look::Legacy);
    let id = h.state().studio().project.models[0].id;
    run(&mut h, Command::ToStage);
    pick(&mut h, "за какой моделью", "sample");
    run(&mut h, Command::Register);
    h.state_mut().studio_mut().project.settings.tracking = true;
    h.state_mut().studio_mut().set_target(Target::Model(id));
    (0..3).for_each(|_| h.step());
    let camera = |h: &Harness<App>| h.state().studio().project.camera_now;
    let before = camera(&h);
    assert!(before.follow.is_some());
    for command in [Command::ViewFront, Command::ViewBack, Command::ViewLeft, Command::ViewRight, Command::ViewTop, Command::ViewBottom] {
        run(&mut h, command);
        assert_eq!(camera(&h), before, "{command:?}");
    }
    // Без «следить» кнопки работают.
    h.state_mut().studio_mut().project.settings.tracking = false;
    run(&mut h, Command::ViewBack);
    assert_ne!(camera(&h), before);
}

#[test]
fn to_model_offers_to_load_the_first_one() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("к модели");
    let settings = Settings { language: "ru".into(), look: Look::Legacy, ..Settings::default() };
    let h = window(&folder, vec![], &settings);
    assert!(h.state().studio().project.models.is_empty());
    assert!(!h.get_by_role_and_label(Role::Button, "к модели").accesskit_node().is_disabled());
}

/// Пустые места в поле слева и справа от числа.
fn margins(h: &mut Harness<App>, field: &str) -> (i32, i32) {
    h.hover_at(pos2(5.0, 5.0));
    h.step();
    let r = box_of(h, field);
    let picture = h.render().unwrap();
    let dark = |x: u32| (r.top() as u32 + 3..r.bottom() as u32 - 1).any(|y| picture.get_pixel(x, y).0[..3].iter().all(|c| *c < 110));
    let all: Vec<u32> = (r.left() as u32 + 3..r.right() as u32 - 1).filter(|x| dark(*x)).collect();
    let (first, last) = (*all.first().unwrap() as i32, *all.last().unwrap() as i32);
    (first - r.left() as i32, r.right() as i32 - 1 - last)
}

#[test]
fn numbers_stand_in_the_middle_except_coordinates() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("числа посередине");
    let mut h = with_model(&folder, Look::Legacy);
    let middle = |h: &mut Harness<App>, field: &str| {
        let (left, right) = margins(h, field);
        assert!((left - right).abs() <= 3, "{field}: {left} и {right}");
    };
    h.state_mut().studio_mut().project.settings.from = 7;
    h.state_mut().studio_mut().project.settings.to = 42;
    for field in ["глаза", "играть с кадра", "играть до кадра", "кадр"] {
        middle(&mut h, field);
    }
    run(&mut h, Command::ToStage);
    let (vac, ctx) = (shield(&folder), h.ctx.clone());
    h.state_mut().load(&vac, true, &ctx);
    wait(&mut h);
    for field in ["угол обзора", "свет R", "направление света X", "дальность теней", "аксессуар X", "прозрачность аксессуара"]
    {
        middle(&mut h, field);
    }
    for field in ["место X", "угол X", "расстояние"] {
        let (left, right) = margins(&mut h, field);
        assert!(right < 5 && left > right + 5, "{field}: {left} и {right}");
    }
    #[cfg(windows)]
    shot_of(&mut h, "числа посередине");
}

#[test]
fn touching_a_panel_of_the_stage_lights_its_row() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("строка панели");
    let mut h = with_model(&folder, Look::Legacy);
    run(&mut h, Command::ToStage);
    let (vac, ctx) = (shield(&folder), h.ctx.clone());
    h.state_mut().load(&vac, true, &ctx);
    wait(&mut h);
    let own = Channel::Accessory(h.state().studio().accessory.unwrap());
    let fields = [
        ("угол обзора", "40", Channel::Camera),
        ("место X", "1", Channel::Camera),
        ("расстояние", "30", Channel::Camera),
        ("свет R", "100", Channel::Light),
        ("направление света X", "0.3", Channel::Light),
        ("дальность теней", "500", Channel::Shadow),
        ("аксессуар X", "2", own),
        ("прозрачность аксессуара", "0.5", own),
    ];
    for (field, text, row) in fields {
        h.state_mut().studio_mut().stage_rows = vec![Channel::Gravity];
        enter(&mut h, field, text);
        assert_eq!(h.state().studio().stage_rows, [row], "{field}");
    }
    for (button, row) in [("перспект.", Channel::Camera), ("способ 2", Channel::Shadow), ("сверху", Channel::Camera), ("слож.", own)]
    {
        h.state_mut().studio_mut().stage_rows = vec![Channel::Gravity];
        click(&mut h, button);
        assert_eq!(h.state().studio().stage_rows, [row], "{button}");
    }
    // Уже подсвеченная вместе с другими остаётся с ними.
    h.state_mut().studio_mut().stage_rows = vec![Channel::Camera, Channel::Light];
    click(&mut h, "перспект.");
    assert_eq!(h.state().studio().stage_rows, [Channel::Camera, Channel::Light]);
}

/// Кнопки «записать» слева направо.
fn records(h: &Harness<App>) -> Vec<(Rect, bool)> {
    let all = h.query_all_by_role_and_label(Role::Button, "записать");
    let mut all: Vec<_> = all.map(|n| (n.rect(), !n.accesskit_node().is_disabled())).collect();
    all.sort_by(|a, b| a.0.left().total_cmp(&b.0.left()));
    all
}

#[test]
fn playing_leaves_auto_and_shadow_open() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("заперто при проигрывании");
    let mut h = with_model(&folder, Look::Legacy);
    run(&mut h, Command::ToStage);
    h.state_mut().studio_mut().project.settings.to = 9000;
    run(&mut h, Command::Play);
    assert!(h.state().is_playing());
    // Модель, камера, свет, тени, аксессуар.
    let open: Vec<bool> = records(&h).iter().map(|r| r.1).collect();
    assert_eq!(open, [false, false, false, true, false]);
    let auto = h.state().settings().auto_curve;
    let place = h.get_by_role_and_label(Role::CheckBox, "авто").rect().left_center() + vec2(5.0, 0.0);
    tap(&mut h, place);
    assert_eq!(h.state().settings().auto_curve, !auto);
    let place = records(&h)[3].0.center();
    tap(&mut h, place);
    assert!(h.state().is_playing() && h.state().studio().project.shadow.selected().count() == 1);
    run(&mut h, Command::Play);
}

#[test]
fn the_physics_button_only_says_how_to_register() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("кнопка физики");
    let mut h = with_model(&folder, Look::Legacy);
    let on = |h: &Harness<App>| {
        h.get_by_role_and_label(Role::Button, "физика").accesskit_node().toggled() == Some(egui::accesskit::Toggled::True)
    };
    h.state_mut().studio_mut().select_bone(2, false);
    h.step();
    assert!(on(&h));
    let revision = h.state().studio().revision();
    click(&mut h, "физика");
    let m = h.state().studio().model().unwrap();
    assert!(!on(&h) && !m.now.bones[2].physics_off && !m.now.changed[2]);
    assert_eq!(h.state().studio().revision(), revision, "отменять нечего");
    // Выбор костей кнопку не трогает.
    h.state_mut().studio_mut().select_bone(0, false);
    h.step();
    assert!(!on(&h));
    h.state_mut().studio_mut().select_bone(2, false);
    run(&mut h, Command::Register);
    assert!(h.state().studio().model().unwrap().bones[2].get(0).unwrap().value.physics_off);
    click(&mut h, "физика");
    run(&mut h, Command::Register);
    assert!(!h.state().studio().model().unwrap().bones[2].get(0).unwrap().value.physics_off);
}

#[test]
fn another_model_starts_with_select_and_the_stage_without_tools() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("инструмент новой модели");
    let mut h = with_model(&folder, Look::Legacy);
    let tools = [Command::ToolSelect, Command::ToolBox, Command::ToolRotate, Command::ToolMove];
    let tool = |h: &Harness<App>| tools.iter().position(|c| h.state().checked(*c) == Some(true));
    let row = |h: &Harness<App>| h.get_by_role_and_label(Role::ComboBox, "какая кривая").value().unwrap_or_default();
    assert_eq!(tool(&h), Some(0));
    run(&mut h, Command::ToolRotate);
    pick(&mut h, "какая кривая", "ось Y");
    let (path, ctx) = (folder.file("образец.pmx"), h.ctx.clone());
    h.state_mut().load(&path, false, &ctx);
    wait(&mut h);
    assert_eq!((tool(&h), row(&h).as_str()), (Some(0), "ось Y"), "от модели к модели кривая та же");
    run(&mut h, Command::ToolMove);
    run(&mut h, Command::NextTarget);
    assert_eq!(tool(&h), Some(0));
    pick(&mut h, "какая кривая", "всё сразу");
    pick(&mut h, "что править", "камера, свет, аксессуары");
    assert_eq!((tool(&h), row(&h).as_str()), (None, ""));
    // Без строки панель пуста и ничего не правит.
    h.state_mut().studio_mut().register_camera(None);
    (0..2).for_each(|_| h.step());
    let before = h.state().studio().project.camera.clone();
    push(&mut h, "прямая");
    push(&mut h, "копир.");
    let canvas = h.get_by_label("кривая сглаживания").rect();
    pull(&mut h, canvas.left_bottom() + vec2(20.0, -20.0), canvas.center());
    assert!(h.state().studio().project.camera == before);
    assert!(!able(&h)[1], "ничего не скопировалось");
    #[cfg(windows)]
    shot_of(&mut h, "кривая без строки");
    // Новый вид от этого костей не прячет.
    run(&mut h, Command::ModernView);
    assert_eq!(h.state().checked(Command::ToolSelect), Some(true));
    run(&mut h, Command::LegacyView);
    assert_eq!(row(&h), "поворот");
    pick(&mut h, "какая кривая", "угол обзора");
    pick(&mut h, "что править", "sample");
    assert_eq!((tool(&h), row(&h).as_str()), (Some(0), "поворот"));
    // В проекте без модели, с которой работали, инструмент из файла.
    run(&mut h, Command::ToolRotate);
    let project = folder.file("проект.pmm");
    assert!(h.state_mut().save_project(&project));
    h.state_mut().open_file(&project, &ctx);
    wait(&mut h);
    assert_eq!((tool(&h), row(&h).as_str()), (Some(2), "поворот"));
}

#[test]
fn register_takes_the_number_still_being_typed() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("набранное у аксессуара");
    let mut h = with_model(&folder, Look::Legacy);
    run(&mut h, Command::ToStage);
    let (vac, ctx) = (shield(&folder), h.ctx.clone());
    h.state_mut().load(&vac, true, &ctx);
    wait(&mut h);
    let now = |h: &Harness<App>| h.state().studio().project.accessories[0].now;
    h.state_mut().studio_mut().project.accessories[0].now.position.y = 1.234_56;
    // Щелчок мимо полей набранное забывает.
    let before = now(&h).position.x;
    fill(&mut h, "аксессуар X", "7");
    tap(&mut h, pos2(700.0, 300.0));
    (0..3).for_each(|_| h.step());
    assert_eq!(now(&h).position.x, before);
    let record = records(&h)[4].0.center();
    tap(&mut h, record);
    assert_eq!(now(&h).position.x, before, "прошлый щелчок уже не в счёт");
    fill(&mut h, "аксессуар X", "7");
    tap(&mut h, record);
    (0..2).for_each(|_| h.step());
    assert_eq!(now(&h).position.x, 7.0);
    // Остальные поля тоже читаются такими, какими показаны.
    assert!((now(&h).position.y - 1.2346).abs() < 1e-6, "{}", now(&h).position.y);
    let track = &h.state().studio().project.accessories[0].track;
    assert!((track.get(0).unwrap().value.position.x - 7.0).abs() < 1e-6);
}

#[test]
fn tab_walks_through_light_and_playback() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("круги клавиши");
    let mut h = with_model(&folder, Look::Legacy);
    run(&mut h, Command::ToStage);
    let here = |h: &Harness<App>| {
        let found = h.query_all(egui_kittest::kittest::By::new().predicate(|n| n.is_focused())).next();
        found.and_then(|n| n.accesskit_node().label())
    };
    let light = ["свет R", "свет G", "свет B", "направление света X", "направление света Y", "направление света Z", "свет R"];
    let play = ["играть с кадра", "играть до кадра", "играть с кадра"];
    for ring in [&light[..], &play[..]] {
        h.get_by_role_and_label(Role::TextInput, ring[0]).focus();
        h.step();
        for name in &ring[1..] {
            strike(&mut h, Key::Tab);
            assert_eq!(here(&h).as_deref(), Some(*name));
        }
        h.key_press_modifiers(Modifiers::SHIFT, Key::Tab);
        (0..3).for_each(|_| h.step());
        assert_eq!(here(&h).as_deref(), Some(ring[ring.len() - 2]));
        // Набранное заменяет всё, что было.
        h.event(egui::Event::Text("1".to_owned()));
        h.step();
        assert_eq!(shown(&h, ring[ring.len() - 2]), "1");
        strike(&mut h, Key::Enter);
    }
    assert_eq!(h.state().studio().project.settings.to, 1);
}

/// Ждать, пока проигрывание не сделает своё.
fn play_until(h: &mut Harness<App>, done: impl Fn(&Harness<App>) -> bool) -> bool {
    (0..300).any(|_| {
        std::thread::sleep(Duration::from_millis(5));
        h.step();
        done(h)
    })
}

/// Секунда тишины.
fn silence(folder: &Folder) -> PathBuf {
    let mut wave = b"RIFF\0\0\0\0WAVEfmt ".to_vec();
    wave.extend(16u32.to_le_bytes());
    wave.extend([1u16, 1].iter().flat_map(|v| v.to_le_bytes()));
    wave.extend([8000u32, 8000].iter().flat_map(|v| v.to_le_bytes()));
    wave.extend([1u16, 8].iter().flat_map(|v| v.to_le_bytes()));
    wave.extend(b"data");
    wave.extend(8000u32.to_le_bytes());
    wave.extend([128; 8000]);
    let path = folder.file("тишина.wav");
    std::fs::write(&path, wave).unwrap();
    path
}

#[test]
fn playing_ends_at_the_last_key_and_repeats_from_the_field() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("конец проигрывания");
    let sound = silence(&folder);
    for look in [Look::Legacy, Look::Modern] {
        let mut h = with_model(&folder, look);
        let ctx = h.ctx.clone();
        h.state_mut().open_file(&sound, &ctx);
        h.step();
        assert_eq!(h.state().loudness(), 1.0);
        h.state_mut().settings_mut().volume = 0.5;
        let quiet = if look == Look::Legacy { 0.3164 } else { 0.5 };
        assert!((h.state().loudness() - quiet).abs() < 1e-3, "{look:?}");
        // Ключ только на нуле, а звука секунда.
        h.state_mut().studio_mut().project.settings.stop_here = true;
        h.state_mut().run(Command::Play, &ctx);
        assert!(h.state().is_playing(), "{look:?}: отказа нет");
        assert!(play_until(&mut h, |h| !h.state().is_playing()));
        let at = h.state().studio().at();
        assert_eq!(at, if look == Look::Legacy { 0 } else { 30 }, "{look:?}");
    }
    let mut h = with_model(&folder, Look::Legacy);
    let set = &mut h.state_mut().studio_mut().project.settings;
    (set.from, set.to, set.start_here, set.repeat) = (2, 8, true, true);
    h.state_mut().go(6.0);
    run(&mut h, Command::Play);
    assert!(h.state().studio().frame() >= 6.0);
    assert!(play_until(&mut h, |h| h.state().studio().frame() < 6.0), "второй круг — с поля");
    assert!(h.state().studio().frame() >= 2.0);
    h.state_mut().studio_mut().project.settings.from = 0;
    assert!(play_until(&mut h, |h| h.state().studio().frame() < 2.0), "поле читается на каждом круге");
    // Конец раньше начала: пошло и тут же встало там, где начало.
    let set = &mut h.state_mut().studio_mut().project.settings;
    (set.from, set.to, set.start_here, set.repeat, set.stop_here) = (9, 4, false, false, true);
    let ctx = h.ctx.clone();
    // Первый щелчок останавливает то, что ещё играет.
    h.state_mut().run(Command::Play, &ctx);
    h.state_mut().run(Command::Play, &ctx);
    assert!(play_until(&mut h, |h| !h.state().is_playing()));
    assert_eq!(h.state().studio().at(), 9);
}
