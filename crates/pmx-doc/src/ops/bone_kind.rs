//! Виды костей, какими их различал формат PMD: по ним старый редактор красит строки и меняет тип.

use mmd_format::pmx::{BoneFlags as F, Pmx};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum BoneKind {
    Rotate = 0,
    RotateMove = 1,
    Ik = 2,
    /// Звено цепочки IK.
    IkLink = 4,
    /// Поворачивается вслед за другой костью.
    RotateEffect = 5,
    /// Цель IK.
    IkTarget = 6,
    Hidden = 7,
    Twist = 8,
    /// Берёт у другой кости долю поворота.
    RotateRatio = 9,
}

/// Ближайший вид каждой кости.
pub fn kinds(pmx: &Pmx) -> Vec<BoneKind> {
    let mut kinds: Vec<BoneKind> = pmx
        .bones
        .iter()
        .map(|b| {
            if b.flags.contains(F::INHERIT_ROTATION) {
                if b.layer == 0 || b.inherit_ratio != 1.0 { BoneKind::RotateRatio } else { BoneKind::RotateEffect }
            } else if b.flags.contains(F::FIXED_AXIS) {
                BoneKind::Twist
            } else if !b.flags.contains(F::VISIBLE) {
                BoneKind::Hidden
            } else if b.flags.contains(F::MOVABLE) {
                BoneKind::RotateMove
            } else {
                BoneKind::Rotate
            }
        })
        .collect();
    let chains = || pmx.bones.iter().filter(|b| b.flags.contains(F::IK));
    let mut mark = |bone: i32, kind: BoneKind| {
        if let Some(place) = usize::try_from(bone).ok().and_then(|b| kinds.get_mut(b)) {
            *place = kind;
        }
    };
    chains().flat_map(|b| &b.ik.links).for_each(|l| mark(l.bone, BoneKind::IkLink));
    chains().for_each(|b| mark(b.ik.target, BoneKind::IkTarget));
    pmx.bones.iter().zip(&mut kinds).filter(|(b, _)| b.flags.contains(F::IK)).for_each(|(_, k)| *k = BoneKind::Ik);
    kinds
}

/// Число, с которым меняет тип список костей: номер кости для «Под влиянием вращения» и сотые доли для «Вращения связи».
const LIST_NUMBER: i32 = 100;

/// Сменить тип из списка костей: ось кручения ещё и направляется к хвосту.
pub fn convert(pmx: &mut Pmx, bones: &[usize], kind: BoneKind) {
    set_kind(pmx, bones, kind, LIST_NUMBER);
    if kind != BoneKind::Twist {
        return;
    }
    for &i in bones {
        let Some(bone) = pmx.bones.get(i).filter(|b| b.flags.contains(F::TAIL_IS_BONE)) else { continue };
        let Some(to) = usize::try_from(bone.tail_bone).ok().and_then(|t| pmx.bones.get(t)) else { continue };
        let way: [f32; 3] = std::array::from_fn(|k| to.position[k] - bone.position[k]);
        let length = way.iter().map(|v| v * v).sum::<f32>().sqrt();
        if length > 0.0 {
            pmx.bones[i].fixed_axis = way.map(|v| v / length);
        }
    }
}

/// Сделать кости такими, какими их различал PMD. `number` хранился там рядом с типом.
pub fn set_kind(pmx: &mut Pmx, bones: &[usize], kind: BoneKind, number: i32) {
    for &i in bones {
        let Some(bone) = pmx.bones.get_mut(i) else { continue };
        bone.flags.set(F::ROTATABLE | F::VISIBLE | F::ENABLED, true);
        bone.flags.set(F::MOVABLE | F::IK | F::INHERIT_ROTATION | F::FIXED_AXIS, false);
        match kind {
            BoneKind::RotateMove => bone.flags.set(F::MOVABLE, true),
            BoneKind::Ik => {
                bone.flags.set(F::MOVABLE | F::IK, true);
                bone.layer = 1;
                super::classic::fresh_ik(bone);
            }
            BoneKind::RotateEffect => {
                bone.flags.set(F::INHERIT_ROTATION, true);
                (bone.inherit_parent, bone.inherit_ratio, bone.layer) = (number, 1.0, 2);
            }
            BoneKind::RotateRatio => {
                bone.flags.set(F::INHERIT_ROTATION, true);
                bone.flags.set(F::TAIL_IS_BONE | F::VISIBLE, false);
                (bone.inherit_parent, bone.inherit_ratio) = (0, number as f32 * 0.01);
            }
            BoneKind::Hidden | BoneKind::IkTarget => bone.flags.set(F::VISIBLE, false),
            BoneKind::Twist => bone.flags.set(F::FIXED_AXIS, true),
            BoneKind::Rotate | BoneKind::IkLink => {}
        }
    }
    // Кости с номером 100 из списка может и не быть.
    let count = pmx.bones.len() as i32;
    for &i in bones {
        if let Some(bone) = pmx.bones.get_mut(i)
            && bone.inherit_parent >= count
        {
            bone.inherit_parent = -1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mmd_format::pmx::{Bone, IkLink};

    #[test]
    fn a_kind_set_is_the_kind_seen() {
        let shown = F::ROTATABLE | F::VISIBLE | F::ENABLED;
        let mut p = Pmx { bones: vec![Bone { flags: shown, ..Bone::default() }; 4], ..Pmx::default() };
        for kind in [BoneKind::Rotate, BoneKind::RotateMove, BoneKind::Ik, BoneKind::Hidden, BoneKind::Twist, BoneKind::RotateRatio] {
            p.bones[0].layer = 0;
            convert(&mut p, &[0], kind);
            assert_eq!(kinds(&p)[0], kind);
        }
        convert(&mut p, &[0], BoneKind::Ik);
        p.bones[0].ik.target = 2;
        p.bones[0].ik.links = vec![IkLink { bone: 1, limit: None }];
        assert_eq!(kinds(&p), [BoneKind::Ik, BoneKind::IkLink, BoneKind::IkTarget, BoneKind::Rotate]);
    }

    #[test]
    fn the_list_and_the_building_window_put_different_numbers() {
        let bone = |x: f32| Bone { position: [x, 0.0, 0.0], ..Bone::default() };
        let mut p = Pmx { bones: (0..101).map(|n| bone(n as f32)).collect(), ..Pmx::default() };
        let first = |p: &Pmx| (p.bones[1].inherit_parent, p.bones[1].inherit_ratio);
        convert(&mut p, &[1], BoneKind::RotateEffect);
        assert_eq!(first(&p), (100, 1.0));
        set_kind(&mut p, &[1], BoneKind::RotateEffect, 0);
        assert_eq!(first(&p), (0, 1.0));
        convert(&mut p, &[1], BoneKind::RotateRatio);
        assert_eq!(first(&p), (0, 1.0));
        set_kind(&mut p, &[1], BoneKind::RotateRatio, 0);
        assert_eq!(first(&p), (0, 0.0));
        // Ось кручения к хвосту направляет только список.
        p.bones[1].flags.set(F::TAIL_IS_BONE, true);
        (p.bones[1].tail_bone, p.bones[1].fixed_axis) = (5, [0.0, 1.0, 0.0]);
        set_kind(&mut p, &[1], BoneKind::Twist, 0);
        assert!(p.bones[1].flags.contains(F::FIXED_AXIS) && p.bones[1].fixed_axis == [0.0, 1.0, 0.0]);
        convert(&mut p, &[1], BoneKind::Twist);
        assert_eq!(p.bones[1].fixed_axis, [1.0, 0.0, 0.0]);
    }
}
