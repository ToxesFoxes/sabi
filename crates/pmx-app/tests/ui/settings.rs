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
    // «Ось» в PMX Editor возвращает размер привязок.
    put(h, &[("JointSize", "2")]);
    right_click(h, "Ось:");
    assert_eq!((row(h, "JointSize"), row(h, "BodyAxisSize")), ("0.3".into(), "7".into()));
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

/// Цвета весов берутся из файла, а цвет выбранной привязки PMX Editor туда пишет, но обратно не читает.
#[test]
fn the_colours_of_weights_come_from_the_file() {
    let Some(_gpu) = gpu_slot() else { return };
    let mut place = [0.0; 3];
    let fixture = Fixture::with("показ-цвета-весов", |p| {
        p.vertices[1].skinning = pmx::Skinning::Bdef1 { bone: 1 };
        place = p.vertices[1].position;
    });
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    let h = &mut harness;
    let joint = row(h, "JointSColor");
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
    assert_eq!(row(h, "JointSColor"), joint);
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
