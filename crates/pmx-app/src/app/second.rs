//! «Дополнительное окно» прежнего вида: ещё один 3D-вид той же модели со своей
//! камерой, показом и выбором. Править модель в нём нельзя, только смотреть и выбирать.

use super::legacy::{Face, SUBMENU, edge, flat_button, menu_row, split, strip, titled, word};
use super::select::SelectTool;
use super::*;
use crate::selection::Picked;
use crate::settings::{Display, Habits, OldStart};

pub(super) const SIZE: egui::Vec2 = egui::vec2(800.0, 600.0);

/// Выбор, которым обмениваются два вида.
#[derive(Clone, PartialEq)]
struct Chosen {
    vertices: Vec<bool>,
    /// Грани, выбранные отдельно от вершин.
    faces: Option<Vec<usize>>,
    bone: Picked,
    body: Picked,
    joint: Picked,
}

impl Chosen {
    fn of(model: &OpenModel) -> Self {
        let s = &model.selection;
        Self {
            vertices: model.vertex_selection.clone(),
            faces: model.own_faces(),
            bone: s.bone.clone(),
            body: s.body.clone(),
            joint: s.joint.clone(),
        }
    }

    fn put(self, model: &mut OpenModel) {
        // Модели могли разойтись: лишний выбор не должен указывать в пустоту.
        if self.vertices.len() == model.vertex_selection.len() && self.vertices != model.vertex_selection {
            model.remember_selection();
            model.vertex_selection = self.vertices;
            model.selection_version += 1;
        }
        if let Some(faces) = self.faces {
            model.choose_faces(faces);
        } else if model.own_faces().is_some() {
            model.selection_version += 1;
        }
        let s = &mut model.selection;
        (s.bone, s.body, s.joint) = (self.bone, self.body, self.joint);
        model.reconcile();
    }
}

/// То, чем «Дополнительное окно» отличается от обычного вида.
pub(super) struct Second {
    pub shown: bool,
    copied: (u64, u64),
    sync: bool,
    panels: bool,
    /// Выбор, уже отданный главному окну.
    given: Option<Chosen>,
    /// Попросили отдать выбор главному окну или взять его оттуда.
    give: bool,
    take: bool,
    /// Записать нынешний показ как стандартный.
    pub store: bool,
    pub keys: bool,
}

type State = fn(&App) -> Option<bool>;

enum Item {
    Line,
    /// Название, клавиши и команда.
    Do(&'static str, &'static str, &'static str),
    Own(&'static str, &'static str, State, fn(&mut App)),
    Habit(&'static str, fn(&mut Habits) -> &mut bool),
    Sub(&'static str, &'static [Item]),
}

use Item::{Do, Habit, Line, Own, Sub};

fn own(app: &App) -> Option<&Second> {
    app.second_view.as_deref()
}

fn change(app: &mut App, change: fn(&mut Second)) {
    if let Some(second) = app.second_view.as_deref_mut() {
        change(second);
    }
}

fn plain(_: &App) -> Option<bool> {
    None
}

const MENU: &[(&str, &[Item])] = &[
    (
        "Правка|E",
        &[
            Own("Обновить|U", "Ctrl+U", plain, |a| change(a, |s| s.copied = (0, 0))),
            Line,
            Do("Выбрать всё|A", "Ctrl+A", "Выбрать всё"),
            Do("Отменить выбор|U", "Ctrl+Q", "Вернуть прежний выбор"),
            Line,
            Do("Отразить выбор|R", "Ctrl+R", "Обратить выбор вершин"),
            Line,
            Do("Показать все вершины|J", "Ctrl+I", "Показать всё скрытое"),
            Line,
            Sub(
                "Вершины|V",
                &[
                    Do("Уточнить|K", "Ctrl+K", "Показать только выбранное"),
                    Do("Скрыть|H", "Ctrl+H", "Скрыть выбранное"),
                    Do("Выбрать полигоны|F", "Ctrl+F", "Выбрать грани вершин"),
                ],
            ),
            Sub("Полигоны|F", &[Do("Выбрать вершины|S", "", "Вершины выбранных граней")]),
            Line,
            Do("Удерживать выделение костей|S", "", "Удерживать выбор костей"),
            Line,
            Own(
                "Синхронизировать выделение|A",
                "",
                |a| own(a).map(|s| s.sync),
                |a| {
                    change(a, |s| {
                        s.sync ^= true;
                        s.give |= s.sync;
                    })
                },
            ),
            Own("Передать состояние в основное окно|P", "Ctrl+X", plain, |a| change(a, |s| s.give = true)),
            Own("Загрузить состояние из основного окна|L", "", plain, |a| change(a, |s| s.take = true)),
        ],
    ),
    (
        "Вид|V",
        &[
            Do("Параметры отображения...|S", "F1", "Параметры отображения…"),
            Line,
            Sub(
                "Центр вращения камеры|C",
                &[
                    Do("Сброс|I", "Ctrl+1", "Вращать вокруг модели"),
                    Line,
                    Do("Прикрепить к вершине|V", "Ctrl+2", "Вращать вокруг вершин"),
                    Do("К кости|B", "Ctrl+3", "Вращать вокруг кости"),
                    Do("К полигону|F", "Ctrl+4", "Вращать вокруг граней"),
                ],
            ),
            Line,
            Do("Параметры выделения...|O", "F2", "Параметры выбора…"),
            Line,
            Do("Маскировка...|M", "F3", "Маскировка…"),
            Do("Помощник выделения...|G", "F7", "Наборы выбора…"),
            Line,
            Sub(
                "Дочерние окна|U",
                &[
                    Habit("Следовать|S", |h| &mut h.view_follow),
                    Habit("Ограничить|L", |h| &mut h.view_inside),
                    Line,
                    Habit("Активировать движением курсора|U", |h| &mut h.view_cursor),
                ],
            ),
            Line,
            Own("Показывать панели|O", "", |a| own(a).map(|s| s.panels), |a| change(a, |s| s.panels ^= true)),
        ],
    ),
];

const KINDS: [(&str, &str); 5] = [("В", "Вершины"), ("П", "Полигоны"), ("К", "Кости"), ("С", "Каркас"), ("З", "Привязки")];

const TOOLS: [(SelectTool, &str, &str); 6] = [
    (SelectTool::Point, "・", "Точка"),
    (SelectTool::Rect, "□", "Квадрат"),
    (SelectTool::Lasso, "δ", "Свободное"),
    (SelectTool::Circle, "○", "Круг"),
    (SelectTool::Face, "△", "Полигон"),
    (SelectTool::Ring, "Φ", "Точка в центре круга"),
];

const DEEDS: [(&str, &str, &str); 4] = [
    ("О", "Параметры отображения", "Параметры отображения…"),
    ("Л", "Параметры выделения", "Параметры выбора…"),
    ("М", "Маскировка", "Маскировка…"),
    ("П", "Помощник выделения", "Наборы выбора…"),
];

/// Своё у главного окна и у «Редактора морфа»: их различает метка.
pub(super) fn second_window_id(ctx: &egui::Context) -> egui::ViewportId {
    egui::ViewportId(sabi_ui::classic::own(ctx, "дополнительное окно"))
}

fn command(title: &str) -> Option<&'static commands::Command> {
    commands::COMMANDS.iter().find(|c| c.title == title)
}

impl App {
    pub fn is_second_shown(&self) -> bool {
        self.second.as_ref().and_then(|child| child.second_view.as_ref()).is_some_and(|s| s.shown)
    }

    /// Приложение внутри «Дополнительного окна».
    pub fn second(&self) -> Option<&App> {
        self.second.as_deref()
    }

    pub fn second_mut(&mut self) -> Option<&mut App> {
        self.second.as_deref_mut()
    }

    /// Убрать добавочные виды вместе с их копиями модели.
    pub(super) fn close_views(&mut self) {
        (self.second, self.transform, self.player_app) = (None, None, None);
    }

    /// «Дополнительное окно», хотя бы и спрятанное. Без модели показывать в нём нечего.
    pub(super) fn second_app(&mut self) -> Option<&mut App> {
        if self.second.is_none() {
            let model = self.model.as_ref()?;
            let mut child = App::blank(self.gpu.clone(), Launch::default(), self.settings.clone());
            child.settings.recent.clear();
            child.enter_look();
            child.view.kinds = [true, false, false, false, false];
            child.view.main = Tab::Vertices;
            child.view.tool = SelectTool::Rect;
            (child.view.gizmo, child.tab) = (false, Tab::Vertices);
            // Показ начинается не с главного окна, а со стандартного или с сохранённого для этого окна.
            child.settings.old_display = Display::classic();
            (child.show_bones, child.show_grid, child.show_edges) = (false, true, true);
            let show = child.settings.show_mut();
            (show.points, show.marks, show.old.faces) = (false, false, false);
            if let Some(saved) = self.settings.second_show.clone() {
                child.put_show(saved);
            }
            child.second_view = Some(Box::new(Second {
                shown: false,
                copied: (model.serial, model.doc.revision()),
                sync: true,
                panels: true,
                given: None,
                give: false,
                take: false,
                store: false,
                keys: false,
            }));
            child.model = Some(model.twin(&self.renderer, &self.gpu));
            self.second = Some(Box::new(child));
        }
        self.second.as_deref_mut()
    }

    pub(super) fn toggle_second(&mut self) {
        if self.model.is_none() {
            return;
        }
        if let Some(second) = self.second_app().and_then(|child| child.second_view.as_mut()) {
            second.shown ^= true;
        }
        self.forget_second_dialogs();
    }

    /// Закрытое окно прячет и свои дочерние: снова они сами не открываются.
    fn forget_second_dialogs(&mut self) {
        let hidden = |c: &&mut Box<App>| c.second_view.as_ref().is_some_and(|s| !s.shown);
        if let Some(child) = self.second.as_mut().filter(hidden) {
            let d = &mut child.dialogs;
            (d.display, d.select, d.mask, d.sets) = (false, false, false, false);
            child.close_old_shadow();
        }
    }

    /// Нынешний показ — таким его запоминает «Сохранить».
    pub(super) fn own_show(&self) -> OldStart {
        let mut display = *self.settings.show();
        display.old.shadow = Default::default();
        OldStart {
            display,
            bones: self.show_bones,
            bodies: self.show_bodies,
            joints: self.show_joints,
            grid: self.show_grid,
            edges: self.show_edges,
            facing_only: self.vertex_tools.facing_only,
            flat: self.camera.is_flat(),
        }
    }

    pub(super) fn put_show(&mut self, saved: OldStart) {
        let fov = saved.display.fov;
        let show = self.settings.show_mut();
        // «Параметры тени» и цвет выбранной привязки PMX Editor из сохранённого не берёт.
        let (shadow, joint_color) = (show.old.shadow, show.old.joint_color);
        *show = saved.display;
        (show.old.shadow, show.old.joint_color) = (shadow, joint_color);
        (self.show_bones, self.show_bodies, self.show_joints) = (saved.bones, saved.bodies, saved.joints);
        (self.show_grid, self.show_edges) = (saved.grid, saved.edges);
        self.vertex_tools.facing_only = saved.facing_only;
        self.camera.set_flat_classic(saved.flat, fov);
    }

    pub(super) fn second_window(&mut self, ctx: &egui::Context) {
        if !self.legacy() {
            self.second = None;
        }
        let Some(mut child) = self.second.take() else { return };
        if !child.second_view.as_ref().is_some_and(|s| s.shown) || self.model.is_none() {
            self.second = Some(child);
            self.bounds[1].hide();
            return;
        }
        child.settings.one_window = self.settings.one_window;
        child.take_habits(&self.settings.habits);
        child.settings.language.clone_from(&self.settings.language);
        // Наборы «Помощника выделения» у всех окон одни.
        child.settings.guide_sets.clone_from(&self.settings.guide_sets);
        child.settings.guide_forget = self.settings.guide_forget;
        let before = sabi_ui::classic::set_mark(ctx, 2);
        if before != 0 {
            sabi_ui::classic::set_mark(ctx, 6);
        }
        child.bounds[1] = self.bounds[1];
        child.second_ui(ctx, self);
        self.bounds[1] = child.bounds[1];
        child.dialogs_ui(ctx, second_window_id(ctx));
        child.messages_ui(ctx);
        sabi_ui::classic::set_mark(ctx, before);
        child.share_selection(self);
        self.settings.guide_sets.clone_from(&child.settings.guide_sets);
        self.settings.guide_forget = child.settings.guide_forget;
        if child.second_view.as_mut().is_some_and(|s| std::mem::take(&mut s.store)) {
            self.settings.second_show = Some(child.own_show());
            self.store_settings();
        }
        self.second = Some(child);
        self.forget_second_dialogs();
    }

    /// Отдать выбор главному окну или взять его оттуда.
    fn share_selection(&mut self, main: &mut App) {
        let (Some(second), Some(model), Some(theirs)) = (&mut self.second_view, &mut self.model, &mut main.model) else { return };
        if std::mem::take(&mut second.take) {
            Chosen::of(theirs).put(model);
            second.given = None;
        }
        let same = second.copied == (theirs.serial, theirs.doc.revision());
        let now = Chosen::of(model);
        let changed = second.given.as_ref().is_some_and(|given| *given != now);
        if same && (second.give || (second.sync && changed)) {
            now.clone().put(theirs);
            main.reveal = true;
            main.pass_bones(&now.bone);
        }
        second.give = false;
        second.given = Some(now);
    }

    /// Те же кости выбираются и в окне «Трансформации».
    fn pass_bones(&mut self, bones: &Picked) {
        let count = self.model.as_ref().map(|m| m.doc.pmx().bones.len());
        let Some(stage) = self.transform_mut() else { return };
        // Там могли просить не снимать выбор костей.
        let keep = bones.all().is_empty() && stage.old.keep_bones;
        if let Some(model) = stage.model.as_mut().filter(|m| !keep && Some(m.doc.pmx().bones.len()) == count) {
            model.selection.bone = bones.clone();
        }
    }

    /// Взять модель главного окна такой, какая она сейчас.
    fn copy_for_second(&mut self, from: &OpenModel) {
        let mut twin = from.twin(&self.renderer, &self.gpu);
        if let Some(have) = self.model.take().filter(|have| have.serial == from.serial) {
            let vertices = have.vertex_selection.len() == twin.vertex_selection.len();
            Chosen::of(&have).put(&mut twin);
            if vertices {
                twin.masked = have.masked;
            }
            if have.hidden.len() == twin.hidden.len() {
                twin.hidden = have.hidden;
            }
        }
        self.model = Some(twin);
        self.points_key = None;
        if let Some(second) = &mut self.second_view {
            second.copied = (from.serial, from.doc.revision());
            second.given = None;
        }
    }

    /// Привычки главного окна; следование дочерних окон у каждого вида своё.
    pub(super) fn take_habits(&mut self, from: &Habits) {
        let own = &self.settings.habits;
        let (view_follow, view_inside, view_cursor) = (own.view_follow, own.view_inside, own.view_cursor);
        self.settings.habits = Habits { view_follow, view_inside, view_cursor, ..from.clone() };
    }

    fn second_ui(&mut self, ctx: &egui::Context, main: &App) {
        let mut builder = egui::ViewportBuilder::default()
            .with_title(t!("Дополнительное окно"))
            .with_inner_size(self.bounds[1].sizes[0])
            .with_taskbar(false);
        if let Some(frame) = ctx.input(|i| i.viewport().outer_rect) {
            let first = || frame.left_top() + egui::vec2(90.0, 90.0);
            builder = builder.with_position(crate::pane::place(ctx, second_window_id(ctx), first));
        }
        let closed = ctx.show_viewport_immediate(second_window_id(ctx), builder, |ui, class| {
            let ctx = ui.ctx().clone();
            crate::pane::settle(&ctx);
            crate::pane::lead(&ctx, self.view_rules());
            self.bounds[1].measure(&ctx);
            let inside = class == egui::ViewportClass::EmbeddedWindow;
            if inside {
                ui.set_min_size(egui::vec2(700.0, 480.0));
            }
            // Пока модель тащат мышью, копия ждёт: иначе она собиралась бы заново каждый кадр.
            let held = ctx.input(|i| i.pointer.any_down());
            let stale = |s: &Second, m: &OpenModel| s.copied.0 != m.serial || !held && s.copied.1 != m.doc.revision();
            if let Some(model) = main.model.as_ref().filter(|m| own(self).is_some_and(|s| stale(s, m))) {
                self.copy_for_second(model);
            }
            let focused = if inside { own(self).is_some_and(|s| s.keys) } else { ctx.input(|i| i.viewport().focused.unwrap_or(false)) };
            self.view_focus = true;
            if focused && !self.waits_answer() {
                self.second_input(&ctx);
            }
            self.sync_model(&ctx);
            self.update_preview();
            self.update_points();
            self.update_bones();
            self.second_panels(ui);
            egui::CentralPanel::no_frame().show(ui, |ui| self.viewport_ui(ui));
            self.hold_window(&ctx);
            if ctx.input(|i| i.pointer.any_pressed()) {
                let over = ctx.input(|i| i.pointer.interact_pos()).is_some_and(|at| ui.min_rect().contains(at));
                if let Some(second) = &mut self.second_view {
                    second.keys = over;
                }
            }
            ctx.input(|i| i.viewport().close_requested()) && !inside
        });
        self.bounds[1].settle(ctx, second_window_id(ctx));
        if closed && let Some(second) = &mut self.second_view {
            second.shown = false;
        }
    }

    fn second_input(&mut self, ctx: &egui::Context) {
        if ctx.text_edit_focused() || egui::Popup::is_any_open(ctx) {
            return;
        }
        fn each(items: &'static [Item], visit: &mut dyn FnMut(&'static str, &'static Item)) {
            for item in items {
                match item {
                    Do(_, keys, _) | Own(_, keys, ..) => visit(keys, item),
                    Sub(_, inner) => each(inner, visit),
                    _ => {}
                }
            }
        }
        let mut hit = Vec::new();
        for (_, items) in MENU {
            each(items, &mut |keys, item| {
                if commands::parse_keys(keys).is_some_and(|(modifiers, key)| screen::pressed(ctx, modifiers, key)) {
                    hit.push(item);
                }
            });
        }
        for item in hit {
            match item {
                Do(.., title) => drop(self.run_command(title, ctx)),
                Own(.., run) => run(self),
                _ => {}
            }
        }
        self.numpad_keys(ctx);
        self.plain_view_keys(ctx);
    }

    /// Клавиши без Ctrl, одинаковые у обоих добавочных окон: инструменты, что выбирать и что показывать.
    pub(super) fn plain_view_keys(&mut self, ctx: &egui::Context) {
        use egui::Key as K;
        let plain = |key| ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, key));
        for (key, tool) in [K::Num1, K::Num2, K::Num3, K::Num4, K::Num5, K::Num6].into_iter().zip(TOOLS) {
            if plain(key) {
                self.set_old_tool(tool.0);
            }
        }
        for (at, key) in [K::V, K::F, K::B, K::D, K::J].into_iter().enumerate() {
            if plain(key) {
                self.set_old_kind(at, !self.view.kinds[at]);
            }
        }
        self.show_keys(ctx);
    }

    /// Клавиши показа: вершины, нормали, лицевая сторона, рёбра, перспектива.
    pub(super) fn show_keys(&mut self, ctx: &egui::Context) {
        use egui::Key as K;
        let plain = |key| ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, key));
        if plain(K::X) {
            self.settings.show_mut().points ^= true;
        }
        if plain(K::N) {
            self.toggle_normals();
        }
        if plain(K::Z) {
            self.vertex_tools.facing_only ^= true;
        }
        if plain(K::W) {
            self.toggle_wire();
        }
        if plain(K::O) {
            self.toggle_flat();
        }
    }

    fn second_items(&mut self, ui: &mut egui::Ui, items: &'static [Item]) {
        ui.spacing_mut().item_spacing.y = 0.0;
        let ctx = ui.ctx().clone();
        for item in items {
            match item {
                Line => drop(ui.separator()),
                Do(label, keys, title) => {
                    let Some(command) = command(title) else { continue };
                    let on = command.on.map(|on| on(self));
                    if menu_row(ui, label, keys, on, (command.ready)(self)).clicked() {
                        ui.close();
                        (command.run)(self, &ctx);
                    }
                }
                Own(label, keys, on, run) => {
                    if menu_row(ui, label, keys, on(self), true).clicked() {
                        ui.close();
                        run(self);
                    }
                }
                Habit(label, of) => {
                    let on = *of(&mut self.settings.habits);
                    if menu_row(ui, label, "", Some(on), true).clicked() {
                        ui.close();
                        *of(&mut self.settings.habits) ^= true;
                    }
                }
                Sub(label, inner) => {
                    let row = menu_row(ui, label, SUBMENU, None, true);
                    egui::containers::menu::SubMenu::new().show(ui, &row, |ui| self.second_items(ui, inner));
                }
            }
        }
    }

    fn second_panels(&mut self, ui: &mut egui::Ui) {
        let frame = egui::Frame::new().fill(ui.visuals().panel_fill);
        let panels = own(self).is_some_and(|s| s.panels);
        egui::Panel::top("дополнительное: меню").frame(frame).show(ui, |ui| {
            egui::MenuBar::new().ui(ui, |ui| {
                for (title, items) in MENU {
                    let (name, key) = split(title);
                    let shown = ui.menu_button(titled(name, key, Color32::BLACK), |ui| self.second_items(ui, items));
                    let told = t!("Дополнительное: {}", name);
                    shown.response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, told.as_str()));
                    if key.is_some_and(|k| ui.input_mut(|i| i.consume_key(egui::Modifiers::ALT, k))) {
                        egui::Popup::open_id(ui.ctx(), egui::Popup::default_response_id(&shown.response));
                    }
                }
            });
            if panels {
                self.second_strip(ui);
            }
        });
        if panels {
            self.settings.show_view_tools = true;
            egui::Panel::bottom("дополнительное: показ").frame(frame).show(ui, |ui| self.legacy_view_bottom(ui));
        }
    }

    fn second_strip(&mut self, ui: &mut egui::Ui) {
        let button = |ui: &mut egui::Ui, text: &'static str, tip: &'static str, on: bool| {
            let tip = crate::i18n::tr(tip);
            // Полигонам старый редактор подсказки не дал, и всплывает сама подпись.
            let hint = if tip == t!("Полигоны") { text } else { tip };
            flat_button(ui, Face::Text(text), &t!("Дополнительное: {}", tip), hint, on, true).clicked()
        };
        strip(ui, |ui| {
            word(ui, t!("Выделение:"));
            for (at, (letter, tip)) in KINDS.into_iter().enumerate() {
                let on = self.view.kinds[at];
                if button(ui, crate::i18n::tr(letter), tip, on) {
                    self.set_old_kind(at, !on);
                }
            }
            edge(ui);
            word(ui, t!("Инструмент:"));
            for (tool, sign, tip) in TOOLS {
                if button(ui, sign, tip, self.view.tool == tool) {
                    self.set_old_tool(tool);
                }
            }
            edge(ui);
            word(ui, t!("Операция:"));
            for (letter, tip, title) in DEEDS {
                let on = command(title).and_then(|c| c.on).is_some_and(|on| on(self));
                if button(ui, crate::i18n::tr(letter), tip, on) {
                    self.run_command(title, &ui.ctx().clone());
                }
            }
        });
    }
}
