//! Правка имён разом по целому списку: выгрузить, задать построчно, заменить
//! часть имени, сделать уникальными, перевести по словарю.

use std::collections::{HashMap, HashSet};

use mmd_format::pmx::Pmx;

use crate::ops::List;

/// Какое из двух имён объекта правят.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Language {
    Japanese,
    English,
}

/// Имена всех объектов списка по порядку. У текстур имён нет — список пуст.
fn slots(pmx: &mut Pmx, list: List, language: Language) -> Vec<&mut String> {
    macro_rules! pick {
        ($items:expr) => {
            $items.iter_mut().map(|item| if language == Language::English { &mut item.name_en } else { &mut item.name }).collect()
        };
    }
    match list {
        List::Textures => Vec::new(),
        List::Materials => pick!(pmx.materials),
        List::Bones => pick!(pmx.bones),
        List::Morphs => pick!(pmx.morphs),
        List::Frames => pick!(pmx.display_frames),
        List::Bodies => pick!(pmx.rigid_bodies),
        List::Joints => pick!(pmx.joints),
        List::SoftBodies => pick!(pmx.soft_bodies),
    }
}

/// Имена всех объектов списка по порядку.
pub fn names(pmx: &Pmx, list: List, language: Language) -> Vec<String> {
    // Чтение не меняет модель; копия нужна только затем, чтобы обойтись одной функцией доступа.
    let english = language == Language::English;
    macro_rules! pick {
        ($items:expr) => {
            $items.iter().map(|item| if english { item.name_en.clone() } else { item.name.clone() }).collect()
        };
    }
    match list {
        List::Textures => Vec::new(),
        List::Materials => pick!(pmx.materials),
        List::Bones => pick!(pmx.bones),
        List::Morphs => pick!(pmx.morphs),
        List::Frames => pick!(pmx.display_frames),
        List::Bodies => pick!(pmx.rigid_bodies),
        List::Joints => pick!(pmx.joints),
        List::SoftBodies => pick!(pmx.soft_bodies),
    }
}

/// Задать имена по порядку. Имён должно быть ровно столько, сколько объектов:
/// иначе они разъехались бы, и ничего не меняется (`Err` с нужным числом).
/// Возвращает число изменённых имён.
pub fn set_names(pmx: &mut Pmx, list: List, language: Language, new: &[String]) -> Result<usize, usize> {
    let slots = slots(pmx, list, language);
    if slots.len() != new.len() {
        return Err(slots.len());
    }
    let mut changed = 0;
    for (slot, name) in slots.into_iter().zip(new) {
        if slot != name {
            slot.clone_from(name);
            changed += 1;
        }
    }
    Ok(changed)
}

/// Заменить во всех именах списка `from` на `to`. Возвращает число изменённых имён.
pub fn replace(pmx: &mut Pmx, list: List, language: Language, from: &str, to: &str) -> usize {
    if from.is_empty() {
        return 0;
    }
    let mut changed = 0;
    for slot in slots(pmx, list, language) {
        if slot.contains(from) {
            *slot = slot.replace(from, to);
            changed += 1;
        }
    }
    changed
}

/// Сколько имён списка содержит `from`.
pub fn count_matches(pmx: &Pmx, list: List, language: Language, from: &str) -> usize {
    if from.is_empty() {
        return 0;
    }
    names(pmx, list, language).iter().filter(|name| name.contains(from)).count()
}

/// Сделать имена списка уникальными: повторам дописывается «_2», «_3» и так
/// далее. Пустые имена не трогаются. MMD находит кости и морфы по имени, и с
/// одинаковыми именами движение достаётся только первому. Возвращает число
/// переименованных объектов.
pub fn make_unique(pmx: &mut Pmx, list: List, language: Language) -> usize {
    let mut taken: HashSet<String> = names(pmx, list, language).into_iter().collect();
    let mut seen = HashSet::new();
    let mut changed = 0;
    for slot in slots(pmx, list, language) {
        if slot.is_empty() || seen.insert(slot.clone()) {
            continue;
        }
        let renamed = (2..).map(|n| format!("{slot}_{n}")).find(|candidate| !taken.contains(candidate)).unwrap_or_default();
        taken.insert(renamed.clone());
        seen.insert(renamed.clone());
        *slot = renamed;
        changed += 1;
    }
    changed
}

/// Убрать пробелы в начале и в конце имён. Возвращает число изменённых имён.
pub fn trim(pmx: &mut Pmx, list: List, language: Language) -> usize {
    let mut changed = 0;
    for slot in slots(pmx, list, language) {
        let trimmed = slot.trim();
        if trimmed.len() != slot.len() {
            *slot = trimmed.to_owned();
            changed += 1;
        }
    }
    changed
}

// ───────────────────────────── словарь ─────────────────────────────

/// Английские имена стандартных костей MMD. Имена левой и правой стороны
/// получаются из общего имени: «左腕» → «arm_L».
const STANDARD_BONES: &[(&str, &str)] = &[
    ("全ての親", "master"),
    ("センター", "center"),
    ("グルーブ", "groove"),
    ("腰", "waist"),
    ("上半身", "upper body"),
    ("上半身2", "upper body2"),
    ("上半身3", "upper body3"),
    ("下半身", "lower body"),
    ("首", "neck"),
    ("頭", "head"),
    ("両目", "eyes"),
    ("目", "eye"),
    ("肩", "shoulder"),
    ("肩P", "shoulderP"),
    ("肩C", "shoulderC"),
    ("腕", "arm"),
    ("腕捩", "arm twist"),
    ("ひじ", "elbow"),
    ("手捩", "wrist twist"),
    ("手首", "wrist"),
    ("親指0", "thumb0"),
    ("親指1", "thumb1"),
    ("親指2", "thumb2"),
    ("人指1", "fore1"),
    ("人指2", "fore2"),
    ("人指3", "fore3"),
    ("中指1", "middle1"),
    ("中指2", "middle2"),
    ("中指3", "middle3"),
    ("薬指1", "third1"),
    ("薬指2", "third2"),
    ("薬指3", "third3"),
    ("小指1", "little1"),
    ("小指2", "little2"),
    ("小指3", "little3"),
    ("足", "leg"),
    ("ひざ", "knee"),
    ("足首", "ankle"),
    ("つま先", "toe"),
    ("足IK親", "leg IK parent"),
    ("足IK", "leg IK"),
    ("つま先IK", "toe IK"),
    ("足D", "legD"),
    ("ひざD", "kneeD"),
    ("足首D", "ankleD"),
    ("足先EX", "toe EX"),
    ("腰キャンセル", "waist cancel"),
    ("ダミー", "dummy"),
];

/// Привести имя к виду для поиска в словаре: полноширинные цифры и латиница
/// заменяются обычными, пробелы по краям убираются.
fn plain(name: &str) -> String {
    name.trim()
        .chars()
        .map(|c| match c {
            '０'..='９' | 'Ａ'..='Ｚ' | 'ａ'..='ｚ' => char::from_u32(c as u32 - 0xFEE0).unwrap_or(c),
            other => other,
        })
        .collect()
}

/// Словарь переводов имён.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Dictionary {
    entries: HashMap<String, String>,
}

impl Dictionary {
    /// Встроенный словарь стандартных костей MMD.
    pub fn standard() -> Self {
        Self { entries: STANDARD_BONES.iter().map(|(from, to)| (plain(from), (*to).to_owned())).collect() }
    }

    /// Разобрать словарь из текста: по строке на имя, «японское, английское».
    /// В таком виде хранит свой словарь и PMX Editor (`_data/EnTable.txt`).
    /// Строки без запятой и с пустой половиной пропускаются.
    pub fn parse(text: &str) -> Self {
        let entries = text
            .trim_start_matches('\u{feff}')
            .lines()
            .filter_map(|line| {
                let (from, to) = line.split_once(',')?;
                let (from, to) = (plain(from), to.trim());
                (!from.is_empty() && !to.is_empty()).then(|| (from, to.to_owned()))
            })
            .collect();
        Self { entries }
    }

    /// Дополнить словарь другим; при совпадении побеждает `other`.
    pub fn extend(&mut self, other: Dictionary) {
        self.entries.extend(other.entries);
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Перевод имени. Имя, которого в словаре нет, но которое начинается с
    /// «左» или «右», переводится по общей части: «左腕» → «arm_L».
    pub fn translate(&self, name: &str) -> Option<String> {
        let name = plain(name);
        if let Some(found) = self.entries.get(&name) {
            return Some(found.clone());
        }
        for (side, suffix) in [('左', "_L"), ('右', "_R")] {
            if let Some(found) = name.strip_prefix(side).and_then(|rest| self.entries.get(rest)) {
                return Some(format!("{found}{suffix}"));
            }
        }
        None
    }
}

/// Словарь окна «Коррекция имён» старого редактора: имя ищется точно, без приставок и замены широких знаков.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ExactTable(HashMap<String, String>);

impl ExactTable {
    /// Те же пары, что в словаре, который шёл с PMX Editor.
    pub fn standard() -> Self {
        Self::parse(include_str!("names/standard.txt"))
    }

    /// Разобрать текст вида `_data/EnTable.txt`. Годятся строки ровно с одной запятой и без «;» в начале;
    /// у повторов действует первая.
    pub fn parse(text: &str) -> Self {
        let mut table = HashMap::new();
        for line in text.trim_start_matches('\u{feff}').lines().filter(|line| !line.starts_with(';')) {
            if let [from, to] = line.split(',').collect::<Vec<_>>()[..] {
                table.entry(from.trim().to_owned()).or_insert_with(|| to.trim().to_owned());
            }
        }
        Self(table)
    }

    pub fn get(&self, name: &str) -> Option<&str> {
        self.0.get(name).map(String::as_str)
    }
}

/// Задать английские имена по японским из словаря. Без `overwrite` заполняются
/// только пустые английские имена. Возвращает число заданных имён.
pub fn translate(pmx: &mut Pmx, list: List, dictionary: &Dictionary, overwrite: bool) -> usize {
    let japanese = names(pmx, list, Language::Japanese);
    let mut changed = 0;
    for (slot, source) in slots(pmx, list, Language::English).into_iter().zip(&japanese) {
        if !overwrite && !slot.is_empty() {
            continue;
        }
        if let Some(found) = dictionary.translate(source).filter(|found| found != slot) {
            *slot = found;
            changed += 1;
        }
    }
    changed
}

// ───────────────────────────── имена по связям ─────────────────────────────

/// Назвать тела по костям, к которым они привязаны. Тела без кости не трогаются.
pub fn bodies_from_bones(pmx: &mut Pmx, language: Language) -> usize {
    let bones = names(pmx, List::Bones, language);
    let mut changed = 0;
    for body in &mut pmx.rigid_bodies {
        let Some(name) = usize::try_from(body.bone).ok().and_then(|b| bones.get(b)).filter(|name| !name.is_empty()) else { continue };
        let slot = if language == Language::English { &mut body.name_en } else { &mut body.name };
        if slot != name {
            slot.clone_from(name);
            changed += 1;
        }
    }
    changed
}

/// Назвать соединения по их телам: по первому (`second == false`) или по второму.
pub fn joints_from_bodies(pmx: &mut Pmx, language: Language, second: bool) -> usize {
    let bodies = names(pmx, List::Bodies, language);
    let mut changed = 0;
    for joint in &mut pmx.joints {
        let body = if second { joint.body_b } else { joint.body_a };
        let Some(name) = usize::try_from(body).ok().and_then(|b| bodies.get(b)).filter(|name| !name.is_empty()) else { continue };
        let slot = if language == Language::English { &mut joint.name_en } else { &mut joint.name };
        if slot != name {
            slot.clone_from(name);
            changed += 1;
        }
    }
    changed
}

#[cfg(test)]
// Тестовые модели собираются по частям: так видно, что в каждой из них важно.
#[allow(clippy::field_reassign_with_default)]
mod tests {
    use mmd_format::pmx::{Bone, Joint, RigidBody};

    use super::*;

    #[test]
    fn the_table_of_the_old_editor_is_exact() {
        let table = ExactTable::standard();
        assert_eq!(table.0.len(), 192);
        let known = [("腕", "Arms"), ("左腕", "arm_L"), ("まばたき", "blink"), ("左親指１", "thumb1_L"), ("はぅ", "close><")];
        for (from, to) in known {
            assert_eq!(table.get(from), Some(to));
        }
        // Ни приставка, ни обычные цифры вместо широких не подбираются.
        for unknown in ["全ての親", "左肩P", "左親指1", " 腕"] {
            assert_eq!(table.get(unknown), None, "{unknown}");
        }
        let own = ExactTable::parse("\u{feff}а , b\r\n;в, c\r\nа, d\r\nг, e, f\r\nд,\r\nпусто\r\n");
        assert_eq!((own.0.len(), own.get("а"), own.get("д")), (2, Some("b"), Some("")));
    }

    fn model(bones: &[&str]) -> Pmx {
        let mut pmx = Pmx::default();
        pmx.bones = bones.iter().map(|name| Bone { name: (*name).into(), ..Bone::default() }).collect();
        pmx
    }

    fn bones(pmx: &Pmx, language: Language) -> Vec<String> {
        names(pmx, List::Bones, language)
    }

    #[test]
    fn names_are_read_set_in_order_and_replaced() {
        let mut pmx = model(&["左腕", "左ひじ", "頭"]);
        assert_eq!(bones(&pmx, Language::Japanese), ["左腕", "左ひじ", "頭"]);
        // Имён меньше, чем костей: ничего не меняется, а в ответе — сколько их нужно.
        assert_eq!(set_names(&mut pmx, List::Bones, Language::Japanese, &["а".into()]), Err(3));
        assert_eq!(bones(&pmx, Language::Japanese), ["左腕", "左ひじ", "頭"]);
        let new: Vec<String> = ["левая рука", "左ひじ", "голова"].map(String::from).to_vec();
        assert_eq!(set_names(&mut pmx, List::Bones, Language::English, &new), Ok(3));
        assert_eq!(pmx.bones[1].name_en, "左ひじ");
        assert_eq!(pmx.bones[1].name, "左ひじ", "японские имена при правке английских не тронуты");

        assert_eq!(count_matches(&pmx, List::Bones, Language::Japanese, "左"), 2);
        assert_eq!(replace(&mut pmx, List::Bones, Language::Japanese, "左", "右"), 2);
        assert_eq!(bones(&pmx, Language::Japanese), ["右腕", "右ひじ", "頭"]);
        assert_eq!(replace(&mut pmx, List::Bones, Language::Japanese, "", "x"), 0, "пустую строку не ищут");
        assert!(names(&pmx, List::Textures, Language::Japanese).is_empty());
    }

    #[test]
    fn repeated_names_get_numbers_and_stray_spaces_go() {
        let mut pmx = model(&["髪", "髪", "", "髪_2", "髪", "", " 頭 "]);
        assert_eq!(make_unique(&mut pmx, List::Bones, Language::Japanese), 2);
        assert_eq!(bones(&pmx, Language::Japanese), ["髪", "髪_3", "", "髪_2", "髪_4", "", " 頭 "], "занятое имя не выдаётся повторно");
        assert_eq!(make_unique(&mut pmx, List::Bones, Language::Japanese), 0);
        assert_eq!(trim(&mut pmx, List::Bones, Language::Japanese), 1);
        assert_eq!(pmx.bones[6].name, "頭");
    }

    #[test]
    fn english_names_come_from_the_dictionary() {
        let mut pmx = model(&["センター", "左腕", "右足ＩＫ", "上半身２", "しっぽ", "頭"]);
        pmx.bones[5].name_en = "HEAD".into();
        let mut dictionary = Dictionary::standard();
        assert_eq!(translate(&mut pmx, List::Bones, &dictionary, false), 4);
        // Полноширинные буквы и цифры в именах словарю не мешают.
        assert_eq!(bones(&pmx, Language::English), ["center", "arm_L", "leg IK_R", "upper body2", "", "HEAD"]);

        // Свой словарь дополняет встроенный; с заменой переписываются и заданные имена.
        let own = Dictionary::parse("\u{feff}しっぽ, tail\n頭 , Head\nбез запятой\n, пусто\n");
        assert_eq!(own.len(), 2);
        dictionary.extend(own);
        assert_eq!(translate(&mut pmx, List::Bones, &dictionary, true), 2);
        assert_eq!(bones(&pmx, Language::English)[4..], ["tail", "Head"]);
    }

    #[test]
    fn bodies_and_joints_are_named_after_what_they_hold() {
        let mut pmx = model(&["腕", "頭"]);
        pmx.rigid_bodies =
            vec![RigidBody { bone: 1, ..RigidBody::default() }, RigidBody { name: "своё".into(), bone: -1, ..RigidBody::default() }];
        pmx.joints = vec![Joint { body_a: 0, body_b: 1, ..Joint::default() }, Joint { body_a: 7, body_b: 0, ..Joint::default() }];
        assert_eq!(bodies_from_bones(&mut pmx, Language::Japanese), 1);
        assert_eq!(names(&pmx, List::Bodies, Language::Japanese), ["頭", "своё"]);
        assert_eq!(joints_from_bodies(&mut pmx, Language::Japanese, false), 1);
        assert_eq!(joints_from_bodies(&mut pmx, Language::Japanese, true), 2);
        assert_eq!(names(&pmx, List::Joints, Language::Japanese), ["своё", "頭"]);
    }
}
