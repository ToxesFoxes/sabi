//! Прежний вид Sabi ведёт себя как PMX Editor: вершины, полигоны и материалы.

#[allow(unused_imports)]
use super::*;
use eframe::egui::{Event, OutputCommand};
use mmd_format::pmx::{MaterialFlags, Skinning};

fn value(harness: &Harness<'_, App>, field: &str) -> String {
    harness.get_by_role_and_label(Role::TextInput, field).value().unwrap_or_default()
}

/// Щёлкнуть по строке списка; `more` — с Ctrl, то есть в придачу к выбранным.
fn row(harness: &mut Harness<'_, App>, label: &str, more: bool) {
    let keys = if more { Modifiers::COMMAND } else { Modifiers::NONE };
    harness.get_by_role_and_label(Role::ListBoxOption, label).click_modifiers(keys);
    harness.run();
}

/// Модель, у вершин которой разные виды привязки.
fn mixed(p: &mut Pmx) {
    for name in ["рука", "кисть"] {
        p.bones.push(Bone { name: name.into(), ..Bone::default() });
    }
    let (c, r0, r1) = ([1.0; 3], [2.0; 3], [3.0; 3]);
    let skins = [
        Skinning::Bdef4 { bones: [0, 1, 2, 3], weights: [0.4, 0.3, 0.2, 0.1] },
        Skinning::Bdef2 { bones: [0, 1], weight: 0.25 },
        Skinning::Bdef1 { bone: 1 },
        Skinning::Sdef { bones: [0, 1], weight: 0.75, c, r0, r1 },
    ];
    p.vertices.iter_mut().zip(skins).for_each(|(v, skin)| v.skinning = skin);
}

fn skin(harness: &Harness<'_, App>, vertex: usize) -> Skinning {
    pmx(harness).vertices[vertex].skinning
}

const CORNERS: [&str; 4] = ["0 : (-5, 0, 0)", "1 : (-5, 10, 0)", "2 : (5, 10, 0)", "3 : (5, 0, 0)"];

#[test]
fn a_weight_reaches_only_the_vertices_that_have_its_place() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("места-весов", mixed);
    let mut harness = open(&fixture.path, "vertices");
    legacy(&mut harness);
    CORNERS.iter().enumerate().for_each(|(n, corner)| row(&mut harness, corner, n > 0));
    let before = pmx(&harness).clone();
    for (field, text) in [("Кость вершины 3", "1"), ("Вес вершины 4", "0.5"), ("Вес вершины 2", "0.9"), ("Кость вершины 2", "3")]
    {
        fill(&mut harness, field, text);
        harness.key_press(Key::Enter);
        harness.run();
    }
    assert_eq!(skin(&harness, 0), Skinning::Bdef4 { bones: [0, 3, 1, 3], weights: [0.4, 0.9, 0.2, 0.5] });
    assert_eq!(skin(&harness, 1), Skinning::Bdef2 { bones: [0, 3], weight: 0.25 }, "второй вес у двух костей не вводят");
    assert_eq!(skin(&harness, 2), before.vertices[2].skinning, "у BDEF1 одно место");
    assert!(matches!(skin(&harness, 3), Skinning::Sdef { bones: [0, 3], weight: 0.75, .. }));
}

#[test]
fn the_kind_of_deformation_keeps_all_four_places() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("вид-привязки", mixed);
    let mut harness = open(&fixture.path, "vertices");
    legacy(&mut harness);
    row(&mut harness, CORNERS[0], false);
    pick(&mut harness, "Вид привязки", "BDEF2");
    assert_eq!(skin(&harness, 0), Skinning::Bdef2 { bones: [0, 1], weight: 0.4 });
    // Лишние места видны, хотя в модель и не входят.
    assert_eq!((value(&harness, "Кость вершины 4"), value(&harness, "Вес вершины 4")), ("3".into(), "0.1".into()));
    assert_eq!(value(&harness, "Вес вершины 2"), "0.6");
    assert!(harness.query_by_role_and_label(Role::Link, "Перейти: кисть").is_some());
    shot(&mut harness, "lists_a_weights");
    pick(&mut harness, "Вид привязки", "BDEF4");
    assert_eq!(skin(&harness, 0), Skinning::Bdef4 { bones: [0, 1, 2, 3], weights: [0.4, 0.6, 0.2, 0.1] });
    pick(&mut harness, "Вид привязки", "SDEF");
    let zero = [0.0; 3];
    assert_eq!(skin(&harness, 0), Skinning::Sdef { bones: [0, 1], weight: 0.4, c: zero, r0: zero, r1: zero });

    // Места, которых у вершины не было, пусты.
    row(&mut harness, CORNERS[2], false);
    assert_eq!((value(&harness, "Кость вершины 1"), value(&harness, "Кость вершины 2")), ("1".into(), "-1".into()));
    shot(&mut harness, "lists_a_one_bone");
    // Точки SDEF возвращаются вместе с видом.
    row(&mut harness, CORNERS[3], false);
    let round = skin(&harness, 3);
    pick(&mut harness, "Вид привязки", "BDEF1");
    assert_eq!(skin(&harness, 3), Skinning::Bdef1 { bone: 0 });
    pick(&mut harness, "Вид привязки", "SDEF");
    assert_eq!(skin(&harness, 3), round);

    // У нескольких вершин меняется только вид.
    row(&mut harness, CORNERS[1], false);
    row(&mut harness, CORNERS[2], true);
    pick(&mut harness, "Вид привязки", "BDEF4");
    assert_eq!(skin(&harness, 1), Skinning::Bdef4 { bones: [0, 1, -1, -1], weights: [0.25, 0.75, 0.0, 0.0] });
    assert_eq!(skin(&harness, 2), Skinning::Bdef4 { bones: [1, -1, -1, -1], weights: [1.0, 0.0, 0.0, 0.0] });
}

#[test]
fn the_normalize_button_minds_the_setting() {
    let Some(_gpu) = gpu_slot() else { return };
    let loose = Skinning::Bdef4 { bones: [0, 1, 2, 0], weights: [0.5, 1.0, 0.25, 0.25] };
    let fixture = Fixture::with("нормализ", |p| {
        mixed(p);
        p.vertices[0].skinning = loose;
    });
    let settings = fixture.dir.join("settings.json");
    for (sum, wanted) in [(false, [1.0, 0.5, 0.25, 0.25]), (true, [0.5, 0.25, 0.125, 0.125])] {
        let mut chosen = pmx_app::settings::Settings { welcomed: true, ..Default::default() };
        chosen.habits.sum_weights = sum;
        chosen.save(&settings).unwrap();
        let mut harness = open_with_settings(&fixture.path, &settings);
        legacy(&mut harness);
        assert_eq!(harness.state().settings().habits.sum_weights, sum);
        press(&mut harness, Role::Tab, "Вершины");
        row(&mut harness, CORNERS[0], false);
        press(&mut harness, Role::Button, "Нормализ.");
        assert_eq!(skin(&harness, 0), Skinning::Bdef4 { bones: [1, 0, 2, 0], weights: wanted });
    }
}

#[test]
fn faces_are_edited_together_and_flipped_silently() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("грани-вместе");
    let mut harness = open(&fixture.path, "faces");
    legacy(&mut harness);
    row(&mut harness, "0 : (0, 1, 2)", false);
    row(&mut harness, "1 : (0, 2, 3)", true);
    fill(&mut harness, "Вершина грани 1", "3");
    assert_eq!(pmx(&harness).faces, [3, 1, 2, 3, 2, 3]);
    undo(&mut harness);
    assert_eq!(pmx(&harness).faces, [0, 1, 2, 0, 2, 3]);
    // Несуществующую вершину не принимает ни одна.
    fill(&mut harness, "Вершина грани 3", "9");
    harness.key_press(Key::Enter);
    harness.run();
    assert_eq!(pmx(&harness).faces, [0, 1, 2, 0, 2, 3]);

    press(&mut harness, Role::Button, "Инвертировать");
    assert_ne!(pmx(&harness).faces, [0, 1, 2, 0, 2, 3]);
    assert!(harness.query_by_label_contains("Развёрнуто граней").is_none(), "лишнее окно");
}

/// Подменю у строки списка материалов.
fn material_menu(harness: &mut Harness<'_, App>, on: &str, path: &[&str]) {
    harness.get_by_role_and_label(Role::ListBoxOption, on).click_secondary();
    harness.run();
    for (n, title) in path.iter().enumerate() {
        if n > 0 {
            harness.run();
        }
        harness.get_all_by_role_and_label(Role::Button, title).last().unwrap().click();
        // Один кадр: скопированное видно только в нём.
        harness.step();
    }
}

fn copied(harness: &mut Harness<'_, App>) -> String {
    let found = harness.output().platform_output.commands.iter().find_map(|command| match command {
        OutputCommand::CopyText(text) => Some(text.clone()),
        _ => None,
    });
    found.expect("в буфер обмена ничего не попало")
}

#[test]
fn material_properties_go_through_the_clipboard() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("свойства-текстом", |p| {
        p.textures.push("ткань.png".into());
        p.materials[0].texture = 0;
        p.materials[0].flags.set(MaterialFlags::DOUBLE_SIDED, true);
        p.materials[0].flags.set(MaterialFlags::EDGE, false);
        p.materials[1].flags.set(MaterialFlags::DOUBLE_SIDED, false);
        p.materials[1].flags.set(MaterialFlags::EDGE, true);
        p.materials.push(Material { index_count: 0, name: "сталь".into(), ..p.materials[1].clone() });
    });
    let mut harness = open(&fixture.path, "materials");
    legacy(&mut harness);
    row(&mut harness, "0 : ткань", false);
    harness.get_by_role_and_label(Role::ListBoxOption, "0 : ткань").click_secondary();
    harness.run();
    shot(&mut harness, "lists_a_material_menu");
    harness.key_press(Key::Escape);
    harness.run();
    material_menu(&mut harness, "0 : ткань", &["Копировать (без имени)"]);
    let text = copied(&mut harness);
    assert!(text.starts_with("[PMX_MATERIAL_TEXT]\r\n[Diffuse] 0,0,0,1\r\n"), "{text}");
    assert!(text.contains("[Texture] \"ткань.png\"") && !text.contains("[Name]"), "{text}");

    // Одна часть: вид рисования — без контура.
    material_menu(&mut harness, "0 : ткань", &["Копировать по частям", "Тени и прорисовка"]);
    let mode = copied(&mut harness);
    assert_eq!(mode.lines().count(), 2);
    row(&mut harness, "1 : кожа", false);
    row(&mut harness, "2 : сталь", true);
    material_menu(&mut harness, "1 : кожа", &["Вставить"]);
    harness.event(Event::Paste(mode));
    harness.run();
    for m in &pmx(&harness).materials[1..] {
        assert!(m.flags.contains(MaterialFlags::DOUBLE_SIDED) && m.flags.contains(MaterialFlags::EDGE));
    }
    assert_eq!(harness.state().selected_all(List::Materials), [1], "выбранным остался первый");

    // Всё сразу — в другую модель, где такой текстуры ещё нет.
    let other = Fixture::new("свойства-сюда");
    let mut harness = open(&other.path, "materials");
    legacy(&mut harness);
    row(&mut harness, "1 : кожа", false);
    let before = pmx(&harness).clone();
    material_menu(&mut harness, "1 : кожа", &["Вставить"]);
    harness.event(Event::Paste("посторонний текст".into()));
    harness.run();
    assert_eq!(*pmx(&harness), before);
    material_menu(&mut harness, "1 : кожа", &["Вставить"]);
    harness.event(Event::Paste(text));
    harness.run();
    let p = pmx(&harness);
    assert_eq!((p.materials[1].name.as_str(), p.materials[1].ambient), ("кожа", [1.0, 0.0, 0.0]));
    assert_eq!((p.textures.as_slice(), p.materials[1].texture), (&["ткань.png".to_owned()][..], 0));
    undo(&mut harness);
    assert_eq!(*pmx(&harness), before);
}

#[test]
fn what_is_entered_reaches_every_chosen_material() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("материалы-вместе", |p| {
        p.materials[1].specular = [0.1, 0.2, 0.3];
        p.materials.push(Material { index_count: 0, name: "сталь".into(), ..p.materials[1].clone() });
    });
    let mut harness = open(&fixture.path, "materials");
    legacy(&mut harness);
    row(&mut harness, "0 : ткань", false);
    row(&mut harness, "1 : кожа", true);
    fill(&mut harness, "Заметка", "шов");
    // Примечание, как и имя, записывается, когда из поля ушли.
    assert!(pmx(&harness).materials[..2].iter().all(|m| m.memo.is_empty()) && !is_dirty(&harness));
    harness.get_by_role_and_label(Role::TextInput, "Имя").focus();
    harness.run();
    assert!(pmx(&harness).materials[..2].iter().all(|m| m.memo == "шов"));
    // Имя записывается, когда из поля ушли, и достаётся тем, кто был выбран, а не новому выбору.
    fill(&mut harness, "Имя", "общее");
    row(&mut harness, "2 : сталь", false);
    let names = |h: &Harness<'_, App>| pmx(h).materials.iter().map(|m| m.name.clone()).collect::<Vec<_>>();
    assert_eq!(names(&harness), ["общее", "общее", "сталь"]);
    assert_eq!(pmx(&harness).materials[1].name_en, "skin");
    // Уйти из поля, ничего не изменив, — не правка.
    row(&mut harness, "1 : общее", true);
    let before = pmx(&harness).clone();
    harness.get_by_role_and_label(Role::TextInput, "Имя").focus();
    harness.run();
    harness.key_press(Key::Enter);
    harness.run();
    assert_eq!(*pmx(&harness), before);

    // Вставленный ряд уравнивает и те числа, которые у первого уже такие.
    row(&mut harness, "0 : общее", false);
    row(&mut harness, "1 : общее", true);
    let own = pmx(&harness).materials[0].specular;
    for title in ["Копировать", "Вставить вектор"] {
        harness.get_by_label("Блик:").click_secondary();
        harness.run();
        click(&mut harness, title);
    }
    assert_eq!((pmx(&harness).materials[0].specular, pmx(&harness).materials[1].specular), (own, own));
    // А набранное число — одно.
    fill(&mut harness, "Блик X", "0.7");
    undo(&mut harness);

    // Образец: у всех становится весь цвет, непрозрачность — своя.
    press(&mut harness, Role::Button, "Фоновый");
    let square = harness.get_by_role_and_label(Role::Button, "Фоновый").rect();
    clicks(&mut harness, square.center_bottom() + vec2(60.0, 120.0), 1, Modifiers::NONE, eframe::egui::PointerButton::Primary);
    shot(&mut harness, "lists_a_color");
    let p = pmx(&harness);
    assert_ne!(p.materials[0].ambient, before.materials[0].ambient);
    assert_eq!(p.materials[0].ambient, p.materials[1].ambient);
}

#[test]
fn copies_of_materials_stand_at_the_end() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("копии-материалов");
    let mut harness = open(&fixture.path, "materials");
    legacy(&mut harness);
    row(&mut harness, "0 : ткань", false);
    material_menu(&mut harness, "0 : ткань", &["Дублировать", "Вершины и полигоны"]);
    harness.run();
    press(&mut harness, Role::Button, "Да");
    let p = pmx(&harness);
    let names: Vec<_> = p.materials.iter().map(|m| (m.name.as_str(), m.name_en.as_str())).collect();
    assert_eq!(names, [("ткань", "cloth"), ("кожа", "skin"), ("ткань+", "cloth")]);
    assert_eq!(p.faces, [0, 1, 2, 0, 2, 3, 4, 5, 6]);
    assert_eq!(harness.state().selected_all(List::Materials), [2]);
}

/// Выделенные знаки поля: от и до.
fn marked(harness: &Harness<'_, App>, field: &str) -> (usize, usize) {
    let id = harness.ctx.memory(|m| m.focused()).unwrap_or_else(|| panic!("поле «{field}» без курсора"));
    let state = eframe::egui::TextEdit::load_state(&harness.ctx, id).unwrap();
    let range = state.cursor.char_range().unwrap().as_sorted_char_range();
    (range.start.0, range.end.0)
}

#[test]
fn a_click_in_a_field_only_puts_the_caret() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("курсор", |p| p.bones[1].position[1] = 12345.0);
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    row(&mut harness, "1 : голова", false);
    let field = harness.get_by_role_and_label(Role::TextInput, "Позиция Y").rect();
    let left = |h: &mut Harness<'_, App>, spot| clicks(h, spot, 1, Modifiers::NONE, eframe::egui::PointerButton::Primary);
    left(&mut harness, field.right_center() - vec2(4.0, 0.0));
    assert_eq!(marked(&harness, "Позиция Y"), (5, 5));
    // Tab, как и прежде, выделяет всё.
    harness.key_press(Key::Tab);
    harness.run();
    assert_eq!(marked(&harness, "Позиция Z"), (0, value(&harness, "Позиция Z").chars().count()));

    // В поле перехода по номеру всё выделяет каждый щелчок.
    let field = harness.get_by_role_and_label(Role::TextInput, "Кости: номер").rect();
    for _ in 0..2 {
        left(&mut harness, field.right_center() - vec2(4.0, 0.0));
        assert_eq!(marked(&harness, "Кости: номер"), (0, 1));
    }
}

#[test]
fn the_info_tab_names_the_version_the_model_needs() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("версия-инфо", |p| {
        p.header.version = 2.1;
        p.info.comment = (1..90).map(|n| format!("строка {n}\n")).collect();
    });
    let mut harness = open(&fixture.path, "info");
    legacy(&mut harness);
    shot(&mut harness, "lists_a_info");
    // Содержимому хватает 2.0, хотя в файле записано 2.1.
    let caption = harness.get_by_role_and_label(Role::Label, "Версия PMX").rect().center();
    double_click(&mut harness, caption);
    harness.run();
    assert!(harness.query_by_label_contains("При сохранении (при автовыборе) модель будет записана как PMX 2.0").is_some());
    shot(&mut harness, "lists_a_version");
}

#[test]
fn removed_materials_take_emptied_morphs_and_leave_nothing_chosen() {
    use mmd_format::pmx::VertexOffset;
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("пустые-морфы", |p| {
        let row = VertexOffset { vertex: 3, offset: [1.0; 3] };
        p.morphs.push(Morph { name: "край".into(), offsets: MorphOffsets::Vertex(vec![row]), ..p.morphs[0].clone() });
        p.display_frames[1].items.push(FrameItem::Morph(1));
        p.materials[1].memo = "шов".into();
        p.materials.push(Material { index_count: 0, name: "сталь".into(), ..p.materials[1].clone() });
    });
    let mut harness = open(&fixture.path, "materials");
    legacy(&mut harness);
    let before = pmx(&harness).clone();
    row(&mut harness, "1 : кожа", false);
    material_menu(&mut harness, "1 : кожа", &["Удалить"]);
    harness.run();
    press(&mut harness, Role::Button, "Да");
    assert!(harness.query_by_label_contains("1 удалены из морфа.").is_some());
    press(&mut harness, Role::Button, "OK");
    let p = pmx(&harness);
    assert_eq!((p.materials.len(), p.vertices.len(), p.morphs.len()), (2, 3, 1));
    assert_eq!(p.display_frames[1].items, [FrameItem::Morph(0)]);
    assert!(harness.state().selected_all(List::Materials).is_empty());
    // Поля помнят последний показанный материал, но править им нечего.
    assert_eq!((value(&harness, "Имя"), value(&harness, "Заметка")), ("кожа".into(), "шов".into()));
    let left = p.clone();
    fill(&mut harness, "Блик X", "0.7");
    assert_eq!(*pmx(&harness), left);
    shot(&mut harness, "lists_a_none_chosen");
    undo(&mut harness);
    assert_eq!(*pmx(&harness), before);

    // Нет опустевших морфов — нет и окна.
    row(&mut harness, "2 : сталь", false);
    material_menu(&mut harness, "2 : сталь", &["Удалить"]);
    harness.run();
    press(&mut harness, Role::Button, "Да");
    assert!(harness.query_by_role_and_label(Role::Button, "OK").is_none());
    row(&mut harness, "0 : ткань", false);
    row(&mut harness, "1 : кожа", true);
    material_menu(&mut harness, "0 : ткань", &["Объединить"]);
    harness.run();
    assert_eq!(pmx(&harness).materials.len(), 1);
    assert!(harness.state().selected_all(List::Materials).is_empty());
}

#[test]
fn the_numbers_of_no_material_can_be_copied() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("номер-без-выбора");
    let mut harness = open(&fixture.path, "materials");
    legacy(&mut harness);
    row(&mut harness, "1 : кожа", false);
    row(&mut harness, "1 : кожа", true);
    assert!(harness.state().selected_all(List::Materials).is_empty());
    // Меню открывается и на пустом выборе: щелчок с Ctrl снимает строку, которую выбрала правая кнопка.
    harness.get_by_role_and_label(Role::ListBoxOption, "1 : кожа").click_secondary();
    harness.run();
    harness.state_mut().select(List::Materials, None);
    harness.run();
    let off =
        |h: &Harness<'_, App>, title: &str| h.get_all_by_role_and_label(Role::Button, title).last().unwrap().accesskit_node().is_disabled();
    assert!(off(&harness, "Поднять"));
    assert!(!off(&harness, "Копировать номер"));
}

#[test]
fn the_ambient_caption_works_while_it_follows_diffuse() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("фоновый-подпись", |p| p.materials[0].specular = [0.25, 0.5, 0.75]);
    let mut harness = open(&fixture.path, "materials");
    legacy(&mut harness);
    row(&mut harness, "0 : ткань", false);
    press(&mut harness, Role::CheckBox, "Фоновый-Рассеян");
    shot(&mut harness, "lists_a_material");
    let closed = |h: &Harness<'_, App>, role, name: &str| h.get_by_role_and_label(role, name).accesskit_node().is_disabled();
    assert!(closed(&harness, Role::TextInput, "Фоновый X") && closed(&harness, Role::Button, "Фоновый"));
    assert!(!closed(&harness, Role::Button, "Рассеянный"));
    let menu = |h: &mut Harness<'_, App>, caption: &str, title: &str| {
        h.get_by_label(caption).click_secondary();
        h.run();
        click(h, title);
    };
    menu(&mut harness, "Блик:", "Копировать");
    menu(&mut harness, "Фоновый:", "Вставить вектор");
    assert_eq!(pmx(&harness).materials[0].ambient, [0.25, 0.5, 0.75]);
    // Текст из буфера попадает и в закрытые поля, но только в те, чьё это меню.
    menu(&mut harness, "Фоновый:", "Вставить из буфера");
    harness.event(Event::Paste("0.1, 0.2, 0.3".into()));
    harness.run();
    assert_eq!((pmx(&harness).materials[0].ambient, pmx(&harness).materials[0].diffuse), ([0.1, 0.2, 0.3], [0.0, 0.0, 0.0, 1.0]));
    harness.event(Event::Paste("0.9, 0.9, 0.9".into()));
    harness.run();
    assert_eq!(pmx(&harness).materials[0].ambient, [0.1, 0.2, 0.3]);
}

#[test]
fn the_list_of_shared_toons_remembers_what_was_picked() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("общий-toon", |p| p.materials[1].toon = Toon::Shared(4));
    let mut harness = open(&fixture.path, "materials");
    legacy(&mut harness);
    let picked = |h: &Harness<'_, App>| h.get_by_role_and_label(Role::ComboBox, "Обычный toon").value().unwrap_or_default();
    row(&mut harness, "1 : кожа", false);
    assert_eq!((value(&harness, "Toon"), picked(&harness)), ("toon05.bmp".into(), String::new()));
    pick(&mut harness, "Обычный toon", "toon03.bmp");
    assert_eq!(pmx(&harness).materials[1].toon, Toon::Shared(2));
    row(&mut harness, "0 : ткань", false);
    assert_eq!((value(&harness, "Toon"), picked(&harness)), (String::new(), "toon03.bmp".into()));
}

#[test]
fn the_vertex_tab_stands_as_in_the_original() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("вершины-вид", mixed);
    let mut harness = open(&fixture.path, "vertices");
    legacy(&mut harness);
    row(&mut harness, CORNERS[3], false);
    press(&mut harness, Role::CheckBox, "SDEF");
    let field = |h: &Harness<'_, App>, name: &str| h.get_by_role_and_label(Role::TextInput, name).rect();
    let (edge, first) = (field(&harness, "Толщина контура вершины"), field(&harness, "Вершина X"));
    // Текст отступает от краёв поля на три точки.
    assert_eq!((edge.left() - first.left(), edge.width() + 6.0), (331.0, 25.0));
    shot(&mut harness, "lists_a_sdef");
}

fn material_names(harness: &Harness<'_, App>) -> Vec<String> {
    pmx(harness).materials.iter().map(|m| m.name.clone()).collect()
}

#[test]
fn scattered_rows_move_as_one_block() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("блок-строк", |p| {
        for name in ["сталь", "стекло", "дерево"] {
            p.materials.push(Material { index_count: 0, name: name.into(), ..p.materials[1].clone() });
        }
        p.bones.extend(["рука", "кисть", "палец"].map(|name| Bone { name: name.into(), ..Bone::default() }));
        p.display_frames[0].items = (0..5).map(FrameItem::Bone).collect();
    });
    let mut harness = open(&fixture.path, "materials");
    legacy(&mut harness);
    row(&mut harness, "2 : сталь", false);
    row(&mut harness, "4 : дерево", true);
    press(&mut harness, Role::Button, "Материалы: Поднять");
    assert_eq!(material_names(&harness), ["ткань", "сталь", "дерево", "кожа", "стекло"]);
    assert_eq!(harness.state().selected_all(List::Materials), [1, 2]);
    press(&mut harness, Role::Button, "Материалы: В начало");
    assert_eq!(material_names(&harness), ["сталь", "дерево", "ткань", "кожа", "стекло"]);
    // Первый из выбранных уже наверху: не двигается никто.
    row(&mut harness, "0 : сталь", false);
    row(&mut harness, "3 : кожа", true);
    for button in ["Материалы: Поднять", "Материалы: В начало"] {
        press(&mut harness, Role::Button, button);
        assert_eq!(material_names(&harness), ["сталь", "дерево", "ткань", "кожа", "стекло"]);
    }
    press(&mut harness, Role::Button, "Материалы: Опустить");
    assert_eq!(material_names(&harness), ["дерево", "ткань", "стекло", "сталь", "кожа"]);

    // Второй список ходит по тем же правилам.
    press(&mut harness, Role::Tab, "Контроллеры");
    row(&mut harness, "0 : [Root]", false);
    row(&mut harness, "1 : B1 | голова", false);
    row(&mut harness, "3 : B3 | кисть", true);
    press(&mut harness, Role::Button, "Состав рамки: Опустить");
    assert_eq!(pmx(&harness).display_frames[0].items, [0, 2, 4, 1, 3].map(FrameItem::Bone));
}

#[test]
fn the_last_row_is_chosen_after_pasting() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("вставка-строк");
    let mut harness = open(&fixture.path, "materials");
    legacy(&mut harness);
    row(&mut harness, "0 : ткань", false);
    let text = harness.state().copy_rows().unwrap();
    harness.state_mut().paste_rows(&text);
    harness.run();
    assert_eq!(harness.state().selected_all(List::Materials), [1], "заменён первый, а выбран последний");

    press(&mut harness, Role::Tab, "Вершины");
    row(&mut harness, CORNERS[1], false);
    let text = harness.state().copy_rows().unwrap();
    harness.state_mut().paste_rows(&text);
    harness.run();
    let last = pmx(&harness).vertices.len() - 1;
    assert_eq!(value(&harness, "Вершины: номер"), last.to_string());
    assert_eq!(value(&harness, "Вершина X"), pmx(&harness).vertices[last].position[0].to_string());
}

#[test]
fn a_material_without_its_name_is_copied_from_several() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("без-имени", |p| p.materials[0].memo = "первый".into());
    let mut harness = open(&fixture.path, "materials");
    legacy(&mut harness);
    row(&mut harness, "1 : кожа", false);
    row(&mut harness, "0 : ткань", true);
    harness.get_by_role_and_label(Role::ListBoxOption, "1 : кожа").click_secondary();
    harness.run();
    assert!(harness.get_by_role_and_label(Role::Button, "Копировать").accesskit_node().is_disabled());
    harness.get_by_role_and_label(Role::Button, "Копировать (без имени)").click();
    harness.step();
    assert!(copied(&mut harness).contains("первый"));
}

#[test]
fn the_fields_show_the_vertex_picked_first() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("первая-вершина", mixed);
    let mut harness = open(&fixture.path, "vertices");
    legacy(&mut harness);
    let place = |h: &Harness<'_, App>| (value(h, "Вершина X"), value(h, "Вершина Y"));
    row(&mut harness, CORNERS[2], false);
    assert!(harness.query_by_role_and_label(Role::Link, "Перейти: голова").is_some());
    row(&mut harness, CORNERS[0], true);
    assert_eq!(place(&harness), ("5".into(), "10".into()));
    // Имя кости при нескольких вершинах видно, но никуда не ведёт.
    assert!(harness.query_by_role_and_label(Role::Link, "Перейти: голова").is_none());
    row(&mut harness, CORNERS[2], true);
    assert_eq!(place(&harness), ("-5".into(), "0".into()));

    press(&mut harness, Role::Tab, "Полигоны");
    row(&mut harness, "1 : (0, 2, 3)", false);
    row(&mut harness, "0 : (0, 1, 2)", true);
    assert_eq!(value(&harness, "Вершина грани 2"), "2");
}

#[test]
fn a_pasted_diffuse_row_leaves_ambient_alone() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("рассеянный-ряд", |p| p.materials[0].specular = [0.25, 0.5, 0.75]);
    let mut harness = open(&fixture.path, "materials");
    legacy(&mut harness);
    row(&mut harness, "0 : ткань", false);
    press(&mut harness, Role::CheckBox, "Фоновый-Рассеян");
    let ambient = pmx(&harness).materials[0].ambient;
    for (caption, title) in [("Блик:", "Копировать"), ("Рассеян:", "Вставить вектор (только вход)")]
    {
        harness.get_by_label(caption).click_secondary();
        harness.run();
        click(&mut harness, title);
    }
    let m = &pmx(&harness).materials[0];
    assert_eq!((&m.diffuse[..3], m.ambient), (&[0.25, 0.5, 0.75][..], ambient));
    // Образец меняет оба.
    press(&mut harness, Role::Button, "Рассеянный");
    let square = harness.get_by_role_and_label(Role::Button, "Рассеянный").rect();
    clicks(&mut harness, square.center_bottom() + vec2(60.0, 120.0), 1, Modifiers::NONE, eframe::egui::PointerButton::Primary);
    let m = &pmx(&harness).materials[0];
    assert_ne!(m.ambient, ambient);
    assert_eq!(m.ambient, m.diffuse[..3]);
}

#[test]
fn the_note_of_a_material_grows_with_the_window() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture =
        Fixture::with("примечание-растёт", |p| p.materials[0].memo = (1..60).map(|n| format!("строка {n}\n")).collect());
    let mut harness = open(&fixture.path, "materials");
    legacy(&mut harness);
    row(&mut harness, "0 : ткань", false);
    shot(&mut harness, "lists_a_note");
    // Кнопки стоят сразу под списком, а он растёт вместе с окном; в старом окне их верх был на 288-й точке.
    let button = harness.get_by_role_and_label(Role::Button, "Материалы: В начало").rect();
    let sphere = harness.get_by_role_and_label(Role::TextInput, "Сфера").rect();
    let extra = button.top() - sphere.top() - (288.0 - 249.0);
    assert!(extra > 50.0, "{extra}");
    // Белое поле тянется вниз на столько же. Между строк текста пробуем место справа от него.
    let picture = harness.render().unwrap();
    let probe = |y: f32| picture.get_pixel(sphere.left() as u32 + 300, y as u32).0;
    assert_eq!(probe(sphere.top() + 28.0 + 12.0 + extra)[..3], [255, 255, 255]);
}

#[test]
fn the_texture_window_lists_the_editors_from_the_file() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("редакторы", |p| {
        p.textures.push("ткань.png".into());
        p.materials[0].texture = 0;
    });
    let settings = fixture.dir.join("settings.json");
    pmx_app::settings::Settings { welcomed: true, ..Default::default() }.save(&settings).unwrap();
    let list = fixture.dir.join("TexEdit.txt");
    let names = |harness: &mut Harness<'_, App>, wanted: bool| {
        harness.state_mut().select_many(List::Materials, &[0]);
        run(harness, "Просмотр текстуры…");
        press(harness, Role::Button, "Правка");
        assert!(harness.query_by_role_and_label(Role::Button, "Открыть в редакторе").is_some());
        assert_eq!(harness.query_by_role_and_label(Role::Button, "PaintDotNet").is_some(), wanted);
        assert_eq!(harness.query_by_role_and_label(Role::Button, "mspaint").is_some(), wanted);
    };
    let mut harness = open_with_settings(&fixture.path, &settings);
    legacy(&mut harness);
    names(&mut harness, false);
    // Файла не было: он появился с одним Paint.
    assert!(std::fs::read_to_string(&list).unwrap().lines().any(|line| line == "mspaint.exe"));
    drop(harness);

    pmx_app::settings::Settings { welcomed: true, ..Default::default() }.save(&settings).unwrap();
    std::fs::write(&list, ";примечание\r\nC:\\Paint.NET\\PaintDotNet.exe\r\nmspaint.exe\r\n").unwrap();
    let mut harness = open_with_settings(&fixture.path, &settings);
    legacy(&mut harness);
    names(&mut harness, true);
    shot(&mut harness, "lists_a_editors");
}
