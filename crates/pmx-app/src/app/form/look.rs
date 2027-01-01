//! «Параметры отображения» и «Управление выделением» прежнего вида.

use super::tool::{drop_menu, tool};
use std::collections::BTreeMap;

use super::*;
use crate::app::handle::HandleMode;
use crate::app::legacy::menu_row;
use crate::app::select::{KINDS, SelectTool};
use crate::settings::{Display, OldMode, OldShadow};

/// Стороны карты теней, из которых выбирают.
const SHADOW_SIZES: [u32; 4] = [512, 1024, 2048, 4096];

/// Меню «Файл» окна «Параметры отображения»; пустая строка — черта.
const MENU: [&str; 8] = ["Открыть|O", "", "Сохранить как…|A", "Сохранить|S", "", "Сбросить всё|I", "", "Изменить Mip-текстуру|M"];

/// Что окна помнят между кадрами.
#[derive(Default)]
pub(in crate::app) struct Look {
    page: usize,
    shadow: bool,
    /// Отладочная кнопка «ShadowMap» видна, и карта теней показана.
    map_button: bool,
    pub map: bool,
    /// Набранное в полях окна, но ещё не принятое клавишей Enter.
    drafts: Drafts,
}

#[derive(Default)]
struct Drafts(BTreeMap<String, Draft>);

impl Drafts {
    /// Текст поля. Как в PMX Editor, действует только Enter.
    fn typed(&mut self, f: &mut Form<'_>, name: &str, at: (f32, f32, f32), text: &str) -> Option<String> {
        f.waiting(name, at, text, self.0.entry(name.to_owned()).or_default())
    }

    /// Поле с числом: не число ничего не меняет.
    fn num(&mut self, f: &mut Form<'_>, name: &str, at: (f32, f32, f32), text: &str) -> Option<f32> {
        parsed(&self.typed(f, name, at, text)?)
    }

    /// Забыть набранное, даже если поле ещё под клавишами. Возвращает то, что в нём было.
    fn take(&mut self, f: &Form<'_>, name: &str) -> Option<String> {
        let id = sabi_ui::classic::own(f.c.ui.ctx(), ("поле", name));
        f.c.ui.data_mut(|d| d.remove::<String>(id));
        Some(self.0.remove(name)??.text)
    }

    /// То же, но нужно число.
    fn forget(&mut self, f: &Form<'_>, name: &str) -> Option<f32> {
        parsed(&self.take(f, name)?)
    }
}

fn parsed(text: &str) -> Option<f32> {
    text.trim().replace(',', ".").parse().ok().filter(|v: &f32| v.is_finite())
}

/// Названия всех полей окна «Параметры тени».
fn shadow_fields() -> [String; 8] {
    let [x, y, z] = ["x:", "y:", "z:"].map(shadow_center);
    let others =
        [t!("Порог видимости"), t!("Сила размытия"), t!("Сила собственной тени"), t!("Сила падающей тени"), t!("Размер области тени")];
    let [margin, spread, own, floor, range] = others.map(str::to_owned);
    [margin, spread, own, floor, x, y, z, range]
}

fn shadow_center(axis: &str) -> String {
    format!("{} {axis}", t!("Центр тени"))
}

/// Часть полей PMX Editor вместо того, что не число, ставит ноль.
fn or_zero(text: &str) -> f32 {
    parsed(text).unwrap_or(0.0)
}

impl App {
    pub(in crate::app) fn old_display(&mut self, ctx: &egui::Context) {
        let mut open = true;
        let mut next = *self.settings.show();
        let mut page = self.form.look.page;
        let mut wish = None;
        tool(ctx, t!("Параметры отображения"), vec2(239.0, 371.0), &mut open, |f| {
            f.menus(239.0, |ui| {
                drop_menu(ui, "Файл|F", |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    for (n, label) in MENU.into_iter().enumerate() {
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
                _ => display_fourth(f, &mut next, &mut self.form.look.drafts),
            }
        });
        self.form.look.page = page;
        self.dialogs.display = open;
        if next != *self.settings.show() {
            *self.settings.show_mut() = next;
        }
        if let Some(wish) = wish {
            self.display_menu(wish, ctx);
        }
    }

    pub(in crate::app) fn open_old_shadow(&mut self) {
        self.form.look.shadow = true;
    }

    pub(in crate::app) fn close_old_shadow(&mut self) {
        self.form.look.shadow = false;
    }

    /// «Параметры тени».
    pub(in crate::app) fn old_shadow_ui(&mut self, ctx: &egui::Context) {
        if !self.form.look.shadow || !self.legacy() {
            return;
        }
        let mut open = true;
        let mut next = self.settings.show().old.shadow;
        let Look { map_button, map, drafts, .. } = &mut self.form.look;
        let s = &mut next;
        tool(ctx, t!("Параметры тени"), vec2(264.0, 309.0), &mut open, |f| {
            // Внутри главного окна клавиша — этого окна, пока над ним мышь.
            let ui = &f.c.ui;
            let keys = crate::pane::is_apart(ui.ctx()) || ui.ui_contains_pointer();
            *map_button ^= keys && ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::F12));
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
            if let Some(v) = drafts.num(f, t!("Порог видимости"), (188.0, 42.0, 47.0), &rounded(s.margin * 1000.0, 0, 4)) {
                s.margin = v * 0.001;
            }
            f.group(10.0, 67.0, 242.0, 129.0, t!("Тёмная сила^^"));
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
                if let Some(v) = drafts.num(f, name, (188.0, y, 47.0), &text(*value)) {
                    *value = v;
                }
            }
            if f.press(163.0, 164.0, 79.0, 23.0, t!("Сброс")) {
                let usual = OldShadow::default();
                (s.spread, s.own, s.floor) = (usual.spread, usual.own, usual.floor);
                // Окно при этом заполняется заново: набранное пропадает во всех полях.
                shadow_fields().iter().for_each(|name| drop(drafts.take(f, name)));
            }
            if *map_button && f.press(20.0, 164.0, 73.0, 23.0, "ShadowMap") {
                *map ^= true;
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
                f.label(25.0, 273.0, 45.0, t!("Диап:"));
                let [x, y, z] = &mut s.middle;
                let mut fields = [
                    (shadow_center("x:"), (78.0, 245.0, 33.0), x),
                    (shadow_center("y:"), (134.0, 245.0, 33.0), y),
                    (shadow_center("z:"), (188.0, 245.0, 33.0), z),
                    (t!("Размер области тени").to_owned(), (71.0, 270.0, 48.0), &mut s.range),
                ];
                for ((x, ..), axis) in fields.iter().map(|field| field.1).zip(["x:", "y:", "z:"]) {
                    f.label(x - 14.0, 248.0, 13.0, axis);
                }
                let mut entered = false;
                for (name, at, value) in &mut fields {
                    if let Some(text) = drafts.typed(f, name, *at, &rounded(**value, 0, 4)) {
                        **value = or_zero(&text);
                        entered = true;
                    }
                }
                // Enter в любом из четырёх полей берёт набранное и в остальных.
                for (name, _, value) in fields.iter_mut().filter(|_| entered) {
                    if let Some(text) = drafts.take(f, name) {
                        **value = or_zero(&text);
                    }
                }
            });
        });
        self.form.look.shadow = open;
        if next != self.settings.show().old.shadow {
            self.settings.show_mut().old.shadow = next;
        }
    }

    /// «Сбросить всё»: как будто открыли файл, в котором ничего нет. «Параметры тени» остаются.
    pub(in crate::app) fn reset_look(&mut self) {
        self.put_look("<ViewSettingData>");
    }

    /// Окошко о смене Mip-текстур: оно видно, пока текстуры готовятся заново, и закрывается само.
    pub(in crate::app) fn old_mip_ui(&mut self, ctx: &egui::Context) {
        let Some(frames) = self.old.mip_wait else { return };
        let text = if self.old.mipmaps {
            t!("Mip-текстуры и анизотропная фильтрация выключаются.")
        } else {
            t!("Mip-текстуры и анизотропная фильтрация включаются.")
        };
        super::tool::status(ctx, text, 344.0);
        ctx.set_cursor_icon(egui::CursorIcon::Wait);
        self.old.mip_wait = (frames == 0).then_some(1);
        self.old.mipmaps ^= frames > 0;
        ctx.request_repaint();
    }

    /// Открытая страница окна «Параметры отображения».
    pub(in crate::app) fn look_page(&mut self) -> &mut usize {
        &mut self.form.look.page
    }

    fn display_menu(&mut self, wish: usize, ctx: &egui::Context) {
        let dialog = || {
            let dialog = sabi_ui::files::FileDialog::new().add_filter(t!("Файлы настроек"), &["vdt"]).add_filter(t!("Все файлы"), &["*"]);
            self.look_folder().map_or(dialog.clone(), |folder| dialog.set_directory(folder))
        };
        match wish {
            0 => {
                if let Some(path) = dialog().pick_file() {
                    self.open_look_file(&path);
                }
            }
            2 => {
                if let Some(path) = dialog().save_file() {
                    self.write_look(&path, &self.look_text());
                }
            }
            3 => self.confirm(t!("Перезаписать стандартные настройки?"), ctx, |a, _| {
                match &mut a.second_view {
                    // У добавочного окна стандартный показ свой, а файл настроек — у главного.
                    Some(second) => second.store = true,
                    None => a.keep_look(),
                }
            }),
            5 => self.confirm(t!("Сбросить настройки отображения?"), ctx, |a, _| a.reset_look()),
            _ => self.toggle_mipmaps(),
        }
    }

    /// «Открыть»: файл `.vdt` этой программы или PMX Editor.
    pub fn open_look_file(&mut self, path: &Path) {
        if !std::fs::read_to_string(path).is_ok_and(|text| self.put_look(&text)) {
            self.error = Some(t!("Не удалось прочитать.").to_owned());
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
            (d.light, d.light_color) = (usual.light, self.usual_light());
        }
        f.group(12.0, 127.0, 208.0, 95.0, t!("Направление освещения"));
        for (n, (axis, y)) in [("X", 146.0), ("Y", 169.0), ("Z", 194.0)].into_iter().enumerate() {
            f.label(26.0, y + 3.0, 18.0, &format!("{axis} :"));
            let name = t!("Направление света {}", axis);
            if let Some(v) = f.track(&name, (50.0, y + 3.0, 101.0, 18.0), d.light[n], (-1.0, 1.0)) {
                d.light[n] = (v * 100.0).round() / 100.0;
            }
            // За пределами ползунка число не принимается, а лишние знаки отбрасываются.
            let typed = self.form.look.drafts.num(f, &name, (157.0, y, 47.0), &format!("{:.2}", d.light[n]));
            if let Some(v) = typed.map(|v| (v * 100.0).trunc() / 100.0).filter(|v| v.abs() <= 1.0) {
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
        let turn = f.toggle(24.0, 74.0, 44.0, 22.0, t!("Выкл"), flat);
        if f.check(70.0, 77.0, 95.0, t!("Диапазон Z"), d.old.auto_depth) {
            d.old.auto_depth ^= true;
        }
        let (fov_name, near, far) = (t!("Угол обзора"), t!("Ближняя граница"), t!("Дальняя граница"));
        let usual = Display::classic();
        let (mut fov, mut depth) = (None, [None; 2]);
        let drafts = &mut self.form.look.drafts;
        // Без перспективы угол обзора ни при чём.
        f.when(!flat, |f| {
            if f.press(166.0, 71.0, 52.0, 23.0, t!("Сброс")) {
                (fov, depth) = (Some(usual.fov), usual.old.depth.map(Some));
            }
            if f.reset_label(23.0, 108.0, 53.0, t!("Угол обз:")) {
                fov = Some(usual.fov);
            }
            fov = f.track(fov_name, (76.0, 106.0, 99.0, 19.0), d.fov, (1.0, 180.0)).map(f32::round).or(fov);
            fov = drafts.num(f, fov_name, (175.0, 105.0, 40.0), &number(d.fov)).or(fov);
        });
        if f.reset_label(28.0, 136.0, 50.0, t!("Диап. Z:")) {
            depth = usual.old.depth.map(Some);
            if flat && d.old.auto_depth {
                depth[1] = Some(usual.old.depth[1] * 0.01);
            }
        }
        depth[0] = drafts.num(f, near, (78.0, 133.0, 55.0), &number(d.old.depth[0])).or(depth[0]);
        f.label(139.0, 136.0, 11.0, "-");
        depth[1] = drafts.num(f, far, (152.0, 133.0, 63.0), &number(d.old.depth[1])).or(depth[1]);
        let set = fov.is_some() || depth != [None; 2];
        if set || turn {
            // Все три поля читаются разом: вступает в силу и то, что набрано в соседних.
            let left = [fov_name, near, far].map(|name| drafts.forget(f, name));
            (fov, depth) = (fov.or(left[0]), [depth[0].or(left[1]), depth[1].or(left[2])]);
            d.fov = fov.filter(|v| *v > 0.0).unwrap_or(d.fov);
            d.old.depth = [0, 1].map(|n| depth[n].unwrap_or(d.old.depth[n]));
        }
        if set {
            self.old.side_depth = None;
        }
        if turn {
            // Дальняя граница меняется вместе с перспективой: остальное в `d` тоже нужно уже сейчас.
            *self.settings.show_mut() = *d;
            self.toggle_flat();
            *d = *self.settings.show();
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
        if let Some(v) = self.form.look.drafts.num(f, name, (176.0, 325.0, 37.0), &rounded(d.edge_scale, 2, 6)) {
            d.edge_scale = v;
        }
    }

    fn display_third(&mut self, f: &mut Form<'_>, d: &mut Display) {
        f.group(12.0, 59.0, 113.0, 40.0, t!("Тип цвета"));
        if f.check(31.0, 75.0, 90.0, t!("Тун-шейдер"), d.old.shaded) {
            d.old.shaded ^= true;
        }
        f.group(131.0, 59.0, 91.0, 40.0, t!("Сглаживание"));
        let counts = self.sample_counts();
        let levels: Vec<String> = counts.iter().map(|n| if *n > 1 { format!("x{n}") } else { t!("Откл").to_owned() }).collect();
        let place = |n: u32| counts.iter().position(|c| *c == n);
        let now = if d.old.smooth { place(d.old.samples).or(place(pmx_render::SAMPLES)) } else { Some(0) };
        if let Some(n) = f.combo(t!("Сглаживание"), 146.0, 74.0, 63.0, &levels, now) {
            (d.old.smooth, d.old.samples) = (counts[n] > 1, counts[n].max(2));
        }
        f.group(12.0, 107.0, 210.0, 45.0, t!("Оси и сетка"));
        if f.check(27.0, 126.0, 52.0, t!("Вкл"), self.show_grid) {
            self.show_grid ^= true;
        }
        if f.check(81.0, 126.0, 42.0, t!("За"), d.old.grid_behind) {
            d.old.grid_behind ^= true;
        }
        let (drafts, name) = (&mut self.form.look.drafts, t!("Шаг сетки"));
        if f.reset_label(123.0, 128.0, 65.0, t!("Лин(0.5～)")) {
            drafts.forget(f, name);
            d.old.grid_step = 5.0;
        }
        if let Some(v) = drafts.num(f, name, (188.0, 125.0, 28.0), &rounded(d.old.grid_step, 1, 6)).filter(|v| *v >= 0.5) {
            d.old.grid_step = v;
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
            self.form.look.shadow ^= true;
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
        // Пока красят, режут или строят, выбирать нечем.
        let free = !(self.vertex_tools.brush || self.knife.on || self.builder.on);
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
                f.when(free, |f| {
                    if f.radio(x, y - 1.0, w, &format!("{sign} {title}"), self.view.tool == by) {
                        self.set_tool(by);
                    }
                });
            }
            if f.check(106.0, 137.0, 68.0, t!("Перед"), self.old.front_faces) {
                self.old.front_faces ^= true;
            }
            f.when(free, |f| {
                if f.check(106.0, 156.0, 68.0, t!("Вкл"), self.old.auto_face) {
                    self.old.auto_face ^= true;
                }
            });
            f.label(15.0, 214.0, 53.0, t!("Размер:"));
            let (drafts, name) = (&mut self.form.look.drafts, t!("Радиус круга"));
            // Дробный радиус PMX Editor не принимает.
            let typed = drafts.typed(f, name, (70.0, 211.0, 66.0), &number(self.view.radius));
            if let Some(v) = typed.and_then(|text| text.trim().parse::<i32>().ok()) {
                self.view.radius = v.max(1) as f32;
            }
            const SIZES: [f32; 7] = [5.0, 10.0, 15.0, 20.0, 50.0, 100.0, 200.0];
            let sizes = SIZES.map(|s| s.to_string());
            let now = SIZES.iter().position(|s| *s == self.view.radius);
            if let Some(n) = f.combo(t!("Готовые радиусы"), 136.0, 211.0, 18.0, &sizes, now) {
                self.view.radius = SIZES[n];
                drafts.forget(f, name);
            }
            f.group(10.0, 267.0, 167.0, 123.0, t!("Операция обработки"));
            f.when(free, |f| {
                if f.check(23.0, 290.0, 140.0, t!("Включить"), self.view.gizmo) {
                    self.toggle_handle();
                }
            });
            let names = HandleMode::SHORT.map(|name| crate::i18n::tr(name).to_owned());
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

fn display_fourth(f: &mut Form<'_>, d: &mut Display, drafts: &mut Drafts) {
    f.group(12.0, 53.0, 211.0, 106.0, t!("Вершины и Нормали"));
    let zero = |text: &str| Some(or_zero(text));
    let veil = |v: f32| (v.clamp(0.0, 1.0) * 255.0).trunc() / 255.0;
    // Подпись, по правой кнопке на которой возвращается `usual`, и само поле.
    let mut field = |f: &mut Form<'_>,
                     (x, y, w): (f32, f32, f32),
                     title: &str,
                     name: &str,
                     at: (f32, f32),
                     text: &str,
                     usual: f32,
                     read: fn(&str) -> Option<f32>| {
        let back = f.reset_label(x, y, w, title);
        if back {
            drafts.forget(f, name);
        }
        drafts.typed(f, name, (at.0, at.1, 37.0), text).and_then(|typed| read(&typed)).or(back.then_some(usual))
    };
    let text = rounded(d.dot_size, 1, 6);
    if let Some(v) = field(f, (17.0, 75.0, 58.0), t!("Размер:"), t!("Размер точек"), (78.0, 72.0), &text, 5.0, zero) {
        (d.dot_size, d.mark_size) = (v, v);
    }
    let text = rounded(d.normal_length, 1, 6);
    if let Some(v) = field(f, (122.0, 75.0, 52.0), t!("Длина:"), t!("Длина нормалей"), (176.0, 72.0), &text, 0.2, zero) {
        d.normal_length = v;
    }
    f.group(12.0, 165.0, 211.0, 110.0, t!("Каркас и Привязки"));
    let text = rounded(d.old.joint_size, 1, 6);
    if let Some(v) = field(f, (116.0, 217.0, 62.0), t!("Привязки:"), t!("Размер привязок"), (178.0, 214.0), &text, 0.3, parsed)
    {
        d.old.joint_size = v;
    }
    f.group(12.0, 281.0, 211.0, 80.0, t!("Другое"));
    let (text, name) = (format!("{:.2}", d.old.face_alpha), t!("Непрозрачность выбранных полигонов"));
    if let Some(v) = field(f, (25.0, 333.0, 45.0), t!("Прозр:"), name, (72.0, 330.0), &text, 0.92, zero) {
        d.old.face_alpha = veil(v);
    }
    // В PMX Editor к «Ось» по ошибке подключён сброс размера привязок.
    if f.reset_label(117.0, 188.0, 55.0, t!("Ось:")) {
        d.old.body_axes = Display::classic().old.body_axes;
        drafts.forget(f, t!("Длина осей каркаса"));
    }
    if let Some(v) = drafts.num(f, t!("Длина осей каркаса"), (178.0, 185.0, 37.0), &number(d.old.body_axes)) {
        d.old.body_axes = v;
    }
    let (alpha_text, face) = (format!("{:.2}", d.old.face_alpha), d.old.face_color);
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
        (117.0, 330.0, "", t!("Цвет вершин без веса"), &mut old.none_color),
    ] {
        f.label(x, y + 6.0, 55.0, title);
        f.paint(name, if x < 100.0 { 72.0 } else { 172.0 }, y, 41.0, 25.0, color);
    }
    // Новый цвет полигонов забирает и непрозрачность — такой, какой она сейчас набрана в поле.
    if d.old.face_color != face {
        d.old.face_alpha = veil(or_zero(&drafts.take(f, t!("Непрозрачность выбранных полигонов")).unwrap_or(alpha_text)));
    }
    // Подпись у этого цвета в PMX Editor перепутана: он — для вершин без веса.
    let title = t!("Вершины с весом");
    let lines: Vec<&str> = title.split_once(' ').map_or(vec![title], |(first, rest)| vec![first, rest]);
    for (n, line) in (0..).zip(&lines) {
        let middle = (25.0 - 12.0 * lines.len() as f32) * 0.5;
        f.write(f.at(125.0, 330.0 + middle + 12.0 * n as f32, 45.0, 12.0), line, Align2::CENTER_CENTER, 11.5);
    }
}
