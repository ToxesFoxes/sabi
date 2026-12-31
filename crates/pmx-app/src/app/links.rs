//! Плагины прежнего вида в окнах «Трансформации» и «Проигрыватель движений».

use std::borrow::Cow;
use std::collections::BTreeSet;

use super::bridge::{joined, numbers};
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

impl App {
    /// Ответ об окне «Трансформации»; `new` его меняет. Места и размеры — в точках экрана, как у форм Windows.
    pub(super) fn transform_words(&mut self, what: &str, new: Option<&str>, ctx: &egui::Context) -> Result<Vec<String>, String> {
        ctx.request_repaint();
        if !self.legacy() {
            // В новом виде такого окна нет.
            return Ok(vec![match what {
                "bodies" => ones(self.model.as_ref().map_or(0, |m| m.doc.pmx().rigid_bodies.len())),
                "joints" => ones(self.model.as_ref().map_or(0, |m| m.doc.pmx().joints.len())),
                "place" | "size" => "0,0".to_owned(),
                _ => "0".to_owned(),
            }]);
        }
        let numbers = numbers::<f32>(new.unwrap_or_default());
        if numbers.iter().any(|n| !n.is_finite()) {
            return Err(t!("плагин попросил то, чего здесь нет: {}", what));
        }
        self.transform_app();
        let (id, zoom, shown) = (stage_window_id(), ctx.pixels_per_point(), self.is_transforming());
        let own = ctx.input(|i| i.raw.viewports.get(&id).cloned()).unwrap_or_default();
        let answer = match what {
            "visible" => {
                if numbers.first().is_some_and(|on| (*on != 0.0) != shown) {
                    self.toggle_transform();
                }
                joined([u8::from(self.is_transforming())])
            }
            "place" => {
                if let [x, y] = numbers[..] {
                    crate::pane::put(ctx, id, egui::pos2(x, y) / zoom);
                }
                let at = crate::pane::spot(ctx, id).unwrap_or_default() * zoom;
                joined([at.x.round(), at.y.round()])
            }
            "size" => {
                // Рамка и заголовок у всех окон программы одинаковые.
                let frame = ctx.input(|i| i.viewport().outer_rect.zip(i.viewport().inner_rect));
                let frame = frame.map_or(egui::Vec2::ZERO, |(outer, inner)| outer.size() - inner.size());
                let sizes = &mut self.transform_app().st().sizes;
                if let [x, y] = numbers[..] {
                    *sizes = [(egui::vec2(x, y) / zoom - frame).max(egui::vec2(420.0, 360.0)); 2];
                    if shown {
                        ctx.send_viewport_cmd_to(id, egui::ViewportCommand::InnerSize(sizes[0]));
                    }
                }
                let size = (sizes[1] + frame) * zoom;
                joined([size.x.round(), size.y.round()])
            }
            "state" => {
                let state = &mut self.transform_app().st().state;
                if let [now] = numbers[..] {
                    *state = Some(now as u8);
                }
                let real = if own.minimized == Some(true) { 1 } else { u8::from(own.maximized == Some(true)) * 2 };
                joined([state.unwrap_or(real)])
            }
            "focus" => {
                if shown {
                    ctx.send_viewport_cmd_to(id, egui::ViewportCommand::Focus);
                }
                joined([u8::from(shown)])
            }
            "update" => {
                if let Some((child, model)) = self.transform.as_mut().zip(self.model.as_ref()) {
                    child.copy_model(model, false);
                }
                String::new()
            }
            "bodies" | "joints" => {
                let list = new.is_some().then(|| numbers.iter().map(|n| *n != 0.0).collect::<Vec<_>>());
                self.transform_app().part_sight(usize::from(what == "joints"), list.as_deref())
            }
            other => return Err(t!("плагин попросил то, чего здесь нет: {}", other)),
        };
        Ok(vec![answer])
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

fn ones(count: usize) -> String {
    joined(std::iter::repeat_n(1, count))
}
