//! Прежний вид Sabi ведёт себя как PMX Editor: transform.

#[allow(unused_imports)]
use super::*;
use mmd_format::vmd::{BoneKey, Vmd};
use pmx_doc::ops::List;

/// Образец, в котором первую кость можно двигать, и настройки рядом: в той же папке лежит обычный список движений.
fn movable(name: &str) -> Fixture {
    Fixture::with(name, |p| {
        p.bones[0].flags |= mmd_format::pmx::BoneFlags::MOVABLE | mmd_format::pmx::BoneFlags::ROTATABLE;
    })
}

/// Окно «Трансформации» прежнего вида.
fn transforming(fixture: &Fixture) -> Harness<'static, App> {
    let mut harness = open_with_settings(&fixture.path, &fixture.dir.join("settings.json"));
    legacy(&mut harness);
    run(&mut harness, "Трансформации");
    harness
}

/// Движение, в котором первая кость за секунду уходит на `x`.
fn motion(fixture: &Fixture, name: &str, x: f32) -> PathBuf {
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
fn standard_list(fixture: &Fixture, paths: &[&PathBuf]) {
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

fn choose(harness: &mut Harness<'_, App>, menu: &str, item: &str) {
    press(harness, Role::Button, menu);
    press(harness, Role::CheckBox, item);
}

/// На сколько сдвинута первая кость.
fn moved(harness: &Harness<'_, App>) -> f32 {
    harness.state().transform().unwrap().pose_of(0).map_or(0.0, |p| p.0[0])
}

fn next_frame(harness: &mut Harness<'_, App>, count: usize) {
    for _ in 0..count {
        harness.key_press_modifiers(Modifiers::COMMAND, Key::Space);
        harness.run();
    }
}

const MODE: &str = "Трансформации: Режим";
const EDIT: &str = "Трансформации: Правка";
const LOOK: &str = "Трансформации: Вид";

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
    assert!(harness.query_by_role_and_label(Role::Button, "Отмена").is_some());
    shot(&mut harness, "трансформации-прогресс");
    press_now(&mut harness, "Отмена");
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
