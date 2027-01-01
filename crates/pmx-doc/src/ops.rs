//! Операции над списками модели: добавление, удаление, перестановка.
//!
//! В PMX объекты ссылаются друг на друга номерами, поэтому любое изменение
//! списка сдвигает номера. Каждая операция здесь сначала описывает, куда
//! попал каждый элемент ([`Remap`]), а затем исправляет все ссылки на этот
//! список во всей модели. Ссылки на удалённый объект не остаются висеть:
//! для каждого места решено, что с ними делать.

use std::ops::Range;

use mmd_format::pmx::*;

use crate::Sections;

pub mod batch;
pub mod bone_kind;
pub mod classic;
pub mod material;
pub mod mesh;
pub mod reflect;
pub mod shape;
pub mod skeleton;
pub mod uv;

/// Куда попал каждый элемент списка после операции.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Remap {
    new_of_old: Vec<Option<usize>>,
    new_len: usize,
}

/// Что стало со ссылкой.
enum Fate {
    /// Объект на месте (возможно, под новым номером) или ссылка и не была действительной.
    Kept(i32),
    Removed,
}

impl Remap {
    /// Удаление элементов с номерами `removed`.
    pub fn removal(len: usize, removed: &[usize]) -> Self {
        let mut gone = vec![false; len];
        for &i in removed {
            if let Some(flag) = gone.get_mut(i) {
                *flag = true;
            }
        }
        let mut next = 0;
        let new_of_old = gone
            .iter()
            .map(|&gone| {
                (!gone).then(|| {
                    next += 1;
                    next - 1
                })
            })
            .collect();
        Self { new_of_old, new_len: next }
    }

    /// Перенос элемента `from` на место `to`; остальные сдвигаются.
    pub fn movement(len: usize, from: usize, to: usize) -> Self {
        let mut order: Vec<usize> = (0..len).collect();
        if from < len && to < len {
            let item = order.remove(from);
            order.insert(to, item);
        }
        let mut new_of_old = vec![None; len];
        for (new, old) in order.into_iter().enumerate() {
            new_of_old[old] = Some(new);
        }
        Self { new_of_old, new_len: len }
    }

    /// Вставка нового элемента на место `at`: элементы начиная с него сдвигаются на один.
    pub fn insertion(len: usize, at: usize) -> Self {
        Self { new_of_old: (0..len).map(|i| Some(if i >= at { i + 1 } else { i })).collect(), new_len: len + 1 }
    }

    /// Произвольный новый порядок: `order[new] = old`. Не упомянутые элементы удаляются.
    pub fn reorder(len: usize, order: &[usize]) -> Self {
        let mut new_of_old = vec![None; len];
        for (new, &old) in order.iter().enumerate() {
            new_of_old[old] = Some(new);
        }
        Self { new_of_old, new_len: order.len() }
    }

    /// Новый номер элемента; `None`, если он удалён или такого не было.
    pub fn of(&self, old: usize) -> Option<usize> {
        self.new_of_old.get(old).copied().flatten()
    }

    pub fn is_removed(&self, old: usize) -> bool {
        matches!(self.new_of_old.get(old), Some(None))
    }

    pub fn new_len(&self) -> usize {
        self.new_len
    }

    /// Две перестановки подряд как одна.
    pub fn then(&self, next: &Self) -> Self {
        Self { new_of_old: self.new_of_old.iter().map(|new| new.and_then(|i| next.of(i))).collect(), new_len: next.new_len }
    }

    /// Ссылки «нет» (-1) и ссылки за пределы списка не трогаются: первая
    /// осмысленна, вторая уже была ошибкой, и молча превращать её в
    /// ссылку на случайный объект нельзя.
    fn fate(&self, old: i32) -> Fate {
        match usize::try_from(old).ok().and_then(|i| self.new_of_old.get(i)) {
            Some(Some(new)) => Fate::Kept(*new as i32),
            Some(None) => Fate::Removed,
            None => Fate::Kept(old),
        }
    }

    /// Исправить ссылку на месте. Возвращает `false`, если объект удалён.
    fn keep(&self, reference: &mut i32) -> bool {
        match self.fate(*reference) {
            Fate::Kept(new) => {
                *reference = new;
                true
            }
            Fate::Removed => false,
        }
    }

    /// Исправить ссылку; если объект удалён, подставить `fallback`.
    fn retarget(&self, reference: &mut i32, fallback: i32) {
        if !self.keep(reference) {
            *reference = fallback;
        }
    }

    fn keep_vertex(&self, vertex: &mut u32) -> bool {
        match self.new_of_old.get(*vertex as usize) {
            Some(Some(new)) => {
                *vertex = *new as u32;
                true
            }
            Some(None) => false,
            None => true,
        }
    }

    /// Переставить и удалить элементы самого списка. Для вставки не годится:
    /// новый элемент добавляется отдельно.
    pub fn apply<T>(&self, list: &mut Vec<T>) {
        let mut slots: Vec<Option<T>> = (0..self.new_len).map(|_| None).collect();
        for (old, item) in std::mem::take(list).into_iter().enumerate() {
            if let Some(new) = self.of(old) {
                slots[new] = Some(item);
            }
        }
        *list = slots.into_iter().flatten().collect();
    }
}

/// Список, с которым работает операция.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum List {
    Textures,
    Materials,
    Bones,
    Morphs,
    Frames,
    Bodies,
    Joints,
    SoftBodies,
}

/// Все списки в порядке вкладок редактора.
pub const LISTS: [List; 8] =
    [List::Textures, List::Materials, List::Bones, List::Morphs, List::Frames, List::Bodies, List::Joints, List::SoftBodies];

impl List {
    pub fn len(self, pmx: &Pmx) -> usize {
        match self {
            List::Textures => pmx.textures.len(),
            List::Materials => pmx.materials.len(),
            List::Bones => pmx.bones.len(),
            List::Morphs => pmx.morphs.len(),
            List::Frames => pmx.display_frames.len(),
            List::Bodies => pmx.rigid_bodies.len(),
            List::Joints => pmx.joints.len(),
            List::SoftBodies => pmx.soft_bodies.len(),
        }
    }

    /// Разделы, которые может затронуть операция над этим списком.
    pub fn sections(self) -> Sections {
        match self {
            List::Textures => Sections::TEXTURES | Sections::MATERIALS,
            List::Materials => Sections::MATERIALS | Sections::FACES | Sections::VERTICES | Sections::MORPHS | Sections::SOFT_BODIES,
            List::Bones => Sections::BONES | Sections::VERTICES | Sections::MORPHS | Sections::FRAMES | Sections::BODIES,
            List::Morphs => Sections::MORPHS | Sections::FRAMES,
            List::Frames => Sections::FRAMES,
            List::Bodies => Sections::BODIES | Sections::JOINTS | Sections::MORPHS | Sections::SOFT_BODIES,
            List::Joints => Sections::JOINTS,
            List::SoftBodies => Sections::SOFT_BODIES,
        }
    }

    /// Можно ли создать в этом списке новый пустой объект.
    /// Материал без граней бессмыслен, поэтому материалы только удаляются и переставляются.
    pub fn can_add(self) -> bool {
        self != List::Materials
    }

    /// Можно ли дублировать объект. Копия материала потребовала бы копии
    /// его граней, а копия пути к текстуре ничего не даёт.
    pub fn can_duplicate(self) -> bool {
        !matches!(self, List::Materials | List::Textures)
    }
}

/// Побочные последствия удаления, о которых стоит сказать человеку.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Removal {
    /// Соединения, оставшиеся без тела и удалённые вместе с ним.
    pub joints: usize,
    /// Вершины, которые принадлежали только удалённым материалам.
    pub vertices: usize,
    /// Треугольники удалённых материалов.
    pub triangles: usize,
}

// ───────────────────────────── исправление ссылок ─────────────────────────────

pub(crate) fn skinning_bones(skinning: &mut Skinning) -> &mut [i32] {
    match skinning {
        Skinning::Bdef1 { bone } => std::slice::from_mut(bone),
        Skinning::Bdef2 { bones, .. } | Skinning::Sdef { bones, .. } => &mut bones[..],
        Skinning::Bdef4 { bones, .. } | Skinning::Qdef { bones, .. } => &mut bones[..],
    }
}

/// Ссылки на кости. `heirs[old]` — кому достаётся то, что держалось на удалённой
/// кости: её ближайший уцелевший предок (новый номер) или -1.
fn retarget_bones(pmx: &mut Pmx, map: &Remap, heirs: &[i32]) {
    let heir = |old: i32| usize::try_from(old).ok().and_then(|i| heirs.get(i)).copied().unwrap_or(-1);
    // Вершина обязана на что-то опираться: если предка нет, берётся первая кость.
    let anchor = |old: i32| match heir(old) {
        -1 if map.new_len > 0 => 0,
        other => other,
    };
    for vertex in &mut pmx.vertices {
        for bone in skinning_bones(&mut vertex.skinning) {
            let old = *bone;
            map.retarget(bone, anchor(old));
        }
    }
    for bone in &mut pmx.bones {
        let old = bone.parent;
        map.retarget(&mut bone.parent, heir(old));
        map.retarget(&mut bone.tail_bone, NONE);
        if !map.keep(&mut bone.inherit_parent) {
            // Наследовать больше не от кого: флаги снимаются, чтобы не осталось
            // включённого наследования со ссылкой в никуда.
            bone.inherit_parent = NONE;
            for flag in [BoneFlags::INHERIT_ROTATION, BoneFlags::INHERIT_TRANSLATION, BoneFlags::INHERIT_LOCAL] {
                bone.flags.set(flag, false);
            }
        }
        map.retarget(&mut bone.ik.target, NONE);
        bone.ik.links.retain_mut(|link| map.keep(&mut link.bone));
    }
    for morph in &mut pmx.morphs {
        if let MorphOffsets::Bone(offsets) = &mut morph.offsets {
            offsets.retain_mut(|o| map.keep(&mut o.bone));
        }
    }
    for frame in &mut pmx.display_frames {
        frame.items.retain_mut(|item| match item {
            FrameItem::Bone(bone) => map.keep(bone),
            FrameItem::Morph(_) => true,
        });
    }
    for body in &mut pmx.rigid_bodies {
        let old = body.bone;
        map.retarget(&mut body.bone, heir(old));
    }
}

fn retarget_morphs(pmx: &mut Pmx, map: &Remap) {
    for morph in &mut pmx.morphs {
        if let MorphOffsets::Group(offsets) | MorphOffsets::Flip(offsets) = &mut morph.offsets {
            offsets.retain_mut(|o| map.keep(&mut o.morph));
        }
    }
    for frame in &mut pmx.display_frames {
        frame.items.retain_mut(|item| match item {
            FrameItem::Morph(morph) => map.keep(morph),
            FrameItem::Bone(_) => true,
        });
    }
}

/// Ссылки на тела. Возвращает число соединений, удалённых вместе с телом.
fn retarget_bodies(pmx: &mut Pmx, map: &Remap) -> usize {
    let before = pmx.joints.len();
    // Соединение без одного из тел бессмысленно и роняет физику в MMD.
    pmx.joints.retain_mut(|joint| {
        let a = map.keep(&mut joint.body_a);
        let b = map.keep(&mut joint.body_b);
        a && b
    });
    for morph in &mut pmx.morphs {
        if let MorphOffsets::Impulse(offsets) = &mut morph.offsets {
            offsets.retain_mut(|o| map.keep(&mut o.rigid_body));
        }
    }
    for soft in &mut pmx.soft_bodies {
        soft.anchors.retain_mut(|anchor| map.keep(&mut anchor.rigid_body));
    }
    before - pmx.joints.len()
}

fn retarget_materials(pmx: &mut Pmx, map: &Remap) {
    for morph in &mut pmx.morphs {
        if let MorphOffsets::Material(offsets) = &mut morph.offsets {
            offsets.retain_mut(|o| map.keep(&mut o.material));
        }
    }
    for soft in &mut pmx.soft_bodies {
        map.retarget(&mut soft.material, NONE);
    }
}

fn retarget_textures(pmx: &mut Pmx, map: &Remap) {
    for material in &mut pmx.materials {
        map.retarget(&mut material.texture, NONE);
        map.retarget(&mut material.sphere, NONE);
        if let Toon::Texture(index) = &mut material.toon {
            map.retarget(index, NONE);
        }
    }
}

fn retarget_vertices(pmx: &mut Pmx, map: &Remap) {
    for index in &mut pmx.faces {
        map.keep_vertex(index);
    }
    for morph in &mut pmx.morphs {
        match &mut morph.offsets {
            MorphOffsets::Vertex(offsets) => offsets.retain_mut(|o| map.keep_vertex(&mut o.vertex)),
            MorphOffsets::Uv { offsets, .. } => offsets.retain_mut(|o| map.keep_vertex(&mut o.vertex)),
            _ => {}
        }
    }
    for soft in &mut pmx.soft_bodies {
        soft.anchors.retain_mut(|anchor| map.keep_vertex(&mut anchor.vertex));
        soft.pins.retain_mut(|pin| map.keep_vertex(pin));
    }
}

/// Исправить ссылки на список по готовой карте (без удалений с наследниками).
fn retarget(pmx: &mut Pmx, list: List, map: &Remap) -> usize {
    match list {
        List::Textures => retarget_textures(pmx, map),
        List::Materials => retarget_materials(pmx, map),
        List::Bones => retarget_bones(pmx, map, &[]),
        List::Morphs => retarget_morphs(pmx, map),
        List::Bodies => return retarget_bodies(pmx, map),
        List::Frames | List::Joints | List::SoftBodies => {}
    }
    0
}

fn apply(pmx: &mut Pmx, list: List, map: &Remap) {
    match list {
        List::Textures => map.apply(&mut pmx.textures),
        List::Materials => map.apply(&mut pmx.materials),
        List::Bones => map.apply(&mut pmx.bones),
        List::Morphs => map.apply(&mut pmx.morphs),
        List::Frames => map.apply(&mut pmx.display_frames),
        List::Bodies => map.apply(&mut pmx.rigid_bodies),
        List::Joints => map.apply(&mut pmx.joints),
        List::SoftBodies => map.apply(&mut pmx.soft_bodies),
    }
}

// ───────────────────────────── грани материалов ─────────────────────────────

/// Какой участок списка граней принадлежит каждому материалу. Заявленное
/// число граней может не сходиться с реальным, поэтому участки обрезаются.
pub(crate) fn material_ranges(pmx: &Pmx) -> Vec<Range<usize>> {
    let total = pmx.faces.len();
    let mut cursor = 0usize;
    pmx.materials
        .iter()
        .map(|m| {
            let start = cursor.min(total);
            cursor = cursor.saturating_add(usize::try_from(m.index_count).unwrap_or(0));
            start..cursor.min(total)
        })
        .collect()
}

/// Пересобрать список граней под новый порядок материалов (`order[new] = old`).
/// Грани, не принадлежащие ни одному материалу, остаются в хвосте.
fn reorder_faces(pmx: &mut Pmx, ranges: &[Range<usize>], order: &[usize]) {
    let owned_end = ranges.last().map_or(0, |r| r.end);
    let mut faces = Vec::with_capacity(pmx.faces.len());
    for &old in order {
        faces.extend_from_slice(&pmx.faces[ranges[old].clone()]);
    }
    faces.extend_from_slice(&pmx.faces[owned_end..]);
    pmx.faces = faces;
}

fn remove_materials(pmx: &mut Pmx, removed: &[usize]) -> (Remap, Removal) {
    let map = Remap::removal(pmx.materials.len(), removed);
    let ranges = material_ranges(pmx);

    // Вершины удаляются, только если они принадлежали удаляемым граням и
    // больше никому не нужны. Вершины, которые и раньше были ничьими, остаются.
    let mut doomed = vec![false; pmx.vertices.len()];
    let mut triangles = 0;
    for (old, range) in ranges.iter().enumerate() {
        if map.is_removed(old) {
            triangles += range.len() / 3;
            for &v in &pmx.faces[range.clone()] {
                if let Some(flag) = doomed.get_mut(v as usize) {
                    *flag = true;
                }
            }
        }
    }
    let order: Vec<usize> = (0..ranges.len()).filter(|&old| !map.is_removed(old)).collect();
    reorder_faces(pmx, &ranges, &order);
    for &v in &pmx.faces {
        if let Some(flag) = doomed.get_mut(v as usize) {
            *flag = false;
        }
    }
    let doomed: Vec<usize> = doomed.iter().enumerate().filter(|(_, d)| **d).map(|(i, _)| i).collect();
    let vertex_map = Remap::removal(pmx.vertices.len(), &doomed);
    retarget_vertices(pmx, &vertex_map);
    vertex_map.apply(&mut pmx.vertices);

    retarget_materials(pmx, &map);
    map.apply(&mut pmx.materials);
    (map, Removal { vertices: doomed.len(), triangles, joints: 0 })
}

/// Ближайший уцелевший предок (новый номер) каждой удаляемой кости; −1 — его нет.
fn bone_heirs(pmx: &Pmx, map: &Remap) -> Vec<i32> {
    let len = pmx.bones.len();
    (0..len)
        .map(|start| {
            if !map.is_removed(start) {
                return NONE;
            }
            let mut current = start;
            for _ in 0..len {
                let Some(parent) = usize::try_from(pmx.bones[current].parent).ok().filter(|p| *p < len) else { break };
                if let Some(new) = map.of(parent) {
                    return new as i32;
                }
                current = parent;
            }
            NONE
        })
        .collect()
}

fn remove_bones(pmx: &mut Pmx, removed: &[usize]) -> Remap {
    let map = Remap::removal(pmx.bones.len(), removed);
    let heirs = bone_heirs(pmx, &map);
    retarget_bones(pmx, &map, &heirs);
    map.apply(&mut pmx.bones);
    map
}

// ───────────────────────────── операции ─────────────────────────────

/// Удалить объекты с номерами `indices`.
pub fn remove(pmx: &mut Pmx, list: List, indices: &[usize]) -> (Remap, Removal) {
    match list {
        List::Materials => remove_materials(pmx, indices),
        List::Bones => (remove_bones(pmx, indices), Removal::default()),
        _ => {
            let map = Remap::removal(list.len(pmx), indices);
            let joints = retarget(pmx, list, &map);
            apply(pmx, list, &map);
            (map, Removal { joints, ..Removal::default() })
        }
    }
}

/// Перенести объект с места `from` на место `to`. Все ссылки продолжают
/// указывать на те же объекты.
pub fn move_item(pmx: &mut Pmx, list: List, from: usize, to: usize) -> Remap {
    let len = list.len(pmx);
    let map = Remap::movement(len, from, to);
    if from >= len || to >= len || from == to {
        return map;
    }
    if list == List::Materials {
        let ranges = material_ranges(pmx);
        let mut order: Vec<usize> = (0..len).collect();
        let item = order.remove(from);
        order.insert(to, item);
        reorder_faces(pmx, &ranges, &order);
    }
    retarget(pmx, list, &map);
    apply(pmx, list, &map);
    map
}

/// Освободить место `at` под новый объект: ссылки на всё, что стоит дальше, сдвигаются.
pub(crate) fn make_room(pmx: &mut Pmx, list: List, at: usize) -> usize {
    let len = list.len(pmx);
    let at = at.min(len);
    retarget(pmx, list, &Remap::insertion(len, at));
    at
}

/// Добавить новый объект на место `at` (или в конец, если `at` больше длины
/// списка). `after` — объект, рядом с которым добавляют: новая кость
/// становится его потомком. Возвращает номер нового объекта.
pub fn add(pmx: &mut Pmx, list: List, at: usize, after: Option<usize>) -> Option<usize> {
    if !list.can_add() {
        return None;
    }
    let at = make_room(pmx, list, at);
    match list {
        List::Textures => pmx.textures.insert(at, "текстура.png".to_owned()),
        List::Bones => {
            // `after` стоит перед местом вставки, его номер не сдвинулся.
            let parent = after.filter(|&i| i < at && i < pmx.bones.len());
            let bone = Bone {
                name: "Новая кость".to_owned(),
                name_en: "new bone".to_owned(),
                parent: parent.map_or(NONE, |i| i as i32),
                position: parent.map_or([0.0; 3], |i| pmx.bones[i].position),
                tail_offset: [0.0, 1.0, 0.0],
                ..Bone::default()
            };
            pmx.bones.insert(at, bone);
        }
        List::Morphs => pmx.morphs.insert(
            at,
            Morph {
                // Новый морф встаёт на ту же панель, что и выбранный.
                panel: after.and_then(|i| pmx.morphs.get(i)).map_or(MorphPanel::Other, |m| m.panel),
                name: "Новый морф".to_owned(),
                name_en: "new morph".to_owned(),
                offsets: MorphOffsets::Vertex(Vec::new()),
            },
        ),
        List::Frames => pmx
            .display_frames
            .insert(at, DisplayFrame { name: "Новая рамка".to_owned(), name_en: "new frame".to_owned(), ..DisplayFrame::default() }),
        List::Bodies => {
            pmx.rigid_bodies.insert(at, RigidBody { name: "Новое тело".to_owned(), name_en: "new body".to_owned(), ..RigidBody::default() })
        }
        List::Joints => {
            pmx.joints.insert(at, Joint { name: "Новое соединение".to_owned(), name_en: "new joint".to_owned(), ..Joint::default() })
        }
        List::SoftBodies => pmx.soft_bodies.insert(
            at,
            SoftBody { name: "Новое мягкое тело".to_owned(), name_en: "new soft body".to_owned(), ..SoftBody::default() },
        ),
        List::Materials => return None,
    }
    Some(at)
}

/// Сделать копию объекта сразу после него. Возвращает номер копии.
pub fn duplicate(pmx: &mut Pmx, list: List, index: usize) -> Option<usize> {
    if !list.can_duplicate() || index >= list.len(pmx) {
        return None;
    }
    let at = make_room(pmx, list, index + 1);
    // Оригинал стоит перед местом вставки, и его собственные ссылки уже исправлены.
    fn copy<T: Clone>(items: &mut Vec<T>, index: usize, rename: impl FnOnce(&mut T)) {
        let mut item = items[index].clone();
        rename(&mut item);
        items.insert(index + 1, item);
    }
    match list {
        List::Bones => copy(&mut pmx.bones, index, |b| b.name.push('+')),
        List::Morphs => copy(&mut pmx.morphs, index, |m| m.name.push('+')),
        List::Frames => copy(&mut pmx.display_frames, index, |f| {
            f.name.push('+');
            // Системных рамок ровно две; копия — обычная рамка без содержимого,
            // иначе её элементы повторяли бы элементы оригинала.
            f.special = false;
            f.items.clear();
        }),
        List::Bodies => copy(&mut pmx.rigid_bodies, index, |b| b.name.push('+')),
        List::Joints => copy(&mut pmx.joints, index, |j| j.name.push('+')),
        List::SoftBodies => copy(&mut pmx.soft_bodies, index, |b| b.name.push('+')),
        List::Textures | List::Materials => return None,
    }
    Some(at)
}

/// Сдвинуть объекты `indices` на одно место вверх или вниз, сохраняя их
/// порядок между собой. Объект, упёршийся в край списка или в другой
/// выбранный, остаётся на месте. `None`, если ничего не сдвинулось.
pub fn move_many(pmx: &mut Pmx, list: List, indices: &[usize], up: bool) -> Option<Remap> {
    move_grouped(pmx, list, indices, &vec![0; list.len(pmx)], up)
}

/// То же, но объект сдвигается относительно соседей по своей группе: места
/// остальных групп в списке не меняются. `groups` — группа каждого объекта.
pub fn move_grouped(pmx: &mut Pmx, list: List, indices: &[usize], groups: &[usize], up: bool) -> Option<Remap> {
    let len = list.len(pmx);
    if groups.len() != len {
        return None;
    }
    let mut chosen = vec![false; len];
    for &i in indices {
        if let Some(flag) = chosen.get_mut(i) {
            *flag = true;
        }
    }
    let mut order: Vec<usize> = (0..len).collect();
    let mut step = |from: usize, to: usize| {
        if chosen[from] && !chosen[to] {
            order.swap(from, to);
            chosen.swap(from, to);
        }
    };
    let mut places = vec![Vec::new(); groups.iter().max().map_or(0, |g| g + 1)];
    groups.iter().enumerate().for_each(|(i, g)| places[*g].push(i));
    for places in &places {
        if up {
            places.windows(2).for_each(|pair| step(pair[1], pair[0]));
        } else {
            places.windows(2).rev().for_each(|pair| step(pair[0], pair[1]));
        }
    }
    rearrange(pmx, list, &order)
}

/// Поднять объекты в самое начало списка или опустить в самый конец. Порядок между собой они сохраняют.
pub fn move_to_edge(pmx: &mut Pmx, list: List, indices: &[usize], top: bool) -> Option<Remap> {
    let (chosen, rest): (Vec<usize>, Vec<usize>) = (0..list.len(pmx)).partition(|i| indices.contains(i));
    let order: Vec<usize> = if top { chosen.into_iter().chain(rest).collect() } else { rest.into_iter().chain(chosen).collect() };
    rearrange(pmx, list, &order)
}

/// Порядок строк, когда выбранные собираются в один сплошной блок, как в старом редакторе: встают перед
/// строкой над первой из них или после строки под последней, а с `edge` — у края списка. `None`, если
/// первая (вверх) или последняя (вниз) уже у края: тогда не двигается ничего.
pub fn block_order(len: usize, indices: &[usize], up: bool, edge: bool) -> Option<Vec<usize>> {
    let (chosen, mut rest): (Vec<usize>, Vec<usize>) = (0..len).partition(|i| indices.contains(i));
    let (first, last) = (*chosen.first()?, *chosen.last()?);
    let at = match (up, edge) {
        (true, _) if first == 0 => return None,
        (false, _) if last + 1 == len => return None,
        (true, true) => 0,
        (true, false) => first - 1,
        (false, true) => rest.len(),
        // Выше места вставки остаются все невыбранные до строки под последней включительно.
        (false, false) => last + 2 - chosen.len(),
    };
    rest.splice(at..at, chosen);
    Some(rest)
}

/// Передвинуть объекты блоком — см. [`block_order`].
pub fn move_block(pmx: &mut Pmx, list: List, indices: &[usize], up: bool, edge: bool) -> Option<Remap> {
    rearrange(pmx, list, &block_order(list.len(pmx), indices, up, edge)?)
}

/// Поставить объекты в порядке `order`. `None`, если они уже так стоят.
fn rearrange(pmx: &mut Pmx, list: List, order: &[usize]) -> Option<Remap> {
    if order.iter().enumerate().all(|(new, &old)| new == old) {
        return None;
    }
    let map = Remap::reorder(order.len(), order);
    if list == List::Materials {
        let ranges = material_ranges(pmx);
        reorder_faces(pmx, &ranges, order);
    }
    retarget(pmx, list, &map);
    apply(pmx, list, &map);
    Some(map)
}

/// Сделать копии объектов `indices`, каждую сразу после своего оригинала.
/// Возвращает номера копий. Копии ссылаются на то же, на что и оригиналы.
pub fn duplicate_many(pmx: &mut Pmx, list: List, indices: &[usize]) -> Vec<usize> {
    if !list.can_duplicate() {
        return Vec::new();
    }
    let len = list.len(pmx);
    let mut sorted: Vec<usize> = indices.iter().copied().filter(|&i| i < len).collect();
    sorted.sort_unstable();
    sorted.dedup();
    // С конца: вставка копии не сдвигает оригиналы, стоящие раньше.
    for &i in sorted.iter().rev() {
        duplicate(pmx, list, i);
    }
    sorted.iter().enumerate().map(|(earlier, &i)| i + earlier + 1).collect()
}

/// Сколько раз каждая текстура используется материалами.
pub fn texture_usage(pmx: &Pmx) -> Vec<usize> {
    let mut usage = vec![0usize; pmx.textures.len()];
    let mut count = |index: i32| {
        if let Some(slot) = usize::try_from(index).ok().and_then(|i| usage.get_mut(i)) {
            *slot += 1;
        }
    };
    for material in &pmx.materials {
        count(material.texture);
        count(material.sphere);
        if let Toon::Texture(index) = material.toon {
            count(index);
        }
    }
    usage
}

/// Убрать из таблицы текстуры, на которые не ссылается ни один материал.
/// Возвращает, сколько убрано.
pub fn remove_unused_textures(pmx: &mut Pmx) -> usize {
    let unused: Vec<usize> = texture_usage(pmx).iter().enumerate().filter(|(_, n)| **n == 0).map(|(i, _)| i).collect();
    if !unused.is_empty() {
        remove(pmx, List::Textures, &unused);
    }
    unused.len()
}

/// Удалить вершины вместе с треугольниками, в которые они входят.
/// Возвращает карту вершин и число удалённых треугольников.
pub fn remove_vertices(pmx: &mut Pmx, removed: &[usize]) -> (Remap, Removal) {
    let map = Remap::removal(pmx.vertices.len(), removed);
    let gone = |tri: &[u32]| tri.iter().any(|v| map.is_removed(*v as usize));
    let ranges = material_ranges(pmx);
    let owned_end = ranges.last().map_or(0, |r| r.end);
    let mut faces = Vec::with_capacity(pmx.faces.len());
    let mut triangles = 0;
    // Грани разбираются по материалам: у каждого материала свой счётчик граней.
    for (material, range) in pmx.materials.iter_mut().zip(&ranges) {
        let before = faces.len();
        for tri in pmx.faces[range.clone()].chunks(3) {
            if gone(tri) {
                triangles += 1;
            } else {
                faces.extend_from_slice(tri);
            }
        }
        material.index_count = (faces.len() - before) as i32;
    }
    for tri in pmx.faces[owned_end..].chunks(3) {
        if gone(tri) {
            triangles += 1;
        } else {
            faces.extend_from_slice(tri);
        }
    }
    pmx.faces = faces;
    retarget_vertices(pmx, &map);
    map.apply(&mut pmx.vertices);
    let vertices = map.new_of_old.len() - map.new_len;
    (map, Removal { vertices, triangles, joints: 0 })
}

/// То же вместе с опустевшими материалами и морфами, см. [`classic::drop_empty`].
pub const VERTEX_REMOVAL_CLASSIC: Sections = VERTEX_REMOVAL_SECTIONS.union(Sections::FRAMES);

/// Разделы, которые затрагивает удаление вершин.
pub const VERTEX_REMOVAL_SECTIONS: Sections =
    Sections::VERTICES.union(Sections::FACES).union(Sections::MATERIALS).union(Sections::MORPHS).union(Sections::SOFT_BODIES);
