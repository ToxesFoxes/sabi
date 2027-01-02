//! Проверка окна редактора без самого окна: интерфейс строится в памяти,
//! в него отправляются щелчки и нажатия клавиш, результат читается из документа.
//! На машине без видеокарты тесты пропускаются.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use eframe::egui::accesskit::Role;
use eframe::egui::{Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use mmd_format::pmx::{
    self, BodyMode, BodyShape, Bone, BoneFlags, DisplayFrame, FrameItem, Joint, JointKind, Material, MaterialFlags, Morph, MorphOffsets,
    MorphPanel, Pmx, RigidBody, Toon, Vertex,
};
use pmx_app::{App, Launch};

/// Сколько тестов могут работать с видеокартой одновременно. Каждый тест
/// создаёт своё устройство и свои текстуры; когда их два десятка разом,
/// чтение кадра не укладывается в отведённое время.
const GPU_SLOTS: usize = 2;
static GPU_BUSY: (Mutex<usize>, Condvar) = (Mutex::new(0), Condvar::new());

/// Право работать с видеокартой; освобождается, когда тест закончился.
struct GpuSlot;

impl Drop for GpuSlot {
    fn drop(&mut self) {
        *GPU_BUSY.0.lock().unwrap_or_else(|e| e.into_inner()) -= 1;
        GPU_BUSY.1.notify_one();
    }
}

/// Дождаться своей очереди к видеокарте. `None` — видеокарты нет, тест пропускается.
fn gpu_slot() -> Option<GpuSlot> {
    let mut busy = GPU_BUSY.0.lock().unwrap_or_else(|e| e.into_inner());
    while *busy >= GPU_SLOTS {
        busy = GPU_BUSY.1.wait(busy).unwrap_or_else(|e| e.into_inner());
    }
    *busy += 1;
    drop(busy);
    let slot = GpuSlot;
    match pmx_render::Headless::new() {
        Ok(_) => Some(slot),
        Err(e) => {
            eprintln!("тест пропущен: {e}");
            None
        }
    }
}

/// Небольшая модель: квадрат из двух материалов, две кости, морф.
fn sample_model() -> Pmx {
    let mut p = Pmx::default();
    p.info.name = "образец".into();
    for (x, y) in [(-5.0, 0.0), (-5.0, 10.0), (5.0, 10.0), (5.0, 0.0)] {
        p.vertices.push(Vertex { position: [x, y, 0.0], normal: [0.0, 0.0, -1.0], ..Vertex::default() });
    }
    p.faces = vec![0, 1, 2, 0, 2, 3];
    let flat = Material { diffuse: [0.0, 0.0, 0.0, 1.0], toon: Toon::Texture(-1), index_count: 3, ..Material::default() };
    p.materials.push(Material { name: "ткань".into(), name_en: "cloth".into(), ambient: [1.0, 0.0, 0.0], ..flat.clone() });
    p.materials.push(Material { name: "кожа".into(), name_en: "skin".into(), ambient: [0.0, 0.0, 1.0], ..flat });
    p.bones.push(Bone { name: "центр".into(), tail_offset: [0.0, 5.0, 0.0], ..Bone::default() });
    p.bones
        .push(Bone { name: "голова".into(), parent: 0, position: [0.0, 8.0, 0.0], tail_offset: [0.0, 2.0, 0.0], ..Bone::default() });
    p.morphs.push(Morph {
        name: "улыбка".into(),
        name_en: "smile".into(),
        panel: MorphPanel::Mouth,
        offsets: MorphOffsets::Vertex(Vec::new()),
    });
    p.rigid_bodies.push(RigidBody {
        name: "тело центра".into(),
        bone: 0,
        shape: BodyShape::Box,
        size: [2.0, 1.0, 1.0],
        position: [0.0, 2.0, 0.0],
        ..RigidBody::default()
    });
    p.rigid_bodies.push(RigidBody {
        name: "тело головы".into(),
        bone: 1,
        shape: BodyShape::Sphere,
        size: [1.5, 0.0, 0.0],
        position: [0.0, 8.0, 0.0],
        mode: BodyMode::Dynamic,
        ..RigidBody::default()
    });
    p.joints.push(Joint { name: "шея".into(), body_a: 0, body_b: 1, position: [0.0, 6.0, 0.0], ..Joint::default() });
    p.display_frames.push(DisplayFrame { name: "Root".into(), name_en: "Root".into(), special: true, items: vec![FrameItem::Bone(0)] });
    p.display_frames.push(DisplayFrame { name: "表情".into(), name_en: "Exp".into(), special: true, items: vec![FrameItem::Morph(0)] });
    p
}

struct Fixture {
    dir: PathBuf,
    path: PathBuf,
}

impl Fixture {
    fn new(name: &str) -> Self {
        Self::with(name, |_| {})
    }

    /// Образец, изменённый перед записью на диск.
    fn with(name: &str, edit: impl FnOnce(&mut Pmx)) -> Self {
        let dir = std::env::temp_dir().join(format!("pmx-app-ui-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("образец.pmx");
        let mut model = sample_model();
        edit(&mut model);
        model.save(&path).unwrap();
        Self { dir, path }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

/// Запустить редактор с моделью и дождаться конца фоновой загрузки.
fn open(model: &Path, tab: &str) -> Harness<'static, App> {
    let launch = Launch { model: Some(model.to_owned()), tab: Some(tab.to_owned()), ..Launch::default() };
    let mut harness = Harness::builder()
        .with_size([1510.0, 890.0])
        // Таблица свойств подбирает ширину столбцов за несколько кадров.
        .with_max_steps(12)
        // Как и настоящее окно, тестовое берёт недостающие знаки (японские имена) из системных шрифтов.
        .with_context_setup(|ctx| ctx.add_font_provider(Arc::new(egui_system_font_provider::SystemFontProvider::new())))
        .wgpu_setup(eframe::egui_wgpu::WgpuSetupCreateNew::without_display_handle().into())
        .build_eframe(|cc| App::new(cc, launch).expect("редактор не запустился"));
    for _ in 0..1000 {
        harness.step();
        if !harness.state().is_loading() {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(!harness.state().is_loading(), "модель не загрузилась за отведённое время");
    assert_eq!(harness.state().last_error(), None);
    harness.run();
    harness
}

fn pmx<'a>(harness: &'a Harness<'_, App>) -> &'a Pmx {
    harness.state().document().expect("модель не открыта").pmx()
}

fn is_dirty(harness: &Harness<'_, App>) -> bool {
    harness.state().document().is_some_and(|d| d.is_dirty())
}

/// Сохранить снимок интерфейса, если задана папка в `PMX_UI_SHOTS`.
fn shot(harness: &mut Harness<'_, App>, name: &str) {
    if let Some(dir) = std::env::var_os("PMX_UI_SHOTS") {
        let image = harness.render().expect("не удалось нарисовать интерфейс");
        image.save(Path::new(&dir).join(format!("{name}.png"))).unwrap();
    }
}

#[test]
fn renaming_a_material_is_undoable_and_marks_the_document_changed() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("rename");
    let mut harness = open(&fixture.path, "materials");
    assert!(!is_dirty(&harness));

    // Свойства появляются после выбора материала в списке.
    assert!(harness.query_by_role_and_label(Role::TextInput, "Имя").is_none());
    harness.get_by_label("ткань").click();
    harness.run();
    let field = harness.get_by_role_and_label(Role::TextInput, "Имя");
    assert_eq!(field.value().as_deref(), Some("ткань"));

    field.focus();
    harness.run();
    harness.get_by_role_and_label(Role::TextInput, "Имя").type_text(" шёлк");
    harness.run();
    let renamed = pmx(&harness).materials[0].name.clone();
    assert!(renamed.contains("шёлк") && renamed.contains("ткань"), "получилось «{renamed}»");
    assert_eq!(pmx(&harness).materials[1].name, "кожа");
    assert!(is_dirty(&harness));
    assert_eq!(harness.state().document().unwrap().undo_label(), Some("Имя материала"));
    shot(&mut harness, "rename");

    // Ctrl+Z возвращает прежнее имя, и документ снова совпадает с файлом.
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    harness.run();
    assert_eq!(pmx(&harness).materials[0].name, "ткань");
    assert!(!is_dirty(&harness));

    // Ctrl+Y повторяет.
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Y);
    harness.run();
    assert_eq!(pmx(&harness).materials[0].name, renamed);
}

#[test]
fn material_flags_are_toggled_from_the_properties_panel() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("flags");
    let mut harness = open(&fixture.path, "materials");
    harness.get_by_label("кожа").click();
    harness.run();

    assert!(!pmx(&harness).materials[1].flags.contains(MaterialFlags::DOUBLE_SIDED));
    harness.get_by_label("Обе стороны").click();
    harness.run();
    assert!(pmx(&harness).materials[1].flags.contains(MaterialFlags::DOUBLE_SIDED));
    assert!(!pmx(&harness).materials[0].flags.contains(MaterialFlags::DOUBLE_SIDED), "соседний материал не тронут");

    harness.get_by_label("Контур").click();
    harness.run();
    assert!(pmx(&harness).materials[1].flags.contains(MaterialFlags::EDGE));

    // Два флажка — два отдельных шага истории.
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    harness.run();
    assert!(!pmx(&harness).materials[1].flags.contains(MaterialFlags::EDGE));
    assert!(pmx(&harness).materials[1].flags.contains(MaterialFlags::DOUBLE_SIDED));
}

#[test]
fn bones_and_morphs_can_be_renamed() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("names");
    let mut harness = open(&fixture.path, "bones");
    harness.get_by_label("голова").click();
    harness.run();
    harness.get_by_role_and_label(Role::TextInput, "Имя (англ.)").focus();
    harness.run();
    harness.get_by_role_and_label(Role::TextInput, "Имя (англ.)").type_text("head");
    harness.run();
    assert_eq!(pmx(&harness).bones[1].name_en, "head");

    harness.get_by_label("Морфы").click();
    harness.run();
    harness.get_by_label("улыбка").click();
    harness.run();
    harness.get_by_role_and_label(Role::TextInput, "Имя (англ.)").focus();
    harness.run();
    harness.get_by_role_and_label(Role::TextInput, "Имя (англ.)").type_text("!");
    harness.run();
    let name = &pmx(&harness).morphs[0].name_en;
    assert!(name.contains("smile") && name.contains('!'), "получилось «{name}»");
    assert_eq!(pmx(&harness).bones[1].name_en, "head", "правка морфа не задела кость");
}

#[test]
fn saving_writes_the_edited_model_and_keeps_a_backup() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("save");
    let original = fs::read(&fixture.path).unwrap();
    let mut harness = open(&fixture.path, "materials");

    harness.get_by_label("ткань").click();
    harness.run();
    harness.get_by_label("Обе стороны").click();
    harness.run();
    assert!(is_dirty(&harness));

    // Ctrl+S пишет в тот же файл.
    harness.key_press_modifiers(Modifiers::COMMAND, Key::S);
    harness.run();
    assert_eq!(harness.state().last_error(), None);
    assert!(!is_dirty(&harness));
    let saved = Pmx::load(&fixture.path).unwrap();
    assert_eq!(saved, *pmx(&harness));
    assert!(saved.materials[0].flags.contains(MaterialFlags::DOUBLE_SIDED));

    // Прежняя версия файла лежит рядом.
    assert_eq!(fs::read(fixture.dir.join("образец.pmx.bak")).unwrap(), original);

    // «Сохранить как» переключает документ на новый файл.
    let copy = fixture.dir.join("копия.pmx");
    assert!(harness.state_mut().save_as(copy.clone()));
    assert_eq!(harness.state().document().unwrap().path(), Some(copy.as_path()));
    assert_eq!(Pmx::load(&copy).unwrap(), saved);
}

#[test]
fn leaving_with_unsaved_changes_asks_first() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("unsaved");
    let mut harness = open(&fixture.path, "materials");
    harness.get_by_label("ткань").click();
    harness.run();
    harness.get_by_label("Обе стороны").click();
    harness.run();

    harness.get_by_label("Файл").click();
    harness.run();
    harness.get_by_label("Выход").click();
    harness.run();
    assert!(harness.query_by_label("Сохранить изменения?").is_some(), "должен появиться вопрос");
    shot(&mut harness, "unsaved");

    // «Отмена» оставляет всё как было.
    harness.get_by_label("Отмена").click();
    harness.run();
    assert!(harness.query_by_label("Сохранить изменения?").is_none());
    assert!(is_dirty(&harness));
    assert!(pmx(&harness).materials[0].flags.contains(MaterialFlags::DOUBLE_SIDED));

    // «Сохранить» записывает файл и только потом выполняет действие.
    harness.get_by_label("Файл").click();
    harness.run();
    harness.get_by_label("Выход").click();
    harness.run();
    harness.get_by_label("Сохранить").click();
    harness.run();
    assert!(!is_dirty(&harness));
    assert!(Pmx::load(&fixture.path).unwrap().materials[0].flags.contains(MaterialFlags::DOUBLE_SIDED));
}

/// Снимок окна с настоящей моделью — для проверки глазами.
/// Запускается, только если заданы `PMX_UI_SHOTS` и `PMX_UI_MODEL`.
#[test]
fn real_model_screenshot() {
    let (Some(_), Some(model)) = (std::env::var_os("PMX_UI_SHOTS"), std::env::var_os("PMX_UI_MODEL")) else { return };
    let Some(_gpu) = gpu_slot() else { return };
    let mut harness = open(Path::new(&model), "materials");
    let first = pmx(&harness).materials[0].name.clone();
    harness.get_all_by_label(first.as_str()).next().expect("материал в списке").click();
    harness.run();
    shot(&mut harness, "real");
    // Кость с самым большим числом вершин — в виде костей и в виде весов.
    let mut counts = vec![0usize; pmx(&harness).bones.len()];
    for vertex in &pmx(&harness).vertices {
        for (bone, _) in pmx_doc::weights::influences(&vertex.skinning) {
            if let Some(count) = usize::try_from(bone).ok().and_then(|b| counts.get_mut(b)) {
                *count += 1;
            }
        }
    }
    let busiest = (0..counts.len()).max_by_key(|i| counts[*i]).unwrap();
    let ctx = harness.ctx.clone();
    harness.state_mut().select(pmx_doc::ops::List::Bones, Some(busiest));
    assert!(harness.state_mut().run_command("Работать с костями", &ctx));
    harness.run_steps(4);
    shot(&mut harness, "real_bone");
    assert!(harness.state_mut().run_command("Кисть весов", &ctx));
    harness.run_steps(4);
    shot(&mut harness, "real_weight");
}

/// Сквозная проверка: действие в интерфейсе меняет картинку в 3D-виде.
#[test]
fn edits_and_visibility_reach_the_3d_view() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("view");
    let mut harness = open(&fixture.path, "materials");
    harness.get_by_label("ткань").click();
    harness.run();

    // Точка в 3D-виде внутри треугольника первого материала (красного).
    let sample = |harness: &mut Harness<'_, App>| {
        let image = harness.render().expect("не удалось нарисовать интерфейс");
        let pixel = image.get_pixel(image.width() * 640 / 1360, image.height() * 400 / 860).0;
        [pixel[0], pixel[1], pixel[2]]
    };
    let red = [255, 0, 0];
    assert_eq!(sample(&mut harness), red);

    // Полная прозрачность: сквозь материал виден фон.
    harness.get_by_role_and_label(Role::Slider, "Непрозрачность").set_value_accesskit(0.0);
    harness.run();
    assert_eq!(pmx(&harness).materials[0].diffuse[3], 0.0);
    let background = sample(&mut harness);
    assert_ne!(background, red);
    assert!(background.iter().all(|c| (15..60).contains(c)), "ожидался цвет фона, получено {background:?}");

    // Отмена возвращает и модель, и картинку.
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    harness.run();
    assert_eq!(pmx(&harness).materials[0].diffuse[3], 1.0);
    assert_eq!(sample(&mut harness), red);

    // Скрытие материала в списке — это вид, а не правка модели.
    harness.get_by_label("Показывать «ткань»").click();
    harness.run();
    assert_eq!(sample(&mut harness), background);
    assert!(!is_dirty(&harness));
}

/// Мышь в 3D-виде: перетаскивание вращает камеру, колесо приближает.
#[test]
fn the_mouse_controls_the_camera() {
    use eframe::egui::{Event, MouseWheelSource, MouseWheelUnit, TouchPhase, pos2, vec2};
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("camera");
    // На вкладке сведений правой панели нет: 3D-вид занимает всё место справа от списков.
    let mut harness = open(&fixture.path, "info");
    let pixel = |harness: &mut Harness<'_, App>, x: u32, y: u32| {
        let p = harness.render().expect("не удалось нарисовать интерфейс").get_pixel(x, y).0;
        [p[0], p[1], p[2]]
    };
    let (red, blue) = ([255, 0, 0], [0, 0, 255]);
    let centre = pos2(735.0, 460.0);
    // Квадрат стоит лицом к камере: слева вверху красный материал, справа внизу синий.
    assert_eq!(pixel(&mut harness, 685, 410), red);
    assert_eq!(pixel(&mut harness, 785, 510), blue);
    let far_corner = pixel(&mut harness, 400, 140);
    assert_ne!(far_corner, red, "до приближения в углу вида фон");

    // Колесо на себя — приближение: квадрат вырастает и закрывает угол вида.
    harness.hover_at(centre);
    harness.run();
    for _ in 0..12 {
        harness.event(Event::MouseWheel {
            unit: MouseWheelUnit::Line,
            delta: vec2(0.0, 3.0),
            phase: TouchPhase::Move,
            source: MouseWheelSource::Wheel,
            modifiers: Modifiers::NONE,
        });
        harness.run();
    }
    assert_eq!(pixel(&mut harness, 400, 140), red, "после приближения квадрат занимает весь вид");

    // Перетаскивание на пол-оборота: камера заходит сзади, а изнанка
    // односторонних граней не рисуется.
    harness.drag_at(centre);
    harness.run();
    for step in 1..=8 {
        harness.hover_at(centre + vec2(step as f32 * 393.0 / 8.0, 0.0));
        harness.run();
    }
    harness.drop_at(centre + vec2(393.0, 0.0));
    harness.run();
    assert_eq!(pixel(&mut harness, 685, 410), far_corner, "сзади квадрат не виден");
    assert!(!is_dirty(&harness), "вращение камеры — не правка модели");
}

/// Открыть выпадающий список с подписью `label` и выбрать в нём вариант `option`.
fn pick(harness: &mut Harness<'_, App>, label: &str, option: &str) {
    harness.get_by_role_and_label(Role::ComboBox, label).scroll_to_me();
    harness.run();
    harness.get_by_role_and_label(Role::ComboBox, label).click();
    harness.run();
    // Тот же текст может стоять и в самом списке как текущее значение: нужен вариант из раскрытой части.
    harness.get_all_by_label(option).last().unwrap_or_else(|| panic!("нет варианта «{option}» в списке «{label}»")).click();
    harness.run();
}

#[test]
fn every_part_of_a_bone_can_be_edited() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("bone");
    let mut harness = open(&fixture.path, "bones");
    harness.get_by_label("голова").click();
    harness.run();
    let bone = |harness: &Harness<'_, App>| pmx(harness).bones[1].clone();
    assert_eq!(bone(&harness).parent, 0);

    // Родитель.
    pick(&mut harness, "Родитель", "— нет —");
    assert_eq!(bone(&harness).parent, -1);
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    harness.run();
    assert_eq!(bone(&harness).parent, 0);

    // Флаги.
    assert!(!bone(&harness).flags.contains(BoneFlags::MOVABLE));
    harness.get_by_label("Перемещение").click();
    harness.run();
    assert!(bone(&harness).flags.contains(BoneFlags::MOVABLE));

    // Хвост: смещение или кость.
    assert!(!bone(&harness).flags.contains(BoneFlags::TAIL_IS_BONE));
    pick(&mut harness, "Хвост", "кость");
    assert!(bone(&harness).flags.contains(BoneFlags::TAIL_IS_BONE));
    pick(&mut harness, "Кость хвоста", "0: центр");
    assert_eq!(bone(&harness).tail_bone, 0);
    assert_eq!(bone(&harness).tail_offset, [0.0, 2.0, 0.0], "смещение не потеряно, пока хвост указывает на кость");

    // Наследование появляется вместе с флажком.
    assert!(harness.query_by_role_and_label(Role::ComboBox, "Источник").is_none());
    harness.get_by_label("Наследует вращение").click();
    harness.run();
    pick(&mut harness, "Источник", "0: центр");
    assert_eq!(bone(&harness).inherit_parent, 0);
    assert!(bone(&harness).flags.contains(BoneFlags::INHERIT_ROTATION));

    // IK: флаг, цель, звенья.
    harness.get_by_label("Кость управляет IK").click();
    harness.run();
    pick(&mut harness, "Цель", "0: центр");
    click(&mut harness, "Добавить звено");
    click(&mut harness, "Добавить звено");
    let ik = bone(&harness).ik;
    assert_eq!((ik.loop_count, ik.limit_angle), (40, 2.0), "впервые включённый IK получает рабочие значения");
    assert_eq!(ik.target, 0);
    assert_eq!(ik.links.len(), 2);
    // У каждого из двух звеньев свой флажок; нужен первый.
    harness.get_all_by_label("ограничить").next().unwrap().click();
    harness.run();
    assert!(bone(&harness).ik.links[0].limit.is_some());
    harness.get_all_by_label("Убрать звено").next().unwrap().click();
    harness.run();
    assert_eq!(bone(&harness).ik.links.len(), 1);
    assert!(bone(&harness).ik.links[0].limit.is_none(), "удалено именно первое звено");

    // Всё это сохраняется и читается обратно без потерь.
    shot(&mut harness, "bone");
    harness.key_press_modifiers(Modifiers::COMMAND, Key::S);
    harness.run();
    assert_eq!(harness.state().last_error(), None);
    // Формат хранит только действующий вид хвоста, поэтому смещение,
    // сохранённое в редакторе про запас, в файл не попадает.
    let expected = Bone { tail_offset: [0.0; 3], ..bone(&harness) };
    assert_eq!(Pmx::load(&fixture.path).unwrap().bones[1], expected);
    assert_eq!(pmx(&harness).bones[0], sample_model().bones[0], "соседняя кость не тронута");
}

#[test]
fn rigid_bodies_are_edited_on_their_own_tab() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("body");
    let mut harness = open(&fixture.path, "bodies");
    harness.get_by_label("тело головы").click();
    harness.run();
    let body = |harness: &Harness<'_, App>| pmx(harness).rigid_bodies[1].clone();

    pick(&mut harness, "Форма", "капсула");
    assert_eq!(body(&harness).shape, BodyShape::Capsule);
    pick(&mut harness, "Режим", "физика с выравниванием по кости");
    assert_eq!(body(&harness).mode, BodyMode::DynamicWithBone);

    // Ссылка на кость выбирается через поиск.
    harness.get_by_role_and_label(Role::ComboBox, "Кость").click();
    harness.run();
    // Поле поиска нарисовано последним из текстовых полей — оно в раскрытом списке.
    harness.get_all_by_role(Role::TextInput).last().unwrap().focus();
    harness.run();
    harness.get_all_by_role(Role::TextInput).last().unwrap().type_text("цен");
    harness.run();
    assert!(harness.query_by_label("1: голова").is_none(), "поиск оставляет только подходящие кости");
    harness.get_by_label("0: центр").click();
    harness.run();
    assert_eq!(body(&harness).bone, 0);

    // Группы столкновения: снятая галочка убирает бит маски.
    assert_eq!(body(&harness).collision_mask, 0xFFFF);
    harness.get_by_label("3").click();
    harness.run();
    assert_eq!(body(&harness).collision_mask, 0xFFFB);

    assert_eq!(pmx(&harness).rigid_bodies[0], sample_model().rigid_bodies[0], "соседнее тело не тронуто");
    shot(&mut harness, "body");
}

#[test]
fn joints_are_edited_and_the_format_version_is_never_changed_silently() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("joint");
    let on_disk = fs::read(&fixture.path).unwrap();
    let mut harness = open(&fixture.path, "joints");
    harness.get_by_label("шея").click();
    harness.run();

    pick(&mut harness, "Тело B", "0: тело центра");
    assert_eq!(pmx(&harness).joints[0].body_b, 0);
    pick(&mut harness, "Вид", "шарнир (PMX 2.1)");
    assert_eq!(pmx(&harness).joints[0].kind, JointKind::Hinge);

    // Шарнир есть только в PMX 2.1, а модель версии 2.0: сохранение
    // отказывается и ничего не пишет, вместо того чтобы испортить соединение.
    harness.key_press_modifiers(Modifiers::COMMAND, Key::S);
    harness.run();
    let error = harness.state().last_error().expect("сохранение должно отказаться").to_owned();
    assert!(error.contains("2.1"), "{error}");
    assert!(is_dirty(&harness));
    assert_eq!(fs::read(&fixture.path).unwrap(), on_disk);

    // Версию повышает сам человек — на вкладке сведений.
    harness.get_by_label("Сведения").click();
    harness.run();
    pick(&mut harness, "Формат", "PMX 2.1");
    harness.key_press_modifiers(Modifiers::COMMAND, Key::S);
    harness.run();
    assert_eq!(harness.state().last_error(), None);
    let saved = Pmx::load(&fixture.path).unwrap();
    assert_eq!(saved.header.version, 2.1);
    assert_eq!(saved.joints[0].kind, JointKind::Hinge);
}

/// Снимок вкладки тел на настоящей модели — для проверки глазами.
#[test]
fn real_model_physics_screenshot() {
    let (Some(_), Some(model)) = (std::env::var_os("PMX_UI_SHOTS"), std::env::var_os("PMX_UI_MODEL")) else { return };
    let Some(_gpu) = gpu_slot() else { return };
    let mut harness = open(Path::new(&model), "bodies");
    let first = pmx(&harness).rigid_bodies[0].name.clone();
    harness.get_all_by_label(first.as_str()).next().expect("тело в списке").click();
    harness.run();
    shot(&mut harness, "real_bodies");
}

fn click(harness: &mut Harness<'_, App>, label: &str) {
    // Кнопка может стоять ниже видимой части панели: сначала панель прокручивается к ней.
    harness.get_by_label(label).scroll_to_me();
    harness.run();
    harness.get_by_label(label).click();
    harness.run();
}

fn undo(harness: &mut Harness<'_, App>) {
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    harness.run();
}

#[test]
fn list_buttons_copy_move_add_and_remove_objects_keeping_references() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("lists");
    let mut harness = open(&fixture.path, "bones");
    let names = |harness: &Harness<'_, App>| pmx(harness).bones.iter().map(|b| b.name.clone()).collect::<Vec<_>>();
    // Тело «тело головы» привязано к кости «голова»: по нему видно, что ссылки следуют за костью.
    let head_body_bone = |harness: &Harness<'_, App>| {
        let p = pmx(harness);
        p.bones[p.rigid_bodies[1].bone as usize].name.clone()
    };

    // Без выбора действовать не над чем.
    assert!(harness.get_by_label("Удалить").accesskit_node().is_disabled());
    click(&mut harness, "голова");

    click(&mut harness, "Копия");
    assert_eq!(names(&harness), ["центр", "голова", "голова+"]);
    assert!(harness.query_by_label("Кость №2").is_some(), "выбор переходит на копию");

    click(&mut harness, "Выше");
    assert_eq!(names(&harness), ["центр", "голова+", "голова"]);
    assert_eq!(head_body_bone(&harness), "голова", "тело по-прежнему на своей кости, хотя её номер изменился");
    assert_eq!(pmx(&harness).bones[2].parent, 0);

    click(&mut harness, "Удалить");
    assert_eq!(names(&harness), ["центр", "голова"]);
    assert_eq!(head_body_bone(&harness), "голова");

    // Новая кость встаёт после выбранной и становится её потомком.
    click(&mut harness, "Добавить");
    assert_eq!(names(&harness), ["центр", "голова", "Новая кость"]);
    assert_eq!(pmx(&harness).bones[2].parent, 1);
    assert!(harness.get_by_label("Ниже").accesskit_node().is_disabled(), "последний в списке ниже не двигается");

    // Четыре действия — четыре шага истории.
    for _ in 0..4 {
        undo(&mut harness);
    }
    assert_eq!(*pmx(&harness), sample_model());
    assert!(!is_dirty(&harness));
}

#[test]
fn removing_a_body_takes_its_joints_and_says_so() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("remove-body");
    let mut harness = open(&fixture.path, "bodies");
    click(&mut harness, "тело головы");
    click(&mut harness, "Удалить");
    assert_eq!(pmx(&harness).rigid_bodies.len(), 1);
    assert!(pmx(&harness).joints.is_empty(), "соединение без тела удалено вместе с ним");
    assert!(harness.query_by_label_contains("оставшихся без тела: 1").is_some(), "о побочном удалении должно быть сказано");

    undo(&mut harness);
    assert_eq!(*pmx(&harness), sample_model());
}

#[test]
fn removing_a_material_removes_its_geometry_from_the_view() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("remove-material");
    let mut harness = open(&fixture.path, "materials");
    harness.get_all_by_label("ткань").last().unwrap().click();
    harness.run();
    let sample = |harness: &mut Harness<'_, App>| {
        let image = harness.render().expect("не удалось нарисовать интерфейс");
        let pixel = image.get_pixel(image.width() * 640 / 1360, image.height() * 400 / 860).0;
        [pixel[0], pixel[1], pixel[2]]
    };
    assert_eq!(sample(&mut harness), [255, 0, 0]);

    click(&mut harness, "Удалить");
    let p = pmx(&harness);
    assert_eq!((p.materials.len(), p.faces.len(), p.vertices.len()), (1, 3, 3), "ушёл материал, его треугольник и его вершина");
    assert_eq!(p.materials[0].name, "кожа");
    let gone = sample(&mut harness);
    assert!(gone.iter().all(|c| (15..60).contains(c)), "на месте удалённого треугольника фон, получено {gone:?}");
    assert!(harness.query_by_label_contains("треугольников: 1").is_some());

    // Отмена возвращает и модель, и картинку.
    undo(&mut harness);
    assert_eq!(*pmx(&harness), sample_model());
    assert_eq!(sample(&mut harness), [255, 0, 0]);

    // Перестановка материалов переносит их грани вместе с ними.
    // После отмены «ткань» снова стоит первой и остаётся выбранной.
    assert!(harness.query_by_label("Материал №0").is_some());
    click(&mut harness, "Ниже");
    let p = pmx(&harness);
    assert_eq!(p.materials.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(), ["кожа", "ткань"]);
    assert_eq!(p.faces, vec![0, 2, 3, 0, 1, 2]);
    assert_eq!(sample(&mut harness), [255, 0, 0], "красный треугольник остался красным");
}

#[test]
fn display_frames_are_edited_and_cleaned() {
    let Some(_gpu) = gpu_slot() else { return };
    // Модель со следами переведённого редактора: лишняя системная рамка и повторы.
    let fixture = Fixture::with("frames", |p| {
        p.display_frames
            .insert(0, DisplayFrame { name: "Корень".into(), name_en: "Root".into(), special: true, items: vec![FrameItem::Bone(0)] });
        p.display_frames.push(DisplayFrame {
            name: "тело".into(),
            name_en: String::new(),
            special: false,
            items: vec![FrameItem::Bone(1), FrameItem::Bone(1), FrameItem::Bone(0)],
        });
    });
    let mut harness = open(&fixture.path, "frames");
    let frames =
        |harness: &Harness<'_, App>| pmx(harness).display_frames.iter().map(|f| (f.name.clone(), f.items.len())).collect::<Vec<_>>();
    assert_eq!(frames(&harness).len(), 4);

    menu(&mut harness, "Пакетно", "Почистить рамки отображения");
    assert_eq!(frames(&harness), [("Root".to_owned(), 1), ("表情".to_owned(), 1), ("тело".to_owned(), 1)]);
    assert!(harness.query_by_label_contains("повторных записей: 3").is_some(), "итог чистки показан в строке состояния");
    let complaints: Vec<_> = mmd_format::pmx::check(pmx(&harness))
        .into_iter()
        .filter(|i| i.code.starts_with("frame.") && i.severity > mmd_format::pmx::Severity::Info)
        .collect();
    assert_eq!(complaints, vec![]);

    // Новая рамка и её состав.
    click(&mut harness, "Добавить");
    assert_eq!(frames(&harness).last().unwrap(), &("Новая рамка".to_owned(), 0));
    pick(&mut harness, "Морф", "0: улыбка");
    pick(&mut harness, "Кость", "0: центр");
    assert_eq!(pmx(&harness).display_frames[3].items, vec![FrameItem::Morph(0), FrameItem::Bone(0)]);
    harness.get_all_by_label("↓").next().unwrap().click();
    harness.run();
    assert_eq!(pmx(&harness).display_frames[3].items, vec![FrameItem::Bone(0), FrameItem::Morph(0)]);
    harness.get_all_by_label("✕").next().unwrap().click();
    harness.run();
    assert_eq!(pmx(&harness).display_frames[3].items, vec![FrameItem::Morph(0)]);
    shot(&mut harness, "frames");

    // Пустые рамки удаляются отдельной командой.
    harness.get_all_by_label("✕").next().unwrap().click();
    harness.run();
    menu(&mut harness, "Пакетно", "Удалить пустые рамки");
    assert_eq!(frames(&harness).len(), 3);
}

#[test]
fn the_texture_table_is_edited_and_trimmed() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("textures", |p| {
        p.textures = vec!["лишняя.png".into(), "ткань.png".into()];
        p.materials[0].texture = 1;
    });
    let mut harness = open(&fixture.path, "textures");

    menu(&mut harness, "Пакетно", "Удалить неиспользуемые текстуры");
    assert_eq!(pmx(&harness).textures, vec!["ткань.png"]);
    assert_eq!(pmx(&harness).materials[0].texture, 0, "материал по-прежнему на своей текстуре");

    click(&mut harness, "ткань.png");
    harness.get_by_role_and_label(Role::TextInput, "Путь").focus();
    harness.run();
    harness.get_by_role_and_label(Role::TextInput, "Путь").type_text("!");
    harness.run();
    assert!(pmx(&harness).textures[0].contains('!'));

    // Удаление текстуры, которой пользуется материал, оставляет его без текстуры.
    click(&mut harness, "Удалить");
    assert!(pmx(&harness).textures.is_empty());
    assert_eq!(pmx(&harness).materials[0].texture, -1);
}

/// Небольшая модель в старом формате PMD.
fn sample_pmd() -> mmd_format::pmd::Pmd {
    use mmd_format::pmd::*;
    let vertex = |x: f32, y: f32| PmdVertex {
        position: [x, y, 0.0],
        normal: [0.0, 0.0, -1.0],
        uv: [0.0, 0.0],
        bones: [0, 1],
        weight: 100,
        no_edge: 0,
    };
    Pmd {
        name: "старая".into(),
        vertices: vec![vertex(-5.0, 0.0), vertex(-5.0, 10.0), vertex(5.0, 10.0)],
        faces: vec![0, 1, 2],
        materials: vec![PmdMaterial {
            diffuse: [0.0; 3],
            alpha: 1.0,
            specular_power: 0.0,
            specular: [0.0; 3],
            ambient: [0.0, 1.0, 0.0],
            toon: 0xFF,
            edge: 0,
            index_count: 3,
            texture: "".into(),
        }],
        bones: vec![
            PmdBone { name: "センター".into(), parent: 0xFFFF, tail: 1, kind: 1, ik_parent: 0, position: [0.0; 3] },
            PmdBone { name: "頭".into(), parent: 0, tail: 0, kind: 0, ik_parent: 0, position: [0.0, 8.0, 0.0] },
        ],
        ..Pmd::default()
    }
}

#[test]
fn a_pmd_model_opens_as_an_unsaved_pmx() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("pmd");
    let pmd_path = fixture.dir.join("старая.pmd");
    let pmd_bytes = sample_pmd().to_bytes();
    fs::write(&pmd_path, &pmd_bytes).unwrap();

    let mut harness = open(&pmd_path, "bones");
    let document = harness.state().document().expect("модель PMD должна открыться");
    assert_eq!(document.path(), None, "файл PMD не становится файлом документа: PMX поверх него писать нельзя");
    assert_eq!(pmx(&harness).bones.iter().map(|b| b.name.as_str()).collect::<Vec<_>>(), ["センター", "頭"]);
    assert_eq!(pmx(&harness).info.name, "старая");
    assert!(harness.query_by_label_contains("открыта из PMD").is_some(), "в строке состояния сказано, откуда модель");
    // Модель видна в 3D-виде: зелёный треугольник.
    let image = harness.render().unwrap();
    let pixel = image.get_pixel(image.width() * 620 / 1360, image.height() * 380 / 860).0;
    assert_eq!([pixel[0], pixel[1], pixel[2]], [0, 255, 0]);

    // Правка и сохранение под новым именем; исходный PMD остаётся как был.
    click(&mut harness, "頭");
    harness.get_by_label("Перемещение").click();
    harness.run();
    let pmx_path = fixture.dir.join("старая.pmx");
    assert!(harness.state_mut().save_as(pmx_path.clone()));
    harness.run();
    assert_eq!(fs::read(&pmd_path).unwrap(), pmd_bytes);
    let saved = Pmx::load(&pmx_path).unwrap();
    assert!(saved.bones[1].flags.contains(BoneFlags::MOVABLE));
    assert_eq!(harness.state().document().unwrap().path(), Some(pmx_path.as_path()));
    assert!(harness.query_by_label_contains("открыта из PMD").is_none(), "после сохранения это обычная модель PMX");
}

#[test]
fn a_motion_is_checked_against_the_open_model() {
    use mmd_format::vmd::{BoneKey, MorphKey, Vmd};
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("motion");
    let key =
        |name: &str| BoneKey { name: name.into(), frame: 90, position: [0.0; 3], rotation: [0.0, 0.0, 0.0, 1.0], interpolation: [20; 64] };
    let motion = Vmd {
        bones: vec![key("центр"), key("голова"), key("хвост")],
        morphs: vec![MorphKey { name: "улыбка".into(), frame: 10, weight: 1.0 }],
        ..Vmd::default()
    };
    let motion_path = fixture.dir.join("танец.vmd");
    fs::write(&motion_path, motion.to_bytes()).unwrap();

    let mut harness = open(&fixture.path, "info");
    harness.state_mut().check_motion(motion_path);
    harness.run();
    assert_eq!(harness.state().last_error(), None);
    assert!(harness.query_by_label_contains("Движение: танец.vmd").is_some());
    assert!(harness.query_by_label_contains("Костей движения нет в модели: 1 из 3").is_some());
    assert!(harness.query_by_label_contains("хвост").is_some(), "недостающая кость названа");
    assert!(harness.query_by_label_contains("Морфов движения нет в модели").is_none(), "морф «улыбка» в модели есть");
    shot(&mut harness, "motion");

    // Файл, который не является движением, даёт понятную ошибку, а не окно с мусором.
    harness.state_mut().check_motion(fixture.path.clone());
    harness.run();
    assert!(harness.state().last_error().is_some_and(|e| e.contains("не VMD")));
}

#[test]
fn a_motion_plays_on_the_model_and_can_be_removed() {
    use mmd_format::vmd::{BoneKey, Vmd};
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("playback");
    // За 30 кадров кость «центр», на которой держится весь квадрат, уезжает далеко вправо.
    let key = |frame: u32, x: f32| BoneKey {
        name: "центр".into(),
        frame,
        position: [x, 0.0, 0.0],
        rotation: [0.0, 0.0, 0.0, 1.0],
        interpolation: [20; 64],
    };
    let motion_path = fixture.dir.join("уход.vmd");
    fs::write(&motion_path, Vmd { bones: vec![key(0, 0.0), key(30, 100.0)], ..Vmd::default() }.to_bytes()).unwrap();

    let mut harness = open(&fixture.path, "info");
    let pixel = |harness: &mut Harness<'_, App>| {
        let p = harness.render().expect("не удалось нарисовать интерфейс").get_pixel(700, 380).0;
        [p[0], p[1], p[2]]
    };
    let red = [255, 0, 0];
    assert_eq!(pixel(&mut harness), red);

    harness.state_mut().load_motion(motion_path);
    harness.run();
    assert_eq!(harness.state().last_error(), None);
    assert_eq!(harness.state().playback_frame(), Some(0.0));
    assert!(harness.query_by_label("Играть").is_some(), "появилась полоса управления воспроизведением");
    assert_eq!(pixel(&mut harness), red, "на нулевом кадре модель на месте");

    // Последний кадр: квадрат уехал, на его месте фон.
    harness.state_mut().set_playback_frame(30.0);
    harness.run();
    let gone = pixel(&mut harness);
    assert!(gone.iter().all(|c| (15..60).contains(c)), "ожидался фон, получено {gone:?}");
    // Сама модель при этом не менялась.
    assert!(!is_dirty(&harness));
    assert_eq!(*pmx(&harness), sample_model());

    // Воспроизведение продвигает кадр само.
    harness.state_mut().set_playback_frame(0.0);
    harness.run();
    harness.get_by_label("Играть").click();
    harness.run_steps(6);
    let frame = harness.state().playback_frame().unwrap();
    assert!(frame > 0.0, "кадр не сдвинулся: {frame}");
    harness.get_by_label("Пауза").click();
    harness.run();
    let paused = harness.state().playback_frame().unwrap();
    harness.run_steps(3);
    assert_eq!(harness.state().playback_frame(), Some(paused), "на паузе кадр стоит");

    // Правка модели во время показа позы не сбрасывает позу.
    harness.state_mut().set_playback_frame(30.0);
    harness.run();
    // На вкладке сведений слово «Материалы» есть и в таблице; вкладка идёт первой.
    harness.get_all_by_label("Материалы").next().unwrap().click();
    harness.run();
    harness.get_all_by_label("ткань").last().unwrap().click();
    harness.run();
    harness.get_by_label("Обе стороны").click();
    harness.run();
    assert!(is_dirty(&harness));
    click(&mut harness, "Сведения");
    let still_gone = pixel(&mut harness);
    assert!(still_gone.iter().all(|c| (15..60).contains(c)), "после правки поза сохранилась, получено {still_gone:?}");
    shot(&mut harness, "playback");

    // «Убрать движение» возвращает исходную позу.
    click(&mut harness, "Убрать движение");
    assert_eq!(harness.state().playback_frame(), None);
    assert_eq!(pixel(&mut harness), red);
    assert!(harness.query_by_label("Играть").is_none());
}

/// Снимок настоящей модели в позе из движения — для проверки глазами.
#[test]
fn real_model_playback_screenshot() {
    use mmd_format::vmd::{BoneKey, Vmd};
    let (Some(shots), Some(model)) = (std::env::var_os("PMX_UI_SHOTS"), std::env::var_os("PMX_UI_MODEL")) else { return };
    let Some(_gpu) = gpu_slot() else { return };
    // Поворот вокруг оси на угол в радианах как кватернион x, y, z, w.
    let turn = |axis: usize, angle: f32| {
        let mut q = [0.0, 0.0, 0.0, (angle * 0.5).cos()];
        q[axis] = (angle * 0.5).sin();
        q
    };
    let key = |name: &str, position: [f32; 3], rotation: [f32; 4]| BoneKey {
        name: name.into(),
        frame: 0,
        position,
        rotation,
        interpolation: [20; 64],
    };
    let still = [0.0; 3];
    let motion = Vmd {
        bones: vec![
            key("上半身", still, turn(0, 0.25)),
            key("頭", still, turn(1, 0.6)),
            key("左腕", still, turn(2, 0.9)),
            key("右腕", still, turn(2, -0.6)),
            key("右ひじ", still, turn(1, 1.2)),
            key("左足ＩＫ", [0.0, 5.0, -3.0], [0.0, 0.0, 0.0, 1.0]),
            key("右足ＩＫ", [-1.5, 0.0, 1.0], [0.0, 0.0, 0.0, 1.0]),
        ],
        ..Vmd::default()
    };
    let path = Path::new(&shots).join("demo.vmd");
    fs::write(&path, motion.to_bytes()).unwrap();
    let mut harness = open(Path::new(&model), "bones");
    harness.state_mut().load_motion(path);
    harness.run();
    assert_eq!(harness.state().last_error(), None);
    shot(&mut harness, "real_playback");
}

/// Протащить мышь с нажатой левой кнопкой от одной точки до другой.
fn drag(harness: &mut Harness<'_, App>, from: eframe::egui::Pos2, to: eframe::egui::Pos2) {
    harness.hover_at(from);
    harness.run();
    harness.drag_at(from);
    harness.run();
    for step in 1..=4 {
        harness.hover_at(from + (to - from) * (step as f32 / 4.0));
        harness.run();
    }
    harness.drop_at(to);
    harness.run();
}

#[test]
fn vertices_are_selected_in_the_view_and_their_weights_edited() {
    use eframe::egui::{pos2, vec2};
    use mmd_format::pmx::Skinning;
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("vertices");
    let mut harness = open(&fixture.path, "vertices");
    assert!(harness.query_by_label("Выбрано вершин: 0 из 4").is_some());
    // Углы квадрата на экране: левый верхний — вершина 1, правый нижний — вершина 3.
    let (top_left, bottom_right) = (at(&harness, [-5.0, 10.0, 0.0]), at(&harness, [5.0, 0.0, 0.0]));

    // Рамка вокруг левого верхнего угла.
    drag(&mut harness, top_left - vec2(40.0, 15.0), top_left + vec2(170.0, 100.0));
    assert_eq!(harness.state().selected_vertices(), vec![1]);
    assert!(harness.query_by_label("Выбрано вершин: 1 из 4").is_some());
    // Выбранная вершина помечена оранжевой точкой.
    let image = harness.render().unwrap();
    let mark = image.get_pixel(top_left.x as u32, top_left.y as u32).0;
    assert!(mark[0] > 200 && (100..200).contains(&mark[1]) && mark[2] < 100, "ожидалась оранжевая метка, получено {mark:?}");
    shot(&mut harness, "vertices");

    // Щелчок выбирает ближайшую вершину взамен прежней; с Shift — добавляет.
    drag(&mut harness, bottom_right, bottom_right);
    assert_eq!(harness.state().selected_vertices(), vec![3]);
    harness.event(eframe::egui::Event::ModifiersChanged(Modifiers::SHIFT));
    harness.run();
    drag(&mut harness, top_left, top_left);
    harness.event(eframe::egui::Event::ModifiersChanged(Modifiers::NONE));
    harness.run();
    assert_eq!(harness.state().selected_vertices(), vec![1, 3]);
    // Щелчок мимо вершин снимает выбор. Середину квадрата занимает манипулятор, щёлкают в стороне.
    drag(&mut harness, pos2(600.0, 620.0), pos2(600.0, 620.0));
    assert!(harness.state().selected_vertices().is_empty());

    // Правка весов: половина квадрата переходит к кости «голова».
    drag(&mut harness, top_left - vec2(40.0, 15.0), pos2(1100.0, 290.0));
    assert_eq!(harness.state().selected_vertices(), vec![1, 2]);
    assert!(harness.get_by_label("Задать вес").accesskit_node().is_disabled(), "без кости задавать вес нечему");
    pick(&mut harness, "Кость", "1: голова");
    harness.get_by_role_and_label(Role::Slider, "Вес").set_value_accesskit(0.25);
    harness.run();
    click(&mut harness, "Задать вес");
    let skinning = |harness: &Harness<'_, App>, i: usize| pmx(harness).vertices[i].skinning;
    assert_eq!(skinning(&harness, 1), Skinning::Bdef2 { bones: [0, 1], weight: 0.75 });
    assert_eq!(skinning(&harness, 2), Skinning::Bdef2 { bones: [0, 1], weight: 0.75 });
    assert_eq!(skinning(&harness, 0), Skinning::Bdef1 { bone: 0 }, "невыбранные вершины не тронуты");

    click(&mut harness, "Прибавить");
    assert_eq!(skinning(&harness, 1), Skinning::Bdef2 { bones: [0, 1], weight: 0.5 });
    click(&mut harness, "Целиком на кость");
    assert_eq!(skinning(&harness, 2), Skinning::Bdef1 { bone: 1 });
    // Три правки — три шага истории.
    undo(&mut harness);
    assert_eq!(skinning(&harness, 2), Skinning::Bdef2 { bones: [0, 1], weight: 0.5 });
    undo(&mut harness);
    undo(&mut harness);
    assert_eq!(*pmx(&harness), sample_model());

    // Выбор по кости и замена кости.
    click(&mut harness, "Целиком на кость");
    drag(&mut harness, pos2(735.0, 460.0), pos2(735.0, 460.0));
    click(&mut harness, "Выбрать вершины кости");
    assert_eq!(harness.state().selected_vertices(), vec![1, 2]);
    pick(&mut harness, "Заменить на", "0: центр");
    click(&mut harness, "Заменить кость");
    assert_eq!(skinning(&harness, 1), Skinning::Bdef1 { bone: 0 });

    // Удаление вершины уносит её треугольник.
    drag(&mut harness, top_left, top_left);
    assert_eq!(harness.state().selected_vertices(), vec![1]);
    click(&mut harness, "Удалить вершины");
    let p = pmx(&harness);
    assert_eq!((p.vertices.len(), p.faces.len()), (3, 3));
    assert_eq!(p.materials.iter().map(|m| m.index_count).collect::<Vec<_>>(), [0, 3]);
    assert!(harness.query_by_label_contains("треугольников: 1").is_some());
    assert!(harness.state().selected_vertices().is_empty(), "после удаления выбор сброшен");
    undo(&mut harness);
    assert_eq!(pmx(&harness).vertices.len(), 4);
}

/// Снимок весов кости на настоящей модели — для проверки глазами.
#[test]
fn real_model_weights_screenshot() {
    let (Some(_), Some(model)) = (std::env::var_os("PMX_UI_SHOTS"), std::env::var_os("PMX_UI_MODEL")) else { return };
    let Some(_gpu) = gpu_slot() else { return };
    let mut harness = open(Path::new(&model), "vertices");
    let bone = pmx(&harness).bones.iter().position(|b| b.name == "上半身2").expect("кость 上半身2");
    // Костей сотни, поэтому нужная ищется через поле поиска в списке.
    harness.get_by_role_and_label(Role::ComboBox, "Кость").click();
    harness.run();
    harness.get_all_by_role(Role::TextInput).last().unwrap().focus();
    harness.run();
    harness.get_all_by_role(Role::TextInput).last().unwrap().type_text(&bone.to_string());
    harness.run();
    harness.get_all_by_label(format!("{bone}: 上半身2").as_str()).last().expect("кость в списке").click();
    harness.run();
    click(&mut harness, "Выбрать вершины кости");
    shot(&mut harness, "real_weights");
}

/// Где точка модели находится в окне.
fn at(harness: &Harness<'_, App>, point: [f32; 3]) -> eframe::egui::Pos2 {
    harness.state().screen_point(point).expect("точка должна быть видна в 3D-виде")
}

fn near(a: [f32; 3], b: [f32; 3], tolerance: f32) -> bool {
    a.iter().zip(b).all(|(a, b)| (a - b).abs() <= tolerance)
}

#[test]
fn a_bone_is_picked_in_the_view_and_moved_and_turned_with_the_gizmo() {
    use eframe::egui::vec2;
    use pmx_doc::ops::List;
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("gizmo-bones");
    let mut harness = open(&fixture.path, "bones");
    assert_eq!(harness.state().selected(List::Bones), None);

    // Щелчок по кости в 3D-виде выбирает её, щелчок по пустому месту снимает выбор, а с Ctrl — нет.
    let head = at(&harness, [0.0, 8.0, 0.0]);
    drag(&mut harness, head, head);
    assert_eq!(harness.state().selected(List::Bones), Some(1));
    assert!(harness.query_by_role_and_label(Role::TextInput, "Имя").is_some(), "свойства выбранной кости открыты");
    let aside = at(&harness, [4.0, 4.0, 0.0]);
    drag_with(&mut harness, Modifiers::COMMAND, aside, aside);
    assert_eq!(harness.state().selected(List::Bones), Some(1));
    drag(&mut harness, aside, aside);
    assert_eq!(harness.state().selected(List::Bones), None);
    drag(&mut harness, head, head);
    assert_eq!(harness.state().selected(List::Bones), Some(1));
    harness.key_press(Key::Escape);
    harness.run();
    assert_eq!(harness.state().selected(List::Bones), None);
    drag(&mut harness, head, head);
    assert!(!is_dirty(&harness), "выбор модель не меняет");

    // Стрелка X: кость едет вправо ровно за мышью и никуда больше.
    let head = at(&harness, [0.0, 8.0, 0.0]);
    let image = harness.render().unwrap();
    let arrow = image.get_pixel((head.x + 40.0) as u32, head.y as u32).0;
    assert!(arrow[0] > 200 && arrow[1] < 130 && arrow[2] < 130, "ожидалась красная стрелка X, получено {arrow:?}");
    drag(&mut harness, head + vec2(50.0, 0.0), head + vec2(110.0, 9.0));
    let moved = pmx(&harness).bones[1].position;
    assert!(moved[0] > 0.5 && moved[1] == 8.0 && moved[2] == 0.0, "{moved:?}");
    assert!((at(&harness, moved).x - (head.x + 60.0)).abs() < 1.5, "кость должна уехать на те же 60 точек, что и мышь");
    assert_eq!(pmx(&harness).bones[0], sample_model().bones[0], "без «С потомками» остальные кости стоят");
    assert_eq!(harness.state().document().unwrap().undo_label(), Some("Переместить кость"));
    shot(&mut harness, "gizmo_bone");
    // Всё перетаскивание — один шаг истории.
    undo(&mut harness);
    assert_eq!(*pmx(&harness), sample_model());

    // Корневая кость с потомками поворачивается на четверть оборота вокруг Z.
    let root = at(&harness, [0.0, 0.0, 0.0]);
    drag(&mut harness, root, root);
    assert_eq!(harness.state().selected(List::Bones), Some(0));
    click(&mut harness, "С потомками");
    harness.key_press(Key::E);
    harness.run();
    let root = at(&harness, [0.0, 0.0, 0.0]);
    let diagonal = 80.0 * std::f32::consts::FRAC_1_SQRT_2;
    drag(&mut harness, root + vec2(diagonal, -diagonal), root + vec2(-diagonal, -diagonal));
    let bones = &pmx(&harness).bones;
    assert!(near(bones[0].position, [0.0, 0.0, 0.0], 1e-4), "сама кость стоит на оси поворота");
    assert!(near(bones[0].tail_offset, [-5.0, 0.0, 0.0], 0.15), "хвост повернулся: {:?}", bones[0].tail_offset);
    assert!(near(bones[1].position, [-8.0, 0.0, 0.0], 0.25), "потомок повернулся вокруг кости: {:?}", bones[1].position);
    assert_eq!(harness.state().document().unwrap().undo_label(), Some("Повернуть кость"));
    undo(&mut harness);
    assert_eq!(*pmx(&harness), sample_model());

    // Вместе с потомками кость и двигается.
    click(&mut harness, "Двигать");
    let root = at(&harness, [0.0, 0.0, 0.0]);
    drag(&mut harness, root + vec2(0.0, -40.0), root + vec2(0.0, -100.0));
    let bones = &pmx(&harness).bones;
    let lift = bones[0].position[1];
    assert!(lift > 0.5 && near(bones[1].position, [0.0, 8.0 + lift, 0.0], 1e-4), "{:?} и {:?}", bones[0].position, bones[1].position);
}

#[test]
fn bodies_and_joints_are_picked_and_edited_in_the_view() {
    use eframe::egui::vec2;
    use pmx_doc::ops::List;
    let Some(_gpu) = gpu_slot() else { return };
    // В голове стоит второй шар поменьше: тела друг в друге перебираются повторным щелчком.
    let twin = |p: &mut Pmx| {
        p.rigid_bodies.push(RigidBody { name: "двойник".into(), size: [1.0, 0.0, 0.0], ..p.rigid_bodies[1].clone() });
    };
    let fixture = Fixture::with("gizmo-bodies", twin);
    let original = {
        let mut p = sample_model();
        twin(&mut p);
        p
    };
    let mut harness = open(&fixture.path, "bodies");

    let inside = at(&harness, [0.5, 8.0, 0.0]);
    drag(&mut harness, inside, inside);
    assert_eq!(harness.state().selected(List::Bodies), Some(1), "первым берётся тело, до которого луч доходит раньше");
    // Средняя метка манипулятора стоит в центре шара, поэтому щёлкают в стороне от неё.
    let inside = at(&harness, [0.5, 8.5, 0.0]);
    drag(&mut harness, inside, inside);
    assert_eq!(harness.state().selected(List::Bodies), Some(2), "повторный щелчок берёт следующее тело на луче");
    drag(&mut harness, inside, inside);
    assert_eq!(harness.state().selected(List::Bodies), Some(1));
    let corner = at(&harness, [1.6, 2.6, 0.0]);
    drag(&mut harness, corner, corner);
    assert_eq!(harness.state().selected(List::Bodies), Some(0), "коробка берётся и за угол, далеко от центра");

    // Растягивание вдоль X меняет размер коробки, а не её положение.
    click(&mut harness, "Растягивать");
    let centre = at(&harness, [0.0, 2.0, 0.0]);
    drag(&mut harness, centre + vec2(80.0, 0.0), centre + vec2(160.0, 0.0));
    let body = &pmx(&harness).rigid_bodies[0];
    assert!(near(body.size, [4.0, 1.0, 1.0], 0.1), "ширина удвоилась: {:?}", body.size);
    assert_eq!(body.position, [0.0, 2.0, 0.0]);
    assert_eq!(harness.state().document().unwrap().undo_label(), Some("Изменить размер тела"));

    // Поворот вокруг Z на четверть оборота.
    click(&mut harness, "Вращать");
    let diagonal = 80.0 * std::f32::consts::FRAC_1_SQRT_2;
    drag(&mut harness, centre + vec2(diagonal, -diagonal), centre + vec2(-diagonal, -diagonal));
    let turned = pmx(&harness).rigid_bodies[0].rotation;
    assert!(near(turned, [0.0, 0.0, std::f32::consts::FRAC_PI_2], 0.05), "{turned:?}");
    shot(&mut harness, "gizmo_body");
    undo(&mut harness);
    undo(&mut harness);
    assert_eq!(*pmx(&harness), original);

    // Соединение: выбор щелчком и свободное движение за среднюю метку.
    click(&mut harness, "Соединения");
    assert!(harness.query_by_label("Растягивать").is_none(), "у соединения нет размера");
    let joint = at(&harness, [0.0, 6.0, 0.0]);
    drag(&mut harness, joint, joint);
    assert_eq!(harness.state().selected(List::Joints), Some(0));
    // Режим остался с вкладки тел — вращение; у него средней метки нет.
    click(&mut harness, "Двигать");
    let joint = at(&harness, [0.0, 6.0, 0.0]);
    drag(&mut harness, joint, joint + vec2(30.0, -20.0));
    let moved = pmx(&harness).joints[0].position;
    assert!(moved[0] > 0.2 && moved[1] > 6.2 && moved[2].abs() < 1e-3, "{moved:?}");
    assert!((at(&harness, moved) - (joint + vec2(30.0, -20.0))).length() < 1.5, "соединение осталось под мышью");
    assert_eq!(harness.state().document().unwrap().undo_label(), Some("Переместить соединение"));
}

#[test]
fn selected_vertices_are_moved_with_the_gizmo_without_losing_the_selection() {
    use eframe::egui::vec2;
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("gizmo-vertices");
    let mut harness = open(&fixture.path, "vertices");
    // Верхняя сторона квадрата: вершины 1 и 2.
    let (from, to) = (at(&harness, [-6.0, 10.8, 0.0]), at(&harness, [6.0, 8.0, 0.0]));
    drag(&mut harness, from, to);
    assert_eq!(harness.state().selected_vertices(), vec![1, 2]);

    // Манипулятор стоит посередине выбранного. Щелчок по его рукоятке выбор не трогает.
    let middle = at(&harness, [0.0, 10.0, 0.0]);
    drag(&mut harness, middle + vec2(0.0, -50.0), middle + vec2(0.0, -50.0));
    assert_eq!(harness.state().selected_vertices(), vec![1, 2]);
    assert!(!is_dirty(&harness));

    // Стрелка Y: выбранные вершины поднимаются, рамка выбора при этом не тянется.
    drag(&mut harness, middle + vec2(0.0, -50.0), middle + vec2(0.0, -110.0));
    let p = pmx(&harness);
    let lift = p.vertices[1].position[1] - 10.0;
    assert!(lift > 0.5, "вершины поднялись: {:?}", p.vertices[1].position);
    assert!(near(p.vertices[1].position, [-5.0, 10.0 + lift, 0.0], 1e-4) && near(p.vertices[2].position, [5.0, 10.0 + lift, 0.0], 1e-4));
    assert_eq!(p.vertices[0], sample_model().vertices[0], "невыбранные вершины стоят");
    assert_eq!(harness.state().selected_vertices(), vec![1, 2]);
    assert!((at(&harness, [0.0, 10.0 + lift, 0.0]).y - (middle.y - 60.0)).abs() < 1.5);

    // Растягивание вдоль X от середины: вершины расходятся в стороны.
    harness.key_press(Key::R);
    harness.run();
    let middle = at(&harness, [0.0, 10.0 + lift, 0.0]);
    drag(&mut harness, middle + vec2(80.0, 0.0), middle + vec2(120.0, 0.0));
    let p = pmx(&harness);
    assert!(near(p.vertices[1].position, [-7.5, 10.0 + lift, 0.0], 0.1), "{:?}", p.vertices[1].position);
    assert!(near(p.vertices[2].position, [7.5, 10.0 + lift, 0.0], 0.1));
    assert_eq!(p.vertices[1].normal, [0.0, 0.0, -1.0], "нормаль, перпендикулярная растяжению, не меняется");
    shot(&mut harness, "gizmo_vertices");
    undo(&mut harness);
    undo(&mut harness);
    assert_eq!(*pmx(&harness), sample_model());
}

/// Снимок манипулятора на настоящей модели — для проверки глазами.
#[test]
fn real_model_gizmo_screenshot() {
    use pmx_doc::ops::List;
    let (Some(_), Some(model)) = (std::env::var_os("PMX_UI_SHOTS"), std::env::var_os("PMX_UI_MODEL")) else { return };
    let Some(_gpu) = gpu_slot() else { return };
    let mut harness = open(Path::new(&model), "bones");
    let bone = pmx(&harness).bones.iter().position(|b| b.name == "右ひじ").expect("кость 右ひじ");
    let place = at(&harness, pmx(&harness).bones[bone].position);
    drag(&mut harness, place, place);
    assert!(harness.state().selected(List::Bones).is_some(), "щелчок по кости в 3D-виде должен что-то выбрать");
    harness.key_press(Key::E);
    harness.run();
    shot(&mut harness, "real_gizmo");
}

#[test]
fn while_a_motion_is_loaded_bones_are_picked_where_they_are_shown_and_nothing_is_dragged() {
    use eframe::egui::vec2;
    use mmd_format::vmd::{BoneKey, Vmd};
    use pmx_doc::ops::List;
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("gizmo-posed");
    // Движение сдвигает кость «голова» на три единицы вправо.
    let key =
        BoneKey {
            name: "голова".into(), frame: 0, position: [3.0, 0.0, 0.0], rotation: [0.0, 0.0, 0.0, 1.0], interpolation: [20; 64]
        };
    let motion_path = fixture.dir.join("сдвиг.vmd");
    fs::write(&motion_path, Vmd { bones: vec![key], ..Vmd::default() }.to_bytes()).unwrap();
    let mut harness = open(&fixture.path, "bones");
    // Физика вернула бы голову на привязь: здесь проверяется показ самого движения.
    harness.state_mut().set_physics(false);
    harness.state_mut().load_motion(motion_path);
    harness.run();
    assert!(harness.query_by_label("В режиме позы и при загруженном движении модель здесь не правится").is_some());
    assert!(harness.query_by_label("Двигать").is_none());

    // На прежнем месте кости уже нет: она выбирается там, где показана.
    let rest = at(&harness, [0.0, 8.0, 0.0]);
    drag(&mut harness, rest, rest);
    assert_eq!(harness.state().selected(List::Bones), None);
    let shown = at(&harness, [3.0, 8.0, 0.0]);
    drag(&mut harness, shown, shown);
    assert_eq!(harness.state().selected(List::Bones), Some(1));
    // Перетаскивание от выбранной кости модель не меняет.
    let shown = at(&harness, [3.0, 8.0, 0.0]);
    drag(&mut harness, shown + vec2(40.0, 0.0), shown + vec2(100.0, 0.0));
    assert_eq!(*pmx(&harness), sample_model());

    // Без движения манипулятор возвращается.
    harness.state_mut().clear_motion();
    harness.run();
    assert!(harness.query_by_label("Двигать").is_some());
}

#[test]
fn a_vertex_morph_is_edited_in_the_view_and_previewed_with_the_slider() {
    use eframe::egui::vec2;
    use mmd_format::pmx::VertexOffset;
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("morph-edit");
    let mut harness = open(&fixture.path, "morphs");
    click(&mut harness, "улыбка");
    let rows = |harness: &Harness<'_, App>| match &pmx(harness).morphs[0].offsets {
        MorphOffsets::Vertex(rows) => rows.clone(),
        other => panic!("морф перестал быть вершинным: {other:?}"),
    };
    let is_red = |harness: &mut Harness<'_, App>, point: [f32; 3]| {
        let place = at(harness, point);
        let p = harness.render().unwrap().get_pixel(place.x as u32, place.y as u32).0;
        p[0] > 200 && p[1] < 60 && p[2] < 60
    };

    // В режиме правки вершины выбираются рамкой, как на вкладке вершин.
    click(&mut harness, "Править в 3D");
    let (from, to) = (at(&harness, [-5.3, 10.6, 0.0]), at(&harness, [5.3, 9.4, 0.0]));
    drag(&mut harness, from, to);
    assert_eq!(harness.state().selected_vertices(), vec![1, 2]);

    // Стрелка Y поднимает верхнюю сторону квадрата: сдвиг попадает в морф, вершины стоят.
    let middle = at(&harness, [0.0, 10.0, 0.0]);
    drag(&mut harness, middle + vec2(0.0, -30.0), middle + vec2(0.0, -70.0));
    let lift = rows(&harness).first().map_or(0.0, |r| r.offset[1]);
    assert!(lift > 0.3, "{:?}", rows(&harness));
    assert_eq!(
        rows(&harness),
        vec![VertexOffset { vertex: 1, offset: [0.0, lift, 0.0] }, VertexOffset { vertex: 2, offset: [0.0, lift, 0.0] }]
    );
    assert_eq!(pmx(&harness).vertices, sample_model().vertices);
    assert_eq!(harness.state().document().unwrap().undo_label(), Some("Изменить морф"));
    // Модель показана с морфом в полную силу: над прежним верхом квадрата теперь его грань.
    let raised = [2.0, 10.0 + lift * 0.5, 0.0];
    assert!(is_red(&mut harness, raised));
    assert!(harness.query_by_label("Строк").is_some());
    shot(&mut harness, "morph_edit");

    // Без правки морф показывает ползунок; в модель он ничего не записывает.
    click(&mut harness, "Править в 3D");
    assert!(!is_red(&mut harness, raised), "без предпросмотра модель в исходном виде");
    let before = pmx(&harness).clone();
    harness.get_by_role_and_label(Role::Slider, "Сила").set_value_accesskit(1.0);
    harness.run();
    assert_eq!(harness.state().morph_weight(0), 1.0);
    assert!(is_red(&mut harness, raised));
    harness.get_by_role_and_label(Role::Slider, "Сила").set_value_accesskit(0.5);
    harness.run();
    assert!(
        is_red(&mut harness, [2.0, 10.0 + lift * 0.25, 0.0]) && !is_red(&mut harness, [2.0, 10.0 + lift * 0.75, 0.0]),
        "половина силы — половина сдвига"
    );
    assert_eq!(*pmx(&harness), before);

    // На других вкладках модель показана как в файле; по возвращении ползунок на месте.
    click(&mut harness, "Кости");
    assert!(!is_red(&mut harness, [2.0, 10.0 + lift * 0.25, 0.0]));
    click(&mut harness, "Морфы");
    assert!(is_red(&mut harness, [2.0, 10.0 + lift * 0.25, 0.0]));
    click(&mut harness, "Сбросить все");
    assert_eq!(harness.state().morph_weight(0), 0.0);
    assert!(!is_red(&mut harness, [2.0, 10.0 + lift * 0.25, 0.0]));

    // Вершины морфа выбираются кнопкой и убираются из него.
    drag(&mut harness, to + vec2(0.0, 200.0), to + vec2(0.0, 200.0));
    click(&mut harness, "Выбрать вершины морфа");
    assert_eq!(harness.state().selected_vertices(), vec![1, 2]);
    click(&mut harness, "Убрать выбранные из морфа");
    assert!(rows(&harness).is_empty());
    undo(&mut harness);
    undo(&mut harness);
    assert_eq!(*pmx(&harness), sample_model());
}

#[test]
fn morph_rows_of_every_kind_are_edited_in_the_panel() {
    use mmd_format::pmx::{GroupOffset, MaterialOp};
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("morph-rows");
    let mut harness = open(&fixture.path, "morphs");
    click(&mut harness, "улыбка");
    let offsets = |harness: &Harness<'_, App>| pmx(harness).morphs[0].offsets.clone();

    // Пустой морф становится любым видом. Костный: строка со ссылкой на кость.
    pick(&mut harness, "Вид", "костный");
    click(&mut harness, "Добавить строку");
    pick(&mut harness, "Кость", "1: голова");
    let MorphOffsets::Bone(rows) = offsets(&harness) else { panic!("{:?}", offsets(&harness)) };
    assert_eq!((rows.len(), rows[0].bone, rows[0].rotation), (1, 1, [0.0, 0.0, 0.0, 1.0]));
    click(&mut harness, "Убрать строку");
    assert_eq!(offsets(&harness), MorphOffsets::Bone(Vec::new()));

    // Групповой: непустой морф не превращается в вид, где его строки пропали бы, но становится флипом.
    pick(&mut harness, "Вид", "групповой");
    click(&mut harness, "Добавить строку");
    pick(&mut harness, "Морф", "0: улыбка");
    let group = vec![GroupOffset { morph: 0, ratio: 1.0 }];
    assert_eq!(offsets(&harness), MorphOffsets::Group(group.clone()));
    pick(&mut harness, "Вид", "вершинный");
    assert_eq!(offsets(&harness), MorphOffsets::Group(group.clone()));
    assert!(harness.query_by_label_contains("Вид не изменён").is_some());
    pick(&mut harness, "Вид", "флип (PMX 2.1)");
    assert_eq!(offsets(&harness), MorphOffsets::Flip(group));
    click(&mut harness, "Очистить морф");
    assert!(offsets(&harness).is_empty());

    // Материальный: новая строка ничего не меняет, пока её не заполнят.
    pick(&mut harness, "Вид", "материальный");
    click(&mut harness, "Добавить строку");
    pick(&mut harness, "Материал", "1: кожа");
    pick(&mut harness, "Действие", "сложение");
    let MorphOffsets::Material(rows) = offsets(&harness) else { panic!("{:?}", offsets(&harness)) };
    assert_eq!((rows[0].material, rows[0].op, rows[0].diffuse), (1, MaterialOp::Add, [1.0; 4]));
    click(&mut harness, "Очистить морф");

    // UV и импульсный.
    pick(&mut harness, "Вид", "доп. UV 2");
    click(&mut harness, "Добавить строку");
    assert!(matches!(offsets(&harness), MorphOffsets::Uv { channel: 2, offsets } if offsets.len() == 1));
    click(&mut harness, "Очистить морф");
    pick(&mut harness, "Вид", "импульсный (PMX 2.1)");
    click(&mut harness, "Добавить строку");
    pick(&mut harness, "Тело", "1: тело головы");
    click(&mut harness, "В осях тела");
    let MorphOffsets::Impulse(rows) = offsets(&harness) else { panic!("{:?}", offsets(&harness)) };
    assert_eq!((rows[0].rigid_body, rows[0].local), (1, true));
    shot(&mut harness, "morph_rows");

    // Каждая правка — шаг истории: отмена доводит до исходной модели.
    for _ in 0..40 {
        undo(&mut harness);
    }
    assert_eq!(*pmx(&harness), sample_model());
}

/// Снимки морфа на настоящей модели — для проверки глазами.
#[test]
fn real_model_morph_screenshot() {
    use pmx_doc::ops::List;
    let (Some(_), Some(model)) = (std::env::var_os("PMX_UI_SHOTS"), std::env::var_os("PMX_UI_MODEL")) else { return };
    let Some(_gpu) = gpu_slot() else { return };
    let mut harness = open(Path::new(&model), "morphs");
    // Вершинный морф, который двигает больше всего вершин.
    let size = |m: &Morph| if let MorphOffsets::Vertex(rows) = &m.offsets { rows.len() } else { 0 };
    let morph = (0..pmx(&harness).morphs.len()).max_by_key(|&i| size(&pmx(&harness).morphs[i])).expect("в модели есть морфы");
    harness.state_mut().select(List::Morphs, Some(morph));
    harness.state_mut().set_morph_weight(morph, 1.0);
    harness.run();
    shot(&mut harness, "real_morph");
    click(&mut harness, "Править в 3D");
    click(&mut harness, "Выбрать вершины морфа");
    shot(&mut harness, "real_morph_edit");
}

#[test]
fn faces_are_picked_in_the_view_cleaned_and_moved_to_a_new_material() {
    use eframe::egui::vec2;
    let Some(_gpu) = gpu_slot() else { return };
    // Один материал на оба треугольника квадрата плюс мусор: грань с повторной
    // вершиной и повтор первой грани с обратным обходом.
    let fixture = Fixture::with("faces", |p| {
        p.materials.truncate(1);
        p.materials[0].index_count = 12;
        p.faces = vec![0, 1, 2, 0, 2, 3, 0, 0, 1, 2, 1, 0];
    });
    let mut harness = open(&fixture.path, "faces");
    assert!(harness.query_by_label("Выбрано граней: 0 из 4").is_some());

    click(&mut harness, "Удалить вырожденные грани");
    assert_eq!(pmx(&harness).faces.len(), 9);
    assert!(harness.query_by_label("Удалено вырожденных граней: 1").is_some());
    click(&mut harness, "Удалить повторные грани");
    assert_eq!(pmx(&harness).faces, [0, 1, 2, 0, 2, 3]);
    assert_eq!(pmx(&harness).materials[0].index_count, 6);

    // Щелчок берёт грань под курсором: выбираются три её вершины.
    let upper = at(&harness, [-3.0, 7.0, 0.0]);
    drag(&mut harness, upper, upper);
    assert_eq!(harness.state().selected_vertices(), vec![0, 1, 2]);
    assert!(harness.query_by_label("Выбрано граней: 1 из 2").is_some());
    shot(&mut harness, "faces");

    // Развёрнутая грань обращена от камеры и перестаёт рисоваться.
    let is_red = |harness: &mut Harness<'_, App>, point: [f32; 3]| {
        let place = at(harness, point);
        let p = harness.render().unwrap().get_pixel(place.x as u32, place.y as u32).0;
        p[0] > 200 && p[1] < 60 && p[2] < 60
    };
    assert!(is_red(&mut harness, [-3.0, 8.0, 0.0]));
    click(&mut harness, "Развернуть грани");
    assert_eq!(pmx(&harness).faces, [0, 2, 1, 0, 2, 3]);
    assert!(!is_red(&mut harness, [-3.0, 8.0, 0.0]));
    undo(&mut harness);
    assert!(is_red(&mut harness, [-3.0, 8.0, 0.0]));

    // Выбранная грань уходит в копию материала.
    click(&mut harness, "В новый материал");
    let names: Vec<&str> = pmx(&harness).materials.iter().map(|m| m.name.as_str()).collect();
    assert_eq!(names, ["ткань", "ткань+"]);
    assert_eq!(pmx(&harness).materials.iter().map(|m| m.index_count).collect::<Vec<_>>(), [3, 3]);
    assert_eq!(pmx(&harness).faces, [0, 2, 3, 0, 1, 2]);

    // Shift добавляет вторую грань; строка материала выбирает его грани.
    let lower = at(&harness, [3.0, 3.0, 0.0]);
    harness.event(eframe::egui::Event::ModifiersChanged(Modifiers::SHIFT));
    harness.run();
    drag(&mut harness, lower, lower);
    harness.event(eframe::egui::Event::ModifiersChanged(Modifiers::NONE));
    harness.run();
    assert_eq!(harness.state().selected_vertices(), vec![0, 1, 2, 3]);
    assert!(harness.query_by_label("Выбрано граней: 2 из 2").is_some());
    harness.get_all_by_label("ткань+").last().unwrap().click();
    harness.run();
    assert_eq!(harness.state().selected_vertices(), vec![0, 1, 2]);

    // Удаление граней оставляет вершины; оставшиеся без граней находятся и удаляются отдельно.
    click(&mut harness, "Удалить грани");
    assert_eq!((pmx(&harness).faces.clone(), pmx(&harness).vertices.len()), (vec![0, 2, 3], 4));
    click(&mut harness, "Выбрать вершины без граней");
    assert_eq!(harness.state().selected_vertices(), vec![1]);
    click(&mut harness, "Удалить вершины без граней");
    assert_eq!((pmx(&harness).faces.clone(), pmx(&harness).vertices.len()), (vec![0, 1, 2], 3));

    // Выбранную грань двигает манипулятор.
    let lower = at(&harness, [3.0, 3.0, 0.0]);
    drag(&mut harness, lower, lower);
    assert_eq!(harness.state().selected_vertices(), vec![0, 1, 2]);
    let middle = at(&harness, [0.0, 5.0, 0.0]);
    drag(&mut harness, middle + vec2(50.0, 0.0), middle + vec2(110.0, 0.0));
    let moved = pmx(&harness).vertices[0].position;
    assert!(moved[0] > -4.6 && moved[1] == 0.0, "{moved:?}");
    assert_eq!(harness.state().document().unwrap().undo_label(), Some("Переместить вершины"));
}

#[test]
fn vertices_are_welded_mirrored_and_get_their_normals_rebuilt() {
    let Some(_gpu) = gpu_slot() else { return };
    // Вторая грань держится на собственной копии вершины 2, а нормали смотрят вверх.
    let fixture = Fixture::with("mesh", |p| {
        let copy = p.vertices[2].clone();
        p.vertices.push(copy);
        p.faces = vec![0, 1, 2, 0, 4, 3];
        for v in &mut p.vertices {
            v.normal = [0.0, 1.0, 0.0];
        }
    });
    let mut harness = open(&fixture.path, "vertices");
    let original = pmx(&harness).clone();

    click(&mut harness, "Выбрать все");
    click(&mut harness, "Слить ближние");
    assert_eq!((pmx(&harness).vertices.len(), pmx(&harness).faces.clone()), (4, vec![0, 1, 2, 0, 2, 3]));
    assert!(harness.query_by_label("Слито вершин: 1, пропало треугольников: 0").is_some());
    assert!(harness.state().selected_vertices().is_empty(), "номера вершин сменились: выбор сброшен");

    click(&mut harness, "Выбрать все");
    click(&mut harness, "Пересчитать нормали");
    assert!(pmx(&harness).vertices.iter().all(|v| v.normal == [0.0, 0.0, -1.0]), "квадрат обращён к камере");
    click(&mut harness, "Развернуть нормали");
    assert!(pmx(&harness).vertices.iter().all(|v| v.normal == [0.0, 0.0, 1.0]));
    undo(&mut harness);

    // Зеркальная копия: вершины и грани удваиваются, выбранной остаётся копия.
    click(&mut harness, "Зеркальная копия");
    let p = pmx(&harness);
    assert_eq!((p.vertices.len(), p.faces.len()), (8, 12));
    assert_eq!(p.vertices[4].position, [5.0, 0.0, 0.0], "копия вершины (−5, 0) стоит по другую сторону");
    assert_eq!(p.materials.iter().map(|m| m.index_count).collect::<Vec<_>>(), [6, 6]);
    assert_eq!(harness.state().selected_vertices(), vec![4, 5, 6, 7]);
    assert!(harness.query_by_label("Скопировано вершин: 4, граней: 2").is_some());
    shot(&mut harness, "mesh");

    for _ in 0..3 {
        undo(&mut harness);
    }
    assert_eq!(*pmx(&harness), original);
}

/// Снимок вкладки граней на настоящей модели — для проверки глазами.
#[test]
fn real_model_faces_screenshot() {
    let (Some(_), Some(model)) = (std::env::var_os("PMX_UI_SHOTS"), std::env::var_os("PMX_UI_MODEL")) else { return };
    let Some(_gpu) = gpu_slot() else { return };
    let mut harness = open(Path::new(&model), "faces");
    // Рамка вокруг головы: выбираются вершины, а с ними и грани между ними.
    let head = pmx(&harness).bones.iter().find(|b| b.name == "頭").expect("кость 頭").position;
    let (from, to) = (at(&harness, [head[0] - 1.5, head[1] + 2.5, head[2]]), at(&harness, [head[0] + 1.5, head[1] - 0.5, head[2]]));
    drag(&mut harness, from, to);
    assert!(!harness.state().selected_vertices().is_empty());
    shot(&mut harness, "real_faces");
}

/// Выбрать пункт главного меню.
fn menu(harness: &mut Harness<'_, App>, title: &str, item: &str) {
    // Строка меню стоит в окне первой: подпись с тем же текстом ниже — не меню.
    harness.get_all_by_label(title).next().unwrap_or_else(|| panic!("нет меню «{title}»")).click();
    harness.run();
    harness.get_by_label(item).click();
    harness.run();
}

#[test]
fn batch_commands_tidy_the_whole_model_from_the_menu() {
    use mmd_format::pmx::{Skinning, VertexOffset};
    let Some(_gpu) = gpu_slot() else { return };
    // Модель с типичным мусором: одноимённые кости и морфы, потомок раньше родителя,
    // привязка к несуществующей кости, нулевая нормаль, материал-близнец.
    let fixture = Fixture::with("batch", |p| {
        p.bones.push(Bone { name: "голова".into(), parent: 0, ..Bone::default() });
        p.bones.push(Bone { name: "ранний".into(), parent: 4, ..Bone::default() });
        p.bones.push(Bone { name: "поздний".into(), parent: 0, ..Bone::default() });
        p.vertices[0].skinning = Skinning::Bdef1 { bone: 9 };
        p.vertices[1].normal = [0.0; 3];
        p.vertices[3].skinning = Skinning::Bdef1 { bone: 2 };
        let twin = Material { name: "ткань, копия".into(), index_count: 0, ..p.materials[0].clone() };
        p.materials.push(twin);
        let offsets = MorphOffsets::Vertex(vec![VertexOffset { vertex: 2, offset: [0.0, 1.0, 0.0] }]);
        p.morphs.push(Morph { name: "улыбка".into(), name_en: String::new(), panel: MorphPanel::Mouth, offsets });
    });
    let mut harness = open(&fixture.path, "info");
    let original = pmx(&harness).clone();
    let bone_names = |harness: &Harness<'_, App>| pmx(harness).bones.iter().map(|b| b.name.clone()).collect::<Vec<_>>();
    let said = |harness: &Harness<'_, App>, text: &str| harness.query_by_label(text).is_some();

    menu(&mut harness, "Пакетно", "Вершины: исправить ссылки на кости");
    assert!(said(&harness, "Исправлено вершин: 1, из SDEF в BDEF2 переведено: 0"));
    assert_eq!(pmx(&harness).vertices[0].skinning, Skinning::Bdef1 { bone: 0 });
    menu(&mut harness, "Пакетно", "Вершины: исправить нормали");
    assert!(said(&harness, "Исправлено нормалей: 1"));
    assert_eq!(pmx(&harness).vertices[1].normal, [0.0, 0.0, -1.0], "нормаль взята с грани");

    menu(&mut harness, "Пакетно", "Кости: объединить одноимённые");
    assert!(said(&harness, "Объединено костей: 1"));
    assert_eq!(bone_names(&harness), ["центр", "голова", "ранний", "поздний"]);
    assert_eq!(pmx(&harness).vertices[3].skinning, Skinning::Bdef1 { bone: 1 }, "вершина дубля перешла на оставшуюся кость");
    menu(&mut harness, "Пакетно", "Кости: упорядочить по зависимостям");
    assert!(said(&harness, "Костей сменило место: 2"));
    assert_eq!(bone_names(&harness), ["центр", "голова", "поздний", "ранний"]);
    assert_eq!(pmx(&harness).bones[3].parent, 2);

    menu(&mut harness, "Пакетно", "Кости: добавить «全ての親»");
    assert_eq!(bone_names(&harness)[..2], ["全ての親", "центр"]);
    assert_eq!(pmx(&harness).bones[1].parent, 0);
    assert_eq!(pmx(&harness).display_frames[0].items, vec![FrameItem::Bone(0)]);
    assert_eq!(pmx(&harness).display_frames[2].name, "センター");
    menu(&mut harness, "Пакетно", "Кости: добавить «全ての親»");
    assert!(said(&harness, "Кость «全ての親» в модели уже есть"));
    assert_eq!(pmx(&harness).bones.len(), 5);

    menu(&mut harness, "Пакетно", "Материалы: объединить схожие");
    assert!(said(&harness, "Объединено материалов: 1"));
    assert_eq!(pmx(&harness).materials.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(), ["ткань", "кожа"]);
    menu(&mut harness, "Пакетно", "Морфы: объединить одноимённые");
    assert!(said(&harness, "Объединено морфов: 1"));
    assert_eq!(pmx(&harness).morphs.len(), 1);
    assert_eq!(pmx(&harness).morphs[0].offsets.len(), 1, "строки второго морфа перешли в первый");
    menu(&mut harness, "Пакетно", "Морфы: добавить в «表情» морфы без рамки");
    assert!(said(&harness, "Морфов добавлено в рамку: 0"));
    shot(&mut harness, "batch");

    // Семь правок что-то изменили — семь шагов отмены возвращают исходную модель.
    for _ in 0..7 {
        undo(&mut harness);
    }
    assert_eq!(*pmx(&harness), original);
}

#[test]
fn names_are_edited_as_a_list_replaced_and_translated() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("names-window", |p| {
        p.bones[0].name = "センター".into();
        p.bones[1].name = "左腕".into();
        p.bones.push(Bone { name: "左腕".into(), parent: 0, ..Bone::default() });
    });
    let mut harness = open(&fixture.path, "bones");
    let names = |harness: &Harness<'_, App>| pmx(harness).bones.iter().map(|b| b.name.clone()).collect::<Vec<_>>();
    let english = |harness: &Harness<'_, App>| pmx(harness).bones.iter().map(|b| b.name_en.clone()).collect::<Vec<_>>();
    let type_into = |harness: &mut Harness<'_, App>, role: Role, label: &str, text: &str| {
        harness.get_by_role_and_label(role, label).focus();
        harness.run();
        harness.get_by_role_and_label(role, label).type_text(text);
        harness.run();
    };

    menu(&mut harness, "Пакетно", "Имена…");
    let list = harness.get_by_role_and_label(Role::MultilineTextInput, "Имена по строкам");
    assert_eq!(list.value().as_deref(), Some("センター\n左腕\n左腕"));

    click(&mut harness, "Сделать уникальными");
    assert_eq!(names(&harness), ["センター", "左腕", "左腕_2"]);
    assert!(harness.query_by_label("Переименовано: 1").is_some());

    type_into(&mut harness, Role::TextInput, "Что искать", "左");
    type_into(&mut harness, Role::TextInput, "На что менять", "右");
    assert!(harness.query_by_label("Имён с таким текстом: 2").is_some());
    click(&mut harness, "Заменить в именах");
    assert_eq!(names(&harness), ["センター", "右腕", "右腕_2"]);

    // Английские имена: стандартные кости есть во встроенном словаре, остальное — в своём файле.
    click(&mut harness, "английские");
    click(&mut harness, "Перевести по словарю");
    assert_eq!(english(&harness), ["center", "arm_R", ""]);
    assert!(harness.query_by_label("Задано английских имён: 2").is_some());
    let dictionary = fixture.dir.join("словарь.txt");
    fs::write(&dictionary, "右腕_2, spare arm\n").unwrap();
    assert_eq!(harness.state_mut().load_name_dictionary(&dictionary), Ok(1));
    harness.run();
    click(&mut harness, "Перевести по словарю");
    assert_eq!(english(&harness), ["center", "arm_R", "spare arm"]);
    assert_eq!(names(&harness), ["センター", "右腕", "右腕_2"], "японские имена при переводе не тронуты");

    // Правка списком: лишняя строка не даёт применить, ровное число строк — даёт.
    click(&mut harness, "японские");
    type_into(&mut harness, Role::MultilineTextInput, "Имена по строкам", "\nлишняя");
    assert!(harness.query_by_label_contains("Строк 4, а объектов в списке 3").is_some());
    assert!(harness.get_by_label("Применить список").accesskit_node().is_disabled());
    click(&mut harness, "Вернуть как в модели");
    harness.get_by_role_and_label(Role::MultilineTextInput, "Имена по строкам").focus();
    harness.run();
    harness.key_press_modifiers(Modifiers::COMMAND, Key::A);
    harness.run();
    harness.get_by_role_and_label(Role::MultilineTextInput, "Имена по строкам").type_text("корень\nправая\nзапасная");
    harness.run();
    click(&mut harness, "Применить список");
    assert_eq!(names(&harness), ["корень", "правая", "запасная"]);
    assert_eq!(harness.state().document().unwrap().undo_label(), Some("Имена списком"));
    shot(&mut harness, "names");

    // Имена тел берутся у их костей.
    pick(&mut harness, "Чьи имена", "тела");
    click(&mut harness, "Назвать тела по костям");
    assert_eq!(pmx(&harness).rigid_bodies.iter().map(|b| b.name.as_str()).collect::<Vec<_>>(), ["корень", "правая"]);
    // Одной отменой возвращается и то, что сделано разом.
    undo(&mut harness);
    undo(&mut harness);
    assert_eq!(names(&harness), ["センター", "右腕", "右腕_2"]);
}

#[test]
fn physics_runs_along_with_the_motion_and_starts_over_after_a_jump() {
    use mmd_format::pmx::Skinning;
    use mmd_format::vmd::{BoneKey, Vmd};
    let Some(_gpu) = gpu_slot() else { return };
    // Тело головы держится на шее соединением со свободными углами и стоит чуть в
    // стороне от него: под своим весом оно опрокидывается и повисает ниже шеи.
    let fixture = Fixture::with("physics", |p| {
        let head = &mut p.rigid_bodies[1];
        head.position = [1.0, 8.0, 0.0];
        (head.mass, head.linear_damping, head.angular_damping, head.collision_mask) = (1.0, 0.9, 0.9, 0);
        p.rigid_bodies[0].collision_mask = 0;
        (p.joints[0].angular_lower, p.joints[0].angular_upper) = ([1.0; 3], [-1.0; 3]);
        // Верхняя сторона квадрата держится на кости головы.
        for vertex in [1, 2] {
            p.vertices[vertex].skinning = Skinning::Bdef1 { bone: 1 };
        }
    });
    // Движение, в котором ничего не происходит: четыре секунды стояния на месте.
    let key =
        |frame: u32| BoneKey {
            name: "центр".into(), frame, position: [0.0; 3], rotation: [0.0, 0.0, 0.0, 1.0], interpolation: [20; 64]
        };
    let motion_path = fixture.dir.join("стояние.vmd");
    fs::write(&motion_path, Vmd { bones: vec![key(0), key(120)], ..Vmd::default() }.to_bytes()).unwrap();

    let mut harness = open(&fixture.path, "info");
    let original = pmx(&harness).clone();
    harness.state_mut().load_motion(motion_path);
    harness.run();
    assert!(harness.get_all_by_label("Физика").count() == 2, "в полосе воспроизведения есть переключатель физики");
    let head = |harness: &Harness<'_, App>| harness.state().posed_bone(1).expect("движение загружено");
    let is_red = |harness: &mut Harness<'_, App>, point: [f32; 3]| {
        let place = at(harness, point);
        let p = harness.render().unwrap().get_pixel(place.x as u32, place.y as u32).0;
        p[0] > 200 && p[1] < 60 && p[2] < 60
    };
    // Перед первым кадром телам даётся улечься, поэтому совпадение не точное.
    assert!(near(head(&harness), [0.0, 8.0, 0.0], 0.3), "на первом кадре тела стоят на своих местах: {:?}", head(&harness));
    assert!(is_red(&mut harness, [-3.0, 9.5, 0.0]));

    // Кадр за кадром физика идёт вперёд: голова падает набок.
    let play = |harness: &mut Harness<'_, App>, frames: std::ops::RangeInclusive<u32>| {
        for frame in frames {
            harness.state_mut().set_playback_frame(frame as f32);
            harness.run();
        }
    };
    play(&mut harness, 1..=120);
    let fallen = head(&harness);
    assert!(fallen.iter().all(|v| v.is_finite()));
    assert!(fallen[1] < 5.5, "кость головы опустилась ниже шеи: {fallen:?}");
    let reach = ((fallen[0]).powi(2) + (fallen[1] - 6.0).powi(2) + fallen[2].powi(2)).sqrt();
    assert!((reach - 2.0).abs() < 0.2, "кость осталась на привязи, в двух единицах от шеи: {fallen:?}");
    assert!(!is_red(&mut harness, [-3.0, 9.5, 0.0]), "верх квадрата ушёл вслед за костью");
    shot(&mut harness, "physics");
    // Физика — только показ: модель не изменилась.
    assert_eq!(*pmx(&harness), original);
    assert!(!is_dirty(&harness));

    // Скачок по времени возвращает тела на места.
    harness.state_mut().set_playback_frame(0.0);
    harness.run();
    assert!(near(head(&harness), [0.0, 8.0, 0.0], 0.3), "{:?}", head(&harness));

    // Без физики кости стоят там, где их держит движение.
    harness.state_mut().set_physics(false);
    play(&mut harness, 1..=30);
    assert_eq!(head(&harness), [0.0, 8.0, 0.0]);
    assert!(is_red(&mut harness, [-3.0, 9.5, 0.0]));
    harness.state_mut().set_physics(true);
    play(&mut harness, 31..=90);
    assert!(head(&harness)[1] < 7.5, "с включённой физикой голова снова падает: {:?}", head(&harness));
}

#[test]
fn a_second_model_is_added_to_the_open_one_and_a_new_model_is_started_from_scratch() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("append");
    // Вторая модель: тот же квадрат, но кость «голова» у неё зовётся «лента», а материалы свои.
    let extra_path = fixture.dir.join("лента.pmx");
    let mut extra = sample_model();
    extra.info.name = "Лента".into();
    extra.bones[1].name = "лента".into();
    extra.materials[0].name = "шёлк".into();
    extra.save(&extra_path).unwrap();

    let mut harness = open(&fixture.path, "info");
    let original = pmx(&harness).clone();
    let bone_names = |harness: &Harness<'_, App>| pmx(harness).bones.iter().map(|b| b.name.clone()).collect::<Vec<_>>();

    // Окно добавления показывает, что в файле и сколько костей срастётся.
    harness.state_mut().request_append(extra_path.clone());
    harness.run();
    assert_eq!(harness.state().last_error(), None);
    assert!(harness.query_by_label("лента.pmx").is_some());
    assert!(harness.query_by_label_contains("вершин 4, граней 2, материалов 2, костей 2").is_some());
    assert!(harness.query_by_label("Костей срастётся с имеющимися: 1, добавится: 1").is_some());
    click(&mut harness, "Добавить");
    let p = pmx(&harness);
    assert_eq!((p.vertices.len(), p.faces.len(), p.materials.len(), p.rigid_bodies.len(), p.joints.len()), (8, 12, 4, 4, 2));
    assert_eq!(bone_names(&harness), ["центр", "голова", "лента"], "«центр» сросся с имеющимся, «лента» добавилась");
    assert_eq!(p.bones[2].parent, 0);
    assert_eq!(p.rigid_bodies[3].bone, 2, "тело добавленной модели держится на её кости");
    assert_eq!((p.joints[1].body_a, p.joints[1].body_b), (2, 3));
    assert!(harness.query_by_label_contains("Добавлено: вершин 4, граней 2, материалов 2, костей 1 (ещё 1 срослось").is_some());
    assert!(harness.query_by_label("Добавление модели").is_none(), "окно закрылось");
    assert!(is_dirty(&harness));
    shot(&mut harness, "append");
    // Всё добавление — один шаг истории.
    undo(&mut harness);
    assert_eq!(*pmx(&harness), original);

    // Без сращивания кости встают рядом, и редактор предупреждает о двойниках.
    harness.state_mut().request_append(extra_path.clone());
    harness.run();
    click(&mut harness, "Сращивать одноимённые кости");
    assert!(harness.query_by_label_contains("1 пар костей с одинаковыми именами").is_some());
    click(&mut harness, "Добавить");
    assert_eq!(bone_names(&harness), ["центр", "голова", "центр", "лента"]);
    undo(&mut harness);
    // «Отмена» ничего не добавляет.
    harness.state_mut().request_append(extra_path.clone());
    harness.run();
    click(&mut harness, "Отмена");
    assert_eq!(*pmx(&harness), original);
    // Файл, который не модель, даёт сообщение, а не окно.
    let junk = fixture.dir.join("мусор.pmx");
    fs::write(&junk, b"not a model").unwrap();
    harness.state_mut().request_append(junk);
    harness.run();
    assert!(harness.state().last_error().is_some_and(|e| e.contains("мусор.pmx")));
    assert!(harness.query_by_label("Добавление модели").is_none());

    // Новая модель: одна кость, системные рамки, файла ещё нет.
    menu(&mut harness, "Файл", "Создать");
    assert_eq!(harness.state().last_error(), None);
    assert_eq!(bone_names(&harness), ["センター"]);
    assert_eq!((pmx(&harness).vertices.len(), pmx(&harness).display_frames.len()), (0, 2));
    assert!(harness.state().document().unwrap().path().is_none());
    assert!(harness.query_by_label("новая модель: при сохранении спросит имя файла").is_some());
    assert!(!is_dirty(&harness));
    // В неё добавляется готовая модель, и результат сохраняется под выбранным именем.
    harness.state_mut().request_append(fixture.path.clone());
    harness.run();
    click(&mut harness, "Добавить");
    assert_eq!(bone_names(&harness), ["センター", "центр", "голова"]);
    assert_eq!(pmx(&harness).vertices.len(), 4);
    let saved = fixture.dir.join("собранная.pmx");
    assert!(harness.state_mut().save_as(saved.clone()));
    harness.run();
    assert_eq!(Pmx::load(&saved).unwrap().bones.len(), 3);
    assert!(!is_dirty(&harness));
}

#[test]
fn auto_cleaning_reports_what_it_removed_and_can_be_taken_back() {
    let Some(_gpu) = gpu_slot() else { return };
    // Мусор: тело-дубль головы с соединением между оригиналом и дублем и текстура, которой никто не пользуется.
    let fixture = Fixture::with("clean", |p| {
        let twin = RigidBody { name: "двойник".into(), ..p.rigid_bodies[1].clone() };
        p.rigid_bodies.push(twin);
        p.joints.push(Joint { name: "лишнее".into(), body_a: 1, body_b: 2, ..Joint::default() });
        p.textures.push("ничья.png".into());
    });
    let mut harness = open(&fixture.path, "info");
    let original = pmx(&harness).clone();

    menu(&mut harness, "Пакетно", "Авточистка");
    assert!(harness.query_by_label("Удалено тел-дублей: 1").is_some());
    assert!(
        harness.query_by_label("Удалено соединений тела с самим собой: 1").is_some(),
        "соединение оригинала с дублем стало соединением с самим собой"
    );
    assert!(harness.query_by_label("Удалено неиспользуемых текстур: 1").is_some());
    let p = pmx(&harness);
    assert_eq!((p.rigid_bodies.len(), p.joints.len(), p.textures.len()), (2, 1, 0));
    assert_eq!(p.joints[0].name, "шея", "нужное соединение на месте");
    assert_eq!((p.vertices.len(), p.bones.len(), p.materials.len()), (4, 2, 2), "остальное не тронуто");
    assert_eq!(harness.state().document().unwrap().undo_label(), Some("Авточистка"));
    shot(&mut harness, "clean");

    // Чистку можно вернуть прямо из отчёта.
    click(&mut harness, "Отменить чистку");
    assert_eq!(*pmx(&harness), original);
    assert!(harness.query_by_label("Удалено тел-дублей: 1").is_none(), "окно закрылось");

    // Вторая чистка подряд уже ничего не находит.
    menu(&mut harness, "Пакетно", "Авточистка");
    click(&mut harness, "Хорошо");
    assert_eq!(pmx(&harness).rigid_bodies.len(), 2);
    menu(&mut harness, "Пакетно", "Авточистка");
    assert!(harness.query_by_label("Чистить нечего: такого мусора в модели нет.").is_some());
    assert!(harness.query_by_label("Отменить чистку").is_none());
}

/// То же, что `drag`, но с зажатыми клавишами-модификаторами.
fn drag_with(harness: &mut Harness<'_, App>, modifiers: Modifiers, from: eframe::egui::Pos2, to: eframe::egui::Pos2) {
    harness.event(eframe::egui::Event::ModifiersChanged(modifiers));
    drag(harness, from, to);
    harness.event(eframe::egui::Event::ModifiersChanged(Modifiers::default()));
    harness.run();
}

#[test]
fn several_objects_are_selected_moved_and_edited_together() {
    use eframe::egui::vec2;
    use pmx_doc::ops::List;
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("many", |p| {
        for (name, x) in [("левое", -4.0), ("правое", 4.0)] {
            p.rigid_bodies.push(RigidBody {
                name: name.into(),
                bone: 0,
                shape: BodyShape::Sphere,
                size: [0.5, 0.0, 0.0],
                position: [x, 5.0, 0.0],
                ..RigidBody::default()
            });
        }
    });
    let original = pmx_of(&fixture);
    let mut harness = open(&fixture.path, "bodies");
    let names = |harness: &Harness<'_, App>| pmx(harness).rigid_bodies.iter().map(|b| b.name.clone()).collect::<Vec<_>>();
    let chosen = |harness: &Harness<'_, App>| harness.state().selected_all(List::Bodies);

    // Щелчки с Ctrl набирают выбор; главный — тот, по которому щёлкнули последним.
    click(&mut harness, "левое");
    harness.get_by_label("правое").click_modifiers(Modifiers::COMMAND);
    harness.run();
    assert_eq!(chosen(&harness), [2, 3]);
    assert_eq!(harness.state().selected(List::Bodies), Some(3));
    assert!(harness.query_by_label("Тело №3").is_some() && harness.query_by_label("выбрано 2").is_some());

    // Свойство, изменённое у главного, меняется у всех выбранных — одним шагом истории.
    pick(&mut harness, "Режим", "физика с выравниванием по кости");
    let modes = |harness: &Harness<'_, App>| pmx(harness).rigid_bodies.iter().map(|b| b.mode).collect::<Vec<_>>();
    assert_eq!(modes(&harness), [BodyMode::Static, BodyMode::Dynamic, BodyMode::DynamicWithBone, BodyMode::DynamicWithBone]);
    assert_eq!(harness.state().document().unwrap().undo_label(), Some("Режим тела"));
    harness.get_by_label("5").click();
    harness.run();
    let masks = |harness: &Harness<'_, App>| pmx(harness).rigid_bodies.iter().map(|b| b.collision_mask).collect::<Vec<_>>();
    assert_eq!(masks(&harness), [0xFFFF, 0xFFFF, 0xFFEF, 0xFFEF]);
    assert_eq!(pmx(&harness).rigid_bodies[2].name, "левое", "имена у каждого свои");
    undo(&mut harness);
    undo(&mut harness);
    assert_eq!(*pmx(&harness), original, "две правки — два шага, сколько бы тел ни было выбрано");

    // Щелчок с Shift берёт все строки от прежней до этой.
    click(&mut harness, "тело центра");
    harness.get_by_label("левое").click_modifiers(Modifiers::SHIFT);
    harness.run();
    assert_eq!(chosen(&harness), [0, 1, 2]);

    // Выбранное двигается по списку целиком, ссылки соединения едут следом.
    click(&mut harness, "Ниже");
    assert_eq!(names(&harness), ["правое", "тело центра", "тело головы", "левое"]);
    assert_eq!(chosen(&harness), [1, 2, 3]);
    let joint = &pmx(&harness).joints[0];
    assert_eq!((joint.body_a, joint.body_b), (1, 2));
    assert!(harness.get_by_label("Ниже").accesskit_node().is_disabled(), "ниже конца списка двигать некуда");
    click(&mut harness, "Выше");
    assert_eq!(*pmx(&harness), original);

    // Копия и удаление действуют на все выбранные.
    click(&mut harness, "Копия");
    assert_eq!(names(&harness), ["тело центра", "тело центра+", "тело головы", "тело головы+", "левое", "левое+", "правое"]);
    assert_eq!(chosen(&harness), [1, 3, 5], "выбраны копии");
    click(&mut harness, "Удалить");
    assert_eq!(*pmx(&harness), original);

    // Ctrl+A выбирает все строки, оставленные поиском.
    harness.key_press_modifiers(Modifiers::COMMAND, Key::A);
    harness.run();
    assert_eq!(chosen(&harness), [0, 1, 2, 3]);
    shot(&mut harness, "many_list");

    // В 3D-виде щелчок с Ctrl добавляет тело к выбранным.
    harness.state_mut().select(List::Bodies, None);
    harness.run();
    let left = at(&harness, [-4.0, 5.0, 0.0]);
    drag(&mut harness, left, left);
    // Справа открылась панель свойств, 3D-вид стал уже: место второго тела берётся заново.
    let right = at(&harness, [4.0, 5.0, 0.0]);
    drag_with(&mut harness, Modifiers::COMMAND, right, right);
    assert_eq!(chosen(&harness), [2, 3]);

    // Манипулятор стоит посередине между телами и двигает оба.
    let middle = at(&harness, [0.0, 5.0, 0.0]);
    drag(&mut harness, middle + vec2(50.0, 0.0), middle + vec2(110.0, 6.0));
    let bodies = &pmx(&harness).rigid_bodies;
    let shift = bodies[2].position[0] + 4.0;
    assert!(shift > 0.5 && near(bodies[3].position, [4.0 + shift, 5.0, 0.0], 1e-4), "{:?} и {:?}", bodies[2].position, bodies[3].position);
    assert_eq!(bodies[0], original.rigid_bodies[0], "невыбранные тела стоят");
    assert_eq!(harness.state().document().unwrap().undo_label(), Some("Переместить тела"));
    shot(&mut harness, "many_view");
    undo(&mut harness);
    assert_eq!(*pmx(&harness), original);

    // Рамка с Ctrl выбирает всё, что в неё попало; с Shift — добавляет к выбранному.
    let revision = harness.state().document().unwrap().revision();
    harness.state_mut().select(List::Bodies, None);
    harness.run();
    let (from, to) = (at(&harness, [-6.0, 3.8, 0.0]), at(&harness, [6.0, 6.2, 0.0]));
    drag_with(&mut harness, Modifiers::COMMAND, from, to);
    assert_eq!(chosen(&harness), [2, 3]);
    let (from, to) = (at(&harness, [-2.5, 7.0, 0.0]), at(&harness, [2.5, 9.5, 0.0]));
    drag_with(&mut harness, Modifiers::COMMAND | Modifiers::SHIFT, from, to);
    assert_eq!(chosen(&harness), [1, 2, 3]);
    assert_eq!(harness.state().document().unwrap().revision(), revision, "выбор модель не меняет");
}

/// Модель образца в том виде, в каком она записана на диск.
fn pmx_of(fixture: &Fixture) -> Pmx {
    Pmx::load(&fixture.path).unwrap()
}

#[test]
fn a_pose_is_set_with_the_gizmo_saved_loaded_and_written_into_the_model() {
    use eframe::egui::vec2;
    use mmd_format::pmx::{BoneFlags, Skinning};
    use mmd_format::vpd::Vpd;
    use pmx_doc::ops::List;
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("pose", |p| {
        // Верхняя сторона квадрата привязана к кости «голова», корневую кость можно двигать.
        for vertex in [1, 2] {
            p.vertices[vertex].skinning = Skinning::Bdef1 { bone: 1 };
        }
        p.bones[0].flags.set(BoneFlags::MOVABLE, true);
        // Груз без соединений: под физикой он просто падает.
        p.bones.push(Bone { name: "груз".into(), parent: -1, position: [3.0, 9.0, 0.0], ..Bone::default() });
        p.rigid_bodies.push(RigidBody {
            name: "тело груза".into(),
            bone: 2,
            shape: BodyShape::Sphere,
            size: [0.5, 0.0, 0.0],
            position: [3.0, 9.0, 0.0],
            mass: 1.0,
            mode: BodyMode::Dynamic,
            ..RigidBody::default()
        });
    });
    let original = pmx_of(&fixture);
    let mut harness = open(&fixture.path, "bones");
    // С физикой окно в режиме позы перерисовывается без остановки; она проверяется отдельно, в конце.
    harness.state_mut().set_physics(false);
    menu(&mut harness, "Поза", "Режим позы");
    assert!(harness.state().is_posing());

    // Кость выбирают щелчком и поворачивают кольцом на четверть оборота вокруг Z.
    let head = at(&harness, [0.0, 8.0, 0.0]);
    drag(&mut harness, head, head);
    assert_eq!(harness.state().selected(List::Bones), Some(1));
    harness.key_press(Key::E);
    harness.run();
    let head = at(&harness, [0.0, 8.0, 0.0]);
    let diagonal = 80.0 * std::f32::consts::FRAC_1_SQRT_2;
    drag(&mut harness, head + vec2(diagonal, -diagonal), head + vec2(-diagonal, -diagonal));
    let (shift, turn) = harness.state().pose_of(1).expect("кость должна попасть в позу");
    assert_eq!(shift, [0.0; 3], "поворот кость не сдвигает");
    assert!(
        (turn[2].abs() - std::f32::consts::FRAC_1_SQRT_2).abs() < 0.06 && (turn[3].abs() - std::f32::consts::FRAC_1_SQRT_2).abs() < 0.06,
        "{turn:?}"
    );
    assert_eq!(*pmx(&harness), original, "поза модель не меняет");
    assert!(!is_dirty(&harness));
    shot(&mut harness, "pose");

    // Корневую кость поднимают стрелкой Y: голова едет следом.
    let root = at(&harness, [0.0, 0.0, 0.0]);
    drag(&mut harness, root, root);
    assert_eq!(harness.state().selected(List::Bones), Some(0));
    harness.key_press(Key::W);
    harness.run();
    let root = at(&harness, [0.0, 0.0, 0.0]);
    drag(&mut harness, root + vec2(0.0, -40.0), root + vec2(0.0, -100.0));
    let lift = harness.state().pose_of(0).expect("корневая кость должна попасть в позу").0[1];
    assert!(lift > 0.5, "{lift}");
    assert!(near(harness.state().posed_bone(1).unwrap(), [0.0, 8.0 + lift, 0.0], 1e-3));

    // Поза сохраняется в VPD и читается обратно.
    let file = fixture.dir.join("поза.vpd");
    assert!(harness.state_mut().save_pose(file.clone()));
    let saved = Vpd::from_bytes(&fs::read(&file).unwrap()).unwrap();
    assert_eq!(saved.bones.iter().map(|b| b.name.as_str()).collect::<Vec<_>>(), ["центр", "голова"]);
    click(&mut harness, "Сбросить позу");
    assert!(harness.state().pose_of(0).is_none() && harness.state().pose_of(1).is_none());
    assert!(near(harness.state().posed_bone(1).unwrap(), [0.0, 8.0, 0.0], 1e-4));
    harness.state_mut().load_pose(file);
    harness.run();
    assert_eq!(harness.state().last_error(), None);
    let (_, again) = harness.state().pose_of(1).unwrap();
    assert!(turn.iter().zip(again).all(|(a, b)| (a - b).abs() < 1e-4), "{turn:?} и {again:?}");

    // Запись в модель: показанное становится исходным положением, поза начинается заново.
    click(&mut harness, "Записать в модель");
    let p = pmx(&harness);
    assert!(near(p.bones[0].position, [0.0, lift, 0.0], 1e-3) && near(p.bones[1].position, [0.0, 8.0 + lift, 0.0], 1e-3));
    assert!(near(p.bones[1].tail_offset, [-2.0, 0.0, 0.0], 0.3), "хвост повернулся вместе с костью: {:?}", p.bones[1].tail_offset);
    assert!(near(p.vertices[2].position, [-2.0, 13.0 + lift, 0.0], 0.8), "{:?}", p.vertices[2].position);
    assert!(near(p.vertices[1].position, [-2.0, 3.0 + lift, 0.0], 0.8), "{:?}", p.vertices[1].position);
    assert!(near(p.vertices[0].position, [-5.0, lift, 0.0], 1e-3), "низ квадрата поднялся вместе с корневой костью");
    assert!(near(p.rigid_bodies[1].position, [0.0, 8.0 + lift, 0.0], 1e-3));
    assert!(harness.state().is_posing() && harness.state().pose_of(1).is_none());
    assert!(near(harness.state().posed_bone(1).unwrap(), [0.0, 8.0 + lift, 0.0], 1e-3), "модель показана там же, где была поза");
    assert_eq!(harness.state().document().unwrap().undo_label(), Some("Записать позу в модель"));
    undo(&mut harness);
    assert_eq!(*pmx(&harness), original);
    // Вместе с моделью вернулась и сама поза: её убирают, дальше нужна исходная.
    assert!(harness.state().pose_of(0).is_some());
    harness.state_mut().reset_pose(true);
    harness.run();

    // Физика в режиме позы идёт сама, без движения: груз падает.
    harness.state_mut().set_physics(true);
    harness.run_steps(12);
    let fallen = harness.state().posed_bone(2).unwrap();
    assert!(fallen[1] < 8.5 && fallen[1].is_finite(), "{fallen:?}");
    harness.state_mut().set_physics(false);
    harness.run();
    assert!(near(harness.state().posed_bone(2).unwrap(), [3.0, 9.0, 0.0], 1e-4), "без физики груз снова на месте");

    click(&mut harness, "Выйти из позы");
    assert!(!harness.state().is_posing());
    assert_eq!(*pmx(&harness), original);
}

#[test]
fn bodies_joints_and_ik_are_built_from_the_selected_bones() {
    use pmx_doc::ops::List;
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("skeleton", |p| {
        // Прядь из трёх костей, висящая с головы.
        for (n, y) in [(1, 8.0), (2, 6.0), (3, 4.0)] {
            p.bones.push(Bone {
                name: format!("прядь{n}"),
                parent: n.max(1),
                position: [3.0, y, 0.0],
                tail_offset: [0.0, -2.0, 0.0],
                ..Bone::default()
            });
        }
    });
    let original = pmx_of(&fixture);
    let mut harness = open(&fixture.path, "bones");
    click(&mut harness, "прядь1");
    harness.get_by_label("прядь3").click_modifiers(Modifiers::SHIFT);
    harness.run();
    assert_eq!(harness.state().selected_all(List::Bones), [2, 3, 4]);

    // Тела по выбранным костям: верх пряди следует за костью, остальное висит на соединениях.
    menu(&mut harness, "Скелет", "Тела по выбранным костям…");
    assert!(harness.query_by_label("Выбрано костей: 3. На каждую будет создано тело вдоль неё, с её именем.").is_some());
    shot(&mut harness, "skeleton_bodies");
    click(&mut harness, "Создать тела");
    let p = pmx(&harness);
    let made: Vec<(&str, BodyMode, i32)> = p.rigid_bodies[2..].iter().map(|b| (b.name.as_str(), b.mode, b.bone)).collect();
    assert_eq!(made, [("прядь1", BodyMode::Static, 2), ("прядь2", BodyMode::Dynamic, 3), ("прядь3", BodyMode::Dynamic, 4)]);
    assert!(near(p.rigid_bodies[2].position, [3.0, 7.0, 0.0], 1e-4), "тело лежит посередине кости");
    let links: Vec<(i32, i32)> = p.joints[1..].iter().map(|j| (j.body_a, j.body_b)).collect();
    assert_eq!(links, [(2, 3), (3, 4)]);
    assert!(mmd_format::pmx::check(p).iter().all(|issue| issue.severity != mmd_format::pmx::Severity::Error));
    // Созданное выбрано в своих списках.
    assert_eq!(harness.state().selected_all(List::Bodies), [2, 3, 4]);
    assert_eq!(harness.state().selected_all(List::Joints), [1, 2]);
    assert_eq!(harness.state().document().unwrap().undo_label(), Some("Создать тела по костям"));
    undo(&mut harness);
    assert_eq!(*pmx(&harness), original, "всё создание — один шаг истории");

    // Кость IK к концу пряди.
    click(&mut harness, "прядь3");
    assert_eq!(harness.state().selected_all(List::Bones), [4]);
    menu(&mut harness, "Скелет", "IK к выбранной кости…");
    click(&mut harness, "Создать IK");
    let p = pmx(&harness);
    assert_eq!(p.bones.len(), 6);
    let ik = &p.bones[5];
    assert_eq!((ik.name.as_str(), ik.parent, ik.ik.target), ("прядь3ＩＫ", 0, 4));
    assert_eq!(ik.ik.links.iter().map(|l| l.bone).collect::<Vec<_>>(), [3, 2]);
    assert_eq!(harness.state().selected(List::Bones), Some(5), "новая кость выбрана");
    assert!(mmd_format::pmx::check(p).iter().all(|issue| issue.severity != mmd_format::pmx::Severity::Error));
    undo(&mut harness);
    assert_eq!(*pmx(&harness), original);
}

#[test]
fn rows_are_copied_and_pasted_as_csv_and_the_model_goes_to_a_file_and_back() {
    use eframe::egui::Event;
    use pmx_doc::csv;
    use pmx_doc::ops::List;
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("csv");
    let original = pmx_of(&fixture);
    let mut harness = open(&fixture.path, "bodies");
    let names = |harness: &Harness<'_, App>| pmx(harness).rigid_bodies.iter().map(|b| b.name.clone()).collect::<Vec<_>>();
    assert_eq!(harness.state().copy_rows(), None, "без выбора копировать нечего");

    // Ctrl+C кладёт в буфер выбранные строки в формате оригинального редактора.
    click(&mut harness, "тело головы");
    harness.event(Event::Copy);
    harness.run();
    let text = harness.state().copy_rows().expect("выбранная строка копируется");
    assert!(text.starts_with(";Body,") && text.contains("\r\nBody,\"тело головы\",\"\",\"голова\",1,"), "{text}");

    // Ctrl+V с новым именем добавляет тело в конец списка; ссылка на кость найдена по имени.
    harness.event(Event::Paste(text.replace("тело головы", "тело шляпы")));
    harness.run();
    assert_eq!(names(&harness), ["тело центра", "тело головы", "тело шляпы"]);
    assert_eq!(harness.state().selected_all(List::Bodies), [2]);
    assert_eq!(pmx(&harness).rigid_bodies[2].bone, 1);
    assert_eq!(harness.state().document().unwrap().undo_label(), Some("Вставить из буфера"));

    // Тот же текст без правок заменяет одноимённое тело и ничего не меняет в модели.
    let before = pmx(&harness).clone();
    harness.event(Event::Paste(text.clone()));
    harness.run();
    assert_eq!(*pmx(&harness), before);
    // Чужой текст в буфере модель не трогает.
    harness.event(Event::Paste("просто текст, не CSV".to_owned()));
    harness.run();
    assert_eq!(*pmx(&harness), before);
    undo(&mut harness);
    assert_eq!(*pmx(&harness), original);

    // Вся модель уходит в файл и возвращается; в файле поменяли имя модели и позицию кости.
    let file = fixture.dir.join("модель.csv");
    assert!(harness.state_mut().export_csv(file.clone()));
    let exported = fs::read(&file).unwrap();
    assert!(std::str::from_utf8(&exported).is_err(), "файл записан в Shift-JIS, как у оригинала");
    let edited = csv::from_file_bytes(&exported)
        .replace("\"образец\"", "\"из файла\"")
        .replace("Bone,\"голова\",\"\",0,0,0,8,0", "Bone,\"голова\",\"\",0,0,0,9,0");
    fs::write(&file, csv::to_file_bytes(&edited)).unwrap();
    harness.state_mut().import_csv(file);
    harness.run();
    assert_eq!(harness.state().last_error(), None);
    let p = pmx(&harness);
    assert_eq!((p.info.name.as_str(), p.bones[1].position), ("из файла", [0.0, 9.0, 0.0]));
    assert_eq!((p.vertices.len(), p.faces.len(), p.materials.len(), p.bones.len(), p.joints.len()), (4, 6, 2, 2, 1));
    assert_eq!(p.faces, original.faces);
    assert_eq!(p.materials[0].index_count, 3, "материалы сохранили свои грани");
    assert_eq!(p.joints[0], original.joints[0]);
    undo(&mut harness);
    assert_eq!(*pmx(&harness), original, "весь импорт — один шаг истории");
}

#[test]
fn weights_are_painted_with_a_brush_mirrored_and_smoothed() {
    use eframe::egui::vec2;
    use pmx_app::BrushMode;
    use pmx_doc::weights::{influences, weight_of};
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("brush");
    let original = pmx_of(&fixture);
    let mut harness = open(&fixture.path, "vertices");
    let on_head = |harness: &Harness<'_, App>, vertex: usize| weight_of(&pmx(harness).vertices[vertex].skinning, 1);

    // Проход кистью у правого верхнего угла квадрата красит вес кости «голова» только там.
    harness.state_mut().set_weight_brush(1, BrushMode::Add, 60.0, 0.5);
    harness.run();
    let corner = at(&harness, [5.0, 10.0, 0.0]);
    drag(&mut harness, corner + vec2(-10.0, 0.0), corner + vec2(10.0, 0.0));
    let first = on_head(&harness, 2);
    assert!(first > 0.3, "{first}");
    assert_eq!([on_head(&harness, 0), on_head(&harness, 1), on_head(&harness, 3)], [0.0; 3], "вершины вне кисти не тронуты");
    assert_eq!(harness.state().document().unwrap().undo_label(), Some("Кисть весов"));
    assert!(harness.state().selected_vertices().is_empty(), "кисть вершины не выбирает");
    shot(&mut harness, "brush");
    // Второй проход добавляет ещё; каждый проход — свой шаг отмены.
    drag(&mut harness, corner + vec2(-10.0, 0.0), corner + vec2(10.0, 0.0));
    assert!(on_head(&harness, 2) > first);
    undo(&mut harness);
    assert_eq!(on_head(&harness, 2), first);

    // Кисть выключена: вершину слева выбирают щелчком и переносят на неё веса с правой стороны.
    click(&mut harness, "Кисть весов");
    let left = at(&harness, [-5.0, 10.0, 0.0]);
    drag(&mut harness, left, left);
    assert_eq!(harness.state().selected_vertices(), [1]);
    click(&mut harness, "Перенести с другой стороны");
    assert_eq!(pmx(&harness).vertices[1].skinning, pmx(&harness).vertices[2].skinning);
    assert_eq!(harness.state().document().unwrap().undo_label(), Some("Зеркальный перенос весов"));

    // Сглаживание размывает границу: нижние вершины получают часть веса головы от соседей.
    click(&mut harness, "Выбрать все");
    click(&mut harness, "Сгладить веса");
    assert!(on_head(&harness, 0) > 0.05 && on_head(&harness, 3) > 0.05);
    for vertex in &pmx(&harness).vertices {
        let total: f32 = influences(&vertex.skinning).iter().map(|(_, weight)| weight).sum();
        assert!((total - 1.0).abs() < 1e-5);
    }
    for _ in 0..3 {
        undo(&mut harness);
    }
    assert_eq!(*pmx(&harness), original);
}

#[test]
fn uv_points_are_selected_moved_and_flipped_in_the_uv_window() {
    use eframe::egui::vec2;
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("uv", |p| {
        // Квадрат развёрнут на всю текстуру: верх модели — верх картинки.
        for (vertex, uv) in [[0.0, 1.0], [0.0, 0.0], [1.0, 0.0], [1.0, 1.0]].into_iter().enumerate() {
            p.vertices[vertex].uv = uv;
        }
    });
    let original = pmx_of(&fixture);
    let mut harness = open(&fixture.path, "materials");
    assert_eq!(harness.state().uv_point([0.0, 0.0]), None, "окно развёртки ещё не открыто");
    menu(&mut harness, "Вид", "Развёртка UV…");
    let point = |harness: &Harness<'_, App>, uv: [f32; 2]| harness.state().uv_point(uv).expect("окно развёртки открыто");
    // Показан первый материал: из вершин 0, 1, 2.
    assert!(harness.query_by_label("Выбрано точек: 0 из 3 · колесо — масштаб вида · правая кнопка — сдвиг вида").is_some());

    // Щелчок берёт точку, рамка — все точки внутри; выбор общий с 3D-видом.
    let corner = point(&harness, [1.0, 0.0]);
    drag(&mut harness, corner, corner);
    assert_eq!(harness.state().selected_vertices(), [2]);
    shot(&mut harness, "uv0");
    let (from, to) = (point(&harness, [-0.02, -0.02]), point(&harness, [0.3, 1.02]));
    drag(&mut harness, from, to);
    assert_eq!(harness.state().selected_vertices(), [0, 1]);
    shot(&mut harness, "uv");

    // В режиме сдвига выбранные точки едут ровно за мышью; всё перетаскивание — один шаг истории.
    click(&mut harness, "Сдвиг");
    let before = point(&harness, [0.0, 1.0]);
    let grip = point(&harness, [0.0, 0.5]);
    drag(&mut harness, grip, grip + vec2(60.0, 0.0));
    let p = pmx(&harness);
    let shift = p.vertices[0].uv[0];
    assert!(shift > 0.02, "{shift}");
    assert_eq!((p.vertices[0].uv, p.vertices[1].uv), ([shift, 1.0], [shift, 0.0]));
    assert_eq!(p.vertices[2].uv, [1.0, 0.0], "невыбранная точка стоит");
    assert!((point(&harness, p.vertices[0].uv).x - (before.x + 60.0)).abs() < 1.5);
    assert_eq!(harness.state().selected_vertices(), [0, 1], "правка выбор не сбивает");
    assert_eq!(harness.state().document().unwrap().undo_label(), Some("Сдвинуть UV"));
    undo(&mut harness);
    assert_eq!(*pmx(&harness), original);

    // Отражение всех точек материала относительно их середины.
    click(&mut harness, "Все точки");
    assert_eq!(harness.state().selected_vertices(), [0, 1, 2]);
    click(&mut harness, "Отразить по U");
    let p = pmx(&harness);
    assert_eq!((p.vertices[0].uv, p.vertices[2].uv), ([1.0, 1.0], [0.0, 0.0]));
    assert_eq!(p.vertices[3].uv, [1.0, 1.0], "вершина другого материала не тронута");
    undo(&mut harness);
    assert_eq!(*pmx(&harness), original);

    // Точки другого материала в этом окне нет: щелчок по её месту снимает выбор.
    let foreign = point(&harness, [1.0, 1.0]);
    drag(&mut harness, foreign, foreign);
    assert!(harness.state().selected_vertices().is_empty());
}

/// Окно развёртки на настоящей модели — для просмотра глазами.
#[test]
fn real_model_uv_screenshot() {
    let (Some(_), Some(model)) = (std::env::var_os("PMX_UI_SHOTS"), std::env::var_os("PMX_UI_MODEL")) else { return };
    let Some(_gpu) = gpu_slot() else { return };
    let mut harness = open(Path::new(&model), "materials");
    menu(&mut harness, "Вид", "Развёртка UV…");
    click(&mut harness, "Все точки");
    shot(&mut harness, "real_uv");
}

#[test]
fn bodies_are_shown_and_picked_where_the_pose_put_them_and_rest_on_the_floor() {
    use pmx_doc::ops::List;
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("posed-bodies", |p| {
        // Груз без соединений: под физикой он просто падает.
        p.bones.push(Bone { name: "груз".into(), parent: -1, position: [3.0, 9.0, 0.0], ..Bone::default() });
        p.rigid_bodies.push(RigidBody {
            name: "тело груза".into(),
            bone: 2,
            shape: BodyShape::Sphere,
            size: [0.5, 0.0, 0.0],
            position: [3.0, 9.0, 0.0],
            mode: BodyMode::Dynamic,
            ..RigidBody::default()
        });
    });
    let original = pmx_of(&fixture);
    let mut harness = open(&fixture.path, "bodies");
    harness.state_mut().set_physics(false);
    harness.state_mut().enter_pose();
    harness.run();
    assert!(near(harness.state().shown_body(1).unwrap(), [0.0, 8.0, 0.0], 1e-4), "без позы тела стоят как в модели");

    // Корневую кость подняли на две единицы: тела едут за своими костями, модель не меняется.
    harness.state_mut().set_pose(0, [0.0, 2.0, 0.0], [0.0, 0.0, 0.0, 1.0]);
    harness.run();
    assert!(near(harness.state().shown_body(0).unwrap(), [0.0, 4.0, 0.0], 1e-4));
    assert!(near(harness.state().shown_body(1).unwrap(), [0.0, 10.0, 0.0], 1e-4));
    assert_eq!(*pmx(&harness), original);
    shot(&mut harness, "posed_bodies");

    // Щелчок берёт тело там, где оно показано: на исходном месте коробки в этой точке пусто.
    let lifted = at(&harness, [0.0, 4.6, 0.0]);
    drag(&mut harness, lifted, lifted);
    assert_eq!(harness.state().selected(List::Bodies), Some(0));
    let top = at(&harness, [0.0, 11.0, 0.0]);
    drag(&mut harness, top, top);
    assert_eq!(harness.state().selected(List::Bodies), Some(1));

    // Физика с полом: груз падает и ложится на пол; без пола падает дальше.
    harness.state_mut().set_physics(true);
    harness.run_steps(60);
    let rested = harness.state().shown_body(2).unwrap();
    assert!((rested[1] - 0.5).abs() < 0.2, "{rested:?}");
    harness.state_mut().set_floor(false);
    harness.run_steps(40);
    let falling = harness.state().shown_body(2).unwrap();
    assert!(falling[1] < -5.0, "{falling:?}");

    // Выход из позы возвращает тела на места.
    harness.state_mut().set_physics(false);
    harness.state_mut().clear_motion();
    harness.run();
    assert_eq!(harness.state().shown_body(2), None);
    assert_eq!(*pmx(&harness), original);
}

#[test]
fn the_knife_new_figures_and_mesh_commands_work_from_the_menu() {
    use eframe::egui::vec2;
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("knife");
    let original = pmx_of(&fixture);
    let mut harness = open(&fixture.path, "faces");
    let area = |p: &Pmx| -> f32 {
        let at = |v: u32| p.vertices[v as usize].position;
        p.faces
            .chunks(3)
            .map(|f| {
                let (a, b, c) = (at(f[0]), at(f[1]), at(f[2]));
                ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])).abs() / 2.0
            })
            .sum()
    };
    // Нож: линия поперёк квадрата на высоте 4 режет обе грани, форма прежняя.
    menu(&mut harness, "Сетка", "Нож");
    let (from, to) = (at(&harness, [-6.0, 4.0, 0.0]), at(&harness, [6.0, 4.0, 0.0]));
    drag(&mut harness, from, to);
    let p = pmx(&harness);
    assert_eq!((p.vertices.len(), p.faces.len() / 3), (7, 6));
    assert!((area(p) - 100.0).abs() < 1e-2, "{}", area(p));
    assert!(p.vertices[4..].iter().all(|v| (v.position[1] - 4.0).abs() < 0.05));
    assert_eq!(harness.state().selected_vertices(), [4, 5, 6], "новые вершины выбраны");
    shot(&mut harness, "knife");
    // Escape убирает нож: дальше левая кнопка снова выбирает.
    harness.key_press(Key::Escape);
    harness.run();
    let spot = at(&harness, [-4.0, 9.0, 0.0]);
    drag(&mut harness, spot, spot + vec2(1.0, 0.0));
    assert!(!harness.state().selected_vertices().is_empty());
    undo(&mut harness);
    assert_eq!(*pmx(&harness), original);

    // Фигура создаётся со своим материалом и выбирается.
    menu(&mut harness, "Сетка", "Создать фигуру…");
    click(&mut harness, "сфера");
    click(&mut harness, "Со своей костью");
    shot(&mut harness, "figure");
    harness.get_all_by_label("Создать фигуру").last().unwrap().click();
    harness.run();
    let p = pmx(&harness);
    assert_eq!((p.materials.len(), p.materials[2].name.as_str(), p.bones.len()), (3, "сфера", 3));
    assert_eq!(harness.state().selected_vertices().len(), p.vertices.len() - 4);
    // Выдавливание спрашивает расстояние.
    let before = pmx(&harness).faces.len();
    menu(&mut harness, "Сетка", "Выдавить грани…");
    click(&mut harness, "Применить");
    assert!(pmx(&harness).faces.len() >= before);
    undo(&mut harness);
    undo(&mut harness);
    assert_eq!(*pmx(&harness), original);
}

#[test]
fn the_assistant_explains_shows_and_fixes_findings() {
    use pmx_doc::ops::List;
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("assistant", |p| {
        p.joints[0].body_b = 0;
        p.materials[1].texture = 40;
        p.display_frames.push(DisplayFrame { name: "пусто".into(), ..DisplayFrame::default() });
    });
    let mut harness = open(&fixture.path, "check");
    shot(&mut harness, "assistant");
    // Ссылка у замечания ведёт к объекту.
    let link = harness.get_all_by_role(Role::Link).next().expect("у замечания есть ссылка");
    link.click();
    harness.run();
    assert_eq!(harness.state().selected(List::Materials), Some(1));
    harness.get_by_label("Проверка").click();
    harness.run();
    click(&mut harness, "Снять такие ссылки");
    assert_eq!(pmx(&harness).materials[1].texture, -1);
    click(&mut harness, "Исправить всё");
    let left = mmd_format::pmx::check(pmx(&harness)).into_iter().filter(|i| i.severity != mmd_format::pmx::Severity::Info).count();
    assert_eq!((left, pmx(&harness).joints.len()), (0, 0));
    undo(&mut harness);
    undo(&mut harness);
    assert_eq!(*pmx(&harness), pmx_of(&fixture));
}

#[test]
fn scripts_change_the_model_and_mistakes_are_shown() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("scripts");
    let mut harness = open(&fixture.path, "bones");
    let run = |harness: &mut Harness<'_, App>, source: &str| {
        harness.state_mut().run_script(source.to_owned());
        for _ in 0..400 {
            harness.step();
            if !harness.state().plugin_running() {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(!harness.state().plugin_running());
        harness.run();
    };
    run(&mut harness, r#"let b = get("bones", 1); b.name = "макушка"; set("bones", 1, b); select("bones", [1]); print("готово");"#);
    assert_eq!(harness.state().last_error(), None);
    assert_eq!(pmx(&harness).bones[1].name, "макушка");
    assert_eq!(harness.state().selected(pmx_doc::ops::List::Bones), Some(1));
    assert!(harness.query_by_label("готово").is_some(), "напечатанное видно в отчёте");
    run(&mut harness, "get(\"bones\", 99);");
    assert!(harness.state().last_error().is_some_and(|e| e.contains("№99")), "{:?}", harness.state().last_error());
    undo(&mut harness);
    assert_eq!(*pmx(&harness), pmx_of(&fixture), "весь сценарий — один шаг отмены");
}

#[test]
fn commands_are_found_by_name_and_four_views_are_shown() {
    use pmx_doc::ops::List;
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("palette");
    let mut harness = open(&fixture.path, "bodies");
    harness.key_press_modifiers(Modifiers::COMMAND, Key::P);
    harness.run();
    harness.get_all_by_role(Role::TextInput).last().unwrap().type_text("четыре");
    harness.run();
    shot(&mut harness, "palette");
    harness.key_press(Key::Enter);
    harness.run();
    assert!(harness.query_by_label_contains("Команда, кость").is_none(), "палитра закрылась");
    shot(&mut harness, "quad");
    // В каждом из четырёх видов что-то нарисовано, а выбор работает в главном.
    let place = at(&harness, [0.0, 2.6, 0.0]);
    let (x, y) = (place.x as u32, place.y as u32);
    assert!(x > 735 && y > 460, "главный вид — справа внизу: {x}, {y}");
    let image = harness.render().unwrap();
    for (x, y) in [(520, 260), (950, 260), (520, 660)] {
        let area =
            (0..60).flat_map(|dx| (0..60).map(move |dy| (dx * 3, dy * 3))).map(|(dx, dy)| image.get_pixel(x - 90 + dx, y - 90 + dy).0);
        assert!(area.collect::<std::collections::HashSet<_>>().len() > 3, "вид у ({x}, {y}) пуст");
    }
    drag(&mut harness, place, place);
    assert_eq!(harness.state().selected(List::Bodies), Some(0));
}

#[test]
fn soft_bodies_are_created_pinned_and_saved_in_version_two_one() {
    use pmx_doc::ops::List;
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("soft");
    let mut harness = open(&fixture.path, "soft");
    click(&mut harness, "Добавить");
    assert_eq!(harness.state().selected(List::SoftBodies), Some(0));
    pick(&mut harness, "Материал", "0: ткань");
    harness.get_all_by_label("ткань").last().unwrap().click();
    harness.run();
    click(&mut harness, "Поднять версию модели до 2.1");
    let ctx = harness.ctx.clone();
    harness.state_mut().select(List::Materials, Some(0));
    assert!(harness.state_mut().run_command("Вершины выбранных материалов", &ctx));
    harness.run();
    assert_eq!(harness.state().selected_vertices(), [0, 1, 2]);
    harness.get_by_label("Мягкие тела").click();
    harness.run();
    click(&mut harness, "Закрепить выбранные вершины");
    shot(&mut harness, "soft");
    let p = pmx(&harness);
    assert_eq!((p.soft_bodies[0].material, p.soft_bodies[0].pins.as_slice(), p.header.version), (0, &[0, 1, 2][..], 2.1));
    let file = fixture.dir.join("мягкая.pmx");
    assert!(harness.state_mut().save_as(file.clone()));
    assert_eq!(Pmx::load(&file).unwrap().soft_bodies, pmx(&harness).soft_bodies);
}

#[test]
fn the_model_goes_out_to_other_formats_and_comes_back() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("formats");
    let mut harness = open(&fixture.path, "info");
    for name in ["а.obj", "б.x", "в.pmd"] {
        let file = fixture.dir.join(name);
        assert!(harness.state_mut().export(file.clone()), "{name}: {:?}", harness.state().last_error());
        let back = open(&file, "info");
        assert_eq!((pmx(&back).faces.len(), pmx(&back).materials.len()), (6, 2), "{name}");
        assert!(back.state().document().unwrap().path().is_none(), "{name}: сохранится новым файлом PMX");
    }
    assert!(!harness.state_mut().export(fixture.dir.join("г.zzz")));
}

#[test]
fn poses_are_typed_in_mirrored_and_become_morphs() {
    use pmx_doc::ops::List;
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("pose-numbers", |p| {
        for (name, x) in [("左腕", 2.0), ("右腕", -2.0)] {
            p.bones.push(Bone { name: name.into(), parent: 0, position: [x, 6.0, 0.0], ..Bone::default() });
        }
    });
    let mut harness = open(&fixture.path, "bones");
    harness.state_mut().set_physics(false);
    harness.state_mut().enter_pose();
    harness.state_mut().select(List::Bones, Some(2));
    harness.state_mut().set_pose(2, [1.0, 0.5, 0.25], [0.0, 0.0, 0.6, 0.8]);
    harness.run();
    assert!(harness.query_by_label("Поза кости «左腕»").is_some());
    shot(&mut harness, "pose_numbers");
    click(&mut harness, "Передать парной кости");
    assert_eq!(harness.state().pose_of(3), Some(([-1.0, 0.5, 0.25], [0.0, 0.0, -0.6, 0.8])));
    // Отражение всей позы меняет стороны местами; дважды отражённая поза — та же.
    harness.state_mut().set_pose(3, [0.0; 3], [0.0, 0.0, 0.0, 1.0]);
    harness.state_mut().mirror_pose(false);
    assert_eq!(harness.state().pose_of(3).unwrap().0, [-1.0, 0.5, 0.25]);
    assert_eq!(harness.state().pose_of(2).unwrap().0, [0.0; 3]);
    harness.state_mut().morph_from_pose();
    harness.run();
    let MorphOffsets::Bone(rows) = &pmx(&harness).morphs[1].offsets else { panic!("ожидался костный морф") };
    assert_eq!((rows.len(), rows[0].bone, rows[0].translation), (1, 3, [-1.0, 0.5, 0.25]));
}

#[test]
fn settings_change_the_look_hide_modules_and_are_written_down() {
    use pmx_app::settings::{Module, Settings, Theme};
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("settings");
    let file = fixture.dir.join("settings.json");
    // Знакомство уже пройдено: его окно закрыло бы середину экрана.
    Settings { welcomed: true, ..Settings::default() }.save(&file).unwrap();
    let launch = Launch { model: Some(fixture.path.clone()), settings: Some(file.clone()), ..Launch::default() };
    let mut harness = Harness::builder()
        .with_size([1510.0, 890.0])
        // Таблица свойств подбирает ширину столбцов за несколько кадров.
        .with_max_steps(12)
        .with_context_setup(|ctx| ctx.add_font_provider(Arc::new(egui_system_font_provider::SystemFontProvider::new())))
        .wgpu_setup(eframe::egui_wgpu::WgpuSetupCreateNew::without_display_handle().into())
        .build_eframe(|cc| App::new(cc, launch).expect("редактор не запустился"));
    for _ in 0..1000 {
        harness.step();
        if !harness.state().is_loading() {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    harness.run_steps(3);
    assert_eq!(Settings::load(&file).recent, std::slice::from_ref(&fixture.path), "открытый файл попал в недавние");
    assert!(harness.query_by_label("Плагины").is_some());
    let next = Settings { theme: Theme::Light, off: vec![Module::Plugins, Module::Morphs], ..Settings::load(&file) };
    let ctx = harness.ctx.clone();
    harness.state_mut().change_settings(next.clone(), &ctx);
    harness.run_steps(3);
    assert!(harness.query_by_label("Плагины").is_none(), "выключенная часть исчезла из меню");
    assert!(!harness.state_mut().run_command("Консоль сценариев…", &ctx));
    let written = Settings::load(&file);
    assert_eq!((written.theme, written.off.as_slice()), (Theme::Light, &[Module::Plugins, Module::Morphs][..]));
    if let Some(dir) = std::env::var_os("PMX_UI_SHOTS") {
        harness.render().unwrap().save(Path::new(&dir).join("light.png")).unwrap();
    }
}

/// Ткань в режиме позы падает у всех на глазах, а сама модель остаётся прежней.
#[test]
fn cloth_falls_in_the_window_without_touching_the_model() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("cloth", |p| {
        p.header.version = 2.1;
        p.soft_bodies.push(pmx::SoftBody { name: "ткань".into(), material: 0, ..pmx::SoftBody::default() });
        p.soft_bodies.push(pmx::SoftBody { name: "кожа".into(), material: 1, ..pmx::SoftBody::default() });
    });
    let mut harness = open(&fixture.path, "bones");
    let ctx = harness.ctx.clone();
    assert!(harness.state_mut().run_command("Режим позы", &ctx));
    harness.run_steps(2);
    let before = pmx(&harness).clone();
    // Верх красного треугольника у левого края: стоять ему не на чем.
    let top = |harness: &mut Harness<'_, App>| {
        let image = harness.render().unwrap();
        let red = image.enumerate_pixels().filter(|(x, _, p)| (600..800).contains(x) && p[0] > 200 && p[2] < 50);
        red.map(|(_, y, _)| y).min().unwrap_or(u32::MAX)
    };
    let standing = top(&mut harness);
    harness.run_steps(60);
    let fallen = top(&mut harness);
    shot(&mut harness, "cloth");
    assert!(standing < 300 && fallen > standing + 90, "верх ткани был на {standing}, стал на {fallen}");
    assert_eq!(*pmx(&harness), before);
}

/// Архив из одного файла без сжатия, имя — в Shift-JIS, как в японских раздачах.
fn stored_zip(files: &[(&[u8], &[u8])]) -> Vec<u8> {
    let crc = |data: &[u8]| {
        !data.iter().fold(!0u32, |crc, b| (0..8).fold(crc ^ u32::from(*b), |c, _| if c & 1 != 0 { c >> 1 ^ 0xEDB8_8320 } else { c >> 1 }))
    };
    let (mut out, mut table) = (Vec::new(), Vec::new());
    for (name, content) in files {
        let (at, size) = (out.len() as u32, (content.len() as u32).to_le_bytes());
        let mut common = vec![20, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        common.extend(crc(content).to_le_bytes());
        common.extend(size);
        common.extend(size);
        common.extend((name.len() as u16).to_le_bytes());
        common.extend([0, 0]);
        out.extend([b"PK\x03\x04".as_slice(), &common, name, content].concat());
        table.extend([b"PK\x01\x02\x14\x00".as_slice(), &common, &[0; 10], &at.to_le_bytes(), name].concat());
    }
    let (at, size, count) = (out.len() as u32, table.len() as u32, (files.len() as u16).to_le_bytes());
    out.extend(table);
    out.extend([b"PK\x05\x06\0\0\0\0".as_slice(), &count, &count, &size.to_le_bytes(), &at.to_le_bytes(), &[0, 0]].concat());
    out
}

fn wait(harness: &mut Harness<'_, App>) {
    for _ in 0..1000 {
        harness.step();
        if !harness.state().is_loading() {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    harness.run_steps(3);
}

#[test]
fn a_model_opens_straight_from_a_zip_with_japanese_names() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("zip");
    let model = fs::read(&fixture.path).unwrap();
    // «モデル.pmx» и «服.pmx» в Shift-JIS.
    let (first, second) = (b"\x83\x82\x83\x66\x83\x8B.pmx".as_slice(), b"\x95\x9E.pmx".as_slice());
    let one = fixture.dir.join("один.zip");
    fs::write(&one, stored_zip(&[(first, &model)])).unwrap();
    let mut harness = open(&one, "сведения");
    assert_eq!(harness.state().document().unwrap().path(), Some(fixture.dir.join("один").join("モデル.pmx").as_path()));
    assert_eq!(pmx(&harness), &pmx_of(&fixture));

    // Моделей две: программа спрашивает, какую открыть.
    let two = fixture.dir.join("два.zip");
    fs::write(&two, stored_zip(&[(first, &model), (second, &model)])).unwrap();
    let ctx = harness.ctx.clone();
    harness.state_mut().open(two, &ctx);
    wait(&mut harness);
    shot(&mut harness, "zip");
    harness.get_by_label("服.pmx").click();
    harness.run_steps(3);
    wait(&mut harness);
    assert_eq!(harness.state().document().unwrap().path(), Some(fixture.dir.join("два").join("服.pmx").as_path()));

    harness.state_mut().open(fixture.dir.join("нет.rar"), &ctx);
    wait(&mut harness);
    assert!(harness.state().last_error().is_some_and(|e| e.contains("распакуйте")));
}

#[test]
fn edits_lost_in_a_crash_come_back_from_the_spare_copy() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("recovery");
    let copy = fixture.path.with_extension("autosave.pmx");
    let mut newer = sample_model();
    newer.info.name = "после сбоя".into();
    newer.vertices.truncate(3);
    newer.faces.truncate(3);
    newer.materials.truncate(1);
    std::thread::sleep(Duration::from_millis(50));
    newer.save(&copy).unwrap();

    let mut harness = open(&fixture.path, "сведения");
    shot(&mut harness, "recovery");
    click(&mut harness, "Вернуть правки");
    assert_eq!(pmx(&harness).info.name, "после сбоя");
    assert!(is_dirty(&harness) && copy.is_file(), "пока не сохранено, копия остаётся");
    undo(&mut harness);
    assert_eq!(pmx(&harness).info.name, "образец", "возврат копии можно отменить");
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Y);
    harness.run();
    harness.key_press_modifiers(Modifiers::COMMAND, Key::S);
    harness.run();
    assert_eq!(pmx_of(&fixture).info.name, "после сбоя");
    assert!(!copy.exists(), "после сохранения копия не нужна");

    // Копия старше модели — не повод для вопроса.
    newer.save(&copy).unwrap();
    std::thread::sleep(Duration::from_millis(50));
    newer.save(&fixture.path).unwrap();
    let harness = open(&fixture.path, "сведения");
    assert!(harness.query_by_label("Вернуть правки").is_none());
}

#[test]
fn a_lost_texture_is_found_in_the_model_folder() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("lost", |p| {
        p.textures = vec!["C:\\чужая\\папка\\Ткань.png".into()];
        p.materials[0].texture = 0;
    });
    fs::create_dir_all(fixture.dir.join("tex")).unwrap();
    image::save_buffer(fixture.dir.join("tex/ткань.png"), &[0, 255, 0, 255].repeat(4), 2, 2, image::ColorType::Rgba8).unwrap();
    let mut harness = open(&fixture.path, "текстуры");
    let ctx = harness.ctx.clone();
    assert!(harness.state_mut().run_command("Найти потерянные текстуры", &ctx));
    harness.run();
    assert_eq!(pmx(&harness).textures, ["tex\\ткань.png"]);
}

fn run(harness: &mut Harness<'_, App>, command: &str) {
    let ctx = harness.ctx.clone();
    assert!(harness.state_mut().run_command(command, &ctx), "команда «{command}» недоступна");
    harness.run();
}

/// Включить расположение старого редактора.
fn legacy(harness: &mut Harness<'_, App>) {
    harness.state_mut().join_windows(true);
    run(harness, "Вид как в PMX Editor");
}

/// Щёлкнуть мимо модели: клавиши теперь относятся к 3D-окну.
fn in_view(harness: &mut Harness<'_, App>) {
    let empty = at(harness, [-7.0, 5.0, 0.0]);
    drag(harness, empty, empty);
}

/// Delete в 3D-окне убирает кости, тела и соединения, Shift+Delete — вершины; оба с вопросом, как в PMX Editor.
#[test]
fn delete_in_the_old_view_asks_first() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("удаление");
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    let before = pmx(&harness).clone();
    // Щелчок в 3D-виде: клавиши теперь относятся к нему.
    let place = at(&harness, [-9.0, 14.0, 0.0]);
    let point = |h: &mut Harness<'_, App>| {
        clicks(h, place, 1, Modifiers::NONE, eframe::egui::PointerButton::Primary);
        h.run();
    };
    point(&mut harness);
    run(&mut harness, "Работать с костями");
    run(&mut harness, "Работать с телами");
    harness.state_mut().select(List::Bones, Some(1));
    harness.state_mut().select(List::Bodies, Some(0));
    harness.state_mut().select(List::Joints, Some(0));
    harness.run();
    // Вершины не выбраны: Shift+Delete ни о чём не спрашивает.
    harness.key_press_modifiers(Modifiers::SHIFT, Key::Delete);
    harness.run();
    assert!(harness.query_by_role_and_label(Role::Button, "Нет").is_none());
    harness.key_press(Key::Delete);
    harness.run();
    assert!(harness.query_by_label_contains("Вы действительно хотите удалить выбранные объекты?").is_some());
    shot(&mut harness, "delete_objects");
    press(&mut harness, Role::Button, "Нет");
    assert_eq!(*pmx(&harness), before);
    harness.key_press(Key::Delete);
    harness.run();
    press(&mut harness, Role::Button, "Да");
    let p = pmx(&harness);
    assert_eq!((p.bones.len(), p.rigid_bodies.len()), (before.bones.len() - 1, before.rigid_bodies.len() - 1));
    assert_eq!(p.vertices.len(), before.vertices.len());
    assert!(harness.state().selected_all(List::Bones).is_empty());
    // Второе нажатие уже ни к чему не относится, а отменяется всё одним шагом.
    harness.key_press(Key::Delete);
    harness.run();
    assert!(harness.query_by_role_and_label(Role::Button, "Нет").is_none());
    undo(&mut harness);
    assert_eq!(*pmx(&harness), before);

    run(&mut harness, "Выбрать всё");
    harness.key_press_modifiers(Modifiers::SHIFT, Key::Delete);
    harness.run();
    assert!(harness.query_by_label_contains("Удалить выбранную вершину?\n(Всё относящееся будет также удалено)").is_some());
    shot(&mut harness, "delete_vertices");
    press(&mut harness, Role::Button, "Да");
    assert!(pmx(&harness).vertices.is_empty() && pmx(&harness).faces.is_empty());
    assert_eq!(pmx(&harness).bones.len(), before.bones.len());
    undo(&mut harness);
    assert_eq!(*pmx(&harness), before);
}

#[test]
fn a_debug_archive_holds_the_model_with_its_edits() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("архив", |p| p.textures.push("tex\\нет.png".into()));
    let mut harness = open(&fixture.path, "bones");
    let before = harness.state().document().unwrap().pmx().bones.len();
    let broken = fixture.dir.join("битая.pmx");
    std::fs::write(&broken, "не модель").unwrap();
    click(&mut harness, "Добавить");
    let (ctx, count) = (harness.ctx.clone(), harness.state().document().unwrap().pmx().bones.len());
    assert_eq!(count, before + 1);
    harness.state_mut().load_motion(broken.clone());
    run(&mut harness, "Собрать архив для отладки…");
    let until = |harness: &mut Harness<App>, label: &str| {
        for _ in 0..400 {
            harness.step();
            if harness.query_by_label_contains(label).is_some() {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("нет надписи «{label}»");
    };
    until(&mut harness, "Сохранить архив");
    let archive = fixture.dir.join("архив.zip");
    harness.state_mut().save_archive(archive.clone(), &ctx);
    until(&mut harness, "Архив записан");
    let data = std::fs::read(&archive).unwrap();
    let all = mmd_format::zip::entries(&data).unwrap();
    let find = |end: &str| {
        let entry = all.iter().find(|e| e.name.ends_with(end)).unwrap_or_else(|| panic!("нет {end}: {all:?}"));
        mmd_format::zip::read(&data, entry).unwrap()
    };
    assert_eq!(mmd_format::pmx::Pmx::from_bytes(&find("(now).pmx")).unwrap().bones.len(), count);
    assert_eq!(find("битая.pmx"), "не модель".as_bytes());
    let name = fixture.path.file_name().unwrap().to_str().unwrap();
    assert_eq!(find(name), std::fs::read(&fixture.path).unwrap(), "файл с диска — как был");
    assert!(String::from_utf8(find("report.txt")).unwrap().contains("нет.png"));
}

#[test]
fn the_old_layout_has_the_old_menus_tabs_and_keys() {
    use pmx_doc::ops::List;
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("legacy", |p| p.vertices[0].position[2] += 3.0);
    let mut harness = open(&fixture.path, "info");
    legacy(&mut harness);
    shot(&mut harness, "legacy");
    for title in ["Полигоны", "Каркасы", "Привязки", "3D: Инфо"] {
        assert!(harness.query_all_by_label(title).next().is_some(), "нет «{title}»");
    }
    // Клавиши включают виды объектов независимо от вкладки: V вершины уже включены, B добавляет кости.
    let place = at(&harness, [0.0, 8.0, 0.0]);
    in_view(&mut harness);
    harness.key_press(Key::B);
    harness.run();
    drag(&mut harness, place, place);
    assert_eq!(harness.state().selected(List::Bones), Some(1), "кость выбрана щелчком при открытой вкладке «Инфо»");
    // Вершины и кости — одной рамкой.
    let (low, high) = (at(&harness, [-6.0, -1.0, 0.0]), at(&harness, [6.0, 11.0, 0.0]));
    drag(&mut harness, low, high);
    assert_eq!(harness.state().selected_vertices().len(), 4);
    shot(&mut harness, "legacy_selected");
    // Ctrl+N в 3D-виде — «выбрать ближайшие», а не «создать»: выбранного стало меньше, модель на месте.
    let model_before = harness.state().document().unwrap().path().map(std::path::Path::to_owned);
    harness.key_press_modifiers(Modifiers::COMMAND, Key::N);
    harness.run();
    assert!(harness.state().selected_vertices().len() < 4);
    assert_eq!(harness.state().document().unwrap().path().map(std::path::Path::to_owned), model_before);
    run(&mut harness, "Выбрать всё");
    // Меню 3D-окна: удаление объекта касается того, что выбирали в 3D-виде.
    menu(&mut harness, "3D: Правка", "Инвертировать выделение");
    assert!(harness.state().selected_vertices().is_empty());
}

fn right_click(harness: &mut Harness<'_, App>, label: &str) {
    harness.get_by_label(label).click_secondary();
    harness.run();
}

fn command_key(harness: &mut Harness<'_, App>, key: Key) {
    harness.key_press_modifiers(Modifiers::COMMAND, key);
    harness.run();
}

#[test]
fn old_lists_have_their_own_menus_and_keys() {
    use pmx_doc::ops::List;
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("старые-списки", |p| p.bones[1].parent = 0);
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    let names = |h: &Harness<App>| pmx(h).bones.iter().map(|b| b.name.clone()).collect::<Vec<_>>();

    // Пока в список не щёлкнули, его клавиши не действуют; потом Ctrl+D — копия кости, а не что-то своё у окна.
    let before = names(&harness);
    harness.get_by_label("1 : голова").click();
    harness.run();
    command_key(&mut harness, Key::R);
    assert_eq!(names(&harness).len(), before.len() + 1);
    assert_eq!(names(&harness).last().unwrap(), "голова");
    undo(&mut harness);
    assert_eq!(names(&harness), before);

    // То же из меню правой кнопки, в подменю «Добавить».
    right_click(&mut harness, "1 : голова");
    shot(&mut harness, "legacy_bone_menu");
    harness.get_by_role_and_label(Role::Button, "Удалить").click();
    harness.run();
    assert_eq!(names(&harness), ["центр"]);
    undo(&mut harness);

    // Двойной щелчок по имени родителя ведёт к нему, Ctrl+Q — обратно.
    harness.get_by_label("1 : голова").click();
    harness.run();
    let link = harness.get_by_role_and_label(Role::Link, "Перейти: центр").rect().center();
    double_click(&mut harness, link);
    harness.run();
    assert_eq!(harness.state().selected(List::Bones), Some(0));
    run(&mut harness, "Вернуться после перехода");
    assert_eq!(harness.state().selected(List::Bones), Some(1));
}

#[test]
fn a_row_of_numbers_and_the_gizmo_have_menus() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("меню-полей");
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    let place = |h: &Harness<App>, bone: usize| pmx(h).bones[bone].position;
    harness.get_by_label("1 : голова").click();
    harness.run();
    // Меню — у подписи ряда, а не у самих полей.
    harness.get_by_label("Поз.:").click_secondary();
    harness.run();
    click(&mut harness, "Копировать");
    harness.get_by_label("0 : центр").click();
    harness.run();
    harness.get_by_label("Поз.:").click_secondary();
    harness.run();
    click(&mut harness, "Вставить вектор");
    assert_eq!(place(&harness, 0), place(&harness, 1));
    undo(&mut harness);

    // Три числа из чужого текста: через запятую и в скобках. Запятая в одном числе — дробь.
    for (text, wanted) in [("(1, 2.5, 3)", [1.0, 2.5, 3.0]), ("4 5 6", [4.0, 5.0, 6.0]), ("7,5", [7.5, 5.0, 6.0])] {
        harness.get_by_role_and_label(Role::TextInput, "Позиция X").focus();
        harness.run();
        harness.event(eframe::egui::Event::Paste(text.to_owned()));
        harness.run();
        assert_eq!(place(&harness, 0), wanted, "{text}");
    }

    // Правый щелчок по рукоятке у выбранной кости.
    harness.get_by_label("1 : голова").click();
    harness.run();
    in_view(&mut harness);
    harness.key_press(Key::B);
    harness.run();
    for row in ["0 : центр", "1 : голова"] {
        harness.get_by_label(row).click();
        harness.run();
    }
    let ctx = harness.ctx.clone();
    // Выбор в списке ручку не показывает: она появляется по выбору в виде и по своей кнопке.
    for _ in 0..2 {
        assert!(harness.state_mut().run_command("Показывать манипулятор", &ctx));
        harness.run();
    }
    let handle = at(&harness, place(&harness, 1));
    click_with(&mut harness, handle, 1, Modifiers::NONE);
    shot(&mut harness, "legacy_gizmo_menu");
    click(&mut harness, "Скрыть");
    click_with(&mut harness, handle, 1, Modifiers::NONE);
    assert!(harness.query_by_label("Скрыть").is_none(), "без рукоятки нет и меню");
    assert!(harness.state_mut().run_command("Показывать манипулятор", &ctx));
}

#[test]
fn copied_numbers_fill_a_group_morph() {
    use mmd_format::pmx::{GroupOffset, Morph, MorphOffsets, MorphPanel};
    let Some(_gpu) = gpu_slot() else { return };
    let morph = |name: &str, offsets| Morph { name: name.into(), name_en: String::new(), panel: MorphPanel::Other, offsets };
    let fixture = Fixture::with("номера-морфов", |p| {
        p.morphs = vec![
            morph("а", MorphOffsets::Vertex(Vec::new())),
            morph("б", MorphOffsets::Vertex(Vec::new())),
            morph("группа", MorphOffsets::Group(vec![GroupOffset { morph: 0, ratio: 0.5 }])),
        ];
    });
    let mut harness = open(&fixture.path, "morphs");
    legacy(&mut harness);
    let row = |h: &Harness<App>, name: &str| {
        h.get_all_by_role(Role::ListBoxOption).filter_map(|n| n.accesskit_node().label()).find(|l| l.contains(name)).unwrap()
    };
    let second = row(&harness, "б");
    harness.get_by_label(&second).click();
    harness.run();
    command_key(&mut harness, Key::X);
    let group = row(&harness, "группа");
    harness.get_by_label(&group).click();
    harness.run();
    let offset = row(&harness, "0 : 0");
    harness.get_by_label(&offset).click();
    harness.run();
    let targets = |h: &Harness<App>| match &pmx(h).morphs[2].offsets {
        MorphOffsets::Group(v) => v.iter().map(|o| (o.morph, o.ratio)).collect::<Vec<_>>(),
        _ => panic!("не группа"),
    };
    // Ctrl+V во втором списке ставит скопированный морф, Ctrl+D повторяет выбранную строку.
    command_key(&mut harness, Key::V);
    harness.run();
    assert_eq!(targets(&harness), [(0, 0.5), (1, 1.0)]);
    // После вставки ничего не выбрано: повторять нечего, пока строку не выберут снова.
    command_key(&mut harness, Key::D);
    harness.run();
    assert_eq!(targets(&harness), [(0, 0.5), (1, 1.0)]);
    harness.get_by_label(&offset).click();
    harness.run();
    command_key(&mut harness, Key::D);
    harness.run();
    assert_eq!(targets(&harness), [(0, 0.5), (0, 0.5), (1, 1.0)]);
}

#[test]
fn old_menu_actions_change_the_model() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("старые-действия");
    let mut harness = open(&fixture.path, "vertices");
    legacy(&mut harness);
    run(&mut harness, "Выбрать всё");
    run(&mut harness, "Вершины без контура");
    assert!(pmx(&harness).vertices.iter().all(|v| v.edge_scale == 0.0));
    run(&mut harness, "Сбросить все веса");
    press(&mut harness, Role::Button, "Да");
    assert!(pmx(&harness).vertices.iter().all(|v| matches!(v.skinning, mmd_format::pmx::Skinning::Bdef1 { bone: 0 })));
    // Копия в архиве переживает правки, а «Открыть» из архива — обычный шаг.
    run(&mut harness, "Отложить в архив");
    let kept = pmx(&harness).clone();
    run(&mut harness, "Обычный контур вершин");
    assert!(pmx(&harness).vertices.iter().all(|v| v.edge_scale == 1.0));
    run(&mut harness, "Архив…");
    harness.run();
    shot(&mut harness, "legacy_archive");
    click(&mut harness, "Сменить");
    assert_eq!(*pmx(&harness), kept);
    undo(&mut harness);
    assert!(pmx(&harness).vertices.iter().all(|v| v.edge_scale == 1.0));
    // Версия — настройка записи, а не правка. Стёртая история.
    run(&mut harness, "Версия файла 2.1");
    assert_eq!(pmx(&harness).header.version, 2.0);
    run(&mut harness, "Стереть историю изменений…");
    harness.run();
    press(&mut harness, Role::Button, "Да");
    assert!(harness.state().document().unwrap().undo_label().is_none());
}

/// Набрать в поле формы. Щелчок выделяет прежнее, поэтому новое его заменяет.
fn fill(harness: &mut Harness<'_, App>, name: &str, text: &str) {
    harness.get_by_role_and_label(Role::TextInput, name).focus();
    harness.run();
    harness.get_by_role_and_label(Role::TextInput, name).type_text(text);
    harness.run();
}

#[test]
fn the_old_form_edits_fields_at_every_letter() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("old-form");
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    harness.get_by_label("1 : голова").click();
    harness.run();
    let field = harness.get_by_role_and_label(Role::TextInput, "Позиция Y");
    assert_eq!(field.value().as_deref(), Some("8"));

    // Модель меняется сразу, и отменяется набранное по букве, как в PMX Editor.
    fill(&mut harness, "Позиция Y", "9");
    assert_eq!(pmx(&harness).bones[1].position, [0.0, 9.0, 0.0]);
    for letter in [",", "5"] {
        harness.get_by_role_and_label(Role::TextInput, "Позиция Y").type_text(letter);
        harness.run();
    }
    assert_eq!(pmx(&harness).bones[1].position, [0.0, 9.5, 0.0]);
    assert_eq!(harness.state().document().unwrap().undo_label(), Some("Позиция кости"));
    undo(&mut harness);
    assert_eq!(pmx(&harness).bones[1].position, [0.0, 9.0, 0.0]);
    undo(&mut harness);
    assert_eq!(pmx(&harness).bones[1].position, [0.0, 8.0, 0.0]);
    let field = harness.get_by_role_and_label(Role::TextInput, "Позиция Y");
    assert_eq!(field.value().as_deref(), Some("8"));

    // Не число значения не меняет.
    fill(&mut harness, "Позиция X", "кость");
    harness.key_press(Key::Enter);
    harness.run();
    assert_eq!(pmx(&harness).bones[1].position, [0.0, 8.0, 0.0]);
    fill(&mut harness, "Позиция X", "4");
    harness.key_press_modifiers(Modifiers::COMMAND, Key::S);
    harness.run();
    assert_eq!(pmx(&harness).bones[1].position, [4.0, 8.0, 0.0]);
    assert!(!is_dirty(&harness), "сохранилось вместе с набранным");

    // Щелчок по другой строке, пока курсор в поле: имя остаётся у прежней кости.
    fill(&mut harness, "Имя", "макушка");
    harness.get_by_label("0 : центр").click();
    harness.run();
    let names: Vec<&str> = pmx(&harness).bones.iter().map(|b| b.name.as_str()).collect();
    assert_eq!(names, ["центр", "макушка"]);
    assert_eq!(harness.state().selected(pmx_doc::ops::List::Bones), Some(0));
    undo(&mut harness);
    assert_eq!(pmx(&harness).bones[1].name, "голова");
    assert_eq!(harness.state().selected(pmx_doc::ops::List::Bones), Some(1), "отмена показывает изменённую кость");
    harness.get_by_label("0 : центр").click();
    harness.run();

    // EN показывает английские имена и в поле, и в списке.
    harness.get_by_label("EN").click();
    harness.run();
    fill(&mut harness, "Имя (англ.)", "center");
    harness.key_press(Key::Enter);
    harness.run();
    assert_eq!((pmx(&harness).bones[0].name.as_str(), pmx(&harness).bones[0].name_en.as_str()), ("центр", "center"));
    // Строки списка у старого редактора всегда на японском.
    assert!(harness.query_by_label("0 : центр").is_some());
    shot(&mut harness, "legacy_form");
}

#[test]
fn the_buttons_below_the_old_lists_keep_references() {
    use pmx_doc::ops::List;
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("old-lists", |p| p.materials.push(Material { name: "сталь".into(), ..p.materials[0].clone() }));
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    let press = |h: &mut Harness<'_, App>, name: &str| {
        h.get_by_role_and_label(Role::Button, name).click();
        h.run();
    };
    let names = |h: &Harness<'_, App>| pmx(h).bones.iter().map(|b| b.name.clone()).collect::<Vec<_>>();
    harness.get_by_label("1 : голова").click();
    harness.run();
    press(&mut harness, "Кости: В начало");
    assert_eq!(names(&harness), ["голова", "центр"]);
    assert_eq!((pmx(&harness).bones[0].parent, harness.state().selected(List::Bones)), (1, Some(0)));
    press(&mut harness, "Кости: В конец");
    assert_eq!((names(&harness), pmx(&harness).bones[1].parent), (vec!["центр".to_owned(), "голова".to_owned()], 0));
    press(&mut harness, "Кости: Добавить");
    assert_eq!(pmx(&harness).bones.len(), 3);
    press(&mut harness, "Кости: Удалить");
    assert_eq!(names(&harness), ["центр", "голова"]);

    // Второй список: состав рамки. Из него предлагают только то, чего нет ни в одной рамке.
    harness.get_by_label("Контроллеры").click();
    harness.run();
    harness.get_by_label("0 : [Root]").click();
    harness.run();
    // Пока кость не выбрана, добавлять нечего.
    harness.get_all_by_label("Добав.").last().unwrap().click();
    harness.run();
    assert_eq!(pmx(&harness).display_frames[0].items, [FrameItem::Bone(0)]);
    harness.get_by_role_and_label(Role::ComboBox, "Кость в рамку").click();
    harness.run();
    harness.get_all_by_label_contains("1 : голова").last().unwrap().click();
    harness.run();
    harness.get_all_by_label("Добав.").last().unwrap().click();
    harness.run();
    assert_eq!(pmx(&harness).display_frames[0].items, [FrameItem::Bone(0), FrameItem::Bone(1)]);
    shot(&mut harness, "legacy_frames");
    // Добавленное само не выбирается.
    harness.get_by_role_and_label(Role::ListBoxOption, "1 : B1 | голова").click();
    harness.run();
    press(&mut harness, "Состав рамки: В начало");
    assert_eq!(pmx(&harness).display_frames[0].items, [FrameItem::Bone(1), FrameItem::Bone(0)]);
    press(&mut harness, "Состав рамки: Удалить");
    assert_eq!(pmx(&harness).display_frames[0].items, [FrameItem::Bone(0)]);
}

#[test]
fn vertices_and_faces_are_picked_and_edited_in_the_old_form() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("old-vertices");
    let mut harness = open(&fixture.path, "vertices");
    legacy(&mut harness);
    harness.get_by_label("1 : (-5, 10, 0)").click();
    harness.run();
    harness.get_by_label("3 : (5, 0, 0)").click_modifiers(Modifiers::COMMAND);
    harness.run();
    assert_eq!(harness.state().selected_vertices(), [1, 3]);
    // Поля меняют все выбранные вершины.
    fill(&mut harness, "Толщина контура вершины", "0.5");
    harness.key_press(Key::Enter);
    harness.run();
    let widths: Vec<f32> = pmx(&harness).vertices.iter().map(|v| v.edge_scale).collect();
    assert_eq!((widths[1], widths[3]), (0.5, 0.5));
    assert!(widths[0] != 0.5 && widths[2] != 0.5);
    shot(&mut harness, "legacy_vertices");

    harness.get_by_label("Полигоны").click();
    harness.run();
    harness.get_by_label("0 : (0, 1, 2)").click();
    harness.run();
    assert_eq!(harness.state().selected_vertices(), [0, 1, 2]);
    harness.get_by_label("Инвертировать").click();
    harness.run();
    let face = pmx(&harness).faces[..3].to_vec();
    let turns = [[0, 2, 1], [2, 1, 0], [1, 0, 2]];
    assert!(turns.iter().any(|t| face == t), "порядок {face:?} не перевёрнут");
    assert_eq!(pmx(&harness).faces[3..], [0, 2, 3]);
}

#[test]
fn vertices_are_selected_with_every_tool_hidden_and_remembered() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("select-tools");
    let mut harness = open(&fixture.path, "vertices");
    let left = at(&harness, [-5.0, 0.0, 0.0]);
    let count = |h: &Harness<'_, App>| h.state().selected_vertices().len();

    run(&mut harness, "Выбор кругом");
    drag(&mut harness, left, left + eframe::egui::vec2(25.0, 0.0));
    assert_eq!(harness.state().selected_vertices(), [0], "круг взял только угол");
    run(&mut harness, "Показывать манипулятор");
    run(&mut harness, "Выбор кистью");
    let top = at(&harness, [-5.0, 10.0, 0.0]);
    drag(&mut harness, left, top);
    assert_eq!(harness.state().selected_vertices(), [0, 1], "кисть прошла по двум углам");
    run(&mut harness, "Вернуть прежний выбор");
    assert_eq!(harness.state().selected_vertices(), [0]);
    run(&mut harness, "Выбор по граням");
    let inside = at(&harness, [-2.0, 7.0, 0.0]);
    drag(&mut harness, inside, inside);
    assert_eq!(harness.state().selected_vertices(), [0, 1, 2]);

    // Набор помнит выбор и после того, как он снят.
    run(&mut harness, "Наборы выбора…");
    click(&mut harness, "Запомнить выбранное");
    run(&mut harness, "Снять выбор");
    assert_eq!(count(&harness), 0);
    shot(&mut harness, "sets");
    click(&mut harness, "Набор 1");
    assert_eq!(count(&harness), 3);
    let file = fixture.dir.join("sets.json");
    harness.state_mut().save_sets(&file);
    harness.state_mut().load_sets(&file);
    harness.run();
    assert_eq!(harness.query_all_by_label("Набор 1").count(), 2, "наборы из файла добавились к имеющимся");
    run(&mut harness, "Наборы выбора…");

    // Скрытое не рисуется и не выбирается, а модель остаётся прежней.
    let colour = |h: &mut Harness<'_, App>, p: eframe::egui::Pos2| h.render().unwrap().get_pixel(p.x as u32, p.y as u32).0;
    run(&mut harness, "Снять выбор");
    let before = colour(&mut harness, inside);
    drag(&mut harness, inside, inside);
    run(&mut harness, "Скрыть выбранное");
    assert_ne!(colour(&mut harness, inside), before, "грань скрыта");
    run(&mut harness, "Выбрать всё");
    run(&mut harness, "Показать всё скрытое");
    assert_eq!(*pmx(&harness), pmx_of(&fixture));
    assert!(!is_dirty(&harness));
}

#[test]
fn objects_are_placed_by_numbers_and_faces_and_bones_are_built_with_clicks() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("place");
    let mut harness = open(&fixture.path, "bones");
    harness.state_mut().select(pmx_doc::ops::List::Bones, Some(1));
    run(&mut harness, "Параметры объекта…");
    shot(&mut harness, "object");
    click(&mut harness, "Запомнить место");
    harness.state_mut().select(pmx_doc::ops::List::Bones, Some(0));
    harness.run();
    click(&mut harness, "Поставить туда");
    assert_eq!(pmx(&harness).bones[0].position, [0.0, 8.0, 0.0]);
    undo(&mut harness);
    run(&mut harness, "Параметры объекта…");

    run(&mut harness, "Построение щелчками…");
    let (first, second, third) = (at(&harness, [-5.0, 0.0, 0.0]), at(&harness, [5.0, 0.0, 0.0]), at(&harness, [0.0, -1.0, 0.0]));
    for place in [first, second, third] {
        drag(&mut harness, place, place);
    }
    shot(&mut harness, "build");
    let made = pmx(&harness);
    assert_eq!((made.vertices.len(), made.triangle_count()), (5, 3), "две готовые вершины взяты, третья поставлена");
    assert_eq!(made.materials.iter().map(|m| m.index_count).sum::<i32>() as usize, made.faces.len());
    let bones = made.bones.len();
    click(&mut harness, "Кости цепочкой: каждый щелчок — следующая кость");
    for place in [first, second] {
        drag(&mut harness, place, place);
    }
    let made = pmx(&harness);
    assert_eq!(made.bones.len(), bones + 2);
    assert_eq!((made.bones[bones + 1].parent, made.bones[bones].tail_bone), (bones as i32, bones as i32 + 1));
}

#[test]
fn keys_buttons_and_panels_are_arranged_by_the_person() {
    use pmx_app::settings::Settings;
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("customize");
    let mut harness = open(&fixture.path, "vertices");
    run(&mut harness, "Настройка интерфейса…");
    shot(&mut harness, "customize_panels");
    click(&mut harness, "Клавиши");
    // Новое сочетание забирают у прежнего владельца.
    click(&mut harness, "Клавиши: Создать");
    harness.key_press_modifiers(Modifiers::COMMAND, Key::S);
    harness.run();
    shot(&mut harness, "customize_keys");
    assert_eq!((harness.state().keys_of("Создать"), harness.state().keys_of("Сохранить")), ("Ctrl+S", ""));
    click(&mut harness, "Вернуть все обычные клавиши");
    assert_eq!(harness.state().keys_of("Сохранить"), "Ctrl+S");
    click(&mut harness, "Кнопки");
    shot(&mut harness, "customize_buttons");
    let ctx = harness.ctx.clone();
    let next = Settings {
        toolbar: Some(vec!["Выход".to_owned(), String::new(), "Нож".to_owned()]),
        show_view_tools: false,
        layouts: {
            let mut layouts = pmx_app::layouts::Layouts::default();
            layouts.current = "#watch".into();
            layouts
        },
        ..Settings::default()
    };
    harness.state_mut().change_settings(next, &ctx);
    harness.run();
    assert!(harness.query_by_label("Кнопка: Выход").is_some() && harness.query_by_label("Кнопка: Сохранить").is_none());
    assert!(harness.query_by_label("Поиск по имени").is_none());
    click(&mut harness, "Мышь");
    shot(&mut harness, "customize_mouse");
}

#[test]
fn tool_windows_open_and_their_actions_change_the_model() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("tools");
    let mut harness = open(&fixture.path, "vertices");
    run(&mut harness, "Объёмный текст…");
    shot(&mut harness, "text");
    if harness.query_by_label("Шрифт не выбран").is_none() {
        let before = pmx(&harness).vertices.len();
        click(&mut harness, "Создать текст");
        assert_eq!(harness.state().last_error(), None);
        assert!(pmx(&harness).vertices.len() > before);
        assert!(pmx::check(pmx(&harness)).iter().all(|i| i.severity < pmx::Severity::Error));
        undo(&mut harness);
    }
    // Из копии той же модели берётся только отмеченное.
    let other = fixture.dir.join("копия.pmx");
    let mut copy = pmx_of(&fixture);
    copy.vertices.iter_mut().for_each(|v| (v.uv, v.position) = ([0.25, 0.75], [9.0; 3]));
    copy.save(&other).unwrap();
    harness.state_mut().stage_take(other);
    harness.run();
    shot(&mut harness, "take");
    click(&mut harness, "Взять");
    assert!(pmx(&harness).vertices.iter().all(|v| v.uv == [0.25, 0.75] && v.position != [9.0; 3]));

    run(&mut harness, "Выбрать всё");
    run(&mut harness, "Развёртка с вида");
    let uvs: Vec<_> = pmx(&harness).vertices.iter().map(|v| v.uv).collect();
    assert!(
        near([uvs[0][0], uvs[0][1], 0.0], [0.0, 1.0, 0.0], 0.02) && near([uvs[2][0], uvs[2][1], 0.0], [1.0, 0.0, 0.0], 0.02),
        "{uvs:?}"
    );
    run(&mut harness, "Собрать в одну вершину");
    assert_eq!(pmx(&harness).vertices.len(), 1);
    undo(&mut harness);
    undo(&mut harness);
    for command in
        ["Параметры отображения…", "Маскировка…", "Параметры выбора…", "Просмотр текстуры…", "Показывать рёбра", "Показывать нормали"]
    {
        run(&mut harness, command);
    }
    shot(&mut harness, "windows");
    assert_eq!(harness.state().last_error(), None);
}

/// Новый вид: режимы над 3D-видом, свойства справа, «где используется», поиск объектов и вид без панелей.
#[test]
fn the_new_view_switches_modes_and_follows_links() {
    use pmx_doc::ops::List;
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("modern");
    let mut harness = open(&fixture.path, "info");

    // Режим меняет раздел слева; «Вес» отличается от «Вершин» только кистью.
    click(&mut harness, "Режим: Вес");
    assert!(harness.query_by_label("Кисть: Сглаживать").is_some(), "полоса кисти показана");
    click(&mut harness, "Вес кости голова");
    click(&mut harness, "Выбрать все");
    assert!(harness.query_by_label("Вес: центр — 1.00").is_some(), "веса выбранных вершин показаны полосками");
    shot(&mut harness, "modern_weight");
    // Поверхность закрашена весом: у кости «голова» здесь его нет, у «центра» — полный.
    let paint = |harness: &mut Harness<'_, App>| harness.render().unwrap().get_pixel(785, 560).0;
    let cold = paint(&mut harness);
    assert!(cold[2] < 160, "без веса поверхность тёмная, получено {cold:?}");
    click(&mut harness, "Вес кости центр");
    let hot = paint(&mut harness);
    assert!(hot[0] > 180 && hot[2] < 90, "полный вес — красный, получено {hot:?}");
    click(&mut harness, "Режим: Вершины");
    assert!(harness.query_by_label("Кисть: Сглаживать").is_none(), "обычный режим вершин кисть убирает");

    // От кости — к тем, кто на неё ссылается.
    click(&mut harness, "Режим: Кости");
    harness.get_all_by_label("голова").next().unwrap().click();
    harness.run();
    assert_eq!(harness.state().selected(List::Bones), Some(1));
    shot(&mut harness, "modern_bone");
    click(&mut harness, "Используют: тела");
    let body = harness.state().selected(List::Bodies).expect("тело кости выбрано");
    assert_eq!(pmx(&harness).rigid_bodies[body].bone, 1);
    assert!(harness.query_by_label(&format!("Тело №{body}")).is_some(), "открылись свойства тела");
    assert!(!is_dirty(&harness), "переходы модель не меняют");

    // Поиск находит не только команды, но и объекты.
    harness.key_press_modifiers(Modifiers::COMMAND, Key::P);
    harness.run();
    harness.get_all_by_role(Role::TextInput).last().unwrap().type_text("кожа");
    harness.run();
    shot(&mut harness, "modern_palette");
    harness.key_press(Key::Enter);
    harness.run();
    assert_eq!(harness.state().selected(List::Materials), Some(1));
    shot(&mut harness, "modern_material");

    // Только 3D-вид — и обратно.
    let ctx = harness.ctx.clone();
    assert!(harness.state_mut().run_command("Только 3D-вид", &ctx));
    harness.run_steps(3);
    assert!(harness.query_by_label("Материал №1").is_none(), "панели спрятаны");
    shot(&mut harness, "modern_bare");
    assert!(harness.state_mut().run_command("Только 3D-вид", &ctx));
    harness.run_steps(3);
    assert!(harness.query_by_label("Материал №1").is_some());
}

/// Окно знакомства показывается один раз, а ответы в нём действуют сразу.
#[test]
fn the_first_run_window_sets_the_layout_and_keys() {
    use pmx_app::settings::{KeySet, Layout, Settings};
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("welcome");
    let file = fixture.dir.join("settings.json");
    let start = || {
        let launch = Launch { model: Some(fixture.path.clone()), settings: Some(file.clone()), ..Launch::default() };
        let mut harness = Harness::builder()
            .with_size([1510.0, 890.0])
            .with_max_steps(12)
            .with_context_setup(|ctx| ctx.add_font_provider(Arc::new(egui_system_font_provider::SystemFontProvider::new())))
            .wgpu_setup(eframe::egui_wgpu::WgpuSetupCreateNew::without_display_handle().into())
            .build_eframe(|cc| App::new(cc, launch).expect("редактор не запустился"));
        for _ in 0..1000 {
            harness.step();
            if !harness.state().is_loading() {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        harness.run_steps(3);
        harness
    };
    let mut harness = start();
    assert!(harness.query_by_label("Начать работу").is_some(), "при первом запуске окно открыто");
    shot(&mut harness, "welcome");
    harness.get_by_label("Выбрать прежний вид").click();
    harness.run_steps(3);
    harness.get_by_label("Blender").click();
    harness.run_steps(3);
    shot(&mut harness, "welcome_legacy");
    harness.get_by_label("Начать работу").click();
    harness.run_steps(3);
    assert!(harness.query_by_label("Начать работу").is_none());
    let written = Settings::load(&file);
    assert_eq!((written.layout, written.key_set, written.welcomed), (Layout::Legacy, KeySet::Blender, true));
    assert!(written.mouse.swap, "в Blender вращает средняя кнопка");
    drop(harness);
    assert!(start().query_by_label("Начать работу").is_none(), "второй раз окно не показывается");
}

/// 3D-вид уходит в своё окно и возвращается; настройка запоминается.
#[test]
fn the_view_moves_to_its_own_window_and_back() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("view_window");
    let mut harness = open(&fixture.path, "Кости");
    // В новом виде это та же панель, только в своём окне.
    run_command(&mut harness, "3D-вид отдельным окном");
    harness.run_steps(4);
    assert!(harness.state().settings().layouts.now().is_floating("view") && panel(&harness, "3D-вид").is_some());
    run_command(&mut harness, "3D-вид отдельным окном");
    harness.run_steps(4);
    assert!(!harness.state().settings().layouts.now().is_floating("view") && panel(&harness, "3D-вид").is_some());
    let ctx = harness.ctx.clone();
    let legacy =
        pmx_app::settings::Settings { layout: pmx_app::settings::Layout::Legacy, welcomed: true, ..harness.state().settings().clone() };
    harness.state_mut().change_settings(legacy, &ctx);
    harness.run_steps(4);
    // Форма остаётся в главном окне, а оно ужимается до размеров старого редактора.
    assert!(!harness.state().settings().one_window);
    assert!(harness.query_by_label("Привязки").is_some() && harness.query_all_by_label("Операция:").next().is_some());
    let small = harness.ctx.content_rect().size();
    assert!(small.x < 700.0 && small.y < 450.0, "главное окно {small:?}");
    shot(&mut harness, "view_window");
    run_command(&mut harness, "3D-вид отдельным окном");
    harness.run_steps(4);
    // Закрытое 3D-окно только прячется: главное остаётся маленьким.
    assert!(harness.query_all_by_label("Операция:").next().is_none());
    assert!(harness.ctx.content_rect().size().x < 700.0);
    run_command(&mut harness, "3D-окно");
    harness.run_steps(4);
    assert!(harness.query_all_by_label("Операция:").next().is_some());
}

/// Для MMD поза, морфы и камера собираются в кадр движения.
#[test]
fn the_pose_and_camera_become_motion_keys_for_mmd() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("send");
    let mut harness = open(&fixture.path, "Кости");
    harness.state_mut().enter_pose();
    harness.state_mut().set_pose(0, [1.0, 2.0, 3.0], [0.0, 1.0, 0.0, 0.0]);
    harness.run_steps(3);
    let app = harness.state();
    let bytes = app.pose_motion(true, true, &Default::default()).unwrap().to_bytes();
    let read = mmd_format::vmd::Vmd::from_bytes(&bytes).unwrap();
    assert_eq!(read.bones.len(), 1);
    assert_eq!(read.bones[0].name.text(), pmx(&harness).bones[0].name);
    assert_eq!((read.bones[0].position, read.bones[0].rotation), ([1.0, 2.0, 3.0], [0.0, 1.0, 0.0, 0.0]));
    let camera = harness.state().camera_motion();
    assert!(camera.is_camera_motion());
    assert!(camera.cameras.unwrap()[0].distance < 0.0, "у MMD расстояние камеры отрицательное");
    run_command(&mut harness, "Отправить в MMD…");
    harness.run_steps(3);
    shot(&mut harness, "send_to_mmd");
    assert!(harness.query_by_label("Поза (VPD)").is_some());
}

/// На вопросы плагинов старого редактора отвечает открытая модель; правка плагина — один шаг отмены.
#[test]
fn old_plugins_read_and_change_the_model() {
    use pmx_doc::ops::List;
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("bridge");
    let mut harness = open(&fixture.path, "Кости");
    let ctx = harness.ctx.clone();
    let mut ask = |words: &[&str]| harness.state_mut().answer_plugin(words, &ctx);
    let state = ask(&["state"]).unwrap();
    assert_eq!(state[1], fixture.path.display().to_string());
    let mut model = Pmx::load(Path::new(&state[0])).unwrap();
    model.bones[0].name = "первый".into();
    let changed = fixture.dir.join("правка.pmx");
    model.save(&changed).unwrap();
    let path = changed.display().to_string();
    ask(&["update", &path, "0"]).unwrap();
    // Под замком правки складываются в один шаг.
    model.bones[0].name = "второй".into();
    model.save(&changed).unwrap();
    ask(&["update", &path, "1"]).unwrap();
    assert_eq!(ask(&["count", "undo"]).unwrap(), ["1"]);
    ask(&["select", "bones", "0"]).unwrap();
    assert_eq!(ask(&["selected", "bones"]).unwrap(), ["0"]);
    ask(&["select", "faces", "0"]).unwrap();
    assert!(ask(&["selected", "faces"]).unwrap()[0].starts_with('0'));
    ask(&["select", "unmasked", "1,2,3"]).unwrap();
    assert_eq!(ask(&["selected", "unmasked"]).unwrap(), ["1,2,3"]);
    ask(&["select", "unmasked", ""]).unwrap();
    assert_eq!(ask(&["selected", "unmasked"]).unwrap(), ["0,1,2,3"]);
    // Камера, поставленная плагином, стоит там, где он просил.
    ask(&["look", "1,2,3,1,12,-7,0,1,0"]).unwrap();
    let eye: Vec<f32> = ask(&["camera", "position"]).unwrap()[0].split(',').map(|n| n.parse().unwrap()).collect();
    assert!(near([eye[0], eye[1], eye[2]], [1.0, 12.0, -7.0], 1e-3), "{eye:?}");
    assert_eq!(ask(&["camera", "view"]).unwrap()[0].split(',').count(), 16);
    let sphere = ask(&["figure", "sphere", "1,8,8"]).unwrap();
    assert!(!Pmx::load(Path::new(&sphere[0])).unwrap().faces.is_empty());
    // Настройки вида: пустой ответ их только читает.
    ask(&["view", "background", "0.5,0.25,1"]).unwrap();
    assert_eq!(ask(&["view", "background", ""]).unwrap(), ["0.5,0.25,1"]);
    ask(&["view", "bones", "1"]).unwrap();
    assert_eq!(ask(&["view", "bones", ""]).unwrap(), ["1"]);
    assert!(ask(&["view", "чепуха", ""]).is_err());
    // Размер модели меняется отдельным шагом, контур — вместе с ней.
    let size = |answer: Vec<String>| {
        let pmx = Pmx::load(Path::new(&answer[0])).unwrap();
        (pmx.vertices[0].position, pmx.materials[0].edge_size)
    };
    let (small, edge) = size(ask(&["state"]).unwrap());
    ask(&["resize", "2", "1"]).unwrap();
    assert_eq!(size(ask(&["state"]).unwrap()), (small.map(|x| x * 2.0), edge * 2.0));
    ask(&["undo"]).unwrap();
    assert_eq!(size(ask(&["state"]).unwrap()), (small, edge));
    assert!(ask(&["чепуха"]).is_err());
    assert_eq!(harness.state().selected(List::Bones), Some(0));
    assert_eq!(pmx(&harness).bones[0].name, "второй");
    undo(&mut harness);
    assert_ne!(pmx(&harness).bones[0].name, "первый", "обе правки ушли одним шагом");
    run_command(&mut harness, "Плагины старого редактора…");
    harness.run_steps(3);
    shot(&mut harness, "old_plugins");
}

/// Модель, которую плагин поставил в 3D-вид: видна, слушается команд и забирает мышь у камеры.
#[test]
fn a_plugin_model_stands_in_the_view_and_takes_the_mouse() {
    use eframe::egui::vec2;
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("guest");
    let mut harness = open(&fixture.path, "Сведения");
    let ctx = harness.ctx.clone();
    let mut board = sample_model();
    board.materials.iter_mut().for_each(|m| m.diffuse = [0.0, 1.0, 0.0, 1.0]);
    let file = fixture.dir.join("доска.pmx");
    let put = |harness: &mut Harness<'_, App>, words: &[&str]| {
        let words = [&["guest"], words].concat();
        harness.state_mut().answer_plugin(&words, &ctx).unwrap().join("|")
    };
    let add = |harness: &mut Harness<'_, App>, name: &str| {
        board.save(&file).unwrap();
        put(harness, &["add", &file.display().to_string(), &fixture.dir.display().to_string(), name, "", "1", "1"])
    };
    let green = |harness: &mut Harness<'_, App>| {
        harness.run_steps(3);
        harness.render().unwrap().pixels().filter(|p| p.0[1] > 240 && p.0[0] < 20 && p.0[2] < 20).count()
    };
    assert_eq!(green(&mut harness), 0);
    let id = add(&mut harness, "доска");
    assert!(file.is_file(), "чужие файлы не удаляются");
    let moved = "1,0,0,0,0,1,0,0,0,0,1,0,0,0,-3,1";
    assert_eq!(put(&mut harness, &["world", &id, moved]), moved);
    let whole = green(&mut harness);
    assert!(whole > 2000, "{whole}");
    shot(&mut harness, "plugin_model");

    // Кости, запросы места и вид поверх всего.
    assert_eq!(put(&mut harness, &["joint", &id, "1"]), "0,8,0");
    put(&mut harness, &["bone", &id, "0", "", "", "1,2,0"]);
    put(&mut harness, &["pose", &id]);
    assert_eq!(put(&mut harness, &["joint", &id, "1"]), "1,10,0");
    put(&mut harness, &["rest", &id, "bones"]);
    put(&mut harness, &["bone", &id, "1", "2,2,2", "", ""]);
    put(&mut harness, &["pose", &id]);
    assert_eq!(put(&mut harness, &["joint", &id, "1"]), "0,8,0");
    assert_eq!(put(&mut harness, &["joint", &id, "99"]), "", "кости нет");
    put(&mut harness, &["rest", &id, "bones"]);
    put(&mut harness, &["pose", &id]);
    put(&mut harness, &["world", &id, "1,0,0,0,0,1,0,0,0,0,1,0,0,0,3,1"]);
    assert_eq!(green(&mut harness), 0, "за моделью её не видно");
    assert_eq!(put(&mut harness, &["flag", &id, "top", "1"]), "1");
    assert!(green(&mut harness) > 1000, "поверх всего");
    assert_eq!(put(&mut harness, &["flag", &id, "top", "0"]), "0");
    put(&mut harness, &["world", &id, moved]);
    assert_eq!(put(&mut harness, &["find", "доск", "1"]), id);
    assert_eq!(put(&mut harness, &["find", "доск", "0"]), "");

    // Пока модель не слушает мышь, левая кнопка вращает камеру; когда слушает — нет.
    let eye = |harness: &mut Harness<'_, App>| harness.state_mut().answer_plugin(&["camera", "position"], &ctx).unwrap();
    let on_board = at(&harness, [1.0, 4.0, -3.0]);
    let before = eye(&mut harness);
    let key = put(&mut harness, &["keys", &id, ""]);
    assert_eq!(key, "1");
    drag(&mut harness, on_board, on_board + vec2(0.0, 60.0));
    let turned = eye(&mut harness);
    assert_ne!(before, turned);
    put(&mut harness, &["listen", "models", &id]);
    let on_board = at(&harness, [1.0, 4.0, -3.0]);
    drag(&mut harness, on_board, on_board + vec2(0.0, 60.0));
    assert_eq!(eye(&mut harness), turned);
    // Мимо модели мышь работает как всегда.
    let aside = eframe::egui::pos2(320.0, 400.0);
    drag(&mut harness, aside, aside + vec2(0.0, 60.0));
    assert_ne!(eye(&mut harness), turned);
    assert_eq!(put(&mut harness, &["unkey", &id, &key]), "1");
    assert_eq!(put(&mut harness, &["unkey", &id, &key]), "0");

    let second = add(&mut harness, "вторая");
    assert_ne!(second, id);
    put(&mut harness, &["drop", &id]);
    put(&mut harness, &["flag", &second, "visible", "0"]);
    assert_eq!(green(&mut harness), 0);
    assert_eq!(harness.state().plugin_models(), [("вторая".to_owned(), false, [0.0; 3])]);
    assert_eq!(put(&mut harness, &["world", &id, ""]), "", "убранной модели больше нет");
}

fn run_command(harness: &mut Harness<'_, App>, title: &str) {
    let ctx = harness.ctx.clone();
    assert!(harness.state_mut().run_command(title, &ctx), "нет команды «{title}»");
}

/// Кадр с эффектом появляется в 3D-виде, а ошибка в эффекте не мешает работать.
#[test]
#[cfg(windows)]
fn effects_paint_the_model_in_the_view() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("effects");
    let good = fixture.dir.join("зелёный.fx");
    std::fs::write(
        &good,
        "float4x4 M : WORLDVIEWPROJECTION;\nfloat4 VS(float4 p : POSITION) : POSITION { return mul(p, M); }\n\
         float4 PS() : COLOR { return float4(0, 1, 0, 1); }\n\
         technique A { pass P { CullMode = NONE; VertexShader = compile vs_2_0 VS(); PixelShader = compile ps_2_0 PS(); } }",
    )
    .unwrap();
    let bad = fixture.dir.join("плохой.fx");
    std::fs::write(&bad, "это не эффект").unwrap();
    let mut harness = open(&fixture.path, "Материалы");
    let green = |harness: &mut Harness<'_, App>| {
        harness.run_steps(4);
        let image = harness.render().unwrap();
        image.pixels().filter(|p| p.0[1] > 200 && p.0[0] < 60 && p.0[2] < 60).count()
    };
    assert_eq!(green(&mut harness), 0);
    harness.state_mut().add_effect(good, None);
    let painted = green(&mut harness);
    // Полноэкранная игра забирает Direct3D 9 себе: проверять тогда нечего.
    if harness.state().effect_problems().iter().any(|p| p.contains("d3dx9") || p.contains("занята другой программой"))
    {
        eprintln!("пропуск: DirectX 9 нет или он занят");
        return;
    }
    assert!(painted > 2000, "{painted}: {:?}", harness.state().effect_problems());
    harness.state_mut().add_effect(bad, Some(vec![0]));
    // Эффекты считаются в стороне от окна, и ошибка приходит не сразу.
    for _ in 0..200 {
        harness.step();
        if !harness.state().effect_problems().is_empty() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(harness.state().effect_problems().len(), 1);
    assert!(green(&mut harness) > 2000, "плохой эффект не мешает хорошему");
    run_command(&mut harness, "Эффекты (.fx)…");
    harness.run_steps(3);
    shot(&mut harness, "effects");
    // Назначения переживают запись рядом с моделью.
    let emd = fixture.dir.join("назначения.emd");
    harness.state_mut().write_effects(&emd);
    harness.state_mut().read_effects(&emd);
    assert!(green(&mut harness) > 2000);
    // Файл назначений с именем модели подхватывается при открытии сам.
    drop(harness);
    std::fs::rename(&emd, fixture.path.with_extension("emd")).unwrap();
    let mut harness = open(&fixture.path, "Материалы");
    assert!(green(&mut harness) > 2000);
}

/// Открыть модель в редакторе, которому показали папку старого, и дождаться его плагинов.
#[cfg(windows)]
fn with_old_plugins(fixture: &Fixture, editor: PathBuf, model: PathBuf) -> Harness<'static, App> {
    let settings = pmx_app::settings::Settings {
        old_editor: Some(editor),
        trust_downloaded: true,
        plugin_folder: std::env::var_os("PMX_QUIET_PLUGINS").map(PathBuf::from),
        welcomed: true,
        ..Default::default()
    };
    let place = fixture.dir.join("settings.json");
    settings.save(&place).unwrap();
    let launch = Launch { model: Some(model), settings: Some(place), ..Launch::default() };
    let mut harness = Harness::builder()
        .with_size([1510.0, 890.0])
        // Обычный шаг теста — четверть секунды: два щелчка подряд не считались бы двойным.
        .with_step_dt(1.0 / 60.0)
        .with_context_setup(|ctx| ctx.add_font_provider(Arc::new(egui_system_font_provider::SystemFontProvider::new())))
        .wgpu_setup(eframe::egui_wgpu::WgpuSetupCreateNew::without_display_handle().into())
        .build_eframe(|cc| App::new(cc, launch).unwrap());
    wait_plugin(&mut harness, "модель", &|a| !a.is_loading());
    run_command(&mut harness, "Плагины старого редактора…");
    wait_plugin(&mut harness, "плагины", &|a| a.old_plugins().is_some());
    harness.get_by_label("Close window").click();
    harness.run_steps(3);
    harness
}

#[cfg(windows)]
fn wait_plugin(harness: &mut Harness<'_, App>, what: &str, done: &dyn Fn(&App) -> bool) {
    let start = std::time::Instant::now();
    while start.elapsed() < Duration::from_secs(15) {
        harness.step();
        if done(harness.state()) {
            eprintln!("{what}: {:.1} с", start.elapsed().as_secs_f32());
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("{what}: не дождались; {:?} {:?}", harness.state().last_error(), harness.state().old_plugin_notes());
}

/// В прежнем виде плагины стоят в меню по папкам и под своими подписями. Папку редактора называет `PMX_OLD_EDITOR`.
#[test]
#[cfg(windows)]
fn old_plugins_stand_in_the_menu_by_folders() {
    let Some(editor) = std::env::var_os("PMX_OLD_EDITOR") else { return };
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("plugin_menu");
    let mut harness = with_old_plugins(&fixture, editor.into(), fixture.path.clone());
    legacy(&mut harness);
    for name in ["Правка", "Плагины", "Стандартные"] {
        press(&mut harness, Role::Button, name);
    }
    shot(&mut harness, "plugin_menu");
    for name in ["Запускатор", "Скрипты", "Линейка", "Полигоны (выделение)", "UVエディタ0_219_13_2"]
    {
        assert!(harness.query_all_by_role_and_label(Role::Button, name).next().is_some(), "{name}");
    }
    assert!(harness.query_by_label("Плагинов не найдено").is_none());
}

/// Модель пробного плагина: перетаскивание, двойной щелчок с Ctrl, клавиша и новости о модели доходят до него.
/// Папки называют те же `PMX_OLD_EDITOR` и `PMX_QUIET_PLUGINS`.
#[test]
#[cfg(windows)]
fn a_real_plugin_model_follows_the_mouse() {
    use eframe::egui::{Event, Key, PointerButton, vec2};
    let (Some(editor), Some(_)) = (std::env::var_os("PMX_OLD_EDITOR"), std::env::var_os("PMX_QUIET_PLUGINS")) else { return };
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("real_guest");
    let mut harness = with_old_plugins(&fixture, editor.into(), fixture.path.clone());
    let place = |a: &App| a.plugin_models().iter().find(|(name, ..)| name == "QuietGuest").map(|(_, shown, at)| (*shown, *at));
    assert!(harness.state_mut().run_old_plugin("QuietGuest", None));
    wait_plugin(&mut harness, "модель плагина", &|a| place(a).is_some());
    harness.run_steps(20);
    let ctx = harness.ctx.clone();
    harness.state_mut().answer_plugin(&["look", "0,0,0,0,0,-40,0,1,0"], &ctx).unwrap();
    harness.run_steps(3);
    let eye = harness.state_mut().answer_plugin(&["camera", "position"], &ctx).unwrap();
    shot(&mut harness, "quiet_guest");
    let image = harness.render().unwrap();
    assert!(image.pixels().filter(|p| p.0[1] > 240 && p.0[0] < 20 && p.0[2] < 20).count() > 500, "картинка на модели плагина");

    let (from, to) = (at(&harness, [0.5, 0.5, 0.0]), at(&harness, [6.5, 3.5, 0.0]));
    drag(&mut harness, from, to);
    wait_plugin(&mut harness, "перетаскивание", &|a| place(a).is_some_and(|(_, at)| near(at, [6.0, 3.0, 0.0], 0.15)));
    assert_eq!(harness.state_mut().answer_plugin(&["camera", "position"], &ctx).unwrap(), eye, "камера стоит");
    for pressed in [true, false, true, false] {
        let modifiers = Modifiers::CTRL | Modifiers::COMMAND;
        harness.event(Event::PointerButton { pos: to, button: PointerButton::Primary, pressed, modifiers });
    }
    wait_plugin(&mut harness, "двойной щелчок с Ctrl", &|a| place(a).is_some_and(|(shown, _)| !shown));
    harness.hover_at(to + vec2(1.0, 0.0));
    harness.key_press(Key::H);
    wait_plugin(&mut harness, "клавиша", &|a| place(a).is_some_and(|(shown, _)| shown));
    harness.state_mut().answer_plugin(&["select", "bones", "0"], &ctx).unwrap();
    wait_plugin(&mut harness, "выбор", &|a| place(a).is_some_and(|(_, at)| at[2] == 5.0));
    harness.state_mut().answer_plugin(&["resize", "2", "0"], &ctx).unwrap();
    wait_plugin(&mut harness, "правка", &|a| place(a).is_some_and(|(_, at)| at[2] == 7.0));
}

/// Настоящие плагины старого редактора. Это чужой код, поэтому сам по себе тест ничего не запускает: папку
/// редактора называет `PMX_OLD_EDITOR`, папку с пробными плагинами (`tests/plugin`) — `PMX_QUIET_PLUGINS`.
#[test]
#[cfg(windows)]
fn real_old_plugins_run_in_their_host() {
    let Some(editor) = std::env::var_os("PMX_OLD_EDITOR").map(PathBuf::from) else { return };
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("real_plugins");
    let real = std::env::var_os("PMX_PLUGIN_MODEL")
        .map_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../моделька/2.pmx"), PathBuf::from);
    let mut harness = with_old_plugins(&fixture, editor, if real.is_file() { real } else { fixture.path.clone() });
    let plugins = harness.state().old_plugins().unwrap();
    eprintln!("плагинов: {}, замечания: {:?}", plugins.len(), harness.state().old_plugin_notes());
    let steps = |a: &App| a.document().unwrap().undo_steps();

    // «Полигоны (выделение)»: выбранные грани получают изнанку, остальное не меняется.
    let before = pmx(&harness).clone();
    let ctx = harness.ctx.clone();
    harness.state_mut().answer_plugin(&["select", "faces", "0,1"], &ctx).unwrap();
    let chosen: usize = harness.state_mut().answer_plugin(&["selected", "faces"], &ctx).unwrap()[0].split(',').count();
    assert!(harness.state_mut().run_old_plugin("PEPluginTest.ToBothFace", None));
    wait_plugin(&mut harness, "изнанка", &|a| steps(a) == 1);
    let after = pmx(&harness).clone();
    assert_eq!(after.faces.len(), before.faces.len() + chosen * 3);
    /// Первое отличие двух списков словами; весь список моделей слишком велик, чтобы печатать.
    fn differs<T: PartialEq + std::fmt::Debug>(what: &str, a: &[T], b: &[T]) -> Option<String> {
        let changed: Vec<usize> = (0..a.len().max(b.len())).filter(|i| a.get(*i) != b.get(*i)).collect();
        let (was, now) = changed.first().map(|i| (format!("{:?}", a.get(*i)), format!("{:?}", b.get(*i))))?;
        let same = was.chars().zip(now.chars()).take_while(|(x, y)| x == y).count().saturating_sub(120);
        let cut = |s: &str| s.chars().skip(same).take(420).collect::<String>();
        Some(format!("{what}: {} из {}\n  было  {:.60}…{}\n  стало …{}", changed.len(), a.len(), was, cut(&was), cut(&now)))
    }
    let lost: Vec<String> = [
        differs("вершины", &before.vertices, &after.vertices[..before.vertices.len()]),
        differs("материалы", &before.materials[1..], &after.materials[1..]),
        differs("кости", &before.bones, &after.bones),
        differs("морфы", &before.morphs, &after.morphs),
        differs("рамки", &before.display_frames, &after.display_frames),
        differs("тела", &before.rigid_bodies, &after.rigid_bodies),
        differs("соединения", &before.joints, &after.joints),
        differs("текстуры", &before.textures, &after.textures),
        differs("сведения", &[&before.info], &[&after.info]),
        differs("заголовок", &[&before.header], &[&after.header]),
    ]
    .into_iter()
    .flatten()
    .collect();
    assert!(lost.is_empty(), "{}", lost.join("\n"));
    undo(&mut harness);
    assert_eq!(*pmx(&harness), before);

    if plugins.iter().any(|p| p == "QuietPmx") {
        harness.state_mut().answer_plugin(&["select", "bones", "0"], &ctx).unwrap();
        assert!(harness.state_mut().run_old_plugin("QuietPmx", None));
        wait_plugin(&mut harness, "новый вид", &|a| steps(a) == 1);
        assert_eq!(pmx(&harness).materials.last().unwrap().name, "добавлен плагином");
        assert_eq!(pmx(&harness).bones[0].position[1], before.bones[0].position[1] + 1.0);
        undo(&mut harness);
        assert!(harness.state_mut().run_old_plugin("QuietPmd", None));
        wait_plugin(&mut harness, "прежний вид", &|a| steps(a) == 1);
        assert_eq!((pmx(&harness).bones[0].name.as_str(), pmx(&harness).vertices[0].position[0]), ("прежний вид", 5.0));
        undo(&mut harness);
        assert!(harness.state_mut().run_old_plugin("QuietError", None));
        wait_plugin(&mut harness, "ошибка", &|a| a.last_error().is_some_and(|e| e.contains("так задумано")));
    }

    let file = fixture.dir.join("экспорт.obj");
    assert!(harness.state_mut().run_old_plugin("ImportPlugin.ExportObj", Some(&file)));
    wait_plugin(&mut harness, "экспорт", &|_| file.is_file());
    harness.run_steps(20);
    let picture = fixture.dir.join("картинка.png");
    image::RgbaImage::from_pixel(40, 20, image::Rgba([255, 0, 0, 255])).save(&picture).unwrap();
    assert!(harness.state_mut().run_old_plugin("PEPlugin.ImagImportPng", Some(&picture)));
    wait_plugin(&mut harness, "картинка", &|a| a.document().unwrap().pmx().materials[0].name == "картинка");
    let plane = pmx(&harness);
    assert_eq!((plane.materials[0].name.as_str(), plane.textures[0].as_str()), ("картинка", "картинка.png"));
    assert_eq!(plane.faces.len(), 6);
    assert!(harness.state_mut().run_old_plugin("ImportPlugin.ImportObj", Some(&file)));
    wait_plugin(&mut harness, "импорт", &|a| a.document().unwrap().pmx().faces.len() > 6);
    assert_eq!(pmx(&harness).faces.len(), before.faces.len());
    eprintln!("замечания в конце: {:?}", harness.state().old_plugin_notes());
}

/// Окна прежнего вида, где работают плагины: библиотека из любой папки и картинка, которую читает плагин.
#[test]
#[cfg(windows)]
fn a_plugin_file_runs_from_its_window() {
    let (Some(editor), Some(quiet)) = (std::env::var_os("PMX_OLD_EDITOR"), std::env::var_os("PMX_QUIET_PLUGINS")) else { return };
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("plugin-file");
    let mut harness = with_old_plugins(&fixture, editor.into(), fixture.path.clone());
    legacy(&mut harness);
    run_command(&mut harness, "Загрузка внешних плагинов…");
    harness.run_steps(3);
    let file = fixture.dir.join("Проба.dll");
    fs::copy(Path::new(&quiet).join("Quiet.dll"), &file).unwrap();
    let ctx = harness.ctx.clone();
    harness.state_mut().open_plugin_file(&file, &ctx);
    wait_plugin(&mut harness, "библиотека", &|a| a.plugin_file().is_some());
    eprintln!("{:?}", harness.state().plugin_file());
    shot(&mut harness, "внешний-плагин");
    harness.state_mut().run_plugin_file();
    wait_plugin(&mut harness, "модель плагина", &|a| a.plugin_models().iter().any(|(name, ..)| name == "QuietGuest"));
    // Отпущенный плагин уносит модель, которую просил убрать вместе с собой.
    press(&mut harness, Role::Button, "Отмена");
    wait_plugin(&mut harness, "плагин отпущен", &|a| a.plugin_models().is_empty());
    // Файл нового плагина не занят: его можно пересобрать и загрузить снова.
    fs::remove_file(&file).unwrap();

    let picture = fixture.dir.join("картинка.png");
    image::RgbaImage::from_pixel(40, 20, image::Rgba([255, 0, 0, 255])).save(&picture).unwrap();
    harness.state_mut().import_files(vec![picture], true);
    harness.run_steps(3);
    let count = pmx(&harness).materials.len();
    harness.get_all_by_label("OK").last().unwrap().click();
    wait_plugin(&mut harness, "картинка", &|a| a.document().unwrap().pmx().materials.len() > count);
}

/// Настоящая «Линейка» из прежнего редактора: точки и линия PMX 2.1, конец тянется мышью.
#[test]
#[cfg(windows)]
fn the_real_ruler_is_pulled_by_its_end() {
    use eframe::egui::{Event, PointerButton};
    let (Some(editor), Some(_)) = (std::env::var_os("PMX_OLD_EDITOR"), std::env::var_os("PMX_QUIET_PLUGINS")) else { return };
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("real_ruler");
    let mut harness = with_old_plugins(&fixture, editor.into(), fixture.path.clone());
    let ctx = harness.ctx.clone();
    harness.state_mut().answer_plugin(&["look", "0,10,0,0,10,-45,0,1,0"], &ctx).unwrap();
    // Подпись с длиной стоит у первого конца.
    let end = |a: &App| a.plugin_models().iter().find(|(name, shown, _)| name == "MeasureText" && *shown).map(|(.., at)| *at);
    assert!(harness.state_mut().run_old_plugin("PluginApp.MeasureClass", None));
    wait_plugin(&mut harness, "линейка", &|a| end(a).is_some_and(|at| near(at, [-10.0, 20.0, 0.0], 0.01)));
    harness.run_steps(5);
    let (from, to) = (at(&harness, [-10.0, 20.0, 0.0]), at(&harness, [6.0, 17.0, 0.0]));
    drag(&mut harness, from, to);
    wait_plugin(&mut harness, "перетаскивание", &|a| end(a).is_some_and(|at| near(at, [6.0, 17.0, 0.0], 0.1)));
    // Двойной щелчок ставит конец на одну ось с другим.
    harness.hover_at(to);
    for pressed in [true, false, true, false] {
        harness.event(Event::PointerButton { pos: to, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
        harness.step();
    }
    wait_plugin(&mut harness, "двойной щелчок", &|a| end(a).is_some_and(|at| near(at, [-10.0, 17.0, 0.0], 0.1)));
}

/// Переключатели материала из PMX 2.1: в модели 2.0 их нет, точки и линии исключают друг друга.
#[test]
fn a_material_is_switched_to_points_and_lines_in_a_newer_model() {
    use pmx::MaterialFlags;
    let Some(_gpu) = gpu_slot() else { return };
    let show = |fixture: &Fixture| {
        let mut harness = open(&fixture.path, "materials");
        harness.get_by_label("кожа").click();
        harness.run();
        harness.get_by_label("Контур");
        harness
    };
    assert!(show(&Fixture::new("strokes-old")).query_by_label("Точками").is_none());
    let new = Fixture::with("strokes-new", |p| p.header.version = 2.1);
    let mut harness = show(&new);
    for (title, set, unset) in
        [("Точками", MaterialFlags::POINTS, MaterialFlags::LINES), ("Линиями", MaterialFlags::LINES, MaterialFlags::POINTS)]
    {
        harness.get_by_label(title).click();
        harness.run();
        let flags = pmx(&harness).materials[1].flags;
        assert!(flags.contains(set) && !flags.contains(unset), "{title}: {flags:?}");
    }
}

#[test]
fn the_version_is_copied_for_a_bug_report() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("version");
    let mut harness = open(&fixture.path, "materials");
    run_command(&mut harness, "О программе");
    harness.run();
    shot(&mut harness, "about");
    harness.get_by_label("Скопировать для сообщения об ошибке").click();
    harness.step();
    let copied = harness.output().platform_output.commands.iter().any(|command| {
        matches!(command, eframe::egui::OutputCommand::CopyText(text) if text.starts_with(&format!("Sabi {} (", env!("CARGO_PKG_VERSION"))))
    });
    assert!(copied, "{:?}", harness.output().platform_output.commands);
}

/// Кости — ручки: значок и луч, имя под указателем, цвет выбранной и сдвинутой, скрытые по просьбе.
#[test]
fn bones_are_handles_with_icons_and_beams() {
    use pmx_doc::ops::List;
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("bone-handles");
    let mut model = sample_model();
    let shown = BoneFlags::VISIBLE | BoneFlags::ENABLED | BoneFlags::ROTATABLE;
    let extra = |name: &str, position: [f32; 3], flags: BoneFlags| Bone {
        name: name.into(),
        parent: 0,
        position,
        tail_offset: [3.0, 0.0, 0.0],
        flags,
        ..Bone::default()
    };
    model.bones.push(extra("рука", [2.0, 6.0, 0.0], shown | BoneFlags::MOVABLE));
    model.bones.push(extra("служебная", [-3.0, 6.0, 0.0], BoneFlags::empty()));
    model.bones.push(extra("скрутка", [2.0, 4.0, 0.0], shown | BoneFlags::FIXED_AXIS));
    model.bones.push(extra("цепь", [-3.0, 3.0, 0.0], shown));
    let mut ik = extra("нога IK", [-3.0, 1.0, 0.0], shown | BoneFlags::MOVABLE | BoneFlags::IK);
    ik.ik.target = 5;
    model.bones.push(ik);
    std::fs::write(&fixture.path, model.to_bytes().unwrap()).unwrap();
    let mut harness = open(&fixture.path, "bones");
    let color = |harness: &mut Harness<'_, App>, place: [f32; 3]| {
        let spot = at(harness, place);
        harness.render().unwrap().get_pixel(spot.x as u32, spot.y as u32).0
    };
    // Модель под костями чисто красная и чисто синяя, значок — светлее.
    let blue = |c: [u8; 4]| c[2] > 200 && (80..160).contains(&c[0]);

    // Значок стоит в начале кости, скрытой кости не видно.
    assert!(blue(color(&mut harness, [2.0, 6.0, 0.0])));
    let empty = color(&mut harness, [-3.0, 6.0, 0.0]);
    shot(&mut harness, "bones_handles");

    // Скрытую и не выбрать, пока её не покажут.
    let secret = at(&harness, [-3.0, 6.0, 0.0]);
    drag(&mut harness, secret, secret);
    assert_eq!(harness.state().selected(List::Bones), None);
    run(&mut harness, "Показывать скрытые кости");
    assert_ne!(color(&mut harness, [-3.0, 6.0, 0.0]), empty);
    drag(&mut harness, secret, secret);
    assert_eq!(harness.state().selected(List::Bones), Some(3));
    run(&mut harness, "Показывать скрытые кости");

    // Кость берётся и за луч, и становится красной; прочие остаются синими.
    let beam = at(&harness, [3.0, 6.0, 0.0]);
    drag(&mut harness, beam, beam);
    assert_eq!(harness.state().selected(List::Bones), Some(2));
    harness.hover_at(at(&harness, [2.0, 4.0, 0.0]));
    harness.run();
    shot(&mut harness, "bones_selected");
    // Середину выбранного значка закрывает манипулятор, поэтому смотрим на луч.
    assert!(blue(color(&mut harness, [-3.0, 3.0, 0.0])));

    // В позе сдвинутая кость стоит на новом месте и зеленеет.
    harness.state_mut().set_physics(false);
    harness.state_mut().enter_pose();
    harness.state_mut().set_pose(4, [0.0, -2.0, 0.0], [0.0, 0.0, 0.0, 1.0]);
    harness.run();
    let moved = color(&mut harness, [2.0, 2.0, 0.0]);
    assert!(moved[1] > 200 && moved[2] < 160, "{moved:?}");
    let place = at(&harness, [2.0, 2.0, 0.0]);
    drag(&mut harness, place, place);
    assert_eq!(harness.state().selected(List::Bones), Some(4));
    shot(&mut harness, "bones_posed");
}

/// Поза отменяется и повторяется по шагам, а после выхода из режима к ней можно вернуться.
#[test]
fn a_pose_is_undone_redone_and_brought_back() {
    use eframe::egui::vec2;
    use pmx_doc::ops::List;
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("pose-history");
    let mut harness = open(&fixture.path, "bones");
    let original = pmx(&harness).clone();
    harness.state_mut().set_physics(false);
    let redo = |harness: &mut Harness<'_, App>| {
        harness.key_press_modifiers(Modifiers::COMMAND, Key::Y);
        harness.run();
    };
    let shift = |harness: &Harness<'_, App>, bone: usize| harness.state().pose_of(bone).map_or(0.0, |(shift, _)| shift[1]);
    // Правка модели до режима позы: отмена в позе до неё не дойдёт.
    harness.state_mut().select(List::Bones, Some(1));
    harness.run();
    click(&mut harness, "Перемещение");
    let edited = pmx(&harness).clone();
    assert_ne!(edited, original);

    run(&mut harness, "Режим позы");
    assert_eq!(harness.state().undo_name(), None);
    assert!(!harness.state().has_last_pose());
    let still = [0.0, 0.0, 0.0, 1.0];
    harness.state_mut().set_pose(0, [0.0, 1.0, 0.0], still);
    harness.run();
    harness.state_mut().set_pose(0, [0.0, 2.0, 0.0], still);
    harness.run();
    assert_eq!(harness.state().undo_name(), Some("поза"));
    undo(&mut harness);
    assert_eq!(shift(&harness, 0), 1.0);
    assert!(near(harness.state().posed_bone(1).unwrap(), [0.0, 9.0, 0.0], 1e-4), "отмена видна и в 3D-виде");
    undo(&mut harness);
    assert_eq!(shift(&harness, 0), 0.0);
    undo(&mut harness);
    assert_eq!(*pmx(&harness), edited, "модель за пределами позы не тронута");
    redo(&mut harness);
    redo(&mut harness);
    assert_eq!(shift(&harness, 0), 2.0);

    // Протащили манипулятор — это один шаг, сколько бы кадров он ни длился.
    let head = at(&harness, [0.0, 10.0, 0.0]);
    drag(&mut harness, head + vec2(50.0, 0.0), head + vec2(110.0, 0.0));
    let along = |harness: &Harness<'_, App>| harness.state().pose_of(1).map_or(0.0, |(shift, _)| shift[0]);
    let dragged = along(&harness);
    assert!(dragged > 0.5, "{dragged}");
    undo(&mut harness);
    assert_eq!((along(&harness), shift(&harness, 0)), (0.0, 2.0));
    redo(&mut harness);
    assert_eq!(along(&harness), dragged);

    // Правка модели посреди позирования отменяется в свою очередь.
    harness.state_mut().set_morph_weight(0, 0.5);
    harness.run();
    run(&mut harness, "Имена тел по костям");
    let renamed = pmx(&harness).clone();
    assert_ne!(renamed, edited);
    harness.state_mut().set_pose(0, [0.0, 3.0, 0.0], still);
    harness.run();
    undo(&mut harness);
    assert_eq!((shift(&harness, 0), pmx(&harness) == &renamed), (2.0, true));
    undo(&mut harness);
    assert_eq!((shift(&harness, 0), pmx(&harness) == &edited), (2.0, true));
    undo(&mut harness);
    assert_eq!((shift(&harness, 0), harness.state().morph_weight(0)), (2.0, 0.0));
    for _ in 0..3 {
        redo(&mut harness);
    }
    assert_eq!((shift(&harness, 0), pmx(&harness) == &renamed, harness.state().morph_weight(0)), (3.0, true, 0.5));

    // Запись в модель — один шаг: вместе с моделью возвращается и поза.
    harness.state_mut().bake_pose();
    harness.run();
    let baked = pmx(&harness).clone();
    assert!(baked != renamed && shift(&harness, 0) == 0.0);
    undo(&mut harness);
    assert_eq!((shift(&harness, 0), pmx(&harness) == &renamed), (3.0, true));
    redo(&mut harness);
    assert_eq!((shift(&harness, 0), pmx(&harness) == &baked), (0.0, true));
    undo(&mut harness);

    // Вышли и вернулись: программа предлагает последнюю позу, и это тоже можно отменить.
    click(&mut harness, "Выйти из позы");
    assert!(!harness.state().is_posing() && harness.state().has_last_pose());
    run(&mut harness, "Режим позы");
    assert_eq!(shift(&harness, 0), 0.0);
    shot(&mut harness, "pose_offer");
    click(&mut harness, "Вернуть последнюю позу");
    assert_eq!(shift(&harness, 0), 3.0);
    assert!(!harness.state().has_last_pose() && harness.query_by_label("Вернуть последнюю позу").is_none());
    shot(&mut harness, "pose_back");
    undo(&mut harness);
    assert_eq!(shift(&harness, 0), 0.0);
    undo(&mut harness);
    assert_eq!(shift(&harness, 0), 3.0, "сам вход в режим тоже отменяется — это та же последняя поза");
}

/// Окно с настройками на диске: только в нём пишутся точки возврата.
fn open_with_settings(model: &Path, settings: &Path) -> Harness<'static, App> {
    let launch =
        Launch { model: Some(model.to_owned()), settings: Some(settings.to_owned()), tab: Some("bones".into()), ..Launch::default() };
    let mut harness = Harness::builder()
        .with_size([1510.0, 890.0])
        .with_max_steps(12)
        .with_context_setup(|ctx| ctx.add_font_provider(Arc::new(egui_system_font_provider::SystemFontProvider::new())))
        .wgpu_setup(eframe::egui_wgpu::WgpuSetupCreateNew::without_display_handle().into())
        .build_eframe(|cc| App::new(cc, launch).expect("редактор не запустился"));
    for _ in 0..1000 {
        harness.step();
        if !harness.state().is_loading() {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    harness.run();
    harness
}

#[test]
fn the_history_leads_back_to_any_step_and_survives_closing() {
    use pmx_app::settings::Settings;
    use pmx_doc::points::Kind;
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("timeline");
    let place = fixture.dir.join("settings.json");
    Settings { welcomed: true, ..Settings::default() }.save(&place).unwrap();
    let kinds = |app: &App| app.restore_points().iter().map(|p| p.kind).collect::<Vec<_>>();
    let mut harness = open_with_settings(&fixture.path, &place);
    let original = pmx(&harness).clone();
    harness.run_steps(3);
    assert!(!fixture.dir.join("history").exists(), "просто посмотренная модель места не занимает");

    // Четыре правки, затем щелчок по второй в окне истории.
    for bone in 0..4 {
        click(&mut harness, "Добавить");
        assert_eq!(pmx(&harness).bones.len(), original.bones.len() + bone + 1);
    }
    let end = pmx(&harness).clone();
    click(&mut harness, "Отмен: 4");
    harness.run_steps(3);
    shot(&mut harness, "timeline_steps");
    click(&mut harness, "Модель открыта");
    assert_eq!(pmx(&harness), &original);
    harness.state_mut().go_to_step(4);
    harness.run();
    assert_eq!(pmx(&harness), &end);

    // Вернулись назад и повели модель иначе: стёртые шаги остались точкой на диске.
    harness.state_mut().go_to_step(1);
    harness.run();
    click(&mut harness, "голова");
    click(&mut harness, "Копия");
    harness.state_mut().finish_points();
    assert_eq!(kinds(harness.state()), [Kind::Opened, Kind::Branch]);

    // Своя точка с именем.
    click(&mut harness, "Поставить точку");
    harness.state_mut().finish_points();
    harness.run_steps(3);
    assert_eq!(kinds(harness.state()), [Kind::Opened, Kind::Branch, Kind::Named]);
    shot(&mut harness, "timeline_points");
    assert!(harness.state_mut().save_as(fixture.path.clone()));
    harness.state_mut().finish_points();
    let saved = pmx(&harness).clone();
    // Под новым именем прежние точки не теряются.
    let renamed = fixture.dir.join("другое имя.pmx");
    click(&mut harness, "Добавить");
    assert!(harness.state_mut().save_as(renamed.clone()));
    drop(harness);

    // Программу закрыли и открыли снова: шагов нет, а точки на месте.
    let mut harness = open_with_settings(&renamed, &place);
    run(&mut harness, "История изменений…");
    harness.state_mut().finish_points();
    harness.run_steps(3);
    let points = harness.state().restore_points();
    // Моя точка и сохранение той же модели — одно и то же состояние.
    assert_eq!(kinds(harness.state()), [Kind::Opened, Kind::Branch, Kind::Named, Kind::Saved]);
    shot(&mut harness, "timeline_reopened");
    harness.state_mut().restore_point(&points[1]);
    harness.run();
    assert_eq!(pmx(&harness), &end);
    harness.state_mut().restore_point(&points[2]);
    harness.run();
    assert_eq!(pmx(&harness), &saved);
    harness.state_mut().restore_point(&points[0]);
    harness.run();
    assert_eq!(pmx(&harness), &original);
    // Возврат — обычный шаг.
    undo(&mut harness);
    assert_eq!(pmx(&harness), &saved);
}

#[test]
fn morphs_are_listed_by_the_panels_of_mmd() {
    use mmd_format::pmx::MorphPanel;
    use pmx_doc::ops::List;
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("morph-groups", |p| {
        let morph = p.morphs[0].clone();
        p.morphs.clear();
        for (name, panel) in [
            ("моргание", MorphPanel::Eye),
            ("а", MorphPanel::Mouth),
            ("прищур", MorphPanel::Eye),
            ("о", MorphPanel::Mouth),
            ("злость", MorphPanel::Eyebrow),
        ] {
            p.morphs.push(Morph { name: name.into(), panel, ..morph.clone() });
        }
    });
    let mut harness = open(&fixture.path, "morphs");
    let names = |harness: &Harness<'_, App>| pmx(harness).morphs.iter().map(|m| m.name.clone()).collect::<Vec<_>>();
    let height = |harness: &Harness<'_, App>, label: &str| harness.get_by_label(label).rect().top();
    let order = ["брови: 1", "злость", "глаза: 2", "моргание", "прищур", "рот: 2", "а", "о"];
    assert!(order.windows(2).all(|pair| height(&harness, pair[0]) < height(&harness, pair[1])));
    assert!(harness.query_by_label("прочее: 0").is_none(), "пустых групп нет");
    shot(&mut harness, "morph_groups");

    // «Выше» двигает морф среди морфов той же панели, хотя между ними стоят чужие.
    click(&mut harness, "прищур");
    click(&mut harness, "Выше");
    assert_eq!(names(&harness), ["прищур", "а", "моргание", "о", "злость"]);
    assert!(harness.get_by_label("Выше").accesskit_node().is_disabled());
    undo(&mut harness);

    // Свёрнутая группа прячет строки, но поиск в неё заглядывает.
    click(&mut harness, "рот: 2");
    assert!(harness.query_by_label("о").is_none() && harness.query_by_label("прищур").is_some());
    let search = harness.get_by_role_and_label(Role::Button, "глаза: 2");
    search.click_modifiers(Modifiers::COMMAND);
    harness.run();
    assert_eq!(harness.state().selected_all(List::Morphs), [0, 2], "Ctrl+щелчок по заголовку выбирает группу");

    // Без групп — по номерам, как в модели.
    click(&mut harness, "По панелям");
    assert!(harness.query_by_label("глаза: 2").is_none());
    assert!(height(&harness, "а") < height(&harness, "прищур"));
}

#[test]
fn a_new_version_is_offered_loaded_and_put_in_place() {
    use pmx_app::update::{EXE, Source};
    use std::io::{Read, Write};
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("update");
    let folder = fixture.dir.join("программа");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join(EXE), "прежняя").unwrap();
    // Местный «GitHub»: выпуск 99.0.0, а вместо архива — не то, что обещано.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let api = format!("http://{}", listener.local_addr().unwrap());
    let archive = format!("{api}/archive.zip");
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut request = Vec::new();
            while !request.ends_with(b"\r\n\r\n") {
                let mut byte = [0];
                stream.read_exact(&mut byte).unwrap();
                request.push(byte[0]);
            }
            let body = if request.starts_with(b"GET /archive.zip") {
                "подмена".to_owned()
            } else {
                format!(
                    r#"[{{"tag_name":"v99.0.0","body":"Кости сами встают на место","html_url":"{archive}","assets":[{{"name":"Sabi.zip",
                    "size":14,"browser_download_url":"{archive}","digest":"sha256:{}"}}]}}]"#,
                    "0".repeat(64)
                )
            };
            write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
        }
    });
    let source = Source { api, repo: "a/b".into(), folder: folder.clone() };
    let launch = Launch { model: Some(fixture.path.clone()), updates: Some(source), ..Launch::default() };
    let mut harness = Harness::builder()
        .with_size([1510.0, 890.0])
        .with_max_steps(12)
        .with_context_setup(|ctx| ctx.add_font_provider(Arc::new(egui_system_font_provider::SystemFontProvider::new())))
        .wgpu_setup(eframe::egui_wgpu::WgpuSetupCreateNew::without_display_handle().into())
        .build_eframe(|cc| App::new(cc, launch).expect("редактор не запустился"));
    let wait = |harness: &mut Harness<'_, App>, label: &str| {
        for _ in 0..2000 {
            harness.step();
            if harness.query_by_label(label).is_some() {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("не дождались: {label}");
    };
    // При запуске проверка идёт сама.
    wait(&mut harness, "Вышла версия 99.0.0");
    assert!(harness.query_by_label("Кости сами встают на место").is_some());
    harness.run_steps(3);
    shot(&mut harness, "update_found");
    harness.get_by_label("Обновить").click();
    wait(&mut harness, "Программа осталась прежней.");
    harness.run_steps(3);
    shot(&mut harness, "update_failed");
    assert_eq!(std::fs::read_to_string(folder.join(EXE)).unwrap(), "прежняя");
    assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 1, "ничего лишнего рядом с программой не осталось");

    // Пропущенная версия больше не всплывает сама, но по просьбе показывается.
    harness.get_by_label("Ещё раз").click();
    wait(&mut harness, "Пропустить эту версию");
    harness.get_by_label("Пропустить эту версию").click();
    harness.run_steps(3);
    assert!(harness.query_by_label("Вышла версия 99.0.0").is_none());
    let ctx = harness.ctx.clone();
    assert!(harness.state_mut().run_command("Проверить обновления…", &ctx));
    wait(&mut harness, "Вышла версия 99.0.0");
}

// ─────────────── панели нового вида ───────────────

use eframe::egui::{Pos2, Rect, pos2, vec2};
use pmx_doc::ops::List;

#[path = "ui/dialogs.rs"]
mod dialogs;
#[path = "ui/edit.rs"]
mod edit;
#[path = "ui/lists_a.rs"]
mod lists_a;
#[path = "ui/lists_b.rs"]
mod lists_b;
#[path = "ui/main_window.rs"]
mod main_window;
#[path = "ui/plugins.rs"]
mod plugins;
#[path = "ui/select.rs"]
mod select;
#[path = "ui/settings.rs"]
mod settings;
#[path = "ui/transform.rs"]
mod transform;
#[path = "ui/view.rs"]
mod view;

/// Вкладка панели с таким названием.
fn panel(harness: &Harness<'_, App>, name: &str) -> Option<Rect> {
    harness.query_by_role_and_label(Role::Tab, name).map(|n| n.rect())
}

fn panel_at(harness: &Harness<'_, App>, name: &str) -> Rect {
    panel(harness, name).unwrap_or_else(|| panic!("нет панели «{name}»"))
}

/// Перетащить мышью.
fn pull(harness: &mut Harness<'_, App>, from: Pos2, to: Pos2) {
    harness.drag_at(from);
    harness.step();
    for part in [0.3, 0.7, 1.0] {
        harness.hover_at(from.lerp(to, part));
        harness.step();
    }
    harness.drop_at(to);
    harness.run_steps(3);
}

/// Сменить макет или расположение, как это делает меню.
fn relayout(harness: &mut Harness<'_, App>, change: impl FnOnce(&mut pmx_app::layouts::Layouts)) {
    let (ctx, mut next) = (harness.ctx.clone(), harness.state().settings().clone());
    change(&mut next.layouts);
    harness.state_mut().change_settings(next, &ctx);
    harness.run_steps(3);
}

fn open_panels(fixture: &Fixture) -> Harness<'static, App> {
    use pmx_app::settings::Settings;
    let file = fixture.dir.join("settings.json");
    if !file.exists() {
        Settings { welcomed: true, check_updates: false, ..Settings::default() }.save(&file).unwrap();
    }
    let launch = Launch { model: Some(fixture.path.clone()), tab: Some("bones".into()), settings: Some(file), ..Launch::default() };
    let mut harness = Harness::builder()
        .with_size([1510.0, 890.0])
        .with_step_dt(1.0 / 60.0)
        .with_context_setup(|ctx| ctx.add_font_provider(Arc::new(egui_system_font_provider::SystemFontProvider::new())))
        .wgpu_setup(eframe::egui_wgpu::WgpuSetupCreateNew::without_display_handle().into())
        .build_eframe(|cc| App::new(cc, launch).expect("редактор не запустился"));
    for _ in 0..1000 {
        harness.step();
        if !harness.state().is_loading() {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    harness.run_steps(3);
    harness
}

#[test]
fn panels_are_dragged_saved_and_restored() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("panels");
    let mut h = open_panels(&fixture);
    // Свойства уезжают под список, а 3D-виду достаётся их место.
    let (list, view) = (panel_at(&h, "Список раздела"), panel_at(&h, "3D-вид"));
    let from = panel_at(&h, "Свойства").center();
    pull(&mut h, from, pos2(list.left() + 150.0, 840.0));
    let moved = panel_at(&h, "Свойства");
    assert!((moved.left() - list.left()).abs() < 1.0 && moved.top() > list.top(), "свойства {moved:?}");
    assert_eq!(panel_at(&h, "3D-вид"), view);
    // Мимо окна программы — в своё окно.
    let from = panel_at(&h, "Разделы").center();
    pull(&mut h, from, pos2(1800.0, 400.0));
    assert!(h.state().settings().layouts.now().is_floating("sections"));
    // Всё записано на диск: новый запуск показывает то же.
    drop(h);
    let mut h = open_panels(&fixture);
    assert_eq!(panel_at(&h, "Свойства").left(), moved.left());
    assert!(h.state().settings().layouts.now().is_floating("sections"));
    // Свой макет через меню и имя в окне.
    h.get_by_label("Макет: Обычный *").click();
    h.run_steps(2);
    h.get_by_label("Сохранить как…").click();
    h.run_steps(3);
    h.get_by_role_and_label(Role::TextInput, "название макета").type_text("мой");
    h.run_steps(2);
    h.query_all_by_role_and_label(Role::Button, "Сохранить").last().unwrap().click();
    h.run_steps(3);
    assert_eq!(h.state().settings().layouts.current, "мой");
    h.get_by_label("Макет: мой").click();
    h.run_steps(2);
    h.get_by_label("Обычный").click();
    h.run_steps(3);
    assert!(panel_at(&h, "Свойства").left() > 900.0, "готовый макет остался каким был");
}

/// Список со своей панелью виден всегда, и щелчок в нём делает его раздел главным.
#[test]
fn a_pinned_list_takes_over_when_clicked() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("pinned");
    let mut h = open_panels(&fixture);
    relayout(&mut h, |l| l.current = "#morphs".into());
    assert!(panel(&h, "Все морфы").is_some() && panel(&h, "Все материалы").is_some());
    shot(&mut h, "layout_morphs");
    h.get_by_label("кожа").click();
    h.run_steps(3);
    assert_eq!(h.state().selected(List::Materials), Some(1));
    assert!(h.query_by_label("Материал №1").is_some(), "свойства показывают материал");
    h.get_by_label("улыбка").click();
    h.run_steps(3);
    assert_eq!((h.state().selected(List::Morphs), h.state().selected(List::Materials)), (Some(0), Some(1)));
    assert!(h.query_by_label("Морф №0").is_some() && h.query_by_label("Материал №1").is_none());
    // Правка в одной панели не роняет соседние: удаляется материал, выбранный в другой.
    h.get_by_label("кожа").click();
    h.run_steps(2);
    run_command(&mut h, "Снять выбор");
    h.run_steps(2);
    assert_eq!(h.state().selected(List::Materials), None);
    h.get_by_label("кожа").click();
    h.run_steps(2);
    let count = pmx(&h).materials.len();
    run_command(&mut h, "Удалить выбранное");
    h.run_steps(3);
    assert_eq!(pmx(&h).materials.len(), count - 1);
    assert!(pmx(&h).materials.iter().all(|m| m.name != "кожа"));
}

/// Sabi Dance 0.2.1 падала от сжатой панели; редактор не должен ни в одном виде.
#[test]
fn no_window_is_too_small() {
    use pmx_app::layouts::Editor;
    use sabi_ui::dock::{Dock, tabs};
    use sabi_ui::layouts::Kit;
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("теснота");
    let squeeze = |h: &mut Harness<'_, App>| {
        for a in (4..34).map(|i| i as f32 * 8.0) {
            for size in [vec2(a, 600.0), vec2(900.0, a), vec2(a, a)] {
                h.set_size(size);
                h.step();
            }
        }
    };
    let mut h = open_panels(&fixture);
    for (key, _) in Editor::PANELS {
        relayout(&mut h, |l| l.set(Dock::new(tabs([*key]))));
        squeeze(&mut h);
    }
    for tab in ["info", "vertices", "faces", "materials", "bones", "morphs", "frames", "bodies", "joints", "soft"] {
        let mut h = open(&fixture.path, tab);
        legacy(&mut h);
        squeeze(&mut h);
    }
}

#[test]
fn every_editor_panel_opens_everywhere() {
    use pmx_app::layouts::Editor;
    use sabi_ui::dock::{Dock, Float, row, tabs};
    use sabi_ui::layouts::Kit;
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("all_panels");
    let mut h = open_panels(&fixture);
    for (key, _) in Editor::PANELS {
        let name = Editor::title(key);
        let other = if *key == "view" { "sections" } else { "view" };
        // Одна во всём окне, в тесной полоске и в своём окне.
        let mut apart = Dock::new(tabs([other]));
        apart.floats.push(Float { tabs: vec![(*key).into()], active: 0, size: [500.0, 400.0], place: None });
        for dock in [Dock::new(tabs([*key])), Dock::new(row([(1500.0, tabs([other])), (30.0, tabs([*key]))])), apart] {
            relayout(&mut h, |l| l.set(dock));
            assert!(panel(&h, name).is_some(), "{key}");
        }
    }
    for key in Editor::READY {
        relayout(&mut h, |l| {
            l.reset();
            l.current = (*key).into();
        });
        shot(&mut h, &format!("layout_{}", &key[1..]));
        assert!(panel(&h, "3D-вид").is_some());
    }
    // Команды показывают открытую панель, а без неё — своё окно.
    relayout(&mut h, |l| l.current = "#mesh".into());
    run_command(&mut h, "Развёртка UV…");
    h.run_steps(3);
    assert_eq!(h.query_all_by_label("Развёртка UV").count(), 1, "второй развёртки нет");
    relayout(&mut h, |l| l.current = "#main".into());
    run_command(&mut h, "Развёртка UV…");
    h.run_steps(3);
    assert!(h.query_by_label("Развёртка UV").is_some());
    // Закрыто всё: из пустого места открывается любая.
    relayout(&mut h, |l| l.set(Dock::default()));
    h.get_by_label("Все кости").click();
    h.run_steps(3);
    assert!(panel(&h, "Все кости").is_some());
}

/// Чужой макет в настройках не страшен, а размер панели тянется за границу.
#[test]
fn the_border_between_panels_moves() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("border");
    let mut h = open_panels(&fixture);
    let before = panel_at(&h, "3D-вид").left();
    pull(&mut h, pos2(before - 4.5, 500.0), pos2(before + 75.5, 500.0));
    assert!((panel_at(&h, "3D-вид").left() - before - 80.0).abs() < 2.0);
    let place = panel_at(&h, "Свойства");
    h.drag_at(place.center());
    h.step();
    h.hover_at(place.center() - vec2(500.0, -300.0));
    h.step();
    h.key_press(Key::Escape);
    h.step();
    h.drop_at(place.center() - vec2(500.0, -300.0));
    h.run_steps(2);
    assert_eq!(panel_at(&h, "Свойства"), place, "Escape отменил перенос");
}

fn click_with(harness: &mut Harness<'_, App>, spot: eframe::egui::Pos2, times: usize, modifiers: Modifiers) {
    clicks(harness, spot, times, modifiers, eframe::egui::PointerButton::Secondary);
}

fn double_click(harness: &mut Harness<'_, App>, spot: eframe::egui::Pos2) {
    clicks(harness, spot, 2, Modifiers::NONE, eframe::egui::PointerButton::Primary);
}

fn clicks(
    harness: &mut Harness<'_, App>,
    spot: eframe::egui::Pos2,
    times: usize,
    modifiers: Modifiers,
    button: eframe::egui::PointerButton,
) {
    use eframe::egui::Event;
    harness.hover_at(spot);
    harness.run();
    // Кадр теста длится четверть секунды, а в очереди каждое событие получает свой кадр. Чтобы
    // щелчки слились в двойной, они приходят в одном кадре.
    let input = harness.input_mut();
    input.events.push(Event::ModifiersChanged(modifiers));
    for _ in 0..times {
        for pressed in [true, false] {
            input.events.push(Event::PointerButton { pos: spot, button, pressed, modifiers });
        }
    }
    harness.step();
    harness.event(Event::ModifiersChanged(Modifiers::NONE));
    harness.run();
}

/// Двойной щелчок правой кнопкой по 3D-виду, как в PMX Editor: модель снова спереди, а с Ctrl
/// центр вращения встаёт на поверхность под указателем.
#[test]
fn a_right_double_click_brings_the_front_view_back() {
    use eframe::egui::vec2;
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("front");
    let mut harness = open(&fixture.path, "info");
    let ctx = harness.ctx.clone();
    let ask = |harness: &mut Harness<'_, App>, what: &str| -> Vec<f32> {
        let answer = harness.state_mut().answer_plugin(&["camera", what], &ctx).unwrap();
        answer[0].split(',').map(|n| n.parse().unwrap()).collect()
    };
    let same = |a: &[f32], b: &[f32]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.01);
    let start = ask(&mut harness, "position");
    let on_face = at(&harness, [-3.0, 7.0, 0.0]);
    drag(&mut harness, on_face, on_face + vec2(90.0, 40.0));
    let turned = ask(&mut harness, "position");
    assert!(!same(&start, &turned));
    // Один щелчок ничего не меняет, двойной возвращает исходный вид.
    click_with(&mut harness, on_face, 1, Modifiers::NONE);
    assert!(same(&turned, &ask(&mut harness, "position")));
    click_with(&mut harness, on_face, 2, Modifiers::NONE);
    assert!(same(&start, &ask(&mut harness, "position")), "{start:?} {:?}", ask(&mut harness, "position"));

    let on_face = at(&harness, [-3.0, 7.0, 0.0]);
    click_with(&mut harness, on_face, 2, Modifiers::COMMAND);
    let eye = ask(&mut harness, "position");
    assert!(near([eye[0], eye[1], 0.0], [-3.0, 7.0, 0.0], 0.1), "камера смотрит в точку под указателем: {eye:?}");
}

/// Правая кнопка по строке списка: строка выбирается, и меню делает то же, что в PMX Editor.
#[test]
fn lists_have_a_right_click_menu() {
    use pmx_doc::ops::List;
    let Some(_gpu) = gpu_slot() else { return };
    for old in [false, true] {
        let fixture = Fixture::new(if old { "menu-old" } else { "menu-new" });
        let mut harness = open(&fixture.path, "materials");
        if old {
            legacy(&mut harness);
        }
        let row = |harness: &Harness<'_, App>, name: &str| harness.get_all_by_label_contains(name).last().unwrap().rect().center();
        let menu = |harness: &mut Harness<'_, App>, name: &str, item: &str| {
            let spot = row(harness, name);
            click_with(harness, spot, 1, Modifiers::NONE);
            harness.get_all_by_label(item).last().unwrap_or_else(|| panic!("нет пункта «{item}»")).click();
            harness.run();
        };
        let spot = row(&harness, "кожа");
        click_with(&mut harness, spot, 1, Modifiers::NONE);
        assert_eq!(harness.state().selected_all(List::Materials), [1], "щелчок правой кнопкой выбирает строку");
        shot(&mut harness, if old { "menu_old" } else { "menu_new" });
        harness.key_press(Key::Escape);
        harness.run();

        menu(&mut harness, "ткань", if old { "Копировать (без имени)" } else { "Копировать свойства без имени" });
        menu(&mut harness, "кожа", if old { "Вставить" } else { "Вставить свойства" });
        if old {
            // Прежний вид берёт свойства из буфера обмена; в тесте его ответ приходит от нас.
            use pmx_doc::{material_text, ops::material::Part};
            let p = pmx(&harness);
            harness.event(eframe::egui::Event::Paste(material_text::write(p, &p.materials[0], &Part::ALL[2..])));
            harness.run();
        }
        let p = pmx(&harness);
        assert_eq!((p.materials[1].name.as_str(), p.materials[1].ambient), ("кожа", [1.0, 0.0, 0.0]));

        harness.state_mut().select_many(List::Materials, &[0, 1]);
        harness.run();
        menu(&mut harness, "кожа", "Объединить");
        let p = pmx(&harness);
        assert_eq!((p.materials.len(), p.materials[0].name.as_str(), p.materials[0].index_count), (1, "ткань", 6));
        assert_eq!(harness.state().last_error(), None);
    }
}

/// То же в окне «Маскировка», где материалы отмечают флажками.
#[test]
fn the_masking_window_has_a_right_click_menu() {
    use pmx_doc::ops::List;
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("menu-mask");
    let mut harness = open(&fixture.path, "info");
    run(&mut harness, "Маскировка…");
    let menu = |harness: &mut Harness<'_, App>, name: &str, item: &str| {
        let spot = harness.get_by_label(name).rect().center();
        click_with(harness, spot, 1, Modifiers::NONE);
        shot(harness, "menu_mask");
        harness.get_all_by_label(item).last().unwrap_or_else(|| panic!("нет пункта «{item}»")).click();
        harness.run();
    };
    menu(&mut harness, "1: кожа", "Выбрать грани");
    assert_eq!(harness.state().selected_all(List::Materials), [1]);
    assert_eq!(harness.state().selected_vertices(), [0, 2, 3]);
    menu(&mut harness, "1: кожа", "Показать только выбранные");
    menu(&mut harness, "1: кожа", "Удалить скрытые материалы");
    assert_eq!(pmx(&harness).materials.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(), ["кожа"]);
    undo(&mut harness);
    assert_eq!(pmx(&harness).materials.len(), 2);
}

/// Рабочие окна прежнего вида: маска по весу и материалам, показ, выделение.
#[test]
fn legacy_windows_mask_show_and_select_like_pmx_editor() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("старые-окна");
    let mut harness = open(&fixture.path, "vertices");
    legacy(&mut harness);
    run(&mut harness, "Маскировка…");
    let total = pmx(&harness).vertices.len();
    press(&mut harness, Role::RadioButton, "Вес");
    // Ни одна кость не отмечена: видеть нечего.
    let masked = |h: &Harness<'_, App>| h.state().hidden().1.iter().filter(|m| **m).count();
    assert_eq!(masked(&harness), total);
    shot(&mut harness, "маскировка");
    press(&mut harness, Role::CheckBox, "0: центр");
    let held = |bone: i32, p: &mmd_format::pmx::Pmx| {
        let strong = |v: &&mmd_format::pmx::Vertex| pmx_doc::weights::influences(&v.skinning).iter().any(|(b, w)| *b == bone && *w >= 0.5);
        p.vertices.iter().filter(strong).count()
    };
    assert_eq!(masked(&harness), total - held(0, pmx(&harness)), "слабее половины — не в счёт");
    press(&mut harness, Role::RadioButton, "Матер");
    shot(&mut harness, "маскировка-2");
    // Материал прячет и свои вершины; «±» убирает материалы выбранных граней, «−» обращает отметки.
    press(&mut harness, Role::CheckBox, "1: кожа");
    assert_eq!(harness.state().hidden().0, [false, true]);
    assert_eq!(masked(&harness), 1);
    click(&mut harness, "-");
    assert_eq!(harness.state().hidden().0, [true, false]);
    click(&mut harness, "+");
    assert_eq!(harness.state().hidden().0, [false, false]);
    harness.get_by_role_and_label(Role::CheckBox, "1: кожа").click_secondary();
    harness.run();
    shot(&mut harness, "маскировка-меню");
    press(&mut harness, Role::Button, "Отменить выбор");
    assert!(harness.state().hidden().0.iter().all(|h| *h));
    click(&mut harness, "Показ");
    assert!(harness.state().hidden().0.iter().all(|h| !h), "отжатый «Показ» показывает всё");
    click(&mut harness, "Показ");
    assert!(harness.state().hidden().0.iter().all(|h| *h), "и помнит отметки");
    press(&mut harness, Role::RadioButton, "Нормально");
    assert!(harness.state().hidden().0.iter().all(|h| !h));
    run(&mut harness, "Маскировка…");

    run(&mut harness, "Параметры отображения…");
    press(&mut harness, Role::CheckBox, "Скрытые кости");
    assert!(harness.state().settings().old_display.hidden_bones);
    shot(&mut harness, "отображение-1");
    for page in ["2", "3", "4"] {
        click(&mut harness, &format!("  {page}  "));
        shot(&mut harness, &format!("отображение-{page}"));
    }
    // «Параметры тени»: своё окно, цифры — как у PMX Editor.
    click(&mut harness, "  3  ");
    click(&mut harness, "Настр");
    let shadow = |h: &Harness<'_, App>| h.state().settings().old_display.old.shadow;
    assert_eq!(shadow(&harness), pmx_app::settings::OldShadow::default());
    fill(&mut harness, "Порог видимости", "5");
    harness.key_press(Key::Enter);
    harness.run();
    assert!((shadow(&harness).margin - 0.005).abs() < 1e-6);
    press(&mut harness, Role::RadioButton, "Выбрать");
    fill(&mut harness, "Размер области тени", "7");
    harness.key_press(Key::Enter);
    harness.run();
    assert_eq!((shadow(&harness).manual, shadow(&harness).range), (true, 7.0));
    shot(&mut harness, "тень");
    click(&mut harness, "  4  ");
    fill(&mut harness, "Размер точек", "4");
    harness.key_press(Key::Enter);
    harness.run();
    assert_eq!(harness.state().settings().old_display.dot_size, 4.0);
    run(&mut harness, "Параметры отображения…");

    run(&mut harness, "Параметры выбора…");
    press(&mut harness, Role::RadioButton, "δ Своб");
    fill(&mut harness, "Радиус круга", "25");
    harness.key_press(Key::Enter);
    harness.run();
    shot(&mut harness, "выделение");
}

/// Ручка тянет выбранное, режимы показа и четыре вида — как в 3D-окне PMX Editor.
#[test]
fn the_old_view_has_the_handle_modes_and_four_panes() {
    use pmx_app::settings::OldMode;
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("старая-ручка");
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    in_view(&mut harness);
    harness.key_press(Key::B);
    harness.run();
    let head = at(&harness, [0.0, 8.0, 0.0]);
    drag(&mut harness, head - eframe::egui::vec2(12.0, 12.0), head + eframe::egui::vec2(12.0, 12.0));
    let before = pmx(&harness).bones[1].position;
    // За середину ручки кость ходит по плоскости экрана.
    drag(&mut harness, head, head + eframe::egui::vec2(60.0, 0.0));
    let after = pmx(&harness).bones[1].position;
    assert!(after[0] > before[0] + 1.0 && near([before[0], after[1], after[2]], before, 0.01), "{before:?} → {after:?}");
    undo(&mut harness);
    assert_eq!(pmx(&harness).bones[1].position, before, "одно движение — один шаг отмены");

    for (n, (item, mode)) in [
        ("Плоский", OldMode::Flat),
        ("Сетка цветная", OldMode::Wire),
        ("Сетка с заливкой", OldMode::SolidWire),
        ("Сетка", OldMode::EdgeWire),
        ("Вес", OldMode::Weight),
        ("Тип веса", OldMode::WeightType),
        ("UV", OldMode::Uv),
        ("Обычный", OldMode::Solid),
    ]
    .into_iter()
    .enumerate()
    {
        press(&mut harness, Role::Button, "Режим");
        press(&mut harness, Role::CheckBox, item);
        assert_eq!(harness.state().settings().old_display.old.mode, mode, "{item}");
        shot(&mut harness, &format!("режим-{n}"));
    }
    harness.key_press(Key::F12);
    harness.run();
    shot(&mut harness, "четыре-вида");
}

/// Нажать элемент заданного рода: подписи окон прежнего вида повторяются в форме.
fn press(harness: &mut Harness<'_, App>, role: Role, label: &str) {
    harness.get_all_by_role_and_label(role, label).last().unwrap().click();
    harness.run();
}

/// Потянуть ручку окна на столько точек.
fn pull_grip(harness: &mut Harness<'_, App>, name: &str, by: eframe::egui::Vec2) {
    let from = harness.get_by_role_and_label(Role::Button, name).rect().center();
    drag(harness, from, from + by);
}

#[test]
fn legacy_object_window_drags_and_remembers() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("старый-объект");
    let mut harness = open(&fixture.path, "vertices");
    legacy(&mut harness);
    run(&mut harness, "Параметры объекта…");
    run(&mut harness, "Выбрать всё");
    shot(&mut harness, "объект-1");
    let before = pmx(&harness).vertices[0].position;
    pull_grip(&mut harness, "Тянуть: Движ X", vec2(100.0, 0.0));
    let after = pmx(&harness).vertices[0].position;
    assert!((after[0] - before[0] - 4.0).abs() < 0.05 && after[1] == before[1], "{before:?} → {after:?}");
    undo(&mut harness);
    assert_eq!(pmx(&harness).vertices[0].position, before, "вся протяжка — один шаг");

    click(&mut harness, "Запомнить в ячейку 1");
    run(&mut harness, "Снять выбор");
    assert!(harness.state().selected_vertices().is_empty());
    click(&mut harness, "Выбрать из ячейки 1");
    assert_eq!(harness.state().selected_vertices().len(), 4);

    press(&mut harness, Role::Tab, "Цифр");
    fill(&mut harness, "Поворот Z", "90");
    harness.key_press(Key::Enter);
    harness.run();
    shot(&mut harness, "объект-2");
    press(&mut harness, Role::Button, "Вращ");
    // Отсчёт — ноль: (−5, 0) переходит в (0, −5).
    let turned = pmx(&harness).vertices[0].position;
    assert!(turned[0].abs() < 1e-3 && (turned[1] + 5.0).abs() < 1e-3, "{turned:?}");
    undo(&mut harness);
    press(&mut harness, Role::Tab, "Норм");
    shot(&mut harness, "объект-3");
    pull_grip(&mut harness, "Тянуть: вдоль нормалей", vec2(0.0, -50.0));
    let moved = pmx(&harness).vertices[0].position;
    assert!((moved[2] - before[2] + 2.0).abs() < 0.05, "{moved:?}");
    press(&mut harness, Role::Tab, "UV");
    shot(&mut harness, "объект-4");
    fill(&mut harness, "Значение U", "0.25");
    harness.key_press(Key::Enter);
    harness.run();
    press(&mut harness, Role::Button, "Прим");
    assert!(pmx(&harness).vertices.iter().all(|v| v.uv == [0.25, 0.0]));

    // Всё сошлось в одной точке: дальше листа оно не уходит, а появляется с другой стороны.
    pull_grip(&mut harness, "Тянуть: UV Движ U", vec2(-900.0, 0.0));
    let looped = pmx(&harness).vertices[0].uv[0];
    assert!((looped - 0.15).abs() < 0.02, "{looped}");
}

#[test]
fn legacy_object_window_edits_both_sides_and_keeps_its_menu() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("старое-отражение");
    let mut harness = open(&fixture.path, "vertices");
    legacy(&mut harness);
    run(&mut harness, "Параметры объекта…");
    let start = pmx(&harness).clone();
    let place = |h: &Harness<'_, App>, v: usize| pmx(h).vertices[v].position;
    let pair = (1..4).find(|v| {
        let ([ax, ay, az], [bx, by, bz]) = (start.vertices[0].position, start.vertices[*v].position);
        (ax + bx).abs() < 1e-4 && ay == by && az == bz
    });
    let pair = pair.expect("в образце есть пара");
    harness.state_mut().pick_vertices([0]);
    harness.run();
    press(&mut harness, Role::CheckBox, "Отражение");
    pull_grip(&mut harness, "Тянуть: Движ X", vec2(50.0, 0.0));
    let ([a, ..], [b, ..]) = (place(&harness, 0), place(&harness, pair));
    assert!((a + b).abs() < 1e-4 && a != start.vertices[0].position[0], "{a} {b}");
    // Пары находятся один раз: стороны разошлись, а связь осталась.
    press(&mut harness, Role::Tab, "Цифр");
    fill(&mut harness, "Сдвиг Y", "2");
    harness.key_press(Key::Enter);
    harness.run();
    press(&mut harness, Role::Button, "Движ");
    assert_eq!(place(&harness, pair)[1], start.vertices[pair].position[1] + 2.0);
    undo(&mut harness);
    undo(&mut harness);
    assert_eq!(pmx(&harness), &start, "обе стороны — один шаг");

    // «Фиксировать» держит то, что напротив, и само включает отражение.
    press(&mut harness, Role::CheckBox, "Отражение");
    press(&mut harness, Role::Button, "Фиксировать");
    assert!(harness.get_by_role_and_label(Role::CheckBox, "Отражение").accesskit_node().toggled().is_some());
    press(&mut harness, Role::Button, "Движ");
    assert_eq!(place(&harness, pair)[1], start.vertices[pair].position[1] + 2.0);
    undo(&mut harness);

    // Правая кнопка на «Движ» — меню чисел, с Ctrl — другой знак, с Shift — нули.
    let button = harness.get_all_by_role_and_label(Role::Button, "Движ").last().unwrap().rect().center();
    let value = |h: &Harness<'_, App>| h.get_by_label("Сдвиг Y").value().unwrap_or_default();
    clicks(&mut harness, button, 1, Modifiers::COMMAND, eframe::egui::PointerButton::Secondary);
    assert_eq!(value(&harness), "-2.00");
    clicks(&mut harness, button, 1, Modifiers::SHIFT, eframe::egui::PointerButton::Secondary);
    assert_eq!(value(&harness), "0.00");
    press(&mut harness, Role::Button, "Правка");
    press(&mut harness, Role::Button, "Зеркальное отображение");
    shot(&mut harness, "объект-меню");
}

#[test]
fn legacy_building_windows_make_vertices_bones_bodies_and_figures() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("старая-постройка");
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    run(&mut harness, "Построение щелчками…");
    shot(&mut harness, "расширенное-1");
    let start = pmx(&harness).clone();
    let seen = |h: &Harness<'_, App>, p: [f32; 3], spot: eframe::egui::Pos2| at(h, p).distance(spot) < 2.0;
    let left = eframe::egui::PointerButton::Primary;

    // Угол ставится и тут же едет за мышью; третий делает грань, и всё это — один шаг.
    press(&mut harness, Role::Button, "Пуск");
    let spots = [[5.6, 3.0, 0.0], [7.0, 3.0, 0.0], [7.0, 5.0, 0.0]].map(|p| at(&harness, p));
    let moved = at(&harness, [5.6, 1.5, 0.0]);
    drag(&mut harness, spots[0], moved);
    clicks(&mut harness, spots[1], 1, Modifiers::NONE, left);
    let (count, faces) = (start.vertices.len(), start.faces.len());
    assert_eq!((pmx(&harness).vertices.len(), pmx(&harness).faces.len()), (count + 2, faces));
    assert!(seen(&harness, pmx(&harness).vertices[count].position, moved));
    shot(&mut harness, "расширенное-грань");
    clicks(&mut harness, spots[2], 1, Modifiers::NONE, left);
    assert_eq!((pmx(&harness).vertices.len(), pmx(&harness).faces.len()), (count + 3, faces + 3));
    undo(&mut harness);
    assert_eq!((pmx(&harness).vertices.len(), pmx(&harness).faces.len()), (count + 2, faces));
    undo(&mut harness);
    undo(&mut harness);
    assert_eq!(pmx(&harness), &start);

    // Цепочка тел: между новым и прежним — привязка посередине.
    press(&mut harness, Role::Tab, "Физ - Прив");
    clicks(&mut harness, spots[0], 1, Modifiers::NONE, left);
    clicks(&mut harness, spots[1], 1, Modifiers::NONE, left);
    let (bodies, joints) = (start.rigid_bodies.len(), start.joints.len());
    let p = pmx(&harness).clone();
    assert_eq!((p.rigid_bodies.len(), p.joints.len()), (bodies + 2, joints + 1));
    let joint = p.joints.last().unwrap();
    assert_eq!((joint.body_a, joint.body_b), (bodies as i32, bodies as i32 + 1));
    assert!(seen(&harness, joint.position, spots[0].lerp(spots[1], 0.5)), "{:?}", joint.position);
    assert_eq!(p.rigid_bodies[bodies].mode, mmd_format::pmx::BodyMode::Dynamic);
    shot(&mut harness, "расширенное-3");
    // Тело — к кости: сперва тело, потом кость.
    press(&mut harness, Role::RadioButton, "Объед. см. кост.");
    let bone = at(&harness, start.bones[1].position);
    clicks(&mut harness, spots[0], 1, Modifiers::NONE, left);
    clicks(&mut harness, bone, 1, Modifiers::NONE, left);
    assert_eq!(pmx(&harness).rigid_bodies[bodies].bone, 1);

    // Цепочка костей и возврат последней.
    press(&mut harness, Role::Tab, "Кость");
    clicks(&mut harness, spots[1], 1, Modifiers::NONE, left);
    clicks(&mut harness, spots[2], 1, Modifiers::NONE, left);
    let bones = start.bones.len();
    let links = |h: &Harness<'_, App>| (pmx(h).bones[bones].tail_bone, pmx(h).bones[bones + 1].parent);
    assert_eq!(links(&harness), (bones as i32 + 1, bones as i32));
    shot(&mut harness, "расширенное-2");
    press(&mut harness, Role::Button, "Удал.");
    assert_eq!(links(&harness).1, -1);
    // Выключенный режим возвращает вид, каким он был.
    press(&mut harness, Role::Button, "Пуск");
    assert!(harness.state().selected_vertices().is_empty());

    // Нож режет только рёбра, которые линия пересекла.
    press(&mut harness, Role::Button, "Пуск: резать");
    let before = pmx(&harness).vertices.len();
    let (from, to) = (at(&harness, [-7.0, 4.0, 0.0]), at(&harness, [-4.5, 4.0, 0.0]));
    drag(&mut harness, from, to);
    assert_eq!(pmx(&harness).vertices.len(), before + 1, "задето одно крайнее ребро");
    press(&mut harness, Role::Button, "Пуск: резать");
    press(&mut harness, Role::Button, "Действие");
    shot(&mut harness, "расширенное-меню");
    harness.key_press(Key::Escape);
    harness.run();
    run(&mut harness, "Построение щелчками…");

    run(&mut harness, "Создать фигуру…");
    press(&mut harness, Role::Tab, "Плоскость");
    press(&mut harness, Role::RadioButton, "X - Z");
    shot(&mut harness, "примитивы");
    let first = pmx(&harness).vertices.len();
    press(&mut harness, Role::Button, "Создать");
    let p = pmx(&harness);
    assert_eq!(p.vertices.len(), first + 11 * 11);
    assert!(p.vertices[first..].iter().all(|v| v.position[1] == 0.0), "плоскость лежит");
}

#[test]
fn legacy_weight_window_paints_picks_and_draws_a_transition() {
    use pmx_doc::weights::weight_of;
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("старый-вес");
    let mut harness = open(&fixture.path, "vertices");
    legacy(&mut harness);
    harness.state_mut().pick_vertices([]);
    run(&mut harness, "Кисть весов");
    press(&mut harness, Role::Button, "Пуск");
    press(&mut harness, Role::Button, "50");
    shot(&mut harness, "вес-1");
    // Shift+щелчок берёт кость.
    let place = at(&harness, pmx(&harness).bones[1].position);
    clicks(&mut harness, place, 1, Modifiers::SHIFT, eframe::egui::PointerButton::Primary);
    let spot = pmx(&harness).vertices[0].position;
    let place = at(&harness, spot);
    let before = harness.state().document().unwrap().revision();
    clicks(&mut harness, place, 1, Modifiers::NONE, eframe::egui::PointerButton::Primary);
    assert_ne!(harness.state().document().unwrap().revision(), before);
    assert_eq!(harness.state().document().unwrap().undo_label(), Some("Кисть весов"));
    let near: Vec<f32> = pmx(&harness).vertices.iter().filter(|v| v.position == spot).map(|v| weight_of(&v.skinning, 1)).collect();
    assert!(near.iter().any(|w| (w - 0.5).abs() < 1e-3), "{near:?}");
    assert!(near.iter().all(|w| (w - 0.5).abs() < 1e-3), "{near:?}");
    // Пипетка берёт вес вершины под курсором.
    press(&mut harness, Role::Button, "100");
    clicks(&mut harness, place, 1, Modifiers::COMMAND, eframe::egui::PointerButton::Primary);
    clicks(&mut harness, place, 1, Modifiers::NONE, eframe::egui::PointerButton::Primary);
    let near: Vec<f32> = pmx(&harness).vertices.iter().filter(|v| v.position == spot).map(|v| weight_of(&v.skinning, 1)).collect();
    assert!(near.iter().all(|w| (w - 0.5).abs() < 1e-3), "{near:?}");
    // Четыре кости и переход. На UV переходят, только остановив рисование.
    press(&mut harness, Role::Button, "Четыре кости сразу");
    press(&mut harness, Role::Button, "50");
    shot(&mut harness, "вес-4");
    press(&mut harness, Role::Button, "Пуск");
    press(&mut harness, Role::Button, "Рисование UV");
    shot(&mut harness, "вес-uv");
    press(&mut harness, Role::Button, "Переход вдоль линии");
    press(&mut harness, Role::Button, "Пуск");
    shot(&mut harness, "вес-переход");
    let all = pmx(&harness).vertices.len();
    harness.state_mut().pick_vertices(0..all);
    let heights: Vec<f32> = pmx(&harness).vertices.iter().map(|v| v.position[1]).collect();
    let (low, high) = heights.iter().fold((f32::MAX, f32::MIN), |(a, b), h| (a.min(*h), b.max(*h)));
    // «↑»: полный вес там, откуда ведут.
    let (from, to) = (at(&harness, [0.0, high, 0.0]) - vec2(0.0, 6.0), at(&harness, [0.0, low, 0.0]) + vec2(0.0, 6.0));
    drag(&mut harness, from, to);
    let p = pmx(&harness);
    let own = |edge: f32| p.vertices.iter().filter(move |v| (v.position[1] - edge).abs() < 1e-4);
    assert!(own(low).all(|v| weight_of(&v.skinning, 1) < 0.1), "внизу веса нет");
    assert!(own(high).all(|v| weight_of(&v.skinning, 1) > 0.9), "вверху — целиком");
    run(&mut harness, "Кисть весов");
}

#[test]
fn legacy_selection_helper_and_morph_sliders_work() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("старый-помощник");
    let mut harness = open(&fixture.path, "vertices");
    legacy(&mut harness);
    harness.state_mut().pick_vertices([0, 1, 2]);
    run(&mut harness, "Наборы выбора…");
    press(&mut harness, Role::Button, "Загрузить");
    shot(&mut harness, "помощник");
    harness.state_mut().pick_vertices([1]);
    harness.run();
    press(&mut harness, Role::Button, "Выбр");
    assert_eq!(harness.state().selected_vertices(), [0, 1, 2]);
    // Набор: имя спрашивают, а выбранный в списке набор сразу выбирается в 3D-виде.
    press(&mut harness, Role::Button, " + ");
    press(&mut harness, Role::Button, "OK");
    harness.state_mut().pick_vertices([3]);
    harness.run();
    press(&mut harness, Role::Button, "Загрузить");
    press(&mut harness, Role::Button, " + ");
    press(&mut harness, Role::Button, "OK");
    press(&mut harness, Role::ComboBox, "Готовый набор");
    press(&mut harness, Role::Button, "0 : Пресет1");
    assert_eq!(harness.state().selected_vertices(), [0, 1, 2]);
    // Строка списка выбирает вершину и даёт позицию, на которую встаёт выбранное.
    let row = harness.get_all_by_role(Role::ListBoxOption).last().unwrap().rect().center();
    clicks(&mut harness, row, 1, Modifiers::NONE, eframe::egui::PointerButton::Primary);
    assert_eq!(harness.state().selected_vertices(), [2]);
    shot(&mut harness, "помощник-набор");
    let place = pmx(&harness).vertices[2].position;
    harness.state_mut().pick_vertices([0]);
    harness.run();
    run(&mut harness, "Поставить на позицию помощника: X");
    let own = pmx(&harness).vertices[0].position;
    assert_eq!((own[0], own[1]), (place[0], 0.0));
    run(&mut harness, "Поставить как главный");
    assert_eq!(pmx(&harness).vertices[0].position, own, "первая из собранных — она сама");
    undo(&mut harness);
    run(&mut harness, "Наборы выбора…");

    harness.state_mut().set_physics(false);
    run(&mut harness, "Регулятор морфа…");
    let count = pmx(&harness).morphs.len();
    press(&mut harness, Role::Button, "Правка");
    press(&mut harness, Role::Button, "Выбрать всё");
    shot(&mut harness, "регулятор-морфа");
    let name = format!("Сила: {}", pmx(&harness).morphs[0].name);
    fill(&mut harness, &name, "0.5");
    harness.key_press(Key::Enter);
    harness.run();
    // Отмеченные ходят вместе.
    assert!((0..count).all(|m| harness.state().morph_weight(m) == 0.5));
}

#[test]
fn legacy_morph_editor_builds_a_morph_from_what_was_changed() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("старый-морф");
    let mut harness = open(&fixture.path, "vertices");
    legacy(&mut harness);
    let before = pmx(&harness).clone();
    let left = |h: &mut Harness<'_, App>, run: &dyn Fn(&mut App)| {
        run(h.state_mut().sculpted().expect("редактор открыт")[0]);
        h.run();
    };
    let shape = |h: &mut Harness<'_, App>, side: usize| {
        h.state_mut().sculpted().expect("редактор открыт")[side].document().unwrap().pmx().vertices[1].position
    };
    run(&mut harness, "Собрать морф правкой…");
    fill(&mut harness, "Имя морфа", "сдвиг");
    harness.key_press(Key::Enter);
    harness.run();
    let ctx = harness.ctx.clone();
    left(&mut harness, &|a| {
        a.pick_vertices([1, 2]);
        assert!(a.run_command("Параметры объекта…", &ctx));
    });
    pull_grip(&mut harness, "Тянуть: Движ X", vec2(40.0, 0.0));
    left(&mut harness, &|a| assert!(a.run_command("Параметры объекта…", &ctx)));
    let shaped = shape(&mut harness, 0);
    assert_ne!(shaped, before.vertices[1].position);
    assert_eq!(pmx(&harness), &before, "лепят копию, а не саму модель");
    press(&mut harness, Role::Button, "Отразить");
    assert_eq!(shape(&mut harness, 1), before.vertices[1].position, "ползунок пока на нуле");
    let track = harness.get_by_role_and_label(Role::Slider, "Проверка морфа").rect();
    drag(&mut harness, track.left_center() + vec2(9.0, 0.0), track.right_center() + vec2(4.0, 0.0));
    assert_eq!(shape(&mut harness, 1), shaped, "справа морф в полную силу");
    shot(&mut harness, "редактор-морфа");

    // Клавиши слышит редактор, а не главное окно.
    harness.key_press_modifiers(Modifiers::COMMAND, Key::M);
    harness.run();
    press(&mut harness, Role::Button, "Нет");
    harness.key_press_modifiers(Modifiers::COMMAND, Key::I);
    harness.run();
    assert_eq!(shape(&mut harness, 0), before.vertices[1].position);
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    harness.run();
    assert_eq!(shape(&mut harness, 0), shaped);

    press(&mut harness, Role::Button, "Добавить");
    press(&mut harness, Role::Button, "Да");
    press(&mut harness, Role::Button, "Нет");
    assert!(harness.state_mut().sculpted().is_none());
    let p = pmx(&harness);
    assert_eq!(p.vertices, before.vertices);
    assert_eq!(p.morphs.len(), before.morphs.len() + 1);
    let morph = p.morphs.last().unwrap();
    let mmd_format::pmx::MorphOffsets::Vertex(rows) = &morph.offsets else { panic!("морф вершин") };
    assert_eq!((morph.name.as_str(), rows.len(), rows[0].vertex), ("сдвиг", 2, 1));
    assert!((rows[0].offset[0] - (shaped[0] - before.vertices[1].position[0])).abs() < 1e-5);

    // Готовый морф открывается в том же окне; отказ ничего не меняет.
    run(&mut harness, "Открыть редактор морфа");
    assert_eq!(shape(&mut harness, 0), shaped);
    shot(&mut harness, "редактор-морфа-правка");
    press(&mut harness, Role::Button, "Отмена");
    press(&mut harness, Role::Button, "Да");
    assert!(harness.state_mut().sculpted().is_none());
    assert_eq!(pmx(&harness).morphs.len(), before.morphs.len() + 1);

    // Другая модель с той же сеткой сразу становится морфом.
    let mut other = before.clone();
    other.vertices[3].position[1] += 1.0;
    let file = fixture.path.with_file_name("улыбка.pmx");
    other.save(&file).unwrap();
    run(&mut harness, "Собрать морф правкой…");
    // Посторонний файл при размере 1 губит всё создание, как в старом редакторе.
    let alien = fixture.path.with_file_name("записка.txt");
    fs::write(&alien, "нет").unwrap();
    let morphs = pmx(&harness).morphs.len();
    harness.state_mut().sculpt_files(vec![file.clone(), alien.clone()]);
    harness.run();
    press(&mut harness, Role::Button, "Да");
    press(&mut harness, Role::Button, "OK");
    assert_eq!(harness.state().asked(), Some("Не удалось создать морф."));
    press(&mut harness, Role::Button, "OK");
    press(&mut harness, Role::Button, "Да");
    assert_eq!(pmx(&harness).morphs.len(), morphs);
    // Отказ от размера значит «размер 1».
    harness.state_mut().sculpt_files(vec![file]);
    harness.run();
    press(&mut harness, Role::Button, "Да");
    harness.get_all_by_role_and_label(Role::Button, "Отмена").last().unwrap().click();
    harness.run();
    assert_eq!(harness.state().asked(), Some("1Создан для каждого морфа."));
    press(&mut harness, Role::Button, "OK");
    press(&mut harness, Role::Button, "Нет");
    let morph = pmx(&harness).morphs.last().unwrap();
    assert_eq!(morph.name, "улыбка");
    assert!(matches!(&morph.offsets, mmd_format::pmx::MorphOffsets::Vertex(rows) if rows.len() == 1 && rows[0].vertex == 3));
}

#[test]
fn legacy_little_windows_change_names_tags_and_uv() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("старые-мелкие");
    let mut harness = open(&fixture.path, "vertices");
    legacy(&mut harness);
    run(&mut harness, "Имена…");
    shot(&mut harness, "имена-1");
    let first = pmx(&harness).clone();
    let area = |h: &Harness<'_, App>| h.get_by_role_and_label(Role::TextInput, "Имена по строкам").value().unwrap();
    let steps = |h: &Harness<'_, App>| h.state().document().unwrap().undo_steps();
    let before = steps(&harness);
    // Замена: пары в кавычках; пустое и незнакомое не трогается.
    press(&mut harness, Role::Button, "Имена");
    assert_eq!(area(&harness), "\"центр\", \"центр\"\n\"голова\", \"голова\"\n");
    fill(&mut harness, "Имена по строкам", "\"центр\", \"ось, главная\"");
    // Первая пара для имени главнее следующих, так что новая строка ничего не меняет.
    press(&mut harness, Role::Button, "Пуск");
    press(&mut harness, Role::Button, "Да");
    press(&mut harness, Role::Button, "OK");
    assert_eq!(pmx(&harness).bones[0].name, "центр");
    // Подряд: имена с новой строки.
    press(&mut harness, Role::RadioButton, "Послед.");
    press(&mut harness, Role::RadioButton, "EN");
    press(&mut harness, Role::Button, "Словарь");
    press(&mut harness, Role::Button, "Да");
    assert_eq!(area(&harness).lines().count(), 2);
    shot(&mut harness, "имена-2");
    for list in ["Кости", "Мат."] {
        press(&mut harness, Role::RadioButton, list);
        press(&mut harness, Role::Button, "Словарь");
        press(&mut harness, Role::Button, "Да");
        press(&mut harness, Role::Button, "Пуск");
        press(&mut harness, Role::Button, "Да");
        press(&mut harness, Role::Button, "OK");
    }
    assert_eq!(pmx(&harness).materials[1].name_en, "кожа");
    assert!(!pmx(&harness).bones[1].name_en.is_empty());
    assert_eq!(steps(&harness), before + 1, "всё, что сделало окно, — один шаг");
    // Имена привязок — из каркасов; «Сброс» возвращает модель целиком.
    press(&mut harness, Role::RadioButton, "Каркс");
    press(&mut harness, Role::Button, "Правка");
    shot(&mut harness, "имена-меню");
    press(&mut harness, Role::Button, "Имя кости из каркаса");
    assert_eq!(area(&harness).lines().count(), first.rigid_bodies.len());
    press(&mut harness, Role::Button, "Правка");
    press(&mut harness, Role::Button, "Сброс");
    press(&mut harness, Role::Button, "Да");
    assert_eq!(pmx(&harness), &first);
    run(&mut harness, "Закрыть дополнительные окна");
    harness.run();

    run(&mut harness, "Теги модели…");
    fill(&mut harness, "Значение тега", "readme.txt");
    harness.key_press(Key::Enter);
    harness.run();
    press(&mut harness, Role::Button, "Добавить теги");
    shot(&mut harness, "теги");
    press(&mut harness, Role::Button, "OK");
    assert!(pmx(&harness).info.comment_en.contains("<readme>readme.txt</readme>"));
    run(&mut harness, "Закрыть дополнительные окна");
    harness.run();

    harness.state_mut().pick_vertices(0..4);
    run(&mut harness, "Скопировать UV между наборами…");
    shot(&mut harness, "копирование-uv");
    press(&mut harness, Role::Button, "OK");
    assert_eq!(harness.state().asked(), Some("Скопирован."));
    press(&mut harness, Role::Button, "OK");
    let p = pmx(&harness);
    assert_eq!(p.header.additional_uv_count, 1);
    assert_eq!(p.vertices[2].additional_uv[0][..2], p.vertices[2].uv);

    run(&mut harness, "Область декали…");
    shot(&mut harness, "область-декали");
    press(&mut harness, Role::Button, "OK");

    // Выбраны грани двух материалов: окно ждёт, пока останется один.
    run(&mut harness, "Морфы кадров…");
    assert!(harness.get_by_role_and_label(Role::Button, "Создать").accesskit_node().is_disabled());
    harness.state_mut().pick_vertices([0, 1, 2]);
    harness.run();
    let ctx = harness.ctx.clone();
    let sheet = fixture.dir.join("кадры.png");
    let mut picture = image::RgbImage::from_pixel(64, 64, image::Rgb([200, 40, 40]));
    (0..32 * 32).for_each(|n| picture.put_pixel(32 + n % 32, n / 32, image::Rgb([40, 160, 40])));
    picture.save(&sheet).unwrap();
    harness.state_mut().frame_sheet(&ctx, sheet.clone());
    fill(&mut harness, "Имена кадров", "кадр\n\nтретий");
    fill(&mut harness, "Обрез сбоку", "8");
    harness.key_press(Key::Enter);
    harness.run();
    press(&mut harness, Role::Button, ">>");
    shot(&mut harness, "кадры");
    let morphs = pmx(&harness).morphs.len();
    press(&mut harness, Role::Button, "Создать");
    press(&mut harness, Role::Button, "OK");
    let p = pmx(&harness);
    let added = &p.morphs[morphs..];
    assert_eq!(added.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(), ["кадр", "третий", "UVSkinFlip"]);
    let mmd_format::pmx::MorphOffsets::Uv { offsets, .. } = &added[1].offsets else { panic!("морф развёртки") };
    assert_eq!((offsets.len(), offsets[0].offset), (3, [0.5, 0.5, 0.0, 0.0]));
    assert_eq!(p.textures[p.materials[0].texture as usize], "кадры.png");
    let across = |v: usize| p.vertices[v].uv[0];
    assert!([across(0), across(1), across(2)].iter().all(|u| (0.1249..0.3751).contains(u)), "поле в 8 точек из 64");
    run(&mut harness, "Закрыть дополнительные окна");

    run(&mut harness, "Картинка из кадров…");
    harness.state_mut().add_pictures(&ctx, vec![sheet.clone(), sheet.clone(), sheet]);
    harness.run();
    shot(&mut harness, "картинка-из-кадров");
    harness.state_mut().run_command("Закрыть дополнительные окна", &ctx);
    harness.run();
    run(&mut harness, "Закрыть дополнительные окна");
    harness.state_mut().select_many(pmx_doc::ops::List::Materials, &[0]);
    run(&mut harness, "Просмотр текстуры…");
    shot(&mut harness, "просмотр-текстур");
    press(&mut harness, Role::Button, "Вид");
    press(&mut harness, Role::Button, "Размер");
    shot(&mut harness, "просмотр-меню");
}

#[test]
fn legacy_weight_mirror_works_through_its_window() {
    use mmd_format::pmx::Skinning;
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("отразить-вес", |p| p.vertices[1].skinning = Skinning::Bdef2 { bones: [1, 0], weight: 0.75 });
    let mut harness = open(&fixture.path, "vertices");
    legacy(&mut harness);
    // Вершина напротив первой: чужая половина, без своих весов.
    let at = pmx(&harness).vertices[1].position;
    let other = pmx(&harness).vertices.iter().position(|v| v.position[0] == -at[0] && v.position[1] == at[1]).unwrap();
    harness.state_mut().pick_vertices([other]);
    run(&mut harness, "Отразить веса");
    shot(&mut harness, "отразить-веса");
    press_now(&mut harness, "Пуск");
    for _ in 0..200 {
        harness.step();
        if harness.query_by_label("Пуск").is_none() && pmx(&harness).vertices[other].skinning != (Skinning::Bdef1 { bone: 0 }) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    harness.run();
    assert_eq!(pmx(&harness).vertices[other].skinning, Skinning::Bdef2 { bones: [1, 0], weight: 0.75 });
    assert!(harness.query_by_label("Пуск").is_none(), "после расчёта окно закрывается само");
    undo(&mut harness);
    assert_eq!(pmx(&harness).vertices[other].skinning, Skinning::Bdef1 { bone: 0 });
}

#[test]
fn legacy_effect_window_keeps_one_effect_and_its_file() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("старый-эффект");
    let effect = fixture.dir.join("a & b.fx");
    std::fs::write(&effect, "это не эффект").unwrap();
    let info = pmx_app::FxInfo { enable: true, watch: false, edge: true, path: Some(effect.clone()) };
    let xml = info.to_xml();
    assert!(xml.contains("a &amp; b.fx") && xml.contains("<IsDefault>false</IsDefault>"));
    assert_eq!(pmx_app::FxInfo::from_xml(&xml), Some(info));
    let file = fixture.dir.join("fx.xml");
    std::fs::write(&file, xml).unwrap();
    let mut harness = open(&fixture.path, "materials");
    legacy(&mut harness);
    let shown = |h: &Harness<'_, App>| h.get_by_role_and_label(Role::TextInput, "Файл эффекта").value().unwrap_or_default();
    run(&mut harness, "Эффекты (.fx)…");
    assert_eq!(shown(&harness), "[デフォルトエフェクト]");
    harness.state_mut().load_fx(&file);
    harness.run();
    assert!(shown(&harness).ends_with("a & b.fx"));
    shot(&mut harness, "параметры-эффекта");
    press(&mut harness, Role::Button, "Отмена");
    run(&mut harness, "Эффекты (.fx)…");
    assert_eq!(shown(&harness), "[デフォルトエフェクト]", "отмена возвращает прежнее");
    press(&mut harness, Role::Button, "OK");
    assert!(harness.query_by_label("Файл эффекта").is_none());
}

#[test]
fn legacy_pose_slider_walks_between_two_poses() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("старые-позы");
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    harness.state_mut().set_physics(false);
    run(&mut harness, "Регулятор поз…");
    harness.state_mut().enter_pose();
    harness.state_mut().set_pose(1, [2.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0]);
    harness.run();
    press(&mut harness, Role::Button, "Правка");
    press(&mut harness, Role::Button, "Применить позу Б");
    press(&mut harness, Role::Button, "Да");
    let shift = |h: &Harness<'_, App>| h.state().pose_of(1).unwrap().0[0];
    press(&mut harness, Role::Button, "Поза А");
    assert_eq!(shift(&harness), 0.0);
    press(&mut harness, Role::Button, "Поза Б");
    assert_eq!(shift(&harness), 2.0);
    shot(&mut harness, "регулятор-поз");
    let slider = harness.get_by_role_and_label(Role::Slider, "От А до Б").rect();
    clicks(&mut harness, slider.center(), 1, Modifiers::NONE, eframe::egui::PointerButton::Primary);
    assert!((shift(&harness) - 1.0).abs() < 0.1, "{}", shift(&harness));
}

/// Списки прежнего вида живут своей жизнью: 3D-вид меняет в них строку, только когда выбран один объект.
#[test]
fn old_lists_follow_the_view_only_as_asked() {
    use pmx_doc::ops::List;
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("свой-выбор");
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    let number = |h: &Harness<App>, name: &str| h.get_by_role_and_label(Role::TextInput, name).value().unwrap_or_default();
    harness.state_mut().select_many(List::Bones, &[1]);
    harness.run();
    assert_eq!(number(&harness, "Кости: номер"), "1");
    // Кости повторяют и выбор нескольких, а вершины — нет: так стоят переключатели «Отображать выделение».
    harness.state_mut().select_many(List::Bones, &[0, 1]);
    harness.run();
    assert_eq!(number(&harness, "Кости: номер"), "-");

    press(&mut harness, Role::Tab, "Вершины");
    harness.get_by_label("1 : (-5, 10, 0)").click();
    harness.run();
    assert_eq!(harness.state().selected_vertices(), [1]);
    run(&mut harness, "Выбрать всё");
    harness.run();
    let before = number(&harness, "Вершины: номер");

    // Число принимается только по Enter; слишком большое ведёт к последней строке.
    fill(&mut harness, "Вершины: номер", "2");
    assert_eq!(harness.state().selected_vertices().len(), pmx(&harness).vertices.len(), "{before}");
    harness.key_press(Key::Enter);
    harness.run();
    assert_eq!(harness.state().selected_vertices(), [2]);
    fill(&mut harness, "Вершины: номер", "999");
    harness.key_press(Key::Enter);
    harness.run();
    assert_eq!(harness.state().selected_vertices(), [pmx(&harness).vertices.len() - 1]);
}

/// «Тип…» у костей: окно с видами PMD, кость под которым становится скрученной.
#[test]
fn the_bone_type_window_turns_a_bone_into_a_twist() {
    use mmd_format::pmx::BoneFlags;
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("типы-костей");
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    let spot = harness.get_by_label("0 : центр").rect().center();
    click_with(&mut harness, spot, 1, Modifiers::NONE);
    harness.get_by_label("Тип…").click();
    harness.run();
    press(&mut harness, Role::ComboBox, "Тип кости");
    shot(&mut harness, "типы-костей");
    harness.get_all_by_label_contains("Вращение в 1ой плоскости").last().unwrap().click();
    harness.run();
    press(&mut harness, Role::Button, "OK");
    let flags = pmx(&harness).bones[0].flags;
    assert!(flags.contains(BoneFlags::FIXED_AXIS) && !flags.contains(BoneFlags::MOVABLE));
}

/// Все вкладки прежнего вида: снимки для сравнения с PMX Editor и настройки мягкого тела.
#[test]
fn every_old_tab_is_drawn_and_the_soft_body_panel_opens() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("вкладки", |p| {
        p.header.version = 2.1;
        p.materials.push(Material { name: "сталь".into(), ..p.materials[0].clone() });
        pmx_doc::softbody::create(p, 0, pmx_doc::softbody::Preset::Cloth);
    });
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    let tabs = ["Инфо", "Вершины", "Полигоны", "Материалы", "Кости", "Морф", "Контроллеры", "Каркасы", "Привязки", "Мягкие тела"];
    for (n, tab) in tabs.into_iter().enumerate() {
        press(&mut harness, Role::Tab, tab);
        if n > 0 && harness.query_by_role_and_label(Role::TextInput, &format!("{tab}: номер")).is_some() {
            shot(&mut harness, &format!("вкладка-{n}-пусто"));
            fill(&mut harness, &format!("{tab}: номер"), "0");
            harness.key_press(Key::Enter);
            harness.run();
        }
        shot(&mut harness, &format!("вкладка-{n}"));
    }
    press(&mut harness, Role::Button, "Ещё ↓");
    shot(&mut harness, "вкладка-мягкое-ещё");
    press(&mut harness, Role::ComboBox, "Шаблон мягкого тела");
    harness.get_all_by_label("Ткань : Падение").last().unwrap().click();
    harness.run();
    let body = &pmx(&harness).soft_bodies[0];
    assert!((body.dg - 0.0003).abs() < 1e-6 && (body.lf - 0.004).abs() < 1e-6);
    assert_eq!(body.material, 0);

    press(&mut harness, Role::Tab, "Привязки");
    press(&mut harness, Role::Button, "Помощь ↓");
    shot(&mut harness, "вкладка-помощь");
    assert_eq!(harness.state().last_error(), None);
}

#[test]
fn legacy_second_window_has_its_own_view_and_shares_the_choice() {
    use pmx_doc::ops::List;
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("дополнительное");
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    in_view(&mut harness);
    harness.key_press(Key::F8);
    harness.run();
    assert!(harness.state().is_second_shown());
    shot(&mut harness, "дополнительное");
    let chosen = |harness: &Harness<'_, App>| harness.state().selected_vertices().len();
    let count = pmx(&harness).vertices.len();

    // Выбор уходит в главное окно сам, пока это не выключили.
    press(&mut harness, Role::Button, "Дополнительное: Правка");
    shot(&mut harness, "дополнительное-правка");
    press(&mut harness, Role::Button, "Выбрать всё");
    assert_eq!(harness.state().second().unwrap().selected_vertices().len(), count);
    assert_eq!(chosen(&harness), count);
    press(&mut harness, Role::Button, "Дополнительное: Правка");
    press(&mut harness, Role::CheckBox, "Синхронизировать выделение");
    press(&mut harness, Role::Button, "Дополнительное: Правка");
    press(&mut harness, Role::Button, "Отразить выбор");
    assert_eq!((harness.state().second().unwrap().selected_vertices().len(), chosen(&harness)), (0, count));
    press(&mut harness, Role::Button, "Дополнительное: Правка");
    press(&mut harness, Role::Button, "Загрузить состояние из основного окна");
    assert_eq!(harness.state().second().unwrap().selected_vertices().len(), count);

    // Своя камера и свой показ; правка модели доходит, выбор костей из главного окна — нет.
    press(&mut harness, Role::Button, "Дополнительное: Кости");
    press(&mut harness, Role::Button, "Дополнительное: Вид");
    shot(&mut harness, "дополнительное-вид");
    press(&mut harness, Role::CheckBox, "Показывать панели");
    harness.state_mut().select(List::Bones, Some(1));
    harness.run();
    assert_eq!(harness.state().second().unwrap().selected(List::Bones), None);
    shot(&mut harness, "дополнительное-без-панелей");
    run(&mut harness, "Закрыть добавочные виды");
    assert!(harness.state().second().is_none());
    press(&mut harness, Role::Button, "3D: Вид");
    shot(&mut harness, "дополнительное-меню-вида");
    harness.key_press(Key::Escape);
    harness.run();
    press(&mut harness, Role::Button, "3D: Инфо");
    shot(&mut harness, "дополнительное-меню-инфо");
}

#[test]
fn legacy_transform_window_poses_a_copy_and_gives_the_result_back() {
    use pmx_doc::ops::List;
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("трансформации");
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    let original = pmx(&harness).clone();
    run(&mut harness, "Трансформации");
    assert!(harness.state().is_transforming() && !harness.state().is_posing());
    shot(&mut harness, "трансформации");

    // Кость выбирают в списке окна, и главное окно выбирает её же.
    let title = format!("1 : {}", original.bones[1].name);
    press(&mut harness, Role::ListBoxOption, &title);
    assert_eq!(harness.state().selected(List::Bones), Some(1));
    let shift = |harness: &Harness<'_, App>| harness.state().transform().unwrap().pose_of(1).map_or([0.0; 3], |p| p.0);

    // Этой кости двигаться нельзя, пока ограничения не сняты.
    press(&mut harness, Role::Button, "Огранич.");
    press(&mut harness, Role::Tab, "Значения");
    fill(&mut harness, "Движ Y", "2");
    press(&mut harness, Role::Button, "Движ");
    shot(&mut harness, "трансформации-сдвиг");
    assert!(near(shift(&harness), [0.0, 2.0, 0.0], 1e-5));
    assert_eq!(*pmx(&harness), original, "сама модель не меняется");
    press(&mut harness, Role::Button, "Трансформации: Отменить");
    assert!(near(shift(&harness), [0.0; 3], 1e-5));
    press(&mut harness, Role::Button, "Трансформации: Вернуть");
    assert!(near(shift(&harness), [0.0, 2.0, 0.0], 1e-5));

    // Поза переживает правку модели в главном окне.
    harness.state_mut().select(List::Bones, Some(0));
    harness.run();
    assert!(near(shift(&harness), [0.0, 2.0, 0.0], 1e-5));

    for (tab, name) in [("Контр", "трансформации-рамки"), ("Список", "трансформации-порядок"), ("Размер", "трансформации-размер")]
    {
        press(&mut harness, Role::Tab, tab);
        shot(&mut harness, name);
    }

    let morphs = pmx(&harness).morphs.len();
    press(&mut harness, Role::Button, "Трансформации: Правка");
    press(&mut harness, Role::Button, "Добавить морф кости");
    press(&mut harness, Role::Button, "Да");
    assert_eq!(pmx(&harness).morphs.len(), morphs + 1);

    press(&mut harness, Role::Button, "Трансформации: Файл");
    press(&mut harness, Role::Button, "Установить текущую позу...");
    shot(&mut harness, "трансформации-порог");
    press(&mut harness, Role::Button, "OK");
    transform::recounted(&mut harness);
    let moved = pmx(&harness).bones[1].position[1] - original.bones[1].position[1];
    assert!((moved - 2.0).abs() < 1e-4, "{moved}");
    assert!(near(shift(&harness), [0.0; 3], 1e-5), "записанная поза начинается заново");
}

#[test]
fn legacy_transform_window_plays_motions_and_drags_bones() {
    use eframe::egui::vec2;
    use mmd_format::vmd::{BoneKey, MorphKey, Vmd};
    use pmx_doc::ops::List;
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("трансформации-движение", |p| {
        p.bones[0].flags |= mmd_format::pmx::BoneFlags::MOVABLE | mmd_format::pmx::BoneFlags::ROTATABLE;
        assert!(!p.bones[1].flags.contains(mmd_format::pmx::BoneFlags::MOVABLE));
    });
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    let original = pmx(&harness).clone();
    run(&mut harness, "Трансформации");
    let shift = |harness: &Harness<'_, App>, bone: usize| harness.state().transform().unwrap().pose_of(bone);

    // Ручка тянет кость: вверх по экрану — вверх в модели.
    press(&mut harness, Role::ListBoxOption, &format!("0 : {}", original.bones[0].name));
    let child = |harness: &Harness<'_, App>, p: [f32; 3]| harness.state().transform().unwrap().screen_point(p).unwrap();
    let from = child(&harness, original.bones[0].position);
    shot(&mut harness, "трансформации-ручка");
    drag(&mut harness, from, from - vec2(0.0, 60.0));
    let up = shift(&harness, 0).expect("кость сдвинута").0;
    assert!(up[1] > 0.3 && up[0].abs() < 0.05, "{up:?}");
    harness.key_press(Key::Escape);
    harness.run();
    assert!(shift(&harness, 0).is_none_or(|p| near(p.0, [0.0; 3], 1e-6)));

    // Кость без права двигаться поворачивает родителя.
    press(&mut harness, Role::ListBoxOption, &format!("1 : {}", original.bones[1].name));
    let from = child(&harness, original.bones[1].position);
    drag(&mut harness, from, from + vec2(60.0, 0.0));
    let turned = shift(&harness, 0).expect("родитель повёрнут").1;
    assert!(turned[2].abs() > 0.05, "{turned:?}");
    harness.key_press(Key::Escape);
    harness.run();

    let key = |frame, x| BoneKey {
        name: original.bones[0].name.as_str().into(),
        frame,
        position: [x, 0.0, 0.0],
        rotation: [0.0, 0.0, 0.0, 1.0],
        interpolation: [20; 64],
    };
    let motion = Vmd {
        bones: vec![key(0, 0.0), key(60, 6.0)],
        morphs: vec![MorphKey { name: original.morphs[0].name.as_str().into(), frame: 0, weight: 0.75 }],
        ..Vmd::default()
    };
    let path = fixture.dir.join("шаг.vmd");
    fs::write(&path, motion.to_bytes()).unwrap();
    harness.state_mut().transform_mut().unwrap().drop_motion(path);
    let list = fixture.dir.join("список.txt");
    harness.state_mut().transform_mut().unwrap().save_clips(list.clone(), "не вышло");
    harness.state_mut().transform_mut().unwrap().load_clips(list);
    press(&mut harness, Role::Button, "Трансформации: Режим");
    press(&mut harness, Role::CheckBox, "Загрузка движений VMD...");
    press(&mut harness, Role::ListBoxOption, "0 : шаг.vmd");
    right_click(&mut harness, "0 : шаг.vmd");
    shot(&mut harness, "трансформации-движения");
    harness.key_press(Key::Escape);
    harness.run();
    press(&mut harness, Role::Button, "Трансформации: Режим");
    press(&mut harness, Role::CheckBox, "Параметры физики...");
    shot(&mut harness, "трансформации-физика");

    // «Включить движения» и «Следующий кадр»: по кадру движения за раз.
    harness.key_press_modifiers(Modifiers::COMMAND, Key::M);
    harness.run();
    for _ in 0..5 {
        harness.key_press_modifiers(Modifiers::COMMAND, Key::Space);
        harness.run();
    }
    let x = shift(&harness, 0).unwrap().0[0];
    assert!((x - 0.4).abs() < 1e-3, "пятый показанный кадр — четвёртый от начала: {x}");
    harness.key_press(Key::P);
    for _ in 0..30 {
        harness.step();
    }
    assert!(shift(&harness, 0).unwrap().0[0] > x);
    shot(&mut harness, "трансформации-проигрывание");
    harness.key_press(Key::P);
    harness.step();
    harness.run();
    assert_eq!(*pmx(&harness), original);
    assert_eq!(harness.state().selected(List::Bones), Some(1));
}

#[test]
fn legacy_player_plays_fixes_and_records_a_motion() {
    use mmd_format::vmd::{BoneKey, CameraKey, Vmd};
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("проигрыватель", |p| {
        p.bones[0].flags |= mmd_format::pmx::BoneFlags::MOVABLE | mmd_format::pmx::BoneFlags::ROTATABLE;
    });
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    let original = pmx(&harness).clone();
    let key = |frame: u32, x: f32| BoneKey {
        name: original.bones[0].name.as_str().into(),
        frame,
        position: [x, 0.0, 0.0],
        rotation: [0.0, 0.0, 0.0, 1.0],
        interpolation: BoneKey::pack([[20, 20, 107, 107]; 4], false),
    };
    let moving = Vmd { bones: vec![key(0, 0.0), key(60, 6.0)], ..Vmd::default() };
    let filming = Vmd {
        cameras: Some(vec![CameraKey {
            frame: 90,
            distance: -30.0,
            position: [0.0, 10.0, 0.0],
            rotation: [0.0; 3],
            interpolation: [20; 24],
            fov: 40,
            orthographic: 0,
        }]),
        ..Vmd::default()
    };
    let (motion, camera) = (fixture.dir.join("шаг.vmd"), fixture.dir.join("камера.vmd"));
    fs::write(&motion, moving.to_bytes()).unwrap();
    fs::write(&camera, filming.to_bytes()).unwrap();

    run(&mut harness, "Проигрыватель движений: подчинённый");
    let ctx = harness.ctx.clone();
    for path in [motion, camera] {
        harness.state_mut().player_mut().unwrap().player_drop(path, &ctx);
        harness.run();
    }
    shot(&mut harness, "проигрыватель");
    let shift = |harness: &Harness<'_, App>| harness.state().player().unwrap().pose_of(0).map_or(0.0, |p| p.0[0]);

    fill(&mut harness, "Показанный кадр", "30");
    harness.key_press(Key::Enter);
    harness.run();
    assert!((shift(&harness) - 3.0).abs() < 1e-3, "{}", shift(&harness));
    assert_eq!(*pmx(&harness), original, "сама модель не меняется");

    // Играет с показанного кадра и сам останавливается в конце.
    fill(&mut harness, "Конец воспроизведения", "40");
    harness.key_press(Key::Enter);
    harness.run();
    press_now(&mut harness, "▶");
    for _ in 0..200 {
        harness.step();
    }
    harness.run();
    assert!((shift(&harness) - 4.0).abs() < 1e-3, "{}", shift(&harness));
    assert!(harness.query_by_role_and_label(Role::Button, "▶").is_some());

    for (menu, item, name) in [
        ("Вид", "Параметры отображения...", "проигрыватель-параметры"),
        ("Вид", "Контур...", "проигрыватель-контур"),
        ("Вид", "ИК...", "проигрыватель-ик"),
        ("Правка", "История фиксов...", "проигрыватель-фиксы"),
    ] {
        press(&mut harness, Role::Button, &format!("Проигрыватель: {menu}"));
        press(&mut harness, Role::Button, item);
        shot(&mut harness, name);
    }

    // Фикс помнит каждый кадр и пишется движением.
    press(&mut harness, Role::Button, "Проигрыватель: Правка");
    press(&mut harness, Role::CheckBox, "Фикс движений");
    for _ in 0..400 {
        harness.step();
    }
    harness.run();
    let fixed = fixture.dir.join("шаг_fix.vmd");
    assert!(harness.state().player().unwrap().write_fix(&fixed));
    let led = original.rigid_bodies.iter().filter(|b| b.mode != mmd_format::pmx::BodyMode::Static && b.bone >= 0);
    let led: std::collections::BTreeSet<i32> = led.map(|b| b.bone).collect();
    assert!(!led.is_empty() && !led.contains(&0));
    let keys = Vmd::from_bytes(&fs::read(&fixed).unwrap()).unwrap().bones.len();
    assert_eq!(keys, 2 + led.len() * 61, "кости, которые вела физика, получают ключ на каждом кадре");
    fill(&mut harness, "Показанный кадр", "30");
    harness.key_press(Key::Enter);
    harness.run();
    assert!((shift(&harness) - 3.0).abs() < 1e-3);
    shot(&mut harness, "проигрыватель-фикс");

    // Файл параметров читается обратно таким же.
    let child = harness.state_mut().player_mut().unwrap();
    let text = child.view_text();
    assert!(text.contains("<MaterialType>true</MaterialType>") && child.put_view(&text));
    assert_eq!(child.view_text(), text);
    assert!(!child.put_view("не то"));
    harness.run();

    press(&mut harness, Role::Button, "Проигрыватель: Файл");
    press(&mut harness, Role::Button, "Запись...");
    shot(&mut harness, "проигрыватель-запись");
    let film = fixture.dir.join("фильм.avi");
    fill(&mut harness, "Путь записи", &film.display().to_string());
    // Начало записи — из поля «от», и создание фикса его не сдвинуло.
    let first = harness.get_by_role_and_label(Role::TextInput, "Начальный кадр записи").value();
    assert_eq!(first.as_deref(), Some("0"));
    let plan = [("Ширина записи", "64"), ("Высота записи", "48"), ("Начальный кадр записи", "0"), ("Конечный кадр записи", "4")];
    for (name, value) in plan {
        fill(&mut harness, name, value);
    }
    press(&mut harness, Role::Button, "Пуск");
    shot(&mut harness, "проигрыватель-сжатие");
    press_now(&mut harness, "OK");
    for _ in 0..60 {
        harness.step();
    }
    harness.run();
    shot(&mut harness, "проигрыватель-записано");
    let size = fs::metadata(&film).expect("единственная часть называется как просили").len();
    assert!(size > 5 * 64 * 48 * 3, "{size}");
}

/// Нажать, не дожидаясь, пока окно успокоится: дальше оно рисует без остановки.
fn press_now(harness: &mut Harness<'_, App>, label: &str) {
    harness.get_all_by_role_and_label(Role::Button, label).last().unwrap().click();
    harness.step();
    harness.step();
}

/// Окно «Анкеры»: завести, поправить, раздать веса, отменить, прочитать файл.
#[test]
fn legacy_anchors_hold_weights_like_pmx_editor() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("анкеры");
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    in_view(&mut harness);
    harness.key_press(Key::F10);
    harness.run();
    shot(&mut harness, "анкеры-пусто");
    let list = |harness: &Harness<'_, App>| harness.state().document().unwrap().anchors().to_vec();
    press(&mut harness, Role::Button, "Анкеры: Файл");
    press(&mut harness, Role::Button, "Инициализация");

    // Анкер вдоль кости — из меню её строки.
    let bone = |harness: &Harness<'_, App>, n: usize| format!("{n} : {}", pmx(harness).bones[n].name);
    let row = bone(&harness, 0);
    harness.get_by_role_and_label(Role::TreeItem, &row).click_secondary();
    harness.run();
    press(&mut harness, Role::Button, "Добавить");
    press(&mut harness, Role::Button, "Капсула");
    assert_eq!(list(&harness).len(), 1);
    assert_eq!(list(&harness)[0].bone, 0);
    shot(&mut harness, "анкеры-капсула");

    fill(&mut harness, "Имя анкера", "торс");
    harness.key_press(Key::Enter);
    harness.run();
    assert_eq!(list(&harness)[0].name, "торс");

    // Точку выбирают в списке и правят числом.
    let choose = |harness: &mut Harness<'_, App>, name: &str, item: &str| {
        harness.get_by_role_and_label(Role::ComboBox, name).click();
        harness.run();
        harness.get_all_by_label(item).find(|n| !n.accesskit_node().is_disabled()).unwrap().click();
        harness.run();
    };
    choose(&mut harness, "Вершина анкера", "2");
    fill(&mut harness, "Вершина анкера: X", "0.25");
    harness.key_press(Key::Enter);
    harness.run();
    assert_eq!(list(&harness)[0].points[1][0], 0.25);
    shot(&mut harness, "анкеры-точка");
    undo(&mut harness);
    assert_ne!(list(&harness)[0].points[1][0], 0.25);

    // Материалы по номерам и цвет строк.
    fill(&mut harness, "Материалы анкера", "0");
    harness.key_press(Key::Enter);
    harness.run();
    assert_eq!(list(&harness)[0].materials, [0]);
    press(&mut harness, Role::Button, "Материалы анкера: меню");
    undo(&mut harness);
    assert!(list(&harness)[0].materials.is_empty());

    // Отражение и дочерний анкер: меню закрывает то, чего у них нет.
    harness.get_by_role_and_label(Role::TreeItem, &row).click();
    harness.run();
    harness.get_by_role_and_label(Role::TreeItem, &row).click_secondary();
    harness.run();
    press(&mut harness, Role::Button, "Добавить");
    press(&mut harness, Role::Button, "Куб");
    let cube = list(&harness)[1].clone();
    let title = |harness: &Harness<'_, App>, sign: &str| {
        let items = harness.get_all_by_role(Role::TreeItem);
        items.filter_map(|n| n.accesskit_node().label()).find(|l| l.contains(sign)).unwrap_or_else(|| panic!("нет строки «{sign}»"))
    };
    let row_of_cube = title(&harness, &cube.name);
    right_click_row(&mut harness, &row_of_cube);
    press(&mut harness, Role::Button, "Добавить отражение");
    assert_eq!(list(&harness).len(), 3);
    assert!(list(&harness)[2].reflected);
    shot(&mut harness, "анкеры-отражение");
    let mirror = title(&harness, "[M]");
    right_click_row(&mut harness, &mirror);
    shot(&mut harness, "анкеры-меню");
    harness.key_press(Key::Escape);
    harness.run();
    assert_eq!(list(&harness).len(), 3);

    // Большой шар у второй кости накрывает всю модель, остальные анкеры скрыты.
    let row = bone(&harness, 1);
    harness.get_by_role_and_label(Role::TreeItem, &row).click();
    harness.run();
    right_click_row(&mut harness, &row);
    press(&mut harness, Role::Button, "Добавить");
    press(&mut harness, Role::Button, "Сфера");
    fill(&mut harness, "Радиус анкера", "30");
    harness.key_press(Key::Enter);
    harness.run();
    assert_eq!(list(&harness)[3].radius, 30.0);
    let ball = title(&harness, &list(&harness)[3].name);
    right_click_row(&mut harness, &ball);
    press(&mut harness, Role::Button, "Показать только этот анкер");
    assert_eq!(list(&harness).iter().map(|a| a.visible).collect::<Vec<_>>(), [false, false, false, true]);
    shot(&mut harness, "анкеры-шар");
    let before = pmx(&harness).clone();
    press(&mut harness, Role::Button, "Анкеры: Применить вес видимых анкеров");
    press(&mut harness, Role::Button, "Да");
    press(&mut harness, Role::Button, "OK");
    assert!(pmx(&harness).vertices.iter().all(|v| pmx_doc::weights::weight_of(&v.skinning, 1) > 0.99));
    undo(&mut harness);
    assert_eq!(*pmx(&harness), before);

    // Вместе с моделью пишется и её .psk, и открывается он тоже сам.
    let kept = list(&harness);
    assert!(harness.state_mut().save_as(fixture.path.clone()));
    assert!(fixture.path.with_extension("psk").is_file());
    drop(harness);
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    let ctx = harness.ctx.clone();
    harness.state_mut().open(fixture.path.clone(), &ctx);
    wait(&mut harness);
    assert_eq!(list(&harness), kept);
}

fn right_click_row(harness: &mut Harness<'_, App>, label: &str) {
    harness.get_by_role_and_label(Role::TreeItem, label).click_secondary();
    harness.run();
}

/// «Архив»: список копий с видом, перестановка, замена и отмена замены.
#[test]
fn legacy_archive_shows_copies_and_swaps_them() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("старый-архив");
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    run(&mut harness, "Отложить в архив");
    let first = pmx(&harness).clone();
    harness.state_mut().select(pmx_doc::ops::List::Bones, Some(1));
    harness.run();
    fill(&mut harness, "Позиция X", "3");
    harness.key_press(Key::Enter);
    harness.run();
    let second = pmx(&harness).clone();
    assert_ne!(first, second);
    run(&mut harness, "Отложить в архив");
    run(&mut harness, "Архив…");
    harness.run_steps(6);
    shot(&mut harness, "архив");
    harness.key_press_modifiers(Modifiers::COMMAND, Key::ArrowUp);
    harness.run_steps(3);
    harness.key_press_modifiers(Modifiers::COMMAND, Key::ArrowDown);
    harness.run_steps(3);
    let rows = harness.get_all_by_role(Role::ListBoxOption).filter(|n| n.accesskit_node().label().is_some_and(|l| l.contains(" | ")));
    let rows: Vec<_> = rows.collect();
    assert_eq!(rows.len(), 2);
    let view = rows[0].rect().left_center() - vec2(150.0, -120.0);
    double_click(&mut harness, view);
    harness.run_steps(3);
    assert!(harness.query_by_label("Параметры отображения").is_some(), "двойной щелчок открывает показ");
    double_click(&mut harness, view);
    harness.run_steps(3);
    let rows: Vec<_> =
        harness.get_all_by_role(Role::ListBoxOption).filter(|n| n.accesskit_node().label().is_some_and(|l| l.contains(" | "))).collect();
    rows[0].click();
    harness.run_steps(3);
    press(&mut harness, Role::Button, "Сменить");
    assert_eq!(*pmx(&harness), first);
    undo(&mut harness);
    assert_eq!(*pmx(&harness), second);
}

/// Фон текста в окне «Состояние» выбирают из меню правой кнопки.
#[test]
fn legacy_check_window_has_its_background_menu() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("старая-проверка");
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    run(&mut harness, "Проверка модели");
    // Отчёт длиннее окна: середина текста за его краем.
    let text = harness.get_by_role_and_label(Role::TextInput, "Замечания").rect().left_top() + vec2(60.0, 60.0);
    clicks(&mut harness, text, 1, Modifiers::NONE, eframe::egui::PointerButton::Secondary);
    shot(&mut harness, "проверка-меню");
    press(&mut harness, Role::Button, "Цвет фона…");
    shot(&mut harness, "проверка-цвет");
}

#[test]
fn tab_walks_the_old_form_in_the_order_of_the_original() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("tab-order", |_| {});
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    harness.get_by_label("1 : голова").click();
    harness.run();
    let tap = |h: &mut Harness<'_, App>, modifiers: Modifiers, key: Key| {
        h.key_press_modifiers(modifiers, key);
        h.run();
    };
    let here = |h: &Harness<'_, App>| {
        let found = h.query_all(egui_kittest::kittest::By::new().predicate(|n| n.is_focused())).next();
        found.and_then(|n| n.accesskit_node().label())
    };
    let next = |h: &mut Harness<'_, App>| {
        tap(h, Modifiers::NONE, Key::Tab);
        here(h).unwrap_or_default()
    };
    // После списка идут кнопки под ним, а не меню и не соседние строки.
    let below: Vec<String> = (0..7).map(|_| next(&mut harness)).collect();
    assert_eq!(below[0], "Кости: В начало");
    assert_eq!((below[5].as_str(), below[6].as_str()), ("Кости: Удалить", "Имя"));
    // Стрелка с кнопки идёт туда же, куда Tab.
    assert_eq!(next(&mut harness), "JP");
    tap(&mut harness, Modifiers::NONE, Key::ArrowRight);
    assert_ne!(here(&harness).as_deref(), Some("JP"));
    // Назад через начало страницы — к списку: его строками ходят стрелки.
    (0..9).for_each(|_| tap(&mut harness, Modifiers::SHIFT, Key::Tab));
    assert_eq!(here(&harness), None);
    tap(&mut harness, Modifiers::NONE, Key::ArrowUp);
    assert_eq!(harness.state().selected(pmx_doc::ops::List::Bones), Some(0));
    // Поле номера, ярлычок вкладки; стрелки на нём и Ctrl+Tab меняют вкладку.
    (0..2).for_each(|_| tap(&mut harness, Modifiers::SHIFT, Key::Tab));
    assert_eq!(here(&harness).as_deref(), Some("Кости"));
    tap(&mut harness, Modifiers::NONE, Key::ArrowRight);
    assert_eq!(here(&harness).as_deref(), Some("Морф"));
    tap(&mut harness, Modifiers::CTRL | Modifiers::SHIFT, Key::Tab);
    assert_eq!(here(&harness).as_deref(), Some("Кости"));
}

#[test]
fn tab_walks_the_old_tool_windows_too() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::new("tab-tools");
    let mut harness = open(&fixture.path, "vertices");
    legacy(&mut harness);
    run(&mut harness, "Параметры объекта…");
    run(&mut harness, "Выбрать всё");
    press(&mut harness, Role::Tab, "Цифр");
    let here = |h: &Harness<'_, App>| {
        let found = h.query_all(egui_kittest::kittest::By::new().predicate(|n| n.is_focused())).next();
        found.map(|n| n.rect().min)
    };
    let first = harness.get_by_role_and_label(Role::TextInput, "Поворот X");
    first.focus();
    harness.run();
    let start = here(&harness).unwrap();
    let mut path = Vec::new();
    for _ in 0..7 {
        harness.key_press(Key::Tab);
        harness.run();
        let at = here(&harness).expect("фокус не теряется") - start;
        path.push((at.x.round() as i32, at.y.round() as i32));
    }
    // Вниз по столбцу поворота, кнопка размера и его столбец, потом кнопки начала.
    assert_eq!(path, [(0, 25), (0, 50), (55, -29), (56, 0), (56, 25), (56, 50), (0, 78)]);
    harness.key_press_modifiers(Modifiers::SHIFT, Key::Tab);
    harness.run();
    let back = here(&harness).unwrap() - start;
    assert_eq!((back.x.round() as i32, back.y.round() as i32), (56, 50));
}

/// «Передача» прежнего вида: поля и доступность как в PMX Editor, без MMD — сообщение об ошибке.
#[test]
fn legacy_sending_window_offers_what_pmx_editor_does() {
    let Some(_gpu) = gpu_slot() else { return };
    let fixture = Fixture::with("передача", |p| {
        let link = mmd_format::pmx::IkLink { bone: 1, limit: None };
        let mut head = p.bones[0].clone();
        head.name = "нога IK".into();
        head.flags |= mmd_format::pmx::BoneFlags::IK;
        head.ik.links = vec![link];
        p.bones.push(head);
    });
    let mut harness = open(&fixture.path, "bones");
    legacy(&mut harness);
    run(&mut harness, "Трансформации");
    press(&mut harness, Role::Button, "Трансформации: Отправить в MMD");
    assert!(harness.query_all_by_label("Передача").next().is_some());
    let on = |harness: &Harness<'_, App>, name: &str| {
        harness
            .get_all_by_role_and_label(Role::CheckBox, name)
            .last()
            .unwrap()
            .accesskit_node()
            .toggled()
            .is_some_and(|t| format!("{t:?}") == "True")
    };
    assert!(on(&harness, "Кости (деформ.)") && !on(&harness, "Все кости"));
    press(&mut harness, Role::CheckBox, "Все кости");
    assert!(!on(&harness, "Кости (деформ.)") && on(&harness, "Все кости"), "поза одна из двух");
    press(&mut harness, Role::CheckBox, "Все кости");
    assert!(!on(&harness, "Кости (деформ.)") && !on(&harness, "Все кости"), "но можно и без неё");
    press(&mut harness, Role::CheckBox, "Кости + Морф");
    press(&mut harness, Role::CheckBox, "Морф");
    assert!(on(&harness, "Кости + Морф") && !on(&harness, "Морф"), "«Кости + Морф» выключает оба отдельных флажка");
    press(&mut harness, Role::CheckBox, "Без IK");
    press(&mut harness, Role::CheckBox, "0 : нога IK");
    assert!(on(&harness, "0 : нога IK"), "щелчок по строке ставит галочку");
    shot(&mut harness, "legacy_sending");
}
