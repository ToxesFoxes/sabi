//! «Отразить вершину»: окно с числом соседей и ходом расчёта, который идёт в фоне.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use pmx_doc::mirror_weights::mirror_near;

use super::tool::tool;
use super::*;

type Found = Option<Vec<(usize, pmx::Skinning)>>;

struct Job {
    /// Модель, для которой считают, и сколько в ней вершин.
    model: (u64, usize),
    done: Arc<AtomicUsize>,
    stop: Arc<AtomicBool>,
    total: usize,
    found: Receiver<Found>,
}

pub(in crate::app) struct Mirror {
    pub open: bool,
    /// Вершины, выбранные при открытии окна.
    vertices: Vec<usize>,
    /// По скольким ближайшим вершинам считать веса.
    count: i32,
    /// Число последнего законченного расчёта: с ним окно открывается снова.
    last: i32,
    /// Рамка хода доступна: сразу после открытия и пока идёт расчёт.
    live: bool,
    job: Option<Job>,
}

impl Default for Mirror {
    fn default() -> Self {
        Self { open: false, vertices: Vec::new(), count: 1, last: 1, live: true, job: None }
    }
}

impl App {
    pub(in crate::app) fn ask_mirror(&mut self) {
        let vertices = self.selected_vertices();
        let state = &mut self.form.mirror;
        if !vertices.is_empty() && !state.open {
            (state.open, state.live, state.vertices, state.count) = (true, true, vertices, state.last);
        }
    }

    pub(in crate::app) fn mirror_ui(&mut self, ctx: &egui::Context) {
        if !self.form.mirror.open {
            return;
        }
        let state = &mut self.form.mirror;
        let (mut open, mut start, mut stop) = (true, false, false);
        tool(ctx, t!("Обработка зеркального отображения веса"), vec2(264.0, 143.0), &mut open, |f| {
            let progress = state.job.as_ref().map(|j| (j.done.load(Ordering::Relaxed), j.total));
            f.when(progress.is_none(), |f| {
                f.label(13.0, 26.0, 68.0, t!("Вершин"));
                if let Some(v) = f.int(t!("Число соседей"), 84.0, 23.0, 64.0, state.count) {
                    state.count = v;
                }
                start = f.press(174.0, 21.0, 65.0, 23.0, t!("Пуск"));
            });
            f.when(state.live, |f| {
                f.group(7.0, 58.0, 249.0, 73.0, t!("Прогресс"));
                let (done, total) = progress.unwrap_or_default();
                let rect = f.at(17.0, 80.0, 166.0, 15.0);
                let text = if progress.is_some() { format!("{done} / {total}") } else { "0/0".to_owned() };
                f.write(rect, &text, Align2::RIGHT_CENTER, 11.5);
                f.progress(19.0, 98.0, 164.0, 18.0, done as f32 / total.max(1) as f32);
                stop = f.press(189.0, 96.0, 56.0, 23.0, t!("Отмена"));
            });
        });
        // Пока идёт расчёт, окно не закрывается: сначала его отменяют.
        state.open = open || state.job.is_some();
        if stop && let Some(job) = &state.job {
            job.stop.store(true, Ordering::Relaxed);
        }
        if start {
            self.start_mirror();
        }
        self.take_mirrored(ctx);
    }

    fn start_mirror(&mut self) {
        let Some(model) = &self.model else { return };
        let (vertices, count) = (self.form.mirror.vertices.clone(), self.form.mirror.count);
        if count <= 0 || vertices.is_empty() {
            return;
        }
        // Расчёту нужны только вершины и кости.
        let own = model.doc.pmx();
        let copy = Pmx { vertices: own.vertices.clone(), bones: own.bones.clone(), ..Pmx::default() };
        let (done, stop) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicBool::new(false)));
        let (sender, found) = channel();
        let total = vertices.len();
        let model = (model.serial, own.vertices.len());
        self.form.mirror.live = true;
        self.form.mirror.job = Some(Job { model, done: done.clone(), stop: stop.clone(), total, found });
        std::thread::spawn(move || {
            let step = |n| {
                done.store(n, Ordering::Relaxed);
                !stop.load(Ordering::Relaxed)
            };
            // Окно могли закрыть вместе с программой: отдавать уже некому.
            let _ = sender.send(mirror_near(&copy, &vertices, count as usize, step));
        });
    }

    fn take_mirrored(&mut self, ctx: &egui::Context) {
        let Some(job) = &self.form.mirror.job else { return };
        let found = match job.found.try_recv() {
            Ok(found) => found,
            Err(TryRecvError::Empty) => return ctx.request_repaint_after(Duration::from_millis(50)),
            Err(TryRecvError::Disconnected) => None,
        };
        let asked = job.model;
        (self.form.mirror.job, self.form.mirror.live) = (None, false);
        // Отменённый расчёт оставляет окно открытым.
        let Some(found) = found else { return };
        (self.form.mirror.open, self.form.mirror.last) = (false, self.form.mirror.count);
        // Веса, посчитанные для другой модели, этой не подходят.
        let same = self.model.as_ref().is_some_and(|m| (m.serial, m.doc.pmx().vertices.len()) == asked);
        if same && !found.is_empty() {
            self.edit("Отразить веса", Sections::VERTICES, |p| {
                for (v, skinning) in found {
                    p.vertices[v].skinning = skinning;
                }
            });
        }
    }
}
