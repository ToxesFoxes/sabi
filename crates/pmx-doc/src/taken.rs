//! Всё выбранное разом: вершины, кости, тела и соединения, — как его двигает
//! общая ручка 3D-окна прежнего вида. Преобразование применяется к состоянию
//! на момент захвата, поэтому ошибки округления не копятся.

use glam::{Mat3, Quat, Vec3};
use mmd_format::pmx::Pmx;

use crate::Sections;
use crate::anchors::{self, Anchor};
use crate::transform::{euler_matrix, matrix_euler};

/// Что сделать со взятым.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pull {
    Move(Vec3),
    /// Ближние к `centre` едут целиком, дальние отстают: доля — 1 − (расстояние / наибольшее)^`power`.
    Elastic {
        centre: Vec3,
        power: f32,
        delta: Vec3,
    },
    Rotate {
        centre: Vec3,
        turn: Quat,
    },
    Scale {
        centre: Vec3,
        factors: Vec3,
    },
    /// Сдвинуть вершины вдоль их нормалей; если дано `way`, туда едет всё взятое.
    Along {
        shift: f32,
        way: Option<Vec3>,
    },
    /// Повернуть одни нормали вершин.
    Normals(Quat),
    /// Поставить всё взятое в одну точку по отмеченным осям.
    Put {
        to: Vec3,
        axes: [bool; 3],
    },
}

impl Pull {
    /// То же самое по другую сторону от плоскости X = 0.
    pub fn reflected(&self) -> Self {
        let flip = |v: Vec3| Vec3::new(-v.x, v.y, v.z);
        let back = |q: Quat| Quat::from_xyzw(q.x, -q.y, -q.z, q.w);
        match *self {
            Self::Move(delta) => Self::Move(flip(delta)),
            Self::Elastic { centre, power, delta } => Self::Elastic { centre: flip(centre), power, delta: flip(delta) },
            Self::Rotate { centre, turn } => Self::Rotate { centre: flip(centre), turn: back(turn) },
            Self::Scale { centre, factors } => Self::Scale { centre: flip(centre), factors },
            Self::Along { shift, way } => Self::Along { shift, way: way.map(flip) },
            Self::Normals(turn) => Self::Normals(back(turn)),
            Self::Put { to, axes } => Self::Put { to: flip(to), axes },
        }
    }

    /// Насколько далеко самая дальняя точка: нужно только упругости.
    fn reach(&self, points: impl Iterator<Item = [f32; 3]>) -> f32 {
        match self {
            Self::Elastic { centre, .. } => points.map(|p| Vec3::from(p).distance(*centre)).fold(0.0, f32::max),
            _ => 0.0,
        }
    }

    fn place(&self, p: [f32; 3], farthest: f32) -> [f32; 3] {
        let p = Vec3::from(p);
        match *self {
            Self::Move(delta) => p + delta,
            Self::Elastic { centre, power, delta } => {
                let share = if farthest > 0.0 { 1.0 - (p.distance(centre) / farthest).powf(power) } else { 1.0 };
                p + delta * share
            }
            Self::Rotate { centre, turn } => centre + turn * (p - centre),
            Self::Scale { centre, factors } => centre + (p - centre) * factors,
            Self::Along { shift, way } => p + way.unwrap_or_default() * shift,
            Self::Normals(_) => p,
            Self::Put { to, axes } => Vec3::select(axes.into(), to, p),
        }
        .into()
    }
}

type Place = (usize, [f32; 3], [f32; 3]);

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Taken {
    /// Номер, положение, нормаль.
    vertices: Vec<Place>,
    bones: Vec<(usize, [f32; 3])>,
    /// Номер, положение, поворот и размер.
    bodies: Vec<(Place, [f32; 3])>,
    joints: Vec<Place>,
    /// Анкер, его точка и её положение.
    anchors: Vec<(usize, usize, [f32; 3])>,
    /// Парное взятому с другой стороны: с ним делается то же зеркально.
    other: Option<Box<Taken>>,
}

impl Taken {
    /// Номера вершин, костей, тел и соединений; лишние пропускаются.
    pub fn new(pmx: &Pmx, [vertices, bones, bodies, joints]: [&[usize]; 4]) -> Self {
        Self {
            vertices: vertices.iter().filter_map(|&i| pmx.vertices.get(i).map(|v| (i, v.position, v.normal))).collect(),
            bones: bones.iter().filter_map(|&i| pmx.bones.get(i).map(|b| (i, b.position))).collect(),
            bodies: bodies.iter().filter_map(|&i| pmx.rigid_bodies.get(i).map(|b| ((i, b.position, b.rotation), b.size))).collect(),
            joints: joints.iter().filter_map(|&i| pmx.joints.get(i).map(|j| (i, j.position, j.rotation))).collect(),
            anchors: Vec::new(),
            other: None,
        }
    }

    /// Взять ещё и парное с другой стороны.
    pub fn with_opposite(mut self, pmx: &Pmx, lists: &crate::pairs::Lists) -> Self {
        self.other = Some(Box::new(Self::new(pmx, lists.each_ref().map(Vec::as_slice))));
        self
    }

    /// Взять ещё и точки анкеров. Отражения едут за своими анкерами, а закреплённые стоят.
    pub fn with_anchors(mut self, list: &[Anchor], points: impl IntoIterator<Item = (usize, usize)>) -> Self {
        let place = |(a, k): (usize, usize)| {
            let anchor = list.get(a).filter(|x| !x.fixed && !x.reflected && k < x.free_points())?;
            Some((a, k, anchor.points[k]))
        };
        self.anchors = points.into_iter().filter_map(place).collect();
        self
    }

    pub fn has_anchors(&self) -> bool {
        !self.anchors.is_empty()
    }

    pub fn apply_anchors(&self, list: &mut [Anchor], pull: &Pull) {
        let far = pull.reach(self.anchors.iter().map(|a| a.2));
        for &(a, k, position) in &self.anchors {
            if let Some(point) = list.get_mut(a).and_then(|x| x.points.get_mut(k)) {
                *point = pull.place(position, far);
            }
        }
        let mut touched: Vec<usize> = self.anchors.iter().map(|a| a.0).filter(|a| *a < list.len()).collect();
        touched.dedup();
        for a in touched {
            list[a].settle();
            anchors::follow(list, a);
        }
    }

    fn points(&self) -> impl Iterator<Item = Vec3> {
        let places = self.vertices.iter().chain(self.bodies.iter().map(|(place, _)| place)).chain(&self.joints);
        let bones = self.bones.iter().map(|(_, p)| *p);
        places.map(|(_, p, _)| *p).chain(bones).chain(self.anchors.iter().map(|a| a.2)).map(Vec3::from).filter(|p| p.is_finite())
    }

    /// Середина занятого объёма; `None`, если взять нечего.
    pub fn middle(&self) -> Option<Vec3> {
        let (low, high) = self.points().fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(l, h), p| (l.min(p), h.max(p)));
        low.is_finite().then(|| (low + high) * 0.5)
    }

    /// Среднее всех взятых точек.
    pub fn mean(&self) -> Option<Vec3> {
        let (sum, count) = self.points().fold((Vec3::ZERO, 0), |(sum, n), p| (sum + p, n + 1));
        (count > 0).then(|| sum / count as f32)
    }

    pub fn sections(&self) -> Sections {
        [
            (self.vertices.is_empty(), Sections::VERTICES),
            (self.bones.is_empty(), Sections::BONES),
            (self.bodies.is_empty(), Sections::BODIES),
            (self.joints.is_empty(), Sections::JOINTS),
        ]
        .into_iter()
        .filter(|(empty, _)| !empty)
        .fold(Sections::NONE, |all, (_, own)| all | own)
    }

    pub fn apply(&self, pmx: &mut Pmx, pull: &Pull) {
        self.apply_own(pmx, pull);
        if let Some(other) = &self.other {
            other.apply_own(pmx, &pull.reflected());
        }
    }

    fn apply_own(&self, pmx: &mut Pmx, pull: &Pull) {
        // Упругость считается у каждого вида объектов отдельно.
        let reach = |points: &mut dyn Iterator<Item = [f32; 3]>| pull.reach(points);
        let place = |p: [f32; 3], farthest: f32| pull.place(p, farthest);
        let turned = |r: [f32; 3]| match *pull {
            Pull::Rotate { turn, .. } => matrix_euler(Mat3::from_quat(turn) * euler_matrix(r)),
            _ => r,
        };
        let far = reach(&mut self.vertices.iter().map(|v| v.1));
        for (i, position, normal) in &self.vertices {
            let Some(vertex) = pmx.vertices.get_mut(*i) else { continue };
            vertex.position = match *pull {
                Pull::Along { shift, way: None } => (Vec3::from(*position) + Vec3::from(*normal) * shift).into(),
                _ => place(*position, far),
            };
            if let Pull::Rotate { turn, .. } | Pull::Normals(turn) = *pull {
                vertex.normal = (turn * Vec3::from(*normal)).into();
            }
        }
        let far = reach(&mut self.bones.iter().map(|b| b.1));
        for (i, position) in &self.bones {
            let Some(bone) = pmx.bones.get_mut(*i) else { continue };
            bone.position = place(*position, far);
        }
        let far = reach(&mut self.bodies.iter().map(|b| b.0.1));
        for ((i, position, rotation), size) in &self.bodies {
            let Some(body) = pmx.rigid_bodies.get_mut(*i) else { continue };
            (body.position, body.rotation) = (place(*position, far), turned(*rotation));
            // Размер тела меняет только равномерное растяжение: оси тела не совпадают с осями ручки.
            body.size = match *pull {
                Pull::Scale { factors, .. } if factors.x == factors.y && factors.y == factors.z => size.map(|s| s * factors.x),
                _ => *size,
            };
        }
        let far = reach(&mut self.joints.iter().map(|j| j.1));
        for (i, position, rotation) in &self.joints {
            let Some(joint) = pmx.joints.get_mut(*i) else { continue };
            (joint.position, joint.rotation) = (place(*position, far), turned(*rotation));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mmd_format::pmx::{Bone, Joint, RigidBody, Vertex};

    fn model() -> Pmx {
        let vertex = |x| Vertex { position: [x, 0.0, 0.0], normal: [1.0, 0.0, 0.0], ..Vertex::default() };
        Pmx {
            vertices: vec![vertex(0.0), vertex(2.0), vertex(4.0)],
            bones: vec![Bone { position: [0.0, 6.0, 0.0], tail_offset: [1.0, 0.0, 0.0], ..Bone::default() }],
            rigid_bodies: vec![RigidBody { position: [2.0, 0.0, 0.0], size: [1.0, 2.0, 3.0], ..RigidBody::default() }],
            joints: vec![Joint { position: [2.0, 2.0, 0.0], ..Joint::default() }],
            ..Pmx::default()
        }
    }

    #[test]
    fn everything_taken_turns_and_grows_about_one_centre() {
        let mut p = model();
        let taken = Taken::new(&p, [&[0, 1, 2, 99], &[0], &[0], &[0]]);
        assert_eq!(taken.middle(), Some(Vec3::new(2.0, 3.0, 0.0)));
        let turn = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
        taken.apply(&mut p, &Pull::Rotate { centre: Vec3::ZERO, turn });
        assert!(Vec3::from(p.vertices[1].position).distance(Vec3::Y * 2.0) < 1e-5);
        assert!(Vec3::from(p.vertices[1].normal).distance(Vec3::Y) < 1e-5);
        assert_eq!(p.bones[0].tail_offset, [1.0, 0.0, 0.0], "у кости меняется только место");
        assert!((p.rigid_bodies[0].rotation[2] - std::f32::consts::FRAC_PI_2).abs() < 1e-5);
        // Каждый шаг считается от захвата, а не от прошлого шага.
        taken.apply(&mut p, &Pull::Scale { centre: Vec3::ZERO, factors: Vec3::new(2.0, 1.0, 1.0) });
        assert_eq!((p.vertices[2].position, p.rigid_bodies[0].size), ([8.0, 0.0, 0.0], [1.0, 2.0, 3.0]));
        taken.apply(&mut p, &Pull::Scale { centre: Vec3::ZERO, factors: Vec3::splat(2.0) });
        assert_eq!(p.rigid_bodies[0].size, [2.0, 4.0, 6.0]);
        assert_eq!(Taken::new(&p, [&[]; 4]).middle(), None);
    }

    #[test]
    fn everything_taken_is_put_in_one_place_by_the_marked_axes() {
        let mut p = model();
        let mut list = vec![Anchor::new(anchors::Shape::Sphere, vec![[1.0, 1.0, 1.0], [2.0, 1.0, 1.0]])];
        let taken = Taken::new(&p, [&[1], &[0], &[0], &[0]]).with_anchors(&list, [(0, 0)]);
        let pull = Pull::Put { to: Vec3::new(7.0, 8.0, 9.0), axes: [true, false, true] };
        taken.apply(&mut p, &pull);
        taken.apply_anchors(&mut list, &pull);
        assert_eq!((p.vertices[1].position, p.bones[0].position), ([7.0, 0.0, 9.0], [7.0, 6.0, 9.0]));
        assert_eq!((p.rigid_bodies[0].position, p.joints[0].position), ([7.0, 0.0, 9.0], [7.0, 2.0, 9.0]));
        assert_eq!(list[0].points[0], [7.0, 1.0, 9.0]);
        assert_eq!(p.vertices[0].position, [0.0; 3]);
    }

    #[test]
    fn the_other_side_does_the_same_in_a_mirror() {
        let mut p = model();
        p.vertices[1].position = [-2.0, 0.0, 0.0];
        p.vertices[1].normal = [-1.0, 0.0, 0.0];
        p.vertices[0].position = [2.0, 0.0, 0.0];
        let start = p.clone();
        let taken = Taken::new(&p, [&[0], &[], &[], &[]]).with_opposite(&p, &[vec![1], vec![], vec![], vec![]]);
        let turn = Quat::from_euler(glam::EulerRot::XYZ, 0.3, 0.7, -0.4);
        for pull in [
            Pull::Move(Vec3::new(1.0, 2.0, 3.0)),
            Pull::Rotate { centre: Vec3::new(1.0, 1.0, 0.0), turn },
            Pull::Scale { centre: Vec3::X, factors: Vec3::new(2.0, 3.0, 4.0) },
            Pull::Along { shift: 0.5, way: None },
            Pull::Along { shift: 0.5, way: Some(Vec3::new(1.0, 1.0, 0.0)) },
            Pull::Normals(turn),
            Pull::Put { to: Vec3::new(3.0, 4.0, 5.0), axes: [true, false, true] },
        ] {
            let mut now = start.clone();
            taken.apply(&mut now, &pull);
            assert_ne!(now, start);
            for of in [|v: &Vertex| v.position, |v: &Vertex| v.normal] {
                let [a, b] = [0, 1].map(|i| Vec3::from(of(&now.vertices[i])));
                assert!((a * Vec3::new(-1.0, 1.0, 1.0)).distance(b) < 1e-5, "{pull:?}: {a} {b}");
            }
        }
    }

    #[test]
    fn elastic_move_fades_towards_the_farthest() {
        let mut p = model();
        let taken = Taken::new(&p, [&[0, 1, 2], &[0], &[], &[]]);
        taken.apply(&mut p, &Pull::Elastic { centre: Vec3::ZERO, power: 1.0, delta: Vec3::Y });
        assert_eq!([0, 1, 2].map(|i| p.vertices[i].position[1]), [1.0, 0.5, 0.0]);
        assert_eq!(p.bones[0].position, [0.0, 6.0, 0.0], "единственная кость и есть самая дальняя");
        taken.apply(&mut p, &Pull::Elastic { centre: Vec3::ZERO, power: 2.0, delta: Vec3::Y });
        assert_eq!(p.vertices[1].position[1], 0.75);
    }
}
