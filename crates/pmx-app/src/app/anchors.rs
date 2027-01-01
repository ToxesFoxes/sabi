//! «Анкеры» прежнего вида: объёмы, по которым вершинам раздают веса костей.
//! Здесь меню и действия; само окно рисует `form::anchors`.

use std::collections::BTreeSet;

use pmx_doc::anchors::file::{self, Choice, Skeleton};
use pmx_doc::anchors::{self as volumes, Anchor, Guide, Mode, Shape};
use pmx_render::classic::{Volume, Volumes};
use pmx_render::glam::Vec2;

use super::*;

/// Строка дерева.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Node {
    Root,
    Bone(usize),
    /// Анкеры, у которых нет кости.
    Lost,
    Anchor(usize),
}

/// Файл прочитан, и спрашивают, что из него взять.
pub(super) struct Asking {
    pub skeleton: Skeleton,
    pub has: [bool; 5],
    pub choice: Choice,
    path: PathBuf,
}

/// Что нарисовано в 3D-виде.
#[derive(PartialEq)]
struct Drawn {
    list: Vec<Anchor>,
    chosen: BTreeSet<(usize, usize)>,
    dots: bool,
    serial: u64,
}

pub(super) struct Anchors {
    /// Окно открыто.
    pub shown: bool,
    /// Мышь над окном, нарисованным внутри главного: клавиши его.
    pub keys: bool,
    /// Анкеры заведены: до этого окно пустое.
    pub ready: bool,
    /// «Показ» и «Выдел».
    pub show: bool,
    pub pick: bool,
    /// Выбранные точки: анкер и номер точки.
    pub chosen: BTreeSet<(usize, usize)>,
    pub node: Option<Node>,
    /// Точка в списке окна.
    pub corner: Option<usize>,
    /// Кость, выбранная в списке окна, пока её не присвоили.
    pub target: Option<usize>,
    /// Отмеченные кости.
    pub ticked: BTreeSet<usize>,
    pub closed: Vec<Node>,
    /// Окно уже было на экране в прошлом кадре, и работают ли сейчас в нём.
    seen: bool,
    active: bool,
    /// Кости, какими их видели в последний раз, и правка, после которой их сверяли.
    bones: Option<(u64, Vec<pmx::Bone>)>,
    /// Кости с тех пор меняли: вернувшись в окно, дерево построят заново.
    stale: bool,
    pub top: f32,
    pub reveal: bool,
    /// Набранное в полях «Уточнение», пока не нажали Enter.
    pub masks: [Option<String>; 4],
    /// Набранное в полях точки.
    pub place: Option<super::form::Place>,
    pub colored: bool,
    mirrors: bool,
    skip_short: bool,
    sync_bone: bool,
    sync_vertices: bool,
    auto_mask: bool,
    path: Option<PathBuf>,
    pub asking: Option<Box<Asking>>,
    last_bone: Option<usize>,
    drawn: Option<Drawn>,
}

impl Default for Anchors {
    fn default() -> Self {
        Self {
            shown: false,
            keys: false,
            ready: false,
            show: false,
            pick: false,
            chosen: BTreeSet::new(),
            node: None,
            corner: None,
            place: None,
            target: None,
            ticked: BTreeSet::new(),
            closed: Vec::new(),
            seen: false,
            active: false,
            bones: None,
            stale: false,
            top: 0.0,
            reveal: false,
            masks: Default::default(),
            colored: false,
            mirrors: true,
            skip_short: true,
            sync_bone: false,
            sync_vertices: false,
            auto_mask: false,
            path: None,
            asking: None,
            last_bone: None,
            drawn: None,
        }
    }
}

impl Anchors {
    /// Вместо прежнего списка анкеров встал другой; `ready` — его хотя бы начинали.
    pub(super) fn change(&mut self, ready: bool) {
        self.ready = ready;
        self.chosen.clear();
        (self.corner, self.node) = (None, None);
        self.rebuild();
    }

    /// Дерево построено заново: все ветви раскрыты, отметок у костей нет.
    fn rebuild(&mut self) {
        self.closed.clear();
        self.ticked.clear();
        self.stale = false;
    }

    /// Номера анкеров, у которых выбрана хотя бы одна точка.
    fn chosen_anchors(&self) -> Vec<usize> {
        let mut all: Vec<usize> = self.chosen.iter().map(|c| c.0).collect();
        all.dedup();
        all
    }
}

/// Строит ли дерево заново правка с этим названием; `again` — её отмена и повтор. Так у старого редактора:
/// правки одного анкера дерево не трогают.
fn rebuilds(label: &str, again: bool) -> bool {
    match label {
        "Инициализация анкеров" | "Сброс данных анкера" | "Загрузить скелет" | "Открыть из архива" | "Анкеры по весам" => {
            true
        }
        "Добавить анкер" | "Дублировать анкер" | "Добавить дочерний анкер" | "Удалить анкеры" | "Переставить анкер" => {
            true
        }
        "Отразить анкер" | "Отразить анкеры" | "Отделить отражения" | "Кость анкера" => {
            true
        }
        "Метод веса анкеров" | "Вес анкеров" | "Помощник анкеров" | "Закрепить анкеры" => {
            true
        }
        "Изменить форму анкера" | "Отделить отражение" => !again,
        "Сброс маски" => again,
        _ => false,
    }
}

// ───────────────────────────── меню ─────────────────────────────

/// Какие веса раздавать.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum From {
    All,
    Shown,
    Bones,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Act {
    Start,
    Load,
    Save,
    SaveAll,
    Release,
    Update,
    Undo,
    Redo,
    MirrorEdits,
    TickedBones,
    ShownAnchors,
    FromBones(Shape),
    SkipShort,
    MirrorChosen,
    FreeChosen,
    /// Новый метод; второй — только у анкеров с таким методом.
    Method(Mode, Option<Mode>),
    Weighs(bool),
    Helper(Guide),
    /// Материалы, исключённые материалы, вершины, исключённые вершины.
    ClearMasks([bool; 4]),
    Fix(bool),
    FromWeights,
    Weigh(From),
    SyncBone,
    SyncVertices,
    AutoMask,
    Colored,
    ShowAll(bool),
    ShowChosen,
    // Кнопки над окном.
    Show,
    Pick,
    // Строка дерева.
    Add(Shape),
    Copy,
    Reshape(Shape),
    Remove,
    Up,
    Down,
    Mirror,
    Free,
    Child(Shape),
    Only,
    Vertices,
    AllVertices,
    Tick(bool),
}

pub(super) enum Item {
    Line,
    Do(&'static str, &'static str, Act),
    Sub(&'static str, &'static [Item]),
}

use Item::{Do, Line, Sub};

const FILE: &[Item] = &[
    Do("Инициализация|I", "", Act::Start),
    Line,
    Do("Загрузить скелет|L", "Ctrl+O", Act::Load),
    Do("Сохранить|S", "Ctrl+S", Act::Save),
    Line,
    Do("Сохранить всё|B", "", Act::SaveAll),
    Line,
    Do("Сброс данных анкера|R", "", Act::Release),
];

const EDIT: &[Item] = &[
    Do("Обновить|P", "", Act::Update),
    Line,
    Do("Отменить|U", "Ctrl+Z", Act::Undo),
    Do("Повторить|R", "Ctrl+Y", Act::Redo),
    Line,
    Do("Синхронизировать зеркальное редактирование|M", "", Act::MirrorEdits),
    Line,
    Do("Выделить выбранные кости|N", "", Act::TickedBones),
    Do("Выбрать выделенные анкеры|K", "Ctrl+A", Act::ShownAnchors),
    Line,
    Sub(
        "Кости|B",
        &[
            Sub(
                "Добавить анкер|A",
                &[
                    Do("Куб|C", "Ctrl+C", Act::FromBones(Shape::Cube)),
                    Do("Сфера|S", "", Act::FromBones(Shape::Sphere)),
                    Do("Цилиндр|Y", "", Act::FromBones(Shape::Cylinder)),
                    Do("Капсула|P", "", Act::FromBones(Shape::Capsule)),
                ],
            ),
            Do("Исключить кости без размера|N", "", Act::SkipShort),
        ],
    ),
    Sub(
        "Анкер|A",
        &[
            Do("Добавить зеркальный|M", "Ctrl+M", Act::MirrorChosen),
            Do("Добавить к отражению вершины|N", "", Act::FreeChosen),
            Line,
            Sub(
                "Вес|W",
                &[
                    Do("BDEF2 → SDEF|S", "", Act::Method(Mode::Sdef, Some(Mode::Bdef2))),
                    Do("SDEF → BDEF2|B", "", Act::Method(Mode::Bdef2, Some(Mode::Sdef))),
                    Line,
                    Do("→ BDEF1|1", "", Act::Method(Mode::Bdef1, None)),
                    Do("→ BDEF2|2", "", Act::Method(Mode::Bdef2, None)),
                    Do("→ BDEF4|4", "", Act::Method(Mode::Bdef4, None)),
                    Do("→ QDEF|5", "", Act::Method(Mode::Qdef, None)),
                    Do("→ SDEF|7", "", Act::Method(Mode::Sdef, None)),
                    Line,
                    Do("Активировать|E", "", Act::Weighs(true)),
                    Do("Деактивировать|D", "", Act::Weighs(false)),
                ],
            ),
            Sub(
                "Помошник|G",
                &[
                    Do("Направление вдоль оси|A", "", Act::Helper(Guide::Axis)),
                    Do("Расстояние|D", "", Act::Helper(Guide::Distance)),
                    Line,
                    Do("Выключить|N", "", Act::Helper(Guide::None)),
                ],
            ),
            Line,
            Sub(
                "Сброс маски|C",
                &[
                    Do("Всё|A", "", Act::ClearMasks([true; 4])),
                    Line,
                    Do("Материала|M", "", Act::ClearMasks([true, false, false, false])),
                    Do("Исключить материал|N", "", Act::ClearMasks([false, true, false, false])),
                    Line,
                    Do("Вершины|V", "", Act::ClearMasks([false, false, true, false])),
                    Do("Исключить вершины|U", "", Act::ClearMasks([false, false, false, true])),
                ],
            ),
        ],
    ),
    Line,
    Do("Закрепить позиции|F", "Ctrl+F", Act::Fix(true)),
    Do("Отменить крепление|R", "Ctrl+R", Act::Fix(false)),
    Line,
    Do("Анкер из текущего распределения веса|I", "", Act::FromWeights),
    Line,
    Sub(
        "Применить вес|W",
        &[
            Do("Из видимых анкеров|S", "F5", Act::Weigh(From::Shown)),
            Do("Из всех видимых анкеров|A", "F6", Act::Weigh(From::All)),
            Line,
            Do("Из анкеров костей|V", "F7", Act::Weigh(From::Bones)),
        ],
    ),
];

const VIEW: &[Item] = &[
    Do("Синхронизировать выделение костей|B", "Ctrl+B", Act::SyncBone),
    Do("Синхронизировать выделение вершин|V", "Ctrl+V", Act::SyncVertices),
    Line,
    Do("Маскировка при выделении|A", "F4", Act::AutoMask),
    Line,
    Do("Цветные значки анкеров|C", "", Act::Colored),
    Line,
    Do("Показать всё|L", "F1", Act::ShowAll(true)),
    Do("Скрыть всё|U", "F2", Act::ShowAll(false)),
    Do("Скрыть всё кроме выделения|S", "F3", Act::ShowChosen),
];

pub(super) const MENU: &[(&str, &[Item])] = &[("Файл|F", FILE), ("Правка|E", EDIT), ("Вид|V", VIEW)];

const ADD: &[Item] = &[
    Do("Куб|C", "", Act::Add(Shape::Cube)),
    Do("Сфера|S", "", Act::Add(Shape::Sphere)),
    Do("Цилиндр|Y", "", Act::Add(Shape::Cylinder)),
    Do("Капсула|P", "", Act::Add(Shape::Capsule)),
];

pub(super) const BONE_MENU: &[Item] =
    &[Sub("Добавить|A", ADD), Line, Do("Выбрать всё|C", "", Act::Tick(true)), Do("Снять выбор|C", "", Act::Tick(false))];

pub(super) const ANCHOR_MENU: &[Item] = &[
    Sub("Добавить|A", ADD),
    Do("Дублировать|P", "", Act::Copy),
    Line,
    Sub(
        "Изменить форму|T",
        &[
            Do("Куб|C", "", Act::Reshape(Shape::Cube)),
            Do("Сфера|S", "", Act::Reshape(Shape::Sphere)),
            Do("Цилиндр|Y", "", Act::Reshape(Shape::Cylinder)),
            Do("Капсула|P", "", Act::Reshape(Shape::Capsule)),
        ],
    ),
    Line,
    Do("Удалить|R", "Ctrl+D", Act::Remove),
    Line,
    Do("Поднять|U", "Ctrl+[", Act::Up),
    Do("Опустить|D", "Ctrl+]", Act::Down),
    Line,
    Do("Добавить отражение|M", "", Act::Mirror),
    Do("Преобразовать к нормальному|N", "", Act::Free),
    Line,
    Sub(
        "Добавить дочерний|A",
        &[
            Do("Куб|C", "", Act::Child(Shape::Cube)),
            Do("Сфера|S", "", Act::Child(Shape::Sphere)),
            Do("Цилиндр|Y", "", Act::Child(Shape::Cylinder)),
            Do("Капсула|P", "", Act::Child(Shape::Capsule)),
        ],
    ),
    Line,
    Do("Показать только этот анкер|O", "", Act::Only),
    Do("Показать всё|L", "", Act::ShowAll(true)),
    Do("Скрыть всё|U", "", Act::ShowAll(false)),
    Line,
    Do("Выделить вершины|V", "", Act::Vertices),
    Do("Выделить все вершины|W", "", Act::AllVertices),
];

/// Клавиши, которых нет в меню или которые в нём не те же.
const EXTRA: &[(&str, Act)] = &[("Ctrl+D", Act::Remove), ("Ctrl+[", Act::Up), ("Ctrl+]", Act::Down)];

fn each(items: &'static [Item], visit: &mut dyn FnMut(&'static str, Act)) {
    for item in items {
        match item {
            Line => {}
            Do(_, keys, act) => visit(keys, *act),
            Sub(_, inner) => each(inner, visit),
        }
    }
}

pub(super) fn mode_color(mode: Mode) -> [f32; 3] {
    shade(match mode {
        Mode::Bdef1 => 6,
        Mode::Bdef2 => 7,
        Mode::Bdef4 => 8,
        Mode::Sdef => 9,
        Mode::Qdef => 10,
    })
}

/// Цвет анкеров по номеру строки файла `Anchor.txt`.
pub(super) fn shade(row: usize) -> [f32; 3] {
    super::form::kinds::colors().anchors[row].map(|v| f32::from(v) / 255.0)
}

/// Попала ли мышь в точку анкера: ловится ровно тот квадрат, которым она нарисована.
/// Его сторона задана первым числом `Anchor.txt`.
fn on_dot(dot: Vec2, size: f32, at: Vec2) -> bool {
    (dot - at).abs().max_element() <= size * 0.5
}

fn volume(anchor: &Anchor) -> Volume<'_> {
    let at = |n: usize| Vec3::from(anchor.points[n]);
    match anchor.shape {
        Shape::Cube => Volume::Box(&anchor.points, &volumes::CUBE),
        Shape::Sphere => Volume::Ball([at(0), at(1)], anchor.radius),
        Shape::Cylinder => Volume::Tube([at(0), at(1)], anchor.radius),
        Shape::Capsule => Volume::Capsule([at(0), at(1)], anchor.radius),
    }
}

// ───────────────────────────── состояние ─────────────────────────────

impl App {
    pub(super) fn anchor_list(&self) -> &[Anchor] {
        self.model.as_ref().map_or(&[], |m| m.doc.anchors())
    }

    /// Анкеры заведены: их начали, прочли или вернули отменой.
    pub(super) fn has_anchors(&self) -> bool {
        self.model.is_some() && (self.anchors.ready || !self.anchor_list().is_empty())
    }

    /// Анкер, чья строка выбрана в дереве.
    pub(super) fn anchor_now(&self) -> Option<usize> {
        match self.anchors.node {
            Some(Node::Anchor(n)) if n < self.anchor_list().len() => Some(n),
            _ => None,
        }
    }

    /// Открыта новая модель: взять анкеры, лежащие рядом с ней.
    pub(super) fn meet_anchors(&mut self, path: Option<&Path>) {
        let old = std::mem::take(&mut self.anchors);
        self.anchors = Anchors {
            shown: old.shown,
            mirrors: old.mirrors,
            skip_short: old.skip_short,
            colored: old.colored,
            sync_bone: old.sync_bone,
            sync_vertices: old.sync_vertices,
            auto_mask: old.auto_mask,
            ..Anchors::default()
        };
        if !self.legacy() || !self.settings.habits.keep_anchors {
            return;
        }
        let Some(text) = path.and_then(|p| std::fs::read_to_string(p.with_extension("psk")).ok()) else { return };
        let (Some(skeleton), Some(model)) = (file::read(&text), &mut self.model) else {
            return self.result(t!("Не удалось прочитать данные скелета."));
        };
        let (mut list, mut pmx) = (Vec::new(), model.doc.pmx().clone());
        skeleton.put(&mut pmx, &mut list, Choice::ANCHORS, true);
        model.doc.set_anchors(list);
        self.anchors_ready();
    }

    /// Записать анкеры рядом с только что сохранённой моделью.
    pub(super) fn keep_anchors(&mut self) {
        if !self.legacy() || !self.settings.habits.keep_anchors || !self.has_anchors() {
            return;
        }
        let Some(model) = &self.model else { return };
        let Some(path) = model.doc.path().map(|p| p.with_extension("psk")) else { return };
        // Пустой список пишется, только если в прежнем файле анкеры были.
        if model.doc.anchors().is_empty() && !path.is_file() {
            return;
        }
        let text = file::write(model.doc.pmx(), model.doc.anchors(), false);
        if let Err(e) = std::fs::write(&path, text) {
            self.error = Some(t!("Не сохранено: {}", format!("{}: {e}", file_name(&path))));
        }
    }

    fn anchors_ready(&mut self) {
        let own = &mut self.anchors;
        (own.ready, own.show, own.pick) = (true, true, true);
        own.chosen.clear();
        (own.corner, own.node) = (None, Some(Node::Root));
        own.rebuild();
    }

    /// Прочитать файл .psk. Если в нём не одни анкеры, сначала спрашивают, что взять.
    pub(super) fn load_skeleton(&mut self, path: PathBuf) {
        if self.model.is_none() {
            return;
        }
        let text = std::fs::read(&path).ok().map(|bytes| String::from_utf8_lossy(&bytes).into_owned());
        let Some(skeleton) = text.and_then(|text| file::read(text.trim_start_matches('\u{feff}'))) else {
            return self.result(t!("Не удалось прочитать данные скелета."));
        };
        let has = skeleton.has();
        if has[..4].contains(&true) {
            let choice = Choice { load: has, clear: [false, false, false, false, has[4]] };
            self.anchors.asking = Some(Box::new(Asking { skeleton, has, choice, path }));
        } else {
            self.put_skeleton(&skeleton, Choice::ANCHORS, path);
        }
    }

    pub(super) fn answer_skeleton(&mut self, asking: Asking) {
        self.put_skeleton(&asking.skeleton, asking.choice, asking.path);
    }

    fn put_skeleton(&mut self, skeleton: &Skeleton, choice: Choice, path: PathBuf) {
        let legacy = self.legacy();
        let Some(model) = &mut self.model else { return };
        let sections = if choice.load[..4].contains(&true) || choice.clear[..4].contains(&true) { Sections::ALL } else { Sections::NONE };
        // Кости заменены: старый редактор заодно приводил в порядок привязки вершин.
        let settles = legacy && choice.load[0] && choice.clear[0] && skeleton.has()[0];
        model.kept.refresh(model.doc.revision(), model.doc.pmx());
        let (doc, kept) = (&mut model.doc, &mut model.kept);
        doc.edit_anchors("Загрузить скелет", sections, None, |list, pmx| {
            skeleton.put(pmx, list, choice, legacy);
            if settles {
                ops::shape::normalize_sdef(pmx);
                ops::classic::normalize_weights(pmx, false, kept);
            }
        });
        model.reconcile();
        self.anchors.path = Some(path);
        self.anchors_ready();
    }

    /// Правка списка анкеров с шагом истории.
    fn edit_list(&mut self, label: &str, apply: impl FnOnce(&mut Vec<Anchor>, &Pmx)) {
        let Some(model) = &mut self.model else { return };
        let changed = model.doc.edit_anchors(label, Sections::NONE, None, |list, pmx| apply(list, pmx));
        if changed && rebuilds(label, false) {
            self.anchors.rebuild();
        }
    }

    /// Отменили или повторили правку с этим названием.
    pub(super) fn anchors_undone(&mut self, label: &str) {
        if rebuilds(label, true) {
            self.anchors.rebuild();
        }
    }

    /// Окно анкеров на экране: появившись, оно строит дерево заново, а правку костей только замечает.
    pub(super) fn meet_anchor_tree(&mut self) {
        let own = &mut self.anchors;
        if !own.shown {
            own.seen = false;
            return;
        }
        if !std::mem::replace(&mut own.seen, true) {
            own.rebuild();
            (own.active, own.bones) = (true, None);
        }
        let Some(doc) = self.model.as_ref().map(|m| &m.doc) else { return };
        let (now, bones) = (doc.revision(), &doc.pmx().bones);
        match &mut own.bones {
            Some((checked, known)) if *checked == now || known == bones => *checked = now,
            place => {
                own.stale |= place.is_some();
                *place = Some((now, bones.clone()));
            }
        }
    }

    /// Работают ли в окне анкеров: вернувшись в него после правки костей, дерево видят построенным заново.
    pub(super) fn work_in_anchors(&mut self, active: bool) {
        let own = &mut self.anchors;
        if !std::mem::replace(&mut own.active, active) && active && own.stale {
            own.rebuild();
        }
    }

    /// Правка анкера, выбранного в дереве; `both` — его отражения тоже.
    pub(super) fn edit_anchor(&mut self, label: &str, both: bool, apply: impl Fn(&mut Anchor)) {
        let Some(index) = self.anchor_now() else { return };
        self.edit_list(label, |list, _| {
            apply(&mut list[index]);
            list[index].settle();
            volumes::follow(list, index);
            if let Some(pair) = list[index].mirror.filter(|_| both) {
                apply(&mut list[pair]);
            }
        });
    }

    /// Менять ли вместе с анкером его отражение.
    pub(super) fn mirrors_edits(&self) -> bool {
        self.anchors.mirrors
    }

    /// Правка анкеров, выбранных в 3D-виде.
    fn edit_chosen(&mut self, label: &str, both: bool, apply: impl Fn(&mut Anchor)) {
        let chosen = self.anchors.chosen_anchors();
        if chosen.is_empty() {
            return;
        }
        self.edit_list(label, |list, _| {
            for n in chosen {
                let Some(anchor) = list.get_mut(n) else { continue };
                apply(anchor);
                if let Some(pair) = anchor.mirror.filter(|_| both).and_then(|n| list.get_mut(n)) {
                    apply(pair);
                }
            }
        });
    }

    pub(super) fn all_points(&self, anchor: usize) -> impl Iterator<Item = (usize, usize)> + use<> {
        let count = self.anchor_list().get(anchor).map_or(0, Anchor::free_points);
        (0..count).map(move |k| (anchor, k))
    }

    /// Выбрать точки по памяти: анкеры с тех пор могли удалить.
    pub(super) fn choose_known_points(&mut self, mut points: BTreeSet<(usize, usize)>) {
        points.retain(|(anchor, k)| self.anchor_list().get(*anchor).is_some_and(|a| *k < a.free_points()));
        if points != self.anchors.chosen {
            self.choose_points(points);
        }
    }

    /// Выбрать точки анкеров; ручка, если она включена, встаёт к ним.
    pub(super) fn choose_points(&mut self, points: impl IntoIterator<Item = (usize, usize)>) {
        self.anchors.chosen = points.into_iter().collect();
        self.show_old_handle();
    }

    /// Щелчок по строке дерева.
    pub(super) fn choose_node(&mut self, node: Node) {
        self.anchors.node = Some(node);
        self.anchors.reveal = true;
        (self.anchors.corner, self.anchors.target, self.anchors.masks) = (None, None, Default::default());
        match node {
            Node::Anchor(n) => {
                let points: Vec<_> = self.all_points(n).collect();
                self.choose_points(points);
                self.follow_anchor(n);
            }
            Node::Bone(b) if self.anchors.sync_bone => {
                self.select(List::Bones, Some(b));
                self.anchors.last_bone = Some(b);
                self.show_old_handle();
            }
            _ => {}
        }
    }

    /// Выбрать кость, вершины и материалы анкера, если это включено в меню «Вид».
    fn follow_anchor(&mut self, index: usize) {
        let Some(model) = &self.model else { return };
        let list = model.doc.anchors();
        let Some(own) = list.get(index) else { return };
        let rules = own.parent.and_then(|p| list.get(p)).unwrap_or(own).clone();
        let inside = self.anchors.sync_vertices.then(|| volumes::inside(model.doc.pmx(), list, index));
        if self.anchors.sync_bone
            && let Ok(bone) = usize::try_from(rules.bone)
        {
            self.select(List::Bones, Some(bone));
            self.anchors.last_bone = self.selected(List::Bones);
        }
        if let Some(inside) = inside {
            self.pick_vertices(inside);
        }
        if self.anchors.auto_mask {
            self.show_materials_of(&rules, true);
            self.pick_masked(&rules);
        }
        if self.anchors.sync_bone || self.anchors.sync_vertices || self.anchors.auto_mask {
            self.show_old_handle();
        }
    }

    /// Оставить на виду материалы анкера; без них — показать все, если так просят.
    fn show_materials_of(&mut self, rules: &Anchor, or_all: bool) {
        if rules.materials.is_empty() && rules.except_materials.is_empty() {
            if or_all {
                self.tick_all_materials();
            }
            return;
        }
        let count = self.document().map_or(0, |d| d.pmx().materials.len());
        let shown = |m: usize| (rules.materials.is_empty() || rules.materials.contains(&m)) && !rules.except_materials.contains(&m);
        self.mask_to_materials((0..count).map(shown).collect());
    }

    /// Выбрать вершины, названные у анкера.
    fn pick_masked(&mut self, rules: &Anchor) {
        let count = self.model.as_ref().map_or(0, |m| m.doc.pmx().vertices.len());
        if rules.vertices.is_empty() && rules.except_vertices.is_empty() {
            return self.pick_vertices([]);
        }
        let except: BTreeSet<usize> = rules.except_vertices.iter().copied().collect();
        let all: Vec<usize> = if rules.vertices.is_empty() { (0..count).collect() } else { rules.vertices.clone() };
        self.pick_vertices(all.into_iter().filter(|v| *v < count && !except.contains(v)));
    }

    /// То же по меню у подписей «Матер» и «Верш».
    pub(super) fn show_masked(&mut self, vertices: bool) {
        let Some(rules) = self.anchor_now().map(|n| self.anchor_list()[n].clone()) else { return };
        if vertices { self.pick_masked(&rules) } else { self.show_materials_of(&rules, false) }
    }

    /// Записать в одно из полей «Уточнение» видимые (или скрытые) материалы.
    pub(super) fn mask_by_view(&mut self, field: usize, hidden: bool, add: bool, ctx: &egui::Context) {
        let Some(model) = &self.model else { return };
        let found: Vec<usize> = (0..model.hidden.len()).filter(|m| model.hidden[*m] == hidden).collect();
        if found.is_empty() {
            return self.result(t!("У объекта нет материала."));
        }
        if field == 0 && found.len() == model.hidden.len() {
            let text = t!("Будут затронуты все материалы. Продолжить?");
            return self.confirm(text, ctx, move |app, _| app.put_mask(field, found, add));
        }
        self.put_mask(field, found, add);
    }

    /// То же выбранными вершинами.
    pub(super) fn mask_by_vertices(&mut self, field: usize, add: bool, ctx: &egui::Context) {
        let found = self.selected_vertices();
        let count = self.model.as_ref().map_or(0, |m| m.doc.pmx().vertices.len());
        if found.is_empty() {
            return;
        }
        if field == 1 && found.len() == count {
            let text = t!("Будут затронуты все вершины. Продолжить?");
            return self.confirm(text, ctx, move |app, _| app.put_mask(field, found, add));
        }
        self.put_mask(field, found, add);
    }

    /// Поля по порядку: материалы, вершины, исключённые материалы, исключённые вершины.
    pub(super) fn put_mask(&mut self, field: usize, found: Vec<usize>, add: bool) {
        self.anchors.masks[field] = None;
        self.edit_anchor("Уточнить анкер", false, |anchor| {
            let list = mask_mut(anchor, field);
            if !add {
                list.clear();
            }
            list.extend(&found);
            if add {
                list.sort_unstable();
                list.dedup();
            }
        });
    }

    /// Точки по кнопкам «Ось Верш/Пол»: у отражения выбираются точки его источника.
    pub(super) fn choose_side(&mut self, n: usize) {
        let list = self.anchor_list();
        let Some(mut index) = self.anchor_now() else { return };
        if list[index].reflected {
            let Some(source) = list[index].mirror.filter(|s| *s < list.len()) else { return };
            index = source;
        }
        let anchor = &list[index];
        const CUBE: [[usize; 4]; 6] = [[0, 1, 2, 3], [4, 5, 6, 7], [2, 3, 6, 7], [0, 1, 4, 5], [1, 2, 5, 6], [0, 3, 4, 7]];
        let points: &[usize] = match (anchor.shape, n) {
            (Shape::Cube, 0..6) => &CUBE[n],
            (Shape::Sphere, 0) => &[0],
            (Shape::Sphere, 1) if !anchor.radius_fixed => &[1],
            (Shape::Cylinder | Shape::Capsule, 0) => &[0, 1],
            (Shape::Cylinder | Shape::Capsule, 1) if !anchor.radius_fixed => &[2],
            _ => &[],
        };
        self.choose_points(points.iter().map(|k| (index, *k)));
    }

    /// Можно ли нажать кнопку точек с этим номером.
    pub(super) fn side_works(&self, n: usize) -> bool {
        let Some(anchor) = self.anchor_now().and_then(|n| self.anchor_list().get(n)) else { return false };
        let open = !anchor.fixed && !anchor.reflected;
        open && (n == 0 || !anchor.is_round() || (n == 1 && !anchor.radius_fixed))
    }
}

/// Поле «Уточнение» с этим номером.
pub(super) fn mask_mut(anchor: &mut Anchor, field: usize) -> &mut Vec<usize> {
    match field {
        0 => &mut anchor.materials,
        1 => &mut anchor.vertices,
        2 => &mut anchor.except_materials,
        _ => &mut anchor.except_vertices,
    }
}

pub(super) fn mask(anchor: &Anchor, field: usize) -> &[usize] {
    [&anchor.materials, &anchor.vertices, &anchor.except_materials, &anchor.except_vertices][field.min(3)]
}

// ───────────────────────────── действия ─────────────────────────────

/// Соседняя строка дерева: такой же анкер той же кости (или того же родителя).
fn neighbour(list: &[Anchor], bones: usize, index: usize, up: bool) -> Option<usize> {
    let home = |n: usize| {
        let a = &list[n];
        match usize::try_from(a.bone).ok().filter(|b| *b < bones) {
            Some(bone) => (Some(bone), None),
            None => (None, a.parent),
        }
    };
    let mut same = (0..list.len()).filter(|n| home(*n) == home(index));
    if up { same.take_while(|n| *n < index).last() } else { same.find(|n| *n > index) }
}

impl App {
    fn next_to(&self, up: bool) -> Option<usize> {
        let model = self.model.as_ref()?;
        neighbour(model.doc.anchors(), model.doc.pmx().bones.len(), self.anchor_now()?, up)
    }

    /// Отмечен ли пункт и можно ли его нажать.
    pub(super) fn anchor_state(&self, act: Act) -> (Option<bool>, bool) {
        let own = &self.anchors;
        let ready = self.has_anchors();
        let now = self.anchor_now().and_then(|n| self.anchor_list().get(n));
        let enabled = match act {
            Act::Start | Act::Load => self.model.is_some(),
            Act::Undo => ready && self.undo_name().is_some(),
            Act::Redo => ready && self.redo_name().is_some(),
            Act::Add(_) => now.is_none_or(|a| a.parent.is_none()),
            Act::Child(_) => now.is_some_and(|a| a.parent.is_none()),
            Act::Copy => now.is_some_and(|a| !a.reflected),
            Act::Reshape(shape) => now.is_some_and(|a| !a.reflected && a.shape != shape),
            Act::Up => self.next_to(true).is_some(),
            Act::Down => self.next_to(false).is_some(),
            Act::Mirror => now.is_some_and(|a| !a.reflected && a.parent.is_none()),
            Act::Free => now.is_some_and(|a| a.reflected),
            Act::Remove | Act::Only | Act::Vertices | Act::AllVertices => now.is_some(),
            _ => ready,
        };
        let on = match act {
            Act::MirrorEdits => own.mirrors,
            Act::SkipShort => own.skip_short,
            Act::SyncBone => own.sync_bone,
            Act::SyncVertices => own.sync_vertices,
            Act::AutoMask => own.auto_mask,
            Act::Colored => own.colored,
            Act::Show => own.show,
            Act::Pick => own.pick,
            _ => return (None, enabled),
        };
        (Some(on), enabled)
    }

    pub(super) fn anchor_do(&mut self, act: Act, ctx: &egui::Context) {
        let now = self.anchor_now();
        let rebuilt = match act {
            Act::Update | Act::Colored => true,
            Act::Fix(_) => !self.anchor_list().is_empty(),
            Act::Method(..) | Act::Weighs(_) | Act::Helper(_) => !self.anchors.chosen.is_empty(),
            _ => false,
        };
        if rebuilt {
            self.anchors.rebuild();
        }
        match act {
            Act::Start if self.has_anchors() => {
                self.confirm(t!("Анкеры будут начаты заново. Продолжить?"), ctx, |app, _| {
                    app.start_anchors()
                });
            }
            Act::Start => self.start_anchors(),
            Act::Load => {
                let dialog = self.skeleton_dialog();
                if let Some(path) = dialog.pick_file() {
                    self.load_skeleton(path);
                }
            }
            Act::Save => self.save_skeleton(false, ctx),
            Act::SaveAll => self.save_skeleton(true, ctx),
            Act::Release => {
                self.confirm(t!("Все данные анкеров будут удалены. Продолжить?"), ctx, |app, _| {
                    app.part_anchors();
                    app.edit_list("Сброс данных анкера", |list, _| list.clear());
                    let own = &mut app.anchors;
                    (own.ready, own.show, own.pick, own.node) = (false, false, false, None);
                    app.choose_points([]);
                })
            }
            Act::Update => self.anchors.drawn = None,
            Act::Undo => self.undo(),
            Act::Redo => self.redo(),
            Act::MirrorEdits => self.anchors.mirrors ^= true,
            Act::TickedBones => {
                let bones: Vec<usize> = self.anchors.ticked.iter().copied().collect();
                if !bones.is_empty() {
                    self.select_many(List::Bones, &bones);
                    self.show_old_handle();
                }
            }
            Act::ShownAnchors => {
                let list = self.anchor_list();
                let points: Vec<_> = (0..list.len()).filter(|n| list[*n].visible).flat_map(|n| self.all_points(n)).collect();
                if !points.is_empty() {
                    self.choose_points(points);
                }
            }
            Act::FromBones(shape) => self.add_anchors(shape, &self.selected_all(List::Bones), !self.anchors.skip_short),
            Act::SkipShort => self.anchors.skip_short ^= true,
            Act::MirrorChosen => self.mirror_chosen(ctx),
            Act::FreeChosen => self.free_chosen(ctx),
            Act::Method(mode, only) => self.edit_chosen("Метод веса анкеров", self.anchors.mirrors, |a| {
                if only.is_none_or(|only| a.mode == only) {
                    a.mode = mode;
                }
            }),
            Act::Weighs(on) => self.edit_chosen("Вес анкеров", self.anchors.mirrors, |a| a.weighs = on),
            Act::Helper(guide) => self.edit_chosen("Помощник анкеров", self.anchors.mirrors, |a| a.guide = guide),
            Act::ClearMasks(which) => self.edit_chosen("Сброс маски", false, |a| {
                let lists = [&mut a.materials, &mut a.except_materials, &mut a.vertices, &mut a.except_vertices];
                lists.into_iter().zip(which).filter(|(_, on)| *on).for_each(|(list, _)| list.clear());
            }),
            Act::Fix(on) => self.edit_list("Закрепить анкеры", |list, _| list.iter_mut().for_each(|a| a.fixed = on)),
            Act::FromWeights => self.anchors_from_weights(ctx),
            Act::Weigh(from) => self.weigh_by_anchors(from, ctx),
            Act::SyncBone => self.anchors.sync_bone ^= true,
            Act::SyncVertices => self.anchors.sync_vertices ^= true,
            Act::AutoMask => self.anchors.auto_mask ^= true,
            Act::Colored => self.anchors.colored ^= true,
            Act::ShowAll(on) => self.show_anchors(|_| on),
            Act::ShowChosen => {
                let chosen = self.anchors.chosen_anchors();
                if !chosen.is_empty() {
                    self.show_anchors(|n| chosen.contains(&n));
                }
            }
            Act::Show => self.anchors.show ^= true,
            Act::Pick => {
                self.anchors.pick ^= true;
                self.refresh_old_handle();
            }
            Act::Add(shape) => {
                let bone = match self.anchors.node {
                    Some(Node::Bone(b)) => Some(b),
                    _ => now.and_then(|n| usize::try_from(self.anchor_list()[n].bone).ok()),
                };
                if let Some(bone) = bone {
                    self.add_anchors(shape, &[bone], true);
                }
            }
            Act::Copy => {
                let Some(index) = now else { return };
                if self.anchor_list()[index].reflected {
                    self.result(t!("Отражение нельзя дублировать."));
                } else if self.anchor_list()[index].mirror.is_some() {
                    self.copy_anchor_with(index);
                } else {
                    self.copy_anchor(index, false);
                }
            }
            Act::Reshape(shape) => {
                let Some(index) = now else { return };
                self.edit_list("Изменить форму анкера", |list, _| {
                    list[index] = list[index].reshaped(shape);
                    volumes::follow(list, index);
                });
                self.choose_node(Node::Anchor(index));
            }
            Act::Remove => {
                if let Some(index) = now {
                    self.remove_anchors(&[index]);
                }
            }
            Act::Up | Act::Down => {
                if let (Some(a), Some(b)) = (now, self.next_to(act == Act::Up)) {
                    self.edit_list("Переставить анкер", |list, _| volumes::swap(list, a, b));
                    self.choose_node(Node::Anchor(b));
                }
            }
            Act::Mirror => {
                let Some(index) = now else { return };
                let anchor = &self.anchor_list()[index];
                let refusal = match anchor {
                    a if a.reflected => Some(t!("У отражения не может быть своего отражения.")),
                    a if a.parent.is_some() => Some(t!("Дочерний анкер нельзя отразить.")),
                    a if a.mirror.is_some() => Some(t!("Отражение уже есть.")),
                    _ => None,
                };
                if let Some(text) = refusal {
                    return self.result(text);
                }
                let mut place = None;
                let add = if self.legacy() { volumes::add_numbered_mirror } else { volumes::add_mirror };
                self.edit_list("Отразить анкер", |list, pmx| place = add(list, pmx, index));
                if let Some(place) = place {
                    self.choose_node(Node::Anchor(place));
                }
            }
            Act::Free => {
                let Some(index) = now else { return };
                if !self.anchor_list()[index].reflected {
                    return self.result(t!("Это не отражение."));
                }
                self.confirm(
                    t!("Сделать отражение обычным анкером? Связать их снова будет нельзя."),
                    ctx,
                    move |app, _| {
                        app.edit_list("Отделить отражение", |list, _| volumes::free_mirror(list, index));
                        app.choose_node(Node::Anchor(index));
                    },
                );
            }
            Act::Child(shape) => {
                let Some(index) = now else { return };
                let mut place = None;
                self.edit_list("Добавить дочерний анкер", |list, _| place = volumes::add_child(list, index, shape));
                if let Some(place) = place {
                    self.choose_node(Node::Anchor(place));
                }
            }
            Act::Only => {
                if let Some(index) = now {
                    self.show_anchors(|n| n == index);
                }
            }
            Act::Vertices | Act::AllVertices => {
                let (Some(index), Some(model)) = (now, &self.model) else { return };
                let (list, pmx) = (model.doc.anchors(), model.doc.pmx());
                let bones = 0..pmx.bones.len() as i32;
                let which: Vec<usize> = match act {
                    Act::Vertices => vec![index],
                    _ => (0..list.len()).filter(|n| list[*n].visible && bones.contains(&list[*n].bone)).collect(),
                };
                let found: BTreeSet<usize> = which.into_iter().flat_map(|n| volumes::inside(pmx, list, n)).collect();
                self.pick_vertices(found);
            }
            Act::Tick(on) => {
                let count = self.model.as_ref().map_or(0, |m| m.doc.pmx().bones.len());
                self.anchors.ticked = if on { (0..count).collect() } else { BTreeSet::new() };
            }
        }
    }

    fn start_anchors(&mut self) {
        self.part_anchors();
        self.edit_list("Инициализация анкеров", |list, _| list.clear());
        self.anchors_ready();
        self.show_old_handle();
    }

    pub(super) fn show_anchors(&mut self, on: impl Fn(usize) -> bool) {
        if let Some(model) = &mut self.model {
            model.doc.show_anchors(|list| list.iter_mut().enumerate().for_each(|(n, a)| a.visible = on(n)));
        }
    }

    pub(super) fn turn_anchor(&mut self, index: usize) {
        if let Some(model) = &mut self.model {
            model.doc.show_anchors(|list| {
                if let Some(anchor) = list.get_mut(index) {
                    anchor.visible ^= true;
                }
            });
        }
    }

    fn add_anchors(&mut self, shape: Shape, bones: &[usize], even_short: bool) {
        let mut last = None;
        self.edit_list("Добавить анкер", |list, pmx| {
            for &bone in bones {
                if let Some(anchor) = volumes::along_bone(pmx, list, bone, shape, even_short) {
                    list.push(anchor);
                    last = Some(list.len() - 1);
                }
            }
        });
        if let Some(last) = last {
            self.choose_node(Node::Anchor(last));
        }
    }

    fn copy_anchor(&mut self, index: usize, with_mirror: bool) {
        let mut place = None;
        self.edit_list("Дублировать анкер", |list, _| place = volumes::duplicate(list, index, with_mirror));
        if let Some(place) = place {
            self.choose_node(Node::Anchor(place));
        }
    }

    /// У анкера есть отражение: спросить, нужна ли его копия. «Нет» — тоже ответ.
    fn copy_anchor_with(&mut self, index: usize) {
        self.choose(t!("Дублировать и отражение?"), move |app, yes| app.copy_anchor(index, yes));
    }

    pub(super) fn remove_anchors(&mut self, which: &[usize]) {
        let first = which.first().and_then(|n| self.anchor_list().get(*n)).map(|a| a.bone);
        self.edit_list("Удалить анкеры", |list, _| volumes::remove(list, which));
        self.choose_points([]);
        // Остаётся выбранной кость убранного анкера.
        let bone = first.and_then(|b| usize::try_from(b).ok());
        self.anchors.node = Some(bone.map_or(Node::Root, Node::Bone));
        (self.anchors.corner, self.anchors.target, self.anchors.masks) = (None, None, Default::default());
    }

    /// Delete в 3D-виде: разом уходят выбранные кости, тела, соединения и анкеры, чьи кнопки включены.
    /// Вершины так не удаляются: для них Shift+Delete.
    pub(super) fn delete_objects(&mut self, ctx: &egui::Context) {
        if !self.legacy() {
            return self.remove_selected();
        }
        let points = if self.anchors.pick { self.anchors.chosen_anchors() } else { Vec::new() };
        let [_, bones, bodies, joints] = self.old_chosen();
        if [&points, &bones, &bodies, &joints].iter().all(|l| l.is_empty()) {
            return;
        }
        self.confirm(
            t!("Вы действительно хотите удалить выбранные объекты?"),
            ctx,
            move |app, _| {
                if !points.is_empty() {
                    app.remove_anchors(&points);
                }
                let lists = [(List::Joints, joints), (List::Bodies, bodies), (List::Bones, bones)];
                let lists: Vec<_> = lists.into_iter().filter(|(_, chosen)| !chosen.is_empty()).collect();
                if let Some(model) = app.model.as_mut().filter(|_| !lists.is_empty()) {
                    let sections = lists.iter().fold(Sections::NONE, |all, (list, _)| all | list.sections());
                    model.doc.edit("Удалить объекты", sections, |p| {
                        lists.iter().for_each(|(list, chosen)| drop(ops::classic::remove(p, *list, chosen)));
                    });
                    lists.iter().for_each(|(list, _)| model.selection.of(*list).set(None));
                    model.reconcile();
                }
                app.show_old_handle();
            },
        );
    }

    /// Shift+Delete: выбранные вершины вместе с гранями на них.
    pub(super) fn delete_vertices(&mut self, ctx: &egui::Context) {
        // В прежнем виде выбор вершин действует, только пока включена их кнопка.
        if self.legacy() && self.old_chosen()[0].is_empty() {
            return;
        }
        self.confirm(
            t!("Удалить выбранную вершину?\n(Всё относящееся будет также удалено)"),
            ctx,
            |app, _| {
                let (label, erase) = ("Удалить вершины", |p: &mut Pmx, v: &[usize]| ops::remove_vertices(p, v).1.vertices);
                if app.legacy() {
                    app.count_and_tidy(label, erase);
                    app.show_old_handle();
                } else {
                    app.count_edit(label, ops::VERTEX_REMOVAL_SECTIONS, |p, v, _| erase(p, v));
                }
            },
        );
    }

    fn mirror_chosen(&mut self, ctx: &egui::Context) {
        let mut chosen = self.anchors.chosen_anchors();
        if chosen.is_empty() {
            return;
        }
        let list = self.anchor_list();
        chosen.retain(|n| list.get(*n).is_some_and(|a| !a.reflected && a.parent.is_none() && a.mirror.is_none()));
        if chosen.is_empty() {
            return self.result(t!("Среди выбранного нечего отражать."));
        }
        self.confirm(t!("Отразить выбранные анкеры?"), ctx, move |app, _| {
            // С конца: отражение встаёт следом за анкером и сдвигает остальные.
            app.edit_list("Отразить анкеры", |list, pmx| {
                chosen.iter().rev().for_each(|n| {
                    volumes::add_mirror(list, pmx, *n);
                });
            });
            app.choose_points([]);
        });
    }

    fn free_chosen(&mut self, ctx: &egui::Context) {
        let list = self.anchor_list();
        let mirror = |n: usize| list.get(n).and_then(|a| if a.reflected { Some(n) } else { a.mirror });
        let found: BTreeSet<usize> = self.anchors.chosen_anchors().into_iter().filter_map(mirror).collect();
        if !found.is_empty() {
            self.confirm(
                t!("Сделать отражения обычными анкерами? Связать их снова будет нельзя."),
                ctx,
                move |app, _| {
                    app.edit_list("Отделить отражения", |list, _| {
                        found.iter().for_each(|n| volumes::free_mirror(list, *n))
                    });
                },
            );
        }
    }

    fn anchors_from_weights(&mut self, ctx: &egui::Context) {
        let Some(model) = &self.model else { return };
        // Прежний вид сначала спрашивает, а считает под окошком «Состояние».
        let made = (!self.legacy()).then(|| volumes::from_weights(model.doc.pmx()));
        if made.as_ref().is_some_and(|made| made.is_empty()) {
            return self.result(t!("В модели нет весов, по которым можно сделать анкеры."));
        }
        let any = !model.doc.anchors().is_empty();
        let ask = t!("Будут сделаны анкеры вокруг вершин каждой кости по нынешним весам. Продолжить?");
        let text = match (self.legacy(), any) {
            (true, true) => t!("Все нынешние анкеры будут убраны. Продолжить?").to_owned(),
            (true, false) => t!(
                "Будут сделаны анкеры вокруг вершин каждой кости по нынешним весам.\nПродолжить?\n\n※Веса по этим анкерам выйдут не теми же.\nСчёт может занять очень много времени."
            )
            .to_owned(),
            (false, true) => format!("{ask}\n\n{}", t!("Нынешние анкеры будут удалены.")),
            (false, false) => ask.to_owned(),
        };
        self.confirm(text, ctx, move |app, _| {
            app.busily(t!("Отправка"), move |app| {
                let Some(model) = &app.model else { return };
                let made = made.unwrap_or_else(|| volumes::from_weights(model.doc.pmx()));
                if made.is_empty() {
                    return app.result(t!("В модели нет весов, по которым можно сделать анкеры."));
                }
                app.edit_list("Анкеры по весам", |list, _| *list = made);
                app.choose_points([]);
                app.anchors.node = Some(Node::Root);
            });
        });
    }

    fn weigh_by_anchors(&mut self, from: From, ctx: &egui::Context) {
        let list = self.anchor_list();
        let all = 0..list.len();
        let (chosen, text): (Vec<usize>, _) = match from {
            From::All => (all.collect(), t!("Раздать веса костей по всем анкерам?")),
            From::Shown => (all.filter(|n| list[*n].visible).collect(), t!("Раздать веса костей по видимым анкерам?")),
            From::Bones => {
                let bones = self.selected_all(List::Bones);
                let own = |a: &Anchor| a.parent.and_then(|p| list.get(p)).unwrap_or(a).bone;
                let on = |n: &usize| usize::try_from(own(&list[*n])).is_ok_and(|b| bones.contains(&b));
                (all.filter(on).collect(), t!("Раздать веса по анкерам выбранных костей?"))
            }
        };
        if chosen.is_empty() {
            return;
        }
        self.confirm(text, ctx, move |app, _| {
            let legacy = app.legacy();
            let Some(model) = &mut app.model else { return };
            let list = model.doc.anchors().to_vec();
            model.doc.edit("Веса по анкерам", Sections::VERTICES, |pmx| volumes::weigh::apply(pmx, &list, &chosen, legacy));
            app.result(t!("Веса обновлены."));
        });
    }

    // ───────────────────────────── файл ─────────────────────────────

    fn skeleton_dialog(&self) -> sabi_ui::files::FileDialog {
        let mut dialog = sabi_ui::files::FileDialog::new().add_filter(t!("Файлы PSK"), &["psk"]).add_filter(t!("Все файлы"), &["*"]);
        let beside = self.model.as_ref().and_then(|m| m.doc.path()).map(|p| p.with_extension("psk"));
        if let Some(path) = self.anchors.path.clone().or(beside) {
            if let Some(folder) = path.parent() {
                dialog = dialog.set_directory(folder);
            }
            dialog = dialog.set_file_name(file_name(&path));
        }
        dialog
    }

    fn save_skeleton(&mut self, all: bool, ctx: &egui::Context) {
        if let Some(text) = name_faults(self.anchor_list()) {
            return self.result(text);
        }
        let Some(path) = self.skeleton_dialog().save_file() else { return };
        let beside = self.model.as_ref().and_then(|m| m.doc.path()).map(|p| p.with_extension("psk"));
        if all && beside.as_ref() == Some(&path) {
            let text = t!(
                "Это тот же файл, в который анкеры пишутся вместе с моделью: при следующем сохранении модели в нём останутся одни анкеры. Продолжить?"
            );
            return self.confirm(text, ctx, move |app, _| app.write_skeleton(path, true));
        }
        self.write_skeleton(path, all);
    }

    pub(super) fn write_skeleton(&mut self, path: PathBuf, all: bool) {
        let Some(model) = &self.model else { return };
        let text = file::write(model.doc.pmx(), model.doc.anchors(), all);
        match std::fs::write(&path, text) {
            Ok(()) => self.anchors.path = Some(path),
            Err(e) => self.error = Some(t!("Не сохранено: {}", e)),
        }
    }

    /// Файл бросили в окно анкеров.
    pub(super) fn drop_skeleton(&mut self, path: PathBuf, ctx: &egui::Context) {
        if !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("psk")) {
            return;
        }
        if self.anchor_list().is_empty() {
            return self.load_skeleton(path);
        }
        self.confirm(t!("Нынешние анкеры будут заменены. Продолжить?"), ctx, move |app, _| {
            app.load_skeleton(path)
        });
    }

    // ───────────────────────────── клавиши ─────────────────────────────

    /// Что нажали: пункты меню и номера кнопок точек.
    pub(super) fn anchor_keys(&self, ctx: &egui::Context) -> (Vec<Act>, Vec<usize>) {
        let (mut hit, mut sides) = (Vec::new(), Vec::new());
        if ctx.text_edit_focused() || egui::Popup::is_any_open(ctx) || self.waits_answer() {
            return (hit, sides);
        }
        // Раньше меню: цифры блока действуют только с Ctrl.
        use egui::Key as K;
        for (n, key) in [K::Num1, K::Num2, K::Num3, K::Num4, K::Num5, K::Num6].into_iter().enumerate() {
            let held = ctx.input(|i| i.modifiers.command && i.key_pressed(key));
            if held && old_view::on_numpad(n as u8 + 1) && self.side_works(n) {
                ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, key));
                sides.push(n);
            }
        }
        let mut test = |keys: &str, act: Act| {
            if commands::parse_keys(keys).is_some_and(|(modifiers, key)| screen::pressed(ctx, modifiers, key)) {
                hit.push(act);
            }
        };
        MENU.iter().for_each(|(_, items)| each(items, &mut test));
        EXTRA.iter().for_each(|(keys, act)| test(keys, *act));
        // Ctrl+M в оригинале слышат и меню, и строка дерева; действует то, чему есть с чем работать.
        for act in &mut hit {
            if *act == Act::MirrorChosen && self.anchors.chosen.is_empty() {
                *act = Act::Mirror;
            }
        }
        hit.retain(|act| self.anchor_state(*act).1);
        (hit, sides)
    }

    // ───────────────────────────── 3D-вид ─────────────────────────────

    /// Проверить номера после чужих правок и заметить кость, выбранную в 3D-виде.
    pub(super) fn track_anchors(&mut self) {
        let counts: Vec<usize> = self.anchor_list().iter().map(|a| a.points.len()).collect();
        let bones = self.model.as_ref().map_or(0, |m| m.doc.pmx().bones.len());
        let own = &mut self.anchors;
        own.chosen.retain(|(a, k)| counts.get(*a).is_some_and(|count| k < count));
        let lives = match own.node {
            Some(Node::Anchor(n)) => n < counts.len(),
            Some(Node::Bone(b)) => b < bones,
            _ => true,
        };
        if !lives {
            own.node = None;
        }
        let bone = self.selected(List::Bones);
        let own = &mut self.anchors;
        if bone != own.last_bone {
            own.last_bone = bone;
            if own.chosen.is_empty()
                && let Some(bone) = bone
                && own.node != Some(Node::Bone(bone))
            {
                (own.node, own.reveal, own.corner, own.target, own.masks) = (Some(Node::Bone(bone)), true, None, None, Default::default());
            }
        }
    }

    /// Точки, видные в 3D-виде и доступные выбору.
    pub(super) fn anchor_points(&self, view: &PickView) -> Vec<((usize, usize), Vec2)> {
        if !self.anchors.show || !self.anchors.pick {
            return Vec::new();
        }
        let open = |(_, a): &(usize, &Anchor)| a.visible && !a.fixed && !a.reflected;
        let list = self.anchor_list().iter().enumerate().filter(open);
        let points = list.flat_map(|(n, a)| a.points[..a.free_points()].iter().enumerate().map(move |(k, p)| ((n, k), *p)));
        points.filter_map(|(id, p)| Some((id, view.project(p)?))).collect()
    }

    /// Щелчок в 3D-виде: точка под мышью, а если её нет — весь анкер.
    pub(super) fn click_anchor(&mut self, view: &PickView, at: Vec2, mode: SelectMode) {
        if !self.anchors.show || !self.anchors.pick {
            return;
        }
        let size = shade(0)[0] * 255.0 / self.old.pixels;
        let on = |p: &Vec2| on_dot(*p, size, at);
        let mut found: Vec<(usize, usize)> = self.anchor_points(view).into_iter().find(|(_, p)| on(p)).map(|f| f.0).into_iter().collect();
        if found.is_empty() {
            let (origin, direction) = view.ray(at);
            let list = self.anchor_list();
            let near = |n: usize| {
                let mut solid = Volumes::default();
                solid.add(volume(&list[n]), [0.0; 4], [0.0; 3]);
                let corners: Vec<Vec3> = solid.corners().collect();
                let hit = corners.as_chunks::<3>().0.iter().filter_map(|t| handle::crossing(*t, origin, direction));
                hit.min_by(f32::total_cmp).map(|away| (n, away))
            };
            let hit = (0..list.len()).filter(|n| list[*n].visible).filter_map(near).min_by(|a, b| a.1.total_cmp(&b.1));
            if let Some((n, _)) = hit {
                found = self.all_points(n).collect();
                let own = &mut self.anchors;
                (own.node, own.reveal, own.corner, own.target, own.masks) = (Some(Node::Anchor(n)), true, None, None, Default::default());
                self.follow_anchor(n);
            }
        }
        self.pick_points(found, mode);
    }

    pub(super) fn pick_points(&mut self, found: Vec<(usize, usize)>, mode: SelectMode) {
        let chosen = &mut self.anchors.chosen;
        match mode {
            SelectMode::Replace => *chosen = found.into_iter().collect(),
            SelectMode::Add => chosen.extend(found),
            SelectMode::Remove => chosen.retain(|p| !found.contains(p)),
        }
    }

    /// Передать анкеры видеокарте, если они изменились.
    pub(super) fn update_volumes(&mut self) {
        let Some(model) = &mut self.model else { return };
        let own = &mut self.anchors;
        let now = Drawn { list: model.doc.anchors().to_vec(), chosen: own.chosen.clone(), dots: own.pick, serial: model.serial };
        if own.drawn.as_ref() == Some(&now) || (own.drawn.is_none() && now.list.is_empty()) {
            return;
        }
        let mut out = Volumes::default();
        for (n, anchor) in now.list.iter().enumerate().filter(|(_, a)| a.visible) {
            let on = now.chosen.range((n, 0)..=(n, usize::MAX)).next().is_some();
            let [r, g, b] = anchor.color;
            let [alpha, ..] = shade(if on { 2 } else { 1 });
            out.add(volume(anchor), [r, g, b, alpha], if on { shade(5) } else { mode_color(anchor.mode) });
            if !now.dots || anchor.fixed || anchor.reflected {
                continue;
            }
            for (k, point) in anchor.points[..anchor.free_points()].iter().enumerate() {
                let size = shade(0)[0] * 255.0;
                out.point(*point, shade(if now.chosen.contains(&(n, k)) { 4 } else { 3 }), size);
            }
        }
        self.renderer.set_volumes(&self.gpu.device, &mut model.gpu, &out);
        own.drawn = Some(now);
    }
}

/// Что не так с именами: в файле анкеры ссылаются друг на друга по ним.
fn name_faults(list: &[Anchor]) -> Option<String> {
    let nameless = list.iter().filter(|a| a.name.is_empty()).count();
    let mut seen = BTreeSet::new();
    let twice: Vec<&str> = list.iter().map(|a| a.name.as_str()).filter(|n| !n.is_empty() && !seen.insert(*n)).collect();
    let mut text = String::new();
    if nameless > 0 {
        text += &format!("\n{}", t!("Анкеров без имени: {}.", nameless));
    }
    if !twice.is_empty() {
        text += &format!("\n{}", t!("Эти имена повторяются: {}.", twice.join(", ")));
    }
    (!text.is_empty()).then(|| format!("{}{text}", t!("Исправьте имена анкеров.")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_point_is_caught_by_the_square_it_is_drawn_with() {
        let caught = |size, x| on_dot(Vec2::new(50.0, 50.0), size, Vec2::new(x, 50.0));
        assert!(caught(10.0, 55.0) && !caught(10.0, 55.5));
        assert!(caught(20.0, 60.0) && !caught(4.0, 53.0), "другой размер в Anchor.txt");
    }
}
