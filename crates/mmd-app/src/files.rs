//! Чтение файлов мимо окна: модели, аксессуары и проекты с вопросами о ненайденных моделях.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};

use eframe::egui;
use mmd_scene::{Asset, Missing, Opened, Project, Resolution, Vac};
use pmx_render::PrepareOptions;

use crate::cast::Ready;
use crate::fault::Kind;

/// Файл, сам проект и всё, что в нём надо показать.
pub type Loaded = (PathBuf, Opened, Vec<(u32, Ready)>);

pub enum Done {
    Model(Box<Ready>),
    /// Аксессуар и его место, если открыт `.vac`.
    Accessory(Box<Ready>, Option<Vac>),
    Project(Box<Loaded>),
    /// Текстуры и модели, которых не хватало для показа.
    Figures(Vec<(u32, Ready)>),
    /// Человек передумал.
    Cancelled,
}

/// Вопрос о файле, которого нет: ответ ждёт поток, читающий проект.
pub struct Question {
    pub missing: Missing,
    pub answer: Sender<Resolution>,
}

impl Question {
    /// MMD сообщает о потере и сразу открывает выбор файла: так у аксессуаров и у моделей проектов «0001».
    pub fn is_blunt(&self) -> bool {
        self.missing.accessory || self.missing.old.is_some()
    }
}

pub struct Job {
    /// Что читается: показывается в окне.
    pub title: String,
    /// Какого рода этот файл; у текстур его нет.
    pub file: Option<(Kind, PathBuf)>,
    pub result: Receiver<Result<Done, String>>,
    pub questions: Receiver<Question>,
}

fn job(title: String, ctx: &egui::Context, work: impl FnOnce(&Sender<Question>) -> Result<Done, String> + Send + 'static) -> Job {
    let (sender, result) = channel();
    let (ask, questions) = channel();
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        // Неудачный файл не должен оставлять окно в вечной загрузке.
        let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(&ask)));
        let _ = sender.send(done.unwrap_or_else(|_| Err(t!("загрузка прервалась из-за внутренней ошибки").to_owned())));
        ctx.request_repaint();
    });
    Job { title, file: None, result, questions }
}

pub fn name(path: &Path) -> String {
    path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned())
}

/// Модель PMD, в которой нет английских имён вовсе.
pub fn lacks_english(path: &Path) -> bool {
    let data = std::fs::read(path).ok().filter(|d| mmd_format::pmd::is_pmd(d));
    let pmd = data.and_then(|d| mmd_format::pmd::Pmd::from_bytes(&d).ok());
    pmd.is_some_and(|p| p.extensions.as_ref().is_none_or(|e| e.english.is_none()))
}

/// Прочитать модель или аксессуар.
pub fn read(path: PathBuf, accessory: bool, options: PrepareOptions, ctx: &egui::Context) -> Job {
    let file = Some((if accessory { Kind::Accessory } else { Kind::Model }, path.clone()));
    let job = job(name(&path), ctx, move |_| {
        let vac = if Vac::is(&path) { Some(Vac::read(&path)?) } else { None };
        let ready = Box::new(Ready::new(Asset::load(&path)?, &options));
        Ok(if accessory { Done::Accessory(ready, vac) } else { Done::Model(ready) })
    });
    Job { file, ..job }
}

/// Подготовить к показу уже прочитанные файлы: после отмены удаления или смены текстур.
pub fn prepare(assets: Vec<(u32, std::sync::Arc<Asset>)>, options: PrepareOptions, ctx: &egui::Context) -> Job {
    job(t!("текстуры").to_owned(), ctx, move |_| Ok(Done::Figures(all_ready(assets, &options))))
}

fn all_ready(assets: Vec<(u32, std::sync::Arc<Asset>)>, options: &PrepareOptions) -> Vec<(u32, Ready)> {
    assets.into_iter().map(|(id, asset)| (id, Ready::new(asset, options))).collect()
}

pub fn open_project(path: PathBuf, options: PrepareOptions, ctx: &egui::Context) -> Job {
    let wake = ctx.clone();
    let file = Some((Kind::Project, path.clone()));
    let job = job(name(&path), ctx, move |ask| {
        let data = std::fs::read(&path).map_err(|e| t!("не удалось прочитать файл: {}", e))?;
        let mut cancelled = false;
        let mut resolve = |missing: &Missing| {
            let (answer, reply) = channel();
            let asked = ask.send(Question { missing: missing.clone(), answer });
            wake.request_repaint();
            let resolution = asked.ok().and_then(|()| reply.recv().ok()).unwrap_or(Resolution::Cancel);
            cancelled |= matches!(resolution, Resolution::Cancel);
            resolution
        };
        let opened = Project::open(&data, Some(&path), &mut resolve);
        if cancelled {
            return Ok(Done::Cancelled);
        }
        let opened = opened?;
        let p = &opened.project;
        let models = p.models.iter().map(|m| (m.id, m.asset.clone()));
        let assets = models.chain(p.accessories.iter().map(|a| (a.id, a.asset.clone()))).collect();
        let ready = all_ready(assets, &options);
        Ok(Done::Project(Box::new((path, opened, ready))))
    });
    Job { file, ..job }
}
