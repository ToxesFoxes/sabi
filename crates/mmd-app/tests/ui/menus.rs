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
    #[cfg(windows)]
    shot_of(&mut h, "меню при проигрывании");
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
    #[cfg(windows)]
    shot_of(&mut h, "слишком большой размер");
    click(&mut h, "ОК");
    assert!(!seen(&h, "не справится") && seen(&h, "высота"), "окно осталось");
    assert_eq!(h.state().studio().project.settings.size, [640, 360]);
    enter(&mut h, "ширина", "8");
    click_if(&mut h, "ОК");
    assert_eq!(h.state().studio().project.settings.size, [8, 360]);
    h.run_steps(3);
}

/// Файл, который бросили в окно.
#[derive(Debug)]
struct Dropped(PathBuf);

impl egui::DroppedFile for Dropped {
    fn path(&self) -> &Path {
        &self.0
    }
    fn bytes(&self) -> Result<Vec<u8>, String> {
        std::fs::read(&self.0).map_err(|e| e.to_string())
    }
}

fn throw(h: &mut Harness<App>, files: &[&Path]) {
    h.input_mut().dropped_files = files.iter().map(|f| Arc::new(Dropped(f.to_path_buf())) as egui::DroppedFileHandle).collect();
    wait(h);
}

/// Файл VSQ с одной нотой «a» на второй четверти.
fn song(folder: &Folder) -> PathBuf {
    let text = "[EventList]\n480=ID#0001\n[ID#0001]\nType=Anote\nLength=480\nLyricHandle=h#0001\n[h#0001]\nL0=\"a\",\"a\",0.0,64,0,0\n";
    let mut body = Vec::new();
    for (i, piece) in text.as_bytes().chunks(100).enumerate() {
        let piece = [format!("DM:{i:04}:").as_bytes(), piece].concat();
        body.extend([0, 0xFF, 1, piece.len() as u8]);
        body.extend(piece);
    }
    body.extend([0, 0xFF, 0x2F, 0]);
    let mut file = b"MThd\0\0\0\x06\0\x01\0\x01\x01\xE0MTrk".to_vec();
    file.extend((body.len() as u32).to_be_bytes());
    file.extend(body);
    let path = folder.file("песня.vsq");
    std::fs::write(&path, file).unwrap();
    path
}

/// VSQ, брошенный в окно, двигает губы модели; сцене он не годится.
#[test]
fn a_dropped_song_moves_the_lips() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("песня");
    let mut h = with_model(&folder, Look::Legacy);
    let song = song(&folder);
    // У образца из гласных есть только «а», а синхронизации нужны ещё три.
    throw(&mut h, &[&song]);
    assert!(seen(&h, "Губы не синхронизировать"));
    click(&mut h, "ОК");
    remodel(&mut h, |pmx| {
        for (i, name) in [(0, "い"), (2, "う"), (3, "お")] {
            pmx.morphs[i].name = name.into();
        }
    });
    throw(&mut h, &[&song]);
    let mouth = |h: &Harness<App>| h.state().studio().project.models[0].morphs[1].get(16).map(|k| k.value);
    assert_eq!(mouth(&h), Some(0.8));
    assert!(h.state().studio().is_dirty());

    h.state_mut().studio_mut().set_target(Target::Stage);
    throw(&mut h, &[&song]);
    assert!(seen(&h, "губы синхронизировать не у кого"));
}

/// Брошенные файлы: чужие пропускаются молча, а отказ открыть проект отменяет и всё, что брошено с ним.
#[test]
fn dropped_files_are_taken_one_by_one() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("бросок");
    let mut h = with_model(&folder, Look::Legacy);
    let project = folder.file("проект.pmm");
    assert!(h.state_mut().save_project(&project));
    let note = folder.file("заметка.txt");
    std::fs::write(&note, "x").unwrap();
    std::fs::create_dir_all(folder.file("звуки")).unwrap();
    let sound = folder.file("звуки").join("тишина.wav");
    std::fs::rename(silence(&folder), &sound).unwrap();
    throw(&mut h, &[&note]);
    assert!(!seen(&h, "не открывает"));

    // Папка брошенного файла запоминается, только если велено.
    run(&mut h, Command::SameFolder);
    throw(&mut h, &[&sound]);
    assert!(h.state().studio().project.settings.sound.is_some());
    assert!(h.state().settings().folders.is_empty());
    run(&mut h, Command::SameFolder);
    throw(&mut h, &[&sound]);
    assert_eq!(h.state().settings().folders.get("wav").map(PathBuf::as_path), sound.parent());

    // Звук загружен, проект не сохранён.
    let model = folder.file("образец.pmx");
    let models = |h: &Harness<App>| h.state().studio().project.models.len();
    throw(&mut h, &[&project, &model]);
    assert!(seen(&h, "есть несохранённые изменения") && models(&h) == 1);
    click(&mut h, "отмена");
    wait(&mut h);
    assert_eq!(models(&h), 1, "модель после отказа не открыта");
    assert!(h.state().studio().project.settings.sound.is_some(), "проект прежний");
    throw(&mut h, &[&project, &model]);
    click(&mut h, "ОК");
    (0..3).for_each(|_| wait(&mut h));
    assert_eq!(models(&h), 2, "проект и за ним модель");
    assert!(h.state().studio().project.settings.sound.is_none());

    // Поза без модели.
    let pose = folder.file("поза.vpd");
    std::fs::write(&pose, h.state().studio().save_vpd().unwrap().to_bytes()).unwrap();
    h.state_mut().studio_mut().set_target(Target::Stage);
    throw(&mut h, &[&pose]);
    assert!(seen(&h, "позу загрузить некому"));
}

/// Картинка пишется во всех форматах MMD и читается обратно как фон.
#[test]
fn a_picture_is_saved_in_every_format_of_mmd() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("форматы");
    let mut h = with_model(&folder, Look::Legacy);
    h.state_mut().studio_mut().project.settings.size = [64, 36];
    for kind in ["bmp", "jpg", "png", "dds", "dib", "pfm", "hdr"] {
        let path = folder.file(&format!("кадр.{kind}"));
        h.state_mut().answer = Some(path.clone());
        run(&mut h, Command::ExportPicture);
        let start = std::fs::read(&path).unwrap_or_else(|e| panic!("{kind}: {e}"));
        let sign: &[u8] = match kind {
            "bmp" | "dib" => b"BM",
            "jpg" => &[0xFF, 0xD8],
            "png" => b"\x89PNG",
            "dds" => b"DDS ",
            "pfm" => b"PF\n64 36\n",
            _ => b"#?RADIANCE",
        };
        assert!(start.starts_with(sign), "{kind}");
        // Содержимое узнаётся само, что бы ни говорило расширение.
        let copy = folder.file(&format!("фон из {kind}.bmp"));
        std::fs::copy(&path, &copy).unwrap();
        open(&mut h, &copy);
        assert_eq!(h.state().studio().project.settings.picture.path.as_deref(), Some(copy.as_path()), "{kind}");
    }
}

/// «save enhanced model» пишет PMD и говорит, что в него не поместилось.
#[test]
fn an_enhanced_model_is_saved_as_pmd() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("pmd");
    let mut h = with_model(&folder, Look::Legacy);
    let path = folder.file("итог.pmd");
    h.state_mut().answer = Some(path.clone());
    run(&mut h, Command::SaveModel);
    let model = mmd_format::open_model(&path).unwrap();
    assert_eq!(std::fs::read(&path).unwrap()[..3], *b"Pmd");
    assert_eq!((model.pmx.info.name.as_str(), model.pmx.bones.len()), ("образец", 3));
    click_if(&mut h, "ОК");
    // Файл PMX, если попросили его, остаётся PMX.
    let path = folder.file("итог.pmx");
    h.state_mut().answer = Some(path.clone());
    run(&mut h, Command::SaveModel);
    assert_eq!(std::fs::read(&path).unwrap()[..4], *b"PMX ");
}

/// Отдельное окно и «поверх остальных» возвращаются после перезапуска.
#[test]
fn the_separate_window_comes_back() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("отдельное");
    let mut h = with_model(&folder, Look::Legacy);
    let on = |h: &Harness<App>| [Command::SeparateWindow, Command::OnTop].map(|c| h.state().checked(c) == Some(true));
    assert_eq!(on(&h), [false; 2]);
    run(&mut h, Command::SeparateWindow);
    run(&mut h, Command::OnTop);
    drop(h);
    let mut again = window(&folder, Vec::new(), &written(&folder));
    assert_eq!(on(&again), [true; 2]);
    run(&mut again, Command::SeparateWindow);
    assert_eq!((written(&folder).separate, written(&folder).on_top), (false, true));
}
