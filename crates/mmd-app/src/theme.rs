//! Шрифты и цвета обоих видов.

use eframe::egui::{self, Color32, FontFamily, FontId};
pub use sabi_ui::theme::{accent, fonts};

use crate::settings::{Look, Settings};

/// Шрифт кнопок и подписей MMD.
pub fn classic(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("classic".into()))
}
/// Надписи отдельных окон MMD.
pub fn dialog(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("dialog".into()))
}
pub fn classic_bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("classic bold".into()))
}
/// Заголовки панелей и имена на шкале.
pub fn gothic(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("gothic".into()))
}

/// Имена на шкале и слова под картинкой.
pub fn names(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("names".into()))
}
pub fn serif(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("serif".into()))
}

/// Жирная надпись японским шрифтом. Жирного начертания у него нет: Windows печатает
/// каждую букву дважды со сдвигом в точку, и строка становится шире.
pub fn bold(painter: &egui::Painter, at: egui::Pos2, align: egui::Align2, text: &str, size: f32, color: Color32) {
    if russian(text) {
        painter.text(at, align, text, bold_font(text, size), color);
        return;
    }
    let format = egui::TextFormat { font_id: names(size), color, extra_letter_spacing: 1.0, ..Default::default() };
    let galley = painter.layout_job(egui::text::LayoutJob::single_section(text.to_owned(), format));
    let place = align.anchor_size(at, galley.size()).min;
    painter.galley(place, galley.clone(), color);
    painter.galley(place + egui::vec2(0.8, 0.0), galley, color);
}

/// В японских шрифтах русские буквы шириной с иероглиф, и слова разъезжаются.
fn russian(text: &str) -> bool {
    text.chars().any(|c| ('\u{400}'..'\u{500}').contains(&c))
}

/// Шрифт жирной надписи для этого текста.
pub fn bold_font(text: &str, size: f32) -> FontId {
    if russian(text) { classic_bold(size - 1.0) } else { names(size) }
}

/// Шрифт заголовка для этого текста.
pub fn title(text: &str, size: f32) -> FontId {
    if russian(text) { classic(size) } else { gothic(size) }
}

/// Окна и меню поверх главного окна. Прежний вид — светлые окна Windows, новый — как у редактора Sabi.
pub fn apply(ctx: &egui::Context, settings: &Settings) {
    let legacy = settings.look == Look::Legacy;
    ctx.set_theme(if settings.dark && !legacy { egui::ThemePreference::Dark } else { egui::ThemePreference::Light });
    ctx.set_zoom_factor(settings.scale);
    let [r, g, b] = settings.accent;
    sabi_ui::theme::apply(ctx, legacy, Color32::from_rgb(r, g, b));
}
