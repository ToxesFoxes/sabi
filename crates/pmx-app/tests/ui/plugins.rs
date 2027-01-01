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
    for title in ["Маскировка", "Помощник выделения", "Рисование Веса и UV"] {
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

/// Остальные части интерфейса плагинов через настоящего хозяина, а испорченная библиотека — сообщение.
/// Папки называют те же `PMX_OLD_EDITOR` и `PMX_QUIET_PLUGINS`.
#[test]
#[cfg(windows)]
fn a_real_plugin_reaches_the_rest_of_the_editor() {
    let (Some(editor), Some(_)) = (std::env::var_os("PMX_OLD_EDITOR"), std::env::var_os("PMX_QUIET_PLUGINS")) else { return };
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("real_tools");
    let mut harness = with_old_plugins(&fixture, editor.into(), fixture.path.clone());
    legacy(&mut harness);
    assert!(harness.state_mut().run_old_plugin("QuietTools", None));
    let start = std::time::Instant::now();
    while told(&mut harness, &["window", "main", "page"]) != "4" {
        harness.step();
        assert!(harness.state().last_error().is_none() && start.elapsed() < Duration::from_secs(15), "{:?}", harness.state().last_error());
    }
    assert!(pmx(&harness).vertices.is_empty());
    assert_eq!(told(&mut harness, &["paint", "weight"]), "40");

    let broken = fixture.dir.join("порча.dll");
    fs::write(&broken, "не библиотека").unwrap();
    let ctx = harness.ctx.clone();
    harness.state_mut().open_plugin_file(&broken, &ctx);
    while harness.query_by_label_contains("порча.dll не удалось загрузить.").is_none() {
        harness.step();
        assert!(start.elapsed() < Duration::from_secs(30), "сообщения нет");
    }
    shot(&mut harness, "плагины_порча");
    press(&mut harness, Role::Button, "OK");
    harness.run_steps(3);
    assert!(harness.query_by_label_contains("Нет рабочих плагинов.").is_some());
}

/// Движения, события по кадрам и модель со ссылками — настоящим плагином; папки называют те же переменные.
#[test]
#[cfg(windows)]
fn a_real_plugin_animates_the_model() {
    let (Some(editor), Some(_)) = (std::env::var_os("PMX_OLD_EDITOR"), std::env::var_os("PMX_QUIET_PLUGINS")) else { return };
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("real_motion");
    let mut harness = with_old_plugins(&fixture, editor.into(), fixture.path.clone());
    legacy(&mut harness);
    assert!(harness.state_mut().run_old_plugin("QuietMotion", None));
    let place = |a: &App, bone: usize| a.player().and_then(|p| p.posed_bone(bone)).map(|at| at.map(|v| v.round()));
    wait_plugin(&mut harness, "просмотр", &|a| a.last_error().is_some() || place(a, 1) == Some([8.0, 0.0, 0.0]));
    assert_eq!(harness.state().last_error(), None);
    assert_eq!(place(harness.state(), 2), Some([0.0, 8.0, 0.0]));

    let model = pmx(&harness);
    assert_eq!(model.bones.iter().map(|b| (b.name.as_str(), b.parent)).collect::<Vec<_>>(), [("первая", -1), ("центр", -1), ("голова", 1)]);
    assert_eq!(model.rigid_bodies.iter().map(|b| b.bone).collect::<Vec<_>>(), [1, 2]);
    assert_eq!((model.materials[0].name.as_str(), model.materials[0].index_count, model.materials[1].index_count), ("с коробкой", 39, 3));
    assert_eq!(model.vertices.len(), 28);
    assert!(
        model.vertices[4..]
            .iter()
            .all(|v| (v.position[1] - 20.0).abs() == 1.0 && v.skinning == mmd_format::pmx::Skinning::Bdef1 { bone: 0 })
    );

    let written = mmd_format::vmd::Vmd::from_bytes(&fs::read(fixture.dir.join("образец.pmx.vmd")).unwrap()).unwrap();
    assert_eq!(written.model_name(), "образец");
    assert_eq!(written.bones.iter().map(|k| (k.frame, k.physics_off())).collect::<Vec<_>>(), [0, 10, 20, 30, 50].map(|f| (f, f == 20)));
    assert_eq!(written.bones[2].curves()[0], [64, 0, 107, 107]);
    assert_eq!(written.cameras.unwrap()[0].fov, 30);
    assert_eq!((written.lights.unwrap().len(), written.shadows.unwrap()[0].mode, written.trailing.len()), (1, 2, 0));
}

/// Плагин записывает копию модели: её имя и отметка «не сохранено» остаются, а незнакомое число и файл мимо
/// расширения ему не мешают. Счёт отменённых шагов — настоящий.
#[test]
fn a_plugin_writes_a_copy_and_counts_the_steps() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("плагины-копия");
    let mut harness = open(&fixture.path, "Инфо");
    legacy(&mut harness);
    for _ in 0..3 {
        told(&mut harness, &["resize", "2", "0"]);
    }
    undo(&mut harness);
    undo(&mut harness);
    assert_eq!(["undo", "redo"].map(|what| told(&mut harness, &["count", what])), ["1", "2"]);
    for (kind, name) in [("pmx", "копия.bak"), ("pmd", "копия.pmd")] {
        let file = fixture.dir.join(name);
        told(&mut harness, &["copy", kind, &file.display().to_string()]);
        assert!(file.is_file(), "{name}");
    }
    assert_eq!(Pmx::load(fixture.dir.join("копия.bak")).unwrap().vertices, pmx(&harness).vertices);
    assert!(is_dirty(&harness));
    assert_eq!(told(&mut harness, &["path"]), fixture.path.display().to_string());
    let nowhere = fixture.dir.join("нет").join("копия.pmx").display().to_string();
    assert!(ask(&mut harness, &["copy", "pmx", &nowhere]).is_err());
}

/// Библиотека, которая не загрузилась, — сообщение с именем файла и всем текстом ошибки; в новом виде — строка в окне плагинов.
#[test]
fn a_broken_library_is_reported_at_once() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("плагины-сбой");
    let mut harness = open(&fixture.path, "Инфо");
    let ctx = harness.ctx.clone();
    harness.state_mut().bridge_line(&["bad", r"C:\п\родная.dll", "формат", ""], &ctx);
    harness.state_mut().bridge_line(&["bad", r"C:\п\новая.dll", "первая\nвторая\n", "первая"], &ctx);
    assert_eq!(harness.state().old_plugin_notes(), ["новая.dll: первая"]);
    legacy(&mut harness);
    for file in ["один.dll", "два.dll"] {
        harness.state_mut().bridge_line(&["bad", &format!(r"C:\п\{file}"), "первая\nвторая\n", "первая"], &ctx);
    }
    harness.run_steps(3);
    shot(&mut harness, "плагины_сбой");
    assert!(harness.query_by_label_contains("один.dll не удалось загрузить.\n\nпервая\nвторая").is_some());
    press(&mut harness, Role::Button, "OK");
    harness.run_steps(3);
    assert!(harness.query_by_label_contains("два.dll не удалось загрузить.").is_some());
    press(&mut harness, Role::Button, "OK");
    harness.run_steps(3);
    assert!(harness.query_by_label_contains("не удалось загрузить").is_none());
}

/// Окно плагина, которое ждёт ответа, не даёт трогать редактор; в новом виде — даёт. «Поверх всех окон» плагин снимает и возвращает.
#[test]
fn a_waiting_plugin_window_holds_the_editor() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("плагины-ждут");
    let mut harness = open(&fixture.path, "Инфо");
    told(&mut harness, &["modal", "1"]);
    assert_eq!(told(&mut harness, &["topmost", "1"]), "0");
    legacy(&mut harness);
    let page = |h: &mut Harness<'_, App>| told(h, &["window", "main", "page"]);
    press(&mut harness, Role::Tab, "Кости");
    let bones = page(&mut harness);
    assert_ne!(bones, "0");
    told(&mut harness, &["resize", "2", "0"]);
    told(&mut harness, &["modal", "1"]);
    harness.run_steps(3);
    let steps = |h: &mut Harness<'_, App>| {
        h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        h.run_steps(3);
        told(h, &["count", "undo"])
    };
    assert_eq!(steps(&mut harness), "1", "клавиша не проходит");
    told(&mut harness, &["modal", "0"]);
    harness.run_steps(3);
    assert_eq!(steps(&mut harness), "0");
    assert_eq!(["", "1", "", "0", ""].map(|on| told(&mut harness, &["topmost", on])), ["0", "1", "1", "0", "0"]);
}

/// Вложенные списки: связи IK, смещения морфа и строки рамки считаются у показанного, строка выбирается на своей вкладке.
#[test]
fn plugins_see_the_inner_lists() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("плагины-списки", |p| {
        p.bones[1].flags.set(pmx::BoneFlags::IK, true);
        p.bones[1].ik.links = vec![pmx::IkLink { bone: 0, limit: None }; 2];
    });
    let mut harness = open(&fixture.path, "Инфо");
    legacy(&mut harness);
    assert_eq!(told(&mut harness, &["inner", "links"]), "0|-1");
    harness.state_mut().select(List::Morphs, Some(0));
    harness.state_mut().select(List::Frames, Some(0));
    let offsets = pmx(&harness).morphs[0].offsets.len();
    let items = pmx(&harness).display_frames[0].items.len();
    assert_eq!(told(&mut harness, &["inner", "offsets", "0"]), format!("{offsets}|-1"), "вкладка закрыта");
    assert_eq!(told(&mut harness, &["inner", "items"]), format!("{items}|-1"));
    press(&mut harness, Role::Tab, "Кости");
    harness.state_mut().select(List::Bones, Some(1));
    harness.run_steps(3);
    assert_eq!(told(&mut harness, &["inner", "links", "1"]), "2|1");
    harness.run_steps(3);
    assert_eq!(told(&mut harness, &["inner", "links"]), "2|1");
    assert_eq!(told(&mut harness, &["inner", "links", "7"]), "2|-1");
    assert!(ask(&mut harness, &["inner", "чепуха"]).is_err());
}

/// Камера: место и верх меняются порознь, и в прежнем виде кадр ложится набок.
#[test]
fn a_plugin_moves_the_camera_by_parts() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("плагины-камера");
    let mut harness = open(&fixture.path, "Инфо");
    let spot = |h: &mut Harness<'_, App>, what: &str| {
        let v: Vec<f32> = told(h, &["camera", what]).split(',').map(|n| n.parse().unwrap()).collect();
        [v[0], v[1], v[2]]
    };
    told(&mut harness, &["look", "0,10,0,0,10,-40,1,0,0"]);
    assert!(near(spot(&mut harness, "up"), [0.0, 1.0, 0.0], 1e-4), "новый вид набок не ложится");
    legacy(&mut harness);
    told(&mut harness, &["look", "0,10,0,0,10,-40,1,0,0"]);
    assert!(near(spot(&mut harness, "up"), [1.0, 0.0, 0.0], 1e-4));
    told(&mut harness, &["up", "0,1,0"]);
    told(&mut harness, &["eye", "30,10,0"]);
    assert!(near(spot(&mut harness, "position"), [30.0, 10.0, 0.0], 1e-3));
    assert!(near(spot(&mut harness, "target"), [0.0, 10.0, 0.0], 1e-4));
    assert!(near(spot(&mut harness, "up"), [0.0, 1.0, 0.0], 1e-4));
    assert!(ask(&mut harness, &["eye", "1,2"]).is_err() && ask(&mut harness, &["up", "NaN,0,0"]).is_err());
    let handle = told(&mut harness, &["handle"]);
    let other = if handle == "1" { "0" } else { "1" };
    assert_eq!([other, ""].map(|on| told(&mut harness, &["handle", on])), [other, other]);
    assert_eq!(["0", "", "1", ""].map(|on| told(&mut harness, &["watch", on])), ["0", "0", "1", "1"]);
}

/// Плагин добавляет файл к модели, открывает X вместо неё и начинает пустую модель. Ни о чём не спрашивают.
#[test]
fn plugins_bring_files_and_start_over() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("плагины-файлы");
    let mut harness = open(&fixture.path, "Инфо");
    legacy(&mut harness);
    let count = pmx(&harness).vertices.len();
    let file = fixture.path.display().to_string();
    told(&mut harness, &["bring", "add", &file]);
    assert_eq!(pmx(&harness).vertices.len(), count * 2);
    // Модель, уже прочитанная плагином импорта.
    told(&mut harness, &["bring", "add", "где-то.quiet", &file]);
    assert_eq!((pmx(&harness).vertices.len(), harness.state().document().unwrap().undo_steps()), (count * 3, 2));
    assert!(ask(&mut harness, &["bring", "add", "нет такого.pmx"]).is_err());
    let x = fixture.dir.join("ящик.x");
    assert!(harness.state_mut().export(x.clone()));
    let size = pmx(&harness).vertices[0].position;
    told(&mut harness, &["bring", "open", &x.display().to_string()]);
    assert!(near(pmx(&harness).vertices[0].position, size, 1e-3), "размер не меняется");
    assert_eq!(harness.state().document().unwrap().undo_steps(), 0);
    let read = told(&mut harness, &["convert", &file]);
    assert_eq!(Pmx::load(Path::new(&read)).unwrap().vertices.len(), count);
    told(&mut harness, &["resize", "2", "0"]);
    told(&mut harness, &["new"]);
    harness.run_steps(3);
    assert!(pmx(&harness).vertices.is_empty() && !is_dirty(&harness));
    assert!(harness.query_by_label_contains("несохранённые").is_none());
}

/// Открытие файла плагином ничего не спрашивает и отвечает, вышло ли: дальше плагин работает с новой моделью.
#[test]
fn plugins_open_files_at_once() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("плагины-открыть");
    let mut harness = open(&fixture.path, "Инфо");
    legacy(&mut harness);
    let h = &mut harness;
    let mut other = pmx(h).clone();
    other.vertices.truncate(3);
    other.faces.truncate(3);
    other.materials.truncate(1);
    let second = fixture.dir.join("вторая.pmx");
    other.save(&second).unwrap();
    told(h, &["resize", "2", "0"]);
    assert!(is_dirty(h));
    let second = second.display().to_string();
    assert_eq!(told(h, &["open", &second]), "bring", "сначала файл прочитают плагины импорта");
    assert_eq!(told(h, &["bring", "open", &second]), "1");
    assert_eq!((pmx(h).vertices.len(), told(h, &["path"])), (3, second.clone()));
    h.run();
    assert!(!is_dirty(h) && h.query_by_label_contains("Продолжить?").is_none());
    // Не модель — «не вышло», нет файла или он испорчен — ошибка, и прежняя модель остаётся.
    let text = fixture.dir.join("заметка.txt");
    fs::write(&text, "не модель").unwrap();
    assert_eq!(told(h, &["bring", "open", &text.display().to_string()]), "0");
    assert!(ask(h, &["bring", "open", "нет такого.pmx"]).is_err());
    let broken = fixture.dir.join("обрезанная.pmx");
    let whole = fs::read(&fixture.path).unwrap();
    fs::write(&broken, &whole[..whole.len() - 4]).unwrap();
    assert!(ask(h, &["bring", "open", &broken.display().to_string()]).is_err());
    assert_eq!(pmx(h).vertices.len(), 3);
    h.run();
    press(h, Role::Button, "Да");
    assert!(pmx(h).vertices.len() > 3, "человек согласился открыть то, что прочиталось");
}

/// Новый путь, который плагин дал модели: «Сохранить» пишет уже туда.
#[test]
fn plugins_rename_the_file_of_the_model() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("плагины-путь-модели");
    let mut harness = open(&fixture.path, "Инфо");
    legacy(&mut harness);
    let h = &mut harness;
    let before = fs::read(&fixture.path).unwrap();
    told(h, &["resize", "2", "0"]);
    let renamed = fixture.dir.join("новое имя.pmx");
    told(h, &["path", &renamed.display().to_string()]);
    assert_eq!(told(h, &["path"]), renamed.display().to_string());
    run(h, "Сохранить");
    assert_eq!(Pmx::load(&renamed).unwrap().vertices, pmx(h).vertices);
    assert_eq!(fs::read(&fixture.path).unwrap(), before, "прежний файл не тронут");
}

/// Центр вращения камеры у плагинов свой: от его смены вид не сдвигается.
#[test]
fn plugins_move_the_centre_of_rotation() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("плагины-центр");
    let mut harness = open(&fixture.path, "Инфо");
    let h = &mut harness;
    told(h, &["pivot", "1,2,3"]);
    assert_eq!(["pivot", "target"].map(|what| told(h, &["camera", what])), ["1,2,3", "1,2,3"], "в новом виде это одно и то же");
    legacy(h);
    let view = told(h, &["camera", "view"]);
    assert_eq!(told(h, &["camera", "pivot"]), "0,0,0");
    told(h, &["pivot", "1,2,3"]);
    assert_eq!(told(h, &["camera", "pivot"]), "1,2,3");
    assert_eq!(told(h, &["camera", "view"]), view);
    assert!(ask(h, &["pivot", "1,2"]).is_err());
}

/// О каждом виде выбранного плагину приходит своё событие: вершины, грани и анкеры не путаются.
#[test]
fn plugins_hear_what_kind_was_selected() {
    use pmx_doc::ops::List;
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("плагины-события");
    let mut harness = open(&fixture.path, "Инфо");
    legacy(&mut harness);
    let h = &mut harness;
    told(h, &["guest", "listen", "views", "1"]);
    h.run_steps(2);
    // Первое событие уходит сразу, и следующие ждут ответа на него.
    h.state_mut().select(List::Bones, Some(0));
    h.run_steps(2);
    assert_eq!(h.state().plugin_events(), []);
    h.state_mut().pick_vertices([0]);
    h.run_steps(2);
    assert_eq!(h.state().plugin_events(), [(21, 1)]);
    h.state_mut().pick_vertices([]);
    super::view::only_kinds(h, [false, true, false, false, false]);
    menu(h, "3D: Правка", "Выбрать всё");
    assert_eq!(h.state().chosen_faces().len(), pmx(h).faces.len() / 3);
    // Кости без своей кнопки при этом остались без выбора.
    assert_eq!(h.state().plugin_events()[2..], [(21, 2), (21, 4)], "выбраны одни грани");
    super::view::only_kinds(h, [true, true, false, false, false]);
    h.state_mut().select(List::Bones, Some(1));
    h.state_mut().pick_vertices([1]);
    h.run_steps(2);
    assert_eq!(h.state().plugin_events()[4..], [(21, 1), (21, 2), (21, 4)]);
}

/// Вспомогательные окна отвечают плагинам: отметки маски, числа и правки объекта, помощник и рисование веса.
#[test]
fn plugins_drive_the_helper_windows() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("плагины-помощники");
    let mut harness = open(&fixture.path, "Вершины");
    assert!(ask(&mut harness, &["mask", "object"]).unwrap().is_empty(), "в новом виде таких окон нет");
    legacy(&mut harness);
    let mut say = |words: &[&str]| told(&mut harness, words);
    assert_eq!(say(&["mask", "object"]), "2");
    assert_eq!(say(&["mask", "checks:materials"]), "0,1");
    assert_eq!(say(&["mask", "checks:materials", "1,9,0"]), "1", "на неверном номере остановка");
    assert_eq!(say(&["selected", "shown"]), "1");
    assert_eq!(say(&["mask", "parts", "0"]), "0");
    assert_eq!(say(&["selected", "shown"]), "0,1");
    say(&["mask", "parts", "1"]);
    say(&["mask", "from", "1"]);
    say(&["mask", "to", "2"]);
    assert_eq!(say(&["mask", "object", "1"]), "1");
    assert_eq!(say(&["selected", "unmasked"]), "1,2");
    say(&["mask", "object", "0"]);
    // Со связью строка выбирает и кость.
    assert_eq!(["1", "0", "0", "1"].map(|on| say(&["mask", "sync", on])), ["1", "0", "0", "1"]);
    assert_eq!(say(&["mask", "row:bones", "1"]), "1");
    assert_eq!(say(&["selected", "bones"]), "1");
    assert_eq!(say(&["mask", "row:morphs", "99"]), "-1");

    say(&["select", "vertices", "0"]);
    assert_eq!(say(&["object", "step:3", "2.5"]), "2.5");
    assert_eq!(say(&["object", "shift", "1,2,3"]), "1,2,3");
    assert_eq!(say(&["object", "upright", "0"]), "0");
    say(&["object", "do:move"]);
    say(&["object", "do:move", "0,0,1"]);
    say(&["object", "origin", "0,0,0"]);
    say(&["object", "do:scale", "2,2,2"]);
    assert_eq!(say(&["object", "shift"]), "1,2,3", "поля правка с числом не трогает");
    assert_eq!(say(&["object", "memory:4", "0,2"]), "0,2");
    assert_eq!(say(&["object", "memory:4", "-"]), "");

    say(&["select", "vertices", "1,2"]);
    say(&["sets", "take"]);
    assert_eq!(say(&["sets", "vertices"]), "1,2");
    say(&["sets", "vertices", "0,3"]);
    say(&["sets", "choose"]);
    assert_eq!(say(&["selected", "vertices"]), "0,3");

    assert_eq!(["1", "0"].map(|on| say(&["paint", "fade", on])), ["1", "0"]);
    assert_eq!(["29", "150"].map(|v| say(&["paint", "weight", v])), ["29", "150"]);
    assert_eq!([("power", "99"), ("interval", "99")].map(|(what, v)| say(&["paint", what, v])), ["30", "99"]);
    assert_eq!(["power", "interval"].map(|what| say(&["paint", what])), ["30", "99"], "сила и промежуток — разные числа");
    assert_eq!(["spray", "plus", "draw"].map(|what| say(&["paint", what, "0"])), ["0", "0", "0"]);
    assert_eq!(["1", "0"].map(|on| say(&["paint", "draw", on])), ["1", "0"]);
    assert!(ask(&mut harness, &["paint", "чепуха"]).is_err() && ask(&mut harness, &["object", "memory:5"]).is_err());
    let before = Pmx::load(&fixture.path).unwrap().vertices[0].position;
    let moved = std::array::from_fn(|k| (before[k] + [1.0, 2.0, 4.0][k]) * 2.0);
    assert!(near(pmx(&harness).vertices[0].position, moved, 1e-3));
    assert_eq!(harness.state().document().unwrap().undo_steps(), 3);
}

/// OBJ в прежнем виде пишется и читается без единой перемены, как это делал плагин старого редактора.
#[test]
fn an_obj_of_the_old_look_is_not_mirrored() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("плагины-obj", |p| p.vertices[0].position = [1.0, 2.0, 3.0]);
    let mut harness = open(&fixture.path, "Инфо");
    legacy(&mut harness);
    let file = fixture.dir.join("сетка.obj");
    harness.state_mut().export_file(file.clone());
    harness.run_steps(3);
    harness.get_all_by_label("OK").last().unwrap().click();
    harness.run_steps(3);
    let text = mmd_format::text::decode_sjis(&fs::read(&file).unwrap());
    assert!(text.contains("\r\nv 1 2 3\r\n") && text.contains("\r\ng obj1\r\nusemtl m0\r\n"), "{text:.300}");
    let before = pmx(&harness).clone();

    let ctx = harness.ctx.clone();
    harness.state_mut().open(file.clone(), &ctx);
    while harness.state().is_loading() {
        harness.step();
    }
    harness.run_steps(3);
    let after = pmx(&harness);
    let corners = |p: &Pmx| p.faces.iter().map(|v| p.vertices[*v as usize].position).collect::<Vec<_>>();
    assert_eq!(corners(after), corners(&before));
    assert_eq!((after.materials.len(), after.materials[0].name.as_str(), after.bones.len()), (before.materials.len(), "", 1));

    // Пустую модель записывать нечем.
    told(&mut harness, &["new"]);
    let empty = fixture.dir.join("пусто.obj");
    assert!(!harness.state_mut().export(empty.clone()));
    harness.run_steps(3);
    assert!(harness.query_by_label_contains("Нет вершины или материала.").is_some() && !empty.exists());
}

/// Поле пути меняют руками и перетаскиванием; библиотека, выбранная кнопкой «...», в него не пишется.
#[test]
fn the_plugin_path_is_written_only_by_hand_or_by_dropping() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("плагины-путь");
    let [dropped, chosen] = ["брошенный.dll", "выбранный.dll"].map(|name| fixture.dir.join(name));
    fs::write(&dropped, "").unwrap();
    fs::write(&chosen, "").unwrap();
    let mut harness = open(&fixture.path, "Инфо");
    legacy(&mut harness);
    let h = &mut harness;
    run_command(h, "Загрузка внешних плагинов…");
    h.run_steps(3);
    let path = |h: &Harness<'_, App>| h.get_by_role_and_label(Role::TextInput, "Файл плагина").value().unwrap_or_default();
    super::transform::drop_file(h, &dropped);
    assert_eq!(path(h), dropped.display().to_string());
    let ctx = h.ctx.clone();
    h.state_mut().open_plugin_file(&chosen, &ctx);
    h.run();
    assert_eq!(path(h), dropped.display().to_string());
    super::transform::drop_file(h, &fixture.path);
    assert_eq!(path(h), dropped.display().to_string(), "это не библиотека");
}

/// Окно «Загрузка внешних плагинов» тянется только в ширину: путь и список растут, кнопки держатся правого края.
#[test]
fn the_plugin_file_window_grows_sideways() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("плагины-ширина");
    let mut harness = open(&fixture.path, "Инфо");
    legacy(&mut harness);
    run_command(&mut harness, "Загрузка внешних плагинов…");
    harness.run_steps(3);
    shot(&mut harness, "плагины_окно_узкое");
    let rect = |h: &Harness<'_, App>, name: &str| h.get_by_role_and_label(Role::Button, name).rect();
    let before = ["...", "Отмена", "Пуск"].map(|name| rect(&harness, name));
    let corner = before[2].right_bottom() + eframe::egui::vec2(12.0, 14.0);
    drag(&mut harness, corner, corner + eframe::egui::vec2(150.0, 90.0));
    harness.run_steps(5);
    shot(&mut harness, "плагины_окно_широкое");
    for (name, was) in ["...", "Отмена", "Пуск"].into_iter().zip(before) {
        let moved = rect(&harness, name).min - was.min;
        assert!((moved.x - 150.0).abs() < 8.0 && moved.y.abs() < 0.5, "{name}: {moved:?}");
    }
}
