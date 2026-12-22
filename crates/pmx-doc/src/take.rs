//! Взять часть вершин из другой копии модели: развёртку, положения, нормали.
//! Нужно, когда сетку правили в другой программе, а остальное — здесь.

use mmd_format::pmx::Pmx;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Take {
    pub uv: bool,
    pub additional_uv: bool,
    pub positions: bool,
    pub normals: bool,
    pub weights: bool,
}

/// Переписать выбранное из `other`. Вершины сопоставляются по номерам, поэтому
/// их число должно совпадать. Возвращает, сколько вершин изменилось.
pub fn take(pmx: &mut Pmx, other: &Pmx, what: Take) -> Result<usize, String> {
    if pmx.vertices.len() != other.vertices.len() {
        return Err(format!("вершин в моделях разное число: {} и {}", pmx.vertices.len(), other.vertices.len()));
    }
    // Кости у моделей могут стоять в разном порядке: привязка переносится по именам.
    let place = |name: &str| pmx.bones.iter().position(|b| b.name == name).map(|i| i as i32);
    let bones: Vec<Option<i32>> = other.bones.iter().map(|b| place(&b.name)).collect();
    let mut changed = 0;
    for (own, theirs) in pmx.vertices.iter_mut().zip(&other.vertices) {
        let before = own.clone();
        if what.uv {
            own.uv = theirs.uv;
        }
        if what.additional_uv {
            own.additional_uv = theirs.additional_uv;
        }
        if what.positions {
            own.position = theirs.position;
        }
        if what.normals {
            own.normal = theirs.normal;
        }
        if what.weights {
            let list = crate::weights::influences(&theirs.skinning);
            let known: Option<Vec<(i32, f32)>> =
                list.iter().map(|(b, w)| Some((usize::try_from(*b).ok().and_then(|b| *bones.get(b)?)?, *w))).collect();
            // Вершина, чьей кости здесь нет, остаётся со своей привязкой.
            if let Some(known) = known {
                own.skinning = crate::weights::rebuild(&theirs.skinning, &known);
            }
        }
        changed += usize::from(*own != before);
    }
    Ok(changed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use mmd_format::pmx::{Bone, Skinning, Vertex};

    #[test]
    fn only_the_asked_parts_are_taken_and_bones_are_matched_by_name() {
        let model = |names: [&str; 2], x: f32| {
            let mut p = Pmx::default();
            p.bones.extend(names.map(|n| Bone { name: n.into(), ..Bone::default() }));
            p.vertices.push(Vertex { position: [x; 3], uv: [x; 2], skinning: Skinning::Bdef1 { bone: 1 }, ..Vertex::default() });
            p
        };
        let (mut own, other) = (model(["а", "б"], 0.0), model(["б", "а"], 1.0));
        assert_eq!(take(&mut own, &other, Take { uv: true, weights: true, ..Take::default() }), Ok(1));
        assert_eq!((own.vertices[0].uv, own.vertices[0].position), ([1.0; 2], [0.0; 3]));
        assert_eq!(own.vertices[0].skinning, Skinning::Bdef1 { bone: 0 });
        assert_eq!(take(&mut own, &other, Take { uv: true, ..Take::default() }), Ok(0));
        assert!(take(&mut own, &Pmx::default(), Take::default()).is_err());
    }
}
