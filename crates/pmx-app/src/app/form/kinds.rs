//! Цвета, которыми PMX Editor помечает строки списков, и окно «Типы костей».

use mmd_format::pmx::{BodyMode, FrameItem, RigidBody};
use pmx_doc::ops::bone_kind::{self, BoneKind};
use sabi_ui::classic::Tints;

use super::tool::tool;
use super::*;

const fn rgb([r, g, b]: [u8; 3]) -> Color32 {
    Color32::from_rgb(r, g, b)
}

const BONES: [[u8; 3]; 10] = [
    [145, 200, 255],
    [180, 255, 140],
    [255, 97, 0],
    [255, 255, 255],
    [255, 212, 127],
    [50, 105, 255],
    [255, 147, 156],
    [211, 211, 211],
    [186, 84, 255],
    [174, 165, 255],
];
const MODES: [[u8; 3]; 3] = [[200, 255, 150], [255, 200, 150], [255, 255, 150]];
pub(in crate::app) const GROUPS: [[u8; 3]; 16] = [
    [255, 212, 127],
    [212, 255, 127],
    [127, 255, 127],
    [127, 255, 212],
    [127, 212, 255],
    [127, 127, 255],
    [212, 127, 255],
    [255, 84, 0],
    [255, 255, 0],
    [0, 255, 85],
    [0, 255, 255],
    [0, 85, 255],
    [84, 0, 255],
    [255, 0, 255],
    [255, 0, 84],
    [127, 127, 0],
];
pub(in crate::app) const JOINTS: [[u8; 3]; 6] =
    [[255, 255, 70], [255, 114, 131], [233, 211, 255], [174, 255, 112], [109, 162, 255], [255, 155, 230]];
const MORPHS: [[u8; 3]; 11] = [
    [64, 64, 64],
    [0, 0, 255],
    [255, 128, 0],
    [100, 255, 255],
    [64, 200, 255],
    [64, 200, 255],
    [64, 200, 255],
    [64, 200, 255],
    [64, 255, 0],
    [255, 255, 128],
    [170, 130, 255],
];
const PANELS: [[u8; 3]; 5] = [[255, 255, 255], [173, 255, 47], [135, 206, 235], [255, 192, 203], [211, 211, 211]];

fn of(list: &[[u8; 3]], index: usize) -> Option<Color32> {
    list.get(index).copied().map(rgb)
}

pub(super) fn group(index: usize) -> Color32 {
    of(&GROUPS, index).unwrap_or(Color32::WHITE)
}

pub(super) fn mode(mode: BodyMode) -> Color32 {
    rgb(MODES[match mode {
        BodyMode::Static => 0,
        BodyMode::Dynamic => 1,
        _ => 2,
    }])
}

/// Цвета для раскрывающихся списков «Группа» морфа и «Тип» привязки.
pub(super) fn panels() -> Vec<Color32> {
    PANELS[1..].iter().copied().map(rgb).collect()
}

/// Цвета, которые о своих списках спрашивают плагины.
pub(in crate::app) fn asked(kind: &str) -> Option<&'static [[u8; 3]]> {
    Some(match kind {
        "groups" => &GROUPS,
        "bones" => &BONES,
        "modes" => &MODES,
        "panels" => &PANELS,
        _ => return None,
    })
}

pub(super) fn bones() -> Vec<Color32> {
    BONES.map(rgb).into()
}

pub(super) fn modes() -> Vec<Color32> {
    MODES.map(rgb).into()
}

pub(super) fn shapes() -> Vec<Color32> {
    [[200, 255, 200], [255, 200, 200], [200, 200, 255]].map(rgb).into()
}

pub(super) fn groups() -> Vec<Color32> {
    GROUPS.map(rgb).into()
}

pub(super) fn joints() -> Vec<Color32> {
    JOINTS.map(rgb).into()
}

fn morph(m: &pmx::Morph) -> Tints {
    [of(&MORPHS, m.offsets.kind_byte().into()), of(&PANELS, m.panel.to_byte().into())]
}

fn body(b: &RigidBody) -> Tints {
    [Some(mode(b.mode)), of(&GROUPS, b.group.into())]
}

/// Квадратики строки главного списка. `bones` — виды всех костей.
pub(super) fn of_row(p: &Pmx, tab: Tab, bones: &[BoneKind], i: usize) -> Tints {
    match tab {
        Tab::Materials => {
            let m = &p.materials[i];
            let part = |k: usize| (((m.diffuse[k] + m.ambient[k]) * 0.5).clamp(0.0, 1.0) * 255.0) as u8;
            [Some(rgb([part(0), part(1), part(2)])), None]
        }
        Tab::Bones => [bones.get(i).and_then(|k| of(&BONES, *k as usize)), None],
        Tab::Morphs => morph(&p.morphs[i]),
        Tab::Bodies => body(&p.rigid_bodies[i]),
        Tab::Joints => [of(&JOINTS, p.joints[i].kind.to_byte().into()), None],
        _ => [None; 2],
    }
}

/// Квадратики записи рамки: как у кости или у морфа, на которые она указывает.
pub(super) fn of_item(p: &Pmx, bones: &[BoneKind], frame_item: FrameItem) -> Tints {
    match frame_item {
        FrameItem::Bone(b) => [usize::try_from(b).ok().and_then(|b| bones.get(b)).and_then(|k| of(&BONES, *k as usize)), None],
        FrameItem::Morph(m) => item(&p.morphs, m).map_or([None; 2], morph),
    }
}

/// Виды костей в порядке окна «Типы костей».
const TYPES: [(&str, BoneKind); 7] = [
    ("Вращение", BoneKind::Rotate),
    ("Вращение и Перемещение", BoneKind::RotateMove),
    ("ИК - Вращение", BoneKind::Ik),
    ("Вращение в 2х плоскостях", BoneKind::RotateEffect),
    ("Скрытая", BoneKind::Hidden),
    ("Вращение в 1ой плоскости", BoneKind::Twist),
    ("Область вращения", BoneKind::RotateRatio),
];

impl App {
    /// Открыть окно «Типы костей» на виде, ближайшем к первой из выбранных.
    pub(in crate::app) fn ask_bone_type(&mut self) {
        let Some(first) = self.selected_all(List::Bones).first().copied() else { return };
        let Some(kind) = self.document().and_then(|d| bone_kind::kinds(d.pmx()).get(first).copied()) else { return };
        // Звеньев и целей IK среди видов нет: у них строка пустая.
        self.form.bone_type = Some(TYPES.iter().position(|(_, k)| *k == kind).unwrap_or(TYPES.len()));
    }

    pub(super) fn bone_type_ui(&mut self, ctx: &egui::Context) {
        let Some(mut chosen) = self.form.bone_type else { return };
        let titles: Vec<String> = TYPES.iter().map(|(title, _)| crate::i18n::tr(title).to_owned()).collect();
        let (mut open, mut ok, mut cancel) = (true, false, false);
        tool(ctx, t!("Типы костей"), vec2(229.0, 77.0), &mut open, |f| {
            if let Some(v) = f.combo(t!("Тип кости"), 12.0, 12.0, 202.0, &titles, Some(chosen)) {
                chosen = v;
            }
            ok = f.press(91.0, 42.0, 60.0, 23.0, "OK");
            cancel = f.press(157.0, 42.0, 60.0, 23.0, t!("Отмена"));
        });
        self.form.bone_type = (open && !ok && !cancel).then_some(chosen);
        if let (true, Some((_, kind))) = (ok, TYPES.get(chosen)) {
            self.in_list(|a| {
                let bones = a.selected_all(List::Bones);
                a.edit("Тип кости", Sections::BONES, |p| bone_kind::set_kind(p, &bones, *kind));
            });
        }
    }
}

/// Маленькие кнопки у полей кости.
#[derive(Clone, Copy, Debug)]
pub(in crate::app) enum Each {
    /// «<<» — хвост к единственному потомку.
    Tail,
    /// «>» у предельной оси.
    Axis,
    /// «>» у локальных осей.
    Local,
}

/// Единственный потомок кости; `Err`, если их несколько.
fn only_child(p: &Pmx, bone: usize) -> Result<Option<usize>, ()> {
    let mut children = p.bones.iter().enumerate().filter(|(_, b)| b.parent == bone as i32).map(|(i, _)| i);
    let first = children.next();
    if children.next().is_some() { Err(()) } else { Ok(first) }
}

impl App {
    /// О нескольких костях сразу старый редактор переспрашивает.
    pub(in crate::app) fn bones_each(&mut self, what: Each, ctx: &egui::Context) {
        let act = move |a: &mut App| a.in_list(|a| a.each_bone(what));
        match (self.selected_all(List::Bones).len(), what) {
            (0 | 1, _) => act(self),
            (_, Each::Tail) => self.confirm(t!("Присоединить каждую из выбранных костей к её потомку?"), ctx, move |a, _| act(a)),
            (_, Each::Axis) => self.confirm(t!("Задать предельную ось всем выбранным костям?"), ctx, move |a, _| act(a)),
            (_, Each::Local) => self.confirm(t!("Задать локальные оси всем выбранным костям?"), ctx, move |a, _| act(a)),
        }
    }

    fn each_bone(&mut self, what: Each) {
        use mmd_format::pmx::BoneFlags;
        let bones = self.selected_all(List::Bones);
        match what {
            Each::Tail => {
                let Some(p) = self.document().map(|d| d.pmx()) else { return };
                let found: Vec<_> = bones.iter().map(|b| (*b, only_child(p, *b))).collect();
                if found.iter().any(|(_, child)| child.is_err()) {
                    self.result(t!("Есть кости с несколькими потомками: им хвост нужно указать самому"));
                }
                self.edit("Хвост кости", Sections::BONES, |p| {
                    for (bone, child) in found.iter().filter_map(|(b, c)| Some((*b, c.ok().flatten()?))) {
                        p.bones[bone].tail_bone = child as i32;
                        p.bones[bone].flags.set(BoneFlags::TAIL_IS_BONE, true);
                    }
                });
            }
            Each::Axis => drop(self.edit("Фиксированная ось", Sections::BONES, |p| pmx_doc::ops::classic::fix_axis(p, &bones))),
            Each::Local => drop(self.edit("Локальные оси", Sections::BONES, |p| pmx_doc::ops::skeleton::set_local_axes(p, &bones))),
        }
    }

    pub(in crate::app) fn fill_frame(&mut self, items: &[FrameItem]) {
        let Some(frame) = self.selected_all(List::Frames).first().copied() else { return };
        self.edit("Добавить в рамку", Sections::FRAMES, |p| p.display_frames[frame].items.extend_from_slice(items));
    }
}
