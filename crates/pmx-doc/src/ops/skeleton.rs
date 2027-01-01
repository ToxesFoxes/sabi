//! Правка скелета: дублирование и промежуточные кости, оси, кости по
//! вершинам, зеркальные пары, поперечные соединения юбок.

use std::collections::{BTreeSet, HashMap};

use glam::Vec3;
use mmd_format::pmx::*;

use super::mesh::other_side;
use super::{List, make_room};
use crate::Sections;
use crate::weights;

/// Разделы, которые меняет вставка костей.
pub const SECTIONS: Sections =
    Sections::BONES.union(Sections::VERTICES).union(Sections::MORPHS).union(Sections::FRAMES).union(Sections::BODIES);
/// Разделы, которые меняет создание зеркальных пар.
pub const MIRROR_SECTIONS: Sections = SECTIONS.union(Sections::JOINTS).union(Sections::SOFT_BODIES);

fn bone_at(pmx: &Pmx, index: i32) -> Option<usize> {
    usize::try_from(index).ok().filter(|i| *i < pmx.bones.len())
}

/// Вставить кость на место `at`; все ссылки сдвигаются. Ссылки самой кости
/// должны быть уже в новой нумерации.
fn insert(pmx: &mut Pmx, at: usize, bone: Bone) {
    make_room(pmx, List::Bones, at);
    pmx.bones.insert(at, bone);
}

/// Записать новую кость в ту рамку, где стоит кость `next_to`.
fn frame_next_to(pmx: &mut Pmx, bone: usize, next_to: usize) {
    for frame in &mut pmx.display_frames {
        if let Some(at) = frame.items.iter().position(|i| *i == FrameItem::Bone(next_to as i32)) {
            frame.items.insert(at + 1, FrameItem::Bone(bone as i32));
            return;
        }
    }
}

/// Кости и все их потомки.
pub fn with_children(pmx: &Pmx, bones: &[usize]) -> Vec<usize> {
    let mut taken: BTreeSet<usize> = bones.iter().copied().filter(|b| *b < pmx.bones.len()).collect();
    loop {
        let more: Vec<usize> = (0..pmx.bones.len())
            .filter(|i| !taken.contains(i) && bone_at(pmx, pmx.bones[*i].parent).is_some_and(|p| taken.contains(&p)))
            .collect();
        if more.is_empty() {
            return taken.into_iter().collect();
        }
        taken.extend(more);
    }
}

/// Номер парной кости с другой стороны: по имени, а если имя стороны не
/// называет — по зеркальному положению.
pub fn mirrored_bone(pmx: &Pmx, bone: usize) -> Option<usize> {
    let own = pmx.bones.get(bone)?;
    if let Some(name) = other_side(&own.name) {
        return pmx.bones.iter().position(|b| b.name == name);
    }
    let wanted = Vec3::from(own.position) * Vec3::new(-1.0, 1.0, 1.0);
    if own.position[0].abs() < 1e-3 {
        return None;
    }
    pmx.bones.iter().position(|b| (Vec3::from(b.position) - wanted).length() < 1e-2)
}

/// Что достаётся копии кости.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Copies {
    /// Простая кость без IK и наследования, в той же рамке, что и исходная.
    Plain,
    /// Всё, как у исходной, вместе с IK и наследованием. В рамки такая копия не попадает.
    Whole,
}

/// Дублировать кости. С `above` копия становится родителем оригинала
/// («имя-»), иначе — его потомком, к которому переходят прежние потомки
/// («имя+»). Возвращает номера копий.
pub fn duplicate(pmx: &mut Pmx, bones: &[usize], above: bool, copies: Copies) -> Vec<usize> {
    let chosen: BTreeSet<usize> = bones.iter().copied().filter(|b| *b < pmx.bones.len()).collect();
    let mut made: Vec<usize> = Vec::new();
    for (shift, bone) in chosen.into_iter().enumerate() {
        let at = bone + shift + usize::from(!above);
        // Копия снимается после вставки: тогда её ссылки уже в новой нумерации.
        insert(pmx, at, Bone::default());
        let (original, copy) = if above { (at + 1, at) } else { (at - 1, at) };
        let mut double = pmx.bones[original].clone();
        double.name.push(if above { '-' } else { '+' });
        if copies == Copies::Plain {
            double.flags.set(BoneFlags::IK, false);
            double.ik = Ik::default();
            // Наследование остаётся у одной из двух костей, иначе оно сработало бы дважды.
            for flag in [BoneFlags::INHERIT_ROTATION, BoneFlags::INHERIT_TRANSLATION, BoneFlags::INHERIT_LOCAL] {
                double.flags.set(flag, false);
            }
            double.inherit_parent = NONE;
        }
        pmx.bones[copy] = double;
        if above {
            pmx.bones[original].parent = copy as i32;
            pmx.bones[copy].flags.set(BoneFlags::TAIL_IS_BONE, true);
            pmx.bones[copy].tail_bone = original as i32;
            for i in (0..pmx.bones.len()).filter(|i| *i != copy) {
                if pmx.bones[i].flags.contains(BoneFlags::TAIL_IS_BONE) && pmx.bones[i].tail_bone == original as i32 {
                    pmx.bones[i].tail_bone = copy as i32;
                }
            }
        } else {
            for i in (0..pmx.bones.len()).filter(|i| *i != copy) {
                if pmx.bones[i].parent == original as i32 {
                    pmx.bones[i].parent = copy as i32;
                }
            }
            pmx.bones[copy].parent = original as i32;
            if copies == Copies::Whole && pmx.bones[original].flags.contains(BoneFlags::TAIL_IS_BONE) {
                pmx.bones[original].tail_bone = copy as i32;
            }
        }
        if copies == Copies::Plain {
            frame_next_to(pmx, copy, original);
        }
        made.iter_mut().for_each(|m| *m = *m + usize::from(*m >= at));
        made.push(copy);
    }
    made
}

/// Вставить кость посередине между каждой выбранной костью и её выбранным
/// родителем. Возвращает номера новых костей.
pub fn intermediate(pmx: &mut Pmx, bones: &[usize], copies: Copies) -> Vec<usize> {
    let chosen: BTreeSet<usize> = bones.iter().copied().filter(|b| *b < pmx.bones.len()).collect();
    let pairs: Vec<(usize, usize)> =
        chosen.iter().filter_map(|b| Some((*b, bone_at(pmx, pmx.bones[*b].parent).filter(|p| chosen.contains(p))?))).collect();
    let mut made: Vec<usize> = Vec::new();
    for (child, parent) in pairs {
        // Номера сдвинуты уже вставленными костями.
        let shift = |i: usize, made: &[usize]| {
            let mut sorted = made.to_vec();
            sorted.sort_unstable();
            sorted.iter().fold(i, |i, m| i + usize::from(*m <= i))
        };
        let (child, parent) = (shift(child, &made), shift(parent, &made));
        insert(pmx, child, Bone::default());
        let (new, child, parent) = (child, child + 1, if parent >= child { parent + 1 } else { parent });
        let (a, b) = (Vec3::from(pmx.bones[parent].position), Vec3::from(pmx.bones[child].position));
        let mut bone = pmx.bones[child].clone();
        bone.name = format!("{}-{}", pmx.bones[parent].name, pmx.bones[child].name);
        bone.name_en.clear();
        bone.position = ((a + b) * 0.5).into();
        if copies == Copies::Plain {
            bone.flags = BoneFlags::ROTATABLE | BoneFlags::VISIBLE | BoneFlags::ENABLED | BoneFlags::TAIL_IS_BONE;
            bone.ik = Ik::default();
            bone.inherit_parent = NONE;
        } else if !bone.flags.contains(BoneFlags::VISIBLE) {
            bone.flags = pmx.bones[parent].flags;
            if bone.flags.contains(BoneFlags::IK) {
                super::classic::fresh_ik(&mut bone);
            }
        }
        bone.parent = parent as i32;
        bone.tail_bone = child as i32;
        pmx.bones[new] = bone;
        pmx.bones[child].parent = new as i32;
        if pmx.bones[parent].tail_bone == child as i32 {
            pmx.bones[parent].tail_bone = new as i32;
        }
        if copies == Copies::Plain {
            frame_next_to(pmx, new, child);
        }
        made.iter_mut().for_each(|m| *m += usize::from(*m >= new));
        made.push(new);
    }
    made
}

/// Операционные кости: перед каждой костью встаёт «имя_op», а сама кость
/// наследует её движение. Так к кости добавляют второй независимый рычаг.
/// У простой копии уровень — как у кости, а наследование полное; с `Copies::Whole` уровень нулевой,
/// доля наследования остаётся записанной, а в рамки рычаг не попадает.
pub fn operation(pmx: &mut Pmx, bones: &[usize], copies: Copies) -> Vec<usize> {
    let chosen: BTreeSet<usize> = bones.iter().copied().filter(|b| *b < pmx.bones.len()).collect();
    let mut made = Vec::new();
    for bone in chosen {
        let bone = bone + made.len();
        let own = &pmx.bones[bone];
        let has = |flag| own.flags.contains(flag);
        let (turns, moves) = (has(BoneFlags::ROTATABLE), has(BoneFlags::MOVABLE));
        if own.has_inherit() || !(turns || moves) {
            continue;
        }
        let layer = if copies == Copies::Plain { own.layer } else { 0 };
        let mut lever = Bone { name: format!("{}_op", own.name), position: own.position, parent: own.parent, layer, ..Bone::default() };
        lever.parent += i32::from(lever.parent >= bone as i32);
        lever.flags = BoneFlags::VISIBLE | BoneFlags::ENABLED;
        lever.flags.set(BoneFlags::ROTATABLE, turns);
        lever.flags.set(BoneFlags::MOVABLE, moves);
        insert(pmx, bone, lever);
        let own = &mut pmx.bones[bone + 1];
        own.flags.set(BoneFlags::INHERIT_ROTATION, turns);
        own.flags.set(BoneFlags::INHERIT_TRANSLATION, moves);
        own.inherit_parent = bone as i32;
        if copies == Copies::Plain {
            own.inherit_ratio = 1.0;
            frame_next_to(pmx, bone, bone + 1);
        }
        made.push(bone);
    }
    made
}

/// Направление кости: к хвосту.
fn direction(pmx: &Pmx, bone: usize) -> Vec3 {
    let own = &pmx.bones[bone];
    let to = if own.flags.contains(BoneFlags::TAIL_IS_BONE) {
        bone_at(pmx, own.tail_bone)
            .filter(|t| *t != bone)
            .map_or(Vec3::ZERO, |t| Vec3::from(pmx.bones[t].position) - Vec3::from(own.position))
    } else {
        own.tail_offset.into()
    };
    to.normalize_or_zero()
}

/// Локальные оси вдоль кости: X — к хвосту, Z — от зрителя, насколько это возможно.
pub fn set_local_axes(pmx: &mut Pmx, bones: &[usize]) -> usize {
    let mut changed = 0;
    let count = pmx.bones.len();
    for &bone in bones.iter().filter(|b| **b < count) {
        let x = direction(pmx, bone);
        if x == Vec3::ZERO {
            continue;
        }
        // Только у кости точно вдоль Z поперечной оси нет, и её приходится выбирать.
        let across = Vec3::Z - x * x.z;
        let z = if across.length() < 1e-5 { Vec3::NEG_X * x.z.signum() } else { across.normalize() };
        let own = &mut pmx.bones[bone];
        (own.local_x, own.local_z) = (x.into(), z.into());
        own.flags.set(BoneFlags::LOCAL_AXES, true);
        changed += 1;
    }
    changed
}

pub fn clear_local_axes(pmx: &mut Pmx, bones: &[usize]) -> usize {
    let on =
        bones.iter().copied().filter(|b| pmx.bones.get(*b).is_some_and(|b| b.flags.contains(BoneFlags::LOCAL_AXES))).collect::<Vec<_>>();
    for &bone in &on {
        pmx.bones[bone].flags.set(BoneFlags::LOCAL_AXES, false);
        (pmx.bones[bone].local_x, pmx.bones[bone].local_z) = ([1.0, 0.0, 0.0], [0.0, 0.0, 1.0]);
    }
    on.len()
}

/// Закрепить ось вращения вдоль кости (кости скручивания).
pub fn fix_axis(pmx: &mut Pmx, bones: &[usize]) -> usize {
    let mut changed = 0;
    let count = pmx.bones.len();
    for &bone in bones.iter().filter(|b| **b < count) {
        let axis = direction(pmx, bone);
        if axis != Vec3::ZERO {
            pmx.bones[bone].fixed_axis = axis.into();
            pmx.bones[bone].flags.set(BoneFlags::FIXED_AXIS, true);
            changed += 1;
        }
    }
    changed
}

/// Соединить кости цепочкой в том порядке, в каком они стоят в списке:
/// каждая становится потомком предыдущей, хвост предыдущей указывает на неё.
pub fn chain(pmx: &mut Pmx, bones: &[usize]) -> usize {
    let mut done = 0;
    for pair in bones.windows(2) {
        let (parent, child) = (pair[0], pair[1]);
        if parent.max(child) >= pmx.bones.len() || with_children(pmx, &[child]).contains(&parent) {
            continue;
        }
        pmx.bones[child].parent = parent as i32;
        pmx.bones[parent].tail_bone = child as i32;
        pmx.bones[parent].flags.set(BoneFlags::TAIL_IS_BONE, true);
        done += 1;
    }
    done
}

pub(super) fn bounds(pmx: &Pmx, vertices: &[usize]) -> Option<(Vec3, Vec3)> {
    let points = vertices.iter().filter_map(|v| pmx.vertices.get(*v)).map(|v| Vec3::from(v.position)).filter(|p| p.is_finite());
    let (low, high) = points.fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(l, h), p| (l.min(p), h.max(p)));
    low.is_finite().then_some((low, high))
}

/// Кость посередине выбранных вершин; с `bind` вершины целиком переходят на неё.
pub fn bone_at_vertices(pmx: &mut Pmx, vertices: &[usize], parent: Option<usize>, bind: bool) -> Option<usize> {
    let (low, high) = bounds(pmx, vertices)?;
    let name = crate::primitive::free_name("новая кость", pmx.bones.iter().map(|b| b.name.as_str()));
    pmx.bones.push(Bone {
        name,
        position: ((low + high) * 0.5).into(),
        parent: parent.filter(|p| *p < pmx.bones.len()).map_or(NONE, |p| p as i32),
        tail_offset: [0.0, 1.0, 0.0],
        flags: BoneFlags::ROTATABLE | BoneFlags::MOVABLE | BoneFlags::VISIBLE | BoneFlags::ENABLED,
        ..Bone::default()
    });
    let bone = pmx.bones.len() - 1;
    if bind {
        for &v in vertices {
            if let Some(vertex) = pmx.vertices.get_mut(v) {
                vertex.skinning = Skinning::Bdef1 { bone: bone as i32 };
            }
        }
    }
    Some(bone)
}

/// Тело, охватывающее выбранные вершины. Кость — та, на которой их вес больше всего.
pub fn body_around_vertices(pmx: &mut Pmx, vertices: &[usize], shape: BodyShape) -> Option<usize> {
    let (low, high) = bounds(pmx, vertices)?;
    let mut total: HashMap<i32, f32> = HashMap::new();
    for v in vertices.iter().filter_map(|v| pmx.vertices.get(*v)) {
        weights::influences(&v.skinning).into_iter().for_each(|(bone, w)| *total.entry(bone).or_default() += w);
    }
    let bone = total.into_iter().max_by(|a, b| a.1.total_cmp(&b.1).then(b.0.cmp(&a.0))).map_or(NONE, |(b, _)| b);
    let (middle, half) = ((low + high) * 0.5, ((high - low) * 0.5).max(Vec3::splat(0.01)));
    let size = match shape {
        BodyShape::Box => half.into(),
        BodyShape::Capsule => {
            let radius = half.x.max(half.z);
            [radius, (half.y * 2.0 - radius * 2.0).max(0.0), 0.0]
        }
        _ => [half.max_element(), 0.0, 0.0],
    };
    let name = bone_at(pmx, bone).map_or("новое тело", |b| pmx.bones[b].name.as_str());
    let name = crate::primitive::free_name(name, pmx.rigid_bodies.iter().map(|b| b.name.as_str()));
    pmx.rigid_bodies.push(RigidBody { name, bone, shape, size, position: middle.into(), ..RigidBody::default() });
    Some(pmx.rigid_bodies.len() - 1)
}

/// Имя для зеркальной копии: другая сторона, а если имя стороны не называет — с приставкой.
fn mirrored_name(name: &str, taken: &[String]) -> String {
    other_side(name).unwrap_or_else(|| crate::primitive::free_name(&format!("{name}反"), taken.iter().map(String::as_str)))
}

/// Сколько чего зеркально создано или подвинуто.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Reflected {
    pub created: usize,
    pub updated: usize,
}

/// Создать зеркальные пары костям, телам и соединениям (плоскость X = 0).
/// Пара, которая уже есть, ставится зеркально своему оригиналу; объекты на
/// самой плоскости не копируются.
pub fn mirror(pmx: &mut Pmx, bones: &[usize], bodies: &[usize], joints: &[usize]) -> Reflected {
    let flip = |v: [f32; 3]| [-v[0], v[1], v[2]];
    // Поворот в зеркале: вокруг X тот же, вокруг Y и Z — обратный.
    let turn = |v: [f32; 3]| [v[0], -v[1], -v[2]];
    let mut report = Reflected::default();
    let mut pair: HashMap<i32, i32> = HashMap::new();
    let sided = |name: &str, x: f32| other_side(name).is_some() || x.abs() > 1e-3;

    let chosen: BTreeSet<usize> = bones.iter().copied().filter(|b| *b < pmx.bones.len()).collect();
    let mut fresh: Vec<(usize, usize)> = Vec::new();
    for &bone in &chosen {
        if !sided(&pmx.bones[bone].name, pmx.bones[bone].position[0]) {
            continue;
        }
        let target = match mirrored_bone(pmx, bone).filter(|t| *t != bone) {
            // Если выбраны обе стороны, менять друг друга они не должны.
            Some(have) if chosen.contains(&have) => {
                pair.insert(bone as i32, have as i32);
                continue;
            }
            Some(have) => {
                report.updated += 1;
                have
            }
            None => {
                let names: Vec<String> = pmx.bones.iter().map(|b| b.name.clone()).collect();
                let mut copy = pmx.bones[bone].clone();
                copy.name = mirrored_name(&copy.name, &names);
                copy.name_en = if copy.name_en.is_empty() { String::new() } else { other_side(&copy.name_en).unwrap_or_default() };
                pmx.bones.push(copy);
                frame_next_to(pmx, names.len(), bone);
                report.created += 1;
                names.len()
            }
        };
        pair.insert(bone as i32, target as i32);
        pair.insert(target as i32, bone as i32);
        fresh.push((bone, target));
    }
    let paired = |pmx: &Pmx, pair: &HashMap<i32, i32>, index: i32| {
        pair.get(&index).copied().or_else(|| bone_at(pmx, index).and_then(|b| mirrored_bone(pmx, b)).map(|b| b as i32)).unwrap_or(index)
    };
    for (bone, target) in fresh {
        let source = pmx.bones[bone].clone();
        let of = |index: i32| paired(pmx, &pair, index);
        let ik = Ik {
            target: of(source.ik.target),
            links: source
                .ik
                .links
                .iter()
                .map(|l| IkLink {
                    bone: of(l.bone),
                    limit: l
                        .limit
                        .map(|m| IkLimit { lower: [m.lower[0], -m.upper[1], -m.upper[2]], upper: [m.upper[0], -m.lower[1], -m.lower[2]] }),
                })
                .collect(),
            ..source.ik.clone()
        };
        let (parent, tail_bone, inherit_parent) = (of(source.parent), of(source.tail_bone), of(source.inherit_parent));
        let own = &mut pmx.bones[target];
        *own = Bone {
            name: own.name.clone(),
            name_en: own.name_en.clone(),
            position: flip(source.position),
            tail_offset: flip(source.tail_offset),
            fixed_axis: flip(source.fixed_axis),
            // Оси X у пары смотрят зеркально, Z — туда же.
            local_x: flip(source.local_x),
            local_z: flip(source.local_z),
            parent,
            tail_bone,
            inherit_parent,
            ik,
            ..source
        };
    }

    let mut body_pair: HashMap<i32, i32> = HashMap::new();
    let chosen: BTreeSet<usize> = bodies.iter().copied().filter(|b| *b < pmx.rigid_bodies.len()).collect();
    let near = |a: [f32; 3], b: [f32; 3]| (Vec3::from(flip(a)) - Vec3::from(b)).length() < 1e-2;
    for body in chosen.iter().copied() {
        let source = pmx.rigid_bodies[body].clone();
        if !sided(&source.name, source.position[0]) {
            continue;
        }
        let name = other_side(&source.name);
        let have = pmx
            .rigid_bodies
            .iter()
            .enumerate()
            .position(|(i, b)| i != body && name.as_ref().map_or_else(|| near(source.position, b.position), |n| b.name == *n));
        if let Some(have) = have.filter(|h| chosen.contains(h)) {
            body_pair.insert(body as i32, have as i32);
            continue;
        }
        let names: Vec<String> = pmx.rigid_bodies.iter().map(|b| b.name.clone()).collect();
        let bone = paired(pmx, &pair, source.bone);
        let copy = RigidBody { bone, position: flip(source.position), rotation: turn(source.rotation), ..source.clone() };
        let target = match have {
            Some(have) => {
                pmx.rigid_bodies[have] = RigidBody { name: names[have].clone(), name_en: pmx.rigid_bodies[have].name_en.clone(), ..copy };
                report.updated += 1;
                have
            }
            None => {
                pmx.rigid_bodies.push(RigidBody { name: mirrored_name(&source.name, &names), name_en: String::new(), ..copy });
                report.created += 1;
                names.len()
            }
        };
        body_pair.insert(body as i32, target as i32);
    }
    let body_of = |pmx: &Pmx, index: i32| {
        body_pair.get(&index).copied().unwrap_or_else(|| {
            let name = usize::try_from(index).ok().and_then(|i| pmx.rigid_bodies.get(i)).and_then(|b| other_side(&b.name));
            name.and_then(|n| pmx.rigid_bodies.iter().position(|b| b.name == n)).map_or(index, |i| i as i32)
        })
    };
    let chosen: BTreeSet<usize> = joints.iter().copied().filter(|j| *j < pmx.joints.len()).collect();
    for joint in chosen.iter().copied() {
        let source = pmx.joints[joint].clone();
        let (a, b) = (body_of(pmx, source.body_a), body_of(pmx, source.body_b));
        if (a, b) == (source.body_a, source.body_b) {
            continue;
        }
        let have = pmx.joints.iter().position(|j| j.body_a == a && j.body_b == b);
        if have.is_some_and(|h| chosen.contains(&h)) {
            continue;
        }
        let names: Vec<String> = pmx.joints.iter().map(|j| j.name.clone()).collect();
        let (low, high) = (source.linear_lower, source.linear_upper);
        let (turn_low, turn_high) = (source.angular_lower, source.angular_upper);
        let copy = Joint {
            name: mirrored_name(&source.name, &names),
            name_en: String::new(),
            body_a: a,
            body_b: b,
            position: flip(source.position),
            rotation: turn(source.rotation),
            linear_lower: [-high[0], low[1], low[2]],
            linear_upper: [-low[0], high[1], high[2]],
            angular_lower: [turn_low[0], -turn_high[1], -turn_high[2]],
            angular_upper: [turn_high[0], -turn_low[1], -turn_low[2]],
            ..source
        };
        match have {
            Some(have) => {
                pmx.joints[have] = Joint { name: names[have].clone(), name_en: pmx.joints[have].name_en.clone(), ..copy };
                report.updated += 1;
            }
            None => {
                pmx.joints.push(copy);
                report.created += 1;
            }
        }
    }
    report
}

/// Поперечные соединения между соседними прядями юбки. Пряди — цепочки тел,
/// связанных соединениями; соседние стоят рядом по кругу. Тела одного уровня
/// соединяются между собой, а замкнутая юбка — и последняя прядь с первой.
pub fn cross_joints(pmx: &mut Pmx, bodies: &[usize], swing: f32) -> Vec<usize> {
    let chosen: BTreeSet<usize> = bodies.iter().copied().filter(|b| *b < pmx.rigid_bodies.len()).collect();
    let mut next: HashMap<usize, Vec<usize>> = HashMap::new();
    let mut is_child: BTreeSet<usize> = BTreeSet::new();
    for joint in &pmx.joints {
        let (Ok(a), Ok(b)) = (usize::try_from(joint.body_a), usize::try_from(joint.body_b)) else { continue };
        if chosen.contains(&a) && chosen.contains(&b) {
            next.entry(a).or_default().push(b);
            is_child.insert(b);
        }
    }
    let place = |b: usize| Vec3::from(pmx.rigid_bodies[b].position);
    let mut strands: Vec<Vec<usize>> = chosen
        .iter()
        .filter(|b| !is_child.contains(b))
        .map(|root| {
            let mut strand = vec![*root];
            while let Some(child) = strand.last().and_then(|b| next.get(b)).and_then(|c| c.first()).filter(|c| !strand.contains(c)) {
                strand.push(*child);
            }
            strand
        })
        .collect();
    if strands.len() < 2 {
        return Vec::new();
    }
    let middle = strands.iter().fold(Vec3::ZERO, |sum, s| sum + place(s[0])) / strands.len() as f32;
    let angle = |s: &[usize]| {
        let p = place(s[0]) - middle;
        p.x.atan2(p.z)
    };
    strands.sort_by(|a, b| angle(a).total_cmp(&angle(b)));
    let count = strands.len();
    let mut gaps: Vec<f32> = (0..count).map(|i| (place(strands[i][0]) - place(strands[(i + 1) % count][0])).length()).collect();
    // Пряди, стоящие не по кругу (чёлка), замыкать нельзя: самый широкий промежуток остаётся открытым.
    let widest = (0..count).max_by(|a, b| gaps[*a].total_cmp(&gaps[*b])).unwrap_or(0);
    let wide = gaps[widest];
    gaps.sort_by(f32::total_cmp);
    let closed = count > 2 && wide <= gaps[count / 2] * 1.75;
    let limit = swing.max(0.0).to_radians();
    let mut made = Vec::new();
    for i in (0..count).filter(|i| closed || *i != widest) {
        let (left, right) = (&strands[i], &strands[(i + 1) % count]);
        for (&a, &b) in left.iter().zip(right).skip(1) {
            let same = |j: &Joint| (j.body_a == a as i32 && j.body_b == b as i32) || (j.body_a == b as i32 && j.body_b == a as i32);
            if pmx.joints.iter().any(same) {
                continue;
            }
            let (pa, pb) = (Vec3::from(pmx.rigid_bodies[a].position), Vec3::from(pmx.rigid_bodies[b].position));
            let across = pb - pa;
            pmx.joints.push(Joint {
                name: format!("{}—{}", pmx.rigid_bodies[a].name, pmx.rigid_bodies[b].name),
                body_a: a as i32,
                body_b: b as i32,
                position: ((pa + pb) * 0.5).into(),
                // Ось X соединения смотрит вдоль подола.
                rotation: [0.0, -across.z.atan2(across.x), 0.0],
                angular_lower: [-limit; 3],
                angular_upper: [limit; 3],
                ..Joint::default()
            });
            made.push(pmx.joints.len() - 1);
        }
    }
    made
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bone(name: &str, parent: i32, position: [f32; 3]) -> Bone {
        Bone { name: name.into(), parent, position, tail_offset: [0.0, 1.0, 0.0], ..Bone::default() }
    }

    fn arm() -> Pmx {
        let bones = vec![bone("首", -1, [0.0, 10.0, 0.0]), bone("左腕", 0, [1.0, 10.0, 0.0]), bone("左ひじ", 1, [3.0, 10.0, 0.0])];
        let mut pmx = Pmx { bones, ..Pmx::default() };
        for b in 0..2 {
            pmx.bones[b].flags.set(BoneFlags::TAIL_IS_BONE, true);
            pmx.bones[b].tail_bone = b as i32 + 1;
        }
        pmx.display_frames.push(DisplayFrame {
            name: "腕".into(),
            items: vec![FrameItem::Bone(1), FrameItem::Bone(2)],
            ..DisplayFrame::default()
        });
        pmx.vertices.push(Vertex { skinning: Skinning::Bdef1 { bone: 2 }, position: [3.0, 10.0, 0.0], ..Vertex::default() });
        pmx
    }

    fn names(pmx: &Pmx) -> Vec<(&str, &str)> {
        let of = |i: i32| usize::try_from(i).ok().map_or("—", |i| pmx.bones[i].name.as_str());
        pmx.bones.iter().map(|b| (b.name.as_str(), of(b.parent))).collect()
    }

    #[test]
    fn bones_are_doubled_split_and_get_levers() {
        let mut pmx = arm();
        assert_eq!(duplicate(&mut pmx, &[1, 2], true, Copies::Plain), [1, 3]);
        assert_eq!(names(&pmx), [("首", "—"), ("左腕-", "首"), ("左腕", "左腕-"), ("左ひじ-", "左腕"), ("左ひじ", "左ひじ-")]);
        assert_eq!(pmx.vertices[0].skinning, Skinning::Bdef1 { bone: 4 }, "вес остался на своей кости");
        assert_eq!(pmx.bones[2].tail_bone, 3, "хвост показывает на копию");
        assert_eq!(pmx.display_frames[0].items.len(), 4);

        let mut pmx = arm();
        assert_eq!(duplicate(&mut pmx, &[1], false, Copies::Plain), [2]);
        assert_eq!(names(&pmx), [("首", "—"), ("左腕", "首"), ("左腕+", "左腕"), ("左ひじ", "左腕+")]);

        let mut pmx = arm();
        assert_eq!(intermediate(&mut pmx, &[0, 1, 2], Copies::Plain), [1, 3]);
        assert_eq!(names(&pmx), [("首", "—"), ("首-左腕", "首"), ("左腕", "首-左腕"), ("左腕-左ひじ", "左腕"), ("左ひじ", "左腕-左ひじ")]);
        assert_eq!(pmx.bones[3].position, [2.0, 10.0, 0.0]);

        let mut pmx = arm();
        assert_eq!(operation(&mut pmx, &[1, 2], Copies::Plain), [1, 3]);
        assert_eq!(names(&pmx)[1..], [("左腕_op", "首"), ("左腕", "首"), ("左ひじ_op", "左腕"), ("左ひじ", "左腕")]);
        assert_eq!((pmx.bones[4].inherit_parent, pmx.bones[4].has_inherit()), (3, true));
        assert!(operation(&mut pmx, &[4], Copies::Plain).is_empty(), "у кости уже есть наследование");

        let mut pmx = arm();
        (pmx.bones[1].layer, pmx.bones[1].inherit_ratio) = (3, 0.5);
        pmx.display_frames.push(DisplayFrame { items: vec![FrameItem::Bone(1)], ..DisplayFrame::default() });
        let frame = pmx.display_frames.len() - 1;
        assert_eq!(operation(&mut pmx, &[1], Copies::Whole), [1]);
        assert_eq!((pmx.bones[1].layer, pmx.bones[2].layer, pmx.bones[2].inherit_ratio), (0, 3, 0.5));
        assert_eq!(pmx.display_frames[frame].items, [FrameItem::Bone(2)]);
    }

    #[test]
    fn whole_copies_keep_ik_inheritance_and_flags() {
        let own = |pmx: &mut Pmx| {
            let links = vec![IkLink { bone: 2, limit: None }];
            let b = &mut pmx.bones[1];
            b.flags.set(BoneFlags::IK | BoneFlags::INHERIT_ROTATION | BoneFlags::MOVABLE, true);
            (b.ik, b.inherit_parent) = (Ik { target: 2, links, ..Ik::default() }, 2);
        };
        for above in [true, false] {
            let mut pmx = arm();
            own(&mut pmx);
            duplicate(&mut pmx, &[1], above, Copies::Whole);
            let (first, second) = (&pmx.bones[1], &pmx.bones[2]);
            assert_eq!((&first.ik, first.inherit_parent, first.flags), (&second.ik, second.inherit_parent, second.flags), "{above}");
            // Ссылки обеих костей сдвинулись вместе с локтём.
            assert_eq!((first.ik.target, first.ik.links[0].bone, first.inherit_parent), (3, 3, 3));
            assert_eq!([first.tail_bone, second.tail_bone], [2, 3], "{above}: хвосты идут цепочкой");
            assert_eq!(pmx.display_frames[0].items.len(), 2, "рамки не меняются");
        }

        let mut pmx = arm();
        own(&mut pmx);
        assert_eq!(intermediate(&mut pmx, &[0, 1], Copies::Whole), [1]);
        let (new, child) = (&pmx.bones[1], &pmx.bones[2]);
        assert_eq!((new.flags, &new.ik, new.inherit_parent, new.tail_bone), (child.flags, &child.ik, 3, 2));
        assert_eq!(pmx.display_frames[0].items.len(), 2);

        // У невидимой кости промежуточная берёт флаги родителя, а вид хвоста сам не меняется.
        let mut pmx = arm();
        pmx.bones[2].flags = BoneFlags::ROTATABLE;
        pmx.bones[1].flags = BoneFlags::VISIBLE | BoneFlags::MOVABLE;
        assert_eq!(intermediate(&mut pmx, &[1, 2], Copies::Whole), [2]);
        assert_eq!(pmx.bones[2].flags, pmx.bones[1].flags);
    }

    #[test]
    fn axes_chains_and_children() {
        let mut pmx = arm();
        assert_eq!(with_children(&pmx, &[1]), [1, 2]);
        assert_eq!(set_local_axes(&mut pmx, &[1, 99]), 1);
        assert_eq!((pmx.bones[1].local_x, pmx.bones[1].local_z), ([1.0, 0.0, 0.0], [0.0, 0.0, 1.0]));
        assert_eq!(fix_axis(&mut pmx, &[1]), 1);
        assert_eq!(pmx.bones[1].fixed_axis, [1.0, 0.0, 0.0]);
        assert_eq!((clear_local_axes(&mut pmx, &[1]), clear_local_axes(&mut pmx, &[1])), (1, 0));
        // Цепочка не замыкается в кольцо.
        assert_eq!(chain(&mut pmx, &[2, 0]), 0);
        pmx.bones.push(bone("кисть", -1, [5.0, 10.0, 0.0]));
        assert_eq!(chain(&mut pmx, &[2, 3]), 1);
        assert_eq!((pmx.bones[3].parent, pmx.bones[2].tail_bone), (2, 3));
    }

    #[test]
    fn bones_and_bodies_appear_around_vertices() {
        let mut pmx = arm();
        pmx.vertices.push(Vertex { skinning: Skinning::Bdef1 { bone: 2 }, position: [5.0, 12.0, 0.0], ..Vertex::default() });
        let body = body_around_vertices(&mut pmx, &[0, 1], BodyShape::Box).unwrap();
        let b = &pmx.rigid_bodies[body];
        assert_eq!((b.name.as_str(), b.bone, b.position, b.size[0]), ("左ひじ", 2, [4.0, 11.0, 0.0], 1.0));
        let made = bone_at_vertices(&mut pmx, &[0, 1], Some(2), true).unwrap();
        assert_eq!((pmx.bones[made].position, pmx.bones[made].parent), ([4.0, 11.0, 0.0], 2));
        assert_eq!(pmx.vertices[1].skinning, Skinning::Bdef1 { bone: made as i32 });
        assert!(bone_at_vertices(&mut pmx, &[], None, false).is_none());
    }

    #[test]
    fn the_other_side_is_created_with_its_bodies_and_joints() {
        let mut pmx = arm();
        for (name, bone) in [("首", 0), ("左腕", 1), ("左ひじ", 2)] {
            let position = pmx.bones[bone as usize].position;
            pmx.rigid_bodies.push(RigidBody { name: name.into(), bone, position, rotation: [0.1, 0.2, 0.3], ..RigidBody::default() });
        }
        for (a, b) in [(0, 1), (1, 2)] {
            pmx.joints.push(Joint {
                name: format!("左{a}"),
                body_a: a,
                body_b: b,
                position: [2.0, 10.0, 0.0],
                angular_lower: [-0.1, -0.2, -0.3],
                angular_upper: [0.4, 0.5, 0.6],
                ..Joint::default()
            });
        }
        let report = mirror(&mut pmx, &[0, 1, 2], &[0, 1, 2], &[0, 1]);
        assert_eq!(report, Reflected { created: 6, updated: 0 });
        assert_eq!(names(&pmx)[3..], [("右腕", "首"), ("右ひじ", "右腕")]);
        assert_eq!((pmx.bones[4].position, pmx.bones[3].tail_bone), ([-3.0, 10.0, 0.0], 4));
        let body = &pmx.rigid_bodies[4];
        assert_eq!((body.name.as_str(), body.bone, body.rotation), ("右ひじ", 4, [0.1, -0.2, -0.3]));
        let joint = &pmx.joints[2];
        assert_eq!((joint.name.as_str(), joint.body_a, joint.body_b), ("右0", 0, 3));
        assert_eq!((joint.angular_lower, joint.angular_upper), ([-0.1, -0.5, -0.6], [0.4, 0.2, 0.3]));
        assert_eq!(pmx.display_frames[0].items.len(), 4);
        // Второй раз пары уже есть: они только ставятся на место.
        pmx.bones[4].position = [9.0; 3];
        assert_eq!(mirror(&mut pmx, &[2], &[], &[]), Reflected { created: 0, updated: 1 });
        assert_eq!(pmx.bones[4].position, [-3.0, 10.0, 0.0]);
    }

    #[test]
    fn neighbouring_skirt_strands_are_tied_together() {
        let mut pmx = Pmx::default();
        for strand in 0..6 {
            let angle = strand as f32 * std::f32::consts::TAU / 6.0;
            for level in 0..3 {
                pmx.rigid_bodies
                    .push(RigidBody { position: [angle.sin() * 2.0, 10.0 - level as f32, angle.cos() * 2.0], ..RigidBody::default() });
                if level > 0 {
                    let b = strand * 3 + level;
                    pmx.joints.push(Joint { body_a: b - 1, body_b: b, ..Joint::default() });
                }
            }
        }
        let all: Vec<usize> = (0..18).collect();
        let made = cross_joints(&mut pmx, &all, 10.0);
        assert_eq!(made.len(), 12, "шесть промежутков по два уровня: корни держатся за кости");
        assert!(cross_joints(&mut pmx, &all, 10.0).is_empty(), "второй раз соединять нечего");
        // Полукруг не замыкается.
        pmx.joints.truncate(12);
        assert_eq!(cross_joints(&mut pmx, &all[..12], 10.0).len(), 6);
    }
}
