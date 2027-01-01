//! Правка формы сетки: нож, выдавливание, отрыв граней, выравнивание,
//! расширение выбора, виды привязки вершин.

use std::collections::{BTreeSet, HashMap};

use glam::Vec3;
use mmd_format::pmx::*;

use super::mesh::{self, rebuild};
use crate::weights;

/// Добавить грань в конец материала; без материала или с несуществующим — в последний,
/// а если материалов нет, создаётся новый.
pub fn add_triangle(pmx: &mut Pmx, material: Option<usize>, face: [u32; 3]) {
    if pmx.materials.is_empty() {
        pmx.materials
            .push(Material { name: "материал".into(), diffuse: [0.8, 0.8, 0.8, 1.0], ambient: [0.4; 3], ..Material::default() });
    }
    let material = material.filter(|m| *m < pmx.materials.len()).unwrap_or(pmx.materials.len() - 1);
    let end = super::material_ranges(pmx)[material].end;
    pmx.faces.splice(end..end, face);
    pmx.materials[material].index_count += 3;
}

/// Вершины с одинаковыми координатами считаются одной точкой: так сетка
/// остаётся связной через швы развёртки.
fn places(pmx: &Pmx) -> (Vec<usize>, usize) {
    let mut known: HashMap<[u32; 3], usize> = HashMap::new();
    let of = pmx
        .vertices
        .iter()
        .map(|v| {
            let next = known.len();
            // Минус ноль и ноль — одно место.
            *known.entry(v.position.map(|c| (c + 0.0).to_bits())).or_insert(next)
        })
        .collect();
    (of, known.len())
}

/// Расширить выбор: добавить все вершины граней, которых он касается.
pub fn grow(pmx: &Pmx, selected: &[usize]) -> Vec<usize> {
    let (place, count) = places(pmx);
    let mut on = vec![false; count];
    selected.iter().filter_map(|v| place.get(*v)).for_each(|p| on[*p] = true);
    let mut next = on.clone();
    for face in pmx.faces.as_chunks::<3>().0 {
        let Some(corners) = corners_of(&place, face) else { continue };
        if corners.iter().any(|p| on[*p]) {
            corners.iter().for_each(|p| next[*p] = true);
        }
    }
    (0..place.len()).filter(|v| next[place[*v]]).collect()
}

/// Сузить выбор на один ряд граней.
pub fn shrink(pmx: &Pmx, selected: &[usize]) -> Vec<usize> {
    let mut outside = vec![true; pmx.vertices.len()];
    selected.iter().for_each(|v| {
        if let Some(slot) = outside.get_mut(*v) {
            *slot = false;
        }
    });
    let rest: Vec<usize> = (0..outside.len()).filter(|v| outside[*v]).collect();
    let near: BTreeSet<usize> = grow(pmx, &rest).into_iter().collect();
    selected.iter().copied().filter(|v| !near.contains(v)).collect()
}

fn corners_of(place: &[usize], face: &[u32; 3]) -> Option<[usize; 3]> {
    Some([*place.get(face[0] as usize)?, *place.get(face[1] as usize)?, *place.get(face[2] as usize)?])
}

/// Все вершины кусков сетки, в которые попал выбор.
pub fn linked(pmx: &Pmx, selected: &[usize]) -> Vec<usize> {
    let (place, count) = places(pmx);
    let mut root: Vec<usize> = (0..count).collect();
    fn find(root: &mut [usize], mut i: usize) -> usize {
        while root[i] != i {
            root[i] = root[root[i]];
            i = root[i];
        }
        i
    }
    for face in pmx.faces.as_chunks::<3>().0 {
        if let Some([a, b, c]) = corners_of(&place, face) {
            let (a, b, c) = (find(&mut root, a), find(&mut root, b), find(&mut root, c));
            root[b] = a;
            root[c] = a;
        }
    }
    let wanted: BTreeSet<usize> = selected.iter().filter_map(|v| place.get(*v)).map(|p| find(&mut root, *p)).collect();
    (0..place.len()).filter(|v| wanted.contains(&find(&mut root, place[*v]))).collect()
}

/// Вершины одной половины модели: `right` — правая рука модели (X < 0).
pub fn half(pmx: &Pmx, right: bool) -> Vec<usize> {
    let side = |x: f32| if right { x < -1e-5 } else { x > 1e-5 };
    pmx.vertices.iter().enumerate().filter(|(_, v)| side(v.position[0])).map(|(i, _)| i).collect()
}

/// Выровнять вершины по осям `axes`: по значению `target`, а без него — по среднему.
pub fn align(pmx: &mut Pmx, vertices: &[usize], axes: [bool; 3], target: Option<[f32; 3]>) {
    let chosen: Vec<usize> = vertices.iter().copied().filter(|v| *v < pmx.vertices.len()).collect();
    if chosen.is_empty() {
        return;
    }
    let sum = chosen.iter().fold(Vec3::ZERO, |sum, v| sum + Vec3::from(pmx.vertices[*v].position));
    let place = target.unwrap_or((sum / chosen.len() as f32).into());
    for v in chosen {
        for axis in (0..3).filter(|axis| axes[*axis]) {
            pmx.vertices[v].position[axis] = place[axis];
        }
    }
}

/// Разгладить форму: каждая вершина сдвигается к среднему соседей на долю `amount`.
pub fn relax(pmx: &mut Pmx, vertices: &[usize], amount: f32) {
    let (place, count) = places(pmx);
    let mut near: Vec<BTreeSet<usize>> = vec![BTreeSet::new(); count];
    let mut at = vec![Vec3::ZERO; count];
    pmx.vertices.iter().zip(&place).for_each(|(v, p)| at[*p] = v.position.into());
    for face in pmx.faces.as_chunks::<3>().0 {
        if let Some([a, b, c]) = corners_of(&place, face) {
            for (x, y) in [(a, b), (b, c), (c, a)] {
                if x != y {
                    near[x].insert(y);
                    near[y].insert(x);
                }
            }
        }
    }
    for &v in vertices.iter().filter(|v| **v < place.len()) {
        let around = &near[place[v]];
        if !around.is_empty() {
            let mean = around.iter().fold(Vec3::ZERO, |sum, p| sum + at[*p]) / around.len() as f32;
            pmx.vertices[v].position = at[place[v]].lerp(mean, amount.clamp(0.0, 1.0)).into();
        }
    }
}

/// Скопировать вершины вместе со строками морфов, в которых они участвуют.
fn copy_vertices(pmx: &mut Pmx, vertices: impl IntoIterator<Item = u32>) -> HashMap<u32, u32> {
    let mut copies = HashMap::new();
    for v in vertices {
        let end = pmx.vertices.len() as u32;
        if *copies.entry(v).or_insert(end) == end {
            pmx.vertices.push(pmx.vertices[v as usize].clone());
        }
    }
    copy_rows(pmx, |v| copies.get(&v).map_or(&[], std::slice::from_ref));
    copies
}

/// Повторить строки морфов для копий, которые `copies` назовёт у вершины.
fn copy_rows<'a>(pmx: &mut Pmx, copies: impl Fn(u32) -> &'a [u32]) {
    for morph in &mut pmx.morphs {
        match &mut morph.offsets {
            MorphOffsets::Vertex(rows) => {
                let more: Vec<_> = rows.iter().flat_map(|r| copies(r.vertex).iter().map(|v| VertexOffset { vertex: *v, ..*r })).collect();
                rows.extend(more);
            }
            MorphOffsets::Uv { offsets, .. } => {
                let more: Vec<_> = offsets.iter().flat_map(|r| copies(r.vertex).iter().map(|v| UvOffset { vertex: *v, ..*r })).collect();
                offsets.extend(more);
            }
            _ => {}
        }
    }
}

fn sound_faces(pmx: &Pmx, numbers: &[usize]) -> Vec<(usize, [u32; 3])> {
    let all = mesh::triangles(pmx);
    let mut numbers = numbers.to_vec();
    numbers.sort_unstable();
    numbers.dedup();
    numbers
        .into_iter()
        .filter_map(|n| Some((n, all.get(n)?.start)))
        .map(|(n, start)| (n, [pmx.faces[start], pmx.faces[start + 1], pmx.faces[start + 2]]))
        .filter(|(_, f)| f.iter().all(|v| (*v as usize) < pmx.vertices.len()))
        .collect()
}

/// Оторвать грани от остальной сетки: общие с ней вершины раздваиваются.
/// С `each` каждая грань отрывается и от соседних выбранных.
pub fn detach(pmx: &mut Pmx, numbers: &[usize], each: bool) -> usize {
    let chosen = sound_faces(pmx, numbers);
    let before = pmx.vertices.len();
    let mut replaced: HashMap<usize, [u32; 3]> = HashMap::new();
    if each {
        // Первая грань вершины оставляет её себе, остальные получают копии.
        let mut taken = vec![false; pmx.vertices.len()];
        let inside: BTreeSet<usize> = chosen.iter().map(|(n, _)| *n).collect();
        for (n, t) in mesh::triangles(pmx).iter().enumerate() {
            if !inside.contains(&n) {
                (0..3).filter_map(|k| pmx.faces.get(t.start + k)).for_each(|v| {
                    if let Some(slot) = taken.get_mut(*v as usize) {
                        *slot = true;
                    }
                });
            }
        }
        for (n, face) in &chosen {
            let shared: Vec<u32> = face.iter().copied().filter(|v| std::mem::replace(&mut taken[*v as usize], true)).collect();
            let copies = copy_vertices(pmx, shared);
            replaced.insert(*n, face.map(|v| copies.get(&v).copied().unwrap_or(v)));
        }
    } else {
        let outer = outer_vertices(pmx, &chosen);
        let copies = copy_vertices(pmx, chosen.iter().flat_map(|(_, f)| *f).filter(|v| outer.contains(v)));
        for (n, face) in &chosen {
            replaced.insert(*n, face.map(|v| copies.get(&v).copied().unwrap_or(v)));
        }
    }
    rebuild(pmx, |n, face, out| out.extend(replaced.get(&n).copied().unwrap_or(face)));
    pmx.vertices.len() - before
}

/// Вершины граней, которых нет среди `chosen`.
fn outer_vertices(pmx: &Pmx, chosen: &[(usize, [u32; 3])]) -> BTreeSet<u32> {
    let inside: BTreeSet<usize> = chosen.iter().map(|(n, _)| *n).collect();
    let others = mesh::triangles(pmx).into_iter().enumerate().filter(|(n, _)| !inside.contains(n));
    others.flat_map(|(_, t)| pmx.faces[t.start..t.start + 3].to_vec()).collect()
}

/// То же по правилу PMX Editor: каждый угол, чья вершина общая с остальной сеткой, получает
/// собственную копию, так что по этому краю расходятся и сами выбранные грани. С `each` они
/// расходятся везде: вершину без внешних граней оставляет себе первый из её углов.
pub fn detach_corners(pmx: &mut Pmx, numbers: &[usize], each: bool) -> usize {
    let chosen = sound_faces(pmx, numbers);
    let (before, mut outer) = (pmx.vertices.len(), outer_vertices(pmx, &chosen));
    let mut copies: HashMap<u32, Vec<u32>> = HashMap::new();
    let mut replaced: HashMap<usize, [u32; 3]> = HashMap::new();
    for (n, mut face) in chosen {
        for corner in &mut face {
            if !outer.contains(corner) {
                if each {
                    outer.insert(*corner);
                }
                continue;
            }
            let copy = pmx.vertices.len() as u32;
            pmx.vertices.push(pmx.vertices[*corner as usize].clone());
            copies.entry(*corner).or_default().push(copy);
            *corner = copy;
        }
        replaced.insert(n, face);
    }
    copy_rows(pmx, |v| copies.get(&v).map_or(&[], Vec::as_slice));
    rebuild(pmx, |n, face, out| out.extend(replaced.get(&n).copied().unwrap_or(face)));
    pmx.vertices.len() - before
}

/// «Исключить» PMX Editor: выбранные грани остаются на своих вершинах, у остальных вершины
/// края раздваиваются, а между двумя краями встают по две грани на ребро, в конец материала
/// своей грани. Строк морфов копии не получают. Возвращает, сколько вершин добавлено.
pub fn exclude(pmx: &mut Pmx, numbers: &[usize]) -> usize {
    let (chosen, all) = (sound_faces(pmx, numbers), mesh::triangles(pmx));
    let sides = |f: [u32; 3]| [(f[0], f[1]), (f[1], f[2]), (f[2], f[0])];
    let mut met: HashMap<(u32, u32), usize> = HashMap::new();
    for (a, b) in chosen.iter().flat_map(|(_, f)| sides(*f)) {
        *met.entry((a.min(b), a.max(b))).or_default() += 1;
    }
    // Ребро, которое есть только у одной выбранной грани, — край.
    let rim: Vec<(u32, u32, Option<usize>)> = chosen
        .iter()
        .flat_map(|(n, f)| sides(*f).map(|(a, b)| (a, b, all[*n].material)))
        .filter(|(a, b, _)| met[&(*a.min(b), *a.max(b))] == 1)
        .collect();
    let before = pmx.vertices.len();
    let mut copies: HashMap<u32, u32> = HashMap::new();
    for v in rim.iter().flat_map(|(a, b, _)| [*a, *b]) {
        copies.entry(v).or_insert_with(|| {
            pmx.vertices.push(pmx.vertices[v as usize].clone());
            pmx.vertices.len() as u32 - 1
        });
    }
    let inside: BTreeSet<usize> = chosen.iter().map(|(n, _)| *n).collect();
    for (_, t) in all.iter().enumerate().filter(|(n, _)| !inside.contains(n)) {
        for v in &mut pmx.faces[t.start..t.start + 3] {
            *v = copies.get(v).copied().unwrap_or(*v);
        }
    }
    // С конца: вставка не сдвигает участки материалов, до которых ещё не дошли.
    for (material, range) in super::material_ranges(pmx).into_iter().enumerate().rev() {
        let strip: Vec<u32> = rim
            .iter()
            .filter(|(.., own)| *own == Some(material))
            .flat_map(|(a, b, _)| [*a, copies[b], *b, copies[b], *a, copies[a]])
            .collect();
        if !strip.is_empty() {
            // Обрывок грани в конце испорченного материала остаётся обрывком.
            let end = range.start + range.len() / 3 * 3;
            pmx.materials[material].index_count += strip.len() as i32;
            pmx.faces.splice(end..end, strip);
        }
    }
    pmx.vertices.len() - before
}

/// Выдавить грани на `distance` вдоль их нормалей: по краю вырастают стенки.
/// Возвращает вершины сдвинутой крышки.
pub fn extrude(pmx: &mut Pmx, numbers: &[usize], distance: f32) -> Vec<usize> {
    let chosen = sound_faces(pmx, numbers);
    if chosen.is_empty() {
        return Vec::new();
    }
    let (place, _) = places(pmx);
    // Ребро, у которого нет обратного среди выбранных граней, — край.
    let mut edges: HashMap<(usize, usize), (u32, u32, usize)> = HashMap::new();
    for (n, f) in &chosen {
        for (a, b) in [(f[0], f[1]), (f[1], f[2]), (f[2], f[0])] {
            edges.insert((place[a as usize], place[b as usize]), (a, b, *n));
        }
    }
    let mut rim: Vec<(u32, u32, usize)> = edges.iter().filter(|((a, b), _)| !edges.contains_key(&(*b, *a))).map(|(_, e)| *e).collect();
    rim.sort_by_key(|e| (e.2, e.0));
    let mut push: HashMap<usize, Vec3> = HashMap::new();
    for (_, f) in &chosen {
        let p = f.map(|v| Vec3::from(pmx.vertices[v as usize].position));
        let normal = (p[1] - p[0]).cross(p[2] - p[0]);
        f.iter().for_each(|v| *push.entry(place[*v as usize]).or_default() += normal);
    }
    // Низ стенки и её верх — собственные вершины: у стенки своя нормаль.
    let base = copy_vertices(pmx, chosen.iter().flat_map(|(_, f)| *f));
    let wall_low = copy_vertices(pmx, rim.iter().flat_map(|e| [e.0, e.1]));
    let wall_high = copy_vertices(pmx, rim.iter().flat_map(|e| [e.0, e.1]));
    for (from, to) in base.iter().chain(&wall_high) {
        let step = push[&place[*from as usize]].normalize_or_zero() * distance;
        let vertex = &mut pmx.vertices[*to as usize];
        vertex.position = (Vec3::from(vertex.position) + step).into();
    }
    let inside: HashMap<usize, [u32; 3]> = chosen.iter().map(|(n, f)| (*n, f.map(|v| base[&v]))).collect();
    let mut walls: Vec<usize> = Vec::new();
    rebuild(pmx, |n, face, out| {
        let Some(cap) = inside.get(&n) else {
            out.extend(face);
            return;
        };
        out.extend(cap);
        for (a, b, _) in rim.iter().filter(|e| e.2 == n) {
            let (low_a, low_b, high_a, high_b) = (wall_low[a], wall_low[b], wall_high[a], wall_high[b]);
            out.extend([low_a, low_b, high_b, low_a, high_b, high_a]);
            walls.extend([low_a, low_b, high_a, high_b].map(|v| v as usize));
        }
    });
    mesh::recompute_normals(pmx, &walls);
    base.values().map(|v| *v as usize).collect::<BTreeSet<_>>().into_iter().collect()
}

/// Переставить диагональ двух соседних граней.
pub fn flip_diagonal(pmx: &mut Pmx, first: usize, second: usize) -> bool {
    let faces = sound_faces(pmx, &[first, second]);
    let [(n, a), (m, b)] = faces.as_slice() else { return false };
    for k in 0..3 {
        let (x, y, apex) = (a[k], a[(k + 1) % 3], a[(k + 2) % 3]);
        // Общее ребро соседняя грань обходит в обратную сторону.
        if let Some(j) = (0..3).find(|j| b[*j] == y && b[(j + 1) % 3] == x) {
            let other = b[(j + 2) % 3];
            let (one, two) = ([x, other, apex], [other, y, apex]);
            let (n, m) = (*n, *m);
            rebuild(pmx, |i, face, out| {
                out.extend(if i == n {
                    one
                } else if i == m {
                    two
                } else {
                    face
                })
            });
            return true;
        }
    }
    false
}

/// Средние веса двух вершин: `t` — доля второй.
fn mixed_weights(a: &Vertex, b: &Vertex, t: f32) -> Vec<(i32, f32)> {
    let mut list = weights::influences(&a.skinning).into_iter().map(|(bone, w)| (bone, w * (1.0 - t))).collect::<Vec<_>>();
    for (bone, w) in weights::influences(&b.skinning) {
        match list.iter_mut().find(|(have, _)| *have == bone) {
            Some(entry) => entry.1 += w * t,
            None => list.push((bone, w * t)),
        }
    }
    list
}

/// Обычная привязка по этим весам: самая весомая кость первой, несуществующие отброшены.
fn plain_skinning(mut list: Vec<(i32, f32)>) -> Skinning {
    list.retain(|(bone, _)| *bone >= 0);
    list.sort_by(|a, b| b.1.total_cmp(&a.1));
    weights::rebuild(&Skinning::Bdef1 { bone: 0 }, &list)
}

/// Вершина на отрезке между двумя: `t` — доля пути от `a` к `b`.
fn between(pmx: &mut Pmx, a: u32, b: u32, t: f32) -> u32 {
    let (va, vb) = (&pmx.vertices[a as usize], &pmx.vertices[b as usize]);
    fn mix<const N: usize>(a: [f32; N], b: [f32; N], t: f32) -> [f32; N] {
        std::array::from_fn(|k| a[k] + (b[k] - a[k]) * t)
    }
    let nearest = if t < 0.5 { va } else { vb };
    let made = Vertex {
        position: mix(va.position, vb.position, t),
        normal: Vec3::from(mix(va.normal, vb.normal, t)).normalize_or(Vec3::Y).into(),
        uv: mix(va.uv, vb.uv, t),
        additional_uv: std::array::from_fn(|set| mix(va.additional_uv[set], vb.additional_uv[set], t)),
        skinning: weights::rebuild(&nearest.skinning, &mixed_weights(va, vb, t)),
        edge_scale: va.edge_scale + (vb.edge_scale - va.edge_scale) * t,
    };
    let new = pmx.vertices.len() as u32;
    pmx.vertices.push(made);
    for morph in &mut pmx.morphs {
        match &mut morph.offsets {
            MorphOffsets::Vertex(rows) => {
                let of = |v: u32| rows.iter().find(|r| r.vertex == v).map(|r| r.offset);
                if let (x, y) = (of(a), of(b))
                    && (x.is_some() || y.is_some())
                {
                    let offset = mix(x.unwrap_or_default(), y.unwrap_or_default(), t);
                    rows.push(VertexOffset { vertex: new, offset });
                }
            }
            MorphOffsets::Uv { offsets, .. } => {
                let of = |v: u32| offsets.iter().find(|r| r.vertex == v).map(|r| r.offset);
                if let (x, y) = (of(a), of(b))
                    && (x.is_some() || y.is_some())
                {
                    let offset = mix(x.unwrap_or_default(), y.unwrap_or_default(), t);
                    offsets.push(UvOffset { vertex: new, offset });
                }
            }
            _ => {}
        }
    }
    new
}

/// Разрезать грани плоскостью: через точку `origin` поперёк `normal`. На
/// линии разреза появляются вершины, форма не меняется. Возвращает новые вершины.
pub fn cut(pmx: &mut Pmx, numbers: &[usize], origin: Vec3, normal: Vec3) -> Vec<usize> {
    const TOUCH: f32 = 1e-5;
    let normal = normal.normalize_or_zero();
    if normal == Vec3::ZERO {
        return Vec::new();
    }
    let first = pmx.vertices.len();
    let mut on_edge: HashMap<(u32, u32), u32> = HashMap::new();
    let mut result: HashMap<usize, Vec<u32>> = HashMap::new();
    for (n, face) in sound_faces(pmx, numbers) {
        let side = face.map(|v| normal.dot(Vec3::from(pmx.vertices[v as usize].position) - origin));
        if !(side.iter().any(|s| *s > TOUCH) && side.iter().any(|s| *s < -TOUCH)) {
            continue;
        }
        // Обход контура: вершины по обе стороны и точки пересечения рёбер.
        let (mut above, mut below) = (Vec::new(), Vec::new());
        for k in 0..3 {
            let (a, b, sa, sb) = (face[k], face[(k + 1) % 3], side[k], side[(k + 1) % 3]);
            if sa >= -TOUCH {
                above.push(a);
            }
            if sa <= TOUCH {
                below.push(a);
            }
            if (sa > TOUCH && sb < -TOUCH) || (sa < -TOUCH && sb > TOUCH) {
                let t = sa / (sa - sb);
                let key = (a.min(b), a.max(b));
                let t = if a < b { t } else { 1.0 - t };
                let point = match on_edge.get(&key) {
                    Some(v) => *v,
                    None => {
                        let v = between(pmx, key.0, key.1, t);
                        on_edge.insert(key, v);
                        v
                    }
                };
                above.push(point);
                below.push(point);
            }
        }
        let mut pieces = Vec::new();
        for ring in [above, below] {
            (1..ring.len().saturating_sub(1)).for_each(|k| pieces.extend([ring[0], ring[k], ring[k + 1]]));
        }
        result.insert(n, pieces);
    }
    rebuild(pmx, |n, face, out| match result.get(&n) {
        Some(pieces) => out.extend(pieces),
        None => out.extend(face),
    });
    (first..pmx.vertices.len()).collect()
}

/// Нож прежнего вида: разрезать рёбра граней там, где `crossed` даёт точку — долю пути от первой
/// вершины ребра ко второй. Ребро идёт так, как его обходит первая из граней. Грань с одним таким
/// ребром делится надвое, с двумя — натрое; первый кусок стоит на её месте, остальные — в конце
/// её материала. Возвращает новые вершины.
/// Привязка у них обычная, самая весомая кость первой: особые привязки концов не переходят.
/// (PMX Editor прибавлял к весу общей кости саму долю и не давал вершине строк в морфах: это его ошибки.)
pub fn cut_edges(pmx: &mut Pmx, numbers: &[usize], crossed: impl Fn([f32; 3], [f32; 3]) -> Option<f32>) -> Vec<usize> {
    let first = pmx.vertices.len();
    let mut on_edge: HashMap<(u32, u32), Option<u32>> = HashMap::new();
    let mut result: HashMap<usize, Vec<u32>> = HashMap::new();
    for (n, face) in sound_faces(pmx, numbers) {
        let mut point = |a: u32, b: u32| {
            let key = (a.min(b), a.max(b));
            *on_edge.entry(key).or_insert_with(|| {
                let t = crossed(pmx.vertices[a as usize].position, pmx.vertices[b as usize].position)?;
                let new = between(pmx, a, b, t);
                let mixed = mixed_weights(&pmx.vertices[a as usize], &pmx.vertices[b as usize], t);
                pmx.vertices[new as usize].skinning = plain_skinning(mixed);
                Some(new)
            })
        };
        let points: [Option<u32>; 3] = std::array::from_fn(|k| point(face[k], face[(k + 1) % 3]));
        // Обход начинается так, чтобы целое ребро шло первым.
        let turn = |k: usize| (face[k], face[(k + 1) % 3], face[(k + 2) % 3], points[(k + 1) % 3], points[(k + 2) % 3]);
        let pieces = match points {
            [Some(_), None, None] | [None, Some(_), None] | [None, None, Some(_)] => {
                let k = (points.iter().position(Option::is_some).unwrap_or(0) + 2) % 3;
                let (a, b, c, Some(p), _) = turn(k) else { continue };
                vec![a, b, p, p, c, a]
            }
            [None, Some(_), Some(_)] | [Some(_), None, Some(_)] | [Some(_), Some(_), None] => {
                let k = points.iter().position(Option::is_none).unwrap_or(0);
                let (a, b, c, Some(p), Some(q)) = turn(k) else { continue };
                vec![a, b, p, p, q, a, p, c, q]
            }
            _ => continue,
        };
        result.insert(n, pieces);
    }
    let material: Vec<Option<usize>> = mesh::triangles(pmx).iter().map(|t| t.material).collect();
    let mut rest: Vec<Vec<u32>> = vec![Vec::new(); pmx.materials.len()];
    rebuild(pmx, |n, face, out| {
        let Some(pieces) = result.get(&n) else { return out.extend(face) };
        match material[n] {
            Some(own) => {
                out.extend(&pieces[..3]);
                rest[own].extend(&pieces[3..]);
            }
            None => out.extend(pieces),
        }
    });
    // С конца: вставка не сдвигает участки материалов, до которых ещё не дошли.
    for (own, range) in super::material_ranges(pmx).into_iter().enumerate().rev() {
        // Обрывок грани в конце испорченного материала остаётся обрывком.
        let end = range.start + range.len() / 3 * 3;
        pmx.materials[own].index_count += rest[own].len() as i32;
        pmx.faces.splice(end..end, std::mem::take(&mut rest[own]));
    }
    (first..pmx.vertices.len()).collect()
}

/// Разделить каждую грань на четыре. Соседние невыбранные грани, у которых
/// при этом разделилось ребро, тоже делятся, чтобы не осталось щелей.
pub fn subdivide(pmx: &mut Pmx, numbers: &[usize]) -> usize {
    let mut middle: HashMap<(u32, u32), u32> = HashMap::new();
    let chosen = sound_faces(pmx, numbers);
    for (_, f) in &chosen {
        for (a, b) in [(f[0], f[1]), (f[1], f[2]), (f[2], f[0])] {
            let key = (a.min(b), a.max(b));
            if a != b && !middle.contains_key(&key) {
                let v = between(pmx, key.0, key.1, 0.5);
                middle.insert(key, v);
            }
        }
    }
    rebuild(pmx, |_, face, out| {
        let of = |a: u32, b: u32| middle.get(&(a.min(b), a.max(b))).copied();
        let mids = [of(face[0], face[1]), of(face[1], face[2]), of(face[2], face[0])];
        if let [Some(x), Some(y), Some(z)] = mids {
            out.extend([face[0], x, z, x, face[1], y, z, y, face[2], x, y, z]);
            return;
        }
        let mut ring = Vec::new();
        (0..3).for_each(|k| {
            ring.push(face[k]);
            ring.extend(mids[k]);
        });
        // Веер ставится от точки деления, иначе часть треугольников выродилась бы в отрезок.
        if let Some(at) = (0..3).find(|k| mids[*k].is_some()) {
            let start = ring.iter().position(|v| Some(*v) == mids[at]).unwrap_or(0);
            ring.rotate_left(start);
        }
        (1..ring.len() - 1).for_each(|k| out.extend([ring[0], ring[k], ring[k + 1]]));
    });
    chosen.len()
}

/// Перевести вершины в SDEF. Точки C, R0 и R1 считаются по костям: C —
/// проекция вершины на ось между костями, R0 и R1 — края группы вершин на
/// этой оси. Вершина на одной кости остаётся BDEF1. Возвращает число переведённых.
pub fn to_sdef(pmx: &mut Pmx, vertices: &[usize]) -> usize {
    sdef_by(pmx, vertices, false)
}

/// То же по правилам PMX Editor: края группы меняются местами, если ближний дальше от проекции на ось самого
/// места первой кости, чем дальний, а кости в одной точке не помеха. Вершина с одним весом становится BDEF1.
/// Кости двух первых мест вместо самых весомых и вес без приведения к сумме 1 — ошибка, её здесь нет.
pub fn to_sdef_classic(pmx: &mut Pmx, vertices: &[usize]) -> usize {
    sdef_by(pmx, vertices, true)
}

fn sdef_by(pmx: &mut Pmx, vertices: &[usize], classic: bool) -> usize {
    let mut groups: HashMap<(i32, i32), Vec<(usize, f32)>> = HashMap::new();
    for &index in vertices {
        let Some(vertex) = pmx.vertices.get(index) else { continue };
        let mut list = weights::influences(&vertex.skinning);
        list.sort_by(|a, b| b.1.total_cmp(&a.1));
        list.truncate(2);
        if let ([(bone, _)], true) = (list.as_slice(), classic) {
            pmx.vertices[index].skinning = Skinning::Bdef1 { bone: *bone };
        }
        let [(a, wa), (b, wb)] = list.as_slice() else { continue };
        let share = wa / (wa + wb);
        let (key, weight) = if a <= b { ((*a, *b), share) } else { ((*b, *a), 1.0 - share) };
        groups.entry(key).or_default().push((index, weight));
    }
    let mut changed = 0;
    for ((a, b), members) in groups {
        let place = |bone: i32| usize::try_from(bone).ok().and_then(|i| pmx.bones.get(i)).map(|b| Vec3::from(b.position));
        let (Some(from), Some(to)) = (place(a), place(b)) else { continue };
        let axis = (to - from).normalize_or_zero();
        if axis == Vec3::ZERO && !classic {
            continue;
        }
        let along: Vec<f32> = members.iter().map(|(v, _)| axis.dot(Vec3::from(pmx.vertices[*v].position) - from)).collect();
        let (low, high) = along.iter().fold((f32::INFINITY, f32::NEG_INFINITY), |(l, h), v| (l.min(*v), h.max(*v)));
        let root = axis.dot(from);
        let (r0, r1) = if classic && (low - root).abs() > (high - root).abs() { (high, low) } else { (low, high) };
        let point = |t: f32| -> [f32; 3] { (from + axis * t).into() };
        for ((vertex, weight), t) in members.iter().zip(&along) {
            pmx.vertices[*vertex].skinning = Skinning::Sdef { bones: [a, b], weight: *weight, c: point(*t), r0: point(r0), r1: point(r1) };
            changed += 1;
        }
    }
    changed
}

/// Пересчитать точку C у вершин SDEF: она должна лежать на оси между костями, а если обе кости
/// в одном месте — в этом самом месте.
pub fn normalize_sdef(pmx: &mut Pmx) -> usize {
    let mut changed = 0;
    for vertex in &mut pmx.vertices {
        let Skinning::Sdef { bones, c, .. } = &mut vertex.skinning else { continue };
        let place = |bone: i32| usize::try_from(bone).ok().and_then(|i| pmx.bones.get(i)).map(|b| Vec3::from(b.position));
        let (Some(from), Some(to)) = (place(bones[0]), place(bones[1])) else { continue };
        let axis = (to - from).normalize_or_zero();
        let wanted = from + axis * axis.dot(Vec3::from(vertex.position) - from);
        if (wanted - Vec3::from(*c)).length() > 1e-4 {
            *c = wanted.into();
            changed += 1;
        }
    }
    changed
}

/// Перевести вершины в QDEF (только PMX 2.1) или, с `false`, в обычную привязку.
pub fn set_qdef(pmx: &mut Pmx, vertices: &[usize], on: bool) -> usize {
    let mut changed = 0;
    for &index in vertices {
        let Some(vertex) = pmx.vertices.get_mut(index) else { continue };
        let list = weights::influences(&vertex.skinning);
        let plain = Skinning::Bdef1 { bone: vertex.skinning.influences().0[0] };
        let new = if on {
            let (mut bones, mut weight) = ([list.first().map_or(0, |l| l.0); 4], [0.0; 4]);
            list.iter().take(4).enumerate().for_each(|(k, (b, w))| (bones[k], weight[k]) = (*b, *w));
            Skinning::Qdef { bones, weights: weight }
        } else {
            weights::rebuild(&plain, &list)
        };
        if new != vertex.skinning {
            vertex.skinning = new;
            changed += 1;
        }
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edges_are_cut_only_where_the_line_crosses_them() {
        let mut p = strip();
        // Короткая линия задевает одно ребро 0–1, лежащее на краю.
        let made = cut_edges(&mut p, &[0, 1, 2, 3], |a, b| (a[0] == 0.0 && b[0] == 0.0).then_some(0.25));
        assert_eq!(made, [6]);
        assert_eq!(p.vertices[6].position, [0.0, 0.25, 0.0]);
        assert_eq!(p.faces.len(), 15);
        let area = |p: &Pmx| -> f32 {
            let at = |v: u32| Vec3::from(p.vertices[v as usize].position);
            p.faces.chunks(3).map(|f| (at(f[1]) - at(f[0])).cross(at(f[2]) - at(f[0])).z).sum()
        };
        assert!((area(&p) - area(&strip())).abs() < 1e-5);
        // Линия через всю полосу: каждая грань режется по двум рёбрам.
        let mut p = strip();
        let made = cut_edges(&mut p, &[0, 1, 2, 3], |a, b| {
            let (x, y) = (a[1] - 0.4, b[1] - 0.4);
            (x * y < 0.0).then(|| x / (x - y))
        });
        assert_eq!(made.len(), 5);
        assert_eq!(p.faces.len(), 36);
        assert!((area(&p) - area(&strip())).abs() < 1e-5);
        assert_eq!(p.materials.iter().map(|m| m.index_count).sum::<i32>(), 36);
    }

    #[test]
    fn a_cut_vertex_has_the_mean_of_both_ends() {
        let mut p = strip();
        p.vertices[0].skinning = Skinning::Bdef2 { bones: [1, 2], weight: 0.5 };
        p.vertices[1].skinning = Skinning::Bdef1 { bone: 2 };
        p.vertices[1].normal = [0.0, 0.0, -3.0];
        let made = cut_edges(&mut p, &[0], |a, b| (a[0] == 0.0 && b[0] == 0.0).then_some(0.25));
        // Кость 1: 0,5 × 0,75; кость 2: 0,5 × 0,75 + 1 × 0,25. Самая весомая стоит первой.
        let Skinning::Bdef2 { bones, weight } = p.vertices[made[0]].skinning else { panic!("{:?}", p.vertices[made[0]].skinning) };
        assert_eq!(bones, [2, 1]);
        assert!((weight - 0.625).abs() < 1e-6, "{weight}");
        assert_eq!(p.vertices[made[0]].normal, [0.0, 0.0, -1.0]);
        let MorphOffsets::Vertex(rows) = &p.morphs[0].offsets else { panic!() };
        let moved = rows.iter().find(|r| r.vertex as usize == made[0]).map(|r| r.offset);
        assert_eq!(moved, Some([0.0, 0.25, 0.0]), "четверть пути к вершине, которую двигает морф");
    }

    #[test]
    fn a_cut_vertex_gets_a_plain_skinning() {
        let cut = |a: Skinning, b: Skinning, t: f32| {
            let mut p = strip();
            (p.vertices[0].skinning, p.vertices[1].skinning) = (a, b);
            let made = cut_edges(&mut p, &[0], |a, b| (a[0] == 0.0 && b[0] == 0.0).then_some(t));
            p.vertices[made[0]].skinning
        };
        // Точки C, R0 и R1 соседней вершины новой не подходят.
        let sdef = Skinning::Sdef { bones: [1, 2], weight: 0.5, c: [1.0; 3], r0: [2.0; 3], r1: [3.0; 3] };
        assert_eq!(cut(Skinning::Bdef1 { bone: 2 }, sdef, 0.75), Skinning::Bdef2 { bones: [2, 1], weight: 0.625 });
        let qdef = Skinning::Qdef { bones: [1, 2, 3, 1], weights: [0.25, 0.25, 0.5, 0.0] };
        let Skinning::Bdef4 { bones, .. } = cut(qdef, qdef, 0.5) else { panic!("осталась QDEF") };
        assert_eq!(bones[0], 3);
        // Кости −1 у новой вершины нет.
        let lost = Skinning::Bdef2 { bones: [1, -1], weight: 0.5 };
        assert_eq!(cut(lost, lost, 0.5), Skinning::Bdef1 { bone: 1 });
        let nobody = Skinning::Bdef1 { bone: -1 };
        assert_eq!(cut(nobody, nobody, 0.5), Skinning::Bdef1 { bone: 0 });
    }

    /// Полоса 2×1 из четырёх треугольников, лицом к −Z.
    fn strip() -> Pmx {
        let mut pmx = Pmx::default();
        for x in 0..3 {
            for y in 0..2 {
                let position = [x as f32, y as f32, 0.0];
                pmx.vertices.push(Vertex { position, normal: [0.0, 0.0, -1.0], uv: [x as f32, y as f32], ..Vertex::default() });
            }
        }
        pmx.faces = vec![0, 1, 3, 0, 3, 2, 2, 3, 5, 2, 5, 4];
        pmx.materials.push(Material { index_count: 6, ..Material::default() });
        pmx.materials.push(Material { index_count: 6, ..Material::default() });
        pmx.morphs.push(Morph {
            name: "м".into(),
            name_en: String::new(),
            panel: MorphPanel::Other,
            offsets: MorphOffsets::Vertex(vec![VertexOffset { vertex: 1, offset: [0.0, 1.0, 0.0] }]),
        });
        pmx
    }

    fn area(pmx: &Pmx) -> f32 {
        let at = |v: u32| Vec3::from(pmx.vertices[v as usize].position);
        // Со знаком: вывернутая грань дала бы отрицательный вклад.
        pmx.faces.as_chunks::<3>().0.iter().map(|f| -(at(f[1]) - at(f[0])).cross(at(f[2]) - at(f[0])).z * 0.5).sum()
    }

    fn sound(pmx: &Pmx) {
        assert_eq!(pmx.materials.iter().map(|m| m.index_count).sum::<i32>() as usize, pmx.faces.len());
        assert!(pmx.faces.iter().all(|v| (*v as usize) < pmx.vertices.len()));
    }

    #[test]
    fn selection_grows_shrinks_and_takes_whole_pieces() {
        let mut pmx = strip();
        assert_eq!(grow(&pmx, &[0]), [0, 1, 2, 3]);
        assert_eq!(shrink(&pmx, &[0, 1, 2, 3]), [0, 1]);
        pmx.vertices.push(Vertex { position: [9.0; 3], ..Vertex::default() });
        assert_eq!(linked(&pmx, &[4]), [0, 1, 2, 3, 4, 5]);
        assert_eq!(linked(&pmx, &[6]), [6]);
        pmx.vertices[0].position[0] = -1.0;
        assert_eq!((half(&pmx, true), half(&pmx, false)), (vec![0], vec![2, 3, 4, 5, 6]));
    }

    #[test]
    fn the_knife_splits_faces_without_changing_the_shape() {
        let mut pmx = strip();
        let made = cut(&mut pmx, &[0, 1, 2, 3], Vec3::new(0.5, 0.0, 0.0), Vec3::X);
        sound(&pmx);
        assert!((area(&pmx) - 2.0).abs() < 1e-5, "{}", area(&pmx));
        assert_eq!(made.len(), 3, "по вершине на каждое пересечённое ребро");
        assert!(made.iter().all(|v| (pmx.vertices[*v].position[0] - 0.5).abs() < 1e-6 && pmx.vertices[*v].uv[0] == 0.5));
        // Вершина на верхнем ребре получила половину смещения морфа.
        let MorphOffsets::Vertex(rows) = &pmx.morphs[0].offsets else { unreachable!() };
        assert!(rows.iter().any(|r| made.contains(&(r.vertex as usize)) && (r.offset[1] - 0.5).abs() < 1e-6));
        assert_eq!(cut(&mut pmx, &[0], Vec3::new(50.0, 0.0, 0.0), Vec3::X), [0usize; 0]);
    }

    #[test]
    fn faces_are_subdivided_extruded_detached_and_reversed() {
        let mut pmx = strip();
        assert_eq!(subdivide(&mut pmx, &[0]), 1);
        sound(&pmx);
        assert!((area(&pmx) - 2.0).abs() < 1e-5);
        assert_eq!(pmx.faces.len() / 3, 4 + 2 + 2, "соседняя грань тоже разделилась, щели нет");

        let mut pmx = strip();
        let cap = extrude(&mut pmx, &[0, 1], 0.5);
        sound(&pmx);
        assert_eq!(cap.len(), 4);
        assert!(cap.iter().all(|v| (pmx.vertices[*v].position[2] + 0.5).abs() < 1e-6), "крышка вышла к зрителю");
        assert_eq!(pmx.faces.len() / 3, 4 + 8, "четыре стенки по две грани");
        assert_eq!(pmx.materials[1].index_count, 6);

        let mut pmx = strip();
        assert_eq!(detach(&mut pmx, &[2, 3], false), 2);
        assert!(!linked(&pmx, &[0]).is_empty() && pmx.faces[6..].iter().all(|v| !pmx.faces[..6].contains(v)));
        assert_eq!(detach(&mut strip(), &[0, 1, 2, 3], true), 6, "двенадцать углов на шести вершинах");

        // Грани 2 и 3 сходятся у края в вершине 2 или 3: у каждого угла там своя копия.
        let mut pmx = strip();
        pmx.morphs[0].offsets = MorphOffsets::Vertex(vec![VertexOffset { vertex: 3, offset: [0.0, 1.0, 0.0] }]);
        let at_edge = pmx.faces[6..].iter().filter(|v| [2, 3].contains(*v)).count();
        assert_eq!(detach_corners(&mut pmx, &[2, 3], false), at_edge);
        sound(&pmx);
        let apart: BTreeSet<u32> = pmx.faces[6..].iter().copied().filter(|v| *v >= 6).collect();
        assert_eq!((at_edge, apart.len()), (3, 3));
        let MorphOffsets::Vertex(rows) = &pmx.morphs[0].offsets else { unreachable!() };
        assert_eq!(rows.len(), 1 + strip().faces[6..].iter().filter(|v| **v == 3).count());

        let mut pmx = strip();
        assert!(flip_diagonal(&mut pmx, 0, 1));
        assert!((area(&pmx) - 2.0).abs() < 1e-5);
        assert!(!pmx.faces[..3].contains(&0) || !pmx.faces[..3].contains(&3), "диагональ 0–3 сменилась на 1–2");
        assert!(!flip_diagonal(&mut pmx, 0, 99));
    }

    #[test]
    fn excluded_faces_keep_their_vertices_and_get_a_strip_around() {
        let mut pmx = strip();
        // Общее ребро выбранных граней внутри, край — четыре ребра квадрата.
        assert_eq!(exclude(&mut pmx, &[0, 1]), 4);
        sound(&pmx);
        assert_eq!(pmx.faces[..6], strip().faces[..6]);
        assert_eq!((pmx.materials[0].index_count, pmx.materials[1].index_count), (6 + 4 * 6, 6));
        // Край идёт 0-1, 1-3, 3-2, 2-0: копии встают в этом же порядке.
        assert_eq!(pmx.faces[6..12], [0, 7, 1, 7, 0, 6]);
        assert_eq!(pmx.faces[30..], [9, 8, 5, 9, 5, 4]);
        assert_eq!(pmx.vertices[8].position, pmx.vertices[3].position);
        let MorphOffsets::Vertex(rows) = &pmx.morphs[0].offsets else { unreachable!() };
        assert_eq!(rows.len(), 1, "копии не попадают в морфы");
        assert_eq!(exclude(&mut strip(), &[]), 0);
    }

    #[test]
    fn the_old_editor_swaps_the_edges_of_sdef_far_from_the_origin() {
        let made = |height: f32, convert: fn(&mut Pmx, &[usize]) -> usize| {
            let at = |y: f32| [0.0, height + y, 0.0];
            let bones = [0.0, 2.0].map(|y| Bone { position: at(y), ..Bone::default() }).to_vec();
            let skinning = Skinning::Bdef2 { bones: [0, 1], weight: 0.5 };
            let vertices = [0.5, 1.5].map(|y| Vertex { position: at(y), skinning, ..Vertex::default() }).to_vec();
            let mut pmx = Pmx { bones, vertices, ..Pmx::default() };
            assert_eq!(convert(&mut pmx, &[0, 1]), 2);
            let Skinning::Sdef { r0, r1, .. } = pmx.vertices[0].skinning else { panic!() };
            [r0[1] - height, r1[1] - height]
        };
        assert_eq!(made(10.0, to_sdef_classic), [1.5, 0.5]);
        assert_eq!(made(10.0, to_sdef), [0.5, 1.5]);
        assert_eq!(made(0.0, to_sdef_classic), [0.5, 1.5], "у начала координат порядок прежний");
    }

    #[test]
    fn sdef_takes_the_heaviest_bones_and_the_old_editor_minds_no_bones_in_one_place() {
        let bones = [0.0, 1.0, 2.0, 3.0, 4.0, 5.0, 5.0].map(|x| Bone { position: [x, 0.0, 0.0], ..Bone::default() }).to_vec();
        let of = |skinning: Skinning, convert: fn(&mut Pmx, &[usize]) -> usize| {
            let vertex = Vertex { position: [4.0, 1.0, 0.0], skinning, ..Vertex::default() };
            let mut pmx = Pmx { bones: bones.clone(), vertices: vec![vertex], ..Pmx::default() };
            convert(&mut pmx, &[0]);
            pmx.vertices[0].skinning
        };
        let four = |bones, weights| Skinning::Bdef4 { bones, weights };
        let pair = |skinning| match skinning {
            Skinning::Sdef { bones, weight, .. } => (bones, weight),
            other => panic!("{other:?}"),
        };
        let many = four([5, 3, 2, 1], [0.5, 0.3, 0.1, 0.1]);
        let late = four([1, 2, 3, 4], [0.1, 0.2, 0.4, 0.3]);
        for convert in [to_sdef, to_sdef_classic] {
            for (from, share) in [(many, 0.375), (late, 4.0 / 7.0)] {
                let (bones, weight) = pair(of(from, convert));
                assert_eq!(bones, if from == many { [3, 5] } else { [3, 4] });
                assert!((weight - share).abs() < 1e-6, "{weight}");
            }
        }
        // Две кости в одной точке: C и оба края там же.
        let same = Skinning::Bdef2 { bones: [5, 6], weight: 0.5 };
        let at = [5.0, 0.0, 0.0];
        assert_eq!(of(same, to_sdef_classic), Skinning::Sdef { bones: [5, 6], weight: 0.5, c: at, r0: at, r1: at });
        assert_eq!(of(same, to_sdef), same);
        // Один вес и нет кости: первая становится BDEF1, вторая не портится.
        assert_eq!(of(Skinning::Bdef2 { bones: [1, 2], weight: 0.0 }, to_sdef_classic), Skinning::Bdef1 { bone: 2 });
        let lost = Skinning::Bdef2 { bones: [1, -1], weight: 0.5 };
        assert_eq!(of(lost, to_sdef_classic), lost);
    }

    #[test]
    fn vertices_align_relax_and_change_their_binding() {
        let mut pmx = strip();
        align(&mut pmx, &[1, 3, 5], [false, true, false], Some([0.0, 7.0, 0.0]));
        assert!([1, 3, 5].iter().all(|v| pmx.vertices[*v].position[1] == 7.0 && pmx.vertices[0].position[1] == 0.0));
        relax(&mut pmx, &[3], 1.0);
        assert!(pmx.vertices[3].position[1] < 7.0);

        let mut pmx = strip();
        for x in [0.0, 2.0] {
            pmx.bones.push(Bone { position: [x, 0.0, 0.0], ..Bone::default() });
        }
        for v in 0..6 {
            pmx.vertices[v].skinning = Skinning::Bdef2 { bones: [1, 0], weight: 0.25 };
        }
        pmx.vertices[0].skinning = Skinning::Bdef1 { bone: 0 };
        assert_eq!(to_sdef(&mut pmx, &[0, 1, 2, 3, 4, 5]), 5);
        assert_eq!(pmx.vertices[0].skinning, Skinning::Bdef1 { bone: 0 });
        assert_eq!(
            pmx.vertices[3].skinning,
            Skinning::Sdef { bones: [0, 1], weight: 0.75, c: [1.0, 0.0, 0.0], r0: [0.0; 3], r1: [2.0, 0.0, 0.0] }
        );
        assert_eq!(normalize_sdef(&mut pmx), 0);
        pmx.vertices[3].position[0] = 1.5;
        assert_eq!(normalize_sdef(&mut pmx), 1);
        assert_eq!(set_qdef(&mut pmx, &[3], true), 1);
        assert!(matches!(pmx.vertices[3].skinning, Skinning::Qdef { .. }));
        assert_eq!(set_qdef(&mut pmx, &[3, 4], false), 2);
        assert!(matches!(pmx.vertices[4].skinning, Skinning::Bdef2 { .. }));
    }
}
