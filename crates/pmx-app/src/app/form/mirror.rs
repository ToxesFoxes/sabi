//! «Отразить вершину»: окно с числом соседей и ходом расчёта, который идёт в фоне.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use pmx_doc::mirror_weights::mirror_near;

use super::tool::tool;
use super::*;

type Found = Option<Vec<(usize, pmx::Skinning)>>;

struct Job {
    done: Arc<AtomicUsize>,
    stop: Arc<AtomicBool>,
    total: usize,
    found: Receiver<Found>,
}

pub(in crate::app) struct Mirror {
    pub open: bool,
    /// По скольким ближайшим вершинам считать веса. Помнится до конца работы программы.
    count: i32,
    job: Option<Job>,
}

impl Default for Mirror {
    fn default() -> Self {
        Self { open: false, count: 1, job: None }
    }
}

impl App {
    pub(in crate::app) fn ask_mirror(&mut self) {
        self.form.mirror.open = true;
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
            f.group(7.0, 58.0, 249.0, 73.0, t!("Прогресс"));
            let (done, total) = progress.unwrap_or_default();
            let rect = f.at(17.0, 80.0, 166.0, 15.0);
            f.write(rect, &format!("{done}/{total}"), Align2::RIGHT_CENTER, 11.5);
            f.progress(19.0, 98.0, 164.0, 18.0, done as f32 / total.max(1) as f32);
            stop = f.press(189.0, 96.0, 56.0, 23.0, t!("Отмена"));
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
        let vertices = self.selected_vertices();
        let Some(model) = &self.model else { return };
        let count = self.form.mirror.count;
        if count <= 0 || vertices.is_empty() {
            return;
        }
        // Расчёту нужны только вершины и кости.
        let own = model.doc.pmx();
        let copy = Pmx { vertices: own.vertices.clone(), bones: own.bones.clone(), ..Pmx::default() };
        let (done, stop) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicBool::new(false)));
        let (sender, found) = channel();
        let total = vertices.len();
        self.form.mirror.job = Some(Job { done: done.clone(), stop: stop.clone(), total, found });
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
        self.form.mirror.job = None;
        // Отменённый расчёт оставляет окно открытым.
        let Some(found) = found else { return };
        self.form.mirror.open = false;
        if !found.is_empty() {
            self.edit("Отразить веса", Sections::VERTICES, |p| {
                for (v, skinning) in found {
                    p.vertices[v].skinning = skinning;
                }
            });
        }
    }
}
