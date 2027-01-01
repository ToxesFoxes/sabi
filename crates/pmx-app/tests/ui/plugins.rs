//! Прежний вид Sabi ведёт себя как PMX Editor: plugins.

use super::*;

fn ask(harness: &mut Harness<'_, App>, words: &[&str]) -> Result<Vec<String>, String> {
    let ctx = harness.ctx.clone();
    harness.state_mut().answer_plugin(words, &ctx)
}

fn told(harness: &mut Harness<'_, App>, words: &[&str]) -> String {
    ask(harness, words).unwrap().join("|")
}

/// В меню «Плагины» нет наших сценариев, а без папки старого редактора стоит строка, которая о ней спрашивает.
#[test]
fn the_plugin_menu_offers_the_folder_of_the_old_editor() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("плагины-меню");
    let mut harness = open(&fixture.path, "Инфо");
    legacy(&mut harness);
    for name in ["Правка", "Плагины"] {
        press(&mut harness, Role::Button, name);
    }
    shot(&mut harness, "плагины_меню");
    for script in ["Контур", "Нумерация", "Сводка"] {
        assert!(harness.query_all_by_label(script).next().is_none(), "{script}");
    }
    press(&mut harness, Role::Button, "Плагины старого редактора…");
    harness.run_steps(3);
    shot(&mut harness, "плагины_папка");
    assert!(harness.query_by_label("папка не указана").is_some());
}

/// Списки плагинов раскрашены так же, как списки самого редактора.
#[test]
fn plugins_are_told_the_list_colours() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("плагины-цвета");
    let mut harness = open(&fixture.path, "Инфо");
    let mut colors = |kind: &str| told(&mut harness, &["colors", kind]).split(',').map(|n| n.parse().unwrap()).collect::<Vec<u8>>();
    let groups = colors("groups");
    assert_eq!((groups.len(), &groups[9..12], &groups[45..]), (48, &[127, 255, 212][..], &[127, 127, 0][..]));
    assert_eq!(["bones", "modes", "panels"].map(|kind| colors(kind).len()), [30, 9, 15]);
    assert!(ask(&mut harness, &["colors", "чепуха"]).is_err());
}

/// Картинка становится плоскостью и без плагинов старого редактора.
#[test]
fn a_picture_is_imported_as_a_plane() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("плагины-картинка");
    let mut harness = open(&fixture.path, "Инфо");
    let picture = fixture.dir.join("картинка.png");
    image::RgbaImage::from_pixel(40, 20, image::Rgba([255, 0, 0, 255])).save(&picture).unwrap();
    legacy(&mut harness);
    harness.state_mut().import_files(vec![picture], false);
    harness.run_steps(3);
    harness.get_all_by_label("OK").last().unwrap().click();
    harness.run_steps(5);
    let made = pmx(&harness);
    assert_eq!((made.materials[0].name.as_str(), made.textures[0].as_str(), made.faces.len()), ("картинка", "картинка.png", 6));
    assert_eq!(made.vertices[0].position, [-2.0, 1.0, 0.0]);
    assert_eq!((made.vertices[0].uv, made.materials[0].diffuse), ([0.0, 0.0], [0.5, 0.5, 0.5, 1.0]));
    shot(&mut harness, "плагины_картинка");
}

/// Ползунок плагина: первая правка открывает шаг, следующие под замком вливаются в него, и одна отмена
/// возвращает всё к началу. Правки человека между ними остаются целы и своим шагом.
#[test]
fn a_dragged_slider_of_a_plugin_is_one_undo_step() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("плагины-шаги");
    let mut harness = open(&fixture.path, "Инфо");
    legacy(&mut harness);
    let state = ask(&mut harness, &["state"]).unwrap();
    let start = Pmx::load(Path::new(&state[0])).unwrap();
    let file = fixture.dir.join("правка.pmx");
    let send = |harness: &mut Harness<'_, App>, red: f32, lock: &str| {
        let mut next = start.clone();
        next.materials[0].diffuse[0] = red;
        next.save(&file).unwrap();
        ask(harness, &["update", &file.display().to_string(), lock, "materials", "0"]).unwrap();
    };
    let steps = |harness: &Harness<'_, App>| harness.state().document().unwrap().undo_steps();
    for (n, red) in [0.1, 0.2, 0.3].into_iter().enumerate() {
        send(&mut harness, red, if n == 0 { "0" } else { "1" });
    }
    assert_eq!((steps(&harness), pmx(&harness).materials[0].diffuse[0]), (1, 0.3));

    // Человек переименовал кость: снимок плагина о ней не знает, но и не откатывает её.
    let ctx = harness.ctx.clone();
    harness.state_mut().answer_plugin(&["resize", "2", "0"], &ctx).unwrap();
    let grown = pmx(&harness).vertices[0].position;
    send(&mut harness, 0.4, "1");
    assert_eq!((pmx(&harness).vertices[0].position, pmx(&harness).materials[0].diffuse[0]), (grown, 0.4));
    assert_eq!(steps(&harness), 3, "в чужой шаг правка не попадает");

    // Первая правка ничего не меняет, как у «Каркасов и Привязок»: шаг открывает первая под замком.
    send(&mut harness, 0.4, "0");
    assert_eq!(steps(&harness), 3);
    send(&mut harness, 0.5, "1");
    send(&mut harness, 0.6, "1");
    assert_eq!(steps(&harness), 4);
    undo(&mut harness);
    assert_eq!(pmx(&harness).materials[0].diffuse[0], 0.4);
}

/// «Каркасы и Привязки (маскировка)»: тела и соединения прячутся в каждом виде отдельно.
#[test]
fn plugins_hide_bodies_in_each_view() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("плагины-видимость", |p| {
        let body = |x: f32| pmx::RigidBody { size: [1.0; 3], position: [x, 5.0, 0.0], ..pmx::RigidBody::default() };
        p.rigid_bodies = vec![body(0.0), body(6.0)];
        p.joints = vec![pmx::Joint::default(); 2];
    });
    let mut harness = open(&fixture.path, "Инфо");
    legacy(&mut harness);
    harness.run_steps(3);
    told(&mut harness, &["view", "bodies", "1"]);
    harness.run_steps(3);
    let whole = harness.render().unwrap();
    shot(&mut harness, "плагины_тела");
    assert_eq!(told(&mut harness, &["window", "view", "bodies"]), "1,1");
    assert_eq!(told(&mut harness, &["window", "view", "bodies", "1,0"]), "1,0");
    assert_eq!(told(&mut harness, &["window", "view", "joints", "0"]), "0,1");
    harness.run_steps(3);
    let part = harness.render().unwrap();
    shot(&mut harness, "плагины_тела_скрыты");
    assert_ne!(whole.as_raw(), part.as_raw(), "скрытое тело не рисуется");
    // Ради одного вопроса добавочный вид не заводится, а видимость у него своя.
    assert_eq!(told(&mut harness, &["window", "second", "bodies"]), "1,1");
    assert!(harness.state().second().is_none());
    assert_eq!(told(&mut harness, &["window", "second", "bodies", "0,1"]), "0,1");
    assert_eq!(told(&mut harness, &["window", "view", "bodies"]), "1,0");
    assert_eq!(told(&mut harness, &["window", "view", "bodies", "1,1"]), "1,1");
    harness.run_steps(3);
    assert_eq!(whole.as_raw(), harness.render().unwrap().as_raw());
}

/// «Сохранять состояние окон» спрашивает и ставит вкладку, место, размер, состояние и видимость всех окон.
#[test]
fn plugins_remember_and_restore_the_windows() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("плагины-окна");
    let mut harness = open(&fixture.path, "Инфо");
    // В новом виде таких окон нет: отказ не даёт плагину затереть запомненное.
    assert!(ask(&mut harness, &["window", "main", "place"]).is_err());
    assert_eq!(told(&mut harness, &["window", "view", "visible"]), "1");
    legacy(&mut harness);
    assert_eq!(told(&mut harness, &["window", "main", "page"]), "0");
    assert_eq!(told(&mut harness, &["window", "main", "page", "4"]), "4");
    harness.run_steps(3);
    assert!(
        harness.query_by_role_and_label(Role::Tab, "Кости").unwrap().accesskit_node().toggled()
            == Some(eframe::egui::accesskit::Toggled::True)
    );
    for name in ["display", "select", "mask", "object", "build", "paint", "sets"] {
        assert_eq!(told(&mut harness, &["window", name, "visible"]), "0", "{name}");
        assert_eq!(told(&mut harness, &["window", name, "visible", "1"]), "1", "{name}");
        assert_eq!(told(&mut harness, &["window", name, "place", "40,50"]), "40,50", "{name}");
    }
    harness.run_steps(5);
    shot(&mut harness, "плагины_окна");
    for title in ["Маскировка", "Помощник выделения", "Рисование веса и UV"] {
        assert!(harness.query_all_by_label(title).next().is_some(), "{title}");
    }
    for name in ["view", "second"] {
        assert_eq!(told(&mut harness, &["window", name, "size", "1000,700"]), "1000,700", "{name}");
        assert_eq!(told(&mut harness, &["window", name, "state", "2"]), "2", "{name}");
    }
    // Размер и место помнятся и без самого окна.
    assert!(harness.state().second().is_none());
    assert_eq!(told(&mut harness, &["window", "second", "visible", "0"]), "0");
    assert!(harness.state().second().is_none());
    assert_eq!(told(&mut harness, &["window", "second", "visible", "1"]), "1");
    assert!(harness.state().is_second_shown());
    assert_eq!(told(&mut harness, &["window", "display:second", "visible", "1"]), "1");
    assert_eq!(told(&mut harness, &["window", "display:transform", "visible", "1"]), "0");
    assert_eq!(told(&mut harness, &["window", "display", "page", "2"]), "2");
    assert!(ask(&mut harness, &["window", "mask", "size"]).is_err());
}

/// Параметры показа: у добавочного вида они свои, окружающий свет сразу меняет картинку, файл читается и пишется.
#[test]
fn plugins_set_up_each_view_on_its_own() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("плагины-параметры");
    let mut harness = open(&fixture.path, "Инфо");
    legacy(&mut harness);
    harness.run_steps(3);
    let usual = harness.render().unwrap();
    told(&mut harness, &["view", "ambient", "0,1,0", "second"]);
    assert_ne!(told(&mut harness, &["view", "ambient", ""]), "0,1,0");
    harness.run_steps(3);
    assert_eq!(usual.as_raw(), harness.render().unwrap().as_raw());
    assert_eq!(told(&mut harness, &["view", "ambient", "0,0,0"]), "0,0,0");
    harness.run_steps(3);
    shot(&mut harness, "плагины_окружение");
    assert_ne!(usual.as_raw(), harness.render().unwrap().as_raw(), "окружающий свет виден");

    for (name, value) in [("marks", "0"), ("hidden_bones", "1"), ("solids", "1"), ("weighted_only", "1"), ("shaded", "0")] {
        assert_eq!(told(&mut harness, &["view", name, value]), value, "{name}");
    }
    for (name, value) in [("dot_size", "3"), ("joint_size", "2"), ("fov", "60"), ("fill", "4"), ("toon", "2"), ("smooth", "2")] {
        assert_eq!(told(&mut harness, &["view", name, value]), value, "{name}");
    }
    assert_eq!(told(&mut harness, &["view", "smooth", "0"]), "0");
    told(&mut harness, &["view", "light", "1,0,0"]);
    told(&mut harness, &["view", "light_reset", ""]);
    assert_ne!(told(&mut harness, &["view", "light", ""]), "1,0,0");

    let file = fixture.dir.join("вид.vdt").display().to_string();
    told(&mut harness, &["view", "save", &file]);
    told(&mut harness, &["view", "reset"]);
    assert_eq!(["fill", "ambient"].map(|name| told(&mut harness, &["view", name, ""])), ["0", "1,1,1"]);
    assert_eq!(told(&mut harness, &["view", "load", &file]), "1");
    assert_eq!(["fill", "ambient"].map(|name| told(&mut harness, &["view", name, ""])), ["4", "0,0,0"]);
    assert_eq!(told(&mut harness, &["view", "load", "нет такого"]), "0");
}

/// Ползунок настоящего плагина — один шаг, а закрытие программы даёт плагинам договорить: настройки они
/// записывают, когда их отпускают. Папки называют те же `PMX_OLD_EDITOR` и `PMX_QUIET_PLUGINS`.
#[test]
#[cfg(windows)]
fn a_real_plugin_drags_and_says_goodbye() {
    let (Some(editor), Some(_), Some(place)) =
        (std::env::var_os("PMX_OLD_EDITOR"), std::env::var_os("PMX_QUIET_PLUGINS"), std::env::var_os("PMX_QUIET_END"))
    else {
        return;
    };
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("real_end");
    let mut harness = with_old_plugins(&fixture, editor.into(), fixture.path.clone());
    legacy(&mut harness);
    let name = pmx(&harness).bones[0].name.clone();
    assert!(harness.state_mut().run_old_plugin("QuietSlider", None));
    wait_plugin(&mut harness, "ползунок", &|a| a.document().unwrap().pmx().materials[0].diffuse[0] == 0.75);
    assert_eq!((harness.state().document().unwrap().undo_steps(), &pmx(&harness).bones[0].name), (1, &name));
    told(&mut harness, &["window", "main", "page", "3"]);
    let _ = fs::remove_file(&place);
    let start = std::time::Instant::now();
    eframe::App::on_exit(harness.state_mut());
    eprintln!("прощание: {:.2} с", start.elapsed().as_secs_f32());
    assert_eq!(fs::read_to_string(&place).unwrap(), "page 3");
    // Ждали самих плагинов, а не срока.
    assert!(start.elapsed() < Duration::from_secs(2));
}

/// Настоящее «Сохранять состояние окон», если его библиотека лежит среди пробных: записывает окна, когда
/// программа закрывается, и возвращает их при следующем запуске плагинов.
#[test]
#[cfg(windows)]
fn the_real_window_keeper_restores_the_windows() {
    let (Some(editor), Some(quiet)) = (std::env::var_os("PMX_OLD_EDITOR"), std::env::var_os("PMX_QUIET_PLUGINS")) else { return };
    let memory = Path::new(&quiet).join("ViewStateSave.dat");
    if !memory.with_extension("dll").is_file() {
        return;
    }
    let Some(_gpu) = gpu_slot() else { return };
    // Файл рядом с библиотекой и есть её галочка «включено».
    fs::write(&memory, "").unwrap();
    let fixture = Fixture::new("real_keeper");
    let mut harness = with_old_plugins(&fixture, editor.into(), fixture.path.clone());
    legacy(&mut harness);
    let set = [["main", "page", "5"], ["mask", "visible", "1"], ["mask", "place", "70,80"], ["second", "size", "900,650"]];
    for [name, what, value] in set {
        told(&mut harness, &["window", name, what, value]);
    }
    eframe::App::on_exit(harness.state_mut());
    let kept = fs::read_to_string(&memory).unwrap();
    eprintln!("{kept}");
    assert!(kept.starts_with("1,5,") && kept.contains("\n1,70,80\r\n") && kept.contains(",900,650,0"), "{kept}");
    for [name, what, value] in [["main", "page", "0"], ["mask", "visible", "0"], ["mask", "place", "1,2"], ["second", "size", "700,600"]] {
        told(&mut harness, &["window", name, what, value]);
    }
    wait_plugin(&mut harness, "плагины", &|a| a.old_plugins().is_some());
    let ctx = harness.ctx.clone();
    for _ in 0..200 {
        harness.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    for [name, what, value] in set {
        assert_eq!(harness.state_mut().answer_plugin(&["window", name, what], &ctx).unwrap(), [value], "{name}.{what}");
    }
    fs::remove_file(&memory).unwrap();
}
