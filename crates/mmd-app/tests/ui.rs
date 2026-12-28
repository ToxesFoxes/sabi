//! Проверка окна без самого окна: интерфейс строится в памяти, в него отправляются
//! щелчки и клавиши, результат читается из проекта. Без видеокарты тесты пропускаются.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use eframe::egui::accesskit::Role;
use eframe::egui::{Key, Modifiers, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use mmd_app::command::Command;
use mmd_app::settings::{Look, Settings};
use mmd_app::{App, Launch};
use mmd_format::pmx::{
    BodyMode, BodyShape, Bone, BoneFlags, DisplayFrame, FrameItem, Material, Morph, MorphOffsets, MorphPanel, Pmx, RigidBody, Toon, Vertex,
};
use mmd_scene::Target;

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
    let launch = Launch { files, settings: Some(place), headless: true };
    let mut harness = Harness::builder()
        .with_size(vec2(1584.0, 961.0))
        .with_max_steps(4)
        .with_context_setup(|ctx| ctx.add_font_provider(Arc::new(egui_system_font_provider::SystemFontProvider::new())))
        .wgpu()
        .build_eframe(|cc| App::new(cc, launch).expect("отрисовка"));
    wait(&mut harness);
    harness
}

fn wait(harness: &mut Harness<App>) {
    for _ in 0..2000 {
        harness.step();
        if !harness.state().is_loading() {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    (0..3).for_each(|_| harness.step());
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
    assert!(h.state_mut().save_project(&path));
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
    let cells = h.get_by_label("шкала кадров").rect();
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
    assert_eq!((accessory.name.as_str(), accessory.now.position.y), ("щит", -4.0));
    assert_eq!(accessory.now.parent.map(|p| p.bone), Some(0));

    h.state_mut().studio_mut().project.settings.size = [320, 180];
    let mut dark = |capture: u8| {
        h.state_mut().studio_mut().project.settings.capture = capture;
        (0..4).for_each(|_| h.step());
        let path = folder.file("кадр.png");
        h.state_mut().save_picture(&path).unwrap();
        image::open(path).unwrap().to_rgb8().pixels().filter(|p| p.0.iter().all(|c| *c < 40)).count()
    };
    let (file, screen, again) = (dark(0), dark(1), dark(0));
    assert!(file > 1000, "щит чёрный: {file}");
    assert!(screen < file / 2, "на щите виден кадр: {screen} против {file}");
    assert_eq!(again, file);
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
    row(&h, "(hide)");
    assert_eq!(green(&mut h, &folder), all, "без «применить» сцена прежняя");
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
