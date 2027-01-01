//! Точки возврата: снимки модели на диске, которые переживают закрытие программы.
//!
//! У каждой модели своя папка. Точка — один сжатый файл `время.pmx.gz`, а всё о
//! ней записано в его же заголовке, поэтому список не может разойтись с файлами,
//! а любую точку можно достать и обычным архиватором.

use std::fs::{self, File};
use std::io::{self, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use flate2::Compression;
use flate2::bufread::GzDecoder;
use flate2::write::GzEncoder;
use mmd_format::pmx::{Pmx, WriteOptions};
use serde::{Deserialize, Serialize};

const EXTENSION: &str = ".pmx.gz";
/// Записка о том, под каким именем модель жила раньше.
const LINK: &str = "раньше.json";
/// Самые свежие точки прореживание не трогает.
const FRESH: usize = 8;

/// Отчего появилась точка.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    /// Модель, какой её открыли.
    Opened,
    Saved,
    /// Прошло время, а правки ещё не сохранены.
    Timed,
    /// Правки, оставшиеся в стороне: после возврата назад модель повели иначе.
    Branch,
    /// Правки, от которых отказались при закрытии.
    Discarded,
    /// Поставлена человеком.
    Named,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Point {
    /// Время в миллисекундах от 1970 года.
    pub at: u64,
    pub kind: Kind,
    /// Имя, которое дал человек, или название последней правки.
    pub note: String,
    /// Сколько правок было сделано к этому времени с открытия модели.
    pub steps: usize,
    /// Вершины, треугольники, материалы, кости, морфы, тела, соединения.
    pub counts: [usize; 7],
    hash: u64,
    #[serde(skip)]
    pub file: PathBuf,
    /// Размер файла точки.
    #[serde(skip)]
    pub size: u64,
}

#[derive(Serialize, Deserialize)]
struct Link {
    folder: String,
    /// Более ранние точки той папки относятся к другой модели.
    since: u64,
    until: u64,
}

pub fn counts(pmx: &Pmx) -> [usize; 7] {
    [
        pmx.vertices.len(),
        pmx.faces.len() / 3,
        pmx.materials.len(),
        pmx.bones.len(),
        pmx.morphs.len(),
        pmx.rigid_bodies.len(),
        pmx.joints.len(),
    ]
}

pub fn millis(at: SystemTime) -> u64 {
    at.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

/// FNV-1a: от версии компилятора не зависит, а точки живут дольше неё.
fn hash(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3))
}

/// Имя, под которым программа хранит у себя то, что относится к этой модели: начало имени файла и отпечаток пути.
pub fn name_of(model: &Path) -> String {
    // Windows не различает регистр: одна и та же модель не должна раздвоиться.
    let whole = std::path::absolute(model).unwrap_or_else(|_| model.to_owned());
    let key = whole.to_string_lossy().replace('/', "\\").to_lowercase();
    let stem: String = model.file_stem().unwrap_or_default().to_string_lossy().chars().take(40).collect();
    format!("{} {:016x}", stem.trim(), hash(key.as_bytes()))
}

/// Точки одной модели.
#[derive(Clone, Debug, PartialEq)]
pub struct Store {
    root: PathBuf,
    folder: String,
}

impl Store {
    /// Папка точек модели `model` внутри `root`. На диске пока ничего не создаётся.
    pub fn new(root: &Path, model: Option<&Path>) -> Self {
        let folder = model.map_or_else(|| "new-model".to_owned(), name_of);
        Self { root: root.to_owned(), folder }
    }

    fn dir(&self) -> PathBuf {
        self.root.join(&self.folder)
    }

    /// Все точки от старых к новым, вместе с теми, что сделаны до смены имени модели.
    pub fn list(&self) -> Vec<Point> {
        let (mut out, mut dir, mut span) = (Vec::new(), self.dir(), (0, u64::MAX));
        // Имя могли менять не раз; ограничение — от записок, указывающих друг на друга.
        for _ in 0..8 {
            out.extend(read_dir(&dir).into_iter().filter(|p| (span.0..=span.1).contains(&p.at)));
            let link = fs::read(dir.join(LINK)).ok().and_then(|bytes| serde_json::from_slice::<Link>(&bytes).ok());
            let Some(link) = link else { break };
            dir = self.root.join(Path::new(&link.folder).file_name().unwrap_or_default());
            span = (link.since, link.until.min(span.1));
        }
        out.sort_by_key(|p| p.at);
        out.dedup_by(|a, b| a.file == b.file);
        out
    }

    /// Модель сохранили под новым именем: прежние точки остаются видны и под ним.
    pub fn continue_from(&self, before: &Store, since: u64) -> io::Result<()> {
        if before.folder == self.folder || self.dir().join(LINK).exists() || !before.dir().is_dir() {
            return Ok(());
        }
        fs::create_dir_all(self.dir())?;
        let link = Link { folder: before.folder.clone(), since, until: millis(SystemTime::now()) };
        fs::write(self.dir().join(LINK), serde_json::to_vec(&link)?)
    }

    /// Записать точку. `None` — модель такая же, как в последней точке, и новая не нужна.
    pub fn add(&self, pmx: &Pmx, at: SystemTime, kind: Kind, note: &str, steps: usize) -> io::Result<Option<Point>> {
        let bytes = pmx.to_bytes_with(&WriteOptions::ENOUGH).map_err(|e| io::Error::other(e.to_string()))?;
        let hash = hash(&bytes);
        let same = self.list().pop().filter(|last| last.hash == hash);
        // Та же модель, но теперь сохранённая: точка «по времени» уступает место.
        let replaced = same.as_ref().filter(|last| matches!(last.kind, Kind::Timed | Kind::Branch) && kind == Kind::Saved);
        if same.is_some() && replaced.is_none() && kind != Kind::Named {
            return Ok(None);
        }
        let dir = self.dir();
        fs::create_dir_all(&dir)?;
        let mut at = millis(at);
        while dir.join(format!("{at}{EXTENSION}")).exists() {
            at += 1;
        }
        let file = dir.join(format!("{at}{EXTENSION}"));
        let mut point = Point { at, kind, note: note.to_owned(), steps, counts: counts(pmx), hash, file, size: 0 };
        // Недописанный файл не должен сойти за точку: имя он получает в самом конце.
        let draft = dir.join(format!("{at}.{}.tmp", std::process::id()));
        let written = write(&draft, &point, &bytes).and_then(|()| fs::rename(&draft, &point.file));
        if let Err(e) = written {
            let _ = fs::remove_file(&draft);
            return Err(e);
        }
        point.size = fs::metadata(&point.file)?.len();
        if let Some(old) = replaced {
            let _ = fs::remove_file(&old.file);
        }
        Ok(Some(point))
    }

    /// Оставить у модели не больше `keep` точек, а во всех папках вместе — не больше `bytes`.
    /// Точки, поставленные человеком, и самая первая убираются последними.
    pub fn prune(&self, keep: usize, bytes: u64) {
        let mut own = read_dir(&self.dir());
        while own.len() > keep.max(1) {
            let Some(victim) = least_needed(&own) else { break };
            let _ = fs::remove_file(&own.remove(victim).file);
        }
        let folders = fs::read_dir(&self.root).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir());
        let mut all: Vec<Point> = folders.flat_map(|dir| read_dir(&dir)).collect();
        let mut total: u64 = all.iter().map(|p| p.size).sum();
        all.sort_by_key(|p| (p.kind == Kind::Named, p.at));
        for point in all {
            // Последняя точка открытой модели нужна всегда.
            if total <= bytes || own.last().is_some_and(|last| last.file == point.file) {
                continue;
            }
            if fs::remove_file(&point.file).is_ok() {
                total -= point.size;
            }
        }
    }
}

impl Point {
    pub fn load(&self) -> Result<Pmx, String> {
        let mut bytes = Vec::new();
        let file = File::open(&self.file).map_err(|e| e.to_string())?;
        GzDecoder::new(BufReader::new(file)).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
        if hash(&bytes) != self.hash {
            return Err("файл точки испорчен".to_owned());
        }
        Pmx::from_bytes(&bytes).map_err(|e| e.to_string())
    }

    pub fn remove(&self) -> io::Result<()> {
        fs::remove_file(&self.file)
    }
}

fn write(path: &Path, point: &Point, bytes: &[u8]) -> io::Result<()> {
    let about = serde_json::to_vec(point)?;
    let mut out: GzEncoder<File> = flate2::GzBuilder::new().comment(about).write(File::create(path)?, Compression::fast());
    out.write_all(bytes)?;
    out.finish()?.sync_all()
}

/// Точки одной папки от старых к новым. Чужие и испорченные файлы пропускаются.
fn read_dir(dir: &Path) -> Vec<Point> {
    let files = fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path());
    let mut out: Vec<Point> = files.filter(|p| p.to_string_lossy().ends_with(EXTENSION)).filter_map(|p| read(&p)).collect();
    out.sort_by_key(|p| p.at);
    out
}

fn read(path: &Path) -> Option<Point> {
    let file = File::open(path).ok()?;
    let size = file.metadata().ok()?.len();
    let archive = GzDecoder::new(BufReader::new(file));
    let point: Point = serde_json::from_slice(archive.header()?.comment()?).ok()?;
    Some(Point { file: path.to_owned(), size, ..point })
}

/// Точка, без которой история почти не теряет: соседи рядом, а сама она давняя.
/// Так недавнее остаётся подробным, а давнее редеет.
fn least_needed(points: &[Point]) -> Option<usize> {
    let newest = points.last()?.at;
    let loss = |i: usize| {
        let gap = (points[i + 1].at - points[i - 1].at) as f64;
        gap / (newest - points[i].at + 1) as f64
    };
    let middle = 1..points.len().saturating_sub(FRESH);
    let automatic = middle.filter(|i| points[*i].kind != Kind::Named && i + 1 < points.len());
    let found = automatic.min_by(|a, b| loss(*a).total_cmp(&loss(*b)));
    // Остались одни поставленные человеком: уступает самая старая из прочих, а если их нет — самая старая.
    found.or_else(|| points.iter().position(|p| p.kind != Kind::Named)).or(Some(0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use mmd_format::pmx::Bone;
    use std::time::Duration;

    struct Folder(PathBuf);
    impl Folder {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("pmx-points-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            Self(dir)
        }
    }
    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn model(bones: usize) -> Pmx {
        Pmx { bones: (0..bones).map(|i| Bone { name: format!("кость {i}"), ..Bone::default() }).collect(), ..Pmx::default() }
    }

    fn at(minute: u64) -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(1_700_000_000 + minute * 60)
    }

    #[test]
    fn a_point_brings_the_model_back_byte_for_byte() {
        let root = Folder::new("round");
        let store = Store::new(&root.0, Some(Path::new("C:/Модели/мику.pmx")));
        assert!(store.list().is_empty() && !root.0.exists(), "без точек на диске ничего не появляется");
        let made = store.add(&model(3), at(0), Kind::Opened, "", 0).unwrap().unwrap();
        // Та же модель второй раз не пишется, но поставленная человеком точка нужна всегда.
        assert!(store.add(&model(3), at(1), Kind::Timed, "", 0).unwrap().is_none());
        store.add(&model(3), at(2), Kind::Named, "до волос \"№1\"", 0).unwrap().unwrap();
        store.add(&model(4), at(3), Kind::Timed, "Добавить кость", 1).unwrap().unwrap();
        // Сохранение той же модели заменяет точку «по времени».
        store.add(&model(4), at(4), Kind::Saved, "Добавить кость", 1).unwrap().unwrap();
        let list = store.list();
        assert_eq!(list[0], made);
        assert_eq!(list.iter().map(|p| p.kind).collect::<Vec<_>>(), [Kind::Opened, Kind::Named, Kind::Saved]);
        assert_eq!((list[1].note.as_str(), list[2].counts[3], list[2].steps), ("до волос \"№1\"", 4, 1));
        assert_eq!(list[2].load().unwrap().to_bytes().unwrap(), model(4).to_bytes().unwrap());
        // Тот же файл, записанный иначе, — та же модель; другой файл — другая.
        assert_eq!(Store::new(&root.0, Some(Path::new("c:\\модели\\МИКУ.pmx"))).list().len(), 3);
        assert!(Store::new(&root.0, Some(Path::new("C:/Другие/мику.pmx"))).list().is_empty());
        // Испорченная точка об этом говорит, а не подсовывает негодную модель.
        let mut bytes = fs::read(&list[2].file).unwrap();
        let end = bytes.len() - 12;
        bytes.truncate(end);
        fs::write(&list[2].file, bytes).unwrap();
        assert!(store.list()[2].load().is_err());
    }

    #[test]
    fn points_follow_the_model_to_its_new_name() {
        let root = Folder::new("rename");
        let first = Store::new(&root.0, None);
        first.add(&model(1), at(0), Kind::Named, "чужая", 0).unwrap();
        first.add(&model(2), at(10), Kind::Named, "своя", 0).unwrap();
        let second = Store::new(&root.0, Some(Path::new("C:/a.pmx")));
        second.continue_from(&first, millis(at(5))).unwrap();
        second.add(&model(3), at(20), Kind::Saved, "", 0).unwrap();
        let third = Store::new(&root.0, Some(Path::new("C:/b.pmx")));
        third.continue_from(&second, 0).unwrap();
        // Записки, указывающие друг на друга, список не зацикливают.
        second.continue_from(&third, 0).unwrap();
        assert_eq!(third.list().iter().map(|p| p.counts[3]).collect::<Vec<_>>(), [2, 3]);
    }

    #[test]
    fn old_points_thin_out_and_the_named_stay() {
        let root = Folder::new("prune");
        let store = Store::new(&root.0, Some(Path::new("C:/a.pmx")));
        for i in 0..40 {
            let kind = if i == 7 { Kind::Named } else { Kind::Timed };
            store.add(&model(i + 1), at(i as u64 * 5), kind, "", i).unwrap();
        }
        store.prune(15, u64::MAX);
        let kept: Vec<usize> = store.list().iter().map(|p| p.steps).collect();
        assert_eq!(kept.len(), 15);
        assert!(kept.contains(&0) && kept.contains(&7), "{kept:?}");
        assert!((32..40).all(|i| kept.contains(&i)), "недавнее остаётся подробным: {kept:?}");
        // Не влезает в место на диске: остаются человеческая и последняя.
        store.prune(15, 1);
        assert_eq!(store.list().iter().map(|p| p.steps).collect::<Vec<_>>(), [39]);
    }
}
