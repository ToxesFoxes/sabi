//! `.emd` — какие эффекты назначены модели. Файл лежит рядом с моделью и
//! называется так же; его пишет окно назначения эффектов MME.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use mmd_format::text::{decode_sjis, encode_sjis_text};

/// Назначения одной модели. Пути — как в файле, относительно его папки.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Emd {
    /// Эффект всей модели.
    pub whole: Option<Option<PathBuf>>,
    /// Эффекты отдельных материалов: номер и путь; `None` — без эффекта.
    pub parts: Vec<(usize, Option<PathBuf>)>,
    /// Видимость, о которой сказано прямо: всей модели (`None`) и материалов.
    pub shown: BTreeMap<Option<usize>, bool>,
}

/// Прочитать назначения. Незнакомые строки пропускаются.
pub fn read_emd(bytes: &[u8]) -> Emd {
    let text = std::str::from_utf8(bytes).map_or_else(|_| decode_sjis(bytes), str::to_owned);
    let mut emd = Emd::default();
    let mut section = String::new();
    for line in text.trim_start_matches('\u{feff}').lines().map(str::trim) {
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            section = name.to_lowercase();
            continue;
        }
        let Some((key, value)) = line.split_once('=').filter(|_| section == "effect") else { continue };
        let (key, value) = (key.trim(), value.trim());
        // Ключи вида `Obj.show` говорят о видимости, а не об эффекте.
        if let Some(name) = key.strip_suffix(".show") {
            if let (Some(part), Ok(shown)) = (part(name), value.to_lowercase().parse()) {
                emd.shown.insert(part, shown);
            }
            continue;
        }
        let path = (!value.is_empty() && !value.eq_ignore_ascii_case("none")).then(|| value.split(['\\', '/']).collect::<PathBuf>());
        match part(key) {
            Some(None) => emd.whole = Some(path),
            Some(Some(n)) => emd.parts.push((n, path)),
            None => {}
        }
    }
    emd
}

/// О чём ключ: `Obj` — вся модель, `Obj[2]` — материал. У незнакомого ключа ответа нет.
fn part(key: &str) -> Option<Option<usize>> {
    match key.split_once('[') {
        None => (!key.contains('.')).then_some(None),
        Some((_, rest)) => rest.trim_end_matches(']').trim().parse().ok().map(Some),
    }
}

pub fn write_emd(emd: &Emd) -> Vec<u8> {
    let show = |p: &Option<PathBuf>| p.as_deref().map_or_else(|| "none".to_owned(), |p: &Path| p.to_string_lossy().replace('/', "\\"));
    let mut text = format!("[Info]\r\nVersion = 3\r\n\r\n[Effect]\r\nObj = {}\r\n", emd.whole.as_ref().map_or_else(|| "none".into(), show));
    if let Some(shown) = emd.shown.get(&None) {
        text += &format!("Obj.show = {shown}\r\n");
    }
    // Материал за материалом: сначала эффект, потом видимость.
    let parts: BTreeMap<usize, _> = emd.parts.iter().map(|(n, path)| (*n, path)).collect();
    let all: BTreeSet<usize> = parts.keys().copied().chain(emd.shown.keys().copied().flatten()).collect();
    for n in all {
        if let Some(path) = parts.get(&n) {
            text += &format!("Obj[{n}] = {}\r\n", show(path));
        }
        if let Some(shown) = emd.shown.get(&Some(n)) {
            text += &format!("Obj[{n}].show = {shown}\r\n");
        }
    }
    // MME читает файл в Shift-JIS; имя, которого там нет, сохранится только в UTF-8.
    encode_sjis_text(&text).unwrap_or_else(|| text.into_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn assignments_survive_writing() {
        let emd = Emd {
            whole: Some(Some("эффекты/full.fx".into())),
            parts: vec![(2, None), (5, Some("目.fx".into()))],
            shown: BTreeMap::from([(None, true), (Some(1), false), (Some(5), true)]),
        };
        let bytes = write_emd(&emd);
        assert_eq!(read_emd(&bytes), emd);
        let order: Vec<String> = decode_sjis(&bytes).lines().filter_map(|l| Some(l.split_once(" = ")?.0.to_owned())).skip(1).collect();
        assert_eq!(order, ["Obj", "Obj.show", "Obj[1].show", "Obj[2]", "Obj[5]", "Obj[5].show"]);
        let odd = read_emd("[Info]\nVersion=3\n[Effect]\nObj=none\nObj.show=да\nObj[x].show=false\nмусор".as_bytes());
        assert_eq!(odd, Emd { whole: Some(None), ..Emd::default() });
        assert_eq!(read_emd(b"[Effect]\nObj[1]=none").whole, None, "обо всей модели не сказано");
    }
}
