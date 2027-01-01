//! Небольшие окна прежнего вида: имена, теги, копирование UV и область декали.

use pmx_doc::names::{self, Language};
use pmx_doc::ops::classic;
use pmx_doc::tags;

use super::tool::{Item, drop_rows, stretch, tool};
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
    /// Модель, какой она была до первой правки имён из открытого окна.
    changed: bool,
    before: u64,
    // Теги.
    tag: String,
    value: String,
    place: usize,
    breaks: [bool; 2],
    // Копирование UV и декаль.
    from: usize,
    to: usize,
    decal: Option<Decal>,
    /// Картинка, с которой окно декали закрыли в прошлый раз.
    image: Option<PathBuf>,
}

/// Область декали, пока открыто её окно.
struct Decal {
    area: [f32; 4],
    image: Option<PathBuf>,
    picture: Option<egui::TextureHandle>,
    /// Откуда тянут рамку.
    corner: Option<egui::Pos2>,
}

impl Decal {
    fn new(area: [f32; 4], image: Option<PathBuf>, ctx: &egui::Context) -> Self {
        let picture = image.as_deref().and_then(|path| super::frames::picture(ctx, path));
        Self { area, image, picture, corner: None }
    }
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
            changed: false,
            before: 0,
            tag: "readme".to_owned(),
            value: String::new(),
            place: 1,
            breaks: [true, false],
            from: 0,
            to: 1,
            decal: None,
            image: None,
        }
    }
}

impl Little {
    /// Окно имён старый редактор каждый раз создавал заново.
    fn forget_names(&mut self) {
        (self.list, self.in_order, self.swap, self.set_english) = (List::Bones, false, Swap::Japanese, false);
        (self.copy_name, self.standard, self.changed) = (true, true, false);
        self.text.clear();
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

/// Строка CSV: половины могут стоять в кавычках. С точки с запятой начинается пояснение.
fn split(line: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut rest = line.trim();
    if rest.is_empty() || rest.starts_with(';') {
        return parts;
    }
    loop {
        rest = rest.trim_start();
        let mut part = String::new();
        if let Some(quoted) = rest.strip_prefix('"') {
            let mut left = quoted.chars();
            while let Some(c) = left.next() {
                match c {
                    // Две кавычки подряд внутри — одна в имени.
                    '"' if left.as_str().starts_with('"') => {
                        left.next();
                        part.push('"');
                    }
                    '"' => break,
                    _ => part.push(c),
                }
            }
            rest = left.as_str();
        }
        let (tail, next) = rest.split_once(',').map_or((rest, None), |(tail, next)| (tail, Some(next)));
        part += tail.trim_end();
        parts.push(part.trim().to_owned());
        match next {
            Some(next) => rest = next,
            None => return parts,
        }
    }
}

fn quoted(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

/// Новые имена списка: по парам «было, стало» или строка за строкой. Пустое — «оставить как есть».
fn renamed(own: &[String], text: &str, in_order: bool) -> Vec<String> {
    if in_order {
        return text.lines().map(str::to_owned).collect();
    }
    let mut table = std::collections::HashMap::new();
    for parts in text.lines().map(split) {
        if let [from, to] = &parts[..]
            && !from.is_empty()
            && !to.is_empty()
        {
            table.entry(from.clone()).or_insert_with(|| to.clone());
        }
    }
    own.iter().map(|name| table.get(name).cloned().unwrap_or_default()).collect()
}

fn rename(p: &mut Pmx, list: List, new: &[String], put: Language) {
    let mut names = names::names(p, list, put);
    for (i, (name, new)) in names.iter_mut().zip(new).enumerate() {
        // Имена «Root» и «表情» зашиты в программы, их не трогают.
        let fixed = list == List::Frames && p.display_frames[i].special;
        if !new.is_empty() && !fixed {
            name.clone_from(new);
        }
    }
    let _ = names::set_names(p, list, put, &names);
}

#[derive(Clone, Copy)]
enum NameWish {
    Reset,
    Bones,
    /// Имена привязок по каркасу А или Б.
    Bodies(bool),
    List,
    Table,
    Run,
}

/// Словарь «стандартного преобразования»: `_data/EnTable.txt` рядом с программой, а без него — такой же встроенный.
fn usual_names() -> names::ExactTable {
    let own = super::kinds::beside("EnTable.txt").and_then(|path| std::fs::read(path).ok());
    own.map_or_else(names::ExactTable::standard, |bytes| names::ExactTable::parse(&csv::from_file_bytes(&bytes)))
}

impl App {
    pub(in crate::app) fn old_little(&mut self, ctx: &egui::Context) {
        if !self.legacy() || self.model.is_none() {
            return;
        }
        self.follow_mask(ctx);
        self.old_names(ctx);
        self.old_tags(ctx);
        self.frames_ui(ctx);
        self.old_copy_uv(ctx);
        self.old_decal(ctx);
    }

    fn old_names(&mut self, ctx: &egui::Context) {
        if !self.names.open {
            self.form.little.forget_names();
            return;
        }
        let Some(model) = &self.model else { return };
        let s = &mut self.form.little;
        if s.before != model.serial {
            (s.before, s.changed) = (model.serial, false);
        }
        let (mut open, mut wish) = (true, None);
        let edit = [
            Item::Row("Сброс|I", "", None, true, NameWish::Reset),
            Item::Line,
            Item::Row("Имя кости из каркаса|R", "", None, s.list == List::Bodies, NameWish::Bones),
            Item::Row("Имя привязки из каркаса А|A", "", None, s.list == List::Joints, NameWish::Bodies(false)),
            Item::Row("Имя привязки из каркаса Б|B", "", None, s.list == List::Joints, NameWish::Bodies(true)),
        ];
        tool(ctx, t!("Восстановление имён"), vec2(362.0, 555.0), &mut open, |f| {
            f.menus(362.0, |ui| drop_rows(ui, "Правка|E", &edit, &mut wish));
            let target = match s.list {
                List::Materials => t!("Материалы"),
                List::Bones => t!("Кости"),
                List::Morphs => t!("Морф"),
                List::Frames => t!("Контроллеры"),
                List::Bodies => t!("Каркасы"),
                List::Joints => t!("Привязки"),
                _ => t!("Мягкие тела"),
            };
            let about = match (s.in_order, s.swap) {
                (true, _) => [t!("■ Изменить всё..."), t!("[Цель0]   ※Пустые символы не допускаются"), t!("[Цель1]")],
                (_, Swap::ToEnglish) => {
                    [t!("■ Изменение имени..."), t!("[ЯпИмя0], [АнгИмя0]   ※Пустые строки не допускаются"), t!("[ЯпИмя1], [АнгИмя1]")]
                }
                _ => [t!("■ Замена в указанном формате..."), t!("[До0], [После0]   ※Пустые символы не допускаются"), t!("[До1], [После1]")],
            };
            f.label(10.0, 34.0, 350.0, &t!("○ Цель коррекции: {}", target));
            for (n, line) in about.into_iter().chain(["..."]).enumerate() {
                f.label(10.0, 60.0 + 13.0 * n as f32, 350.0, line);
            }
            f.group(2.0, 121.0, 261.0, 64.0, t!("Цель"));
            for (list, title, x, y) in LISTS {
                if f.radio(
                    x - 5.0,
                    y + 8.0,
                    56.0 + if x == 134.0 && y > 150.0 { 40.0 } else { 0.0 },
                    crate::i18n::tr(title),
                    s.list == list,
                ) {
                    s.list = list;
                }
            }
            if f.press(283.0, 142.0, 75.0, 23.0, t!("Имена")) {
                wish = Some(NameWish::List);
            }
            f.group(2.0, 197.0, 94.0, 71.0, t!("Метод"));
            for (y, title, on) in [(222.0, t!("Замена"), false), (247.0, t!("Послед."), true)] {
                if f.radio(18.0, y, 72.0, title, s.in_order == on) {
                    s.in_order = on;
                }
            }
            f.group(102.0, 197.0, 150.0, 71.0, t!("Замена"));
            f.when(!s.in_order, |f| {
                for (y, title, on) in
                    [(215.0, "JP → JP", Swap::Japanese), (236.0, "JP → EN", Swap::ToEnglish), (254.0, "EN → EN", Swap::English)]
                {
                    if f.radio(113.0, y, 128.0, title, s.swap == on) {
                        s.swap = on;
                    }
                }
            });
            f.group(258.0, 197.0, 100.0, 71.0, t!("Порядок"));
            f.when(s.in_order, |f| {
                for (y, title, on) in [(222.0, "JP", false), (247.0, "EN", true)] {
                    if f.radio(267.0, y, 70.0, title, s.set_english == on) {
                        s.set_english = on;
                    }
                }
            });
            let rect = f.at(2.0, 274.0, 356.0, 193.0);
            if let Some(v) = f.area(t!("Имена по строкам"), rect, &s.text) {
                s.text = v;
            }
            f.when(if s.in_order { s.set_english } else { s.swap == Swap::ToEnglish }, |f| {
                if f.press(11.0, 474.0, 104.0, 23.0, t!("Словарь")) {
                    wish = Some(NameWish::Table);
                }
                for (y, title, on) in [
                    (509.0, t!("Копир. яп. имя, если нет в словаре"), &mut s.copy_name),
                    (529.0, t!("Стандартное преобразование"), &mut s.standard),
                ] {
                    if f.check(10.0, y, 260.0, title, *on) {
                        *on ^= true;
                    }
                }
            });
            if f.press(284.0, 484.0, 73.0, 23.0, t!("Пуск")) {
                wish = Some(NameWish::Run);
            }
        });
        self.names.open = open;
        if let Some(wish) = wish {
            self.name_wish(wish, ctx);
        }
    }

    fn name_wish(&mut self, wish: NameWish, ctx: &egui::Context) {
        let Some(model) = &mut self.model else { return };
        let (p, s) = (model.doc.pmx(), &mut self.form.little);
        let (find, put) = match (s.in_order, s.swap, s.set_english) {
            (true, _, false) | (false, Swap::Japanese, _) => (Language::Japanese, Language::Japanese),
            (false, Swap::ToEnglish, _) => (Language::Japanese, Language::English),
            _ => (Language::English, Language::English),
        };
        let pairs = !s.in_order;
        let together = |own: Vec<String>, new: Vec<String>, pair: &dyn Fn(&str, &str) -> String| -> String {
            own.iter().zip(&new).map(|(own, new)| (if pairs { pair(own, new) } else { new.clone() }) + "\n").collect()
        };
        let plain = |own: &str, new: &str| format!("{own}, {new}");
        let japanese = |list| names::names(p, list, Language::Japanese);
        match wish {
            NameWish::Reset => self.confirm(t!("Вернуть в исходное состояние?"), ctx, |a, _| {
                let s = &mut a.form.little;
                s.text.clear();
                if std::mem::take(&mut s.changed) {
                    a.undo_model();
                }
            }),
            NameWish::Bones => {
                let new = p.rigid_bodies.iter().map(|b| item(&p.bones, b.bone).map(|b| b.name.clone()).unwrap_or_default());
                s.text = together(japanese(List::Bodies), new.collect(), &plain);
            }
            NameWish::Bodies(second) => {
                let of = |j: &pmx::Joint| if second { j.body_b } else { j.body_a };
                let new = p.joints.iter().map(|j| item(&p.rigid_bodies, of(j)).map(|b| b.name.clone()).unwrap_or_default());
                s.text = together(japanese(List::Joints), new.collect(), &plain);
            }
            NameWish::List => {
                let own = names::names(p, s.list, find);
                s.text = together(own, names::names(p, s.list, put), &|own, new| format!("{}, {}", quoted(own), quoted(new)));
            }
            NameWish::Table if s.standard => {
                self.confirm(t!("Автоматическая замена из японских названий. Продолжить?"), ctx, |a, _| a.fill_from_table(&usual_names()));
            }
            NameWish::Table => {
                let mut dialog = self.dialog_here().add_filter(t!("Текстовые файлы"), &["txt"]).add_filter(t!("Все файлы"), &["*"]);
                // В окне уже вписан обычный словарь, если он есть.
                if let Some(table) = super::kinds::beside("EnTable.txt").filter(|table| table.is_file())
                    && let Some(folder) = table.parent()
                {
                    dialog = dialog.set_directory(folder).set_file_name(file_name(&table));
                }
                let Some(path) = dialog.pick_file() else { return };
                match std::fs::read(path) {
                    Ok(bytes) => self.fill_from_table(&names::ExactTable::parse(&csv::from_file_bytes(&bytes))),
                    Err(e) => self.error = Some(e.to_string()),
                }
            }
            NameWish::Run => self.confirm(t!("Изменить текущие настройки?"), ctx, move |a, _| {
                let Some(model) = &mut a.model else { return };
                let s = &mut a.form.little;
                let new = renamed(&names::names(model.doc.pmx(), s.list, find), &s.text, s.in_order);
                let (list, before) = (s.list, model.doc.revision());
                // Всё, что сделано в открытом окне, отменяется одним шагом.
                if s.changed {
                    model.doc.extend("Имена списком", list.sections(), |p| rename(p, list, &new, put));
                } else {
                    model.doc.edit("Имена списком", list.sections(), |p| rename(p, list, &new, put));
                    s.changed = model.doc.revision() != before;
                }
                a.result(t!("Выполнено."));
            }),
        }
    }

    /// Английские имена из словаря.
    fn fill_from_table(&mut self, table: &names::ExactTable) {
        let Some(model) = &self.model else { return };
        let s = &mut self.form.little;
        s.text.clear();
        for own in names::names(model.doc.pmx(), s.list, Language::Japanese) {
            let new = table.get(&own).map(str::to_owned).or_else(|| s.copy_name.then(|| own.clone())).unwrap_or_default();
            s.text += &if s.in_order { new } else { format!("{own}, {new}") };
            s.text.push('\n');
        }
    }

    fn old_tags(&mut self, ctx: &egui::Context) {
        if self.tag_rows.is_none() {
            return;
        }
        let s = &mut self.form.little;
        let (mut open, mut add, mut erase) = (true, false, false);
        let full = |s: &Little| if s.tag.is_empty() { String::new() } else { format!("<{0}>{1}</{0}>", s.tag, s.value) };
        tool(ctx, t!("Редактор тегов"), vec2(393.0, 253.0), &mut open, |f| {
            // Строка тега следует за каждой набранной буквой.
            f.c.live = true;
            f.label(30.0, 21.0, 36.0, t!("Тег:"));
            let name = t!("Имя тега");
            if let Some(v) = f.line(name, 67.0, 18.0, 103.0, &s.tag) {
                s.tag = v;
            }
            let known = ["readme".to_owned()];
            let now = known.iter().position(|k| *k == s.tag);
            if let Some(n) = f.combo(&t!("Готовое: {}", name), 170.0, 18.0, 18.0, &known, now) {
                s.tag.clone_from(&known[n]);
            }
            erase = f.press(245.0, 16.0, 125.0, 23.0, t!("Очистить"));
            f.label(19.0, 51.0, 46.0, t!("Знач:"));
            if let Some(v) = f.line(t!("Значение тега"), 67.0, 48.0, 303.0, &s.value) {
                s.value = v;
            }
            // Этот список старый редактор ничем не заполнял, и стрелка только стирает значение.
            f.combo(t!("Записанные значения"), 267.0, 73.0, 103.0, &[], None);
            if f.press(234.0, 71.0, 29.0, 23.0, "↑") {
                s.value.clear();
            }
            let full = full(s);
            f.label(19.0, 95.0, 120.0, t!("Строка тега:"));
            if f.still(t!("Готовая строка"), 41.0, 110.0, 329.0, &full).double_clicked() && !full.is_empty() {
                f.c.ui.ctx().copy_text(full);
            }
            f.group(32.0, 146.0, 112.0, 95.0, t!("Куда добавить"));
            for (n, (y, title)) in
                [(164.0, t!("Комменты (JP)")), (186.0, t!("Комменты (EN)")), (214.0, t!("Материал"))].into_iter().enumerate()
            {
                // «Материал» закрыт и у старого редактора.
                f.when(n < 2, |f| {
                    if f.radio(37.0, y, 104.0, title, s.place == n) {
                        s.place = n;
                    }
                });
            }
            for (n, (x, w, title)) in
                [(160.0, 107.0, t!("Нов стр - Перед")), (270.0, 121.0, t!("Нов строка - После"))].into_iter().enumerate()
            {
                if f.check(x, 155.0, w, title, s.breaks[n]) {
                    s.breaks[n] ^= true;
                }
            }
            let ink = std::mem::replace(&mut f.c.ink, Color32::BLUE);
            f.label(285.0, 188.0, 105.0, t!("※Возможны дубли"));
            f.c.ink = ink;
            add = f.press(160.0, 183.0, 122.0, 23.0, t!("Добавить теги"));
        });
        if add {
            self.add_tag(&full(&self.form.little));
        }
        if erase {
            self.erase_tag(ctx);
        }
        if !open {
            self.tag_rows = None;
        }
    }

    fn add_tag(&mut self, full: &str) {
        if full.is_empty() {
            return self.alarm(t!("Параметры заданы неверно."));
        }
        let s = &self.form.little;
        let [before, after] = s.breaks.map(|on| if on { "\r\n" } else { "" });
        let (added, place) = (format!("{before}{full}{after}"), s.place);
        self.edit("Теги модели", Sections::INFO, |p| *comment(p, place) += &added);
        self.result(t!("Выполнено."));
    }

    fn erase_tag(&mut self, ctx: &egui::Context) {
        let (tag, place) = (self.form.little.tag.clone(), self.form.little.place);
        let Some(info) = self.document().map(|d| &d.pmx().info).filter(|_| !tag.is_empty()) else { return };
        if tags::values(if place == 0 { &info.comment } else { &info.comment_en }, &tag).is_empty() {
            return self.nothing_to_ask(t!("Такого тега в тексте нет."));
        }
        self.confirm(t!("Удалить из текста все такие теги?"), ctx, move |a, _| {
            a.edit("Теги модели", Sections::INFO, |p| {
                let text = comment(p, place);
                *text = tags::erase(text, &tag);
            });
            a.result(t!("Теги удалены."));
        });
    }

    fn old_copy_uv(&mut self, ctx: &egui::Context) {
        if !self.dialogs.copy_uv {
            (self.form.little.from, self.form.little.to) = (0, 1);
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
            cancel = f.press(182.0, 49.0, 60.0, 23.0, "Cancel");
        });
        self.dialogs.copy_uv = open && !done && !cancel;
        if done {
            let (from, to) = (s.from, s.to);
            if from != to && !self.selected_vertices().is_empty() {
                self.count_edit("Скопировать UV", Sections::VERTICES | Sections::HEADER, |p, v, _| {
                    classic::copy_uv(p, v, from, to)
                });
                self.result(t!("Скопирован."));
            }
        }
    }

    /// Изменённое остаётся, только если нажать «OK».
    fn old_decal(&mut self, ctx: &egui::Context) {
        const SIZE: egui::Vec2 = vec2(345.0, 313.0);
        let s = &mut self.form.little;
        if !self.dialogs.decal {
            s.decal = None;
            return;
        }
        let d = s.decal.get_or_insert_with(|| Decal::new(self.classic.decal, s.image.clone(), ctx));
        let (mut open, mut done, mut cancel, mut dropped) = (true, false, false, None);
        stretch(ctx, t!("Диапазон UV"), SIZE, &mut open, |f, size| {
            let grown = size - SIZE;
            for (n, title, lx, ly, x, y) in [
                (0, "U-", 8.0, 8.0, 33.0, 12.0),
                (2, "V-", 8.0, 22.0, 98.0, 12.0),
                (1, "U+", 184.0 + grown.x, 243.0 + grown.y, 209.0 + grown.x, 242.0 + grown.y),
                (3, "V+", 184.0 + grown.x, 257.0 + grown.y, 274.0 + grown.x, 242.0 + grown.y),
            ] {
                f.label(lx, ly, 19.0, title);
                if let Some(v) = f.num(&t!("Область {}", title), x, y, 59.0, d.area[n]) {
                    d.area[n] = v;
                }
            }
            if f.press(253.0 + grown.x, 8.0, 80.0, 23.0, t!("Сброс UV")) {
                d.area = [0.0, 1.0, 0.0, 1.0];
            }
            let rect = f.at(12.0, 37.0, 321.0 + grown.x, 199.0 + grown.y);
            f.c.ui.painter().rect_stroke(rect, 0.0, Stroke::new(1.0, Color32::from_gray(100)), StrokeKind::Inside);
            let inner = rect.shrink(1.0);
            if let Some(picture) = &d.picture {
                f.c.ui.painter().image(picture.id(), inner, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            }
            let id = f.c.ui.scope_id().with("область декали");
            let response = f.c.ui.interact(rect, id, egui::Sense::DRAG);
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, t!("Область на картинке")));
            if response.drag_started() {
                d.corner = f.c.ui.input(|i| i.pointer.press_origin());
            }
            if let (Some(from), Some(to)) = (d.corner, response.interact_pointer_pos()) {
                let frame = framed(inner, from, to);
                // Рамка видна, только пока её тянут, а поля заполняются, когда отпустили.
                let painter = f.c.ui.painter();
                painter.rect_stroke(frame, 0.0, Stroke::new(2.0, Color32::BLACK), StrokeKind::Inside);
                painter.rect_stroke(frame.shrink(2.0), 0.0, Stroke::new(1.0, Color32::WHITE), StrokeKind::Inside);
                if response.drag_stopped() {
                    // Старый редактор делил на размер картинки с лишней точкой: ровно единица выходит только за краем.
                    let share = |at: egui::Pos2| (at - inner.min) / (inner.size() + egui::Vec2::splat(1.0));
                    let (low, high) = (share(frame.min), share(frame.max));
                    d.area = [low.x, high.x, low.y, high.y];
                }
            }
            if !response.dragged() {
                d.corner = None;
            }
            f.label(10.0, 257.0 + grown.y, 165.0, t!("※Можно перетаскивать."));
            done = f.press(174.0 + grown.x, 278.0 + grown.y, 75.0, 23.0, "OK");
            cancel = f.press(258.0 + grown.x, 278.0 + grown.y, 75.0, 23.0, t!("Отмена"));
            dropped = f.c.ui.input_mut(|i| std::mem::take(&mut i.raw.dropped_files)).first().map(|d| d.path().to_owned());
        });
        if let Some(path) = dropped {
            (d.picture, d.image) = (super::frames::picture(ctx, &path), Some(path));
        }
        if done {
            self.classic.decal = d.area;
            s.image = d.image.take();
        }
        self.dialogs.decal = open && !done && !cancel;
    }
}

/// Комментарий модели, в который пишут теги: японский или английский.
fn comment(p: &mut Pmx, place: usize) -> &mut String {
    if place == 0 { &mut p.info.comment } else { &mut p.info.comment_en }
}

/// Рамка между двумя точками в целых точках картинки. За край она заходит не больше чем на одну.
fn framed(inner: Rect, from: egui::Pos2, to: egui::Pos2) -> Rect {
    let most = inner.size() + egui::Vec2::splat(1.0);
    let [a, b] = [from, to].map(|at| (at - inner.min).floor().clamp(egui::Vec2::ZERO, most));
    Rect::from_min_max(inner.min + a.min(b), inner.min + a.max(b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_replaced_by_pairs_and_in_order() {
        let bones = ["頭", "首", "腰"].map(|n| pmx::Bone { name: n.into(), ..pmx::Bone::default() }).into();
        let mut p = Pmx { bones, ..Pmx::default() };
        let (jp, en) = (Language::Japanese, Language::English);
        let own = |p: &Pmx| p.bones.iter().map(|b| b.name.clone()).collect::<Vec<_>>();
        let new = renamed(&own(&p), "首, neck\n頭,head\n首, other\nпусто,", false);
        rename(&mut p, List::Bones, &new, en);
        assert_eq!(p.bones.iter().map(|b| b.name_en.as_str()).collect::<Vec<_>>(), ["head", "neck", ""]);
        let new = renamed(&own(&p), "a\n\nc\nd", true);
        rename(&mut p, List::Bones, &new, jp);
        assert_eq!(split("\"a, \"\"b\"\"\" , c"), ["a, \"b\"", "c"]);
        assert_eq!(p.bones.iter().map(|b| b.name.as_str()).collect::<Vec<_>>(), ["a", "首", "c"]);
    }
}
