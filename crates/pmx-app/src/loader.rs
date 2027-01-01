//! Загрузка модели в фоновом потоке: чтение файла, проверка и подготовка
//! текстур идут мимо потока интерфейса, окно при этом не замирает.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use eframe::egui;
use mmd_format::pmx::{self, Issue, Pmx};
use pmx_render::{PrepareOptions, PreparedModel, prepare};

/// Всё, что получилось из файла модели.
pub struct Loaded {
    pub path: PathBuf,
    pub pmx: Pmx,
    pub prepared: PreparedModel,
    /// Странности самого файла, замеченные при чтении.
    pub read_warnings: Vec<String>,
    /// В каком формате модель лежала на диске: всё, кроме PMX, переведено в него.
    pub source_format: mmd_format::ModelFormat,
    /// Модель только что создана и на диске её ещё нет.
    pub fresh: bool,
    pub issues: Vec<Issue>,
    pub elapsed: Duration,
}

/// Чем кончилось открытие файла.
pub enum Outcome {
    Model(Box<Loaded>),
    /// В архиве несколько моделей: выбирает человек.
    Choice(Vec<PathBuf>),
}

pub struct Loading {
    pub path: PathBuf,
    pub result: Receiver<Result<Outcome, String>>,
}

/// Размер, который выбрали для файла .x: во сколько раз он больше записанного и растёт ли с ним контур.
#[derive(Clone, Copy, Debug)]
pub struct Size {
    pub factor: f32,
    pub edge: bool,
}

impl Size {
    fn apply(self, pmx: &mut Pmx) {
        if !self.factor.is_finite() || self.factor <= 0.0 {
            return;
        }
        // Чтение уже увеличило модель.
        pmx_doc::merge::transform(pmx, self.factor / mmd_format::xfile::ACCESSORY_SCALE, [0.0; 3]);
        if self.edge {
            pmx.materials.iter_mut().for_each(|m| m.edge_size *= self.factor);
        }
    }
}

/// С `plain` OBJ читается так, как его читал плагин старого редактора: без отражения.
pub fn start(path: PathBuf, options: PrepareOptions, plain: bool, size: Option<Size>, ctx: egui::Context) -> Loading {
    let (sender, result) = channel();
    let job_path = path.clone();
    std::thread::spawn(move || {
        let outcome = open(&job_path, &options, plain, size);
        let _ = sender.send(outcome);
        // Интерфейс перерисовывается только по событиям, поэтому его надо разбудить.
        ctx.request_repaint();
    });
    Loading { path, result }
}

fn open(path: &Path, options: &PrepareOptions, plain: bool, size: Option<Size>) -> Result<Outcome, String> {
    let extension = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    match extension.as_str() {
        "zip" => {
            let models = unpack(path)?;
            let [only] = models.as_slice() else { return Ok(Outcome::Choice(models)) };
            let mut loaded = load(only, options, plain, None)?;
            let folder = path.with_extension("");
            loaded.read_warnings.insert(0, t!("архив распакован в папку {}", folder.display()));
            Ok(Outcome::Model(Box::new(loaded)))
        }
        "rar" | "7z" => Err(t!("такие архивы программа не распаковывает: распакуйте его сами и откройте модель").to_owned()),
        _ => load(path, options, plain, size).map(|loaded| Outcome::Model(Box::new(loaded))),
    }
}

/// Распаковать архив в папку с его именем рядом с ним и найти в ней модели.
fn unpack(path: &Path) -> Result<Vec<PathBuf>, String> {
    let data = std::fs::read(path).map_err(|e| t!("не удалось прочитать файл: {}", e))?;
    let files = mmd_format::zip::unpack(&data, &path.with_extension(""))?;
    let of = |kinds: &[&str]| -> Vec<PathBuf> {
        let is = |f: &&PathBuf| f.extension().is_some_and(|e| kinds.iter().any(|k| e.eq_ignore_ascii_case(k)));
        files.iter().filter(is).cloned().collect()
    };
    // OBJ и X в архиве с моделью — обычно приложения к ней.
    let models = Some(of(&["pmx", "pmd"])).filter(|m| !m.is_empty()).unwrap_or_else(|| of(&["x", "obj", "fbx", "glb", "gltf", "vrm"]));
    if models.is_empty() { Err(t!("в архиве нет моделей").to_owned()) } else { Ok(models) }
}

/// Имя модели, если файл — запасная копия.
fn copy_of(path: &Path) -> Option<PathBuf> {
    let name = path.file_name()?.to_str()?.strip_suffix(".autosave.pmx")?;
    Some(path.with_file_name(format!("{name}.pmx")))
}

/// Прочитать модель; с `plain` OBJ берётся без отражения и без грани, у которой нет материала.
pub fn read(path: &Path, plain: bool) -> Result<mmd_format::OpenedModel, String> {
    if plain && path.extension().is_some_and(|e| e.eq_ignore_ascii_case("obj")) {
        let pmx = mmd_format::obj_plain::load(pmx_doc::merge::cleared(), path)?;
        return Ok(mmd_format::OpenedModel { pmx, format: mmd_format::ModelFormat::Obj, notes: Vec::new() });
    }
    mmd_format::open_model(path).map_err(|e| e.to_string())
}

fn load(path: &Path, options: &PrepareOptions, plain: bool, size: Option<Size>) -> Result<Loaded, String> {
    let started = Instant::now();
    let mmd_format::OpenedModel { mut pmx, format, notes } = read(path, plain)?;
    if let Some(size) = size.filter(|_| format == mmd_format::ModelFormat::X) {
        size.apply(&mut pmx);
    }
    let issues = pmx::check(&pmx);
    let base_dir = path.parent().unwrap_or(Path::new("."));
    let prepared = prepare(&pmx, base_dir, options);
    // Запасная копия открывается как новая модель: сохранять поверх неё нельзя,
    // её перепишет следующая.
    let copy = copy_of(path);
    Ok(Loaded {
        fresh: copy.is_some(),
        path: copy.unwrap_or_else(|| path.to_owned()),
        read_warnings: notes,
        source_format: format,
        pmx,
        prepared,
        issues,
        elapsed: started.elapsed(),
    })
}
