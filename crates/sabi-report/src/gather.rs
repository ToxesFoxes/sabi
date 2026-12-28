//! Какие файлы нужны сцене и под какими именами они лежат в архиве.

use std::collections::{BTreeMap, HashSet};
use std::path::{Component, Path, PathBuf, Prefix};

use mmd_format::pmx::Pmx;
use mmd_format::text::decode_any;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Kind {
    /// Модели, аксессуары и их текстуры.
    Model,
    Effect,
    /// Звук, фоновое видео и картинки.
    Media,
    /// Движения, позы и прочее, что открывали.
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub path: PathBuf,
    pub kind: Kind,
    pub size: u64,
}

/// Найденные и ненайденные файлы.
#[derive(Default)]
pub struct Gather {
    pub items: Vec<Item>,
    /// Файлы, которых нет, и кто их просил.
    pub missing: Vec<(PathBuf, String)>,
    seen: HashSet<String>,
}

fn name(path: &Path) -> String {
    path.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

/// Путь без `.` и `..`.
fn plain(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir if matches!(out.components().next_back(), Some(Component::Normal(_))) => drop(out.pop()),
            other => out.push(other),
        }
    }
    out
}

fn join(dir: &Path, relative: &str) -> PathBuf {
    relative.split(['\\', '/']).fold(dir.to_owned(), |path, part| path.join(part))
}

const SOURCES: [&str; 7] = ["fx", "fxsub", "fxh", "h", "hlsl", "inc", "conf"];
const PICTURES: [&str; 10] = ["png", "jpg", "jpeg", "bmp", "tga", "dds", "gif", "apng", "hdr", "tif"];
const OTHERS: [&str; 5] = ["x", "pmx", "pmd", "vmd", "txt"];

fn extension(path: &str) -> String {
    path.rsplit_once('.').map(|(_, e)| e.trim().to_lowercase()).unwrap_or_default()
}

/// Имена файлов в тексте эффекта. `true` — без этого файла эффект точно не соберётся.
fn mentions(text: &str) -> Vec<(String, bool)> {
    let bytes = text.as_bytes();
    let mut found = Vec::new();
    let (mut at, mut line) = (0, 0);
    while at < bytes.len() {
        match bytes[at] {
            b'\n' => line = at + 1,
            b'/' if bytes.get(at + 1) == Some(&b'/') => {
                at += bytes[at..].iter().position(|b| *b == b'\n').unwrap_or(bytes.len() - at);
                continue;
            }
            b'/' if bytes.get(at + 1) == Some(&b'*') => {
                at += text[at + 2..].find("*/").map_or(bytes.len() - at, |n| n + 4);
                continue;
            }
            b'"' => {
                let Some(length) = bytes[at + 1..].iter().position(|b| matches!(b, b'"' | b'\n')) else { break };
                let include = text[line..at].trim_start().trim_start_matches('#').trim_start().starts_with("include");
                // Внутри одной строки бывает целый список: «self=hide; *=glow.fx».
                for part in text[at + 1..at + 1 + length].split([';', '=', ',']).map(str::trim) {
                    let kind = extension(part);
                    let known = |list: &[&str]| list.contains(&kind.as_str());
                    if !part.contains('*') && (known(&SOURCES) || known(&PICTURES) || known(&OTHERS)) {
                        found.push((part.to_owned(), include));
                    }
                }
                at += length + 1;
            }
            _ => {}
        }
        at += 1;
    }
    found
}

impl Gather {
    /// Добавить файл. `true` — он есть и раньше не встречался.
    pub fn file(&mut self, path: &Path, kind: Kind, by: &str) -> bool {
        let path = plain(path);
        if !self.seen.insert(path.to_string_lossy().to_lowercase()) {
            return false;
        }
        match path.metadata() {
            Ok(m) if m.is_file() => {
                self.items.push(Item { path, kind, size: m.len() });
                true
            }
            _ => {
                self.missing.push((path, by.to_owned()));
                false
            }
        }
    }

    /// Файл, который может и не существовать: о нём не жалуются.
    pub fn perhaps(&mut self, path: &Path, kind: Kind, by: &str) -> bool {
        path.is_file() && self.file(path, kind, by)
    }

    /// Модель или аксессуар: файл, текстуры и то, что лежит рядом под тем же именем.
    pub fn model(&mut self, path: &Path, pmx: Option<&Pmx>) {
        self.file(path, Kind::Model, "");
        if let (Some(pmx), Some(folder)) = (pmx, path.parent()) {
            self.textures(folder, pmx, &name(path));
        }
        self.perhaps(&path.with_extension("emd"), Kind::Effect, "");
        let own = path.with_extension("fx");
        if own.is_file() {
            self.effect(&own, "");
        }
    }

    pub fn textures(&mut self, folder: &Path, pmx: &Pmx, by: &str) {
        for texture in pmx.textures.iter().filter(|t| !t.trim().is_empty() && !t.eq_ignore_ascii_case("screen.bmp")) {
            self.file(&join(folder, texture), Kind::Model, by);
        }
    }

    /// Эффект со всем, что он подключает.
    pub fn effect(&mut self, path: &Path, by: &str) {
        let root = plain(path).parent().map(Path::to_owned).unwrap_or_default();
        let mut queue = vec![(plain(path), by.to_owned())];
        while let Some((path, by)) = queue.pop() {
            if !self.file(&path, Kind::Effect, &by) || !SOURCES.contains(&extension(&path.to_string_lossy()).as_str()) {
                continue;
            }
            let Ok(bytes) = std::fs::read(&path) else { continue };
            let folder = path.parent().unwrap_or(Path::new("")).to_owned();
            for (mention, needed) in mentions(&decode_any(&bytes)) {
                let places = [join(&folder, &mention), join(&root, &mention)];
                let found = places.iter().find(|p| p.is_file()).unwrap_or(&places[0]);
                let picture = PICTURES.contains(&extension(&mention).as_str());
                if found.is_file() || needed || picture {
                    queue.push((found.clone(), name(&path)));
                }
            }
        }
    }

    pub fn size(&self, kind: Kind) -> u64 {
        self.items.iter().filter(|i| i.kind == kind).map(|i| i.size).sum()
    }

    pub fn count(&self, kind: Kind) -> usize {
        self.items.iter().filter(|i| i.kind == kind).count()
    }

    /// Чего не нашлось. Эффекты называют и файлы, которые нужны не всегда, поэтому `by_effects` — отдельно.
    pub fn lost(&self, by_effects: bool) -> impl Iterator<Item = &(PathBuf, String)> {
        let effect = |by: &str| {
            let kind = Path::new(by).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
            !by.is_empty() && !["pmx", "pmd", "x", "pmm", ""].contains(&kind.as_str())
        };
        self.missing.iter().filter(move |(_, by)| effect(by) == by_effects)
    }

    pub fn places(&self) -> Places {
        let mut roots: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for item in &self.items {
            let (disk, parts) = split(&item.path);
            let folder = &parts[..parts.len().saturating_sub(1)];
            roots
                .entry(disk)
                .and_modify(|root| {
                    let same = root.iter().zip(folder).take_while(|(a, b)| a.to_lowercase() == b.to_lowercase()).count();
                    root.truncate(same);
                })
                .or_insert_with(|| folder.to_vec());
        }
        Places { roots, user: users() }
    }
}

/// Имена, которыми человек назвался в Windows: они стоят в путях и посторонним ни к чему.
fn users() -> Vec<String> {
    let folder = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).map(|p| name(Path::new(&p)));
    let mut all: Vec<String> = folder.into_iter().chain(std::env::var("USERNAME").ok()).filter(|n| !n.trim().is_empty()).collect();
    all.dedup();
    all
}

/// Диск и остальные части пути.
fn split(path: &Path) -> (String, Vec<String>) {
    let mut disk = "files".to_owned();
    let mut parts = Vec::new();
    for part in path.components() {
        match part {
            Component::Prefix(p) => match p.kind() {
                Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) => disk = char::from(letter).to_uppercase().to_string(),
                _ => {
                    disk = "net".into();
                    parts.extend(
                        p.as_os_str().to_string_lossy().split(['\\', '/']).filter(|s| !s.is_empty() && *s != "?").map(str::to_owned),
                    );
                }
            },
            Component::Normal(name) => parts.push(name.to_string_lossy().into_owned()),
            Component::ParentDir => parts.push("up".into()),
            _ => {}
        }
    }
    (disk, parts)
}

/// Где файлы лежат в архиве: общая для всех папка отброшена, остальное — как на диске,
/// поэтому модель находит текстуры, а эффект — свои включения.
#[derive(Clone, Debug, Default)]
pub struct Places {
    roots: BTreeMap<String, Vec<String>>,
    user: Vec<String>,
}

impl Places {
    /// Место в архиве от папки сцены, через `/`.
    pub fn of(&self, path: &Path) -> String {
        let (disk, parts) = split(&plain(path));
        let common = self
            .roots
            .get(&disk)
            .filter(|r| parts.len() > r.len() && r.iter().zip(&parts).all(|(a, b)| a.to_lowercase() == b.to_lowercase()));
        let rest = &parts[common.map_or(0, Vec::len)..];
        let clean = rest.iter().map(|p| if self.user.iter().any(|u| u.eq_ignore_ascii_case(p)) { "user" } else { p.as_str() });
        std::iter::once(disk.as_str()).chain(clean).collect::<Vec<_>>().join("/")
    }

    /// То же для файла проекта: программа ищет такой путь от папки, где он лежит.
    pub fn relative(&self, path: &Path) -> PathBuf {
        PathBuf::from(format!(".\\{}", self.of(path).replace('/', "\\")))
    }

    /// Убрать из текста имя пользователя там, где оно часть пути.
    pub fn veil(&self, text: &str) -> String {
        let mut text = text.to_owned();
        for user in &self.user {
            let lower = user.to_lowercase();
            let mut out = String::with_capacity(text.len());
            let mut rest = text.as_str();
            while let Some(at) = rest.find(['\\', '/']) {
                let (head, tail) = rest.split_at(at + 1);
                out.push_str(head);
                rest = tail;
                let end = tail.find(['\\', '/', '"', '\n', '\r']).unwrap_or(tail.len());
                if tail[..end].to_lowercase() == lower {
                    out.push_str("user");
                    rest = &tail[end..];
                }
            }
            out.push_str(rest);
            text = out;
        }
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_named_in_an_effect_are_found() {
        let text = "#include \"lib/common.fxsub\"\r\n// \"нет.png\"\n/* \"нет.bmp\" */\n  # include \"b.h\"\n\
            texture t < string ResourceName = \"кот.png\"; >;\nstring DefaultEffect = \"self=hide; *.pmx=none; * = glow.fx;\"; \"просто слова\"";
        let all = mentions(text);
        let names: Vec<_> = all.iter().map(|(n, needed)| (n.as_str(), *needed)).collect();
        assert_eq!(names, [("lib/common.fxsub", true), ("b.h", true), ("кот.png", false), ("glow.fx", false)]);
    }

    #[test]
    fn an_effect_brings_everything_it_uses() {
        let folder = std::env::temp_dir().join(format!("sabi-gather-{}", std::process::id()));
        std::fs::create_dir_all(folder.join("fx/lib")).unwrap();
        let put = |name: &str, text: &str| std::fs::write(folder.join(name), text).unwrap();
        put("fx/a.fx", "#include \"lib/b.fxsub\"\n#include \"lost.fxsub\"");
        // Включение ищет и рядом с собой, и у главного файла, и выше.
        put("fx/lib/b.fxsub", "#include \"../a.fx\"\nstring r = \"near.png\"; string s = \"root.png\"; string v = \"../../up.dds\";");
        for name in ["fx/lib/near.png", "fx/root.png", "up.dds"] {
            put(name, "1234");
        }
        let mut all = Gather::default();
        all.effect(&folder.join("fx/a.fx"), "");
        let mut names: Vec<_> = all.items.iter().map(|i| name(&i.path)).collect();
        names.sort();
        assert_eq!(names, ["a.fx", "b.fxsub", "near.png", "root.png", "up.dds"]);
        assert_eq!((all.count(Kind::Effect), all.missing.len()), (5, 1));
        assert_eq!((name(&all.missing[0].0), all.missing[0].1.as_str()), ("lost.fxsub".into(), "a.fx"));
        let places = all.places();
        assert!(places.of(&folder.join("fx/lib/b.fxsub")).ends_with("/fx/lib/b.fxsub"));
        assert_eq!(places.of(&folder.join("up.dds")).split('/').count(), 2, "общая папка отброшена");
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn the_name_of_the_user_stays_at_home() {
        let place = |items: &[&str]| {
            let items = items.iter().map(|p| Item { path: p.into(), kind: Kind::Model, size: 0 }).collect();
            Places { user: vec!["Anton".into()], ..Gather { items, ..Gather::default() }.places() }
        };
        let places = place(&[r"C:\Users\anton\сцена\a.pmx", r"C:\MMD\b.pmx", r"D:\x\y\z.pmx", r"\\disk\общая\q.pmx"]);
        assert_eq!(places.of(Path::new(r"C:\Users\anton\сцена\a.pmx")), "C/Users/user/сцена/a.pmx");
        assert_eq!(places.of(Path::new(r"D:\X\y\tex\..\z.pmx")), "D/z.pmx");
        assert_eq!(places.of(Path::new(r"E:\другое\n.fx")), "E/другое/n.fx");
        assert_eq!(places.of(Path::new(r"\\disk\общая\q.pmx")), "net/q.pmx");
        assert_eq!(places.relative(Path::new(r"D:\x\y\z.pmx")), Path::new(r".\D\z.pmx"));
        let text = "открыть C:\\Users\\Anton\\a.pmx и C:/users/ANTON/b, а Anton и \\Antonina\\ остаются; \"C:\\\\Users\\\\Anton\"";
        assert_eq!(
            places.veil(text),
            "открыть C:\\Users\\user\\a.pmx и C:/users/user/b, а Anton и \\Antonina\\ остаются; \"C:\\\\Users\\\\user\""
        );
    }
}
