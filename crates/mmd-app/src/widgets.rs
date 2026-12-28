//! Элементы прежнего вида с цветами и шрифтами MMD.

use eframe::egui::{Pos2, Ui};
pub use sabi_ui::classic::{fit, shade};

use crate::colors::Colors;
use crate::theme;

pub type Classic<'a> = sabi_ui::classic::Classic<'a, Colors>;

pub fn classic(ui: &mut Ui, origin: Pos2, colors: Colors) -> Classic<'_> {
    Classic::new(ui, origin, colors.text(), theme::title, colors)
}
