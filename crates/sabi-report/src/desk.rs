//! Окно архива: снимок программы, рассказ человека, что класть и сама запись.

use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use egui::{ProgressBar, ScrollArea, TextEdit, Ui, vec2};

use crate::gather::Kind;
use crate::pack::{Draft, Extra, Picks, Progress, write_with};

/// Из чего собирать архив.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    /// Из того, что открыто сейчас.
    Now,
    /// Из файла, на котором программа упала: открывать его снова нельзя.
    File(PathBuf),
}

type Shot = Arc<Mutex<Option<Vec<u8>>>>;

enum Stage {
    /// Прошлый запуск оборвался.
    Fallen(PathBuf),
    /// Ждём снимка окна: самого окна архива на нём быть не должно.
    Shot(Source, Shot, Instant),
    /// Пора собирать: программа отдаст сделанное через `give`.
    Wanted(Source, Shot),
    Ready(Box<Draft>, Shot),
    Writing(PathBuf, Arc<Progress>, Receiver<Result<(), String>>),
    Done(PathBuf),
    Failed(String),
}

#[derive(Default)]
pub struct Desk {
    stage: Option<Stage>,
    story: String,
    picks: Picks,
    /// Что открывали с тех пор, как открыта нынешняя сцена: и движения, и то, что не открылось.
    opened: Vec<PathBuf>,
}

/// Файл, который открывали последним перед падением.
/// Движение или эффект относятся к сцене, поэтому сцена и модель важнее.
fn last_opened(report: &str) -> Option<PathBuf> {
    let all = report.lines().rev().filter_map(|line| Some(PathBuf::from(line.split_once("] открыть ")?.1.trim())));
    let all: Vec<PathBuf> = all.filter(|p| p.is_file()).collect();
    let is = |path: &PathBuf, kinds: &[&str]| path.extension().is_some_and(|e| kinds.iter().any(|k| e.eq_ignore_ascii_case(k)));
    let main = all.iter().find(|p| is(p, &["pmm"])).or_else(|| all.iter().find(|p| is(p, &["pmx", "pmd", "x"])));
    main.or(all.first()).cloned()
}

fn megabytes(size: u64) -> String {
    t!("{} МБ", format!("{:.1}", size as f64 / f64::from(1 << 20)))
}

fn show_file(path: &Path) {
    #[cfg(windows)]
    let _ = std::process::Command::new("explorer").arg("/select,").arg(path).spawn();
    #[cfg(not(windows))]
    let _ = path;
}

impl Desk {
    /// Рассказать о прошлом запуске, который оборвался.
    pub fn fallen(&mut self, report: PathBuf) {
        self.stage = Some(Stage::Fallen(report));
    }

    pub fn opened(&mut self, path: &Path) {
        self.opened.retain(|p| p != path);
        self.opened.push(path.to_owned());
    }

    pub fn opened_files(&self) -> &[PathBuf] {
        &self.opened
    }

    /// Открыта другая сцена: прежние файлы к ней не относятся.
    pub fn forget(&mut self) {
        self.opened.clear();
    }

    pub fn is_open(&self) -> bool {
        self.stage.is_some()
    }

    /// Начать: сначала снимок окна, потом сбор.
    pub fn begin(&mut self, ctx: &egui::Context) {
        if self.stage.as_ref().is_some_and(|s| matches!(s, Stage::Writing(..))) {
            return;
        }
        let shot = Shot::default();
        let (place, wake) = (shot.clone(), ctx.clone());
        ctx.request_screenshot(move |image| {
            let [width, height] = image.resolution();
            let mut png = Vec::new();
            let encoder = image::codecs::png::PngEncoder::new(&mut png);
            let pixels: Vec<u8> = image.pixels().iter().flat_map(egui::Color32::to_array).collect();
            let done = image::ImageEncoder::write_image(encoder, &pixels, width as u32, height as u32, image::ExtendedColorType::Rgba8);
            if let (Ok(()), Ok(mut place)) = (done, place.lock()) {
                *place = Some(png);
            }
            wake.request_repaint();
        });
        ctx.request_repaint();
        self.stage = Some(Stage::Shot(Source::Now, shot, Instant::now()));
    }

    /// Из чего программе пора собрать архив.
    pub fn wants(&self) -> Option<Source> {
        match &self.stage {
            Some(Stage::Wanted(source, _)) => Some(source.clone()),
            _ => None,
        }
    }

    pub fn give(&mut self, draft: Draft) {
        if let Some(Stage::Wanted(_, shot)) = &self.stage {
            self.stage = Some(Stage::Ready(Box::new(draft), shot.clone()));
        }
    }

    /// Записать собранное в файл.
    pub fn save(&mut self, path: PathBuf, program: &str, settings: serde_json::Value, ctx: &egui::Context) {
        let Some(Stage::Ready(draft, shot)) = self.stage.take() else { return };
        let picture = shot.lock().ok().and_then(|s| s.clone());
        let extra = Extra { program: program.to_owned(), story: self.story.clone(), settings, picture };
        let progress = Arc::new(Progress::default());
        let (send, receive) = channel();
        let (own, seen, picks, wake) = (path.clone(), progress.clone(), self.picks, ctx.clone());
        std::thread::spawn(move || {
            let _ = send.send(write_with(&draft, &extra, picks, &own, &seen));
            wake.request_repaint();
        });
        self.stage = Some(Stage::Writing(path, progress, receive));
    }

    /// Нарисовать окно, если оно открыто.
    pub fn show(&mut self, ctx: &egui::Context, program: &str, settings: impl FnOnce() -> serde_json::Value) {
        match &self.stage {
            None | Some(Stage::Wanted(..)) => return,
            Some(Stage::Shot(source, shot, since)) => {
                // Свёрнутое окно снимка не даёт.
                if shot.lock().is_ok_and(|s| s.is_none()) && since.elapsed() < Duration::from_millis(700) {
                    ctx.request_repaint_after(Duration::from_millis(50));
                } else {
                    self.stage = Some(Stage::Wanted(source.clone(), shot.clone()));
                    ctx.request_repaint();
                }
                return;
            }
            Some(Stage::Writing(path, progress, result)) => {
                if let Ok(result) = result.try_recv() {
                    self.stage = match result {
                        Ok(()) => Some(Stage::Done(path.clone())),
                        Err(_) if progress.stop.load(Ordering::Relaxed) => None,
                        Err(e) => Some(Stage::Failed(e)),
                    };
                }
            }
            _ => {}
        }
        let Some(stage) = &mut self.stage else { return };
        let (story, picks) = (&mut self.story, &mut self.picks);
        let (mut open, mut next) = (true, Next::Stay);
        let title = if matches!(stage, Stage::Fallen(_)) {
            t!("Прошлый запуск оборвался")
        } else {
            t!("Архив для отладки")
        };
        egui::Window::new(title)
            .id(egui::Id::unique("архив для отладки"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(ctx.content_rect().center())
            .show(ctx, |ui| {
                ui.set_width(440.0);
                next = match stage {
                    Stage::Fallen(report) => fallen(ui, report),
                    Stage::Ready(draft, shot) => ready(ui, draft, story, picks, shot.lock().is_ok_and(|s| s.is_some())),
                    Stage::Writing(_, progress, _) => writing(ui, progress),
                    Stage::Done(path) => done(ui, path),
                    Stage::Failed(problem) => {
                        ui.label(t!("Не удалось записать архив: {}", problem));
                        if ui.button(t!("Закрыть")).clicked() { Next::Close } else { Next::Stay }
                    }
                    Stage::Shot(..) | Stage::Wanted(..) => Next::Stay,
                };
            });
        match next {
            Next::Stay if open => {}
            Next::Stay | Next::Close => {
                if let Some(Stage::Writing(_, progress, _)) = &self.stage {
                    progress.stop.store(true, Ordering::Relaxed);
                } else {
                    self.stage = None;
                }
            }
            Next::Gather(source) => {
                self.stage = Some(Stage::Wanted(source, Shot::default()));
                ctx.request_repaint();
            }
            Next::Save => {
                let Some(Stage::Ready(draft, _)) = &self.stage else { return };
                let name = format!("{} debug.zip", draft.name.trim());
                if let Some(path) = rfd::FileDialog::new().add_filter("ZIP", &["zip"]).set_file_name(name).save_file() {
                    self.save(path, program, settings(), ctx);
                }
            }
        }
    }
}

enum Next {
    Stay,
    Close,
    Save,
    Gather(Source),
}

fn fallen(ui: &mut Ui, report: &Path) -> Next {
    ui.label(t!("Программа закрылась из-за ошибки. Что она делала перед этим, записано в журнале. Соберите архив и пришлите его разработчику: по нему ошибку проще повторить и исправить."));
    ui.add_space(6.0);
    let mut next = Next::Stay;
    ui.horizontal(|ui| {
        if ui.button(t!("Собрать архив…")).clicked() {
            let text = std::fs::read(report).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
            next = Next::Gather(last_opened(&text).map_or(Source::Now, Source::File));
        }
        if ui.button(t!("Показать журнал")).clicked() {
            show_file(report);
        }
        if ui.button(t!("Закрыть")).clicked() {
            next = Next::Close;
        }
    });
    next
}

fn ready(ui: &mut Ui, draft: &Draft, story: &mut String, picks: &mut Picks, picture: bool) -> Next {
    let title = ui.label(t!("Что случилось и что вы делали перед этим:")).id;
    ui.add(TextEdit::multiline(story).desired_rows(3).desired_width(f32::INFINITY)).labelled_by(title);
    ui.add_space(6.0);
    ui.label(t!("Что положить в архив:"));
    if !draft.scene.is_empty() {
        ui.checkbox(&mut picks.scene, format!("{}: {}", t!("То, что открыто, с несохранёнными правками"), draft.name));
    }
    let files = &draft.files;
    let mut total = 0;
    for (kind, label, on) in [
        (Kind::Model, t!("Модели и текстуры"), &mut picks.models),
        (Kind::Effect, t!("Эффекты"), &mut picks.effects),
        (Kind::Media, t!("Звук, видео и фон"), &mut picks.media),
        (Kind::Other, t!("Движения и другие открытые файлы"), &mut picks.others),
    ] {
        let (count, size) = (files.count(kind), files.size(kind));
        if count > 0 {
            ui.checkbox(on, t!("{}: файлов {}, {}", label, count, megabytes(size)));
            total += if *on { size } else { 0 };
        }
    }
    if picture {
        ui.checkbox(&mut picks.picture, t!("Снимок окна программы"));
    }
    ui.weak(t!("Журнал, настройки и список файлов кладутся всегда. Имя пользователя Windows из путей убирается."));
    for (title, rows) in [
        (t!("Список файлов"), files.items.iter().filter(|i| picks.takes(i.kind)).map(|i| i.path.display().to_string()).collect::<Vec<_>>()),
        (t!("Не нашлось"), files.missing.iter().map(|(p, _)| p.display().to_string()).collect()),
    ] {
        if !rows.is_empty() {
            egui::CollapsingHeader::new(format!("{title} ({})", rows.len())).id_salt(title).show(ui, |ui| {
                let height = ui.text_style_height(&egui::TextStyle::Body);
                ScrollArea::both().max_height(140.0).auto_shrink([false, true]).show_rows(ui, height, rows.len(), |ui, range| {
                    for row in &rows[range] {
                        ui.add(egui::Label::new(row).extend());
                    }
                });
            });
        }
    }
    ui.add_space(6.0);
    ui.weak(t!(
        "Архив сохранится на диск, сама программа его никуда не отправляет. Если модели чужие, проверьте, разрешает ли автор их передавать."
    ));
    ui.add_space(6.0);
    let mut next = Next::Stay;
    ui.horizontal(|ui| {
        if ui.button(t!("Сохранить архив…")).clicked() {
            next = Next::Save;
        }
        if ui.button(t!("Закрыть")).clicked() {
            next = Next::Close;
        }
        ui.weak(t!("до сжатия: {}", megabytes(total)));
    });
    next
}

fn writing(ui: &mut Ui, progress: &Progress) -> Next {
    let [done, total] = [&progress.done, &progress.total].map(|v| v.load(Ordering::Relaxed));
    ui.add(ProgressBar::new(done as f32 / total.max(1) as f32).text(format!("{} / {}", megabytes(done), megabytes(total))));
    ui.ctx().request_repaint_after(Duration::from_millis(100));
    if ui.button(t!("Отмена")).clicked() { Next::Close } else { Next::Stay }
}

fn done(ui: &mut Ui, path: &Path) -> Next {
    ui.label(t!("Архив записан: {}", path.display()));
    if let Ok(meta) = path.metadata() {
        ui.weak(megabytes(meta.len()));
    }
    let mut next = Next::Stay;
    ui.allocate_ui(vec2(440.0, 24.0), |ui| {
        ui.horizontal(|ui| {
            if ui.button(t!("Показать файл")).clicked() {
                show_file(path);
            }
            if ui.button(t!("Закрыть")).clicked() {
                next = Next::Close;
            }
        });
    });
    next
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_that_was_opened_last_is_named() {
        let file = std::env::temp_dir().join(format!("sabi-last-{}.pmm", std::process::id()));
        std::fs::write(&file, "").unwrap();
        let effects = file.with_extension("emm");
        std::fs::write(&effects, "").unwrap();
        let text = format!(
            "Sabi\n[0.1] открыть C:\\нет.pmx\n[0.5] открыть {}\n[0.6] открыть {}\n[0.7] ошибка: x\n",
            file.display(),
            effects.display()
        );
        assert_eq!(last_opened(&text), Some(file.clone()));
        std::fs::remove_file(effects).unwrap();
        std::fs::remove_file(file).unwrap();
        assert_eq!((last_opened(&text), last_opened("")), (None, None));
    }
}
