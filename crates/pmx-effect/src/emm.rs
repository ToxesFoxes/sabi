//! `.emm` — какие эффекты назначены объектам сцены. Файл лежит рядом с проектом
//! `.pmm` и называется так же; пишет его окно назначения эффектов MME.

use std::collections::BTreeMap;
use std::path::PathBuf;

use mmd_format::text::{decode_sjis, encode_sjis_text};

/// Что назначено объекту или его материалу.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Entry {
    /// `Some(None)` — явно без эффекта, `None` — не сказано.
    pub effect: Option<Option<PathBuf>>,
    pub shown: Option<bool>,
}

/// Назначения одного кадра: ключ — объект и, если речь о части, номер материала.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Table<K: Ord> {
    pub default: Option<PathBuf>,
    pub rows: BTreeMap<(K, Option<usize>), Entry>,
}

impl<K: Ord> Default for Table<K> {
    fn default() -> Self {
        Self { default: None, rows: BTreeMap::new() }
    }
}

impl<K: Ord + Clone> Table<K> {
    pub fn row(&self, object: &K, part: Option<usize>) -> Option<&Entry> {
        self.rows.get(&(object.clone(), part))
    }

    pub fn row_mut(&mut self, object: &K, part: Option<usize>) -> &mut Entry {
        self.rows.entry((object.clone(), part)).or_default()
    }

    /// Та же таблица с другими именами объектов. Объекты без имени пропадают.
    pub fn rename<N: Ord>(&self, name: impl Fn(&K) -> Option<N>) -> Table<N> {
        let rows = self.rows.iter().filter_map(|((k, part), entry)| Some(((name(k)?, *part), entry.clone()))).collect();
        Table { default: self.default.clone(), rows }
    }
}

/// Сторонний кадр эффекта.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EmmAside {
    /// Имя цели в тексте эффекта.
    pub target: String,
    /// Объект, чей эффект просит этот кадр.
    pub owner: String,
    pub table: Table<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Emm {
    /// Имена вида `Pmd4` и `Acs1` и пути файлов от папки MMD.
    pub objects: Vec<(String, PathBuf)>,
    pub main: Table<String>,
    pub asides: Vec<EmmAside>,
}

fn path(value: &str) -> Option<PathBuf> {
    // Не по частям: из «C:» и «Temp» вышел бы путь «C:Temp».
    let own = || PathBuf::from(value.replace(['\\', '/'], std::path::MAIN_SEPARATOR_STR));
    (!value.is_empty() && !value.eq_ignore_ascii_case("none")).then(own)
}

/// `Pmd4[2].show` — объект, материал и о видимости ли речь.
fn split(key: &str) -> Option<(String, Option<usize>, bool)> {
    let (key, show) = key.strip_suffix(".show").map_or((key, false), |k| (k, true));
    let (name, part) = match key.split_once('[') {
        Some((name, rest)) => (name, Some(rest.strip_suffix(']')?.trim().parse().ok()?)),
        None => (key, None),
    };
    let digits = name.strip_prefix("Pmd").or_else(|| name.strip_prefix("Acs"))?;
    (!digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())).then(|| (name.to_owned(), part, show))
}

/// Последняя версия файлов `.emm` и `.emd`, которую знает MME 0.37.
const VERSION: i32 = 3;

/// Знает ли MME такую версию `.emm` или `.emd`. Файл без версии он читает.
pub fn is_known_version(bytes: &[u8]) -> bool {
    let text = std::str::from_utf8(bytes).map_or_else(|_| decode_sjis(bytes), str::to_owned);
    let mut section = "";
    for line in text.trim_start_matches('\u{feff}').lines().map(str::trim) {
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            section = name;
        } else if section == "Info"
            && let Some((key, value)) = line.split_once('=')
            && key.trim() == "Version"
        {
            return value.trim().parse().is_ok_and(|v: i32| (1..=VERSION).contains(&v));
        }
    }
    true
}

/// Почему MME не взял бы файл назначений.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Flaw {
    /// Номер строки, которую он не понимает, и она сама.
    Line(usize, String),
    NoSection(&'static str),
    /// Раздел и ключ, которого в нём нет.
    NoKey(String, &'static str),
    /// Раздел и объект, которого нет в `[Object]`.
    NoObject(String, String),
}

/// Имя цели с номером кадра: `Имя` или `Имя(2)`.
fn is_target(name: &str) -> bool {
    let number = name.strip_suffix(')').and_then(|n| n.rsplit_once('(')).filter(|(_, n)| is_number(n));
    let word = number.map_or(name, |(word, _)| word);
    !word.is_empty() && word.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

fn is_number(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit())
}

/// Объект из записи `Pmd4` или `Pmd4[2]`.
fn object_of(text: &str) -> Option<&str> {
    let (name, part) = text.split_once('[').map_or((text, None), |(name, rest)| (name, Some(rest)));
    let whole = part.is_none_or(|p| p.strip_suffix(']').is_some_and(is_number));
    let digits = name.strip_prefix("Pmd").or_else(|| name.strip_prefix("Acs"))?;
    (whole && is_number(digits)).then_some(name)
}

/// Чей это кадр: `Pmd4`, `Pmd4[2]` и, если кадр принёс другой кадр, `Pmd4@Имя(2)`.
fn owner_of(text: &str) -> Option<&str> {
    let (object, target) = text.split_once('@').map_or((text, None), |(object, target)| (object, Some(target)));
    object_of(object).filter(|_| target.is_none_or(is_target))
}

/// Раздел файла: имя и ключи со значениями.
type Section<'a> = (&'a str, BTreeMap<&'a str, &'a str>);

/// Понимает ли MME такую строку в этом разделе.
fn is_known_line(section: &str, key: &str, value: &str) -> bool {
    match section {
        "Info" => key == "Version",
        "Object" => object_of(key) == Some(key),
        "Effect" if key == "Default" => true,
        "Effect" => is_row(key, value),
        _ => key == "Owner" && owner_of(value).is_some() || is_row(key, value),
    }
}

fn is_row(key: &str, value: &str) -> bool {
    match key.strip_suffix(".show") {
        Some(key) => object_of(key).is_some() && matches!(value, "true" | "false"),
        None => object_of(key).is_some(),
    }
}

/// Взял бы этот файл MME: одна ошибка — и он не берёт из него ничего.
pub fn check_emm(bytes: &[u8]) -> Result<(), Flaw> {
    let text = std::str::from_utf8(bytes).map_or_else(|_| decode_sjis(bytes), str::to_owned);
    let mut sections: Vec<Section> = Vec::new();
    for (i, whole) in text.trim_start_matches('\u{feff}').lines().enumerate() {
        let line = whole.split([';', '#']).next().unwrap_or_default().trim();
        if line.is_empty() {
            continue;
        }
        let wrong = || Flaw::Line(i + 1, whole.trim_end().to_owned());
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            let known = matches!(name, "Info" | "Object" | "Effect") || name.strip_prefix("Effect@").is_some_and(is_target);
            if !known {
                return Err(wrong());
            }
            sections.push((name, BTreeMap::new()));
            continue;
        }
        let (key, value) = line.split_once('=').map(|(k, v)| (k.trim_end(), v.trim_start())).ok_or_else(wrong)?;
        let (section, keys) = sections.last_mut().ok_or_else(wrong)?;
        if !is_known_line(section, key, value) || keys.insert(key, value).is_some() {
            return Err(wrong());
        }
    }
    let find = |name: &'static str| sections.iter().find(|s| s.0 == name).map(|s| &s.1).ok_or(Flaw::NoSection(name));
    if !find("Info")?.contains_key("Version") {
        return Err(Flaw::NoKey("Info".into(), "Version"));
    }
    let objects = find("Object")?;
    find("Effect")?;
    for (section, keys) in sections.iter().filter(|s| s.0.starts_with("Effect")) {
        let first = if *section == "Effect" { "Default" } else { "Owner" };
        let value = keys.get(first).filter(|v| !v.is_empty()).ok_or_else(|| Flaw::NoKey((*section).into(), first))?;
        let owner = owner_of(value).filter(|_| first == "Owner");
        let named = keys.keys().filter(|k| **k != first).filter_map(|k| object_of(k.strip_suffix(".show").unwrap_or(k)));
        if let Some(name) = owner.into_iter().chain(named).find(|name| !objects.contains_key(name)) {
            return Err(Flaw::NoObject((*section).into(), name.to_owned()));
        }
    }
    Ok(())
}

/// Прочитать назначения. Незнакомые строки пропускаются.
pub fn read_emm(bytes: &[u8]) -> Emm {
    let text = std::str::from_utf8(bytes).map_or_else(|_| decode_sjis(bytes), str::to_owned);
    let mut emm = Emm::default();
    let mut section = String::new();
    for line in text.trim_start_matches('\u{feff}').lines().map(str::trim) {
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            section = name.to_owned();
            if let Some(target) = name.strip_prefix("Effect@") {
                // Второй кадр с тем же именем записан как `Имя(1)`.
                let target = target.rsplit_once('(').filter(|(_, n)| n.ends_with(')')).map_or(target, |(name, _)| name);
                emm.asides.push(EmmAside { target: target.to_owned(), ..EmmAside::default() });
            }
            continue;
        }
        let Some((key, value)) = line.split_once('=').map(|(k, v)| (k.trim(), v.trim())) else { continue };
        if section == "Object" {
            emm.objects.extend(path(value).map(|p| (key.to_owned(), p)));
            continue;
        }
        let table = if section == "Effect" {
            &mut emm.main
        } else if section.starts_with("Effect@")
            && let Some(aside) = emm.asides.last_mut()
        {
            if key == "Owner" {
                aside.owner = value.to_owned();
                continue;
            }
            &mut aside.table
        } else {
            continue;
        };
        if key == "Default" {
            table.default = path(value);
        } else if let Some((object, part, show)) = split(key) {
            let row = table.row_mut(&object, part);
            if show {
                row.shown = Some(!value.eq_ignore_ascii_case("false"));
            } else {
                row.effect = Some(path(value));
            }
        }
    }
    emm
}

pub fn write_emm(emm: &Emm) -> Vec<u8> {
    let show = |p: &Option<PathBuf>| p.as_ref().map_or_else(|| "none".to_owned(), |p| p.to_string_lossy().replace('/', "\\"));
    let table = |text: &mut String, table: &Table<String>| {
        // Объекты идут в том же порядке, что и в списке, материалы — следом за своим объектом.
        for (object, _) in &emm.objects {
            for ((_, part), entry) in table.rows.range((object.clone(), None)..).take_while(|((name, _), _)| name == object) {
                let key = part.map_or_else(|| object.clone(), |n| format!("{object}[{n}]"));
                if let Some(effect) = &entry.effect {
                    *text += &format!("{key} = {}\r\n", show(effect));
                }
                if let Some(shown) = entry.shown {
                    *text += &format!("{key}.show = {shown}\r\n");
                }
            }
        }
    };
    let mut text = format!("[Info]\r\nVersion = {VERSION}\r\n\r\n[Object]\r\n");
    for (name, path) in &emm.objects {
        text += &format!("{name} = {}\r\n", show(&Some(path.clone())));
    }
    // Строку `Default` MME знает только здесь: в сторонних кадрах он из-за неё отвергает весь файл.
    text += &format!("\r\n[Effect]\r\nDefault = {}\r\n", show(&emm.main.default));
    table(&mut text, &emm.main);
    for (i, aside) in emm.asides.iter().enumerate() {
        let same = emm.asides[..i].iter().filter(|a| a.target == aside.target).count();
        let number = if same > 0 { format!("({same})") } else { String::new() };
        text += &format!("\r\n[Effect@{}{number}]\r\nOwner = {}\r\n", aside.target, aside.owner);
        table(&mut text, &aside.table);
    }
    // MME читает файл в Shift-JIS; имя, которого там нет, сохранится только в UTF-8.
    encode_sjis_text(&text).unwrap_or_else(|| text.into_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_of_a_later_program_are_known_by_their_version() {
        for (text, known) in [("1", true), ("3", true), ("4", false), ("0", false), ("новая", false)] {
            assert_eq!(is_known_version(format!("[Info]\r\nVersion = {text}\r\n").as_bytes()), known, "{text}");
        }
        assert!(is_known_version(b"[Object]\r\nVersion = 9\r\n"));
    }

    #[test]
    fn a_broken_file_is_refused_with_the_reason() {
        let source = "; заметка\r\n[Info]\r\nVersion = 3\r\n[Object]\r\nPmd1 = a.pmd # ещё\r\nAcs2 = b.x\r\n[Effect]\r\nDefault = none\r\n\
            Pmd1[3].show = false\r\n[Effect@Map(1)]\r\nOwner = Acs2\r\nPmd1 = c.fx\r\n";
        let check = |from: &str, to: &str| {
            assert!(source.contains(from), "{from}");
            check_emm(source.replace(from, to).as_bytes())
        };
        assert_eq!(check("Pmd1 = c", "Pmd1 = c"), Ok(()));
        let line = |n: usize, text: &str| Err(Flaw::Line(n, text.to_owned()));
        assert_eq!(check("; заметка", "мусор"), line(1, "мусор"));
        assert_eq!(check("; заметка", "Version = 3"), line(1, "Version = 3"), "раздела ещё нет");
        assert_eq!(check("[Effect@Map(1)]", "[Effects]"), line(10, "[Effects]"));
        assert_eq!(check("Acs2 = b.x", "Pmd1 = b.x"), line(6, "Pmd1 = b.x"), "ключ повторился");
        assert_eq!(check("show = false", "show = no"), line(9, "Pmd1[3].show = no"));
        assert_eq!(check("Owner", "Default = none\r\nOwner"), line(11, "Default = none"), "он бывает только в [Effect]");
        assert_eq!(check("[Info]\r\nVersion = 3\r\n", ""), Err(Flaw::NoSection("Info")));
        assert_eq!(check("Version = 3\r\n", ""), Err(Flaw::NoKey("Info".into(), "Version")));
        assert_eq!(check("Default = none\r\n", ""), Err(Flaw::NoKey("Effect".into(), "Default")));
        assert_eq!(check("Owner = Acs2\r\n", ""), Err(Flaw::NoKey("Effect@Map(1)".into(), "Owner")));
        assert_eq!(check("Pmd1 = c", "Pmd7 = c"), Err(Flaw::NoObject("Effect@Map(1)".into(), "Pmd7".into())));
        // То, что пишем мы сами, годится всегда.
        let emm = read_emm(source.as_bytes());
        assert_eq!(check_emm(&write_emm(&emm)), Ok(()));
    }

    #[test]
    fn assignments_of_a_scene_survive_writing() {
        let source = "[Info]\r\nVersion = 3\r\n\r\n[Object]\r\nPmd4 = UserFile\\Model\\ミク.pmd\r\nAcs10 = UserFile\\a.x\r\n\r\n\
            [Effect]\r\nDefault = none\r\nPmd4 = none\r\nPmd4.show = false\r\nPmd4[2] = fx\\目.fx\r\nAcs10 = a.fx\r\n\r\n\
            [Effect@AL(x)Rt]\r\nOwner = Acs10\r\nPmd4 = al.fxsub\r\n\r\n\
            [Effect@AL(x)Rt(1)]\r\nOwner = Pmd4\r\nAcs10.show = true\r\n";
        let emm = read_emm(&encode_sjis_text(source).unwrap());
        assert_eq!(emm.objects.len(), 2);
        assert_eq!(emm.main.row(&"Pmd4".into(), Some(2)).unwrap().effect, Some(Some("fx/目.fx".into())));
        assert_eq!(emm.main.row(&"Pmd4".into(), None), Some(&Entry { effect: Some(None), shown: Some(false) }));
        assert_eq!((emm.asides[1].target.as_str(), emm.asides[1].owner.as_str()), ("AL(x)Rt", "Pmd4"));
        assert_eq!(decode_sjis(&write_emm(&emm)), source);
        // Полный путь остаётся полным.
        let whole = read_emm(b"[Effect]\r\nPmd1 = C:\\fx\\a.fx\r\n");
        let own = whole.main.row(&"Pmd1".into(), None).unwrap().effect.clone().flatten().unwrap();
        assert_eq!(own.to_string_lossy(), ["C:", "fx", "a.fx"].join(std::path::MAIN_SEPARATOR_STR));
        assert_eq!(read_emm("[Effect]\nмусор\nPmd = a.fx\nObj1=b\nPmd1[x]=c".as_bytes()), Emm::default());
    }
}
