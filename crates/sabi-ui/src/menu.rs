//! Строки меню Windows: место для галочки, подчёркнутая буква доступа, клавиши у правого края.

use egui::containers::menu::MenuState;
use egui::{Color32, FontFamily, FontId, Key, Modifiers, Response, Role, Sense, Shape, Stroke, StrokeKind, Ui, WidgetInfo, pos2, vec2};

/// Правый край пункта, за которым открывается вложенное меню.
pub const SUBMENU: &str = "▸";

fn font() -> FontId {
    FontId::new(12.0, FontFamily::Name("classic".into()))
}

/// Подпись как в меню Windows: «Файл (F)» с подчёркнутой буквой.
pub fn titled(name: &str, key: Option<Key>, color: Color32) -> egui::text::LayoutJob {
    lettered(name, " ", key, color)
}

/// То же, но перед скобкой стоит `gap`: в меню MMD пробела там нет.
pub fn lettered(name: &str, gap: &str, key: Option<Key>, color: Color32) -> egui::text::LayoutJob {
    let plain = egui::TextFormat { font_id: font(), color, ..Default::default() };
    let mut job = egui::text::LayoutJob::default();
    job.append(name, 0.0, plain.clone());
    if let Some(key) = key {
        job.append(&format!("{gap}("), 0.0, plain.clone());
        job.append(key.name(), 0.0, egui::TextFormat { underline: Stroke::new(1.0, color), ..plain.clone() });
        job.append(")", 0.0, plain);
    }
    job
}

/// Что написано в строке.
#[derive(Clone, Copy, Default)]
pub struct Row<'a> {
    pub name: &'a str,
    pub key: Option<Key>,
    /// Клавиши у правого края или `SUBMENU`.
    pub keys: &'a str,
    pub on: Option<bool>,
    pub enabled: bool,
    pub gap: &'a str,
}

/// Строка меню. Нажатая клавиша доступа — то же, что щелчок.
pub fn row(ui: &mut Ui, row: Row<'_>) -> Response {
    const GUTTER: f32 = 26.0;
    let Row { name, key, keys, on, enabled, gap } = row;
    let ink = if enabled { Color32::BLACK } else { Color32::from_gray(150) };
    let text = ui.painter().layout_job(lettered(name, gap, key, ink));
    let shortcut = ui.painter().layout_no_wrap(if keys == SUBMENU { String::new() } else { keys.to_owned() }, font(), ink);
    let size = vec2(GUTTER + text.size().x + 24.0 + shortcut.size().x + 18.0, 22.0);
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, mut response) = ui.allocate_at_least(size, sense);
    response.widget_info(|| match on {
        Some(on) => WidgetInfo::selected(Role::CheckBox, enabled, on, name),
        None => WidgetInfo::labeled(Role::Button, enabled, name),
    });
    let painter = ui.painter();
    if enabled && (response.hovered() || response.has_focus()) {
        let (fill, line) = (Color32::from_rgb(181, 215, 243), Color32::from_rgb(0, 120, 215));
        painter.rect(rect.shrink2(vec2(2.0, 0.0)), 0.0, fill, Stroke::new(1.0, line), StrokeKind::Inside);
    }
    if on == Some(true) {
        let at = pos2(rect.left() + 13.0, rect.center().y);
        painter.line(vec![at + vec2(-4.0, 0.0), at + vec2(-1.0, 3.5), at + vec2(4.5, -4.0)], Stroke::new(1.6, ink));
    }
    let middle = |galley: &egui::Galley| rect.center().y - galley.size().y * 0.5;
    painter.galley(pos2(rect.left() + GUTTER, middle(&text)), text.clone(), ink);
    painter.galley(pos2(rect.right() - 18.0 - shortcut.size().x, middle(&shortcut)), shortcut.clone(), ink);
    if keys == SUBMENU {
        let at = pos2(rect.right() - 9.0, rect.center().y);
        painter.add(Shape::convex_polygon(vec![at + vec2(-2.0, -4.0), at + vec2(2.0, 0.0), at + vec2(-2.0, 4.0)], ink, Stroke::NONE));
    }
    // Пока открыто вложенное меню, буквы относятся к нему.
    let deepest = MenuState::from_ui(ui, |state, _| state.open_item.is_none());
    if enabled && deepest && key.is_some_and(|k| ui.input_mut(|i| i.consume_key(Modifiers::NONE, k))) {
        response.flags.insert(egui::response::Flags::FAKE_PRIMARY_CLICKED);
    }
    if response.has_focus() && response.clicked() {
        // Enter своё сделал: иначе им же ответили бы на вопрос, который задаст этот пункт.
        ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
    }
    response
}
