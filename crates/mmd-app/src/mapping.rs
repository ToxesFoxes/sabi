//! Окно «Назначение эффектов»: кому какой эффект достаётся в самом кадре и в сторонних кадрах эффектов.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use eframe::egui::{self, Color32, CornerRadius, CursorIcon, Rect, RichText, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use mmd_scene::Id;
use pmx_effect::Table;

use crate::app::App;
use crate::effects::{Answer, Tab, file_name, objects};
use crate::files;
use crate::settings::Look;

/// Строка списка: «для всех», объект или его материал.
type Key = Option<(Id, Option<usize>)>;

/// Правки окна. До «ОК» или «применить» сцена о них не знает.
pub struct Mapping {
    main: Table<Id>,
    asides: BTreeMap<(Id, String), Table<Id>>,
    tab: Tab,
    picked: BTreeSet<Key>,
    /// От какой строки тянется выбор с Shift.
    anchor: Key,
    /// Объекты, показанные по материалам.
    open: BTreeSet<Id>,
    changed: bool,
}

struct Row {
    key: Key,
    name: String,
    answer: Answer,
}

enum Act {
    Open,
    Save,
    OpenModel,
    SaveModel,
    Set,
    Remove,
    Toggle,
    Reset,
    Parts,
}

impl Mapping {
    pub fn new(app: &App) -> Self {
        let (main, asides) = (app.effects.main.clone(), app.effects.asides.clone());
        let open = main.rows.keys().chain(asides.values().flat_map(|t| t.rows.keys())).filter(|k| k.1.is_some()).map(|k| k.0).collect();
        Self { main, asides, tab: Tab::Main, picked: BTreeSet::new(), anchor: None, open, changed: false }
    }

    /// Посмотреть на сцену так, будто правки уже применены.
    fn with<R>(&mut self, app: &mut App, look: impl FnOnce(&mut App) -> R) -> R {
        std::mem::swap(&mut self.main, &mut app.effects.main);
        std::mem::swap(&mut self.asides, &mut app.effects.asides);
        let result = look(app);
        std::mem::swap(&mut self.main, &mut app.effects.main);
        std::mem::swap(&mut self.asides, &mut app.effects.asides);
        result
    }

    fn apply(&mut self, app: &mut App) {
        if self.changed {
            (app.effects.main, app.effects.asides) = (self.main.clone(), self.asides.clone());
            app.effects.changed = true;
            self.changed = false;
        }
    }

    fn rows(&mut self, app: &mut App) -> Vec<Row> {
        let (tab, open) = (self.tab.clone(), self.open.clone());
        self.with(app, |app| {
            let effects = &app.effects;
            let default = effects.table(&tab).and_then(|t| t.default.clone());
            let mut rows = vec![Row { key: None, name: "(default)".into(), answer: Answer { effect: default, ..Answer::default() } }];
            for (id, asset) in objects(&app.studio.project) {
                rows.push(Row { key: Some((id, None)), name: file_name(asset), answer: effects.answer(&tab, id, asset, None) });
                if open.contains(&id) {
                    rows.extend(asset.pmx.materials.iter().enumerate().map(|(i, m)| Row {
                        key: Some((id, Some(i))),
                        name: format!("    [{i}] {}", m.name),
                        answer: effects.answer(&tab, id, asset, Some(i)),
                    }));
                }
            }
            rows
        })
    }

    fn table(&mut self) -> &mut Table<Id> {
        match &self.tab {
            Tab::Main => &mut self.main,
            Tab::Aside(owner, target) => self.asides.entry((*owner, target.clone())).or_default(),
        }
    }

    /// Назначить выбранным строкам эффект; внешний `None` — вернуть то, что было бы само собой.
    fn set(&mut self, effect: Option<Option<PathBuf>>, rows: &[Row]) {
        for key in rows.iter().filter(|r| self.picked.contains(&r.key) && !r.answer.scene).map(|r| r.key).collect::<Vec<_>>() {
            match key {
                None => self.table().default = effect.clone().flatten(),
                Some((id, part)) => self.table().row_mut(&id, part).effect = effect.clone(),
            }
        }
        self.changed = true;
    }

    fn toggle(&mut self, rows: &[Row]) {
        let picked = rows.iter().filter(|r| self.picked.contains(&r.key) && !r.answer.scene).collect::<Vec<_>>();
        for row in picked {
            if let Some((id, part)) = row.key {
                self.table().row_mut(&id, part).shown = Some(row.answer.hidden);
                self.changed = true;
            }
        }
    }

    /// Какой объект выбран, если он один.
    fn object(&self) -> Option<Id> {
        let mut ids = self.picked.iter().map(|k| k.map(|k| k.0)).collect::<Vec<_>>();
        ids.dedup();
        if let [Some(id)] = ids[..] { Some(id) } else { None }
    }

    fn act(&mut self, app: &mut App, rows: &[Row], act: Act) {
        let asset = self.object().and_then(|id| objects(&app.studio.project).into_iter().find(|o| o.0 == id).map(|o| o.1.clone()));
        match act {
            Act::Open => {
                if let Some(path) = app.pick("emm", t!("открыть назначения сцены"), &["emm"]) {
                    let read = self.with(app, |app| app.effects.read(&path, &app.studio.project));
                    match read {
                        Ok(()) => self.changed = true,
                        Err(e) => app.fail(e),
                    }
                }
            }
            Act::Save => {
                let name = app.path.as_deref().map_or_else(|| "scene.emm".into(), |p| files::name(&p.with_extension("emm")));
                if let Some(path) = app.pick_new("emm", t!("сохранить назначения сцены"), &name, &["emm"]) {
                    let written = self.with(app, |app| app.effects.write(&path, &app.studio.project));
                    if let Err(e) = written {
                        app.fail(e);
                    }
                }
            }
            Act::OpenModel => {
                if let (Some(id), Some(path)) = (self.object(), app.pick("emd", t!("открыть назначения модели"), &["emd"]))
                {
                    match std::fs::read(&path) {
                        Ok(bytes) => {
                            self.table().rows.retain(|k, _| k.0 != id);
                            crate::effects::take(self.table(), id, &pmx_effect::read_emd(&bytes), &path);
                            (self.open, self.changed) = (self.open.iter().copied().chain([id]).collect(), true);
                        }
                        Err(e) => app.fail(t!("не удалось прочитать файл: {}", e)),
                    }
                }
            }
            Act::SaveModel => {
                let (Some(id), Some(asset)) = (self.object(), asset) else { return };
                let name = files::name(&asset.path.with_extension("emd"));
                if let Some(path) = app.pick_new("emd", t!("сохранить назначения модели"), &name, &["emd"]) {
                    let emd = crate::effects::give(self.table(), id, &path);
                    if let Err(e) = mmd_format::write_file(&path, &pmx_effect::write_emd(&emd)) {
                        app.fail(t!("не удалось сохранить: {}", e));
                    }
                }
            }
            Act::Set => {
                if let Some(path) = app.pick("effect", t!("назначить эффект"), &["fx", "fxsub"]) {
                    self.set(Some(Some(path)), rows);
                }
            }
            Act::Remove => self.set(Some(None), rows),
            Act::Reset => self.set(None, rows),
            Act::Toggle => self.toggle(rows),
            Act::Parts => {
                for (id, _) in self.picked.iter().flatten() {
                    if !self.open.remove(id) {
                        self.open.insert(*id);
                    }
                }
                self.picked.retain(|k| k.is_none_or(|k| k.1.is_none()));
            }
        }
    }

    /// Щелчок по строке: с Ctrl добавляет её к выбору, с Shift берёт все до неё.
    fn click(&mut self, rows: &[Row], i: usize, modifiers: egui::Modifiers) {
        let key = rows[i].key;
        if modifiers.shift
            && let Some(from) = rows.iter().position(|r| r.key == self.anchor)
        {
            self.picked = rows[from.min(i)..=from.max(i)].iter().map(|r| r.key).collect();
            return;
        }
        if !modifiers.command {
            self.picked.clear();
        }
        if !self.picked.remove(&key) {
            self.picked.insert(key);
        }
        self.anchor = key;
    }
}

/// Путь для показа: от папки MMD, если файл в ней.
fn short(path: &Path) -> String {
    let base = path.ancestors().skip(1).find(|p| p.join("UserFile").is_dir());
    base.and_then(|b| path.strip_prefix(b).ok()).unwrap_or(path).display().to_string()
}

/// Содержимое окна. `false` — пора закрыть.
pub fn show(app: &mut App, ui: &mut Ui, m: &mut Mapping) -> bool {
    let classic = app.settings.look == Look::Legacy;
    if classic {
        *ui.visuals_mut() = egui::Visuals::light();
        ui.style_mut().override_font_id = Some(crate::theme::dialog(12.0));
    }
    ui.set_width(560.0);
    let tabs = m.with(app, |app| app.effects.tabs(&app.studio.project));
    if !tabs.iter().any(|t| t.0 == m.tab) {
        m.tab = Tab::Main;
    }
    let rows = m.rows(app);
    let present: BTreeSet<Key> = rows.iter().map(|r| r.key).collect();
    m.picked.retain(|k| present.contains(k));
    let free = rows.iter().any(|r| m.picked.contains(&r.key) && !r.answer.scene);
    let one = m.object().is_some();
    let mut act = None;
    let mut keep = true;
    let inside = egui::Frame::NONE.inner_margin(egui::Margin { left: 12, right: 12, top: 0, bottom: 8 });
    inside.show(ui, |ui| {
        egui::MenuBar::new().ui(ui, |ui| {
            let mut item = |ui: &mut Ui, on: bool, text: &str, what: Act| {
                if ui.add_enabled(on, egui::Button::new(text)).clicked() {
                    act = Some(what);
                    ui.close();
                }
            };
            ui.menu_button(format!("{}(F)", t!("файл")), |ui| {
                item(ui, true, t!("открыть назначения сцены"), Act::Open);
                item(ui, true, t!("сохранить назначения сцены"), Act::Save);
                ui.separator();
                item(ui, one, t!("открыть назначения модели"), Act::OpenModel);
                item(ui, one, t!("сохранить назначения модели"), Act::SaveModel);
                ui.separator();
                if ui.button(t!("закрыть")).clicked() {
                    keep = false;
                    ui.close();
                }
            });
            ui.menu_button(format!("{}(E)", t!("правка")), |ui| {
                item(ui, free, t!("назначить эффект"), Act::Set);
                item(ui, free, t!("убрать эффект"), Act::Remove);
                item(ui, free, t!("скрыть или показать"), Act::Toggle);
                item(ui, free, t!("вернуть как было задумано"), Act::Reset);
                ui.separator();
                item(ui, one, t!("показать по материалам"), Act::Parts);
            });
        });
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            for (tab, _) in &tabs {
                let name = if let Tab::Aside(_, target) = tab { target } else { "Main" };
                if ui.selectable_label(m.tab == *tab, name).clicked() {
                    m.tab = tab.clone();
                }
            }
        });
        let about = tabs.iter().find(|t| t.0 == m.tab).map_or("", |t| t.1.as_str());
        egui::Frame::NONE.fill(ui.visuals().faint_bg_color).inner_margin(6.0).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add(egui::Label::new(if about.trim().is_empty() { " " } else { about.trim() }).wrap());
        });
        ui.add_space(3.0);
        list(ui, m, &rows, &mut act);
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            for (on, text, what) in [
                (free, t!("назначить эффект"), Act::Set),
                (free, t!("убрать эффект"), Act::Remove),
                (free, t!("скрыть или показать"), Act::Toggle),
            ] {
                if ui.add_enabled(on, egui::Button::new(text)).clicked() {
                    act = Some(what);
                }
            }
        });
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let button = |text: &str| egui::Button::new(text.to_owned()).min_size(vec2(72.0, 0.0));
                let apply = ui.add_enabled(m.changed, button(t!("применить"))).clicked();
                keep &= !ui.add(button(t!("отмена"))).clicked();
                let done = ui.add(button(t!("ОК"))).clicked();
                if apply || done {
                    m.apply(app);
                }
                keep &= !done;
            });
        });
    });
    if let Some(act) = act {
        m.act(app, &rows, act);
    }
    keep
}

fn list(ui: &mut Ui, m: &mut Mapping, rows: &[Row], act: &mut Option<Act>) {
    let height = 17.0;
    let (wide, split) = (ui.available_width(), 150.0);
    let (outer, _) = ui.allocate_exact_size(vec2(wide, height * 11.0 + 4.0), Sense::hover());
    let visuals = ui.visuals().clone();
    ui.painter().rect(outer, 0.0, visuals.extreme_bg_color, visuals.widgets.noninteractive.bg_stroke, StrokeKind::Inside);
    let line = Stroke::new(1.0, visuals.widgets.noninteractive.bg_stroke.color.gamma_multiply(0.6));
    let head = Rect::from_min_size(outer.min + vec2(1.0, 1.0), vec2(wide - 2.0, height + 3.0));
    let font = egui::TextStyle::Body.resolve(ui.style());
    let font = ui.style().override_font_id.clone().unwrap_or(font);
    for (x, text) in [(7.0, t!("объект")), (split + 7.0, t!("файл эффекта"))] {
        ui.painter().text(head.left_center() + vec2(x, 0.0), egui::Align2::LEFT_CENTER, text, font.clone(), visuals.text_color());
    }
    ui.painter().hline(head.x_range(), head.bottom(), line);
    let place = Rect::from_min_max(pos2(outer.left() + 1.0, head.bottom() + 1.0), outer.max - vec2(1.0, 1.0));
    let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(place).id_salt("назначения"));
    inner.spacing_mut().item_spacing.y = 0.0;
    egui::ScrollArea::vertical().auto_shrink(false).show_rows(&mut inner, height, rows.len(), |ui, range| {
        for i in range {
            let row = &rows[i];
            let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
            let effect = match (&row.answer.effect, row.answer.hidden) {
                (_, true) => "(hide)".to_owned(),
                (Some(path), _) => short(path),
                (None, _) => "(none)".to_owned(),
            };
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{} {effect}", row.name.trim())));
            if m.picked.contains(&row.key) {
                ui.painter().rect_filled(rect, 0.0, visuals.selection.bg_fill.gamma_multiply(0.45));
            } else if response.hovered() {
                ui.painter().rect_filled(rect, 0.0, visuals.widgets.hovered.weak_bg_fill.gamma_multiply(0.4));
            }
            let color = if row.answer.scene { visuals.weak_text_color() } else { visuals.text_color() };
            let mut x = 7.0;
            if row.key.is_some() {
                let tick = Rect::from_center_size(rect.left_center() + vec2(12.0, 0.0), vec2(13.0, 13.0));
                let indent = if row.key.is_some_and(|k| k.1.is_some()) { 14.0 } else { 0.0 };
                let tick = tick.translate(vec2(indent, 0.0));
                x = 23.0 + indent;
                let on = !row.answer.hidden;
                let fill = if on { Color32::from_rgb(0, 95, 184) } else { visuals.extreme_bg_color };
                let fill = if row.answer.scene { fill.gamma_multiply(0.4) } else { fill };
                ui.painter().rect(tick, CornerRadius::same(3), fill, Stroke::new(1.0, visuals.weak_text_color()), StrokeKind::Inside);
                if on {
                    let c = tick.center();
                    let points = [c + vec2(-3.0, 0.0), c + vec2(-1.0, 2.5), c + vec2(3.5, -2.5)];
                    points.windows(2).for_each(|p| {
                        ui.painter().line_segment([p[0], p[1]], Stroke::new(1.5, Color32::WHITE));
                    });
                }
                let mark = ui.interact(tick.expand(2.0), response.id.with("галочка"), Sense::click());
                mark.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, !row.answer.scene, on, row.name.trim()));
                if mark.clicked() && !row.answer.scene {
                    m.picked = BTreeSet::from([row.key]);
                    *act = Some(Act::Toggle);
                }
            }
            let text = |x: f32, right: f32, text: &str| {
                let text = egui::WidgetText::from(RichText::new(text).font(font.clone()).color(color));
                let galley = text.into_galley(ui, Some(egui::TextWrapMode::Truncate), right - x, egui::TextStyle::Body);
                ui.painter().galley(rect.left_center() + vec2(x, -0.5 * galley.size().y), galley, color);
            };
            text(x, split, row.name.trim());
            text(split + 7.0, rect.width() - 4.0, &effect);
            ui.painter().hline(rect.x_range(), rect.bottom() - 0.5, Stroke::new(1.0, line.color.gamma_multiply(0.5)));
            if row.answer.scene {
                response.on_hover_text(t!("Эффект всего кадра приходит вместе с файлом: сменить его нельзя."));
                continue;
            }
            if response.double_clicked() {
                m.picked = BTreeSet::from([row.key]);
                *act = Some(Act::Set);
            } else if response.clicked() {
                m.click(rows, i, ui.input(|i| i.modifiers));
            }
            response.on_hover_cursor(CursorIcon::Default);
        }
    });
    ui.painter().vline(outer.left() + split, outer.y_range(), line);
}

/// Что не удалось эффектам.
pub fn log(app: &mut App, ui: &mut Ui) {
    ui.set_width(520.0);
    #[cfg(windows)]
    let lines = app.effects.live.problems();
    #[cfg(not(windows))]
    let lines = {
        let _ = &app;
        vec![t!("Эффекты .fx работают только в Windows: им нужен Direct3D 9.").to_owned()]
    };
    egui::ScrollArea::vertical().max_height(300.0).auto_shrink([false, true]).show(ui, |ui| {
        if lines.is_empty() {
            ui.label(t!("Замечаний нет."));
        }
        for line in &lines {
            ui.add(egui::Label::new(line).wrap());
            ui.separator();
        }
    });
    if ui.button(t!("скопировать")).clicked() {
        ui.ctx().copy_text(lines.join("\n"));
    }
}
