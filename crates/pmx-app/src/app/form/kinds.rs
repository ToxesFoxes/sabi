//! Цвета, которыми PMX Editor помечает строки списков, и окно «Типы костей».

use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use mmd_format::pmx::{BodyMode, FrameItem, RigidBody};
use pmx_doc::ops::bone_kind::{self, BoneKind};
use pmx_doc::ops::classic::IkLimits;
use sabi_ui::classic::Tints;

use super::tool::tool_at;
use super::*;

const fn rgb([r, g, b]: [u8; 3]) -> Color32 {
    Color32::from_rgb(r, g, b)
}

/// Цвета, которые можно переписать своими файлами, как в PMX Editor.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::app) struct Colors {
    bones: [[u8; 3]; 10],
    modes: [[u8; 3]; 3],
    pub groups: [[u8; 3]; 16],
    pub joints: [[u8; 3]; 6],
    morphs: [[u8; 3]; 11],
    panels: [[u8; 3]; 5],
    /// Анкеры: в красном первых трёх — размер точки и прозрачность обычного и выбранного; дальше цвета точек,
    /// выбранной точки, выбранного каркаса, каркасов по видам веса и значка в списке.
    pub anchors: [[u8; 3]; 12],
}

impl Default for Colors {
    fn default() -> Self {
        Self {
            bones: [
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
            ],
            modes: [[200, 255, 150], [255, 200, 150], [255, 255, 150]],
            groups: [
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
            ],
            joints: [[255, 255, 70], [255, 114, 131], [233, 211, 255], [174, 255, 112], [109, 162, 255], [255, 155, 230]],
            morphs: [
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
            ],
            panels: [[255, 255, 255], [173, 255, 47], [135, 206, 235], [255, 192, 203], [211, 211, 211]],
            anchors: [
                [10, 0, 0],
                [77, 0, 0],
                [153, 0, 0],
                [0, 120, 120],
                [255, 0, 0],
                [255, 0, 0],
                [200, 255, 100],
                [38, 153, 255],
                [50, 130, 122],
                [157, 122, 255],
                [255, 128, 128],
                [100, 100, 255],
            ],
        }
    }
}

/// Цвет из строки «R,G,B». Не три части — белый, не число — ноль; `None` — число больше 255 или меньше нуля.
fn color(line: &str) -> Option<[u8; 3]> {
    let parts: Vec<&str> = line.split(',').collect();
    let Ok(parts) = <[&str; 3]>::try_from(parts) else { return Some([255; 3]) };
    let [r, g, b] = parts.map(|part| u8::try_from(part.trim().parse::<i32>().unwrap_or(0)).ok());
    Some([r?, g?, b?])
}

impl Colors {
    /// Прочитать файлы из папки. Чего в них нет, остаётся обычным; файл с негодным числом не действует весь.
    fn read(folder: &Path) -> Self {
        let mut colors = Self::default();
        let lists: [(&str, &mut [[u8; 3]]); 7] = [
            ("Bone", &mut colors.bones),
            ("BodyMode", &mut colors.modes),
            ("BodyGroup", &mut colors.groups),
            ("JointKind", &mut colors.joints),
            ("MorphKind", &mut colors.morphs),
            ("MorphPanel", &mut colors.panels),
            ("Anchor", &mut colors.anchors),
        ];
        for (name, list) in lists {
            let Ok(text) = std::fs::read(folder.join(name).with_extension("txt")) else { continue };
            let text = String::from_utf8_lossy(&text);
            let own: Option<Vec<[u8; 3]>> = text.trim_start_matches('\u{feff}').lines().map(color).collect();
            list.iter_mut().zip(own.unwrap_or_default()).for_each(|(old, new)| *old = new);
        }
        colors
    }
}

/// Файл или папка в папке данных PMX Editor: `_data` рядом с программой или той, что названа в `_data.path`.
pub(in crate::app) fn beside(name: &str) -> Option<PathBuf> {
    static DATA: LazyLock<Option<PathBuf>> = LazyLock::new(|| Some(crate::app::files::data_of(std::env::current_exe().ok()?.parent()?)));
    Some(DATA.as_ref()?.join(name))
}

/// Текст в Shift-JIS, а с меткой в начале — в UTF-8.
fn plain_text(bytes: &[u8]) -> String {
    match bytes.strip_prefix(b"\xef\xbb\xbf") {
        Some(text) => String::from_utf8_lossy(text).into_owned(),
        None => mmd_format::text::decode_sjis(bytes),
    }
}

/// Свой текст человека из `_data` рядом с программой.
pub(super) fn own_text(name: &str) -> Option<String> {
    beside(name).and_then(|path| std::fs::read(path).ok()).map(|text| plain_text(&text))
}

/// Пределы звеньев IK этого запуска: свои из `_data/IKLimit.txt`, а без него — обычные.
pub(crate) fn ik_limits() -> &'static IkLimits {
    static LIMITS: LazyLock<IkLimits> = LazyLock::new(|| own_text("IKLimit.txt").map(|text| IkLimits::parse(&text)).unwrap_or_default());
    &LIMITS
}

/// Цвета этого запуска. Файлы лежат там же, где у PMX Editor: в `_data/ListItemColor` рядом с программой.
pub(in crate::app) fn colors() -> &'static Colors {
    static COLORS: LazyLock<Colors> = LazyLock::new(|| beside("ListItemColor").map(|folder| Colors::read(&folder)).unwrap_or_default());
    &COLORS
}

fn of(list: &[[u8; 3]], index: usize) -> Option<Color32> {
    list.get(index).copied().map(rgb)
}

pub(super) fn group(index: usize) -> Color32 {
    of(&colors().groups, index).unwrap_or(Color32::WHITE)
}

pub(super) fn mode(mode: BodyMode) -> Color32 {
    rgb(colors().modes[match mode {
        BodyMode::Static => 0,
        BodyMode::Dynamic => 1,
        _ => 2,
    }])
}

/// Цвета для раскрывающихся списков «Группа» морфа и «Тип» привязки.
pub(super) fn panels() -> Vec<Color32> {
    colors().panels[1..].iter().copied().map(rgb).collect()
}

/// Цвета, которые о своих списках спрашивают плагины.
pub(in crate::app) fn asked(kind: &str) -> Option<&'static [[u8; 3]]> {
    Some(match kind {
        "groups" => &colors().groups,
        "bones" => &colors().bones,
        "modes" => &colors().modes,
        "panels" => &colors().panels,
        _ => return None,
    })
}

pub(super) fn bones() -> Vec<Color32> {
    colors().bones.map(rgb).into()
}

pub(super) fn modes() -> Vec<Color32> {
    colors().modes.map(rgb).into()
}

pub(super) fn shapes() -> Vec<Color32> {
    [[200, 255, 200], [255, 200, 200], [200, 200, 255]].map(rgb).into()
}

pub(super) fn groups() -> Vec<Color32> {
    colors().groups.map(rgb).into()
}

pub(super) fn joints() -> Vec<Color32> {
    colors().joints.map(rgb).into()
}

fn morph(m: &pmx::Morph) -> Tints {
    [of(&colors().morphs, m.offsets.kind_byte().into()), of(&colors().panels, m.panel.to_byte().into())]
}

fn body(b: &RigidBody) -> Tints {
    [Some(mode(b.mode)), of(&colors().groups, b.group.into())]
}

/// Квадратики строки главного списка. `bones` — виды всех костей.
pub(super) fn of_row(p: &Pmx, tab: Tab, bones: &[BoneKind], i: usize) -> Tints {
    match tab {
        Tab::Materials => {
            let m = &p.materials[i];
            let part = |k: usize| (((m.diffuse[k] + m.ambient[k]) * 0.5).clamp(0.0, 1.0) * 255.0) as u8;
            [Some(rgb([part(0), part(1), part(2)])), None]
        }
        Tab::Bones => [bones.get(i).and_then(|k| of(&colors().bones, *k as usize)), None],
        Tab::Morphs => morph(&p.morphs[i]),
        Tab::Bodies => body(&p.rigid_bodies[i]),
        Tab::Joints => [of(&colors().joints, p.joints[i].kind.to_byte().into()), None],
        _ => [None; 2],
    }
}

/// Квадратики записи рамки: как у кости или у морфа, на которые она указывает.
pub(super) fn of_item(p: &Pmx, bones: &[BoneKind], frame_item: FrameItem) -> Tints {
    match frame_item {
        FrameItem::Bone(b) => [usize::try_from(b).ok().and_then(|b| bones.get(b)).and_then(|k| of(&colors().bones, *k as usize)), None],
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
        self.form.bone_type_asked = true;
    }

    pub(super) fn bone_type_ui(&mut self, ctx: &egui::Context) {
        let Some(mut chosen) = self.form.bone_type else { return };
        let titles: Vec<String> = TYPES.iter().map(|(title, _)| crate::i18n::tr(title).to_owned()).collect();
        let (mut open, mut ok, mut cancel) = (true, false, false);
        let asked = std::mem::take(&mut self.form.bone_type_asked);
        tool_at(ctx, t!("Типы костей"), vec2(229.0, 77.0), &mut open, asked, |f| {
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
                a.edit_rows("Тип кости", |p| bone_kind::convert(p, &bones, *kind), bones.clone());
                // Выбранной остаётся только первая.
                if let Some(model) = &mut a.model {
                    model.selection.bone.set(bones.first().copied());
                }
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

    /// Изменить кости и запомнить, какие из них правились поштучно.
    fn edit_rows<R>(&mut self, label: &str, apply: impl FnOnce(&mut Pmx) -> R, rows: Vec<usize>) {
        let Some(model) = &mut self.model else { return };
        let before = model.doc.revision();
        model.doc.edit(label, Sections::BONES, apply);
        if model.doc.revision() != before {
            model.doc.mark_rows(rows);
        }
    }

    fn each_bone(&mut self, what: Each) {
        use mmd_format::pmx::BoneFlags;
        let bones = self.selected_all(List::Bones);
        // Одной кости шаг — её собственный, у нескольких правился весь список.
        let rows = if let [bone] = bones[..] { vec![bone] } else { Vec::new() };
        match what {
            Each::Tail => {
                let Some(p) = self.document().map(|d| d.pmx()) else { return };
                let found: Vec<_> = bones.iter().map(|b| (*b, only_child(p, *b))).collect();
                if found.iter().any(|(_, child)| child.is_err()) {
                    self.result(t!("Есть кости с несколькими потомками: им хвост нужно указать самому"));
                }
                let join = |p: &mut Pmx| {
                    for (bone, child) in found.iter().filter_map(|(b, c)| Some((*b, c.ok().flatten()?))) {
                        p.bones[bone].tail_bone = child as i32;
                        p.bones[bone].flags.set(BoneFlags::TAIL_IS_BONE, true);
                    }
                };
                self.edit_rows("Хвост кости", join, rows);
            }
            Each::Axis => self.edit_rows("Фиксированная ось", |p| pmx_doc::ops::classic::fix_axis(p, &bones), rows),
            Each::Local => self.edit_rows("Локальные оси", |p| pmx_doc::ops::skeleton::set_local_axes(p, &bones), rows),
        }
    }

    pub(in crate::app) fn fill_frame(&mut self, items: &[FrameItem]) {
        let Some(frame) = self.selected_all(List::Frames).first().copied() else { return };
        self.edit("Добавить в рамку", Sections::FRAMES, |p| p.display_frames[frame].items.extend_from_slice(items));
        self.form.row.set(None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn own_texts_are_read_in_both_encodings() {
        assert_eq!(plain_text("\u{feff}привязка".as_bytes()), "привязка");
        assert_eq!(plain_text(&[0x83, 0x6f, 0x83, 0x6c]), "バネ");
    }

    #[test]
    fn colour_files_replace_the_usual_colours() {
        let folder = std::env::temp_dir().join(format!("sabi-цвета-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let write = |name: &str, text: &str| std::fs::write(folder.join(name), text).unwrap();
        write("Bone.txt", "\u{feff}1,2,3\r\n 4 , 5 ,x\r\n\r\n");
        write("BodyMode.txt", "1,2,3\n300,0,0\n");
        write("Anchor.txt", "20,0,0\n");
        write("JointKind.txt", &"7,7,7\n".repeat(20));
        let (read, usual) = (Colors::read(&folder), Colors::default());
        std::fs::remove_dir_all(&folder).unwrap();
        assert_eq!(read.bones[..4], [[1, 2, 3], [4, 5, 0], [255; 3], usual.bones[3]]);
        assert_eq!((read.modes, read.joints), (usual.modes, [[7; 3]; 6]));
        assert_eq!(read.anchors[..2], [[20, 0, 0], usual.anchors[1]]);
        assert_eq!((read.groups, usual.groups[3]), (usual.groups, [127, 255, 212]));
    }
}
