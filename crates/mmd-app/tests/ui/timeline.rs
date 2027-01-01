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

/// Клетки шкалы вместе с точкой слева и сверху, которую MMD отдаёт щелчкам.
fn cells(h: &Harness<App>) -> Rect {
    h.get_by_role_and_label(Role::Unknown, "шкала кадров").rect()
}

#[test]
fn the_splitter_keeps_its_share_of_the_window() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("разделитель");
    let mut h = with_model(&folder, Look::Legacy);
    // Клетки кончаются в девятнадцати точках от разделителя.
    let split = |h: &Harness<App>| cells(h).right() + 19.0;
    assert_eq!(split(&h), 433.0);
    h.set_size(vec2(2544.0, 1300.0));
    (0..3).for_each(|_| h.step());
    assert_eq!(split(&h), 695.0, "в широком окне — как у MMD");
    pull(&mut h, pos2(697.0, 400.0), pos2(1272.0, 400.0));
    assert_eq!(split(&h), 1272.0);
    h.set_size(vec2(1000.0, 961.0));
    (0..3).for_each(|_| h.step());
    assert_eq!(split(&h), 500.0);
    // Влево — не уже 250 точек, вправо — почти до края окна.
    pull(&mut h, pos2(502.0, 400.0), pos2(40.0, 400.0));
    assert_eq!(split(&h), 250.0);
    pull(&mut h, pos2(252.0, 400.0), pos2(1200.0, 400.0));
    assert!((994.0..=995.0).contains(&split(&h)), "{}", split(&h));
    h.set_size(vec2(1584.0, 961.0));
    (0..3).for_each(|_| h.step());
    drop(h);
    // Прежняя версия хранила ширину в точках: нетронутая становится обычной долей.
    for (old, now) in [(431.0, 433.0), (598.0, 600.0)] {
        let settings = Settings { language: "ru".into(), look: Look::Legacy, split: old, ..Settings::default() };
        let h = window(&folder, vec![folder.file("образец.pmx")], &settings);
        assert_eq!(split(&h), now);
    }
}

#[test]
fn cells_of_the_old_timeline_stand_where_those_of_mmd_do() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("клетки");
    let mut h = with_model(&folder, Look::Legacy);
    write(&mut h, 5.0);
    let corner = cells(&h).left_top();
    assert_eq!(corner.x, 96.0);
    let at = |x: f32, row: f32| pos2(x + 0.5, corner.y + row * 14.0 + 7.0);
    let tap = |h: &mut Harness<App>, at: Pos2| {
        rest(h);
        pull(h, at, at);
        chosen(h, Channel::Bone(0))
    };
    // Столбец кадра 5 — с 165-й точки по 177-ю.
    for (x, on) in [(164.0, false), (165.0, true), (177.0, true), (178.0, false)] {
        assert_eq!(tap(&mut h, at(x, 0.0)).contains(&5), on, "щелчок в точке {x}");
        h.state_mut().studio_mut().clear_key_selection();
    }
    // Щелчок у самого левого края — ещё первый кадр.
    assert_eq!(tap(&mut h, at(96.0, 0.0)), [0]);
    // Строка начинается на точку выше нарисованной.
    assert_eq!(tap(&mut h, pos2(171.0, corner.y + 0.5)), [5]);
    // Ключ едет на кадр после тринадцати точек, откуда бы его ни взяли.
    let mut h = with_model(&folder, Look::Legacy);
    write(&mut h, 5.0);
    h.state_mut().studio_mut().select_key(&[Channel::Bone(0)], 5, false);
    pull(&mut h, at(176.0, 0.0), at(188.0, 0.0));
    assert_eq!(chosen(&h, Channel::Bone(0)), [5]);
    pull(&mut h, at(166.0, 0.0), at(179.0, 0.0));
    assert_eq!(chosen(&h, Channel::Bone(0)), [6]);
    pull(&mut h, at(188.0, 0.0), at(176.0, 0.0));
    assert_eq!(chosen(&h, Channel::Bone(0)), [6]);
}

#[test]
fn the_old_timeline_is_drawn_as_in_mmd() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("вид шкалы");
    let mut h = with_model(&folder, Look::Legacy);
    write(&mut h, 5.0);
    h.state_mut().studio_mut().select_bones(|b| b == 1, false);
    let corner = cells(&h).left_top();
    for frame in [0.0, 4.0] {
        h.state_mut().studio_mut().seek(frame);
        (0..3).for_each(|_| h.step());
        #[cfg(windows)]
        shot_of(&mut h, &format!("шкала {frame}"));
    }
    let image = h.render().unwrap();
    let pixel = |x: f32, y: f32| image.get_pixel(x as u32, y as u32).0;
    let dark = |x: std::ops::Range<u32>, y: f32| {
        let black = |x: u32, y: u32| image.get_pixel(x, y).0[..3].iter().all(|v| *v < 60);
        x.flat_map(|x| (0..11).map(move |dy| (x, y as u32 + dy))).filter(|(x, y)| black(*x, *y)).count()
    };
    // Черта кадра 4 — на 106 + 4 · 13-й точке окна, ниже всех строк.
    let low = corner.y + 14.0 * 12.0 + 7.0;
    assert_ne!(pixel(158.0, low), pixel(157.0, low));
    assert_eq!(pixel(157.0, low), pixel(159.0, low));
    // Рядом с нынешним кадром число 5 не пропадает.
    assert!(dark(168..176, corner.y - 14.0) > 0, "число 5");
    // Знак группы чёрный, даже когда группа подсвечена, и стоит у левого края.
    let group = corner.y + 14.0 * 3.0 + 1.0;
    assert!(dark(7..15, group) > 3, "плюс у «тела»");
    assert_eq!(dark(17..90, group), 0, "имя подсвеченной группы не чёрное");
    // Имена строк начинаются с восемнадцатой точки.
    let plain = corner.y + 14.0 + 1.0;
    assert_eq!(dark(7..18, plain), 0);
    assert!(dark(18..23, plain) > 0, "имя «показ»");
}

/// Нажать левую кнопку и сразу ещё раз: двойной щелчок Windows.
fn twice(h: &mut Harness<App>, at: Pos2) {
    rest(h);
    for _ in 0..2 {
        h.drag_at(at);
        h.step();
        h.drop_at(at);
        h.step();
    }
    h.step();
}

/// Щелчок левой кнопкой с Shift или без него.
fn tap(h: &mut Harness<App>, at: Pos2, shift: bool) {
    rest(h);
    let modifiers = if shift { Modifiers::SHIFT } else { Modifiers::NONE };
    h.hover_at(at);
    for pressed in [true, false] {
        h.event(egui::Event::ModifiersChanged(modifiers));
        h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers });
        h.step();
    }
    h.event(egui::Event::ModifiersChanged(Modifiers::NONE));
    h.step();
}

/// Точка строки шкалы: `x` от левого края окна.
fn spot(h: &Harness<App>, x: f32, row: f32) -> Pos2 {
    pos2(x, cells(h).top() + (row + 0.5) * 14.0)
}

#[test]
fn names_of_the_old_timeline_answer_as_in_mmd() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("имена строк");
    let mut h = with_model(&folder, Look::Legacy);
    let lit = |h: &Harness<App>| {
        let m = h.state().studio().model().unwrap();
        (m.selected.clone(), m.morph_rows.clone(), m.show_row)
    };
    let open = |h: &Harness<App>| h.state().studio().model().unwrap().open.clone();
    let none = (vec![false; 3], vec![false; 4], false);
    // Строки: center, показ, лицо, тело. Полоса слева знает одни группы.
    let before = lit(&h);
    let at = spot(&h, 12.0, 1.0);
    tap(&mut h, at, false);
    assert_eq!(lit(&h), before, "у строки без группы полоса молчит");
    // Shift у группы меняет каждую кость саму по себе.
    h.state_mut().studio_mut().select_bones(|b| b == 1, false);
    let at = spot(&h, 50.0, 3.0);
    tap(&mut h, at, true);
    assert_eq!(lit(&h).0, [false, false, true]);
    h.state_mut().studio_mut().select_morphs(&[0, 2], false);
    let at = spot(&h, 50.0, 2.0);
    tap(&mut h, at, true);
    assert_eq!(lit(&h).1, [false, true, false, true]);
    // Ниже всех строк щелчок снимает выбор, а с Shift — нет.
    let below = spot(&h, 50.0, 20.0);
    tap(&mut h, below, true);
    assert_eq!(lit(&h).1, [false, true, false, true]);
    tap(&mut h, below, false);
    assert_eq!(lit(&h), none);
    // Второй щелчок двойного пропадает.
    let plus = spot(&h, 12.0, 3.0);
    twice(&mut h, plus);
    assert_eq!(open(&h), [false, true]);
    tap(&mut h, plus, false);
    assert_eq!(open(&h), [false, false]);
    // У сцены то же.
    run(&mut h, Command::ToStage);
    let rows = |h: &Harness<App>| h.state().studio().stage_rows.clone();
    let at = spot(&h, 12.0, 1.0);
    tap(&mut h, at, false);
    assert_eq!(rows(&h), [Channel::Camera]);
    tap(&mut h, below, false);
    assert!(rows(&h).is_empty());
}

#[test]
fn a_playing_scene_leaves_the_old_timeline_deaf() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("шкала играет");
    let mut h = with_model(&folder, Look::Legacy);
    write(&mut h, 5.0);
    write(&mut h, 3000.0);
    h.state_mut().studio_mut().seek(0.0);
    h.state_mut().studio_mut().clear_key_selection();
    run(&mut h, Command::Play);
    let key = pos2(171.0, cells(&h).top() + 7.0);
    tap(&mut h, key, false);
    assert!(chosen(&h, Channel::Bone(0)).is_empty());
    let number = pos2(97.0 + 13.0 * 20.0, cells(&h).top() - 8.0);
    let first = h.state().timeline_first();
    tap(&mut h, number, false);
    assert!(h.state().is_playing());
    assert_eq!(h.state().timeline_first(), first);
    let name = spot(&h, 50.0, 1.0);
    tap(&mut h, name, false);
    assert!(h.state().studio().model().unwrap().show_row, "имена строк отвечают и тогда");
    run(&mut h, Command::Play);
    tap(&mut h, key, false);
    assert_eq!(chosen(&h, Channel::Bone(0)), [5]);
}

#[test]
fn a_second_quick_press_on_a_key_is_lost() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("двойной щелчок");
    let mut h = with_model(&folder, Look::Legacy);
    write(&mut h, 5.0);
    let key = pos2(171.0, cells(&h).top() + 7.0);
    h.event(egui::Event::ModifiersChanged(Modifiers::SHIFT));
    twice(&mut h, key);
    assert_eq!(chosen(&h, Channel::Bone(0)), [5]);
    rest(&mut h);
    h.drag_at(key);
    h.step();
    h.drop_at(key);
    h.step();
    assert!(chosen(&h, Channel::Bone(0)).is_empty(), "неспешный щелчок гасит ключ");
}

#[test]
fn scroll_bars_of_the_old_timeline_are_those_of_windows() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("прокрутка шкалы");
    let mut h = with_model(&folder, Look::Legacy);
    write(&mut h, 500.0);
    h.state_mut().go(0.0);
    (0..2).for_each(|_| h.step());
    let first = |h: &Harness<App>| h.state().timeline_first();
    let (left, right, y) = (cells(&h).left() + 1.0, cells(&h).right(), cells(&h).bottom() + 9.0);
    let press = |h: &mut Harness<App>, x: f32, steps: usize| {
        rest(h);
        h.drag_at(pos2(x, y));
        (0..steps).for_each(|_| h.step());
        let now = first(h);
        h.drop_at(pos2(x, y));
        (0..2).for_each(|_| h.step());
        now
    };
    // Мимо бегунка — страница: столько кадров, сколько видно.
    let page = ((right - left + 32.0) / 13.0).floor();
    assert_eq!(press(&mut h, right - 40.0, 2), page);
    assert_eq!(press(&mut h, left + 14.0, 2), 0.0);
    // Стрелка отвечает на нажатие и, если её держать, повторяет шаг.
    assert_eq!(press(&mut h, right - 5.0, 2), 1.0);
    let far = press(&mut h, right - 5.0, 60);
    assert!((8.0..=16.0).contains(&far), "за секунду ушли до {far}");
    // Правый край — через двадцать кадров после последнего ключа.
    h.state_mut().go(0.0);
    (0..2).for_each(|_| h.step());
    pull(&mut h, pos2(left + 16.0, y), pos2(right + 60.0, y));
    assert_eq!(first(&h), 520.0 - page);
}

#[test]
fn a_jump_of_the_old_look_seats_the_scene_anew() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("переход на кадр");
    let mut h = with_model(&folder, Look::Legacy);
    write(&mut h, 300.0);
    h.state_mut().go(100.0);
    (0..2).for_each(|_| h.step());
    // Середина — усечённое (L - 84) / 26, а клетки кончаются в девятнадцати точках от разделителя.
    let half = |h: &Harness<App>| ((cells(h).right() + 19.0 - 84.0) / 26.0).floor();
    for split in [431.0, 435.0, 445.0, 451.0] {
        let now = cells(&h).right() + 21.0;
        pull(&mut h, pos2(now, 400.0), pos2(split, 400.0));
        rest(&mut h);
        h.state_mut().go(100.0);
        (0..2).for_each(|_| h.step());
        assert_eq!(h.state().timeline_first(), 100.0 - half(&h), "разделитель {split}");
    }
    let turned = |h: &Harness<App>| mmd_scene::rotation_to_angles(h.state().studio().model().unwrap().now.bones[0].rotation)[0];
    enter(&mut h, "угол X", "30");
    enter(&mut h, "кадр", "100");
    assert!(turned(&h).abs() < 0.1, "незаписанная поза пропала");
    // Но её возвращает отмена, и после перехода на другой кадр тоже.
    click(&mut h, "отменить");
    assert!((turned(&h) - 30.0).abs() < 0.1);
    click(&mut h, ">");
    assert!(turned(&h).abs() < 0.1 && h.state().studio().at() == 101);
    click(&mut h, "отменить");
    assert!((turned(&h) - 30.0).abs() < 0.1 && h.state().studio().at() == 100);
}

#[test]
fn all_accessories_are_chosen_at_once() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("ключи аксессуаров");
    let mut h = with_model(&folder, Look::Legacy);
    let (path, ctx) = (shield(&folder), h.ctx.clone());
    for _ in 0..2 {
        h.state_mut().open_file(&path, &ctx);
        wait(&mut h);
    }
    run(&mut h, Command::ToStage);
    let ids: Vec<_> = h.state().studio().project.accessories.iter().map(|a| a.id).collect();
    assert_eq!(ids.len(), 2);
    run(&mut h, Command::SelectAccessory);
    for id in ids {
        assert_eq!(chosen(&h, Channel::Accessory(id)), [0]);
    }
}

#[test]
fn the_stretch_window_opens_as_in_mmd() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("растянуть");
    let mut h = with_model(&folder, Look::Legacy);
    write(&mut h, 10.0);
    let field = |h: &Harness<App>, name: &str| h.get_by_role_and_label(Role::TextInput, name).accesskit_node().value();
    let frames = |h: &Harness<App>| h.state().studio().lane(Channel::Bone(0)).unwrap().frames().map(|(f, _)| f).collect::<Vec<_>>();
    let able = h.state().studio().can_undo();
    run(&mut h, Command::Stretch);
    let shown = ["от кадра…", "до кадра…", "во сколько раз"].map(|n| field(&h, n).unwrap());
    assert_eq!(shown, ["0", "0", "1.0"]);
    #[cfg(windows)]
    shot_of(&mut h, "растянуть");
    assert!(h.get_by_role_and_label(Role::TextInput, "от кадра…").is_focused());
    // Набранное заменяет выделенный ноль, а пустой отрезок ничего не делает.
    h.get_by_role_and_label(Role::TextInput, "от кадра…").type_text("4");
    h.step();
    // Enter в поле — то же, что «ОК».
    enter(&mut h, "во сколько раз", "2");
    assert_eq!((frames(&h), h.state().studio().can_undo()), (vec![0, 10], able));
    assert!(h.query_by_role_and_label(Role::TextInput, "от кадра…").is_none(), "окно закрылось");
    run(&mut h, Command::Stretch);
    assert_eq!(field(&h, "во сколько раз").as_deref(), Some("1.0"), "набранное прежде забыто");
    for (name, text) in [("до кадра…", "10"), ("во сколько раз", "2")] {
        h.get_by_role_and_label(Role::TextInput, name).focus();
        h.step();
        h.key_press_modifiers(Modifiers::COMMAND, Key::A);
        h.step();
        h.get_by_role_and_label(Role::TextInput, name).type_text(text);
        h.step();
    }
    h.get_by_role_and_label(Role::TextInput, "от кадра…").focus();
    (0..2).for_each(|_| h.step());
    assert_eq!(field(&h, "во сколько раз").as_deref(), Some("2"), "число стоит так, как набрано");
    click(&mut h, "ОК");
    assert_eq!(frames(&h), [0, 20]);
}

#[test]
fn keys_of_mmd_do_not_mind_ctrl_and_shift() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("клавиши с зажатыми");
    let mut h = with_model(&folder, Look::Legacy);
    let tap = |h: &mut Harness<App>, modifiers: Modifiers, key: Key| {
        h.key_press_modifiers(modifiers, key);
        (0..3).for_each(|_| h.step());
    };
    let frames = |h: &Harness<App>| h.state().studio().lane(Channel::Bone(0)).unwrap().frames().map(|(f, _)| f).collect::<Vec<_>>();
    write(&mut h, 10.0);
    h.state_mut().studio_mut().seek(5.0);
    for (modifiers, key, last) in
        [(Modifiers::SHIFT, Key::I, 11), (Modifiers::COMMAND, Key::I, 12), (Modifiers::SHIFT, Key::K, 11), (Modifiers::COMMAND, Key::K, 10)]
    {
        tap(&mut h, modifiers, key);
        assert_eq!(frames(&h), [0, last], "{modifiers:?} {key:?}");
    }
    let at = |h: &Harness<App>| h.state().studio().at();
    tap(&mut h, Modifiers::SHIFT, Key::ArrowRight);
    assert_eq!(at(&h), 6);
    tap(&mut h, Modifiers::COMMAND, Key::ArrowRight);
    assert_eq!(at(&h), 10, "с Ctrl — к следующему ключу");
    let group = h.state().studio().model().unwrap().asset.groups.iter().position(|g| g.bones.contains(&1)).unwrap();
    h.state_mut().studio_mut().model_mut().unwrap().open[group] = true;
    h.state_mut().studio_mut().select_bone(1, false);
    for (modifiers, key, bone) in [(Modifiers::SHIFT, Key::ArrowDown, 2), (Modifiers::COMMAND, Key::ArrowUp, 1)] {
        tap(&mut h, modifiers, key);
        assert_eq!(h.state().studio().model().unwrap().active, bone);
    }
    // Shift+Delete приходит от egui как «вырезать».
    h.state_mut().studio_mut().select_key(&[Channel::Bone(0)], 10, false);
    h.event_modifiers(egui::Event::Cut, Modifiers::SHIFT);
    (0..3).for_each(|_| h.step());
    assert_eq!(frames(&h), [0]);
}

#[test]
fn numbers_and_zero_angles_change_only_the_active_bone() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("одна активная");
    let mut h = with_model(&folder, Look::Legacy);
    let turns = |h: &Harness<App>| {
        let m = h.state().studio().model().unwrap();
        [0, 1].map(|b| (mmd_scene::rotation_to_angles(m.now.bones[b].rotation)[0].round(), m.now.changed[b]))
    };
    let both = |h: &mut Harness<App>| {
        h.state_mut().studio_mut().select_bones(|b| b < 2, false);
        let m = h.state_mut().studio_mut().model_mut().unwrap();
        m.active = 1;
        m.now.changed.fill(false);
    };
    both(&mut h);
    run(&mut h, Command::NumericInput);
    enter(&mut h, "угол X…", "30");
    if h.query_by_role_and_label(Role::TextInput, "угол X…").is_some() {
        click(&mut h, "ОК");
    }
    assert_eq!(turns(&h), [(0.0, false), (30.0, true)]);
    both(&mut h);
    let turned = mmd_scene::angles_to_rotation([20.0, 0.0, 0.0]);
    h.state_mut().studio_mut().model_mut().unwrap().now.bones[0].rotation = turned;
    run(&mut h, Command::ZeroAngles);
    assert_eq!(turns(&h), [(20.0, false), (0.0, true)]);
    h.state_mut().studio_mut().model_mut().unwrap().active = mmd_scene::NO_BONE;
    run(&mut h, Command::ZeroAngles);
    assert_eq!(turns(&h)[0], (20.0, false));
}

#[test]
fn pasting_to_another_bone_needs_an_active_one() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("вставка без кости");
    let mut h = with_model(&folder, Look::Legacy);
    write(&mut h, 10.0);
    h.state_mut().studio_mut().select_key(&[Channel::Bone(0)], 10, false);
    run(&mut h, Command::CopyKeys);
    h.state_mut().studio_mut().model_mut().unwrap().active = mmd_scene::NO_BONE;
    run(&mut h, Command::PasteElsewhere);
    if h.query_by_label("Выберите кость.").is_none() {
        click(&mut h, "ОК");
    }
    assert!(h.query_by_label("Выберите кость.").is_some());
    assert_eq!(chosen(&h, Channel::Bone(0)), [10], "выбор ключей прежний");
}

#[test]
fn registering_takes_the_pose_found_by_physics() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("ключ физики");
    let mut h = with_model(&folder, Look::Legacy);
    h.state_mut().studio_mut().project.settings.physics = mmd_scene::PhysicsMode::Anytime;
    h.state_mut().rest(0.5);
    h.step();
    h.state_mut().studio_mut().select_bone(2, false);
    run(&mut h, Command::Register);
    let m = h.state().studio().model().unwrap();
    let key = m.bones[2].get(0).unwrap().value.position;
    assert!(key.y < -0.1, "волосы упали: {key}");
    assert_eq!(m.now.bones[2].position, key);
}

/// Где сейчас единственное тело образца.
fn body(h: &Harness<App>) -> f32 {
    let id = h.state().studio().project.models[0].id;
    h.state().stage().body(id, 0).unwrap().w_axis.y
}

/// Дать волосам упасть; после этого тело ниже восьми, а на месте оно у шестнадцати.
fn fall(h: &mut Harness<App>) {
    h.state_mut().rest(0.5);
    assert!(body(h) < 8.0, "{}", body(h));
}

#[test]
fn going_to_a_frame_seats_the_bodies_of_the_old_look() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("тела и кадр");
    let mut h = with_model(&folder, Look::Legacy);
    // Шаг на соседний кадр тела не трогает.
    for button in [">", "<"] {
        fall(&mut h);
        click(&mut h, button);
        assert!(body(&h) < 9.0, "«{button}»: {}", body(&h));
    }
    // А поле кадра, номер на шкале и «|<» ставят их на позу, даже если кадр тот же.
    fall(&mut h);
    enter(&mut h, "кадр", "0");
    assert!(body(&h) > 12.0, "поле: {}", body(&h));
    fall(&mut h);
    let number = pos2(107.0, cells(&h).top() - 8.0);
    tap(&mut h, number, false);
    assert!(h.state().studio().at() <= 1 && body(&h) > 12.0, "шкала: {}", body(&h));
    fall(&mut h);
    run(&mut h, Command::FirstFrame);
    assert!(body(&h) > 12.0, "«|<»: {}", body(&h));
}

#[test]
fn a_loaded_pose_seats_the_bodies_of_the_old_look() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("тела и поза");
    let mut h = with_model(&folder, Look::Legacy);
    let (good, bad, ctx) = (folder.file("поза.vpd"), folder.file("не поза.vpd"), h.ctx.clone());
    std::fs::write(&good, h.state().studio().save_vpd_with(&[]).unwrap().to_bytes()).unwrap();
    std::fs::write(&bad, b"?").unwrap();
    for path in [good, bad] {
        fall(&mut h);
        h.state_mut().open_file(&path, &ctx);
        (0..2).for_each(|_| h.step());
        assert!(body(&h) > 12.0, "{}: {}", path.display(), body(&h));
    }
}

#[test]
fn the_floor_of_the_old_look_leaves_the_bodies_alone() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("тела и пол");
    for (look, stays) in [(Look::Legacy, true), (Look::Modern, false)] {
        let mut h = with_model(&folder, look);
        fall(&mut h);
        run(&mut h, Command::Floor);
        assert_eq!(body(&h) < 9.0, stays, "{look:?}: {}", body(&h));
        h.state_mut().rest(2.0);
        assert!(body(&h) < -20.0, "{look:?}: пола нет, {}", body(&h));
    }
}

#[test]
fn a_group_name_keeps_the_active_bone() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("группа и активная кость");
    let mut h = with_model(&folder, Look::Legacy);
    let state = |h: &Harness<App>| {
        let m = h.state().studio().model().unwrap();
        (m.active, m.selected.clone(), m.morph_rows.clone())
    };
    h.state_mut().studio_mut().select_bone(0, false);
    let panels = h.state().studio().model().unwrap().panel_morphs;
    let at = spot(&h, 50.0, 3.0);
    tap(&mut h, at, false);
    assert_eq!(state(&h), (0, vec![false, true, true], vec![false; 4]));
    let at = spot(&h, 50.0, 2.0);
    tap(&mut h, at, false);
    assert_eq!(state(&h), (0, vec![false; 3], vec![true; 4]));
    assert_eq!(h.state().studio().model().unwrap().panel_morphs, panels);
    // Строка самой кости активную меняет.
    h.state_mut().studio_mut().model_mut().unwrap().open.fill(true);
    h.step();
    // center, показ, лицо с четырьмя морфами, тело, голова, волосы.
    let at = spot(&h, 50.0, 9.0);
    tap(&mut h, at, false);
    assert_eq!(state(&h), (2, vec![false, false, true], vec![false; 4]));
}

/// Вторая такая же модель; правится первая.
fn with_two(folder: &Folder, look: Look) -> Harness<'static, App> {
    let mut h = with_model(folder, look);
    let ctx = h.ctx.clone();
    h.state_mut().open_file(&folder.file("образец.pmx"), &ctx);
    wait(&mut h);
    let studio = h.state_mut().studio_mut();
    assert_eq!(studio.project.models.len(), 2);
    let first = studio.project.models[0].id;
    studio.set_target(Target::Model(first));
    (0..2).for_each(|_| h.step());
    h
}

/// Сдвинуть центр модели, не записывая.
fn lift(h: &mut Harness<App>, model: usize, by: f32) {
    h.state_mut().studio_mut().project.models[model].now.bones[0].position.y = by;
    (0..2).for_each(|_| h.step());
}

fn height(h: &Harness<App>, model: usize) -> f32 {
    h.state().studio().project.models[model].now.bones[0].position.y
}

#[test]
fn deleting_nothing_changes_nothing() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("удалить ничего");
    // MMD при этом бросает незаписанную позу, и отменить это нельзя.
    for look in [Look::Legacy, Look::Modern] {
        let mut h = with_two(&folder, look);
        h.state_mut().studio_mut().clear_key_selection();
        h.state_mut().studio_mut().mark_saved();
        let undo = h.state().studio().can_undo();
        (0..2).for_each(|model| lift(&mut h, model, 3.0));
        h.key_press(Key::Delete);
        (0..2).for_each(|_| h.step());
        assert_eq!((height(&h, 0), height(&h, 1)), (3.0, 3.0), "{look:?}");
        assert!(!h.state().is_dirty(), "{look:?}");
        if look == Look::Legacy {
            click(&mut h, "удалить");
            assert_eq!(height(&h, 0), 3.0);
            assert!(!h.state().is_dirty(), "и кнопка проект не помечает");
        }
        assert_eq!(h.state().studio().can_undo(), undo, "{look:?}: отменять нечего");
    }
}

#[test]
fn shifting_no_bone_keys_leaves_the_pose_alone() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("сдвинуть ничего");
    let mut h = with_model(&folder, Look::Legacy);
    h.state_mut().studio_mut().mark_saved();
    let undo = h.state().studio().can_undo();
    lift(&mut h, 0, 3.0);
    for command in [Command::InsertMain, Command::DeleteMain] {
        run(&mut h, command);
        assert_eq!((height(&h, 0), h.state().studio().can_undo()), (3.0, undo), "{command:?}");
    }
    assert!(h.state().is_dirty());
    // Лицо перечитывается всегда, а вместе с ним и поза.
    run(&mut h, Command::InsertSecond);
    assert_eq!(height(&h, 0), 0.0);
    write(&mut h, 5.0);
    h.state_mut().studio_mut().seek(0.0);
    lift(&mut h, 0, 3.0);
    run(&mut h, Command::InsertMain);
    assert_eq!(height(&h, 0), 0.0);
    assert!(h.state().studio().model().unwrap().bones[0].get(6).is_some());
}

#[test]
fn stage_keys_pasted_leave_the_models_alone() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("вставка у сцены");
    let mut h = with_two(&folder, Look::Legacy);
    run(&mut h, Command::ToStage);
    let studio = h.state_mut().studio_mut();
    studio.select_range(RangeKind::One(Channel::Camera), 0, 0, false);
    assert!(studio.copy_keys());
    (0..2).for_each(|model| lift(&mut h, model, 3.0));
    fall(&mut h);
    run(&mut h, Command::DeleteKeys);
    assert_eq!((height(&h, 0), height(&h, 1)), (3.0, 3.0), "удаление у сцены моделей не трогает");
    run(&mut h, Command::PasteKeys);
    assert_eq!((height(&h, 0), height(&h, 1)), (3.0, 3.0), "и вставка тоже");
    assert!(body(&h) < 9.0, "волосы на позу не встали: {}", body(&h));
}

#[test]
fn bodies_are_seated_only_where_mmd_does_it() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("тела и правка");
    let mut h = with_two(&folder, Look::Legacy);
    let second = Target::Model(h.state().studio().project.models[1].id);
    // Физика у выбранных ключей и порядок расчёта: тела движутся дальше.
    run(&mut h, Command::Register);
    fall(&mut h);
    run(&mut h, Command::ChangePhysicsKeys);
    click(&mut h, "ОК");
    assert!(body(&h) < 9.0, "физика ключей: {}", body(&h));
    fall(&mut h);
    run(&mut h, Command::CalcOrder);
    h.query_all_by_role_and_label(Role::Button, "sample").next().expect("строка").click();
    (0..2).for_each(|_| h.step());
    click(&mut h, "ниже");
    click(&mut h, "ОК");
    let project = &h.state().studio().project;
    assert_eq!(project.order[0], project.models[1].id);
    assert!(body(&h) < 9.0, "порядок расчёта: {}", body(&h));
    // Вставка другой кости и смещение центра ставят их на позу.
    h.state_mut().studio_mut().select_bone(0, false);
    run(&mut h, Command::CopyKeys);
    run(&mut h, Command::PasteElsewhere);
    fall(&mut h);
    click(&mut h, "ОК");
    assert!(body(&h) > 12.0, "другая кость: {}", body(&h));
    run(&mut h, Command::BiasCenter);
    fall(&mut h);
    click(&mut h, "ОК");
    assert!(body(&h) > 12.0, "смещение: {}", body(&h));
    // Без второй модели первая движется как двигалась.
    h.state_mut().studio_mut().set_target(second);
    h.step();
    run(&mut h, Command::DeleteModel);
    fall(&mut h);
    click(&mut h, "ОК");
    assert_eq!(h.state().studio().project.models.len(), 1);
    assert!(body(&h) < 9.0, "удаление модели: {}", body(&h));
}

#[test]
fn the_gravity_window_takes_any_number_and_forgets_it() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("окно притяжения");
    let mut h = with_model(&folder, Look::Legacy);
    let now = |h: &Harness<App>| h.state().studio().project.gravity_now;
    let keyed = now(&h);
    for register in [false, true] {
        run(&mut h, Command::Gravity);
        enter(&mut h, "направление X", "2");
        if !now(&h).noisy {
            h.get_by_role_and_label(Role::CheckBox, "дрожание").click();
            (0..2).for_each(|_| h.step());
        }
        enter(&mut h, "дрожание", "250");
        assert_eq!((now(&h).direction.x, now(&h).noise), (2.0, 250));
        enter(&mut h, "дрожание", "-5");
        assert_eq!(now(&h).noise, -5);
        let wanted = if register { now(&h) } else { keyed };
        if register {
            // Такая же кнопка есть и у панелей; у окна она под полями.
            let near = h.get_by_role_and_label(Role::TextInput, "направление Z").rect().center();
            let all = h.query_all_by_role_and_label(Role::Button, "записать");
            all.min_by_key(|n| n.rect().center().distance(near) as i32).unwrap().click();
            (0..2).for_each(|_| h.step());
        }
        h.key_press(Key::Escape);
        (0..2).for_each(|_| h.step());
        assert_eq!(now(&h), wanted, "записано: {register}");
    }
}
