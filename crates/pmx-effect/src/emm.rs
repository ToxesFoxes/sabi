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
