//! Шрифты и цвета обоих видов.

use std::sync::Arc;

use eframe::egui::{self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Stroke, TextStyle};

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

/// Взять шрифты MMD из самой Windows. Чего нет — заменяют обычные.
pub fn fonts(ctx: &egui::Context) {
    let mut all = FontDefinitions::default();
    let folder = std::env::var_os("WINDIR").map(|w| std::path::PathBuf::from(w).join("Fonts"));
    let mut load = |name: &str, file: &str, index: u32| {
        let data = folder.as_ref().and_then(|f| std::fs::read(f.join(file)).ok());
        if let Some(data) = &data {
            let mut font = FontData::from_owned(data.clone());
            font.index = index;
            all.font_data.insert(name.into(), Arc::new(font));
        }
        data.is_some()
    };
    let have: Vec<(&str, bool)> = [
        ("tahoma", "tahoma.ttf", 0),
        ("tahoma bold", "tahomabd.ttf", 0),
        ("ms gothic", "msgothic.ttc", 1),
        ("ms pgothic", "msgothic.ttc", 2),
        ("cambria", "cambriab.ttf", 0),
        ("arial", "arial.ttf", 0),
    ]
    .map(|(name, file, index)| (name, load(name, file, index)))
    .to_vec();
    let has = |name: &str| have.iter().any(|(n, ok)| *n == name && *ok);
    let usual = all.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    for (family, wanted) in [
        ("classic", ["tahoma", "ms gothic"]),
        ("classic bold", ["tahoma bold", "ms gothic"]),
        ("gothic", ["ms gothic", "tahoma"]),
        ("names", ["ms pgothic", "tahoma bold"]),
        ("serif", ["cambria", "tahoma bold"]),
        ("dialog", ["arial", "ms gothic"]),
    ] {
        let list = wanted.iter().filter(|n| has(n)).map(|n| (*n).to_owned()).chain(usual.iter().cloned()).collect();
        all.families.insert(FontFamily::Name(family.into()), list);
    }
    ctx.set_fonts(all);
}

fn mix(from: Color32, to: Color32, share: f32) -> Color32 {
    let part = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * share).round() as u8;
    Color32::from_rgb(part(from.r(), to.r()), part(from.g(), to.g()), part(from.b(), to.b()))
}

/// Окна и меню поверх главного окна. Прежний вид — светлые окна Windows, новый — как у редактора Sabi.
pub fn apply(ctx: &egui::Context, settings: &Settings) {
    let legacy = settings.look == Look::Legacy;
    let dark = settings.dark && !legacy;
    ctx.set_theme(if dark { egui::ThemePreference::Dark } else { egui::ThemePreference::Light });
    ctx.set_zoom_factor(settings.scale);
    let [r, g, b] = settings.accent;
    let accent = if legacy { Color32::from_rgb(0, 103, 192) } else { Color32::from_rgb(r, g, b) };
    for (kind, dark) in [(egui::Theme::Dark, true), (egui::Theme::Light, false)] {
        ctx.set_visuals_of(kind, visuals(dark, legacy, accent));
        ctx.style_mut_of(kind, |style| {
            style.spacing.item_spacing = egui::vec2(8.0, if legacy { 3.0 } else { 4.0 });
            style.spacing.button_padding = egui::vec2(8.0, if legacy { 2.0 } else { 4.0 });
            style.spacing.interact_size.y = if legacy { 21.0 } else { 24.0 };
            style.spacing.menu_margin = egui::Margin::same(if legacy { 3 } else { 8 });
            style.spacing.window_margin = egui::Margin::same(12);
            let (family, body) = if legacy { (FontFamily::Name("classic".into()), 12.0) } else { (FontFamily::Proportional, 13.5) };
            for (text, size) in [(TextStyle::Body, body), (TextStyle::Button, body), (TextStyle::Small, 11.0)] {
                style.text_styles.insert(text, FontId::new(size, family.clone()));
            }
            style.text_styles.insert(TextStyle::Heading, FontId::new(if legacy { 14.0 } else { 18.0 }, family));
            style.text_styles.insert(TextStyle::Monospace, FontId::monospace(12.0));
        });
    }
}

fn visuals(dark: bool, legacy: bool, accent: Color32) -> egui::Visuals {
    let mut v = if dark { egui::Visuals::dark() } else { egui::Visuals::light() };
    let rgb = Color32::from_rgb;
    let (panel, sunk, idle, hover, line, text, weak) = if legacy {
        (rgb(240, 240, 240), Color32::WHITE, rgb(253, 253, 253), rgb(224, 238, 249), rgb(208, 208, 208), Color32::BLACK, rgb(110, 110, 110))
    } else if dark {
        (rgb(21, 24, 29), rgb(15, 17, 20), rgb(32, 37, 44), rgb(44, 51, 61), rgb(37, 42, 50), rgb(222, 226, 231), rgb(154, 163, 173))
    } else {
        (rgb(246, 247, 249), Color32::WHITE, rgb(229, 232, 237), rgb(213, 218, 226), rgb(218, 222, 229), rgb(28, 32, 38), rgb(88, 96, 107))
    };
    v.panel_fill = panel;
    v.window_fill = panel;
    v.window_stroke = Stroke::new(1.0, if legacy { rgb(160, 160, 160) } else { hover });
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
        // Ею закрашены флажки и дорожки ползунков: они должны быть видны на панели.
        state.bg_fill = if legacy { fill } else { mix(fill, text, 0.16) };
        state.corner_radius = CornerRadius::same(if legacy { 4 } else { 5 });
        state.expansion = 0.0;
    }
    v.widgets.inactive.fg_stroke = Stroke::new(1.0, text);
    // Этим же цветом egui пишет выделенный жирный текст.
    v.widgets.active.fg_stroke = Stroke::new(1.0, if dark { Color32::WHITE } else { text });
    if legacy {
        v.widgets.inactive.bg_stroke = Stroke::new(1.0, line);
    }
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, mix(hover, accent, 0.6));
    v.widgets.active.bg_stroke = Stroke::new(1.0, accent);
    v.window_corner_radius = CornerRadius::same(if legacy { 6 } else { 10 });
    v.menu_corner_radius = CornerRadius::same(if legacy { 4 } else { 8 });
    v
}

pub fn accent(ui: &egui::Ui) -> Color32 {
    ui.visuals().widgets.active.bg_stroke.color
}
