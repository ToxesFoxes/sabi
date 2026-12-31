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
