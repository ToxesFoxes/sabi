//! Основа рабочих окон прежнего вида: окно постоянного размера, поля в котором
//! стоят по координатам PMX Editor.

use super::*;
use crate::app::legacy::{SUBMENU, menu_row, split, titled};

/// Что сделали с ручкой, которую тянут.
pub(super) enum Pull {
    /// Весь путь мыши в точках экрана; с Shift он в десять раз длиннее, с Ctrl — короче.
    Held(egui::Vec2),
    Released,
}

/// Цвета ручки: буквы и фон, пока её держат.
#[derive(Clone, Copy)]
pub(super) struct Ink {
    pub text: Color32,
    pub held: Color32,
    /// Жирная буква, белая на своём цвете.
    pub bold: bool,
}

/// Путь мыши, которая держит ручку: указатель спрятан и возвращается на место.
#[derive(Clone, Copy, Default)]
struct Path {
    last: egui::Pos2,
    warp: Option<egui::Pos2>,
    sum: egui::Vec2,
}

/// Место зависит от названия: окна, открытые вместе, не ложатся точно друг на друга.
fn first_place(title: &str) -> egui::Pos2 {
    let shift = (title.chars().map(|c| c as u32).sum::<u32>() % 7) as f32;
    pos2(420.0 + shift * 55.0, 110.0 + shift * 32.0)
}

/// Окно с названием `title`; `draw` получает поле ввода с началом в углу окна.
pub(super) fn tool(ctx: &egui::Context, title: &str, size: egui::Vec2, open: &mut bool, draw: impl FnOnce(&mut Form<'_>)) {
    tool_at(ctx, title, size, open, false, draw);
}

/// То же; с `at_pointer` окно в этом кадре встаёт к указателю мыши.
pub(super) fn tool_at(
    ctx: &egui::Context,
    title: &str,
    size: egui::Vec2,
    open: &mut bool,
    at_pointer: bool,
    draw: impl FnOnce(&mut Form<'_>),
) {
    let frame = plain_frame(ctx);
    crate::pane::Window::new(title)
        .open(open)
        .fixed_size(size)
        .collapsible(false)
        .default_pos(first_place(title))
        .at_pointer(at_pointer)
        .frame(frame)
        .show(ctx, |ui| {
            let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
            sized(ui, rect.min, size, size, draw);
        });
}

/// Окно посередине другого, без возможности закрыть его.
pub(super) fn over(ctx: &egui::Context, owner: egui::ViewportId, title: &str, size: egui::Vec2, draw: impl FnOnce(&mut Form<'_>)) {
    let place = ctx.content_rect().center() - size * 0.5;
    let window = crate::pane::Window::new(title).over(owner).fixed_size(size).default_pos(place).frame(plain_frame(ctx));
    window.show(ctx, |ui| {
        let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
        sized(ui, rect.min, size, size, draw);
    });
}

/// Окно, которое тянется: `draw` получает ещё и нынешний размер, не меньше `size`.
pub(super) fn stretch(ctx: &egui::Context, title: &str, size: egui::Vec2, open: &mut bool, draw: impl FnOnce(&mut Form<'_>, egui::Vec2)) {
    stretch_as(ctx, title, title, (size, size), None, open, draw);
}

/// То же с постоянным именем `name`, когда название окна меняется. Окно открывается
/// размером `first`, не бывает меньше `least`, а с `wanted` сразу принимает этот размер.
pub(super) fn stretch_as(
    ctx: &egui::Context,
    name: &str,
    title: &str,
    (first, least): (egui::Vec2, egui::Vec2),
    wanted: Option<egui::Vec2>,
    open: &mut bool,
    draw: impl FnOnce(&mut Form<'_>, egui::Vec2),
) {
    let id = sabi_ui::classic::own(ctx, name);
    let window = crate::pane::Window::new(title).id(id).frame(plain_frame(ctx)).open(open).collapsible(false);
    window.resizable(true).default_size(first).least(least).wanted(wanted).show(ctx, |ui| {
        let now = ui.available_rect_before_wrap().size().max(least);
        let (rect, _) = ui.allocate_exact_size(now, egui::Sense::hover());
        sized(ui, rect.min, least, now, |f| draw(f, now));
    });
}

/// Окно, которое тянется только в ширину, и не дальше `most`.
pub(super) fn widen(
    ctx: &egui::Context,
    title: &str,
    size: egui::Vec2,
    most: Option<f32>,
    open: &mut bool,
    draw: impl FnOnce(&mut Form<'_>, f32),
) {
    let window = crate::pane::Window::new(title).frame(plain_frame(ctx)).open(open).collapsible(false).default_pos(first_place(title));
    window.resizable(true).default_size(size).least(size).low().most(most).show(ctx, |ui| {
        let now = vec2(ui.available_rect_before_wrap().width().max(size.x).min(most.unwrap_or(f32::INFINITY)), size.y);
        let (rect, _) = ui.allocate_exact_size(now, egui::Sense::hover());
        sized(ui, rect.min, size, now, |f| draw(f, now.x));
    });
}

/// Окошко «Состояние» с одной строкой, пока идёт долгая работа.
pub(in crate::app) fn status(ctx: &egui::Context, text: &str, width: f32) {
    let mut open = true;
    tool(ctx, t!("Состояние"), vec2(width, 56.0), &mut open, |f| {
        f.label(59.0, 28.0, width - 60.0, text);
        let line = f.c.ui.interact(f.at(59.0, 28.0, width - 60.0, 13.0), f.c.ui.scope_id().with("строка"), egui::Sense::hover());
        line.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, text));
    });
}

/// Рамка окна без отступов: поля стоят от самого края.
pub(super) fn plain_frame(ctx: &egui::Context) -> egui::Frame {
    let style = ctx.style_of(ctx.theme());
    egui::Frame::window(&style).inner_margin(0.0).fill(style.visuals.panel_fill)
}

/// Поля по координатам с началом в точке `origin`.
pub(super) fn fields(ui: &mut Ui, origin: egui::Pos2, draw: impl FnOnce(&mut Form<'_>)) {
    sized(ui, origin, egui::Vec2::ZERO, egui::Vec2::ZERO, draw);
}

/// То же для окна, у которого в PMX Editor размер `size`, а сейчас `now`: по нему узнаётся порядок Tab.
fn sized(ui: &mut Ui, origin: egui::Pos2, size: egui::Vec2, now: egui::Vec2, draw: impl FnOnce(&mut Form<'_>)) {
    let id = ui.scope_id().with("обход окна");
    let step = order::take_tool(ui, id);
    let mut classic = Classic::new(ui, origin, Color32::BLACK, label_font, ());
    classic.boxed = true;
    let mut form = Form {
        c: classic,
        dx: 0.0,
        dy: 0.0,
        low: 0.0,
        on: true,
        jump: None,
        idle: false,
        blank: false,
        tag: None,
        sheet: None,
        entered: false,
        from_menu: false,
        settled: false,
        shared: true,
    };
    draw(&mut form);
    let stops = std::mem::take(&mut form.c.stops);
    order::walk_tool(ui, id, step, stops, origin, (size, now - size));
}

/// Пункт, за которым открывается вложенное меню.
pub(super) fn sub(ui: &mut Ui, label: &'static str, draw: impl FnOnce(&mut Ui)) {
    let row = menu_row(ui, label, SUBMENU, None, true);
    egui::containers::menu::SubMenu::new().show(ui, &row, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        draw(ui);
    });
}

/// Меню окна: «Правка|E» — подпись с подчёркнутой буквой, которая открывает его с Alt.
pub(super) fn drop_menu(ui: &mut Ui, label: &'static str, draw: impl FnOnce(&mut Ui)) {
    hinted_menu(ui, label, "", draw);
}

/// То же с подсказкой, если она не пустая.
pub(super) fn hinted_menu(ui: &mut Ui, label: &'static str, hint: &str, draw: impl FnOnce(&mut Ui)) {
    let (name, key) = split(label);
    let shown = ui.menu_button(titled(name, key, Color32::BLACK), |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        draw(ui);
    });
    shown.response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    let own = ui.ctx().viewport_id() != egui::ViewportId::ROOT;
    if own && key.is_some_and(|k| ui.input_mut(|i| i.consume_key(egui::Modifiers::ALT, k))) {
        egui::Popup::toggle_id(ui.ctx(), egui::Popup::default_response_id(&shown.response));
    }
    if !hint.is_empty() {
        shown.response.on_hover_text(hint);
    }
}

/// Строка меню: название, клавиши, галочка, доступность и что она делает.
pub(super) enum Item<W> {
    Line,
    Row(&'static str, &'static str, Option<bool>, bool, W),
}

pub(super) fn rows<W: Copy>(ui: &mut Ui, items: &[Item<W>], wish: &mut Option<W>) {
    ui.spacing_mut().item_spacing.y = 0.0;
    for item in items {
        match item {
            Item::Line => drop(ui.separator()),
            Item::Row(label, keys, on, live, what) => {
                if menu_row(ui, label, keys, *on, *live).clicked() {
                    *wish = Some(*what);
                    ui.close();
                }
            }
        }
    }
}

/// Меню окна из одних строк.
pub(super) fn drop_rows<W: Copy>(ui: &mut Ui, label: &'static str, items: &[Item<W>], wish: &mut Option<W>) {
    drop_menu(ui, label, |ui| rows(ui, items, wish));
}

/// «Ctrl+Up» — клавиша вместе с тем, что при ней держат.
fn chord(keys: &str) -> Option<(egui::Modifiers, egui::Key)> {
    let mut held = egui::Modifiers::NONE;
    let (rest, key) = keys.rsplit_once('+').unwrap_or(("", keys));
    for part in rest.split('+').filter(|p| !p.is_empty()) {
        held |= match part {
            "Ctrl" => egui::Modifiers::COMMAND,
            "Shift" => egui::Modifiers::SHIFT,
            _ => egui::Modifiers::ALT,
        };
    }
    let key = if key == "Del" { egui::Key::Delete } else { egui::Key::from_name(key)? };
    Some((held, key))
}

impl Form<'_> {
    /// Клавиши строк меню. Работают в отдельном окне; внутри главного свои клавиши у него самого.
    pub(super) fn hot<W: Copy>(&mut self, items: &[Item<W>], wish: &mut Option<W>) {
        if self.c.ui.ctx().viewport_id() == egui::ViewportId::ROOT {
            return;
        }
        let typing = self.c.ui.memory(|m| m.focused().is_some());
        for item in items {
            let Item::Row(_, keys, _, live, what) = item else { continue };
            let Some((held, key)) = chord(keys) else { continue };
            // Пока печатают, буквы и правка текста принадлежат полю.
            let text = matches!(key, egui::Key::A | egui::Key::C | egui::Key::V | egui::Key::X | egui::Key::Delete);
            if typing && (held.is_none() || text) {
                continue;
            }
            // Копирование и вырезание приходят от системы не клавишей, а отдельным событием.
            let event = match (held == egui::Modifiers::COMMAND, key) {
                (true, egui::Key::C) => Some(egui::Event::Copy),
                (true, egui::Key::X) => Some(egui::Event::Cut),
                _ => None,
            };
            let hit = self.c.ui.input_mut(|i| {
                let count = i.events.len();
                if let Some(event) = &event {
                    i.events.retain(|e| e != event);
                }
                i.events.len() < count || i.consume_key(held, key)
            });
            if hit && *live {
                *wish = Some(*what);
            }
        }
    }

    /// Нажато ли сочетание с Ctrl в отдельном окне; внутри главного его слышит оно само.
    pub(super) fn own_key(&mut self, key: egui::Key) -> bool {
        self.c.ui.ctx().viewport_id() != egui::ViewportId::ROOT && self.c.ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, key))
    }

    /// Нажато ли Ctrl+V: от системы оно приходит вставкой, а при пустом буфере — просто клавишей.
    pub(super) fn pasted(&mut self) -> bool {
        let own = self.c.ui.ctx().viewport_id() != egui::ViewportId::ROOT;
        self.own_key(egui::Key::V) || own && self.c.ui.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Paste(_))))
    }

    /// Ctrl+Z и Ctrl+Y окна.
    pub(super) fn own_keys(&mut self, [undo, redo]: [bool; 2], mut run: impl FnMut(&'static str)) {
        if self.own_key(egui::Key::Z) && undo {
            run("Отменить");
        }
        if self.own_key(egui::Key::Y) && redo {
            run("Повторить");
        }
    }

    /// Полоса меню вверху окна.
    pub(super) fn menus(&mut self, width: f32, draw: impl FnOnce(&mut Ui)) {
        self.menus_at(4.0, width - 8.0, draw);
    }

    pub(super) fn menus_at(&mut self, x: f32, width: f32, draw: impl FnOnce(&mut Ui)) {
        let rect = self.at(x, 1.0, width, 21.0);
        let mut child = self.c.ui.new_child(egui::UiBuilder::new().id_salt("меню окна").max_rect(rect));
        child.horizontal(|ui| {
            ui.style_mut().visuals.widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
            ui.style_mut().visuals.widgets.inactive.bg_stroke = Stroke::NONE;
            draw(ui);
        });
    }

    /// Пока `on` ложно, всё нарисованное внутри серое и не нажимается.
    pub(super) fn when(&mut self, on: bool, draw: impl FnOnce(&mut Self)) {
        let before = self.on;
        self.on = before && on;
        draw(self);
        self.on = before;
    }

    /// Стрелки на корешке меняют вкладку, и клавиши остаются на нём.
    fn turn_tabs(&mut self, rect: Rect, count: usize, chosen: &mut usize) {
        let scope = self.c.ui.scope_id();
        let id = |n: usize| scope.with(("корешок", rect.min.x as i32, rect.min.y as i32, n));
        let ctx = self.c.ui.ctx();
        // Ctrl+Tab и Ctrl+PageDown листают вкладки из любого поля отдельного окна, по кругу.
        if ctx.viewport_id() != egui::ViewportId::ROOT {
            use egui::{Key, Modifiers};
            let back = [(Modifiers::CTRL | Modifiers::SHIFT, Key::Tab), (Modifiers::CTRL, Key::PageUp)];
            let on = [(Modifiers::CTRL, Key::Tab), (Modifiers::CTRL, Key::PageDown)];
            let hit = |i: &mut egui::InputState, keys: [(Modifiers, Key); 2]| keys.into_iter().any(|(held, key)| i.consume_key(held, key));
            let by = ctx.input_mut(|i| if hit(i, back) { count - 1 } else { usize::from(hit(i, on)) });
            if by != 0 {
                *chosen = (*chosen + by) % count;
                ctx.memory_mut(|m| {
                    m.move_focus(egui::FocusDirection::None);
                    m.request_focus(id(*chosen));
                });
            }
        }
        if ctx.memory(|m| m.focused()) != Some(id(*chosen)) {
            return;
        }
        let hit = |i: &mut egui::InputState, key| i.consume_key(egui::Modifiers::NONE, key);
        let by = ctx.input_mut(|i| {
            i64::from(hit(i, egui::Key::ArrowRight) || hit(i, egui::Key::ArrowDown))
                - i64::from(hit(i, egui::Key::ArrowLeft) || hit(i, egui::Key::ArrowUp))
        });
        if by != 0 {
            *chosen = (*chosen as i64 + by).clamp(0, count as i64 - 1) as usize;
            ctx.memory_mut(|m| {
                m.move_focus(egui::FocusDirection::None);
                m.request_focus(id(*chosen));
            });
        }
    }

    /// Вкладки внутри окна: рамка `rect` вокруг страницы и корешки над ней.
    pub(super) fn tabs(&mut self, rect: Rect, titles: &[&str], chosen: &mut usize) {
        self.turn_tabs(rect, titles.len(), chosen);
        let line = Stroke::new(1.0, Color32::from_gray(218));
        let page = Rect::from_min_max(rect.min + vec2(0.0, TABS), rect.max);
        self.c.ui.painter().rect_stroke(page, 0.0, line, StrokeKind::Inside);
        let room = rect.width() - 4.0;
        let texts: Vec<_> =
            titles.iter().map(|t| self.c.ui.painter().layout_no_wrap((*t).to_owned(), font(11.5), Color32::BLACK)).collect();
        // Переводы бывают длиннее: тогда корешки сжимаются поровну.
        let full: f32 = texts.iter().map(|t| t.size().x + 13.0).sum();
        let squeeze = (room / full).min(1.0);
        let mut x = rect.left() + 2.0;
        for (n, (title, text)) in titles.iter().zip(texts).enumerate() {
            let width = ((text.size().x + 13.0) * squeeze).floor();
            let on = *chosen == n;
            let top = rect.top() + if on { 0.0 } else { 2.0 };
            let place = Rect::from_min_max(pos2(x, top), pos2(x + width, page.top() + if on { 1.0 } else { 0.0 }));
            let id = self.c.ui.scope_id().with(("корешок", rect.min.x as i32, rect.min.y as i32, n));
            let response = self.c.ui.interact(place, id, if on { egui::Sense::click() } else { egui::Sense::CLICK });
            self.c.stop(on, place, id, sabi_ui::classic::Take::Header);
            response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, on, *title));
            let fill = match (on, response.hovered()) {
                (true, _) => Color32::from_gray(252),
                (_, true) => Color32::from_rgb(224, 238, 249),
                _ => Color32::from_gray(240),
            };
            self.c.ui.painter().rect(place, 0.0, fill, line, StrokeKind::Inside);
            let clip = self.c.ui.painter().with_clip_rect(place.shrink(1.0));
            clip.galley(place.center() - text.size() * 0.5, text, Color32::BLACK);
            if response.clicked() {
                *chosen = n;
            }
            x += width;
        }
    }

    pub(super) fn track(&mut self, name: &str, (x, y, w, h): (f32, f32, f32, f32), value: f32, range: (f32, f32)) -> Option<f32> {
        let rect = self.at(x, y, w, h);
        self.c.slider(name, rect, value, range, 0, self.on).1
    }

    /// Подпись поля: правая кнопка на ней возвращает обычное значение.
    pub(super) fn reset_label(&mut self, x: f32, y: f32, w: f32, text: &str) -> bool {
        self.label(x, y, w, text);
        let id = self.c.ui.scope_id().with(("подпись", x as i32, y as i32));
        let response = self.c.ui.interact(self.at(x, y, w, 13.0), id, egui::Sense::CLICK);
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, self.on, text));
        self.on && response.contains_pointer() && self.c.ui.input(|i| i.pointer.button_pressed(egui::PointerButton::Secondary))
    }

    /// Полоса хода работы, доля от нуля до единицы.
    pub(super) fn progress(&mut self, x: f32, y: f32, w: f32, h: f32, share: f32) {
        let rect = self.at(x, y, w, h);
        let painter = self.c.ui.painter();
        painter.rect(rect, 0.0, Color32::from_gray(230), Stroke::new(1.0, Color32::from_gray(188)), StrokeKind::Inside);
        let full = rect.shrink(1.0);
        let done = Rect::from_min_size(full.min, vec2(full.width() * share.clamp(0.0, 1.0), full.height()));
        painter.rect_filled(done, 0.0, Color32::from_rgb(6, 176, 37));
    }

    /// Прямоугольник цвета; щелчок открывает выбор.
    pub(super) fn paint(&mut self, name: &str, x: f32, y: f32, w: f32, h: f32, color: &mut [f32; 3]) -> bool {
        let rect = self.at(x, y, w, h);
        let (on, id) = (self.on, sabi_ui::classic::own(self.c.ui.ctx(), ("цвет", name)));
        let mut next = sabi_ui::color::bytes(*color);
        let response = sabi_ui::color::swatch(self.c.ui, id, rect, on, &mut next);
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ColorWell, on, name));
        if response.changed() {
            *color = sabi_ui::color::shares(next);
        }
        response.changed()
    }

    /// Ручка, которую тянут мышью в любую сторону: модель меняется, пока её держат.
    pub(super) fn pull(&mut self, name: &str, (x, y): (f32, f32), text: &str, ink: Ink) -> Option<Pull> {
        let rect = self.at(x, y, 50.0, 25.0);
        let id = sabi_ui::classic::own(self.c.ui.ctx(), ("тяга", name));
        let on = self.on;
        let response = self.c.ui.interact(rect, id, if on { egui::Sense::DRAG } else { egui::Sense::hover() });
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, on, name));
        let held = response.is_pointer_button_down_on() && on;
        let painter = self.c.ui.painter();
        let fill = if held { ink.held } else { Color32::from_gray(240) };
        painter.rect(rect, 0.0, fill, Stroke::new(1.0, Color32::from_gray(100)), StrokeKind::Inside);
        let color = if held && ink.bold { Color32::WHITE } else { ink.text };
        if ink.bold {
            // Жирный шрифт — та же буква дважды.
            for shift in [-0.4, 0.4] {
                painter.text(rect.center() + vec2(shift, 0.0), Align2::CENTER_CENTER, text, font(13.0), color);
            }
        } else {
            let font = fit(self.c.ui, text, font(11.5), rect.width() - 4.0);
            painter.text(rect.center(), Align2::CENTER_CENTER, text, font, color);
        }
        let ctx = self.c.ui.ctx().clone();
        let place = id.with("путь");
        if response.drag_stopped() {
            let path: Option<Path> = ctx.data_mut(|d| d.remove_temp(place));
            let home = ctx.input(|i| i.pointer.press_origin()).or(path.map(|_| rect.center()));
            if let Some(home) = home {
                ctx.send_viewport_cmd(egui::ViewportCommand::CursorPosition(home));
            }
            return Some(Pull::Released);
        }
        if !response.dragged() {
            return None;
        }
        ctx.set_cursor_icon(egui::CursorIcon::None);
        let (from, now, keys) = ctx.input(|i| (i.pointer.press_origin(), i.pointer.latest_pos(), i.modifiers));
        let (from, now) = (from?, now?);
        let mut path = ctx.data(|d| d.get_temp(place)).unwrap_or(Path { last: from, ..Path::default() });
        let by = match path.warp.filter(|to| to.distance(now) < 24.0 && path.last.distance(now) > 24.0) {
            Some(to) => {
                path.warp = None;
                now - to
            }
            None => now - path.last,
        };
        let rate = if keys.shift {
            10.0
        } else if keys.command {
            0.1
        } else {
            1.0
        };
        path.sum += by * ctx.pixels_per_point() * rate;
        path.last = now;
        // Указатель спрятан, но край экрана его остановил бы: он возвращается туда, где взяли ручку.
        if path.warp.is_none() && now.distance(from) > 48.0 {
            ctx.send_viewport_cmd(egui::ViewportCommand::CursorPosition(from));
            path.warp = Some(from);
        }
        ctx.data_mut(|d| d.insert_temp(place, path));
        Some(Pull::Held(path.sum))
    }

    /// Вкладки с корешками снизу.
    pub(super) fn low_tabs(&mut self, rect: Rect, titles: &[&str], chosen: &mut usize) {
        self.turn_tabs(rect, titles.len(), chosen);
        let line = Stroke::new(1.0, Color32::from_gray(218));
        let page = Rect::from_min_max(rect.min, rect.max - vec2(0.0, TABS));
        self.c.ui.painter().rect_stroke(page, 0.0, line, StrokeKind::Inside);
        let texts: Vec<_> =
            titles.iter().map(|t| self.c.ui.painter().layout_no_wrap((*t).to_owned(), font(11.5), Color32::BLACK)).collect();
        let full: f32 = texts.iter().map(|t| t.size().x + 13.0).sum();
        let squeeze = ((rect.width() - 4.0) / full).min(1.0);
        let mut x = rect.left() + 2.0;
        for (n, (title, text)) in titles.iter().zip(texts).enumerate() {
            let width = ((text.size().x + 13.0) * squeeze).floor();
            let on = *chosen == n;
            let (top, bottom) = if on { (page.bottom() - 1.0, rect.bottom()) } else { (page.bottom(), rect.bottom() - 2.0) };
            let place = Rect::from_min_max(pos2(x, top), pos2(x + width, bottom));
            let id = self.c.ui.scope_id().with(("корешок", rect.min.x as i32, rect.min.y as i32, n));
            let response = self.c.ui.interact(place, id, if on { egui::Sense::click() } else { egui::Sense::CLICK });
            self.c.stop(on, place, id, sabi_ui::classic::Take::Header);
            response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, on, *title));
            let fill = match (on, response.hovered()) {
                (true, _) => Color32::from_gray(252),
                (_, true) => Color32::from_rgb(224, 238, 249),
                _ => Color32::from_gray(240),
            };
            let painter = self.c.ui.painter();
            painter.rect(place, 0.0, fill, line, StrokeKind::Inside);
            if on {
                painter.hline(place.x_range().shrink(1.0), place.top(), Stroke::new(2.0, fill));
            }
            painter.with_clip_rect(place.shrink(1.0)).galley(place.center() - text.size() * 0.5, text, Color32::BLACK);
            if response.clicked() {
                *chosen = n;
            }
            x += width;
        }
    }

    /// Список с галочками у строк. Возвращает строку, по которой щёлкнули.
    pub(super) fn checks(
        &mut self,
        name: &str,
        rect: Rect,
        names: &[String],
        checked: &dyn Fn(usize) -> bool,
        row: Option<usize>,
        menu: Option<&mut dyn FnMut(&mut Ui)>,
    ) -> Option<(usize, bool)> {
        let text = |i: usize| names[i].clone();
        let chosen = |i: usize| row == Some(i);
        let rows = Rows {
            count: names.len(),
            text: &text,
            chosen: &chosen,
            main: row,
            reveal: false,
            marked: None,
            checks: Some(checked),
            colors: None,
            many: false,
        };
        let picked = self.c.list(name, rect, &rows, menu).map(|(i, _)| i);
        picked.filter(|_| self.on).map(|i| (i, self.c.pressed))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Key, Modifiers};

    /// Кадр отдельного окна с двумя вкладками и полем на каждой; возвращает открытую вкладку.
    fn frame(ctx: &egui::Context, page: &mut usize, pressed: Option<(Modifiers, Key)>) {
        let own = egui::ViewportId::from_hash_of("окно");
        let mut input = egui::RawInput {
            viewport_id: own,
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(300.0, 200.0))),
            ..Default::default()
        };
        input.viewports.insert(own, egui::ViewportInfo::default());
        if let Some((modifiers, key)) = pressed {
            input.events.push(egui::Event::ModifiersChanged(modifiers));
            input.events.push(egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers });
        }
        let mut out = ctx.run_ui(input, |ui| {
            fields(ui, pos2(0.0, 0.0), |f| {
                f.tabs(Rect::from_min_size(pos2(0.0, 0.0), vec2(200.0, 150.0)), &["А", "Б"], page);
                f.press(20.0, 40.0, 50.0, 23.0, if *page == 0 { "первая" } else { "вторая" });
            });
        });
        out.textures_delta.clear();
    }

    #[test]
    fn keys_turn_the_tabs_of_a_window_of_its_own() {
        let ctx = egui::Context::default();
        let mut page = 0;
        frame(&ctx, &mut page, None);
        let shift = Modifiers::CTRL | Modifiers::SHIFT;
        for (keys, wanted) in [
            ((Modifiers::CTRL, Key::Tab), 1),
            ((Modifiers::CTRL, Key::Tab), 0),
            ((shift, Key::Tab), 1),
            ((Modifiers::CTRL, Key::PageUp), 0),
            ((Modifiers::CTRL, Key::PageDown), 1),
            // Клавиши остались на корешке: стрелка листает, а Tab уходит на кнопку, где стрелка уже не листает.
            ((Modifiers::NONE, Key::ArrowLeft), 0),
            ((Modifiers::NONE, Key::Tab), 0),
            ((Modifiers::NONE, Key::ArrowRight), 0),
        ] {
            frame(&ctx, &mut page, Some(keys));
            frame(&ctx, &mut page, None);
            assert_eq!(page, wanted, "{keys:?}");
        }
    }
}
