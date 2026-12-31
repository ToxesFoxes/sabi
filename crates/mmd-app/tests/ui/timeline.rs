//! Прежний вид Sabi Dance ведёт себя как MMD: timeline.

use super::*;
use mmd_scene::{Channel, RangeKind};

const LIST: &str = "что выбирать";

/// Кадры выбранных ключей строки.
fn chosen(h: &Harness<App>, channel: Channel) -> Vec<u32> {
    h.state().studio().lane(channel).unwrap().frames().filter(|(_, on)| *on).map(|(f, _)| f).collect()
}

fn listed(h: &Harness<App>) -> String {
    h.get_by_role_and_label(Role::ComboBox, LIST).accesskit_node().value().unwrap_or_default()
}

/// Все строки списка рядом с кнопкой «отрезок»; список остаётся закрытым.
fn list(h: &mut Harness<App>) -> Vec<String> {
    let before: Vec<String> = h.query_all_by_role(Role::Button).filter_map(|n| n.accesskit_node().label()).collect();
    h.get_by_role_and_label(Role::ComboBox, LIST).click();
    (0..3).for_each(|_| h.step());
    let mut all: Vec<String> = h.query_all_by_role(Role::Button).filter_map(|n| n.accesskit_node().label()).collect();
    for old in before {
        let at = all.iter().position(|l| *l == old).unwrap();
        all.remove(at);
    }
    h.key_press(Key::Escape);
    (0..3).for_each(|_| h.step());
    all
}

fn pick(h: &mut Harness<App>, item: &str) {
    h.get_by_role_and_label(Role::ComboBox, LIST).click();
    (0..2).for_each(|_| h.step());
    click(h, item);
    assert_eq!(listed(h), item);
}

/// Ключи всех костей и морфов на кадре.
fn write(h: &mut Harness<App>, frame: f32) {
    let studio = h.state_mut().studio_mut();
    studio.seek(frame);
    studio.select_bones(|_| true, false);
    studio.register_bones(None);
    studio.register_all_morphs();
    studio.register_show();
    studio.clear_key_selection();
    (0..2).for_each(|_| h.step());
}

#[test]
fn the_list_of_rows_is_that_of_mmd() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("список строк");
    let mut h = with_model(&folder, Look::Legacy);
    assert_eq!(listed(&h), "выбранные кости");
    let names = [
        "все ключи",
        "center",
        "показ, IK и OP",
        "выбранные кости",
        "выбранное лицо",
        "всё лицо",
        "blink",
        "a",
        "trouble",
        "tears",
        "все кости",
        "head",
        "hair",
    ];
    assert_eq!(list(&mut h), names);
    pick(&mut h, "все кости");
    // У сцены список свой и каждый раз начинается с камеры, а строка модели остаётся за ней.
    run(&mut h, Command::ToStage);
    assert_eq!((listed(&h), list(&mut h)), ("камера".into(), ["камера", "свет", "тени", "тяжесть"].map(String::from).to_vec()));
    pick(&mut h, "тени");
    run(&mut h, Command::NextTarget);
    assert_eq!(listed(&h), "все кости");
    run(&mut h, Command::ToStage);
    assert_eq!(listed(&h), "камера");
}

#[test]
fn the_buttons_under_the_old_timeline_choose_keys_as_mmd_does() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("кнопки шкалы");
    let mut h = with_model(&folder, Look::Legacy);
    write(&mut h, 5.0);
    write(&mut h, 9.0);
    h.state_mut().studio_mut().seek(0.0);
    // «Столбец» идёт от выбранных ключей, а не от кадра и списка.
    h.state_mut().studio_mut().select_key(&[Channel::Bone(1)], 5, false);
    click(&mut h, "столбец");
    assert_eq!((chosen(&h, Channel::Bone(2)), chosen(&h, Channel::Morph(3)), chosen(&h, Channel::Show)), (vec![5], vec![5], vec![5]));
    // Пустые поля — нули; выбор прочих строк остаётся.
    pick(&mut h, "все кости");
    click(&mut h, "отрезок");
    assert_eq!((chosen(&h, Channel::Bone(2)), chosen(&h, Channel::Morph(3))), (vec![0], vec![5]));
    enter(&mut h, "от кадра", "4");
    click(&mut h, "отрезок");
    assert!(chosen(&h, Channel::Bone(2)).is_empty(), "«до» пусто: отрезок от 4 до 0");
    enter(&mut h, "до кадра", "9");
    click(&mut h, "отрезок");
    assert_eq!((chosen(&h, Channel::Bone(0)), chosen(&h, Channel::Show)), (vec![5, 9], vec![5]));
    // То же у пунктов меню.
    run(&mut h, Command::SelectMorphs);
    assert_eq!((chosen(&h, Channel::Bone(0)), chosen(&h, Channel::Morph(0))), (vec![5, 9], vec![0, 5, 9]));
}

#[test]
fn copy_and_revers_of_the_old_look_know_what_they_can_paste() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("зеркало");
    let mut h = with_model(&folder, Look::Legacy);
    let able = |h: &Harness<App>| [Command::PasteKeys, Command::PasteReversed].map(|c| h.state().enabled(c));
    write(&mut h, 5.0);
    let take = |h: &mut Harness<App>, kind| {
        h.state_mut().studio_mut().select_range(kind, 5, 5, false);
        run(h, Command::CopyKeys);
        h.state_mut().studio_mut().clear_key_selection();
    };
    take(&mut h, RangeKind::AllMorphs);
    assert_eq!(able(&h), [true, false]);
    take(&mut h, RangeKind::AllBones);
    assert_eq!(able(&h), [true, true]);
    run(&mut h, Command::CopyKeys);
    assert_eq!(able(&h), [false, false], "копия без выбранных ключей пуста");
    run(&mut h, Command::ToStage);
    h.state_mut().studio_mut().select_range(RangeKind::All, 0, 0, false);
    run(&mut h, Command::CopyKeys);
    assert_eq!(able(&h), [true, false], "у сцены отражать нечего");
}

fn scroll(h: &mut Harness<App>, at: Pos2, up: f32) {
    h.hover_at(at);
    h.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Line,
        delta: vec2(0.0, up),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
        modifiers: Modifiers::NONE,
    });
    (0..2).for_each(|_| h.step());
}

fn row(h: &Harness<App>) -> f32 {
    h.state().timeline_row()
}

#[test]
fn the_wheel_left_of_the_splitter_scrolls_the_rows() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("колесо строк");
    let mut h = with_model(&folder, Look::Legacy);
    // Едут «показ», лицо и «тело», по шагу в три строки: дальше последней не уйти.
    h.state_mut().studio_mut().model_mut().unwrap().open.fill(true);
    (0..2).for_each(|_| h.step());
    let far = |h: &Harness<App>| h.state().studio().project.camera_now.distance;
    let before = far(&h);
    for at in [pos2(200.0, 300.0), pos2(20.0, 20.0), pos2(300.0, 930.0)] {
        scroll(&mut h, at, -1.0);
        assert_eq!((row(&h), far(&h)), (3.0, before), "вниз над {at:?}");
        scroll(&mut h, at, 1.0);
        assert_eq!(row(&h), 0.0, "вверх над {at:?}");
    }
    (0..9).for_each(|_| scroll(&mut h, pos2(200.0, 300.0), -1.0));
    assert_eq!(row(&h), 8.0, "на месте первой едущей строки — последняя");
    scroll(&mut h, pos2(700.0, 930.0), 1.0);
    assert_eq!((row(&h), far(&h)), (8.0, before + 6.0), "справа колесо у камеры");
}

#[test]
fn a_box_of_the_old_timeline_starts_on_a_key_too() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("рамка с ключа");
    let mut h = with_model(&folder, Look::Legacy);
    write(&mut h, 5.0);
    write(&mut h, 9.0);
    let cells = h.get_by_role_and_label(Role::Unknown, "шкала кадров").rect();
    let at = |frame: f32, row: f32| cells.left_top() + vec2((frame + 0.8) * 13.0, (row + 0.5) * 14.0);
    pull(&mut h, at(5.0, 0.0), at(10.0, 1.0));
    assert_eq!((chosen(&h, Channel::Bone(0)), chosen(&h, Channel::Show)), (vec![5, 9], vec![5, 9]));
    // С выбранного ключа, как и раньше, ключи едут.
    pull(&mut h, at(9.0, 0.0), at(11.0, 0.0));
    assert_eq!(chosen(&h, Channel::Bone(0)), [7, 11]);
}

#[test]
fn a_touched_control_of_the_old_look_lights_its_row() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("подсветка строк");
    let mut h = with_model(&folder, Look::Legacy);
    run(&mut h, Command::ToStage);
    let (path, ctx) = (shield(&folder), h.ctx.clone());
    h.state_mut().open_file(&path, &ctx);
    wait(&mut h);
    let id = h.state().studio().accessory.unwrap();
    let rows = |h: &Harness<App>| h.state().studio().stage_rows.clone();
    assert_eq!(rows(&h), [Channel::Accessory(id)], "загруженный аксессуар");
    enter(&mut h, "место X", "3");
    assert_eq!(rows(&h), [Channel::Camera]);
    enter(&mut h, "свет R", "100");
    assert_eq!(rows(&h), [Channel::Light]);
    enter(&mut h, "дальность теней", "5000");
    assert_eq!(rows(&h), [Channel::Shadow]);
    enter(&mut h, "аксессуар X", "2");
    assert_eq!(rows(&h), [Channel::Accessory(id)]);
    enter(&mut h, "угол обзора", "40");
    assert_eq!(rows(&h), [Channel::Camera]);
    click(&mut h, "способ 2");
    assert_eq!(rows(&h), [Channel::Shadow]);
    click(&mut h, "сверху");
    assert_eq!(rows(&h), [Channel::Camera]);
    // Уже подсвеченная строка остаётся среди прочих.
    h.state_mut().studio_mut().stage_rows = vec![Channel::Camera, Channel::Light];
    scroll(&mut h, pos2(900.0, 400.0), 1.0);
    enter(&mut h, "свет G", "90");
    assert_eq!(rows(&h), [Channel::Camera, Channel::Light]);
    // Правая кнопка крутит камеру, средняя сдвигает её молча.
    for (button, lit) in [(egui::PointerButton::Middle, Channel::Light), (egui::PointerButton::Secondary, Channel::Camera)] {
        h.state_mut().studio_mut().stage_rows = vec![Channel::Light];
        let from = pos2(900.0, 400.0);
        for (at, pressed) in [(from, true), (from + vec2(40.0, 30.0), true), (from + vec2(40.0, 30.0), false)] {
            h.hover_at(at);
            if at == from || !pressed {
                h.event(egui::Event::PointerButton { pos: at, button, pressed, modifiers: Modifiers::NONE });
            }
            h.step();
        }
        assert_eq!(rows(&h), [lit], "{button:?}");
    }
    // Значки подсвечивают уже нажатием: в углу картинки — то, что они двигают, лупа — всегда камеру.
    let picture = h.state().picture().unwrap();
    let sign = picture.right_bottom() - vec2(115.0, 26.0) * (picture.width() / 1141.0);
    let press = |h: &mut Harness<App>, at: Pos2| {
        h.hover_at(at);
        h.step();
        h.drag_at(at);
        h.step();
        h.drop_at(at);
        (0..2).for_each(|_| h.step());
    };
    (0..2).for_each(|_| run(&mut h, Command::LocalAxes));
    press(&mut h, sign);
    assert_eq!(rows(&h), [Channel::Accessory(id)]);
    press(&mut h, pos2(1584.0 - 48.0, picture.top() - 12.0));
    assert_eq!(rows(&h), [Channel::Camera]);
    // Кнопка «загрузить» и при отказе от выбора файла возвращает строку камеры.
    h.state_mut().studio_mut().stage_rows = vec![Channel::Light];
    run(&mut h, Command::LoadAccessory);
    assert_eq!(rows(&h), [Channel::Camera]);
    // Правя модель, камеру подсвечивает только колесо.
    h.state_mut().studio_mut().stage_rows = vec![Channel::Light];
    run(&mut h, Command::NextTarget);
    run(&mut h, Command::ViewTop);
    assert_eq!(rows(&h), [Channel::Light]);
    scroll(&mut h, pos2(900.0, 400.0), 1.0);
    assert_eq!(rows(&h), [Channel::Camera]);
}
