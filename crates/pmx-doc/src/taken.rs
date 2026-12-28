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
}

impl Pull {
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
        }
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
            vertex.position = place(*position, far);
            if let Pull::Rotate { turn, .. } = *pull {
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
