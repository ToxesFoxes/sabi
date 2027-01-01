//! Что стоит напротив: вершины, кости, тела и соединения по другую сторону
//! от плоскости X = 0. По этим парам правка повторяется зеркально.

use std::collections::{HashMap, HashSet};

use glam::Vec3;
use mmd_format::pmx::Pmx;

use crate::ops::mesh::other_side;

/// Точки, разложенные по клеткам со стороной `range`: рядом с местом — только соседние клетки.
struct Near<'a> {
    range: f32,
    points: &'a [[f32; 3]],
    cells: HashMap<[i64; 3], Vec<usize>>,
}

impl<'a> Near<'a> {
    fn new(points: &'a [[f32; 3]], range: f32) -> Self {
        let range = range.max(1e-6);
        let mut cells: HashMap<[i64; 3], Vec<usize>> = HashMap::new();
        for (i, p) in points.iter().enumerate() {
            cells.entry(p.map(|v| (v / range).floor() as i64)).or_default().push(i);
        }
        Self { range, points, cells }
    }

    /// Всё, что ближе `range` к зеркальному отражению точки.
    fn opposite(&self, [x, y, z]: [f32; 3]) -> impl Iterator<Item = (usize, f32)> {
        let place = Vec3::new(-x, y, z);
        let cell = place.to_array().map(|v| (v / self.range).floor() as i64);
        (0..27)
            .filter_map(move |k| self.cells.get(&[cell[0] + k % 3 - 1, cell[1] + k / 3 % 3 - 1, cell[2] + k / 9 - 1]))
            .flatten()
            .map(move |i| (*i, place.distance(self.points[*i].into())))
            .filter(|(_, far)| *far < self.range)
    }

    fn nearest(&self, point: [f32; 3], except: Option<usize>) -> Option<usize> {
        let found = self.opposite(point).filter(|(i, _)| Some(*i) != except);
        found.min_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0))).map(|(i, _)| i)
    }
}

/// Номера вершин, костей, тел и соединений.
pub type Lists = [Vec<usize>; 4];

fn places(pmx: &Pmx) -> [Vec<[f32; 3]>; 4] {
    [
        pmx.vertices.iter().map(|v| v.position).collect(),
        pmx.bones.iter().map(|b| b.position).collect(),
        pmx.rigid_bodies.iter().map(|b| b.position).collect(),
        pmx.joints.iter().map(|j| j.position).collect(),
    ]
}

/// Имя тела с другой стороны: «左» и «右» только в начале или в конце.
pub(crate) fn other_body(name: &str) -> Option<String> {
    let swap = |c: char| match c {
        '左' => Some('右'),
        '右' => Some('左'),
        _ => None,
    };
    let (first, last) = (name.chars().next()?, name.chars().next_back()?);
    match (swap(first), swap(last)) {
        (Some(side), _) => Some(format!("{side}{}", &name[first.len_utf8()..])),
        (_, Some(side)) => Some(format!("{}{side}", &name[..name.len() - last.len_utf8()])),
        _ => None,
    }
}

/// Пары, найденные один раз: они остаются парами, даже когда стороны разошлись.
#[derive(Clone, Debug, PartialEq)]
pub struct Pairs {
    of: [Vec<Option<usize>>; 4],
}

impl Pairs {
    /// Кости и тела ищутся сначала по имени, остальное — по месту не дальше `range`.
    pub fn new(pmx: &Pmx, range: f32) -> Self {
        fn named(name: Option<String>, places: &HashMap<&str, usize>) -> Option<usize> {
            places.get(name?.as_str()).copied()
        }
        fn table<'a>(names: impl DoubleEndedIterator<Item = &'a str> + ExactSizeIterator) -> HashMap<&'a str, usize> {
            // Из одинаковых имён остаётся первое.
            names.enumerate().rev().map(|(i, name)| (name, i)).collect()
        }
        let points = places(pmx);
        let near = [0, 1, 2, 3].map(|kind: usize| Near::new(&points[kind], range));
        let at = |kind: usize, i: usize| near[kind].nearest(points[kind][i], (kind > 0).then_some(i));
        let bones = table(pmx.bones.iter().map(|b| b.name.as_str()));
        let bodies = table(pmx.rigid_bodies.iter().map(|b| b.name.as_str()));
        Self {
            of: [
                (0..points[0].len()).map(|i| at(0, i)).collect(),
                pmx.bones.iter().enumerate().map(|(i, b)| named(other_side(&b.name), &bones).or_else(|| at(1, i))).collect(),
                pmx.rigid_bodies.iter().enumerate().map(|(i, b)| named(other_body(&b.name), &bodies).or_else(|| at(2, i))).collect(),
                (0..points[3].len()).map(|i| at(3, i)).collect(),
            ],
        }
    }

    /// Не изменилось ли с тех пор число объектов.
    pub fn fit(&self, pmx: &Pmx) -> bool {
        self.of.each_ref().map(Vec::len) == [pmx.vertices.len(), pmx.bones.len(), pmx.rigid_bodies.len(), pmx.joints.len()]
    }

    /// Парное этим объектам, кроме них самих: выбранное с обеих сторон и стоящее посередине едет за мышью. (В PMX
    /// Editor отражённая правка ложилась и на выбранное, и оно ехало по X навстречу мыши: это его ошибка.)
    pub fn opposite(&self, own: [&[usize]; 4]) -> Lists {
        [0, 1, 2, 3].map(|kind: usize| {
            let mut seen: HashSet<usize> = own[kind].iter().copied().collect();
            let pairs = own[kind].iter().filter_map(|i| self.of[kind].get(*i).copied().flatten());
            pairs.filter(|i| seen.insert(*i)).collect()
        })
    }
}

/// Всё, что стоит напротив этих объектов не дальше `range`; имена не важны.
pub fn region(pmx: &Pmx, own: [&[usize]; 4], range: f32) -> Lists {
    let points = places(pmx);
    [0, 1, 2, 3].map(|kind: usize| {
        if own[kind].is_empty() {
            return Vec::new();
        }
        let near = Near::new(&points[kind], range);
        let mut seen: HashSet<usize> = own[kind].iter().copied().collect();
        let places = own[kind].iter().filter_map(|i| points[kind].get(*i));
        places.flat_map(|p| near.opposite(*p)).map(|(i, _)| i).filter(|i| seen.insert(*i)).collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use mmd_format::pmx::{Bone, RigidBody, Vertex};

    fn model() -> Pmx {
        let vertex = |x: f32| Vertex { position: [x, 1.0, 0.0], ..Vertex::default() };
        let bone = |name: &str, x: f32| Bone { name: name.into(), position: [x, 0.0, 0.0], ..Bone::default() };
        let body = |name: &str, x: f32| RigidBody { name: name.into(), position: [x, 0.0, 0.0], ..RigidBody::default() };
        Pmx {
            vertices: [1.0, -1.004, -1.001, 0.0, 5.0].map(vertex).to_vec(),
            bones: vec![bone("左腕", 1.0), bone("右腕", -3.0), bone("a", 2.0), bone("b", -2.0)],
            rigid_bodies: vec![body("腕左", 1.0), body("腕右", -7.0), body("x", 0.0)],
            ..Pmx::default()
        }
    }

    #[test]
    fn pairs_go_by_name_then_by_place() {
        let p = model();
        let pairs = Pairs::new(&p, 0.01);
        assert!(pairs.fit(&p));
        let found = pairs.opposite([&[0, 3, 4], &[0, 2], &[0, 2], &[]]);
        assert_eq!(found, [vec![2], vec![1, 3], vec![1], vec![]], "вершина посередине отражения не получает");
        assert_eq!(pairs.opposite([&[0, 2, 4], &[], &[], &[]])[0], [0; 0], "выбраны обе стороны");
        assert!(!pairs.fit(&Pmx::default()));
    }

    #[test]
    fn region_takes_everything_near() {
        let mut found = region(&model(), [&[0], &[0], &[], &[]], 0.01);
        found[0].sort_unstable();
        assert_eq!(found, [vec![1, 2], vec![], vec![], vec![]]);
    }
}
