//! Полоса управления и малые окна «Проигрывателя движений».

use mmd_format::pmx::BoneFlags;

use super::super::legacy::menu_row;
use super::super::player::SIZE;
use super::record::Record;
use super::tool::{fields, stretch_as, tool};
use super::*;

/// Какие окна открыты.
pub(in crate::app) struct Windows {
    pub settings: bool,
    pub edge: bool,
    pub ik: bool,
    pub fixes: bool,
    /// «Макс» в истории фиксов.
    pub most: usize,
    ik_row: Option<usize>,
    fix_row: Option<usize>,
    pub record: Option<Box<Record>>,
    /// С чем запись запускали в прошлый раз.
    pub plan: Option<super::record::Plan>,
}

impl Default for Windows {
    fn default() -> Self {
        Self { settings: false, edge: false, ik: false, fixes: false, most: 20, ik_row: None, fix_row: None, record: None, plan: None }
    }
}

const AXES: [&str; 3] = ["X", "Y", "Z"];

impl App {
    /// Кнопка запуска, ползунок и поля под видом.
    pub(in crate::app) fn player_panel(&mut self, ui: &mut Ui) {
        let rect = ui.max_rect();
        // Правая половина держится правого края окна.
        let wide = rect.width() - SIZE.x;
        let (mut press, mut seek, mut whole, mut rewind) = (false, None, false, false);
        let p = self.pl();
        fields(ui, rect.min, |f| {
            f.when(!p.is_making(), |f| {
                let sign = if p.playing { "⏹" } else { "▶" };
                press = f.press(15.0, 10.0, 66.0, 30.0, sign);
            });
            f.when(!p.is_making() && !p.runs_event(), |f| {
                if let Some(at) =
                    f.track(t!("Кадр движения"), (92.0, 12.0, 333.0 + wide, 23.0), p.frame as f32, (0.0, p.last.max(1) as f32))
                {
                    seek = Some(at.round() as u32).filter(|at| *at != p.frame);
                }
                f.dx = wide;
                for (n, (x, name)) in [(429.0, t!("Начало воспроизведения")), (520.0, t!("Конец воспроизведения"))].into_iter().enumerate()
                {
                    if let Some(v) = f.int(name, x, 12.0, 68.0, p.ends[n]) {
                        p.ends[n] = v;
                    }
                }
                f.label(505.0, 15.0, 12.0, "-");
                let wave = f.at(499.0, 12.0, 20.0, 19.0);
                let wave = f.c.ui.interact(wave, egui::Id::unique("границы воспроизведения"), egui::Sense::CLICK);
                wave.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, t!("Вернуть границы")));
                whole = wave.double_clicked_by(egui::PointerButton::Secondary);
                rewind = wave.double_clicked_by(egui::PointerButton::Primary);
                if f.check(184.0, 37.0, 76.0, t!("Режиссёр"), p.directs) {
                    p.directs ^= true;
                }
                if let Some(v) = f.int(t!("Показанный кадр"), 266.0, 34.0, 68.0, p.frame as i32) {
                    seek = u32::try_from(v).ok().filter(|v| *v <= p.last);
                }
                f.label(341.0, 37.0, 14.0, t!("из"));
                f.label(358.0, 37.0, 46.0, &p.last.to_string());
                if f.check(406.0, 37.0, 114.0, t!("Продолжать"), p.resume) {
                    p.resume ^= true;
                }
                if f.check(526.0, 37.0, 65.0, t!("Повтор"), p.looped) {
                    p.looped ^= true;
                }
                f.dx = 0.0;
            });
        });
        if whole {
            p.ends = [0, p.motion_last() as i32];
        }
        if press {
            self.player_toggle();
        }
        if let Some(at) = seek.or(rewind.then_some(0)) {
            self.player_seek(at);
        }
    }

    pub(in crate::app) fn player_dialogs(&mut self, ctx: &egui::Context) {
        if self.pl().windows.record.is_some() {
            return self.record_ui(ctx);
        }
        self.player_view_window(ctx);
        self.player_edge_window(ctx);
        self.player_ik_window(ctx);
        self.player_fixes_window(ctx);
    }

    /// «Параметры отображения» проигрывателя.
    fn player_view_window(&mut self, ctx: &egui::Context) {
        let mut open = self.pl().windows.settings;
        if !open {
            return;
        }
        let home = self.pl().light_home;
        let mut mips = false;
        let d = self.settings.show_mut();
        tool(ctx, t!("Параметры отображения"), vec2(211.0, 311.0), &mut open, |f| {
            let mut back = d.background.unwrap_or_default();
            f.label(20.0, 22.0, 38.0, &format!("{}:", t!("Фон")));
            if f.paint(t!("Цвет фона"), 59.0, 16.0, 41.0, 25.0, &mut back) {
                d.background = Some(back);
            }
            f.label(117.0, 22.0, 42.0, &format!("{}:", t!("Свет")));
            f.paint(t!("Цвет окружения"), 160.0, 16.0, 41.0, 25.0, &mut d.old.ambient);
            f.label(12.0, 60.0, 46.0, &format!("{}:", t!("Окруж")));
            f.paint(t!("Цвет света"), 59.0, 54.0, 41.0, 25.0, &mut d.light_color);
            if f.press(125.0, 61.0, 76.0, 23.0, t!("⬅ Сброс")) {
                (d.light_color, d.light) = home;
            }
            f.group(13.0, 85.0, 188.0, 103.0, t!("Направление освещения"));
            for (n, (y, line)) in [(107.0, 104.0), (131.0, 127.0), (155.0, 152.0)].into_iter().enumerate() {
                f.label(27.0, y, 20.0, &format!("{} :", AXES[n]));
                let name = t!("Свет {}", AXES[n]);
                if let Some(v) = f.track(&name, (51.0, y, 83.0, 18.0), d.light[n], (-1.0, 1.0)) {
                    d.light[n] = (v * 100.0).round() / 100.0;
                }
                if let Some(v) = f.num_as(&name, 140.0, line, 47.0, format!("{:.2}", d.light[n])) {
                    d.light[n] = v.clamp(-1.0, 1.0);
                }
            }
            f.group(12.0, 194.0, 113.0, 47.0, t!("Тип цвета"));
            if f.check(27.0, 214.0, 90.0, t!("MMD-стиль"), d.old.shaded) {
                d.old.shaded ^= true;
            }
            mips = f.press(131.0, 210.0, 74.0, 23.0, t!("Mip-текстуры"));
            f.group(12.0, 247.0, 188.0, 52.0, t!("Перспектива (Угол и Расст)"));
            if let Some(v) = f.num(t!("Угол обзора"), 23.0, 268.0, 39.0, d.fov).filter(|v| *v != 0.0) {
                d.fov = v.clamp(1.0, 179.0);
            }
            f.label(68.0, 271.0, 12.0, "°");
            if let Some(v) = f.num(t!("Ближняя граница"), 91.0, 268.0, 29.0, d.old.depth[0]) {
                d.old.depth[0] = v.max(1e-3);
            }
            f.label(126.0, 271.0, 12.0, "-");
            if let Some(v) = f.num(t!("Дальняя граница"), 140.0, 268.0, 53.0, d.old.depth[1]) {
                d.old.depth[1] = v.max(1.0);
            }
        });
        self.pl().windows.settings = open;
        self.old.mipmaps ^= mips;
    }

    fn player_edge_window(&mut self, ctx: &egui::Context) {
        let mut open = self.pl().windows.edge;
        if !open {
            return;
        }
        let size = &mut self.settings.show_mut().edge_scale;
        tool(ctx, t!("Толщина контура"), vec2(292.0, 39.0), &mut open, |f| {
            if let Some(v) = f.track(t!("Толщина контура"), (2.0, 12.0, 213.0, 19.0), *size, (0.0, 10.0)) {
                *size = (v * 10.0).round() / 10.0;
            }
            if let Some(v) = f.num_as(t!("Толщина контура"), 221.0, 12.0, 59.0, format!("{size:.2}")) {
                *size = v;
            }
        });
        self.pl().windows.edge = open;
    }

    fn player_ik_window(&mut self, ctx: &egui::Context) {
        let (mut open, row) = (self.pl().windows.ik, self.pl().windows.ik_row);
        let (true, Some(model)) = (open, &self.model) else { return };
        let bones: Vec<usize> =
            (0..model.doc.pmx().bones.len()).filter(|b| model.doc.pmx().bones[*b].flags.contains(BoneFlags::IK)).collect();
        let names: Vec<String> = bones.iter().enumerate().map(|(n, b)| format!("{n} : {}", model.doc.pmx().bones[*b].name)).collect();
        let Some(stage) = self.stage.as_deref_mut() else { return };
        let mut picked = None;
        let (title, first) = (t!("Настройки ИК"), vec2(182.0, 223.0));
        stretch_as(ctx, title, title, (first, vec2(120.0, 80.0)), None, &mut open, |f, size| {
            f.label(14.0, 10.0, 150.0, t!("ИК - Вкл/Выкл"));
            let rect = f.at(12.0, 25.0, size.x - 27.0, size.y - 37.0);
            let on = |n: usize| !stage.ik_off.get(bones[n]).copied().unwrap_or(false);
            picked = f.checks(t!("Кости ИК"), rect, &names, &on, row, None);
        });
        if let Some((n, tick)) = picked {
            if let Some(off) = stage.ik_off.get_mut(bones[n]).filter(|_| tick) {
                *off ^= true;
            }
            self.pl().windows.ik_row = Some(n);
        }
        self.pl().windows.ik = open;
    }

    fn player_fixes_window(&mut self, ctx: &egui::Context) {
        let p = self.pl();
        let mut open = p.windows.fixes;
        if !open {
            return;
        }
        let names: Vec<String> = p.fixes.iter().map(|(name, _)| name.clone()).collect();
        let on = !p.is_making();
        let w = &mut p.windows;
        w.fix_row = w.fix_row.filter(|r| *r < names.len());
        let (now, mut take, mut most) = (w.fix_row, false, None);
        tool(ctx, t!("Фиксы движений"), vec2(157.0, 220.0), &mut open, |f| {
            f.when(on, |f| {
                f.label(11.0, 15.0, 46.0, t!("Макс:"));
                most = f.int(t!("Сколько фиксов помнить"), 58.0, 12.0, 54.0, w.most as i32);
                f.label(10.0, 45.0, 130.0, t!("Список фиксов"));
                let rect = f.at(12.0, 60.0, 130.0, 148.0);
                let (text, chosen) = (|n: usize| names[n].clone(), |n: usize| now == Some(n));
                let rows = Rows {
                    count: names.len(),
                    text: &text,
                    chosen: &chosen,
                    main: now,
                    reveal: false,
                    marked: None,
                    checks: None,
                    colors: None,
                    many: false,
                };
                let mut menu = |ui: &mut Ui| {
                    if menu_row(ui, "Выбрать|S", "", None, true).clicked() {
                        take = true;
                        ui.close();
                    }
                };
                if let Some((n, _)) = f.c.list(t!("Список фиксов"), rect, &rows, Some(&mut menu)) {
                    w.fix_row = Some(n);
                }
                take |= f.c.doubled.take().is_some();
                let over = f.c.ui.ui_contains_pointer() && !ctx.text_edit_focused();
                take |= over && ctx.input(|i| i.key_pressed(egui::Key::Enter));
            });
        });
        w.fixes = open;
        let row = w.fix_row;
        if let Some(most) = most {
            w.most = most.max(1) as usize;
            let most = w.most;
            p.fixes.truncate(most);
        }
        if let Some(at) = row.filter(|_| take && on) {
            self.choose_fix(at);
            self.pl().windows.fix_row = Some(0);
        }
    }
}
