//! Действия меню PMX Editor, которых нет среди остальных операций: те же
//! правила и те же числа, чтобы привычный пункт давал привычный итог.

use std::collections::{BTreeSet, HashMap, HashSet};

use glam::{Mat3, Vec3};

use super::*;
use crate::morphs::combine;
use crate::places::{Kept, Places};
use crate::transform::matrix_euler;
use crate::weights;

// ───────────────────────────── списки ─────────────────────────────

/// Свободное имя: «Новая кость1», «Новая кость2»…
pub fn fresh<'a>(base: &str, names: impl Iterator<Item = &'a str>) -> String {
    let have: HashSet<&str> = names.collect();
    (1..).map(|n| format!("{base}{n}")).find(|name| !have.contains(name.as_str())).unwrap_or_default()
}

/// Добавить новый объект с теми же значениями, с какими его создаёт PMX Editor. `base` — имя без
/// номера; у рамки номера нет. Английское имя пустое.
pub fn add(pmx: &mut Pmx, list: List, at: usize, base: &str) -> Option<usize> {
    let name = match list {
        List::Bones => fresh(base, pmx.bones.iter().map(|b| b.name.as_str())),
        List::Morphs => fresh(base, pmx.morphs.iter().map(|m| m.name.as_str())),
        List::Bodies => fresh(base, pmx.rigid_bodies.iter().map(|b| b.name.as_str())),
        List::Joints => fresh(base, pmx.joints.iter().map(|j| j.name.as_str())),
        List::SoftBodies => fresh(base, pmx.soft_bodies.iter().map(|b| b.name.as_str())),
        List::Textures | List::Materials | List::Frames => base.to_owned(),
    };
    let at = if list == List::Bones { keep_root(pmx, |p| super::add(p, list, at, None)) } else { super::add(pmx, list, at, None) }?;
    match list {
        List::Bones => pmx.bones[at] = Bone { name, ik: Ik { limit_angle: 1.0, ..Ik::default() }, ..Bone::default() },
        List::Morphs => (pmx.morphs[at].name, pmx.morphs[at].name_en) = (name, String::new()),
        List::Frames => pmx.display_frames[at] = DisplayFrame { name, ..DisplayFrame::default() },
        List::Bodies => {
            let bone = if pmx.bones.is_empty() { NONE } else { 0 };
            pmx.rigid_bodies[at] = RigidBody { name, bone, size: [2.0; 3], ..RigidBody::default() };
        }
        List::Joints => pmx.joints[at] = Joint { name, ..Joint::default() },
        List::SoftBodies => {
            pmx.soft_bodies[at] = SoftBody { name, ..crate::softbody::fresh() };
        }
        List::Textures | List::Materials => {}
    }
    Some(at)
}

/// Передвинуть кости блоком, как [`super::move_block`]. Рамка «Root» остаётся на первой кости.
pub fn move_bones(pmx: &mut Pmx, indices: &[usize], up: bool, edge: bool) -> Option<Remap> {
    keep_root(pmx, |p| super::move_block(p, List::Bones, indices, up, edge))
}

/// Правка порядка костей, после которой запись рамки «Root» о первой кости по-прежнему о первой, какая бы кость
/// там ни встала. Если новая первая уже стояла в этой рамке, записи меняются местами.
fn keep_root<T>(pmx: &mut Pmx, edit: impl FnOnce(&mut Pmx) -> T) -> T {
    let root = pmx.display_frames.iter().position(|f| f.special && f.name == crate::frames::ROOT_NAME);
    let first = root.and_then(|f| Some((f, pmx.display_frames[f].items.iter().position(|i| *i == FrameItem::Bone(0))?)));
    let done = edit(pmx);
    if let Some((frame, item)) = first {
        let items = &mut pmx.display_frames[frame].items;
        let moved = std::mem::replace(&mut items[item], FrameItem::Bone(0));
        if let Some(twin) = (0..items.len()).find(|i| *i != item && items[*i] == FrameItem::Bone(0)) {
            items[twin] = moved;
        }
    }
    done
}

/// Передвинуть рамки блоком, как [`super::move_block`]. Ничего не двигается, если среди выбранных или рядом
/// с ними в сторону движения есть системная. Первые две рамки остаются первыми, кроме случая, когда одна
/// рамка меняется местами с соседней.
pub fn move_frames(pmx: &mut Pmx, indices: &[usize], up: bool, edge: bool) -> Option<Remap> {
    let len = pmx.display_frames.len();
    let system = |i: usize| pmx.display_frames.get(i).is_some_and(|f| f.special);
    let beside = |i: usize| if up { i.checked_sub(1) } else { Some(i + 1) };
    if indices.iter().any(|i| system(*i) || beside(*i).is_some_and(system)) {
        return None;
    }
    let mut order = super::block_order(len, indices, up, edge)?;
    if edge || indices.len() > 1 {
        order.retain(|i| *i > 1);
        order.splice(0..0, 0..len.min(2));
    }
    super::rearrange(pmx, List::Frames, &order)
}

/// Удалить объекты, оставив то, что на них ссылалось: у соединений, анкеров и строк морфов
/// ссылка становится пустой.
pub fn remove(pmx: &mut Pmx, list: List, indices: &[usize]) -> (Remap, Removal) {
    let gone = Remap::removal(list.len(pmx), indices);
    let drop = |reference: &mut i32| {
        if usize::try_from(*reference).is_ok_and(|i| gone.is_removed(i)) {
            *reference = NONE;
        }
    };
    match list {
        List::Bones => return (remove_bones(pmx, &gone, indices), Removal::default()),
        List::Bodies => {
            pmx.joints.iter_mut().for_each(|j| [&mut j.body_a, &mut j.body_b].into_iter().for_each(drop));
            pmx.soft_bodies.iter_mut().flat_map(|s| &mut s.anchors).for_each(|a| drop(&mut a.rigid_body));
            for morph in &mut pmx.morphs {
                if let MorphOffsets::Impulse(rows) = &mut morph.offsets {
                    rows.iter_mut().for_each(|r| drop(&mut r.rigid_body));
                }
            }
        }
        List::Morphs => {
            for morph in &mut pmx.morphs {
                if let MorphOffsets::Group(rows) | MorphOffsets::Flip(rows) = &mut morph.offsets {
                    rows.iter_mut().for_each(|r| drop(&mut r.morph));
                }
            }
        }
        _ => {}
    }
    super::remove(pmx, list, indices)
}

/// Вес и потомки удалённой кости переходят к ближайшему уцелевшему предку, её тела остаются без кости, а
/// наследование — у той, от которой наследовала она сама. Вес кости без предка получает предыдущая в списке, а если
/// и её нет — первая. (PMX Editor отдавал предыдущей всё, даже чужой, а вес первых костей терял: это его ошибка.)
/// Потом нормируются веса всех вершин. Опустевший список получает начальную кость, опустевшая рамка «Root» — первую.
fn remove_bones(pmx: &mut Pmx, gone: &Remap, indices: &[usize]) -> Remap {
    let removed = |bone: i32| usize::try_from(bone).is_ok_and(|i| gone.is_removed(i));
    let heirs = super::bone_heirs(pmx, gone);
    let previous = |bone: i32| (0..bone as usize).rev().find(|i| !gone.is_removed(*i));
    for bone in pmx.vertices.iter_mut().flat_map(|v| super::skinning_bones(&mut v.skinning)) {
        if removed(*bone) && heirs[*bone as usize] == NONE {
            *bone = previous(*bone).map_or(*bone, |i| i as i32);
        }
    }
    for index in 0..pmx.bones.len() {
        let source = pmx.bones[index].inherit_parent;
        if removed(source) {
            let next = pmx.bones[source as usize].inherit_parent;
            let lost = next < 0 || removed(next) || next as usize == index;
            pmx.bones[index].inherit_parent = if lost { NONE } else { next };
        }
    }
    pmx.rigid_bodies.iter_mut().filter(|b| removed(b.bone)).for_each(|b| b.bone = NONE);
    let before = pmx.bones.len();
    let map = super::remove_bones(pmx, indices);
    if map.new_len() == before {
        return map;
    }
    if pmx.bones.is_empty() {
        let flags = Bone::default().flags | BoneFlags::MOVABLE;
        pmx.bones.push(Bone { name: "センター".to_owned(), name_en: "center".to_owned(), flags, ..Bone::default() });
        pmx.vertices.iter_mut().for_each(|v| v.skinning = Skinning::Bdef1 { bone: 0 });
    }
    pmx.bones.iter_mut().filter(|b| b.flags.contains(BoneFlags::IK)).for_each(|b| b.ik.links.retain(|l| l.bone >= 0));
    normalize_weights(pmx, false, &mut Kept::default());
    fill_root(pmx);
    map
}

/// Опустевшая рамка «Root» получает первую кость.
fn fill_root(pmx: &mut Pmx) {
    let root = pmx.display_frames.iter_mut().find(|f| f.special && f.name == crate::frames::ROOT_NAME);
    if let Some(root) = root.filter(|f| f.items.is_empty() && !pmx.bones.is_empty()) {
        root.items.push(FrameItem::Bone(0));
    }
}

/// Уборка PMX Editor после удаления и слияния вершин и после «Исключить»: уходят материалы без граней со своими
/// мягкими телами, строки морфов, которые ни на что не указывают, и морфы без строк — в том числе пустые ещё до
/// правки. Возвращает, куда попали материалы и морфы.
pub fn drop_empty(pmx: &mut Pmx) -> (Remap, Remap) {
    let hollow: Vec<usize> = super::material_ranges(pmx).iter().enumerate().filter(|(_, r)| r.is_empty()).map(|(i, _)| i).collect();
    pmx.soft_bodies.retain(|s| !usize::try_from(s.material).is_ok_and(|m| hollow.contains(&m)));
    let (materials, _) = super::remove(pmx, List::Materials, &hollow);

    let [vertices, bones, bodies, count] = [pmx.vertices.len(), pmx.bones.len(), pmx.rigid_bodies.len(), pmx.materials.len()];
    let known = |index: i32, len: usize| usize::try_from(index).is_ok_and(|i| i < len);
    for morph in &mut pmx.morphs {
        match &mut morph.offsets {
            MorphOffsets::Vertex(rows) => rows.retain(|r| (r.vertex as usize) < vertices),
            MorphOffsets::Uv { offsets, .. } => offsets.retain(|r| (r.vertex as usize) < vertices),
            MorphOffsets::Bone(rows) => rows.retain(|r| known(r.bone, bones)),
            MorphOffsets::Impulse(rows) => rows.retain(|r| known(r.rigid_body, bodies)),
            // −1 — все материалы сразу.
            MorphOffsets::Material(rows) => rows.retain(|r| r.material == NONE || known(r.material, count)),
            MorphOffsets::Group(_) | MorphOffsets::Flip(_) => {}
        }
    }
    let empty = |pmx: &Pmx| -> Vec<usize> { (0..pmx.morphs.len()).filter(|i| pmx.morphs[*i].offsets.is_empty()).collect() };
    let first = empty(pmx);
    let (morphs, _) = super::remove(pmx, List::Morphs, &first);

    // Группы смотрят только на морфы, ушедшие до них: группа из одной опустевшей группы остаётся.
    let left = pmx.morphs.len();
    for morph in &mut pmx.morphs {
        if let MorphOffsets::Group(rows) | MorphOffsets::Flip(rows) = &mut morph.offsets {
            rows.retain(|r| known(r.morph, left));
        }
    }
    let groups = empty(pmx);
    let (rest, _) = remove(pmx, List::Morphs, &groups);
    fill_root(pmx);
    (materials, morphs.then(&rest))
}

// ───────────────────────────── кости ─────────────────────────────

/// Скрыть концевые кости «…先»; хвост скрытой кости больше не ведёт к другой, а смещение остаётся.
/// Носки ног «つま先» — обычные кости, их не трогают: это обещал и PMX Editor, но искал по переведённым именам.
/// Возвращает, сколько костей изменилось.
pub fn hide_tips(pmx: &mut Pmx) -> usize {
    let mut hidden = 0;
    for bone in pmx.bones.iter_mut().filter(|b| b.name.ends_with('先') && !b.name.ends_with("つま先")) {
        let before = (bone.flags, bone.tail_bone);
        bone.flags.set(BoneFlags::VISIBLE, false);
        if bone.flags.contains(BoneFlags::TAIL_IS_BONE) {
            bone.tail_bone = NONE;
        }
        hidden += usize::from(before != (bone.flags, bone.tail_bone));
    }
    hidden
}

/// Вернуть смещениям хвостов концевые кости: каждая кость, чей хвост задан
/// смещением, получает в конце списка скрытую кость с её именем и добавкой `ending`.
pub fn offsets_to_tips(pmx: &mut Pmx, ending: &str) -> usize {
    let before = pmx.bones.len();
    for index in 0..before {
        let bone = &pmx.bones[index];
        if bone.flags.contains(BoneFlags::TAIL_IS_BONE) || bone.tail_offset == [0.0; 3] {
            continue;
        }
        let tip = Bone {
            name: format!("{}{ending}", bone.name),
            parent: index as i32,
            position: (Vec3::from(bone.position) + Vec3::from(bone.tail_offset)).into(),
            flags: BoneFlags::ROTATABLE | BoneFlags::ENABLED,
            ..Bone::default()
        };
        let at = pmx.bones.len() as i32;
        pmx.bones[index].flags.set(BoneFlags::TAIL_IS_BONE, true);
        pmx.bones[index].tail_bone = at;
        pmx.bones.push(tip);
    }
    pmx.bones.len() - before
}

/// Заменить смещением хвоста все скрытые кости «…先», которые не нужны другим костям ни как родитель,
/// ни как источник наследования, ни для IK. Вершины, тела и морфы их не удерживают.
/// Возвращает, сколько костей удалено.
pub fn tips_to_offsets(pmx: &mut Pmx) -> usize {
    let links = |b: &Bone| b.ik.links.iter().map(|l| l.bone).collect::<Vec<_>>();
    let needed: HashSet<i32> =
        pmx.bones.iter().flat_map(|b| [b.parent, b.inherit_parent, b.ik.target].into_iter().chain(links(b))).collect();
    let is_tip =
        |(i, b): &(usize, &Bone)| b.name.ends_with('先') && !b.flags.contains(BoneFlags::VISIBLE) && !needed.contains(&(*i as i32));
    let tips: Vec<usize> = pmx.bones.iter().enumerate().filter(is_tip).map(|(i, _)| i).collect();
    let places: HashMap<i32, Vec3> = tips.iter().map(|i| (*i as i32, pmx.bones[*i].position.into())).collect();
    for bone in pmx.bones.iter_mut().filter(|b| b.flags.contains(BoneFlags::TAIL_IS_BONE)) {
        if let Some(tip) = places.get(&bone.tail_bone) {
            bone.tail_offset = (*tip - Vec3::from(bone.position)).into();
            bone.flags.set(BoneFlags::TAIL_IS_BONE, false);
            bone.tail_bone = NONE;
        }
    }
    if !tips.is_empty() {
        remove(pmx, List::Bones, &tips);
    }
    tips.len()
}

/// Переставить кости в том порядке, в каком MMD их считает, и свести все уровни
/// вычисления к одному. Возвращает, сколько костей сменило место.
pub fn flatten_layers(pmx: &mut Pmx) -> usize {
    let len = pmx.bones.len();
    let mut order: Vec<usize> = (0..len).collect();
    order.sort_by_key(|i| (pmx.bones[*i].flags.contains(BoneFlags::AFTER_PHYSICS), pmx.bones[*i].layer));
    let moved = order.iter().enumerate().filter(|(new, old)| new != *old).count();
    if moved > 0 {
        let map = Remap::reorder(len, &order);
        retarget(pmx, List::Bones, &map);
        apply(pmx, List::Bones, &map);
    }
    pmx.bones.iter_mut().for_each(|b| b.layer = 0);
    moved
}

/// Поднять уровень каждой кости до наибольшего среди её предков. Если чьи-то родители замкнуты в круг, не меняется ничего.
pub fn raise_layers(pmx: &mut Pmx) {
    let len = pmx.bones.len();
    let mut layers = Vec::with_capacity(len);
    for bone in &pmx.bones {
        let (mut layer, mut at, mut steps) = (bone.layer, bone, 0);
        while let Some(parent) = usize::try_from(at.parent).ok().and_then(|i| pmx.bones.get(i)) {
            steps += 1;
            if steps > len {
                return;
            }
            (layer, at) = (layer.max(parent.layer), parent);
        }
        layers.push(layer);
    }
    pmx.bones.iter_mut().zip(layers).for_each(|(bone, layer)| bone.layer = layer);
}

/// Вставить общую родительскую кость `name` первой, даже если такая уже есть. Рамки не меняются.
pub fn insert_master(pmx: &mut Pmx, name: &str) {
    retarget(pmx, List::Bones, &Remap::insertion(pmx.bones.len(), 0));
    pmx.bones.iter_mut().filter(|b| b.parent == NONE).for_each(|b| b.parent = 0);
    let flags = BoneFlags::ROTATABLE | BoneFlags::MOVABLE | BoneFlags::VISIBLE | BoneFlags::ENABLED | BoneFlags::TAIL_IS_BONE;
    let tail_bone = if pmx.bones.is_empty() { NONE } else { 1 };
    pmx.bones.insert(0, Bone { name: name.to_owned(), flags, tail_bone, ..Bone::default() });
}

/// Рамка «表情»: каждый морф ровно один раз. Возвращает, сколько записей убрано и добавлено.
pub fn tidy_morph_frame(pmx: &mut Pmx) -> (usize, usize) {
    let count = pmx.morphs.len() as i32;
    let Some(frame) = pmx.display_frames.iter_mut().find(|f| f.special && f.name == crate::frames::EXP_NAME) else { return (0, 0) };
    let before = frame.items.len();
    let mut seen = HashSet::new();
    frame.items.retain(|item| !matches!(item, FrameItem::Morph(m) if !seen.insert(*m)));
    let kept = frame.items.len();
    frame.items.extend((0..count).filter(|m| !seen.contains(m)).map(FrameItem::Morph));
    (before - kept, frame.items.len() - kept)
}

/// Кости, стоящие в списке раньше своего родителя на том же уровне
/// вычисления: MMD считает их с запаздыванием на кадр.
pub fn bones_before_parent(pmx: &Pmx) -> Vec<usize> {
    let late = |i: usize, b: &Bone| {
        usize::try_from(b.parent)
            .ok()
            .and_then(|p| Some((p, pmx.bones.get(p)?)))
            .is_some_and(|(p, parent)| (parent.layer, p) > (b.layer, i))
    };
    pmx.bones.iter().enumerate().filter(|(i, b)| late(*i, b)).map(|(i, _)| i).collect()
}

/// Копия кости сразу после неё, под тем же именем.
pub fn copy_bone(pmx: &mut Pmx, index: usize) -> Option<usize> {
    let name = pmx.bones.get(index)?.name.clone();
    let at = duplicate(pmx, List::Bones, index)?;
    pmx.bones[at].name = name;
    Some(at)
}

/// Копия кости в конце списка, без сдвига номеров.
pub fn copy_bone_to_end(pmx: &mut Pmx, index: usize) -> Option<usize> {
    let copy = pmx.bones.get(index)?.clone();
    pmx.bones.push(copy);
    Some(pmx.bones.len() - 1)
}

/// Продолжить цепочку: сразу после кости встаёт её копия-потомок «+имя». Если хвост кости вёл к
/// другой кости, теперь он ведёт к копии, а у копии — к кости, следующей за прежней.
pub fn link_bone(pmx: &mut Pmx, index: usize) -> Option<usize> {
    if index >= pmx.bones.len() {
        return None;
    }
    let chained = pmx.bones[index].flags.contains(BoneFlags::TAIL_IS_BONE);
    let tail = pmx.bones[index].tail_bone.saturating_add(1);
    let at = make_room(pmx, List::Bones, index + 1);
    let mut next = pmx.bones[index].clone();
    next.name.insert(0, '+');
    next.parent = index as i32;
    if chained {
        next.tail_bone = if usize::try_from(tail).is_ok_and(|t| t <= pmx.bones.len()) { tail } else { NONE };
        pmx.bones[index].tail_bone = at as i32;
    }
    pmx.bones.insert(at, next);
    Some(at)
}

/// Копии морфов. Имя у копии прежнее. Копия одного морфа встаёт сразу после него, а в рамках — после
/// каждой его записи; копии нескольких — в конец списка и рамок. Возвращает номера копий.
pub fn duplicate_morphs(pmx: &mut Pmx, morphs: &[usize]) -> Vec<usize> {
    let count = pmx.morphs.len();
    let chosen: Vec<usize> = morphs.iter().copied().collect::<BTreeSet<_>>().into_iter().filter(|m| *m < count).collect();
    let (copies, last) = match chosen[..] {
        [] => return Vec::new(),
        [one] => (HashMap::from([(one as i32, make_room(pmx, List::Morphs, one + 1))]), false),
        _ => (chosen.iter().zip(count..).map(|(m, at)| (*m as i32, at)).collect(), true),
    };
    let mut made: Vec<usize> = copies.values().copied().collect();
    made.sort_unstable();
    for (m, at) in chosen.iter().zip(&made) {
        let copy = pmx.morphs[*m].clone();
        pmx.morphs.insert(*at, copy);
    }
    for frame in &mut pmx.display_frames {
        let mut items = Vec::with_capacity(frame.items.len());
        let mut tail = Vec::new();
        for item in &frame.items {
            items.push(*item);
            let copy = if let FrameItem::Morph(m) = item { copies.get(m) } else { None };
            let to = if last { &mut tail } else { &mut items };
            to.extend(copy.map(|at| FrameItem::Morph(*at as i32)));
        }
        items.append(&mut tail);
        frame.items = items;
    }
    made
}

/// Собрать морфы в новый групповой морф или переключатель в конце списка, вне рамок. Группы в группу
/// не берутся, в переключатель берётся всё. `base` — имя без номера.
pub fn group_morphs(pmx: &mut Pmx, morphs: &[usize], flip: bool, base: &str) -> Option<usize> {
    let takes = |m: &usize| pmx.morphs.get(*m).is_some_and(|m| flip || !matches!(m.offsets, MorphOffsets::Group(_)));
    let rows: Vec<GroupOffset> = morphs.iter().filter(|m| takes(m)).map(|m| GroupOffset { morph: *m as i32, ratio: 1.0 }).collect();
    if rows.is_empty() {
        return None;
    }
    let at = add(pmx, List::Morphs, pmx.morphs.len(), base)?;
    pmx.morphs[at].offsets = if flip { MorphOffsets::Flip(rows) } else { MorphOffsets::Group(rows) };
    Some(at)
}

/// Добавить в морф строку, какой её создаёт PMX Editor: указывает на первый объект, а у
/// материального морфа — на все материалы.
pub fn add_offset(pmx: &mut Pmx, morph: usize) -> Option<usize> {
    let row = crate::morphs::add_row(pmx, morph)?;
    match &mut pmx.morphs[morph].offsets {
        MorphOffsets::Group(rows) | MorphOffsets::Flip(rows) => rows[row].morph = 0,
        MorphOffsets::Bone(rows) => rows[row].bone = 0,
        MorphOffsets::Impulse(rows) => rows[row].rigid_body = 0,
        MorphOffsets::Vertex(_) | MorphOffsets::Uv { .. } | MorphOffsets::Material(_) => {}
    }
    Some(row)
}

/// Модель из файла X такой, какой её открывал PMX Editor: материалы без граней пропадают, у остальных сняты все
/// признаки, а у материала без картинок стоит режим сферы «умножение»; хвост первой кости без смещения. Имена материалов оригинал тоже не сохранял — `name`.
pub fn plain_x(pmx: &mut Pmx, name: impl Fn(usize) -> String) {
    pmx.materials.retain(|m| m.index_count > 0);
    if let [bone] = pmx.bones.as_mut_slice() {
        bone.tail_offset = [0.0; 3];
    }
    super::remove_unused_textures(pmx);
    for (n, material) in pmx.materials.iter_mut().enumerate() {
        (material.name, material.flags) = (name(n + 1), MaterialFlags::empty());
        if material.texture == NONE && material.sphere == NONE {
            material.sphere_mode = SphereMode::Multiply;
        }
    }
}

/// У кости, которая ещё не была IK, предельный угол равен одному радиану, а повторов нет.
pub fn fresh_ik(bone: &mut Bone) {
    if bone.ik == Ik::default() {
        bone.ik.limit_angle = 1.0;
    }
}

/// Пределы звеньев IK по точному имени кости. Без своего списка это два колена: они гнутся только назад.
#[derive(Clone, Debug, PartialEq)]
pub struct IkLimits(HashMap<String, IkLimit>);

impl Default for IkLimits {
    fn default() -> Self {
        let limit = IkLimit { lower: [-180f32.to_radians(), 0.0, 0.0], upper: [-0.5f32.to_radians(), 0.0, 0.0] };
        Self(["左ひざ", "右ひざ"].map(|name| (name.to_owned(), limit)).into())
    }
}

impl IkLimits {
    /// Строки `имя,от X,до X,от Y,до Y,от Z,до Z` в градусах, как в `IKLimit.txt` старого редактора. Из строк
    /// с одним именем верна первая, вместо непонятного числа стоит ноль, остальные строки пропускаются.
    pub fn parse(text: &str) -> Self {
        let mut limits = HashMap::new();
        for line in text.lines().filter(|line| !line.starts_with(';')) {
            let words: Vec<&str> = line.split(',').collect();
            let [name, rest @ ..] = &words[..] else { continue };
            let Ok(ends) = <[&str; 6]>::try_from(rest) else { continue };
            let [x0, x1, y0, y1, z0, z1] =
                ends.map(|n| n.trim().parse::<f32>().ok().filter(|v| v.is_finite()).unwrap_or_default().to_radians());
            limits.entry((*name).to_owned()).or_insert(IkLimit { lower: [x0, y0, z0], upper: [x1, y1, z1] });
        }
        Self(limits)
    }

    pub fn of(&self, name: &str) -> Option<IkLimit> {
        self.0.get(name).copied()
    }

    /// Поставить эти пределы всем звеньям модели вместо прежних.
    pub fn apply(&self, pmx: &mut Pmx) {
        self.lay(pmx, false);
    }

    /// Поставить их только звеньям без предела.
    pub fn fill(&self, pmx: &mut Pmx) {
        self.lay(pmx, true);
    }

    fn lay(&self, pmx: &mut Pmx, keep: bool) {
        let own: Vec<Option<IkLimit>> = pmx.bones.iter().map(|b| self.of(&b.name)).collect();
        for link in pmx.bones.iter_mut().flat_map(|b| &mut b.ik.links).filter(|l| !keep || l.limit.is_none()) {
            link.limit = usize::try_from(link.bone).ok().and_then(|i| own.get(i).copied().flatten());
        }
    }
}

/// Собрать цепочку кости IK из выбранных: видимая кость, ближайшая к ней, —
/// цель, остальные видимые — звенья, от больших номеров к меньшим. Прежняя цепочка стирается.
pub fn gather_ik(pmx: &mut Pmx, ik: usize, bones: &[usize], limits: &IkLimits) -> bool {
    let Some(place) = pmx.bones.get(ik).map(|b| Vec3::from(b.position)) else { return false };
    let shown = |b: &usize| *b != ik && pmx.bones.get(*b).is_some_and(|b| b.flags.contains(BoneFlags::VISIBLE));
    let mut links: Vec<usize> = bones.iter().copied().filter(shown).collect();
    let far = |b: usize| Vec3::from(pmx.bones[b].position).distance_squared(place);
    let Some(target) = links.iter().copied().min_by(|a, b| far(*a).total_cmp(&far(*b))) else { return false };
    links.retain(|b| *b != target);
    links.sort_unstable_by(|a, b| b.cmp(a));
    let chain = Ik {
        target: target as i32,
        loop_count: 2 * links.len() as i32,
        limit_angle: (90.0 / links.len().max(1) as f32).to_radians(),
        links: links.iter().map(|b| IkLink { bone: *b as i32, limit: limits.of(&pmx.bones[*b].name) }).collect(),
    };
    pmx.bones[ik].ik = chain;
    true
}

/// Направление кости длиной 1: к хвосту, а если кости-хвоста в модели нет — по записанному
/// смещению. `None`, если направления нет.
pub fn direction(pmx: &Pmx, index: usize) -> Option<[f32; 3]> {
    let bone = pmx.bones.get(index)?;
    let tail = usize::try_from(bone.tail_bone).ok().filter(|_| bone.flags.contains(BoneFlags::TAIL_IS_BONE));
    let way = match tail.and_then(|t| pmx.bones.get(t)) {
        Some(tail) => Vec3::from(tail.position) - Vec3::from(bone.position),
        None => bone.tail_offset.into(),
    };
    way.try_normalize().map(Into::into)
}

/// Начало и конец кости; одинаковы, если хвоста нет.
fn axis(pmx: &Pmx, index: usize) -> Option<(Vec3, Vec3)> {
    let bone = pmx.bones.get(index)?;
    let from = Vec3::from(bone.position);
    let to = if bone.flags.contains(BoneFlags::TAIL_IS_BONE) {
        usize::try_from(bone.tail_bone).ok().and_then(|t| pmx.bones.get(t)).map_or(from, |t| t.position.into())
    } else {
        from + Vec3::from(bone.tail_offset)
    };
    Some((from, to))
}

/// Закрепить ось вращения вдоль кости. Кость без направления пропускается: PMX Editor закреплял
/// и её, с нулевой осью.
pub fn fix_axis(pmx: &mut Pmx, bones: &[usize]) -> usize {
    let mut done = 0;
    for &index in bones {
        let Some(axis) = direction(pmx, index) else { continue };
        let bone = &mut pmx.bones[index];
        bone.fixed_axis = axis;
        bone.flags.set(BoneFlags::FIXED_AXIS, true);
        done += 1;
    }
    done
}

/// Объекты, которые названы так же, как стоящий раньше: пары «повтор, первый». Безымянные друг другу
/// не повторы, хотя PMX Editor сливал и их.
fn repeats<'a>(names: impl Iterator<Item = &'a str>) -> Vec<(usize, usize)> {
    let mut first = HashMap::new();
    let named = names.enumerate().filter(|(_, name)| !name.is_empty());
    named.map(|(n, name)| (n, *first.entry(name).or_insert(n))).filter(|(n, first)| n != first).collect()
}

/// Объединить одноимённые кости. Из рамок удалённые пропадают:
/// первая кость остаётся только там, где стояла сама.
pub fn merge_same_name_bones(pmx: &mut Pmx) -> usize {
    let extra: HashSet<i32> = repeats(pmx.bones.iter().map(|b| b.name.as_str())).iter().map(|(n, _)| *n as i32).collect();
    for frame in &mut pmx.display_frames {
        frame.items.retain(|item| !matches!(item, FrameItem::Bone(b) if extra.contains(b)));
    }
    batch::merge_same_name_bones(pmx)
}

/// Присоединить каждый морф к первому с тем же именем, если они одного вида.
/// Смещения складываются, только строки морфов переключения идут подряд. Из рамок и групп
/// присоединённые пропадают. Возвращает их число.
pub fn merge_same_name_morphs(pmx: &mut Pmx) -> usize {
    let mut joined = 0;
    // С конца: номера тех, до кого очередь не дошла, не меняются.
    for (extra, first) in repeats(pmx.morphs.iter().map(|m| m.name.as_str())).into_iter().rev() {
        if let MorphOffsets::Flip(more) = &pmx.morphs[extra].offsets {
            let more = more.clone();
            let MorphOffsets::Flip(rows) = &mut pmx.morphs[first].offsets else { continue };
            rows.extend(more);
            super::remove(pmx, List::Morphs, &[extra]);
            joined += 1;
        } else {
            joined += combine::join(pmx, &[first, extra], true);
        }
    }
    joined
}

// ───────────────────────────── тела и соединения ─────────────────────────────

/// Шар или коробка вокруг вершин. Шар достаёт до самой дальней из них, а кость у тела — первая в модели.
pub fn body_around(pmx: &mut Pmx, vertices: &[usize], shape: BodyShape) -> Option<usize> {
    let (low, high) = skeleton::bounds(pmx, vertices)?;
    let middle = (low + high) * 0.5;
    let size = if shape == BodyShape::Box {
        (high - middle).into()
    } else {
        let places = vertices.iter().filter_map(|v| pmx.vertices.get(*v)).map(|v| Vec3::from(v.position));
        // Остальные два числа у шара не действуют, но в полях видны.
        [places.map(|p| p.distance(middle)).fold(0.0, f32::max), 2.0, 2.0]
    };
    let bone = if pmx.bones.is_empty() { NONE } else { 0 };
    pmx.rigid_bodies.push(RigidBody { bone, shape, size, position: middle.into(), ..RigidBody::default() });
    Some(pmx.rigid_bodies.len() - 1)
}

/// Тело на каждую кость: капсула от начала до конца, толщиной в пятую часть
/// длины, а у кости без хвоста — шар радиуса 1.
pub fn base_bodies(pmx: &mut Pmx, bones: &[usize], mode: BodyMode) -> Vec<usize> {
    let first = pmx.rigid_bodies.len();
    for &index in bones {
        let Some((from, to)) = axis(pmx, index) else { continue };
        let (length, bone) = ((to - from).length(), &pmx.bones[index]);
        let mut body =
            RigidBody { name: bone.name.clone(), name_en: bone.name_en.clone(), bone: index as i32, mode, ..RigidBody::default() };
        if length > 1e-5 {
            // Ось тела смотрит вверх, даже если кость ведёт вниз.
            let y = (to - from) / length * if to.y < from.y { -1.0 } else { 1.0 };
            let x = y.cross(Vec3::Z).try_normalize().unwrap_or(Vec3::X);
            body.shape = BodyShape::Capsule;
            body.size = [length * 0.2, length, 0.0];
            body.position = ((from + to) * 0.5).into();
            body.rotation = matrix_euler(Mat3::from_cols(x, y, x.cross(y)));
        } else {
            body.shape = BodyShape::Sphere;
            body.size = [1.0, 0.0, 0.0];
            body.position = from.into();
        }
        pmx.rigid_bodies.push(body);
    }
    (first..pmx.rigid_bodies.len()).collect()
}

/// Соединение в начале каждой кости, ±10° по всем осям, пока без тел.
pub fn base_joints(pmx: &mut Pmx, bones: &[usize]) -> Vec<usize> {
    let first = pmx.joints.len();
    let limit = 10f32.to_radians();
    for bone in bones.iter().filter_map(|b| pmx.bones.get(*b)) {
        pmx.joints.push(Joint {
            name: bone.name.clone(),
            name_en: bone.name_en.clone(),
            position: bone.position,
            angular_lower: [-limit; 3],
            angular_upper: [limit; 3],
            ..Joint::default()
        });
    }
    (first..pmx.joints.len()).collect()
}

/// Тела по физике и соединения; соединение связывает тело кости с телом её
/// родителя, если тот тоже в списке.
pub fn base_chain(pmx: &mut Pmx, bones: &[usize]) -> (Vec<usize>, Vec<usize>) {
    let bones: Vec<usize> = bones.iter().copied().filter(|b| *b < pmx.bones.len()).collect();
    let bodies = base_bodies(pmx, &bones, BodyMode::Dynamic);
    let joints = base_joints(pmx, &bones);
    let of_bone: HashMap<i32, usize> = bones.iter().map(|b| *b as i32).zip(bodies.iter().copied()).collect();
    for ((bone, body), joint) in bones.iter().zip(&bodies).zip(&joints) {
        if let Some(parent) = of_bone.get(&pmx.bones[*bone].parent) {
            (pmx.joints[*joint].body_a, pmx.joints[*joint].body_b) = (*parent as i32, *body as i32);
        }
    }
    (bodies, joints)
}

// ───────────────────────────── материалы и грани ─────────────────────────────

/// Объединить схожие материалы: цвета расходятся меньше чем на `step`, остальное, заметка
/// тоже, совпадает точно. Вид наложения сферы PMX Editor сравнить забывал, и материал менял вид.
/// Строки морфов исчезнувших материалов переходят на оставшийся. Возвращает число удалённых.
pub fn merge_similar_materials(pmx: &mut Pmx, step: f32) -> usize {
    fn path(pmx: &Pmx, n: i32) -> &str {
        usize::try_from(n).ok().and_then(|n| pmx.textures.get(n)).map_or("", String::as_str)
    }
    // Общий toon и текстура с именем его файла — одно и то же.
    let toon = |pmx: &Pmx, toon: &Toon| match toon {
        Toon::Shared(n) => (Some(*n), String::new()),
        Toon::Texture(n) => match material::shared_toon(path(pmx, *n)) {
            Some(n) => (Some(n), String::new()),
            None => (None, path(pmx, *n).to_owned()),
        },
    };
    let close = |x: &[f32], y: &[f32]| x.iter().zip(y).all(|(x, y)| (x - y).abs() < step);
    batch::merge_materials(pmx, |pmx, a, b| {
        close(&a.diffuse, &b.diffuse)
            && close(&a.specular, &b.specular)
            && close(&a.ambient, &b.ambient)
            && close(&a.edge_color, &b.edge_color)
            && (a.specular_power, a.edge_size, a.flags) == (b.specular_power, b.edge_size, b.flags)
            && path(pmx, a.texture) == path(pmx, b.texture)
            && path(pmx, a.sphere) == path(pmx, b.sphere)
            && (a.sphere_mode == b.sphere_mode || path(pmx, a.sphere).is_empty())
            && toon(pmx, &a.toon) == toon(pmx, &b.toon)
            && a.memo == b.memo
    })
}

fn corners(pmx: &Pmx, start: usize) -> [u32; 3] {
    [pmx.faces[start], pmx.faces[start + 1], pmx.faces[start + 2]]
}

/// Из граней `among` — те, что повторяют более раннюю: те же вершины в том же
/// порядке обхода. С `same_material` сравниваются только грани одного материала.
pub fn repeated_faces(pmx: &Pmx, among: &[usize], same_material: bool) -> Vec<usize> {
    let all = mesh::triangles(pmx);
    let mut seen = HashSet::new();
    let numbers: BTreeSet<usize> = among.iter().copied().collect();
    let mut repeats = Vec::new();
    for number in numbers {
        let Some(triangle) = all.get(number) else { continue };
        let mut key = corners(pmx, triangle.start);
        // С какой вершины начат обход, неважно.
        let least = (0..3).min_by_key(|k| key[*k]).unwrap_or(0);
        key.rotate_left(least);
        if !seen.insert((key, triangle.material.filter(|_| same_material))) {
            repeats.push(number);
        }
    }
    repeats
}

/// Из граней `among` — дефектные: угол не указывает на вершину или повторяется.
/// Площадь не важна. У материалов, которые рисуются одними линиями или точками,
/// повтор — дело обычное.
pub fn bad_faces(pmx: &Pmx, among: &[usize]) -> Vec<usize> {
    let all = mesh::triangles(pmx);
    let bad = |n: &usize| {
        let Some(triangle) = all.get(*n) else { return false };
        let [a, b, c] = corners(pmx, triangle.start);
        let flags = triangle.material.and_then(|m| pmx.materials.get(m)).map(|m| m.flags);
        let drawn = flags != Some(MaterialFlags::LINES) && flags != Some(MaterialFlags::POINTS);
        [a, b, c].iter().any(|v| *v as usize >= pmx.vertices.len()) || drawn && (a == b || b == c || a == c)
    };
    among.iter().copied().filter(bad).collect()
}

/// «Объединить ближние»: в каждой кучке выбранных вершин остаётся первая, встаёт в
/// середину кучки и забирает её грани. Развёртка и нормали слиянию не мешают.
/// Пропадают только грани, стянувшиеся в точку. Возвращает, сколько вершин было в кучках.
pub fn join_near(pmx: &mut Pmx, vertices: &[usize], distance: f32, share_normals: bool) -> usize {
    let clusters = mesh::clusters(pmx, vertices, vertices.iter().copied(), distance);
    if clusters.is_empty() {
        return 0;
    }
    if share_normals {
        mesh::share_normals(pmx, &clusters);
    }
    for cluster in &clusters {
        let sum: Vec3 = cluster.iter().map(|v| Vec3::from(pmx.vertices[*v].position)).sum();
        pmx.vertices[cluster[0]].position = (sum / cluster.len() as f32).into();
    }
    let merged = clusters.iter().flat_map(|c| c[1..].iter().map(|v| (*v, c[0]))).collect();
    mesh::absorb(pmx, &merged, |_, [a, b, c]| a == b && b == c);
    clusters.iter().map(Vec::len).sum()
}

/// «Объединить вершины»: от всех остаётся первая и встаёт в их середину.
/// Пропадают только грани, которые от этого стянулись в точку. PMX Editor оставлял
/// из них те, где была первая вершина.
/// Возвращает, сколько вершин удалено.
pub fn join_all(pmx: &mut Pmx, vertices: &[usize], share_normals: bool) -> usize {
    let [first, rest @ ..] = vertices else { return 0 };
    if rest.is_empty() {
        return 0;
    }
    if share_normals {
        common_normal(pmx, vertices);
    }
    let sum: Vec3 = vertices.iter().map(|v| Vec3::from(pmx.vertices[*v].position)).sum();
    pmx.vertices[*first].position = (sum / vertices.len() as f32).into();
    let merged: HashMap<usize, usize> = rest.iter().map(|v| (*v, *first)).collect();
    let gone = |v: u32| merged.contains_key(&(v as usize));
    mesh::absorb(pmx, &merged, |corners, [a, b, c]| a == b && b == c && corners.into_iter().any(gone)).1.vertices
}

/// «Усреднить ближние»: общая нормаль у каждой из этих вершин и всех вершин модели
/// рядом с ней. Возвращает, сколько вершин нашлось вместе с соседями.
pub fn average_near(pmx: &mut Pmx, vertices: &[usize], distance: f32) -> usize {
    let clusters = mesh::clusters(pmx, vertices, 0..pmx.vertices.len(), distance.abs());
    mesh::share_normals(pmx, &clusters);
    clusters.iter().map(Vec::len).sum()
}

/// Все грани кусков сетки, в которых есть хоть одна из этих. Кусок держится на
/// общих рёбрах: одной общей вершины мало, а шов развёртки его разрывает.
pub fn sharing_faces(pmx: &Pmx, numbers: &[usize]) -> Vec<usize> {
    let all = mesh::triangles(pmx);
    let mut on_edge: HashMap<(u32, u32), Vec<usize>> = HashMap::new();
    let edges = |n: usize| {
        let [a, b, c] = corners(pmx, all[n].start);
        [(a, b), (b, c), (c, a)].map(|(a, b)| (a.min(b), a.max(b)))
    };
    (0..all.len()).for_each(|n| edges(n).into_iter().for_each(|e| on_edge.entry(e).or_default().push(n)));
    let mut taken = vec![false; all.len()];
    let mut queue: Vec<usize> = numbers.iter().copied().filter(|n| *n < all.len()).collect();
    queue.iter().for_each(|n| taken[*n] = true);
    while let Some(n) = queue.pop() {
        for near in edges(n).into_iter().filter_map(|e| on_edge.remove(&e)).flatten() {
            if !std::mem::replace(&mut taken[near], true) {
                queue.push(near);
            }
        }
    }
    (0..all.len()).filter(|n| taken[*n]).collect()
}

/// Переставить диагональ двух граней, у которых ровно две общие вершины.
/// Обход обеих задаёт первая. `false` — грани не соседние.
pub fn swap_diagonal(pmx: &mut Pmx, first: usize, second: usize) -> bool {
    let all = mesh::triangles(pmx);
    let (Some(one), Some(two)) = (all.get(first), all.get(second)) else { return false };
    let (one, two) = (one.start, two.start);
    let (a, b) = (corners(pmx, one), corners(pmx, two));
    let own = |k: &usize| !b.contains(&a[*k]);
    let mut apart = (0..3).filter(own);
    let (Some(k), None) = (apart.next(), apart.next()) else { return false };
    let mut others = b.iter().filter(|v| !a.contains(v));
    let (Some(&far), None) = (others.next(), others.next()) else { return false };
    let (apex, next, last) = (a[k], a[(k + 1) % 3], a[(k + 2) % 3]);
    if next == last || apex == next || apex == last {
        return false;
    }
    pmx.faces[one..one + 3].copy_from_slice(&[apex, next, far]);
    pmx.faces[two..two + 3].copy_from_slice(&[far, last, apex]);
    true
}

/// Собрать грани, из каких бы материалов они ни были, в один новый материал в
/// конце списка. Свойства и английское имя — от первого из затронутых. Опустевшие материалы остаются.
pub fn truncate(pmx: &mut Pmx, numbers: &[usize]) -> Option<usize> {
    let all = mesh::triangles(pmx);
    let chosen: BTreeSet<usize> = numbers.iter().copied().filter(|n| all.get(*n).is_some_and(|t| t.material.is_some())).collect();
    let source = chosen.iter().filter_map(|n| all[*n].material).min()?;
    let mut moved = Vec::with_capacity(chosen.len() * 3);
    mesh::rebuild(pmx, |number, tri, out| if chosen.contains(&number) { moved.extend(tri) } else { out.extend(tri) });
    let name = crate::primitive::free_name("Новый материал", pmx.materials.iter().map(|m| m.name.as_str()));
    let owned: usize = material_ranges(pmx).last().map_or(0, |r| r.end);
    let material = Material { name, index_count: moved.len() as i32, ..pmx.materials[source].clone() };
    // Грани без материала, если они есть, остаются последними.
    pmx.faces.splice(owned..owned, moved);
    pmx.materials.push(material);
    Some(pmx.materials.len() - 1)
}

/// Вынести эти грани материала в его копию, которая встаёт сразу после него. В отличие от
/// [`mesh::split_material`] забрать можно и все грани: прежний материал остаётся пустым. Имена у копии
/// те же. Возвращает её номер.
pub fn split_material(pmx: &mut Pmx, material: usize, numbers: &[usize]) -> Option<usize> {
    let all = mesh::triangles(pmx);
    let chosen: HashSet<usize> = numbers.iter().copied().filter(|n| all.get(*n).is_some_and(|t| t.material == Some(material))).collect();
    if chosen.is_empty() {
        return None;
    }
    let mut moved = Vec::with_capacity(chosen.len() * 3);
    mesh::rebuild(pmx, |number, tri, out| if chosen.contains(&number) { moved.extend(tri) } else { out.extend(tri) });
    let (at, end) = (material + 1, material_ranges(pmx)[material].end);
    let copy = Material { index_count: moved.len() as i32, ..pmx.materials[material].clone() };
    pmx.faces.splice(end..end, moved);
    retarget_materials(pmx, &Remap::insertion(pmx.materials.len(), at));
    pmx.materials.insert(at, copy);
    Some(at)
}

/// Вершины граней смотрят туда же, куда сами грани. У общей вершины остаётся
/// нормаль последней из них, поэтому обычно грани сначала разделяют.
pub fn flat_normals(pmx: &mut Pmx, numbers: &[usize]) -> usize {
    let all = mesh::triangles(pmx);
    let mut done = 0;
    for triangle in numbers.iter().filter_map(|n| all.get(*n)) {
        let tri = corners(pmx, triangle.start).map(|v| v as usize);
        if tri.iter().any(|v| *v >= pmx.vertices.len()) {
            continue;
        }
        let [a, b, c] = tri.map(|v| Vec3::from(pmx.vertices[v].position));
        let Some(normal) = (b - a).cross(c - a).try_normalize() else { continue };
        tri.iter().for_each(|v| pmx.vertices[*v].normal = normal.into());
        done += 1;
    }
    done
}

/// Дать всем вершинам одну общую нормаль — среднюю из их нормалей.
pub fn common_normal(pmx: &mut Pmx, vertices: &[usize]) -> bool {
    let sum = vertices.iter().filter_map(|v| pmx.vertices.get(*v)).fold(Vec3::ZERO, |sum, v| sum + Vec3::from(v.normal));
    let Some(normal) = sum.try_normalize() else { return false };
    for &v in vertices {
        if let Some(vertex) = pmx.vertices.get_mut(v) {
            vertex.normal = normal.into();
        }
    }
    true
}

/// Привести к длине 1 нормали, у которых она отличается больше чем на 0,1. Возвращает
/// вершины, чью нормаль так не исправить: она нулевая или нечисловая.
pub fn settle_normals(pmx: &mut Pmx) -> Vec<usize> {
    let mut bad = Vec::new();
    for (n, vertex) in pmx.vertices.iter_mut().enumerate() {
        let normal = Vec3::from(vertex.normal);
        if !normal.is_finite() || normal == Vec3::ZERO {
            bad.push(n);
        } else if (normal.length() - 1.0).abs() > 0.1
            && let Some(normal) = normal.try_normalize()
        {
            vertex.normal = normal.into();
        }
    }
    bad
}

/// Посчитать негодные нормали по граням. Возвращает, сколько их было.
pub fn repair_normals(pmx: &mut Pmx) -> usize {
    let bad = settle_normals(pmx);
    batch::rebuild_normals(pmx, &bad);
    bad.len()
}

// ───────────────────────────── развёртка ─────────────────────────────

/// Сколько дополнительных UV модели и правда нужно: до последнего, где есть
/// хоть одно ненулевое число, UV-морф или вторая текстура материала.
pub fn used_uv(pmx: &Pmx) -> u8 {
    let mut used = 0;
    for vertex in &pmx.vertices {
        let own = (0..4).rev().find(|n| vertex.additional_uv[*n] != [0.0; 4]).map_or(0, |n| n as u8 + 1);
        used = used.max(own);
    }
    // Числа сверх объявленных наборов в файл не попадали и раньше.
    used = used.min(pmx.header.additional_uv_count);
    for morph in &pmx.morphs {
        if let MorphOffsets::Uv { channel, .. } = morph.offsets {
            used = used.max(channel.min(4));
        }
    }
    let reads = |m: &Material| m.sphere_mode == SphereMode::SubTexture || m.flags.contains(MaterialFlags::VERTEX_COLOR);
    used.max(u8::from(pmx.materials.iter().any(reads)).min(pmx.header.additional_uv_count))
}

/// Скопировать набор UV в другой целиком, все четыре числа: 0 — основной, 1–4 —
/// дополнительные. Недостающий набор появляется.
pub fn copy_uv(pmx: &mut Pmx, vertices: &[usize], from: usize, to: usize) -> usize {
    if from == to || from > 4 || to > 4 {
        return 0;
    }
    pmx.header.additional_uv_count = pmx.header.additional_uv_count.max(to as u8);
    let mut done = 0;
    for &v in vertices {
        let Some(vertex) = pmx.vertices.get_mut(v) else { continue };
        let value = if from == 0 { [vertex.uv[0], vertex.uv[1], 0.0, 0.0] } else { vertex.additional_uv[from - 1] };
        match to {
            0 => vertex.uv = [value[0], value[1]],
            _ => vertex.additional_uv[to - 1] = value,
        }
        done += 1;
    }
    done
}

// ───────────────────────────── веса ─────────────────────────────

/// Ссылки вершин на кости, которых нет, переводятся на кость 0, а веса остаются прежними.
/// Возвращает, сколько исправлено ссылок; те, у которых нет веса, не трогаются.
pub fn repair_bones(pmx: &mut Pmx) -> usize {
    let count = pmx.bones.len();
    let mut fixed = 0;
    for vertex in &mut pmx.vertices {
        let weights: [f32; 4] = match &vertex.skinning {
            Skinning::Bdef1 { .. } => [1.0, 0.0, 0.0, 0.0],
            Skinning::Bdef2 { weight, .. } | Skinning::Sdef { weight, .. } => [*weight, 1.0 - weight, 0.0, 0.0],
            Skinning::Bdef4 { weights, .. } | Skinning::Qdef { weights, .. } => *weights,
        };
        for (bone, weight) in skinning_bones(&mut vertex.skinning).iter_mut().zip(weights) {
            if weight != 0.0 && usize::try_from(*bone).map_or(true, |b| b >= count) {
                *bone = 0;
                fixed += 1;
            }
        }
    }
    fixed
}

/// «Нормализ.» у каждой вершины, см. [`Places::normalize`](crate::places::Places::normalize).
/// `kept` — кости и веса, которых в модели не видно.
pub fn normalize_weights(pmx: &mut Pmx, sum: bool, kept: &mut Kept) {
    for (n, vertex) in pmx.vertices.iter_mut().enumerate() {
        let mut places = kept.places(n, &vertex.skinning);
        places.normalize(sum);
        vertex.skinning = kept.keep(n, places);
    }
}

/// Привязать вершины целиком к кости 0.
pub fn reset_weights(pmx: &mut Pmx, vertices: &[usize]) {
    for &v in vertices {
        if let Some(vertex) = pmx.vertices.get_mut(v) {
            vertex.skinning = Skinning::Bdef1 { bone: 0 };
        }
    }
}

/// Пункты «BDEF» и «QDEF», см. [`Places::plain`] и [`Places::quaternion`].
pub fn set_deform(pmx: &mut Pmx, vertices: &[usize], qdef: bool) {
    for &v in vertices {
        let Some(vertex) = pmx.vertices.get_mut(v) else { continue };
        let mut places = Places::from(&vertex.skinning);
        if qdef {
            places.quaternion()
        } else {
            places.plain()
        }
        vertex.skinning = places.skinning();
    }
}

/// Приблизить вес кости у вершин, которые она держит, к их среднему: `amount`
/// 1 — сделать одинаковым, 0 — не менять. Возвращает число изменённых вершин.
pub fn level_weight(pmx: &mut Pmx, vertices: &[usize], bone: i32, amount: f32) -> usize {
    let held: Vec<usize> = vertices
        .iter()
        .copied()
        .filter(|v| pmx.vertices.get(*v).is_some_and(|v| weights::influences(&v.skinning).iter().any(|(b, _)| *b == bone)))
        .collect();
    let weight = |pmx: &Pmx, v: usize| weights::weight_of(&pmx.vertices[v].skinning, bone);
    let average = held.iter().map(|v| weight(pmx, *v)).sum::<f32>() / held.len().max(1) as f32;
    let mut changed = 0;
    for v in held {
        let own = weight(pmx, v);
        let new = (average + (own - average) * (1.0 - amount)).clamp(0.0, 1.0);
        if (new - own).abs() > 1e-6 {
            pmx.vertices[v].skinning = weights::set_weight(&pmx.vertices[v].skinning, bone, new);
            changed += 1;
        }
    }
    changed
}

/// Как искать ближайшую кость.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Nearest {
    /// До всей кости от начала до хвоста, а не только до её начала.
    pub along: bool,
    /// Кость выбирает каждая грань, а вершина берёт ту, что чаще у её граней:
    /// так палец не прилипает к соседнему.
    pub by_face: bool,
}

/// Привязать каждую вершину целиком к ближайшей из `bones`. Возвращает, сколько привязано.
pub fn bind_to_nearest(pmx: &mut Pmx, vertices: &[usize], bones: &[usize], how: Nearest) -> usize {
    let axes: Vec<(i32, Vec3, Vec3)> =
        bones.iter().filter_map(|b| axis(pmx, *b).map(|(from, to)| (*b as i32, from, if how.along { to } else { from }))).collect();
    // Ближайшее место кости. За её краем это точно конец: у костей с общим концом расстояния
    // равны, и берётся первая.
    let nearest_on = |point: Vec3, from: Vec3, to: Vec3| {
        let along = (to - from).normalize_or_zero();
        let way = (point - from).dot(along);
        if way >= 0.0 && way * way < from.distance_squared(to) {
            along * way + from
        } else if point.distance_squared(from) < point.distance_squared(to) {
            from
        } else {
            to
        }
    };
    // `outward` — наружная сторона грани: кость перед гранью стоит снаружи и подходит в 25 раз хуже.
    // Сторону задаёт то же место, до которого меряется расстояние. PMX Editor брал её по
    // бесконечной прямой кости: штраф получала и кость позади грани. Это его ошибка.
    let choose = |point: Vec3, outward: Vec3| {
        let cost = |(_, from, to): &(i32, Vec3, Vec3)| {
            let way = nearest_on(point, *from, *to) - point;
            way.length_squared() * if way.dot(outward) > 0.0 { 25.0 } else { 1.0 }
        };
        axes.iter().map(|a| (a.0, cost(a))).min_by(|a, b| a.1.total_cmp(&b.1)).map(|(bone, _)| bone)
    };
    let mut found: HashMap<usize, i32> = HashMap::new();
    if how.by_face {
        let wanted: HashSet<usize> = vertices.iter().copied().collect();
        let mut votes: HashMap<usize, Vec<(i32, usize)>> = HashMap::new();
        for triangle in mesh::triangles(pmx) {
            let tri = corners(pmx, triangle.start).map(|v| v as usize);
            if !tri.iter().any(|v| wanted.contains(v)) || tri.iter().any(|v| *v >= pmx.vertices.len()) {
                continue;
            }
            let [a, b, c] = tri.map(|v| Vec3::from(pmx.vertices[v].position));
            let Some(bone) = choose((a + b + c) / 3.0, (b - a).cross(c - a)) else { continue };
            for v in tri.into_iter().filter(|v| wanted.contains(v)) {
                let own = votes.entry(v).or_default();
                match own.iter_mut().find(|(b, _)| *b == bone) {
                    Some((_, count)) => *count += 1,
                    None => own.push((bone, 1)),
                }
            }
        }
        // При равенстве голосов — та, что встретилась раньше.
        found.extend(votes.into_iter().filter_map(|(v, own)| Some((v, own.into_iter().rev().max_by_key(|(_, n)| *n)?.0))));
    } else {
        for &v in vertices.iter().filter(|v| **v < pmx.vertices.len()) {
            found.extend(choose(pmx.vertices[v].position.into(), Vec3::ZERO).map(|bone| (v, bone)));
        }
    }
    found.iter().for_each(|(v, bone)| pmx.vertices[*v].skinning = Skinning::Bdef1 { bone: *bone });
    found.len()
}

#[cfg(test)]
#[allow(clippy::field_reassign_with_default)]
mod tests {
    use super::*;

    #[test]
    fn empty_materials_and_morphs_go_after_an_edit_of_vertices() {
        let material = |name: &str, faces: i32| Material { name: name.into(), index_count: faces * 3, ..Material::default() };
        let morph = |name: &str, offsets| Morph { name: name.into(), name_en: String::new(), panel: MorphPanel::Other, offsets };
        let group = |to: &[i32]| MorphOffsets::Group(to.iter().map(|m| GroupOffset { morph: *m, ratio: 1.0 }).collect());
        let tint = |to: &[i32]| {
            let row = crate::morphs::neutral_material(MaterialOp::Add);
            MorphOffsets::Material(to.iter().map(|m| MaterialOffset { material: *m, ..row }).collect())
        };
        let mut pmx = Pmx {
            vertices: vec![Vertex::default(); 3],
            faces: vec![0, 1, 2],
            materials: vec![material("пустой", 0), material("целый", 1), material("тоже", 0)],
            soft_bodies: [0, 1, -1].map(|material| SoftBody { material, ..SoftBody::default() }).to_vec(),
            bones: vec![Bone::default()],
            morphs: vec![
                morph("без строк", MorphOffsets::Vertex(Vec::new())),
                morph("цвет пустого", tint(&[0, 2])),
                morph("цвет", tint(&[0, 1, -1])),
                morph("группа пустых", group(&[0, 1])),
                morph("группа групп", group(&[3])),
                morph("группа", group(&[1, 2, -1])),
            ],
            ..Pmx::default()
        };
        pmx.display_frames = vec![
            DisplayFrame { name: crate::frames::ROOT_NAME.into(), special: true, items: vec![FrameItem::Morph(0)], ..Default::default() },
            DisplayFrame { items: vec![FrameItem::Morph(1), FrameItem::Morph(2)], ..Default::default() },
        ];
        let (materials, morphs) = drop_empty(&mut pmx);
        assert_eq!([0, 1, 2].map(|m| materials.of(m)), [None, Some(0), None]);
        assert_eq!([0, 1, 2, 3, 4, 5].map(|m| morphs.of(m)), [None, None, Some(0), None, Some(1), Some(2)]);
        assert_eq!((pmx.materials.len(), pmx.faces.len()), (1, 3));
        assert_eq!(pmx.soft_bodies.iter().map(|s| s.material).collect::<Vec<_>>(), [0, -1]);
        let rows = |m: usize| match &pmx.morphs[m].offsets {
            MorphOffsets::Material(rows) => rows.iter().map(|r| r.material).collect::<Vec<_>>(),
            MorphOffsets::Group(rows) => rows.iter().map(|r| r.morph).collect(),
            _ => panic!(),
        };
        assert_eq!([rows(0), rows(1), rows(2)], [vec![0, -1], vec![-1], vec![0]]);
        assert_eq!(pmx.display_frames[0].items, [FrameItem::Bone(0)]);
        assert_eq!(pmx.display_frames[1].items, [FrameItem::Morph(0)]);
        let (_, same) = drop_empty(&mut pmx);
        assert_eq!(same.new_len(), 2, "группа с пустой ссылкой уходит в следующий раз");
    }

    fn bone(name: &str, parent: i32, position: [f32; 3], tail_offset: [f32; 3]) -> Bone {
        Bone { name: name.into(), parent, position, tail_offset, ..Bone::default() }
    }

    fn quad() -> Pmx {
        let mut p = Pmx::default();
        for at in [[0.0, 0.0, 0.0], [0.0, 1.0, 0.0], [1.0, 1.0, 0.0], [1.0, 0.0, 0.0]] {
            p.vertices.push(Vertex { position: at, ..Vertex::default() });
        }
        p.faces = vec![0, 1, 2, 0, 2, 3, 1, 2, 0, 2, 1, 0];
        p.materials = vec![
            Material { name: "а".into(), index_count: 6, ..Material::default() },
            Material { name: "б".into(), index_count: 6, ..Material::default() },
        ];
        p
    }

    /// Морфы «а», «б» и группа из «б»; в первой рамке «а» записан дважды.
    fn faces() -> Pmx {
        let morph = |name: &str, offsets| Morph { name: name.into(), name_en: String::new(), panel: MorphPanel::Eye, offsets };
        let group = MorphOffsets::Group(vec![GroupOffset { morph: 1, ratio: 0.5 }]);
        let (a, b) = (MorphOffsets::Vertex(Vec::new()), MorphOffsets::Bone(Vec::new()));
        let frame = |items: &[i32]| DisplayFrame { items: items.iter().map(|m| FrameItem::Morph(*m)).collect(), ..DisplayFrame::default() };
        Pmx {
            morphs: vec![morph("а", a), morph("б", b), morph("в", group)],
            display_frames: vec![frame(&[0, 1, 0]), frame(&[2])],
            ..Pmx::default()
        }
    }

    fn in_frames(p: &Pmx) -> Vec<Vec<i32>> {
        let number = |i: &FrameItem| if let FrameItem::Morph(m) = i { *m } else { -1 };
        p.display_frames.iter().map(|f| f.items.iter().map(number).collect()).collect()
    }

    fn morph_names(p: &Pmx) -> Vec<&str> {
        p.morphs.iter().map(|m| m.name.as_str()).collect()
    }

    #[test]
    fn copies_of_morphs_keep_their_names_and_stand_in_the_frames() {
        let mut p = faces();
        assert_eq!(duplicate_morphs(&mut p, &[0]), [1]);
        assert_eq!(morph_names(&p), ["а", "а", "б", "в"]);
        assert_eq!(in_frames(&p), [vec![0, 1, 2, 0, 1], vec![3]]);
        assert_eq!(p.morphs[3].offsets, MorphOffsets::Group(vec![GroupOffset { morph: 2, ratio: 0.5 }]));

        let mut p = faces();
        assert_eq!(duplicate_morphs(&mut p, &[2, 0, 9]), [3, 4]);
        assert_eq!(morph_names(&p), ["а", "б", "в", "а", "в"]);
        assert_eq!(in_frames(&p), [vec![0, 1, 0, 3, 3], vec![2, 4]]);
        assert!(duplicate_morphs(&mut p, &[]).is_empty());
    }

    #[test]
    fn a_group_skips_groups_and_a_flip_takes_everything() {
        let targets = |p: &Pmx, at: usize| match &p.morphs[at].offsets {
            MorphOffsets::Group(rows) | MorphOffsets::Flip(rows) => rows.iter().map(|r| r.morph).collect::<Vec<_>>(),
            _ => panic!("не группа"),
        };
        let mut p = faces();
        assert_eq!(group_morphs(&mut p, &[2], false, "морф"), None);
        assert_eq!(group_morphs(&mut p, &[1, 2], false, "морф"), Some(3));
        assert_eq!((targets(&p, 3), p.morphs[3].name.as_str(), p.morphs[3].panel), (vec![1], "морф1", MorphPanel::Other));
        assert_eq!(group_morphs(&mut p, &[1, 2], true, "морф"), Some(4));
        assert_eq!((targets(&p, 4), p.morphs[4].offsets.kind_byte()), (vec![1, 2], 9));
        assert_eq!(in_frames(&p), [vec![0, 1, 0], vec![2]], "в рамки новый морф не попадает");
    }

    #[test]
    fn a_new_offset_points_at_the_first_object() {
        let mut p = faces();
        p.morphs[0].offsets = MorphOffsets::Material(Vec::new());
        assert_eq!([0, 1, 2].map(|m| add_offset(&mut p, m)), [Some(0), Some(0), Some(1)]);
        assert!(matches!(&p.morphs[0].offsets, MorphOffsets::Material(rows) if rows[0].material == -1 && rows[0].diffuse == [1.0; 4]));
        assert!(matches!(&p.morphs[1].offsets, MorphOffsets::Bone(rows) if rows[0].bone == 0));
        assert!(matches!(&p.morphs[2].offsets, MorphOffsets::Group(rows) if rows[1] == GroupOffset { morph: 0, ratio: 1.0 }));
    }

    #[test]
    fn tips_are_hidden_and_offsets_become_tips() {
        let mut p = Pmx::default();
        for name in ["腕", "腕先", "左つま先"] {
            p.bones.push(bone(name, -1, [1.0, 0.0, 0.0], [0.0, 2.0, 0.0]));
        }
        (p.bones[1].tail_bone, p.bones[2].tail_bone) = (7, 1);
        p.bones[2].flags.set(BoneFlags::TAIL_IS_BONE, true);
        assert_eq!(hide_tips(&mut p), 1);
        assert!(!p.bones[1].flags.contains(BoneFlags::VISIBLE) && p.bones[2].flags.contains(BoneFlags::VISIBLE));
        assert!(!p.bones[1].flags.contains(BoneFlags::TAIL_IS_BONE) && p.bones[1].tail_offset == [0.0, 2.0, 0.0]);
        assert_eq!((hide_tips(&mut p), p.bones[2].tail_bone), (0, 1), "носок ведёт туда же");
        assert_eq!(offsets_to_tips(&mut p, "Цель"), 2, "смещение скрытой кости осталось");
        assert_eq!((p.bones[3].name.as_str(), p.bones[3].position, p.bones[3].parent), ("腕Цель", [1.0, 2.0, 0.0], 0));
        assert_eq!(p.bones[0].tail_bone, 3);
        assert_eq!(direction(&p, 0), Some([0.0, 1.0, 0.0]));
        assert_eq!(direction(&p, 3), None);
        // Кости-хвоста нет: действует записанное смещение, а кость без направления пропускается.
        (p.bones[0].tail_bone, p.bones[0].tail_offset) = (99, [0.0, 0.0, 4.0]);
        let still = p.bones[3].clone();
        assert_eq!(fix_axis(&mut p, &[0, 3, 99]), 1);
        assert_eq!((p.bones[0].fixed_axis, &p.bones[3]), ([0.0, 0.0, 1.0], &still));
        assert!(p.bones[0].flags.contains(BoneFlags::FIXED_AXIS));
    }

    #[test]
    fn hidden_tips_go_even_when_vertices_and_bodies_hold_them() {
        let mut p = Pmx::default();
        for (name, parent) in [("腕", -1), ("腕先", 0), ("лишняя先", 0), ("нужная先", 0), ("видимая先", 0), ("左足ＩＫ先", 3)]
        {
            p.bones.push(Bone { name: name.into(), ..bone("", parent, [p.bones.len() as f32, 0.0, 0.0], [0.0; 3]) });
        }
        for i in [1, 2, 3, 5] {
            p.bones[i].flags.set(BoneFlags::VISIBLE, false);
        }
        p.bones[5].flags.set(BoneFlags::IK, true);
        p.bones[0].flags.set(BoneFlags::TAIL_IS_BONE, true);
        p.bones[0].tail_bone = 1;
        p.vertices.push(Vertex { skinning: Skinning::Bdef1 { bone: 1 }, ..Vertex::default() });
        p.rigid_bodies.push(RigidBody { bone: 2, ..RigidBody::default() });
        assert_eq!(tips_to_offsets(&mut p), 3);
        assert_eq!(p.bones.iter().map(|b| b.name.as_str()).collect::<Vec<_>>(), ["腕", "нужная先", "видимая先"]);
        assert!(!p.bones[0].flags.contains(BoneFlags::TAIL_IS_BONE) && p.bones[0].tail_offset == [1.0, 0.0, 0.0]);
        assert_eq!((p.vertices[0].skinning, p.rigid_bodies[0].bone), (Skinning::Bdef1 { bone: 0 }, NONE));
        assert_eq!(tips_to_offsets(&mut p), 1, "теперь не нужна и «нужная先»");
    }

    #[test]
    fn repairs_count_and_change_what_the_old_editor_did() {
        let mut p = quad();
        p.bones.push(bone("а", -1, [0.0; 3], [0.0; 3]));
        p.vertices[0].skinning = Skinning::Bdef2 { bones: [9, 0], weight: 0.25 };
        p.vertices[1].skinning = Skinning::Bdef4 { bones: [-1, 5, 0, 7], weights: [0.5, 0.25, 0.25, 0.0] };
        p.vertices[2].skinning = Skinning::Bdef2 { bones: [0, 9], weight: 1.0 };
        p.vertices[3].skinning = Skinning::Bdef1 { bone: 0 };
        assert_eq!(repair_bones(&mut p), 3, "считаются ссылки, а не вершины");
        assert_eq!(p.vertices[0].skinning, Skinning::Bdef2 { bones: [0, 0], weight: 0.25 });
        assert_eq!(p.vertices[1].skinning, Skinning::Bdef4 { bones: [0, 0, 0, 7], weights: [0.5, 0.25, 0.25, 0.0] });
        assert_eq!(p.vertices[2].skinning, Skinning::Bdef2 { bones: [0, 9], weight: 1.0 });

        let normals = [[0.0, 1.05, 0.0], [0.0, 3.0, 0.0], [0.0; 3], [f32::NAN, 0.0, 0.0]];
        p.vertices.iter_mut().zip(normals).for_each(|(v, n)| v.normal = n);
        p.vertices.push(Vertex { normal: [f32::INFINITY, 0.0, 0.0], ..Vertex::default() });
        assert_eq!(settle_normals(&mut p), [2, 3, 4]);
        assert_eq!([p.vertices[0].normal, p.vertices[1].normal], [[0.0, 1.05, 0.0], [0.0, 1.0, 0.0]]);
        assert_eq!(repair_normals(&mut p), 3);
        assert!(p.vertices[3].normal[2].abs() > 0.99, "по граням");
        assert_eq!(p.vertices[4].normal, [0.0, 1.0, 0.0], "граней нет");
        assert!(settle_normals(&mut p).is_empty());
    }

    #[test]
    fn similar_materials_follow_the_rule_of_the_old_editor() {
        let pair = |change: fn(&mut Pmx)| {
            let mut p = quad();
            p.textures = vec!["a.png".into(), "a.png".into(), "toon03.bmp".into()];
            change(&mut p);
            p
        };
        let merged = |step: f32, change: fn(&mut Pmx)| merge_similar_materials(&mut pair(change), step);
        assert_eq!(merged(0.1, |_| ()), 1, "имя не сравнивается");
        assert_eq!(merged(0.0, |_| ()), 0, "с нулевым шагом не совпадает ничего");
        assert_eq!(merged(0.5, |p| p.materials[1].diffuse[3] = p.materials[0].diffuse[3] - 0.5), 0, "ровно шаг — уже много");
        assert_eq!(merged(0.5, |p| p.materials[1].diffuse[3] = p.materials[0].diffuse[3] - 0.25), 1);
        assert_eq!(merged(0.5, |p| p.materials[1].specular_power += 0.1), 0);
        assert_eq!(merged(0.5, |p| p.materials[1].edge_size += 0.1), 0);
        assert_eq!(merged(0.5, |p| p.materials[1].memo = "заметка".into()), 0);
        assert_eq!(merged(0.5, |p| p.materials[1].sphere_mode = SphereMode::Add), 1, "сферы нет, и наложения не видно");
        let spheres = |p: &mut Pmx, mode| {
            p.materials.iter_mut().for_each(|m| (m.sphere, m.sphere_mode) = (0, SphereMode::Multiply));
            p.materials[1].sphere_mode = mode;
        };
        for (mode, count) in [(SphereMode::Multiply, 1), (SphereMode::Add, 0)] {
            let mut p = pair(|_| ());
            spheres(&mut p, mode);
            assert_eq!(merge_similar_materials(&mut p, 0.5), count, "{mode:?}");
        }
        assert_eq!(merged(0.5, |p| (p.materials[0].texture, p.materials[1].texture) = (0, 1)), 1, "путь один и тот же");
        assert_eq!(merged(0.5, |p| (p.materials[0].texture, p.materials[1].texture) = (0, 2)), 0);
        assert_eq!(merged(0.5, |p| (p.materials[0].toon, p.materials[1].toon) = (Toon::Shared(2), Toon::Texture(2))), 1);
        assert_eq!(merged(0.5, |p| (p.materials[0].toon, p.materials[1].toon) = (Toon::Shared(1), Toon::Texture(2))), 0);
    }

    #[test]
    fn objects_of_one_name_are_merged_but_not_those_without_a_name() {
        let mut p = Pmx::default();
        p.bones = ["к", "", "к", ""].map(|name| bone(name, -1, [0.0; 3], [0.0; 3])).into();
        p.bones[1].parent = 2;
        p.display_frames = vec![DisplayFrame { items: [1, 2].map(FrameItem::Bone).into(), ..DisplayFrame::default() }];
        assert_eq!(merge_same_name_bones(&mut p), 1);
        assert_eq!((p.bones.len(), p.bones[1].parent), (3, 0), "безымянные остаются врозь");
        assert_eq!(p.display_frames[0].items, [FrameItem::Bone(1)], "первой из них в рамках не было");

        let row = |bone: i32, x: f32| BoneOffset { bone, translation: [x, 0.0, 0.0], rotation: [0.0, 0.0, 0.0, 1.0] };
        let bones = |rows: &[BoneOffset]| MorphOffsets::Bone(rows.to_vec());
        let group = |morphs: &[i32]| morphs.iter().map(|m| GroupOffset { morph: *m, ratio: 1.0 }).collect::<Vec<_>>();
        let all = [
            ("м", bones(&[row(0, 1.0)])),
            ("м", MorphOffsets::Group(group(&[2, 4]))),
            ("м", bones(&[row(0, 2.0), row(1, 5.0)])),
            ("ф", MorphOffsets::Flip(group(&[0]))),
            ("ф", MorphOffsets::Flip(group(&[0]))),
            ("", bones(&[row(0, 7.0)])),
            ("", bones(&[row(0, 8.0)])),
        ];
        p.morphs = all.map(|(name, offsets)| Morph { name: name.into(), offsets, ..p_morph() }).into();
        p.display_frames = vec![DisplayFrame { items: [2, 1, 4].map(FrameItem::Morph).into(), ..DisplayFrame::default() }];
        assert_eq!(merge_same_name_morphs(&mut p), 2);
        assert_eq!(p.morphs.len(), 5);
        assert_eq!([3, 4].map(|m| p.morphs[m].offsets.clone()), [7.0, 8.0].map(|x| bones(&[row(0, x)])), "безымянные — врозь");
        assert_eq!(p.morphs[0].offsets, bones(&[row(0, 3.0), row(1, 5.0)]), "смещения одной кости складываются");
        assert_eq!(p.morphs[1].offsets, MorphOffsets::Group(Vec::new()), "другой вид остаётся, а ссылки пропадают");
        assert_eq!(p.morphs[2].offsets, MorphOffsets::Flip(group(&[0, 0])));
        assert_eq!(p.display_frames[0].items, [FrameItem::Morph(1)]);
    }

    fn p_morph() -> Morph {
        Morph { name: String::new(), name_en: String::new(), panel: MorphPanel::Other, offsets: MorphOffsets::Bone(Vec::new()) }
    }

    #[test]
    fn only_faces_with_repeated_corners_are_bad() {
        let mut p = quad();
        p.vertices[1].position = p.vertices[0].position;
        p.faces[3..6].copy_from_slice(&[0, 0, 3]);
        assert_eq!(bad_faces(&p, &[0, 1, 2, 3, 9]), [1], "площадь не важна");
        assert!(bad_faces(&p, &[0, 2]).is_empty(), "смотрят только на выбранные");
        p.materials[0].flags = MaterialFlags::LINES;
        assert!(bad_faces(&p, &[0, 1]).is_empty(), "линия из двух точек — не дефект");
        p.faces[0] = 99;
        assert_eq!(bad_faces(&p, &[0, 1]), [0]);
    }

    #[test]
    fn near_vertices_join_in_the_middle_across_seams() {
        let mut p = quad();
        p.vertices[1].position = [0.02, 0.0, 0.0];
        p.vertices[1].uv = [0.5, 0.5];
        (p.vertices[0].normal, p.vertices[1].normal) = ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
        let mut same = p.clone();
        assert_eq!(join_near(&mut same, &[0, 1], 0.02, true), 0, "ровно на расстоянии — уже не рядом");
        assert_eq!(join_near(&mut same, &[1, 2, 3], 0.1, true), 0, "невыбранная вершина не в счёт");
        assert_eq!(same, p);
        assert_eq!(join_near(&mut p, &[0, 1, 2, 3], 0.1, true), 2);
        assert_eq!((p.vertices.len(), p.vertices[0].position), (3, [0.01, 0.0, 0.0]));
        assert!(Vec3::from(p.vertices[0].normal).distance(Vec3::new(1.0, 1.0, 0.0).normalize()) < 1e-5);
        assert_eq!(p.faces, [0, 0, 1, 0, 1, 2, 0, 1, 0, 1, 0, 0], "грань с двумя разными углами остаётся");
        let mut p = quad();
        p.vertices[0].normal = [1.0, 0.0, 0.0];
        assert_eq!(join_near(&mut p, &[0, 1, 2, 3], 9.0, false), 4);
        assert_eq!((p.vertices.len(), p.faces.len(), p.vertices[0].normal), (1, 0, [1.0, 0.0, 0.0]));
        assert_eq!(p.materials.iter().map(|m| m.index_count).sum::<i32>(), 0);
    }

    #[test]
    fn chosen_vertices_join_into_the_first_of_them() {
        let at = |x: f32, normal| Vertex { position: [x, 0.0, 0.0], normal, ..Vertex::default() };
        let (ahead, up) = ([0.0, 0.0, -1.0], [0.0, 1.0, 0.0]);
        let vertices = vec![at(0.0, ahead), at(1.0, ahead), at(2.0, up), at(3.0, up), at(9.0, up)];
        let material = Material { index_count: 9, ..Material::default() };
        let faces = vec![0, 1, 2, 1, 2, 3, 3, 2, 4];
        let pmx = Pmx { vertices, faces, materials: vec![material], ..Pmx::default() };
        assert_eq!(join_all(&mut pmx.clone(), &[2], true), 0);
        let mut plain = pmx.clone();
        assert_eq!(join_all(&mut plain, &[0, 1, 2, 3], false), 3);
        assert_eq!((plain.vertices.len(), plain.vertices[0].position, plain.vertices[0].normal), (2, [1.5, 0.0, 0.0], ahead));
        // Осталась только грань с невыбранной вершиной.
        assert_eq!((plain.faces.as_slice(), plain.materials[0].index_count), ([0, 0, 1].as_slice(), 3));
        let mut shared = pmx;
        join_all(&mut shared, &[0, 1, 2, 3], true);
        assert!(shared.vertices[0].normal[1] > 0.7 && shared.vertices[0].normal[2] < -0.7);
    }

    #[test]
    fn near_normals_are_averaged_with_vertices_not_chosen() {
        let mut p = quad();
        p.vertices[2].position = p.vertices[0].position;
        (p.vertices[0].normal, p.vertices[2].normal) = ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
        assert_eq!(average_near(&mut p, &[1], 0.001), 0);
        assert_eq!(average_near(&mut p, &[0], 0.0), 0);
        assert_eq!(average_near(&mut p, &[0], 0.001), 2);
        assert_eq!(p.vertices[0].normal, p.vertices[2].normal);
        assert!((p.vertices[2].normal[0] - 0.5f32.sqrt()).abs() < 1e-6);
        // Огромные координаты и крошечное расстояние поиск не ломают.
        p.vertices.iter_mut().for_each(|v| v.position = [1e30, -1e30, 0.0]);
        assert_eq!(average_near(&mut p, &[0], 0.001), 4);
        assert_eq!(average_near(&mut p, &[0], f32::NAN), 0);
        assert_eq!(average_near(&mut p, &[0], f32::INFINITY), 4);
    }

    #[test]
    fn new_objects_have_the_values_of_the_old_editor() {
        let mut p = Pmx::default();
        add(&mut p, List::Bodies, 0, "Тело").unwrap();
        assert_eq!(p.rigid_bodies[0].bone, NONE, "костей ещё нет");
        for _ in 0..2 {
            for list in LISTS.into_iter().filter(|l| !matches!(l, List::Textures | List::Materials)) {
                add(&mut p, list, 0, "Имя").unwrap();
            }
        }
        let bone = &p.bones[0];
        assert_eq!((bone.name.as_str(), bone.name_en.as_str(), bone.tail_offset, bone.parent), ("Имя2", "", [0.0; 3], NONE));
        assert_eq!((bone.ik.loop_count, bone.ik.limit_angle, bone.flags), (0, 1.0, Bone::default().flags));
        let body = &p.rigid_bodies[0];
        assert_eq!((body.name.as_str(), body.bone, body.size, body.shape), ("Имя2", 0, [2.0; 3], BodyShape::Sphere));
        assert_eq!((p.display_frames[0].name.as_str(), p.display_frames[1].name.as_str()), ("Имя", "Имя"));
        assert_eq!((p.morphs[0].name.as_str(), p.morphs[0].name_en.as_str(), p.joints[0].body_a), ("Имя2", "", NONE));
        let soft = &p.soft_bodies[0];
        assert_eq!((soft.margin, soft.flags), (0.05, SoftBodyFlags::B_LINK | SoftBodyFlags::LINK_CROSS));
    }

    #[test]
    fn what_hung_on_a_removed_object_stays_with_an_empty_reference() {
        let mut p = Pmx::default();
        p.rigid_bodies = vec![RigidBody::default(); 3];
        p.joints = vec![Joint { body_a: 0, body_b: 2, ..Joint::default() }];
        let impulse = ImpulseOffset { rigid_body: 0, local: false, velocity: [0.0; 3], torque: [0.0; 3] };
        let morph = |offsets| Morph { name: String::new(), name_en: String::new(), panel: MorphPanel::Other, offsets };
        let group = vec![GroupOffset { morph: 0, ratio: 1.0 }, GroupOffset { morph: 1, ratio: 1.0 }];
        p.morphs = vec![morph(MorphOffsets::Impulse(vec![impulse])), morph(MorphOffsets::Group(group))];
        p.display_frames = vec![DisplayFrame { items: vec![FrameItem::Morph(0), FrameItem::Morph(1)], ..DisplayFrame::default() }];
        p.soft_bodies = vec![SoftBody { anchors: vec![SoftBodyAnchor { rigid_body: 0, vertex: 0, near: false }], ..SoftBody::default() }];
        assert_eq!(remove(&mut p, List::Bodies, &[0]).1, Removal::default());
        assert_eq!((p.joints[0].body_a, p.joints[0].body_b, p.soft_bodies[0].anchors[0].rigid_body), (NONE, 1, NONE));
        assert!(matches!(&p.morphs[0].offsets, MorphOffsets::Impulse(rows) if rows[0].rigid_body == NONE));
        remove(&mut p, List::Morphs, &[0]);
        assert!(matches!(&p.morphs[0].offsets, MorphOffsets::Group(rows) if rows[0].morph == NONE && rows[1].morph == 0));
        assert_eq!(p.display_frames[0].items, [FrameItem::Morph(0)]);
    }

    #[test]
    fn a_removed_bone_is_replaced_by_its_parent() {
        let mut p = Pmx::default();
        // 0 ← 1, 2 стоит особняком, 3 висит на 0, 4 и 1 — на 3.
        p.bones = [-1, 3, -1, 0, 3].into_iter().map(|parent| bone("к", parent, [0.0; 3], [0.0; 3])).collect();
        p.bones[4].inherit_parent = 3;
        p.bones[4].flags.set(BoneFlags::INHERIT_ROTATION, true);
        p.bones[3].inherit_parent = 2;
        p.rigid_bodies = vec![RigidBody { bone: 3, ..RigidBody::default() }];
        p.vertices = vec![Vertex { skinning: Skinning::Bdef1 { bone: 3 }, ..Vertex::default() }];
        remove(&mut p, List::Bones, &[3]);
        assert_eq!(p.bones.iter().map(|b| b.parent).collect::<Vec<_>>(), [-1, 0, -1, 0]);
        assert_eq!((p.bones[3].inherit_parent, p.rigid_bodies[0].bone), (2, NONE));
        assert!(matches!(p.vertices[0].skinning, Skinning::Bdef1 { bone: 0 }), "веса — у родителя, а не у чужой кости 2");

        // Удалены сразу несколько предков, выше никого нет.
        let mut p = Pmx::default();
        p.bones = [3, 0, -1, 2].into_iter().map(|parent| bone("к", parent, [0.0; 3], [0.0; 3])).collect();
        remove(&mut p, List::Bones, &[2, 3]);
        assert_eq!(p.bones.iter().map(|b| b.parent).collect::<Vec<_>>(), [-1, 0]);

        p.vertices = vec![Vertex { skinning: Skinning::Bdef2 { bones: [0, 1], weight: 0.5 }, ..Vertex::default() }];
        p.display_frames = vec![DisplayFrame { name: "Root".to_owned(), special: true, ..DisplayFrame::default() }];
        remove(&mut p, List::Bones, &[0, 1]);
        assert_eq!((p.bones.len(), p.bones[0].name_en.as_str(), p.bones[0].parent), (1, "center", NONE));
        assert_eq!(p.display_frames[0].items, [FrameItem::Bone(0)]);
        assert!(matches!(p.vertices[0].skinning, Skinning::Bdef1 { bone: 0 }));
    }

    #[test]
    fn removing_a_bone_settles_all_weights_and_fills_the_root_frame() {
        let mut p = Pmx::default();
        p.bones = [-1, 0, 1, -1].into_iter().map(|parent| bone("к", parent, [0.0; 3], [0.0; 3])).collect();
        let on = |skinning| Vertex { skinning, ..Vertex::default() };
        p.vertices = vec![
            on(Skinning::Bdef2 { bones: [2, 3], weight: 0.25 }),
            on(Skinning::Bdef4 { bones: [0, 1, 2, 3], weights: [0.1, 0.2, 0.4, 0.5] }),
            on(Skinning::Bdef2 { bones: [0, 1], weight: 0.0 }),
        ];
        p.display_frames =
            vec![DisplayFrame { name: "Root".to_owned(), special: true, items: vec![FrameItem::Bone(3)], ..DisplayFrame::default() }];
        let before = p.clone();
        remove(&mut p, List::Bones, &[]);
        assert_eq!(p, before);
        remove(&mut p, List::Bones, &[3]);
        assert_eq!(p.vertices[0].skinning, Skinning::Bdef2 { bones: [2, 2], weight: 0.75 }, "предка нет: вес у предыдущей кости");
        // Сумма четырёх весов остаётся какой была, повторы не складываются.
        assert_eq!(p.vertices[1].skinning, Skinning::Bdef4 { bones: [2, 2, 1, 0], weights: [0.5, 0.4, 0.2, 0.1] });
        assert_eq!(p.vertices[2].skinning, Skinning::Bdef1 { bone: 1 });
        assert_eq!(p.display_frames[0].items, [FrameItem::Bone(0)]);

        // Перед первой костью никого нет: её вес не пропадает, а переходит к новой первой.
        p = before;
        remove(&mut p, List::Bones, &[0]);
        assert_eq!(p.vertices[1].skinning, Skinning::Bdef4 { bones: [2, 1, 0, 0], weights: [0.5, 0.4, 0.2, 0.1] });
        assert_eq!(p.vertices[2].skinning, Skinning::Bdef1 { bone: 0 });
        assert_eq!(p.bones.iter().map(|b| b.parent).collect::<Vec<_>>(), [-1, 0, -1]);
    }

    #[test]
    fn a_linked_bone_continues_the_chain() {
        let mut p = Pmx::default();
        p.bones = vec![bone("а", -1, [0.0; 3], [0.0; 3]), bone("б", 0, [0.0; 3], [0.0; 3])];
        assert_eq!(link_bone(&mut p, 0), Some(1));
        // Хвост был смещением: он таким и остаётся.
        assert_eq!((p.bones[1].name.as_str(), p.bones[1].parent, p.bones[0].tail_bone, p.bones[2].parent), ("+а", 0, NONE, 0));
        assert!(!p.bones[0].flags.contains(BoneFlags::TAIL_IS_BONE));
        assert_eq!(copy_bone_to_end(&mut p, 0), Some(3));
        assert_eq!(p.bones.pop().unwrap().name, "а");
        assert_eq!((copy_bone(&mut p, 1), p.bones[2].name.as_str(), p.bones[3].name.as_str()), (Some(2), "+а", "б"));
        let mut chain = Pmx::default();
        chain.bones = vec![bone("а", -1, [0.0; 3], [0.0; 3]), bone("б", 0, [0.0; 3], [0.0; 3])];
        chain.bones[0].flags.set(BoneFlags::TAIL_IS_BONE, true);
        chain.bones[0].tail_bone = 1;
        link_bone(&mut chain, 0);
        assert_eq!((chain.bones[0].tail_bone, chain.bones[1].tail_bone), (1, 2));
        assert_eq!((copy_bone_to_end(&mut p, 9), link_bone(&mut p, 9)), (None, None));
        assert!(bones_before_parent(&p).is_empty());
        p.bones[0].parent = 2;
        assert_eq!(bones_before_parent(&p), [0]);
    }

    #[test]
    fn bodies_and_joints_stand_on_their_bones() {
        let mut p = Pmx::default();
        p.bones = vec![bone("а", -1, [0.0, 4.0, 0.0], [0.0, -2.0, 0.0]), bone("б", 0, [0.0, 2.0, 0.0], [0.0; 3])];
        let (bodies, joints) = base_chain(&mut p, &[0, 1, 7]);
        assert_eq!((bodies.len(), joints.len()), (2, 2));
        let first = &p.rigid_bodies[0];
        assert_eq!((first.shape, first.size, first.position), (BodyShape::Capsule, [0.4, 2.0, 0.0], [0.0, 3.0, 0.0]));
        assert_eq!((p.rigid_bodies[1].shape, p.rigid_bodies[1].size[0]), (BodyShape::Sphere, 1.0));
        assert_eq!((p.joints[1].body_a, p.joints[1].body_b, p.joints[1].position), (0, 1, [0.0, 2.0, 0.0]));
        assert_eq!(p.joints[0].body_a, NONE);
    }

    #[test]
    fn repeated_faces_differ_by_winding_and_material() {
        let p = quad();
        // Грань 2 — та же, что 0, но с другой начальной вершины; 3 вывернута.
        assert_eq!(repeated_faces(&p, &[0, 1, 2, 3], false), [2]);
        assert!(repeated_faces(&p, &[0, 1, 2, 3], true).is_empty());
    }

    #[test]
    fn faces_of_several_materials_gather_into_one_at_the_end() {
        let mut p = quad();
        assert_eq!(truncate(&mut p, &[1, 2]), Some(2));
        assert_eq!(p.materials.iter().map(|m| m.index_count).collect::<Vec<_>>(), [3, 3, 6]);
        assert_eq!(p.faces, [0, 1, 2, 2, 1, 0, 0, 2, 3, 1, 2, 0]);
        assert_eq!(truncate(&mut p, &[]), None);
    }

    #[test]
    fn a_gathered_material_keeps_the_english_name_of_its_source() {
        let mut p = quad();
        p.materials[0].name_en = "cloth".into();
        assert_eq!(truncate(&mut p, &[0]), Some(2));
        assert_eq!(p.materials[2].name_en, "cloth");
    }

    #[test]
    fn a_material_is_split_off_even_whole_and_keeps_its_names() {
        use mmd_format::pmx::{MaterialOffset, MaterialOp, Morph, MorphOffsets};
        let mut p = quad();
        p.materials[0].name_en = "cloth".into();
        let later = MaterialOffset { material: 1, ..crate::morphs::neutral_material(MaterialOp::Add) };
        p.morphs.push(Morph {
            name: "м".into(),
            name_en: "".into(),
            panel: mmd_format::pmx::MorphPanel::Other,
            offsets: MorphOffsets::Material(vec![later]),
        });
        let counts = |p: &Pmx| p.materials.iter().map(|m| m.index_count).collect::<Vec<_>>();
        let (faces, last) = (p.faces.clone(), counts(&p)[1]);
        let (name, whole) = (p.materials[0].name.clone(), counts(&p)[0]);

        // Грань другого материала не берётся.
        let own: Vec<usize> = (0..whole as usize / 3).collect();
        assert_eq!(split_material(&mut p, 1, &own), None);
        assert_eq!(split_material(&mut p, 0, &own), Some(1));
        assert_eq!((counts(&p), &p.faces), (vec![0, whole, last], &faces));
        assert_eq!((p.materials[1].name.as_str(), p.materials[1].name_en.as_str()), (name.as_str(), "cloth"));
        let MorphOffsets::Material(rows) = &p.morphs[0].offsets else { panic!() };
        assert_eq!(rows[0].material, 2);
        assert_eq!(split_material(&mut p, 1, &[0]), Some(2));
        assert_eq!(counts(&p), [0, whole - 3, 3, last]);
    }

    #[test]
    fn a_chain_is_gathered_around_the_nearest_shown_bone() {
        let mut p = Pmx::default();
        for (name, y) in [("足", 9.0), ("左ひざ", 5.0), ("足首", 1.0), ("IK", 1.5), ("скрытая", 1.5)] {
            p.bones.push(bone(name, -1, [0.0, y, 0.0], [0.0; 3]));
        }
        p.bones[4].flags.set(BoneFlags::VISIBLE, false);
        let limits = IkLimits::default();
        assert!(gather_ik(&mut p, 3, &[0, 1, 2, 3, 4], &limits));
        let ik = &p.bones[3].ik;
        assert_eq!((ik.target, ik.loop_count, ik.limit_angle), (2, 4, 45f32.to_radians()));
        assert_eq!(ik.links.iter().map(|l| (l.bone, l.limit.is_some())).collect::<Vec<_>>(), [(1, true), (0, false)]);
        assert!(!gather_ik(&mut p, 3, &[3, 4], &limits), "видимых нет");
        assert!(gather_ik(&mut p, 3, &[3, 2], &limits) && p.bones[3].ik.limit_angle.is_finite());
    }

    #[test]
    fn chain_limits_come_from_the_own_list() {
        let text = "; имя,X,X,Y,Y,Z,Z\r\n\r\n足,-90,0,x,10,-1,1\r\n足,1,2,3,4,5,6\r\nмало,1,2\r\n много,1,2,3,4,5,6,7\r\n";
        let limits = IkLimits::parse(text);
        let own = limits.of("足").unwrap();
        assert_eq!((own.lower.map(f32::to_degrees), own.upper.map(f32::to_degrees)), ([-90.0, 0.0, -1.0], [0.0, 10.0, 1.0]));
        assert_eq!(["左ひざ", "мало", " много"].map(|name| limits.of(name)), [None; 3]);

        let mut p = Pmx::default();
        for (name, y) in [("足", 9.0), ("左ひざ", 5.0), ("足首", 1.0), ("IK", 1.5)] {
            p.bones.push(bone(name, -1, [0.0, y, 0.0], [0.0; 3]));
        }
        let held = |p: &Pmx| p.bones[3].ik.links.iter().map(|l| l.limit.is_some()).collect::<Vec<_>>();
        assert!(gather_ik(&mut p, 3, &[0, 1, 2], &limits));
        assert_eq!(held(&p), [false, true]);
        // У открытого PMD пределы колен уже стоят: список заменяет и их.
        IkLimits::default().apply(&mut p);
        assert_eq!(held(&p), [true, false]);
        limits.apply(&mut p);
        assert_eq!((held(&p), p.bones[3].ik.links[1].limit), (vec![false, true], limits.of("足")));
        // Дополнить — значит не тронуть те, что стоят.
        IkLimits::default().fill(&mut p);
        assert_eq!((held(&p), p.bones[3].ik.links[1].limit), (vec![true, true], limits.of("足")));
    }

    #[test]
    fn faces_spread_over_shared_edges_only() {
        let mut p = quad();
        p.vertices.extend(vec![Vertex::default(); 4]);
        // Первая пара граней держится на ребре, третья грань касается их одной вершиной, четвёртая далеко.
        p.faces = vec![0, 1, 2, 0, 2, 3, 3, 4, 5, 5, 6, 7];
        assert_eq!(sharing_faces(&p, &[1]), [0, 1]);
        assert_eq!(sharing_faces(&p, &[2, 0]), [0, 1, 2]);
        assert!(sharing_faces(&p, &[]).is_empty());
        assert!(!swap_diagonal(&mut p, 0, 2) && !swap_diagonal(&mut p, 0, 0));
        assert!(swap_diagonal(&mut p, 0, 1));
        assert_eq!(p.faces[..6], [1, 2, 3, 3, 0, 1]);
    }

    #[test]
    fn normals_follow_faces_or_become_common() {
        let mut p = quad();
        assert_eq!(flat_normals(&mut p, &[0]), 1);
        assert_eq!(p.vertices[0].normal, [0.0, 0.0, -1.0]);
        assert_eq!(p.vertices[3].normal, [0.0, 1.0, 0.0]);
        assert!(common_normal(&mut p, &[0, 3]));
        assert_eq!(p.vertices[0].normal, p.vertices[3].normal);
    }

    #[test]
    fn uv_sets_are_copied_and_counted() {
        let mut p = quad();
        p.vertices[0].uv = [0.25, 0.5];
        assert_eq!(used_uv(&p), 0);
        assert_eq!(copy_uv(&mut p, &[0, 50], 0, 2), 1);
        assert_eq!((p.header.additional_uv_count, p.vertices[0].additional_uv[1], used_uv(&p)), (2, [0.25, 0.5, 0.0, 0.0], 2));
        copy_uv(&mut p, &[0], 1, 2);
        assert_eq!((used_uv(&p), copy_uv(&mut p, &[0], 3, 3)), (0, 0));
        p.materials[0].sphere_mode = SphereMode::SubTexture;
        assert_eq!(used_uv(&p), 1);
    }

    #[test]
    fn weights_level_out_and_go_to_the_nearest_bone() {
        let mut p = quad();
        p.bones = vec![bone("а", -1, [0.0, 0.0, 0.0], [0.0, 1.0, 0.0]), bone("б", 0, [0.8, 0.9, 0.0], [0.0; 3])];
        for (v, w) in [(0, 0.2), (1, 0.6)] {
            p.vertices[v].skinning = Skinning::Bdef2 { bones: [0, 1], weight: w };
        }
        assert_eq!(level_weight(&mut p, &[0, 1], 0, 0.5), 2);
        assert!((weights::weight_of(&p.vertices[0].skinning, 0) - 0.3).abs() < 1e-5);
        level_weight(&mut p, &[0, 1], 0, 1.0);
        assert!((weights::weight_of(&p.vertices[1].skinning, 0) - 0.4).abs() < 1e-5);
        // Вершина (0, 1) ближе к началу «б», но «а» проходит прямо через неё.
        assert_eq!(bind_to_nearest(&mut p, &[1], &[0, 1], Nearest::default()), 1);
        assert_eq!(p.vertices[1].skinning, Skinning::Bdef1 { bone: 1 });
        bind_to_nearest(&mut p, &[1], &[0, 1], Nearest { along: true, by_face: false });
        assert_eq!(p.vertices[1].skinning, Skinning::Bdef1 { bone: 0 });
        assert_eq!(bind_to_nearest(&mut p, &[0, 3], &[0, 1], Nearest { along: true, by_face: true }), 2);
        assert_eq!(bind_to_nearest(&mut p, &[0], &[], Nearest::default()), 0);
        reset_weights(&mut p, &[1, 77]);
        assert_eq!(p.vertices[1].skinning, Skinning::Bdef1 { bone: 0 });
    }

    #[test]
    fn system_frames_hold_their_places() {
        let moved = |chosen: &[usize], up: bool, edge: bool| {
            let frame = |n: usize| DisplayFrame { name: n.to_string(), special: n < 2, ..DisplayFrame::default() };
            let mut pmx = Pmx { display_frames: (0..6).map(frame).collect(), ..Pmx::default() };
            move_frames(&mut pmx, chosen, up, edge)?;
            Some(pmx.display_frames.into_iter().map(|f| f.name).collect::<String>())
        };
        for (chosen, up, edge) in
            [(&[0][..], false, false), (&[1], false, true), (&[2], true, false), (&[2, 4], true, true), (&[5], false, false)]
        {
            assert_eq!(moved(chosen, up, edge), None, "{chosen:?}");
        }
        assert_eq!(moved(&[3], true, false).as_deref(), Some("013245"));
        assert_eq!(moved(&[3, 5], true, false).as_deref(), Some("013524"));
        assert_eq!(moved(&[4], true, true).as_deref(), Some("014235"));
        assert_eq!(moved(&[2, 3], false, true).as_deref(), Some("014523"));
    }
}
