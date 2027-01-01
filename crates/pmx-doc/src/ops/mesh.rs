//! Операции над сеткой: слияние вершин, нормали, зеркальная копия, чистка и
//! перенос граней. Счётчики граней у материалов после каждой операции сходятся
//! со списком граней.

use std::collections::{HashMap, HashSet};

use glam::Vec3;
use mmd_format::pmx::{MorphOffsets, Pmx, Skinning, UvOffset, VertexOffset};

use super::{Remap, Removal, material_ranges, retarget_materials, retarget_vertices, skinning_bones};
use crate::Sections;

/// Разделы, которые могут затронуть операции над сеткой.
pub const SECTIONS: Sections =
    Sections::VERTICES.union(Sections::FACES).union(Sections::MATERIALS).union(Sections::MORPHS).union(Sections::SOFT_BODIES);

/// Треугольник: где он начинается в списке граней и какому материалу принадлежит.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Triangle {
    pub start: usize,
    /// `None` — грань не принадлежит ни одному материалу (счётчики в файле не сошлись).
    pub material: Option<usize>,
}

/// Все треугольники модели по порядку. Номер треугольника во всех операциях —
/// его место в этом списке. Обрывки из одного-двух индексов в конце участка
/// материала (испорченный файл) треугольниками не считаются.
pub fn triangles(pmx: &Pmx) -> Vec<Triangle> {
    let ranges = material_ranges(pmx);
    let owned_end = ranges.last().map_or(0, |r| r.end);
    let mut found = Vec::with_capacity(pmx.faces.len() / 3);
    let mut add = |range: std::ops::Range<usize>, material: Option<usize>| {
        found.extend((range.start..range.end.saturating_sub(2)).step_by(3).map(|start| Triangle { start, material }));
    };
    for (material, range) in ranges.into_iter().enumerate() {
        add(range, Some(material));
    }
    add(owned_end..pmx.faces.len(), None);
    found
}

fn corners(pmx: &Pmx, triangle: Triangle) -> [u32; 3] {
    [pmx.faces[triangle.start], pmx.faces[triangle.start + 1], pmx.faces[triangle.start + 2]]
}

fn position(pmx: &Pmx, vertex: u32) -> Option<Vec3> {
    pmx.vertices.get(vertex as usize).map(|v| Vec3::from(v.position)).filter(|p| p.is_finite())
}

/// Пересобрать список граней. Для каждого треугольника `each` получает его
/// номер и вершины и кладёт в выход столько треугольников, сколько нужно:
/// ни одного (удалить), тот же (оставить), другой или несколько. Всё, что
/// положено, остаётся в том же материале.
pub(crate) fn rebuild(pmx: &mut Pmx, mut each: impl FnMut(usize, [u32; 3], &mut Vec<u32>)) {
    let ranges = material_ranges(pmx);
    let owned_end = ranges.last().map_or(0, |r| r.end);
    let mut faces = Vec::with_capacity(pmx.faces.len());
    let mut number = 0;
    let mut pass = |source: &[u32], faces: &mut Vec<u32>| {
        for chunk in source.chunks(3) {
            match chunk {
                [a, b, c] => {
                    each(number, [*a, *b, *c], faces);
                    number += 1;
                }
                // Обрывок участка в испорченном файле переносится как есть.
                rest => faces.extend_from_slice(rest),
            }
        }
    };
    let mut counts = Vec::with_capacity(ranges.len());
    for range in &ranges {
        let before = faces.len();
        pass(&pmx.faces[range.clone()], &mut faces);
        counts.push((faces.len() - before) as i32);
    }
    pass(&pmx.faces[owned_end..], &mut faces);
    for (material, count) in pmx.materials.iter_mut().zip(counts) {
        material.index_count = count;
    }
    pmx.faces = faces;
}

// ───────────────────────────── выбор ─────────────────────────────

/// Номера треугольников, все три вершины которых выбраны.
pub fn selected_triangles(pmx: &Pmx, selected: &[bool]) -> Vec<usize> {
    let chosen = |v: u32| selected.get(v as usize).copied().unwrap_or(false);
    triangles(pmx).into_iter().enumerate().filter(|(_, t)| corners(pmx, *t).into_iter().all(chosen)).map(|(i, _)| i).collect()
}

/// Вершины треугольников с этими номерами, по возрастанию и без повторов.
pub fn triangle_vertices(pmx: &Pmx, numbers: &[usize]) -> Vec<usize> {
    let all = triangles(pmx);
    let mut found: Vec<usize> = numbers.iter().filter_map(|&n| all.get(n)).flat_map(|t| corners(pmx, *t)).map(|v| v as usize).collect();
    found.sort_unstable();
    found.dedup();
    found
}

/// Вершины, не входящие ни в одну грань.
pub fn loose_vertices(pmx: &Pmx) -> Vec<usize> {
    let mut used = vec![false; pmx.vertices.len()];
    for &v in &pmx.faces {
        if let Some(flag) = used.get_mut(v as usize) {
            *flag = true;
        }
    }
    used.iter().enumerate().filter(|(_, used)| !**used).map(|(i, _)| i).collect()
}

// ───────────────────────────── грани ─────────────────────────────

/// Удалить треугольники с этими номерами. Вершины остаются. Возвращает число удалённых.
pub fn remove_triangles(pmx: &mut Pmx, numbers: &[usize]) -> usize {
    let doomed: HashSet<usize> = numbers.iter().copied().collect();
    let mut removed = 0;
    rebuild(pmx, |number, tri, out| {
        if doomed.contains(&number) {
            removed += 1;
        } else {
            out.extend_from_slice(&tri);
        }
    });
    removed
}

/// Развернуть треугольники: лицевая сторона становится изнанкой. Нормали вершин не меняются.
pub fn flip_triangles(pmx: &mut Pmx, numbers: &[usize]) -> usize {
    let chosen: HashSet<usize> = numbers.iter().copied().collect();
    let mut flipped = 0;
    rebuild(pmx, |number, [a, b, c], out| {
        if chosen.contains(&number) {
            flipped += 1;
            out.extend_from_slice(&[a, c, b]);
        } else {
            out.extend_from_slice(&[a, b, c]);
        }
    });
    flipped
}

/// Треугольники, которые ничего не рисуют: с повторяющейся или несуществующей
/// вершиной либо с нулевой площадью.
pub fn degenerate_triangles(pmx: &Pmx) -> Vec<usize> {
    let broken = |[a, b, c]: [u32; 3]| {
        if a == b || b == c || a == c {
            return true;
        }
        match (position(pmx, a), position(pmx, b), position(pmx, c)) {
            (Some(a), Some(b), Some(c)) => (b - a).cross(c - a).length_squared() <= f32::MIN_POSITIVE,
            _ => true,
        }
    };
    triangles(pmx).into_iter().enumerate().filter(|(_, t)| broken(corners(pmx, *t))).map(|(i, _)| i).collect()
}

/// Треугольники, повторяющие более ранний треугольник того же материала на тех
/// же трёх вершинах (в любом порядке обхода). Первый из одинаковых не входит.
pub fn duplicate_triangles(pmx: &Pmx) -> Vec<usize> {
    let mut seen = HashSet::new();
    let mut repeats = Vec::new();
    for (number, triangle) in triangles(pmx).into_iter().enumerate() {
        let mut key = corners(pmx, triangle);
        key.sort_unstable();
        if !seen.insert((triangle.material, key)) {
            repeats.push(number);
        }
    }
    repeats
}

/// Вынести треугольники в новые материалы. Каждый материал, у которого
/// забирают часть граней, получает копию сразу после себя, и грани переходят в
/// неё. Материал, у которого выбраны все грани, не делится. Возвращает номера
/// новых материалов.
pub fn split_material(pmx: &mut Pmx, numbers: &[usize]) -> Vec<usize> {
    let all = triangles(pmx);
    let chosen: HashSet<usize> = numbers.iter().copied().filter(|n| *n < all.len()).collect();
    let (mut total, mut taken) = (vec![0usize; pmx.materials.len()], vec![0usize; pmx.materials.len()]);
    for (number, triangle) in all.iter().enumerate() {
        if let Some(material) = triangle.material {
            total[material] += 1;
            taken[material] += usize::from(chosen.contains(&number));
        }
    }
    let splits = |material: usize| taken[material] > 0 && taken[material] < total[material];
    if !(0..pmx.materials.len()).any(splits) {
        return Vec::new();
    }

    let ranges = material_ranges(pmx);
    let owned_end = ranges.last().map_or(0, |r| r.end);
    let mut faces = Vec::with_capacity(pmx.faces.len());
    let mut materials = Vec::with_capacity(pmx.materials.len() + 1);
    let mut created = Vec::new();
    let mut number = 0;
    for (index, range) in ranges.iter().enumerate() {
        let mut moved = Vec::new();
        let before = faces.len();
        for chunk in pmx.faces[range.clone()].chunks(3) {
            if chunk.len() == 3 {
                if splits(index) && chosen.contains(&number) {
                    moved.extend_from_slice(chunk)
                } else {
                    faces.extend_from_slice(chunk)
                }
                number += 1;
            } else {
                faces.extend_from_slice(chunk);
            }
        }
        let mut material = pmx.materials[index].clone();
        material.index_count = (faces.len() - before) as i32;
        let mut copy = material.clone();
        materials.push(material);
        if splits(index) {
            copy.name.push('+');
            if !copy.name_en.is_empty() {
                copy.name_en.push('+');
            }
            copy.index_count = moved.len() as i32;
            faces.extend_from_slice(&moved);
            created.push(materials.len());
            materials.push(copy);
        }
    }
    faces.extend_from_slice(&pmx.faces[owned_end..]);
    // Ссылки на материалы, стоящие после каждого нового, сдвигаются.
    for (len, &at) in (pmx.materials.len()..).zip(&created) {
        retarget_materials(pmx, &Remap::insertion(len, at));
    }
    pmx.faces = faces;
    pmx.materials = materials;
    created
}

// ───────────────────────────── вершины ─────────────────────────────

/// Для каждой вершины, у которой среди переданных нашлась более ранняя вершина
/// не дальше `distance` и совместимая с ней, — номер этой более ранней.
fn representatives(pmx: &Pmx, vertices: &[usize], distance: f32, compatible: impl Fn(usize, usize) -> bool) -> HashMap<usize, usize> {
    let distance = if distance.is_finite() { distance.max(0.0) } else { 0.0 };
    // Пространство разбито на клетки: соседей ищут только в своей клетке и рядом.
    let cell = distance.max(1e-6);
    let key = |p: Vec3| ((p.x / cell).floor() as i64, (p.y / cell).floor() as i64, (p.z / cell).floor() as i64);
    let mut grid: HashMap<(i64, i64, i64), Vec<(usize, Vec3)>> = HashMap::new();
    let mut merged = HashMap::new();
    let mut seen = HashSet::new();
    let mut ordered: Vec<usize> = vertices.iter().copied().filter(|v| seen.insert(*v)).collect();
    ordered.sort_unstable();
    for vertex in ordered {
        let Some(point) = u32::try_from(vertex).ok().and_then(|v| position(pmx, v)) else { continue };
        let home = key(point);
        let mut found = None;
        'search: for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    let Some(kept) = grid.get(&(home.0 + dx, home.1 + dy, home.2 + dz)) else { continue };
                    if let Some((other, _)) = kept.iter().find(|(other, at)| at.distance(point) <= distance && compatible(*other, vertex)) {
                        found = Some(*other);
                        break 'search;
                    }
                }
            }
        }
        match found {
            Some(other) => drop(merged.insert(vertex, other)),
            None => grid.entry(home).or_default().push((vertex, point)),
        }
    }
    merged
}

/// Кучки прежнего редактора: вокруг каждой ещё свободной вершины из `seeds` собираются
/// свободные вершины из `among`, стоящие ближе `distance`. Она в кучке первая;
/// одиночки не возвращаются.
pub(crate) fn clusters(pmx: &Pmx, seeds: &[usize], among: impl IntoIterator<Item = usize>, distance: f32) -> Vec<Vec<usize>> {
    let place = |v: usize| u32::try_from(v).ok().and_then(|v| position(pmx, v));
    let cell = distance.max(1e-6);
    let key = |p: Vec3| (p / cell).floor().to_array().map(|k| k as i64);
    let mut grid: HashMap<[i64; 3], Vec<(usize, Vec3)>> = HashMap::new();
    for (vertex, at) in among.into_iter().filter_map(|v| Some((v, place(v)?))) {
        grid.entry(key(at)).or_default().push((vertex, at));
    }
    let mut taken = HashSet::new();
    let mut found = Vec::new();
    for &seed in seeds {
        let Some(at) = place(seed).filter(|_| !taken.contains(&seed)) else { continue };
        let mut near = std::collections::BTreeSet::new();
        for n in 0..27 {
            let step = [n % 3 - 1, n / 3 % 3 - 1, n / 9 - 1];
            let home = key(at);
            let Some(there) = grid.get(&[0, 1, 2].map(|k| home[k].saturating_add(step[k]))) else { continue };
            let close = |(v, p): &&(usize, Vec3)| *v != seed && p.distance_squared(at) < distance * distance && !taken.contains(v);
            near.extend(there.iter().filter(close).map(|(v, _)| *v));
        }
        if !near.is_empty() {
            let cluster: Vec<usize> = std::iter::once(seed).chain(near).collect();
            taken.extend(cluster.iter().copied());
            found.push(cluster);
        }
    }
    found
}

/// Общая нормаль у всех вершин каждой кучки.
pub(crate) fn share_normals(pmx: &mut Pmx, clusters: &[Vec<usize>]) {
    let mut normals = HashMap::new();
    for cluster in clusters {
        let sum: Vec3 = cluster.iter().map(|v| Vec3::from(pmx.vertices[*v].normal)).sum();
        normals.extend(cluster.iter().map(|v| (*v, sum)));
    }
    set_normals(pmx, normals);
}

/// Что должно совпадать у вершин, чтобы их можно было слить.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WeldMatch {
    /// Текстурные координаты: иначе по шву развёртки текстура поедет.
    pub uv: bool,
    /// Нормали: иначе жёсткое ребро станет сглаженным.
    pub normal: bool,
}

/// Слить вершины из `vertices`, стоящие не дальше `distance` друг от друга:
/// из каждой кучки остаётся вершина с наименьшим номером, грани переходят на
/// неё, а треугольники, у которых после этого совпали две вершины, удаляются.
/// Привязка, нормаль и строки морфов берутся от оставшейся вершины.
pub fn weld(pmx: &mut Pmx, vertices: &[usize], distance: f32, matching: WeldMatch) -> (Remap, Removal) {
    let same_uv = |a: usize, b: usize| {
        let (a, b) = (pmx.vertices[a].uv, pmx.vertices[b].uv);
        (a[0] - b[0]).abs() <= 1e-4 && (a[1] - b[1]).abs() <= 1e-4
    };
    // Нормали совпадают, если расходятся меньше чем на пару градусов.
    let same_normal = |a: usize, b: usize| Vec3::from(pmx.vertices[a].normal).dot(Vec3::from(pmx.vertices[b].normal)) > 0.999;
    let merged =
        representatives(pmx, vertices, distance, |a, b| (!matching.uv || same_uv(a, b)) && (!matching.normal || same_normal(a, b)));
    absorb(pmx, &merged, |_, [a, b, c]| a == b || b == c || a == c)
}

/// Заменить вершины другими (`merged`: кого — кем) и удалить их вместе с гранями,
/// которые от этого стали лишними: `spare` видит углы грани до замены и после.
pub(crate) fn absorb(pmx: &mut Pmx, merged: &HashMap<usize, usize>, spare: impl Fn([u32; 3], [u32; 3]) -> bool) -> (Remap, Removal) {
    let mut collapsed = 0;
    if !merged.is_empty() {
        let kept = |v: u32| merged.get(&(v as usize)).map_or(v, |k| *k as u32);
        rebuild(pmx, |_, corners, out| {
            let after = corners.map(kept);
            if spare(corners, after) {
                collapsed += 1;
            } else {
                out.extend_from_slice(&after);
            }
        });
    }
    let gone: Vec<usize> = merged.keys().copied().collect();
    let map = Remap::removal(pmx.vertices.len(), &gone);
    retarget_vertices(pmx, &map);
    map.apply(&mut pmx.vertices);
    (map, Removal { vertices: gone.len(), triangles: collapsed, joints: 0 })
}

/// Пересчитать нормали вершин по граням, в которые они входят: большая грань
/// весит больше. Вершина без граней или с вырожденными гранями не меняется.
/// Возвращает число изменённых вершин.
pub fn recompute_normals(pmx: &mut Pmx, vertices: &[usize]) -> usize {
    normals_of_faces(pmx, vertices, |normal| normal)
}

/// То же, но все грани весят поровну, как бы ни различались по величине.
pub fn average_face_normals(pmx: &mut Pmx, vertices: &[usize]) -> usize {
    normals_of_faces(pmx, vertices, Vec3::normalize_or_zero)
}

/// `weigh` получает векторное произведение сторон грани: его длина — удвоенная площадь.
/// Вершина, грани которой смотрят навстречу и гасят друг друга, не меняется.
fn normals_of_faces(pmx: &mut Pmx, vertices: &[usize], weigh: fn(Vec3) -> Vec3) -> usize {
    let mut sums: HashMap<usize, (Vec3, f32)> =
        vertices.iter().filter(|v| **v < pmx.vertices.len()).map(|v| (*v, (Vec3::ZERO, 0.0))).collect();
    for triangle in triangles(pmx) {
        let [a, b, c] = corners(pmx, triangle);
        let (Some(pa), Some(pb), Some(pc)) = (position(pmx, a), position(pmx, b), position(pmx, c)) else { continue };
        // Лицевая сторона в PMX обходится по часовой стрелке: так векторное произведение смотрит наружу.
        let normal = weigh((pb - pa).cross(pc - pa));
        for vertex in [a, b, c] {
            if let Some((sum, whole)) = sums.get_mut(&(vertex as usize)) {
                *sum += normal;
                *whole += normal.length();
            }
        }
    }
    // Гасят не до нуля, а до ошибки округления.
    let directions = sums.into_iter().filter(|(_, (sum, whole))| sum.length() > whole * 1e-5).map(|(v, (sum, _))| (v, sum));
    set_normals(pmx, directions.collect())
}

/// Развернуть нормали вершин в обратную сторону.
pub fn flip_normals(pmx: &mut Pmx, vertices: &[usize]) -> usize {
    let mut seen = HashSet::new();
    let mut flipped = 0;
    for &vertex in vertices {
        if let Some(v) = pmx.vertices.get_mut(vertex).filter(|_| seen.insert(vertex)) {
            v.normal = v.normal.map(|n| -n);
            flipped += 1;
        }
    }
    flipped
}

/// Сгладить нормали на швах: вершины из `vertices`, стоящие в одной точке (не
/// дальше `distance`), получают общую нормаль — среднюю из своих. Сами вершины
/// остаются раздельными, шов развёртки не трогается, но перестаёт быть виден в освещении.
pub fn smooth_normals(pmx: &mut Pmx, vertices: &[usize], distance: f32) -> usize {
    let merged = representatives(pmx, vertices, distance, |_, _| true);
    // Сумма нормалей каждой кучки копится на её первой вершине.
    let mut sums: HashMap<usize, Vec3> = HashMap::new();
    for (&vertex, &kept) in &merged {
        let sum = sums.entry(kept).or_insert_with(|| Vec3::from(pmx.vertices[kept].normal));
        *sum += Vec3::from(pmx.vertices[vertex].normal);
    }
    let mut per_vertex = sums.clone();
    per_vertex.extend(merged.iter().map(|(&vertex, &kept)| (vertex, sums[&kept])));
    set_normals(pmx, per_vertex)
}

/// Записать вершинам нормали вдоль данных векторов; нулевые и нечисловые пропускаются.
fn set_normals(pmx: &mut Pmx, directions: HashMap<usize, Vec3>) -> usize {
    let mut changed = 0;
    for (vertex, direction) in directions {
        let Some(normal) = direction.try_normalize().filter(|n| n.is_finite()) else { continue };
        let normal: [f32; 3] = normal.into();
        if pmx.vertices[vertex].normal != normal {
            pmx.vertices[vertex].normal = normal;
            changed += 1;
        }
    }
    changed
}

/// Имя парной кости с другой стороны тела: «左腕» ↔ «右腕», «arm_L» ↔ «arm_R».
pub(crate) fn other_side(name: &str) -> Option<String> {
    for (a, b) in [("左", "右"), ("Left", "Right"), ("left", "right")] {
        for (from, to) in [(a, b), (b, a)] {
            if name.contains(from) {
                return Some(name.replacen(from, to, 1));
            }
        }
    }
    for (a, b) in [("_L", "_R"), (".L", ".R"), (" L", " R"), ("_l", "_r"), (".l", ".r")] {
        for (from, to) in [(a, b), (b, a)] {
            if let Some(stem) = name.strip_suffix(from) {
                return Some(format!("{stem}{to}"));
            }
        }
    }
    None
}

/// Что появилось после зеркального копирования.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mirrored {
    /// Номер первой новой вершины; новые вершины стоят в конце списка подряд.
    pub first_vertex: usize,
    pub vertices: usize,
    pub triangles: usize,
}

/// Зеркальная копия вершин относительно плоскости X = 0, вместе с гранями,
/// все три вершины которых копируются. Копии привязаны к парным костям другой
/// стороны («左…» ↔ «右…»), если такие есть. Строки вершинных и UV-морфов для
/// копий повторяются (смещение по X отражается). Копии граней встают в те же материалы.
pub fn mirror(pmx: &mut Pmx, vertices: &[usize]) -> Mirrored {
    let first_vertex = pmx.vertices.len();
    let mut chosen: Vec<usize> = vertices.iter().copied().filter(|v| *v < first_vertex).collect();
    chosen.sort_unstable();
    chosen.dedup();
    if chosen.is_empty() {
        return Mirrored { first_vertex, ..Mirrored::default() };
    }
    let copy_of: HashMap<u32, u32> = chosen.iter().enumerate().map(|(n, v)| (*v as u32, (first_vertex + n) as u32)).collect();

    let by_name: HashMap<&str, usize> = pmx.bones.iter().enumerate().rev().map(|(i, b)| (b.name.as_str(), i)).collect();
    let paired: Vec<i32> = pmx
        .bones
        .iter()
        .enumerate()
        .map(|(i, b)| other_side(&b.name).and_then(|name| by_name.get(name.as_str()).copied()).unwrap_or(i) as i32)
        .collect();
    let flip = |v: [f32; 3]| [-v[0], v[1], v[2]];
    for &vertex in &chosen {
        let mut copy = pmx.vertices[vertex].clone();
        copy.position = flip(copy.position);
        copy.normal = flip(copy.normal);
        for bone in skinning_bones(&mut copy.skinning) {
            if let Some(pair) = usize::try_from(*bone).ok().and_then(|b| paired.get(b)) {
                *bone = *pair;
            }
        }
        if let Skinning::Sdef { c, r0, r1, .. } = &mut copy.skinning {
            (*c, *r0, *r1) = (flip(*c), flip(*r0), flip(*r1));
        }
        pmx.vertices.push(copy);
    }

    let mut added = 0;
    rebuild(pmx, |_, [a, b, c], out| {
        out.extend_from_slice(&[a, b, c]);
        // Отражение выворачивает грань наизнанку, поэтому обход меняется на обратный.
        if let (Some(a), Some(b), Some(c)) = (copy_of.get(&a), copy_of.get(&b), copy_of.get(&c)) {
            out.extend_from_slice(&[*a, *c, *b]);
            added += 1;
        }
    });

    for morph in &mut pmx.morphs {
        match &mut morph.offsets {
            MorphOffsets::Vertex(rows) => {
                let copies: Vec<VertexOffset> =
                    rows.iter().filter_map(|r| Some(VertexOffset { vertex: *copy_of.get(&r.vertex)?, offset: flip(r.offset) })).collect();
                rows.extend(copies);
            }
            MorphOffsets::Uv { offsets, .. } => {
                let copies: Vec<UvOffset> =
                    offsets.iter().filter_map(|r| Some(UvOffset { vertex: *copy_of.get(&r.vertex)?, offset: r.offset })).collect();
                offsets.extend(copies);
            }
            _ => {}
        }
    }
    Mirrored { first_vertex, vertices: chosen.len(), triangles: added }
}

#[cfg(test)]
mod tests {
    use mmd_format::pmx::{Bone, Material, MaterialOffset, MaterialOp, Morph, MorphPanel, Vertex};

    use super::*;

    /// Квадрат из двух треугольников в двух материалах, лицом к −Z:
    /// вершины 0 (−1, 0), 1 (−1, 2), 2 (1, 2), 3 (1, 0).
    fn square() -> Pmx {
        let mut pmx = Pmx::default();
        for (x, y) in [(-1.0, 0.0), (-1.0, 2.0), (1.0, 2.0), (1.0, 0.0)] {
            pmx.vertices.push(Vertex { position: [x, y, 0.0], normal: [0.0, 0.0, -1.0], uv: [x, y], ..Vertex::default() });
        }
        pmx.faces = vec![0, 1, 2, 0, 2, 3];
        pmx.materials.push(Material { name: "а".into(), index_count: 3, ..Material::default() });
        pmx.materials.push(Material { name: "б".into(), index_count: 3, ..Material::default() });
        pmx
    }

    fn counts(pmx: &Pmx) -> Vec<i32> {
        pmx.materials.iter().map(|m| m.index_count).collect()
    }

    #[test]
    fn triangles_are_numbered_through_materials_and_selected_by_their_vertices() {
        let mut pmx = square();
        pmx.faces.extend([3, 2, 1]);
        let all = triangles(&pmx);
        assert_eq!(all.len(), 3);
        assert_eq!((all[1].material, all[2].material), (Some(1), None), "грань вне материалов тоже считается");
        assert_eq!(selected_triangles(&pmx, &[true, true, true, false]), vec![0]);
        assert_eq!(selected_triangles(&pmx, &[true; 4]), vec![0, 1, 2]);
        assert_eq!(triangle_vertices(&pmx, &[1, 9]), vec![0, 2, 3]);
        pmx.vertices.push(Vertex::default());
        assert_eq!(loose_vertices(&pmx), vec![4]);
    }

    #[test]
    fn faces_are_removed_flipped_and_cleaned_keeping_material_counts() {
        let mut pmx = square();
        // Повтор первой грани в другом порядке обхода, грань с повторной вершиной и грань нулевой площади.
        pmx.faces = vec![0, 1, 2, 2, 1, 0, 0, 0, 3, 0, 2, 3];
        pmx.vertices.push(Vertex { position: [0.0, 1.0, 0.0], ..Vertex::default() });
        pmx.faces.extend([0, 4, 2]);
        (pmx.materials[0].index_count, pmx.materials[1].index_count) = (9, 6);
        assert_eq!(duplicate_triangles(&pmx), vec![1]);
        assert_eq!(degenerate_triangles(&pmx), vec![2, 4], "вершина 4 лежит на отрезке 0–2: площадь нулевая");

        assert_eq!(flip_triangles(&mut pmx, &[0]), 1);
        assert_eq!(pmx.faces[..3], [0, 2, 1]);
        assert_eq!(remove_triangles(&mut pmx, &[1, 2, 4, 77]), 3);
        assert_eq!(pmx.faces, vec![0, 2, 1, 0, 2, 3]);
        assert_eq!(counts(&pmx), [3, 3]);
        assert_eq!(pmx.vertices.len(), 5, "вершины при удалении граней остаются");
    }

    #[test]
    fn a_material_is_split_and_references_to_later_materials_follow() {
        let mut pmx = square();
        pmx.faces = vec![0, 1, 2, 0, 2, 3, 3, 2, 1];
        (pmx.materials[0].index_count, pmx.materials[1].index_count) = (6, 3);
        let offsets = MorphOffsets::Material(vec![MaterialOffset { material: 1, ..crate::morphs::neutral_material(MaterialOp::Add) }]);
        pmx.morphs.push(Morph { name: "м".into(), name_en: String::new(), panel: MorphPanel::Other, offsets });

        // Из материала «а» забирают одну грань из двух; у «б» выбрана единственная — он не делится.
        assert_eq!(split_material(&mut pmx, &[1, 2]), vec![1]);
        let names: Vec<&str> = pmx.materials.iter().map(|m| m.name.as_str()).collect();
        assert_eq!(names, ["а", "а+", "б"]);
        assert_eq!(counts(&pmx), [3, 3, 3]);
        assert_eq!(pmx.faces, vec![0, 1, 2, 0, 2, 3, 3, 2, 1]);
        let MorphOffsets::Material(rows) = &pmx.morphs[0].offsets else { panic!() };
        assert_eq!(rows[0].material, 2, "морф по-прежнему указывает на материал «б»");
        assert!(split_material(&mut pmx, &[0]).is_empty(), "выбраны все грани материала — делить нечего");
    }

    #[test]
    fn welding_joins_close_vertices_and_drops_collapsed_triangles() {
        let mut pmx = square();
        // Вершина 4 совпадает с вершиной 2, но лежит по другую сторону шва развёртки;
        // вершина 5 почти совпадает с вершиной 0.
        pmx.vertices.push(Vertex { uv: [9.0, 9.0], ..pmx.vertices[2].clone() });
        pmx.vertices.push(Vertex { position: [-1.0, 0.00005, 0.0], ..pmx.vertices[0].clone() });
        pmx.faces = vec![0, 1, 4, 5, 2, 3, 0, 5, 1];
        (pmx.materials[0].index_count, pmx.materials[1].index_count) = (3, 6);
        let offsets =
            MorphOffsets::Vertex(vec![VertexOffset { vertex: 5, offset: [1.0; 3] }, VertexOffset { vertex: 3, offset: [2.0; 3] }]);
        pmx.morphs.push(Morph { name: "м".into(), name_en: String::new(), panel: MorphPanel::Other, offsets });

        let mut seams_kept = pmx.clone();
        let (strict, loose) = (WeldMatch { uv: true, normal: true }, WeldMatch { uv: false, normal: false });
        let (_, removal) = weld(&mut seams_kept, &[0, 1, 2, 3, 4, 5], 0.001, strict);
        assert_eq!((removal.vertices, removal.triangles), (1, 1), "через шов вершины не сливаются");
        assert_eq!(seams_kept.faces, vec![0, 1, 4, 0, 2, 3]);
        assert_eq!(counts(&seams_kept), [3, 3]);
        let MorphOffsets::Vertex(rows) = &seams_kept.morphs[0].offsets else { panic!() };
        assert_eq!(rows.as_slice(), [VertexOffset { vertex: 3, offset: [2.0; 3] }], "строка слитой вершины ушла вместе с ней");

        // Вершина с другой нормалью — жёсткое ребро: без разрешения она не сливается.
        let mut edged = pmx.clone();
        edged.vertices[5].normal = [0.0, 1.0, 0.0];
        assert_eq!(weld(&mut edged, &[0, 5], 0.001, strict).1.vertices, 0);
        assert_eq!(weld(&mut edged, &[0, 5], 0.001, WeldMatch { uv: true, normal: false }).1.vertices, 1);

        let (map, removal) = weld(&mut pmx, &[0, 1, 2, 3, 4, 5], 0.001, loose);
        assert_eq!((removal.vertices, removal.triangles), (2, 1));
        assert_eq!(pmx.faces, vec![0, 1, 2, 0, 2, 3]);
        assert_eq!(pmx.vertices.len(), 4);
        assert_eq!(map.of(3), Some(3));
        // Вершины вне списка не трогаются, даже если стоят рядом.
        let mut pmx = square();
        pmx.vertices.push(pmx.vertices[0].clone());
        assert_eq!(weld(&mut pmx, &[1, 2, 3, 4], 0.5, loose).1.vertices, 0);
    }

    #[test]
    fn faces_of_any_size_can_weigh_the_same_in_a_normal() {
        // У первой вершины большая грань смотрит вперёд, а маленькая — вбок.
        let at = |position| Vertex { position, normal: [0.0, 1.0, 0.0], ..Vertex::default() };
        let vertices = [[0.0; 3], [0.0, 10.0, 0.0], [10.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0, 0.0]].map(at).to_vec();
        let material = Material { index_count: 6, ..Material::default() };
        let pmx = Pmx { vertices, faces: vec![0, 1, 2, 0, 3, 4], materials: vec![material], ..Pmx::default() };
        let (mut even, mut by_size) = (pmx.clone(), pmx);
        assert_eq!((average_face_normals(&mut even, &[0]), recompute_normals(&mut by_size, &[0])), (1, 1));
        let half = std::f32::consts::FRAC_1_SQRT_2;
        assert!(Vec3::from(even.vertices[0].normal).distance(Vec3::new(-half, 0.0, -half)) < 1e-6);
        assert!(by_size.vertices[0].normal[2] < -0.99);
    }

    #[test]
    fn normals_are_rebuilt_from_faces_flipped_and_smoothed_across_seams() {
        let mut pmx = square();
        for v in &mut pmx.vertices {
            v.normal = [0.0, 1.0, 0.0];
        }
        assert_eq!(recompute_normals(&mut pmx, &[0, 1, 2]), 3);
        assert_eq!(pmx.vertices[0].normal, [0.0, 0.0, -1.0], "лицо квадрата смотрит в сторону −Z");
        assert_eq!(pmx.vertices[3].normal, [0.0, 1.0, 0.0], "невыбранная вершина не тронута");
        assert_eq!(flip_normals(&mut pmx, &[0, 0, 9]), 1);
        assert_eq!(pmx.vertices[0].normal, [0.0, 0.0, 1.0]);

        // Две вершины в одной точке с нормалями вправо и вверх получают общую — по диагонали.
        let mut pmx = Pmx::default();
        pmx.vertices.push(Vertex { normal: [1.0, 0.0, 0.0], ..Vertex::default() });
        pmx.vertices.push(Vertex { normal: [0.0, 1.0, 0.0], ..Vertex::default() });
        pmx.vertices.push(Vertex { position: [5.0, 0.0, 0.0], normal: [0.0, 0.0, 1.0], ..Vertex::default() });
        assert_eq!(smooth_normals(&mut pmx, &[0, 1, 2], 0.001), 2);
        let diagonal = std::f32::consts::FRAC_1_SQRT_2;
        for v in &pmx.vertices[..2] {
            assert!((v.normal[0] - diagonal).abs() < 1e-6 && (v.normal[1] - diagonal).abs() < 1e-6, "{:?}", v.normal);
        }
        assert_eq!(pmx.vertices[2].normal, [0.0, 0.0, 1.0]);
    }

    #[test]
    fn a_mirror_copy_lands_on_the_other_side_with_paired_bones_and_flipped_faces() {
        let mut pmx = square();
        for v in &mut pmx.vertices {
            v.position[0] += 3.0;
        }
        pmx.bones.push(Bone { name: "左腕".into(), ..Bone::default() });
        pmx.bones.push(Bone { name: "右腕".into(), ..Bone::default() });
        pmx.bones.push(Bone { name: "頭".into(), ..Bone::default() });
        pmx.vertices[1].skinning = Skinning::Bdef2 { bones: [1, 2], weight: 0.25 };
        let offsets = MorphOffsets::Vertex(vec![VertexOffset { vertex: 1, offset: [0.5, 1.0, 0.0] }]);
        pmx.morphs.push(Morph { name: "м".into(), name_en: String::new(), panel: MorphPanel::Other, offsets });

        // Копируются вершины первой грани.
        let made = mirror(&mut pmx, &[0, 1, 2]);
        assert_eq!(made, Mirrored { first_vertex: 4, vertices: 3, triangles: 1 });
        assert_eq!(pmx.vertices[5].position, [-2.0, 2.0, 0.0]);
        assert_eq!(pmx.vertices[4].skinning, Skinning::Bdef1 { bone: 1 }, "«左腕» сменилась на «右腕»");
        assert_eq!(pmx.vertices[5].skinning, Skinning::Bdef2 { bones: [0, 2], weight: 0.25 }, "кость без пары осталась");
        assert_eq!(pmx.faces, vec![0, 1, 2, 4, 6, 5, 0, 2, 3]);
        assert_eq!(counts(&pmx), [6, 3], "копия грани встала в тот же материал");
        let MorphOffsets::Vertex(rows) = &pmx.morphs[0].offsets else { panic!() };
        assert_eq!(rows[1], VertexOffset { vertex: 5, offset: [-0.5, 1.0, 0.0] });
        // Копия обращена лицом туда же, куда и оригинал.
        let before = pmx.vertices[4].normal;
        recompute_normals(&mut pmx, &[4]);
        assert_eq!(pmx.vertices[4].normal, before);

        assert_eq!(other_side("arm_L").as_deref(), Some("arm_R"));
        assert_eq!(other_side("RightLeg").as_deref(), Some("LeftLeg"));
        assert_eq!(other_side("頭"), None);
    }
}
