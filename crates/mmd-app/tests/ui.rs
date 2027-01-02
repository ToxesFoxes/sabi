//! Проверка окна без самого окна: интерфейс строится в памяти, в него отправляются
//! щелчки и клавиши, результат читается из проекта. Без видеокарты тесты пропускаются.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use eframe::egui::accesskit::Role;
use eframe::egui::{self, Key, Modifiers, Pos2, Rect, pos2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use glam::Vec3;
use mmd_app::command::Command;
use mmd_app::layouts::PANELS;
use mmd_app::settings::{Look, Settings};
use mmd_app::{App, Launch};
use mmd_format::pmx::{
    BodyMode, BodyShape, Bone, BoneFlags, DisplayFrame, FrameItem, Material, Morph, MorphOffsets, MorphPanel, Pmx, RigidBody, Toon, Vertex,
};
use mmd_scene::{Lane, Target};
use sabi_ui::dock::{Dock, Float, row, tabs};

#[path = "ui/effects.rs"]
mod effects;
#[path = "ui/files.rs"]
mod files;
#[path = "ui/menus.rs"]
mod menus;
#[path = "ui/panels.rs"]
mod panels;
#[path = "ui/timeline.rs"]
mod timeline;
#[path = "ui/view.rs"]
mod view;

/// Видеокарта одна на все тесты: по очереди быстрее, чем все сразу.
static GPU: Mutex<()> = Mutex::new(());

fn gpu() -> Option<MutexGuard<'static, ()>> {
    let held = GPU.lock().unwrap_or_else(|e| e.into_inner());
    match pmx_render::Headless::new() {
        Ok(_) => Some(held),
        Err(e) => {
            eprintln!("тест пропущен: {e}");
            None
        }
    }
}

/// Папка теста; пропадает вместе с ним.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("sabi-dance-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
    fn file(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Квадрат на трёх костях, с морфами на каждой панели и одним телом.
fn sample(path: &Path) {
    let mut p = Pmx::default();
    p.info.name = "образец".into();
    p.info.name_en = "sample".into();
    for (x, y) in [(-5.0, 0.0), (-5.0, 18.0), (5.0, 18.0), (5.0, 0.0)] {
        p.vertices.push(Vertex { position: [x, y, 0.0], normal: [0.0, 0.0, -1.0], ..Vertex::default() });
    }
    p.faces = vec![0, 1, 2, 0, 2, 3];
    p.materials.push(Material {
        name: "ткань".into(),
        diffuse: [0.8, 0.2, 0.2, 1.0],
        ambient: [0.4, 0.1, 0.1],
        toon: Toon::Texture(-1),
        index_count: 6,
        ..Material::default()
    });
    let able = BoneFlags::ROTATABLE | BoneFlags::MOVABLE | BoneFlags::VISIBLE | BoneFlags::ENABLED;
    for (name, name_en, parent, y) in [("センター", "center", -1, 4.0), ("頭", "head", 0, 12.0), ("髪", "hair", 1, 16.0)] {
        let flags = able;
        let tail_offset = [0.0, 2.0, 0.0];
        p.bones.push(Bone {
            name: name.into(),
            name_en: name_en.into(),
            parent,
            position: [0.0, y, 0.0],
            tail_offset,
            flags,
            ..Bone::default()
        });
    }
    for (name, name_en, panel) in [
        ("まばたき", "blink", MorphPanel::Eye),
        ("あ", "a", MorphPanel::Mouth),
        ("困る", "trouble", MorphPanel::Eyebrow),
        ("涙", "tears", MorphPanel::Other),
    ] {
        p.morphs.push(Morph { name: name.into(), name_en: name_en.into(), panel, offsets: MorphOffsets::Vertex(Vec::new()) });
    }
    p.rigid_bodies.push(RigidBody {
        name: "волосы".into(),
        bone: 2,
        mode: BodyMode::Dynamic,
        shape: BodyShape::Sphere,
        size: [1.0; 3],
        position: [0.0, 16.0, 0.0],
        mass: 1.0,
        ..RigidBody::default()
    });
    let frame = |name: &str, special, items| DisplayFrame { name: name.into(), name_en: String::new(), special, items };
    p.display_frames.push(frame("Root", true, vec![FrameItem::Bone(0)]));
    p.display_frames.push(frame("表情", true, (0..4).map(FrameItem::Morph).collect()));
    p.display_frames.push(frame("тело", false, vec![FrameItem::Bone(1), FrameItem::Bone(2)]));
    std::fs::write(path, p.to_bytes().unwrap()).unwrap();
}

fn window(folder: &Folder, files: Vec<PathBuf>, settings: &Settings) -> Harness<'static, App> {
    let place = folder.file("настройки.json");
    settings.save(&place).unwrap();
    let launch = Launch { files, settings: Some(place), home: Some(folder.0.clone()), headless: true };
    let mut harness = Harness::builder()
        .with_size(vec2(1584.0, 961.0))
        .with_max_steps(4)
        .with_step_dt(1.0 / 60.0)
        .with_context_setup(|ctx| ctx.add_font_provider(Arc::new(egui_system_font_provider::SystemFontProvider::new())))
        .wgpu_setup(eframe::egui_wgpu::WgpuSetupCreateNew::without_display_handle().into())
        .build_eframe(|cc| App::new(cc, launch).expect("отрисовка"));
    wait(&mut harness);
    harness
}

fn wait(harness: &mut Harness<App>) {
    // Описание модели встаёт и в последнем кадре загрузки, поэтому тихих кадров подряд нужно несколько.
    let mut quiet = 0;
    for _ in 0..2000 {
        harness.step();
        // О модели без описания прежний вид говорит «нет сведений» и ждёт согласия.
        if ["нет сведений", "NoInfo", "情報なし", "无信息"].iter().any(|t| harness.query_by_label(t).is_some()) {
            harness.state_mut().accept_terms();
            quiet = 0;
        }
        if harness.state().is_loading() {
            quiet = 0;
            std::thread::sleep(Duration::from_millis(5));
        } else if quiet == 3 {
            break;
        } else {
            quiet += 1;
        }
    }
}

/// Окно с моделью; само описание модели закрыто.
fn with_model(folder: &Folder, look: Look) -> Harness<'static, App> {
    let path = folder.file("образец.pmx");
    sample(&path);
    let settings = Settings { language: "ru".into(), look, ..Settings::default() };
    let mut harness = window(folder, vec![path], &settings);
    assert!(matches!(harness.state().studio().target, Target::Model(_)), "модель открылась и выбрана");
    if let Some(ok) = harness.query_by_role_and_label(Role::Button, "ОК") {
        ok.click();
        harness.step();
    }
    harness
}

/// Подождать секунду, чтобы следующий щелчок не стал вторым щелчком двойного.
fn rest(harness: &mut Harness<App>) {
    let now = harness.ctx.input(|i| i.time);
    harness.input_mut().time = Some(now + 1.0);
    harness.step();
    harness.input_mut().time = None;
}

fn run(harness: &mut Harness<App>, command: Command) {
    let ctx = harness.ctx.clone();
    harness.state_mut().run(command, &ctx);
    (0..2).for_each(|_| harness.step());
}

fn click(harness: &mut Harness<App>, label: &str) {
    let node = harness.query_all_by_role_and_label(Role::Button, label).find(|n| !n.accesskit_node().is_disabled());
    node.unwrap_or_else(|| panic!("нет кнопки «{label}»")).click();
    (0..2).for_each(|_| harness.step());
}

/// Ввести число в поле и нажать Enter.
fn enter(harness: &mut Harness<App>, name: &str, text: &str) {
    harness.get_by_role_and_label(Role::TextInput, name).focus();
    harness.step();
    harness.key_press_modifiers(Modifiers::COMMAND, Key::A);
    harness.step();
    harness.get_by_role_and_label(Role::TextInput, name).type_text(text);
    harness.step();
    harness.key_press(Key::Enter);
    (0..3).for_each(|_| harness.step());
}

#[test]
fn a_bone_is_posed_registered_and_undone() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("поза");
    let mut h = with_model(&folder, Look::Legacy);
    enter(&mut h, "кадр", "10");
    assert_eq!(h.state().studio().at(), 10);
    enter(&mut h, "угол X", "30");
    let turned = |h: &Harness<App>| mmd_scene::rotation_to_angles(h.state().studio().model().unwrap().now.bones[0].rotation)[0];
    assert!((turned(&h) - 30.0).abs() < 0.1, "угол {}", turned(&h));
    run(&mut h, Command::Register);
    assert!(h.state().studio().model().unwrap().bones[0].get(10).is_some(), "ключ записан");
    h.state_mut().studio_mut().seek(5.0);
    (0..3).for_each(|_| h.step());
    assert!((turned(&h) - 15.0).abs() < 0.5, "посередине половина: {}", turned(&h));
    click(&mut h, "отменить");
    assert!(h.state().studio().model().unwrap().bones[0].get(10).is_none(), "ключ отменён");
    click(&mut h, "вернуть");
    assert!(h.state().studio().model().unwrap().bones[0].get(10).is_some());
}

/// Сколько точек окна закрашено цветом невыбранной кости.
fn bone_marks(h: &mut Harness<App>) -> usize {
    h.render().unwrap().pixels().filter(|p| [[100, 100, 230], [102, 102, 230]].contains(&[p.0[0], p.0[1], p.0[2]])).count()
}

#[test]
fn a_pressed_bone_button_is_released_and_hides_the_bones() {
    let Some(_gpu) = gpu() else { return };
    for (look, select, turn) in [(Look::Legacy, "выбор", "вращать"), (Look::Modern, "выбор костей", "вращение кости")]
    {
        let folder = Folder::new(&format!("кости-{look:?}"));
        let mut h = with_model(&folder, look);
        let tool = |h: &Harness<App>| {
            [Command::ToolSelect, Command::ToolBox, Command::ToolRotate, Command::ToolMove].map(|c| h.state().checked(c) == Some(true))
        };
        assert_eq!(tool(&h), [true, false, false, false]);
        assert!(bone_marks(&mut h) > 50, "{look:?}: кости видны");
        // С другой кнопки двойной щелчок: первый включает «выбор», второй прячет кости.
        click(&mut h, turn);
        assert_eq!(tool(&h), [false, false, true, false]);
        click(&mut h, select);
        click(&mut h, select);
        assert_eq!((tool(&h), bone_marks(&mut h)), ([false; 4], 0), "{look:?}: костей нет");
        // В проект попадает то же число, что записал бы MMD, а открывается он с видимыми костями.
        let path = folder.file("проект.pmm");
        assert!(h.state_mut().save_project(&path));
        assert_eq!(mmd_format::pmm::Pmm::from_bytes(&std::fs::read(&path).unwrap()).unwrap().playback.bone_tool, 2);
        click(&mut h, select);
        assert!(tool(&h)[0] && bone_marks(&mut h) > 50, "{look:?}: кости вернулись");
        click(&mut h, turn);
        click(&mut h, turn);
        assert_eq!(tool(&h), [false; 4], "{look:?}: отжимается любая из кнопок");
        // Клавиши: C переключает, X только включает.
        for (key, now) in [
            (Key::C, [true, false, false, false]),
            (Key::C, [false; 4]),
            (Key::X, [false, false, true, false]),
            (Key::X, [false, false, true, false]),
        ] {
            h.key_press(key);
            (0..2).for_each(|_| h.step());
            assert_eq!(tool(&h), now, "{look:?}: {key:?}");
        }
        assert!(h.state_mut().save_project(&path));
        let mut again = window(&folder, vec![path], &Settings { language: "ru".into(), look, ..Settings::default() });
        wait(&mut again);
        assert_eq!(tool(&again), [false, false, true, false], "{look:?}: кнопка запомнилась в проекте");
    }
}

#[test]
fn every_command_runs_in_both_looks_and_modes() {
    let Some(_gpu) = gpu() else { return };
    for look in [Look::Legacy, Look::Modern] {
        let folder = Folder::new(&format!("команды-{look:?}"));
        let mut h = with_model(&folder, look);
        for stage in [false, true] {
            for command in Command::ALL {
                // Выход закрывает окно, а новый проект убирает модель.
                if matches!(command, Command::Exit | Command::New | Command::DeleteModel | Command::LegacyView | Command::ModernView) {
                    continue;
                }
                let target = h.state().studio().project.models.first().map(|m| Target::Model(m.id));
                h.state_mut().studio_mut().set_target(if stage { Target::Stage } else { target.expect("модель на месте") });
                run(&mut h, *command);
                h.state_mut().close_dialogs();
                h.step();
            }
        }
    }
}

#[test]
fn both_looks_draw_in_every_language() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("языки");
    let path = folder.file("образец.pmx");
    sample(&path);
    for language in ["ru", "en", "ja", "zh"] {
        for look in [Look::Legacy, Look::Modern] {
            let settings = Settings { language: language.into(), look, ..Settings::default() };
            let mut h = window(&folder, vec![path.clone()], &settings);
            assert!(h.render().is_ok());
        }
    }
}

#[test]
fn a_project_survives_saving() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("проект");
    let mut h = with_model(&folder, Look::Legacy);
    enter(&mut h, "кадр", "20");
    enter(&mut h, "место Y", "3");
    run(&mut h, Command::Register);
    let path = folder.file("проект.pmm");
    assert_eq!(h.state().title(), "Sabi Dance");
    assert!(h.state_mut().save_project(&path));
    assert_eq!(h.state().title(), format!("Sabi Dance [{}]", path.display()));
    let mut again = window(&folder, vec![path], &Settings { language: "ru".into(), ..Settings::default() });
    let studio = again.state_mut().studio_mut();
    studio.seek(20.0);
    let model = &studio.project.models[0];
    assert_eq!(model.name, "образец");
    assert!((model.now.bones[0].position.y - 3.0).abs() < 1e-3);
}

#[test]
fn video_is_recorded() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("видео");
    let mut h = with_model(&folder, Look::Legacy);
    h.state_mut().studio_mut().project.settings.size = [320, 180];
    for name in ["видео.avi", "видео.mp4"] {
        let path = folder.file(name);
        h.state_mut().record(&path, 0..=10, 30).unwrap();
        for _ in 0..2000 {
            h.step();
            if !h.state().is_recording() {
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        if let Some(to) = std::env::var_os("SABI_KEEP") {
            let _ = std::fs::copy(&path, Path::new(&to).join(name));
        }
        let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        assert!(size > 1000, "{name}: {size}");
    }
}

#[test]
fn the_new_look_edits_the_same_project() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("новый вид");
    let mut h = with_model(&folder, Look::Modern);
    run(&mut h, Command::NextFrame);
    click(&mut h, "записать: blink");
    assert!(h.state().studio().model().unwrap().morphs[0].get(1).is_some(), "ключ морфа записан");
    h.query_all_by_role_and_label(Role::Button, "камера, свет, тени").next().expect("строка сцены").click();
    (0..2).for_each(|_| h.step());
    assert_eq!(h.state().studio().target, Target::Stage);
    click(&mut h, "вид как в MMD");
    // В прежнем виде та же сцена: поле кадра показывает тот же кадр.
    assert!(h.query_by_role_and_label(Role::TextInput, "кадр").is_some());
    assert_eq!(h.state().studio().at(), 1);
}

#[test]
fn keys_are_chosen_and_moved_on_the_timeline() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("шкала");
    let mut h = with_model(&folder, Look::Modern);
    h.state_mut().studio_mut().seek(5.0);
    h.step();
    run(&mut h, Command::Register);
    let cells = h.get_by_role_and_label(Role::Unknown, "шкала кадров").rect();
    // Ширина кадра — 12 точек, высота строки — 20; первая строка — главная кость.
    let at = |frame: f32| cells.left_top() + vec2((frame + 0.5) * 12.0, 10.0);
    h.hover_at(at(5.0));
    h.step();
    h.drag_at(at(5.0));
    h.step();
    for frame in [6.0, 7.0, 8.0] {
        h.hover_at(at(frame));
        h.step();
    }
    h.drop_at(at(8.0));
    (0..2).for_each(|_| h.step());
    let bone = |h: &Harness<App>, frame| h.state().studio().model().unwrap().bones[0].get(frame).is_some();
    assert!(!bone(&h, 5) && bone(&h, 8), "ключ переехал с 5 на 8");
    run(&mut h, Command::Undo);
    assert!(bone(&h, 5) && !bone(&h, 8), "и вернулся одной отменой");
}

/// Шкала прежнего вида: клетка 13×14 точек, первая строка — главная кость.
#[test]
fn the_old_timeline_answers_the_mouse_as_mmd_does() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("старая шкала");
    let mut h = with_model(&folder, Look::Legacy);
    for frame in [5.0, 9.0] {
        h.state_mut().studio_mut().seek(frame);
        h.step();
        run(&mut h, Command::Register);
    }
    let cells = h.get_by_role_and_label(Role::Unknown, "шкала кадров").rect();
    let first = h.state().timeline_first();
    let at = |frame: f32, row: f32| cells.left_top() + vec2((frame - first + 0.5) * 13.0, (row + 0.5) * 14.0);
    let pull = |h: &mut Harness<App>, from: eframe::egui::Pos2, to: &[eframe::egui::Pos2]| {
        rest(h);
        h.hover_at(from);
        h.step();
        h.drag_at(from);
        h.step();
        for p in to {
            h.hover_at(*p);
            h.step();
        }
        h.drop_at(*to.last().unwrap());
        (0..2).for_each(|_| h.step());
    };
    let keys = |h: &Harness<App>| {
        let m = h.state().studio().model().unwrap();
        m.bones[0].frames().collect::<Vec<_>>()
    };
    let now = h.state().studio().at();
    // Щелчок по ключу выбирает его, кадр остаётся прежним.
    pull(&mut h, at(9.0, 0.0), &[at(9.0, 0.0)]);
    assert_eq!(keys(&h), [(0, false), (5, false), (9, true)]);
    assert_eq!(h.state().studio().at(), now);
    // Ключ не проходит сквозь соседа.
    pull(&mut h, at(9.0, 0.0), &[at(7.0, 0.0), at(3.0, 0.0)]);
    assert_eq!(keys(&h), [(0, false), (5, false), (6, true)]);
    run(&mut h, Command::Undo);
    assert_eq!(keys(&h).iter().map(|k| k.0).collect::<Vec<_>>(), [0, 5, 9]);
    assert_eq!(h.state().studio().at(), now, "отмена не двигает кадр");
    // Рамка из пустой клетки, щелчок по пустой снимает выбор.
    pull(&mut h, at(3.0, 0.0), &[at(6.0, 0.0), at(11.0, 0.0)]);
    assert_eq!(keys(&h), [(0, false), (5, true), (9, true)]);
    pull(&mut h, at(12.0, 1.0), &[at(12.0, 1.0)]);
    assert!(keys(&h).iter().all(|k| !k.1));
}

#[test]
fn undo_of_the_old_look_belongs_to_what_is_edited() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("отмена по целям");
    let mut h = with_model(&folder, Look::Legacy);
    h.state_mut().studio_mut().seek(5.0);
    h.step();
    run(&mut h, Command::Register);
    run(&mut h, Command::ToStage);
    assert!(!h.state().studio().can_undo(), "у сцены отменять нечего");
    h.state_mut().studio_mut().seek(7.0);
    h.step();
    run(&mut h, Command::Register);
    run(&mut h, Command::NextTarget);
    run(&mut h, Command::Undo);
    let studio = h.state().studio();
    assert!(studio.model().unwrap().bones[0].get(5).is_none());
    assert!(studio.project.camera.get(7).is_some(), "ключ камеры остался");
}

/// Свёрнутая панель становится узкой полосой, а всё правее едет влево.
#[test]
fn folded_panels_of_the_old_look_make_room() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("сворачивание");
    let mut h = with_model(&folder, Look::Legacy);
    let play = |h: &Harness<App>| h.get_by_role_and_label(Role::Button, "играть").rect().left();
    let before = play(&h);
    h.query_all_by_role_and_label(Role::Button, "-").next().unwrap().click();
    (0..3).for_each(|_| h.step());
    assert_eq!(play(&h), before - 179.0);
    h.query_all_by_role_and_label(Role::Button, "-").next().unwrap().click();
    (0..3).for_each(|_| h.step());
    assert_eq!(play(&h), before - 179.0 - 251.0);
}

#[test]
fn windows_of_the_old_look_change_the_project() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("окна");
    let mut h = with_model(&folder, Look::Legacy);
    // Число уходит в проект только по «ОК».
    run(&mut h, Command::NumericInput);
    enter(&mut h, "место Y…", "7.5");
    let height = |h: &Harness<App>| h.state().studio().model().unwrap().now.bones[0].position.y;
    assert!(height(&h).abs() < 1e-5 || (height(&h) - 7.5).abs() < 1e-5);
    if height(&h).abs() < 1e-5 {
        click(&mut h, "ОК");
    }
    assert!((height(&h) - 7.5).abs() < 1e-5, "место кости {}", height(&h));

    run(&mut h, Command::ScreenSize);
    enter(&mut h, "ширина", "800");
    click_if(&mut h, "ОК");
    assert_eq!(h.state().studio().project.settings.size[0], 800);

    run(&mut h, Command::PhysicsModel);
    click(&mut h, "добавить");
    click(&mut h, "ОК");
    assert_eq!(h.state().studio().model().unwrap().asset.pmx.rigid_bodies.len(), 2);
    run(&mut h, Command::Undo);
    assert_eq!(h.state().studio().model().unwrap().asset.pmx.rigid_bodies.len(), 1);
}

/// Проект встречает модель с другими костями: MMD предлагает подогнать его под неё.
#[test]
fn a_changed_model_is_fitted_to_the_project() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("подгонка");
    let mut h = with_model(&folder, Look::Legacy);
    enter(&mut h, "место Y", "3");
    run(&mut h, Command::Register);
    let path = folder.file("проект.pmm");
    assert!(h.state_mut().save_project(&path));
    drop(h);
    let model = folder.file("образец.pmx");
    let mut pmx = mmd_format::open_model(&model).unwrap().pmx;
    pmx.bones.push(Bone { name: "новая".into(), ..Bone::default() });
    pmx.save(&model).unwrap();

    let mut h = window(&folder, vec![], &Settings { language: "ru".into(), ..Settings::default() });
    let ctx = h.ctx.clone();
    for (answer, models) in [("Пропустить эту модель и продолжить", 0), ("Подогнать данные pmm под эту модель и продолжить", 1)]
    {
        h.state_mut().open_file(&path, &ctx);
        until(&mut h, answer);
        click(&mut h, answer);
        wait(&mut h);
        let project = &h.state().studio().project;
        assert_eq!(project.models.len(), models, "{answer}");
        assert!(project.models.iter().all(|m| !m.bones[0].is_empty() && m.asset.pmx.bones.len() == 4));
    }
}

/// «AVI-out» не пускает запись, у которой конец раньше начала; правка модели напоминает о сохранении.
#[test]
fn old_windows_warn_as_mmd_does() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("предупреждения");
    let mut h = with_model(&folder, Look::Legacy);
    run(&mut h, Command::ExportVideo);
    // Enter в поле — то же, что «ОК».
    enter(&mut h, "с кадра", "50");
    let seen = |h: &Harness<App>, text: &str| h.query_by_label_contains(text).is_some();
    if !seen(&h, "Последний кадр раньше первого!") {
        click(&mut h, "ОК");
    }
    assert!(seen(&h, "Последний кадр раньше первого!"));
    click(&mut h, "ОК");
    assert!(!seen(&h, "Последний кадр раньше первого!"));
    // Сперва выбрано «без сжатия», MP4 в списке нет, размер только показан.
    let codec = h.get_by_role_and_label(Role::ComboBox, "чем сжимать видео").accesskit_node().value();
    assert_eq!(codec.as_deref(), Some("без сжатия"));
    assert!(!seen(&h, "MP4"));
    click(&mut h, "отмена");
    codec_that_avi_does_not_take(&mut h, &folder);

    // Пункт Kinect живой: он просит библиотеку датчика.
    run(&mut h, Command::Kinect);
    assert!(seen(&h, "DxOpenNI.dll"));
    click(&mut h, "ОК");

    // Картинка теней меняется по «ОК», а без файла окно закрывается без напоминания.
    let toon = |h: &Harness<App>| h.state().studio().model().unwrap().asset.pmx.materials[0].toon;
    h.state_mut().studio_mut().model_mut().unwrap().asset = {
        let old = h.state().studio().model().unwrap().asset.clone();
        let mut pmx = old.pmx.clone();
        pmx.materials[0].toon = Toon::Shared(0);
        mmd_scene::Asset::new(old.path.clone(), pmx)
    };
    run(&mut h, Command::ToonTextures);
    enter(&mut h, "toon01.bmp", "свой.bmp");
    if !seen(&h, "Нет файла «свой.bmp»") {
        click(&mut h, "ОК");
    }
    assert!(seen(&h, "Нет файла «свой.bmp»"));
    click(&mut h, "ОК");
    assert_eq!(toon(&h), Toon::Shared(0));
    assert!(h.query_by_role_and_label(Role::TextInput, "toon01.bmp").is_none(), "окно закрыто");
    assert!(!seen(&h, "Сохраните итог правки как новую модель"));
    image::RgbImage::new(2, 32).save(folder.file("свой.bmp")).unwrap();
    run(&mut h, Command::ToonTextures);
    enter(&mut h, "toon01.bmp", "свой.bmp");
    if !seen(&h, "Сохраните итог правки как новую модель") {
        click(&mut h, "ОК");
    }
    assert!(matches!(toon(&h), Toon::Texture(_)));
    wait(&mut h);
    assert!(seen(&h, "Сохраните итог правки как новую модель"));
}

/// WMVideo выбирается молча, а после «ОК» видео не пишется: такое сжатие в AVI не ложится, и MMD говорит то же.
fn codec_that_avi_does_not_take(h: &mut Harness<App>, folder: &Folder) {
    let avi = folder.file("видео.avi");
    h.state_mut().answer = Some(avi.clone());
    run(h, Command::ExportVideo);
    h.get_by_role_and_label(Role::ComboBox, "чем сжимать видео").click();
    h.run_steps(3);
    let Some(name) = h.query_all_by_label_contains("WMVideo").next().and_then(|n| n.accesskit_node().label()) else {
        h.key_press(Key::Escape);
        h.step();
        return click_if(h, "отмена");
    };
    h.get_by_label(&name).click();
    h.run_steps(3);
    assert!(h.query_by_label_contains("кодек использовать нельзя").is_none());
    click(h, "ОК");
    // Кодек пробуется после того, как окно закрылось.
    for _ in 0..20 {
        h.step();
        if h.query_by_label_contains("кодек использовать нельзя").is_some() {
            break;
        }
    }
    assert!(h.query_by_label_contains("кодек использовать нельзя").is_some());
    click(h, "ОК");
    assert!(!avi.exists());
}

/// Нажать кнопку, если окно с ней ещё открыто: Enter в поле мог его уже закрыть.
fn click_if(harness: &mut Harness<App>, label: &str) {
    if harness.query_by_role_and_label(Role::Button, label).is_some() {
        click(harness, label);
    }
}

/// Чёрный щит с текстурой `screen.bmp`: по ней видно, что показывает сцена.
fn shield(folder: &Folder) -> PathBuf {
    image::RgbImage::new(4, 4).save(folder.file("screen.bmp")).unwrap();
    let x = "xof 0303txt 0032\r\nMesh {\r\n4;\r\n-1.0;0.0;0.0;,\r\n-1.0;2.0;0.0;,\r\n1.0;2.0;0.0;,\r\n1.0;0.0;0.0;;\r\n\
        1;\r\n4;0,1,2,3;;\r\nMeshMaterialList {\r\n1;\r\n1;\r\n0;;\r\nMaterial {\r\n1.0;1.0;1.0;1.0;;\r\n5.0;\r\n0.0;0.0;0.0;;\r\n\
        1.0;1.0;1.0;;\r\nTextureFilename { \"screen.bmp\"; }\r\n}\r\n}\r\n\
        MeshTextureCoords {\r\n4;\r\n0.0;1.0;,\r\n0.0;0.0;,\r\n1.0;0.0;,\r\n1.0;1.0;;\r\n}\r\n}\r\n";
    std::fs::write(folder.file("щит.x"), x).unwrap();
    let vac = folder.file("щит.vac");
    std::fs::write(&vac, "щит\r\nщит.x\r\n1.0\r\n0.0,-4.0,-1.0\r\n0.0,0.0,0.0\r\nセンター\r\n").unwrap();
    vac
}

#[test]
fn an_accessory_comes_with_its_place_and_shows_the_screen() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("щит");
    let mut h = with_model(&folder, Look::Legacy);
    let (vac, ctx) = (shield(&folder), h.ctx.clone());
    h.state_mut().load(&vac, true, &ctx);
    wait(&mut h);
    let accessory = &h.state().studio().project.accessories[0];
    assert_eq!((accessory.name.as_str(), accessory.now.position.y), ("щит.x", -4.0));
    assert_eq!(accessory.now.parent.map(|p| p.bone), Some(0));

    h.state_mut().studio_mut().project.settings.size = [320, 180];
    let dark = |h: &mut Harness<App>, capture: u8| {
        h.state_mut().studio_mut().project.settings.capture = capture;
        (0..4).for_each(|_| h.step());
        let path = folder.file("кадр.png");
        h.state_mut().save_picture(&path).unwrap();
        image::open(path).unwrap().to_rgb8().pixels().filter(|p| p.0.iter().all(|c| *c < 40)).count()
    };
    let (file, screen, again) = (dark(&mut h, 0), dark(&mut h, 1), dark(&mut h, 0));
    assert!(file > 1000, "щит чёрный: {file}");
    assert!(screen < file / 2, "на щите виден кадр: {screen} против {file}");
    assert_eq!(again, file);

    // С эффектами кадр рисует другой движок, а на щите видно то же.
    let fx = folder.file("белый.fx");
    let text = "float4x4 m : WORLDVIEWPROJECTION;\nfloat4 VS(float4 p : POSITION) : POSITION { return mul(p, m); }\n\
        float4 PS() : COLOR { return 1; }\n\
        technique T < string MMDPass = \"object\"; > { pass P { VertexShader = compile vs_2_0 VS(); PixelShader = compile ps_2_0 PS(); } }\n";
    std::fs::write(&fx, text).unwrap();
    let model = h.state().studio().project.models[0].id;
    h.state_mut().studio_mut().set_target(Target::Model(model));
    h.state_mut().open_file(&fx, &ctx);
    wait(&mut h);
    for middle in [1, 2] {
        let (file, screen) = (dark(&mut h, 0), dark(&mut h, middle));
        assert!(file > 1000 && screen < file / 2, "с эффектом на щите виден кадр: {screen} против {file}");
    }
}

/// Имена файлов архива и он сам, распакованный в папку.
fn unpacked(archive: &Path, folder: &Path) -> Vec<String> {
    let data = std::fs::read(archive).unwrap();
    mmd_format::zip::unpack(&data, folder).unwrap();
    mmd_format::zip::entries(&data).unwrap().into_iter().map(|e| e.name).collect()
}

/// Дождаться, пока окно архива дойдёт до этой надписи.
fn until(h: &mut Harness<App>, label: &str) {
    for _ in 0..400 {
        h.step();
        if h.query_by_label_contains(label).is_some() {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("нет надписи «{label}»");
}

#[test]
fn a_debug_archive_opens_elsewhere_with_everything() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("архив");
    let deep = folder.file("папка/модели");
    std::fs::create_dir_all(deep.join("tex")).unwrap();
    std::fs::create_dir_all(folder.file("папка/fx/lib")).unwrap();
    let model = deep.join("образец.pmx");
    sample(&model);
    let mut p = Pmx::from_bytes(&std::fs::read(&model).unwrap()).unwrap();
    p.textures = vec!["tex\\ткань.png".into(), "tex\\потеряна.png".into()];
    p.materials[0].texture = 0;
    std::fs::write(&model, p.to_bytes().unwrap()).unwrap();
    image::RgbaImage::from_pixel(4, 4, image::Rgba([9, 9, 9, 255])).save(deep.join("tex/ткань.png")).unwrap();
    let effect = folder.file("папка/fx/свет.fx");
    std::fs::write(&effect, "#include \"lib/общее.fxsub\"\ntechnique t { pass p { } }").unwrap();
    std::fs::write(folder.file("папка/fx/lib/общее.fxsub"), "// пусто\n").unwrap();
    let [motion, old] = [folder.file("битое.vmd"), folder.file("старый.pmm")];
    std::fs::write(&motion, "не движение").unwrap();
    std::fs::write(&old, b"Polygon Movie maker 0001").unwrap();

    let mut h = window(&folder, vec![model.clone()], &Settings::default());
    h.state_mut().close_dialogs();
    let ctx = h.ctx.clone();
    h.state_mut().open_file(&effect, &ctx);
    let project = folder.file("сцена.pmm");
    assert!(h.state_mut().save_project(&project));
    h.state_mut().open_file(&motion, &ctx);
    h.state_mut().open_file(&old, &ctx);
    wait(&mut h);
    h.state_mut().close_dialogs();
    run(&mut h, Command::DebugArchive);
    until(&mut h, "Сохранить архив");
    let archive = folder.file("архив.zip");
    h.state_mut().save_archive(archive.clone(), &ctx);
    until(&mut h, "Архив записан");
    click(&mut h, "Закрыть");

    // Прежние файлы пропали: всё нужное должно быть в архиве.
    std::fs::remove_dir_all(folder.file("папка")).unwrap();
    std::fs::remove_file(&project).unwrap();
    let out = folder.file("у разработчика");
    let names = unpacked(&archive, &out);
    for end in ["образец.pmx", "ткань.png", "свет.fx", "lib/общее.fxsub", "битое.vmd", "report.txt", "log.txt", "settings.json"]
    {
        assert!(names.iter().any(|n| n.ends_with(end)), "{end}: {names:?}");
    }
    let report = std::fs::read_to_string(out.join("report.txt")).unwrap();
    assert!(report.contains("потеряна.png") && report.contains("← образец.pmx"), "{report}");
    assert!(report.contains("старый.pmm: "), "почему проект не открылся: {report}");
    for name in ["scene/сцена.pmm", "scene/original/сцена.pmm"] {
        let path = out.join(name);
        let opened = mmd_scene::Project::open(&std::fs::read(&path).unwrap(), Some(&path), &mut |missing| panic!("не нашлось {missing:?}"));
        let asset = opened.unwrap().project.models[0].asset.clone();
        assert!(asset.path.starts_with(&out) && asset.path.with_file_name("tex").join("ткань.png").is_file(), "{asset:?}");
    }
    // Назначенный эффект тоже находится на новом месте.
    let settings = Settings::default();
    let mut other = window(&folder, vec![out.join("scene/сцена.pmm")], &settings);
    wait(&mut other);
    other.state_mut().close_dialogs();
    let again = folder.file("ещё.pmm");
    assert!(other.state_mut().save_project(&again));
    let emm = pmx_effect::read_emm(&std::fs::read(again.with_extension("emm")).unwrap());
    let used: Vec<_> = emm.main.rows.values().filter_map(|e| e.effect.clone()?).collect();
    assert!(used.iter().any(|p| p.ends_with("свет.fx") && p.to_string_lossy().contains("scene")), "{used:?}");
}

#[test]
fn a_scene_that_crashed_the_program_is_packed_without_opening() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("упавшая сцена");
    let model = folder.file("образец.pmx");
    sample(&model);
    let mut h = window(&folder, vec![model], &Settings::default());
    let project = folder.file("сцена.pmm");
    assert!(h.state_mut().save_project(&project));
    drop(h);
    let report = folder.file("отчёт.txt");
    std::fs::write(&report, format!("Sabi Dance\n[1.000] открыть {}\nПАДЕНИЕ", project.display())).unwrap();

    let mut h = window(&folder, vec![], &Settings::default());
    h.state_mut().after_crash(report);
    until(&mut h, "Собрать архив");
    click(&mut h, "Собрать архив…");
    until(&mut h, "Сохранить архив");
    assert_eq!(h.state().studio().project.models.len(), 0, "сцена не открывалась");
    let (archive, ctx) = (folder.file("архив.zip"), h.ctx.clone());
    h.state_mut().save_archive(archive.clone(), &ctx);
    until(&mut h, "Архив записан");
    let names = unpacked(&archive, &folder.file("у разработчика"));
    assert!(names.iter().any(|n| n == "scene/сцена.pmm") && names.iter().any(|n| n.ends_with("образец.pmx")), "{names:?}");
}

/// Сколько на картинке зелёных точек эффекта.
#[cfg(windows)]
fn green(h: &mut Harness<App>, folder: &Folder) -> usize {
    (0..4).for_each(|_| h.step());
    let path = folder.file("кадр.png");
    h.state_mut().save_picture(&path).unwrap();
    image::open(path).unwrap().to_rgb8().pixels().filter(|p| p.0[1] > 240 && p.0[0] < 20 && p.0[2] < 20).count()
}

#[test]
#[cfg(windows)]
fn effects_are_mapped_in_the_window_and_kept_with_the_project() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("эффекты");
    let mut h = with_model(&folder, Look::Legacy);
    let ctx = h.ctx.clone();
    h.state_mut().studio_mut().project.settings.size = [320, 180];
    let fx = folder.file("зелёный.fx");
    let text = "float4x4 m : WORLDVIEWPROJECTION;\nfloat4 VS(float4 p : POSITION) : POSITION { return mul(p, m); }\n\
        float4 PS() : COLOR { return float4(0, 1, 0, 1); }\n\
        technique T < string MMDPass = \"object\"; > { pass P { VertexShader = compile vs_2_0 VS(); PixelShader = compile ps_2_0 PS(); } }\n\
        technique S < string MMDPass = \"object_ss\"; > { pass P { VertexShader = compile vs_2_0 VS(); PixelShader = compile ps_2_0 PS(); } }\n";
    std::fs::write(&fx, text).unwrap();
    assert_eq!(green(&mut h, &folder), 0);
    // Без эффектов, закрывающих кадр, фон картинки прозрачный, как у MMD; в JPEG он белый.
    let picture = image::open(folder.file("кадр.png")).unwrap().to_rgba8();
    let (empty, solid) =
        (picture.pixels().filter(|p| p.0 == [255, 255, 255, 0]).count(), picture.pixels().filter(|p| p.0[3] == 255).count());
    assert!(empty > 1000 && solid > 1000, "прозрачных {empty}, сплошных {solid}");
    h.state_mut().save_picture(&folder.file("кадр.jpg")).unwrap();
    assert!(image::open(folder.file("кадр.jpg")).unwrap().to_rgb8().get_pixel(0, 0).0.iter().all(|c| *c > 250));
    h.state_mut().open_file(&fx, &ctx);
    let all = green(&mut h, &folder);
    assert!(all > 1000, "модель рисует её эффект: {all}");
    run(&mut h, Command::EffectsOn);
    assert_eq!(green(&mut h, &folder), 0, "эффекты выключены");
    run(&mut h, Command::EffectsOn);

    // В видео эффект тоже попадает: первый кадр AVI — картинка JPEG.
    let film = folder.file("видео.avi");
    h.state_mut().record(&film, 0..=2, 30).unwrap();
    for _ in 0..2000 {
        h.step();
        if !h.state().is_recording() {
            break;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    let bytes = std::fs::read(&film).unwrap();
    let from = bytes.windows(3).position(|w| w == [0xFF, 0xD8, 0xFF]).expect("кадр");
    let first = image::load_from_memory_with_format(&bytes[from..], image::ImageFormat::Jpeg).unwrap().to_rgb8();
    let lit = first.pixels().filter(|p| p.0[1] > 220 && p.0[0] < 60 && p.0[2] < 60).count();
    assert!(lit > 1000, "в видео виден эффект: {lit}");

    let seen = |h: &Harness<App>, name: &str| {
        let mark = h.get_by_role_and_label(Role::CheckBox, name);
        mark.accesskit_node().toggled() == Some(eframe::egui::accesskit::Toggled::True)
    };
    let row = |h: &Harness<App>, end: &str| {
        let found = h
            .query_all_by_role(Role::Button)
            .any(|n| n.accesskit_node().label().is_some_and(|l| l.starts_with("образец.pmx") && l.ends_with(end)));
        assert!(found, "в списке нет строки с «{end}»");
    };
    run(&mut h, Command::EffectMapping);
    row(&h, "зелёный.fx");
    h.get_by_role_and_label(Role::CheckBox, "образец.pmx").click();
    (0..3).for_each(|_| h.step());
    assert!(!seen(&h, "образец.pmx"));
    row(&h, "зелёный.fx");
    assert_eq!(green(&mut h, &folder), 0, "модель скрыта сразу");
    click(&mut h, "применить");
    assert_eq!(green(&mut h, &folder), 0, "модель скрыта");
    click(&mut h, "отмена");

    let project = folder.file("сцена.pmm");
    assert!(h.state_mut().save_project(&project));
    let mapping = folder.file("сцена.emm");
    assert!(mapping.is_file(), "назначения лежат рядом с проектом");
    let saved = std::fs::read(&mapping).unwrap();
    let mut emm = pmx_effect::read_emm(&saved);
    emm.main.rows.values_mut().for_each(|e| e.shown = Some(true));
    std::fs::write(&mapping, pmx_effect::write_emm(&emm)).unwrap();
    h.state_mut().open_file(&project, &ctx);
    wait(&mut h);
    assert_eq!(green(&mut h, &folder), all, "назначения прочитаны вместе с проектом");
}

/// Эффект всего кадра приходит с аксессуаром. Сменить его нельзя, а выключить, как в MME, можно.
/// Пока сцену рисуют эффекты, крупные картинки моделей лежат только у них: на слабой видеокарте на две копии
/// места нет. Без эффектов обычный вид получает их обратно.
#[test]
#[cfg(windows)]
fn big_pictures_are_kept_once() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("крупные картинки");
    let mut h = with_model(&folder, Look::Legacy);
    let ctx = h.ctx.clone();
    image::RgbImage::from_pixel(1024, 512, image::Rgb([200, 30, 30])).save(folder.file("ткань.png")).unwrap();
    let mut pmx = h.state().studio().model().unwrap().asset.pmx.clone();
    pmx.textures.push("ткань.png".into());
    pmx.materials[0].texture = 0;
    std::fs::write(folder.file("ткань.pmx"), pmx.to_bytes().unwrap()).unwrap();
    let green = "float4x4 M : WORLDVIEWPROJECTION; float4 VS(float4 p : POSITION) : POSITION { return mul(p, M); }\n\
        float4 PS() : COLOR { return float4(0, 1, 0, 1); }\n\
        technique T { pass P { VertexShader = compile vs_2_0 VS(); PixelShader = compile ps_2_0 PS(); } }\n";
    std::fs::write(folder.file("ткань.fx"), green).unwrap();
    let until = |h: &mut Harness<App>, side: u32| {
        for _ in 0..500 {
            h.step();
            if !h.state().is_loading() && h.state().largest_picture() == side {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(h.state().largest_picture(), side, "{:?}", h.state().effect_problems());
    };
    // Эффект лежит рядом с моделью под тем же именем и назначается сам.
    h.state_mut().open_file(&folder.file("ткань.pmx"), &ctx);
    wait(&mut h);
    click_if(&mut h, "ОК");
    until(&mut h, 256);
    run(&mut h, Command::EffectsOn);
    until(&mut h, 1024);
    run(&mut h, Command::EffectsOn);
    until(&mut h, 256);
}

#[test]
#[cfg(windows)]
fn a_post_effect_is_switched_off_and_the_window_stretches() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("эффект кадра");
    let mut h = with_model(&folder, Look::Legacy);
    let ctx = h.ctx.clone();
    h.state_mut().studio_mut().project.settings.size = [320, 180];
    std::fs::write(folder.file("кадр.x"), "xof 0303txt 0032\nMesh { 3; 0;0;0;, 0;1;0;, 1;0;0;; 1; 3;0,1,2;; }\n").unwrap();
    let text = "float Script : STANDARDSGLOBAL < string ScriptClass = \"scene\"; string ScriptOrder = \"postprocess\"; > = 0.8;\n\
        texture Aside : OFFSCREENRENDERTARGET < string Description = \"подсветка\"; string DefaultEffect = \"self = hide; * = none\"; >;\n\
        float4 VS(float4 p : POSITION) : POSITION { return p; }\n\
        float4 PS() : COLOR { return float4(0, 1, 0, 1); }\n\
        technique T < string Script = \"ScriptExternal=Color; Pass=P;\"; > {\n\
        pass P < string Script = \"Draw=Buffer;\"; > { ZEnable = false; VertexShader = compile vs_2_0 VS(); PixelShader = compile ps_2_0 PS(); } }\n";
    std::fs::write(folder.file("кадр.fx"), text).unwrap();
    h.state_mut().open_file(&folder.file("кадр.x"), &ctx);
    wait(&mut h);
    assert!(green(&mut h, &folder) > 50_000, "эффект закрывает весь кадр");

    run(&mut h, Command::EffectMapping);
    let tabs = |h: &Harness<App>| h.query_by_role_and_label(Role::Tab, "Aside").is_some();
    assert!(tabs(&h));
    h.get_by_role_and_label(Role::CheckBox, "кадр.x").click();
    (0..3).for_each(|_| h.step());
    assert!(!tabs(&h), "у выключенного эффекта сторонних кадров нет");
    let apply = h.get_by_label("применить").rect();
    click(&mut h, "применить");
    assert_eq!(green(&mut h, &folder), 0, "эффект выключен");

    // Окно растягивается за угол: кнопки уходят вниз вместе с ним.
    let corner = apply.right_bottom() + vec2(24.0, 20.0);
    let found = (0..12).any(|i| {
        let from = corner - vec2(0.0, 1.0) * i as f32;
        pull(&mut h, from, from + vec2(60.0, 80.0));
        h.get_by_label("применить").rect().bottom() > apply.bottom() + 20.0
    });
    assert!(found, "окно не растянулось");
    let size = h.get_by_label("применить").rect();
    (0..20).for_each(|_| h.step());
    assert_eq!(h.get_by_label("применить").rect(), size, "само окно не растёт");
    click(&mut h, "отмена");

    let project = folder.file("сцена.pmm");
    assert!(h.state_mut().save_project(&project));
    let saved = String::from_utf8_lossy(&std::fs::read(folder.file("сцена.emm")).unwrap()).into_owned();
    let accessory = saved.lines().filter(|l| l.starts_with("Acs")).skip(1).collect::<Vec<_>>();
    assert!(accessory.len() == 1 && accessory[0].ends_with(".show = false"), "{saved}");
    h.state_mut().open_file(&project, &ctx);
    wait(&mut h);
    assert_eq!(green(&mut h, &folder), 0, "и после открытия выключен");
    run(&mut h, Command::EffectMapping);
    h.get_by_role_and_label(Role::CheckBox, "кадр.x").click();
    (0..3).for_each(|_| h.step());
    click(&mut h, "ОК");
    assert!(green(&mut h, &folder) > 50_000, "и включается обратно");
}

/// «track»: при правке модели камера идёт за записанными ключами, а без неё стоит на месте. Галочки «model» и «bone»
/// ведут вид за моделью и костью.
#[test]
fn the_camera_follows_its_keys_while_a_model_is_edited() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("слежение");
    let mut h = with_model(&folder, Look::Legacy);
    let ctx = h.ctx.clone();
    let id = h.state().studio().project.models[0].id;
    let place = |h: &Harness<App>| h.state().studio().project.camera_now.target;
    let near = |a: Vec3, b: Vec3| assert!((a - b).length() < 1e-3, "{a} вместо {b}");
    let go = |h: &mut Harness<App>, frame: f32| {
        h.state_mut().go(frame);
        (0..3).for_each(|_| h.step());
    };
    {
        let studio = h.state_mut().studio_mut();
        studio.set_target(Target::Stage);
        for (frame, x) in [(0.0, 0.0), (30.0, 8.0)] {
            studio.seek(frame);
            studio.project.camera_now.target = Vec3::new(x, 10.0, 0.0);
            studio.register_camera(None);
        }
        studio.seek(0.0);
        studio.set_target(Target::Model(id));
    }
    (0..3).for_each(|_| h.step());
    go(&mut h, 30.0);
    near(place(&h), Vec3::new(0.0, 10.0, 0.0));
    click(&mut h, "следить");
    near(place(&h), Vec3::new(8.0, 10.0, 0.0));
    go(&mut h, 15.0);
    near(place(&h), Vec3::new(4.0, 10.0, 0.0));

    // Кнопка сохраняется вместе с проектом.
    let project = folder.file("слежение.pmm");
    assert!(h.state_mut().save_project(&project));
    let file = mmd_format::pmm::Pmm::from_bytes(&std::fs::read(&project).unwrap()).unwrap();
    assert_eq!((file.camera_now.target, file.tail.unwrap().camera_follows), ([4.0, 10.0, -45.0], 1));
    h.state_mut().open_file(&project, &ctx);
    wait(&mut h);
    assert!(h.state().studio().project.settings.tracking);
    near(place(&h), Vec3::new(4.0, 10.0, 0.0));
    click(&mut h, "следить");
    go(&mut h, 0.0);
    near(place(&h), Vec3::new(4.0, 10.0, 0.0));

    // Вид идёт за выбранной костью, но не прыгает, когда выбирают другую.
    run(&mut h, Command::FollowBone);
    near(place(&h), Vec3::new(4.0, 10.0, 0.0));
    let bone = h.state().studio().model().unwrap().active;
    h.state_mut().studio_mut().model_mut().unwrap().now.bones[bone].position.x += 2.0;
    (0..3).for_each(|_| h.step());
    near(place(&h), Vec3::new(6.0, 10.0, 0.0));
    run(&mut h, Command::FollowBone);
    near(place(&h), Vec3::new(6.0, 10.0, 0.0));
    // Вид спереди возвращает камеру на место.
    run(&mut h, Command::ViewFront);
    near(place(&h), Vec3::new(0.0, 10.0, 0.0));
}

/// Рукоятки, значки в углу, правый двойной щелчок и колесо прежнего вида.
#[test]
fn the_old_view_is_handled_as_in_mmd() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("рукоятки");
    let mut h = with_model(&folder, Look::Legacy);
    let on = |h: &Harness<App>, c: Command| h.state().checked(c) == Some(true);
    let picture = h.state().picture().unwrap();
    let double = |h: &mut Harness<App>, at: Pos2| {
        h.hover_at(at);
        for pressed in [true, false, true, false] {
            h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Secondary, pressed, modifiers: Modifiers::NONE });
            h.step();
        }
        (0..60).for_each(|_| h.step());
    };
    // Двойной щелчок правой: из любой кнопки — «выбор», ещё раз — без костей, по панелям снизу — к камере.
    run(&mut h, Command::ToolRotate);
    let free = picture.left_top() + egui::vec2(60.0, 60.0);
    double(&mut h, free);
    assert!(on(&h, Command::ToolSelect));
    double(&mut h, free);
    assert!(![Command::ToolSelect, Command::ToolRotate, Command::ToolMove, Command::ToolBox].iter().any(|c| on(&h, *c)));
    let below = egui::pos2(picture.right() - 20.0, picture.bottom() + 120.0);
    double(&mut h, below);
    assert_eq!(h.state().studio().target, Target::Stage);
    double(&mut h, free);
    assert!(matches!(h.state().studio().target, Target::Model(_)));
    // Колесо слушают и панели.
    let far = |h: &Harness<App>| h.state().studio().project.camera_now.distance;
    let before = far(&h);
    h.hover_at(below);
    h.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Line,
        delta: egui::vec2(0.0, 1.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
        modifiers: Modifiers::NONE,
    });
    h.step();
    assert!((far(&h) - before - 6.0).abs() < 1e-3, "{} после {before}", far(&h));
    // Обод рукоятки ведёт кость за мышью, рука двигает её в плоскости экрана.
    run(&mut h, Command::ViewFront);
    let bone = h.state().studio().model().unwrap().active;
    let now = |h: &Harness<App>| h.state().studio().model().unwrap().now.bones[bone];
    let centre = h.state().bone_place(bone).unwrap();
    run(&mut h, Command::ToolRotate);
    pull(&mut h, centre + egui::vec2(40.0, 0.0), centre + egui::vec2(0.0, 40.0));
    let angle = now(&h).rotation.to_axis_angle();
    assert!((angle.1.to_degrees() - 90.0).abs() < 3.0, "поворот {angle:?}");
    assert!(angle.0.z.abs() > 0.99, "ось {angle:?}");
    run(&mut h, Command::ToolMove);
    pull(&mut h, centre, centre + egui::vec2(30.0, -20.0));
    let moved = now(&h).position;
    assert!(moved.x > 0.5 && moved.y > 0.3 && moved.z.abs() < 0.05, "сдвиг {moved}");
    let place = h.state().bone_place(bone).unwrap();
    // На мониторе 1920×1080 при угле обзора 30° кость по формуле MMD чуть обгоняет мышь.
    assert!((place - centre - egui::vec2(31.1, -21.8)).length() < 0.5, "кость у мыши: {place:?} от {centre:?}");
    // Цифра 1 у модели ближе, у камеры дальше.
    run(&mut h, Command::ViewBottom);
    assert_eq!(far(&h), -30.0);
    run(&mut h, Command::ToStage);
    run(&mut h, Command::ViewCamera);
    assert_eq!(far(&h), -45.0);
}

/// У камеры третье положение осей двигает и крутит выбранный аксессуар.
#[test]
fn corner_signs_drive_the_accessory() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("значки");
    let mut h = with_model(&folder, Look::Legacy);
    let ctx = h.ctx.clone();
    let path = shield(&folder);
    h.state_mut().open_file(&path, &ctx);
    wait(&mut h);
    run(&mut h, Command::ToStage);
    let picture = h.state().picture().unwrap();
    let camera = h.state().studio().project.camera_now;
    (0..2).for_each(|_| run(&mut h, Command::LocalAxes));
    // Значки растут вместе с шириной кадра.
    let sign = |x: f32, y: f32| picture.right_bottom() - egui::vec2(x, y) * (picture.width() / 1141.0);
    // Тянется на точки экрана: они от размера кадра не зависят.
    let up = |from: Pos2, by: f32| from - egui::vec2(0.0, by);
    pull(&mut h, sign(115.0, 26.0), up(sign(115.0, 26.0), 20.0));
    pull(&mut h, sign(73.0, 68.0), up(sign(73.0, 68.0), -10.0));
    let project = &h.state().studio().project;
    let now = project.accessories[0].now;
    assert!((now.position.x - 1.0).abs() < 0.01, "место {}", now.position);
    assert!((now.rotation.y - 0.2).abs() < 0.01, "поворот {}", now.rotation);
    assert_eq!(project.camera_now, camera, "камера не тронута");
    // Третье нажатие возвращает оси камеры.
    run(&mut h, Command::LocalAxes);
    pull(&mut h, sign(115.0, 26.0), up(sign(115.0, 26.0), 20.0));
    assert_eq!(h.state().studio().project.accessories[0].now, now);
    assert_ne!(h.state().studio().project.camera_now, camera);
}

/// Место вкладки панели на экране.
fn tab(h: &Harness<App>, name: &str) -> Option<Rect> {
    h.query_by_role_and_label(Role::Tab, name).map(|n| n.rect())
}

fn at(h: &Harness<App>, name: &str) -> Rect {
    tab(h, name).unwrap_or_else(|| panic!("нет панели «{name}»"))
}

/// Перетащить мышью.
fn pull(h: &mut Harness<App>, from: Pos2, to: Pos2) {
    h.drag_at(from);
    h.step();
    for part in [0.3, 0.7, 1.0] {
        h.hover_at(from.lerp(to, part));
        h.step();
    }
    h.drop_at(to);
    (0..3).for_each(|_| h.step());
}

fn choose(h: &mut Harness<App>, layout: &str, item: &str) {
    click(h, &format!("макет: {layout}"));
    click(h, item);
}

fn written(folder: &Folder) -> Settings {
    Settings::load(&folder.file("настройки.json"))
}

#[test]
fn panels_are_dragged_and_stay_where_they_were_put() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("панели");
    let mut h = with_model(&folder, Look::Modern);
    // К нижнему краю картинки: список сцены встаёт под неё.
    let (scene, view) = (at(&h, "сцена"), at(&h, "картинка"));
    pull(&mut h, scene.center(), pos2(view.left() + 400.0, 600.0));
    let (scene, view) = (at(&h, "сцена"), at(&h, "картинка"));
    assert!(scene.top() > 300.0 && (scene.left() - view.left()).abs() < 1.0, "сцена {scene:?}, картинка {view:?}");
    assert!(view.left() < 10.0, "освободившееся место досталось картинке");
    // В середину другой панели: вкладкой к ней.
    let properties = at(&h, "свойства");
    pull(&mut h, scene.center(), properties.center() + vec2(60.0, 250.0));
    let scene = at(&h, "сцена");
    assert!((scene.top() - properties.top()).abs() < 1.0 && scene.left() > properties.left(), "сцена {scene:?}");
    // Перестановка вкладок и край всего окна.
    pull(&mut h, scene.center(), properties.left_center() + vec2(4.0, 0.0));
    assert!(at(&h, "сцена").left() < at(&h, "свойства").left());
    let curve = at(&h, "кривые");
    pull(&mut h, curve.center(), pos2(3.0, 400.0));
    assert!(at(&h, "кривые").left() < 10.0 && at(&h, "кривые").top() < 100.0);
    // Граница: картинка отдаёт место соседу.
    let before = at(&h, "картинка").left();
    pull(&mut h, pos2(before - 4.5, 400.0), pos2(before + 95.5, 400.0));
    let after = at(&h, "картинка").left();
    assert!((after - before - 100.0).abs() < 2.0, "{before} → {after}");
    // Escape отменяет перенос.
    let place = at(&h, "кривые");
    h.drag_at(place.center());
    h.step();
    h.hover_at(pos2(800.0, 400.0));
    h.step();
    h.key_press(Key::Escape);
    h.step();
    h.drop_at(pos2(800.0, 400.0));
    (0..2).for_each(|_| h.step());
    assert_eq!(at(&h, "кривые"), place);

    // Новый запуск: всё там же, а сброс возвращает обычный вид.
    let places = |h: &Harness<App>| ["картинка", "кривые", "сцена", "шкала кадров"].map(|n| at(h, n));
    let (own, last) = (written(&folder), places(&h));
    drop(h);
    let mut h = window(&folder, Vec::new(), &own);
    assert_eq!(places(&h), last);
    choose(&mut h, "обычный *", "вернуть как было");
    assert!(at(&h, "сцена").left() < 10.0 && at(&h, "кривые").top() > 500.0);
}

#[test]
fn layouts_are_chosen_saved_and_locked() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("макеты");
    let mut h = with_model(&folder, Look::Modern);
    choose(&mut h, "обычный", "позы и лицо");
    assert!(tab(&h, "лицо").is_some() && tab(&h, "свойства").is_none());
    // Крестик закрывает панель.
    let model = at(&h, "модель");
    h.hover_at(model.center());
    h.step();
    click(&mut h, "× модель");
    assert!(tab(&h, "модель").is_none());
    choose(&mut h, "позы и лицо *", "сохранить как…");
    assert!(h.query_by_role_and_label(Role::TextInput, "название макета").is_some());
    h.get_by_role_and_label(Role::TextInput, "название макета").type_text("мой");
    (0..2).for_each(|_| h.step());
    // Первая кнопка с таким названием — «сохранить проект» на панели инструментов.
    h.query_all_by_role_and_label(Role::Button, "сохранить").last().expect("кнопка окна").click();
    (0..2).for_each(|_| h.step());
    assert_eq!(written(&folder).layouts.current, "мой");
    choose(&mut h, "мой", "позы и лицо");
    assert!(tab(&h, "модель").is_some(), "готовый макет остался каким был");
    choose(&mut h, "позы и лицо", "мой");
    assert!(tab(&h, "модель").is_none());

    // Двойной щелчок разворачивает панель и возвращает её.
    let face = at(&h, "лицо");
    // Прошлый щелчок по меню не должен сойти за половину двойного.
    (0..30).for_each(|_| h.step());
    for shown in [false, true] {
        let place = at(&h, "лицо").center();
        (0..2).for_each(|_| {
            h.drag_at(place);
            h.drop_at(place);
        });
        (0..3).for_each(|_| h.step());
        assert_eq!(tab(&h, "картинка").is_some(), shown);
        (0..30).for_each(|_| h.step());
    }
    assert_eq!(at(&h, "лицо"), face);

    // Закреплённые панели не сдвинуть, а у одиночных нет полоски с названием.
    h.state_mut().settings_mut().layouts.locked = true;
    (0..2).for_each(|_| h.step());
    assert!(tab(&h, "картинка").is_none());
    h.state_mut().settings_mut().layouts.locked = false;
    (0..2).for_each(|_| h.step());

    choose(&mut h, "мой", "удалить макет…");
    click(&mut h, "удалить");
    let left = written(&folder).layouts;
    assert_eq!((left.current.as_str(), left.own.len()), ("#main", 0));
}

/// Отчёт о падении 0.2.1: шкалу в своём окне сжали, и полоса прокрутки стала короче своего бегунка.
#[test]
fn no_window_is_too_small() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("теснота");
    let mut h = with_model(&folder, Look::Modern);
    // Шкала с одной строкой живёт на отрезке в десяток точек, поэтому шаг мелкий.
    let sides: Vec<f32> = (4..34).map(|i| i as f32 * 8.0).collect();
    let squeeze = |h: &mut Harness<App>| {
        for (w, tall) in sides.iter().flat_map(|a| [(*a, 600.0), (900.0, *a), (*a, *a)]) {
            h.set_size(vec2(w, tall));
            (0..2).for_each(|_| h.step());
        }
    };
    let model = h.state().studio().project.models.first().map(|m| Target::Model(m.id)).unwrap();
    for target in [Target::Stage, model] {
        h.state_mut().studio_mut().set_target(target);
        for (key, _) in PANELS {
            h.state_mut().settings_mut().layouts.set(Dock::new(tabs([key])));
            squeeze(&mut h);
        }
    }
    h.state_mut().settings_mut().look = Look::Legacy;
    squeeze(&mut h);
}

#[test]
fn every_panel_opens_everywhere() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("все панели");
    let mut h = with_model(&folder, Look::Modern);
    let ctx = h.ctx.clone();
    for stage in [false, true] {
        let target = h.state().studio().project.models.first().map(|m| Target::Model(m.id));
        h.state_mut().studio_mut().set_target(if stage { Target::Stage } else { target.expect("модель на месте") });
        for (key, _) in PANELS {
            let name = mmd_app::layouts::title(key);
            // Одна во всём окне, в тесной полоске и в своём окне.
            for tight in [false, true] {
                let mut dock = Dock::new(tabs([key]));
                if tight {
                    let other = if key == "view" { "scene" } else { "view" };
                    dock = Dock::new(row([(1500.0, tabs([other])), (30.0, tabs([key]))]));
                }
                h.state_mut().settings_mut().layouts.set(dock);
                (0..3).for_each(|_| h.step());
                assert!(tab(&h, name).is_some(), "{key}");
            }
            let mut dock = Dock::new(tabs([if key == "view" { "scene" } else { "view" }]));
            dock.floats.push(Float { tabs: vec![key.into()], active: 0, size: [500.0, 400.0], place: None });
            h.state_mut().settings_mut().layouts.set(dock);
            (0..3).for_each(|_| h.step());
            assert!(tab(&h, name).is_some(), "{key} в отдельном окне");
        }
    }
    // Закрыто всё: из пустого места открывается любая.
    h.state_mut().settings_mut().layouts.set(Dock::default());
    (0..2).for_each(|_| h.step());
    click(&mut h, "картинка");
    assert!(tab(&h, "картинка").is_some());
    // Мимо окна программы: панель уходит в своё окно.
    h.state_mut().settings_mut().layouts.reset();
    (0..2).for_each(|_| h.step());
    let curve = at(&h, "кривые").center();
    pull(&mut h, curve, pos2(1900.0, 400.0));
    assert!(h.state().settings().layouts.now().is_floating("curve"));
    h.state_mut().run(Command::Play, &ctx);
    (0..3).for_each(|_| h.step());
}

#[test]
fn keys_of_the_old_look_walk_as_in_mmd() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("клавиши");
    let mut h = with_model(&folder, Look::Legacy);
    let tap = |h: &mut Harness<App>, modifiers: Modifiers, key: Key| {
        h.key_press_modifiers(modifiers, key);
        (0..3).for_each(|_| h.step());
    };
    let active = |h: &Harness<App>| h.state().studio().model().unwrap().active;
    let open = |h: &mut Harness<App>, on: bool| {
        let m = h.state_mut().studio_mut().model_mut().unwrap();
        let group = m.asset.groups.iter().position(|g| !g.bones.is_empty()).unwrap();
        m.open[group] = on;
    };
    // Свёрнутые группы стрелки обходят стороной, в раскрытых идут по костям.
    h.state_mut().studio_mut().select_bone(0, false);
    open(&mut h, false);
    tap(&mut h, Modifiers::NONE, Key::ArrowDown);
    assert_eq!(active(&h), 0);
    open(&mut h, true);
    for (key, bone) in [(Key::ArrowDown, 1), (Key::ArrowDown, 2), (Key::ArrowDown, 2), (Key::ArrowUp, 1), (Key::ArrowUp, 0)] {
        tap(&mut h, Modifiers::NONE, key);
        assert_eq!(active(&h), bone);
    }
    // Удержанная стрелка: шаг сразу, следующий через 0,4 с, дальше каждый кадр.
    let at = |h: &Harness<App>| h.state().studio().at();
    let from = at(&h);
    h.key_down(Key::ArrowRight);
    (0..20).for_each(|_| h.step());
    assert_eq!(at(&h), from + 1);
    (0..20).for_each(|_| h.step());
    let gone = at(&h) - from;
    assert!((10..=18).contains(&gone), "прошло кадров: {gone}");
    h.key_up(Key::ArrowRight);
    h.step();
    let stopped = at(&h);
    (0..40).for_each(|_| h.step());
    assert_eq!(at(&h), stopped);
    // Tab в числах ходит кругом по месту и углу.
    let here = |h: &Harness<App>| {
        let found = h.query_all(egui_kittest::kittest::By::new().predicate(|n| n.is_focused())).next();
        found.and_then(|n| n.accesskit_node().label())
    };
    h.get_by_role_and_label(Role::TextInput, "место Z").focus();
    h.step();
    for name in ["угол X", "угол Y", "угол Z", "место X"] {
        tap(&mut h, Modifiers::NONE, Key::Tab);
        assert_eq!(here(&h).as_deref(), Some(name));
    }
    tap(&mut h, Modifiers::SHIFT, Key::Tab);
    assert_eq!(here(&h).as_deref(), Some("угол Z"));
    tap(&mut h, Modifiers::NONE, Key::Enter);
    // У сцены стрелки ходят по строкам шкалы, а в круг чисел входит расстояние.
    run(&mut h, Command::ToStage);
    let row = |h: &Harness<App>| h.state().studio().stage_rows.clone();
    tap(&mut h, Modifiers::NONE, Key::ArrowDown);
    assert_eq!(row(&h), [mmd_scene::Channel::Light]);
    (0..5).for_each(|_| tap(&mut h, Modifiers::NONE, Key::ArrowDown));
    assert_eq!(row(&h), [mmd_scene::Channel::Gravity]);
    (0..5).for_each(|_| tap(&mut h, Modifiers::NONE, Key::ArrowUp));
    assert_eq!(row(&h), [mmd_scene::Channel::Camera]);
    h.get_by_role_and_label(Role::TextInput, "угол Z").focus();
    h.step();
    tap(&mut h, Modifiers::NONE, Key::Tab);
    assert_eq!(here(&h).as_deref(), Some("расстояние"));
    // Без поля Tab меняет модель и ни на какую кнопку не встаёт.
    tap(&mut h, Modifiers::NONE, Key::Enter);
    tap(&mut h, Modifiers::NONE, Key::Tab);
    assert_eq!(here(&h), None);
    assert!(matches!(h.state().studio().target, Target::Model(_)));
}

/// У японских окон MMD своя раскладка: проверяется окно притяжения.
#[test]
fn japanese_windows_have_their_own_layout() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("японский");
    let field = |language: &str, name: &str, side: &str| {
        let settings = Settings { language: language.into(), look: Look::Legacy, ..Settings::default() };
        let mut h = window(&folder, vec![], &settings);
        run(&mut h, Command::Gravity);
        let left = |name: &str| h.get_by_role_and_label(Role::TextInput, name).rect().min.x;
        left(side) - left(name)
    };
    let (english, japanese) = (field("en", "acceleration", "direction X"), field("ja", "加速度", "方向 X"));
    // 53 и 33 четверти ширины буквы.
    assert_eq!((japanese - english).round(), 35.0);
}

/// Снимок окна в папку `SABI_SHOTS`, если она задана: посмотреть глазами.
#[cfg(windows)]
fn shot_of(harness: &mut Harness<App>, name: &str) {
    if let Some(folder) = std::env::var_os("SABI_SHOTS") {
        harness.render().unwrap().save(Path::new(&folder).join(format!("{name}.png"))).unwrap();
    }
}

/// Собрать библиотеку датчика, которая вместо человека показывает застывшую позу.
#[cfg(windows)]
fn fake_sensor(folder: &Folder) {
    std::fs::create_dir_all(folder.file("Data")).unwrap();
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fake/sensor.rs");
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    let made = std::process::Command::new(rustc)
        .args(["--edition", "2024", "--crate-type", "cdylib", "-o"])
        .arg(folder.file("Data").join("DxOpenNI.dll"))
        .arg(source)
        .output()
        .expect("rustc");
    assert!(made.status.success(), "{}", String::from_utf8_lossy(&made.stderr));
}

/// Датчик ведёт модель, а запись после отсчёта ложится ключами от нынешнего кадра.
#[cfg(windows)]
#[test]
fn the_sensor_leads_the_model_and_records_keys() {
    let Some(_gpu) = gpu() else { return };
    let folder = Folder::new("датчик");
    fake_sensor(&folder);
    let mut h = with_model(&folder, Look::Legacy);
    let path = folder.file("человек.pmx");
    let mut pmx = h.state().studio().model().unwrap().asset.pmx.clone();
    let base = pmx.bones[0].clone();
    for (name, x, y) in [("左腕", 1.0, 14.0), ("右腕", -1.0, 14.0), ("左足", 1.0, 10.0), ("左ひざ", 1.0, 5.0)] {
        pmx.bones.push(Bone { name: name.into(), parent: 0, position: [x, y, 0.0], ..base.clone() });
    }
    std::fs::write(&path, pmx.to_bytes().unwrap()).unwrap();
    let ctx = h.ctx.clone();
    h.state_mut().load(&path, false, &ctx);
    wait(&mut h);
    if h.query_by_role_and_label(Role::Button, "ОК").is_some() {
        click(&mut h, "ОК");
    }
    h.state_mut().go(10.0);
    h.step();
    assert!(!h.state().enabled(Command::CaptureMotion));

    run(&mut h, Command::Kinect);
    let until = |h: &mut Harness<App>, seconds: f32, done: &dyn Fn(&App) -> bool| {
        let end = std::time::Instant::now() + Duration::from_secs_f32(seconds);
        while !done(h.state()) && std::time::Instant::now() < end {
            h.step();
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(done(h.state()));
    };
    until(&mut h, 5.0, &|app| app.enabled(Command::CaptureMotion));
    (0..3).for_each(|_| h.step());
    let bone = |h: &Harness<App>, name: &str| {
        let model = h.state().studio().model().unwrap();
        let bone = model.asset.bone(name).unwrap();
        (model.now.bones[bone], model.bones[bone].clone())
    };
    // Рука поднята вверх: от опущенной на 35° это поворот на 125°.
    let up = bone(&h, "右腕").0.rotation.angle_between(Default::default()).to_degrees();
    assert!((up - 125.0).abs() < 0.5, "{up}");
    let side = bone(&h, "左腕").0.rotation.angle_between(Default::default()).to_degrees();
    assert!((side - 35.0).abs() < 0.5, "{side}");
    // 800 мм ноги на 10 единиц модели.
    assert!((bone(&h, "センター").0.position - Vec3::new(1.125, 2.5, 0.0)).length() < 1e-3);

    // «L-R reversing» меняет руки местами.
    run(&mut h, Command::CaptureMirror);
    std::thread::sleep(Duration::from_millis(40));
    h.step();
    assert!((bone(&h, "左腕").0.rotation.angle_between(Default::default()).to_degrees() - 125.0).abs() < 0.5);
    run(&mut h, Command::CaptureMirror);

    run(&mut h, Command::CaptureMotion);
    assert_eq!(h.state().checked(Command::CaptureMotion), Some(true));
    let end = std::time::Instant::now() + Duration::from_millis(4900);
    while std::time::Instant::now() < end {
        h.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    shot_of(&mut h, "датчик");
    h.key_press(Key::Escape);
    // Остановка записи выключает и датчик, как в MMD.
    until(&mut h, 2.0, &|app| app.checked(Command::Kinect) == Some(false));
    let (now, track) = bone(&h, "右腕");
    let frames: Vec<u32> = track.keys().map(|k| k.0).collect();
    assert!(frames.len() > 6 && frames[1] == 10 && frames.windows(2).skip(1).all(|w| w[1] == w[0] + 1), "{frames:?}");
    assert!((now.rotation.angle_between(Default::default()).to_degrees() - 125.0).abs() < 0.5);
    assert_eq!(h.state().studio().at(), 10);
    run(&mut h, Command::Undo);
    assert_eq!(bone(&h, "右腕").1.len(), 1);

    // Файл .oni, которого нет, библиотека не открывает, и датчик остаётся выключенным.
    h.state_mut().open_file(&folder.file("нет.oni"), &ctx);
    assert_eq!(h.state().checked(Command::Kinect), Some(false));
}
