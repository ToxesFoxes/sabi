//! «Рисование веса и UV», «Помощник выделения» и «Регулятор морфа» прежнего вида.

use pmx_render::glam::Vec2;

use super::tool::tool;
use super::*;
use crate::app::select::KINDS;
use crate::sets::SelectionSet;
use crate::vertices::{BrushMode, UvBlend};

/// Что окна помнят между кадрами.
#[derive(Default)]
pub(in crate::app) struct Paint {
    /// Собранное помощником: вершины, грани, кости, тела, соединения.
    taken: [Vec<usize>; 5],
    page: usize,
    /// Имя набора, который выбран в списке сверху.
    set: Option<usize>,
    set_name: String,
    morph_page: usize,
    morph_top: f32,
}

/// Имена костей для выпадающего списка; первая строка — «нет».
fn bone_list(p: &Pmx) -> Vec<String> {
    let mut names = vec!["-1 :".to_owned()];
    names.extend(numbered(p.bones.iter().map(|b| b.name.as_str())));
    names
}

impl App {
    /// Включить или выключить кисть вместе с её окном.
    pub(in crate::app) fn toggle_old_brush(&mut self) {
        let on = !self.dialogs.paint;
        self.dialogs.paint = on;
        self.vertex_tools.brush = on;
        if on {
            self.switch_builder(false);
            (self.knife.on, self.knife.from) = (false, None);
            self.start_old_brush();
        }
    }

    fn start_old_brush(&mut self) {
        let tools = &mut self.vertex_tools;
        if !matches!(tools.brush_mode, BrushMode::Fill | BrushMode::Four | BrushMode::Line | BrushMode::Uv) {
            tools.brush_mode = BrushMode::Fill;
        }
        tools.heat = true;
        if tools.bone < 0 {
            let chosen = self.model.as_ref().and_then(|m| m.selection.bone.primary());
            self.vertex_tools.bone = chosen.map_or(-1, |b| b as i32);
        }
        self.knife.on = false;
        self.view.build = None;
        self.show_kind(Tab::Vertices);
    }

    pub(in crate::app) fn old_paint(&mut self, ctx: &egui::Context) {
        if !self.dialogs.paint || !self.legacy() {
            return;
        }
        let Some(model) = &self.model else { return };
        let (mut open, mut start) = (true, false);
        let p = model.doc.pmx();
        let chosen_bones = model.selection.bone.primary_first();
        let uv_count = usize::from(p.header.additional_uv_count).min(4);
        let t = &mut self.vertex_tools;
        tool(ctx, t!("Рисование веса и UV"), vec2(396.0, 419.0), &mut open, |f| {
            start = f.toggle(9.0, 9.0, 66.0, 24.0, t!("Пуск"), t.brush);
            f.label(91.0, 9.0, 296.0, t!("Shift+щелчок: взять кость"));
            f.label(91.0, 23.0, 296.0, t!("Ctrl+щелчок: взять вес или UV"));
            let parent = item(&p.bones, t.bone).map(|b| b.parent);
            f.label(8.0, 52.0, 42.0, t!("Род:"));
            f.name(50.0, 52.0, 112.0, or_dash(parent.and_then(|b| item(&p.bones, b)).map(|b| b.name.as_str())));
            f.when(parent.is_some_and(|b| b >= 0), |f| {
                if f.press(165.0, 47.0, 27.0, 23.0, "↑") {
                    t.bone = parent.unwrap_or(t.bone);
                }
            });
            f.label(8.0, 77.0, 40.0, t!("Цель:"));
            let bones = bone_list(p);
            let now = usize::try_from(t.bone + 1).ok().filter(|b| *b < bones.len());
            if let Some(n) = f.combo(t!("Кость кисти"), 49.0, 73.0, 143.0, &bones, now) {
                t.bone = n as i32 - 1;
            }
            let children: Vec<usize> = (0..p.bones.len()).filter(|b| t.bone >= 0 && p.bones[*b].parent == t.bone).collect();
            let names: Vec<String> = children.iter().map(|b| format!("{b} : {}", p.bones[*b].name)).collect();
            f.label(8.0, 101.0, 40.0, t!("Доч:"));
            f.when(!children.is_empty(), |f| {
                if let Some(n) = f.combo(t!("Дочерние кости"), 49.0, 97.0, 111.0, &names, (!names.is_empty()).then_some(0)) {
                    t.bone = children[n] as i32;
                } else if f.press(165.0, 97.0, 27.0, 23.0, "↓") {
                    t.bone = children[0] as i32;
                }
            });
            f.label(12.0, 138.0, 62.0, t!("Режим:"));
            for (x, title, on) in [(77.0, "BDEF", false), (134.0, "QDEF", true)] {
                if f.toggle(x, 133.0, 57.0, 22.0, title, t.qdef == on) {
                    t.qdef = on;
                }
            }
            for (x, sign, hint, mode) in [
                (10.0, "●", t!("Ровная кисть"), BrushMode::Fill),
                (46.0, "◎", t!("Кисть, слабеющая к краю"), BrushMode::Blend),
                (82.0, "W4", t!("Четыре кости сразу"), BrushMode::Four),
                (118.0, ">>>", t!("Переход вдоль линии"), BrushMode::Line),
                (157.0, "UV", t!("Дополнительные UV"), BrushMode::Uv),
            ] {
                let rect = f.at(x, 157.0, 34.0, 23.0);
                let response = f.c.button(rect, sign, t.brush_mode == mode, true);
                response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, t.brush_mode == mode, hint));
                if response.on_hover_text(hint).clicked() {
                    t.brush_mode = mode;
                }
            }
            f.group(11.0, 185.0, 179.0, 39.0, t!("Цель"));
            for (x, w, title, flag) in
                [(20.0, 76.0, t!("С весом"), &mut t.only_weighted), (98.0, 90.0, t!("Выбранные"), &mut t.only_chosen)]
            {
                if f.check(x, 202.0, w, title, *flag) {
                    *flag ^= true;
                }
            }
            f.group(11.0, 230.0, 179.0, 75.0, t!("Значение веса (x100)"));
            let name = t!("Вес кисти");
            if let Some(v) = f.track(name, (15.0, 246.0, 126.0, 20.0), t.weight * 100.0, (0.0, 100.0)) {
                t.weight = v.round() / 100.0;
            }
            if let Some(v) = f.num(name, 143.0, 246.0, 40.0, (t.weight * 1000.0).round() / 10.0) {
                t.weight = (v / 100.0).clamp(0.0, 1.0);
            }
            for (x, w, v) in [(17.0, 24.0, 0.0), (42.0, 30.0, 25.0), (73.0, 30.0, 50.0), (104.0, 30.0, 75.0), (135.0, 36.0, 100.0)] {
                if f.press(x, 272.0, w, 22.0, &format!("{v}")) {
                    t.weight = v / 100.0;
                }
            }
            f.group(11.0, 311.0, 179.0, 93.0, t!("Распыление"));
            let spray = matches!(t.brush_mode, BrushMode::Add | BrushMode::Subtract);
            if f.toggle(20.0, 329.0, 40.0, 22.0, t!("Вкл"), spray) {
                t.brush_mode = if spray { BrushMode::Fill } else { BrushMode::Add };
            }
            for (y, title, mode) in [(356.0, t!("Прибавлять"), BrushMode::Add), (378.0, t!("Убавлять"), BrushMode::Subtract)]
            {
                if f.radio(20.0, y, 82.0, title, t.brush_mode == mode) {
                    t.brush_mode = mode;
                }
            }
            f.label(66.0, 334.0, 32.0, t!("Сила"));
            if let Some(v) = f.track(t!("Сила кисти"), (98.0, 331.0, 88.0, 20.0), t.brush_strength, (0.01, 1.0)) {
                t.brush_strength = v;
            }
            f.label(104.0, 366.0, 44.0, t!("Радиус:"));
            if let Some(v) = f.num(t!("Радиус кисти"), 146.0, 363.0, 40.0, t.brush_radius) {
                t.brush_radius = v.clamp(1.0, 500.0);
            }
            match t.brush_mode {
                BrushMode::Four => four(f, t, &bones, &chosen_bones),
                BrushMode::Line => {
                    f.group(204.0, 43.0, 180.0, 96.0, t!("Переход веса"));
                    for (n, (y, title)) in [(62.0, t!("Начало:")), (98.0, t!("Конец:"))].into_iter().enumerate() {
                        f.label(212.0, y + 4.0, 48.0, title);
                        let name = t!("Переход, {}", title);
                        if let Some(v) = f.track(&name, (258.0, y, 80.0, 20.0), t.range[n] * 100.0, (0.0, 100.0)) {
                            t.range[n] = v.round() / 100.0;
                        }
                        if let Some(v) = f.num(&name, 340.0, y, 40.0, (t.range[n] * 1000.0).round() / 10.0) {
                            t.range[n] = (v / 100.0).clamp(0.0, 1.0);
                        }
                    }
                    if f.press(212.0, 146.0, 100.0, 23.0, t!("Поменять")) {
                        t.range.swap(0, 1);
                    }
                    f.label(208.0, 180.0, 178.0, t!("Проведите линию в 3D-виде."));
                    f.label(208.0, 196.0, 178.0, t!("Меняются выбранные вершины,"));
                    f.label(208.0, 212.0, 178.0, t!("а без выбора — у самой линии."));
                }
                BrushMode::Uv => {
                    let names: Vec<String> = (1..=uv_count).map(|n| format!("UV{n}")).collect();
                    f.label(208.0, 52.0, 56.0, t!("Набор:"));
                    if names.is_empty() {
                        f.label(208.0, 76.0, 180.0, t!("У модели нет дополнительных UV"));
                    }
                    f.when(uv_count > 0, |f| {
                        t.uv_channel = t.uv_channel.min(uv_count.saturating_sub(1));
                        if let Some(n) = f.combo(t!("Набор UV кисти"), 266.0, 48.0, 90.0, &names, Some(t.uv_channel)) {
                            t.uv_channel = n;
                        }
                        if let Some(typed) = f.row(t!("Значение UV"), &[208.0, 252.0, 296.0, 340.0], 98.0, 42.0, &t.uv_value, 1.0) {
                            typed.put(&mut t.uv_value);
                        }
                        f.label(208.0, 136.0, 56.0, t!("Цвет:"));
                        let [r, g, b, _] = t.uv_value;
                        let mut color = [r, g, b].map(|v| v.clamp(0.0, 1.0));
                        if f.paint(t!("Цвет UV"), 266.0, 128.0, 49.0, 26.0, &mut color) {
                            t.uv_value[..3].copy_from_slice(&color);
                        }
                        f.label(208.0, 172.0, 56.0, t!("Режим:"));
                        let modes = [UvBlend::Replace, UvBlend::Add, UvBlend::Multiply, UvBlend::Mix];
                        let titles = [t!("Заменить"), t!("Прибавить"), t!("Умножить"), t!("Смешать по W")].map(str::to_owned);
                        let now = modes.iter().position(|m| *m == t.uv_blend);
                        if let Some(n) = f.combo(t!("Смешение UV"), 266.0, 168.0, 116.0, &titles, now) {
                            t.uv_blend = modes[n];
                        }
                        if f.check(208.0, 200.0, 170.0, t!("В пределах 0–1"), t.uv_limit) {
                            t.uv_limit ^= true;
                        }
                    });
                }
                _ => {}
            }
        });
        if start {
            self.vertex_tools.brush ^= true;
            if self.vertex_tools.brush {
                self.start_old_brush();
            }
        }
        if !open {
            (self.dialogs.paint, self.vertex_tools.brush) = (false, false);
        }
    }

    pub(in crate::app) fn old_guide(&mut self, ctx: &egui::Context) {
        let centre = self.selection_centre();
        let Some(model) = &mut self.model else { return };
        let state = &mut self.form.paint;
        let (mut open, mut save, mut load) = (true, false, false);
        tool(ctx, t!("Помощник выделения"), vec2(226.0, 413.0), &mut open, |f| {
            let p = model.doc.pmx();
            for (taken, count) in
                state.taken.iter_mut().zip([p.vertices.len(), p.faces.len() / 3, p.bones.len(), p.rigid_bodies.len(), p.joints.len()])
            {
                taken.retain(|i| *i < count);
            }
            let names: Vec<String> = model.sets.iter().map(|s| format!("{} ({})", s.name, s.count())).collect();
            state.set = state.set.filter(|s| *s < names.len());
            if let Some(n) = f.combo(t!("Готовый набор"), 6.0, 3.0, 118.0, &names, state.set) {
                state.set = Some(n);
                let set = model.sets[n].clone();
                set.apply(model, SelectMode::Replace);
                state.taken = collect(model);
            }
            f.menus_at(126.0, 98.0, |ui| {
                ui.menu_button(t!("Набор"), |ui| {
                    let edit = egui::TextEdit::singleline(&mut state.set_name).hint_text(t!("Имя набора")).desired_width(150.0);
                    ui.add(edit).widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, t!("Имя набора")));
                    if ui.button(t!("Запомнить выбранное")).clicked() {
                        let name = std::mem::take(&mut state.set_name);
                        let name = if name.trim().is_empty() { t!("Набор {}", model.sets.len() + 1) } else { name };
                        let set = SelectionSet::take(model, name);
                        model.sets.push(set);
                        state.set = Some(model.sets.len() - 1);
                    }
                    if let Some(now) = state.set {
                        let last = model.sets.len() - 1;
                        for (title, to) in [(t!("Выше"), now.saturating_sub(1)), (t!("Ниже"), (now + 1).min(last))] {
                            if ui.add_enabled(to != now, egui::Button::new(title)).clicked() {
                                model.sets.swap(now, to);
                                state.set = Some(to);
                            }
                        }
                        if ui.button(t!("Забыть")).clicked() {
                            model.sets.remove(now);
                            state.set = None;
                        }
                    }
                    ui.separator();
                    save = ui.add_enabled(!model.sets.is_empty(), egui::Button::new(t!("Сохранить в файл…"))).clicked();
                    load = ui.button(t!("Открыть файл…")).clicked();
                });
            });
            f.label(84.0, 33.0, 140.0, t!("Shift — добавить, Ctrl — убрать"));
            let modifiers = f.c.ui.input(|i| i.modifiers);
            let mode = match (modifiers.shift, modifiers.command) {
                (true, _) => SelectMode::Add,
                (_, true) => SelectMode::Remove,
                _ => SelectMode::Replace,
            };
            if f.press(8.0, 38.0, 71.0, 28.0, t!("Загрузить")) {
                for (own, new) in state.taken.iter_mut().zip(collect(model)) {
                    match mode {
                        SelectMode::Replace => *own = new,
                        SelectMode::Add => {
                            own.extend(new);
                            own.sort_unstable();
                            own.dedup();
                        }
                        SelectMode::Remove => own.retain(|i| new.binary_search(i).is_err()),
                    }
                }
            }
            if f.press(84.0, 49.0, 64.0, 23.0, t!("Очистить")) {
                state.taken = Default::default();
            }
            if f.press(150.0, 49.0, 73.0, 23.0, t!("Очист. лист")) {
                state.taken[state.page].clear();
            }
            f.group(4.0, 74.0, 159.0, 44.0, t!("Середина выбранного"));
            let at: [f32; 3] = centre.unwrap_or_default().into();
            for (x, v) in [11.0, 60.0, 109.0].into_iter().zip(at) {
                f.label(x, 95.0, 48.0, &format!("{v:.3}"));
            }
            let choose = |model: &mut OpenModel, kinds: [&[usize]; 5], mode| {
                let p = model.doc.pmx();
                let corners = kinds[1].iter().flat_map(|n| &p.faces[n * 3..n * 3 + 3]).map(|v| *v as usize);
                let set = SelectionSet {
                    vertices: kinds[0].iter().copied().chain(corners).collect(),
                    bones: kinds[2].to_vec(),
                    bodies: kinds[3].to_vec(),
                    joints: kinds[4].to_vec(),
                    ..SelectionSet::default()
                };
                set.apply(model, mode);
            };
            let only = |page: usize, list: &'_ [usize]| -> [Vec<usize>; 5] {
                let mut kinds: [Vec<usize>; 5] = Default::default();
                kinds[page] = list.to_vec();
                kinds
            };
            if f.press(172.0, 77.0, 50.0, 23.0, t!("Выбр")) {
                let kinds = only(state.page, &state.taken[state.page]);
                choose(model, kinds.each_ref().map(Vec::as_slice), mode);
            }
            if f.press(172.0, 104.0, 50.0, 23.0, t!("Всё")) {
                choose(model, state.taken.each_ref().map(Vec::as_slice), mode);
            }
            f.label(6.0, 122.0, 160.0, &t!("В списке: {}", state.taken[state.page].len()));
            let rect = f.at(4.0, 137.0, 219.0, 273.0);
            f.tabs(rect, &[t!("Верш"), t!("Полиг"), t!("Кости"), t!("Кркс"), t!("Прив")], &mut state.page);
            let p = model.doc.pmx();
            let (tab, own) = (KINDS[state.page], &state.taken[state.page]);
            let text = |n: usize| row_text(p, tab, own[n]);
            let picked = |v: u32| model.vertex_selection.get(v as usize).copied().unwrap_or(false);
            let chosen = |n: usize| match tab {
                Tab::Vertices => picked(own[n] as u32),
                Tab::Faces => p.faces[own[n] * 3..own[n] * 3 + 3].iter().all(|v| picked(*v)),
                _ => tab.list().is_some_and(|l| model.selection.get(l).contains(own[n])),
            };
            let rows = Rows {
                count: own.len(),
                text: &text,
                chosen: &chosen,
                main: None,
                reveal: false,
                marked: None,
                checks: None,
                colors: None,
                many: false,
            };
            let rect = f.at(5.0, 160.0, 217.0, 249.0);
            if let Some((n, _)) = f.c.list(t!("Собранное помощником"), rect, &rows, None) {
                let kinds = only(state.page, &[own[n]]);
                choose(model, kinds.each_ref().map(Vec::as_slice), mode);
            }
        });
        self.dialogs.sets = open;
        self.sets_files(save, load);
    }

    /// Ползунки морфов по панелям, как в просмотре трансформаций.
    pub(in crate::app) fn old_morphs(&mut self, ctx: &egui::Context) {
        if !self.dialogs.morphs || !self.legacy() {
            return;
        }
        let Some(model) = &mut self.model else { return };
        let mut open = true;
        let state = &mut self.form.paint;
        tool(ctx, t!("Регулятор морфа"), vec2(246.0, 334.0), &mut open, |f| {
            f.menus(246.0, |ui| {
                ui.menu_button(t!("Правка"), |ui| {
                    if ui.button(t!("Обнулить все")).clicked() {
                        model.morph_weights.fill(0.0);
                    }
                });
            });
            let rect = f.at(1.0, 25.0, 244.0, 308.0);
            let before = state.morph_page;
            f.tabs(rect, &[t!("Все"), t!("Брови"), t!("Глаза"), t!("Губы"), t!("Другое")], &mut state.morph_page);
            if before != state.morph_page {
                state.morph_top = 0.0;
            }
            let morphs = &model.doc.pmx().morphs;
            let own = |panel: pmx::MorphPanel| match state.morph_page {
                0 => true,
                1 => panel == pmx::MorphPanel::Eyebrow,
                2 => panel == pmx::MorphPanel::Eye,
                3 => panel == pmx::MorphPanel::Mouth,
                _ => !matches!(panel, pmx::MorphPanel::Eyebrow | pmx::MorphPanel::Eye | pmx::MorphPanel::Mouth),
            };
            let shown: Vec<usize> = (0..morphs.len()).filter(|i| own(morphs[*i].panel)).collect();
            const FIT: usize = 7;
            let most = shown.len().saturating_sub(FIT) as f32;
            let bar = f.at(231.0, 50.0, 12.0, 280.0);
            if let Some(v) = f.c.scrollbar("ползунки морфов", bar, state.morph_top, FIT as f32, shown.len() as f32) {
                state.morph_top = v;
            }
            let wheel = f.at(1.0, 47.0, 244.0, 286.0);
            if f.c.ui.rect_contains_pointer(wheel) {
                state.morph_top -= f.c.ui.input(|i| i.smooth_scroll_delta().y) / 40.0;
            }
            state.morph_top = state.morph_top.clamp(0.0, most);
            for (row, morph) in shown.into_iter().skip(state.morph_top.round() as usize).take(FIT).enumerate() {
                let y = 52.0 + 40.0 * row as f32;
                let name = &morphs[morph].name;
                f.name(10.0, y, 160.0, name);
                let Some(value) = model.morph_weights.get_mut(morph) else { continue };
                if let Some(v) = f.track(&t!("Морф {}", name), (6.0, y + 15.0, 166.0, 20.0), *value, (0.0, 1.0)) {
                    *value = (v * 100.0).round() / 100.0;
                }
                if let Some(v) = f.num(&t!("Сила: {}", name), 174.0, y + 14.0, 50.0, *value) {
                    *value = v;
                }
            }
        });
        self.dialogs.morphs = open;
    }
}

/// Номера выбранного: вершины, грани, кости, тела, соединения.
fn collect(model: &OpenModel) -> [Vec<usize>; 5] {
    let p = model.doc.pmx();
    let of = |list| {
        let mut all = model.selection.get(list).all();
        all.sort_unstable();
        all
    };
    let chosen = |v: &u32| model.vertex_selection.get(*v as usize).copied().unwrap_or(false);
    let faces = p.faces.as_chunks::<3>().0.iter().enumerate().filter(|(_, f)| f.iter().all(chosen)).map(|(n, _)| n).collect();
    [model.selected_vertices(), faces, of(List::Bones), of(List::Bodies), of(List::Joints)]
}

/// Четыре кости и их доли: числами или точкой на площадке.
fn four(f: &mut Form<'_>, t: &mut crate::vertices::VertexTools, bones: &[String], chosen: &[usize]) {
    f.group(204.0, 43.0, 187.0, 190.0, "BDEF4");
    let shares = [(210.0, 62.0, 86.0), (303.0, 62.0, 86.0), (210.0, 204.0, 180.0), (303.0, 204.0, 180.0)];
    for (n, (x, y, field)) in shares.into_iter().enumerate() {
        let now = usize::try_from(t.four[n].0 + 1).ok().filter(|b| *b < bones.len());
        if let Some(b) = f.combo(&t!("Кость {} из четырёх", n + 1), x, y, 84.0, bones, now) {
            t.four[n].0 = b as i32 - 1;
        }
        let x = if n % 2 == 0 { x } else { 347.0 };
        if let Some(v) = f.num(&t!("Доля {} из четырёх", n + 1), x, field, 40.0, (t.four[n].1 * 1000.0).round() / 10.0) {
            t.four[n].1 = (v / 100.0).clamp(0.0, 1.0);
        }
    }
    if f.press(208.0, 112.0, 40.0, 23.0, t!("Взять")) {
        for (slot, place) in t.four.iter_mut().enumerate() {
            place.0 = chosen.get(slot).map_or(-1, |b| *b as i32);
        }
    }
    let total = t.four.iter().map(|w| w.1).sum::<f32>().max(1e-6);
    let mut at = Vec2::new((t.four[1].1 + t.four[3].1) / total, (t.four[2].1 + t.four[3].1) / total);
    let mut moved = f.press(208.0, 144.0, 40.0, 23.0, "50");
    if moved {
        at = Vec2::splat(0.5);
    }
    let pad = f.at(256.0, 110.0, 84.0, 64.0);
    let response = f.c.ui.interact(pad, f.c.ui.scope_id().with("доли четырёх костей"), egui::Sense::click_and_drag());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Slider, true, t!("Доли четырёх костей")));
    if let Some(spot) = response.interact_pointer_pos().filter(|_| response.dragged() || response.clicked()) {
        let part = (spot - pad.min) / pad.size();
        (at, moved) = (Vec2::new(part.x, part.y).clamp(Vec2::ZERO, Vec2::ONE), true);
    }
    if f.check(264.0, 88.0, 76.0, "BDEF2", t.only_two) {
        t.only_two ^= true;
        moved = true;
    }
    if moved {
        if t.only_two {
            at.y = 0.0;
        }
        let (x, y) = (at.x, at.y);
        for (place, share) in t.four.iter_mut().zip([(1.0 - x) * (1.0 - y), x * (1.0 - y), (1.0 - x) * y, x * y]) {
            place.1 = share;
        }
    }
    let painter = f.c.ui.painter();
    painter.rect(pad, 0.0, Color32::WHITE, Stroke::new(1.0, Color32::from_gray(130)), StrokeKind::Inside);
    let spot = pad.min + vec2(at.x, at.y) * pad.size();
    painter.line_segment([pos2(spot.x, pad.top()), pos2(spot.x, pad.bottom())], Stroke::new(1.0, Color32::from_gray(200)));
    painter.line_segment([pos2(pad.left(), spot.y), pos2(pad.right(), spot.y)], Stroke::new(1.0, Color32::from_gray(200)));
    painter.circle_filled(spot, 4.0, Color32::from_rgb(220, 60, 40));
}
