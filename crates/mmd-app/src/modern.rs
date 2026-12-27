//! Новый вид.

use eframe::egui::Ui;

use crate::app::App;

pub fn show(app: &mut App, ui: &mut Ui) {
    crate::legacy::show(app, ui);
}
