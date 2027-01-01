//! Прежний вид Sabi Dance ведёт себя как MMD: view.

#[allow(unused_imports)]
use super::*;

/// Модель, выбраны кости `chosen`, первая из них активная.
fn posed(folder: &Folder, chosen: &[usize]) -> Harness<'static, App> {
    let mut h = with_model(folder, Look::Legacy);
    run(&mut h, Command::ViewFront);
    choose_bones(&mut h, chosen);
    h
}

fn choose_bones(h: &mut Harness<App>, chosen: &[usize]) {
    let model = h.state_mut().studio_mut().model_mut().unwrap();
    for (bone, on) in model.selected.iter_mut().enumerate() {
        *on = chosen.contains(&bone);
    }
    model.active = chosen.first().copied().unwrap_or(mmd_scene::NO_BONE);
    (0..2).for_each(|_| h.step());
}

/// Выбранные кости и активная.
fn chosen(h: &Harness<App>) -> (Vec<usize>, Option<usize>) {
    let model = h.state().studio().model().unwrap();
    (model.selected_bones().collect(), Some(model.active).filter(|b| *b != mmd_scene::NO_BONE))
}

fn button(h: &mut Harness<App>, at: Pos2, button: egui::PointerButton, pressed: bool, modifiers: Modifiers) {
    h.event(egui::Event::PointerButton { pos: at, button, pressed, modifiers });
    h.step();
}

/// Нажать левую кнопку; прошлое нажатие не сойдёт за первую половину двойного щелчка.
fn press(h: &mut Harness<App>, at: Pos2, modifiers: Modifiers) {
    rest(h);
    h.hover_at(at);
    h.step();
    h.event(egui::Event::ModifiersChanged(modifiers));
    button(h, at, egui::PointerButton::Primary, true, modifiers);
}

fn release(h: &mut Harness<App>, at: Pos2, modifiers: Modifiers) {
    button(h, at, egui::PointerButton::Primary, false, modifiers);
    h.event(egui::Event::ModifiersChanged(Modifiers::NONE));
    h.step();
}

/// Сколько точек картинки почти такого цвета.
fn painted(h: &mut Harness<App>, color: [u8; 3]) -> usize {
    let (view, scale) = (h.state().picture().unwrap(), h.ctx.pixels_per_point());
    let inside = |x: u32, y: u32| view.contains(pos2(x as f32 / scale, y as f32 / scale));
    let near = |p: &[u8]| p.iter().zip(color).all(|(a, b)| a.abs_diff(b) <= 2);
    h.render().unwrap().enumerate_pixels().filter(|(x, y, p)| inside(*x, *y) && near(&p.0[..3])).count()
}

const ACTIVE: [u8; 3] = [237, 20, 91];
const CHOSEN: [u8; 3] = [217, 11, 14];
const CHANGED: [u8; 3] = [0, 255, 0];
const USUAL: [u8; 3] = [100, 100, 230];

/// Кости берутся нажатием, только кнопкой «выбор», по порядку номеров; Shift переключает все сразу.
#[test]
fn a_press_picks_bones_in_their_order() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("щелчок");
    let mut h = posed(&folder, &[1]);
    // Вторая кость встаёт туда же, где первая.
    h.state_mut().studio_mut().model_mut().unwrap().now.bones[1].position.y = -8.0;
    (0..3).for_each(|_| h.step());
    let at = h.state().bone_place(0).unwrap();
    assert!(h.state().bone_place(1).unwrap().distance(at) < 1.0);
    for tool in [Command::ToolRotate, Command::ToolMove, Command::ToolBox] {
        run(&mut h, tool);
        press(&mut h, at + vec2(7.0, 0.0), Modifiers::NONE);
        if tool != Command::ToolBox {
            assert_eq!(chosen(&h), (vec![1], Some(1)), "{tool:?}");
        }
        release(&mut h, at + vec2(7.0, 0.0), Modifiers::NONE);
    }
    choose_bones(&mut h, &[1]);
    run(&mut h, Command::ToolSelect);
    for (modifiers, now) in [(Modifiers::NONE, 0), (Modifiers::COMMAND, 1), (Modifiers::NONE, 0)] {
        press(&mut h, at, modifiers);
        assert_eq!(chosen(&h), (vec![now], Some(now)), "выбрана уже нажатием");
        release(&mut h, at, modifiers);
        assert_eq!(chosen(&h).0, [now], "отпускание ничего не меняет");
    }
    press(&mut h, at, Modifiers::SHIFT);
    release(&mut h, at, Modifiers::SHIFT);
    assert_eq!(chosen(&h), (vec![1], Some(1)), "первая снята, вторая взята");
    // Мимо костей ничего не меняется. Радиус — восемь точек экрана, с картинкой он не растёт.
    for away in [vec2(9.0, 0.0), vec2(60.0, 0.0)] {
        press(&mut h, at + away, Modifiers::NONE);
        release(&mut h, at + away, Modifiers::NONE);
        assert_eq!(chosen(&h), (vec![1], Some(1)));
    }
}

/// Рамка выбирает на ходу, берёт и кости физики, а пустая оставляет модель без активной кости.
#[test]
fn a_box_selects_while_it_is_dragged() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("рамка");
    let mut h = posed(&folder, &[0]);
    run(&mut h, Command::ToolBox);
    let place = |h: &Harness<App>, bone| h.state().bone_place(bone).unwrap();
    let (low, high) = (place(&h, 1), place(&h, 2));
    let from = high + vec2(-40.0, -15.0);
    press(&mut h, from, Modifiers::NONE);
    h.hover_at(pos2(high.x + 40.0, high.y + 10.0));
    h.step();
    assert_eq!(chosen(&h), (vec![2], Some(0)), "кость физики выбрана, пока рамку тянут");
    h.hover_at(low + vec2(40.0, 10.0));
    h.step();
    assert_eq!(chosen(&h).0, [1, 2]);
    assert!(painted(&mut h, [0, 0, 255]) > 60, "рамка синяя");
    shot_of(&mut h, "рамка");
    release(&mut h, low + vec2(40.0, 10.0), Modifiers::NONE);
    assert_eq!(chosen(&h), (vec![1, 2], None), "активной больше нет");
    // Одна кость становится активной; Ctrl прежний выбор не бережёт, а Shift бережёт.
    let around = |h: &mut Harness<App>, at: Pos2, modifiers| {
        press(h, at - vec2(20.0, 12.0), modifiers);
        h.hover_at(at + vec2(20.0, 12.0));
        h.step();
        release(h, at + vec2(20.0, 12.0), modifiers);
    };
    around(&mut h, low, Modifiers::COMMAND);
    assert_eq!(chosen(&h), (vec![1], Some(1)));
    let root = place(&h, 0);
    around(&mut h, root, Modifiers::SHIFT);
    assert_eq!(chosen(&h), (vec![0, 1], Some(1)));
    // Щелчок — пустая рамка.
    press(&mut h, root + vec2(60.0, 0.0), Modifiers::NONE);
    release(&mut h, root + vec2(60.0, 0.0), Modifiers::NONE);
    assert_eq!(chosen(&h), (vec![], None));
}

/// Активная, выбранные и незаписанные кости разного цвета, а при повороте видны только те, что поедут.
#[test]
fn marks_tell_the_active_chosen_and_changed_bones() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("метки");
    let mut h = posed(&folder, &[0, 1]);
    h.state_mut().studio_mut().project.settings.physics = mmd_scene::PhysicsMode::Never;
    h.state_mut().studio_mut().model_mut().unwrap().now.changed[2] = true;
    (0..2).for_each(|_| h.step());
    shot_of(&mut h, "метки");
    let marks = |h: &mut Harness<App>| [ACTIVE, CHOSEN, CHANGED, USUAL].map(|c| painted(h, c) > 20);
    assert_eq!(marks(&mut h), [true, true, true, false]);
    choose_bones(&mut h, &[0]);
    assert_eq!(marks(&mut h), [true, false, true, true]);
    choose_bones(&mut h, &[0, 1]);
    run(&mut h, Command::ToolRotate);
    assert_eq!(marks(&mut h), [true, true, false, false]);
    shot_of(&mut h, "метки при повороте");
}

/// Камера, которую крутят правой кнопкой, не прячет ни меток, ни рукоятки; сама рукоятка в руке не видна.
#[test]
fn the_handle_stays_while_the_camera_turns() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("рукоятка");
    let mut h = posed(&folder, &[0]);
    run(&mut h, Command::ToolMove);
    // Светлая сердцевина правой стрелки на красной ткани модели.
    let arrow = |h: &mut Harness<App>| {
        let at = h.state().bone_place(0).unwrap() + vec2(30.0, 0.0);
        let scale = h.ctx.pixels_per_point();
        let image = h.render().unwrap();
        (0..5).any(|dy| image.get_pixel((at.x * scale) as u32, (at.y * scale) as u32 + 2 - dy).0[1] > 180)
    };
    assert!(arrow(&mut h));
    let away = h.state().picture().unwrap().left_top() + vec2(80.0, 80.0);
    h.hover_at(away);
    h.step();
    button(&mut h, away, egui::PointerButton::Secondary, true, Modifiers::NONE);
    h.hover_at(away + vec2(0.0, 30.0));
    (0..2).for_each(|_| h.step());
    assert!(painted(&mut h, ACTIVE) > 20 && arrow(&mut h), "камера крутится");
    button(&mut h, away + vec2(0.0, 30.0), egui::PointerButton::Secondary, false, Modifiers::NONE);
    let palm = h.state().bone_place(0).unwrap();
    h.hover_at(palm);
    h.step();
    button(&mut h, palm, egui::PointerButton::Primary, true, Modifiers::NONE);
    h.hover_at(palm + vec2(20.0, 0.0));
    (0..2).for_each(|_| h.step());
    assert!(!arrow(&mut h), "рукоятки в руке не видно");
    assert!(painted(&mut h, ACTIVE) > 20, "а метка кости на месте");
    button(&mut h, palm + vec2(20.0, 0.0), egui::PointerButton::Primary, false, Modifiers::NONE);
}

/// Над значками в углу у активной кости видны три её оси.
#[test]
fn corner_signs_show_the_axes_of_the_bone() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("оси");
    let mut h = posed(&folder, &[0]);
    run(&mut h, Command::ViewFront);
    h.state_mut().studio_mut().project.camera_now.rotation = Vec3::new(0.5, 0.6, 0.0);
    let picture = h.state().picture().unwrap();
    let sign = picture.right_bottom() - vec2(73.0, 68.0) * (picture.width() / 1141.0);
    let axes = |h: &mut Harness<App>| [[255, 0, 9], [10, 255, 0], [0, 11, 255]].map(|c| painted(h, c) > 8);
    h.hover_at(picture.left_top() + vec2(80.0, 80.0));
    (0..2).for_each(|_| h.step());
    assert_eq!(axes(&mut h), [false; 3]);
    h.hover_at(sign);
    (0..2).for_each(|_| h.step());
    shot_of(&mut h, "оси кости");
    assert_eq!(axes(&mut h), [true; 3]);
    h.drag_at(sign);
    h.step();
    h.hover_at(sign - vec2(0.0, 30.0));
    (0..2).for_each(|_| h.step());
    assert_eq!(axes(&mut h), [true; 3], "и пока значок тянут");
    h.drop_at(sign - vec2(0.0, 30.0));
    h.step();
    choose_bones(&mut h, &[]);
    h.hover_at(sign);
    (0..2).for_each(|_| h.step());
    assert_eq!(axes(&mut h), [false; 3], "без активной кости осей нет");
}

/// Рукоятка и значки в углу крутят одну активную кость, а выбранный ребёнок сдвигается вместе с родителем один раз.
#[test]
fn dragging_changes_the_active_bone_and_not_its_children() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("дети");
    let mut h = posed(&folder, &[0, 1]);
    let now = |h: &Harness<App>, bone: usize| h.state().studio().model().unwrap().now.bones[bone];
    let centre = h.state().bone_place(0).unwrap();
    run(&mut h, Command::ToolMove);
    pull(&mut h, centre, centre + vec2(30.0, 0.0));
    assert!(now(&h, 0).position.x > 0.5 && now(&h, 1).position == Vec3::ZERO);
    run(&mut h, Command::ToolRotate);
    let centre = h.state().bone_place(0).unwrap();
    pull(&mut h, centre + vec2(40.0, 0.0), centre + vec2(0.0, 40.0));
    let turned = |h: &Harness<App>, bone| now(h, bone).rotation.to_axis_angle().1.to_degrees();
    assert!((turned(&h, 0) - 90.0).abs() < 3.0 && turned(&h, 1) < 0.01);
    // Значки в углу с лишней выбранной костью серые.
    choose_bones(&mut h, &[0]);
    let before = now(&h, 0).rotation;
    let picture = h.state().picture().unwrap();
    let sign = picture.right_bottom() - vec2(73.0, 68.0) * (picture.width() / 1141.0);
    pull(&mut h, sign, sign - vec2(0.0, 30.0));
    assert!(now(&h, 0).rotation.angle_between(before) > 0.1 && turned(&h, 1) < 0.01);
}

/// Значок вращения вокруг Y в углу картинки и значок сдвига вдоль неё.
fn corner_signs(h: &Harness<App>) -> [Pos2; 2] {
    let picture = h.state().picture().unwrap();
    [68.0, 26.0].map(|y| picture.right_bottom() - vec2(73.0, y) * (picture.width() / 1141.0))
}

fn cursor_at(h: &mut Harness<App>, at: Pos2) -> egui::CursorIcon {
    h.hover_at(at);
    (0..2).for_each(|_| h.step());
    h.output().platform_output.cursor_icon
}

/// Кость 0 — IK, кость 2 — звено, кость 1 тянут к цели.
fn with_ik(h: &mut Harness<App>) {
    menus::remodel(h, |pmx| {
        pmx.rigid_bodies.clear();
        pmx.bones[0].flags |= BoneFlags::IK;
        pmx.bones[0].ik.target = 1;
        pmx.bones[0].ik.links = vec![mmd_format::pmx::IkLink { bone: 2, limit: None }];
    });
    h.state_mut().studio_mut().model_mut().unwrap().now.show.ik = vec![true];
    (0..3).for_each(|_| h.step());
}

/// От включённого IK к его кости идёт чёрная линия, а выключенный не красит и хвосты своих звеньев.
#[test]
fn a_working_ik_is_tied_to_its_bone() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("линия IK");
    let mut h = posed(&folder, &[]);
    h.state_mut().studio_mut().project.settings.physics = mmd_scene::PhysicsMode::Never;
    with_ik(&mut h);
    let blacks = |h: &mut Harness<App>| {
        let (low, high) = (h.state().bone_place(0).unwrap(), h.state().bone_place(1).unwrap());
        let scale = h.ctx.pixels_per_point();
        let image = h.render().unwrap();
        // Ниже хвоста самой кости: ближе к ней линию накрывают метка и хвост.
        let y = ((low.y * 0.3 + high.y * 0.7) * scale) as u32;
        (0..7).any(|dx| image.get_pixel((low.x * scale) as u32 + dx - 3, y).0[..3].iter().all(|c| *c < 110))
    };
    shot_of(&mut h, "линия IK");
    assert!(blacks(&mut h));
    let orange = |h: &mut Harness<App>| painted(h, [255, 155, 0]);
    let working = orange(&mut h);
    h.state_mut().studio_mut().model_mut().unwrap().now.show.ik = vec![false];
    (0..2).for_each(|_| h.step());
    assert!(!blacks(&mut h) && orange(&mut h) < working);
    h.state_mut().studio_mut().model_mut().unwrap().now.show.ik = vec![true];
    run(&mut h, Command::ToolRotate);
    assert!(!blacks(&mut h), "при повороте линии нет");
}

/// Кость, которую нельзя сдвинуть, только вращают; с лишними выбранными костями серое и то и другое.
#[test]
fn signs_and_buttons_follow_what_the_bone_can_do() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("умения");
    let mut h = posed(&folder, &[1]);
    let buttons =
        |h: &Harness<App>| ["вращать", "сдвиг"].map(|label| !h.get_by_role_and_label(Role::Button, label).accesskit_node().is_disabled());
    let signs = |h: &mut Harness<App>| corner_signs(h).map(|at| cursor_at(h, at) == egui::CursorIcon::PointingHand);
    assert_eq!((buttons(&h), signs(&mut h)), ([true; 2], [true; 2]));
    menus::remodel(&mut h, |pmx| pmx.bones[1].flags = BoneFlags(pmx.bones[1].flags.0 & !BoneFlags::MOVABLE.0));
    run(&mut h, Command::ToolMove);
    assert_eq!((buttons(&h), signs(&mut h)), ([true, false], [true, false]));
    assert!(h.state().checked(Command::ToolRotate) == Some(true), "вместо сдвига включился поворот");
    // Серый значок не тянется и отмены не оставляет.
    let now = |h: &Harness<App>| h.state().studio().model().unwrap().now.bones[1];
    let (before, sign) = (now(&h), corner_signs(&h)[1]);
    let undo = h.state().enabled(Command::Undo);
    pull(&mut h, sign, sign - vec2(0.0, 30.0));
    assert!(now(&h) == before && h.state().enabled(Command::Undo) == undo);
    choose_bones(&mut h, &[]);
    assert_eq!((buttons(&h), signs(&mut h)), ([false; 2], [false; 2]));
    choose_bones(&mut h, &[0, 1]);
    assert_eq!((buttons(&h), signs(&mut h)), ([false; 2], [false; 2]));
    // Со включённой в выбор костью IK двигают и крутят все вместе.
    menus::remodel(&mut h, |pmx| {
        pmx.bones[0].flags |= BoneFlags::IK;
        pmx.bones[1].flags |= BoneFlags::MOVABLE;
    });
    choose_bones(&mut h, &[1, 0]);
    assert_eq!((buttons(&h), signs(&mut h)), ([true; 2], [true; 2]));
}

/// Пока модель играет, кости не берутся и значки в углу не отвечают, а камера слушается.
#[test]
fn a_playing_model_leaves_only_the_camera() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("на ходу");
    let mut h = posed(&folder, &[1]);
    menus::play(&mut h);
    let [sign, _] = corner_signs(&h);
    assert_ne!(cursor_at(&mut h, sign), egui::CursorIcon::PointingHand);
    let root = h.state().bone_place(0).unwrap();
    press(&mut h, root, Modifiers::NONE);
    release(&mut h, root, Modifiers::NONE);
    assert_eq!(chosen(&h), (vec![1], Some(1)));
    let local = h.state().checked(Command::LocalAxes);
    let words = sign - vec2(0.0, 39.0) * (h.state().picture().unwrap().width() / 1141.0);
    press(&mut h, words, Modifiers::NONE);
    release(&mut h, words, Modifiers::NONE);
    assert_eq!(h.state().checked(Command::LocalAxes), local);
    let camera = |h: &Harness<App>| h.state().studio().project.camera_now.rotation;
    let (before, away) = (camera(&h), h.state().picture().unwrap().left_top() + vec2(80.0, 80.0));
    h.hover_at(away);
    button(&mut h, away, egui::PointerButton::Secondary, true, Modifiers::NONE);
    h.hover_at(away + vec2(40.0, 30.0));
    (0..2).for_each(|_| h.step());
    button(&mut h, away + vec2(40.0, 30.0), egui::PointerButton::Secondary, false, Modifiers::NONE);
    assert_ne!(camera(&h), before);
}

/// Над лупой и стрелками указатель — рука, а пока их тянут, его не видно.
#[test]
fn the_pointer_hides_while_the_camera_signs_are_dragged() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("лупа");
    let mut h = posed(&folder, &[0]);
    let picture = h.state().picture().unwrap();
    assert_ne!(cursor_at(&mut h, picture.left_top() + vec2(60.0, 60.0)), egui::CursorIcon::PointingHand);
    // Полоса со значками стоит над местом картинки, которое шире самой картинки.
    let hot = (0..40)
        .map(|i| pos2(1584.0 - 48.0, 21.0 + i as f32))
        .find(|at| cursor_at(&mut h, *at) == egui::CursorIcon::PointingHand)
        .expect("лупа нашлась");
    let glass = hot + vec2(0.0, 10.0);
    let scale = h.ctx.pixels_per_point();
    let middle = h.render().unwrap().get_pixel((glass.x * scale) as u32, (glass.y * scale) as u32).0;
    assert!(middle[2] > middle[0] + 50, "стекло лупы голубое: {middle:?}");
    let far = |h: &Harness<App>| h.state().studio().project.camera_now.distance;
    let before = far(&h);
    press(&mut h, glass, Modifiers::NONE);
    assert_eq!(cursor_at(&mut h, glass + vec2(0.0, 30.0)), egui::CursorIcon::None);
    assert!(far(&h) < before);
    release(&mut h, glass + vec2(0.0, 30.0), Modifiers::NONE);
    assert_eq!(cursor_at(&mut h, glass), egui::CursorIcon::PointingHand);
}

/// Второй щелчок правой кнопкой переключает «выбор» и переносит указатель к значкам в углу, а от них — к шкале.
#[test]
fn a_double_right_click_throws_the_pointer() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("прыжок");
    let mut h = posed(&folder, &[0]);
    run(&mut h, Command::ToolSelect);
    if h.state().checked(Command::ToolSelect) != Some(true) {
        run(&mut h, Command::ToolSelect);
    }
    let thrown = |h: &mut Harness<App>, at: Pos2| {
        rest(h);
        h.hover_at(at);
        h.step();
        for pressed in [true, false, true, false] {
            button(h, at, egui::PointerButton::Secondary, pressed, Modifiers::NONE);
        }
        h.output().viewport_output[&egui::ViewportId::ROOT].commands.iter().find_map(|c| match c {
            egui::ViewportCommand::CursorPosition(at) => Some(*at),
            _ => None,
        })
    };
    let picture = h.state().picture().unwrap();
    let k = unit(&h);
    let (away, corner) = (picture.left_top() + vec2(80.0, 80.0), picture.right_bottom() - vec2(110.0, 65.0) * k);
    let select = |h: &Harness<App>| h.state().checked(Command::ToolSelect) == Some(true);
    assert!(thrown(&mut h, away).unwrap().distance(corner) < 0.01 && !select(&h));
    assert_eq!(thrown(&mut h, away), None, "далеко от угла указатель остаётся");
    assert!(select(&h));
    thrown(&mut h, away);
    assert_eq!(thrown(&mut h, corner), Some(pos2(40.0, 170.0)));
    assert!(select(&h));
}

/// Правая кнопка, которую держат на картинке, подсвечивает строку камеры ещё до движения.
#[test]
fn holding_the_right_button_touches_the_camera() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("строка камеры");
    let mut h = posed(&folder, &[0]);
    run(&mut h, Command::ToStage);
    h.state_mut().studio_mut().stage_rows.clear();
    let away = h.state().picture().unwrap().left_top() + vec2(80.0, 80.0);
    h.hover_at(away);
    h.step();
    button(&mut h, away, egui::PointerButton::Secondary, true, Modifiers::NONE);
    h.step();
    assert_eq!(h.state().studio().stage_rows, [mmd_scene::Channel::Camera]);
    button(&mut h, away, egui::PointerButton::Secondary, false, Modifiers::NONE);
}

/// Картинка в отдельном окне уносит с собой свои полосы: в главном остаётся шкала во всю ширину.
#[test]
fn the_separate_window_takes_the_picture_away() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("унесли");
    let mut h = posed(&folder, &[0]);
    let split = h.state().settings().split;
    run(&mut h, Command::SeparateWindow);
    (0..3).for_each(|_| h.step());
    shot_of(&mut h, "отдельное окно");
    let picture = h.state().picture().unwrap();
    assert!(picture.width() < 771.0, "картинка одна, в окне 770×480: {picture}");
    assert_eq!(h.query_all_by_role_and_label(Role::Button, "к сцене").count(), 1);
    // Там, где был разделитель, тянуть нечего.
    pull(&mut h, pos2(1581.0, 400.0), pos2(900.0, 400.0));
    assert_eq!(h.state().settings().split, split);
    // Колесо в этом окне приближает камеру, но строки не подсвечивает.
    run(&mut h, Command::ToStage);
    h.state_mut().studio_mut().stage_rows.clear();
    let before = h.state().studio().project.camera_now.distance;
    let middle = h.state().picture().unwrap().center();
    h.hover_at(middle);
    h.step();
    h.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Line,
        delta: vec2(0.0, 1.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
        modifiers: Modifiers::NONE,
    });
    (0..2).for_each(|_| h.step());
    assert_ne!(h.state().studio().project.camera_now.distance, before);
    assert!(h.state().studio().stage_rows.is_empty());
    run(&mut h, Command::SeparateWindow);
    assert!(h.state().picture().unwrap().width() > 771.0);
    let place = written(&folder).apart.expect("место окна запомнено");
    assert_eq!((place.size, place.maximized), ([770.0, 480.0], false));
}

/// Единица, которой MMD меряет место значков в углу.
fn unit(h: &Harness<App>) -> f32 {
    h.state().picture().unwrap().width() * 1.2 / 1280.0
}

fn camera(h: &Harness<App>) -> mmd_scene::CameraValue {
    h.state().studio().project.camera_now
}

/// Кость модели, за которой следит камера сцены.
fn follow(h: &mut Harness<App>, distance: f32) {
    let studio = h.state_mut().studio_mut();
    let model = studio.project.models[0].id;
    let camera = &mut studio.project.camera_now;
    (camera.follow, camera.target, camera.distance) = (Some(mmd_scene::BoneRef { model, bone: 0 }), Vec3::ZERO, distance);
    (0..2).for_each(|_| h.step());
}

/// Потянуть кнопкой, держа клавиши, на столько точек.
fn tug(h: &mut Harness<App>, at: Pos2, which: egui::PointerButton, by: egui::Vec2, modifiers: Modifiers) {
    rest(h);
    h.hover_at(at);
    h.event(egui::Event::ModifiersChanged(modifiers));
    h.step();
    button(h, at, which, true, modifiers);
    for part in [0.5, 1.0] {
        h.hover_at(at + by * part);
        h.step();
    }
    button(h, at + by, which, false, modifiers);
    h.event(egui::Event::ModifiersChanged(Modifiers::NONE));
    (0..2).for_each(|_| h.step());
}

/// Середина лупы над картинкой; стрелки — правее на 28 точек.
fn glass(h: &mut Harness<App>) -> Pos2 {
    let hot = (0..40)
        .map(|i| pos2(1584.0 - 48.0, 21.0 + i as f32))
        .find(|at| cursor_at(h, *at) == egui::CursorIcon::PointingHand)
        .expect("лупа нашлась");
    hot + vec2(0.0, 10.0)
}

/// О слежении за костью говорят белым, а на попытку повернуть вид — ещё и красным поверх белого.
#[test]
fn the_trace_mode_reproaches_in_red() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("упрёк");
    let mut h = posed(&folder, &[0]);
    h.state_mut().studio_mut().project.settings.tracking = true;
    follow(&mut h, -45.0);
    // Точки такого цвета в полосе над картинкой.
    let strip = |h: &mut Harness<App>, near: fn([u8; 4]) -> bool| {
        let (view, scale) = (h.state().picture().unwrap(), h.ctx.pixels_per_point());
        let inside = |y: u32| (view.top() - 24.0..view.top()).contains(&(y as f32 / scale));
        h.render().unwrap().enumerate_pixels().filter(|(_, y, p)| inside(*y) && near(p.0)).count()
    };
    let red = |p: [u8; 4]| p[0] > 240 && p[1] < 90 && p[2] < 90;
    let pink = |p: [u8; 4]| p[0] > 245 && p[1].abs_diff(170) < 6 && p[2].abs_diff(170) < 6;
    shot_of(&mut h, "следит за костью");
    assert_eq!((strip(&mut h, red), strip(&mut h, pink)), (0, 0));
    let away = h.state().picture().unwrap().left_top() + vec2(80.0, 80.0);
    h.hover_at(away);
    h.step();
    button(&mut h, away, egui::PointerButton::Secondary, true, Modifiers::NONE);
    h.hover_at(away + vec2(30.0, 0.0));
    (0..2).for_each(|_| h.step());
    shot_of(&mut h, "следит за костью, упрёк");
    assert!(strip(&mut h, red) > 40);
    button(&mut h, away, egui::PointerButton::Secondary, false, Modifiers::NONE);
    (0..2).for_each(|_| h.step());
    assert_eq!(strip(&mut h, red), 0);
}

/// Shift и Ctrl меняют дело правой кнопки на ходу, и у модели Shift важнее.
#[test]
fn keys_change_the_right_button_on_the_way() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("клавиши на ходу");
    let mut h = posed(&folder, &[0]);
    let mut at = h.state().picture().unwrap().left_top() + vec2(80.0, 80.0);
    h.hover_at(at);
    h.step();
    button(&mut h, at, egui::PointerButton::Secondary, true, Modifiers::NONE);
    // Что изменилось: поворот, расстояние, место.
    let mut part = |h: &mut Harness<App>, modifiers: Modifiers| {
        h.event(egui::Event::ModifiersChanged(modifiers));
        h.step();
        let before = camera(h);
        at += vec2(0.0, 20.0);
        h.hover_at(at);
        h.step();
        let now = camera(h);
        (now.rotation != before.rotation, now.distance != before.distance, now.target.distance(before.target))
    };
    let (turned, _, _) = part(&mut h, Modifiers::NONE);
    assert!(turned);
    let (turned, zoomed, moved) = part(&mut h, Modifiers::COMMAND);
    assert!(!turned && zoomed && moved < 1e-4);
    for keys in [Modifiers::SHIFT, Modifiers::SHIFT | Modifiers::COMMAND] {
        let (turned, zoomed, moved) = part(&mut h, keys);
        assert!(!turned && !zoomed && (moved - 2.0).abs() < 1e-3, "{keys:?}: {moved}");
    }
    assert!(part(&mut h, Modifiers::NONE).0);
    button(&mut h, at, egui::PointerButton::Secondary, false, Modifiers::NONE);
    // У камеры Shift ничего не значит.
    run(&mut h, Command::ToStage);
    let before = camera(&h);
    tug(&mut h, at, egui::PointerButton::Secondary, vec2(20.0, 0.0), Modifiers::SHIFT);
    assert!(camera(&h).rotation != before.rotation && camera(&h).target == before.target);
}

/// Ctrl замедляет лупу только у следящей камеры, а сдвигается та тем медленнее, чем ближе к кости.
#[test]
fn a_following_camera_has_its_own_speeds() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("скорости");
    let mut h = posed(&folder, &[0]);
    run(&mut h, Command::ToStage);
    let left = egui::PointerButton::Primary;
    let at = glass(&mut h);
    let near = |a: f32, b: f32| assert!((a - b).abs() < b.abs() * 0.01 + 1e-5, "{a} вместо {b}");
    let pulled = |h: &mut Harness<App>, keys| {
        let before = camera(h).distance;
        tug(h, at, left, vec2(0.0, 20.0), keys);
        before - camera(h).distance
    };
    near(pulled(&mut h, Modifiers::NONE), 2.0);
    near(pulled(&mut h, Modifiers::COMMAND), 2.0);
    near(pulled(&mut h, Modifiers::SHIFT), 20.0);
    follow(&mut h, -45.0);
    near(pulled(&mut h, Modifiers::COMMAND), 0.2);
    let middle = h.state().picture().unwrap().center();
    for (distance, far) in [(-0.2, 10.0), (-0.5, 1.0), (-4.0, 4.0), (-45.0, 45.0)] {
        for (at, which) in [(middle, egui::PointerButton::Middle), (at + vec2(28.0, 0.0), left)] {
            follow(&mut h, distance);
            let fov = camera(&h).fov;
            tug(&mut h, at, which, vec2(-20.0, 0.0), Modifiers::NONE);
            near(camera(&h).target.x, 20.0 * far * fov * 2e-5);
        }
    }
}

/// Значки в углу отвечают в тех же прямоугольниках, что и в MMD.
#[test]
fn corner_signs_answer_where_mmd_listens() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("зоны значков");
    let mut h = posed(&folder, &[]);
    run(&mut h, Command::ToStage);
    let (end, k) = (h.state().picture().unwrap().right_bottom(), unit(&h));
    let mut hot = |x: f32, y: f32| cursor_at(&mut h, end - vec2(x, y) * k) == egui::CursorIcon::PointingHand;
    for right in [127.0, 86.0, 48.0] {
        for bottom in [80.0, 40.0] {
            assert!(hot(right - 1.5, bottom - 1.5) && hot(right - 33.5, bottom - 28.5), "{right} {bottom}");
            assert!(!hot(right + 1.5, bottom - 15.0) && !hot(right - 36.5, bottom - 15.0), "{right} {bottom}");
            assert!(!hot(right - 15.0, bottom - 31.5), "{right} {bottom}");
        }
    }
}

/// Буквы у чисел — кнопки: щелчок обнуляет одно число.
#[test]
fn letters_beside_the_numbers_put_zero() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("обнуление");
    let mut h = posed(&folder, &[0]);
    h.state_mut().studio_mut().model_mut().unwrap().now.bones[0].position = Vec3::new(1.0, 2.0, 3.0);
    (0..2).for_each(|_| h.step());
    let place = |h: &Harness<App>| h.state().studio().model().unwrap().now.bones[0].position;
    click(&mut h, "место Y");
    assert_eq!(place(&h), Vec3::new(1.0, 0.0, 3.0));
    run(&mut h, Command::Undo);
    assert_eq!(place(&h), Vec3::new(1.0, 2.0, 3.0));
    run(&mut h, Command::ToStage);
    h.state_mut().studio_mut().stage_rows.clear();
    click(&mut h, "расстояние");
    assert_eq!(camera(&h).distance, 0.0);
    assert_eq!(h.state().studio().stage_rows, [mmd_scene::Channel::Camera]);
}

/// Без активной кости в полях прочерк, набранное и кнопки не действуют, а в заголовке одна модель.
#[test]
fn fields_are_dashed_without_an_active_bone() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("прочерк");
    let mut h = posed(&folder, &[0]);
    let shown = |h: &Harness<App>, name: &str| h.get_by_role_and_label(Role::TextInput, name).accesskit_node().value().unwrap();
    let names = ["место X", "место Y", "место Z", "угол X", "угол Y", "угол Z"];
    assert!(names.iter().all(|n| shown(&h, n) != "-----"));
    choose_bones(&mut h, &[]);
    shot_of(&mut h, "прочерк");
    assert!(names.iter().all(|n| shown(&h, n) == "-----"));
    let pose = |h: &Harness<App>| h.state().studio().model().unwrap().now.bones.clone();
    let (before, able) = (pose(&h), h.state().studio().can_undo());
    enter(&mut h, "место X", "5");
    click(&mut h, "угол Y");
    assert!(pose(&h) == before && h.state().studio().can_undo() == able);
    assert_eq!(shown(&h, "место X"), "-----");
    choose_bones(&mut h, &[0]);
    assert_eq!(shown(&h, "место X"), "0.00");
}

/// С Ctrl лупа и стрелки растягивают и двигают фоновую картинку, с Shift — видео, а камера стоит.
#[test]
fn the_glass_and_arrows_move_the_background() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("фон мышью");
    let mut h = posed(&folder, &[0]);
    let ctx = h.ctx.clone();
    let film = folder.file("фон.avi");
    h.state_mut().studio_mut().project.settings.size = [320, 180];
    h.state_mut().record(&film, 0..=2, 30).unwrap();
    for _ in 0..2000 {
        h.step();
        if !h.state().is_recording() {
            break;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    let picture = folder.file("фон.png");
    image::RgbImage::from_pixel(400, 200, image::Rgb([20, 200, 40])).save(&picture).unwrap();
    h.state_mut().answer = Some(picture);
    h.state_mut().run(Command::LoadBackPicture, &ctx);
    (0..3).for_each(|_| h.step());
    let at = glass(&mut h);
    let arrows = at + vec2(28.0, 0.0);
    let left = egui::PointerButton::Primary;
    let set = |h: &Harness<App>| h.state().studio().project.settings.clone();
    let (before, still, k) = (set(&h).picture, camera(&h), unit(&h));
    assert!(before.path.is_some(), "картинка загрузилась");
    let close = |a: i32, b: f32| assert!((a as f32 - b).abs() <= 3.0, "{a} вместо {b}");
    tug(&mut h, arrows, left, vec2(20.0, 10.0), Modifiers::COMMAND);
    let moved = set(&h).picture;
    close(moved.x - before.x, 100.0 * k);
    close(moved.y - before.y, 50.0 * k);
    assert_eq!(moved.scale, before.scale);
    tug(&mut h, at, left, vec2(0.0, 20.0), Modifiers::COMMAND);
    let grown = set(&h).picture;
    assert!((moved.scale - grown.scale - 200.0 * k / 400.0).abs() < 1e-3, "{} после {}", grown.scale, moved.scale);
    close(grown.x - moved.x, 100.0 * k);
    close(grown.y - moved.y, 50.0 * k);
    assert_eq!(camera(&h), still, "камера на месте");
    shot_of(&mut h, "фон мышью");
    // Видео ещё нет: Shift только ускоряет камеру.
    tug(&mut h, at, left, vec2(0.0, 2.0), Modifiers::SHIFT);
    assert_ne!(camera(&h).distance, still.distance);
    assert_eq!(set(&h).picture, grown);

    h.state_mut().answer = Some(film);
    h.state_mut().run(Command::LoadBackVideo, &ctx);
    (0..3).for_each(|_| h.step());
    let (before, still) = (set(&h).video, camera(&h));
    assert!(before.path.is_some(), "видео загрузилось");
    tug(&mut h, arrows, left, vec2(20.0, 10.0), Modifiers::SHIFT);
    let moved = set(&h).video;
    assert_eq!((moved.x - before.x, moved.y - before.y, moved.scale), (100, 50, before.scale));
    tug(&mut h, at, left, vec2(0.0, -20.0), Modifiers::SHIFT);
    let grown = set(&h).video;
    assert!((grown.scale - moved.scale - 0.2).abs() < 1e-4);
    assert_eq!((grown.x - moved.x, grown.y - moved.y), (-32, -18));
    assert_eq!((camera(&h), set(&h).picture.x), (still, set(&h).picture.x));
}

/// Значки камеры тянутся без шага отмены, а значки кости — с ним.
#[test]
fn camera_signs_leave_nothing_to_undo() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("отмена камеры");
    let mut h = posed(&folder, &[0]);
    run(&mut h, Command::ToStage);
    let [sign, _] = corner_signs(&h);
    let (before, able) = (camera(&h), h.state().studio().can_undo());
    pull(&mut h, sign, sign - vec2(0.0, 30.0));
    assert_ne!(camera(&h), before);
    assert_eq!((able, h.state().studio().can_undo()), (false, false));
    run(&mut h, Command::NextTarget);
    choose_bones(&mut h, &[0]);
    pull(&mut h, sign, sign - vec2(0.0, 30.0));
    assert!(h.state().studio().can_undo());
}
