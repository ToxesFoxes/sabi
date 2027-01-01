//! «Редактор морфа» прежнего вида: слева модель, которую лепят, справа — проверка
//! морфа ползунком. Морф — разница между левой моделью и открытой; пока окно
//! открыто, остальная программа ждёт.

use pmx_doc::morphs::shape;

use super::form::entry::{ENTRY, Entry};
use super::legacy::{Face, SUBMENU, edge, flat_button, menu_row, split, strip, titled, told, word};
use super::select::SelectTool;
use super::*;
use crate::settings::Habits;

const SIZE: egui::Vec2 = egui::vec2(858.0, 562.0);
/// Метки окон левого и правого видов.
const MARKS: [u8; 2] = [4, 5];
const PANELS: [pmx::MorphPanel; 4] = form::morph::PANELS;

pub(super) struct Sculpt {
    left: Box<App>,
    right: Box<App>,
    /// Модель главного окна, чей морф лепят.
    serial: u64,
    /// Какой морф меняют; у нового номера нет.
    pub morph: Option<usize>,
    pub name: String,
    /// 0 — вершины, 1 — UV, 2..=5 — дополнительные UV.
    pub kind: usize,
    pub panel: usize,
    pub limit: f32,
    /// Порог так, как его набрали: «0.00001», а не «1E-05».
    pub typed: String,
    /// Сила морфа в правом виде.
    pub value: f32,
    pub found: MorphOffsets,
    /// Камеры видов в прошлом кадре: за одной движется другая.
    cameras: [Camera; 2],
    sync: bool,
    panels: bool,
    /// Доля окна, занятая левым видом.
    split: f32,
    saved: Option<PathBuf>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Act {
    Open,
    Save,
    Reload,
    ShowArchive,
    Push,
    MirrorAll,
    MirrorChosen,
    ShowEvery,
    ChooseEdited,
    ResetChosen,
    ResetAll,
    RightLook,
    Panels,
    Sync,
    Count,
    Make,
    Leave,
}

enum Item {
    Line,
    /// Название, клавиши и команда левого вида.
    Do(&'static str, &'static str, &'static str),
    Own(&'static str, &'static str, Act),
    Habit(&'static str, fn(&mut Habits) -> &mut bool),
    Sub(&'static str, &'static [Item]),
}

use Item::{Do, Habit, Line, Own, Sub};

const MENU: &[(&str, &[Item])] = &[
    ("Файл|F", &[Own("Открыть модель...|O", "Ctrl+O", Act::Open), Own("Сохранить как...|S", "Ctrl+P", Act::Save)]),
    (
        "Правка|E",
        &[
            Own("Обновить|P", "Ctrl+U", Act::Reload),
            Line,
            Do("Отменить|U", "Ctrl+Z", "Отменить"),
            Do("Вернуть|R", "Ctrl+Y", "Повторить"),
            Line,
            Sub("Архив|A", &[Own("Открыть|S", "", Act::ShowArchive), Own("Добавить|P", "", Act::Push)]),
            Line,
            Do("Выбрать всё|A", "Ctrl+A", "Выбрать всё"),
            Do("Отменить выбор|U", "Ctrl+Q", "Вернуть прежний выбор"),
            Line,
            Do("Инвертировать выбор|R", "Ctrl+R", "Обратить выбор вершин"),
            Line,
            Own("Показать все вершины|J", "Ctrl+J", Act::ShowEvery),
            Line,
            Sub(
                "Вершины|V",
                &[
                    Do("Сузить|K", "Ctrl+K", "Показать только выбранное"),
                    Do("Удалить|R", "Ctrl+H", "Скрыть выбранное"),
                    Do("Показать полигоны|F", "Ctrl+F", "Выбрать грани вершин"),
                ],
            ),
            Sub("Полигоны|F", &[Do("Выбор смежных вершин|S", "", "Вершины выбранных граней")]),
            Line,
            Sub(
                "Обратить|M",
                &[Own("Все изменённые вершины|A", "Ctrl+M", Act::MirrorAll), Own("Выбранные вершины|V", "", Act::MirrorChosen)],
            ),
            Line,
            Own("Выбрать изменённые вершины|S", "Ctrl+E", Act::ChooseEdited),
            Line,
            Own("Инициализировать выбр. изм. верш.|L", "Ctrl+L", Act::ResetChosen),
            Own("Инициализировать изменённые вершины|I", "Ctrl+I", Act::ResetAll),
        ],
    ),
    (
        "Вид|V",
        &[
            Do("Параметры левого...|S", "F1", "Параметры отображения…"),
            Own("Параметры правого...|R", "", Act::RightLook),
            Line,
            Sub(
                "Центр вращения камеры|C",
                &[
                    Do("Сброс|I", "Ctrl+1", "Вращать вокруг модели"),
                    Line,
                    Do("Вершина|V", "Ctrl+2", "Вращать вокруг вершин"),
                    Do("Кость|B", "Ctrl+3", "Вращать вокруг кости"),
                ],
            ),
            Line,
            Do("Управление выделением...|O", "F2", "Параметры выбора…"),
            Line,
            Do("Маскировка...|M", "F3", "Маскировка…"),
            Do("Управление объектом...|E", "F4", "Параметры объекта…"),
            Line,
            Do("Помощник выделения...|G", "F7", "Наборы выбора…"),
            Do("Дополнительное окно...|V", "F8", "Дополнительное окно"),
            Line,
            Sub(
                "Управление дочерним окном|U",
                &[
                    Habit("Фиксировать|S", |h| &mut h.view_follow),
                    Habit("Ограничить|L", |h| &mut h.view_inside),
                    Line,
                    Habit("Перемещение мыши|U", |h| &mut h.view_cursor),
                ],
            ),
            Line,
            Own("Показывать панели|O", "", Act::Panels),
            Own("Синхронизация камеры|S", "", Act::Sync),
        ],
    ),
];

const KINDS: [(&str, &str); 5] = [("В", "Вершины"), ("П", "Полигоны"), ("К", "Кости"), ("С", "Каркас"), ("З", "Привязки")];

/// Инструменты в порядке кнопок. Клавиши цифр идут иначе: см. `TOOL_KEYS`.
const TOOLS: [(SelectTool, &str, &str); 6] = [
    (SelectTool::Point, "・", "Точка"),
    (SelectTool::Rect, "□", "Квадрат"),
    (SelectTool::Lasso, "δ", "Свободное выделение"),
    (SelectTool::Circle, "○", "Круг"),
    (SelectTool::Face, "△", "Полигон"),
    (SelectTool::Ring, "Φ", "Выделение и перемещение точки"),
];

const TOOL_KEYS: [(egui::Key, SelectTool); 6] = [
    (egui::Key::Num1, SelectTool::Point),
    (egui::Key::Num2, SelectTool::Rect),
    (egui::Key::Num3, SelectTool::Circle),
    (egui::Key::Num4, SelectTool::Lasso),
    (egui::Key::Num5, SelectTool::Face),
    (egui::Key::Num6, SelectTool::Ring),
];

const DEEDS: [(&str, &str, &str); 6] = [
    ("О", "Отображение", "Параметры отображения…"),
    ("В", "Выделение", "Параметры выбора…"),
    ("М", "Маскировка", "Маскировка…"),
    ("О", "Объект", "Параметры объекта…"),
    ("П", "Помощник выделения", "Наборы выбора…"),
    ("Д", "Дополнительное окно", "Дополнительное окно"),
];

fn window_id() -> egui::ViewportId {
    egui::ViewportId::from_hash_of("редактор морфа")
}

fn command(title: &str) -> Option<&'static commands::Command> {
    commands::COMMANDS.iter().find(|c| c.title == title)
}

/// Повторить за другой камерой её движение с `from` до `to`.
fn follow(own: &mut Camera, from: &Camera, to: &Camera) {
    own.target += to.target - from.target;
    own.distance *= to.distance / from.distance.max(1e-6);
    (own.yaw, own.pitch, own.roll) = (own.yaw + to.yaw - from.yaw, own.pitch + to.pitch - from.pitch, own.roll + to.roll - from.roll);
}

impl Sculpt {
    fn base<'a>(&self, main: &'a App) -> Option<&'a Pmx> {
        main.model.as_ref().filter(|m| m.serial == self.serial).map(|m| m.doc.pmx())
    }

    /// Собрать разницу заново: по ней правый вид показывает морф.
    pub fn count(&mut self, main: &App) {
        let (Some(base), Some(left)) = (self.base(main), &self.left.model) else { return };
        self.found = shape::difference(base, left.doc.pmx(), self.kind, self.limit);
        if let Some(right) = &mut self.right.model {
            let mut masked = vec![true; right.masked.len()];
            for v in rows(&self.found) {
                if let Some(masked) = masked.get_mut(v) {
                    *masked = false;
                }
            }
            right.set_mask(masked);
        }
        self.show(main);
    }

    pub fn show(&mut self, main: &App) {
        let (Some(base), Some(right)) = (self.base(main), &mut self.right.model) else { return };
        right.doc.edit_held("Проверка морфа", Sections::VERTICES, 0x6d6f_7270_6864, |p| {
            p.vertices.iter_mut().zip(&base.vertices).for_each(|(v, own)| shape::restore(v, own));
            shape::apply(p, &self.found, self.value);
        });
    }

    fn state(&self, act: Act) -> Option<bool> {
        match act {
            Act::RightLook => Some(self.right.dialogs.display),
            Act::Panels => Some(self.panels),
            Act::Sync => Some(self.sync),
            _ => None,
        }
    }
}

/// Вершины, которые меняет морф.
pub(super) fn rows(found: &MorphOffsets) -> Vec<usize> {
    match found {
        MorphOffsets::Vertex(rows) => rows.iter().map(|r| r.vertex as usize).collect(),
        MorphOffsets::Uv { offsets, .. } => offsets.iter().map(|r| r.vertex as usize).collect(),
        _ => Vec::new(),
    }
}

impl App {
    /// Левый вид открытого «Редактора морфа» и правый.
    pub fn sculpted(&mut self) -> Option<[&mut App; 2]> {
        self.sculpt.as_mut().map(|s| [&mut *s.left, &mut *s.right])
    }

    fn sculpt_view(&self, model: &OpenModel, look: &'static str) -> Box<App> {
        let mut child = App::blank(self.gpu.clone(), Launch::default(), self.settings.clone());
        child.settings.recent.clear();
        child.settings.layout = crate::settings::Layout::Legacy;
        // Показ у этих окон свой, не от главного.
        child.settings.old_display = crate::settings::Display::classic();
        child.enter_look();
        child.view.tool = SelectTool::Rect;
        child.show_bones = false;
        child.settings.show_view_tools = true;
        let show = child.settings.show_mut();
        (show.points, show.marks, show.old.faces) = (false, true, false);
        (show.ground_shadow, show.self_shadow) = (false, false);
        child.take_own_look(self.data_folder.as_deref(), look);
        let mut twin = model.twin(&self.renderer, &self.gpu);
        twin.hidden.fill(false);
        twin.masked.fill(false);
        child.model = Some(twin);
        Box::new(child)
    }

    /// Открыть редактор: `None` — для нового морфа.
    pub(super) fn sculpt_morph(&mut self, morph: Option<usize>) {
        self.clear_motion();
        let Some(model) = &self.model else { return };
        let own = morph.and_then(|i| model.doc.pmx().morphs.get(i));
        let kind = match own.map(|m| &m.offsets) {
            Some(MorphOffsets::Uv { channel, .. }) => usize::from(*channel) + 1,
            _ => 0,
        };
        let [mut left, mut right] = vdt::SCULPT_FILES.map(|look| self.sculpt_view(model, look));
        right.view.gizmo = false;
        (left.old.turn_rows, right.old.turn_rows) = (2, 0);
        right.view.kinds = [false; 5];
        if let (Some(own), Some(at), Some(copy)) = (own, morph, &mut left.model) {
            // Модель сразу принимает вид морфа: его и продолжают лепить.
            copy.doc.edit("Правка морфа", Sections::VERTICES, |p| shape::apply(p, &own.offsets, 1.0));
            copy.doc.clear_history();
            left.mask_to_morph(at);
        }
        let mut sculpt = Sculpt {
            cameras: [left.camera, right.camera],
            left,
            right,
            serial: model.serial,
            morph: own.and(morph),
            name: own.map_or_else(|| t!("Новый морф").to_owned(), |m| m.name.clone()),
            kind,
            panel: own.map_or(0, |m| PANELS.iter().position(|p| *p == m.panel).unwrap_or(3)),
            limit: 0.00001,
            typed: "0.00001".to_owned(),
            value: 0.0,
            found: MorphOffsets::Vertex(Vec::new()),
            sync: true,
            panels: true,
            split: 434.0 / SIZE.x,
            saved: None,
        };
        sculpt.count(self);
        self.sculpt = Some(Box::new(sculpt));
    }

    pub(super) fn sculpt_window(&mut self, ctx: &egui::Context) {
        let Some(mut sculpt) = self.sculpt.take() else { return };
        // Модель за окном закрыли или сменили: морф собирать не из чего.
        if sculpt.base(self).is_none() {
            return;
        }
        for child in [&mut sculpt.left, &mut sculpt.right] {
            child.settings.one_window = self.settings.one_window;
            child.take_habits(&self.settings.habits);
            (child.settings.habits.archive_auto, child.settings.habits.keep_anchors) = (false, false);
            child.settings.language.clone_from(&self.settings.language);
        }
        // Архив у всей программы один.
        std::mem::swap(&mut self.classic.archive, &mut sculpt.left.classic.archive);
        sculpt.left.classic.lone = true;
        let picking = sculpt.left.classic.archive_open;
        let mut acts = Vec::new();
        crate::pane::owned(ctx, None);
        let before = sabi_ui::classic::set_mark(ctx, MARKS[0]);
        let closed = self.sculpt_ui(&mut sculpt, ctx, &mut acts);
        sculpt.left.dialogs_ui(ctx, window_id());
        crate::pane::owned(ctx, Some(window_id()));
        sculpt.left.second_window(ctx);
        crate::pane::owned(ctx, Some(window_id()));
        self.sculpt_control(&mut sculpt, ctx, &mut acts);
        sculpt.left.messages_ui(ctx);
        sabi_ui::classic::set_mark(ctx, MARKS[1]);
        sculpt.right.dialogs_ui(ctx, window_id());
        sculpt.right.messages_ui(ctx);
        sabi_ui::classic::set_mark(ctx, before);
        crate::pane::owned(ctx, None);
        std::mem::swap(&mut self.classic.archive, &mut sculpt.left.classic.archive);
        if picking && !sculpt.left.classic.archive_open {
            sculpt.count(self);
        }
        self.sculpt = (!closed).then_some(sculpt);
        acts.into_iter().for_each(|act| self.sculpt_do(act, ctx));
    }

    /// Окно с двумя видами. Возвращает `true`, когда его закрыли.
    fn sculpt_ui(&mut self, s: &mut Sculpt, ctx: &egui::Context, acts: &mut Vec<Act>) -> bool {
        let title = if s.morph.is_some() {
            t!("Редактор морфа - Изменение")
        } else {
            t!("Редактор морфа - Новый")
        };
        let mut builder = egui::ViewportBuilder::default().with_title(title).with_inner_size(SIZE).with_min_inner_size([300.0, 200.0]);
        if let Some(frame) = ctx.input(|i| i.viewport().outer_rect) {
            let first = || frame.left_top() + egui::vec2(40.0, 40.0);
            builder = builder.with_position(crate::pane::place(ctx, window_id(), first));
        }
        let waiting = !self.messages.is_empty() || self.error.is_some();
        let mut dropped = Vec::new();
        let closed = ctx.show_viewport_immediate(window_id(), builder, |ui, class| {
            let ctx = ui.ctx().clone();
            crate::pane::settle(&ctx);
            crate::pane::lead(&ctx, s.left.view_rules());
            let inside = class == egui::ViewportClass::EmbeddedWindow;
            if inside {
                ui.set_min_size(SIZE);
            }
            let waiting = waiting || s.left.waits_answer() || s.right.waits_answer();
            if !waiting {
                s.left.view_focus = true;
                self.sculpt_keys(s, &ctx, acts);
                if !inside && s.morph.is_none() {
                    dropped = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_owned()).collect());
                }
            }
            for child in [&mut s.left, &mut s.right] {
                child.sync_model(&ctx);
                child.update_preview();
                child.update_points();
                child.update_bones();
            }
            self.sculpt_panels(s, ui, acts);
            egui::CentralPanel::no_frame().show(ui, |ui| views(ui, s));
            screen::hold(&ctx, waiting);
            ctx.input(|i| i.viewport().close_requested()) && !inside
        });
        if !dropped.is_empty() {
            self.sculpt_files(dropped);
        }
        closed
    }

    fn sculpt_keys(&mut self, s: &mut Sculpt, ctx: &egui::Context, acts: &mut Vec<Act>) {
        if ctx.text_edit_focused() || egui::Popup::is_any_open(ctx) {
            return;
        }
        fn each(items: &'static [Item], visit: &mut dyn FnMut(&'static str, &'static Item)) {
            for item in items {
                match item {
                    Do(_, keys, _) | Own(_, keys, _) => visit(keys, item),
                    Sub(_, inner) => each(inner, visit),
                    _ => {}
                }
            }
        }
        for (_, items) in MENU {
            each(items, &mut |keys, item| {
                if commands::parse_keys(keys).is_some_and(|(modifiers, key)| screen::pressed(ctx, modifiers, key)) {
                    match item {
                        Do(.., title) => drop(s.left.run_command(title, ctx)),
                        Own(.., act) => acts.push(*act),
                        _ => {}
                    }
                }
            });
        }
        use egui::Key as K;
        let plain = |key| ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, key));
        for (key, tool) in TOOL_KEYS {
            if plain(key) {
                s.left.set_old_tool(tool);
            }
        }
        for (at, key) in [K::V, K::F].into_iter().enumerate() {
            if plain(key) {
                let on = !s.left.view.kinds[at];
                s.left.set_old_kind(at, on);
            }
        }
        if plain(K::H) {
            s.left.toggle_handle();
        }
        if plain(K::Enter) {
            acts.push(Act::Count);
        }
        s.left.show_keys(ctx);
        s.left.numpad_keys(ctx);
    }

    fn sculpt_items(&mut self, s: &mut Sculpt, ui: &mut egui::Ui, items: &'static [Item], acts: &mut Vec<Act>) {
        ui.spacing_mut().item_spacing.y = 0.0;
        let ctx = ui.ctx().clone();
        for item in items {
            match item {
                Line => drop(ui.separator()),
                Do(label, keys, title) => {
                    let Some(command) = command(title) else { continue };
                    let on = command.on.map(|on| on(&s.left));
                    if menu_row(ui, label, keys, on, (command.ready)(&s.left)).clicked() {
                        ui.close();
                        (command.run)(&mut s.left, &ctx);
                    }
                }
                Own(label, keys, act) => {
                    if menu_row(ui, label, keys, s.state(*act), true).clicked() {
                        ui.close();
                        acts.push(*act);
                    }
                }
                Habit(label, of) => {
                    let on = *of(&mut s.left.settings.habits);
                    if told(menu_row(ui, label, "", Some(on), true), label).clicked() {
                        ui.close();
                        *of(&mut s.left.settings.habits) ^= true;
                    }
                }
                Sub(label, inner) => {
                    let row = menu_row(ui, label, SUBMENU, None, true);
                    egui::containers::menu::SubMenu::new().show(ui, &row, |ui| self.sculpt_items(s, ui, inner, acts));
                }
            }
        }
    }

    fn sculpt_panels(&mut self, s: &mut Sculpt, ui: &mut egui::Ui, acts: &mut Vec<Act>) {
        let frame = egui::Frame::new().fill(ui.visuals().panel_fill);
        egui::Panel::top("морф: меню").frame(frame).show(ui, |ui| {
            egui::MenuBar::new().ui(ui, |ui| {
                for (title, items) in MENU {
                    let (name, key) = split(title);
                    let shown = ui.menu_button(titled(name, key, Color32::BLACK), |ui| self.sculpt_items(s, ui, items, acts));
                    let told = t!("Морф: {}", name);
                    shown.response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, told.as_str()));
                    if key.is_some_and(|k| ui.input_mut(|i| i.consume_key(egui::Modifiers::ALT, k))) {
                        egui::Popup::open_id(ui.ctx(), egui::Popup::default_response_id(&shown.response));
                    }
                }
            });
            if s.panels {
                sculpt_strip(&mut s.left, ui);
            }
        });
        if s.panels {
            egui::Panel::bottom("морф: показ").frame(frame).show(ui, |ui| s.left.legacy_view_bottom(ui));
        }
    }

    fn sculpt_do(&mut self, act: Act, ctx: &egui::Context) {
        let Some(mut s) = self.sculpt.take() else { return };
        let chosen = s.left.selected_vertices();
        match act {
            Act::Open => {
                let dialog = s.left.dialog_here().add_filter(t!("Файлы моделей"), &["pmx", "pmd"]).add_filter(t!("Все файлы"), &["*"]);
                if let Some(path) = dialog.pick_file() {
                    self.sculpt_open(&mut s, path);
                }
            }
            Act::Save => {
                let from = s.saved.clone().or_else(|| s.left.model.as_ref().map(|m| m.source.clone())).unwrap_or_default();
                let stem = from.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let name = if s.saved.is_some() { format!("{stem}.pmx") } else { format!("{stem}_{}.pmx", s.name) };
                let dialog = s.left.dialog_here().add_filter(t!("Файлы моделей"), &["pmx", "pmd"]).add_filter(t!("Все файлы"), &["*"]);
                if let Some(path) = dialog.set_file_name(name).save_file()
                    && let Some(p) = s.left.document().map(|d| d.pmx().clone())
                    && s.left.write_as(&p, &path, false)
                {
                    s.saved = Some(path);
                }
            }
            Act::Reload => {
                s.left.reload_textures();
                s.right.reload_textures();
            }
            Act::ShowArchive | Act::Push => {
                std::mem::swap(&mut self.classic.archive, &mut s.left.classic.archive);
                if act == Act::Push {
                    s.left.archive_push()
                } else {
                    s.left.show_archive()
                }
                std::mem::swap(&mut self.classic.archive, &mut s.left.classic.archive);
            }
            Act::MirrorAll | Act::MirrorChosen => {
                self.sculpt = Some(s);
                return self.confirm(t!("Применить изменения зеркальной копии?"), ctx, move |app, _| {
                    let Some(mut s) = app.sculpt.take() else { return };
                    s.count(app);
                    let mut from = rows(&s.found);
                    if act == Act::MirrorChosen {
                        let own: std::collections::HashSet<usize> = s.left.selected_vertices().into_iter().collect();
                        from.retain(|v| own.contains(v));
                    }
                    app.sculpt = Some(s);
                    if from.is_empty() {
                        return;
                    }
                    app.busily(t!("Отправка"), move |app| {
                        let Some(mut s) = app.sculpt.take() else { return };
                        if let (Some(base), Some(left)) = (s.base(app), &mut s.left.model) {
                            left.doc.edit("Отразить изменения", Sections::VERTICES, |p| shape::mirror(base, p, &from));
                        }
                        app.sculpt = Some(s);
                    });
                });
            }
            Act::ShowEvery => s.left.show_every_vertex(),
            Act::ChooseEdited => {
                let found = rows(&s.found);
                if !found.is_empty() {
                    s.left.pick_vertices(found);
                    s.left.show_old_handle();
                }
            }
            Act::ResetChosen | Act::ResetAll => {
                if let (Some(base), Some(left)) = (s.base(self), &mut s.left.model) {
                    let count = base.vertices.len().min(left.doc.pmx().vertices.len());
                    let which: Vec<usize> = if act == Act::ResetAll { (0..count).collect() } else { chosen };
                    if !which.is_empty() {
                        left.doc.edit("Сбросить изменённые вершины", Sections::VERTICES, |p| {
                            for v in which.into_iter().filter(|v| *v < count) {
                                shape::restore(&mut p.vertices[v], &base.vertices[v]);
                            }
                        });
                        s.left.refresh_old_handle();
                    }
                }
            }
            Act::RightLook => s.right.dialogs.display ^= true,
            Act::Panels => s.panels ^= true,
            Act::Sync => s.sync ^= true,
            Act::Count => s.count(self),
            Act::Make => {
                s.count(self);
                let empty = rows(&s.found).is_empty();
                let text = if s.morph.is_some() {
                    t!("Морф (обновить). Вы уверены?")
                } else {
                    t!("Морф (добавить). Вы уверены?")
                };
                self.sculpt = Some(s);
                return if empty {
                    self.warn(t!("Нет изменений в форме модели"), |_, _| {});
                } else {
                    self.confirm(text, ctx, |app, _| app.sculpt_make());
                };
            }
            Act::Leave => {
                self.sculpt = Some(s);
                return self.confirm(t!("Закрыть редактор?"), ctx, |app, _| app.sculpt = None);
            }
        }
        self.sculpt = Some(s);
    }

    /// Поставить слева модель из файла: её форма и станет морфом.
    fn sculpt_open(&mut self, s: &mut Sculpt, path: PathBuf) {
        match mmd_format::open_model(&path) {
            Ok(opened) => {
                s.left.install_new(opened.pmx, path);
                s.count(self);
            }
            Err(e) => self.error = Some(t!("Не удалось прочитать {}: {}", file_name(&path), e)),
        }
    }

    /// То же для уже открытого редактора.
    pub fn sculpt_from(&mut self, path: PathBuf) {
        if let Some(mut s) = self.sculpt.take() {
            self.sculpt_open(&mut s, path);
            self.sculpt = Some(s);
        }
    }

    fn sculpt_make(&mut self) {
        let Some(s) = self.sculpt.take() else { return };
        let Some(model) = &mut self.model else { return };
        let (morph, panel) = (s.morph, PANELS[s.panel.min(3)]);
        let (name, offsets) = (s.name.clone(), s.found.clone());
        let made = model.doc.edit("Морф из правки", List::Morphs.sections(), |p| match morph.filter(|i| *i < p.morphs.len()) {
            Some(i) => {
                (p.morphs[i].name, p.morphs[i].panel, p.morphs[i].offsets) = (name, panel, offsets);
                i
            }
            None => form::morph::add_morph(p, pmx::Morph { name, name_en: String::new(), panel, offsets }),
        });
        self.morphs_made(made);
        if morph.is_none() {
            self.sculpt = Some(s);
            self.ask_for_more(t!("Оставить или создать?"));
        }
    }

    fn morphs_made(&mut self, last: usize) {
        let Some(model) = &mut self.model else { return };
        model.reconcile();
        model.selection.morph.set(Some(last));
        self.reveal = true;
        self.go_to(Tab::Morphs);
    }

    fn ask_for_more(&mut self, question: &'static str) {
        self.choose(question, |app, more| {
            if !more {
                app.sculpt = None;
            }
        });
    }

    /// Файлы, брошенные в редактор: каждый становится морфом.
    pub fn sculpt_files(&mut self, paths: Vec<PathBuf>) {
        if !paths.iter().any(|p| brings_morph(p)) || self.sculpt.as_ref().is_none_or(|s| s.morph.is_some()) {
            return;
        }
        self.choose(t!("Вы хотите создать морф?"), move |app, yes| {
            if yes {
                let entry = Entry { note: String::new(), wide: ENTRY, text: "1.0".to_owned() };
                // Отказ от размера старый редактор понимает как «размер 1».
                app.type_in(t!("Размер модели"), entry, move |app, typed| {
                    let size = typed.and_then(|text| super::old_menu::number(&text)).filter(|v| *v > 0.0).unwrap_or(1.0);
                    app.sculpt_import(&paths, size);
                });
            }
        });
    }

    fn sculpt_import(&mut self, paths: &[PathBuf], size: f32) {
        let Some(s) = &self.sculpt else { return };
        let (limit, panel) = (s.limit, PANELS[s.panel.min(3)]);
        let Some(model) = &mut self.model else { return };
        let (mut made, mut read) = (Vec::new(), 0);
        for path in paths.iter().filter(|p| brings_morph(p)) {
            let Ok(mut opened) = mmd_format::open_model(path) else { continue };
            read += 1;
            // Чтение .x уже увеличивает его вдесятеро, а старый редактор брал размер как есть.
            let grown = if opened.format == ModelFormat::X { mmd_format::xfile::ACCESSORY_SCALE } else { 1.0 };
            if size != grown {
                pmx_doc::merge::resize(&mut opened.pmx, size / grown);
            }
            let offsets = shape::difference(model.doc.pmx(), &opened.pmx, 0, limit);
            if !rows(&offsets).is_empty() {
                let name = path.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                made.push(pmx::Morph { name, name_en: String::new(), panel, offsets });
            }
        }
        // Непонятый файл старый редактор пропускал, только если меняли размер.
        if read < paths.len() && size == 1.0 {
            self.alarm(t!("Не удалось создать морф."));
            return self.ask_for_more(t!("Сохранить или создать?"));
        }
        let count = made.len();
        if count > 0 {
            let last = model.doc.edit("Морфы из файлов", List::Morphs.sections(), |p| {
                made.into_iter().map(|morph| form::morph::add_morph(p, morph)).max().unwrap_or(0)
            });
            self.morphs_made(last);
        }
        self.nothing_to_ask(t!("{}Создан для каждого морфа.", count));
        self.ask_for_more(t!("Сохранить или создать?"));
    }
}

/// Файл, форма которого может стать морфом.
fn brings_morph(path: &Path) -> bool {
    path.extension().is_some_and(|e| ["pmx", "pmd", "x"].iter().any(|own| e.eq_ignore_ascii_case(own)))
}

/// Два вида и граница между ними.
fn views(ui: &mut egui::Ui, s: &mut Sculpt) {
    let whole = ui.available_rect_before_wrap();
    let room = 40.0 / whole.width().max(80.0);
    let middle = (whole.left() + whole.width() * s.split.clamp(room, 1.0 - room)).round();
    let line = egui::Rect::from_min_max(egui::pos2(middle, whole.top()), egui::pos2(middle + 1.0, whole.bottom()));
    ui.painter().rect_filled(line, 0.0, ui.visuals().panel_fill);
    let panes = [egui::Rect::from_min_max(whole.min, line.left_bottom()), egui::Rect::from_min_max(line.right_top(), whole.max)];
    for ((child, pane), name) in [&mut s.left, &mut s.right].into_iter().zip(panes).zip(["морф: слева", "морф: справа"])
    {
        let mut inner = ui.new_child(egui::UiBuilder::new().id_salt(name).max_rect(pane));
        inner.set_clip_rect(pane);
        child.viewport_ui(&mut inner);
    }
    let grip = ui.interact(line.expand2(egui::vec2(2.0, 0.0)), ui.scope_id().with("граница видов"), egui::Sense::drag());
    if let Some(at) = grip.on_hover_cursor(egui::CursorIcon::ResizeHorizontal).interact_pointer_pos() {
        s.split = (at.x - whole.left()) / whole.width().max(1.0);
    }
    // Мышь над одним видом двигает обе камеры; кнопки камеры в углу — только свою.
    let turned = ui.input(|i| {
        let held = [egui::PointerButton::Secondary, egui::PointerButton::Middle];
        held.iter().any(|b| i.pointer.button_down(*b) || i.pointer.button_released(*b)) || i.smooth_scroll_delta() != egui::Vec2::ZERO
    });
    if s.sync && turned {
        if s.left.camera != s.cameras[0] {
            follow(&mut s.right.camera, &s.cameras[0], &s.left.camera);
        } else if s.right.camera != s.cameras[1] {
            follow(&mut s.left.camera, &s.cameras[1], &s.right.camera);
        }
    }
    s.cameras = [s.left.camera, s.right.camera];
}

/// Верхняя полоса: чем и что выбирают, окна левого вида и ручка.
fn sculpt_strip(left: &mut App, ui: &mut egui::Ui) {
    let button = |ui: &mut egui::Ui, face: Face, tip: &'static str, on: bool, enabled: bool| {
        let tip = crate::i18n::tr(tip);
        flat_button(ui, face, &t!("Морф: {}", tip), tip, on, enabled).clicked()
    };
    strip(ui, |ui| {
        word(ui, t!("Выбор:"));
        for (at, (letter, tip)) in KINDS.into_iter().enumerate() {
            let on = left.view.kinds[at];
            if button(ui, Face::Text(crate::i18n::tr(letter)), tip, on, at < 2) {
                left.set_old_kind(at, !on);
            }
        }
        edge(ui);
        word(ui, t!("Обл:"));
        for (tool, sign, tip) in TOOLS {
            if button(ui, Face::Text(sign), tip, left.view.tool == tool, true) {
                left.set_old_tool(tool);
            }
        }
        edge(ui);
        word(ui, t!("Оп:"));
        for (letter, tip, title) in DEEDS {
            let on = command(title).and_then(|c| c.on).is_some_and(|on| on(left));
            if button(ui, Face::Text(crate::i18n::tr(letter)), tip, on, true) {
                left.run_command(title, &ui.ctx().clone());
            }
        }
        edge(ui);
        if button(ui, Face::Sign(12), "Манипулятор", left.view.gizmo, true) {
            left.toggle_handle();
        }
    });
}
