//! Плагины. Два вида:
//!
//! - **сценарий** `имя.rhai` — программа на языке Rhai, которая читает и
//!   меняет модель через простые функции (см. `plugins/ПРОЧТИ.md`);
//! - **программа** `имя.plugin` — описание внешней программы на любом языке:
//!   редактор пишет модель во временный файл, запускает программу и читает
//!   файл обратно.
//!
//! Плагин работает с копией модели: ошибка в нём ничего не портит.

mod api;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use mmd_format::pmx::Pmx;
use pmx_doc::ops::List;

/// Параметр, который плагин спрашивает перед запуском.
#[derive(Clone, Debug, PartialEq)]
pub struct Parameter {
    pub name: String,
    pub title: String,
    pub value: Value,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Number(f32),
    Flag(bool),
    Text(String),
}

impl Value {
    fn parse(text: &str) -> Self {
        match text.trim() {
            "true" => Value::Flag(true),
            "false" => Value::Flag(false),
            text => text.parse().map_or_else(|_| Value::Text(text.trim_matches('"').to_owned()), Value::Number),
        }
    }

    fn text(&self) -> String {
        match self {
            Value::Number(v) => v.to_string(),
            Value::Flag(v) => v.to_string(),
            Value::Text(v) => v.clone(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Script,
    /// Команда и её аргументы: `{model}` заменяется путём к модели, `{имя}` — значением параметра.
    Program {
        command: String,
        arguments: Vec<String>,
    },
}

/// Описание плагина из его файла.
#[derive(Clone, Debug, PartialEq)]
pub struct Plugin {
    pub path: PathBuf,
    pub name: String,
    pub description: String,
    pub parameters: Vec<Parameter>,
    pub kind: Kind,
}

/// Прочитать описание. У сценария оно стоит в первых строках-пояснениях
/// (`// name: …`), у программы — это весь файл (`name = …`).
pub fn describe(path: &Path) -> Result<Plugin, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("не удалось прочитать {}: {e}", path.display()))?;
    let text = mmd_format::text::decode_any(&bytes);
    let script = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("rhai"));
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let mut plugin = Plugin { path: path.to_owned(), name: stem, description: String::new(), parameters: Vec::new(), kind: Kind::Script };
    let (mut command, mut arguments) = (String::new(), Vec::new());
    for line in text.lines() {
        let (line, mark) = match (script, line.trim().strip_prefix("//")) {
            (true, Some(rest)) => (rest.trim(), ':'),
            // Описание сценария кончается там, где начинается программа.
            (true, None) if line.trim().is_empty() => continue,
            (true, None) => break,
            (false, _) => (line.trim(), '='),
        };
        let Some((key, value)) = line.split_once(mark) else { continue };
        let value = value.trim();
        match key.trim() {
            "name" => plugin.name = value.to_owned(),
            "description" => plugin.description = value.to_owned(),
            // ask: высота = 1.5 "Высота, единиц"
            "ask" => {
                let Some((name, rest)) = value.split_once('=') else { continue };
                let (value, title) = match rest.trim().strip_suffix('"').and_then(|r| r.rsplit_once('"')) {
                    Some((value, title)) => (value, title.to_owned()),
                    None => (rest, name.trim().to_owned()),
                };
                plugin.parameters.push(Parameter { name: name.trim().to_owned(), title, value: Value::parse(value) });
            }
            "command" => command = value.to_owned(),
            "argument" => arguments.push(value.to_owned()),
            _ => {}
        }
    }
    if !script {
        if command.is_empty() {
            return Err(format!("{}: не указана программа (command = …)", path.display()));
        }
        plugin.kind = Kind::Program { command, arguments };
    }
    Ok(plugin)
}

/// Плагины из папки и её подпапок, по именам. Вторым значением — что не прочиталось.
pub fn discover(folder: &Path) -> (Vec<Plugin>, Vec<String>) {
    fn walk(folder: &Path, depth: usize, found: &mut Vec<Plugin>, problems: &mut Vec<String>) {
        for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                if depth < 3 {
                    walk(&path, depth + 1, found, problems);
                }
            } else if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("rhai") || e.eq_ignore_ascii_case("plugin")) {
                match describe(&path) {
                    Ok(plugin) => found.push(plugin),
                    Err(e) => problems.push(e),
                }
            }
        }
    }
    let (mut found, mut problems) = (Vec::new(), Vec::new());
    walk(folder, 0, &mut found, &mut problems);
    found.sort_by_key(|p| p.name.to_lowercase());
    (found, problems)
}

/// Что выбрано в редакторе. Вершины — отдельно: у них нет своего списка.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Selection {
    pub vertices: Vec<usize>,
    pub lists: BTreeMap<&'static str, Vec<usize>>,
}

/// Имена списков в сценариях.
pub const LISTS: [(List, &str); 8] = [
    (List::Textures, "textures"),
    (List::Materials, "materials"),
    (List::Bones, "bones"),
    (List::Morphs, "morphs"),
    (List::Frames, "frames"),
    (List::Bodies, "bodies"),
    (List::Joints, "joints"),
    (List::SoftBodies, "soft_bodies"),
];

/// Итог работы плагина.
#[derive(Clone, Debug, PartialEq)]
pub struct Outcome {
    pub pmx: Pmx,
    /// Выбор, если сценарий его менял.
    pub selection: Option<Selection>,
    /// То, что плагин напечатал.
    pub log: Vec<String>,
}

/// Запустить плагин. `cancel` прерывает его на ближайшем шаге.
pub fn run(plugin: &Plugin, pmx: Pmx, selection: Selection, folder: Option<&Path>, cancel: Arc<AtomicBool>) -> Result<Outcome, String> {
    match &plugin.kind {
        Kind::Script => {
            let bytes = std::fs::read(&plugin.path).map_err(|e| format!("не удалось прочитать сценарий: {e}"))?;
            run_script(&mmd_format::text::decode_any(&bytes), &plugin.parameters, pmx, selection, cancel)
        }
        Kind::Program { command, arguments } => run_program(plugin, command, arguments, &pmx, folder, &cancel),
    }
}

/// Выполнить текст сценария.
pub fn run_script(
    source: &str,
    parameters: &[Parameter],
    pmx: Pmx,
    selection: Selection,
    cancel: Arc<AtomicBool>,
) -> Result<Outcome, String> {
    api::run(source, parameters, pmx, selection, cancel)
}

fn run_program(
    plugin: &Plugin,
    command: &str,
    arguments: &[String],
    pmx: &Pmx,
    folder: Option<&Path>,
    cancel: &AtomicBool,
) -> Result<Outcome, String> {
    let bytes = pmx.to_bytes().map_err(|e| format!("модель не записывается: {e}"))?;
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    // Временный файл лежит рядом с моделью, если она сохранена: так программа найдёт текстуры.
    let place = folder.map_or_else(std::env::temp_dir, Path::to_owned);
    let file = place.join(format!("~плагин-{}-{stamp}.pmx", std::process::id()));
    let log = file.with_extension("log");
    std::fs::write(&file, bytes).map_err(|e| format!("не удалось записать временный файл: {e}"))?;
    let result = (|| {
        let fill = |text: &str| {
            let text = text.replace("{model}", &file.to_string_lossy());
            plugin.parameters.iter().fold(text, |text, p| text.replace(&format!("{{{}}}", p.name), &p.value.text()))
        };
        // Относительный путь к программе считается от папки плагина.
        let beside = plugin.path.parent().map(|p| p.join(command)).filter(|p| p.is_file());
        let output = std::fs::File::create(&log).map_err(|e| format!("не удалось создать журнал: {e}"))?;
        let errors = output.try_clone().map_err(|e| e.to_string())?;
        let mut process = std::process::Command::new(beside.as_deref().unwrap_or(Path::new(command)))
            .args(arguments.iter().map(|a| fill(a)))
            .current_dir(plugin.path.parent().unwrap_or(Path::new(".")))
            .stdin(std::process::Stdio::null())
            .stdout(output)
            .stderr(errors)
            .spawn()
            .map_err(|e| format!("не удалось запустить {command}: {e}"))?;
        let status = loop {
            if let Some(status) = process.try_wait().map_err(|e| e.to_string())? {
                break status;
            }
            if cancel.load(Ordering::Relaxed) {
                let _ = process.kill();
                let _ = process.wait();
                return Err("плагин остановлен".to_owned());
            }
            std::thread::sleep(std::time::Duration::from_millis(30));
        };
        let said = std::fs::read(&log).map(|b| mmd_format::text::decode_any(&b)).unwrap_or_default();
        let said: Vec<String> = said.lines().map(str::to_owned).collect();
        if !status.success() {
            let last = said.last().map(|l| format!(": {l}")).unwrap_or_default();
            return Err(format!("программа завершилась с ошибкой ({status}){last}"));
        }
        let pmx = Pmx::load(&file).map_err(|e| format!("модель после программы не читается: {e}"))?;
        Ok(Outcome { pmx, selection: None, log: said })
    })();
    let _ = std::fs::remove_file(&file);
    let _ = std::fs::remove_file(&log);
    result
}
