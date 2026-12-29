//! Правка привязки вершин к костям. Каждая функция возвращает привязку,
//! в которой веса неотрицательны и в сумме дают единицу, а костей не
//! больше четырёх — то есть годную для записи в PMX.

use std::collections::HashMap;

use mmd_format::pmx::{Pmx, Skinning};

/// Кости вершины с ненулевым весом. Повторы одной кости сложены.
pub fn influences(skinning: &Skinning) -> Vec<(i32, f32)> {
    let (bones, weights, count) = skinning.influences();
    let mut out: Vec<(i32, f32)> = Vec::with_capacity(count);
    for (&bone, &weight) in bones.iter().zip(&weights).take(count) {
        if !weight.is_finite() || weight <= 0.0 {
            continue;
        }
        match out.iter_mut().find(|(b, _)| *b == bone) {
            Some(entry) => entry.1 += weight,
            None => out.push((bone, weight)),
        }
    }
    out
}

/// Вес кости у вершины (ноль, если вершина к ней не привязана).
pub fn weight_of(skinning: &Skinning, bone: i32) -> f32 {
    influences(skinning).into_iter().find(|(b, _)| *b == bone).map_or(0.0, |(_, w)| w)
}

/// Вес кости у вершины, привязанной к ней хотя бы с нулевым весом.
pub fn bound(skinning: &Skinning, bone: i32) -> Option<f32> {
    let (bones, weights, count) = skinning.influences();
    let mut own = bones.iter().zip(&weights).take(count).filter(|(b, _)| bone >= 0 && **b == bone).map(|(_, w)| *w).peekable();
    own.peek()?;
    Some(own.sum())
}

/// Собрать привязку из списка «кость, вес». Вид привязки выбирается по
/// числу костей; сферическая и кватернионная привязки исходной вершины
/// сохраняются, если число костей это позволяет.
pub fn rebuild(original: &Skinning, list: &[(i32, f32)]) -> Skinning {
    let mut list: Vec<(i32, f32)> = list.iter().copied().filter(|(_, w)| w.is_finite() && *w > 0.0).collect();
    // Формат вмещает четыре кости: лишние, с самым малым весом, отбрасываются.
    while list.len() > 4 {
        let weakest = list.iter().enumerate().min_by(|a, b| a.1.1.total_cmp(&b.1.1)).map_or(0, |(i, _)| i);
        list.remove(weakest);
    }
    let total: f32 = list.iter().map(|(_, w)| w).sum();
    if total <= 0.0 {
        // Вершина обязана на что-то опираться: остаётся её первая кость.
        return Skinning::Bdef1 { bone: original.influences().0[0] };
    }
    // Уже нормированные веса не трогаются, чтобы не вносить ошибку округления.
    if (total - 1.0).abs() > 1e-6 {
        for entry in &mut list {
            entry.1 /= total;
        }
    }
    match (list.as_slice(), original) {
        ([(bone, _)], _) => Skinning::Bdef1 { bone: *bone },
        ([(a, weight), (b, _)], Skinning::Sdef { c, r0, r1, .. }) => {
            Skinning::Sdef { bones: [*a, *b], weight: *weight, c: *c, r0: *r0, r1: *r1 }
        }
        ([(a, weight), (b, _)], _) => Skinning::Bdef2 { bones: [*a, *b], weight: *weight },
        (many, original) => {
            // Свободные места занимает первая кость с нулевым весом: ссылка
            // «в никуда» в этих местах роняет некоторые программы.
            let mut bones = [many[0].0; 4];
            let mut weights = [0.0f32; 4];
            for (slot, (bone, weight)) in many.iter().enumerate() {
                (bones[slot], weights[slot]) = (*bone, *weight);
            }
            if matches!(original, Skinning::Qdef { .. }) { Skinning::Qdef { bones, weights } } else { Skinning::Bdef4 { bones, weights } }
        }
    }
}

/// Четыре места «кость, вес», как у вершины прежнего редактора: от большего веса к меньшему.
/// Пустое место — кость −1.
pub type Slots = [(i32, f32); 4];

pub fn slots(skinning: &Skinning) -> Slots {
    let mut list = influences(skinning);
    list.sort_by(|a, b| b.1.total_cmp(&a.1));
    let mut slots = [(-1, 0.0); 4];
    slots.iter_mut().zip(list).for_each(|(slot, own)| *slot = own);
    slots
}

/// Положить вес кости так, как это делает кисть прежнего редактора: она знает только два первых
/// места. Новая кость садится на свободное или на слабое, второе получает остаток до единицы.
pub fn lay(slots: &mut Slots, bone: i32, new: impl Fn(f32) -> f32) {
    let at = match slots.iter().take(2).position(|s| s.0 == bone) {
        Some(at) => at,
        None if slots[0].0 < 0 => 0,
        None if slots[1].0 < 0 => 1,
        None => usize::from(slots[0].1 >= slots[1].1),
    };
    let weight = new(slots[at].1).clamp(0.0, 1.0);
    slots[at] = (bone, weight);
    if slots[1 - at].0 >= 0 {
        slots[1 - at].1 = 1.0 - weight;
    }
}

/// Веса между весами двух вершин; остаются `most` самых сильных костей.
pub fn between(a: &Slots, b: &Slots, t: f32, most: usize) -> Slots {
    let mut list: Vec<(i32, f32)> = Vec::new();
    for ((bone, weight), share) in a.iter().map(|w| (*w, 1.0 - t)).chain(b.iter().map(|w| (*w, t))) {
        match list.iter_mut().find(|w| w.0 == bone) {
            Some(own) => own.1 += weight * share,
            None => list.push((bone, weight * share)),
        }
    }
    list.retain(|w| w.0 >= 0 && w.1 > 0.0);
    list.sort_by(|a, b| b.1.total_cmp(&a.1));
    let mut slots = [(-1, 0.0); 4];
    slots[..most.min(4)].iter_mut().zip(list).for_each(|(slot, own)| *slot = own);
    slots
}

/// Привязка по этим местам. Вид выбирается по числу костей или всегда кватернионный.
pub fn settle(slots: &Slots, qdef: bool) -> Skinning {
    let list: Vec<(i32, f32)> = slots.iter().copied().filter(|s| s.0 >= 0).collect();
    let plain = Skinning::Bdef1 { bone: list.first().map_or(0, |s| s.0) };
    let made = rebuild(&plain, &list);
    if !qdef {
        return made;
    }
    let own = influences(&made);
    let (mut bones, mut weights) = ([own.first().map_or(0, |w| w.0); 4], [0.0; 4]);
    own.iter().enumerate().for_each(|(k, (b, w))| (bones[k], weights[k]) = (*b, *w));
    Skinning::Qdef { bones, weights }
}

/// Привести веса к сумме 1 и убрать повторы костей.
pub fn normalize(skinning: &Skinning) -> Skinning {
    rebuild(skinning, &influences(skinning))
}

/// Задать вес кости. Остальные кости делят оставшееся в прежних пропорциях.
/// Если других костей нет, вершина остаётся целиком на этой кости: убрать
/// единственную кость нельзя.
pub fn set_weight(skinning: &Skinning, bone: i32, weight: f32) -> Skinning {
    let weight = if weight.is_finite() { weight.clamp(0.0, 1.0) } else { 0.0 };
    let mut list = influences(skinning);
    let others: f32 = list.iter().filter(|(b, _)| *b != bone).map(|(_, w)| w).sum();
    if others <= 0.0 {
        return if list.is_empty() || weight > 0.0 { Skinning::Bdef1 { bone } } else { normalize(skinning) };
    }
    for entry in &mut list {
        if entry.0 != bone {
            entry.1 *= (1.0 - weight) / others;
        }
    }
    match list.iter_mut().find(|(b, _)| *b == bone) {
        Some(entry) => entry.1 = weight,
        None => list.push((bone, weight)),
    }
    rebuild(skinning, &list)
}

/// Прибавить к весу кости (или убавить при отрицательном значении).
pub fn add_weight(skinning: &Skinning, bone: i32, delta: f32) -> Skinning {
    // Веса сначала приводятся к сумме 1, иначе прибавка считалась бы от неверной основы.
    let normalized = normalize(skinning);
    set_weight(&normalized, bone, weight_of(&normalized, bone) + delta)
}

/// Передать вес одной кости другой.
pub fn replace_bone(skinning: &Skinning, from: i32, to: i32) -> Skinning {
    let mut list = influences(skinning);
    for entry in &mut list {
        if entry.0 == from {
            entry.0 = to;
        }
    }
    // После замены одна кость может встретиться дважды: веса складываются.
    let mut merged: Vec<(i32, f32)> = Vec::with_capacity(list.len());
    for (bone, weight) in list {
        match merged.iter_mut().find(|(b, _)| *b == bone) {
            Some(entry) => entry.1 += weight,
            None => merged.push((bone, weight)),
        }
    }
    rebuild(skinning, &merged)
}

/// Что кисть делает с весом кости.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Brush {
    /// Прибавляет вес.
    Add,
    /// Убавляет вес.
    Subtract,
    /// Доводит вес до заданного.
    Blend { target: f32 },
}

/// Мазок кисти по весу кости `bone`. `touched` — вершины под кистью и сила
/// кисти в каждой из них (единица в середине, ноль у края). Остальные кости
/// вершины делят остаток в прежних пропорциях. Возвращает число изменённых вершин.
pub fn paint(pmx: &mut Pmx, bone: i32, touched: &[(usize, f32)], brush: Brush, strength: f32) -> usize {
    let mut changed = 0;
    for &(index, force) in touched {
        let Some(vertex) = pmx.vertices.get_mut(index) else { continue };
        let amount = strength * force.clamp(0.0, 1.0);
        if !amount.is_finite() || amount <= 0.0 {
            continue;
        }
        let now = weight_of(&normalize(&vertex.skinning), bone);
        let wanted = match brush {
            Brush::Add => now + amount,
            Brush::Subtract => now - amount,
            Brush::Blend { target } => now + (target - now) * amount.min(1.0),
        };
        let painted = set_weight(&normalize(&vertex.skinning), bone, wanted);
        if painted != vertex.skinning {
            vertex.skinning = painted;
            changed += 1;
        }
    }
    changed
}

/// Сгладить веса: каждая вершина из `touched` сдвигается к среднему своих
/// соседей по сетке на долю, заданную её силой (0 — не меняется, 1 — берёт
/// среднее целиком). Вершины, стоящие в одной точке (шов развёртки), считаются
/// одной и получают одинаковые веса. Возвращает число изменённых вершин.
pub fn smooth(pmx: &mut Pmx, touched: &[(usize, f32)]) -> usize {
    let count = pmx.vertices.len();
    let mut force = vec![0.0f32; count];
    for &(index, value) in touched {
        if let Some(slot) = force.get_mut(index) {
            *slot = slot.max(value.clamp(0.0, 1.0));
        }
    }
    // Вершины в одной точке объединены в узел: у него общие соседи и общий результат.
    let mut node_of_place: HashMap<[u32; 3], usize> = HashMap::new();
    let node: Vec<usize> = pmx
        .vertices
        .iter()
        .map(|v| {
            let next = node_of_place.len();
            *node_of_place.entry(v.position.map(f32::to_bits)).or_insert(next)
        })
        .collect();
    let nodes = node_of_place.len();
    let mut active = vec![false; nodes];
    for (index, value) in force.iter().enumerate() {
        active[node[index]] |= *value > 0.0;
    }
    let mut neighbours: Vec<Vec<usize>> = vec![Vec::new(); nodes];
    for face in pmx.faces.as_chunks::<3>().0 {
        let Ok(corners) = <[usize; 3]>::try_from(face.iter().map(|v| *v as usize).filter(|v| *v < count).collect::<Vec<_>>()) else {
            continue;
        };
        for (k, &corner) in corners.iter().enumerate() {
            if active[node[corner]] {
                for other in [corners[(k + 1) % 3], corners[(k + 2) % 3]] {
                    if node[other] != node[corner] && !neighbours[node[corner]].contains(&other) {
                        neighbours[node[corner]].push(other);
                    }
                }
            }
        }
    }
    // Все новые веса считаются по состоянию до сглаживания.
    let mut average: Vec<Option<Vec<(i32, f32)>>> = vec![None; nodes];
    for (at, around) in neighbours.iter().enumerate().filter(|(_, around)| !around.is_empty()) {
        let mut sum: Vec<(i32, f32)> = Vec::new();
        for &vertex in around {
            for (bone, weight) in influences(&normalize(&pmx.vertices[vertex].skinning)) {
                match sum.iter_mut().find(|(b, _)| *b == bone) {
                    Some(entry) => entry.1 += weight,
                    None => sum.push((bone, weight)),
                }
            }
        }
        sum.iter_mut().for_each(|entry| entry.1 /= around.len() as f32);
        average[at] = Some(sum);
    }
    let mut changed = 0;
    for index in 0..count {
        let (Some(target), true) = (&average[node[index]], force[index] > 0.0) else { continue };
        let own = normalize(&pmx.vertices[index].skinning);
        let mut mixed: Vec<(i32, f32)> = influences(&own).into_iter().map(|(bone, weight)| (bone, weight * (1.0 - force[index]))).collect();
        for &(bone, weight) in target {
            match mixed.iter_mut().find(|(b, _)| *b == bone) {
                Some(entry) => entry.1 += weight * force[index],
                None => mixed.push((bone, weight * force[index])),
            }
        }
        // Следы веса меньше тысячной только занимают место в привязке.
        mixed.retain(|(_, weight)| *weight >= 1e-3);
        let smoothed = rebuild(&own, &mixed);
        if smoothed != pmx.vertices[index].skinning {
            pmx.vertices[index].skinning = smoothed;
            changed += 1;
        }
    }
    changed
}

/// Что получилось при зеркальном переносе.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mirrored {
    pub copied: usize,
    /// Вершин, у которых на другой стороне не нашлось пары.
    pub unmatched: usize,
}

/// Перенести на вершины `vertices` веса вершин, стоящих зеркально им
/// относительно плоскости X = 0 (не дальше `tolerance` от зеркальной точки).
/// Кости заменяются парными с другой стороны («左腕» ↔ «右腕»); кость без пары
/// остаётся собой. Вершины на самой плоскости не трогаются.
pub fn mirror(pmx: &mut Pmx, vertices: &[usize], tolerance: f32) -> Mirrored {
    let tolerance = tolerance.max(1e-6);
    let cell = |p: [f32; 3]| p.map(|v| (v / tolerance).floor() as i64);
    let mut grid: HashMap<[i64; 3], Vec<usize>> = HashMap::new();
    for (index, vertex) in pmx.vertices.iter().enumerate() {
        if vertex.position.iter().all(|v| v.is_finite()) {
            grid.entry(cell(vertex.position)).or_default().push(index);
        }
    }
    let by_name: HashMap<&str, usize> = pmx.bones.iter().enumerate().rev().map(|(i, b)| (b.name.as_str(), i)).collect();
    let pair: Vec<i32> = pmx
        .bones
        .iter()
        .enumerate()
        .map(|(i, b)| crate::ops::mesh::other_side(&b.name).and_then(|name| by_name.get(name.as_str()).copied()).unwrap_or(i) as i32)
        .collect();
    let paired = |bone: i32| usize::try_from(bone).ok().and_then(|b| pair.get(b)).copied().unwrap_or(bone);
    let flipped = |v: [f32; 3]| [-v[0], v[1], v[2]];

    let mut report = Mirrored::default();
    let mut results: Vec<(usize, Skinning)> = Vec::new();
    for &index in vertices {
        let Some(vertex) = pmx.vertices.get(index) else { continue };
        if vertex.position[0].abs() <= tolerance {
            continue;
        }
        let wanted = flipped(vertex.position);
        let home = cell(wanted);
        let mut best: Option<(usize, f32)> = None;
        for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    for &candidate in grid.get(&[home[0] + dx, home[1] + dy, home[2] + dz]).map_or(&[][..], Vec::as_slice) {
                        let p = pmx.vertices[candidate].position;
                        let distance = ((p[0] - wanted[0]).powi(2) + (p[1] - wanted[1]).powi(2) + (p[2] - wanted[2]).powi(2)).sqrt();
                        if distance <= tolerance && best.is_none_or(|(_, nearest)| distance < nearest) {
                            best = Some((candidate, distance));
                        }
                    }
                }
            }
        }
        let Some((source, _)) = best else {
            report.unmatched += 1;
            continue;
        };
        let mirrored = match pmx.vertices[source].skinning {
            Skinning::Bdef1 { bone } => Skinning::Bdef1 { bone: paired(bone) },
            Skinning::Bdef2 { bones, weight } => Skinning::Bdef2 { bones: bones.map(paired), weight },
            Skinning::Bdef4 { bones, weights } => Skinning::Bdef4 { bones: bones.map(paired), weights },
            Skinning::Qdef { bones, weights } => Skinning::Qdef { bones: bones.map(paired), weights },
            // Точки сферической привязки отражаются вместе с вершиной.
            Skinning::Sdef { bones, weight, c, r0, r1 } => {
                Skinning::Sdef { bones: bones.map(paired), weight, c: flipped(c), r0: flipped(r0), r1: flipped(r1) }
            }
        };
        results.push((index, mirrored));
    }
    // Источники читались до записи: перенос «крест-накрест» не портит сам себя.
    for (index, skinning) in results {
        if pmx.vertices[index].skinning != skinning {
            pmx.vertices[index].skinning = skinning;
            report.copied += 1;
        }
    }
    report
}

#[cfg(test)]
mod tests {
    use super::*;

    fn total(skinning: &Skinning) -> f32 {
        influences(skinning).iter().map(|(_, w)| w).sum()
    }

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-6
    }

    #[test]
    fn setting_a_weight_scales_the_other_bones() {
        let start = Skinning::Bdef2 { bones: [1, 2], weight: 0.5 };
        // Новая кость забирает половину, прежние делят вторую половину поровну.
        let with_third = set_weight(&start, 3, 0.5);
        assert_eq!(with_third, Skinning::Bdef4 { bones: [1, 2, 3, 1], weights: [0.25, 0.25, 0.5, 0.0] });
        // Вес существующей кости: вторая получает остаток.
        assert_eq!(set_weight(&start, 1, 0.8), Skinning::Bdef2 { bones: [1, 2], weight: 0.8 });
        // Полный вес — вершина целиком на кости.
        assert_eq!(set_weight(&with_third, 2, 1.0), Skinning::Bdef1 { bone: 2 });
        // Нулевой вес убирает кость.
        assert_eq!(set_weight(&start, 1, 0.0), Skinning::Bdef1 { bone: 2 });
        // Единственную кость убрать нельзя.
        assert_eq!(set_weight(&Skinning::Bdef1 { bone: 7 }, 7, 0.0), Skinning::Bdef1 { bone: 7 });
        assert_eq!(set_weight(&Skinning::Bdef1 { bone: 7 }, 8, 0.25), Skinning::Bdef2 { bones: [7, 8], weight: 0.75 });
    }

    #[test]
    fn adding_weight_is_relative_and_clamped() {
        let start = Skinning::Bdef2 { bones: [1, 2], weight: 0.5 };
        assert_eq!(add_weight(&start, 1, 0.25), Skinning::Bdef2 { bones: [1, 2], weight: 0.75 });
        assert_eq!(add_weight(&start, 1, -0.9), Skinning::Bdef1 { bone: 2 });
        assert_eq!(add_weight(&start, 2, 5.0), Skinning::Bdef1 { bone: 2 });
        assert!(close(weight_of(&add_weight(&start, 9, 0.2), 9), 0.2));
    }

    #[test]
    fn replacing_a_bone_merges_weights() {
        let four = Skinning::Bdef4 { bones: [1, 2, 3, 4], weights: [0.4, 0.3, 0.2, 0.1] };
        // Кость 3 переходит к кости 1: их веса складываются.
        let merged = replace_bone(&four, 3, 1);
        assert!(close(weight_of(&merged, 1), 0.6) && close(weight_of(&merged, 3), 0.0));
        assert!(close(total(&merged), 1.0));
        assert_eq!(replace_bone(&Skinning::Bdef2 { bones: [1, 2], weight: 0.5 }, 2, 1), Skinning::Bdef1 { bone: 1 });
        assert_eq!(replace_bone(&Skinning::Bdef1 { bone: 5 }, 5, 6), Skinning::Bdef1 { bone: 6 });
        // Замена кости, к которой вершина не привязана, ничего не меняет.
        assert_eq!(replace_bone(&Skinning::Bdef1 { bone: 5 }, 9, 6), Skinning::Bdef1 { bone: 5 });
    }

    #[test]
    fn normalising_repairs_sums_duplicates_and_extra_bones() {
        // Сумма не равна единице.
        let loose = Skinning::Bdef4 { bones: [1, 2, 3, 4], weights: [0.2, 0.2, 0.0, 0.0] };
        assert_eq!(normalize(&loose), Skinning::Bdef2 { bones: [1, 2], weight: 0.5 });
        // Одна кость записана дважды.
        let doubled = Skinning::Bdef4 { bones: [1, 1, 2, 2], weights: [0.25; 4] };
        assert_eq!(normalize(&doubled), Skinning::Bdef2 { bones: [1, 2], weight: 0.5 });
        // Нечисловые и отрицательные веса отбрасываются; без единого годного веса остаётся первая кость.
        let broken = Skinning::Bdef4 { bones: [3, 4, 5, 6], weights: [f32::NAN, -1.0, 0.0, f32::INFINITY] };
        assert_eq!(normalize(&broken), Skinning::Bdef1 { bone: 3 });
        // Больше четырёх костей не бывает: самые слабые отбрасываются.
        let five = rebuild(&Skinning::Bdef1 { bone: 0 }, &[(1, 0.4), (2, 0.05), (3, 0.3), (4, 0.2), (5, 0.05)]);
        let kept: Vec<i32> = influences(&five).iter().map(|(b, _)| *b).collect();
        assert_eq!(kept.len(), 4);
        assert!(kept.contains(&1) && kept.contains(&3) && kept.contains(&4));
        assert!(close(total(&five), 1.0));
    }

    #[test]
    fn special_bindings_survive_when_the_bone_count_allows() {
        let sdef = Skinning::Sdef { bones: [1, 2], weight: 0.5, c: [1.0; 3], r0: [2.0; 3], r1: [3.0; 3] };
        // Две кости — привязка остаётся сферической, её параметры на месте.
        assert_eq!(set_weight(&sdef, 1, 0.7), Skinning::Sdef { bones: [1, 2], weight: 0.7, c: [1.0; 3], r0: [2.0; 3], r1: [3.0; 3] });
        // Третья кость в сферическую привязку не помещается.
        assert!(matches!(set_weight(&sdef, 3, 0.2), Skinning::Bdef4 { .. }));
        let qdef = Skinning::Qdef { bones: [1, 2, 3, 4], weights: [0.25; 4] };
        assert!(matches!(set_weight(&qdef, 1, 0.4), Skinning::Qdef { .. }));
    }

    fn strip() -> Pmx {
        use mmd_format::pmx::{Bone, Vertex};
        // Полоса из трёх пар вершин: слева целиком на кости 0, справа — на кости 1.
        let mut pmx = Pmx::default();
        for name in ["左腕", "右腕", "頭"] {
            pmx.bones.push(Bone { name: name.into(), ..Bone::default() });
        }
        for (x, bone) in [(-2.0, 0), (0.0, 0), (2.0, 1)] {
            for y in [0.0, 1.0] {
                pmx.vertices.push(Vertex { position: [x, y, 0.0], skinning: Skinning::Bdef1 { bone }, ..Vertex::default() });
            }
        }
        pmx.faces = vec![0, 1, 2, 1, 3, 2, 2, 3, 4, 3, 5, 4];
        pmx
    }

    #[test]
    fn the_brush_adds_takes_away_and_blends() {
        let mut pmx = strip();
        // Середина кисти — полная сила, край — половина, вне кисти вершин нет.
        assert_eq!(paint(&mut pmx, 2, &[(0, 1.0), (1, 0.5), (99, 1.0)], Brush::Add, 0.4), 2);
        assert!((weight_of(&pmx.vertices[0].skinning, 2) - 0.4).abs() < 1e-6);
        assert!((weight_of(&pmx.vertices[1].skinning, 2) - 0.2).abs() < 1e-6);
        assert!((weight_of(&pmx.vertices[0].skinning, 0) - 0.6).abs() < 1e-6, "прежняя кость отдала вес");
        assert_eq!(pmx.vertices[2].skinning, Skinning::Bdef1 { bone: 0 }, "вершина вне кисти не тронута");

        paint(&mut pmx, 2, &[(0, 1.0)], Brush::Blend { target: 1.0 }, 0.5);
        assert!((weight_of(&pmx.vertices[0].skinning, 2) - 0.7).abs() < 1e-6, "полпути от 0.4 до 1");
        paint(&mut pmx, 2, &[(0, 1.0), (1, 1.0)], Brush::Subtract, 5.0);
        assert_eq!(pmx.vertices[0].skinning, Skinning::Bdef1 { bone: 0 }, "убавлять ниже нуля некуда");
        assert_eq!(pmx.vertices[1].skinning, Skinning::Bdef1 { bone: 0 });
        assert_eq!(paint(&mut pmx, 2, &[(0, 0.0)], Brush::Add, 1.0), 0, "нулевая сила ничего не меняет");
    }

    #[test]
    fn smoothing_blends_a_hard_border_and_keeps_seams_together() {
        let mut pmx = strip();
        // Шов: вторая вершина в той же точке, что и вершина 2, в гранях не участвует.
        let twin = pmx.vertices[2].clone();
        pmx.vertices.push(twin);
        let middle = [(2, 1.0), (3, 1.0), (6, 1.0)];
        assert_eq!(smooth(&mut pmx, &middle), 3);
        let on_right = |pmx: &Pmx, v: usize| weight_of(&pmx.vertices[v].skinning, 1);
        assert!(on_right(&pmx, 2) > 0.2 && on_right(&pmx, 2) < 0.8, "граница размыта: {}", on_right(&pmx, 2));
        assert_eq!(pmx.vertices[6].skinning, pmx.vertices[2].skinning, "вершины шва получили одинаковые веса");
        assert_eq!(pmx.vertices[0].skinning, Skinning::Bdef1 { bone: 0 }, "невыбранные вершины не тронуты");
        for vertex in &pmx.vertices {
            let total: f32 = influences(&vertex.skinning).iter().map(|(_, w)| w).sum();
            assert!((total - 1.0).abs() < 1e-5);
        }
        // Половинная сила сдвигает вполовину.
        let mut half = strip();
        smooth(&mut half, &[(2, 0.5)]);
        let mut full = strip();
        smooth(&mut full, &[(2, 1.0)]);
        assert!((on_right(&half, 2) * 2.0 - on_right(&full, 2)).abs() < 1e-5);
    }

    #[test]
    fn weights_cross_to_the_other_side_onto_paired_bones() {
        let mut pmx = strip();
        // Справа веса расписаны: правая рука и голова.
        pmx.vertices[4].skinning = Skinning::Bdef2 { bones: [1, 2], weight: 0.75 };
        let report = mirror(&mut pmx, &[0, 1, 2, 99], 0.01);
        // Вершина 0 взяла веса вершины 4 с парной костью; вершина 1 зеркальна вершине 5, которая целиком на правой руке.
        assert_eq!(pmx.vertices[0].skinning, Skinning::Bdef2 { bones: [0, 2], weight: 0.75 });
        assert_eq!(pmx.vertices[1].skinning, Skinning::Bdef1 { bone: 0 });
        assert_eq!(report, Mirrored { copied: 1, unmatched: 0 }, "вершина на плоскости не считается, вершина 1 не изменилась");
        // Пары нет: вершина остаётся как была.
        pmx.vertices[5].position = [2.5, 1.0, 0.0];
        assert_eq!(mirror(&mut pmx, &[1], 0.01), Mirrored { copied: 0, unmatched: 1 });
    }
}
