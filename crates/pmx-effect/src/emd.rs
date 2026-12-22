//! `.emd` — какие эффекты назначены модели. Файл лежит рядом с моделью и
//! называется так же; его пишет окно назначения эффектов MME.

use std::path::{Path, PathBuf};

use mmd_format::text::{decode_sjis, encode_sjis_text};

/// Назначения одной модели. Пути — как в файле, относительно его папки.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Emd {
    /// Эффект всей модели.
    pub whole: Option<PathBuf>,
    /// Эффекты отдельных материалов: номер и путь; `None` — без эффекта.
    pub parts: Vec<(usize, Option<PathBuf>)>,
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
        if key.contains('.') {
            continue;
        }
        let path = (!value.is_empty() && !value.eq_ignore_ascii_case("none")).then(|| value.split(['\\', '/']).collect::<PathBuf>());
        match key.split_once('[') {
            None => emd.whole = path,
            Some((_, rest)) => {
                if let Ok(n) = rest.trim_end_matches(']').trim().parse() {
                    emd.parts.push((n, path));
                }
            }
        }
    }
    emd
}

pub fn write_emd(emd: &Emd) -> Vec<u8> {
    let show = |p: &Option<PathBuf>| p.as_deref().map_or_else(|| "none".to_owned(), |p: &Path| p.to_string_lossy().replace('/', "\\"));
    let mut text = format!("[Info]\r\nVersion = 3\r\n\r\n[Effect]\r\nObj = {}\r\n", show(&emd.whole));
    for (n, path) in &emd.parts {
        text += &format!("Obj[{n}] = {}\r\n", show(path));
    }
    // MME читает файл в Shift-JIS; имя, которого там нет, сохранится только в UTF-8.
    encode_sjis_text(&text).unwrap_or_else(|| text.into_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn assignments_survive_writing() {
        let emd = Emd { whole: Some("эффекты/full.fx".into()), parts: vec![(2, None), (5, Some("目.fx".into()))] };
        let bytes = write_emd(&emd);
        assert_eq!(read_emd(&bytes), emd);
        let odd = read_emd("[Info]\nVersion=3\n[Effect]\nObj=none\nObj.show=true\nObj[1].show=false\nмусор".as_bytes());
        assert_eq!(odd, Emd::default());
    }
}
