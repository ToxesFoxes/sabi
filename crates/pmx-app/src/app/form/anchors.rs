//! Окно «Анкеры» и вопрос, что взять из файла .psk.

use pmx_doc::anchors::{Guide, Mode, Shape};
use pmx_doc::ops::bone_kind;

use super::super::anchors::{ANCHOR_MENU, Act, BONE_MENU, Item, MENU, Node, mask, mask_mut, mode_color, shade};
use super::super::legacy::{Face, SUBMENU, edge, flat_button, menu_row, split, strip, titled, word};
use super::tool::{stretch, tool};
use super::*;

const SIZE: egui::Vec2 = vec2(611.0, 386.0);
/// Строка дерева и отступ вложенных.
const ROW: f32 = 16.0;
const STEP: f32 = 19.0;

/// Что сделали в окне за этот кадр.
enum Deed {
    Do(Act),
    Node(Node),
    /// Галочка строки.
    Tick(Node),
    Name(String),
    Fixed,
    Color([f32; 3]),
    /// Строка отражения или его источника.
    Pair(usize),
    Target(usize),
    TakeBone,
    Weighs,
    Method(Mode),
    Helper(Guide),
    Corner(usize),
    Place([Option<f32>; 3]),
    Loose,
    Radius(f32),
    Side(usize),
    /// Набранные в поле «Уточнение» номера.
    Mask(usize, Vec<usize>),
    /// Меню у подписи поля.
    ByView {
        field: usize,
        hidden: bool,
        add: bool,
    },
    ByVertices {
        field: usize,
        add: bool,
    },
    ShowMasked(bool),
    ClearMask(usize),
}

/// Набранное в полях точки: оно ждёт Enter в любом из трёх, пока не выбрали или не сдвинули точку.
pub(in crate::app) struct Place {
    /// Анкер, номер точки и где она стоит.
    of: (Option<usize>, Option<usize>, Option<[f32; 3]>),
    texts: [Option<String>; 3],
}

/// Набранное в полях «Уточнение».
type Masks = [Option<String>; 4];

struct Row {
    depth: usize,
    node: Node,
    text: String,
    full: bool,
    ticked: bool,
    icon: Color32,
}

fn paint_of([r, g, b]: [f32; 3]) -> Color32 {
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    Color32::from_rgb(byte(r), byte(g), byte(b))
}

fn mode_sign(mode: Mode) -> &'static str {
    match mode {
        Mode::Bdef1 => "B1",
        Mode::Bdef2 => "B2",
        Mode::Bdef4 => "B4",
        Mode::Sdef => "SD",
        Mode::Qdef => "QD",
    }
}

fn shape_name(shape: Shape) -> &'static str {
    match shape {
        Shape::Cube => t!("Куб"),
        Shape::Sphere => t!("Сфера"),
        Shape::Cylinder => t!("Цилиндр"),
        Shape::Capsule => t!("Капсула"),
    }
}

impl App {
    /// Строки дерева: кости, а под ними их анкеры.
    fn anchor_rows(&self) -> Vec<Row> {
        let Some(model) = self.model.as_ref().filter(|_| self.has_anchors()) else { return Vec::new() };
        let (pmx, list) = (model.doc.pmx(), model.doc.anchors());
        let own = &self.anchors;
        // Чьи строки стоят под каждой костью, под каждым анкером и без кости.
        let mut bones: Vec<Vec<usize>> = vec![Vec::new(); pmx.bones.len()];
        let (mut under, mut lost) = (vec![Vec::new(); list.len()], Vec::new());
        for (n, anchor) in list.iter().enumerate() {
            match (usize::try_from(anchor.bone).ok().and_then(|b| bones.get_mut(b)), anchor.parent) {
                (Some(place), _) => place.push(n),
                (None, Some(parent)) if parent < n => under[parent].push(n),
                _ => lost.push(n),
            }
        }
        let mut rows = Vec::new();
        let head = |rows: &mut Vec<Row>, depth, node, text, full, ticked, icon| {
            rows.push(Row { depth, node, text, full, ticked, icon });
            !own.closed.contains(&node)
        };
        let anchors = |rows: &mut Vec<Row>, of: &[usize]| {
            let mut stack: Vec<(usize, usize)> = of.iter().rev().map(|n| (*n, 2)).collect();
            while let Some((n, depth)) = stack.pop() {
                let a = &list[n];
                let kind = if a.parent.is_some() {
                    "[C] "
                } else if a.reflected {
                    "[M] "
                } else {
                    ""
                };
                let guide = match a.guide {
                    Guide::None => t!("выкл"),
                    Guide::Axis => t!("ось"),
                    Guide::Distance => t!("расст"),
                };
                let off = if a.weighs { "" } else { t!("(вес выкл)") };
                rows.push(Row {
                    depth,
                    node: Node::Anchor(n),
                    text: format!("{kind}{} [{}] {guide} {off}", a.name, mode_sign(a.mode)),
                    full: !under[n].is_empty(),
                    ticked: a.visible,
                    icon: if own.colored { paint_of(a.color) } else { paint_of(shade(11)) },
                });
                if !own.closed.contains(&Node::Anchor(n)) {
                    stack.extend(under[n].iter().rev().map(|n| (*n, depth + 1)));
                }
            }
        };
        if head(&mut rows, 0, Node::Root, "Root".to_owned(), true, false, Color32::WHITE) {
            let kinds = bone_kind::kinds(pmx);
            for (b, bone) in pmx.bones.iter().enumerate() {
                let (text, full) = (format!("{b} : {}", bone.name), !bones[b].is_empty());
                let icon = kinds::of_row(pmx, Tab::Bones, &kinds, b)[0].unwrap_or(Color32::BLACK);
                if head(&mut rows, 1, Node::Bone(b), text, full, own.ticked.contains(&b), icon) {
                    anchors(&mut rows, &bones[b]);
                }
            }
        }
        if !lost.is_empty() && head(&mut rows, 0, Node::Lost, t!("[Без кости]").to_owned(), true, false, Color32::WHITE) {
            let from = rows.len();
            anchors(&mut rows, &lost);
            // Здесь нет строки кости, поэтому всё на шаг левее.
            rows[from..].iter_mut().for_each(|r| r.depth -= 1);
        }
        rows
    }

    pub(in crate::app) fn anchors_ui(&mut self, ctx: &egui::Context) {
        if !self.legacy() {
            self.anchors.shown = false;
        }
        self.track_anchors();
        self.skeleton_choice(ctx);
        self.meet_anchor_tree();
        if !self.anchors.shown {
            self.anchors.keys = false;
            return;
        }
        let ready = self.has_anchors();
        let rows = self.anchor_rows();
        let (mut open, mut deeds, mut dropped) = (true, Vec::new(), None);
        stretch(ctx, t!("Анкеры"), SIZE, &mut open, |f, size| {
            let grown = size - SIZE;
            let apart = crate::pane::is_apart(f.c.ui.ctx());
            self.anchors.keys = !apart && f.c.ui.ui_contains_pointer();
            // Окно, нарисованное внутри главного, в работе с нажатия в нём до нажатия вне его.
            let (focused, pressed) = f.c.ui.input(|i| (i.focused, i.pointer.any_pressed()));
            if apart || pressed {
                self.work_in_anchors(if apart { focused } else { self.anchors.keys });
            }
            f.menus(size.x, |ui| {
                for (n, (title, items)) in MENU.iter().enumerate() {
                    let (name, key) = split(title);
                    ui.add_enabled_ui(n == 0 || ready, |ui| {
                        let shown = ui.menu_button(titled(name, key, Color32::BLACK), |ui| self.anchor_items(ui, items, &mut deeds));
                        let told = t!("Анкеры: {}", name);
                        shown.response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, told.as_str()));
                        if key.is_some_and(|k| ui.input_mut(|i| i.consume_key(egui::Modifiers::ALT, k))) {
                            egui::Popup::open_id(ui.ctx(), egui::Popup::default_response_id(&shown.response));
                        }
                    });
                }
            });
            let rect = f.at(0.0, 24.0, size.x, 25.0);
            let mut bar = f.c.ui.new_child(egui::UiBuilder::new().id_salt("полоса анкеров").max_rect(rect));
            strip(&mut bar, |ui| {
                let mut button = |ui: &mut Ui, text: &'static str, tip: &'static str, act: Act| {
                    let (on, _) = self.anchor_state(act);
                    if flat_button(ui, Face::Text(text), &t!("Анкеры: {}", tip), tip, on.unwrap_or(false), ready).clicked() {
                        deeds.push(Deed::Do(act));
                    }
                };
                word(ui, t!("Анкер:"));
                button(ui, t!("Показ"), t!("Показывать анкеры"), Act::Show);
                button(ui, t!("Выдел"), t!("Выбирать точки анкеров"), Act::Pick);
                edge(ui);
                word(ui, t!("Вес:"));
                button(ui, t!("Видим+"), t!("Применить к выделенным анкерам"), Act::Weigh(super::super::anchors::From::Shown));
                button(ui, t!("Все+"), t!("Применить ко всем анкерам"), Act::Weigh(super::super::anchors::From::All));
            });
            f.when(ready, |f| {
                f.label(12.0, 62.0, 200.0, t!("Кости и Анкеры:"));
                self.anchor_tree(f, grown, &rows, &mut deeds);
                // Правая половина держится правого края, а место достаётся дереву.
                f.dx = grown.x;
                let mut masks = std::mem::take(&mut self.anchors.masks);
                let mut place = self.anchors.place.take();
                self.anchor_panel(f, &mut masks, &mut place, &mut deeds);
                (self.anchors.masks, self.anchors.place) = (masks, place);
                f.dx = 0.0;
            });
            // Клавиши слышит само окно, а нарисованное внутри главного — пока над ним мышь.
            if apart || self.anchors.keys {
                let (acts, sides) = self.anchor_keys(f.c.ui.ctx());
                deeds.extend(acts.into_iter().map(Deed::Do));
                deeds.extend(sides.into_iter().map(Deed::Side));
            }
            if apart {
                dropped = f.c.ui.ctx().input(|i| i.raw.dropped_files.first().map(|d| d.path().to_owned()));
            }
        });
        for deed in deeds {
            self.anchor_deed(deed, ctx);
        }
        if let Some(path) = dropped {
            self.drop_skeleton(path, ctx);
        }
        if !open {
            self.anchors.shown = false;
        }
    }

    fn anchor_items(&self, ui: &mut Ui, items: &'static [Item], deeds: &mut Vec<Deed>) {
        ui.spacing_mut().item_spacing.y = 0.0;
        for item in items {
            match item {
                Item::Line => drop(ui.separator()),
                Item::Do(label, keys, act) => {
                    let (on, enabled) = self.anchor_state(*act);
                    if menu_row(ui, label, keys, on, enabled).clicked() {
                        ui.close();
                        deeds.push(Deed::Do(*act));
                    }
                }
                Item::Sub(label, inner) => {
                    // Меню, в котором ничего нажать нельзя, серое целиком.
                    let any = inner.iter().any(|i| match i {
                        Item::Do(_, _, act) => self.anchor_state(*act).1,
                        Item::Sub(..) => true,
                        Item::Line => false,
                    });
                    let row = menu_row(ui, label, SUBMENU, None, any);
                    if any {
                        egui::containers::menu::SubMenu::new().show(ui, &row, |ui| self.anchor_items(ui, inner, deeds));
                    }
                }
            }
        }
    }

    fn anchor_tree(&mut self, f: &mut Form<'_>, grown: egui::Vec2, rows: &[Row], deeds: &mut Vec<Deed>) {
        let rect = f.at(12.0, 77.0, 214.0 + grown.x, 295.0 + grown.y);
        let fill = if f.on { Color32::WHITE } else { Color32::from_gray(240) };
        f.c.ui.painter().rect(rect, 0.0, fill, Stroke::new(1.0, Color32::from_gray(130)), StrokeKind::Inside);
        let inner = Rect::from_min_max(rect.min + vec2(1.0, 1.0), rect.max - vec2(14.0, 1.0));
        let fit = (inner.height() / ROW).floor();
        let bar = Rect::from_min_max(pos2(inner.right(), inner.top()), rect.max - vec2(1.0, 1.0));
        let mut top = self.anchors.top;
        if rows.len() as f32 > fit
            && let Some(v) = f.c.scrollbar(t!("Дерево анкеров"), bar, top, fit, rows.len() as f32)
        {
            top = v;
        }
        if f.c.ui.rect_contains_pointer(rect) {
            top -= f.c.ui.input(|i| i.smooth_scroll_delta().y) / ROW;
        }
        // Стрелки ходят по дереву, пока в него щёлкнули последним.
        let active = sabi_ui::classic::own(f.c.ui.ctx(), "дерево анкеров в работе");
        if f.c.ui.input(|i| i.pointer.any_pressed()) {
            let over = f.c.ui.rect_contains_pointer(rect);
            f.c.ui.data_mut(|d| d.insert_temp(active, over));
        }
        let now = self.anchors.node.and_then(|n| rows.iter().position(|r| r.node == n));
        if f.c.ui.data(|d| d.get_temp(active)).unwrap_or(false) && f.c.ui.memory(|m| m.focused().is_none()) && !rows.is_empty() {
            let key = |key| f.c.ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, key));
            let step = i64::from(key(egui::Key::ArrowDown)) - i64::from(key(egui::Key::ArrowUp));
            let (left, right, space) = (key(egui::Key::ArrowLeft), key(egui::Key::ArrowRight), key(egui::Key::Space));
            if step != 0 {
                let to = (now.map_or(-1, |n| n as i64) + step).clamp(0, rows.len() as i64 - 1) as usize;
                deeds.push(Deed::Node(rows[to].node));
            }
            if let Some(row) = now.map(|n| &rows[n]) {
                let closed = self.anchors.closed.contains(&row.node);
                if row.full && ((left && !closed) || (right && closed)) {
                    self.fold(row.node);
                }
                if space {
                    deeds.push(Deed::Tick(row.node));
                }
            }
        }
        if std::mem::take(&mut self.anchors.reveal)
            && let Some(n) = now
        {
            top = top.clamp((n as f32 + 1.0 - fit).max(0.0), n as f32);
        }
        top = top.clamp(0.0, (rows.len() as f32 - fit).max(0.0));
        self.anchors.top = top;
        let painter = f.c.ui.painter().with_clip_rect(inner.intersect(f.c.ui.clip_rect()));
        let ink = if f.on { Color32::BLACK } else { Color32::from_gray(150) };
        for (line, (n, row)) in rows.iter().enumerate().skip(top.round() as usize).take(fit as usize + 1).enumerate() {
            let left = inner.left() + 4.0 + STEP * row.depth as f32;
            let place = Rect::from_min_size(pos2(inner.left(), inner.top() + 2.0 + ROW * line as f32), vec2(inner.width(), ROW));
            let middle = place.center().y;
            // Пунктир к родителю и вниз — к следующим строкам того же уровня.
            let dots = Color32::from_gray(160);
            for depth in 1..=row.depth {
                let later = rows[n + 1..].iter().take_while(|r| r.depth >= depth).any(|r| r.depth == depth);
                let x = inner.left() + 9.0 + STEP * (depth as f32 - 1.0) + 4.0;
                let own = depth == row.depth;
                if later || own {
                    let end = if later { place.bottom() } else { middle };
                    dotted(&painter, pos2(x, place.top()), pos2(x, end), dots);
                }
                if own {
                    dotted(&painter, pos2(x, middle), pos2(left, middle), dots);
                }
            }
            let response = f.c.ui.interact(place.intersect(inner), f.c.ui.scope_id().with(("строка анкеров", n)), egui::Sense::CLICK);
            let on = self.anchors.node == Some(row.node);
            response.widget_info(|| egui::WidgetInfo::selected(egui::Role::TreeItem, f.on, on, &row.text));
            let sign = Rect::from_center_size(pos2(left - 10.0, middle), vec2(9.0, 9.0));
            if row.full && row.depth > 0 {
                let line = Stroke::new(1.0, Color32::from_gray(70));
                painter.rect(sign, 0.0, Color32::WHITE, Stroke::new(1.0, Color32::from_gray(145)), StrokeKind::Inside);
                painter.hline(sign.shrink(2.0).x_range(), middle, line);
                if self.anchors.closed.contains(&row.node) {
                    painter.vline(sign.center().x, sign.shrink(2.0).y_range(), line);
                }
            }
            let tick = Rect::from_min_size(pos2(left + 1.0, middle - 6.5), vec2(13.0, 13.0));
            tick_box(&painter, tick, row.ticked, f.on);
            let icon = Rect::from_min_size(pos2(left + 17.0, middle - 6.5), vec2(12.0, 12.0));
            painter.rect_filled(icon.translate(vec2(2.0, 2.0)), 0.0, Color32::from_gray(217));
            painter.rect(icon, 0.0, row.icon, Stroke::NONE, StrokeKind::Inside);
            let text = painter.layout_no_wrap(row.text.clone(), font(12.0), ink);
            let at = pos2(left + 34.0, middle - text.size().y * 0.5);
            if on {
                let under = Rect::from_min_size(pos2(at.x - 2.0, place.top()), vec2(text.size().x + 4.0, ROW));
                painter.rect_filled(under, 0.0, Color32::from_gray(if f.on { 217 } else { 230 }));
            }
            painter.galley(at, text, ink);
            if !f.on {
                continue;
            }
            let point = response.interact_pointer_pos();
            let hits = |rect: Rect| point.is_some_and(|at| rect.expand(1.0).contains(at));
            if response.clicked() && hits(sign) && row.full {
                self.fold(row.node);
            } else if response.clicked() && hits(tick) {
                deeds.push(Deed::Tick(row.node));
            } else if response.clicked() || response.secondary_clicked() {
                deeds.push(Deed::Node(row.node));
                if response.double_clicked() && row.full {
                    self.fold(row.node);
                }
            }
            let menu = match row.node {
                Node::Bone(_) => BONE_MENU,
                Node::Anchor(_) => ANCHOR_MENU,
                _ => continue,
            };
            response.context_menu(|ui| self.anchor_items(ui, menu, deeds));
        }
    }

    /// Свернуть или развернуть строку.
    fn fold(&mut self, node: Node) {
        let closed = &mut self.anchors.closed;
        match closed.iter().position(|n| *n == node) {
            Some(at) => drop(closed.remove(at)),
            None => closed.push(node),
        }
    }

    /// Правая половина: поля анкера, выбранного в дереве.
    fn anchor_panel(&self, f: &mut Form<'_>, masks: &mut Masks, typed: &mut Option<Place>, deeds: &mut Vec<Deed>) {
        let Some(model) = &self.model else { return };
        let list = model.doc.anchors();
        let index = self.anchor_now();
        let blank = pmx_doc::anchors::Anchor::new(Shape::Cube, vec![[0.0; 3]; 8]);
        let a = index.map_or(&blank, |n| &list[n]);
        let known = index.is_some();
        f.when(known, |f| {
            f.label(246.0, 70.0, 60.0, t!("Имя:"));
            f.c.by_enter = true;
            if let Some(name) = f.line(t!("Имя анкера"), 312.0, 67.0, 128.0, if known { &a.name } else { "" }) {
                deeds.push(Deed::Name(name));
            }
            f.c.by_enter = false;
            f.label(446.0, 70.0, 64.0, t!("Отражение:"));
            let pair = a.mirror.and_then(|n| Some((n, list.get(n)?)));
            let sign = if a.reflected { "← " } else { "→ " };
            let text = pair.map_or(String::new(), |(_, p)| format!("{sign}{}", p.name));
            let place = f.at(512.0, 68.0, 95.0, 18.0);
            let link = f.c.ui.interact(place, f.c.ui.scope_id().with("отражение"), egui::Sense::CLICK);
            link.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Link, pair.is_some(), t!("Отражение анкера")));
            if known {
                f.write(place, &text, Align2::LEFT_CENTER, 11.5);
            }
            if let Some((n, _)) = pair.filter(|_| link.clicked()) {
                deeds.push(Deed::Pair(n));
            }
            if f.check(235.0, 98.0, 88.0, t!("Фиксир. поз."), a.fixed) {
                deeds.push(Deed::Fixed);
            }
            f.label(326.0, 99.0, 60.0, t!("Цвет:"));
            let mut color = a.color;
            if known && f.paint(t!("Цвет анкера"), 392.0, 95.0, 37.0, 19.0, &mut color) {
                deeds.push(Deed::Color(color));
            }
            f.label(455.0, 99.0, 46.0, t!("Форма:"));
            f.label(504.0, 99.0, 90.0, if known { shape_name(a.shape) } else { "-" });
            f.when(a.parent.is_none(), |f| {
                f.label(235.0, 129.0, 80.0, t!("Целевая кость :"));
                let bones: Vec<String> = model.doc.pmx().bones.iter().enumerate().map(|(n, b)| format!("{n} : {}", b.name)).collect();
                let target = self.anchors.target.or(usize::try_from(a.bone).ok()).filter(|b| known && *b < bones.len());
                if let Some(bone) = f.combo(t!("Целевая кость"), 314.0, 126.0, 137.0, &bones, target) {
                    deeds.push(Deed::Target(bone));
                }
                if f.press(457.0, 124.0, 63.0, 23.0, t!("←Прим")) {
                    deeds.push(Deed::TakeBone);
                }
                f.label(332.0, 160.0, 42.0, t!("Метод:"));
                f.c.tints = Mode::ALL.map(|m| paint_of(mode_color(m))).to_vec();
                let names = ["BDEF1", "BDEF2", "BDEF4", "SDEF", "QDEF"].map(str::to_owned);
                let chosen = Mode::ALL.iter().position(|m| *m == a.mode).filter(|_| known);
                if let Some(n) = f.combo(t!("Метод веса"), 374.0, 157.0, 91.0, &names, chosen) {
                    deeds.push(Deed::Method(Mode::ALL[n]));
                }
                f.c.tints.clear();
                f.label(470.0, 160.0, 58.0, t!("Помошник:"));
                let names = [t!("Выкл"), t!("Ось"), t!("Расст")].map(str::to_owned);
                let chosen = Guide::ALL.iter().position(|g| *g == a.guide).filter(|_| known);
                if let Some(n) = f.combo(t!("Помощник веса"), 531.0, 157.0, 64.0, &names, chosen) {
                    deeds.push(Deed::Helper(Guide::ALL[n]));
                }
            });
            if f.check(245.0, 159.0, 80.0, t!("Вес вкл"), known && a.weighs) {
                deeds.push(Deed::Weighs);
            }
            f.when(!a.fixed && !a.reflected, |f| self.anchor_points_part(f, a, index, typed, deeds));
            f.when(a.parent.is_none(), |f| {
                f.group(234.0, 280.0, 361.0, 92.0, t!("Уточнение"));
                for (field, (title, x, y, name)) in [
                    (t!("Матер"), 283.0, 298.0, t!("Материалы анкера")),
                    (t!("Верш"), 283.0, 336.0, t!("Вершины анкера")),
                    (t!("-Матер"), 471.0, 298.0, t!("Исключённые материалы")),
                    (t!("- Верш"), 471.0, 336.0, t!("Исключённые вершины")),
                ]
                .into_iter()
                .enumerate()
                {
                    let place = f.at(if x < 300.0 { 246.0 } else { 412.0 }, y + 2.0, if x < 300.0 { 37.0 } else { 56.0 }, 16.0);
                    let tag = f.c.ui.interact(place, f.c.ui.scope_id().with(("подпись поля", field)), egui::Sense::CLICK);
                    tag.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, f.on, format!("{name}: {}", t!("меню"))));
                    f.write(place, title, Align2::LEFT_CENTER, 11.5);
                    let any = !mask(a, field).is_empty() || !mask(a, (field + 2) % 4).is_empty();
                    if f.on && known {
                        egui::Popup::context_menu(&tag).show(|ui| {
                            ui.spacing_mut().item_spacing.y = 0.0;
                            mask_menu(ui, field, any, [!self.selected_vertices().is_empty(), self.masks_materials()], deeds);
                        });
                    }
                    let shown = mask(a, field).iter().map(ToString::to_string).collect::<Vec<_>>().join(",");
                    mask_field(f, name, (x, y), field, &shown, masks, deeds);
                }
            });
        });
    }

    fn anchor_points_part(
        &self,
        f: &mut Form<'_>,
        a: &pmx_doc::anchors::Anchor,
        index: Option<usize>,
        typed: &mut Option<Place>,
        deeds: &mut Vec<Deed>,
    ) {
        f.group(234.0, 189.0, 361.0, 83.0, t!("Вершины анкера"));
        let names: Vec<String> = (1..=a.free_points()).map(|n| n.to_string()).collect();
        let corner = self.anchors.corner.filter(|k| index.is_some() && *k < names.len());
        if let Some(k) = f.combo(t!("Вершина анкера"), 249.0, 208.0, 81.0, &names, corner) {
            deeds.push(Deed::Corner(k));
        }
        f.c.by_enter = true;
        let of = (index, corner, corner.map(|k| a.points[k]));
        let typed = match typed {
            Some(place) if place.of == of => place,
            _ => typed.insert(Place { of, texts: [const { None }; 3] }),
        };
        if point_fields(f, typed) && corner.is_some() && typed.texts.iter().any(Option::is_some) {
            deeds.push(Deed::Place(std::mem::take(&mut typed.texts).map(|t| t.as_deref().and_then(typed_number))));
        }
        f.when(a.is_round(), |f| {
            if f.check(258.0, 243.0, 78.0, t!("Манипул:"), a.is_round() && !a.radius_fixed) {
                deeds.push(Deed::Loose);
            }
            f.when(a.radius_fixed, |f| {
                f.label(340.0, 244.0, 20.0, "R :");
                let radius = if a.is_round() { a.radius } else { 0.0 };
                if let Some(v) = f.num_as(t!("Радиус анкера"), 361.0, 241.0, 58.0, number(radius)) {
                    deeds.push(Deed::Radius(v));
                }
            });
        });
        f.c.by_enter = false;
        f.label(434.0, 244.0, 86.0, t!("Ось Верш/Пол"));
        for n in 0..6 {
            let (x, y) = (525.0 + 19.0 * (n % 3) as f32, if n < 3 { 250.0 } else { 233.0 });
            f.when(self.side_works(n), |f| {
                if f.press(x, y, 18.0, 18.0, &(n + 1).to_string()) {
                    deeds.push(Deed::Side(n));
                }
            });
        }
    }

    fn anchor_deed(&mut self, deed: Deed, ctx: &egui::Context) {
        let both = self.mirrors_edits();
        match deed {
            Deed::Do(act) => self.anchor_do(act, ctx),
            Deed::Node(node) => self.choose_node(node),
            Deed::Tick(Node::Bone(b)) => {
                let ticked = &mut self.anchors.ticked;
                if !ticked.remove(&b) {
                    ticked.insert(b);
                }
            }
            Deed::Tick(Node::Anchor(n)) => self.turn_anchor(n),
            Deed::Tick(_) => {}
            Deed::Name(name) => {
                let taken = self.document().is_some_and(|d| d.anchors().iter().any(|a| a.name == name));
                let same = self.anchor_now().zip(self.document()).is_some_and(|(n, d)| d.anchors()[n].name == name);
                if name.is_empty() {
                    self.result(t!("Имя не может быть пустым."));
                } else if same {
                } else if taken {
                    self.result(t!("Такое имя уже есть у другого анкера."));
                } else {
                    self.edit_anchor("Имя анкера", false, |a| a.name.clone_from(&name));
                }
            }
            Deed::Fixed => self.edit_anchor("Закрепить анкер", true, |a| a.fixed ^= true),
            Deed::Color(color) => self.edit_anchor("Цвет анкера", false, |a| a.color = color),
            Deed::Pair(n) => self.choose_node(Node::Anchor(n)),
            Deed::Target(bone) => self.anchors.target = Some(bone),
            Deed::TakeBone => {
                if let Some(bone) = self.anchors.target.take() {
                    self.edit_anchor("Кость анкера", false, |a| a.bone = bone as i32);
                    self.anchors.reveal = true;
                }
            }
            Deed::Weighs => self.edit_anchor("Вес анкера", false, |a| a.weighs ^= true),
            Deed::Method(mode) => self.edit_anchor("Метод веса анкера", both, |a| a.mode = mode),
            Deed::Helper(guide) => self.edit_anchor("Помощник анкера", both, |a| a.guide = guide),
            Deed::Corner(k) => {
                self.anchors.corner = Some(k);
                if let Some(n) = self.anchor_now() {
                    self.choose_points([(n, k)]);
                }
            }
            Deed::Place(typed) => {
                let Some(k) = self.anchors.corner else { return };
                self.edit_anchor("Точка анкера", false, |a| {
                    if let Some(point) = a.points.get_mut(k) {
                        point.iter_mut().zip(typed).for_each(|(old, new)| *old = new.unwrap_or(*old));
                    }
                });
            }
            Deed::Loose => {
                self.edit_anchor("Точка радиуса анкера", false, |a| a.radius_fixed ^= true);
                let count = self.anchor_now().and_then(|n| Some(self.document()?.anchors()[n].free_points())).unwrap_or(0);
                self.anchors.corner = self.anchors.corner.filter(|k| *k < count);
                self.anchors.chosen.retain(|(_, k)| *k < count.max(1));
            }
            Deed::Radius(v) => self.edit_anchor("Радиус анкера", false, |a| a.set_radius(v)),
            Deed::Side(n) => self.choose_side(n),
            Deed::Mask(field, numbers) => {
                self.edit_anchor("Уточнить анкер", false, |a| mask_mut(a, field).clone_from(&numbers))
            }
            Deed::ByView { field, hidden, add } => self.mask_by_view(field, hidden, add, ctx),
            Deed::ByVertices { field, add } => self.mask_by_vertices(field, add, ctx),
            Deed::ShowMasked(vertices) => self.show_masked(vertices),
            Deed::ClearMask(field) => {
                self.anchors.masks[field] = None;
                self.edit_anchor("Уточнить анкер", false, |a| mask_mut(a, field).clear());
            }
        }
    }

    /// Окошко «что взять из файла».
    fn skeleton_choice(&mut self, ctx: &egui::Context) {
        let Some(mut asking) = self.anchors.asking.take() else { return };
        let (mut open, mut done) = (true, None);
        tool(ctx, t!("Что загрузить"), vec2(312.0, 215.0), &mut open, |f| {
            let rows = [
                (17.0, t!("Загрузить кости"), t!("Убрать прежние кости")),
                (50.0, t!("Загрузить морфы костей"), ""),
                (83.0, t!("Загрузить тела"), t!("Убрать прежние тела")),
                (116.0, t!("Загрузить соединения"), t!("Убрать прежние соединения")),
                (149.0, t!("Загрузить анкеры"), t!("Убрать прежние анкеры")),
            ];
            for (n, (y, load, clear)) in rows.into_iter().enumerate() {
                f.when(asking.has[n], |f| {
                    asking.choice.load[n] ^= f.check(23.0, y - 1.0, 130.0, load, asking.choice.load[n]);
                    f.when(asking.choice.load[n], |f| {
                        if !clear.is_empty() {
                            asking.choice.clear[n] ^= f.check(155.0, y - 1.0, 155.0, clear, asking.choice.clear[n]);
                        }
                    });
                });
            }
            f.label(153.0, 35.0, 156.0, t!("※Также будет сброшен вес вершин"));
            if f.press(144.0, 180.0, 75.0, 23.0, "OK") {
                done = Some(true);
            }
            if f.press(225.0, 180.0, 75.0, 23.0, t!("Отмена")) {
                done = Some(false);
            }
        });
        match done {
            Some(true) => {
                for n in 0..5 {
                    asking.choice.clear[n] &= asking.choice.load[n];
                }
                self.answer_skeleton(*asking);
            }
            None if open => self.anchors.asking = Some(asking),
            _ => {}
        }
    }
}

fn typed_number(text: &str) -> Option<f32> {
    text.trim().replace(',', ".").parse().ok().filter(|v: &f32| v.is_finite())
}

/// Поля x, y и z с общим меню у подписей. Меню, как и клавиши, только заполняет поля;
/// возвращает, нажали ли в одном из них Enter.
fn point_fields(f: &mut Form<'_>, place: &mut Place) -> bool {
    let point = place.of.2;
    let own = |k: usize| point.map_or("-".to_owned(), |p| number(p[k]));
    let (mut tags, mut fields, mut entered) = (Vec::new(), Vec::new(), false);
    for (k, (x, letter)) in [(361.0, "x :"), (442.0, "y :"), (525.0, "z :")].into_iter().enumerate() {
        f.vector(x - 18.0, 211.0, 18.0, letter);
        tags.extend(f.tag.take());
        let (rect, shown, live) = (f.at(x, 208.0, 58.0, 20.0), place.texts[k].clone().unwrap_or_else(|| own(k)), f.live());
        let done = f.c.field_aligned(&t!("Вершина анкера: {}", ["X", "Y", "Z"][k]), rect, &shown, live, Align2::RIGHT_CENTER);
        entered |= done.is_some();
        let Some(field) = f.c.last.take() else { continue };
        let text = done.or_else(|| f.c.ui.data(|d| d.get_temp::<String>(field.id))).unwrap_or(shown);
        if text != own(k) || place.texts[k].is_some() {
            place.texts[k] = Some(text.clone());
        }
        fields.push((field, text));
    }
    let pasted = f.c.ui.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Paste(_))));
    let mut new = Typed::default();
    if let Some((_, text)) = fields.iter().find(|(field, text)| pasted && field.has_focus() && typed_numbers(text).len() > 1) {
        new.0.iter_mut().zip(typed_numbers(text)).for_each(|(place, v)| *place = Some(v));
    }
    let open = |r: &egui::Response| r.secondary_clicked() || egui::Popup::is_id_open(&r.ctx, r.id.with("меню ряда"));
    if let (Some(tag), Some((field, text))) = (tags.iter().find(|r| f.on && open(r)), fields.first()) {
        let values: Vec<f32> = fields.iter().map(|(_, text)| typed_number(text).unwrap_or(0.0)).collect();
        f.vector_menu(tag, (field, text, true), &values, 1.0, &mut new);
    }
    for (k, v) in new.0.into_iter().take(3).enumerate() {
        if let Some(v) = v {
            place.texts[k] = Some(number(v));
            f.c.ui.data_mut(|d| d.remove::<String>(fields[k].0.id));
        }
    }
    entered
}

fn mask_field(f: &mut Form<'_>, name: &str, (x, y): (f32, f32), field: usize, shown: &str, masks: &mut Masks, deeds: &mut Vec<Deed>) {
    let rect = f.at(x, y, 118.0, 30.0);
    // Enter применяет набранное, а не начинает строку.
    let entered = f.c.ui.input(|i| i.key_pressed(egui::Key::Enter));
    let text = masks[field].clone().unwrap_or_else(|| shown.to_owned());
    if let Some(typed) = f.area(name, rect, &text) {
        masks[field] = Some(typed.replace(['\n', '\r'], ""));
    }
    if entered && let Some(typed) = masks[field].take() {
        deeds.push(Deed::Mask(field, typed.split(',').filter_map(|n| n.trim().parse().ok()).collect()));
    }
}

fn mask_menu(ui: &mut Ui, field: usize, any: bool, [chosen, by_materials]: [bool; 2], deeds: &mut Vec<Deed>) {
    let mut row = |ui: &mut Ui, label: &'static str, enabled: bool, deed: Deed| {
        if menu_row(ui, label, "", None, enabled).clicked() {
            ui.close();
            deeds.push(deed);
        }
    };
    if field % 2 == 1 {
        row(ui, "Применить|S", chosen, Deed::ByVertices { field, add: false });
        row(ui, "Добавить|A", chosen, Deed::ByVertices { field, add: true });
        ui.separator();
        row(ui, "Выбрать вершины|M", any, Deed::ShowMasked(true));
    } else {
        row(ui, "Применить|S", by_materials, Deed::ByView { field, hidden: false, add: false });
        row(ui, "Добавить|A", by_materials, Deed::ByView { field, hidden: false, add: true });
        ui.separator();
        row(ui, "Применить исключенные|E", by_materials, Deed::ByView { field, hidden: true, add: false });
        row(ui, "Добавить исключенные|X", by_materials, Deed::ByView { field, hidden: true, add: true });
        ui.separator();
        row(ui, "Показать|M", any, Deed::ShowMasked(false));
    }
    ui.separator();
    row(ui, "Сброс|I", true, Deed::ClearMask(field));
}

fn dotted(painter: &egui::Painter, from: egui::Pos2, to: egui::Pos2, color: Color32) {
    let (from, to) = (from.floor(), to.floor());
    let way = to - from;
    // Сглаживание съело бы такие мелкие точки, поэтому они рисуются сеткой.
    let mut dots = egui::Mesh::default();
    for step in 0..=(way.length() / 2.0) as usize {
        let at = from + way.normalized() * (2.0 * step as f32);
        dots.add_colored_rect(Rect::from_min_size(at, vec2(1.0, 1.0)), color);
    }
    painter.add(dots);
}

/// Галочка Windows: синяя, когда стоит.
fn tick_box(painter: &egui::Painter, rect: Rect, on: bool, enabled: bool) {
    let blue = if enabled { Color32::from_rgb(0, 95, 184) } else { Color32::from_gray(190) };
    let (fill, line) = if on { (blue, blue) } else { (Color32::from_gray(253), Color32::from_gray(98)) };
    painter.rect(rect, 3.0, fill, Stroke::new(1.0, line), StrokeKind::Inside);
    if on {
        let c = rect.center();
        let way = vec![c + vec2(-3.0, 0.0), c + vec2(-1.0, 2.0), c + vec2(3.0, -2.5)];
        painter.add(egui::Shape::line(way, Stroke::new(1.3, Color32::WHITE)));
    }
}
