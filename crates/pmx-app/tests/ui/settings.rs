//! Прежний вид Sabi ведёт себя как PMX Editor: settings.

#[allow(unused_imports)]
use super::*;

/// Поставить параметры главного окна, заменив строки файла `.vdt`.
fn put(harness: &mut Harness<'_, App>, rows: &[(&str, &str)]) {
    let mut text = harness.state().look_text();
    for (name, value) in rows {
        let (open, close) = (format!("<{name}>"), format!("</{name}>"));
        let (from, to) = (text.find(&open).unwrap() + open.len(), text.find(&close).unwrap());
        text.replace_range(from..to, value);
    }
    assert!(harness.state_mut().put_look(&text));
    harness.run();
}

fn has(harness: &Harness<'_, App>, row: &str) -> bool {
    harness.state().look_text().contains(row)
}

/// Перемены показа живут до закрытия программы, а «Сохранить» делает нынешний показ стандартным — целиком.
#[test]
fn the_look_is_kept_only_when_it_is_saved() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("показ-сохранить");
    let settings = fixture.dir.join("settings.json");
    let mut harness = open_with_settings(&fixture.path, &settings);
    legacy(&mut harness);
    let h = &mut harness;
    let usual = h.state().look_text();
    let rows = [
        ("BackColor", "-14803426"),
        ("JointSColor", "-65281"),
        ("ShowBone", "false"),
        ("ShowBody", "true"),
        ("ShowJoint", "true"),
        ("FrontVertex", "true"),
        ("PerseOff", "true"),
        ("ShowAxis", "false"),
        ("EdgeEnable", "false"),
    ];
    put(h, &rows);
    run(h, "Параметры отображения…");
    press(h, Role::CheckBox, "Норм");
    click(h, "  3  ");
    click(h, "Настр");
    fill(h, "Порог видимости", "5");
    h.key_press(Key::Enter);
    h.run();
    // Настройки программы при этом пишутся, показ — нет.
    run(h, "Показывать панели");
    drop(harness);
    let mut harness = open_with_settings(&fixture.path, &settings);
    assert_eq!(harness.state().look_text(), usual, "несохранённое забыто");

    // Режим одного окна программа не помнит, а без него главное окно при запуске ужимается.
    harness.state_mut().join_windows(true);
    harness.set_size(eframe::egui::vec2(1510.0, 890.0));
    let h = &mut harness;
    h.run();
    put(h, &rows);
    let kept = h.state().look_text();
    run(h, "Параметры отображения…");
    click(h, "  3  ");
    click(h, "Настр");
    fill(h, "Порог видимости", "5");
    h.key_press(Key::Enter);
    h.run();
    press(h, Role::Button, "Файл");
    press(h, Role::Button, "Сохранить");
    press(h, Role::Button, "Да");
    put(h, &[("BackColor", "-65536")]);
    drop(harness);
    let harness = open_with_settings(&fixture.path, &settings);
    assert_eq!(harness.state().look_text(), kept);
    let shadow = harness.state().settings().old_display.old.shadow;
    assert_eq!(shadow, pmx_app::settings::OldShadow::default(), "«Параметры тени» PMX Editor не хранит");
}

/// «Открыть» берёт файл `.vdt`, а чужой файл ничего не меняет.
#[test]
fn a_display_file_is_opened_whole() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("показ-файл");
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    let usual = harness.state().look_text();
    put(&mut harness, &[("ShowBody", "true"), ("PerseOff", "true"), ("FrontVertex", "true"), ("EdgeEnable", "false")]);
    let text = harness.state().look_text();
    let file = fixture.dir.join("вид.vdt");
    fs::write(&file, &text).unwrap();
    assert!(harness.state_mut().put_look(&usual));
    harness.state_mut().open_look_file(&file);
    assert_eq!(harness.state().look_text(), text);
    assert_eq!(harness.state().last_error(), None);
    fs::write(&file, "{}").unwrap();
    harness.state_mut().open_look_file(&file);
    assert_eq!(harness.state().look_text(), text);
    assert!(harness.state().last_error().is_some());
}

/// С эффектами свет ярче: 154 вместо 127; кнопка «Сброс» знает оба числа.
#[test]
fn effects_change_the_colour_of_the_light() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("свет-эффектов");
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    let h = &mut harness;
    let (usual, bright, red) = ("<LightColor>-8421505<", "<LightColor>-6645094<", "<LightColor>-65536<");
    assert!(has(h, usual));
    run(h, "Рисовать эффекты");
    assert!(has(h, bright), "{}", h.state().look_text());
    put(h, &[("LightColor", "-65536")]);
    h.run();
    assert!(has(h, red), "свет ставится один раз, при включении");
    run(h, "Параметры отображения…");
    press(h, Role::Button, "Сброс");
    assert!(has(h, bright));
    put(h, &[("LightColor", "-65536")]);
    run(h, "Рисовать эффекты");
    assert!(has(h, usual));
    put(h, &[("LightColor", "-65536")]);
    press(h, Role::Button, "Сброс");
    assert!(has(h, usual));
}

/// Каждое положение переключателей видно на модели, а контур есть во всех режимах, кроме «Сетка2».
#[test]
fn every_way_of_drawing_reaches_the_view() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("показ-рисование", |p| {
        p.textures.push("toon.png".into());
        for m in &mut p.materials {
            (m.diffuse, m.ambient, m.toon) = ([0.8, 0.7, 0.6, 1.0], [0.3; 3], Toon::Texture(0));
            m.flags = pmx::MaterialFlags::EDGE | pmx::MaterialFlags::DOUBLE_SIDED;
            (m.edge_color, m.edge_size) = ([0.0, 1.0, 0.0, 1.0], 20.0);
        }
        // Оболочка контура выходит за края и отходит назад.
        for (v, x) in p.vertices.iter_mut().zip([-1.0, -1.0, 1.0, 1.0]) {
            v.normal = [x * 0.6, if v.position[1] > 5.0 { 0.5 } else { -0.5 }, -0.6];
        }
        p.vertices[0].normal = [0.0, 0.0, -1.0];
        // Такой же лист изнанкой к камере: у него контур и виден.
        let back: Vec<Vertex> = p.vertices.iter().map(|v| Vertex { normal: [v.normal[0], v.normal[1], 0.6], ..v.clone() }).collect();
        p.vertices.extend(back);
        p.faces = vec![0, 1, 2, 6, 5, 4, 0, 2, 3, 7, 6, 4];
        p.materials.iter_mut().for_each(|m| m.index_count = 6);
    });
    let ramp: Vec<u8> = (0..=255u8).flat_map(|y| [255 - y, 255 - y, 255, 255]).collect();
    image::save_buffer(fixture.dir.join("toon.png"), &ramp, 1, 256, image::ColorType::Rgba8).unwrap();
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    let h = &mut harness;
    let mut picture = |name: &str, rows: &[(&str, &str)]| {
        put(h, rows);
        shot(h, name);
        // Без нижних кнопок: они тоже показывают, что включено.
        let image = h.render().unwrap();
        let low = (840 * image.width() * 4) as usize;
        image.into_raw()[..low].to_vec()
    };
    picture("рисование-начало", &[("ShowBone", "false"), ("ShowAxis", "false")]);
    let first = picture("рисование-тип1", &[("ToonMode", "1")]);
    assert_ne!(first, picture("рисование-тип2", &[("ToonMode", "2")]));
    let none = picture("рисование-без-toon", &[("ToonMode", "0")]);
    let directx = picture("рисование-directx", &[("MaterialType", "1")]);
    assert_ne!(none, directx);
    assert_ne!(directx, picture("рисование-directx-toon", &[("ToonMode", "1")]), "toon остаётся и при обычном свете");
    assert_ne!(directx, picture("рисование-плоский", &[("ToonMode", "0"), ("ShowState", "1")]));
    for (state, name) in ["норм", "плоский", "сетка", "сетка2", "сетка+", "вес", "тип-веса", "uv", "uva"].iter().enumerate()
    {
        let state = state.to_string();
        let on = picture(&format!("контур-{name}"), &[("ShowState", &state), ("EdgeEnable", "true")]);
        let off = picture(&format!("контур-{name}-нет"), &[("EdgeEnable", "false")]);
        // Цветной сетке нужен контур рёбрами, а пробная видеокарта их не включает: он проверен в pmx-render.
        if *name != "сетка" {
            assert_eq!(on == off, *name == "сетка2", "{name}");
        }
    }
}

/// Эффект, который не собрался, для программы и не включался: цвет света прежний.
#[test]
#[cfg(windows)]
fn a_broken_effect_leaves_the_light_alone() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("свет-плохой-эффект");
    let effect = fixture.dir.join("плохой.fx");
    fs::write(&effect, "это не эффект").unwrap();
    let file = fixture.dir.join("fx.xml");
    fs::write(&file, pmx_app::FxInfo { enable: true, watch: false, edge: true, path: Some(effect) }.to_xml()).unwrap();
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    let h = &mut harness;
    put(h, &[("LightColor", "-65536")]);
    run(h, "Эффекты (.fx)…");
    h.state_mut().load_fx(&file);
    h.run();
    press_now(h, "OK");
    for _ in 0..400 {
        h.step();
        if h.state().last_error().is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(h.state().last_error().is_some());
    h.step();
    assert!(has(h, "<LightColor>-65536<"), "{}", h.state().look_text());
}

/// Значение строки файла `.vdt` у нынешнего показа.
fn row(harness: &Harness<'_, App>, name: &str) -> String {
    let text = harness.state().look_text();
    let (open, close) = (format!("<{name}>"), format!("</{name}>"));
    text[text.find(&open).unwrap() + open.len()..text.find(&close).unwrap()].to_owned()
}

fn typed(harness: &Harness<'_, App>, name: &str) -> String {
    harness.get_by_role_and_label(Role::TextInput, name).value().unwrap_or_default()
}

/// Набрать число и нажать Enter.
fn enter(harness: &mut Harness<'_, App>, name: &str, text: &str) {
    fill(harness, name, text);
    harness.key_press(Key::Enter);
    harness.run();
}

/// Открыть страницу окна «Параметры отображения».
fn page(harness: &mut Harness<'_, App>, number: usize) {
    click(harness, &format!("  {number}  "));
}

/// Без перспективы угол обзора закрыт, а с «Диапазон Z» дальняя граница в сто раз ближе.
#[test]
fn the_perspective_switch_closes_the_angle_and_moves_the_far_limit() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("показ-перспектива");
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    let h = &mut harness;
    run(h, "Параметры отображения…");
    page(h, 2);
    let closed = |h: &Harness<'_, App>| {
        [(Role::TextInput, "Угол обзора"), (Role::Slider, "Угол обзора"), (Role::Button, "Сброс"), (Role::Label, "Угол обз:")]
            .map(|(role, name)| h.get_by_role_and_label(role, name).accesskit_node().is_disabled())
    };
    assert_eq!(closed(h), [false; 4]);
    press(h, Role::Button, "Выкл");
    assert_eq!((closed(h), row(h, "PerseOff").as_str()), ([true; 4], "true"));
    assert_eq!((typed(h, "Дальняя граница").as_str(), row(h, "ZFar").as_str()), ("1000", "1000"));
    shot(h, "показ-без-перспективы");
    // Подпись в закрытом поле мертва, а у границ возвращает число этого вида.
    enter(h, "Дальняя граница", "500");
    assert_eq!(row(h, "ZFar"), "500");
    right_click(h, "Угол обз:");
    right_click(h, "Диап. Z:");
    assert_eq!((row(h, "ZNear"), row(h, "ZFar")), ("1".into(), "1000".into()));
    press(h, Role::Button, "Выкл");
    assert_eq!((closed(h), row(h, "ZFar").as_str()), ([false; 4], "100000"));
    // Без галочки граница стоит на месте.
    press(h, Role::CheckBox, "Диапазон Z");
    press(h, Role::Button, "Выкл");
    assert_eq!(row(h, "ZFar"), "100000");
    // Не принятое клавишей Enter вступает в силу вместе с кнопкой.
    fill(h, "Дальняя граница", "700");
    press(h, Role::Button, "Выкл");
    assert_eq!(row(h, "ZFar"), "700");
}

/// Сколько бы раз ни открыли файл, дальняя граница та, что в нём записана, и при другой перспективе тоже.
#[test]
fn an_opened_look_keeps_its_far_limit() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("показ-граница");
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    let h = &mut harness;
    let depth = |h: &Harness<'_, App>| (row(h, "PerseOff"), row(h, "ZFar"));
    for (flat, far) in [("true", "1000"), ("true", "1000"), ("false", "100000"), ("false", "100000"), ("true", "1000")] {
        put(h, &[("PerseOff", flat), ("ZFar", far)]);
        assert_eq!(depth(h), (flat.into(), far.into()));
    }
    // Кнопка после этого меняет границу, как всегда.
    run(h, "Параметры отображения…");
    page(h, 2);
    press(h, Role::Button, "Выкл");
    assert_eq!(depth(h), ("false".into(), "100000".into()));
}

/// Боковые виды после чтения показа видят так же далеко, как после кнопки: сто раз ближе только главный.
#[test]
fn side_views_see_as_far_after_a_look_is_opened() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("показ-боковые");
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    let h = &mut harness;
    run(h, "Четыре вида");
    let picture = |h: &mut Harness<'_, App>| {
        h.run();
        h.render().unwrap().into_raw()
    };
    put(h, &[("ZFar", "6000")]);
    run(h, "Без перспективы");
    assert_eq!(row(h, "ZFar"), "60");
    let turned = picture(h);
    put(h, &[]);
    assert!(picture(h) == turned, "открытый показ виден так же");
    put(h, &[("PerseChangeZFar", "false")]);
    assert!(picture(h) != turned, "граница 60 у всех видов обрезает и боковые");
}

/// Близкая дальняя граница обрезает модель и без перспективы.
#[test]
fn the_typed_depth_cuts_the_flat_view() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("показ-глубина");
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    let h = &mut harness;
    let rows = [("ShowBone", "false"), ("ShowAxis", "false"), ("PerseChangeZFar", "false"), ("PerseOff", "true")];
    put(h, &rows);
    let mut picture = |far: &str| {
        put(h, &[("ZFar", far)]);
        h.run();
        h.render().unwrap().into_raw()
    };
    // Камера в 52 единицах, и PMX Editor отодвигал модель ещё на 30.
    let (whole, near, cut) = (picture("1000"), picture("95"), picture("60"));
    assert!(whole == near);
    assert!(near != cut);
}

/// Сглаживание называется, как в PMX Editor; чего видеокарта не держит, того в списке нет.
#[test]
fn smoothing_is_chosen_by_the_number_of_samples() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("показ-сглаживание");
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    let h = &mut harness;
    run(h, "Параметры отображения…");
    page(h, 3);
    let now = |h: &Harness<'_, App>| h.get_by_role_and_label(Role::ComboBox, "Сглаживание").value().unwrap_or_default();
    assert_eq!(now(h), "x4");
    shot(h, "показ-страница-3");
    pick(h, "Сглаживание", "Откл");
    assert_eq!((now(h).as_str(), row(h, "MultiSamples").as_str()), ("Откл", "None"));
    pick(h, "Сглаживание", "x4");
    assert_eq!((now(h).as_str(), row(h, "MultiSamples").as_str()), ("x4", "FourSamples"));
}

/// «Сбросить всё» сначала спрашивает и не трогает «Параметры тени».
#[test]
fn resetting_the_display_asks_first() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("показ-сбросить");
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    let h = &mut harness;
    put(h, &[("BackColor", "-65536"), ("ShowBody", "true"), ("GridSize", "2")]);
    run(h, "Параметры отображения…");
    page(h, 3);
    click(h, "Настр");
    enter(h, "Порог видимости", "5");
    for (answer, left) in [("Нет", true), ("Да", false)] {
        press(h, Role::Button, "Файл");
        press(h, Role::Button, "Сбросить всё");
        assert!(h.query_by_label_contains("Сбросить настройки отображения?").is_some());
        assert!(has(h, "<BackColor>-65536<"), "до ответа ничего не меняется");
        press(h, Role::Button, answer);
        assert_eq!((has(h, "<BackColor>-65536<"), has(h, "<ShowBody>true<"), has(h, "<GridSize>2<")), (left, left, left));
    }
    assert!((h.state().settings().old_display.old.shadow.margin - 0.005).abs() < 1e-6);
    assert!(has(h, "<UVAWFix1>false<"), "«W1» сброс снимает, хотя программа начинает с поставленной");
}

/// «Настр» открывает окно тени и сама же его прячет.
#[test]
fn the_shadow_button_shows_and_hides_its_window() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("показ-тень");
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    let h = &mut harness;
    run(h, "Параметры отображения…");
    page(h, 3);
    for shown in [true, false, true] {
        // Окно тени ложится поверх кнопки: мышью до неё не достать.
        h.get_by_label("Настр").click_accesskit();
        h.run();
        shot(h, if shown { "показ-тень" } else { "показ-тень-нет" });
        assert_eq!(h.query_by_label("Порог видимости").is_some(), shown);
    }
}

/// В режиме «Сетка» эффект рисует модель рёбрами, а в «Сетка2» его нет.
#[test]
#[cfg(windows)]
fn an_effect_paints_the_coloured_wire() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("показ-эффект-сеткой");
    let effect = fixture.dir.join("красный.fx");
    let text = "float4x4 m : WORLDVIEWPROJECTION;
        float4 vs(float4 p : POSITION) : POSITION { return mul(p, m); }
        float4 ps() : COLOR { return float4(1, 0, 0, 1); }
        technique Main < string MMDPass = \"object\"; > { pass P { VertexShader = compile vs_2_0 vs(); PixelShader = compile ps_2_0 ps(); } }";
    fs::write(&effect, text).unwrap();
    let file = fixture.dir.join("fx.xml");
    fs::write(&file, pmx_app::FxInfo { enable: true, watch: false, edge: true, path: Some(effect) }.to_xml()).unwrap();
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    let h = &mut harness;
    put(h, &[("ShowBone", "false"), ("ShowAxis", "false"), ("EdgeEnable", "false"), ("ShowState", "3")]);
    h.step();
    let red = |h: &mut Harness<'_, App>| {
        let image = h.render().unwrap();
        image.pixels().filter(|p| p[0] > 200 && p[1] < 60 && p[2] < 60).count()
    };
    // Красное есть и на кнопках.
    let usual = red(h);
    put(h, &[("ShowState", "0")]);
    run(h, "Эффекты (.fx)…");
    h.state_mut().load_fx(&file);
    h.run();
    press_now(h, "OK");
    let mut filled = 0;
    for _ in 0..400 {
        h.step();
        filled = red(h) - usual;
        if filled > 1000 {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(h.state().last_error().is_none(), "{:?}", h.state().last_error());
    assert!(filled > 1000, "{filled}");
    put(h, &[("ShowState", "2")]);
    h.step();
    shot(h, "показ-эффект-сеткой");
    let wire = red(h) - usual;
    assert!(wire > 50 && wire < filled / 4, "{wire} из {filled}");
    put(h, &[("ShowState", "3")]);
    h.step();
    assert_eq!(red(h), usual);
}

/// Правая кнопка на подписи возвращает полю обычное число.
#[test]
fn a_right_click_on_a_caption_resets_its_field() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("показ-подписи");
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    let h = &mut harness;
    let odd = [
        ("PointSize", "9"),
        ("NormalLength", "3"),
        ("JointSize", "2"),
        ("BodyAxisSize", "7"),
        ("ViewY", "60"),
        ("ZNear", "4"),
        ("ZFar", "50"),
        ("GridSize", "20"),
        ("FaceSColor", "1694446130"),
    ];
    put(h, &odd);
    run(h, "Параметры отображения…");
    page(h, 4);
    for (caption, name, usual) in [("Размер:", "PointSize", "5"), ("Длина:", "NormalLength", "0.2"), ("Привязки:", "JointSize", "0.3")]
    {
        right_click(h, caption);
        assert_eq!(row(h, name), usual, "{caption}");
    }
    put(h, &[("JointSize", "2")]);
    fill(h, "Длина осей каркаса", "5");
    right_click(h, "Ось:");
    assert_eq!((row(h, "JointSize"), row(h, "BodyAxisSize")), ("2".into(), "2".into()));
    assert_eq!(typed(h, "Длина осей каркаса"), "2", "набранное без Enter забыто");
    right_click(h, "Прозр:");
    assert_eq!(row(h, "FaceSColor").parse::<i32>().unwrap().to_be_bytes()[0], 234);
    shot(h, "показ-страница-4");
    page(h, 2);
    right_click(h, "Угол обз:");
    assert_eq!((row(h, "ViewY"), row(h, "ZFar")), ("25".into(), "50".into()));
    right_click(h, "Диап. Z:");
    assert_eq!((row(h, "ZNear"), row(h, "ZFar")), ("1".into(), "100000".into()));
    page(h, 3);
    // Набранное без Enter подпись тоже забывает.
    fill(h, "Шаг сетки", "7");
    right_click(h, "Лин(0.5～)");
    assert_eq!((row(h, "GridSize"), typed(h, "Шаг сетки")), ("5".into(), "5.0".into()));
}

/// Поля окна слушаются только Enter, а пределы у них те же, что в PMX Editor.
#[test]
fn typed_display_numbers_have_the_old_limits() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("показ-числа");
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    let h = &mut harness;
    run(h, "Параметры отображения…");
    for (text, left, shown) in [("1.5", "-0.5", "-0.50"), ("-2", "-0.5", "-0.50"), ("0.259", "0.25", "0.25")] {
        enter(h, "Направление света X", text);
        assert_eq!((row(h, "LightDirX").as_str(), typed(h, "Направление света X").as_str()), (left, shown), "{text}");
    }
    fill(h, "Направление света Y", "0.7");
    click(h, "  2  ");
    assert_eq!(row(h, "LightDirY"), "-1", "без Enter число не действует");
    page(h, 1);
    assert_eq!(typed(h, "Направление света Y"), "0.7", "но остаётся в поле");
    page(h, 2);
    for (text, left) in [("200", "200"), ("0", "200"), ("-3", "200"), ("0.5", "0.5"), ("1", "1")] {
        enter(h, "Угол обзора", text);
        assert_eq!((row(h, "ViewY").as_str(), row(h, "PerseOff").as_str()), (left, "false"), "{text}");
    }
    enter(h, "Угол обзора", "25");
    enter(h, "Толщина контура", "-1.5");
    assert_eq!(row(h, "EdgeSize"), "-1.5");
    page(h, 3);
    for (text, left) in [("2.5", "2.5"), ("0.2", "2.5"), ("80", "80")] {
        enter(h, "Шаг сетки", text);
        assert_eq!(row(h, "GridSize"), left, "{text}");
    }
    page(h, 4);
    for (text, left) in [("150", "150"), ("0.05", "0.05")] {
        enter(h, "Размер точек", text);
        assert_eq!(row(h, "PointSize"), left, "{text}");
    }
    // Вместо того, что не число, эти три поля берут ноль, а остальные ничего не меняют.
    enter(h, "Размер привязок", "2");
    for name in ["Размер точек", "Длина нормалей", "Размер привязок", "Непрозрачность выбранных полигонов"]
    {
        enter(h, name, "нет");
    }
    let alpha = |h: &Harness<'_, App>| row(h, "FaceSColor").parse::<i32>().unwrap().to_be_bytes()[0];
    assert_eq!((row(h, "PointSize"), row(h, "NormalLength"), row(h, "JointSize"), alpha(h)), ("0".into(), "0".into(), "2".into(), 0));
}

/// «Вес кости» оставляет и вершины, которые держатся за кость с нулевым весом.
#[test]
fn vertices_bound_with_zero_weight_stay_visible() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("показ-нулевой-вес", |p| {
        p.vertices[1].skinning = pmx::Skinning::Bdef2 { bones: [0, 1], weight: 1.0 };
        p.vertices[2].skinning = pmx::Skinning::Bdef2 { bones: [0, 1], weight: 0.5 };
    });
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    let h = &mut harness;
    put(h, &[("WeightMapVertex", "true")]);
    h.state_mut().select(pmx_doc::ops::List::Bones, Some(1));
    h.run();
    for (half, vertex) in [("Правая половина", 1), ("Левая половина", 2)] {
        run(h, half);
        assert_eq!(h.state().selected_vertices(), [vertex], "{half}");
    }
}

/// О смене Mip-текстур говорит окошко; оно закрывается само.
#[test]
fn switching_mipmaps_shows_a_small_window() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("показ-mip");
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    let h = &mut harness;
    run(h, "Параметры отображения…");
    for text in ["Mip-текстуры и анизотропная фильтрация включаются.", "Mip-текстуры и анизотропная фильтрация выключаются."]
    {
        press(h, Role::Button, "Файл");
        h.get_all_by_role_and_label(Role::Button, "Изменить Mip-текстуру").last().unwrap().click();
        let seen = (0..8).any(|_| {
            h.step();
            h.query_by_label(text).is_some()
        });
        assert!(seen, "{text}");
        shot(h, "показ-mip");
        h.run();
        assert!(h.query_by_label(text).is_none());
    }
}

/// Круг выделения: крестик в середине занимает пять точек.
#[test]
fn the_circle_has_a_small_cross() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("показ-круг");
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    let h = &mut harness;
    put(h, &[("ShowBone", "false"), ("ShowAxis", "false"), ("ShowFaceS", "false")]);
    run(h, "Выбор кругом");
    let spot = at(h, [-9.0, 5.0, 0.0]).round();
    h.hover_at(spot);
    h.run();
    let image = h.render().unwrap();
    shot(h, "показ-круг");
    let red = |x: i32, y: i32| {
        let p = image.get_pixel((spot.x as i32 + x) as u32, (spot.y as i32 + y) as u32).0;
        p[0] > 150 && p[1] < 160 && p[2] < 160
    };
    // Правее и ниже крестик закрыт нарисованной стрелкой мыши, и рядом с ней красный темнее.
    let left: Vec<i32> = (-8..0).filter(|x| red(*x, 0)).collect();
    let above: Vec<i32> = (-8..0).filter(|y| red(0, *y)).collect();
    assert_eq!((left, above), (vec![-2, -1], vec![-2, -1]));
}

/// Цвета весов и цвет выбранной привязки берутся из файла.
#[test]
fn the_colours_of_weights_and_of_the_joint_come_from_the_file() {
    let Some(_gpu) = gpu_slot() else { return };
    let mut place = [0.0; 3];
    let fixture = Fixture::with("показ-цвета-весов", |p| {
        p.vertices[1].skinning = pmx::Skinning::Bdef1 { bone: 1 };
        place = p.vertices[1].position;
    });
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    let h = &mut harness;
    h.state_mut().select(pmx_doc::ops::List::Bones, Some(1));
    let green = i32::from_be_bytes([255, 0, 200, 0]).to_string();
    put(
        h,
        &[
            ("WeightMapColorHigh", &green),
            ("WeightMapColorLow", "-65281"),
            ("JointSColor", "-1"),
            ("WeightMapEnable", "true"),
            ("ShowVertex", "true"),
            ("PointSize", "15"),
            ("ShowBone", "false"),
            ("ShowAxis", "false"),
        ],
    );
    assert_eq!((row(h, "WeightMapColorHigh"), row(h, "WeightMapColorLow")), (green, "-65281".into()));
    assert_eq!(row(h, "JointSColor"), "-1");
    let spot = at(h, place).round();
    shot(h, "показ-цвета-весов");
    let [r, g, b, _] = h.render().unwrap().get_pixel(spot.x as u32, spot.y as u32).0;
    assert!(r < 30 && g > 170 && b < 30, "{:?}", [r, g, b]);
}

/// «Параметры тени» слушаются только Enter; поля области он забирает все разом.
#[test]
fn shadow_numbers_wait_for_enter() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("тень-числа");
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    let h = &mut harness;
    run(h, "Параметры отображения…");
    page(h, 3);
    click(h, "Настр");
    let names = ["Порог видимости", "Сила размытия", "Сила собственной тени", "Сила падающей тени"];
    let before = names.map(|name| typed(h, name));
    for name in names {
        enter(h, name, "нет");
        assert_eq!(typed(h, name), before[names.iter().position(|n| *n == name).unwrap()], "{name}");
        fill(h, name, "0.7");
    }
    h.get_all_by_role_and_label(Role::RadioButton, "Выбрать").last().unwrap().click();
    h.run();
    assert_eq!(typed(h, "Сила размытия"), "0.7", "набранное остаётся в поле");
    press(h, Role::Button, "Сброс");
    assert_eq!(names.map(|name| typed(h, name)), before, "без Enter число не действовало");
    fill(h, "Центр тени x:", "3");
    fill(h, "Центр тени z:", "нет");
    press(h, Role::Button, "Сброс");
    assert_eq!((typed(h, "Центр тени x:"), typed(h, "Центр тени z:")), ("0".into(), "5".into()));
    fill(h, "Центр тени x:", "3");
    fill(h, "Центр тени z:", "нет");
    enter(h, "Размер области тени", "40");
    press(h, Role::Button, "Сброс");
    let area = ["Центр тени x:", "Центр тени y:", "Центр тени z:", "Размер области тени"].map(|name| typed(h, name));
    assert_eq!(area, ["3", "5", "0", "40"]);
}

/// Радиус круга берётся по Enter и только целый; готовый действует сразу.
#[test]
fn the_circle_takes_whole_radii_by_enter() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("радиус-числа");
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    let h = &mut harness;
    run(h, "Параметры выбора…");
    for (text, left) in [("35", "35"), ("12.5", "35"), ("нет", "35")] {
        enter(h, "Радиус круга", text);
        assert_eq!(typed(h, "Радиус круга"), left, "{text}");
    }
    fill(h, "Радиус круга", "70");
    click(h, "○ Круг");
    assert_eq!(typed(h, "Радиус круга"), "70");
    h.get_by_role_and_label(Role::ComboBox, "Готовые радиусы").click();
    h.run();
    press(h, Role::Button, "50");
    assert_eq!(typed(h, "Радиус круга"), "50");
}

/// Ctrl+F12 в «Параметрах тени» открывает отладочную кнопку: она показывает карту теней за моделью.
#[test]
fn the_shadow_map_has_a_hidden_button() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("тень-карта");
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    let h = &mut harness;
    put(h, &[("ShowBone", "false"), ("ShowAxis", "false")]);
    run(h, "Параметры отображения…");
    page(h, 3);
    click(h, "Настр");
    let seen = |h: &Harness<'_, App>| h.query_by_role_and_label(Role::Button, "ShadowMap").is_some();
    assert!(!seen(h));
    let over = h.get_by_role_and_label(Role::Button, "Сброс").rect().center();
    let toggle = |h: &mut Harness<'_, App>| {
        h.hover_at(over);
        h.run();
        h.key_press_modifiers(Modifiers::COMMAND, Key::F12);
        h.run();
    };
    toggle(h);
    assert!(seen(h));
    // Карта с белым фоном не видна, а с чёрным занимает правую верхнюю четверть вида.
    put(h, &[("BackColor", "-16777216")]);
    let white = |h: &mut Harness<'_, App>| {
        let image = h.render().unwrap();
        // Камера прежнего вида смотрит сюда: это середина вида.
        let middle = at(h, [0.0, 10.0, 0.0]);
        let quarter = |x: f32, y: f32| {
            let p = image.get_pixel((middle.x + x) as u32, (middle.y + y) as u32).0;
            p[0] > 200 && p[1] > 200 && p[2] > 200
        };
        [quarter(200.0, -200.0), quarter(8.0, -200.0), quarter(-8.0, -200.0), quarter(200.0, 8.0)]
    };
    assert_eq!(white(h), [false; 4]);
    press(h, Role::Button, "ShadowMap");
    shot(h, "тень-карта");
    assert_eq!(white(h), [true, true, false, false]);
    put(h, &[("ShowState", "2")]);
    shot(h, "тень-карта-сетка");
    assert_eq!(white(h), [false; 4], "в сетке от карты остаются рёбра");
    // После раскрасок карта сама выключается.
    put(h, &[("ShowState", "5")]);
    put(h, &[("ShowState", "0")]);
    assert_eq!(white(h), [false; 4]);
    toggle(h);
    assert!(!seen(h));
}

/// Модель, в которой есть всё, что прежний вид для плагинов показывает по-своему.
#[cfg(windows)]
fn old_world(p: &mut Pmx) {
    use mmd_format::pmx::{BoneFlags as F, GroupOffset, Ik, IkLink, VertexOffset};
    let plain = Bone::default();
    let bone = |name: &str, flags: F| Bone { name: name.into(), flags: plain.flags | flags, ..Bone::default() };
    let link = IkLink { bone: 4, limit: None };
    p.bones.extend([
        Bone { ik: Ik { target: 3, loop_count: 5, limit_angle: 1.0, links: vec![link] }, ..bone("ик", F::IK | F::MOVABLE) },
        bone("цель", F::empty()),
        Bone { tail_bone: 3, ..bone("звено", F::TAIL_IS_BONE) },
        Bone { inherit_parent: 1, layer: 2, ..bone("за головой", F::INHERIT_ROTATION) },
        Bone { inherit_parent: 1, layer: 1, inherit_ratio: 0.5, ..bone("вполовину", F::INHERIT_ROTATION) },
        Bone { fixed_axis: [1.0, 0.0, 0.0], ..bone("скрутка", F::FIXED_AXIS) },
        bone("ходит", F::MOVABLE),
    ]);
    p.morphs[0].offsets = MorphOffsets::Vertex(vec![VertexOffset { vertex: 1, offset: [0.0, 1.0, 0.0] }]);
    let morph = |name: &str, offsets| Morph { name: name.into(), offsets, ..p.morphs[0].clone() };
    let more = [
        morph("группа", MorphOffsets::Group(vec![GroupOffset { morph: 0, ratio: 0.5 }])),
        morph("удивление", MorphOffsets::Vertex(Vec::new())),
    ];
    p.morphs.extend(more);
    p.textures.push("own.bmp".into());
    p.materials[1].toon = Toon::Texture(p.textures.len() as i32 - 1);
    p.materials.push(Material { name: "третий".into(), toon: Toon::Shared(0), index_count: 0, ..p.materials[0].clone() });
    p.display_frames[1].items = vec![FrameItem::Morph(0), FrameItem::Bone(1), FrameItem::Morph(2)];
    let items = vec![FrameItem::Bone(1), FrameItem::Morph(1), FrameItem::Bone(2)];
    p.display_frames.push(DisplayFrame { name: "тело".into(), name_en: String::new(), special: false, items });
}

/// Плагин прежнего вида видит модель так, как её показывал PMX Editor, и его правки не портят остального.
/// Папки называют те же `PMX_OLD_EDITOR` и `PMX_QUIET_PLUGINS`.
#[test]
#[cfg(windows)]
fn an_old_plugin_sees_the_model_as_it_used_to() {
    let (Some(editor), Some(_)) = (std::env::var_os("PMX_OLD_EDITOR"), std::env::var_os("PMX_QUIET_PLUGINS")) else { return };
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("плагин-прежний", old_world);
    let mut harness = with_old_plugins(&fixture, editor.into(), fixture.path.clone());
    legacy(&mut harness);
    let h = &mut harness;
    let before = pmx(h).clone();
    let steps = |a: &App| a.document().unwrap().undo_steps();
    assert!(h.state_mut().run_old_plugin("QuietOld", None));
    wait_plugin(h, "две правки", &|a| a.last_error().is_some() || steps(a) == 2);
    assert_eq!(h.state().last_error(), None);
    let p = pmx(h).clone();
    let names = |p: &Pmx| p.morphs.iter().map(|m| m.name.clone()).collect::<Vec<_>>();
    assert_eq!(names(&p), ["улыбка", "другая", "удивление", "новый"]);
    assert_eq!(p.morphs[..3].iter().map(|m| &m.offsets).collect::<Vec<_>>(), before.morphs.iter().map(|m| &m.offsets).collect::<Vec<_>>());
    assert_eq!(p.morphs[3].offsets, MorphOffsets::Vertex(Vec::new()));
    let toon = |m: &Material| match m.toon {
        Toon::Texture(i) => usize::try_from(i).map(|i| p.textures[i].clone()).unwrap_or_default(),
        Toon::Shared(i) => i.to_string(),
    };
    assert_eq!(p.materials.iter().map(toon).collect::<Vec<_>>(), ["", "new.bmp", "0"]);
    use FrameItem::{Bone as B, Morph as M};
    let frames: Vec<_> = p.display_frames.iter().map(|f| (f.name.as_str(), f.special, f.items.clone())).collect();
    let faces = vec![M(1), M(0), B(1), M(2)];
    assert_eq!(frames, [("Root", true, vec![B(0)]), ("表情", true, faces), ("тело", false, vec![B(1), M(1), B(2), B(0)])]);
    use mmd_format::pmx::BoneFlags as F;
    assert_eq!((p.bones[0].name.as_str(), p.bones[1].name.as_str()), ("прежний вид", "по ссылкам"));
    assert!(p.bones[0].flags.contains(F::FIXED_AXIS | F::TAIL_IS_BONE) && near(p.bones[0].fixed_axis, [0.0, 1.0, 0.0], 1e-5));
    assert_eq!((p.bones[0].tail_bone, p.bones[4].tail_bone), (1, -1));
    assert_eq!((p.bones[5].inherit_parent, p.bones[6].inherit_parent, p.bones[6].inherit_ratio), (2, 3, 0.25));
    assert_eq!((&p.bones[2].ik, &p.bones[7], &p.bones[8]), (&before.bones[2].ik, &before.bones[7], &before.bones[8]));
}

/// Файл .x, который открывает плагин, сначала спрашивает у человека размер. Папки называют те же переменные.
#[test]
#[cfg(windows)]
fn a_plugin_waits_for_the_size_of_an_x_file() {
    let (Some(editor), Some(_)) = (std::env::var_os("PMX_OLD_EDITOR"), std::env::var_os("PMX_QUIET_PLUGINS")) else { return };
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("плагин-размер", old_world);
    let mut harness = with_old_plugins(&fixture, editor.into(), fixture.path.clone());
    legacy(&mut harness);
    let h = &mut harness;
    assert!(h.state_mut().export(fixture.path.with_extension("x")));
    assert!(h.state_mut().run_old_plugin("QuietOld", None));
    for _ in 0..1000 {
        h.step();
        if h.query_by_label("Регулировка размера").is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    press(h, Role::Button, "OK");
    wait_plugin(h, "ответ", &|a| a.last_error().is_some() || a.document().unwrap().pmx().bones[0].name == "после .x");
    assert_eq!(h.state().last_error(), None);
    assert!(near(pmx(h).vertices[1].position, [-50.0, 100.0, 0.0], 1e-2), "{:?}", pmx(h).vertices[1].position);
}

/// Размер файла .x, который открывает плагин: по OK файл вырастает, а отказ значит «размер 1».
#[test]
fn a_plugin_opens_an_x_file_at_the_asked_size() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("плагин-икс");
    let mut harness = open(&fixture.path, "Инфо");
    legacy(&mut harness);
    let h = &mut harness;
    let x = fixture.dir.join("ящик.x");
    assert!(h.state_mut().export(x.clone()));
    let size = pmx(h).vertices[1].position;
    let ask = |h: &mut Harness<'_, App>, words: &[&str]| {
        let ctx = h.ctx.clone();
        let reply = h.state_mut().answer_plugin(words, &ctx);
        h.run();
        reply
    };
    let path = x.display().to_string();
    let mut edges = Vec::new();
    for (button, factor, outlined) in [("OK", 10.0, true), ("OK", 10.0, false), ("Отмена", 1.0, true)] {
        assert_eq!(ask(h, &["bring", "size", &path]).unwrap(), [""; 0], "ответа ещё нет");
        assert!(h.query_by_label("Регулировка размера").is_some());
        if factor > 1.0 {
            shot(h, "плагин-размер");
        }
        let tick = h.get_by_role_and_label(Role::CheckBox, "Контур").accesskit_node().toggled();
        assert_eq!(tick, Some(eframe::egui::accesskit::Toggled::True), "окно открывается с галочкой");
        if !outlined {
            press(h, Role::CheckBox, "Контур");
        }
        press(h, Role::Button, button);
        assert!(h.query_by_label("Регулировка размера").is_none());
        assert!(near(pmx(h).vertices[1].position, size.map(|v| v * factor), 1e-2), "{button}");
        assert_eq!(h.state().last_error(), None);
        edges.push(pmx(h).materials[0].edge_size);
    }
    assert!(edges[2] > 0.0 && (edges[0] / edges[2] - 10.0).abs() < 1e-3, "с галочкой контур растёт вместе с размером: {edges:?}");
    assert_eq!(edges[1], edges[2], "без галочки контур остаётся прежним");
    // Другие файлы и файл, которого нет, размера не спрашивают.
    assert_eq!(ask(h, &["bring", "size", &fixture.path.display().to_string()]).unwrap(), ["1"]);
    assert!(ask(h, &["bring", "size", "нет такого.x"]).is_err());
    assert!(h.query_by_label("Регулировка размера").is_none());
}

/// Плагин выбирает грани, не трогая выбранных вершин.
#[test]
fn a_plugin_chooses_faces_and_leaves_the_vertices() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("плагин-грани");
    let mut harness = open(&fixture.path, "Инфо");
    legacy(&mut harness);
    let h = &mut harness;
    let mut say = |words: &[&str]| {
        let ctx = h.ctx.clone();
        let reply = h.state_mut().answer_plugin(words, &ctx).unwrap();
        h.run();
        reply.join(" ")
    };
    say(&["select", "vertices", "3"]);
    say(&["select", "faces", "1,99"]);
    assert_eq!((say(&["selected", "faces"]), say(&["selected", "vertices"])), ("1".to_owned(), "3".to_owned()));
    say(&["select", "faces", ""]);
    assert_eq!((say(&["selected", "faces"]), say(&["selected", "vertices"])), (String::new(), "3".to_owned()));
}

/// Стандартные «Параметры эффекта» лежат в `ViewSetting/fx.xml`, и при запуске берутся оттуда.
#[test]
fn the_usual_effect_is_kept_in_its_file() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("эффект-стандартный");
    let (first, second) = (fixture.dir.join("первый.fx"), fixture.dir.join("второй.fx"));
    fs::write(&first, "это не эффект").unwrap();
    fs::write(&second, "это не эффект").unwrap();
    let info = |path: &Path| pmx_app::FxInfo { enable: false, watch: false, edge: true, path: Some(path.to_owned()) };
    let taken = fixture.dir.join("взятый.xml");
    fs::write(&taken, info(&first).to_xml()).unwrap();
    let settings = fixture.dir.join("settings.json");
    let mut harness = open_with_settings(&fixture.path, &settings);
    legacy(&mut harness);
    let h = &mut harness;
    run(h, "Эффекты (.fx)…");
    h.state_mut().load_fx(&taken);
    h.run();
    press(h, Role::Button, "Эффект: Файл");
    press(h, Role::Button, "Сохранить по умолчанию");
    press(h, Role::Button, "Да");
    let file = fixture.dir.join("ViewSetting").join("fx.xml");
    assert_eq!(fs::read_to_string(&file).unwrap(), info(&first).to_xml());
    drop(harness);
    fs::write(&file, info(&second).to_xml()).unwrap();
    let mut harness = open_with_settings(&fixture.path, &settings);
    run(&mut harness, "Эффекты (.fx)…");
    assert!(typed(&harness, "Файл эффекта").ends_with("второй.fx"), "{}", typed(&harness, "Файл эффекта"));
}

/// Отдать редактору модель так, как это делает программа плагинов: `tail` — слова после списка номеров.
fn update(h: &mut Harness<'_, App>, fixture: &Fixture, next: &Pmx, kind: &str, tail: &[&str]) {
    let file = fixture.dir.join("от плагина.pmx");
    next.save(&file).unwrap();
    let file = file.display().to_string();
    let ctx = h.ctx.clone();
    let words = [&["update", file.as_str(), "0", kind, "*"], tail].concat();
    h.state_mut().answer_plugin(&words, &ctx).unwrap();
    h.run();
}

/// Веса правки плагина приводятся в порядок, как кнопкой «Нормализ.», а новый вид берёт их как есть.
#[test]
fn weights_of_a_plugin_are_normalized() {
    use mmd_format::pmx::Skinning::{Bdef2, Bdef4};
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("плагин-веса");
    let mut harness = open(&fixture.path, "Инфо");
    let h = &mut harness;
    let mut next = pmx(h).clone();
    next.vertices[0].skinning = Bdef2 { bones: [0, 1], weight: 0.25 };
    next.vertices[1].skinning = Bdef4 { bones: [0, 1, 1, 0], weights: [0.1, 0.5, 0.2, 0.1] };
    let skins = |h: &Harness<'_, App>| [0, 1].map(|v| pmx(h).vertices[v].skinning);
    update(h, &fixture, &next, "all", &["2", "0"]);
    assert_eq!(skins(h), [0, 1].map(|v| next.vertices[v].skinning));
    legacy(h);
    update(h, &fixture, &next, "bones", &["2", "0"]);
    assert_eq!(skins(h), [0, 1].map(|v| next.vertices[v].skinning), "вершин плагин не называл");
    update(h, &fixture, &next, "vertices", &["2", "0"]);
    // Сумма четырёх весов остаётся какой была.
    let sorted = Bdef4 { bones: [1, 1, 0, 0], weights: [0.5, 0.2, 0.1, 0.1] };
    assert_eq!(skins(h), [Bdef2 { bones: [1, 0], weight: 0.75 }, sorted]);
}

/// Версию и число наборов UV называет плагин: библиотека в файле пересчитывает их по-своему.
#[test]
fn a_plugin_names_the_header_itself() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("плагин-заголовок");
    let mut harness = open(&fixture.path, "Инфо");
    legacy(&mut harness);
    let h = &mut harness;
    let next = pmx(h).clone();
    let header = |h: &Harness<'_, App>| (pmx(h).header.version, pmx(h).header.additional_uv_count);
    assert_eq!(header(h), (2.0, 0));
    update(h, &fixture, &next, "bones", &["2.1", "3"]);
    assert_eq!(header(h), (2.0, 0), "при частичной записи заголовок прежний");
    update(h, &fixture, &next, "all", &["2.1", "3"]);
    assert_eq!(header(h), (2.1, 3));
    update(h, &fixture, &next, "all", &["old", ""]);
    assert_eq!(header(h), (2.1, 3), "у прежнего вида заголовка PMX нет");
    update(h, &fixture, &next, "header", &["2", "1"]);
    assert_eq!(header(h), (2.0, 1));
    update(h, &fixture, &next, "all", &["7", "9"]);
    assert_eq!(header(h), (2.0, 4), "такой версии нет");
}

/// После правки прежнего вида звенья без предела получают его по имени кости, а уровень костей не ниже родительского.
#[test]
fn bones_of_an_old_plugin_get_limits_and_layers() {
    use mmd_format::pmx::{BoneFlags, Ik, IkLimit, IkLink, NONE};
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("плагин-пределы");
    let mut harness = open(&fixture.path, "Инфо");
    let h = &mut harness;
    let mut next = pmx(h).clone();
    let own = IkLimit { lower: [-1.0; 3], upper: [1.0; 3] };
    let first = next.bones.len() as i32;
    let bone = |name: &str, parent: i32, layer: i32| Bone { name: name.into(), parent, layer, ..Bone::default() };
    next.bones.extend([bone("左ひざ", NONE, 2), bone("右ひざ", first, 0), bone("нога", first + 1, 1)]);
    let links = [(first, None), (first + 1, Some(own)), (first + 2, None)].map(|(bone, limit)| IkLink { bone, limit });
    let chain = &mut next.bones[first as usize + 2];
    chain.flags.set(BoneFlags::IK, true);
    chain.ik = Ik { target: 0, links: links.into(), ..Ik::default() };
    let seen = |h: &Harness<'_, App>| {
        let bones = &pmx(h).bones[first as usize..];
        let limits: Vec<_> = bones[2].ik.links.iter().map(|l| l.limit.map(|l| l.lower[1])).collect();
        (limits, bones.iter().map(|b| b.layer).collect::<Vec<_>>())
    };
    let before = (vec![None, Some(-1.0), None], vec![2, 0, 1]);
    update(h, &fixture, &next, "all", &["old", ""]);
    assert_eq!(seen(h), before, "новый вид ничего не добавляет");
    legacy(h);
    update(h, &fixture, &next, "all", &["2", "0"]);
    assert_eq!(seen(h), before, "новый вид модели получает то, что записал плагин");
    update(h, &fixture, &next, "morphs", &["old", ""]);
    assert_eq!(seen(h), before);
    update(h, &fixture, &next, "chains", &["old", ""]);
    assert_eq!(seen(h), (vec![Some(0.0), Some(-1.0), None], vec![2, 2, 2]));
}

/// Модель прежнего вида сама читает и пишет PMD, как бы ни назывался файл; о повреждённом спрашивают человека.
#[test]
fn an_old_plugin_reads_and_writes_pmd() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("плагин-pmd");
    let mut harness = open(&fixture.path, "Инфо");
    legacy(&mut harness);
    let h = &mut harness;
    let ctx = h.ctx.clone();
    let mut ask = |words: &[&str]| h.state_mut().answer_plugin(words, &ctx);
    let place = |name: &str| fixture.dir.join(name).display().to_string();
    let (from, to) = (fixture.path.display().to_string(), place("записан.dat"));
    assert_eq!(ask(&["convert", &from, "write", &to]).unwrap(), [""; 0]);
    assert!(mmd_format::pmd::is_pmd(&fs::read(&to).unwrap()));
    let read = ask(&["convert", &to, "pmd"]).unwrap();
    assert_eq!(Pmx::from_bytes(&fs::read(&read[0]).unwrap()).unwrap().bones.len(), 2);
    fs::write(&to, "это не модель").unwrap();
    let asked = ask(&["convert", &to, "pmd"]).unwrap();
    assert_eq!((asked[0].as_str(), asked[3].as_str()), ("", "Подтверждение"));
    assert!(asked[2].contains("Проигнорировать"));
    assert!(ask(&["convert", &to, "ex"]).is_err() && ask(&["convert", &to]).is_err());
}

/// Плагин слышит о любой клавише: отдельно о Shift, Ctrl и Alt, о знаках и о цифровом блоке.
#[test]
fn plugins_hear_every_key() {
    use eframe::egui::{Event, Modifiers};
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("плагин-клавиши");
    let mut harness = open(&fixture.path, "Инфо");
    legacy(&mut harness);
    let h = &mut harness;
    let ctx = h.ctx.clone();
    h.state_mut().answer_plugin(&["guest", "listen", "views", "1"], &ctx).unwrap();
    h.hover_at(h.ctx.content_rect().center());
    h.run_steps(2);
    // Первое событие уходит сразу, и следующие ждут ответа на него.
    let key = |key, pressed, modifiers| Event::Key { key, physical_key: None, pressed, repeat: false, modifiers };
    h.event(key(Key::A, true, Modifiers::NONE));
    h.run_steps(2);
    let waiting = h.state().plugin_events().len();
    h.event(key(Key::ShiftLeft, true, Modifiers::SHIFT));
    h.event(key(Key::Comma, true, Modifiers::NONE));
    h.event(key(Key::Comma, false, Modifiers::NONE));
    h.event(key(Key::AltRight, false, Modifiers::NONE));
    h.run_steps(2);
    assert_eq!(h.state().plugin_events()[waiting..], [(11, 16 | 1 << 16), (11, 188), (12, 188), (12, 18)]);
    // В настоящем окне номера даёт сама Windows: цифры и знаки блока там свои.
    sabi_ui::native::note_key(true, 97);
    sabi_ui::native::note_key(false, 106);
    h.run_steps(2);
    assert_eq!(h.state().plugin_events()[waiting + 4..], [(11, 97), (12, 106)]);
}

/// «Параметры эффекта» тянутся только в ширину и не дальше 1064 точек внутри.
#[test]
fn the_effect_window_grows_sideways_to_its_limit() {
    use eframe::egui::vec2;
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("эффект-ширина");
    let mut harness = open(&fixture.path, "Инфо");
    legacy(&mut harness);
    let h = &mut harness;
    run(h, "Эффекты (.fx)…");
    h.run_steps(3);
    shot(h, "эффект_узкое");
    let rect = |h: &Harness<'_, App>, name: &str| h.get_by_role_and_label(Role::Button, name).rect();
    // Место кнопки — от левого края окна: у края экрана оно сдвигается само.
    let places = |h: &Harness<'_, App>| ["...", "OK", "Отмена"].map(|name| rect(h, name).min - rect(h, "Эффект: Файл").min);
    let before = places(h);
    // Дальше предела окно не идёт, сколько ни тяни.
    for (by, wide) in [(150.0, 150.0), (900.0, 616.0)] {
        let corner = rect(h, "Отмена").right_bottom() + vec2(12.0, 7.0);
        drag(h, corner, corner + vec2(by, 90.0));
        h.run_steps(5);
        for (now, was) in places(h).into_iter().zip(before) {
            let moved = now - was;
            assert!((moved.x - wide).abs() < 8.0 && moved.y.abs() < 0.5, "{by}: {moved:?}");
        }
    }
    shot(h, "эффект_широкое");
}

/// Модель от настоящей программы плагинов: веса, заголовок, чтение и запись файлов моделью прежнего вида.
/// Папки называют те же `PMX_OLD_EDITOR` и `PMX_QUIET_PLUGINS`.
#[test]
#[cfg(windows)]
fn a_plugin_keeps_its_weights_and_its_files() {
    let (Some(editor), Some(_)) = (std::env::var_os("PMX_OLD_EDITOR"), std::env::var_os("PMX_QUIET_PLUGINS")) else { return };
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("плагин-файлы");
    let mut harness = with_old_plugins(&fixture, editor.into(), fixture.path.clone());
    legacy(&mut harness);
    let h = &mut harness;
    assert!(h.state_mut().run_old_plugin("QuietFiles", None));
    wait_plugin(h, "файлы", &|a| a.last_error().is_some() || a.document().unwrap().pmx().info.name == "прочитано");
    assert_eq!(h.state().last_error(), None);
    let p = pmx(h);
    assert_eq!((p.header.version, p.header.additional_uv_count), (2.1, 2));
    let halves =
        |v: usize| matches!(p.vertices[v].skinning, mmd_format::pmx::Skinning::Bdef2 { weight, .. } if (weight - 0.5).abs() < 1e-6);
    assert!(halves(0) && halves(1), "{:?}", &p.vertices[..2]);
}

/// У видов «Редактора морфа» свои файлы параметров: «Сохранить» их пишет, а редактор при открытии читает.
#[test]
fn the_views_of_the_morph_editor_keep_their_own_look() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("морф-показ");
    let settings = fixture.dir.join("settings.json");
    let [left, right] = ["_MorphEditL.vdt", "_MorphEditR.vdt"].map(|name| fixture.dir.join("ViewSetting").join(name));
    let mut harness = open_with_settings(&fixture.path, &settings);
    legacy(&mut harness);
    let h = &mut harness;
    let main = h.state().look_text();
    let look = |h: &mut Harness<'_, App>, side: usize| h.state_mut().sculpted().expect("редактор открыт")[side].look_text();
    run(h, "Собрать морф правкой…");
    press(h, Role::Button, "Морф: Вид");
    press(h, Role::CheckBox, "Параметры правого...");
    press(h, Role::CheckBox, "Норм");
    assert!(look(h, 1).contains("<ShowNormal>true<") && !right.exists());
    press(h, Role::Button, "Файл");
    press(h, Role::Button, "Сохранить");
    press(h, Role::Button, "Да");
    assert!(fs::read_to_string(&right).unwrap().contains("<ShowNormal>true<"));
    assert!(!left.exists(), "левый вид не сохраняли");
    fs::write(&left, look(h, 0).replace("<BackColor>-1<", "<BackColor>-16777216<")).unwrap();
    drop(harness);

    let mut harness = open_with_settings(&fixture.path, &settings);
    let h = &mut harness;
    run(h, "Собрать морф правкой…");
    let (one, two) = (look(h, 0), look(h, 1));
    assert!(one.contains("<BackColor>-16777216<") && one.contains("<ShowNormal>false<"), "{one}");
    assert!(two.contains("<BackColor>-1<") && two.contains("<ShowNormal>true<"), "{two}");
    assert_eq!(h.state().look_text(), main, "главного окна это не касается");
}

/// Ctrl+I и Ctrl+L возвращают вершины целиком: PMX Editor по Ctrl+I забывал о развёртке, и правка морфа
/// UV не сбрасывалась. Вопросы редактора — словами PMX Editor.
#[test]
fn the_morph_editor_resets_vertices_and_asks_in_old_words() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("морф-сброс");
    let mut harness = open(&fixture.path, "vertices");
    legacy(&mut harness);
    let h = &mut harness;
    let base = pmx(h).vertices[1].clone();
    let mut other = pmx(h).clone();
    (other.vertices[1].position[1], other.vertices[1].normal, other.vertices[1].uv) = (11.0, [1.0, 0.0, 0.0], [0.5, 0.25]);
    let file = fixture.path.with_file_name("другая.pmx");
    other.save(&file).unwrap();
    let vertex =
        |h: &mut Harness<'_, App>| h.state_mut().sculpted().expect("редактор открыт")[0].document().unwrap().pmx().vertices[1].clone();
    run(h, "Собрать морф правкой…");
    for key in [Key::I, Key::L] {
        h.state_mut().sculpt_from(file.clone());
        h.run();
        assert_eq!(vertex(h).uv, [0.5, 0.25]);
        h.state_mut().sculpted().unwrap()[0].pick_vertices([1]);
        h.key_press_modifiers(Modifiers::COMMAND, key);
        h.run();
        let now = vertex(h);
        assert_eq!((now.position, now.normal, now.uv), (base.position, base.normal, base.uv), "{key:?}");
    }

    h.key_press_modifiers(Modifiers::COMMAND, Key::M);
    h.run();
    assert_eq!(h.state().asked(), Some("Применить изменения зеркальной копии?"));
    press(h, Role::Button, "Нет");
    h.state_mut().sculpt_from(file.clone());
    h.run();
    press(h, Role::Button, "Добавить");
    assert_eq!(h.state().asked(), Some("Морф (добавить). Вы уверены?"));
    press(h, Role::Button, "Да");
    assert_eq!(h.state().asked(), Some("Оставить или создать?"));
    press(h, Role::Button, "Да");
    h.state_mut().sculpt_files(vec![file]);
    h.run();
    assert_eq!(h.state().asked(), Some("Вы хотите создать морф?"));
    press(h, Role::Button, "Да");
    press(h, Role::Button, "OK");
    press(h, Role::Button, "OK");
    assert_eq!(h.state().asked(), Some("Сохранить или создать?"));
    press(h, Role::Button, "Нет");
    run(h, "Открыть редактор морфа");
    press(h, Role::Button, "Применить");
    assert_eq!(h.state().asked(), Some("Морф (обновить). Вы уверены?"));
}

/// Плагин меняет размер и свет: C вершин SDEF встаёт на линию костей, а свет проходит через ползунки по сотым.
#[test]
fn a_plugin_sets_the_size_and_the_light_as_in_the_old_editor() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("плагин-размер", |p| {
        p.vertices[1].skinning =
            mmd_format::pmx::Skinning::Sdef { bones: [0, 1], weight: 0.5, c: [3.0, 3.0, 3.0], r0: [0.0; 3], r1: [0.0, 8.0, 0.0] };
    });
    let mut harness = open(&fixture.path, "Инфо");
    let ctx = harness.ctx.clone();
    let light = |h: &mut Harness<'_, App>, to: &str| {
        let told = h.state_mut().answer_plugin(&["view", "direction", to], &ctx).unwrap().join(",");
        told.split(',').map(|n| n.parse::<f32>().unwrap()).collect::<Vec<_>>()
    };
    assert_eq!(light(&mut harness, "0.126,-3,0.5"), [0.126, -3.0, 0.5], "новый вид берёт числа как есть");
    legacy(&mut harness);
    let h = &mut harness;
    assert_eq!(light(h, "0.129,-0.999,1"), [0.12, -0.99, 1.0]);
    assert_eq!(light(h, "0.5,-1.5,0.25"), [0.33, -1.0, 0.16], "длинный вектор укорачивается целиком");
    assert_eq!(light(h, "0,0,0"), [0.0; 3]);
    let ctx = h.ctx.clone();
    h.state_mut().answer_plugin(&["resize", "2", "0"], &ctx).unwrap();
    let mmd_format::pmx::Skinning::Sdef { c, .. } = pmx(h).vertices[1].skinning else { panic!("SDEF") };
    assert!(near(c, [0.0, 20.0, 0.0], 1e-4), "{c:?}");
}

/// Плагин слышит «мышь над моделью» раньше «вошла», а пока левая кнопка выбирает — не слышит движений вовсе.
#[test]
fn plugins_hear_no_moves_while_the_left_button_selects() {
    use eframe::egui::vec2;
    const MOVE: u32 = 2;
    const DOWN: u32 = 3;
    const OVER: u32 = 1011;
    const ENTER: u32 = 1014;
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("плагины-рамка");
    let mut harness = open(&fixture.path, "Инфо");
    legacy(&mut harness);
    let h = &mut harness;
    let ctx = h.ctx.clone();
    let told =
        |h: &mut Harness<'_, App>, words: &[&str]| h.state_mut().answer_plugin(&[&["guest"], words].concat(), &ctx).unwrap().join("|");
    let file = fixture.dir.join("доска.pmx");
    sample_model().save(&file).unwrap();
    let id = told(h, &["add", &file.display().to_string(), &fixture.dir.display().to_string(), "доска", "", "1", "1"]);
    told(h, &["keys", &id, ""]);
    told(h, &["listen", "models", &id]);
    told(h, &["listen", "views", "1"]);
    // Первое событие уходит сразу, остальные ждут ответа на него.
    let empty = at(h, [-7.0, 5.0, 0.0]);
    h.hover_at(empty);
    h.run();
    h.hover_at(empty + vec2(0.0, 5.0));
    h.run();
    let before = h.state().plugin_mouse_events().len();
    let board = at(h, [1.0, 4.0, 0.0]);
    h.hover_at(board);
    h.run();
    let heard = h.state().plugin_mouse_events();
    let places = [OVER, ENTER].map(|kind| heard.iter().position(|k| *k == kind).expect("событие"));
    assert!(places[0] < places[1], "{heard:?} после {before}");

    h.hover_at(empty);
    h.run();
    h.drag_at(empty);
    h.run();
    let pressed = h.state().plugin_mouse_events();
    assert_eq!(pressed.last(), Some(&DOWN), "{pressed:?}");
    for to in [empty + vec2(0.0, 20.0), board] {
        h.hover_at(to);
        h.run();
    }
    assert_eq!(h.state().plugin_mouse_events(), pressed, "рамка");
    h.drop_at(board);
    h.run();
    let released = h.state().plugin_mouse_events().len();
    h.hover_at(board + vec2(0.0, 5.0));
    h.run();
    let heard = h.state().plugin_mouse_events();
    assert!(heard[released..].contains(&MOVE) && heard.contains(&OVER), "{heard:?}");
}
