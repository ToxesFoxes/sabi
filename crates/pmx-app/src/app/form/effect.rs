//! «Параметры эффекта» прежнего вида: один эффект на всю модель и файлы настроек `fx.xml`.

use super::super::effects::FxInfo;
use super::super::legacy::{menu_row, split, titled};
use super::*;

const SIZE: egui::Vec2 = vec2(448.0, 106.0);
const WIDEST: f32 = 1064.0;

/// Первая строка списка: без файла модель рисуется как в MMD.
const STANDARD: &str = "[デフォルトエフェクト]";

#[derive(Clone, Copy, PartialEq)]
enum Deed {
    Browse,
    Load,
    SaveAs,
    SaveDefault,
    Done,
    Cancel,
}

impl App {
    pub(in crate::app) fn old_effects(&mut self, ctx: &egui::Context) {
        self.watch_old_effect(ctx);
        self.light_effects(ctx);
        let fx = &mut self.effects.fx;
        if fx.before.is_none() {
            return;
        }
        let waiting = !self.messages.is_empty() || self.error.is_some();
        let (mut open, mut deeds, mut dropped) = (true, Vec::new(), None);
        tool::widen(ctx, t!("Параметры эффекта"), SIZE, Some(WIDEST), &mut open, |f, width| {
            let wide = width - SIZE.x;
            f.menus(width, |ui| {
                let (name, key) = split("Файл|F");
                let shown = ui.menu_button(titled(name, key, Color32::BLACK), |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    for (label, deed) in [
                        ("Открыть...|O", Deed::Load),
                        ("Сохранить как...|A", Deed::SaveAs),
                        ("", Deed::Cancel),
                        ("Сохранить по умолчанию|S", Deed::SaveDefault),
                    ] {
                        if label.is_empty() {
                            ui.separator();
                        } else if menu_row(ui, label, "", None, true).clicked() {
                            ui.close();
                            deeds.push(deed);
                        }
                    }
                });
                let told = t!("Эффект: {}", name);
                shown.response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, told.as_str()));
            });
            f.label(12.0, 32.0, 109.0, t!("Эффект:"));
            let shown = fx.path.as_ref().map_or_else(|| STANDARD.to_owned(), |p| p.display().to_string());
            if let Some(typed) = f.line(t!("Файл эффекта"), 14.0, 47.0, 369.0 + wide, &shown) {
                // Есть ли такой файл, как и там, выяснится по OK.
                let typed = typed.trim();
                fx.choose(PathBuf::from(typed));
                fx.path = (typed != STANDARD).then(|| typed.into());
            }
            let arrow = f.at(382.0 + wide, 47.0, 20.0, 20.0);
            let button = f.c.button(arrow, "▾", false, true);
            button.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, t!("Известные эффекты")));
            egui::Popup::menu(&button).show(|ui| {
                ui.set_min_width(388.0);
                if ui.selectable_label(fx.path.is_none(), STANDARD).clicked() {
                    fx.path = None;
                    ui.close();
                }
                for own in &fx.known {
                    if ui.selectable_label(fx.path.as_ref() == Some(own), own.display().to_string()).clicked() {
                        fx.path = Some(own.clone());
                        ui.close();
                    }
                }
            });
            if f.press(408.0 + wide, 45.0, 28.0, 23.0, "...") {
                deeds.push(Deed::Browse);
            }
            if f.check(14.0, 77.0, 82.0, t!("Обновлять"), fx.watch) {
                fx.watch ^= true;
            }
            if f.check(99.0, 77.0, 180.0, t!("Рисование контура"), fx.edge) {
                fx.edge ^= true;
            }
            if f.press(311.0 + wide, 77.0, 60.0, 23.0, "OK") {
                deeds.push(Deed::Done);
            }
            if f.press(377.0 + wide, 77.0, 60.0, 23.0, t!("Отмена")) {
                deeds.push(Deed::Cancel);
            }
            if !waiting {
                dropped = f.c.ui.input_mut(|i| std::mem::take(&mut i.raw.dropped_files)).first().map(|d| d.path().to_owned());
            }
        });
        if !open {
            deeds.push(Deed::Cancel);
        }
        if let Some(path) = dropped {
            let is = |own: &str| path.extension().is_some_and(|e| e.eq_ignore_ascii_case(own));
            if is("fx") || is("cfx") {
                self.effects.fx.choose(path);
            } else if is("xml") {
                self.load_fx(&path);
            }
        }
        deeds.into_iter().for_each(|deed| self.effect_do(deed, ctx));
    }

    fn effect_do(&mut self, deed: Deed, ctx: &egui::Context) {
        let xml = |dialog: sabi_ui::files::FileDialog| {
            dialog.add_filter(t!("Файлы XML (*.xml)"), &["xml"]).add_filter(t!("Все файлы (*.*)"), &["*"])
        };
        match deed {
            Deed::Browse => {
                let mut dialog = self.dialog_here().add_filter(t!("Файлы FX (*.fx)"), &["fx"]).add_filter(t!("Все файлы (*.*)"), &["*"]);
                if let Some(now) = self.effects.fx.path.as_ref().filter(|p| p.is_file()) {
                    dialog = dialog.set_file_name(now.display().to_string());
                }
                if let Some(path) = dialog.pick_file() {
                    self.effects.fx.choose(path);
                }
            }
            Deed::Load => {
                if let Some(path) = xml(self.dialog_here()).pick_file() {
                    self.load_fx(&path);
                }
            }
            Deed::SaveAs => {
                if let Some(path) = xml(self.dialog_here()).save_file()
                    && let Err(e) = std::fs::write(&path, self.fx_info().to_xml())
                {
                    self.error = Some(t!("не удалось записать {}: {}", path.display(), e));
                }
            }
            Deed::SaveDefault => self.confirm(t!("Сохранить эти настройки как стандартные?"), ctx, |app, _| app.keep_effect()),
            Deed::Done => {
                self.effects.fx.before = None;
                self.apply_fx();
            }
            Deed::Cancel => {
                if let Some(before) = self.effects.fx.before.take() {
                    self.effects.fx.take(&before);
                    // Набранного прежде файла может и не быть.
                    self.effects.fx.path = before.path;
                }
            }
        }
    }

    /// Прочитать настройки эффекта из файла `.xml`.
    pub fn load_fx(&mut self, path: &Path) {
        match std::fs::read_to_string(path).ok().and_then(|text| FxInfo::from_xml(&text)) {
            Some(info) => self.effects.fx.take(&info),
            None => self.error = Some(t!("Не удалось прочитать {}", file_name(path))),
        }
    }

    /// Сборка эффекта: окошко, пока она идёт, и сообщение, если не вышла.
    fn watch_old_effect(&mut self, ctx: &egui::Context) {
        if !self.effects.on {
            return;
        }
        if let Some(message) = self.effects.failure() {
            self.refuse_effects();
            let log = crate::i18n::dynamic(&message);
            self.error = Some(t!("Не удалось включить рисование с эффектом.\n\n[Ошибка во время компиляции]\n{}", log));
        } else if self.effects.building() {
            ctx.set_cursor_icon(egui::CursorIcon::Wait);
            tool::status(ctx, t!("Подготовка эффекта..."), 204.0);
        }
    }
}
