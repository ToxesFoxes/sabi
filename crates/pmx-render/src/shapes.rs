//! Каркасные фигуры для показа физики и выделения: тела, соединения, кости.

use glam::{EulerRot, Mat3, Vec3};
use mmd_format::pmx::{BodyMode, BodyShape, BoneFlags, Joint, Pmx, RigidBody};

use crate::prepare::LineVertex;

/// Цвет выделенного объекта.
pub const HIGHLIGHT: [f32; 4] = [1.0, 1.0, 1.0, 1.0];
const JOINT_COLOR: [f32; 4] = [1.0, 0.9, 0.2, 0.95];
const SEGMENTS: usize = 32;

/// Матрица поворота из углов Эйлера PMX (радианы). Порядок тот же, что у MMD
/// и у `D3DXMatrixRotationYawPitchRoll(y, x, z)`: сначала вокруг Z, затем X, затем Y.
pub fn rotation(euler: [f32; 3]) -> Mat3 {
    Mat3::from_euler(EulerRot::YXZ, euler[1], euler[0], euler[2])
}

/// Цвет тела по режиму: следует за костью — зелёный, физика — красный,
/// физика с выравниванием по кости — жёлтый.
pub fn body_color(mode: BodyMode) -> [f32; 4] {
    match mode {
        BodyMode::Static => [0.35, 0.85, 0.45, 0.9],
        BodyMode::Dynamic => [1.0, 0.45, 0.35, 0.9],
        BodyMode::DynamicWithBone => [1.0, 0.85, 0.3, 0.9],
        BodyMode::Unknown(_) => [0.7, 0.7, 0.7, 0.9],
    }
}

/// Рисует отрезки в локальных координатах фигуры и переносит их в мир.
struct Pen<'a> {
    out: &'a mut Vec<LineVertex>,
    origin: Vec3,
    basis: Mat3,
    color: [f32; 4],
}

impl Pen<'_> {
    fn line(&mut self, a: Vec3, b: Vec3) {
        for p in [a, b] {
            self.out.push(LineVertex { position: (self.origin + self.basis * p).into(), color: self.color });
        }
    }

    /// Дуга с центром `centre` в плоскости векторов `u`, `v` в пределах углов `sweep`.
    fn arc(&mut self, centre: Vec3, u: Vec3, v: Vec3, radius: f32, sweep: std::ops::Range<f32>, segments: usize) {
        let (from, to) = (sweep.start, sweep.end);
        let point = |i: usize| {
            let angle = from + (to - from) * i as f32 / segments as f32;
            centre + (u * angle.cos() + v * angle.sin()) * radius
        };
        for i in 0..segments {
            self.line(point(i), point(i + 1));
        }
    }

    fn circle(&mut self, centre: Vec3, u: Vec3, v: Vec3, radius: f32) {
        self.arc(centre, u, v, radius, 0.0..std::f32::consts::TAU, SEGMENTS);
    }

    fn cuboid(&mut self, half: Vec3) {
        let corner = |i: usize| {
            Vec3::new(
                if i & 1 == 0 { -half.x } else { half.x },
                if i & 2 == 0 { -half.y } else { half.y },
                if i & 4 == 0 { -half.z } else { half.z },
            )
        };
        for i in 0..8 {
            for bit in [1, 2, 4] {
                if i & bit == 0 {
                    self.line(corner(i), corner(i | bit));
                }
            }
        }
    }
}

fn finite(values: &[f32]) -> bool {
    values.iter().all(|v| v.is_finite())
}

/// Каркас твёрдого тела: шар, коробка или капсула вдоль локальной оси Y.
pub fn body_lines(body: &RigidBody, color: [f32; 4], out: &mut Vec<LineVertex>) {
    if !finite(&body.position) || !finite(&body.rotation) || !finite(&body.size) {
        return;
    }
    let mut pen = Pen { out, origin: body.position.into(), basis: rotation(body.rotation), color };
    let (x, y, z) = (Vec3::X, Vec3::Y, Vec3::Z);
    match body.shape {
        BodyShape::Box => pen.cuboid(Vec3::from(body.size).abs()),
        BodyShape::Capsule => {
            let (radius, half) = (body.size[0].abs(), body.size[1].abs() * 0.5);
            let (top, bottom) = (y * half, -y * half);
            pen.circle(top, x, z, radius);
            pen.circle(bottom, x, z, radius);
            for side in [x, -x, z, -z] {
                pen.line(top + side * radius, bottom + side * radius);
            }
            for side in [x, z] {
                pen.arc(top, side, y, radius, 0.0..std::f32::consts::PI, SEGMENTS / 2);
                pen.arc(bottom, side, -y, radius, 0.0..std::f32::consts::PI, SEGMENTS / 2);
            }
        }
        // Неизвестная форма показывается шаром, чтобы тело хотя бы было видно.
        BodyShape::Sphere | BodyShape::Unknown(_) => {
            let radius = body.size[0].abs();
            pen.circle(Vec3::ZERO, x, y, radius);
            pen.circle(Vec3::ZERO, x, z, radius);
            pen.circle(Vec3::ZERO, z, y, radius);
        }
    }
}

/// Расстояние вдоль луча до тела или `None`, если луч проходит мимо.
/// `direction` — единичный вектор.
pub fn body_hit(body: &RigidBody, origin: Vec3, direction: Vec3) -> Option<f32> {
    if !finite(&body.position) || !finite(&body.rotation) || !finite(&body.size) {
        return None;
    }
    // Луч переводится в систему координат тела: там фигура стоит ровно в начале.
    let to_local = rotation(body.rotation).transpose();
    let (o, d) = (to_local * (origin - Vec3::from(body.position)), to_local * direction);
    match body.shape {
        BodyShape::Box => {
            let half = Vec3::from(body.size).abs();
            let (mut near, mut far) = (0.0f32, f32::INFINITY);
            for axis in 0..3 {
                if d[axis].abs() < 1e-9 {
                    if o[axis].abs() > half[axis] {
                        return None;
                    }
                    continue;
                }
                let (a, b) = ((-half[axis] - o[axis]) / d[axis], (half[axis] - o[axis]) / d[axis]);
                near = near.max(a.min(b));
                far = far.min(a.max(b));
            }
            (near <= far).then_some(near)
        }
        BodyShape::Capsule => {
            let (radius, half) = (body.size[0].abs(), body.size[1].abs() * 0.5);
            // Ближайшие друг к другу точки луча и оси капсулы.
            let (along, lean) = (d.y, 1.0 - d.y * d.y);
            let on_axis = if lean > 1e-6 { ((o.y - along * o.dot(d)) / lean).clamp(-half, half) } else { 0.0 };
            let t = along * on_axis - o.dot(d);
            (t >= 0.0 && (o + d * t - Vec3::Y * on_axis).length() <= radius).then_some(t)
        }
        BodyShape::Sphere | BodyShape::Unknown(_) => {
            let radius = body.size[0].abs();
            let t = -o.dot(d);
            let miss = (o + d * t).length_squared();
            (t >= 0.0 && miss <= radius * radius).then(|| (t - (radius * radius - miss).sqrt()).max(0.0))
        }
    }
}

/// Все тела модели, раскрашенные по режиму.
pub fn all_bodies(pmx: &Pmx) -> Vec<LineVertex> {
    let mut out = Vec::new();
    for body in &pmx.rigid_bodies {
        body_lines(body, body_color(body.mode), &mut out);
    }
    out
}

/// Значок соединения: кубик с тремя осями в его системе координат.
pub fn joint_lines(joint: &Joint, color: [f32; 4], out: &mut Vec<LineVertex>) {
    if !finite(&joint.position) || !finite(&joint.rotation) {
        return;
    }
    let mut pen = Pen { out, origin: joint.position.into(), basis: rotation(joint.rotation), color };
    pen.cuboid(Vec3::splat(0.12));
    for axis in [Vec3::X, Vec3::Y, Vec3::Z] {
        pen.line(-axis * 0.3, axis * 0.3);
    }
}

/// Все соединения модели и тонкие линии от каждого к телам, которые оно связывает.
pub fn all_joints(pmx: &Pmx) -> Vec<LineVertex> {
    let mut out = Vec::new();
    let faint = [JOINT_COLOR[0], JOINT_COLOR[1], JOINT_COLOR[2], 0.3];
    for joint in &pmx.joints {
        joint_lines(joint, JOINT_COLOR, &mut out);
        for body in [joint.body_a, joint.body_b] {
            let Some(body) = usize::try_from(body).ok().and_then(|i| pmx.rigid_bodies.get(i)) else { continue };
            if finite(&joint.position) && finite(&body.position) {
                out.push(LineVertex { position: joint.position, color: faint });
                out.push(LineVertex { position: body.position, color: faint });
            }
        }
    }
    out
}

/// Отрезки костей в позе. `global` — положение каждой кости в пространстве модели.
pub fn posed_bone_lines(pmx: &Pmx, global: &[glam::Mat4]) -> Vec<LineVertex> {
    let mut lines = Vec::new();
    for (bone, matrix) in pmx.bones.iter().zip(global) {
        if !bone.flags.contains(BoneFlags::VISIBLE) {
            continue;
        }
        let head = matrix.w_axis.truncate();
        let tail = if bone.flags.contains(BoneFlags::TAIL_IS_BONE) {
            match usize::try_from(bone.tail_bone).ok().and_then(|i| global.get(i)) {
                Some(tail) => tail.w_axis.truncate(),
                None => continue,
            }
        } else {
            // Хвост-смещение поворачивается вместе с костью.
            matrix.transform_point3(Vec3::from(bone.tail_offset))
        };
        if !head.is_finite() || !tail.is_finite() || head.distance_squared(tail) < 1e-10 {
            continue;
        }
        let color = if bone.flags.contains(BoneFlags::IK) { [1.0, 0.6, 0.15, 1.0] } else { [0.25, 0.55, 1.0, 1.0] };
        lines.push(LineVertex { position: head.into(), color });
        lines.push(LineVertex { position: tail.into(), color: [color[0], color[1], color[2], 0.25] });
    }
    lines
}

/// Куда указывает хвост кости, если его можно определить.
pub fn bone_tail(pmx: &Pmx, index: usize) -> Option<Vec3> {
    let bone = pmx.bones.get(index)?;
    let head = Vec3::from(bone.position);
    let tail = if bone.flags.contains(BoneFlags::TAIL_IS_BONE) {
        Vec3::from(pmx.bones.get(usize::try_from(bone.tail_bone).ok()?)?.position)
    } else {
        head + Vec3::from(bone.tail_offset)
    };
    (head.is_finite() && tail.is_finite()).then_some(tail)
}

/// Выделение кости: крестик в её начале и линия к хвосту.
pub fn bone_highlight(pmx: &Pmx, index: usize, out: &mut Vec<LineVertex>) {
    let Some(bone) = pmx.bones.get(index) else { return };
    let head = Vec3::from(bone.position);
    if !head.is_finite() {
        return;
    }
    let mut pen = Pen { out, origin: head, basis: Mat3::IDENTITY, color: HIGHLIGHT };
    for axis in [Vec3::X, Vec3::Y, Vec3::Z] {
        pen.line(-axis * 0.35, axis * 0.35);
    }
    if let Some(tail) = bone_tail(pmx, index) {
        pen.line(Vec3::ZERO, tail - head);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn extent(lines: &[LineVertex]) -> (Vec3, Vec3) {
        let points = lines.iter().map(|l| Vec3::from(l.position));
        points.fold((Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)), |(min, max), p| (min.min(p), max.max(p)))
    }

    fn close(a: Vec3, b: Vec3) -> bool {
        (a - b).abs().max_element() < 1e-3
    }

    #[test]
    fn rotation_follows_the_mmd_order() {
        use std::f32::consts::FRAC_PI_2;
        // Поворот вокруг одной оси на четверть оборота.
        assert!(close(rotation([FRAC_PI_2, 0.0, 0.0]) * Vec3::Y, Vec3::Z));
        assert!(close(rotation([0.0, FRAC_PI_2, 0.0]) * Vec3::Z, Vec3::X));
        assert!(close(rotation([0.0, 0.0, FRAC_PI_2]) * Vec3::X, Vec3::Y));
        // Порядок: сначала Z, затем X, затем Y. Ось X после поворота вокруг Z
        // смотрит вдоль Y, поворот вокруг X кладёт её на Z, а вокруг Y — на X.
        assert!(close(rotation([FRAC_PI_2, FRAC_PI_2, FRAC_PI_2]) * Vec3::X, Vec3::X));
    }

    #[test]
    fn shapes_have_the_sizes_from_the_file() {
        let body = |shape, size| RigidBody { shape, size, position: [1.0, 2.0, 3.0], ..RigidBody::default() };
        let centre = Vec3::new(1.0, 2.0, 3.0);
        let measure = |b: &RigidBody| {
            let mut lines = Vec::new();
            body_lines(b, HIGHLIGHT, &mut lines);
            assert!(!lines.is_empty() && lines.len() % 2 == 0);
            let (min, max) = extent(&lines);
            assert!(close((min + max) * 0.5, centre), "фигура стоит в позиции тела");
            (max - min) * 0.5
        };
        // Шар: радиус в первом числе.
        assert!(close(measure(&body(BodyShape::Sphere, [2.0, 9.0, 9.0])), Vec3::splat(2.0)));
        // Коробка: половины сторон.
        assert!(close(measure(&body(BodyShape::Box, [1.0, 2.0, 3.0])), Vec3::new(1.0, 2.0, 3.0)));
        // Капсула: радиус и высота цилиндрической части вдоль Y.
        assert!(close(measure(&body(BodyShape::Capsule, [1.0, 4.0, 9.0])), Vec3::new(1.0, 3.0, 1.0)));

        // Повёрнутая на четверть оборота вокруг Z капсула ложится вдоль X.
        let lying = RigidBody { rotation: [0.0, 0.0, std::f32::consts::FRAC_PI_2], ..body(BodyShape::Capsule, [1.0, 4.0, 0.0]) };
        assert!(close(measure(&lying), Vec3::new(3.0, 1.0, 1.0)));
    }

    #[test]
    fn broken_numbers_and_references_are_skipped() {
        let mut pmx = Pmx::default();
        pmx.rigid_bodies.push(RigidBody { position: [f32::NAN, 0.0, 0.0], ..RigidBody::default() });
        pmx.joints.push(Joint { body_a: 7, body_b: -1, ..Joint::default() });
        assert!(all_bodies(&pmx).is_empty());
        // Значок соединения рисуется, линий к несуществующим телам нет.
        let mut icon = Vec::new();
        joint_lines(&pmx.joints[0], JOINT_COLOR, &mut icon);
        assert_eq!(all_joints(&pmx).len(), icon.len());
        let mut out = Vec::new();
        bone_highlight(&pmx, 3, &mut out);
        assert!(out.is_empty());
    }
}

#[cfg(test)]
mod hit_tests {
    use super::*;

    #[test]
    fn a_ray_finds_bodies_of_every_shape() {
        let towards = Vec3::Z;
        let from = |x: f32, y: f32| Vec3::new(x, y, -20.0);
        let sphere = RigidBody { shape: BodyShape::Sphere, size: [2.0, 0.0, 0.0], position: [0.0, 5.0, 0.0], ..RigidBody::default() };
        assert!((body_hit(&sphere, from(0.0, 5.0), towards).unwrap() - 18.0).abs() < 1e-4);
        assert!(body_hit(&sphere, from(1.9, 5.0), towards).is_some());
        assert_eq!(body_hit(&sphere, from(2.1, 5.0), towards), None);
        assert_eq!(body_hit(&sphere, from(0.0, 5.0), -towards), None, "тело позади луча не считается");

        // Коробка, повёрнутая на четверть оборота вокруг Z: длинная сторона встала вертикально.
        let quarter = std::f32::consts::FRAC_PI_2;
        let boxy = RigidBody { shape: BodyShape::Box, size: [3.0, 1.0, 1.0], rotation: [0.0, 0.0, quarter], ..RigidBody::default() };
        assert!((body_hit(&boxy, from(0.0, 2.9), towards).unwrap() - 19.0).abs() < 1e-3);
        assert_eq!(body_hit(&boxy, from(2.9, 0.0), towards), None);

        // Капсула вдоль Y: радиус 1, высота цилиндра 4 — с полушариями достаёт до ±3.
        let capsule = RigidBody { shape: BodyShape::Capsule, size: [1.0, 4.0, 0.0], ..RigidBody::default() };
        assert!(body_hit(&capsule, from(0.9, 0.0), towards).is_some());
        assert!(body_hit(&capsule, from(0.0, 2.9), towards).is_some());
        assert_eq!(body_hit(&capsule, from(0.0, 3.1), towards), None);
        assert_eq!(body_hit(&capsule, from(0.9, 2.9), towards), None, "угол описанной коробки в капсулу не входит");
        // Луч вдоль оси капсулы тоже попадает.
        assert!(body_hit(&capsule, Vec3::new(0.5, -20.0, 0.0), Vec3::Y).is_some());
    }
}
