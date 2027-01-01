//! «Проигрыватель движений» прежнего вида: своя копия модели, свой вид и движения VMD
//! вместе с камерой и освещением.
//!
//! Внутри это такое же приложение, как окно «Трансформации»: позу считает `Stage`, а здесь
//! решают, какой момент показать и когда при этом работает физика.

use std::rc::Rc;

use pmx_anim::{CameraTrack, LightTrack};
use pmx_render::glam::Mat3;

use super::form::player::Windows;
use super::legacy::{SUBMENU, menu_row, split, titled};
use super::stage::{Fix, Stage};
use super::vdt::{Tags, argb, rgb, sampling, written};
use super::*;
use crate::settings::Display;

/// Файл, с которым проигрыватель открывается, — рядом с настройками программы.
const VIEW_FILE: &str = "_VMDView.vdw";
pub(super) const SIZE: egui::Vec2 = egui::vec2(592.0, 534.0);
/// Высота полосы управления под видом.
pub(super) const PANEL: f32 = 64.0;

/// Что берут из файла VMD.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Part {
    Motion,
    Camera,
    Light,
}

pub(super) const PARTS: [Part; 3] = [Part::Motion, Part::Camera, Part::Light];

/// Что возьмут из файла, когда просят `part` или всё сразу.
fn taken(vmd: &Vmd, part: Option<Part>) -> Vec<Part> {
    let has = |one: Part| match one {
        // «Загрузить только движения» одних морфов не берёт.
        Part::Motion => !vmd.bones.is_empty() || part.is_none() && !vmd.morphs.is_empty(),
        Part::Camera => vmd.cameras.as_ref().is_some_and(|k| !k.is_empty()),
        Part::Light => vmd.lights.as_ref().is_some_and(|k| !k.is_empty()),
    };
    PARTS.into_iter().filter(|one| part.is_none_or(|part| part == *one) && has(*one)).collect()
}

/// Чем кончится подготовка фикса.
#[derive(Clone, Copy, PartialEq, Eq)]
enum After {
    Play,
    Save,
}

/// Фикс, который сейчас считают.
struct Making {
    fix: Fix,
    after: After,
}

pub(super) struct Player {
    slave: bool,
    /// Файлы движения, камеры и освещения.
    paths: [Option<PathBuf>; 3],
    pub vmd: Option<Vmd>,
    camera: CameraTrack,
    light: LightTrack,
    pub playing: bool,
    /// Кадры сейчас уходят в файл.
    pub recording: bool,
    clock: f32,
    /// Следующий момент и границы воспроизведения, шестидесятые доли секунды.
    next: u32,
    range: [u32; 2],
    /// Последний кадр движения для этой модели: камера и освещение отдельно.
    length: u32,
    /// Отпечаток мягких тел этой модели.
    weave: Option<u64>,
    /// Последний кадр, показанный кадр и поля «от» и «до»: тридцатые доли секунды.
    pub last: u32,
    pub frame: u32,
    pub ends: [i32; 2],
    pub physics: bool,
    pub fast: bool,
    /// Камеру и освещение ведёт движение.
    pub directs: bool,
    /// Воспроизведение начинается с показанного кадра.
    pub resume: bool,
    pub looped: bool,
    pub show_names: bool,
    pub show_fps: bool,
    /// Показано кадров, с какого времени и сколько вышло за секунду.
    count: (u32, Option<Instant>, u32),
    pub fix: Option<Rc<Fix>>,
    pub fixed: bool,
    making: Option<Making>,
    pub show_making: bool,
    pub fixes: Vec<(String, Rc<Fix>)>,
    warned: bool,
    /// Свет, к которому возвращает «Сброс».
    pub light_home: ([f32; 3], [f32; 3]),
    /// События VME, которые отдал плагин: они идут вместо движения.
    event: Option<vme::Event>,
    view_file: Option<PathBuf>,
    pub windows: Windows,
    /// Окно внутри главного, и щёлкнули последним в него: клавиши его.
    pub keys: bool,
    closed: bool,
}

impl Player {
    fn new(slave: bool, view_file: Option<PathBuf>, light: ([f32; 3], [f32; 3])) -> Self {
        Self {
            slave,
            paths: Default::default(),
            vmd: None,
            camera: CameraTrack::default(),
            light: LightTrack::default(),
            playing: false,
            recording: false,
            clock: 0.0,
            next: 0,
            range: [0; 2],
            length: 0,
            weave: None,
            last: 0,
            frame: 0,
            ends: [0; 2],
            physics: true,
            fast: true,
            directs: false,
            resume: true,
            looped: false,
            show_names: true,
            show_fps: true,
            count: (0, None, 0),
            fix: None,
            fixed: false,
            making: None,
            show_making: true,
            fixes: Vec::new(),
            warned: false,
            light_home: light,
            event: None,
            view_file,
            windows: Windows::default(),
            keys: true,
            closed: false,
        }
    }

    pub fn is_making(&self) -> bool {
        self.making.is_some()
    }

    pub fn has_motion(&self) -> bool {
        self.vmd.is_some()
    }

    /// Идёт ли событие, которое ещё не прошло целиком: до его конца работает только кнопка запуска.
    pub fn runs_event(&self) -> bool {
        self.playing && self.event.as_ref().is_some_and(|e| !e.collected)
    }

    fn name(&self, part: usize) -> String {
        self.paths[part].as_deref().map(file_name).unwrap_or_default()
    }

    /// Последний кадр движения костей и морфов, без камеры и освещения.
    pub fn motion_last(&self) -> u32 {
        self.length
    }

    /// Последний момент, шестидесятые доли секунды.
    fn motion_end(&self) -> u32 {
        self.length * 2
    }

    /// Годится ли фикс для этих движения и модели. Ткань другой модели встала бы не на те вершины, а модели
    /// без мягких тел хватает и костей.
    fn fits(&self, fix: &Fix, bones: usize) -> bool {
        let woven = self.weave.is_none() || self.weave == fix.2;
        woven && fix.0.len() == self.motion_end() as usize + 1 && fix.0[0].len() == bones
    }
}

/// Пункты меню окна.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Act {
    OpenModel,
    Load(Option<Part>),
    Drop(Option<Part>),
    Record,
    SaveFix,
    Fixed,
    MakeFix,
    ShowMaking,
    Fixes,
    Settings,
    ViewLoad,
    ViewSaveAs,
    ViewSave,
    ViewReset,
    Ik,
    Axes,
    Edge,
    Toon(u8),
    Sphere,
    Smooth(u32),
    Shadow,
    OwnShadow,
    FloorShadow,
    Bones,
    PhysicsSettings,
    Physics,
    Shapes,
    List,
    Names,
    ShowFps,
    Fps(bool),
    /// Пункт, который в PMX Editor всегда серый.
    Never,
}

enum Item {
    Line,
    Do(&'static str, &'static str, Act),
    Sub(&'static str, &'static [Item]),
}

use Item::{Do, Line, Sub};

const MENU: [(&str, &[Item]); 4] = [
    (
        "Файл|F",
        &[
            Do("Открыть модель...|O", "Ctrl+P", Act::OpenModel),
            Line,
            Do("Загрузить движение VMD...|L", "Ctrl+O", Act::Load(None)),
            Sub(
                "Загрузить только|R",
                &[
                    Do("Движения...|M", "", Act::Load(Some(Part::Motion))),
                    Do("Камеру...|C", "", Act::Load(Some(Part::Camera))),
                    Do("Свет...|L", "", Act::Load(Some(Part::Light))),
                ],
            ),
            Line,
            Do("Выгрузить движения VMD|I", "Ctrl+I", Act::Drop(None)),
            Sub(
                "Выгрузить только|J",
                &[
                    Do("Движения|M", "", Act::Drop(Some(Part::Motion))),
                    Do("Камеру|C", "", Act::Drop(Some(Part::Camera))),
                    Do("Свет|L", "", Act::Drop(Some(Part::Light))),
                ],
            ),
            Line,
            Do("Запись...|S", "", Act::Record),
            Line,
            Do("Фикс движений без физики|F", "", Act::SaveFix),
            Do("Сохранить текущую позу...|P", "", Act::Never),
        ],
    ),
    (
        "Правка|E",
        &[
            Do("Фикс движений|F", "", Act::Fixed),
            Line,
            Do("Обновить фикс|R", "", Act::MakeFix),
            Do("Фикс при создании|V", "", Act::ShowMaking),
            Line,
            Do("История фиксов...|M", "", Act::Fixes),
        ],
    ),
    (
        "Вид|V",
        &[
            Do("Параметры отображения...|S", "Ctrl+S", Act::Settings),
            Sub(
                "Параметры отображения|F",
                &[
                    Do("Загрузить...|O", "", Act::ViewLoad),
                    Line,
                    Do("Сохранить как...|A", "", Act::ViewSaveAs),
                    Do("Сохранить|S", "", Act::ViewSave),
                    Line,
                    Do("Сброс|I", "", Act::ViewReset),
                ],
            ),
            Line,
            Do("ИК...|K", "", Act::Ik),
            Line,
            Do("Оси и сетка|X", "", Act::Axes),
            Line,
            Do("Контур...|E", "", Act::Edge),
            Sub("Тун-шейдер|T", &[Do("Выкл|N", "", Act::Toon(0)), Do("Тип 1|1", "", Act::Toon(1)), Do("Тип 2|2", "", Act::Toon(2))]),
            Do("Сфера|H", "", Act::Sphere),
            Sub(
                "Сглаживание|M",
                &[
                    Do("Выкл|0", "", Act::Smooth(0)),
                    Line,
                    Do("2х|2", "", Act::Smooth(2)),
                    Do("4х|4", "", Act::Smooth(4)),
                    Do("8х|8", "", Act::Smooth(8)),
                    Do("16х|6", "", Act::Smooth(16)),
                ],
            ),
            Line,
            Do("Параметры тени...|C", "", Act::Shadow),
            Do("Собственная тень|D", "", Act::OwnShadow),
            Do("Падающая тень|L", "", Act::FloorShadow),
            Line,
            Do("Кости|B", "Ctrl+L", Act::Bones),
            Line,
            Do("Параметры физики...|Q", "", Act::PhysicsSettings),
            Do("Включить физику|P", "", Act::Physics),
            Do("Каркасы и Привязки|B", "Ctrl+B", Act::Shapes),
            Line,
            Do("Список движений VMD...|L", "Ctrl+W", Act::List),
        ],
    ),
    (
        "Инфо|I",
        &[
            Do("Имя файла VMD|V", "Ctrl+Q", Act::Names),
            Line,
            Do("FPS|V", "Ctrl+F", Act::ShowFps),
            Do("60 FPS|H", "", Act::Fps(true)),
            Do("30 FPS|L", "", Act::Fps(false)),
        ],
    ),
];

fn each(items: &'static [Item], visit: &mut dyn FnMut(&'static str, Act)) {
    for item in items {
        match item {
            Do(_, keys, act) => visit(keys, *act),
            Sub(_, inner) => each(inner, visit),
            Line => {}
        }
    }
}

/// С чем проигрыватель открывался.
fn fresh_look() -> Display {
    let mut show = Display::classic();
    (show.background, show.light) = (Some([0.0; 3]), [0.2, -0.8, 0.8]);
    (show.ground_shadow, show.self_shadow) = (true, true);
    (show.points, show.marks, show.old.faces) = (false, false, false);
    show
}

pub(super) fn player_window_id() -> egui::ViewportId {
    egui::ViewportId::from_hash_of("проигрыватель движений")
}

// ───────────────────────────── главное окно ─────────────────────────────

impl App {
    /// Приложение внутри окна «Проигрыватель движений».
    pub fn player(&self) -> Option<&App> {
        self.player_app.as_deref()
    }

    pub fn player_mut(&mut self) -> Option<&mut App> {
        self.player_app.as_deref_mut()
    }

    /// Открыть проигрыватель с нынешней моделью; открытый берёт её заново вместе со своими движениями.
    pub(super) fn show_player(&mut self, slave: bool) {
        if self.model.is_none() {
            return;
        }
        let (mut child, first) = self.take_player(slave);
        child.player_stop();
        if let Some(model) = &self.model {
            child.copy_model(model, true);
        }
        child.player_reload();
        if first {
            child.first_clips();
        }
        self.player_app = Some(child);
    }

    /// То же для плагина: модель и движение он даёт свои, а чего не дал, то остаётся прежним.
    pub(super) fn open_player(&mut self, model: Option<(Pmx, PathBuf)>, motion: Option<(Vmd, PathBuf)>) {
        let (mut child, first) = self.take_player(true);
        child.player_stop();
        if let Some((pmx, path)) = model {
            child.settings.habits.archive_auto = false;
            child.install_new(pmx, path);
            child.player_installed();
        }
        if first {
            child.first_clips();
        }
        if let Some((vmd, path)) = motion {
            for part in taken(&vmd, None) {
                child.player_put(&vmd, Some(path.clone()), part);
            }
        }
        self.player_app = Some(child);
    }

    /// Проигрыватель и открыт ли он только что.
    fn take_player(&mut self, slave: bool) -> (Box<App>, bool) {
        let first = self.player_app.is_none();
        let child = self.player_app.take().unwrap_or_else(|| {
            let mut child = App::blank(self.gpu.clone(), Launch::default(), self.settings.clone());
            child.settings.recent.clear();
            child.data_folder = self.data_folder.clone();
            child.enter_look();
            (child.show_bones, child.view.gizmo) = (false, false);
            *child.settings.show_mut() = fresh_look();
            child.edge_shown(true);
            let mut stage = Stage::default();
            (stage.lead, stage.motion, stage.exclude) = (true, true, false);
            child.settings.gravity = stage.form.pull_down();
            child.stage = Some(Box::new(stage));
            let view_file = self.settings_path.as_ref().map(|p| p.with_file_name(VIEW_FILE));
            let show = child.settings.show();
            let light = (show.light_color, show.light);
            child.player = Some(Box::new(Player::new(slave, view_file.clone(), light)));
            if let Some(text) = view_file.and_then(|p| std::fs::read_to_string(p).ok()) {
                child.put_view(&text);
            }
            Box::new(child)
        });
        (child, first)
    }

    pub(super) fn player_window(&mut self, ctx: &egui::Context) {
        if !self.legacy() {
            self.player_app = None;
        }
        let Some(mut child) = self.player_app.take() else { return };
        child.settings.one_window = self.settings.one_window;
        child.take_habits(&self.settings.habits);
        child.settings.language.clone_from(&self.settings.language);
        sabi_ui::classic::set_mark(ctx, 3);
        child.player_ui(ctx);
        crate::pane::owned(ctx, Some(player_window_id()));
        child.player_dialogs(ctx);
        child.old_shadow_ui(ctx);
        child.stage_dialogs(ctx);
        child.messages_ui(ctx);
        sabi_ui::classic::set_mark(ctx, 0);
        child.st().wishes.clear();
        if child.player.as_ref().is_some_and(|p| !p.closed) {
            self.player_app = Some(child);
        }
    }

    pub(super) fn has_player_keys(&self) -> bool {
        self.player_app.as_ref().and_then(|c| c.player.as_ref()).is_some_and(|p| p.keys)
    }

    fn edge_shown(&mut self, on: bool) {
        self.show_edges = on;
        self.show_grid = true;
    }
}

// ───────────────────────────── само окно ─────────────────────────────

impl App {
    pub(super) fn pl(&mut self) -> &mut Player {
        self.player.get_or_insert_with(|| Box::new(Player::new(false, None, Default::default())))
    }

    fn player_ui(&mut self, ctx: &egui::Context) {
        let mut title = t!("Проигрыватель движений").to_owned();
        if self.pl().slave {
            title += &format!(" - {}", t!("Подчинённый режим"));
        }
        let mut builder = egui::ViewportBuilder::default().with_title(title).with_inner_size(SIZE).with_min_inner_size([400.0, 400.0]);
        if let Some(frame) = ctx.input(|i| i.viewport().outer_rect) {
            crate::pane::owned(ctx, None);
            let first = || frame.left_top() + egui::vec2(75.0, 75.0);
            builder = builder.with_position(crate::pane::place(ctx, player_window_id(), first));
        }
        let closed = ctx.show_viewport_immediate(player_window_id(), builder, |ui, class| {
            let ctx = ui.ctx().clone();
            crate::pane::settle(&ctx);
            crate::pane::lead(&ctx, self.view_rules());
            let inside = class == egui::ViewportClass::EmbeddedWindow;
            let focused = inside || ctx.input(|i| i.viewport().focused.unwrap_or(false));
            if inside {
                ui.set_min_size(SIZE);
            }
            self.player_loaded();
            if focused && !self.waits_answer() {
                self.player_input(&ctx, inside);
            }
            self.view_focus = true;
            self.sync_model(&ctx);
            self.run_player(&ctx);
            self.update_stage(&ctx);
            self.update_bones();
            let frame = egui::Frame::new().fill(ui.visuals().panel_fill);
            egui::Panel::top("проигрыватель: меню").frame(frame).show(ui, |ui| self.player_menu(ui));
            egui::Panel::bottom("проигрыватель: управление").frame(frame).exact_size(PANEL).show(ui, |ui| self.player_panel(ui));
            egui::CentralPanel::no_frame().show(ui, |ui| self.viewport_ui(ui));
            self.paint_player_texts(ui);
            self.hold_window(&ctx);
            if ctx.input(|i| i.pointer.any_pressed()) {
                let over = ctx.input(|i| i.pointer.interact_pos()).is_some_and(|at| ui.min_rect().contains(at));
                self.pl().keys = over;
            }
            ctx.input(|i| i.viewport().close_requested()) && !inside
        });
        if closed {
            self.pl().closed = true;
        }
    }

    /// Модель, которую попросили открыть, прочитана.
    fn player_loaded(&mut self) {
        let Some(loading) = &self.loading else { return };
        let outcome = match loading.result.try_recv() {
            Ok(outcome) => outcome,
            Err(std::sync::mpsc::TryRecvError::Empty) => return,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => Err(String::new()),
        };
        self.loading = None;
        match outcome {
            Ok(Outcome::Model(loaded)) => {
                self.settings.habits.archive_auto = false;
                self.install(*loaded);
                self.player_installed();
            }
            _ => self.error = Some(t!("Не удалось загрузить файл модели.").to_owned()),
        }
    }

    fn player_installed(&mut self) {
        (self.show_edges, self.frame_model) = (true, false);
        self.restage();
        self.player_reload();
    }

    fn player_input(&mut self, ctx: &egui::Context, inside: bool) {
        let dropped: Vec<PathBuf> =
            if inside { Vec::new() } else { ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_owned()).collect()) };
        for path in dropped {
            self.player_drop(path, ctx);
        }
        if ctx.text_edit_focused() || egui::Popup::is_any_open(ctx) || (inside && !self.pl().keys) {
            return;
        }
        let mut hit = Vec::new();
        for (at, (_, items)) in MENU.iter().enumerate() {
            if !self.menu_works(at) {
                continue;
            }
            each(items, &mut |keys, act| {
                if commands::parse_keys(keys).is_some_and(|(modifiers, key)| screen::pressed(ctx, modifiers, key)) {
                    hit.push(act);
                }
            });
        }
        for act in hit {
            if self.player_state(act).1 {
                self.player_do(act, ctx);
            }
        }
    }

    /// Файл, брошенный в окно.
    pub fn player_drop(&mut self, path: PathBuf, ctx: &egui::Context) {
        let busy = self.player.as_ref().is_none_or(|p| p.playing || p.is_making());
        if busy {
            return;
        }
        let end = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        match end.as_str() {
            "pmd" | "pmx" if !self.pl().slave => self.loading = Some(loader::start(path, self.prepare_options(), true, None, ctx.clone())),
            "vmd" => self.player_load(path, None),
            _ => {}
        }
    }

    /// Доступно ли меню: пока движение играет, «Файл» и «Инфо» серые, а пока готовят фикс — все.
    /// С событиями плагина до закрытия окна серая и «Правка».
    fn menu_works(&self, at: usize) -> bool {
        self.player.as_ref().is_some_and(|p| !p.is_making() && (!p.playing || at == 1 || at == 2) && (at != 1 || p.event.is_none()))
    }

    fn player_menu(&mut self, ui: &mut egui::Ui) {
        egui::MenuBar::new().ui(ui, |ui| {
            for (at, (title, items)) in MENU.iter().enumerate() {
                let (name, key) = split(title);
                let works = self.menu_works(at);
                let ink = if works { Color32::BLACK } else { Color32::from_gray(150) };
                let shown = ui.add_enabled_ui(works, |ui| ui.menu_button(titled(name, key, ink), |ui| self.player_items(ui, items))).inner;
                let told = t!("Проигрыватель: {}", name);
                shown.response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, works, told.as_str()));
                if works && key.is_some_and(|k| ui.input_mut(|i| i.consume_key(egui::Modifiers::ALT, k))) {
                    egui::Popup::open_id(ui.ctx(), egui::Popup::default_response_id(&shown.response));
                }
            }
        });
    }

    fn player_items(&mut self, ui: &mut egui::Ui, items: &'static [Item]) {
        ui.spacing_mut().item_spacing.y = 0.0;
        let ctx = ui.ctx().clone();
        for item in items {
            match item {
                Line => drop(ui.separator()),
                Do(label, keys, act) => {
                    let (on, enabled) = self.player_state(*act);
                    if menu_row(ui, label, keys, on, enabled).clicked() {
                        ui.close();
                        self.player_do(*act, &ctx);
                    }
                }
                Sub(label, inner) => {
                    let row = menu_row(ui, label, SUBMENU, None, true);
                    egui::containers::menu::SubMenu::new().show(ui, &row, |ui| self.player_items(ui, inner));
                }
            }
        }
    }

    /// Включён ли пункт и можно ли его нажать.
    fn player_state(&self, act: Act) -> (Option<bool>, bool) {
        let Some(p) = &self.player else { return (None, false) };
        let show = self.settings.show();
        let on = match act {
            Act::OpenModel => return (None, !p.slave),
            Act::Never => return (None, false),
            Act::Fixed => p.fixed,
            Act::ShowMaking => p.show_making,
            Act::Axes => self.show_grid,
            Act::Toon(kind) => kind == if show.old.toon > 2 { 1 } else { show.old.toon },
            Act::Sphere => show.old.sphere,
            Act::Smooth(count) => {
                let now = if show.old.smooth { show.old.samples } else { 0 };
                return (Some(count == now), count == 0 || self.sample_counts().contains(&count));
            }
            Act::OwnShadow => show.self_shadow,
            Act::FloorShadow => show.ground_shadow,
            Act::Bones => self.show_bones,
            Act::Physics => p.physics,
            Act::Shapes => self.show_bodies,
            Act::Names => p.show_names,
            Act::ShowFps => p.show_fps,
            Act::Fps(fast) => return (Some(p.fast == fast), p.event.is_none()),
            Act::List => self.stage.as_ref().is_some_and(|s| s.form.motions),
            _ => return (None, true),
        };
        (Some(on), true)
    }

    pub(super) fn player_do(&mut self, act: Act, ctx: &egui::Context) {
        match act {
            Act::Never => {}
            Act::OpenModel => {
                let picked = self.dialog_here().add_filter("PMX/PMD", &["pmx", "pmd"]).add_filter(t!("Все файлы"), &["*"]);
                if let Some(path) = picked.pick_file() {
                    self.player_drop(path, ctx);
                }
            }
            Act::Load(part) => {
                if let Some(path) = self.vmd_dialog(part).pick_file() {
                    self.player_load(path, part);
                }
            }
            Act::Drop(part) => {
                let ask = match part {
                    None => t!("Сбросить все движения?"),
                    Some(Part::Motion) => t!("Сбросить модель движения?"),
                    Some(Part::Camera) => t!("Сбросить движения камеры?"),
                    Some(Part::Light) => t!("Сбросить движения света?"),
                };
                self.confirm(ask, ctx, move |a, _| {
                    PARTS.into_iter().filter(|p| part.is_none_or(|one| one == *p)).for_each(|p| a.player_put(&Vmd::default(), None, p));
                });
            }
            Act::Record => self.open_record(),
            Act::SaveFix => {
                if !self.pl().has_motion() {
                    return;
                }
                if self.pl().fix.is_none() {
                    let text = t!("Не было создано фиксов движений. Создать?");
                    return self.confirm(text, ctx, |a, _| a.make_fix(After::Save));
                }
                self.save_fix_as();
            }
            Act::Fixed => {
                let on = !self.pl().fixed;
                self.set_fixed(on);
            }
            Act::MakeFix => self.make_fix(After::Play),
            Act::ShowMaking => self.pl().show_making ^= true,
            Act::Fixes => self.pl().windows.fixes = true,
            Act::Settings => self.pl().windows.settings = true,
            Act::ViewLoad => {
                let known = self.pl().view_file.clone();
                let folder = known.as_deref().and_then(Path::parent).map(Path::to_owned).unwrap_or_default();
                let dialog = view_dialog().set_directory(folder).set_file_name(VIEW_FILE);
                if let Some(path) = dialog.pick_file()
                    && !std::fs::read_to_string(path).is_ok_and(|text| self.put_view(&text))
                {
                    self.error = Some(t!("Не удалось загрузить.").to_owned());
                }
            }
            Act::ViewSaveAs => {
                let known = self.pl().view_file.clone();
                let dialog = known.as_deref().and_then(Path::parent).map_or_else(view_dialog, |f| view_dialog().set_directory(f));
                if let Some(path) = dialog.save_file() {
                    self.write_view(&path);
                }
            }
            Act::ViewSave => self.confirm(t!("Перезаписать стандартные параметры?"), ctx, |a, _| {
                if let Some(path) = a.pl().view_file.clone() {
                    a.write_view(&path);
                }
            }),
            Act::ViewReset => self.confirm(t!("Сбросить параметры отображения?"), ctx, |a, _| {
                a.put_view("<ViewSettingData />");
            }),
            Act::Ik => self.pl().windows.ik = true,
            Act::Axes => self.show_grid ^= true,
            Act::Edge => self.pl().windows.edge = true,
            Act::Toon(kind) => self.settings.show_mut().old.toon = kind,
            Act::Sphere => self.settings.show_mut().old.sphere ^= true,
            Act::Smooth(count) => {
                let old = &mut self.settings.show_mut().old;
                old.smooth = count > 0;
                if old.smooth {
                    old.samples = count;
                }
            }
            Act::Shadow => self.open_old_shadow(),
            Act::OwnShadow => self.settings.show_mut().self_shadow ^= true,
            Act::FloorShadow => self.settings.show_mut().ground_shadow ^= true,
            Act::Bones => self.show_bones ^= true,
            Act::PhysicsSettings => self.st().form.physics = true,
            Act::Physics => self.pl().physics ^= true,
            Act::Shapes => {
                self.show_bodies ^= true;
                self.show_joints = self.show_bodies;
            }
            Act::List => self.st().form.motions ^= true,
            Act::Names => self.pl().show_names ^= true,
            Act::ShowFps => self.pl().show_fps ^= true,
            Act::Fps(fast) => self.pl().fast = fast,
        }
    }

    /// Окно выбора движения: в папке прежнего файла этой части, а без `part` — первого из взятых.
    pub(super) fn vmd_dialog(&self, part: Option<Part>) -> sabi_ui::files::FileDialog {
        let dialog = sabi_ui::files::FileDialog::new().add_filter(t!("Файлы движений VMD"), &["vmd"]).add_filter(t!("Все файлы"), &["*"]);
        let paths = self.player.as_ref().map_or(&[][..], |p| &p.paths);
        let known = match part {
            Some(part) => paths.get(part as usize).and_then(Option::as_deref),
            None => paths.iter().flatten().next().map(PathBuf::as_path),
        };
        known.and_then(Path::parent).map_or(dialog.clone(), |folder| dialog.set_directory(folder))
    }

    /// Надписи поверх вида: высота, текст и цвет.
    pub fn player_texts(&self) -> Vec<(f32, String, Color32)> {
        let Some(p) = &self.player else { return Vec::new() };
        let mut out = Vec::new();
        if p.show_fps {
            // Стоящую картинку PMX Editor перерисовывал с полной скоростью, здесь она ждёт перемен.
            let rate = if p.playing { p.count.2 } else { 30 << u32::from(p.fast) };
            out.push((20.0, rate.to_string(), Color32::from_rgb(255, 255, 0)));
        }
        if p.show_names {
            let sky = Color32::from_rgb(135, 206, 235);
            // У света в PMX Editor лишний пробел.
            let titles = [(t!("Движение"), " - "), (t!("Камера"), " - "), (t!("Свет"), "  - ")];
            let named = titles.into_iter().enumerate();
            out.extend(named.map(|(at, (title, dash))| (60.0 + at as f32 * 20.0, format!("{title}{dash}{}", p.name(at)), sky)));
        }
        out
    }

    fn paint_player_texts(&self, ui: &egui::Ui) {
        let view = self.view_rect;
        let painter = ui.painter().with_clip_rect(view);
        for (y, text, color) in self.player_texts() {
            painter.text(view.min + egui::vec2(20.0, y), egui::Align2::LEFT_TOP, text, egui::FontId::proportional(14.0), color);
        }
    }

    /// Те же надписи на готовом кадре записи.
    pub(super) fn stamp(&self, ctx: &egui::Context, image: &mut image::RgbaImage) {
        let scale = ctx.pixels_per_point();
        for (top, text, color) in self.player_texts() {
            let galley = ctx.fonts_mut(|f| f.layout_no_wrap(text, egui::FontId::proportional(14.0), color));
            let atlas = ctx.fonts(|f| f.image());
            for row in &galley.rows {
                for glyph in &row.glyphs {
                    let uv = glyph.uv_rect;
                    let from = (row.pos + glyph.pos.to_vec2() + uv.offset) * scale;
                    for y in uv.min[1]..uv.max[1] {
                        for x in uv.min[0]..uv.max[0] {
                            let part = f32::from(atlas[(usize::from(x), usize::from(y))].a()) / 255.0;
                            let at = [20.0 + from.x + f32::from(x - uv.min[0]), top + from.y + f32::from(y - uv.min[1])];
                            let Some(pixel) = image.get_pixel_mut_checked(at[0].round() as u32, at[1].round() as u32) else { continue };
                            for (c, own) in color.to_array().into_iter().enumerate() {
                                pixel.0[c] = (f32::from(own) * part + f32::from(pixel.0[c]) * (1.0 - part)).round() as u8;
                            }
                        }
                    }
                }
            }
        }
    }

    // ───────────────────────────── движения ─────────────────────────────

    fn player_read(&mut self, path: &Path) -> Option<Vmd> {
        let read = std::fs::read(path).map_err(|e| e.to_string()).and_then(|b| Vmd::from_bytes(&b).map_err(|e| e.to_string()));
        read.map_err(|message| self.error = Some(format!("{}: {message}", file_name(path)))).ok()
    }

    /// Прочитать файл и взять из него одно или всё. Чего в файле нет, то остаётся как было.
    pub(super) fn player_load(&mut self, path: PathBuf, part: Option<Part>) {
        let Some(vmd) = self.player_read(&path) else { return };
        self.player_stop();
        for one in taken(&vmd, part) {
            self.player_put(&vmd, Some(path.clone()), one);
        }
    }

    /// Поставить движение, камеру или освещение; без пути — убрать.
    fn player_put(&mut self, vmd: &Vmd, path: Option<PathBuf>, part: Part) {
        let here = path.is_some();
        // Движение плагина без имени файла забывает фиксы, как и убранное.
        let named = path.as_ref().is_some_and(|p| !p.as_os_str().is_empty());
        self.pl().paths[part as usize] = path;
        match part {
            Part::Motion => {
                let own = here.then(|| Motion::for_editor(vmd));
                let length = own.as_ref().zip(self.model.as_ref()).map_or(0, |(own, m)| own.last_frame_of(m.doc.pmx()));
                let weave = self.model.as_ref().and_then(|m| pmx_physics::cloth::stamp(m.doc.pmx()));
                let p = self.pl();
                (p.fixed, p.vmd, p.length, p.weave) = (false, here.then(|| vmd.clone()), length, weave);
                if !named {
                    p.fix = None;
                    p.fixes.clear();
                }
                let stage = self.st();
                stage.own = own;
                (stage.fix, stage.again, stage.home) = (None, false, true);
                stage.queue.clear();
                stage.led.clear();
                stage.led_ik.clear();
                stage.ik_off.fill(false);
                if let Some(playback) = &mut self.playback {
                    playback.driven.fill(None);
                    (playback.physics, playback.soft) = (None, None);
                }
                // Первый кадр считается вместе с физикой, тела идут к нему с исходных мест модели.
                self.player_pose(0, here);
                let queue = &mut self.st().queue;
                if queue.is_empty() {
                    queue.push(0);
                }
                self.pass_stage(0.0);
            }
            // Камеру и освещение только запоминают: картинку они меняют со следующим кадром.
            Part::Camera => self.pl().camera = CameraTrack::from_vmd(vmd),
            // Убранное освещение остаётся каким было: исходное возвращает «Сброс» в параметрах отображения.
            Part::Light => self.pl().light = LightTrack::from_vmd(vmd),
        }
        let p = self.pl();
        p.last = p.camera.last_frame().max(p.light.last_frame()).max(p.motion_end() / 2);
        (p.frame, p.ends) = (0, [0, p.last as i32]);
    }

    /// Прочитать файлы движений заново: модель сменилась. Движение при этом не выгружают,
    /// и фиксы остаются, а файл, которого сейчас нет, не забывается.
    fn player_reload(&mut self) {
        let p = self.pl();
        let paths = p.paths.clone();
        let kept = paths[Part::Motion as usize].is_some().then(|| (std::mem::take(&mut p.fixes), p.fix.take()));
        self.player_put(&Vmd::default(), None, Part::Motion);
        let p = self.pl();
        p.paths.clone_from(&paths);
        if let Some(kept) = kept {
            (p.fixes, p.fix) = kept;
        }
        for (path, part) in paths.into_iter().zip(PARTS) {
            if let Some(path) = path.filter(|p| p.is_file())
                && let Some(vmd) = self.player_read(&path)
            {
                self.player_put(&vmd, Some(path), part);
            }
        }
    }

    // ───────────────────────────── время ─────────────────────────────

    /// Показать момент: поза, а с «Режиссёром» камера и освещение.
    pub(super) fn player_show(&mut self, at: u32) {
        let moves = self.pl().playing || self.pl().recording;
        let shot = self.player_pose(at, moves);
        let p = self.pl();
        // Идущее событие ведёт камеру и без «Режиссёра», а прошедшее уступает её загруженному движению.
        let runs = p.event.as_ref().is_some_and(|e| !e.collected);
        let time = at as f32 / 2.0;
        let (camera, light) = match &shot {
            Some(shot) if runs || (p.directs && p.camera.is_empty()) => (shot.camera, shot.light),
            _ if p.directs && !runs => (p.camera.at(time), p.light.at(time)),
            _ => (None, None),
        };
        if let Some(camera) = camera {
            self.settings.show_mut().fov = camera.fov.clamp(1.0, 179.0);
            self.camera.set_fov(camera.fov.clamp(1.0, 179.0).to_radians());
            self.camera.place(camera.eye, camera.target, camera.up);
        }
        if let Some((color, way)) = light {
            let show = self.settings.show_mut();
            (show.light_color, show.light) = (color.into(), way.into());
        }
    }

    /// Поставить в очередь позу момента; `moves` — считать её вместе с физикой, если та включена.
    /// Возвращает кадр события, если проигрывают его.
    fn player_pose(&mut self, at: u32, moves: bool) -> Option<vme::Shot> {
        let p = self.pl();
        p.frame = at / 2;
        let shot = p.event.as_mut().map(|e| e.show(at / 2));
        let (moved, fix) = (p.has_motion() || shot.is_some(), p.fix.clone().filter(|_| p.fixed && shot.is_none()));
        let (physics, fast) = (p.physics && moves && shot.is_none(), p.fast);
        let drape = p.physics && fix.as_ref().is_some_and(|fix| fix.2 == p.weave);
        let stage = self.st();
        stage.posing = shot.as_ref().map(|shot| shot.posing.clone());
        (stage.fix, stage.drape, stage.physics, stage.fps60) = (fix, drape, physics, fast);
        if moved {
            stage.queue.push(at);
        }
        shot
    }

    pub(super) fn player_toggle(&mut self) {
        if self.pl().playing { self.player_stop() } else { self.player_start() }
    }

    pub fn player_start(&mut self) {
        let bones = self.model.as_ref().map_or(0, |m| m.doc.pmx().bones.len());
        let p = self.pl();
        if p.playing || p.is_making() {
            return;
        }
        if let Some(event) = p.event.as_mut().filter(|e| !e.collected) {
            event.restart();
            (p.range, p.next, p.fast) = ([0, event.count * 2], 0, false);
            (p.clock, p.count, p.playing) = (1.0, (0, None, 0), true);
            return;
        }
        let [from, to] = p.ends.map(|n| n.max(0) as u32);
        let end = p.event.as_ref().map_or(p.last, |e| e.count) * 2;
        p.range = [(from.min(to) * 2).min(end), (from.max(to) * 2).min(end)];
        let here = p.frame * 2;
        let stood = p.next;
        p.next = if p.resume && here < p.range[1] { here } else { p.range[0] };
        let goes_on = p.next == here;
        (p.clock, p.count) = (1.0, (0, None, 0));
        p.fixed &= p.fix.as_ref().is_some_and(|fix| p.fits(fix, bones));
        p.playing = true;
        if p.event.is_some() {
            return;
        }
        let first = (p.physics && !p.fixed && p.has_motion() && p.next != stood).then_some(p.next);
        // Кадр, который поставили и ещё не посчитали, остаётся без физики.
        if !self.st().queue.is_empty() {
            self.pass_stage(0.0);
        }
        // Ткани в показанных костях нет, и с паузы она продолжает оттуда, где висит.
        self.settle_bodies(self.cloth_hangs());
        // После паузы первый кадр считается вместе с физикой лишний раз, и тела встают уже по нему.
        if let Some(at) = first {
            self.player_show(at);
            self.pass_stage(0.0);
            self.settle_bodies(goes_on);
        }
    }

    /// Отдать проигрывателю события плагина. Пойдут они, когда нажмут на запуск.
    pub(super) fn player_event(&mut self, event: vme::Event) {
        let p = self.pl();
        p.last = event.count;
        (p.frame, p.ends, p.fast, p.making) = (0, [0, p.last as i32], false, None);
        p.event = Some(event);
    }

    /// Событие прошло: дальше его играют как движение, с начала.
    fn end_event(&mut self) {
        let p = self.pl();
        if let Some(event) = &mut p.event {
            event.collected = true;
            p.directs |= event.directs();
        }
        self.player_stop();
        self.player_show(0);
    }

    pub fn player_stop(&mut self) {
        self.pl().playing = false;
    }

    /// Поставить кадр ползунком или полем.
    pub(super) fn player_seek(&mut self, frame: u32) {
        let p = self.pl();
        p.frame = frame.min(p.last);
        p.next = p.frame * 2;
        if p.playing && !p.fixed {
            self.settle_bodies(self.cloth_hangs());
        } else {
            let at = p.next;
            self.player_show(at);
        }
    }

    fn run_player(&mut self, ctx: &egui::Context) {
        if self.pl().is_making() {
            self.go_on_making();
            ctx.request_repaint();
            return;
        }
        if !self.pl().playing {
            self.st().physics = false;
            return;
        }
        let passed = ctx.input(|i| i.stable_dt).min(0.25);
        let p = self.pl();
        let step = if p.fast { 1 } else { 2 };
        p.clock += passed * 60.0 / step as f32;
        let whole = p.clock.floor();
        p.clock -= whole;
        let whole = whole as u32;
        // Не успевая, проигрыватель пропускает кадры, но время не растягивает. У события кадры идут все.
        if !p.runs_event() {
            p.next += whole.saturating_sub(4) * step;
        }
        for _ in 0..whole.min(4) {
            let p = self.pl();
            if p.next > p.range[1] {
                if p.runs_event() {
                    self.end_event();
                    break;
                }
                if p.looped {
                    p.next = p.range[0];
                    // Тела встают заново на каждом круге, даже когда кругов за один показ несколько.
                    if !self.st().queue.is_empty() {
                        self.pass_stage(0.0);
                    }
                    self.st().again = true;
                } else {
                    let end = p.range[1];
                    self.player_show(end);
                    self.player_stop();
                    break;
                }
            }
            let at = self.pl().next;
            self.player_show(at);
            self.pl().next += step;
        }
        let count = &mut self.pl().count;
        count.0 += u32::from(whole > 0);
        if count.1.get_or_insert_with(Instant::now).elapsed().as_secs_f32() >= 1.0 {
            *count = (0, Some(Instant::now()), count.0);
        }
        ctx.request_repaint();
    }

    // ───────────────────────────── фикс ─────────────────────────────

    fn set_fixed(&mut self, on: bool) {
        let bones = self.model.as_ref().map_or(0, |m| m.doc.pmx().bones.len());
        let p = self.pl();
        if on && !p.fix.as_ref().is_some_and(|fix| p.fits(fix, bones)) {
            return self.make_fix(After::Play);
        }
        // Картинка меняется со следующим кадром.
        p.fixed = on;
    }

    fn make_fix(&mut self, after: After) {
        self.player_stop();
        let p = self.pl();
        p.fixed = false;
        p.making = Some(Making { fix: Fix(Vec::new(), Vec::new(), p.weave), after });
        let stage = self.st();
        (stage.fix, stage.again) = (None, true);
        stage.queue.clear();
    }

    /// Посчитать столько кадров фикса, сколько успеется, не останавливая окно.
    fn go_on_making(&mut self) {
        let started = Instant::now();
        let end = self.pl().motion_end();
        let Some(mut stage) = self.stage.take() else { return };
        let Some(mut making) = self.pl().making.take() else { return };
        let (physics, fast) = (self.pl().physics, self.pl().fast);
        (stage.physics, stage.fps60, stage.posing) = (physics, true, None);
        stage.home = making.fix.0.is_empty();
        let mut seen = None;
        while making.fix.0.len() <= end as usize && started.elapsed().as_millis() < 25 {
            stage.queue = vec![making.fix.0.len() as u32];
            let Some(ready) = self.stage_pose(&mut stage, 0.0) else { break };
            making.fix.0.push(ready.0.global.iter().map(|m| (m.w_axis.truncate(), turn(m))).collect());
            making.fix.1.push(stage.cloth.clone());
            seen = Some(ready);
        }
        let done = making.fix.0.len() > end as usize || seen.is_none();
        (stage.physics, stage.fps60) = (false, fast);
        self.stage = Some(stage);
        if self.pl().show_making
            && let Some((pose, weights, passed)) = seen
        {
            let p = self.pl();
            p.frame = (making.fix.0.len() as u32 - 1) / 2;
            // Номер кадра идёт и в поле «от» и остаётся там: следующий запуск пойдёт с конца, как в PMX Editor.
            p.ends[0] = p.frame as i32;
            self.show_posed(pose, passed, weights);
        }
        if !done {
            self.pl().making = Some(making);
            return;
        }
        let fix = Rc::new(making.fix);
        let p = self.pl();
        let name = format!("Fix{} | {}", p.fixes.len() + 1, crate::clock::time());
        p.fixes.insert(0, (name, fix.clone()));
        p.fixes.truncate(p.windows.most.max(1));
        (p.fix, p.fixed) = (Some(fix), true);
        self.player_show(0);
        if making.after == After::Save {
            self.save_fix_as();
        }
    }

    /// Взять фикс из истории.
    pub(super) fn choose_fix(&mut self, at: usize) {
        let p = self.pl();
        if at >= p.fixes.len() {
            return;
        }
        let one = p.fixes.remove(at);
        p.fix = Some(one.1.clone());
        p.fixes.insert(0, one);
    }

    /// Показан ли фикс: тогда тел и соединений не видно.
    pub(super) fn shows_fix(&self) -> bool {
        self.player.as_ref().is_some_and(|p| p.fixed)
    }

    fn save_fix_as(&mut self) {
        if !std::mem::replace(&mut self.pl().warned, true) {
            let text = t!(
                "Переход к нефизическим движениям могут быть неправильные результаты в зависимости от состояния.\n※Можно попробовать отключить ИК."
            );
            return self.warn(text, |a, _| a.save_fix_as());
        }
        let known = self.pl().paths[0].clone().unwrap_or_default();
        let name = format!("{}_fix.vmd", known.file_stem().unwrap_or_default().to_string_lossy());
        let folder = known.parent().map(Path::to_owned).unwrap_or_default();
        let dialog =
            sabi_ui::files::FileDialog::new().set_directory(folder).set_file_name(name).add_filter(t!("Файлы движений VMD"), &["vmd"]);
        if let Some(path) = dialog.save_file() {
            let done = self.write_fix(&path);
            self.result(if done { t!("Запись завершена.") } else { t!("Не удалось сохранить.") });
        }
    }

    /// Записать движение, в котором физика уже посчитана: кости, которые она вела, получают ключ на каждом кадре.
    pub fn write_fix(&self, path: &Path) -> bool {
        let Some((player, model)) = self.player.as_ref().zip(self.model.as_ref()) else { return false };
        let Some((fix, vmd)) = player.fix.as_ref().zip(player.vmd.as_ref()) else { return false };
        std::fs::write(path, without_physics(vmd, fix, model.doc.pmx()).to_bytes()).is_ok()
    }
}

fn turn(m: &pmx_render::glam::Mat4) -> Quat {
    let own = Mat3::from_mat4(*m);
    Quat::from_mat3(&Mat3::from_cols(own.x_axis.normalize_or_zero(), own.y_axis.normalize_or_zero(), own.z_axis.normalize_or_zero()))
        .normalize()
}

fn without_physics(vmd: &Vmd, fix: &Fix, pmx: &Pmx) -> Vmd {
    let led: std::collections::BTreeSet<usize> = pmx
        .rigid_bodies
        .iter()
        .filter(|body| body.mode != pmx::BodyMode::Static)
        .filter_map(|body| usize::try_from(body.bone).ok().filter(|b| *b < pmx.bones.len()))
        .collect();
    let names: std::collections::HashSet<&str> = led.iter().map(|b| pmx.bones[*b].name.as_str()).collect();
    let mut out = vmd.clone();
    out.bones.retain(|key| !names.contains(key.name.text().as_str()));
    let home = |bone: usize| Vec3::from(pmx.bones[bone].position);
    for (frame, places) in fix.0.iter().step_by(2).enumerate() {
        for &bone in led.iter().filter(|b| **b < places.len()) {
            let (at, way) = places[bone];
            let parent = usize::try_from(pmx.bones[bone].parent).ok().filter(|p| *p < places.len());
            let (translation, rotation) = match parent {
                Some(parent) => {
                    let (from, above) = places[parent];
                    (above.inverse() * (at - from) - (home(bone) - home(parent)), above.inverse() * way)
                }
                None => (at - home(bone), way),
            };
            out.bones.push(vmd::BoneKey {
                name: pmx.bones[bone].name.as_str().into(),
                frame: frame as u32,
                position: translation.into(),
                rotation: rotation.normalize().into(),
                interpolation: vmd::BoneKey::pack([[20, 20, 107, 107]; 4], false),
            });
        }
    }
    out
}

// ───────────────────────────── файл параметров ─────────────────────────────

fn view_dialog() -> sabi_ui::files::FileDialog {
    sabi_ui::files::FileDialog::new().add_filter(t!("Файлы конфигурации VMDView"), &["vdw"]).add_filter(t!("Все файлы"), &["*"])
}

const SHADOW_SIDES: [u32; 4] = [512, 1024, 2048, 4096];

impl App {
    fn write_view(&mut self, path: &Path) {
        let text = self.view_text();
        self.write_look(path, &text);
    }

    /// Параметры отображения в том виде, в каком их писал PMX Editor.
    pub fn view_text(&self) -> String {
        let (show, old) = (self.settings.show(), &self.settings.show().old);
        let Some((p, stage)) = self.player.as_ref().zip(self.stage.as_ref()) else { return String::new() };
        let shadow = &old.shadow;
        let (acceleration, times, way) = stage.form.gravity;
        let side = SHADOW_SIDES.iter().position(|s| *s == shadow.size).unwrap_or(2);
        let rows: Vec<(&str, String)> = vec![
            ("BackColor", argb(show.background.unwrap_or_default()).to_string()),
            ("AmbientColor", argb(old.ambient).to_string()),
            ("LightColor", argb(show.light_color).to_string()),
            ("LightDirX", show.light[0].to_string()),
            ("LightDirY", show.light[1].to_string()),
            ("LightDirZ", show.light[2].to_string()),
            ("ViewSize", "1".to_owned()),
            ("ViewY", show.fov.to_string()),
            ("ZNear", old.depth[0].to_string()),
            ("ZFar", old.depth[1].to_string()),
            ("MultiSamples", sampling(show)),
            ("ToonMode", old.toon.to_string()),
            ("Sphere", old.sphere.to_string()),
            ("EdgeSize", show.edge_scale.to_string()),
            ("SelfShadow", show.self_shadow.to_string()),
            ("FloorShadow", show.ground_shadow.to_string()),
            ("ShowAxis", self.show_grid.to_string()),
            ("ShowVMDName", p.show_names.to_string()),
            ("ShowFPS", p.show_fps.to_string()),
            ("FPS", (if p.fast { 60 } else { 30 }).to_string()),
            ("ShowBone", self.show_bones.to_string()),
            ("Gravity", acceleration.to_string()),
            ("GravityScale", times.to_string()),
            ("Gravity_DirX", way[0].to_string()),
            ("Gravity_DirY", way[1].to_string()),
            ("Gravity_DirZ", way[2].to_string()),
            ("Physics", p.physics.to_string()),
            ("ShowPhysicsObject", self.show_bodies.to_string()),
            ("ShadowZSize", side.to_string()),
            ("ShadowBlur", shadow.blur.to_string()),
            ("ShadowMargin", shadow.margin.to_string()),
            ("ShadowBlurStrength", shadow.spread.to_string()),
            ("ShadowSelfStrength", shadow.own.to_string()),
            ("ShadowFloorStrength", shadow.floor.to_string()),
            ("ShadowRegionAuto", (!shadow.manual).to_string()),
            ("ShadowRegionOrgX", shadow.middle[0].to_string()),
            ("ShadowRegionOrgY", shadow.middle[1].to_string()),
            ("ShadowRegionOrgZ", shadow.middle[2].to_string()),
            ("ShadowRegionSize", shadow.range.to_string()),
            ("MaterialType", old.shaded.to_string()),
        ];
        written(&rows)
    }

    /// Прочитать такие параметры; чего в файле нет, то становится обычным. `false` — это не тот файл.
    pub fn put_view(&mut self, text: &str) -> bool {
        let Some(tags) = Tags::read(text) else { return false };
        let num = |name: &str, usual: f32| tags.num(name, usual);
        let whole = |name: &str, usual: i32| tags.whole(name, usual);
        let flag = |name: &str, usual: bool| tags.flag(name, usual);
        let known = self.sample_counts();
        let show = self.settings.show_mut();
        show.background = Some(rgb(whole("BackColor", -16_777_216)));
        show.light_color = rgb(whole("LightColor", -8_421_505));
        show.light = [num("LightDirX", 0.2), num("LightDirY", -0.8), num("LightDirZ", 0.8)];
        show.fov = num("ViewY", 45.0).clamp(1.0, 179.0);
        show.edge_scale = num("EdgeSize", 1.0);
        show.self_shadow = flag("SelfShadow", false);
        show.ground_shadow = flag("FloorShadow", false);
        tags.smooth(show, &known);
        let old = &mut show.old;
        old.ambient = rgb(whole("AmbientColor", -1));
        old.depth = [num("ZNear", 1.0).max(1e-3), num("ZFar", 100_000.0).max(1.0)];
        old.toon = whole("ToonMode", 1).clamp(0, 2) as u8;
        old.sphere = flag("Sphere", true);
        old.shaded = flag("MaterialType", true);
        let shadow = &mut old.shadow;
        shadow.size = SHADOW_SIDES[whole("ShadowZSize", 2).clamp(0, 3) as usize];
        shadow.blur = flag("ShadowBlur", true);
        shadow.margin = num("ShadowMargin", 0.003);
        shadow.spread = num("ShadowBlurStrength", 45.0);
        shadow.own = num("ShadowSelfStrength", 0.3);
        shadow.floor = num("ShadowFloorStrength", 0.7);
        shadow.manual = !flag("ShadowRegionAuto", true);
        shadow.middle = [num("ShadowRegionOrgX", 0.0), num("ShadowRegionOrgY", 5.0), num("ShadowRegionOrgZ", 5.0)];
        shadow.range = num("ShadowRegionSize", 20.0);
        let light = (show.light_color, show.light);
        self.show_grid = flag("ShowAxis", true);
        self.show_bones = flag("ShowBone", false);
        self.show_bodies = flag("ShowPhysicsObject", false);
        self.show_joints = self.show_bodies;
        let gravity = (
            num("Gravity", 9.81),
            num("GravityScale", 5.0),
            [num("Gravity_DirX", 0.0), num("Gravity_DirY", -1.0), num("Gravity_DirZ", 0.0)],
        );
        self.st().form.gravity = gravity;
        self.settings.gravity = self.st().form.pull_down();
        let p = self.pl();
        p.light_home = light;
        p.show_names = flag("ShowVMDName", true);
        p.show_fps = flag("ShowFPS", true);
        p.fast = whole("FPS", 60) == 60;
        p.physics = flag("Physics", true);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_motion_means_bones() {
        let key = |name: &str| vmd::MorphKey { name: name.into(), frame: 0, weight: 1.0 };
        let mut vmd = Vmd { morphs: vec![key("あ")], ..Vmd::default() };
        assert_eq!(taken(&vmd, None), [Part::Motion]);
        assert_eq!(taken(&vmd, Some(Part::Motion)), [], "одних морфов мало");
        assert_eq!(taken(&vmd, Some(Part::Camera)), []);
        let camera = vmd::CameraKey {
            frame: 0,
            distance: -45.0,
            position: [0.0; 3],
            rotation: [0.0; 3],
            interpolation: [20; 24],
            fov: 30,
            orthographic: 0,
        };
        vmd.cameras = Some(vec![camera]);
        assert_eq!(taken(&vmd, Some(Part::Camera)), [Part::Camera]);
        assert_eq!(taken(&vmd, None), [Part::Motion, Part::Camera]);
    }
}
