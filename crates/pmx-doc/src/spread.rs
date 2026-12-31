//! Правка сразу нескольких объектов: что изменили у одного, меняется у всех
//! выбранных.
//!
//! Переносится не весь объект, а только те поля, которые отличаются от
//! состояния до правки. У позиций, размеров и цветов — отдельно каждая
//! составляющая, у флагов — отдельно каждый флаг: поставив одному телу
//! высоту 10, остальным не навязывают его ширину. Состав (звенья IK,
//! содержимое морфа) не переносится никогда, имена и заметки — только через `spread_names`.

use mmd_format::pmx::*;

use crate::Sections;
use crate::ops::List;

/// Объект в том виде, в каком он был до правки.
#[derive(Clone, Debug)]
pub enum Before {
    Material(Box<Material>),
    Bone(Box<Bone>),
    Morph(MorphPanel),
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
            Before::Morph(_) => Sections::MORPHS,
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
        List::Morphs => Before::Morph(pmx.morphs.get(index)?.panel),
        List::Bodies => Before::Body(Box::new(pmx.rigid_bodies.get(index)?.clone())),
        List::Joints => Before::Joint(Box::new(pmx.joints.get(index)?.clone())),
        List::SoftBodies => Before::SoftBody(Box::new(pmx.soft_bodies.get(index)?.clone())),
        List::Textures | List::Frames => return None,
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
        Before::Morph(old) => {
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
    }
}

/// То же для имён и заметки: старый редактор раздавал выбранным и их.
pub fn spread_names(pmx: &mut Pmx, before: &Before, index: usize, others: &[usize]) -> usize {
    match before {
        Before::Material(old) => each(&mut pmx.materials, index, others, |new, to, _| {
            carry!(old, new, to, name, name_en, memo);
        }),
        _ => 0,
    }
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
        assert_eq!(spread_names(&mut pmx, &was, 0, &[1]), 1);
        let m = &pmx.materials[1];
        assert_eq!((m.name.as_str(), m.name_en.as_str(), m.memo.as_str()), ("общее", "name 1", "одна на всех"));
    }
}
