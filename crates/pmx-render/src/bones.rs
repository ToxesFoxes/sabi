//! Кости в 3D-виде: значок в начале кости и сужающийся луч к её хвосту.
//!
//! Вид значков — как в PMX Editor: круг вращается, квадрат ещё и двигается,
//! оранжевый квадрат — IK, оранжевый круг — звено или цель IK, круг с крестом
//! вращается вокруг одной оси. Размер на экране не зависит от расстояния.

use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec2, Vec3};
use mmd_format::pmx::{Bone, BoneFlags, Pmx};

use crate::pick::{self, PickView};

const NORMAL: [f32; 4] = [0.39, 0.39, 0.9, 1.0];
const IK: [f32; 4] = [0.97, 0.58, 0.11, 1.0];
const SELECTED: [f32; 4] = [1.0, 0.2, 0.2, 1.0];
const MOVED: [f32; 4] = [0.39, 1.0, 0.39, 1.0];
const HIDDEN: [f32; 4] = [0.63, 0.63, 0.63, 1.0];

/// Что за кость: от этого зависит её значок.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoneKind {
    Rotate = 0,
    Move = 1,
    Ik = 2,
    /// Звено цепочки IK или кость, которую она тянет к цели.
    IkChain = 3,
    /// Вращается только вокруг своей оси.
    Twist = 4,
    /// Не показывается в MMD.
    Hidden = 5,
}

/// Кость, какой она видна сейчас: в исходном положении или в позе.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoneHandle {
    pub bone: usize,
    pub kind: BoneKind,
    pub head: Vec3,
    /// Куда указывает кость; `None` — никуда.
    pub tail: Option<Vec3>,
    pub selected: bool,
    pub moved: bool,
}

/// Какие кости показать и как.
#[derive(Clone, Copy, Default)]
pub struct BoneView<'a> {
    /// Положение каждой кости в позе; без него кости стоят как в модели.
    pub pose: Option<&'a [Mat4]>,
    /// Выбранные кости: они видны, даже если скрыты.
    pub selected: &'a [usize],
    /// Кости, сдвинутые руками.
    pub moved: &'a [usize],
    /// Показывать и скрытые кости.
    pub hidden: bool,
    /// Как в PMX Editor: скрытая кость не видна и выбранная, порядок — как в списке, значки — `classic_kinds`.
    pub strict: bool,
}

/// Вид каждой кости модели.
pub fn bone_kinds(pmx: &Pmx) -> Vec<BoneKind> {
    let own = |b: &Bone| {
        if b.flags.contains(BoneFlags::IK) {
            BoneKind::Ik
        } else if !b.flags.contains(BoneFlags::VISIBLE) {
            BoneKind::Hidden
        } else if b.flags.contains(BoneFlags::FIXED_AXIS) {
            BoneKind::Twist
        } else if b.flags.contains(BoneFlags::MOVABLE) {
            BoneKind::Move
        } else {
            BoneKind::Rotate
        }
    };
    let mut kinds: Vec<BoneKind> = pmx.bones.iter().map(own).collect();
    for ik in pmx.bones.iter().filter(|b| b.flags.contains(BoneFlags::IK)).map(|b| &b.ik) {
        for bone in ik.links.iter().map(|link| link.bone).chain([ik.target]) {
            if let Some(kind) = usize::try_from(bone).ok().and_then(|i| kinds.get_mut(i))
                && *kind != BoneKind::Ik
            {
                *kind = BoneKind::IkChain;
            }
        }
    }
    // Скрытая кость скрыта, чем бы она ни была занята.
    for (kind, bone) in kinds.iter_mut().zip(&pmx.bones) {
        if !bone.flags.contains(BoneFlags::VISIBLE) {
            *kind = BoneKind::Hidden;
        }
    }
    kinds
}

/// Вид костей по правилам PMX Editor: цель IK своего значка не имеет, а кость, которая берёт вращение
/// у другой, — кружок или квадрат, что бы ещё она ни умела.
pub fn classic_kinds(pmx: &Pmx) -> Vec<BoneKind> {
    #[derive(Clone, Copy, PartialEq)]
    enum Part {
        Target,
        Link,
    }
    let mut parts = vec![None; pmx.bones.len()];
    // Последняя цепочка главнее, а внутри неё звено главнее цели.
    for ik in pmx.bones.iter().filter(|b| b.flags.contains(BoneFlags::IK)).map(|b| &b.ik) {
        for (bone, part) in [(ik.target, Part::Target)].into_iter().chain(ik.links.iter().map(|link| (link.bone, Part::Link))) {
            if let Some(slot) = usize::try_from(bone).ok().and_then(|i| parts.get_mut(i)) {
                *slot = Some(part);
            }
        }
    }
    let kind = |(b, part): (&Bone, Option<Part>)| {
        let own = if b.flags.contains(BoneFlags::MOVABLE) { BoneKind::Move } else { BoneKind::Rotate };
        if !b.flags.contains(BoneFlags::VISIBLE) {
            BoneKind::Hidden
        } else if b.flags.contains(BoneFlags::IK) {
            BoneKind::Ik
        } else if let Some(part) = part {
            if part == Part::Link { BoneKind::IkChain } else { own }
        } else if b.flags.contains(BoneFlags::INHERIT_ROTATION) {
            if b.layer == 0 || b.inherit_ratio != 1.0 { own } else { BoneKind::Rotate }
        } else if b.flags.contains(BoneFlags::FIXED_AXIS) {
            BoneKind::Twist
        } else {
            own
        }
    };
    pmx.bones.iter().zip(parts).map(kind).collect()
}

/// Видимые кости. Рисуются по порядку: выбранные и IK идут последними, чтобы их
/// не закрывали стоящие там же.
pub fn bone_handles(pmx: &Pmx, view: &BoneView) -> Vec<BoneHandle> {
    let pose = view.pose.filter(|pose| pose.len() == pmx.bones.len());
    let place = |i: usize| pose.map_or_else(|| Vec3::from(pmx.bones[i].position), |pose| pose[i].w_axis.truncate());
    let marks = |list: &[usize]| {
        let mut marks = vec![false; pmx.bones.len()];
        list.iter().for_each(|&i| marks.get_mut(i).into_iter().for_each(|m| *m = true));
        marks
    };
    let (chosen, moved) = (marks(view.selected), marks(view.moved));
    let mut handles: Vec<BoneHandle> = Vec::new();
    let kinds = if view.strict { classic_kinds(pmx) } else { bone_kinds(pmx) };
    for (i, (bone, kind)) in pmx.bones.iter().zip(kinds).enumerate() {
        let selected = chosen[i];
        let head = place(i);
        if (kind == BoneKind::Hidden && !view.hidden && (view.strict || !selected)) || !head.is_finite() {
            continue;
        }
        let tail = if bone.flags.contains(BoneFlags::TAIL_IS_BONE) {
            usize::try_from(bone.tail_bone).ok().filter(|t| *t < pmx.bones.len()).map(place)
        } else {
            // Хвост-смещение поворачивается вместе с костью.
            let offset = Vec3::from(bone.tail_offset);
            Some(pose.map_or(head + offset, |pose| pose[i].transform_point3(offset)))
        };
        let tail = tail.filter(|t| t.is_finite() && t.distance_squared(head) > 1e-10);
        handles.push(BoneHandle { bone: i, kind, head, tail, selected, moved: moved[i] });
    }
    if !view.strict {
        handles.sort_by_key(|h| (h.selected, h.kind == BoneKind::Ik));
    }
    handles
}

/// Кости под точкой экрана: сначала те, чей значок не дальше `reach`, а если
/// таких нет — те, на чей луч попала точка. `size` — размер значка.
pub fn bones_under(view: &PickView, handles: &[BoneHandle], point: Vec2, reach: f32, size: f32) -> Vec<usize> {
    let heads: Vec<[f32; 3]> = handles.iter().map(|h| h.head.into()).collect();
    let mut found = pick::near_points(view, &heads, point, reach);
    // Порядок рисования не должен решать, какая из совпавших костей попадётся первой.
    found.sort_by_key(|&i| {
        let far = view.project(heads[i]).map_or(0.0, |p| p.distance(point).round());
        (far as u32, (view.eye().distance(handles[i].head) * 1000.0) as u64, handles[i].bone)
    });
    if !found.is_empty() {
        return found.into_iter().map(|i| handles[i].bone).collect();
    }
    let beam = |h: &BoneHandle| {
        let (a, b) = (view.project(h.head.into())?, view.project(h.tail?.into())?);
        let along = ((point - a).dot(b - a) / (b - a).length_squared().max(1e-6)).clamp(0.0, 1.0);
        let half = size.min(a.distance(b)) * 0.5 * (1.0 - along);
        let away = a.lerp(b, along).distance(point);
        (away <= half + 2.0).then_some((away, h.bone))
    };
    let mut beams: Vec<(f32, usize)> = handles.iter().filter_map(beam).collect();
    beams.sort_by(|a, b| a.0.total_cmp(&b.0));
    beams.into_iter().map(|(_, bone)| bone).collect()
}

/// Кость для видеокарты: из одной записи рисуются и луч, и значок.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub(crate) struct BoneInstance {
    pub head: [f32; 3],
    pub kind: f32,
    pub tail: [f32; 3],
    /// Заливка луча.
    pub fill: f32,
    pub color: [f32; 4],
    /// Второй цвет значка.
    pub rim: [f32; 4],
}

impl From<&BoneHandle> for BoneInstance {
    fn from(h: &BoneHandle) -> Self {
        let state = if h.selected {
            Some(SELECTED)
        } else if h.moved {
            Some(MOVED)
        } else {
            None
        };
        let (color, rim) = match h.kind {
            BoneKind::Hidden => (state.unwrap_or(HIDDEN), state.unwrap_or(HIDDEN)),
            BoneKind::Ik | BoneKind::IkChain => (state.unwrap_or(NORMAL), IK),
            _ => (state.unwrap_or(NORMAL), state.unwrap_or(NORMAL)),
        };
        Self {
            head: h.head.into(),
            kind: h.kind as u8 as f32,
            tail: h.tail.unwrap_or(h.head).into(),
            fill: if h.selected { 0.45 } else { 0.18 },
            color,
            rim,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Camera;
    use mmd_format::pmx::{self, IkLink};

    fn bone(position: [f32; 3], flags: BoneFlags) -> Bone {
        Bone { position, flags, tail_bone: -1, ..Bone::default() }
    }

    #[test]
    fn the_icon_tells_what_the_bone_can_do() {
        let shown = BoneFlags::VISIBLE;
        let mut pmx = Pmx::default();
        for flags in [shown, shown | BoneFlags::MOVABLE, shown | BoneFlags::FIXED_AXIS, BoneFlags::empty(), shown, shown] {
            pmx.bones.push(bone([0.0; 3], flags));
        }
        let links = vec![IkLink { bone: 4, limit: None }, IkLink { bone: 99, limit: None }];
        pmx.bones.push(Bone { ik: pmx::Ik { target: 5, links, ..Default::default() }, ..bone([0.0; 3], shown | BoneFlags::IK) });
        use BoneKind::*;
        assert_eq!(bone_kinds(&pmx), [Rotate, Move, Twist, Hidden, IkChain, IkChain, Ik]);
        // У PMX Editor цель IK — обычная кость.
        assert_eq!(classic_kinds(&pmx), [Rotate, Move, Twist, Hidden, IkChain, Rotate, Ik]);
        // Скрытая кость видна по просьбе или когда выбрана.
        let count = |view: &BoneView| bone_handles(&pmx, view).len();
        assert_eq!(count(&BoneView::default()), 6);
        assert_eq!(count(&BoneView { hidden: true, ..BoneView::default() }), 7);
        assert_eq!(bone_handles(&pmx, &BoneView { selected: &[3], ..BoneView::default() }).last().map(|h| h.bone), Some(3));
    }

    #[test]
    fn old_icons_follow_the_order_of_checks_of_pmx_editor() {
        use BoneKind::*;
        let (shown, turned) = (BoneFlags::VISIBLE, BoneFlags::VISIBLE | BoneFlags::INHERIT_ROTATION);
        let (movable, axis) = (BoneFlags::MOVABLE, BoneFlags::FIXED_AXIS);
        let mut pmx = Pmx::default();
        for (flags, layer, inherit_ratio, kind) in [
            (turned | movable, 0, 1.0, Move),
            (turned | movable, 1, 0.5, Move),
            (turned | movable, 1, 1.0, Rotate),
            (turned | axis, 0, 1.0, Rotate),
            (turned | axis, 1, 1.0, Rotate),
            (shown | axis | movable, 1, 1.0, Twist),
            (BoneFlags::INHERIT_ROTATION, 0, 1.0, Hidden),
        ] {
            pmx.bones = vec![Bone { layer, inherit_ratio, ..bone([0.0; 3], flags) }];
            assert_eq!(classic_kinds(&pmx), [kind], "{flags:?} {layer} {inherit_ratio}");
        }
        // Кость 0 — звено первой цепочки и цель второй, кость 1 — наоборот, кость 2 в одной цепочке и то и другое.
        let ik = |target, links: &[i32]| Bone {
            ik: pmx::Ik { target, links: links.iter().map(|&bone| IkLink { bone, limit: None }).collect(), ..Default::default() },
            ..bone([0.0; 3], shown | BoneFlags::IK)
        };
        pmx.bones = vec![bone([0.0; 3], shown | movable), bone([0.0; 3], shown), bone([0.0; 3], shown)];
        pmx.bones.extend([ik(1, &[0]), ik(0, &[1, 2]), ik(2, &[2])]);
        assert_eq!(classic_kinds(&pmx), [Move, IkChain, IkChain, Ik, Ik, Ik]);
        let kinds = |strict| bone_handles(&pmx, &BoneView { strict, ..BoneView::default() }).iter().map(|h| h.kind).collect::<Vec<_>>();
        assert_eq!((kinds(true)[0], kinds(false)[0]), (Move, IkChain));
    }

    #[test]
    fn a_bone_is_taken_by_its_icon_or_by_its_beam() {
        let view = PickView::new(&Camera { target: Vec3::ZERO, distance: 30.0, ..Camera::default() }, 400.0, 400.0);
        let mut pmx = Pmx::default();
        pmx.bones.push(Bone { tail_offset: [6.0, 0.0, 0.0], ..bone([0.0; 3], BoneFlags::VISIBLE) });
        pmx.bones.push(bone([0.0, 5.0, 0.0], BoneFlags::VISIBLE));
        let handles = bone_handles(&pmx, &BoneView::default());
        assert_eq!(handles[1].tail, None);
        let under = |at: [f32; 3], shift: f32| bones_under(&view, &handles, view.project(at).unwrap() + Vec2::new(0.0, shift), 6.0, 12.0);
        assert_eq!(under([0.0, 5.0, 0.0], 3.0), [1]);
        assert_eq!(under([3.0, 0.0, 0.0], 2.0), [0]);
        assert!(under([3.0, 0.0, 0.0], 12.0).is_empty());
        // В позе кость ищут там, где она стоит.
        let pose = [Mat4::from_translation(Vec3::new(0.0, -5.0, 0.0)), Mat4::IDENTITY];
        let posed = bone_handles(&pmx, &BoneView { pose: Some(&pose), ..BoneView::default() });
        assert_eq!(posed[0].tail, Some(Vec3::new(6.0, -5.0, 0.0)));
    }
}
