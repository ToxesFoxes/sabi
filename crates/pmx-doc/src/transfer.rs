//! Перенос весов с другой модели: одежда получает веса того тела, на
//! которое её надели. Вес берётся у ближайшего места поверхности.

use std::collections::HashMap;

use glam::Vec3;
use mmd_format::pmx::*;

use crate::weights;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Transferred {
    pub vertices: usize,
    /// Вершин, рядом с которыми поверхности не нашлось.
    pub far: usize,
    /// Вершин, потерявших часть веса: таких костей в модели нет.
    pub missing_bones: usize,
}

/// Ближайшая к `p` точка треугольника и доли его вершин в ней.
fn nearest_on_triangle(p: Vec3, [a, b, c]: [Vec3; 3]) -> (f32, [f32; 3]) {
    let (ab, ac, ap) = (b - a, c - a, p - a);
    let (d1, d2) = (ab.dot(ap), ac.dot(ap));
    let shares = 'found: {
        if d1 <= 0.0 && d2 <= 0.0 {
            break 'found [1.0, 0.0, 0.0];
        }
        let bp = p - b;
        let (d3, d4) = (ab.dot(bp), ac.dot(bp));
        if d3 >= 0.0 && d4 <= d3 {
            break 'found [0.0, 1.0, 0.0];
        }
        let vc = d1 * d4 - d3 * d2;
        if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
            let v = d1 / (d1 - d3);
            break 'found [1.0 - v, v, 0.0];
        }
        let cp = p - c;
        let (d5, d6) = (ab.dot(cp), ac.dot(cp));
        if d6 >= 0.0 && d5 <= d6 {
            break 'found [0.0, 0.0, 1.0];
        }
        let vb = d5 * d2 - d1 * d6;
        if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
            let w = d2 / (d2 - d6);
            break 'found [1.0 - w, 0.0, w];
        }
        let va = d3 * d6 - d5 * d4;
        if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
            let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
            break 'found [0.0, 1.0 - w, w];
        }
        let total = va + vb + vc;
        if total <= 1e-20 { [1.0, 0.0, 0.0] } else { [va / total, vb / total, vc / total] }
    };
    ((a * shares[0] + b * shares[1] + c * shares[2]).distance(p), shares)
}

/// Перенести на вершины `vertices` веса с поверхности `source`, не дальше
/// `reach` от вершины. Кости сопоставляются по именам.
pub fn weights_from(pmx: &mut Pmx, vertices: &[usize], source: &Pmx, reach: f32) -> Transferred {
    let reach = reach.max(1e-4);
    let by_name: HashMap<&str, usize> = pmx.bones.iter().enumerate().rev().map(|(i, b)| (b.name.as_str(), i)).collect();
    let bone_of: Vec<Option<i32>> = source.bones.iter().map(|b| by_name.get(b.name.as_str()).map(|i| *i as i32)).collect();
    let cell = |p: Vec3| (p / reach).floor().as_ivec3();
    let at = |v: u32| source.vertices.get(v as usize).map(|v| Vec3::from(v.position)).filter(|p| p.is_finite());
    let mut grid: HashMap<glam::IVec3, Vec<u32>> = HashMap::new();
    let faces = source.faces.as_chunks::<3>().0;
    // Грань-великан (плоскость на всю сцену) заняла бы слишком много ячеек: такие
    // проверяются для каждой вершины, но сначала по габаритам.
    let mut giants: Vec<(u32, Vec3, Vec3)> = Vec::new();
    for (n, f) in faces.iter().enumerate() {
        let (Some(a), Some(b), Some(c)) = (at(f[0]), at(f[1]), at(f[2])) else { continue };
        let (from, to) = (a.min(b).min(c), a.max(b).max(c));
        let (low, high) = (cell(from), cell(to));
        if (high - low).max_element() > 64 {
            giants.push((n as u32, from - reach, to + reach));
            continue;
        }
        for x in low.x..=high.x {
            for y in low.y..=high.y {
                for z in low.z..=high.z {
                    grid.entry(glam::IVec3::new(x, y, z)).or_default().push(n as u32);
                }
            }
        }
    }
    let mut report = Transferred::default();
    for &index in vertices {
        let Some(vertex) = pmx.vertices.get_mut(index) else { continue };
        let p = Vec3::from(vertex.position);
        let home = cell(p);
        let mut best: Option<(f32, u32, [f32; 3])> = None;
        let around = (0..27)
            .map(|step| home + glam::IVec3::new(step % 3 - 1, step / 3 % 3 - 1, step / 9 - 1))
            .flat_map(|near| grid.get(&near).map_or(&[][..], Vec::as_slice).iter().copied());
        let large = giants.iter().filter(|(_, from, to)| p.cmpge(*from).all() && p.cmple(*to).all()).map(|(n, ..)| *n);
        for n in around.chain(large) {
            let f = faces[n as usize];
            let (Some(a), Some(b), Some(c)) = (at(f[0]), at(f[1]), at(f[2])) else { continue };
            let (distance, shares) = nearest_on_triangle(p, [a, b, c]);
            if distance <= reach && best.is_none_or(|(have, ..)| distance < have) {
                best = Some((distance, n, shares));
            }
        }
        let Some((_, n, shares)) = best else {
            report.far += 1;
            continue;
        };
        let mut list: Vec<(i32, f32)> = Vec::new();
        let mut lost = false;
        for (corner, share) in faces[n as usize].iter().zip(shares) {
            for (bone, weight) in weights::influences(&source.vertices[*corner as usize].skinning) {
                match usize::try_from(bone).ok().and_then(|b| bone_of.get(b)).copied().flatten() {
                    Some(own) => match list.iter_mut().find(|(b, _)| *b == own) {
                        Some(entry) => entry.1 += weight * share,
                        None => list.push((own, weight * share)),
                    },
                    None => lost |= weight * share > 1e-3,
                }
            }
        }
        report.missing_bones += usize::from(lost);
        list.retain(|(_, w)| *w >= 1e-3);
        if list.is_empty() {
            continue;
        }
        vertex.skinning = weights::rebuild(&Skinning::Bdef1 { bone: list[0].0 }, &list);
        report.vertices += 1;
    }
    report
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clothes_take_weights_from_the_nearest_surface() {
        let bone = |name: &str| Bone { name: name.into(), ..Bone::default() };
        let mut body = Pmx { bones: vec![bone("лишняя"), bone("рука"), bone("кисть")], ..Pmx::default() };
        for (position, bone) in [([0.0, 0.0, 0.0], 1), ([4.0, 0.0, 0.0], 2), ([0.0, 4.0, 0.0], 1)] {
            body.vertices.push(Vertex { position, skinning: Skinning::Bdef1 { bone }, ..Vertex::default() });
        }
        body.faces = vec![0, 1, 2];
        let mut cloth = Pmx { bones: vec![bone("кисть"), bone("рука")], ..Pmx::default() };
        for position in [[2.0, 0.0, 0.3], [0.0, 0.0, -0.3], [50.0, 0.0, 0.0]] {
            cloth.vertices.push(Vertex { position, ..Vertex::default() });
        }
        let report = weights_from(&mut cloth, &[0, 1, 2], &body, 1.0);
        assert_eq!(report, Transferred { vertices: 2, far: 1, missing_bones: 0 });
        assert!((weights::weight_of(&cloth.vertices[0].skinning, 0) - 0.5).abs() < 1e-5, "{:?}", cloth.vertices[0].skinning);
        assert_eq!(cloth.vertices[1].skinning, Skinning::Bdef1 { bone: 1 });
        // Кости, которой в модели нет, вес не достаётся.
        cloth.bones.remove(0);
        cloth.vertices[1].skinning = Skinning::Bdef1 { bone: 0 };
        assert_eq!(weights_from(&mut cloth, &[0], &body, 1.0).missing_bones, 1);
        assert_eq!(cloth.vertices[0].skinning, Skinning::Bdef1 { bone: 0 });
    }

    #[test]
    fn a_huge_face_gives_its_weights_too() {
        let mut plane = Pmx { bones: vec![Bone { name: "вода".into(), ..Bone::default() }], ..Pmx::default() };
        for position in [[-500.0, 0.0, -500.0], [500.0, 0.0, -500.0], [0.0, 0.0, 500.0]] {
            plane.vertices.push(Vertex { position, skinning: Skinning::Bdef1 { bone: 0 }, ..Vertex::default() });
        }
        plane.faces = vec![0, 1, 2];
        let mut boat = plane.clone();
        boat.vertices[0].position = [3.0, 0.1, 0.0];
        let report = weights_from(&mut boat, &[0, 1], &plane, 0.2);
        assert_eq!((report.vertices, report.far), (2, 0));
    }

    #[test]
    fn the_nearest_point_is_found_in_every_region() {
        let t = [Vec3::ZERO, Vec3::X, Vec3::Y];
        for (p, distance) in [
            ([0.25, 0.25, 1.0], 1.0),
            ([-1.0, -1.0, 0.0], 2.0f32.sqrt()),
            ([2.0, 0.0, 0.0], 1.0),
            ([0.0, 3.0, 0.0], 2.0),
            ([0.5, -1.0, 0.0], 1.0),
            ([-2.0, 0.5, 0.0], 2.0),
            ([1.0, 1.0, 0.0], 0.5f32.sqrt()),
        ] {
            let (found, shares) = nearest_on_triangle(p.into(), t);
            assert!((found - distance).abs() < 1e-5, "{p:?}: {found}");
            assert!((shares.iter().sum::<f32>() - 1.0).abs() < 1e-5);
        }
    }
}
