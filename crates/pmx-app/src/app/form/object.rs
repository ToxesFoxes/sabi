//! «Параметры объекта»: ручки, числа, нормали и UV выбранного, зеркальная правка и ячейки памяти.

use pmx_doc::ops::uv::{self, UvBounds, UvGrab, UvTransform};
use pmx_doc::pairs::{Lists, Pairs, region};
use pmx_doc::taken::{Pull, Taken};
use pmx_doc::transform::euler_matrix;
use pmx_render::glam::{Quat, Vec2, Vec3};

use super::tool::{self, drop_menu, sub, tool};
use super::*;
use crate::app::bridge::{joined, numbers};
use crate::app::legacy::menu_row;
use crate::settings::OldMode;

/// Что делает ручка, которую тянут. Номер — ось; 3 — плоскость экрана или все оси сразу.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    Move(usize),
    Turn(usize),
    Scale(usize),
    Normal(usize),
    /// Вершины едут вдоль своих нормалей.
    Along,
    UvMove(usize),
    UvScale(usize),
    UvTurn,
}

/// Взятое ручкой в том виде, каким оно было в начале.
enum Grabbed {
    Object(Taken),
    Uv(Vec<UvGrab>, Vec2),
}

/// Ячейка памяти: выбранное в 3D-виде вместе с точками анкеров.
struct Kept {
    taken: guide::Taken,
    points: Points,
}

type Points = std::collections::BTreeSet<(usize, usize)>;

impl Kept {
    fn is_empty(&self) -> bool {
        self.taken.iter().all(Vec::is_empty) && self.points.is_empty()
    }
}

struct Held {
    act: Act,
    grabbed: Grabbed,
    pivot: Vec3,
    /// Оси экрана в начале — вправо и вверх — и сколько на них приходится одному шагу.
    screen: [Vec3; 2],
    reach: Vec2,
}

/// Правка с повторением по другую сторону от X = 0.
struct Mirror {
    pairs: Option<Pairs>,
    /// Закреплённое парное: оно не меняется, что бы ни выбрали.
    fixed: Option<Lists>,
    range: f32,
    /// «Фиксировать» заодно включает и выключает отражение.
    along: bool,
    /// Искать парное по месту перед каждой правкой.
    region: bool,
    warned: bool,
}

/// Что режим правки вершин меняет в показе: каким оно было до него.
struct Shown {
    background: Option<[f32; 3]>,
    mode: OldMode,
    bones: bool,
    points: bool,
    marks: bool,
    faces: bool,
}

/// Что окно помнит между кадрами.
pub(in crate::app) struct Object {
    page: usize,
    /// Шаги: движение, поворот, размер, нормаль, ось нормали, UV — движение, размер, поворот.
    steps: [f32; 8],
    upright: bool,
    across: bool,
    from_centre: bool,
    /// На сколько градусов повернуть нормали; оно же — направление закреплённой оси.
    normal: [f32; 3],
    along: f32,
    fixed_way: bool,
    uv_channel: usize,
    uv_act: usize,
    uv_value: [f32; 2],
    uv_origin: [f32; 2],
    uv_auto: bool,
    bounds: UvBounds,
    mirror: Mirror,
    memory: [Option<Kept>; 5],
    held: Option<Held>,
    serial: u64,
    /// Как всё было показано до режима правки вершин.
    before: Option<Shown>,
}

impl Default for Object {
    fn default() -> Self {
        Self {
            page: 0,
            steps: [0.01, 1.0, 1.0, 1.0, 0.01, 1.0, 1.0, 1.0],
            upright: true,
            across: true,
            from_centre: true,
            normal: [0.0; 3],
            along: 0.0,
            fixed_way: false,
            uv_channel: 0,
            uv_act: 3,
            uv_value: [0.0; 2],
            uv_origin: [0.0; 2],
            uv_auto: true,
            bounds: UvBounds { looped: true, wide: false },
            mirror: Mirror { pairs: None, fixed: None, range: 0.01, along: true, region: false, warned: false },
            memory: Default::default(),
            held: None,
            serial: 0,
            before: None,
        }
    }
}

/// Набор координат в порядке списка «UV, 1-XY, 1-ZW, 2-XY…».
fn channel(kind: usize) -> usize {
    match kind {
        0 => 0,
        n if n % 2 == 1 => n / 2 + 1,
        n => n / 2 + 4,
    }
}

/// Число хотя бы с двумя знаками после точки, как в полях PMX Editor.
fn two(v: f32) -> String {
    if (v * 100.0).round() / 100.0 == v { format!("{v:.2}") } else { number(v) }
}

pub(super) fn one(v: f32) -> String {
    if (v * 10.0).round() / 10.0 == v { format!("{v:.1}") } else { number(v) }
}

pub(super) const RED: Color32 = Color32::RED;
pub(super) const GREEN: Color32 = Color32::from_rgb(0, 128, 0);
pub(super) const BLUE: Color32 = Color32::BLUE;
pub(super) const INKS: [Color32; 3] = [RED, GREEN, BLUE];

/// Поля чисел и кнопка, у которой их меню: правая кнопка копирует и вставляет ряд,
/// с Shift — возвращает обычные числа, с Ctrl — меняет знак или повторяет первое число.
struct Block<'a> {
    button: (f32, f32, f32, &'a str),
    names: &'a [String],
    places: &'a [(f32, f32, f32)],
    usual: f32,
    /// С Ctrl второе число становится первым при любом действии, и оба округляются до сотых.
    twin: bool,
}

impl Form<'_> {
    /// `true`, если нажали кнопку.
    fn block(&mut self, block: &Block<'_>, values: &mut [f32], live: &[bool]) -> bool {
        let (x, y, w, text) = block.button;
        let pressed = self.press(x, y, w, 23.0, text);
        self.tag = self.c.last.take();
        let (right, keys) = (self.tag.as_ref().is_some_and(|t| t.secondary_clicked()), self.c.ui.input(|i| i.modifiers));
        if right && (keys.shift || keys.command) {
            // Меню здесь ни при чём.
            self.tag = None;
        }
        self.numbers(block.names, block.places, values, live);
        if right && keys.shift {
            values.fill(block.usual);
        } else if right && keys.command {
            if block.twin {
                let first = (values[0] * 100.0).round() / 100.0;
                // Поле, в которое писать нельзя, остаётся прежним.
                values.iter_mut().enumerate().filter(|(n, _)| live.get(*n) != Some(&false)).for_each(|(_, v)| *v = first);
            } else if block.usual == 1.0 {
                values.fill(values[0]);
            } else {
                values.iter_mut().for_each(|v| *v = 0.0 - *v);
            }
        }
        pressed
    }

    /// Поля чисел; меню их подписи задаёт `tag`.
    fn numbers(&mut self, names: &[String], places: &[(f32, f32, f32)], values: &mut [f32], live: &[bool]) {
        let cells: Vec<Cell> = (0..values.len())
            .map(|n| Cell { name: names[n].clone(), at: places[n], value: values[n], on: live.get(n) != Some(&false) })
            .collect();
        if let Some(typed) = self.cells(&cells, 1.0, &two) {
            typed.put(values);
        }
    }
}

impl App {
    // ───────────────────────────── зеркало ─────────────────────────────

    /// Парное этому выбору, если правка повторяется с другой стороны.
    fn opposite_lists(&mut self, own: [&[usize]; 4]) -> Option<Lists> {
        if !(self.legacy() && self.dialogs.mirrored) {
            return None;
        }
        let pmx = self.model.as_ref()?.doc.pmx();
        let mirror = &mut self.form.object.mirror;
        if let Some(fixed) = &mirror.fixed {
            // Выбранное едет само: второй раз его двигать нельзя.
            return Some([0, 1, 2, 3].map(|k| fixed[k].iter().copied().filter(|i| !own[k].contains(i)).collect()));
        }
        if mirror.region {
            return Some(region(pmx, own, mirror.range));
        }
        if mirror.pairs.as_ref().is_none_or(|pairs| !pairs.fit(pmx)) {
            mirror.pairs = Some(Pairs::new(pmx, mirror.range));
        }
        mirror.pairs.as_ref().map(|pairs| pairs.opposite(own))
    }

    /// Всё выбранное, чьи кнопки включены, и парное ему.
    pub(in crate::app) fn begin_taken(&mut self) -> Taken {
        let taken = self.old_taken();
        let own = self.old_chosen();
        match (self.opposite_lists(own.each_ref().map(Vec::as_slice)), &self.model) {
            (Some(lists), Some(model)) => taken.with_opposite(model.doc.pmx(), &lists),
            _ => taken,
        }
    }

    /// Открыта другая модель: пары и ячейки были от прежней.
    pub(in crate::app) fn forget_object(&mut self) {
        let object = &mut self.form.object;
        object.mirror.pairs = None;
        object.mirror.fixed = None;
        object.memory = Default::default();
        object.held = None;
        object.normal = [0.0; 3];
        (object.along, object.uv_value, object.uv_channel) = (0.0, [0.0; 2], 0);
        let d = &mut self.dialogs;
        (d.shift, d.turn, d.factors, d.custom) = ([0.0; 3], [0.0; 3], [1.0; 3], [0.0; 3]);
    }

    fn find_pairs(&mut self) {
        let range = self.form.object.mirror.range;
        self.form.object.mirror.pairs = self.document().map(|d| Pairs::new(d.pmx(), range));
    }

    fn ask_mirror_range(&mut self) {
        let range = self.form.object.mirror.range;
        self.enter(t!("Расстояние определения зеркальности"), number(range), move |a, text| {
            let typed = text.trim().replace(',', ".").parse().unwrap_or(0.0);
            if typed == range || !f32::is_finite(typed) {
                return;
            }
            a.form.object.mirror.range = typed.max(0.0);
            let question = t!("Затем зеркальные связи будут построены заново. Продолжить? (Для проверки по региону это не нужно.)");
            a.choose(question, |a, yes| {
                if yes {
                    a.find_pairs();
                }
            });
        });
    }

    fn fix_mirror(&mut self) {
        let on = self.form.object.mirror.fixed.is_none();
        if self.form.object.mirror.along {
            self.dialogs.mirrored = on;
        }
        let own = self.old_chosen();
        let mirror = &mut self.form.object.mirror;
        mirror.fixed = match (&self.model, on) {
            (Some(model), true) => Some(region(model.doc.pmx(), own.each_ref().map(Vec::as_slice), mirror.range)),
            _ => None,
        };
    }

    // ───────────────────────────── ручки ─────────────────────────────

    /// Точки развёртки выбранного и парного и начало отсчёта для них. С `told` найденное
    /// начало попадает и в поля окна, округлённое до сотых.
    fn take_uv(&mut self, told: bool) -> Option<(Vec<UvGrab>, Vec2)> {
        let vertices = std::mem::take(&mut self.old_chosen()[0]);
        let other = self.opposite_lists([&vertices, &[], &[], &[]]);
        let shape = &mut self.form.object;
        let pmx = self.model.as_ref()?.doc.pmx();
        let at = channel(shape.uv_channel);
        // Набора может не быть в модели: править в нём нечего.
        if at > 0 && (at - 1) % 4 >= usize::from(pmx.header.additional_uv_count) {
            return None;
        }
        let own = UvGrab::of_channel(pmx, &vertices, at)?;
        let origin = if shape.uv_auto { own.centre() } else { shape.uv_origin.into() };
        if shape.uv_auto && told {
            shape.uv_origin = origin.to_array().map(|v| (v * 100.0).round() / 100.0);
        }
        let other = other.and_then(|lists| UvGrab::of_channel(pmx, &lists[0], at));
        Some((std::iter::once(own).chain(other).collect(), origin))
    }

    fn take(&mut self, act: Act) -> Option<Held> {
        let (right, up, _) = self.camera.axes();
        let aspect = self.view_rect.width() / self.view_rect.height().max(1.0);
        let lens = self.camera.projection(aspect);
        let reach = Vec2::new(1.0 / lens.x_axis.x, 1.0 / lens.y_axis.y);
        let (grabbed, pivot) = match act {
            Act::UvMove(_) | Act::UvScale(_) | Act::UvTurn => {
                // Движению начало не нужно, и поля оно не трогает.
                let (grabs, origin) = self.take_uv(!matches!(act, Act::UvMove(_)))?;
                (Grabbed::Uv(grabs, origin), Vec3::ZERO)
            }
            _ => {
                let taken = self.begin_taken();
                let middle = taken.middle()?;
                (Grabbed::Object(taken), if self.form.object.from_centre { middle } else { Vec3::ZERO })
            }
        };
        Some(Held { act, grabbed, pivot, screen: [right, up], reach })
    }

    /// Ручку протащили: `pull` — весь путь мыши с учётом Shift и Ctrl.
    fn pulled(&mut self, act: Act, pull: tool::Pull) {
        let path = match pull {
            tool::Pull::Released => {
                self.form.object.held = None;
                if let Some(model) = &mut self.model {
                    model.doc.seal();
                }
                return;
            }
            tool::Pull::Held(path) => path,
        };
        if self.form.object.held.as_ref().is_none_or(|h| h.act != act) {
            if path == egui::Vec2::ZERO {
                return;
            }
            self.form.object.held = self.take(act);
            self.form.object.serial += 1;
        }
        let shape = &self.form.object;
        let (Some(held), Some(model)) = (&shape.held, &mut self.model) else { return };
        // Свой ключ на каждое перетаскивание: оно — один шаг истории.
        let key = 0x0B1E_C700_0000 + shape.serial;
        let (dx, dy) = (path.x * 4.0, path.y * 4.0);
        let grown = |way: f32, step: f32| 10f32.powf(way * step * 0.01);
        match &held.grabbed {
            Grabbed::Object(taken) => {
                let turned = |axis: usize, step: f32, vertical: bool| match axis {
                    3 => {
                        let [right, up] = held.screen;
                        Quat::from_axis_angle(up, (dx * step).to_radians()) * Quat::from_axis_angle(right, (dy * step).to_radians())
                    }
                    n => Quat::from_axis_angle(Vec3::AXES[n], (if vertical { dy } else { dx } * step).to_radians()),
                };
                let (label, pull) = match act {
                    Act::Move(3) => {
                        let [right, up] = held.screen;
                        let shift = right * held.reach.x * dx - up * held.reach.y * dy;
                        ("Переместить выбранное", Pull::Move(shift * shape.steps[0]))
                    }
                    Act::Move(n) => {
                        let way = if n == 1 && shape.upright { -dy } else { dx };
                        ("Переместить выбранное", Pull::Move(Vec3::AXES[n] * way * shape.steps[0]))
                    }
                    Act::Turn(n) => {
                        let turn = turned(n, shape.steps[1], n == 0 && shape.upright);
                        ("Повернуть выбранное", Pull::Rotate { centre: held.pivot, turn })
                    }
                    Act::Scale(n) => {
                        let way = if n == 1 && shape.upright { -dy } else { dx };
                        let grown = grown(way, shape.steps[2]);
                        let factors = if n == 3 { Vec3::splat(grown) } else { Vec3::ONE + Vec3::AXES[n] * (grown - 1.0) };
                        ("Растянуть выбранное", Pull::Scale { centre: held.pivot, factors })
                    }
                    Act::Normal(n) => ("Повернуть нормали", Pull::Normals(turned(n, shape.steps[3], n == 0 && shape.across))),
                    _ => ("Сдвинуть вдоль нормалей", Pull::Along { shift: -dy * shape.steps[4], way: shape.way() }),
                };
                model.doc.pull(label, taken, key, &pull);
            }
            Grabbed::Uv(grabs, pivot) => {
                let axis = |n: usize, [u, v]: [f32; 2], rest: f32| match n {
                    0 => Vec2::new(u, rest),
                    1 => Vec2::new(rest, v),
                    _ => Vec2::new(u, v),
                };
                let (pivot, step) = (*pivot, shape.steps[6]);
                let transform = match act {
                    Act::UvMove(n) => UvTransform::Move(axis(n, [-path.x, -path.y], 0.0) * shape.steps[5] * 0.001),
                    Act::UvScale(3) => UvTransform::Scale { pivot, factors: Vec2::splat(grown(-path.x, step)) },
                    Act::UvScale(n) => UvTransform::Scale { pivot, factors: axis(n, [grown(-path.x, step), grown(path.y, step)], 1.0) },
                    _ => UvTransform::Rotate { pivot, angle: (-path.x * shape.steps[7]).to_radians() },
                };
                let bounds = shape.bounds;
                model.doc.edit_held("Правка UV", Sections::VERTICES, key, |p| {
                    grabs.iter().for_each(|grab| grab.apply_within(p, &transform, bounds));
                });
            }
        }
    }

    /// Правка по набранным числам: один шаг истории.
    fn pull_once(&mut self, label: &'static str, pull: &Pull) {
        let taken = self.begin_taken();
        self.form.object.serial += 1;
        let key = 0x0B1E_C700_0000 + self.form.object.serial;
        if let Some(model) = &mut self.model {
            model.doc.pull(label, &taken, key, pull);
            model.doc.seal();
        }
        self.show_old_handle();
    }

    fn set_uv(&mut self) {
        let Some((grabs, pivot)) = self.take_uv(true) else { return };
        let shape = &self.form.object;
        let (value, at, bounds) = (Vec2::from(shape.uv_value), channel(shape.uv_channel), shape.bounds);
        let transform = match shape.uv_act {
            0 => Some(UvTransform::Move(value)),
            1 => Some(UvTransform::Rotate { pivot, angle: value.x.to_radians() }),
            2 => Some(UvTransform::Scale { pivot, factors: value }),
            _ => None,
        };
        let chosen = std::mem::take(&mut self.old_chosen()[0]);
        let Some(model) = &mut self.model else { return };
        model.doc.edit("Правка UV", Sections::VERTICES, |p| match transform {
            Some(transform) => grabs.iter().for_each(|grab| grab.apply_within(p, &transform, bounds)),
            None => chosen.iter().for_each(|v| uv::set_coords(&mut p.vertices[*v], at, value.into())),
        });
    }

    fn flip_uv(&mut self, factors: Vec2) {
        let Some((grabs, pivot)) = self.take_uv(true) else { return };
        if let Some(model) = &mut self.model {
            model.doc.edit("Отразить UV", Sections::VERTICES, |p| grabs[0].apply(p, &UvTransform::Scale { pivot, factors }));
        }
    }

    /// Чёрный фон, сетка и вершины — и обратно. Остальное в показе не меняется и не возвращается.
    fn vertex_view(&mut self) {
        let before = self.form.object.before.take();
        let on = before.is_none();
        let new = Shown { background: Some([0.0; 3]), mode: OldMode::Wire, bones: false, points: true, marks: true, faces: false };
        let Shown { background, mode, bones, points, marks, faces } = before.unwrap_or(new);
        let d = self.settings.show_mut();
        let was = Shown {
            background: d.background,
            mode: d.old.mode,
            bones: self.show_bones,
            points: d.points,
            marks: d.marks,
            faces: d.old.faces,
        };
        (d.background, d.old.mode, d.points, d.marks, d.old.faces) = (background, mode, points, marks, faces);
        self.show_bones = bones;
        self.form.object.before = on.then_some(was);
    }

    // ───────────────────────────── окно ─────────────────────────────

    pub(in crate::app) fn old_object(&mut self, ctx: &egui::Context) {
        let (mut open, mut wish, mut pulled) = (true, None, None);
        let undo = [self.undo_name().is_some(), self.redo_name().is_some()];
        let shown = self.view_kinds();
        let points = if self.anchors.pick { self.anchors.chosen.clone() } else { Points::new() };
        let mut chosen = None;
        let Some(model) = &mut self.model else { return };
        let (shape, d) = (&mut self.form.object, &mut self.dialogs);
        tool(ctx, t!("Параметры объекта"), vec2(194.0, 327.0), &mut open, |f| {
            object_menu(f, shape, undo, &mut wish);
            let pages = [t!("Опер"), t!("Цифр"), t!("Норм"), "UV"];
            let rect = f.at(7.0, 29.0, 180.0, 184.0);
            f.low_tabs(rect, &pages, &mut shape.page);
            match shape.page {
                0 => grips(f, shape, &mut pulled),
                1 => figures(f, d, &mut wish),
                2 => normals(f, shape, &mut pulled, &mut wish),
                _ => sheet(f, shape, &mut pulled, &mut wish),
            }
            if f.check(11.0, 222.0, 76.0, t!("Отражение"), d.mirrored) {
                d.mirrored ^= true;
            }
            if f.toggle(88.0, 218.0, 95.0, 22.0, t!("Фиксировать"), shape.mirror.fixed.is_some()) {
                wish = Some(Wish::Fix);
            }
            chosen = memory(f, shape, model, &shown, &points);
        });
        self.dialogs.object = open;
        if let Some(points) = chosen {
            self.choose_known_points(points);
        }
        if let Some((act, pull)) = pulled {
            self.pulled(act, pull);
        }
        if let Some(wish) = wish {
            self.object_wish(wish, ctx);
        }
    }

    fn object_wish(&mut self, wish: Wish, ctx: &egui::Context) {
        let origin = |a: &Self| Vec3::from(a.dialogs.custom);
        match wish {
            Wish::Run(title) => {
                self.run_command(title, ctx);
            }
            Wish::View => self.vertex_view(),
            Wish::Fix => self.fix_mirror(),
            Wish::Flip(factors) => self.flip_uv(factors),
            Wish::Pairs => {
                let question = t!("Сброс зеркального изображения между вершинами на форму текущего. Продолжить?");
                self.choose(question, |a, yes| {
                    if yes {
                        a.find_pairs();
                    }
                });
            }
            Wish::Range => self.ask_mirror_range(),
            Wish::Region => {
                let mirror = &mut self.form.object.mirror;
                mirror.region ^= true;
                if mirror.region && !std::mem::replace(&mut mirror.warned, true) {
                    self.warn(
                        t!("Регион зеркальных объектов определяется прямо перед правкой.\nЕсли объектов много, это может занять очень много времени. Будьте внимательны."),
                        |_, _| {},
                    );
                }
            }
            Wish::Move => {
                let delta = Vec3::from(self.dialogs.shift);
                if delta != Vec3::ZERO {
                    self.pull_once("Переместить выбранное", &Pull::Move(delta));
                }
            }
            Wish::Turn => {
                if self.dialogs.turn != [0.0; 3] {
                    let turn = degrees(self.dialogs.turn);
                    self.pull_once("Повернуть выбранное", &Pull::Rotate { centre: origin(self), turn });
                }
            }
            Wish::Scale => {
                let factors = Vec3::from(self.dialogs.factors);
                if factors != Vec3::ONE {
                    self.pull_once("Растянуть выбранное", &Pull::Scale { centre: origin(self), factors });
                }
            }
            Wish::Origin(kind) => {
                let taken = self.old_taken();
                let at = [None, taken.mean(), taken.middle()][kind].unwrap_or(Vec3::ZERO);
                self.dialogs.custom = at.to_array().map(|v| (v * 100.0).round() / 100.0);
            }
            Wish::Normal => {
                if self.form.object.normal != [0.0; 3] {
                    self.pull_once("Повернуть нормали", &Pull::Normals(degrees(self.form.object.normal)));
                }
            }
            Wish::Along => {
                let shape = &self.form.object;
                if shape.along != 0.0 {
                    let pull = Pull::Along { shift: shape.along, way: shape.way() };
                    self.pull_once("Сдвинуть вдоль нормалей", &pull);
                }
            }
            Wish::Uv => self.set_uv(),
        }
    }
}

impl App {
    /// Вопрос плагина о «Параметрах объекта»; `new` меняет ответ или задаёт правку.
    pub(in crate::app) fn object_words(&mut self, what: &str, new: Option<&str>, ctx: &egui::Context) -> Option<String> {
        let (what, n) = what.split_once(':').unwrap_or((what, ""));
        if what == "memory" {
            return self.cell_words(n.parse().ok()?, new);
        }
        let given = numbers::<f32>(new.unwrap_or_default());
        if given.iter().any(|v| !v.is_finite()) {
            return None;
        }
        let (shape, d) = (&mut self.form.object, &mut self.dialogs);
        let place: &mut [f32] = match what {
            "step" => std::slice::from_mut(shape.steps[..5].get_mut(n.parse::<usize>().ok()?)?),
            "shift" => &mut d.shift,
            "turn" => &mut d.turn,
            "factors" => &mut d.factors,
            "origin" => &mut d.custom,
            "normal" => &mut shape.normal,
            "along" => std::slice::from_mut(&mut shape.along),
            "upright" | "across" | "centre" | "mirror" => {
                let flag = match what {
                    "upright" => &mut shape.upright,
                    "across" => &mut shape.across,
                    "centre" => &mut shape.from_centre,
                    _ => &mut d.mirrored,
                };
                if let Some(on) = given.first() {
                    *flag = *on != 0.0;
                }
                return Some(u8::from(*flag).to_string());
            }
            "do" => {
                self.object_deed(n, &given, ctx)?;
                return Some(String::new());
            }
            _ => return None,
        };
        if given.len() == place.len() {
            place.copy_from_slice(&given);
        }
        Some(joined(place.iter()))
    }

    /// Кнопка окна, а с числами — та же правка сразу на них, не трогая полей.
    fn object_deed(&mut self, deed: &str, given: &[f32], ctx: &egui::Context) -> Option<()> {
        let centre = Vec3::from(self.dialogs.custom);
        let press = match deed {
            "move" => Wish::Move,
            "turn" => Wish::Turn,
            "scale" => Wish::Scale,
            "normal" => Wish::Normal,
            "along" => Wish::Along,
            _ => return None,
        };
        if given.is_empty() {
            self.object_wish(press, ctx);
            return Some(());
        }
        let (label, pull) = match (deed, given) {
            ("move", [x, y, z]) => ("Переместить выбранное", Pull::Move(Vec3::new(*x, *y, *z))),
            ("turn", [x, y, z]) => ("Повернуть выбранное", Pull::Rotate { centre, turn: degrees([*x, *y, *z]) }),
            ("scale", [x, y, z]) => ("Растянуть выбранное", Pull::Scale { centre, factors: Vec3::new(*x, *y, *z) }),
            ("normal", [x, y, z]) => ("Повернуть нормали", Pull::Normals(degrees([*x, *y, *z]))),
            // Закреплённую ось такая просьба не спрашивает.
            ("along", [shift]) => ("Сдвинуть вдоль нормалей", Pull::Along { shift: *shift, way: None }),
            _ => return None,
        };
        self.pull_once(label, &pull);
        Some(())
    }

    /// Вершины ячейки памяти; список их заменяет, `-` очищает ячейку.
    fn cell_words(&mut self, n: usize, new: Option<&str>) -> Option<String> {
        let cell = self.form.object.memory.get_mut(n)?;
        match new {
            None => {}
            Some("-") => *cell = None,
            Some(list) => {
                let own = cell.get_or_insert_with(|| Kept { taken: Default::default(), points: Points::new() });
                own.taken[0] = numbers(list);
            }
        }
        Some(cell.as_ref().map(|own| joined(&own.taken[0])).unwrap_or_default())
    }
}

fn degrees(turn: [f32; 3]) -> Quat {
    Quat::from_mat3(&euler_matrix(turn.map(f32::to_radians)))
}

impl Object {
    fn way(&self) -> Option<Vec3> {
        self.fixed_way.then(|| Vec3::from(self.normal).normalize_or_zero())
    }
}

/// Что сделать, когда окно нарисовано.
enum Wish {
    Run(&'static str),
    View,
    Fix,
    Flip(Vec2),
    Pairs,
    Range,
    Region,
    Move,
    Turn,
    Scale,
    /// 0 — начало координат, 1 — среднее, 2 — середина объёма.
    Origin(usize),
    Normal,
    Along,
    Uv,
}

fn object_menu(f: &mut Form<'_>, shape: &mut Object, undo: [bool; 2], wish: &mut Option<Wish>) {
    f.own_keys(undo, |title| *wish = Some(Wish::Run(title)));
    if f.own_key(egui::Key::E) {
        *wish = Some(Wish::View);
    }
    let mut ask = |ui: &mut Ui, text: &'static str, keys: &str, on: Option<bool>, live: bool, made: Wish| {
        if menu_row(ui, text, keys, on, live).clicked() {
            *wish = Some(made);
            ui.close();
        }
    };
    f.menus(194.0, |ui| {
        drop_menu(ui, "Правка|E", |ui| {
            ask(ui, "Отменить|U", "Ctrl+Z", None, undo[0], Wish::Run("Отменить"));
            ask(ui, "Вернуть|R", "Ctrl+Y", None, undo[1], Wish::Run("Повторить"));
            ui.separator();
            sub(ui, "UV|T", |ui| {
                if menu_row(ui, "UV значение в цикле|L", "", Some(shape.bounds.looped), true).clicked() {
                    shape.bounds.looped ^= true;
                }
                if menu_row(ui, "Расширение диапазона UV (-1.0 ～ +1.0)|X", "", Some(shape.bounds.wide), true).clicked()
                {
                    shape.bounds.wide ^= true;
                }
                ui.separator();
                sub(ui, "Отразить|R", |ui| {
                    ask(ui, "UV|R", "", None, true, Wish::Flip(Vec2::NEG_ONE));
                    ui.separator();
                    ask(ui, "U|U", "", None, true, Wish::Flip(Vec2::new(-1.0, 1.0)));
                    ask(ui, "V|V", "", None, true, Wish::Flip(Vec2::new(1.0, -1.0)));
                });
                ui.separator();
                if menu_row(ui, "Автовычисление точки отсчёта|A", "", Some(shape.uv_auto), true).clicked() {
                    shape.uv_auto ^= true;
                }
            });
            ui.separator();
            sub(ui, "Зеркальное отображение|M", |ui| {
                ask(ui, "Сброс|I", "", None, true, Wish::Pairs);
                ask(ui, "Диапазон…|D", "", None, true, Wish::Range);
                ui.separator();
                let mirror = &mut shape.mirror;
                if menu_row(ui, "Фиксировать зеркальное изображение|A", "", Some(mirror.along), true).clicked()
                {
                    mirror.along ^= true;
                }
                ask(ui, "Проверять регион|R", "", Some(mirror.region), true, Wish::Region);
            });
            ui.separator();
            ask(ui, "Режим редактирования вершин|V", "Ctrl+E", Some(shape.before.is_some()), true, Wish::View);
        });
    });
}

type Pulled = Option<(Act, tool::Pull)>;

/// Столбец ручек, которые идут без просветов: подпись, цвет, действие.
fn column(f: &mut Form<'_>, x: f32, title: &str, grips: &[(&str, Color32, Act)], pulled: &mut Pulled) {
    for (n, (text, ink, act)) in grips.iter().enumerate() {
        let name = t!("Тянуть: {} {}", title, *text);
        let ink = tool::Ink { text: *ink, held: *ink, bold: true };
        if let Some(pull) = f.pull(&name, (x, 63.0 + 24.0 * n as f32), text, ink) {
            *pulled = Some((*act, pull));
        }
    }
}

fn head(f: &mut Form<'_>, x: f32, title: &str, name: &str, held: Color32, act: Act, pulled: &mut Pulled) {
    let ink = tool::Ink { text: Color32::BLACK, held, bold: false };
    if let Some(pull) = f.pull(name, (x, 33.0), title, ink) {
        *pulled = Some((act, pull));
    }
}

fn step(f: &mut Form<'_>, name: &str, x: f32, y: f32, value: &mut f32) {
    // Мелкий шаг PMX Editor пишет с двумя знаками, остальные — с одним.
    let text = if *value == 0.01 { two(*value) } else { one(*value) };
    if let Some(v) = f.num_as(name, x, y, 50.0, text) {
        *value = v;
    }
}

fn colored_check(f: &mut Form<'_>, x: f32, y: f32, w: f32, text: &str, ink: Color32, on: &mut bool) {
    let before = std::mem::replace(&mut f.c.ink, ink);
    if f.check(x, y, w, text, *on) {
        *on ^= true;
    }
    f.c.ink = before;
}

fn grips(f: &mut Form<'_>, shape: &mut Object, pulled: &mut Pulled) {
    let (violet, pale, sky) = (Color32::from_rgb(238, 130, 238), Color32::from_rgb(152, 251, 152), Color32::from_rgb(135, 206, 250));
    let turn = |n: usize| (["X", "Y", "Z"][n], INKS[n], Act::Turn(n));
    let own = |act: fn(usize) -> Act| [0, 1, 2].map(|n: usize| (["X", "Y", "Z"][n], INKS[n], act(n)));
    for (x, title, held, whole, rows) in [
        (15.0, t!("Движ"), violet, Act::Move(3), own(Act::Move)),
        // Вращают прежде всего вокруг Y, поэтому она первая.
        (71.0, t!("Вращ"), pale, Act::Turn(3), [turn(1), turn(0), turn(2)]),
        (127.0, t!("Разм"), sky, Act::Scale(3), own(Act::Scale)),
    ] {
        head(f, x, title, &t!("Тянуть: {}", title), held, whole, pulled);
        column(f, x, title, &rows, pulled);
    }
    for (n, (x, title)) in [(15.0, t!("Движ")), (71.0, t!("Вращ")), (127.0, t!("Разм"))].into_iter().enumerate() {
        step(f, &t!("Шаг: {}", title), x, 148.0, &mut shape.steps[n]);
    }
    colored_check(f, 15.0, 173.0, 60.0, t!("Ось Y"), GREEN, &mut shape.upright);
    if f.check(81.0, 173.0, 96.0, t!("Начало"), shape.from_centre) {
        shape.from_centre ^= true;
    }
}

fn figures(f: &mut Form<'_>, d: &mut super::super::dialogs::Dialogs, wish: &mut Option<Wish>) {
    for (x, title, name, values, usual, made) in [
        (15.0, t!("Движ"), t!("Сдвиг"), &mut d.shift, 0.0, Wish::Move),
        (71.0, t!("Вращ"), t!("Поворот"), &mut d.turn, 0.0, Wish::Turn),
        (127.0, t!("Разм"), t!("Растяжение"), &mut d.factors, 1.0, Wish::Scale),
    ] {
        let names = ["X", "Y", "Z"].map(|axis| format!("{name} {axis}"));
        let places = [62.0, 87.0, 112.0].map(|y| (x, y, 50.0));
        // Кнопка размера в PMX Editor на точку левее и на две шире соседних.
        let button = if matches!(made, Wish::Scale) { (126.0, 33.0, 52.0, title) } else { (x, 33.0, 50.0, title) };
        if f.block(&Block { button, names: &names, places: &places, usual, twin: false }, values, &[]) {
            *wish = Some(made);
        }
    }
    let names = ["X", "Y", "Z"].map(|axis| format!("{} {axis}", t!("Отсчёт")));
    let places = [27.0, 77.0, 127.0].map(|x| (x, 166.0, 50.0));
    f.vector(15.0, 151.0, 53.0, t!("Отсчёт"));
    f.numbers(&names, &places, &mut d.custom, &[]);
    for (n, (x, title)) in [(71.0, t!("Т0")), (107.0, t!("Т1")), (143.0, t!("Т2"))].into_iter().enumerate() {
        if f.press(x, 140.0, 36.0, 23.0, title) {
            *wish = Some(Wish::Origin(n));
        }
    }
}

fn normals(f: &mut Form<'_>, shape: &mut Object, pulled: &mut Pulled, wish: &mut Option<Wish>) {
    let yellow_green = Color32::from_rgb(154, 205, 50);
    head(f, 15.0, t!("Норм"), t!("Тянуть: нормаль"), Color32::YELLOW, Act::Normal(3), pulled);
    column(f, 15.0, t!("нормаль"), &[0, 1, 2].map(|n| (["X", "Y", "Z"][n], INKS[n], Act::Normal(n))), pulled);
    head(f, 127.0, t!("Ось Н"), t!("Тянуть: вдоль нормалей"), yellow_green, Act::Along, pulled);
    let names = ["X", "Y", "Z"].map(|axis| t!("Поворот нормали {}", axis));
    let places = [63.0, 88.0, 113.0].map(|y| (69.0, y, 50.0));
    if f.block(
        &Block { button: (69.0, 34.0, 50.0, t!("Норм")), names: &names, places: &places, usual: 0.0, twin: false },
        &mut shape.normal,
        &[],
    ) {
        *wish = Some(Wish::Normal);
    }
    step(f, t!("Шаг вдоль нормалей"), 127.0, 62.0, &mut shape.steps[4]);
    let names = [t!("Сдвиг вдоль нормалей").to_owned()];
    let block =
        Block { button: (127.0, 89.0, 50.0, t!("Ось Н")), names: &names, places: &[(129.0, 114.0, 50.0)], usual: 0.0, twin: false };
    if f.block(&block, std::slice::from_mut(&mut shape.along), &[]) {
        *wish = Some(Wish::Along);
    }
    if f.check(73.0, 137.0, 106.0, t!("Фиксировать"), shape.fixed_way) {
        shape.fixed_way ^= true;
    }
    step(f, t!("Шаг нормалей"), 15.0, 148.0, &mut shape.steps[3]);
    f.name_in(71.0, 156.0, 106.0, t!("※Ось нормали"), BLUE);
    f.name_in(77.0, 168.0, 101.0, t!("Перемещение оси"), BLUE);
    f.name_in(77.0, 180.0, 101.0, t!("к нормали"), BLUE);
    colored_check(f, 15.0, 173.0, 60.0, t!("Ось X"), RED, &mut shape.across);
}

fn sheet(f: &mut Form<'_>, shape: &mut Object, pulled: &mut Pulled, wish: &mut Option<Wish>) {
    let (aqua, steel, turquoise) = (Color32::from_rgb(127, 255, 212), Color32::from_rgb(70, 130, 180), Color32::from_rgb(0, 206, 209));
    for (x, title, held, act, step_at) in
        [(15.0, t!("Движ"), aqua, Act::UvMove as fn(usize) -> Act, 5), (71.0, t!("Разм"), turquoise, Act::UvScale, 6)]
    {
        let title_uv = t!("UV {}", title);
        head(f, x, title, &t!("Тянуть: {}", title_uv), held, act(3), pulled);
        column(f, x, &title_uv, &[("U", BLUE, act(0)), ("V", GREEN, act(1))], pulled);
        step(f, &t!("Шаг UV: {}", title), x, 115.0, &mut shape.steps[step_at]);
    }
    f.dy += 107.0;
    head(f, 15.0, t!("Вращ"), t!("Тянуть: UV вращение"), steel, Act::UvTurn, pulled);
    f.dy -= 107.0;
    step(f, t!("Шаг UV: поворот"), 15.0, 168.0, &mut shape.steps[7]);
    let acts = [t!("Движ"), t!("Вращ"), t!("Разм"), t!("Другое")].map(str::to_owned);
    if let Some(n) = f.combo(t!("Действие с UV"), 127.0, 37.0, 55.0, &acts, Some(shape.uv_act)) {
        shape.uv_act = n;
        shape.uv_value = [if n == 2 { 1.0 } else { 0.0 }; 2];
    }
    let names = ["U", "V"].map(|axis| t!("Значение {}", axis));
    let usual = if shape.uv_act == 2 { 1.0 } else { 0.0 };
    let places = [(127.0, 90.0, 53.0), (127.0, 112.0, 53.0)];
    let block = Block { button: (127.0, 63.0, 53.0, t!("Прим")), names: &names, places: &places, usual, twin: true };
    if f.block(&block, &mut shape.uv_value, &[true, shape.uv_act != 1]) {
        *wish = Some(Wish::Uv);
    }
    f.label(65.0, 146.0, 36.0, t!("Цель"));
    let kinds = ["UV", "1-XY", "1-ZW", "2-XY", "2-ZW", "3-XY", "3-ZW", "4-XY", "4-ZW"].map(str::to_owned);
    if let Some(n) = f.combo(t!("Набор UV"), 102.0, 140.0, 80.0, &kinds, Some(shape.uv_channel)) {
        shape.uv_channel = n;
    }
    f.vector(65.0, 173.0, 36.0, t!("Начал"));
    let names = ["U", "V"].map(|axis| t!("Начало {}", axis));
    let places = [(102.0, 169.0, 38.0), (142.0, 169.0, 38.0)];
    f.numbers(&names, &places, &mut shape.uv_origin, &[!shape.uv_auto; 2]);
}

/// `shown` — виды, чьи кнопки нажаты, `points` — выбранные точки анкеров. Возвращает точки, которые надо выбрать.
fn memory(f: &mut Form<'_>, shape: &mut Object, model: &mut OpenModel, shown: &[Tab], points: &Points) -> Option<Points> {
    let mut chosen = None;
    f.group(11.0, 248.0, 162.0, 72.0, t!("Ячейки памяти"));
    f.label(22.0, 269.0, 28.0, t!("Зап."));
    f.label(22.0, 294.0, 28.0, t!("Чт."));
    for n in 0..5 {
        let (x, sign) = (51.0 + 22.0 * n as f32, (n + 1).to_string());
        let place = f.at(x, 266.0, 20.0, 20.0);
        let button = f.c.button(place, "", false, true);
        button.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, t!("Запомнить в ячейку {}", n + 1)));
        // Номер пустой ячейки серый, но нажать её можно.
        let ink = if shape.memory[n].is_some() { Color32::BLACK } else { Color32::from_gray(109) };
        f.c.ui.painter().text(place.center(), Align2::CENTER_CENTER, &sign, font(11.5), ink);
        if button.clicked() {
            let now = Kept { taken: guide::collect(model, shown), points: points.clone() };
            // Пустое запоминается только с Ctrl: так ячейку очищают.
            if !now.is_empty() {
                shape.memory[n] = Some(now);
            } else if f.c.ui.input(|i| i.modifiers.command) {
                shape.memory[n] = None;
            }
        }
        let place = f.at(x, 291.0, 20.0, 20.0);
        let some = shape.memory[n].is_some();
        let button = f.c.button(place, &sign, false, some);
        button.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, some, t!("Выбрать из ячейки {}", n + 1)));
        if let (true, Some(set)) = (button.clicked(), &shape.memory[n]) {
            let modifiers = f.c.ui.input(|i| i.modifiers);
            let mode = match (modifiers.shift, modifiers.command) {
                (true, _) => SelectMode::Add,
                (_, true) => SelectMode::Remove,
                _ => SelectMode::Replace,
            };
            let mut taken = guide::joined(&guide::collect(model, shown), set.taken.clone(), mode);
            guide::trim(&mut taken, model.doc.pmx());
            guide::choose(model, taken.map(Some));
            chosen = Some(match mode {
                SelectMode::Replace => set.points.clone(),
                SelectMode::Add => points | &set.points,
                SelectMode::Remove => points - &set.points,
            });
        }
    }
    chosen
}
