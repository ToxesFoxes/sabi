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

const TABLE: [u32; 256] = {
    let mut table = [0; 256];
    let mut n = 0;
    while n < 256 {
        let (mut c, mut bit) = (n as u32, 0);
        while bit < 8 {
            c = if c & 1 != 0 { c >> 1 ^ 0xEDB8_8320 } else { c >> 1 };
            bit += 1;
        }
        table[n] = c;
        n += 1;
    }
    table
};

fn crc_more(crc: u32, data: &[u8]) -> u32 {
    data.iter().fold(crc, |crc, b| TABLE[usize::from(crc as u8 ^ b)] ^ crc >> 8)
}

fn crc32(data: &[u8]) -> u32 {
    !crc_more(!0, data)
}

// ───────────────────────────── запись ─────────────────────────────

/// Файлы длиннее пишутся кусками и без сжатия: видео и так сжато, а в память целиком может не поместиться.
const WHOLE: u64 = 64 << 20;

/// Запись архива: файл за файлом, имена в UTF-8.
pub struct Writer<W: std::io::Write> {
    out: W,
    at: u64,
    names: std::collections::HashSet<String>,
    /// Оглавление и сколько в нём файлов.
    list: Vec<u8>,
    count: u16,
}

fn too_big() -> std::io::Error {
    std::io::Error::other("архив zip не вмещает больше 4 ГБ и 65 тысяч файлов")
}

impl<W: std::io::Write> Writer<W> {
    pub fn new(out: W) -> Self {
        Self { out, at: 0, names: Default::default(), list: Vec::new(), count: 0 }
    }

    /// Сколько байт уже записано.
    pub fn written(&self) -> u64 {
        self.at
    }

    fn head(&mut self, name: &str, method: u16, crc: u32, packed: u64, size: u64) -> std::io::Result<()> {
        let small = |v: u64| u32::try_from(v).ok().filter(|v| *v != u32::MAX).ok_or_else(too_big);
        let (at, packed, size) = (small(self.at)?, small(packed)?, small(size)?);
        // Место должно остаться и под оглавление.
        small(self.at + u64::from(packed) + self.list.len() as u64 + (1 << 20))?;
        self.count = self.count.checked_add(1).filter(|n| *n < u16::MAX).ok_or_else(too_big)?;
        let mut common = Vec::new();
        for v in [20u16, 0x800, method, 0, 0x21] {
            common.extend(v.to_le_bytes());
        }
        for v in [crc, packed, size] {
            common.extend(v.to_le_bytes());
        }
        common.extend((name.len() as u16).to_le_bytes());
        common.extend([0; 2]);
        let head = [b"PK\x03\x04".as_slice(), &common, name.as_bytes()].concat();
        self.out.write_all(&head)?;
        self.at += head.len() as u64 + u64::from(packed);
        self.list.extend([b"PK\x01\x02".as_slice(), &20u16.to_le_bytes(), &common, &[0; 10], &at.to_le_bytes(), name.as_bytes()].concat());
        Ok(())
    }

    /// Имя, которого в архиве ещё не было.
    fn fresh(&mut self, name: &str) -> String {
        let (stem, end) = name.rsplit_once('.').map_or((name, String::new()), |(s, e)| (s, format!(".{e}")));
        let mut own = name.to_owned();
        for n in 2.. {
            if self.names.insert(own.to_lowercase()) {
                break;
            }
            own = format!("{stem} ({n}){end}");
        }
        own
    }

    pub fn add(&mut self, name: &str, data: &[u8]) -> std::io::Result<()> {
        let name = self.fresh(name);
        let packed = miniz_oxide::deflate::compress_to_vec(data, 6);
        let (method, body) = if packed.len() < data.len() { (8, packed.as_slice()) } else { (0, data) };
        self.head(&name, method, crc32(data), body.len() as u64, data.len() as u64)?;
        self.out.write_all(body)
    }

    /// Добавить файл с диска. `go` зовётся по ходу дела; `false` — человек передумал.
    pub fn copy(&mut self, name: &str, path: &Path, go: &mut dyn FnMut(u64) -> bool) -> std::io::Result<()> {
        let stopped = || std::io::Error::from(std::io::ErrorKind::Interrupted);
        let size = path.metadata()?.len();
        if size <= WHOLE {
            let data = std::fs::read(path)?;
            return if go(size) { self.add(name, &data) } else { Err(stopped()) };
        }
        let mut block = vec![0; 1 << 20];
        let mut pass = |each: &mut dyn FnMut(&[u8]) -> std::io::Result<()>| {
            let mut file = std::fs::File::open(path)?;
            loop {
                let n = std::io::Read::read(&mut file, &mut block)?;
                if n == 0 {
                    return Ok(());
                }
                if !go(n as u64 / 2) {
                    return Err(stopped());
                }
                each(&block[..n])?;
            }
        };
        let (mut crc, mut long) = (!0, 0);
        pass(&mut |part| {
            crc = crc_more(crc, part);
            long += part.len() as u64;
            Ok(())
        })?;
        let name = self.fresh(name);
        self.head(&name, 0, !crc, long, long)?;
        let mut left = long;
        pass(&mut |part| {
            left = left.checked_sub(part.len() as u64).ok_or_else(|| std::io::Error::other("файл изменился во время записи"))?;
            self.out.write_all(part)
        })?;
        if left == 0 { Ok(()) } else { Err(std::io::Error::other("файл изменился во время записи")) }
    }

    pub fn finish(mut self) -> std::io::Result<W> {
        let mut end = std::mem::take(&mut self.list);
        let (size, count) = (end.len() as u32, self.count.to_le_bytes());
        end.extend(
            [b"PK\x05\x06\0\0\0\0".as_slice(), &count, &count, &size.to_le_bytes(), &(self.at as u32).to_le_bytes(), &[0; 2]].concat(),
        );
        self.out.write_all(&end)?;
        self.out.flush()?;
        Ok(self.out)
    }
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

    #[test]
    fn a_written_archive_is_read_back() {
        let folder = std::env::temp_dir().join(format!("sabi-zip-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let big = folder.join("видео.mp4");
        let long: Vec<u8> = (0..(WHOLE as usize + 12_345)).map(|i| (i * 7 % 251) as u8).collect();
        std::fs::write(&big, &long).unwrap();
        let mut zip = Writer::new(Vec::new());
        zip.add("сцена/кот.txt", "мяу ".repeat(500).as_bytes()).unwrap();
        zip.add("сцена/КОТ.txt", b"x").unwrap();
        zip.add("пусто", b"").unwrap();
        let mut told = 0;
        zip.copy("видео.mp4", &big, &mut |n| {
            told += n;
            true
        })
        .unwrap();
        assert!(zip.copy("нет", &big, &mut |_| false).is_err());
        let data = zip.finish().unwrap();
        let all = entries(&data).unwrap();
        let names: Vec<_> = all.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["сцена/кот.txt", "сцена/КОТ (2).txt", "пусто", "видео.mp4"]);
        assert_eq!(read(&data, &all[0]).unwrap(), "мяу ".repeat(500).as_bytes());
        assert!(all[0].packed < 100 && read(&data, &all[2]).unwrap().is_empty() && read(&data, &all[3]).unwrap() == long);
        assert!(told.abs_diff(long.len() as u64) < 200, "{told}");
        std::fs::remove_dir_all(folder).unwrap();
    }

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
