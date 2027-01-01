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

/// Номер текстуры с таким путём; новая дописывается в таблицу.
pub fn texture_number(pmx: &mut Pmx, path: &str) -> i32 {
    let path = path.trim();
    if path.is_empty() {
        return NONE;
    }
    let same = |t: &String| t.replace('/', "\\").to_lowercase() == path.replace('/', "\\").to_lowercase();
    let found = pmx.textures.iter().position(same).unwrap_or_else(|| {
        pmx.textures.push(path.to_owned());
        pmx.textures.len() - 1
    });
    found as i32
}

/// Номер общего toon по имени его файла.
pub fn shared_toon(path: &str) -> Option<u8> {
    let number = path.trim().to_lowercase().strip_prefix("toon")?.strip_suffix(".bmp")?.parse::<u8>().ok()?;
    (1..=10).contains(&number).then(|| number - 1)
}

/// Объединить материалы: грани всех переходят в первый, свойства остаются его.
/// С `lost` строки морфов и мягкие тела исчезнувших материалов, как в PMX Editor, теряют цель, а не переходят на первый.
/// Возвращает карту новых номеров; `None` — объединять нечего.
pub fn merge(pmx: &mut Pmx, indices: &[usize], lost: bool) -> Option<Remap> {
    let len = pmx.materials.len();
    let first = indices.iter().copied().filter(|i| *i < len).min()?;
    let mut leader: Vec<usize> = (0..len).collect();
    for &i in indices.iter().filter(|i| **i < len) {
        leader[i] = first;
    }
    batch::fold_materials(pmx, &leader, lost)
}

/// Удалить материалы вместе с морфами, которые от этого опустели. Возвращает, куда попали материалы и морфы.
pub fn remove_with_morphs(pmx: &mut Pmx, indices: &[usize]) -> (Remap, Remap) {
    let rows = |pmx: &Pmx| -> Vec<usize> {
        let count = |m: &Morph| match &m.offsets {
            MorphOffsets::Vertex(rows) => rows.len(),
            MorphOffsets::Uv { offsets, .. } => offsets.len(),
            MorphOffsets::Material(rows) => rows.len(),
            _ => 0,
        };
        pmx.morphs.iter().map(count).collect()
    };
    let before = rows(pmx);
    let (map, _) = remove(pmx, List::Materials, indices);
    let emptied: Vec<usize> = before.iter().zip(rows(pmx)).enumerate().filter(|(_, (a, b))| **a > 0 && *b == 0).map(|(i, _)| i).collect();
    (map, remove(pmx, List::Morphs, &emptied).0)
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
        let mut twins = Twins::new();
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
            twin_rows(&mut pmx.morphs, &twins);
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

/// Двойники вершин: старый номер — новый.
type Twins = std::collections::BTreeMap<u32, u32>;

/// Повторить строки морфов для двойников вершин.
fn twin_rows(morphs: &mut [Morph], twins: &Twins) {
    for morph in morphs {
        match &mut morph.offsets {
            MorphOffsets::Vertex(rows) => {
                let copies: Vec<_> = rows.iter().filter_map(|r| Some(VertexOffset { vertex: *twins.get(&r.vertex)?, ..*r })).collect();
                rows.extend(copies);
            }
            MorphOffsets::Uv { offsets, .. } => {
                let copies: Vec<_> = offsets.iter().filter_map(|r| Some(UvOffset { vertex: *twins.get(&r.vertex)?, ..*r })).collect();
                offsets.extend(copies);
            }
            _ => {}
        }
    }
}

/// Морф «имя+» из одних строк копий; `None`, если копий он не касается.
fn twin_morph(morph: &Morph, vertices: &Twins, materials: &Twins) -> Option<Morph> {
    let mut copy = morph.clone();
    let left = match &mut copy.offsets {
        MorphOffsets::Vertex(rows) => {
            rows.retain_mut(|r| vertices.get(&r.vertex).map(|new| r.vertex = *new).is_some());
            rows.len()
        }
        MorphOffsets::Uv { offsets, .. } => {
            offsets.retain_mut(|r| vertices.get(&r.vertex).map(|new| r.vertex = *new).is_some());
            offsets.len()
        }
        MorphOffsets::Material(rows) => {
            // Строка для всех материалов сразу (−1) ничьей копии не принадлежит.
            let new = |old: i32| materials.get(&u32::try_from(old).ok()?).copied();
            rows.retain_mut(|r| new(r.material).map(|new| r.material = new as i32).is_some());
            rows.len()
        }
        _ => 0,
    };
    copy.name.push('+');
    (left > 0).then_some(copy)
}

/// То же по правилам старого редактора: копии встают в конец списка, «+» получает только японское
/// имя, материалы без граней пропускаются, а общие вершины выбранных остаются общими и у копий.
/// Прежние морфы не меняются: строки копий собираются в новые, с «+» в имени.
pub fn duplicate_to_end(pmx: &mut Pmx, indices: &[usize], what: Copy) -> Vec<usize> {
    let ranges = material_ranges(pmx);
    let (first, mut end) = (ranges.len(), ranges.last().map_or(0, |r| r.end));
    let vertices = pmx.vertices.len();
    let (mut twins, mut copies) = (Twins::new(), Twins::new());
    for (index, range) in ranges.into_iter().enumerate().filter(|(i, r)| indices.contains(i) && !r.is_empty()) {
        let mut own = pmx.faces[range].to_vec();
        if what != Copy::Faces {
            for v in own.iter_mut().filter(|v| (**v as usize) < vertices) {
                *v = *twins.entry(*v).or_insert_with(|| {
                    pmx.vertices.push(pmx.vertices[*v as usize].clone());
                    pmx.vertices.len() as u32 - 1
                });
            }
        }
        let mut copy = pmx.materials[index].clone();
        copy.name.push('+');
        copy.index_count = own.len() as i32;
        copies.insert(index as u32, pmx.materials.len() as u32);
        pmx.materials.push(copy);
        let next = end + own.len();
        pmx.faces.splice(end..end, own);
        end = next;
    }
    if what == Copy::Everything {
        let new: Vec<Morph> = pmx.morphs.iter().filter_map(|m| twin_morph(m, &twins, &copies)).collect();
        pmx.morphs.extend(new);
    }
    (first..pmx.materials.len()).collect()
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
        let map = merge(&mut pmx, &[2, 0], false).unwrap();
        assert_eq!(pmx.materials.iter().map(|m| (m.name.as_str(), m.index_count)).collect::<Vec<_>>(), [("а", 6), ("б", 3)]);
        assert_eq!(pmx.faces, [0, 1, 2, 6, 7, 8, 3, 4, 5]);
        assert_eq!((map.of(1), tinted(&pmx)), (Some(1), 0));
        assert!(merge(&mut pmx, &[1], false).is_none());
    }

    #[test]
    fn the_old_editor_leaves_morphs_of_merged_materials_without_a_target() {
        let mut pmx = model();
        let MorphOffsets::Material(rows) = &mut pmx.morphs[1].offsets else { panic!() };
        for material in [0, 1, -1, 7] {
            rows.push(MaterialOffset { material, ..rows[0] });
        }
        pmx.soft_bodies = [1, 2].map(|material| SoftBody { material, ..Default::default() }).to_vec();
        let targets = |pmx: &Pmx| match &pmx.morphs[1].offsets {
            MorphOffsets::Material(rows) => rows.iter().map(|r| r.material).collect::<Vec<_>>(),
            _ => panic!(),
        };
        merge(&mut pmx, &[2, 0], true).unwrap();
        assert_eq!(targets(&pmx), [batch::LOST_MATERIAL, 0, 1, -1, batch::LOST_MATERIAL]);
        assert_eq!(pmx.soft_bodies.iter().map(|s| s.material).collect::<Vec<_>>(), [1, -1]);
        // Такая строка переживает запись в файл.
        pmx.soft_bodies.clear();
        let read = Pmx::from_bytes(&pmx.to_bytes().unwrap()).unwrap();
        assert_eq!(targets(&read), targets(&pmx));
    }

    #[test]
    fn morphs_left_empty_go_with_the_materials() {
        let mut pmx = model();
        let morph = |name: &str, offsets| Morph { name: name.into(), name_en: String::new(), panel: MorphPanel::Other, offsets };
        pmx.morphs.insert(0, morph("пустой", MorphOffsets::Vertex(Vec::new())));
        let both = [0, 4].map(|vertex| VertexOffset { vertex, offset: [1.0; 3] }).to_vec();
        pmx.morphs.push(morph("оба", MorphOffsets::Vertex(both)));
        let group = [1, 2, 3].map(|morph| GroupOffset { morph, ratio: 1.0 }).to_vec();
        pmx.morphs.push(morph("группа", MorphOffsets::Group(group)));
        let items = [1, 2, 3].map(FrameItem::Morph).to_vec();
        pmx.display_frames.push(DisplayFrame { name: "表情".into(), name_en: "Exp".into(), special: true, items });

        let (map, morphs) = remove_with_morphs(&mut pmx, &[1, 2]);
        assert_eq!((map.new_len(), pmx.materials.len(), pmx.vertices.len()), (1, 1, 3));
        // Пустой и раньше остаётся; уходят сдвиг второго материала и цвет третьего.
        assert_eq!(pmx.morphs.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(), ["пустой", "оба", "группа"]);
        assert_eq!((morphs.of(1), morphs.of(2), morphs.of(3)), (None, None, Some(1)));
        let MorphOffsets::Group(rows) = &pmx.morphs[2].offsets else { panic!() };
        assert_eq!(rows.iter().map(|r| r.morph).collect::<Vec<_>>(), [1]);
        assert_eq!(pmx.display_frames[0].items, [FrameItem::Morph(1)]);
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
    fn the_old_editor_puts_copies_at_the_end() {
        let mut pmx = model();
        pmx.materials[1].name_en = "b".into();
        pmx.materials.insert(1, Material { name: "пустой".into(), ..Default::default() });
        // Второй и третий материалы делят вершину.
        pmx.faces[6] = 4;
        assert_eq!(duplicate_to_end(&mut pmx, &[1, 2, 3], Copy::Everything), [4, 5]);
        assert_eq!(pmx.materials.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(), ["а", "пустой", "б", "в", "б+", "в+"]);
        assert_eq!(pmx.materials[4].name_en, "b");
        assert_eq!(pmx.faces, [0, 1, 2, 3, 4, 5, 4, 7, 8, 9, 10, 11, 10, 12, 13]);
        assert_eq!((pmx.vertices.len(), tinted(&pmx)), (14, 2));
        let rows = |n: usize| match &pmx.morphs[n].offsets {
            MorphOffsets::Vertex(rows) => rows.iter().map(|r| r.vertex as i32).collect::<Vec<_>>(),
            MorphOffsets::Material(rows) => rows.iter().map(|r| r.material).collect(),
            _ => panic!(),
        };
        // Прежние морфы не тронуты, строки копий лежат в новых.
        assert_eq!((rows(0), rows(1)), (vec![4], vec![2]));
        assert_eq!(pmx.morphs.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(), ["сдвиг", "цвет", "сдвиг+", "цвет+"]);
        assert_eq!((rows(2), rows(3)), (vec![10], vec![4]));

        // Морф материалов копируется, если касается выбранного, и без чужих строк.
        let mut pmx = model();
        let MorphOffsets::Material(tints) = &mut pmx.morphs[1].offsets else { panic!() };
        for material in [0, -1] {
            tints.push(MaterialOffset { material, ..tints[0] });
        }
        duplicate_to_end(&mut pmx, &[2], Copy::Vertices);
        assert_eq!(pmx.morphs.len(), 2, "просили только вершины");
        assert_eq!(duplicate_to_end(&mut pmx, &[2], Copy::Everything), [4]);
        assert_eq!((pmx.morphs.len(), pmx.morphs[2].name.as_str(), tinted(&pmx)), (3, "цвет+", 2));
        let MorphOffsets::Material(tints) = &pmx.morphs[2].offsets else { panic!() };
        assert_eq!(tints.iter().map(|t| t.material).collect::<Vec<_>>(), [4]);

        let mut pmx = model();
        assert_eq!(duplicate_to_end(&mut pmx, &[0], Copy::Faces), [3]);
        assert_eq!((pmx.vertices.len(), &pmx.faces[9..]), (9, &[0, 1, 2][..]));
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
