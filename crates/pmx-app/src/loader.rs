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
    /// Модель лежала на диске в старом формате PMD и переведена в PMX.
    pub from_pmd: bool,
    /// Модель только что создана и на диске её ещё нет.
    pub fresh: bool,
    pub issues: Vec<Issue>,
    pub elapsed: Duration,
}

pub struct Loading {
    pub path: PathBuf,
    pub result: Receiver<Result<Loaded, String>>,
}

pub fn start(path: PathBuf, options: PrepareOptions, ctx: egui::Context) -> Loading {
    let (sender, result) = channel();
    let job_path = path.clone();
    std::thread::spawn(move || {
        let outcome = load(&job_path, &options);
        let _ = sender.send(outcome);
        // Интерфейс перерисовывается только по событиям, поэтому его надо разбудить.
        ctx.request_repaint();
    });
    Loading { path, result }
}

fn load(path: &Path, options: &PrepareOptions) -> Result<Loaded, String> {
    let started = Instant::now();
    let mmd_format::OpenedModel { pmx, format, notes } = mmd_format::open_model(path).map_err(|e| e.to_string())?;
    let issues = pmx::check(&pmx);
    let base_dir = path.parent().unwrap_or(Path::new("."));
    let prepared = prepare(&pmx, base_dir, options);
    Ok(Loaded {
        path: path.to_owned(),
        read_warnings: notes,
        from_pmd: format == mmd_format::ModelFormat::Pmd,
        fresh: false,
        pmx,
        prepared,
        issues,
        elapsed: started.elapsed(),
    })
}
