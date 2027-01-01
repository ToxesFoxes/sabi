//! Настройка интерфейса: сочетания клавиш, кнопки панели, расположение
//! панелей и поведение мыши.

use std::collections::HashMap;

use egui::{Key, Modifiers};

use super::commands::{COMMANDS, Command, parse_keys};
use super::legacy;
use super::*;
use crate::icons::{self, Icon};
use crate::props::{grid, number_row, section};
use crate::settings::{KeySet, Layout, Mouse};

/// Где действует сочетание. В старом редакторе одни и те же клавиши в главном
/// окне и в 3D-окне значили разное; здесь решает, где щёлкнули последний раз.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Scope {
    Any,
    View,
    Lists,
    /// 3D-окно прежнего вида. Новому виду с клавишами старого редактора окон не делить: там действует всюду.
    Window,
}

impl Scope {
    fn meets(self, other: Scope) -> bool {
        self == other || self == Scope::Any || other == Scope::Any
    }
}

/// Действующие сочетания: свои, затем заданные видом, затем обычные.
pub(super) struct KeyMap {
    shown: HashMap<&'static str, String>,
    /// Команды в порядке проверки: сначала сочетания с большим числом клавиш,
    /// иначе Ctrl+S перехватил бы Ctrl+Shift+S.
    order: Vec<(&'static Command, Scope, Modifiers, Key)>,
}

impl KeyMap {
    pub fn new(settings: &Settings) -> Self {
        let set: &[(&str, &str, Scope)] = match (settings.key_set, settings.layout) {
            (KeySet::PmxEditor, _) | (KeySet::ByLayout, Layout::Legacy) => legacy::KEYS,
            (KeySet::Blender, _) => super::modern::BLENDER,
            _ => &[],
        };
        let own = match (settings.key_set, settings.layout) {
            (KeySet::PmxEditor | KeySet::ByLayout, Layout::Legacy) => legacy::OWN_KEYS,
            _ => &[],
        };
        let window = if settings.layout == Layout::Legacy { Scope::View } else { Scope::Any };
        let mut wanted: Vec<(u8, &'static Command, String, Scope)> = COMMANDS
            .iter()
            .map(|c| {
                if let Some(own) = settings.keys.get(c.title) {
                    return (0, c, own.clone(), Scope::Any);
                }
                let old = set.iter().chain(own).find(|(title, ..)| *title == c.title);
                match old {
                    Some((_, keys, Scope::Window)) => (1, c, (*keys).to_owned(), window),
                    Some((_, keys, scope)) => (1, c, (*keys).to_owned(), *scope),
                    None => (2, c, c.keys.to_owned(), Scope::Any),
                }
            })
            .collect();
        wanted.sort_by_key(|(rank, ..)| *rank);
        let mut map = Self { shown: HashMap::new(), order: Vec::new() };
        for (_, command, keys, scope) in wanted {
            let Some((modifiers, key)) = parse_keys(&keys) else { continue };
            // Занятые клавиши остаются за тем, у кого право сильнее.
            if map.order.iter().any(|(_, s, m, k)| (*m, *k) == (modifiers, key) && s.meets(scope)) {
                continue;
            }
            map.order.push((command, scope, modifiers, key));
            map.shown.insert(command.title, keys);
        }
        map.order.sort_by_key(|(_, _, m, _)| std::cmp::Reverse(u8::from(m.shift) + u8::from(m.alt) + u8::from(m.command)));
        map
    }

    /// Клавиши команды; пусто — их нет.
    pub fn of(&self, title: &str) -> &str {
        self.shown.get(title).map_or("", String::as_str)
    }

    /// Команды, чьи клавиши действуют здесь; `view` — последний щелчок был в 3D-виде.
    pub fn active(&self, view: bool) -> Vec<(&'static Command, Modifiers, Key)> {
        let here = if view { Scope::View } else { Scope::Lists };
        self.order.iter().filter(|(_, scope, ..)| scope.meets(here)).map(|(c, _, m, k)| (*c, *m, *k)).collect()
    }

    /// Команды, занявшие эти клавиши, кроме самой `title`.
    fn owners(&self, keys: &str, title: &str) -> Vec<&'static str> {
        let Some(wanted) = parse_keys(keys) else { return Vec::new() };
        self.order.iter().filter(|(c, _, m, k)| (*m, *k) == wanted && c.title != title).map(|(c, ..)| c.title).collect()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Page {
    #[default]
    Panels,
    Buttons,
    Keys,
    Mouse,
}

#[derive(Default)]
pub(super) struct Customize {
    pub open: bool,
    page: Page,
    filter: String,
    /// Команда, для которой ждут нажатия клавиш.
    catching: Option<&'static str>,
    note: String,
}

impl Customize {
    /// Пока ждут клавиши для команды, сами команды по клавишам не выполняются.
    pub fn is_catching(&self) -> bool {
        self.open && self.catching.is_some()
    }
}

/// Кнопки панели нового вида, пока человек не собрал свои.
pub(super) const TOOLBAR: &[&str] = &[
    "Создать",
    "Открыть…",
    "Сохранить",
    "Отменить",
    "Повторить",
    "История изменений…",
    "",
    "Нож",
    "Создать фигуру…",
    "Объёмный текст…",
    "Построение щелчками…",
    "Развёртка UV…",
    "Просмотр текстуры…",
    "",
    "Параметры объекта…",
    "Наборы выбора…",
    "Зеркальная пара",
    "Удалить выбранное",
    "",
    "Режим позы",
    "Авточистка",
    "Проверка модели",
    "",
    "Четыре вида",
    "Без перспективы",
    "Показать модель целиком",
    "Параметры отображения…",
];

/// Клавиши, нажатые в этом кадре, в записи «Ctrl+Shift+S».
fn pressed_keys(input: &egui::InputState) -> Option<(Modifiers, Key, String)> {
    let found = input.events.iter().find_map(|event| match event {
        egui::Event::Key { key, pressed: true, modifiers, .. } => Some((*modifiers, *key)),
        // Эти три сочетания система отдаёт готовыми событиями.
        egui::Event::Cut => Some((Modifiers::COMMAND, Key::X)),
        egui::Event::Copy => Some((Modifiers::COMMAND, Key::C)),
        egui::Event::Paste(_) => Some((Modifiers::COMMAND, Key::V)),
        _ => None,
    });
    let (modifiers, key) = found?;
    let mut text = String::new();
    for (on, name) in [(modifiers.command || modifiers.ctrl, "Ctrl+"), (modifiers.shift, "Shift+"), (modifiers.alt, "Alt+")] {
        if on {
            text += name;
        }
    }
    Some((modifiers, key, text + key.name()))
}

impl App {
    /// Кнопка команды: значок, а без него — название.
    pub(super) fn command_button(&mut self, ui: &mut egui::Ui, title: &str) {
        let Some(command) = COMMANDS.iter().find(|c| c.title == title && self.offers(c)) else { return };
        let name = crate::i18n::tr(command.title);
        let (on, enabled) = (command.on.is_some_and(|on| on(self)), (command.ready)(self));
        let icon = icons::of(title);
        let button = egui::Button::new(if icon.is_some() { "" } else { name }).selected(on).min_size(egui::vec2(28.0, 24.0));
        let response = ui.add_enabled(enabled, button);
        if let Some(icon) = icon {
            icons::on_button(ui, &response, icon, enabled);
        }
        // Подпись нужна программам чтения с экрана: на кнопке только значок.
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, t!("Кнопка: {}", name)));
        let keys = self.keys.of(title);
        let keys = if keys.is_empty() { String::new() } else { format!("   {keys}") };
        let hint = format!("{name}{keys}\n{}", crate::i18n::tr(command.hint));
        if response.on_hover_text(hint.as_str()).on_disabled_hover_text(hint.as_str()).clicked() {
            (command.run)(self, &ui.ctx().clone());
        }
    }

    pub(super) fn command_buttons<'a>(&mut self, ui: &mut egui::Ui, titles: impl IntoIterator<Item = &'a str>) {
        for title in titles {
            if title.is_empty() {
                ui.separator();
            } else {
                self.command_button(ui, title);
            }
        }
    }

    /// Назначить команде клавиши. Пустая строка снимает их; у прежнего владельца они отбираются.
    pub fn set_keys(&mut self, title: &str, keys: &str, ctx: &egui::Context) {
        let mut next = self.settings.clone();
        for owner in self.keys.owners(keys, title) {
            next.keys.insert(owner.to_owned(), String::new());
        }
        next.keys.insert(title.to_owned(), keys.to_owned());
        self.change_settings(next, ctx);
    }

    /// Клавиши, которыми сейчас вызывается команда.
    pub fn keys_of(&self, title: &str) -> &str {
        self.keys.of(title)
    }

    pub(super) fn customize_ui(&mut self, ctx: &egui::Context) {
        if !self.customize.open {
            self.customize.catching = None;
            return;
        }
        let mut open = true;
        crate::pane::Window::new(t!("Настройка интерфейса"))
            .open(&mut open)
            .default_pos(egui::pos2(430.0, 100.0))
            .default_size(egui::vec2(560.0, 480.0))
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    for (page, title) in [
                        (Page::Panels, t!("Вид и панели")),
                        (Page::Buttons, t!("Кнопки")),
                        (Page::Keys, t!("Клавиши")),
                        (Page::Mouse, t!("Мышь")),
                    ] {
                        if ui.selectable_label(self.customize.page == page, title).clicked() {
                            self.customize.page = page;
                            self.customize.filter.clear();
                            self.customize.catching = None;
                        }
                    }
                });
                ui.separator();
                match self.customize.page {
                    Page::Panels => self.panels_page(ui),
                    Page::Buttons => self.buttons_page(ui),
                    Page::Keys => self.keys_page(ui),
                    Page::Mouse => self.mouse_page(ui),
                }
            });
        self.customize.open = open;
    }

    fn panels_page(&mut self, ui: &mut egui::Ui) {
        let mut next = self.settings.clone();
        ui.radio_value(&mut next.layout, Layout::New, t!("Новый вид"))
            .on_hover_text(t!("Разделы полосой сбоку, одна строка меню; 3D-вид показывает то, чем занята вкладка"));
        ui.radio_value(&mut next.layout, Layout::Legacy, t!("Как в старом PMX Editor"))
            .on_hover_text(t!("Вкладки сверху, меню главного окна и 3D-окна, кнопки «В П К С З», прежние клавиши"));
        section(ui, t!("Цвет и имена"));
        ui.horizontal(|ui| {
            ui.label(t!("Главный цвет"));
            for (n, [r, g, b]) in crate::theme::ACCENTS.into_iter().enumerate() {
                let (rect, response) = ui.allocate_exact_size(egui::vec2(22.0, 22.0), egui::Sense::click());
                let on = next.accent == [r, g, b];
                response.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, t!("Цвет {}", n + 1)));
                ui.painter().circle_filled(rect.center(), 8.0, Color32::from_rgb(r, g, b));
                if on {
                    ui.painter().circle_stroke(rect.center(), 10.5, egui::Stroke::new(1.5, ui.visuals().text_color()));
                }
                if response.clicked() {
                    next.accent = [r, g, b];
                }
            }
            ui.color_edit_button_srgb(&mut next.accent).on_hover_text(t!("Свой цвет"));
        });
        super::modern::name_views(ui, &mut next);
        section(ui, t!("Панели"));
        if next.layout == Layout::Legacy {
            ui.checkbox(&mut next.show_view_tools, t!("Полоса инструментов 3D-вида"));
        } else {
            ui.checkbox(&mut next.show_toolbar, t!("Панель кнопок"));
            ui.checkbox(&mut next.show_view_tools, t!("Полоса инструментов 3D-вида"));
            ui.checkbox(&mut next.layouts.locked, t!("Закрепить панели"));
            ui.weak(t!("Панели перетаскивают за вкладки, а открывают и сохраняют в меню «Макет» справа вверху."));
        }
        if next != self.settings {
            self.change_settings(next, &ui.ctx().clone());
        }
    }

    /// Кнопки панели: свои или обычные для этого вида.
    pub(super) fn toolbar_titles(&self) -> Vec<String> {
        let usual = if self.legacy() { legacy::TOOLBAR } else { TOOLBAR };
        self.settings.toolbar.clone().unwrap_or_else(|| usual.iter().map(|t| (*t).to_owned()).collect())
    }

    fn buttons_page(&mut self, ui: &mut egui::Ui) {
        let mut titles = self.toolbar_titles();
        let before = titles.clone();
        ui.columns(2, |columns| {
            let ui = &mut columns[0];
            ui.strong(t!("На панели"));
            egui::ScrollArea::vertical().id_salt("на панели").max_height(340.0).show(ui, |ui| {
                let mut act = None;
                for (i, title) in titles.iter().enumerate() {
                    ui.horizontal(|ui| {
                        for (icon, hint, what) in [(Icon::Up, t!("Выше"), 0), (Icon::Down, t!("Ниже"), 1), (Icon::Delete, t!("Убрать"), 2)]
                        {
                            if icons::small_button(ui, true, icon, hint).clicked() {
                                act = Some((i, what));
                            }
                        }
                        ui.label(if title.is_empty() { "———".to_owned() } else { crate::i18n::dynamic(title) });
                    });
                }
                match act {
                    Some((i, 0)) if i > 0 => titles.swap(i, i - 1),
                    Some((i, 1)) if i + 1 < titles.len() => titles.swap(i, i + 1),
                    Some((i, 2)) => drop(titles.remove(i)),
                    _ => {}
                }
            });
            if ui.button(t!("Добавить черту")).clicked() {
                titles.push(String::new());
            }
            let ui = &mut columns[1];
            ui.strong(t!("Все команды"));
            ui.add(egui::TextEdit::singleline(&mut self.customize.filter).hint_text(t!("Поиск")).desired_width(f32::INFINITY));
            let needle = self.customize.filter.to_lowercase();
            egui::ScrollArea::vertical().id_salt("все команды").max_height(330.0).show(ui, |ui| {
                for command in COMMANDS {
                    let name = crate::i18n::tr(command.title);
                    if !name.to_lowercase().contains(&needle) || titles.iter().any(|t| t == command.title) {
                        continue;
                    }
                    ui.horizontal(|ui| {
                        if icons::small_button(ui, true, Icon::Add, t!("Добавить на панель")).clicked() {
                            titles.push(command.title.to_owned());
                        }
                        ui.label(name).on_hover_text(crate::i18n::tr(command.hint));
                    });
                }
            });
        });
        let mut next = self.settings.clone();
        if titles != before {
            next.toolbar = Some(titles);
        }
        if ui.add_enabled(next.toolbar.is_some(), egui::Button::new(t!("Вернуть обычные кнопки"))).clicked() {
            next.toolbar = None;
        }
        if next != self.settings {
            self.change_settings(next, &ui.ctx().clone());
        }
    }

    fn keys_page(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        if let Some(title) = self.customize.catching
            && let Some((modifiers, key, text)) = ctx.input(pressed_keys)
        {
            // Нажатие забрано: ни поиск, ни окна на него не ответят.
            ctx.input_mut(|i| i.events.clear());
            self.customize.catching = None;
            if (modifiers.command && matches!(key, Key::C | Key::V)) || matches!(key, Key::Enter | Key::Tab) {
                self.customize.note = t!("{} занято системой", text);
            } else if key != Key::Escape {
                let owners = self.keys.owners(&text, title);
                self.customize.note = match owners.first() {
                    Some(owner) => t!("{}: клавиши забраны у команды «{}»", text, crate::i18n::tr(owner)),
                    None => String::new(),
                };
                self.set_keys(title, &text, &ctx);
            }
        }
        let mut next = self.settings.clone();
        super::modern::key_sets(ui, &mut next);
        ui.weak(t!("Нажмите на клавиши команды, затем — новое сочетание. Esc — передумать."));
        ui.add(egui::TextEdit::singleline(&mut self.customize.filter).hint_text(t!("Поиск")).desired_width(f32::INFINITY));
        if !self.customize.note.is_empty() {
            ui.colored_label(WARNING_COLOR, &self.customize.note);
        }
        let needle = self.customize.filter.to_lowercase();
        let (mut catch, mut set, mut usual) = (None, None, None);
        egui::ScrollArea::vertical().max_height(330.0).auto_shrink(false).show(ui, |ui| {
            egui::Grid::new("клавиши команд").num_columns(3).striped(true).show(ui, |ui| {
                for command in COMMANDS {
                    let name = crate::i18n::tr(command.title);
                    let keys = self.keys.of(command.title);
                    if !name.to_lowercase().contains(&needle) && !keys.to_lowercase().contains(&needle) {
                        continue;
                    }
                    ui.label(name).on_hover_text(crate::i18n::tr(command.hint));
                    let waiting = self.customize.catching == Some(command.title);
                    let text = if waiting {
                        t!("нажмите…")
                    } else if keys.is_empty() {
                        "—"
                    } else {
                        keys
                    };
                    let button = egui::Button::new(text).selected(waiting).min_size(egui::vec2(130.0, 0.0));
                    let response = ui.add(button);
                    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, t!("Клавиши: {}", name)));
                    if response.clicked() {
                        catch = Some(command.title);
                    }
                    ui.horizontal(|ui| {
                        if icons::small_button(ui, !keys.is_empty(), Icon::Delete, t!("Без клавиш")).clicked() {
                            set = Some(command.title);
                        }
                        let own = self.settings.keys.contains_key(command.title);
                        if icons::small_button(ui, own, Icon::Undo, t!("Вернуть обычные")).clicked() {
                            usual = Some(command.title);
                        }
                    });
                    ui.end_row();
                }
            });
        });
        if catch.is_some() {
            self.customize.catching = catch;
            self.customize.note.clear();
        }
        if let Some(title) = set {
            self.set_keys(title, "", &ctx);
            next.keys = self.settings.keys.clone();
        }
        if let Some(title) = usual {
            next.keys.remove(title);
        }
        if ui.add_enabled(!next.keys.is_empty(), egui::Button::new(t!("Вернуть все обычные клавиши"))).clicked() {
            next.keys.clear();
        }
        if next != self.settings {
            self.change_settings(next, &ctx);
        }
    }

    fn mouse_page(&mut self, ui: &mut egui::Ui) {
        let mut next = self.settings.clone();
        let m = &mut next.mouse;
        ui.checkbox(&mut m.swap, t!("Вращать средней кнопкой, сдвигать правой"));
        ui.checkbox(&mut m.left_selects, t!("Левая кнопка везде выбирает, а не вращает"))
            .on_hover_text(t!("Кости, тела и соединения выбираются рамкой без Ctrl. В виде PMX Editor так всегда."));
        ui.checkbox(&mut m.invert_zoom, t!("Колесо наоборот"));
        grid(ui, "мышь", |ui| {
            for (title, value) in [
                (t!("Скорость вращения"), &mut m.rotate_speed),
                (t!("Скорость сдвига"), &mut m.pan_speed),
                (t!("Скорость колеса"), &mut m.zoom_speed),
            ] {
                if let Some(v) = number_row(ui, title, *value, 0.01, 0.1..=5.0) {
                    *value = v;
                }
            }
            if let Some(v) = number_row(ui, t!("Щелчок берёт не дальше, точек"), m.reach, 0.1, 2.0..=60.0) {
                m.reach = v;
            }
        });
        if ui.button(t!("Вернуть обычные")).clicked() {
            *m = Mouse::default();
        }
        if next != self.settings {
            self.change_settings(next, &ui.ctx().clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn own_keys_win_and_old_ones_depend_on_the_place() {
        let mut settings = Settings::default();
        assert_eq!(KeyMap::new(&settings).of("Нож"), "K");
        settings.keys.insert("Нож".to_owned(), "Ctrl+S".to_owned());
        let map = KeyMap::new(&settings);
        assert_eq!((map.of("Нож"), map.of("Сохранить")), ("Ctrl+S", ""), "своё сочетание забирает клавиши");

        settings.keys.clear();
        settings.layout = Layout::Legacy;
        let map = KeyMap::new(&settings);
        let run = |view| {
            let wanted = parse_keys("Ctrl+N").unwrap();
            map.active(view).into_iter().filter(|(_, m, k)| (*m, *k) == wanted).map(|(c, ..)| c.title).collect::<Vec<_>>()
        };
        assert_eq!((run(false), run(true)), (vec!["Создать"], vec!["Оставить ближние к камере"]));
        // Буквы, цифры и F1–F12 в главном окне старого редактора ничего не делали.
        for keys in ["V", "1", "F1", "F9", "Shift+Delete", "Ctrl+1", "Ctrl+K"] {
            let wanted = parse_keys(keys).unwrap();
            let found = |map: &KeyMap, view| map.active(view).iter().any(|(_, m, k)| (*m, *k) == wanted);
            let modern = KeyMap::new(&Settings { layout: Layout::New, key_set: KeySet::PmxEditor, ..settings.clone() });
            assert_eq!([found(&map, false), found(&map, true), found(&modern, false)], [false, true, true], "{keys}");
        }
        // Клавиши, которых у старого редактора не было, новому виду остаются.
        let modern = Settings { layout: Layout::New, key_set: KeySet::PmxEditor, ..settings.clone() };
        assert_eq!(KeyMap::new(&modern).of("Снять выбор"), "Escape");
        let old = Settings { layout: Layout::Legacy, ..settings };
        assert_eq!((KeyMap::new(&old).of("Снять выбор"), KeyMap::new(&old).of("Сохранить")), ("", "Ctrl+S"));
    }

    #[test]
    fn every_button_and_old_menu_row_is_a_command() {
        let known = |title: &str| title.is_empty() || COMMANDS.iter().any(|c| c.title == title);
        for title in TOOLBAR
            .iter()
            .chain(legacy::TOOLBAR)
            .chain(legacy::KEYS.iter().chain(legacy::OWN_KEYS).chain(super::super::modern::BLENDER).map(|(title, ..)| title))
        {
            assert!(known(title), "нет команды «{title}»");
        }
        for (title, keys, _) in legacy::KEYS.iter().chain(super::super::modern::BLENDER) {
            assert!(keys.is_empty() || parse_keys(keys).is_some(), "{title}: непонятно «{keys}»");
        }
        legacy::for_each_command(&mut |label, title| assert!(known(title), "«{label}»: нет команды «{title}»"));
    }
}
