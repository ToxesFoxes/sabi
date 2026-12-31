//! Прежний вид Sabi Dance ведёт себя как MMD: menus.

use super::*;

fn seen(h: &Harness<App>, text: &str) -> bool {
    h.query_all_by_label_contains(text).next().is_some()
}

/// Открыть файл так же, как брошенный в окно, и дождаться его.
fn open(h: &mut Harness<App>, path: &Path) {
    let ctx = h.ctx.clone();
    h.state_mut().open_file(path, &ctx);
    wait(h);
}

/// Секунда тишины.
fn silence(folder: &Folder) -> PathBuf {
    let path = folder.file("тишина.wav");
    let mut data = b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0".to_vec();
    data.extend(8000u32.to_le_bytes());
    data.extend(16000u32.to_le_bytes());
    data.extend([2, 0, 16, 0]);
    data.extend(b"data");
    data.extend(16000u32.to_le_bytes());
    data.extend(vec![0; 16000]);
    std::fs::write(&path, data).unwrap();
    path
}

/// Включить проигрывание, которое само не кончится.
fn play(h: &mut Harness<App>) {
    h.state_mut().studio_mut().project.settings.to = 100_000;
    if !h.state().is_playing() {
        run(h, Command::Play);
    }
    assert!(h.state().is_playing());
}

/// Заменить описание модели, не трогая истории правок.
fn remodel(h: &mut Harness<App>, change: impl FnOnce(&mut Pmx)) {
    let model = h.state_mut().studio_mut().model_mut().unwrap();
    let mut pmx = model.asset.pmx.clone();
    change(&mut pmx);
    model.asset = mmd_scene::Asset::new(model.asset.path.clone(), pmx);
}

/// Нет морфа — MMD не открывает и окна моргания.
#[test]
fn blinking_without_its_morph_only_complains() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("моргание");
    let mut h = with_model(&folder, Look::Legacy);
    run(&mut h, Command::Blink);
    click(&mut h, "отмена");
    remodel(&mut h, |pmx| pmx.morphs[0].name = "ウィンク".into());
    run(&mut h, Command::Blink);
    assert!(seen(&h, "Моргания не поставить") && seen(&h, Command::Blink.label()));
    assert!(h.query_by_role_and_label(Role::Button, "отмена").is_none(), "окна с кадрами нет");
    click(&mut h, "ОК");
    assert!(!seen(&h, "Моргания не поставить"));
}

/// Во время проигрывания серые только те пункты, что и у MMD.
#[test]
fn most_of_the_menu_lives_while_playing() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("меню-проигрывание");
    let mut h = with_model(&folder, Look::Legacy);
    let closed = [
        Command::New,
        Command::Save,
        Command::LoadMotion,
        Command::ScreenSize,
        Command::LoadBackPicture,
        Command::SelectBones,
        Command::Blink,
        Command::RegisterMorphs,
        Command::ScaleBones,
        Command::BiasCenter,
        Command::ExportPicture,
        Command::ToonTextures,
        Command::SaveModel,
    ];
    assert!(closed.iter().all(|c| h.state().enabled(*c)));
    play(&mut h);
    for command in closed {
        assert!(!h.state().enabled(command), "{command:?}");
    }
    for command in [
        Command::Ghost,
        Command::BlackBackground,
        Command::Fps60,
        Command::SelfShadow,
        Command::Tracking,
        Command::EdgeWidth,
        Command::DrawOrder,
        Command::PhysicsNever,
        Command::Bodies,
        Command::SeparateWindow,
        Command::NumericInput,
        Command::Language,
        Command::SameFolder,
        Command::ReloadTextures,
        Command::About,
    ] {
        assert!(h.state().enabled(command), "{command:?}");
    }
    // Кнопки панелей меню не касаются.
    assert!(!h.state().enabled(Command::PasteKeys) && !h.state().enabled(Command::DeleteModel));
    run(&mut h, Command::HideModels);
    assert_eq!(h.state().checked(Command::HideModels), Some(true));
    assert!(h.state().is_playing(), "проигрывание не прервалось");

    // Подменю «доработка модели» закрыто целиком.
    click(&mut h, "справка");
    let line = h.get_by_role_and_label(Role::Button, "доработка модели");
    assert!(line.accesskit_node().is_disabled());
    line.hover();
    h.run_steps(20);
    assert!(!seen(&h, Command::ToonTextures.label()));
}

/// Всё, что можно нажать во время проигрывания, его переживает.
#[test]
fn commands_run_while_playing() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("команды-проигрывание");
    let mut h = with_model(&folder, Look::Legacy);
    for command in Command::ALL {
        if matches!(command, Command::Exit | Command::LegacyView | Command::ModernView) {
            continue;
        }
        play(&mut h);
        run(&mut h, *command);
        h.state_mut().close_dialogs();
        h.step();
    }
}

/// Не сохранены и модель, и проект: вопрос всё равно один.
#[test]
fn leaving_with_an_unsaved_model_asks_once() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("выход");
    let mut h = with_model(&folder, Look::Legacy);
    remodel(&mut h, |pmx| pmx.materials[0].toon = Toon::Shared(0));
    image::RgbImage::new(2, 32).save(folder.file("свой.bmp")).unwrap();
    run(&mut h, Command::ToonTextures);
    enter(&mut h, "toon01.bmp", "свой.bmp");
    click_if(&mut h, "ОК");
    wait(&mut h);
    while h.query_by_role_and_label(Role::Button, "ОК").is_some() {
        click(&mut h, "ОК");
    }
    assert!(h.state().studio().is_dirty());
    run(&mut h, Command::Exit);
    assert!(seen(&h, "Доработанная модель не сохранена"));
    click(&mut h, "ОК");
    assert!(!seen(&h, "есть несохранённые изменения"));
}

/// Звук, фон и толщина контура — тоже правка проекта.
#[test]
fn sound_background_and_edge_width_have_to_be_saved() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("несохранённое");
    let mut h = with_model(&folder, Look::Legacy);
    let project = folder.file("проект.pmm");
    let picture = folder.file("фон.png");
    image::RgbImage::new(8, 4).save(&picture).unwrap();
    for path in [silence(&folder), picture] {
        assert!(h.state_mut().save_project(&project));
        assert!(!h.state().studio().is_dirty());
        open(&mut h, &path);
        assert!(h.state().studio().is_dirty(), "{}", path.display());
    }
    assert!(h.state_mut().save_project(&project));
    run(&mut h, Command::EdgeWidth);
    assert!(!h.state().studio().is_dirty(), "окно только открыли");
    enter(&mut h, "толщина", "1.5");
    assert_eq!(h.state().studio().model().unwrap().edge_width, 1.5);
    assert!(h.state().studio().is_dirty());
    // Проект, в котором всё это есть, открывается сохранённым.
    assert!(h.state_mut().save_project(&project));
    open(&mut h, &project);
    assert!(h.state().studio().project.settings.sound.is_some() && !h.state().studio().is_dirty());
}

/// Размер картинки переживает и «новый», и перезапуск.
#[test]
fn the_picture_size_is_remembered() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("размер");
    let mut h = with_model(&folder, Look::Legacy);
    let size = |h: &Harness<App>| h.state().studio().project.settings.size;
    assert_eq!(size(&h), [640, 360]);
    run(&mut h, Command::ScreenSize);
    enter(&mut h, "ширина", "800");
    click_if(&mut h, "ОК");
    assert_eq!(size(&h), [800, 360]);
    run(&mut h, Command::New);
    click(&mut h, "ОК");
    assert!(h.state().studio().project.models.is_empty());
    assert_eq!(size(&h), [800, 360]);
    let kept = written(&folder);
    assert_eq!(size(&window(&folder, Vec::new(), &kept)), [800, 360]);
}

/// Размер не по силам видеокарте: сообщение, а окно ждёт другого числа.
#[test]
fn a_picture_too_big_is_refused() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("слишком большой");
    let mut h = with_model(&folder, Look::Legacy);
    run(&mut h, Command::ScreenSize);
    enter(&mut h, "ширина", "900000");
    if !seen(&h, "не справится") {
        click(&mut h, "ОК");
    }
    assert!(seen(&h, "не справится"));
    click(&mut h, "ОК");
    assert!(!seen(&h, "не справится") && seen(&h, "высота"), "окно осталось");
    assert_eq!(h.state().studio().project.settings.size, [640, 360]);
    enter(&mut h, "ширина", "8");
    click_if(&mut h, "ОК");
    assert_eq!(h.state().studio().project.settings.size, [8, 360]);
    h.run_steps(3);
}
