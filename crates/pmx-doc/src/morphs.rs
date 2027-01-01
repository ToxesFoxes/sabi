//! Правка состава морфа: смена вида, добавление и удаление строк, чистка.

use std::collections::HashSet;

pub mod combine;
pub mod shape;
pub mod sprites;

use mmd_format::pmx::{BoneOffset, GroupOffset, ImpulseOffset, MaterialOffset, MaterialOp, MorphOffsets, Pmx, UvOffset, VertexOffset};

/// Пустой состав вида с таким кодом из файла PMX. `None` — такого вида нет.
pub fn empty(kind: u8) -> Option<MorphOffsets> {
    Some(match kind {
        0 => MorphOffsets::Group(Vec::new()),
        1 => MorphOffsets::Vertex(Vec::new()),
        2 => MorphOffsets::Bone(Vec::new()),
        3..=7 => MorphOffsets::Uv { channel: kind - 3, offsets: Vec::new() },
        8 => MorphOffsets::Material(Vec::new()),
        9 => MorphOffsets::Flip(Vec::new()),
        10 => MorphOffsets::Impulse(Vec::new()),
        _ => return None,
    })
}

/// Сменить вид морфа. Пустой морф становится любым; непустой — только тем, в
/// котором его строки значат то же самое: групповой и флип хранят одно и то же,
/// UV-морфы различаются лишь каналом. Иначе строки пропали бы, и вид не меняется.
pub fn set_kind(pmx: &mut Pmx, morph: usize, kind: u8) -> bool {
    let (Some(target), Some(morph)) = (empty(kind), pmx.morphs.get_mut(morph)) else { return false };
    let current = std::mem::replace(&mut morph.offsets, MorphOffsets::Vertex(Vec::new()));
    let (converted, done) = match (current, target) {
        (MorphOffsets::Group(rows) | MorphOffsets::Flip(rows), MorphOffsets::Group(_)) => (MorphOffsets::Group(rows), true),
        (MorphOffsets::Group(rows) | MorphOffsets::Flip(rows), MorphOffsets::Flip(_)) => (MorphOffsets::Flip(rows), true),
        (MorphOffsets::Uv { offsets, .. }, MorphOffsets::Uv { channel, .. }) => (MorphOffsets::Uv { channel, offsets }, true),
        (current, target) if current.is_empty() => (target, true),
        (current, _) => (current, false),
    };
    morph.offsets = converted;
    done
}

/// То же, но строки вершин и UV превращаются друг в друга, как в PMX Editor: номера вершин остаются,
/// а смещение переходит из трёх чисел в четыре и обратно.
pub fn convert_kind(pmx: &mut Pmx, morph: usize, kind: u8) -> bool {
    let Some(offsets) = pmx.morphs.get_mut(morph).map(|m| &mut m.offsets) else { return false };
    match (&*offsets, empty(kind)) {
        (MorphOffsets::Vertex(rows), Some(MorphOffsets::Uv { channel, .. })) => {
            let wide = |o: &VertexOffset| UvOffset { vertex: o.vertex, offset: [o.offset[0], o.offset[1], o.offset[2], 0.0] };
            *offsets = MorphOffsets::Uv { channel, offsets: rows.iter().map(wide).collect() };
            true
        }
        (MorphOffsets::Uv { offsets: rows, .. }, Some(MorphOffsets::Vertex(_))) => {
            let narrow = |o: &UvOffset| VertexOffset { vertex: o.vertex, offset: [o.offset[0], o.offset[1], o.offset[2]] };
            *offsets = MorphOffsets::Vertex(rows.iter().map(narrow).collect());
            true
        }
        _ => set_kind(pmx, morph, kind),
    }
}

/// Добавить в морф пустую строку его вида; возвращает её номер. Строка ничего
/// не меняет, пока её не заполнят: ссылки пусты, смещения нулевые, множители
/// материального морфа равны единице.
pub fn add_row(pmx: &mut Pmx, morph: usize) -> Option<usize> {
    let offsets = &mut pmx.morphs.get_mut(morph)?.offsets;
    match offsets {
        MorphOffsets::Group(rows) | MorphOffsets::Flip(rows) => rows.push(GroupOffset { morph: -1, ratio: 1.0 }),
        MorphOffsets::Vertex(rows) => rows.push(VertexOffset { vertex: 0, offset: [0.0; 3] }),
        MorphOffsets::Bone(rows) => rows.push(BoneOffset { bone: -1, translation: [0.0; 3], rotation: [0.0, 0.0, 0.0, 1.0] }),
        MorphOffsets::Uv { offsets, .. } => offsets.push(UvOffset { vertex: 0, offset: [0.0; 4] }),
        MorphOffsets::Material(rows) => rows.push(neutral_material(MaterialOp::Multiply)),
        MorphOffsets::Impulse(rows) => rows.push(ImpulseOffset { rigid_body: -1, local: false, velocity: [0.0; 3], torque: [0.0; 3] }),
    }
    Some(offsets.len() - 1)
}

/// Строка материального морфа, которая ничего не меняет: единицы для
/// умножения, нули для сложения. Действует на все материалы.
pub fn neutral_material(op: MaterialOp) -> MaterialOffset {
    let v = if op == MaterialOp::Add { 0.0 } else { 1.0 };
    MaterialOffset {
        material: -1,
        op,
        diffuse: [v; 4],
        specular: [v; 3],
        specular_power: v,
        ambient: [v; 3],
        edge_color: [v; 4],
        edge_size: v,
        texture: [v; 4],
        sphere: [v; 4],
        toon: [v; 4],
    }
}

/// Убрать строку морфа. `false`, если такой строки нет.
pub fn remove_row(pmx: &mut Pmx, morph: usize, row: usize) -> bool {
    let Some(morph) = pmx.morphs.get_mut(morph) else { return false };
    if row >= morph.offsets.len() {
        return false;
    }
    match &mut morph.offsets {
        MorphOffsets::Group(rows) | MorphOffsets::Flip(rows) => drop(rows.remove(row)),
        MorphOffsets::Vertex(rows) => drop(rows.remove(row)),
        MorphOffsets::Bone(rows) => drop(rows.remove(row)),
        MorphOffsets::Uv { offsets, .. } => drop(offsets.remove(row)),
        MorphOffsets::Material(rows) => drop(rows.remove(row)),
        MorphOffsets::Impulse(rows) => drop(rows.remove(row)),
    }
    true
}

/// Убрать все строки, оставив вид морфа. Возвращает, сколько их было.
pub fn clear(pmx: &mut Pmx, morph: usize) -> usize {
    let Some(morph) = pmx.morphs.get_mut(morph) else { return 0 };
    let count = morph.offsets.len();
    if let Some(blank) = empty(morph.offsets.kind_byte()) {
        morph.offsets = blank;
    }
    count
}

/// Вершины, которые затрагивает вершинный или UV-морф, по возрастанию и без повторов.
pub fn vertices(pmx: &Pmx, morph: usize) -> Vec<usize> {
    let mut found: Vec<usize> = match pmx.morphs.get(morph).map(|m| &m.offsets) {
        Some(MorphOffsets::Vertex(rows)) => rows.iter().map(|r| r.vertex as usize).collect(),
        Some(MorphOffsets::Uv { offsets, .. }) => offsets.iter().map(|r| r.vertex as usize).collect(),
        _ => Vec::new(),
    };
    found.sort_unstable();
    found.dedup();
    found
}

/// Убрать из вершинного или UV-морфа строки этих вершин. Возвращает число убранных строк.
pub fn remove_vertices(pmx: &mut Pmx, morph: usize, vertices: &[usize]) -> usize {
    let listed: HashSet<usize> = vertices.iter().copied().collect();
    retain(pmx, morph, |vertex, _| !listed.contains(&vertex))
}

/// Убрать строки, которые ничего не сдвигают: с нулевым смещением.
pub fn remove_zero(pmx: &mut Pmx, morph: usize) -> usize {
    retain(pmx, morph, |_, offset| offset.iter().any(|v| *v != 0.0))
}

/// Добавить в вершинный или UV-морф строки с нулевым смещением для вершин,
/// которых в нём ещё нет. Возвращает число добавленных строк.
pub fn add_vertices(pmx: &mut Pmx, morph: usize, vertices: &[usize]) -> usize {
    let count = pmx.vertices.len();
    let present: HashSet<usize> = self::vertices(pmx, morph).into_iter().collect();
    let mut wanted: Vec<u32> =
        vertices.iter().filter(|v| **v < count && !present.contains(v)).filter_map(|v| u32::try_from(*v).ok()).collect();
    wanted.sort_unstable();
    wanted.dedup();
    match pmx.morphs.get_mut(morph).map(|m| &mut m.offsets) {
        Some(MorphOffsets::Vertex(rows)) => rows.extend(wanted.iter().map(|&vertex| VertexOffset { vertex, offset: [0.0; 3] })),
        Some(MorphOffsets::Uv { offsets, .. }) => offsets.extend(wanted.iter().map(|&vertex| UvOffset { vertex, offset: [0.0; 4] })),
        _ => return 0,
    }
    wanted.len()
}

/// Оставить в вершинном или UV-морфе строки, для которых `keep` истинно.
fn retain(pmx: &mut Pmx, morph: usize, keep: impl Fn(usize, &[f32]) -> bool) -> usize {
    let Some(morph) = pmx.morphs.get_mut(morph) else { return 0 };
    let before = morph.offsets.len();
    match &mut morph.offsets {
        MorphOffsets::Vertex(rows) => rows.retain(|r| keep(r.vertex as usize, &r.offset)),
        MorphOffsets::Uv { offsets, .. } => offsets.retain(|r| keep(r.vertex as usize, &r.offset)),
        _ => {}
    }
    before - morph.offsets.len()
}

#[cfg(test)]
mod tests {
    use mmd_format::pmx::{Morph, MorphPanel, Vertex};

    use super::*;

    fn model(offsets: MorphOffsets) -> Pmx {
        let mut pmx = Pmx { vertices: vec![Vertex::default(); 5], ..Pmx::default() };
        pmx.morphs.push(Morph { name: "м".into(), name_en: String::new(), panel: MorphPanel::Other, offsets });
        pmx
    }

    #[test]
    fn the_kind_changes_only_when_no_rows_would_be_lost() {
        let mut pmx = model(MorphOffsets::Vertex(Vec::new()));
        for kind in 0..=10 {
            assert!(set_kind(&mut pmx, 0, kind), "пустой морф становится любым");
            assert_eq!(pmx.morphs[0].offsets.kind_byte(), kind);
        }
        assert!(!set_kind(&mut pmx, 0, 11) && !set_kind(&mut pmx, 3, 1));

        // Групповой и флип хранят одно и то же.
        let rows = vec![GroupOffset { morph: 0, ratio: 0.5 }];
        let mut pmx = model(MorphOffsets::Group(rows.clone()));
        assert!(set_kind(&mut pmx, 0, 9));
        assert_eq!(pmx.morphs[0].offsets, MorphOffsets::Flip(rows.clone()));
        assert!(!set_kind(&mut pmx, 0, 1), "в вершинный строки флипа не перевести");
        assert_eq!(pmx.morphs[0].offsets, MorphOffsets::Flip(rows), "при отказе морф не тронут");

        // UV-морф переезжает на другой канал.
        let uv = vec![UvOffset { vertex: 2, offset: [0.1, 0.2, 0.0, 0.0] }];
        let mut pmx = model(MorphOffsets::Uv { channel: 0, offsets: uv.clone() });
        assert!(set_kind(&mut pmx, 0, 5));
        assert_eq!(pmx.morphs[0].offsets, MorphOffsets::Uv { channel: 2, offsets: uv });
    }

    #[test]
    fn vertex_and_uv_rows_turn_into_each_other() {
        let mut pmx = model(MorphOffsets::Vertex(vec![VertexOffset { vertex: 3, offset: [1.0, 2.0, 3.0] }]));
        assert!(!set_kind(&mut pmx, 0, 3) && convert_kind(&mut pmx, 0, 4));
        let MorphOffsets::Uv { channel: 1, offsets } = &mut pmx.morphs[0].offsets else { panic!("не UV1") };
        assert_eq!(*offsets, [UvOffset { vertex: 3, offset: [1.0, 2.0, 3.0, 0.0] }]);
        offsets[0].offset[3] = 9.0;
        assert!(convert_kind(&mut pmx, 0, 1));
        assert_eq!(pmx.morphs[0].offsets, MorphOffsets::Vertex(vec![VertexOffset { vertex: 3, offset: [1.0, 2.0, 3.0] }]));
        assert!(!convert_kind(&mut pmx, 0, 2) && !convert_kind(&mut pmx, 9, 1));
    }

    #[test]
    fn rows_are_added_blank_and_removed_by_number() {
        for kind in 0..=10 {
            let mut pmx = model(empty(kind).unwrap());
            assert_eq!(add_row(&mut pmx, 0), Some(0));
            assert_eq!(add_row(&mut pmx, 0), Some(1));
            assert_eq!(pmx.morphs[0].offsets.kind_byte(), kind);
            assert!(remove_row(&mut pmx, 0, 0) && !remove_row(&mut pmx, 0, 1));
            assert_eq!(clear(&mut pmx, 0), 1);
            assert_eq!(pmx.morphs[0].offsets, empty(kind).unwrap());
        }
        // Новая строка материального морфа ничего не меняет ни при умножении, ни при сложении.
        assert_eq!(neutral_material(MaterialOp::Multiply).diffuse, [1.0; 4]);
        assert_eq!(neutral_material(MaterialOp::Add).edge_size, 0.0);
    }

    #[test]
    fn vertex_rows_are_listed_added_and_cleaned() {
        let row = |vertex, y| VertexOffset { vertex, offset: [0.0, y, 0.0] };
        let mut pmx = model(MorphOffsets::Vertex(vec![row(3, 1.0), row(1, 0.0), row(3, 2.0)]));
        assert_eq!(vertices(&pmx, 0), vec![1, 3]);
        // Добавляются только существующие вершины, которых в морфе ещё нет.
        assert_eq!(add_vertices(&mut pmx, 0, &[4, 1, 4, 0, 99]), 2);
        assert_eq!(vertices(&pmx, 0), vec![0, 1, 3, 4]);
        assert_eq!(remove_zero(&mut pmx, 0), 3);
        assert_eq!(pmx.morphs[0].offsets, MorphOffsets::Vertex(vec![row(3, 1.0), row(3, 2.0)]));
        assert_eq!(remove_vertices(&mut pmx, 0, &[3]), 2);
        assert!(pmx.morphs[0].offsets.is_empty());

        let mut pmx = model(MorphOffsets::Bone(Vec::new()));
        assert_eq!(add_vertices(&mut pmx, 0, &[1]), 0, "в костный морф вершины не добавляются");
    }
}
