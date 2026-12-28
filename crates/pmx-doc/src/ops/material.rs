//! Операции меню материалов: объединить выбранные, дублировать вместе с гранями, перенести свойства.

use super::*;

/// Какие свойства материала переносить.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Name,
    NameEn,
    Diffuse,
    Specular,
    Ambient,
    Flags,
    Edge,
    Texture,
    Sphere,
    Toon,
    Memo,
}

impl Part {
    pub const ALL: [Part; 11] = [
        Part::Name,
        Part::NameEn,
        Part::Diffuse,
        Part::Specular,
        Part::Ambient,
        Part::Flags,
        Part::Edge,
        Part::Texture,
        Part::Sphere,
        Part::Toon,
        Part::Memo,
    ];
}

/// Перенести свойства `from` на материалы `to`. Грани остаются на месте.
/// Возвращает, сколько материалов изменилось.
pub fn paste(pmx: &mut Pmx, from: &Material, parts: &[Part], to: &[usize]) -> usize {
    // Текстуру, на которую ссылался образец, могли успеть удалить.
    let textures = pmx.textures.len();
    let alive = |i: i32| if usize::try_from(i).is_ok_and(|i| i < textures) { i } else { NONE };
    let mut changed = 0;
    for &index in to {
        let Some(m) = pmx.materials.get_mut(index) else { continue };
        let before = m.clone();
        for part in parts {
            match part {
                Part::Name => m.name.clone_from(&from.name),
                Part::NameEn => m.name_en.clone_from(&from.name_en),
                Part::Diffuse => m.diffuse = from.diffuse,
                Part::Specular => (m.specular, m.specular_power) = (from.specular, from.specular_power),
                Part::Ambient => m.ambient = from.ambient,
                Part::Flags => m.flags = from.flags,
                Part::Edge => (m.edge_color, m.edge_size) = (from.edge_color, from.edge_size),
                Part::Texture => m.texture = alive(from.texture),
                Part::Sphere => (m.sphere, m.sphere_mode) = (alive(from.sphere), from.sphere_mode),
                Part::Toon => {
                    m.toon = match from.toon {
                        Toon::Texture(i) => Toon::Texture(alive(i)),
                        shared => shared,
                    }
                }
                Part::Memo => m.memo.clone_from(&from.memo),
            }
        }
        changed += usize::from(*m != before);
    }
    changed
}

/// Объединить материалы: грани всех переходят в первый, свойства остаются его.
/// Возвращает карту новых номеров; `None` — объединять нечего.
pub fn merge(pmx: &mut Pmx, indices: &[usize]) -> Option<Remap> {
    let len = pmx.materials.len();
    let first = indices.iter().copied().filter(|i| *i < len).min()?;
    let mut leader: Vec<usize> = (0..len).collect();
    for &i in indices.iter().filter(|i| **i < len) {
        leader[i] = first;
    }
    batch::fold_materials(pmx, &leader)
}

/// Что копировать вместе с материалом.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Copy {
    /// Только грани: вершины у копии те же самые.
    Faces,
    /// Грани на своих вершинах.
    Vertices,
    /// Ещё и строки морфов этих вершин.
    Everything,
}

/// Дублировать материалы: копия встаёт сразу после своего образца. Возвращает номера копий.
pub fn duplicate(pmx: &mut Pmx, indices: &[usize], what: Copy) -> Vec<usize> {
    let ranges = material_ranges(pmx);
    let owned_end = ranges.last().map_or(0, |r| r.end);
    let mut faces = Vec::with_capacity(pmx.faces.len());
    let mut materials = Vec::with_capacity(pmx.materials.len() + indices.len());
    let mut created = Vec::new();
    for (index, range) in ranges.iter().enumerate() {
        let own = &pmx.faces[range.clone()];
        faces.extend_from_slice(own);
        materials.push(pmx.materials[index].clone());
        if !indices.contains(&index) {
            continue;
        }
        let mut twins: std::collections::BTreeMap<u32, u32> = Default::default();
        if what != Copy::Faces {
            for &v in own.iter().filter(|v| (**v as usize) < pmx.vertices.len()) {
                let next = (pmx.vertices.len() + twins.len()) as u32;
                twins.entry(v).or_insert(next);
            }
            // Новые вершины встают в том порядке, в каком им раздали номера.
            let mut order: Vec<(u32, u32)> = twins.iter().map(|(old, new)| (*new, *old)).collect();
            order.sort_unstable();
            for (_, old) in order {
                pmx.vertices.push(pmx.vertices[old as usize].clone());
            }
        }
        faces.extend(own.iter().map(|v| twins.get(v).copied().unwrap_or(*v)));
        if what == Copy::Everything {
            for morph in &mut pmx.morphs {
                match &mut morph.offsets {
                    MorphOffsets::Vertex(rows) => {
                        let copies: Vec<_> =
                            rows.iter().filter_map(|r| Some(VertexOffset { vertex: *twins.get(&r.vertex)?, ..*r })).collect();
                        rows.extend(copies);
                    }
                    MorphOffsets::Uv { offsets, .. } => {
                        let copies: Vec<_> =
                            offsets.iter().filter_map(|r| Some(UvOffset { vertex: *twins.get(&r.vertex)?, ..*r })).collect();
                        offsets.extend(copies);
                    }
                    _ => {}
                }
            }
        }
        let mut copy = pmx.materials[index].clone();
        copy.name.push('+');
        if !copy.name_en.is_empty() {
            copy.name_en.push('+');
        }
        copy.index_count = own.len() as i32;
        created.push(materials.len());
        materials.push(copy);
    }
    faces.extend_from_slice(&pmx.faces[owned_end..]);
    for (len, &at) in (pmx.materials.len()..).zip(&created) {
        retarget_materials(pmx, &Remap::insertion(len, at));
    }
    pmx.faces = faces;
    pmx.materials = materials;
    created
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Три материала по одной грани; морф двигает вершину второго и красит третий.
    fn model() -> Pmx {
        let material = |name: &str| Material { name: name.into(), index_count: 3, ..Default::default() };
        let mut tint = crate::morphs::neutral_material(MaterialOp::Add);
        tint.material = 2;
        let morph = |name: &str, offsets| Morph { name: name.into(), name_en: String::new(), panel: MorphPanel::Other, offsets };
        Pmx {
            vertices: vec![Vertex::default(); 9],
            faces: (0..9).collect(),
            materials: vec![material("а"), material("б"), material("в")],
            morphs: vec![
                morph("сдвиг", MorphOffsets::Vertex(vec![VertexOffset { vertex: 4, offset: [1.0; 3] }])),
                morph("цвет", MorphOffsets::Material(vec![tint])),
            ],
            ..Default::default()
        }
    }

    fn tinted(pmx: &Pmx) -> i32 {
        let MorphOffsets::Material(rows) = &pmx.morphs[1].offsets else { panic!() };
        rows[0].material
    }

    #[test]
    fn merging_keeps_the_first_material() {
        let mut pmx = model();
        let map = merge(&mut pmx, &[2, 0]).unwrap();
        assert_eq!(pmx.materials.iter().map(|m| (m.name.as_str(), m.index_count)).collect::<Vec<_>>(), [("а", 6), ("б", 3)]);
        assert_eq!(pmx.faces, [0, 1, 2, 6, 7, 8, 3, 4, 5]);
        assert_eq!((map.of(1), tinted(&pmx)), (Some(1), 0));
        assert!(merge(&mut pmx, &[1]).is_none());
    }

    #[test]
    fn a_copy_takes_as_much_as_was_asked() {
        let mut pmx = model();
        assert_eq!(duplicate(&mut pmx, &[1], Copy::Faces), [2]);
        assert_eq!((pmx.vertices.len(), &pmx.faces[6..9], tinted(&pmx)), (9, &[3, 4, 5][..], 3));

        let mut pmx = model();
        duplicate(&mut pmx, &[0, 1], Copy::Everything);
        assert_eq!(pmx.materials.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(), ["а", "а+", "б", "б+", "в"]);
        assert_eq!(pmx.faces, [0, 1, 2, 9, 10, 11, 3, 4, 5, 12, 13, 14, 6, 7, 8]);
        let MorphOffsets::Vertex(rows) = &pmx.morphs[0].offsets else { panic!() };
        assert_eq!(rows.iter().map(|r| r.vertex).collect::<Vec<_>>(), [4, 13]);
    }

    #[test]
    fn only_the_asked_properties_are_pasted() {
        let mut pmx = model();
        let sample = Material { name: "я".into(), diffuse: [0.5; 4], texture: 7, ..Default::default() };
        assert_eq!(paste(&mut pmx, &sample, &[Part::Diffuse, Part::Texture], &[0, 2]), 2);
        let m = &pmx.materials[2];
        assert_eq!((m.name.as_str(), m.diffuse, m.texture, m.index_count), ("в", [0.5; 4], -1, 3));
    }
}
