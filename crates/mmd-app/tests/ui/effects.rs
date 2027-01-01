//! Прежний вид Sabi Dance ведёт себя как MMD: effects.
#![cfg(windows)]

use std::collections::BTreeMap;

use super::*;
use eframe::egui::accesskit::Toggled;

const PLAIN: &str = "float4x4 m : WORLDVIEWPROJECTION;\nfloat4 VS(float4 p : POSITION) : POSITION { return mul(p, m); }\n\
    float4 PS() : COLOR { return float4(0, 1, 0, 1); }\n\
    technique T < string MMDPass = \"object\"; > { pass P { VertexShader = compile vs_2_0 VS(); PixelShader = compile ps_2_0 PS(); } }\n\
    technique S < string MMDPass = \"object_ss\"; > { pass P { VertexShader = compile vs_2_0 VS(); PixelShader = compile ps_2_0 PS(); } }\n";
const MODEL: &str = "образец.pmx";
const PARTS: &str = "показать по материалам";

/// Сцена с моделью, у которой есть эффект, и открытым окном назначений.
fn mapping(folder: &Folder, look: Look) -> Harness<'static, App> {
    let mut h = with_model(folder, look);
    h.state_mut().studio_mut().project.settings.size = [320, 180];
    std::fs::write(folder.file("зелёный.fx"), PLAIN).unwrap();
    throw(&mut h, &folder.file("зелёный.fx"));
    run(&mut h, Command::EffectMapping);
    h
}

fn throw(h: &mut Harness<App>, path: &Path) {
    let ctx = h.ctx.clone();
    h.state_mut().open_file(path, &ctx);
    wait(h);
}

/// Эффект всего кадра: `order` — «preprocess» или «postprocess».
fn scene_effect(order: &str) -> String {
    format!(
        "float Script : STANDARDSGLOBAL < string ScriptClass = \"scene\"; string ScriptOrder = \"{order}\"; > = 0.8;\n\
        float4 VS(float4 p : POSITION) : POSITION {{ return p; }}\nfloat4 PS() : COLOR {{ return float4(0, 1, 0, 1); }}\n\
        technique T {{ pass P {{ VertexShader = compile vs_2_0 VS(); PixelShader = compile ps_2_0 PS(); }} }}\n"
    )
}

/// Аксессуар из одного треугольника.
fn accessory(h: &mut Harness<App>, folder: &Folder, name: &str) {
    std::fs::write(folder.file(name), "xof 0303txt 0032\nMesh { 3; 0;0;0;, 0;1;0;, 1;0;0;; 1; 3;0,1,2;; }\n").unwrap();
    throw(h, &folder.file(name));
}

fn step(h: &mut Harness<App>) {
    (0..4).for_each(|_| h.step());
}

/// Строка списка окна по имени: «(default)», файл объекта или «|-- 0: материал».
fn row(h: &Harness<App>, name: &str) -> Rect {
    let found = h.query_all_by_role(Role::Button).find(|n| n.accesskit_node().label().is_some_and(|l| l.starts_with(name)));
    found.unwrap_or_else(|| panic!("нет строки {name}")).rect()
}

fn label(h: &Harness<App>, name: &str) -> String {
    let all = h.query_all_by_role(Role::Button).filter_map(|n| n.accesskit_node().label());
    all.into_iter().find(|l| l.starts_with(name)).unwrap_or_else(|| panic!("нет строки {name}")).to_string()
}

fn press(h: &mut Harness<App>, at: Pos2, button: egui::PointerButton, modifiers: Modifiers) {
    h.hover_at(at);
    h.step();
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton { pos: at, button, pressed, modifiers });
        h.step();
    }
    step(h);
}

/// Выбрать строки по очереди: первую — щелчком, остальные — с Ctrl.
fn pick(h: &mut Harness<App>, names: &[&str]) {
    for (i, name) in names.iter().enumerate() {
        let modifiers = if i == 0 { Modifiers::NONE } else { Modifiers::COMMAND };
        // Ближе к правому краю, мимо галочки; двух щелчков подряд быть не должно.
        let at = row(h, name).right_center() - vec2(20.0 + 10.0 * i as f32, 0.0);
        h.event(egui::Event::ModifiersChanged(modifiers));
        press(h, at, egui::PointerButton::Primary, modifiers);
        h.event(egui::Event::ModifiersChanged(Modifiers::NONE));
        (0..30).for_each(|_| h.step());
    }
}

fn is_part(name: &str) -> bool {
    name.starts_with("|-- ") || name.starts_with("`-- ")
}

fn ticks(h: &Harness<App>) -> Vec<(String, bool)> {
    let all = h.query_all_by_role(Role::CheckBox).map(|n| n.accesskit_node());
    let all = all.filter_map(|n| Some((n.label()?.to_string(), n.toggled()? == Toggled::True)));
    all.filter(|(name, _)| name.ends_with(".x") || name == MODEL || is_part(name)).collect()
}

fn tick(h: &mut Harness<App>, name: &str) {
    h.get_by_role_and_label(Role::CheckBox, name).click();
    step(h);
}

/// Пункт меню «правка».
fn edit(h: &mut Harness<App>, item: &str) {
    menu(h, "правка(E)", item);
}

/// Пункт меню окна; буква в скобках после него не называется.
fn menu(h: &mut Harness<App>, menu: &str, item: &str) {
    click(h, menu);
    step(h);
    assert!(able(h, item), "{item}");
    click(h, &label(h, &format!("{item}(")));
    step(h);
}

/// Можно ли выбрать этот пункт открытого меню.
fn able(h: &Harness<App>, item: &str) -> bool {
    let name = label(h, &format!("{item}("));
    !h.get_by_role_and_label(Role::Button, &name).accesskit_node().is_disabled()
}

/// Бросить файлы на место окна программы.
fn drop_files(h: &mut Harness<App>, at: Pos2, paths: &[&Path]) {
    h.hover_at(at);
    h.step();
    h.input_mut().dropped_files = paths.iter().map(|p| Arc::new(menus::Dropped(p.to_path_buf())) as _).collect();
    step(h);
}

fn can_apply(h: &Harness<App>) -> bool {
    !h.get_by_role_and_label(Role::Button, "применить").accesskit_node().is_disabled()
}

fn says(h: &Harness<App>, text: &str) -> bool {
    h.query_all_by_label_contains(text).next().is_some()
}

fn answer(h: &mut Harness<App>, path: &Path) {
    h.state_mut().answer = Some(path.to_owned());
}

/// Правка видна сразу, «применить» её закрепляет, а «отмена» возвращает последнее закреплённое.
#[test]
fn an_edit_is_seen_at_once_and_cancel_returns_what_was_applied() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("эффект сразу");
    let mut h = mapping(&folder, Look::Legacy);
    let all = green(&mut h, &folder);
    assert!(all > 1000, "{all}");
    assert!(!can_apply(&h));
    tick(&mut h, MODEL);
    assert_eq!(green(&mut h, &folder), 0, "галочка действует сразу");
    assert!(can_apply(&h));
    click(&mut h, "отмена");
    assert_eq!(green(&mut h, &folder), all, "«отмена» вернула");

    // После «применить» возвращается уже скрытая модель.
    run(&mut h, Command::EffectMapping);
    tick(&mut h, MODEL);
    click(&mut h, "применить");
    step(&mut h);
    assert!(!can_apply(&h));
    tick(&mut h, MODEL);
    assert_eq!(green(&mut h, &folder), all);
    h.key_press(egui::Key::Escape);
    step(&mut h);
    assert_eq!(green(&mut h, &folder), 0, "Esc — та же «отмена»");

    // «закрыть» в меню правки оставляет.
    run(&mut h, Command::EffectMapping);
    tick(&mut h, MODEL);
    menu(&mut h, "файл(F)", "закрыть");
    assert!(h.query_by_label("применить").is_none(), "окно закрылось");
    assert_eq!(green(&mut h, &folder), all, "правка осталась");
}

/// Отмена не мешает тому, что случилось со сценой, пока окно открыто.
#[test]
fn cancel_keeps_new_objects_and_notices_saving() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("отмена и сцена");
    let mut h = mapping(&folder, Look::Legacy);
    tick(&mut h, MODEL);
    std::fs::write(folder.file("новый.fx"), PLAIN).unwrap();
    accessory(&mut h, &folder, "новый.x");
    assert!(h.state_mut().save_project(&folder.file("сцена.pmm")));
    step(&mut h);
    click(&mut h, "отмена");
    assert!(h.state().is_dirty(), "в файле модель скрыта, а в сцене уже нет");
    run(&mut h, Command::EffectMapping);
    assert!(label(&h, "новый.x").ends_with("новый.fx"), "{}", label(&h, "новый.x"));
}

/// В новом виде правки по-прежнему ждут «применить».
#[test]
fn the_new_look_still_waits_for_apply() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("эффект потом");
    let mut h = mapping(&folder, Look::Modern);
    let all = green(&mut h, &folder);
    assert!(all > 1000);
    tick(&mut h, MODEL);
    assert_eq!(ticks(&h), [(MODEL.to_owned(), false)]);
    assert_eq!(green(&mut h, &folder), all, "без «применить» сцена прежняя");
    click(&mut h, "применить");
    assert_eq!(green(&mut h, &folder), 0);
}

/// Окно одно: второй вызов его не сбрасывает и второго не открывает.
#[test]
fn the_window_is_not_opened_twice() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("одно окно");
    let mut h = mapping(&folder, Look::Legacy);
    tick(&mut h, MODEL);
    run(&mut h, Command::EffectMapping);
    step(&mut h);
    assert_eq!(h.query_all_by_label("применить").count(), 1);
    assert!(can_apply(&h), "правки остались");
    click(&mut h, "отмена");
    assert_eq!(ticks(&h), []);
    run(&mut h, Command::EffectsLog);
    run(&mut h, Command::EffectsLog);
    assert_eq!(h.query_all_by_label("закрыть").count(), 2, "крестик и кнопка");
}

/// Правая кнопка открывает меню «правка» у строки и на пустом месте.
#[test]
fn the_edit_menu_opens_on_a_right_click() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("правая кнопка");
    let mut h = mapping(&folder, Look::Legacy);
    let line = row(&h, MODEL);
    press(&mut h, line.right_center() - vec2(20.0, 0.0), egui::PointerButton::Secondary, Modifiers::NONE);
    shot_of(&mut h, "эффекты-меню");
    click(&mut h, "убрать эффект(N)");
    step(&mut h);
    assert!(label(&h, MODEL).ends_with("(none)"), "строка под курсором выбрана: {}", label(&h, MODEL));
    press(&mut h, line.center_bottom() + vec2(0.0, 60.0), egui::PointerButton::Secondary, Modifiers::NONE);
    assert!(!able(&h, "назначить файл эффекта"), "мимо строк ничего не выбрано");
    // Esc закрывает меню, а не окно.
    h.key_press(egui::Key::Escape);
    step(&mut h);
    assert!(h.query_by_label("применить").is_some());
    assert!(h.query_by_role_and_label(Role::Button, "назначить файл эффекта(F)").is_none());
    // Букву в скобках можно нажать.
    press(&mut h, line.right_center() - vec2(20.0, 0.0), egui::PointerButton::Secondary, Modifiers::NONE);
    h.key_press(egui::Key::H);
    step(&mut h);
    assert!(!ticks(&h)[0].1, "скрыть или показать(H)");
    assert!(h.query_by_role_and_label(Role::Button, "назначить файл эффекта(F)").is_none());
}

/// Галочка меняет всё выбранное и выбора не сбивает, а «скрыть или показать» ведёт всех в одну сторону.
#[test]
fn ticks_change_everything_picked() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("галочки");
    let mut h = with_model(&folder, Look::Legacy);
    accessory(&mut h, &folder, "а.x");
    accessory(&mut h, &folder, "б.x");
    run(&mut h, Command::EffectMapping);
    let state = |h: &Harness<App>| {
        let all: BTreeMap<String, bool> = ticks(h).into_iter().collect();
        [MODEL, "а.x", "б.x"].map(|name| all[name])
    };
    assert_eq!(state(&h), [true; 3]);
    pick(&mut h, &["а.x", "б.x"]);
    tick(&mut h, "а.x");
    assert_eq!(state(&h), [true, false, false]);
    tick(&mut h, MODEL);
    assert_eq!(state(&h), [false, false, false], "невыбранная строка меняется одна");
    tick(&mut h, "б.x");
    assert_eq!(state(&h), [false, true, true], "выбор прежний");

    // Хоть кто-то виден — скрываются все, иначе все показываются.
    pick(&mut h, &["а.x", MODEL]);
    edit(&mut h, "скрыть или показать");
    assert_eq!(state(&h), [false, false, true]);
    edit(&mut h, "скрыть или показать");
    assert_eq!(state(&h), [true, true, true]);
}

/// Материал, которому вернули вид объекта, снова следует за ним, а сказанное о материале важнее.
#[test]
fn a_material_is_shown_apart_from_its_object() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("материалы");
    let mut h = mapping(&folder, Look::Legacy);
    pick(&mut h, &[MODEL]);
    edit(&mut h, PARTS);
    let part = ticks(&h)[1].0.clone();
    assert!(part.starts_with("|-- 0: ") || part.starts_with("`-- 0: "), "{part}");
    let all = green(&mut h, &folder);
    tick(&mut h, MODEL);
    assert!(ticks(&h).iter().all(|t| !t.1), "материалы следуют за моделью");
    tick(&mut h, &part);
    assert_eq!(ticks(&h)[..2], [(MODEL.to_owned(), false), (part.clone(), true)]);
    assert!(green(&mut h, &folder) > 0, "показан один материал скрытой модели");
    tick(&mut h, &part);
    tick(&mut h, MODEL);
    assert!(ticks(&h).iter().all(|t| t.1), "и снова следуют");
    assert_eq!(green(&mut h, &folder), all);
}

/// «показать по материалам» — с отметкой; снятая отметка убирает и назначенное материалам.
#[test]
fn hiding_materials_forgets_what_was_given_to_them() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("по материалам");
    let mut h = mapping(&folder, Look::Legacy);
    let marked = format!("✔ {PARTS}(E)");
    pick(&mut h, &["(default)"]);
    edit(&mut h, PARTS);
    assert_eq!(ticks(&h).len(), 1, "у «для всех» материалов нет");
    pick(&mut h, &[MODEL]);
    edit(&mut h, PARTS);
    let part = ticks(&h)[1].0.clone();
    pick(&mut h, &[&part]);
    edit(&mut h, "убрать эффект");
    tick(&mut h, &part);
    assert!(label(&h, &part).ends_with("(none)"));
    click(&mut h, "правка(E)");
    step(&mut h);
    shot_of(&mut h, "эффекты-материалы");
    click(&mut h, &marked);
    step(&mut h);
    assert_eq!(ticks(&h).len(), 1);
    pick(&mut h, &[MODEL]);
    edit(&mut h, PARTS);
    assert!(label(&h, &part).ends_with("зелёный.fx"), "{}", label(&h, &part));
    assert!(ticks(&h).iter().all(|t| t.1));
}

/// Эффект всего кадра объекту не назначить, и сломанный тоже.
#[test]
fn scene_effects_cannot_be_given_to_an_object() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("отказ");
    let mut h = mapping(&folder, Look::Legacy);
    std::fs::write(folder.file("после.fx"), scene_effect("postprocess")).unwrap();
    std::fs::write(folder.file("до.fx"), scene_effect("preprocess")).unwrap();
    std::fs::write(folder.file("сломан.fx"), "это не эффект").unwrap();
    std::fs::write(folder.file("другой.fx"), PLAIN).unwrap();
    pick(&mut h, &[MODEL]);
    for (file, words) in [
        ("после.fx", "Эффект после кадра назначить нельзя"),
        ("до.fx", "Эффект до кадра назначить нельзя"),
        ("сломан.fx", "Не удалось загрузить файл эффекта:"),
    ] {
        answer(&mut h, &folder.file(file));
        edit(&mut h, "назначить файл эффекта");
        assert!(says(&h, words), "{file}");
        h.key_press(egui::Key::Enter);
        step(&mut h);
        assert!(!says(&h, words));
        assert!(label(&h, MODEL).ends_with("зелёный.fx"), "{file}: {}", label(&h, MODEL));
    }
    answer(&mut h, &folder.file("другой.fx"));
    edit(&mut h, "назначить файл эффекта");
    assert!(label(&h, MODEL).ends_with("другой.fx"));
    // Брошенный в окно файл проверяется так же.
    throw(&mut h, &folder.file("после.fx"));
    assert!(says(&h, "Эффект после кадра назначить нельзя"));
    assert!(label(&h, MODEL).ends_with("другой.fx"));
}

/// Список идёт в порядке рисования, а объекты с эффектом кадра — последними.
#[test]
fn objects_are_listed_in_the_order_of_drawing() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("порядок эффектов");
    let mut h = with_model(&folder, Look::Legacy);
    std::fs::write(folder.file("после.fx"), scene_effect("postprocess")).unwrap();
    std::fs::write(folder.file("до.fx"), scene_effect("preprocess")).unwrap();
    for name in ["после.x", "до.x", "перед.x", "поверх.x"] {
        accessory(&mut h, &folder, name);
    }
    h.state_mut().studio_mut().project.settings.accessories_after = 3;
    green(&mut h, &folder);
    run(&mut h, Command::EffectMapping);
    let names: Vec<String> = ticks(&h).into_iter().map(|t| t.0).collect();
    assert_eq!(names, ["перед.x", MODEL, "поверх.x", "до.x", "после.x"]);
}

/// О том, чего в файле назначений не нашлось, говорится словами MME.
#[test]
fn what_a_mapping_lacks_is_named() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("чего нет");
    let mut h = mapping(&folder, Look::Legacy);
    accessory(&mut h, &folder, "чужой.x");
    let path = folder.file("назначения.emm");
    let text = |version: &str| {
        format!(
            "[Info]\r\nVersion = {version}\r\n\r\n[Object]\r\nPmd1 = {MODEL}\r\n\r\n[Effect]\r\nDefault = none\r\n\
            Pmd1 = нет.fx\r\nPmd1[0] = тоже.fx\r\nPmd1[1] = нет.fx\r\n"
        )
    };
    std::fs::write(&path, text("4")).unwrap();
    throw(&mut h, &path);
    assert!(says(&h, "не знает файлов EMM такого вида"));
    assert!(!says(&h, "Этих файлов эффектов нет:"), "ничего не прочитано");
    h.key_press(egui::Key::Enter);
    step(&mut h);
    assert!(label(&h, MODEL).ends_with("зелёный.fx"));

    std::fs::write(&path, text("3")).unwrap();
    answer(&mut h, &path);
    menu(&mut h, "файл(F)", "открыть назначения сцены");
    let first = h.query_all_by_label_contains("Не удалось загрузить назначение").next().unwrap().accesskit_node().value();
    let first = first.or_else(|| h.query_all_by_label_contains("Не удалось загрузить назначение").next()?.accesskit_node().label());
    let first = first.unwrap();
    assert!(first.starts_with(&path.display().to_string()) && first.ends_with("\n\n  чужой.x"), "{first}");
    h.key_press(egui::Key::Enter);
    step(&mut h);
    assert!(says(&h, "Этих файлов эффектов нет:"));
    let list = h.query_all_by_label_contains("Этих файлов").next().unwrap();
    let list = list.accesskit_node().value().or_else(|| list.accesskit_node().label()).unwrap();
    assert_eq!(list.lines().skip(2).count(), 2, "каждый файл один раз: {list}");
    h.key_press(egui::Key::Enter);
    step(&mut h);
    shot_of(&mut h, "эффекты-материалы раскрыты");
    assert!(ticks(&h).iter().any(|t| is_part(&t.0)), "материалы раскрыты");
}

/// Правило `main_default` рисует объект тем, что он принёс с собой, что бы ни назначили ему в основном кадре.
#[test]
fn main_default_is_what_the_object_brought_itself() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("main_default");
    let mut h = with_model(&folder, Look::Legacy);
    h.state_mut().studio_mut().project.settings.size = [320, 180];
    std::fs::write(folder.file(MODEL).with_extension("fx"), PLAIN).unwrap();
    std::fs::write(
        folder.file("кадр.fx"),
        "float Script : STANDARDSGLOBAL < string ScriptClass = \"scene\"; string ScriptOrder = \"postprocess\"; > = 0.8;\n\
        texture Side : OFFSCREENRENDERTARGET < float2 ViewPortRatio = {1, 1}; string DefaultEffect = \"self=hide; *=Main_Default;\"; >;\n\
        sampler S = sampler_state { texture = <Side>; };\n\
        struct V { float4 p : POSITION; float2 uv : TEXCOORD0; };\n\
        V VS(float4 p : POSITION, float2 uv : TEXCOORD0) { V o; o.p = p; o.uv = uv; return o; }\n\
        float4 PS(float2 uv : TEXCOORD0) : COLOR { return float4(tex2D(S, uv).rgb, 1); }\n\
        technique T < string Script = \"ScriptExternal=Color;Pass=P;\"; > { pass P < string Script = \"Draw=Buffer;\"; >\n\
        { ZEnable = false; VertexShader = compile vs_2_0 VS(); PixelShader = compile ps_2_0 PS(); } }\n",
    )
    .unwrap();
    accessory(&mut h, &folder, "кадр.x");
    let all = green(&mut h, &folder);
    assert!(all > 1000, "в основном кадре модель без эффекта, а в стороннем — со своим: {all}");
    let project = folder.file("сцена.pmm");
    assert!(h.state_mut().save_project(&project));
    let emm = pmx_effect::read_emm(&std::fs::read(project.with_extension("emm")).unwrap());
    let model = &emm.objects.iter().find(|(_, file)| file.ends_with(MODEL)).unwrap().0;
    assert_eq!(emm.main.row(model, None).and_then(|e| e.effect.clone()), Some(None));
    let own = emm.asides[0].table.row(model, None).and_then(|e| e.effect.clone()).flatten();
    assert!(own.is_some_and(|p| p.ends_with("образец.fx")), "{:?}", emm.asides);
}

/// Из файла с ошибкой MME не берёт ничего и говорит, что в нём не так; новый вид берёт, что понял.
#[test]
fn a_broken_mapping_is_refused_whole() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("плохой emm");
    let mut h = mapping(&folder, Look::Legacy);
    let path = folder.file("плохой.emm");
    let text = format!("[Info]\r\nVersion = 3\r\n[Object]\r\nPmd1 = {MODEL}\r\n[Effect]\r\nDefault = none\r\nPmd1 = none\r\n");
    for (broken, words) in [
        (format!("{text}мусор\r\n"), "(строка 8):\n  мусор"),
        (text.replace("Default = none\r\n", ""), "([Effect]):\n  нет ключа «Default»"),
        (format!("{text}Pmd5 = none\r\n"), "неизвестный объект «Pmd5»"),
    ] {
        std::fs::write(&path, broken).unwrap();
        throw(&mut h, &path);
        assert!(says(&h, words), "{words}");
        shot_of(&mut h, "эффекты-плохой-emm");
        h.key_press(egui::Key::Enter);
        step(&mut h);
        assert!(label(&h, MODEL).ends_with("зелёный.fx"), "назначения прежние: {}", label(&h, MODEL));
    }
    std::fs::write(&path, &text).unwrap();
    throw(&mut h, &path);
    assert!(label(&h, MODEL).ends_with("(none)"), "{}", label(&h, MODEL));

    std::fs::write(&path, format!("{text}мусор\r\n")).unwrap();
    let mut h = mapping(&folder, Look::Modern);
    let all = green(&mut h, &folder);
    throw(&mut h, &path);
    assert!(all > 1000 && green(&mut h, &folder) == 0);
}

/// MME пишет назначения при каждом сохранении проекта, даже когда ничего не назначено.
#[test]
fn a_mapping_is_saved_even_when_it_is_empty() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("пустой emm");
    for (look, written) in [(Look::Legacy, true), (Look::Modern, false)] {
        let mut h = with_model(&folder, look);
        let project = folder.file(if written { "старый.pmm" } else { "новый.pmm" });
        assert!(h.state_mut().save_project(&project));
        assert_eq!(project.with_extension("emm").is_file(), written);
    }
}

/// Притяжения без направления нет, и нули остаются нулями: и при счёте физики, и при правке в окне.
#[test]
fn gravity_without_a_direction_stays_so() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("притяжение без направления");
    for (look, noisy) in [(Look::Legacy, false), (Look::Legacy, true), (Look::Modern, false)] {
        let mut h = with_model(&folder, look);
        let project = &mut h.state_mut().studio_mut().project;
        project.settings.physics = mmd_scene::PhysicsMode::Anytime;
        project.gravity_now.direction = [0.0; 3].into();
        project.gravity_now.noisy = noisy;
        step(&mut h);
        assert_eq!(h.state().studio().project.gravity_now.direction, Vec3::ZERO, "{look:?}, дрожит: {noisy}");
    }
    let mut h = with_model(&folder, Look::Legacy);
    h.state_mut().studio_mut().project.settings.physics = mmd_scene::PhysicsMode::Never;
    run(&mut h, Command::Gravity);
    enter(&mut h, "направление Y", "0");
    assert_eq!(h.state().studio().project.gravity_now.direction, Vec3::ZERO);
}

/// Файл модели помнит видимость, заданную прямо.
#[test]
fn a_model_mapping_keeps_visibility() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("видимость в emd");
    let mut h = mapping(&folder, Look::Legacy);
    pick(&mut h, &[MODEL]);
    edit(&mut h, PARTS);
    let part = ticks(&h)[1].0.clone();
    tick(&mut h, MODEL);
    tick(&mut h, &part);
    let path = folder.file("видимость.emd");
    let file = |h: &mut Harness<App>, item: &str| {
        answer(h, &path);
        pick(h, &[MODEL]);
        menu(h, "файл(F)", item);
    };
    file(&mut h, "сохранить назначения модели");
    let emd = pmx_effect::read_emd(&std::fs::read(&path).unwrap());
    assert_eq!(emd.shown, BTreeMap::from([(None, false), (Some(0), true)]));
    tick(&mut h, MODEL);
    assert!(ticks(&h).iter().all(|t| t.1));
    file(&mut h, "открыть назначения модели");
    assert_eq!(ticks(&h)[..2], [(MODEL.to_owned(), false), (part, true)]);
}

/// На окно бросают назначения сцены или эффект для выбранных строк; остальное MME не берёт.
#[test]
fn files_are_dropped_on_the_window() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("бросить на окно");
    let mut h = mapping(&folder, Look::Legacy);
    accessory(&mut h, &folder, "а.x");
    std::fs::write(folder.file("другой.fxm"), PLAIN).unwrap();
    std::fs::write(folder.file("чужое.txt"), "").unwrap();
    std::fs::write(folder.file("назначения.emm"), format!("[Info]\r\nVersion = 3\r\n\r\n[Object]\r\nPmd1 = {MODEL}\r\nAcs2 = а.x\r\n\r\n[Effect]\r\nDefault = none\r\nPmd1 = none\r\nAcs2 = зелёный.fx\r\n")).unwrap();
    let at = row(&h, MODEL).center();
    let (other, text, emm) = (folder.file("другой.fxm"), folder.file("чужое.txt"), folder.file("назначения.emm"));
    drop_files(&mut h, at, &[&other]);
    assert!(label(&h, MODEL).ends_with("зелёный.fx"), "ничего не выбрано");
    pick(&mut h, &["а.x"]);
    drop_files(&mut h, at, &[&other]);
    assert!(label(&h, "а.x").ends_with("другой.fxm"), "{}", label(&h, "а.x"));
    assert!(label(&h, MODEL).ends_with("зелёный.fx"), "эффект достаётся выбранным, а не модели");
    for (files, words) in [(vec![&*other, &*emm], "Можно бросить только один файл."), (vec![&*text], "Бросьте файл .fx или .emm.")]
    {
        drop_files(&mut h, at, &files);
        assert!(says(&h, words), "{words}");
        h.key_press(egui::Key::Enter);
        step(&mut h);
    }
    drop_files(&mut h, at, &[&emm]);
    wait(&mut h);
    assert!(label(&h, "а.x").ends_with("зелёный.fx") && label(&h, MODEL).ends_with("(none)"), "{}", label(&h, MODEL));
    // Мимо окна файл по-прежнему достаётся самой программе.
    let other = folder.file("мимо.fx");
    std::fs::write(&other, PLAIN).unwrap();
    drop_files(&mut h, pos2(5.0, 5.0), &[&other]);
    wait(&mut h);
    assert!(label(&h, MODEL).ends_with("мимо.fx"), "{}", label(&h, MODEL));
}

/// Назначения модели читаются для всех выбранных объектов, а пишутся для одного.
#[test]
fn a_model_mapping_is_read_for_everything_picked() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("emd многим");
    let mut h = mapping(&folder, Look::Legacy);
    accessory(&mut h, &folder, "а.x");
    let path = folder.file("общее.emd");
    std::fs::write(&path, "[Info]\r\nVersion = 3\r\n\r\n[Effect]\r\nObj = нет.fx\r\n").unwrap();
    pick(&mut h, &["(default)"]);
    click(&mut h, "файл(F)");
    step(&mut h);
    assert!(!able(&h, "открыть назначения модели"), "«для всех» — не объект");
    h.key_press(egui::Key::Escape);
    step(&mut h);
    pick(&mut h, &[MODEL, "а.x"]);
    click(&mut h, "файл(F)");
    step(&mut h);
    assert!(able(&h, "открыть назначения модели") && !able(&h, "сохранить назначения модели"));
    h.key_press(egui::Key::Escape);
    step(&mut h);
    answer(&mut h, &path);
    menu(&mut h, "файл(F)", "открыть назначения модели");
    assert!(says(&h, "Этих файлов эффектов нет:"), "и говорится об этом один раз");
    h.key_press(egui::Key::Enter);
    step(&mut h);
    assert!(!says(&h, "Этих файлов эффектов нет:"));
    for name in [MODEL, "а.x"] {
        assert!(label(&h, name).ends_with("нет.fx"), "{}", label(&h, name));
    }
}

/// Кнопка «закрыть» под длинным текстом: крестик называется так же, но стоит выше.
fn close_text(h: &mut Harness<App>) {
    let all = h.query_all_by_label("закрыть").map(|n| n.rect().center());
    let button = all.max_by(|a, b| a.y.total_cmp(&b.y)).unwrap();
    press(h, button, egui::PointerButton::Primary, Modifiers::NONE);
}

/// «сервис» показывает код эффекта и выключает проверку видеокартой; журнал рассказывает всё с запуска.
#[test]
fn effects_are_disassembled_and_logged() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("журнал MME");
    let mut h = mapping(&folder, Look::Legacy);
    let all = green(&mut h, &folder);
    click(&mut h, "сервис(T)");
    step(&mut h);
    assert!(!able(&h, "код эффекта"), "ничего не выбрано");
    h.key_press(egui::Key::S);
    step(&mut h);
    assert!(h.state().settings().effects_unchecked);
    assert_eq!(green(&mut h, &folder), all);
    pick(&mut h, &[MODEL]);
    click(&mut h, "сервис(T)");
    step(&mut h);
    assert!(says(&h, "✔ не проверять видеокартой(S)"));
    shot_of(&mut h, "эффекты-сервис");
    click(&mut h, "код эффекта(D)");
    step(&mut h);
    assert!(says(&h, "код эффекта"));
    shot_of(&mut h, "эффекты-код");
    close_text(&mut h);
    assert!(!says(&h, "код эффекта") && says(&h, "применить"), "закрылось только верхнее окно");

    edit(&mut h, "убрать эффект");
    green(&mut h, &folder);
    std::fs::write(folder.file("сломан.fx"), "это не эффект").unwrap();
    std::fs::write(folder.file("новый[сломан.fx].x"), "xof 0303txt 0032\nMesh { 3; 0;0;0;, 0;1;0;, 1;0;0;; 1; 3;0,1,2;; }\n").unwrap();
    throw(&mut h, &folder.file("новый[сломан.fx].x"));
    assert!(label(&h, "новый[").ends_with("сломан.fx"), "эффект назван в скобках");
    green(&mut h, &folder);
    step(&mut h);
    assert!(says(&h, "Не удалось загрузить файл эффекта:"));
    h.key_press(egui::Key::Enter);
    step(&mut h);
    let (good, bad) = (folder.file("зелёный.fx"), folder.file("сломан.fx"));
    let log = h.state().effect_log().to_owned();
    let order = [
        "MikuMikuEffect  ver.0.37\n\nDevice: HAL: ".to_owned(),
        "\nShaderVersion: vs_".to_owned(),
        format!("\n\nLoading effect file: {}\ndone.\n\n", good.display()),
        format!("Unload effect file: {}\n\n", good.display()),
        format!("Loading effect file: {}\n", bad.display()),
    ];
    order.iter().fold(0, |from, words| from + log[from..].find(words.as_str()).unwrap_or_else(|| panic!("нет {words:?} в {log}")));
    click(&mut h, "ОК");
    step(&mut h);
    run(&mut h, Command::EffectsLog);
    step(&mut h);
    shot_of(&mut h, "эффекты-журнал");
    close_text(&mut h);
    assert!(h.query_by_label("MMEffect Log").is_none() && h.query_by_label("закрыть").is_none());

    run(&mut h, Command::AboutEffects);
    step(&mut h);
    assert!(says(&h, "MikuMikuEffect ver0.37 in MikuMikuDance"));
}

/// Материал назван на языке программы, а безымянный — по номеру.
#[test]
fn materials_are_branches_of_their_object() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("ветки");
    let mut h = mapping(&folder, Look::Legacy);
    pick(&mut h, &[MODEL]);
    edit(&mut h, PARTS);
    shot_of(&mut h, "эффекты-ветки");
    let parts: Vec<String> = ticks(&h).into_iter().map(|t| t.0).filter(|t| is_part(t)).collect();
    let studio = h.state().studio();
    let materials = &studio.project.models[0].asset.pmx.materials;
    assert_eq!(parts.len(), materials.len());
    for (i, (part, m)) in parts.iter().zip(materials).enumerate() {
        let name = if m.name_en.is_empty() { format!("часть{i}") } else { m.name_en.clone() };
        let sign = if i + 1 == materials.len() { "`--" } else { "|--" };
        assert_eq!(*part, format!("{sign} {i}: {name}"));
    }
}

/// Счётчик кадров стоит на своих местах: пока секунда не набралась — словами, потом синими знаками со светлой тенью.
#[test]
fn frames_are_counted_as_in_mmd() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("счётчик кадров");
    let mut h = mapping(&folder, Look::Legacy);
    click(&mut h, "отмена");
    if !h.state().studio().project.settings.information {
        run(&mut h, Command::Information);
    }
    step(&mut h);
    let blue = |h: &mut Harness<App>, name: &str| {
        shot_of(h, name);
        let image = h.render().unwrap();
        let found = image
            .enumerate_pixels()
            .filter(|(x, y, p)| (442..620).contains(x) && (680..722).contains(y) && p.0[2] > 200 && p.0[0] < 60 && p.0[1] < 60);
        let columns: Vec<u32> = found.map(|(x, ..)| x - 442).collect();
        (columns.iter().min().copied(), columns.iter().max().copied())
    };
    let words = blue(&mut h, "счётчик-слова");
    assert!(words.0.is_some_and(|x| (25..50).contains(&x)), "{words:?}");
    let begun = std::time::Instant::now();
    while begun.elapsed().as_secs_f32() < 2.3 {
        h.step();
    }
    let number = blue(&mut h, "счётчик-число");
    assert!(number.0.is_some_and(|x| (15..50).contains(&x)) && number.1 < words.1 && number != words, "{number:?} {words:?}");
}

/// Через сколько окно само просит следующий кадр.
fn pause(h: &Harness<App>) -> Duration {
    h.output().viewport_output[&egui::ViewportId::ROOT].repaint_delay
}

/// Дать сцене постоять.
fn stand(h: &mut Harness<App>, seconds: f32) {
    std::thread::sleep(Duration::from_secs_f32(seconds));
    (0..3).for_each(|_| h.step());
}

/// Физика MMD идёт и на месте, сколько бы ни ждали, а ограничение кадров действует всегда.
#[test]
fn physics_goes_on_while_nothing_plays() {
    let Some(_gpu) = gpu() else { return };
    for look in [Look::Legacy, Look::Modern] {
        let folder = Folder::new(&format!("физика на месте-{look:?}"));
        let mut h = with_model(&folder, look);
        // Окно теста о своём заголовке не сообщает, и программа ставила бы его каждый кадр.
        let title = h.state().title();
        h.input_mut().viewports.get_mut(&egui::ViewportId::ROOT).unwrap().title = Some(title);
        let settings = &mut h.state_mut().studio_mut().project.settings;
        (settings.physics, settings.fps_limit) = (mmd_scene::PhysicsMode::Anytime, Some(1));
        stand(&mut h, 0.0);
        let lively = pause(&h);
        stand(&mut h, 4.2);
        let later = pause(&h);
        if look == Look::Legacy {
            assert!(lively > Duration::ZERO && lively <= Duration::from_secs(1), "{lively:?}");
            assert!(later > Duration::ZERO && later <= Duration::from_secs(1), "{later:?}");
            run(&mut h, Command::PhysicsNever);
            stand(&mut h, 0.0);
            assert!(pause(&h) > Duration::from_secs(1), "без физики рисовать нечего");
        } else {
            assert_eq!(lively, Duration::ZERO, "новый вид рисует без ограничения");
            assert!(later > Duration::from_secs(1), "и успокаивается: {later:?}");
        }
    }
}

/// В режиме «trace» MMD двигает тела, только когда меняется кадр: сама поза никуда не идёт.
#[test]
fn traced_physics_waits_for_the_next_frame() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("trace");
    let mut h = with_model(&folder, Look::Legacy);
    run(&mut h, Command::PhysicsTrace);
    h.state_mut().close_dialogs();
    stand(&mut h, 0.1);
    let hair = |h: &Harness<App>| h.state().studio().model().unwrap().now.bones[2].position.y;
    let placed = hair(&h);
    stand(&mut h, 0.3);
    assert_eq!(hair(&h), placed, "на месте физика не идёт");
    h.state_mut().studio_mut().model_mut().unwrap().now.bones[0].position.x = 3.0;
    stand(&mut h, 0.3);
    assert_eq!(hair(&h), placed, "и от правки тоже");
    run(&mut h, Command::NextFrame);
    let fallen = hair(&h);
    assert!(fallen < placed - 0.01, "следующий кадр: {placed} → {fallen}");
    stand(&mut h, 0.3);
    assert_eq!(hair(&h), fallen);
}

/// «Полупрозрачные модели» в MMD — ровно наполовину прозрачные, без контуров и без теней на полу.
#[test]
fn transparent_models_lose_their_outline_and_shadow() {
    let Some(_gpu) = gpu() else { return };
    for look in [Look::Legacy, Look::Modern] {
        let folder = Folder::new(&format!("полупрозрачные-{look:?}"));
        let path = folder.file("контур.pmx");
        sample(&path);
        let mut pmx = Pmx::from_bytes(&std::fs::read(&path).unwrap()).unwrap();
        let back: Vec<u32> = pmx.faces.iter().rev().copied().collect();
        pmx.faces.extend(back);
        pmx.vertices.iter_mut().for_each(|v| v.normal = [v.position[0].signum(), 0.0, 0.0]);
        let m = &mut pmx.materials[0];
        (m.index_count, m.diffuse[3], m.edge_size, m.edge_color) = (12, 0.2, 4.0, [0.0, 1.0, 0.0, 1.0]);
        m.flags |= mmd_format::pmx::MaterialFlags::EDGE | mmd_format::pmx::MaterialFlags::GROUND_SHADOW;
        std::fs::write(&path, pmx.to_bytes().unwrap()).unwrap();
        let mut h = window(&folder, vec![path], &Settings { language: "ru".into(), look, ..Settings::default() });
        let studio = h.state_mut().studio_mut();
        studio.set_target(Target::Stage);
        let project = &mut studio.project;
        (project.settings.axes, project.settings.ground_shadow, project.settings.physics) = (false, true, mmd_scene::PhysicsMode::Never);
        project.light_now.direction = Vec3::new(-0.5, -1.0, 0.5);
        // Сколько точек контура, сколько точек тени и насколько виден сам материал.
        let seen = |h: &mut Harness<App>, name: &str| {
            step(h);
            shot_of(h, &format!("{name}-{look:?}"));
            let place = h.state().picture().unwrap();
            let image = h.render().unwrap();
            // Справа внизу стоят цветные значки.
            let place = Rect::from_min_max(place.min + vec2(20.0, 60.0), place.max - vec2(160.0, 40.0));
            let inside = image.enumerate_pixels().filter(|(x, y, _)| place.contains(pos2(*x as f32, *y as f32)));
            let points: Vec<[i32; 3]> = inside.map(|(.., p)| [p.0[0], p.0[1], p.0[2]].map(i32::from)).collect();
            let green = points.iter().filter(|[r, g, b]| *g > r + 60 && *g > b + 60).count();
            let grey = points.iter().filter(|[r, g, b]| r == g && g == b && (60..250).contains(r)).count();
            let body = points.iter().filter(|[r, g, _]| (60..110).contains(&(r - g))).count();
            (green, grey, body)
        };
        let solid = seen(&mut h, "сплошная");
        run(&mut h, Command::Ghost);
        let ghost = seen(&mut h, "полупрозрачная");
        h.state_mut().studio_mut().project.settings.ground_shadow = false;
        let bare = seen(&mut h, "без тени");
        assert!(solid.0 > 100 && solid.1 > bare.1 + 300, "{look:?}: {solid:?} {bare:?}");
        if look == Look::Legacy {
            assert_eq!((ghost.0, ghost.1), (0, bare.1), "{solid:?} {ghost:?}");
            assert!(ghost.2 > 10_000, "непрозрачность 0,5 вместо 0,2: {solid:?} {ghost:?}");
        } else {
            assert!(ghost.0 > 100 && ghost.1 > bare.1 + 300, "{solid:?} {ghost:?}");
        }
    }
}

fn stored(path: &Path) -> mmd_format::pmm::Pmm {
    mmd_format::pmm::Pmm::from_bytes(&std::fs::read(path).unwrap()).unwrap()
}

/// Раскрытые панели, выбранные модель и аксессуар и первый кадр шкалы живут в проекте; новый вид их не трогает.
#[test]
fn a_project_keeps_the_window_of_mmd() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("окно проекта");
    let mut h = with_model(&folder, Look::Legacy);
    throw(&mut h, &folder.file(MODEL));
    accessory(&mut h, &folder, "первый.x");
    accessory(&mut h, &folder, "второй.x");
    step(&mut h);
    h.state_mut().studio_mut().set_target(Target::Stage);
    step(&mut h);
    let path = folder.file("проект.pmm");
    assert!(h.state_mut().save_project(&path));
    let mut pmm = stored(&path);
    let window = |pmm: &mmd_format::pmm::Pmm| {
        (pmm.layout.panels, pmm.layout.selected_model, pmm.selected_accessory, pmm.playback.scroll, pmm.layout.timeline_width)
    };
    assert_eq!((pmm.layout.panels, pmm.layout.camera_mode), ([1; 6], 1));
    assert_eq!((pmm.layout.selected_model, pmm.selected_accessory), (1, 1), "модель записана, и когда правят камеру");
    let wide = pmm.layout.timeline_width;
    assert!((250..1584).contains(&wide), "{wide}");

    pmm.layout.panels = [0, 1, 1, 0, 1, 1];
    (pmm.playback.frame, pmm.playback.scroll, pmm.layout.timeline_width) = (50, 37, 600);
    std::fs::write(&path, pmm.to_bytes()).unwrap();
    for look in [Look::Legacy, Look::Modern] {
        let mut h = super::window(&folder, vec![path.clone()], &Settings { language: "ru".into(), look, ..Settings::default() });
        let again = folder.file("ещё.pmm");
        assert!(h.state_mut().save_project(&again));
        if look == Look::Modern {
            assert_eq!(window(&stored(&again)), ([1; 6], 0, 0, 37, 250));
            continue;
        }
        shot_of(&mut h, "окно из проекта");
        assert_eq!(window(&stored(&again)), ([0, 1, 1, 0, 1, 1], 1, 1, 37, wide), "ширину MMD считает по своей доле окна");
        click(&mut h, "к модели");
        let studio = h.state().studio();
        assert_eq!(studio.target, Target::Model(studio.project.models[1].id), "«к модели» ведёт к сохранённой");
        // Новый проект раскрывает все панели.
        assert!(h.state_mut().save_project(&again));
        run(&mut h, Command::New);
        click(&mut h, "ОК");
        assert!(h.state_mut().save_project(&again));
        assert_eq!(stored(&again).layout.panels, [1; 6]);
    }
}

/// О движении с любым другим именем модели спрашивают, а о своём — нет, даже когда имя в файл не поместилось.
#[test]
fn a_motion_of_another_model_is_asked_about() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("чужое движение");
    let mut h = with_model(&folder, Look::Legacy);
    run(&mut h, Command::Register);
    let path = folder.file("движение.vmd");
    answer(&mut h, &path);
    run(&mut h, Command::SaveMotion);
    let own = mmd_format::vmd::Vmd::from_bytes(&std::fs::read(&path).unwrap()).unwrap();
    let camera = mmd_format::vmd::CameraKey {
        frame: 3,
        distance: -45.0,
        position: [0.0; 3],
        rotation: [0.0; 3],
        interpolation: [20; 24],
        fov: 30,
        orthographic: 0,
    };
    for (name, lonely, text) in [
        ("образец", false, None),
        ("образ", false, Some("Это движение сделано для «образ»")),
        ("", false, Some("Это движение сделано для «»")),
        ("カメラ・照明", false, Some("Это движение камеры и света!")),
        ("другая", true, Some("Это движение сделано для «другая»")),
    ] {
        let mut vmd = own.clone();
        vmd.model_name = mmd_format::text::encode_sjis(name, 20);
        vmd.model_name.resize(20, 0);
        if lonely {
            (vmd.bones, vmd.cameras) = (Vec::new(), Some(vec![camera]));
        }
        std::fs::write(&path, vmd.to_bytes()).unwrap();
        throw(&mut h, &path);
        assert_eq!(says(&h, "Это движение"), text.is_some(), "{name}");
        if let Some(text) = text {
            assert!(says(&h, text), "{text}");
            click(&mut h, "ОК");
        }
        step(&mut h);
    }
    assert!(h.state().studio().project.camera.get(3).is_none(), "в модель ключи камеры не попадают");
    menus::remodel(&mut h, |pmx| pmx.info.name = "あいうえおかきくけこさ".into());
    h.state_mut().studio_mut().model_mut().unwrap().name = "あいうえおかきくけこさ".into();
    step(&mut h);
    run(&mut h, Command::Register);
    answer(&mut h, &path);
    run(&mut h, Command::SaveMotion);
    let saved = mmd_format::vmd::Vmd::from_bytes(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(saved.model_name(), "あいうえおかきくけこ");
    throw(&mut h, &path);
    assert!(!says(&h, "Это движение"), "своё движение — не чужое");
}

/// Ключей силы тяжести в движении камеры нет: когда выбраны только они, MMD просит выбрать ключи.
#[test]
fn gravity_keys_alone_are_not_a_motion() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("одна тяжесть");
    let mut h = with_model(&folder, Look::Legacy);
    let studio = h.state_mut().studio_mut();
    studio.set_target(Target::Stage);
    studio.clear_key_selection();
    studio.register_gravity();
    assert!(studio.has_selected_keys());
    let path = folder.file("камера.vmd");
    answer(&mut h, &path);
    run(&mut h, Command::SaveMotion);
    assert!(says(&h, "Движение сохраняется только из выбранных ключей.") && !path.exists());
}

/// Новый фон MMD растягивает во всю ширину, даже если он не помещается по высоте.
#[test]
fn a_new_background_takes_the_whole_width() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("фон во всю ширину");
    for look in [Look::Legacy, Look::Modern] {
        let mut h = with_model(&folder, look);
        h.state_mut().studio_mut().project.settings.size = [640, 360];
        step(&mut h);
        let path = folder.file("фон.png");
        image::RgbImage::from_pixel(200, 400, image::Rgb([200, 0, 0])).save(&path).unwrap();
        throw(&mut h, &path);
        let back = h.state().studio().project.settings.picture.clone();
        shot_of(&mut h, &format!("фон-{look:?}"));
        if look == Look::Modern {
            assert_eq!((back.x, back.y, back.scale), (460, 0, 1.8));
            continue;
        }
        assert_ne!(h.state().picture().unwrap().width(), 1280.0);
        assert_eq!((back.x, back.y, back.scale), (0, (720 - 2560) / 2, 6.4), "место не зависит от окна");
    }
}

/// Новый аксессуар в прежнем виде тени не бросает, пока её не включат.
#[test]
fn a_new_accessory_casts_no_shadow() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("тень аксессуара");
    for (look, shadow) in [(Look::Legacy, false), (Look::Modern, true)] {
        let mut h = with_model(&folder, look);
        accessory(&mut h, &folder, "плита.x");
        let a = &h.state().studio().project.accessories[0];
        assert_eq!((a.now.shadow, a.track.at(0.0).shadow), (shadow, shadow));
    }
}

/// Звук в прежнем виде попадает в видео, только когда запись идёт с нулевого кадра.
#[test]
fn sound_is_recorded_only_from_the_first_frame() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("звук видео");
    let sound = folder.file("тон.wav");
    let samples = 44_100u32;
    let mut wave = b"RIFF".to_vec();
    wave.extend((36 + samples * 2).to_le_bytes());
    wave.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    wave.extend([samples.to_le_bytes(), (samples * 2).to_le_bytes()].concat());
    wave.extend(b"\x02\0\x10\0data");
    wave.extend((samples * 2).to_le_bytes());
    wave.resize(wave.len() + samples as usize * 2, 1);
    std::fs::write(&sound, wave).unwrap();
    for (look, from, heard) in [(Look::Legacy, 0, true), (Look::Legacy, 1, false), (Look::Modern, 1, true)] {
        let mut h = with_model(&folder, look);
        throw(&mut h, &sound);
        h.state_mut().studio_mut().project.settings.size = [64, 36];
        let path = folder.file(&format!("{look:?}{from}.avi"));
        h.state_mut().record(&path, from..=3, 30).unwrap();
        for _ in 0..2000 {
            h.step();
            if !h.state().is_recording() {
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        let data = std::fs::read(&path).unwrap();
        assert_eq!(data.windows(4).any(|w| w == b"auds"), heard, "{look:?} {from}");
    }
}

/// На ходу кость, у которой следующий ключ выключает физику, отпущена сразу после ключа с физикой.
#[test]
fn playing_lets_a_bone_go_before_its_key() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("отпущенная кость");
    for (look, off) in [(Look::Legacy, true), (Look::Modern, false)] {
        let mut h = with_model(&folder, look);
        let m = h.state_mut().studio_mut().model_mut().unwrap();
        let bone = m.asset.physical.iter().position(|p| *p).expect("кость с физикой");
        m.bones[bone].set(100_000, mmd_scene::BoneValue { physics_off: true, ..Default::default() });
        run(&mut h, Command::Play);
        for _ in 0..200 {
            h.step();
            if h.state().studio().frame() > 0.5 {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(h.state().is_playing() && h.state().studio().frame() > 0.5);
        assert_eq!(h.state().studio().model().unwrap().now.bones[bone].physics_off, off);
        run(&mut h, Command::Play);
    }
}

/// Проект прежнего вида хранит непрозрачность целыми процентами без дроби, а дальность тени открытого проекта
/// стоит на прошлом ключе.
#[test]
fn a_project_comes_back_by_the_rules_of_mmd() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("правила проекта");
    for (look, opacity, distance) in [(Look::Legacy, 0.55, 0.0), (Look::Modern, 0.56, 0.5)] {
        let mut h = with_model(&folder, look);
        accessory(&mut h, &folder, "плита.x");
        let studio = h.state_mut().studio_mut();
        studio.project.shadow.set(0, mmd_scene::ShadowValue { mode: 1, distance: 0.0 });
        studio.project.shadow.set(10, mmd_scene::ShadowValue { mode: 1, distance: 1.0 });
        studio.seek(5.0);
        studio.project.accessories[0].now.opacity = 0.557;
        let path = folder.file(&format!("{look:?}.pmm"));
        assert!(h.state_mut().save_project(&path));
        throw(&mut h, &path);
        let studio = h.state().studio();
        assert_eq!(studio.at(), 5);
        assert!((studio.project.accessories[0].now.opacity - opacity).abs() < 1e-6, "{}", studio.project.accessories[0].now.opacity);
        assert!((studio.project.shadow_now.distance - distance).abs() < 1e-4, "{}", studio.project.shadow_now.distance);
    }
}
