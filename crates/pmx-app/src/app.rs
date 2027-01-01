mod anchors;
mod asks;
pub(crate) mod bridge;
mod build;
mod classic;
mod commands;
mod customize;
mod dialogs;
mod dock;
mod effects;
mod files;
mod form;
mod guests;
mod hand;
mod handle;
mod legacy;
mod links;
mod menus;
mod message;
mod mmd;
mod modern;
mod old_menu;
mod old_view;
mod playback;
mod player;
mod pose;
mod pose_history;
mod report;
mod screen;
mod sculpt;
mod second;
mod select;
mod stage;
mod timeline;
mod updates;
mod vdt;
mod view;
mod vme;
mod windows;

pub(crate) use form::kinds::ik_limits;

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32};
use eframe::{egui_wgpu, wgpu};
use mmd_format::ModelFormat;
use mmd_format::pmx::{self, Issue, MorphOffsets, Pmx, Severity};
use mmd_format::vmd::{self, MotionMatch, Vmd};
use mmd_format::vpd::{Vpd, VpdBone};
use pmx_anim::{BoneSample, BoneShift, Deformed, Inputs, Motion, Pose, Rig, motion_name};
use pmx_doc::ops::{self, List, mesh};
use pmx_doc::transform::{self, Transform};
use pmx_doc::{Document, Sections, cleanup, csv, frames, merge, spread};
use pmx_physics::World;
use pmx_physics::soft::SoftWorld;
use pmx_render::bones::{self, BoneHandle, BoneView};
use pmx_render::gizmo::Mode;
use pmx_render::glam::{Quat, Vec3};
use pmx_render::pick::{self, PickView};
use pmx_render::{
    Camera, FrameSettings, LineVertex, MaterialDesc, MeshVertex, ModelGpu, PointInstance, PrepareOptions, RenderTarget, Renderer, Shading,
    describe_materials, shapes,
};

use crate::append::{self, AppendTools};
use crate::batch::{self, Batch, NameTools};
use crate::faces;
use crate::gizmo::{self, GizmoTools};
use crate::loader::{self, Loaded, Loading, Outcome};
use crate::panels::ListAction;
use crate::selection::Selection;
use crate::settings::Settings;
use crate::skeleton::{self, SkeletonTools};
use crate::thumbs::Thumbs;
use crate::uv_editor::{self, UvTools};
use crate::vertices::{self, BrushMode, SelectMode, VertexTools};
use crate::{Launch, morphs, panels, props};

use commands::{Knife, Question};
use customize::{Customize, KeyMap};
use dialogs::Dialogs;
pub use effects::FxInfo;
use select::ViewTools;
pub use select::{Build, SelectTool};
pub(crate) use view::heat_color;
pub use windows::version_line;
use windows::{FigureTools, Palette, PluginTools, Windows};

pub const APP_NAME: &str = "Sabi";
pub(crate) const ERROR_COLOR: Color32 = Color32::from_rgb(240, 100, 90);
/// Показать модель в позе: вершины и цвета материалов. Кости каждый кадр ставит `update_bones`.
fn show_pose(renderer: &Renderer, gpu: &egui_wgpu::RenderState, target: &mut ModelGpu, pmx: &Pmx, pose: &Pose, posed: &[Deformed]) {
    renderer.write_vertices(&gpu.queue, target, &posed_vertices(pmx, posed));
    renderer.write_material_colors(&gpu.queue, target, &posed_materials(pmx, pose));
}

fn posed_vertices(pmx: &Pmx, posed: &[Deformed]) -> Vec<MeshVertex> {
    let vertex = |(d, v): (&Deformed, &mmd_format::pmx::Vertex)| MeshVertex {
        position: d.position,
        normal: d.normal,
        uv: d.uv,
        uv1: d.uv1,
        edge_scale: v.edge_scale,
    };
    posed.iter().zip(&pmx.vertices).map(vertex).collect()
}

fn posed_materials(pmx: &Pmx, pose: &Pose) -> Vec<MaterialDesc> {
    // Материальные морфы меняют цвета; описание материалов строится по модели с уже изменёнными цветами.
    let mut tinted = describe_materials(pmx);
    for (desc, (material, tints)) in tinted.iter_mut().zip(pmx_anim::morphed_materials_strictly(pmx, pose)) {
        desc.diffuse = material.diffuse;
        desc.specular = material.specular;
        desc.specular_power = material.specular_power;
        desc.ambient = material.ambient;
        desc.edge_color = material.edge_color;
        desc.edge_size = material.edge_size;
        let ([a, b], [c, d], [e, f]) = (tints.texture, tints.sphere, tints.toon);
        desc.tints = [a, b, c, d, e, f];
    }
    tinted
}

pub(crate) const WARNING_COLOR: Color32 = Color32::from_rgb(235, 185, 80);

pub(crate) fn file_name(path: &Path) -> String {
    path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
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
    SoftBodies,
    Check,
}

impl Tab {
    const ALL: [(Tab, &'static str); 12] = [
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
        (Tab::SoftBodies, "Мягкие тела"),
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
            Tab::SoftBodies => List::SoftBodies,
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
            "soft" => Tab::SoftBodies,
            "check" => Tab::Check,
            _ => return None,
        })
    }
}

/// Подсказка галочки «Пол».
const FLOOR_HINT: &str = "Пол в плоскости Y = 0: тела, отданные физике, ложатся на него, а не падают без конца.";

/// Тела и соединения там, куда их привели кости и физика: это рисуется в
/// 3D-виде и в этом ищут щелчком, пока показана поза. Без мира физики тело
/// стоит на своей кости. В окнах прежнего вида (`staged`) тело без кости стоит на
/// первой, а соединение без первого тела — на месте.
fn posed_physics(model: &Pmx, pose: &Pose, world: Option<&World>, staged: bool) -> Pmx {
    use pmx_doc::transform::{euler_matrix, matrix_euler};
    use pmx_render::glam::{Mat3, Mat4};
    let matrix =
        |position: [f32; 3], rotation: [f32; 3]| Mat4::from_rotation_translation(Quat::from_mat3(&euler_matrix(rotation)), position.into());
    let skin = |bone: i32| {
        let own = usize::try_from(bone).ok().and_then(|b| pose.skin.get(b));
        own.or(pose.skin.first().filter(|_| staged)).copied().unwrap_or(Mat4::IDENTITY)
    };
    let mut view = Pmx { rigid_bodies: model.rigid_bodies.clone(), joints: model.joints.clone(), ..Pmx::default() };
    // На сколько каждое тело ушло со своего исходного места.
    let mut moves: Vec<Option<Mat4>> = Vec::with_capacity(view.rigid_bodies.len());
    for (index, body) in view.rigid_bodies.iter_mut().enumerate() {
        let rest = matrix(body.position, body.rotation);
        let now = world.and_then(|w| w.body(index)).unwrap_or_else(|| skin(body.bone) * rest);
        if !rest.is_finite() || !now.is_finite() {
            moves.push(None);
            continue;
        }
        body.position = now.w_axis.truncate().into();
        body.rotation = matrix_euler(Mat3::from_mat4(now));
        moves.push(Some(now * rest.inverse()));
    }
    // Соединение едет за своим первым телом, а если его нет — за вторым.
    for joint in &mut view.joints {
        let bodies = [joint.body_a, if staged { joint.body_a } else { joint.body_b }];
        let moved = bodies.into_iter().find_map(|b| usize::try_from(b).ok().and_then(|i| moves.get(i)).copied().flatten());
        let Some(now) = moved.map(|moved| moved * matrix(joint.position, joint.rotation)).filter(Mat4::is_finite) else { continue };
        joint.position = now.w_axis.truncate().into();
        joint.rotation = matrix_euler(Mat3::from_mat4(now));
    }
    view
}

/// Тела и соединения в том виде, в каком они сейчас показаны: в позе, если она есть.
fn shown_physics<'a>(model: &'a Pmx, playback: Option<&'a Playback>) -> (&'a [pmx::RigidBody], &'a [pmx::Joint]) {
    let posed = playback
        .and_then(|p| p.physics_view.as_ref())
        .filter(|view| view.rigid_bodies.len() == model.rigid_bodies.len() && view.joints.len() == model.joints.len());
    posed.map_or((&model.rigid_bodies, &model.joints), |view| (&view.rigid_bodies, &view.joints))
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
    /// Имена материалов, к которым относится `hidden`. Есть только в прежнем виде: когда материалов стало
    /// больше или меньше, по ним находят, какие из них были скрыты.
    hidden_names: Option<Vec<String>>,
    /// Скопированные свойства материала.
    pub material_clip: Option<menus::MaterialClip>,
    /// Кости и веса, которые вид привязки вершин не использует: их помнит форма прежнего вида.
    pub kept: pmx_doc::places::Kept,
    /// Вершины, скрытые маской, и счётчик её изменений.
    pub masked: Vec<bool>,
    pub mask_version: u64,
    /// Маска, с которой модель сейчас нарисована.
    mask_shown: u64,
    /// Счётчик смен состава граней и рёбра, построенные по нему, маске и скрытым материалам.
    faces_serial: u64,
    wire: Option<(WireKey, Vec<[u32; 2]>)>,
    wire_shown: bool,
    /// Файл, из которого модель открыта. У модели, переведённой из PMD, он не
    /// совпадает с файлом документа: сохранять PMX поверх PMD нельзя.
    pub source: PathBuf,
    pub source_format: ModelFormat,
    /// Модель создана в редакторе и ещё ни разу не сохранялась.
    pub fresh: bool,
    pub selection: Selection,
    /// Какие вершины выбраны, и счётчик изменений выбора.
    pub vertex_selection: Vec<bool>,
    pub selection_version: u64,
    /// Грани, выбранные инструментом граней, и для какого выбора вершин и какой сетки они названы.
    pub face_pick: Option<((u64, u64), Vec<usize>)>,
    /// Выбор граней следует за выбором вершин; иначе выбраны только названные отдельно.
    faces_follow: bool,
    /// После какой правки выбранные грани остаются в силе, хотя состав граней и сменился.
    faces_kept: Option<u64>,
    /// Для чего построена служебная графика прежнего вида.
    old_drawn: Option<OldDrawn>,
    /// Выбор вершин до последнего изменения.
    pub past_selection: Vec<bool>,
    /// Именованные наборы выбранного.
    pub sets: Vec<crate::sets::SelectionSet>,
    /// Сила каждого морфа в предпросмотре. В модель не записывается.
    pub morph_weights: Vec<f32>,
    /// Вершинный морф правят в 3D-виде: сдвиг вершин записывается в морф.
    pub morph_edit: bool,
    /// Для какой вкладки, объектов и состояния документа построено выделение в 3D-виде.
    highlighted: Option<Highlighted>,
    load_time: Duration,
    /// Свой у каждой открытой модели.
    serial: u64,
}

fn material_names(pmx: &Pmx) -> Vec<String> {
    pmx.materials.iter().map(|m| m.name.clone()).collect()
}

/// Какие материалы скрыты теперь, если раньше они звались `names`: совпавшие с начала и с конца списка
/// остаются как были, а появившиеся между ними видны.
fn carried(hidden: &[bool], names: &[String], pmx: &Pmx) -> Vec<bool> {
    let now = &pmx.materials;
    let mut next = vec![false; now.len()];
    if names.len() != hidden.len() {
        return next;
    }
    let least = names.len().min(now.len());
    let head = names.iter().zip(now).take_while(|(was, m)| **was == m.name).count();
    let tail = names.iter().rev().zip(now.iter().rev()).take(least - head).take_while(|(was, m)| **was == m.name).count();
    next[..head].copy_from_slice(&hidden[..head]);
    let from = now.len() - tail;
    next[from..].copy_from_slice(&hidden[hidden.len() - tail..]);
    next
}

impl OpenModel {
    /// То же самое для второго 3D-вида: правки одного другого не касаются.
    fn twin(&self, renderer: &Renderer, gpu: &eframe::egui_wgpu::RenderState) -> Self {
        let pmx = self.doc.pmx().clone();
        Self {
            gpu: renderer.twin(&gpu.device, &self.gpu, &pmx),
            issues: Vec::new(),
            checked_revision: 0,
            read_notes: Vec::new(),
            texture_notes: Vec::new(),
            hidden: self.hidden.clone(),
            hidden_names: self.hidden_names.clone(),
            material_clip: None,
            kept: Default::default(),
            masked: self.masked.clone(),
            mask_version: 1,
            mask_shown: 0,
            faces_serial: 0,
            wire: None,
            wire_shown: false,
            source: self.source.clone(),
            source_format: self.source_format,
            fresh: self.fresh,
            selection: Selection::default(),
            vertex_selection: vec![false; pmx.vertices.len()],
            selection_version: 0,
            face_pick: None,
            faces_follow: true,
            faces_kept: None,
            old_drawn: None,
            past_selection: Vec::new(),
            sets: Vec::new(),
            morph_weights: vec![0.0; pmx.morphs.len()],
            morph_edit: false,
            highlighted: None,
            load_time: Duration::ZERO,
            serial: self.serial,
            doc: {
                let mut doc = Document::new(pmx, self.doc.path().map(Path::to_owned));
                doc.set_anchors(self.doc.anchors().to_vec());
                doc
            },
        }
    }

    /// В видеопамяти та же сетка, что в документе, разве что сдвинутая.
    fn same_mesh(&self) -> bool {
        let p = self.doc.pmx();
        self.gpu.vertex_count() == p.vertices.len() && self.gpu.material_count() == p.materials.len()
    }

    pub fn notes(&self) -> impl Iterator<Item = &String> {
        self.read_notes.iter().chain(&self.texture_notes)
    }

    /// Помнить имена материалов, чтобы скрытые оставались скрытыми, сколько бы материалов ни стало.
    fn follow_names(&mut self, on: bool) {
        let pmx = self.doc.pmx();
        if !on {
            self.hidden_names = None;
        } else if self.hidden_names.is_none() && self.hidden.len() == pmx.materials.len() {
            self.hidden_names = Some(material_names(pmx));
        }
    }

    /// Привести выбор и список скрытых материалов в соответствие с моделью.
    /// После отмены или повтора списки могут стать короче или длиннее, и
    /// номера, запомненные интерфейсом, перестают что-либо значить.
    fn reconcile(&mut self) {
        let pmx = self.doc.pmx();
        // Число материалов изменилось в обход операций со списком:
        // новый вид показывает все, а прежний оставляет скрытыми те, что были скрыты.
        let count = pmx.materials.len();
        if self.hidden.len() != count {
            self.hidden = match &self.hidden_names {
                Some(names) => carried(&self.hidden, names, pmx),
                None => vec![false; count],
            };
        }
        if let Some(names) = &mut self.hidden_names
            && !names.iter().eq(pmx.materials.iter().map(|m| &m.name))
        {
            *names = material_names(pmx);
        }
        // Вершин стало больше или меньше: прежние номера ничего не значат.
        if self.vertex_selection.len() != pmx.vertices.len() {
            self.vertex_selection = vec![false; pmx.vertices.len()];
            self.selection_version += 1;
        }
        if self.masked.len() != pmx.vertices.len() {
            self.masked = vec![false; pmx.vertices.len()];
            self.mask_version += 1;
        }
        // Морфов стало больше или меньше: чей ползунок был сдвинут, уже не восстановить.
        if self.morph_weights.len() != pmx.morphs.len() {
            self.morph_weights = vec![0.0; pmx.morphs.len()];
        }
        for list in ops::LISTS {
            self.selection.of(list).truncate(list.len(pmx));
        }
    }

    /// Рёбра видимых граней, каждое один раз.
    /// Выбранные грани: названные инструментом граней, а без него — те, у которых выбраны все вершины.
    pub fn chosen_faces(&self) -> Vec<usize> {
        match &self.face_pick {
            Some((key, faces)) if *key == (self.selection_version, self.faces_serial) => faces.clone(),
            _ if !self.faces_follow => Vec::new(),
            _ => mesh::selected_triangles(self.doc.pmx(), &self.vertex_selection),
        }
    }

    /// Начать или перестать выбирать грани вместе с вершинами. Уже выбранного это не меняет.
    pub(crate) fn follow_vertices(&mut self, follow: bool) {
        if self.faces_follow == follow {
            return;
        }
        let faces = self.chosen_faces();
        self.faces_follow = follow;
        self.old_drawn = None;
        if self.chosen_faces() != faces {
            self.choose_faces(faces);
        }
    }

    /// Грани, выбранные отдельно от вершин.
    pub(crate) fn own_faces(&self) -> Option<Vec<usize>> {
        let (key, faces) = self.face_pick.as_ref()?;
        (*key == (self.selection_version, self.faces_serial)).then(|| faces.clone())
    }

    /// Выбрать ровно эти грани, не трогая выбора вершин.
    pub(crate) fn choose_faces(&mut self, mut faces: Vec<usize>) {
        faces.sort_unstable();
        self.selection_version += 1;
        self.face_pick = Some(((self.selection_version, self.faces_serial), faces));
    }

    /// То же после правки граней: выбор назван уже по новым номерам и переживёт её.
    pub(crate) fn keep_faces(&mut self, faces: Vec<usize>) {
        self.choose_faces(faces);
        self.faces_kept = Some(self.doc.revision());
    }

    /// Состав граней сменился: прежние номера ничего не значат, если правка их не назвала сама.
    fn renew_faces(&mut self) {
        let kept = self.faces_kept.take().filter(|at| *at == self.doc.revision()).and_then(|_| self.own_faces());
        self.faces_serial += 1;
        if let Some(faces) = kept {
            self.choose_faces(faces);
        }
    }

    /// Выбрана ли хоть одна грань.
    pub(crate) fn has_faces(&self) -> bool {
        match &self.face_pick {
            Some((key, faces)) if *key == (self.selection_version, self.faces_serial) => !faces.is_empty(),
            _ if !self.faces_follow => false,
            _ => {
                let chosen = |v: &u32| self.vertex_selection.get(*v as usize) == Some(&true);
                self.vertex_selection.contains(&true) && self.doc.pmx().faces.as_chunks::<3>().0.iter().any(|t| t.iter().all(chosen))
            }
        }
    }

    /// Рёбра видимых граней каждого материала отдельно.
    fn material_edges(&self) -> Vec<Vec<[u32; 2]>> {
        let pmx = self.doc.pmx();
        let mut edges = vec![Vec::new(); pmx.materials.len()];
        for t in mesh::triangles(pmx) {
            let Some(m) = t.material.filter(|m| !self.hidden.get(*m).copied().unwrap_or(false)) else { continue };
            edges[m].extend([(0, 1), (1, 2), (2, 0)].map(|(a, b)| {
                let (a, b) = (pmx.faces[t.start + a], pmx.faces[t.start + b]);
                [a.min(b), a.max(b)]
            }));
        }
        for own in &mut edges {
            own.sort_unstable();
            own.dedup();
        }
        edges
    }

    /// Грани видимых материалов, которые рисуются сплошными, и двусторонние ли они.
    pub(crate) fn solid_triangles(&self) -> Vec<([u32; 3], bool)> {
        use mmd_format::pmx::MaterialFlags as F;
        let pmx = self.doc.pmx();
        let solid = |t: &mesh::Triangle| {
            let at = t.material.filter(|m| !self.hidden.get(*m).copied().unwrap_or(false))?;
            let flags = pmx.materials[at].flags;
            if flags.contains(F::POINTS) || flags.contains(F::LINES) {
                return None;
            }
            Some(([0, 1, 2].map(|k| pmx.faces[t.start + k]), flags.contains(F::DOUBLE_SIDED)))
        };
        mesh::triangles(pmx).iter().filter_map(solid).collect()
    }

    fn shown_edges(&self, legacy: bool) -> Vec<[u32; 2]> {
        let (pmx, masked) = (self.doc.pmx(), self.hidden_faces(legacy));
        let hidden = |m: Option<usize>| m.is_some_and(|m| self.hidden.get(m).copied().unwrap_or(false));
        let mut edges: Vec<[u32; 2]> = mesh::triangles(pmx)
            .iter()
            .enumerate()
            .filter(|(n, t)| !hidden(t.material) && !masked.get(*n).copied().unwrap_or(false))
            .flat_map(|(_, t)| [(0, 1), (1, 2), (2, 0)].map(|(a, b)| [pmx.faces[t.start + a], pmx.faces[t.start + b]]))
            .map(|[a, b]| [a.min(b), a.max(b)])
            .collect();
        edges.sort_unstable();
        edges.dedup();
        edges
    }

    pub(crate) fn base_dir(&self) -> PathBuf {
        // Пока документ не сохранён (перевод из PMD), текстуры ищутся рядом с исходным файлом.
        self.doc.path().or(Some(&self.source)).and_then(Path::parent).map_or_else(|| PathBuf::from("."), Path::to_owned)
    }

    /// Файл, из которого модель: в отличие от `doc.path()`, он есть и у PMD с X. У новой модели его нет.
    pub(crate) fn file(&self) -> Option<&Path> {
        self.doc.path().or_else(|| (!self.fresh).then_some(self.source.as_path()))
    }

    /// Имя для заголовка окна и сообщений.
    pub fn display_name(&self) -> String {
        match self.doc.path() {
            Some(path) => file_name(path),
            None if self.fresh => t!("Новая модель (не сохранена)").to_owned(),
            None => t!("{} (перевод в PMX, не сохранён)", file_name(&self.source)),
        }
    }
}

/// Текстура, в которую рисуется 3D-вид, и её номер в интерфейсе.
struct Viewport {
    /// Какой размер просили: при нехватке видеопамяти кадр бывает мельче.
    asked: (u32, u32),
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
    heat: bool,
    hidden: Vec<bool>,
    mask: u64,
    display: crate::settings::Display,
    /// Прежний вид: выбранные кости, кисть весов и место камеры, если видны только передние вершины.
    bones: Vec<usize>,
    painting: bool,
    front: Option<(pmx_render::PickView, bool)>,
}

/// Морфы, показанные в 3D-виде ползунками предпросмотра.
struct Preview {
    pose: Pose,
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
    /// Мягкие тела и состояние документа, по которому они построены.
    soft: Option<(SoftWorld, u64)>,
    /// Кадр, до которого физика уже досчитана.
    physics_frame: Option<f32>,
    /// Это не движение из файла, а ручная поза: её правят в 3D-виде.
    manual: bool,
    /// Сама ручная поза и кости, которые поверх неё ведёт движение.
    hand: hand::Hand,
    driven: Vec<Option<BoneShift>>,
    /// Сколько раз кости ставили рукой.
    touches: u64,
    /// Показанная поза целиком: по ней поза записывается в модель.
    pose: Option<Pose>,
    /// Веса морфов, с которыми поза показана.
    weights: Vec<f32>,
    /// Тела и соединения в показанной позе.
    physics_view: Option<Pmx>,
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
            soft: None,
            physics_frame: None,
            manual,
            hand: Default::default(),
            driven: Vec::new(),
            touches: 0,
            pose: None,
            weights: Vec::new(),
            physics_view: None,
        }
    }

    /// Поза сменилась разом. Тела возвращаются на места: иначе они рванулись бы за костями через всю сцену.
    /// В «Трансформациях» (`staged`) они, как в PMX Editor, догоняют новую позу сами.
    fn posed_anew(&mut self, staged: bool) {
        self.shown = None;
        if !staged {
            self.physics = None;
        }
    }
}

/// Кости, взятые манипулятором позы, в том виде, в каком они были в момент захвата:
/// номер, флаги, положение и поворот родителя.
struct PoseGrab {
    serial: u64,
    taken: Vec<(usize, pmx::BoneFlags, BoneShift, Quat)>,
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
    LostTextures,
}

/// Действие, отложенное до ответа на вопрос о несохранённых изменениях.
enum Pending {
    New,
    Open(PathBuf),
    OpenDialog,
    Close,
    /// Поставить скачанную версию и перезапуститься.
    Update,
    /// Прочитать файл плагином старого редактора.
    OldImport {
        module: String,
        class: String,
        file: PathBuf,
    },
}

/// Для чего посчитаны рёбра: редакция модели, версия маски и скрытые материалы.
type WireKey = (u64, u64, bool, Vec<bool>);
/// Редакция модели, поза, выбор вершин, выбранные тела и соединения, настройки показа.
type OldDrawn = (u64, u64, (u64, u64), [Vec<usize>; 2], crate::settings::Display);
/// Подсвеченные в 3D-виде объекты по видам и редакция модели.
type Highlighted = (Vec<(Tab, Vec<usize>)>, u64);

/// Окно редактора.
pub struct App {
    gpu: egui_wgpu::RenderState,
    renderer: Renderer,
    quality: pmx_render::Quality,
    /// Шаг сетки прежнего вида, с которым она построена.
    grid_step: f32,
    /// Картинки 3D-видов: главного и трёх боковых.
    viewports: [Option<Viewport>; 4],
    camera: Camera,
    /// Камеры боковых видов: спереди, сбоку, сверху.
    side_cameras: [Camera; 3],
    /// Показаны четыре вида, и какой из них сейчас под мышью.
    quad: bool,
    /// Боковым видам пора встать по размеру модели.
    frame_sides: bool,
    hot_pane: usize,
    shading: Shading,
    knife: Knife,
    /// После загрузки камеру надо навести на модель, но размер вида
    /// становится известен только при первой отрисовке.
    frame_model: bool,
    model: Option<OpenModel>,
    loading: Option<Loading>,
    error: Option<String>,
    /// Короткое сообщение в строке состояния и время его появления.
    notice: Option<(String, Instant)>,
    pending: Option<Pending>,
    /// Окошки прежнего вида, ждущие ответа, и текст, набранный в последнем.
    messages: std::collections::VecDeque<message::Message>,
    /// Долгая правка, о которой показывают окошко.
    busy: Option<message::Busy>,
    entered_text: String,
    /// Вместе с материалами в CSV пишутся и их грани.
    faces_in_csv: bool,
    /// С тем, что списки вершин и граней замедлят работу, уже согласились.
    slow_agreed: bool,
    /// Импорт и экспорт прежнего вида.
    port: form::port::Port,
    /// 3D-окно прежнего вида открыто, где было главное и что сохраняли в этом запуске.
    view_shown: bool,
    /// Размеры 3D-окна, «Дополнительного окна» и «Трансформаций», пока те не открывали.
    bounds: [links::Bounds; 3],
    saved_once: bool,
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
    /// Точек экрана в единице размера 3D-окна.
    pixels: f32,
    /// Прежний вид, «Спереди»: какие вершины не заслонены гранями.
    front_seen: Vec<bool>,
    /// Кости, как они сейчас нарисованы: по ним же их выбирают.
    bones: Vec<BoneHandle>,
    /// Рамка выбора, которую надо нарисовать поверх 3D-вида.
    selection_rect: Option<egui::Rect>,
    /// Где начата рамка, которой с Ctrl выбирают кости, тела и соединения.
    object_box: Option<egui::Pos2>,
    /// Кости, которые сейчас тянет манипулятор позы.
    pose_grab: Option<PoseGrab>,
    pose_history: pose_history::PoseHistory,
    /// Нажато Ctrl+A: список выберет все свои строки.
    select_all: bool,
    gizmo: GizmoTools,
    view: ViewTools,
    builder: build::Builder,
    old: old_view::OldView,
    keys: KeyMap,
    /// Последний щелчок был в 3D-виде, и сам этот вид целиком.
    view_focus: bool,
    view_area: egui::Rect,
    on_top: bool,
    /// Панели спрятаны: виден только 3D-вид.
    bare: bool,
    /// Форма прежнего вида.
    form: form::FormState,
    /// Архив для отладки.
    desk: sabi_report::Desk,
    /// Архив и прочее, что помнят действия старых меню.
    classic: classic::Classic,
    /// Панели нового вида: что тащат и что развёрнуто; макеты, как они записаны на диск; вопрос о макете.
    dock: sabi_ui::dock::State,
    written_layouts: crate::layouts::Layouts,
    layout_question: Option<sabi_ui::layouts::Question>,
    /// Поиск в списках, у которых своя панель.
    pinned_filters: std::collections::HashMap<Tab, String>,
    /// Список, в который перешли этим нажатием, и что в нём было выбрано.
    entered: Option<(Tab, crate::selection::Picked)>,
    /// Правки этого кадра уже переданы в 3D-вид.
    settled: bool,
    send: mmd::SendTools,
    bridge: bridge::Bridge,
    guests: guests::Guests,
    /// Тела и соединения, которые плагин убрал из этого вида.
    unseen: [std::collections::BTreeSet<usize>; 2],
    effects: effects::Effects,
    /// Кто ссылается на выбранный объект, и для чего это посчитано.
    uses: Option<modern::Uses>,
    customize: Customize,
    dialogs: Dialogs,
    names: NameTools,
    append: AppendTools,
    skeleton: SkeletonTools,
    uv: UvTools,
    /// Что сделала последняя авточистка, пока окно с отчётом не закрыто.
    /// Название отчёта, строки и можно ли отменить описанное.
    clean_report: Option<(String, Vec<String>, bool)>,
    windows: Windows,
    palette: Palette,
    question: Option<Question>,
    figures: FigureTools,
    /// Теги модели, пока открыто их окно.
    tag_rows: Option<Vec<(String, String)>>,
    plugins: PluginTools,
    thumbs: Thumbs,
    settings: Settings,
    /// Куда записывать настройки; `None` — никуда (проверочный запуск).
    settings_path: Option<PathBuf>,
    /// Папка с данными программы: её знают и дочерние окна, которые настроек не пишут.
    data_folder: Option<PathBuf>,
    /// Файл, в котором дочернее окно держит свой показ; `None` — показ пишется в настройки программы.
    look_file: Option<PathBuf>,
    timeline: timeline::Timeline,
    updates: updates::Updates,
    autosaved_at: Instant,
    autosaved_revision: u64,
    /// Запасная копия, записанная сейчас, и поток, который её дописывает.
    spare_copy: Option<(PathBuf, Option<std::thread::JoinHandle<()>>)>,
    /// Копия, оставшаяся после сбоя: ждёт решения человека.
    recovery: Option<PathBuf>,
    /// Модели из архива, из которых надо выбрать.
    choice: Vec<PathBuf>,
    /// Когда проверялись файлы текстур и какими они были.
    watched_at: Instant,
    texture_stamps: Vec<Option<std::time::SystemTime>>,
    /// Считать физику тел при воспроизведении движения.
    physics_enabled: bool,
    /// В мире физики есть пол в плоскости Y = 0.
    floor_enabled: bool,
    /// Растёт с каждой показанной позой: по нему обновляется выделение в 3D-виде.
    pose_serial: u64,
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
    /// Это окно «Трансформации»: второй 3D-вид со своей позой.
    /// Окно «Анкеры» и то, что в нём выбрано.
    anchors: anchors::Anchors,
    stage: Option<Box<stage::Stage>>,
    /// Само это окно; у него внутри такое же приложение, но без списков.
    transform: Option<Box<App>>,
    /// Окно «Проигрыватель движений», а в нём — его состояние.
    player_app: Option<Box<App>>,
    player: Option<Box<player::Player>>,
    /// «Дополнительное окно» прежнего вида и то, чем оно отличается.
    second: Option<Box<App>>,
    /// «Редактор морфа».
    sculpt: Option<Box<sculpt::Sculpt>>,
    second_view: Option<Box<second::Second>>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, launch: Launch) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        let gpu = cc.wgpu_render_state.clone().ok_or(t!("не удалось запустить отрисовку на видеокарте"))?;
        let settings = launch.settings.as_deref().map(Settings::load).unwrap_or_default();
        crate::i18n::set_language(&settings.language);
        crate::theme::fonts(&cc.egui_ctx);
        crate::theme::apply(&cc.egui_ctx, &settings);
        let (model, show_bones) = (launch.model.clone(), launch.show_bones);
        let mut app = Self::blank(gpu, launch, settings);
        if app.legacy() {
            app.open_look();
            app.show_bones |= show_bones;
            app.settings.start_old();
        }
        // Знакомство — один раз и только в настоящем окне: без файла настроек запомнить ответ негде.
        // Тому, кто уже работает в прежнем виде, выбирать нечего: у PMX Editor такого окна нет.
        app.windows.welcome = app.settings_path.is_some() && !app.settings.welcomed;
        if app.settings.asks_for_updates() && app.screenshot.is_none() {
            app.check_updates(false, &cc.egui_ctx);
        }
        if app.settings_path.is_some() {
            use raw_window_handle::{HasWindowHandle, RawWindowHandle};
            if app.screenshot.is_none()
                && let Ok(RawWindowHandle::Win32(own)) = cc.window_handle().map(|h| h.as_raw())
            {
                sabi_ui::native::set_main(own.hwnd.get());
            }
            let info = app.gpu.adapter.get_info();
            sabi_ui::crash::note(format!("видеокарта: {} ({}, {:?})", info.name, info.driver_info, info.backend));
            // Обычно такая ошибка закрывает программу. Лучше неверный кадр, чем потерянная модель.
            app.gpu.device.on_uncaptured_error(std::sync::Arc::new(|e: wgpu::Error| sabi_ui::crash::trouble(e.to_string())));
            app.gpu.device.set_device_lost_callback(|why, text| sabi_ui::crash::note(format!("видеокарта отключилась: {why:?} {text}")));
        }
        if let Some(report) = sabi_ui::crash::last() {
            app.desk.fallen(report);
        }
        if let Some(path) = model {
            app.open(path, &cc.egui_ctx);
        } else if app.legacy() {
            app.new_model();
        }
        Ok(app)
    }

    /// Программа без модели. Файлы, сеть и окна не трогаются.
    fn blank(gpu: eframe::egui_wgpu::RenderState, launch: Launch, settings: Settings) -> Self {
        let renderer = Renderer::new(&gpu.device, &gpu.queue);
        // Стандартные toon-текстуры MMD можно положить в папку toon рядом с программой.
        let shared_toon_dir = std::env::current_exe().ok().and_then(|exe| Some(exe.parent()?.join("toon"))).filter(|dir| dir.is_dir());
        Self {
            gpu,
            renderer,
            quality: pmx_render::Quality::default(),
            grid_step: 5.0,
            viewports: [const { None }; 4],
            camera: Camera::default(),
            side_cameras: view::side_cameras(),
            quad: false,
            frame_sides: false,
            hot_pane: 0,
            shading: Shading::Mmd,
            knife: Knife::default(),
            frame_model: false,
            model: None,
            loading: None,
            error: None,
            notice: None,
            pending: None,
            messages: Default::default(),
            busy: None,
            entered_text: String::new(),
            faces_in_csv: false,
            slow_agreed: false,
            port: Default::default(),
            view_shown: true,
            bounds: [screen::VIEW_SIZE, second::SIZE, stage::SIZE].map(links::Bounds::new),
            saved_once: false,
            close_allowed: false,
            title: APP_NAME.to_owned(),
            tab: launch.tab.as_deref().and_then(Tab::from_arg).unwrap_or(Tab::Info),
            filter: String::new(),
            show_grid: settings.show_grid,
            show_bones: launch.show_bones,
            show_bodies: false,
            show_joints: false,
            show_edges: settings.show_edges,
            shared_toon_dir,
            screenshot: launch.screenshot,
            frames_with_model: 0,
            motion: None,
            playback: None,
            vertex_tools: VertexTools::default(),
            points_key: None,
            pixels: 1.0,
            front_seen: Vec::new(),
            bones: Vec::new(),
            selection_rect: None,
            object_box: None,
            pose_grab: None,
            pose_history: Default::default(),
            select_all: false,
            gizmo: GizmoTools::default(),
            view: ViewTools::default(),
            builder: build::Builder::default(),
            old: Default::default(),
            keys: KeyMap::new(&settings),
            view_focus: false,
            view_area: egui::Rect::NOTHING,
            on_top: false,
            bare: false,
            form: Default::default(),
            desk: Default::default(),
            classic: Default::default(),
            dock: Default::default(),
            written_layouts: settings.layouts.clone(),
            layout_question: None,
            pinned_filters: Default::default(),
            entered: None,
            settled: false,
            send: mmd::SendTools::default(),
            bridge: bridge::Bridge::default(),
            guests: guests::Guests::default(),
            unseen: Default::default(),
            effects: effects::Effects::default(),
            uses: None,
            customize: Customize::default(),
            dialogs: Dialogs::default(),
            names: NameTools::default(),
            append: AppendTools::default(),
            skeleton: SkeletonTools::default(),
            uv: UvTools::default(),
            clean_report: None,
            windows: Windows::default(),
            palette: Palette::default(),
            question: None,
            figures: FigureTools::default(),
            tag_rows: None,
            plugins: PluginTools::default(),
            thumbs: Thumbs::default(),
            timeline: Default::default(),
            updates: updates::Updates::new(launch.updates),
            autosaved_at: Instant::now(),
            autosaved_revision: 0,
            spare_copy: None,
            recovery: None,
            choice: Vec::new(),
            watched_at: Instant::now(),
            texture_stamps: Vec::new(),
            physics_enabled: true,
            floor_enabled: settings.floor,
            settings,
            data_folder: launch.settings.as_deref().and_then(Path::parent).map(Path::to_owned),
            settings_path: launch.settings,
            look_file: None,
            pose_serial: 0,
            preview: None,
            preview_rig: None,
            preview_serial: 0,
            pressed_at: None,
            view_rect: egui::Rect::NOTHING,
            reveal: false,
            anchors: Default::default(),
            stage: None,
            transform: None,
            player_app: None,
            player: None,
            second: None,
            sculpt: None,
            second_view: None,
        }
    }

    /// Открытый документ, если он есть.
    pub fn document(&self) -> Option<&Document> {
        self.model.as_ref().map(|m| &m.doc)
    }

    /// Что скрыто в 3D-виде: материалы и вершины.
    pub fn hidden(&self) -> (&[bool], &[bool]) {
        self.model.as_ref().map_or((&[], &[]), |m| (&m.hidden, &m.masked))
    }

    /// Выбрать ровно эти вершины.
    pub fn pick_vertices(&mut self, vertices: impl IntoIterator<Item = usize>) {
        if let Some(model) = &mut self.model {
            model.select_vertices(vertices, SelectMode::Replace);
        }
    }

    /// Номера выбранных вершин.
    pub fn selected_vertices(&self) -> Vec<usize> {
        self.model.as_ref().map(OpenModel::selected_vertices).unwrap_or_default()
    }

    /// Номера выбранных граней.
    pub fn chosen_faces(&self) -> Vec<usize> {
        self.model.as_ref().map(OpenModel::chosen_faces).unwrap_or_default()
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

    /// Показать 3D-вид прежнего вида в главном окне. Для проверок: сам старый редактор так не умеет.
    pub fn join_windows(&mut self, on: bool) {
        self.settings.one_window = on;
    }

    /// Ручка прежнего вида у выбранной кости: номер режима в его меню. Для проверок.
    pub fn show_handle(&mut self, mode: usize) {
        self.view.kinds[2] = true;
        self.old.handle.mode = handle::HandleMode::ALL[mode].0;
        self.show_old_handle();
    }

    /// Текст окошка, которое ждёт ответа.
    pub fn asked(&self) -> Option<&str> {
        self.messages.front().map(|m| m.text())
    }

    /// Его заголовок и значок.
    pub fn asked_as(&self) -> Option<(&'static str, sabi_ui::native::Sign)> {
        self.messages.front().map(|m| m.manner())
    }

    pub fn last_error(&self) -> Option<&str> {
        self.error.as_deref()
    }
}

impl App {
    /// Передать правки этого кадра в 3D-вид — один раз, перед тем как его рисовать.
    fn settle(&mut self, ctx: &egui::Context) {
        if std::mem::replace(&mut self.settled, true) {
            return;
        }
        self.track_pose(ctx);
        self.sync_face_choice();
        // Без «Синхронизировать» 3D-окно узнаёт о правках формы, когда в него переходят.
        let waits =
            self.legacy() && !self.settings.habits.sync_view && !self.view_focus && self.model.as_ref().is_some_and(OpenModel::same_mesh);
        if !waits {
            self.sync_model(ctx);
        }
        // Поза накладывается после синхронизации: та возвращает буферы в исходную позу.
        self.update_playback(ctx);
        self.update_preview();
        self.update_points();
        self.update_bones();
        self.guest_news();
        self.update_title(ctx);
    }
}

impl eframe::App for App {
    fn on_exit(&mut self) {
        self.finish_points();
        self.stop_bridge();
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        // Первый кадр уже на экране.
        if ctx.cumulative_frame_nr() > 0 {
            sabi_ui::splash::close();
        }
        self.follow_windows(&ctx);
        self.poll_loading();
        self.poll_bridge(&ctx);

        // Закрытие окна с несохранёнными изменениями сначала задаёт вопрос.
        if ctx.input(|i| i.viewport().close_requested()) && !self.close_allowed && (self.is_dirty() || self.form_typed()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.pending = Some(Pending::Close);
        }
        self.guest_keys(&ctx);
        self.take_steps(&ctx);
        self.take_input(&ctx);
        // Отмена и повтор могли изменить длину списков: панели не должны
        // увидеть номера, которых больше нет.
        if let Some(model) = &mut self.model {
            model.reconcile();
        }

        self.frame_ui(ui);
        self.settled = false;
        if self.docked() {
            egui::CentralPanel::no_frame().show(ui, |ui| self.panels(ui));
        }
        self.settle(&ctx);
        if self.docked() {
            // 3D-вид уже показан своей панелью.
        } else if !self.settings.one_window && self.legacy() {
            if self.view_shown && !self.windows.welcome {
                self.view_window(&ctx);
            } else {
                self.bounds[0].hide();
            }
        } else {
            egui::CentralPanel::no_frame().show(ui, |ui| self.viewport_ui(ui));
        }

        self.motion_window(&ctx);
        if !self.legacy()
            && let Some(model) = &mut self.model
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
        if let Some(model) = &mut self.model {
            uv_editor::window(&ctx, model, &mut self.uv);
        }
        if let Some(model) = &mut self.model
            && let Some(message) = skeleton::windows(&ctx, model, &mut self.skeleton)
        {
            self.notice = Some((message, Instant::now()));
        }
        for text in sabi_ui::crash::troubles() {
            self.error = Some(t!(
                "Видеокарта не справилась: сохраните модель под новым именем и перезапустите программу. Чтобы ошибку исправили, пришлите разработчику архив: Справка → Собрать архив для отладки. {}",
                text
            ));
        }
        let shrunk = pmx_render::shrunk();
        if shrunk > 0 {
            sabi_ui::crash::note(format!("видеопамяти не хватило: уменьшено текстур {shrunk}"));
            self.notice = Some((t!("Видеопамяти не хватает: уменьшено текстур — {}", shrunk), Instant::now()));
        }
        self.windows_ui(&ctx);
        self.report_ui(&ctx);
        self.layout_window(&ctx);
        self.keep_layouts(&ctx);
        self.port_ui(&ctx);
        self.readme_ui(&ctx);
        self.unsaved_dialog(&ctx);
        self.messages_ui(&ctx);
        self.hold_window(&ctx);
        self.screenshot_step(&ctx);
        self.autosave();
        self.track_timeline(&ctx);
        if self.settings.watch_textures && self.settings_path.is_some() {
            self.watch_textures(&ctx);
        }
    }
}
