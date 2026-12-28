//! «Параметры объекта», «Расширенное редактирование» и «Создание примитивов» прежнего вида.

use pmx_doc::ops::uv::{self, UvGrab, UvTransform};
use pmx_doc::primitive::Figure;
use pmx_doc::transform::{Grab, Transform, euler_matrix};
use pmx_render::Shading;
use pmx_render::glam::{EulerRot, Mat3, Quat, Vec2, Vec3};

use super::tool::{Pull, tool};
use super::*;
use crate::app::classic::BoneType;
use crate::app::select::Build;
use crate::sets::SelectionSet;
use crate::settings::Display;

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
enum Taken {
    Object(Grab, Option<Grab>),
    /// Номер вершины, место, нормаль.
    Vertices(Vec<(usize, [f32; 3], [f32; 3])>),
    Uv(UvGrab, Vec2),
}

struct Held {
    act: Act,
    taken: Taken,
    pivot: Vec3,
    /// Оси экрана в начале: вправо, вверх, к зрителю.
    screen: Mat3,
}

/// Что окна помнят между кадрами.
pub(in crate::app) struct Shape {
    page: usize,
    /// Шаги: движение, поворот, размер, нормаль, ось нормали, UV — движение, размер, поворот.
    steps: [f32; 8],
    upright: bool,
    across: bool,
    from_centre: bool,
    normal: [f32; 3],
    along: f32,
    /// Направления, вдоль которых двигают, взяты один раз и больше не меняются.
    fixed_normals: Option<Vec<(usize, [f32; 3])>>,
    uv_channel: usize,
    uv_act: usize,
    uv_value: [f32; 2],
    uv_origin: [f32; 2],
    uv_auto: bool,
    /// Парные вершины, найденные раньше: они остаются парными, даже если стороны разошлись.
    pairs: Option<Vec<usize>>,
    memory: [Option<SelectionSet>; 5],
    held: Option<Held>,
    serial: u64,
    /// Как всё было показано до режима правки вершин.
    before: Option<(Display, Shading, bool)>,
    // Расширенное редактирование.
    extra_page: usize,
    pub bone_type: usize,
    pub body: [usize; 3],
    pub body_size: [f32; 3],
    /// Плоскость, в которой ставят фигуру: XY, XZ, YZ.
    plane: usize,
    letters: bool,
}

impl Default for Shape {
    fn default() -> Self {
        Self {
            page: 0,
            steps: [0.01, 1.0, 1.0, 1.0, 0.01, 1.0, 1.0, 1.0],
            upright: true,
            across: true,
            from_centre: true,
            normal: [0.0; 3],
            along: 0.0,
            fixed_normals: None,
            uv_channel: 0,
            uv_act: 3,
            uv_value: [0.0; 2],
            uv_origin: [0.0; 2],
            uv_auto: true,
            pairs: None,
            memory: Default::default(),
            held: None,
            serial: 0,
            before: None,
            extra_page: 0,
            bone_type: 0,
            body: [0; 3],
            body_size: [0.0; 3],
            plane: 0,
            letters: false,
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

const BONE_TYPES: [BoneType; 5] = [BoneType::Turns, BoneType::Moves, BoneType::Ik, BoneType::Twist, BoneType::Hidden];

impl App {
    fn screen_axes(&self) -> Mat3 {
        Mat3::from_mat4(self.camera.view()).transpose()
    }

    fn uv_pivot(&self, grab: &UvGrab) -> Vec2 {
        if self.form.shape.uv_auto { grab.centre() } else { self.form.shape.uv_origin.into() }
    }

    /// Взять выбранное для ручки `act`.
    fn take(&mut self, act: Act) -> Option<Held> {
        let (tab, screen) = (self.view_tab(), self.screen_axes());
        let shape = &self.form.shape;
        let model = self.model.as_ref()?;
        let p = model.doc.pmx();
        let (taken, pivot) = match act {
            Act::Move(_) | Act::Turn(_) | Act::Scale(_) => {
                let grab = self.gizmo.grab(tab, model)?;
                let pivot = if shape.from_centre || matches!(act, Act::Move(_)) { grab.pivot() } else { Vec3::ZERO };
                let other = self.dialogs.mirrored.then(|| self.mirror_grab()).flatten();
                (Taken::Object(grab, other), pivot)
            }
            Act::Normal(_) | Act::Along => {
                let fixed = shape.fixed_normals.as_ref().filter(|_| act == Act::Along);
                let taken: Vec<_> = match fixed {
                    Some(fixed) => fixed.iter().filter_map(|(v, n)| Some((*v, p.vertices.get(*v)?.position, *n))).collect(),
                    None => model.selected_vertices().iter().map(|v| (*v, p.vertices[*v].position, p.vertices[*v].normal)).collect(),
                };
                if taken.is_empty() {
                    return None;
                }
                (Taken::Vertices(taken), Vec3::ZERO)
            }
            Act::UvMove(_) | Act::UvScale(_) | Act::UvTurn => {
                let grab = UvGrab::of_channel(p, &model.selected_vertices(), channel(shape.uv_channel))?;
                let pivot = self.uv_pivot(&grab);
                (Taken::Uv(grab, pivot), Vec3::ZERO)
            }
        };
        Some(Held { act, taken, pivot, screen })
    }

    /// Парное выбранному с другой стороны модели.
    fn mirror_grab(&self) -> Option<Grab> {
        let model = self.model.as_ref()?;
        match &self.form.shape.pairs {
            Some(pairs) if matches!(self.view_tab(), Tab::Vertices | Tab::Faces) => {
                let own = model.selected_vertices();
                let pairs: Vec<usize> = pairs.iter().copied().filter(|v| !own.contains(v)).collect();
                Grab::vertices(model.doc.pmx(), &pairs)
            }
            _ => self.opposite(),
        }
    }

    /// Ручку протащили на `delta` точек экрана.
    fn pulled(&mut self, act: Act, pull: Pull) {
        let delta = match pull {
            Pull::Released => {
                self.form.shape.held = None;
                if let Some(model) = &mut self.model {
                    model.doc.seal();
                }
                return;
            }
            Pull::Held(delta) => delta,
        };
        if self.form.shape.held.as_ref().is_none_or(|h| h.act != act) {
            if delta == egui::Vec2::ZERO {
                return;
            }
            self.form.shape.held = self.take(act);
            self.form.shape.serial += 1;
        }
        let shape = &self.form.shape;
        let (Some(held), Some(model)) = (&shape.held, &mut self.model) else { return };
        let (dx, dy) = (delta.x, -delta.y);
        // Две оси, у которых привычнее вести мышь вверх, а не вбок.
        let along = |axis: usize| match axis {
            0 if shape.across && matches!(act, Act::Turn(_) | Act::Normal(_)) => -dy,
            1 if shape.upright && matches!(act, Act::Move(_) | Act::Scale(_)) => dy,
            _ => dx,
        };
        let turned = |axis: usize, step: f32| match axis {
            3 => {
                let [x, y, _] = [held.screen.x_axis, held.screen.y_axis, held.screen.z_axis];
                Quat::from_axis_angle(y, (-dx * step).to_radians()) * Quat::from_axis_angle(x, (-dy * step).to_radians())
            }
            n => Quat::from_axis_angle(Vec3::AXES[n], (along(n) * step).to_radians()),
        };
        let grown = |v: f32, step: f32| 1.005f32.powf(v * step);
        // Свой ключ на каждое перетаскивание: оно — один шаг истории.
        let key = 0x0B1E_C700_0000 + shape.serial;
        match &held.taken {
            Taken::Object(grab, other) => {
                let transform = match act {
                    Act::Move(3) => Transform::Move((held.screen.x_axis * dx + held.screen.y_axis * dy) * shape.steps[0]),
                    Act::Move(n) => Transform::Move(Vec3::AXES[n] * along(n) * shape.steps[0]),
                    Act::Turn(n) => Transform::Rotate { pivot: held.pivot, rotation: turned(n, shape.steps[1]) },
                    Act::Scale(n) => {
                        let factors = match n {
                            3 => Vec3::splat(grown(dx, shape.steps[2])),
                            n => Vec3::ONE + Vec3::AXES[n] * (grown(along(n), shape.steps[2]) - 1.0),
                        };
                        Transform::Scale { pivot: held.pivot, basis: Mat3::IDENTITY, factors }
                    }
                    _ => return,
                };
                model.doc.edit_held(grab.label(&transform), grab.sections(), key, |p| {
                    grab.apply(p, &transform);
                    if let Some(other) = other {
                        other.apply(p, &super::super::dialogs::reflected(&transform));
                    }
                });
            }
            Taken::Vertices(taken) => match act {
                Act::Normal(n) => {
                    let turn = turned(n, shape.steps[3]);
                    model.doc.edit_held("Повернуть нормали", Sections::VERTICES, key, |p| {
                        for (v, _, normal) in taken {
                            p.vertices[*v].normal = (turn * Vec3::from(*normal)).normalize_or_zero().into();
                        }
                    });
                }
                _ => {
                    let shift = dy * shape.steps[4];
                    model.doc.edit_held("Сдвинуть вдоль нормалей", Sections::VERTICES, key, |p| push(p, taken, shift));
                }
            },
            Taken::Uv(grab, pivot) => {
                let axis = |n: usize, [u, v]: [f32; 2], rest: f32| match n {
                    0 => Vec2::new(u, rest),
                    1 => Vec2::new(rest, v),
                    _ => Vec2::new(u, v),
                };
                let transform = match act {
                    Act::UvMove(n) => UvTransform::Move(axis(n, [dx, delta.y], 0.0) * shape.steps[5] * 0.002),
                    Act::UvScale(3) => UvTransform::Scale { pivot: *pivot, factors: Vec2::splat(grown(dx, shape.steps[6])) },
                    Act::UvScale(n) => {
                        let grown = grown(dx, shape.steps[6]);
                        UvTransform::Scale { pivot: *pivot, factors: axis(n, [grown; 2], 1.0) }
                    }
                    _ => UvTransform::Rotate { pivot: *pivot, angle: (dx * shape.steps[7]).to_radians() },
                };
                model.doc.edit_held("Правка UV", Sections::VERTICES, key, |p| grab.apply(p, &transform));
            }
        }
    }

    pub(in crate::app) fn old_object(&mut self, ctx: &egui::Context) {
        let (mut open, mut wish, mut transform, mut pulled) = (true, None, None, None);
        let centre = self.selection_centre();
        let undo = [self.undo_name().is_some(), self.redo_name().is_some()];
        let (mut uv_flip, mut uv_set, mut vertex_view) = (None, false, false);
        let chosen = self.selected_vertices();
        let Some(model) = &mut self.model else { return };
        let (shape, d) = (&mut self.form.shape, &mut self.dialogs);
        tool(ctx, t!("Параметры объекта"), vec2(194.0, 327.0), &mut open, |f| {
            f.menus(194.0, |ui| {
                ui.menu_button(t!("Правка"), |ui| {
                    for (title, on) in ["Отменить", "Повторить"].into_iter().zip(undo) {
                        if ui.add_enabled(on, egui::Button::new(crate::i18n::tr(title))).clicked() {
                            wish = Some(title);
                        }
                    }
                    ui.separator();
                    ui.menu_button("UV", |ui| {
                        for (title, across) in [(t!("Отразить по U"), true), (t!("Отразить по V"), false)] {
                            if ui.add_enabled(!chosen.is_empty(), egui::Button::new(title)).clicked() {
                                uv_flip = Some(across);
                            }
                        }
                        ui.checkbox(&mut shape.uv_auto, t!("Начало — середина выбранного"));
                    });
                    ui.separator();
                    let mut on = shape.before.is_some();
                    vertex_view = ui.checkbox(&mut on, t!("Режим правки вершин")).clicked();
                });
            });
            let rect = f.at(7.0, 26.0, 180.0, 187.0);
            f.tabs(rect, &[t!("Опер"), t!("Цифр"), t!("Норм"), "UV"], &mut shape.page);
            f.when(centre.is_some(), |f| match shape.page {
                0 => {
                    for (column, title, act) in
                        [(0, t!("Движ"), Act::Move as fn(usize) -> Act), (1, t!("Вращ"), Act::Turn), (2, t!("Разм"), Act::Scale)]
                    {
                        let x = 15.0 + 56.0 * column as f32;
                        for (axis, text, y) in [(3, title, 53.0), (0, "X", 81.0), (1, "Y", 105.0), (2, "Z", 129.0)] {
                            let name = t!("Тянуть: {} {}", title, if axis == 3 { "" } else { text });
                            pulled = pulled.take().or(f.pull(name.trim(), x, y, text).map(|p| (act(axis), p)));
                        }
                        if let Some(v) = f.num(&t!("Шаг: {}", title), x, 158.0, 50.0, shape.steps[column]) {
                            shape.steps[column] = v;
                        }
                    }
                    if f.check(15.0, 183.0, 62.0, t!("Ось Y"), shape.upright) {
                        shape.upright ^= true;
                    }
                    if f.check(81.0, 183.0, 104.0, t!("От середины"), shape.from_centre) {
                        shape.from_centre ^= true;
                    }
                }
                1 => {
                    for (column, title, name, values, usual) in [
                        (0, t!("Движ"), t!("Сдвиг"), &mut d.shift, 0.0),
                        (1, t!("Вращ"), t!("Поворот"), &mut d.turn, 0.0),
                        (2, t!("Разм"), t!("Растяжение"), &mut d.factors, 1.0),
                    ] {
                        let x = 15.0 + 56.0 * column as f32;
                        if f.press(x, 54.0, 50.0, 23.0, title) && values.iter().any(|v| *v != usual) {
                            let pivot = Vec3::from(d.custom);
                            transform = Some(match column {
                                0 => Transform::Move((*values).into()),
                                1 => Transform::Rotate { pivot, rotation: Quat::from_mat3(&euler_matrix(values.map(f32::to_radians))) },
                                _ => Transform::Scale { pivot, basis: Mat3::IDENTITY, factors: (*values).into() },
                            });
                        }
                        for (n, axis) in ["X", "Y", "Z"].into_iter().enumerate() {
                            if let Some(v) = f.num(&format!("{name} {axis}"), x, 82.0 + 25.0 * n as f32, 50.0, values[n]) {
                                values[n] = v;
                            }
                        }
                    }
                    f.label(15.0, 166.0, 54.0, t!("Отсчёт"));
                    for (x, title, hint, at) in [
                        (71.0, t!("Т0"), t!("Отсчёт от нуля"), Some(Vec3::ZERO)),
                        (107.0, t!("Т1"), t!("Отсчёт от середины выбранного"), centre),
                        (143.0, t!("Т2"), t!("Отсчёт от середины габаритов"), middle(model, &chosen).or(centre)),
                    ] {
                        let rect = f.at(x, 157.0, 36.0, 23.0);
                        let response = f.c.button(rect, title, false, f.on).on_hover_text(hint);
                        if let (true, Some(at)) = (response.clicked(), at) {
                            d.custom = at.into();
                        }
                    }
                    if let Some(typed) = f.row(t!("Отсчёт"), &[21.0, 74.0, 127.0], 184.0, 50.0, &d.custom, 1.0) {
                        typed.put(&mut d.custom);
                    }
                }
                2 => {
                    pulled = f.pull(t!("Тянуть: нормаль"), 15.0, 53.0, t!("Норм")).map(|p| (Act::Normal(3), p));
                    for (n, axis) in ["X", "Y", "Z"].into_iter().enumerate() {
                        let y = 81.0 + 24.0 * n as f32;
                        let held = f.pull(&t!("Тянуть: нормаль {}", axis), 15.0, y, axis);
                        pulled = pulled.take().or(held.map(|p| (Act::Normal(n), p)));
                        if let Some(v) = f.num(&t!("Новая нормаль {}", axis), 69.0, y + 1.0, 50.0, shape.normal[n]) {
                            shape.normal[n] = v;
                        }
                    }
                    if f.press(69.0, 53.0, 50.0, 23.0, t!("Норм")) {
                        let normal = Vec3::from(shape.normal).normalize_or_zero();
                        if normal != Vec3::ZERO {
                            model.doc.edit("Задать нормаль", Sections::VERTICES, |p| {
                                chosen.iter().for_each(|v| p.vertices[*v].normal = normal.into());
                            });
                        }
                    }
                    let held = f.pull(t!("Тянуть: вдоль нормалей"), 127.0, 53.0, t!("Ось Н"));
                    pulled = pulled.take().or(held.map(|p| (Act::Along, p)));
                    if let Some(v) = f.num(t!("Шаг вдоль нормалей"), 127.0, 82.0, 50.0, shape.steps[4]) {
                        shape.steps[4] = v;
                    }
                    if f.press(127.0, 106.0, 50.0, 23.0, t!("Сдвиг Н")) && shape.along != 0.0 {
                        let p = model.doc.pmx();
                        let taken: Vec<_> = chosen.iter().map(|v| (*v, p.vertices[*v].position, p.vertices[*v].normal)).collect();
                        model
                            .doc
                            .edit("Сдвинуть вдоль нормалей", Sections::VERTICES, |p| push(p, &taken, shape.along));
                    }
                    if let Some(v) = f.num(t!("Сдвиг вдоль нормалей"), 127.0, 132.0, 50.0, shape.along) {
                        shape.along = v;
                    }
                    if f.check(76.0, 158.0, 108.0, t!("Фиксировать"), shape.fixed_normals.is_some()) {
                        let p = model.doc.pmx();
                        shape.fixed_normals = match shape.fixed_normals {
                            Some(_) => None,
                            None => Some(chosen.iter().map(|v| (*v, p.vertices[*v].normal)).collect()),
                        };
                    }
                    if let Some(v) = f.num(t!("Шаг нормалей"), 15.0, 158.0, 50.0, shape.steps[3]) {
                        shape.steps[3] = v;
                    }
                    if f.check(15.0, 183.0, 160.0, t!("Ось X — вверх и вниз"), shape.across) {
                        shape.across ^= true;
                    }
                }
                _ => {
                    for (x, title, act, step) in
                        [(15.0, t!("Движ"), Act::UvMove as fn(usize) -> Act, 5), (71.0, t!("Разм"), Act::UvScale, 6)]
                    {
                        for (axis, text, y) in [(3, title, 53.0), (0, "U", 81.0), (1, "V", 105.0)] {
                            let name = t!("Тянуть: UV {} {}", title, if axis == 3 { "" } else { text });
                            pulled = pulled.take().or(f.pull(name.trim(), x, y, text).map(|p| (act(axis), p)));
                        }
                        if let Some(v) = f.num(&t!("Шаг UV: {}", title), x, 131.0, 50.0, shape.steps[step]) {
                            shape.steps[step] = v;
                        }
                    }
                    let held = f.pull(t!("Тянуть: UV вращение"), 15.0, 155.0, t!("Вращ"));
                    pulled = pulled.take().or(held.map(|p| (Act::UvTurn, p)));
                    if let Some(v) = f.num(t!("Шаг UV: поворот"), 15.0, 182.0, 50.0, shape.steps[7]) {
                        shape.steps[7] = v;
                    }
                    let acts = [t!("Движ"), t!("Вращ"), t!("Разм"), t!("Задать")].map(str::to_owned);
                    if let Some(n) = f.combo(t!("Действие с UV"), 126.0, 54.0, 57.0, &acts, Some(shape.uv_act)) {
                        shape.uv_act = n;
                        shape.uv_value = [if n == 2 { 1.0 } else { 0.0 }; 2];
                    }
                    uv_set = f.press(127.0, 80.0, 53.0, 23.0, t!("Прим"));
                    for (n, (axis, y)) in [("U", 107.0), ("V", 130.0)].into_iter().enumerate() {
                        f.when(n == 0 || shape.uv_act != 1, |f| {
                            if let Some(v) = f.num(&t!("Значение {}", axis), 127.0, y, 53.0, shape.uv_value[n]) {
                                shape.uv_value[n] = v;
                            }
                        });
                    }
                    f.label(69.0, 160.0, 32.0, t!("Цель"));
                    let count = usize::from(model.doc.pmx().header.additional_uv_count).min(4);
                    let kinds = ["UV", "1-XY", "1-ZW", "2-XY", "2-ZW", "3-XY", "3-ZW", "4-XY", "4-ZW"].map(str::to_owned);
                    let kinds = &kinds[..=count * 2];
                    shape.uv_channel = shape.uv_channel.min(count * 2);
                    if let Some(n) = f.combo(t!("Набор UV"), 102.0, 156.0, 80.0, kinds, Some(shape.uv_channel)) {
                        shape.uv_channel = n;
                    }
                    f.label(66.0, 186.0, 36.0, t!("Начал"));
                    f.when(!shape.uv_auto, |f| {
                        for (n, (axis, x)) in [("U", 102.0), ("V", 143.0)].into_iter().enumerate() {
                            if let Some(v) = f.num(&t!("Начало {}", axis), x, 182.0, 39.0, shape.uv_origin[n]) {
                                shape.uv_origin[n] = v;
                            }
                        }
                    });
                }
            });
            if f.check(11.0, 221.0, 90.0, t!("Отражение"), d.mirrored) {
                d.mirrored ^= true;
            }
            f.when(d.mirrored, |f| {
                if f.toggle(102.0, 218.0, 84.0, 22.0, t!("Закрепить"), shape.pairs.is_some()) {
                    shape.pairs = match shape.pairs {
                        Some(_) => None,
                        None => Some(super::super::dialogs::mirrored_vertices(model.doc.pmx(), &chosen, 0.005)),
                    };
                }
            });
            f.group(11.0, 248.0, 172.0, 72.0, t!("Ячейки памяти"));
            f.label(17.0, 270.0, 34.0, t!("Зап."));
            f.label(17.0, 295.0, 34.0, t!("Чт."));
            for n in 0..5 {
                let (x, sign) = (51.0 + 22.0 * n as f32, (n + 1).to_string());
                let place = f.at(x, 266.0, 20.0, 20.0);
                let button = f.c.button(place, &sign, shape.memory[n].is_some(), true);
                button.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, t!("Запомнить в ячейку {}", n + 1)));
                if button.clicked() {
                    let set = SelectionSet::take(model, sign.clone());
                    let held = f.c.ui.input(|i| i.modifiers.command);
                    // Пустое запоминается только с Ctrl: так ячейку очищают.
                    if set.count() > 0 {
                        shape.memory[n] = Some(set);
                    } else if held {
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
                    set.apply(model, mode);
                }
            }
        });
        let at = channel(shape.uv_channel);
        if let Some(across) = uv_flip {
            model.doc.edit("Отразить UV", Sections::VERTICES, |p| uv::flip(p, &chosen, at, across));
        }
        self.dialogs.object = open;
        if uv_set {
            self.set_uv(&chosen, at);
        }
        if vertex_view {
            self.vertex_view();
        }
        if let Some((act, pull)) = pulled {
            self.pulled(act, pull);
        }
        if let Some(transform) = transform {
            let mirrored = self.dialogs.mirrored;
            self.transform_selected(&transform, mirrored);
        }
        if let Some(title) = wish {
            self.run_command(title, ctx);
        }
    }

    fn set_uv(&mut self, chosen: &[usize], at: usize) {
        let shape = &self.form.shape;
        let value = Vec2::from(shape.uv_value);
        let Some(grab) = self.document().and_then(|d| UvGrab::of_channel(d.pmx(), chosen, at)) else { return };
        let pivot = self.uv_pivot(&grab);
        let transform = match shape.uv_act {
            0 => Some(UvTransform::Move(value)),
            1 => Some(UvTransform::Rotate { pivot, angle: value.x.to_radians() }),
            2 => Some(UvTransform::Scale { pivot, factors: value }),
            _ => None,
        };
        let Some(model) = &mut self.model else { return };
        model.doc.edit("Правка UV", Sections::VERTICES, |p| match transform {
            Some(transform) => grab.apply(p, &transform),
            None => chosen.iter().for_each(|v| uv::set_coords(&mut p.vertices[*v], at, value.into())),
        });
    }

    /// Чёрный фон, сетка и вершины — и обратно.
    fn vertex_view(&mut self) {
        match self.form.shape.before.take() {
            Some((display, shading, bones)) => (*self.settings.show_mut(), self.shading, self.show_bones) = (display, shading, bones),
            None => {
                let d = self.settings.show_mut();
                self.form.shape.before = Some((*d, self.shading, self.show_bones));
                (d.background, d.wire, d.wire_only, d.wire_color) = (Some([0.0; 3]), true, true, [0.8; 3]);
                (d.points, d.marks) = (true, true);
                self.show_bones = false;
            }
        }
    }

    pub(in crate::app) fn old_build(&mut self, ctx: &egui::Context) {
        let (mut open, mut wish) = (true, None);
        let undo = [self.undo_name().is_some(), self.redo_name().is_some()];
        let before = self.view.build;
        let Some(model) = &mut self.model else { return };
        let (view, shape) = (&mut self.view, &mut self.form.shape);
        let (mut knife, mut start) = (false, false);
        let facing = &mut self.vertex_tools.facing_only;
        tool(ctx, t!("Расширенное редактирование"), vec2(262.0, 428.0), &mut open, |f| {
            f.menus(262.0, |ui| {
                ui.menu_button(t!("Правка"), |ui| {
                    for (title, on) in ["Отменить", "Повторить"].into_iter().zip(undo) {
                        if ui.add_enabled(on, egui::Button::new(crate::i18n::tr(title))).clicked() {
                            wish = Some(title);
                        }
                    }
                });
            });
            f.group(6.0, 29.0, 251.0, 53.0, t!("Резать"));
            knife = f.toggle(18.0, 47.0, 65.0, 24.0, t!("Нож"), self.knife.on);
            if f.check(95.0, 51.0, 158.0, t!("Только лицевая сторона"), *facing) {
                *facing ^= true;
            }
            f.group(6.0, 88.0, 251.0, 257.0, t!("Добавление и применение"));
            start = f.toggle(18.0, 106.0, 65.0, 24.0, t!("Пуск"), view.build.is_some());
            let hint = match (view.build, view.corners.len()) {
                (None, _) => "-".to_owned(),
                (Some(Build::Faces | Build::OnlyFaces), n) => t!("Вершин: {} из 3", n),
                (Some(_), _) => t!("Щёлкайте в 3D-виде").to_owned(),
            };
            f.label(92.0, 112.0, 160.0, &hint);
            let page = shape.extra_page;
            let rect = f.at(12.0, 134.0, 240.0, 208.0);
            f.tabs(rect, &[t!("Верш-Пол"), t!("Кость"), t!("Физ-Прив")], &mut shape.extra_page);
            if page != shape.extra_page {
                (view.wanted, view.build) = ([Build::Faces, Build::Bones, Build::BodyChain][shape.extra_page], None);
            }
            let radio = |f: &mut Form<'_>, x: f32, y: f32, w: f32, title: &str, what: Build, view: &mut crate::app::select::ViewTools| {
                if f.radio(x, y, w, title, view.wanted == what) {
                    view.wanted = what;
                    view.build = view.build.and(Some(what));
                    view.corners.clear();
                }
            };
            let reset = f.at(190.0, 163.0, 53.0, 23.0);
            if f.c.button(reset, t!("Сброс"), false, !view.corners.is_empty()).clicked() {
                view.corners.clear();
            }
            match shape.extra_page {
                0 => {
                    radio(f, 24.0, 166.0, 164.0, t!("Вершины и полигоны"), Build::Faces, view);
                    radio(f, 24.0, 190.0, 100.0, t!("Вершины"), Build::Vertices, view);
                    radio(f, 24.0, 214.0, 66.0, t!("Полиг."), Build::OnlyFaces, view);
                    if f.check(92.0, 213.0, 110.0, t!("Непрерывно"), view.strip) {
                        view.strip ^= true;
                    }
                    if f.check(128.0, 189.0, 120.0, t!("К вершинам"), view.snap) {
                        view.snap ^= true;
                    }
                    f.label(20.0, 245.0, 90.0, t!("Материалы:"));
                    if f.press(166.0, 235.0, 78.0, 22.0, t!("Создать")) {
                        let count = model.doc.pmx().materials.len();
                        model.doc.edit("Добавить материал", Sections::MATERIALS, |p| {
                            p.materials.push(pmx::Material { name: t!("материал{}", count), ..pmx::Material::default() });
                        });
                        model.reconcile();
                        model.selection.material.set(Some(count));
                    }
                    let names = numbered(model.doc.pmx().materials.iter().map(|m| m.name.as_str()));
                    let text = |i: usize| names[i].clone();
                    let main = model.selection.material.primary();
                    let chosen = |i: usize| main == Some(i);
                    let rows = Rows {
                        count: names.len(),
                        text: &text,
                        chosen: &chosen,
                        main,
                        reveal: false,
                        marked: None,
                        checks: None,
                        colors: None,
                        many: false,
                    };
                    let rect = f.at(22.0, 260.0, 220.0, 76.0);
                    if let Some((i, _)) = f.c.list(t!("Материал новых граней"), rect, &rows, None) {
                        model.selection.material.set(Some(i));
                    }
                }
                1 => {
                    radio(f, 24.0, 166.0, 160.0, t!("Серия костей"), Build::Bones, view);
                    radio(f, 24.0, 190.0, 160.0, t!("Кость"), Build::Bone, view);
                    radio(f, 24.0, 238.0, 76.0, t!("Тип:"), Build::BoneType, view);
                    let types = [t!("Вращение"), t!("Вращение и движение"), "IK", t!("Кручение"), t!("Скрытая")].map(str::to_owned);
                    if let Some(n) = f.combo(t!("Тип кости"), 101.0, 236.0, 134.0, &types, Some(shape.bone_type)) {
                        shape.bone_type = n;
                    }
                    f.label(22.0, 262.0, 72.0, t!("Кость:"));
                    let main = model.selection.bone.primary();
                    f.name(96.0, 262.0, 149.0, or_dash(main.and_then(|b| model.doc.pmx().bones.get(b)).map(|b| b.name.as_str())));
                    let names: Vec<String> = view
                        .corners
                        .iter()
                        .filter(|_| view.build == Some(Build::Bones))
                        .filter_map(|b| model.doc.pmx().bones.get(*b).map(|bone| format!("{b} : {}", bone.name)))
                        .collect();
                    let text = |i: usize| names[i].clone();
                    let rows = Rows {
                        count: names.len(),
                        text: &text,
                        chosen: &|_| false,
                        main: None,
                        reveal: false,
                        marked: None,
                        checks: None,
                        colors: None,
                        many: false,
                    };
                    let rect = f.at(22.0, 278.0, 171.0, 58.0);
                    f.c.list(t!("Построенные кости"), rect, &rows, None);
                }
                _ => {
                    radio(f, 24.0, 166.0, 162.0, t!("Цепочка каркас-привязка"), Build::BodyChain, view);
                    radio(f, 24.0, 190.0, 104.0, t!("Каркас"), Build::Body, view);
                    f.label(20.0, 213.0, 110.0, t!("Размер каркаса"));
                    for (n, x) in [132.0, 170.0, 208.0].into_iter().enumerate() {
                        let name = t!("Размер каркаса {}", ["X", "Y", "Z"][n]);
                        if let Some(v) = f.num(&name, x, 210.0, 35.0, shape.body_size[n]) {
                            shape.body_size[n] = v.max(0.0);
                        }
                    }
                    let modes = [t!("Статич."), t!("Динамич."), t!("Оба типа")].map(str::to_owned);
                    let kinds = [t!("Сфера"), t!("Куб"), t!("Капсула")].map(str::to_owned);
                    let groups: Vec<String> = (1..=16).map(|g| g.to_string()).collect();
                    for (n, title, what, items) in [
                        (0, t!("Тип каркаса"), Build::BodyMode, &modes[..]),
                        (1, t!("Форма каркаса"), Build::BodyShape, &kinds),
                        (2, t!("Группа каркаса"), Build::BodyGroup, &groups),
                    ] {
                        let y = 238.0 + 24.0 * n as f32;
                        radio(f, 24.0, y, 108.0, title, what, view);
                        if let Some(i) = f.combo(&t!("Новое: {}", title), 133.0, y - 2.0, 104.0, items, Some(shape.body[n])) {
                            shape.body[n] = i;
                        }
                    }
                    radio(f, 24.0, 314.0, 84.0, t!("Привязки"), Build::Joint, view);
                    radio(f, 109.0, 314.0, 138.0, t!("Связать каркасы"), Build::Link, view);
                }
            }
            f.group(6.0, 351.0, 251.0, 74.0, t!("Центр вращения камеры"));
            f.label(15.0, 384.0, 60.0, t!("Центр:"));
            let target: [f32; 3] = self.camera.target.into();
            if let Some(typed) = f.row(t!("Центр камеры"), &[81.0, 135.0, 189.0], 381.0, 48.0, &target, 1.0) {
                let mut at = target;
                typed.put(&mut at);
                self.camera.target = at.into();
            }
        });
        if start {
            view.build = if view.build.is_some() { None } else { Some(view.wanted) };
        }
        self.dialogs.build = open;
        if knife {
            self.toggle_knife();
            self.view.build = None;
        }
        if !open {
            self.view.build = None;
        }
        if self.view.build != before {
            self.view.corners.clear();
            if self.view.build.is_some() {
                self.knife.on = false;
            }
            // То, по чему щёлкают, должно быть видно.
            match self.view.build {
                Some(Build::Faces | Build::Vertices | Build::OnlyFaces) => self.show_kind(Tab::Vertices),
                Some(Build::BodyMode | Build::BodyShape | Build::BodyGroup | Build::Link) => self.show_kind(Tab::Bodies),
                Some(_) => self.show_kind(Tab::Bones),
                None => {}
            }
        }
        if let Some(title) = wish {
            self.run_command(title, ctx);
        }
    }

    /// Щелчок по кости или телу, пока включено «Расширенное редактирование».
    pub(in crate::app) fn build_on(&mut self, build: Build, view: &PickView, at: Vec2) {
        let bodies = matches!(build, Build::BodyMode | Build::BodyShape | Build::BodyGroup | Build::Link);
        let (kind, list) = if bodies { (Tab::Bodies, List::Bodies) } else { (Tab::Bones, List::Bones) };
        if !self.pick_object(kind, view, at, false) {
            return;
        }
        let Some(target) = self.model.as_ref().and_then(|m| m.selection.get(list).primary()) else { return };
        let previous = self.view.corners.last().copied();
        let (body, size) = (self.form.shape.body, self.form.shape.body_size);
        if build == Build::BoneType {
            return self.set_bone_type(BONE_TYPES[self.form.shape.bone_type]);
        }
        let Some(model) = &mut self.model else { return };
        use pmx_doc::ops::classic::{base_bodies, base_joints};
        let sections = Sections::BODIES | Sections::JOINTS | Sections::FRAMES;
        match build {
            Build::Body | Build::BodyChain => {
                let made = model.doc.edit("Построить тело", sections, |p| {
                    let mode = if build == Build::BodyChain { pmx::BodyMode::Dynamic } else { pmx::BodyMode::Static };
                    let made = base_bodies(p, &[target], mode).first().copied()?;
                    if build == Build::Body && size.iter().any(|v| *v > 0.0) {
                        p.rigid_bodies[made].size = size;
                    }
                    if let Some(previous) = previous.filter(|b| build == Build::BodyChain && *b < made) {
                        let joint = base_joints(p, &[target]).first().copied()?;
                        (p.joints[joint].body_a, p.joints[joint].body_b) = (previous as i32, made as i32);
                    }
                    Some(made)
                });
                self.view.corners = made.into_iter().collect();
            }
            Build::Joint => {
                model.doc.edit("Построить соединение", sections, |p| base_joints(p, &[target]));
            }
            Build::Link => match previous.filter(|b| *b != target) {
                Some(previous) => {
                    model.doc.edit("Связать тела", sections, |p| {
                        let (Some(a), Some(b)) = (p.rigid_bodies.get(previous), p.rigid_bodies.get(target)) else { return };
                        let limit = 10f32.to_radians();
                        let joint = pmx::Joint {
                            name: b.name.clone(),
                            name_en: b.name_en.clone(),
                            body_a: previous as i32,
                            body_b: target as i32,
                            position: ((Vec3::from(a.position) + Vec3::from(b.position)) * 0.5).into(),
                            angular_lower: [-limit; 3],
                            angular_upper: [limit; 3],
                            ..pmx::Joint::default()
                        };
                        p.joints.push(joint);
                    });
                    self.view.corners.clear();
                }
                None => self.view.corners = vec![target],
            },
            _ => {
                model.doc.edit("Изменить тело", Sections::BODIES, |p| {
                    let target = &mut p.rigid_bodies[target];
                    match build {
                        Build::BodyMode => {
                            target.mode = [pmx::BodyMode::Static, pmx::BodyMode::Dynamic, pmx::BodyMode::DynamicWithBone][body[0]];
                        }
                        Build::BodyShape => {
                            target.shape = [pmx::BodyShape::Sphere, pmx::BodyShape::Box, pmx::BodyShape::Capsule][body[1]];
                        }
                        _ => target.group = body[2] as u8,
                    }
                });
            }
        }
        model.reconcile();
    }

    pub(in crate::app) fn old_figure(&mut self, ctx: &egui::Context) {
        let (mut open, mut create) = (true, false);
        let Some(model) = &mut self.model else {
            self.windows.figure = false;
            return;
        };
        let (tools, shape, d) = (&mut self.figures, &mut self.form.shape, &mut self.dialogs);
        tool(ctx, t!("Создание примитивов"), vec2(493.0, 248.0), &mut open, |f| {
            create = f.press(173.0, 7.0, 72.0, 25.0, t!("Создать"));
            for (x, y, w, title, flag) in [
                (12.0, 9.0, 160.0, t!("В выбранный материал"), &mut tools.into_selected),
                (12.0, 28.0, 77.0, t!("Кость"), &mut tools.bone),
                (90.0, 28.0, 80.0, t!("Каркас"), &mut tools.body),
            ] {
                if f.check(x, y, w, title, *flag) {
                    *flag ^= true;
                }
            }
            f.label(250.0, 16.0, 54.0, t!("Позиция:"));
            if let Some(typed) = f.row(t!("Место фигуры"), &[304.0, 360.0, 416.0], 13.0, 50.0, &tools.position, 1.0) {
                typed.put(&mut tools.position);
                d.place = tools.position;
            }
            f.label(12.0, 52.0, 40.0, t!("Имя:"));
            if let Some(name) = f.line(t!("Имя фигуры"), 52.0, 48.0, 110.0, &tools.name) {
                tools.name = name;
            }
            let names = numbered(model.doc.pmx().materials.iter().map(|m| m.name.as_str()));
            let text = |i: usize| names[i].clone();
            let main = model.selection.material.primary();
            let chosen = |i: usize| main == Some(i);
            let rows = Rows {
                count: names.len(),
                text: &text,
                chosen: &chosen,
                main,
                reveal: false,
                marked: None,
                checks: None,
                colors: None,
                many: false,
            };
            let rect = f.at(12.0, 73.0, 150.0, 160.0);
            if let Some((i, _)) = f.c.list(t!("Материал фигуры"), rect, &rows, None) {
                model.selection.material.set(Some(i));
            }
            let usual = [
                Figure::Plane { width: 10.0, height: 10.0, columns: 10, rows: 10 },
                Figure::Cube { size: [10.0; 3] },
                Figure::Sphere { radius: 5.0, slices: 12, stacks: 8 },
                Figure::Cylinder { bottom: 5.0, top: 5.0, height: 10.0, slices: 12, stacks: 8 },
                Figure::Torus { inner: 1.0, outer: 5.0, sides: 8, rings: 12 },
                Figure::Rope { length: 10.0, segments: 5 },
            ];
            let same = |a: &Figure, b: &Figure| std::mem::discriminant(a) == std::mem::discriminant(b);
            let mut page = if shape.letters { 6 } else { usual.iter().position(|f| same(f, &tools.figure)).unwrap_or(0) };
            let before = page;
            let rect = f.at(174.0, 43.0, 307.0, 193.0);
            let titles = [t!("Плоскость"), t!("Куб"), t!("Сфера"), t!("Цилиндр"), t!("Тор"), t!("Верёвка"), t!("Текст")];
            f.tabs(rect, &titles, &mut page);
            if page != before {
                shape.letters = page == 6;
                if let Some(figure) = usual.into_iter().nth(page) {
                    tools.figure = figure;
                }
                tools.soft = page == 5;
            }
            if shape.letters {
                if f.press(195.0, 85.0, 56.0, 23.0, t!("Шрифт")) {
                    d.choose_font();
                }
                let font = d.font.as_deref().map_or_else(|| "-".to_owned(), file_name);
                f.name(260.0, 90.0, 210.0, &font);
                if let Some(letters) = f.line(t!("Буквы"), 195.0, 114.0, 256.0, &d.letters) {
                    d.letters = letters;
                }
                for (y, title, value) in [(151.0, t!("Высота:"), &mut d.height), (179.0, t!("Толщина:"), &mut d.depth)] {
                    f.label(183.0, y + 3.0, 78.0, title);
                    if let Some(v) = f.num(&t!("Текст, {}", title), 264.0, y, 86.0, *value) {
                        *value = v.max(0.0);
                    }
                }
                return;
            }
            let mut y = 86.0;
            let mut field = |f: &mut Form<'_>, title: &str, value: f32| {
                f.label(183.0, y + 3.0, 80.0, title);
                let typed = f.num(&t!("Фигура, {}", title), 264.0, y, 86.0, value);
                y += 27.0;
                typed.map(|v| v.max(0.0))
            };
            let mut sizes: Vec<(&str, &mut f32)> = Vec::new();
            let mut counts: Vec<(&str, &mut usize)> = Vec::new();
            match &mut tools.figure {
                Figure::Plane { width, height, columns, rows } => {
                    sizes.extend([(t!("Ширина:"), width), (t!("Высота:"), height)]);
                    counts.extend([(t!("Делений u:"), columns), (t!("Делений v:"), rows)]);
                }
                Figure::Cube { size: [x, y, z] } => sizes.extend([(t!("Ширина:"), x), (t!("Высота:"), y), (t!("Глубина:"), z)]),
                Figure::Sphere { radius, slices, stacks } => {
                    sizes.push((t!("Радиус:"), radius));
                    counts.extend([(t!("Делений ↔:"), slices), (t!("Делений ↕:"), stacks)]);
                }
                Figure::Cylinder { bottom, top, height, slices, stacks } => {
                    sizes.extend([(t!("Снизу:"), bottom), (t!("Сверху:"), top), (t!("Высота:"), height)]);
                    counts.extend([(t!("Делений ↔:"), slices), (t!("Делений ↕:"), stacks)]);
                }
                Figure::Torus { inner, outer, sides, rings } => {
                    sizes.extend([(t!("Толщина:"), inner), (t!("Радиус:"), outer)]);
                    counts.extend([(t!("Делений ↔:"), sides), (t!("Делений ↕:"), rings)]);
                }
                Figure::Rope { length, segments } => {
                    sizes.push((t!("Длина:"), length));
                    counts.push((t!("Делений:"), segments));
                }
            }
            for (title, value) in sizes {
                *value = field(f, title, *value).unwrap_or(*value);
            }
            for (title, value) in counts {
                *value = field(f, title, *value as f32).map_or(*value, |v| (v.round() as usize).clamp(1, 512));
            }
            match page {
                0 => {
                    f.group(366.0, 82.0, 100.0, 92.0, t!("Направление"));
                    for (n, title) in ["X - Y", "X - Z", "Y - Z"].into_iter().enumerate() {
                        if f.radio(380.0, 102.0 + 22.0 * n as f32, 80.0, title, shape.plane == n) {
                            shape.plane = n;
                        }
                    }
                }
                5 if f.check(183.0, 150.0, 280.0, t!("Добавить мягкое тело"), tools.soft) => tools.soft ^= true,
                _ => {}
            }
        });
        let (letters, plane) = (shape.letters, shape.plane);
        self.windows.figure = open;
        if create && letters {
            if let Some(font) = self.dialogs.usual_font() {
                self.create_text(&font);
            }
        } else if create {
            let quarter = std::f32::consts::FRAC_PI_2;
            let turn = match (&self.figures.figure, plane) {
                (Figure::Plane { .. }, 1) => Quat::from_euler(EulerRot::XYZ, quarter, 0.0, 0.0),
                (Figure::Plane { .. }, 2) => Quat::from_euler(EulerRot::XYZ, 0.0, quarter, 0.0),
                _ => Quat::IDENTITY,
            };
            self.create_figure(turn);
        }
    }
}

/// Сдвинуть вершины вдоль запомненных нормалей.
fn push(p: &mut Pmx, taken: &[(usize, [f32; 3], [f32; 3])], shift: f32) {
    for (v, at, normal) in taken {
        p.vertices[*v].position = (Vec3::from(*at) + Vec3::from(*normal) * shift).into();
    }
}

/// Середина габаритов выбранных вершин.
fn middle(model: &OpenModel, chosen: &[usize]) -> Option<Vec3> {
    let p = model.doc.pmx();
    let mut all = chosen.iter().map(|v| Vec3::from(p.vertices[*v].position));
    let first = all.next()?;
    let (low, high) = all.fold((first, first), |(low, high), v| (low.min(v), high.max(v)));
    Some((low + high) * 0.5)
}
