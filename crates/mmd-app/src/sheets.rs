//! Окна прежнего вида. Места взяты из ресурсов MMD и записаны в тех же единицах: четверть
//! ширины и восьмая часть высоты буквы.

use std::collections::BTreeMap;

use eframe::egui::{self, Align2, Color32, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use mmd_scene::{BoneRef, Id, Outer, Resolution, Target};

use crate::app::App;
use crate::colors::Colors;
use crate::dialogs::{Dialog, Outside};
use crate::files;
use crate::i18n::{japanese, own, shown};
use crate::theme;
use crate::widgets::{Classic, classic, fit};

const UNIT: egui::Vec2 = vec2(1.75, 1.875);
const LINE: Color32 = Color32::from_rgb(220, 220, 220);

/// Место в английской раскладке, место в японской и размер там; ноль оставляет прежний размер.
pub type Moved = ([f32; 2], [f32; 4]);

pub struct Sheet<'a> {
    c: Classic<'a>,
    /// Что в японском окне MMD стоит не там, где в английском.
    moved: &'static [Moved],
}

impl<'a> Sheet<'a> {
    pub fn new(ui: &'a mut Ui, w: f32, h: f32) -> Self {
        let (rect, _) = ui.allocate_exact_size(vec2(w, h) * UNIT, Sense::hover());
        let mut c = classic(ui, rect.min, Colors::default());
        (c.ink, c.framed) = (Color32::BLACK, true);
        Self { c, moved: &[] }
    }

    /// Раскладка японского окна: чем она отличается от английской.
    pub fn japanese(mut self, moved: &'static [Moved]) -> Self {
        if japanese() {
            self.moved = moved;
        }
        self
    }

    pub fn at(&self, x: f32, y: f32, w: f32, h: f32) -> Rect {
        let there = self.moved.iter().find(|(from, _)| *from == [x, y]).map(|(_, to)| *to);
        let [x, y, w, h] = there.map_or([x, y, w, h], |[x, y, a, b]| [x, y, if a > 0.0 { a } else { w }, if b > 0.0 { b } else { h }]);
        Rect::from_min_size(self.c.origin + vec2(x, y) * UNIT, vec2(w, h) * UNIT)
    }

    /// Подпись; слишком длинная ужимается до `w`.
    pub fn text(&mut self, x: f32, y: f32, w: f32, text: &str) {
        let place = self.at(x, y, w, 8.0);
        let font = fit(self.c.ui, text, theme::dialog(12.0), place.width());
        self.c.ui.painter().text(place.left_center(), Align2::LEFT_CENTER, text, font, Color32::BLACK);
    }

    pub fn number(&mut self, name: &str, x: f32, y: f32, w: f32, value: f32, digits: usize) -> Option<f32> {
        self.number_if(name, x, y, w, value, digits, true)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn number_if(&mut self, name: &str, x: f32, y: f32, w: f32, value: f32, digits: usize, enabled: bool) -> Option<f32> {
        let place = self.at(x, y, w, 12.0);
        self.c.number(name, place, value, digits, enabled)
    }

    pub fn field(&mut self, name: &str, x: f32, y: f32, w: f32, value: &str) -> Option<String> {
        let place = self.at(x, y, w, 12.0);
        self.c.field(name, place, value, true)
    }

    pub fn button(&mut self, [x, y, w, h]: [f32; 4], text: &str, enabled: bool) -> bool {
        let place = self.at(x, y, w, h);
        self.c.button(place, text, false, enabled).clicked()
    }

    #[allow(clippy::too_many_arguments)]
    pub fn combo(&mut self, name: &str, x: f32, y: f32, w: f32, items: &[String], chosen: Option<usize>, enabled: bool) -> Option<usize> {
        let place = self.at(x, y, w, 0.0);
        let place = Rect::from_min_size(place.min, vec2(place.width(), 22.0));
        self.c.combo(name, place, items, chosen, enabled)
    }

    pub fn check(&mut self, x: f32, y: f32, w: f32, text: &str, on: bool) -> bool {
        self.check_if(x, y, w, text, on, true)
    }

    pub fn check_if(&mut self, x: f32, y: f32, w: f32, text: &str, on: bool, enabled: bool) -> bool {
        let place = self.at(x, y, w, 8.0);
        let at = place.min - self.c.origin;
        self.c.check(at.x, at.y, place.width(), text, on, enabled)
    }

    pub fn radio(&mut self, x: f32, y: f32, w: f32, text: &str, on: bool) -> bool {
        let place = self.at(x, y, w, 8.0);
        let at = place.min - self.c.origin;
        self.c.radio(at.x, at.y, place.width(), text, on, true) && !on
    }

    /// Ползунок с сотней делений на единицу.
    pub fn slider(&mut self, name: &str, [x, y, w]: [f32; 3], value: f32, (low, high): (i32, i32)) -> Option<f32> {
        let place = Rect::from_min_size(self.at(x, y, w, 0.0).min, vec2(w * UNIT.x, 20.0));
        let moved = self.c.trackbar(name, place, crate::legacy::hundredths(value), (low * 100, high * 100), 3, true);
        moved.map(|v| v as f32 / 100.0)
    }

    /// Рамка с подписью в верхней кромке.
    pub fn group(&mut self, x: f32, y: f32, w: f32, h: f32, title: &str) {
        group(self.c.ui, self.at(x, y, w, h), title);
    }

    /// Список с одной выбранной строкой.
    pub fn list(&mut self, name: &str, [x, y, w, h]: [f32; 4], items: &[String], chosen: Option<usize>) -> Option<usize> {
        let place = self.at(x, y, w, h);
        self.c.ui.painter().rect(place, 0.0, Color32::WHITE, Stroke::new(1.0, Color32::from_gray(130)), StrokeKind::Inside);
        let mut child = self.c.ui.new_child(egui::UiBuilder::new().id_salt(name).max_rect(place.shrink(2.0)));
        child.spacing_mut().item_spacing.y = 0.0;
        let mut picked = None;
        egui::ScrollArea::vertical().id_salt(name).auto_shrink(false).show(&mut child, |ui| {
            for (i, item) in items.iter().enumerate() {
                let row = egui::Button::selectable(Some(i) == chosen, item).corner_radius(0.0).min_size(vec2(ui.available_width(), 16.0));
                if ui.add(row.truncate()).clicked() {
                    picked = Some(i);
                }
            }
        });
        picked
    }

    /// «ОК» и «отмена». Enter — то же, что «ОК».
    pub fn finish(&mut self, ok: [f32; 2], cancel: [f32; 2], w: f32) -> Option<bool> {
        let entered = self.c.ui.input(|i| i.key_pressed(egui::Key::Enter)) && !self.c.ui.ctx().text_edit_focused();
        self.answer(ok, cancel, w).or(entered.then_some(true))
    }

    /// «ОК» и «отмена» там, где Enter окна не закрывает.
    fn answer(&mut self, ok: [f32; 2], cancel: [f32; 2], w: f32) -> Option<bool> {
        if self.button([ok[0], ok[1], w, 14.0], t!("ОК"), true) {
            return Some(true);
        }
        self.button([cancel[0], cancel[1], w, 14.0], own!("окно", "отмена"), true).then_some(false)
    }

    /// Поле, в котором остаётся ровно то, что набрали; открывается с `first`. Возвращает его текст.
    fn typed(&mut self, name: &str, [x, y, w]: [f32; 3], first: &str) -> String {
        let mut texts: BTreeMap<String, String> = self.keep(TEXTS, BTreeMap::new);
        let kept = texts.get(name).cloned().unwrap_or_else(|| first.to_owned());
        let Some(typed) = self.field(name, x, y, w, &kept) else { return kept };
        texts.insert(name.to_owned(), typed.clone());
        self.put(TEXTS, texts);
        typed
    }

    /// Такое же поле с дробным числом: `first` — число и его текст при открытии окна.
    fn typed_number(&mut self, name: &str, place: [f32; 3], first: &str) -> f32 {
        leading::<f32>(&self.typed(name, place, first).replace(',', ".")).filter(|v| v.is_finite()).unwrap_or(0.0)
    }

    /// Окно только что открылось: курсор встаёт в последнее нарисованное поле, и всё в нём выделено.
    pub fn start(&mut self, name: &str, text: &str) {
        if self.keep(name, || true) {
            self.put(name, false);
            if let Some(field) = self.c.last.clone() {
                self.c.enter_field(&field, text);
            }
        }
    }

    /// Значение, которое живёт, пока окно открыто.
    pub fn keep<T: Clone + Send + Sync + 'static>(&self, name: &str, first: impl FnOnce() -> T) -> T {
        let id = memory(name);
        let kept = self.c.ui.data(|d| d.get_temp(id));
        kept.unwrap_or_else(|| {
            let value = first();
            self.c.ui.data_mut(|d| d.insert_temp(id, value.clone()));
            value
        })
    }

    pub fn put<T: Clone + Send + Sync + 'static>(&self, name: &str, value: T) {
        self.c.ui.data_mut(|d| d.insert_temp(memory(name), value));
    }
}

/// Что помнят окна с полями: набранный текст и что курсор уже поставлен.
const TEXTS: &str = "тексты";
pub const OPENED: &str = "открыто";
/// Множитель окна «растянуть», как его набрали.
const FACTOR: &str = "множитель";

/// Число, с которого начинается текст, как его читают `atoi` и `atof`.
pub fn leading<T: std::str::FromStr>(text: &str) -> Option<T> {
    let text = text.trim_start();
    text.char_indices().map(|(at, c)| at + c.len_utf8()).rev().find_map(|end| text[..end].parse().ok())
}

fn memory(name: &str) -> egui::Id {
    egui::Id::unique(("окно MMD", name))
}

/// Забыть всё, что окно помнило: следующее откроется заново.
pub fn forget(ctx: &egui::Context, dialog: &Dialog) {
    ctx.data_mut(|d| match dialog {
        Dialog::Numeric => {
            d.remove::<[f32; 7]>(memory("числа"));
            d.remove::<bool>(memory(OPENED));
        }
        Dialog::Video(_)
        | Dialog::Bias(_)
        | Dialog::ScreenSize(_)
        | Dialog::ShiftLips(_)
        | Dialog::ScaleCamera(_)
        | Dialog::ScaleBones(_)
        | Dialog::ScaleMorphs(_) => {
            d.remove::<BTreeMap<String, String>>(memory(TEXTS));
            d.remove::<bool>(memory(OPENED));
        }
        Dialog::Order(_) => d.remove::<Line>(memory("порядок")),
        Dialog::Accessories => {
            d.remove::<Line>(memory("порядок аксессуаров"));
            d.remove::<[String; 2]>(memory("имя и номер"));
        }
        Dialog::Blink(..) => {
            d.remove::<String>(memory(t!("с кадра")));
            d.remove::<String>(memory(t!("по кадр")));
            d.remove::<bool>(memory(OPENED));
        }
        Dialog::Stretch(_) => {
            d.remove::<String>(memory(FACTOR));
            d.remove::<bool>(memory(OPENED));
        }
        Dialog::Names(_) => d.remove::<[usize; 3]>(memory("имена")),
        Dialog::PhysicsKeys => d.remove::<usize>(memory("физика ключей")),
        Dialog::Toons => d.remove::<Vec<String>>(memory("картинки теней")),
        _ => {}
    });
}

/// Рамка с подписью в верхней кромке.
pub fn group(ui: &Ui, place: Rect, title: &str) {
    let frame = place.with_min_y(place.top() + 7.0);
    let painter = ui.painter();
    painter.rect_stroke(frame, 0.0, Stroke::new(1.0, LINE), StrokeKind::Inside);
    let text = painter.layout_no_wrap(title.to_owned(), theme::dialog(12.0), Color32::BLACK);
    let at = place.min + vec2(9.0, 0.0);
    painter.rect_filled(Rect::from_min_size(at - vec2(2.0, 0.0), text.size() + vec2(4.0, 0.0)), 0.0, Color32::from_gray(240));
    painter.galley(at, text, Color32::BLACK);
}

/// Рамка окна Windows: полоса с названием слева и крестиком справа. Возвращает, нажат ли крестик.
pub fn frame(ui: &mut Ui, title: &str, content: impl FnOnce(&mut Ui)) -> bool {
    let bar = 28.0;
    let top = ui.max_rect().min;
    ui.add_space(bar);
    content(ui);
    let width = ui.min_rect().width().max(130.0);
    let strip = Rect::from_min_size(top, vec2(width, bar - 1.0));
    ui.painter().rect_filled(strip, egui::CornerRadius { nw: 6, ne: 6, sw: 0, se: 0 }, Color32::from_rgb(249, 243, 241));
    let cross = Rect::from_min_max(pos2(strip.right() - 34.0, strip.top()), strip.max);
    // Длинное название обрывается многоточием, как в Windows.
    let text = egui::WidgetText::from(egui::RichText::new(title).font(theme::dialog(12.0)).color(Color32::BLACK));
    let text = text.into_galley(ui, Some(egui::TextWrapMode::Truncate), strip.width() - 46.0, egui::TextStyle::Body);
    ui.painter().galley(strip.left_center() + vec2(8.0, -0.5 * text.size().y), text, Color32::BLACK);
    let response = ui.interact(cross, ui.scope_id().with("крестик"), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, t!("закрыть")));
    if response.hovered() {
        ui.painter().rect_filled(cross, egui::CornerRadius { ne: 6, ..Default::default() }, Color32::from_rgb(232, 17, 35));
    }
    let (c, color): (Pos2, _) = (cross.center(), if response.hovered() { Color32::WHITE } else { Color32::BLACK });
    for d in [vec2(4.5, 4.5), vec2(4.5, -4.5)] {
        ui.painter().line_segment([c - d, c + d], Stroke::new(1.0, color));
    }
    response.clicked()
}

/// Нарисовать окно по раскладке MMD. `None` — у этого окна раскладка своя, общая для обоих видов.
pub fn show(app: &mut App, ui: &mut Ui, dialog: &mut Dialog) -> Option<bool> {
    Some(match dialog {
        Dialog::Numeric => numeric(app, ui),
        Dialog::Bias(by) => {
            let mut s = Sheet::new(ui, 75.0, 75.0);
            for (i, axis) in ["X:", "Y:", "Z:"].into_iter().enumerate() {
                let y = 5.0 + 15.0 * i as f32;
                s.text(7.0, y + 2.0, 9.0, axis);
                by[i] = s.typed_number(axis, [16.0, y, 45.0], "0.0");
                s.start(OPENED, "0.0");
            }
            let by = (*by).into();
            done(s.finish([6.0, 55.0], [40.0, 55.0], 30.0), || {
                app.studio.edit(|s| s.bias_center(by));
                app.jump = true;
            })
        }
        Dialog::Stretch(o) => {
            let mut s =
                Sheet::new(ui, 150.0, 80.0).japanese(&[([8.0, 24.0], [8.0, 24.0, 31.0, 0.0]), ([55.0, 22.0], [40.0, 22.0, 0.0, 0.0])]);
            s.text(8.0, 7.0, 30.0, t!("кадры"));
            s.text(79.0, 7.0, 5.0, "-");
            s.text(8.0, 24.0, 45.0, t!("во сколько раз"));
            if let Some(typed) = s.field(t!("от кадра…"), 40.0, 5.0, 35.0, &o.from.to_string()) {
                o.from = typed.trim().parse().unwrap_or(0);
            }
            s.start(OPENED, &o.from.to_string());
            if let Some(typed) = s.field(t!("до кадра…"), 85.0, 5.0, 35.0, &o.to.to_string()) {
                o.to = typed.trim().parse().unwrap_or(0);
            }
            // Множитель остаётся таким, каким его набрали.
            let kept = s.keep(FACTOR, || "1.0".to_owned());
            if let Some(typed) = s.field(t!("во сколько раз"), 55.0, 22.0, 30.0, &kept) {
                o.by = typed.trim().replace(',', ".").parse().unwrap_or(0.0);
                s.put(FACTOR, typed);
            }
            if app.studio.target != Target::Stage {
                for (i, (x, w, text)) in
                    [(8.0, 35.0, t!("кости")), (48.0, 35.0, t!("лицо")), (84.0, 62.0, t!("показ, IK, OP"))].into_iter().enumerate()
                {
                    if s.check(x, 43.0, w, text, o.kinds[i]) {
                        o.kinds[i] = !o.kinds[i];
                    }
                }
            }
            let (from, to, by, k) = (o.from, o.to, o.by, o.kinds);
            // Пустой отрезок и негодный множитель MMD молча пропускает.
            let answer = s.finish([40.0, 60.0], [80.0, 60.0], 30.0);
            done(answer.map(|ok| ok && to > from && by > 0.0), || {
                app.studio.edit(|s| s.stretch(from, to, by, k[0], k[1], k[2]));
            })
        }
        Dialog::ScreenSize(size) => {
            let mut s = Sheet::new(ui, 100.0, 50.0);
            for (i, (x, text)) in [(10.0, t!("ширина")), (55.0, t!("высота"))].into_iter().enumerate() {
                s.text(x + 3.0, 5.0, 33.0, text);
                if let Some(v) = s.number(text, x, 15.0, 36.0, size[i] as f32, 0) {
                    size[i] = v.max(1.0) as u32;
                }
                s.start(OPENED, &size[i].to_string());
            }
            let size = *size;
            let answer = s.finish([16.0, 32.0], [55.0, 32.0], 30.0);
            // Слишком большой размер окно не принимает и остаётся открытым.
            if answer == Some(true) && size.iter().any(|v| *v > app.options().max_texture_size) {
                app.inform("", t!("Этот компьютер с таким размером не справится!"));
                return Some(true);
            }
            done(answer, || app.studio.edit(|s| s.project.settings.size = size))
        }
        Dialog::ShiftLips(by) => {
            let mut s = Sheet::new(ui, 75.0, 45.0);
            *by = leading(&s.typed(t!("на сколько кадров"), [16.0, 5.0, 45.0], "")).unwrap_or(0);
            s.start(OPENED, "");
            let by = *by;
            done(s.finish([6.0, 25.0], [40.0, 25.0], 30.0), || {
                app.studio.edit(|s| s.shift_panel_keys(mmd_scene::Panel::Mouth, by));
            })
        }
        Dialog::Blink(from, to) => {
            let mut s = Sheet::new(ui, 100.0, 50.0);
            for (x, text, value) in [(10.0, t!("с кадра"), &mut *from), (55.0, t!("по кадр"), &mut *to)] {
                s.text(x + 1.0, 5.0, 36.0, text);
                // Поля открываются пустыми, как у MMD.
                let kept = s.keep(text, String::new);
                if let Some(typed) = s.field(text, x, 15.0, 36.0, &kept) {
                    *value = typed.trim().parse().unwrap_or(0);
                    s.put(text, typed);
                }
                s.start(OPENED, "");
            }
            let (from, to) = (*from, *to);
            done(s.finish([16.0, 32.0], [55.0, 32.0], 30.0), || crate::dialogs::blink(app, from, to))
        }
        Dialog::ScaleCamera(parts) => {
            let mut s = Sheet::new(ui, 120.0, 190.0).japanese(&[([8.0, 127.0], [15.0, 127.0, 24.0, 0.0])]);
            multiply(&mut s, &mut parts[..6], own!("место", "камера"));
            for (i, (y, text)) in [(125.0, t!("даль")), (150.0, t!("обзор"))].into_iter().enumerate() {
                pair(&mut s, text, y, 8.0, &mut parts[6 + i]);
            }
            let p = *parts;
            done(s.finish([25.0, 170.0], [65.0, 170.0], 30.0), || {
                app.studio.edit(|s| s.scale_camera_keys([p[0], p[1], p[2]], [p[3], p[4], p[5]], p[6], p[7]));
            })
        }
        Dialog::ScaleBones(parts) => {
            let mut s = Sheet::new(ui, 120.0, 150.0);
            multiply(&mut s, parts, t!("место кости"));
            let p = *parts;
            done(s.finish([25.0, 130.0], [65.0, 130.0], 30.0), || {
                app.studio.edit(|s| s.scale_bone_keys([p[0], p[1], p[2]], [p[3], p[4], p[5]]));
            })
        }
        Dialog::ScaleMorphs(part) => {
            let mut s = Sheet::new(ui, 120.0, 45.0).japanese(&[([6.0, 7.0], [10.0, 7.0, 29.0, 0.0])]);
            pair(&mut s, own!("поправка", "сила"), 5.0, 6.0, part);
            let (by, plus) = *part;
            done(s.finish([26.0, 25.0], [65.0, 25.0], 30.0), || app.studio.edit(|s| s.scale_morph_keys(by, plus)))
        }
        Dialog::GroundShadow => {
            let value = &mut app.studio.project.settings.ground_shadow_brightness;
            level(ui, t!("яркость"), value);
            true
        }
        Dialog::EdgeWidth => {
            let m = app.studio.model_mut()?;
            let before = m.edge_width;
            level(ui, t!("толщина"), &mut m.edge_width);
            if m.edge_width != before {
                app.studio.touch();
            }
            true
        }
        Dialog::Accessories => accessories(app, ui),
        Dialog::Order(calc) => order(app, ui, *calc),
        Dialog::Gravity => gravity(app, ui),
        Dialog::PhysicsKeys => {
            const JAPANESE: &[Moved] = &[
                ([5.0, 15.0], [10.0, 15.0, 158.0, 0.0]),
                ([40.0, 27.0], [65.0, 26.0, 45.0, 0.0]),
                ([101.0, 28.0], [115.0, 28.0, 0.0, 0.0]),
            ];
            let mut s = Sheet::new(ui, 170.0, 70.0).japanese(JAPANESE);
            s.text(5.0, 15.0, 160.0, t!("Поменять все выбранные ключи (под физикой):"));
            let (what, end) = if japanese() { ("フレームを全て物理", "の状態にします") } else { (t!("физику"), ".") };
            s.text(5.0, 28.0, if japanese() { 58.0 } else { 34.0 }, what);
            s.text(101.0, 28.0, if japanese() { 50.0 } else { 60.0 }, end);
            let now = s.keep("физика ключей", || 0);
            if let Some(i) =
                s.combo(t!("физика ключей"), 40.0, 27.0, 60.0, &[t!("включить").into(), t!("выключить").into()], Some(now), true)
            {
                s.put("физика ключей", i);
            }
            done(s.finish([50.0, 50.0], [100.0, 50.0], 30.0), || {
                app.studio.edit(|s| s.set_physics_of_selected_keys(now == 0));
            })
        }
        Dialog::Outside(o) => outside(app, ui, o),
        Dialog::Names(_) => names(app, ui),
        Dialog::Toons => toons(app, ui),
        Dialog::Missing(question) if app.is_legacy() && !question.is_blunt() => missing(app, ui, question),
        Dialog::Video(plan) if app.is_legacy() => crate::export::sheet(app, ui, plan),
        Dialog::EffectLog if app.is_legacy() => crate::mapping::journal(app, ui),
        Dialog::EffectCode(text) => crate::mapping::listing(ui, text),
        Dialog::Rig(rig) => crate::rig::show(app, ui, rig),
        _ => return None,
    })
}

pub fn done<R>(answer: Option<bool>, work: impl FnOnce() -> R) -> bool {
    if answer == Some(true) {
        work();
    }
    answer.is_none()
}

/// Строка «имя * [ ] + [ ]».
/// Подпись углов: в японских окнах это слово есть и у нового вида.
pub fn angle() -> &'static str {
    if japanese() { "角度" } else { t!("угол") }
}

fn pair(s: &mut Sheet, name: &str, y: f32, x: f32, part: &mut (f32, f32)) {
    s.text(x, y + 2.0, 40.0 - x - 1.0, &format!("{name} *"));
    s.text(74.0, y + 2.0, 6.0, "+");
    factors(s, name, y, part);
}

/// Два поля строки: на что умножить и что прибавить.
fn factors(s: &mut Sheet, name: &str, y: f32, part: &mut (f32, f32)) {
    part.0 = s.typed_number(&format!("{name} *"), [40.0, y, 30.0], "1.0");
    s.start(OPENED, "1.0");
    part.1 = s.typed_number(&format!("{name} +"), [82.0, y, 30.0], "0.0");
}

fn multiply(s: &mut Sheet, parts: &mut [(f32, f32)], place: &str) {
    s.text(8.0, 5.0, 100.0, place);
    s.text(8.0, 60.0, 100.0, angle());
    for (i, part) in parts.iter_mut().enumerate() {
        let (y, axis) = ([15.0, 30.0, 45.0, 70.0, 85.0, 100.0][i], ["X", "Y", "Z"][i % 3]);
        // Имена полей не должны совпасть: у места и угла одни и те же оси.
        s.text(26.0, y + 2.0, 13.0, &format!("{axis} *"));
        s.text(74.0, y + 2.0, 6.0, "+");
        let what = if i < 3 { t!("место") } else { t!("угол") };
        factors(s, &format!("{what} {axis}"), y, part);
    }
}

/// Окно с одним ползунком от 0 до 2.
fn level(ui: &mut Ui, name: &str, value: &mut f32) {
    let mut s = Sheet::new(ui, 135.0, 40.0).japanese(&[([112.0, 14.0], [112.0, 14.0, 18.0, 0.0])]);
    s.text(3.0, 3.0, 100.0, name);
    if let Some(v) = s.slider(&format!("{name}, {}", t!("ползунок")), [0.0, 14.0, 110.0], *value, (0, 2)) {
        *value = v;
    }
    // Ползунок кончается на двух, а набрать MMD даёт любое число.
    if let Some(v) = s.number(name, 112.0, 14.0, 20.0, *value, 2) {
        *value = v;
    }
    for (x, text) in [(4.5, "0"), (53.5, "1"), (102.5, "2")] {
        s.text(x, 29.0, 6.0, text);
    }
}

fn numeric(app: &mut App, ui: &mut Ui) -> bool {
    let stage = app.studio.target == Target::Stage;
    let now = if stage {
        let c = &app.studio.project.camera_now;
        let (p, a) = (c.place(), c.angles());
        [p[0], p[1], p[2], a[0], a[1], a[2], -c.distance]
    } else {
        let Some(b) = app.studio.model().and_then(|m| m.now.bones.get(m.active)) else { return false };
        let (p, a) = (b.position.to_array(), mmd_scene::rotation_to_angles(b.rotation));
        [p[0], p[1], p[2], a[0], a[1], a[2], 0.0]
    };
    const TURN: &[Moved] =
        &[([14.0, 72.0], [21.0, 72.0, 18.0, 0.0]), ([14.0, 87.0], [21.0, 87.0, 18.0, 0.0]), ([14.0, 102.0], [21.0, 102.0, 18.0, 0.0])];
    let mut s = Sheet::new(ui, 82.0, if stage { 166.0 } else { 138.0 }).japanese(TURN);
    let mut wanted: [f32; 7] = s.keep("числа", || now);
    let before = wanted;
    s.text(8.0, 5.0, 70.0, if stage { t!("точка, куда смотрит камера") } else { t!("место") });
    s.text(8.0, 60.0, 70.0, if japanese() { "角度(°)" } else { own!("числа", "угол") });
    for (i, axis) in ["X", "Y", "Z"].into_iter().enumerate() {
        let labels = [own!("числа", "место {}", axis), if japanese() { format!("{axis}軸") } else { own!("числа", "угол {}", axis) }];
        for ((first, y, name), label) in [(0, 15.0, t!("место")), (3, 70.0, t!("угол"))].into_iter().zip(labels) {
            let (y, name) = (y + 15.0 * i as f32, format!("{name} {axis}"));
            s.text(14.0, y + 2.0, 25.0, &label);
            if let Some(v) = s.number(&format!("{name}…"), 40.0, y, 35.0, wanted[first + i], 3) {
                wanted[first + i] = v;
            }
            s.start(OPENED, &format!("{:.3}", wanted[first + i]));
        }
    }
    if stage {
        s.text(8.0, 117.0, 70.0, t!("расстояние"));
        if let Some(v) = s.number(&format!("{}…", t!("расстояние")), 40.0, 128.0, 35.0, wanted[6], 3) {
            wanted[6] = v;
        }
    }
    if wanted != before {
        s.put("числа", wanted);
    }
    let y = if stage { 148.0 } else { 120.0 };
    done(s.finish([10.0, y], [45.0, y], 30.0), || {
        let w = wanted;
        app.studio.edit(|s| {
            if stage {
                let c = &mut s.project.camera_now;
                if c.follow.is_none() {
                    c.distance = -w[6];
                }
                c.set_place([w[0], w[1], w[2]]);
                c.set_angles([w[3], w[4], w[5]]);
            } else {
                let turn = mmd_scene::angles_to_rotation([w[3], w[4], w[5]]);
                s.change_active(|b| (b.position, b.rotation) = ([w[0], w[1], w[2]].into(), turn));
            }
        });
    })
}

fn gravity(app: &mut App, ui: &mut Ui) -> bool {
    const JAPANESE: &[Moved] = &[
        ([11.0, 6.0], [7.0, 6.0, 25.0, 0.0]),
        ([53.0, 4.0], [33.0, 4.0, 0.0, 0.0]),
        ([100.0, 6.0], [80.0, 6.0, 42.0, 0.0]),
        ([128.0, 4.0], [124.0, 4.0, 0.0, 0.0]),
        ([5.0, 27.0], [8.0, 27.0, 22.0, 0.0]),
    ];
    let mut s = Sheet::new(ui, 160.0, 102.0).japanese(JAPANESE);
    let before = app.studio.project.gravity_now;
    let g = &mut app.studio.project.gravity_now;
    s.text(11.0, 6.0, 41.0, t!("ускорение"));
    if let Some(v) = s.number(t!("ускорение"), 53.0, 4.0, 20.0, g.acceleration, 2) {
        g.acceleration = v;
    }
    if s.check(100.0, 6.0, 28.0, t!("дрожание"), g.noisy) {
        g.noisy = !g.noisy;
    }
    let place = s.at(128.0, 4.0, 26.0, 12.0);
    if let Some(v) = s.c.number(t!("дрожание"), place, g.noise as f32, 0, g.noisy) {
        g.noise = v as i32;
    }
    for (i, axis) in ["X", "Y", "Z"].into_iter().enumerate() {
        let (y, name) = (25.0 + 14.0 * i as f32, t!("направление {}", axis));
        let first = own!("тяжесть", "направление {}", own!("тяжесть", "X"));
        let label =
            if japanese() { ["向き x", "y", "z"][i] } else { [&*first, own!("тяжесть", "Y"), own!("тяжесть", "Z")][i] };
        s.text(if i == 0 { 5.0 } else { 23.0 }, y + 2.0, if i == 0 { 25.0 } else { 8.0 }, label);
        if let Some(v) = s.slider(&format!("{name}…"), [31.0, y + 0.5, 97.0], g.direction[i], (-1, 1)) {
            g.direction[i] = v;
        }
        if let Some(v) = s.number(&name, 128.0, y, 21.0, g.direction[i], 2) {
            g.direction[i] = v;
        }
    }
    for (x, text) in [(34.0, "-1"), (78.0, "0"), (120.5, "1")] {
        s.text(x, 66.0, 8.0, text);
    }
    if app.studio.project.gravity_now != before {
        app.studio.touch_row(mmd_scene::Channel::Gravity);
    }
    if s.button([30.0, 81.0, 40.0, 15.0], own!("тяжесть", "записать"), true) {
        app.studio.edit(|s| s.register_gravity());
    }
    !s.button([90.0, 81.0, 40.0, 15.0], t!("закрыть"), true)
}

/// Справа от списка в японских окнах порядка.
const ORDERED: &[Moved] = &[
    ([117.0, 35.0], [122.0, 35.0, 51.0, 0.0]),
    ([115.0, 50.0], [115.0, 50.0, 15.0, 0.0]),
    ([145.0, 50.0], [145.0, 50.0, 15.0, 0.0]),
    ([120.0, 78.0], [105.0, 78.0, 0.0, 0.0]),
];

/// Список окна порядка: что в каком порядке стоит и какая строка выбрана. Сцена узнаёт о нём только по «ОК».
#[derive(Clone)]
struct Line {
    items: Vec<(Id, String)>,
    chosen: Option<usize>,
}

impl Line {
    /// При открытии ни одна строка не выбрана.
    fn new(items: impl Iterator<Item = (Id, String)>) -> Self {
        Self { items: items.collect(), chosen: None }
    }

    /// Список слева и кнопки «выше» и «ниже» справа. Истина — щёлкнули по строке.
    fn show(&mut self, s: &mut Sheet, title: &str) -> bool {
        let names: Vec<String> = self.items.iter().map(|i| i.1.clone()).collect();
        let picked = s.list(title, [3.0, 3.0, 95.0, 140.0], &names, self.chosen);
        self.chosen = picked.or(self.chosen);
        s.text(117.0, 35.0, 56.0, title);
        let (up, down) = if japanese() { ("上", "下") } else { (t!("выше"), t!("ниже")) };
        // Кнопки никогда не серые: без выбранной строки и на краю они просто ничего не делают.
        let (up, down) = (s.button([115.0, 50.0, 18.0, 15.0], up, true), s.button([145.0, 50.0, 18.0, 15.0], down, true));
        if let Some(row) = self.chosen {
            let to = if up { row.checked_sub(1) } else { Some(row + 1).filter(|to| down && *to < names.len()) };
            if let Some(to) = to {
                self.items.swap(row, to);
                self.chosen = Some(to);
            }
        }
        picked.is_some()
    }

    fn place(&self, id: Id) -> Option<usize> {
        self.items.iter().position(|i| i.0 == id)
    }
}

fn order(app: &mut App, ui: &mut Ui, calc: bool) -> bool {
    let project = &app.studio.project;
    let ids: Vec<Id> = if calc { project.order.clone() } else { project.models.iter().map(|m| m.id).collect() };
    let name = |id: &Id| project.model(*id).map_or("", |m| shown(&m.name, &m.name_en)).to_owned();
    let mut s = Sheet::new(ui, 175.0, 145.0).japanese(ORDERED);
    let mut line = s.keep("порядок", || Line::new(ids.iter().map(|id| (*id, name(id)))));
    line.show(&mut s, if calc { t!("порядок расчёта") } else { t!("порядок рисования") });
    s.put("порядок", line.clone());
    let answer = s.answer([105.0, 117.0], [140.0, 117.0], 30.0);
    done(answer, || {
        app.studio.change(|s| {
            if calc {
                s.project.order.sort_by_key(|id| line.place(*id));
            } else {
                s.project.models.sort_by_key(|m| line.place(m.id));
            }
        });
        if !calc {
            // MMD заполняет список моделей заново и остаётся на его первой строке.
            app.studio.set_target(Target::Stage);
            app.timeline.home();
        }
    })
}

fn accessories(app: &mut App, ui: &mut Ui) -> bool {
    let mut s = Sheet::new(ui, 175.0, 145.0).japanese(ORDERED);
    let mut line = s
        .keep("порядок аксессуаров", || Line::new(app.studio.project.accessories.iter().map(|a| (a.id, a.name.clone()))));
    let after = app.studio.project.settings.accessories_after;
    let [mut name, mut after]: [String; 2] = s.keep("имя и номер", || [String::new(), after.to_string()]);
    if line.show(&mut s, t!("порядок рисования"))
        && let Some((_, chosen)) = line.chosen.and_then(|i| line.items.get(i))
    {
        name = chosen.clone();
    }
    s.text(104.0, 4.0, 68.0, t!("имя (Enter — принять)"));
    // Оба поля живут с каждой буквой: имя ждёт Enter, а число тут же правится и показывает своё место в списке.
    s.c.live = true;
    if let Some(typed) = s.field(t!("имя аксессуара"), 106.0, 15.0, 65.0, &name) {
        name = typed;
    }
    if japanese() {
        for (x, y, text) in [(130.0, 80.0, "番目より後の"), (105.0, 92.0, "ｱｸｾｻﾘはﾓﾃﾞﾙ描写後"), (105.0, 104.0, "に描写する")]
        {
            s.text(x, y, 173.0 - x, text);
        }
    } else {
        s.text(102.0, 82.0, 17.0, t!("после"));
        let tail = t!("-го — уже поверх моделей");
        match tail.split_once('\n') {
            // У MMD «th» стоит за полем, а остальное — строками под ним.
            Some((th, rest)) => {
                s.text(150.0, 82.0, 20.0, th);
                for (i, line) in rest.lines().enumerate() {
                    s.text(102.0, 90.0 + 8.0 * i as f32, 71.0, line);
                }
            }
            None => s.text(102.0, 94.0, 71.0, tail),
        }
    }
    if let Some(typed) = s.field(t!("после какого"), 120.0, 78.0, 25.0, &after) {
        let wanted = leading::<i64>(&typed).unwrap_or(0);
        let number = wanted.clamp(0, line.items.len() as i64);
        after = if number == wanted && number > 0 { typed } else { number.to_string() };
        line.chosen = Some(number as usize).filter(|i| *i < line.items.len());
        if let Some(field) = s.c.last.as_ref().filter(|f| f.has_focus()) {
            s.c.ui.data_mut(|d| d.insert_temp(field.id, after.clone()));
        }
    }
    s.c.live = false;
    let in_number = s.c.last.as_ref().is_some_and(|f| f.has_focus() || f.lost_focus());
    if s.c.ui.input(|i| i.key_pressed(egui::Key::Enter))
        && !in_number
        && !name.is_empty()
        && let Some((_, own)) = line.chosen.and_then(|i| line.items.get_mut(i))
    {
        *own = name.clone();
    }
    s.put("порядок аксессуаров", line.clone());
    s.put("имя и номер", [name, after.clone()]);
    let answer = s.answer([105.0, 117.0], [140.0, 117.0], 30.0);
    done(answer, || {
        app.studio.change(|s| {
            s.project.settings.accessories_after = leading(&after).unwrap_or(0);
            s.project.accessories.sort_by_key(|a| line.place(a.id));
            for (a, (_, name)) in s.project.accessories.iter_mut().zip(line.items) {
                a.name = name;
            }
        });
        // Список аксессуаров MMD тоже остаётся на первой строке.
        app.studio.accessory = app.studio.project.accessories.first().map(|a| a.id);
    })
}

fn outside(app: &mut App, ui: &mut Ui, o: &mut Outside) -> bool {
    /// Так MMD пишет в окне, что показывать нечего.
    const NOTHING: &str = "------";
    let Some(own) = app.studio.model().filter(|m| m.id == o.model) else { return false };
    let project = &app.studio.project;
    let asset = own.asset.clone();
    let title = |bone: &mmd_format::pmx::Bone| shown(&bone.name, &bone.name_en).to_owned();
    let mut subjects = vec![t!("корень").to_owned()];
    subjects.extend(asset.parentable.iter().map(|b| title(&asset.pmx.bones[*b])));
    let mut targets = vec![t!("ни к какой").to_owned(), t!("земля").to_owned()];
    targets.extend(project.models.iter().map(|m| {
        let name = shown(&m.name, &m.name_en);
        if m.id == o.model { format!("({name})") } else { name.to_owned() }
    }));
    let offered = |id: Id| -> Vec<usize> {
        project.model(id).map_or_else(Vec::new, |m| (0..m.asset.pmx.bones.len()).filter(|b| m.asset.is_target(*b)).collect())
    };

    let mut s = Sheet::new(ui, 210.0, 175.0).japanese(&[([20.0, 25.0], [20.0, 25.0, 0.0, 13.0]), ([94.0, 25.0], [94.0, 25.0, 0.0, 13.0])]);
    s.group(5.0, 5.0, 200.0, 90.0, if japanese() { "外部親設定" } else { own!("привязка", "привязка к чужой кости") });
    s.text(15.0, 15.0, 90.0, t!("кость этой модели"));
    if s.button([20.0, 25.0, 10.0, 12.0], "<", o.row > 0) {
        o.row -= 1;
    }
    if s.button([94.0, 25.0, 10.0, 12.0], ">", o.row + 1 < subjects.len()) {
        o.row += 1;
    }
    if let Some(i) = s.combo(t!("кость этой модели"), 31.0, 25.0, 62.0, &subjects, Some(o.row), true) {
        o.row = i;
    }
    s.text(26.0, 45.0, 80.0, t!("к какой модели"));
    let chosen = match o.outer() {
        Outer::Own => Some(0),
        Outer::World => Some(1),
        Outer::Bone(at) => project.models.iter().position(|m| m.id == at.model).map(|i| i + 2),
    };
    if let Some(i) = s.combo(t!("к какой модели"), 31.0, 55.0, 62.0, &targets, chosen, true) {
        o.set_outer(match i.checked_sub(2).map(|i| project.models[i].id) {
            // Если первая кость скрыта, MMD привязывает к ней, а показывает другую: это огрех, и он не повторён.
            Some(model) => Outer::Bone(BoneRef { model, bone: offered(model).first().copied().unwrap_or(0) }),
            None if i == 1 => Outer::World,
            None => Outer::Own,
        });
    }
    s.text(120.0, 45.0, 80.0, t!("к какой кости"));
    let held = o.outer().bone().and_then(|at| Some((at, project.model(at.model)?)));
    let (bones, names, chosen) = held.map_or_else(
        || (Vec::new(), vec![NOTHING.to_owned()], Some(0)),
        |(at, m)| {
            let bones = offered(at.model);
            let names = bones.iter().map(|b| title(&m.asset.pmx.bones[*b])).collect();
            // Скрытой кости из файла в списке нет, но привязка к ней остаётся.
            let chosen = bones.iter().position(|b| *b == at.bone);
            (bones, names, chosen)
        },
    );
    if let Some(i) = s.combo(t!("к какой кости"), 125.0, 55.0, 62.0, &names, chosen, true)
        && let Some((at, _)) = held
    {
        o.set_outer(Outer::Bone(BoneRef { bone: bones[i], ..at }));
    }
    let attach = s.button([80.0, 75.0, 50.0, 15.0], t!("привязать"), true);
    s.group(5.0, 105.0, 200.0, 70.0, t!("место относительно чужой кости (считается само)"));
    let bone = o.row.checked_sub(1).and_then(|slot| asset.parentable.get(slot).copied());
    let seat = bone.and_then(|b| o.places.seat(own, &o.show, b));
    let place = seat.map(|(place, _)| place.to_array());
    let turn = seat.map(|(_, turn)| mmd_scene::rotation_to_angles(turn));
    let (at, round) = (
        own!("привязка", "место {}", "X"),
        if japanese() { own!("привязка", "回転 X").to_owned() } else { own!("привязка", "угол {}", "X") },
    );
    for (values, y, name, label) in [(place, 120.0, t!("место"), at), (turn, 135.0, if japanese() { "回転" } else { t!("угол") }, round)]
    {
        s.text(10.0, y + 2.0, 24.0, &label);
        for (i, axis) in ["X", "Y", "Z"].into_iter().enumerate() {
            let x = 35.0 + 55.0 * i as f32;
            if i > 0 {
                s.text(x - 6.0, y + 2.0, 5.0, axis);
            }
            let rect = s.at(x, y, 45.0, 12.0);
            let name = format!("{name} {axis}, {}", t!("относительно"));
            match values {
                Some(values) => _ = s.c.number(&name, rect, values[i], 6, false),
                None => _ = s.c.field(&name, rect, NOTHING, false),
            }
        }
    }
    let write = s.button([80.0, 155.0, 50.0, 15.0], if japanese() { "ﾌﾚｰﾑ登録" } else { own!("привязка", "записать") }, bone.is_some());
    if attach {
        app.studio.edit(|s| s.register_outer(&o.show));
        o.written = true;
    }
    if write && let Some(bone) = bone {
        let curves = app.curves_for_key();
        app.studio.edit(|s| s.register_seat(bone, &o.show, &o.places, curves));
        o.written = true;
    }
    true
}

fn names(app: &mut App, ui: &mut Ui) -> bool {
    let Some(asset) = app.studio.model().map(|m| m.asset.clone()) else { return false };
    let pmx = &asset.pmx;
    let mut s = Sheet::new(ui, 226.0, 228.0);
    s.text(12.0, 5.0, 41.0, t!("имя модели"));
    if let Some(text) = s.field(t!("имя модели"), 54.0, 3.0, 72.0, &pmx.info.name_en) {
        crate::enhance::change(app, |p| p.info.name_en = text);
    }
    s.text(12.0, 27.0, 41.0, t!("описание"));
    let place = s.at(54.0, 23.0, 160.0, 59.0);
    s.c.ui.painter().rect_filled(place, 0.0, Color32::WHITE);
    let id = memory("описание");
    let mut text: String = s.c.ui.data(|d| d.get_temp(id)).unwrap_or_else(|| pmx.info.comment_en.clone());
    let mut child = s.c.ui.new_child(egui::UiBuilder::new().max_rect(place.shrink(3.0)));
    let edit = egui::ScrollArea::both().id_salt("описание").show(&mut child, |ui| {
        ui.add(
            egui::TextEdit::multiline(&mut text)
                .frame(egui::Frame::NONE)
                .desired_width(f32::INFINITY)
                .code_editor()
                .font(theme::dialog(12.0)),
        )
    });
    let edit = edit.inner;
    if edit.lost_focus() {
        s.c.ui.data_mut(|d| d.remove::<String>(id));
        if text != pmx.info.comment_en {
            crate::enhance::change(app, |p| p.info.comment_en = text);
        }
    } else if edit.has_focus() {
        s.c.ui.data_mut(|d| d.insert_temp(id, text));
    }
    // Окно открылось: MMD выделяет первую кость, какой бы она ни была.
    let opened = s.c.ui.data(|d| d.get_temp::<[usize; 3]>(memory("имена"))).is_none();
    if opened && !pmx.bones.is_empty() {
        app.studio.choose_named(Some(0));
        app.view.tool = crate::view::Tool::Select;
    }
    let mut chosen: [usize; 3] = s.keep("имена", Default::default);
    // Служебных групп «Root» и «表情» в списке нет: в файле PMD их имена не хранятся.
    let own: Vec<usize> = (0..pmx.display_frames.len()).filter(|f| !pmx.display_frames[*f].special).collect();
    let lists: [(&str, Vec<(&str, &str)>); 3] = [
        (t!("имя кости"), pmx.bones.iter().map(|b| (b.name.as_str(), b.name_en.as_str())).collect()),
        (t!("имя морфа"), pmx.morphs.iter().map(|m| (m.name.as_str(), m.name_en.as_str())).collect()),
        (t!("имя группы"), own.iter().map(|f| &pmx.display_frames[*f]).map(|f| (f.name.as_str(), f.name_en.as_str())).collect()),
    ];
    for (kind, (title, list)) in lists.into_iter().enumerate() {
        let y = 92.0 + 38.0 * kind as f32;
        s.group(8.0, y, 209.0, 31.0, title);
        let last = list.len().saturating_sub(1);
        let i = chosen[kind].min(last);
        let names: Vec<String> = list.iter().map(|n| n.0.to_owned()).collect();
        // Стрелки ходят по кругу.
        let mut picked = s.combo(&format!("{title}…"), 15.0, y + 13.0, 62.0, &names, Some(i), !list.is_empty());
        if s.button([82.0, y + 13.0, 11.0, 12.0], "<", !list.is_empty()) {
            picked = Some(i.checked_sub(1).unwrap_or(last));
        }
        if s.button([93.0, y + 13.0, 11.0, 12.0], ">", !list.is_empty()) {
            picked = Some(if i < last { i + 1 } else { 0 });
        }
        if let Some((_, english)) = list.get(i)
            && let Some(text) = s.field(title, 124.0, y + 13.0, 84.0, english)
        {
            crate::enhance::change(app, |p| {
                *(match kind {
                    0 => &mut p.bones[i].name_en,
                    1 => &mut p.morphs[i].name_en,
                    _ => &mut p.display_frames[own[i]].name_en,
                }) = text;
            });
        }
        if let Some(i) = picked {
            chosen[kind] = i;
            if kind == 0 {
                app.studio.choose_named(Some(i).filter(|b| asset.is_shown_by_name(*b)));
            }
            // Курсор встаёт в поле имени, и всё в нём выделено: можно сразу печатать.
            if let Some(field) = s.c.last.clone() {
                s.c.enter_field(&field, list[i].1);
            }
        }
    }
    s.put("имена", chosen);
    let done = s.button([90.0, 207.0, 37.0, 14.0], t!("ОК"), true);
    if done {
        crate::enhance::remind(app);
    }
    !done
}

/// Окна «pmm ver.2.0 load»: модели нет на месте или она не та.
fn missing(app: &mut App, ui: &mut Ui, question: &crate::files::Question) -> bool {
    let m = &question.missing;
    let path = m.path.display();
    let text = match (m.differs, m.again) {
        (true, false) => t!("Строение модели не такое, как в pmm. Файл: {}", path),
        (true, true) => t!("Строение и этой модели не такое, как в pmm. Файл: {}", path),
        _ => t!("Не открывается файл модели: {}", path),
    };
    let choices: &[&str] = if m.differs {
        &[
            t!("Подогнать данные pmm под эту модель и продолжить"),
            t!("Указать другой файл модели"),
            t!("Пропустить эту модель и продолжить"),
            t!("Не загружать этот проект"),
        ]
    } else {
        &[t!("Указать, где лежит файл модели, и загрузить"), t!("Пропустить эту модель и продолжить"), t!("Не загружать этот проект")]
    };
    let mut s = Sheet::new(ui, 220.0, 40.0 + 20.0 * choices.len() as f32);
    s.text(10.0, 15.0, 200.0, &text);
    let entered = s.c.ui.input(|i| i.key_pressed(egui::Key::Enter)).then_some(0);
    let mut pressed = None;
    for (i, choice) in choices.iter().enumerate() {
        if s.button([10.0, 40.0 + 20.0 * i as f32, 200.0, 14.0], choice, true) {
            pressed = Some(i);
        }
    }
    let answer = match (pressed.or(entered), m.differs) {
        (Some(0), true) => Resolution::Fit,
        (Some(1), true) | (Some(0), false) => match app.pick_missing(false, &files::name(&m.path)) {
            Some(path) => Resolution::Use(path),
            None => return true,
        },
        (Some(2), true) | (Some(1), false) => Resolution::Skip,
        (Some(_), _) => Resolution::Cancel,
        (None, _) => return true,
    };
    let _ = question.answer.send(answer);
    false
}

fn toons(app: &mut App, ui: &mut Ui) -> bool {
    let Some(asset) = app.studio.model().map(|m| m.asset.clone()) else { return false };
    let legacy = app.is_legacy();
    let own = app.studio.model().map_or(0, |m| m.id);
    let plain = |number: u8| format!("toon{:02}.bmp", number + 1);
    let now: Vec<String> = (0..10).map(|n| app.toons.get(&(own, n)).map_or_else(|| plain(n), |p| files::name(p))).collect();
    let mut s = Sheet::new(ui, 193.0, 103.0);
    let mut names = s.keep("картинки теней", || now.clone());
    let mut change = None;
    for number in 0..10u8 {
        let (x, y) = (f32::from(number / 5) * 97.0, 8.0 + 14.0 * f32::from(number % 5));
        s.text(3.0 + x, y + 2.0, 24.0, &own!("тени", "tex{}", format!("{:02}", number + 1)));
        let place = s.at(28.0 + x, y, if legacy { 59.0 } else { 47.0 }, 12.0);
        let i = usize::from(number);
        if let Some(text) = s.c.field(&plain(number), place, &names[i], true) {
            names[i] = text.trim().to_owned();
        }
        if !legacy
            && s.button([76.0 + x, y, 11.0, 12.0], "…", true)
            && let Some(path) = app.pick("toon", t!("картинки теней (toon)"), &["bmp", "png", "tga", "jpg"])
        {
            change = Some((number, path));
        }
    }
    if let Some((number, path)) = change {
        names[usize::from(number)] = files::name(&path);
        crate::enhance::set_toons(app, &[(number, path)]);
    }
    s.put("картинки теней", names.clone());
    let answer = s.finish([42.0, 84.0], [107.0, 84.0], 43.0);
    if answer != Some(true) {
        return answer.is_none();
    }
    // Имена проверяются по «ОК». MMD закрывает окно и тогда, когда какого-то файла нет, только без напоминания.
    let (mut found, mut all) = (Vec::new(), true);
    for number in 0..10u8 {
        let name = &names[usize::from(number)];
        if *name == plain(number) || app.toons.get(&(own, number)).is_some_and(|p| files::name(p) == *name) {
            continue;
        }
        match asset.path.parent().map(|p| p.join(name)).filter(|p| p.is_file()) {
            Some(path) => found.push((number, path)),
            None => {
                all = false;
                let text = t!("Нет файла «{}».\n\nПоложите его в папку с файлом модели.", name, name);
                app.inform(own!("вопрос", "картинки теней (toon)"), text);
            }
        }
    }
    if !found.is_empty() {
        crate::enhance::set_toons(app, &found);
    }
    if all {
        crate::enhance::remind(app);
    }
    !all && !legacy
}
