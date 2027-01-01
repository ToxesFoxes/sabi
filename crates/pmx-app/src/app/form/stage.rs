//! Поля окна «Трансформации»: кости, морфы, физика и список движений.

use std::collections::BTreeSet;
use std::sync::atomic::Ordering;

use mmd_format::pmx::{BoneFlags, FrameItem};
use pmx_render::glam::Vec3;

use super::super::legacy::menu_row;
use super::super::stage::{Act, Clip, Wish};
use super::tool::{self, Item, drop_rows, fields, tool};
use super::*;

pub(in crate::app) const WIDTH: f32 = 289.0;
/// Какую часть высоты занимают кости; под ними морфы.
pub(in crate::app) const BONES: f32 = 307.0 / 510.0;
/// Меньше этого не бывает ни одна из двух частей.
const LEAST: f32 = 25.0;
/// Список, которому не осталось места, прячется за краем части, а не сжимается в ничто.
const LIST: f32 = 60.0;
const AXES: [&str; 3] = ["X", "Y", "Z"];
/// Строка дерева.
const ROW: f32 = 14.0;

/// Строка дерева.
struct Node {
    depth: usize,
    text: String,
    kind: Kind,
    /// Есть вложенные строки.
    full: bool,
    /// Стоит раньше кости, от которой зависит.
    wrong: bool,
}

/// Дерево и что в нём свёрнуто и выбрано.
#[derive(Default)]
struct Tree {
    nodes: Vec<Node>,
    closed: BTreeSet<usize>,
    top: f32,
    /// Выбранная строка: она своя, выбор кости в 3D-виде её не трогает.
    mark: Option<usize>,
    /// Прокрутить до выбранной строки.
    seek: bool,
}

impl Tree {
    /// Выбрать первую строку кости и раскрыть всё, что над ней.
    fn select(&mut self, kind: Kind) {
        let Some(at) = self.nodes.iter().position(|n| n.kind == kind) else { return };
        let mut depth = self.nodes[at].depth;
        for up in (0..at).rev() {
            if self.nodes[up].depth < depth {
                depth = self.nodes[up].depth;
                self.closed.remove(&up);
            }
        }
        (self.mark, self.seek) = (Some(at), true);
    }

    /// Свернуть или развернуть строку. Выбор, который при этом спрятался, переходит на неё.
    fn fold(&mut self, at: usize) -> Option<Kind> {
        if self.closed.remove(&at) {
            return None;
        }
        self.closed.insert(at);
        let depth = self.nodes[at].depth;
        let hid = self.mark.is_some_and(|m| m > at && self.nodes[at + 1..=m].iter().all(|n| n.depth > depth));
        hid.then(|| {
            self.mark = Some(at);
            self.nodes[at].kind
        })
    }

    /// Названия раскрытых рамок.
    fn open_names(&self) -> BTreeSet<String> {
        let open = self.nodes.iter().enumerate().filter(|(n, node)| node.depth == 1 && node.full && !self.closed.contains(n));
        open.map(|(_, node)| node.text.clone()).filter(|text| !text.is_empty()).collect()
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Root,
    Frame,
    Expression,
    Rest,
    Bone(usize),
    Morph(usize),
}

impl Kind {
    fn color(self) -> Color32 {
        match self {
            Self::Root => Color32::WHITE,
            Self::Frame => Color32::from_rgb(255, 255, 64),
            Self::Expression => Color32::from_rgb(244, 164, 96),
            Self::Rest => Color32::from_rgb(230, 230, 250),
            Self::Bone(_) => Color32::from_rgb(135, 206, 235),
            Self::Morph(_) => Color32::from_rgb(255, 192, 203),
        }
    }
}

pub(in crate::app) struct Fields {
    /// Окно внутри главного, и щёлкнули последним в него: клавиши его.
    pub keys: bool,
    /// Деревья надо собрать заново.
    pub stale: bool,
    /// Выбрать в деревьях нынешнюю кость: модель сменилась.
    pub follow: bool,
    /// Собирать деревья заново, когда меняется модель.
    pub auto: bool,
    /// Показывать то, чего нет ни в одной рамке.
    pub rest: bool,
    pub reveal: bool,
    pub physics: bool,
    pub motions: bool,
    pub pasting: bool,
    list: usize,
    page: usize,
    pub morph: Option<usize>,
    turn: [f32; 3],
    shift: [f32; 3],
    scale: [f32; 3],
    grow: bool,
    trees: [Tree; 2],
    /// Ускорение, множитель и направление тяжести.
    pub gravity: (f32, f32, [f32; 3]),
    chosen: Option<usize>,
    /// Обычный список уже прочитан.
    pub listed: bool,
}

impl Default for Fields {
    fn default() -> Self {
        Self {
            keys: false,
            stale: true,
            follow: false,
            auto: true,
            rest: true,
            reveal: false,
            physics: false,
            motions: false,
            pasting: false,
            list: 0,
            page: 0,
            morph: None,
            turn: [0.0; 3],
            shift: [0.0; 3],
            scale: [1.0; 3],
            grow: true,
            trees: Default::default(),
            gravity: (9.81, 10.0, [0.0, -1.0, 0.0]),
            chosen: None,
            listed: false,
        }
    }
}

impl Fields {
    /// Сила тяжести, заданная окном «Параметры физики».
    pub fn pull_down(&self) -> [f32; 3] {
        let (acceleration, times, way) = self.gravity;
        way.map(|v| (v * acceleration * times).clamp(-10_000.0, 10_000.0))
    }

    /// Развернуть дерево, которое сейчас открыто.
    pub fn open_all(&mut self) {
        if let Some(tree) = self.list.checked_sub(1).and_then(|at| self.trees.get_mut(at)) {
            tree.closed.clear();
        }
    }

    /// Собрать деревья заново и свернуть рамки.
    pub fn refresh(&mut self) {
        (self.trees, self.stale) = (Default::default(), true);
    }

    fn select(&mut self, bone: usize) {
        self.trees.iter_mut().for_each(|tree| tree.select(Kind::Bone(bone)));
    }

    fn rebuild(&mut self, p: &Pmx) {
        self.stale = false;
        // Порядок раскрыт целиком, а у рамок поначалу раскрыт только корень; рамки, раскрытые рукой, такими и остаются.
        let open = self.trees[0].open_names();
        let nodes = frames(p, self.rest);
        let shut = |n: &usize| nodes[*n].full && !open.contains(&nodes[*n].text);
        let closed = (1..nodes.len()).filter(shut).collect();
        self.trees = [Tree { nodes, closed, ..Tree::default() }, Tree { nodes: order(p), ..Tree::default() }];
    }
}

/// Кость или морф рамки: здесь у них одни имена.
fn item(depth: usize, p: &Pmx, kind: Kind) -> Node {
    let name = match kind {
        Kind::Bone(b) => p.bones.get(b).map(|b| b.name.as_str()),
        Kind::Morph(m) => p.morphs.get(m).map(|m| m.name.as_str()),
        _ => None,
    };
    head(depth, name.unwrap_or("-"), kind)
}

fn head(depth: usize, text: &str, kind: Kind) -> Node {
    Node { depth, text: text.to_owned(), kind, full: false, wrong: false }
}

fn finish(mut tree: Vec<Node>) -> Vec<Node> {
    for n in 1..tree.len() {
        tree[n - 1].full = tree[n].depth > tree[n - 1].depth;
    }
    tree
}

/// Дерево рамок отображения.
fn frames(p: &Pmx, rest: bool) -> Vec<Node> {
    let kind = |item: &FrameItem| match *item {
        FrameItem::Bone(b) => usize::try_from(b).ok().filter(|b| *b < p.bones.len()).map(Kind::Bone),
        FrameItem::Morph(m) => usize::try_from(m).ok().filter(|m| *m < p.morphs.len()).map(Kind::Morph),
    };
    let mut tree = vec![head(0, "Root", Kind::Root)];
    let (mut bones, mut morphs) = (vec![false; p.bones.len()], vec![false; p.morphs.len()]);
    for frame in &p.display_frames {
        let root = frame.special && frame.name == "Root";
        if !root {
            let expression = frame.special && frame.name == "表情";
            tree.push(head(1, &frame.name, if expression { Kind::Expression } else { Kind::Frame }));
        }
        for kind in frame.items.iter().filter_map(kind) {
            match kind {
                Kind::Bone(b) => bones[b] = true,
                Kind::Morph(m) => morphs[m] = true,
                _ => {}
            }
            tree.push(item(if root { 1 } else { 2 }, p, kind));
        }
    }
    let missing = |seen: &[bool]| (0..seen.len()).filter(|n| !seen[*n]).collect::<Vec<_>>();
    let lost: Vec<Kind> = missing(&morphs).into_iter().map(Kind::Morph).chain(missing(&bones).into_iter().map(Kind::Bone)).collect();
    if rest && !lost.is_empty() {
        tree.push(head(1, t!("[Незарегистрированные]"), Kind::Rest));
        tree.extend(lost.into_iter().map(|kind| item(2, p, kind)));
    }
    finish(tree)
}

/// Дерево костей в том порядке, в котором они считаются.
fn order(p: &Pmx) -> Vec<Node> {
    let mut tree = vec![head(0, "Root", Kind::Root)];
    for (late, title) in [(false, t!("До физики")), (true, t!("После физики"))] {
        let mut bones: Vec<usize> = (0..p.bones.len()).filter(|b| p.bones[*b].flags.contains(BoneFlags::AFTER_PHYSICS) == late).collect();
        if bones.is_empty() {
            continue;
        }
        bones.sort_by_key(|b| (p.bones[*b].layer, *b));
        tree.push(head(1, title, Kind::Frame));
        let mut part: Vec<Node> = Vec::new();
        for bone in bones {
            let name = Some(p.bones[bone].name.as_str()).filter(|name| !name.is_empty()).unwrap_or("-");
            let mut node = head(2, &format!("{bone} : {name}"), Kind::Bone(bone));
            let parent = usize::try_from(p.bones[bone].parent).ok();
            let at = parent.and_then(|parent| part.iter().position(|n| n.kind == Kind::Bone(parent)));
            match at {
                Some(at) => {
                    node.depth = part[at].depth + 1;
                    let end = part[at + 1..].iter().position(|n| n.depth <= part[at].depth).map_or(part.len(), |n| at + 1 + n);
                    part.insert(end, node);
                }
                None => {
                    // Родитель считается позже: кость отстанет от него на кадр.
                    let after = |b: usize| (p.bones[b].flags.contains(BoneFlags::AFTER_PHYSICS), p.bones[b].layer, b);
                    node.wrong = parent.filter(|b| *b < p.bones.len()).is_some_and(|parent| after(parent) > after(bone));
                    part.push(node);
                }
            }
        }
        tree.extend(part);
    }
    finish(tree)
}

/// Нарисовать дерево. Возвращает строку, которую выбрали.
fn show_tree(f: &mut Form<'_>, name: &str, rect: Rect, tree: &mut Tree) -> Option<Kind> {
    let mut shown = Vec::new();
    let mut hidden = usize::MAX;
    for (n, node) in tree.nodes.iter().enumerate() {
        if node.depth > hidden {
            continue;
        }
        hidden = if tree.closed.contains(&n) { node.depth } else { usize::MAX };
        shown.push(n);
    }
    let top = &mut tree.top;
    f.c.ui.painter().rect(rect, 0.0, Color32::WHITE, Stroke::new(1.0, Color32::from_gray(130)), StrokeKind::Inside);
    let inner = Rect::from_min_max(rect.min + vec2(1.0, 1.0), rect.max - vec2(14.0, 1.0));
    let fit = (inner.height() / ROW).floor();
    let bar = Rect::from_min_max(pos2(inner.right(), inner.top()), rect.max - vec2(1.0, 1.0));
    if let Some(v) = f.c.scrollbar(name, bar, *top, fit, shown.len() as f32) {
        *top = v;
    }
    if f.c.ui.rect_contains_pointer(rect) {
        *top -= f.c.ui.input(|i| i.smooth_scroll_delta().y) / ROW;
    }
    if std::mem::take(&mut tree.seek)
        && let Some(line) = shown.iter().position(|n| Some(*n) == tree.mark)
    {
        *top = top.clamp((line as f32 + 1.0 - fit).max(0.0), line as f32);
    }
    *top = top.clamp(0.0, (shown.len() as f32 - fit).max(0.0));
    let painter = f.c.ui.painter().with_clip_rect(inner.intersect(f.c.ui.clip_rect()));
    let (mut picked, mut fold) = (None, None);
    for (line, n) in shown.into_iter().skip(top.round() as usize).take(fit as usize).enumerate() {
        let node = &tree.nodes[n];
        let left = inner.left() + 2.0 + 12.0 * node.depth as f32;
        let row = Rect::from_min_size(pos2(inner.left(), inner.top() + ROW * line as f32), vec2(inner.width(), ROW));
        let id = f.c.ui.scope_id().with((name, n));
        let response = f.c.ui.interact(row, id, egui::Sense::CLICK);
        let on = tree.mark == Some(n);
        response.widget_info(|| egui::WidgetInfo::selected(egui::Role::TreeItem, true, on, &node.text));
        let sign = Rect::from_center_size(pos2(left + 4.0, row.center().y), vec2(8.0, 8.0));
        if node.full {
            let line = Stroke::new(1.0, Color32::from_gray(110));
            painter.rect_stroke(sign, 0.0, Stroke::new(1.0, Color32::from_gray(160)), StrokeKind::Inside);
            painter.hline(sign.shrink(2.0).x_range(), sign.center().y, line);
            if tree.closed.contains(&n) {
                painter.vline(sign.center().x, sign.shrink(2.0).y_range(), line);
            }
        }
        let mark = Rect::from_center_size(pos2(left + 16.0, row.center().y), vec2(9.0, 9.0));
        painter.rect(mark, 0.0, node.kind.color(), Stroke::new(1.0, Color32::from_gray(120)), StrokeKind::Inside);
        if node.wrong {
            let line = Stroke::new(1.5, Color32::RED);
            painter.line_segment([mark.left_top(), mark.right_bottom()], line);
            painter.line_segment([mark.right_top(), mark.left_bottom()], line);
        }
        let ink = if on { Color32::WHITE } else { Color32::BLACK };
        let text = painter.layout_no_wrap(node.text.clone(), font(11.5), ink);
        let place = pos2(left + 24.0, row.center().y - text.size().y * 0.5);
        if on {
            painter.rect_filled(
                Rect::from_min_size(pos2(place.x - 1.0, row.top()), vec2(text.size().x + 2.0, ROW)),
                0.0,
                Color32::from_rgb(0, 120, 215),
            );
        }
        painter.galley(place, text, ink);
        if response.clicked() {
            let on_sign = response.interact_pointer_pos().is_some_and(|at| sign.expand(2.0).contains(at));
            if !on_sign {
                picked = Some(n);
            }
            if node.full && (on_sign || response.double_clicked()) {
                fold = Some(n);
            }
        } else if response.double_clicked() && node.full {
            fold = Some(n);
        }
    }
    tree.mark = picked.or(tree.mark);
    let kept = fold.and_then(|n| tree.fold(n));
    picked.map(|n| tree.nodes[n].kind).or(kept)
}

/// Подпись оси, которую тянут вверх и вниз. Возвращает путь мыши вверх.
fn axis(f: &mut Form<'_>, name: &str, n: usize, x: f32, y: f32) -> f32 {
    let rect = f.at(x, y, 36.0, 23.0);
    let id = sabi_ui::classic::own(f.c.ui.ctx(), ("ось", name));
    let on = f.on;
    let response = f.c.ui.interact(rect, id, if on { egui::Sense::DRAG } else { egui::Sense::hover() });
    let response = if on { response.on_hover_cursor(egui::CursorIcon::ResizeVertical) } else { response };
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, on, name));
    let own = [Color32::from_rgb(255, 0, 0), Color32::from_rgb(0, 128, 0), Color32::from_rgb(0, 0, 255)][n];
    let held = response.dragged();
    let (fill, ink) = match (on, held) {
        (false, _) => (Color32::from_gray(240), Color32::from_gray(150)),
        (_, true) => (own, Color32::WHITE),
        _ => (Color32::from_gray(250), own),
    };
    let painter = f.c.ui.painter();
    painter.rect(rect, 0.0, fill, Stroke::new(1.0, Color32::from_gray(160)), StrokeKind::Inside);
    for shift in [0.0, 0.6] {
        painter.text(rect.center() + vec2(shift, 0.0), Align2::CENTER_CENTER, AXES[n], font(12.5), ink);
    }
    if !held {
        return 0.0;
    }
    let by = f.c.ui.input(|i| {
        if i.modifiers.shift {
            10.0
        } else if i.modifiers.command {
            0.1
        } else {
            1.0
        }
    });
    -response.drag_delta().y * by
}

/// Что попросили у кости.
#[derive(Clone, Copy)]
enum Deed {
    Nudge { axis: usize, by: f32, turns: bool },
    Turn,
    Shift,
    Scale,
    Same,
    Reset,
    Unlock,
}

/// Правая кнопка на кнопке значений: меню ряда, с Shift — обнулить, с Ctrl — сменить знак.
fn values(f: &mut Form<'_>, row: &mut [f32; 3], usual: f32) {
    let Some(button) = f.c.last.take() else { return };
    let held = f.c.ui.input(|i| i.modifiers);
    if button.secondary_clicked() && held.shift {
        *row = [usual; 3];
    } else if button.secondary_clicked() && held.command {
        *row = row.map(|v| -v);
    } else {
        f.tag = Some(button);
    }
}

impl App {
    /// Где кончаются кости и начинаются морфы. Границу между ними тянут мышью.
    fn split_fields(&mut self, ui: &mut Ui, origin: egui::Pos2, room: f32) -> f32 {
        let stage = self.st();
        let edge = |share: f32| (room * share).round().clamp(LEAST, room - LEAST - 1.0);
        let line = Rect::from_min_size(pos2(origin.x, origin.y + edge(stage.share) - 2.0), vec2(ui.max_rect().right() - origin.x, 5.0));
        let grip = ui.interact(line, egui::Id::unique("граница костей и морфов"), egui::Sense::DRAG);
        if let Some(at) = grip.interact_pointer_pos().filter(|_| grip.dragged()) {
            stage.share = edge((at.y - origin.y) / room) / room;
        }
        grip.on_hover_and_drag_cursor(egui::CursorIcon::ResizeVertical);
        edge(stage.share)
    }

    pub(in crate::app) fn stage_fields(&mut self, ui: &mut Ui) {
        let origin = ui.max_rect().min.max(ui.next_widget_position());
        // Списки растут вместе с правой половиной, а остальное держится её правого края.
        let grown = (ui.max_rect().right() - origin.x - WIDTH).max(0.0);
        let room = (ui.max_rect().bottom() - origin.y).max(2.0 * LEAST + 1.0);
        let split = self.split_fields(ui, origin, room);
        let (Some(mut stage), Some(model)) = (self.stage.take(), &self.model) else { return };
        let p = model.doc.pmx();
        let form = &mut stage.form;
        if form.stale {
            form.rebuild(p);
        }
        // Без «Автообновления» в деревьях остаются и строки того, чего в модели уже нет.
        let (bones, morphs) = (p.bones.len(), p.morphs.len());
        form.morph = form.morph.filter(|m| *m < morphs);
        let bone = model.selection.bone.primary().filter(|b| *b < bones);
        if std::mem::take(&mut form.follow)
            && let Some(bone) = bone
        {
            form.select(bone);
        }
        let (mut deeds, mut pick, mut morph) = (Vec::new(), None, None);
        let reveal = std::mem::take(&mut form.reveal);
        let weights = &model.morph_weights;
        let mut acts = Vec::new();
        fields(ui, origin, |f| {
            // ── кости ──
            let whole = f.c.ui.clip_rect();
            f.c.ui.set_clip_rect(whole.intersect(Rect::everything_above(origin.y + split)));
            let rect = f.at(1.0, 7.0, 149.0 + grown, (split - 11.0).max(LIST));
            f.tabs(rect, &[t!("Кости"), t!("Контр"), t!("Список")], &mut form.list);
            let inner = Rect::from_min_max(rect.min + vec2(3.0, 23.0), rect.max - vec2(3.0, 3.0));
            match form.list {
                0 => {
                    let text = |i: usize| format!("{i} : {}", p.bones[i].name);
                    let chosen = |i: usize| bone == Some(i);
                    let rows = Rows {
                        count: p.bones.len(),
                        text: &text,
                        chosen: &chosen,
                        main: bone,
                        reveal,
                        marked: None,
                        checks: None,
                        colors: None,
                        many: false,
                    };
                    pick = f.c.list(t!("Кости позы"), inner, &rows, None).map(|(i, _)| Kind::Bone(i));
                }
                n => {
                    let at = n - 1;
                    let name = [t!("Дерево рамок"), t!("Дерево порядка")][at];
                    pick = show_tree(f, name, inner, &mut form.trees[at]);
                }
            }
            f.dx = grown;
            let own = bone.map(|b| &p.bones[b]);
            let can = |flag: BoneFlags| stage.unlock || own.is_some_and(|b| b.flags.contains(BoneFlags::ENABLED | flag));
            let (turns, moves) = (can(BoneFlags::ROTATABLE), can(BoneFlags::MOVABLE));
            let rect = f.at(151.0, 7.0, 134.0, 136.0);
            f.tabs(rect, &[t!("Операции"), t!("Значения"), t!("Размер")], &mut form.page);
            // Страница внутри рамки: 4 точки слева и высота корешков сверху.
            let (x, y) = (155.0, 29.0);
            match form.page {
                0 => {
                    for (top, title, on, turn) in [(4.0, t!("Вращение"), turns, true), (56.0, t!("Перемещение"), moves, false)]
                    {
                        f.when(on, |f| {
                            f.group(x + 1.0, y + top, 124.0, 50.0, title);
                            for (n, letter) in AXES.into_iter().enumerate() {
                                let by = axis(f, &format!("{title} {letter}"), n, x + 5.0 + 38.0 * n as f32, y + top + 18.0);
                                if by != 0.0 {
                                    // Поворот с Shift ускоряется вдвое, а не в десять раз.
                                    let fast = f.c.ui.input(|i| i.modifiers.shift);
                                    let by = by * if turn { if fast { 0.8 } else { 4.0 } } else { 0.2 };
                                    deeds.push(Deed::Nudge { axis: n, by, turns: turn });
                                }
                            }
                        });
                    }
                }
                1 => {
                    let xs = [x + 1.0, x + 42.0, x + 83.0];
                    for (top, title, on, row, deed) in
                        [(5.0, t!("Вращ"), turns, &mut form.turn, Deed::Turn), (56.0, t!("Движ"), moves, &mut form.shift, Deed::Shift)]
                    {
                        f.when(on, |f| {
                            if f.press(x + 3.0, y + top, 47.0, 23.0, title) {
                                deeds.push(deed);
                            }
                            values(f, row, 0.0);
                            if let Some(typed) = f.row(title, &xs, y + top + 25.0, 40.0, &row[..], 1.0) {
                                typed.put(row);
                            }
                        });
                    }
                }
                _ => {
                    if f.press(x + 3.0, y + 4.0, 56.0, 23.0, t!("ОК")) {
                        deeds.push(Deed::Scale);
                    }
                    values(f, &mut form.scale, 1.0);
                    let xs = [x + 1.0, x + 42.0, x + 83.0];
                    if let Some(typed) = f.row(t!("Размер"), &xs, y + 29.0, 40.0, &form.scale, 1.0) {
                        typed.put(&mut form.scale);
                    }
                    if f.press(x + 3.0, y + 52.0, 55.0, 23.0, t!("Сброс")) {
                        deeds.push(Deed::Same);
                    }
                    if f.check(x + 5.0, y + 80.0, 118.0, t!("Добавить к текущ."), form.grow) {
                        form.grow ^= true;
                    }
                }
            }
            if f.press(155.0, 149.0, 65.0, 23.0, t!("Огранич.")) {
                deeds.push(Deed::Unlock);
            }
            if f.press(231.0, 149.0, 49.0, 23.0, t!("Сброс")) {
                deeds.push(Deed::Reset);
            }
            f.label(152.0, 180.0, 40.0, t!("ИК"));
            let chains: Vec<usize> = (0..p.bones.len()).filter(|b| p.bones[*b].flags.contains(BoneFlags::IK)).collect();
            let names: Vec<String> = chains.iter().enumerate().map(|(n, b)| format!("{n} : {}", p.bones[*b].name)).collect();
            let off = &mut stage.ik_off;
            let rect = f.at(151.0, 195.0, 134.0, (split - 203.0).max(LIST));
            let mut all = None;
            let mut menu = |ui: &mut Ui| {
                for (label, on) in [("Включить всё|E", true), ("Выключить всё|D", false)] {
                    if menu_row(ui, label, "", None, true).clicked() {
                        all = Some(on);
                        ui.close();
                    }
                }
            };
            let on = |i: usize| !off.get(chains[i]).copied().unwrap_or(false);
            let hit = f.checks(t!("Включённые IK"), rect, &names, &on, None, Some(&mut menu));
            if let Some(state) = hit.filter(|h| h.1).and_then(|h| off.get_mut(chains[h.0])) {
                *state ^= true;
            }
            if let Some(on) = all {
                off.fill(!on);
            }

            // ── морфы ──
            let y = split;
            f.c.ui.set_clip_rect(whole.intersect(Rect::everything_below(origin.y + split)));
            f.dx = 0.0;
            f.label(5.0, y + 7.0, 80.0, t!("Морф:"));
            let rect = f.at(5.0, y + 23.0, 141.0 + grown, (room - split - 31.0).max(LIST));
            let now = form.morph;
            let text = |i: usize| format!("{i} : {}", p.morphs[i].name);
            let chosen = |i: usize| now == Some(i);
            let rows = Rows {
                count: p.morphs.len(),
                text: &text,
                chosen: &chosen,
                main: now,
                reveal: false,
                marked: None,
                checks: None,
                colors: None,
                many: false,
            };
            if let Some((i, _)) = f.c.list(t!("Морфы позы"), rect, &rows, None) {
                form.morph = Some(i);
            }
            let value = form.morph.and_then(|m| weights.get(m)).copied().unwrap_or(0.0);
            // Список тянут вбок, как ползунок.
            let along = f.c.ui.input(|i| {
                let inside = i.pointer.press_origin().is_some_and(|at| rect.shrink2(vec2(14.0, 0.0)).contains(at));
                if inside && i.pointer.primary_down() && i.pointer.is_decidedly_dragging() { i.pointer.delta().x } else { 0.0 }
            });
            if along != 0.0 && form.morph.is_some() {
                morph = Some((value + along * 0.02).clamp(0.0, 1.0));
            }
            f.dx = grown;
            f.when(form.morph.is_some(), |f| {
                f.group(150.0, y + 21.0, 134.0, 86.0, t!("Величина изменения"));
                if let Some(v) = f.track(t!("Ползунок морфа"), (152.0, y + 47.0, 89.0, 20.0), value, (0.0, 1.0)) {
                    morph = Some((v * 100.0).round() / 100.0);
                }
                if let Some(v) = f.num_as(t!("Величина морфа"), 241.0, y + 46.0, 40.0, format!("{value:.2}")) {
                    morph = Some(v);
                }
                for (x, text, v) in [(157.0, "0", 0.0), (188.0, "0.5", 0.5), (222.0, "1", 1.0)] {
                    if f.press(x, y + 74.0, 28.0, 23.0, text) {
                        morph = Some(v);
                    }
                }
            });
            if f.press(158.0, y + 120.0, 115.0, 23.0, t!("← из движения")) {
                acts.push(Act::MorphsFromMotion);
            }
            if let Some(button) = f.c.last.take() {
                button.on_hover_text(t!(
                    "Взять величины морфов из текущего кадра движения. После этого движение их не меняет; вернуть можно сбросом."
                ));
            }
            let rect = f.at(155.0, y + 146.0, 128.0, 14.0);
            let text = t!("※Фиксир. деформ.");
            f.c.ui.painter().text(rect.left_center(), Align2::LEFT_CENTER, text, font(11.5), Color32::BLUE);
        });
        let form = &stage.form;
        let (turn, shift, scale, grow, chosen) = (form.turn, form.shift, form.scale, form.grow, form.morph);
        self.stage = Some(stage);
        match pick {
            Some(Kind::Bone(b)) if b < bones => {
                self.stage_pick(Some(b));
                if bone != Some(b) {
                    self.stage_mut(|s| s.form.select(b));
                }
                self.show_old_handle();
            }
            Some(Kind::Morph(m)) if m < morphs => self.stage_mut(|s| s.form.morph = Some(m)),
            _ => {}
        }
        if let (Some(m), Some(value)) = (chosen, morph) {
            self.set_morph_weight(m, value);
        }
        for deed in deeds {
            // Без выбранной кости кнопки нажимаются, но кость не двигают.
            let bone = match (deed, bone) {
                (Deed::Same, _) => {
                    self.stage_mut(|s| s.form.scale = [scale[0]; 3]);
                    continue;
                }
                (Deed::Unlock, _) => {
                    self.stage_mut(|s| s.unlock = true);
                    continue;
                }
                (_, Some(bone)) => bone,
                _ => continue,
            };
            let mut now = self.shift_of(bone);
            match deed {
                Deed::Nudge { axis, by, turns } => {
                    self.nudge_bone(axis, by, turns);
                    continue;
                }
                Deed::Turn => {
                    for n in [2, 0, 1] {
                        self.nudge_bone(n, turn[n], true);
                    }
                    continue;
                }
                Deed::Shift => now.translation += Vec3::from(shift),
                Deed::Scale => {
                    let scale = if grow { now.scale * Vec3::from(scale) } else { scale.into() };
                    if let Some(playback) = &mut self.playback {
                        playback.grow(bone, scale);
                    }
                    continue;
                }
                Deed::Reset => {
                    if let Some(playback) = &mut self.playback {
                        playback.let_go(bone);
                    }
                    continue;
                }
                Deed::Same | Deed::Unlock => continue,
            }
            self.put_shift(bone, now);
        }
        let ctx = ui.ctx().clone();
        acts.into_iter().for_each(|act| self.stage_do(act, &ctx));
    }

    fn stage_mut(&mut self, change: impl FnOnce(&mut super::super::stage::Stage)) {
        if let Some(stage) = self.stage.as_deref_mut() {
            change(stage);
        }
    }

    pub(in crate::app) fn stage_dialogs(&mut self, ctx: &egui::Context) {
        self.physics_window(ctx);
        self.motions_window(ctx);
        self.recount_window(ctx);
    }

    /// Ход пересчёта морфов: своего крестика у окна нет, его закрывает конец работы.
    fn recount_window(&mut self, ctx: &egui::Context) {
        let Some(job) = self.stage.as_ref().and_then(|s| s.recount.as_ref()) else { return };
        let (done, total, stop) = (job.done.load(Ordering::Relaxed), job.total, job.stop.clone());
        let mut cancel = false;
        tool::over(ctx, super::super::stage::stage_window_id(), t!("Прогресс"), vec2(251.0, 83.0), |f| {
            f.progress(12.0, 12.0, 152.0, 23.0, done as f32 / total.max(1) as f32);
            f.label(170.0, 20.0, 78.0, &format!("{done}/{total}"));
            f.label(21.0, 49.0, 148.0, t!("Нормализация морфов"));
            cancel = f.press(172.0, 49.0, 75.0, 23.0, "Cancel");
        });
        if cancel && self.messages.is_empty() {
            self.confirm(t!("Отменить?"), ctx, move |_, _| stop.store(true, Ordering::Relaxed));
        }
        self.take_recounted(ctx);
    }

    fn physics_window(&mut self, ctx: &egui::Context) {
        let Some(mut stage) = self.stage.take() else { return };
        let mut open = stage.form.physics;
        #[derive(Clone, Copy, PartialEq)]
        enum Ask {
            Reset,
            Fit,
            Pull,
        }
        let mut ask = None;
        if open {
            let before = stage.form.gravity;
            let (acceleration, times, way) = &mut stage.form.gravity;
            let (fit, pull, again) = (stage.fit, stage.pull, &mut stage.again);
            tool(ctx, t!("Параметры физики"), vec2(226.0, 194.0), &mut open, |f| {
                let rows = [
                    Item::Row("Сброс|I", "", None, true, Ask::Reset),
                    Item::Line,
                    Item::Row("Выравнивание костей|F", "", Some(fit), true, Ask::Fit),
                    Item::Row("Блокировать внутр. расчёт привязок|L", "", Some(pull), true, Ask::Pull),
                ];
                f.menus(226.0, |ui| drop_rows(ui, "Правка|E", &rows, &mut ask));
                if f.press(12.0, 29.0, 106.0, 23.0, t!("Обновить")) {
                    *again = true;
                }
                if f.press(133.0, 38.0, 79.0, 23.0, t!("Сброс грав")) {
                    (*acceleration, *times, *way) = (9.81, 10.0, [0.0, -1.0, 0.0]);
                }
                f.group(12.0, 58.0, 196.0, 125.0, t!("Сила тяжести"));
                f.label(16.0, 81.0, 76.0, t!("Ускорение:"));
                if let Some(v) = f.num_as(t!("Ускорение тяжести"), 95.0, 78.0, 40.0, format!("{acceleration:.2}")) {
                    *acceleration = v;
                }
                f.label(141.0, 81.0, 11.0, "x");
                if let Some(v) = f.num(t!("Множитель тяжести"), 158.0, 78.0, 37.0, *times) {
                    *times = v;
                }
                for (n, y) in [105.0, 128.0, 153.0].into_iter().enumerate() {
                    f.label(29.0, y + 3.0, 18.0, &format!("{} :", AXES[n]));
                    let name = t!("Тяжесть {}", AXES[n]);
                    if let Some(v) = f.track(&name, (53.0, y + 2.0, 89.0, 18.0), way[n], (-1.0, 1.0)) {
                        way[n] = (v * 100.0).round() / 100.0;
                    }
                    if let Some(v) = f.num_as(&name, 148.0, y, 47.0, format!("{:.2}", way[n])) {
                        way[n] = v.clamp(-1.0, 1.0);
                    }
                }
            });
            if stage.form.gravity != before {
                self.settings.gravity = stage.form.pull_down();
            }
        }
        stage.form.physics = open;
        stage.fit ^= ask == Some(Ask::Fit);
        stage.pull ^= ask == Some(Ask::Pull);
        self.stage = Some(stage);
        if ask == Some(Ask::Reset) {
            self.confirm(t!("Это вызовет сброс физики. Продолжить?"), ctx, |a, _| {
                if let Some(playback) = &mut a.playback {
                    playback.physics = None;
                }
                a.stage_mut(|s| s.again = true);
            });
        }
    }

    fn motions_window(&mut self, ctx: &egui::Context) {
        #[derive(Clone, Copy, PartialEq)]
        enum Ask {
            Open,
            Save,
            SaveAs,
            Reload,
            Load,
            Run,
            Up,
            Down,
            First,
            Drop,
            DropAll,
        }
        const FILE: [Item<Ask>; 7] = [
            Item::Row("Открыть движения VMD…|A", "Ctrl+V", None, true, Ask::Open),
            Item::Line,
            Item::Row("Сохранить список|S", "Ctrl+S", None, true, Ask::Save),
            Item::Row("Сохранить список как…|W", "Ctrl+W", None, true, Ask::SaveAs),
            Item::Line,
            Item::Row("Обновить|R", "Ctrl+L", None, true, Ask::Reload),
            Item::Row("Загрузить список…|L", "Ctrl+O", None, true, Ask::Load),
        ];
        let standard = self.motion_list();
        let Some(mut stage) = self.stage.take() else { return };
        let mut open = stage.form.motions;
        let (mut ask, mut dropped) = (None, Vec::<PathBuf>::new());
        if open {
            let names: Vec<String> = stage.clips.iter().enumerate().map(|(n, c)| format!("{n} : {}", c.name)).collect();
            let form = &mut stage.form;
            form.chosen = form.chosen.filter(|c| *c < names.len());
            let running = stage.running.as_ref().filter(|_| stage.motion);
            let running = running.and_then(|path| stage.clips.iter().position(|c| c.path == *path));
            let least = vec2(445.0, 261.0);
            tool::stretch(ctx, t!("Список движений VMD"), least, &mut open, |f, size| {
                let grown = size - least;
                f.menus(size.x, |ui| drop_rows(ui, "Файл|F", &FILE, &mut ask));
                f.hot(&FILE, &mut ask);
                let (one, any) = (form.chosen, !names.is_empty());
                let row_menu = [
                    Item::Row("Выбрать|E", "", None, one.is_some(), Ask::Run),
                    Item::Line,
                    Item::Row("Поднять|U", "Ctrl+Up", None, one.is_some_and(|n| n > 0), Ask::Up),
                    Item::Row("Опустить|D", "Ctrl+Down", None, one.is_some_and(|n| n + 1 < names.len()), Ask::Down),
                    Item::Row("В начало|T", "Ctrl+T", None, one.is_some_and(|n| n > 0), Ask::First),
                    Item::Line,
                    Item::Row("Удалить|R", "Delete", None, one.is_some(), Ask::Drop),
                    Item::Row("Удалить всё|G", "Ctrl+Delete", None, any, Ask::DropAll),
                ];
                f.hot(&row_menu, &mut ask);
                let rect = f.at(12.0, 36.0, 196.0 + grown.x, 208.0 + grown.y);
                let (text, now) = (|i: usize| names[i].clone(), form.chosen);
                let chosen = |i: usize| now == Some(i);
                let mark = |i: usize| running == Some(i);
                let rows = Rows {
                    count: names.len(),
                    text: &text,
                    chosen: &chosen,
                    main: now,
                    reveal: false,
                    marked: Some(&mark),
                    checks: None,
                    colors: None,
                    many: false,
                };
                let mut picked = None;
                let mut menu = |ui: &mut Ui| tool::rows(ui, &row_menu, &mut picked);
                if let Some((i, _)) = f.c.list(t!("Движения"), rect, &rows, Some(&mut menu)) {
                    form.chosen = Some(i);
                }
                if f.c.doubled.take().is_some() {
                    ask = Some(Ask::Run);
                }
                ask = picked.or(ask);
                if f.c.ui.ctx().viewport_id() != egui::ViewportId::ROOT
                    && one.is_some()
                    && f.c.ui.input(|i| i.key_pressed(egui::Key::Enter))
                {
                    ask = Some(Ask::Run);
                }
                dropped = f.c.ui.input(|i| i.raw.dropped_files.iter().map(|d| d.path().to_owned()).collect());
                // Сведения держатся правого края.
                f.dx = grown.x;
                f.group(223.0, 36.0, 210.0, 213.0, t!("Информация VMD"));
                let clip = form.chosen.and_then(|c| stage.clips.get(c));
                f.label(228.0, 61.0, 60.0, t!("Имя:"));
                let read = clip.and_then(|c| c.read.as_ref()?.as_ref().ok());
                f.name(294.0, 61.0, 132.0, clip.filter(|_| read.is_some()).map_or("-", |c| c.name.as_str()));
                let lines = [
                    (85.0, t!("Версия:"), 302.0),
                    (112.0, t!("Кости:"), 342.0),
                    (134.0, t!("Морфы:"), 342.0),
                    (157.0, t!("Камеры:"), 342.0),
                    (180.0, t!("Освещений:"), 342.0),
                    (203.0, t!("ИК:"), 342.0),
                    (228.0, t!("Последний кадр:"), 342.0),
                ];
                for (n, (y, title, x)) in lines.into_iter().enumerate() {
                    f.label(228.0, y, x - 230.0, title);
                    f.label(x, y, 80.0, read.map_or(if n == 0 { "-" } else { "0" }, |c| c.about[n].as_str()));
                }
            });
        }
        stage.form.motions = open;
        let chosen = stage.form.chosen;
        self.stage = Some(stage);
        if let Some(at) = chosen {
            self.read_clip(at);
        }
        for path in dropped {
            if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("txt")) {
                self.load_clips(path);
            } else if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("vmd")) {
                self.list_clip(path);
            }
        }
        let folder = standard.as_deref().and_then(Path::parent).filter(|p| p.is_dir());
        let lists = || {
            let dialog = sabi_ui::files::FileDialog::new().add_filter(t!("Текстовые файлы"), &["txt"]).add_filter(t!("Все файлы"), &["*"]);
            folder.map_or(dialog.clone(), |folder| dialog.set_directory(folder))
        };
        match ask {
            None => {}
            Some(Ask::Open) => {
                if let Some(path) = self.clip_dialog().pick_file() {
                    self.list_clip(path.clone());
                    self.st().wishes.push(Wish::Touch(path));
                }
            }
            Some(Ask::Save) => {
                if let Some(path) = standard {
                    self.confirm(t!("Сохранить в стандартном списке?"), ctx, move |a, _| {
                        a.save_clips(path, t!("Не удалось сохранить список в файле."));
                    });
                }
            }
            Some(Ask::SaveAs) => {
                if let Some(path) = lists().save_file() {
                    self.save_clips(path, t!("Не удалось сохранить файл списка."));
                }
            }
            Some(Ask::Reload) => {
                self.confirm(t!("Вернуть список в исходное состояние?"), ctx, move |a, _| {
                    a.forget_clips();
                    if let Some(path) = standard.filter(|p| p.is_file()) {
                        a.load_clips(path);
                    }
                })
            }
            Some(Ask::Load) => {
                if let Some(path) = lists().pick_file() {
                    self.load_clips(path);
                }
            }
            Some(Ask::Run) => {
                if let Some(at) = chosen {
                    self.start_clip(at);
                }
            }
            Some(Ask::DropAll) => self.confirm(t!("Удалить всё?"), ctx, |a, _| a.forget_clips()),
            Some(what) => {
                if let Some(at) = chosen {
                    self.stage_mut(|s| {
                        let last = s.clips.len() - 1;
                        let to = match what {
                            Ask::Up => at.saturating_sub(1),
                            Ask::Down => (at + 1).min(last),
                            _ => 0,
                        };
                        if what == Ask::Drop {
                            s.clips.remove(at);
                            s.form.chosen = (last > 0).then(|| at.min(last.saturating_sub(1)));
                        } else {
                            let clip = s.clips.remove(at);
                            s.clips.insert(to, clip);
                            s.form.chosen = Some(to);
                        }
                    });
                }
            }
        }
    }

    /// Окно «Открыть» для списка. В «Трансформациях» PMX Editor показывает в нём все файлы, без отбора.
    fn clip_dialog(&self) -> sabi_ui::files::FileDialog {
        if self.player.is_some() {
            return self.vmd_dialog(None);
        }
        let dialog = sabi_ui::files::FileDialog::new();
        let running = self.stage.as_ref().and_then(|s| s.running.as_deref());
        running.and_then(Path::parent).map_or(dialog.clone(), |folder| dialog.set_directory(folder))
    }

    /// Записать пути движений, по одному в строке. `failed` говорят, если не вышло.
    pub fn save_clips(&mut self, path: PathBuf, failed: &str) {
        let Some(stage) = &self.stage else { return };
        let text: String = stage.clips.iter().map(|c| format!("{}\r\n", c.path.display())).collect();
        if std::fs::write(&path, mmd_format::text::encode_sjis(&text, usize::MAX)).is_err() {
            self.error = Some(failed.to_owned());
        }
    }

    pub fn load_clips(&mut self, path: PathBuf) {
        let bytes = match std::fs::read(&path) {
            Ok(bytes) => bytes,
            Err(e) => return self.error = Some(format!("{}: {e}", file_name(&path))),
        };
        let text = mmd_format::text::decode_any(&bytes);
        let standard = self.motion_list();
        for line in text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with(';')) {
            // Пропавшие файлы редактор молча пропускал, а короткие имена в любом списке считал от папки обычного.
            let file = standard.as_deref().unwrap_or(&path).with_file_name(line);
            if file.is_file() {
                self.list_clip(file);
            }
        }
    }

    /// Обычный список движений: лежит рядом с настройками.
    fn motion_list(&self) -> Option<PathBuf> {
        Some(self.data_folder.as_ref()?.join("VmdList.txt"))
    }

    /// Прочитать обычный список, если его ещё не читали, и поставить первое движение.
    pub(in crate::app) fn first_clips(&mut self) {
        if std::mem::replace(&mut self.st().form.listed, true) {
            return;
        }
        if let Some(path) = self.motion_list().filter(|p| p.is_file()) {
            self.load_clips(path);
        }
        // Об испорченном файле скажут, когда его выберут.
        let told = self.error.take();
        self.start_clip(0);
        self.error = told;
    }

    /// Строка движения в списке; если его там ещё нет, оно встаёт последним.
    pub(in crate::app) fn list_clip(&mut self, path: PathBuf) -> Option<usize> {
        if !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("vmd")) || !path.is_file() {
            return None;
        }
        let clips = &mut self.st().clips;
        if let Some(at) = clips.iter().position(|c| c.path == path) {
            return Some(at);
        }
        clips.push(Clip { name: file_name(&path), path, read: None });
        Some(clips.len() - 1)
    }

    /// Движение, которое уже поставлено, остаётся.
    fn forget_clips(&mut self) {
        self.stage_mut(|s| {
            s.clips.clear();
            s.form.chosen = None;
        });
    }
}
