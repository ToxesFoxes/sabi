//! Панели, которые перетаскивают мышью: рядом друг с другом, вкладками или в отдельное окно.
//!
//! Расположение — дерево: деления окна на части, а на концах — группы вкладок. Панель узнаётся по ключу,
//! что в ней показать — решает программа ([`Host`]).

use egui::{
    self, Align2, Color32, CornerRadius, CursorIcon, FontId, Id, Key, LayerId, Order, Pos2, Rect, Role, Sense, Stroke, StrokeKind, Ui,
    UiBuilder, Vec2, ViewportId, WidgetInfo, pos2, vec2,
};
use serde::{Deserialize, Serialize};

use crate::icons::{self, Icon};

/// Просвет между панелями: за него же их и раздвигают.
const GAP: f32 = 5.0;
/// Высота полоски с вкладками.
const STRIP: f32 = 27.0;
/// Меньше этого часть окна не сжимается.
const LEAST: f32 = 70.0;
/// Полоса у края всего окна: брошенная в неё панель встаёт вдоль этого края.
const RIM: f32 = 14.0;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Node {
    Tabs {
        tabs: Vec<String>,
        active: usize,
    },
    Split {
        /// Части стоят в ряд слева направо, иначе — сверху вниз.
        across: bool,
        parts: Vec<Part>,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Part {
    /// Размер вдоль деления в точках экрана. Часть с главной панелью берёт всё, что осталось.
    pub size: f32,
    pub node: Node,
}

/// Группа панелей в своём окне.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Float {
    pub tabs: Vec<String>,
    pub active: usize,
    pub size: [f32; 2],
    pub place: Option<[f32; 2]>,
}

/// Расположение панелей.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Dock {
    pub root: Option<Node>,
    pub floats: Vec<Float>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
    Top,
    Bottom,
}

/// Куда поставить панель. Группа называется любой панелью из неё.
#[derive(Clone, Debug, PartialEq)]
pub enum Spot {
    Tab { beside: String, index: usize },
    Beside { beside: String, side: Side },
    Edge(Side),
    Window { place: Option<[f32; 2]>, size: [f32; 2] },
}

/// Что попросили сделать с панелями.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    Show(String),
    Close(String),
    Expand(String),
    Put(String, Spot),
    /// Граница после части `index` деления `path` переехала в `to`.
    Resize {
        path: Vec<usize>,
        index: usize,
        to: f32,
    },
}

/// Программа, которой принадлежат панели.
pub trait Host {
    fn title(&self, key: &str) -> String;
    fn icon(&self, key: &str) -> Icon;
    /// Отступ содержимого от краёв панели.
    fn margin(&self, key: &str) -> f32;
    fn show(&mut self, ui: &mut Ui, key: &str);
    /// Меню панели: правая кнопка на вкладке или точки в конце полоски.
    fn menu(&mut self, ui: &mut Ui, key: &str, place: &Whereabouts<'_>) -> Option<Act>;
    /// Что показать, когда закрыто всё.
    fn empty(&mut self, ui: &mut Ui) -> Option<Act>;
    /// Вызывается внутри каждого отдельного окна: например, для горячих клавиш.
    fn window(&mut self, _ctx: &egui::Context) {}
}

/// Где стоит панель, о которой меню.
pub struct Whereabouts<'a> {
    pub dock: &'a Dock,
    pub floating: bool,
    pub expanded: bool,
}

struct Held {
    key: String,
    /// Место указателя на экране, а без окна (в тестах) — в самом окне.
    at: Pos2,
    from: ViewportId,
    dropped: bool,
}

/// То, что не сохраняется: что тащат и что развёрнуто.
#[derive(Default)]
pub struct State {
    held: Option<Held>,
    expanded: Option<String>,
    area: Option<Rect>,
    /// С каким размером и где открыты отдельные окна: пока окно живо, оно само решает, где ему стоять.
    opened: Vec<Float>,
}

impl State {
    pub fn is_dragging(&self) -> bool {
        self.held.is_some()
    }
    /// Место панелей в прошлом кадре.
    pub fn area(&self) -> Option<Rect> {
        self.area
    }
    /// Ничего не тащат и ничего не развёрнуто: например, выбрали другой макет.
    pub fn calm(&mut self) {
        (self.held, self.expanded) = (None, None);
        self.opened.clear();
    }
    pub fn expanded(&self) -> Option<&str> {
        self.expanded.as_deref()
    }
}

pub struct Options<'a> {
    /// Панели, которым достаётся свободное место, по старшинству: старшая из тех, что есть в делении.
    pub main: &'a [&'a str],
    /// Панели закреплены: не таскаются, а у одиночных нет полоски с названием.
    pub locked: bool,
    /// Заголовок отдельного окна дополняется этим именем.
    pub app: &'a str,
}

pub fn tabs<const N: usize>(keys: [&str; N]) -> Node {
    Node::Tabs { tabs: keys.map(str::to_owned).to_vec(), active: 0 }
}

pub fn row<const N: usize>(parts: [(f32, Node); N]) -> Node {
    Node::Split { across: true, parts: parts.map(|(size, node)| Part { size, node }).into() }
}

pub fn column<const N: usize>(parts: [(f32, Node); N]) -> Node {
    Node::Split { across: false, parts: parts.map(|(size, node)| Part { size, node }).into() }
}

// ─────────────── дерево ───────────────

impl Node {
    fn visit<'a>(&'a self, see: &mut dyn FnMut(&'a str)) {
        match self {
            Node::Tabs { tabs, .. } => tabs.iter().for_each(|t| see(t)),
            Node::Split { parts, .. } => parts.iter().for_each(|p| p.node.visit(see)),
        }
    }

    pub fn keys(&self) -> Vec<&str> {
        let mut keys = Vec::new();
        self.visit(&mut |k| keys.push(k));
        keys
    }

    fn has(&self, key: &str) -> bool {
        self.keys().contains(&key)
    }

    /// Группа, где стоит панель.
    fn group(&mut self, key: &str) -> Option<&mut Node> {
        match self {
            Node::Tabs { tabs, .. } => tabs.iter().any(|t| t == key).then_some(self),
            Node::Split { parts, .. } => parts.iter_mut().find_map(|p| p.node.group(key)),
        }
    }

    fn retain(&mut self, keep: &mut dyn FnMut(&str) -> bool) {
        match self {
            Node::Tabs { tabs, active } => {
                let chosen = tabs.get(*active).cloned();
                let before = *active;
                tabs.retain(|t| keep(t));
                *active = tabs.iter().position(|t| Some(t) == chosen.as_ref()).unwrap_or(before.min(tabs.len().saturating_sub(1)));
            }
            Node::Split { parts, .. } => parts.iter_mut().for_each(|p| p.node.retain(keep)),
        }
    }

    /// Убрать пустые группы и лишние деления: деление из одной части и деление в таком же делении.
    fn tidy(self) -> Option<Node> {
        match self {
            Node::Tabs { ref tabs, .. } => (!tabs.is_empty()).then_some(self),
            Node::Split { across, parts } => {
                let mut flat: Vec<Part> = Vec::new();
                for part in parts {
                    match part.node.tidy() {
                        Some(Node::Split { across: same, parts: inner }) if same == across => {
                            let whole: f32 = inner.iter().map(|p| p.size).sum();
                            let by = part.size / whole.max(1.0);
                            flat.extend(inner.into_iter().map(|p| Part { size: p.size * by, node: p.node }));
                        }
                        Some(node) => flat.push(Part { size: part.size, node }),
                        None => {}
                    }
                }
                if flat.len() < 2 { flat.pop().map(|p| p.node) } else { Some(Node::Split { across, parts: flat }) }
            }
        }
    }

    /// Записать в дерево размеры, которые части занимают сейчас.
    fn measure(&mut self, area: Rect, main: &[&str]) {
        if let Node::Split { across, parts } = self {
            let rects = share(area, *across, parts, main);
            for (part, rect) in parts.iter_mut().zip(rects) {
                part.size = rect.size()[usize::from(!*across)];
                part.node.measure(rect, main);
            }
        }
    }

    fn at(&mut self, path: &[usize]) -> Option<&mut Node> {
        match (path.split_first(), self) {
            (None, node) => Some(node),
            (Some((first, rest)), Node::Split { parts, .. }) => parts.get_mut(*first)?.node.at(rest),
            _ => None,
        }
    }
}

/// Поделить место между частями.
fn share(area: Rect, across: bool, parts: &[Part], main: &[&str]) -> Vec<Rect> {
    let axis = usize::from(!across);
    let room = (area.size()[axis] - GAP * (parts.len().saturating_sub(1)) as f32).max(1.0);
    let wanted: Vec<f32> = parts.iter().map(|p| p.size.max(1.0)).collect();
    let free = main.iter().find_map(|m| parts.iter().position(|p| p.node.has(m)));
    let whole: f32 = wanted.iter().sum();
    let sizes: Vec<f32> = match free {
        Some(free) => {
            let fixed = whole - wanted[free];
            // Главной панели всегда остаётся хоть четверть места.
            let most = (room - LEAST.max(room * 0.25)).max(0.0);
            let by = if fixed > most { most / fixed } else { 1.0 };
            (0..parts.len()).map(|i| if i == free { room - fixed * by } else { wanted[i] * by }).collect()
        }
        None => wanted.iter().map(|w| w * room / whole).collect(),
    };
    let mut at = area.min[axis];
    let place = |size: f32| {
        let mut rect = area;
        (rect.min[axis], rect.max[axis]) = (at, at + size);
        at += size + GAP;
        rect
    };
    sizes.into_iter().map(place).collect()
}

impl Side {
    fn across(self) -> bool {
        matches!(self, Side::Left | Side::Right)
    }
    fn first(self) -> bool {
        matches!(self, Side::Left | Side::Top)
    }
    /// Полоса такой доли у этого края.
    fn strip(self, rect: Rect, part: f32) -> Rect {
        let size = rect.size() * part;
        match self {
            Side::Left => rect.with_max_x(rect.left() + size.x),
            Side::Right => rect.with_min_x(rect.right() - size.x),
            Side::Top => rect.with_max_y(rect.top() + size.y),
            Side::Bottom => rect.with_min_y(rect.bottom() - size.y),
        }
    }
}

impl Dock {
    pub fn new(root: Node) -> Self {
        Self { root: Some(root), floats: Vec::new() }
    }

    pub fn has(&self, key: &str) -> bool {
        self.root.as_ref().is_some_and(|r| r.has(key)) || self.is_floating(key)
    }

    pub fn is_floating(&self, key: &str) -> bool {
        self.floats.iter().any(|f| f.tabs.iter().any(|t| t == key))
    }

    /// Место группы с этой панелью в главном окне.
    fn rect(&self, key: &str, area: Rect, main: &[&str]) -> Option<Rect> {
        let mut groups = Vec::new();
        lay(self.root.as_ref()?, area, main, &mut Vec::new(), &mut groups, &mut Vec::new());
        groups.into_iter().find(|g| g.tabs.iter().any(|t| t == key)).map(|g| g.rect)
    }

    fn retain(&mut self, keep: &mut dyn FnMut(&str) -> bool) {
        if let Some(root) = &mut self.root {
            root.retain(keep);
        }
        for float in &mut self.floats {
            float.tabs.retain(|t| keep(t));
            float.active = float.active.min(float.tabs.len().saturating_sub(1));
        }
        self.floats.retain(|f| !f.tabs.is_empty());
        self.root = self.root.take().and_then(Node::tidy);
    }

    pub fn close(&mut self, key: &str) {
        self.retain(&mut |k| k != key);
    }

    /// Привести в порядок прочитанное из файла: чужие и повторные панели уходят, негодные размеры тоже.
    pub fn mend(&mut self, known: &[&str]) {
        fn sizes(node: &mut Node) {
            if let Node::Split { parts, .. } = node {
                for part in parts {
                    part.size = if part.size.is_finite() { part.size.clamp(1.0, 20_000.0) } else { 200.0 };
                    sizes(&mut part.node);
                }
            }
        }
        let mut seen: Vec<String> = Vec::new();
        self.retain(&mut |key| {
            let fresh = known.contains(&key) && !seen.iter().any(|s| s == key);
            seen.push(key.to_owned());
            fresh
        });
        if let Some(root) = &mut self.root {
            sizes(root);
        }
        for float in &mut self.floats {
            float.size = float.size.map(|s| if s.is_finite() { s.clamp(160.0, 8000.0) } else { 400.0 });
            float.place = float.place.filter(|p| p.iter().all(|v| v.is_finite()));
        }
    }

    /// Показать панель: выбрать её вкладку.
    pub fn activate(&mut self, key: &str) {
        if let Some(Node::Tabs { tabs, active }) = self.root.as_mut().and_then(|r| r.group(key)) {
            *active = tabs.iter().position(|t| t == key).unwrap_or(*active);
        }
        for float in &mut self.floats {
            if let Some(i) = float.tabs.iter().position(|t| t == key) {
                float.active = i;
            }
        }
    }

    /// Поставить панель на место, откуда бы она ни взялась. `area` — всё место панелей.
    pub fn put(&mut self, key: &str, spot: &Spot, area: Rect, main: &[&str]) {
        let target = match spot {
            Spot::Tab { beside, .. } | Spot::Beside { beside, .. } => Some(beside.as_str()),
            _ => None,
        };
        if target == Some(key) || target.is_some_and(|t| !self.has(t)) {
            return;
        }
        if let Some(root) = &mut self.root {
            root.measure(area, main);
        }
        let mut index = if let Spot::Tab { index, .. } = spot { *index } else { 0 };
        // Своя прежняя вкладка левее места вставки сдвигает его.
        if let (Some(target), Some(Node::Tabs { tabs, .. })) = (target, self.root.as_mut().and_then(|r| r.group(key)))
            && tabs.iter().any(|t| t == target)
            && tabs.iter().position(|t| t == key).is_some_and(|own| own < index)
        {
            index -= 1;
        }
        self.close(key);
        let own = Node::Tabs { tabs: vec![key.to_owned()], active: 0 };
        match spot {
            Spot::Window { place, size } => {
                self.floats.push(Float { tabs: vec![key.to_owned()], active: 0, size: *size, place: *place });
            }
            Spot::Tab { beside, .. } => {
                if let Some(Node::Tabs { tabs, active }) = self.root.as_mut().and_then(|r| r.group(beside)) {
                    index = index.min(tabs.len());
                    tabs.insert(index, key.to_owned());
                    *active = index;
                } else if let Some(float) = self.floats.iter_mut().find(|f| f.tabs.contains(beside)) {
                    index = index.min(float.tabs.len());
                    float.tabs.insert(index, key.to_owned());
                    float.active = index;
                }
            }
            Spot::Beside { beside, side } => {
                let half = self.rect(beside, area, main).map_or(200.0, |r| r.size()[usize::from(!side.across())] * 0.5);
                if let Some(group) = self.root.as_mut().and_then(|r| r.group(beside)) {
                    let old = std::mem::replace(group, Node::Tabs { tabs: Vec::new(), active: 0 });
                    let [first, second] = if side.first() { [own, old] } else { [old, own] };
                    let half = |node| Part { size: half, node };
                    *group = Node::Split { across: side.across(), parts: vec![half(first), half(second)] };
                } else {
                    self.put(key, &Spot::Edge(*side), area, main);
                }
            }
            Spot::Edge(side) => {
                self.root = Some(match self.root.take() {
                    None => own,
                    Some(old) => {
                        let whole = area.size()[usize::from(!side.across())];
                        let part = whole * 0.25;
                        // В таком же делении новая часть встаёт с краю, иначе окно делится заново.
                        let (across, mut parts) = match old {
                            Node::Split { across, parts } if across == side.across() => (across, parts),
                            old => (side.across(), vec![Part { size: whole - part, node: old }]),
                        };
                        let at = if side.first() { 0 } else { parts.len() };
                        parts.insert(at, Part { size: part, node: own });
                        Node::Split { across, parts }
                    }
                });
            }
        }
        self.root = self.root.take().and_then(Node::tidy);
        self.activate(key);
    }

    fn resize(&mut self, path: &[usize], index: usize, to: f32, area: Rect, main: &[&str]) {
        let Some(root) = &mut self.root else { return };
        root.measure(area, main);
        let mut rect = area;
        let mut node = &*root;
        for step in path {
            let Node::Split { across, parts } = node else { return };
            let Some(inner) = share(rect, *across, parts, main).get(*step).copied() else { return };
            rect = inner;
            node = &parts[*step].node;
        }
        if let Some(Node::Split { across, parts }) = root.at(path) {
            let rects = share(rect, *across, parts, main);
            let (Some(first), true) = (rects.get(index), index + 1 < parts.len()) else { return };
            let both = parts[index].size + parts[index + 1].size;
            let least = LEAST.min(both * 0.5);
            let size = (to - first.min[usize::from(!*across)]).clamp(least, both - least);
            (parts[index].size, parts[index + 1].size) = (size, both - size);
        }
    }

    pub fn apply(&mut self, act: &Act, state: &mut State, area: Rect, main: &[&str]) {
        match act {
            Act::Show(key) => self.activate(key),
            Act::Close(key) => {
                if let Some(root) = &mut self.root {
                    root.measure(area, main);
                }
                self.close(key);
            }
            Act::Expand(key) => {
                state.expanded = if state.expanded.is_some() { None } else { Some(key.clone()) };
                self.activate(key);
            }
            Act::Put(key, spot) => {
                state.expanded = None;
                self.put(key, spot, area, main);
            }
            Act::Resize { path, index, to } => self.resize(path, *index, *to, area, main),
        }
        if state.expanded.as_deref().is_some_and(|k| !self.root.as_ref().is_some_and(|r| r.has(k))) {
            state.expanded = None;
        }
    }
}

// ─────────────── на экране ───────────────

struct Group {
    rect: Rect,
    tabs: Vec<String>,
    active: usize,
}

struct Border {
    rect: Rect,
    path: Vec<usize>,
    index: usize,
    across: bool,
}

fn lay(node: &Node, area: Rect, main: &[&str], path: &mut Vec<usize>, groups: &mut Vec<Group>, borders: &mut Vec<Border>) {
    match node {
        Node::Tabs { tabs, active } => groups.push(Group { rect: area, tabs: tabs.clone(), active: *active }),
        Node::Split { across, parts } => {
            let rects = share(area, *across, parts, main);
            for (i, (part, rect)) in parts.iter().zip(&rects).enumerate() {
                path.push(i);
                lay(&part.node, *rect, main, path, groups, borders);
                path.pop();
                if let Some(next) = rects.get(i + 1) {
                    let rect = if *across {
                        Rect::from_min_max(rect.right_top(), next.left_bottom())
                    } else {
                        Rect::from_min_max(rect.left_bottom(), next.right_top())
                    };
                    borders.push(Border { rect, path: path.clone(), index: i, across: *across });
                }
            }
        }
    }
}

/// Показать панели во всём свободном месте `ui`. Возвращает, поменялось ли расположение.
pub fn show(ui: &mut Ui, dock: &mut Dock, state: &mut State, options: &Options<'_>, host: &mut dyn Host) -> bool {
    let area = ui.available_rect_before_wrap();
    ui.allocate_rect(area, Sense::hover());
    ui.painter().rect_filled(area, 0.0, ui.visuals().extreme_bg_color);
    state.area = Some(area);
    let before = dock.clone();
    let mut acts: Vec<Act> = Vec::new();
    let (mut groups, mut borders) = (Vec::new(), Vec::new());
    let expanded = state.expanded.clone();
    match (&dock.root, &expanded) {
        (Some(root), Some(key)) => {
            lay(root, area, options.main, &mut Vec::new(), &mut groups, &mut borders);
            groups.retain(|g| g.tabs.contains(key));
            groups.iter_mut().for_each(|g| g.rect = area);
            borders.clear();
        }
        (Some(root), None) => lay(root, area, options.main, &mut Vec::new(), &mut groups, &mut borders),
        (None, _) => {
            let mut child = ui.new_child(UiBuilder::new().max_rect(area.shrink(24.0)).id_salt("пусто"));
            acts.extend(host.empty(&mut child));
        }
    }
    // Главная панель — последней: правки из остальных панелей видны в ней в том же кадре.
    let late = |tabs: &[String], active: usize| options.main.first().is_some_and(|m| tabs.get(active).is_some_and(|t| t == m));
    groups.sort_by_key(|g| late(&g.tabs, g.active));
    for group in &groups {
        show_group(ui, group, dock, state, options, host, false, &mut acts);
    }
    for border in &borders {
        let id = ui.scope_id().with(("граница", &border.path, border.index));
        let grip = border.rect.expand2(if border.across { vec2(2.0, 0.0) } else { vec2(0.0, 2.0) });
        let response = ui.interact(grip, id, Sense::drag());
        let cursor = if border.across { CursorIcon::ResizeHorizontal } else { CursorIcon::ResizeVertical };
        if response.hovered() || response.dragged() {
            ui.ctx().set_cursor_icon(cursor);
            ui.painter().rect_filled(border.rect.shrink(1.5), 2.0, ui.visuals().selection.bg_fill);
        }
        if let Some(at) = response.interact_pointer_pos().filter(|_| response.dragged()) {
            let to = at[usize::from(!border.across)] - GAP * 0.5;
            acts.push(Act::Resize { path: border.path.clone(), index: border.index, to });
        }
    }
    drag(ui, area, &groups, dock, state, host, &mut acts);
    windows(ui, dock, state, options, host, &mut acts);
    acts.iter().for_each(|act| dock.apply(act, state, area, options.main));
    if !acts.is_empty() {
        ui.ctx().request_repaint();
    }
    *dock != before
}

#[expect(clippy::too_many_arguments, reason = "всё нужно и группе в окне, и группе в дереве")]
fn show_group(
    ui: &mut Ui,
    group: &Group,
    dock: &Dock,
    state: &mut State,
    options: &Options<'_>,
    host: &mut dyn Host,
    floating: bool,
    acts: &mut Vec<Act>,
) {
    let visuals = ui.visuals().clone();
    let round = if floating { 0.0 } else { 6.0 };
    ui.painter().rect_filled(group.rect, round, visuals.panel_fill);
    let Some(key) = group.tabs.get(group.active) else { return };
    let expanded = state.expanded.is_some() && !floating;
    let bare = options.locked && group.tabs.len() == 1 && !expanded && !floating;
    let mut inside = group.rect;
    if !bare {
        let strip = Rect::from_min_size(group.rect.min, vec2(group.rect.width(), STRIP));
        inside.min.y = strip.bottom();
        show_strip(ui, strip, group, dock, state, options, host, floating, acts);
    }
    let margin = host.margin(key);
    let inner = inside.shrink(margin);
    if inner.width() < 8.0 || inner.height() < 8.0 {
        return;
    }
    let mut child = ui.new_child(UiBuilder::new().max_rect(inner).id_salt(("панель", key)));
    child.set_clip_rect(inside.intersect(ui.clip_rect()));
    host.show(&mut child, key);
}

#[expect(clippy::too_many_arguments, reason = "как у группы")]
fn show_strip(
    ui: &mut Ui,
    strip: Rect,
    group: &Group,
    dock: &Dock,
    state: &mut State,
    options: &Options<'_>,
    host: &mut dyn Host,
    floating: bool,
    acts: &mut Vec<Act>,
) {
    let visuals = ui.visuals().clone();
    let font = FontId::proportional(12.5);
    let expanded = state.expanded.is_some() && !floating;
    let place = Whereabouts { dock, floating, expanded };
    let titles: Vec<String> = group.tabs.iter().map(|k| host.title(k)).collect();
    let widths: Vec<f32> =
        titles.iter().map(|t| ui.painter().layout_no_wrap(t.clone(), font.clone(), Color32::WHITE).size().x + 25.0 + 22.0).collect();
    let room = strip.width() - 30.0;
    let by = (room / widths.iter().sum::<f32>().max(1.0)).min(1.0);
    let mut x = strip.left() + 2.0;
    for (i, ((key, title), wide)) in group.tabs.iter().zip(&titles).zip(&widths).enumerate() {
        let rect = Rect::from_min_size(pos2(x, strip.top() + 2.0), vec2(wide * by - 2.0, STRIP - 3.0));
        x += wide * by;
        let id = Id::unique(("вкладка", key));
        let response = ui.interact(rect, id, if options.locked { Sense::click() } else { Sense::click_and_drag() });
        response.widget_info(|| WidgetInfo::selected(Role::Tab, true, i == group.active, title));
        let held = state.held.as_ref().is_some_and(|h| h.key == *key);
        let (on, over) = (i == group.active, response.hovered());
        let fill = match (on, over) {
            (true, _) => visuals.widgets.inactive.weak_bg_fill,
            (_, true) => visuals.widgets.hovered.weak_bg_fill.gamma_multiply(0.6),
            _ => Color32::TRANSPARENT,
        };
        let round = CornerRadius { nw: 5, ne: 5, sw: 0, se: 0 };
        ui.painter().rect_filled(rect, round, if held { fill.gamma_multiply(0.4) } else { fill });
        if on && group.tabs.len() > 1 {
            ui.painter().hline(rect.x_range().shrink(4.0), rect.bottom(), Stroke::new(2.0, visuals.hyperlink_color));
        }
        let color = if on { visuals.text_color() } else { visuals.weak_text_color() };
        icons::paint(ui.painter(), Rect::from_center_size(rect.left_center() + vec2(12.0, 0.0), Vec2::splat(12.0)), host.icon(key), color);
        let cross = Rect::from_center_size(rect.right_center() - vec2(10.0, 0.0), Vec2::splat(14.0));
        let text = Rect::from_min_max(rect.min + vec2(22.0, 0.0), pos2(cross.left() - 1.0, rect.bottom()));
        ui.painter().with_clip_rect(text.intersect(ui.clip_rect())).text(
            text.left_center(),
            Align2::LEFT_CENTER,
            title,
            font.clone(),
            color,
        );
        // Крестик виден под мышью, а у закреплённых панелей его нет вовсе.
        if !options.locked && rect.width() > 60.0 {
            let close = ui.interact(cross, id.with("крестик"), Sense::click());
            close.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("× {title}")));
            if over || close.hovered() {
                if close.hovered() {
                    ui.painter().rect_filled(cross, 3.0, visuals.widgets.hovered.bg_fill);
                }
                let c = cross.center();
                for d in [vec2(3.0, 3.0), vec2(3.0, -3.0)] {
                    ui.painter().line_segment([c - d, c + d], Stroke::new(1.2, color));
                }
            }
            if close.clicked() {
                acts.push(Act::Close(key.clone()));
                continue;
            }
        }
        if response.double_clicked() && !floating {
            acts.push(Act::Expand(key.clone()));
        } else if response.clicked() || response.drag_started() {
            acts.push(Act::Show(key.clone()));
        }
        if response.drag_started() && !expanded {
            state.held = Some(Held { key: key.clone(), at: Pos2::ZERO, from: ui.ctx().viewport_id(), dropped: false });
        }
        response.context_menu(|ui| acts.extend(host.menu(ui, key, &place)));
    }
    let Some(key) = group.tabs.get(group.active) else { return };
    let dots = Rect::from_center_size(strip.right_center() - vec2(15.0, 0.0), vec2(22.0, 20.0));
    let mut child = ui.new_child(UiBuilder::new().max_rect(dots).id_salt(("точки", key)));
    child.spacing_mut().button_padding = Vec2::ZERO;
    let button = egui::Button::new("").frame(false).min_size(dots.size());
    let (response, inner) = egui::containers::menu::MenuButton::from_button(button).ui(&mut child, |ui| host.menu(ui, key, &place));
    acts.extend(inner.and_then(|i| i.inner));
    let title = host.title(key);
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("⋮ {title}")));
    let color = if response.hovered() { visuals.strong_text_color() } else { visuals.weak_text_color() };
    for dy in [-4.5, 0.0, 4.5] {
        ui.painter().circle_filled(dots.center() + vec2(0.0, dy), 1.5, color);
    }
}

/// Место окна на экране: от него считаются указатели разных окон.
fn origin(ctx: &egui::Context, of: ViewportId) -> Vec2 {
    ctx.input_for(of, |i| i.viewport().inner_rect).map_or(Vec2::ZERO, |r| r.min.to_vec2())
}

/// Следить за указателем в том окне, где начали тащить.
fn follow(ctx: &egui::Context, state: &mut State) {
    let here = ctx.viewport_id();
    let Some(held) = state.held.as_mut().filter(|h| h.from == here && !h.dropped) else { return };
    let (at, down, cancel) = ctx.input(|i| (i.pointer.interact_pos(), i.pointer.any_down(), i.key_pressed(Key::Escape)));
    if let Some(at) = at {
        held.at = at + origin(ctx, here);
    }
    if cancel {
        state.held = None;
    } else if !down {
        held.dropped = true;
        ctx.request_repaint_of(ViewportId::ROOT);
    } else {
        ctx.set_cursor_icon(CursorIcon::Grabbing);
        ctx.request_repaint_of(ViewportId::ROOT);
    }
}

fn drag(ui: &Ui, area: Rect, groups: &[Group], dock: &Dock, state: &mut State, host: &dyn Host, acts: &mut Vec<Act>) {
    let ctx = ui.ctx().clone();
    follow(&ctx, state);
    let Some(held) = &state.held else { return };
    let at = held.at - origin(&ctx, ctx.viewport_id());
    // Пока указатель над своим отдельным окном, панель никуда не просится.
    let home = held.from != ctx.viewport_id() && ctx.input_for(held.from, |i| i.viewport().outer_rect).is_some_and(|r| r.contains(held.at));
    let found = if home { None } else { spot(at, area, groups, &held.key, dock, &ctx, held.at) };
    let accent = ui.visuals().hyperlink_color;
    let painter = ctx.layer_painter(LayerId::new(Order::Tooltip, Id::unique("перенос панели")));
    if let Some((_, preview)) = &found {
        painter.rect(*preview, 6.0, accent.gamma_multiply(0.22), Stroke::new(2.0, accent), StrokeKind::Inside);
    }
    // Ярлык у указателя: видно, что именно тащат.
    let color = ui.visuals().strong_text_color();
    let text = painter.layout_no_wrap(host.title(&held.key), FontId::proportional(12.5), color);
    let chip = Rect::from_min_size(at + vec2(14.0, 10.0), text.size() + vec2(34.0, 10.0));
    painter.rect(chip, 5.0, ui.visuals().widgets.active.weak_bg_fill, Stroke::new(1.0, accent), StrokeKind::Inside);
    icons::paint(&painter, Rect::from_center_size(chip.left_center() + vec2(14.0, 0.0), Vec2::splat(12.0)), host.icon(&held.key), color);
    painter.galley(chip.min + vec2(26.0, 5.0), text, color);
    if held.dropped {
        if let Some((spot, _)) = found {
            acts.push(Act::Put(held.key.clone(), spot));
        }
        state.held = None;
    }
}

/// Что будет, если отпустить панель здесь, и где она тогда встанет.
fn spot(at: Pos2, area: Rect, groups: &[Group], key: &str, dock: &Dock, ctx: &egui::Context, screen: Pos2) -> Option<(Spot, Rect)> {
    if !ctx.content_rect().contains(at) {
        // Мимо окна программы: своё окно. Одиночка в своём окне просто переезжает.
        let size = dock.floats.iter().find(|f| f.tabs.iter().any(|t| t == key)).map(|f| f.size);
        let size = size.or_else(|| {
            let rect = groups.iter().find(|g| g.tabs.iter().any(|t| t == key))?.rect;
            Some([rect.width().clamp(240.0, 900.0), rect.height().clamp(180.0, 700.0)])
        });
        let place = Some([screen.x - 60.0, screen.y - 12.0]);
        return Some((Spot::Window { place, size: size.unwrap_or([400.0, 320.0]) }, Rect::NOTHING));
    }
    if !area.contains(at) {
        return None;
    }
    let sides = [
        (Side::Left, at.x - area.left()),
        (Side::Right, area.right() - at.x),
        (Side::Top, at.y - area.top()),
        (Side::Bottom, area.bottom() - at.y),
    ];
    let alone = groups.len() == 1 && groups[0].tabs.len() == 1 && groups[0].tabs[0] == key;
    if let Some((side, _)) = sides.iter().find(|(side, d)| *d < if *side == Side::Top { 5.0 } else { RIM }) {
        return (!alone).then(|| (Spot::Edge(*side), side.strip(area, 0.25)));
    }
    let group = groups.iter().find(|g| g.rect.contains(at))?;
    // Группа называется соседом: сама панель из неё сейчас уйдёт.
    let beside = group.tabs.iter().find(|t| *t != key)?.clone();
    let rect = group.rect;
    if at.y < rect.top() + STRIP {
        let centers: Vec<f32> = group.tabs.iter().map(|t| tab_center(ctx, t).unwrap_or(rect.left())).collect();
        let index = centers.iter().filter(|c| **c < at.x).count();
        let x = match index.checked_sub(1).and_then(|i| tab_rect(ctx, &group.tabs[i])) {
            Some(tab) => tab.right(),
            None => rect.left() + 2.0,
        };
        let mark = Rect::from_min_max(pos2(x - 2.0, rect.top()), pos2(x + 2.0, rect.top() + STRIP));
        return Some((Spot::Tab { beside, index }, mark));
    }
    let (dx, dy) = ((at.x - rect.left()) / rect.width(), (at.y - rect.top()) / rect.height());
    let near = [(Side::Left, dx), (Side::Right, 1.0 - dx), (Side::Top, dy), (Side::Bottom, 1.0 - dy)];
    let (side, close) = near.into_iter().min_by(|a, b| a.1.total_cmp(&b.1))?;
    Some(if close < 0.28 {
        (Spot::Beside { beside, side }, side.strip(rect, 0.5))
    } else {
        (Spot::Tab { beside, index: group.tabs.len() }, rect)
    })
}

fn tab_rect(ctx: &egui::Context, key: &str) -> Option<Rect> {
    ctx.read_response(Id::unique(("вкладка", key))).map(|r| r.rect)
}

fn tab_center(ctx: &egui::Context, key: &str) -> Option<f32> {
    tab_rect(ctx, key).map(|r| r.center().x)
}

/// Отдельные окна. Закрытое окно возвращает свои панели в главное.
fn windows(ui: &Ui, dock: &mut Dock, state: &mut State, options: &Options<'_>, host: &mut dyn Host, acts: &mut Vec<Act>) {
    let ctx = ui.ctx().clone();
    state.opened.retain(|o| dock.floats.iter().any(|f| f.tabs[0] == o.tabs[0]));
    let mut order: Vec<usize> = (0..dock.floats.len()).collect();
    order.sort_by_key(|i| options.main.first().is_some_and(|m| dock.floats[*i].tabs.iter().any(|t| t == m)));
    for i in order {
        let float = dock.floats[i].clone();
        let opened = match state.opened.iter().find(|o| o.tabs[0] == float.tabs[0]) {
            Some(opened) => opened.clone(),
            None => {
                state.opened.push(float.clone());
                float.clone()
            }
        };
        let titles: Vec<String> = float.tabs.iter().map(|k| host.title(k)).collect();
        let mut builder = egui::ViewportBuilder::default()
            .with_title(format!("{} — {}", titles.join(", "), options.app))
            .with_inner_size(opened.size)
            .with_min_inner_size([160.0, 120.0]);
        if let Some(place) = opened.place.filter(|p| on_screen(*p, ctx.pixels_per_point())) {
            builder = builder.with_position(place);
        }
        // Окно узнаётся по первой панели: остальные могут приходить и уходить.
        let id = ViewportId::from_hash_of(("панель в окне", &float.tabs[0]));
        ctx.show_viewport_immediate(id, builder, |ui, _| {
            let ctx = ui.ctx().clone();
            let area = ui.max_rect();
            let group = Group { rect: area, tabs: float.tabs.clone(), active: float.active };
            show_group(ui, &group, dock, state, options, host, true, acts);
            if ctx.viewport_id() != ViewportId::ROOT {
                follow(&ctx, state);
                host.window(&ctx);
                let (closing, inner, outer) =
                    ctx.input(|i| (i.viewport().close_requested(), i.viewport().inner_rect, i.viewport().outer_rect));
                if closing {
                    acts.extend(float.tabs.iter().map(|k| Act::Put(k.clone(), Spot::Edge(Side::Right))));
                } else if let (Some(inner), Some(outer), false) = (inner, outer, ctx.input(|i| i.pointer.any_down())) {
                    dock.floats[i].size = inner.size().into();
                    dock.floats[i].place = Some(outer.min.into());
                }
            }
        });
    }
}

/// Попадает ли место на какой-нибудь экран: второй монитор могли отключить.
#[cfg(windows)]
fn on_screen(place: [f32; 2], scale: f32) -> bool {
    #[repr(C)]
    struct Point {
        x: i32,
        y: i32,
    }
    #[link(name = "user32")]
    unsafe extern "system" {
        fn MonitorFromPoint(point: Point, flags: u32) -> isize;
    }
    let point = Point { x: ((place[0] + 60.0) * scale) as i32, y: ((place[1] + 12.0) * scale) as i32 };
    // SAFETY: функция Windows без указателей; 0 — вернуть пусто, если экрана там нет.
    unsafe { MonitorFromPoint(point, 0) != 0 }
}

#[cfg(not(windows))]
fn on_screen(_: [f32; 2], _: f32) -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAIN: &[&str] = &["вид", "шкала"];
    const AREA: Rect = Rect { min: Pos2::ZERO, max: pos2(1000.0, 600.0) };

    fn sample() -> Dock {
        Dock::new(column([
            (400.0, row([(200.0, tabs(["список"])), (500.0, tabs(["вид"])), (300.0, tabs(["свойства"]))])),
            (200.0, tabs(["шкала"])),
        ]))
    }

    fn rects(dock: &Dock) -> Vec<(String, Rect)> {
        let (mut groups, mut borders) = (Vec::new(), Vec::new());
        lay(dock.root.as_ref().unwrap(), AREA, MAIN, &mut Vec::new(), &mut groups, &mut borders);
        groups.into_iter().map(|g| (g.tabs.join("+"), g.rect)).collect()
    }

    fn width(dock: &Dock, name: &str) -> f32 {
        rects(dock).iter().find(|r| r.0 == name).unwrap_or_else(|| panic!("нет «{name}»: {:?}", rects(dock))).1.width()
    }

    #[test]
    fn the_main_panel_takes_the_rest() {
        let dock = sample();
        assert_eq!(width(&dock, "список"), 200.0);
        assert_eq!(width(&dock, "вид"), 1000.0 - 500.0 - 2.0 * GAP);
        let (mut groups, mut borders) = (Vec::new(), Vec::new());
        let small = Rect::from_min_size(Pos2::ZERO, vec2(300.0, 200.0));
        lay(dock.root.as_ref().unwrap(), small, MAIN, &mut Vec::new(), &mut groups, &mut borders);
        assert!(groups.iter().all(|g| g.rect.width() > 1.0 && small.expand(0.1).contains_rect(g.rect)), "в тесном окне всё умещается");
        assert_eq!(borders.len(), 3);
    }

    #[test]
    fn panels_move_beside_into_tabs_and_to_the_edge() {
        let mut dock = sample();
        let beside = |key: &str, side| Spot::Beside { beside: key.into(), side };
        dock.put("свойства", &beside("список", Side::Bottom), AREA, MAIN);
        assert_eq!(rects(&dock).iter().map(|r| r.0.as_str()).collect::<Vec<_>>(), ["список", "свойства", "вид", "шкала"]);
        assert_eq!(width(&dock, "свойства"), 200.0);
        // Картинка делится пополам, а не ужимается до остатка.
        dock.put("шкала", &beside("вид", Side::Top), AREA, MAIN);
        let half = |name: &str| rects(&dock).iter().find(|r| r.0 == name).unwrap().1.height();
        assert!((half("вид") - half("шкала")).abs() < 2.0 * GAP, "{} и {}", half("вид"), half("шкала"));
        // Рядом в том же направлении: деление вливается в соседнее, половинки складываются в прежнюю ширину.
        dock.put("шкала", &beside("вид", Side::Right), AREA, MAIN);
        assert!(matches!(dock.root.as_ref().unwrap(), Node::Split { across: true, parts } if parts.len() == 3));
        let (view, time) = (width(&dock, "вид"), width(&dock, "шкала"));
        assert!((view - time).abs() < 2.0 * GAP, "{view} и {time}");

        dock.put("шкала", &Spot::Tab { beside: "список".into(), index: 0 }, AREA, MAIN);
        assert!(rects(&dock).iter().any(|r| r.0 == "шкала+список"));
        dock.put("шкала", &Spot::Tab { beside: "список".into(), index: 2 }, AREA, MAIN);
        assert!(rects(&dock).iter().any(|r| r.0 == "список+шкала"), "перестановка внутри группы");
        dock.put("шкала", &Spot::Edge(Side::Bottom), AREA, MAIN);
        assert_eq!(rects(&dock).last().unwrap().1.width(), 1000.0);
        // Сам на себя — ничего не меняет.
        let before = dock.clone();
        dock.put("шкала", &beside("шкала", Side::Left), AREA, MAIN);
        assert_eq!(dock, before);
    }

    #[test]
    fn borders_move_and_closing_gives_the_room_back() {
        let mut dock = sample();
        dock.resize(&[0], 0, 320.0, AREA, MAIN);
        assert_eq!(width(&dock, "список"), 320.0);
        dock.resize(&[0], 0, -500.0, AREA, MAIN);
        assert_eq!(width(&dock, "список"), LEAST);
        dock.close("список");
        dock.close("свойства");
        assert_eq!(width(&dock, "вид"), 1000.0);
        dock.close("вид");
        dock.close("шкала");
        assert_eq!(dock.root, None);
        dock.put("вид", &Spot::Edge(Side::Left), AREA, MAIN);
        assert_eq!(width(&dock, "вид"), 1000.0);
    }

    #[test]
    fn a_window_and_a_spoiled_file() {
        let mut dock = sample();
        dock.put("шкала", &Spot::Window { place: None, size: [500.0, 200.0] }, AREA, MAIN);
        assert!(dock.is_floating("шкала") && dock.has("шкала"));
        let text = serde_json::to_string(&dock).unwrap();
        assert_eq!(serde_json::from_str::<Dock>(&text).unwrap(), dock);
        dock.floats.push(Float { tabs: vec!["вид".into(), "чужая".into()], active: 7, size: [f32::NAN, 1.0], place: None });
        if let Some(Node::Split { parts, .. }) = &mut dock.root {
            parts[0].size = f32::INFINITY;
        }
        dock.mend(&["список", "вид", "свойства", "шкала"]);
        assert_eq!(dock.floats.len(), 1, "повторная и чужая панели ушли");
        assert!(rects(&dock).iter().all(|r| r.1.width().is_finite()));
    }
}
