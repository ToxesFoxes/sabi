//! Окна команд: палитра, вопросы с числами, фигуры, теги, измерения,
//! плагины, настройки, справка.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};

use egui::{Align2, Key, RichText};
use pmx_doc::primitive::{self, Figure, FigureOptions};
use pmx_doc::tags;
use pmx_script::{Outcome, Plugin, Value};

use super::commands::{COMMANDS, Menu};
use super::*;
use crate::props::{grid, number_row, text_row, vector_row};
use crate::settings::{Module, Settings, Theme};

/// Какие окна открыты.
#[derive(Default)]
pub(super) struct Windows {
    pub settings: bool,
    pub keys: bool,
    pub about: bool,
    pub measure: bool,
    pub figure: bool,
    pub console: bool,
    pub welcome: bool,
}

/// Палитра команд.
#[derive(Default)]
pub(super) struct Palette {
    shown: bool,
    text: String,
    chosen: usize,
}

impl Palette {
    pub fn is_shown(&self) -> bool {
        self.shown
    }

    pub fn open(&mut self) {
        *self = Palette { shown: true, ..Palette::default() };
    }
}

/// Настройки окна создания фигур. Сохраняются между вызовами.
pub(super) struct FigureTools {
    pub figure: Figure,
    pub name: String,
    pub position: [f32; 3],
    pub into_selected: bool,
    pub bone: bool,
    pub body: bool,
    pub soft: bool,
}

impl Default for FigureTools {
    fn default() -> Self {
        Self {
            figure: Figure::Cube { size: [2.0; 3] },
            name: String::new(),
            position: [0.0, 5.0, 0.0],
            into_selected: false,
            bone: false,
            body: false,
            soft: false,
        }
    }
}

struct Running {
    name: String,
    result: Receiver<Result<Outcome, String>>,
    cancel: Arc<AtomicBool>,
    /// Состояние документа, с которого плагин начал: если модель за это время
    /// изменили, результат затёр бы чужую правку.
    revision: u64,
}

/// Плагины: список, окно параметров, выполнение и отчёт.
#[derive(Default)]
pub(super) struct PluginTools {
    pub found: Vec<Plugin>,
    problems: Vec<String>,
    loaded: bool,
    asking: Option<Plugin>,
    running: Option<Running>,
    report: Option<(String, Vec<String>)>,
    source: String,
}

fn window<'a>(title: &'a str, open: &'a mut bool) -> crate::pane::Window<'a> {
    crate::pane::Window::new(title).open(open).collapsible(false).resizable(true).default_pos(egui::pos2(460.0, 90.0)).default_width(420.0)
}

impl App {
    pub(super) fn windows_ui(&mut self, ctx: &egui::Context) {
        crate::pane::owned(ctx, None);
        self.palette_ui(ctx);
        self.question_ui(ctx);
        self.opening_ui(ctx);
        crate::pane::owned(ctx, Some(screen::view_window_id()));
        self.figure_ui(ctx);
        crate::pane::owned(ctx, Some(egui::ViewportId::ROOT));
        self.tags_ui(ctx);
        crate::pane::owned(ctx, None);
        self.measure_ui(ctx);
        self.timeline_ui(ctx);
        self.updates_ui(ctx);
        self.plugins_ui(ctx);
        self.settings_ui(ctx);
        self.help_ui(ctx);
        self.check_ui(ctx);
        self.dialogs_ui(ctx, screen::view_window_id());
        self.customize_ui(ctx);
        self.welcome_ui(ctx);
        self.send_ui(ctx);
        self.bridge_ui(ctx);
        self.old_launcher(ctx);
        crate::pane::owned(ctx, Some(screen::view_window_id()));
        if self.legacy() {
            self.old_effects(ctx);
            self.mirror_ui(ctx);
            self.picture_ui(ctx);
        } else {
            self.effects_ui(ctx);
        }
        self.anchors_ui(ctx);
        self.second_window(ctx);
        self.transform_window(ctx);
        self.player_window(ctx);
        self.sculpt_window(ctx);
        crate::pane::owned(ctx, None);
    }

    // ───────────────────────────── палитра команд ─────────────────────────────

    fn palette_ui(&mut self, ctx: &egui::Context) {
        if !self.palette.shown {
            return;
        }
        let needle = self.palette.text.to_lowercase();
        let words: Vec<&str> = needle.split_whitespace().collect();
        let menu_of = |menu: Menu| crate::i18n::tr(menu.title());
        let fits = |text: &str| {
            let text = text.to_lowercase();
            words.iter().all(|w| text.contains(w))
        };
        // Кто привык к PMX Editor, ищет команду под прежним названием.
        let mut former: Vec<&str> = Vec::new();
        if !words.is_empty() {
            super::legacy::for_each_command(&mut |label, title| {
                if fits(crate::i18n::tr(label)) {
                    former.push(title);
                }
            });
        }
        // Сначала совпадения в названии, затем в прежнем названии и пояснении.
        let mut found: Vec<(usize, usize)> = COMMANDS
            .iter()
            .enumerate()
            .filter(|(_, c)| self.offers(c))
            .filter_map(|(i, c)| {
                let title = format!("{} {}", menu_of(c.menu), crate::i18n::tr(c.title));
                if fits(&title) {
                    Some((0, i))
                } else if former.contains(&c.title) {
                    Some((1, i))
                } else {
                    fits(&format!("{title} {}", crate::i18n::tr(c.hint))).then_some((2, i))
                }
            })
            .collect();
        found.sort_unstable();
        let objects = if words.is_empty() { Vec::new() } else { self.objects_named(&needle) };
        let (up, down, enter, escape) = ctx.input_mut(|i| {
            let mut hit = |key| i.consume_key(egui::Modifiers::NONE, key);
            (hit(Key::ArrowUp), hit(Key::ArrowDown), hit(Key::Enter), hit(Key::Escape))
        });
        let last = (found.len() + objects.len()).saturating_sub(1);
        let mut chosen = self.palette.chosen.min(last);
        if down {
            chosen = (chosen + 1).min(last);
        }
        if up {
            chosen = chosen.saturating_sub(1);
        }
        let mut run = enter.then(|| found.get(chosen).map(|f| f.1)).flatten();
        let mut show = enter.then(|| chosen.checked_sub(found.len())).flatten();
        let mut close = escape;
        let shown = egui::Window::new(t!("Найти команду"))
            .title_bar(false)
            .resizable(false)
            .anchor(Align2::CENTER_TOP, egui::vec2(0.0, 70.0))
            .fixed_size(egui::vec2(560.0, 420.0))
            .show(ctx, |ui| {
                let edit = egui::TextEdit::singleline(&mut self.palette.text).hint_text(t!("Команда, кость, морф, материал…"));
                let response = ui.add(edit.desired_width(f32::INFINITY));
                response.request_focus();
                if response.changed() {
                    chosen = 0;
                }
                ui.add_space(4.0);
                egui::ScrollArea::vertical().max_height(360.0).auto_shrink(false).show(ui, |ui| {
                    for (row, (_, index)) in found.iter().enumerate() {
                        let command = &COMMANDS[*index];
                        let ready = (command.ready)(self);
                        let text = format!("{} › {}", menu_of(command.menu), crate::i18n::tr(command.title));
                        let button = egui::Button::selectable(row == chosen, text)
                            .shortcut_text(self.keys.of(command.title))
                            .min_size(egui::vec2(530.0, 0.0));
                        let response = ui
                            .add_enabled(ready, button)
                            .on_hover_text(crate::i18n::tr(command.hint))
                            .on_disabled_hover_text(crate::i18n::tr(command.hint));
                        if row == chosen && (up || down) {
                            response.scroll_to_me(None);
                        }
                        if response.clicked() {
                            run = Some(*index);
                        }
                    }
                    for (at, (_, _, _, name, kind)) in objects.iter().enumerate() {
                        let row = found.len() + at;
                        let line = crate::panels::Row {
                            index: None,
                            name,
                            detail: kind,
                            depth: 0,
                            on: row == chosen,
                            main: false,
                            label: Some(t!("Перейти: {}", name)),
                        };
                        let response = line.show(ui);
                        if row == chosen && (up || down) {
                            response.scroll_to_me(None);
                        }
                        if response.clicked() {
                            show = Some(at);
                        }
                    }
                    if found.is_empty() && objects.is_empty() {
                        ui.weak(t!("Ничего не нашлось."));
                    }
                });
            });
        // Щелчок мимо закрывает палитру.
        if let Some(shown) = shown {
            close |= ctx.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|at| !shown.response.rect.contains(at)));
        }
        self.palette.chosen = chosen;
        if let Some(command) = run.map(|i| &COMMANDS[i]) {
            self.palette.shown = false;
            if (command.ready)(self) {
                (command.run)(self, ctx);
            } else {
                self.say(t!("Сейчас недоступно: {}", crate::i18n::tr(command.hint)));
            }
        } else if let Some((tab, list, index, ..)) = show.and_then(|at| objects.into_iter().nth(at)) {
            self.palette.shown = false;
            self.select(list, Some(index));
            self.go_to(tab);
        } else if close {
            self.palette.shown = false;
        }
    }

    /// Объекты модели, в имени которых есть `needle`: раздел, список, номер, имя и вид с номером.
    fn objects_named(&self, needle: &str) -> Vec<(Tab, List, usize, String, String)> {
        use pmx_doc::names::{Language, names};
        const MOST: usize = 40;
        let Some(pmx) = self.document().map(Document::pmx) else { return Vec::new() };
        let mut found = Vec::new();
        for (tab, title) in Tab::ALL {
            let Some(list) = tab.list() else { continue };
            let title = crate::i18n::tr(title);
            let own = if list == List::Textures { pmx.textures.clone() } else { names(pmx, list, Language::Japanese) };
            let mut english = names(pmx, list, Language::English).into_iter();
            for (index, name) in own.into_iter().enumerate() {
                let english = english.next().unwrap_or_default();
                if name.to_lowercase().contains(needle) || english.to_lowercase().contains(needle) {
                    found.push((tab, list, index, name, format!("{title} №{index}")));
                    if found.len() == MOST {
                        return found;
                    }
                }
            }
        }
        found
    }

    // ───────────────────────────── вопрос с числами ─────────────────────────────

    fn question_ui(&mut self, ctx: &egui::Context) {
        let Some(question) = &mut self.question else { return };
        let (mut open, mut done, mut cancel) = (true, false, false);
        window(crate::i18n::tr(question.title), &mut open).resizable(false).show(ctx, |ui| {
            grid(ui, "вопрос", |ui| {
                for (label, value, speed) in &mut question.fields {
                    if let Some(new) = number_row(ui, crate::i18n::tr(label), *value, *speed, -100_000.0..=100_000.0) {
                        *value = new;
                    }
                }
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                done = ui.button(t!("Применить")).clicked();
                cancel = ui.button(t!("Отмена")).clicked();
            });
        });
        if done && let Some(question) = self.question.take() {
            let values: Vec<f32> = question.fields.iter().map(|f| f.1).collect();
            (question.run)(self, &values);
        } else if cancel || !open {
            self.question = None;
        }
    }

    // ───────────────────────────── фигуры ─────────────────────────────

    fn figure_ui(&mut self, ctx: &egui::Context) {
        if !self.windows.figure {
            return;
        }
        if self.legacy() {
            return self.old_figure(ctx);
        }
        let (mut open, mut create) = (true, false);
        let target = self.model.as_ref().and_then(|m| m.selection.material.primary());
        let tools = &mut self.figures;
        window(t!("Создать фигуру"), &mut open).resizable(false).show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                for figure in [
                    Figure::Plane { width: 4.0, height: 4.0, columns: 1, rows: 1 },
                    Figure::Cube { size: [2.0; 3] },
                    Figure::Sphere { radius: 1.0, slices: 24, stacks: 16 },
                    Figure::Cylinder { bottom: 1.0, top: 1.0, height: 3.0, slices: 24, stacks: 1 },
                    Figure::Torus { inner: 0.3, outer: 1.5, sides: 12, rings: 32 },
                    Figure::Rope { length: 10.0, segments: 20 },
                ] {
                    let same = std::mem::discriminant(&figure) == std::mem::discriminant(&tools.figure);
                    if ui.selectable_label(same, crate::i18n::tr(figure.name())).clicked() && !same {
                        tools.figure = figure;
                    }
                }
            });
            ui.separator();
            fn size(ui: &mut egui::Ui, label: &str, value: &mut f32) {
                if let Some(v) = number_row(ui, label, *value, 0.05, 0.0..=10_000.0) {
                    *value = v;
                }
            }
            fn count(ui: &mut egui::Ui, label: &str, value: &mut usize) {
                if let Some(v) = number_row(ui, label, *value as f32, 0.2, 1.0..=512.0) {
                    *value = v.round() as usize;
                }
            }
            grid(ui, "фигура", |ui| {
                match &mut tools.figure {
                    Figure::Plane { width, height, columns, rows } => {
                        size(ui, t!("Ширина"), width);
                        size(ui, t!("Высота"), height);
                        count(ui, t!("Частей вширь"), columns);
                        count(ui, t!("Частей ввысь"), rows);
                    }
                    Figure::Cube { size: value } => {
                        if let Some(v) = vector_row(ui, t!("Размер"), *value, 0.05, 1.0) {
                            *value = v;
                        }
                    }
                    Figure::Sphere { radius, slices, stacks } => {
                        size(ui, t!("Радиус"), radius);
                        count(ui, t!("Частей по кругу"), slices);
                        count(ui, t!("Частей ввысь"), stacks);
                    }
                    Figure::Cylinder { bottom, top, height, slices, stacks } => {
                        size(ui, t!("Радиус снизу"), bottom);
                        size(ui, t!("Радиус сверху"), top);
                        size(ui, t!("Высота"), height);
                        count(ui, t!("Частей по кругу"), slices);
                        count(ui, t!("Частей ввысь"), stacks);
                    }
                    Figure::Torus { inner, outer, sides, rings } => {
                        size(ui, t!("Радиус кольца"), outer);
                        size(ui, t!("Толщина"), inner);
                        count(ui, t!("Частей по кругу"), rings);
                        count(ui, t!("Частей в сечении"), sides);
                    }
                    Figure::Rope { length, segments } => {
                        size(ui, t!("Длина"), length);
                        count(ui, t!("Звеньев"), segments);
                    }
                }
                if let Some(v) = vector_row(ui, t!("Место"), tools.position, 0.05, 1.0) {
                    tools.position = v;
                }
                if let Some(v) = text_row(ui, t!("Имя"), &tools.name) {
                    tools.name = v;
                }
            });
            ui.add_enabled(target.is_some(), egui::Checkbox::new(&mut tools.into_selected, t!("В выбранный материал")))
                .on_hover_text(t!("Иначе фигура получит свой материал"));
            ui.checkbox(&mut tools.bone, t!("Со своей костью"));
            ui.checkbox(&mut tools.body, t!("С телом для физики"));
            ui.checkbox(&mut tools.soft, t!("Мягкое тело")).on_hover_text(t!("Ткань или верёвка, только PMX 2.1; верхний край закреплён"));
            ui.add_space(6.0);
            create = ui.button(t!("Создать фигуру")).clicked();
        });
        self.windows.figure = open;
        if create {
            self.create_figure(Quat::IDENTITY);
        }
    }

    /// Поставить фигуру в модель, повернув её на `turn` вокруг своего места.
    pub(super) fn create_figure(&mut self, turn: Quat) {
        let tools = &self.figures;
        if let Some(model) = &mut self.model {
            let target = model.selection.material.primary();
            let options = FigureOptions {
                name: if tools.name.trim().is_empty() { tools.figure.name().to_owned() } else { tools.name.clone() },
                position: tools.position,
                material: target.filter(|_| tools.into_selected && !tools.soft),
                bone: tools.bone,
                body: tools.body,
                soft_body: tools.soft,
            };
            let figure = tools.figure;
            let made = model.doc.edit("Создать фигуру", primitive::SECTIONS, |p| {
                if options.soft_body {
                    p.header.version = 2.1;
                }
                let made = primitive::create(p, &figure, &options);
                if turn != Quat::IDENTITY {
                    for vertex in &mut p.vertices[made.vertices.clone()] {
                        let pivot = Vec3::from(options.position);
                        vertex.position = (pivot + turn * (Vec3::from(vertex.position) - pivot)).into();
                        vertex.normal = (turn * Vec3::from(vertex.normal)).into();
                    }
                }
                made
            });
            model.reconcile();
            model.select_vertices(made.vertices.clone(), SelectMode::Replace);
            model.selection.material.set(Some(made.material));
            self.tab = Tab::Vertices;
            self.say(t!("Создано вершин: {}", made.vertices.len()));
        }
    }

    // ───────────────────────────── теги ─────────────────────────────

    fn tags_ui(&mut self, ctx: &egui::Context) {
        if self.legacy() {
            return;
        }
        let Some(rows) = &mut self.tag_rows else { return };
        let (mut open, mut apply, mut remove) = (true, false, None);
        window(t!("Теги модели"), &mut open).show(ctx, |ui| {
            ui.weak(t!(
                "Теги лежат в английском комментарии модели: <имя>текст</имя>. Ими программы передают свои данные — например, readme \
                 с путём к описанию модели."
            ));
            for (index, (name, value)) in rows.iter_mut().enumerate() {
                ui.push_id(index, |ui| {
                    ui.horizontal(|ui| {
                        let label = ui.label(t!("Тег"));
                        ui.add(egui::TextEdit::singleline(name).desired_width(120.0)).labelled_by(label.id);
                        let label = ui.label(t!("Текст"));
                        ui.add(egui::TextEdit::singleline(value).desired_width(200.0)).labelled_by(label.id);
                        if ui.small_button(t!("Убрать")).clicked() {
                            remove = Some(index);
                        }
                    });
                });
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if ui.button(t!("Добавить тег")).clicked() {
                    rows.push(("readme".to_owned(), String::new()));
                }
                apply = ui.button(t!("Записать теги")).clicked();
            });
        });
        if let Some(index) = remove {
            rows.remove(index);
        }
        if apply {
            let rows = rows.clone();
            self.edit("Теги модели", Sections::INFO, |p| {
                let text = &mut p.info.comment_en;
                for (name, _) in tags::list(text) {
                    *text = tags::remove(text, &name);
                }
                for (name, value) in rows.iter().filter(|(name, _)| !name.trim().is_empty()) {
                    *text = tags::set(text, name.trim(), value);
                }
            });
            self.tag_rows = None;
        } else if !open {
            self.tag_rows = None;
        }
    }

    // ───────────────────────────── измерения ─────────────────────────────

    /// Точки, которые измеряет окно: выбранные вершины, кости, тела или соединения.
    fn measured(&self) -> Vec<Vec3> {
        let Some(model) = &self.model else { return Vec::new() };
        let p = model.doc.pmx();
        let at = |list: List| model.selection.get(list).all();
        match self.tab {
            Tab::Bones => at(List::Bones).into_iter().map(|i| p.bones[i].position.into()).collect(),
            Tab::Bodies => at(List::Bodies).into_iter().map(|i| p.rigid_bodies[i].position.into()).collect(),
            Tab::Joints => at(List::Joints).into_iter().map(|i| p.joints[i].position.into()).collect(),
            _ => model.selected_vertices().into_iter().map(|i| p.vertices[i].position.into()).collect(),
        }
    }

    fn measure_ui(&mut self, ctx: &egui::Context) {
        if !self.windows.measure {
            return;
        }
        let points = self.measured();
        let mut open = true;
        window(t!("Измерения"), &mut open).resizable(false).default_width(280.0).show(ctx, |ui| {
            if points.is_empty() {
                ui.weak(t!("Выберите вершины, кости, тела или соединения."));
                return;
            }
            let (low, high) = points.iter().fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(l, h), p| (l.min(*p), h.max(*p)));
            let show = |v: Vec3| format!("{:.3}  {:.3}  {:.3}", v.x, v.y, v.z);
            grid(ui, "измерения", |ui| {
                props::read_only_row(ui, t!("Точек"), points.len().to_string());
                props::read_only_row(ui, t!("Середина"), show((low + high) * 0.5));
                props::read_only_row(ui, t!("Размер"), show(high - low));
                if let [a, b] = points.as_slice() {
                    props::read_only_row(ui, t!("Расстояние"), format!("{:.4}", a.distance(*b)));
                }
                if let [a, b, c] = points.as_slice() {
                    let angle = (*a - *b).angle_between(*c - *b).to_degrees();
                    props::read_only_row(ui, t!("Угол у второй точки"), format!("{angle:.2}°"));
                }
            });
        });
        self.windows.measure = open;
    }

    // ───────────────────────────── плагины ─────────────────────────────

    /// Папки, в которых ищутся плагины.
    fn plugin_folders(&self) -> Vec<PathBuf> {
        let beside = std::env::current_exe().ok().and_then(|exe| Some(exe.parent()?.join("plugins")));
        beside.into_iter().chain(self.settings.plugin_folder.clone()).collect()
    }

    pub fn reload_plugins(&mut self) {
        let (mut found, mut problems) = (Vec::new(), Vec::new());
        for folder in self.plugin_folders() {
            let (more, bad) = pmx_script::discover(&folder);
            found.extend(more);
            problems.extend(bad);
        }
        self.plugins.loaded = true;
        self.plugins.found = found;
        self.plugins.problems = problems;
    }

    pub(super) fn open_plugin_folder(&mut self) {
        let Some(folder) = self.plugin_folders().into_iter().next_back() else { return };
        if std::fs::create_dir_all(&folder).is_err() {
            self.error = Some(t!("не удалось создать папку {}", folder.display()));
            return;
        }
        self.open_outside(&folder);
    }

    /// Открыть файл или папку тем, чем их открывает система.
    pub(super) fn open_outside(&mut self, path: &Path) {
        let opener = if cfg!(windows) {
            "explorer"
        } else if cfg!(target_os = "macos") {
            "open"
        } else {
            "xdg-open"
        };
        if std::process::Command::new(opener).arg(path).spawn().is_err() {
            self.say(t!("Открыть не удалось: {}", path.display()));
        }
    }

    /// Пункты меню «Плагины» — найденные плагины.
    /// Есть ли хоть один плагин: без них меню старого редактора серое.
    pub(super) fn has_plugins(&mut self) -> bool {
        if !self.plugins.loaded {
            self.reload_plugins();
        }
        !self.plugins.found.is_empty() || self.settings.old_editor.is_some()
    }

    pub(super) fn plugin_menu(&mut self, ui: &mut egui::Ui) {
        if !self.plugins.loaded {
            self.reload_plugins();
        }
        let old = self.legacy() && self.settings.old_editor.is_some();
        if old {
            self.plugin_shelves(ui);
        }
        let ready = self.model.is_some() && self.plugins.running.is_none();
        let mut start = None;
        for plugin in &self.plugins.found {
            if ui.add_enabled(ready, egui::Button::new(plugin.name.as_str())).on_hover_text(plugin.description.as_str()).clicked() {
                ui.close();
                start = Some(plugin.clone());
            }
        }
        if self.plugins.found.is_empty() && !old {
            ui.weak(t!("Плагинов не найдено"));
        }
        for problem in &self.plugins.problems {
            ui.colored_label(WARNING_COLOR, problem);
        }
        if !self.legacy() {
            self.old_plugin_menu(ui);
            ui.separator();
        }
        if let Some(plugin) = start {
            // Плагин с параметрами сначала спрашивает о них.
            if plugin.parameters.is_empty() { self.run_plugin(&plugin) } else { self.plugins.asking = Some(plugin) }
        }
    }

    /// Запустить плагин в отдельном потоке: окно при этом не замирает.
    pub fn run_plugin(&mut self, plugin: &Plugin) {
        let plugin_copy = plugin.clone();
        self.start_script(plugin.name.clone(), move |pmx, selection, folder, cancel| {
            pmx_script::run(&plugin_copy, pmx, selection, folder.as_deref(), cancel)
        });
    }

    /// Выполнить текст сценария над открытой моделью.
    pub fn run_script(&mut self, source: String) {
        self.start_script(t!("Консоль").to_owned(), move |pmx, selection, _, cancel| {
            pmx_script::run_script(&source, &[], pmx, selection, cancel)
        });
    }

    fn start_script(
        &mut self,
        name: String,
        job: impl FnOnce(Pmx, pmx_script::Selection, Option<PathBuf>, Arc<AtomicBool>) -> Result<Outcome, String> + Send + 'static,
    ) {
        let Some(model) = self.model.as_ref().filter(|_| self.plugins.running.is_none()) else { return };
        let selection = pmx_script::Selection {
            vertices: model.selected_vertices(),
            lists: pmx_script::LISTS.iter().map(|(list, name)| (*name, model.selection.get(*list).all())).collect(),
        };
        let (pmx, revision) = (model.doc.pmx().clone(), model.doc.revision());
        let folder = model.doc.path().and_then(Path::parent).map(Path::to_owned);
        let (sender, result) = channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        std::thread::spawn(move || drop(sender.send(job(pmx, selection, folder, flag))));
        self.plugins.running = Some(Running { name, result, cancel, revision });
    }

    /// Работает ли сейчас плагин.
    pub fn plugin_running(&self) -> bool {
        self.plugins.running.is_some()
    }

    fn plugins_ui(&mut self, ctx: &egui::Context) {
        if let Some(plugin) = &mut self.plugins.asking {
            let (mut open, mut run) = (true, false);
            let title = plugin.name.clone();
            window(&title, &mut open).show(ctx, |ui| {
                ui.weak(plugin.description.as_str());
                grid(ui, "параметры плагина", |ui| {
                    for p in &mut plugin.parameters {
                        match &mut p.value {
                            Value::Number(v) => {
                                if let Some(new) = number_row(ui, &p.title, *v, 0.01, f32::MIN..=f32::MAX) {
                                    *v = new;
                                }
                            }
                            Value::Flag(v) => {
                                ui.label("");
                                ui.checkbox(v, p.title.as_str());
                                ui.end_row();
                            }
                            Value::Text(v) => {
                                if let Some(new) = text_row(ui, &p.title, v) {
                                    *v = new;
                                }
                            }
                        }
                    }
                });
                run = ui.button(t!("Запустить")).clicked();
            });
            if run && let Some(plugin) = self.plugins.asking.take() {
                self.run_plugin(&plugin);
            } else if !open {
                self.plugins.asking = None;
            }
        }
        if let Some(running) = &self.plugins.running {
            match running.result.try_recv() {
                Ok(result) => {
                    let Some(running) = self.plugins.running.take() else { return };
                    self.finish_plugin(running, result);
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    let mut stop = false;
                    window(t!("Плагин работает"), &mut true).resizable(false).show(ctx, |ui| {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(running.name.as_str());
                            stop = ui.button(t!("Остановить")).clicked();
                        });
                    });
                    if stop {
                        running.cancel.store(true, Ordering::Relaxed);
                    }
                    ctx.request_repaint_after(Duration::from_millis(50));
                }
                Err(_) => {
                    self.error = Some(t!("Плагин «{}» сломался", running.name));
                    self.plugins.running = None;
                }
            }
        }
        if let Some((title, lines)) = &self.plugins.report {
            let mut open = true;
            window(title, &mut open).show(ctx, |ui| {
                egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                    lines.iter().for_each(|line| drop(ui.label(crate::i18n::dynamic(line))));
                });
            });
            if !open {
                self.plugins.report = None;
            }
        }
        if self.windows.console {
            let (mut open, mut run) = (true, false);
            window(t!("Консоль сценариев"), &mut open).default_width(560.0).show(ctx, |ui| {
                ui.weak(t!(
                    "Язык Rhai. Главное: count, get, set, add, remove, find, selected, select, print. Подробнее — в файле plugins/ПРОЧТИ.md"
                ));
                let edit = egui::TextEdit::multiline(&mut self.plugins.source).code_editor().desired_rows(12).desired_width(f32::INFINITY);
                ui.add(edit.hint_text("for b in selected(\"bones\") { print(get(\"bones\", b).name); }"));
                run = ui.add_enabled(self.plugins.running.is_none(), egui::Button::new(t!("Выполнить"))).clicked();
            });
            self.windows.console = open;
            if run {
                self.run_script(self.plugins.source.clone());
            }
        }
    }

    fn finish_plugin(&mut self, running: Running, result: Result<Outcome, String>) {
        let outcome = match result {
            Ok(outcome) => outcome,
            Err(problem) => {
                self.error = Some(format!("{}: {problem}", running.name));
                return;
            }
        };
        let Some(model) = &mut self.model else { return };
        if model.doc.revision() != running.revision {
            self.error = Some(t!("{}: пока плагин работал, модель изменилась; результат не применён", running.name));
            return;
        }
        self.error = None;
        let Outcome { pmx, selection, log } = outcome;
        let before = model.doc.revision();
        model.doc.edit(&running.name, Sections::ALL, |p| *p = pmx);
        model.reconcile();
        if let Some(selection) = selection {
            model.select_vertices(selection.vertices, SelectMode::Replace);
            for (list, name) in pmx_script::LISTS {
                let len = list.len(model.doc.pmx());
                let chosen = selection.lists.get(name).cloned().unwrap_or_default();
                model.selection.of(list).set_many(chosen.into_iter().filter(|i| *i < len), None);
            }
        }
        let changed = if model.doc.revision() == before { t!("модель не изменилась") } else { t!("готово") };
        self.say(format!("{}: {changed}", running.name));
        if !log.is_empty() {
            self.plugins.report = Some((running.name, log));
        }
    }

    // ───────────────────────────── настройки ─────────────────────────────

    fn settings_ui(&mut self, ctx: &egui::Context) {
        if !self.windows.settings {
            return;
        }
        let mut open = true;
        let mut next: Settings = self.settings.clone();
        window(t!("Настройки"), &mut open).default_width(460.0).show(ctx, |ui| {
            grid(ui, "настройки", |ui| {
                ui.label(t!("Язык"));
                ui.horizontal_wrapped(|ui| {
                    for (code, name) in crate::i18n::languages() {
                        ui.selectable_value(&mut next.language, code, name);
                    }
                });
                ui.end_row();
                ui.label(t!("Тема"));
                ui.horizontal(|ui| {
                    for (theme, name) in [(Theme::Dark, t!("тёмная")), (Theme::Light, t!("светлая")), (Theme::System, t!("как в системе"))]
                    {
                        ui.selectable_value(&mut next.theme, theme, name);
                    }
                });
                ui.end_row();
                ui.label(t!("Масштаб"));
                ui.horizontal(|ui| {
                    for scale in [0.85, 1.0, 1.15, 1.3, 1.5, 1.75] {
                        ui.selectable_value(&mut next.scale, scale, format!("{:.0}%", scale * 100.0));
                    }
                });
                ui.end_row();
                if let Some(v) = number_row(ui, t!("Запасная копия, минут"), next.autosave_minutes as f32, 0.1, 0.0..=120.0)
                {
                    next.autosave_minutes = v.round() as u32;
                }
                if let Some(v) = number_row(ui, t!("Точка возврата, минут"), next.points_minutes as f32, 0.1, 0.0..=120.0) {
                    next.points_minutes = v.round() as u32;
                }
                if let Some(v) = number_row(ui, t!("Место под точки, МБ"), next.points_megabytes as f32, 16.0, 0.0..=65536.0) {
                    next.points_megabytes = v.round() as u32;
                }
            });
            ui.weak(t!("Запасная копия несохранённой модели пишется рядом с файлом: «имя.autosave.pmx». Ноль — не писать."));
            ui.weak(t!("Точки возврата видны в окне «История изменений». Когда места не хватает, убираются самые старые; ноль мегабайт — не писать вовсе."));
            ui.checkbox(&mut next.check_updates, t!("Проверять обновления при запуске"))
                .on_hover_text(t!("Программа спрашивает у GitHub номер последней версии. О вас и моделях ничего не отправляется"));
            ui.checkbox(&mut next.watch_textures, t!("Перечитывать текстуры, когда меняются их файлы"));
            props::section(ui, t!("Части программы"));
            ui.weak(t!("Выключенная часть исчезает из меню и поиска команд. Модель это не меняет."));
            for (module, name, hint) in Module::ALL.map(|(m, name, hint)| (m, crate::i18n::tr(name), crate::i18n::tr(hint))) {
                let mut on = next.has(module);
                if ui.checkbox(&mut on, name).on_hover_text(hint).changed() {
                    next.off.retain(|m| *m != module);
                    if !on {
                        next.off.push(module);
                    }
                }
            }
            props::section(ui, t!("Стандартные toon-текстуры"));
            ui.weak(t!("Свои toon01.bmp … toon10.bmp MMD хранит у себя. Укажите её папку, иначе показаны похожие."));
            ui.horizontal(|ui| {
                ui.label(next.toon_folder.as_ref().map_or_else(|| t!("похожие, встроенные").to_owned(), |p| p.display().to_string()));
                if ui.button(t!("Папка MMD…")).clicked()
                    && let Some(folder) = sabi_ui::files::FileDialog::new().pick_folder()
                {
                    next.toon_folder = Some(folder);
                }
                if next.toon_folder.is_some() && ui.button(t!("Сбросить")).clicked() {
                    next.toon_folder = None;
                }
            });
            props::section(ui, t!("Папка плагинов"));
            ui.horizontal(|ui| {
                ui.label(
                    next.plugin_folder.as_ref().map_or_else(|| t!("только рядом с программой").to_owned(), |p| p.display().to_string()),
                );
                if ui.button(t!("Указать…")).clicked()
                    && let Some(folder) = sabi_ui::files::FileDialog::new().pick_folder()
                {
                    next.plugin_folder = Some(folder);
                    self.plugins.loaded = false;
                }
            });
        });
        self.windows.settings = open;
        if next != self.settings {
            self.change_settings(next, ctx);
        }
    }

    /// Применить и записать настройки.
    pub fn change_settings(&mut self, next: Settings, ctx: &egui::Context) {
        let before = std::mem::replace(&mut self.settings, next);
        if before.toon_folder != self.settings.toon_folder {
            self.reload_textures();
        }
        if (&before.keys, before.layout, before.key_set) != (&self.settings.keys, self.settings.layout, self.settings.key_set) {
            self.keys = KeyMap::new(&self.settings);
        }
        if before.language != self.settings.language {
            crate::i18n::set_language(&self.settings.language);
        }
        let looks = |s: &Settings| (s.theme, s.scale, s.accent, s.layout);
        if looks(&before) != looks(&self.settings) {
            crate::theme::apply(ctx, &self.settings);
        }
        if before.layout != self.settings.layout {
            self.enter_look();
        }
        self.store_settings();
    }

    pub(super) fn store_settings(&mut self) {
        (self.settings.show_grid, self.settings.show_edges, self.settings.floor) = (self.show_grid, self.show_edges, self.floor_enabled);
        if let Some(path) = &self.settings_path
            && let Err(e) = self.settings.save(path)
        {
            self.error = Some(t!("настройки не записаны: {}", e));
        }
    }

    // ───────────────────────────── справка ─────────────────────────────

    fn help_ui(&mut self, ctx: &egui::Context) {
        if self.windows.keys {
            let mut open = true;
            window(t!("Сочетания клавиш"), &mut open).show(ctx, |ui| {
                egui::ScrollArea::vertical().max_height(460.0).show(ui, |ui| {
                    grid(ui, "клавиши", |ui| {
                        {
                            let (keys, what) = ("Ctrl+C / Ctrl+V", t!("Копировать и вставить строки списка"));
                            ui.label(RichText::new(keys).monospace());
                            ui.label(what);
                            ui.end_row();
                        }
                        for command in COMMANDS.iter().filter(|c| !self.keys.of(c.title).is_empty() && self.offers(c)) {
                            ui.label(RichText::new(self.keys.of(command.title)).monospace());
                            ui.label(crate::i18n::tr(command.title));
                            ui.end_row();
                        }
                    });
                    props::section(ui, t!("Мышь в 3D-виде"));
                    for line in [
                        t!("Правая кнопка — вращение камеры, средняя или Shift — сдвиг, колесо — масштаб, двойной щелчок — вся модель"),
                        t!("Щелчок — выбор, по пустому месту — снять, Ctrl+щелчок — ещё один, Ctrl+рамка — выбор рамкой"),
                        t!("На вкладках «Вершины» и «Грани» левая кнопка выбирает: щелчком и рамкой, Shift добавляет, Ctrl убирает"),
                    ] {
                        ui.label(line);
                    }
                });
            });
            self.windows.keys = open;
        }
        if self.windows.about {
            let mut open = true;
            let mut copied = false;
            let mut asked = None;
            window(t!("О программе"), &mut open).resizable(false).show(ctx, |ui| {
                ui.heading(APP_NAME);
                ui.label(t!("Версия {}", env!("CARGO_PKG_VERSION")));
                ui.horizontal(|ui| {
                    match option_env!("PMX_BUILD") {
                        Some(build) => ui.label(t!("Сборка: {}", build)),
                        None => ui.label(t!("Сборка разработчика")),
                    };
                    if ui.button(t!("Скопировать для сообщения об ошибке")).clicked() {
                        ctx.copy_text(version_line());
                        copied = true;
                    }
                });
                ui.label(t!("Редактор моделей MikuMikuDance: PMX 2.0 и 2.1, PMD, движения VMD, позы VPD."));
                ui.horizontal_wrapped(|ui| {
                    ui.label(t!("Свободная программа: лицензия GNU GPL версии 3 или новее, без гарантий."));
                    ui.hyperlink_to(t!("Исходный код"), env!("CARGO_PKG_REPOSITORY"));
                });
                ui.weak(t!("Файл, который не правили, сохраняется байт в байт таким же, каким был прочитан."));
                // В меню прежнего вида только то, что было в PMX Editor: всё своё программа держит здесь.
                if self.legacy() {
                    ui.separator();
                    ui.horizontal_wrapped(|ui| {
                        for (title, command) in [
                            (t!("Новый вид программы"), "Вид как в PMX Editor"),
                            (t!("Настройки…"), "Настройки…"),
                            (t!("Настройка интерфейса…"), "Настройка интерфейса…"),
                            (t!("Сочетания клавиш"), "Сочетания клавиш"),
                            (t!("Проверить обновления…"), "Проверить обновления…"),
                            (t!("Собрать архив для отладки…"), "Собрать архив для отладки…"),
                        ] {
                            if ui.button(title).clicked() {
                                asked = Some(command);
                            }
                        }
                    });
                }
            });
            self.windows.about = open;
            if let Some(command) = asked {
                self.run_command(command, ctx);
            }
            if copied {
                self.say(t!("Версия скопирована"));
            }
        }
    }
}

/// Что за программа у пользователя — одной строкой, чтобы вставить в сообщение об ошибке.
pub fn version_line() -> String {
    format!("{APP_NAME} {} ({})", env!("CARGO_PKG_VERSION"), option_env!("PMX_BUILD").unwrap_or("сборка разработчика"))
}
