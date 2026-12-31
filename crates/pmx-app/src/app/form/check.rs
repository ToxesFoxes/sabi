//! Окно «Проверка состояния PMX»: отчёт о модели текстом, как в PMX Editor.

use super::tool::stretch_as;
use super::*;
use crate::app::legacy::menu_row;

#[derive(Default)]
pub(in crate::app) struct Check {
    pub shown: bool,
    /// Отчёт готов: он собирается при открытии и по кнопкам, а не за каждой правкой.
    ready: bool,
    text: String,
    /// Который раз проверяют: ответы плагинов на прежнюю проверку уже не нужны.
    turn: u32,
    /// Что добавили плагины: каким фильтром прячется и текст.
    added: Vec<(usize, String)>,
    /// Спрятанные строки: ○, △, ×.
    hidden: [bool; 3],
    /// Фон текста.
    back: Option<[u8; 3]>,
    menu: Option<egui::Pos2>,
}

const SIGNS: [&str; 3] = ["○", "△", "×"];

impl Check {
    /// Плагин ответил на проверку под номером `turn`.
    pub(in crate::app) fn add(&mut self, turn: &str, filter: &str, text: &str) {
        if let (true, Ok(filter @ 0..=2)) = (turn == self.turn.to_string(), filter.parse()) {
            self.added.push((filter, text.to_owned()));
        }
    }

    /// Отчёт вместе со словами плагинов.
    fn whole(&self) -> String {
        let added: Vec<&str> = self.added.iter().filter(|(n, _)| !self.hidden[*n]).map(|(_, text)| text.as_str()).collect();
        if added.is_empty() {
            return self.text.clone();
        }
        format!("{}\n====================\n■ {}\n{}\n", self.text, t!("Дополнительная проверка"), added.join("\n"))
    }
}

impl App {
    /// Проверить модель, какая она сейчас.
    fn check_now(&mut self) {
        let Some(model) = &self.model else { return };
        let folder = model.doc.path().unwrap_or(&model.source).parent().unwrap_or(Path::new(""));
        let exists = |path: &str| folder.join(path.replace('\\', "/")).is_file();
        let check = &mut self.form.check;
        check.text = pmx_doc::report::report(model.doc.pmx(), &exists, check.hidden.map(|h| !h), &crate::i18n::tr);
        check.ready = true;
        check.turn += 1;
        check.added.clear();
        let turn = check.turn.to_string();
        self.ask_checkers(&turn);
    }

    pub(in crate::app) fn check_ui(&mut self, ctx: &egui::Context) {
        if !self.form.check.shown || self.model.is_none() {
            self.form.check.ready = false;
            return;
        }
        if !self.form.check.ready {
            self.check_now();
        }
        let state = &mut self.form.check;
        let text = state.whole();
        let (mut open, mut close, mut again) = (true, false, false);
        let sizes = (vec2(554.0, 511.0), vec2(454.0, 411.0));
        stretch_as(
            ctx,
            "Проверка состояния PMX",
            t!("Проверка состояния PMX"),
            sizes,
            None,
            &mut open,
            |f, size| {
                let rect = f.at(12.0, 12.0, size.x - 24.0, size.y - 53.0);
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
                again = f.press(21.0, size.y - 35.0, 75.0, 23.0, t!("Проверить"));
                f.label(97.0, size.y - 30.0, 48.0, t!("Фильтр:"));
                for (n, sign) in SIGNS.into_iter().enumerate() {
                    if f.toggle(146.0 + 33.0 * n as f32, size.y - 37.0, 32.0, 25.0, sign, !state.hidden[n]) {
                        state.hidden[n] ^= true;
                        again = true;
                    }
                }
                close = f.press(size.x - 87.0, size.y - 35.0, 75.0, 23.0, "OK");
            },
        );
        state.shown = open && !close;
        if again {
            self.check_now();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plugins_add_their_words_under_the_same_filters() {
        let mut check = Check { text: "отчёт\n".into(), turn: 2, ..Check::default() };
        assert_eq!(check.whole(), "отчёт\n");
        check.add("1", "2", "ответ на прошлую проверку");
        check.add("2", "0", "○ хорошо");
        check.add("2", "2", "× плохо");
        check.add("2", "7", "такого фильтра нет");
        let plate = "отчёт\n\n====================\n■ Дополнительная проверка\n";
        assert_eq!(check.whole(), format!("{plate}○ хорошо\n× плохо\n"));
        check.hidden[0] = true;
        assert_eq!(check.whole(), format!("{plate}× плохо\n"));
        check.hidden[2] = true;
        assert_eq!(check.whole(), "отчёт\n");
    }
}
