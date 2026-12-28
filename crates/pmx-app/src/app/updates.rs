//! Окно обновления: нашлась новая версия — показать, что в ней, скачать и поставить.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, channel};

use super::*;
use crate::update::{self, Release, Source, Version};

enum News {
    /// Проверка закончилась. `true` — о ней просил человек, и ответ нужен любой.
    Checked(Result<Option<Release>, String>, bool),
    /// Архив скачан и распакован рядом с программой.
    Staged(Result<(), String>),
}

#[derive(Default)]
enum Stage {
    #[default]
    Quiet,
    Checking,
    Found,
    Loading {
        done: Arc<AtomicU64>,
        stop: Arc<AtomicBool>,
    },
    Ready,
    Failed(String),
}

#[derive(Default)]
pub(super) struct Updates {
    source: Option<Source>,
    release: Option<Release>,
    stage: Stage,
    shown: bool,
    news: Option<Receiver<News>>,
}

impl Updates {
    pub fn new(source: Option<Source>) -> Self {
        Self { source, ..Self::default() }
    }
}

fn current() -> Version {
    Version::parse(env!("CARGO_PKG_VERSION")).expect("номер версии проверен тестом")
}

impl App {
    /// Есть ли откуда обновляться: у сборки разработчика выпусков нет.
    pub(super) fn can_update(&self) -> bool {
        self.updates.source.is_some()
    }

    /// Спросить GitHub о новой версии. `asked` — об этом попросил человек.
    pub fn check_updates(&mut self, asked: bool, ctx: &egui::Context) {
        let Some(source) = self.updates.source.clone() else { return };
        if matches!(self.updates.stage, Stage::Found | Stage::Loading { .. } | Stage::Ready) {
            self.updates.shown = true;
            return;
        }
        let (send, news) = channel();
        self.updates.news = Some(news);
        self.updates.stage = Stage::Checking;
        self.updates.shown = asked;
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = send.send(News::Checked(update::check(&source, current()), asked));
            ctx.request_repaint();
        });
    }

    fn load_update(&mut self, ctx: &egui::Context) {
        let (Some(source), Some(release)) = (self.updates.source.clone(), self.updates.release.clone()) else { return };
        let (done, stop) = (Arc::new(AtomicU64::new(0)), Arc::new(AtomicBool::new(false)));
        self.updates.stage = Stage::Loading { done: done.clone(), stop: stop.clone() };
        let (send, news) = channel();
        self.updates.news = Some(news);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let staged = update::download(&release, &done, &stop).and_then(|archive| update::stage(&archive, &source.folder));
            let _ = send.send(News::Staged(staged));
            ctx.request_repaint();
        });
    }

    fn hear_updates(&mut self, ctx: &egui::Context) {
        let Some(news) = self.updates.news.as_ref().and_then(|news| news.try_recv().ok()) else { return };
        self.updates.news = None;
        match news {
            News::Checked(Ok(Some(release)), asked) => {
                // О версии, которую просили не предлагать, рассказываем, только если спросили.
                let skipped = !asked && self.settings.skipped_version == release.version.to_string();
                self.updates.stage = if skipped { Stage::Quiet } else { Stage::Found };
                self.updates.shown = !skipped;
                self.updates.release = Some(release);
            }
            News::Checked(Ok(None), asked) => {
                self.updates.stage = Stage::Quiet;
                self.updates.shown = false;
                if asked {
                    self.say(t!("У вас последняя версия: {}", current()));
                }
            }
            // Нет интернета — не повод отвлекать того, кто ни о чём не спрашивал.
            News::Checked(Err(_), false) => self.updates.stage = Stage::Quiet,
            News::Checked(Err(e), true) | News::Staged(Err(e)) => self.updates.stage = Stage::Failed(e),
            News::Staged(Ok(())) => {
                self.updates.stage = Stage::Ready;
                self.request(Pending::Update, ctx);
            }
        }
    }

    /// Поставить скачанное, запустить новую версию с той же моделью и закрыть эту.
    pub(super) fn finish_update(&mut self, ctx: &egui::Context) {
        let Some(source) = &self.updates.source else { return };
        // Точки возврата дописываются до того, как их папку откроет новая версия.
        self.timeline.finish();
        let model = self.document().and_then(Document::path).map(Path::to_owned);
        let started = update::install(&source.folder).and_then(|program| {
            let mut command = std::process::Command::new(&program);
            command.args(model).current_dir(&source.folder);
            command.spawn().map_err(|e| format!("{}: {e}", program.display()))
        });
        match started {
            Ok(_) => {
                self.close_allowed = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            Err(e) => self.updates.stage = Stage::Failed(e),
        }
    }

    pub(super) fn updates_ui(&mut self, ctx: &egui::Context) {
        self.hear_updates(ctx);
        if !self.updates.shown {
            return;
        }
        let (mut open, mut load, mut skip, mut later, mut retry, mut install) = (true, false, false, false, false, false);
        let release = self.updates.release.as_ref();
        let window = crate::pane::Window::new(t!("Обновление программы")).open(&mut open).collapsible(false).resizable(false);
        window.default_pos([460.0, 120.0]).default_width(440.0).show(ctx, |ui| {
            ui.set_width(440.0);
            if let (Some(release), false) = (release, matches!(self.updates.stage, Stage::Checking)) {
                ui.heading(t!("Вышла версия {}", release.version));
                ui.weak(t!("У вас {}. Загрузить нужно {} МБ.", current(), format!("{:.1}", release.size as f64 / (1 << 20) as f64)));
                ui.add_space(6.0);
                if !release.notes.is_empty() {
                    egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| ui.label(&release.notes));
                    ui.add_space(8.0);
                }
            }
            match &self.updates.stage {
                Stage::Checking => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(t!("Спрашиваю GitHub о новой версии…"));
                    });
                }
                Stage::Found => {
                    ui.horizontal(|ui| {
                        let button = egui::Button::new(t!("Обновить")).fill(ui.visuals().selection.bg_fill);
                        load = ui
                            .add(button)
                            .on_hover_text(t!("Скачать, поставить и перезапустить. Несохранённое программа предложит сохранить"))
                            .clicked();
                        later = ui.button(t!("Позже")).clicked();
                        skip = ui.button(t!("Пропустить эту версию")).clicked();
                    });
                }
                Stage::Loading { done, .. } => {
                    let (done, size) = (done.load(Ordering::Relaxed), release.map_or(1, |r| r.size.max(1)));
                    ui.add(egui::ProgressBar::new(done as f32 / size as f32).show_percentage());
                    later = ui.button(t!("Отмена")).clicked();
                    ctx.request_repaint_after(Duration::from_millis(100));
                }
                Stage::Ready => {
                    ui.label(t!("Всё скачано. Осталось перезапустить программу."));
                    install = ui.button(t!("Перезапустить")).clicked();
                }
                Stage::Failed(e) => {
                    ui.colored_label(ui.visuals().error_fg_color, t!("Обновить не вышло: {}", crate::i18n::dynamic(e)));
                    ui.weak(t!("Программа осталась прежней."));
                    ui.horizontal(|ui| {
                        retry = ui.button(t!("Ещё раз")).clicked();
                        if let Some(release) = release {
                            ui.hyperlink_to(t!("Скачать самому"), &release.page);
                        }
                    });
                }
                Stage::Quiet => {}
            }
        });
        if load {
            self.load_update(ctx);
        }
        if install {
            self.request(Pending::Update, ctx);
        }
        if retry {
            self.updates.stage = Stage::Quiet;
            self.check_updates(true, ctx);
        }
        if skip && let Some(release) = &self.updates.release {
            self.settings.skipped_version = release.version.to_string();
            self.store_settings();
        }
        if skip || later || !open {
            // Закрытое окно останавливает и загрузку: молча она продолжаться не должна.
            if let Stage::Loading { stop, .. } = &self.updates.stage {
                stop.store(true, Ordering::Relaxed);
                self.updates.news = None;
                self.updates.stage = Stage::Found;
            }
            self.updates.shown = false;
        }
    }
}
