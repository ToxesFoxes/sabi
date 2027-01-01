//! Веса вершин по анкерам, в которые они попали.

use std::collections::HashMap;

use glam::Vec3;
use mmd_format::pmx::{Pmx, Skinning};

use super::{Anchor, CUBE, Guide, Mode, Shape, allowed, at, bone_way, material_vertices};
use crate::{ops::shape, weights};

/// Чем анкер меряет удалённость вершины от своего края.
struct Measure<'a> {
    anchor: &'a Anchor,
    /// Направление кости; у цилиндра и капсулы — их собственная ось.
    way: Vec3,
    /// Два края вдоль оси: точка и нормаль плоскости. У куба это грани, которые ось протыкает.
    ends: Option<[(Vec3, Vec3); 2]>,
}

impl<'a> Measure<'a> {
    fn new(pmx: &Pmx, anchor: &'a Anchor) -> Self {
        let point = |n: usize| at(anchor.points[n]);
        let bone = usize::try_from(anchor.bone).ok().filter(|b| *b < pmx.bones.len());
        let own_way = |bone: usize| {
            let way = bone_way(pmx, bone);
            let above = usize::try_from(pmx.bones[bone].parent).ok().and_then(|p| pmx.bones.get(p));
            let from_parent = above.map_or(Vec3::ZERO, |p| at(pmx.bones[bone].position) - at(p.position));
            (if way == Vec3::ZERO { from_parent } else { way }).normalize_or_zero()
        };
        let way = match anchor.shape {
            Shape::Cube | Shape::Sphere => bone.map_or(Vec3::ZERO, own_way),
            Shape::Cylinder | Shape::Capsule => (point(1) - point(0)).normalize_or_zero(),
        };
        let ends = match anchor.shape {
            _ if way == Vec3::ZERO => None,
            Shape::Cube => {
                let from = bone.map_or(Vec3::ZERO, |b| at(pmx.bones[b].position));
                pierced(anchor, from, way)
            }
            Shape::Sphere => Some([(point(0) + way * anchor.radius, way), (point(0) - way * anchor.radius, way)]),
            Shape::Cylinder => Some([(point(0), way), (point(1), way)]),
            Shape::Capsule => Some([(point(0) - way * anchor.radius, way), (point(1) + way * anchor.radius, way)]),
        };
        Self { anchor, way, ends }
    }

    fn middle(&self) -> Vec3 {
        match (self.ends, self.anchor.shape) {
            (_, Shape::Sphere) => at(self.anchor.points[0]),
            (Some([a, b]), _) if self.anchor.guide == Guide::Axis => (a.0 + b.0) * 0.5,
            (_, Shape::Cube) => self.anchor.points.iter().map(|p| at(*p)).sum::<Vec3>() / 8.0,
            _ => (at(self.anchor.points[0]) + at(self.anchor.points[1])) * 0.5,
        }
    }

    /// Край, обращённый к соседнему анкеру.
    fn end_towards(&self, other: &Measure) -> Option<(Vec3, Vec3)> {
        let [a, b] = self.ends?;
        let to = other.middle();
        Some(if a.0.distance_squared(to) <= b.0.distance_squared(to) { a } else { b })
    }

    /// Удалённость точки от края, обращённого к соседу. `None` — по этому анкеру её не измерить.
    fn value(&self, p: Vec3, other: &Measure) -> Option<f32> {
        let point = |n: usize| at(self.anchor.points[n]);
        match self.anchor.guide {
            Guide::None => Some(1.0),
            Guide::Axis => {
                let (end, normal) = self.end_towards(other)?;
                // Расстояние до края вдоль оси.
                let slope = normal.dot(self.way);
                (slope.abs() > 1e-6).then(|| (normal.dot(end - p) / slope).abs())
            }
            Guide::Distance => Some(match self.anchor.shape {
                Shape::Cube => {
                    let far = |t: &[usize; 3]| {
                        let [a, b, c] = t.map(point);
                        (b - a).cross(c - a).normalize_or_zero().dot(p - (a + b + c) / 3.0).abs()
                    };
                    CUBE.iter().map(far).fold(f32::INFINITY, f32::min)
                }
                Shape::Sphere => (self.anchor.radius - point(0).distance(p)).max(0.0),
                Shape::Cylinder | Shape::Capsule => self.ends?.iter().map(|(end, _)| end.distance(p)).fold(f32::INFINITY, f32::min),
            }),
        }
    }

    /// Точка края для SDEF: у куба — где ось чужой кости протыкает грань.
    fn sdef_point(&self, other: &Measure, from: Vec3, way: Vec3) -> Option<Vec3> {
        let (end, normal) = self.end_towards(other)?;
        match self.anchor.shape {
            Shape::Cube => {
                let slope = normal.dot(way);
                (slope.abs() > 1e-9).then(|| from + way * (normal.dot(end - from) / slope))
            }
            Shape::Sphere => {
                let middle = at(self.anchor.points[0]);
                Some(middle + way.normalize_or_zero() * self.anchor.radius * (end - middle).dot(self.way).signum())
            }
            Shape::Cylinder | Shape::Capsule => Some(end),
        }
    }
}

/// Две грани куба, которые протыкает прямая: середина и нормаль задетого треугольника каждой.
///
/// Ось через середину грани задевает оба её треугольника или по ошибке округления ни одного. PMX Editor
/// в таком случае терял второй край, и веса выходили случайными; здесь берутся две разные грани.
fn pierced(anchor: &Anchor, from: Vec3, way: Vec3) -> Option<[(Vec3, Vec3); 2]> {
    let through = |slack: f64| {
        let mut out: Vec<(Vec3, Vec3)> = Vec::new();
        for triangle in CUBE {
            let [a, b, c] = triangle.map(|n| at(anchor.points[n]));
            let normal = (b - a).cross(c - a).normalize_or_zero();
            let same =
                |(place, own): &(Vec3, Vec3)| own.dot(normal).abs() > 0.9999 && normal.dot(*place - a).abs() < 1e-3 * (b - a).length();
            let hit = crosses(from, way, [a, b, c], slack) || crosses(from, -way, [a, b, c], slack);
            if hit && !out.iter().any(same) {
                out.push(((a + b + c) / 3.0, normal));
            }
        }
        out
    };
    let mut hits = through(0.0);
    if hits.len() < 2 {
        hits = through(1e-4);
    }
    let first = *hits.first()?;
    Some([first, *hits.get(1).unwrap_or(&first)])
}

/// Задевает ли треугольник луч; `slack` — допуск у самого края в долях треугольника.
fn crosses(from: Vec3, way: Vec3, [a, b, c]: [Vec3; 3], slack: f64) -> bool {
    let cross = |a: Vec3, b: Vec3| a.as_dvec3().cross(b.as_dvec3()).as_vec3();
    let dot = |a: Vec3, b: Vec3| a.as_dvec3().dot(b.as_dvec3());
    let (one, two) = (b - a, c - a);
    let across = cross(way, two);
    let slope = dot(one, across);
    if slope.abs() <= 1e-9 {
        return false;
    }
    let left = from - a;
    let side = cross(left, one);
    let (u, v) = (dot(left, across) / slope, dot(way, side) / slope);
    u >= -slack && v >= -slack && u + v <= 1.0 + slack && dot(two, side) / slope >= 0.0
}

/// Анкеры каждой вершины: сначала `chosen`, затем остальные, которые задевают те же вершины.
fn owners(pmx: &Pmx, list: &[Anchor], chosen: &[usize]) -> Vec<Vec<usize>> {
    let by_material = material_vertices(pmx);
    let mut out: Vec<Vec<usize>> = vec![Vec::new(); pmx.vertices.len()];
    let rest = (0..list.len()).filter(|n| !chosen.contains(n));
    let mut first = vec![false; pmx.vertices.len()];
    for (turn, index) in chosen.iter().copied().map(|n| (0, n)).chain(rest.map(|n| (1, n))) {
        let Some(anchor) = list.get(index).filter(|a| a.weighs) else { continue };
        let key = anchor.parent.filter(|p| *p < list.len()).unwrap_or(index);
        let allowed = allowed(pmx, list, index, &by_material);
        for (v, own) in out.iter_mut().enumerate() {
            let wanted = allowed[v] && (turn == 0 || first[v]);
            if wanted && !own.contains(&key) && anchor.contains(at(pmx.vertices[v].position)) {
                own.push(key);
                first[v] |= turn == 0;
            }
        }
    }
    // У одной кости бывает несколько анкеров: считается первый.
    for own in &mut out {
        let mut bones: Vec<i32> = Vec::new();
        own.retain(|n| {
            let bone = list[*n].bone;
            let fresh = bone < 0 || !bones.contains(&bone);
            bones.push(bone);
            fresh
        });
    }
    out
}

fn kind(modes: &[Mode]) -> Mode {
    let all = |mode: Mode| modes.iter().all(|m| *m == mode);
    let any = |mode: Mode| modes.contains(&mode);
    match modes.len() {
        0 | 1 => Mode::Bdef1,
        2 if all(Mode::Sdef) => Mode::Sdef,
        _ if any(Mode::Bdef1) => Mode::Bdef1,
        _ if all(Mode::Qdef) => Mode::Qdef,
        2 => Mode::Bdef2,
        _ if any(Mode::Bdef2) || any(Mode::Sdef) => Mode::Bdef2,
        _ => Mode::Bdef4,
    }
}

/// Привязка по списку «кость, вес».
fn bound(kind: Mode, pairs: &[(i32, f32)]) -> Skinning {
    match (kind, pairs) {
        (_, []) => Skinning::Bdef1 { bone: 0 },
        (_, [(bone, _)]) => Skinning::Bdef1 { bone: *bone },
        (Mode::Bdef4 | Mode::Qdef, many) => {
            let (mut bones, mut shares) = ([many[0].0; 4], [0.0; 4]);
            many.iter().take(4).enumerate().for_each(|(n, (b, w))| (bones[n], shares[n]) = (*b, *w));
            if kind == Mode::Qdef { Skinning::Qdef { bones, weights: shares } } else { Skinning::Bdef4 { bones, weights: shares } }
        }
        (_, [a, b, ..]) => Skinning::Bdef2 { bones: [a.0, b.0], weight: a.1 },
    }
}

/// Раздать веса вершинам внутри анкеров `chosen`; с `classic` точки SDEF ставятся по правилам PMX Editor.
/// Возвращает число изменённых вершин.
pub fn apply(pmx: &mut Pmx, list: &[Anchor], chosen: &[usize], classic: bool) -> usize {
    let owners = owners(pmx, list, chosen);
    let measures: Vec<Measure> = list.iter().map(|a| Measure::new(pmx, a)).collect();
    let bone = |n: usize| list[n].bone.max(0);
    let mut made: Vec<(usize, Skinning)> = Vec::new();
    // Вершины, у которых точки SDEF считаются по всей их группе.
    let mut grouped: Vec<usize> = Vec::new();
    // Один анкер с направлением и один без: вес зависит от всех их общих вершин.
    let mut mixed: Vec<(usize, usize, usize, f32)> = Vec::new();
    for (v, own) in owners.iter().enumerate().filter(|(_, own)| !own.is_empty()) {
        let place = at(pmx.vertices[v].position);
        let single = own.iter().find(|n| list[**n].mode == Mode::Bdef1).or((own.len() == 1).then_some(&own[0]));
        if let Some(only) = single {
            made.push((v, Skinning::Bdef1 { bone: bone(*only) }));
            continue;
        }
        let kind = kind(&own.iter().map(|n| list[*n].mode).collect::<Vec<_>>());
        let slots = if matches!(kind, Mode::Bdef4 | Mode::Qdef) { own.len().min(4) } else { 2 };
        let free = own.iter().find(|n| list[**n].guide == Guide::None);
        let guided = own.iter().find(|n| list[**n].guide != Guide::None);
        match (guided, free) {
            (Some(&guided), Some(&free)) => {
                if let Some(value) = measures[guided].value(place, &measures[free]) {
                    mixed.push((v, guided, free, value));
                }
            }
            (None, _) => {
                let pairs: Vec<(i32, f32)> = own[..slots].iter().map(|n| (bone(*n), 1.0 / slots as f32)).collect();
                made.push((v, bound(kind, &pairs)));
            }
            (Some(_), None) => {
                let near = |n: usize| if n == 0 { &measures[own[1]] } else { &measures[own[0]] };
                let values: Option<Vec<f32>> = own.iter().enumerate().map(|(n, a)| measures[*a].value(place, near(n))).collect();
                let Some(mut values) = values else { continue };
                if values.len() > slots {
                    values.sort_by(f32::total_cmp);
                }
                let sum: f32 = values[..slots].iter().sum();
                let share = |n: usize| if sum > 0.0 { values[n] / sum } else { 1.0 / slots as f32 };
                let pairs: Vec<(i32, f32)> = (0..slots).map(|n| (bone(own[n]), share(n))).collect();
                let points = (kind == Mode::Sdef).then(|| sdef(pmx, &measures[own[0]], &measures[own[1]], place)).flatten();
                made.push((
                    v,
                    match points {
                        Some([c, r0, r1]) => Skinning::Sdef {
                            bones: [pairs[0].0, pairs[1].0],
                            weight: pairs[0].1,
                            c: c.into(),
                            r0: r0.into(),
                            r1: r1.into(),
                        },
                        None => bound(kind, &pairs),
                    },
                ));
                if kind == Mode::Sdef && points.is_none() {
                    grouped.push(v);
                }
            }
        }
    }
    let mut limits: HashMap<(usize, usize), (f32, f32)> = HashMap::new();
    for (_, guided, free, value) in &mixed {
        let own = limits.entry((*guided, *free)).or_insert((*value, *value));
        *own = (own.0.min(*value), own.1.max(*value));
    }
    for (v, guided, free, value) in mixed {
        let (low, high) = limits[&(guided, free)];
        let share = if high > low { 1.0 - ((high - value) / (high - low)).clamp(0.0, 1.0) } else { 0.5 };
        made.push((v, bound(Mode::Bdef2, &[(bone(guided), share), (bone(free), 1.0 - share)])));
        if list[guided].mode == Mode::Sdef {
            grouped.push(v);
        }
    }
    let before: Vec<Skinning> = pmx.vertices.iter().map(|v| v.skinning).collect();
    made.into_iter().for_each(|(v, skinning)| pmx.vertices[v].skinning = skinning);
    if classic {
        shape::to_sdef_classic(pmx, &grouped);
    } else {
        shape::to_sdef(pmx, &grouped);
    }
    for vertex in &mut pmx.vertices {
        // QDEF остаётся QDEF и с двумя костями.
        if !matches!(vertex.skinning, Skinning::Qdef { .. }) || weights::influences(&vertex.skinning).len() < 2 {
            vertex.skinning = weights::normalize(&vertex.skinning);
        }
    }
    pmx.vertices.iter().zip(before).filter(|(v, old)| v.skinning != *old).count()
}

/// Точки C, R0 и R1, если оба анкера направлены вдоль оси.
fn sdef(pmx: &Pmx, a: &Measure, b: &Measure, place: Vec3) -> Option<[Vec3; 3]> {
    let bone = |m: &Measure| usize::try_from(m.anchor.bone).ok().filter(|b| *b < pmx.bones.len());
    let (first, second) = (bone(a)?, bone(b)?);
    let (from, to) = (at(pmx.bones[first].position), at(pmx.bones[second].position));
    if a.anchor.guide != Guide::Axis || b.anchor.guide != Guide::Axis {
        return None;
    }
    let r0 = b.sdef_point(a, from, bone_way(pmx, first))?;
    let r1 = a.sdef_point(b, to, bone_way(pmx, second))?;
    let axis = (to - from).normalize_or_zero();
    Some([from + axis * axis.dot(place - from), r0, r1])
}
