//! Прежний вид Sabi Dance ведёт себя как MMD: файлы, запись видео и физика.
use super::*;

/// Высота волос: их держит только физика.
fn hair(h: &Harness<App>) -> f32 {
    let model = h.state().studio().model().unwrap();
    h.state().stage().pose(model.id).unwrap().global[2].w_axis.y
}

/// Сколько пролетит тело образца за это время: ускорение 98, затухание 0,5.
fn flight(seconds: f32) -> f32 {
    let k = std::f32::consts::LN_2;
    98.0 / k * (seconds - (1.0 - (-k * seconds).exp()) / k)
}

/// Записывать, пока сцена не уйдёт с кадра, на котором стояла.
fn film(h: &mut Harness<App>) {
    let home = h.state().studio().frame();
    for _ in 0..200 {
        h.step();
        if h.state().studio().frame() != home {
            return;
        }
    }
    panic!("запись не идёт");
}

/// Остановить запись и дождаться файла.
fn stop(h: &mut Harness<App>) {
    h.key_press(Key::Escape);
    finish(h);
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

fn small(h: &mut Harness<App>) {
    let settings = &mut h.state_mut().studio_mut().project.settings;
    (settings.size, settings.floor) = ([64, 36], false);
}

/// Видео считается той же физикой, что и проигрывание: и в «on/off» кость отпущена раньше своего ключа.
#[test]
fn a_film_lets_a_bone_go_before_its_key() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("отпущенная в видео");
    let mut h = with_model(&folder, Look::Legacy);
    small(&mut h);
    assert_eq!(h.state().studio().project.settings.physics, mmd_scene::PhysicsMode::OnOff);
    let m = h.state_mut().studio_mut().model_mut().unwrap();
    m.bones[2].set(100_000, mmd_scene::BoneValue { physics_off: true, ..Default::default() });
    h.state_mut().record(&folder.file("кость.avi"), 0..=50_000, 30).unwrap();
    film(&mut h);
    assert!(h.state().studio().model().unwrap().now.bones[2].physics_off);
    stop(&mut h);
}

/// С кадра, на котором сцена стоит, волосы движутся дальше, с другого — встают на места. Так и при записи.
#[test]
fn hair_is_not_reset_when_the_scene_starts_from_here() {
    let Some(_gpu) = gpu() else { return };
    for (look, from, kept) in [(Look::Legacy, 0, true), (Look::Legacy, 5, false), (Look::Modern, 0, false)] {
        let folder = Folder::new(&format!("волосы на старте-{look:?}{from}"));
        let mut h = with_model(&folder, look);
        small(&mut h);
        let settings = &mut h.state_mut().studio_mut().project.settings;
        (settings.from, settings.to) = (from, 100_000);
        h.step();
        h.state_mut().rest(1.0);
        let low = hair(&h);
        assert!(low < 16.0 - flight(1.0) * 0.9, "{low}");
        run(&mut h, Command::Play);
        assert!(h.state().is_playing());
        assert_eq!(hair(&h) <= low, kept, "{look:?} {from}: {low} → {}", hair(&h));
        run(&mut h, Command::Play);

        // Кадры видео идут так часто, что упасть волосы не успевают.
        h.state_mut().go(0.0);
        h.step();
        h.state_mut().rest(1.0);
        let low = hair(&h);
        h.state_mut().record(&folder.file("старт.avi"), from..=from + 1, 3000).unwrap();
        film(&mut h);
        if h.state().is_recording() {
            assert_eq!(hair(&h) <= low, kept, "запись, {look:?} {from}: {low} → {}", hair(&h));
            stop(&mut h);
        }
    }
}

/// При пяти кадрах в секунду физика видео проходит всё время, а не то, что влезло в один вызов.
#[test]
fn a_film_of_few_frames_loses_no_time() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("редкие кадры");
    let mut h = with_model(&folder, Look::Legacy);
    small(&mut h);
    h.state_mut().record(&folder.file("редкое.avi"), 10..=50_000, 5).unwrap();
    film(&mut h);
    let (seconds, fallen) = ((h.state().studio().frame() - 10.0) / 30.0, 16.0 - hair(&h));
    assert!(seconds > 0.1 && (fallen / flight(seconds) - 1.0).abs() < 0.2, "{seconds} с: {fallen} вместо {}", flight(seconds));
    stop(&mut h);
}

/// Звук WAV попадает в AVI прежнего вида таким, какой он есть.
#[test]
fn a_film_keeps_the_format_of_its_sound() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("звук как есть");
    let sound = folder.file("тон.wav");
    let mut wave = b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0".to_vec();
    wave.extend([22_050u32.to_le_bytes(), 22_050u32.to_le_bytes()].concat());
    wave.extend(b"\x01\0\x08\0data");
    wave.extend(22_050u32.to_le_bytes());
    wave.resize(wave.len() + 22_050, 200);
    std::fs::write(&sound, &wave).unwrap();
    for (look, kept) in [(Look::Legacy, true), (Look::Modern, false)] {
        let mut h = with_model(&folder, look);
        small(&mut h);
        let ctx = h.ctx.clone();
        h.state_mut().open_file(&sound, &ctx);
        wait(&mut h);
        let path = folder.file(&format!("{look:?}.avi"));
        h.state_mut().record(&path, 0..=3, 30).unwrap();
        finish(&mut h);
        let data = std::fs::read(&path).unwrap();
        let format = data.windows(4).rposition(|w| w == b"strf").unwrap() + 8;
        assert_eq!(data[format..format + 16] == wave[20..36], kept, "{look:?}");
        // На каждый кадр — 735 отсчётов из файла.
        assert_eq!(data.windows(735).any(|w| w.iter().all(|b| *b == 200)), kept, "{look:?}");
    }
}

/// Начало проекта «0001» с одной моделью: дальше без неё всё равно не прочитать.
fn old_project(folder: &Folder) -> PathBuf {
    let mut data = b"Polygon Movie maker 0001".to_vec();
    data.resize(30, 0);
    data.extend([640i32, 360, 300].iter().flat_map(|v| v.to_le_bytes()));
    data.extend(30f32.to_le_bytes());
    data.extend([0; 7]);
    data.push(1);
    let fixed = |text: &[u8], size: usize| [text, &vec![0; size - text.len()]].concat();
    data.extend(fixed(b"Miku", 20));
    data.push(0);
    data.extend(fixed(b"Miku", 20));
    data.extend(fixed(b"C:\\nowhere\\lost.pmd", 256));
    let path = folder.file("старый.pmm");
    std::fs::write(&path, data).unwrap();
    path
}

/// О потерянной модели проекта «0001» MMD говорит и сразу просит выбрать файл; без него проект не открывается.
#[test]
fn a_model_lost_by_an_old_project_is_asked_for_at_once() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("старый проект");
    let mut h = with_model(&folder, Look::Legacy);
    let (path, ctx) = (old_project(&folder), h.ctx.clone());
    let broken = folder.file("не модель.pmd");
    std::fs::write(&broken, "не модель").unwrap();
    for answer in [None, Some(broken)] {
        h.state_mut().open_file(&path, &ctx);
        until(&mut h, "Не открывается файл модели: Miku");
        assert!(h.query_by_label_contains("Выберите ту же самую модель").is_some());
        assert!(h.query_by_label_contains("Пропустить эту модель").is_none());
        shot_of(&mut h, "старый проект");
        let refused = answer.is_some();
        h.state_mut().answer = answer;
        click(&mut h, "ОК");
        wait(&mut h);
        assert!(h.query_by_label_contains("Выберите ту же самую модель").is_none(), "второй раз не спрашивает");
        if refused {
            // Сначала сказано, что не так с самим файлом.
            assert!(h.query_by_label_contains("Это не модель MikuMikuDance!").is_some());
            click(&mut h, "ОК");
            assert!(h.query_by_label_contains("Не удалось прочитать файл модели").is_some());
        }
        assert_eq!(h.state().studio().project.models.len(), 1, "прежний проект остался");
        h.state_mut().close_dialogs();
        h.step();
    }
}

/// Имя «myscreen.bmp» — экран только в прежнем виде, и смена вида это меняет сразу.
#[test]
fn a_name_with_the_screen_inside_shows_it_in_the_old_look() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("экран по имени");
    let mut h = with_model(&folder, Look::Legacy);
    let (vac, ctx) = (shield(&folder), h.ctx.clone());
    std::fs::rename(folder.file("screen.bmp"), folder.file("myscreen.bmp")).unwrap();
    let x = std::fs::read_to_string(folder.file("щит.x")).unwrap();
    std::fs::write(folder.file("щит.x"), x.replace("screen.bmp", "myscreen.bmp")).unwrap();
    h.state_mut().load(&vac, true, &ctx);
    wait(&mut h);
    let settings = &mut h.state_mut().studio_mut().project.settings;
    (settings.size, settings.capture) = ([320, 180], 1);
    let dark = |h: &mut Harness<App>, look: Look| {
        h.state_mut().settings_mut().look = look;
        (0..6).for_each(|_| h.step());
        let path = folder.file("кадр.png");
        h.state_mut().save_picture(&path).unwrap();
        image::open(path).unwrap().to_rgb8().pixels().filter(|p| p.0.iter().all(|c| *c < 40)).count()
    };
    let (old, new, again) = (dark(&mut h, Look::Legacy), dark(&mut h, Look::Modern), dark(&mut h, Look::Legacy));
    assert!(new > 1000 && old < new / 2 && again < new / 2, "{old} {new} {again}");
}

/// Автор поменял знак в заголовке, чтобы модель не открывали редакторы. MMD её показывает, но пометка не теряется.
#[test]
fn a_model_closed_to_editing_is_shown_but_not_saved() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("закрытая модель");
    let path = folder.file("закрытая.pmx");
    sample(&path);
    let mut data = std::fs::read(&path).unwrap();
    data[3] = b'H';
    std::fs::write(&path, data).unwrap();
    assert!(mmd_format::open_model(&path).is_err(), "редактору такая модель не открывается");
    for look in [Look::Legacy, Look::Modern] {
        let settings = Settings { language: "ru".into(), look, ..Settings::default() };
        let mut h = window(&folder, vec![path.clone()], &settings);
        assert_eq!(h.state().studio().model().unwrap().bones.len(), 3);
        run(&mut h, Command::SaveModel);
        (0..2).for_each(|_| h.step());
        assert!(h.query_by_label_contains("автор закрыл эту модель").is_some());
    }
}
