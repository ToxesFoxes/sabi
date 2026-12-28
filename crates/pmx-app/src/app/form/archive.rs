//! Окно «Архив»: отложенные копии модели и вид выбранной. Пока оно открыто, остальное ждёт.

use std::time::SystemTime;

use super::super::legacy::{menu_row, split, titled};
use super::*;

const SIZE: egui::Vec2 = vec2(544.0, 376.0);

#[derive(Clone, Copy, PartialEq)]
enum Deed {
    Choose(usize, egui::Modifiers),
    Clear,
    Join,
    Swap,
    Up,
    Down,
    Remove,
    Cancel,
}

impl App {
    /// Вид выбранной копии: только камера и показ, без костей и точек.
    fn archive_view(&self) -> App {
        let mut child = App::blank(self.gpu.clone(), Launch::default(), self.settings.clone());
        child.settings.recent.clear();
        (child.settings.habits.archive_auto, child.settings.habits.keep_anchors) = (false, false);
        child.enter_look();
        (child.show_bones, child.view.gizmo) = (false, false);
        child.view.kinds = [false; 5];
        child.settings.show_view_tools = true;
        let show = child.settings.show_mut();
        (show.points, show.marks, show.old.faces) = (false, false, false);
        child
    }

    pub(in crate::app) fn archive_ui(&mut self, ctx: &egui::Context) {
        let mut view = self.classic.view.take().unwrap_or_else(|| Box::new(self.archive_view()));
        let state = &mut self.classic;
        let count = state.archive.len();
        state.picked.retain(|n| *n < count);
        // Показать копию, выбранную в списке; пустой список — пустой вид.
        let now = state.archive.get(state.chosen).map(|kept| (kept.at, state.chosen));
        if state.viewed != now {
            state.viewed = now;
            view.model = None;
            if let Some(kept) = state.archive.get(state.chosen) {
                view.install_new(kept.pmx.clone(), kept.source.clone());
            }
        }
        let waiting = !self.messages.is_empty();
        let reveal = std::mem::take(&mut self.classic.reveal);
        let state = &self.classic;
        let (mut open, mut deeds, mut dropped, mut look) = (true, Vec::new(), Vec::new(), false);
        sabi_ui::classic::set_mark(ctx, 3);
        let frame = tool::plain_frame(ctx);
        crate::pane::Window::new(t!("Архив")).frame(frame).open(&mut open).collapsible(false).resizable(true).default_size(SIZE).show(
            ctx,
            |ui| {
                let ctx = ui.ctx().clone();
                let place = ui.available_rect_before_wrap();
                let size = place.size().max(vec2(400.0, 220.0));
                let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
                let grown = size - SIZE;
                tool::fields(ui, rect.min, |f| {
                    f.menus(size.x, |ui| {
                        let (name, key) = split("Правка|E");
                        let shown = ui.menu_button(titled(name, key, Color32::BLACK), |ui| {
                            ui.spacing_mut().item_spacing.y = 0.0;
                            for (label, deed) in
                                [("Очистить список|I", Deed::Clear), ("", Deed::Cancel), ("Добавить к модели|S", Deed::Join)]
                            {
                                if label.is_empty() {
                                    ui.separator();
                                } else if menu_row(ui, label, "", None, true).clicked() {
                                    ui.close();
                                    deeds.push(deed);
                                }
                            }
                        });
                        let told = t!("Архив: {}", name);
                        shown.response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, told.as_str()));
                    });
                    let rows = Rows {
                        count,
                        text: &|n| {
                            let kept = &state.archive[n];
                            format!("{} | {}", crate::clock::time_of(kept.at), kept.pmx.info.name)
                        },
                        chosen: &|n| state.picked.contains(&n),
                        main: (state.chosen < count).then_some(state.chosen),
                        reveal,
                        marked: None,
                        checks: None,
                        colors: None,
                        many: state.picked.len() > 1,
                    };
                    let one = state.picked.len() < 2;
                    let mut menu = |ui: &mut Ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        for (label, keys, on, deed) in [
                            ("Выше|U", "Ctrl+Up", one && state.chosen > 0, Deed::Up),
                            ("Ниже|D", "Ctrl+Down", one && state.chosen + 1 < count, Deed::Down),
                            ("", "", true, Deed::Cancel),
                            ("Удалить|R", "Delete", true, Deed::Remove),
                        ] {
                            if label.is_empty() {
                                ui.separator();
                            } else if menu_row(ui, label, keys, None, on).clicked() {
                                ui.close();
                                deeds.push(deed);
                            }
                        }
                    };
                    let list = Rect::from_min_size(rect.min + vec2(353.0 + grown.x, 29.0), vec2(191.0, 292.0 + grown.y));
                    if let Some((n, keys)) = f.c.list(t!("Архив"), list, &rows, Some(&mut menu)) {
                        deeds.push(Deed::Choose(n, keys));
                    }
                    if f.press(376.0 + grown.x, 341.0 + grown.y, 75.0, 23.0, t!("Заменить")) {
                        deeds.push(Deed::Swap);
                    }
                    if f.press(457.0 + grown.x, 341.0 + grown.y, 75.0, 23.0, t!("Отмена")) {
                        deeds.push(Deed::Cancel);
                    }
                });
                let pane = Rect::from_min_size(rect.min + vec2(0.0, 29.0), vec2(352.0 + grown.x, 347.0 + grown.y));
                ui.painter().rect_stroke(pane, 0.0, Stroke::new(1.0, Color32::from_gray(100)), StrokeKind::Inside);
                let mut inner = ui.new_child(egui::UiBuilder::new().id_salt("вид архива").max_rect(pane.shrink(1.0)));
                inner.set_clip_rect(pane.shrink(1.0));
                view.sync_model(&ctx);
                view.update_points();
                view.viewport_ui(&mut inner);
                look = ui.rect_contains_pointer(pane) && ui.input(|i| i.pointer.button_double_clicked(egui::PointerButton::Primary));
                if waiting || ctx.text_edit_focused() || egui::Popup::is_any_open(&ctx) {
                    return;
                }
                let pressed = |keys: &str| {
                    let parsed = super::super::commands::parse_keys(keys);
                    parsed.is_some_and(|(modifiers, key)| super::super::screen::pressed(&ctx, modifiers, key))
                };
                for (keys, deed) in [("Ctrl+Up", Deed::Up), ("Ctrl+Down", Deed::Down), ("Delete", Deed::Remove), ("Escape", Deed::Cancel)] {
                    if pressed(keys) {
                        deeds.push(deed);
                    }
                }
                dropped = ctx.input_mut(|i| std::mem::take(&mut i.raw.dropped_files)).iter().map(|f| f.path().to_owned()).collect();
            },
        );
        if look {
            view.run_command("Параметры отображения…", ctx);
        }
        view.dialogs_ui(ctx, egui::ViewportId::ROOT);
        sabi_ui::classic::set_mark(ctx, 0);
        self.classic.view = Some(view);
        for path in dropped {
            if is_pmx(&path)
                && let Ok(opened) = mmd_format::open_model(&path)
            {
                self.classic.archive.push(crate::app::classic::Archived {
                    pmx: opened.pmx,
                    source: path.clone(),
                    path: Some(path),
                    at: SystemTime::now(),
                });
                self.show_archive();
            }
        }
        deeds.into_iter().for_each(|deed| self.archive_do(deed, ctx));
        if !open {
            self.close_archive();
        }
    }

    fn close_archive(&mut self) {
        (self.classic.archive_open, self.classic.view, self.classic.viewed) = (false, None, None);
    }

    fn archive_do(&mut self, deed: Deed, ctx: &egui::Context) {
        let state = &mut self.classic;
        let (at, count) = (state.chosen, state.archive.len());
        match deed {
            Deed::Choose(n, keys) => {
                if keys.shift {
                    state.picked = (at.min(n)..=at.max(n)).collect();
                } else if keys.command {
                    if !state.picked.remove(&n) {
                        state.picked.insert(n);
                    }
                } else {
                    state.picked = [n].into();
                }
                state.chosen = n;
            }
            Deed::Up | Deed::Down => {
                let to = if deed == Deed::Up { at.checked_sub(1) } else { Some(at + 1).filter(|n| *n < count) };
                if let Some(to) = to.filter(|_| at < count && state.picked.len() < 2) {
                    state.archive.swap(at, to);
                    (state.chosen, state.picked, state.reveal) = (to, [to].into(), true);
                    state.viewed = state.viewed.map(|(time, _)| (time, to));
                }
            }
            Deed::Remove if at < count => self.confirm(t!("Удалить?"), ctx, |app, _| {
                let state = &mut app.classic;
                let mut n = 0..;
                let picked = std::mem::take(&mut state.picked);
                state.archive.retain(|_| !n.next().is_some_and(|n| picked.contains(&n)));
                app.show_archive();
            }),
            Deed::Clear => self.confirm(t!("Очистить список?"), ctx, |app, _| {
                app.classic.archive.clear();
                app.show_archive();
            }),
            Deed::Join if at < count => {
                self.confirm(t!("Добавить выбранное к открытой модели?"), ctx, move |app, _| {
                    app.close_archive();
                    app.archive_take(at, true);
                })
            }
            Deed::Swap => {
                self.close_archive();
                if at < count {
                    self.archive_take(at, false);
                }
            }
            Deed::Cancel => self.close_archive(),
            _ => {}
        }
    }
}

fn is_pmx(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("pmx"))
}
