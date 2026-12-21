//! Правка привязки вершин к костям. Каждая функция возвращает привязку,
//! в которой веса неотрицательны и в сумме дают единицу, а костей не
//! больше четырёх — то есть годную для записи в PMX.

use mmd_format::pmx::Skinning;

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
}
