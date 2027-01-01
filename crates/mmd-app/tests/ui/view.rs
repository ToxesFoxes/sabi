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
    let before = now(&h, 0).rotation;
    let picture = h.state().picture().unwrap();
    let sign = picture.right_bottom() - vec2(73.0, 68.0) * (picture.width() / 1141.0);
    pull(&mut h, sign, sign - vec2(0.0, 30.0));
    assert!(now(&h, 0).rotation.angle_between(before) > 0.1 && turned(&h, 1) < 0.01);
}
