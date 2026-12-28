//! Внешний вид: цвета, отступы, скругления для тёмной и светлой темы.
//!
//! Уровни отличаются оттенком фона, а не рамками: пол, панель, поле, строка
//! под указателем. Главный цвет один, его выбирает человек.

use eframe::egui::{self, Color32, RichText};
pub use sabi_ui::theme::{accent, fonts};

use crate::settings::{Layout, Settings, Theme};

/// Главные цвета на выбор: синий, рыжий, фиолетовый, зелёный, бирюзовый.
pub const ACCENTS: [[u8; 3]; 5] = [[61, 123, 255], [232, 133, 59], [139, 108, 255], [63, 182, 139], [57, 162, 178]];

pub fn apply(ctx: &egui::Context, settings: &Settings) {
    // Старый редактор — обычные светлые окна Windows, какой бы ни была тема нового вида.
    let classic = settings.layout == Layout::Legacy;
    ctx.set_theme(match settings.theme {
        _ if classic => egui::ThemePreference::Light,
        Theme::Dark => egui::ThemePreference::Dark,
        Theme::Light => egui::ThemePreference::Light,
        Theme::System => egui::ThemePreference::System,
    });
    ctx.set_zoom_factor(settings.scale);
    let [r, g, b] = settings.accent;
    sabi_ui::theme::apply(ctx, classic, Color32::from_rgb(r, g, b));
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

/// Фон 3D-вида: свой, а если он не задан — под вид и тему программы.
pub fn view_background(settings: &Settings, dark: bool) -> [f32; 3] {
    settings.display.background.unwrap_or(match (settings.layout, dark) {
        (Layout::Legacy, _) => [1.0; 3],
        (Layout::New, true) => [0.105, 0.118, 0.142],
        (Layout::New, false) => [0.76, 0.78, 0.81],
    })
}
