//! Внешний вид: цвета, отступы, скругления для тёмной и светлой темы.
//!
//! Уровни отличаются оттенком фона, а не рамками: пол, панель, поле, строка
//! под указателем. Главный цвет один, его выбирает человек.

use eframe::egui::{self, Color32, CornerRadius, FontId, RichText, Stroke, TextStyle};

use crate::settings::{Settings, Theme};

/// Главные цвета на выбор: синий, рыжий, фиолетовый, зелёный, бирюзовый.
pub const ACCENTS: [[u8; 3]; 5] = [[61, 123, 255], [232, 133, 59], [139, 108, 255], [63, 182, 139], [57, 162, 178]];

pub fn apply(ctx: &egui::Context, settings: &Settings) {
    ctx.set_theme(match settings.theme {
        Theme::Dark => egui::ThemePreference::Dark,
        Theme::Light => egui::ThemePreference::Light,
        Theme::System => egui::ThemePreference::System,
    });
    ctx.set_zoom_factor(settings.scale);
    let [r, g, b] = settings.accent;
    for (kind, dark) in [(egui::Theme::Dark, true), (egui::Theme::Light, false)] {
        ctx.set_visuals_of(kind, visuals(dark, Color32::from_rgb(r, g, b)));
        ctx.style_mut_of(kind, |style| {
            style.spacing.item_spacing = egui::vec2(8.0, 4.0);
            style.spacing.button_padding = egui::vec2(8.0, 4.0);
            style.spacing.interact_size.y = 24.0;
            style.spacing.menu_margin = egui::Margin::same(8);
            style.spacing.window_margin = egui::Margin::same(12);
            for (text, size) in [(TextStyle::Body, 13.5), (TextStyle::Button, 13.5), (TextStyle::Small, 11.0)] {
                style.text_styles.insert(text, FontId::proportional(size));
            }
            style.text_styles.insert(TextStyle::Heading, FontId::proportional(18.0));
            style.text_styles.insert(TextStyle::Monospace, FontId::monospace(12.0));
        });
    }
}

/// Цвет между двумя: `share` = 0 — первый, 1 — второй.
fn mix(from: Color32, to: Color32, share: f32) -> Color32 {
    let part = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * share).round() as u8;
    Color32::from_rgb(part(from.r(), to.r()), part(from.g(), to.g()), part(from.b(), to.b()))
}

fn visuals(dark: bool, accent: Color32) -> egui::Visuals {
    let mut v = if dark { egui::Visuals::dark() } else { egui::Visuals::light() };
    let rgb = Color32::from_rgb;
    let (panel, sunk, idle, hover, line, text, weak) = if dark {
        (rgb(21, 24, 29), rgb(15, 17, 20), rgb(32, 37, 44), rgb(44, 51, 61), rgb(37, 42, 50), rgb(222, 226, 231), rgb(154, 163, 173))
    } else {
        (rgb(246, 247, 249), Color32::WHITE, rgb(229, 232, 237), rgb(213, 218, 226), rgb(218, 222, 229), rgb(28, 32, 38), rgb(88, 96, 107))
    };
    v.panel_fill = panel;
    v.window_fill = panel;
    v.window_stroke = Stroke::new(1.0, hover);
    v.extreme_bg_color = sunk;
    v.text_edit_bg_color = Some(sunk);
    v.faint_bg_color = mix(panel, idle, 0.45);
    v.weak_text_color = Some(weak);
    v.selection.bg_fill = mix(panel, accent, if dark { 0.34 } else { 0.28 });
    v.selection.stroke = Stroke::new(1.0, if dark { Color32::WHITE } else { text });
    v.hyperlink_color = if dark { mix(accent, Color32::WHITE, 0.25) } else { mix(accent, Color32::BLACK, 0.2) };
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, line);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, text);
    for (state, fill) in
        [(&mut v.widgets.inactive, idle), (&mut v.widgets.hovered, hover), (&mut v.widgets.active, hover), (&mut v.widgets.open, hover)]
    {
        state.weak_bg_fill = fill;
        state.bg_fill = fill;
        state.corner_radius = CornerRadius::same(5);
        state.expansion = 0.0;
    }
    v.widgets.inactive.fg_stroke = Stroke::new(1.0, text);
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, mix(hover, accent, 0.6));
    v.widgets.active.bg_stroke = Stroke::new(1.0, accent);
    v.window_corner_radius = CornerRadius::same(10);
    v.menu_corner_radius = CornerRadius::same(8);
    v
}

/// Главный цвет нынешней темы.
pub fn accent(ui: &egui::Ui) -> Color32 {
    ui.visuals().widgets.active.bg_stroke.color
}

/// Рамка того, что лежит поверх 3D-вида.
pub fn overlay(ui: &egui::Ui) -> egui::Frame {
    let v = ui.visuals();
    let [r, g, b, _] = v.panel_fill.to_array();
    egui::Frame::new()
        .fill(Color32::from_rgba_unmultiplied(r, g, b, 225))
        .stroke(v.widgets.noninteractive.bg_stroke)
        .corner_radius(8.0)
        .inner_margin(4.0)
}

/// Мелкая приглушённая подпись над группой.
pub fn caption(text: &str) -> RichText {
    RichText::new(text.to_uppercase()).small().weak()
}

/// Фон 3D-вида под тему.
pub fn view_background(dark: bool) -> [f32; 3] {
    if dark { [0.105, 0.118, 0.142] } else { [0.76, 0.78, 0.81] }
}
