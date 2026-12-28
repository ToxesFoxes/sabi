//! Окно «Проверка PMX»: замечания к модели текстом, как в PMX Editor.

use super::tool::tool;
use super::*;

#[derive(Default)]
pub(in crate::app) struct Check {
    pub shown: bool,
    /// Спрятанные виды замечаний: ○, △, ×.
    hidden: [bool; 3],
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
            f.area(t!("Замечания"), f.at(12.0, 12.0, 430.0, 358.0), &text);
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
