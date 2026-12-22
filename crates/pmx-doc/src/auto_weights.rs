//! Веса по расстоянию до костей: заготовка для новой одежды и волос, которую
//! потом доводят кистью. Заменяет якоря старого редактора.

use glam::Vec3;
use mmd_format::pmx::*;

use crate::weights;

/// Отрезки, которыми кость тянет сетку: от неё к каждому потомку из списка и к хвосту.
fn segments(pmx: &Pmx, bones: &[usize]) -> Vec<(i32, Vec3, Vec3)> {
    let mut out = Vec::new();
    for &index in bones {
        let Some(bone) = pmx.bones.get(index) else { continue };
        let from = Vec3::from(bone.position);
        let before = out.len();
        let next = bones.iter().filter_map(|&b| pmx.bones.get(b)).filter(|b| b.parent == index as i32);
        out.extend(next.map(|b| (index as i32, from, Vec3::from(b.position))));
        if out.len() == before {
            let tail = if bone.flags.contains(BoneFlags::TAIL_IS_BONE) {
                usize::try_from(bone.tail_bone).ok().and_then(|t| pmx.bones.get(t)).map_or(from, |t| t.position.into())
            } else {
                from + Vec3::from(bone.tail_offset)
            };
            out.push((index as i32, from, tail));
        }
    }
    out
}

fn distance(point: Vec3, a: Vec3, b: Vec3) -> f32 {
    let along = b - a;
    let share = if along.length_squared() > 1e-12 { ((point - a).dot(along) / along.length_squared()).clamp(0.0, 1.0) } else { 0.0 };
    point.distance(a + along * share)
}

/// Привязать вершины к ближайшим из `bones`. `softness` от 0 до 1 — насколько
/// широк переход между костями; `most` — сколько костей на вершину, от 1 до 4.
/// Возвращает, сколько вершин получили веса.
pub fn assign(pmx: &mut Pmx, vertices: &[usize], bones: &[usize], softness: f32, most: usize) -> usize {
    let segments = segments(pmx, bones);
    if segments.is_empty() {
        return 0;
    }
    // Чем мягче переход, тем медленнее вес падает с расстоянием.
    let power = 1.0 + (1.0 - softness.clamp(0.0, 1.0)) * 7.0;
    let mut done = 0;
    for &index in vertices {
        let Some(vertex) = pmx.vertices.get_mut(index) else { continue };
        let point = Vec3::from(vertex.position);
        let mut near: Vec<(i32, f32)> = Vec::new();
        for (bone, a, b) in &segments {
            let far = distance(point, *a, *b);
            match near.iter_mut().find(|(have, _)| have == bone) {
                Some((_, best)) => *best = best.min(far),
                None => near.push((*bone, far)),
            }
        }
        near.sort_by(|a, b| a.1.total_cmp(&b.1));
        near.truncate(most.clamp(1, 4));
        let closest = near[0].1.max(1e-4);
        let mut list: Vec<(i32, f32)> = near.iter().map(|(bone, far)| (*bone, (closest / far.max(1e-4)).powf(power))).collect();
        // Доли в пару процентов только мешают: их не видно, а вершина становится дороже.
        list.retain(|(_, w)| *w > 0.03);
        let total: f32 = list.iter().map(|w| w.1).sum();
        list.iter_mut().for_each(|w| w.1 /= total);
        vertex.skinning = weights::rebuild(&Skinning::Bdef1 { bone: list[0].0 }, &list);
        done += 1;
    }
    done
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vertices_follow_the_nearest_bones_with_a_soft_border() {
        let mut p = Pmx::default();
        for (y, parent) in [(0.0, -1), (4.0, 0)] {
            p.bones.push(Bone { position: [0.0, y, 0.0], parent, tail_offset: [0.0, 4.0, 0.0], ..Bone::default() });
        }
        for y in [1.0, 4.0, 7.0] {
            p.vertices.push(Vertex { position: [0.5, y, 0.0], ..Vertex::default() });
        }
        assert_eq!(assign(&mut p, &[0, 1, 2, 99], &[0, 1], 0.5, 2), 3);
        let weight = |v: usize, b| weights::weight_of(&p.vertices[v].skinning, b);
        assert!(weight(0, 0) > 0.95 && weight(2, 1) > 0.95, "{:?}", p.vertices);
        assert!((weight(1, 0) - 0.5).abs() < 1e-3, "на стыке — поровну");
        assert_eq!(assign(&mut p, &[1], &[0, 1], 1.0, 1), 1);
        assert!(matches!(p.vertices[1].skinning, Skinning::Bdef1 { .. }));
        assert_eq!(assign(&mut p, &[0], &[], 1.0, 4), 0);
    }
}
