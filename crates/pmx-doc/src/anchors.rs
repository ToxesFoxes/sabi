//! Анкеры — объёмы вокруг костей, по которым вершинам раздаются веса.
//!
//! В модель они не записываются: живут рядом с ней в документе и в файле `.psk`.

pub mod file;
pub mod weigh;

use std::collections::HashMap;

use glam::Vec3;
use mmd_format::pmx::{BoneFlags, Pmx};

use crate::ops::mesh::other_side;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    Cube,
    Sphere,
    Cylinder,
    Capsule,
}

impl Shape {
    pub const ALL: [Self; 4] = [Self::Cube, Self::Sphere, Self::Cylinder, Self::Capsule];

    pub fn point_count(self) -> usize {
        match self {
            Shape::Cube => 8,
            Shape::Sphere => 2,
            Shape::Cylinder | Shape::Capsule => 3,
        }
    }
}

/// Какую привязку получают вершины.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Bdef1,
    Bdef2,
    Bdef4,
    Sdef,
    Qdef,
}

impl Mode {
    pub const ALL: [Self; 5] = [Self::Bdef1, Self::Bdef2, Self::Bdef4, Self::Sdef, Self::Qdef];
}

/// Как вес убывает к соседнему анкеру.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Guide {
    None,
    Axis,
    Distance,
}

impl Guide {
    pub const ALL: [Self; 3] = [Self::None, Self::Axis, Self::Distance];
}

/// Треугольники куба по номерам его точек.
pub const CUBE: [[usize; 3]; 12] =
    [[0, 1, 2], [2, 3, 0], [4, 6, 5], [6, 4, 7], [0, 4, 5], [5, 1, 0], [2, 6, 7], [7, 3, 2], [3, 7, 4], [4, 0, 3], [1, 5, 6], [6, 2, 1]];

#[derive(Clone, Debug, PartialEq)]
pub struct Anchor {
    pub name: String,
    pub shape: Shape,
    /// Куб — восемь вершин; шар — центр и точка на краю; цилиндр и капсула — два конца и точка радиуса.
    pub points: Vec<[f32; 3]>,
    pub radius: f32,
    /// Радиус задан числом, и его точка сама стоит на месте.
    pub radius_fixed: bool,
    pub bone: i32,
    /// Объём дополняет другой анкер.
    pub parent: Option<usize>,
    pub color: [f32; 3],
    /// Это отражение: оно следует за своей парой.
    pub reflected: bool,
    pub mirror: Option<usize>,
    pub visible: bool,
    /// Положение закреплено.
    pub fixed: bool,
    /// Участвует в расчёте весов.
    pub weighs: bool,
    pub mode: Mode,
    pub guide: Guide,
    /// Только эти вершины и материалы (пусто — все) и кроме этих.
    pub vertices: Vec<usize>,
    pub except_vertices: Vec<usize>,
    pub materials: Vec<usize>,
    pub except_materials: Vec<usize>,
}

fn at(p: [f32; 3]) -> Vec3 {
    Vec3::from(p)
}

/// Куда смотрит кость: на свой конец, а без него — вдоль закреплённой оси.
pub fn bone_way(pmx: &Pmx, bone: usize) -> Vec3 {
    let Some(b) = pmx.bones.get(bone) else { return Vec3::ZERO };
    let end = usize::try_from(b.tail_bone).ok().filter(|_| b.flags.contains(BoneFlags::TAIL_IS_BONE));
    let way = end.and_then(|end| pmx.bones.get(end)).map_or(at(b.tail_offset), |end| at(end.position) - at(b.position));
    if way == Vec3::ZERO && b.flags.contains(BoneFlags::FIXED_AXIS) { at(b.fixed_axis) } else { way }
}

/// Коробка вдоль `axis` от точки `from`; `width` — половина ширины.
pub fn cube_along(axis: Vec3, from: Vec3, width: f32) -> Vec<[f32; 3]> {
    let y = axis.normalize_or(Vec3::Y);
    let x = y.cross(Vec3::Z).normalize_or(Vec3::X);
    let z = x.cross(y);
    let (middle, half) = (from + axis * 0.5, axis.length() * 0.5);
    let corner = |sx: f32, sy: f32, sz: f32| (middle + x * sx * width + y * sy * half + z * sz * width).into();
    [1.0, -1.0].into_iter().flat_map(|up| [(-1.0, 1.0), (1.0, 1.0), (1.0, -1.0), (-1.0, -1.0)].map(|(sx, sz)| corner(sx, up, sz))).collect()
}

impl Anchor {
    /// Анкер с такими точками; радиус считается по ним.
    pub fn new(shape: Shape, points: Vec<[f32; 3]>) -> Self {
        let mut anchor = Self {
            name: String::new(),
            shape,
            points,
            radius: 0.0,
            radius_fixed: shape != Shape::Cube,
            bone: -1,
            parent: None,
            color: [0.5; 3],
            reflected: false,
            mirror: None,
            visible: true,
            fixed: false,
            weighs: true,
            mode: Mode::Bdef2,
            guide: Guide::Axis,
            vertices: Vec::new(),
            except_vertices: Vec::new(),
            materials: Vec::new(),
            except_materials: Vec::new(),
        };
        anchor.points.resize(shape.point_count(), [0.0; 3]);
        anchor.measure();
        anchor
    }

    pub fn is_round(&self) -> bool {
        self.shape != Shape::Cube
    }

    /// Взять радиус из положения последней точки.
    fn measure(&mut self) {
        let n = self.points.len();
        if self.is_round() {
            self.radius = at(self.points[n - 2]).distance(at(self.points[n - 1]));
            self.settle();
        }
    }

    /// Поставить точку радиуса на место или, если она свободна, узнать радиус по ней.
    pub fn settle(&mut self) {
        if !self.is_round() {
            return;
        }
        let n = self.points.len();
        let end = at(self.points[n - 2]);
        if !self.radius_fixed {
            self.radius = end.distance(at(self.points[n - 1]));
            return;
        }
        let way = if self.shape == Shape::Sphere { Vec3::Y } else { (end - at(self.points[0])).normalize_or_zero() };
        self.points[n - 1] = (end + way * self.radius).into();
    }

    pub fn set_radius(&mut self, radius: f32) {
        (self.radius, self.radius_fixed) = (radius, true);
        self.settle();
    }

    /// Точки, которые можно двигать.
    pub fn free_points(&self) -> usize {
        self.points.len() - usize::from(self.is_round() && self.radius_fixed)
    }

    pub fn contains(&self, p: Vec3) -> bool {
        let r2 = self.radius * self.radius;
        let point = |n: usize| at(self.points[n]);
        let ball = |n: usize| point(n).distance_squared(p) <= r2;
        let tube = || {
            let way = (point(1) - point(0)).normalize_or_zero();
            let along = (p - point(0)).dot(way);
            way != Vec3::ZERO
                && (0.0..=(point(1) - point(0)).dot(way)).contains(&along)
                && (point(0) + way * along).distance_squared(p) <= r2
        };
        match self.shape {
            Shape::Sphere => ball(0),
            Shape::Cylinder => tube(),
            Shape::Capsule => ball(0) || ball(1) || tube(),
            Shape::Cube => {
                let (low, high) = self.bounds();
                p.cmpge(low).all() && p.cmple(high).all() && {
                    let middle = self.points.iter().map(|p| at(*p)).sum::<Vec3>() / 8.0;
                    CUBE.iter().any(|t| in_tetrahedron(p, [middle, point(t[0]), point(t[1]), point(t[2])]))
                }
            }
        }
    }

    fn bounds(&self) -> (Vec3, Vec3) {
        self.points.iter().fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(l, h), p| (l.min(at(*p)), h.max(at(*p))))
    }

    /// Точки этого же объёма в другой форме.
    pub fn points_as(&self, shape: Shape) -> Vec<[f32; 3]> {
        let point = |n: usize| at(self.points[n]);
        let r = self.radius;
        let out: Vec<Vec3> = match (shape, self.shape) {
            (a, b) if a == b => return self.points.clone(),
            (Shape::Cube, Shape::Sphere) => return cube_along(Vec3::Y * r * 2.0, point(0) - Vec3::Y * r, r),
            (Shape::Cube, _) => return cube_along(point(1) - point(0), point(0), r),
            (Shape::Sphere, Shape::Cube) => {
                let (low, high) = self.bounds();
                let middle = (low + high) * 0.5;
                vec![middle, middle + Vec3::Y * (high - low).max_element() * 0.5]
            }
            (Shape::Sphere, Shape::Cylinder) => vec![(point(0) + point(1)) * 0.5, point(1)],
            (Shape::Sphere, _) => {
                let (middle, way) = ((point(0) + point(1)) * 0.5, point(0) - point(1));
                vec![middle, middle + way * 0.5 + way.normalize_or_zero() * r]
            }
            (_, Shape::Cube) => {
                let side = |n: usize| (n..n + 4).map(point).sum::<Vec3>() * 0.25;
                let (top, bottom) = (side(0), side(4));
                let far = (4..8).map(|n| bottom.distance(point(n))).fold(0.0, f32::max);
                vec![top, bottom, bottom + (top - bottom).normalize_or(Vec3::Y) * far]
            }
            (_, Shape::Sphere) => vec![point(0) - Vec3::Y * r, point(0) + Vec3::Y * r, point(0) + Vec3::Y * r * 2.0],
            _ => return self.points.clone(),
        };
        out.into_iter().map(Into::into).collect()
    }

    /// Тот же анкер в другой форме.
    pub fn reshaped(&self, shape: Shape) -> Self {
        let made = Self::new(shape, self.points_as(shape));
        Self { shape, points: made.points, radius: made.radius, radius_fixed: made.radius_fixed, ..self.clone() }
    }

    fn flipped_points(&self) -> Vec<[f32; 3]> {
        self.points.iter().map(|[x, y, z]| [-x, *y, *z]).collect()
    }
}

fn in_tetrahedron(p: Vec3, [a, b, c, d]: [Vec3; 4]) -> bool {
    let inner = (a + (b + c + d) / 3.0 * 2.0) / 3.0;
    [[a, b, c], [a, b, d], [a, c, d], [b, c, d]].iter().all(|[a, b, c]| {
        let middle = (a + b + c) / 3.0;
        let normal = (b - a).cross(c - a).normalize_or_zero();
        let out = if normal.dot(inner - middle) > 0.0 { -normal } else { normal };
        // Точка на самой грани тоже внутри.
        out.dot(p - middle) <= 0.0
    })
}

/// Имя, которого ещё нет: к `base` добавляется номер.
fn free_name(list: &[Anchor], base: &str) -> String {
    let mut number = 1;
    loop {
        let name = format!("{base}{number}");
        if list.iter().all(|a| a.name != name) {
            return name;
        }
        number += 1;
    }
}

/// Свободное имя с другим номером в конце.
fn renumbered(list: &[Anchor], name: &str) -> String {
    free_name(list, name.trim_end_matches(|c: char| c.is_ascii_digit()))
}

/// Случайный цвет: по нему анкеры различают на глаз.
fn some_color(seed: usize) -> [f32; 3] {
    use std::hash::{BuildHasher, Hasher};
    let mut dice = std::hash::RandomState::new().build_hasher();
    dice.write_usize(seed);
    let bits = dice.finish();
    [0, 8, 16].map(|shift| f32::from((bits >> shift) as u8) / 255.0)
}

/// Новый анкер вдоль кости, чуть длиннее её. У кости без длины он единичный, а без `even_short` не делается.
pub fn along_bone(pmx: &Pmx, list: &[Anchor], bone: usize, shape: Shape, even_short: bool) -> Option<Anchor> {
    let own = pmx.bones.get(bone)?;
    let way = bone_way(pmx, bone);
    if way == Vec3::ZERO && !even_short {
        return None;
    }
    let place = at(own.position);
    let (axis, from, to, r) = if way == Vec3::ZERO {
        (Vec3::Y, place, place, 1.0)
    } else {
        (way * 1.2, place - way * 0.1, place + way * 1.1, way.length() * 0.3)
    };
    let mut anchor = match shape {
        Shape::Cube => Anchor::new(shape, cube_along(axis, from, r)),
        Shape::Sphere => Anchor::new(shape, vec![((from + to) * 0.5).into(); 2]),
        Shape::Cylinder | Shape::Capsule => Anchor::new(shape, vec![from.into(), to.into(), to.into()]),
    };
    if anchor.is_round() {
        anchor.set_radius(if shape == Shape::Sphere { axis.length() * 0.5 } else { r });
    }
    anchor.name = free_name(list, &format!("{}A", own.name));
    anchor.bone = bone as i32;
    anchor.color = some_color(bone);
    Some(anchor)
}

/// Имя с другой стороны, как его составлял PMX Editor: меняется первый или последний знак.
fn mirror_name(name: &str) -> String {
    let turned = |c: char| match c {
        '左' => Some('右'),
        '右' => Some('左'),
        _ => None,
    };
    let (first, last) = (name.chars().next().and_then(turned), name.chars().last().and_then(turned));
    match (first, last) {
        (Some(c), _) => format!("{c}{}", name.chars().skip(1).collect::<String>()),
        (None, Some(c)) => format!("{}{c}", name.chars().take(name.chars().count() - 1).collect::<String>()),
        _ => format!("M-{name}"),
    }
}

/// Поставить анкер на место `index`: ссылки на следующие сдвигаются.
fn insert(list: &mut Vec<Anchor>, index: usize, anchor: Anchor) {
    let index = index.min(list.len());
    let shift = |link: &mut Option<usize>| *link = link.map(|n| n + usize::from(n >= index));
    list.iter_mut().for_each(|a| (shift(&mut a.parent), shift(&mut a.mirror)).0);
    list.insert(index, anchor);
}

pub fn children(list: &[Anchor], parent: usize) -> Vec<usize> {
    (0..list.len()).filter(|n| list[*n].parent == Some(parent)).collect()
}

/// То же с именем, которого ещё нет: прежний номер в конце заменяется первым свободным.
pub fn add_numbered_mirror(list: &mut Vec<Anchor>, pmx: &Pmx, index: usize) -> Option<usize> {
    let name = renumbered(list, &mirror_name(&list.get(index)?.name));
    let place = add_mirror(list, pmx, index)?;
    list[place].name = name;
    Some(place)
}

/// Добавить отражение анкера. Возвращает его номер.
pub fn add_mirror(list: &mut Vec<Anchor>, pmx: &Pmx, index: usize) -> Option<usize> {
    let source = list.get(index).filter(|a| !a.reflected && a.mirror.is_none())?;
    let mut anchor = source.clone();
    anchor.points = source.flipped_points();
    anchor.name = mirror_name(&source.name);
    let pair = usize::try_from(source.bone).ok().and_then(|b| pmx.bones.get(b)).and_then(|b| other_side(&b.name));
    if let Some(bone) = pair.and_then(|name| pmx.bones.iter().position(|b| b.name == name)) {
        anchor.bone = bone as i32;
    }
    let place = index + 1;
    insert(list, place, anchor);
    (list[place].reflected, list[place].mirror) = (true, Some(index));
    list[index].mirror = Some(place);
    Some(place)
}

/// Отражение становится обычным анкером.
pub fn free_mirror(list: &mut [Anchor], index: usize) {
    if list.get(index).is_some_and(|a| a.reflected) {
        if let Some(source) = list[index].mirror.take().and_then(|n| list.get_mut(n)) {
            source.mirror = None;
        }
        list[index].reflected = false;
    }
}

/// Поставить отражение на место, противоположное анкеру `index`.
pub fn follow(list: &mut [Anchor], index: usize) {
    let Some(source) = list.get(index).filter(|a| !a.reflected) else { return };
    let (points, radius, fixed, shape) = (source.flipped_points(), source.radius, source.radius_fixed, source.shape);
    if let Some(mirror) = source.mirror.and_then(|n| list.get_mut(n)) {
        (mirror.points, mirror.radius, mirror.radius_fixed, mirror.shape) = (points, radius, fixed, shape);
        mirror.settle();
    }
}

/// Дополнить анкер ещё одним объёмом. Возвращает номер нового.
pub fn add_child(list: &mut Vec<Anchor>, parent: usize, shape: Shape) -> Option<usize> {
    let source = list.get(parent)?;
    let mut anchor = source.reshaped(shape);
    anchor.name = renumbered(list, &source.name);
    (anchor.bone, anchor.reflected, anchor.mirror, anchor.fixed) = (-1, false, None, false);
    for set in [&mut anchor.vertices, &mut anchor.except_vertices, &mut anchor.materials, &mut anchor.except_materials] {
        set.clear();
    }
    insert(list, parent + 1, anchor);
    list[parent + 1].parent = Some(parent);
    Some(parent + 1)
}

/// Повторить анкер, по желанию вместе с отражением. Возвращает номер копии.
pub fn duplicate(list: &mut Vec<Anchor>, index: usize, with_mirror: bool) -> Option<usize> {
    let mut copy = list.get(index).filter(|a| !a.reflected)?.clone();
    copy.name.push('+');
    let mirror = copy.mirror.take();
    insert(list, index + 1, copy);
    if let Some(mirror) = mirror.filter(|_| with_mirror) {
        let place = mirror + usize::from(mirror > index);
        let mut copy = list.get(place)?.clone();
        copy.name.push('+');
        insert(list, place + 1, copy);
        let own = index + 1 + usize::from(index + 1 > place);
        let pair = place + 1;
        (list[own].mirror, list[pair].mirror) = (Some(pair), Some(own));
        return Some(own);
    }
    Some(index + 1)
}

/// Убрать анкеры. Вместе с анкером уходят его дополнения и отражение.
pub fn remove(list: &mut Vec<Anchor>, chosen: &[usize]) {
    let mut gone = vec![false; list.len()];
    for &index in chosen.iter().filter(|n| **n < list.len()) {
        let mirror = list[index].mirror.filter(|_| !list[index].reflected);
        for one in [Some(index), mirror].into_iter().flatten().filter(|n| *n < list.len()) {
            gone[one] = true;
            children(list, one).into_iter().for_each(|n| gone[n] = true);
        }
    }
    let mut next = 0;
    let places: Vec<Option<usize>> = gone
        .iter()
        .map(|gone| {
            (!gone).then(|| {
                next += 1;
                next - 1
            })
        })
        .collect();
    let mut index = 0;
    list.retain(|_| {
        index += 1;
        !gone[index - 1]
    });
    relink(list, &places);
}

/// Поменять местами два анкера.
pub fn swap(list: &mut [Anchor], a: usize, b: usize) {
    if a.max(b) >= list.len() {
        return;
    }
    list.swap(a, b);
    let places: Vec<Option<usize>> = (0..list.len())
        .map(|n| {
            Some(if n == a {
                b
            } else if n == b {
                a
            } else {
                n
            })
        })
        .collect();
    relink(list, &places);
}

fn relink(list: &mut [Anchor], places: &[Option<usize>]) {
    let moved = |link: Option<usize>| link.and_then(|n| places.get(n).copied().flatten());
    for anchor in list {
        (anchor.parent, anchor.mirror) = (moved(anchor.parent), moved(anchor.mirror));
        anchor.reflected &= anchor.mirror.is_some();
    }
}

/// Какие вершины анкеру вообще разрешены. Дополнение берёт правила того, кого дополняет.
pub fn allowed(pmx: &Pmx, list: &[Anchor], index: usize, by_material: &[Vec<usize>]) -> Vec<bool> {
    let Some(own) = list.get(index) else { return Vec::new() };
    let rules = own.parent.and_then(|p| list.get(p)).unwrap_or(own);
    let count = pmx.vertices.len();
    let mut out = vec![rules.materials.is_empty() && rules.vertices.is_empty(); count];
    let mut set = |chosen: &mut dyn Iterator<Item = usize>, on: bool| chosen.filter(|v| *v < count).for_each(|v| out[v] = on);
    let of = |materials: &[usize]| materials.iter().filter_map(|m| by_material.get(*m)).flatten().copied().collect::<Vec<_>>();
    set(&mut of(&rules.materials).into_iter(), true);
    set(&mut of(&rules.except_materials).into_iter(), false);
    set(&mut rules.vertices.iter().copied(), true);
    set(&mut rules.except_vertices.iter().copied(), false);
    out
}

/// Вершины каждого материала.
pub fn material_vertices(pmx: &Pmx) -> Vec<Vec<usize>> {
    let mut start = 0;
    let mut out = Vec::with_capacity(pmx.materials.len());
    for material in &pmx.materials {
        let end = (start + material.index_count as usize).min(pmx.faces.len());
        let mut own: Vec<usize> = pmx.faces[start.min(end)..end].iter().map(|v| *v as usize).collect();
        own.sort_unstable();
        own.dedup();
        out.push(own);
        start = end;
    }
    out
}

/// Вершины внутри анкера и его дополнений.
pub fn inside(pmx: &Pmx, list: &[Anchor], index: usize) -> Vec<usize> {
    let by_material = material_vertices(pmx);
    let mut own = vec![index];
    own.extend(children(list, index));
    let allowed = allowed(pmx, list, index, &by_material);
    let within = |v: usize| own.iter().any(|n| list[*n].contains(at(pmx.vertices[v].position)));
    (0..allowed.len()).filter(|v| allowed[*v] && within(*v)).collect()
}

/// Анкеры вокруг вершин, которые кости уже ведут.
pub fn from_weights(pmx: &Pmx) -> Vec<Anchor> {
    let mut held: Vec<Vec<usize>> = vec![Vec::new(); pmx.bones.len()];
    for (index, vertex) in pmx.vertices.iter().enumerate() {
        for (bone, _) in crate::weights::influences(&vertex.skinning) {
            if let Some(own) = usize::try_from(bone).ok().and_then(|b| held.get_mut(b)) {
                own.push(index);
            }
        }
    }
    let place = |v: usize| at(pmx.vertices[v].position);
    let mut out: Vec<Anchor> = Vec::new();
    for (bone, own) in held.iter().enumerate().filter(|(_, own)| !own.is_empty()) {
        let (from, way) = (at(pmx.bones[bone].position), bone_way(pmx, bone).normalize_or_zero());
        let mut anchor = if way == Vec3::ZERO {
            let (low, high) = own.iter().fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(l, h), v| (l.min(place(*v)), h.max(place(*v))));
            Anchor::new(Shape::Sphere, vec![((low + high) * 0.5).into(), high.into()])
        } else {
            fitted_cube(from, way, &own.iter().map(|v| place(*v)).collect::<Vec<_>>())
        };
        anchor.name = free_name(&out, &format!("{}A", pmx.bones[bone].name));
        (anchor.bone, anchor.color) = (bone as i32, some_color(bone));
        let mut led = vec![false; pmx.vertices.len()];
        own.iter().for_each(|v| led[*v] = true);
        anchor.except_vertices = (0..led.len()).filter(|v| !led[*v] && anchor.contains(place(*v))).collect();
        out.push(anchor);
    }
    out
}

/// Коробка вдоль кости, в которую входят все точки.
fn fitted_cube(from: Vec3, way: Vec3, points: &[Vec3]) -> Anchor {
    let size = way.abs();
    let (x, y, z) = if size.x > size.z && size.x > size.y {
        let z = way.cross(Vec3::Y).normalize();
        (way, z.cross(way).normalize(), z)
    } else if size.y > size.z {
        let x = way.cross(Vec3::Z).normalize();
        (x, way, x.cross(way).normalize())
    } else {
        let y = way.cross(Vec3::X).normalize();
        (y.cross(way).normalize(), y, way)
    };
    let (low, high) = points.iter().map(|p| *p - from).fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(l, h), p| {
        let own = Vec3::new(p.dot(x), p.dot(y), p.dot(z));
        (l.min(own), h.max(own))
    });
    let corner = |a: f32, b: f32, c: f32| from + x * a + y * b + z * c;
    let corners: Vec<Vec3> = [low.y, high.y]
        .into_iter()
        .flat_map(|b| [(low.x, low.z), (low.x, high.z), (high.x, high.z), (high.x, low.z)].map(|(a, c)| corner(a, b, c)))
        .collect();
    let middle = corners.iter().sum::<Vec3>() / 8.0;
    let mut grown = 1.0;
    loop {
        let anchor = Anchor::new(Shape::Cube, corners.iter().map(|p| ((*p - middle) * grown + middle).into()).collect());
        if grown > 1.49 || points.iter().all(|p| anchor.contains(*p)) {
            return anchor;
        }
        grown += 0.05;
    }
}

/// Убрать из анкеров номера, которых в модели нет: анкеры взяты не вместе с ней.
pub fn fit(list: &mut [Anchor], pmx: &Pmx) {
    for anchor in list {
        if usize::try_from(anchor.bone).map_or(true, |b| b >= pmx.bones.len()) {
            anchor.bone = -1;
        }
        for set in [&mut anchor.vertices, &mut anchor.except_vertices] {
            set.retain(|v| *v < pmx.vertices.len());
        }
        for set in [&mut anchor.materials, &mut anchor.except_materials] {
            set.retain(|m| *m < pmx.materials.len());
        }
    }
}

/// Имена костей и материалов и место каждой вершины до правки модели.
pub(crate) struct Before {
    bones: Vec<String>,
    materials: Vec<String>,
    vertices: Option<Vec<[f32; 3]>>,
}

impl Before {
    pub fn of(pmx: &Pmx, list: &[Anchor]) -> Self {
        let masks = list.iter().any(|a| !a.vertices.is_empty() || !a.except_vertices.is_empty());
        Self {
            bones: pmx.bones.iter().map(|b| b.name.clone()).collect(),
            materials: pmx.materials.iter().map(|m| m.name.clone()).collect(),
            vertices: masks.then(|| pmx.vertices.iter().map(|v| v.position).collect()),
        }
    }

    /// Поправить номера в анкерах: кости, материалы и вершины могли сдвинуться.
    pub fn renumber(&self, pmx: &Pmx, list: &mut [Anchor]) {
        let bones = moved(&self.bones, &pmx.bones.iter().map(|b| b.name.as_str()).collect::<Vec<_>>());
        let materials = moved(&self.materials, &pmx.materials.iter().map(|m| m.name.as_str()).collect::<Vec<_>>());
        let vertices = self.vertices.as_ref().filter(|old| old.len() != pmx.vertices.len()).map(|old| {
            // Удаление не меняет порядка: каждая оставшаяся вершина стоит дальше предыдущей.
            let mut next = 0;
            let step = |place: &[f32; 3]| {
                let found = (next..pmx.vertices.len()).find(|n| pmx.vertices[*n].position == *place)?;
                next = found + 1;
                Some(found)
            };
            old.iter().map(step).collect::<Vec<_>>()
        });
        for anchor in list {
            let bone = usize::try_from(anchor.bone).ok().and_then(|b| bones.get(b).copied().flatten());
            anchor.bone = bone.map_or(-1, |b| b as i32);
            for set in [&mut anchor.materials, &mut anchor.except_materials] {
                *set = set.iter().filter_map(|m| materials.get(*m).copied().flatten()).collect();
            }
            for set in [&mut anchor.vertices, &mut anchor.except_vertices].into_iter().filter(|_| vertices.is_some()) {
                *set = set.iter().filter_map(|v| vertices.as_ref()?.get(*v).copied().flatten()).collect();
            }
        }
    }
}

/// Куда попал каждый объект списка. Имя, стоящее на прежнем месте, и простое переименование ничего не меняют.
fn moved(old: &[String], new: &[&str]) -> Vec<Option<usize>> {
    let mut places: HashMap<&str, Vec<usize>> = HashMap::new();
    new.iter().enumerate().for_each(|(n, name)| places.entry(name).or_default().push(n));
    let mut seen: HashMap<&str, usize> = HashMap::new();
    old.iter()
        .enumerate()
        .map(|(n, name)| {
            let turn = seen.entry(name).or_default();
            *turn += 1;
            let same = old.len() == new.len() && new[n] == name;
            let found = places.get(name.as_str()).and_then(|own| own.get(*turn - 1)).copied();
            if same { Some(n) } else { found.or((old.len() == new.len()).then_some(n)) }
        })
        .collect()
}
