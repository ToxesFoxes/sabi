//! Прежний вид Sabi ведёт себя как PMX Editor: меню «Правка» 3D-окна и выбор всего, что в нём видно.

use mmd_format::pmx::{BoneFlags, Skinning};
use pmx_doc::ops::List;

use super::*;

/// Строка подменю в меню «Правка» 3D-окна.
fn edit_row(harness: &mut Harness<'_, App>, sub: &str, row: &str) {
    menu(harness, "3D: Правка", sub);
    harness.get_all_by_label(row).last().unwrap().click();
    harness.run();
}

/// Ответить «Да» на этот вопрос.
fn agree(harness: &mut Harness<'_, App>, question: &str) {
    assert_eq!(harness.state().asked(), Some(question));
    press(harness, Role::Button, "Да");
}

/// Прочесть и закрыть окошко с итогом.
fn told(harness: &mut Harness<'_, App>, text: &str) {
    assert_eq!(harness.state().asked(), Some(text));
    press(harness, Role::Button, "OK");
    assert_eq!(harness.state().asked(), None);
}

fn failed(harness: &mut Harness<'_, App>, text: &str) {
    assert_eq!(harness.state().last_error(), Some(text));
    press(harness, Role::Button, "OK");
    assert_eq!(harness.state().last_error(), None);
}

/// Окошко с полем: что в нём предложено, что набрать; дальше — «OK».
fn typed(harness: &mut Harness<'_, App>, title: &str, offered: &str, text: &str) {
    assert_eq!(harness.get_by_role_and_label(Role::TextInput, title).value().as_deref(), Some(offered));
    harness.get_by_role_and_label(Role::TextInput, title).focus();
    harness.run();
    command_key(harness, Key::A);
    harness.get_by_role_and_label(Role::TextInput, title).type_text(text);
    harness.run();
    assert_eq!(harness.get_by_role_and_label(Role::TextInput, title).value().as_deref(), Some(text));
    press(harness, Role::Button, "OK");
}

/// Щёлкнуть в пустоте 3D-вида, чтобы клавиши относились к нему.
fn enter_view(harness: &mut Harness<'_, App>) {
    let place = at(harness, [-9.0, 14.0, 0.0]);
    drag(harness, place, place);
}

/// Оставить включёнными кнопки только этих видов: В, П, К, С, З.
pub fn only_kinds(harness: &mut Harness<'_, App>, on: [bool; 5]) {
    let names = ["вершинами", "гранями", "костями", "телами", "соединениями"];
    for (name, on) in names.into_iter().zip(on) {
        let title = format!("Работать с {name}");
        if harness.state().is_command_on(&title) != on {
            run(harness, &title);
        }
    }
}

#[test]
fn the_old_menu_reflects_the_model_with_its_names() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("отражение", |p| p.bones[1].name = "左腕".into());
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    let before = pmx(&harness).clone();
    menu(&mut harness, "3D: Правка", "Отразить модель");
    assert!(harness.state().asked().is_some_and(|text| text.starts_with("Отразить модель?\n")));
    shot(&mut harness, "legacy_mirror_question");
    assert_eq!(*pmx(&harness), before, "сначала вопрос");
    press(&mut harness, Role::Button, "Да");
    let p = pmx(&harness);
    assert_eq!((p.vertices.len(), p.vertices[0].position), (4, [5.0, 0.0, 0.0]), "модель отражена, а не удвоена");
    assert_eq!((p.bones[1].name.as_str(), &p.faces[..3]), ("右腕", &[0, 2, 1][..]));
    undo(&mut harness);
    assert_eq!(*pmx(&harness), before);
}

#[test]
fn old_bone_rows_make_operation_bones_mirror_places_and_gather_ik() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("кости-меню", |p| {
        p.bones[1].name = "左ひざ".into();
        p.bones[1].position = [3.0, 8.0, 0.0];
        p.bones.push(Bone { name: "右ひざ".into(), position: [-1.0, 1.0, 0.0], ..p.bones[0].clone() });
        p.bones.push(Bone { name: "左足首".into(), position: [3.0, 1.0, 0.0], ..p.bones[0].clone() });
        let mut ik = Bone { name: "左足ＩＫ".into(), position: [3.0, 1.0, 1.0], ..p.bones[0].clone() };
        ik.flags.set(BoneFlags::IK, true);
        p.bones.push(ik);
    });
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);

    harness.state_mut().select(List::Bones, Some(1));
    edit_row(&mut harness, "Кость", "Отразить выделение");
    assert_eq!((harness.state().asked(), harness.state().selected_all(List::Bones)), (None, vec![2]), "выбрана пара");
    assert_eq!(pmx(&harness).bones[2].position, [-3.0, 8.0, 0.0]);

    let parents: Vec<i32> = pmx(&harness).bones.iter().map(|b| b.parent).collect();
    harness.state_mut().select(List::Bones, Some(3));
    edit_row(&mut harness, "Кость", "Связать");
    assert_eq!(pmx(&harness).bones.len(), 5);
    agree(&mut harness, "Добавить к выбранным костям операционные?\nКости, которые уже наследуют движение, останутся как есть.");
    assert_eq!(pmx(&harness).bones.len(), 6, "операционная кость, а не цепочка");
    undo(&mut harness);
    assert_eq!(pmx(&harness).bones.iter().map(|b| b.parent).collect::<Vec<_>>(), parents);

    // Без кости IK и с одной костью цепочки не собрать.
    harness.state_mut().select(List::Bones, Some(4));
    run(&mut harness, "Создать IK из выбранных костей");
    assert_eq!((harness.state().asked(), harness.state().last_error()), (None, None));
    harness.state_mut().select_many(List::Bones, &[1, 3]);
    run(&mut harness, "Создать IK из выбранных костей");
    failed(&mut harness, "Среди выбранных костей нет кости ИК.");
    harness.state_mut().select_many(List::Bones, &[1, 3, 4]);
    edit_row(&mut harness, "Кость", "Создать ИК");
    agree(&mut harness, "Создать ИК из выбранной кости?");
    told(&mut harness, "ИК создана.");
    let ik = &pmx(&harness).bones[4].ik;
    assert_eq!((ik.target, ik.loop_count, ik.links.len(), ik.links[0].bone), (3, 2, 1, 1));
    assert!(ik.links[0].limit.is_some(), "колену нужен предел");
}

#[test]
fn neighbour_rows_of_the_old_menu_spread_over_faces() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("соседи", |p| {
        // Третья грань касается остальных одной вершиной.
        for x in [7.0, 9.0] {
            p.vertices.push(Vertex { position: [x, 0.0, 0.0], ..p.vertices[3].clone() });
        }
        p.faces.extend([3, 4, 5]);
        p.materials[1].index_count = 6;
    });
    let mut harness = open(&fixture.path, "vertices");
    legacy(&mut harness);
    only_kinds(&mut harness, [true, true, false, false, false]);
    harness.state_mut().pick_vertices([0, 1, 2]);
    edit_row(&mut harness, "Полигон", "Выделить соседние полигоны");
    assert_eq!(harness.state().chosen_faces(), [0, 1], "общей вершины мало");
    assert_eq!(harness.state().selected_vertices(), [0, 1, 2, 3]);
    // Без кнопки «В» растут одни грани, а углы выбирает соседняя строка.
    only_kinds(&mut harness, [false, true, false, false, false]);
    harness.state_mut().pick_vertices([0, 1, 2]);
    enter_view(&mut harness);
    harness.state_mut().pick_vertices([0, 1, 2]);
    harness.key_press_modifiers(Modifiers::COMMAND, Key::X);
    harness.run();
    assert_eq!((harness.state().chosen_faces(), harness.state().selected_vertices().len()), (vec![0, 1], 3));
    edit_row(&mut harness, "Полигон", "Выбрать смежные вершины");
    assert_eq!((harness.state().chosen_faces(), harness.state().selected_vertices()), (vec![0, 1], vec![0, 1, 2, 3]));
}

#[test]
fn everything_shown_is_chosen_inverted_and_brought_back_at_once() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("выбрать-всё");
    let mut harness = open(&fixture.path, "info");
    legacy(&mut harness);
    only_kinds(&mut harness, [true, true, true, true, false]);
    harness.state_mut().select(List::Joints, Some(0));
    let chosen = |h: &Harness<App>| {
        let s = h.state();
        let count = |list| s.selected_all(list).len();
        [s.selected_vertices().len(), s.chosen_faces().len(), count(List::Bones), count(List::Bodies), count(List::Joints)]
    };
    menu(&mut harness, "3D: Правка", "Выбрать всё");
    assert_eq!(chosen(&harness), [4, 2, 2, 2, 0], "вид без кнопки остаётся без выбора");

    // Скрытое маской не выбирается, и грани на нём тоже.
    harness.state_mut().pick_vertices([1]);
    run(&mut harness, "Скрыть выбранное");
    menu(&mut harness, "3D: Правка", "Выбрать всё");
    assert_eq!(chosen(&harness), [3, 1, 2, 2, 0]);
    run(&mut harness, "Показать всё скрытое");

    harness.state_mut().pick_vertices([0]);
    harness.state_mut().select(List::Bones, Some(0));
    harness.state_mut().select(List::Bodies, None);
    harness.run();
    menu(&mut harness, "3D: Правка", "Инвертировать выделение");
    assert_eq!(harness.state().selected_vertices(), [1, 2, 3]);
    assert_eq!((harness.state().selected_all(List::Bones), harness.state().selected_all(List::Bodies)), (vec![1], vec![0, 1]));

    // Возврат — тоже для всех видов сразу.
    harness.state_mut().pick_vertices([2]);
    harness.state_mut().select(List::Bones, Some(0));
    harness.run();
    harness.state_mut().pick_vertices([]);
    harness.state_mut().select(List::Bones, None);
    harness.run();
    menu(&mut harness, "3D: Правка", "Вернуть выбор");
    assert_eq!((harness.state().selected_vertices(), harness.state().selected_all(List::Bones)), (vec![2], vec![0]));
}

#[test]
fn mirrored_copies_of_everything_chosen_are_made_after_a_question() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("копии", |p| {
        p.bones[1].name = "左腕".into();
        p.vertices.iter_mut().for_each(|v| v.skinning = Skinning::Bdef1 { bone: 1 });
    });
    let mut harness = open(&fixture.path, "info");
    legacy(&mut harness);
    only_kinds(&mut harness, [true, true, true, false, false]);
    harness.state_mut().pick_vertices([0, 1, 2]);
    harness.state_mut().select(List::Bones, Some(1));
    harness.state_mut().select(List::Bodies, Some(0));
    edit_row(&mut harness, "Объект", "Создать зеркальный");
    agree(&mut harness, "Создать зеркальное отображение выбранного объекта?");
    harness.run();
    let p = pmx(&harness);
    assert_eq!((p.vertices.len(), p.faces.len(), p.bones.len(), p.rigid_bodies.len()), (7, 9, 3, 2), "тела выключены");
    assert_eq!((p.bones[2].name.as_str(), &p.vertices[4].skinning), ("右腕", &Skinning::Bdef1 { bone: 2 }));
    assert_eq!(&p.faces[3..6], [4, 6, 5]);
    assert_eq!((harness.state().selected_vertices(), harness.state().chosen_faces()), (vec![0, 1, 2], vec![0]));
    assert_eq!(harness.state().selected_all(List::Bones), [1], "выбор прежний");
    // Нечего отражать — нечего и предлагать.
    harness.state_mut().pick_vertices([]);
    harness.state_mut().select(List::Bones, None);
    let ctx = harness.ctx.clone();
    assert!(!harness.state_mut().run_command("Зеркальная пара", &ctx));
}

#[test]
fn face_commands_of_the_old_menu_use_and_keep_the_chosen_faces() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("грани-меню");
    let mut harness = open(&fixture.path, "info");
    legacy(&mut harness);
    only_kinds(&mut harness, [false, true, false, false, false]);
    let pick_one = |h: &mut Harness<App>| {
        h.state_mut().pick_vertices([]);
        run(h, "Выбор по граням");
        let place = at(h, [-4.0, 9.0, 0.0]);
        drag(h, place, place);
        assert_eq!((h.state().chosen_faces(), h.state().selected_vertices()), (vec![0], vec![]), "грань выбрана без вершин");
    };
    pick_one(&mut harness);
    run(&mut harness, "Вывернуть грани");
    harness.run();
    assert_eq!(pmx(&harness).faces, [0, 2, 1, 0, 2, 3]);
    assert_eq!(harness.state().chosen_faces(), [0], "грань осталась выбранной и после правки");
    run(&mut harness, "Повернуть диагональ");
    failed(&mut harness, "Выберите две смежные грани.");

    run(&mut harness, "Оторвать каждую грань");
    agree(&mut harness, "Отделить общие вершины выбранной грани?");
    harness.run();
    assert!(pmx(&harness).vertices.len() > 4);
    assert_eq!((harness.state().chosen_faces(), harness.state().selected_vertices().len()), (vec![0], 0));
    undo(&mut harness);
    // С кнопкой «В» после отрыва выбраны и углы граней.
    only_kinds(&mut harness, [true, true, false, false, false]);
    harness.state_mut().pick_vertices([0, 1, 2]);
    run(&mut harness, "Оторвать грани");
    harness.run();
    // Выбранное осталось на своих вершинах, сосед отошёл, а щель закрыли шесть граней.
    assert_eq!(harness.state().selected_vertices(), [0, 1, 2]);
    assert_eq!(harness.state().chosen_faces(), [0]);
    let p = pmx(&harness);
    assert_eq!((p.vertices.len(), p.faces.len() / 3, p.materials[0].index_count), (7, 8, 21));
    assert_eq!(p.faces[..3], [0, 2, 1]);
    assert!(p.faces[21..].iter().all(|v| *v > 2), "у соседа свои вершины");
    menu(&mut harness, "3D: Правка", "Выбрать всё");

    run(&mut harness, "Удалить повторы среди выбранных");
    agree(&mut harness, "Удалить повторяющиеся грани?");
    told(&mut harness, "Повторяющиеся полигоны не найдены.");
    let vertices = harness.state().selected_vertices();
    run(&mut harness, "Удалить грани");
    agree(&mut harness, "Удалить выбранную поверхность? Вершины останутся.");
    harness.run();
    assert!(pmx(&harness).faces.is_empty());
    assert_eq!((harness.state().chosen_faces(), harness.state().selected_vertices()), (vec![], vertices));
}

#[test]
fn old_menu_rows_ask_first_and_tell_the_result() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("вопросы", |p| {
        p.faces.extend([0, 1, 2, 1, 1, 2]);
        p.materials[1].index_count = 9;
    });
    let mut harness = open(&fixture.path, "info");
    legacy(&mut harness);
    only_kinds(&mut harness, [true, true, true, false, false]);
    let before = pmx(&harness).clone();
    for title in [
        "Усечь в новый материал",
        "Усечь, оторвав вершины",
        "Оторвать каждую грань",
        "Нормали по граням",
        "Пересчитать нормали",
        "Сбросить все веса",
        "Сбросить веса выбранных",
        "Выровнять вес кости",
        "Приблизить вес кости к среднему",
        "Привязка SDEF",
        "Привязка QDEF",
        "Привязка BDEF",
        "Дублировать над костью",
        "Дублировать под костью",
        "Промежуточные кости",
        "Операционные кости",
        "Локальные оси по направлению",
        "Убрать локальные оси",
        "Закрепить ось вращения",
        "Тела на костях",
        "Динамические тела на костях",
        "Соединения на костях",
        "Тела и соединения на костях",
        "UV-декаль",
        "Зеркальная пара",
        "Отразить модель",
    ] {
        harness.state_mut().pick_vertices(0..4);
        harness.state_mut().select_many(List::Bones, &[0, 1]);
        run(&mut harness, title);
        assert!(harness.state().asked().is_some_and(|t| t.ends_with('?') || t.contains("?\n")), "«{title}» спрашивает");
        press(&mut harness, Role::Button, "Нет");
        assert_eq!((harness.state().asked(), pmx(&harness) == &before), (None, true), "«Нет» ничего не меняет: {title}");
    }

    run(&mut harness, "Привязка QDEF");
    agree(&mut harness, "Применить метод деформации QDEF?\n(только выбранные вершины)");
    told(&mut harness, "Готово.");
    run(&mut harness, "Привязка BDEF");
    agree(&mut harness, "Применить метод деформации BDEF?");
    told(&mut harness, "Выполнено.");
    run(&mut harness, "Локальные оси по направлению");
    agree(&mut harness, "Направить локальные оси выбранных костей вдоль них?");
    told(&mut harness, "2 костей изменено.");
    run(&mut harness, "Убрать локальные оси");
    agree(&mut harness, "Сбросить локальную ось выбранной кости?");
    told(&mut harness, "2 изменено костей.");
    run(&mut harness, "Привязать к ближайшей кости");
    told(&mut harness, "4 вершин с применённым весом.");
    run(&mut harness, "Сгладить нормали");
    typed(&mut harness, "Расстояние ближ верш", "0.001", "0.001");
    told(&mut harness, "Рядом с вершиной не найден");
    run(&mut harness, "Удалить повторы среди выбранных");
    agree(&mut harness, "Удалить повторяющиеся грани?");
    told(&mut harness, "Удалено полигонов: 1.");
    // Дефектные ищут только среди выбранных граней.
    let ctx = harness.ctx.clone();
    assert!(!harness.state_mut().run_command("Удалить вырожденные грани", &ctx), "после удаления ничего не выбрано");
    harness.state_mut().pick_vertices([0, 2, 3]);
    run(&mut harness, "Удалить вырожденные грани");
    agree(&mut harness, "Удалить дефектные грани?");
    told(&mut harness, "Дефектные полигоны не найдены.");
    harness.state_mut().pick_vertices(0..4);
    run(&mut harness, "Удалить вырожденные грани");
    agree(&mut harness, "Удалить дефектные грани?");
    told(&mut harness, "Удалено полигонов: 1.");
    assert_eq!((harness.state().chosen_faces().len(), harness.state().selected_vertices().len()), (0, 4));
    harness.state_mut().pick_vertices(0..4);
    run(&mut harness, "Удалить вырожденные грани");
    agree(&mut harness, "Удалить дефектные грани?");
    told(&mut harness, "Дефектные полигоны не найдены.");
    assert_eq!(pmx(&harness).faces, [0, 1, 2, 0, 2, 3]);
}

/// Новый вид ни о чём из этого не спрашивает.
#[test]
fn the_modern_look_still_acts_at_once() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("без-вопросов");
    let mut harness = open(&fixture.path, "vertices");
    run(&mut harness, "Выбрать всё");
    for title in ["Привязка QDEF", "Усечь в новый материал", "Сбросить все веса", "Отразить модель"]
    {
        let before = pmx(&harness).clone();
        run(&mut harness, title);
        assert_eq!(harness.state().asked(), None, "{title}");
        assert!(*pmx(&harness) != before || title == "Сбросить все веса", "{title}");
    }
    harness.state_mut().pick_vertices([0, 1, 2]);
    run(&mut harness, "Обратить выбор вершин");
    assert_eq!(harness.state().selected_vertices(), [3]);
    run(&mut harness, "Вернуть прежний выбор");
    assert_eq!(harness.state().selected_vertices(), [0, 1, 2]);
}

/// Где сходятся четыре вида: по кнопкам камеры в их углах.
fn cross(harness: &Harness<'_, App>) -> eframe::egui::Pos2 {
    let rect = |name| harness.get_by_role_and_label(Role::Button, name).rect();
    eframe::egui::pos2(rect("Камера: наклон 0").right() + 1.0, rect("Камера: сдвиг 1").top() - 1.0)
}

#[test]
fn each_border_of_the_four_views_is_dragged_along_its_whole_length() {
    use eframe::egui::vec2;
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("границы");
    let mut harness = open(&fixture.path, "info");
    legacy(&mut harness);
    run(&mut harness, "Четыре вида");
    let close = |a: eframe::egui::Pos2, b: eframe::egui::Pos2| (a - b).length() < 1.5;
    let start = cross(&harness);
    // Граница между левыми и правыми видами: вниз она не едет.
    drag(&mut harness, start + vec2(4.0, 80.0), start + vec2(44.0, 110.0));
    let now = cross(&harness);
    assert!(close(now, start + vec2(49.0, 0.0)), "{start} {now}");
    drag(&mut harness, now + vec2(-80.0, -4.0), now + vec2(-60.0, 26.0));
    let now = cross(&harness);
    assert!(close(now, start + vec2(49.0, 31.0)), "{start} {now}");
    drag(&mut harness, now, start - vec2(5.0, 5.0));
    assert!(close(cross(&harness), start), "за перекрестье едут обе");
    // Меньше наименьшего вид не станет, а выбор от протяжки не меняется.
    harness.state_mut().pick_vertices([0]);
    drag(&mut harness, start + vec2(0.0, 80.0), start + vec2(-9000.0, 80.0));
    assert!(close(cross(&harness), start), "за окном граница стоит");
    let top = harness.get_by_role_and_label(Role::Button, "Камера: сдвиг 0").rect().top();
    drag(&mut harness, start + vec2(80.0, 0.0), eframe::egui::pos2(start.x + 80.0, top + 30.0));
    assert!(close(cross(&harness), eframe::egui::pos2(start.x, top + 60.0)), "{}", cross(&harness));
    assert_eq!(harness.state().selected_vertices(), [0]);
}

#[test]
fn side_views_of_the_old_look_keep_their_place_and_name_their_side() {
    use eframe::egui::vec2;
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("боковые");
    let mut harness = open(&fixture.path, "info");
    legacy(&mut harness);
    let first = harness.state().camera_place(1);
    run(&mut harness, "Четыре вида");
    assert_eq!(harness.state().camera_place(1), first, "вид не подгоняется под модель");
    let slide = harness.get_by_role_and_label(Role::Button, "Камера: сдвиг 1").rect().center();
    drag(&mut harness, slide, slide + vec2(20.0, 10.0));
    let moved = harness.state().camera_place(1);
    assert_ne!(moved, first);
    run(&mut harness, "Четыре вида");
    run(&mut harness, "Четыре вида");
    assert_eq!(harness.state().camera_place(1), moved);
    shot(&mut harness, "legacy_four_views");
    let main = harness.state().camera_place(0);
    for pane in 1..=3 {
        let [eye, target] = harness.state().camera_place(pane);
        press(&mut harness, Role::Button, &format!("Камера: сторона {pane}"));
        let now = harness.state().camera_place(pane);
        // Знак меняют две координаты: сверху — X и Y, спереди и сбоку — X и Z.
        let side = if pane == 3 { [-1.0, -1.0, 1.0] } else { [-1.0, 1.0, -1.0] };
        let mirrored = [eye, target].map(|p| [0, 1, 2].map(|k| p[k] * side[k]));
        assert!(near(mirrored[0], now[0], 1e-2) && near(mirrored[1], now[1], 1e-2), "{pane}: {mirrored:?} {now:?}");
    }
    assert_eq!(harness.state().camera_place(0), main, "главный вид стоит на месте");
    shot(&mut harness, "legacy_four_views_reversed");
    // Запрет сброса — дело главного вида.
    press(&mut harness, Role::Button, "Камера: сторона 1");
    // Развёрнут только вид сверху: вбок он едет навстречу виду спереди.
    let slide = harness.get_by_role_and_label(Role::Button, "Камера: сдвиг 1").rect().center();
    drag(&mut harness, slide, slide + vec2(30.0, 0.0));
    let [front, below] = [1, 3].map(|pane| harness.state().camera_place(pane)[1][0]);
    assert!(front.abs() > 1.0 && (front + below).abs() < 1e-3, "{front} {below}");
    camera_row(&mut harness, 0, Some("Сброс"), "Сброс крепления");
    camera_row(&mut harness, 1, None, "Сброс");
    assert_eq!(harness.state().camera_place(1), first);
}

/// Строка меню камеры, в самом меню или в его подменю.
fn camera_row(harness: &mut Harness<'_, App>, pane: usize, sub: Option<&str>, row: &str) {
    right_click(harness, &format!("Камера: сдвиг {pane}"));
    if let Some(sub) = sub {
        harness.get_all_by_label(sub).last().unwrap().click();
        harness.run();
    }
    let rows: Vec<_> = harness.get_all_by_label(row).collect();
    let row = if sub.is_none() { rows.first() } else { rows.last() };
    row.unwrap().click();
    harness.run();
}

#[test]
fn the_camera_menu_sets_its_reset_place_at_once_and_asks_before_forgetting_it() {
    use eframe::egui::vec2;
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("сброс-камеры");
    let mut harness = open(&fixture.path, "info");
    legacy(&mut harness);
    let place = |h: &Harness<App>| h.state().camera_place(0);
    let slide = |h: &mut Harness<App>| {
        let from = h.get_by_role_and_label(Role::Button, "Камера: сдвиг 0").rect().center();
        drag(h, from, from + vec2(30.0, 10.0));
    };
    camera_row(&mut harness, 0, None, "Сброс");
    let first = place(&harness);
    assert_eq!(first[1], [0.0, 10.0, 0.0]);
    // Забывать нечего и восстанавливать нечего: ни вопроса, ни ошибки.
    camera_row(&mut harness, 0, Some("Сброс"), "Вернуться к начальному состоянию");
    camera_row(&mut harness, 0, Some("Управление камерой"), "Восстановить");
    assert_eq!((harness.state().asked(), harness.state().last_error()), (None, None));

    slide(&mut harness);
    let own = place(&harness);
    assert_ne!(own, first);
    camera_row(&mut harness, 0, Some("Сброс"), "Текущее состояниие как основное");
    assert_eq!(harness.state().asked(), None, "место запоминается сразу");
    slide(&mut harness);
    camera_row(&mut harness, 0, None, "Сброс");
    assert_eq!(place(&harness), own);

    camera_row(&mut harness, 0, Some("Сброс"), "Вернуться к начальному состоянию");
    agree(&mut harness, "Вернуть положение сброса к исходному?");
    assert_eq!(place(&harness), own, "камера остаётся, где стояла");
    // Запрет держит камеру, но строка меню остаётся.
    camera_row(&mut harness, 0, Some("Сброс"), "Сброс крепления");
    camera_row(&mut harness, 0, None, "Сброс");
    assert_eq!(place(&harness), own);
    camera_row(&mut harness, 0, Some("Сброс"), "Сброс крепления");
    camera_row(&mut harness, 0, None, "Сброс");
    assert_eq!(place(&harness), first);
}

#[test]
fn smoothing_rows_of_the_old_menu_ask_for_a_number_and_apply_it() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("числа", |p| {
        for (n, v) in p.vertices.iter_mut().enumerate() {
            v.skinning = Skinning::Bdef2 { bones: [0, 1], weight: if n == 0 { 1.0 } else { 0.2 } };
        }
    });
    let mut harness = open(&fixture.path, "info");
    legacy(&mut harness);
    let title = "Коэффициент сглаживания";
    let weight = |h: &Harness<App>| pmx(h).vertices[0].skinning;
    let before = weight(&harness);
    // Без кости или без вершин спрашивать нечего.
    harness.state_mut().pick_vertices(0..4);
    harness.state_mut().select(List::Bones, None);
    run(&mut harness, "Сила сглаживания веса…");
    assert_eq!(harness.state().asked(), None);
    harness.state_mut().select(List::Bones, Some(0));
    run(&mut harness, "Сила сглаживания веса…");
    shot(&mut harness, "legacy_smoothing");
    press(&mut harness, Role::Button, "Отмена");
    run(&mut harness, "Сила сглаживания веса…");
    typed(&mut harness, title, "0.0", "много");
    assert_eq!((weight(&harness), harness.state().asked()), (before, None));
    run(&mut harness, "Сила сглаживания веса…");
    typed(&mut harness, title, "0.0", "1");
    harness.run();
    assert_ne!(weight(&harness), before, "число применяется сразу");
    run(&mut harness, "Сила сглаживания веса…");
    typed(&mut harness, title, "0.0", "0.0");
}

#[test]
fn near_vertices_of_the_old_menu_are_found_by_the_typed_distance() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("рядом", |p| {
        // Двойник первой вершины: другая развёртка и другая нормаль, как на шве.
        p.vertices[0].normal = [1.0, 0.0, 0.0];
        let mut twin = Vertex { normal: [0.0, 1.0, 0.0], uv: [0.7, 0.7], ..p.vertices[0].clone() };
        twin.position[0] += 0.02;
        p.vertices.push(twin);
    });
    let mut harness = open(&fixture.path, "info");
    legacy(&mut harness);
    let before = pmx(&harness).clone();
    let normals = |h: &Harness<App>| [0, 4].map(|v| pmx(h).vertices[v].normal);

    harness.state_mut().pick_vertices([0]);
    run(&mut harness, "Сгладить нормали");
    typed(&mut harness, "Расстояние ближ верш", "0.001", "близко");
    failed(&mut harness, "Ближайшая вершина неверна.");
    // Отказ старый редактор понимает как согласие с предложенным.
    run(&mut harness, "Сгладить нормали");
    press(&mut harness, Role::Button, "Отмена");
    told(&mut harness, "Рядом с вершиной не найден");
    assert_eq!(*pmx(&harness), before);
    run(&mut harness, "Сгладить нормали");
    typed(&mut harness, "Расстояние ближ верш", "0.001", "0.1");
    told(&mut harness, "2 в среднем нормалей у ближайших вершин.");
    let [a, b] = normals(&harness);
    assert!(a == b && a != before.vertices[0].normal, "соседа ищут среди всех вершин");
    undo(&mut harness);

    run(&mut harness, "Слить близкие вершины…");
    assert_eq!(harness.state().asked(), None, "одной вершины мало");
    harness.state_mut().pick_vertices(0..5);
    run(&mut harness, "Слить близкие вершины…");
    typed(&mut harness, "Наибольшее расстояние", "0.001", "-1");
    failed(&mut harness, "Расстояние задано неверно.");
    run(&mut harness, "Слить близкие вершины…");
    typed(&mut harness, "Наибольшее расстояние", "0.001", "0.1");
    harness.run();
    let p = pmx(&harness);
    assert_eq!(p.vertices.len(), 4, "шов слиянию не мешает");
    assert!((p.vertices[0].position[0] - before.vertices[0].position[0] - 0.01).abs() < 1e-5, "вершина встаёт в середину");
    assert_eq!(p.vertices[0].normal, a, "нормали усреднены");
}

#[test]
fn a_press_in_the_old_view_drops_the_choice_of_kinds_switched_off() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("выключенные-виды");
    let mut harness = open(&fixture.path, "info");
    legacy(&mut harness);
    let chosen = |h: &Harness<App>| {
        let s = h.state();
        let count = |list| s.selected_all(list).len();
        [s.selected_vertices().len(), s.chosen_faces().len(), count(List::Bones), count(List::Bodies)]
    };
    let choose = |h: &mut Harness<App>| {
        h.state_mut().pick_vertices([0, 1, 2]);
        h.state_mut().select(List::Bones, Some(1));
        h.state_mut().select(List::Bodies, Some(0));
        h.run();
    };
    // С Ctrl щелчок в пустоте выбора включённых видов не меняет.
    let tap = |h: &mut Harness<App>| {
        let place = at(h, [-9.0, 14.0, 0.0]);
        drag_with(h, Modifiers::COMMAND, place, place);
    };
    only_kinds(&mut harness, [true, false, false, true, false]);
    choose(&mut harness);
    tap(&mut harness);
    assert_eq!(chosen(&harness), [3, 0, 0, 1]);
    // Рамка сняла бы и грань: её вершины уже не выбраны.
    only_kinds(&mut harness, [false, true, true, false, false]);
    run(&mut harness, "Выбор щелчком");
    choose(&mut harness);
    tap(&mut harness);
    assert_eq!(chosen(&harness), [0, 1, 1, 0], "грань остаётся выбранной и без вершин");
    // Инструмент «×» ничего не выбирает, но лишнее снимает и он.
    only_kinds(&mut harness, [true, false, false, false, false]);
    run(&mut harness, "Мышь не выбирает");
    choose(&mut harness);
    tap(&mut harness);
    assert_eq!(chosen(&harness), [3, 0, 0, 0]);
}

#[test]
fn faces_of_the_old_look_are_chosen_only_with_their_button_or_by_command() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("грани-без-кнопки");
    let mut harness = open(&fixture.path, "info");
    legacy(&mut harness);
    only_kinds(&mut harness, [true, false, false, false, false]);
    harness.state_mut().pick_vertices([0, 1, 2]);
    harness.run();
    let ctx = harness.ctx.clone();
    assert!(harness.state().chosen_faces().is_empty());
    assert!(!harness.state_mut().run_command("Вывернуть грани", &ctx), "граней никто не выбирал");
    // Кнопка сама ничего не выбирает и не снимает.
    run(&mut harness, "Работать с гранями");
    assert!(harness.state().chosen_faces().is_empty());
    harness.state_mut().pick_vertices([0, 1, 2]);
    assert_eq!(harness.state().chosen_faces(), [0], "а с ней грани идут за вершинами");
    run(&mut harness, "Работать с гранями");
    assert_eq!(harness.state().chosen_faces(), [0]);
    harness.state_mut().pick_vertices([0, 2, 3]);
    assert!(harness.state().chosen_faces().is_empty());
    run(&mut harness, "Выбрать грани вершин");
    assert_eq!(harness.state().chosen_faces(), [1]);
    assert!(!harness.state().is_command_on("Работать с гранями"));
    run(&mut harness, "Вывернуть грани");
    assert_eq!(pmx(&harness).faces, [0, 1, 2, 0, 3, 2]);
}

#[test]
fn objects_made_from_the_old_menu_leave_the_choice_and_the_buttons_alone() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("новые-объекты");
    let mut harness = open(&fixture.path, "info");
    legacy(&mut harness);
    only_kinds(&mut harness, [true, false, false, false, false]);
    let ctx = harness.ctx.clone();
    let mut counts = [2, 2];
    for (title, question, made) in [
        ("Кость посередине вершин", false, [1, 0]),
        ("Кость для вершин", false, [1, 0]),
        ("Шар вокруг вершин", false, [0, 1]),
        ("Дублировать под костью", true, [1, 0]),
        ("Тела на костях", true, [0, 1]),
        ("Тела и соединения на костях", true, [0, 1]),
    ] {
        harness.state_mut().pick_vertices([0, 1]);
        harness.state_mut().select(List::Bones, Some(1));
        harness.state_mut().select(List::Bodies, Some(0));
        harness.run();
        assert!(harness.state_mut().run_command(title, &ctx), "{title}");
        harness.run();
        if question {
            press(&mut harness, Role::Button, "Да");
        }
        let (s, p) = (harness.state(), pmx(&harness));
        let now = [p.bones.len(), p.rigid_bodies.len()];
        assert_eq!(now, [counts[0] + made[0], counts[1] + made[1]], "{title}");
        counts = now;
        assert_eq!(
            (s.selected_vertices(), s.selected_all(List::Bones), s.selected_all(List::Bodies)),
            (vec![0, 1], vec![1], vec![0]),
            "{title}"
        );
        assert!(!s.is_command_on("Работать с костями") && !s.is_command_on("Работать с телами"), "{title}");
    }
    harness.state_mut().select(List::Bones, Some(0));
    run(&mut harness, "Кости с потомками");
    assert!(harness.state().selected_all(List::Bones).len() > 1 && !harness.state().is_command_on("Работать с костями"));
    let bones = &pmx(&harness).bones;
    assert!(bones.iter().filter(|b| b.name.starts_with("Новая кость")).all(|b| b.parent == -1), "у новой кости родителя нет");
}

#[test]
fn keys_the_old_editor_did_not_have_do_nothing_in_its_view() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("чужие-клавиши");
    let mut harness = open(&fixture.path, "info");
    legacy(&mut harness);
    enter_view(&mut harness);
    harness.state_mut().pick_vertices([0, 1]);
    run(&mut harness, "Кость посередине вершин");
    run(&mut harness, "Кость посередине вершин");
    let bones = pmx(&harness).bones.len();
    harness.key_press(Key::Escape);
    harness.run();
    for key in [Key::Minus, Key::Space, Key::Comma, Key::S] {
        command_key(&mut harness, key);
        assert_eq!(harness.state().selected_vertices(), [0, 1], "{key:?}");
    }
    assert!(!harness.state().is_command_on("Только 3D-вид"));
    assert!(is_dirty(&harness), "из 3D-окна модель не сохраняется");
    // Отмена и повтор работают в обоих окнах, но второй клавиши у повтора нет.
    command_key(&mut harness, Key::Z);
    harness.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z);
    harness.run();
    assert_eq!(pmx(&harness).bones.len(), bones - 1);
    command_key(&mut harness, Key::Y);
    assert_eq!(pmx(&harness).bones.len(), bones);
    // В главном окне сохраняют и с клавиатуры, но только этим сочетанием.
    harness.get_by_label("Кости").click();
    harness.run();
    harness.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::S);
    harness.run();
    assert!(is_dirty(&harness));
    command_key(&mut harness, Key::S);
    assert!(!is_dirty(&harness));
}

#[test]
fn keys_of_tools_and_kinds_rest_while_the_old_view_paints_or_cuts() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("занятые-клавиши");
    let mut harness = open(&fixture.path, "info");
    legacy(&mut harness);
    only_kinds(&mut harness, [true, false, false, false, false]);
    harness.state_mut().select(List::Bones, Some(1));
    enter_view(&mut harness);
    let titles = ["Выбор рамкой", "Показывать манипулятор", "Работать с соединениями"];
    let on = |h: &Harness<App>| titles.map(|t| h.state().is_command_on(t));
    let type_all = |h: &mut Harness<App>| {
        for key in [Key::Num2, Key::H, Key::J] {
            h.key_press(key);
            h.run();
        }
    };
    let dim = |h: &Harness<App>, text: &str| h.get_by_label(text).accesskit_node().is_disabled();
    run(&mut harness, "Выбор щелчком");
    let before = on(&harness);
    type_all(&mut harness);
    assert_eq!(on(&harness), before.map(|on| !on), "свободный вид слушается");
    type_all(&mut harness);
    run(&mut harness, "Выбор щелчком");
    assert_eq!(on(&harness), before);

    run(&mut harness, "Нож");
    type_all(&mut harness);
    assert_eq!(on(&harness), [true, false, !before[2]], "у ножа рамка и нет ручки, а клавиши их не меняют");
    assert!(!dim(&harness, "Выделение:") && !dim(&harness, "Инструмент:"));
    run(&mut harness, "Нож");
    assert_eq!(on(&harness), [before[0], before[1], !before[2]]);
    harness.key_press(Key::J);
    harness.run();

    run(&mut harness, "Кисть весов");
    press(&mut harness, Role::Button, "Пуск");
    let painting = on(&harness);
    type_all(&mut harness);
    assert_eq!(on(&harness), painting);
    assert!(dim(&harness, "Выделение:") && dim(&harness, "Инструмент:"));
    menu(&mut harness, "3D: Правка", "Кость");
    assert!(harness.get_all_by_label("Выбрать").last().unwrap().accesskit_node().is_disabled());
    shot(&mut harness, "legacy_painting_busy");
}

#[test]
fn the_old_view_menu_has_a_dead_file_entry_and_access_letters() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("буквы-меню");
    let mut harness = open(&fixture.path, "info");
    legacy(&mut harness);
    assert!(harness.get_by_label("3D: Файл").accesskit_node().is_disabled());
    harness.state_mut().pick_vertices([0]);
    harness.state_mut().select(List::Bones, Some(0));
    harness.run();
    harness.get_by_label("3D: Правка").click();
    harness.run();
    shot(&mut harness, "legacy_view_edit_menu");
    harness.key_press(Key::B);
    harness.run();
    // Открыто подменю «Кость»: «A» теперь «Связать», а не «Выбрать всё».
    shot(&mut harness, "legacy_view_bone_menu");
    harness.key_press(Key::A);
    harness.run();
    assert_eq!(harness.state().selected_vertices(), [0]);
    assert!(harness.state().asked().is_some_and(|q| q.contains("операц")), "{:?}", harness.state().asked());
    press(&mut harness, Role::Button, "Нет");

    // «C» в этом подменю общая: первое нажатие отмечает «Выбрать дочерние», второе — «Дублировать дочерние».
    harness.get_by_label("3D: Правка").click();
    harness.run();
    for key in [Key::B, Key::C] {
        harness.key_press(key);
        harness.run();
    }
    assert_eq!(harness.state().selected_all(List::Bones), [0], "общая буква сама ничего не делает");
    shot(&mut harness, "legacy_shared_letter_1");
    harness.key_press(Key::C);
    harness.run();
    shot(&mut harness, "legacy_shared_letter_2");
    assert_eq!(harness.state().asked(), None);
    harness.key_press(Key::Enter);
    harness.run();
    agree(&mut harness, "Дублировать выбранные кости?");
    assert_eq!(pmx(&harness).bones.len(), 3);
}

#[test]
fn rows_of_the_old_menu_open_and_close_their_windows() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("окна-с-галочкой");
    let mut harness = open(&fixture.path, "info");
    legacy(&mut harness);
    enter_view(&mut harness);
    let title = "Создать фигуру…";
    command_key(&mut harness, Key::P);
    assert!(harness.state().is_command_on(title));
    command_key(&mut harness, Key::P);
    assert!(!harness.state().is_command_on(title));
    run(&mut harness, "Морфы кадров…");
    assert!(harness.state().is_command_on("Морфы кадров…"));
    run(&mut harness, "Морфы кадров…");
    assert!(!harness.state().is_command_on("Морфы кадров…"));
}

#[test]
fn halves_and_masks_of_the_old_menu_follow_what_is_seen() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("половины", |p| {
        p.vertices.push(Vertex::default());
        // Без грани вершину спрятала бы маска.
        p.faces.extend([4, 4, 4]);
        p.materials[1].index_count = 6;
    });
    let mut harness = open(&fixture.path, "info");
    legacy(&mut harness);
    let chosen = |h: &Harness<App>| h.state().selected_vertices();
    run(&mut harness, "Левая половина");
    assert_eq!(chosen(&harness), [2, 3, 4], "вершина на оси — левая");
    harness.state_mut().pick_vertices([0, 2]);
    run(&mut harness, "Скрыть выбранное");
    run(&mut harness, "Левая половина");
    assert_eq!(chosen(&harness), [3, 4]);
    run(&mut harness, "Правая половина");
    assert_eq!(chosen(&harness), [1]);
    run(&mut harness, "Показать всё скрытое");

    // Без выбранных вершин «Показать полигон» снимает выбор граней.
    harness.state_mut().pick_vertices([0, 1, 2]);
    run(&mut harness, "Выбрать грани вершин");
    assert_eq!(harness.state().chosen_faces(), [0]);
    only_kinds(&mut harness, [false, true, false, false, false]);
    run(&mut harness, "Выбор щелчком");
    let place = at(&harness, [-9.0, 14.0, 0.0]);
    drag_with(&mut harness, Modifiers::COMMAND, place, place);
    assert_eq!((chosen(&harness).len(), harness.state().chosen_faces()), (0, vec![0]));
    run(&mut harness, "Выбрать грани вершин");
    assert!(harness.state().chosen_faces().is_empty());

    // У всех вершин обычный контур: прячется вся модель, но выбор остаётся.
    only_kinds(&mut harness, [true, false, false, false, false]);
    harness.state_mut().pick_vertices([1, 2]);
    run(&mut harness, "Показать необычный контур");
    assert_eq!(chosen(&harness), [1, 2]);
    run(&mut harness, "Выбрать всё");
    run(&mut harness, "Левая половина");
    assert!(chosen(&harness).is_empty());
}

#[test]
fn the_camera_turns_to_faces_by_their_corners_and_planes() {
    let Some(_gpu) = gpu_slot() else { return };
    // Нормали вершин нарочно смотрят не туда, куда грани.
    let fixture = Fixture::with("центр-граней", |p| {
        p.vertices.iter_mut().for_each(|v| v.normal = [1.0, 0.0, 0.0]);
        p.faces.extend([0, 1, 2]);
        p.materials[1].index_count = 6;
    });
    let mut harness = open(&fixture.path, "info");
    legacy(&mut harness);
    only_kinds(&mut harness, [true, true, false, false, false]);
    harness.state_mut().pick_vertices(0..4);
    harness.run();
    run(&mut harness, "Вращать вокруг граней");
    let [eye, target] = harness.state().camera_place(0);
    // Вершина считается столько раз, во скольких гранях стоит.
    let centre = [-5.0 / 9.0, 50.0 / 9.0, 0.0];
    assert!(near(target, centre, 1e-3) && near(eye, [centre[0], centre[1], -10.0], 1e-2), "{eye:?} {target:?}");
    harness.state_mut().pick_vertices([0, 1, 2]);
    harness.run();
    run(&mut harness, "Вращать вокруг граней");
    let [_, target] = harness.state().camera_place(0);
    assert!(near(target, [-5.0 / 3.0, 20.0 / 3.0, 0.0], 1e-3), "{target:?}");
}

#[test]
fn a_double_click_opens_display_settings_only_with_nothing_chosen() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("двойной-щелчок");
    let mut harness = open(&fixture.path, "info");
    legacy(&mut harness);
    let title = "Параметры отображения…";
    let place = at(&harness, [-9.0, 14.0, 0.0]);
    let left = eframe::egui::PointerButton::Primary;
    // С клавишами щелчок в пустоте выбора не снимает, поэтому выбранное остаётся.
    only_kinds(&mut harness, [false, true, false, false, false]);
    harness.state_mut().pick_vertices([0, 1, 2]);
    run(&mut harness, "Выбрать грани вершин");
    run(&mut harness, "Выбор щелчком");
    clicks(&mut harness, place, 2, Modifiers::COMMAND, left);
    assert_eq!(harness.state().chosen_faces(), [0]);
    assert!(!harness.state().is_command_on(title), "выбрана грань");
    run(&mut harness, "Выбор рамкой");
    only_kinds(&mut harness, [true, true, false, false, false]);
    double_click(&mut harness, place);
    assert!(harness.state().is_command_on(title), "щелчок снял выбор");
    // Открытое окно закрывает место щелчка, поэтому дальше его каждый раз убирают.
    let opens = |h: &mut Harness<App>, modifiers| {
        clicks(h, place, 2, modifiers, left);
        let on = h.state().is_command_on(title);
        if on {
            run(h, title);
        }
        on
    };
    run(&mut harness, title);
    assert!(opens(&mut harness, Modifiers::SHIFT), "Shift не мешает");
    run(&mut harness, "Нож");
    assert!(opens(&mut harness, Modifiers::NONE), "и нож тоже");
    run(&mut harness, "Нож");
    run(&mut harness, "Кисть весов");
    press(&mut harness, Role::Button, "Пуск");
    // Окно кисти закрывает место щелчка; красить можно и без него.
    run(&mut harness, "Кисть весов");
    harness.state_mut().select(List::Bones, None);
    harness.state_mut().pick_vertices([]);
    harness.run();
    assert!(!opens(&mut harness, Modifiers::SHIFT), "при рисовании веса Shift занят");
    assert!(opens(&mut harness, Modifiers::NONE));
}

#[test]
fn a_copied_place_goes_to_vertices_only_with_their_button() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("место-граней");
    let mut harness = open(&fixture.path, "info");
    legacy(&mut harness);
    only_kinds(&mut harness, [true, true, false, false, false]);
    harness.state_mut().pick_vertices([0, 1, 2]);
    harness.run();
    run(&mut harness, "Скопировать место");
    let before = pmx(&harness).vertices.clone();
    run(&mut harness, "Работать с вершинами");
    run(&mut harness, "Поставить в скопированное место");
    assert_eq!(pmx(&harness).vertices, before);
    run(&mut harness, "Работать с вершинами");
    run(&mut harness, "Поставить в скопированное место");
    let p = pmx(&harness);
    assert!(p.vertices[0].position == p.vertices[2].position && p.vertices[3] == before[3]);
}

#[test]
fn bones_made_from_bones_in_the_old_menu_are_whole_copies() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("копии-костей", |p| {
        let bone = &mut p.bones[1];
        bone.flags.set(BoneFlags::MOVABLE | BoneFlags::INHERIT_ROTATION, true);
        bone.inherit_parent = 0;
        p.display_frames[0].items.push(FrameItem::Bone(1));
    });
    let mut harness = open(&fixture.path, "info");
    legacy(&mut harness);
    let frames = pmx(&harness).display_frames.clone();
    for (title, question, chosen) in [
        ("Дублировать под костью", "Дублировать выбранные кости?", vec![1]),
        ("Промежуточные кости", "Создать промежуточные кости?", vec![0, 1]),
    ] {
        harness.state_mut().select_many(List::Bones, &chosen);
        harness.run();
        run(&mut harness, title);
        agree(&mut harness, question);
        let p = pmx(&harness);
        assert_eq!(p.bones.len(), 3, "{title}");
        assert_eq!((p.bones[1].flags, p.bones[1].inherit_parent), (p.bones[2].flags, p.bones[2].inherit_parent), "{title}");
        assert!(p.bones[1].flags.contains(BoneFlags::MOVABLE), "{title}");
        assert_eq!(p.display_frames[0].items.len(), frames[0].items.len(), "{title}");
        undo(&mut harness);
        assert_eq!(pmx(&harness).bones.len(), 2);
    }
}

#[test]
fn joining_vertices_is_one_step_and_faces_weigh_the_same_in_normals() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("один-шаг", |p| {
        p.vertices[1].normal = [1.0, 0.0, 0.0];
        // Маленькая грань вбок от первой вершины.
        for position in [[-5.0, 0.0, 1.0], [-5.0, 1.0, 0.0]] {
            p.vertices.push(Vertex { position, ..Vertex::default() });
        }
        p.faces.extend([0, 4, 5]);
        p.materials[1].index_count = 6;
    });
    let mut harness = open(&fixture.path, "info");
    legacy(&mut harness);
    let before = pmx(&harness).clone();
    harness.state_mut().pick_vertices([0, 1]);
    run(&mut harness, "Собрать в одну вершину");
    let p = pmx(&harness);
    assert_eq!((p.vertices.len(), p.vertices[0].position), (5, [-5.0, 5.0, 0.0]));
    assert!(p.vertices[0].normal[0] > 0.7);
    undo(&mut harness);
    assert_eq!(*pmx(&harness), before, "всё возвращается за один раз");

    harness.state_mut().pick_vertices([0]);
    run(&mut harness, "Пересчитать нормали");
    agree(&mut harness, "Усреднить нормали выбранных вершин по граням?");
    let [x, _, z] = pmx(&harness).vertices[0].normal;
    // Две грани смотрят вперёд, одна вбок.
    assert!((z / x - 2.0).abs() < 1e-4, "{x} {z}");
}

#[test]
fn qdef_axes_and_new_objects_of_the_old_menu_follow_pmx_editor() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("qdef-и-новые", |p| {
        p.vertices[0].skinning = Skinning::Bdef2 { bones: [0, 1], weight: 1.0 };
        p.vertices[1].skinning = Skinning::Bdef2 { bones: [0, 1], weight: 0.5 };
        p.bones[1].flags.set(BoneFlags::TAIL_IS_BONE, false);
        p.bones[1].tail_offset = [0.0; 3];
    });
    let mut harness = open(&fixture.path, "info");
    legacy(&mut harness);
    only_kinds(&mut harness, [true, true, true, true, false]);
    harness.state_mut().pick_vertices([0, 1]);
    run(&mut harness, "Привязка QDEF");
    agree(&mut harness, "Применить метод деформации QDEF?\n(только выбранные вершины)");
    told(&mut harness, "Готово.");
    let p = pmx(&harness);
    assert_eq!(p.vertices[0].skinning, Skinning::Bdef1 { bone: 0 }, "один вес — BDEF1");
    assert!(matches!(p.vertices[1].skinning, Skinning::Qdef { .. }));

    // Кость без направления пропускается.
    for (bones, said) in [(&[1][..], "Целевая кость не найдена."), (&[0, 1], "1 костей изменено.")] {
        harness.state_mut().select_many(List::Bones, bones);
        run(&mut harness, "Закрепить ось вращения");
        press(&mut harness, Role::Button, "Да");
        told(&mut harness, said);
    }
    let fixed = |b: usize| pmx(&harness).bones[b].flags.contains(BoneFlags::FIXED_AXIS);
    assert_eq!([0, 1].map(fixed), [true, false]);

    harness.state_mut().pick_vertices([0, 1, 2]);
    for title in ["Кость посередине вершин", "Шар вокруг вершин", "Коробка вокруг вершин"]
    {
        run(&mut harness, title);
    }
    let p = pmx(&harness);
    let bone = p.bones.last().unwrap();
    assert_eq!((bone.name.as_str(), bone.tail_offset, bone.parent), ("Новая кость1", [0.0; 3], -1));
    let [.., ball, cube] = &p.rigid_bodies[..] else { panic!("тел нет") };
    assert_eq!([&ball.name, &cube.name], ["Новый каркас1", "Новый каркас2"]);
    assert_eq!([ball.bone, cube.bone], [0, 0]);
    let places = p.vertices[..3].iter().map(|v| v.position);
    let (low, high) = places.clone().fold(([f32::MAX; 3], [f32::MIN; 3]), |(low, high), p| {
        (std::array::from_fn(|k| f32::min(low[k], p[k])), std::array::from_fn(|k| f32::max(high[k], p[k])))
    });
    let far = places.map(|p| (0..3).map(|k| (p[k] - ball.position[k]).powi(2)).sum::<f32>().sqrt()).fold(0.0, f32::max);
    assert_eq!(cube.size, std::array::from_fn(|k| (high[k] - low[k]) / 2.0), "у плоской коробки толщины нет");
    assert!(near(ball.size, [far, 2.0, 2.0], 1e-4), "{:?}", ball.size);

    run(&mut harness, "Усечь в новый материал");
    press(&mut harness, Role::Button, "Да");
    assert!(pmx(&harness).materials.iter().any(|m| m.name == "Новый материал1"));
}

#[test]
fn the_handle_returns_after_a_drag_when_the_mouse_does_not_select() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("ручка-без-выбора");
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    only_kinds(&mut harness, [false, false, true, false, false]);
    harness.state_mut().select(List::Bones, Some(1));
    harness.run();
    run(&mut harness, "Мышь не выбирает");
    let before = pmx(&harness).bones[1].position;
    enter_view(&mut harness);
    assert_eq!(harness.state().selected_all(List::Bones), [1]);
    let head = at(&harness, before);
    drag(&mut harness, head, head + eframe::egui::vec2(60.0, 0.0));
    assert!(pmx(&harness).bones[1].position[0] > before[0] + 1.0, "ручка снова на месте");
}

#[test]
fn a_frame_in_the_old_view_leaves_only_faces_with_all_their_vertices() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("рамка-и-грани");
    let mut harness = open(&fixture.path, "info");
    legacy(&mut harness);
    only_kinds(&mut harness, [false, true, true, false, false]);
    let pick_face = |h: &mut Harness<'_, App>| {
        run(h, "Выбор по граням");
        let place = at(h, [-4.0, 9.0, 0.0]);
        drag(h, place, place);
        assert_eq!(h.state().chosen_faces(), [0]);
    };
    // «Удерживать выбор костей» действует и при выборе граней.
    harness.state_mut().select(List::Bones, Some(1));
    run(&mut harness, "Удерживать выбор костей");
    pick_face(&mut harness);
    assert_eq!(harness.state().selected_all(List::Bones), [1]);
    run(&mut harness, "Удерживать выбор костей");
    pick_face(&mut harness);
    assert!(harness.state().selected_all(List::Bones).is_empty());

    for tool in ["Выбор рамкой", "Выбор обводкой"] {
        pick_face(&mut harness);
        run(&mut harness, tool);
        let void = at(&harness, [-9.0, 14.0, 0.0]);
        drag_with(&mut harness, Modifiers::SHIFT, void, void + eframe::egui::vec2(20.0, 20.0));
        assert!(harness.state().chosen_faces().is_empty(), "{tool}: вершины не выбраны");
    }
}

/// Модель с анкером-шаром рядом: прежний вид читает его сам.
fn open_with_anchor(fixture: &Fixture, points: [[f32; 3]; 2]) -> Harness<'static, App> {
    use pmx_doc::anchors::{Anchor, Shape, file};
    let model = Pmx::load(&fixture.path).unwrap();
    let mut anchor = Anchor::new(Shape::Sphere, points.to_vec());
    anchor.bone = 0;
    std::fs::write(fixture.path.with_extension("psk"), file::write(&model, &[anchor], false)).unwrap();
    let mut harness = open(&fixture.path, "info");
    legacy(&mut harness);
    let ctx = harness.ctx.clone();
    harness.state_mut().open(fixture.path.clone(), &ctx);
    wait(&mut harness);
    assert_eq!(harness.state().document().unwrap().anchors().len(), 1);
    harness
}

#[test]
fn a_place_is_copied_from_everything_selected_and_moves_anchors_too() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("место-анкеров");
    let mut harness = open_with_anchor(&fixture, [[20.0, 1.0, 1.0], [22.0, 1.0, 1.0]]);
    let anchors = |h: &Harness<'_, App>| h.state().document().unwrap().anchors()[0].points.clone();
    let before = (pmx(&harness).clone(), anchors(&harness));
    only_kinds(&mut harness, [true, false, true, false, false]);
    enter_view(&mut harness);
    run(&mut harness, "Выбрать всё");
    // Середина рамки всего выбранного: вершин, костей и точек анкеров.
    let places = || before.0.vertices.iter().map(|v| v.position).chain(before.0.bones.iter().map(|b| b.position)).chain(before.1.clone());
    let middle: [f32; 3] = std::array::from_fn(|k| {
        let along = || places().map(|p| p[k]);
        (along().fold(f32::MAX, f32::min) + along().fold(f32::MIN, f32::max)) / 2.0
    });
    run(&mut harness, "Скопировать место");
    run(&mut harness, "Поставить в скопированное место");
    let p = pmx(&harness);
    assert!(p.vertices.iter().all(|v| near(v.position, middle, 1e-3)), "{middle:?}");
    assert!(p.bones.iter().all(|b| near(b.position, middle, 1e-3)));
    // Вторая точка шара держится от середины на его радиусе.
    assert!(near(anchors(&harness)[0], middle, 1e-3), "{:?}", anchors(&harness));
    undo(&mut harness);
    assert_eq!((pmx(&harness), anchors(&harness)), (&before.0, before.1), "один шаг отмены");

    // Без выбора копируется начало координат.
    enter_view(&mut harness);
    assert!(harness.state().selected_vertices().is_empty());
    run(&mut harness, "Скопировать место");
    harness.state_mut().pick_vertices([0]);
    run(&mut harness, "Поставить в скопированное место");
    assert_eq!(pmx(&harness).vertices[0].position, [0.0; 3]);

    // Направления без кости нет: копируются нули, и «Применить позицию» берёт их.
    harness.state_mut().pick_vertices([1]);
    run(&mut harness, "Скопировать место");
    harness.state_mut().select(List::Bones, None);
    run(&mut harness, "Скопировать направление кости");
    run(&mut harness, "Поставить в скопированное место");
    assert_eq!(pmx(&harness).vertices[1].position, [0.0; 3]);

    // Точки анкеров встают и на позицию помощника, а она пока в начале координат.
    enter_view(&mut harness);
    run(&mut harness, "Выбрать всё");
    run(&mut harness, "Поставить на позицию помощника");
    assert_eq!(anchors(&harness)[0], [0.0; 3]);
}

#[cfg(windows)]
#[test]
fn a_broken_effect_is_told_in_any_drawing_mode_of_the_old_view() {
    use pmx_app::settings::OldMode;
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("плохой-эффект");
    let bad = fixture.dir.join("плохой.fx");
    std::fs::write(&bad, "это не эффект").unwrap();
    let mut harness = open(&fixture.path, "info");
    legacy(&mut harness);
    press(&mut harness, Role::Button, "Режим");
    press(&mut harness, Role::CheckBox, "Вес");
    assert_eq!(harness.state().settings().old_display.old.mode, OldMode::Weight);
    harness.state_mut().add_effect(bad, None);
    if !harness.state().is_command_on("Рисовать эффекты") {
        run_command(&mut harness, "Рисовать эффекты");
    }
    for _ in 0..500 {
        harness.step();
        if harness.state().last_error().is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let error = harness.state().last_error().expect("об ошибке сказано").to_owned();
    assert!(error.starts_with("Не удалось включить рисование с эффектом.\n\n[Ошибка во время компиляции]\n"), "{error}");
    assert!(!harness.state().is_command_on("Рисовать эффекты"));
}

#[test]
fn rows_of_the_old_view_menu_stay_black_without_a_choice() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("чёрные-строки");
    let mut harness = open(&fixture.path, "info");
    legacy(&mut harness);
    let before = pmx(&harness).clone();
    let gray = |h: &Harness<'_, App>, row: &str| h.get_all_by_label(row).last().unwrap().accesskit_node().is_disabled();
    harness.get_by_label("3D: Правка").click();
    harness.run();
    assert!(gray(&harness, "Отменить") && gray(&harness, "Вернуть"));
    harness.get_all_by_label("Кость").last().unwrap().click();
    harness.run();
    shot(&mut harness, "legacy_view_black_rows");
    let row = "Дублировать дочерние";
    assert!(!gray(&harness, row));
    // Щелчок по такой строке закрывает меню и ничего не делает.
    harness.get_all_by_label(row).last().unwrap().click();
    harness.run();
    assert!(harness.query_by_label(row).is_none());
    assert_eq!((harness.state().asked(), pmx(&harness)), (None, &before));
    // А эти спрашивают и без выбранных вершин.
    for (title, question) in
        [("Привязка SDEF", "Изменить метод деформации на SDEF?"), ("Привязка QDEF", "Применить метод деформации QDEF?")]
    {
        run(&mut harness, title);
        assert!(harness.state().asked().is_some_and(|q| q.starts_with(question)), "{title}");
        press(&mut harness, Role::Button, "Нет");
    }
}

/// Правая кнопка нажата в `from`, и мышь прошла по местам; с каждым — держат ли Alt.
fn turn_camera(harness: &mut Harness<'_, App>, from: eframe::egui::Pos2, path: &[(eframe::egui::Vec2, bool)]) -> Vec<[[f32; 3]; 2]> {
    use eframe::egui::{Event, PointerButton};
    let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Secondary, pressed, modifiers: Modifiers::NONE };
    harness.hover_at(from);
    harness.run();
    harness.event(button(from, true));
    harness.run();
    let (mut now, mut places) = (from, Vec::new());
    for (by, alt) in path {
        harness.event(Event::ModifiersChanged(if *alt { Modifiers::ALT } else { Modifiers::NONE }));
        now += *by;
        harness.hover_at(now);
        harness.run();
        places.push(harness.state().camera_place(0));
    }
    harness.event(Event::ModifiersChanged(Modifiers::NONE));
    harness.event(button(now, false));
    harness.run();
    places
}

#[test]
fn alt_rolls_the_old_camera_about_its_centre_even_halfway_through_a_drag() {
    use eframe::egui::vec2;
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("наклон-камеры");
    let mut harness = open(&fixture.path, "info");
    legacy(&mut harness);
    let ahead = |[eye, target]: [[f32; 3]; 2]| [0, 1, 2].map(|k| target[k] - eye[k]);
    let start = harness.state().camera_place(0);
    let void = at(&harness, [-9.0, 14.0, 0.0]);
    let by = vec2(30.0, 0.0);
    let places = turn_camera(&mut harness, void, &[(by, true), (by, false), (by, true)]);
    // Центр вращения — начало координат: цель описывает дугу вокруг него, взгляд не меняется.
    let angle = (30.0 * harness.ctx.pixels_per_point()).to_radians();
    let target = places[0][1];
    assert!((target[0].abs() - 10.0 * angle.sin()).abs() < 0.2, "{target:?}");
    assert!((target.iter().map(|c| c * c).sum::<f32>().sqrt() - 10.0).abs() < 1e-2, "{target:?}");
    assert!(near(ahead(places[0]), ahead(start), 1e-2));
    assert!(!near(ahead(places[1]), ahead(places[0]), 1.0), "Alt отпустили: камера вращается");
    assert!(near(ahead(places[2]), ahead(places[1]), 1e-2), "и снова наклоняется");
    assert!(!near(places[2][1], places[1][1], 1.0));
}

#[test]
fn the_camera_turns_to_faces_chosen_without_vertices() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("центр-без-вершин");
    let mut harness = open(&fixture.path, "info");
    legacy(&mut harness);
    only_kinds(&mut harness, [false, true, false, false, false]);
    run(&mut harness, "Выбор по граням");
    let place = at(&harness, [-4.0, 9.0, 0.0]);
    drag(&mut harness, place, place);
    assert!(harness.state().selected_vertices().is_empty());
    run(&mut harness, "Вращать вокруг граней");
    let [_, target] = harness.state().camera_place(0);
    assert!(near(target, [-5.0 / 3.0, 20.0 / 3.0, 0.0], 1e-3), "{target:?}");
}

#[test]
fn a_frame_takes_bones_near_it_and_a_held_choice_never_becomes_empty() {
    use eframe::egui::vec2;
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("рамка-и-кости");
    let mut harness = open(&fixture.path, "info");
    legacy(&mut harness);
    only_kinds(&mut harness, [false, false, true, false, false]);
    run(&mut harness, "Выбор рамкой");
    let bones = |h: &Harness<App>| h.state().selected_all(List::Bones);
    let none = |h: &mut Harness<App>| {
        h.state_mut().select(List::Bones, None);
        h.run();
        enter_view(h);
    };
    let head = at(&harness, [0.0, 8.0, 0.0]);
    drag(&mut harness, head, head + vec2(3.0, 2.0));
    assert_eq!(bones(&harness), [1], "мышь дрогнула при щелчке");
    none(&mut harness);
    drag(&mut harness, head - vec2(40.0, 30.0), head - vec2(4.0, 4.0));
    assert_eq!(bones(&harness), [1], "кость у края рамки");
    none(&mut harness);
    drag(&mut harness, head - vec2(40.0, 30.0), head - vec2(8.0, 8.0));
    assert!(bones(&harness).is_empty());

    // Ctrl убирает кости, но последнюю «Удерживать выбор костей» не отдаёт.
    for to in [vec2(0.0, 0.0), vec2(20.0, 20.0)] {
        for (held, left) in [(true, vec![1]), (false, vec![])] {
            none(&mut harness);
            harness.state_mut().select(List::Bones, Some(1));
            harness.run();
            if harness.state().is_command_on("Удерживать выбор костей") != held {
                run(&mut harness, "Удерживать выбор костей");
            }
            drag_with(&mut harness, Modifiers::COMMAND, head, head + to);
            assert_eq!(bones(&harness), left, "{to} {held}");
        }
    }
}

#[test]
fn a_click_of_the_frame_with_the_face_button_is_a_frame_of_one_point() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("щелчок-рамкой");
    for (faces, left) in [(false, vec![0]), (true, vec![])] {
        let mut harness = open(&fixture.path, "info");
        legacy(&mut harness);
        only_kinds(&mut harness, [false, faces, true, true, false]);
        run(&mut harness, "Выбор рамкой");
        // Щелчок по краю тела: его середина не под мышью.
        let side = at(&harness, [1.2, 2.0, 0.0]);
        drag(&mut harness, side, side);
        assert_eq!(harness.state().selected_all(List::Bodies), left, "{faces}");
        enter_view(&mut harness);
        // А кость берётся и рядом.
        let head = at(&harness, [0.0, 8.0, 0.0]) + eframe::egui::vec2(3.0, 0.0);
        drag(&mut harness, head, head);
        assert_eq!(harness.state().selected_all(List::Bones), [1], "{faces}");
    }
}

#[test]
fn bodies_and_joints_hidden_by_a_plugin_are_never_chosen_in_the_old_view() {
    use eframe::egui::vec2;
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("скрытые-тела");
    let mut harness = open(&fixture.path, "info");
    legacy(&mut harness);
    only_kinds(&mut harness, [false, false, false, true, true]);
    let ctx = harness.ctx.clone();
    let chosen = |h: &Harness<App>| [List::Bodies, List::Joints].map(|list| h.state().selected_all(list));
    let hide = |h: &mut Harness<App>, bodies: &str, joints: &str| {
        h.state_mut().answer_plugin(&["window", "view", "bodies", bodies], &ctx).unwrap();
        h.state_mut().answer_plugin(&["window", "view", "joints", joints], &ctx).unwrap();
        h.run();
    };
    hide(&mut harness, "0,1", "0");
    enter_view(&mut harness);
    run(&mut harness, "Выбрать всё");
    assert_eq!(chosen(&harness), [vec![1], vec![]]);
    enter_view(&mut harness);
    let body = at(&harness, [0.0, 2.0, 0.0]);
    drag(&mut harness, body, body);
    assert_eq!(chosen(&harness), [Vec::<usize>::new(), vec![]], "щелчок");
    let corner = at(&harness, [-4.0, 9.5, 0.0]);
    drag(&mut harness, corner, body + vec2(60.0, 30.0));
    assert_eq!(chosen(&harness), [vec![1], vec![]], "рамка");
    enter_view(&mut harness);
    hide(&mut harness, "1,1", "1");
    drag(&mut harness, body, body);
    assert_eq!(chosen(&harness), [vec![0], vec![]]);
}

#[test]
fn the_face_tool_takes_no_face_without_the_face_button() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("грань-без-кнопки");
    let mut harness = open(&fixture.path, "info");
    legacy(&mut harness);
    only_kinds(&mut harness, [true, false, false, false, false]);
    run(&mut harness, "Выбор по граням");
    let place = at(&harness, [-4.0, 9.0, 0.0]);
    drag(&mut harness, place, place);
    assert_eq!((harness.state().chosen_faces(), harness.state().selected_vertices()), (vec![0], vec![0, 1, 2]));
    only_kinds(&mut harness, [true, false, false, false, false]);
    for modifiers in [Modifiers::NONE, Modifiers::SHIFT] {
        harness.state_mut().pick_vertices([1, 3]);
        harness.run();
        drag_with(&mut harness, modifiers, place, place);
        assert!(harness.state().chosen_faces().is_empty() && harness.state().selected_vertices().is_empty(), "{modifiers:?}");
    }
}

#[test]
fn normals_by_faces_choose_the_corners_only_with_the_vertex_button() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("нормали-граней");
    let mut harness = open(&fixture.path, "info");
    legacy(&mut harness);
    for (vertices, chosen) in [(false, vec![]), (true, vec![0, 1, 2])] {
        only_kinds(&mut harness, [false, true, false, false, false]);
        run(&mut harness, "Выбор по граням");
        let place = at(&harness, [-4.0, 9.0, 0.0]);
        drag(&mut harness, place, place);
        only_kinds(&mut harness, [vertices, true, false, false, false]);
        assert!(harness.state().selected_vertices().is_empty());
        run(&mut harness, "Нормали по граням");
        agree(&mut harness, "Направить нормали выбранных граней по самим граням?");
        assert_eq!((harness.state().selected_vertices(), harness.state().chosen_faces()), (chosen, vec![0]));
    }
}

#[test]
fn the_copied_direction_is_of_the_first_chosen_bone() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("направление-первой", |p| p.bones[1].tail_offset = [2.0, 0.0, 0.0]);
    let mut harness = open(&fixture.path, "info");
    legacy(&mut harness);
    only_kinds(&mut harness, [true, false, true, false, false]);
    enter_view(&mut harness);
    run(&mut harness, "Выбрать всё");
    assert_eq!(harness.state().selected_all(List::Bones), [0, 1]);
    run(&mut harness, "Скопировать направление кости");
    only_kinds(&mut harness, [true, false, false, false, false]);
    harness.state_mut().pick_vertices([0]);
    run(&mut harness, "Поставить в скопированное место");
    assert_eq!(pmx(&harness).vertices[0].position, [0.0, 1.0, 0.0]);
}

#[test]
fn nearest_objects_of_the_old_view_are_found_by_projected_depth() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("ближние", |p| {
        for (v, z) in p.vertices.iter_mut().zip([-40.0, 0.0, 50.0, 50.0]) {
            v.position[2] = z;
        }
    });
    let mut harness = open(&fixture.path, "info");
    legacy(&mut harness);
    only_kinds(&mut harness, [true, false, false, false, false]);
    // С перспективой глубина у дальних вершин почти одинакова.
    for (flat, near, pair) in [(false, vec![0], vec![1]), (true, vec![0, 1], vec![1])] {
        if harness.state().is_command_on("Без перспективы") != flat {
            run(&mut harness, "Без перспективы");
        }
        harness.state_mut().pick_vertices(0..4);
        run(&mut harness, "Оставить ближние к камере");
        assert_eq!(harness.state().selected_vertices(), near, "{flat}");
        harness.state_mut().pick_vertices([1]);
        run(&mut harness, "Оставить ближние к камере");
        assert_eq!(harness.state().selected_vertices(), pair, "пустой итог выбора не меняет");
    }
}

/// Провести мышь с зажатыми кнопками через все точки; клавиши держат до конца.
fn pull_through(harness: &mut Harness<'_, App>, keys: Modifiers, buttons: &[eframe::egui::PointerButton], path: &[eframe::egui::Pos2]) {
    use eframe::egui::Event;
    let button = |pos, button, pressed| Event::PointerButton { pos, button, pressed, modifiers: keys };
    harness.event(Event::ModifiersChanged(keys));
    harness.hover_at(path[0]);
    harness.run();
    for b in buttons {
        harness.event(button(path[0], *b, true));
        harness.run();
    }
    for to in &path[1..] {
        harness.hover_at(*to);
        harness.run();
    }
    for b in buttons {
        harness.event(button(path[path.len() - 1], *b, false));
        harness.run();
    }
    harness.event(Event::ModifiersChanged(Modifiers::NONE));
    harness.run();
}

const PRIMARY: &[eframe::egui::PointerButton] = &[eframe::egui::PointerButton::Primary];

/// Образец, у которого перед второй гранью стоит третья, своего материала, из вершин 4, 5 и 6.
fn screened(name: &str, back: bool, both: bool) -> Fixture {
    Fixture::with(name, |p| {
        for at in [[1.0, 1.0, -2.0], [3.0, 6.0, -2.0], [5.0, 1.0, -2.0]] {
            p.vertices.push(Vertex { position: at, ..p.vertices[3].clone() });
        }
        p.faces.extend(if back { [4, 6, 5] } else { [4, 5, 6] });
        let mut own = p.materials[1].clone();
        own.name = "заслонка".into();
        own.flags.set(mmd_format::pmx::MaterialFlags::DOUBLE_SIDED, both);
        p.materials.push(own);
    })
}

#[test]
fn the_front_mark_of_the_choice_window_is_about_faces_only() {
    let Some(_gpu) = gpu_slot() else { return };
    let spot = [3.0, 3.0, -2.0];
    for (back, both, front, all) in [(true, false, 1, 2), (true, true, 2, 2), (false, false, 2, 2)] {
        let fixture = screened("перед", back, both);
        let mut harness = open(&fixture.path, "info");
        legacy(&mut harness);
        only_kinds(&mut harness, [false, true, false, false, false]);
        run(&mut harness, "Выбор по граням");
        run(&mut harness, "Параметры выбора…");
        let ctx = harness.ctx.clone();
        let place = at(&harness, spot);
        for (found, depth) in [(front, if back { 0.0 } else { -2.0 }), (all, -2.0)] {
            drag(&mut harness, place, place);
            assert_eq!(harness.state().chosen_faces(), [found], "{back} {both}");
            // Точка вращения изнанку двусторонних тоже не берёт.
            click_with(&mut harness, place, 2, Modifiers::COMMAND);
            let pivot = harness.state_mut().answer_plugin(&["camera", "pivot"], &ctx).unwrap();
            let z: f32 = pivot[0].split(',').nth(2).unwrap().parse().unwrap();
            assert!((z - depth).abs() < 1e-3, "{back} {both}: {z}");
            press(&mut harness, Role::CheckBox, "Перед");
        }
        assert!(!harness.state().is_command_on("Только лицевая сторона"), "показ вершин — другая кнопка");
    }
}

#[test]
fn a_masked_face_hides_the_one_behind_it_from_the_face_tool() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = screened("маска-грани", false, false);
    let mut harness = open(&fixture.path, "info");
    legacy(&mut harness);
    only_kinds(&mut harness, [false, true, false, false, false]);
    run(&mut harness, "Выбор по граням");
    let (place, free) = (at(&harness, [3.0, 3.0, -2.0]), at(&harness, [-4.0, 9.0, 0.0]));
    harness.state_mut().pick_vertices([4]);
    run(&mut harness, "Скрыть выбранное");
    drag(&mut harness, free, free);
    assert_eq!(harness.state().chosen_faces(), [0]);
    drag(&mut harness, place, place);
    assert!(harness.state().chosen_faces().is_empty());
    // А центр вращения ищут среди доступных граней.
    click_with(&mut harness, place, 2, Modifiers::COMMAND);
    let ctx = harness.ctx.clone();
    let pivot = harness.state_mut().answer_plugin(&["camera", "pivot"], &ctx).unwrap();
    let z: f32 = pivot[0].split(',').nth(2).unwrap().parse().unwrap();
    assert!(z.abs() < 1e-3, "{z}");
    // «Вес»: грань, чьи вершины кости не держат, тоже не берётся.
    run(&mut harness, "Показать всё скрытое");
    drag(&mut harness, place, place);
    assert_eq!(harness.state().chosen_faces(), [2]);
    harness.state_mut().select(List::Bones, Some(1));
    press(&mut harness, Role::Button, "3D: Вес");
    drag(&mut harness, place, place);
    assert!(harness.state().chosen_faces().is_empty());
}

#[test]
fn bones_of_the_transform_window_are_chosen_without_keys_and_movable_first() {
    let Some(_gpu) = gpu_slot() else { return };
    // Кости 1 и 2 рядом: двигать можно только вторую, а первая ближе к мыши.
    let fixture = Fixture::with("трансформации-выбор", |p| {
        p.bones[1].flags.set(BoneFlags::MOVABLE, false);
        let mut twin = p.bones[1].clone();
        twin.name = "сдвиг".into();
        twin.flags.set(BoneFlags::MOVABLE, true);
        twin.position = [0.1, 8.0, 0.0];
        p.bones.push(twin);
    });
    let mut harness = open_with_settings(&fixture.path, &fixture.dir.join("settings.json"));
    legacy(&mut harness);
    run(&mut harness, "Трансформации");
    let place = |h: &Harness<App>, p| h.state().transform().unwrap().screen_point(p).unwrap();
    let chosen = |h: &Harness<App>| h.state().transform().unwrap().selected(List::Bones);
    let (head, root, void) = (place(&harness, [0.0, 8.0, 0.0]), place(&harness, [0.0, 0.0, 0.0]), place(&harness, [-9.0, 14.0, 0.0]));
    let click = |h: &mut Harness<App>, keys, at| {
        clicks(h, at, 1, keys, eframe::egui::PointerButton::Primary);
        h.run();
    };
    for tool in ["Точка", "Круг"] {
        press(&mut harness, Role::Button, &format!("Трансформации: {tool}"));
        click(&mut harness, Modifiers::NONE, void);
        assert_eq!(chosen(&harness), None, "{tool}");
        for _ in 0..2 {
            click(&mut harness, Modifiers::NONE, head);
            assert_eq!(chosen(&harness), Some(2), "{tool}: повторный щелчок не перебирает");
        }
        for keys in [Modifiers::SHIFT, Modifiers::COMMAND] {
            for at in [root, void] {
                click(&mut harness, keys, at);
                assert_eq!(chosen(&harness), Some(2), "{tool} {keys:?}");
            }
            pull_through(&mut harness, keys, PRIMARY, &[void, root, root + eframe::egui::vec2(3.0, 3.0)]);
            assert_eq!(chosen(&harness), Some(2), "{tool} {keys:?}");
        }
    }
    // «Φ» с клавишами на ходу не выбирает, а нажатый мимо ручки — выбирает.
    press(&mut harness, Role::Button, "Трансформации: Выделение в центре круга и перетаскивание");
    click(&mut harness, Modifiers::SHIFT, root);
    assert_eq!(chosen(&harness), Some(0));
}

#[test]
fn a_click_takes_the_vertex_drawn_last_within_its_square() {
    use eframe::egui::vec2;
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("шов", |p| {
        p.vertices.push(p.vertices[1].clone());
        p.faces[5] = 4;
    });
    let mut harness = open(&fixture.path, "info");
    legacy(&mut harness);
    only_kinds(&mut harness, [true, false, false, false, false]);
    run(&mut harness, "Выбор щелчком");
    let place = at(&harness, [-5.0, 10.0, 0.0]);
    for (by, found) in [(vec2(0.0, 0.0), vec![4]), (vec2(1.2, -1.2), vec![4]), (vec2(2.0, 0.0), vec![]), (vec2(0.0, -2.0), vec![])] {
        enter_view(&mut harness);
        clicks(&mut harness, place + by, 1, Modifiers::NONE, eframe::egui::PointerButton::Primary);
        assert_eq!(harness.state().selected_vertices(), found, "{by}");
    }
}

#[test]
fn round_and_free_tools_take_bones_that_are_not_shown() {
    use eframe::egui::vec2;
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("невидимая-кость", |p| p.bones[1].flags.set(BoneFlags::VISIBLE, false));
    let mut harness = open(&fixture.path, "info");
    legacy(&mut harness);
    only_kinds(&mut harness, [false, false, true, false, false]);
    let head = at(&harness, [0.0, 8.0, 0.0]);
    let round = [vec2(-30.0, -30.0), vec2(30.0, -30.0), vec2(30.0, 30.0), vec2(-30.0, 30.0)].map(|by| head + by);
    for (tool, path, found) in [
        ("Выбор щелчком", &[head][..], vec![]),
        ("Выбор рамкой", &[round[0], round[2]], vec![]),
        ("Выбор кистью", &[head], vec![1]),
        ("Выбор обводкой", &round, vec![1]),
    ] {
        run(&mut harness, tool);
        enter_view(&mut harness);
        pull_through(&mut harness, Modifiers::NONE, PRIMARY, path);
        assert_eq!(harness.state().selected_all(List::Bones), found, "{tool}");
    }
    run(&mut harness, "Выбор кругом");
    harness.state_mut().select(List::Bones, None);
    harness.hover_at(head - vec2(60.0, 0.0));
    harness.run();
    harness.hover_at(head);
    harness.run();
    assert_eq!(harness.state().selected_all(List::Bones), [1]);
    // Кисть весов берёт кость тем же кругом.
    harness.state_mut().select(List::Bones, Some(0));
    run(&mut harness, "Кисть весов");
    press(&mut harness, Role::Button, "Пуск");
    clicks(&mut harness, head, 1, Modifiers::SHIFT, eframe::egui::PointerButton::Primary);
    assert_eq!(harness.state().selected_all(List::Bones), [1]);
}

#[test]
fn bones_in_one_place_are_walked_by_their_numbers() {
    let Some(_gpu) = gpu_slot() else { return };
    // Ближе всех к мыши кость 2, за ней 1, дальше всех 3.
    let fixture = Fixture::with("перебор-костей", |p| {
        p.bones[1].position = [0.05, 8.0, 0.0];
        for x in [0.0, 0.1] {
            p.bones.push(Bone { name: format!("рядом {x}"), position: [x, 8.0, 0.0], ..p.bones[1].clone() });
        }
    });
    let mut harness = open(&fixture.path, "info");
    legacy(&mut harness);
    only_kinds(&mut harness, [false, false, true, false, false]);
    run(&mut harness, "Выбор щелчком");
    if harness.state().is_command_on("Показывать манипулятор") {
        run(&mut harness, "Показывать манипулятор");
    }
    let head = at(&harness, [0.0, 8.0, 0.0]);
    for next in [2, 3, 1, 2] {
        drag(&mut harness, head, head);
        assert_eq!(harness.state().selected_all(List::Bones), [next]);
    }
}

#[test]
fn a_frame_with_shift_takes_only_the_anchor_points_left_in_it() {
    use eframe::egui::vec2;
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("рамка-анкеров");
    let start = [[-3.0, 5.0, 0.0], [-3.0, 7.0, 0.0]];
    let mut harness = open_with_anchor(&fixture, start);
    only_kinds(&mut harness, [false; 5]);
    run(&mut harness, "Выбор рамкой");
    enter_view(&mut harness);
    run(&mut harness, "Скопировать место");
    let corner = at(&harness, [-8.0, 12.0, 0.0]);
    // Рамку провели через точки и увели назад.
    let path = [corner, at(&harness, [6.0, 1.0, 0.0]), corner + vec2(6.0, 6.0)];
    let moved = |h: &mut Harness<App>| {
        run(h, "Поставить в скопированное место");
        h.state().document().unwrap().anchors()[0].points != start
    };
    pull_through(&mut harness, Modifiers::SHIFT, PRIMARY, &path);
    assert!(!moved(&mut harness), "точки не выбраны");
    pull_through(&mut harness, Modifiers::SHIFT, PRIMARY, &path[..2]);
    assert!(moved(&mut harness), "по отпущенной рамке — выбраны");
}

#[test]
fn a_fast_brush_leaves_gaps_and_paints_with_the_first_bone() {
    use pmx_doc::weights::weight_of;
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("быстрая-кисть", |p| {
        p.vertices.push(Vertex { position: [0.0, 10.0, 0.0], ..p.vertices[1].clone() });
        p.faces[5] = 4;
        p.bones.push(Bone { name: "третья".into(), ..p.bones[1].clone() });
    });
    let mut harness = open(&fixture.path, "info");
    legacy(&mut harness);
    run(&mut harness, "Кисть весов");
    press(&mut harness, Role::Button, "Пуск");
    press(&mut harness, Role::Button, "50");
    harness.state_mut().select_many(List::Bones, &[1, 2]);
    harness.run();
    let ends = [at(&harness, [-5.0, 10.0, 0.0]), at(&harness, [5.0, 10.0, 0.0])];
    pull_through(&mut harness, Modifiers::NONE, PRIMARY, &ends);
    let weights = |bone| [1, 4, 2].map(|v: usize| weight_of(&pmx(&harness).vertices[v].skinning, bone));
    assert_eq!((weights(1), weights(2)), ([0.5, 0.0, 0.5], [0.0; 3]));
    // Вершина между концами пути видна: на ней кисть и останавливают.
    let middle = at(&harness, [0.0, 10.0, 0.0]);
    clicks(&mut harness, middle, 1, Modifiers::NONE, eframe::egui::PointerButton::Primary);
    assert_eq!(weight_of(&pmx(&harness).vertices[4].skinning, 1), 0.5);
}

#[test]
fn both_camera_buttons_turn_and_move_at_once() {
    use eframe::egui::{PointerButton as B, vec2};
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("две-кнопки");
    let ends = [&[B::Secondary][..], &[B::Middle], &[B::Secondary, B::Middle], &[B::Middle, B::Secondary]].map(|buttons| {
        let mut harness = open(&fixture.path, "info");
        legacy(&mut harness);
        let void = at(&harness, [-9.0, 14.0, 0.0]);
        pull_through(&mut harness, Modifiers::NONE, buttons, &[void, void + vec2(40.0, 0.0)]);
        harness.state().camera_place(0)
    });
    let ahead = |[eye, target]: [[f32; 3]; 2]| [0, 1, 2].map(|k| target[k] - eye[k]);
    let [turn, slide, both, other] = ends;
    assert!(near(ahead(both), ahead(turn), 1e-2) && !near(ahead(both), ahead(slide), 1.0), "вращается");
    assert!(!near(both[1], turn[1], 1.0), "и сдвигается: {both:?} {turn:?}");
    assert!(near(both[0], other[0], 1e-2) && near(both[1], other[1], 1e-2), "в любом порядке");
}

#[test]
fn every_row_of_the_mode_menu_has_its_hint() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("подсказки-режима");
    let mut harness = open(&fixture.path, "info");
    legacy(&mut harness);
    shot(&mut harness, "view_signs");
    press(&mut harness, Role::Button, "Режим");
    for (row, hint) in [
        ("Обычный", "Обычная заливка"),
        ("Плоский", "Плоская заливка"),
        ("Сетка цветная", "Показать сетку"),
        ("Сетка", "Mesh"),
        ("Вес", "Воздействие кости на вершины"),
        ("Тип веса", "Метод деформации вершин под влиянием кости"),
        ("UV", "Показать UV"),
        ("Добавленные UV", "Показать добавленные UV"),
        ("UV3", "Показать добавленные UV3"),
        ("W=1.0 фикс", "Считать W добавленных UV равным 1.0"),
    ] {
        let rect = harness.get_all_by_role_and_label(Role::CheckBox, row).last().unwrap().rect();
        harness.hover_at(rect.center());
        for _ in 0..8 {
            harness.step();
        }
        assert!(harness.query_by_label(hint).is_some(), "{row}");
    }
    shot(&mut harness, "view_mode_menu");
}

#[test]
fn building_shows_every_vertex_only_while_it_works_with_them() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("построение-вершины");
    let mut harness = open(&fixture.path, "info");
    legacy(&mut harness);
    let all = |h: &Harness<App>| h.state().is_command_on("Показывать вершины");
    run(&mut harness, "Построение щелчками…");
    for before in [false, true] {
        assert_eq!(all(&harness), before);
        press(&mut harness, Role::Button, "Пуск");
        assert!(all(&harness), "с вершинами видны все");
        press(&mut harness, Role::Tab, "Кость");
        assert!(!all(&harness), "с костями вершины не видны");
        press(&mut harness, Role::Tab, "Верш-Пол");
        assert!(all(&harness));
        press(&mut harness, Role::Button, "Пуск");
        assert_eq!(all(&harness), before, "после остановки — как было");
        run(&mut harness, "Показывать вершины");
    }
}

#[test]
fn only_a_new_body_of_the_chain_gets_a_joint() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("цепочка-тел");
    let mut harness = open(&fixture.path, "info");
    legacy(&mut harness);
    run(&mut harness, "Построение щелчками…");
    press(&mut harness, Role::Tab, "Физ - Прив");
    press(&mut harness, Role::Button, "Пуск");
    let (ready, free) = (at(&harness, pmx(&harness).rigid_bodies[0].position), at(&harness, [7.0, 3.0, 0.0]));
    let joints = |h: &Harness<App>| pmx(h).joints[1..].iter().map(|j| (j.body_a, j.body_b)).collect::<Vec<_>>();
    clicks(&mut harness, ready, 1, Modifiers::NONE, PRIMARY[0]);
    assert!(joints(&harness).is_empty(), "в цепочке одно тело");
    clicks(&mut harness, free, 1, Modifiers::NONE, PRIMARY[0]);
    assert_eq!(joints(&harness), [(0, 2)]);
    clicks(&mut harness, ready, 1, Modifiers::NONE, PRIMARY[0]);
    assert_eq!(joints(&harness), [(0, 2)], "второго такого же соединения нет");
    let next = at(&harness, [7.0, 8.0, 0.0]);
    clicks(&mut harness, next, 1, Modifiers::NONE, PRIMARY[0]);
    assert_eq!(joints(&harness), [(0, 2), (2, 3)], "цепочка идёт дальше");
}

#[test]
fn the_knife_works_with_the_frame_and_without_the_handle() {
    use eframe::egui::vec2;
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("нож-и-ручка");
    let mut harness = open(&fixture.path, "info");
    legacy(&mut harness);
    only_kinds(&mut harness, [false, false, true, false, false]);
    harness.state_mut().select(List::Bones, Some(1));
    run(&mut harness, "Мышь не выбирает");
    enter_view(&mut harness);
    let titles = ["Мышь не выбирает", "Выбор рамкой", "Показывать манипулятор"];
    let on = |h: &Harness<App>| titles.map(|t| h.state().is_command_on(t));
    let place = |h: &Harness<App>| pmx(h).bones[1].position;
    let pull = |h: &mut Harness<App>| {
        let head = at(h, place(h));
        drag(h, head, head + vec2(40.0, 0.0));
    };
    let start = place(&harness);
    pull(&mut harness);
    assert_ne!(place(&harness), start, "ручка на месте");
    let moved = place(&harness);

    run(&mut harness, "Нож");
    assert_eq!(on(&harness), [false, true, false]);
    // Линия ножа — серая, как рамка выбора.
    let (from, to) = (at(&harness, [-9.0, 12.0, 0.0]), at(&harness, [9.0, 12.0, 0.0]));
    harness.hover_at(from);
    harness.run();
    harness.drag_at(from);
    harness.run();
    harness.hover_at(to);
    harness.run();
    shot(&mut harness, "legacy_knife");
    let picture = harness.render().unwrap();
    let spot = from.lerp(to, 0.3);
    let gray = (-2..=2).any(|dy| {
        let [r, g, b, _] = picture.get_pixel(spot.x as u32, (spot.y as i32 + dy) as u32).0;
        r.abs_diff(127) < 40 && r.abs_diff(g) < 12 && g.abs_diff(b) < 12
    });
    assert!(gray, "линия не серая");
    harness.drop_at(to);
    harness.run();
    run(&mut harness, "Нож");
    assert_eq!(on(&harness), [true, false, true], "вернулись инструмент и кнопка ручки");

    // Сама ручка — только с отменой или новым выбором; повтор её не показывает.
    undo(&mut harness);
    assert_eq!(place(&harness), start);
    pull(&mut harness);
    assert_ne!(place(&harness), start, "отмена показала ручку");
    undo(&mut harness);
    for _ in 0..2 {
        run(&mut harness, "Нож");
    }
    command_key(&mut harness, Key::Y);
    let again = place(&harness);
    assert_ne!(again, start);
    pull(&mut harness);
    assert_eq!(place(&harness), again, "повтор ручку не показал");
    assert_ne!(moved, start);

    // Смена вида программы убирает нож вместе с тем, что он запомнил.
    run(&mut harness, "Нож");
    run(&mut harness, "Вид как в PMX Editor");
    assert!(!harness.state().is_command_on("Нож") && harness.state().is_command_on("Показывать манипулятор"));
}

#[test]
fn the_old_knife_cuts_visible_faces_right_under_the_line() {
    let Some(_gpu) = gpu_slot() else { return };
    // Левый нижний угол далеко позади: доля на экране и доля в пространстве расходятся.
    let fixture = Fixture::with("нож-доля", |p| {
        p.vertices[0].position[2] = 30.0;
        p.morphs[0].offsets = MorphOffsets::Vertex(vec![mmd_format::pmx::VertexOffset { vertex: 1, offset: [1.0, 0.0, 0.0] }]);
    });
    let mut harness = open(&fixture.path, "info");
    legacy(&mut harness);
    only_kinds(&mut harness, [true, false, false, false, false]);
    let count = |h: &Harness<App>| pmx(h).vertices.len();
    let ends = [[-5.0, 0.0, 30.0], [-5.0, 10.0, 0.0]].map(|p| at(&harness, p));
    let middle = ends[0].lerp(ends[1], 0.5);
    let side = eframe::egui::vec2(20.0, 0.0);
    // Скрытое кнопкой «Вес» не режется.
    harness.state_mut().select(List::Bones, Some(1));
    press(&mut harness, Role::Button, "3D: Вес");
    run(&mut harness, "Нож");
    drag(&mut harness, middle - side, middle + side);
    assert_eq!(count(&harness), 4, "вершины кость не держит");
    press(&mut harness, Role::Button, "3D: Вес");
    drag(&mut harness, middle - side, middle + side);
    assert!(count(&harness) > 4);
    // Новая вершина стоит под линией; с перспективой середина на экране ближе к переднему концу ребра.
    let made = pmx(&harness).vertices[4].position;
    assert!(made[2] < 14.5 && at(&harness, made).distance(middle) < 1.5, "{made:?}");
    let share = made[1] / 10.0;
    let MorphOffsets::Vertex(rows) = &pmx(&harness).morphs[0].offsets else { panic!() };
    let row = rows.iter().find(|r| r.vertex == 4).expect("морф двигает и новую вершину");
    assert!((row.offset[0] - share).abs() < 1e-4, "{row:?} при доле {share}");
    undo(&mut harness);
    let MorphOffsets::Vertex(rows) = &pmx(&harness).morphs[0].offsets else { panic!() };
    assert_eq!((count(&harness), rows.len()), (4, 1), "отмена возвращает и строки морфа");
}

#[test]
fn the_centre_of_rotation_is_found_on_every_face() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("первая-грань");
    let mut harness = open(&fixture.path, "info");
    legacy(&mut harness);
    let ctx = harness.ctx.clone();
    let spots = [[3.0, 2.0, 0.0], [-4.0, 9.0, 0.0]].map(|p| (at(&harness, p), p));
    for (spot, p) in spots {
        click_with(&mut harness, spot, 2, Modifiers::COMMAND);
        let told = harness.state_mut().answer_plugin(&["camera", "pivot"], &ctx).unwrap();
        let pivot: Vec<f32> = told[0].split(',').map(|v| v.parse().unwrap()).collect();
        assert!(near([pivot[0], pivot[1], pivot[2]], p, 0.1), "{pivot:?} вместо {p:?}");
    }
}

#[test]
fn a_mirrored_edit_leaves_what_is_chosen_on_both_sides_to_the_mouse() {
    use eframe::egui::vec2;
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("отражение-обеих");
    let mut harness = open(&fixture.path, "info");
    legacy(&mut harness);
    run(&mut harness, "Параметры объекта…");
    let places = |h: &Harness<App>| [0, 3].map(|v| pmx(h).vertices[v].position[0]);
    harness.state_mut().pick_vertices([0, 3]);
    press(&mut harness, Role::CheckBox, "Отражение");
    pull_grip(&mut harness, "Тянуть: Движ X", vec2(50.0, 0.0));
    let [a, b] = places(&harness);
    assert!(a > -4.9 && b > 5.1 && (b - a - 10.0).abs() < 1e-3, "обе едут за мышью: {a} {b}");
    undo(&mut harness);
    press(&mut harness, Role::CheckBox, "Отражение");

    // Закреплённое едет отражённо, пока его самого не выбрали.
    harness.state_mut().pick_vertices([0]);
    harness.run();
    press(&mut harness, Role::Button, "Фиксировать");
    pull_grip(&mut harness, "Тянуть: Движ X", vec2(50.0, 0.0));
    let [a, b] = places(&harness);
    assert!(a > -4.9 && (a + b).abs() < 1e-3, "{a} {b}");
    undo(&mut harness);
    harness.state_mut().pick_vertices([0, 3]);
    pull_grip(&mut harness, "Тянуть: Движ X", vec2(50.0, 0.0));
    let [a, b] = places(&harness);
    assert!(a > -4.9 && (b - a - 10.0).abs() < 1e-3, "{a} {b}");
}

#[test]
fn the_ring_shows_the_bone_handle_only_when_released_in_place() {
    use eframe::egui::vec2;
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("кольцо-ручка");
    let mut harness = open_with_settings(&fixture.path, &fixture.dir.join("settings.json"));
    legacy(&mut harness);
    run(&mut harness, "Трансформации");
    let place = |h: &Harness<App>, p| h.state().transform().unwrap().screen_point(p).unwrap();
    let chosen = |h: &Harness<App>| h.state().transform().unwrap().selected(List::Bones);
    let (head, root) = (place(&harness, [0.0, 8.0, 0.0]), place(&harness, [0.0, 0.0, 0.0]));
    press(&mut harness, Role::Button, "Трансформации: Выделение в центре круга и перетаскивание");
    for pulled in [false, true] {
        harness.hover_at(head + vec2(2.0, 0.0));
        harness.run();
        harness.hover_at(head);
        harness.run();
        assert_eq!(chosen(&harness), Some(1));
        clicks(&mut harness, head, 1, Modifiers::NONE, PRIMARY[0]);
        harness.hover_at(root);
        harness.run();
        assert_eq!(chosen(&harness), Some(1), "пока ручка видна, движение не выбирает");
        // Нажали мимо ручки: кость выбрана, а ручка вернётся, только если мышь не увели.
        let path = [root, root + vec2(5.0, 0.0)];
        pull_through(&mut harness, Modifiers::NONE, PRIMARY, &path[..if pulled { 2 } else { 1 }]);
        assert_eq!(chosen(&harness), Some(0));
        harness.hover_at(head + vec2(3.0, 0.0));
        harness.run();
        assert_eq!(chosen(&harness), Some(if pulled { 1 } else { 0 }), "{pulled}");
        // Убрать ручку к следующему кругу.
        pull_through(&mut harness, Modifiers::NONE, PRIMARY, &[head + vec2(90.0, 0.0), head + vec2(95.0, 0.0)]);
    }
}

#[test]
fn the_selection_helper_remembers_anchor_points() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("помощник-анкеры");
    let start = [[-3.0, 5.0, 0.0], [-3.0, 7.0, 0.0]];
    let mut harness = open_with_anchor(&fixture, start);
    only_kinds(&mut harness, [false; 5]);
    enter_view(&mut harness);
    run(&mut harness, "Выбрать всё");
    run(&mut harness, "Наборы выбора…");
    press(&mut harness, Role::Button, "Загрузить");
    // Выбраны ли точки, видно по тому, встают ли они на место помощника.
    let moved = |h: &mut Harness<App>| {
        run(h, "Поставить на позицию помощника");
        let moved = h.state().document().unwrap().anchors()[0].points != start;
        if moved {
            undo(h);
        }
        moved
    };
    assert!(moved(&mut harness));
    press(&mut harness, Role::Button, "Выбр");
    assert!(!moved(&mut harness), "«Выбр» берёт только свою вкладку и снимает точки");
    press(&mut harness, Role::Button, "Всё");
    assert!(moved(&mut harness), "«Всё» выбирает точки обратно");
    press(&mut harness, Role::Button, "Загрузить");
    let button = harness.get_all_by_role_and_label(Role::Button, "Всё").last().unwrap().rect().center();
    clicks(&mut harness, button, 1, Modifiers::COMMAND, PRIMARY[0]);
    assert!(!moved(&mut harness), "с Ctrl — отнимает");
    press(&mut harness, Role::Button, "Загрузить");
    press(&mut harness, Role::Button, "Всё");
    assert!(!moved(&mut harness), "в наборе точек больше нет");
}

#[test]
fn the_texture_window_keeps_its_size_and_ignores_what_is_not_a_picture() {
    use super::transform::drop_file;
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("просмотр-размер", |p| {
        p.textures.extend(["a.png".into(), "b.png".into()]);
        (p.materials[0].texture, p.materials[1].texture) = (0, 1);
        p.materials.push(Material { name: "пусто".into(), index_count: 0, texture: -1, ..p.materials[0].clone() });
    });
    for (name, w, h) in [("a.png", 40, 20), ("b.png", 100, 50), ("c.png", 64, 32)] {
        image::RgbaImage::from_pixel(w, h, image::Rgba([255, 0, 0, 255])).save(fixture.dir.join(name)).unwrap();
    }
    std::fs::write(fixture.dir.join("d.txt"), "не картинка").unwrap();
    let mut harness = open(&fixture.path, "materials");
    legacy(&mut harness);
    let size = |h: &Harness<App>| {
        let size = h.query_by_label("Картинка текстуры")?.rect().size();
        Some([size.x.round() as i32, size.y.round() as i32])
    };
    let material = |h: &mut Harness<App>, n: usize| {
        h.state_mut().select_many(List::Materials, &[n]);
        h.run();
    };
    material(&mut harness, 0);
    run(&mut harness, "Просмотр текстуры…");
    assert_eq!(size(&harness), Some([40, 20]));
    drop_file(&mut harness, &fixture.dir.join("d.txt"));
    assert_eq!(size(&harness), Some([40, 20]), "осталась прежняя картинка");
    press(&mut harness, Role::Button, "Применить");
    assert_eq!(harness.state().asked(), None, "применять нечего");
    drop_file(&mut harness, &fixture.dir.join("c.png"));
    assert_eq!(size(&harness), Some([64, 32]));

    // Подсказки — как у кнопок PMX Editor.
    for (button, hint) in [("Размер:", "Выбрать размер..."), ("50%", "Задать размер (50%)"), ("Применить", "Применить текстуру")]
    {
        assert!(harness.query_by_label(hint).is_none());
        let at = harness.get_by_role_and_label(Role::Button, button).rect().center();
        harness.hover_at(at);
        harness.run_steps(60);
        assert!(harness.query_by_label(hint).is_some(), "{hint}");
    }
    material(&mut harness, 1);
    press(&mut harness, Role::Button, "200%");
    assert_eq!(size(&harness), Some([200, 100]));
    material(&mut harness, 2);
    assert_eq!(size(&harness), None);
    press(&mut harness, Role::Button, "Вид");
    press(&mut harness, Role::CheckBox, "Подогнать размер окна");
    material(&mut harness, 0);
    assert_eq!(size(&harness), Some([200, 100]), "новая картинка растянута в прежний размер");
    shot(&mut harness, "legacy_texture_size");
    press(&mut harness, Role::Button, "100%");
    assert_eq!(size(&harness), Some([40, 20]));
}

#[test]
fn only_leaving_the_face_tool_puts_the_button_of_faces_back() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("кнопка-граней");
    let mut harness = open(&fixture.path, "info");
    legacy(&mut harness);
    let h = &mut harness;
    // Нажата ли «П» и видны ли выбранные грани.
    let faces = |h: &Harness<'_, App>| (h.state().is_command_on("Работать с гранями"), h.state().settings().old_display.old.faces);
    run(h, "Выбор рамкой");
    only_kinds(h, [true, true, false, false, false]);
    for tool in ["Выбор кистью", "Выбор обводкой", "Выбор по граням", "Выбор рамкой"] {
        run(h, tool);
        assert_eq!(faces(h), (true, true), "{tool}");
    }
    // Отжатая у самого инструмента граней, «П» всё равно вернётся такой, какой была до него.
    run(h, "Выбор по граням");
    run(h, "Работать с гранями");
    run(h, "Выбор рамкой");
    assert_eq!(faces(h), (true, true));
    run(h, "Работать с гранями");
    assert_eq!(faces(h), (false, false));
    run(h, "Выбор по граням");
    assert_eq!(faces(h), (true, true));
    // «Расширенное редактирование» возвращает и инструмент граней, и то, что было до него.
    run(h, "Построение щелчками…");
    press(h, Role::Button, "Пуск");
    assert!(!faces(h).0);
    press(h, Role::Button, "Пуск");
    assert!(h.state().is_command_on("Выбор по граням") && faces(h).0);
    run(h, "Выбор кистью");
    assert_eq!(faces(h), (false, false));
}

#[test]
fn the_anchor_tree_is_built_anew_after_the_list_changes() {
    use super::{select::with_anchor, transform::enter};
    use eframe::egui::vec2;
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("дерево-анкеров");
    let mut harness = with_anchor(&fixture);
    let h = &mut harness;
    let count = |h: &Harness<'_, App>| h.get_all_by_role(Role::TreeItem).count();
    // Отметить все кости и свернуть первую.
    let fold = |h: &mut Harness<'_, App>| {
        let all = count(h);
        right_click_row(h, "0 : центр");
        press(h, Role::Button, "Выбрать всё");
        let row = h.get_by_role_and_label(Role::TreeItem, "0 : центр").rect();
        clicks(h, row.left_center() + vec2(13.0, 0.0), 1, Modifiers::NONE, PRIMARY[0]);
        assert!(count(h) < all, "ветвь свёрнута");
    };
    let ticked = |h: &mut Harness<'_, App>| {
        h.state_mut().select_many(List::Bones, &[]);
        press(h, Role::Button, "Анкеры: Правка");
        press(h, Role::Button, "Выделить выбранные кости");
        h.state().selected_all(List::Bones).len()
    };
    assert_eq!(count(h), 4);
    fold(h);
    assert_eq!(ticked(h), 2);
    right_click_row(h, "1 : голова");
    press(h, Role::Button, "Добавить");
    press(h, Role::Button, "Сфера");
    assert_eq!((count(h), ticked(h)), (5, 0));
    shot(h, "дерево-анкеров");

    // Поля одного анкера дерево не трогают, и отмена такой правки тоже.
    fold(h);
    h.get_all_by_role(Role::TreeItem).last().unwrap().click();
    h.run();
    enter(h, "Имя анкера", "шар");
    assert!(h.state().document().unwrap().anchors()[1].name.contains("шар"));
    assert_eq!((count(h), ticked(h)), (4, 2));
    press(h, Role::Button, "Анкеры: Правка");
    press(h, Role::Button, "Отменить");
    assert_eq!((count(h), ticked(h)), (4, 2));
    press(h, Role::Button, "Анкеры: Правка");
    press(h, Role::Button, "Отменить");
    assert_eq!((count(h), ticked(h)), (4, 0), "анкера больше нет, а ветвь раскрыта");

    fold(h);
    press(h, Role::Button, "Анкеры: Правка");
    press(h, Role::Button, "Обновить");
    assert_eq!((count(h), ticked(h)), (4, 0));

    // Кость переименовали в главном окне: дерево построится, когда вернутся в окно анкеров.
    fold(h);
    h.state_mut().select(List::Bones, Some(1));
    h.run();
    let name = h.get_by_role_and_label(Role::TextInput, "Имя").rect().center();
    clicks(h, name, 1, Modifiers::NONE, PRIMARY[0]);
    h.get_by_role_and_label(Role::TextInput, "Имя").type_text("я");
    h.run();
    assert_ne!(pmx(h).bones[1].name, "голова");
    assert_eq!(count(h), 3);
    press(h, Role::Button, "Анкеры: Правка");
    h.key_press(Key::Escape);
    h.run();
    assert_eq!((count(h), ticked(h)), (4, 0));
}

#[test]
fn swapped_shares_of_four_bones_move_the_sliders_only_with_their_mark() {
    use super::{
        select::{painting, slid},
        transform::enter,
    };
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("обмен-долей");
    let mut harness = painting(&fixture);
    let h = &mut harness;
    press(h, Role::Button, "Четыре кости сразу");
    let pad = h.get_by_role_and_label(Role::Slider, "Доли четырёх костей").rect();
    let swap = |h: &mut Harness<'_, App>| {
        h.get_by_role_and_label(Role::Slider, "Доли четырёх костей").click_secondary();
        h.run();
        press(h, Role::Button, "Поменять левые и правые (←→)");
    };
    clicks(h, pad.min + pad.size() * 0.25, 1, Modifiers::NONE, PRIMARY[0]);
    let before = slid(h, "Доли по ширине");
    assert!((before - 0.25).abs() < 0.03, "{before}");
    swap(h);
    assert!((slid(h, "Доли по ширине") - (1.0 - before)).abs() < 0.01, "метка видна: ползунок с долями заодно");
    swap(h);
    // Набранные доли с точкой не связаны: метки нет, и ползунок стоит.
    enter(h, "Доля 1 из четырёх", "70");
    swap(h);
    assert!((slid(h, "Доли по ширине") - before).abs() < 0.01);
    let share = h.get_by_role_and_label(Role::TextInput, "Доля 2 из четырёх").value();
    assert_eq!(share.as_deref(), Some("70.00"));
}
