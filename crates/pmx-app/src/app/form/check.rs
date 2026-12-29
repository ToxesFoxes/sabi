//! Окно «Проверка PMX»: замечания к модели текстом, как в PMX Editor.

use super::tool::tool;
use super::*;
use crate::app::legacy::menu_row;

#[derive(Default)]
pub(in crate::app) struct Check {
    pub shown: bool,
    /// Спрятанные виды замечаний: ○, △, ×.
    hidden: [bool; 3],
    /// Фон текста.
    back: Option<[u8; 3]>,
    menu: Option<egui::Pos2>,
}

const SIGNS: [(&str, Severity); 3] = [("○", Severity::Info), ("△", Severity::Warning), ("×", Severity::Error)];

impl App {
    pub(in crate::app) fn check_ui(&mut self, ctx: &egui::Context) {
        let Some(model) = self.model.as_ref().filter(|_| self.form.check.shown) else { return };
        let state = &mut self.form.check;
        let mut text = String::new();
        for (n, (sign, severity)) in SIGNS.into_iter().enumerate() {
            for issue in model.issues.iter().filter(|i| i.severity == severity && !state.hidden[n]) {
                text.push_str(&format!("{sign} {}\n", crate::i18n::dynamic(&issue.message)));
            }
        }
        let (mut open, mut close) = (true, false);
        tool(ctx, t!("Состояние"), vec2(454.0, 411.0), &mut open, |f| {
            let rect = f.at(12.0, 12.0, 430.0, 358.0);
            let mut back = state.back.unwrap_or([240; 3]);
            f.sheet = Some(Color32::from_rgb(back[0], back[1], back[2]));
            f.area(t!("Замечания"), rect, &text);
            f.sheet = None;
            // Меню стоит поверх текста, но не мешает его выделять.
            let ui = &mut *f.c.ui;
            if ui.rect_contains_pointer(rect) && ui.input(|i| i.pointer.secondary_clicked()) {
                state.menu = ui.input(|i| i.pointer.interact_pos());
            }
            if let Some(at) = state.menu {
                let mut shown = true;
                egui::Popup::new(egui::Id::unique("меню состояния"), ui.ctx().clone(), at, ui.layer_id())
                    .kind(egui::PopupKind::Menu)
                    .open_bool(&mut shown)
                    .show(|ui| {
                        let mut row = menu_row(ui, "Цвет фона…|B", "", None, true);
                        let asked = row.clicked();
                        sabi_ui::color::choose(&mut row, &mut back);
                        if row.changed() {
                            state.back = Some(back);
                        }
                        // Окно системы уже ответило.
                        if asked && sabi_ui::color::system_window() {
                            ui.close();
                        }
                    });
                if !shown {
                    state.menu = None;
                }
            }
            f.label(97.0, 381.0, 46.0, t!("Фильтр:"));
            for (n, (sign, _)) in SIGNS.into_iter().enumerate() {
                if f.toggle(146.0 + 33.0 * n as f32, 374.0, 32.0, 25.0, sign, !state.hidden[n]) {
                    state.hidden[n] ^= true;
                }
            }
            close = f.press(367.0, 376.0, 75.0, 23.0, "OK");
        });
        state.shown = open && !close;
    }
}
