//! Кнопки, поля и списки прежнего вида: стоят по точным местам, как в окне MMD.

use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Id, Mesh, Pos2, Rect, Response, Role, Sense, Shape, Stroke, StrokeKind, Ui, WidgetInfo,
    pos2, vec2,
};

use crate::colors::{Colors, Shade};
use crate::theme;

const BLUE: Color32 = Color32::from_rgb(0, 95, 184);
const GREY: Color32 = Color32::from_rgb(160, 160, 160);

pub struct Classic<'a> {
    pub ui: &'a mut Ui,
    /// Левый верхний угол окна.
    pub origin: Pos2,
    pub colors: Colors,
    /// Число посередине поля, а не у правого края.
    pub middle: bool,
    /// Цвет подписей.
    pub ink: Color32,
    /// Поля с кромкой, как в отдельных окнах Windows.
    pub framed: bool,
    /// Всё серое: идёт проигрывание.
    pub locked: bool,
}

/// Залить прямоугольник переливом сверху вниз.
pub fn shade(ui: &Ui, rect: Rect, (top, bottom): Shade) {
    let mut mesh = Mesh::default();
    for (at, color) in [(rect.left_top(), top), (rect.right_top(), top), (rect.right_bottom(), bottom), (rect.left_bottom(), bottom)] {
        mesh.colored_vertex(at, color);
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    ui.painter().add(Shape::mesh(mesh));
}

/// Подпись, ужатая по ширине: у кнопок MMD размеры постоянные, а слова на других языках длиннее.
pub fn fit(ui: &Ui, text: &str, font: FontId, width: f32) -> FontId {
    let wide = ui.painter().layout_no_wrap(text.to_owned(), font.clone(), Color32::BLACK).size().x;
    if wide <= width { font } else { FontId::new((font.size * width / wide).max(7.0), font.family) }
}

impl<'a> Classic<'a> {
    pub fn new(ui: &'a mut Ui, origin: Pos2, colors: Colors) -> Self {
        let ink = colors.text();
        Self { ui, origin, colors, middle: false, ink, framed: false, locked: false }
    }

    pub fn at(&self, x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect::from_min_size(self.origin + vec2(x, y), vec2(w, h))
    }

    pub fn panel(&mut self, rect: Rect, colors: Shade, title: &str) {
        let painter = self.ui.painter();
        painter.rect_filled(rect.expand(1.0), 0.0, Color32::BLACK);
        shade(self.ui, rect, colors);
        self.ui.painter().rect_stroke(rect, 0.0, Stroke::new(1.0, Color32::from_gray(128)), StrokeKind::Outside);
        let font = fit(self.ui, title, theme::title(title, 12.0), rect.width() - 26.0);
        self.ui.painter().text(pos2(rect.center().x, rect.top() + 7.0), Align2::CENTER_CENTER, title, font, self.colors.text());
    }

    pub fn text(&mut self, x: f32, y: f32, text: &str) {
        self.ui.painter().text(self.origin + vec2(x, y), Align2::LEFT_TOP, text, theme::title(text, 12.0), self.ink);
    }

    /// Подпись не шире указанного.
    pub fn text_in(&mut self, x: f32, y: f32, width: f32, text: &str) {
        let font = fit(self.ui, text, theme::title(text, 12.0), width);
        self.ui.painter().text(self.origin + vec2(x, y + 7.0), Align2::LEFT_CENTER, text, font, self.ink);
    }

    /// Кнопка: `on` — нажатая, голубая с жирной синей надписью.
    pub fn button(&mut self, rect: Rect, text: &str, on: bool, enabled: bool) -> Response {
        let enabled = enabled && !self.locked;
        let id = self.ui.scope_id().with(("кнопка", rect.min.x.to_bits(), rect.min.y.to_bits()));
        let response = self.ui.interact(rect, id, if enabled { Sense::click() } else { Sense::hover() });
        response.widget_info(|| WidgetInfo::selected(Role::Button, enabled, on, text));
        let hot = enabled && response.hovered();
        let fill = match (enabled, response.is_pointer_button_down_on(), hot || on) {
            (false, ..) => Color32::from_gray(244),
            (_, true, _) => Color32::from_rgb(198, 224, 246),
            (_, _, true) => Color32::from_rgb(204, 228, 247),
            _ => Color32::from_gray(253),
        };
        let line = if on || hot { BLUE } else { Color32::from_gray(208) };
        let round = CornerRadius::same(if rect.height() > 16.0 { 4 } else { 3 });
        let painter = self.ui.painter();
        painter.rect(rect, round, fill, Stroke::new(1.0, line), StrokeKind::Inside);
        let font = if on { theme::classic_bold(11.0) } else { theme::classic(11.0) };
        let font = fit(self.ui, text, font, rect.width() - 4.0);
        let color = if !enabled {
            GREY
        } else if on {
            BLUE
        } else {
            Color32::BLACK
        };
        self.ui.painter().text(rect.center(), Align2::CENTER_CENTER, text, font, color);
        response
    }

    /// Поле с числом. Число уходит в программу по Enter или когда поле покинули.
    pub fn number(&mut self, name: &str, rect: Rect, value: f32, digits: usize, enabled: bool) -> Option<f32> {
        let text = format!("{:.digits$}", value + 0.0);
        self.field(name, rect, &text, enabled).and_then(|t| t.trim().replace(',', ".").parse::<f32>().ok()).filter(|v| v.is_finite())
    }

    /// Число со знаком: «+0.5».
    pub fn signed(&mut self, name: &str, rect: Rect, value: f32) -> Option<f32> {
        let text = format!("{:+.1}", value + 0.0);
        self.field(name, rect, &text, true).and_then(|t| t.trim().replace(',', ".").parse::<f32>().ok()).filter(|v| v.is_finite())
    }

    /// Подпись-ручка у поля: если потянуть её вбок, число меняется.
    pub fn grip(&mut self, name: &str, rect: Rect, text: &str, color: Color32, enabled: bool) -> f32 {
        let enabled = enabled && !self.locked;
        let id = Id::unique(("ручка", name));
        let response = self.ui.interact(rect, id, if enabled { Sense::drag() } else { Sense::hover() });
        let response = if enabled { response.on_hover_cursor(egui::CursorIcon::ResizeHorizontal) } else { response };
        let painter = self.ui.painter();
        painter.rect(rect, 3.0, Color32::from_gray(253), Stroke::new(1.0, Color32::from_gray(208)), StrokeKind::Inside);
        painter.text(rect.center(), Align2::CENTER_CENTER, text, theme::classic_bold(12.0), color);
        if response.dragged() { response.drag_motion().x } else { 0.0 }
    }

    /// Целое число; пустое поле — `None` внутри.
    pub fn whole(&mut self, name: &str, rect: Rect, value: Option<u32>) -> Option<Option<u32>> {
        let text = value.map(|v| v.to_string()).unwrap_or_default();
        self.field(name, rect, &text, true).map(|t| t.trim().parse().ok())
    }

    /// Поле с текстом: возвращает введённое, когда ввод закончен.
    pub fn field(&mut self, name: &str, rect: Rect, value: &str, enabled: bool) -> Option<String> {
        let enabled = enabled && !self.locked;
        let id = Id::unique(("поле", name));
        self.ui.painter().rect_filled(rect, 0.0, Color32::WHITE);
        if self.framed {
            let painter = self.ui.painter();
            painter.rect_stroke(rect, 2.0, Stroke::new(1.0, Color32::from_gray(225)), StrokeKind::Inside);
            let line = if self.ui.memory(|m| m.has_focus(id)) { Stroke::new(2.0, BLUE) } else { Stroke::new(1.0, Color32::from_gray(140)) };
            painter.hline(rect.x_range(), rect.bottom() - 0.5, line);
        }
        let kept: Option<String> = self.ui.data(|d| d.get_temp(id));
        let mut text = kept.clone().unwrap_or_else(|| value.to_owned());
        let side = if self.framed { 5 } else { 2 };
        let edit = egui::TextEdit::singleline(&mut text)
            .id(id)
            .font(theme::classic(11.5))
            .text_color(if enabled { Color32::BLACK } else { GREY })
            .align(match (self.middle, self.framed) {
                (true, _) => Align2::CENTER_CENTER,
                (_, true) => Align2::LEFT_CENTER,
                _ => Align2::RIGHT_CENTER,
            })
            .margin(egui::Margin::symmetric(side, 0))
            .frame(egui::Frame::NONE)
            .interactive(enabled)
            .desired_width(rect.width() - 2.0 * f32::from(side))
            .min_size(rect.size() - vec2(2.0 * f32::from(side), 0.0));
        let mut child = self.ui.new_child(egui::UiBuilder::new().max_rect(rect));
        child.set_clip_rect(rect.intersect(self.ui.clip_rect()));
        child.spacing_mut().interact_size.y = rect.height();
        let output = edit.show(&mut child);
        let response = output.response;
        response.widget_info(|| {
            let mut info = WidgetInfo::text_edit(enabled, value, &text, "");
            info.label = Some(name.to_owned());
            info
        });
        if response.gained_focus() {
            // Как в Windows: щелчок выделяет всё число, и новое можно набирать сразу.
            let mut state = output.state;
            let end = egui::text::CCursor::new(text.chars().count());
            state.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), end)));
            state.store(self.ui.ctx(), id);
        }
        if response.lost_focus() {
            self.ui.data_mut(|d| d.remove::<String>(id));
            let cancelled = self.ui.input(|i| i.key_pressed(egui::Key::Escape));
            return kept.filter(|t| !cancelled && t != value);
        }
        if response.has_focus() {
            self.ui.data_mut(|d| d.insert_temp(id, text));
        }
        None
    }

    /// Раскрывающийся список. Возвращает выбранную строку.
    pub fn combo(&mut self, name: &str, rect: Rect, items: &[String], chosen: Option<usize>, enabled: bool) -> Option<usize> {
        let enabled = enabled && !self.locked;
        let id = Id::unique(("список", name));
        let response = self.ui.interact(rect, id, if enabled { Sense::click() } else { Sense::hover() });
        let shown = chosen.and_then(|i| items.get(i)).map_or("", String::as_str);
        response.widget_info(|| {
            let mut info = WidgetInfo::labeled(Role::ComboBox, enabled, name);
            info.current_text_value = Some(shown.to_owned());
            info
        });
        let painter = self.ui.painter();
        let line = if response.hovered() && enabled { BLUE } else { Color32::from_gray(190) };
        painter.rect(rect, 0.0, Color32::from_gray(253), Stroke::new(1.0, line), StrokeKind::Inside);
        let inner = Rect::from_min_max(rect.min + vec2(4.0, 0.0), rect.max - vec2(18.0, 0.0));
        let clip = painter.with_clip_rect(inner.intersect(self.ui.clip_rect()));
        clip.text(inner.left_center(), Align2::LEFT_CENTER, shown, theme::classic(11.5), if enabled { Color32::BLACK } else { GREY });
        let c = pos2(rect.right() - 11.0, rect.center().y);
        painter.add(Shape::line(
            vec![c + vec2(-4.0, -2.0), c + vec2(0.0, 2.0), c + vec2(4.0, -2.0)],
            Stroke::new(1.0, Color32::from_gray(80)),
        ));
        let mut picked = None;
        egui::Popup::menu(&response).gap(0.0).width(rect.width().max(90.0)).show(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                for (i, item) in items.iter().enumerate() {
                    let row = ui.selectable_label(chosen == Some(i), item);
                    if chosen == Some(i) && response.clicked() {
                        row.scroll_to_me(Some(egui::Align::Center));
                    }
                    if row.clicked() {
                        picked = Some(i);
                    }
                }
            });
        });
        // Колесо над списком меняет строку, как в MMD.
        if enabled && picked.is_none() && response.hovered() && !egui::Popup::is_any_open(self.ui.ctx()) {
            let step = self
                .ui
                .input(|i| i.events.iter().map(|e| if let egui::Event::MouseWheel { delta, .. } = e { delta.y } else { 0.0 }).sum::<f32>());
            let now = chosen.unwrap_or(0) as i64;
            let next = (now - step.signum() as i64 * i64::from(step != 0.0)).clamp(0, items.len().max(1) as i64 - 1);
            picked = (next != now && !items.is_empty()).then_some(next as usize);
        }
        picked.filter(|i| Some(*i) != chosen)
    }

    pub fn check(&mut self, x: f32, y: f32, width: f32, text: &str, on: bool, enabled: bool) -> bool {
        let enabled = enabled && !self.locked;
        let rect = self.at(x, y, width, 14.0);
        let id = self.ui.scope_id().with(("галочка", rect.min.x.to_bits(), rect.min.y.to_bits()));
        let response = self.ui.interact(rect, id, if enabled { Sense::click() } else { Sense::hover() });
        response.widget_info(|| WidgetInfo::selected(Role::CheckBox, enabled, on, text));
        let mark = Rect::from_min_size(rect.min + vec2(0.0, 1.0), vec2(12.0, 12.0));
        self.tick(mark, on, enabled, response.hovered(), false);
        self.text_in(x + 16.0, y, width - 16.0, text);
        response.clicked()
    }

    pub fn radio(&mut self, x: f32, y: f32, width: f32, text: &str, on: bool, enabled: bool) -> bool {
        let enabled = enabled && !self.locked;
        let rect = self.at(x, y, width, 14.0);
        let id = self.ui.scope_id().with(("выбор", rect.min.x.to_bits(), rect.min.y.to_bits()));
        let response = self.ui.interact(rect, id, if enabled { Sense::click() } else { Sense::hover() });
        response.widget_info(|| WidgetInfo::selected(Role::RadioButton, enabled, on, text));
        self.tick(Rect::from_min_size(rect.min + vec2(0.0, 1.0), vec2(12.0, 12.0)), on, enabled, response.hovered(), true);
        self.text_in(x + 16.0, y, width - 16.0, text);
        response.clicked()
    }

    fn tick(&self, mark: Rect, on: bool, enabled: bool, hot: bool, round: bool) {
        let painter = self.ui.painter();
        let fill = match (on, enabled) {
            (true, true) => BLUE,
            (_, false) => Color32::from_gray(200),
            _ => Color32::from_gray(250),
        };
        let line = Stroke::new(1.0, if on || hot && enabled { BLUE } else { Color32::from_gray(140) });
        if round {
            painter.circle(mark.center(), 6.0, fill, line);
            if on {
                painter.circle_filled(mark.center(), 2.5, Color32::WHITE);
            }
        } else {
            painter.rect(mark, 2.0, fill, line, StrokeKind::Inside);
            if on {
                let c = mark.center();
                let tick = vec![c + vec2(-3.0, 0.0), c + vec2(-1.0, 2.5), c + vec2(3.5, -2.5)];
                painter.add(Shape::line(tick, Stroke::new(1.5, Color32::WHITE)));
            }
        }
    }

    /// Ползунок Windows. Возвращает отклик и новое значение, пока его тянут.
    pub fn slider(
        &mut self,
        name: &str,
        rect: Rect,
        value: f32,
        (low, high): (f32, f32),
        ticks: usize,
        enabled: bool,
    ) -> (Response, Option<f32>) {
        let enabled = enabled && !self.locked;
        let id = Id::unique(("ползунок", name));
        let upright = rect.height() > rect.width();
        let response = self.ui.interact(rect, id, if enabled { Sense::click_and_drag() } else { Sense::hover() });
        response.widget_info(|| WidgetInfo::slider(enabled, f64::from(value), name));
        let (track, length) = if upright {
            (Rect::from_center_size(rect.center(), vec2(4.0, rect.height() - 8.0)), rect.height() - 20.0)
        } else {
            (Rect::from_min_size(rect.left_top() + vec2(4.0, 8.0), vec2(rect.width() - 8.0, 4.0)), rect.width() - 20.0)
        };
        let painter = self.ui.painter();
        painter.rect(track, 0.0, Color32::from_rgb(231, 234, 234), Stroke::new(1.0, Color32::from_gray(214)), StrokeKind::Inside);
        let spot = |t: f32| {
            if upright {
                pos2(rect.center().x, rect.bottom() - 10.0 - length * t)
            } else {
                pos2(rect.left() + 10.0 + length * t, track.center().y)
            }
        };
        for i in 0..ticks {
            let at = spot(i as f32 / (ticks.max(2) - 1) as f32);
            let (a, b) = if upright { (vec2(9.0, 0.0), vec2(12.0, 0.0)) } else { (vec2(0.0, 11.0), vec2(0.0, 14.0)) };
            painter.line_segment([at + a, at + b], Stroke::new(1.0, Color32::from_gray(200)));
        }
        let t = ((value - low) / (high - low)).clamp(0.0, 1.0);
        let c = spot(t);
        let hot = response.hovered() || response.dragged();
        let fill = match (enabled, hot) {
            (false, _) => Color32::from_gray(190),
            (_, true) => Color32::from_gray(23),
            _ => Color32::from_rgb(0, 120, 215),
        };
        if upright {
            painter.rect_filled(Rect::from_center_size(c, vec2(18.0, 9.0)), 0.0, fill);
        } else {
            // Указатель с остриём вниз.
            let (l, r, top) = (c.x - 5.0, c.x + 5.0, c.y - 8.0);
            let shape = vec![pos2(l, top), pos2(r, top), pos2(r, top + 12.0), pos2(c.x, top + 17.0), pos2(l, top + 12.0)];
            painter.add(Shape::convex_polygon(shape, fill, Stroke::NONE));
        }
        let moved = (enabled && (response.dragged() || response.clicked()))
            .then(|| response.interact_pointer_pos())
            .flatten()
            .map(|p| if upright { (rect.bottom() - 10.0 - p.y) / length } else { (p.x - rect.left() - 10.0) / length })
            .map(|t| low + (high - low) * t.clamp(0.0, 1.0));
        (response, moved)
    }

    /// Полоса прокрутки: `span` — видно, `total` — всего. Возвращает новое начало.
    pub fn scrollbar(&mut self, name: &str, rect: Rect, first: f32, span: f32, total: f32) -> Option<f32> {
        let id = Id::unique(("прокрутка", name));
        let upright = rect.height() > rect.width();
        let response = self.ui.interact(rect, id, Sense::click_and_drag());
        self.ui.painter().rect_filled(rect, 0.0, Color32::from_gray(240));
        let length = if upright { rect.height() } else { rect.width() };
        let total = total.max(span);
        let thumb = (length * span / total.max(1e-3)).clamp(18.0, length);
        let room = (total - span).max(0.0);
        let start = if room > 0.0 { (first / room).clamp(0.0, 1.0) * (length - thumb) } else { 0.0 };
        let half = if response.hovered() || response.dragged() { 3.0 } else { 1.0 };
        let bar = if upright {
            Rect::from_min_size(pos2(rect.center().x - half, rect.top() + start), vec2(half * 2.0, thumb))
        } else {
            Rect::from_min_size(pos2(rect.left() + start, rect.center().y - half), vec2(thumb, half * 2.0))
        };
        self.ui.painter().rect_filled(bar.shrink2(if upright { vec2(0.0, 2.0) } else { vec2(2.0, 0.0) }), half, Color32::from_gray(133));
        let pointer = response.interact_pointer_pos()?;
        let along = if upright { pointer.y - rect.top() } else { pointer.x - rect.left() };
        if response.drag_started() || response.is_pointer_button_down_on() && !response.dragged() {
            // Щелчок мимо бегунка ставит его серединой под указатель.
            let grab = if (start..start + thumb).contains(&along) { along - start } else { thumb * 0.5 };
            if self.ui.data(|d| d.get_temp::<f32>(id)).is_none() {
                self.ui.data_mut(|d| d.insert_temp(id, grab));
            }
        }
        let grab: f32 = self.ui.data(|d| d.get_temp(id)).unwrap_or(thumb * 0.5);
        if response.drag_stopped() || response.clicked() {
            self.ui.data_mut(|d| d.remove::<f32>(id));
        }
        (room > 0.0 && length > thumb).then(|| ((along - grab) / (length - thumb)).clamp(0.0, 1.0) * room)
    }
}
