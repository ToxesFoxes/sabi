//! Прежний вид Sabi ведёт себя как PMX Editor: transform.

#[allow(unused_imports)]
use super::*;
use mmd_format::vmd::{BoneKey, Vmd};
use pmx_doc::ops::List;

/// Образец, в котором первую кость можно двигать, и настройки рядом: в той же папке лежит обычный список движений.
pub(super) fn movable(name: &str) -> Fixture {
    Fixture::with(name, |p| {
        p.bones[0].flags |= mmd_format::pmx::BoneFlags::MOVABLE | mmd_format::pmx::BoneFlags::ROTATABLE;
    })
}

/// Окно «Трансформации» прежнего вида.
pub(super) fn transforming(fixture: &Fixture) -> Harness<'static, App> {
    let mut harness = open_with_settings(&fixture.path, &fixture.dir.join("settings.json"));
    legacy(&mut harness);
    run(&mut harness, "Трансформации");
    harness
}

/// Движение, в котором первая кость за секунду уходит на `x`.
pub(super) fn motion(fixture: &Fixture, name: &str, x: f32) -> PathBuf {
    let bone = pmx_of(fixture).bones[0].name.clone();
    let key = |frame, x| BoneKey {
        name: bone.as_str().into(),
        frame,
        position: [x, 0.0, 0.0],
        rotation: [0.0, 0.0, 0.0, 1.0],
        interpolation: BoneKey::pack([[20, 20, 107, 107]; 4], false),
    };
    let path = fixture.dir.join(name);
    fs::write(&path, Vmd { bones: vec![key(0, 0.0), key(30, x)], ..Vmd::default() }.to_bytes()).unwrap();
    path
}

/// Обычный список движений.
pub(super) fn standard_list(fixture: &Fixture, paths: &[&PathBuf]) {
    let text: String = paths.iter().map(|p| format!("{}\r\n", p.display())).collect();
    fs::write(fixture.dir.join("VmdList.txt"), text).unwrap();
}

fn is_on(harness: &Harness<'_, App>, role: Role, label: &str) -> bool {
    let toggled = harness.get_all_by_role_and_label(role, label).last().unwrap().accesskit_node().toggled();
    toggled.is_some_and(|t| format!("{t:?}") == "True")
}

/// Стоит ли галочка у пункта меню `menu`.
fn mark(harness: &mut Harness<'_, App>, menu: &str, item: &str) -> bool {
    press(harness, Role::Button, menu);
    let on = is_on(harness, Role::CheckBox, item);
    harness.key_press(Key::Escape);
    harness.run();
    on
}

pub(super) fn choose(harness: &mut Harness<'_, App>, menu: &str, item: &str) {
    press(harness, Role::Button, menu);
    press(harness, Role::CheckBox, item);
}

/// На сколько сдвинута первая кость.
pub(super) fn moved(harness: &Harness<'_, App>) -> f32 {
    harness.state().transform().unwrap().pose_of(0).map_or(0.0, |p| p.0[0])
}

pub(super) fn next_frame(harness: &mut Harness<'_, App>, count: usize) {
    for _ in 0..count {
        harness.key_press_modifiers(Modifiers::COMMAND, Key::Space);
        harness.run();
    }
}

pub(super) const MODE: &str = "Трансформации: Режим";
const EDIT: &str = "Трансформации: Правка";
pub(super) const LOOK: &str = "Трансформации: Вид";

#[test]
fn the_player_opens_with_the_first_motion_of_the_standard_list() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = movable("проигрыватель-список");
    let (one, two) = (motion(&fixture, "one.vmd", 3.0), motion(&fixture, "two.vmd", 9.0));
    standard_list(&fixture, &[&one, &two]);
    let mut harness = open_with_settings(&fixture.path, &fixture.dir.join("settings.json"));
    legacy(&mut harness);
    run(&mut harness, "Проигрыватель движений: подчинённый");
    fill(&mut harness, "Показанный кадр", "30");
    harness.key_press(Key::Enter);
    harness.run();
    let x = harness.state().player().unwrap().pose_of(0).map_or(0.0, |p| p.0[0]);
    assert!((x - 3.0).abs() < 1e-3, "{x}");
    let look = "Проигрыватель: Вид";
    assert!(!mark(&mut harness, look, "Список движений VMD..."));
    choose(&mut harness, look, "Список движений VMD...");
    assert!(harness.query_by_role_and_label(Role::ListBoxOption, "1 : two.vmd").is_some());
    assert!(mark(&mut harness, look, "Список движений VMD..."));
}

#[test]
fn child_windows_are_marked_in_the_menu_and_close_from_it() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = movable("трансформации-галочки");
    let mut harness = transforming(&fixture);
    for (menu, item, button) in [
        (MODE, "Параметры физики...", None),
        (MODE, "Загрузка движений VMD...", None),
        (LOOK, "Маскировка...", None),
        (LOOK, "Отправить в MMD...", Some("Трансформации: Отправить в MMD")),
        (LOOK, "Управление позами...", Some("Трансформации: Регулятор поз")),
        (LOOK, "Управление морфом...", Some("Трансформации: Регуляторы морфа")),
    ] {
        for on in [true, false] {
            choose(&mut harness, menu, item);
            assert_eq!(mark(&mut harness, menu, item), on, "{item}");
            if let Some(button) = button {
                assert_eq!(is_on(&harness, Role::Button, button), on, "{button}");
            }
        }
    }
}

#[test]
fn unlocking_lasts_until_the_next_bone() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = movable("трансформации-ограничения");
    let mut harness = transforming(&fixture);
    let names: Vec<String> = pmx(&harness).bones.iter().enumerate().map(|(n, b)| format!("{n} : {}", b.name)).collect();
    let free = |harness: &Harness<'_, App>| {
        !harness.get_all_by_role_and_label(Role::Button, "Движ").last().unwrap().accesskit_node().is_disabled()
    };
    press(&mut harness, Role::Tab, "Значения");
    press(&mut harness, Role::ListBoxOption, &names[1]);
    assert!(!free(&harness));
    press(&mut harness, Role::Button, "Огранич.");
    assert!(free(&harness));
    press(&mut harness, Role::Button, "Огранич.");
    assert!(free(&harness), "второе нажатие ничего не запирает");
    press(&mut harness, Role::ListBoxOption, &names[0]);
    press(&mut harness, Role::ListBoxOption, &names[1]);
    assert!(!free(&harness), "у выбранной заново кости свои ограничения");
}

#[test]
fn a_click_past_the_bones_keeps_the_bone_when_asked() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = movable("трансформации-выделение");
    let mut harness = transforming(&fixture);
    let name = format!("0 : {}", pmx(&harness).bones[0].name);
    let chosen = |harness: &Harness<'_, App>| harness.state().transform().unwrap().selected(List::Bones);
    let past = harness.state().transform().unwrap().screen_point([-9.0, 14.0, 0.0]).unwrap();
    let miss = |harness: &mut Harness<'_, App>| {
        clicks(harness, past, 1, Modifiers::NONE, eframe::egui::PointerButton::Primary);
        harness.run();
    };
    press(&mut harness, Role::Button, "Трансформации: Точка");
    press(&mut harness, Role::ListBoxOption, &name);
    assert!(!mark(&mut harness, EDIT, "Выделение кости"));
    choose(&mut harness, EDIT, "Выделение кости");
    assert!(mark(&mut harness, EDIT, "Выделение кости"));
    miss(&mut harness);
    assert_eq!(chosen(&harness), Some(0));
    choose(&mut harness, EDIT, "Выделение кости");
    miss(&mut harness);
    assert_eq!(chosen(&harness), None);
}

#[test]
fn letters_choose_the_rows_of_the_transform_menus() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("трансформации-буквы", |p| p.bones[0].flags |= mmd_format::pmx::BoneFlags::IK);
    let mut harness = transforming(&fixture);
    press(&mut harness, Role::Button, MODE);
    shot(&mut harness, "трансформации-режим");
    harness.key_press(Key::M);
    harness.run();
    assert!(mark(&mut harness, MODE, "Включить движения"));
    for (key, item) in [(Key::B, "Отправить в MMD..."), (Key::P, "Управление позами..."), (Key::M, "Маскировка...")]
    {
        press(&mut harness, Role::Button, LOOK);
        if key == Key::B {
            shot(&mut harness, "трансформации-вид");
        }
        harness.key_press(key);
        harness.run();
        assert!(mark(&mut harness, LOOK, item), "{item}");
        choose(&mut harness, LOOK, item);
    }
    let ik = format!("0 : {}", pmx(&harness).bones[0].name);
    for (key, on) in [(Key::D, false), (Key::E, true)] {
        harness.get_by_role_and_label(Role::CheckBox, &ik).click_secondary();
        harness.run();
        harness.key_press(key);
        harness.run();
        assert_eq!(is_on(&harness, Role::CheckBox, &ik), on);
    }

    // Меню окна физики подписано так же, как в PMX Editor.
    choose(&mut harness, MODE, "Параметры физики...");
    let align = |harness: &mut Harness<'_, App>| {
        press(harness, Role::Button, "Правка");
        let on = is_on(harness, Role::CheckBox, "Выравнивание костей");
        assert!(harness.query_all_by_role_and_label(Role::Button, "Сброс").next().is_some());
        shot(harness, "трансформации-меню-физики");
        on
    };
    assert!(align(&mut harness));
    harness.key_press(Key::F);
    harness.run();
    assert!(!align(&mut harness));
}

#[test]
fn hints_of_the_transform_buttons_name_no_keys() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = movable("трансформации-подсказки");
    let harness = transforming(&fixture);
    for name in ["Вершины", "П", "Кости", "Точка", "Круг", "Воспроизведение", "Физика", "Движения", "Манипулятор", "Сбросить всё"]
    {
        let name = format!("Трансформации: {name}");
        assert!(harness.query_by_role_and_label(Role::Button, &name).is_some(), "{name}");
    }
    assert!(
        harness
            .query_all_by_label_contains("Трансформации: ")
            .all(|n| { n.accesskit_node().label().is_none_or(|label| !label.contains('(')) })
    );
}

#[test]
fn chosen_faces_go_to_the_main_window_too() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = movable("трансформации-грани");
    let mut harness = transforming(&fixture);
    press(&mut harness, Role::Button, "Трансформации: Кости");
    press(&mut harness, Role::Button, "Трансформации: П");
    press(&mut harness, Role::Button, "Трансформации: Полигон");
    let inside = harness.state().transform().unwrap().screen_point([-3.0, 7.0, 0.0]).unwrap();
    clicks(&mut harness, inside, 1, Modifiers::NONE, eframe::egui::PointerButton::Primary);
    harness.run();
    let faces = |app: &App| app.chosen_faces();
    assert_eq!(faces(harness.state().transform().unwrap()), [0]);
    assert!(faces(harness.state()).is_empty());
    press(&mut harness, Role::Button, EDIT);
    press(&mut harness, Role::Button, "Обновить выделение");
    assert_eq!(faces(harness.state()), [0]);
}

/// Дождаться конца пересчёта морфов.
pub fn recounted(harness: &mut Harness<'_, App>) {
    for _ in 0..1000 {
        if !harness.state().transform().unwrap().is_recounting() {
            break;
        }
        harness.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    harness.run();
}

#[test]
fn the_posed_model_is_saved_without_a_word() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = movable("трансформации-запись");
    let mut harness = transforming(&fixture);
    let path = fixture.dir.join("posed.pmx");
    harness.state_mut().transform_mut().unwrap().save_normalized(path.clone());
    harness.run();
    assert!(!path.exists(), "сначала спрашивают порог");
    press_now(&mut harness, "OK");
    recounted(&mut harness);
    assert_eq!(Pmx::load(&path).unwrap().bones.len(), pmx(&harness).bones.len());
    let child = harness.state().transform().unwrap();
    assert_eq!((child.asked(), child.last_error()), (None, None));
    // Об ошибке сообщают.
    let model = pmx(&harness).clone();
    harness.state_mut().transform_mut().unwrap().write_posed(&model, &fixture.dir.join("нет").join("posed.pmx"));
    assert!(harness.state().transform().unwrap().last_error().is_some());
}

#[test]
fn recounting_morphs_shows_its_progress_and_can_be_cancelled() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("трансформации-отмена", |p| {
        let morph = mmd_format::pmx::Morph {
            name: "сдвиг".into(),
            offsets: MorphOffsets::Vertex(vec![mmd_format::pmx::VertexOffset { vertex: 0, offset: [1.0; 3] }]),
            ..p.morphs[0].clone()
        };
        p.morphs = vec![morph; 40_000];
    });
    let mut harness = transforming(&fixture);
    let path = fixture.dir.join("posed.pmx");
    harness.state_mut().transform_mut().unwrap().save_normalized(path.clone());
    harness.run();
    press_now(&mut harness, "OK");
    harness.run_steps(2);
    assert!(harness.query_by_role_and_label(Role::Button, "Cancel").is_some());
    shot(&mut harness, "трансформации-прогресс");
    press_now(&mut harness, "Cancel");
    // Пока спрашивают, готовая модель ждёт ответа.
    assert_eq!(harness.state().transform().unwrap().asked(), Some("Отменить?"));
    press_now(&mut harness, "Да");
    recounted(&mut harness);
    assert!(!path.exists());
}

#[test]
fn switching_motions_on_loads_the_standard_list_quietly() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = movable("трансформации-включить");
    let (one, two) = (motion(&fixture, "one.vmd", 3.0), motion(&fixture, "two.vmd", 9.0));
    standard_list(&fixture, &[&one, &two]);
    let mut harness = transforming(&fixture);
    press(&mut harness, Role::Button, "Трансформации: Движения");
    assert!(is_on(&harness, Role::Button, "Трансформации: Движения"));
    assert!(!mark(&mut harness, MODE, "Загрузка движений VMD..."), "окно списка не открывается");
    next_frame(&mut harness, 11);
    assert!((moved(&harness) - 1.0).abs() < 1e-3, "{}", moved(&harness));

    // Другое движение из списка встаёт на начало, но ничего не включает и не выключает.
    choose(&mut harness, MODE, "Загрузка движений VMD...");
    // Какое движение сейчас стоит, по списку не видно: все строки чёрные.
    shot(&mut harness, "список-движений");
    let line = harness.get_by_role_and_label(Role::ListBoxOption, "0 : one.vmd").rect();
    let image = harness.render().unwrap();
    let spots = (line.top() as u32..line.bottom() as u32).flat_map(|y| (line.left() as u32..line.right() as u32).map(move |x| (x, y)));
    let dots: Vec<[u8; 4]> = spots.map(|(x, y)| image.get_pixel(x, y).0).collect();
    assert!(dots.iter().any(|d| d[0] < 90) && !dots.iter().any(|d| d[0] > 150 && d[1] < 120), "красная строка");
    press(&mut harness, Role::ListBoxOption, "1 : two.vmd");
    let run_it = |harness: &mut Harness<'_, App>| {
        right_click(harness, "1 : two.vmd");
        press(harness, Role::Button, "Выбрать");
    };
    run_it(&mut harness);
    assert!(is_on(&harness, Role::Button, "Трансформации: Движения") && !is_on(&harness, Role::Button, "Трансформации: Воспроизведение"));
    assert!(moved(&harness).abs() < 1e-3);
    next_frame(&mut harness, 11);
    assert!((moved(&harness) - 3.0).abs() < 1e-3, "{}", moved(&harness));

    // Строку убрали, а движение играет дальше.
    right_click(&mut harness, "1 : two.vmd");
    press(&mut harness, Role::Button, "Удалить");
    assert!(harness.query_by_label("1 : two.vmd").is_none());
    right_click(&mut harness, "0 : one.vmd");
    press(&mut harness, Role::Button, "Удалить всё");
    press(&mut harness, Role::Button, "Да");
    assert!(is_on(&harness, Role::Button, "Трансформации: Движения"));
    next_frame(&mut harness, 5);
    assert!((moved(&harness) - 4.5).abs() < 1e-3, "{}", moved(&harness));
}

#[test]
fn motions_can_be_on_with_an_empty_list() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = movable("трансформации-пустой-список");
    let mut harness = transforming(&fixture);
    press(&mut harness, Role::Button, "Трансформации: Движения");
    assert!(mark(&mut harness, MODE, "Включить движения"));
    assert!(!mark(&mut harness, MODE, "Загрузка движений VMD..."));
}

#[test]
fn a_motion_dropped_twice_stands_in_the_list_once() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = movable("трансформации-бросить");
    let (one, two) = (motion(&fixture, "one.vmd", 3.0), motion(&fixture, "two.vmd", 9.0));
    let mut harness = transforming(&fixture);
    for path in [&one, &two, &one] {
        harness.state_mut().transform_mut().unwrap().drop_motion(path.clone());
        harness.run();
    }
    assert!(!is_on(&harness, Role::Button, "Трансформации: Движения"), "движение ставят, но не включают");
    choose(&mut harness, MODE, "Загрузка движений VMD...");
    assert!(harness.query_by_label("1 : two.vmd").is_some() && harness.query_by_label("2 : one.vmd").is_none());
    press(&mut harness, Role::Button, "Трансформации: Движения");
    next_frame(&mut harness, 11);
    assert!((moved(&harness) - 1.0).abs() < 1e-3, "проигрывается первое: {}", moved(&harness));
}

const FRAMES: &str = "Контр";
const ORDER: &str = "Список";

/// Стоит ли в открытом дереве такая строка.
fn row(harness: &Harness<'_, App>, label: &str) -> bool {
    harness.query_by_role_and_label(Role::TreeItem, label).is_some()
}

/// Какая строка открытого дерева выбрана.
fn chosen_row(harness: &Harness<'_, App>) -> Option<String> {
    let rows = harness.query_all_by_role(Role::TreeItem);
    rows.filter(|n| n.accesskit_node().toggled().is_some_and(|t| format!("{t:?}") == "True")).find_map(|n| n.accesskit_node().label())
}

/// Образец, у которого голова стоит в своей рамке.
fn framed(name: &str) -> Fixture {
    Fixture::with(name, |p| {
        let items = vec![mmd_format::pmx::FrameItem::Bone(1)];
        p.display_frames.push(mmd_format::pmx::DisplayFrame { name: "тело".into(), items, ..Default::default() });
    })
}

/// Переименовать первую кость в главном окне.
fn rename(harness: &mut Harness<'_, App>, name: &str) {
    harness.state_mut().select(List::Bones, Some(0));
    harness.run();
    fill(harness, "Имя", name);
    assert_eq!(pmx(harness).bones[0].name, name);
}

#[test]
fn the_trees_of_bones_look_and_follow_like_the_original() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = framed("трансформации-деревья");
    let mut harness = transforming(&fixture);
    // Порядок раскрыт целиком, в нём есть номера, а пустой части нет.
    press(&mut harness, Role::Tab, ORDER);
    assert!(row(&harness, "До физики") && row(&harness, "1 : голова") && !row(&harness, "После физики"));
    // Рамки свёрнуты, и номеров в них нет.
    press(&mut harness, Role::Tab, FRAMES);
    assert!(row(&harness, "центр") && row(&harness, "тело") && !row(&harness, "голова"));

    // Кость, выбранная в списке, раскрывает свою рамку.
    press(&mut harness, Role::Tab, "Кости");
    press(&mut harness, Role::ListBoxOption, "1 : голова");
    press(&mut harness, Role::Tab, FRAMES);
    assert_eq!(chosen_row(&harness).as_deref(), Some("голова"));
    shot(&mut harness, "трансформации-дерево-рамок");
    press(&mut harness, Role::Tab, ORDER);
    assert_eq!(chosen_row(&harness).as_deref(), Some("1 : голова"));
    shot(&mut harness, "трансформации-дерево-порядка");

    // Кость, выбранная в самом виде, в деревьях ничего не меняет.
    press(&mut harness, Role::Button, "Трансформации: Точка");
    let place = pmx(&harness).bones[0].position;
    let spot = harness.state().transform().unwrap().screen_point(place).unwrap();
    clicks(&mut harness, spot, 1, Modifiers::NONE, eframe::egui::PointerButton::Primary);
    harness.run();
    assert_eq!(harness.state().transform().unwrap().selected(List::Bones), Some(0));
    assert_eq!(chosen_row(&harness).as_deref(), Some("1 : голова"));

    // Свёрнутая ветвь забирает выбор себе.
    let parent = harness.get_by_role_and_label(Role::TreeItem, "0 : центр").rect().center();
    clicks(&mut harness, parent, 2, Modifiers::NONE, eframe::egui::PointerButton::Primary);
    harness.run();
    assert_eq!(chosen_row(&harness).as_deref(), Some("0 : центр"));
    assert!(!row(&harness, "1 : голова"));

    // Раскрытые рамки переживают правку модели, порядок раскрывается заново.
    rename(&mut harness, "ось");
    assert!(row(&harness, "0 : ось") && row(&harness, "1 : голова"));
    press(&mut harness, Role::Tab, FRAMES);
    assert!(row(&harness, "ось") && row(&harness, "голова") && !row(&harness, "улыбка"));
}

#[test]
fn trees_wait_for_the_command_when_not_refreshed_by_themselves() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = framed("трансформации-автообновление");
    let mut harness = transforming(&fixture);
    let lists = "Трансформации: Списки";
    choose(&mut harness, lists, "Автообновление");
    press(&mut harness, Role::Tab, ORDER);
    rename(&mut harness, "ось");
    assert!(row(&harness, "0 : центр"));
    press(&mut harness, Role::Button, lists);
    press(&mut harness, Role::Button, "Обновить");
    assert!(row(&harness, "0 : ось"));

    // Строка кости, которой больше нет, ничего не выбирает.
    run(&mut harness, "Работать с костями");
    harness.state_mut().select(List::Bones, Some(1));
    run(&mut harness, "Удалить объекты");
    press(&mut harness, Role::Button, "Да");
    assert_eq!(pmx(&harness).bones.len(), 1);
    press(&mut harness, Role::TreeItem, "1 : голова");
    assert_ne!(harness.state().transform().unwrap().selected(List::Bones), Some(1));
}

#[test]
fn the_side_of_the_transform_window_is_laid_out_like_the_original() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("трансформации-поля", |p| p.bones[1].flags |= mmd_format::pmx::BoneFlags::IK);
    let mut harness = transforming(&fixture);
    // IK нумеруются сами по себе.
    assert!(harness.query_by_role_and_label(Role::CheckBox, "0 : голова").is_some());
    // «Выбранная вершина» серая всегда, даже когда вершина выбрана.
    harness.state_mut().transform_mut().unwrap().pick_vertices([0]);
    harness.run();
    press(&mut harness, Role::Button, LOOK);
    press(&mut harness, Role::Button, "Центр вращения камеры");
    assert!(harness.get_by_role_and_label(Role::Button, "Выбранная вершина").accesskit_node().is_disabled());
    harness.key_press(Key::Escape);
    harness.run();
    harness.key_press(Key::Escape);
    harness.run();
    // Кнопка живая и без движения, но брать ей тогда нечего.
    harness.state_mut().transform_mut().unwrap().set_morph_weight(0, 0.5);
    harness.run();
    let button = harness.get_by_role_and_label(Role::Button, "← из движения");
    assert!(!button.accesskit_node().is_disabled());
    button.hover();
    for _ in 0..60 {
        harness.step();
    }
    assert!(harness.query_by_label_contains("Взять величины морфов").is_some());
    shot(&mut harness, "трансформации-из-движения");
    press(&mut harness, Role::Button, "← из движения");
    assert_eq!(harness.state().transform().unwrap().morph_weight(0), 0.5);
}

#[test]
fn losing_the_bone_leaves_the_main_window_alone() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = movable("трансформации-снять");
    let mut harness = transforming(&fixture);
    press(&mut harness, Role::Button, "Трансформации: Точка");
    press(&mut harness, Role::ListBoxOption, "1 : голова");
    assert_eq!(harness.state().selected(List::Bones), Some(1));
    let past = harness.state().transform().unwrap().screen_point([-9.0, 14.0, 0.0]).unwrap();
    clicks(&mut harness, past, 1, Modifiers::NONE, eframe::egui::PointerButton::Primary);
    harness.run();
    assert_eq!(harness.state().transform().unwrap().selected(List::Bones), None);
    assert_eq!(harness.state().selected(List::Bones), Some(1));
}

#[test]
fn a_copied_pose_always_has_its_morphs() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = movable("трансформации-копия-позы");
    let mut harness = transforming(&fixture);
    harness.state_mut().transform_mut().unwrap().set_morph_weight(0, 0.5);
    harness.run();
    press(&mut harness, Role::Button, EDIT);
    press(&mut harness, Role::Button, "Файлы поз VPD");
    press(&mut harness, Role::CheckBox, "Расширенный формат");
    press(&mut harness, Role::Button, EDIT);
    harness.get_by_role_and_label(Role::Button, "Копировать позу").click();
    harness.step();
    let copied = harness
        .output()
        .platform_output
        .commands
        .iter()
        .any(|command| matches!(command, eframe::egui::OutputCommand::CopyText(text) if text.contains("улыбка")));
    assert!(copied, "{:?}", harness.output().platform_output.commands);
}

#[test]
fn a_mirrored_pose_keeps_the_scale_of_the_other_bone() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("трансформации-отражение", |p| {
        for (name, x) in [("左腕", 2.0), ("右腕", -2.0)] {
            p.bones.push(Bone { name: name.into(), parent: 0, position: [x, 6.0, 0.0], ..Bone::default() });
        }
    });
    let mut harness = transforming(&fixture);
    harness.state_mut().transform_mut().unwrap().set_pose(2, [1.0, 0.5, 0.25], [0.0, 0.0, 0.6, 0.8]);
    press(&mut harness, Role::ListBoxOption, "2 : 左腕");
    press(&mut harness, Role::Tab, "Размер");
    for axis in ["X", "Y", "Z"] {
        fill(&mut harness, &format!("Размер {axis}"), "2");
    }
    press(&mut harness, Role::Button, "ОК");
    let size = |harness: &Harness<'_, App>, bone| harness.state().transform().unwrap().shift_of(bone).scale.x;
    assert_eq!(size(&harness, 2), 2.0);
    let mirror = "Трансформации: Отразить позу на парную кость";
    press(&mut harness, Role::Button, mirror);
    let pose = |harness: &Harness<'_, App>, bone| harness.state().transform().unwrap().pose_of(bone).map_or([0.0; 3], |p| p.0);
    assert_eq!(pose(&harness, 3), [-1.0, 0.5, 0.25]);
    assert_eq!(size(&harness, 3), 1.0);
    // Кость, стоящая на месте, ставит на место и пару.
    press(&mut harness, Role::ListBoxOption, "0 : центр");
    press(&mut harness, Role::ListBoxOption, "2 : 左腕");
    press(&mut harness, Role::Button, "Сброс");
    press(&mut harness, Role::Button, mirror);
    assert_eq!(pose(&harness, 3), [0.0; 3]);
}

#[test]
fn morphs_made_from_poses_are_numbered() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("трансформации-морфы", |p| {
        let second = mmd_format::pmx::Morph { name: "Новый морф2".into(), ..p.morphs[0].clone() };
        p.morphs.push(second);
    });
    let mut harness = transforming(&fixture);
    harness.state_mut().transform_mut().unwrap().set_pose(0, [1.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0]);
    for _ in 0..2 {
        press(&mut harness, Role::Button, EDIT);
        press(&mut harness, Role::Button, "Добавить морф кости");
        press(&mut harness, Role::Button, "Да");
    }
    let names: Vec<&str> = pmx(&harness).morphs.iter().map(|m| m.name.as_str()).collect();
    assert_eq!(names, ["улыбка", "Новый морф2", "Новый морф1", "Новый морф3"]);
}

/// Потянуть окно вправо за точку `side` на его правом крае.
pub(super) fn widen(harness: &mut Harness<'_, App>, side: eframe::egui::Pos2) {
    drag(harness, side, side + eframe::egui::vec2(80.0, 0.0));
    harness.run();
}

#[test]
fn the_motion_list_and_the_ik_window_can_be_stretched() {
    use eframe::egui::vec2;
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("трансформации-растянуть", |p| p.bones[1].flags |= mmd_format::pmx::BoneFlags::IK);
    let one = motion(&fixture, "one.vmd", 3.0);
    standard_list(&fixture, &[&one]);
    let mut harness = transforming(&fixture);
    choose(&mut harness, MODE, "Загрузка движений VMD...");
    let line = |harness: &Harness<'_, App>| harness.get_by_role_and_label(Role::ListBoxOption, "0 : one.vmd").rect();
    let before = line(&harness);
    shot(&mut harness, "трансформации-список-движений");
    // Первая строка списка стоит в точке (13, 37) окна шириной 445.
    widen(&mut harness, before.min - vec2(13.0, 37.0) + vec2(445.0, 130.0));
    shot(&mut harness, "трансформации-список-движений-шире");
    let after = line(&harness);
    assert!((after.width() - before.width() - 80.0).abs() < 4.0, "{before:?} {after:?}");

    run(&mut harness, "Трансформации");
    run(&mut harness, "Проигрыватель движений: подчинённый");
    press(&mut harness, Role::Button, "Проигрыватель: Вид");
    shot(&mut harness, "проигрыватель-меню-вид");
    press(&mut harness, Role::Button, "ИК...");
    let line = |harness: &Harness<'_, App>| harness.get_all_by_role_and_label(Role::CheckBox, "0 : голова").last().unwrap().rect();
    let before = line(&harness);
    widen(&mut harness, before.min - vec2(13.0, 26.0) + vec2(182.0, 100.0));
    shot(&mut harness, "проигрыватель-ик-шире");
    let after = line(&harness);
    assert!((after.width() - before.width() - 80.0).abs() < 4.0, "{before:?} {after:?}");
}

#[test]
fn a_motion_list_that_cannot_be_saved_says_so_in_the_words_of_the_original() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = movable("трансформации-список-ошибка");
    let mut harness = transforming(&fixture);
    // Папка на месте файла не даёт его записать.
    fs::create_dir(fixture.dir.join("VmdList.txt")).unwrap();
    choose(&mut harness, MODE, "Загрузка движений VMD...");
    press(&mut harness, Role::Button, "Файл");
    press(&mut harness, Role::Button, "Сохранить список");
    press(&mut harness, Role::Button, "Да");
    assert_eq!(harness.state().transform().unwrap().last_error(), Some("Не удалось сохранить список в файле."));
}

#[test]
fn the_player_names_its_files_and_keeps_the_motion_it_plays() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = movable("проигрыватель-имена");
    let mut harness = open_with_settings(&fixture.path, &fixture.dir.join("settings.json"));
    legacy(&mut harness);
    run(&mut harness, "Проигрыватель движений: подчинённый");
    let texts = |harness: &Harness<'_, App>| -> Vec<String> {
        harness.state().player().unwrap().player_texts().into_iter().skip(1).map(|t| t.1).collect()
    };
    assert_eq!(texts(&harness), ["Движение - ", "Камера - ", "Свет  - "]);
    shot(&mut harness, "проигрыватель-имена");

    let (one, two) = (motion(&fixture, "one.vmd", 3.0), motion(&fixture, "two.vmd", 9.0));
    let list = fixture.dir.join("list.txt");
    fs::write(&list, format!("{}\r\n{}\r\n", one.display(), two.display())).unwrap();
    let player = |harness: &mut Harness<'static, App>, act: fn(&mut App)| {
        act(harness.state_mut().player_mut().unwrap());
        harness.step();
    };
    harness.state_mut().player_mut().unwrap().load_clips(list);
    player(&mut harness, |a| a.start_clip(0));
    assert_eq!(texts(&harness)[0], "Движение - one.vmd");
    player(&mut harness, App::player_start);
    player(&mut harness, |a| a.start_clip(1));
    assert_eq!(texts(&harness)[0], "Движение - one.vmd", "во время проигрывания выбор не действует");
    player(&mut harness, App::player_stop);
    player(&mut harness, |a| a.start_clip(1));
    assert_eq!(texts(&harness)[0], "Движение - two.vmd");
}

fn value_of(harness: &Harness<'_, App>, name: &str) -> String {
    harness.get_by_role_and_label(Role::TextInput, name).value().unwrap_or_default()
}

/// Набрать число и нажать Enter.
pub(super) fn enter(harness: &mut Harness<'_, App>, name: &str, text: &str) {
    fill(harness, name, text);
    harness.key_press(Key::Enter);
    harness.run();
}

/// Файл, брошенный в окно.
#[derive(Debug)]
struct Dropped(PathBuf);

impl eframe::egui::DroppedFile for Dropped {
    fn path(&self) -> &Path {
        &self.0
    }

    fn bytes(&self) -> Result<Vec<u8>, String> {
        fs::read(&self.0).map_err(|e| e.to_string())
    }
}

/// Файл, брошенный в окно проигрывателя.
pub(super) fn drop_to_player(harness: &mut Harness<'_, App>, path: PathBuf) {
    let ctx = harness.ctx.clone();
    harness.state_mut().player_mut().unwrap().player_drop(path, &ctx);
    harness.run();
}

pub(super) fn drop_file(harness: &mut Harness<'_, App>, path: &Path) {
    harness.input_mut().dropped_files.push(Arc::new(Dropped(path.to_owned())));
    harness.run();
}

#[test]
fn morph_sliders_list_the_morphs_of_the_display_frames() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("ползунки-морфов", |p| {
        let morph = |name: &str, panel| Morph { name: name.into(), panel, ..p.morphs[0].clone() };
        let more = [
            morph("первый", MorphPanel::Other),
            morph("второй", MorphPanel::Other),
            morph("вне рамок", MorphPanel::Other),
            morph("системный", MorphPanel::System),
        ];
        p.morphs.extend(more);
        p.display_frames[1].items = [2, 1, 4, 0, 2].map(FrameItem::Morph).to_vec();
    });
    let mut harness = open(&fixture.path, "morphs");
    legacy(&mut harness);
    harness.state_mut().set_physics(false);
    run(&mut harness, "Регулятор морфа…");
    let places = |harness: &Harness<'_, App>| {
        let place = |name: &str| harness.query_by_role_and_label(Role::TextInput, &format!("Сила: {name}")).map(|n| n.rect().top() as i32);
        ["улыбка", "первый", "второй", "вне рамок", "системный"].map(place)
    };
    assert!(places(&harness).iter().all(Option::is_some), "на общей вкладке стоят все");
    press(&mut harness, Role::Tab, "Другое");
    let [smile, first, second, stray, system] = places(&harness);
    assert_eq!([smile, stray, system], [None; 3]);
    assert!(second.unwrap() < first.unwrap(), "порядок — как в рамках");
    shot(&mut harness, "ползунки-морфов");
    press(&mut harness, Role::Tab, "Губы");
    assert!(places(&harness)[0].is_some());

    // Набранное число не обрезается; отмеченные получают его с двумя знаками.
    press(&mut harness, Role::Tab, "Все");
    enter(&mut harness, "Сила: первый", "1.255");
    assert_eq!((harness.state().morph_weight(1), value_of(&harness, "Сила: первый").as_str()), (1.255, "1.255"));
    press(&mut harness, Role::CheckBox, "Отметка: второй");
    enter(&mut harness, "Сила: второй", "-0.504");
    assert_eq!((harness.state().morph_weight(2), value_of(&harness, "Сила: второй").as_str()), (-0.5, "-0.50"));

    // Из брошенных файлов читаются только группы, остальные пропускаются молча.
    let marked = |harness: &Harness<'_, App>, name: &str| is_on(harness, Role::CheckBox, &format!("Отметка: {name}"));
    for (name, text) in [("чужой.txt", "что-то"), ("группы.log", "[MSGROUP]\r\nпервый\r\n")] {
        let path = fixture.dir.join(name);
        fs::write(&path, text).unwrap();
        drop_file(&mut harness, &path);
        assert_eq!(harness.state().last_error(), None, "{name}");
        assert!(marked(&harness, "второй") && !marked(&harness, "первый"), "{name}");
    }
    let path = fixture.dir.join("группы.TXT");
    fs::write(&path, "[MSGROUP]\r\nпервый\r\n").unwrap();
    drop_file(&mut harness, &path);
    assert!(marked(&harness, "первый") && !marked(&harness, "второй"));
}

#[test]
fn a_pose_slider_row_is_dead_until_it_is_ticked() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("ползунки-поз");
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    harness.state_mut().set_physics(false);
    run(&mut harness, "Регулятор поз…");
    harness.state_mut().enter_pose();
    harness.state_mut().set_pose(1, [2.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0]);
    harness.run();
    press(&mut harness, Role::Button, "Правка");
    press(&mut harness, Role::Button, "Применить позу Б");
    press(&mut harness, Role::Button, "Да");
    let row = "Сила: поза, голова";
    let dead = |harness: &Harness<'_, App>| harness.get_by_role_and_label(Role::TextInput, row).accesskit_node().is_disabled();
    let shift = |harness: &Harness<'_, App>| harness.state().pose_of(1).unwrap().0[0];
    assert!(dead(&harness));
    shot(&mut harness, "ползунки-поз");
    // Окно сжимается до 300 на 200 вместе с рамкой: внутри остаётся 161, а кнопка позы стоит на 35.
    let corner = |harness: &Harness<'_, App>| harness.get_by_label("Resize window bottom-right corner").rect().center();
    let from = corner(&harness);
    drag(&mut harness, from, from - vec2(0.0, 350.0));
    harness.run();
    let inside = corner(&harness).y - harness.get_by_role_and_label(Role::Button, "Поза А").rect().top() + 35.0;
    assert!((inside - 161.0).abs() < 2.0, "{inside}");
    shot(&mut harness, "ползунки-поз-низкое");
    // Общий ползунок ведёт и серые строки, а набранное в поле выходит за края.
    enter(&mut harness, "От А до Б", "1.5");
    assert_eq!((shift(&harness), value_of(&harness, row).as_str()), (3.0, "1.50"));
    assert_eq!(value_of(&harness, "От А до Б"), "1.5");
    press(&mut harness, Role::CheckBox, "Отметка: поза, голова");
    assert!(!dead(&harness));
}

#[test]
fn the_edge_of_the_player_takes_any_size() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = movable("проигрыватель-толщина");
    let mut harness = open_with_settings(&fixture.path, &fixture.dir.join("settings.json"));
    legacy(&mut harness);
    run(&mut harness, "Проигрыватель движений: подчинённый");
    press(&mut harness, Role::Button, "Проигрыватель: Вид");
    press(&mut harness, Role::Button, "Контур...");
    enter(&mut harness, "Толщина контура", "25");
    assert_eq!(value_of(&harness, "Толщина контура"), "25.00");
    let child = harness.state_mut().player_mut().unwrap();
    let text = child.view_text();
    assert!(text.contains("<EdgeSize>25</EdgeSize>"));
    assert!(child.put_view(&text.replace("<EdgeSize>25<", "<EdgeSize>12.5<")));
    assert!(child.view_text().contains("<EdgeSize>12.5</EdgeSize>"));
    press(&mut harness, Role::Button, "Проигрыватель: Вид");
    press(&mut harness, Role::Button, "Параметры отображения...");
    shot(&mut harness, "проигрыватель-толщина");
}

#[test]
fn the_player_smooths_edges_as_the_video_card_can() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = movable("проигрыватель-сглаживание");
    let mut harness = open_with_settings(&fixture.path, &fixture.dir.join("settings.json"));
    legacy(&mut harness);
    run(&mut harness, "Проигрыватель движений: подчинённый");
    let kind = |harness: &Harness<'_, App>| {
        let text = harness.state().player().unwrap().view_text();
        text.split("<MultiSamples>").nth(1).unwrap().split('<').next().unwrap().to_owned()
    };
    let load = |harness: &mut Harness<'_, App>, name: &str| {
        let child = harness.state_mut().player_mut().unwrap();
        let text = child.view_text();
        let now = text.split("MultiSamples>").nth(1).unwrap().trim_end_matches("</").to_owned();
        let (from, to) = (format!("<MultiSamples>{now}<"), format!("<MultiSamples>{name}<"));
        assert!(child.put_view(&text.replace(&from, &to)));
        harness.run();
    };
    assert_eq!(kind(&harness), "FourSamples");
    load(&mut harness, "None");
    assert_eq!(kind(&harness), "None");
    // Чего видеокарта не держит, то ничего не меняет, а пункта меню нажать нельзя.
    for (item, name) in [("2х", "TwoSamples"), ("8х", "EightSamples"), ("16х", "SixteenSamples"), ("4х", "FourSamples")] {
        let before = kind(&harness);
        press(&mut harness, Role::Button, "Проигрыватель: Вид");
        press(&mut harness, Role::Button, "Сглаживание");
        let row = harness.get_all_by_role_and_label(Role::CheckBox, item).last().unwrap();
        let able = !row.accesskit_node().is_disabled();
        shot(&mut harness, "проигрыватель-сглаживание");
        harness.key_press(Key::Escape);
        harness.key_press(Key::Escape);
        harness.run();
        load(&mut harness, name);
        assert_eq!(kind(&harness), if able { name.to_owned() } else { before }, "{item}");
        assert_eq!(harness.state().last_error(), None);
        load(&mut harness, "None");
        if able {
            press(&mut harness, Role::Button, "Проигрыватель: Вид");
            press(&mut harness, Role::Button, "Сглаживание");
            press(&mut harness, Role::CheckBox, item);
            assert_eq!(kind(&harness), name, "{item}");
        }
    }
}

/// Модель с вершинным морфом и мягким телом, свободным телом и морфом, который его толкает.
fn physical(name: &str) -> Fixture {
    Fixture::with(name, |p| {
        p.header.version = 2.1;
        p.bones[0].flags |= mmd_format::pmx::BoneFlags::MOVABLE | mmd_format::pmx::BoneFlags::ROTATABLE;
        p.soft_bodies.push(pmx::SoftBody { name: "ткань".into(), material: 0, ..pmx::SoftBody::default() });
        p.rigid_bodies.push(RigidBody { bone: -1, position: [20.0, 60.0, 0.0], ..p.rigid_bodies[1].clone() });
        p.joints.push(Joint { body_a: 2, body_b: -1, position: [20.0, 61.0, 0.0], ..Joint::default() });
        let morph = |name: &str, offsets| Morph { name: name.into(), offsets, ..p.morphs[0].clone() };
        let push = mmd_format::pmx::ImpulseOffset { rigid_body: 2, local: false, velocity: [3.0, 0.0, 0.0], torque: [0.0; 3] };
        let row = mmd_format::pmx::VertexOffset { vertex: 0, offset: [0.0, 0.0, 1.0] };
        let more = [morph("сдвиг", MorphOffsets::Vertex(vec![row])), morph("толчок", MorphOffsets::Impulse(vec![push]))];
        p.morphs.extend(more);
    })
}

#[test]
fn a_posed_model_keeps_what_the_physics_did() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = physical("трансформации-тела");
    let mut harness = transforming(&fixture);
    let on = "Трансформации: Физика";
    if !is_on(&harness, Role::Button, on) {
        press(&mut harness, Role::Button, on);
    }
    let body = |harness: &Harness<'_, App>, body: usize| harness.state().transform().unwrap().shown_body(body).unwrap();
    let fall = |harness: &mut Harness<'_, App>, to: f32| {
        for _ in 0..100 {
            if body(harness, 2)[1] < to {
                break;
            }
            next_frame(harness, 1);
        }
    };
    fall(&mut harness, 59.5);
    assert!((body(&harness, 2)[0] - 20.0).abs() < 1e-3, "пока морф не включён, тело падает прямо");
    harness.state_mut().transform_mut().unwrap().set_morph_weight(2, 1.0);
    fall(&mut harness, 55.0);
    let child = harness.state().transform().unwrap();
    let (posed, falling) = (child.posed_model().unwrap(), body(&harness, 2));
    assert!(falling[0] > 20.1 && falling[1] < 59.0, "{falling:?}");
    assert_eq!(posed.rigid_bodies[2].position, falling);
    assert_eq!(posed.rigid_bodies[1].position, body(&harness, 1));
    let before = pmx(&harness).clone();
    assert_eq!(posed.rigid_bodies[2].size, before.rigid_bodies[2].size);
    assert!(posed.joints[1].position[1] < 59.0, "соединение едет за телом");
    let sagged = |p: &Pmx| p.vertices[1].position[1] < before.vertices[1].position[1] - 0.1;
    assert!(sagged(&posed), "{:?}", posed.vertices[1].position);

    // С пересчётом морфов — то же самое.
    let path = fixture.dir.join("posed.pmx");
    harness.state_mut().transform_mut().unwrap().save_normalized(path.clone());
    harness.run();
    press_now(&mut harness, "OK");
    recounted(&mut harness);
    let saved = Pmx::load(&path).unwrap();
    assert!(saved.rigid_bodies[2].position[1] < 59.0 && sagged(&saved));
    let MorphOffsets::Vertex(rows) = &saved.morphs[1].offsets else { panic!("морф остался вершинным") };
    assert_eq!(rows.len(), 1, "морф под тканью не теряется");
}

#[test]
fn a_posed_model_grows_its_bodies_with_the_bones() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = physical("трансформации-рост");
    let mut harness = transforming(&fixture);
    let on = "Трансформации: Физика";
    if is_on(&harness, Role::Button, on) {
        press(&mut harness, Role::Button, on);
    }
    let name = format!("0 : {}", pmx(&harness).bones[0].name);
    press(&mut harness, Role::ListBoxOption, &name);
    press(&mut harness, Role::Tab, "Размер");
    for (axis, by) in [("X", "2"), ("Y", "3"), ("Z", "1")] {
        fill(&mut harness, &format!("Размер {axis}"), by);
    }
    press(&mut harness, Role::Button, "ОК");
    let before = pmx(&harness).rigid_bodies.clone();
    let posed = harness.state().transform().unwrap().posed_model().unwrap().rigid_bodies;
    let [a, b, c] = [0, 1, 2].map(|i| (before[i].size, posed[i].size));
    assert_eq!(a.1, [a.0[0] * 2.0, a.0[1] * 3.0, a.0[2]]);
    assert_eq!(b.1, [b.0[0] * 2.0, b.0[1] * 3.0, b.0[2]], "размер предка достаётся и потомку");
    assert_eq!(c.1, [c.0[0] * 2.0, c.0[1] * 3.0, c.0[2]], "тело без кости растёт с первой");
}

/// Можно ли нажать кнопку прежнего вида.
fn able(harness: &Harness<'_, App>, label: &str) -> bool {
    !harness.get_all_by_role_and_label(Role::Button, label).last().unwrap().accesskit_node().is_disabled()
}

#[test]
fn a_switched_off_bone_is_locked() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("трансформации-выключенная", |p| {
        use mmd_format::pmx::BoneFlags as F;
        p.bones[0].flags |= F::MOVABLE | F::ROTATABLE;
        p.bones[1].flags |= F::MOVABLE | F::ROTATABLE;
        p.bones[1].flags.0 &= !F::ENABLED.0;
    });
    let mut harness = transforming(&fixture);
    press(&mut harness, Role::Tab, "Значения");
    for (bone, on) in [("0 : центр", true), ("1 : голова", false)] {
        press(&mut harness, Role::ListBoxOption, bone);
        assert_eq!((able(&harness, "Вращ"), able(&harness, "Движ")), (on, on), "{bone}");
    }
    press(&mut harness, Role::Button, "Огранич.");
    assert!(able(&harness, "Вращ") && able(&harness, "Движ"));
}

#[test]
fn recounting_drops_the_vertex_and_group_morphs() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("трансформации-группы", |p| {
        let row = mmd_format::pmx::VertexOffset { vertex: 0, offset: [0.0, 0.0, 1.0] };
        let turn = |x| MorphOffsets::Bone(vec![pmx::BoneOffset { bone: 0, translation: [x, 0.0, 0.0], rotation: [0.0, 0.0, 0.0, 1.0] }]);
        let morph = |name: &str, offsets| Morph { name: name.into(), offsets, ..p.morphs[0].clone() };
        p.morphs = vec![
            morph("вершины", MorphOffsets::Vertex(vec![row])),
            morph("кость", turn(3.0)),
            morph("вторая", turn(5.0)),
            morph("группа", MorphOffsets::Group(vec![pmx::GroupOffset { morph: 2, ratio: 1.0 }])),
        ];
    });
    let mut harness = transforming(&fixture);
    let child = harness.state_mut().transform_mut().unwrap();
    [0, 1, 3].into_iter().for_each(|morph| child.set_morph_weight(morph, 1.0));
    harness.run();
    let path = fixture.dir.join("posed.pmx");
    harness.state_mut().transform_mut().unwrap().save_normalized(path.clone());
    harness.run();
    press_now(&mut harness, "OK");
    recounted(&mut harness);
    let (was, saved) = (pmx(&harness).vertices[0].position, Pmx::load(&path).unwrap());
    // Остаётся только сам морф кости: ни вершинного, ни того, что двигала группа.
    assert_eq!(saved.vertices[0].position, [was[0] + 3.0, was[1], was[2]]);
    let child = harness.state().transform().unwrap();
    assert_eq!([0, 1, 2, 3].map(|morph| child.morph_weight(morph)), [0.0, 1.0, 0.0, 0.0]);
}

#[test]
fn of_dropped_files_only_the_first_one_decides() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = movable("трансформации-бросить-много");
    let mut harness = transforming(&fixture);
    let vpd = fixture.dir.join("поза.VPD");
    let bone = mmd_format::vpd::VpdBone { name: "центр".into(), translation: [2.0, 0.0, 0.0], rotation: [0.0, 0.0, 0.0, 1.0] };
    fs::write(&vpd, mmd_format::vpd::Vpd { bones: vec![bone], ..Default::default() }.to_bytes()).unwrap();
    let drop = |harness: &mut Harness<'_, App>, paths: Vec<PathBuf>| {
        harness.state_mut().transform_mut().unwrap().stage_drop(paths);
        harness.run();
    };
    drop(&mut harness, vec![vpd.clone(), fixture.path.clone()]);
    assert_eq!(moved(&harness), 2.0);
    assert!(harness.query_by_label("Поз. Верш/Норм").is_none(), "второй файл не берут");
    // Модель первой — и всё сразу достаётся главному окну.
    drop(&mut harness, vec![fixture.path.clone(), vpd]);
    assert!(harness.query_by_label("Поз. Верш/Норм").is_some());
    let add = harness.get_by_role_and_label(Role::RadioButton, "Добавить").accesskit_node().toggled();
    assert_eq!(add.map(|t| format!("{t:?}")).as_deref(), Some("True"), "файлов несколько");
}

#[test]
fn a_text_that_is_not_a_pose_is_ignored() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = movable("трансформации-чужой-текст");
    let mut harness = transforming(&fixture);
    press(&mut harness, Role::Button, EDIT);
    press(&mut harness, Role::Button, "Вставить");
    harness.event(eframe::egui::Event::Paste("просто текст".to_owned()));
    harness.run();
    assert_eq!(harness.state().transform().unwrap().last_error(), None);
}

#[test]
fn windows_of_the_hidden_window_stay_closed_except_three() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = movable("трансформации-спрятать");
    let mut harness = transforming(&fixture);
    let all = [
        (MODE, "Параметры физики...", false),
        (MODE, "Загрузка движений VMD...", false),
        (LOOK, "Параметры отображения...", false),
        (LOOK, "Маскировка...", false),
        (LOOK, "Отправить в MMD...", true),
        (LOOK, "Управление позами...", true),
        (LOOK, "Управление морфом...", true),
    ];
    let settings = |harness: &Harness<'_, App>| harness.query_all_by_role_and_label(Role::CheckBox, "Каркас1").next().is_some();
    for (menu, item, _) in all {
        if item == "Параметры отображения..." {
            press(&mut harness, Role::Button, menu);
            press(&mut harness, Role::Button, item);
        } else {
            choose(&mut harness, menu, item);
            assert!(mark(&mut harness, menu, item), "{item}");
        }
    }
    assert!(settings(&harness));
    run(&mut harness, "Трансформации");
    run(&mut harness, "Трансформации");
    assert!(!settings(&harness));
    for (menu, item, back) in all.into_iter().filter(|(_, item, _)| *item != "Параметры отображения...") {
        assert_eq!(mark(&mut harness, menu, item), back, "{item}");
    }
}

#[test]
fn the_counter_names_the_frame_without_a_motion_too() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = movable("трансформации-счётчик");
    let mut harness = transforming(&fixture);
    let text = |harness: &Harness<'_, App>| harness.state().transform().unwrap().stage_counter();
    assert_eq!(text(&harness), None);
    for name in ["Воспроизведение", "Движения"] {
        harness.get_by_role_and_label(Role::Button, &format!("Трансформации: {name}")).click();
        harness.run_steps(2);
        let shown = text(&harness).unwrap();
        assert_eq!(shown.ends_with(" / Frame : 0"), name == "Движения", "{shown}");
    }
}

#[test]
fn poses_of_the_slider_belong_to_the_open_model() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = movable("трансформации-позы-модели");
    let mut harness = transforming(&fixture);
    choose(&mut harness, LOOK, "Управление позами...");
    harness.state_mut().transform_mut().unwrap().set_pose(0, [2.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0]);
    harness.run();
    press(&mut harness, Role::Button, "Правка");
    press(&mut harness, Role::Button, "Применить позу Б");
    press(&mut harness, Role::Button, "Да");
    enter(&mut harness, "От А до Б", "0.5");
    let row = "Сила: поза, центр";
    assert_eq!(value_of(&harness, row), "0.50");

    // Правка той же модели строки собирает заново, а ползунки не трогает.
    rename(&mut harness, "ось");
    assert_eq!(value_of(&harness, row), "0.50");
    assert_eq!(value_of(&harness, "От А до Б"), "0.5");

    let ctx = harness.ctx.clone();
    let path = fixture.dir.join("другая.pmx");
    pmx_of(&fixture).save(&path).unwrap();
    harness.state_mut().open(path, &ctx);
    if harness.query_by_role_and_label(Role::Button, "Да").is_some() {
        press(&mut harness, Role::Button, "Да");
    }
    for _ in 0..1000 {
        harness.step();
        if !harness.state().is_loading() {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    harness.run();
    assert_eq!(pmx(&harness).bones[0].name, "центр");
    assert!(harness.query_by_role_and_label(Role::TextInput, row).is_none(), "позы были другой модели");
}

#[test]
fn only_a_recorded_avi_reports_that_it_is_done() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = movable("проигрыватель-картинки");
    let mut harness = open_with_settings(&fixture.path, &fixture.dir.join("settings.json"));
    legacy(&mut harness);
    run(&mut harness, "Проигрыватель движений: подчинённый");
    press(&mut harness, Role::Button, "Проигрыватель: Файл");
    press(&mut harness, Role::Button, "Запись...");
    press(&mut harness, Role::Button, "BMP");
    fill(&mut harness, "Путь записи", &fixture.dir.join("кадр.bmp").display().to_string());
    for (name, size) in [("Ширина записи", "16"), ("Высота записи", "16"), ("Конечный кадр записи", "1")]
    {
        enter(&mut harness, name, size);
    }
    press_now(&mut harness, "Пуск");
    let done = |fixture: &Fixture| {
        fs::read_dir(&fixture.dir).unwrap().filter(|f| f.as_ref().unwrap().path().extension().is_some_and(|e| e == "bmp")).count()
    };
    for _ in 0..200 {
        harness.step();
        if done(&fixture) == 2 {
            break;
        }
    }
    harness.run();
    assert_eq!(done(&fixture), 2);
    assert_eq!((harness.state().player().unwrap().asked(), harness.state().player().unwrap().last_error()), (None, None));
}

#[test]
fn the_side_of_the_transform_window_is_stretched_by_its_borders() {
    use eframe::egui::vec2;
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = movable("трансформации-границы");
    let mut harness = transforming(&fixture);
    let place = |harness: &Harness<'_, App>, role, label: &str| harness.get_all_by_role_and_label(role, label).last().unwrap().rect();
    let places = |harness: &Harness<'_, App>| {
        [
            place(harness, Role::ListBoxOption, "0 : центр"),
            place(harness, Role::ListBoxOption, "0 : улыбка"),
            place(harness, Role::Button, "Огранич."),
            place(harness, Role::Button, "← из движения"),
        ]
    };
    shot(&mut harness, "трансформации-границы-до");
    let before = places(&harness);
    // Строка костей стоит в пяти точках от края половины, граница частей — в двадцати четырёх над морфами.
    let (left, line) = (before[0].left() - 5.0, before[1].top() - 24.0);
    let from = eframe::egui::pos2(left, before[0].bottom() + 100.0);
    drag(&mut harness, from, from - vec2(80.0, 0.0));
    harness.run();
    shot(&mut harness, "трансформации-границы-шире");
    let wide = places(&harness);
    for n in 0..2 {
        assert!((wide[n].width() - before[n].width() - 80.0).abs() < 6.0, "{before:?} {wide:?}");
    }
    for n in 2..4 {
        assert!((wide[n].min - before[n].min).length() < 1.5, "кнопки держатся правого края: {before:?} {wide:?}");
    }
    // Уже, чем была сначала, половина не становится.
    let edge = eframe::egui::pos2(wide[0].left() - 5.0, from.y);
    drag(&mut harness, edge, edge + vec2(200.0, 0.0));
    harness.run();
    assert!((places(&harness)[0].width() - before[0].width()).abs() < 1.5);

    let middle = eframe::egui::pos2(before[0].left() + 60.0, line);
    drag(&mut harness, middle, middle + vec2(0.0, 60.0));
    harness.run();
    shot(&mut harness, "трансформации-границы-ниже");
    let low = places(&harness);
    assert!((low[1].top() - before[1].top() - 60.0).abs() < 4.0, "{before:?} {low:?}");
    assert!((low[3].top() - before[3].top() - 60.0).abs() < 4.0);
    assert_eq!(low[2], before[2]);
}

#[test]
fn the_transform_window_keeps_its_own_display_settings() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = movable("трансформации-параметры");
    let file = fixture.dir.join("ViewSetting").join("_TransView.vdt");
    let mut harness = open_with_settings(&fixture.path, &fixture.dir.join("settings.json"));
    legacy(&mut harness);
    let main = harness.state().look_text().replace("<BackColor>-1<", "<BackColor>-65536<");
    assert!(harness.state_mut().put_look(&main));
    run(&mut harness, "Трансформации");
    let look = |harness: &Harness<'_, App>| harness.state().transform().unwrap().look_text();
    let has = |harness: &Harness<'_, App>, row: &str| look(harness).contains(row);
    for row in ["<BackColor>-1<", "<ShowVertexS>false<", "<ShowBone>true<", "<FloorShadow>true<", "<SelfShadow>false<"] {
        assert!(has(&harness, row), "{row}: {}", look(&harness));
    }

    press(&mut harness, Role::Button, LOOK);
    press(&mut harness, Role::Button, "Параметры отображения...");
    press(&mut harness, Role::CheckBox, "Норм");
    assert!(!file.exists());
    press(&mut harness, Role::Button, "Файл");
    press(&mut harness, Role::Button, "Сохранить");
    press(&mut harness, Role::Button, "Да");
    let text = fs::read_to_string(&file).unwrap();
    assert!(text.contains("<ShowNormal>true</ShowNormal>"), "{text}");
    drop(harness);

    // Файл ставится, когда окно открывают; выбирают в нём всё равно только кости.
    fs::write(&file, text.replace("<BackColor>-1<", "<BackColor>-16777216<")).unwrap();
    // Прежний вид программа уже запомнила.
    let mut harness = open_with_settings(&fixture.path, &fixture.dir.join("settings.json"));
    run(&mut harness, "Трансформации");
    assert!(has(&harness, "<ShowNormal>true<") && has(&harness, "<BackColor>-16777216<"));
    assert!(!harness.state().look_text().contains("<ShowNormal>true<"));
    assert!(is_on(&harness, Role::Button, "Трансформации: Кости") && !is_on(&harness, Role::Button, "Трансформации: Вершины"));
}

#[test]
fn display_files_of_pmx_editor_are_read_and_written() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = movable("параметры-файл");
    let mut harness = open_with_settings(&fixture.path, &fixture.dir.join("settings.json"));
    legacy(&mut harness);
    let app = harness.state_mut();
    let usual = app.look_text();
    let mut text = usual.clone();
    for (name, from, to) in [
        ("BackColor", "-1", "-14803426"),
        ("ShowSolidBody", "false", "true"),
        ("ShowJoint", "false", "true"),
        ("ZFar", "100000", "1000"),
        ("PerseOff", "false", "true"),
        ("ShowState", "0", "4"),
        ("MaterialType", "0", "1"),
        ("FaceSColor", "-335597006", "2130706432"),
        ("GridSize", "5", "2.5"),
        ("EdgeEnable", "true", "false"),
    ] {
        let (was, now) = (format!("<{name}>{from}</{name}>"), format!("<{name}>{to}</{name}>"));
        assert!(text.contains(&was), "{was}: {text}");
        text = text.replace(&was, &now);
    }
    assert!(app.put_look(&text));
    assert_eq!(app.look_text(), text);
    // Чего в файле нет, то обычное. Вернувшуюся перспективу PMX Editor считает переключённой кнопкой: граница ещё в сто раз дальше.
    assert!(app.put_look("<ViewSettingData></ViewSettingData>"));
    assert!(app.look_text().contains("<ZFar>10000000</ZFar>") && app.look_text().contains("<PerseOff>false</PerseOff>"));
    assert!(app.put_look("<ViewSettingData></ViewSettingData>"));
    assert!(app.look_text().contains("<ZFar>100000</ZFar>") && app.look_text().contains("<PerseOff>false</PerseOff>"));
    assert!(!app.put_look("<Другое/>"));
}

#[test]
fn plugins_reach_the_transform_window() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("трансформации-плагины");
    let mut pmx = Pmx::from_bytes(&fs::read(&fixture.path).unwrap()).unwrap();
    let body = |x: f32| pmx::RigidBody { size: [1.0; 3], position: [x, 5.0, 0.0], ..pmx::RigidBody::default() };
    pmx.rigid_bodies = vec![body(0.0), body(6.0)];
    pmx.joints = vec![pmx::Joint::default(), pmx::Joint::default()];
    fs::write(&fixture.path, pmx.to_bytes().unwrap()).unwrap();
    let mut harness = open(&fixture.path, "Инфо");
    legacy(&mut harness);
    let ctx = harness.ctx.clone();
    let ask = |harness: &mut Harness<'_, App>, words: &[&str]| harness.state_mut().answer_plugin(words, &ctx).unwrap().join("|");

    // Окно ещё не открывали, но оно уже есть, и настройки у него свои.
    assert_eq!(ask(&mut harness, &["window", "transform", "visible"]), "0");
    ask(&mut harness, &["view", "background", "0,1,0", "transform"]);
    ask(&mut harness, &["view", "bodies", "1", "transform"]);
    assert_eq!(ask(&mut harness, &["view", "bodies", ""]), "0");
    assert_eq!(ask(&mut harness, &["window", "transform", "place", "300,200"]), "300,200");
    assert_eq!(ask(&mut harness, &["window", "transform", "size", "900,700"]), "900,700");
    assert_eq!(ask(&mut harness, &["window", "transform", "visible", "1"]), "1");
    harness.run_steps(3);
    assert!(harness.state().is_transforming());
    assert!(harness.state().transform().unwrap().look_text().contains("<BackColor>-16711936<"));

    // Короткий список тел остальных не трогает, а у соединений он говорит обо всех.
    assert_eq!(ask(&mut harness, &["window", "transform", "bodies"]), "1,1");
    let whole = harness.render().unwrap();
    shot(&mut harness, "трансформации_тела");
    assert_eq!(ask(&mut harness, &["window", "transform", "bodies", "0"]), "0,1");
    assert_eq!(ask(&mut harness, &["window", "transform", "bodies", "1,0"]), "1,0");
    assert_eq!(ask(&mut harness, &["window", "transform", "joints", "0,0"]), "0,0");
    assert_eq!(ask(&mut harness, &["window", "transform", "joints", "1"]), "1,1");
    harness.run_steps(3);
    let part = harness.render().unwrap();
    shot(&mut harness, "трансформации_тела_скрыты");
    assert_ne!(whole.as_raw(), part.as_raw(), "скрытое тело не рисуется");

    // «UpdateView» обновляет копию, не сбивая позы.
    harness.state_mut().transform_mut().unwrap().set_pose(0, [1.0, 2.0, 3.0], [0.0, 0.0, 0.0, 1.0]);
    ask(&mut harness, &["window", "transform", "update"]);
    assert_eq!(harness.state().transform().unwrap().pose_of(0).unwrap().0, [1.0, 2.0, 3.0]);
    assert_eq!(ask(&mut harness, &["window", "transform", "bodies"]), "1,0");
    assert_eq!(ask(&mut harness, &["window", "transform", "visible", "0"]), "0");
    assert!(!harness.state().is_transforming());
}

/// Кадры событий в том виде, в каком их отдаёт хозяин плагинов: одна кость едет по X, камера отходит назад.
fn event_file(place: &Path, shifts: &[f32]) -> String {
    let mut bytes: Vec<u8> = [shifts.len() as u32, 1, 1, 1, 0].iter().flat_map(|v| v.to_le_bytes()).collect();
    for x in shifts {
        let bone = [*x, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0];
        let camera = [0.0, 10.0, -50.0 - x, 0.0, 10.0, 0.0, 0.0, 1.0, 0.0, 30.0];
        bytes.extend(bone.iter().chain(&[0.5]).chain(&camera).flat_map(|v| v.to_le_bytes()));
    }
    fs::write(place, bytes).unwrap();
    place.display().to_string()
}

#[test]
fn plugins_drive_the_motion_player() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("проигрыватель-плагины");
    let mut harness = open(&fixture.path, "Инфо");
    let ctx = harness.ctx.clone();
    let ask = |harness: &mut Harness<'_, App>, words: &[&str]| {
        harness.state_mut().answer_plugin(&[&["player"], words].concat(), &ctx).unwrap().join("|")
    };
    let x = |harness: &Harness<'_, App>| harness.state().player().unwrap().posed_bone(0).map_or(0.0, |p| p[0]).round();
    // В новом виде такого окна нет.
    assert_eq!(ask(&mut harness, &["open"]), "");
    legacy(&mut harness);
    // Закрытое окно просьбы пропускает.
    assert_eq!(["booted", "play", "stop"].map(|w| ask(&mut harness, &[w])), ["0"; 3]);
    assert_eq!([["camera", "1"], ["bones", "1"]].map(|w| ask(&mut harness, &w)), ["0"; 2]);

    // Модель и движение плагин даёт свои; чего не дал, то остаётся.
    let mut other = pmx(&harness).clone();
    other.bones[1].name = "другая".into();
    let model = fixture.dir.join("чужая.pmx");
    other.save(&model).unwrap();
    let model = model.display().to_string();
    let vmd = fixture.dir.join("ход.vmd").display().to_string();
    let key = |frame: u32, x: f32| mmd_format::vmd::BoneKey {
        name: other.bones[0].name.as_str().into(),
        frame,
        position: [x, 0.0, 0.0],
        rotation: [0.0, 0.0, 0.0, 1.0],
        interpolation: mmd_format::vmd::BoneKey::pack([[20, 20, 107, 107]; 4], false),
    };
    let motion = mmd_format::vmd::Vmd { bones: vec![key(0, 7.0), key(20, 7.0)], ..Default::default() };
    fs::write(&vmd, motion.to_bytes()).unwrap();
    assert_eq!(ask(&mut harness, &["open", &model, "где-то/чужая.pmx", &vmd, "где-то/ход.vmd"]), "1");
    harness.run_steps(3);
    let bone = |harness: &Harness<'_, App>| harness.state().player().unwrap().document().unwrap().pmx().bones[1].name.clone();
    assert_eq!(bone(&harness), "другая");
    assert_eq!(x(&harness), 7.0);
    assert!(harness.state().player().unwrap().player_texts().iter().any(|t| t.1.contains("ход.vmd")));
    assert_eq!(ask(&mut harness, &["open", "", "", "", ""]), "1");
    assert_eq!((bone(&harness).as_str(), x(&harness)), ("другая", 7.0));
    assert_eq!(ask(&mut harness, &["bones"]), "0");
    assert_eq!((ask(&mut harness, &["bones", "1"]), ask(&mut harness, &["bones"])), ("1".into(), "1".into()));

    // События: пока идут, работает только кнопка запуска, и камеру они ведут без «Режиссёра».
    let file = event_file(&fixture.dir.join("событие.vme"), &(1..=40).map(|x| x as f32).collect::<Vec<_>>());
    assert_eq!(ask(&mut harness, &["event", &file, "40"]), "1");
    harness.run_steps(2);
    assert!(!able(&harness, "Проигрыватель: Правка") && able(&harness, "Проигрыватель: Файл"));
    assert_eq!((ask(&mut harness, &["play"]), ask(&mut harness, &["camera"])), ("1".into(), "0".into()));
    harness.step();
    // Шаг теста длинный, но кадров события больше четырёх за раз не проходит и ни один не теряется.
    assert_eq!(x(&harness), 4.0);
    assert!(!able(&harness, "Проигрыватель: Файл"));
    assert!(harness.get_by_role_and_label(Role::CheckBox, "Повтор").accesskit_node().is_disabled());
    shot(&mut harness, "проигрыватель_событие");
    harness.run_steps(30);

    // Прошли до конца: поза первого кадра, «Режиссёр» включился сам, а дальше это обычное движение.
    assert_eq!((x(&harness), ask(&mut harness, &["camera"])), (1.0, "1".into()));
    assert!(!harness.get_by_role_and_label(Role::CheckBox, "Повтор").accesskit_node().is_disabled());
    assert!(able(&harness, "Проигрыватель: Файл") && !able(&harness, "Проигрыватель: Правка"));
    let field = harness.get_by_role_and_label(Role::TextInput, "Показанный кадр");
    field.focus();
    harness.run_steps(2);
    harness.key_press_modifiers(eframe::egui::Modifiers::COMMAND, eframe::egui::Key::A);
    harness.get_by_role_and_label(Role::TextInput, "Показанный кадр").type_text("1");
    harness.key_press(eframe::egui::Key::Enter);
    harness.run_steps(3);
    assert_eq!(x(&harness), 2.0);
    let eye = harness.state_mut().player_mut().unwrap().answer_plugin(&["camera", "position"], &ctx).unwrap();
    assert!(eye[0].ends_with("-52"), "{eye:?}");
    // Испорченный файл ничего не меняет.
    fs::write(&file, [0; 7]).unwrap();
    assert_eq!(ask(&mut harness, &["event", &file, "3"]), "0");
}

/// То же настоящим плагином через его хозяина. Папки называют `PMX_OLD_EDITOR` и `PMX_QUIET_PLUGINS`.
#[test]
#[cfg(windows)]
fn a_real_plugin_commands_the_windows() {
    let (Some(editor), Some(_)) = (std::env::var_os("PMX_OLD_EDITOR"), std::env::var_os("PMX_QUIET_PLUGINS")) else { return };
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("real_windows");
    let mut harness = with_old_plugins(&fixture, editor.into(), fixture.path.clone());
    legacy(&mut harness);
    assert!(harness.state_mut().run_old_plugin("QuietWindows", None));
    let place = |a: &App| a.player().and_then(|p| p.posed_bone(0)).map(|at| at[0].round());
    wait_plugin(&mut harness, "событие", &|a| a.last_error().is_some() || place(a) == Some(9.0));
    assert_eq!(harness.state().last_error(), None);
    // Прошедшее событие возвращается к первому кадру и включает «Режиссёра» ради освещения.
    wait_plugin(&mut harness, "конец", &|a| place(a) == Some(8.0));
    assert!(!harness.state().is_transforming());
    assert!(harness.state().transform().unwrap().look_text().contains("<ShowNormal>true<"));
}
