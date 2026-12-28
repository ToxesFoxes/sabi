//! Состав архива и его запись.

use std::io::BufWriter;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use mmd_format::zip::Writer;

use crate::gather::{Gather, Kind, Places};

/// Всё, что программа собрала для архива.
#[derive(Default)]
pub struct Draft {
    /// Имя сцены или модели: по нему называется архив.
    pub name: String,
    pub files: Gather,
    /// Файлы самой сцены — такие, какой она открыта сейчас. Имена — от папки сцены.
    pub scene: Vec<(String, Vec<u8>)>,
    /// Что программе не понравилось: ошибки эффектов, текстур, чтения.
    pub problems: Vec<String>,
}

/// То, что добавляет окно.
#[derive(Default)]
pub struct Extra {
    /// Название и версия программы.
    pub program: String,
    /// Рассказ человека.
    pub story: String,
    pub settings: serde_json::Value,
    /// Снимок окна в PNG.
    pub picture: Option<Vec<u8>>,
}

/// Что класть в архив. Журнал и список файлов кладутся всегда.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Picks {
    pub scene: bool,
    pub models: bool,
    pub effects: bool,
    pub media: bool,
    pub others: bool,
    pub picture: bool,
}

impl Default for Picks {
    fn default() -> Self {
        Self { scene: true, models: true, effects: true, media: true, others: true, picture: true }
    }
}

impl Picks {
    pub fn takes(&self, kind: Kind) -> bool {
        match kind {
            Kind::Model => self.models,
            Kind::Effect => self.effects,
            Kind::Media => self.media,
            Kind::Other => self.others,
        }
    }
}

/// Как далеко ушла запись; `stop` её прерывает.
#[derive(Default)]
pub(crate) struct Progress {
    pub done: AtomicU64,
    pub total: AtomicU64,
    pub stop: AtomicBool,
}

/// Убрать из настроек недавние файлы и папки: к ошибке они не относятся, а о человеке говорят.
fn modest(settings: &serde_json::Value, places: &Places) -> String {
    let mut settings = settings.clone();
    if let Some(map) = settings.as_object_mut() {
        for key in ["recent", "folders"] {
            map.remove(key);
        }
    }
    places.veil(&serde_json::to_string_pretty(&settings).unwrap_or_default())
}

fn report(draft: &Draft, extra: &Extra, picks: Picks, places: &Places) -> String {
    let mut text =
        format!("{}\n\nЧто случилось:\n{}\n", extra.program, if extra.story.trim().is_empty() { "—" } else { extra.story.trim() });
    let mut part = |title: &str, rows: Vec<String>| {
        if !rows.is_empty() {
            text += &format!("\n{title} ({}):\n{}\n", rows.len(), rows.join("\n"));
        }
    };
    let lost = |by_effects| {
        let who = |by: &str| if by.is_empty() { String::new() } else { format!("   ← {by}") };
        draft.files.lost(by_effects).map(|(path, by)| format!("{}{}", path.display(), who(by))).collect::<Vec<_>>()
    };
    part("Не нашлось", lost(false));
    part("Замечания программы", draft.problems.clone());
    let row = |taken: bool| {
        let items = draft.files.items.iter().filter(move |i| picks.takes(i.kind) == taken);
        items.map(|i| format!("{:>12}  scene/{}   ← {}", i.size, places.of(&i.path), i.path.display())).collect::<Vec<_>>()
    };
    part("В архиве", row(true));
    part("Не вложено по просьбе человека", row(false));
    part("Упомянуто в эффектах, но на диске нет (бывает и в исправных)", lost(true));
    places.veil(&text)
}

/// Записать архив. Пока он не готов, файл называется иначе: половина архива никого не обманет.
pub fn write(draft: &Draft, extra: &Extra, picks: Picks, path: &Path) -> Result<(), String> {
    write_with(draft, extra, picks, path, &Progress::default())
}

pub(crate) fn write_with(draft: &Draft, extra: &Extra, picks: Picks, path: &Path, progress: &Progress) -> Result<(), String> {
    let part = path.with_extension("zip.part");
    let done = fill(draft, extra, picks, &part, progress).and_then(|()| std::fs::rename(&part, path).map_err(|e| e.to_string()));
    if done.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    done
}

fn fill(draft: &Draft, extra: &Extra, picks: Picks, path: &Path, progress: &Progress) -> Result<(), String> {
    let show = |e: std::io::Error| e.to_string();
    let places = draft.files.places();
    let items: Vec<_> = draft.files.items.iter().filter(|i| picks.takes(i.kind)).collect();
    progress.total.store(items.iter().map(|i| i.size).sum(), Ordering::Relaxed);
    let mut zip = Writer::new(BufWriter::new(std::fs::File::create(path).map_err(show)?));
    // Файл мог исчезнуть или быть занят: из-за него одного архив не срывается.
    let mut lost = Vec::new();
    if picks.scene {
        for (name, data) in &draft.scene {
            zip.add(&format!("scene/{name}"), data).map_err(show)?;
        }
    }
    for item in items {
        let mut go = |n| {
            progress.done.fetch_add(n, Ordering::Relaxed);
            !progress.stop.load(Ordering::Relaxed)
        };
        let before = zip.written();
        match zip.copy(&format!("scene/{}", places.of(&item.path)), &item.path, &mut go) {
            Err(e) if zip.written() == before && !progress.stop.load(Ordering::Relaxed) => {
                lost.push(format!("{}: {e}", item.path.display()))
            }
            other => other.map_err(show)?,
        }
    }
    let mut text = report(draft, extra, picks, &places);
    if !lost.is_empty() {
        text += &places.veil(&format!("\nНе удалось прочитать:\n{}\n", lost.join("\n")));
    }
    // Блокнот узнаёт UTF-8 по метке в начале.
    let note = |text: &str| format!("\u{FEFF}{}", text.replace("\r\n", "\n").replace('\n', "\r\n")).into_bytes();
    zip.add("report.txt", &note(&text)).map_err(show)?;
    zip.add("log.txt", &note(&places.veil(&sabi_ui::crash::log()))).map_err(show)?;
    for report in sabi_ui::crash::reports().iter().take(3) {
        if let (Ok(bytes), Some(name)) = (std::fs::read(report), report.file_name()) {
            let text = places.veil(&String::from_utf8_lossy(&bytes));
            zip.add(&format!("reports/{}", name.to_string_lossy()), &note(&text)).map_err(show)?;
        }
    }
    zip.add("settings.json", modest(&extra.settings, &places).as_bytes()).map_err(show)?;
    if let Some(picture) = extra.picture.as_ref().filter(|_| picks.picture) {
        zip.add("window.png", picture).map_err(show)?;
    }
    zip.finish().map(drop).map_err(show)
}

#[cfg(test)]
mod tests {
    use super::*;
    use mmd_format::zip::{entries, read};

    #[test]
    fn the_archive_holds_what_was_picked() {
        let folder = std::env::temp_dir().join(format!("sabi-pack-{}", std::process::id()));
        std::fs::create_dir_all(folder.join("tex")).unwrap();
        for (name, text) in [("a.pmx", "модель"), ("tex/a.png", "картинка"), ("s.wav", "звук")] {
            std::fs::write(folder.join(name), text).unwrap();
        }
        let mut draft = Draft { name: "сцена".into(), scene: vec![("сцена.pmm".into(), b"pmm".to_vec())], ..Draft::default() };
        draft.files.file(&folder.join("a.pmx"), Kind::Model, "");
        draft.files.file(&folder.join("tex/a.png"), Kind::Model, "a.pmx");
        draft.files.file(&folder.join("tex/нет.png"), Kind::Model, "a.pmx");
        draft.files.file(&folder.join("запас.png"), Kind::Effect, "свет.fxsub");
        assert_eq!([false, true].map(|e| draft.files.lost(e).count()), [1, 1]);
        draft.files.file(&folder.join("s.wav"), Kind::Media, "");
        // Файл, пропавший перед самой записью, архива не срывает.
        std::fs::write(folder.join("gone.vmd"), "x").unwrap();
        draft.files.file(&folder.join("gone.vmd"), Kind::Other, "");
        std::fs::remove_file(folder.join("gone.vmd")).unwrap();
        draft.problems.push("эффект не собрался".into());
        let settings = serde_json::json!({ "recent": ["C:\\тайна.pmm"], "volume": 0.5 });
        let extra = Extra { program: "Проба 1.0".into(), story: "упало".into(), settings, picture: Some(vec![1, 2, 3]) };
        let path = folder.join("архив.zip");
        write(&draft, &extra, Picks { media: false, ..Picks::default() }, &path).unwrap();

        let data = std::fs::read(&path).unwrap();
        let all = entries(&data).unwrap();
        let names: Vec<_> = all.iter().map(|e| e.name.as_str()).collect();
        let disk = draft.files.places().of(&folder.join("a.pmx"));
        assert_eq!(names[..2], ["scene/сцена.pmm".to_owned(), format!("scene/{disk}")]);
        assert!(names.contains(&"window.png") && names.contains(&"log.txt") && !names.iter().any(|n| n.ends_with("s.wav")), "{names:?}");
        let text = |name: &str| String::from_utf8(read(&data, all.iter().find(|e| e.name == name).unwrap()).unwrap()).unwrap();
        let report = text("report.txt");
        for wanted in ["Проба 1.0", "упало", "нет.png   ← a.pmx", "эффект не собрался", "s.wav", "gone.vmd"]
        {
            assert!(report.contains(wanted), "{wanted}: {report}");
        }
        assert!(!text("settings.json").contains("тайна") && text("settings.json").contains("volume"));

        // Прерванная запись не оставляет ничего.
        let progress = Progress::default();
        progress.stop.store(true, Ordering::Relaxed);
        let other = folder.join("другой.zip");
        assert!(write_with(&draft, &extra, Picks::default(), &other, &progress).is_err());
        assert!(!other.exists() && !folder.join("другой.zip.part").exists());
        std::fs::remove_dir_all(folder).unwrap();
    }
}
