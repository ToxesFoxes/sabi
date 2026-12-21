use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32};
use eframe::{egui_wgpu, wgpu};
use mmd_format::pmx::{self, Issue, MorphOffsets, Pmx, Severity};
use mmd_format::vmd::{self, MotionMatch, Vmd};
use mmd_format::vpd::{Vpd, VpdBone};
use pmx_anim::{BoneSample, Deformed, Motion, Pose, Rig, motion_name};
use pmx_doc::ops::{self, List, mesh};
use pmx_doc::transform::{self, Transform};
use pmx_doc::{Document, Sections, cleanup, csv, frames, merge, spread};
use pmx_physics::World;
use pmx_render::gizmo::Mode;
use pmx_render::glam::{Quat, Vec3};
use pmx_render::pick::{self, PickView};
use pmx_render::{
    Camera, FrameSettings, LineVertex, MeshVertex, ModelGpu, PointInstance, PrepareOptions, RenderTarget, Renderer, describe_materials,
    shapes,
};

use crate::append::{self, AppendTools};
use crate::batch::{self, Batch, NameTools};
use crate::faces;
use crate::gizmo::{self, GizmoTools};
use crate::loader::{self, Loaded, Loading};
use crate::panels::ListAction;
use crate::selection::Selection;
use crate::skeleton::{self, SkeletonTools};
use crate::vertices::{self, BrushMode, SelectMode, VertexTools};
use crate::{Launch, morphs, panels, props};

pub const APP_NAME: &str = "Sabi";
pub(crate) const ERROR_COLOR: Color32 = Color32::from_rgb(240, 100, 90);
/// Показать модель в позе: вершины, цвета материалов и кости.
fn show_pose(renderer: &Renderer, gpu: &egui_wgpu::RenderState, target: &mut ModelGpu, pmx: &Pmx, pose: &Pose, posed: &[Deformed]) {
    let vertices: Vec<MeshVertex> = posed
        .iter()
        .zip(&pmx.vertices)
        .map(|(d, v)| MeshVertex { position: d.position, normal: d.normal, uv: d.uv, uv1: d.uv1, edge_scale: v.edge_scale })
        .collect();
    renderer.write_vertices(&gpu.queue, target, &vertices);

    // Материальные морфы меняют цвета; описание материалов строится по модели с уже изменёнными цветами.
    let mut tinted = describe_materials(pmx);
    for (desc, material) in tinted.iter_mut().zip(pmx_anim::morphed_materials(pmx, pose)) {
        desc.diffuse = material.diffuse;
        desc.specular = material.specular;
        desc.specular_power = material.specular_power;
        desc.ambient = material.ambient;
        desc.edge_color = material.edge_color;
        desc.edge_size = material.edge_size;
    }
    renderer.write_material_colors(&gpu.queue, target, &tinted);
    renderer.set_bone_lines(&gpu.device, target, &shapes::posed_bone_lines(pmx, &pose.global));
}

pub(crate) const WARNING_COLOR: Color32 = Color32::from_rgb(235, 185, 80);

pub(crate) fn file_name(path: &Path) -> String {
    path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tab {
    Info,
    Materials,
    Textures,
    Vertices,
    Faces,
    Bones,
    Morphs,
    Frames,
    Bodies,
    Joints,
    Check,
}

impl Tab {
    const ALL: [(Tab, &'static str); 11] = [
        (Tab::Info, "Сведения"),
        (Tab::Materials, "Материалы"),
        (Tab::Textures, "Текстуры"),
        (Tab::Vertices, "Вершины"),
        (Tab::Faces, "Грани"),
        (Tab::Bones, "Кости"),
        (Tab::Morphs, "Морфы"),
        (Tab::Frames, "Рамки"),
        (Tab::Bodies, "Тела"),
        (Tab::Joints, "Соединения"),
        (Tab::Check, "Проверка"),
    ];

    /// Список модели, который показывает вкладка.
    fn list(self) -> Option<List> {
        Some(match self {
            Tab::Materials => List::Materials,
            Tab::Textures => List::Textures,
            Tab::Bones => List::Bones,
            Tab::Morphs => List::Morphs,
            Tab::Frames => List::Frames,
            Tab::Bodies => List::Bodies,
            Tab::Joints => List::Joints,
            Tab::Info | Tab::Vertices | Tab::Faces | Tab::Check => return None,
        })
    }

    fn from_arg(name: &str) -> Option<Tab> {
        Some(match name {
            "info" => Tab::Info,
            "materials" => Tab::Materials,
            "bones" => Tab::Bones,
            "morphs" => Tab::Morphs,
            "textures" => Tab::Textures,
            "vertices" => Tab::Vertices,
            "faces" => Tab::Faces,
            "frames" => Tab::Frames,
            "bodies" => Tab::Bodies,
            "joints" => Tab::Joints,
            "check" => Tab::Check,
            _ => return None,
        })
    }
}

/// Кватернион из файла или от человека: единичной длины, а негодный — «без поворота».
fn unit(rotation: [f32; 4]) -> Quat {
    let rotation = Quat::from_array(rotation);
    if rotation.is_finite() && rotation.length_squared() > 1e-12 { rotation.normalize() } else { Quat::IDENTITY }
}

/// Открытая модель вместе со всем, что из неё выведено.
pub(crate) struct OpenModel {
    pub doc: Document,
    gpu: ModelGpu,
    pub issues: Vec<Issue>,
    /// Состояние документа, для которого посчитаны `issues`.
    checked_revision: u64,
    /// Странности файла, замеченные при чтении.
    read_notes: Vec<String>,
    /// Картинки, которые не удалось загрузить.
    texture_notes: Vec<String>,
    /// Скрытые в 3D-виде материалы.
    pub hidden: Vec<bool>,
    /// Файл, из которого модель открыта. У модели, переведённой из PMD, он не
    /// совпадает с файлом документа: сохранять PMX поверх PMD нельзя.
    pub source: PathBuf,
    pub from_pmd: bool,
    /// Модель создана в редакторе и ещё ни разу не сохранялась.
    pub fresh: bool,
    pub selection: Selection,
    /// Какие вершины выбраны, и счётчик изменений выбора.
    pub vertex_selection: Vec<bool>,
    pub selection_version: u64,
    /// Сила каждого морфа в предпросмотре. В модель не записывается.
    pub morph_weights: Vec<f32>,
    /// Вершинный морф правят в 3D-виде: сдвиг вершин записывается в морф.
    pub morph_edit: bool,
    /// Для какой вкладки, объектов и состояния документа построено выделение в 3D-виде.
    highlighted: Option<(Tab, Vec<usize>, u64)>,
    load_time: Duration,
}

impl OpenModel {
    pub fn notes(&self) -> impl Iterator<Item = &String> {
        self.read_notes.iter().chain(&self.texture_notes)
    }

    /// Привести выбор и список скрытых материалов в соответствие с моделью.
    /// После отмены или повтора списки могут стать короче или длиннее, и
    /// номера, запомненные интерфейсом, перестают что-либо значить.
    fn reconcile(&mut self) {
        let pmx = self.doc.pmx();
        // Число материалов изменилось в обход операций со списком:
        // какие из них были скрыты, уже не восстановить — показываются все.
        if self.hidden.len() != pmx.materials.len() {
            self.hidden = vec![false; pmx.materials.len()];
        }
        // Вершин стало больше или меньше: прежние номера ничего не значат.
        if self.vertex_selection.len() != pmx.vertices.len() {
            self.vertex_selection = vec![false; pmx.vertices.len()];
            self.selection_version += 1;
        }
        // Морфов стало больше или меньше: чей ползунок был сдвинут, уже не восстановить.
        if self.morph_weights.len() != pmx.morphs.len() {
            self.morph_weights = vec![0.0; pmx.morphs.len()];
        }
        for list in [List::Textures, List::Materials, List::Bones, List::Morphs, List::Frames, List::Bodies, List::Joints] {
            self.selection.of(list).truncate(list.len(pmx));
        }
    }

    pub(crate) fn base_dir(&self) -> PathBuf {
        // Пока документ не сохранён (перевод из PMD), текстуры ищутся рядом с исходным файлом.
        self.doc.path().or(Some(&self.source)).and_then(Path::parent).map_or_else(|| PathBuf::from("."), Path::to_owned)
    }

    /// Имя для заголовка окна и сообщений.
    pub fn display_name(&self) -> String {
        match self.doc.path() {
            Some(path) => file_name(path),
            None if self.fresh => "Новая модель (не сохранена)".to_owned(),
            None => format!("{} (перевод в PMX, не сохранён)", file_name(&self.source)),
        }
    }
}

/// Текстура, в которую рисуется 3D-вид, и её номер в интерфейсе.
struct Viewport {
    target: RenderTarget,
    texture: egui::TextureId,
}

/// Всё, от чего зависят точки вершин в 3D-виде: если ничего из этого не
/// изменилось, точки не перестраиваются.
#[derive(Clone, PartialEq)]
struct PointsKey {
    revision: u64,
    selection: u64,
    pose: Option<(u32, u64)>,
    /// Счётчик смен предпросмотра морфов и морф, который правят в 3D.
    preview: u64,
    morph: Option<usize>,
    weight_bone: i32,
    hidden: Vec<bool>,
}

/// Морфы, показанные в 3D-виде ползунками предпросмотра.
struct Preview {
    /// Состояние документа и веса морфов, для которых модель уже показана.
    key: (u64, Vec<u32>),
    posed: Vec<Deformed>,
}

/// Движение, которое проигрывается на открытой модели.
struct Playback {
    file: String,
    motion: Motion,
    /// Скелет, подготовленный для расчёта поз, и состояние документа, по которому он построен.
    rig: Option<(Rig, u64)>,
    frame: f32,
    playing: bool,
    looping: bool,
    /// Кадр и состояние документа, для которых поза уже показана.
    shown: Option<(u32, u64)>,
    /// Вершины в показанной позе: по ним выбирают вершины, пока движение загружено.
    posed: Vec<pmx_anim::Deformed>,
    /// Кости в показанной позе: по ним выбирают кости.
    bones: Vec<[f32; 3]>,
    /// Мир физики и состояние документа, по которому он построен.
    physics: Option<(World, u64)>,
    /// Кадр, до которого физика уже досчитана.
    physics_frame: Option<f32>,
    /// Это не движение из файла, а ручная поза: её правят в 3D-виде.
    manual: bool,
    /// Показанная поза целиком: по ней поза записывается в модель.
    pose: Option<Pose>,
    /// Веса морфов, с которыми поза показана.
    weights: Vec<f32>,
}

impl Playback {
    fn new(file: String, motion: Motion, manual: bool) -> Self {
        Self {
            file,
            motion,
            rig: None,
            frame: 0.0,
            playing: false,
            looping: true,
            shown: None,
            posed: Vec::new(),
            bones: Vec::new(),
            physics: None,
            physics_frame: None,
            manual,
            pose: None,
            weights: Vec::new(),
        }
    }
}

/// Кости, взятые манипулятором позы, в том виде, в каком они были в момент захвата:
/// имя дорожки, флаги, сдвиг с поворотом и поворот родителя.
struct PoseGrab {
    serial: u64,
    taken: Vec<(String, pmx::BoneFlags, BoneSample, Quat)>,
}

/// Движение, сверенное с открытой моделью.
struct MotionView {
    file: String,
    model_name: String,
    last_frame: u32,
    bone_keys: usize,
    morph_keys: usize,
    is_camera: bool,
    report: MotionMatch,
}

/// Команда чистки из меню «Правка».
#[derive(Clone, Copy)]
enum CleanUp {
    Frames,
    EmptyFrames,
    UnusedTextures,
}

/// Действие, отложенное до ответа на вопрос о несохранённых изменениях.
enum Pending {
    New,
    Open(PathBuf),
    OpenDialog,
    Close,
}

pub struct App {
    gpu: egui_wgpu::RenderState,
    renderer: Renderer,
    viewport: Option<Viewport>,
    camera: Camera,
    /// После загрузки камеру надо навести на модель, но размер вида
    /// становится известен только при первой отрисовке.
    frame_model: bool,
    model: Option<OpenModel>,
    loading: Option<Loading>,
    error: Option<String>,
    /// Короткое сообщение в строке состояния и время его появления.
    notice: Option<(String, Instant)>,
    pending: Option<Pending>,
    close_allowed: bool,
    /// Заголовок окна, выставленный в последний раз.
    title: String,
    tab: Tab,
    filter: String,
    show_grid: bool,
    show_bones: bool,
    show_bodies: bool,
    show_joints: bool,
    show_edges: bool,
    shared_toon_dir: Option<PathBuf>,
    screenshot: Option<PathBuf>,
    frames_with_model: u32,
    /// Результат сверки движения с открытой моделью, пока его окно не закрыто.
    motion: Option<MotionView>,
    playback: Option<Playback>,
    vertex_tools: VertexTools,
    /// По каким данным построены точки вершин в 3D-виде.
    points_key: Option<PointsKey>,
    /// Рамка выбора, которую надо нарисовать поверх 3D-вида.
    selection_rect: Option<egui::Rect>,
    /// Где начата рамка, которой с Ctrl выбирают кости, тела и соединения.
    object_box: Option<egui::Pos2>,
    /// Кости, которые сейчас тянет манипулятор позы.
    pose_grab: Option<PoseGrab>,
    /// Нажато Ctrl+A: список выберет все свои строки.
    select_all: bool,
    gizmo: GizmoTools,
    names: NameTools,
    append: AppendTools,
    skeleton: SkeletonTools,
    /// Что сделала последняя авточистка, пока окно с отчётом не закрыто.
    clean_report: Option<Vec<String>>,
    /// Считать физику тел при воспроизведении движения.
    physics_enabled: bool,
    preview: Option<Preview>,
    /// Скелет для предпросмотра морфов и состояние документа, по которому он построен.
    preview_rig: Option<(Rig, u64)>,
    preview_serial: u64,
    /// Где в 3D-виде нажали левую кнопку.
    pressed_at: Option<egui::Pos2>,
    /// Место 3D-вида в окне в последнем кадре.
    view_rect: egui::Rect,
    /// Выбор сменился щелчком в 3D-виде: список надо прокрутить к выбранному.
    reveal: bool,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, launch: Launch) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        let gpu = cc.wgpu_render_state.clone().ok_or("не удалось запустить отрисовку на видеокарте")?;
        let renderer = Renderer::new(&gpu.device, &gpu.queue);
        // Стандартные toon-текстуры MMD можно положить в папку toon рядом с программой.
        let shared_toon_dir = std::env::current_exe().ok().and_then(|exe| Some(exe.parent()?.join("toon"))).filter(|dir| dir.is_dir());

        let mut app = Self {
            gpu,
            renderer,
            viewport: None,
            camera: Camera::default(),
            frame_model: false,
            model: None,
            loading: None,
            error: None,
            notice: None,
            pending: None,
            close_allowed: false,
            title: APP_NAME.to_owned(),
            tab: launch.tab.as_deref().and_then(Tab::from_arg).unwrap_or(Tab::Info),
            filter: String::new(),
            show_grid: true,
            show_bones: launch.show_bones,
            show_bodies: false,
            show_joints: false,
            show_edges: true,
            shared_toon_dir,
            screenshot: launch.screenshot,
            frames_with_model: 0,
            motion: None,
            playback: None,
            vertex_tools: VertexTools::default(),
            points_key: None,
            selection_rect: None,
            object_box: None,
            pose_grab: None,
            select_all: false,
            gizmo: GizmoTools::default(),
            names: NameTools::default(),
            append: AppendTools::default(),
            skeleton: SkeletonTools::default(),
            clean_report: None,
            physics_enabled: true,
            preview: None,
            preview_rig: None,
            preview_serial: 0,
            pressed_at: None,
            view_rect: egui::Rect::NOTHING,
            reveal: false,
        };
        if let Some(path) = launch.model {
            app.open(path, &cc.egui_ctx);
        }
        Ok(app)
    }

    // ───────────────── состояние, доступное снаружи (в том числе тестам) ─────────────────

    /// Открытый документ, если он есть.
    pub fn document(&self) -> Option<&Document> {
        self.model.as_ref().map(|m| &m.doc)
    }

    /// Номера выбранных вершин.
    pub fn selected_vertices(&self) -> Vec<usize> {
        self.model.as_ref().map(OpenModel::selected_vertices).unwrap_or_default()
    }

    /// Что выбрано в списке. Из нескольких выбранных — главный: его свойства показаны справа.
    pub fn selected(&self, list: List) -> Option<usize> {
        self.model.as_ref()?.selection.get(list).primary()
    }

    /// Все выбранные в списке объекты по возрастанию номеров.
    pub fn selected_all(&self, list: List) -> Vec<usize> {
        self.model.as_ref().map(|m| m.selection.get(list).all()).unwrap_or_default()
    }

    /// Выбрать объект в списке, как это делает щелчок по его строке.
    pub fn select(&mut self, list: List, index: Option<usize>) {
        if let Some(model) = &mut self.model {
            let len = list.len(model.doc.pmx());
            model.selection.of(list).set(index.filter(|i| *i < len));
        }
    }

    /// Выбрать несколько объектов, как это делают щелчки с Ctrl: главным становится последний.
    pub fn select_many(&mut self, list: List, indices: &[usize]) {
        if let Some(model) = &mut self.model {
            let len = list.len(model.doc.pmx());
            let picked = model.selection.of(list);
            picked.set(None);
            picked.add(indices.iter().copied().filter(|i| *i < len));
        }
    }

    /// Где точка модели находится в окне. `None` — позади камеры или 3D-вид ещё не показан.
    pub fn screen_point(&self, point: [f32; 3]) -> Option<egui::Pos2> {
        let rect = self.view_rect;
        if !rect.is_positive() {
            return None;
        }
        let at = PickView::new(&self.camera, rect.width(), rect.height()).project(point)?;
        Some(egui::pos2(rect.min.x + at.x, rect.min.y + at.y))
    }

    pub fn is_loading(&self) -> bool {
        self.loading.is_some()
    }

    pub fn last_error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    fn is_dirty(&self) -> bool {
        self.model.as_ref().is_some_and(|m| m.doc.is_dirty())
    }

    fn prepare_options(&self) -> PrepareOptions {
        PrepareOptions {
            shared_toon_dir: self.shared_toon_dir.clone(),
            max_texture_size: self.gpu.device.limits().max_texture_dimension_2d,
        }
    }

    // ───────────────────────────── открытие и сохранение ─────────────────────────────

    /// Начать загрузку модели в фоне. Несохранённые изменения не проверяются.
    pub fn open(&mut self, path: PathBuf, ctx: &egui::Context) {
        self.error = None;
        self.loading = Some(loader::start(path, self.prepare_options(), ctx.clone()));
    }

    /// Выполнить действие, предварительно спросив про несохранённые изменения.
    fn request(&mut self, action: Pending, ctx: &egui::Context) {
        if self.is_dirty() {
            self.pending = Some(action);
        } else {
            self.perform(action, ctx);
        }
    }

    fn perform(&mut self, action: Pending, ctx: &egui::Context) {
        match action {
            Pending::New => self.new_model(),
            Pending::Open(path) => self.open(path, ctx),
            Pending::OpenDialog => {
                let mut dialog = rfd::FileDialog::new().add_filter("Модели PMX и PMD", &["pmx", "pmd"]).add_filter("Все файлы", &["*"]);
                if let Some(dir) = self.document().and_then(|d| d.path()).and_then(Path::parent) {
                    dialog = dialog.set_directory(dir);
                }
                if let Some(path) = dialog.pick_file() {
                    self.open(path, ctx);
                }
            }
            Pending::Close => {
                self.close_allowed = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }

    /// Сохранить в прежний файл; если его нет — спросить, куда.
    fn save(&mut self) -> bool {
        match self.document().map(|d| d.path().is_some()) {
            Some(true) => self.finish_save(|doc| doc.save()),
            Some(false) => self.save_as_dialog(),
            None => false,
        }
    }

    fn save_as_dialog(&mut self) -> bool {
        let Some(model) = &self.model else { return false };
        let mut dialog = rfd::FileDialog::new().add_filter("Модели PMX", &["pmx"]);
        // Модель, переведённую из PMD, предлагается сохранить рядом под тем же именем, но как .pmx.
        let suggested = model.doc.path().map_or_else(|| model.source.with_extension("pmx"), Path::to_owned);
        if let Some(dir) = suggested.parent() {
            dialog = dialog.set_directory(dir);
        }
        dialog = dialog.set_file_name(file_name(&suggested));
        match dialog.save_file() {
            Some(path) => self.save_as(path),
            None => false,
        }
    }

    /// Сохранить в указанный файл.
    pub fn save_as(&mut self, path: PathBuf) -> bool {
        self.finish_save(|doc| doc.save_as(path))
    }

    fn finish_save(&mut self, save: impl FnOnce(&mut Document) -> Result<(), pmx_doc::DocumentSaveError>) -> bool {
        let Some(model) = &mut self.model else { return false };
        match save(&mut model.doc) {
            Ok(()) => {
                self.error = None;
                let name = model.doc.path().map(file_name).unwrap_or_default();
                self.notice = Some((format!("Сохранено: {name}"), Instant::now()));
                true
            }
            Err(e) => {
                self.error = Some(format!("Не сохранено: {e}"));
                false
            }
        }
    }

    // ───────────────────────────── воспроизведение движения ─────────────────────────────

    /// Загрузить движение VMD для проигрывания на открытой модели.
    pub fn load_motion(&mut self, path: PathBuf) {
        let Some(model) = &self.model else {
            self.error = Some("Чтобы проиграть движение, сначала откройте модель".to_owned());
            return;
        };
        let vmd = std::fs::read(&path)
            .map_err(|e| format!("не удалось прочитать файл: {e}"))
            .and_then(|bytes| Vmd::from_bytes(&bytes).map_err(|e| e.to_string()));
        match vmd {
            Ok(vmd) if vmd.is_camera_motion() => {
                self.error = Some(format!("{}: это движение камеры, к модели оно не относится", file_name(&path)))
            }
            Ok(vmd) => {
                self.error = None;
                let report = vmd::match_motion(&vmd, model.doc.pmx());
                let missing = report.missing_bones.len() + report.missing_morphs.len();
                let note = if missing == 0 {
                    "все кости и морфы найдены в модели".to_owned()
                } else {
                    format!("в модели нет {missing} костей и морфов из движения")
                };
                self.notice = Some((format!("Движение {}: {note}", file_name(&path)), Instant::now()));
                self.playback = Some(Playback::new(file_name(&path), Motion::from_vmd(&vmd), false));
            }
            Err(message) => self.error = Some(format!("{}: {message}", file_name(&path))),
        }
    }

    /// Убрать движение и вернуть модель в исходную позу.
    pub fn clear_motion(&mut self) {
        if self.playback.take().is_some() {
            self.restore_rest();
        }
    }

    /// Вернуть в видеопамять модель в исходной позе, без движения и морфов.
    fn restore_rest(&mut self) {
        let options = self.prepare_options();
        let Some(model) = &mut self.model else { return };
        let (device, queue) = (&self.gpu.device, &self.gpu.queue);
        let base_dir = model.base_dir();
        self.renderer.sync_geometry(device, &mut model.gpu, model.doc.pmx());
        self.renderer.sync_materials(device, queue, &mut model.gpu, model.doc.pmx(), &base_dir, &options);
        self.renderer.sync_bones(device, &mut model.gpu, model.doc.pmx());
    }

    /// Сила морфа в предпросмотре.
    pub fn morph_weight(&self, morph: usize) -> f32 {
        self.model.as_ref().and_then(|m| m.morph_weights.get(morph)).copied().unwrap_or(0.0)
    }

    /// Задать силу морфа в предпросмотре. В модель это ничего не записывает.
    pub fn set_morph_weight(&mut self, morph: usize, weight: f32) {
        if let Some(stored) = self.model.as_mut().and_then(|m| m.morph_weights.get_mut(morph)) {
            *stored = weight;
        }
    }

    /// Включить или выключить расчёт физики при воспроизведении.
    pub fn set_physics(&mut self, enabled: bool) {
        if self.physics_enabled != enabled {
            self.physics_enabled = enabled;
            if let Some(playback) = &mut self.playback {
                playback.shown = None;
                playback.physics = None;
            }
        }
    }

    /// Где кость стоит в показанной позе. `None` — движение не загружено или такой кости нет.
    pub fn posed_bone(&self, bone: usize) -> Option<[f32; 3]> {
        self.playback.as_ref()?.bones.get(bone).copied()
    }

    /// Текущий кадр воспроизведения, если движение загружено.
    pub fn playback_frame(&self) -> Option<f32> {
        self.playback.as_ref().map(|p| p.frame)
    }

    /// Перейти к кадру движения.
    pub fn set_playback_frame(&mut self, frame: f32) {
        if let Some(playback) = &mut self.playback {
            playback.frame = frame.clamp(0.0, playback.motion.last_frame as f32);
        }
    }

    // ───────────────────────────── CSV и буфер обмена ─────────────────────────────

    /// Есть ли на текущей вкладке выбранные строки, которые можно скопировать.
    fn can_copy_rows(&self) -> bool {
        let Some(model) = &self.model else { return false };
        match self.tab.list() {
            Some(List::Textures) => false,
            Some(list) => model.selection.get(list).len() > 0,
            None => matches!(self.tab, Tab::Vertices | Tab::Faces) && model.vertex_selection.contains(&true),
        }
    }

    /// Выбранные строки текущей вкладки текстом CSV — тем же, каким их копирует
    /// оригинальный редактор. `None`, если копировать нечего.
    pub fn copy_rows(&self) -> Option<String> {
        if !self.can_copy_rows() {
            return None;
        }
        let model = self.model.as_ref()?;
        let pmx = model.doc.pmx();
        let text = match self.tab.list() {
            Some(list) => csv::rows(pmx, list, &model.selection.get(list).all()),
            None => csv::vertices(pmx, &model.selected_vertices()),
        };
        (!text.is_empty()).then_some(text)
    }

    /// Вставить строки CSV в список текущей вкладки: объект с именем, которое в
    /// списке уже есть, заменяет прежний, новые встают в конец.
    pub fn paste_rows(&mut self, text: &str) {
        let (Some(list), Some(model)) = (self.tab.list(), &mut self.model) else { return };
        let report = model.doc.edit("Вставить из буфера", csv::sections(Some(list)), |p| csv::paste(p, text, Some(list)));
        if !report.touched(list).is_empty() {
            model.selection.of(list).set_many(report.touched(list).iter().copied(), None);
            self.filter.clear();
            self.reveal = true;
        }
        self.notice = Some((format!("Вставка: {report}"), Instant::now()));
    }

    /// Записать всю модель в файл CSV.
    pub fn export_csv(&mut self, path: PathBuf) -> bool {
        let Some(model) = &self.model else { return false };
        let pmx = model.doc.pmx();
        let soft = if pmx.soft_bodies.is_empty() { "" } else { "; мягкие тела в CSV не попадают" };
        match std::fs::write(&path, csv::to_file_bytes(&csv::model(pmx))) {
            Ok(()) => {
                self.notice = Some((format!("Модель записана в {}{soft}", file_name(&path)), Instant::now()));
                true
            }
            Err(e) => {
                self.error = Some(format!("не удалось записать CSV: {e}"));
                false
            }
        }
    }

    /// Применить файл CSV к открытой модели: одноимённое заменяется, новое добавляется.
    pub fn import_csv(&mut self, path: PathBuf) {
        let Some(model) = &mut self.model else {
            self.error = Some("Чтобы импортировать CSV, сначала откройте или создайте модель".to_owned());
            return;
        };
        let text = match std::fs::read(&path) {
            Ok(bytes) => csv::from_file_bytes(&bytes),
            Err(e) => {
                self.error = Some(format!("{}: не удалось прочитать файл: {e}", file_name(&path)));
                return;
            }
        };
        self.error = None;
        let report = model.doc.edit("Импорт из CSV", Sections::ALL, |p| csv::paste(p, &text, None));
        self.notice = Some((format!("Импорт {}: {report}", file_name(&path)), Instant::now()));
    }

    fn csv_dialog(&self) -> rfd::FileDialog {
        let dialog = rfd::FileDialog::new().add_filter("Текст CSV", &["csv"]);
        match self.model.as_ref().map(OpenModel::base_dir) {
            Some(dir) => dialog.set_directory(dir),
            None => dialog,
        }
    }

    // ───────────────────────────── ручная поза ─────────────────────────────

    /// Включён ли режим позы.
    pub fn is_posing(&self) -> bool {
        self.playback.as_ref().is_some_and(|p| p.manual)
    }

    /// Войти в режим позы: кости двигают и вращают, а модель остаётся как в файле.
    pub fn enter_pose(&mut self) {
        if self.model.is_some() && !self.is_posing() {
            self.playback = Some(Playback::new("ручная поза".to_owned(), Motion::default(), true));
        }
    }

    /// Сдвиг и поворот (кватернион x, y, z, w) кости в ручной позе. `None` — кость стоит как в модели.
    pub fn pose_of(&self, bone: usize) -> Option<([f32; 3], [f32; 4])> {
        let playback = self.playback.as_ref().filter(|p| p.manual)?;
        let name = &self.model.as_ref()?.doc.pmx().bones.get(bone)?.name;
        let sample = playback.motion.bone(&motion_name(name), 0.0)?;
        Some((sample.translation.into(), sample.rotation.into()))
    }

    /// Поставить кость в ручной позе.
    pub fn set_pose(&mut self, bone: usize, translation: [f32; 3], rotation: [f32; 4]) {
        let (Some(playback), Some(model)) = (self.playback.as_mut().filter(|p| p.manual), &self.model) else { return };
        let Some(bone) = model.doc.pmx().bones.get(bone) else { return };
        playback.motion.set_bone(&motion_name(&bone.name), BoneSample { translation: translation.into(), rotation: unit(rotation) });
        playback.shown = None;
    }

    /// Вернуть в исходное положение выбранные кости, а с `all` — всю позу вместе с морфами.
    pub fn reset_pose(&mut self, all: bool) {
        let (Some(playback), Some(model)) = (self.playback.as_mut().filter(|p| p.manual), &mut self.model) else { return };
        if all {
            playback.motion = Motion::default();
            model.morph_weights.fill(0.0);
        } else {
            for bone in model.selection.bone.all() {
                if let Some(bone) = model.doc.pmx().bones.get(bone) {
                    playback.motion.clear_bone(&motion_name(&bone.name));
                }
            }
        }
        // Тела возвращаются на места: иначе они рванулись бы за костями через всю сцену.
        playback.shown = None;
        playback.physics = None;
    }

    /// Прочитать позу из файла VPD. Включает режим позы.
    pub fn load_pose(&mut self, path: PathBuf) {
        let Some(model) = &mut self.model else {
            self.error = Some("Чтобы открыть позу, сначала откройте модель".to_owned());
            return;
        };
        let vpd = std::fs::read(&path).map_err(|e| format!("не удалось прочитать файл: {e}")).and_then(|bytes| Vpd::from_bytes(&bytes));
        let vpd = match vpd {
            Ok(vpd) => vpd,
            Err(message) => {
                self.error = Some(format!("{}: {message}", file_name(&path)));
                return;
            }
        };
        self.error = None;
        let pmx = model.doc.pmx();
        let mut motion = Motion::default();
        let mut missing = 0;
        for bone in &vpd.bones {
            let track = motion_name(&bone.name);
            missing += usize::from(!pmx.bones.iter().any(|b| motion_name(&b.name) == track));
            motion.set_bone(&track, BoneSample { translation: bone.translation.into(), rotation: unit(bone.rotation) });
        }
        // Веса морфов из файла встают на ползунки вкладки «Морфы».
        model.morph_weights.fill(0.0);
        for (name, weight) in &vpd.morphs {
            let track = motion_name(name);
            match pmx.morphs.iter().position(|m| motion_name(&m.name) == track) {
                Some(index) if index < model.morph_weights.len() => model.morph_weights[index] = *weight,
                _ => missing += 1,
            }
        }
        let note = if missing == 0 {
            "все кости и морфы найдены в модели".to_owned()
        } else {
            format!("в модели нет {missing} костей и морфов из позы")
        };
        self.notice = Some((format!("Поза {}: {note}", file_name(&path)), Instant::now()));
        self.playback = Some(Playback::new(file_name(&path), motion, true));
    }

    /// Записать ручную позу в файл VPD.
    pub fn save_pose(&mut self, path: PathBuf) -> bool {
        let (Some(playback), Some(model)) = (self.playback.as_ref().filter(|p| p.manual), &self.model) else { return false };
        let pmx = model.doc.pmx();
        let bones = pmx
            .bones
            .iter()
            .filter_map(|bone| {
                let sample = playback.motion.bone(&motion_name(&bone.name), 0.0)?;
                // Кости, оставшиеся на месте, в файл не пишутся — как это делает MMD.
                let still = sample.translation.length_squared() < 1e-12 && sample.rotation.w.abs() > 1.0 - 1e-7;
                (!still).then(|| VpdBone {
                    name: bone.name.clone(),
                    translation: sample.translation.into(),
                    rotation: sample.rotation.into(),
                })
            })
            .collect();
        let morphs = pmx.morphs.iter().zip(&model.morph_weights).filter(|(_, w)| **w != 0.0).map(|(m, w)| (m.name.clone(), *w)).collect();
        let vpd = Vpd { model: format!("{}.osm", pmx.info.name), bones, morphs };
        match std::fs::write(&path, vpd.to_bytes()) {
            Ok(()) => {
                self.notice = Some((format!("Поза сохранена: {}", file_name(&path)), Instant::now()));
                true
            }
            Err(e) => {
                self.error = Some(format!("не удалось сохранить позу: {e}"));
                false
            }
        }
    }

    /// Сделать показанную позу исходным состоянием модели: вершины, кости,
    /// тела и соединения остаются там, где они сейчас показаны.
    pub fn bake_pose(&mut self) {
        let (Some(playback), Some(model)) = (self.playback.as_mut().filter(|p| p.manual), &mut self.model) else { return };
        let Some(pose) = &playback.pose else { return };
        let pmx = model.doc.pmx();
        if playback.posed.len() != pmx.vertices.len() || pose.global.len() != pmx.bones.len() {
            return;
        }
        let posed = &playback.posed;
        let sections = Sections::VERTICES | Sections::BONES | Sections::BODIES | Sections::JOINTS | Sections::MORPHS;
        model.doc.edit("Записать позу в модель", sections, |p| {
            // Сначала то, что считается по прежним местам вершин и костей, затем сами вершины.
            transform::rebase(p, &pose.global, &pose.skin);
            for (vertex, shown) in p.vertices.iter_mut().zip(posed) {
                // Вершины, которые поза не сдвинула, остаются прежними до последнего бита.
                let apart = |a: [f32; 3], b: [f32; 3]| (Vec3::from(a) - Vec3::from(b)).length_squared() > 1e-8;
                if apart(vertex.position, shown.position) || apart(vertex.normal, shown.normal) {
                    (vertex.position, vertex.normal) = (shown.position, shown.normal);
                }
            }
        });
        // Поза стала самой моделью: поверх неё начинается новая, пустая.
        playback.motion = Motion::default();
        model.morph_weights.fill(0.0);
        playback.shown = None;
        playback.physics = None;
        playback.pose = None;
        self.notice = Some(("Поза записана в модель: теперь это её исходное положение".to_owned(), Instant::now()));
    }

    /// Где стоит манипулятор позы: на главной из выбранных костей, там, где она показана.
    fn pose_origin(&self) -> Option<Vec3> {
        let playback = self.playback.as_ref().filter(|p| p.manual && self.tab == Tab::Bones)?;
        let bone = self.model.as_ref()?.selection.bone.primary()?;
        playback.bones.get(bone).map(|p| Vec3::from(*p))
    }

    /// Манипулятор позы протащили: выбранные кости сдвигаются или поворачиваются
    /// от того положения, в котором их взяли. Меняется поза, а не модель.
    fn apply_pose_drag(&mut self, serial: u64, transform: Transform) {
        let (Some(playback), Some(model)) = (self.playback.as_mut().filter(|p| p.manual), &self.model) else { return };
        let pmx = model.doc.pmx();
        if self.pose_grab.as_ref().is_none_or(|grab| grab.serial != serial) {
            let globals = playback.pose.as_ref().map(|pose| pose.global.as_slice()).unwrap_or_default();
            let taken = model
                .selection
                .bone
                .primary_first()
                .into_iter()
                .filter_map(|index| {
                    let bone = pmx.bones.get(index)?;
                    let track = motion_name(&bone.name);
                    let sample =
                        playback.motion.bone(&track, 0.0).unwrap_or(BoneSample { translation: Vec3::ZERO, rotation: Quat::IDENTITY });
                    // Сдвиг и поворот кости заданы в осях её родителя.
                    let parent = usize::try_from(bone.parent).ok().and_then(|p| globals.get(p)).map_or(Quat::IDENTITY, Quat::from_mat4);
                    Some((track, bone.flags, sample, parent))
                })
                .collect();
            self.pose_grab = Some(PoseGrab { serial, taken });
        }
        let Some(grab) = &self.pose_grab else { return };
        let mut moved = false;
        for (track, flags, base, parent) in &grab.taken {
            let sample = match transform {
                Transform::Move(delta) if flags.contains(pmx::BoneFlags::MOVABLE) => {
                    BoneSample { translation: base.translation + parent.inverse() * delta, rotation: base.rotation }
                }
                Transform::Rotate { rotation, .. } if flags.contains(pmx::BoneFlags::ROTATABLE) => BoneSample {
                    translation: base.translation,
                    rotation: (parent.inverse() * rotation * *parent * base.rotation).normalize(),
                },
                _ => continue,
            };
            playback.motion.set_bone(track, sample);
            moved = true;
        }
        if moved {
            playback.shown = None;
        } else if matches!(transform, Transform::Move(_)) {
            self.notice = Some(("Эту кость можно только вращать: у неё не включено перемещение".to_owned(), Instant::now()));
        }
    }

    fn open_pose_dialog(&mut self) {
        let mut dialog = rfd::FileDialog::new().add_filter("Позы VPD", &["vpd"]);
        if let Some(dir) = self.model.as_ref().map(|m| m.base_dir()) {
            dialog = dialog.set_directory(dir);
        }
        if let Some(path) = dialog.pick_file() {
            self.load_pose(path);
        }
    }

    fn save_pose_dialog(&mut self) {
        let mut dialog = rfd::FileDialog::new().add_filter("Позы VPD", &["vpd"]).set_file_name("поза.vpd");
        if let Some(dir) = self.model.as_ref().map(|m| m.base_dir()) {
            dialog = dialog.set_directory(dir);
        }
        if let Some(path) = dialog.save_file() {
            self.save_pose(path);
        }
    }

    /// Полоса режима позы под 3D-видом.
    fn pose_bar(&mut self, ui: &mut egui::Ui) {
        #[derive(Clone, Copy)]
        enum Action {
            ResetBones,
            ResetAll,
            Bake,
            Leave,
        }
        let mut action = None;
        let mut toggled = false;
        ui.horizontal(|ui| {
            ui.strong("Режим позы");
            ui.weak("кости двигают и вращают на вкладке «Кости», сама модель не меняется");
            toggled = ui
                .checkbox(&mut self.physics_enabled, "Физика")
                .on_hover_text("Тела и соединения считаются всё время: волосы и одежда провисают и качаются вслед за костями.")
                .changed();
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                for (title, hint, result) in [
                    ("Выйти из позы", "Вернуть модель в исходное положение; поза будет потеряна, если её не сохранить", Action::Leave),
                    ("Записать в модель", "Сделать показанную позу исходным положением модели", Action::Bake),
                    ("Сбросить позу", "Вернуть на место все кости и морфы", Action::ResetAll),
                    ("Сбросить кость", "Вернуть на место выбранные кости", Action::ResetBones),
                ] {
                    if ui.button(title).on_hover_text(hint).clicked() {
                        action = Some(result);
                    }
                }
            });
        });
        if toggled && let Some(playback) = &mut self.playback {
            playback.shown = None;
            playback.physics = None;
        }
        match action {
            Some(Action::ResetBones) => self.reset_pose(false),
            Some(Action::ResetAll) => self.reset_pose(true),
            Some(Action::Bake) => self.bake_pose(),
            Some(Action::Leave) => self.clear_motion(),
            None => {}
        }
    }

    fn open_motion_dialog(&mut self) {
        let mut dialog = rfd::FileDialog::new().add_filter("Движения VMD", &["vmd"]);
        if let Some(dir) = self.model.as_ref().map(|m| m.base_dir()) {
            dialog = dialog.set_directory(dir);
        }
        if let Some(path) = dialog.pick_file() {
            self.load_motion(path);
        }
    }

    // ───────────────────────────── вершины ─────────────────────────────

    /// Положения и нормали вершин в том виде, в каком модель сейчас показана:
    /// в позе, если загружено движение, иначе исходные.
    fn shown_vertices(&self) -> (Vec<[f32; 3]>, Vec<[f32; 3]>) {
        let Some(model) = &self.model else { return (Vec::new(), Vec::new()) };
        let pmx = model.doc.pmx();
        let posed = match (&self.playback, &self.preview) {
            (Some(playback), _) => Some(&playback.posed),
            (None, Some(preview)) => Some(&preview.posed),
            (None, None) => None,
        };
        match posed {
            Some(posed) if posed.len() == pmx.vertices.len() => {
                (posed.iter().map(|v| v.position).collect(), posed.iter().map(|v| v.normal).collect())
            }
            _ => (pmx.vertices.iter().map(|v| v.position).collect(), pmx.vertices.iter().map(|v| v.normal).collect()),
        }
    }

    // ───────────────────────────── морфы ─────────────────────────────

    /// Вершинный морф, который сейчас правят в 3D-виде.
    fn morph_editing(&self) -> Option<usize> {
        let model = self.model.as_ref()?;
        if self.tab != Tab::Morphs || !model.morph_edit || self.playback.is_some() {
            return None;
        }
        let index = model.selection.morph.primary()?;
        matches!(model.doc.pmx().morphs.get(index)?.offsets, MorphOffsets::Vertex(_)).then_some(index)
    }

    /// На этой вкладке в 3D-виде выбирают вершины.
    fn picks_vertices(&self) -> bool {
        self.model.is_some() && (matches!(self.tab, Tab::Vertices | Tab::Faces) || self.morph_editing().is_some())
    }

    /// Веса морфов, с которыми модель надо показать. Морфы видны только на своей
    /// вкладке: на остальных правят саму модель, и она должна быть как в файле.
    fn preview_weights(&self) -> Option<Vec<f32>> {
        let model = self.model.as_ref()?;
        if self.tab != Tab::Morphs || self.playback.is_some() {
            return None;
        }
        // Морф, который правят, показан один и в полную силу: вершины стоят
        // ровно там, куда он их ставит, и манипулятор двигает то, что видно.
        if let Some(index) = self.morph_editing() {
            let mut weights = vec![0.0; model.morph_weights.len()];
            *weights.get_mut(index)? = 1.0;
            return Some(weights);
        }
        model.morph_weights.iter().any(|w| *w != 0.0).then(|| model.morph_weights.clone())
    }

    /// Показать модель с морфами предпросмотра или вернуть её в исходный вид.
    fn update_preview(&mut self) {
        let Some(weights) = self.preview_weights() else {
            if self.preview.take().is_some() {
                self.preview_serial += 1;
                // Движение, если оно загружено, само показывает модель в своей позе.
                if self.playback.is_none() {
                    self.restore_rest();
                }
            }
            return;
        };
        let Some(model) = &mut self.model else { return };
        let pmx = model.doc.pmx();
        let revision = model.doc.revision();
        let key = (revision, weights.iter().map(|w| w.to_bits()).collect::<Vec<_>>());
        if self.preview.as_ref().is_some_and(|p| p.key == key) {
            return;
        }
        if self.preview_rig.as_ref().is_none_or(|(_, built_for)| *built_for != revision) {
            self.preview_rig = Some((Rig::new(pmx), revision));
        }
        let Some((rig, _)) = &self.preview_rig else { return };
        let pose = rig.pose_with(pmx, None, 0.0, &weights);
        let posed = pmx_anim::deform(pmx, &pose);
        show_pose(&self.renderer, &self.gpu, &mut model.gpu, pmx, &pose, &posed);
        self.preview = Some(Preview { key, posed });
        self.preview_serial += 1;
    }

    // ───────────────────────────── выбор в 3D-виде ─────────────────────────────

    /// Выбор вершин мышью в 3D-виде: щелчок берёт ближайшую вершину, рамка — все внутри.
    fn select_in_view(&mut self, ui: &egui::Ui, response: &egui::Response, rect: egui::Rect) {
        let primary = egui::PointerButton::Primary;
        let pointer = ui.input(|i| i.pointer.latest_pos());
        if response.drag_started_by(primary) {
            // Рамка начинается там, где кнопку нажали, а не там, где движение мыши
            // было распознано как перетаскивание.
            self.vertex_tools.drag_start = ui.input(|i| i.pointer.press_origin()).or(pointer);
        }
        let dragged = match (self.vertex_tools.drag_start, pointer) {
            (Some(start), Some(now)) if response.dragged_by(primary) || response.drag_stopped_by(primary) => {
                Some(egui::Rect::from_two_pos(start, now))
            }
            _ => None,
        };
        self.selection_rect = dragged.filter(|_| response.dragged_by(primary));
        let mut clicked = response.clicked_by(primary).then_some(pointer).flatten();
        let mut finished = dragged.filter(|_| response.drag_stopped_by(primary));
        // Рамка в пару пикселей — это щелчок дрогнувшей рукой, а не выбор пустой области.
        if let Some(frame) = finished
            && frame.width().max(frame.height()) < 3.0
        {
            (clicked, finished) = (Some(frame.center()), None);
        }
        if response.drag_stopped_by(primary) {
            self.vertex_tools.drag_start = None;
        }
        if clicked.is_none() && finished.is_none() {
            return;
        }

        let mode = ui.input(|i| {
            if i.modifiers.command {
                SelectMode::Remove
            } else if i.modifiers.shift {
                SelectMode::Add
            } else {
                SelectMode::Replace
            }
        });
        let (positions, normals) = self.shown_vertices();
        let view = PickView::new(&self.camera, rect.width(), rect.height());
        let facing_only = self.vertex_tools.facing_only;
        let by_face = self.tab == Tab::Faces;
        let Some(model) = &mut self.model else { return };
        let pickable = vertices::pickable_vertices(model.doc.pmx(), &model.hidden);
        let allowed = |i: usize| pickable[i] && (!facing_only || view.faces_camera(positions[i], normals[i]));
        // Координаты мыши переводятся в координаты 3D-вида.
        let local = |p: egui::Pos2| pmx_render::glam::Vec2::new(p.x - rect.min.x, p.y - rect.min.y);
        let picked: Vec<usize> = match (finished, clicked) {
            (Some(frame), _) => pick::in_rect(&view, &positions, local(frame.min), local(frame.max), allowed),
            (None, Some(point)) if by_face => {
                let pmx = model.doc.pmx();
                let hidden = |material: usize| model.hidden.get(material).copied().unwrap_or(false);
                let shown = mesh::triangles(pmx)
                    .into_iter()
                    .enumerate()
                    .filter(|(_, t)| !t.material.is_some_and(hidden))
                    .map(|(n, t)| (n, [pmx.faces[t.start], pmx.faces[t.start + 1], pmx.faces[t.start + 2]]));
                pick::triangle(&view, &positions, shown, local(point)).map(|n| mesh::triangle_vertices(pmx, &[n])).unwrap_or_default()
            }
            (None, Some(point)) => pick::nearest(&view, &positions, local(point), 8.0, allowed).into_iter().collect(),
            (None, None) => return,
        };
        model.select_vertices(picked, mode);
    }

    /// Кисть весов: пока левая кнопка зажата, вершины под кистью получают мазок
    /// за мазком. Весь проход от нажатия до отпускания — один шаг отмены.
    fn brush_in_view(&mut self, ui: &egui::Ui, response: &egui::Response, rect: egui::Rect) {
        let primary = egui::PointerButton::Primary;
        let (pointer, pressed) = ui.input(|i| (i.pointer.latest_pos(), i.pointer.press_origin()));
        if response.drag_started_by(primary) {
            self.vertex_tools.stroke += 1;
            self.vertex_tools.last_dab = None;
        }
        // Первый мазок ложится там, где кнопку нажали; щелчок без движения — тоже мазок.
        let at = if response.drag_started_by(primary) {
            pressed.or(pointer)
        } else if response.dragged_by(primary) {
            pointer
        } else if response.clicked_by(primary) {
            self.vertex_tools.stroke += 1;
            self.vertex_tools.last_dab = None;
            pointer
        } else {
            None
        };
        let Some(at) = at else { return };
        let radius = self.vertex_tools.brush_radius.max(1.0);
        // Следующий мазок — когда кисть отошла от прошлого на четверть радиуса:
        // так сила прохода не зависит от частоты кадров.
        if self.vertex_tools.last_dab.is_some_and(|last| last.distance(at) < radius * 0.25) {
            return;
        }
        self.vertex_tools.last_dab = Some(at);

        let (positions, normals) = self.shown_vertices();
        let view = PickView::new(&self.camera, rect.width(), rect.height());
        let tools = &self.vertex_tools;
        let (bone, mode, strength, target, facing_only) =
            (tools.bone, tools.brush_mode, tools.brush_strength, tools.weight, tools.facing_only);
        let key = 0x6272_7573_6800_0000 | tools.stroke;
        let Some(model) = &mut self.model else { return };
        let pmx = model.doc.pmx();
        if mode != BrushMode::Smooth && usize::try_from(bone).ok().is_none_or(|b| b >= pmx.bones.len()) {
            self.notice = Some(("Кисть красит вес кости: выберите кость на вкладке вершин".to_owned(), Instant::now()));
            return;
        }
        let pickable = vertices::pickable_vertices(pmx, &model.hidden);
        let allowed = |i: usize| pickable[i] && (!facing_only || view.faces_camera(positions[i], normals[i]));
        let centre = pmx_render::glam::Vec2::new(at.x - rect.min.x, at.y - rect.min.y);
        let reach = pmx_render::glam::Vec2::splat(radius);
        // Сила спадает от середины кисти к краю.
        let touched: Vec<(usize, f32)> = pick::in_rect(&view, &positions, centre - reach, centre + reach, allowed)
            .into_iter()
            .filter_map(|i| {
                let distance = (view.project(positions[i])? - centre).length();
                (distance < radius).then(|| (i, 1.0 - distance / radius))
            })
            .collect();
        if touched.is_empty() {
            return;
        }
        model.doc.edit_held("Кисть весов", Sections::VERTICES, key, |p| match mode {
            BrushMode::Add => pmx_doc::weights::paint(p, bone, &touched, pmx_doc::weights::Brush::Add, strength),
            BrushMode::Subtract => pmx_doc::weights::paint(p, bone, &touched, pmx_doc::weights::Brush::Subtract, strength),
            BrushMode::Blend => pmx_doc::weights::paint(p, bone, &touched, pmx_doc::weights::Brush::Blend { target }, strength),
            BrushMode::Smooth => {
                let scaled: Vec<(usize, f32)> = touched.iter().map(|&(i, force)| (i, force * strength)).collect();
                pmx_doc::weights::smooth(p, &scaled)
            }
        });
        ui.ctx().request_repaint();
    }

    /// Включить кисть весов с такими настройками — то же, что галочка и поля на вкладке вершин.
    pub fn set_weight_brush(&mut self, bone: i32, mode: BrushMode, radius: f32, strength: f32) {
        let tools = &mut self.vertex_tools;
        (tools.brush, tools.bone, tools.brush_mode, tools.brush_radius, tools.brush_strength) = (true, bone, mode, radius, strength);
    }

    /// Выбор кости, тела или соединения щелчком в 3D-виде. Повторный щелчок по
    /// тому же месту перебирает объекты, стоящие друг за другом. С `add` (зажат
    /// Ctrl) объект добавляется к выбранным или убирается из них.
    fn pick_object(&mut self, view: &PickView, point: pmx_render::glam::Vec2, add: bool) {
        /// На каком расстоянии от точки щелчок её ещё берёт.
        const RADIUS: f32 = 10.0;
        let Some(model) = &mut self.model else { return };
        let pmx = model.doc.pmx();
        let (list, found): (List, Vec<usize>) = match self.tab {
            Tab::Bones => {
                // Пока загружено движение, кости показаны в позе — там их и ищут.
                let positions: Vec<[f32; 3]> = match &self.playback {
                    Some(playback) if playback.bones.len() == pmx.bones.len() => playback.bones.clone(),
                    _ => pmx.bones.iter().map(|b| b.position).collect(),
                };
                (List::Bones, pick::near_points(view, &positions, point, RADIUS))
            }
            Tab::Bodies => {
                let (origin, direction) = view.ray(point);
                let mut hits: Vec<(usize, f32)> = pmx
                    .rigid_bodies
                    .iter()
                    .enumerate()
                    .filter_map(|(i, body)| Some((i, shapes::body_hit(body, origin, direction)?)))
                    .collect();
                hits.sort_by(|a, b| a.1.total_cmp(&b.1));
                (List::Bodies, hits.into_iter().map(|(i, _)| i).collect())
            }
            Tab::Joints => {
                let positions: Vec<[f32; 3]> = pmx.joints.iter().map(|j| j.position).collect();
                (List::Joints, pick::near_points(view, &positions, point, RADIUS))
            }
            _ => return,
        };
        // Щелчок мимо выбор не снимает: иначе его сбивал бы каждый промах.
        if found.is_empty() {
            return;
        }
        let picked = model.selection.of(list);
        if add {
            picked.toggle(found[0]);
        } else {
            let next = match picked.primary().and_then(|current| found.iter().position(|&i| i == current)) {
                Some(at) => found[(at + 1) % found.len()],
                None => found[0],
            };
            picked.set(Some(next));
        }
        // Выбранное должно быть видно в списке, даже если его скрывал поиск.
        self.filter.clear();
        self.reveal = true;
    }

    /// Выбор костей, тел и соединений рамкой: левая кнопка с зажатым Ctrl.
    /// С Shift найденное добавляется к уже выбранному. Возвращает `true`,
    /// пока левая кнопка занята рамкой.
    fn box_objects(&mut self, ui: &egui::Ui, response: &egui::Response, rect: egui::Rect, view: &PickView) -> bool {
        let primary = egui::PointerButton::Primary;
        let list = match self.tab {
            Tab::Bones => List::Bones,
            Tab::Bodies => List::Bodies,
            Tab::Joints => List::Joints,
            _ => return false,
        };
        let (ctrl, shift, pointer, origin) =
            ui.input(|i| (i.modifiers.command, i.modifiers.shift, i.pointer.latest_pos(), i.pointer.press_origin()));
        if response.drag_started_by(primary) && ctrl {
            self.object_box = origin.or(pointer);
        }
        let Some(start) = self.object_box else { return false };
        let frame = pointer.map(|now| egui::Rect::from_two_pos(start, now));
        if response.dragged_by(primary) {
            self.selection_rect = frame;
            return true;
        }
        self.object_box = None;
        self.selection_rect = None;
        // Рамка в пару пикселей — это щелчок дрогнувшей рукой: им занимается выбор щелчком.
        let Some(frame) = frame.filter(|f| response.drag_stopped_by(primary) && f.width().max(f.height()) >= 3.0) else { return false };
        let Some(model) = &mut self.model else { return true };
        let pmx = model.doc.pmx();
        let positions: Vec<[f32; 3]> = match list {
            // Пока загружено движение, кости показаны в позе — там их и ищут.
            List::Bones => match &self.playback {
                Some(playback) if playback.bones.len() == pmx.bones.len() => playback.bones.clone(),
                _ => pmx.bones.iter().map(|b| b.position).collect(),
            },
            List::Bodies => pmx.rigid_bodies.iter().map(|b| b.position).collect(),
            _ => pmx.joints.iter().map(|j| j.position).collect(),
        };
        let local = |p: egui::Pos2| pmx_render::glam::Vec2::new(p.x - rect.min.x, p.y - rect.min.y);
        let found = pick::in_rect(view, &positions, local(frame.min), local(frame.max), |_| true);
        // Пустая рамка выбор не снимает, как и щелчок мимо.
        if found.is_empty() {
            return true;
        }
        let picked = model.selection.of(list);
        if shift {
            picked.add(found);
        } else {
            picked.set_many(found, None);
        }
        self.filter.clear();
        self.reveal = true;
        true
    }

    /// Перестроить точки вершин в 3D-виде, если изменилось то, от чего они зависят.
    fn update_points(&mut self) {
        if !self.picks_vertices() {
            return;
        }
        let morph = self.morph_editing();
        let Some(model) = &self.model else { return };
        let key = PointsKey {
            revision: model.doc.revision(),
            selection: model.selection_version,
            pose: self.playback.as_ref().and_then(|p| p.shown),
            preview: self.preview_serial,
            morph,
            weight_bone: if self.tab == Tab::Vertices { self.vertex_tools.bone } else { -1 },
            hidden: model.hidden.clone(),
        };
        if self.points_key.as_ref() == Some(&key) {
            return;
        }
        let (positions, _) = self.shown_vertices();
        let pmx = model.doc.pmx();
        let pickable = vertices::pickable_vertices(pmx, &model.hidden);
        let weight_bone = usize::try_from(key.weight_bone).ok().filter(|b| *b < pmx.bones.len());
        // При правке морфа цветом выделены вершины, которые он уже сдвигает.
        let mut in_morph = vec![false; positions.len()];
        if let Some(morph) = morph {
            for vertex in pmx_doc::morphs::vertices(pmx, morph) {
                if let Some(flag) = in_morph.get_mut(vertex) {
                    *flag = true;
                }
            }
        }
        let mut dots = Vec::with_capacity(positions.len());
        let mut marks = Vec::new();
        for (i, position) in positions.iter().enumerate() {
            if !pickable[i] {
                continue;
            }
            let lit = if morph.is_some() {
                in_morph[i].then_some([0.35, 1.0, 0.5, 1.0])
            } else {
                // Вес выбранной кости показан цветом: от синего через зелёный к красному.
                let weight = weight_bone.map_or(0.0, |bone| pmx_doc::weights::weight_of(&pmx.vertices[i].skinning, bone as i32));
                let heat =
                    [(weight * 2.0 - 1.0).clamp(0.0, 1.0), 1.0 - (weight * 2.0 - 1.0).abs(), (1.0 - weight * 2.0).clamp(0.0, 1.0), 1.0];
                (weight > 0.0).then_some(heat)
            };
            let (color, size) = lit.map_or(([0.8, 0.85, 0.95, 0.5], 2.5), |color| (color, 4.0));
            dots.push(PointInstance { position: *position, size, color });
            if model.vertex_selection[i] {
                marks.push(PointInstance { position: *position, size: 7.0, color: [1.0, 0.6, 0.1, 1.0] });
                // У выбранной вершины её цвет виден в середине метки, а не закрыт ею.
                if lit.is_some() {
                    marks.push(PointInstance { position: *position, size: 3.0, color });
                }
            }
        }
        let Some(model) = &mut self.model else { return };
        self.renderer.set_points(&self.gpu.device, &mut model.gpu, &dots, &marks);
        self.points_key = Some(key);
    }

    /// Продвинуть воспроизведение и показать модель в позе текущего кадра.
    fn update_playback(&mut self, ctx: &egui::Context) {
        let (Some(playback), Some(model)) = (&mut self.playback, &mut self.model) else { return };
        let last = playback.motion.last_frame as f32;
        if playback.playing {
            // MMD проигрывает движения с частотой 30 кадров в секунду.
            let dt = ctx.input(|i| i.stable_dt).min(0.1);
            playback.frame += dt * 30.0;
            if playback.frame >= last {
                if playback.looping && last > 0.0 {
                    playback.frame %= last;
                } else {
                    playback.frame = last;
                    playback.playing = false;
                }
            }
            ctx.request_repaint();
        }

        // Поза пересчитывается, только если сменился кадр или сама модель.
        let pmx = model.doc.pmx();
        let revision = model.doc.revision();
        let key = (playback.frame.to_bits(), revision);
        // В ручной позе к костям добавляются ползунки морфов, а физика идёт всё время, а не вместе с кадрами.
        let manual = playback.manual;
        let extra: &[f32] = if manual { &model.morph_weights } else { &[] };
        let live = manual && self.physics_enabled;
        if playback.shown == Some(key) && !live && playback.weights == extra {
            return;
        }
        if playback.rig.as_ref().is_none_or(|(_, built_for)| *built_for != revision) {
            playback.rig = Some((Rig::new(pmx), revision));
        }
        let Some((rig, _)) = &playback.rig else { return };
        let pose = if self.physics_enabled {
            // Кости считаются в два прохода: между ними тела физики ставят свои кости.
            let mut staged = rig.begin(pmx, Some(&playback.motion), playback.frame, extra);
            let bones = staged.globals();
            if playback.physics.as_ref().is_none_or(|(_, built_for)| *built_for != revision) {
                playback.physics = Some((World::new(pmx, &bones), revision));
                playback.physics_frame = None;
            }
            if let Some((world, _)) = &mut playback.physics {
                // Физика идёт вперёд вместе с кадрами. После скачка по времени (перемотка,
                // новый круг) тела возвращаются на места: иначе они рванулись бы через всю сцену.
                const LARGEST_STEP: f32 = 4.0;
                match playback.physics_frame.map(|from| playback.frame - from) {
                    Some(_) if manual => {
                        world.advance(&bones, ctx.input(|i| i.stable_dt).min(0.1));
                    }
                    Some(frames) if (0.0..=LARGEST_STEP).contains(&frames) => {
                        world.advance(&bones, frames / 30.0);
                    }
                    _ => world.reset(&bones),
                }
                playback.physics_frame = Some(playback.frame);
                world.drive(&mut staged);
            }
            staged.finish()
        } else {
            rig.pose_with(pmx, Some(&playback.motion), playback.frame, extra)
        };
        playback.posed = pmx_anim::deform(pmx, &pose);
        playback.bones = (0..pmx.bones.len()).map(|i| pose.bone_position(i).into()).collect();
        show_pose(&self.renderer, &self.gpu, &mut model.gpu, pmx, &pose, &playback.posed);
        playback.weights = extra.to_vec();
        playback.pose = Some(pose);
        playback.shown = Some(key);
        if live {
            ctx.request_repaint();
        }
    }

    /// Полоса управления воспроизведением под 3D-видом.
    fn playback_bar(&mut self, ui: &mut egui::Ui) {
        if self.is_posing() {
            self.pose_bar(ui);
            return;
        }
        let physics = &mut self.physics_enabled;
        let Some(playback) = &mut self.playback else { return };
        let last = playback.motion.last_frame as f32;
        let mut remove = false;
        ui.horizontal(|ui| {
            if ui.button(if playback.playing { "Пауза" } else { "Играть" }).clicked() {
                // Доигранное до конца движение при новом запуске начинается сначала.
                if !playback.playing && playback.frame >= last {
                    playback.frame = 0.0;
                }
                playback.playing = !playback.playing;
            }
            if ui.button("В начало").clicked() {
                playback.frame = 0.0;
            }
            let label = ui.label("Кадр");
            let mut frame = playback.frame.round();
            ui.spacing_mut().slider_width = (ui.available_width() - 420.0).max(120.0);
            if ui.add(egui::Slider::new(&mut frame, 0.0..=last.max(1.0)).fixed_decimals(0)).labelled_by(label.id).changed() {
                playback.frame = frame.min(last);
                playback.playing = false;
            }
            ui.weak(format!("из {last:.0} · {:.1} с", playback.frame / 30.0));
            ui.checkbox(&mut playback.looping, "По кругу");
            let toggled = ui
                .checkbox(physics, "Физика")
                .on_hover_text(
                    "Тела и соединения считаются по ходу движения: волосы и одежда качаются. При перемотке тела возвращаются на места.",
                )
                .changed();
            if toggled {
                // Поза показывается заново, а физика начинает с чистого листа.
                playback.shown = None;
                playback.physics = None;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Убрать движение").clicked() {
                    remove = true;
                }
                ui.weak(playback.file.as_str());
            });
        });
        if remove {
            self.clear_motion();
        }
    }

    /// Сверить файл движения VMD с открытой моделью и показать результат.
    pub fn check_motion(&mut self, path: PathBuf) {
        let Some(model) = &self.model else {
            self.error = Some("Чтобы сверить движение, сначала откройте модель".to_owned());
            return;
        };
        let motion = std::fs::read(&path)
            .map_err(|e| format!("не удалось прочитать файл: {e}"))
            .and_then(|bytes| Vmd::from_bytes(&bytes).map_err(|e| e.to_string()));
        match motion {
            Ok(motion) => {
                self.error = None;
                self.motion = Some(MotionView {
                    file: file_name(&path),
                    model_name: motion.model_name(),
                    last_frame: motion.last_frame(),
                    bone_keys: motion.bones.len(),
                    morph_keys: motion.morphs.len(),
                    is_camera: motion.is_camera_motion(),
                    report: vmd::match_motion(&motion, model.doc.pmx()),
                });
            }
            Err(message) => self.error = Some(format!("{}: {message}", file_name(&path))),
        }
    }

    fn motion_dialog(&mut self) {
        let mut dialog = rfd::FileDialog::new().add_filter("Движения VMD", &["vmd"]);
        if let Some(dir) = self.model.as_ref().map(|m| m.base_dir()) {
            dialog = dialog.set_directory(dir);
        }
        if let Some(path) = dialog.pick_file() {
            self.check_motion(path);
        }
    }

    /// Окно с результатом сверки движения.
    fn motion_window(&mut self, ctx: &egui::Context) {
        let Some(view) = &self.motion else { return };
        let mut open = true;
        egui::Window::new(format!("Движение: {}", view.file))
            .open(&mut open)
            // Окно появляется над 3D-видом, а не поверх вкладок и списков.
            .default_pos(egui::pos2(380.0, 70.0))
            .default_width(420.0)
            .resizable(true)
            .show(ctx, |ui| {
                egui::Grid::new("сведения о движении").num_columns(2).spacing([12.0, 4.0]).show(ui, |ui| {
                    let rows = [
                        ("Записано для модели", view.model_name.clone()),
                        ("Последний кадр", format!("{} ({:.1} с)", view.last_frame, view.last_frame as f32 / 30.0)),
                        ("Ключей костей", view.bone_keys.to_string()),
                        ("Ключей морфов", view.morph_keys.to_string()),
                    ];
                    for (name, value) in rows {
                        ui.weak(name);
                        ui.label(value);
                        ui.end_row();
                    }
                });
                ui.separator();
                if view.is_camera {
                    ui.label("Это движение камеры: к модели оно не относится.");
                    return;
                }
                let r = &view.report;
                if r.missing_bones.is_empty() && r.missing_morphs.is_empty() {
                    ui.colored_label(Color32::from_rgb(120, 200, 120), "Все кости и морфы движения есть в модели.");
                }
                let section = |ui: &mut egui::Ui, title: String, names: &[String], color: Color32| {
                    if names.is_empty() {
                        return;
                    }
                    ui.colored_label(color, title);
                    egui::ScrollArea::vertical().id_salt(names.as_ptr()).max_height(160.0).show(ui, |ui| {
                        for name in names {
                            ui.label(format!("    {name}"));
                        }
                    });
                };
                section(
                    ui,
                    format!("Костей движения нет в модели: {} из {}", r.missing_bones.len(), r.bones),
                    &r.missing_bones,
                    WARNING_COLOR,
                );
                section(
                    ui,
                    format!("Морфов движения нет в модели: {} из {}", r.missing_morphs.len(), r.morphs),
                    &r.missing_morphs,
                    WARNING_COLOR,
                );
                let unreachable = "(имя длиннее 15 байт Shift-JIS или не записывается в ней)";
                section(
                    ui,
                    format!("Кости модели, недоступные для VMD {unreachable}: {}", r.unreachable_bones.len()),
                    &r.unreachable_bones,
                    Color32::from_gray(170),
                );
                section(
                    ui,
                    format!("Морфы модели, недоступные для VMD {unreachable}: {}", r.unreachable_morphs.len()),
                    &r.unreachable_morphs,
                    Color32::from_gray(170),
                );
            });
        if !open {
            self.motion = None;
        }
    }

    /// Забрать результат фоновой загрузки, если он готов.
    fn poll_loading(&mut self) {
        let Some(loading) = &self.loading else { return };
        let outcome = match loading.result.try_recv() {
            Ok(outcome) => outcome,
            Err(std::sync::mpsc::TryRecvError::Empty) => return,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => Err("загрузка прервалась из-за внутренней ошибки".to_owned()),
        };
        let path = self.loading.take().map(|l| l.path).unwrap_or_default();
        match outcome {
            Ok(loaded) => self.install(loaded),
            Err(message) => self.error = Some(format!("{}: {message}", file_name(&path))),
        }
    }

    fn install(&mut self, loaded: Loaded) {
        let Loaded { path, pmx, prepared, read_warnings, from_pmd, fresh, issues, elapsed } = loaded;
        let gpu = self.renderer.upload(&self.gpu.device, &self.gpu.queue, &prepared);
        let vertex_count = pmx.vertices.len();
        self.model = Some(OpenModel {
            hidden: vec![false; pmx.materials.len()],
            doc: Document::new(pmx, (!from_pmd && !fresh).then(|| path.clone())),
            source: path,
            from_pmd,
            fresh,
            gpu,
            issues,
            checked_revision: 0,
            read_notes: read_warnings,
            texture_notes: prepared.problems,
            selection: Selection::default(),
            vertex_selection: vec![false; vertex_count],
            selection_version: 0,
            morph_weights: Vec::new(),
            morph_edit: false,
            highlighted: None,
            load_time: elapsed,
        });
        self.frame_model = true;
        self.frames_with_model = 0;
        self.filter.clear();
        // Сообщение о прежней модели к новой не относится.
        self.notice = None;
        self.motion = None;
        // Движение относится к прежней модели.
        self.playback = None;
    }

    /// Довести всё производное от документа до его текущего состояния:
    /// буферы видеокарты, результаты проверки, выбор в списках.
    fn sync_model(&mut self, ctx: &egui::Context) {
        let options = self.prepare_options();
        let Some(model) = &mut self.model else { return };
        let (device, queue) = (&self.gpu.device, &self.gpu.queue);
        let base_dir = model.base_dir();

        let changes = model.doc.take_changes();
        let geometry = changes.intersects(Sections::VERTICES | Sections::FACES);
        if geometry {
            self.renderer.sync_geometry(device, &mut model.gpu, model.doc.pmx());
        }
        if changes.intersects(Sections::TEXTURES) {
            self.renderer.forget_textures(&mut model.gpu);
            model.texture_notes.clear();
        }
        // Диапазоны граней материалов зависят от геометрии, поэтому после её смены они пересчитываются.
        if geometry || changes.intersects(Sections::MATERIALS | Sections::TEXTURES) {
            let problems = self.renderer.sync_materials(device, queue, &mut model.gpu, model.doc.pmx(), &base_dir, &options);
            model.texture_notes.extend(problems);
        }
        if changes.intersects(Sections::BONES) {
            self.renderer.sync_bones(device, &mut model.gpu, model.doc.pmx());
        }
        if changes.intersects(Sections::BODIES | Sections::JOINTS) {
            self.renderer.sync_physics(device, &mut model.gpu, model.doc.pmx());
        }

        model.reconcile();
        let pmx = model.doc.pmx();

        // Выделение выбранного объекта в 3D-виде перестраивается, когда
        // сменился выбор или сам объект.
        let selected = match self.tab {
            Tab::Bones => model.selection.bone.all(),
            Tab::Bodies => model.selection.body.all(),
            Tab::Joints => model.selection.joint.all(),
            // У граней выделение зависит от выбора вершин, а не от строки списка.
            Tab::Faces => vec![model.selection_version as usize],
            Tab::Info | Tab::Materials | Tab::Textures | Tab::Vertices | Tab::Morphs | Tab::Frames | Tab::Check => Vec::new(),
        };
        let highlighted = (!selected.is_empty()).then(|| (self.tab, selected, model.doc.revision()));
        if highlighted != model.highlighted {
            let mut lines = Vec::new();
            match &highlighted {
                Some((Tab::Bones, indices, _)) => indices.iter().for_each(|&i| shapes::bone_highlight(pmx, i, &mut lines)),
                Some((Tab::Bodies, indices, _)) => {
                    indices.iter().for_each(|&i| shapes::body_lines(&pmx.rigid_bodies[i], shapes::HIGHLIGHT, &mut lines))
                }
                Some((Tab::Joints, indices, _)) => {
                    indices.iter().for_each(|&i| shapes::joint_lines(&pmx.joints[i], shapes::HIGHLIGHT, &mut lines))
                }
                Some((Tab::Faces, _, _)) => {
                    // Контуры выбранных граней. На огромном выборе рисуется только его начало.
                    const LIMIT: usize = 50_000;
                    const COLOR: [f32; 4] = [1.0, 0.6, 0.1, 1.0];
                    let all = mesh::triangles(pmx);
                    for number in mesh::selected_triangles(pmx, &model.vertex_selection).into_iter().take(LIMIT) {
                        let start = all[number].start;
                        let corner = |k: usize| pmx.vertices[pmx.faces[start + k] as usize].position;
                        for (from, to) in [(0, 1), (1, 2), (2, 0)] {
                            lines.push(LineVertex { position: corner(from), color: COLOR });
                            lines.push(LineVertex { position: corner(to), color: COLOR });
                        }
                    }
                }
                _ => {}
            }
            self.renderer.set_highlight(device, &mut model.gpu, &lines);
            model.highlighted = highlighted;
        }

        // Проверка пересчитывается, когда правка закончена, а не на каждом
        // шаге перетаскивания ползунка.
        let dragging = ctx.input(|i| i.pointer.any_down());
        if model.checked_revision != model.doc.revision() && !dragging {
            model.issues = pmx::check(pmx);
            model.checked_revision = model.doc.revision();
        }
        if ctx.input(|i| i.pointer.any_released()) {
            model.doc.seal();
        }
    }

    fn update_title(&mut self, ctx: &egui::Context) {
        let title = match &self.model {
            Some(model) => {
                let name = model.display_name();
                format!("{}{name} — {APP_NAME}", if model.doc.is_dirty() { "● " } else { "" })
            }
            None => APP_NAME.to_owned(),
        };
        if title != self.title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.title = title;
        }
    }

    fn undo(&mut self) {
        if let Some(model) = &mut self.model {
            model.doc.undo();
        }
    }

    fn redo(&mut self) {
        if let Some(model) = &mut self.model {
            model.doc.redo();
        }
    }

    // ───────────────────────────── интерфейс ─────────────────────────────

    fn shortcuts(&mut self, ctx: &egui::Context) {
        use egui::{Key, Modifiers};
        // Пока курсор стоит в текстовом поле, буква F — это текст, а не команда.
        let typing = ctx.text_edit_focused();
        let ctrl_shift = Modifiers::COMMAND | Modifiers::SHIFT;
        // Сочетания с Shift проверяются первыми, иначе их перехватит вариант без Shift.
        let (save_as, redo_alt, open, save, undo, redo, frame_all, select_all) = ctx.input_mut(|i| {
            (
                i.consume_key(ctrl_shift, Key::S),
                i.consume_key(ctrl_shift, Key::Z),
                i.consume_key(Modifiers::COMMAND, Key::O),
                i.consume_key(Modifiers::COMMAND, Key::S),
                i.consume_key(Modifiers::COMMAND, Key::Z),
                i.consume_key(Modifiers::COMMAND, Key::Y),
                !typing && i.consume_key(Modifiers::NONE, Key::F),
                !typing && i.consume_key(Modifiers::COMMAND, Key::A),
            )
        });
        if !typing {
            for (key, mode) in [(Key::W, Mode::Move), (Key::E, Mode::Rotate), (Key::R, Mode::Scale)] {
                if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, key)) {
                    self.gizmo.mode = mode;
                }
            }
        }
        if open {
            self.request(Pending::OpenDialog, ctx);
        }
        if save_as {
            self.save_as_dialog();
        } else if save {
            self.save();
        }
        if redo || redo_alt {
            self.redo();
        } else if undo {
            self.undo();
        }
        if frame_all {
            self.frame_model = true;
        }
        self.select_all |= select_all;
        // Ctrl+C и Ctrl+V вне текстовых полей копируют и вставляют строки списка.
        if !typing {
            let (copy, pasted) = ctx.input(|i| {
                let pasted = i.events.iter().find_map(|event| match event {
                    egui::Event::Paste(text) => Some(text.clone()),
                    _ => None,
                });
                (i.events.iter().any(|event| matches!(event, egui::Event::Copy)), pasted)
            });
            if copy {
                self.copy_rows_to_clipboard(ctx);
            }
            if let Some(text) = pasted {
                self.paste_rows(&text);
            }
        }
    }

    fn copy_rows_to_clipboard(&mut self, ctx: &egui::Context) {
        if let Some(text) = self.copy_rows() {
            let rows = text.lines().filter(|line| !line.starts_with(';')).count();
            ctx.copy_text(text);
            self.notice = Some((format!("Скопировано строк CSV: {rows}"), Instant::now()));
        }
    }

    fn menu(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let has_model = self.model.is_some();
        egui::MenuBar::new().ui(ui, |ui| {
            ui.menu_button("Файл", |ui| {
                if ui.button("Создать").on_hover_text("Пустая модель с костью «センター» и системными рамками").clicked()
                {
                    ui.close();
                    self.request(Pending::New, &ctx);
                }
                if ui.button("Открыть…   Ctrl+O").clicked() {
                    ui.close();
                    self.request(Pending::OpenDialog, &ctx);
                }
                if ui.add_enabled(has_model, egui::Button::new("Сохранить   Ctrl+S")).clicked() {
                    ui.close();
                    self.save();
                }
                if ui.add_enabled(has_model, egui::Button::new("Сохранить как…   Ctrl+Shift+S")).clicked() {
                    ui.close();
                    self.save_as_dialog();
                }
                if ui
                    .add_enabled(has_model, egui::Button::new("Экспорт в CSV…"))
                    .on_hover_text("Вся модель текстом CSV, как в оригинальном редакторе")
                    .clicked()
                {
                    ui.close();
                    if let Some(path) = self.csv_dialog().set_file_name("модель.csv").save_file() {
                        self.export_csv(path);
                    }
                }
                if ui
                    .add_enabled(has_model, egui::Button::new("Импорт из CSV…"))
                    .on_hover_text("Применить файл CSV к открытой модели: одноимённые объекты заменяются, новые добавляются")
                    .clicked()
                {
                    ui.close();
                    if let Some(path) = self.csv_dialog().pick_file() {
                        self.import_csv(path);
                    }
                }
                if ui
                    .add_enabled(has_model, egui::Button::new("Добавить модель…"))
                    .on_hover_text("Добавить в открытую модель всё содержимое другой: одежду, причёску, аксессуар")
                    .clicked()
                {
                    ui.close();
                    let mut dialog = rfd::FileDialog::new().add_filter("Модели PMX и PMD", &["pmx", "pmd"]).add_filter("Все файлы", &["*"]);
                    if let Some(dir) = self.model.as_ref().map(OpenModel::base_dir) {
                        dialog = dialog.set_directory(dir);
                    }
                    if let Some(path) = dialog.pick_file() {
                        self.request_append(path);
                    }
                }
                ui.separator();
                if ui.add_enabled(has_model, egui::Button::new("Открыть движение VMD…")).clicked() {
                    ui.close();
                    self.open_motion_dialog();
                }
                if ui.add_enabled(has_model, egui::Button::new("Сверить движение VMD…")).clicked() {
                    ui.close();
                    self.motion_dialog();
                }
                ui.separator();
                if ui.button("Выход").clicked() {
                    ui.close();
                    self.request(Pending::Close, &ctx);
                }
            });
            ui.menu_button("Правка", |ui| {
                let (undo, redo) = match self.document() {
                    Some(doc) => (doc.undo_label().map(str::to_owned), doc.redo_label().map(str::to_owned)),
                    None => (None, None),
                };
                let item = |verb: &str, label: &Option<String>, keys: &str| match label {
                    Some(label) => format!("{verb}: {label}   {keys}"),
                    None => format!("{verb}   {keys}"),
                };
                if ui.add_enabled(undo.is_some(), egui::Button::new(item("Отменить", &undo, "Ctrl+Z"))).clicked() {
                    self.undo();
                }
                if ui.add_enabled(redo.is_some(), egui::Button::new(item("Повторить", &redo, "Ctrl+Y"))).clicked() {
                    self.redo();
                }
                ui.separator();
                let csv_hint = "Строки списка — текстом CSV, тем же, что у оригинального редактора: его можно вставить туда, в таблицу или в другую модель";
                if ui.add_enabled(self.can_copy_rows(), egui::Button::new("Копировать строки   Ctrl+C")).on_hover_text(csv_hint).clicked() {
                    ui.close();
                    self.copy_rows_to_clipboard(&ctx);
                }
                if ui
                    .add_enabled(has_model && self.tab.list().is_some(), egui::Button::new("Вставить строки   Ctrl+V"))
                    .on_hover_text("Строки CSV из буфера обмена — в список текущей вкладки: одноимённые объекты заменяются, новые встают в конец")
                    .clicked()
                {
                    ui.close();
                    ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaste);
                }
                ui.separator();
                if ui.add_enabled(has_model, egui::Button::new("Почистить рамки отображения")).clicked() {
                    ui.close();
                    self.clean_up(CleanUp::Frames);
                }
                if ui.add_enabled(has_model, egui::Button::new("Удалить пустые рамки")).clicked() {
                    ui.close();
                    self.clean_up(CleanUp::EmptyFrames);
                }
                if ui.add_enabled(has_model, egui::Button::new("Удалить неиспользуемые текстуры")).clicked() {
                    ui.close();
                    self.clean_up(CleanUp::UnusedTextures);
                }
            });
            ui.menu_button("Скелет", |ui| {
                if ui
                    .add_enabled(has_model, egui::Button::new("Тела по выбранным костям…"))
                    .on_hover_text("По телу на каждую выбранную кость; цепочкой с соединениями — для волос, юбок и хвостов")
                    .clicked()
                {
                    ui.close();
                    self.skeleton.bodies_open = true;
                }
                if ui
                    .add_enabled(has_model, egui::Button::new("IK к выбранной кости…"))
                    .on_hover_text("Новая кость IK, которая тянет к себе выбранную кость, сгибая кости выше неё")
                    .clicked()
                {
                    ui.close();
                    self.skeleton.ik_open = true;
                }
            });
            ui.menu_button("Поза", |ui| {
                let posing = self.is_posing();
                let toggle = if posing { "Выйти из режима позы" } else { "Режим позы" };
                let hint = "Кости двигают и вращают манипулятором на вкладке «Кости», работают физика и ползунки морфов; сама модель при этом не меняется";
                if ui.add_enabled(has_model, egui::Button::new(toggle)).on_hover_text(hint).clicked() {
                    ui.close();
                    if posing { self.clear_motion() } else { self.enter_pose() }
                }
                if ui.add_enabled(has_model, egui::Button::new("Открыть позу VPD…")).clicked() {
                    ui.close();
                    self.open_pose_dialog();
                }
                if ui.add_enabled(posing, egui::Button::new("Сохранить позу VPD…")).clicked() {
                    ui.close();
                    self.save_pose_dialog();
                }
                ui.separator();
                if ui.add_enabled(posing, egui::Button::new("Сбросить позу")).clicked() {
                    ui.close();
                    self.reset_pose(true);
                }
                if ui
                    .add_enabled(posing, egui::Button::new("Записать позу в модель"))
                    .on_hover_text("Вершины, кости, тела и соединения остаются там, где они сейчас показаны; это становится исходным положением модели")
                    .clicked()
                {
                    ui.close();
                    self.bake_pose();
                }
            });
            ui.menu_button("Пакетно", |ui| {
                if ui
                    .add_enabled(has_model, egui::Button::new("Имена…"))
                    .on_hover_text("Имена целого списка: правка текстом, замена, перевод")
                    .clicked()
                {
                    ui.close();
                    self.open_names();
                }
                let clean = egui::Button::new("Авточистка");
                if ui
                    .add_enabled(has_model, clean)
                    .on_hover_text("Убрать мусор, удаление которого ничего не меняет: тела-дубли, бесполезные соединения, вершины без граней, лишние записи в рамках")
                    .clicked()
                {
                    ui.close();
                    self.auto_clean();
                }
                ui.separator();
                for (what, title, hint) in Batch::ALL {
                    if ui.add_enabled(has_model, egui::Button::new(title)).on_hover_text(hint).clicked() {
                        ui.close();
                        self.run_batch(what);
                    }
                }
            });
            ui.menu_button("Вид", |ui| {
                ui.checkbox(&mut self.show_grid, "Сетка");
                ui.checkbox(&mut self.show_bones, "Кости");
                ui.checkbox(&mut self.show_bodies, "Тела");
                ui.checkbox(&mut self.show_joints, "Соединения");
                ui.checkbox(&mut self.show_edges, "Контур");
                ui.separator();
                if ui.button("Показать модель целиком   F").clicked() {
                    self.frame_model = true;
                    ui.close();
                }
                if ui.button("Вид спереди").clicked() {
                    (self.camera.yaw, self.camera.pitch) = (0.0, 0.0);
                    ui.close();
                }
            });
        });
    }

    fn status(&mut self, ui: &mut egui::Ui) {
        const NOTICE_TIME: Duration = Duration::from_secs(4);
        if self.notice.as_ref().is_some_and(|(_, at)| at.elapsed() > NOTICE_TIME) {
            self.notice = None;
        }
        ui.horizontal(|ui| {
            if let Some(loading) = &self.loading {
                ui.spinner();
                ui.label(format!("Загрузка {}…", file_name(&loading.path)));
            } else if let Some(error) = &self.error {
                ui.colored_label(ERROR_COLOR, error);
            } else if let Some((notice, at)) = &self.notice {
                ui.label(notice);
                ui.ctx().request_repaint_after(NOTICE_TIME.saturating_sub(at.elapsed()));
            } else if let Some(model) = &self.model {
                let p = model.doc.pmx();
                ui.label(format!(
                    "Вершин {} · треугольников {} · материалов {} · костей {} · морфов {}",
                    p.vertices.len(),
                    p.triangle_count(),
                    p.materials.len(),
                    p.bones.len(),
                    p.morphs.len()
                ));
                if model.fresh && model.doc.path().is_none() {
                    ui.weak("новая модель: при сохранении спросит имя файла");
                } else if model.from_pmd && model.doc.path().is_none() {
                    ui.weak("открыта из PMD: сохранится новым файлом PMX");
                } else if model.doc.is_dirty() {
                    ui.colored_label(WARNING_COLOR, "есть несохранённые изменения");
                } else {
                    ui.weak(format!("загружено за {:.2} с", model.load_time.as_secs_f32()));
                }
            } else {
                ui.weak("Модель не открыта");
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let hint = if self.tab == Tab::Vertices && self.vertex_tools.brush {
                    "ЛКМ — кисть весов · ПКМ — вращение · СКМ — сдвиг · колесо — масштаб"
                } else if self.tab == Tab::Faces {
                    "ЛКМ: щелчок — грань, рамка — вершины · ПКМ — вращение · СКМ — сдвиг · колесо — масштаб"
                } else if self.picks_vertices() {
                    "ЛКМ — выбор вершин · ПКМ — вращение · СКМ — сдвиг · колесо — масштаб"
                } else if gizmo::has_gizmo(self.tab) {
                    "Щелчок — выбор, с Ctrl — ещё один · Ctrl+рамка — выбор рамкой · ЛКМ или ПКМ — вращение · СКМ или Shift — сдвиг"
                } else {
                    "ЛКМ или ПКМ — вращение · СКМ или Shift — сдвиг · колесо — масштаб"
                };
                ui.weak(hint);
            });
        });
    }

    fn side_panel(&mut self, ui: &mut egui::Ui) {
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            for (tab, title) in Tab::ALL {
                let problems =
                    self.model.as_ref().map_or(0, |m| m.issues.iter().filter(|i| i.severity > Severity::Info).count() + m.notes().count());
                let title = if tab == Tab::Check && problems > 0 { format!("{title} ({problems})") } else { title.to_owned() };
                if ui.selectable_label(self.tab == tab, title).clicked() && self.tab != tab {
                    self.tab = tab;
                    self.filter.clear();
                }
            }
        });
        ui.separator();

        let Some(model) = &mut self.model else {
            ui.weak("Откройте модель через меню «Файл» или перетащите файл .pmx в окно.");
            return;
        };
        // Кнопки над списком: добавить, скопировать, удалить, переставить.
        let mut action = None;
        if let Some(list) = self.tab.list() {
            action = panels::toolbar(ui, list, model.selection.get(list), list.len(model.doc.pmx())).map(|a| (list, a));
        }
        // Какие строки оставил поиск, знает только сам список: выбрать их все — его дело.
        let select_all = std::mem::take(&mut self.select_all);
        let reveal = std::mem::take(&mut self.reveal);
        let pmx = model.doc.pmx();
        let bone = |i: i32| usize::try_from(i).ok().and_then(|i| pmx.bones.get(i)).map_or("—", |b| b.name.as_str());
        let body = |i: i32| usize::try_from(i).ok().and_then(|i| pmx.rigid_bodies.get(i)).map_or("—", |b| b.name.as_str());
        match self.tab {
            Tab::Info => panels::info_tab(ui, model),
            Tab::Materials => panels::materials_tab(ui, model, &mut self.filter, select_all),
            Tab::Check => panels::check_tab(ui, model),
            Tab::Vertices => {
                if let Some(message) = vertices::panel(ui, model, &mut self.vertex_tools) {
                    self.notice = Some((message, Instant::now()));
                }
            }
            Tab::Faces => {
                if let Some(message) = faces::panel(ui, model) {
                    self.notice = Some((message, Instant::now()));
                }
            }
            Tab::Textures => {
                let usage = ops::texture_usage(pmx);
                let names: Vec<(&str, String)> = pmx.textures.iter().zip(&usage).map(|(t, n)| (t.as_str(), format!("×{n}"))).collect();
                panels::name_list(ui, &mut self.filter, &names, &mut model.selection.texture, reveal, select_all);
            }
            Tab::Bones => {
                let names: Vec<(&str, String)> = pmx.bones.iter().map(|b| (b.name.as_str(), b.name_en.clone())).collect();
                panels::name_list(ui, &mut self.filter, &names, &mut model.selection.bone, reveal, select_all);
            }
            Tab::Morphs => {
                let names: Vec<(&str, String)> =
                    pmx.morphs.iter().map(|m| (m.name.as_str(), format!("{}, {}", m.offsets.kind_name(), m.offsets.len()))).collect();
                panels::name_list(ui, &mut self.filter, &names, &mut model.selection.morph, reveal, select_all);
            }
            Tab::Frames => {
                let names: Vec<(&str, String)> = pmx
                    .display_frames
                    .iter()
                    .map(|f| (f.name.as_str(), format!("{}{}", if f.special { "системная · " } else { "" }, f.items.len())))
                    .collect();
                panels::name_list(ui, &mut self.filter, &names, &mut model.selection.frame, reveal, select_all);
            }
            Tab::Bodies => {
                let names: Vec<(&str, String)> = pmx.rigid_bodies.iter().map(|b| (b.name.as_str(), bone(b.bone).to_owned())).collect();
                panels::name_list(ui, &mut self.filter, &names, &mut model.selection.body, reveal, select_all);
            }
            Tab::Joints => {
                let names: Vec<(&str, String)> =
                    pmx.joints.iter().map(|j| (j.name.as_str(), format!("{} ↔ {}", body(j.body_a), body(j.body_b)))).collect();
                panels::name_list(ui, &mut self.filter, &names, &mut model.selection.joint, reveal, select_all);
            }
        }
        if let Some((list, action)) = action {
            self.list_action(list, action);
        }
    }

    /// Выполнить действие кнопки над списком.
    fn list_action(&mut self, list: List, action: ListAction) {
        let Some(model) = &mut self.model else { return };
        let (one, several) = match list {
            List::Textures => ("текстуру", "текстуры"),
            List::Materials => ("материал", "материалы"),
            List::Bones => ("кость", "кости"),
            List::Morphs => ("морф", "морфы"),
            List::Frames => ("рамку", "рамки"),
            List::Bodies => ("тело", "тела"),
            List::Joints => ("соединение", "соединения"),
        };
        let selected = model.selection.get(list).primary();
        let chosen = model.selection.get(list).all();
        let what = if chosen.len() > 1 { several } else { one };
        let len = list.len(model.doc.pmx());
        let sections = list.sections();
        match action {
            ListAction::Add => {
                // Новый объект встаёт сразу после главного из выбранных, а без выбора — в конец.
                let at = selected.map_or(len, |i| i + 1);
                if let Some(new) = model.doc.edit(&format!("Добавить {one}"), sections, |p| ops::add(p, list, at, selected)) {
                    model.selection.of(list).set(Some(new));
                }
            }
            _ if chosen.is_empty() => {}
            ListAction::Duplicate => {
                let copies = model.doc.edit(&format!("Копировать {what}"), sections, |p| ops::duplicate_many(p, list, &chosen));
                if !copies.is_empty() {
                    model.selection.of(list).set_many(copies, None);
                }
            }
            ListAction::Remove => {
                let (map, removal) = model.doc.edit(&format!("Удалить {what}"), sections, |p| ops::remove(p, list, &chosen));
                if list == List::Materials {
                    map.apply(&mut model.hidden);
                }
                // Ползунки предпросмотра переезжают вместе со своими морфами.
                if list == List::Morphs {
                    map.apply(&mut model.morph_weights);
                }
                // Выбор встаёт на место первого удалённого: удалять подряд можно, не трогая мышь.
                let left = list.len(model.doc.pmx());
                model.selection.of(list).set((left > 0).then(|| chosen[0].min(left - 1)));
                // О побочных последствиях удаления человек должен узнать сразу.
                let mut also = Vec::new();
                if removal.triangles > 0 {
                    also.push(format!("треугольников: {}", removal.triangles));
                }
                if removal.vertices > 0 {
                    also.push(format!("вершин: {}", removal.vertices));
                }
                if removal.joints > 0 {
                    also.push(format!("соединений, оставшихся без тела: {}", removal.joints));
                }
                if !also.is_empty() {
                    self.notice = Some((format!("Заодно удалено {}", also.join(", ")), Instant::now()));
                }
            }
            ListAction::Up | ListAction::Down => {
                let up = action == ListAction::Up;
                let Some(map) =
                    model.doc.edit(&format!("Переместить {what}"), sections, |p| ops::move_many(p, list, &chosen, up))
                else {
                    return;
                };
                if list == List::Materials {
                    map.apply(&mut model.hidden);
                }
                // Ползунки предпросмотра переезжают вместе со своими морфами.
                if list == List::Morphs {
                    map.apply(&mut model.morph_weights);
                }
                model.selection.of(list).remap(&map);
            }
        }
    }

    /// Создать пустую модель вместо открытой. На диске её нет, пока её не сохранят.
    pub fn new_model(&mut self) {
        let pmx = merge::blank();
        let started = Instant::now();
        let prepared = pmx_render::prepare(&pmx, Path::new("."), &self.prepare_options());
        let issues = pmx::check(&pmx);
        self.loading = None;
        self.error = None;
        self.install(Loaded {
            path: PathBuf::from("Новая модель.pmx"),
            pmx,
            prepared,
            read_warnings: Vec::new(),
            from_pmd: false,
            fresh: true,
            issues,
            elapsed: started.elapsed(),
        });
    }

    /// Прочитать вторую модель и показать окно её добавления в открытую.
    pub fn request_append(&mut self, path: PathBuf) {
        if self.model.is_none() {
            return;
        }
        match self.append.stage(&path) {
            Ok(()) => self.error = None,
            Err(problem) => self.error = Some(problem),
        }
    }

    /// Убрать из модели мусор, удаление которого не меняет её вида и поведения, и показать отчёт.
    pub fn auto_clean(&mut self) {
        let Some(model) = &mut self.model else { return };
        let report = model.doc.edit("Авточистка", Sections::ALL, cleanup::auto);
        self.clean_report = Some(report.lines());
    }

    /// Окно с отчётом об авточистке.
    fn clean_window(&mut self, ctx: &egui::Context) {
        let Some(lines) = &self.clean_report else { return };
        let (mut open, mut close, mut revert) = (true, false, false);
        egui::Window::new("Авточистка").open(&mut open).collapsible(false).resizable(false).default_pos(egui::pos2(380.0, 70.0)).show(
            ctx,
            |ui| {
                if lines.is_empty() {
                    ui.label("Чистить нечего: такого мусора в модели нет.");
                } else {
                    for line in lines {
                        ui.label(line.as_str());
                    }
                }
                ui.add_space(4.0);
                ui.weak(
                "Убирается только то, что не меняет ни вида модели, ни её поведения в MMD. Пустые рамки-разделители, одноимённые кости, \
                 схожие материалы и грани-двойники не трогаются: для них есть отдельные команды в меню «Пакетно».",
            );
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    close = ui.button("Хорошо").clicked();
                    if !lines.is_empty() && ui.button("Отменить чистку").clicked() {
                        revert = true;
                    }
                });
            },
        );
        if revert {
            self.undo();
        }
        if close || revert || !open {
            self.clean_report = None;
        }
    }

    /// Выполнить пакетную правку всей модели и сообщить, что сделано.
    pub fn run_batch(&mut self, what: Batch) {
        let Some(model) = &mut self.model else { return };
        self.notice = Some((batch::run(model, what), Instant::now()));
    }

    /// Открыть окно правки имён.
    pub fn open_names(&mut self) {
        self.names.open = true;
    }

    /// Дополнить словарь имён из файла «японское, английское».
    pub fn load_name_dictionary(&mut self, path: &Path) -> Result<usize, String> {
        self.names.load_dictionary(path)
    }

    /// Команды чистки из меню «Правка».
    fn clean_up(&mut self, what: CleanUp) {
        let Some(model) = &mut self.model else { return };
        let message = match what {
            CleanUp::Frames => format!("Рамки: {}", model.doc.edit("Чистка рамок", Sections::FRAMES, frames::clean)),
            CleanUp::EmptyFrames => {
                format!("Удалено пустых рамок: {}", model.doc.edit("Удалить пустые рамки", Sections::FRAMES, frames::remove_empty))
            }
            CleanUp::UnusedTextures => {
                let removed = model.doc.edit("Удалить неиспользуемые текстуры", List::Textures.sections(), ops::remove_unused_textures);
                format!("Удалено неиспользуемых текстур: {removed}")
            }
        };
        self.notice = Some((message, Instant::now()));
    }

    /// Правая панель со свойствами выбранного объекта. Показывается, только
    /// когда на текущей вкладке что-то выбрано.
    fn properties_panel(&mut self, ui: &mut egui::Ui) {
        let Some(model) = &mut self.model else { return };
        let (title, list) = match self.tab {
            Tab::Materials => ("Материал", List::Materials),
            Tab::Bones => ("Кость", List::Bones),
            Tab::Morphs => ("Морф", List::Morphs),
            Tab::Bodies => ("Тело", List::Bodies),
            Tab::Joints => ("Соединение", List::Joints),
            Tab::Textures => ("Текстура", List::Textures),
            Tab::Frames => ("Рамка", List::Frames),
            Tab::Info | Tab::Vertices | Tab::Faces | Tab::Check => return,
        };
        let Some(index) = model.selection.get(list).primary() else { return };
        let others = model.selection.get(list).others();
        // Объект до правки: по нему видно, какие свойства изменили, чтобы поменять их и у остальных выбранных.
        let before = (!others.is_empty()).then(|| spread::before(model.doc.pmx(), list, index)).flatten();
        let revision = model.doc.revision();
        let tab = self.tab;
        let mut notice = None;
        egui::Panel::right("свойства").resizable(true).default_size(360.0).min_size(300.0).show(ui, |ui| {
            ui.add_space(4.0);
            ui.strong(format!("{title} №{index}"));
            if before.is_some() {
                ui.weak(format!(
                    "Выбрано {}: изменённое свойство меняется у всех выбранных. Имена и состав у каждого свои.",
                    others.len() + 1
                ));
            }
            ui.separator();
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                // У каждого объекта свои идентификаторы полей: иначе положение
                // курсора и выделение в поле «Имя» переезжали бы с одного
                // объекта на другой при смене выбора.
                ui.push_id((title, index), |ui| match tab {
                    Tab::Materials => props::material(ui, &mut model.doc, index),
                    Tab::Bones => props::bone(ui, &mut model.doc, index),
                    Tab::Morphs => notice = morphs::panel(ui, model, index),
                    Tab::Bodies => props::body(ui, &mut model.doc, index),
                    Tab::Joints => props::joint(ui, &mut model.doc, index),
                    Tab::Textures => props::texture(ui, &mut model.doc, index),
                    Tab::Frames => props::frame(ui, &mut model.doc, index),
                    Tab::Info | Tab::Vertices | Tab::Faces | Tab::Check => {}
                });
            });
        });
        if let Some(before) = before
            && model.doc.revision() != revision
        {
            model.doc.amend("Изменить выбранные", before.sections(), |p| spread::spread(p, &before, index, &others));
        }
        if let Some(message) = notice {
            self.notice = Some((message, Instant::now()));
        }
    }

    fn viewport_ui(&mut self, ui: &mut egui::Ui) {
        let rect = ui.available_rect_before_wrap();
        let response = ui.allocate_rect(rect, egui::Sense::click_and_drag());
        let scale = ui.pixels_per_point();
        let (width, height) = ((rect.width() * scale).round().max(1.0) as u32, (rect.height() * scale).round().max(1.0) as u32);

        self.view_rect = rect;
        let view = PickView::new(&self.camera, rect.width(), rect.height());
        let primary = egui::PointerButton::Primary;

        // Манипулятор забирает левую кнопку, когда её нажали на рукоятке.
        let with_gizmo = (gizmo::has_gizmo(self.tab) || self.morph_editing().is_some()) && self.model.is_some();
        let posed = self.playback.is_some();
        // С кистью весов левая кнопка красит: манипулятор ей мешал бы.
        let brushing = self.tab == Tab::Vertices && self.vertex_tools.brush;
        // В режиме позы манипулятор стоит на показанной кости и меняет позу, а не модель.
        let pose_origin = self.pose_origin();
        let mut busy = false;
        if let Some(origin) = pose_origin {
            let (taken, dragged) = self.gizmo.interact_free(ui, &response, rect, &view, origin);
            busy = taken;
            if let Some((serial, transform)) = dragged {
                self.apply_pose_drag(serial, transform);
            }
        } else {
            match &mut self.model {
                Some(model) if with_gizmo && !posed && !brushing => busy = self.gizmo.interact(ui, &response, rect, &view, self.tab, model),
                _ => self.gizmo.release(),
            }
        }

        // Рамка с Ctrl выбирает кости, тела и соединения; без Ctrl левая кнопка вращает камеру.
        let boxing = !busy && self.box_objects(ui, &response, rect, &view);

        // Управление камерой.
        let (shift, ctrl) = ui.input(|i| (i.modifiers.shift, i.modifiers.command));
        let delta = response.drag_delta() * scale;
        // На вкладке вершин левая кнопка выбирает вершины, камера остаётся на правой и средней.
        let selecting = self.picks_vertices();
        let rotating =
            (!selecting && !busy && !boxing && response.dragged_by(primary)) || response.dragged_by(egui::PointerButton::Secondary);
        if response.dragged_by(egui::PointerButton::Middle) || (rotating && shift) {
            self.camera.pan(delta.x, delta.y, height as f32);
        } else if rotating {
            self.camera.orbit(delta.x, delta.y);
        }
        if response.hovered() {
            let (scroll, pinch) = ui.input(|i| (i.smooth_scroll_delta().y, i.zoom_delta()));
            if scroll != 0.0 {
                self.camera.zoom(scroll / 40.0);
            }
            if pinch != 1.0 {
                self.camera.distance /= pinch;
            }
        }
        if response.double_clicked() && !selecting {
            self.frame_model = true;
        }
        if selecting && !busy && brushing {
            self.brush_in_view(ui, &response, rect);
        } else if selecting && !busy {
            self.select_in_view(ui, &response, rect);
        } else if !boxing {
            self.selection_rect = None;
            self.vertex_tools.drag_start = None;
        }
        // Нажатие и отпускание на одном месте — щелчок, даже если кнопку держали
        // так долго, что это уже считается перетаскиванием.
        if response.drag_started_by(primary) {
            self.pressed_at = ui.input(|i| i.pointer.press_origin());
        }
        let released = ui.input(|i| i.pointer.interact_pos());
        let held_still =
            response.drag_stopped_by(primary) && matches!((self.pressed_at, released), (Some(from), Some(to)) if from.distance(to) < 3.0);
        if !selecting
            && !busy
            && !boxing
            && (response.clicked_by(primary) || held_still)
            && let Some(at) = released
        {
            self.pick_object(&view, pmx_render::glam::Vec2::new(at.x - rect.min.x, at.y - rect.min.y), ctrl);
            ui.ctx().request_repaint();
        }
        if self.frame_model
            && let Some(model) = &self.model
        {
            let (min, max) = model.gpu.bounds;
            self.camera.frame(min, max, width as f32 / height as f32);
            self.frame_model = false;
        }

        // Цель отрисовки пересоздаётся при изменении размера вида.
        let device = &self.gpu.device;
        let fits = self.viewport.as_ref().is_some_and(|v| v.target.width == width && v.target.height == height);
        if !fits {
            let target = RenderTarget::new(device, width, height);
            let mut egui_renderer = self.gpu.renderer.write();
            let texture = match self.viewport.take() {
                Some(old) => {
                    egui_renderer.update_egui_texture_from_wgpu_texture(device, &target.color_view, wgpu::FilterMode::Linear, old.texture);
                    old.texture
                }
                None => egui_renderer.register_native_texture(device, &target.color_view, wgpu::FilterMode::Linear),
            };
            self.viewport = Some(Viewport { target, texture });
        }
        let Some(viewport) = &self.viewport else { return };

        let hidden: &[bool] = self.model.as_ref().map_or(&[], |m| &m.hidden);
        let settings = FrameSettings {
            show_grid: self.show_grid,
            // На вкладке костей, тел или соединений они видны и без галочки в меню.
            show_bones: self.show_bones || self.tab == Tab::Bones,
            show_points: self.picks_vertices(),
            show_bodies: self.show_bodies || self.tab == Tab::Bodies,
            show_joints: self.show_joints || self.tab == Tab::Joints,
            show_edges: self.show_edges,
            hidden_materials: hidden,
            ..Default::default()
        };
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("3D-вид") });
        self.renderer.render(&self.gpu.queue, &mut encoder, &viewport.target, &self.camera, self.model.as_ref().map(|m| &m.gpu), &settings);
        self.gpu.queue.submit([encoder.finish()]);

        let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
        ui.painter().image(viewport.texture, rect, uv, Color32::WHITE);
        if let Some(frame) = self.selection_rect {
            let painter = ui.painter().with_clip_rect(rect);
            painter.rect_filled(frame, 0.0, Color32::from_rgba_unmultiplied(255, 160, 40, 30));
            painter.rect_stroke(frame, 0.0, egui::Stroke::new(1.0, Color32::from_rgb(255, 160, 40)), egui::StrokeKind::Inside);
        }

        // Круг кисти весов под указателем.
        if brushing && let Some(at) = ui.input(|i| i.pointer.latest_pos()).filter(|at| rect.contains(*at)) {
            let stroke = egui::Stroke::new(1.5, Color32::from_rgb(255, 160, 40));
            ui.painter().with_clip_rect(rect).circle_stroke(at, self.vertex_tools.brush_radius, stroke);
        }

        if with_gizmo {
            let posing = self.is_posing() && self.tab == Tab::Bones;
            if let Some(origin) = pose_origin {
                self.gizmo.paint_free(&ui.painter().with_clip_rect(rect), rect, &view, origin);
            } else if let Some(model) = self.model.as_ref().filter(|_| !posed && !brushing) {
                self.gizmo.paint(&ui.painter().with_clip_rect(rect), rect, &view, self.tab, model);
            }
            // С кистью весов манипулятора нет, и его кнопки только сбивали бы с толку.
            if !brushing {
                self.gizmo.toolbar(ui, rect, self.tab, posed && !posing, posing);
            }
        }

        if self.model.is_none() && self.loading.is_none() {
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "Перетащите сюда файл .pmx\nили выберите «Файл → Открыть»",
                egui::FontId::proportional(18.0),
                Color32::from_gray(170),
            );
        }
        if self.model.is_some() {
            self.frames_with_model += 1;
        }
    }

    /// Вопрос о несохранённых изменениях перед открытием другой модели или выходом.
    fn unsaved_dialog(&mut self, ctx: &egui::Context) {
        if self.pending.is_none() {
            return;
        }
        let name = self.model.as_ref().map(OpenModel::display_name).unwrap_or_default();
        #[derive(PartialEq)]
        enum Answer {
            Save,
            Discard,
            Cancel,
        }
        let mut answer = None;
        let modal = egui::Modal::new(egui::Id::unique("несохранённые изменения")).show(ctx, |ui| {
            ui.set_width(380.0);
            ui.heading("Сохранить изменения?");
            ui.add_space(6.0);
            ui.label(format!("В модели «{name}» есть несохранённые изменения."));
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if ui.button("Сохранить").clicked() {
                    answer = Some(Answer::Save);
                }
                if ui.button("Не сохранять").clicked() {
                    answer = Some(Answer::Discard);
                }
                if ui.button("Отмена").clicked() {
                    answer = Some(Answer::Cancel);
                }
            });
        });
        if modal.should_close() && answer.is_none() {
            answer = Some(Answer::Cancel);
        }
        let Some(answer) = answer else { return };
        let Some(action) = self.pending.take() else { return };
        // Если сохранить не удалось, действие отменяется: терять правки нельзя.
        if answer == Answer::Discard || (answer == Answer::Save && self.save()) {
            self.perform(action, ctx);
        }
    }

    /// Служебный режим: снять окно после того, как модель показана, и выйти.
    fn screenshot_step(&mut self, ctx: &egui::Context) {
        if self.screenshot.is_none() {
            return;
        }
        if let Some(error) = &self.error {
            eprintln!("{error}");
            std::process::exit(1);
        }
        if self.frames_with_model < 3 {
            ctx.request_repaint();
            return;
        }
        let Some(path) = self.screenshot.take() else { return };
        let closer = ctx.clone();
        self.close_allowed = true;
        ctx.request_screenshot(move |image| {
            let [width, height] = image.resolution();
            let result = image::save_buffer(&path, image.as_raw(), width as u32, height as u32, image::ColorType::Rgba8);
            if let Err(e) = result {
                eprintln!("не удалось сохранить снимок: {e}");
            }
            closer.send_viewport_cmd(egui::ViewportCommand::Close);
        });
        ctx.request_repaint();
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.poll_loading();

        // Закрытие окна с несохранёнными изменениями сначала задаёт вопрос.
        if ctx.input(|i| i.viewport().close_requested()) && !self.close_allowed && self.is_dirty() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.pending = Some(Pending::Close);
        }
        let dropped = ctx.input(|i| i.raw.dropped_files.first().map(|f| f.path().to_owned()));
        if let Some(path) = dropped {
            // Движение, брошенное в окно, проигрывается на открытой модели; всё остальное открывается как модель.
            if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("vmd")) {
                self.load_motion(path);
            } else {
                self.request(Pending::Open(path), &ctx);
            }
        }
        if self.pending.is_none() {
            self.shortcuts(&ctx);
        }
        // Отмена и повтор могли изменить длину списков: панели не должны
        // увидеть номера, которых больше нет.
        if let Some(model) = &mut self.model {
            model.reconcile();
        }

        egui::Panel::top("меню").show(ui, |ui| self.menu(ui));
        egui::Panel::bottom("состояние").show(ui, |ui| self.status(ui));
        if self.playback.is_some() {
            egui::Panel::bottom("воспроизведение").show(ui, |ui| self.playback_bar(ui));
        }
        egui::Panel::left("списки").resizable(true).default_size(340.0).min_size(240.0).show(ui, |ui| self.side_panel(ui));
        self.properties_panel(ui);

        // Правки этого кадра попадают в 3D-вид в этом же кадре.
        self.sync_model(&ctx);
        // Поза накладывается после синхронизации: та возвращает буферы в исходную позу.
        self.update_playback(&ctx);
        self.update_preview();
        self.update_points();
        self.update_title(&ctx);
        egui::CentralPanel::no_frame().show(ui, |ui| self.viewport_ui(ui));

        self.motion_window(&ctx);
        if let Some(model) = &mut self.model
            && let Some(message) = batch::names_window(&ctx, model, &mut self.names)
        {
            self.notice = Some((message, Instant::now()));
        }
        self.clean_window(&ctx);
        if let Some(model) = &mut self.model
            && let Some(message) = append::window(&ctx, model, &mut self.append)
        {
            self.notice = Some((message, Instant::now()));
        }
        if let Some(model) = &mut self.model
            && let Some(message) = skeleton::windows(&ctx, model, &mut self.skeleton)
        {
            self.notice = Some((message, Instant::now()));
        }
        self.unsaved_dialog(&ctx);
        self.screenshot_step(&ctx);
    }
}
