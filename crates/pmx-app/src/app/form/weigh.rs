//! «Рисование веса и UV» прежнего вида: окно и сама кисть.

use egui::Stroke as Pen;
use pmx_doc::weights::{self, Slots};
use pmx_render::glam::Vec2;

use super::tool::{Item, rows, tool};
use super::*;
use crate::vertices::SelectMode;

/// Чем красят.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Way {
    /// Ровно весь круг.
    #[default]
    Fill,
    /// К краю круга слабее.
    Fade,
    /// Четыре кости сразу.
    Four,
    /// Вдоль линии от одного веса до другого.
    Range,
    /// Вдоль линии от весов одной вершины до весов другой.
    Blend,
    Uv,
}

impl Way {
    fn by_line(self) -> bool {
        matches!(self, Way::Range | Way::Blend)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum UvBlend {
    Replace,
    Add,
    Multiply,
    Mix,
}

/// Проход кисти от нажатия до отпускания.
struct Stroke {
    from: Vec2,
    last: Vec2,
    /// Когда распылять в следующий раз.
    next: f64,
    key: u64,
}

pub(in crate::app) struct Weigher {
    way: Way,
    /// Каким из двух способов красит линия.
    line: Way,
    qdef: bool,
    value: f32,
    only_weighted: bool,
    only_chosen: bool,
    spray: bool,
    minus: bool,
    /// За сколько секунд и как часто в миллисекундах распыляется вес.
    time: u32,
    every: u32,
    range: [f32; 2],
    down: bool,
    two: bool,
    take_bones: bool,
    masked: bool,
    four: Slots,
    only_two: bool,
    /// Точка на площадке четырёх костей и видна ли она.
    spot: [f32; 2],
    seen: bool,
    /// Набор UV: 0 — основной.
    uv: usize,
    color: [f32; 4],
    blend: UvBlend,
    limit: bool,
    stroke: Option<Stroke>,
    strokes: u64,
    /// Что было включено до начала рисования.
    before: Option<([bool; 5], bool, bool)>,
}

impl Default for Weigher {
    fn default() -> Self {
        Self {
            way: Way::Fill,
            line: Way::Range,
            qdef: false,
            value: 1.0,
            only_weighted: false,
            only_chosen: false,
            spray: false,
            minus: false,
            time: 5,
            every: 50,
            range: [0.0, 1.0],
            down: false,
            two: true,
            take_bones: true,
            masked: true,
            four: [(0, 0.0); 4],
            only_two: false,
            spot: [0.0; 2],
            seen: false,
            uv: 1,
            color: [0.0, 0.0, 0.0, 1.0],
            blend: UvBlend::Replace,
            limit: true,
            stroke: None,
            strokes: 0,
            before: None,
        }
    }
}

impl Weigher {
    /// Доли костей по точке площадки: чем ближе угол, тем больше доля его кости.
    fn spread(&mut self, [x, y]: [f32; 2]) {
        self.spot = [x, y];
        let far = if self.only_two {
            [x, 1.0 - x, f32::INFINITY, f32::INFINITY]
        } else {
            [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)].map(|(a, b)| Vec2::new(x - a, y - b).length())
        };
        let shares = match far.iter().position(|d| *d <= 0.0) {
            Some(corner) => std::array::from_fn(|n| f32::from(n == corner)),
            None => {
                let near = far.map(|d| 1.0 / d);
                let total: f32 = near.iter().sum();
                near.map(|n| n / total)
            }
        };
        self.four.iter_mut().zip(shares).for_each(|(place, share)| place.1 = share);
    }

    fn mix(&self, own: [f32; 4]) -> [f32; 4] {
        let new = self.color;
        let mut out: [f32; 4] = std::array::from_fn(|k| match self.blend {
            UvBlend::Replace => new[k],
            UvBlend::Add => own[k] + new[k],
            UvBlend::Multiply => own[k] * new[k],
            UvBlend::Mix => own[k] + (new[k] - own[k]) * new[3],
        });
        if self.blend == UvBlend::Mix {
            out[3] = 1.0;
        }
        if self.limit { out.map(|v| v.clamp(0.0, 1.0)) } else { out }
    }

    /// Сколько веса добавляет одно распыление.
    fn puff(&self) -> f32 {
        let times = self.time * 1000 / self.every.max(1);
        let puff = if times == 0 { 0.0 } else { self.value * 5.0 / times as f32 };
        if self.minus { -puff } else { puff }
    }
}

impl App {
    /// Окно рисования весов. Само рисование включает его кнопка «Пуск».
    pub(in crate::app) fn toggle_old_brush(&mut self) {
        self.dialogs.paint ^= true;
    }

    /// Начать или закончить рисование.
    pub(in crate::app) fn switch_weigher(&mut self, on: bool) {
        if on == self.vertex_tools.brush || !self.legacy() {
            return;
        }
        self.form.weigher.stroke = None;
        if !on {
            self.vertex_tools.brush = false;
            if let Some((kinds, points, colors)) = self.form.weigher.before.take() {
                self.view.kinds = kinds;
                let show = self.settings.show_mut();
                (show.points, show.old.weight_colors) = (show.points && points, show.old.weight_colors && colors);
            }
            return;
        }
        self.switch_builder(false);
        (self.knife.on, self.knife.from) = (false, None);
        self.vertex_tools.brush = true;
        let weigher = &mut self.form.weigher;
        weigher.before = Some((self.view.kinds, self.settings.show().points, self.settings.show().old.weight_colors));
        (self.view.kinds[0], self.view.kinds[2]) = (true, true);
        // Вершины видны и окрашены весом; сама поверхность остаётся как была.
        let show = self.settings.show_mut();
        show.points = true;
        show.old.weight_colors |= weigher.way != Way::Uv;
        let Some(model) = &mut self.model else { return };
        let bones = &mut model.selection.bone;
        let first = bones.primary_first().first().copied().or((!model.doc.pmx().bones.is_empty()).then_some(0));
        if weigher.way != Way::Blend || bones.len() == 0 {
            bones.set(first);
        }
        // «Вершина» красит только выбранные: снять выбор значило бы не красить ничего.
        if !weigher.only_chosen {
            model.choose_faces(Vec::new());
            model.select_vertices([], SelectMode::Replace);
        }
        [&mut model.selection.body, &mut model.selection.joint].into_iter().for_each(|s| s.set(None));
    }

    /// Вопрос плагина об окне рисования; `new` меняет ответ.
    pub(in crate::app) fn weigher_words(&mut self, what: &str, new: Option<&str>) -> Option<String> {
        let new = new.and_then(|n| n.trim().parse::<i32>().ok());
        if let Some(on) = new.filter(|_| what == "draw") {
            self.switch_weigher(on != 0);
        }
        let drawing = self.vertex_tools.brush;
        let s = &mut self.form.weigher;
        Some(
            match what {
                "draw" => i32::from(drawing),
                // Ответ и запись у старого редактора противоположны друг другу.
                "fade" => {
                    if let Some(on) = new {
                        s.way = if on != 0 { Way::Fill } else { Way::Fade };
                    }
                    i32::from(s.way == Way::Fade)
                }
                "weight" => {
                    if let Some(v) = new {
                        s.value = v as f32 * 0.01;
                    }
                    // Сотые доли в двоичной записи чуть меньше себя, и без добавки 29 читалось бы как 28.
                    (s.value * 100.0 + 1e-3) as i32
                }
                "spray" => {
                    s.spray = new.map_or(s.spray, |on| on != 0);
                    i32::from(s.spray)
                }
                // Оба числа старый редактор писал в одно поле — время распыления.
                "power" | "interval" => {
                    if let Some(v) = new {
                        s.time = v.clamp(1, if what == "power" { 30 } else { i32::MAX }) as u32;
                    }
                    s.time as i32
                }
                "plus" => {
                    s.minus = new.map_or(s.minus, |on| on == 0);
                    i32::from(!s.minus)
                }
                _ => return None,
            }
            .to_string(),
        )
    }

    /// Мышь в 3D-виде, пока красят.
    pub(in crate::app) fn weigh_mouse(&mut self, ui: &Ui, response: &egui::Response, rect: Rect, view: &PickView) {
        let (now, pressed, held, right, keys, time) = ui.input(|i| {
            let p = &i.pointer;
            (p.latest_pos(), p.primary_pressed(), p.primary_down(), p.secondary_pressed(), i.modifiers, i.time)
        });
        let Some(pointer) = now else { return };
        let mut at = Vec2::new(pointer.x - rect.min.x, pointer.y - rect.min.y);
        let radius = self.view.radius;
        if pressed && response.contains_pointer() {
            if keys.shift && !keys.command {
                return self.weigh_bone(view, at);
            }
            if keys.command {
                return self.weigh_pipette(view, at);
            }
            self.weigh_begin(at, time);
            if !self.form.weigher.way.by_line() && self.form.weigher.stroke.is_some() {
                let sprays = self.weigh_sprays();
                if !sprays {
                    let places = self.old_vertices(view);
                    self.dab(&places, &[at], None);
                }
            }
        }
        let by_line = self.form.weigher.way.by_line();
        if right && by_line {
            self.form.weigher.stroke = None;
        }
        let Some(stroke) = &self.form.weigher.stroke else { return };
        let (from, last, next) = (stroke.from, stroke.last, stroke.next);
        if by_line {
            if keys.shift {
                at = to_eighth(from, at);
            }
            if let Some(stroke) = &mut self.form.weigher.stroke {
                stroke.last = at;
            }
            if !held {
                self.form.weigher.stroke = None;
                if from != at {
                    self.weigh_line(view, from, at);
                }
            }
            return;
        }
        if self.weigh_sprays() {
            let every = f64::from(self.form.weigher.every.max(1)) / 1000.0;
            let puffs = (((time - next) / every).floor() + 1.0).max(0.0);
            if puffs > 0.0 {
                let places = self.old_vertices(view);
                self.dab(&places, &[at], Some(self.form.weigher.puff() * puffs as f32));
                if let Some(stroke) = &mut self.form.weigher.stroke {
                    stroke.next += puffs * every;
                }
            }
            if held {
                ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(every));
            }
        } else if last != at {
            // Быстрое движение не оставляет пропусков. Складывать и умножать UV лишний раз нельзя.
            let steps = match self.form.weigher.way {
                Way::Uv => 1,
                _ => (last.distance(at) / (radius * 0.25).max(1.0)).ceil().clamp(1.0, 64.0) as usize,
            };
            let path: Vec<Vec2> = (1..=steps).map(|n| last.lerp(at, n as f32 / steps as f32)).collect();
            let places = self.old_vertices(view);
            self.dab(&places, &path, None);
        }
        match &mut self.form.weigher.stroke {
            Some(stroke) if held => stroke.last = at,
            stroke => *stroke = None,
        }
    }

    fn weigh_sprays(&self) -> bool {
        self.form.weigher.spray && matches!(self.form.weigher.way, Way::Fill | Way::Fade)
    }

    fn weigh_begin(&mut self, at: Vec2, time: f64) {
        let Some(model) = &self.model else { return };
        let s = &mut self.form.weigher;
        let sets = usize::from(model.doc.pmx().header.additional_uv_count);
        if s.way == Way::Uv && s.uv > sets {
            self.notice = Some((t!("У модели нет набора UV{}", s.uv), Instant::now()));
            return;
        }
        if s.way != Way::Uv && model.selection.bone.len() == 0 {
            return;
        }
        s.strokes += 1;
        let next = time + f64::from(s.every) / 1000.0;
        s.stroke = Some(Stroke { from: at, last: at, next, key: 0x7765_6967_6800_0000 | s.strokes });
    }

    /// Мазки кисти в этих точках; с `puff` вес не задаётся, а прибавляется.
    fn dab(&mut self, places: &[(usize, Vec2)], path: &[Vec2], puff: Option<f32>) {
        let radius = self.view.radius;
        let Some(model) = &mut self.model else { return };
        let s = &self.form.weigher;
        let Some(key) = s.stroke.as_ref().map(|s| s.key) else { return };
        let bone = model.selection.bone.primary_first().first().map_or(-1, |b| *b as i32);
        let picked = |i: usize| !s.only_chosen || model.vertex_selection.get(i).copied().unwrap_or(false);
        let by_bone = matches!(s.way, Way::Fill | Way::Fade);
        let p = model.doc.pmx();
        let suits =
            |i: usize| picked(i) && !(by_bone && s.only_weighted && !weights::slots(&p.vertices[i].skinning).iter().any(|w| w.0 == bone));
        let mut touched: Vec<(usize, f32)> = Vec::new();
        for at in path {
            let near = places.iter().filter(|(_, place)| place.distance(*at) <= radius);
            touched.extend(near.filter(|(i, _)| suits(*i)).map(|(i, place)| (*i, 1.0 - place.distance_squared(*at) / (radius * radius))));
        }
        if touched.is_empty() {
            return;
        }
        let count = p.bones.len() as i32;
        let four: Slots = s.four.map(|(b, w)| if b < count { (b, w) } else { (-1, 0.0) });
        let label = if s.way == Way::Uv { "Кисть UV" } else { "Кисть весов" };
        model.doc.edit_held(label, Sections::VERTICES, key, |p| {
            if s.qdef && s.way != Way::Uv && p.header.version < 2.1 {
                p.header.version = 2.1;
            }
            for (i, force) in touched {
                let vertex = &mut p.vertices[i];
                if s.way == Way::Uv {
                    match s.uv {
                        0 => {
                            let [u, v] = vertex.uv;
                            let [u, v, ..] = s.mix([u, v, 0.0, 1.0]);
                            vertex.uv = [u, v];
                        }
                        n => vertex.additional_uv[n - 1] = s.mix(vertex.additional_uv[n - 1]),
                    }
                    continue;
                }
                let mut slots = weights::slots(&vertex.skinning);
                if s.way == Way::Four {
                    let own = if s.only_two { 2 } else { 4 };
                    slots[..own].copy_from_slice(&four[..own]);
                } else {
                    let force = if s.way == Way::Fade { force } else { 1.0 };
                    weights::lay(&mut slots, bone, |own| match puff {
                        Some(puff) => own + puff * force,
                        None => s.value * force,
                    });
                }
                vertex.skinning = weights::settle(&slots, s.qdef);
            }
        });
    }

    /// Shift: ближайшая кость в круге.
    fn weigh_bone(&mut self, view: &PickView, at: Vec2) {
        if self.form.weigher.way == Way::Uv {
            return;
        }
        let Some(bone) = self.nearest_in_circle(&self.old_centres(2, view), at) else { return };
        let Some(model) = &mut self.model else { return };
        model.selection.bone.set(Some(bone));
        if self.form.weigher.way == Way::Four {
            self.form.weigher.four[0].0 = bone as i32;
        }
    }

    fn nearest_in_circle(&self, places: &[(usize, Vec2)], at: Vec2) -> Option<usize> {
        let near = places.iter().map(|(i, place)| (*i, place.distance(at))).filter(|(_, far)| *far <= self.view.radius);
        near.min_by(|a, b| a.1.total_cmp(&b.1)).map(|(i, _)| i)
    }

    /// Ctrl: вес или UV ближайшей в круге вершины.
    fn weigh_pipette(&mut self, view: &PickView, at: Vec2) {
        let mut places = self.old_vertices(view);
        let Some(model) = &self.model else { return };
        let p = model.doc.pmx();
        let way = self.form.weigher.way;
        let bone = model.selection.bone.primary_first().first().map_or(-1, |b| *b as i32);
        let share = |i: usize| weights::slots(&p.vertices[i].skinning).into_iter().find(|w| w.0 == bone && bone >= 0);
        if !matches!(way, Way::Uv | Way::Four) {
            places.retain(|(i, _)| share(*i).is_some());
        }
        let Some(found) = self.nearest_in_circle(&places, at) else { return };
        let vertex = &p.vertices[found];
        let s = &mut self.form.weigher;
        if way == Way::Uv {
            match s.uv {
                0 => s.color = [vertex.uv[0], vertex.uv[1], 0.0, 1.0],
                n => s.color = vertex.additional_uv.get(n - 1).copied().unwrap_or(s.color),
            }
            return;
        }
        s.four = weights::slots(&vertex.skinning);
        s.value = if way == Way::Four { s.four[0].1 } else { share(found).map_or(s.value, |w| w.1) };
        s.only_two = matches!(vertex.skinning, pmx::Skinning::Bdef2 { .. } | pmx::Skinning::Sdef { .. });
        s.seen = false;
    }

    /// Веса вдоль проведённой линии.
    fn weigh_line(&mut self, view: &PickView, from: Vec2, to: Vec2) {
        let places = self.old_vertices(view);
        let Some(model) = &mut self.model else { return };
        let s = &self.form.weigher;
        let p = model.doc.pmx();
        let along = to - from;
        let part = |place: Vec2| (place - from).dot(along) / along.length_squared();
        let picked = |i: usize| !s.only_chosen || model.vertex_selection.get(i).copied().unwrap_or(false);
        let bone = model.selection.bone.primary_first().first().map_or(-1, |b| *b as i32);
        let mut made: Vec<(usize, Slots)> = Vec::new();
        let mut bones = std::collections::BTreeSet::new();
        if s.way == Way::Range {
            let [first, last] = if s.down { s.range } else { [s.range[1], s.range[0]] };
            for (i, place) in &places {
                let mut slots = weights::slots(&p.vertices[*i].skinning);
                let (t, own) = (part(*place), slots.iter().any(|w| w.0 == bone));
                if (0.0..=1.0).contains(&t) && picked(*i) && (own || !s.only_weighted) {
                    weights::lay(&mut slots, bone, |_| first + (last - first) * t);
                    made.push((*i, slots));
                }
            }
        } else {
            let nearest = |at: Vec2| places.iter().min_by(|a, b| a.1.distance(at).total_cmp(&b.1.distance(at))).map(|v| v.0);
            let (Some(a), Some(b)) = (nearest(from), nearest(to)) else { return };
            if a == b {
                return;
            }
            let ends = [a, b].map(|v| weights::slots(&p.vertices[v].skinning));
            for (i, place) in &places {
                let own = weights::slots(&p.vertices[*i].skinning);
                let kin = own.iter().any(|w| w.0 >= 0 && ends.iter().flatten().any(|e| e.0 == w.0));
                let t = part(*place);
                if (0.0..=1.0).contains(&t) && picked(*i) && (kin || !s.masked) {
                    let slots = weights::between(&ends[0], &ends[1], t, if s.two { 2 } else { 4 });
                    bones.extend(slots.iter().filter(|w| w.0 >= 0).map(|w| w.0 as usize));
                    made.push((*i, slots));
                }
            }
        }
        if made.is_empty() {
            return;
        }
        model.doc.edit("Переход веса", Sections::VERTICES, |p| {
            if s.qdef && p.header.version < 2.1 {
                p.header.version = 2.1;
            }
            for (i, slots) in &made {
                p.vertices[*i].skinning = weights::settle(slots, s.qdef);
            }
        });
        if s.way == Way::Blend && s.take_bones {
            model.selection.bone.set_many(bones, None);
        }
    }

    /// Круг кисти или проведённая линия.
    pub(in crate::app) fn weigh_marks(&self, painter: &egui::Painter, rect: Rect, at: egui::Pos2) {
        let s = &self.form.weigher;
        if !s.way.by_line() {
            let red = Pen::new(1.0, Color32::RED);
            painter.circle_stroke(at, self.view.radius, red);
            painter.line_segment([at - vec2(3.0, 0.0), at + vec2(3.0, 0.0)], red);
            painter.line_segment([at - vec2(0.0, 3.0), at + vec2(0.0, 3.0)], red);
        } else if let Some(stroke) = &s.stroke {
            let ends = [stroke.from, stroke.last].map(|p| rect.min + vec2(p.x, p.y));
            painter.line_segment(ends, Pen::new(1.0, Color32::YELLOW));
        }
    }

    pub(in crate::app) fn old_paint(&mut self, ctx: &egui::Context) {
        if !self.dialogs.paint || !self.legacy() {
            return;
        }
        let pasted = self.form.copied_bones();
        let started = self.vertex_tools.brush;
        let (mut open, mut start, mut bone) = (true, false, None);
        let Some(model) = &self.model else { return };
        let p = model.doc.pmx();
        let chosen = model.selection.bone.primary_first();
        let s = &mut self.form.weigher;
        tool(ctx, t!("Рисование веса и UV"), vec2(201.0, 419.0), &mut open, |f| {
            let frame = f.at(2.0, 40.0, 197.0, 377.0);
            f.c.ui.painter().rect_stroke(frame, 0.0, Pen::new(1.0, Color32::from_gray(100)), StrokeKind::Inside);
            inked(f, if started { Color32::BLUE } else { Color32::from_gray(109) }, |f| {
                start = f.toggle(9.0, 9.0, 66.0, 24.0, t!("Пуск"), started);
            });
            let by_uv = s.way == Way::Uv;
            f.when(!by_uv, |f| f.label(91.0, 9.0, 108.0, t!("Shift+: Выб кость")));
            f.label(96.0, 23.0, 100.0, t!("Ctrl+: Пипетка"));
            f.when(!by_uv, |f| bone = bone_part(f, p, chosen.first().copied()));
            let line = f.at(11.0, 131.0, 178.0, 1.0);
            f.c.ui.painter().rect_filled(line, 0.0, Color32::from_gray(100));
            f.label(12.0, 137.0, 62.0, t!("Режим:"));
            f.when(!by_uv, |f| {
                for (x, title, on, ink) in [(77.0, "-BDEF-", false, Color32::BLUE), (134.0, "-QDEF-", true, Color32::RED)] {
                    inked(f, ink, |f| {
                        if f.toggle(x, 133.0, 57.0, 22.0, title, s.qdef == on) {
                            s.qdef = on;
                        }
                    });
                }
            });
            let line = s.line;
            for (x, w, sign, hint, way) in [
                (10.0, 32.0, "●", t!("Ровная кисть"), Way::Fill),
                (44.0, 32.0, "◎", t!("Кисть, слабеющая к краю"), Way::Fade),
                (79.0, 32.0, "W4", t!("Четыре кости сразу"), Way::Four),
                (114.0, 34.0, ">>>", t!("Переход вдоль линии"), line),
                (157.0, 33.0, "UV", t!("Дополнительные UV"), Way::Uv),
            ] {
                // Пока красят, с весов на UV и обратно не переходят.
                let live = !started || (way == Way::Uv) == by_uv;
                let rect = f.at(x, 157.0, w, 23.0);
                let on = s.way == way;
                let response = f.c.button(rect, sign, on, live);
                response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, live, on, hint));
                if response.on_hover_text(hint).clicked() {
                    s.way = way;
                }
            }
            f.group(11.0, 185.0, 174.0, 39.0, t!("Цель"));
            let by_bones = !matches!(s.way, Way::Four | Way::Uv);
            f.when(by_bones, |f| {
                if f.check(27.0, 203.0, 60.0, t!("Вес"), s.only_weighted) {
                    s.only_weighted ^= true;
                }
            });
            if f.check(98.0, 203.0, 80.0, t!("Вершина"), s.only_chosen) {
                s.only_chosen ^= true;
            }
            match s.way {
                Way::Fill | Way::Fade => fill_part(f, s),
                Way::Range | Way::Blend => line_part(f, s),
                Way::Four => bone = four_part(f, s, p, &chosen, &pasted).or(bone),
                Way::Uv => uv_part(f, s),
            }
        });
        self.dialogs.paint = open;
        if let Some(bone) = bone
            && let Some(model) = &mut self.model
        {
            model.selection.bone.set(Some(bone));
        }
        if start {
            self.switch_weigher(!started);
        }
    }
}

/// Конец линии на ближайшем из восьми направлений.
fn to_eighth(from: Vec2, to: Vec2) -> Vec2 {
    let path = to - from;
    let turn = (path.y.atan2(path.x) / std::f32::consts::FRAC_PI_4).round() as i32;
    from + match turn.rem_euclid(8) {
        0 | 4 => Vec2::new(path.x, 0.0),
        2 | 6 => Vec2::new(0.0, path.y),
        _ => Vec2::new(path.x.signum(), path.y.signum()) * path.length() * std::f32::consts::FRAC_1_SQRT_2,
    }
}

/// Нарисовать другим цветом надписи.
fn inked(f: &mut Form<'_>, ink: Color32, draw: impl FnOnce(&mut Form<'_>)) {
    let before = std::mem::replace(&mut f.c.ink, ink);
    draw(f);
    f.c.ink = before;
}

/// Кость кисти, её родитель и дочерние. Возвращает кость, к которой перешли.
fn bone_part(f: &mut Form<'_>, p: &Pmx, now: Option<usize>) -> Option<usize> {
    let told = |b: usize| format!("{b} : {}", p.bones[b].name);
    let mut to = None;
    let now = now.filter(|b| *b < p.bones.len());
    let parent = now.and_then(|b| usize::try_from(p.bones[b].parent).ok()).filter(|b| *b < p.bones.len());
    f.label(20.0, 52.0, 30.0, t!("Род:"));
    f.name(50.0, 52.0, 112.0, &parent.map_or("-".to_owned(), told));
    f.when(parent.is_some(), |f| {
        if f.press(165.0, 47.0, 27.0, 23.0, "↑") {
            to = parent;
        }
    });
    f.bold(8.0, 76.0, t!("Цель:"));
    f.bold(50.0, 76.0, &now.map_or("-".to_owned(), told));
    let children: Vec<usize> = (0..p.bones.len()).filter(|b| now.is_some_and(|now| p.bones[*b].parent == now as i32)).collect();
    f.label(20.0, 100.0, 30.0, t!("Доч:"));
    // Выбранная строка списка живёт, пока не сменилась кость.
    let id = f.c.ui.scope_id().with("дочерняя кость кисти");
    let (of, mut at) = f.c.ui.data(|d| d.get_temp::<(Option<usize>, usize)>(id)).unwrap_or_default();
    if of != now || at >= children.len() {
        at = 0;
    }
    let names: Vec<String> = children.iter().map(|b| told(*b)).collect();
    if let Some(n) = f.combo(t!("Дочерние кости"), 49.0, 97.0, 111.0, &names, (!names.is_empty()).then_some(at)) {
        at = n;
    }
    f.c.ui.data_mut(|d| d.insert_temp(id, (now, at)));
    f.when(!children.is_empty(), |f| {
        if f.press(165.0, 97.0, 27.0, 23.0, "↓") {
            to = children.get(at).copied();
        }
    });
    to
}

/// Поле со списком готовых значений: можно выбрать, можно вписать своё.
fn typed_combo(f: &mut Form<'_>, name: &str, (x, y, w): (f32, f32, f32), items: &[u32], value: &mut u32) {
    if let Some(v) = f.int(name, x, y, w - 18.0, *value as i32) {
        *value = v.max(1) as u32;
    }
    let names: Vec<String> = items.iter().map(u32::to_string).collect();
    let now = items.iter().position(|v| v == value);
    if let Some(n) = f.combo(&t!("Готовое: {}", name), x + w - 18.0, y, 18.0, &names, now) {
        *value = items[n];
    }
}

fn fill_part(f: &mut Form<'_>, s: &mut Weigher) {
    f.group(11.0, 230.0, 174.0, 75.0, t!("Значение веса (x100)"));
    let name = t!("Вес кисти");
    if let Some(v) = f.track(name, (17.0, 248.0, 125.0, 18.0), s.value * 100.0, (0.0, 100.0)) {
        s.value = v.round() / 100.0;
    }
    if let Some(v) = f.num_as(name, 141.0, 247.0, 38.0, format!("{}", (s.value * 100.0).round())) {
        s.value = v / 100.0;
    }
    for (x, w, v) in [(18.0, 18.0, 0), (37.0, 26.0, 25), (64.0, 26.0, 50), (91.0, 25.0, 75), (118.0, 31.0, 100)] {
        if f.press(x, 270.0, w, 22.0, &v.to_string()) {
            s.value = v as f32 / 100.0;
        }
    }
    f.group(11.0, 311.0, 174.0, 93.0, t!("Распыление"));
    f.label(91.0, 321.0, 11.0, "+");
    f.label(164.0, 321.0, 11.0, "-");
    inked(f, if s.spray { Color32::from_rgb(0, 128, 0) } else { Color32::from_gray(109) }, |f| {
        if f.toggle(21.0, 329.0, 31.0, 22.0, t!("Вкл"), s.spray) {
            s.spray ^= true;
        }
    });
    f.label(57.0, 334.0, 30.0, t!("Сила"));
    let name = t!("Время распыления");
    if let Some(v) = f.track(name, (86.0, 333.0, 93.0, 18.0), s.time as f32, (1.0, 30.0)) {
        s.time = v.round() as u32;
    }
    typed_combo(f, name, (129.0, 348.0, 50.0), &[1, 2, 5, 10, 30], &mut s.time);
    f.label(21.0, 367.0, 80.0, t!("Добав／Вычит"));
    for (x, title, minus) in [(23.0, "＋", false), (64.0, "－", true)] {
        if f.radio(x, 382.0, 35.0, title, s.minus == minus) {
            s.minus = minus;
        }
    }
    f.label(101.0, 379.0, 35.0, t!("Част"));
    typed_combo(f, t!("Частота распыления"), (132.0, 376.0, 50.0), &[50, 100, 200, 500], &mut s.every);
}

fn line_part(f: &mut Form<'_>, s: &mut Weigher) {
    for (x, w, title, way) in [(15.0, 72.0, t!("Диап"), Way::Range), (93.0, 51.0, t!("Смеш"), Way::Blend)] {
        if f.toggle(x, 234.0, w, 22.0, title, s.way == way) {
            (s.way, s.line) = (way, way);
        }
    }
    f.group(11.0, 266.0, 174.0, 85.0, t!("Диапазон веса: нач-кон"));
    f.when(s.way == Way::Range, |f| {
        for (n, (y, name)) in [(283.0, t!("Вес в начале")), (328.0, t!("Вес в конце"))].into_iter().enumerate() {
            let now = s.range[n] * 100.0;
            let typed = f.num_as(name, 139.0, y, 38.0, format!("{}", now.round())).map(|v| v.clamp(0.0, 100.0));
            if let Some(v) = f.track(name, (15.0, y + 1.0, 125.0, 18.0), now, (0.0, 100.0)).or(typed) {
                s.range[n] = v.round() / 100.0;
            }
        }
        for (x, title, down) in [(51.0, "↑", false), (84.0, "↓", true)] {
            if f.toggle(x, 302.0, 27.0, 22.0, title, s.down == down) {
                s.down = down;
            }
        }
    });
    f.label(115.0, 308.0, 64.0, t!(":Направ"));
    f.group(11.0, 351.0, 174.0, 60.0, t!("Смешивание"));
    f.when(s.way == Way::Blend, |f| {
        for (x, y, w, title, on) in [
            (18.0, 368.0, 60.0, "BDEF2", &mut s.two),
            (80.0, 368.0, 100.0, t!("Кость"), &mut s.take_bones),
            (18.0, 390.0, 129.0, t!("Вершина с этими костями"), &mut s.masked),
        ] {
            if f.check(x, y, w, title, *on) {
                *on ^= true;
            }
        }
    });
}

/// Четыре кости и их доли. Возвращает первую кость, если её сменили.
fn four_part(f: &mut Form<'_>, s: &mut Weigher, p: &Pmx, chosen: &[usize], pasted: &[usize]) -> Option<usize> {
    #[derive(Clone, Copy)]
    enum Wish {
        Paste(usize),
        Sum,
        Across,
        Down,
    }
    let bones: Vec<String> = p.bones.iter().enumerate().map(|(i, b)| format!("{i}:{}", b.name)).collect();
    let (first, mut wish) = (s.four[0].0, None);
    f.group(11.0, 230.0, 174.0, 174.0, "BDEF4");
    let two = s.only_two;
    for (n, (x, y, field, at)) in
        [(17.0, 245.0, 269.0, 17.0), (104.0, 245.0, 269.0, 141.0), (17.0, 378.0, 356.0, 17.0), (104.0, 378.0, 356.0, 141.0)]
            .into_iter()
            .enumerate()
    {
        f.when(n < 2 || !two, |f| {
            let now = usize::try_from(s.four[n].0).ok().filter(|b| *b < bones.len());
            if let Some(b) = f.combo(&t!("Кость {} из четырёх", n + 1), x, y, 75.0, &bones, now) {
                s.four[n].0 = b as i32;
            }
            let rect = f.at(x, y, 75.0, 20.0);
            let area = f.c.ui.interact(rect, f.c.ui.scope_id().with(("меню кости", n)), egui::Sense::hover());
            let paste = [Item::Row("Вставить индекс|V", "", None, !pasted.is_empty(), Wish::Paste(n))];
            egui::Popup::context_menu(&area).show(|ui| rows(ui, &paste, &mut wish));
        });
        f.when(n == 0 || !two, |f| {
            if let Some(v) = f.num_as(&t!("Доля {} из четырёх", n + 1), at, field, 38.0, format!("{:.2}", s.four[n].1 * 100.0))
            {
                s.four[n].1 = v / 100.0;
                if two {
                    s.four[1].1 = 1.0 - s.four[0].1;
                }
                s.seen = false;
            }
        });
    }
    if f.check(70.0, 271.0, 66.0, "BDEF2", two) {
        s.only_two ^= true;
        s.spread(s.spot);
    }
    if f.press(17.0, 296.0, 33.0, 23.0, t!("Взять")) {
        if f.c.ui.input(|i| i.modifiers.shift) {
            s.four.iter_mut().for_each(|place| place.0 = -1);
        }
        for (place, bone) in s.four.iter_mut().zip(chosen).filter(|_| !f.c.ui.input(|i| i.modifiers.shift)) {
            place.0 = *bone as i32;
        }
    }
    let mut spot = f.press(17.0, 327.0, 33.0, 23.0, "50").then_some([0.5, 0.5]);
    let pad = f.at(56.0, 290.0, 84.0, 64.0);
    let response = f.c.ui.interact(pad, f.c.ui.scope_id().with("доли четырёх костей"), egui::Sense::CLICK | egui::Sense::DRAG);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Slider, true, t!("Доли четырёх костей")));
    if let Some(at) = response.interact_pointer_pos().filter(|_| response.is_pointer_button_down_on() || response.clicked()) {
        let part = (at - pad.min) / pad.size();
        spot = Some([part.x.clamp(0.0, 1.0), part.y.clamp(0.0, 1.0)]);
    }
    let sort = [
        Item::Row("Довести вес до 100|C", "", None, true, Wish::Sum),
        Item::Line,
        Item::Row("Поменять левые и правые|H", "", None, true, Wish::Across),
        Item::Row("Поменять верхние и нижние|V", "", None, !two, Wish::Down),
    ];
    egui::Popup::context_menu(&response).show(|ui| rows(ui, &sort, &mut wish));
    if let Some(v) = f.track(t!("Доли по ширине"), (56.0, 356.0, 84.0, 18.0), s.spot[0], (0.0, 1.0)) {
        spot = Some([(v * 100.0).round() / 100.0, s.spot[1]]);
    }
    if let Some(v) = f.track(t!("Доли по высоте"), (146.0, 290.0, 18.0, 63.0), 1.0 - s.spot[1], (0.0, 1.0)) {
        spot = Some([s.spot[0], 1.0 - (v * 100.0).round() / 100.0]);
    }
    if let Some(spot) = spot {
        s.spread(spot);
        s.seen = true;
    }
    let painter = f.c.ui.painter().with_clip_rect(pad);
    painter.rect_filled(pad, 0.0, Color32::from_rgb(192, 192, 255));
    if s.seen {
        let at = pad.min + vec2(s.spot[0], s.spot[1]) * pad.size() - vec2(1.0, 1.0);
        let mark = Rect::from_center_size(at, vec2(7.0, 7.0));
        painter.rect(mark, 0.0, Color32::YELLOW, Pen::new(1.0, Color32::from_gray(128)), StrokeKind::Inside);
    }
    match wish {
        Some(Wish::Paste(n)) => {
            let from = if pasted.len() == 1 { n } else { 0 };
            for (place, bone) in s.four[from..].iter_mut().zip(pasted).filter(|(_, b)| **b < bones.len()) {
                place.0 = *bone as i32;
            }
        }
        Some(Wish::Sum) => {
            let own = if two { 2 } else { 4 };
            let total: f32 = s.four[..own].iter().map(|w| w.1).sum();
            if total != 0.0 {
                s.four[..own].iter_mut().for_each(|w| w.1 /= total);
            }
        }
        Some(Wish::Across) => {
            s.four = [s.four[1], s.four[0], s.four[3], s.four[2]];
            s.spot[0] = 1.0 - s.spot[0];
        }
        Some(Wish::Down) => {
            s.four = [s.four[2], s.four[3], s.four[0], s.four[1]];
            s.spot[1] = 1.0 - s.spot[1];
        }
        None => {}
    }
    usize::try_from(s.four[0].0).ok().filter(|b| s.four[0].0 != first && *b < p.bones.len())
}

fn uv_part(f: &mut Form<'_>, s: &mut Weigher) {
    f.label(17.0, 235.0, 50.0, t!("Цель:"));
    let sets = ["UV", "UV1", "UV2", "UV3", "UV4"].map(str::to_owned);
    if let Some(n) = f.combo(t!("Набор UV кисти"), 68.0, 232.0, 90.0, &sets, Some(s.uv)) {
        s.uv = n;
    }
    f.vector(17.0, 259.0, 90.0, t!("Значение UV:"));
    let own = if s.uv == 0 { 2 } else { 4 };
    if let Some(typed) = f.row(t!("Значение UV"), &[19.0, 60.0, 101.0, 142.0][..own], 277.0, 38.0, &s.color[..own], 1.0) {
        typed.put(&mut s.color[..own]);
    }
    if own == 2 {
        f.when(false, |f| {
            for (n, x) in [(2, 101.0), (3, 142.0)] {
                f.num(&t!("Значение UV, {}", n + 1), x, 277.0, 38.0, s.color[n]);
            }
        });
    }
    if let Some(v) = f.track(t!("Прозрачность UV"), (162.0, 299.0, 18.0, 48.0), s.color[3], (0.0, 1.0)) {
        s.color[3] = (v * 10.0).round() / 10.0;
    }
    f.label(17.0, 314.0, 56.0, t!("Цвет:"));
    let mut color = [s.color[0], s.color[1], s.color[2]].map(|v| v.clamp(0.0, 1.0));
    if f.paint(t!("Цвет UV"), 80.0, 307.0, 49.0, 26.0, &mut color) {
        s.color[..3].copy_from_slice(&color);
    }
    f.label(17.0, 354.0, 60.0, t!("Режим:"));
    let modes = [UvBlend::Replace, UvBlend::Add, UvBlend::Multiply, UvBlend::Mix];
    let titles = [t!("Перезапись"), t!("Добавление"), t!("Умножение"), t!("Смешение")].map(str::to_owned);
    let now = modes.iter().position(|m| *m == s.blend);
    if let Some(n) = f.combo(t!("Смешение UV"), 80.0, 351.0, 100.0, &titles, now) {
        s.blend = modes[n];
    }
    if f.check(19.0, 383.0, 100.0, t!("Лимит [0-1]"), s.limit) {
        s.limit ^= true;
    }
}
