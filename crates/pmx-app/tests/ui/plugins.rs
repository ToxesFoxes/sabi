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
