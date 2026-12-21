//! Чистка рамок отображения.
//!
//! PMX Editor узнаёт системные рамки по имени. Переведённые сборки пишут
//! другое имя, следующая сборка не находит «свою» рамку и добавляет ещё одну
//! пару — так в моделях копятся лишние системные рамки. Отдельная беда —
//! тысячи повторных записей одной и той же кости и сотни пустых рамок.
//! Чистка приводит рамки к тому виду, которого ждёт MMD, ничего не теряя:
//! каждая кость и каждый морф, стоявшие хоть в какой-то рамке, остаются
//! ровно в одной.

use std::fmt;

use mmd_format::pmx::{DisplayFrame, FrameItem, Pmx};

pub const ROOT_NAME: &str = "Root";
pub const EXP_NAME: &str = "表情";

/// Что сделала чистка.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FrameCleanup {
    /// Убрано повторных записей костей и морфов.
    pub duplicates: usize,
    /// Убрано записей, ссылавшихся на несуществующие объекты.
    pub invalid: usize,
    /// Убрано лишних системных рамок (их содержимое перенесено).
    pub extra_system: usize,
    /// Системных рамок переименовано в стандартные имена или создано заново.
    pub system_fixed: usize,
}

impl FrameCleanup {
    pub fn is_noop(&self) -> bool {
        *self == Self::default()
    }
}

impl fmt::Display for FrameCleanup {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.is_noop() {
            return write!(f, "рамки в порядке, менять нечего");
        }
        let removed =
            [(self.duplicates, "повторных записей"), (self.invalid, "битых записей"), (self.extra_system, "лишних системных рамок")];
        let removed: Vec<String> = removed.iter().filter(|(n, _)| *n > 0).map(|(n, what)| format!("{what}: {n}")).collect();
        let mut sentences = Vec::new();
        if !removed.is_empty() {
            sentences.push(format!("убрано {}", removed.join(", ")));
        }
        if self.system_fixed > 0 {
            sentences.push(format!("системных рамок исправлено: {}", self.system_fixed));
        }
        write!(f, "{}", sentences.join("; "))
    }
}

fn is_morph_frame(frame: &DisplayFrame) -> bool {
    frame.name == EXP_NAME
        || frame.items.iter().any(|i| matches!(i, FrameItem::Morph(_)))
        || (frame.items.is_empty() && frame.name_en == "Exp")
}

/// Привести рамки отображения в порядок. Повторный вызов ничего не меняет.
pub fn clean(pmx: &mut Pmx) -> FrameCleanup {
    let mut report = FrameCleanup::default();
    let (bones, morphs) = (pmx.bones.len(), pmx.morphs.len());
    let frames = std::mem::take(&mut pmx.display_frames);

    // Какая из системных рамок настоящая: сначала по стандартному имени,
    // затем по содержимому.
    let pick = |want_morphs: bool, name: &str| {
        let candidates = || frames.iter().enumerate().filter(move |(_, f)| f.special && is_morph_frame(f) == want_morphs);
        candidates().find(|(_, f)| f.name == name).or_else(|| candidates().next()).map(|(i, _)| i)
    };
    let (root_index, exp_index) = (pick(false, ROOT_NAME), pick(true, EXP_NAME));

    let valid = |item: &FrameItem| match *item {
        FrameItem::Bone(i) => usize::try_from(i).is_ok_and(|i| i < bones),
        FrameItem::Morph(i) => usize::try_from(i).is_ok_and(|i| i < morphs),
    };

    let mut root: Vec<FrameItem> = Vec::new();
    let mut exp: Vec<FrameItem> = Vec::new();
    let mut extras: Vec<FrameItem> = Vec::new();
    let mut normal: Vec<DisplayFrame> = Vec::new();
    for (i, mut frame) in frames.into_iter().enumerate() {
        let before = frame.items.len();
        frame.items.retain(valid);
        report.invalid += before - frame.items.len();
        if Some(i) == root_index {
            // Не на своём месте или под чужим именем — тоже исправление.
            if frame.name != ROOT_NAME || i != 0 {
                report.system_fixed += 1;
            }
            root = frame.items;
        } else if Some(i) == exp_index {
            if frame.name != EXP_NAME || i != 1 {
                report.system_fixed += 1;
            }
            exp = frame.items;
        } else if frame.special {
            report.extra_system += 1;
            extras.extend(frame.items);
        } else {
            normal.push(frame);
        }
    }
    if root_index.is_none() {
        report.system_fixed += 1;
        if bones > 0 {
            root.push(FrameItem::Bone(0));
        }
    }
    if exp_index.is_none() {
        report.system_fixed += 1;
    }

    // Каждый объект остаётся там, где встретился первым. Порядок просмотра:
    // главная кость системной рамки Root, морфы рамки «表情», обычные рамки,
    // остаток Root и, наконец, содержимое лишних системных рамок — оно
    // добавляется, только если объекта больше нигде нет.
    let mut bone_seen = vec![false; bones];
    let mut morph_seen = vec![false; morphs];
    let mut duplicates = 0;
    let mut first_time = |item: &FrameItem| {
        let seen = match *item {
            FrameItem::Bone(i) => &mut bone_seen[i as usize],
            FrameItem::Morph(i) => &mut morph_seen[i as usize],
        };
        if *seen {
            duplicates += 1;
        }
        !std::mem::replace(seen, true)
    };

    let root_rest = if root.is_empty() { Vec::new() } else { root.split_off(1) };
    root.retain(&mut first_time);
    exp.retain(&mut first_time);
    for frame in &mut normal {
        frame.items.retain(&mut first_time);
    }
    for item in root_rest.into_iter().chain(extras) {
        if first_time(&item) {
            match item {
                FrameItem::Bone(_) => root.push(item),
                FrameItem::Morph(_) => exp.push(item),
            }
        }
    }
    report.duplicates = duplicates;

    let system =
        |name: &str, name_en: &str, items| DisplayFrame { name: name.to_owned(), name_en: name_en.to_owned(), special: true, items };
    pmx.display_frames = vec![system(ROOT_NAME, "Root", root), system(EXP_NAME, "Exp", exp)];
    pmx.display_frames.extend(normal);
    report
}

/// Удалить пустые обычные рамки. Системные остаются, даже если пусты.
/// Это отдельное действие, а не часть чистки: пустая рамка с именем может
/// быть заготовкой, которую человек собирался заполнить.
pub fn remove_empty(pmx: &mut Pmx) -> usize {
    let before = pmx.display_frames.len();
    pmx.display_frames.retain(|frame| frame.special || !frame.items.is_empty());
    before - pmx.display_frames.len()
}
