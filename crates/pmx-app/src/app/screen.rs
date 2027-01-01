//! Меню, панели и окна команд.

use pmx_doc::assist;

use super::commands::{COMMANDS, Command, Menu};
use super::*;

pub(super) use crate::pane::hold;

/// Забрать нажатие. Ctrl+X и Ctrl+V система отдаёт готовыми событиями «вырезать» и «вставить».
pub(super) fn pressed(ctx: &egui::Context, modifiers: egui::Modifiers, key: egui::Key) -> bool {
    ctx.input_mut(|i| {
        // Shift+Delete — своя команда: когда ей нечего делать, удалять что-то другое нельзя.
        if key == egui::Key::Delete && i.modifiers.shift != modifiers.shift {
            return false;
        }
        let ready = |e: &egui::Event| match e {
            egui::Event::Cut => key == egui::Key::X,
            // Без Ctrl это ответ на просьбу о вставке из меню: она предназначена не клавише.
            egui::Event::Paste(_) => key == egui::Key::V && i.modifiers.command,
            _ => false,
        };
        let given = modifiers == egui::Modifiers::COMMAND && i.events.iter().any(ready);
        if given {
            i.events.retain(|e| !ready(e));
        }
        given || i.consume_key(modifiers, key)
    })
}

/// Шаг истории, который сейчас отменят или вернут: по нему прежний вид открывает вкладку.
struct Shown {
    sections: Sections,
    only: Option<usize>,
    /// Строки, которые правили поштучно; пусто — правили весь список.
    rows: Option<Vec<usize>>,
    /// Длины списков до этого и прежние грани, если меняются они.
    counts: [usize; 7],
    faces: Vec<u32>,
}

/// Списки по порядку, в каком старый редактор возвращал их: вкладка остаётся за последним.
const STEP_LISTS: [(Sections, Tab); 7] = [
    (Sections::VERTICES, Tab::Vertices),
    (Sections::MATERIALS, Tab::Materials),
    (Sections::MORPHS, Tab::Morphs),
    (Sections::BONES, Tab::Bones),
    (Sections::BODIES, Tab::Bodies),
    (Sections::JOINTS, Tab::Joints),
    (Sections::SOFT_BODIES, Tab::SoftBodies),
];

fn step_counts(p: &Pmx) -> [usize; 7] {
    STEP_LISTS.map(|(_, tab)| tab.list().map_or(p.vertices.len(), |list| list.len(p)))
}

impl Shown {
    fn of(doc: &Document, forward: bool) -> Option<Self> {
        let at = if forward { doc.undo_steps() } else { doc.undo_steps().checked_sub(1)? };
        // После правки всей модели старый редактор вкладку не менял.
        let step = doc.steps().nth(at).filter(|step| !step.whole)?;
        let faces = if step.sections.contains(Sections::FACES) { doc.pmx().faces.clone() } else { Vec::new() };
        Some(Self {
            sections: step.sections,
            only: step.touched.only,
            rows: step.rows.map(<[usize]>::to_vec),
            counts: step_counts(doc.pmx()),
            faces,
        })
    }

    /// Какую вкладку открыть в уже изменённой модели и какую строку в ней выбрать.
    fn place(&self, p: &Pmx, forward: bool) -> Option<(Tab, Option<usize>)> {
        let now = step_counts(p);
        let (from, to) = if forward { (self.counts[1], now[1]) } else { (now[1], self.counts[1]) };
        // Удалённые и слитые материалы для него — тоже правка всей модели.
        if to < from && self.sections.contains(Sections::FACES) {
            return None;
        }
        if let Some(at) = (0..STEP_LISTS.len()).rev().find(|n| self.counts[*n] != now[*n]) {
            return Some((STEP_LISTS[at].1, None));
        }
        // Списки прежней длины: главным считается тот же раздел, по которому назван шаг истории.
        let main = [Sections::BONES, Sections::MORPHS, Sections::BODIES, Sections::JOINTS, Sections::MATERIALS, Sections::SOFT_BODIES];
        if let Some(found) = main.into_iter().find(|s| self.sections.contains(*s)) {
            let tab = STEP_LISTS.iter().find(|(s, _)| *s == found).map(|(_, tab)| *tab)?;
            return Some((tab, self.only));
        }
        if self.sections.contains(Sections::FRAMES) {
            return Some((Tab::Frames, self.only));
        }
        if self.sections.contains(Sections::FACES) {
            return Some((Tab::Faces, self.changed_face(&p.faces)));
        }
        if self.sections.contains(Sections::VERTICES) {
            // Правка многих вершин вкладку не меняла.
            return self.only.map(|vertex| (Tab::Vertices, Some(vertex)));
        }
        self.sections.intersects(Sections::INFO.union(Sections::HEADER)).then_some((Tab::Info, None))
    }

    /// Единственная изменённая грань.
    fn changed_face(&self, faces: &[u32]) -> Option<usize> {
        if self.faces.len() != faces.len() {
            return None;
        }
        let mut changed = self.faces.chunks(3).zip(faces.chunks(3)).enumerate().filter(|(_, (a, b))| a != b).map(|(n, _)| n);
        let first = changed.next()?;
        changed.next().is_none().then_some(first)
    }
}

impl App {
    /// Мышь над окном «Трансформации», нарисованным внутри главного: клавиши его.
    fn keys_elsewhere(&self) -> bool {
        self.stage.is_none()
            && (self.has_player_keys()
                || (self.anchors.shown && self.anchors.keys)
                || self.transform.as_ref().and_then(|c| c.stage.as_ref()).is_some_and(|s| s.shown && s.form.keys)
                || self.second.as_ref().and_then(|c| c.second_view.as_ref()).is_some_and(|s| s.shown && s.keys))
    }

    /// Клавиши списка, в который щёлкнули последним: в старом редакторе у каждого они свои.
    fn list_keys(&mut self, ctx: &egui::Context) -> bool {
        use form::Focus;
        let hit = |keys: &str| commands::parse_keys(keys).is_some_and(|(modifiers, key)| pressed(ctx, modifiers, key));
        match self.form.focus {
            Focus::None => false,
            Focus::Rows => {
                let Some((_, act)) = menus::ROW_KEYS.into_iter().find(|(keys, _)| hit(keys)) else { return false };
                self.form.asked = Some(act);
                true
            }
            Focus::Main => {
                let Some(list) = self.tab.list().filter(|_| self.model.is_some()) else { return false };
                let Some((_, wish)) = self.in_list(|a| {
                    let facts = a.model.as_ref().map(|m| menus::Facts::of(m, Some(list))).unwrap_or_default();
                    menus::keys(menus::classic(list, facts)).into_iter().find(|(keys, _)| hit(keys))
                }) else {
                    return false;
                };
                self.in_list(|a| a.grant(vec![wish], ctx));
                true
            }
        }
    }

    pub(super) fn palette_shown(&self) -> bool {
        self.palette.is_shown()
    }

    /// Сочетания клавиш из реестра команд.
    pub(super) fn shortcuts(&mut self, ctx: &egui::Context) {
        use egui::{Key, Modifiers};

        // Пока курсор стоит в текстовом поле, буква F — это текст, а не команда.
        let typing = ctx.text_edit_focused();
        // Escape в поле формы отменяет набранное: фокус egui к этому времени уже снял.
        let editing = self.form_editing();
        let busy = typing || editing || self.palette_shown() || egui::Popup::is_any_open(ctx);
        if !self.legacy() && ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z)) {
            self.redo();
        }
        if self.customize.is_catching() {
            return;
        }
        if !busy && !self.view_focus && self.legacy() && self.list_keys(ctx) {
            return;
        }
        if !busy && self.view_focus && self.legacy() {
            self.numpad_keys(ctx);
        }
        for (command, modifiers, key) in self.keys.active(self.view_focus) {
            // Клавиши без Ctrl — буквы и цифры — в тексте остаются текстом, как и правка самого текста.
            let function = key.name().strip_prefix('F').is_some_and(|n| n.parse::<u8>().is_ok());
            let text = (!modifiers.command && !function) || matches!(key, Key::A | Key::X | Key::Delete | Key::Backspace);
            if (text && busy) || !self.offers(command) || !self.can_run(command) {
                continue;
            }
            // У старого редактора Ctrl+Shift+S — не Ctrl+S: лишний Shift делает сочетание чужим.
            let foreign = modifiers.command && ctx.input(|i| i.modifiers.shift) != modifiers.shift;
            let hit = !(foreign && self.legacy()) && pressed(ctx, modifiers, key);
            if hit && editing {
                self.finish_field_then(command.title, ctx);
            } else if hit {
                (command.run)(self, ctx);
            }
        }
        if busy {
            return;
        }
        // Ctrl+C и Ctrl+V вне текстовых полей копируют и вставляют строки списка. В прежнем виде — если в списке
        // щёлкнули; вставка без Ctrl — ответ на просьбу из меню, её берут всегда.
        let heard = !self.legacy() || self.form.focus == super::form::Focus::Main && !self.view_focus;
        let (copy, pasted, asked) = ctx.input(|i| {
            let pasted = i.events.iter().find_map(|event| match event {
                egui::Event::Paste(text) => Some(text.clone()),
                _ => None,
            });
            (i.events.iter().any(|event| matches!(event, egui::Event::Copy)), pasted, !i.modifiers.command)
        });
        if pasted.is_none() {
            self.place_unanswered(ctx);
        }
        if copy && heard && !(self.legacy() && self.tab == Tab::Faces) {
            self.copy_rows_to_clipboard(ctx);
        }
        if let Some(text) = pasted.filter(|_| heard || asked)
            && !self.model_from(&text)
            && !self.place_from(&text, ctx)
            && !self.material_from(&text)
            && !super::form::takes_row(ctx)
        {
            self.paste_rows(&text);
        }
    }

    /// Строка меню: пункты берутся из реестра команд.
    pub(super) fn menu(&mut self, ui: &mut egui::Ui) {
        egui::MenuBar::new().ui(ui, |ui| {
            for (menu, title) in Menu::ALL {
                if !COMMANDS.iter().any(|c| c.menu == menu && self.offers(c)) {
                    continue;
                }
                ui.menu_button(crate::i18n::tr(title), |ui| self.menu_body(ui, menu));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let keys = self.keys.of("Найти команду…").to_owned();
                let button = egui::Button::new(egui::RichText::new(t!("Найти команду или объект…")).weak()).shortcut_text(keys);
                self.layout_menu(ui);
                if ui.available_width() > 260.0 && ui.add(button.min_size(egui::vec2(250.0, 0.0))).clicked() {
                    self.palette.open();
                }
            });
        });
    }

    /// Содержимое одного меню. Длинное меню прокручивается.
    pub(super) fn menu_body(&mut self, ui: &mut egui::Ui, menu: Menu) {
        let ctx = ui.ctx().clone();
        let own: Vec<&Command> = COMMANDS.iter().filter(|c| c.menu == menu && self.offers(c)).collect();
        let room = (ctx.content_rect().height() - 60.0).max(200.0);
        egui::ScrollArea::vertical().max_height(room).min_scrolled_height(room).show(ui, |ui| {
            ui.set_min_width(230.0);
            if menu == Menu::Plugins {
                self.plugin_menu(ui);
            }
            for command in own {
                if command.line {
                    ui.separator();
                }
                self.menu_item(ui, &ctx, command, command.title);
                if command.title == "Открыть…" {
                    self.recent_menu(ui, &ctx);
                }
            }
            if menu == Menu::Batch {
                ui.separator();
                for (what, title, hint) in Batch::ALL {
                    if ui
                        .add_enabled(self.model.is_some(), egui::Button::new(crate::i18n::tr(title)))
                        .on_hover_text(crate::i18n::tr(hint))
                        .clicked()
                    {
                        ui.close();
                        self.run_batch(what);
                    }
                }
            }
        });
    }

    pub(super) fn menu_item(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, command: &Command, label: &'static str) {
        // У отмены и повтора в меню видно, что именно вернётся.
        let step = match command.title {
            "Отменить" => self.undo_name(),
            "Повторить" => self.redo_name(),
            _ => None,
        };
        let name = crate::i18n::tr(label);
        let title = step.map_or_else(|| name.to_owned(), |step| format!("{name}: {}", crate::i18n::dynamic(step)));
        let mut button = egui::Button::new(title.as_str());
        let keys = self.keys.of(command.title);
        if !keys.is_empty() {
            button = button.shortcut_text(keys);
        }
        if let Some(on) = command.on {
            button = button.selected(on(self));
        }
        let enabled = (command.ready)(self);
        let response = ui.add_enabled(enabled, button).on_hover_text(crate::i18n::tr(command.hint));
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, title.as_str()));
        if response.clicked() {
            ui.close();
            (command.run)(self, ctx);
        }
    }

    pub(super) fn recent_menu(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        if self.settings.recent.is_empty() {
            return;
        }
        let mut open = None;
        ui.menu_button(t!("Недавние"), |ui| {
            for path in &self.settings.recent {
                if ui.button(file_name(path)).on_hover_text(path.display().to_string()).clicked() {
                    open = Some(path.clone());
                }
            }
        });
        if let Some(path) = open {
            ui.close();
            self.request(Pending::Open(path), ctx);
        }
    }

    /// Панель под меню: частые команды и переключатели вида.
    pub(super) fn toolbar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let titles = self.toolbar_titles();
            self.command_buttons(ui, titles.iter().map(String::as_str));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let _ = ui;
            });
        });
    }

    /// Панели вокруг 3D-вида. Сам вид занимает то, что осталось.
    pub(super) fn frame_ui(&mut self, ui: &mut egui::Ui) {
        // От места последнего щелчка зависят клавиши, которые в старом редакторе были у каждого окна свои.
        let pressed = ui.input(|i| i.pointer.any_pressed().then(|| i.pointer.interact_pos()).flatten());
        if let Some(at) = pressed {
            self.view_focus = self.settings.one_window && self.view_area.contains(at);
        }
        let legacy = self.legacy();
        self.fit_window(ui.ctx());
        let show = self.settings.clone();
        egui::Panel::top("меню").show(ui, |ui| {
            if legacy {
                self.legacy_menu(ui);
            } else {
                self.menu(ui);
            }
            if !legacy && show.show_toolbar {
                self.toolbar(ui);
            }
        });
        if !legacy {
            egui::Panel::bottom("состояние").show(ui, |ui| self.status(ui));
        }
        if self.playback.is_some() && (!legacy || show.one_window) {
            egui::Panel::bottom("воспроизведение").show(ui, |ui| self.playback_bar(ui));
        }
        // В новом виде остальное — перетаскиваемые панели.
        if !legacy || (self.bare && show.one_window) {
            return;
        }
        // 3D-вид в своём окне: главное — целиком форма, как у старого редактора.
        if !show.one_window {
            egui::CentralPanel::no_frame().show(ui, |ui| self.legacy_form(ui));
            return;
        }
        if show.show_lists {
            let side = if show.lists_right { egui::Panel::right("форма") } else { egui::Panel::left("форма") };
            let side = side.frame(egui::Frame::NONE).resizable(true).default_size(form::WIDTH).min_size(form::MIN_WIDTH);
            side.show(ui, |ui| self.legacy_form(ui));
        }
        self.legacy_view_panels(ui);
    }

    /// Меню и полосы 3D-окна старого редактора.
    fn legacy_view_panels(&mut self, ui: &mut egui::Ui) {
        if self.playback.is_some() && !self.settings.one_window {
            egui::Panel::bottom("воспроизведение").show(ui, |ui| self.playback_bar(ui));
        }
        let frame = egui::Frame::new().fill(ui.visuals().panel_fill);
        egui::Panel::top("3D сверху").frame(frame).show(ui, |ui| self.legacy_view_top(ui));
        if self.settings.show_view_tools {
            egui::Panel::bottom("3D снизу").frame(frame).show(ui, |ui| self.legacy_view_bottom(ui));
        }
    }

    /// Клавиши и брошенные файлы — у каждого окна свои.
    pub(super) fn take_input(&mut self, ctx: &egui::Context) {
        if self.waits_answer() {
            return;
        }
        let dropped = if self.legacy() {
            // Когда всё в одном окне, файл, брошенный на рабочее окно, достаётся только ему.
            let over = ctx.input(|i| i.pointer.latest_pos()).and_then(|at| ctx.layer_id_at(at));
            if over.is_none_or(|layer| layer.order == egui::Order::Background) {
                let all: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_owned()).collect());
                self.import_files(all, false);
            }
            None
        } else {
            ctx.input(|i| i.raw.dropped_files.first().map(|f| f.path().to_owned()))
        };
        if let Some(path) = dropped {
            // Движение, брошенное в окно, проигрывается на открытой модели; всё остальное открывается как модель.
            if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("vmd")) {
                self.load_motion(path);
            } else if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("vpd")) {
                self.load_pose(path);
            } else if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("fx")) {
                self.add_effect(path, None);
                self.show_effects();
            } else {
                self.request(Pending::Open(path), ctx);
            }
        }
        // Пока тащат панель, Escape отменяет перенос, а не выбор.
        if self.pending.is_none() && !self.dock.is_dragging() && !(self.settings.one_window && self.keys_elsewhere()) {
            self.shortcuts(ctx);
        }
    }

    /// Заголовок 3D-окна прежнего вида: чем в нём заняты и есть ли несохранённое.
    pub fn view_title(&self) -> String {
        let mode = if self.vertex_tools.brush {
            t!("-Рисование веса/UV-")
        } else if self.knife.on {
            t!("-Правка ножом-")
        } else if self.builder.on {
            t!("-Добавление/настройка-")
        } else {
            ""
        };
        let (space, star) = (if mode.is_empty() { "" } else { " " }, if self.is_dirty() { " *" } else { "" });
        format!("{}{space}{mode}{star}", t!("3D Редактор PMX"))
    }

    /// 3D-вид отдельным окном системы, как в старом редакторе. Закрытое окно возвращает вид в главное.
    pub(super) fn view_window(&mut self, ctx: &egui::Context) {
        let legacy = self.legacy();
        let title = if legacy { self.view_title() } else { "3D".to_owned() };
        let size = if legacy { self.bounds[0].sizes[0] } else { egui::vec2(960.0, 720.0) };
        let mut builder = egui::ViewportBuilder::default().with_title(title).with_inner_size(size).with_min_inner_size([480.0, 360.0]);
        // Первый раз окно встаёт справа от главного.
        if let Some(main) = ctx.input(|i| i.viewport().outer_rect).filter(|_| legacy) {
            crate::pane::owned(ctx, None);
            // В первый раз главное окно ещё большое: оно ужмётся только после этого кадра.
            let shrinks = self.shrinks_by(ctx);
            let first = || main.right_top() + egui::vec2(4.0 - shrinks, 0.0);
            builder = builder.with_position(crate::pane::place(ctx, view_window_id(), first));
        }
        let closed = ctx.show_viewport_immediate(view_window_id(), builder, |ui, class| {
            let ctx = ui.ctx().clone();
            crate::pane::settle(&ctx);
            crate::pane::lead(&ctx, self.view_rules());
            self.bounds[0].measure(&ctx);
            if class != egui::ViewportClass::EmbeddedWindow {
                let focused = ctx.input(|i| i.viewport().focused.unwrap_or(false));
                if focused {
                    self.view_focus = true;
                    self.take_input(&ctx);
                    if let Some(model) = &mut self.model {
                        model.reconcile();
                    }
                }
            } else {
                ui.set_min_size(egui::vec2(700.0, 480.0));
            }
            if self.legacy() {
                self.legacy_view_panels(ui);
            }
            egui::CentralPanel::no_frame().show(ui, |ui| self.viewport_ui(ui));
            self.hold_window(&ctx);
            ctx.input(|i| i.viewport().close_requested()) && class != egui::ViewportClass::EmbeddedWindow
        });
        if legacy {
            self.bounds[0].settle(ctx, view_window_id());
        }
        if closed && legacy {
            // Как и в старом редакторе, закрытое 3D-окно только прячется.
            (self.view_shown, self.view_focus) = (false, false);
        } else if closed {
            self.toggle_view_window();
        }
    }

    pub(super) fn toggle_view_window(&mut self) {
        if self.legacy() {
            self.view_shown ^= true;
        } else {
            self.view_apart(!self.is_view_apart());
        }
    }

    /// Показать 3D-окно прежнего вида и перейти в него, а показанное — спрятать.
    pub(super) fn switch_view_window(&mut self, ctx: &egui::Context) {
        if self.legacy() && self.is_view_apart() {
            (self.view_shown, self.view_focus) = (false, false);
            return;
        }
        self.view_shown = true;
        if self.legacy() && !self.settings.one_window {
            ctx.send_viewport_cmd_to(view_window_id(), egui::ViewportCommand::Focus);
        }
    }

    /// Пока программа ждёт ответа, остальные окна не слышат мышь.
    pub(super) fn hold_window(&self, ctx: &egui::Context) {
        hold(ctx, self.waits_answer());
    }

    /// За главным окном едут его дочерние, пока не держат Shift. У 3D-окна свои.
    pub(super) fn follow_windows(&self, ctx: &egui::Context) {
        crate::pane::begin(ctx, self.legacy() && !self.settings.one_window);
        let habits = &self.settings.habits;
        crate::pane::lead(ctx, crate::pane::Rules { follow: habits.follow, inside: habits.inside, cursor: false });
    }

    /// Правила для дочерних окон 3D-окна, этого или добавочного.
    pub(super) fn view_rules(&self) -> crate::pane::Rules {
        let habits = &self.settings.habits;
        crate::pane::Rules { follow: habits.view_follow, inside: habits.view_inside, cursor: habits.view_cursor }
    }

    /// 3D-вид сейчас в своём окне.
    pub(super) fn is_view_apart(&self) -> bool {
        if self.legacy() { self.view_shown && !self.settings.one_window } else { self.settings.layouts.now().is_floating("view") }
    }

    pub(super) fn status(&mut self, ui: &mut egui::Ui) {
        const NOTICE_TIME: Duration = Duration::from_secs(4);
        if self.notice.as_ref().is_some_and(|(_, at)| at.elapsed() > NOTICE_TIME) {
            self.notice = None;
        }
        ui.horizontal(|ui| {
            if let Some(loading) = &self.loading {
                ui.spinner();
                ui.label(t!("Загрузка {}…", file_name(&loading.path)));
            } else if let Some(error) = &self.error {
                if ui.small_button(t!("Скрыть")).clicked() {
                    self.error = None;
                } else {
                    ui.colored_label(ERROR_COLOR, crate::i18n::dynamic(error));
                }
            } else if let Some((notice, at)) = &self.notice {
                ui.label(crate::i18n::dynamic(notice));
                ui.ctx().request_repaint_after(NOTICE_TIME.saturating_sub(at.elapsed()));
            } else if let Some(model) = &self.model {
                if model.fresh && model.doc.path().is_none() {
                    ui.weak(t!("новая модель: при сохранении спросит имя файла"));
                } else if model.source_format != ModelFormat::Pmx && model.doc.path().is_none() {
                    ui.weak(t!("открыта из {}: сохранится новым файлом PMX", model.source_format.name()));
                } else if model.doc.is_dirty() {
                    let color = if ui.visuals().dark_mode { WARNING_COLOR } else { egui::Color32::from_rgb(160, 92, 0) };
                    ui.colored_label(color, t!("есть несохранённые изменения"));
                } else {
                    ui.weak(t!("загружено за {} с", format!("{:.2}", model.load_time.as_secs_f32())));
                }
            } else {
                ui.weak(t!("Модель не открыта"));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if self.legacy() {
                    ui.weak(self.mouse_hint());
                } else {
                    self.model_status(ui);
                }
            });
        });
    }

    /// Что сейчас делает мышь в 3D-виде.
    pub(super) fn mouse_hint(&self) -> &'static str {
        if self.knife.on {
            t!("Нож: проведите линию левой кнопкой · Esc — убрать нож")
        } else if self.view_tab() == Tab::Vertices && self.vertex_tools.brush {
            t!("ЛКМ — кисть весов · ПКМ — вращение · СКМ — сдвиг · колесо — масштаб")
        } else if self.view_tab() == Tab::Faces {
            t!("ЛКМ: щелчок — грань, рамка — вершины · ПКМ — вращение · СКМ — сдвиг · колесо — масштаб")
        } else if self.picks_vertices() {
            t!("ЛКМ — выбор вершин · ПКМ — вращение · СКМ — сдвиг · колесо — масштаб")
        } else if gizmo::has_gizmo(self.view_tab()) {
            t!("Щелчок — выбор, мимо — снять, с Ctrl — ещё один · Ctrl+рамка — выбор рамкой · ПКМ — вращение · СКМ — сдвиг")
        } else {
            t!("ЛКМ или ПКМ — вращение · СКМ или Shift — сдвиг · колесо — масштаб")
        }
    }

    pub(super) fn side_panel(&mut self, ui: &mut egui::Ui) {
        ui.add_space(4.0);
        let Some(model) = &mut self.model else {
            ui.weak(t!("Откройте модель через меню «Файл» или перетащите файл .pmx в окно."));
            return;
        };
        // Кнопки над списком: добавить, скопировать, удалить, переставить.
        let mut action = None;
        if let Some(list) = self.tab.list() {
            let pmx = model.doc.pmx();
            let groups = if list == List::Morphs && self.settings.groups_morphs() { morph_groups(pmx) } else { Vec::new() };
            action = panels::toolbar(ui, list, model.selection.get(list), list.len(pmx), &groups).map(|a| (list, a));
        }
        // Какие строки оставил поиск, знает только сам список: выбрать их все — его дело.
        let select_all = std::mem::take(&mut self.select_all);
        let reveal = std::mem::take(&mut self.reveal);
        let pmx = model.doc.pmx();
        let bone = |i: i32| usize::try_from(i).ok().and_then(|i| pmx.bones.get(i)).map_or("—", |b| b.name.as_str());
        let body = |i: i32| usize::try_from(i).ok().and_then(|i| pmx.rigid_bodies.get(i)).map_or("—", |b| b.name.as_str());
        let material = |i: i32| usize::try_from(i).ok().and_then(|i| pmx.materials.get(i)).map_or("—", |b| b.name.as_str());
        let mut message = None;
        let mut wish = None;
        let view = self.settings.names;
        let parents: Vec<i32> = if self.tab == Tab::Bones { pmx.bones.iter().map(|b| b.parent).collect() } else { Vec::new() };
        let legacy = self.settings.layout == crate::settings::Layout::Legacy;
        let (mut as_tree, mut grouped) = (self.settings.bone_tree, self.settings.morph_groups);
        let groups = if self.tab == Tab::Morphs { morph_groups(pmx) } else { Vec::new() };
        let panel_names = props::panel_names();
        // Списки имён: имя и пояснение справа.
        let names: Vec<(&str, String)> = match self.tab {
            Tab::Textures => {
                let usage = ops::texture_usage(pmx);
                pmx.textures.iter().zip(&usage).map(|(t, n)| (t.as_str(), format!("×{n}"))).collect()
            }
            Tab::Bones => pmx.bones.iter().map(|b| modern::shown_name(view, &b.name, &b.name_en)).collect(),
            Tab::Morphs => {
                let detail = |m: &pmx::Morph| format!("{}, {}", crate::i18n::tr(m.offsets.kind_name()), m.offsets.len());
                pmx.morphs.iter().map(|m| (modern::shown_name(view, &m.name, &m.name_en).0, detail(m))).collect()
            }
            Tab::Frames => {
                let system = |special| if special { t!("системная · ") } else { "" };
                pmx.display_frames.iter().map(|f| (f.name.as_str(), format!("{}{}", system(f.special), f.items.len()))).collect()
            }
            Tab::Bodies => pmx.rigid_bodies.iter().map(|b| (b.name.as_str(), bone(b.bone).to_owned())).collect(),
            Tab::Joints => pmx.joints.iter().map(|j| (j.name.as_str(), format!("{} ↔ {}", body(j.body_a), body(j.body_b)))).collect(),
            Tab::SoftBodies => pmx.soft_bodies.iter().map(|b| (b.name.as_str(), material(b.material).to_owned())).collect(),
            _ => Vec::new(),
        };
        let (clip, mut asked) = (model.material_clip.is_some(), Vec::new());
        let list = self.tab.list();
        let mut menu = |ui: &mut egui::Ui| {
            if let Some(list) = list {
                menus::of_list(ui, list, clip, &mut asked);
            }
        };
        match self.tab {
            Tab::Info => panels::info_tab(ui, model),
            Tab::Materials => panels::materials_tab(ui, model, &mut self.filter, select_all, &mut menu),
            Tab::Check => wish = panels::check_tab(ui, model),
            Tab::Vertices => message = vertices::panel(ui, model, &mut self.vertex_tools),
            Tab::Faces => message = faces::panel(ui, model),
            tab => {
                if let Some(list) = tab.list() {
                    // В старом редакторе кости стояли только по номерам.
                    let order = match tab {
                        Tab::Bones if !legacy => Some(panels::Order::Tree { parents: &parents, on: &mut as_tree }),
                        Tab::Morphs if !legacy => Some(panels::Order::Groups { of: &groups, names: &panel_names, on: &mut grouped }),
                        _ => None,
                    };
                    panels::name_list(ui, &mut self.filter, &names, model.selection.of(list), reveal, select_all, order, &mut menu);
                }
            }
        }
        if (as_tree, grouped) != (self.settings.bone_tree, self.settings.morph_groups) {
            (self.settings.bone_tree, self.settings.morph_groups) = (as_tree, grouped);
            self.store_settings();
        }
        if let Some(message) = message {
            self.say(message);
        }
        if let Some((list, action)) = action {
            self.list_action(list, action);
        }
        let ctx = ui.ctx().clone();
        self.grant(asked, &ctx);
        match wish {
            Some(panels::CheckWish::Fix(code)) => {
                self.edit("Исправить замечание", Sections::ALL, |p| assist::fix(p, code));
                self.say(t!("Исправлено; отменить можно как любую правку"));
            }
            Some(panels::CheckWish::FixAll) => self.fix_everything(),
            Some(panels::CheckWish::Show(section, index)) => self.show_object(section, index),
            None => {}
        }
    }

    /// Перейти к объекту, о котором говорит замечание.
    fn show_object(&mut self, section: pmx::Section, index: usize) {
        use pmx::Section as S;
        let (tab, list) = match section {
            S::Materials => (Tab::Materials, List::Materials),
            S::Bones => (Tab::Bones, List::Bones),
            S::Morphs => (Tab::Morphs, List::Morphs),
            S::DisplayFrames => (Tab::Frames, List::Frames),
            S::RigidBodies => (Tab::Bodies, List::Bodies),
            S::Joints => (Tab::Joints, List::Joints),
            S::SoftBodies => (Tab::SoftBodies, List::SoftBodies),
            S::Textures => (Tab::Textures, List::Textures),
            S::Vertices => {
                self.choose_vertices(|_| vec![index]);
                return;
            }
            S::Faces => {
                self.choose_vertices(|m| mesh::triangle_vertices(m.doc.pmx(), &[index]));
                self.go_to(Tab::Faces);
                return;
            }
            _ => {
                self.tab = Tab::Info;
                return;
            }
        };
        self.select(list, Some(index));
        self.go_to(tab);
    }

    /// Начальная страница: пока модели нет, вместо 3D-вида — недавние файлы.
    pub(super) fn start_page(&mut self, ui: &mut egui::Ui, rect: egui::Rect) {
        let ctx = ui.ctx().clone();
        let place = egui::Rect::from_center_size(
            rect.center(),
            egui::vec2(440.0_f32.min(rect.width() - 20.0), 380.0_f32.min(rect.height() - 20.0)),
        );
        let mut open = None;
        ui.scope_builder(egui::UiBuilder::new().max_rect(place).layout(egui::Layout::top_down(egui::Align::Center)), |ui| {
            egui::Frame::new().fill(ui.visuals().window_fill).corner_radius(8.0).inner_margin(18.0).show(ui, |ui| {
                ui.heading(APP_NAME);
                ui.weak(t!("Перетащите сюда файл модели или откройте его"));
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button(t!("Открыть модель")).clicked() {
                        self.request(Pending::OpenDialog, &ctx);
                    }
                    if ui.button(t!("Новая модель")).clicked() {
                        self.request(Pending::New, &ctx);
                    }
                });
                if let Some(copy) = self.spare_copy_path().filter(|p| p.is_file()) {
                    ui.add_space(8.0);
                    let hint = t!("Новая модель, которую не успели сохранить в прошлый раз");
                    if ui.button(t!("Вернуть несохранённую модель")).on_hover_text(hint).clicked() {
                        self.request(Pending::Open(copy), &ctx);
                    }
                }
                if !self.settings.recent.is_empty() {
                    ui.add_space(8.0);
                    ui.separator();
                    ui.weak(t!("Недавние"));
                    egui::ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
                        for path in &self.settings.recent {
                            let folder = path.parent().map(|p| p.display().to_string()).unwrap_or_default();
                            if ui.add(egui::Button::new(file_name(path)).frame(false)).on_hover_text(folder).clicked() {
                                open = Some(path.clone());
                            }
                        }
                    });
                }
            });
        });
        if let Some(path) = open {
            self.request(Pending::Open(path), &ctx);
        }
    }

    pub(super) fn update_title(&mut self, ctx: &egui::Context) {
        let title = match &self.model {
            // У прежнего вида и заголовок прежний: «программа - файл *».
            Some(model) if self.legacy() => {
                let file = model.file().map(|p| format!(" - {}", file_name(p))).unwrap_or_default();
                format!("{APP_NAME}{file}{}", if model.doc.is_dirty() { " *" } else { "" })
            }
            Some(model) => {
                let name = model.display_name();
                format!("{}{name} — {APP_NAME}", if model.doc.is_dirty() { "● " } else { "" })
            }
            None => APP_NAME.to_owned(),
        };
        if title != self.title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.title = title;
        }
    }

    /// Отменить правку модели, не трогая позу.
    pub(super) fn undo_model(&mut self) {
        let label = self.document().and_then(Document::undo_label).map(str::to_owned);
        self.walk_history(Document::undo);
        self.guest_undone(false);
        if let Some(label) = label {
            self.old_undone();
            self.anchors_undone(&label);
        }
    }

    pub(super) fn redo_model(&mut self) {
        let label = self.document().and_then(Document::redo_label).map(str::to_owned);
        self.walk_history(Document::redo);
        self.guest_undone(true);
        if let Some(label) = label {
            self.anchors_undone(&label);
        }
    }

    /// Отменить правку по просьбе человека. Из главного окна прежнего вида видно, что именно отменено.
    pub(super) fn undo_here(&mut self) {
        self.step_here(false);
    }

    pub(super) fn redo_here(&mut self) {
        self.step_here(true);
    }

    fn step_here(&mut self, forward: bool) {
        let follow = self.legacy() && !self.view_focus;
        let shown = self.model.as_ref().filter(|_| follow).and_then(|m| Shown::of(&m.doc, forward));
        if forward {
            self.redo_model();
        } else {
            self.undo_model();
        }
        if let Some(shown) = shown {
            self.show_step(shown, forward);
        }
    }

    /// Открыть вкладку того, что изменила отмена. Объекты, которые правили поштучно, добавляются к выбранным,
    /// а из рамок остаётся только последняя; после правки всего списка остаётся первая из выбранных строк.
    fn show_step(&mut self, step: Shown, forward: bool) {
        let Some(p) = self.document().map(Document::pmx) else { return };
        let Some((tab, one)) = step.place(p, forward) else { return };
        self.open_tab(tab);
        self.reveal = true;
        // Списки вершин и граней к выбранному не добавляют; если изменённое уже среди выбранных, остаются все.
        match (tab, one) {
            (Tab::Faces, Some(face)) if !self.form.faces.contains(face) => self.form.faces.set(Some(face)),
            (Tab::Vertices, Some(v)) if !self.form.vertices.contains(v) => self.form.vertices.set(Some(v)),
            _ => {}
        }
        let Some(list) = tab.list() else { return };
        let rows = step.rows.unwrap_or_else(|| one.into_iter().collect());
        self.in_list(|a| {
            let mut chosen = a.selected_all(list);
            match (rows.last(), list) {
                (None, _) => chosen.truncate(1),
                (Some(last), List::Frames) => chosen = vec![*last],
                _ => {
                    chosen.retain(|n| !rows.contains(n));
                    chosen.extend(rows);
                }
            }
            a.select_many(list, &chosen);
        });
    }

    /// Выполнить действие кнопки над списком.
    pub(super) fn list_action(&mut self, list: List, action: ListAction) {
        if (list, action) == (List::Materials, ListAction::Remove) && self.legacy() {
            let morphs = self.drop_materials();
            if morphs > 0 {
                self.result(t!("{} удалены из морфа.", morphs));
            }
            return;
        }
        let legacy = self.legacy();
        if legacy && action == ListAction::Add {
            return self.add_at(list, true);
        }
        let Some(model) = &mut self.model else { return };
        let (one, several) = match list {
            List::Textures => (t!("текстуру"), t!("текстуры")),
            List::Materials => (t!("материал"), t!("материалы")),
            List::Bones => (t!("кость"), t!("кости")),
            List::Morphs => (t!("морф"), t!("морфы")),
            List::Frames => (t!("рамку"), t!("рамки")),
            List::Bodies => (t!("тело"), t!("тела")),
            List::Joints => (t!("соединение"), t!("соединения")),
            List::SoftBodies => (t!("мягкое тело"), t!("мягкие тела")),
        };
        let selected = model.selection.get(list).primary();
        let mut chosen = model.selection.get(list).all();
        // Системные рамки PMX Editor при удалении пропускал.
        if legacy && (list, action) == (List::Frames, ListAction::Remove) {
            chosen.retain(|i| !model.doc.pmx().display_frames[*i].special);
        }
        let what = if chosen.len() > 1 { several } else { one };
        let len = list.len(model.doc.pmx());
        let sections = list.sections();
        match action {
            ListAction::Add => {
                // Новый объект встаёт сразу после главного из выбранных, а без выбора — в конец.
                let at = selected.map_or(len, |i| i + 1);
                if let Some(new) = model.doc.edit(&t!("Добавить {}", one), sections, |p| ops::add(p, list, at, selected)) {
                    model.selection.of(list).set(Some(new));
                }
            }
            _ if chosen.is_empty() => {}
            ListAction::Duplicate if legacy && list == List::Morphs => {
                let copies = model.doc.edit(&t!("Копировать {}", what), sections, |p| ops::classic::duplicate_morphs(p, &chosen));
                for &at in &copies {
                    model.morph_weights.insert(at.min(model.morph_weights.len()), 0.0);
                }
                model.selection.morph.set_many(copies, None);
                self.reveal = true;
            }
            ListAction::Duplicate => {
                let copies = model.doc.edit(&t!("Копировать {}", what), sections, |p| ops::duplicate_many(p, list, &chosen));
                if !copies.is_empty() {
                    model.selection.of(list).set_many(copies, None);
                }
            }
            ListAction::Remove => {
                let (map, removal) = model.doc.edit(&t!("Удалить {}", what), sections, |p| {
                    if legacy { ops::classic::remove(p, list, &chosen) } else { ops::remove(p, list, &chosen) }
                });
                if list == List::Materials {
                    map.apply(&mut model.hidden);
                }
                // Ползунки предпросмотра переезжают вместе со своими морфами.
                if list == List::Morphs {
                    map.apply(&mut model.morph_weights);
                }
                // Выбор встаёт на место первого удалённого: удалять подряд можно, не трогая мышь.
                let left = list.len(model.doc.pmx());
                model.selection.of(list).set((left > 0).then(|| chosen[0].min(left - 1)));
                // О побочных последствиях удаления человек должен узнать сразу.
                let mut also = Vec::new();
                if removal.triangles > 0 {
                    also.push(t!("треугольников: {}", removal.triangles));
                }
                if removal.vertices > 0 {
                    also.push(t!("вершин: {}", removal.vertices));
                }
                if removal.joints > 0 {
                    also.push(t!("соединений, оставшихся без тела: {}", removal.joints));
                }
                if !also.is_empty() {
                    self.notice = Some((t!("Заодно удалено {}", also.join(", ")), Instant::now()));
                }
            }
            ListAction::Up | ListAction::Down | ListAction::Top | ListAction::Bottom => {
                let up = action == ListAction::Up;
                let edge = matches!(action, ListAction::Top | ListAction::Bottom);
                // Когда морфы собраны по панелям, соседом считается следующий на той же панели.
                let grouped = list == List::Morphs && self.settings.groups_morphs();
                let groups = grouped.then(|| morph_groups(model.doc.pmx()));
                let Some(map) = model.doc.edit(&t!("Переместить {}", what), sections, |p| match &groups {
                    _ if legacy && list == List::Frames => ops::classic::move_frames(p, &chosen, up || action == ListAction::Top, edge),
                    _ if legacy && list == List::Bones => ops::classic::move_bones(p, &chosen, up || action == ListAction::Top, edge),
                    _ if legacy => ops::move_block(p, list, &chosen, up || action == ListAction::Top, edge),
                    _ if edge => ops::move_to_edge(p, list, &chosen, action == ListAction::Top),
                    Some(groups) => ops::move_grouped(p, list, &chosen, groups, up),
                    None => ops::move_many(p, list, &chosen, up),
                }) else {
                    return;
                };
                if list == List::Materials {
                    map.apply(&mut model.hidden);
                }
                // Ползунки предпросмотра переезжают вместе со своими морфами.
                if list == List::Morphs {
                    map.apply(&mut model.morph_weights);
                }
                model.selection.of(list).remap(&map);
            }
        }
    }

    /// Убрать из модели мусор, удаление которого не меняет её вида и поведения, и показать отчёт.
    pub fn auto_clean(&mut self) {
        let Some(model) = &mut self.model else { return };
        let report = model.doc.edit("Авточистка", Sections::ALL, cleanup::auto);
        self.clean_report = Some((t!("Авточистка").to_owned(), report.lines(), true));
    }

    /// Окно с отчётом об авточистке.
    pub(super) fn clean_window(&mut self, ctx: &egui::Context) {
        let Some((title, lines, cleaning)) = &self.clean_report else { return };
        let cleaning = *cleaning;
        let (mut open, mut close, mut revert) = (true, false, false);
        crate::pane::Window::new(title.as_str())
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_pos(egui::pos2(380.0, 70.0))
            .show(ctx, |ui| {
                if lines.is_empty() {
                    ui.label(t!("Чистить нечего: такого мусора в модели нет."));
                } else {
                    for line in lines {
                        ui.label(crate::i18n::dynamic(line));
                    }
                }
                if cleaning {
                    ui.add_space(4.0);
                    ui.weak(t!(
                        "Убирается только то, что не меняет ни вида модели, ни её поведения в MMD. Пустые рамки-разделители, одноимённые \
                         кости, схожие материалы и грани-двойники не трогаются: для них есть отдельные команды в меню «Пакетно»."
                    ));
                }
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    close = ui.button(t!("Хорошо")).clicked();
                    if cleaning && !lines.is_empty() && ui.button(t!("Отменить чистку")).clicked() {
                        revert = true;
                    }
                });
            });
        if revert {
            self.undo_model();
        }
        if close || revert || !open {
            self.clean_report = None;
        }
    }

    /// Выполнить пакетную правку всей модели и сообщить, что сделано.
    pub fn run_batch(&mut self, what: Batch) {
        let Some(model) = &mut self.model else { return };
        self.notice = Some((batch::run(model, what), Instant::now()));
    }

    /// Открыть окно правки имён.
    pub fn open_names(&mut self) {
        self.names.open = true;
    }

    /// Дополнить словарь имён из файла «японское, английское».
    pub fn load_name_dictionary(&mut self, path: &Path) -> Result<usize, String> {
        self.names.load_dictionary(path)
    }

    /// Команды чистки из меню «Правка».
    pub(super) fn clean_up(&mut self, what: CleanUp) {
        let Some(model) = &mut self.model else { return };
        let message = match what {
            CleanUp::Frames => t!("Рамки: {}", model.doc.edit("Чистка рамок", Sections::FRAMES, frames::clean)),
            CleanUp::EmptyFrames => {
                t!("Удалено пустых рамок: {}", model.doc.edit("Удалить пустые рамки", Sections::FRAMES, frames::remove_empty))
            }
            CleanUp::UnusedTextures => {
                let removed = model.doc.edit("Удалить неиспользуемые текстуры", List::Textures.sections(), ops::remove_unused_textures);
                t!("Удалено неиспользуемых текстур: {}", removed)
            }
            CleanUp::LostTextures => {
                let found = pmx_doc::lost::find(model.doc.pmx(), &model.base_dir());
                if found.is_empty() {
                    t!("Терять нечего: все текстуры на месте или их нет в папке модели").to_owned()
                } else {
                    let count = found.len();
                    model.doc.edit("Найти потерянные текстуры", List::Textures.sections(), |pmx| {
                        found.into_iter().for_each(|(i, path)| pmx.textures[i] = path);
                    });
                    t!("Исправлено путей к текстурам: {}", count)
                }
            }
        };
        self.notice = Some((message, Instant::now()));
    }

    /// Свойства выбранного объекта — без самой панели, в которой они стоят.
    pub(super) fn properties_body(&mut self, ui: &mut egui::Ui) {
        let (title, list) = match self.tab {
            Tab::Materials => (t!("Материал"), List::Materials),
            Tab::Bones => (t!("Кость"), List::Bones),
            Tab::Morphs => (t!("Морф"), List::Morphs),
            Tab::Bodies => (t!("Тело"), List::Bodies),
            Tab::Joints => (t!("Соединение"), List::Joints),
            Tab::Textures => (t!("Текстура"), List::Textures),
            Tab::Frames => (t!("Рамка"), List::Frames),
            Tab::SoftBodies => (t!("Мягкое тело"), List::SoftBodies),
            Tab::Info | Tab::Vertices | Tab::Faces | Tab::Check => return,
        };
        let Some(index) = self.selected(list) else { return };
        let legacy = self.legacy();
        if legacy {
            ui.strong(format!("{title} №{index}"));
        } else {
            self.object_title(ui, title, list, index);
        }
        let Some(model) = &mut self.model else { return };
        let others = model.selection.get(list).others();
        // Объект до правки: по нему видно, какие свойства изменили, чтобы поменять их и у остальных выбранных.
        // У рамок общих свойств нет: имена раздаёт только прежний вид.
        let several = !others.is_empty() && list != List::Frames;
        let before = several.then(|| spread::before(model.doc.pmx(), list, index)).flatten();
        let revision = model.doc.revision();
        let tab = self.tab;
        let vertices = if tab == Tab::SoftBodies { model.selected_vertices() } else { Vec::new() };

        let (mut notice, mut jump) = (None, None);
        let uses = &mut self.uses;
        if before.is_some() {
            ui.weak(t!("Выбрано {}: изменённое свойство меняется у всех выбранных. Имена и состав у каждого свои.", others.len() + 1));
        }
        ui.separator();
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            // У каждого объекта свои идентификаторы полей: иначе положение
            // курсора и выделение в поле «Имя» переезжали бы с одного
            // объекта на другой при смене выбора.
            ui.push_id((title, index), |ui| match tab {
                Tab::Materials => props::material(ui, &mut model.doc, index),
                Tab::Bones => props::bone(ui, &mut model.doc, index),
                Tab::Morphs => notice = morphs::panel(ui, model, index),
                Tab::Bodies => props::body(ui, &mut model.doc, index),
                Tab::Joints => props::joint(ui, &mut model.doc, index),
                Tab::Textures => {
                    props::texture(ui, &mut model.doc, index);
                    self.thumbs.preview(ui, model, index);
                }
                Tab::SoftBodies => notice = props::soft_body(ui, &mut model.doc, index, &vertices, &model.selection.body.all()),
                Tab::Frames => props::frame(ui, &mut model.doc, index),
                Tab::Info | Tab::Vertices | Tab::Faces | Tab::Check => {}
            });
            if !legacy {
                jump = modern::uses_block(ui, uses, model, list, index);
            }
        });
        if let Some(before) = before
            && model.doc.revision() != revision
        {
            model.doc.amend("Изменить выбранные", before.sections(), |p| spread::spread(p, &before, index, &others));
        }
        if let Some(message) = notice {
            self.notice = Some((message, Instant::now()));
        }
        if let Some(jump) = jump {
            self.follow(jump, list, index);
        }
    }
}

/// На какой панели MMD стоит каждый морф.
fn morph_groups(pmx: &Pmx) -> Vec<usize> {
    pmx.morphs.iter().map(|m| props::panel_group(m.panel)).collect()
}

/// Размер 3D-окна прежнего вида, пока его не растянули.
pub(super) const VIEW_SIZE: egui::Vec2 = egui::vec2(800.0, 600.0);

pub(super) fn view_window_id() -> egui::ViewportId {
    egui::ViewportId::from_hash_of("3D-вид")
}
