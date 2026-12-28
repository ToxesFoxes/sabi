//! Ручка 3D-окна прежнего вида: стрелки, кольца и кубики сразу, одиннадцать
//! действий и общий захват вершин, костей, тел и соединений. Здесь её форма,
//! попадание мышью и перевод движения мыши в правку; мышь — в `old_view`.

use pmx_doc::taken::{Pull, Taken};
use pmx_render::Camera;
use pmx_render::glam::{Mat3, Quat, Vec2, Vec3};
use pmx_render::pick::PickView;

use super::*;

/// Действия ручки в порядке её меню.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum HandleMode {
    #[default]
    AllMove,
    AllRotate,
    AllScale,
    Move,
    Rotate,
    RotateCentre,
    Scale,
    ScaleCentre,
    Elastic,
    ElasticA,
    ElasticB,
}

use HandleMode as M;

impl HandleMode {
    pub(crate) const ALL: [(HandleMode, &'static str); 11] = [
        (M::AllMove, "Комплексное - Перемещение|1"),
        (M::AllRotate, "Комплексное - Вращение|2"),
        (M::AllScale, "Комплексное - Размер|3"),
        (M::Move, "Перемещение|M"),
        (M::Rotate, "Вращение|R"),
        (M::RotateCentre, "Вращение - Центр|Q"),
        (M::Scale, "Размер|S"),
        (M::ScaleCentre, "Размер - Центр|W"),
        (M::Elastic, "Упругое перемещение|P"),
        (M::ElasticA, "Упругое перемещение А|A"),
        (M::ElasticB, "Упругое перемещение Б|B"),
    ];

    /// Есть ли у ручки стрелки, кольца и кубики.
    fn parts(self) -> [bool; 3] {
        match self {
            M::AllMove | M::AllRotate | M::AllScale => [true; 3],
            M::Move => [true, false, false],
            M::Rotate => [false, true, false],
            M::RotateCentre => [true, true, false],
            M::Scale => [false, false, true],
            M::ScaleCentre | M::Elastic | M::ElasticA | M::ElasticB => [true, false, true],
        }
    }

    /// Что делает середина ручки.
    fn centre(self) -> Deed {
        match self {
            M::AllMove | M::Move => Deed::Move,
            M::AllRotate | M::Rotate | M::RotateCentre => Deed::Rotate,
            M::AllScale | M::Scale | M::ScaleCentre => Deed::Scale,
            M::Elastic | M::ElasticA | M::ElasticB => Deed::Elastic,
        }
    }

    fn deed(self, part: Part) -> Deed {
        match (self, part) {
            (_, Part::Centre) => self.centre(),
            (M::RotateCentre | M::ScaleCentre, Part::Move(_)) => Deed::Origin,
            (M::Elastic | M::ElasticA | M::ElasticB, Part::Scale(_)) => Deed::Origin,
            (M::Elastic | M::ElasticA | M::ElasticB, _) => Deed::Elastic,
            (_, Part::Move(_)) => Deed::Move,
            (_, Part::Rotate(_)) => Deed::Rotate,
            (_, Part::Scale(_)) => Deed::Scale,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Deed {
    Move,
    Rotate,
    Scale,
    Elastic,
    /// Двигается только сама ручка.
    Origin,
}

/// Часть ручки; число — ось.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Part {
    Move(usize),
    Rotate(usize),
    Scale(usize),
    Centre,
}

/// Захваченная часть ручки.
pub(crate) struct Held {
    part: Part,
    start: Vec3,
    /// Направления экрана в момент захвата.
    right: Vec3,
    up: Vec3,
    unit: f32,
    /// На сколько ушла мышь: сдвиг в точках окна и поворот с учётом Shift и Ctrl.
    moved: Vec2,
    turned: Vec2,
    turn: Quat,
    taken: Taken,
    key: u64,
    pub changed: bool,
}

impl Held {
    /// Мышь прячется и стоит на месте, пока вращают и растягивают.
    pub(crate) fn hides(&self, mode: HandleMode) -> bool {
        matches!(mode.deed(self.part), Deed::Rotate | Deed::Scale)
    }
}

pub(crate) struct OldHandle {
    pub mode: HandleMode,
    /// Где стоит ручка, если она видна.
    pub at: Option<Vec3>,
    pub hovered: Option<(Part, Vec3)>,
    pub held: Option<Held>,
    pub size: f32,
    /// Не показывать ручку, пока её тянут.
    pub shy: bool,
    /// Ручка держит кость позы: стоит по её осям, а растягивать не умеет.
    pub grip: Option<Grip>,
    serial: u64,
}

/// Какой должна быть ручка кости.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Grip {
    pub turn: Quat,
    /// Кость можно двигать: есть стрелки.
    pub moves: bool,
    pub centre: bool,
}

/// Что ручка просит сделать с костью.
#[derive(Clone, Copy, Debug)]
pub(crate) enum BonePull {
    /// Сдвинуть вдоль оси: весь путь с начала протяжки.
    Slide(Vec3),
    /// Привести в точку.
    Carry(Vec3),
    /// Повернуть вокруг своей оси ещё на столько градусов.
    Turn(usize, f32),
}

impl Default for OldHandle {
    fn default() -> Self {
        Self { mode: M::default(), at: None, hovered: None, held: None, size: 1.0, shy: false, grip: None, serial: 0 }
    }
}

const ARROW: (f32, f32, f32) = (12.0, 15.0, 1.2);
const RING: (f32, f32) = (10.0, 0.5);
const BOX: (f32, f32) = (5.0, 0.5);

/// Оси ручки: X, Y и −Z — к зрителю.
const AXES: [Vec3; 3] = [Vec3::X, Vec3::Y, Vec3::NEG_Z];

/// Направление оси и два поперечных.
fn frame(axis: usize) -> Mat3 {
    match axis {
        0 => Mat3::from_cols(Vec3::X, Vec3::Y, Vec3::Z),
        1 => Mat3::from_cols(Vec3::Y, Vec3::Z, Vec3::X),
        _ => Mat3::from_cols(Vec3::NEG_Z, Vec3::X, Vec3::NEG_Y),
    }
}

type Triangle = [Vec3; 3];

fn cube(centre: Vec3, half: f32, out: &mut Vec<Triangle>) {
    for axis in 0..3 {
        for side in [-1.0f32, 1.0] {
            let own = frame(axis);
            let (n, u, v) = (own.x_axis * side, own.y_axis * side, own.z_axis);
            let corner = |a: f32, b: f32| centre + (n + u * a + v * b) * half;
            let [a, b, c, d] = [corner(-1.0, -1.0), corner(1.0, -1.0), corner(1.0, 1.0), corner(-1.0, 1.0)];
            out.extend([[a, b, c], [a, c, d]]);
        }
    }
}

/// Шар из `rows` поясов; при двух поясах и четырёх сторонах — восьмигранник.
fn ball(rows: usize, sides: usize, out: &mut Vec<Triangle>) {
    use std::f32::consts::{PI, TAU};
    let point = |row: usize, side: usize| {
        let (a, b) = (PI * row as f32 / rows as f32, TAU * side as f32 / sides as f32);
        Vec3::new(a.sin() * b.cos(), a.cos(), a.sin() * b.sin())
    };
    for row in 0..rows {
        for side in 0..sides {
            let [a, b, c, d] = [point(row, side), point(row, side + 1), point(row + 1, side + 1), point(row + 1, side)];
            if row > 0 {
                out.push([a, b, c]);
            }
            if row + 1 < rows {
                out.push([a, c, d]);
            }
        }
    }
}

/// Грани части ручки в её собственных единицах, лицом наружу.
fn shape(part: Part, centre: Deed) -> Vec<Triangle> {
    let mut out = Vec::new();
    match part {
        Part::Move(axis) => {
            let own = frame(axis);
            let around = |k: usize| {
                let (sin, cos) = (std::f32::consts::FRAC_PI_2 * k as f32).sin_cos();
                own * Vec3::new(ARROW.0, cos * ARROW.2, sin * ARROW.2)
            };
            for k in 0..4 {
                out.push([own.x_axis * ARROW.1, around(k), around(k + 1)]);
                out.push([own.x_axis * ARROW.0, around(k + 1), around(k)]);
            }
        }
        Part::Rotate(axis) => {
            const SIDES: usize = 48;
            let own = frame(axis);
            let point = |k: usize, x: f32| {
                let (sin, cos) = (std::f32::consts::TAU * k as f32 / SIDES as f32).sin_cos();
                own * Vec3::new(x, cos * RING.0, sin * RING.0)
            };
            for k in 0..SIDES {
                let [a, b, c, d] = [point(k, -RING.1), point(k, RING.1), point(k + 1, RING.1), point(k + 1, -RING.1)];
                // Лента видна с обеих сторон.
                out.extend([[a, b, c], [a, c, d], [a, c, b], [a, d, c]]);
            }
        }
        Part::Scale(axis) => cube(AXES[axis] * BOX.0, BOX.1, &mut out),
        Part::Centre => match centre {
            Deed::Rotate => ball(8, 12, &mut out),
            Deed::Scale => cube(Vec3::ZERO, 0.5, &mut out),
            _ => ball(2, 4, &mut out),
        },
    }
    // Порядок обхода проверяется по направлению от середины части: все части, кроме кольца, выпуклые.
    if !matches!(part, Part::Rotate(_)) {
        let middle = out.iter().flatten().sum::<Vec3>() / (out.len() * 3).max(1) as f32;
        for t in &mut out {
            if (t[1] - t[0]).cross(t[2] - t[0]).dot(t[0] + t[1] + t[2] - middle * 3.0) < 0.0 {
                t.swap(1, 2);
            }
        }
    }
    out
}

/// Где луч пересекает лицевую грань: расстояние вдоль луча.
fn crossing([a, b, c]: Triangle, origin: Vec3, direction: Vec3) -> Option<f32> {
    let (ab, ac) = (b - a, c - a);
    let p = direction.cross(ac);
    let det = ab.dot(p);
    if det <= 1e-12 {
        return None;
    }
    let s = origin - a;
    let u = s.dot(p) / det;
    let q = s.cross(ab);
    let v = direction.dot(q) / det;
    let t = ac.dot(q) / det;
    (u >= -1e-4 && v >= -1e-4 && u + v <= 1.0001 && t > 0.0).then_some(t)
}

impl OldHandle {
    /// Размер единицы ручки в модели: на экране она всегда одна и та же.
    /// `height` — высота вида в точках экрана.
    fn unit(&self, at: Vec3, camera: &Camera, height: f32, fov: f32) -> f32 {
        let size = self.size;
        if camera.is_flat() {
            let scale = 56.0 * height / (camera.distance / Camera::flat_scale(fov) * fov);
            size * 9.0 / scale
        } else {
            size * camera.eye().distance(at) * 7.0 / height * fov / 45.0
        }
    }

    fn kinds(&self) -> [bool; 3] {
        self.grip.map_or(self.mode.parts(), |grip| [grip.moves, true, false])
    }

    fn turn(&self) -> Quat {
        self.grip.map_or(Quat::IDENTITY, |grip| grip.turn)
    }

    fn parts(&self) -> impl Iterator<Item = Part> {
        let [moves, turns, scales] = self.kinds();
        // Середину и кубики проверяют первыми: стрелки и кольца их не заслоняют.
        let own = |on: bool, make: fn(usize) -> Part| (0..3).rev().filter(move |_| on).map(make);
        let centre = self.grip.is_none_or(|grip| grip.centre);
        std::iter::once(Part::Centre)
            .filter(move |_| centre)
            .chain(own(scales, Part::Scale))
            .chain(own(turns, Part::Rotate))
            .chain(own(moves, Part::Move))
    }

    /// Часть ручки под точкой вида и точка на ней.
    fn part_at(&self, view: &PickView, unit: f32, point: Vec2) -> Option<(Part, Vec3)> {
        let at = self.at?;
        let (origin, direction) = view.ray(point);
        let (turn, world) = (self.turn().inverse(), direction);
        let (local, direction) = (turn * (origin - at) / unit, turn * direction);
        let mut best: Option<(Part, f32)> = None;
        for part in self.parts() {
            let hit = shape(part, self.mode.centre()).into_iter().filter_map(|t| crossing(t, local, direction)).min_by(f32::total_cmp);
            if let Some(hit) = hit.filter(|hit| best.is_none_or(|(_, have)| *hit < have)) {
                best = Some((part, hit));
                if matches!(part, Part::Centre | Part::Scale(_)) {
                    break;
                }
            }
        }
        best.map(|(part, hit)| (part, origin + world * (hit * unit)))
    }

    /// Обновить часть под мышью.
    pub(crate) fn hover(&mut self, view: &PickView, camera: &Camera, height: f32, fov: f32, point: Option<Vec2>) {
        let Some(at) = self.at else {
            self.hovered = None;
            return;
        };
        let unit = self.unit(at, camera, height, fov);
        self.hovered = point.and_then(|point| self.part_at(view, unit, point));
    }

    /// Взяться за часть под мышью.
    pub(crate) fn grab(&mut self, view: &PickView, camera: &Camera, taken: Taken) -> bool {
        let (Some(start), Some((part, cross))) = (self.at, self.hovered) else { return false };
        let (right, up, _) = camera.axes();
        self.serial += 1;
        self.held = Some(Held {
            part,
            start,
            right,
            up,
            unit: view.units_per_pixel(cross),
            moved: Vec2::ZERO,
            turned: Vec2::ZERO,
            turn: self.turn(),
            taken,
            key: 0x6F6C_6468_0000_0000 | self.serial,
            changed: false,
        });
        true
    }

    /// То же для кости: ручка едет за ней сама.
    pub(crate) fn drag_bone(&mut self, points: Vec2, pixels: Vec2) -> Option<BonePull> {
        let held = self.held.as_mut()?;
        held.moved += points;
        held.changed = true;
        let shift = (held.right * held.moved.x - held.up * held.moved.y) * held.unit;
        Some(match held.part {
            Part::Rotate(axis) => BonePull::Turn(axis, -pixels.x * 4.0),
            Part::Centre => BonePull::Carry(held.start + shift),
            Part::Move(axis) | Part::Scale(axis) => {
                let along = held.turn * AXES[axis];
                BonePull::Slide(along * shift.dot(along))
            }
        })
    }

    /// Мышь сдвинулась. `points` — в точках окна, `pixels` — в точках экрана с множителем Shift и Ctrl.
    pub(crate) fn drag(&mut self, points: Vec2, pixels: Vec2, model: &mut OpenModel) {
        let Some(held) = &mut self.held else { return };
        held.moved += points;
        held.turned += pixels;
        let deed = self.mode.deed(held.part);
        let along = match held.part {
            Part::Move(axis) | Part::Rotate(axis) | Part::Scale(axis) => Some(axis),
            Part::Centre => None,
        };
        let shift = (held.right * held.moved.x - held.up * held.moved.y) * held.unit;
        let shift = along.map_or(shift, |axis| AXES[axis] * shift.dot(AXES[axis]));
        let angle = held.turned.x.to_radians();
        let centre = held.start;
        let pull = match deed {
            Deed::Move => Pull::Move(shift),
            Deed::Elastic => {
                let power = match self.mode {
                    M::ElasticA => 0.5,
                    M::ElasticB => 2.0,
                    _ => 1.0,
                };
                Pull::Elastic { centre, power, delta: shift }
            }
            Deed::Rotate => {
                let turn = match along {
                    Some(0) => Quat::from_rotation_x(angle),
                    Some(1) => Quat::from_rotation_y(-angle),
                    Some(_) => Quat::from_rotation_z(-angle),
                    None => {
                        let over = held.turned.y.to_radians();
                        Quat::from_axis_angle(held.up, -angle) * Quat::from_axis_angle(held.right, -over)
                    }
                };
                Pull::Rotate { centre, turn }
            }
            Deed::Scale => {
                let grown = 10f32.powf(held.turned.x * 0.01);
                let mut factors = Vec3::splat(if along.is_some() { 1.0 } else { grown });
                along.into_iter().for_each(|axis| factors[axis] = grown);
                Pull::Scale { centre, factors }
            }
            Deed::Origin => {
                self.at = Some(held.start + shift);
                return;
            }
        };
        if matches!(deed, Deed::Move | Deed::Elastic) {
            self.at = Some(held.start + shift);
        }
        held.changed = true;
        let label = match deed {
            Deed::Rotate => "Повернуть выбранное",
            Deed::Scale => "Растянуть выбранное",
            _ => "Переместить выбранное",
        };
        let taken = &held.taken;
        model.doc.edit_held(label, taken.sections(), held.key, |p| taken.apply(p, &pull));
    }

    /// Нарисовать ручку поверх вида.
    pub(crate) fn paint(&self, painter: &egui::Painter, rect: egui::Rect, view: &PickView, camera: &Camera, height: f32, fov: f32) {
        let Some(at) = self.at.filter(|_| !(self.shy && self.held.is_some())) else { return };
        let unit = self.unit(at, camera, height, fov);
        let turn = self.turn();
        let screen = |p: Vec3| view.project((at + turn * p * unit).into()).map(|p| egui::pos2(rect.min.x + p.x, rect.min.y + p.y));
        let lit = self.held.as_ref().map(|h| h.part).or(self.hovered.map(|(part, _)| part));
        let [moves, _, scales] = self.kinds();
        let length = match (moves, scales) {
            (true, _) => 15.0,
            (_, true) => 5.0,
            _ => 0.0,
        };
        if let Some(from) = screen(Vec3::ZERO).filter(|_| length > 0.0) {
            for end in AXES.iter().filter_map(|axis| screen(*axis * length)) {
                painter.line_segment([from, end], egui::Stroke::new(1.0, Color32::from_rgb(255, 128, 255)));
            }
        }
        let eye = turn.inverse() * (view.eye() - at) / unit;
        let mut faces: Vec<(f32, [egui::Pos2; 3], Color32)> = Vec::new();
        for part in self.parts() {
            let [r, g, b, a] = match (part, self.mode.centre()) {
                _ if lit == Some(part) => [1.0, 1.0, 0.0, 0.8],
                (Part::Centre, Deed::Rotate) => [0.75, 0.0, 1.0, 0.7],
                (Part::Centre, Deed::Scale) => [0.2, 0.2, 0.2, 0.7],
                (Part::Centre, _) => [0.0, 1.0, 0.5, 0.7],
                (Part::Move(axis) | Part::Rotate(axis) | Part::Scale(axis), _) => {
                    let mut own = [0.0, 0.0, 0.0, 0.7];
                    own[axis] = 0.8;
                    own
                }
            };
            for t in shape(part, self.mode.centre()) {
                let middle = (t[0] + t[1] + t[2]) / 3.0;
                let normal = (t[1] - t[0]).cross(t[2] - t[0]).normalize_or_zero();
                let toward = eye - middle;
                let facing = normal.dot(toward);
                let [Some(p), Some(q), Some(s)] = t.map(screen) else { continue };
                if facing <= 0.0 {
                    continue;
                }
                let shade = 0.6 + 0.4 * facing / toward.length();
                let tint = |c: f32| (c * shade * 255.0).round() as u8;
                faces.push((
                    toward.length_squared(),
                    [p, q, s],
                    Color32::from_rgba_unmultiplied(tint(r), tint(g), tint(b), (a * 255.0) as u8),
                ));
            }
        }
        faces.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut mesh = egui::Mesh::default();
        for (_, corners, color) in faces {
            let first = mesh.vertices.len() as u32;
            corners.into_iter().for_each(|p| mesh.colored_vertex(p, color));
            mesh.add_triangle(first, first + 1, first + 2);
        }
        painter.add(egui::Shape::mesh(mesh));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_action_has_its_parts_and_the_centre_wins() {
        let camera = Camera::classic();
        let view = PickView::new(&camera, 800.0, 600.0);
        for (mode, title) in HandleMode::ALL {
            let handle = OldHandle { mode, at: Some(Vec3::Y * 10.0), ..OldHandle::default() };
            let unit = handle.unit(Vec3::Y * 10.0, &camera, 600.0, 25.0);
            // Стрелка X длиной 15 единиц занимает на экране постоянный размер.
            let tip = view.project((Vec3::Y * 10.0 + Vec3::X * 15.0 * unit).into()).unwrap() - view.project([0.0, 10.0, 0.0]).unwrap();
            assert!((100.0..200.0).contains(&tip.x), "{tip}");
            let find = |p: Vec3| handle.part_at(&view, unit, view.project((Vec3::Y * 10.0 + p * unit).into()).unwrap()).map(|h| h.0);
            let [moves, turns, scales] = mode.parts();
            assert_eq!(find(Vec3::ZERO), Some(Part::Centre), "{title}");
            assert_eq!(find(Vec3::X * 13.0) == Some(Part::Move(0)), moves, "{title}");
            assert_eq!(find(Vec3::X * 5.0) == Some(Part::Scale(0)), scales, "{title}");
            assert_eq!(find(Vec3::new(7.07, 7.07, 0.0)) == Some(Part::Rotate(2)), turns, "{title}");
        }
    }

    #[test]
    fn shapes_face_outwards() {
        for part in [Part::Move(0), Part::Move(1), Part::Move(2), Part::Scale(1)] {
            let shape = shape(part, Deed::Move);
            let middle = shape.iter().flatten().sum::<Vec3>() / (shape.len() * 3) as f32;
            for t in shape {
                assert!((t[1] - t[0]).cross(t[2] - t[0]).dot(t[0] + t[1] + t[2] - middle * 3.0) >= 0.0, "{part:?}");
            }
        }
    }
}
