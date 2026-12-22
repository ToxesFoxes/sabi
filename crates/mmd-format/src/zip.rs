//! Архивы zip: модели раздают в них. Имена файлов внутри часто записаны в
//! Shift-JIS, и обычная распаковка превращает их в кракозябры, после чего
//! модель не находит свои текстуры. Здесь имена раскодируются правильно.

use std::path::{Component, Path, PathBuf};

/// Больше стольких байт из одного архива не распаковывается: защита от
/// файлов, которые в архиве занимают килобайты, а на диске — терабайты.
const LIMIT: u64 = 8 << 30;

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    /// Путь внутри архива через `/`.
    pub name: String,
    packed: usize,
    size: usize,
    offset: usize,
    method: u16,
    crc: u32,
}

pub fn is_zip(data: &[u8]) -> bool {
    data.starts_with(b"PK\x03\x04") || data.starts_with(b"PK\x05\x06")
}

fn number<const N: usize>(data: &[u8], at: usize) -> Option<u32> {
    let bytes = data.get(at..at.checked_add(N)?)?;
    Some(bytes.iter().rev().fold(0, |all, b| all << 8 | u32::from(*b)))
}

/// Имя без отметки о кодировке. Верные байты бывают сразу в нескольких, поэтому
/// выбирается та, где нет признаков ошибки: полуширинной катаканы и псевдографики.
fn decode_name(bytes: &[u8]) -> String {
    if let Ok(text) = std::str::from_utf8(bytes) {
        return text.to_owned();
    }
    let odd = |text: &str| {
        text.chars().filter(|c| matches!(c, '\u{FF61}'..='\u{FF9F}' | '\u{2500}'..='\u{259F}' | '\u{E000}'..='\u{F8FF}')).count()
    };
    let variants = [encoding_rs::SHIFT_JIS, encoding_rs::GBK, encoding_rs::IBM866].map(|encoding| encoding.decode(bytes));
    let sound = variants.iter().filter(|(_, _, broken)| !broken).min_by_key(|(text, ..)| odd(text));
    sound.map_or_else(|| String::from_utf8_lossy(bytes).into_owned(), |(text, ..)| text.to_string())
}

/// Имя в UTF-8 из дополнительного поля: его пишут архиваторы, у которых
/// основное имя осталось в местной кодировке. Верно, только если относится к этому же имени.
fn unicode_name(mut extra: &[u8], name: &[u8]) -> Option<String> {
    loop {
        let (kind, length) = (number::<2>(extra, 0)?, number::<2>(extra, 2)? as usize);
        let field = extra.get(4..4 + length)?;
        if kind == 0x7075 && number::<4>(field, 1)? == crc32(name) {
            return String::from_utf8(field.get(5..)?.to_vec()).ok();
        }
        extra = &extra[4 + length..];
    }
}

/// Список файлов архива.
pub fn entries(data: &[u8]) -> Result<Vec<Entry>, String> {
    let broken = || "архив zip повреждён".to_owned();
    // Оглавление лежит в конце, перед ним может быть примечание до 64 КБ.
    let tail = data.len().saturating_sub(22 + 0xFFFF);
    let end = (tail..data.len()).rev().find(|i| data[*i..].starts_with(b"PK\x05\x06")).ok_or_else(broken)?;
    let count = number::<2>(data, end + 10).ok_or_else(broken)?;
    let mut at = number::<4>(data, end + 16).ok_or_else(broken)? as usize;
    if count == 0xFFFF || at == 0xFFFF_FFFF {
        return Err("архив zip больше 4 ГБ не поддерживается: распакуйте его сами".into());
    }
    let mut found = Vec::new();
    for _ in 0..count {
        if number::<4>(data, at) != Some(0x0201_4B50) {
            return Err(broken());
        }
        let field = |shift: usize| number::<4>(data, at + shift).map(|v| v as usize).ok_or_else(broken);
        let short = |shift: usize| number::<2>(data, at + shift).map(|v| v as usize).ok_or_else(broken);
        let (flags, name_length) = (short(8)?, short(28)?);
        let name = data.get(at + 46..at + 46 + name_length).ok_or_else(broken)?;
        let extra = data.get(at + 46 + name_length..at + 46 + name_length + short(30)?).ok_or_else(broken)?;
        let name = if flags & 0x800 != 0 {
            String::from_utf8_lossy(name).into_owned()
        } else {
            unicode_name(extra, name).unwrap_or_else(|| decode_name(name))
        };
        if flags & 1 != 0 {
            return Err("архив zip закрыт паролем: распакуйте его сами".into());
        }
        found.push(Entry {
            name: name.replace('\\', "/"),
            packed: field(20)?,
            size: field(24)?,
            offset: field(42)?,
            method: short(10)? as u16,
            crc: field(16)? as u32,
        });
        at += 46 + name_length + short(30)? + short(32)?;
    }
    Ok(found)
}

fn crc32(data: &[u8]) -> u32 {
    !data.iter().fold(!0u32, |crc, b| (0..8).fold(crc ^ u32::from(*b), |c, _| if c & 1 != 0 { c >> 1 ^ 0xEDB8_8320 } else { c >> 1 }))
}

/// Содержимое файла.
pub fn read(data: &[u8], entry: &Entry) -> Result<Vec<u8>, String> {
    let broken = || format!("файл «{}» в архиве повреждён", entry.name);
    let head = |shift: usize| number::<2>(data, entry.offset + shift).map(|v| v as usize).ok_or_else(broken);
    let start = entry.offset + 30 + head(26)? + head(28)?;
    let packed = start.checked_add(entry.packed).and_then(|end| data.get(start..end)).ok_or_else(broken)?;
    let bytes = match entry.method {
        0 => packed.to_vec(),
        8 => miniz_oxide::inflate::decompress_to_vec_with_limit(packed, entry.size).map_err(|_| broken())?,
        other => return Err(format!("файл «{}» сжат неизвестным способом {other}", entry.name)),
    };
    if bytes.len() != entry.size || crc32(&bytes) != entry.crc { Err(broken()) } else { Ok(bytes) }
}

/// Путь внутри папки распаковки; `None`, если имя ведёт наружу.
fn inside(name: &str) -> Option<PathBuf> {
    let path = Path::new(name);
    let plain = path.components().all(|c| matches!(c, Component::Normal(_) | Component::CurDir));
    // Двоеточие на Windows — буква диска или скрытый поток файла.
    (plain && !name.is_empty() && !name.contains([':', '\0'])).then(|| path.to_owned())
}

/// Распаковать архив в папку. Файлы, которые там уже лежат, не трогаются.
/// Возвращает пути всех файлов архива на диске.
pub fn unpack(data: &[u8], folder: &Path) -> Result<Vec<PathBuf>, String> {
    let entries = entries(data)?;
    if entries.iter().map(|e| e.size as u64).sum::<u64>() > LIMIT {
        return Err("в архиве zip слишком много данных: распакуйте его сами".into());
    }
    let failed = |path: &Path, e: std::io::Error| format!("не удалось записать {}: {e}", path.display());
    let mut files = Vec::new();
    for entry in entries.iter().filter(|e| !e.name.ends_with('/')) {
        let Some(relative) = inside(&entry.name) else {
            return Err(format!("имя «{}» в архиве ведёт за пределы папки: такой архив не распаковывается", entry.name));
        };
        let path = folder.join(relative);
        if !path.exists() {
            let bytes = read(data, entry)?;
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).map_err(|e| failed(parent, e))?;
            }
            std::fs::write(&path, bytes).map_err(|e| failed(&path, e))?;
        }
        files.push(path);
    }
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Собрать архив: имя байтами, содержимое, сжимать ли.
    fn archive(files: &[(&[u8], &[u8], bool)]) -> Vec<u8> {
        let (mut out, mut table) = (Vec::new(), Vec::new());
        for (name, content, squeeze) in files {
            let packed = if *squeeze { miniz_oxide::deflate::compress_to_vec(content, 6) } else { content.to_vec() };
            let offset = out.len() as u32;
            let mut common = Vec::new();
            common.extend([20, 0, 0, 0, if *squeeze { 8 } else { 0 }, 0, 0, 0, 0, 0]);
            for value in [crc32(content), packed.len() as u32, content.len() as u32] {
                common.extend(value.to_le_bytes());
            }
            common.extend((name.len() as u16).to_le_bytes());
            common.extend([0, 0]);
            out.extend(b"PK\x03\x04");
            out.extend(&common);
            out.extend(*name);
            out.extend(&packed);
            table.extend(b"PK\x01\x02\x14\x00");
            table.extend(&common);
            table.extend([0; 10]);
            table.extend(offset.to_le_bytes());
            table.extend(*name);
        }
        let (at, size, count) = (out.len() as u32, table.len() as u32, files.len() as u16);
        out.extend(table);
        out.extend(b"PK\x05\x06\0\0\0\0");
        out.extend(count.to_le_bytes());
        out.extend(count.to_le_bytes());
        out.extend(size.to_le_bytes());
        out.extend(at.to_le_bytes());
        out.extend([0, 0]);
        out
    }

    #[test]
    fn names_are_readable_and_nothing_escapes_the_folder() {
        let folder = std::env::temp_dir().join(format!("mmd-zip-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let (japanese, _, _) = encoding_rs::SHIFT_JIS.encode("モデル/顔.bmp");
        let (russian, _, _) = encoding_rs::IBM866.encode("модель/лицо.png");
        let text = "текст ".repeat(500);
        let data = archive(&[(&japanese, text.as_bytes(), true), (&russian, b"1", false), ("тест.txt".as_bytes(), b"2", false)]);
        assert!(is_zip(&data));
        let files = unpack(&data, &folder).unwrap();
        assert_eq!(files, ["モデル/顔.bmp", "модель/лицо.png", "тест.txt"].map(|n| folder.join(n)));
        assert_eq!(std::fs::read_to_string(&files[0]).unwrap(), text);
        // Правленый файл повторная распаковка не затирает.
        std::fs::write(&files[1], b"mine").unwrap();
        unpack(&data, &folder).unwrap();
        assert_eq!(std::fs::read(&files[1]).unwrap(), b"mine");
        for name in ["../наружу.txt", "/etc/x", "C:/x", "a/../../b"] {
            assert!(unpack(&archive(&[(name.as_bytes(), b"!", false)]), &folder).is_err(), "{name}");
        }
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_name_is_read_in_the_encoding_it_was_written_in() {
        for (encoding, name) in [
            (encoding_rs::SHIFT_JIS, "初音ミク_体操服/テクスチャ.png"),
            (encoding_rs::GBK, "NEW_Chan_利用規約_ja.pdf"),
            (encoding_rs::GBK, "模型/衣服贴图.png"),
            (encoding_rs::IBM866, "Модель/Одежда.png"),
        ] {
            assert_eq!(decode_name(&encoding.encode(name).0), name);
        }
        let mut extra = vec![0x55, 0x54, 1, 0, 9, 0x75, 0x70, 9, 0, 1];
        extra.extend(crc32(b"??").to_le_bytes());
        extra.extend("服".as_bytes());
        extra[7] = 5 + 3;
        assert_eq!(unicode_name(&extra, b"??").as_deref(), Some("服"));
        assert_eq!(unicode_name(&extra, b"!!"), None);
    }

    #[test]
    fn damaged_archives_are_refused_without_a_crash() {
        let data = archive(&[(b"a.txt", &[7; 300], true), (b"b.txt", b"12345", false)]);
        for i in 0..data.len() {
            let _ = entries(&data[..i]);
            for value in [0, 0x7F, 0xFF] {
                let mut broken = data.clone();
                broken[i] = value;
                for entry in entries(&broken).unwrap_or_default() {
                    if let Ok(bytes) = read(&broken, &entry) {
                        assert!(bytes == [7; 300] || bytes == b"12345");
                    }
                }
            }
        }
    }
}
