//! Файл модели, готовый к сцене: сама модель, расчёт поз и списки, по которым строятся панели и шкала.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use glam::{Quat, Vec3};
use mmd_format::pmd::kind;
use mmd_format::pmx::{BodyMode, BoneFlags, FrameItem, MorphPanel, Pmx};
use mmd_format::text::FixedText;
use mmd_format::xfile;
use pmx_anim::{Rig, motion_name};

/// Четыре списка морфов на панели, в порядке файла проекта.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Panel {
    Brow,
    Eye,
    Mouth,
    Other,
}

impl Panel {
    pub const ALL: [Panel; 4] = [Panel::Brow, Panel::Eye, Panel::Mouth, Panel::Other];
}

/// Раскрывающаяся строка шкалы.
#[derive(Clone, Debug, PartialEq)]
pub struct RowGroup {
    pub name: String,
    pub name_en: String,
    /// Группа «表情»: в ней морфы.
    pub facial: bool,
    pub bones: Vec<usize>,
    pub morphs: Vec<usize>,
}

pub struct Asset {
    pub path: PathBuf,
    pub pmx: Pmx,
    pub rig: Rig,
    /// Кость по имени, как её называют движения.
    bones: HashMap<String, usize>,
    morphs: HashMap<String, usize>,
    /// Кости с IK.
    pub ik: Vec<usize>,
    /// Кости, которые можно привязать к чужой модели: все подвижные.
    pub parentable: Vec<usize>,
    pub panels: [Vec<usize>; 4],
    /// Группы шкалы без первых двух строк: корня и «показ/IK/привязка».
    pub groups: Vec<RowGroup>,
    /// Служебный первый морф PMD: в PMX его нет, но MMD считает его и ждёт в проекте.
    pub base: Option<String>,
    /// Виды костей, записанные в PMD; `None` — модель не из PMD.
    pmd_kinds: Option<Vec<u8>>,
    /// Вид каждой кости, каким его считает MMD: числа PMD.
    kinds: Vec<u8>,
    /// Кость ведут тела физики.
    pub physical: Vec<bool>,
    /// Материалы файла X, на которых MMD показывает экран.
    pub screens: Vec<usize>,
    /// Автор закрыл модель от правки: её показывают, но не сохраняют.
    pub sealed: bool,
}

impl std::fmt::Debug for Asset {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Asset({})", self.path.display())
    }
}

fn is_x(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("x"))
}

/// Звено IK: сам PMD-конвертер этого вида не отличает.
const IK_LINK: u8 = 4;

/// Виды костей PMX по правилам MMD: скрытость важнее оси, а роль в IK — важнее всего.
fn kinds(pmx: &Pmx) -> Vec<u8> {
    let own = |b: &mmd_format::pmx::Bone| {
        if !b.flags.contains(BoneFlags::VISIBLE) {
            kind::HIDDEN
        } else if b.flags.contains(BoneFlags::FIXED_AXIS) {
            kind::TWIST
        } else if b.flags.contains(BoneFlags::MOVABLE) {
            kind::ROTATE_MOVE
        } else {
            0
        }
    };
    let mut kinds: Vec<u8> = pmx.bones.iter().map(own).collect();
    for (i, bone) in pmx.bones.iter().enumerate().filter(|(_, b)| b.flags.contains(BoneFlags::IK)) {
        kinds[i] = kind::IK;
        for (led, kind) in [(bone.ik.target, kind::IK_TARGET)].into_iter().chain(bone.ik.links.iter().map(|l| (l.bone, IK_LINK))) {
            if let Some(slot) = usize::try_from(led).ok().and_then(|b| kinds.get_mut(b)) {
                *slot = kind;
            }
        }
    }
    kinds
}

/// Кости, которым MMD даёт внешнего родителя: все IK и видимые подвижные, кроме тех, которыми управляет
/// IK, и тех, у кого задана ось.
fn parentable(pmx: &Pmx) -> Vec<usize> {
    let mut led = vec![false; pmx.bones.len()];
    for ik in pmx.bones.iter().filter(|b| b.flags.contains(BoneFlags::IK)).map(|b| &b.ik) {
        for bone in ik.links.iter().map(|l| l.bone).chain([ik.target]) {
            if let Some(slot) = usize::try_from(bone).ok().and_then(|b| led.get_mut(b)) {
                *slot = true;
            }
        }
    }
    let free = |(i, b): &(usize, &mmd_format::pmx::Bone)| {
        let moved = b.flags.contains(BoneFlags::MOVABLE | BoneFlags::VISIBLE) && !b.flags.contains(BoneFlags::FIXED_AXIS);
        b.flags.contains(BoneFlags::IK) || (moved && !led[*i])
    };
    pmx.bones.iter().enumerate().filter(free).map(|(i, _)| i).collect()
}

impl Asset {
    pub fn load(path: &Path) -> Result<Arc<Self>, String> {
        if crate::Vac::is(path) {
            return Self::load(&crate::Vac::read(path)?.file);
        }
        if is_x(path) {
            let data = std::fs::read(path).map_err(|e| format!("не удалось прочитать файл: {e}"))?;
            let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            let (pmx, screens) = xfile::read_with_screens(&data, &name)?;
            return Ok(Self::with(path.to_owned(), pmx, None, None, screens));
        }
        let opened = match mmd_format::open_model(path) {
            Err(e) => {
                let data = std::fs::read(path).ok().filter(|d| Pmx::is_sealed(d)).ok_or_else(|| e.to_string())?;
                let pmx = Pmx::from_bytes_to_show(&data).map_err(|e| e.to_string())?;
                return Ok(Self::with(path.to_owned(), pmx, None, None, Vec::new()).sealed(true));
            }
            Ok(opened) => opened,
        };
        let pmd = (opened.format == mmd_format::ModelFormat::Pmd)
            .then(|| mmd_format::pmd::Pmd::from_bytes(&std::fs::read(path).ok()?).ok())
            .flatten();
        let base = pmd.as_ref().and_then(|p| p.morphs.first()).map(|m| m.name.text());
        let kinds = pmd.map(|p| p.bones.iter().map(|b| b.kind).collect());
        Ok(Self::with(path.to_owned(), opened.pmx, base, kinds, Vec::new()))
    }

    /// Та же модель с правками.
    pub fn changed(&self, pmx: Pmx) -> Arc<Self> {
        Self::with(self.path.clone(), pmx, self.base.clone(), self.pmd_kinds.clone(), self.screens.clone()).sealed(self.sealed)
    }

    fn sealed(self: Arc<Self>, sealed: bool) -> Arc<Self> {
        let mut own = Arc::into_inner(self).expect("модель только что собрана");
        own.sealed = sealed;
        Arc::new(own)
    }

    /// Строка кости в списке тех, кому дают внешнего родителя.
    pub fn slot(&self, bone: usize) -> Option<usize> {
        self.parentable.binary_search(&bone).ok()
    }

    /// Предлагает ли MMD привязать что-нибудь к этой кости: скрытых и служебных в его списке нет.
    pub fn is_target(&self, bone: usize) -> bool {
        matches!(self.kinds[bone], 0..=6 | 8)
    }

    /// Кость, которую MMD двигает рукояткой: IK или видимая подвижная, но не звено IK и не с заданной осью.
    pub fn is_movable(&self, bone: usize) -> bool {
        self.slot(bone).is_some() && (self.bone_flag(bone, BoneFlags::IK) || !self.bone_flag(bone, BoneFlags::FIXED_AXIS))
    }

    /// Модель из файла PMD: только такие MMD даёт дорабатывать.
    pub fn is_pmd(&self) -> bool {
        self.pmd_kinds.is_some()
    }

    /// Файл X: MMD освещает его не так, как модели.
    pub fn is_accessory(&self) -> bool {
        is_x(&self.path)
    }

    pub fn new(path: PathBuf, pmx: Pmx) -> Arc<Self> {
        Self::with(path, pmx, None, None, Vec::new())
    }

    fn with(path: PathBuf, pmx: Pmx, base: Option<String>, pmd_kinds: Option<Vec<u8>>, screens: Vec<usize>) -> Arc<Self> {
        // Имена, совпавшие после обрезки до 15 байт, достаются первой кости, как в MMD.
        let index = |names: Vec<&str>| {
            let mut map = HashMap::new();
            for (i, name) in names.iter().enumerate() {
                map.entry(motion_name(name)).or_insert(i);
            }
            // В движениях не из MMD длинное имя бывает обрезано и по целым знакам.
            for (i, name) in names.iter().enumerate() {
                map.entry(FixedText::<15>::new(name).text()).or_insert(i);
            }
            map
        };
        let bones = index(pmx.bones.iter().map(|b| b.name.as_str()).collect());
        let morphs = index(pmx.morphs.iter().map(|m| m.name.as_str()).collect());
        let with = |flag| pmx.bones.iter().enumerate().filter(move |(_, b)| b.flags.contains(flag)).map(|(i, _)| i).collect::<Vec<_>>();
        let panel = |wanted| {
            pmx.morphs
                .iter()
                .enumerate()
                .filter(move |(_, m)| {
                    wanted
                        == match m.panel {
                            MorphPanel::Eyebrow => Some(Panel::Brow),
                            MorphPanel::Eye => Some(Panel::Eye),
                            MorphPanel::Mouth => Some(Panel::Mouth),
                            MorphPanel::Other => Some(Panel::Other),
                            _ => None,
                        }
                })
                .map(|(i, _)| i)
                .collect::<Vec<_>>()
        };
        let groups = Self::rows(&pmx);
        let mut physical = vec![false; pmx.bones.len()];
        for body in pmx.rigid_bodies.iter().filter(|b| b.mode != BodyMode::Static) {
            if let Some(slot) = usize::try_from(body.bone).ok().and_then(|b| physical.get_mut(b)) {
                *slot = true;
            }
        }
        Arc::new(Self {
            rig: if pmd_kinds.is_some() { Rig::of_pmd(&pmx) } else { Rig::new(&pmx) },
            ik: with(BoneFlags::IK),
            parentable: parentable(&pmx),
            panels: Panel::ALL.map(|p| panel(Some(p))),
            bones,
            morphs,
            groups,
            base,
            kinds: pmd_kinds.clone().filter(|k| k.len() == pmx.bones.len()).unwrap_or_else(|| kinds(&pmx)),
            pmd_kinds,
            physical,
            screens,
            path,
            pmx,
            sealed: false,
        })
    }

    fn rows(pmx: &Pmx) -> Vec<RowGroup> {
        let mut groups = Vec::new();
        for (number, frame) in pmx.display_frames.iter().enumerate() {
            // Первая рамка — корень: он показан отдельной строкой.
            if number == 0 && frame.special {
                continue;
            }
            let mut group = RowGroup {
                facial: number == 1 && frame.special,
                name: frame.name.clone(),
                name_en: frame.name_en.clone(),
                bones: Vec::new(),
                morphs: Vec::new(),
            };
            for item in &frame.items {
                match *item {
                    FrameItem::Bone(b) if (b as usize) < pmx.bones.len() => group.bones.push(b as usize),
                    FrameItem::Morph(m) if (m as usize) < pmx.morphs.len() => group.morphs.push(m as usize),
                    _ => {}
                }
            }
            groups.push(group);
        }
        // Модели с повторами в рамках: MMD собирает все морфы в строке лица, а кость показывает
        // один раз — в последней из рамок; кость корня остаётся только в своей строке.
        if let Some(face) = groups.iter().position(|g: &RowGroup| g.facial) {
            let morphs: Vec<usize> = groups.iter_mut().flat_map(|g| std::mem::take(&mut g.morphs)).collect();
            // Без морфов строки лица в MMD нет.
            if morphs.is_empty() && groups[face].bones.is_empty() {
                groups.remove(face);
            } else {
                groups[face].morphs = morphs;
            }
        }
        let root = pmx
            .display_frames
            .first()
            .filter(|f| f.special)
            .and_then(|f| f.items.iter().find_map(|i| if let FrameItem::Bone(b) = *i { usize::try_from(b).ok() } else { None }));
        let mut seen = vec![false; pmx.bones.len()];
        if let Some(root) = root.filter(|b| *b < seen.len()) {
            seen[root] = true;
        }
        for group in groups.iter_mut().rev() {
            group.bones.retain(|b| !std::mem::replace(&mut seen[*b], true));
        }
        groups
    }

    pub fn bone(&self, name: &str) -> Option<usize> {
        self.bones.get(&motion_name(name)).copied()
    }

    pub fn morph(&self, name: &str) -> Option<usize> {
        self.morphs.get(&motion_name(name)).copied()
    }

    /// Папка модели: от неё считаются пути текстур.
    pub fn folder(&self) -> &Path {
        self.path.parent().unwrap_or(Path::new("."))
    }

    /// Кости, которые MMD предлагает камере и аксессуару: скрытых среди них нет.
    pub fn listed(&self) -> Vec<usize> {
        (0..self.pmx.bones.len())
            .filter(|b| self.bone_flag(*b, BoneFlags::VISIBLE) || self.pmd_kinds.as_ref().and_then(|k| k.get(*b)) == Some(&kind::IK_TARGET))
            .collect()
    }

    /// Пишет ли MMD в ключи этой кости место из файла или из скопированного: у вращаемых, подвижных и IK.
    pub fn takes_place(&self, bone: usize) -> bool {
        matches!(self.kinds.get(bone), Some(&(0 | kind::ROTATE_MOVE | kind::IK)))
    }

    /// Конец IK или скрытая кость: «удалить лишние ключи» MMD обходит их стороной.
    pub fn is_passed_over(&self, bone: usize) -> bool {
        matches!(self.kinds.get(bone), Some(&(kind::IK_TARGET | kind::HIDDEN)))
    }

    /// Кость, которую выделяет на модели окно английских имён: конец IK, скрытую и ведомую чужим поворотом MMD не трогает.
    pub fn is_shown_by_name(&self, bone: usize) -> bool {
        !matches!(self.kinds.get(bone), Some(&(kind::IK_TARGET | kind::HIDDEN | kind::INHERIT_RATIO)))
    }

    /// Конец цепочки IK: у MMD это особый вид кости, и в `.pmx` он задаётся самим IK.
    pub fn is_ik_end(&self, bone: usize) -> bool {
        self.kinds.get(bone) == Some(&kind::IK_TARGET)
    }

    /// Скрытая кость, которой не водит IK: её ключи MMD хранит, но не исполняет.
    pub fn is_hidden(&self, bone: usize) -> bool {
        self.kinds.get(bone) == Some(&kind::HIDDEN)
    }

    /// Поворот, каким он достаётся кости: вокруг заданной оси, если она есть, на прежний угол.
    pub fn fitted(&self, bone: usize, rotation: Quat) -> Quat {
        let kind = self.kinds.get(bone);
        if kind != Some(&kind::TWIST) && !(kind == Some(&IK_LINK) && self.bone_flag(bone, BoneFlags::FIXED_AXIS)) {
            return rotation;
        }
        let axis = Vec3::from(self.pmx.bones[bone].fixed_axis).normalize_or_zero();
        let w = rotation.w.clamp(-1.0, 1.0);
        let side = if rotation.xyz().dot(axis) < 0.0 { -1.0 } else { 1.0 };
        let own = axis * (1.0 - w * w).sqrt() * side;
        let turn = Quat::from_xyzw(own.x, own.y, own.z, w);
        if turn.length_squared() > 1e-12 { turn.normalize() } else { Quat::IDENTITY }
    }

    pub fn bone_flag(&self, bone: usize, flag: BoneFlags) -> bool {
        self.pmx.bones.get(bone).is_some_and(|b| b.flags.contains(flag))
    }
}
