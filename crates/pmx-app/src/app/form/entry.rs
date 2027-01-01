//! Окошко с одним полем: так PMX Editor спрашивает числа и имена.

use super::tool::{fields, plain_frame};
use super::*;

/// Обычная ширина окошка без рамки; у некоторых вопросов она своя.
pub(in crate::app) const ENTRY: f32 = 279.0;
/// На сколько окошко выше, когда над полем несколько строк пояснения.
const TALL: f32 = 40.0;

/// Поле окошка: пояснение над ним, ширина окошка и что набрано.
pub(in crate::app) struct Entry {
    pub note: String,
    pub wide: f32,
    pub text: String,
}

/// Нарисовать окошко. Возвращает ответ, когда его дали. Escape, как и там, ничего не делает.
pub(in crate::app) fn ask_entry(ctx: &egui::Context, title: &str, entry: &mut Entry, fresh: bool) -> Option<bool> {
    let extra = if entry.note.contains('\n') { TALL } else { 0.0 };
    let size = vec2(entry.wide, 92.0 + extra);
    let id = sabi_ui::classic::own(ctx, ("сообщение", title));
    let mut answer = None;
    let mut body = |ui: &mut Ui| {
        let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
        fields(ui, rect.min, |f| {
            for (n, line) in entry.note.lines().enumerate() {
                f.label(14.0, 6.0 + extra / 3.0 + 13.0 * n as f32, size.x - 26.0, line);
            }
            f.entry(title, f.at(12.0, 22.0 + extra, size.x - 24.0, 19.0), &mut entry.text, fresh);
            for (from_right, text, yes) in [(138.0, "OK", true), (72.0, t!("Отмена"), false)] {
                if f.press(size.x - from_right, size.y - 35.0, 60.0, 23.0, text) {
                    answer = Some(yes);
                }
            }
        });
        // Enter на «Отмене» уже стал её нажатием, а тот, что открыл окошко, — не ответ.
        if answer.is_none() && !fresh && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            answer = Some(true);
        }
    };
    if crate::pane::is_apart(ctx) {
        let mut open = true;
        let window = crate::pane::Window::new(title).id(id).open(&mut open).fixed_size(size);
        window.over(ctx.viewport_id()).frame(plain_frame(ctx)).show(ctx, body);
        if !open {
            answer = answer.or(Some(false));
        }
    } else {
        let modal = egui::Modal::new(id).backdrop_color(Color32::TRANSPARENT).frame(plain_frame(ctx));
        modal.show(ctx, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let (bar, _) = ui.allocate_exact_size(vec2(size.x, 24.0), egui::Sense::hover());
            ui.painter().text(bar.left_center() + vec2(12.0, 0.0), Align2::LEFT_CENTER, title, font(12.0), Color32::BLACK);
            body(ui);
        });
    }
    answer
}

impl Form<'_> {
    /// Поле, которое при появлении окошка получает фокус, а всё предложенное в нём выделено.
    fn entry(&mut self, name: &str, rect: Rect, text: &mut String, fresh: bool) {
        let id = self.c.ui.scope_id().with("поле вопроса");
        self.c.stop(true, rect, id, sabi_ui::classic::Take::Text);
        let line = if self.c.ui.memory(|m| m.has_focus(id)) { sabi_ui::classic::BLUE } else { Color32::from_gray(171) };
        self.c.ui.painter().rect(rect, 0.0, Color32::WHITE, Stroke::new(1.0, line), StrokeKind::Inside);
        let mut child = self.c.ui.new_child(egui::UiBuilder::new().max_rect(rect));
        child.set_clip_rect(rect.intersect(self.c.ui.clip_rect()));
        child.spacing_mut().interact_size.y = rect.height();
        let edit = egui::TextEdit::singleline(text).id(id).font(font(11.5)).text_color(Color32::BLACK);
        let edit = edit.frame(egui::Frame::NONE.inner_margin(egui::Margin::symmetric(3, 0))).desired_width(rect.width());
        let edit = edit.event_filter(egui::EventFilter { horizontal_arrows: true, vertical_arrows: false, tab: false, escape: true });
        let output = edit.align(Align2::LEFT_CENTER).min_size(rect.size()).show(&mut child);
        output.response.widget_info(|| {
            let mut info = egui::WidgetInfo::text_edit(true, &*text, &*text, "");
            info.label = Some(name.to_owned());
            info
        });
        // Tab тоже выделяет всё, а щелчок только ставит курсор.
        let clicked = self.c.ui.input(|i| i.pointer.primary_down() || i.pointer.primary_released());
        if fresh || output.response.gained_focus() && !clicked {
            output.response.request_focus();
            let end = egui::text::CCursor::new(text.chars().count());
            let mut state = output.state;
            state.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), end)));
            state.store(self.c.ui.ctx(), id);
        }
    }
}
