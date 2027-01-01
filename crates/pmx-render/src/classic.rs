//! Служебная графика 3D-окна в том виде, к которому привыкли в PMX Editor:
//! сетка с осями, каркасы и формы тел, кубики соединений.

use glam::{Mat3, Quat, Vec3};
use mmd_format::pmx::{BodyMode, BodyShape, Joint, JointKind, RigidBody};

use crate::gpu::PointInstance;
use crate::prepare::LineVertex;
use crate::shapes::rotation;

type Color = [f32; 4];

const RED: Color = [1.0, 0.0, 0.0, 1.0];
const GREEN: Color = [0.0, 128.0 / 255.0, 0.0, 1.0];
const BLUE: Color = [0.0, 0.0, 1.0, 1.0];

/// Плоскость сетки: в боковых видах она стоит лицом к камере.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Plane {
    #[default]
    Floor = 0,
    /// Вид сбоку.
    Side = 1,
    Front = 2,
}

/// Что показать, если 3D-вид выглядит как у PMX Editor.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Classic {
    pub plane: Plane,
    pub body_lines: bool,
    pub body_solids: bool,
    pub joints: bool,
    /// Выбранные грани.
    pub faces: bool,
    /// Закраска поверхности (`Renderer::set_heat`) — развёртка: цвет считается в каждой точке.
    pub uv: bool,
    /// Анкеры (задаются `Renderer::set_volumes`).
    pub volumes: bool,
    /// Вместо поверхности — рёбра её цветом; контур — тоже рёбрами. `Renderer::set_material_wire` нужен,
    /// только если `Renderer::paints_wires` говорит «нет».
    pub colored_wire: bool,
    /// Рёбра поверх поверхности видны только у граней, повёрнутых к камере, и у двусторонних материалов.
    /// `Renderer::set_wire` для них нужен в том же случае.
    pub facing_wire: bool,
    pub no_toon: bool,
    /// Toon «Тип 2»: светлого больше, переход резче.
    pub steep_toon: bool,
    /// Вместо ровного цвета MMD — обычная закраска Direct3D: чем дальше от света, тем темнее.
    pub shaded: bool,
    /// Цвет один на всю грань.
    pub flat: bool,
    /// Угол обзора в градусах: без перспективы по нему считается, где стоял бы глаз.
    pub fov: f32,
    pub no_sphere: bool,
    /// Сетка и оси всегда позади модели.
    pub grid_behind: bool,
    /// Окружающий свет: на него умножается цвет «ambient» материалов.
    pub ambient: [f32; 3],
    /// Тень, как в «Параметрах тени»; `None` — тень, как в MMD.
    pub shadow: Option<crate::ShadowLook>,
    /// Показать карту теней в правой верхней четверти вида, за моделью.
    pub shadow_map: bool,
}

/// Сетка ±50 с шагом `step` и оси по 100 единиц от начала; ось Z — к зрителю.
pub(crate) fn grid(plane: Plane, step: f32) -> Vec<LineVertex> {
    let gray = [128.0 / 255.0, 128.0 / 255.0, 128.0 / 255.0, 1.0];
    let (u, v) = match plane {
        Plane::Floor => (Vec3::X, Vec3::Z),
        Plane::Side => (Vec3::Y, Vec3::Z),
        Plane::Front => (Vec3::X, Vec3::Y),
    };
    const HALF: f32 = 50.0;
    let mut lines = Vec::new();
    let mut line = |a: Vec3, b: Vec3, color| lines.extend([a, b].map(|p| LineVertex { position: p.into(), color }));
    let step = step.clamp(0.5, HALF);
    let inside = (1..).map(|i| i as f32 * step).take_while(|at| *at < HALF).flat_map(|at| [at, -at]);
    // Серые линии проходят и под осями: в PMX Editor они так же мешаются с цветными.
    for at in inside.chain([0.0, HALF, -HALF]) {
        line(u * at - v * HALF, u * at + v * HALF, gray);
        line(v * at - u * HALF, v * at + u * HALF, gray);
    }
    // Оси — только в положительную сторону (Z — к зрителю), поверх серых линий.
    for (axis, end, color) in [(Vec3::X, 100.0, RED), (Vec3::Y, 100.0, GREEN), (Vec3::Z, -100.0, BLUE)] {
        line(Vec3::ZERO, axis * end, color);
    }
    lines
}

/// Цвета и размеры тел и соединений.
#[derive(Clone, Copy, Debug)]
pub struct Style<'a> {
    pub groups: &'a [[u8; 3]],
    pub kinds: &'a [[u8; 3]],
    /// Каркасы: за костью, физика, физика с костью, выбранные.
    pub bodies: [[f32; 3]; 4],
    pub body_axes: f32,
    pub joint: [f32; 3],
    pub joint_size: f32,
}

/// Тела и соединения, готовые к отрисовке.
#[derive(Default)]
pub struct Shapes {
    pub(crate) wires: Vec<LineVertex>,
    /// Выбранные тела: каркасы и оси.
    pub(crate) chosen: Vec<LineVertex>,
    pub(crate) axes: Vec<LineVertex>,
    pub(crate) solids: Vec<LineVertex>,
    pub(crate) boxes: Vec<LineVertex>,
    pub(crate) edges: Vec<LineVertex>,
    /// Где в `solids` кончаются выбранные тела: сразу после тела рисуются его оси.
    pub(crate) solid_ends: Vec<u32>,
    /// Где в `boxes` и `edges` кончается каждое соединение; выбранные — последние.
    pub(crate) joint_ends: Vec<[u32; 2]>,
}

struct Pen<'a> {
    out: &'a mut Vec<LineVertex>,
    origin: Vec3,
    basis: Mat3,
    color: Color,
}

impl Pen<'_> {
    fn put(&mut self, points: &[Vec3]) {
        let (origin, basis, color) = (self.origin, self.basis, self.color);
        self.out.extend(points.iter().map(|p| LineVertex { position: (origin + basis * *p).into(), color }));
    }

    /// Четырёхугольник лицом наружу: углы обходятся по часовой стрелке.
    fn quad(&mut self, [a, b, c, d]: [Vec3; 4]) {
        self.put(&[a, b, c, a, c, d]);
    }
}

/// Точка на шаре или капсуле: `ring` от 0 (верх) до `rings`, `turn` — доля оборота.
fn ball(radius: f32, half: f32, ring: f32, turn: f32) -> Vec3 {
    let (sr, cr) = (ring * std::f32::consts::PI).sin_cos();
    let (st, ct) = (turn * std::f32::consts::TAU).sin_cos();
    let lift = if ring <= 0.5 { half } else { -half };
    Vec3::new(sr * ct * radius, cr * radius + lift, sr * st * radius)
}

/// Радиус и половина прямой части; у шара её нет.
fn round(body: &RigidBody) -> Option<(f32, f32)> {
    match body.shape {
        BodyShape::Box => None,
        BodyShape::Capsule => Some((body.size[0].abs(), body.size[1].abs() * 0.5)),
        _ => Some((body.size[0].abs(), 0.0)),
    }
}

/// Кольца поперёк оси Y; у капсулы середина удвоена — по кольцу на каждый конец прямой части.
fn rings(half: f32, steps: usize) -> Vec<(f32, f32)> {
    let mut rings: Vec<(f32, f32)> = (0..=steps).map(|i| (i as f32 / steps as f32, if i * 2 <= steps { half } else { -half })).collect();
    if half > 0.0 {
        rings.insert(steps / 2 + 1, (0.5, -half));
    }
    rings
}

fn corners(half: Vec3) -> [Vec3; 8] {
    std::array::from_fn(|i| {
        let side = |bit: usize, size: f32| if i & bit == 0 { -size } else { size };
        Vec3::new(side(1, half.x), side(2, half.y), side(4, half.z))
    })
}

fn box_edges(pen: &mut Pen, half: Vec3) {
    let corner = corners(half);
    for i in 0..8 {
        for bit in [1, 2, 4].into_iter().filter(|bit| i & bit == 0) {
            pen.put(&[corner[i], corner[i | bit]]);
        }
    }
}

fn box_sides(pen: &mut Pen, half: Vec3) {
    let c = corners(half);
    for side in [[0, 2, 3, 1], [4, 5, 7, 6], [0, 4, 6, 2], [1, 3, 7, 5], [0, 1, 5, 4], [2, 6, 7, 3]] {
        pen.quad(side.map(|i| c[i]));
    }
}

fn body_wire(pen: &mut Pen, body: &RigidBody) {
    let Some(round) = round(body) else { return box_edges(pen, Vec3::from(body.size).abs()) };
    round_wire(pen, round, 8, 8);
}

/// Каркас шара или капсулы: `across` колец поперёк оси и `along` дуг вдоль неё.
fn round_wire(pen: &mut Pen, (radius, half): (f32, f32), across: usize, along: usize) {
    const AROUND: usize = 32;
    let place = |(ring, lift): (f32, f32), turn: f32| ball(radius, 0.0, ring, turn) + Vec3::Y * lift;
    // Кольца поперёк оси и дуги вдоль неё.
    // Кольца стоят через равные высоты, а не углы: у полюсов они реже.
    for (ring, lift) in rings(half, across) {
        let ring = (1.0 - 2.0 * ring).acos() / std::f32::consts::PI;
        for i in 0..AROUND {
            pen.put(&[i, i + 1].map(|i| place((ring, lift), i as f32 / AROUND as f32)));
        }
    }
    for turn in 0..along {
        let turn = turn as f32 / along as f32;
        for pair in rings(half, AROUND).windows(2) {
            pen.put(&[place(pair[0], turn), place(pair[1], turn)]);
        }
    }
}

fn body_solid(pen: &mut Pen, body: &RigidBody) {
    let Some(round) = round(body) else { return box_sides(pen, Vec3::from(body.size).abs()) };
    round_solid(pen, round);
}

fn round_solid(pen: &mut Pen, (radius, half): (f32, f32)) {
    const AROUND: usize = 16;
    let place = |(ring, lift): (f32, f32), turn: usize| ball(radius, 0.0, ring, turn as f32 / AROUND as f32) + Vec3::Y * lift;
    for pair in rings(half, 12).windows(2) {
        for i in 0..AROUND {
            pen.quad([place(pair[0], i), place(pair[0], i + 1), place(pair[1], i + 1), place(pair[1], i)]);
        }
    }
}

/// Объём анкера. Точки — как в файле `.psk`.
#[derive(Clone, Copy, Debug)]
pub enum Volume<'a> {
    /// Восемь вершин и двенадцать треугольников.
    Box(&'a [[f32; 3]], &'a [[usize; 3]]),
    /// Середина и точка радиуса: за ней наклоняется каркас.
    Ball([Vec3; 2], f32),
    Tube([Vec3; 2], f32),
    Capsule([Vec3; 2], f32),
}

/// Анкеры, готовые к отрисовке.
#[derive(Default)]
pub struct Volumes {
    pub(crate) solids: Vec<LineVertex>,
    pub(crate) lines: Vec<LineVertex>,
    pub(crate) points: Vec<PointInstance>,
}

impl Volumes {
    /// Углы заливки, по три на треугольник: по ним ищут объём под мышью.
    pub fn corners(&self) -> impl Iterator<Item = Vec3> + '_ {
        self.solids.iter().map(|v| Vec3::from(v.position))
    }

    /// Добавить объём; `fill` — цвет заливки, `line` — каркаса.
    pub fn add(&mut self, volume: Volume<'_>, fill: Color, line: [f32; 3]) {
        let line = Vec3::from(line).extend(1.0).to_array();
        // Ось Y — от второй точки к первой; вдоль самой Y, в любую сторону, поворота нет.
        let turned = |[a, b]: [Vec3; 2]| {
            let to = (a - b).normalize_or(Vec3::Y);
            let upright = Vec3::Y.cross(to).length_squared() < 1e-10;
            if upright { Mat3::IDENTITY } else { Mat3::from_quat(Quat::from_rotation_arc(Vec3::Y, to)) }
        };
        let (origin, basis, size) = match volume {
            Volume::Box(points, faces) => {
                let at = |n: usize| Vec3::from(points[n]);
                let middle = (0..points.len()).map(at).sum::<Vec3>() / points.len().max(1) as f32;
                for [a, b, c] in faces.iter().map(|t| t.map(at)) {
                    // Лицом наружу, как бы ни сдвинули вершины.
                    let out = (b - a).cross(c - a).dot(a - middle) >= 0.0;
                    let corners = if out { [a, b, c] } else { [a, c, b] };
                    self.solids.extend(corners.map(|p| LineVertex { position: p.into(), color: fill }));
                }
                for n in 0..4 {
                    for [a, b] in [[n, (n + 1) % 4], [n + 4, (n + 1) % 4 + 4], [n, n + 4]] {
                        self.lines.extend([a, b].map(|n| LineVertex { position: points[n], color: line }));
                    }
                }
                return;
            }
            Volume::Ball(ends, radius) => (ends[0], turned(ends), (radius, 0.0)),
            Volume::Tube(ends, radius) | Volume::Capsule(ends, radius) => {
                ((ends[0] + ends[1]) * 0.5, turned(ends), (radius, ends[0].distance(ends[1]) * 0.5))
            }
        };
        let (solids, lines) =
            (&mut Pen { out: &mut self.solids, origin, basis, color: fill }, &mut Pen { out: &mut self.lines, origin, basis, color: line });
        match volume {
            Volume::Tube(..) => tube(solids, lines, size),
            Volume::Capsule(..) => {
                round_solid(solids, size);
                round_wire(lines, size, 8, 4);
            }
            _ => {
                round_solid(solids, size);
                round_wire(lines, size, 4, 4);
            }
        }
    }

    /// Добавить точку, которую можно двигать.
    pub fn point(&mut self, position: [f32; 3], [r, g, b]: [f32; 3], size: f32) {
        self.points.push(PointInstance { position, size, color: [r, g, b, 1.0] });
    }
}

fn tube(solids: &mut Pen, lines: &mut Pen, (radius, half): (f32, f32)) {
    const AROUND: usize = 32;
    let at = |n: usize, y: f32| {
        let (s, c) = (n as f32 / AROUND as f32 * std::f32::consts::TAU).sin_cos();
        Vec3::new(c * radius, y, s * radius)
    };
    let (top, bottom) = (Vec3::Y * half, Vec3::NEG_Y * half);
    for n in 0..AROUND {
        solids.quad([at(n, half), at(n + 1, half), at(n + 1, -half), at(n, -half)]);
        solids.put(&[top, at(n + 1, half), at(n, half), bottom, at(n, -half), at(n + 1, -half)]);
        lines.put(&[at(n, half), at(n + 1, half), at(n, -half), at(n + 1, -half)]);
        if n % (AROUND / 8) == 0 {
            lines.put(&[at(n, half), at(n, -half)]);
        }
    }
}

impl Shapes {
    pub fn new(bodies: &[RigidBody], joints: &[Joint], (chosen_bodies, chosen_joints): (&[usize], &[usize]), style: &Style<'_>) -> Self {
        let mut out = Self::default();
        let (groups, kinds, box_size) = (style.groups, style.kinds, style.joint_size);
        let wire = |at: usize| Vec3::from(style.bodies[at]).extend(1.0).to_array();
        let finite = |values: [f32; 3]| values.iter().all(|v| v.is_finite());
        let paint = |list: &[[u8; 3]], at: usize, alpha: f32| {
            let [r, g, b] = list.get(at).copied().unwrap_or([255; 3]).map(|c| f32::from(c) / 255.0);
            [r, g, b, alpha]
        };
        // Синяя ось смотрит вдоль −Z, как и у сетки.
        let axes = |out: &mut Vec<LineVertex>, origin: Vec3, basis: Mat3, ends: [[f32; 2]; 3]| {
            for ((axis, [from, to]), color) in [Vec3::X, Vec3::Y, Vec3::NEG_Z].into_iter().zip(ends).zip([RED, GREEN, BLUE]) {
                Pen { out, origin, basis, color }.put(&[axis * from, axis * to]);
            }
        };
        for (i, body) in bodies.iter().enumerate().filter(|(_, b)| finite(b.position) && finite(b.rotation) && finite(b.size)) {
            let chosen = chosen_bodies.contains(&i);
            let (origin, basis) = (body.position.into(), rotation(body.rotation));
            let color = match body.mode {
                _ if chosen => wire(3),
                BodyMode::Static => wire(0),
                BodyMode::Dynamic => wire(1),
                BodyMode::DynamicWithBone => wire(2),
                BodyMode::Unknown(_) => [1.0; 4],
            };
            body_wire(&mut Pen { out: if chosen { &mut out.chosen } else { &mut out.wires }, origin, basis, color }, body);
            let color = paint(groups, usize::from(body.group), if chosen { 0.9 } else { 0.6 });
            body_solid(&mut Pen { out: &mut out.solids, origin, basis, color }, body);
            if chosen {
                axes(&mut out.axes, origin, basis, [[0.0, style.body_axes]; 3]);
                out.solid_ends.push(out.solids.len() as u32);
            }
        }
        let mut order: Vec<(bool, &Joint)> = joints
            .iter()
            .enumerate()
            .filter(|(_, j)| finite(j.position) && finite(j.rotation))
            .map(|(i, joint)| (chosen_joints.contains(&i), joint))
            .collect();
        order.sort_by_key(|(chosen, _)| *chosen);
        for (chosen, joint) in order {
            let (origin, basis) = (joint.position.into(), rotation(joint.rotation));
            let color =
                if chosen { Vec3::from(style.joint).extend(1.0).to_array() } else { paint(kinds, usize::from(joint.kind.to_byte()), 1.0) };
            let half = Vec3::splat(box_size * 0.5);
            box_sides(&mut Pen { out: &mut out.boxes, origin, basis, color }, half);
            if chosen {
                let size = box_size * 2.0;
                let ends = match joint.kind {
                    JointKind::Slider => [[-size, size * 2.0], [0.0, size * 0.75], [0.0, size * 0.75]],
                    JointKind::Hinge => [[0.0, size * 0.5], [0.0, size * 0.5], [-size, size * 2.0]],
                    _ => [[0.0, size]; 3],
                };
                axes(&mut out.edges, origin, basis, ends);
            }
            box_edges(&mut Pen { out: &mut out.edges, origin, basis, color: [0.0, 0.0, 0.0, 1.0] }, half);
            out.joint_ends.push([out.boxes.len() as u32, out.edges.len() as u32]);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STYLE: Style<'static> = Style {
        groups: &[[255; 3]],
        kinds: &[],
        bodies: [[0.0, 1.0, 0.0], [0.0, 1.0, 0.0], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0]],
        body_axes: 2.0,
        joint: [0.5, 0.0, 1.0],
        joint_size: 0.3,
    };

    #[test]
    fn solid_shapes_look_outwards() {
        for shape in [BodyShape::Sphere, BodyShape::Box, BodyShape::Capsule] {
            let body = RigidBody { shape, size: [1.0, 3.0, 2.0], ..RigidBody::default() };
            let shapes = Shapes::new(&[body], &[], (&[], &[]), &STYLE);
            assert!(shapes.chosen.is_empty() && !shapes.wires.is_empty());
            for t in shapes.solids.chunks(3) {
                let [a, b, c] = [0, 1, 2].map(|k| Vec3::from(t[k].position));
                let normal = (b - a).cross(c - a);
                assert!(normal.dot(a + b + c) >= -1e-4, "{shape:?}: {a} {b} {c}");
            }
        }
    }

    #[test]
    fn rings_of_round_wires_stand_at_equal_heights() {
        // Концы отрезка на одной высоте бывают только у колец.
        let heights = |lines: &[LineVertex]| -> Vec<f32> {
            let mut found: Vec<f32> = lines
                .chunks(2)
                .filter(|l| (l[0].position[1] - l[1].position[1]).abs() < 1e-6)
                .map(|l| (l[0].position[1] * 1000.0).round() / 1000.0 + 0.0)
                .collect();
            found.sort_by(f32::total_cmp);
            found.dedup();
            found
        };
        let wire = |shape, size| {
            let body = RigidBody { shape, size, ..RigidBody::default() };
            heights(&Shapes::new(&[body], &[], (&[], &[]), &STYLE).wires)
        };
        assert_eq!(wire(BodyShape::Sphere, [4.0, 0.0, 0.0]), [-4.0, -3.0, -2.0, -1.0, 0.0, 1.0, 2.0, 3.0, 4.0]);
        assert_eq!(wire(BodyShape::Capsule, [4.0, 20.0, 0.0]), [-14.0, -13.0, -12.0, -11.0, -10.0, 10.0, 11.0, 12.0, 13.0, 14.0]);
        let mut anchor = Volumes::default();
        anchor.add(Volume::Ball([Vec3::ZERO, Vec3::Y * 4.0], 4.0), RED, [0.0; 3]);
        assert_eq!(heights(&anchor.lines), [-4.0, -2.0, 0.0, 2.0, 4.0]);
    }

    #[test]
    fn the_wire_of_a_ball_leans_after_its_radius_point() {
        let middle = Vec3::new(1.0, 2.0, 3.0);
        for to in [Vec3::Y, Vec3::NEG_Y, Vec3::X, Vec3::new(2.0, -1.0, 0.5).normalize()] {
            let mut out = Volumes::default();
            out.add(Volume::Ball([middle, middle + to * 4.0], 4.0), RED, [0.0; 3]);
            // Концы отрезков колец лежат на одной высоте вдоль оси шара; колец без полюсов три.
            let high = |v: &LineVertex| (Vec3::from(v.position) - middle).dot(to);
            let level = out.lines.chunks(2).filter(|l| (high(&l[0]) - high(&l[1])).abs() < 1e-4).count();
            assert!(level >= 3 * 32, "{to}: {level}");
            // Меридианы — там, куда их ставит поворот от Y к направлению на середину.
            let turn = if to.x == 0.0 { Quat::IDENTITY } else { Quat::from_rotation_arc(Vec3::Y, -to) };
            let side = middle + turn * Vec3::new(4.0, 0.0, 0.0);
            assert!(out.lines.iter().any(|v| Vec3::from(v.position).distance(side) < 1e-3), "{to}");
        }
    }

    #[test]
    fn the_blue_axis_of_a_chosen_body_and_joint_looks_backwards() {
        let hinge = Joint { kind: JointKind::Hinge, ..Joint::default() };
        let shapes = Shapes::new(&[RigidBody::default()], &[hinge], (&[0], &[0]), &STYLE);
        let blue = |lines: &[LineVertex]| lines.iter().filter(|v| v.color == BLUE).map(|v| v.position[2]).collect::<Vec<_>>();
        assert_eq!(blue(&shapes.axes), [0.0, -2.0]);
        assert_eq!(blue(&shapes.edges), [0.6, -1.2], "длинный конец шарнира — к −Z");
    }

    #[test]
    fn solid_volumes_look_outwards() {
        let middle = Vec3::new(2.0, 3.0, 4.0);
        let ends = [middle + Vec3::new(1.0, 2.0, 0.0), middle - Vec3::new(1.0, 2.0, 0.0)];
        for volume in [Volume::Ball([middle, ends[0]], 1.0), Volume::Tube(ends, 1.0), Volume::Capsule(ends, 1.0)] {
            let mut out = Volumes::default();
            out.add(volume, RED, [0.0; 3]);
            assert!(!out.lines.is_empty());
            for t in out.solids.chunks(3) {
                let [a, b, c] = [0, 1, 2].map(|k| Vec3::from(t[k].position) - middle);
                assert!((b - a).cross(c - a).dot(a + b + c) >= -1e-4, "{volume:?}: {a} {b} {c}");
            }
        }
    }

    #[test]
    fn the_chosen_body_and_joint_get_their_own_colour_and_axes() {
        let bodies = vec![RigidBody { size: [1.0; 3], ..RigidBody::default() }; 2];
        let shapes = Shapes::new(&bodies, &[Joint::default(), Joint::default()], (&[1], &[0]), &STYLE);
        assert!(shapes.chosen.iter().all(|v| v.color == RED));
        assert_eq!((shapes.axes.len(), shapes.boxes.len()), (6, 72));
        // Выбранное соединение рисуется последним, поверх остальных.
        assert_ne!(shapes.boxes[0].color, [0.5, 0.0, 1.0, 1.0]);
        assert_eq!(shapes.boxes[36].color, [0.5, 0.0, 1.0, 1.0]);
        assert_eq!(shapes.joint_ends, [[36, 24], [72, 24 + 6 + 24]]);
        assert_eq!(shapes.solid_ends, [shapes.solids.len() as u32]);
    }

    #[test]
    fn axes_start_at_the_origin() {
        let lines = grid(Plane::Floor, 5.0);
        let axes = &lines[lines.len() - 6..];
        assert_eq!((axes[2].position, axes[3].position), ([0.0; 3], [0.0, 100.0, 0.0]));
        assert_eq!(axes[5].position, [0.0, 0.0, -100.0]);
        assert_eq!(lines.len(), (3 + 2 + 40) * 2);
    }
}
