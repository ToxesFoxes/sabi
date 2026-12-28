//! Основа рабочих окон прежнего вида: окно постоянного размера, поля в котором
//! стоят по координатам PMX Editor.

use super::*;

/// Что сделали с ручкой, которую тянут.
pub(super) enum Pull {
    /// Насколько мышь ушла от места, где взяла ручку.
    Held(egui::Vec2),
    Released,
}

/// Окно с названием `title`; `draw` получает поле ввода с началом в углу окна.
pub(super) fn tool(ctx: &egui::Context, title: &str, size: egui::Vec2, open: &mut bool, draw: impl FnOnce(&mut Form<'_>)) {
    // Место зависит от названия: окна, открытые вместе, не ложатся точно друг на друга.
    let shift = (title.chars().map(|c| c as u32).sum::<u32>() % 7) as f32;
    let frame = plain_frame(ctx);
    crate::pane::Window::new(title)
        .open(open)
        .fixed_size(size)
        .collapsible(false)
        .default_pos(pos2(420.0 + shift * 55.0, 110.0 + shift * 32.0))
        .frame(frame)
        .show(ctx, |ui| {
            let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
            fields(ui, rect.min, draw);
        });
}

/// Окно, которое тянется: `draw` получает ещё и нынешний размер, не меньше `size`.
pub(super) fn stretch(ctx: &egui::Context, title: &str, size: egui::Vec2, open: &mut bool, draw: impl FnOnce(&mut Form<'_>, egui::Vec2)) {
    let frame = plain_frame(ctx);
    crate::pane::Window::new(title).frame(frame).open(open).collapsible(false).resizable(true).default_size(size).show(ctx, |ui| {
        let now = ui.available_rect_before_wrap().size().max(size);
        let (rect, _) = ui.allocate_exact_size(now, egui::Sense::hover());
        fields(ui, rect.min, |f| draw(f, now));
    });
}

/// Окошко «Состояние» с одной строкой, пока идёт долгая работа.
pub(super) fn status(ctx: &egui::Context, text: &str, width: f32) {
    let mut open = true;
    tool(ctx, t!("Состояние"), vec2(width, 56.0), &mut open, |f| f.label(59.0, 28.0, width - 60.0, text));
}

/// Рамка окна без отступов: поля стоят от самого края.
pub(super) fn plain_frame(ctx: &egui::Context) -> egui::Frame {
    let style = ctx.style_of(ctx.theme());
    egui::Frame::window(&style).inner_margin(0.0).fill(style.visuals.panel_fill)
}

/// Поля по координатам с началом в точке `origin`.
pub(super) fn fields(ui: &mut Ui, origin: egui::Pos2, draw: impl FnOnce(&mut Form<'_>)) {
    let mut classic = Classic::new(ui, origin, Color32::BLACK, label_font, ());
    classic.boxed = true;
    draw(&mut Form { c: classic, dx: 0.0, dy: 0.0, low: 0.0, on: true, jump: None, idle: false, blank: false, tag: None });
}

impl Form<'_> {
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

    /// Вкладки внутри окна: рамка `rect` вокруг страницы и корешки над ней.
    pub(super) fn tabs(&mut self, rect: Rect, titles: &[&str], chosen: &mut usize) {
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
            let response = self.c.ui.interact(place, id, egui::Sense::click());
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
        let mut child = self.c.ui.new_child(egui::UiBuilder::new().id_salt(name).max_rect(rect));
        child.spacing_mut().interact_size = rect.size();
        let on = self.on;
        let response = child.add_enabled_ui(on, |ui| ui.color_edit_button_rgb(color)).inner;
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ColorWell, on, name));
        response.changed()
    }

    /// Ручка, которую тянут мышью в любую сторону: модель меняется, пока её держат.
    pub(super) fn pull(&mut self, name: &str, x: f32, y: f32, text: &str) -> Option<Pull> {
        let rect = self.at(x, y, 50.0, 23.0);
        let id = sabi_ui::classic::own(self.c.ui.ctx(), ("тяга", name));
        let on = self.on;
        let response = self.c.ui.interact(rect, id, if on { egui::Sense::drag() } else { egui::Sense::hover() });
        let response = if on { response.on_hover_cursor(egui::CursorIcon::Move) } else { response };
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, on, name));
        let fill = match (response.dragged(), response.hovered() && on) {
            (true, _) => Color32::from_rgb(204, 228, 247),
            (_, true) => Color32::from_rgb(229, 241, 251),
            _ => Color32::from_gray(253),
        };
        self.c.ui.painter().rect(rect, 0.0, fill, Stroke::new(1.0, Color32::from_gray(150)), StrokeKind::Inside);
        self.write(rect.shrink(2.0), text, Align2::CENTER_CENTER, 11.5);
        if response.drag_stopped() {
            return Some(Pull::Released);
        }
        let (from, now) = self.c.ui.input(|i| (i.pointer.press_origin(), i.pointer.latest_pos()));
        response.dragged().then(|| Pull::Held(now.zip(from).map_or(egui::Vec2::ZERO, |(now, from)| now - from)))
    }

    /// Список с галочками у строк. Возвращает строку, по которой щёлкнули.
    pub(super) fn checks(
        &mut self,
        name: &str,
        rect: Rect,
        names: &[String],
        checked: &dyn Fn(usize) -> bool,
        chosen: &dyn Fn(usize) -> bool,
        menu: Option<&mut dyn FnMut(&mut Ui)>,
    ) -> Option<usize> {
        let text = |i: usize| names[i].clone();
        let rows = Rows {
            count: names.len(),
            text: &text,
            chosen,
            main: None,
            reveal: false,
            marked: None,
            checks: Some(checked),
            colors: None,
            many: false,
        };
        let picked = self.c.list(name, rect, &rows, menu).map(|(i, _)| i);
        picked.filter(|_| self.on)
    }
}
