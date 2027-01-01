//! Прежний вид Sabi Dance ведёт себя как MMD: menus.

use mmd_scene::{BoneRef, Outer};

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
pub(super) fn play(h: &mut Harness<App>) {
    h.state_mut().studio_mut().project.settings.to = 100_000;
    if !h.state().is_playing() {
        run(h, Command::Play);
    }
    assert!(h.state().is_playing());
}

/// Заменить описание модели, не трогая истории правок.
pub(super) fn remodel(h: &mut Harness<App>, change: impl FnOnce(&mut Pmx)) {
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

/// Моргание по правилам MMD: последнее выходит за конец отрезка, и ключей у него ровно четыре.
#[test]
fn blinks_are_placed_as_in_mmd() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("моргания");
    let mut h = with_model(&folder, Look::Legacy);
    h.state_mut().studio_mut().model_mut().unwrap().morphs[0].retain(|_, _| false);
    run(&mut h, Command::Blink);
    enter(&mut h, "по кадр", "1");
    assert!(seen(&h, "Морганий поставлено: 1"));
    let track = &h.state().studio().project.models[0].morphs[0];
    let keys: Vec<_> = track.keys().filter(|(f, _)| *f > 0).map(|(f, k)| (f, k.value)).collect();
    let start = keys[0].0;
    assert!(start == 7 || start > 50, "{start}");
    assert_eq!(keys, [(start, 0.0), (start + 2, 1.0), (start + 3, 1.0), (start + 6, 0.0)]);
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
pub(super) struct Dropped(pub PathBuf);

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
    let mouth = |h: &Harness<App>, frame| h.state().studio().project.models[0].morphs[1].get(frame).map(|k| k.value);
    assert_eq!([13, 15, 28, 30].map(|f| mouth(&h, f)), [Some(0.0), Some(0.7), Some(0.7), Some(0.0)]);
    assert!(h.state().studio().is_dirty());
    assert_eq!(h.state().studio().at(), 30, "встаёт на конец последней ноты");
    shot_of(&mut h, "lips");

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

fn has(h: &Harness<App>, button: &str) -> bool {
    h.query_by_role_and_label(Role::Button, button).is_some()
}

/// Набрать в поле, не выходя из него.
fn put(h: &mut Harness<App>, name: &str, text: &str) {
    h.get_by_role_and_label(Role::TextInput, name).focus();
    h.step();
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.step();
    h.get_by_role_and_label(Role::TextInput, name).type_text(text);
    (0..2).for_each(|_| h.step());
}

fn value(h: &Harness<App>, name: &str) -> String {
    h.get_by_role_and_label(Role::TextInput, name).value().unwrap_or_default()
}

/// Первый запуск и каждый следующий: что MMD помнит, а что ставит заново.
#[test]
fn the_old_look_starts_with_the_switches_of_mmd() {
    let Some(_gpu) = gpu() else { return };
    let fresh = Settings::default();
    assert_eq!((fresh.volume, fresh.auto_curve), (1.0, true));
    let folder = Folder::new("запуск");
    for look in [Look::Legacy, Look::Modern] {
        let kept = Settings {
            language: "ru".into(),
            look,
            sound_off: true,
            effects_reload: false,
            antialias: false,
            mipmap: !fresh.mipmap,
            ..fresh.clone()
        };
        let h = window(&folder, Vec::new(), &kept);
        let now = h.state().settings();
        let reset = look == Look::Legacy;
        assert_eq!(
            (now.sound_off, now.effects_reload, now.antialias, now.mipmap),
            (!reset, reset, reset, if reset { fresh.mipmap } else { !fresh.mipmap }),
            "{look:?}"
        );
    }
}

/// «новый» выключает и показ прозрачных моделей.
#[test]
fn a_new_project_shows_solid_models() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("прозрачные");
    let mut h = with_model(&folder, Look::Legacy);
    run(&mut h, Command::Ghost);
    assert_eq!(h.state().checked(Command::Ghost), Some(true));
    run(&mut h, Command::New);
    click(&mut h, "ОК");
    assert_eq!(h.state().checked(Command::Ghost), Some(false));
}

/// Окно порядка правит свой список, а сцена узнаёт о нём только по «ОК».
#[test]
fn the_order_changes_only_after_ok() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("порядок");
    let mut h = with_model(&folder, Look::Legacy);
    open(&mut h, &folder.file("образец.pmx"));
    let ids = |h: &Harness<App>| h.state().studio().project.models.iter().map(|m| m.id).collect::<Vec<_>>();
    let before = ids(&h);
    assert_eq!(before.len(), 2);
    for ok in [false, true] {
        run(&mut h, Command::DrawOrder);
        // Пока строка не выбрана, кнопки живы, но ничего не двигают.
        click(&mut h, "ниже");
        h.query_all_by_role_and_label(Role::Button, "sample").next().expect("строка").click();
        (0..2).for_each(|_| h.step());
        click(&mut h, "ниже");
        #[cfg(windows)]
        shot_of(&mut h, "порядок рисования");
        assert_eq!(ids(&h), before, "до «ОК» сцена прежняя");
        h.key_press(Key::Enter);
        h.step();
        assert!(has(&h, "ниже"), "Enter окна не закрывает");
        click(&mut h, if ok { "ОК" } else { "отмена" });
        assert!(!has(&h, "ниже"));
        assert_eq!(ids(&h), if ok { vec![before[1], before[0]] } else { before.clone() });
    }
    assert_eq!(h.state().studio().target, Target::Stage, "MMD остаётся на первой строке списка моделей");
    // У порядка расчёта выбор модели не меняется.
    let first = Target::Model(before[0]);
    h.state_mut().studio_mut().set_target(first);
    run(&mut h, Command::CalcOrder);
    click(&mut h, "ОК");
    assert_eq!(h.state().studio().target, first);
}

/// Самый простой файл X.
fn crate_x(folder: &Folder, name: &str) -> PathBuf {
    let path = folder.file(name);
    let mesh = "xof 0303txt 0032\nMesh {\n3;\n0;0;0;,\n0;1;0;,\n1;0;0;;\n1;\n3;0,1,2;;\n}\n";
    std::fs::write(&path, mesh).unwrap();
    path
}

/// Окно аксессуаров: Enter переименовывает строку, число ведёт по списку, сцену меняет «ОК».
#[test]
fn accessories_are_renamed_and_ordered_by_ok() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("аксессуары");
    let mut h = with_model(&folder, Look::Legacy);
    for name in ["а.x", "б.x"] {
        open(&mut h, &crate_x(&folder, name));
    }
    let names = |h: &Harness<App>| h.state().studio().project.accessories.iter().map(|a| a.name.clone()).collect::<Vec<_>>();
    let before = names(&h);
    assert_eq!(before.len(), 2);
    for ok in [false, true] {
        run(&mut h, Command::Accessories);
        put(&mut h, "после какого", "0");
        put(&mut h, "после какого", "1");
        // Подсвечена строка с этим номером: её и двигаем.
        click(&mut h, "выше");
        put(&mut h, "после какого", "7");
        assert_eq!(value(&h, "после какого"), "2", "больше, чем аксессуаров, не бывает");
        h.query_all_by_role_and_label(Role::Button, &before[1]).next().expect("строка").click();
        (0..2).for_each(|_| h.step());
        assert_eq!(value(&h, "имя аксессуара"), before[1]);
        enter(&mut h, "имя аксессуара", "стул");
        #[cfg(windows)]
        shot_of(&mut h, "окно аксессуаров");
        assert_eq!(names(&h), before, "до «ОК» сцена прежняя");
        click(&mut h, if ok { "ОК" } else { "отмена" });
        if ok {
            assert_eq!(names(&h), ["стул".to_owned(), before[0].clone()]);
            assert_eq!(h.state().studio().project.settings.accessories_after, 2);
            assert_eq!(h.state().studio().accessory, Some(h.state().studio().project.accessories[0].id));
        } else {
            assert_eq!(names(&h), before);
        }
    }
}

/// Ползунок толщины контура ходит по сотым, а в поле годится любое число.
#[test]
fn edge_width_takes_any_number() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("толщина");
    let mut h = with_model(&folder, Look::Legacy);
    run(&mut h, Command::EdgeWidth);
    enter(&mut h, "толщина", "3.5");
    assert_eq!(h.state().studio().model().unwrap().edge_width, 3.5);
}

/// Поля окон MMD открываются с готовым текстом, выделенным целиком, и хранят ровно набранное.
#[test]
fn number_windows_open_ready_for_typing() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("поля");
    let mut h = with_model(&folder, Look::Legacy);
    run(&mut h, Command::Register);
    run(&mut h, Command::BiasCenter);
    h.step();
    assert_eq!(value(&h, "Y:"), "0.0");
    // Щёлкать по полю не нужно: курсор уже в первом, и набранное заменяет прежнее.
    h.get_by_role_and_label(Role::TextInput, "X:").type_text("1.50");
    (0..2).for_each(|_| h.step());
    assert_eq!(value(&h, "X:"), "1.50");
    put(&mut h, "Y:", "");
    assert_eq!(value(&h, "X:"), "1.50", "нули в конце не пропали");
    #[cfg(windows)]
    shot_of(&mut h, "смещение");
    click(&mut h, "отмена");
    run(&mut h, Command::BiasCenter);
    assert_eq!(value(&h, "X:"), "0.0", "окно открывается заново");
    click(&mut h, "отмена");
    run(&mut h, Command::ShiftLips);
    assert_eq!(value(&h, "на сколько кадров"), "");
}

/// Модель с условиями автора в сцену не входит, пока с ними не согласились.
#[test]
fn a_model_waits_for_its_terms() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("условия");
    let mut h = with_model(&folder, Look::Legacy);
    let path = folder.file("с условиями.pmx");
    let mut pmx = mmd_format::open_model(folder.file("образец.pmx")).unwrap().pmx;
    pmx.info.comment = "не продавать".into();
    std::fs::write(&path, pmx.to_bytes().unwrap()).unwrap();
    let models = |h: &Harness<App>| h.state().studio().project.models.len();
    for close in ["отмена", "Esc", "ОК"] {
        open(&mut h, &path);
        assert!(seen(&h, "не продавать") && models(&h) == 1, "{close}: модель ждёт");
        if close == "Esc" {
            h.key_press(Key::Escape);
            (0..2).for_each(|_| h.step());
        } else {
            click(&mut h, close);
        }
        assert!(!seen(&h, "не продавать"));
        assert_eq!(models(&h), if close == "ОК" { 2 } else { 1 }, "{close}");
    }
    // Открытый проект ждущую модель забывает вместе с вопросом.
    let project = folder.file("проект.pmm");
    assert!(h.state_mut().save_project(&project));
    open(&mut h, &path);
    assert!(seen(&h, "не продавать"));
    open(&mut h, &project);
    assert!(!seen(&h, "не продавать") && !has(&h, "ОК"));
    assert_eq!(models(&h), 2);
}

/// Без описания MMD всё равно показывает своё окно, а новый вид — нет.
#[test]
fn a_model_without_words_is_still_announced() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("без условий");
    for look in [Look::Legacy, Look::Modern] {
        let mut h = with_model(&folder, look);
        let ctx = h.ctx.clone();
        h.state_mut().open_file(&folder.file("образец.pmx"), &ctx);
        while h.state().is_loading() {
            h.step();
            std::thread::sleep(Duration::from_millis(5));
        }
        h.step();
        assert_eq!(seen(&h, "нет сведений"), look == Look::Legacy);
    }
}

/// Модель PMD без английских имён в английском окне.
#[test]
fn a_japanese_pmd_warns_the_english_window() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("pmd без английского");
    let path = folder.file("образец.pmx");
    sample(&path);
    let (mut pmd, _) = mmd_format::pmd::from_pmx(&mmd_format::open_model(&path).unwrap().pmx).unwrap();
    pmd.comment = Default::default();
    if let Some(extensions) = &mut pmd.extensions {
        extensions.english = None;
    }
    let path = folder.file("образец.pmd");
    std::fs::write(&path, pmd.to_bytes()).unwrap();
    for (language, warned) in [("en", true), ("ja", false)] {
        let settings = Settings { language: language.into(), look: Look::Legacy, ..Settings::default() };
        let h = window(&folder, vec![path.clone()], &settings);
        assert_eq!(seen(&h, "there is no English data") || seen(&h, "英語データがありません"), warned, "{language}");
        assert_eq!(h.state().studio().project.models.len(), 1);
    }
}

/// О негодном файле говорится окном MMD с его словами, а в новом виде — причиной.
#[test]
fn unreadable_files_are_reported_in_the_words_of_mmd() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("негодные");
    let mut h = with_model(&folder, Look::Legacy);
    for (name, words) in [
        ("нет.pmx", "Файл модели не открывается: 2"),
        ("мусор.pmx", "Это не модель MikuMikuDance!"),
        ("мусор.pmm", "Это не проект MikuMikuDance!"),
        ("нет.pmm", "Файл не открывается: 2"),
        ("мусор.vmd", "Это не движение Vocaloid Motion Data!"),
        ("нет.vmd", "Файл не открывается: 2"),
        ("нет.x", "Файл X не найден!"),
        ("мусор.x", "Это не файл X."),
        ("нет.wav", "Файл WAVE не найден!"),
        ("мусор.wav", "Это не файл WAVE (PCM)!"),
        ("мусор.png", "Картинка не открывается!"),
        ("мусор.avi", "Видео не открывается!"),
    ] {
        let path = folder.file(name);
        if name.starts_with("мусор") {
            std::fs::write(&path, "это просто текст, и довольно длинный").unwrap();
        }
        open(&mut h, &path);
        assert!(seen(&h, words), "{name}");
        #[cfg(windows)]
        if name == "мусор.pmx" {
            shot_of(&mut h, "не модель");
        }
        click(&mut h, "ОК");
    }
    // Папка вместо файла: записать нельзя.
    let busy = folder.file("папка.pmm");
    std::fs::create_dir(&busy).unwrap();
    assert!(!h.state_mut().save_project(&busy));
    h.step();
    assert!(seen(&h, "Файл не сохраняется: ") && seen(&h, "сохранение файла"));
    // Новый вид по-прежнему называет причину.
    let mut h = with_model(&folder, Look::Modern);
    open(&mut h, &folder.file("мусор.pmx"));
    assert!(!seen(&h, "Это не модель MikuMikuDance!") && has(&h, "ОК"));
}

/// Камере движение модели не подходит и говорится об этом словами MMD; файл камеры встаёт, что бы ни было в нём ещё.
#[test]
fn the_camera_refuses_the_motion_of_a_model() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("движение камере");
    let mut h = with_model(&folder, Look::Legacy);
    run(&mut h, Command::Register);
    let path = folder.file("модель.vmd");
    h.state_mut().answer = Some(path.clone());
    run(&mut h, Command::SaveMotion);
    h.state_mut().studio_mut().set_target(Target::Stage);
    open(&mut h, &path);
    assert!(seen(&h, "В этом движении нет камеры, света и теней!"));
}

/// Число из заголовка AVI: `at` — сколько байт от начала куска.
fn header(path: &Path, chunk: &[u8], at: usize) -> u32 {
    let data = std::fs::read(path).unwrap();
    let start = data.windows(4).position(|w| w == chunk).unwrap() + 8 + at;
    u32::from_le_bytes(data[start..start + 4].try_into().unwrap())
}

fn finish(h: &mut Harness<App>) {
    for _ in 0..4000 {
        h.step();
        if !h.state().is_recording() {
            return;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    panic!("запись не кончается");
}

/// Во время записи прежний вид показывает окно с кадром; по Esc запись кончается, а записанное остаётся.
#[test]
fn recording_shows_its_frames_and_stops_on_escape() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("окно записи");
    let mut h = with_model(&folder, Look::Legacy);
    h.state_mut().studio_mut().project.settings.size = [640, 360];
    let path = folder.file("долгое.avi");
    h.state_mut().record(&path, 5..=100_000, 30).unwrap();
    until(&mut h, "записывается кадр");
    assert!(seen(&h, "до кадра 100000"));
    assert!(!seen(&h, "кадр 0 из"), "прежней серой плашки нет");
    let red = h.render().unwrap().pixels().filter(|p| p.0[0] > 200 && p.0[1] < 90 && p.0[2] < 90).count();
    #[cfg(windows)]
    shot_of(&mut h, "запись");
    // Без кадра окно было бы чёрным и заслонило бы модель вида.
    assert!(red > 80_000, "модели видны и в окне, и в виде: {red}");
    h.key_press(Key::Escape);
    finish(&mut h);
    h.step();
    let frames = header(&path, b"avih", 16);
    assert!((1..100_000).contains(&frames), "{frames}");
    assert!(!seen(&h, "записывается кадр"));
}

/// Частота кадров бывает дробной и сколь угодно большой; пустая и отрицательная не принимаются.
#[test]
fn a_film_takes_a_fractional_rate() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("дробная частота");
    let mut h = with_model(&folder, Look::Legacy);
    h.state_mut().studio_mut().project.settings.size = [64, 36];
    h.state_mut().studio_mut().project.settings.to = 30;
    for (typed, kept, (scale, rate), frames) in
        [("29.97", "29.97", (1000, 29_970), 31), ("-5", "30", (1, 30), 31), ("480", "480", (1, 480), 496)]
    {
        let path = folder.file(&format!("{typed}.avi"));
        h.state_mut().answer = Some(path.clone());
        run(&mut h, Command::ExportVideo);
        h.step();
        assert_eq!(value(&h, "частота кадров"), "30");
        put(&mut h, "частота кадров", typed);
        h.get_by_role_and_label(Role::TextInput, "с кадра").focus();
        (0..2).for_each(|_| h.step());
        assert_eq!(value(&h, "частота кадров"), kept);
        h.state_mut().answer = Some(path.clone());
        click_if(&mut h, "ОК");
        finish(&mut h);
        assert_eq!((header(&path, b"strh", 20), header(&path, b"strh", 24)), (scale, rate), "{typed}");
        assert_eq!(header(&path, b"avih", 16), frames, "{typed}");
    }
}

/// Окно «растянуть»: пустое «до» — ноль, и тогда «ОК» ничего не делает; множитель не ограничен.
#[test]
fn keys_are_stretched_by_any_factor() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("растянуть");
    let mut h = with_model(&folder, Look::Legacy);
    enter(&mut h, "кадр", "2");
    run(&mut h, Command::Register);
    let last = |h: &Harness<App>| h.state().studio().project.last_frame();
    assert_eq!(last(&h), 2);
    for (to, after) in [(None, 2), (Some("2"), 500)] {
        run(&mut h, Command::Stretch);
        h.step();
        assert_eq!((value(&h, "до кадра…"), value(&h, "во сколько раз")), ("0".into(), "1.0".into()));
        if let Some(to) = to {
            put(&mut h, "до кадра…", to);
        }
        put(&mut h, "во сколько раз", "250");
        click(&mut h, "ОК");
        assert_eq!(last(&h), after);
    }
}

/// Окно тел: новые тела и соединения, наименьшие масса и размер, предел угла по Y — как в MMD.
#[test]
fn bodies_and_joints_are_edited_as_in_mmd() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("тела");
    let mut h = with_model(&folder, Look::Legacy);
    run(&mut h, Command::PhysicsModel);
    rig_button(&mut h, "удалить");
    for _ in 0..2 {
        rig_button(&mut h, "добавить");
    }
    fill(&mut h, "масса", "0.01");
    fill(&mut h, "радиус, тело", "0");
    shot_of(&mut h, "rig-body");
    joints(&mut h);
    rig_button(&mut h, "добавить");
    fill(&mut h, "угол Y до", "95");
    fill(&mut h, "место X, 127", "1.23456");
    shot_of(&mut h, "rig-joint");
    assert!(!seen(&h, "Предел по оси Y"), "число в поле не поправляют на ходу");
    rig_button(&mut h, "ОК");
    assert!(seen(&h, "Предел по оси Y"));
    rig_button(&mut h, "ОК");
    assert!(seen(&h, "Сохраните итог"));
    rig_button(&mut h, "ОК");
    let pmx = &h.state().studio().model().unwrap().asset.pmx;
    let names: Vec<_> = pmx.rigid_bodies.iter().map(|b| b.name.as_str()).collect();
    assert_eq!(names, ["BODY_0", "BODY_1"]);
    let [first, second] = &pmx.rigid_bodies[..] else { panic!() };
    assert_eq!((first.bone, first.size, first.mass, first.collision_mask), (0, [2.0; 3], 1.0, 0xFFFF));
    assert_eq!(first.position, pmx.bones[0].position);
    assert_eq!((second.size, second.mass), ([0.1, 2.0, 2.0], 0.1));
    let joint = &pmx.joints[0];
    assert_eq!((joint.name.as_str(), joint.body_a, joint.body_b), ("JOINT_0", 0, 0));
    assert!((joint.angular_upper[1].to_degrees() - 80.0).abs() < 1e-3);
    assert!((joint.position[0] - 1.23456).abs() < 1e-3);
}

/// Без тел соединять нечего, а скопированное тело переживает закрытие окна и вставляется целиком, кроме имени.
#[test]
fn a_copied_body_outlives_its_window() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("копия-тела");
    let mut h = with_model(&folder, Look::Legacy);
    remodel(&mut h, |pmx| {
        let mut other = pmx.rigid_bodies[0].clone();
        (other.group, other.friction, other.mass) = (5, 0.9, 7.0);
        (other.collision_mask, other.restitution) = (0x0FF0, 0.7);
        pmx.rigid_bodies[0].size = [3.0; 3];
        pmx.rigid_bodies.insert(0, other);
    });
    run(&mut h, Command::PhysicsModel);
    // Пока ничего не скопировано, кнопка ничего не меняет.
    rig_button(&mut h, "встав.");
    let before = h.state().studio().model().unwrap().asset.pmx.rigid_bodies.clone();
    rig_button(&mut h, "копир.");
    click(&mut h, "отмена");
    assert_eq!(h.state().studio().model().unwrap().asset.pmx.rigid_bodies, before);

    remodel(&mut h, |pmx| {
        pmx.rigid_bodies.swap(0, 1);
        pmx.rigid_bodies[0].name = "своё".into();
    });
    run(&mut h, Command::PhysicsModel);
    rig_button(&mut h, "встав.");
    rig_button(&mut h, "ОК");
    let bodies = h.state().studio().model().unwrap().asset.pmx.rigid_bodies.clone();
    assert_eq!(bodies[0], RigidBody { name: "своё".into(), ..before[0].clone() });
    assert_eq!((bodies[0].group, bodies[0].collision_mask, bodies[0].restitution, bodies[0].friction), (5, 0x0FF0, 0.7, 0.9));

    rig_button(&mut h, "ОК");
    remodel(&mut h, |pmx| pmx.rigid_bodies.clear());
    run(&mut h, Command::PhysicsModel);
    joints(&mut h);
    rig_button(&mut h, "добавить");
    assert!(seen(&h, "Тел нет."));
}

/// Нажать кнопку окна тел: такие же подписи есть и на панелях, но окно рисуется последним.
fn rig_button(h: &mut Harness<App>, label: &str) {
    h.query_all_by_role_and_label(Role::Button, label).last().unwrap().click();
    (0..3).for_each(|_| h.step());
}

/// Набрать число и уйти из поля: Enter закрыл бы окно.
fn fill(h: &mut Harness<App>, name: &str, text: &str) {
    h.get_by_role_and_label(Role::TextInput, name).focus();
    h.step();
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.step();
    h.get_by_role_and_label(Role::TextInput, name).type_text(text);
    h.step();
    let other = ["имя тела", "имя соединения"].into_iter().find_map(|n| h.query_by_role_and_label(Role::TextInput, n));
    other.unwrap().focus();
    (0..3).for_each(|_| h.step());
}

fn joints(h: &mut Harness<App>) {
    h.get_by_role_and_label(Role::RadioButton, "соединения").click();
    (0..3).for_each(|_| h.step());
}

/// Пока окно тел открыто, тела видны на модели, а значки в углу двигают выбранное; играть и менять модель нельзя.
#[test]
fn the_physics_window_is_edited_in_the_view() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("тела-на-модели");
    let mut h = with_model(&folder, Look::Legacy);
    let bare = h.render().unwrap();
    run(&mut h, Command::PhysicsModel);
    let command = |h: &Harness<App>, c| h.state().enabled(c);
    assert!(!command(&h, Command::Play) && !command(&h, Command::ToStage));
    let red = |image: &image::RgbaImage| image.pixels().filter(|p| p.0[0] > 200 && p.0[1] < 40 && p.0[2] < 40).count();
    let drawn = h.render().unwrap();
    shot_of(&mut h, "rig-view");
    assert!(red(&drawn) > red(&bare) + 20, "{} {}", red(&drawn), red(&bare));
    // Правый нижний угол вида: значок сдвига по X, потом поворота вокруг Y; проект остаётся как был.
    let revision = h.state().studio().revision();
    pull(&mut h, pos2(1468.0, 697.0), pos2(1468.0, 677.0));
    pull(&mut h, pos2(1510.0, 656.0), pos2(1510.0, 606.0));
    assert_eq!(h.state().studio().revision(), revision);
    rig_button(&mut h, "ОК");
    let body = &h.state().studio().model().unwrap().asset.pmx.rigid_bodies[0];
    assert!((body.position[0] - 1.0).abs() < 1e-3 && body.position[1] == 16.0, "{:?}", body.position);
    assert!((body.rotation[1] - 0.5).abs() < 1e-3, "{:?}", body.rotation);
    rig_button(&mut h, "ОК");
    assert!(command(&h, Command::Play) && command(&h, Command::ToStage));
}

/// Соединения видны кубиками, а выбранное — осями; его тела розовые.
#[test]
fn joints_are_marked_on_the_model() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("метки");
    let mut h = with_model(&folder, Look::Legacy);
    remodel(&mut h, |pmx| {
        let joint =
            |y: f32| mmd_format::pmx::Joint { body_a: 0, body_b: 0, position: [4.0, y, 0.0], rotation: [0.3; 3], ..Default::default() };
        pmx.joints = vec![joint(8.0), joint(14.0)];
    });
    run(&mut h, Command::PhysicsModel);
    let count = |h: &mut Harness<App>, color: [u8; 3]| h.render().unwrap().pixels().filter(|p| p.0[..3] == color).count();
    let (yellow, green) = ([255, 255, 0], [10, 255, 0]);
    let cubes = count(&mut h, yellow);
    assert!(cubes > 20 && count(&mut h, green) == 0, "{cubes}");
    joints(&mut h);
    shot_of(&mut h, "rig-joints");
    assert!(count(&mut h, green) > 20 && count(&mut h, [255, 75, 75]) > 5);
}

/// Аксессуара проекта нет на месте: не выбрали другой или выбрали негодный — проект не открывается.
#[test]
fn a_project_does_not_open_without_its_accessory() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("потеря");
    let mut h = with_model(&folder, Look::Legacy);
    let x = crate_x(&folder, "стул.x");
    open(&mut h, &x);
    let path = folder.file("проект.pmm");
    assert!(h.state_mut().save_project(&path));
    let moved = folder.file("другой.x");
    std::fs::rename(&x, &moved).unwrap();
    let broken = folder.file("мусор.x");
    std::fs::write(&broken, "не X").unwrap();
    run(&mut h, Command::New);
    click_if(&mut h, "ОК");
    wait(&mut h);

    let ctx = h.ctx.clone();
    for (answer, opens) in [(None, false), (Some(broken), false), (Some(moved), true)] {
        h.state_mut().answer = answer.clone();
        h.state_mut().open_file(&path, &ctx);
        until(&mut h, "Файл X не найден!");
        click(&mut h, "ОК");
        (0..5).for_each(|_| h.step());
        shot_of(&mut h, "lost");
        assert!(seen(&h, "Выберите аксессуар стул.x."));
        assert!(h.query_by_role_and_label(Role::Button, "пропустить").is_none());
        click(&mut h, "ОК");
        if answer.is_some() && !opens {
            until(&mut h, "Это не файл X.");
            click(&mut h, "ОК");
        }
        wait(&mut h);
        assert_eq!(h.state().studio().project.accessories.len(), usize::from(opens), "{answer:?}");
        if opens {
            // Файл назначений лежит рядом с каждым проектом, а о взятом взамен аксессуаре он молчит: об этом говорит MME.
            until(&mut h, "Не удалось загрузить назначение эффектов для объектов:");
            click(&mut h, "ОК");
            (0..3).for_each(|_| h.step());
        }
        assert!(h.query_by_role_and_label(Role::Button, "ОК").is_none(), "лишних окон нет");
    }
}

/// Ждать окно с таким текстом.
fn until(h: &mut Harness<App>, text: &str) {
    for _ in 0..500 {
        h.step();
        if seen(h, text) {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("нет окна «{text}»");
}

/// Доработка модели в MMD открыта только для модели PMD.
#[test]
fn only_a_pmd_model_is_enhanced_in_the_old_look() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("доработка");
    let mut h = with_model(&folder, Look::Legacy);
    let open_menu = |h: &mut Harness<App>| {
        click(h, "справка");
        let able = !h.get_by_role_and_label(Role::Button, "доработка модели").accesskit_node().is_disabled();
        h.key_press(Key::Escape);
        (0..3).for_each(|_| h.step());
        able
    };
    assert!(!open_menu(&mut h), "модель PMX");
    let (pmd, _) = mmd_format::pmd::from_pmx(&h.state().studio().model().unwrap().asset.pmx).unwrap();
    let path = folder.file("образец.pmd");
    std::fs::write(&path, pmd.to_bytes()).unwrap();
    open(&mut h, &path);
    assert!(open_menu(&mut h), "модель PMD");
    run(&mut h, Command::ToStage);
    assert!(!open_menu(&mut h), "камера");
}

/// Окно толщины контура уходит, когда выбирают камеру.
#[test]
fn the_edge_window_leaves_with_the_model() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("толщина и камера");
    let mut h = with_model(&folder, Look::Legacy);
    let shown = |h: &Harness<App>| h.query_by_role_and_label(Role::TextInput, "толщина").is_some();
    run(&mut h, Command::EdgeWidth);
    assert!(shown(&h));
    run(&mut h, Command::ToStage);
    assert!(!shown(&h) && !seen(&h, "сначала выберите модель"));
    run(&mut h, Command::NextTarget);
    assert!(!shown(&h), "само окно не возвращается");
}

/// Угол обзора между ключами дробный, а в поле и в записанном ключе MMD — только его целая часть.
#[test]
fn the_view_angle_between_keys_is_cut_to_a_whole_number() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("дробный угол обзора");
    let mut h = with_model(&folder, Look::Legacy);
    run(&mut h, Command::ToStage);
    let studio = h.state_mut().studio_mut();
    for (frame, fov) in [(0, 30.0), (100, 45.0)] {
        studio.project.camera.set(frame, mmd_scene::CameraValue { fov, ..Default::default() });
    }
    studio.seek(51.0);
    (0..2).for_each(|_| h.step());
    assert!((h.state().studio().project.camera_now.fov - 37.65).abs() < 1e-3);
    assert_eq!(value(&h, "угол обзора").trim(), "37");
    h.state_mut().studio_mut().stage_rows = vec![mmd_scene::Channel::Camera];
    run(&mut h, Command::Register);
    assert_eq!(h.state().studio().project.camera.get(51).unwrap().value.fov, 37.0);
}

/// Отказ в окне притяжения читает ключи так же, как переход на кадр: шум между ними меняется плавно.
#[test]
fn refusing_the_gravity_window_between_keys_returns_the_same_noise() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("шум между ключами");
    let mut h = with_model(&folder, Look::Legacy);
    run(&mut h, Command::ToStage);
    let studio = h.state_mut().studio_mut();
    for (frame, noise) in [(0, 10), (10, 30)] {
        studio.project.gravity.set(frame, mmd_scene::GravityValue { noise, noisy: true, ..Default::default() });
    }
    studio.seek(5.0);
    let noise = |h: &Harness<App>| h.state().studio().project.gravity_now.noise;
    assert_eq!(noise(&h), 20);
    run(&mut h, Command::Gravity);
    enter(&mut h, "дрожание", "250");
    assert_eq!(noise(&h), 250);
    h.key_press(Key::Escape);
    (0..2).for_each(|_| h.step());
    assert_eq!(noise(&h), 20);
}

/// «Вставить другой кости» MMD открывает и после копирования одних морфов, хотя щелчок там ничего не делает, а
/// при смене модели сам же закрывает. Это его ошибка: у нас пункт открыт, только когда есть что вставить.
#[test]
fn pasting_to_another_bone_needs_copied_bones() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("вставка одних морфов");
    let mut h = with_model(&folder, Look::Legacy);
    for (kind, wanted) in [(mmd_scene::RangeKind::AllMorphs, false), (mmd_scene::RangeKind::AllBones, true)] {
        h.state_mut().studio_mut().select_range(kind, 0, 0, false);
        run(&mut h, Command::CopyKeys);
        assert_eq!(h.state().enabled(Command::PasteElsewhere), wanted);
    }
}

/// Окно внешнего родителя: вторая модель, в которой кость 1 скрыта, а выбрана — первая кость первой модели.
fn parents(folder: &Folder, language: &str) -> (Harness<'static, App>, [u32; 2]) {
    let paths = ["один", "два"].map(|name| folder.file(&format!("{name}.pmx")));
    paths.iter().for_each(|p| sample(p));
    let settings = Settings { language: language.into(), look: Look::Legacy, ..Settings::default() };
    let mut h = window(folder, paths.to_vec(), &settings);
    let ids = [0, 1].map(|i| h.state().studio().project.models[i].id);
    let s = h.state_mut().studio_mut();
    s.set_target(Target::Model(ids[1]));
    remodel(&mut h, |pmx| {
        pmx.bones[0].name = "隠".into();
        pmx.bones[0].name_en = "hidden".into();
        pmx.bones[0].flags = BoneFlags::ROTATABLE;
    });
    let s = h.state_mut().studio_mut();
    s.set_target(Target::Model(ids[0]));
    s.select_bone(0, false);
    (0..2).for_each(|_| h.step());
    (h, ids)
}

fn listed(h: &Harness<App>, list: &str) -> String {
    h.get_by_role_and_label(Role::ComboBox, list).accesskit_node().value().unwrap_or_default()
}

fn take(h: &mut Harness<App>, list: &str, item: &str) {
    h.get_by_role_and_label(Role::ComboBox, list).click();
    (0..2).for_each(|_| h.step());
    click(h, item);
}

/// Кнопка окна: такие же есть и на панелях, а эта ближе всех к списку `list`.
fn near<'a>(h: &'a Harness<App>, list: &'a str, text: &'a str) -> egui_kittest::Node<'a> {
    let at = h.get_by_role_and_label(Role::ComboBox, list).rect().center();
    let far = |n: &egui_kittest::Node| n.rect().center().distance(at);
    h.query_all_by_role_and_label(Role::Button, text).min_by(|a, b| far(a).total_cmp(&far(b))).unwrap()
}

fn press(h: &mut Harness<App>, list: &str, text: &str) {
    near(h, list, text).click();
    (0..2).for_each(|_| h.step());
}

const SUBJECT: &str = "кость этой модели";
const MODEL: &str = "к какой модели";
const BONE: &str = "к какой кости";

/// Окно держит всю таблицу: у каждой кости виден её родитель, а записывает их все одна кнопка.
#[test]
fn outside_parents_are_kept_for_every_bone_until_registered() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("привязки");
    let (mut h, ids) = parents(&folder, "ru");
    run(&mut h, Command::OutsideParent);
    assert_eq!([SUBJECT, MODEL, BONE].map(|l| listed(&h, l)), ["center", "ни к какой", "------"]);
    h.get_by_role_and_label(Role::ComboBox, MODEL).click();
    (0..2).for_each(|_| h.step());
    let own = h.query_all_by_role_and_label(Role::Button, "(sample)").count();
    assert_eq!(own, 1, "своя модель в списке стоит в скобках");
    click(&mut h, "sample");
    assert_eq!(listed(&h, BONE), "head", "скрытой кости в списке нет");
    take(&mut h, BONE, "hair");
    press(&mut h, SUBJECT, ">");
    assert_eq!([SUBJECT, MODEL, BONE].map(|l| listed(&h, l)), ["head", "ни к какой", "------"]);
    take(&mut h, MODEL, "земля");
    press(&mut h, SUBJECT, "<");
    assert_eq!([SUBJECT, MODEL, BONE].map(|l| listed(&h, l)), ["center", "sample", "hair"]);
    press(&mut h, SUBJECT, "<");
    assert_eq!([SUBJECT, MODEL].map(|l| listed(&h, l)), ["корень", "ни к какой"]);
    assert!(near(&h, SUBJECT, "записать").accesskit_node().is_disabled(), "место всей модели не записать");
    take(&mut h, MODEL, "(sample)");
    let show = |h: &Harness<App>| h.state().studio().project.model(ids[0]).unwrap().now.show.clone();
    assert!(show(&h).parents.iter().all(|p| *p == Outer::Own), "пока не записано, ничего не меняется");
    click(&mut h, "привязать");
    let to = |model, bone| Outer::Bone(BoneRef { model, bone });
    assert_eq!((show(&h).root, &show(&h).parents[..2]), (to(ids[0], 0), &[to(ids[1], 2), Outer::World][..]));
    let m = h.state().studio().model().unwrap();
    assert_eq!(m.show.get(0).unwrap().value, show(&h));
    h.key_press(Key::Escape);
    (0..2).for_each(|_| h.step());
    // Скрытая кость из файла в списке не выбрана, но привязка к ней цела.
    h.state_mut().studio_mut().model_mut().unwrap().now.show.parents[0] = to(ids[1], 0);
    run(&mut h, Command::OutsideParent);
    assert_eq!([MODEL, BONE].map(|l| listed(&h, l)), ["sample", ""]);
    click(&mut h, "привязать");
    assert_eq!(show(&h).parents[0], to(ids[1], 0));
}

/// «OP register» пишет только показ, «frame register» — только кость окна, и место её в мире прежнее.
#[test]
fn outside_parent_buttons_write_what_they_say() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("кнопки привязок");
    let (mut h, ids) = parents(&folder, "ru");
    h.state_mut().studio_mut().seek(10.0);
    h.state_mut().studio_mut().project.model_mut(ids[1]).unwrap().now.bones[1].position = Vec3::new(3.0, 0.0, 0.0);
    (0..3).for_each(|_| h.step());
    run(&mut h, Command::OutsideParent);
    press(&mut h, SUBJECT, ">");
    take(&mut h, MODEL, "sample");
    let field = h.get_by_role_and_label(Role::TextInput, "место X, относительно").accesskit_node().value().unwrap_or_default();
    assert!(field.starts_with("-3.0"), "поле показывает место, которое запишется: {field}");
    click(&mut h, "привязать");
    let bones = |h: &Harness<App>| {
        let m = h.state().studio().model().unwrap();
        (0..3).map(|b| m.bones[b].get(10).map(|k| k.value.position)).collect::<Vec<_>>()
    };
    assert_eq!(bones(&h), [None; 3], "ключей костей нет");
    assert!(h.state().studio().model().unwrap().show.get(10).is_some());
    (0..3).for_each(|_| h.step());
    press(&mut h, SUBJECT, "записать");
    let written = bones(&h);
    assert!(written[1].is_some_and(|p| (p - Vec3::new(-3.0, 0.0, 0.0)).length() < 1e-3), "{written:?}");
    assert_eq!((written[0], written[2]), (None, None));
    assert_eq!(h.state().studio().model().unwrap().selected, [false, true, false]);
    // Закрываясь, окно возвращает позу по ключам.
    h.state_mut().studio_mut().model_mut().unwrap().now.bones[0].position = Vec3::splat(9.0);
    h.key_press(Key::Escape);
    (0..2).for_each(|_| h.step());
    let m = h.state().studio().model().unwrap();
    assert_eq!((m.now.bones[0].position, Some(m.now.bones[1].position)), (Vec3::ZERO, written[1]));
}

/// Снимки окна внешнего родителя: посмотреть глазами.
#[cfg(windows)]
#[test]
fn the_outside_parent_window_is_drawn() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("вид привязок");
    for (language, subject, list, model, title) in
        [("en", "subject bone", "target model", "sample", "root"), ("ja", "対象ボーン", "外部親モデル", "образец", "ルート")]
    {
        let (mut h, _) = parents(&folder, language);
        run(&mut h, Command::OutsideParent);
        take(&mut h, list, model);
        shot_of(&mut h, &format!("привязка-{language}"));
        press(&mut h, subject, "<");
        assert_eq!(listed(&h, subject), title);
        shot_of(&mut h, &format!("привязка-корень-{language}"));
    }
}

/// Окна и панели прежнего вида говорят словами MMD, а новый вид — своими.
#[test]
fn the_legacy_look_speaks_the_words_of_mmd() {
    let Some(_gpu) = gpu() else { return };
    use Command as C;
    let folder = Folder::new("слова MMD");
    // Окно и кнопка, по которой видно, что открыто именно оно.
    let windows = [
        (C::BiasCenter, "cancel", "ｷｬﾝｾﾙ"),
        (C::Stretch, "Disp/IK/OP", "表示･IK･外親"),
        (C::ScreenSize, "cancel", "ｷｬﾝｾﾙ"),
        (C::NumericInput, "cancel", "ｷｬﾝｾﾙ"),
        (C::ScaleBones, "cancel", "ｷｬﾝｾﾙ"),
        (C::ScaleMorphs, "cancel", "ｷｬﾝｾﾙ"),
        (C::EdgeWidth, "thickness, slider", "太さ, スライダー"),
        (C::CalcOrder, "up", "上"),
        (C::Gravity, "register", "登録"),
        (C::ChangePhysicsKeys, "cancel", "ｷｬﾝｾﾙ"),
        (C::OutsideParent, "frame register", "ﾌﾚｰﾑ登録"),
        (C::ToonTextures, "cancel", "ｷｬﾝｾﾙ"),
        (C::PhysicsModel, "copy", "コピー"),
        (C::ExportVideo, "cancel", "ｷｬﾝｾﾙ"),
        (C::Accessories, "down", "下"),
    ];
    for language in ["en", "ja"] {
        let japanese = language == "ja";
        let path = folder.file("образец.pmx");
        sample(&path);
        let settings = Settings { language: language.into(), look: Look::Legacy, ..Settings::default() };
        // Окно аксессуаров открывается, только когда они есть.
        let mut h = window(&folder, vec![path, shield(&folder)], &settings);
        h.state_mut().close_dialogs();
        h.step();
        shot_of(&mut h, &format!("слова-{language}-модель"));
        for label in if japanese { ["現フレーム", "未登録選", "カメラ編"] } else { ["current", "unregisted", "To camera"] } {
            assert!(h.query_by_role_and_label(Role::Button, label).is_some(), "{language}: {label}");
        }
        for (i, (command, english, native)) in windows.into_iter().enumerate() {
            run(&mut h, command);
            let label = if japanese { native } else { english };
            assert!(h.query_all_by_label(label).next().is_some(), "{language}: {command:?}, {label}");
            shot_of(&mut h, &format!("слова-{language}-{i:02}"));
            if command == C::PhysicsModel {
                h.get_by_role_and_label(Role::RadioButton, if japanese { "ジョイント" } else { "Constraints" }).click();
                (0..2).for_each(|_| h.step());
                click(&mut h, if japanese { "追加" } else { "add" });
                shot_of(&mut h, &format!("слова-{language}-соединения"));
            }
            h.state_mut().close_dialogs();
            (0..2).for_each(|_| h.step());
        }
        h.state_mut().studio_mut().set_target(Target::Stage);
        (0..2).for_each(|_| h.step());
        shot_of(&mut h, &format!("слова-{language}-сцена"));
        for command in [C::NumericInput, C::ScaleCamera] {
            run(&mut h, command);
            shot_of(&mut h, &format!("слова-{language}-{command:?}"));
            h.state_mut().close_dialogs();
            (0..2).for_each(|_| h.step());
        }
        // Свёрнутые панели: надписи стоят столбиком.
        let sign = if japanese { "－" } else { "-" };
        while h.query_all_by_role_and_label(Role::Button, sign).next().is_some() {
            click(&mut h, sign);
            rest(&mut h);
        }
        shot_of(&mut h, &format!("слова-{language}-свёрнуто"));
        h.state_mut().studio_mut().project.settings.to = 90;
        h.state_mut().studio_mut().project.settings.information = true;
        run(&mut h, C::Play);
        shot_of(&mut h, &format!("слова-{language}-играет"));
        run(&mut h, C::Play);
        run(&mut h, C::ModernView);
        (0..3).for_each(|_| h.step());
        let old = if japanese { "現フレーム" } else { "To camera" };
        assert!(h.query_by_role_and_label(Role::Button, old).is_none(), "{language}: новый вид не говорит «{old}»");
        run(&mut h, C::LegacyView);
        (0..3).for_each(|_| h.step());
        let back = if japanese { "モデル編" } else { "To model" };
        assert!(h.query_by_role_and_label(Role::Button, back).is_some(), "{language}: прежний вид вернул свои слова");
    }
}
