//! Обновление программы из выпусков на GitHub.
//!
//! Проверка спрашивает у GitHub последний выпуск; о пользователе и моделях
//! наружу ничего не уходит. Архив принимается, только если совпали размер и
//! SHA-256, которые называет GitHub. Файлы подменяются так, чтобы при любой
//! ошибке осталась прежняя рабочая программа.

use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use sha2::{Digest, Sha256};

pub const EXE: &str = if cfg!(windows) { "sabi.exe" } else { "sabi" };
/// Сюда складывается прошлая версия: из неё можно вернуться, запустив её или скопировав обратно.
const PREVIOUS: &str = "Прежняя версия";
/// Распакованный, но ещё не поставленный выпуск.
const STAGED: &str = "Новая версия (ставится)";
/// Больше выпуск занять не может: дальше — ошибка или подмена.
const LIMIT: u64 = 300 << 20;

/// Откуда брать выпуски и какую папку обновлять.
#[derive(Clone, Debug, PartialEq)]
pub struct Source {
    pub api: String,
    /// «владелец/репозиторий».
    pub repo: String,
    pub folder: PathBuf,
}

impl Source {
    /// Настоящее место выпусков. `None` — в сборке не указан репозиторий или
    /// программа запущена не из папки выпуска.
    pub fn official() -> Option<Self> {
        let repo = env!("CARGO_PKG_REPOSITORY").strip_prefix("https://github.com/")?.trim_end_matches('/');
        // Сборка разработчика лежит среди файлов cargo: подменять её нечем и незачем.
        option_env!("PMX_BUILD")?;
        let folder = std::env::current_exe().ok()?.parent()?.to_owned();
        Some(Self { api: "https://api.github.com".into(), repo: repo.into(), folder })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version([u32; 3]);

impl Version {
    pub fn parse(text: &str) -> Option<Self> {
        let mut parts = text.trim().trim_start_matches('v').split('.').map(|part| part.parse().ok());
        let version = [parts.next()??, parts.next()??, parts.next()??];
        parts.next().is_none().then_some(Self(version))
    }
}

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let [a, b, c] = self.0;
        write!(f, "{a}.{b}.{c}")
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: Version,
    /// Что нового — как написано в выпуске.
    pub notes: String,
    /// Страница выпуска.
    pub page: String,
    pub size: u64,
    url: String,
    sha256: String,
}

fn get(url: &str, wait: Duration) -> Result<ureq::Body, ureq::Error> {
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(wait)).build().into();
    // GitHub требует назвать программу; больше о себе она ничего не говорит.
    Ok(agent.get(url).header("User-Agent", "sabi").call()?.into_body())
}

fn explain(error: ureq::Error) -> String {
    match error {
        ureq::Error::StatusCode(403 | 429) => "GitHub просит подождать: слишком много запросов с этого адреса".into(),
        ureq::Error::StatusCode(code) => format!("GitHub ответил ошибкой {code}"),
        other => format!("нет связи с GitHub: {other}"),
    }
}

/// Самый новый выпуск, если он новее `current`.
///
/// Из этого же места выходят и другие программы (`dance-v0.1.0`), поэтому смотрится весь список,
/// а не «последний выпуск»: своя метка — это `v` и три числа.
pub fn check(source: &Source, current: Version) -> Result<Option<Release>, String> {
    let url = format!("{}/repos/{}/releases?per_page=30", source.api, source.repo);
    let mut body = match get(&url, Duration::from_secs(20)) {
        Ok(body) => body,
        // Выпусков ещё нет.
        Err(ureq::Error::StatusCode(404)) => return Ok(None),
        Err(e) => return Err(explain(e)),
    };
    let text = body.read_to_string().map_err(explain)?;
    let releases: Vec<serde_json::Value> = serde_json::from_str(&text).map_err(|_| "GitHub прислал непонятный ответ".to_owned())?;
    let word = |value: &serde_json::Value, key: &str| value[key].as_str().unwrap_or_default().to_owned();
    let public = releases.iter().filter(|r| r["draft"] != true && r["prerelease"] != true);
    let ours = public.filter_map(|r| Some((Version::parse(&word(r, "tag_name"))?, r)));
    let Some((version, release)) = ours.max_by_key(|r| r.0).filter(|r| r.0 > current) else { return Ok(None) };
    let assets = release["assets"].as_array().map(Vec::as_slice).unwrap_or_default();
    // Выпуск, к которому архив ещё не приложен, — пока не выпуск.
    // Рядом лежит и sabi-cli: он другой программе не замена.
    let ours = |name: String| name.starts_with("Sabi") && name.ends_with(".zip");
    let Some(asset) = assets.iter().find(|a| ours(word(a, "name"))) else { return Ok(None) };
    Ok(Some(Release {
        version,
        notes: word(release, "body").replace('\r', ""),
        page: word(release, "html_url"),
        size: asset["size"].as_u64().unwrap_or(0),
        url: word(asset, "browser_download_url"),
        sha256: word(asset, "digest").trim_start_matches("sha256:").to_lowercase(),
    }))
}

/// Скачать архив выпуска и проверить, что он тот самый. `done` — сколько байт уже получено.
pub fn download(release: &Release, done: &AtomicU64, stop: &AtomicBool) -> Result<Vec<u8>, String> {
    if release.sha256.len() != 64 || release.size == 0 || release.size > LIMIT {
        return Err("GitHub не назвал контрольную сумму архива".into());
    }
    let body = get(&release.url, Duration::from_secs(30 * 60)).map_err(explain)?;
    let mut stream = body.into_with_config().limit(LIMIT).reader();
    let (mut bytes, mut part) = (Vec::with_capacity(release.size as usize), vec![0; 64 << 10]);
    loop {
        if stop.load(Ordering::Relaxed) {
            return Err("загрузка остановлена".into());
        }
        let count = stream.read(&mut part).map_err(|e| format!("загрузка оборвалась: {e}"))?;
        if count == 0 {
            break;
        }
        bytes.extend_from_slice(&part[..count]);
        done.store(bytes.len() as u64, Ordering::Relaxed);
    }
    let sum: String = Sha256::digest(&bytes).iter().map(|b| format!("{b:02x}")).collect();
    if bytes.len() as u64 != release.size || sum != release.sha256 {
        return Err("архив скачался с ошибкой: контрольная сумма не совпала".into());
    }
    Ok(bytes)
}

fn failed(what: &Path, error: &io::Error) -> String {
    format!("{}: {error}", what.display())
}

/// Стереть папку, которую завело обновление, если она есть.
fn clear(folder: &Path) -> Result<(), String> {
    if folder.exists() { fs::remove_dir_all(folder).map_err(|e| failed(folder, &e)) } else { Ok(()) }
}

/// Распаковать архив рядом с программой. Сама она пока не тронута.
pub fn stage(archive: &[u8], folder: &Path) -> Result<(), String> {
    let staged = folder.join(STAGED);
    clear(&staged)?;
    let files = mmd_format::zip::unpack(archive, &staged)?;
    // В архиве всё лежит в папке с номером версии: она снимается.
    let Some(root) = files.iter().find(|f| f.file_name().is_some_and(|n| n == EXE)).and_then(|f| f.parent()) else {
        clear(&staged)?;
        return Err(format!("в архиве выпуска нет файла {EXE}"));
    };
    fs::write(staged.join("папка.txt"), root.strip_prefix(&staged).unwrap_or(root).to_string_lossy().as_bytes())
        .map_err(|e| failed(&staged, &e))
}

/// Файлы папки относительно неё самой.
fn files(root: &Path) -> io::Result<Vec<PathBuf>> {
    let (mut found, mut folders) = (Vec::new(), vec![PathBuf::new()]);
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(root.join(&folder))? {
            let entry = entry?;
            let path = folder.join(entry.file_name());
            if entry.file_type()?.is_dir() { folders.push(path) } else { found.push(path) }
        }
    }
    Ok(found)
}

fn shift(from: &Path, to: &Path) -> Result<(), String> {
    if let Some(parent) = to.parent() {
        fs::create_dir_all(parent).map_err(|e| failed(parent, &e))?;
    }
    fs::rename(from, to).map_err(|e| failed(to, &e))
}

/// Поставить распакованный выпуск на место программы. Прежние файлы переезжают
/// в папку «Прежняя версия»; свои плагины и всё, чего в выпуске нет, остаётся.
/// Windows не даёт стереть запущенную программу, но переименовать её можно.
pub fn install(folder: &Path) -> Result<PathBuf, String> {
    let (staged, previous) = (folder.join(STAGED), folder.join(PREVIOUS));
    let note = staged.join("папка.txt");
    let root = staged.join(fs::read_to_string(&note).map_err(|e| failed(&note, &e))?);
    clear(&previous)?;
    let mut moved: Vec<(PathBuf, PathBuf)> = Vec::new();
    let mut swap = || {
        let mut step = |from: PathBuf, to: PathBuf| {
            shift(&from, &to)?;
            moved.push((from, to));
            Ok::<(), String>(())
        };
        for file in files(&root).map_err(|e| failed(&root, &e))? {
            // Своя записка обновления лежит вне папки версии, но архив мог быть и без неё.
            if root.join(&file) == note {
                continue;
            }
            let place = folder.join(&file);
            if place.exists() {
                step(place.clone(), previous.join(&file))?;
            }
            step(root.join(&file), place)?;
        }
        Ok(())
    };
    let result: Result<(), String> = swap();
    if let Err(e) = result {
        // Вернуть всё в обратном порядке: программа остаётся прежней.
        for (from, to) in moved.iter().rev() {
            let _ = fs::rename(to, from);
        }
        let _ = clear(&staged);
        return Err(e);
    }
    let _ = clear(&staged);
    Ok(folder.join(EXE))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::net::TcpListener;

    /// Ответить по одному разу на каждый путь: путь, код, тело.
    fn serve(answers: Vec<(&'static str, u16, Vec<u8>)>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for (path, code, body) in answers {
                let (mut stream, _) = listener.accept().unwrap();
                let mut request = Vec::new();
                while !request.ends_with(b"\r\n\r\n") {
                    let mut byte = [0];
                    stream.read_exact(&mut byte).unwrap();
                    request.push(byte[0]);
                }
                let request = String::from_utf8(request).unwrap();
                assert!(request.starts_with(&format!("GET {path} ")), "{request}");
                write!(stream, "HTTP/1.1 {code} -\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).unwrap();
                stream.write_all(&body).unwrap();
            }
        });
        address
    }

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("pmx-update-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn put(folder: &Path, file: &str, text: &str) {
        let path = folder.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn text(folder: &Path, file: &str) -> String {
        fs::read_to_string(folder.join(file)).unwrap_or_else(|_| "—".into())
    }

    fn answer(tag: &str, base: &str, sum: &str) -> Vec<u8> {
        serde_json::json!({
            "tag_name": tag, "body": "Новое\r\nи ещё", "html_url": "страница",
            "assets": [
                { "name": "исходники.txt", "size": 1, "browser_download_url": "нет" },
                { "name": "sabi-cli-9.zip", "size": 1, "browser_download_url": "нет" },
                { "name": "Sabi.zip", "size": 5, "browser_download_url": format!("{base}/archive"), "digest": format!("sha256:{sum}") },
            ],
        })
        .to_string()
        .into_bytes()
    }

    #[test]
    fn versions_are_compared_as_numbers() {
        let v = |text| Version::parse(text).unwrap();
        assert!(v("v0.10.0") > v("0.9.12") && v("1.0.0") > v("0.99.99") && v("0.5.0") == v("v0.5.0"));
        assert!(["", "v1.2", "1.2.3.4", "1.2.3-beta", "свежая"].iter().all(|text| Version::parse(text).is_none()));
        assert!(Version::parse(env!("CARGO_PKG_VERSION")).is_some());
    }

    #[test]
    fn a_newer_release_is_found_and_only_the_right_archive_is_taken() {
        let now = Version::parse("0.5.0").unwrap();
        let source = |api: String| Source { api, repo: "who/what".into(), folder: PathBuf::new() };
        let path = "/repos/who/what/releases?per_page=30";
        let sum = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824"; // «hello»
        let files = serve(vec![("/archive", 200, b"hello".to_vec()), ("/archive", 200, b"hellO".to_vec())]);
        let list = |tags: &[&str]| {
            let all: Vec<_> = tags.iter().map(|tag| String::from_utf8(answer(tag, &files, sum)).unwrap()).collect();
            format!("[{}]", all.join(",")).into_bytes()
        };
        let api = source(serve(vec![
            (path, 200, list(&["v0.5.0"])),
            (path, 200, list(&["dance-v0.9.0", "v0.5.1", "v0.6.0", "v0.5.0"])),
            (path, 404, Vec::new()),
            (path, 403, Vec::new()),
            (path, 200, b"<html>".to_vec()),
        ]));
        assert_eq!(check(&api, now), Ok(None), "та же версия — не новость");
        let release = check(&api, now).unwrap().unwrap();
        assert_eq!((release.version.to_string().as_str(), release.notes.as_str(), release.size), ("0.6.0", "Новое\nи ещё", 5));
        assert_eq!(check(&api, now), Ok(None), "выпусков ещё нет");
        assert!(check(&api, now).unwrap_err().contains("подождать"));
        assert!(check(&api, now).is_err());

        let (done, stop) = (AtomicU64::new(0), AtomicBool::new(false));
        assert_eq!(download(&release, &done, &stop).unwrap(), b"hello");
        assert_eq!(done.into_inner(), 5);
        let done = AtomicU64::new(0);
        assert!(download(&release, &done, &stop).unwrap_err().contains("контрольная сумма"), "подменённый архив не принят");
        let unsigned = Release { sha256: String::new(), ..release };
        assert!(download(&unsigned, &done, &stop).is_err());
    }

    #[test]
    fn files_are_swapped_and_a_failure_brings_the_old_ones_back() {
        let dir = folder("swap");
        let staged = |version: &str| {
            put(&dir, &format!("{STAGED}/PMX {version}/{EXE}"), version);
            put(&dir, &format!("{STAGED}/PMX {version}/plugins/а.rhai"), version);
            put(&dir, &format!("{STAGED}/PMX {version}/новый.txt"), version);
            put(&dir, &format!("{STAGED}/папка.txt"), &format!("PMX {version}"));
        };
        put(&dir, EXE, "1");
        put(&dir, "plugins/а.rhai", "1");
        put(&dir, "plugins/мой.rhai", "мой");
        staged("2");
        assert_eq!(install(&dir).unwrap(), dir.join(EXE));
        assert_eq!([EXE, "plugins/а.rhai", "новый.txt", "plugins/мой.rhai"].map(|f| text(&dir, f)), ["2", "2", "2", "мой"]);
        assert_eq!(text(&dir.join(PREVIOUS), EXE), "1");
        assert!(!dir.join(STAGED).exists());

        // Вместо файла стоит непустая папка: переставить её на место файла нельзя, а в «прежнюю» — можно.
        staged("3");
        fs::remove_file(dir.join("новый.txt")).unwrap();
        // Файл, открытый без права переименования, останавливает замену на полпути.
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            let held = fs::OpenOptions::new().read(true).share_mode(1).open(dir.join("plugins/а.rhai")).unwrap();
            assert!(install(&dir).is_err());
            assert_eq!([EXE, "plugins/а.rhai", "новый.txt"].map(|f| text(&dir, f)), ["2", "2", "—"]);
            drop(held);
            staged("3");
        }
        install(&dir).unwrap();
        assert_eq!([EXE, "новый.txt"].map(|f| text(&dir, f)), ["3", "3"]);
        assert_eq!(text(&dir.join(PREVIOUS), EXE), "2");
        assert!(install(&dir).is_err(), "ставить нечего");
        fs::remove_dir_all(&dir).unwrap();
    }

    /// Весь путь с настоящим GitHub: `SABI_UPDATE=папка` с копией прежней версии.
    #[test]
    fn an_older_copy_is_updated_from_github() {
        let Some(dir) = std::env::var_os("SABI_UPDATE").map(PathBuf::from) else { return };
        let repo = env!("CARGO_PKG_REPOSITORY").strip_prefix("https://github.com/").unwrap();
        let source = Source { api: "https://api.github.com".into(), repo: repo.into(), folder: dir.clone() };
        let found = check(&source, Version::parse("0.4.0").unwrap()).unwrap().expect("новее 0.4.0");
        assert!(check(&source, found.version).unwrap().is_none(), "новее последней ничего нет");
        let done = AtomicU64::new(0);
        let archive = download(&found, &done, &AtomicBool::new(false)).unwrap();
        assert_eq!(done.into_inner(), found.size);
        stage(&archive, &dir).unwrap();
        let exe = install(&dir).unwrap();
        assert!(exe.is_file() && dir.join(PREVIOUS).join(EXE).is_file());
    }

    /// Архив настоящего выпуска, если он собран: `PMX_RELEASE_ZIP=путь`.
    #[test]
    fn a_real_archive_is_unpacked() {
        let Some(zip) = std::env::var_os("PMX_RELEASE_ZIP") else { return };
        let dir = folder("real");
        stage(&fs::read(zip).unwrap(), &dir).unwrap();
        install(&dir).unwrap();
        assert!(fs::metadata(dir.join(EXE)).unwrap().len() > 1 << 20);
        assert!(dir.join("lang/en.txt").is_file() && dir.join("plugins/ПРОЧТИ.md").is_file());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn an_archive_without_the_program_is_refused() {
        let dir = folder("empty");
        // Пустой архив: только конец оглавления.
        let mut empty = b"PK\x05\x06".to_vec();
        empty.extend([0; 18]);
        assert!(stage(&empty, &dir).unwrap_err().contains(EXE));
        assert!(!dir.join(STAGED).exists());
        fs::remove_dir_all(&dir).unwrap();
    }
}
