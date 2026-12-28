//! «Маскировка», «Параметры отображения» и «Управление выделением» прежнего вида.

use super::tool::tool;
use super::*;
use crate::app::handle::HandleMode;
use crate::app::legacy::menu_row;
use crate::app::select::{KINDS, SelectTool};
use crate::settings::{Display, OldMode, OldShadow};

/// Стороны карты теней, из которых выбирают.
const SHADOW_SIZES: [u32; 4] = [512, 1024, 2048, 4096];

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
    shadow: bool,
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

impl FormState {
    /// Маскировка снята: видны все вершины.
    pub fn forget_mask(&mut self) {
        self.look.mask = MaskBy::Nothing;
    }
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

    /// Оставить видимыми только вершины этого морфа, как если бы его отметили в «Маскировке».
    pub(in crate::app) fn mask_to_morph(&mut self, morph: usize) {
        let count = self.model.as_ref().map_or(0, |m| m.doc.pmx().morphs.len());
        self.form.look.mask = MaskBy::Morphs;
        self.form.look.morphs = (0..count).map(|m| m == morph).collect();
        self.apply_mask(MaskBy::Morphs);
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
        let mut next = *self.settings.show();
        let mut page = self.form.look.page;
        let mut wish = None;
        tool(ctx, t!("Параметры отображения"), vec2(239.0, 371.0), &mut open, |f| {
            f.menus(239.0, |ui| {
                ui.menu_button(t!("Файл"), |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    for (n, label) in ["Открыть|O", "Сохранить как…|A", "Сохранить|S", "", "Сбросить всё|I", "", "Изменить Mip-текстуру|M"]
                        .into_iter()
                        .enumerate()
                    {
                        if label.is_empty() {
                            ui.separator();
                        } else if menu_row(ui, label, "", None, true).clicked() {
                            ui.close();
                            wish = Some(n);
                        }
                    }
                });
            });
            let rect = f.at(1.0, 23.0, 237.0, 347.0);
            f.tabs(rect, &["  1  ", "  2  ", "  3  ", "  4  "], &mut page);
            match page {
                0 => self.display_first(f, &mut next),
                1 => self.display_second(f, &mut next),
                2 => self.display_third(f, &mut next),
                _ => display_fourth(f, &mut next),
            }
        });
        self.form.look.page = page;
        self.dialogs.display = open;
        if next != *self.settings.show() {
            *self.settings.show_mut() = next;
            self.store_settings();
        }
        if let Some(wish) = wish {
            self.display_menu(wish, ctx);
        }
    }

    pub(in crate::app) fn open_old_shadow(&mut self) {
        self.form.look.shadow = true;
    }

    /// «Параметры тени».
    pub(in crate::app) fn old_shadow_ui(&mut self, ctx: &egui::Context) {
        if !self.form.look.shadow || !self.legacy() {
            return;
        }
        let mut open = true;
        let mut next = self.settings.show().old.shadow;
        let s = &mut next;
        tool(ctx, t!("Параметры тени"), vec2(264.0, 309.0), &mut open, |f| {
            f.label(17.0, 15.0, 88.0, t!("Размер:"));
            let names = SHADOW_SIZES.map(|n| format!("{n}x{n}"));
            let now = SHADOW_SIZES.iter().position(|n| *n == s.size);
            if let Some(n) = f.combo(t!("Размер карты теней"), 109.0, 12.0, 109.0, &names, now) {
                s.size = SHADOW_SIZES[n];
            }
            if f.check(20.0, 43.0, 87.0, t!("Размытие"), s.blur) {
                s.blur ^= true;
            }
            f.label(110.0, 45.0, 76.0, t!("Порог видим :"));
            if let Some(v) = f.num(t!("Порог видимости"), 188.0, 42.0, 47.0, s.margin * 1000.0) {
                s.margin = v * 0.001;
            }
            f.group(10.0, 67.0, 242.0, 129.0, t!("Сила тени"));
            let two = |v: f32| format!("{v:.2}");
            for (y, title, name, value, most, text) in [
                (87.0, t!("Сила"), t!("Сила размытия"), &mut s.spread, 100.0, (|v| format!("{v:.0}")) as fn(f32) -> String),
                (112.0, t!("Собственная"), t!("Сила собственной тени"), &mut s.own, 1.0, two),
                (137.0, t!("Падающая"), t!("Сила падающей тени"), &mut s.floor, 1.0, two),
            ] {
                f.label(20.0, y + 3.0, 78.0, title);
                if let Some(v) = f.track(name, (98.0, y + 3.0, 83.0, 18.0), *value, (0.0, most)) {
                    let step = most * 0.01;
                    *value = (v / step).round() * step;
                }
                if let Some(v) = f.num_as(name, 188.0, y, 47.0, text(*value)) {
                    *value = v;
                }
            }
            if f.press(163.0, 164.0, 79.0, 23.0, t!("Сброс")) {
                let usual = OldShadow::default();
                (s.spread, s.own, s.floor) = (usual.spread, usual.own, usual.floor);
            }
            f.group(10.0, 202.0, 242.0, 95.0, t!("Область действия"));
            for (x, w, title, manual) in [(25.0, 82.0, t!("Выбрать"), true), (110.0, 130.0, t!("Автоматически"), false)]
            {
                if f.radio(x, 219.0, w, title, s.manual == manual) {
                    s.manual = manual;
                }
            }
            f.when(s.manual, |f| {
                f.label(25.0, 248.0, 39.0, t!("Центр:"));
                for (n, (x, axis)) in [(78.0, "x:"), (134.0, "y:"), (188.0, "z:")].into_iter().enumerate() {
                    f.label(x - 14.0, 248.0, 13.0, axis);
                    if let Some(v) = f.num(&format!("{} {axis}", t!("Центр тени")), x, 245.0, 33.0, s.middle[n]) {
                        s.middle[n] = v;
                    }
                }
                f.label(25.0, 273.0, 45.0, t!("Диап:"));
                if let Some(v) = f.num(t!("Размер области тени"), 71.0, 270.0, 48.0, s.range) {
                    s.range = v;
                }
            });
        });
        self.form.look.shadow = open;
        if next != self.settings.show().old.shadow {
            self.settings.show_mut().old.shadow = next;
            self.store_settings();
        }
    }

    fn display_menu(&mut self, wish: usize, ctx: &egui::Context) {
        let dialog = || rfd::FileDialog::new().add_filter(t!("Параметры отображения"), &["json"]);
        match wish {
            0 => {
                let Some(path) = dialog().pick_file() else { return };
                match std::fs::read(path).ok().and_then(|bytes| serde_json::from_slice::<Display>(&bytes).ok()) {
                    Some(show) => {
                        *self.settings.show_mut() = show;
                        self.store_settings();
                    }
                    None => self.error = Some(t!("Не удалось прочитать.").to_owned()),
                }
            }
            1 => {
                let Some(path) = dialog().set_file_name("view.json").save_file() else { return };
                let written = serde_json::to_vec_pretty(self.settings.show()).map_err(std::io::Error::other);
                if let Err(e) = written.and_then(|bytes| std::fs::write(path, bytes)) {
                    self.error = Some(e.to_string());
                }
            }
            2 => self.confirm(t!("Перезаписать стандартные настройки?"), ctx, |a, _| a.store_settings()),
            4 => {
                *self.settings.show_mut() = Display::classic();
                (self.show_bones, self.show_bodies, self.show_joints) = (true, false, false);
                (self.show_grid, self.show_edges) = (true, true);
                self.vertex_tools.facing_only = false;
                self.camera.set_flat_classic(false, self.settings.show().fov);
                self.store_settings();
            }
            _ => self.toggle_mipmaps(),
        }
    }

    fn display_first(&mut self, f: &mut Form<'_>, d: &mut Display) {
        let mut background = d.background.unwrap_or([1.0; 3]);
        f.label(19.0, 63.0, 50.0, t!("Фон:"));
        if f.paint(t!("Цвет фона"), 70.0, 56.0, 41.0, 25.0, &mut background) {
            d.background = Some(background);
        }
        f.label(122.0, 63.0, 47.0, t!("Окруж:"));
        f.paint(t!("Окружающий свет"), 170.0, 56.0, 41.0, 25.0, &mut d.old.ambient);
        f.label(19.0, 102.0, 50.0, t!("Свет:"));
        f.paint(t!("Цвет света"), 70.0, 94.0, 41.0, 25.0, &mut d.light_color);
        if f.press(141.0, 102.0, 79.0, 23.0, t!("Сброс")) {
            let usual = Display::classic();
            (d.light, d.light_color) = (usual.light, usual.light_color);
        }
        f.group(12.0, 127.0, 208.0, 95.0, t!("Направление освещения"));
        for (n, (axis, y)) in [("X", 146.0), ("Y", 169.0), ("Z", 194.0)].into_iter().enumerate() {
            f.label(26.0, y + 3.0, 18.0, &format!("{axis} :"));
            let name = t!("Направление света {}", axis);
            if let Some(v) = f.track(&name, (50.0, y + 3.0, 101.0, 18.0), d.light[n], (-1.0, 1.0)) {
                d.light[n] = (v * 100.0).round() / 100.0;
            }
            if let Some(v) = f.num(&name, 157.0, y, 47.0, d.light[n]) {
                d.light[n] = v;
            }
        }
        f.group(12.0, 232.0, 211.0, 121.0, t!("Отображение"));
        for (x, y, w, title, flag) in [
            (30.0, 252.0, 56.0, t!("Кости"), &mut self.show_bones),
            (87.0, 252.0, 56.0, t!("Верш"), &mut d.points),
            (144.0, 252.0, 78.0, t!("Выдел вер"), &mut d.marks),
            (30.0, 277.0, 112.0, t!("Скрытые кости"), &mut d.hidden_bones),
            (144.0, 277.0, 78.0, t!("Полигоны"), &mut d.old.faces),
            (30.0, 302.0, 56.0, t!("Норм"), &mut d.normals),
            (90.0, 302.0, 130.0, t!("Выдел. нормали"), &mut d.old.chosen_normals),
            (30.0, 327.0, 65.0, t!("Каркас1"), &mut self.show_bodies),
            (96.0, 327.0, 69.0, t!("Каркас2"), &mut d.old.solids),
            (167.0, 327.0, 54.0, t!("Прив"), &mut self.show_joints),
        ] {
            if f.check(x, y - 1.0, w, title, *flag) {
                *flag ^= true;
            }
        }
    }

    fn display_second(&mut self, f: &mut Form<'_>, d: &mut Display) {
        f.group(11.0, 56.0, 210.0, 104.0, t!("Перспектива"));
        let flat = self.camera.is_flat();
        if f.toggle(24.0, 74.0, 44.0, 22.0, t!("Выкл"), flat) {
            self.toggle_flat();
        }
        if f.check(70.0, 77.0, 95.0, t!("Диапазон Z"), d.old.auto_depth) {
            d.old.auto_depth ^= true;
        }
        if f.press(166.0, 71.0, 52.0, 23.0, t!("Сброс")) {
            let usual = Display::classic();
            (d.fov, d.old.depth) = (usual.fov, usual.old.depth);
        }
        f.label(23.0, 108.0, 53.0, t!("Угол обз:"));
        let name = t!("Угол обзора");
        if let Some(v) = f.track(name, (76.0, 106.0, 99.0, 19.0), d.fov, (1.0, 180.0)) {
            d.fov = v.round();
        }
        if let Some(v) = f.num(name, 175.0, 105.0, 40.0, d.fov) {
            d.fov = v.clamp(1.0, 180.0);
        }
        f.label(28.0, 136.0, 50.0, t!("Диап. Z:"));
        if let Some(v) = f.num(t!("Ближняя граница"), 78.0, 133.0, 55.0, d.old.depth[0]) {
            d.old.depth[0] = v.clamp(0.001, d.old.depth[1] * 0.99);
        }
        f.label(139.0, 136.0, 11.0, "-");
        if let Some(v) = f.num(t!("Дальняя граница"), 152.0, 133.0, 63.0, d.old.depth[1]) {
            d.old.depth[1] = v.max(d.old.depth[0] * 1.01);
        }
        f.group(11.0, 168.0, 210.0, 128.0, t!("Режим отображения"));
        for (x, y, w, title, mode) in [
            (24.0, 189.0, 54.0, t!("Норм"), OldMode::Solid),
            (78.0, 189.0, 80.0, t!("Плоский"), OldMode::Flat),
            (24.0, 213.0, 54.0, t!("Сетка"), OldMode::Wire),
            (78.0, 213.0, 62.0, t!("Сетка+"), OldMode::SolidWire),
            (141.0, 213.0, 78.0, t!("Сетка2"), OldMode::EdgeWire),
            (24.0, 238.0, 60.0, t!("Вес"), OldMode::Weight),
            (87.0, 238.0, 132.0, t!("Тип веса"), OldMode::WeightType),
            (24.0, 265.0, 44.0, "UV", OldMode::Uv),
            (69.0, 265.0, 42.0, "UV+", OldMode::Uva),
        ] {
            if f.radio(x, y - 1.0, w, title, d.old.mode == mode) {
                d.old.mode = mode;
            }
        }
        let names = ["UVA1", "UVA2", "UVA3", "UVA4"].map(str::to_owned);
        if let Some(n) = f.combo(t!("Дополнительные UV"), 111.0, 263.0, 64.0, &names, Some(d.old.uva)) {
            d.old.uva = n;
        }
        if f.check(177.0, 265.0, 42.0, "W1", d.old.fixed_w) {
            d.old.fixed_w ^= true;
        }
        f.group(11.0, 303.0, 210.0, 50.0, t!("Размер контура"));
        if f.check(24.0, 326.0, 48.0, t!("Вкл"), self.show_edges) {
            self.show_edges ^= true;
        }
        let name = t!("Толщина контура");
        if let Some(v) = f.track(name, (71.0, 325.0, 99.0, 19.0), d.edge_scale, (0.0, 10.0)) {
            d.edge_scale = (v * 10.0).round() / 10.0;
        }
        if let Some(v) = f.num(name, 176.0, 325.0, 37.0, d.edge_scale) {
            d.edge_scale = v.max(0.0);
        }
    }

    fn display_third(&mut self, f: &mut Form<'_>, d: &mut Display) {
        f.group(12.0, 59.0, 113.0, 40.0, t!("Тип цвета"));
        if f.check(31.0, 75.0, 90.0, t!("Тун-шейдер"), d.old.shaded) {
            d.old.shaded ^= true;
        }
        f.group(131.0, 59.0, 91.0, 40.0, t!("Сглаживание"));
        let levels = ["None", "4x"].map(str::to_owned);
        if let Some(n) = f.combo(t!("Сглаживание"), 146.0, 74.0, 63.0, &levels, Some(usize::from(d.old.smooth))) {
            d.old.smooth = n == 1;
        }
        f.group(12.0, 107.0, 210.0, 45.0, t!("Оси и сетка"));
        if f.check(27.0, 126.0, 52.0, t!("Вкл"), self.show_grid) {
            self.show_grid ^= true;
        }
        if f.check(81.0, 126.0, 42.0, t!("За"), d.old.grid_behind) {
            d.old.grid_behind ^= true;
        }
        f.label(123.0, 128.0, 65.0, t!("Лин(0.5～)"));
        if let Some(v) = f.num(t!("Шаг сетки"), 188.0, 125.0, 28.0, d.old.grid_step) {
            d.old.grid_step = v.clamp(0.5, 50.0);
        }
        f.group(12.0, 158.0, 210.0, 70.0, t!("Тун-шейдер"));
        for (n, (x, title)) in [(25.0, t!("Выкл")), (103.0, t!("Тип 1")), (163.0, t!("Тип 2"))].into_iter().enumerate() {
            if f.radio(x, 177.0, 57.0, title, usize::from(d.old.toon) == n) {
                d.old.toon = n as u8;
            }
        }
        if f.check(26.0, 201.0, 100.0, t!("Сфера"), d.old.sphere) {
            d.old.sphere ^= true;
        }
        f.group(12.0, 234.0, 210.0, 51.0, t!("Тень"));
        for (x, w, title, flag) in [(25.0, 72.0, t!("Падающ"), &mut d.ground_shadow), (98.0, 68.0, t!("Своя"), &mut d.self_shadow)]
        {
            if f.check(x, 255.0, w, title, *flag) {
                *flag ^= true;
            }
        }
        if f.press(168.0, 252.0, 49.0, 23.0, t!("Настр")) {
            self.form.look.shadow = true;
        }
        f.group(12.0, 291.0, 211.0, 69.0, t!("Отображение вершин"));
        for (x, y, w, title, flag) in [
            (25.0, 311.0, 91.0, t!("Цвет верш"), &mut d.old.weight_colors),
            (117.0, 311.0, 102.0, t!("Вес кости"), &mut d.old.weighted_only),
            (25.0, 336.0, 95.0, t!("Спереди"), &mut self.vertex_tools.facing_only),
            (121.0, 336.0, 98.0, t!("Полигон"), &mut d.old.front_by_face),
        ] {
            if f.check(x, y, w, title, *flag) {
                *flag ^= true;
            }
        }
    }

    pub(in crate::app) fn old_select(&mut self, ctx: &egui::Context) {
        let mut open = true;
        tool(ctx, t!("Управление выделением"), vec2(189.0, 403.0), &mut open, |f| {
            f.group(10.0, 12.0, 167.0, 80.0, t!("Цель"));
            for (kind, (x, y, w, title)) in KINDS.into_iter().zip([
                (25.0, 32.0, 43.0, t!("Верш")),
                (70.0, 32.0, 48.0, t!("Полиг")),
                (120.0, 32.0, 48.0, t!("Кости")),
                (25.0, 60.0, 43.0, t!("Кркс")),
                (70.0, 60.0, 68.0, t!("Привязки")),
            ]) {
                if f.toggle(x, y, w, 22.0, title, self.kind_on(kind)) {
                    self.toggle_kind(kind);
                }
            }
            f.group(10.0, 98.0, 167.0, 163.0, t!("Область"));
            for (x, y, w, sign, title, by) in [
                (21.0, 119.0, 74.0, "・", t!("Точка"), SelectTool::Point),
                (96.0, 119.0, 78.0, "△", t!("Полиг"), SelectTool::Face),
                (21.0, 142.0, 74.0, "□", t!("Квадр"), SelectTool::Rect),
                (21.0, 166.0, 74.0, "δ", t!("Своб"), SelectTool::Lasso),
                (21.0, 189.0, 74.0, "○", t!("Круг"), SelectTool::Circle),
                (96.0, 189.0, 78.0, "Φ", t!("Центр"), SelectTool::Ring),
                (21.0, 237.0, 74.0, "×", t!("Откл"), SelectTool::Off),
            ] {
                if f.radio(x, y - 1.0, w, &format!("{sign} {title}"), self.view.tool == by) {
                    self.set_tool(by);
                }
            }
            if f.check(106.0, 137.0, 68.0, t!("Перед"), self.vertex_tools.facing_only) {
                self.vertex_tools.facing_only ^= true;
            }
            if f.check(106.0, 156.0, 68.0, t!("Вкл"), self.old.auto_face) {
                self.old.auto_face ^= true;
            }
            f.label(15.0, 214.0, 53.0, t!("Размер:"));
            if let Some(v) = f.num(t!("Радиус круга"), 70.0, 211.0, 66.0, self.view.radius) {
                self.view.radius = v.round().max(1.0);
            }
            const SIZES: [f32; 7] = [5.0, 10.0, 15.0, 20.0, 50.0, 100.0, 200.0];
            let sizes = SIZES.map(|s| s.to_string());
            let now = SIZES.iter().position(|s| *s == self.view.radius);
            if let Some(n) = f.combo(t!("Готовые радиусы"), 136.0, 211.0, 18.0, &sizes, now) {
                self.view.radius = SIZES[n];
            }
            f.group(10.0, 267.0, 167.0, 123.0, t!("Операция обработки"));
            if f.check(23.0, 290.0, 140.0, t!("Включить"), self.view.gizmo) {
                self.toggle_handle();
            }
            let names = HandleMode::ALL.map(|(_, label)| crate::i18n::tr(label.split('|').next().unwrap_or(label)).to_owned());
            let now = HandleMode::ALL.iter().position(|(mode, _)| *mode == self.old.handle.mode);
            if let Some(n) = f.combo(t!("Действие манипулятора"), 22.0, 316.0, 144.0, &names, now) {
                self.old.handle.mode = HandleMode::ALL[n].0;
            }
            if f.check(50.0, 343.0, 124.0, t!("Скрыть при работе"), self.old.handle.shy) {
                self.old.handle.shy ^= true;
            }
            f.label(14.0, 366.0, 36.0, t!("Разм"));
            if let Some(v) = f.track(t!("Размер манипулятора"), (51.0, 366.0, 99.0, 18.0), self.old.handle.size, (0.0, 2.0))
            {
                self.old.handle.size = (v * 100.0).round() / 100.0;
            }
            f.label(149.0, 366.0, 26.0, &format!("{:.2}", self.old.handle.size));
        });
        self.dialogs.select = open;
    }
}

fn display_fourth(f: &mut Form<'_>, d: &mut Display) {
    f.group(12.0, 53.0, 211.0, 106.0, t!("Вершины и Нормали"));
    f.label(17.0, 75.0, 58.0, t!("Размер:"));
    if let Some(v) = f.num(t!("Размер точек"), 78.0, 72.0, 37.0, d.dot_size) {
        d.dot_size = v.clamp(0.1, 100.0);
        d.mark_size = d.dot_size;
    }
    f.label(122.0, 75.0, 52.0, t!("Длина:"));
    if let Some(v) = f.num(t!("Длина нормалей"), 176.0, 72.0, 37.0, d.normal_length) {
        d.normal_length = v;
    }
    f.group(12.0, 165.0, 211.0, 110.0, t!("Каркас и Привязки"));
    f.label(117.0, 188.0, 55.0, t!("Ось:"));
    if let Some(v) = f.num(t!("Длина осей каркаса"), 178.0, 185.0, 37.0, d.old.body_axes) {
        d.old.body_axes = v.max(0.0);
    }
    f.label(116.0, 217.0, 62.0, t!("Привязки:"));
    if let Some(v) = f.num(t!("Размер привязок"), 178.0, 214.0, 37.0, d.old.joint_size) {
        d.old.joint_size = v.max(0.0);
    }
    f.group(12.0, 281.0, 211.0, 80.0, t!("Другое"));
    f.label(25.0, 333.0, 45.0, t!("Прозр:"));
    if let Some(v) = f.num(t!("Непрозрачность выбранных полигонов"), 72.0, 330.0, 37.0, (d.old.face_alpha * 100.0).round() / 100.0)
    {
        d.old.face_alpha = v.clamp(0.0, 1.0);
    }
    let old = &mut d.old;
    let [body, moving, _, chosen_body] = &mut old.body_colors;
    for (x, y, title, name, color) in [
        (17.0, 97.0, t!("Верш:"), t!("Цвет вершин"), &mut d.dot_color),
        (122.0, 97.0, t!("Норм:"), t!("Цвет нормалей"), &mut old.normal_color),
        (17.0, 128.0, t!("Выдел:"), t!("Цвет выбранных вершин"), &mut d.mark_color),
        (122.0, 128.0, t!("Выдел:"), t!("Цвет выбранных нормалей"), &mut old.chosen_normal_color),
        (17.0, 180.0, t!("Полигоны:"), t!("Цвет каркаса"), body),
        (17.0, 211.0, t!("Каркас:"), t!("Цвет физического каркаса"), moving),
        (17.0, 242.0, t!("Полигоны:"), t!("Цвет выбранного каркаса"), chosen_body),
        (117.0, 242.0, t!("Выдел:"), t!("Цвет выбранной привязки"), &mut old.joint_color),
        (25.0, 299.0, t!("Полиг:"), t!("Цвет выбранных полигонов"), &mut old.face_color),
        (122.0, 299.0, t!("Сетка:"), t!("Цвет рёбер"), &mut d.wire_color),
        (117.0, 330.0, t!("Без веса"), t!("Цвет вершин без веса"), &mut old.none_color),
    ] {
        f.label(x, y + 6.0, 55.0, title);
        f.paint(name, if x < 100.0 { 72.0 } else { 172.0 }, y, 41.0, 25.0, color);
    }
}
