//! Главное окно прежнего вида: вкладки, список и поля стоят там же, где в PMX Editor.
//!
//! Размеры — точки его окна: страница вкладки 636×312. Если места больше, список
//! растягивается, а поля держатся правого края, как и там.

mod little;
mod look;
mod model;
pub(super) mod morph;
mod paint;
mod physics;
mod shape;
mod skeleton;
mod tool;

use eframe::egui::{Align2, Color32, FontFamily, FontId, Rect, Stroke, StrokeKind, Ui, pos2, vec2};
use sabi_ui::classic::{Classic, Rows, fit};

use super::menus::RowAct;
use super::*;
use crate::panels::ListAction;
use crate::selection::Picked;
use crate::vertices::SelectMode;

/// Размер страницы вкладки в старом редакторе.
const PAGE: egui::Vec2 = vec2(636.0, 312.0);
/// Главное окно, когда 3D-вид стоит в своём.
const SMALL: egui::Vec2 = egui::Vec2::new(660.0, 410.0);
/// Ширина колонки с формой: как окно старого редактора.
pub(super) const WIDTH: f32 = 652.0;
pub(super) const MIN_WIDTH: f32 = PAGE.x + 8.0;
const TABS: f32 = 22.0;
/// Полоса «подробно» под полями и наименьшая высота того, что под ней.
const BAR: f32 = 20.0;
const EXTRA: f32 = 110.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Focus {
    #[default]
    None,
    Main,
    Rows,
}

/// Что в форме помнится между кадрами. В модель и в историю не входит.
#[derive(Default)]
pub(super) struct FormState {
    /// Показаны английские имена.
    english: bool,
    /// Чьи поля нарисованы и правят ли одно из них.
    shown: Option<(Tab, Option<usize>)>,
    editing: bool,
    typed: bool,
    /// Команда, которая ждёт, пока набранное попадёт в модель.
    after: Option<&'static str>,
    pub vertex: Option<usize>,
    face: Option<usize>,
    /// Строка второго списка: звено IK, смещение морфа, запись рамки, привязка мягкого тела.
    row: Picked,
    /// В какой список щёлкнули последним: ему и достаются клавиши.
    pub focus: Focus,
    /// Чего клавиши просят от второго списка.
    pub asked: Option<RowAct>,
    /// Скопированные номера: чьи они и какие.
    pub copied: Option<(List, Vec<usize>)>,
    /// Номер дополнительного UV.
    channel: usize,
    /// Показаны точки SDEF, а не имена костей.
    sdef: bool,
    /// Вместе с гранями нормали не переворачиваются.
    keep_normals: bool,
    /// Окружение меняется вместе с основным цветом.
    sync_ambient: bool,
    /// Что добавляют в рамку и по каким признакам отбирают.
    add_morph: usize,
    add_bone: usize,
    by_kind: Option<usize>,
    by_panel: Option<usize>,
    with_hidden: bool,
    with_disabled: bool,
    /// Вид, в который переводят морф.
    kind: usize,
    joint_bone: usize,
    anchor_body: usize,
    anchor_vertex: usize,
    anchor_near: bool,
    help: bool,
    /// Подробные свойства раскрыты под полями.
    details: bool,
    /// 3D-вид стоит в своём окне, и главное ужато до формы; `full` — каким оно было.
    apart: bool,
    full: Option<egui::Vec2>,
    /// Окна маскировки и отображения.
    look: look::Look,
    /// Окна объекта, расширенной правки и фигур.
    shape: shape::Shape,
    /// Окна веса, помощника и морфов.
    paint: paint::Paint,
    shaping: morph::Shaping,
    little: little::Little,
}

/// О чём форма просит программу.
#[derive(Clone)]
pub(super) enum Wish {
    List(List, ListAction),
    Command(&'static str),
    /// Номера выбранных строк — в буфер обмена.
    Numbers(List),
    NewBone(super::classic::NewBone),
    BoneType(super::classic::BoneType),
    NewMorph(u8),
    /// Добавить на место выбранного (`false`) или в конец списка.
    AddAt(List, bool),
    NameByLinks(List),
    SaveRows,
    /// Перейти к объекту, по имени которого щёлкнули дважды.
    Jump(Tab, usize),
    MergeMaterials,
    DuplicateMaterials(pmx_doc::ops::material::Copy),
    /// Запомнить свойства главного из выбранных материалов и нанести их на все выбранные.
    TakeMaterial(Vec<pmx_doc::ops::material::Part>),
    PutMaterial,
    Mask(super::menus::Mask),
    Say(String),
    /// Раскрыть или спрятать подробные свойства.
    Details(bool),
    /// Открыть редактор выбранного морфа.
    EditMorph,
    /// Собрать новый морф вершин или UV правкой модели.
    DraftMorph,
}

fn font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("classic".into()))
}

fn label_font(_: &str, size: f32) -> FontId {
    font(size)
}

/// Число так, как его пишет старый редактор: без лишних нулей.
fn number(value: f32) -> String {
    let short = format!("{}", (f64::from(value) * 1e5).round() / 1e5 + 0.0);
    if value == 0.0 || short != "0" { short } else { value.to_string() }
}

/// «Номер : имя» для строк и выпадающих списков.
fn numbered<'n>(names: impl Iterator<Item = &'n str>) -> Vec<String> {
    names.enumerate().map(|(i, name)| format!("{i} : {name}")).collect()
}

/// Элемент по номеру из файла: там бывает и −1.
fn item<T>(list: &[T], index: i32) -> Option<&T> {
    usize::try_from(index).ok().and_then(|i| list.get(i))
}

fn or_dash(name: Option<&str>) -> &str {
    name.unwrap_or("-")
}

/// Щелчок по строке списка Windows: повторный выбора не снимает.
fn pick(picked: &mut Picked, index: usize, count: usize, modifiers: egui::Modifiers) {
    if modifiers.shift {
        picked.extend_to(index, &(0..count).collect::<Vec<_>>());
    } else if modifiers.command {
        picked.toggle(index);
    } else {
        picked.set(Some(index));
    }
}

/// Что набрали в ряду чисел. Нетронутые остаются как были, без потери точности.
#[derive(Clone, Copy, Default)]
struct Typed([Option<f32>; 4]);

impl Typed {
    fn put(&self, values: &mut [f32]) {
        values.iter_mut().zip(self.0).for_each(|(old, new)| *old = new.unwrap_or(*old));
    }
}

pub(super) struct Form<'a> {
    c: Classic<'a>,
    /// На сколько страница шире и выше прежней.
    dx: f32,
    dy: f32,
    /// На сколько вниз растягиваются вторые списки.
    low: f32,
    /// Есть что править.
    on: bool,
    /// Имя, по которому щёлкнули дважды.
    jump: Option<(Tab, usize)>,
}

impl Form<'_> {
    /// Место, держащееся правого края.
    fn at(&self, x: f32, y: f32, w: f32, h: f32) -> Rect {
        self.c.at(x + self.dx, y, w, h)
    }

    /// Подпись; переводы длиннее исходных слов, поэтому ужимаются до ширины `w`.
    fn label(&self, x: f32, y: f32, w: f32, text: &str) {
        self.write(self.at(x, y, w, 13.0), text, Align2::LEFT_CENTER, 11.5);
    }

    fn write(&self, rect: Rect, text: &str, align: Align2, size: f32) {
        let font = fit(self.c.ui, text, font(size), rect.width());
        let color = if self.on { Color32::BLACK } else { Color32::from_gray(130) };
        self.c.ui.painter().text(align.pos_in_rect(&rect), align, text, font, color);
    }

    /// Имя из модели рядом с её номером: длинное обрезается.
    fn name(&self, x: f32, y: f32, w: f32, text: &str) {
        let rect = self.at(x, y, w, 13.0);
        let painter = self.c.ui.painter().with_clip_rect(rect.intersect(self.c.ui.clip_rect()));
        painter.text(rect.left_center(), Align2::LEFT_CENTER, text, font(11.5), Color32::BLACK);
    }

    /// Имя связанного объекта: двойной щелчок ведёт к нему.
    fn link(&mut self, (x, y, w): (f32, f32, f32), text: &str, tab: Tab, index: i32) {
        self.name(x, y, w, text);
        let Ok(index) = usize::try_from(index) else { return };
        let rect = self.at(x, y, w, 13.0);
        let id = self.c.ui.scope_id().with(("переход", x as i32, y as i32));
        let response = self.c.ui.interact(rect, id, egui::Sense::click());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Link, true, t!("Перейти: {}", text)));
        if response.double_clicked() {
            self.jump = Some((tab, index));
        }
    }

    fn group(&mut self, x: f32, y: f32, w: f32, h: f32, title: &str) {
        let rect = self.at(x, y, w, h);
        self.c.group(rect, title);
    }

    fn num(&mut self, name: &str, x: f32, y: f32, w: f32, value: f32) -> Option<f32> {
        let (rect, text) = (self.at(x, y, w, 20.0), number(value));
        let typed = self.c.field_aligned(name, rect, &text, self.on, Align2::RIGHT_CENTER)?;
        typed.trim().replace(',', ".").parse().ok().filter(|v: &f32| v.is_finite())
    }

    fn int(&mut self, name: &str, x: f32, y: f32, w: f32, value: i32) -> Option<i32> {
        let rect = self.at(x, y, w, 20.0);
        self.c.field_aligned(name, rect, &value.to_string(), self.on, Align2::RIGHT_CENTER)?.trim().parse().ok()
    }

    fn line(&mut self, name: &str, x: f32, y: f32, w: f32, value: &str) -> Option<String> {
        let rect = self.at(x, y, w, 20.0);
        self.c.field_aligned(name, rect, value, self.on, Align2::LEFT_CENTER)
    }

    /// Несколько чисел в ряд. `scale` — во сколько раз на экране больше. Набор «1; 2; 3» заполняет весь ряд.
    fn row(&mut self, name: &str, xs: &[f32], y: f32, w: f32, values: &[f32], scale: f32) -> Option<Typed> {
        let mut typed = Typed::default();
        let mut asked = None;
        for (n, (x, value)) in xs.iter().zip(values).enumerate() {
            let (rect, text) = (self.at(*x, y, w, 20.0), number(value * scale));
            let name = format!("{name} {}", ["X", "Y", "Z", "W"][n]);
            let entered = self.c.field_aligned(&name, rect, &text, self.on, Align2::RIGHT_CENTER);
            let open = |r: &egui::Response| r.secondary_clicked() || egui::Popup::is_id_open(&r.ctx, r.id.with("popup"));
            asked = asked.or(self.c.last.take().filter(|r| self.on && open(r)).map(|r| (r, text)));
            let Some(text) = entered else { continue };
            match typed_numbers(&text)[..] {
                [] => {}
                [one] => typed.0[n] = Some(one / scale),
                ref all => all.iter().zip(&mut typed.0).take(values.len()).for_each(|(v, place)| *place = Some(v / scale)),
            }
        }
        if let Some((field, text)) = asked {
            self.vector_menu(&field, &text, values, scale, &mut typed);
        }
        typed.0.iter().any(Option::is_some).then_some(typed)
    }

    /// Меню правой кнопки у ряда чисел: скопировать и вставить их все сразу.
    fn vector_menu(&self, field: &egui::Response, text: &str, values: &[f32], scale: f32, typed: &mut Typed) {
        let kept = egui::Id::unique("скопированный ряд чисел");
        let ctx = field.ctx.clone();
        egui::Popup::context_menu(field).show(|ui| {
            if ui.button(t!("Копировать вектор")).clicked() {
                let shown: Vec<f32> = values.iter().map(|v| v * scale).collect();
                ctx.copy_text(shown.iter().map(|v| number(*v)).collect::<Vec<_>>().join("; "));
                ctx.data_mut(|d| d.insert_temp(kept, shown));
                ui.close();
            }
            let copied: Option<Vec<f32>> = ctx.data(|d| d.get_temp(kept));
            if ui.add_enabled(copied.is_some(), egui::Button::new(t!("Вставить вектор"))).clicked() {
                copied.iter().flatten().zip(&mut typed.0).take(values.len()).for_each(|(v, place)| *place = Some(v / scale));
                ui.close();
            }
            // Текст из буфера попадает в поле и становится значением, когда из поля выйдут.
            if ui.button(t!("Вставить из буфера")).clicked() {
                self.c.enter_field(field, text);
                ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaste);
                ui.close();
            }
        });
    }

    fn check(&mut self, x: f32, y: f32, w: f32, text: &str, on: bool) -> bool {
        self.c.check(x + self.dx, y + 1.0, w, text, on, self.on)
    }

    fn radio(&mut self, x: f32, y: f32, w: f32, text: &str, on: bool) -> bool {
        self.c.radio(x + self.dx, y + 1.0, w, text, on, self.on)
    }

    fn press(&mut self, x: f32, y: f32, w: f32, h: f32, text: &str) -> bool {
        self.toggle(x, y, w, h, text, false)
    }

    /// Кнопка, которая остаётся нажатой.
    fn toggle(&mut self, x: f32, y: f32, w: f32, h: f32, text: &str, on: bool) -> bool {
        let rect = self.at(x, y, w, h);
        self.c.button(rect, text, on, self.on).clicked()
    }

    fn combo(&mut self, name: &str, x: f32, y: f32, w: f32, items: &[String], chosen: Option<usize>) -> Option<usize> {
        let rect = self.at(x, y, w, 21.0);
        self.c.combo(name, rect, items, chosen, self.on)
    }

    /// Переключатель «японское имя — английское».
    fn language(&mut self, x: f32, y: f32, english: &mut bool) {
        for (n, (title, value)) in [("JP", false), ("EN", true)].into_iter().enumerate() {
            let rect = self.at(x + 25.0 * n as f32, y, 25.0, 20.0);
            if self.c.button(rect, title, *english == value, true).clicked() {
                *english = value;
            }
        }
    }

    /// Имя объекта на выбранном языке. Возвращает новое.
    fn title(&mut self, x: f32, y: f32, w: f32, jp: &str, en: &str, english: bool) -> Option<String> {
        self.line(if english { t!("Имя (англ.)") } else { t!("Имя") }, x, y, w, if english { en } else { jp })
    }

    /// Поле с несколькими строками.
    fn area(&mut self, name: &str, rect: Rect, value: &str) -> Option<String> {
        let painter = self.c.ui.painter();
        painter.rect(rect, 0.0, Color32::WHITE, Stroke::new(1.0, Color32::from_gray(171)), StrokeKind::Inside);
        let inner = rect.shrink(1.0);
        let mut child = self.c.ui.new_child(egui::UiBuilder::new().id_salt(name).max_rect(inner));
        child.set_clip_rect(inner.intersect(self.c.ui.clip_rect()));
        let mut text = value.to_owned();
        let on = self.on;
        let response = egui::ScrollArea::vertical().auto_shrink(false).show(&mut child, |ui| {
            let edit = egui::TextEdit::multiline(&mut text)
                .font(font(11.5))
                .text_color(Color32::BLACK)
                .frame(egui::Frame::NONE.inner_margin(egui::Margin::symmetric(3, 2)));
            ui.add_enabled(on, edit.desired_width(f32::INFINITY).min_size(inner.size()))
        });
        let response = response.inner;
        response.widget_info(|| {
            let mut info = egui::WidgetInfo::text_edit(on, value, &text, "");
            info.label = Some(name.to_owned());
            info
        });
        response.changed().then_some(text)
    }

    /// Поле «номер», счётчик строк, список и кнопки под ним. `left` — у левого края страницы.
    #[allow(clippy::too_many_arguments)]
    fn list(
        &mut self,
        name: &str,
        (jump, count, rect): (Rect, Rect, Rect),
        rows: &Rows<'_>,
        buttons: bool,
        menu: Option<&mut dyn FnMut(&mut Ui)>,
    ) -> (Option<(usize, egui::Modifiers)>, Option<ListAction>) {
        let on = std::mem::replace(&mut self.on, true);
        let number = rows.main.map_or(String::from("0"), |m| m.to_string());
        let typed = self.c.field_aligned(&t!("{}: номер", name), jump, &number, true, Align2::RIGHT_CENTER);
        let typed = typed.and_then(|t| t.trim().parse::<usize>().ok()).filter(|i| *i < rows.count);
        self.write(count, &rows.count.to_string(), Align2::RIGHT_CENTER, 11.5);
        // Набранный номер прокручивает список к строке.
        let shown = Rows { reveal: rows.reveal || typed.is_some(), main: typed.or(rows.main), ..*rows };
        let picked = self.c.list(name, rect, &shown, menu);
        let mut action = None;
        if buttons {
            for (n, (sign, what, hint)) in [
                (t!("Н"), ListAction::Top, t!("В начало списка")),
                ("↑", ListAction::Up, t!("Выше")),
                ("↓", ListAction::Down, t!("Ниже")),
                (t!("К"), ListAction::Bottom, t!("В конец списка")),
                ("+", ListAction::Add, t!("Добавить")),
                ("×", ListAction::Remove, t!("Удалить")),
            ]
            .into_iter()
            .enumerate()
            {
                let place = Rect::from_min_size(pos2(rect.left() + 2.0 + 26.0 * n as f32, rect.bottom()), vec2(25.0, 20.0));
                let enabled = what == ListAction::Add || rows.main.is_some();
                let response = self.c.button(place, sign, false, enabled);
                response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, format!("{name}: {hint}")));
                if response.on_hover_text(hint).clicked() {
                    action = Some(what);
                }
            }
        }
        self.on = on;
        (typed.map(|i| (i, egui::Modifiers::NONE)).or(picked), action)
    }

    /// Места главного списка: номер, счётчик, сам список.
    fn main_places(&self, buttons: bool) -> (Rect, Rect, Rect) {
        let height = if buttons { 258.0 } else { 276.0 };
        let list = self.c.at(10.0, 30.0, 160.0 + self.dx, height + self.dy);
        (self.c.at(10.0, 8.0, 54.0, 20.0), self.at(70.0, 15.0, 98.0, 12.0), list)
    }
}

/// Морф одним-двумя знаками, как в списках старого редактора.
fn morph_sign(morph: &pmx::Morph) -> &'static str {
    ["G", "V", "B", "UV", "U1", "U2", "U3", "U4", "M", "T", "I"].get(usize::from(morph.offsets.kind_byte())).copied().unwrap_or("")
}

/// Строка главного списка.
fn row_text(p: &Pmx, tab: Tab, i: usize, english: bool) -> String {
    let named = |jp: &str, en: &str| format!("{i} : {}", if english { en } else { jp });
    let bone = |b: i32| item(&p.bones, b).map_or("", |b| b.name.as_str());
    let body = |b: i32| item(&p.rigid_bodies, b).map_or("", |b| b.name.as_str());
    let short = |v: f32| format!("{}", (v * 100.0).round() / 100.0 + 0.0);
    match tab {
        Tab::Vertices => {
            let [x, y, z] = p.vertices[i].position.map(short);
            format!("{i} : ({x}, {y}, {z})")
        }
        Tab::Faces => format!("{i} : ({}, {}, {})", p.faces[i * 3], p.faces[i * 3 + 1], p.faces[i * 3 + 2]),
        Tab::Materials => named(&p.materials[i].name, &p.materials[i].name_en),
        Tab::Bones => named(&p.bones[i].name, &p.bones[i].name_en),
        Tab::Morphs => {
            let m = &p.morphs[i];
            format!("{i} : {} | {}", morph_sign(m), if english { &m.name_en } else { &m.name })
        }
        Tab::Frames => {
            let f = &p.display_frames[i];
            let name = if english { &f.name_en } else { &f.name };
            if f.special { format!("{i} : [{name}]") } else { format!("{i} : {name}") }
        }
        Tab::Bodies => {
            let b = &p.rigid_bodies[i];
            format!("{i} : G{} | {}  - [ {} ]", b.group + 1, if english { &b.name_en } else { &b.name }, bone(b.bone))
        }
        Tab::Joints => {
            let j = &p.joints[i];
            format!("{i} : {} | {} -> {}", if english { &j.name_en } else { &j.name }, body(j.body_a), body(j.body_b))
        }
        Tab::SoftBodies => named(&p.soft_bodies[i].name, &p.soft_bodies[i].name_en),
        _ => String::new(),
    }
}

/// Числа, набранные в одно поле: одно, в том числе с запятой вместо точки, или весь ряд.
fn typed_numbers(text: &str) -> Vec<f32> {
    let parse = |t: &str| t.trim().replace(',', ".").parse::<f32>().ok().filter(|v| v.is_finite());
    if let Some(one) = parse(text) {
        return vec![one];
    }
    let split =
        |by: &dyn Fn(char) -> bool| -> Option<Vec<f32>> { text.split(by).map(str::trim).filter(|t| !t.is_empty()).map(parse).collect() };
    let bracket = |c: char| c.is_whitespace() || matches!(c, '(' | ')' | '<' | '>' | '[' | ']' | '{' | '}');
    let found = if text.contains(';') { split(&|c| c == ';') } else { split(&|c| c == ',' || bracket(c)) };
    found.unwrap_or_default()
}

impl App {
    /// Поле, список и форма прежнего вида.
    pub(super) fn legacy_form(&mut self, ui: &mut Ui) {
        let area = ui.available_rect_before_wrap();
        ui.painter().rect_filled(area, 0.0, ui.visuals().panel_fill);
        let tab = self.form_tabs(ui, Rect::from_min_size(area.min, vec2(area.width(), TABS)));
        if let Some(tab) = tab {
            self.tab = tab;
            self.filter.clear();
            self.form.row = Picked::default();
        }
        let page = Rect::from_min_max(area.min + vec2(2.0, TABS), area.max - vec2(2.0, 2.0));
        let mut inside = ui.new_child(egui::UiBuilder::new().max_rect(page));
        inside.set_clip_rect(page.intersect(ui.clip_rect()));
        ui.advance_cursor_after_rect(area);
        // Этих вкладок в старом редакторе не было: у них обычный вид.
        if self.model.is_none() || (matches!(self.tab, Tab::Textures | Tab::Check) && !self.form.editing) {
            let ui = &mut inside.new_child(egui::UiBuilder::new().max_rect(page.shrink(8.0)));
            if self.tab == Tab::Textures && self.model.is_some() {
                let half = (page.width() * 0.45).round();
                egui::Panel::left("список текстур").exact_size(half).resizable(false).show(ui, |ui| self.side_panel(ui));
                ui.add_space(4.0);
                self.properties_body(ui);
            } else {
                self.side_panel(ui);
            }
            return;
        }
        self.form_page(&mut inside, page);
    }

    /// Поле формы сейчас правят.
    pub(super) fn form_editing(&self) -> bool {
        self.legacy() && self.form.editing
    }

    /// Набранное в поле ещё не попало в модель.
    pub(super) fn form_typed(&self) -> bool {
        self.legacy() && self.form.typed
    }

    /// Закончить правку поля и только потом выполнить команду: Ctrl+S сохраняет и то, что дописывали.
    pub(super) fn finish_field_then(&mut self, title: &'static str, ctx: &egui::Context) {
        if let Some(id) = ctx.memory(|m| m.focused()) {
            ctx.memory_mut(|m| m.surrender_focus(id));
        }
        self.form.after = Some(title);
    }

    /// Ярлычки вкладок. Не поместившиеся собраны под «»».
    fn form_tabs(&mut self, ui: &mut Ui, strip: Rect) -> Option<Tab> {
        let line = Stroke::new(1.0, Color32::from_gray(218));
        ui.painter().hline(strip.x_range(), strip.bottom() - 0.5, line);
        let shown: Vec<_> = super::legacy::TABS
            .iter()
            .filter(|(tab, _)| *tab != Tab::SoftBodies || self.settings.has(crate::settings::Module::Physics))
            .map(|(tab, title)| (*tab, crate::i18n::tr(title)))
            .collect();
        let (mut x, mut chosen, mut hidden) = (strip.left() + 2.0, None, Vec::new());
        for (tab, title) in &shown {
            let text = ui.painter().layout_no_wrap((*title).to_owned(), font(11.5), Color32::BLACK);
            let width = (text.size().x + 13.0).round();
            if !hidden.is_empty() || x + width > strip.right() - 18.0 && *tab != self.tab {
                hidden.push((*tab, *title));
                continue;
            }
            let on = self.tab == *tab;
            let top = strip.top() + if on { 1.0 } else { 3.0 };
            let rect = Rect::from_min_max(pos2(x, top), pos2(x + width, strip.bottom() - if on { 0.0 } else { 1.0 }));
            let response = ui.interact(rect, ui.scope_id().with(("вкладка", title)), egui::Sense::click());
            response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, on, *title));
            let fill = match (on, response.hovered()) {
                (true, _) => Color32::from_gray(252),
                (_, true) => Color32::from_rgb(224, 238, 249),
                _ => Color32::from_gray(240),
            };
            ui.painter().rect(rect, 0.0, fill, line, StrokeKind::Inside);
            ui.painter().galley(rect.center() - text.size() * 0.5, text, Color32::BLACK);
            if response.clicked() && !on {
                chosen = Some(*tab);
            }
            x += width;
        }
        if !hidden.is_empty() {
            let rect = Rect::from_min_max(pos2(strip.right() - 18.0, strip.top() + 3.0), strip.max);
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
            child.spacing_mut().button_padding = vec2(3.0, 0.0);
            let more = child.menu_button("»", |ui| {
                for (tab, title) in hidden {
                    if ui.selectable_label(self.tab == tab, title).clicked() {
                        chosen = Some(tab);
                        ui.close();
                    }
                }
            });
            more.response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, t!("Остальные вкладки")));
        }
        chosen
    }

    /// Выбранный объект вкладки.
    fn form_target(&mut self) -> Option<usize> {
        let model = self.model.as_ref()?;
        let p = model.doc.pmx();
        let chosen = |v: usize| model.vertex_selection.get(v).copied().unwrap_or(false);
        match self.tab {
            Tab::Vertices => {
                self.form.vertex = self.form.vertex.filter(|v| chosen(*v)).or_else(|| model.vertex_selection.iter().position(|v| *v));
                self.form.vertex
            }
            Tab::Faces => {
                let whole = |f: usize| p.faces.get(f * 3..f * 3 + 3).is_some_and(|f| f.iter().all(|v| chosen(*v as usize)));
                self.form.face = self.form.face.filter(|f| whole(*f)).or_else(|| (0..p.faces.len() / 3).find(|f| whole(*f)));
                self.form.face
            }
            Tab::Info => Some(0),
            tab => tab.list().and_then(|list| model.selection.get(list).primary()),
        }
    }

    fn form_page(&mut self, ui: &mut Ui, page: Rect) {
        let target = (self.tab, self.form_target());
        // Поле ещё правят, а выбрано уже другое: набранное достаётся прежнему объекту.
        let late = self.form.editing && self.form.shown.is_some_and(|s| s != target);
        let (tab, index) = self.form.shown.filter(|_| late).unwrap_or(target);
        if late {
            if let Some(id) = ui.memory(|m| m.focused()) {
                ui.memory_mut(|m| m.surrender_focus(id));
            }
            ui.ctx().request_repaint();
        }
        if self.form.shown.is_some_and(|s| s != target) {
            self.form.row = Picked::default();
            if self.form.shown.is_some_and(|s| s.0 != target.0) {
                self.form.focus = Focus::None;
            }
        }
        let extra = page.height() - PAGE.y - 6.0;
        let room = extra >= EXTRA;
        let (dx, dy) = ((page.width() - PAGE.x).max(0.0), (page.height() - PAGE.y).max(0.0));
        let mut wishes = Vec::new();
        let reveal = std::mem::take(&mut self.reveal);
        let all = std::mem::take(&mut self.select_all);
        let mut classic = Classic::new(ui, page.min, Color32::BLACK, label_font, ());
        classic.boxed = true;
        let mut form = Form { c: classic, dx, dy, low: if room { 0.0 } else { dy }, on: index.is_some(), jump: None };
        let state = &mut self.form;
        state.details = room && self.settings.details;
        let Some(model) = &mut self.model else { return };
        let list = tab.list();
        let others = list.map(|l| model.selection.get(l).others()).unwrap_or_default();
        let before = match (list, index) {
            (Some(list), Some(index)) if !others.is_empty() => spread::before(model.doc.pmx(), list, index),
            _ => None,
        };
        let revision = model.doc.revision();
        // Поля рисуются раньше списка: щелчок по строке не отнимает у них набранное.
        match tab {
            Tab::Info => model::info(&mut form, model, state),
            Tab::Vertices => model::vertices(&mut form, model, state, index),
            Tab::Faces => model::faces(&mut form, model, state, index, &mut wishes),
            Tab::Materials => model::material(&mut form, model, &mut self.thumbs, state, index),
            Tab::Bones => skeleton::bone(&mut form, model, state, index, &mut wishes),
            Tab::Morphs => skeleton::morph(&mut form, model, state, index, &mut wishes),
            Tab::Frames => skeleton::frame(&mut form, model, state, index),
            Tab::Bodies => physics::body(&mut form, model, state, index),
            Tab::Joints => physics::joint(&mut form, model, state, index),
            Tab::SoftBodies => physics::soft_body(&mut form, model, state, index, &mut wishes),
            Tab::Textures | Tab::Check => {}
        }
        if let (Some(before), Some(index)) = (before, index)
            && model.doc.revision() != revision
        {
            model.doc.amend("Изменить выбранные", before.sections(), |p| spread::spread(p, &before, index, &others));
        }
        (self.form.editing, self.form.typed) = (form.c.editing, form.c.typed);
        self.form.asked = None;
        wishes.extend(form.jump.take().map(|(tab, index)| Wish::Jump(tab, index)));
        self.form.shown = Some(if late { target } else { (tab, index) });
        if !late {
            self.form_list(&mut form, tab, index, reveal, all, &mut wishes);
        }
        self.form_extra(ui, page, room, tab, &mut wishes);
        let ctx = ui.ctx().clone();
        if let Some(title) = self.form.after.take() {
            self.run_command(title, &ctx);
        }
        self.grant(wishes, &ctx);
    }

    /// Главный список вкладки.
    fn form_list(&mut self, form: &mut Form<'_>, tab: Tab, index: Option<usize>, reveal: bool, all: bool, wishes: &mut Vec<Wish>) {
        if tab == Tab::Info {
            return;
        }
        let Some(model) = &mut self.model else { return };
        let p = model.doc.pmx();
        let list = tab.list();
        let count = match tab {
            Tab::Vertices => p.vertices.len(),
            Tab::Faces => p.faces.len() / 3,
            _ => list.map_or(0, |l| l.len(p)),
        };
        let chosen = |i: usize| match tab {
            Tab::Vertices => model.vertex_selection.get(i).copied().unwrap_or(false),
            Tab::Faces => p.faces[i * 3..i * 3 + 3].iter().all(|v| model.vertex_selection.get(*v as usize).copied().unwrap_or(false)),
            _ => list.is_some_and(|l| model.selection.get(l).contains(i)),
        };
        let english = self.form.english;
        let text = |i: usize| row_text(p, tab, i, english);
        let places = match tab {
            Tab::Frames => {
                let (jump, count, list) = form.main_places(true);
                let list = Rect::from_min_max(list.min + vec2(0.0, 24.0), list.max);
                (jump.translate(vec2(0.0, 24.0)), count.translate(vec2(0.0, 22.0)), list)
            }
            _ => form.main_places(list.is_some()),
        };
        let clip = model.material_clip.is_some();
        let mut asked = Vec::new();
        let mut menu = |ui: &mut Ui| {
            let items = list.map_or_else(|| super::menus::classic_mesh(tab == Tab::Vertices), super::menus::classic);
            super::menus::draw(ui, &items, clip, &mut asked);
        };
        // Кость, стоящая раньше своего родителя, в списке красная.
        let mut late = vec![false; if tab == Tab::Bones { count } else { 0 }];
        if tab == Tab::Bones && self.settings.habits.mark_order {
            pmx_doc::ops::classic::bones_before_parent(p).into_iter().for_each(|b| late[b] = true);
        }
        let marked = |i: usize| late.get(i).copied().unwrap_or(false);
        let rows = Rows { count, text: &text, chosen: &chosen, main: index, reveal, marked: Some(&marked), checks: None };
        let title = super::legacy::TABS.iter().find(|(t, _)| *t == tab).map_or("", |(_, title)| crate::i18n::tr(title));
        let (picked, action) = form.list(title, places, &rows, list.is_some(), Some(&mut menu));
        if let (Some(list), Some(action)) = (list, action) {
            wishes.push(Wish::List(list, action));
        }
        if picked.is_some() {
            self.form.focus = Focus::Main;
        }
        wishes.append(&mut asked);
        match (picked, list) {
            (Some((i, modifiers)), Some(list)) => {
                self.view_focus = false;
                pick(model.selection.of(list), i, count, modifiers);
            }
            (Some((i, modifiers)), None) => {
                self.view_focus = false;
                let last = if tab == Tab::Vertices { &mut self.form.vertex } else { &mut self.form.face };
                let range = match *last {
                    Some(from) if modifiers.shift => from.min(i)..=from.max(i),
                    _ => i..=i,
                };
                let mode = match (modifiers.command, chosen(i)) {
                    (true, true) => SelectMode::Remove,
                    (true, false) => SelectMode::Add,
                    _ => SelectMode::Replace,
                };
                let vertices: Vec<usize> = match tab {
                    Tab::Vertices => range.collect(),
                    _ => p.faces[range.start() * 3..range.end() * 3 + 3].iter().map(|v| *v as usize).collect(),
                };
                if !modifiers.shift {
                    *last = Some(i);
                }
                model.remember_selection();
                model.select_vertices(vertices, mode);
            }
            (None, Some(list)) if all => {
                let primary = model.selection.get(list).primary();
                model.selection.of(list).set_many(0..count, primary);
            }
            _ => {}
        }
    }

    /// Под полями: то, чего в форме старого редактора нет, — если есть место.
    fn form_extra(&mut self, ui: &mut Ui, page: Rect, room: bool, tab: Tab, wishes: &mut Vec<Wish>) {
        let posing = self.is_posing() && tab == Tab::Bones;
        if !room {
            // Окно низкое, как у старого редактора: подробности — отдельным окошком.
            let ctx = ui.ctx().clone();
            let mut open = true;
            if posing {
                egui::Window::new(t!("Поза")).default_size([340.0, 380.0]).show(&ctx, |ui| self.pose_form(ui));
            } else if self.settings.details && !matches!(tab, Tab::Info | Tab::Textures | Tab::Check) {
                let title = if tab.list().is_some() { t!("Подробные свойства") } else { t!("Инструменты") };
                let window = egui::Window::new(title).default_size([360.0, 420.0]).open(&mut open);
                window.show(&ctx, |ui| self.extra_body(ui, tab, false));
            }
            if !open {
                wishes.push(Wish::Details(false));
            }
            return;
        }
        let dx = (page.width() - PAGE.x).max(0.0);
        let left = match tab {
            Tab::Info => 20.0,
            // Второй список рамок тянется донизу, пока подробности не раскрыты.
            Tab::Frames if !self.settings.details => 380.0 + dx,
            _ => 180.0 + dx,
        };
        let rect = Rect::from_min_max(page.min + vec2(left, PAGE.y + 4.0), page.max - vec2(8.0, 6.0));
        let bar = Rect::from_min_size(rect.min, vec2(rect.width(), BAR));
        // У вершин и граней здесь инструменты, повторять в них нечего; остальное раскрывают по желанию.
        let tools = matches!(tab, Tab::Info | Tab::Vertices | Tab::Faces) || posing;
        let open = tools || self.settings.details;
        let title = match tab {
            _ if posing => t!("Поза"),
            Tab::Info => t!("Состав модели"),
            Tab::Vertices | Tab::Faces => t!("Инструменты"),
            _ => t!("Подробные свойства"),
        };
        let response = ui.interact(bar, ui.scope_id().with("подробно"), if tools { egui::Sense::hover() } else { egui::Sense::click() });
        response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, !tools, open, title));
        let fill = if response.hovered() && !tools { Color32::from_rgb(224, 238, 249) } else { Color32::from_gray(232) };
        ui.painter().rect_filled(bar, 0.0, fill);
        let sign = if tools { String::new() } else { format!("{}  ", if open { "▾" } else { "▸" }) };
        ui.painter().text(bar.left_center() + vec2(6.0, 0.0), Align2::LEFT_CENTER, format!("{sign}{title}"), font(11.5), Color32::BLACK);
        if response.clicked() {
            wishes.push(Wish::Details(!open));
        }
        if !open {
            return;
        }
        let body = Rect::from_min_max(pos2(rect.left(), bar.bottom() + 6.0), rect.max);
        let mut child = ui.new_child(egui::UiBuilder::new().id_salt("подробно внутри").max_rect(body));
        child.set_clip_rect(body.expand(2.0).intersect(ui.clip_rect()));
        self.extra_body(&mut child, tab, posing);
    }

    fn extra_body(&mut self, ui: &mut Ui, tab: Tab, posing: bool) {
        let mut message = None;
        match (tab, &mut self.model) {
            _ if posing => self.pose_form(ui),
            (Tab::Info, Some(model)) => {
                egui::ScrollArea::vertical().show(ui, |ui| panels::summary(ui, model));
            }
            (Tab::Vertices, Some(model)) => message = vertices::panel(ui, model, &mut self.vertex_tools),
            (Tab::Faces, Some(model)) => message = faces::panel(ui, model),
            _ => self.properties_body(ui),
        }
        if let Some(message) = message {
            self.say(message);
        }
    }

    /// Главное окно рядом с отдельным 3D-видом — размером со старый редактор, а без него — прежнее.
    pub(super) fn fit_window(&mut self, ctx: &egui::Context) {
        let apart = self.legacy() && self.settings.view_window;
        if std::mem::replace(&mut self.form.apart, apart) == apart {
            return;
        }
        let send = |command| ctx.send_viewport_cmd(command);
        if apart {
            self.form.full = ctx.input(|i| i.viewport().inner_rect).map(|r| r.size());
            send(egui::ViewportCommand::Maximized(false));
            send(egui::ViewportCommand::MinInnerSize(vec2(SMALL.x, SMALL.y - 20.0)));
            send(egui::ViewportCommand::InnerSize(SMALL));
        } else {
            send(egui::ViewportCommand::InnerSize(self.form.full.take().unwrap_or(vec2(1360.0, 860.0))));
            send(egui::ViewportCommand::MinInnerSize(vec2(720.0, 480.0)));
        }
    }
}
