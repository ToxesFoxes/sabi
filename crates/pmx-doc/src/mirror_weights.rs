//! «Отразить вершину» старого редактора: вершина получает веса ближайших вершин
//! по другую сторону от X = 0, а кости заменяются парными.

use std::collections::HashMap;

use glam::Vec3;
use mmd_format::pmx::{Pmx, Skinning};

use crate::weights::rebuild;

/// Кости без пары по имени ищут пару рядом с зеркальным местом, не дальше этого.
const NEAR_BONE: f32 = 1.0;

fn flipped(p: [f32; 3]) -> Vec3 {
    Vec3::new(-p[0], p[1], p[2])
}

/// Имя парной кости. Старый редактор меняет только 左 и 右, стоящие первыми или последними.
fn other_name(name: &str) -> Option<String> {
    let other = |c: char| match c {
        '左' => Some('右'),
        '右' => Some('左'),
        _ => None,
    };
    let (first, last) = (name.chars().next()?, name.chars().next_back()?);
    if let Some(new) = other(first) {
        return Some(format!("{new}{}", &name[first.len_utf8()..]));
    }
    other(last).map(|new| format!("{}{new}", &name[..name.len() - last.len_utf8()]))
}

/// Парная кость по одному лишь имени, как у «Отразить позу» старого редактора.
/// Без знака стороны ищется тёзка: он тоже считается парой.
pub fn named_pair(pmx: &Pmx, bone: usize) -> Option<usize> {
    let own = &pmx.bones.get(bone)?.name;
    let name = other_name(own).unwrap_or_else(|| own.clone());
    pmx.bones.iter().position(|b| b.name == name).filter(|pair| *pair != bone)
}

/// Парная кость каждой кости; кость с другим именем — пара самой себе,
/// а из костей с одинаковым именем — первая.
fn pairs(pmx: &Pmx) -> Vec<Option<i32>> {
    let by_name: HashMap<&str, usize> = pmx.bones.iter().enumerate().rev().map(|(i, b)| (b.name.as_str(), i)).collect();
    let near = |own: usize| {
        let place = flipped(pmx.bones[own].position);
        let others = pmx.bones.iter().enumerate().filter(|(i, _)| *i != own);
        let far = others.map(|(i, b)| (i, Vec3::from(b.position).distance_squared(place)));
        far.filter(|(_, d)| *d < NEAR_BONE).min_by(|a, b| a.1.total_cmp(&b.1)).map(|(i, _)| i)
    };
    let pair = |(i, bone): (usize, &mmd_format::pmx::Bone)| match other_name(&bone.name) {
        Some(name) => by_name.get(name.as_str()).copied().or_else(|| near(i)),
        None => by_name.get(bone.name.as_str()).copied(),
    };
    pmx.bones.iter().enumerate().map(|b| pair(b).map(|i| i as i32)).collect()
}

/// Вершина, веса которой ещё не заданы: целиком на нулевой кости.
fn untouched(skinning: &Skinning) -> bool {
    matches!(skinning, Skinning::Bdef1 { bone: 0 })
}

/// Новые веса вершин `vertices` по `count` ближайшим к зеркальному месту вершинам.
/// `step` получает номер посчитанной вершины; ответ `false` прерывает расчёт.
pub fn mirror_near(pmx: &Pmx, vertices: &[usize], count: usize, mut step: impl FnMut(usize) -> bool) -> Option<Vec<(usize, Skinning)>> {
    let pair = pairs(pmx);
    let paired = |bone: i32| usize::try_from(bone).ok().and_then(|b| *pair.get(b)?);
    // Вершины по порядку X: дальше найденных по одной этой оси искать незачем.
    let mut order: Vec<(f32, usize)> = pmx.vertices.iter().enumerate().map(|(i, v)| (v.position[0], i)).collect();
    order.retain(|(x, i)| x.is_finite() && !untouched(&pmx.vertices[*i].skinning));
    order.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out = Vec::new();
    for (n, &index) in vertices.iter().enumerate() {
        if !step(n) {
            return None;
        }
        let Some(vertex) = pmx.vertices.get(index) else { continue };
        let near = nearest(pmx, &order, flipped(vertex.position), index, count.max(1));
        let Some(&(best, source)) = near.first() else { continue };
        let new = if near.len() == 1 || best == 0.0 {
            copied(pmx, index, &pmx.vertices[source].skinning, &paired)
        } else {
            mixed(pmx, &near, best, &paired)
        };
        if let Some(new) = new.filter(|new| *new != vertex.skinning) {
            out.push((index, new));
        }
    }
    Some(out)
}

/// До `count` ближайших вершин: квадрат расстояния и номер, от ближней к дальней.
fn nearest(pmx: &Pmx, order: &[(f32, usize)], place: Vec3, own: usize, count: usize) -> Vec<(f32, usize)> {
    let start = order.partition_point(|(x, _)| *x < place.x);
    let mut found: Vec<(f32, usize)> = Vec::with_capacity(count + 1);
    let mut look = |&(x, i): &(f32, usize)| {
        let away = (x - place.x).powi(2);
        if found.len() == count && away > found[count - 1].0 {
            return false;
        }
        if i != own {
            let entry = (Vec3::from(pmx.vertices[i].position).distance_squared(place), i);
            let at = found.partition_point(|f| *f < entry);
            if entry.0.is_finite() && at < count {
                found.insert(at, entry);
                found.truncate(count);
            }
        }
        true
    };
    let _ = order[start..].iter().all(&mut look);
    let _ = order[..start].iter().rev().all(&mut look);
    found
}

/// Веса одной вершины целиком, вместе с видом привязки.
fn copied(pmx: &Pmx, index: usize, from: &Skinning, paired: &dyn Fn(i32) -> Option<i32>) -> Option<Skinning> {
    if let Skinning::Sdef { bones: [a, b], weight, r0, r1, .. } = from
        && let (Some(a), Some(b)) = (paired(*a), paired(*b))
        && let (Some(first), Some(second)) = (pmx.bones.get(a as usize), pmx.bones.get(b as usize))
    {
        let (start, end) = (Vec3::from(first.position), Vec3::from(second.position));
        let way = (end - start).normalize_or_zero();
        let c = (start + way * way.dot(Vec3::from(pmx.vertices[index].position) - start)).into();
        let (r0, r1) = (flipped(*r0).into(), flipped(*r1).into());
        return Some(if a > b {
            Skinning::Sdef { bones: [b, a], weight: 1.0 - weight, c, r0: r1, r1: r0 }
        } else {
            Skinning::Sdef { bones: [a, b], weight: *weight, c, r0, r1 }
        });
    }
    gathered(from, crate::weights::influences(from), paired)
}

/// Веса нескольких вершин: чем дальше вершина, тем меньше её доля.
fn mixed(pmx: &Pmx, near: &[(f32, usize)], best: f32, paired: &dyn Fn(i32) -> Option<i32>) -> Option<Skinning> {
    let mut sum: Vec<(i32, f32)> = Vec::new();
    for &(distance, vertex) in near {
        for (bone, weight) in crate::weights::influences(&pmx.vertices[vertex].skinning) {
            add(&mut sum, bone, weight * best / distance);
        }
    }
    gathered(&Skinning::Bdef1 { bone: 0 }, sum, paired)
}

fn add(list: &mut Vec<(i32, f32)>, bone: i32, weight: f32) {
    match list.iter_mut().find(|(b, _)| *b == bone) {
        Some(entry) => entry.1 += weight,
        None => list.push((bone, weight)),
    }
}

/// Привязка из весов по парным костям: от большего веса к меньшему.
fn gathered(kind: &Skinning, mut list: Vec<(i32, f32)>, paired: &dyn Fn(i32) -> Option<i32>) -> Option<Skinning> {
    list.sort_by(|a, b| b.1.total_cmp(&a.1));
    let mut own = Vec::new();
    list.iter().take(4).for_each(|(bone, weight)| {
        if let Some(bone) = paired(*bone) {
            add(&mut own, bone, *weight);
        }
    });
    own.sort_by(|a, b| b.1.total_cmp(&a.1));
    let kind = if matches!(kind, Skinning::Sdef { .. }) { &Skinning::Bdef1 { bone: 0 } } else { kind };
    (!own.is_empty()).then(|| rebuild(kind, &own))
}

#[cfg(test)]
mod tests {
    use super::*;
    use mmd_format::pmx::{Bone, Vertex};

    fn model() -> Pmx {
        let bone = |name: &str, x: f32| Bone { name: name.into(), position: [x, 0.0, 0.0], ..Bone::default() };
        let vertex = |x: f32, y: f32, skinning| Vertex { position: [x, y, 0.0], skinning, ..Vertex::default() };
        Pmx {
            bones: vec![bone("センター", 0.0), bone("左腕", 1.0), bone("右腕", -1.0), bone("左指", 2.0)],
            vertices: vec![
                vertex(1.0, 0.0, Skinning::Bdef2 { bones: [1, 0], weight: 0.75 }),
                vertex(-1.0, 0.0, Skinning::Bdef1 { bone: 0 }),
                vertex(1.0, 3.0, Skinning::Bdef1 { bone: 1 }),
                vertex(-1.0, 1.0, Skinning::Bdef1 { bone: 0 }),
            ],
            ..Pmx::default()
        }
    }

    #[test]
    fn a_named_pair_has_the_sign_first_or_last() {
        let names = ["左腕", "右腕", "足左", "足右", "前左髪", "前右髪", "arm_L", "arm_R", "頭", "頭"];
        let bones = names.iter().enumerate().map(|(i, name)| {
            let x = if i % 2 == 0 { 1.0 } else { -1.0 };
            Bone { name: (*name).into(), position: [x, 0.0, 0.0], ..Bone::default() }
        });
        let p = Pmx { bones: bones.collect(), ..Pmx::default() };
        let pairs: Vec<_> = (0..names.len()).map(|b| named_pair(&p, b)).collect();
        assert_eq!(pairs[..8], [Some(1), Some(0), Some(3), Some(2), None, None, None, None]);
        assert_eq!((pairs[8], pairs[9], named_pair(&p, 10)), (None, Some(8), None));
    }

    #[test]
    fn one_vertex_is_copied_and_several_are_mixed_by_distance() {
        let p = model();
        let one = mirror_near(&p, &[1], 1, |_| true).unwrap();
        assert_eq!(one, vec![(1, Skinning::Bdef2 { bones: [2, 0], weight: 0.75 })]);
        // До первой вершины 1, до второй 4 (в квадрате): доли 1 и 1/4.
        let two = mirror_near(&p, &[3], 2, |_| true).unwrap();
        let (_, Skinning::Bdef2 { bones, weight }) = two[0] else { panic!("две кости: {two:?}") };
        assert_eq!(bones, [2, 0]);
        assert!((weight - (0.75 + 0.25) / 1.25).abs() < 1e-6);
    }

    #[test]
    fn only_japanese_sides_at_the_ends_of_a_name_are_swapped() {
        let bone = |name: &str| Bone { name: name.into(), ..Bone::default() };
        let names = ["左腕", "右腕", "Arm_L", "Arm_R", "腕左", "腕右", "中左中", "中右中", "ひじ", "ひじ"];
        let p = Pmx { bones: names.map(bone).to_vec(), ..Pmx::default() };
        assert_eq!(pairs(&p), [1, 0, 2, 3, 5, 4, 6, 7, 8, 8].map(Some));
    }

    #[test]
    fn a_stopped_run_gives_nothing() {
        assert!(mirror_near(&model(), &[1, 3], 1, |n| n < 1).is_none());
    }
}
