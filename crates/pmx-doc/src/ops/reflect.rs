//! Зеркальные действия 3D-окна PMX Editor: модель целиком, копия выбранного,
//! места парных костей. Пары здесь только по имени: «左» и «右» — первый или
//! последний знак.

use std::collections::HashMap;

use glam::Vec3;
use mmd_format::pmx::*;

use super::{material_ranges, mesh};
use crate::pairs::{Lists, other_body};

fn flip([x, y, z]: [f32; 3]) -> [f32; 3] {
    // Не «-x»: у точки на самой плоскости должен остаться обычный ноль.
    [0.0 - x, y, z]
}

/// Поворот в зеркале: вокруг X тот же, вокруг Y и Z — обратный.
fn turn([x, y, z]: [f32; 3]) -> [f32; 3] {
    [x, 0.0 - y, 0.0 - z]
}

/// Пределы по этим осям меняются местами и знаком.
fn flip_range(lower: &mut [f32; 3], upper: &mut [f32; 3], axes: &[usize]) {
    for &k in axes {
        (lower[k], upper[k]) = (0.0 - upper[k], 0.0 - lower[k]);
    }
}

fn flip_links(ik: &mut Ik) {
    for limit in ik.links.iter_mut().filter_map(|l| l.limit.as_mut()) {
        flip_range(&mut limit.lower, &mut limit.upper, &[1, 2]);
    }
}

fn flip_body(body: &mut RigidBody) {
    (body.position, body.rotation) = (flip(body.position), turn(body.rotation));
}

fn flip_joint(joint: &mut Joint) {
    (joint.position, joint.rotation) = (flip(joint.position), turn(joint.rotation));
    flip_range(&mut joint.linear_lower, &mut joint.linear_upper, &[0]);
    flip_range(&mut joint.angular_lower, &mut joint.angular_upper, &[1, 2]);
}

/// Имя с другой стороны; если сторона не названа — прежнее.
fn same_or_other(name: &str) -> String {
    other_body(name).unwrap_or_else(|| name.to_owned())
}

/// Имя зеркальной копии; если сторона не названа — с приставкой «M-».
fn copy_name(name: &str) -> String {
    other_body(name).unwrap_or_else(|| format!("M-{name}"))
}

/// Отразить всю модель: форму, скелет, морфы, физику — и поменять местами
/// «左» и «右» в именах. Точки SDEF и английские имена остаются как были.
pub fn mirror_model(pmx: &mut Pmx) {
    for vertex in &mut pmx.vertices {
        (vertex.position, vertex.normal) = (flip(vertex.position), flip(vertex.normal));
    }
    pmx.faces.as_chunks_mut::<3>().0.iter_mut().for_each(|face| face.swap(1, 2));
    for bone in &mut pmx.bones {
        (bone.position, bone.tail_offset) = (flip(bone.position), flip(bone.tail_offset));
        bone.name = same_or_other(&bone.name);
        flip_links(&mut bone.ik);
    }
    for morph in &mut pmx.morphs {
        match &mut morph.offsets {
            MorphOffsets::Vertex(rows) => rows.iter_mut().for_each(|r| r.offset = flip(r.offset)),
            MorphOffsets::Bone(rows) => rows.iter_mut().for_each(|r| r.translation = flip(r.translation)),
            MorphOffsets::Impulse(rows) => rows.iter_mut().for_each(|r| r.velocity = flip(r.velocity)),
            _ => {}
        }
    }
    for body in &mut pmx.rigid_bodies {
        flip_body(body);
        body.name = same_or_other(&body.name);
    }
    for joint in &mut pmx.joints {
        flip_joint(joint);
        joint.name = same_or_other(&joint.name);
    }
}

/// Первый объект с именем другой стороны; у имени без стороны это он сам или его тёзка.
fn named_pairs<'a>(names: impl Iterator<Item = &'a str> + Clone) -> Vec<Option<usize>> {
    let mut first: HashMap<&str, usize> = HashMap::new();
    names.clone().enumerate().for_each(|(i, name)| {
        first.entry(name).or_insert(i);
    });
    names.map(|name| first.get(same_or_other(name).as_str()).copied()).collect()
}

fn bone_pairs(pmx: &Pmx) -> Vec<Option<usize>> {
    named_pairs(pmx.bones.iter().map(|b| b.name.as_str()))
}

/// Поставить парные кости зеркально выбранным. Кость, чьё имя стороны не
/// называет, — пара самой себе и переходит на другую сторону. Возвращает пары.
pub fn mirror_positions(pmx: &mut Pmx, bones: &[usize]) -> Vec<usize> {
    let pairs = bone_pairs(pmx);
    let mut moved = Vec::new();
    for &bone in bones {
        let Some(pair) = pairs.get(bone).copied().flatten() else { continue };
        pmx.bones[pair].position = flip(pmx.bones[bone].position);
        if !moved.contains(&pair) {
            moved.push(pair);
        }
    }
    moved
}

/// Старый номер — новый номер.
type Table = HashMap<i32, i32>;

fn moved(table: &Table, index: i32) -> i32 {
    table.get(&index).copied().unwrap_or(index)
}

/// Копии костей в конце списка. Хвост и наследование вне выбранного у копии
/// пропадают, а родитель остаётся.
fn copy_bones(pmx: &mut Pmx, bones: &[usize]) -> Table {
    let first = pmx.bones.len();
    let table: Table = bones.iter().enumerate().map(|(n, b)| (*b as i32, (first + n) as i32)).collect();
    let inside = |index: i32| table.get(&index).copied().unwrap_or(NONE);
    for &bone in bones {
        let mut copy = pmx.bones[bone].clone();
        copy.name = copy_name(&copy.name);
        (copy.position, copy.tail_offset) = (flip(copy.position), flip(copy.tail_offset));
        (copy.parent, copy.tail_bone, copy.inherit_parent) =
            (moved(&table, copy.parent), inside(copy.tail_bone), inside(copy.inherit_parent));
        copy.ik.target = moved(&table, copy.ik.target);
        copy.ik.links.iter_mut().for_each(|l| l.bone = moved(&table, l.bone));
        flip_links(&mut copy.ik);
        pmx.bones.push(copy);
    }
    // Кто наследует выбранной кости, передаёт это своей паре — уже от копии.
    let pairs = bone_pairs(pmx);
    let inherits = BoneFlags::INHERIT_LOCAL | BoneFlags::INHERIT_ROTATION | BoneFlags::INHERIT_TRANSLATION;
    for (bone, pair) in pairs.into_iter().enumerate() {
        let source = &pmx.bones[bone];
        let (flags, Some(&parent), Some(pair)) = (source.flags, table.get(&source.inherit_parent), pair) else { continue };
        let own = &mut pmx.bones[pair];
        own.flags.set(inherits, false);
        own.flags |= flags & inherits;
        own.inherit_parent = parent;
    }
    table
}

/// Привязка зеркальной копии вершины, стоящей в `position`.
fn copy_skinning(pmx: &Pmx, skinning: Skinning, position: [f32; 3], table: &Table) -> Skinning {
    let other = |bone: i32| moved(table, bone);
    match skinning {
        Skinning::Bdef1 { bone } => Skinning::Bdef1 { bone: other(bone) },
        Skinning::Bdef2 { bones, weight } => Skinning::Bdef2 { bones: bones.map(other), weight },
        Skinning::Bdef4 { bones, weights } => Skinning::Bdef4 { bones: bones.map(other), weights },
        Skinning::Qdef { bones, weights } => Skinning::Qdef { bones: bones.map(other), weights },
        Skinning::Sdef { bones, weight, r0, r1, .. } => {
            let bones = bones.map(other);
            Skinning::Sdef { bones, weight, c: on_axis(pmx, bones, position), r0: flip(r0), r1: flip(r1) }
        }
    }
}

/// Точка на оси между двумя костями, ближайшая к `point`.
fn on_axis(pmx: &Pmx, bones: [i32; 2], point: [f32; 3]) -> [f32; 3] {
    let place = |bone: i32| usize::try_from(bone).ok().and_then(|b| pmx.bones.get(b)).map(|b| Vec3::from(b.position));
    let (Some(from), Some(to)) = (place(bones[0]), place(bones[1])) else { return point };
    match (to - from).try_normalize() {
        Some(axis) => (from + axis * axis.dot(Vec3::from(point) - from)).into(),
        None => point,
    }
}

/// Копии вершин вместе с их строками в морфах.
fn copy_vertices(pmx: &mut Pmx, vertices: &[usize], bones: &Table) -> HashMap<u32, u32> {
    let first = pmx.vertices.len();
    let table: HashMap<u32, u32> = vertices.iter().enumerate().map(|(n, v)| (*v as u32, (first + n) as u32)).collect();
    for &v in vertices {
        let mut copy = pmx.vertices[v].clone();
        (copy.position, copy.normal) = (flip(copy.position), flip(copy.normal));
        copy.skinning = copy_skinning(pmx, copy.skinning, copy.position, bones);
        pmx.vertices.push(copy);
    }
    for morph in &mut pmx.morphs {
        match &mut morph.offsets {
            MorphOffsets::Vertex(rows) => {
                let more = rows.iter().filter_map(|r| Some(VertexOffset { vertex: *table.get(&r.vertex)?, offset: flip(r.offset) }));
                let more: Vec<_> = more.collect();
                rows.extend(more);
            }
            MorphOffsets::Uv { offsets, .. } => {
                let more: Vec<_> = offsets.iter().filter_map(|r| Some(UvOffset { vertex: *table.get(&r.vertex)?, ..*r })).collect();
                offsets.extend(more);
            }
            _ => {}
        }
    }
    table
}

/// Копии граней в конце своих материалов. Вершины, у которых копии нет, — прежние.
/// Возвращает, под какими номерами остались сами `faces`.
fn copy_faces(pmx: &mut Pmx, faces: &[usize], vertices: &HashMap<u32, u32>) -> Vec<usize> {
    let all = mesh::triangles(pmx);
    let mut copies: Vec<Vec<u32>> = vec![Vec::new(); pmx.materials.len()];
    for triangle in faces.iter().filter_map(|n| all.get(*n)) {
        let Some(material) = triangle.material else { continue };
        let corners = [0, 2, 1].map(|k| pmx.faces[triangle.start + k]);
        copies[material].extend(corners.map(|v| vertices.get(&v).copied().unwrap_or(v)));
    }
    let before = |material: Option<usize>| copies[..material.unwrap_or(copies.len())].iter().map(|c| c.len() / 3).sum::<usize>();
    let kept = faces.iter().filter_map(|n| Some(n + before(all.get(*n)?.material))).collect();
    // С конца: вставленное не сдвигает того, что ещё предстоит.
    for (material, range) in material_ranges(pmx).into_iter().enumerate().rev() {
        let copies = std::mem::take(&mut copies[material]);
        pmx.materials[material].index_count += copies.len() as i32;
        pmx.faces.splice(range.end..range.end, copies);
    }
    kept
}

/// Создать зеркальные копии вершин, костей, тел и соединений, а с вершинами —
/// и граней `faces`. Всё новое встаёт в концы списков; то, что уже есть с
/// другой стороны, не меняется, но копия держится за него: по именам.
/// Возвращает нынешние номера граней `faces`.
pub fn copy_mirrored(pmx: &mut Pmx, [vertices, bones, bodies, joints]: &Lists, faces: &[usize]) -> Vec<usize> {
    let pairs =
        |all: Vec<Option<usize>>| -> Table { all.into_iter().enumerate().filter_map(|(i, pair)| Some((i as i32, pair? as i32))).collect() };
    let bone_table = if bones.is_empty() { pairs(bone_pairs(pmx)) } else { copy_bones(pmx, bones) };
    let mut kept = faces.to_vec();
    if !vertices.is_empty() {
        let table = copy_vertices(pmx, vertices, &bone_table);
        kept = copy_faces(pmx, faces, &table);
    }
    let mut body_table = Table::new();
    for &body in bodies {
        let mut copy = pmx.rigid_bodies[body].clone();
        flip_body(&mut copy);
        (copy.name, copy.bone) = (copy_name(&copy.name), moved(&bone_table, copy.bone));
        body_table.insert(body as i32, pmx.rigid_bodies.len() as i32);
        pmx.rigid_bodies.push(copy);
    }
    if bodies.is_empty() && !joints.is_empty() {
        body_table = pairs(named_pairs(pmx.rigid_bodies.iter().map(|b| b.name.as_str())));
    }
    for &joint in joints {
        let mut copy = pmx.joints[joint].clone();
        flip_joint(&mut copy);
        copy.name = copy_name(&copy.name);
        (copy.body_a, copy.body_b) = (moved(&body_table, copy.body_a), moved(&body_table, copy.body_b));
        pmx.joints.push(copy);
    }
    kept
}

#[cfg(test)]
#[allow(clippy::field_reassign_with_default)]
mod tests {
    use super::*;

    fn bone(name: &str, parent: i32, x: f32) -> Bone {
        Bone { name: name.into(), parent, position: [x, 1.0, 2.0], tail_offset: [x, 0.0, 0.0], ..Bone::default() }
    }

    fn sample() -> Pmx {
        let mut p = Pmx::default();
        p.bones = vec![bone("центр", -1, 0.0), bone("左腕", 0, 3.0), bone("手左", 1, 5.0)];
        p.bones[1].tail_bone = 2;
        p.bones[1].flags.set(BoneFlags::TAIL_IS_BONE, true);
        for x in [1.0, 2.0, 3.0] {
            let skinning = Skinning::Bdef2 { bones: [1, 0], weight: 0.75 };
            p.vertices.push(Vertex { position: [x, x, 0.0], normal: [1.0, 0.0, 0.0], skinning, ..Vertex::default() });
        }
        p.faces = vec![0, 1, 2, 2, 1, 0];
        p.materials = vec![Material { index_count: 3, ..Material::default() }; 2];
        let offsets = MorphOffsets::Vertex(vec![VertexOffset { vertex: 1, offset: [1.0, 2.0, 3.0] }]);
        p.morphs = vec![Morph { name: "м".into(), name_en: String::new(), panel: MorphPanel::Other, offsets }];
        p.rigid_bodies =
            vec![RigidBody {
                name: "左腕".into(), bone: 1, position: [3.0, 0.0, 0.0], rotation: [0.1, 0.2, 0.3], ..RigidBody::default()
            }];
        p.joints = vec![Joint {
            name: "сустав".into(),
            body_a: 0,
            position: [3.0, 0.0, 0.0],
            linear_lower: [-1.0, -2.0, -3.0],
            linear_upper: [4.0, 5.0, 6.0],
            angular_lower: [-0.1, -0.2, -0.3],
            angular_upper: [0.4, 0.5, 0.6],
            ..Joint::default()
        }];
        p
    }

    #[test]
    fn the_whole_model_is_reflected_and_twice_is_the_same() {
        let before = sample();
        let mut p = before.clone();
        mirror_model(&mut p);
        assert_eq!(p.bones.iter().map(|b| b.name.as_str()).collect::<Vec<_>>(), ["центр", "右腕", "手右"]);
        assert_eq!(
            (p.bones[1].position, p.bones[1].tail_offset, p.bones[0].position[0].to_bits()),
            ([-3.0, 1.0, 2.0], [-3.0, 0.0, 0.0], 0)
        );
        assert_eq!((p.vertices.len(), p.vertices[1].position, p.vertices[1].normal[0]), (3, [-2.0, 2.0, 0.0], -1.0));
        assert_eq!(p.faces, [0, 2, 1, 2, 0, 1]);
        assert_eq!(p.morphs[0].offsets, MorphOffsets::Vertex(vec![VertexOffset { vertex: 1, offset: [-1.0, 2.0, 3.0] }]));
        assert_eq!((p.rigid_bodies[0].name.as_str(), p.rigid_bodies[0].rotation), ("右腕", [0.1, -0.2, -0.3]));
        let joint = &p.joints[0];
        assert_eq!((joint.linear_lower, joint.linear_upper), ([-4.0, -2.0, -3.0], [1.0, 5.0, 6.0]));
        assert_eq!((joint.angular_lower, joint.angular_upper), ([-0.1, -0.5, -0.6], [0.4, 0.2, 0.3]));
        mirror_model(&mut p);
        assert_eq!(p, before);
    }

    #[test]
    fn pairs_by_name_take_the_mirrored_place() {
        let mut p = sample();
        p.bones.push(bone("右腕", 0, 0.0));
        p.bones[0].position[0] = 1.0;
        // У «手左» пары нет, а центр — пара самому себе.
        assert_eq!(mirror_positions(&mut p, &[0, 1, 2, 9]), [0, 3]);
        assert_eq!((p.bones[0].position[0], p.bones[3].position), (-1.0, [-3.0, 1.0, 2.0]));
        assert_eq!(p.bones[2].position[0], 5.0);
    }

    #[test]
    fn copies_of_every_kind_hold_on_to_each_other() {
        let before = sample();
        let mut p = before.clone();
        assert_eq!(copy_mirrored(&mut p, &[vec![0, 1], vec![1], vec![0], vec![0]], &[0]), [0]);
        let made = &p.bones[3];
        assert_eq!(
            (made.name.as_str(), made.position[0], made.parent, made.tail_bone),
            ("右腕", -3.0, 0, NONE),
            "хвост остался невыбранным"
        );
        assert_eq!(p.bones[..3], before.bones[..]);
        assert_eq!(p.vertices[3].skinning, Skinning::Bdef2 { bones: [3, 0], weight: 0.75 });
        assert_eq!(p.faces, [0, 1, 2, 3, 2, 4, 2, 1, 0], "копия встала в конец своего материала");
        assert_eq!(p.materials.iter().map(|m| m.index_count).collect::<Vec<_>>(), [6, 3]);
        let MorphOffsets::Vertex(rows) = &p.morphs[0].offsets else { panic!() };
        assert_eq!(rows[1], VertexOffset { vertex: 4, offset: [-1.0, 2.0, 3.0] });
        assert_eq!((p.rigid_bodies[1].name.as_str(), p.rigid_bodies[1].bone), ("右腕", 3));
        assert_eq!((p.joints[1].name.as_str(), p.joints[1].body_a, p.joints[1].body_b), ("M-сустав", 1, NONE));

        let mut later = before.clone();
        assert_eq!(copy_mirrored(&mut later, &[vec![0], vec![], vec![], vec![]], &[0, 1]), [0, 2]);

        // Без выбранных костей вершины и тела держатся за пару, которая уже есть.
        let mut p = before.clone();
        p.bones.push(bone("右腕", 0, -3.0));
        copy_mirrored(&mut p, &[vec![2], vec![], vec![0], vec![]], &[]);
        assert_eq!((p.bones.len(), p.faces.len(), p.rigid_bodies[1].bone), (4, 6, 3));
        assert_eq!(p.vertices[3].skinning, Skinning::Bdef2 { bones: [3, 0], weight: 0.75 });
    }

    #[test]
    fn a_copy_hands_inheritance_and_mirrored_limits_to_the_other_side() {
        let mut p = sample();
        p.bones.push(Bone { inherit_parent: 1, ..bone("左D", 0, 3.0) });
        p.bones[3].flags.set(BoneFlags::INHERIT_ROTATION, true);
        p.bones.push(bone("右D", 0, -3.0));
        let limit = IkLimit { lower: [-3.0, -0.1, -0.2], upper: [0.0, 0.3, 0.4] };
        p.bones[1].ik = Ik { target: 2, links: vec![IkLink { bone: 1, limit: Some(limit) }], ..Ik::default() };
        p.vertices[0].skinning = Skinning::Sdef { bones: [1, 0], weight: 0.5, c: [9.0; 3], r0: [1.0, 0.0, 0.0], r1: [2.0, 0.0, 0.0] };
        copy_mirrored(&mut p, &[vec![0], vec![1], vec![], vec![]], &[]);
        assert_eq!((p.bones[4].inherit_parent, p.bones[4].flags.contains(BoneFlags::INHERIT_ROTATION)), (5, true));
        let link = p.bones[5].ik.links[0];
        assert_eq!((p.bones[5].ik.target, link.bone), (2, 5));
        assert_eq!(link.limit, Some(IkLimit { lower: [-3.0, -0.3, -0.4], upper: [0.0, 0.1, 0.2] }));
        let Skinning::Sdef { bones, c, r0, .. } = p.vertices[3].skinning else { panic!() };
        assert_eq!((bones, r0), ([5, 0], [-1.0, 0.0, 0.0]));
        assert!((c[0] + 1.0).abs() < 1e-5 && (c[1] - 1.0).abs() < 1e-5, "C — на оси между костями: {c:?}");
    }
}
