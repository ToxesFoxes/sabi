//! История изменений: шаги этого сеанса, к любому из которых можно перейти,
//! и точки возврата на диске, которые остаются и после закрытия программы.

use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::SystemTime;

use egui::{Align, Layout};
use pmx_doc::points::{self, Kind, Point, Store};
use pmx_doc::{Step, Touched};

use super::*;
use crate::{clock, props};

/// Сколько точек хранится у одной модели.
const POINTS: usize = 60;
/// С какого числа отменённых шагов их потеря записывается точкой.
const BRANCH: usize = 3;

/// Ширина столбца времени: в него входит и дата с годом.
const TIME: f32 = 116.0;

type Job = Box<dyn FnOnce() + Send>;

/// Поток, который пишет точки по очереди. Закрытие программы дожидается его.
struct Worker {
    jobs: Option<Sender<Job>>,
    thread: Option<JoinHandle<()>>,
}

impl Worker {
    fn start() -> Self {
        let (jobs, queue) = channel::<Job>();
        let thread = std::thread::spawn(move || queue.into_iter().for_each(|job| job()));
        Self { jobs: Some(jobs), thread: Some(thread) }
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.jobs = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Что поток нашёл на диске.
#[derive(Default)]
struct Found {
    store: Option<Store>,
    /// От старых к новым.
    points: Vec<Point>,
    problem: Option<String>,
}

pub(super) struct Timeline {
    pub shown: bool,
    /// Точки открытой модели; `None` — на диск ничего не пишется.
    store: Option<Store>,
    opened: SystemTime,
    /// Модель, какой её открыли, уже записана.
    opened_kept: bool,
    kept_at: Instant,
    kept_revision: u64,
    worker: Option<Worker>,
    found: Arc<Mutex<Found>>,
    name: String,
    /// Точка, которую щёлкнули удалить: второй щелчок подтверждает.
    doomed: Option<PathBuf>,
}

impl Default for Timeline {
    fn default() -> Self {
        Self {
            shown: false,
            store: None,
            opened: SystemTime::now(),
            opened_kept: false,
            kept_at: Instant::now(),
            kept_revision: 0,
            worker: None,
            found: Arc::default(),
            name: String::new(),
            doomed: None,
        }
    }
}

impl Timeline {
    fn send(&mut self, job: impl FnOnce() + Send + 'static) {
        let worker = self.worker.get_or_insert_with(Worker::start);
        if let Some(jobs) = &worker.jobs {
            let _ = jobs.send(Box::new(job));
        }
    }

    /// Дождаться, пока всё начатое запишется.
    pub(super) fn finish(&mut self) {
        self.worker = None;
    }

    /// Перечитать список точек.
    fn refresh(&mut self) {
        let Some(store) = self.store.clone() else { return };
        let found = self.found.clone();
        self.send(move || {
            let points = store.list();
            let mut found = found.lock().unwrap_or_else(PoisonError::into_inner);
            *found = Found { store: Some(store), points, problem: found.problem.take() };
        });
    }
}

/// «рука и ещё 3» — что изменил шаг.
fn touched(touched: &Touched) -> String {
    match (touched.name.is_empty(), touched.count) {
        (_, 0) => String::new(),
        (true, count) => t!("вершин: {}", panels::grouped(count)),
        (false, 1) => touched.name.clone(),
        (false, count) => t!("{} и ещё {}", touched.name, panels::grouped(count - 1)),
    }
}

fn kind_name(kind: Kind) -> &'static str {
    match kind {
        Kind::Opened => t!("При открытии"),
        Kind::Saved => t!("Сохранение"),
        Kind::Timed => t!("По времени"),
        Kind::Branch => t!("Отменённые правки"),
        Kind::Discarded => t!("Закрыта без сохранения"),
        Kind::Named => t!("Моя точка"),
    }
}

/// Чем точка отличается от нынешней модели: «кости 120 → 124».
fn difference(then: [usize; 7], now: [usize; 7]) -> String {
    let names = [t!("вершины"), t!("треугольники"), t!("материалы"), t!("кости"), t!("морфы"), t!("тела"), t!("соединения")];
    let lines = names.iter().zip(then.iter().zip(now)).filter(|(_, (then, now))| *then != now);
    let lines: Vec<String> =
        lines.map(|(name, (then, now))| format!("{name}: {} → {}", panels::grouped(now), panels::grouped(*then))).collect();
    if lines.is_empty() { t!("Число объектов то же, что сейчас.").to_owned() } else { lines.join("\n") }
}

/// Строка списка во всю ширину: время, название и подробность справа.
fn row(ui: &mut egui::Ui, chosen: bool, dim: bool, time: &str, title: &str, detail: &str) -> egui::Response {
    let height = ui.spacing().interact_size.y;
    let (rect, response) = ui.allocate_exact_size(egui::vec2(ui.available_width(), height), egui::Sense::click());
    let visuals = ui.style().interact_selectable(&response, chosen);
    if chosen || response.hovered() || response.has_focus() {
        ui.painter().rect_filled(rect, visuals.corner_radius, visuals.weak_bg_fill);
    }
    let weak = if chosen { visuals.text_color() } else { ui.visuals().weak_text_color() };
    let strong = if dim { weak } else { visuals.text_color() };
    // Лишнее обрезается многоточием; подробность уступает место названию.
    let text = |text: &str, color, width: f32| {
        let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), egui::TextStyle::Body.resolve(ui.style()), color);
        job.wrap = egui::text::TextWrapping::truncate_at_width(width.max(0.0));
        ui.fonts_mut(|f| f.layout_job(job))
    };
    let put = |x: f32, galley: Arc<egui::Galley>| {
        ui.painter().galley(egui::pos2(x, rect.center().y - galley.size().y * 0.5), galley, weak);
    };
    let (left, right) = (rect.left() + 6.0 + TIME, rect.right() - 6.0);
    put(rect.left() + 6.0, text(time, weak, TIME - 6.0));
    let title_galley = text(title, strong, right - left);
    let detail_galley = text(detail, weak, right - left - title_galley.size().x - 12.0);
    put(left, title_galley);
    if !detail.is_empty() {
        put(right - detail_galley.size().x, detail_galley);
    }
    let name = format!("{title} {detail}");
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, chosen, name.trim_end()));
    response
}

impl App {
    fn points_root(&self) -> Option<PathBuf> {
        let folder = self.settings_path.as_ref()?.parent()?.join("history");
        (self.settings.points_megabytes > 0).then_some(folder)
    }

    /// Где лежат точки открытой модели. Новая, ещё не сохранённая, пишется в общую папку.
    fn find_store(&self) -> Option<Store> {
        let (root, model) = (self.points_root()?, self.model.as_ref()?);
        let file = model.doc.path().or_else(|| (!model.fresh).then_some(model.source.as_path()));
        Some(Store::new(&root, file))
    }

    /// Открыта другая модель: шаги и точки теперь её.
    pub(super) fn begin_timeline(&mut self) {
        let old = std::mem::take(&mut self.timeline);
        self.timeline = Timeline { shown: old.shown, worker: old.worker, store: self.find_store(), ..Timeline::default() };
        if self.timeline.store.is_some()
            && let Some(model) = &mut self.model
        {
            model.doc.keep_branches(BRANCH);
        }
        if self.timeline.shown {
            self.timeline.refresh();
        }
    }

    fn write_point(&mut self, pmx: Pmx, at: SystemTime, kind: Kind, note: String, steps: usize) {
        let Some(store) = self.timeline.store.clone() else { return };
        let found = self.timeline.found.clone();
        let space = u64::from(self.settings.points_megabytes) << 20;
        if space == 0 {
            // Точки выключили при открытой модели: прежние остаются как есть.
            return;
        }
        self.timeline.send(move || {
            let added = store.add(&pmx, at, kind, &note, steps);
            store.prune(POINTS, space);
            let points = store.list();
            let problem = added.err().map(|e| e.to_string());
            *found.lock().unwrap_or_else(PoisonError::into_inner) = Found { store: Some(store), points, problem };
        });
    }

    /// Записать нынешнюю модель точкой возврата.
    pub(super) fn keep_point(&mut self, kind: Kind, note: Option<String>) {
        self.keep_opened();
        let Some(model) = &self.model else { return };
        let note = note.or_else(|| model.doc.undo_label().map(str::to_owned)).unwrap_or_default();
        let (pmx, steps, revision) = (model.doc.pmx().clone(), model.doc.undo_steps() + model.doc.forgotten_steps(), model.doc.revision());
        self.timeline.kept_revision = revision;
        self.timeline.kept_at = Instant::now();
        self.write_point(pmx, SystemTime::now(), kind, note, steps);
    }

    /// Перед первой правкой записать модель, какой её открыли. Просто посмотренные модели места не занимают.
    fn keep_opened(&mut self) {
        let Some(doc) = self.model.as_ref().map(|m| &m.doc).filter(|d| d.undo_steps() > 0) else { return };
        if self.timeline.store.is_none() || std::mem::replace(&mut self.timeline.opened_kept, true) {
            return;
        }
        let (first, at) = (doc.first_state(), self.timeline.opened);
        self.timeline.kept_at = Instant::now();
        self.write_point(first, at, Kind::Opened, String::new(), 0);
    }

    /// Модель записана в файл; у нового имени своя папка точек, но прежние видны и под ним.
    pub(super) fn point_saved(&mut self) {
        // Точка об открытии относится ещё к прежнему имени.
        self.keep_opened();
        let (before, now) = (self.timeline.store.clone(), self.find_store());
        if let (Some(before), Some(now)) = (before, now.clone())
            && before != now
        {
            // В папке новых моделей лежат точки и других: чужие не берутся.
            let new = Some(&before) == self.points_root().map(|root| Store::new(&root, None)).as_ref();
            let since = if new { points::millis(self.timeline.opened) } else { 0 };
            self.timeline.send(move || drop(now.continue_from(&before, since)));
        }
        self.timeline.store = now;
        self.keep_point(Kind::Saved, None);
    }

    /// Каждый кадр: записать то, чему пришло время.
    pub(super) fn track_timeline(&mut self, ctx: &egui::Context) {
        if self.timeline.store.is_none() {
            return;
        }
        self.keep_opened();
        let Some(model) = &mut self.model else { return };
        if let Some(branch) = model.doc.take_branch() {
            self.write_point(branch.pmx, SystemTime::now(), Kind::Branch, branch.label, branch.steps);
            return;
        }
        let every = Duration::from_secs(u64::from(self.settings.points_minutes) * 60);
        if every.is_zero() || !model.doc.is_dirty() || model.doc.revision() == self.timeline.kept_revision {
            return;
        }
        let left = every.saturating_sub(self.timeline.kept_at.elapsed());
        if !left.is_zero() {
            // Без движения мыши кадров нет, а время идёт.
            ctx.request_repaint_after(left);
        } else if !ctx.input(|i| i.pointer.any_down()) {
            self.keep_point(Kind::Timed, None);
        }
    }

    pub(super) fn show_timeline(&mut self) {
        let panel = self.show_panel("history");
        self.timeline.shown = !panel && !self.timeline.shown;
        self.timeline.doomed = None;
        if self.timeline.shown || panel {
            // Выключенные точки могли включить уже после открытия модели.
            if self.timeline.store.is_none() {
                self.timeline.store = self.find_store();
            }
            self.timeline.refresh();
        }
    }

    /// Перейти к состоянию модели после `steps` шагов.
    pub fn go_to_step(&mut self, steps: usize) {
        // У позы своя история; выход из режима её сохраняет.
        if self.is_posing() {
            self.clear_motion();
        }
        let Some(model) = &mut self.model else { return };
        let forward = steps > model.doc.undo_steps();
        if model.doc.go_to(steps) {
            self.guest_undone(forward);
        }
    }

    /// Вернуть модель из точки на диске. Это обычный шаг: его можно отменить.
    pub fn restore_point(&mut self, point: &Point) {
        let pmx = match point.load() {
            Ok(pmx) => pmx,
            Err(e) => {
                self.error = Some(t!("Точка не читается: {}", crate::i18n::dynamic(&e)));
                return;
            }
        };
        if self.is_posing() {
            self.clear_motion();
        }
        if self.document().is_some_and(|d| d.is_dirty() && d.revision() != self.timeline.kept_revision) {
            self.keep_point(Kind::Branch, None);
        }
        self.edit("Вернуть точку", Sections::ALL, |p| *p = pmx);
        self.say(t!("Модель возвращена к точке. Передумали — Ctrl+Z"));
    }

    /// Точки открытой модели от старых к новым — те, что уже прочитаны с диска.
    pub fn restore_points(&self) -> Vec<Point> {
        let found = self.timeline.found.lock().unwrap_or_else(PoisonError::into_inner);
        if found.store == self.timeline.store { found.points.clone() } else { Vec::new() }
    }

    /// Дождаться записи точек.
    pub fn finish_points(&mut self) {
        self.timeline.finish();
    }

    pub(super) fn timeline_ui(&mut self, ctx: &egui::Context) {
        if self.model.is_none() || !self.timeline.shown {
            return;
        }
        let mut open = true;
        let window = crate::pane::Window::new(t!("История изменений")).open(&mut open).collapsible(true).resizable(true);
        window.default_pos([330.0, 110.0]).default_size([430.0, 520.0]).show(ctx, |ui| self.timeline_body(ui));
        self.timeline.shown &= open;
    }

    /// История без окна, в котором она стоит.
    pub(super) fn timeline_body(&mut self, ui: &mut egui::Ui) {
        let Some(model) = self.model.as_ref() else { return };
        let now = points::millis(SystemTime::now());
        let (mut step_to, mut restore, mut remove, mut keep) = (None, None, None, false);
        let (steps, current) = (model.doc.steps().collect::<Vec<Step>>(), model.doc.undo_steps());
        let counts = points::counts(model.doc.pmx());
        let stored = self.restore_points();
        let problem = self.timeline.found.lock().unwrap_or_else(PoisonError::into_inner).problem.clone();
        let on_disk = self.timeline.store.is_some() && self.settings.points_megabytes > 0;
        let (name, doomed) = (&mut self.timeline.name, &mut self.timeline.doomed);
        ui.scope(|ui| {
            if on_disk {
                ui.horizontal(|ui| {
                    let button = egui::Button::new(t!("Поставить точку"));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        keep = ui.add(button).on_hover_text(t!("Записать модель на диск под этим именем, не трогая её файл")).clicked();
                        let field = egui::TextEdit::singleline(name).hint_text(t!("Имя точки, например «до волос»"));
                        let field = ui.add(field.desired_width(ui.available_width()));
                        keep |= field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    });
                });
            }
            if let Some(problem) = &problem {
                ui.colored_label(ui.visuals().error_fg_color, t!("Точка не записана: {}", crate::i18n::dynamic(problem)));
            }
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                props::section(ui, t!("С открытия модели"));
                for (i, step) in steps.iter().enumerate().rev() {
                    let mut detail = touched(step.touched);
                    if step.saved {
                        detail = if detail.is_empty() {
                            t!("сохранено").to_owned()
                        } else {
                            format!("{detail} · {}", t!("сохранено"))
                        };
                    }
                    let time = clock::moment(points::millis(step.at), now);
                    let hint = if i < current {
                        t!("Вернуть модель к этому шагу")
                    } else {
                        t!("Шаг отменён. Щелчок сделает его снова")
                    };
                    let label = crate::i18n::dynamic(step.label);
                    if ui
                        .push_id(i, |ui| row(ui, i + 1 == current, i >= current, &time, &label, &detail))
                        .inner
                        .on_hover_text(hint)
                        .clicked()
                    {
                        step_to = Some(i + 1);
                    }
                }
                let forgotten = model.doc.forgotten_steps();
                let start = if forgotten > 0 {
                    t!("Более ранних шагов забыто: {}", forgotten)
                } else {
                    t!("Модель открыта").to_owned()
                };
                let time = if forgotten > 0 { String::new() } else { clock::moment(points::millis(self.timeline.opened), now) };
                if row(ui, current == 0, false, &time, &start, "").clicked() {
                    step_to = Some(0);
                }
                if !on_disk {
                    return;
                }
                props::section(ui, t!("Точки возврата на диске"));
                if stored.is_empty() {
                    ui.weak(t!("Пока нет: первая появится, как только вы что-нибудь измените."));
                }
                for point in stored.iter().rev() {
                    let time = clock::moment(point.at, now);
                    let (title, detail) = match point.kind {
                        Kind::Named if !point.note.is_empty() => (point.note.clone(), kind_name(point.kind).to_owned()),
                        _ => (kind_name(point.kind).to_owned(), crate::i18n::dynamic(&point.note)),
                    };
                    ui.push_id(point.at, |ui| {
                        let size = egui::vec2(ui.available_width(), ui.spacing().interact_size.y);
                        ui.allocate_ui_with_layout(size, Layout::right_to_left(Align::Center), |ui| {
                            let sure = doomed.as_ref() == Some(&point.file);
                            let hint = t!("Удалить точку. Вернуть её будет нельзя");
                            if ui.small_button(if sure { t!("Удалить?") } else { "✕" }).on_hover_text(hint).clicked() {
                                if sure {
                                    remove = Some(point.clone());
                                } else {
                                    *doomed = Some(point.file.clone());
                                }
                            }
                            let hint = t!("Вернуть модель к этой точке. Станет так:");
                            let size = t!("{} МБ на диске", format!("{:.1}", point.size as f64 / (1 << 20) as f64));
                            let hint = format!("{hint}\n{}\n{size}", difference(point.counts, counts));
                            if row(ui, false, false, &time, &title, &detail).on_hover_text(hint).clicked() {
                                restore = Some(point.clone());
                            }
                        });
                    });
                }
            });
        });
        if keep {
            let note = std::mem::take(&mut self.timeline.name).trim().to_owned();
            self.keep_point(Kind::Named, Some(note));
        }
        if let Some(point) = remove {
            self.timeline.doomed = None;
            self.timeline.send(move || drop(point.remove()));
            self.timeline.refresh();
        }
        if let Some(steps) = step_to {
            self.go_to_step(steps);
        }
        if let Some(point) = restore {
            self.restore_point(&point);
        }
    }
}
