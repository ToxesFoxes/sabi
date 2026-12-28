//! Небольшие окна прежнего вида: имена, теги, копирование UV и область декали.

use pmx_doc::names::{self, Language};
use pmx_doc::ops::classic;
use pmx_doc::tags;

use super::tool::tool;
use super::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Swap {
    #[default]
    Japanese,
    ToEnglish,
    English,
}

pub(in crate::app) struct Little {
    // Имена.
    list: List,
    in_order: bool,
    swap: Swap,
    set_english: bool,
    text: String,
    copy_name: bool,
    standard: bool,
    // Теги.
    tag: String,
    value: String,
    place: usize,
    breaks: [bool; 2],
    // Копирование UV и декаль.
    from: usize,
    to: usize,
    corner: Option<[f32; 2]>,
}

impl Default for Little {
    fn default() -> Self {
        Self {
            list: List::Bones,
            in_order: false,
            swap: Swap::Japanese,
            set_english: false,
            text: String::new(),
            copy_name: true,
            standard: true,
            tag: "readme".to_owned(),
            value: String::new(),
            place: 1,
            breaks: [true, false],
            from: 0,
            to: 1,
            corner: None,
        }
    }
}

const LISTS: [(List, &str, f32, f32); 7] = [
    (List::Materials, "Мат.", 23.0, 137.0),
    (List::Bones, "Кости", 76.0, 137.0),
    (List::Morphs, "Морф", 134.0, 137.0),
    (List::Frames, "Контр.", 190.0, 137.0),
    (List::Bodies, "Каркс", 23.0, 160.0),
    (List::Joints, "Прив", 76.0, 160.0),
    (List::SoftBodies, "Мягкие тела", 134.0, 160.0),
];

/// Строки «было, стало». Пустое и повторное не в счёт.
fn pairs(text: &str) -> Vec<(&str, &str)> {
    let mut all: Vec<(&str, &str)> = Vec::new();
    for (from, to) in text.lines().filter_map(|l| l.split_once(',')).map(|(a, b)| (a.trim(), b.trim())) {
        if !from.is_empty() && !to.is_empty() && !all.iter().any(|(own, _)| *own == from) {
            all.push((from, to));
        }
    }
    all
}

/// Записать имена списка: по парам «было, стало» или подряд, строка за строкой.
fn rename(p: &mut Pmx, list: List, text: &str, in_order: bool, find: Language, put: Language) -> usize {
    let own = names::names(p, list, find);
    let mut new = names::names(p, list, put);
    if in_order {
        new.iter_mut().zip(text.lines().map(str::trim)).filter(|(_, l)| !l.is_empty()).for_each(|(n, l)| *n = l.to_owned());
    } else {
        let table: std::collections::HashMap<&str, &str> = pairs(text).into_iter().collect();
        for (n, own) in new.iter_mut().zip(&own) {
            if let Some(to) = table.get(own.trim()) {
                *n = (*to).to_owned();
            }
        }
    }
    names::set_names(p, list, put, &new).unwrap_or(0)
}

impl App {
    pub(in crate::app) fn old_little(&mut self, ctx: &egui::Context) {
        if !self.legacy() || self.model.is_none() {
            return;
        }
        self.old_names(ctx);
        self.old_tags(ctx);
        self.frames_ui(ctx);
        self.old_copy_uv(ctx);
        self.old_decal(ctx);
    }

    fn old_names(&mut self, ctx: &egui::Context) {
        if !self.names.open {
            return;
        }
        let Some(model) = &mut self.model else { return };
        let (s, dictionary) = (&mut self.form.little, self.names.dictionary());
        let (mut open, mut said) = (true, None);
        tool(ctx, t!("Коррекция имён"), vec2(372.0, 521.0), &mut open, |f| {
            f.menus(372.0, |ui| {
                ui.menu_button(t!("Правка"), |ui| {
                    if ui.button(t!("Сброс")).clicked() {
                        s.text.clear();
                    }
                    ui.separator();
                    let english = if s.set_english { Language::English } else { Language::Japanese };
                    let count =
                        if ui.button(t!("Имена каркасов из костей")).clicked() {
                            Some(model.doc.edit("Имена тел по костям", List::Bodies.sections(), |p| {
                                names::bodies_from_bones(p, english)
                            }))
                        } else if ui.button(t!("Имена привязок из каркаса А")).clicked() {
                            let s = List::Joints.sections();
                            Some(model.doc.edit("Имена соединений по телам", s, |p| {
                                names::joints_from_bodies(p, english, false)
                            }))
                        } else if ui.button(t!("Имена привязок из каркаса Б")).clicked() {
                            let s = List::Joints.sections();
                            Some(model.doc.edit("Имена соединений по телам", s, |p| {
                                names::joints_from_bodies(p, english, true)
                            }))
                        } else {
                            None
                        };
                    said = count.map(|n| t!("Изменено имён: {}", n));
                });
            });
            let about = match (s.in_order, s.swap) {
                (true, _) => [t!("Имена подряд, по одному на строку:"), t!("[имя 0]"), t!("[имя 1]")],
                (_, Swap::ToEnglish) => {
                    [t!("Английские имена по японским:"), t!("[японское 0], [английское 0]"), t!("[японское 1], [английское 1]")]
                }
                _ => [t!("Замена имён целиком:"), t!("[было 0], [стало 0]"), t!("[было 1], [стало 1]")],
            };
            for (n, line) in about.into_iter().enumerate() {
                f.label(13.0, 38.0 + 17.0 * n as f32, 350.0, line);
            }
            f.label(13.0, 92.0, 350.0, t!("Пустые строки пропускаются."));
            f.group(7.0, 117.0, 261.0, 64.0, t!("Цель"));
            for (list, title, x, y) in LISTS {
                if f.radio(x, y, 56.0 + if x == 134.0 && y > 150.0 { 40.0 } else { 0.0 }, crate::i18n::tr(title), s.list == list) {
                    s.list = list;
                }
            }
            let (find, put) = match (s.in_order, s.swap, s.set_english) {
                (true, _, false) | (false, Swap::Japanese, _) => (Language::Japanese, Language::Japanese),
                (false, Swap::ToEnglish, _) => (Language::Japanese, Language::English),
                _ => (Language::English, Language::English),
            };
            if f.press(288.0, 135.0, 75.0, 23.0, t!("Имена")) {
                s.text = names::names(model.doc.pmx(), s.list, find).join("\n");
            }
            f.group(7.0, 187.0, 94.0, 71.0, t!("Метод"));
            for (y, title, on) in [(208.0, t!("Замена"), false), (231.0, t!("Послед."), true)] {
                if f.radio(23.0, y, 72.0, title, s.in_order == on) {
                    s.in_order = on;
                }
            }
            f.group(107.0, 187.0, 150.0, 71.0, t!("Замена"));
            f.when(!s.in_order, |f| {
                for (y, title, on) in
                    [(200.0, "JP → JP", Swap::Japanese), (219.0, "JP → EN", Swap::ToEnglish), (237.0, "EN → EN", Swap::English)]
                {
                    if f.radio(118.0, y, 128.0, title, s.swap == on) {
                        s.swap = on;
                    }
                }
            });
            f.group(263.0, 187.0, 100.0, 71.0, t!("Порядок"));
            f.when(s.in_order, |f| {
                for (y, title, on) in [(208.0, "JP", false), (231.0, "EN", true)] {
                    if f.radio(272.0, y, 70.0, title, s.set_english == on) {
                        s.set_english = on;
                    }
                }
            });
            let rect = f.at(7.0, 264.0, 356.0, 178.0);
            if let Some(v) = f.area(t!("Имена по строкам"), rect, &s.text) {
                s.text = v;
            }
            if f.press(15.0, 448.0, 106.0, 23.0, t!("Словарь")) {
                (s.in_order, s.swap) = (false, Swap::ToEnglish);
                let own = names::names(model.doc.pmx(), s.list, Language::Japanese);
                let to = |name: &String| dictionary.translate(name).filter(|_| s.standard).or_else(|| s.copy_name.then(|| name.clone()));
                s.text = own.iter().filter_map(|n| Some(format!("{n}, {}", to(n)?))).collect::<Vec<_>>().join("\n");
            }
            for (y, title, on) in [
                (475.0, t!("Копировать яп. имя, если нет в словаре"), &mut s.copy_name),
                (493.0, t!("Имена костей и морфов MMD"), &mut s.standard),
            ] {
                if f.check(15.0, y, 268.0, title, *on) {
                    *on ^= true;
                }
            }
            if f.press(288.0, 457.0, 75.0, 23.0, t!("Пуск")) {
                let count =
                    model.doc.edit("Имена списком", s.list.sections(), |p| rename(p, s.list, &s.text, s.in_order, find, put));
                said = Some(t!("Изменено имён: {}", count));
            }
        });
        self.names.open = open;
        if let Some(text) = said {
            self.say(text);
        }
    }

    fn old_tags(&mut self, ctx: &egui::Context) {
        if self.tag_rows.is_none() {
            return;
        }
        let Some(model) = &mut self.model else { return };
        let s = &mut self.form.little;
        let mut open = true;
        tool(ctx, t!("Редактор тегов"), vec2(393.0, 253.0), &mut open, |f| {
            let chosen = model.selection.material.all();
            if s.place == 2 && chosen.is_empty() {
                s.place = 1;
            }
            let p = model.doc.pmx();
            let now = match s.place {
                0 => &p.info.comment,
                1 => &p.info.comment_en,
                _ => &p.materials[chosen[0]].memo,
            };
            f.label(19.0, 21.0, 46.0, t!("Тег:"));
            if let Some(v) = f.line(t!("Имя тега"), 67.0, 18.0, 121.0, &s.tag) {
                s.tag = v.trim().replace(['<', '>', '/'], "");
            }
            if f.press(245.0, 16.0, 125.0, 23.0, t!("Очистить")) {
                s.value.clear();
            }
            f.label(19.0, 51.0, 46.0, t!("Знач:"));
            if let Some(v) = f.line(t!("Значение тега"), 67.0, 48.0, 303.0, &s.value) {
                s.value = v;
            }
            let values: Vec<String> = tags::list(now).into_iter().filter(|(name, _)| *name == s.tag).map(|(_, v)| v).collect();
            f.when(!values.is_empty(), |f| {
                let picked = f.combo(t!("Записанные значения"), 267.0, 73.0, 103.0, &values, (!values.is_empty()).then_some(0));
                if let Some(n) = picked.or(f.press(234.0, 71.0, 29.0, 23.0, "↑").then_some(0)) {
                    s.value.clone_from(&values[n]);
                }
            });
            let full = if s.tag.is_empty() { String::new() } else { format!("<{0}>{1}</{0}>", s.tag, s.value) };
            f.label(19.0, 95.0, 120.0, t!("Строка тега:"));
            f.when(false, |f| drop(f.line(t!("Готовая строка"), 41.0, 110.0, 329.0, &full)));
            f.group(32.0, 146.0, 122.0, 95.0, t!("Куда добавить"));
            for (n, (y, title)) in
                [(164.0, t!("Комментарий (JP)")), (186.0, t!("Комментарий (EN)")), (214.0, t!("Материал"))].into_iter().enumerate()
            {
                f.when(n < 2 || !chosen.is_empty(), |f| {
                    if f.radio(37.0, y, 114.0, title, s.place == n) {
                        s.place = n;
                    }
                });
            }
            for (n, (x, title)) in [(164.0, t!("С новой строки")), (270.0, t!("Строка после"))].into_iter().enumerate()
            {
                if f.check(x, 155.0, 104.0, title, s.breaks[n]) {
                    s.breaks[n] ^= true;
                }
            }
            f.label(292.0, 188.0, 98.0, t!("※Возможны дубли"));
            f.when(!full.is_empty(), |f| {
                if f.press(164.0, 183.0, 122.0, 23.0, t!("Добавить теги")) {
                    let [before, after] = s.breaks.map(|on| if on { "\r\n" } else { "" });
                    let (added, place) = (format!("{before}{full}{after}"), s.place);
                    model.doc.edit("Теги модели", Sections::INFO | Sections::MATERIALS, |p| match place {
                        0 => p.info.comment += &added,
                        1 => p.info.comment_en += &added,
                        _ => chosen.iter().for_each(|m| p.materials[*m].memo += &added),
                    });
                }
            });
        });
        if !open {
            self.tag_rows = None;
        }
    }

    fn old_copy_uv(&mut self, ctx: &egui::Context) {
        if !self.dialogs.copy_uv {
            return;
        }
        let s = &mut self.form.little;
        let (mut open, mut done, mut cancel) = (true, false, false);
        tool(ctx, t!("Копирование UV"), vec2(254.0, 84.0), &mut open, |f| {
            let names = ["UV", "UV1", "UV2", "UV3", "UV4"].map(str::to_owned);
            for (x, title, value) in [(13.0, t!("Откуда"), &mut s.from), (142.0, t!("Куда"), &mut s.to)] {
                if let Some(n) = f.combo(title, x, 15.0, 100.0, &names, Some(*value)) {
                    *value = n;
                }
            }
            f.label(119.0, 18.0, 17.0, ">>");
            done = f.press(116.0, 49.0, 60.0, 23.0, "OK");
            cancel = f.press(182.0, 49.0, 60.0, 23.0, t!("Отмена"));
        });
        self.dialogs.copy_uv = open && !done && !cancel;
        if done {
            let (from, to) = (s.from, s.to);
            self.count_edit("Скопировать UV", Sections::VERTICES | Sections::HEADER, |p, v, _| classic::copy_uv(p, v, from, to));
        }
    }

    fn old_decal(&mut self, ctx: &egui::Context) {
        if !self.dialogs.decal {
            return;
        }
        let Some(model) = &self.model else { return };
        let p = model.doc.pmx();
        let texture = model.selection.material.primary().and_then(|m| usize::try_from(p.materials.get(m)?.texture).ok());
        let (area, pictures, corner) = (&mut self.classic.decal, &mut self.dialogs.pictures, &mut self.form.little.corner);
        let (mut open, mut done) = (true, false);
        tool(ctx, t!("Область декали"), vec2(345.0, 313.0), &mut open, |f| {
            for (n, title, lx, ly, x, y) in [
                (0, "U-", 8.0, 8.0, 33.0, 12.0),
                (2, "V-", 8.0, 22.0, 98.0, 12.0),
                (1, "U+", 184.0, 243.0, 209.0, 242.0),
                (3, "V+", 184.0, 257.0, 274.0, 242.0),
            ] {
                f.label(lx, ly, 19.0, title);
                if let Some(v) = f.num(&t!("Область {}", title), x, y, 59.0, (area[n] * 1000.0).round() / 1000.0) {
                    area[n] = v;
                }
            }
            if f.press(253.0, 8.0, 80.0, 23.0, t!("Сброс")) {
                *area = [0.0, 1.0, 0.0, 1.0];
            }
            let rect = f.at(12.0, 37.0, 321.0, 199.0);
            if let Some((picture, _)) = texture.and_then(|t| pictures.picture(ctx, model, t)) {
                f.c.ui.painter().image(picture.id(), rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            }
            let id = f.c.ui.scope_id().with("область декали");
            let response = f.c.ui.interact(rect, id, egui::Sense::drag());
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, t!("Область на картинке")));
            let share = |at: egui::Pos2| {
                let part = ((at - rect.min) / rect.size()).clamp(egui::Vec2::ZERO, egui::Vec2::splat(1.0));
                [part.x, part.y]
            };
            if response.drag_started() {
                *corner = f.c.ui.input(|i| i.pointer.press_origin()).map(share);
            }
            if let (Some(a), Some(b)) = (*corner, response.interact_pointer_pos().filter(|_| response.dragged()).map(share)) {
                *area = [a[0].min(b[0]), a[0].max(b[0]), a[1].min(b[1]), a[1].max(b[1])];
            }
            let spot = |u: f32, v: f32| rect.min + vec2(u, v) * rect.size();
            let painter = f.c.ui.painter().with_clip_rect(rect);
            painter.rect_stroke(rect, 0.0, Stroke::new(1.0, Color32::from_gray(130)), StrokeKind::Inside);
            let frame = Rect::from_two_pos(spot(area[0], area[2]), spot(area[1], area[3]));
            painter.rect_stroke(frame, 0.0, Stroke::new(1.5, Color32::RED), StrokeKind::Inside);
            f.label(10.0, 257.0, 165.0, t!("※Можно тянуть рамку."));
            done = f.press(258.0, 278.0, 75.0, 23.0, "OK");
        });
        self.dialogs.decal = open && !done;
    }
}

impl Dialogs {
    /// Просмотр текстур: полоса размеров сверху, картинка и её размер снизу.
    /// Возвращает, просят ли открыть файл в редакторе.
    pub(in crate::app) fn old_texture(&mut self, ui: &mut Ui, model: &OpenModel) -> bool {
        let names = &model.doc.pmx().textures;
        let mut edit = false;
        let shown = self.pictures.picture(ui.ctx(), model, self.shown);
        let full = shown.as_ref().map(|(_, [w, h])| vec2(*w as f32, *h as f32));
        ui.horizontal(|ui| {
            for (title, zoom) in [(t!("По окну"), 0.0), ("100%", 1.0), ("50%", 0.5), ("200%", 2.0)] {
                if ui.selectable_label(self.zoom == zoom, title).clicked() {
                    self.zoom = zoom;
                }
            }
            ui.separator();
            if ui.button(t!("Обновить")).clicked() {
                self.pictures = Default::default();
            }
            edit = ui.button(t!("Открыть в редакторе")).clicked();
        });
        egui::ComboBox::from_id_salt("текстура для просмотра")
            .width(ui.available_width())
            .selected_text(names.get(self.shown).map_or("—", String::as_str))
            .show_ui(ui, |ui| {
                for (n, name) in names.iter().enumerate() {
                    ui.selectable_value(&mut self.shown, n, format!("{n} : {name}"));
                }
            })
            .response
            .widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, t!("Текстура")));
        egui::Panel::bottom("размер текстуры").show(ui, |ui| {
            ui.label(full.map_or_else(|| "—".to_owned(), |s| format!("{} × {}", s.x, s.y)));
        });
        if let (Some((picture, _)), Some(full)) = (shown, full) {
            let room = ui.available_size().max(vec2(16.0, 16.0));
            let size = if self.zoom > 0.0 { full * self.zoom / ui.pixels_per_point() } else { full * (room / full).min_elem() };
            egui::ScrollArea::both().auto_shrink(false).show(ui, |ui| {
                ui.add(egui::Image::new(&picture).fit_to_exact_size(size).alt_text(t!("Картинка текстуры")));
            });
        } else {
            ui.weak(t!("Картинка не читается: файла нет или формат неизвестен."));
        }
        edit
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_replaced_by_pairs_and_in_order() {
        let bones = ["頭", "首", "腰"].map(|n| pmx::Bone { name: n.into(), ..pmx::Bone::default() }).into();
        let mut p = Pmx { bones, ..Pmx::default() };
        let (jp, en) = (Language::Japanese, Language::English);
        assert_eq!(rename(&mut p, List::Bones, "首, neck\n頭,head\n首, other\nпусто,", false, jp, en), 2);
        assert_eq!(p.bones.iter().map(|b| b.name_en.as_str()).collect::<Vec<_>>(), ["head", "neck", ""]);
        assert_eq!(rename(&mut p, List::Bones, "a\n\nc\nd", true, jp, jp), 2);
        assert_eq!(p.bones.iter().map(|b| b.name.as_str()).collect::<Vec<_>>(), ["a", "首", "c"]);
    }
}
