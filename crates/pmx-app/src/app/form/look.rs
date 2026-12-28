//! «Маскировка», «Параметры отображения» и «Управление выделением» прежнего вида.

use pmx_render::gizmo::Mode;

use super::tool::tool;
use super::*;
use crate::app::select::{KINDS, SelectTool};
use crate::settings::Display;

/// По чему решают, что скрыто.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum MaskBy {
    #[default]
    Nothing,
    /// Видны вершины с номерами от и до.
    Range,
    /// Видны вершины, которые держатся на отмеченных костях.
    Bones,
    /// Видны вершины отмеченных морфов.
    Morphs,
    Materials,
}

/// Что окна помнят между кадрами.
#[derive(Default)]
pub(in crate::app) struct Look {
    mask: MaskBy,
    range: [usize; 2],
    bones: Vec<bool>,
    morphs: Vec<bool>,
    /// Какие материалы были скрыты, пока их показ не включили на время.
    stash: Option<Vec<bool>>,
    page: usize,
}

/// Какие вершины остаются видны.
fn shown_vertices(p: &Pmx, look: &Look) -> Vec<bool> {
    let on = |list: &[bool], i: usize| list.get(i).copied().unwrap_or(false);
    match look.mask {
        MaskBy::Nothing | MaskBy::Materials => vec![true; p.vertices.len()],
        MaskBy::Range => {
            let [from, to] = look.range;
            (0..p.vertices.len()).map(|v| (from.min(to)..=from.max(to)).contains(&v)).collect()
        }
        MaskBy::Bones => {
            let held =
                |v: &pmx::Vertex| pmx_doc::weights::influences(&v.skinning).iter().any(|(b, _)| *b >= 0 && on(&look.bones, *b as usize));
            p.vertices.iter().map(held).collect()
        }
        MaskBy::Morphs => {
            let mut shown = vec![false; p.vertices.len()];
            for morph in (0..p.morphs.len()).filter(|m| on(&look.morphs, *m)) {
                for vertex in pmx_doc::morphs::vertices(p, morph) {
                    if let Some(shown) = shown.get_mut(vertex) {
                        *shown = true;
                    }
                }
            }
            shown
        }
    }
}

/// Материалы, у которых выбраны вершины хотя бы одной грани; с `whole` — вся грань.
fn chosen_materials(p: &Pmx, chosen: &[bool], whole: bool) -> Vec<bool> {
    let mut found = vec![false; p.materials.len()];
    let chosen = |v: &u32| chosen.get(*v as usize).copied().unwrap_or(false);
    for t in mesh::triangles(p) {
        let corners = &p.faces[t.start..t.start + 3];
        let hit = if whole { corners.iter().all(chosen) } else { corners.iter().any(chosen) };
        if let (true, Some(found)) = (hit, t.material.and_then(|m| found.get_mut(m))) {
            *found = true;
        }
    }
    found
}

impl App {
    fn apply_mask(&mut self, from: MaskBy) {
        let look = &self.form.look;
        let Some(model) = &mut self.model else { return };
        if from == MaskBy::Materials && look.mask != MaskBy::Materials {
            model.hidden.fill(false);
        }
        let masked = shown_vertices(model.doc.pmx(), look).iter().map(|shown| !shown).collect();
        model.set_mask(masked);
    }

    pub(in crate::app) fn old_mask(&mut self, ctx: &egui::Context) {
        let (mut open, mut wish, mut asked, mut changed) = (true, None, Vec::new(), false);
        let undo = [self.undo_name().is_some(), self.redo_name().is_some()];
        let Some(model) = &mut self.model else { return };
        let look = &mut self.form.look;
        let before = look.mask;
        let p = model.doc.pmx();
        look.bones.resize(p.bones.len(), false);
        look.morphs.resize(p.morphs.len(), false);
        tool(ctx, t!("Маскировка"), vec2(209.0, 341.0), &mut open, |f| {
            f.menus(209.0, |ui| {
                ui.menu_button(t!("Правка"), |ui| {
                    for (title, on) in ["Отменить", "Повторить"].into_iter().zip(undo) {
                        if ui.add_enabled(on, egui::Button::new(crate::i18n::tr(title))).clicked() {
                            wish = Some(title);
                        }
                    }
                    ui.separator();
                    let some = model.vertex_selection.contains(&true);
                    for (title, whole, take) in [
                        (t!("Материалы выбранных вершин"), false, true),
                        (t!("Материалы выбранных граней"), true, true),
                        (t!("Без материалов выбранных граней"), true, false),
                    ] {
                        if ui.add_enabled(some, egui::Button::new(title)).clicked() {
                            look.mask = MaskBy::Materials;
                            let found = chosen_materials(p, &model.vertex_selection, whole);
                            for (hidden, found) in model.hidden.iter_mut().zip(found) {
                                *hidden = if take { !found } else { *hidden || found };
                            }
                            changed = true;
                        }
                    }
                });
                ui.menu_button(t!("Кость"), |ui| {
                    if ui.button(t!("Отметить выбранные кости")).clicked() {
                        look.mask = MaskBy::Bones;
                        look.bones.iter_mut().enumerate().for_each(|(i, on)| *on = model.selection.bone.contains(i));
                        changed = true;
                    }
                    if ui.button(t!("Снять все отметки")).clicked() {
                        look.bones.fill(false);
                        changed = true;
                    }
                });
            });
            for (x, y, w, title, by) in [
                (5.0, 28.0, 110.0, t!("Без маски"), MaskBy::Nothing),
                (5.0, 50.0, 58.0, t!("Верш"), MaskBy::Range),
                (5.0, 72.0, 110.0, t!("Вес"), MaskBy::Bones),
                (126.0, 72.0, 80.0, t!("Морф"), MaskBy::Morphs),
                (5.0, 94.0, 58.0, t!("Матер"), MaskBy::Materials),
            ] {
                if f.radio(x, y, w, title, look.mask == by) {
                    look.mask = by;
                    changed = true;
                }
            }
            f.when(look.mask == MaskBy::Range, |f| {
                for (n, (x, name)) in [(66.0, t!("Маска: от вершины")), (146.0, t!("Маска: до вершины"))].into_iter().enumerate()
                {
                    if let Some(v) = f.int(name, x, 49.0, 53.0, look.range[n] as i32) {
                        look.range[n] = v.max(0) as usize;
                        changed = true;
                    }
                }
            });
            f.label(125.0, 53.0, 20.0, t!("до"));
            f.when(look.mask == MaskBy::Materials, |f| {
                if f.toggle(66.0, 92.0, 53.0, 22.0, t!("Показ"), look.stash.is_none()) {
                    // Отжатая кнопка на время показывает всё, не теряя отметок.
                    match look.stash.take() {
                        Some(hidden) if hidden.len() == model.hidden.len() => model.hidden = hidden,
                        Some(_) => {}
                        None => look.stash = Some(std::mem::replace(&mut model.hidden, vec![false; p.materials.len()])),
                    }
                }
            });
            f.when(!matches!(look.mask, MaskBy::Nothing | MaskBy::Range), |f| {
                for (x, sign, value) in [(123.0, "+", Some(true)), (150.0, "-", Some(false)), (177.0, "±", None)] {
                    if f.press(x, 92.0, 26.0, 23.0, sign) {
                        let set = |on: &mut bool| *on = value.unwrap_or(!*on);
                        match look.mask {
                            MaskBy::Bones => look.bones.iter_mut().for_each(set),
                            MaskBy::Morphs => look.morphs.iter_mut().for_each(set),
                            // Список скрытого хранит обратное показу.
                            _ => model.hidden.iter_mut().for_each(|h| *h = !value.unwrap_or(*h)),
                        }
                        changed = true;
                    }
                }
            });
            let rect = f.at(13.0, 118.0, 185.0, 214.0);
            let none = |_: usize| false;
            match look.mask {
                MaskBy::Bones => {
                    let names = numbered(p.bones.iter().map(|b| b.name.as_str()));
                    if let Some(i) = f.checks(t!("Кости маски"), rect, &names, &|i| look.bones[i], &none, None) {
                        look.bones[i] ^= true;
                        changed = true;
                    }
                }
                MaskBy::Morphs => {
                    let names = numbered(p.morphs.iter().map(|m| m.name.as_str()));
                    if let Some(i) = f.checks(t!("Морфы маски"), rect, &names, &|i| look.morphs[i], &none, None) {
                        look.morphs[i] ^= true;
                        changed = true;
                    }
                }
                by => f.when(by == MaskBy::Materials, |f| {
                    let names = numbered(p.materials.iter().map(|m| m.name.as_str()));
                    let hidden = look.stash.as_ref().filter(|s| s.len() == names.len()).unwrap_or(&model.hidden);
                    let shown = |i: usize| !hidden.get(i).copied().unwrap_or(false);
                    let mut menu = |ui: &mut Ui| super::super::menus::of_mask(ui, &mut asked);
                    let picked =
                        f.checks(t!("Материалы маски"), rect, &names, &shown, &|i| model.selection.material.contains(i), Some(&mut menu));
                    if let Some(i) = picked {
                        let hidden = look.stash.as_mut().filter(|s| s.len() == names.len()).unwrap_or(&mut model.hidden);
                        hidden[i] ^= true;
                        // Меню правой кнопки работает с этой строкой.
                        model.selection.material.set(Some(i));
                    }
                }),
            }
        });
        self.dialogs.mask = open;
        if changed {
            if before != self.form.look.mask {
                self.form.look.stash = None;
            }
            self.apply_mask(before);
        }
        self.grant(asked, ctx);
        if let Some(title) = wish {
            self.run_command(title, ctx);
        }
    }

    pub(in crate::app) fn old_display(&mut self, ctx: &egui::Context) {
        let mut open = true;
        let mut next = self.settings.clone();
        let d = &mut next.display;
        let mut background = crate::theme::view_background(&self.settings, false);
        let mut page = self.form.look.page;
        tool(ctx, t!("Параметры отображения"), vec2(239.0, 371.0), &mut open, |f| {
            f.menus(239.0, |ui| {
                ui.menu_button(t!("Файл"), |ui| {
                    if ui.button(t!("Сбросить всё")).clicked() {
                        *d = Display::default();
                    }
                });
            });
            let rect = f.at(1.0, 23.0, 237.0, 347.0);
            f.tabs(rect, &["  1  ", "  2  ", "  3  ", "  4  "], &mut page);
            match page {
                0 => self.display_first(f, d, &mut background),
                1 => self.display_second(f, d),
                2 => self.display_third(f, d),
                _ => display_fourth(f, d),
            }
        });
        self.form.look.page = page;
        self.dialogs.display = open;
        if next != self.settings {
            self.change_settings(next, ctx);
        }
    }

    fn display_first(&mut self, f: &mut Form<'_>, d: &mut Display, background: &mut [f32; 3]) {
        f.label(19.0, 63.0, 50.0, t!("Фон:"));
        if f.paint(t!("Цвет фона"), 70.0, 56.0, 41.0, 25.0, background) {
            d.background = Some(*background);
        }
        f.label(19.0, 101.0, 50.0, t!("Свет:"));
        f.paint(t!("Цвет света"), 70.0, 94.0, 41.0, 25.0, &mut d.light_color);
        if f.press(141.0, 102.0, 79.0, 23.0, t!("Сброс")) {
            let usual = Display::default();
            (d.light, d.light_color) = (usual.light, usual.light_color);
        }
        f.group(12.0, 127.0, 208.0, 95.0, t!("Направление освещения"));
        for (n, axis) in ["X", "Y", "Z"].into_iter().enumerate() {
            let y = 146.0 + 24.0 * n as f32;
            f.label(26.0, y + 3.0, 18.0, &format!("{axis} :"));
            let name = t!("Направление света {}", axis);
            if let Some(v) = f.track(&name, (48.0, y, 104.0, 20.0), d.light[n], (-1.0, 1.0)) {
                d.light[n] = v;
            }
            if let Some(v) = f.num(&name, 157.0, y, 47.0, d.light[n]) {
                d.light[n] = v;
            }
        }
        f.group(12.0, 232.0, 211.0, 121.0, t!("Отображение"));
        let bones = self.show_bones || self.kind_on(Tab::Bones);
        let bodies = self.show_bodies || self.kind_on(Tab::Bodies);
        let joints = self.show_joints || self.kind_on(Tab::Joints);
        for (x, w, title, kind, on) in [
            (30.0, 56.0, t!("Кости"), Tab::Bones, bones),
            (30.0, 110.0, t!("Каркас"), Tab::Bodies, bodies),
            (144.0, 76.0, t!("Прив"), Tab::Joints, joints),
        ] {
            let y = if kind == Tab::Bones { 251.0 } else { 326.0 };
            if f.check(x, y, w, title, on) {
                let flag = match kind {
                    Tab::Bones => &mut self.show_bones,
                    Tab::Bodies => &mut self.show_bodies,
                    _ => &mut self.show_joints,
                };
                *flag = !on;
                // Кнопкой вида они включены тоже: снятая галочка прячет их совсем.
                if on && self.kind_on(kind) {
                    self.toggle_kind(kind);
                }
            }
        }
        for (x, y, w, title, flag) in [
            (87.0, 251.0, 56.0, t!("Верш"), &mut d.points),
            (144.0, 251.0, 78.0, t!("Выдел вер"), &mut d.marks),
            (30.0, 276.0, 112.0, t!("Скрытые кости"), &mut d.hidden_bones),
            (30.0, 301.0, 56.0, t!("Норм"), &mut d.normals),
        ] {
            if f.check(x, y, w, title, *flag) {
                *flag ^= true;
            }
        }
    }

    fn display_second(&mut self, f: &mut Form<'_>, d: &mut Display) {
        f.group(11.0, 56.0, 210.0, 78.0, t!("Перспектива"));
        let flat = self.camera.is_flat();
        if f.toggle(24.0, 74.0, 60.0, 22.0, t!("Выкл"), flat) {
            self.camera.set_flat(!flat);
        }
        if f.press(153.0, 73.0, 65.0, 23.0, t!("Сброс")) {
            d.fov = Display::default().fov;
            self.camera.set_flat(false);
        }
        f.label(17.0, 108.0, 58.0, t!("Угол обз:"));
        let name = t!("Угол обзора");
        if let Some(v) = f.track(name, (76.0, 104.0, 99.0, 20.0), d.fov, (5.0, 120.0)) {
            d.fov = v.round();
        }
        if let Some(v) = f.num(name, 175.0, 105.0, 40.0, d.fov) {
            d.fov = v.clamp(5.0, 120.0);
        }
        f.group(11.0, 168.0, 210.0, 128.0, t!("Режим отображения"));
        use pmx_render::Shading as S;
        let heat = self.vertex_tools.heat;
        let plain = !heat && !d.wire;
        for (x, y, w, title, on, set) in [
            (24.0, 188.0, 54.0, t!("Норм"), plain && self.shading == S::Mmd, (S::Mmd, false, false, false)),
            (78.0, 188.0, 70.0, t!("Плоский"), plain && self.shading == S::Clay, (S::Clay, false, false, false)),
            (150.0, 188.0, 70.0, t!("Без света"), plain && self.shading == S::Unlit, (S::Unlit, false, false, false)),
            (24.0, 212.0, 54.0, t!("Сетка"), !heat && d.wire && d.wire_only, (self.shading, true, true, false)),
            (78.0, 212.0, 62.0, t!("Сетка+"), !heat && d.wire && !d.wire_only, (self.shading, true, false, false)),
            (24.0, 237.0, 60.0, t!("Вес"), heat, (self.shading, false, false, true)),
            (87.0, 237.0, 132.0, t!("Нормали цветом"), plain && self.shading == S::Normals, (S::Normals, false, false, false)),
            (24.0, 264.0, 60.0, "UV", plain && self.shading == S::Checker, (S::Checker, false, false, false)),
        ] {
            if f.radio(x, y, w, title, on) {
                (self.shading, d.wire, d.wire_only, self.vertex_tools.heat) = set;
            }
        }
        f.group(11.0, 303.0, 210.0, 50.0, t!("Размер контура"));
        if f.check(24.0, 326.0, 48.0, t!("Вкл"), self.show_edges) {
            self.show_edges ^= true;
        }
        let name = t!("Толщина контура");
        if let Some(v) = f.track(name, (71.0, 324.0, 104.0, 20.0), d.edge_scale, (0.1, 10.0)) {
            d.edge_scale = (v * 10.0).round() / 10.0;
        }
        if let Some(v) = f.num(name, 176.0, 325.0, 37.0, d.edge_scale) {
            d.edge_scale = v.clamp(0.1, 10.0);
        }
    }

    fn display_third(&mut self, f: &mut Form<'_>, d: &mut Display) {
        f.group(12.0, 59.0, 210.0, 45.0, t!("Оси и сетка"));
        if f.check(27.0, 78.0, 90.0, t!("Вкл"), self.show_grid) {
            self.show_grid ^= true;
        }
        f.group(12.0, 112.0, 210.0, 51.0, t!("Тень"));
        for (x, w, title, flag) in [(25.0, 90.0, t!("Падающая"), &mut d.ground_shadow), (118.0, 100.0, t!("Своя"), &mut d.self_shadow)]
        {
            if f.check(x, 134.0, w, title, *flag) {
                *flag ^= true;
            }
        }
        f.group(12.0, 171.0, 210.0, 69.0, t!("Отображение вершин"));
        for (y, title, flag) in [
            (192.0, t!("Поверхность цветом веса"), &mut self.vertex_tools.heat),
            (217.0, t!("Только лицевая сторона"), &mut self.vertex_tools.facing_only),
        ] {
            if f.check(25.0, y, 192.0, title, *flag) {
                *flag ^= true;
            }
        }
    }

    pub(in crate::app) fn old_select(&mut self, ctx: &egui::Context) {
        let mut open = true;
        tool(ctx, t!("Управление выделением"), vec2(189.0, 403.0), &mut open, |f| {
            f.group(10.0, 12.0, 167.0, 80.0, t!("Цель"));
            for (kind, (x, y, title)) in KINDS.into_iter().zip([
                (18.0, 32.0, t!("Верш")),
                (70.0, 32.0, t!("Полиг")),
                (122.0, 32.0, t!("Кости")),
                (18.0, 60.0, t!("Кркс")),
                (70.0, 60.0, t!("Прив")),
            ]) {
                if f.toggle(x, y, 49.0, 22.0, title, self.kind_on(kind)) {
                    self.toggle_kind(kind);
                }
            }
            f.group(10.0, 98.0, 167.0, 163.0, t!("Область"));
            for (x, y, w, title, by) in [
                (21.0, 118.0, 74.0, t!("Точка"), SelectTool::Point),
                (96.0, 118.0, 78.0, t!("Полигон"), SelectTool::Face),
                (21.0, 141.0, 74.0, t!("Квадр"), SelectTool::Rect),
                (21.0, 165.0, 74.0, t!("Своб"), SelectTool::Lasso),
                (21.0, 188.0, 74.0, t!("Круг"), SelectTool::Circle),
                (96.0, 188.0, 78.0, t!("Центр"), SelectTool::Ring),
                (21.0, 236.0, 74.0, t!("Откл"), SelectTool::Off),
            ] {
                if f.radio(x, y, w, title, self.view.tool == by) {
                    self.view.tool = by;
                }
            }
            if f.check(96.0, 141.0, 78.0, t!("Перед"), self.vertex_tools.facing_only) {
                self.vertex_tools.facing_only ^= true;
            }
            f.label(15.0, 214.0, 53.0, t!("Размер:"));
            if let Some(v) = f.num(t!("Радиус круга"), 70.0, 211.0, 84.0, self.view.radius) {
                self.view.radius = v.clamp(2.0, 500.0);
            }
            f.group(10.0, 267.0, 167.0, 123.0, t!("Операция обработки"));
            if f.check(23.0, 290.0, 140.0, t!("Включить"), self.view.gizmo) {
                self.view.gizmo ^= true;
            }
            let modes = [Mode::Move, Mode::Rotate, Mode::Scale];
            let names = [t!("Движение"), t!("Вращение"), t!("Размер")].map(str::to_owned);
            let now = modes.iter().position(|m| *m == self.gizmo.mode);
            if let Some(n) = f.combo(t!("Действие манипулятора"), 22.0, 316.0, 144.0, &names, now) {
                self.gizmo.mode = modes[n];
            }
            if f.check(23.0, 343.0, 146.0, t!("Скрыть при работе"), self.gizmo.shy) {
                self.gizmo.shy ^= true;
            }
            f.label(14.0, 366.0, 36.0, t!("Разм"));
            if let Some(v) = f.track(t!("Размер манипулятора"), (51.0, 363.0, 95.0, 20.0), self.gizmo.scale, (0.3, 2.0)) {
                self.gizmo.scale = (v * 100.0).round() / 100.0;
            }
            f.label(149.0, 366.0, 26.0, &format!("{:.2}", self.gizmo.scale));
        });
        self.dialogs.select = open;
        if !open {
            self.store_settings();
        }
    }
}

fn display_fourth(f: &mut Form<'_>, d: &mut Display) {
    f.group(12.0, 53.0, 211.0, 106.0, t!("Вершины и нормали"));
    f.label(17.0, 75.0, 58.0, t!("Размер:"));
    if let Some(v) = f.num(t!("Размер точек"), 78.0, 72.0, 37.0, d.dot_size) {
        d.dot_size = v.clamp(1.0, 20.0);
    }
    f.label(122.0, 75.0, 52.0, t!("Длина:"));
    if let Some(v) = f.num(t!("Длина нормалей"), 176.0, 72.0, 37.0, d.normal_length) {
        d.normal_length = v.clamp(0.01, 10.0);
    }
    f.label(17.0, 103.0, 53.0, t!("Верш:"));
    f.paint(t!("Цвет вершин"), 72.0, 97.0, 41.0, 25.0, &mut d.dot_color);
    f.label(17.0, 134.0, 53.0, t!("Выдел:"));
    f.paint(t!("Цвет выбранных вершин"), 72.0, 128.0, 41.0, 25.0, &mut d.mark_color);
    f.label(122.0, 134.0, 52.0, t!("Размер:"));
    if let Some(v) = f.num(t!("Размер выбранных точек"), 176.0, 131.0, 37.0, d.mark_size) {
        d.mark_size = v.clamp(1.0, 40.0);
    }
    f.group(12.0, 165.0, 211.0, 80.0, t!("Другое"));
    f.label(17.0, 190.0, 100.0, t!("Размер костей:"));
    if let Some(v) = f.num(t!("Размер костей"), 176.0, 187.0, 37.0, d.bone_size) {
        d.bone_size = v.clamp(6.0, 40.0);
    }
    f.label(17.0, 218.0, 100.0, t!("Сетка:"));
    f.paint(t!("Цвет рёбер"), 172.0, 212.0, 41.0, 25.0, &mut d.wire_color);
}
