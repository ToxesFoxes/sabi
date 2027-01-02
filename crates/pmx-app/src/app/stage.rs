//! Окно «Трансформации» прежнего вида: второй 3D-вид, в котором модель ставят в
//! позу, проигрывают движения и считают физику, не трогая открытую модель.
//!
//! Внутри это такое же приложение, как главное, только без списков: у него своя
//! копия модели, камера, выбор и история. Главное окно узнаёт о просьбах этого —
//! выбрать кость, добавить морф, заменить модель — после того, как оно нарисовано.

use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use pmx_doc::mirror_weights::named_pair;
use pmx_render::glam::{Mat3, Mat4};

use super::form::stage as fields;
use super::handle::{BonePull, Grip};
use super::legacy::{Face, SUBMENU, edge, flat_button, menu_row, split, strip, titled, word};
use super::links::Bounds;
use super::select::SelectTool;
use super::*;
use crate::icons::Icon;
use pmx_doc::anchors::Anchor;

/// О чём окно просит главное.
pub(super) enum Wish {
    Select(List, Vec<usize>),
    /// Вершины и грани.
    Mesh(Vec<usize>, Vec<usize>),
    Morph(pmx::Morph),
    Replace(Box<Pmx>),
    Archive(Box<Pmx>, Vec<Anchor>, Option<PathBuf>),
    /// Файлы, которые бросили в окно: их берёт главное.
    Import(Vec<PathBuf>),
    Touch(PathBuf),
}

/// Движение из списка.
pub(super) struct Clip {
    pub path: PathBuf,
    pub name: String,
    /// Файл читают, когда строку выбрали.
    pub read: Option<Result<ReadClip, String>>,
}

pub(super) struct ReadClip {
    motion: std::rc::Rc<Motion>,
    /// Есть ключи костей или морфов, а не одна камера.
    moves: bool,
    /// Версия и число ключей: кости, морфы, камеры, освещение, IK.
    pub about: [String; 7],
}

/// Что сделать с пересчитанной моделью.
type Counted = dyn FnOnce(&mut App, Pmx);

/// Пересчёт морфов вершин под позу, который идёт в фоне.
pub(super) struct Recount {
    pub done: Arc<AtomicUsize>,
    pub stop: Arc<AtomicBool>,
    pub total: usize,
    found: Receiver<Option<Pmx>>,
    then: Box<Counted>,
}

/// Вершины, которые ведут мягкие тела: номер, место и нормаль.
pub(super) type Cloth = Vec<(usize, [f32; 3], [f32; 3])>;

/// Посчитанное заранее движение: места костей и вершины мягких тел на каждой шестидесятой доле секунды
/// и отпечаток мягких тел, для которых оно посчитано.
#[derive(Default)]
pub(super) struct Fix(pub Vec<Vec<(Vec3, Quat)>>, pub Vec<Cloth>, pub Option<u64>);

/// Что на паузе меняет показанную позу сразу. Движение, IK, исключения и тяжесть PMX Editor только запоминает:
/// они действуют со следующего расчёта.
#[derive(Clone, PartialEq)]
struct Key {
    touches: u64,
    shifts: Vec<Option<BoneShift>>,
    weights: Vec<f32>,
    sdef_scale: bool,
    revision: u64,
}

/// Имена, по которым движение находит кости и морфы: из одноимённых его слушается только первый.
fn first_named<'a>(names: impl Iterator<Item = &'a str>) -> Vec<Option<&'a str>> {
    let mut seen = HashSet::new();
    names.map(|name| seen.insert(name).then_some(name)).collect()
}

impl Key {
    /// С прошлого раза правили саму позу: кость, ползунок морфа или масштаб SDEF.
    fn posed_since(&self, old: &Key) -> bool {
        self.touches != old.touches || self.shifts != old.shifts || self.weights != old.weights || self.sdef_scale != old.sdef_scale
    }
}

pub(super) struct Stage {
    pub shown: bool,
    /// Модель и её состояние в главном окне, с которых снята копия.
    copied: (u64, u64),
    pub play: bool,
    pub physics: bool,
    pub motion: bool,
    /// Кости и морфы, поставленные рукой, движение не трогает.
    pub exclude: bool,
    pub auto_physics: bool,
    pub fps60: bool,
    pub show_fps: bool,
    pub show_time: bool,
    /// IK каждый раз ищет с нуля, а не с прошлого ответа.
    pub reset_ik: bool,
    /// IK, все звенья которого ведёт физика, не считается.
    pub skip_ik: bool,
    pub sdef_scale: bool,
    pub sync: bool,
    pub centre: bool,
    /// Поля выбранной кости открыты, хотя двигаться ей не разрешено: до выбора следующей.
    pub unlock: bool,
    /// Тела «физика + кость» не сдвигают кость с её места.
    pub fit: bool,
    /// Тела не вытягиваются из запертых соединений.
    pub pull: bool,
    pub panels: bool,
    pub wide: bool,
    /// Ширина правой половины и доля костей в её высоте.
    side: f32,
    pub share: f32,
    pub bounds: Bounds,
    on_top: bool,
    vpd_morphs: bool,
    /// Время движения в шестидесятых долях секунды.
    pub time: u32,
    clock: f32,
    step: bool,
    /// Движение стоит: держится то, что оно дало в последний раз.
    held: bool,
    /// Поставить тела на места заново.
    pub again: bool,
    /// Поставить тела на исходные места модели: первый же кадр считается оттуда.
    pub home: bool,
    pub clips: Vec<Clip>,
    /// Движение, которое проигрывают: оно остаётся, даже если его строку убрали.
    pub clip: Option<std::rc::Rc<Motion>>,
    /// Его файл.
    pub running: Option<PathBuf>,
    /// Время ведёт проигрыватель: считаются только моменты из `queue`.
    pub lead: bool,
    pub queue: Vec<u32>,
    /// Движение проигрывателя.
    pub own: Option<Motion>,
    /// Поза события, которое отдал плагин: она стоит вместо движения.
    pub posing: Option<std::rc::Rc<vme::Posing>>,
    pub fix: Option<std::rc::Rc<Fix>>,
    /// Показывать и ткань фикса. Без неё вершины мягких тел ведут кости.
    pub drape: bool,
    /// Куда мягкие тела привели свои вершины в последней посчитанной позе. Без физики их ведут кости.
    pub cloth: Cloth,
    /// Что движение в последний раз сказало об IK каждой кости.
    pub led_ik: Vec<Option<bool>>,
    /// Веса морфов нынешнего кадра движения.
    pub led: Vec<Option<f32>>,
    pub ik_off: Vec<bool>,
    ik_turns: Vec<Quat>,
    key: Option<Key>,
    /// Счёт кадров: сколько показано, с какого времени и сколько вышло за секунду.
    frames: (u32, Option<Instant>, f32),
    longest: f32,
    /// Кость, которую сейчас тянут, и как она стояла.
    base: Option<(usize, BoneShift, Quat)>,
    pub wishes: Vec<Wish>,
    pub recount: Option<Recount>,
    pub form: fields::Fields,
}

impl Default for Stage {
    fn default() -> Self {
        Self {
            shown: false,
            copied: (0, 0),
            play: false,
            physics: false,
            motion: false,
            exclude: true,
            auto_physics: true,
            fps60: false,
            show_fps: true,
            show_time: false,
            reset_ik: true,
            skip_ik: true,
            sdef_scale: false,
            sync: true,
            centre: true,
            unlock: false,
            fit: true,
            pull: true,
            panels: true,
            wide: true,
            side: fields::WIDTH,
            share: fields::BONES,
            bounds: Bounds::new(SIZE),
            on_top: false,
            vpd_morphs: true,
            time: 0,
            clock: 0.0,
            step: false,
            held: false,
            again: false,
            home: false,
            clips: Vec::new(),
            clip: None,
            running: None,
            lead: false,
            queue: Vec::new(),
            own: None,
            posing: None,
            fix: None,
            drape: false,
            cloth: Cloth::new(),
            led_ik: Vec::new(),
            led: Vec::new(),
            ik_off: Vec::new(),
            ik_turns: Vec::new(),
            key: None,
            frames: (0, None, 0.0),
            longest: 0.0,
            base: None,
            wishes: Vec::new(),
            recount: None,
            form: Default::default(),
        }
    }
}

/// Пункты меню и кнопки окна.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Act {
    Save,
    SaveAs,
    Push,
    PushAs,
    Settle,
    Refresh,
    Undo,
    Redo,
    KeepBone,
    Sync,
    SendSelection,
    Centre,
    KeepIk,
    SkipIk,
    SdefScale,
    AddMorph,
    MorphToPose,
    CopyPose,
    PastePose,
    SaveVpd,
    VpdMorphs,
    LoadVpd,
    Play,
    Fps(bool),
    ShowFps,
    ShowTime,
    Physics,
    PhysicsWindow,
    AutoPhysics,
    Motion,
    Exclude,
    Next,
    Rewind,
    Motions,
    Display,
    AboutOrigin,
    AboutVertex,
    AboutBone,
    Mask,
    Send,
    Poses,
    Morphs,
    Anchors,
    Follow,
    Inside,
    Panels,
    OnTop,
    ResetBones,
    ResetMorphs,
    ResetAll,
    ListsFresh,
    ListsAuto,
    ListsRest,
    ListsOpen,
    Mirror,
    MorphsFromMotion,
}

enum Item {
    Line,
    Do(&'static str, &'static str, Act),
    Sub(&'static str, &'static [Item]),
}

use Item::{Do, Line, Sub};

const MENU: &[(&str, &[Item])] = &[
    (
        "Файл|F",
        &[
            Do("Сохранить|S", "", Act::Save),
            Do("Сохранить как...|K", "", Act::SaveAs),
            Line,
            Do("Добавить|P", "", Act::Push),
            Do("Добавить как...|Q", "", Act::PushAs),
            Line,
            Do("Установить текущую позу...|C", "", Act::Settle),
        ],
    ),
    (
        "Правка|E",
        &[
            Do("Обновить|U", "Ctrl+U", Act::Refresh),
            Line,
            Do("Отменить|U", "Ctrl+Z", Act::Undo),
            Do("Вернуть|R", "Ctrl+Y", Act::Redo),
            Line,
            Do("Выделение кости|T", "", Act::KeepBone),
            Do("Синхронизировать с главным окном|B", "", Act::Sync),
            Line,
            Do("Обновить выделение|X", "Ctrl+X", Act::SendSelection),
            Line,
            Do("Центр. точка управления|H", "Ctrl+H", Act::Centre),
            Line,
            Do("Не сбрасывать IK связи|L", "", Act::KeepIk),
            Do("Пропускать IK физику|K", "", Act::SkipIk),
            Line,
            Do("Масштабировать SDEF|S", "", Act::SdefScale),
            Line,
            Do("Добавить морф кости|M", "", Act::AddMorph),
            Do("Морф кости к нормали|R", "", Act::MorphToPose),
            Line,
            Do("Копировать позу|C", "", Act::CopyPose),
            Do("Вставить|P", "", Act::PastePose),
            Line,
            Sub(
                "Файлы поз VPD|V",
                &[
                    Do("Сохранить|S", "", Act::SaveVpd),
                    Do("Расширенный формат|E", "", Act::VpdMorphs),
                    Line,
                    Do("Загрузить|L", "", Act::LoadVpd),
                ],
            ),
        ],
    ),
    (
        "Режим|M",
        &[
            Do("Включить воспроизведение|R", "Ctrl+R", Act::Play),
            Line,
            Sub(
                "FPS|F",
                &[
                    Do("30|3", "", Act::Fps(false)),
                    Do("60|6", "", Act::Fps(true)),
                    Line,
                    Do("Показывать FPS|V", "", Act::ShowFps),
                    Do("Время прорисовки|T", "", Act::ShowTime),
                ],
            ),
            Line,
            Do("Включить физику|P", "Ctrl+P", Act::Physics),
            Do("Параметры физики...|S", "", Act::PhysicsWindow),
            Line,
            Do("Автоматич. включение|C", "", Act::AutoPhysics),
            Line,
            Do("Включить движения|M", "Ctrl+M", Act::Motion),
            Do("Отключить расчёт деформации|E", "", Act::Exclude),
            Line,
            Do("Следующий кадр|T", "Ctrl+Space", Act::Next),
            Do("В начало|I", "Ctrl+I", Act::Rewind),
            Line,
            Do("Загрузка движений VMD...|L", "", Act::Motions),
        ],
    ),
    (
        "Вид|V",
        &[
            Do("Параметры отображения...|S", "F1", Act::Display),
            Line,
            Sub(
                "Центр вращения камеры|C",
                &[
                    Do("Сброс|I", "Ctrl+1", Act::AboutOrigin),
                    Line,
                    Do("Выбранная вершина|V", "Ctrl+2", Act::AboutVertex),
                    Do("Кость|B", "Ctrl+3", Act::AboutBone),
                ],
            ),
            Line,
            Do("Маскировка...|M", "F3", Act::Mask),
            Line,
            Do("Отправить в MMD...|B", "F5", Act::Send),
            Do("Управление позами...|P", "F6", Act::Poses),
            Do("Управление морфом...|M", "F7", Act::Morphs),
            Line,
            Do("Показать анкер|A", "F10", Act::Anchors),
            Line,
            Sub("Управление дочерним окном|U", &[Do("Следовать|S", "", Act::Follow), Do("Ограничить|L", "", Act::Inside)]),
            Line,
            Do("Отображать панели|O", "", Act::Panels),
            Line,
            Do("Поверх окон|T", "", Act::OnTop),
        ],
    ),
];

/// Меню правой половины.
const SIDE: &[(&str, &[Item])] = &[
    (
        "Сброс|I",
        &[Do("Поза|B", "Ctrl+B", Act::ResetBones), Do("Морф|M", "Ctrl+K", Act::ResetMorphs), Line, Do("Всё|Q", "Ctrl+Q", Act::ResetAll)],
    ),
    (
        "Списки|N",
        &[
            Do("Обновить|U", "", Act::ListsFresh),
            Do("Автообновление|A", "", Act::ListsAuto),
            Line,
            Do("Незарегистрированные|N", "", Act::ListsRest),
            Line,
            Do("Развернуть|X", "", Act::ListsOpen),
        ],
    ),
];

fn each(items: &'static [Item], visit: &mut dyn FnMut(&'static str, Act)) {
    for item in items {
        match item {
            Do(_, keys, act) => visit(keys, *act),
            Sub(_, inner) => each(inner, visit),
            Line => {}
        }
    }
}

const TOOLS: [(SelectTool, &str, &str); 6] = [
    (SelectTool::Point, "・", "Точка"),
    (SelectTool::Rect, "□", "Квадрат"),
    (SelectTool::Lasso, "δ", "Свободное выделение"),
    (SelectTool::Circle, "○", "Круг"),
    (SelectTool::Face, "△", "Полигон"),
    (SelectTool::Ring, "Φ", "Выделение в центре круга и перетаскивание"),
];

/// У кнопки граней в PMX Editor своей подсказки нет, и он показывает её букву.
const KINDS: [(&str, &str); 5] = [("В", "Вершины"), ("П", "П"), ("К", "Кости"), ("С", "Каркас"), ("З", "Привязки")];

pub(super) const SIZE: egui::Vec2 = egui::vec2(893.0, 639.0);

/// Вращающая часть матрицы: размер кости её не портит.
fn turn_of(m: &Mat4) -> Quat {
    let own = Mat3::from_mat4(*m);
    Quat::from_mat3(&Mat3::from_cols(own.x_axis.normalize_or_zero(), own.y_axis.normalize_or_zero(), own.z_axis.normalize_or_zero()))
        .normalize()
}

/// Собственные оси кости в исходной позе.
fn own_axes(bone: &pmx::Bone) -> Quat {
    if !bone.flags.contains(pmx::BoneFlags::LOCAL_AXES) {
        return Quat::IDENTITY;
    }
    let (x, z) = (Vec3::from(bone.local_x).normalize_or_zero(), Vec3::from(bone.local_z).normalize_or_zero());
    let y = z.cross(x).normalize_or_zero();
    if x == Vec3::ZERO || y == Vec3::ZERO {
        return Quat::IDENTITY;
    }
    Quat::from_mat3(&Mat3::from_cols(x, y, x.cross(y))).normalize()
}

/// Где стоят кости модели в исходной позе.
fn home_places(pmx: &Pmx) -> Vec<Mat4> {
    pmx.bones.iter().map(|b| Mat4::from_translation(b.position.into())).collect()
}

/// Мир физики по правилам PMX Editor.
fn new_world(pmx: &Pmx, bones: &[Mat4], floor: bool) -> World {
    let mut world = World::empty(floor);
    world.editor = true;
    world.add(pmx, bones);
    world
}

/// Дать телам, только что поставленным на места, осесть. PMX Editor просит пять шагов разом, но на пятый
/// времени в Bullet не хватает на волос: проходит четыре.
fn settle(world: &mut World, bones: &[Mat4]) {
    for _ in 0..4 {
        world.advance(bones, 1.0 / 60.0);
    }
}

/// Ведёт ли физика все звенья IK этой кости.
fn led_by_physics(pmx: &Pmx, bone: usize) -> bool {
    let links = &pmx.bones[bone].ik.links;
    let driven = |b: i32| pmx.rigid_bodies.iter().any(|body| body.bone == b && body.mode != pmx::BodyMode::Static);
    !links.is_empty() && links.iter().all(|link| driven(link.bone))
}

/// То, что в показанной позе решает физика, а не кости.
struct Led {
    /// Тела и соединения. `None` — физика выключена, и они стоят на своих костях.
    view: Option<Pmx>,
    /// Вершины мягких тел.
    soft: Vec<(usize, Deformed)>,
}

impl Led {
    /// Поставить тела и соединения. Без физики тело растёт вместе со своей костью, а с нею размера не меняет.
    fn put(&self, p: &mut Pmx, pose: &Pose) {
        let Some(view) = &self.view else {
            for body in &mut p.rigid_bodies {
                let own = usize::try_from(body.bone).ok().and_then(|b| pose.global.get(b));
                let Some(bone) = own.or(pose.global.first()) else { continue };
                let grown = [bone.x_axis, bone.y_axis, bone.z_axis].map(|axis| axis.truncate().length());
                for (size, by) in body.size.iter_mut().zip(grown).filter(|(_, by)| (by - 1.0).abs() > 1e-4) {
                    *size *= by;
                }
            }
            return;
        };
        for (body, now) in p.rigid_bodies.iter_mut().zip(&view.rigid_bodies) {
            (body.position, body.rotation) = (now.position, now.rotation);
        }
        for (joint, now) in p.joints.iter_mut().zip(&view.joints) {
            (joint.position, joint.rotation) = (now.position, now.rotation);
        }
    }
}

/// Поставить модель в позу, как PMX Editor: тело без кости едет за первой костью, а соединение — только за первым телом.
fn bake(p: &mut Pmx, pose: &Pose, posed: &[Deformed]) {
    let bodies: Vec<i32> = p.rigid_bodies.iter().map(|body| body.bone).collect();
    let joints: Vec<i32> = p.joints.iter().map(|joint| joint.body_b).collect();
    for body in &mut p.rigid_bodies {
        if usize::try_from(body.bone).map_or(true, |bone| bone >= pose.skin.len()) {
            body.bone = 0;
        }
    }
    p.joints.iter_mut().for_each(|joint| joint.body_b = joint.body_a);
    pose::bake(p, pose, posed);
    p.rigid_bodies.iter_mut().zip(bodies).for_each(|(body, bone)| body.bone = bone);
    p.joints.iter_mut().zip(joints).for_each(|(joint, body)| joint.body_b = body);
}

/// Обнуляется ли морф перед пересчётом: морфы вершин и всё, что ведёт к другим морфам.
fn melts(morph: &pmx::Morph) -> bool {
    matches!(morph.offsets, MorphOffsets::Vertex(_) | MorphOffsets::Group(_) | MorphOffsets::Flip(_))
}

/// Модель в показанной позе с обнулёнными морфами вершин; сами эти морфы пересчитаны под новую позу.
/// `step` узнаёт, сколько морфов готово, и отвечает, продолжать ли.
fn normalized(source: &Pmx, pose: &Pose, led: &Led, least: f32, step: impl Fn(usize) -> bool) -> Option<Pmx> {
    let mut bare = pose.clone();
    for (weight, _) in bare.morph_weights.iter_mut().zip(&source.morphs).filter(|(_, m)| melts(m)) {
        *weight = 0.0;
    }
    let rest = pmx_anim::deform(source, &bare);
    let mut out = source.clone();
    let mut posed = rest.clone();
    for (vertex, now) in &led.soft {
        posed[*vertex] = *now;
    }
    bake(&mut out, &bare, &posed);
    led.put(&mut out, &bare);
    for (index, morph) in source.morphs.iter().enumerate() {
        if !step(index) {
            return None;
        }
        let MorphOffsets::Vertex(rows) = &morph.offsets else { continue };
        let mut one = bare.clone();
        if let Some(weight) = one.morph_weights.get_mut(index) {
            *weight = 1.0;
        }
        let moved = pmx_anim::deform(source, &one);
        let mut seen = std::collections::BTreeSet::new();
        let rows = rows.iter().map(|row| row.vertex as usize).filter(|v| *v < moved.len() && seen.insert(*v));
        let offsets = rows
            .filter_map(|v| {
                let by = Vec3::from(moved[v].position) - Vec3::from(rest[v].position);
                (by.length() > least).then(|| pmx::VertexOffset { vertex: v as u32, offset: by.into() })
            })
            .collect();
        out.morphs[index].offsets = MorphOffsets::Vertex(offsets);
    }
    step(source.morphs.len()).then_some(out)
}

// ───────────────────────────── главное окно ─────────────────────────────

impl App {
    pub(super) fn next_serial(&self) -> u64 {
        static SERIAL: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        SERIAL.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    }

    /// Открыто ли окно «Трансформации».
    pub fn is_transforming(&self) -> bool {
        self.transform.as_ref().and_then(|child| child.stage.as_ref()).is_some_and(|s| s.shown)
    }

    /// Приложение внутри окна «Трансформации».
    pub fn transform(&self) -> Option<&App> {
        self.transform.as_deref()
    }

    pub fn transform_mut(&mut self) -> Option<&mut App> {
        self.transform.as_deref_mut()
    }

    /// Окно «Трансформации», хотя бы и спрятанное.
    pub(super) fn transform_app(&mut self) -> &mut App {
        self.transform.get_or_insert_with(|| {
            let mut child = App::blank(self.gpu.clone(), Launch::default(), self.settings.clone());
            child.settings.recent.clear();
            child.enter_look();
            child.view.kinds = [false, false, true, false, false];
            child.view.main = Tab::Bones;
            child.view.tool = SelectTool::Ring;
            child.tab = Tab::Bones;
            child.old.handle.size = 0.7;
            child.old.turn_rows = 0;
            // Параметры главного окна сюда не переходят: у этого свои, и хранит оно их в своём файле.
            let usual = crate::settings::Display { marks: false, ..crate::settings::Display::classic() };
            *child.settings.show_mut() = usual;
            (child.show_grid, child.show_edges) = (true, true);
            let stage = Stage { bounds: self.bounds[2], ..Stage::default() };
            child.settings.gravity = stage.form.pull_down();
            child.stage = Some(Box::new(stage));
            child.data_folder = self.data_folder.clone();
            child.take_own_look(self.data_folder.as_deref(), vdt::TRANSFORM_FILE);
            if let Some(model) = &self.model {
                child.copy_model(model, true);
            }
            Box::new(child)
        })
    }

    /// Показать окно «Трансформации» или спрятать его: поза при этом остаётся.
    pub(super) fn toggle_transform(&mut self) {
        if self.model.is_none() {
            return;
        }
        self.transform_app();
        if let Some((child, model)) = self.transform.as_mut().zip(self.model.as_ref())
            && child.stage.as_ref().is_some_and(|s| !s.shown)
            && child.model.as_ref().is_none_or(|m| m.serial != model.serial)
        {
            // Модель, открытую, пока окно было спрятано, PMX Editor новой не считает.
            child.copy_model(model, child.model.is_none());
        }
        if let Some(stage) = self.transform.as_mut().and_then(|child| child.stage.as_mut()) {
            stage.shown ^= true;
            stage.clock = 0.0;
        }
        if let Some(child) = self.transform.as_mut().filter(|child| !child.stage.as_ref().is_some_and(|s| s.shown)) {
            child.shut_windows();
        }
    }

    pub(super) fn transform_window(&mut self, ctx: &egui::Context) {
        if !self.legacy() {
            self.transform = None;
        }
        let Some(mut child) = self.transform.take() else { return };
        if !child.stage.as_ref().is_some_and(|s| s.shown) || self.model.is_none() {
            self.transform = Some(child);
            return;
        }
        child.settings.one_window = self.settings.one_window;
        child.take_habits(&self.settings.habits);
        child.settings.language.clone_from(&self.settings.language);
        sabi_ui::classic::set_mark(ctx, 1);
        child.stage_window(ctx, self);
        child.dialogs_ui(ctx, stage_window_id());
        crate::pane::owned(ctx, Some(stage_window_id()));
        child.send_ui(ctx);
        child.stage_dialogs(ctx);
        child.messages_ui(ctx);
        sabi_ui::classic::set_mark(ctx, 0);
        let wishes = child.stage.as_mut().map(|s| std::mem::take(&mut s.wishes)).unwrap_or_default();
        if let Some((text, at)) = child.notice.take() {
            self.notice = Some((text, at));
        }
        self.transform = Some(child);
        wishes.into_iter().for_each(|wish| self.grant_wish(wish));
    }

    fn grant_wish(&mut self, wish: Wish) {
        match wish {
            Wish::Select(list, found) => {
                self.select_many(list, &found);
                self.reveal = true;
            }
            Wish::Mesh(vertices, faces) => {
                self.pick_vertices(vertices);
                if let Some(model) = &mut self.model {
                    model.choose_faces(faces);
                }
            }
            Wish::Morph(morph) => {
                let Some(model) = &mut self.model else { return };
                model.doc.edit("Морф из позы", Sections::MORPHS, |p| form::morph::add_morph(p, morph));
                model.reconcile();
            }
            Wish::Replace(next) => {
                let Some(model) = &mut self.model else { return };
                model.doc.edit("Установить текущую позу", Sections::ALL, |p| *p = *next);
                model.reconcile();
            }
            Wish::Archive(pmx, anchors, path) => self.archive_put(*pmx, anchors, path),
            Wish::Import(paths) => self.import_files(paths, false),
            Wish::Touch(path) => self.touch(&path),
        }
    }
}

// ───────────────────────────── само окно ─────────────────────────────

impl App {
    pub(super) fn st(&mut self) -> &mut Stage {
        self.stage.get_or_insert_default()
    }

    /// Снять копию модели главного окна. Поза остаётся, если кости те же. `anew` — другую модель
    /// встречают как открытую заново: рамки свёрнуты, поз в «PoseSlider» нет.
    pub(super) fn copy_model(&mut self, from: &OpenModel, anew: bool) {
        let mut twin = from.twin(&self.renderer, &self.gpu);
        let bones = twin.doc.pmx().bones.len();
        let same = self.model.as_ref().is_some_and(|m| m.serial == from.serial);
        if let Some(have) = self.model.take().filter(|_| same) {
            let count = have.morph_weights.len().min(twin.morph_weights.len());
            twin.morph_weights[..count].copy_from_slice(&have.morph_weights[..count]);
            if have.doc.pmx().bones.len() == bones {
                twin.selection = have.selection;
            } else if let Some(playback) = &mut self.playback {
                playback.hand.clear_all();
                playback.driven.clear();
                self.pose_history = Default::default();
            }
            if have.morph_weights.len() != twin.morph_weights.len() {
                self.pose_history = Default::default();
            }
        }
        if !same && anew && self.st().form.auto {
            self.st().form.refresh();
        }
        twin.reconcile();
        self.renew_poses(twin.doc.pmx(), !same && anew);
        self.model = Some(twin);
        self.restage();
        self.st().copied = (from.serial, from.doc.revision());
    }

    /// Начать позу заново: модель в окне сменилась.
    pub(super) fn restage(&mut self) {
        let bones = self.model.as_ref().map_or(0, |m| m.doc.pmx().bones.len());
        self.enter_pose();
        if let Some(playback) = &mut self.playback {
            (playback.rig, playback.physics, playback.soft, playback.shown) = (None, None, None, None);
            playback.pose = None;
        }
        self.points_key = None;
        let stage = self.st();
        stage.ik_off.resize(bones, false);
        stage.ik_turns.clear();
        stage.led.clear();
        stage.led_ik.clear();
        stage.key = None;
        stage.unlock = false;
        stage.form.stale |= stage.form.auto;
        stage.form.follow = true;
        if self.old.handle.at.is_some() && self.playback.as_ref().is_some_and(|p| p.bones.len() != bones) {
            self.old.handle.at = None;
        }
    }

    fn stage_window(&mut self, ctx: &egui::Context, main: &App) {
        // Пока окно открыто, его размер меняют только рукой и кнопкой «<<».
        let size = self.st().bounds.sizes[0];
        let level = if self.st().on_top { egui::WindowLevel::AlwaysOnTop } else { egui::WindowLevel::Normal };
        let mut builder = egui::ViewportBuilder::default()
            .with_title(t!("Трансформации"))
            .with_inner_size(size)
            .with_min_inner_size([420.0, 360.0])
            .with_window_level(level);
        if let Some(frame) = ctx.input(|i| i.viewport().outer_rect) {
            crate::pane::owned(ctx, None);
            let first = || frame.left_top() + egui::vec2(60.0, 60.0);
            builder = builder.with_position(crate::pane::place(ctx, stage_window_id(), first));
        }
        let closed = ctx.show_viewport_immediate(stage_window_id(), builder, |ui, class| {
            let ctx = ui.ctx().clone();
            crate::pane::settle(&ctx);
            crate::pane::lead(&ctx, self.view_rules());
            let inside = class == egui::ViewportClass::EmbeddedWindow;
            let focused = inside || ctx.input(|i| i.viewport().focused.unwrap_or(false));
            if inside {
                let s = self.st();
                ui.set_min_size(SIZE - egui::vec2(if s.wide { 0.0 } else { fields::WIDTH }, 0.0));
            }
            self.st().bounds.measure(&ctx);
            // Правки главного окна доходят сюда, когда в это окно переходят.
            if let Some(model) = main.model.as_ref().filter(|m| focused && self.st().copied != (m.serial, m.doc.revision())) {
                self.copy_model(model, true);
            }
            if focused && !self.waits_answer() {
                self.stage_input(&ctx, inside);
            }
            self.view_focus = true;
            self.track_pose(&ctx);
            self.sync_model(&ctx);
            self.update_stage(&ctx);
            self.update_points();
            self.update_bones();
            self.stage_panels(ui);
            egui::CentralPanel::no_frame().show(ui, |ui| self.viewport_ui(ui));
            self.paint_counter(ui);
            self.hold_window(&ctx);
            // Клавиши слышит то окно, в котором щёлкнули последним.
            if ctx.input(|i| i.pointer.any_pressed()) {
                let over = ctx.input(|i| i.pointer.interact_pos()).is_some_and(|at| ui.min_rect().contains(at));
                self.st().form.keys = over;
            }
            ctx.input(|i| i.viewport().close_requested()) && !inside
        });
        self.st().bounds.settle(ctx, stage_window_id());
        // Пока пересчитывают морфы, окно не закрывается.
        if closed && self.st().recount.is_none() {
            self.st().shown = false;
            self.shut_windows();
        }
    }

    /// Закрыть вместе с окном его параметры, маскировку, физику и список движений: сами они
    /// больше не откроются. Остальные окна вернутся, когда вернётся это.
    fn shut_windows(&mut self) {
        (self.dialogs.display, self.dialogs.mask) = (false, false);
        self.close_old_shadow();
        let s = self.st();
        (s.form.physics, s.form.motions) = (false, false);
        s.bounds.hide();
    }

    /// Файлы, брошенные в окно. Смотрят только на первый: чужое целиком уходит главному окну.
    pub fn stage_drop(&mut self, paths: Vec<PathBuf>) {
        let Some(first) = paths.first() else { return };
        let is = |end: &str| first.extension().is_some_and(|e| e.eq_ignore_ascii_case(end));
        if is("vpd") {
            self.load_pose(first.clone());
        } else if is("vmd") {
            self.drop_motion(first.clone());
        } else {
            self.st().wishes.push(Wish::Import(paths));
        }
    }

    /// Клавиши окна и файлы, которые в него бросили.
    fn stage_input(&mut self, ctx: &egui::Context, inside: bool) {
        let dropped: Vec<PathBuf> =
            if inside { Vec::new() } else { ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_owned()).collect()) };
        self.stage_drop(dropped);
        if self.st().form.pasting {
            let taken = ctx.input_mut(|i| {
                let at = i.events.iter().position(|e| matches!(e, egui::Event::Paste(_)))?;
                Some(i.events.remove(at))
            });
            if let Some(egui::Event::Paste(text)) = taken {
                self.st().form.pasting = false;
                self.paste_pose(&text);
            }
        }
        if ctx.text_edit_focused() || egui::Popup::is_any_open(ctx) || (inside && !self.st().form.keys) {
            return;
        }
        let mut hit = Vec::new();
        for (_, items) in MENU.iter().chain(SIDE) {
            each(items, &mut |keys, act| {
                if let Some((modifiers, key)) = commands::parse_keys(keys)
                    && screen::pressed(ctx, modifiers, key)
                {
                    hit.push(act);
                }
            });
        }
        for act in hit {
            if self.stage_state(act).1 {
                self.stage_do(act, ctx);
            }
        }
        self.numpad_keys(ctx);
        self.plain_view_keys(ctx);
        use egui::Key as K;
        let plain = |key| ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, key));
        if plain(K::H) {
            self.toggle_handle();
        }
        for (key, act) in [(K::P, Act::Play), (K::M, Act::Motion), (K::Escape, Act::ResetAll)] {
            if plain(key) {
                self.stage_do(act, ctx);
            }
        }
    }

    /// Включён ли пункт и можно ли его нажать.
    fn stage_state(&self, act: Act) -> (Option<bool>, bool) {
        let Some(s) = &self.stage else { return (None, false) };
        let habits = &self.settings.habits;
        let on = match act {
            Act::KeepBone => self.old.keep_bones,
            Act::Sync => s.sync,
            Act::Centre => s.centre,
            Act::KeepIk => !s.reset_ik,
            Act::SkipIk => s.skip_ik,
            Act::SdefScale => s.sdef_scale,
            Act::VpdMorphs => s.vpd_morphs,
            Act::Play => s.play,
            Act::Fps(fast) => s.fps60 == fast,
            Act::ShowFps => s.show_fps,
            Act::ShowTime => s.show_time,
            Act::Physics => s.physics,
            Act::AutoPhysics => s.auto_physics,
            Act::Motion => s.motion,
            Act::Exclude => s.exclude,
            Act::Follow => habits.view_follow,
            Act::Inside => habits.view_inside,
            Act::Anchors => self.anchors.show,
            Act::Panels => s.panels,
            Act::OnTop => s.on_top,
            Act::ListsAuto => s.form.auto,
            Act::ListsRest => s.form.rest,
            Act::PhysicsWindow => s.form.physics,
            Act::Motions => s.form.motions,
            Act::Mask => self.dialogs.mask,
            Act::Send => self.send.shown,
            Act::Poses => self.dialogs.poses,
            Act::Morphs => self.dialogs.morphs,
            Act::Undo => return (None, self.undo_name().is_some()),
            Act::Redo => return (None, self.redo_name().is_some()),
            // В PMX Editor этот пункт серый всегда.
            Act::AboutVertex => return (None, false),
            _ => return (None, true),
        };
        (Some(on), true)
    }

    pub(super) fn stage_do(&mut self, act: Act, ctx: &egui::Context) {
        match act {
            Act::Save => self.save_posed(),
            Act::SaveAs => {
                if let Some(path) = self.posed_path() {
                    self.save_normalized(path);
                }
            }
            Act::Push => {
                if let Some(pmx) = self.posed_model() {
                    self.push_posed(pmx);
                }
            }
            Act::PushAs => self.ask_least(|a, least| a.recount(least, App::push_posed)),
            Act::Settle => self.ask_least(|a, least| {
                a.recount(least, |a, pmx| {
                    a.st().wishes.push(Wish::Replace(Box::new(pmx)));
                    a.reset_pose(true);
                });
            }),
            Act::Refresh => self.st().key = None,
            Act::Undo => self.undo(),
            Act::Redo => self.redo(),
            Act::KeepBone => self.old.keep_bones ^= true,
            Act::Sync => self.st().sync ^= true,
            Act::SendSelection => self.send_selection(),
            Act::Centre => self.st().centre ^= true,
            Act::KeepIk => {
                let s = self.st();
                s.reset_ik ^= true;
            }
            Act::SkipIk => self.st().skip_ik ^= true,
            Act::SdefScale => self.st().sdef_scale ^= true,
            Act::AddMorph => self.pose_to_morph(ctx),
            Act::MorphToPose => self.morphs_to_pose(ctx),
            Act::CopyPose => {
                // «Расширенный формат» — только о файлах: в буфере морфы есть всегда.
                if let Some(vpd) = self.current_vpd() {
                    ctx.copy_text(vpd.to_text());
                }
            }
            Act::PastePose => {
                // Текст из буфера придёт следующим кадром.
                self.st().form.pasting = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaste);
            }
            Act::SaveVpd => {
                let still = self.stage_vpd().is_none_or(|vpd| vpd.bones.is_empty());
                if still {
                    self.confirm(t!("Изменённых костей нет. Всё равно сохранить?"), ctx, |a, _| {
                        a.save_vpd()
                    });
                } else {
                    self.save_vpd();
                }
            }
            Act::VpdMorphs => self.st().vpd_morphs ^= true,
            Act::LoadVpd => self.open_pose_dialog(),
            Act::Play => {
                let s = self.st();
                s.play ^= true;
                if s.auto_physics {
                    // Каждый запуск ставит тела по позе, даже если физику включили раньше.
                    (s.physics, s.again) = (s.play, true);
                }
                (s.clock, s.frames, s.longest) = (0.0, (0, None, 0.0), 0.0);
            }
            Act::Fps(fast) => self.st().fps60 = fast,
            Act::ShowFps => {
                // Вместе со счётчиком всегда включается и время прорисовки.
                let s = self.st();
                (s.show_fps, s.show_time) = (!s.show_fps, true);
            }
            Act::ShowTime => self.st().show_time ^= true,
            Act::Physics => self.switch_physics(),
            Act::PhysicsWindow => self.st().form.physics ^= true,
            Act::AutoPhysics => self.st().auto_physics ^= true,
            Act::Motion => {
                self.first_clips();
                self.st().motion ^= true;
            }
            Act::Exclude => self.st().exclude ^= true,
            Act::Next => self.st().step = true,
            Act::Rewind => {
                let s = self.st();
                s.time = 0;
            }
            Act::Motions => {
                self.first_clips();
                self.st().form.motions ^= true;
            }
            Act::Display => self.dialogs.display ^= true,
            Act::AboutOrigin => self.old.turn_about = Vec3::ZERO,
            Act::AboutVertex => {}
            Act::AboutBone => {
                if let Some(at) = self.stage_bone_at() {
                    self.old.turn_about = at;
                }
            }
            Act::Mask => self.dialogs.mask ^= true,
            Act::Send => self.send.shown ^= true,
            Act::Poses => self.dialogs.poses ^= true,
            Act::Morphs => self.dialogs.morphs ^= true,
            Act::Follow => self.settings.habits.view_follow ^= true,
            Act::Inside => self.settings.habits.view_inside ^= true,
            Act::Anchors => self.anchors.show = !self.anchors.show && self.has_anchors(),
            Act::Panels => self.st().panels ^= true,
            Act::OnTop => self.st().on_top ^= true,
            Act::ResetBones => self.reset_bones(),
            Act::ResetMorphs => {
                if let Some(model) = &mut self.model {
                    model.morph_weights.fill(0.0);
                }
                self.st().led.clear();
            }
            Act::ResetAll => {
                self.reset_pose(true);
                self.st().led.clear();
            }
            Act::ListsFresh => self.st().form.refresh(),
            Act::ListsAuto => self.st().form.auto ^= true,
            Act::ListsRest => {
                let form = &mut self.st().form;
                (form.rest, form.stale) = (!form.rest, true);
            }
            Act::ListsOpen => self.st().form.open_all(),
            Act::Mirror => self.mirror_bone(ctx),
            Act::MorphsFromMotion => self.take_morphs(),
        }
    }

    fn stage_menu(&mut self, ui: &mut egui::Ui, menu: &'static [(&'static str, &'static [Item])]) {
        egui::MenuBar::new().ui(ui, |ui| {
            for (title, items) in menu {
                let (name, key) = split(title);
                let shown = ui.menu_button(titled(name, key, Color32::BLACK), |ui| self.stage_items(ui, items));
                let told = t!("Трансформации: {}", name);
                shown.response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, told.as_str()));
                if key.is_some_and(|k| ui.input_mut(|i| i.consume_key(egui::Modifiers::ALT, k))) {
                    egui::Popup::open_id(ui.ctx(), egui::Popup::default_response_id(&shown.response));
                }
            }
        });
    }

    fn stage_items(&mut self, ui: &mut egui::Ui, items: &'static [Item]) {
        ui.spacing_mut().item_spacing.y = 0.0;
        let ctx = ui.ctx().clone();
        for item in items {
            match item {
                Line => drop(ui.separator()),
                Do(label, keys, act) => {
                    let (on, enabled) = self.stage_state(*act);
                    if menu_row(ui, label, keys, on, enabled).clicked() {
                        ui.close();
                        self.stage_do(*act, &ctx);
                    }
                }
                Sub(label, inner) => {
                    let row = menu_row(ui, label, SUBMENU, None, true);
                    egui::containers::menu::SubMenu::new().show(ui, &row, |ui| self.stage_items(ui, inner));
                }
            }
        }
    }

    fn stage_button(&mut self, ui: &mut egui::Ui, face: Face, tip: &'static str, act: Act) {
        let (on, enabled) = self.stage_state(act);
        let tip = crate::i18n::tr(tip);
        if flat_button(ui, face, &t!("Трансформации: {}", tip), tip, on.unwrap_or(false), enabled).clicked() {
            self.stage_do(act, &ui.ctx().clone());
        }
    }

    fn stage_strip(&mut self, ui: &mut egui::Ui) {
        strip(ui, |ui| {
            word(ui, t!("Выделение:"));
            for (at, (letter, tip)) in KINDS.into_iter().enumerate() {
                let (tip, on) = (crate::i18n::tr(tip), self.view.kinds[at]);
                if flat_button(ui, Face::Text(crate::i18n::tr(letter)), &t!("Трансформации: {}", tip), tip, on, true).clicked()
                {
                    self.set_old_kind(at, !on);
                }
            }
            edge(ui);
            word(ui, t!("Инструмент:"));
            for (tool, sign, tip) in TOOLS {
                let (tip, on) = (crate::i18n::tr(tip), self.view.tool == tool);
                if flat_button(ui, Face::Text(sign), &t!("Трансформации: {}", tip), tip, on, true).clicked() {
                    self.set_old_tool(tool);
                }
            }
            edge(ui);
            word(ui, t!("Операция:"));
            for (letter, tip, act) in [
                (t!("О"), "Отправить в MMD", Act::Send),
                (t!("П"), "Регулятор поз", Act::Poses),
                (t!("М"), "Регуляторы морфа", Act::Morphs),
            ] {
                self.stage_button(ui, Face::Text(letter), tip, act);
            }
            edge(ui);
            word(ui, t!("Режим:"));
            self.stage_button(ui, Face::Icon(Icon::Play), "Воспроизведение", Act::Play);
            self.stage_button(ui, Face::Text(t!("Ф")), "Физика", Act::Physics);
            self.stage_button(ui, Face::Text(t!("Д")), "Движения", Act::Motion);
            edge(ui);
            let tip = t!("Манипулятор");
            if flat_button(ui, Face::Sign(12), &t!("Трансформации: {}", tip), tip, self.view.gizmo, true).clicked() {
                self.toggle_handle();
            }
        });
    }

    fn stage_panels(&mut self, ui: &mut egui::Ui) {
        let frame = egui::Frame::new().fill(ui.visuals().panel_fill);
        egui::Panel::top("трансформации: меню").frame(frame).show(ui, |ui| {
            self.stage_menu(ui, MENU);
            if self.st().panels {
                self.stage_strip(ui);
            }
        });
        if self.st().panels {
            self.settings.show_view_tools = true;
            egui::Panel::bottom("трансформации: показ").frame(frame).show(ui, |ui| self.legacy_view_bottom(ui));
        }
        if self.st().wide {
            let widest = (ui.available_width() - 1.0).max(fields::WIDTH);
            let side = egui::Panel::right("трансформации: поля").frame(frame).resizable(true);
            let side = side.default_size(fields::WIDTH).size_range(fields::WIDTH..=widest).show(ui, |ui| {
                self.stage_menu(ui, SIDE);
                strip(ui, |ui| {
                    self.stage_button(ui, Face::Text("<<"), "Отменить", Act::Undo);
                    self.stage_button(ui, Face::Text(">>"), "Вернуть", Act::Redo);
                    edge(ui);
                    self.stage_button(ui, Face::Text(t!("Сброс:")), "Сбросить всё", Act::ResetAll);
                    self.stage_button(ui, Face::Text(t!("Кости")), "Сброс костей", Act::ResetBones);
                    self.stage_button(ui, Face::Text(t!("Морф")), "Сбросить морф", Act::ResetMorphs);
                    edge(ui);
                    self.stage_button(ui, Face::Text(t!("Отразить позу")), "Отразить позу на парную кость", Act::Mirror);
                });
                self.stage_fields(ui);
            });
            self.st().side = side.response.rect.width();
        }
    }

    /// Кнопка, прячущая правую половину, и счётчик кадров поверх вида.
    fn paint_counter(&mut self, ui: &mut egui::Ui) {
        let view = self.view_rect;
        if !view.is_positive() {
            return;
        }
        let place = egui::Rect::from_min_size(view.right_bottom() - egui::vec2(27.0, 20.0), egui::vec2(26.0, 19.0));
        let wide = self.st().wide;
        let response = ui.interact(place, egui::Id::unique("правая половина"), egui::Sense::click());
        let line = egui::Stroke::new(1.0, Color32::from_gray(if response.hovered() { 90 } else { 170 }));
        ui.painter().rect(place, 0.0, Color32::from_rgb(230, 230, 255), line, egui::StrokeKind::Inside);
        let sign = if wide { "<<" } else { ">>" };
        ui.painter().text(place.center(), egui::Align2::CENTER_CENTER, sign, egui::FontId::proportional(11.5), Color32::BLACK);
        response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, !wide, t!("Скрыть правую панель")));
        if response.clicked() {
            self.st().wide ^= true;
            let by = if wide { -self.st().side } else { self.st().side };
            if let Some(size) = ui.input(|i| i.viewport().inner_rect).map(|r| r.size() + egui::vec2(by, 0.0)) {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::InnerSize(size));
            }
        }
        let Some(text) = self.stage_counter() else { return };
        let font = egui::FontId::proportional(14.0);
        ui.painter().text(view.min + egui::vec2(20.0, 20.0), egui::Align2::LEFT_TOP, text, font, Color32::from_rgb(255, 165, 0));
    }

    /// Счётчик кадров; пока движение включено, в нём есть и номер кадра, даже если движения нет.
    pub fn stage_counter(&self) -> Option<String> {
        let s = self.stage.as_deref().filter(|s| s.show_fps && s.play)?;
        let mut text = format!("FPS : {:.0}", s.frames.2);
        if s.show_time {
            text += &format!(" (max:{:.0}[ms])", s.longest * 1000.0);
        }
        if s.motion {
            text += &format!(" / Frame : {}", s.time / 2);
        }
        Some(text)
    }

    // ───────────────────────────── расчёт ─────────────────────────────

    /// Продвинуть время и пересчитать позу, если что-то изменилось.
    pub(super) fn update_stage(&mut self, ctx: &egui::Context) {
        if self.stage.as_ref().is_some_and(|s| s.play) {
            ctx.request_repaint();
        }
        self.pass_stage(ctx.input(|i| i.stable_dt).min(0.1));
    }

    /// Посчитать и показать позу; `passed` — сколько секунд прошло с прошлого раза.
    pub(super) fn pass_stage(&mut self, passed: f32) {
        let Some(mut stage) = self.stage.take() else { return };
        let ready = self.stage_pose(&mut stage, passed);
        self.stage = Some(stage);
        if let Some((pose, weights, passed)) = ready {
            self.show_posed(pose, passed, weights);
        }
    }

    /// Включить или выключить физику. Показанная поза не меняется до следующей правки или кадра, а включённые
    /// тела начинают с исходных мест модели и оттуда летят к позе.
    fn switch_physics(&mut self) {
        let s = self.st();
        s.physics ^= true;
        if s.physics {
            self.rebuild_physics();
        }
    }

    /// Построить мир физики заново: тела стоят на исходных местах модели и делают оттуда один шаг.
    /// Показанное не меняется.
    pub(super) fn rebuild_physics(&mut self) {
        let s = self.st();
        let (fit, pull) = (s.fit, s.pull);
        let Some((playback, model)) = self.playback.as_mut().zip(self.model.as_ref()) else { return };
        let (pmx, home) = (model.doc.pmx(), home_places(model.doc.pmx()));
        let mut world = new_world(pmx, &home, self.floor_enabled);
        world.set_gravity(self.settings.gravity);
        (world.fit, world.pull) = (fit, pull.then_some(2.0));
        world.advance(&home, 1.0 / 60.0);
        playback.physics = Some((world, model.doc.revision()));
    }

    /// Вернуть тела на исходные места модели и погасить их скорости. Показанное не меняется.
    pub(super) fn bodies_home(&mut self) {
        let Some((playback, model)) = self.playback.as_mut().zip(self.model.as_ref()) else { return };
        if let Some((world, _)) = &mut playback.physics {
            world.reset(&home_places(model.doc.pmx()));
        }
    }

    /// Поставить тела по показанной позе, вместе с тем, куда кости привела физика, и дать им осесть.
    /// Показанное не меняется. `hung` — ткань остаётся там, где висит, иначе и она встаёт в позу.
    pub(super) fn settle_bodies(&mut self, hung: bool) {
        let Some((playback, model)) = self.playback.as_mut().zip(self.model.as_ref()) else { return };
        let (pmx, revision) = (model.doc.pmx(), model.doc.revision());
        let shown = playback.pose.as_ref().map(|pose| pose.global.clone()).filter(|all| all.len() == pmx.bones.len());
        let bones = shown.unwrap_or_else(|| home_places(pmx));
        if playback.physics.as_ref().is_none_or(|(_, built)| *built != revision) {
            playback.physics = Some((new_world(pmx, &bones, self.floor_enabled), revision));
        }
        let Some((world, _)) = &mut playback.physics else { return };
        world.set_gravity(self.settings.gravity);
        (world.pull, world.pushes) = (None, Vec::new());
        if hung {
            world.reset_bodies(&bones)
        } else {
            world.reset(&bones)
        }
        settle(world, &bones);
    }

    /// Показана ли ткань такой, какой её оставил расчёт: не по костям и не из фикса.
    pub(super) fn cloth_hangs(&self) -> bool {
        self.stage.as_ref().is_some_and(|s| !s.cloth.is_empty() && s.fix.is_none())
    }

    /// Посчитать позу; `passed` — сколько секунд прошло с прошлого раза.
    pub(super) fn stage_pose(&mut self, s: &mut Stage, passed: f32) -> Option<(Pose, Vec<f32>, Option<f32>)> {
        let (playback, model) = (self.playback.as_mut()?, self.model.as_ref()?);
        let (pmx, revision) = (model.doc.pmx(), model.doc.revision());
        let count = pmx.bones.len();
        playback.hand.fit(pmx);
        playback.driven.resize(count, None);
        s.ik_off.resize(count, false);
        s.led.resize(pmx.morphs.len(), None);
        s.led_ik.resize(count, None);
        self.physics_enabled = s.physics;
        let edited = playback.rig.as_ref().is_none_or(|(_, built)| *built != revision);
        if edited {
            playback.rig = Some((Rig::new(pmx), revision));
        }
        let rate = if s.fps60 { 60.0 } else { 30.0 };
        let queue = std::mem::take(&mut s.queue);
        let mut ticks = usize::from(std::mem::take(&mut s.step)) + queue.len();
        if s.play {
            s.clock += passed * rate;
            let whole = s.clock.floor();
            s.clock -= whole;
            ticks += whole as usize;
            s.longest = s.longest.max(passed);
            s.frames.0 += u32::from(whole > 0.0);
            let since = s.frames.1.get_or_insert_with(Instant::now).elapsed().as_secs_f32();
            if since >= 1.0 {
                s.frames = (0, Some(Instant::now()), s.frames.0 as f32 / since);
            }
        }
        // Пока идёт воспроизведение, правка позы ждёт следующего кадра: лишний расчёт ускорил бы физику.
        if s.play && ticks == 0 && !edited && playback.pose.is_some() {
            return None;
        }
        let key = Key {
            touches: playback.touches,
            shifts: playback.hand.shifts().to_vec(),
            weights: model.morph_weights.clone(),
            sdef_scale: s.sdef_scale,
            revision,
        };
        if ticks == 0 && s.lead && s.physics {
            return None;
        }
        if ticks == 0 && !s.again && playback.pose.is_some() && s.key.as_ref() == Some(&key) {
            return None;
        }
        // На паузе каждая правка позы ведёт движение на шаг вперёд.
        let nudged = !s.play && s.key.as_ref().is_some_and(|old| key.posed_since(old));
        s.key = Some(key);
        // Движение проигрывателя не считает такие IK и без физики.
        let skips = s.skip_ik && (s.physics || (s.lead && s.posing.is_none()));
        let skipped: Vec<usize> = if skips {
            (0..count).filter(|b| pmx.bones[*b].flags.contains(pmx::BoneFlags::IK) && led_by_physics(pmx, *b)).collect()
        } else {
            Vec::new()
        };
        // Движение без последних своих ключей здесь короче: костей и морфов, о которых они, в модели нет.
        let last = s.clip.as_ref().filter(|_| s.motion && !s.lead && !s.held).map(|motion| motion.last_frame_of(pmx) * 2);
        let tracks = first_named(pmx.bones.iter().map(|b| b.name.as_str()));
        let mut ready = None;
        for tick in 0..ticks.clamp(1, 4) {
            let (mut again, home) = (std::mem::take(&mut s.again), std::mem::take(&mut s.home));
            s.time = queue.get(tick).copied().unwrap_or(s.time);
            if last.is_some_and(|last| s.time > last) {
                // Новый круг: тела встают по первому его кадру.
                (s.time, again) = (0, true);
            }
            let motion = if s.lead { s.own.as_ref() } else { s.clip.as_deref() }.filter(|_| s.motion);
            let leads = s.posing.is_some() || motion.is_some();
            if let Some(posing) = &s.posing {
                for (driven, shift) in playback.driven.iter_mut().zip(&posing.bones) {
                    *driven = Some(*shift);
                }
                for (led, weight) in s.led.iter_mut().zip(&posing.morphs) {
                    *led = Some(*weight);
                }
            } else if let Some(motion) = motion.filter(|_| !s.held) {
                let frame = s.time as f32 / 2.0;
                for (index, track) in tracks.iter().enumerate() {
                    // Кость, у которой нет ключей, движение ставит на место.
                    let shift = track.and_then(|track| motion.bone(track, frame)).map_or_else(BoneShift::default, |now| BoneShift {
                        scale: Vec3::ONE,
                        rotation: now.rotation,
                        translation: now.translation,
                    });
                    playback.lead(index, shift, s.exclude);
                    let Some(track) = track else { continue };
                    if !s.lead {
                        if let Some(on) = motion.ik_switch(track, frame) {
                            s.ik_off[index] = !on;
                        }
                    } else if let Some(on) = motion.ik_key(track, frame).filter(|on| s.led_ik[index] != Some(*on)) {
                        // Между ключами IK остаётся таким, каким его сделали в окне «Настройки ИК».
                        (s.led_ik[index], s.ik_off[index]) = (Some(on), !on);
                    }
                }
                for (led, track) in s.led.iter_mut().zip(first_named(pmx.morphs.iter().map(|m| m.name.as_str()))) {
                    *led = track.and_then(|track| motion.morph(track, frame));
                }
                if (ticks > 0 || nudged) && !s.lead {
                    s.time += if s.fps60 { 1 } else { 2 };
                }
            }
            let mut ik_off = s.ik_off.clone();
            skipped.iter().for_each(|b| ik_off[*b] = true);
            let shifts = playback.shifts(count);
            // Пока движение ведёт, ползунок действует, только если он сдвинут и такие морфы исключены.
            let weights: Vec<f32> = model
                .morph_weights
                .iter()
                .zip(&s.led)
                .map(|(own, led)| if !leads || (s.exclude && *own != 0.0) { *own } else { led.unwrap_or(0.0) })
                .collect();
            let ik_from: &[Quat] = if s.reset_ik { &[] } else { &s.ik_turns };
            let (rig, _) = playback.rig.as_ref()?;
            let inputs = Inputs { shifts: &shifts, ik_from, morphs: &weights, ik_off: &ik_off, editor: true, ..Inputs::default() };
            let mut staged = rig.begin_with(pmx, &inputs);
            let mut passed = None;
            s.cloth.clear();
            // Фикс другого движения бывает короче: дальше стоит его последний кадр.
            if let Some(frame) = s.fix.as_ref().and_then(|fix| fix.0.get(s.time as usize).or(fix.0.last())) {
                for (bone, (at, turn)) in frame.iter().enumerate().take(count) {
                    staged.set_global(bone, Mat4::from_rotation_translation(*turn, *at));
                }
                let cloth = s.fix.as_ref().filter(|_| s.drape).and_then(|fix| fix.1.get(s.time as usize).or(fix.1.last()));
                s.cloth.extend(cloth.into_iter().flatten());
            } else if s.physics {
                let bones = staged.globals();
                if playback.physics.as_ref().is_none_or(|(_, built)| *built != revision) {
                    playback.physics = Some((new_world(pmx, &bones, self.floor_enabled), revision));
                    again = true;
                }
                again &= !home;
                if let Some((world, _)) = &mut playback.physics {
                    world.set_gravity(self.settings.gravity);
                    (world.fit, world.pull) = (s.fit, None);
                    if home {
                        world.reset(&home_places(pmx));
                    }
                    if again {
                        // Пока тела встают на места, импульсные морфы их не толкают.
                        world.pushes = Vec::new();
                        // Тела встают по позе, посчитанной вовсе без физики, вместе с костями «после физики».
                        let own = if s.lead { &ik_off } else { &s.ik_off };
                        let bones = rig.begin_with(pmx, &Inputs { ik_off: own, ..inputs }).finished_globals();
                        world.reset(&bones);
                        // Проигрыватель даёт телам осесть, прежде чем показать первый кадр.
                        if s.lead {
                            settle(world, &bones);
                        }
                    } else {
                        passed = Some(1.0 / rate);
                    }
                    if !again || s.lead {
                        world.pull = s.pull.then_some(pmx_physics::FAR);
                        world.pushes = pmx_physics::pushes(pmx, staged.morph_weights());
                        world.advance(&bones, 1.0 / rate);
                    }
                    world.drive(&mut staged);
                    s.cloth = world.cloth();
                }
            }
            let mut pose = staged.finish();
            pose.sdef_scale = s.sdef_scale;
            // Вместе с поворотами звеньев тех IK, что считаются после физики.
            s.ik_turns = pose.ik_turns.clone();
            ready = Some((pose, weights, passed));
        }
        ready
    }

    // ───────────────────────────── мышь ─────────────────────────────

    /// Выбрать кость: здесь она всегда одна.
    pub(super) fn stage_pick(&mut self, bone: Option<usize>) {
        if self.selected(List::Bones) == bone && self.selected_all(List::Bones).len() == usize::from(bone.is_some()) {
            return;
        }
        self.select(List::Bones, bone);
        let stage = self.st();
        stage.form.reveal = true;
        stage.base = None;
        stage.unlock = false;
        // Снятый выбор главному окну не передаётся.
        if let Some(bone) = bone.filter(|_| stage.sync) {
            stage.wishes.push(Wish::Select(List::Bones, vec![bone]));
        }
    }

    /// Где сейчас стоит выбранная кость.
    pub(super) fn stage_bone_at(&self) -> Option<Vec3> {
        self.posed_bone(self.selected(List::Bones)?).map(Vec3::from)
    }

    pub(super) fn place_bone_handle(&mut self) {
        let place = || {
            let bone = self.selected(List::Bones).filter(|_| self.view.gizmo)?;
            let global = self.playback.as_ref()?.pose.as_ref()?.global.get(bone)?;
            let own = self.model.as_ref()?.doc.pmx().bones.get(bone)?;
            let stage = self.stage.as_ref()?;
            let grip =
                Grip { turn: turn_of(global) * own_axes(own), moves: own.flags.contains(pmx::BoneFlags::MOVABLE), centre: stage.centre };
            Some((global.w_axis.truncate(), grip))
        };
        let found = place();
        self.old.handle.at = found.map(|(at, _)| at);
        self.old.handle.grip = found.map(|(_, grip)| grip);
        if self.old.handle.held.is_none() {
            self.st().base = None;
        }
    }

    /// Поворот родителя кости в показанной позе.
    fn parent_turn(&self, bone: usize) -> Quat {
        let parent = self.model.as_ref().and_then(|m| usize::try_from(m.doc.pmx().bones.get(bone)?.parent).ok());
        let pose = self.playback.as_ref().and_then(|p| p.pose.as_ref());
        parent.and_then(|p| pose?.global.get(p)).map_or(Quat::IDENTITY, turn_of)
    }

    pub fn shift_of(&self, bone: usize) -> BoneShift {
        self.playback.as_ref().and_then(|p| p.shift(bone)).unwrap_or_default()
    }

    pub(super) fn put_shift(&mut self, bone: usize, shift: BoneShift) {
        if let Some(playback) = &mut self.playback {
            playback.put(bone, BoneShift { rotation: shift.rotation.normalize(), ..shift });
        }
    }

    /// Протяжка ручки.
    pub(super) fn pull_bone(&mut self, pull: BonePull, keep: bool) {
        let Some(bone) = self.selected(List::Bones) else { return };
        let Some(own) = self.model.as_ref().and_then(|m| m.doc.pmx().bones.get(bone)).cloned() else { return };
        match pull {
            BonePull::Carry(to) => self.carry_bone(to, keep),
            BonePull::Turn(axis, degrees) => {
                let pose = self.playback.as_ref().and_then(|p| p.pose.as_ref());
                let Some((whole, _)) = pose.and_then(|pose| pose.whole.get(bone)) else { return };
                // Ось — от полного поворота кости, вместе с влиянием, морфом и IK, а новый поворот идёт сразу после своего.
                let axis = whole.transform_vector3(own_axes(&own) * [Vec3::X, Vec3::Y, Vec3::Z][axis]).normalize_or_zero();
                if axis == Vec3::ZERO {
                    return;
                }
                let mut shift = self.shift_of(bone);
                shift.rotation = Quat::from_axis_angle(axis, degrees.to_radians()) * shift.rotation;
                self.put_shift(bone, shift);
            }
            BonePull::Slide(by) => {
                let parent = self.parent_turn(bone);
                let now = self.shift_of(bone);
                let (_, start, parent) = *self.st().base.get_or_insert((bone, now, parent));
                self.put_shift(bone, BoneShift { translation: start.translation + parent.inverse() * by, ..now });
            }
        }
    }

    /// Сдвиг, с которым кость встанет в точку `to`; её поворот остаётся как был. Полученное от влияния, морфа и
    /// физики в ручную позу не попадает. (PMX Editor клал туда всё, и у кости с влиянием оно копилось с каждым
    /// движением мыши: это его ошибка.)
    fn shifted_to(&self, bone: usize, to: Vec3) -> Option<BoneShift> {
        let pose = self.playback.as_ref()?.pose.as_ref()?;
        let bones = &self.model.as_ref()?.doc.pmx().bones;
        let parent = usize::try_from(bones.get(bone)?.parent).ok().filter(|p| *p < bones.len() && *p != bone);
        let (above, from) = parent.map_or((Mat4::IDENTITY, Vec3::ZERO), |p| (pose.global[p], bones[p].position.into()));
        let now = self.shift_of(bone);
        let given = pose.whole.get(bone)?.0.w_axis.truncate() - now.translation;
        let translation = above.inverse().transform_point3(to) - (Vec3::from(bones[bone].position) - from) - given;
        translation.is_finite().then_some(BoneShift { translation, ..now })
    }

    /// Поза кости, повёрнутой ещё и на `turn` в осях сцены. Ручной поворот стоит после поворотов родителя, IK и
    /// морфа, поэтому новый переводится в их оси. (PMX Editor этого не делал, и у повёрнутого предка кость уходила
    /// от мыши: это его ошибка.)
    fn turned_by(&self, bone: usize, turn: Quat) -> BoneShift {
        let pose = self.playback.as_ref().and_then(|p| p.pose.as_ref());
        let given = pose.and_then(|pose| Some(pose.whole.get(bone)?.1 * pose.morphed.get(bone)?.0)).unwrap_or_default();
        let axes = self.parent_turn(bone) * given;
        let now = self.shift_of(bone);
        BoneShift { rotation: axes.inverse() * turn * axes * now.rotation, ..now }
    }

    /// Привести кость в точку: сдвигом, а если ей нельзя — поворотом ближайшего предка, которому можно.
    pub(super) fn carry_bone(&mut self, to: Vec3, keep: bool) {
        use pmx::BoneFlags as F;
        let (Some(bone), Some(now)) = (self.selected(List::Bones), self.stage_bone_at()) else { return };
        let Some(model) = &self.model else { return };
        let bones = &model.doc.pmx().bones;
        if bones[bone].flags.contains(F::MOVABLE) {
            if let Some(shift) = self.shifted_to(bone, to) {
                self.put_shift(bone, shift);
            }
            return;
        }
        let mut at = bones[bone].parent;
        // Родители могут замкнуться в кольцо.
        for _ in 0..bones.len() {
            let Ok(index) = usize::try_from(at) else { return };
            let Some(parent) = bones.get(index) else { return };
            if !parent.flags.contains(F::ROTATABLE) || parent.flags.contains(F::FIXED_AXIS) {
                at = parent.parent;
                continue;
            }
            let Some(centre) = self.posed_bone(index).map(Vec3::from) else { return };
            let (from, into) = ((now - centre).normalize_or_zero(), (to - centre).normalize_or_zero());
            if from == Vec3::ZERO || into == Vec3::ZERO {
                return;
            }
            let turn = Quat::from_rotation_arc(from, into);
            let shift = self.turned_by(index, turn);
            if keep {
                let kept = self.turned_by(bone, turn.inverse());
                self.put_shift(bone, kept);
            }
            self.put_shift(index, shift);
            return;
        }
    }

    /// Сдвинуть или повернуть выбранную кость на столько: ось — 0, 1 или 2.
    pub(super) fn nudge_bone(&mut self, axis: usize, by: f32, turns: bool) {
        let Some(bone) = self.selected(List::Bones) else { return };
        let Some(own) = self.model.as_ref().and_then(|m| m.doc.pmx().bones.get(bone)) else { return };
        let fixed = own.flags.contains(pmx::BoneFlags::FIXED_AXIS).then(|| Vec3::from(own.fixed_axis).normalize_or_zero());
        let along = fixed.filter(|a| *a != Vec3::ZERO).unwrap_or([Vec3::X, Vec3::Y, Vec3::Z][axis]);
        let mut shift = self.shift_of(bone);
        if turns {
            // Новый поворот идёт после прежнего: вокруг осей, неподвижных относительно родителя.
            shift.rotation = Quat::from_axis_angle(along, by.to_radians()) * shift.rotation;
        } else {
            shift.translation += along * by;
        }
        self.put_shift(bone, shift);
    }

    // ───────────────────────────── действия ─────────────────────────────

    fn reset_bones(&mut self) {
        if let Some(playback) = &mut self.playback {
            playback.hand.clear_all();
            playback.driven.fill(None);
            playback.touches += 1;
        }
        self.st().ik_turns.clear();
    }

    fn send_selection(&mut self) {
        let Some(model) = &self.model else { return };
        let mesh = Wish::Mesh(model.selected_vertices(), model.chosen_faces());
        let lists = [List::Bones, List::Bodies, List::Joints].map(|list| (list, self.selected_all(list)));
        let wishes = &mut self.st().wishes;
        wishes.push(mesh);
        wishes.extend(lists.map(|(list, all)| Wish::Select(list, all)));
    }

    fn mirror_bone(&mut self, _ctx: &egui::Context) {
        let (Some(bone), Some(model)) = (self.selected(List::Bones), &self.model) else { return };
        if named_pair(model.doc.pmx(), bone).is_none() {
            self.error = Some(t!("Парная кость не найдена.").to_owned());
            return;
        }
        self.mirror_pose(true);
    }

    fn pose_to_morph(&mut self, ctx: &egui::Context) {
        let Some((playback, model)) = self.playback.as_ref().zip(self.model.as_ref()) else { return };
        let offsets: Vec<pmx::BoneOffset> = (0..model.doc.pmx().bones.len())
            .filter_map(|bone| {
                let s = playback.shift(bone)?;
                let moved = s.translation != Vec3::ZERO || s.rotation.w.abs() < 1.0 - 1e-7;
                moved.then(|| pmx::BoneOffset { bone: bone as i32, translation: s.translation.into(), rotation: s.rotation.into() })
            })
            .collect();
        if offsets.is_empty() {
            return self.result(t!("Нет сдвинутых костей, которые можно записать в морф."));
        }
        self.confirm(t!("Добавить морф кости из текущей позы?"), ctx, move |a, _| {
            let morphs = a.model.as_ref().map_or(&[][..], |m| &m.doc.pmx().morphs);
            let name = |n: usize| format!("{}{n}", t!("Новый морф"));
            let free = (1..).map(name).find(|name| morphs.iter().all(|m| m.name != *name));
            let morph = pmx::Morph {
                name: free.unwrap_or_default(),
                name_en: String::new(),
                panel: pmx::MorphPanel::Other,
                offsets: MorphOffsets::Bone(offsets),
            };
            a.st().wishes.push(Wish::Morph(morph));
        });
    }

    /// Действующие морфы костей и веса, с которыми они действуют.
    fn active_bone_morphs(&self) -> Vec<(usize, f32)> {
        let Some((pose, model)) = self.playback.as_ref().and_then(|p| p.pose.as_ref()).zip(self.model.as_ref()) else { return Vec::new() };
        let of_bones = |m: &pmx::Morph| matches!(m.offsets, MorphOffsets::Bone(_));
        let morphs = model.doc.pmx().morphs.iter().zip(&pose.morph_weights).enumerate();
        morphs.filter(|(_, (m, w))| of_bones(m) && **w != 0.0).map(|(i, (_, w))| (i, *w)).collect()
    }

    fn morphs_to_pose(&mut self, ctx: &egui::Context) {
        if self.active_bone_morphs().is_empty() {
            return self.result(t!("Нет действующих морфов костей."));
        }
        self.confirm(t!("Перенести действие морфов костей в обычную позу?"), ctx, |a, _| {
            a.melt_morphs()
        });
    }

    fn melt_morphs(&mut self) {
        let active = self.active_bone_morphs();
        let Some((playback, model)) = self.playback.as_mut().zip(self.model.as_mut()) else { return };
        let pmx = model.doc.pmx();
        let mut bones = HashSet::new();
        for (index, _) in &active {
            let MorphOffsets::Bone(rows) = &pmx.morphs[*index].offsets else { continue };
            bones.extend(rows.iter().filter_map(|row| usize::try_from(row.bone).ok()));
        }
        let morphed = playback.pose.as_ref().map(|pose| pose.morphed.clone()).unwrap_or_default();
        for (bone, (turn, by)) in morphed.into_iter().enumerate().filter(|(bone, _)| bones.contains(bone)) {
            let mut shift = playback.shift(bone).unwrap_or_default();
            shift.rotation = (turn * shift.rotation).normalize();
            shift.translation += by;
            playback.put(bone, shift);
        }
        let gone = |m: i32| active.iter().any(|(i, _)| *i as i32 == m);
        for (index, morph) in pmx.morphs.iter().enumerate() {
            let through = matches!(&morph.offsets, MorphOffsets::Group(rows) if rows.iter().any(|r| gone(r.morph)));
            if (gone(index as i32) || through)
                && let Some(weight) = model.morph_weights.get_mut(index)
            {
                *weight = 0.0;
            }
        }
    }

    pub(super) fn stage_vpd(&self) -> Option<Vpd> {
        let mut vpd = self.current_vpd()?;
        if !self.stage.as_ref()?.vpd_morphs {
            vpd.morphs.clear();
        }
        Some(vpd)
    }

    fn paste_pose(&mut self, text: &str) {
        // Чужой текст в буфере — не ошибка.
        if let Some(vpd) = Vpd::from_text_loosely(text) {
            self.put_vpd(&vpd, t!("буфер обмена").to_owned());
        }
    }

    fn save_vpd(&mut self) {
        let Some(path) = self.vpd_files().save_file() else { return };
        if let Some(vpd) = self.stage_vpd()
            && let Err(e) = std::fs::write(&path, vpd.to_bytes())
        {
            self.error = Some(t!("не удалось сохранить позу: {}", e));
        }
    }

    /// Морфы нынешнего кадра движения становятся поставленными рукой.
    fn take_morphs(&mut self) {
        let Some((stage, model)) = self.stage.as_ref().zip(self.model.as_mut()) else { return };
        let Some(motion) = &stage.clip else { return };
        let frame = stage.time as f32 / 2.0;
        let tracks = first_named(model.doc.pmx().morphs.iter().map(|m| m.name.as_str()));
        for (weight, track) in model.morph_weights.iter_mut().zip(tracks) {
            *weight = track.and_then(|track| motion.morph(track, frame)).unwrap_or(0.0);
        }
    }

    /// Прочитать файл строки списка, если его ещё не читали.
    pub(super) fn read_clip(&mut self, at: usize) {
        let Some(clip) = self.st().clips.get_mut(at).filter(|clip| clip.read.is_none()) else { return };
        let vmd = std::fs::read(&clip.path).map_err(|e| e.to_string()).and_then(|b| Vmd::from_bytes(&b).map_err(|e| e.to_string()));
        let count = |n: Option<usize>| n.unwrap_or(0).to_string();
        clip.read = Some(vmd.map(|vmd| ReadClip {
            motion: std::rc::Rc::new(Motion::for_editor(&vmd)),
            moves: !vmd.bones.is_empty() || !vmd.morphs.is_empty(),
            about: [
                if vmd.model_name.len() < 20 { "1.0 (MMD2)" } else { "2.0 (MMD3)" }.to_owned(),
                vmd.bones.len().to_string(),
                vmd.morphs.len().to_string(),
                count(vmd.cameras.as_ref().map(Vec::len)),
                count(vmd.lights.as_ref().map(Vec::len)),
                count(vmd.ik.as_ref().map(Vec::len)),
                vmd.last_frame().to_string(),
            ],
        }));
    }

    /// Поставить движение из списка на начало. Воспроизведение и «Включить движения» остаются как были.
    pub fn start_clip(&mut self, at: usize) {
        // Пока проигрыватель играет, другое движение он не берёт.
        if self.player.as_ref().is_some_and(|p| p.playing) {
            return;
        }
        let stage = self.st();
        let Some(clip) = stage.clips.get_mut(at) else { return };
        if stage.lead {
            let path = clip.path.clone();
            stage.running = Some(path.clone());
            return self.player_load(path, None);
        }
        // Файл, который не прочитался, могли с тех пор поправить.
        clip.read.take_if(|read| read.is_err());
        self.read_clip(at);
        let stage = self.st();
        let clip = &stage.clips[at];
        match &clip.read {
            Some(Ok(read)) => {
                if read.moves {
                    (stage.clip, stage.running) = (Some(read.motion.clone()), Some(clip.path.clone()));
                }
                (stage.time, stage.key) = (0, None);
            }
            Some(Err(message)) => self.error = Some(format!("{}: {message}", clip.name)),
            None => {}
        }
    }

    /// Движение, брошенное в окно: встаёт в список, если его там ещё нет, и ставится на начало.
    pub fn drop_motion(&mut self, path: PathBuf) {
        self.first_clips();
        if let Some(at) = self.list_clip(path.clone()) {
            self.st().wishes.push(Wish::Touch(path));
            self.start_clip(at);
        }
    }

    // ───────────────────────────── поза в модель ─────────────────────────────

    /// Модель в том виде, в каком она показана, вместе с морфами.
    pub fn posed_model(&self) -> Option<Pmx> {
        let (playback, model) = (self.playback.as_ref()?, self.model.as_ref()?);
        let pose = playback.pose.as_ref().filter(|pose| pose.global.len() == model.doc.pmx().bones.len())?;
        let mut out = model.doc.pmx().clone();
        if playback.posed.len() != out.vertices.len() {
            return None;
        }
        bake(&mut out, pose, &playback.posed);
        self.led()?.put(&mut out, pose);
        Some(out)
    }

    /// Что сейчас решает физика.
    fn led(&self) -> Option<Led> {
        let (playback, model, stage) = (self.playback.as_ref()?, self.model.as_ref()?, self.stage.as_ref()?);
        if !self.physics_enabled {
            return Some(Led { view: None, soft: Vec::new() });
        }
        let soft = stage.cloth.iter().filter_map(|(v, ..)| Some((*v, *playback.posed.get(*v)?))).collect();
        let (bodies, joints) = shown_physics(model.doc.pmx(), Some(playback));
        Some(Led { view: Some(Pmx { rigid_bodies: bodies.to_vec(), joints: joints.to_vec(), ..Pmx::default() }), soft })
    }

    /// Обнулить перед пересчётом морфы вершин, групп и переключений. В окне они обнулены и потом, даже после отмены.
    fn melt_shapes(&mut self) {
        let (Some(model), Some(mut stage)) = (&mut self.model, self.stage.take()) else { return };
        let own = model.morph_weights.iter_mut().zip(&model.doc.pmx().morphs);
        own.filter(|(_, m)| melts(m)).for_each(|(weight, _)| *weight = 0.0);
        let led = stage.led.iter_mut().zip(&model.doc.pmx().morphs);
        led.filter(|(_, m)| melts(m)).for_each(|(led, _)| *led = None);
        // Поза считается на месте: движение не должно ни сдвинуться, ни вернуть свои морфы.
        let play = std::mem::take(&mut stage.play);
        stage.held = true;
        stage.key = None;
        let ready = self.stage_pose(&mut stage, 0.0);
        (stage.play, stage.held) = (play, false);
        self.stage = Some(stage);
        if let Some((pose, weights, passed)) = ready {
            self.show_posed(pose, passed, weights);
        }
    }

    /// То же, но морфы вершин остаются морфами: пересчитываются под позу. Счёт идёт в фоне, `then` получает готовую модель.
    fn recount(&mut self, least: f32, then: impl FnOnce(&mut App, Pmx) + 'static) {
        self.melt_shapes();
        let Some((playback, model)) = self.playback.as_ref().zip(self.model.as_ref()) else { return };
        let source = model.doc.pmx().clone();
        let Some(pose) = playback.pose.clone().filter(|pose| pose.global.len() == source.bones.len()) else { return };
        let Some(led) = self.led() else { return };
        let (done, stop) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicBool::new(false)));
        let (sender, found) = channel();
        let total = source.morphs.len();
        self.st().recount = Some(Recount { done: done.clone(), stop: stop.clone(), total, found, then: Box::new(then) });
        std::thread::spawn(move || {
            let step = |n| {
                done.store(n, Ordering::Relaxed);
                !stop.load(Ordering::Relaxed)
            };
            // Окно могли закрыть вместе с программой: отдавать уже некому.
            let _ = sender.send(normalized(&source, &pose, &led, least, step));
        });
    }

    /// Пересчитываются ли сейчас морфы под позу.
    pub fn is_recounting(&self) -> bool {
        self.stage.as_ref().is_some_and(|s| s.recount.is_some())
    }

    /// Забрать пересчитанную модель. Пока спрашивают об отмене, она ждёт ответа.
    pub(super) fn take_recounted(&mut self, ctx: &egui::Context) {
        let answered = self.messages.is_empty();
        let Some(job) = &self.st().recount else { return };
        let found = match job.found.try_recv() {
            Ok(found) if answered => found,
            Ok(_) | Err(TryRecvError::Empty) => return ctx.request_repaint_after(Duration::from_millis(50)),
            Err(TryRecvError::Disconnected) => None,
        };
        let Some(job) = self.st().recount.take() else { return };
        if let Some(pmx) = found.filter(|_| !job.stop.load(Ordering::Relaxed)) {
            (job.then)(self, pmx);
        }
    }

    fn ask_least(&mut self, then: impl FnOnce(&mut App, f32) + 'static) {
        self.enter(t!("Пороговое значение морфа вершин"), "0.00001".to_owned(), move |a, text| {
            match text.trim().replace(',', ".").parse::<f32>() {
                Ok(least) if least.is_finite() => then(a, least.max(0.0)),
                _ => a.error = Some(t!("Это не число.").to_owned()),
            }
        });
    }

    fn posed_path(&self) -> Option<PathBuf> {
        let model = self.model.as_ref()?;
        let stem = model.source.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let name = format!("{stem}_{}.pmx", t!("Изменение формы"));
        self.dialog_here().add_filter(t!("Модели PMX"), &["pmx"]).add_filter(t!("Все файлы"), &["*"]).set_file_name(name).save_file()
    }

    fn save_posed(&mut self) {
        if let (Some(pmx), Some(path)) = (self.posed_model(), self.posed_path()) {
            self.write_posed(&pmx, &path);
        }
    }

    /// Спросить порог и записать модель в позе, пересчитав морфы.
    pub fn save_normalized(&mut self, path: PathBuf) {
        self.ask_least(move |a, least| a.recount(least, move |a, pmx| a.write_posed(&pmx, &path)));
    }

    /// Об удаче редактор молчит: сообщают только об ошибке.
    pub fn write_posed(&mut self, pmx: &Pmx, path: &Path) {
        if let Err(e) = pmx.save(path) {
            self.error = Some(t!("Не сохранено: {}", e));
        }
    }

    /// Анкеры там, куда их увела поза: каждый идёт за своей костью, а дополняющий другой — за костью того.
    fn posed_anchors(&self) -> Vec<Anchor> {
        let Some(model) = &self.model else { return Vec::new() };
        let mut list = model.doc.anchors().to_vec();
        let Some(pose) = self.playback.as_ref().and_then(|p| p.pose.as_ref()) else { return list };
        let bones: Vec<i32> = list.iter().map(|a| a.parent.and_then(|n| list.get(n)).unwrap_or(a).bone).collect();
        for (anchor, bone) in list.iter_mut().zip(bones) {
            let Some(turn) = usize::try_from(bone).ok().and_then(|b| pose.skin.get(b)) else { continue };
            let free = anchor.free_points();
            anchor.points[..free].iter_mut().for_each(|p| *p = turn.transform_point3((*p).into()).into());
            anchor.settle();
        }
        list
    }

    fn push_posed(&mut self, pmx: Pmx) {
        let path = self.model.as_ref().and_then(|m| m.doc.path().map(Path::to_owned));
        let anchors = self.posed_anchors();
        self.st().wishes.push(Wish::Archive(Box::new(pmx), anchors, path));
        self.result(t!("Добавлено."));
    }
}

pub(super) fn stage_window_id() -> egui::ViewportId {
    egui::ViewportId::from_hash_of("трансформации")
}
