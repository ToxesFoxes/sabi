//! Правка сразу нескольких объектов: что изменили у одного, меняется у всех
//! выбранных.
//!
//! Переносится не весь объект, а только те поля, которые отличаются от
//! состояния до правки. У позиций, размеров и цветов — отдельно каждая
//! составляющая, у флагов — отдельно каждый флаг: поставив одному телу
//! высоту 10, остальным не навязывают его ширину. Состав (звенья IK,
//! содержимое морфа) не переносится никогда; имена, заметки и числа IK — только через `spread_classic`.

use mmd_format::pmx::*;

use crate::Sections;
use crate::ops::List;

/// Объект в том виде, в каком он был до правки.
#[derive(Clone, Debug)]
pub enum Before {
    Material(Box<Material>),
    Bone(Box<Bone>),
    Morph { panel: MorphPanel, name: String, name_en: String },
    Frame { name: String, name_en: String },
    Body(Box<RigidBody>),
    Joint(Box<Joint>),
    SoftBody(Box<SoftBody>),
}

impl Before {
    /// Раздел модели, в котором лежат такие объекты.
    pub fn sections(&self) -> Sections {
        match self {
            Before::Material(_) => Sections::MATERIALS,
            Before::Bone(_) => Sections::BONES,
            Before::Morph { .. } => Sections::MORPHS,
            Before::Frame { .. } => Sections::FRAMES,
            Before::Body(_) => Sections::BODIES,
            Before::Joint(_) => Sections::JOINTS,
            Before::SoftBody(_) => Sections::SOFT_BODIES,
        }
    }
}

/// Запомнить объект перед правкой. `None` у списков, где переносить нечего.
pub fn before(pmx: &Pmx, list: List, index: usize) -> Option<Before> {
    Some(match list {
        List::Materials => Before::Material(Box::new(pmx.materials.get(index)?.clone())),
        List::Bones => Before::Bone(Box::new(pmx.bones.get(index)?.clone())),
        List::Morphs => {
            let morph = pmx.morphs.get(index)?;
            Before::Morph { panel: morph.panel, name: morph.name.clone(), name_en: morph.name_en.clone() }
        }
        List::Frames => {
            let frame = pmx.display_frames.get(index)?;
            Before::Frame { name: frame.name.clone(), name_en: frame.name_en.clone() }
        }
        List::Bodies => Before::Body(Box::new(pmx.rigid_bodies.get(index)?.clone())),
        List::Joints => Before::Joint(Box::new(pmx.joints.get(index)?.clone())),
        List::SoftBodies => Before::SoftBody(Box::new(pmx.soft_bodies.get(index)?.clone())),
        List::Textures => return None,
    })
}

/// Перенести поле целиком, если оно изменилось.
macro_rules! carry {
    ($old:expr, $new:expr, $to:expr, $($field:ident),+) => {
        $(if $old.$field != $new.$field {
            $to.$field = $new.$field.clone();
        })+
    };
}

/// Перенести изменившиеся составляющие вектора или цвета.
macro_rules! carry_parts {
    ($old:expr, $new:expr, $to:expr, $($field:ident),+) => {
        $(for part in 0..$new.$field.len() {
            if $old.$field[part].to_bits() != $new.$field[part].to_bits() {
                $to.$field[part] = $new.$field[part];
            }
        })+
    };
}

/// Перенести изменившиеся биты из числа разрешённых `mask`.
fn carry_bits<T>(old: T, new: T, to: T, mask: T) -> T
where
    T: Copy + std::ops::BitXor<Output = T> + std::ops::BitAnd<Output = T> + std::ops::BitOr<Output = T> + std::ops::Not<Output = T>,
{
    let changed = (old ^ new) & mask;
    (to & !changed) | (new & changed)
}

/// Ссылка на кость переносится, если она изменилась и не указывает на саму кость.
fn carry_bone_reference(old: i32, new: i32, to: &mut i32, target: usize) {
    if old != new && usize::try_from(new).ok() != Some(target) {
        *to = new;
    }
}

fn material(old: &Material, new: &Material, to: &mut Material) {
    carry_parts!(old, new, to, diffuse, specular, ambient, edge_color);
    carry!(old, new, to, specular_power, edge_size, texture, sphere, sphere_mode, toon);
    to.flags.0 = carry_bits(old.flags.0, new.flags.0, to.flags.0, !0);
}

fn bone(old: &Bone, new: &Bone, to: &mut Bone, target: usize) {
    carry_parts!(old, new, to, position, tail_offset, fixed_axis, local_x, local_z);
    carry!(old, new, to, layer, inherit_ratio, external_key);
    carry_bone_reference(old.parent, new.parent, &mut to.parent, target);
    carry_bone_reference(old.tail_bone, new.tail_bone, &mut to.tail_bone, target);
    carry_bone_reference(old.inherit_parent, new.inherit_parent, &mut to.inherit_parent, target);
    // IK — это состав (цель и звенья), а не свойство: он у каждой кости свой.
    to.flags.0 = carry_bits(old.flags.0, new.flags.0, to.flags.0, !BoneFlags::IK.0);
}

fn body(old: &RigidBody, new: &RigidBody, to: &mut RigidBody) {
    carry_parts!(old, new, to, size, position, rotation);
    carry!(old, new, to, bone, group, shape, mode, mass, linear_damping, angular_damping, restitution, friction);
    to.collision_mask = carry_bits(old.collision_mask, new.collision_mask, to.collision_mask, !0);
}

fn joint(old: &Joint, new: &Joint, to: &mut Joint) {
    carry_parts!(old, new, to, position, rotation, linear_lower, linear_upper, angular_lower, angular_upper, linear_spring, angular_spring);
    carry!(old, new, to, kind, body_a, body_b);
}

fn soft_body(old: &SoftBody, new: &SoftBody, to: &mut SoftBody) {
    carry!(old, new, to, shape, group, bending_link_distance, cluster_count, total_mass, margin, aero_model);
    carry!(
        old, new, to, vcf, dp, dg, lf, pr, vc, df, mt, chr, khr, shr, ahr, srhr_cl, skhr_cl, sshr_cl, sr_splt_cl, sk_splt_cl, ss_splt_cl
    );
    carry!(old, new, to, v_it, p_it, d_it, c_it, lst, ast, vst);
    to.flags.0 = carry_bits(old.flags.0, new.flags.0, to.flags.0, !0);
    to.collision_mask = carry_bits(old.collision_mask, new.collision_mask, to.collision_mask, !0);
}

/// Применить перенос к каждому из `others` и посчитать изменившихся.
fn each<T: Clone + PartialEq>(items: &mut [T], index: usize, others: &[usize], apply: impl Fn(&T, &mut T, usize)) -> usize {
    let Some(new) = items.get(index).cloned() else { return 0 };
    let mut changed = 0;
    for &other in others {
        let Some(item) = items.get_mut(other).filter(|_| other != index) else { continue };
        let was = item.clone();
        apply(&new, item, other);
        changed += usize::from(*item != was);
    }
    changed
}

/// Перенести на объекты `others` те поля объекта `index`, которые изменились
/// по сравнению с `before`. Возвращает, сколько объектов изменилось.
pub fn spread(pmx: &mut Pmx, before: &Before, index: usize, others: &[usize]) -> usize {
    match before {
        Before::Material(old) => each(&mut pmx.materials, index, others, |new, to, _| material(old, new, to)),
        Before::Bone(old) => each(&mut pmx.bones, index, others, |new, to, target| bone(old, new, to, target)),
        Before::Body(old) => each(&mut pmx.rigid_bodies, index, others, |new, to, _| body(old, new, to)),
        Before::SoftBody(old) => each(&mut pmx.soft_bodies, index, others, |new, to, _| soft_body(old, new, to)),
        Before::Joint(old) => each(&mut pmx.joints, index, others, |new, to, _| joint(old, new, to)),
        Before::Morph { panel: old, .. } => {
            let Some(new) = pmx.morphs.get(index).map(|m| m.panel) else { return 0 };
            if new == *old {
                return 0;
            }
            let mut changed = 0;
            for &other in others {
                if let Some(morph) = pmx.morphs.get_mut(other).filter(|m| m.panel != new) {
                    morph.panel = new;
                    changed += 1;
                }
            }
            changed
        }
        Before::Frame { .. } => 0,
    }
}

/// Имена, заметки, признак и числа IK, ссылки кости на саму себя и материал мягкого тела:
/// старый редактор раздавал выбранным и их.
pub fn spread_classic(pmx: &mut Pmx, before: &Before, index: usize, others: &[usize]) -> usize {
    match before {
        Before::Material(old) => each(&mut pmx.materials, index, others, |new, to, _| {
            carry!(old, new, to, name, name_en, memo);
        }),
        Before::Bone(old) => each(&mut pmx.bones, index, others, |new, to, _| {
            carry!(old, new, to, name, name_en, parent, tail_bone, inherit_parent);
            let flag = carry_bits(old.flags.0, new.flags.0, to.flags.0, BoneFlags::IK.0);
            // Числа, которые появились вместе с признаком, у других костей свои.
            if old.flags.contains(BoneFlags::IK) == new.flags.contains(BoneFlags::IK) {
                carry!(old.ik, new.ik, to.ik, target, loop_count, limit_angle);
            }
            let turned_on = !to.flags.contains(BoneFlags::IK) && flag & BoneFlags::IK.0 != 0;
            to.flags.0 = flag;
            if turned_on {
                crate::ops::classic::fresh_ik(to);
            }
        }),
        Before::Body(old) => each(&mut pmx.rigid_bodies, index, others, |new, to, _| {
            carry!(old, new, to, name, name_en);
        }),
        Before::Joint(old) => each(&mut pmx.joints, index, others, |new, to, _| {
            carry!(old, new, to, name, name_en);
        }),
        Before::SoftBody(old) => each(&mut pmx.soft_bodies, index, others, |new, to, _| {
            carry!(old, new, to, name, name_en, material);
        }),
        Before::Morph { name, name_en, .. } => {
            let Some(new) = pmx.morphs.get(index).map(|m| [m.name.clone(), m.name_en.clone()]) else { return 0 };
            let changed = [new[0] != *name, new[1] != *name_en];
            let to = others.iter().filter(|i| **i != index).copied().collect::<Vec<_>>();
            to.into_iter().filter(|i| pmx.morphs.get_mut(*i).is_some_and(|m| rename([&mut m.name, &mut m.name_en], &new, changed))).count()
        }
        // Имена системных рамок особые: их не трогают.
        Before::Frame { name, name_en } => each(&mut pmx.display_frames, index, others, |new, to, _| {
            if !to.special {
                rename(
                    [&mut to.name, &mut to.name_en],
                    &[new.name.clone(), new.name_en.clone()],
                    [new.name != *name, new.name_en != *name_en],
                );
            }
        }),
    }
}

/// Заменить те имена, которые изменились.
fn rename(names: [&mut String; 2], new: &[String; 2], changed: [bool; 2]) -> bool {
    let mut any = false;
    for ((to, new), _) in names.into_iter().zip(new).zip(changed).filter(|(pair, changed)| *changed && pair.0 != pair.1) {
        to.clone_from(new);
        any = true;
    }
    any
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_was_changed_reaches_the_other_bodies() {
        let mut pmx = Pmx::default();
        for n in 0..3 {
            pmx.rigid_bodies.push(RigidBody {
                name: format!("тело {n}"),
                size: [1.0 + n as f32, 2.0, 3.0],
                mass: n as f32,
                collision_mask: 0b1010,
                ..RigidBody::default()
            });
        }
        let was = before(&pmx, List::Bodies, 0).unwrap();
        // У первого тела поменяли высоту, массу и одну группу столкновения.
        pmx.rigid_bodies[0].size[1] = 10.0;
        pmx.rigid_bodies[0].mass = 7.0;
        pmx.rigid_bodies[0].collision_mask = 0b1011;
        pmx.rigid_bodies[0].name = "переименовано".to_owned();
        assert_eq!(spread(&mut pmx, &was, 0, &[0, 2, 99]), 1);

        assert_eq!(pmx.rigid_bodies[2].size, [3.0, 10.0, 3.0], "ширина осталась своей");
        assert_eq!(pmx.rigid_bodies[2].mass, 7.0);
        assert_eq!(pmx.rigid_bodies[2].collision_mask, 0b1011);
        assert_eq!(pmx.rigid_bodies[2].name, "тело 2", "имена не переносятся");
        assert_eq!(pmx.rigid_bodies[1].mass, 1.0, "невыбранное тело не тронуто");
        // Повторный перенос ничего не меняет.
        assert_eq!(spread(&mut pmx, &was, 0, &[2]), 0);
    }

    #[test]
    fn a_bone_never_becomes_its_own_parent_and_keeps_its_own_ik() {
        let mut pmx = Pmx::default();
        for n in 0..3 {
            pmx.bones.push(Bone { name: format!("кость {n}"), parent: -1, ..Bone::default() });
        }
        let was = before(&pmx, List::Bones, 0).unwrap();
        pmx.bones[0].parent = 1;
        pmx.bones[0].flags.set(BoneFlags::IK, true);
        pmx.bones[0].flags.set(BoneFlags::VISIBLE, false);
        pmx.bones[0].flags.set(BoneFlags::MOVABLE, true);
        assert_eq!(spread(&mut pmx, &was, 0, &[1, 2]), 2);

        assert_eq!(pmx.bones[1].parent, -1, "кость 1 не стала родителем самой себе");
        assert_eq!(pmx.bones[2].parent, 1);
        for i in [1, 2] {
            let flags = pmx.bones[i].flags;
            assert!(!flags.contains(BoneFlags::IK) && !flags.contains(BoneFlags::VISIBLE) && flags.contains(BoneFlags::MOVABLE));
            assert!(flags.contains(BoneFlags::ROTATABLE), "флаги, которые не меняли, остались");
        }
    }

    #[test]
    fn colour_parts_and_flags_spread_between_materials() {
        let mut pmx = Pmx::default();
        pmx.materials.push(Material { diffuse: [0.1, 0.2, 0.3, 1.0], ..Material::default() });
        pmx.materials.push(Material { diffuse: [0.9, 0.8, 0.7, 0.5], texture: 4, ..Material::default() });
        let was = before(&pmx, List::Materials, 0).unwrap();
        pmx.materials[0].diffuse[3] = 0.25;
        pmx.materials[0].flags.set(MaterialFlags::DOUBLE_SIDED, true);
        assert_eq!(spread(&mut pmx, &was, 0, &[1]), 1);
        assert_eq!(pmx.materials[1].diffuse, [0.9, 0.8, 0.7, 0.25], "цвет остался своим, прозрачность перенесена");
        assert!(pmx.materials[1].flags.contains(MaterialFlags::DOUBLE_SIDED));
        assert_eq!(pmx.materials[1].texture, 4);
    }

    #[test]
    fn names_and_memos_spread_only_when_asked_and_changed() {
        let mut pmx = Pmx::default();
        for n in 0..2 {
            let own = |what: &str| format!("{what} {n}");
            pmx.materials.push(Material { name: own("имя"), name_en: own("name"), memo: own("заметка"), ..Material::default() });
        }
        let was = before(&pmx, List::Materials, 0).unwrap();
        pmx.materials[0].name = "общее".to_owned();
        pmx.materials[0].memo = "одна на всех".to_owned();
        assert_eq!(spread(&mut pmx, &was, 0, &[1]), 0);
        assert_eq!(spread_classic(&mut pmx, &was, 0, &[1]), 1);
        let m = &pmx.materials[1];
        assert_eq!((m.name.as_str(), m.name_en.as_str(), m.memo.as_str()), ("общее", "name 1", "одна на всех"));

        // Имена остальных списков, кроме системных рамок.
        let morph = Morph { name: "м".into(), name_en: "m".into(), panel: MorphPanel::Eye, offsets: MorphOffsets::Vertex(Vec::new()) };
        pmx.morphs = vec![morph; 2];
        pmx.rigid_bodies = vec![RigidBody::default(); 2];
        pmx.display_frames = vec![DisplayFrame::default(); 3];
        pmx.display_frames[2].special = true;
        for list in [List::Morphs, List::Bodies, List::Frames] {
            let was = before(&pmx, list, 0).unwrap();
            match list {
                List::Morphs => pmx.morphs[0].name_en = "new".to_owned(),
                List::Bodies => pmx.rigid_bodies[0].name_en = "new".to_owned(),
                _ => pmx.display_frames[0].name_en = "new".to_owned(),
            }
            assert_eq!(spread(&mut pmx, &was, 0, &[1, 2]), 0, "{list:?}");
            assert_eq!(spread_classic(&mut pmx, &was, 0, &[0, 1, 2]), 1, "{list:?}");
        }
        assert_eq!((pmx.morphs[1].name.as_str(), pmx.morphs[1].name_en.as_str()), ("м", "new"));
        assert_eq!((pmx.rigid_bodies[1].name_en.as_str(), pmx.display_frames[1].name_en.as_str()), ("new", "new"));
        assert_eq!(pmx.display_frames[2].name_en, "");
    }

    #[test]
    fn the_old_editor_hands_out_the_material_of_a_soft_body() {
        let body = |material| SoftBody { material, ..SoftBody::default() };
        let mut pmx = Pmx { soft_bodies: vec![body(0), body(1)], ..Pmx::default() };
        let was = before(&pmx, List::SoftBodies, 0).unwrap();
        pmx.soft_bodies[0].material = 2;
        assert_eq!(spread(&mut pmx, &was, 0, &[1]), 0);
        assert_eq!(spread_classic(&mut pmx, &was, 0, &[1]), 1);
        assert_eq!(pmx.soft_bodies[1].material, 2);
    }

    #[test]
    fn the_old_editor_hands_out_ik_and_references_to_itself() {
        let mut pmx = Pmx { bones: vec![Bone::default(); 2], ..Pmx::default() };
        let was = before(&pmx, List::Bones, 0).unwrap();
        pmx.bones[0].parent = 1;
        pmx.bones[0].flags.set(BoneFlags::IK, true);
        pmx.bones[0].ik.loop_count = 40;
        spread_classic(&mut pmx, &was, 0, &[1]);
        assert_eq!((pmx.bones[1].parent, pmx.bones[1].ik.loop_count, pmx.bones[1].ik.limit_angle), (1, 0, 1.0));
        assert!(pmx.bones[1].flags.contains(BoneFlags::IK));
        let was = before(&pmx, List::Bones, 0).unwrap();
        (pmx.bones[0].ik.target, pmx.bones[0].ik.limit_angle) = (1, 0.5);
        spread_classic(&mut pmx, &was, 0, &[1]);
        assert_eq!((pmx.bones[1].ik.target, pmx.bones[1].ik.loop_count, pmx.bones[1].ik.limit_angle), (1, 0, 0.5));
    }
}
