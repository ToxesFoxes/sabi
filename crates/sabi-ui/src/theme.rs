//! Шрифты и цвета, общие для Sabi и Sabi Dance: новый вид и окна Windows для прежнего.

use std::sync::Arc;

use egui::{self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Stroke, TextStyle};

/// Взять шрифты прежних программ из самой Windows. Чего нет — заменяют обычные.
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

/// Цвет между двумя: `share` = 0 — первый, 1 — второй.
pub fn mix(from: Color32, to: Color32, share: f32) -> Color32 {
    let part = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * share).round() as u8;
    Color32::from_rgb(part(from.r(), to.r()), part(from.g(), to.g()), part(from.b(), to.b()))
}

/// Цвета и отступы обеих тем. `classic` — светлые окна Windows, как у прежних программ; главный цвет у них свой.
pub fn apply(ctx: &egui::Context, classic: bool, accent: Color32) {
    let accent = if classic { Color32::from_rgb(0, 103, 192) } else { accent };
    for (kind, dark) in [(egui::Theme::Dark, true), (egui::Theme::Light, false)] {
        ctx.set_visuals_of(kind, visuals(dark && !classic, classic, accent));
        ctx.style_mut_of(kind, |style| {
            style.spacing.item_spacing = egui::vec2(8.0, if classic { 3.0 } else { 4.0 });
            style.spacing.button_padding = egui::vec2(8.0, if classic { 2.0 } else { 4.0 });
            style.spacing.interact_size.y = if classic { 21.0 } else { 24.0 };
            style.spacing.menu_margin = egui::Margin::same(if classic { 3 } else { 8 });
            style.spacing.window_margin = egui::Margin::same(12);
            let (family, body) = if classic { (FontFamily::Name("classic".into()), 12.0) } else { (FontFamily::Proportional, 13.5) };
            for (text, size) in [(TextStyle::Body, body), (TextStyle::Button, body), (TextStyle::Small, 11.0)] {
                style.text_styles.insert(text, FontId::new(size, family.clone()));
            }
            style.text_styles.insert(TextStyle::Heading, FontId::new(if classic { 14.0 } else { 18.0 }, family));
            style.text_styles.insert(TextStyle::Monospace, FontId::monospace(12.0));
        });
    }
}

fn visuals(dark: bool, classic: bool, accent: Color32) -> egui::Visuals {
    let mut v = if dark { egui::Visuals::dark() } else { egui::Visuals::light() };
    let rgb = Color32::from_rgb;
    let (panel, sunk, idle, hover, line, text, weak) = if classic {
        (rgb(240, 240, 240), Color32::WHITE, rgb(253, 253, 253), rgb(224, 238, 249), rgb(208, 208, 208), Color32::BLACK, rgb(110, 110, 110))
    } else if dark {
        (rgb(21, 24, 29), rgb(15, 17, 20), rgb(32, 37, 44), rgb(44, 51, 61), rgb(37, 42, 50), rgb(222, 226, 231), rgb(154, 163, 173))
    } else {
        (rgb(246, 247, 249), Color32::WHITE, rgb(229, 232, 237), rgb(213, 218, 226), rgb(218, 222, 229), rgb(28, 32, 38), rgb(88, 96, 107))
    };
    v.panel_fill = panel;
    v.window_fill = panel;
    v.window_stroke = Stroke::new(1.0, if classic { rgb(160, 160, 160) } else { hover });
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
        state.bg_fill = if classic { fill } else { mix(fill, text, 0.16) };
        state.corner_radius = CornerRadius::same(if classic { 4 } else { 5 });
        state.expansion = 0.0;
    }
    v.widgets.inactive.fg_stroke = Stroke::new(1.0, text);
    // Этим же цветом egui пишет выделенный жирный текст.
    v.widgets.active.fg_stroke = Stroke::new(1.0, if dark { Color32::WHITE } else { text });
    if classic {
        v.widgets.inactive.bg_stroke = Stroke::new(1.0, line);
    }
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, mix(hover, accent, 0.6));
    v.widgets.active.bg_stroke = Stroke::new(1.0, accent);
    v.window_corner_radius = CornerRadius::same(if classic { 6 } else { 10 });
    v.menu_corner_radius = CornerRadius::same(if classic { 4 } else { 8 });
    v
}

/// Главный цвет нынешней темы.
pub fn accent(ui: &egui::Ui) -> Color32 {
    ui.visuals().widgets.active.bg_stroke.color
}
