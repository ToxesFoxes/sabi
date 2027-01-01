//! Пакетные правки: команды, которые разом приводят в порядок всю модель —
//! привязки и нормали вершин, схожие материалы, одноимённые кости и морфы,
//! порядок костей.

use std::collections::{HashMap, HashSet};

use mmd_format::pmx::{
    Bone, BoneFlags, DisplayFrame, FrameItem, Material, MaterialOffset, MorphOffsets, NONE, Pmx, Skinning, UvOffset, VertexOffset,
};

use super::{List, Remap, apply, material_ranges, mesh, remove, retarget, retarget_materials, skinning_bones};
use crate::{frames, weights};

// ───────────────────────────── вершины ─────────────────────────────

/// Привести веса всех вершин к виду, годному для PMX: неотрицательные, в сумме
/// единица, без повторов костей. Возвращает число изменённых вершин.
pub fn normalize_weights(pmx: &mut Pmx) -> usize {
    let mut changed = 0;
    for vertex in &mut pmx.vertices {
        let fixed = weights::normalize(&vertex.skinning);
        if fixed != vertex.skinning {
            vertex.skinning = fixed;
            changed += 1;
        }
    }
    changed
}

/// Исправить привязки к несуществующим костям: такая ссылка заменяется другой
/// костью той же вершины, а если годных нет — первой костью модели. Возвращает
/// число исправленных вершин. В модели без костей исправлять нечем.
pub fn fix_vertex_bones(pmx: &mut Pmx) -> usize {
    let count = pmx.bones.len();
    if count == 0 {
        return 0;
    }
    let valid = |bone: i32| usize::try_from(bone).is_ok_and(|b| b < count);
    let mut fixed = 0;
    for vertex in &mut pmx.vertices {
        let slots = skinning_bones(&mut vertex.skinning);
        if slots.iter().all(|b| valid(*b)) {
            continue;
        }
        let fallback = slots.iter().copied().find(|b| valid(*b)).unwrap_or(0);
        for slot in slots {
            if !valid(*slot) {
                *slot = fallback;
            }
        }
        // Одна кость могла оказаться в нескольких ячейках: веса складываются.
        vertex.skinning = weights::normalize(&vertex.skinning);
        fixed += 1;
    }
    fixed
}

/// Насколько длина нормали может отличаться от единицы, чтобы её не трогать:
/// мелкие отклонения сглаживает сама отрисовка.
const NORMAL_SLACK: f32 = 0.01;

/// Исправить нормали: нулевые и нечисловые пересчитываются по граням (а у
/// вершины без граней ставятся вверх), заметно не единичные приводятся к единичной длине.
/// Возвращает число изменённых вершин.
pub fn fix_normals(pmx: &mut Pmx) -> usize {
    let length = |n: [f32; 3]| n.iter().map(|v| v * v).sum::<f32>().sqrt();
    let broken = |n: [f32; 3]| !n.iter().all(|v| v.is_finite()) || length(n) < 1e-6;
    let bad: Vec<usize> = pmx.vertices.iter().enumerate().filter(|(_, v)| broken(v.normal)).map(|(i, _)| i).collect();
    rebuild_normals(pmx, &bad);
    let mut changed = bad.len();
    for vertex in &mut pmx.vertices {
        if (length(vertex.normal) - 1.0).abs() > NORMAL_SLACK {
            let scale = 1.0 / length(vertex.normal);
            vertex.normal = vertex.normal.map(|v| v * scale);
            changed += 1;
        }
    }
    changed
}

/// Посчитать негодные нормали заново по граням; у вершины без граней нормаль смотрит вверх.
pub(super) fn rebuild_normals(pmx: &mut Pmx, bad: &[usize]) {
    for &vertex in bad {
        pmx.vertices[vertex].normal = [0.0; 3];
    }
    mesh::recompute_normals(pmx, bad);
    for &vertex in bad {
        if pmx.vertices[vertex].normal == [0.0; 3] {
            pmx.vertices[vertex].normal = [0.0, 1.0, 0.0];
        }
    }
}

/// Вершины SDEF, у которых одна из двух костей не существует, перевести в
/// BDEF2: сферическая деформация без обеих костей не считается. Саму ссылку
/// исправляет `fix_vertex_bones`.
pub fn bad_sdef_to_bdef2(pmx: &mut Pmx) -> usize {
    let count = pmx.bones.len();
    let valid = |bone: i32| usize::try_from(bone).is_ok_and(|b| b < count);
    let mut converted = 0;
    for vertex in &mut pmx.vertices {
        if let Skinning::Sdef { bones, weight, .. } = vertex.skinning
            && !(valid(bones[0]) && valid(bones[1]))
        {
            vertex.skinning = Skinning::Bdef2 { bones, weight };
            converted += 1;
        }
    }
    converted
}

// ───────────────────────────── материалы ─────────────────────────────

fn similar(a: &Material, b: &Material, tolerance: f32) -> bool {
    let close = |x: &[f32], y: &[f32]| x.iter().zip(y).all(|(x, y)| (x - y).abs() <= tolerance);
    a.texture == b.texture
        && a.sphere == b.sphere
        && a.sphere_mode == b.sphere_mode
        && a.toon == b.toon
        && a.flags == b.flags
        && close(&a.diffuse, &b.diffuse)
        && close(&a.specular, &b.specular)
        && close(&a.ambient, &b.ambient)
        && close(&a.edge_color, &b.edge_color)
        && close(&[a.specular_power, a.edge_size], &[b.specular_power, b.edge_size])
}

/// Объединить материалы, которые рисуются одинаково: те же текстуры, флаги и
/// toon, а цвета расходятся не больше чем на `tolerance`. Грани переходят в
/// первый из схожих, остальные материалы удаляются; ссылки на них из морфов
/// переводятся на оставшийся. Имена и заметки при сравнении не учитываются.
/// Возвращает число удалённых материалов.
pub fn merge_similar_materials(pmx: &mut Pmx, tolerance: f32) -> usize {
    let tolerance = if tolerance.is_finite() { tolerance.max(0.0) } else { 0.0 };
    merge_materials(pmx, |_, a, b| similar(a, b, tolerance))
}

/// То же, но схожи ли два материала, решает `same`.
pub(super) fn merge_materials(pmx: &mut Pmx, same: impl Fn(&Pmx, &Material, &Material) -> bool) -> usize {
    let len = pmx.materials.len();
    // Для каждого материала — первый схожий с ним (он сам, если такого нет).
    let mut leader: Vec<usize> = (0..len).collect();
    for later in 0..len {
        if let Some(first) = (0..later).find(|&first| leader[first] == first && same(pmx, &pmx.materials[first], &pmx.materials[later])) {
            leader[later] = first;
        }
    }
    fold_materials(pmx, &leader).map_or(0, |_| len - pmx.materials.len())
}

/// Слить материалы: грани каждого переходят в `leader[i]`, который стоит не позже него.
/// Ссылки на исчезнувшие материалы переходят на оставшийся (в PMX Editor они теряли цель, это его ошибка).
/// `None`, если все остаются на своих местах.
pub(super) fn fold_materials(pmx: &mut Pmx, leader: &[usize]) -> Option<Remap> {
    let len = pmx.materials.len();
    let merged: Vec<usize> = (0..len).filter(|&i| leader[i] != i).collect();
    if merged.is_empty() {
        return None;
    }

    let ranges = material_ranges(pmx);
    let owned_end = ranges.last().map_or(0, |r| r.end);
    let mut faces = Vec::with_capacity(pmx.faces.len());
    for first in (0..len).filter(|&i| leader[i] == i) {
        let before = faces.len();
        for member in (first..len).filter(|&i| leader[i] == first) {
            faces.extend_from_slice(&pmx.faces[ranges[member].clone()]);
        }
        pmx.materials[first].index_count = (faces.len() - before) as i32;
    }
    faces.extend_from_slice(&pmx.faces[owned_end..]);
    pmx.faces = faces;

    let follow = |material: &mut i32| {
        if let Some(first) = usize::try_from(*material).ok().and_then(|m| leader.get(m)) {
            *material = *first as i32;
        }
    };
    for morph in &mut pmx.morphs {
        if let MorphOffsets::Material(rows) = &mut morph.offsets {
            // Одинаковые строки слитых материалов остаются одной, иначе морф подействовал бы несколько раз.
            let mut kept: Vec<(i32, MaterialOffset)> = Vec::with_capacity(rows.len());
            for mut row in rows.drain(..) {
                let source = row.material;
                follow(&mut row.material);
                if !kept.iter().any(|(other, have)| *other != source && *have == row) {
                    kept.push((source, row));
                }
            }
            rows.extend(kept.into_iter().map(|(_, row)| row));
        }
    }
    for soft in &mut pmx.soft_bodies {
        follow(&mut soft.material);
    }
    let map = Remap::removal(len, &merged);
    retarget_materials(pmx, &map);
    map.apply(&mut pmx.materials);
    Some(map)
}

// ───────────────────────────── кости ─────────────────────────────

/// Пройти по всем ссылкам на кости, кроме привязок вершин.
fn each_bone_ref(pmx: &mut Pmx, mut visit: impl FnMut(&mut i32)) {
    for bone in &mut pmx.bones {
        visit(&mut bone.parent);
        visit(&mut bone.tail_bone);
        visit(&mut bone.inherit_parent);
        visit(&mut bone.ik.target);
        bone.ik.links.iter_mut().for_each(|link| visit(&mut link.bone));
    }
    for morph in &mut pmx.morphs {
        if let MorphOffsets::Bone(rows) = &mut morph.offsets {
            rows.iter_mut().for_each(|row| visit(&mut row.bone));
        }
    }
    for frame in &mut pmx.display_frames {
        for item in &mut frame.items {
            if let FrameItem::Bone(bone) = item {
                visit(bone);
            }
        }
    }
    for body in &mut pmx.rigid_bodies {
        visit(&mut body.bone);
    }
}

/// Убрать из рамок повторы одного и того же элемента, оставив первый.
fn dedup_frames(pmx: &mut Pmx) {
    for frame in &mut pmx.display_frames {
        let mut seen = HashSet::new();
        frame.items.retain(|item| seen.insert(*item));
    }
}

/// Объединить кости с одинаковыми именами: остаётся первая, всё, что
/// ссылалось на остальные (вершины, потомки, IK, тела, морфы, рамки),
/// переходит на неё. Кости без имени не трогаются. Возвращает число удалённых костей.
pub fn merge_same_name_bones(pmx: &mut Pmx) -> usize {
    merge_bones(pmx, false)
}

/// То же; с `unnamed` кости без имени — тоже одноимённые.
pub(super) fn merge_bones(pmx: &mut Pmx, unnamed: bool) -> usize {
    let mut first: HashMap<&str, usize> = HashMap::new();
    let mut kept_of: HashMap<i32, i32> = HashMap::new();
    for (index, bone) in pmx.bones.iter().enumerate() {
        if bone.name.is_empty() && !unnamed {
            continue;
        }
        let kept = *first.entry(bone.name.as_str()).or_insert(index);
        if kept != index {
            kept_of.insert(index as i32, kept as i32);
        }
    }
    if kept_of.is_empty() {
        return 0;
    }
    let follow = |bone: &mut i32| {
        if let Some(kept) = kept_of.get(bone) {
            *bone = *kept;
        }
    };
    for vertex in &mut pmx.vertices {
        let slots = skinning_bones(&mut vertex.skinning);
        if slots.iter().any(|b| kept_of.contains_key(b)) {
            slots.iter_mut().for_each(follow);
            // Вершина могла держаться на обеих костях: их веса складываются.
            vertex.skinning = weights::normalize(&vertex.skinning);
        }
    }
    each_bone_ref(pmx, follow);
    // После перевода ссылок кость могла сослаться сама на себя.
    for (index, bone) in pmx.bones.iter_mut().enumerate() {
        let me = index as i32;
        if bone.parent == me {
            bone.parent = NONE;
        }
        if bone.tail_bone == me {
            bone.tail_bone = NONE;
        }
        if bone.inherit_parent == me {
            bone.inherit_parent = NONE;
            for flag in [BoneFlags::INHERIT_ROTATION, BoneFlags::INHERIT_TRANSLATION, BoneFlags::INHERIT_LOCAL] {
                bone.flags.set(flag, false);
            }
        }
        let mut seen = HashSet::new();
        bone.ik.links.retain(|link| link.bone != me && seen.insert(link.bone));
    }
    dedup_frames(pmx);
    let doomed: Vec<usize> = kept_of.keys().map(|b| *b as usize).collect();
    remove(pmx, List::Bones, &doomed);
    doomed.len()
}

/// Упорядочить кости так, чтобы каждая стояла после тех, от кого зависит её
/// положение: после родителя и после кости, от которой она наследует поворот
/// или перемещение. MMD считает кости по слоям, а внутри слоя — по порядку, и
/// кость, стоящая раньше той, от которой зависит, отстаёт на кадр. Поэтому
/// наследование учитывается только внутри одного слоя: между слоями порядок
/// задаёт сам слой. Кости IK не трогаются — им положено стоять где угодно
/// относительно своей цепочки. В остальном порядок сохраняется. Возвращает
/// число костей, сменивших номер.
pub fn sort_bones(pmx: &mut Pmx) -> usize {
    let len = pmx.bones.len();
    let valid = |bone: i32| usize::try_from(bone).ok().filter(|b| *b < len);
    // Когда кость считается: сначала все до физики, потом все после; внутри — по слоям.
    let turn = |bone: &Bone| (bone.flags.contains(BoneFlags::AFTER_PHYSICS), bone.layer);
    let needs: Vec<Vec<usize>> = pmx
        .bones
        .iter()
        .map(|bone| {
            let mut before: Vec<usize> = valid(bone.parent).into_iter().collect();
            if bone.has_inherit() {
                before.extend(valid(bone.inherit_parent).filter(|source| turn(&pmx.bones[*source]) == turn(bone)));
            }
            before
        })
        .collect();

    // Обход в глубину без рекурсии: цепочки костей бывают очень длинными.
    // Зависимость, замыкающая круг, пропускается: такой круг порядком не разорвать.
    #[derive(Clone, Copy, PartialEq)]
    enum State {
        Waiting,
        Open,
        Placed,
    }
    let mut state = vec![State::Waiting; len];
    let mut order = Vec::with_capacity(len);
    for start in 0..len {
        if state[start] != State::Waiting {
            continue;
        }
        let mut stack = vec![(start, 0usize)];
        state[start] = State::Open;
        while let Some((bone, next)) = stack.last_mut() {
            match needs[*bone].get(*next) {
                Some(&dependency) => {
                    *next += 1;
                    if state[dependency] == State::Waiting {
                        state[dependency] = State::Open;
                        stack.push((dependency, 0));
                    }
                }
                None => {
                    state[*bone] = State::Placed;
                    order.push(*bone);
                    stack.pop();
                }
            }
        }
    }
    let moved = order.iter().enumerate().filter(|(new, old)| new != *old).count();
    if moved > 0 {
        let map = Remap::reorder(len, &order);
        retarget(pmx, List::Bones, &map);
        apply(pmx, List::Bones, &map);
    }
    moved
}

/// Имя главной кости, за которую в MMD двигают всю модель.
pub const MASTER_BONE: &str = "全ての親";
/// Рамка, в которую уходят кости, стоявшие в «Root» до появления главной кости.
const CENTRE_FRAME: &str = "センター";

/// Добавить главную кость «全ての親» первой в списке и сделать её родителем
/// всех костей, у которых родителя не было. В рамке «Root» остаётся только
/// она; кости, стоявшие там раньше, переходят в рамку «センター». Если такая
/// кость уже есть, ничего не меняется и возвращается `false`.
pub fn add_master_bone(pmx: &mut Pmx) -> bool {
    if pmx.bones.iter().any(|b| b.name == MASTER_BONE) {
        return false;
    }
    let len = pmx.bones.len();
    retarget(pmx, List::Bones, &Remap::insertion(len, 0));
    for bone in &mut pmx.bones {
        if bone.parent == NONE {
            bone.parent = 0;
        }
    }
    let mut master = Bone {
        name: MASTER_BONE.to_owned(),
        name_en: "master".to_owned(),
        flags: BoneFlags::ROTATABLE | BoneFlags::MOVABLE | BoneFlags::VISIBLE | BoneFlags::ENABLED,
        ..Bone::default()
    };
    // Хвост главной кости показывает на прежнюю первую кость, если она есть.
    if len > 0 {
        master.flags.set(BoneFlags::TAIL_IS_BONE, true);
        master.tail_bone = 1;
    }
    pmx.bones.insert(0, master);

    if let Some(root) = pmx.display_frames.iter().position(|f| f.special && f.name == frames::ROOT_NAME) {
        let previous: Vec<FrameItem> = std::mem::replace(&mut pmx.display_frames[root].items, vec![FrameItem::Bone(0)]);
        if !previous.is_empty() {
            match pmx.display_frames.iter().position(|f| !f.special && f.name == CENTRE_FRAME) {
                Some(centre) => {
                    pmx.display_frames[centre].items.splice(0..0, previous);
                }
                None => {
                    // Новая рамка встаёт сразу после системных.
                    let at = pmx.display_frames.iter().rposition(|f| f.special).map_or(0, |last| last + 1);
                    let frame =
                        DisplayFrame { name: CENTRE_FRAME.to_owned(), name_en: "center".to_owned(), special: false, items: previous };
                    pmx.display_frames.insert(at, frame);
                }
            }
            dedup_frames(pmx);
        }
    }
    true
}

/// Убрать концевые кости «…先», оставшиеся от формата PMD: скрытая кость, на
/// которую только и показывает хвост другой кости, заменяется смещением
/// хвоста. Кость не трогается, если от неё что-то зависит: вершины, потомки,
/// наследование, IK, тело или морф. Возвращает число удалённых костей.
pub fn tips_to_offsets(pmx: &mut Pmx) -> usize {
    let len = pmx.bones.len();
    let mut needed = vec![false; len];
    let mut mark = |bone: i32| {
        if let Some(flag) = usize::try_from(bone).ok().and_then(|b| needed.get_mut(b)) {
            *flag = true;
        }
    };
    for vertex in &mut pmx.vertices {
        skinning_bones(&mut vertex.skinning).iter().for_each(|b| mark(*b));
    }
    for bone in &pmx.bones {
        mark(bone.parent);
        if bone.has_inherit() {
            mark(bone.inherit_parent);
        }
        if bone.flags.contains(BoneFlags::IK) {
            mark(bone.ik.target);
            bone.ik.links.iter().for_each(|link| mark(link.bone));
        }
    }
    pmx.rigid_bodies.iter().for_each(|body| mark(body.bone));
    for morph in &pmx.morphs {
        if let MorphOffsets::Bone(rows) = &morph.offsets {
            rows.iter().for_each(|row| mark(row.bone));
        }
    }
    let is_tip = |index: usize, bone: &Bone| {
        bone.name.ends_with('先') && !bone.flags.contains(BoneFlags::VISIBLE) && !bone.flags.contains(BoneFlags::IK) && !needed[index]
    };
    let tips: Vec<usize> = pmx.bones.iter().enumerate().filter(|(i, b)| is_tip(*i, b)).map(|(i, _)| i).collect();
    // Убирается только кость, на которую показывает чей-то хвост: иначе её положение пропало бы.
    let positions: Vec<[f32; 3]> = pmx.bones.iter().map(|b| b.position).collect();
    let mut used = HashSet::new();
    for bone in &mut pmx.bones {
        let Some(tip) = usize::try_from(bone.tail_bone).ok().filter(|t| bone.flags.contains(BoneFlags::TAIL_IS_BONE) && tips.contains(t))
        else {
            continue;
        };
        bone.tail_offset = std::array::from_fn(|axis| positions[tip][axis] - bone.position[axis]);
        bone.flags.set(BoneFlags::TAIL_IS_BONE, false);
        bone.tail_bone = NONE;
        used.insert(tip);
    }
    let doomed: Vec<usize> = used.into_iter().collect();
    remove(pmx, List::Bones, &doomed);
    doomed.len()
}

// ───────────────────────────── морфы ─────────────────────────────

/// Объединить морфы с одинаковыми именами и одного вида: строки переходят в
/// первый (смещения одной и той же вершины складываются), остальные удаляются,
/// ссылки из групп и рамок переводятся на оставшийся. Одноимённые морфы разных
/// видов не трогаются. Возвращает число удалённых морфов.
pub fn merge_same_name_morphs(pmx: &mut Pmx) -> usize {
    let mut first: HashMap<(String, u8), usize> = HashMap::new();
    let mut pairs: Vec<(usize, usize)> = Vec::new();
    for (index, morph) in pmx.morphs.iter().enumerate() {
        if morph.name.is_empty() {
            continue;
        }
        let kept = *first.entry((morph.name.clone(), morph.offsets.kind_byte())).or_insert(index);
        if kept != index {
            pairs.push((index, kept));
        }
    }
    if pairs.is_empty() {
        return 0;
    }
    for &(extra, kept) in &pairs {
        let moved = std::mem::replace(&mut pmx.morphs[extra].offsets, MorphOffsets::Group(Vec::new()));
        match (&mut pmx.morphs[kept].offsets, moved) {
            (MorphOffsets::Vertex(rows), MorphOffsets::Vertex(more)) => {
                let mut slot: HashMap<u32, usize> = rows.iter().enumerate().rev().map(|(i, r)| (r.vertex, i)).collect();
                for VertexOffset { vertex, offset } in more {
                    match slot.get(&vertex) {
                        Some(&at) => rows[at].offset = std::array::from_fn(|axis| rows[at].offset[axis] + offset[axis]),
                        None => {
                            slot.insert(vertex, rows.len());
                            rows.push(VertexOffset { vertex, offset });
                        }
                    }
                }
            }
            (MorphOffsets::Uv { offsets: rows, .. }, MorphOffsets::Uv { offsets: more, .. }) => {
                let mut slot: HashMap<u32, usize> = rows.iter().enumerate().rev().map(|(i, r)| (r.vertex, i)).collect();
                for UvOffset { vertex, offset } in more {
                    match slot.get(&vertex) {
                        Some(&at) => rows[at].offset = std::array::from_fn(|axis| rows[at].offset[axis] + offset[axis]),
                        None => {
                            slot.insert(vertex, rows.len());
                            rows.push(UvOffset { vertex, offset });
                        }
                    }
                }
            }
            (MorphOffsets::Bone(rows), MorphOffsets::Bone(more)) => rows.extend(more),
            (MorphOffsets::Material(rows), MorphOffsets::Material(more)) => rows.extend(more),
            (MorphOffsets::Impulse(rows), MorphOffsets::Impulse(more)) => rows.extend(more),
            (MorphOffsets::Group(rows), MorphOffsets::Group(more)) | (MorphOffsets::Flip(rows), MorphOffsets::Flip(more)) => {
                rows.extend(more)
            }
            // Вид совпадает по построению; сюда попасть нельзя.
            _ => {}
        }
    }
    let kept_of: HashMap<i32, i32> = pairs.iter().map(|(extra, kept)| (*extra as i32, *kept as i32)).collect();
    let follow = |morph: &mut i32| {
        if let Some(kept) = kept_of.get(morph) {
            *morph = *kept;
        }
    };
    for (index, morph) in pmx.morphs.iter_mut().enumerate() {
        if let MorphOffsets::Group(rows) | MorphOffsets::Flip(rows) = &mut morph.offsets {
            rows.iter_mut().for_each(|row| follow(&mut row.morph));
            // Группа не может включать саму себя.
            rows.retain(|row| row.morph != index as i32);
        }
    }
    for frame in &mut pmx.display_frames {
        for item in &mut frame.items {
            if let FrameItem::Morph(morph) = item {
                follow(morph);
            }
        }
    }
    dedup_frames(pmx);
    let doomed: Vec<usize> = pairs.iter().map(|(extra, _)| *extra).collect();
    remove(pmx, List::Morphs, &doomed);
    doomed.len()
}

/// Добавить в рамку «表情» морфы, которых нет ни в одной рамке: в MMD такой
/// морф не виден на панели и им нельзя управлять. Возвращает число добавленных.
/// Если системной рамки морфов нет, ничего не делает — её создаёт чистка рамок.
pub fn frame_missing_morphs(pmx: &mut Pmx) -> usize {
    let placed: HashSet<i32> = pmx
        .display_frames
        .iter()
        .flat_map(|f| &f.items)
        .filter_map(|item| match item {
            FrameItem::Morph(morph) => Some(*morph),
            FrameItem::Bone(_) => None,
        })
        .collect();
    let missing: Vec<FrameItem> = (0..pmx.morphs.len() as i32).filter(|m| !placed.contains(m)).map(FrameItem::Morph).collect();
    let Some(frame) = pmx.display_frames.iter_mut().find(|f| f.special && f.name == frames::EXP_NAME) else { return 0 };
    frame.items.extend(&missing);
    missing.len()
}

#[cfg(test)]
// Тестовые модели собираются по частям: так видно, что в каждой из них важно.
#[allow(clippy::field_reassign_with_default)]
mod tests {
    use mmd_format::pmx::{BoneOffset, GroupOffset, IkLink, MaterialOffset, MaterialOp, Morph, MorphPanel, RigidBody, Vertex};

    use super::*;

    fn bone(name: &str, parent: i32) -> Bone {
        Bone { name: name.into(), parent, ..Bone::default() }
    }

    fn morph(name: &str, offsets: MorphOffsets) -> Morph {
        Morph { name: name.into(), name_en: String::new(), panel: MorphPanel::Other, offsets }
    }

    fn names(pmx: &Pmx) -> Vec<&str> {
        pmx.bones.iter().map(|b| b.name.as_str()).collect()
    }

    #[test]
    fn vertex_bindings_and_normals_are_repaired() {
        let mut pmx = Pmx::default();
        pmx.bones = vec![bone("а", NONE), bone("б", 0)];
        let vertex = |skinning, normal| Vertex { skinning, normal, ..Vertex::default() };
        pmx.vertices = vec![
            vertex(Skinning::Bdef2 { bones: [1, 7], weight: 0.25 }, [0.0, 0.0, 0.0]),
            vertex(Skinning::Bdef1 { bone: -1 }, [0.0, 3.0, 0.0]),
            vertex(Skinning::Sdef { bones: [0, 9], weight: 0.5, c: [0.0; 3], r0: [0.0; 3], r1: [0.0; 3] }, [f32::NAN, 0.0, 0.0]),
            vertex(Skinning::Bdef2 { bones: [0, 1], weight: 1.5 }, [1.0, 0.0, 0.0]),
        ];
        pmx.vertices[1].position = [1.0, 0.0, 0.0];
        pmx.vertices[2].position = [0.0, 1.0, 0.0];
        pmx.faces = vec![0, 1, 2];

        assert_eq!(bad_sdef_to_bdef2(&mut pmx), 1);
        assert_eq!(pmx.vertices[2].skinning, Skinning::Bdef2 { bones: [0, 9], weight: 0.5 });
        assert_eq!(fix_vertex_bones(&mut pmx), 3);
        // Несуществующая кость заменена соседней той же вершины — вершина целиком на ней.
        assert_eq!(pmx.vertices[0].skinning, Skinning::Bdef1 { bone: 1 });
        assert_eq!(pmx.vertices[1].skinning, Skinning::Bdef1 { bone: 0 }, "годных костей у вершины не было: взята первая");
        assert_eq!(pmx.vertices[2].skinning, Skinning::Bdef1 { bone: 0 });
        assert_eq!(fix_vertex_bones(&mut pmx), 0);
        assert_eq!(normalize_weights(&mut pmx), 1);
        assert_eq!(pmx.vertices[3].skinning, Skinning::Bdef1 { bone: 0 }, "вес больше единицы обрезан");

        assert_eq!(fix_normals(&mut pmx), 3);
        // Нулевая и нечисловая нормали взяты с грани, слишком длинная укорочена.
        let face = pmx.vertices[0].normal;
        assert!((face[2].abs() - 1.0).abs() < 1e-6, "{face:?}");
        assert_eq!(pmx.vertices[2].normal, face);
        assert_eq!(pmx.vertices[1].normal, [0.0, 1.0, 0.0]);
        assert_eq!(pmx.vertices[3].normal, [1.0, 0.0, 0.0], "исправная нормаль вершины без граней не тронута");
        assert_eq!(fix_normals(&mut pmx), 0);
    }

    #[test]
    fn similar_materials_are_merged_with_their_faces_and_references() {
        let mut pmx = Pmx::default();
        pmx.vertices = vec![Vertex::default(); 9];
        let material = |name: &str, red: f32, texture: i32| Material {
            name: name.into(),
            diffuse: [red, 0.0, 0.0, 1.0],
            texture,
            index_count: 3,
            ..Material::default()
        };
        // «а» и «в» различаются на волос, у «б» другая текстура, «г» заметно другого цвета.
        pmx.materials = vec![material("а", 0.5, 0), material("б", 0.5, 1), material("в", 0.501, 0), material("г", 0.6, 0)];
        pmx.faces = vec![0, 1, 2, 3, 4, 5, 6, 7, 8, 0, 4, 8];
        let row = |material| MaterialOffset { material, ..crate::morphs::neutral_material(MaterialOp::Add) };
        pmx.morphs.push(morph("м", MorphOffsets::Material(vec![row(2), row(3), row(-1)])));

        assert_eq!(merge_similar_materials(&mut pmx, 1.0 / 256.0), 1);
        let left: Vec<(&str, i32)> = pmx.materials.iter().map(|m| (m.name.as_str(), m.index_count)).collect();
        assert_eq!(left, [("а", 6), ("б", 3), ("г", 3)]);
        assert_eq!(pmx.faces, vec![0, 1, 2, 6, 7, 8, 3, 4, 5, 0, 4, 8], "грани «в» встали сразу за гранями «а»");
        let MorphOffsets::Material(rows) = &pmx.morphs[0].offsets else { panic!() };
        assert_eq!(rows.iter().map(|r| r.material).collect::<Vec<_>>(), [0, 2, -1], "морф теперь красит «а», а «г» сдвинулся");
        assert_eq!(merge_similar_materials(&mut pmx, 1.0 / 256.0), 0);
    }

    #[test]
    fn bones_with_the_same_name_become_one() {
        let mut pmx = Pmx::default();
        // Вторая «рука» — дубль: на ней держатся вершина, потомок, тело и строка морфа.
        pmx.bones = vec![bone("корень", NONE), bone("рука", 0), bone("рука", 0), bone("кисть", 2), bone("", 0), bone("", 0)];
        pmx.bones[3].ik.links = vec![IkLink { bone: 2, limit: None }, IkLink { bone: 1, limit: None }];
        pmx.vertices.push(Vertex { skinning: Skinning::Bdef2 { bones: [1, 2], weight: 0.4 }, ..Vertex::default() });
        pmx.rigid_bodies.push(RigidBody { bone: 2, ..RigidBody::default() });
        pmx.morphs
            .push(morph("м", MorphOffsets::Bone(vec![BoneOffset { bone: 2, translation: [1.0; 3], rotation: [0.0, 0.0, 0.0, 1.0] }])));
        pmx.display_frames.push(DisplayFrame {
            name: "р".into(),
            name_en: String::new(),
            special: false,
            items: vec![FrameItem::Bone(1), FrameItem::Bone(2), FrameItem::Bone(3)],
        });

        assert_eq!(merge_same_name_bones(&mut pmx), 1);
        assert_eq!(names(&pmx), ["корень", "рука", "кисть", "", ""], "кости без имени одноимёнными не считаются");
        assert_eq!(pmx.bones[2].parent, 1, "потомок дубля перешёл к оставшейся кости");
        assert_eq!(pmx.bones[2].ik.links.len(), 1, "звено, указавшее на ту же кость дважды, осталось одно");
        assert_eq!(pmx.vertices[0].skinning, Skinning::Bdef1 { bone: 1 }, "веса обеих костей сложились");
        assert_eq!(pmx.rigid_bodies[0].bone, 1);
        let MorphOffsets::Bone(rows) = &pmx.morphs[0].offsets else { panic!() };
        assert_eq!(rows[0].bone, 1);
        assert_eq!(pmx.display_frames[0].items, vec![FrameItem::Bone(1), FrameItem::Bone(2)]);
        assert_eq!(merge_same_name_bones(&mut pmx), 0);
    }

    #[test]
    fn bones_are_put_after_what_they_depend_on() {
        let mut pmx = Pmx::default();
        // Потомок стоит раньше родителя, а «следует» наследует от кости, стоящей позже неё.
        pmx.bones = vec![bone("следует", 4), bone("ик", 4), bone("рука", 4), bone("нога", 4), bone("корень", NONE), bone("кисть", 2)];
        pmx.bones[1].flags.set(BoneFlags::IK, true);
        pmx.bones[1].ik.target = 3;
        pmx.bones[1].ik.links = vec![IkLink { bone: 3, limit: None }];
        pmx.bones[0].flags.set(BoneFlags::INHERIT_ROTATION, true);
        pmx.bones[0].inherit_parent = 5;
        pmx.vertices.push(Vertex { skinning: Skinning::Bdef1 { bone: 5 }, ..Vertex::default() });

        assert_eq!(sort_bones(&mut pmx), 6);
        // Кость IK осталась перед своей цепочкой: для MMD это обычный порядок.
        assert_eq!(names(&pmx), ["корень", "рука", "кисть", "следует", "ик", "нога"]);
        assert_eq!(pmx.bones[2].parent, 1);
        assert_eq!((pmx.bones[4].ik.target, pmx.bones[4].ik.links[0].bone), (5, 5));
        assert_eq!(pmx.bones[3].inherit_parent, 2);
        assert_eq!(pmx.vertices[0].skinning, Skinning::Bdef1 { bone: 2 }, "вершина держится на той же кости под новым номером");
        assert_eq!(sort_bones(&mut pmx), 0, "упорядоченное не трогается");

        // Источник наследования из более раннего слоя считается раньше при любом номере.
        let mut layered = Pmx::default();
        layered.bones = vec![bone("следует", NONE), bone("источник", NONE)];
        layered.bones[0].flags.set(BoneFlags::INHERIT_ROTATION, true);
        layered.bones[0].inherit_parent = 1;
        layered.bones[0].layer = 1;
        assert_eq!(sort_bones(&mut layered), 0);

        // Круг зависимостей не подвешивает сортировку и никого не теряет.
        let mut looped = Pmx::default();
        looped.bones = vec![bone("а", 1), bone("б", 0), bone("в", 5), bone("г", NONE)];
        sort_bones(&mut looped);
        assert_eq!(looped.bones.len(), 4);
    }

    #[test]
    fn a_master_bone_takes_over_the_roots_and_the_root_frame() {
        let mut pmx = Pmx::default();
        pmx.bones = vec![bone("センター", NONE), bone("上半身", 0), bone("отдельная", NONE)];
        pmx.vertices.push(Vertex { skinning: Skinning::Bdef1 { bone: 1 }, ..Vertex::default() });
        let frame = |name: &str, special, items| DisplayFrame { name: name.into(), name_en: String::new(), special, items };
        pmx.display_frames =
            vec![frame("Root", true, vec![FrameItem::Bone(0)]), frame("表情", true, vec![]), frame("体", false, vec![FrameItem::Bone(1)])];

        assert!(add_master_bone(&mut pmx));
        assert_eq!(names(&pmx), [MASTER_BONE, "センター", "上半身", "отдельная"]);
        assert_eq!(pmx.bones.iter().map(|b| b.parent).collect::<Vec<_>>(), [NONE, 0, 1, 0]);
        assert_eq!(pmx.bones[0].tail_bone, 1);
        assert_eq!(pmx.vertices[0].skinning, Skinning::Bdef1 { bone: 2 });
        let frames: Vec<(&str, &[FrameItem])> = pmx.display_frames.iter().map(|f| (f.name.as_str(), f.items.as_slice())).collect();
        assert_eq!(frames[0], ("Root", &[FrameItem::Bone(0)][..]));
        assert_eq!(frames[2], ("センター", &[FrameItem::Bone(1)][..]), "прежняя кость рамки Root получила свою рамку");
        assert_eq!(frames[3], ("体", &[FrameItem::Bone(2)][..]));
        assert!(!add_master_bone(&mut pmx), "вторая главная кость не добавляется");
    }

    #[test]
    fn hidden_tip_bones_turn_into_tail_offsets() {
        let mut pmx = Pmx::default();
        let tip = |name: &str, parent: i32, y: f32| {
            let mut tip = bone(name, parent);
            tip.position = [0.0, y, 0.0];
            tip.flags.set(BoneFlags::VISIBLE, false);
            tip
        };
        pmx.bones = vec![bone("頭", NONE), tip("頭先", 0, 2.0), bone("手", NONE), tip("手先", 2, 5.0), tip("足先", 2, 1.0)];
        for owner in [0, 2] {
            pmx.bones[owner].flags.set(BoneFlags::TAIL_IS_BONE, true);
            pmx.bones[owner].tail_bone = owner as i32 + 1;
        }
        // На «手先» держится вершина: её убирать нельзя. На «足先» никто не показывает хвостом.
        pmx.vertices.push(Vertex { skinning: Skinning::Bdef1 { bone: 3 }, ..Vertex::default() });

        assert_eq!(tips_to_offsets(&mut pmx), 1);
        assert_eq!(names(&pmx), ["頭", "手", "手先", "足先"]);
        assert_eq!(pmx.bones[0].tail_offset, [0.0, 2.0, 0.0]);
        assert!(!pmx.bones[0].flags.contains(BoneFlags::TAIL_IS_BONE));
        assert_eq!(pmx.bones[1].tail_bone, 2, "хвост руки по-прежнему показывает на её концевую кость");
    }

    #[test]
    fn morphs_with_the_same_name_and_kind_are_merged() {
        let mut pmx = Pmx::default();
        pmx.vertices = vec![Vertex::default(); 3];
        let row = |vertex, y| VertexOffset { vertex, offset: [0.0, y, 0.0] };
        pmx.morphs = vec![
            morph("а", MorphOffsets::Vertex(vec![row(0, 1.0)])),
            morph("группа", MorphOffsets::Group(vec![GroupOffset { morph: 2, ratio: 0.5 }])),
            morph("а", MorphOffsets::Vertex(vec![row(0, 2.0), row(1, 3.0)])),
            morph("а", MorphOffsets::Bone(Vec::new())),
            morph("лишний", MorphOffsets::Vertex(Vec::new())),
        ];
        let frame = |name: &str, special, items| DisplayFrame { name: name.into(), name_en: String::new(), special, items };
        pmx.display_frames = vec![frame("Root", true, vec![]), frame("表情", true, vec![FrameItem::Morph(0), FrameItem::Morph(2)])];

        assert_eq!(merge_same_name_morphs(&mut pmx), 1);
        let left: Vec<(&str, u8)> = pmx.morphs.iter().map(|m| (m.name.as_str(), m.offsets.kind_byte())).collect();
        assert_eq!(left, [("а", 1), ("группа", 0), ("а", 2), ("лишний", 1)], "одноимённый морф другого вида остался");
        assert_eq!(pmx.morphs[0].offsets, MorphOffsets::Vertex(vec![row(0, 3.0), row(1, 3.0)]), "смещения одной вершины сложились");
        assert_eq!(pmx.morphs[1].offsets, MorphOffsets::Group(vec![GroupOffset { morph: 0, ratio: 0.5 }]));
        assert_eq!(pmx.display_frames[1].items, vec![FrameItem::Morph(0)]);

        // Морфы без рамки попадают в «表情».
        assert_eq!(frame_missing_morphs(&mut pmx), 3);
        assert_eq!(pmx.display_frames[1].items.len(), 4);
        assert_eq!(frame_missing_morphs(&mut pmx), 0);
    }
}
