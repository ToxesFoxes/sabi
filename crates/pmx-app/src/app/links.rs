//! Окна прежнего вида, которыми распоряжаются плагины старого редактора.

use std::borrow::Cow;
use std::collections::BTreeSet;

use super::bridge::{joined, numbers};
use super::dialogs::Dialogs;
use super::player::player_window_id;
use super::stage::stage_window_id;
use super::*;

/// Что осталось без `unseen`, и номера выбранного среди оставшегося.
pub(super) fn seen<'a, T: Clone>(all: &'a [T], chosen: &[usize], unseen: &BTreeSet<usize>) -> (Cow<'a, [T]>, Vec<usize>) {
    if unseen.is_empty() {
        return (Cow::Borrowed(all), chosen.to_vec());
    }
    let kept: Vec<usize> = (0..all.len()).filter(|i| !unseen.contains(i)).collect();
    let chosen = chosen.iter().filter_map(|i| kept.binary_search(i).ok()).collect();
    (Cow::Owned(kept.iter().map(|i| all[*i].clone()).collect()), chosen)
}

/// Размер окна и состояние, в котором его показать.
#[derive(Clone, Copy)]
pub(super) struct Bounds {
    /// С каким размером окно открылось и какой у него сейчас.
    pub sizes: [egui::Vec2; 2],
    /// Каким плагин попросил сделать окно: обычным, свёрнутым или во весь экран.
    state: Option<u8>,
}

impl Bounds {
    pub const fn new(size: egui::Vec2) -> Self {
        Self { sizes: [size; 2], state: None }
    }

    /// Запомнить, до какого размера окно растянули. Зовётся изнутри него.
    pub fn measure(&mut self, ctx: &egui::Context) {
        if let Some(now) = ctx.input(|i| i.viewport().inner_rect).filter(|r| r.is_positive() && crate::pane::is_apart(ctx)) {
            self.sizes[1] = now.size();
        }
    }

    /// Спрятанное окно откроется таким же.
    pub fn hide(&mut self) {
        self.sizes[0] = self.sizes[1];
    }

    /// Свернуть или развернуть показанное окно, если об этом просили.
    pub fn settle(&mut self, ctx: &egui::Context, id: egui::ViewportId) {
        if let Some(state) = self.state.take().filter(|_| crate::pane::is_apart(ctx)) {
            ctx.send_viewport_cmd_to(id, egui::ViewportCommand::Minimized(state == 1));
            ctx.send_viewport_cmd_to(id, egui::ViewportCommand::Maximized(state == 2));
        }
    }

    fn size(&mut self, new: &[f32], least: egui::Vec2, shown: bool, id: egui::ViewportId, ctx: &egui::Context) -> String {
        // Рамка и заголовок у всех окон программы одинаковые.
        let frame = ctx.input(|i| i.viewport().outer_rect.zip(i.viewport().inner_rect));
        let frame = frame.map_or(egui::Vec2::ZERO, |(outer, inner)| outer.size() - inner.size());
        let zoom = ctx.pixels_per_point();
        if let [x, y] = *new {
            self.sizes = [(egui::vec2(x, y) / zoom - frame).max(least); 2];
            if shown {
                ctx.send_viewport_cmd_to(id, egui::ViewportCommand::InnerSize(self.sizes[0]));
            }
        }
        let size = (self.sizes[1] + frame) * zoom;
        joined([size.x.round(), size.y.round()])
    }

    fn state(&mut self, new: &[f32], id: egui::ViewportId, ctx: &egui::Context) -> String {
        if let [now] = *new {
            self.state = Some(now as u8);
        }
        let own = ctx.input(|i| i.raw.viewports.get(&id).cloned()).unwrap_or_default();
        let real = if own.minimized == Some(true) { 1 } else { u8::from(own.maximized == Some(true)) * 2 };
        self.state.unwrap_or(real).to_string()
    }
}

/// Где окно стоит; два числа его ставят. `first` — где оно откроется в первый раз.
fn place(ctx: &egui::Context, id: egui::ViewportId, first: egui::Pos2, new: &[f32]) -> String {
    let zoom = ctx.pixels_per_point();
    if let [x, y] = *new {
        crate::pane::put(ctx, id, egui::pos2(x, y) / zoom);
    }
    let known = if id == egui::ViewportId::ROOT { crate::pane::root(ctx) } else { crate::pane::spot(ctx, id) };
    let at = known.unwrap_or(first) * zoom;
    joined([at.x.round(), at.y.round()])
}

fn focus(ctx: &egui::Context, id: egui::ViewportId, shown: bool) -> String {
    if shown {
        ctx.send_viewport_cmd_to(id, egui::ViewportCommand::Focus);
    }
    u8::from(shown).to_string()
}

type Flag = fn(&mut Dialogs) -> &mut bool;

/// Дочерние окна прежнего вида: имя, название и открыто ли.
const TOOLS: [(&str, &str, Flag); 7] = [
    ("display", "Параметры отображения", |d| &mut d.display),
    ("select", "Управление выделением", |d| &mut d.select),
    ("mask", "Маскировка", |d| &mut d.mask),
    ("object", "Параметры объекта", |d| &mut d.object),
    ("build", "Расширенное редактирование", |d| &mut d.build),
    ("paint", "Рисование веса и UV", |d| &mut d.paint),
    ("sets", "Помощник выделения", |d| &mut d.sets),
];

impl App {
    /// Ответ об окне программы по имени; `new` его меняет. Места и размеры — в точках экрана, как у форм Windows.
    pub(super) fn window_words(&mut self, name: &str, what: &str, new: Option<&str>, ctx: &egui::Context) -> Result<Vec<String>, String> {
        let unknown = || t!("плагин попросил то, чего здесь нет: {}", format!("{name}.{what}"));
        let numbers = numbers::<f32>(new.unwrap_or_default());
        if numbers.iter().any(|n| !n.is_finite()) {
            return Err(unknown());
        }
        ctx.request_repaint();
        let sight = new.is_some().then(|| numbers.iter().map(|n| *n != 0.0).collect::<Vec<_>>());
        let part = ["bodies", "joints"].iter().position(|kind| *kind == what);
        if let ("view", Some(part)) = (name, part) {
            return Ok(vec![self.part_sight(part, sight.as_deref())]);
        }
        if !self.legacy() {
            // В новом виде таких окон нет; главные два показаны всегда. Отказ о местах не даёт плагину
            // «Сохранять состояние окон» затереть запомненное в прежнем виде.
            return match (name, part) {
                (_, Some(part)) => Ok(vec![self.all_seen(part)]),
                _ if matches!(what, "visible" | "focus") => Ok(vec![u8::from(matches!(name, "main" | "view")).to_string()]),
                ("transform", None) => Ok(vec![if matches!(what, "place" | "size") { "0,0" } else { "0" }.to_owned()]),
                _ => Err(unknown()),
            };
        }
        let on = numbers.first().map(|on| *on != 0.0);
        let answer = match (name, what) {
            ("main", "visible") => 1.to_string(),
            ("main", "focus") => focus(ctx, egui::ViewportId::ROOT, true),
            ("main", "place") => place(ctx, egui::ViewportId::ROOT, egui::Pos2::ZERO, &numbers),
            ("main", "page") => {
                let tabs = super::legacy::TABS;
                if let Some((tab, _)) =
                    numbers.first().filter(|n| **n >= 0.0).and_then(|n| tabs.get(*n as usize)).filter(|(tab, _)| *tab != self.tab)
                {
                    self.open_tab(*tab);
                }
                tabs.iter().position(|(tab, _)| *tab == self.tab).unwrap_or(0).to_string()
            }
            ("view" | "second" | "transform", _) => self.view_words(name, what, &numbers, sight.as_deref(), ctx).ok_or_else(unknown)?,
            _ => {
                let (base, owner) = name.split_once(':').unwrap_or((name, ""));
                let (_, title, flag) = TOOLS.iter().find(|(known, ..)| *known == base).ok_or_else(unknown)?;
                let (mark, child) = match owner {
                    "transform" => (1, self.transform.as_deref_mut()),
                    "second" => (2, self.second.as_deref_mut()),
                    _ => (0, Some(&mut *self)),
                };
                let title = crate::i18n::tr(title);
                // Пока самого вида нет, нет и его окон: открывать их незачем.
                let Some(child) = child else {
                    return match what {
                        "place" => Ok(vec!["0,0".to_owned()]),
                        "visible" | "focus" | "page" => Ok(vec!["0".to_owned()]),
                        _ => Err(unknown()),
                    };
                };
                if what == "page"
                    && let Some(n) = numbers.first()
                {
                    *child.look_page() = (*n as usize).min(3);
                }
                let page = *child.look_page();
                let before = sabi_ui::classic::set_mark(ctx, mark);
                let id = egui::ViewportId(sabi_ui::classic::own(ctx, title));
                sabi_ui::classic::set_mark(ctx, before);
                let shown = flag(&mut child.dialogs);
                match what {
                    "visible" => {
                        *shown = on.unwrap_or(*shown);
                        u8::from(*shown).to_string()
                    }
                    "place" => place(ctx, id, crate::pane::first_place(ctx, title), &numbers),
                    "focus" => focus(ctx, id, *shown),
                    "page" if base == "display" => page.to_string(),
                    _ => return Err(unknown()),
                }
            }
        };
        Ok(vec![answer])
    }

    /// Ответ о 3D-окне, «Дополнительном окне» и «Трансформациях». Ради вопроса сами окна не создаются.
    fn view_words(&mut self, name: &str, what: &str, new: &[f32], sight: Option<&[bool]>, ctx: &egui::Context) -> Option<String> {
        let at = ["view", "second", "transform"].iter().position(|known| *known == name)?;
        let id = [screen::view_window_id(), super::second::second_window_id(ctx), stage_window_id()][at];
        let shown = [self.view_shown, self.is_second_shown(), self.is_transforming()][at];
        let bounds = match &mut self.transform {
            Some(child) if at == 2 => &mut child.st().bounds,
            _ => &mut self.bounds[at],
        };
        Some(match what {
            "visible" => {
                let want = new.first().map_or(shown, |on| *on != 0.0);
                if want != shown {
                    match at {
                        0 => self.view_shown = want,
                        1 => self.toggle_second(),
                        _ => self.toggle_transform(),
                    }
                }
                u8::from([self.view_shown, self.is_second_shown(), self.is_transforming()][at]).to_string()
            }
            "place" => {
                let main = crate::pane::root(ctx).unwrap_or_default();
                // Здесь окна встают в первый раз: 3D-окно справа от главного, остальные поверх него.
                let first = [egui::vec2(crate::LEGACY_WINDOW[0], 0.0), egui::vec2(90.0, 90.0), egui::vec2(60.0, 60.0)][at];
                place(ctx, id, main + first, new)
            }
            "size" => bounds.size(new, [egui::vec2(480.0, 360.0), egui::Vec2::ZERO, egui::vec2(420.0, 360.0)][at], shown, id, ctx),
            "state" => bounds.state(new, id, ctx),
            "focus" => focus(ctx, id, shown),
            "update" => {
                if let Some((child, model)) = self.transform.as_mut().zip(self.model.as_ref()).filter(|_| at == 2) {
                    child.copy_model(model, false);
                }
                String::new()
            }
            "bodies" | "joints" => {
                let part = usize::from(what == "joints");
                let child = match (at, sight) {
                    (1, Some(_)) => self.second_app(),
                    (1, None) => self.second.as_deref_mut(),
                    (_, Some(_)) => Some(self.transform_app()),
                    (_, None) => self.transform.as_deref_mut(),
                };
                match child {
                    Some(child) => child.part_sight(part, sight),
                    None => self.all_seen(part),
                }
            }
            _ => return None,
        })
    }

    fn all_seen(&self, part: usize) -> String {
        let count = self.model.as_ref().map(|m| m.doc.pmx()).map_or(0, |p| [p.rigid_bodies.len(), p.joints.len()][part]);
        joined(std::iter::repeat_n(1, count))
    }

    /// Просьба к «Проигрывателю движений». В новом виде такого окна нет: ответ пустой.
    pub(super) fn player_words(&mut self, words: &[&str], ctx: &egui::Context) -> Result<Vec<String>, String> {
        if !self.legacy() {
            return Ok(Vec::new());
        }
        let word = |i: usize| words.get(i).copied().unwrap_or_default();
        let read = |path: &str| std::fs::read(path).map_err(|e| t!("не удалось прочитать файл: {}", e));
        ctx.request_repaint();
        let flag = numbers::<u8>(word(1)).first().map(|v| *v != 0);
        let answer = match word(0) {
            "booted" => self.player_app.is_some(),
            "open" => {
                let here = self.player_app.is_some();
                if words.len() == 1 {
                    self.show_player(true);
                } else {
                    let model = if word(1).is_empty() { None } else { Some(Pmx::from_bytes(&read(word(1))?).map_err(|e| e.to_string())?) };
                    let motion = if word(3).is_empty() { None } else { Some(Vmd::from_bytes(&read(word(3))?).map_err(|e| e.to_string())?) };
                    self.open_player(model.map(|m| (m, PathBuf::from(word(2)))), motion.map(|m| (m, PathBuf::from(word(4)))));
                }
                if here && crate::pane::is_apart(ctx) {
                    ctx.send_viewport_cmd_to(player_window_id(), egui::ViewportCommand::Focus);
                }
                self.player_app.is_some()
            }
            // Закрытый проигрыватель остальные просьбы пропускает.
            what => match (what, self.player_app.as_mut()) {
                ("play" | "stop" | "bones" | "camera" | "event", None) => false,
                ("play", Some(child)) => {
                    child.player_start();
                    true
                }
                ("stop", Some(child)) => {
                    child.player_stop();
                    true
                }
                ("bones", Some(child)) => {
                    child.show_bones = flag.unwrap_or(child.show_bones);
                    child.show_bones
                }
                ("camera", Some(child)) => {
                    let p = child.pl();
                    p.directs = flag.unwrap_or(p.directs);
                    p.directs
                }
                ("event", Some(child)) => {
                    let event = vme::Event::read(&read(word(1))?, word(2).parse().unwrap_or(0));
                    event.map(|event| child.player_event(event)).is_some()
                }
                (other, _) => return Err(t!("плагин попросил то, чего здесь нет: {}", other)),
            },
        };
        Ok(vec![u8::from(answer).to_string()])
    }

    /// Какие тела (0) или соединения (1) видны; `new` это меняет. Список тел короче модели остальных
    /// не трогает, а соединения, которых в нём нет, становятся видны.
    fn part_sight(&mut self, part: usize, new: Option<&[bool]>) -> String {
        let Some(model) = &mut self.model else { return String::new() };
        let pmx = model.doc.pmx();
        let count = [pmx.rigid_bodies.len(), pmx.joints.len()][part];
        let unseen = &mut self.unseen[part];
        if let Some(new) = new {
            if part == 1 {
                unseen.clear();
            }
            for (i, on) in new.iter().enumerate().take(if part == 1 { usize::MAX } else { count }) {
                if *on {
                    unseen.remove(&i);
                } else {
                    unseen.insert(i);
                }
            }
            model.old_drawn = None;
        }
        joined((0..count).map(|i| u8::from(!unseen.contains(&i))))
    }
}
