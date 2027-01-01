//! Действия пунктов меню PMX Editor, которых не было у нас: архив, место
//! выбранного, ближайшие к камере, UV-декаль, веса к ближайшей кости,
//! переход к объекту по его имени и обратно.

use std::time::SystemTime;

use pmx_doc::anchors::{self, Anchor};
use pmx_doc::ops::classic::{self, Nearest};
use pmx_doc::ops::shape;
use pmx_render::glam::Vec2;

use super::*;
use crate::selection::Picked;
use crate::settings::Habits;

/// Модель, отложенная в архив: он живёт, пока открыта программа.
pub(super) struct Archived {
    pub pmx: Pmx,
    pub source: PathBuf,
    pub path: Option<PathBuf>,
    pub at: SystemTime,
    pub anchors: Vec<Anchor>,
    /// Чьи это анкеры: у копий одной открытой модели они общие, как в старом редакторе. 0 — анкеров не заводили.
    pub skeleton: u64,
}

pub(super) struct Classic {
    pub archive: Vec<Archived>,
    /// Номер анкеров открытой модели, если они есть и у копий в архиве; иначе 0.
    skeleton: u64,
    pub archive_open: bool,
    /// Архив открыт из «Редактора морфа»: добавить к модели нельзя, только заменить.
    pub lone: bool,
    pub chosen: usize,
    /// Выбранные строки архива прежнего вида, сам его вид и что в нём показано.
    pub picked: Picked,
    pub view: Option<Box<App>>,
    pub viewed: Option<(SystemTime, usize)>,
    pub reveal: bool,
    /// Спросить, стереть ли историю.
    pub clearing: bool,
    /// Область текстуры, на которую ложится UV-декаль: u и v от и до.
    pub decal: [f32; 4],
    /// Насколько «Сгладить вес» приближает его к среднему.
    leveling: f32,
    /// Откуда ушли по имени объекта.
    came_from: Option<(Tab, Option<usize>)>,
    /// Следующая вставка из буфера обмена — место для выбранного.
    awaits_place: Option<Instant>,
    /// Когда попросили буфер обмена ради свойств материала. Если текста в нём нет, ответа не будет.
    awaits_material: Option<Instant>,
    /// То же ради CSV всей модели.
    awaits_model: Option<Instant>,
}

impl Default for Classic {
    fn default() -> Self {
        Self {
            archive: Vec::new(),
            skeleton: 0,
            archive_open: false,
            lone: false,
            chosen: 0,
            picked: Picked::default(),
            view: None,
            viewed: None,
            reveal: false,
            clearing: false,
            decal: [0.0, 1.0, 0.0, 1.0],
            leveling: 0.5,
            came_from: None,
            awaits_place: None,
            awaits_material: None,
            awaits_model: None,
        }
    }
}

/// Сколько ждать ответа буфера обмена: он приходит со следующим кадром.
pub(super) const CLIPBOARD_WAIT: std::time::Duration = std::time::Duration::from_secs(3);

/// Если текста в буфере нет, ответа не будет вовсе: столько ждёт «Позиция из буфера», прежде чем взять прежние числа.
const EMPTY_CLIPBOARD: std::time::Duration = std::time::Duration::from_millis(500);

impl Classic {
    /// Попросить у буфера обмена свойства материала.
    pub fn ask_material(&mut self, ctx: &egui::Context) {
        self.awaits_material = Some(Instant::now());
        ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaste);
    }

    /// Пришедшая вставка — ответ на эту просьбу.
    pub fn takes_material(&mut self) -> bool {
        self.awaits_material.take().is_some_and(|at| at.elapsed() < CLIPBOARD_WAIT)
    }

    /// Попросить у буфера обмена CSV всей модели.
    pub fn ask_model(&mut self, ctx: &egui::Context) {
        self.awaits_model = Some(Instant::now());
        ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaste);
    }

    /// Пришедшая вставка — ответ на эту просьбу.
    pub fn takes_model(&mut self) -> bool {
        self.awaits_model.take().is_some_and(|at| at.elapsed() < CLIPBOARD_WAIT)
    }
}

/// Какие соединения и тела создать на костях.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum OnBones {
    Bodies(pmx::BodyMode),
    Joints,
    Chain,
}

/// Куда встаёт новая кость.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum NewBone {
    End,
    Here,
    Copy,
    CopyToEnd,
    Link,
}

/// Дописать в морф строки с этими объектами.
pub(super) fn add_targets(p: &mut Pmx, morph: usize, targets: &[usize]) {
    use pmx::MorphOffsets as M;
    for &target in targets {
        let Some(row) = pmx_doc::morphs::add_row(p, morph) else { return };
        let target = target as i32;
        match &mut p.morphs[morph].offsets {
            M::Group(v) | M::Flip(v) => v[row].morph = target,
            M::Bone(v) => v[row].bone = target,
            M::Material(v) => v[row].material = target,
            M::Impulse(v) => v[row].rigid_body = target,
            M::Vertex(v) => v[row].vertex = target as u32,
            M::Uv { offsets: v, .. } => v[row].vertex = target as u32,
        }
    }
}

/// Ряд чисел из текста: через запятую, пробел или табуляцию. Чисел три, у прежнего вида может быть и четвёртое;
/// если их меньше, точки в тексте нет. (PMX Editor ставил вместо недостающих и посторонних слов нули: это его ошибка.)
fn row_in(text: &str) -> Option<Vec<f32>> {
    let found: Vec<f32> = text
        .split(|c: char| c.is_whitespace() || matches!(c, ',' | ';' | '(' | ')' | '<' | '>' | '{' | '}'))
        .filter_map(|w| w.trim_start_matches(['X', 'Y', 'Z', 'x', 'y', 'z', ':', '=']).parse().ok())
        .filter(|v: &f32| v.is_finite())
        .take(4)
        .collect();
    (found.len() >= 3).then_some(found)
}

/// Три первых числа из текста.
fn numbers_in(text: &str) -> Option<[f32; 3]> {
    row_in(text)?.get(..3)?.try_into().ok()
}

impl App {
    /// Переключить привычку PMX Editor и запомнить это.
    pub(super) fn habit(&mut self, of: fn(&mut Habits) -> &mut bool) {
        *of(&mut self.settings.habits) ^= true;
        self.store_settings();
    }

    // ───────────────────────────── файл ─────────────────────────────

    /// Подбирать версию самой: только в прежнем виде, в новом её меняют явно.
    pub(super) fn auto_version(&mut self) {
        self.settings.habits.fits_version = true;
        self.store_settings();
    }

    /// Отмечена ли эта версия: в прежнем виде это настройка записи, в новом — версия самой модели.
    pub(super) fn version_chosen(&self, newer: bool) -> bool {
        let Habits { fits_version, newer_version, .. } = self.settings.habits;
        let own = || self.document().is_some_and(|d| (d.pmx().header.version > 2.05) == newer);
        !fits_version && if self.legacy() { newer_version == newer } else { own() }
    }

    pub(super) fn set_version(&mut self, version: f32) {
        (self.settings.habits.fits_version, self.settings.habits.newer_version) = (false, version > 2.05);
        self.store_settings();
        // Старый редактор запоминал выбор для всех моделей, а саму модель до записи не трогал.
        if self.legacy() {
            return;
        }
        let Some(needed) = self.edit("Версия файла", Sections::HEADER, |p| {
            p.header.version = version;
            p.required_version()
        }) else {
            return;
        };
        if needed > version {
            self.say(t!("В версию {} модель не помещается: в ней есть мягкие тела, QDEF или другое из 2.1", version));
        }
    }

    /// Перед записью прежний вид ставит версию и число дополнительных UV из «Формата сохранения». Это не правка: отменять нечего.
    pub(super) fn fit_format(&mut self) {
        if !self.legacy() {
            return;
        }
        let Some(p) = self.document().map(Document::pmx) else { return };
        let (version, count) = self.wanted_format(p);
        if let Some(model) = &mut self.model {
            model.doc.set_format(version, count);
        }
    }

    /// Версия и число дополнительных UV, с которыми модель уйдёт в файл по «Формату сохранения».
    pub(super) fn wanted_format(&self, p: &Pmx) -> (f32, u8) {
        let Habits { fits_version, newer_version, fits_uv, .. } = self.settings.habits;
        let version = match (fits_version, newer_version) {
            (true, _) => p.required_version(),
            (false, newer) => {
                if newer {
                    2.1
                } else {
                    2.0
                }
            }
        };
        (version, if fits_uv { classic::used_uv(p) } else { p.header.additional_uv_count })
    }

    // ───────────────────────────── архив и история ─────────────────────────────

    /// Переход по имени вёл к объекту прежней модели.
    pub(super) fn forget_jump(&mut self) {
        self.classic.came_from = None;
    }

    /// Модель открыта из файла: по привычке старого редактора её первая копия ложится в архив.
    pub(super) fn archive_opened(&mut self) {
        if self.settings.habits.archive_fresh {
            self.classic.archive.clear();
        }
        if self.settings.habits.archive_auto && self.legacy() {
            self.archive_push();
            // Старый редактор читал .psk уже после этого, и анкеров у такой копии нет.
            if let Some(kept) = self.classic.archive.last_mut() {
                (kept.anchors, kept.skeleton) = (Vec::new(), 0);
            }
            self.classic.skeleton = 0;
        }
    }

    pub(super) fn archive_push(&mut self) {
        if self.classic.skeleton == 0 && self.has_anchors() {
            self.classic.skeleton = self.next_serial();
        }
        let Some(model) = &self.model else { return };
        let (pmx, path) = (model.doc.pmx().clone(), model.doc.path().map(Path::to_owned));
        let (source, anchors) = (model.source.clone(), model.doc.anchors().to_vec());
        self.classic.archive.push(Archived { pmx, source, path, at: SystemTime::now(), anchors, skeleton: self.classic.skeleton });
    }

    /// Положить в архив готовую модель со своими анкерами.
    pub(super) fn archive_put(&mut self, pmx: Pmx, anchors: Vec<Anchor>, path: Option<PathBuf>) {
        let Some(source) = self.model.as_ref().map(|m| m.source.clone()) else { return };
        let skeleton = if self.has_anchors() { self.next_serial() } else { 0 };
        self.classic.archive.push(Archived { pmx, source, path, at: SystemTime::now(), anchors, skeleton });
    }

    /// Отдать нынешние анкеры копиям, у которых они с открытой моделью общие.
    fn share_anchors(&mut self) {
        let (own, Some(model)) = (self.classic.skeleton, &self.model) else { return };
        for kept in self.classic.archive.iter_mut().filter(|kept| own != 0 && kept.skeleton == own) {
            kept.anchors = model.doc.anchors().to_vec();
        }
    }

    /// Дальше анкеры открытой модели заменят другими: у копий в архиве остаются нынешние.
    pub(super) fn part_anchors(&mut self) {
        self.share_anchors();
        self.classic.skeleton = 0;
    }

    /// Шаг по истории. Вернувшиеся анкеры с копиями в архиве уже не общие.
    pub(super) fn walk_history<R: Default>(&mut self, step: impl FnOnce(&mut Document) -> R) -> R {
        self.share_anchors();
        let Some(model) = &mut self.model else { return R::default() };
        let before = model.doc.anchors().to_vec();
        let result = step(&mut model.doc);
        if model.doc.anchors() != before {
            self.classic.skeleton = 0;
        }
        result
    }

    pub(super) fn show_archive(&mut self) {
        self.classic.archive_open = true;
        self.classic.chosen = self.classic.archive.len().saturating_sub(1);
        self.classic.picked.set(self.classic.archive.len().checked_sub(1));
        self.classic.reveal = true;
    }

    pub(super) fn archive_take(&mut self, at: usize, join: bool) {
        // Прежнее состояние тоже остаётся в архиве, как в старом редакторе.
        self.archive_push();
        self.share_anchors();
        let legacy = self.legacy();
        // И камера встаёт на место, даже когда модели складывают.
        if self.legacy() {
            self.camera_home();
        }
        let (Some(kept), Some(model)) = (self.classic.archive.get(at), &mut self.model) else { return };
        self.form.guide.forget();
        if join {
            // Старый редактор при сложении моделей ничего не сращивал.
            let apart = self.settings.layout == crate::settings::Layout::Legacy;
            let options = pmx_doc::merge::MergeOptions {
                merge_bones: !apart,
                merge_morphs: !apart,
                classic: apart,
                source_dir: kept.source.parent().map(Path::to_owned),
                target_dir: Some(model.base_dir()),
                ..Default::default()
            };
            let report = model
                .doc
                .edit("Добавить модель из архива", Sections::ALL, |p| pmx_doc::merge::append(p, &kept.pmx, &options));
            model.reconcile();
            self.say(t!("Добавлено: {}", report));
            return;
        }
        if legacy {
            model.doc.edit_anchors("Открыть из архива", Sections::ALL, None, |list, p| {
                p.clone_from(&kept.pmx);
                list.clone_from(&kept.anchors);
                anchors::fit(list, p);
            });
            self.classic.skeleton = kept.skeleton;
            self.anchors.change(kept.skeleton != 0);
        } else {
            model.doc.edit("Открыть из архива", Sections::ALL, |p| p.clone_from(&kept.pmx));
        }
        if self.settings.habits.archive_path && kept.source != model.source {
            model.source.clone_from(&kept.source);
            model.doc.set_path(kept.path.clone());
            model.reconcile();
            self.reload_textures();
        } else {
            model.reconcile();
        }
        self.frame_model = !self.legacy();
    }

    pub(super) fn classic_ui(&mut self, ctx: &egui::Context) {
        if self.model.is_none() {
            (self.classic.archive_open, self.classic.clearing) = (false, false);
        }
        if self.classic.clearing {
            let (mut open, mut sure, mut cancel) = (true, false, false);
            dialogs::window(t!("Стереть историю изменений"), &mut open).resizable(false).show(ctx, |ui| {
                ui.label(t!("Отменить уже сделанное будет нельзя. Сама модель и точки возврата на диске останутся."));
                ui.horizontal(|ui| {
                    sure = ui.button(t!("Стереть")).clicked();
                    cancel = ui.button(t!("Отмена")).clicked();
                });
            });
            self.classic.clearing = open && !sure && !cancel;
            if let (true, Some(model)) = (sure, &mut self.model) {
                model.doc.clear_history();
                self.pose_history = Default::default();
                self.say(t!("История стёрта"));
            }
        }
        if !self.classic.archive_open {
            return;
        }
        if self.legacy() {
            return self.archive_ui(ctx);
        }
        let (mut open, mut take, mut drop) = (true, None, false);
        let Classic { archive, chosen, .. } = &mut self.classic;
        dialogs::window(t!("Архив"), &mut open).show(ctx, |ui| {
            ui.weak(t!("Копии модели, отложенные за этот запуск программы. На диск они не пишутся."));
            egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                for (n, kept) in archive.iter().enumerate() {
                    let ago = kept.at.elapsed().map_or(0, |d| d.as_secs() / 60);
                    let name = crate::app::file_name(&kept.source);
                    let title = t!("{}. {} — {} мин назад, вершин {}", n + 1, name, ago, kept.pmx.vertices.len());
                    if ui.selectable_label(*chosen == n, title).on_hover_text(kept.source.display().to_string()).clicked() {
                        *chosen = n;
                    }
                }
            });
            let any = *chosen < archive.len();
            ui.horizontal(|ui| {
                if ui.add_enabled(any, egui::Button::new(t!("Открыть"))).clicked() {
                    take = Some(false);
                }
                if ui.add_enabled(any, egui::Button::new(t!("Добавить к модели"))).clicked() {
                    take = Some(true);
                }
                drop = ui.add_enabled(any, egui::Button::new(t!("Убрать из архива"))).clicked();
            });
        });
        self.classic.archive_open = open && take.is_none();
        let at = self.classic.chosen;
        if drop {
            self.classic.archive.remove(at);
            self.classic.chosen = at.min(self.classic.archive.len().saturating_sub(1));
        } else if let Some(join) = take {
            self.archive_take(at, join);
        }
    }

    // ───────────────────────────── переход по имени ─────────────────────────────

    /// Перейти к объекту, имя которого щёлкнули дважды.
    pub(super) fn jump(&mut self, tab: Tab, index: usize) {
        if self.settings.habits.no_jumps {
            return;
        }
        let from = match self.tab.list() {
            Some(list) => self.model.as_ref().and_then(|m| m.selection.get(list).primary()),
            None => self.form.vertices.primary(),
        };
        self.classic.came_from = Some((self.tab, from));
        self.show_row(tab, index);
    }

    fn show_row(&mut self, tab: Tab, index: usize) {
        if let Some(list) = tab.list() {
            self.select(list, Some(index));
        } else if tab == Tab::Vertices {
            self.form.vertices.set(Some(index));
            self.choose_vertices(|_| vec![index]);
        }
        self.go_to(tab);
    }

    pub(super) fn can_jump_back(&self) -> bool {
        self.classic.came_from.is_some()
    }

    pub(super) fn jump_back(&mut self) {
        // Вернуться можно и ещё раз: место помнится до следующего перехода.
        let Some((tab, index)) = self.classic.came_from else { return };
        match index {
            Some(index) => self.show_row(tab, index),
            None => self.go_to(tab),
        }
    }

    // ───────────────────────────── место выбранного ─────────────────────────────

    pub(super) fn copy_place(&mut self, ctx: &egui::Context) {
        // Прежний вид берёт середину всего выбранного, а без выбора — начало координат.
        let centre = if self.legacy() { Some(self.old_taken().middle().unwrap_or_default()) } else { self.selection_centre() };
        let Some(at) = centre else { return };
        if self.legacy() {
            form::keep_row(ctx, at.to_array().to_vec());
        } else {
            self.dialogs.memory = Some(at.into());
        }
        ctx.copy_text(format!("{},{},{}", at.x, at.y, at.z));
        self.say(t!("Место скопировано"));
    }

    /// Поставить всё выбранное в 3D-виде в одну точку по отмеченным осям.
    pub(super) fn put_at(&mut self, at: [f32; 3], axes: [bool; 3]) {
        if self.legacy() {
            return self.put_taken(at.into(), axes);
        }
        let kinds = self.view_kinds();
        let Some(model) = &mut self.model else { return };
        let vertices = if kinds.iter().any(|k| matches!(k, Tab::Vertices | Tab::Faces)) { model.selected_vertices() } else { Vec::new() };
        let of = |tab: Tab, all: Vec<usize>| if kinds.contains(&tab) { all } else { Vec::new() };
        let bones = of(Tab::Bones, model.selection.bone.all());
        let bodies = of(Tab::Bodies, model.selection.body.all());
        let joints = of(Tab::Joints, model.selection.joint.all());
        let count = vertices.len() + bones.len() + bodies.len() + joints.len();
        let sections = Sections::VERTICES | Sections::BONES | Sections::BODIES | Sections::JOINTS;
        model.doc.edit("Поставить в точку", sections, |p| {
            let put = |place: &mut [f32; 3]| (0..3).filter(|k| axes[*k]).for_each(|k| place[k] = at[k]);
            vertices.iter().for_each(|i| put(&mut p.vertices[*i].position));
            bones.iter().for_each(|i| put(&mut p.bones[*i].position));
            bodies.iter().for_each(|i| put(&mut p.rigid_bodies[*i].position));
            joints.iter().for_each(|i| put(&mut p.joints[*i].position));
        });
        self.say(t!("Переставлено объектов: {}", count));
    }

    pub(super) fn put_at_copied(&mut self, ctx: &egui::Context, axes: [bool; 3]) {
        let memory = if self.legacy() {
            // Ряд чисел один на всю программу: его копируют и подписи полей. В нём должны быть числа всех нужных осей.
            let row = form::kept_row(ctx);
            let whole = (0..3).all(|n| !axes[n] || n < row.len());
            whole.then(|| std::array::from_fn(|n| row.get(n).copied().unwrap_or(0.0)))
        } else {
            self.dialogs.memory
        };
        match memory {
            Some(at) => self.put_at(at, axes),
            None => self.say(t!("Сначала скопируйте место")),
        }
    }

    /// Попросить буфер обмена: его текст придёт событием вставки.
    pub(super) fn put_at_clipboard(&mut self, ctx: &egui::Context) {
        self.classic.awaits_place = Some(Instant::now());
        ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaste);
        ctx.request_repaint_after(EMPTY_CLIPBOARD);
    }

    /// Буфер обмена промолчал: в нём нет текста, и старый редактор брал прежние числа.
    pub(super) fn place_unanswered(&mut self, ctx: &egui::Context) {
        if self.legacy() && self.classic.awaits_place.is_some_and(|at| at.elapsed() >= EMPTY_CLIPBOARD) {
            self.classic.awaits_place = None;
            self.put_at_copied(ctx, [true; 3]);
        }
    }

    /// Поставить в точку, записанную тремя числами. `false` — вставка предназначалась не нам.
    pub(super) fn place_from(&mut self, text: &str, ctx: &egui::Context) -> bool {
        if self.classic.awaits_place.take().is_none() {
            return false;
        }
        if self.legacy() {
            match row_in(text) {
                Some(row) => form::copy_vector(ctx, row),
                None if text.is_empty() => {}
                None => {
                    self.say(t!("В буфере обмена нет трёх чисел"));
                    return true;
                }
            }
            self.put_at_copied(ctx, [true; 3]);
            return true;
        }
        match numbers_in(text) {
            Some(at) => {
                self.dialogs.memory = Some(at);
                self.put_at(at, [true; 3]);
            }
            None => self.say(t!("В буфере обмена нет трёх чисел")),
        }
        true
    }

    /// Из выбранного оставить самое близкое к камере, а без `only_one` — ближнюю половину.
    pub(super) fn keep_nearest(&mut self, only_one: bool) {
        let kinds = self.view_kinds();
        let (eye, ahead) = (self.camera.eye(), (self.camera.target - self.camera.eye()).normalize_or_zero());
        let legacy = self.legacy();
        // Старый редактор сравнивает глубину после проекции: с перспективой она растёт как −1/расстояние.
        let squeezed = legacy && !self.camera.is_flat();
        let seen = if legacy { self.old_visible_vertices() } else { Vec::new() };
        let Some(model) = &mut self.model else { return };
        let keep = |all: Vec<usize>, place: &dyn Fn(usize) -> [f32; 3]| -> Vec<usize> {
            let away = |i: &usize| (Vec3::from(place(*i)) - eye).dot(ahead);
            let depth: Vec<f32> = all.iter().map(|i| if squeezed { -away(i).recip() } else { away(i) }).collect();
            let (near, far) = depth.iter().fold((f32::INFINITY, f32::NEG_INFINITY), |(n, f), d| (n.min(*d), f.max(*d)));
            let middle = (near + far) * 0.5;
            let close = |d: f32| match (only_one, legacy) {
                (true, _) => d <= near,
                (_, true) => d < middle,
                _ => d <= middle,
            };
            let mut kept: Vec<usize> = all.iter().zip(&depth).filter(|(_, d)| close(**d)).map(|(i, _)| *i).collect();
            if only_one {
                kept.truncate(1);
            }
            kept
        };
        // Одной кнопки граней старому редактору мало.
        if kinds.contains(&Tab::Vertices) || !legacy && kinds.contains(&Tab::Faces) {
            let p = model.doc.pmx();
            let mut chosen = model.selected_vertices();
            if legacy {
                // Скрытые маской вершины в счёт не идут.
                chosen.retain(|v| seen[*v]);
            }
            let kept = keep(chosen, &|i| p.vertices[i].position);
            // В прежнем виде пустой итог выбора не меняет.
            if !legacy || !kept.is_empty() {
                model.remember_selection();
                model.select_vertices(kept, SelectMode::Replace);
            }
        }
        let p = model.doc.pmx();
        for (tab, list) in [(Tab::Bones, List::Bones), (Tab::Bodies, List::Bodies), (Tab::Joints, List::Joints)] {
            if kinds.contains(&tab) {
                let kept = keep(model.selection.get(list).all(), &|i| match list {
                    List::Bones => p.bones[i].position,
                    List::Bodies => p.rigid_bodies[i].position,
                    _ => p.joints[i].position,
                });
                if !legacy || !kept.is_empty() {
                    model.selection.of(list).set_many(kept, None);
                }
            }
        }
    }

    // ───────────────────────────── сетка ─────────────────────────────

    /// Видимая камерой область выбранных вершин ложится на заданную область текстуры.
    pub(super) fn decal(&mut self) {
        let [u0, u1, v0, v1] = self.classic.decal;
        let seen = self.seen_box(&self.selected_vertices());
        self.edit("UV-декаль", Sections::VERTICES, |p| {
            for (v, share) in &seen {
                p.vertices[*v].uv = [u0 + (u1 - u0) * share.x, v0 + (v1 - v0) * share.y];
            }
        });
        self.say(t!("Развёрнуто вершин: {}", seen.len()));
    }

    /// Где на экране стоят вершины: доли прямоугольника, который они занимают.
    pub(super) fn seen_box(&self, vertices: &[usize]) -> Vec<(usize, Vec2)> {
        let view = PickView::new(&self.camera, self.view_rect.width(), self.view_rect.height());
        let Some(p) = self.document().map(Document::pmx) else { return Vec::new() };
        let seen: Vec<(usize, Vec2)> = vertices.iter().filter_map(|v| Some((*v, view.project(p.vertices[*v].position)?))).collect();
        let (low, high) = seen.iter().fold((Vec2::INFINITY, Vec2::NEG_INFINITY), |(l, h), (_, at)| (l.min(*at), h.max(*at)));
        let size = (high - low).max(Vec2::splat(1e-6));
        seen.into_iter().map(|(v, at)| (v, (at - low) / size)).collect()
    }

    pub(super) fn ask_decal(&mut self) {
        if self.legacy() {
            self.dialogs.decal ^= true;
            return;
        }
        let [u0, u1, v0, v1] = self.classic.decal;
        let fields = [("U от", u0, 0.01), ("U до", u1, 0.01), ("V от", v0, 0.01), ("V до", v1, 0.01)];
        self.ask("Область декали", &fields, |a, v| a.classic.decal = [v[0], v[1], v[2], v[3]]);
    }

    pub(super) fn ask_copy_uv(&mut self) {
        if self.legacy() {
            self.dialogs.copy_uv ^= true;
            return;
        }
        self.ask(
            "Скопировать UV",
            &[("Из набора (0 — основной)", 0.0, 0.05), ("В набор (0–4)", 1.0, 0.05)],
            |a, v| {
                let [from, to] = [v[0], v[1]].map(|n| n.round().clamp(0.0, 4.0) as usize);
                let sections = Sections::VERTICES | Sections::HEADER;
                a.count_edit("Скопировать UV", sections, |p, v, _| classic::copy_uv(p, v, from, to));
            },
        );
    }

    /// Правка, после которой старый редактор убирал опустевшие материалы и морфы. `apply` говорит, сколько
    /// изменилось; если ничего, не убирается и это.
    pub(super) fn edit_and_tidy(&mut self, label: &str, apply: impl FnOnce(&mut Pmx) -> usize) -> usize {
        let Some(model) = &mut self.model else { return 0 };
        let (count, tidied) = model.doc.edit(label, ops::VERTEX_REMOVAL_CLASSIC, |p| {
            let count = apply(p);
            (count, (count > 0).then(|| classic::drop_empty(p)))
        });
        if let Some((materials, morphs)) = tidied {
            let (hidden, weights) = (model.hidden.len(), model.morph_weights.len());
            materials.apply(&mut model.hidden);
            morphs.apply(&mut model.morph_weights);
            // Как и при удалении материалов, перечитанные списки остаются без выбора.
            if (hidden, weights) != (model.hidden.len(), model.morph_weights.len()) {
                [List::Materials, List::Morphs, List::Frames].into_iter().for_each(|list| model.selection.of(list).set(None));
            }
        }
        model.reconcile();
        count
    }

    /// То же для выбранных вершин, с сообщением о числе изменённого.
    pub(super) fn count_and_tidy(&mut self, label: &'static str, apply: impl FnOnce(&mut Pmx, &[usize]) -> usize) {
        let chosen = self.selected_vertices();
        let count = self.edit_and_tidy(label, |p| apply(p, &chosen));
        self.say(t!("{}: {}", crate::i18n::tr(label), count));
    }

    /// Собрать выбранные вершины в одну — одним шагом истории.
    pub(super) fn join_vertices(&mut self) {
        let label = "Собрать в одну вершину";
        if self.legacy() {
            let share = self.settings.habits.average_normals;
            if self.selected_vertices().len() > 1 {
                self.count_and_tidy(label, |p, v| classic::join_all(p, v, share));
            }
            return;
        }
        self.count_edit(label, mesh::SECTIONS, |p, v, _| {
            shape::align(p, v, [true; 3], None);
            mesh::weld(p, v, 1e-5, mesh::WeldMatch { uv: false, normal: false }).1.vertices
        });
    }

    /// Собрать выбранные грани в один новый материал; `apart` — оторвав их от остальных.
    pub(super) fn truncate_faces(&mut self, apart: bool) {
        let (mut made, legacy) = (None, self.legacy());
        let cut = |p: &mut Pmx, f: &[usize]| {
            match (apart, legacy) {
                (true, true) => drop(shape::detach_corners(p, f, false)),
                (true, false) => drop(shape::detach(p, f, false)),
                _ => {}
            }
            let name = legacy.then(|| build::fresh(t!("Новый материал"), p.materials.iter().map(|m| m.name.as_str())));
            made = classic::truncate(p, f);
            match (made, name) {
                (Some(at), Some(name)) => p.materials[at].name = name,
                // Прежний вид оставляет английское имя исходного материала.
                (Some(at), None) => p.materials[at].name_en.clear(),
                _ => {}
            }
        };
        if self.legacy() {
            // Старый редактор ни граней, ни вершин после этого не выбирает, да и материала тоже.
            return self.edit_faces("Усечь в новый материал", old_menu::After::Nothing, cut);
        }
        self.on_faces("Усечь в новый материал", cut);
        if let (Some(at), Some(model)) = (made, &mut self.model) {
            model.selection.material.set(Some(at));
        }
    }

    pub(super) fn remove_repeated(&mut self, same_material: bool) {
        if self.legacy() {
            let find = |p: &Pmx, f: &[usize]| classic::repeated_faces(p, f, same_material);
            return self.remove_found("Удалить повторы среди выбранных", t!("Повторяющиеся полигоны не найдены."), find);
        }
        self.count_faces("Удалить повторы среди выбранных", |p, f| {
            let extra = classic::repeated_faces(p, f, same_material);
            mesh::remove_triangles(p, &extra)
        });
    }

    /// Оставить на виду вершины, у которых толщина контура не обычная.
    pub(super) fn mask_plain_edges(&mut self) {
        let legacy = self.legacy();
        let Some(model) = &mut self.model else { return };
        let mask: Vec<bool> = model.doc.pmx().vertices.iter().map(|v| v.edge_scale == 1.0).collect();
        let count = mask.iter().filter(|m| !**m).count();
        // Старый редактор прячет и всю модель, если показать нечего.
        if count > 0 || legacy {
            let chosen = model.selected_vertices();
            model.set_mask(mask);
            if legacy {
                // А выбор скрытых вершин он не снимает.
                model.select_vertices(chosen, SelectMode::Replace);
            }
        }
        self.say(t!("Вершин с необычным контуром: {}", count));
    }

    pub(super) fn set_edges(&mut self, size: f32) {
        self.count_edit("Толщина контура", Sections::VERTICES, |p, v, _| {
            v.iter().for_each(|i| p.vertices[*i].edge_scale = size);
            v.len()
        });
    }

    pub(super) fn flatten_normals(&mut self) {
        if self.legacy() {
            // Без кнопки «В» выбор вершин остаётся прежним.
            let after = if self.view.kinds[0] { old_menu::After::Corners } else { old_menu::After::Same };
            return self.edit_faces("Нормали по граням", after, classic::flat_normals);
        }
        self.count_faces("Нормали по граням", classic::flat_normals);
    }

    pub(super) fn one_normal(&mut self) {
        self.count_edit("Общая нормаль", Sections::VERTICES, |p, v, _| if classic::common_normal(p, v) { v.len() } else { 0 });
    }

    // ───────────────────────────── материалы ─────────────────────────────

    pub(super) fn merge_all_materials(&mut self) {
        let Some(model) = &mut self.model else { return };
        let all: Vec<usize> = (0..model.doc.pmx().materials.len()).collect();
        if all.len() > 1 {
            model.doc.edit("Объединить все материалы", Sections::ALL, |p| ops::material::merge(p, &all));
            model.reconcile();
            self.say(t!("Объединено материалов: {}", all.len()));
        }
    }

    /// Выбрать в списке материалы, которые не скрыты маской. В прежнем виде — отмеченные в окне
    /// «Маскировка», пока оно работает по материалам; вкладка остаётся прежней.
    pub(super) fn choose_shown_materials(&mut self) {
        if self.legacy() {
            let ticked = if self.masks_materials() { self.ticked_materials() } else { Vec::new() };
            if let Some(model) = self.model.as_mut().filter(|_| !ticked.is_empty()) {
                model.selection.material.set_many(ticked, None);
                self.reveal = true;
            }
            return;
        }
        let Some(model) = &mut self.model else { return };
        let shown: Vec<usize> = (0..model.hidden.len()).filter(|i| !model.hidden[*i]).collect();
        model.selection.material.set_many(shown, None);
        self.go_to(Tab::Materials);
    }

    // ───────────────────────────── кости ─────────────────────────────

    /// Правка всех костей разом с сообщением, сколько изменилось.
    pub(super) fn all_bones(&mut self, label: &'static str, apply: fn(&mut Pmx) -> usize) {
        let count = self.edit(label, ops::skeleton::SECTIONS, apply).unwrap_or(0);
        if let Some(model) = &mut self.model {
            model.reconcile();
        }
        self.say(t!("{}: {}", crate::i18n::tr(label), count));
    }

    /// Новый объект на месте `at`: в прежнем виде со значениями PMX Editor.
    fn new_object(legacy: bool, p: &mut Pmx, list: List, at: usize) -> Option<usize> {
        let base = match list {
            _ if !legacy => return ops::add(p, list, at, None),
            List::Textures | List::Materials => "",
            List::Bones => t!("Новая кость"),
            List::Morphs => t!("Новый морф"),
            List::Frames => t!("Новый"),
            List::Bodies => t!("Новый каркас"),
            List::Joints => t!("Новая привязка"),
            List::SoftBodies => t!("Новое мягкое тело"),
        };
        classic::add(p, list, at, base)
    }

    /// Новый объект на месте выбранного или в конце списка.
    pub(super) fn add_at(&mut self, list: List, tail: bool) {
        let legacy = self.legacy();
        let Some(model) = &mut self.model else { return };
        let len = list.len(model.doc.pmx());
        let at = model.selection.get(list).primary().filter(|_| !tail).unwrap_or(len);
        if let Some(new) = model.doc.edit("Добавить в список", list.sections(), |p| Self::new_object(legacy, p, list, at)) {
            model.selection.of(list).set(Some(new));
            self.reveal = true;
        }
    }

    /// Новый морф вида `kind`. В прежнем виде он пустой, а в новом выбранные вершины, кости, материалы,
    /// тела или морфы сразу попадают в его строки.
    pub(super) fn new_morph(&mut self, kind: u8) {
        use pmx::MorphOffsets as M;
        let legacy = self.legacy();
        let Some(model) = &mut self.model else { return };
        let (vertices, bones) = (model.selected_vertices(), model.selection.bone.all());
        let (materials, bodies) = (model.selection.material.all(), model.selection.body.all());
        let morphs = model.selection.morph.all();
        let made = model.doc.edit("Добавить морф", List::Morphs.sections(), |p| {
            let new = Self::new_object(legacy, p, List::Morphs, p.morphs.len())?;
            pmx_doc::morphs::set_kind(p, new, kind);
            if legacy {
                return Some(new);
            }
            let targets = match &p.morphs[new].offsets {
                M::Vertex(_) | M::Uv { .. } => {
                    pmx_doc::morphs::add_vertices(p, new, &vertices);
                    return Some(new);
                }
                M::Bone(_) => &bones,
                M::Material(_) => &materials,
                M::Impulse(_) => &bodies,
                M::Group(_) | M::Flip(_) => &morphs,
            };
            add_targets(p, new, targets);
            Some(new)
        });
        model.reconcile();
        if made.is_some() {
            model.selection.morph.set(made);
            self.go_to(Tab::Morphs);
        }
    }

    /// Имена выбранных тел — по их костям, а соединений — по их второму телу. Английские остаются прежними.
    pub(super) fn name_by_links(&mut self, list: List) {
        let Some(model) = &mut self.model else { return };
        let chosen = model.selection.get(list).all();
        model.doc.edit("Имена по связям", list.sections(), |p| {
            for i in chosen {
                if list == List::Bodies {
                    let bone = usize::try_from(p.rigid_bodies[i].bone).ok().and_then(|b| p.bones.get(b));
                    if let Some(name) = bone.map(|b| b.name.clone()) {
                        p.rigid_bodies[i].name = name;
                    }
                } else {
                    let body = usize::try_from(p.joints[i].body_b).ok().and_then(|b| p.rigid_bodies.get(b));
                    if let Some(name) = body.map(|b| b.name.clone()) {
                        p.joints[i].name = name;
                    }
                }
            }
        });
    }

    /// Выбранные строки списка — в файл CSV.
    pub(super) fn save_rows(&mut self) {
        let Some(text) = self.copy_rows() else {
            if !self.legacy() {
                self.say(t!("Сначала выберите строки"));
            }
            return;
        };
        let Some(path) = self.save_csv_dialog("rows.csv") else { return };
        match std::fs::write(&path, pmx_doc::csv::to_file_bytes(&text)) {
            Ok(()) => self.say(t!("Сохранено: {}", file_name(&path))),
            Err(e) if self.legacy() => self.error = Some(t!("Не удалось сохранить.\n{}", e)),
            Err(e) => self.error = Some(e.to_string()),
        }
    }

    /// Файл CSV — в список открытой вкладки: строки других видов из него не берутся.
    pub(super) fn load_rows_dialog(&mut self) {
        if let Some(path) = self.csv_dialog().pick_file() {
            self.load_rows(&path);
        }
    }

    pub fn load_rows(&mut self, path: &Path) {
        match std::fs::read(path) {
            Ok(bytes) => self.paste_rows(&pmx_doc::csv::from_file_bytes(&bytes)),
            Err(e) => self.error = Some(t!("Не удалось добавить или обновить.\n{}", e)),
        }
    }

    pub(super) fn new_bone(&mut self, how: NewBone) {
        let legacy = self.legacy();
        let Some(model) = &mut self.model else { return };
        let (main, count) = (model.selection.bone.primary(), model.doc.pmx().bones.len());
        let made = model.doc.edit("Добавить кость", ops::skeleton::SECTIONS, |p| match (how, main) {
            (NewBone::End, _) | (NewBone::Here, None) => Self::new_object(legacy, p, List::Bones, count),
            (NewBone::Here, Some(i)) => Self::new_object(legacy, p, List::Bones, i),
            (NewBone::Copy, Some(i)) => classic::copy_bone(p, i),
            (NewBone::CopyToEnd, Some(i)) => classic::copy_bone_to_end(p, i),
            (NewBone::Link, Some(i)) => classic::link_bone(p, i),
            _ => None,
        });
        if made.is_some() {
            model.selection.bone.set(made);
            self.go_to(Tab::Bones);
        }
    }

    pub(super) fn build_on_bones(&mut self, what: OnBones) {
        let (legacy, shown_only) = (self.legacy(), self.settings.habits.shown_bones_only);
        let Some(model) = &mut self.model else { return };
        let p = model.doc.pmx();
        let visible = |b: &usize| !shown_only || p.bones[*b].flags.contains(pmx::BoneFlags::VISIBLE);
        let bones: Vec<usize> = model.selection.bone.all().into_iter().filter(visible).collect();
        let sections = Sections::BODIES | Sections::JOINTS;
        let (bodies, joints) = model.doc.edit("Тела и соединения на костях", sections, |p| {
            let (bodies, joints) = match what {
                OnBones::Bodies(mode) => (classic::base_bodies(p, &bones, mode), Vec::new()),
                OnBones::Joints => (Vec::new(), classic::base_joints(p, &bones)),
                OnBones::Chain => classic::base_chain(p, &bones),
            };
            if legacy {
                // Английского имени кости старый редактор не переносит.
                bodies.iter().for_each(|b| p.rigid_bodies[*b].name_en.clear());
                joints.iter().for_each(|j| p.joints[*j].name_en.clear());
            }
            (bodies, joints)
        });
        self.say(if bones.is_empty() {
            t!("Среди выбранных костей нет видимых").to_owned()
        } else {
            t!("Создано тел: {}, соединений: {}", bodies.len(), joints.len())
        });
        if self.legacy() {
            return;
        }
        if let Some(model) = &mut self.model {
            if !bodies.is_empty() {
                model.selection.body.set_many(bodies, None);
            }
            if !joints.is_empty() {
                model.selection.joint.set_many(joints, None);
            }
        }
    }

    pub(super) fn copy_direction(&mut self, ctx: &egui::Context) {
        let Some(model) = &self.model else { return };
        let bones = &model.selection.bone;
        // Старый редактор берёт кость с наименьшим номером.
        let bone = if self.legacy() { bones.first() } else { bones.primary() };
        let found = bone.and_then(|b| classic::direction(model.doc.pmx(), b));
        if self.legacy() {
            // Старый редактор копирует и нулевое направление; «Применить позицию» берёт эти же числа.
            let [x, y, z] = found.unwrap_or_default();
            form::keep_row(ctx, vec![x, y, z]);
            return ctx.copy_text(format!("{x},{y},{z}"));
        }
        match found {
            Some([x, y, z]) => {
                ctx.copy_text(format!("{x},{y},{z}"));
                self.say(t!("Направление кости скопировано"));
            }
            None => self.say(t!("У кости нет хвоста: направления не видно")),
        }
    }

    // ───────────────────────────── веса ─────────────────────────────

    pub(super) fn level_weights(&mut self, amount: Option<f32>) {
        let (legacy, amount) = (self.legacy(), amount.unwrap_or(self.classic.leveling));
        let Some(bone) = self.model.as_ref().and_then(|m| {
            let bone = &m.selection.bone;
            if legacy { bone.first() } else { bone.primary() }
        }) else {
            self.say(t!("Выберите кость, вес которой надо выровнять"));
            return;
        };
        self.count_edit("Выровнять вес кости", Sections::VERTICES, |p, v, _| {
            classic::level_weight(p, v, bone as i32, amount)
        });
    }

    pub(super) fn ask_leveling(&mut self) {
        self.ask(
            "Сила сглаживания веса",
            &[("0 — не менять, 1 — сделать равным", self.classic.leveling, 0.01)],
            |a, v| {
                a.classic.leveling = v[0].clamp(0.0, 1.0);
            },
        );
    }

    pub(super) fn bind_nearest(&mut self, along: bool) {
        let habits = self.settings.habits.clone();
        let Some(model) = &self.model else { return };
        let bones = if habits.chosen_bones_only { model.selection.bone.all() } else { (0..model.doc.pmx().bones.len()).collect() };
        if bones.is_empty() && self.legacy() {
            self.error = Some(t!("Не выбрана кость.").to_owned());
            return;
        }
        if bones.is_empty() {
            self.say(t!("Выберите кости, между которыми делить вершины"));
            return;
        }
        // При отборе выбранных костей старый редактор принимал место кости в списке выбранных за её номер и
        // привязывал к чужой кости. Это его ошибка, она намеренно не повторена.
        let how = Nearest { along, by_face: habits.weights_by_face };
        let count = self.counted_edit("Привязать к ближайшей кости", Sections::VERTICES, |p, v, _| {
            classic::bind_to_nearest(p, v, &bones, how)
        });
        if self.legacy() {
            self.result(t!("{} вершин с применённым весом.", count));
        }
    }

    // ───────────────────────────── окна ─────────────────────────────

    /// Закрыть все вспомогательные окна.
    pub(super) fn close_windows(&mut self) {
        self.close_viewers();
        let d = &mut self.dialogs;
        for open in [&mut d.display, &mut d.select, &mut d.mask, &mut d.object, &mut d.sets, &mut d.text, &mut d.texture] {
            *open = false;
        }
        for open in [&mut d.morphs, &mut d.poses, &mut d.frames, &mut d.copy_uv, &mut d.decal, &mut self.names.open] {
            *open = false;
        }
        d.paint = false;

        self.tag_rows = None;
        (d.build, self.view.build) = (false, None);
        self.switch_weigher(false);
        self.switch_builder(false);
        self.sculpt = None;
        self.windows = Default::default();
        (self.classic.archive_open, self.classic.clearing) = (false, false);
        self.question = None;
    }
}

#[cfg(test)]
mod tests {
    use super::{numbers_in, row_in};

    #[test]
    fn a_row_from_the_clipboard_has_three_numbers_or_four() {
        for (text, row) in [("1, -2.5,3e1", vec![1.0, -2.5, 30.0]), ("1 2 3", vec![1.0, 2.0, 3.0]), ("1,2,3,4,5", vec![1.0, 2.0, 3.0, 4.0])]
        {
            assert_eq!(row_in(text), Some(row), "{text}");
        }
        for text in ["", "7", "7, 8", "а,2", "посторонний текст"] {
            assert_eq!(row_in(text), None, "{text}");
        }
    }

    #[test]
    fn three_numbers_are_found_in_any_notation() {
        assert_eq!(numbers_in("1.5, -2,3e1"), Some([1.5, -2.0, 30.0]));
        assert_eq!(numbers_in("X:1 Y:2\tZ:3"), Some([1.0, 2.0, 3.0]));
        assert_eq!(numbers_in("1 2"), None);
        assert_eq!(numbers_in("кость"), None);
    }
}
