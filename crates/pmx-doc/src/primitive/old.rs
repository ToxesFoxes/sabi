//! Фигуры прежнего вида: те же вершины и грани, что PMX Editor получал от Direct3D (`D3DXCreateBox`,
//! `D3DXCreateSphere`, `D3DXCreateCylinder`, `D3DXCreateTorus`, `D3DXCreateText`), и те же свойства нового.
//!
//! Координаты и порядок сверены с самой `d3dx9_43.dll`: ось круглых фигур — Z, развёртка есть только у плоскости.

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use glam::{Vec2, Vec3};
use mmd_format::pmx::*;

use super::text::{Fill, Glyph};
use super::{Created, Figure, Shape, add_faces, add_vertices};

/// Больше вершин фигуре не дать: на такую не хватило бы памяти.
const MOST: usize = 10_000_000;

/// Готовая сетка и тело к ней; места — относительно начала фигуры.
#[derive(Default)]
pub struct Blank {
    shape: Shape,
    /// У верёвки тела не бывает.
    body: Option<RigidBody>,
    /// Длина верёвки: у неё свой материал, мягкое тело, а кость стоит на верхнем конце.
    rope: Option<f32>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Options {
    /// Имена нового материала, кости, тела и мягкого тела. Повторы разрешены.
    pub names: [String; 4],
    pub position: [f32; 3],
    /// Материал, в который встают грани; `None` — новый.
    pub material: Option<usize>,
    /// Рисовать контур нового материала.
    pub edge: bool,
    pub bone: bool,
    pub body: bool,
    /// Мягкое тело; бывает только у верёвки.
    pub soft: bool,
}

/// Точка `n` из `count` на круге: первая смотрит вверх, дальше по часовой стрелке.
fn round(n: usize, count: usize) -> Vec3 {
    let (sin, cos) = (n as f32 / count as f32 * TAU).sin_cos();
    Vec3::new(sin, cos, 0.0)
}

fn body(shape: BodyShape, size: [f32; 3], rotation: [f32; 3]) -> Option<RigidBody> {
    Some(RigidBody { shape, size, rotation, mode: BodyMode::Dynamic, ..RigidBody::default() })
}

impl Shape {
    fn point(&mut self, place: Vec3, normal: Vec3) {
        self.points.push((place, normal, [0.0; 2]));
    }
}

/// Плоскость в осях `facing`: 0 — X-Y, 1 — X-Z, 2 — Y-Z.
fn plane((width, height): (f32, f32), (columns, rows): (usize, usize), facing: usize, uv: bool) -> Blank {
    let mut s = Shape::default();
    let normal = [Vec3::NEG_Z, Vec3::Y, Vec3::X][facing.min(2)];
    for row in 0..=rows {
        for column in 0..=columns {
            let (u, v) = (column as f32 / columns as f32, row as f32 / rows as f32);
            let (x, y) = (width * (2.0 * u - 1.0), height * (1.0 - 2.0 * v));
            let place = match facing {
                0 => Vec3::new(x, y, 0.0),
                1 => Vec3::new(x, 0.0, y),
                _ => Vec3::new(0.0, y, x),
            };
            s.points.push((place, normal, if uv { [u, v] } else { [0.0; 2] }));
        }
    }
    let width_points = columns as u32 + 1;
    for row in 0..rows as u32 {
        for column in 0..columns as u32 {
            let a = row * width_points + column;
            let b = a + width_points;
            s.faces.extend([a, a + 1, b, a + 1, b + 1, b]);
        }
    }
    let turn = [[0.0; 3], [FRAC_PI_2, 0.0, 0.0], [0.0, FRAC_PI_2, 0.0]][facing.min(2)];
    Blank { shape: s, body: body(BodyShape::Box, [width, height, 0.2], turn), rope: None }
}

fn cube(size: [f32; 3]) -> Blank {
    let mut s = Shape::default();
    let half = Vec3::from(size) * 0.5;
    // Нормаль стороны и два её края: углы идут от «минус-минус» вокруг.
    for (normal, a, b) in [
        (Vec3::NEG_X, Vec3::Y, Vec3::Z),
        (Vec3::Y, Vec3::X, Vec3::Z),
        (Vec3::X, Vec3::NEG_Y, Vec3::Z),
        (Vec3::NEG_Y, Vec3::X, Vec3::NEG_Z),
        (Vec3::Z, Vec3::Y, Vec3::X),
        (Vec3::NEG_Z, Vec3::X, Vec3::Y),
    ] {
        let base = s.points.len() as u32;
        for (p, q) in [(-1.0, -1.0), (-1.0, 1.0), (1.0, 1.0), (1.0, -1.0)] {
            s.point((normal + a * p + b * q) * half, normal);
        }
        s.faces.extend([0, 1, 2, 2, 3, 0].map(|i| base + i));
    }
    Blank { shape: s, body: body(BodyShape::Box, half.into(), [0.0; 3]), rope: None }
}

fn sphere(radius: f32, slices: usize, stacks: usize) -> Blank {
    let mut s = Shape::default();
    s.point(Vec3::Z * radius, Vec3::Z);
    for stack in 1..stacks {
        let (sin, cos) = (stack as f32 / stacks as f32 * PI).sin_cos();
        for slice in 0..slices {
            let normal = round(slice, slices) * sin + Vec3::Z * cos;
            s.point(normal * radius, normal);
        }
    }
    s.point(Vec3::NEG_Z * radius, Vec3::NEG_Z);
    let (count, last) = (slices as u32, s.points.len() as u32 - 1);
    let next = |i: u32| (i + 1) % count;
    (0..count).for_each(|i| s.faces.extend([0, 1 + next(i), 1 + i]));
    for ring in 0..stacks as u32 - 2 {
        let (a, b) = (1 + ring * count, 1 + (ring + 1) * count);
        (0..count).for_each(|i| s.faces.extend([a + i, a + next(i), b + i, a + next(i), b + next(i), b + i]));
    }
    (0..count).for_each(|i| s.faces.extend([last - count + i, last - count + next(i), last]));
    Blank { shape: s, body: body(BodyShape::Sphere, [radius, 0.0, 0.0], [0.0; 3]), rope: None }
}

/// Цилиндр вдоль Z: `first` — радиус у конца с меньшим Z.
fn cylinder((first, second): (f32, f32), length: f32, slices: usize, stacks: usize) -> Blank {
    let mut s = Shape::default();
    let (low, high) = (Vec3::NEG_Z * length * 0.5, Vec3::Z * length * 0.5);
    s.point(low, Vec3::NEG_Z);
    (0..slices).for_each(|i| s.point(round(i, slices) * first + low, Vec3::NEG_Z));
    for stack in 0..=stacks {
        let t = stack as f32 / stacks as f32;
        for i in 0..slices {
            let side = round(i, slices);
            let normal = (side * length + Vec3::Z * (first - second)).normalize_or(side);
            s.point(side * (first + (second - first) * t) + low.lerp(high, t), normal);
        }
    }
    (0..slices).for_each(|i| s.point(round(i, slices) * second + high, Vec3::Z));
    s.point(high, Vec3::Z);
    let (count, last) = (slices as u32, s.points.len() as u32 - 1);
    let next = |i: u32| (i + 1) % count;
    (0..count).for_each(|i| s.faces.extend([0, 1 + i, 1 + next(i)]));
    for ring in 1..=stacks as u32 {
        let (a, b) = (1 + ring * count, 1 + (ring + 1) * count);
        (0..count).for_each(|i| s.faces.extend([a + i, b + i, a + next(i), a + next(i), b + i, b + next(i)]));
    }
    (0..count).for_each(|i| s.faces.extend([last - count + i, last, last - count + next(i)]));
    let body = body(BodyShape::Capsule, [first.max(second), length, 0.0], [FRAC_PI_2, 0.0, 0.0]);
    Blank { shape: s, body, rope: None }
}

/// Тор в плоскости XY: `thick` — радиус самого кольца, `wide` — расстояние от середины до его оси.
fn torus(thick: f32, wide: f32, sides: usize, rings: usize) -> Blank {
    let mut s = Shape::default();
    for ring in 0..rings {
        let (sin, cos) = (ring as f32 / rings as f32 * TAU).sin_cos();
        let out = Vec3::new(cos, -sin, 0.0);
        for side in 0..sides {
            let (sin, cos) = (side as f32 / sides as f32 * TAU).sin_cos();
            let normal = out * cos + Vec3::Z * sin;
            s.point(out * wide + normal * thick, normal);
        }
    }
    let (sides, rings) = (sides as u32, rings as u32);
    for ring in 0..rings {
        let (a, b) = (ring * sides, (ring + 1) % rings * sides);
        for side in 0..sides {
            let next = (side + 1) % sides;
            s.faces.extend([a + side, a + next, b + side, b + side, a + next, b + next]);
        }
    }
    Blank { shape: s, body: body(BodyShape::Sphere, [thick + wide, 0.0, 0.0], [0.0; 3]), rope: None }
}

/// Верёвка: вершины одна под другой, грани между ними вырождены в отрезки.
fn rope(length: f32, segments: usize) -> Blank {
    let mut s = Shape::default();
    (0..=segments).for_each(|n| s.point(Vec3::Y * (length - length * n as f32 / segments.max(1) as f32), Vec3::Y));
    (0..segments as u32).for_each(|n| s.faces.extend([n, n + 1, n]));
    Blank { shape: s, body: None, rope: Some(length) }
}

/// Сетка фигуры. `facing` и `uv` — плоскость, в которой лежит плоскость, и нужна ли ей развёртка.
/// `None` — столько вершин не уместить.
pub fn figure(figure: &Figure, facing: usize, uv: bool) -> Option<Blank> {
    let few = |a: usize, b: usize| a.saturating_add(3).checked_mul(b.saturating_add(3)).is_some_and(|n| n <= MOST);
    Some(match *figure {
        Figure::Plane { width, height, columns, rows } if few(columns, rows) => {
            plane((width / 2.0, height / 2.0), (columns.max(1), rows.max(1)), facing, uv)
        }
        Figure::Cube { size } => cube(size),
        Figure::Sphere { radius, slices, stacks } if few(slices, stacks) => sphere(radius, slices.max(3), stacks.max(3)),
        Figure::Cylinder { bottom, top, height, slices, stacks } if few(slices, stacks) => {
            cylinder((bottom, top), height, slices.max(3), stacks.max(3))
        }
        Figure::Torus { inner, outer, sides, rings } if few(sides, rings) => torus(inner, outer, sides.max(3), rings.max(3)),
        Figure::Rope { length, segments } if few(segments, 1) => rope(length, segments),
        _ => return None,
    })
}

// ───────────────────────────── буквы ─────────────────────────────

/// Чем кончается отрезок контура: от этого зависят нормали стенки.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Joint {
    Corner,
    /// Здесь прямая переходит в кривую.
    Start,
    Middle,
    /// Здесь кривая переходит в прямую.
    End,
}

/// Кривая грубее этого не бывает, какое отклонение ни задай.
const COARSEST: f32 = 0.035;

/// Продолжает ли `to` направление, в котором пришли в последнюю точку: тогда эта точка лишняя.
fn merge(points: &mut Vec<(Vec2, Joint)>, at: usize, to: Vec2, curve: bool) {
    if curve {
        points[at].1 = if points[at].1 == Joint::Corner { Joint::Start } else { Joint::Middle };
    }
    if points.len() < 2 {
        return;
    }
    let before = (at + points.len() - 1) % points.len();
    let (from, (here, kind)) = (points[before].0, points[at]);
    let straight = (here - from).normalize_or_zero().dot((to - here).normalize_or_zero());
    if straight > 0.5f32.to_radians().cos() {
        if kind == Joint::End {
            points[before].1 = Joint::End;
        }
        if curve && points[before].1 == Joint::End {
            points[before].1 = Joint::Middle;
        }
        points.remove(at);
    }
}

/// Разбить кривую: от каждого куска, который отклоняется меньше `limit`, остаётся его опорная точка.
fn bend(points: &mut Vec<(Vec2, Joint)>, [a, b, c]: [Vec2; 3], limit: f32, depth: usize) {
    let (left, right) = ((a + b) * 0.5, (b + c) * 0.5);
    let middle = (left + right) * 0.5;
    if depth == 0 || middle.distance(b) < limit {
        points.push((b, Joint::Middle));
    } else {
        bend(points, [a, left, middle], limit, depth - 1);
        bend(points, [middle, right, c], limit, depth - 1);
    }
}

fn contour(start: Vec2, steps: &[(Option<Vec2>, Vec2)], limit: f32) -> Vec<(Vec2, Joint)> {
    let mut points = vec![(start, Joint::Corner)];
    let mut last = start;
    for &(control, to) in steps.iter().filter(|(control, to)| control.is_some() || *to != start) {
        if control.is_none() && to == last {
            continue;
        }
        let end = points.len() - 1;
        merge(&mut points, end, control.unwrap_or(to), control.is_some());
        match control {
            Some(control) => {
                bend(&mut points, [last, control, to], limit, 12);
                points.push((to, Joint::End));
            }
            None => points.push((to, Joint::Corner)),
        }
        last = to;
    }
    if points.len() > 1 && points[points.len() - 1].0 == start {
        let closing = points.pop().map(|p| p.1);
        if closing == Some(Joint::End) {
            points[0].1 = if points[0].1 == Joint::Start { Joint::Middle } else { Joint::End };
        }
    }
    if points.len() > 2 {
        let next = points[1].0;
        merge(&mut points, 0, next, false);
        let (end, next) = (points.len() - 1, points[0].0);
        merge(&mut points, end, next, false);
    }
    points
}

/// Стенка вдоль контура: `side` — в какую сторону от хода она смотрит.
fn wall(s: &mut Shape, points: &[(Vec2, Joint)], side: f32, depth: f32) {
    let count = points.len();
    let across = |n: usize| (points[(n + 1) % count].0 - points[n % count].0).perp() * side;
    let mut pair = |place: Vec2, normal: Vec2| {
        let first = s.points.len() as u32;
        let normal = normal.normalize_or_zero().extend(0.0);
        s.point(place.extend(0.0), normal);
        s.point(place.extend(-depth), normal);
        first
    };
    let mut quads = Vec::with_capacity(count);
    let mut from = 0;
    for n in 0..=count {
        let (place, joint) = points[n % count];
        let (before, after) = (across(n + count - 1), across(n));
        let turn = before.normalize_or_zero().dot(after.normalize_or_zero());
        let gentle = turn > std::f32::consts::FRAC_1_SQRT_2;
        let (into, out) = match joint {
            // Длинный отрезок тянет нормаль к себе сильнее короткого.
            Joint::Middle if turn >= -1e-4 => {
                let one = pair(place, before + after);
                (one, one)
            }
            joint => {
                let (a, b) = match joint {
                    Joint::End if gentle => (after, after),
                    Joint::Start if gentle => (before, before),
                    _ => (before, after),
                };
                let into = if n > 0 { pair(place, a) } else { 0 };
                (into, if n < count { pair(place, b) } else { 0 })
            }
        };
        if n > 0 {
            quads.push([from, into]);
        }
        from = out;
    }
    for [a, b] in quads {
        s.face([a, b, a + 1]);
        s.face([b, b + 1, a + 1]);
    }
}

/// Объёмные буквы. Высота строки — `size` / 9, толщина уходит в минус Z. `None` — рисовать нечего.
pub fn letters(glyphs: &[Glyph], size: f32, deviation: f32, depth: f32) -> Option<Blank> {
    let limit = deviation.clamp(1e-4, COARSEST);
    let mut s = Shape::default();
    let mut shift = 0.0;
    for glyph in glyphs {
        let place = |p: [f32; 2]| Vec2::new(p[0] + shift, p[1]);
        let loops: Vec<Vec<(Vec2, Joint)>> = glyph
            .loops
            .iter()
            .map(|l| {
                let steps: Vec<_> = l.steps.iter().map(|(control, to)| (control.map(place), place(*to))).collect();
                contour(place(l.start), &steps, limit)
            })
            .filter(|points| points.len() > 2)
            .collect();
        let fill = Fill::new(loops.iter().map(|l| l.iter().map(|p| p.0).collect()).collect());
        loops.iter().enumerate().for_each(|(n, points)| wall(&mut s, points, fill.side(n), depth));
        for (z, normal) in [(0.0, Vec3::Z), (-depth, if depth > 0.0 { Vec3::NEG_Z } else { Vec3::Z })] {
            for (flat, triangles) in (0..loops.len()).filter_map(|n| fill.piece(n)?.ok()) {
                let base = s.points.len() as u32;
                flat.iter().for_each(|p| s.point(p.extend(z), normal));
                triangles.into_iter().for_each(|t| s.face(t.map(|v| base + v)));
            }
        }
        shift += glyph.advance;
    }
    if s.faces.is_empty() {
        return None;
    }
    let scale = Vec3::new(size / 9.0, size / 9.0, 1.0);
    s.points.iter_mut().for_each(|p| p.0 *= scale);
    let (low, high) = s.points.iter().fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(l, h), p| (l.min(p.0), h.max(p.0)));
    let mut around = body(BodyShape::Box, ((high - low) * 0.5).into(), [0.0; 3]);
    if let Some(around) = &mut around {
        around.position = ((low + high) * 0.5).into();
    }
    Some(Blank { shape: s, body: around, rope: None })
}

// ───────────────────────────── в модель ─────────────────────────────

/// Добавить заготовку в модель.
pub fn create(pmx: &mut Pmx, blank: &Blank, options: &Options) -> Created {
    let [material_name, bone_name, body_name, soft_name] = &options.names;
    let position = Vec3::from(options.position);
    let line = blank.rope.is_some();
    let material = options.material.filter(|m| *m < pmx.materials.len()).unwrap_or_else(|| {
        let (color, flags) = match (line, options.edge) {
            (true, _) => (Vec3::Z, MaterialFlags::LINES),
            (_, true) => (Vec3::ONE, MaterialFlags::EDGE),
            _ => (Vec3::ONE, MaterialFlags::empty()),
        };
        pmx.materials.push(Material {
            name: material_name.clone(),
            diffuse: color.extend(1.0).into(),
            ambient: color.into(),
            specular_power: 5.0,
            flags,
            sphere_mode: SphereMode::Multiply,
            ..Material::default()
        });
        pmx.materials.len() - 1
    });
    let bone = options.bone.then(|| {
        pmx.bones.push(Bone {
            name: bone_name.clone(),
            position: (position + Vec3::Y * blank.rope.unwrap_or(0.0)).into(),
            flags: BoneFlags::ROTATABLE | BoneFlags::MOVABLE | BoneFlags::VISIBLE | BoneFlags::ENABLED,
            ..Bone::default()
        });
        pmx.bones.len() - 1
    });
    let first = pmx.vertices.len();
    add_vertices(pmx, &blank.shape, position, bone);
    add_faces(pmx, &blank.shape, first, material);
    let body = blank.body.as_ref().filter(|_| options.body).map(|body| {
        // Без своей кости тело остаётся у начала координат, как и в PMX Editor.
        let shift = if bone.is_some() { position } else { Vec3::ZERO };
        pmx.rigid_bodies.push(RigidBody {
            name: body_name.clone(),
            bone: bone.map_or(NONE, |b| b as i32),
            position: (Vec3::from(body.position) + shift).into(),
            ..body.clone()
        });
        pmx.rigid_bodies.len() - 1
    });
    let soft_body = (line && options.soft).then(|| {
        pmx.soft_bodies.push(SoftBody {
            name: soft_name.clone(),
            shape: SoftBodyShape::Rope,
            material: material as i32,
            margin: 0.05,
            pins: vec![first as u32],
            ..SoftBody::default()
        });
        pmx.soft_bodies.len() - 1
    });
    Created { vertices: first..pmx.vertices.len(), material, bone, body, soft_body }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: Vec3, b: [f32; 3]) -> bool {
        a.distance(b.into()) < 1e-4
    }

    fn mesh(what: Figure) -> Shape {
        figure(&what, 0, true).unwrap().shape
    }

    fn faces(s: &Shape, from: usize) -> Vec<u32> {
        s.faces[from * 3..from * 3 + 6].to_vec()
    }

    /// Числа взяты у настоящей d3dx9_43.dll.
    #[test]
    fn round_figures_are_those_of_direct3d() {
        let s = mesh(Figure::Cube { size: [2.0, 4.0, 6.0] });
        assert_eq!((s.points.len(), s.faces.len()), (24, 36));
        for (n, place, normal) in [
            (1, [-1.0, -2.0, 3.0], [-1.0, 0.0, 0.0]),
            (6, [1.0, 2.0, 3.0], [0.0, 1.0, 0.0]),
            (10, [1.0, -2.0, 3.0], [1.0, 0.0, 0.0]),
            (12, [-1.0, -2.0, 3.0], [0.0, -1.0, 0.0]),
            (17, [1.0, -2.0, 3.0], [0.0, 0.0, 1.0]),
            (21, [-1.0, 2.0, -3.0], [0.0, 0.0, -1.0]),
        ] {
            assert!(near(s.points[n].0, place) && near(s.points[n].1, normal), "{n}: {:?}", s.points[n]);
        }

        let s = mesh(Figure::Sphere { radius: 1.0, slices: 5, stacks: 4 });
        assert_eq!((s.points.len(), s.faces.len()), (17, 90));
        assert!(near(s.points[2].0, [0.6725, 0.21851, std::f32::consts::FRAC_1_SQRT_2]));
        assert!(near(s.points[16].0, [0.0, 0.0, -1.0]));
        assert_eq!((faces(&s, 0), faces(&s, 13)), (vec![0, 2, 1, 0, 3, 2], vec![5, 1, 10, 1, 6, 10]));
        assert_eq!(faces(&s, 28), [14, 15, 16, 15, 11, 16]);

        let s = mesh(Figure::Cylinder { bottom: 1.0, top: 2.0, height: 4.0, slices: 5, stacks: 3 });
        assert_eq!((s.points.len(), s.faces.len()), (32, 120));
        assert!(near(s.points[12].0, [1.26808, 0.41202, -0.66667]) && near(s.points[12].1, [0.92266, 0.29979, -0.24254]));
        assert!(near(s.points[31].0, [0.0, 0.0, 2.0]));
        assert_eq!((faces(&s, 4), faces(&s, 38)), (vec![0, 5, 1, 6, 11, 7], vec![29, 31, 30, 30, 31, 26]));

        let s = mesh(Figure::Torus { inner: 1.0, outer: 5.0, sides: 4, rings: 5 });
        assert_eq!((s.points.len(), s.faces.len()), (20, 120));
        assert!(near(s.points[0].0, [6.0, 0.0, 0.0]) && near(s.points[5].0, [1.54508, -4.75528, 1.0]));
        assert_eq!((faces(&s, 0), faces(&s, 38)), (vec![0, 1, 4, 4, 1, 5], vec![19, 16, 3, 3, 16, 0]));
        assert!([s, mesh(Figure::Cube { size: [1.0; 3] })].iter().all(|s| s.points.iter().all(|p| p.2 == [0.0; 2])));
        // Столько вершин не уместить: не создаётся ничего.
        assert!(figure(&Figure::Sphere { radius: 1.0, slices: usize::MAX, stacks: 9 }, 0, true).is_none());
    }

    #[test]
    fn a_plane_faces_its_axes_and_may_have_no_uv() {
        let flat = Figure::Plane { width: 4.0, height: 2.0, columns: 2, rows: 1 };
        for (facing, corner, normal, turn) in [
            (0, [-2.0, 1.0, 0.0], [0.0, 0.0, -1.0], [0.0; 3]),
            (1, [-2.0, 0.0, 1.0], [0.0, 1.0, 0.0], [FRAC_PI_2, 0.0, 0.0]),
            (2, [0.0, 1.0, -2.0], [1.0, 0.0, 0.0], [0.0, FRAC_PI_2, 0.0]),
        ] {
            let blank = figure(&flat, facing, facing != 1).unwrap();
            let s = &blank.shape;
            assert!(near(s.points[0].0, corner) && s.points.iter().all(|p| near(p.1, normal)));
            assert_eq!(faces(s, 0), [0, 1, 3, 1, 4, 3]);
            assert_eq!(s.points[5].2, if facing == 1 { [0.0; 2] } else { [1.0; 2] });
            let body = blank.body.unwrap();
            assert_eq!((body.size, body.rotation), ([2.0, 1.0, 0.2], turn));
        }
    }

    #[test]
    fn what_is_created_has_the_old_settings() {
        let mut pmx = crate::merge::blank();
        let (bones, frames) = (pmx.bones.len(), pmx.display_frames.clone());
        let names = ["м", "к", "т", "с"].map(str::to_owned);
        let options = Options { names, position: [1.0, 2.0, 3.0], edge: true, bone: true, body: true, soft: true, ..Options::default() };
        let tube = figure(&Figure::Cylinder { bottom: 1.0, top: 2.0, height: 4.0, slices: 5, stacks: 3 }, 0, true).unwrap();
        create(&mut pmx, &tube, &options);
        // Имена повторяются, рамок не прибавилось, мягкое тело бывает только у верёвки.
        let made = create(&mut pmx, &tube, &options);
        let (material, bone) = (&pmx.materials[made.material], &pmx.bones[made.bone.unwrap()]);
        assert_eq!((material.name.as_str(), material.flags, material.toon), ("м", MaterialFlags::EDGE, Toon::Texture(NONE)));
        assert_eq!((material.diffuse, material.ambient, material.specular_power), ([1.0; 4], [1.0; 3], 5.0));
        assert_eq!(material.sphere_mode, SphereMode::Multiply);
        assert_eq!((bone.name.as_str(), bone.parent, bone.position), ("к", NONE, [1.0, 2.0, 3.0]));
        assert_eq!((pmx.bones.len(), &pmx.display_frames, pmx.soft_bodies.len()), (bones + 2, &frames, 0));
        let body = &pmx.rigid_bodies[made.body.unwrap()];
        assert_eq!((body.shape, body.size, body.mode), (BodyShape::Capsule, [2.0, 4.0, 0.0], BodyMode::Dynamic));
        assert_eq!((body.position, body.rotation), ([1.0, 2.0, 3.0], [FRAC_PI_2, 0.0, 0.0]));
        // Без кости вершины держит нулевая кость, а тело остаётся у начала координат.
        let made = create(&mut pmx, &tube, &Options { bone: false, material: Some(0), edge: false, ..options.clone() });
        assert_eq!((made.material, pmx.materials.len(), made.bone), (0, 2, None));
        assert_eq!(pmx.vertices[made.vertices.start].skinning, Skinning::Bdef1 { bone: 0 });
        let body = &pmx.rigid_bodies[made.body.unwrap()];
        assert_eq!((body.position, body.bone), ([0.0; 3], NONE));

        let made = create(&mut pmx, &figure(&Figure::Rope { length: 10.0, segments: 5 }, 0, true).unwrap(), &options);
        let places: Vec<_> = pmx.vertices[made.vertices.clone()].iter().map(|v| v.position).collect();
        assert_eq!((places.len(), places[0], places[5]), (6, [1.0, 12.0, 3.0], [1.0, 2.0, 3.0]));
        let first = made.vertices.start as u32;
        assert_eq!(pmx.faces[pmx.faces.len() - 15..][..6], [first, first + 1, first, first + 1, first + 2, first + 1]);
        let material = &pmx.materials[made.material];
        assert_eq!((material.diffuse, material.ambient, material.flags), ([0.0, 0.0, 1.0, 1.0], [0.0, 0.0, 1.0], MaterialFlags::LINES));
        assert_eq!((pmx.bones[made.bone.unwrap()].position, made.body), ([1.0, 12.0, 3.0], None));
        let soft = &pmx.soft_bodies[made.soft_body.unwrap()];
        assert_eq!((soft.name.as_str(), soft.shape, soft.flags), ("с", SoftBodyShape::Rope, SoftBodyFlags::empty()));
        assert_eq!((&soft.pins, soft.margin), (&vec![first], 0.05));
        // Верёвка без делений — одна вершина, а не «не число».
        let point = figure(&Figure::Rope { length: 1.0, segments: 0 }, 0, true).unwrap();
        assert!(point.shape.points.len() == 1 && point.shape.points[0].0 == Vec3::Y);
    }

    /// Буква «o» из Microsoft Sans Serif в долях высоты строки: внешний контур по часовой стрелке.
    fn round_letter() -> Glyph {
        let ring = |points: [[f32; 2]; 8]| {
            let middle = |a: [f32; 2], b: [f32; 2]| [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
            let steps = (0..8).map(|n| (Some(points[n]), middle(points[n], points[(n + 1) % 8]))).collect();
            super::super::text::Loop { start: middle(points[7], points[0]), steps }
        };
        let outer = [
            [0.34332, 0.46796],
            [0.4602, 0.34288],
            [0.4602, 0.11472],
            [0.34332, -0.01078],
            [0.14793, -0.01078],
            [0.03105, 0.11472],
            [0.03105, 0.34288],
            [0.14793, 0.46796],
        ];
        let inner = [
            [0.30363, 0.05305],
            [0.37609, 0.14146],
            [0.37609, 0.31614],
            [0.30363, 0.40456],
            [0.18719, 0.40456],
            [0.11472, 0.31614],
            [0.11472, 0.14146],
            [0.18719, 0.05305],
        ];
        Glyph { loops: vec![ring(outer), ring(inner)], advance: 0.5 }
    }

    #[test]
    fn letters_are_cut_like_those_of_direct3d() {
        let unit = |deviation: f32, depth: f32| letters(&[round_letter()], 9.0, deviation, depth).unwrap();
        let blank = unit(5.0, 0.2);
        // Стенка: восемь точек контура и первая ещё раз, у каждой пара вершин.
        let wall: Vec<_> = blank.shape.points.iter().filter(|p| p.1.z == 0.0).collect();
        assert_eq!(wall.len(), 36);
        assert!(near(wall[0].0, [0.14793, 0.46796, 0.0]) || near(wall[0].0, [0.34332, 0.46796, 0.0]), "{:?}", wall[0]);
        let corner = wall.iter().find(|p| near(p.0, [0.4602, 0.34288, -0.2])).unwrap();
        assert!(near(corner.1, [0.94938, 0.31414, 0.0]), "{:?}", corner.1);
        let hole = wall.iter().find(|p| near(p.0, [0.37609, 0.14146, 0.0])).unwrap();
        assert!(near(hole.1, [-0.96411, 0.26552, 0.0]), "{:?}", hole.1);
        // Точнее отклонение — больше точек: при 0,01 каждая кривая делится надвое.
        let count = |b: &Blank| b.shape.points.iter().filter(|p| p.1.z == 0.0).count();
        assert_eq!(count(&unit(0.01, 0.2)), 68);
        // Тело — коробка вокруг букв.
        let body = blank.body.unwrap();
        assert!(near(body.position.into(), [0.24563, 0.22859, -0.1]) && near(body.size.into(), [0.21458, 0.23937, 0.1]), "{body:?}");
        // Размер шрифта растягивает буквы, но не толщину.
        let big = letters(&[round_letter(), round_letter()], 27.0, 5.0, 0.2).unwrap().body.unwrap();
        assert!((big.size[1] - 0.23937 * 3.0).abs() < 1e-4 && big.size[2] == 0.1 && big.size[0] > 1.3, "{big:?}");
        assert!(letters(&[Glyph { loops: Vec::new(), advance: 0.3 }], 9.0, 5.0, 0.2).is_none());
    }

    #[test]
    fn straight_letters_keep_sharp_corners() {
        let l = super::super::text::Loop {
            start: [0.14146, 0.0],
            steps: vec![
                (None, [0.05995, 0.0]),
                (None, [0.05995, 0.3]),
                (None, [0.05995, 0.63229]),
                (None, [0.14146, 0.63229]),
                (None, [0.14146, 0.0]),
            ],
        };
        let blank = letters(&[Glyph { loops: vec![l], advance: 0.2 }], 9.0, 5.0, 0.2).unwrap();
        assert_eq!((blank.shape.points.len(), blank.shape.faces.len()), (24, 36), "лишняя точка на прямой убрана");
        let volume: f32 = blank
            .shape
            .faces
            .as_chunks::<3>()
            .0
            .iter()
            .map(|t| t.map(|v| blank.shape.points[v as usize].0))
            .map(|[a, b, c]| a.dot(b.cross(c)) / 6.0)
            .sum();
        assert!((volume - 0.08151 * 0.63229 * 0.2).abs() < 1e-5, "{volume}");
    }
}
