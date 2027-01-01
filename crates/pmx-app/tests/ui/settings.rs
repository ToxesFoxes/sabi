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

    let h = &mut harness;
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
