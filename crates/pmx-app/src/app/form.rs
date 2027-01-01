//! Главное окно прежнего вида: вкладки, список и поля стоят там же, где в PMX Editor.
//!
//! Размеры — точки его окна: страница вкладки 636×312. Если места больше, список
//! растягивается, а поля держатся правого края, как и там.

mod anchors;
mod archive;
mod check;
mod effect;
pub(super) mod entry;
mod frames;
mod guide;
pub(super) mod kinds;
mod launcher;
mod little;
mod look;
mod mask;
mod mirror;
mod model;
pub(super) mod morph;
mod object;
mod order;
mod physics;
pub(super) mod player;
pub(super) mod port;
mod primitives;
pub(super) mod readme;
mod record;
mod send;
mod shape;
mod skeleton;
mod slide;
mod soft;
pub(super) mod stage;
pub(super) mod texture;
mod tool;
pub(in crate::app) use tool::status;
mod weigh;

pub(super) use anchors::Place;
use eframe::egui::{Align2, Color32, FontFamily, FontId, Rect, Stroke, StrokeKind, Ui, pos2, vec2};
use mmd_format::pmx::IkLimit;
use sabi_ui::classic::{Classic, Drag, Right, Rows, fit};

use super::classic::CLIPBOARD_WAIT;
use super::menus::{Facts, RowAct};
use super::*;
use crate::LEGACY_WINDOW;
use crate::panels::ListAction;
use crate::selection::Picked;
use crate::vertices::SelectMode;

/// Размер страницы вкладки в старом редакторе.
const PAGE: egui::Vec2 = vec2(636.0, 312.0);
/// Поле главного окна старого редактора.
const SMALL: egui::Vec2 = egui::Vec2::new(LEGACY_WINDOW[0], LEGACY_WINDOW[1]);
/// Ширина колонки с формой: как окно старого редактора.
pub(super) const WIDTH: f32 = 652.0;
pub(super) const MIN_WIDTH: f32 = PAGE.x + 8.0;
const TABS: f32 = 22.0;
/// Вкладка «Контроллеры»: ширина обеих половин, левой из них и границы между ними.
const HALVES: f32 = 386.0;
const LEFT_HALF: f32 = 186.0;
const DIVIDER: f32 = 4.0;
/// Уже этого половина не бывает.
const LEAST_HALF: f32 = 25.0;
/// Подписи у закрытых полей.
const GRAYED: Color32 = Color32::from_gray(130);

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
    /// Показаны английские имена: на открытой вкладке и на каждой из них.
    english: bool,
    names: std::collections::HashMap<Tab, bool>,
    pub check: check::Check,
    /// Чьи поля нарисованы и правят ли одно из них.
    shown: Option<(Tab, Option<usize>)>,
    editing: bool,
    typed: bool,
    /// Команда, которая ждёт, пока набранное попадёт в модель.
    after: Option<&'static str>,
    /// Строки списков вершин и граней. Они свои: 3D-вид меняет их, только если его об этом просили.
    pub vertices: Picked,
    pub faces: Picked,
    /// Каким был выбор в 3D-виде, когда список сверялся с ним в прошлый раз.
    mesh_seen: Vec<bool>,
    /// Строки списков костей, тел и привязок и то, с чем они сверены.
    own: [Picked; 3],
    /// Строки, которые пришли по «Отобразить выделение»: вершины, грани, кости, тела, привязки.
    brought: [Picked; 5],
    seen: [Picked; 3],
    /// Окно «Типы костей»: выбранная строка.
    pub bone_type: Option<usize>,
    /// Его только что открыли.
    bone_type_asked: bool,
    /// Модель, какой её оставила форма: изменилась иначе — набранное в поле уже не то.
    revision: u64,
    /// Строки, которым достаётся введённое в поля: все выбранные, когда поля были нарисованы.
    chosen: Vec<usize>,
    /// Поле, в котором стоял курсор.
    field: Option<egui::Id>,
    /// Главное окно выше обычного: открыта справка о привязках или настройки мягкого тела.
    pub soft: soft::Soft,
    /// Строка второго списка: звено IK, смещение морфа, запись рамки, привязка мягкого тела.
    pub row: Picked,
    /// Смещения этого морфа уже показаны: первая строка выбирается сама, только когда их список читается заново.
    offsets_seen: bool,
    /// Последняя выбранная строка смещений: когда выбора не стало, её числа остаются в полях.
    offset: Option<pmx::MorphOffsets>,
    /// Какую долю вкладки «Контроллеры» занимает левая половина и куда ведут границу.
    split: Option<f32>,
    split_to: Option<f32>,
    /// Пределы звеньев IK, у которых они выключены. Ключ — имена кости IK и кости звена.
    limits: std::collections::HashMap<(String, String), IkLimit>,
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
    /// Поля этих точек открыты. Открывает их и сама галочка, а закрывает смена вида привязки `deform`.
    sdef_open: bool,
    deform: Option<pmx_doc::places::Deform>,
    /// Вместе с гранями нормали не переворачиваются.
    keep_normals: bool,
    /// Окружение меняется вместе с основным цветом.
    sync_ambient: bool,
    /// Материал, показанный последним: без выбора его поля остаются на экране.
    material: Option<model::Shown>,
    /// Что выбирали в списке «Обычный toon». За материалом он не следует.
    toon: Option<usize>,
    /// Что добавляют в рамку.
    add_morph: Option<usize>,
    add_bone: Option<usize>,
    /// Маски вида и панели: отмечены ли и что в них выбрано.
    masks: [bool; 2],
    masked: [Option<usize>; 2],
    with_hidden: bool,
    with_disabled: bool,
    /// Вид, в который переводят морф. Каждому выбранному морфу его выбирают заново.
    kind: Option<u8>,
    /// Числа, вставленные у подписей «Смещ.:» и «Лимит:» нескольким костям: они видны только в полях.
    pasted: [Option<[f32; 3]>; 2],
    /// Вид последней показанной привязки: подписи её полей остаются и тогда, когда выбора уже нет.
    joint_kind: Option<pmx::JointKind>,
    /// Кость и направление оси на странице привязок.
    joint_bone: Option<usize>,
    joint_axis: Option<usize>,
    /// Поля анкера: строка списка тел, где первая — «-», и номер вершины, как он набран.
    anchor_body: Option<usize>,
    anchor_vertex: String,
    anchor_near: bool,
    /// Главное окно ужато до формы; `full` — каким оно было.
    apart: bool,
    full: Option<egui::Vec2>,
    /// Окна маскировки и отображения.
    pub look: look::Look,
    mask: mask::Mask,
    weigher: weigh::Weigher,
    pub guide: guide::Guide,
    slides: slide::Slides,
    viewers: texture::Viewers,
    launcher: launcher::Launcher,
    /// Окна расширенной правки и фигур.
    shape: shape::Shape,
    primitives: primitives::Primitives,
    /// Окна веса, помощника и морфов.
    pub shaping: morph::Shaping,
    little: little::Little,
    pub frames: frames::Frames,
    pub mirror: mirror::Mirror,
    pub readme: readme::Readme,
    pub send: send::Send,
    pub object: object::Object,
    /// Обход полей клавишей Tab.
    pub order: order::Order,
}

impl FormState {
    /// Второй список показывает уже другой объект.
    fn forget_row(&mut self) {
        (self.row, self.offsets_seen, self.offset) = (Picked::default(), false, None);
    }

    /// Показать на всех вкладках имена одного языка.
    pub fn name_all(&mut self, english: bool) {
        self.names = super::legacy::TABS.iter().map(|(tab, _)| (*tab, english)).collect();
    }
}

/// О чём форма просит программу.
#[derive(Clone)]
pub(super) enum Wish {
    List(List, ListAction),
    Command(&'static str),
    /// Номера выбранных строк — в буфер обмена.
    Numbers(List),
    NewBone(super::classic::NewBone),
    AskBoneType,
    /// Писать ли грани вместе с материалами.
    FacesInCsv,
    NewMorph(u8),
    /// Добавить на место выбранного (`false`) или в конец списка.
    AddAt(List, bool),
    NameByLinks(List),
    SaveRows,
    LoadRows,
    /// Перейти к объекту, по имени которого щёлкнули дважды.
    Jump(Tab, usize),
    MergeMaterials,
    DuplicateMaterials(pmx_doc::ops::material::Copy),
    /// Запомнить свойства главного из выбранных материалов и нанести их на все выбранные.
    TakeMaterial(Vec<pmx_doc::ops::material::Part>),
    PutMaterial,
    Mask(super::menus::Mask),
    Say(String),
    /// Открыть редактор выбранного морфа.
    EditMorph,
    /// Собрать новый морф вершин или UV правкой модели.
    DraftMorph,
    /// Сделать со всеми выбранными костями то, что делают маленькие кнопки у полей.
    BonesEach(kinds::Each),
    /// Добавить в рамку всё, что подходит.
    FillFrame(Vec<mmd_format::pmx::FrameItem>),
    /// Показать на экране мягкое тело, анкер или только один материал.
    Soft(soft::Ask),
    /// Сделать главное окно выше обычного на столько точек.
    Stretch(f32),
    /// То же, а окну, которое уже не ниже, вернуть обычную высоту.
    Unfold(f32),
    ShowVersion,
}

fn font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("classic".into()))
}

fn label_font(_: &str, size: f32) -> FontId {
    font(size)
}

/// Число так, как его пишет старый редактор: семь значащих цифр без лишних нулей.
fn number(value: f32) -> String {
    if value == 0.0 || !value.is_finite() {
        return String::from("0");
    }
    let full = format!("{value:.6e}");
    let Some((digits, power)) = full.split_once('e') else { return full };
    let power: i32 = power.parse().unwrap_or(0);
    if (-4..7).contains(&power) {
        return trimmed(format!("{value:.*}", (6 - power).max(0) as usize), 0);
    }
    format!("{}E{}{:02}", trimmed(digits.to_owned(), 0), if power < 0 { '-' } else { '+' }, power.abs())
}

/// Углы и пределы старый редактор округлял: от `least` до `most` знаков после точки.
fn rounded(value: f32, least: usize, most: usize) -> String {
    let text = trimmed(format!("{:.most$}", value + 0.0), least);
    if text.trim_start_matches('-').chars().all(|c| matches!(c, '0' | '.')) { text.trim_start_matches('-').to_owned() } else { text }
}

/// Убрать нули в конце дробной части, оставив не меньше `least` знаков.
fn trimmed(mut text: String, least: usize) -> String {
    let Some(point) = text.find('.') else { return text };
    while text.ends_with('0') && text.len() > point + 1 + least {
        text.pop();
    }
    if text.ends_with('.') {
        text.pop();
    }
    text
}

/// Записать имя, набранное на выбранном языке.
fn rename(jp: &mut String, en: &mut String, english: bool, name: &str) {
    name.clone_into(if english { en } else { jp });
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
        // Список Windows отсчитывает от щёлкнутой строки, даже если выбор с неё сняли.
        picked.hold(index);
    } else {
        picked.set(Some(index));
    }
}

/// То же, когда мышь вели от строки `from`: выбирается всё, через что прошли. С Ctrl остальные остаются, а
/// пройденные становятся такими, какой стала первая.
fn pick_from(picked: &mut Picked, from: Option<usize>, index: usize, count: usize, modifiers: egui::Modifiers) {
    let Some(from) = from else { return pick(picked, index, count, modifiers) };
    if !modifiers.command {
        picked.set(Some(from));
        return pick(picked, index, count, egui::Modifiers::SHIFT);
    }
    let on = !picked.contains(from);
    let passed = from.min(index)..=from.max(index);
    for row in passed.filter(|row| *row != from).chain([from]) {
        if picked.contains(row) != on {
            picked.toggle(row);
        }
    }
    picked.hold(from);
}

/// Что набрали в ряду чисел. Нетронутые остаются как были, без потери точности.
#[derive(Clone, Copy, Default)]
struct Typed([Option<f32>; 4]);

impl Typed {
    fn put(&self, values: &mut [f32]) {
        values.iter_mut().zip(self.0).for_each(|(old, new)| *old = new.unwrap_or(*old));
    }
}

/// Набранное, но ещё не принятое: текст и значение, поверх которого его набрали.
struct Waiting {
    of: String,
    text: String,
}

type Draft = Option<Waiting>;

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
    /// Ничего не выбрано: поля выглядят как обычно, но ничего не меняют.
    idle: bool,
    /// Поля пустые: у выбранного таких данных нет.
    blank: bool,
    /// Подпись, у которой меню следующего ряда чисел.
    tag: Option<egui::Response>,
    /// Фон следующих полей с текстом вместо белого.
    sheet: Option<Color32>,
    /// Из поля ряда чисел вышли клавишей Enter.
    entered: bool,
    /// Ряд чисел вставили из меню его подписи.
    from_menu: bool,
    /// Правку уже сделали у каждого из выбранных по-своему: переносить её с первого нельзя.
    settled: bool,
    /// Поле морфа или рамки, которое правит все выбранные; остальное на их страницах меняет только первый.
    shared: bool,
}

/// Поле с числом в ряду: название, место, значение и можно ли его править.
struct Cell {
    name: String,
    at: (f32, f32, f32),
    value: f32,
    on: bool,
}

fn row_cells(name: &str, xs: &[f32], y: f32, w: f32, values: &[f32]) -> Vec<Cell> {
    let cell = |(n, (x, value)): (usize, (&f32, &f32))| Cell {
        name: format!("{name} {}", ["X", "Y", "Z", "W"][n]),
        at: (*x, y, w),
        value: *value,
        on: true,
    };
    xs.iter().zip(values).enumerate().map(cell).collect()
}

fn copied_vector() -> egui::Id {
    egui::Id::unique("скопированный ряд чисел")
}

/// Подпись ряда, который ждёт вставки из буфера.
fn closed_row() -> egui::Id {
    egui::Id::unique("закрытый ряд ждёт вставки")
}

/// Какая подпись ждёт текста из буфера. Долго его не ждут.
fn awaiting(ctx: &egui::Context) -> Option<egui::Id> {
    let (tag, at) = ctx.data(|d| d.get_temp::<(egui::Id, Instant)>(closed_row()))?;
    (at.elapsed() < CLIPBOARD_WAIT).then_some(tag)
}

/// Вставленный текст предназначен ряду чисел, а не списку.
pub(super) fn takes_row(ctx: &egui::Context) -> bool {
    awaiting(ctx).is_some()
}

/// Запомнить ряд чисел для «Вставить вектор» и положить его в буфер обмена.
pub(super) fn copy_vector(ctx: &egui::Context, values: Vec<f32>) {
    ctx.copy_text(values.iter().map(|v| number(*v)).collect::<Vec<_>>().join(","));
    keep_row(ctx, values);
}

/// Запомнить ряд чисел: он один на поля и на 3D-окно.
pub(super) fn keep_row(ctx: &egui::Context, values: Vec<f32>) {
    ctx.data_mut(|d| d.insert_temp(copied_vector(), values));
}

/// Ряд, скопированный последним; пока ничего не копировали, он пуст.
pub(super) fn kept_row(ctx: &egui::Context) -> Vec<f32> {
    ctx.data(|d| d.get_temp(copied_vector())).unwrap_or_default()
}

/// Вставленное из меню подписи тоже становится скопированным рядом.
fn keep_pasted(ctx: &egui::Context, numbers: &[f32]) {
    if !numbers.is_empty() {
        keep_row(ctx, numbers.to_vec());
    }
}

/// Текст, вставленный в этом кадре.
fn pasted_text(ui: &egui::Ui) -> Option<String> {
    ui.input(|i| i.events.iter().find_map(|e| if let egui::Event::Paste(text) = e { Some(text.clone()) } else { None }))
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
        let color = if self.live() { self.c.ink } else { GRAYED };
        self.c.ui.painter().text(align.pos_in_rect(&rect), align, text, font, color);
    }

    /// Жирная буква над столбцом чисел.
    fn bold(&self, x: f32, y: f32, letter: &str) {
        self.label(x, y, 145.0, letter);
        self.label(x + 0.6, y, 145.0, letter);
    }

    /// Имя из модели рядом с её номером: длинное обрезается.
    fn name(&self, x: f32, y: f32, w: f32, text: &str) {
        self.name_in(x, y, w, text, if self.live() { Color32::BLACK } else { GRAYED });
    }

    fn name_in(&self, x: f32, y: f32, w: f32, text: &str, ink: Color32) {
        let rect = self.at(x, y, w, 13.0);
        let painter = self.c.ui.painter().with_clip_rect(rect.intersect(self.c.ui.clip_rect()));
        painter.text(rect.left_center(), Align2::LEFT_CENTER, text, font(11.5), ink);
    }

    /// Подпись ряда чисел: правая кнопка на ней копирует и вставляет весь ряд.
    fn vector(&mut self, x: f32, y: f32, w: f32, text: &str) {
        self.label(x, y, w, text);
        let rect = self.at(x, y, w, 13.0);
        let id = self.c.ui.scope_id().with(("подпись", x as i32, y as i32));
        let live = self.live();
        let response = self.c.ui.interact(rect, id, if live { egui::Sense::CLICK } else { egui::Sense::hover() });
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, live, text));
        // У закрытой подписи меню нет.
        self.tag = live.then_some(response);
    }

    /// Подпись, двойной щелчок по которой ведёт к объекту.
    fn guide(&mut self, (x, y, w): (f32, f32, f32), text: &str, tab: Tab, index: i32) {
        self.label(x, y, w, text);
        let Ok(index) = usize::try_from(index) else { return };
        let rect = self.at(x, y, w, 13.0);
        let response = self.c.ui.interact(rect, self.c.ui.scope_id().with(("подпись", x as i32, y as i32)), egui::Sense::CLICK);
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Link, true, t!("Перейти: {}", text)));
        if response.double_clicked() {
            self.jump = Some((tab, index));
        }
    }

    /// Поля внутри отдают набранное, только когда из них вышли.
    fn slow<R>(&mut self, draw: impl FnOnce(&mut Self) -> R) -> R {
        let before = std::mem::replace(&mut self.c.live, false);
        let result = draw(self);
        self.c.live = before;
        result
    }

    /// Введённое внутри достаётся нескольким объектам, если `many`: тогда отдаётся и то, что с показанным совпало.
    fn several<R>(&mut self, many: bool, draw: impl FnOnce(&mut Self) -> R) -> R {
        let before = std::mem::replace(&mut self.c.again, many);
        let result = draw(self);
        self.c.again = before;
        result
    }

    /// Нарисовать часть формы, которая доступна, только если `on`.
    fn part<R>(&mut self, on: bool, draw: impl FnOnce(&mut Self) -> R) -> R {
        let before = (self.on, self.idle);
        self.on &= on;
        self.idle &= on;
        let result = draw(self);
        (self.on, self.idle) = before;
        result
    }

    /// Можно ли трогать поле. То, что введено, пока ничего не выбрано, пропадает.
    fn live(&self) -> bool {
        self.on || self.idle
    }

    fn shown(&self, text: String) -> String {
        if self.blank { String::new() } else { text }
    }

    /// Имя связанного объекта: двойной щелчок ведёт к нему.
    fn link(&mut self, at: (f32, f32, f32), text: &str, tab: Tab, index: i32) {
        self.link_in(at, text, tab, index, false);
    }

    /// То же; `wrong` — ссылка нарушает порядок, и имя красное. У закрытого поля имя серое и никуда не ведёт.
    fn link_in(&mut self, (x, y, w): (f32, f32, f32), text: &str, tab: Tab, index: i32, wrong: bool) {
        let rect = self.at(x, y, w, 13.0);
        let id = self.c.ui.scope_id().with(("переход", x as i32, y as i32));
        if !self.live() {
            self.name(x, y, w, text);
            let response = self.c.ui.interact(rect, id, egui::Sense::hover());
            return response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, false, text));
        }
        self.name_in(x, y, w, text, if wrong { Color32::RED } else { Color32::BLACK });
        let Ok(index) = usize::try_from(index) else { return };
        let response = self.c.ui.interact(rect, id, egui::Sense::CLICK);
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Link, true, t!("Перейти: {}", text)));
        if response.double_clicked() {
            self.jump = Some((tab, index));
        }
    }

    fn group(&mut self, x: f32, y: f32, w: f32, h: f32, title: &str) {
        let rect = self.at(x, y, w, h);
        // У недоступной рамки Windows рисует название серым.
        let ink = if self.live() { self.c.ink } else { GRAYED };
        let before = std::mem::replace(&mut self.c.ink, ink);
        self.c.group(rect, title);
        self.c.ink = before;
    }

    fn num(&mut self, name: &str, x: f32, y: f32, w: f32, value: f32) -> Option<f32> {
        self.num_as(name, x, y, w, number(value))
    }

    /// Поле с числом, которое уже записано как надо.
    fn num_as(&mut self, name: &str, x: f32, y: f32, w: f32, text: String) -> Option<f32> {
        let (rect, text) = (self.at(x, y, w, 20.0), self.shown(text));
        let typed = self.c.field_aligned(name, rect, &text, self.live(), Align2::RIGHT_CENTER)?;
        typed.trim().replace(',', ".").parse().ok().filter(|v: &f32| self.on && v.is_finite())
    }

    /// Поле, которое отдаёт набранное только по Enter. Ушли без него — набранное остаётся
    /// в поле, но не действует, пока не сменится само значение `own`.
    fn waiting(&mut self, name: &str, (x, y, w): (f32, f32, f32), own: &str, draft: &mut Draft) -> Option<String> {
        let id = sabi_ui::classic::own(self.c.ui.ctx(), ("поле", name));
        if draft.take_if(|d| d.of != own).is_some() {
            self.c.ui.data_mut(|d| d.remove::<String>(id));
        }
        let shown = draft.as_ref().map_or(own, |d| &d.text).to_owned();
        let before = std::mem::replace(&mut self.c.by_enter, true);
        let entered = self.c.field_aligned(name, self.at(x, y, w, 20.0), &shown, self.live(), Align2::RIGHT_CENTER);
        self.c.by_enter = before;
        if entered.is_some() {
            *draft = None;
        } else if let Some(text) = self.c.ui.data(|d| d.get_temp::<String>(id)) {
            *draft = (text != own).then(|| Waiting { of: own.to_owned(), text });
        }
        entered.filter(|_| self.on)
    }

    fn int(&mut self, name: &str, x: f32, y: f32, w: f32, value: i32) -> Option<i32> {
        let rect = self.at(x, y, w, 20.0);
        let text = self.shown(value.to_string());
        self.c.field_aligned(name, rect, &text, self.live(), Align2::RIGHT_CENTER)?.trim().parse().ok().filter(|_| self.on)
    }

    fn line(&mut self, name: &str, x: f32, y: f32, w: f32, value: &str) -> Option<String> {
        let rect = self.at(x, y, w, 20.0);
        self.c.field_aligned(name, rect, value, self.live(), Align2::LEFT_CENTER).filter(|_| self.on)
    }

    /// Несколько чисел в ряд. `scale` — во сколько раз на экране больше. Набор «1; 2; 3» заполняет весь ряд.
    fn row(&mut self, name: &str, xs: &[f32], y: f32, w: f32, values: &[f32], scale: f32) -> Option<Typed> {
        self.row_as(name, xs, y, w, values, scale, &number)
    }

    /// Ряд, поля которого бывают закрыты, хотя меню у подписи действует всегда. Из закрытых полей приходит
    /// только вставленное оттуда.
    fn row_if(&mut self, open: bool, name: &str, xs: &[f32], y: f32, w: f32, values: &[f32]) -> Option<Typed> {
        let mut cells = row_cells(name, xs, y, w, values);
        cells.iter_mut().for_each(|cell| cell.on = open);
        let typed = self.cells(&cells, 1.0, &number);
        typed.filter(|_| open || self.from_menu)
    }

    #[allow(clippy::too_many_arguments)]
    fn row_as(
        &mut self,
        name: &str,
        xs: &[f32],
        y: f32,
        w: f32,
        values: &[f32],
        scale: f32,
        written: &dyn Fn(f32) -> String,
    ) -> Option<Typed> {
        self.cells(&row_cells(name, xs, y, w, values), scale, written)
    }

    /// Ряд чисел, поля которого стоят где угодно.
    fn cells(&mut self, cells: &[Cell], scale: f32, written: &dyn Fn(f32) -> String) -> Option<Typed> {
        let mut typed = Typed::default();
        let mut first = None;
        self.entered = false;
        let enter = self.c.ui.input(|i| i.key_pressed(egui::Key::Enter));
        self.paste_closed(cells, scale, &mut typed);
        self.from_menu = typed.0.iter().any(Option::is_some);
        let asked = self.asked_row();
        let pasted = self.c.ui.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Paste(_))));
        for (n, Cell { name, at: (x, y, w), value, on }) in cells.iter().enumerate() {
            let (rect, text) = (self.at(*x, *y, *w, 20.0), self.shown(written(value * scale)));
            let entered = self.c.field_aligned(name, rect, &text, self.live() && *on, Align2::RIGHT_CENTER);
            let field = self.c.last.take();
            self.entered |= enter && field.as_ref().is_some_and(|r| r.lost_focus());
            first = first.or(field.map(|r| (r, text)));
            let Some(text) = entered.filter(|_| self.on) else { continue };
            match typed_numbers(&text)[..] {
                [] => {}
                [one] => typed.0[n] = Some(one / scale),
                // Вставленный ряд расходится по всем полям.
                ref all if pasted => {
                    let own = cells.iter().map(|c| c.value).skip(all.len());
                    let row = all.iter().map(|v| v / scale).chain(own).take(cells.len());
                    row.zip(&mut typed.0).for_each(|(v, place)| *place = Some(v));
                    self.c.ui.memory_mut(|m| m.stop_text_input());
                }
                _ => {}
            }
        }
        // Ряд, вставленный из меню подписи, достаётся остальным выбранным целиком, даже если в буфере одно число.
        if asked && typed.0.iter().any(Option::is_some) {
            cells.iter().zip(&mut typed.0).for_each(|(c, place)| *place = place.or(Some(c.value)));
            self.from_menu = true;
        }
        let values: Vec<f32> = cells.iter().map(|c| c.value).collect();
        let open = |r: &egui::Response| r.secondary_clicked() || egui::Popup::is_id_open(&r.ctx, r.id.with("меню ряда"));
        if let (Some(tag), Some((field, text))) = (self.tag.take().filter(|t| self.on && open(t)), first) {
            let was = typed.0;
            self.vector_menu(&tag, (&field, &text, cells[0].on), &values, scale, &mut typed);
            self.from_menu |= typed.0 != was;
        }
        typed.0.iter().any(Option::is_some).then_some(typed)
    }

    /// Пришла ли вставка, о которой просили в меню подписи этого ряда.
    fn asked_row(&self) -> bool {
        let ui = &*self.c.ui;
        let mine = self.tag.as_ref().is_some_and(|tag| awaiting(ui.ctx()) == Some(tag.id));
        let text = mine.then(|| pasted_text(ui)).flatten();
        if let Some(text) = &text {
            ui.data_mut(|d| d.remove::<(egui::Id, Instant)>(closed_row()));
            keep_pasted(ui.ctx(), &typed_numbers(text));
        }
        text.is_some()
    }

    /// Ряд из буфера для полей, закрытых для ввода: меню у их подписи действует и тогда.
    fn paste_closed(&self, cells: &[Cell], scale: f32, typed: &mut Typed) {
        let Some(tag) = self.tag.as_ref().filter(|_| self.on && cells.first().is_some_and(|c| !c.on)) else { return };
        let ui = &*self.c.ui;
        let Some(text) = pasted_text(ui) else { return };
        let mine = awaiting(ui.ctx()) == Some(tag.id);
        let numbers = typed_numbers(&text);
        if !mine || numbers.is_empty() {
            return;
        }
        ui.data_mut(|d| d.remove::<(egui::Id, Instant)>(closed_row()));
        keep_pasted(ui.ctx(), &numbers);
        for (n, (cell, place)) in cells.iter().zip(&mut typed.0).enumerate() {
            *place = Some(numbers.get(n).map_or(cell.value, |v| v / scale));
        }
    }

    /// Меню правой кнопки у подписи ряда чисел: скопировать и вставить их все сразу.
    fn vector_menu(
        &self,
        tag: &egui::Response,
        (field, text, open): (&egui::Response, &str, bool),
        values: &[f32],
        scale: f32,
        typed: &mut Typed,
    ) {
        use super::legacy::menu_row;
        let ctx = field.ctx.clone();
        // Своё имя: у выпадающего списка и образца цвета по левой кнопке открывается другое.
        egui::Popup::context_menu(tag).id(tag.id.with("меню ряда")).show(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            if menu_row(ui, "Копировать|C", "", None, true).clicked() {
                let shown: Vec<f32> = values.iter().map(|v| v * scale).collect();
                copy_vector(&ctx, shown);
                ui.close();
            }
            ui.separator();
            let copied = kept_row(&ctx);
            // «Только вход» не трогает поля, для которых чисел не хватило, а обычная вставка их обнуляет.
            // Остальным выбранным ряд достаётся целиком.
            for (title, reset) in [("Вставить вектор (только вход)|P", false), ("Вставить вектор|V", true)]
            {
                if menu_row(ui, title, "", None, true).clicked() {
                    for (n, place) in typed.0.iter_mut().enumerate().take(values.len()) {
                        let new = copied.get(n).copied().or(reset.then_some(0.0));
                        *place = Some(new.map_or(values[n], |v| v / scale));
                    }
                    ui.close();
                }
            }
            ui.separator();
            // Текст из буфера попадает в первое поле, а оттуда расходится по всему ряду.
            if menu_row(ui, "Вставить из буфера|L", "", None, true).clicked() {
                ctx.data_mut(|d| d.insert_temp(closed_row(), (tag.id, Instant::now())));
                if open {
                    self.c.enter_field(field, text);
                }
                ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaste);
                ui.close();
            }
        });
    }

    fn check(&mut self, x: f32, y: f32, w: f32, text: &str, on: bool) -> bool {
        let live = self.live();
        self.c.check(x + self.dx, y + 1.0, w, text, on, live) && self.on
    }

    fn radio(&mut self, x: f32, y: f32, w: f32, text: &str, on: bool) -> bool {
        let live = self.live();
        self.c.radio(x + self.dx, y + 1.0, w, text, on, live) && self.on
    }

    fn press(&mut self, x: f32, y: f32, w: f32, h: f32, text: &str) -> bool {
        self.toggle(x, y, w, h, text, false)
    }

    /// Кнопка, которая остаётся нажатой.
    fn toggle(&mut self, x: f32, y: f32, w: f32, h: f32, text: &str, on: bool) -> bool {
        let rect = self.at(x, y, w, h);
        let live = self.live();
        let response = self.c.button(rect, text, on, live);
        let clicked = response.clicked();
        self.c.last = Some(response);
        clicked && self.on
    }

    fn combo(&mut self, name: &str, x: f32, y: f32, w: f32, items: &[String], chosen: Option<usize>) -> Option<usize> {
        let rect = self.at(x, y, w, 21.0);
        let live = self.live();
        self.c.combo(name, rect, items, chosen, live).filter(|_| self.on)
    }

    /// Переключатель «японское имя — английское».
    fn language(&mut self, x: f32, y: f32, english: &mut bool) {
        for (n, (title, value)) in [("JP", false), ("EN", true)].into_iter().enumerate() {
            let rect = self.at(x + 25.0 * n as f32, y, 25.0, 20.0);
            let on = *english == value;
            if self.c.button(rect, title, on, true).clicked() {
                *english = value;
            }
            // Это переключатели: Tab встаёт только на выбранный.
            if !on {
                self.c.stops.pop();
            }
        }
    }

    /// Имя объекта на выбранном языке. Возвращает новое.
    fn title(&mut self, x: f32, y: f32, w: f32, jp: &str, en: &str, english: bool) -> Option<String> {
        self.line(if english { t!("Имя (англ.)") } else { t!("Имя") }, x, y, w, if english { en } else { jp })
    }

    /// Поле с несколькими строками.
    fn area(&mut self, name: &str, rect: Rect, value: &str) -> Option<String> {
        let (response, text) = self.paper(name, rect, value, false, false);
        (response.changed() && self.on).then_some(text)
    }

    /// То же с полосой прокрутки, которая видна всегда.
    fn long_area(&mut self, name: &str, rect: Rect, value: &str) -> Option<String> {
        let (response, text) = self.paper(name, rect, value, true, false);
        (response.changed() && self.on).then_some(text)
    }

    /// Поле с полосой прокрутки, которое отдаёт набранное, только когда из него вышли.
    fn late_area(&mut self, name: &str, rect: Rect, value: &str) -> Option<String> {
        let draft = sabi_ui::classic::own(self.c.ui.ctx(), ("черновик", name));
        let kept: Option<String> = self.c.ui.data(|d| d.get_temp(draft));
        let (response, text) = self.paper(name, rect, kept.as_deref().unwrap_or(value), true, false);
        if response.lost_focus() {
            self.c.ui.data_mut(|d| d.remove::<String>(draft));
            let cancelled = self.c.ui.input(|i| i.key_pressed(egui::Key::Escape));
            return kept.filter(|t| !cancelled && self.on && t != value);
        }
        if response.has_focus() {
            self.c.editing = true;
            self.c.typed |= text != value;
            self.c.ui.data_mut(|d| d.insert_temp(draft, text));
        }
        None
    }

    /// Текст, который можно только читать и копировать.
    fn reading(&mut self, name: &str, rect: Rect, value: &str) {
        self.paper(name, rect, value, true, true);
    }

    /// Белое поле в одну строку, которое можно только читать и копировать.
    fn still(&mut self, name: &str, x: f32, y: f32, w: f32, value: &str) -> egui::Response {
        let rect = self.at(x, y, w, 20.0);
        self.c.ui.painter().rect(rect, 0.0, Color32::WHITE, Stroke::new(1.0, Color32::from_gray(171)), StrokeKind::Inside);
        let mut child = self.c.ui.new_child(egui::UiBuilder::new().id_salt(name).max_rect(rect));
        child.set_clip_rect(rect.intersect(self.c.ui.clip_rect()));
        child.spacing_mut().interact_size.y = rect.height();
        let mut text = value;
        let edit = egui::TextEdit::singleline(&mut text).font(font(11.5)).text_color(Color32::BLACK);
        let edit = edit.frame(egui::Frame::NONE.inner_margin(egui::Margin::symmetric(3, 0))).desired_width(w - 6.0);
        let response = child.add(edit.align(Align2::LEFT_CENTER).min_size(vec2(w - 6.0, rect.height())));
        self.c.stop(true, rect, response.id, sabi_ui::classic::Take::Text);
        response.widget_info(|| {
            let mut info = egui::WidgetInfo::text_edit(true, value, value, "");
            info.label = Some(name.to_owned());
            info
        });
        response
    }

    /// `bar` — полоса прокрутки видна всегда, `still` — текст не правится.
    fn paper(&mut self, name: &str, rect: Rect, value: &str, bar: bool, still: bool) -> (egui::Response, String) {
        let painter = self.c.ui.painter();
        let sheet = self.sheet.unwrap_or(Color32::WHITE);
        painter.rect(rect, 0.0, sheet, Stroke::new(1.0, Color32::from_gray(171)), StrokeKind::Inside);
        let inner = rect.shrink(1.0);
        let mut child = self.c.ui.new_child(egui::UiBuilder::new().id_salt(name).max_rect(inner));
        child.set_clip_rect(inner.intersect(self.c.ui.clip_rect()));
        let mut text = value.to_owned();
        let on = self.live();
        let mut area = egui::ScrollArea::vertical().auto_shrink(false);
        if bar {
            // Когда всё помещается, на месте полосы пустой жёлоб.
            let lane = Rect::from_min_max(pos2(inner.right() - sabi_ui::classic::BAR, inner.top()), inner.max);
            child.painter().rect_filled(lane, 0.0, Color32::from_gray(240));
            sabi_ui::classic::windows_bar(&mut child);
            area = area.scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible);
        }
        let response = area.show(&mut child, |ui| {
            let mut fixed = value;
            let buffer: &mut dyn egui::TextBuffer = if still { &mut fixed } else { &mut text };
            let edit = egui::TextEdit::multiline(buffer)
                .font(font(11.5))
                .text_color(Color32::BLACK)
                .frame(egui::Frame::NONE.inner_margin(egui::Margin::symmetric(3, 2)));
            ui.add_enabled(on, edit.desired_width(f32::INFINITY).min_size(vec2(0.0, inner.height())))
        });
        let response = response.inner;
        self.c.stop(on, rect, response.id, sabi_ui::classic::Take::Text);
        response.widget_info(|| {
            let mut info = egui::WidgetInfo::text_edit(on, value, &text, "");
            info.label = Some(name.to_owned());
            info
        });
        (response, text)
    }

    /// Поле «номер», счётчик строк, список и кнопки под ним. `left` — у левого края страницы.
    #[allow(clippy::too_many_arguments)]
    fn list(
        &mut self,
        name: &str,
        (jump, count, rect): (Rect, Rect, Rect),
        rows: &Rows<'_>,
        (buttons, add): (bool, bool),
        menu: Option<&mut dyn FnMut(&mut Ui)>,
    ) -> (Option<(usize, egui::Modifiers)>, Option<ListAction>) {
        let on = std::mem::replace(&mut self.on, true);
        // Номер одной выбранной строки; у нескольких — прочерк. Набранный номер действует по Enter.
        let number = if rows.many { String::from("-") } else { rows.main.map_or(String::from("0"), |m| m.to_string()) };
        (self.c.by_enter, self.c.jumps) = (true, true);
        let typed = self.c.field_aligned(&t!("{}: номер", name), jump, &number, true, Align2::RIGHT_CENTER);
        (self.c.by_enter, self.c.jumps) = (false, false);
        let last = rows.count.checked_sub(1);
        let typed = typed.and_then(|t| t.trim().parse::<usize>().ok()).and_then(|i| Some(i.min(last?)));
        self.write(count, &rows.count.to_string(), Align2::RIGHT_CENTER, 11.5);
        // Набранный номер прокручивает список к строке.
        let shown = Rows { reveal: rows.reveal || typed.is_some(), main: typed.or(rows.main), ..*rows };
        self.c.bare = true;
        let picked = self.c.list(name, rect, &shown, menu);
        let mut action = None;
        if buttons {
            for (n, (sign, what, hint)) in [
                (t!("Н"), ListAction::Top, t!("В начало")),
                ("↑", ListAction::Up, t!("Поднять")),
                ("↓", ListAction::Down, t!("Опустить")),
                (t!("К"), ListAction::Bottom, t!("В конец")),
                ("+", ListAction::Add, t!("Добавить")),
                ("×", ListAction::Remove, t!("Удалить")),
            ]
            .into_iter()
            .enumerate()
            {
                let place = Rect::from_min_size(pos2(rect.left() + 2.0 + 26.0 * n as f32, rect.bottom()), vec2(25.0, 20.0));
                let enabled = what != ListAction::Add || add;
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

    /// Ширина левой половины вкладки «Контроллеры». Половины растут вместе с окном, каждая в своей доле.
    fn left_half(&self, share: Option<f32>) -> f32 {
        let whole = HALVES + self.dx;
        (share.unwrap_or(LEFT_HALF / HALVES) * whole).round().clamp(LEAST_HALF, whole - DIVIDER - LEAST_HALF)
    }

    /// Рисовать только в полосе страницы шириной `w`. Возвращает прежние границы.
    fn clip_to(&mut self, x: f32, w: f32) -> Rect {
        let before = self.c.ui.clip_rect();
        let strip = self.c.at(x, 0.0, w, PAGE.y + self.dy);
        self.c.ui.set_clip_rect(before.intersect(strip));
        before
    }
}

/// Новая высота главного окна высотой `now`: см. `stretch_window`.
fn unfolded(now: f32, by: f32, back: bool) -> f32 {
    // Дробный масштаб экрана сдвигает высоту на доли точки.
    if back && now > SMALL.y + by - 1.0 { SMALL.y } else { SMALL.y + by }
}

#[cfg(test)]
#[test]
fn the_help_button_only_looks_at_the_height_of_the_window() {
    assert_eq!(unfolded(SMALL.y, 200.0, true), SMALL.y + 200.0);
    assert_eq!(unfolded(SMALL.y + 199.0, 200.0, true), SMALL.y + 200.0);
    assert_eq!(unfolded(SMALL.y + 200.0, 200.0, true), SMALL.y);
    assert_eq!(unfolded(SMALL.y + 900.0, 200.0, true), SMALL.y);
    assert_eq!(unfolded(SMALL.y + 900.0, 350.0, false), SMALL.y + 350.0);
}

/// Морф одним-двумя знаками, как в списках старого редактора.
fn morph_sign(morph: &pmx::Morph) -> &'static str {
    ["G", "V", "B", "UV", "U1", "U2", "U3", "U4", "M", "T", "I"].get(usize::from(morph.offsets.kind_byte())).copied().unwrap_or("")
}

/// Строка главного списка.
fn row_text(p: &Pmx, tab: Tab, i: usize) -> String {
    let named = |name: &str| format!("{i} : {name}");
    let bone = |b: i32| item(&p.bones, b).map_or("", |b| b.name.as_str());
    let body = |b: i32| item(&p.rigid_bodies, b).map_or("", |b| b.name.as_str());
    let short = |v: f32| format!("{}", (v * 100.0).round() / 100.0 + 0.0);
    match tab {
        Tab::Vertices => {
            let [x, y, z] = p.vertices[i].position.map(short);
            format!("{i} : ({x}, {y}, {z})")
        }
        Tab::Faces => format!("{i} : ({}, {}, {})", p.faces[i * 3], p.faces[i * 3 + 1], p.faces[i * 3 + 2]),
        Tab::Materials => named(&p.materials[i].name),
        Tab::Bones => named(&p.bones[i].name),
        Tab::Morphs => {
            let m = &p.morphs[i];
            format!("{i} : {} | {}", morph_sign(m), m.name)
        }
        Tab::Frames => {
            let f = &p.display_frames[i];
            let name = &f.name;
            if f.special { format!("{i} : [{name}]") } else { format!("{i} : {name}") }
        }
        Tab::Bodies => {
            let b = &p.rigid_bodies[i];
            format!("{i} : G{} | {}  - [ {} ]", b.group + 1, b.name, bone(b.bone))
        }
        Tab::Joints => {
            let j = &p.joints[i];
            format!("{i} : {} | {} -> {}", j.name, body(j.body_a), body(j.body_b))
        }
        Tab::SoftBodies => {
            let b = &p.soft_bodies[i];
            format!("{i} : {} | {}", b.name, item(&p.materials, b.material).map_or("", |m| m.name.as_str()))
        }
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

/// Списки, у которых есть пара в 3D-виде.
const OWN: [List; 3] = [List::Bones, List::Bodies, List::Joints];

impl Facts {
    pub(super) fn of(model: &OpenModel, list: Option<List>) -> Self {
        let Some(list) = list else { return Self::default() };
        let (p, all) = (model.doc.pmx(), model.selection.get(list).all());
        let mut facts = Self { chosen: all.len(), ..Self::default() };
        match list {
            List::Morphs => {
                let kind = |i: &usize| p.morphs.get(*i).map(|m| m.offsets.kind_byte());
                facts.editable = all.len() == 1 && all.iter().all(|i| matches!(kind(i), Some(1 | 3..=7)));
                facts.alike = all.len() > 1 && all.iter().all(|i| kind(i) == kind(&all[0]));
                let plain = all.iter().filter(|i| kind(i).is_some_and(|k| k != 0)).count();
                facts.groupable = plain > 0 && (all.len() == 1 || plain > 1);
            }
            List::Frames => {
                let special = |i: usize| p.display_frames.get(i).is_some_and(|f| f.special);
                facts.system = all.iter().any(|i| special(*i));
                // У нескольких выбранных старый редактор смотрел только, нет ли системных среди них самих.
                facts.after_system = all.len() == 1 && all.first().and_then(|i| i.checked_sub(1)).is_some_and(special);
            }
            _ => {}
        }
        facts
    }
}

impl App {
    /// Поле, список и форма прежнего вида.
    pub(super) fn legacy_form(&mut self, ui: &mut Ui) {
        let area = ui.available_rect_before_wrap();
        ui.painter().rect_filled(area, 0.0, ui.visuals().panel_fill);
        let tab = self.form_tabs(ui, Rect::from_min_size(area.min, vec2(area.width(), TABS)));
        if let Some(tab) = tab {
            self.open_tab(tab);
        }
        let page = Rect::from_min_max(area.min + vec2(2.0, TABS), area.max - vec2(2.0, 2.0));
        let mut inside = ui.new_child(egui::UiBuilder::new().max_rect(page));
        inside.set_clip_rect(page.intersect(ui.clip_rect()));
        ui.advance_cursor_after_rect(area);
        if matches!(self.tab, Tab::Textures | Tab::Check) {
            self.tab = Tab::Info;
        }
        // Пока модель читается, формы нет, как и у старого редактора.
        if self.model.is_some() {
            self.form_page(&mut inside, page);
        }
    }

    pub(super) fn open_tab(&mut self, tab: Tab) {
        self.tab = tab;
        self.filter.clear();
        self.form.forget_row();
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

    /// Ярлычки вкладок: всегда все десять. Перевод длиннее исходного — они сжимаются.
    fn form_tabs(&mut self, ui: &mut Ui, strip: Rect) -> Option<Tab> {
        let line = Stroke::new(1.0, Color32::from_gray(218));
        ui.painter().hline(strip.x_range(), strip.bottom() - 0.5, line);
        let shown: Vec<_> = super::legacy::TABS
            .iter()
            .map(|(tab, title)| {
                let title = crate::i18n::tr(title);
                (*tab, title, ui.painter().layout_no_wrap(title.to_owned(), font(11.5), Color32::BLACK))
            })
            .collect();
        let full: f32 = shown.iter().map(|(.., text)| text.size().x + 13.0).sum();
        let squeeze = ((strip.width() - 4.0) / full).min(1.0);
        let (mut x, mut chosen) = (strip.left() + 2.0, None);
        for (tab, title, text) in shown {
            let width = ((text.size().x + 13.0) * squeeze).floor();
            let on = self.tab == tab;
            let top = strip.top() + if on { 1.0 } else { 3.0 };
            let rect = Rect::from_min_max(pos2(x, top), pos2(x + width, strip.bottom() - if on { 0.0 } else { 1.0 }));
            let id = ui.scope_id().with(("вкладка", title));
            let response = ui.interact(rect, id, if on { egui::Sense::click() } else { egui::Sense::CLICK });
            if on {
                let stop = sabi_ui::classic::Stop { rect, id, take: sabi_ui::classic::Take::Header };
                self.form.order.header = Some(stop);
                if std::mem::take(&mut self.form.order.to_header) {
                    sabi_ui::classic::stand(ui.ctx(), stop);
                }
            }
            response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, on, title));
            let fill = match (on, response.hovered()) {
                (true, _) => Color32::from_gray(252),
                (_, true) => Color32::from_rgb(224, 238, 249),
                _ => Color32::from_gray(240),
            };
            ui.painter().rect(rect, 0.0, fill, line, StrokeKind::Inside);
            ui.painter().with_clip_rect(rect.shrink(1.0)).galley(rect.center() - text.size() * 0.5, text, Color32::BLACK);
            if response.clicked() && !on {
                chosen = Some(tab);
            }
            x += width;
        }
        chosen
    }

    /// Выбранный объект вкладки.
    fn form_target(&mut self) -> Option<usize> {
        let model = self.model.as_ref()?;
        match self.tab {
            // Эти два списка старого редактора показывали строку, выбранную раньше других, а не верхнюю.
            Tab::Vertices => self.form.vertices.lead(),
            Tab::Faces => self.form.faces.lead(),
            Tab::Info => Some(0),
            tab => tab.list().and_then(|list| model.selection.get(list).first()),
        }
    }

    /// Список открытой вкладки повторяет выбор в 3D-виде: один объект — всегда, несколько — если так попросили.
    fn follow_view(&mut self) {
        let follow = self.settings.habits.lists_follow;
        let (tab, form) = (self.tab, &mut self.form);
        let Some(model) = &self.model else { return };
        let p = model.doc.pmx();
        let takes = |count: usize, many: bool| count == 1 || count > 1 && many;
        form.vertices.truncate(p.vertices.len());
        form.faces.truncate(p.faces.len() / 3);
        if form.mesh_seen != model.vertex_selection {
            form.mesh_seen.clone_from(&model.vertex_selection);
            let (list, all, many) = match tab {
                Tab::Vertices => (&mut form.vertices, model.selected_vertices(), follow[0]),
                Tab::Faces => (&mut form.faces, model.chosen_faces(), follow[1]),
                _ => (&mut form.vertices, Vec::new(), false),
            };
            if takes(all.len(), many) {
                let primary = list.primary();
                list.set_many(all, primary);
                self.reveal = true;
            }
        }
        for (n, list) in OWN.into_iter().enumerate() {
            let shared = model.selection.get(list);
            form.own[n].truncate(list.len(p));
            if form.seen[n] != *shared {
                form.seen[n].clone_from(shared);
                if tab.list() == Some(list) && takes(shared.len(), follow[n + 2]) {
                    form.own[n].clone_from(shared);
                }
            }
        }
    }

    /// «Отобразить выделение» прежнего вида: всё, что выбрано в 3D-виде, выбирается и в списках. Чего там не выбрано,
    /// у того список остаётся как был.
    pub(super) fn bring_choice(&mut self) {
        if !self.legacy() {
            return;
        }
        let Some(model) = &self.model else { return };
        let own = OWN.map(|list| model.selection.get(list).all());
        let form = &mut self.form;
        form.mesh_seen.clone_from(&model.vertex_selection);
        form.seen = OWN.map(|list| model.selection.get(list).clone());
        let lists = [&mut form.vertices, &mut form.faces].into_iter().chain(&mut form.own);
        let found = [model.selected_vertices(), model.chosen_faces()].into_iter().chain(own);
        for ((list, all), brought) in lists.zip(found).zip(&mut form.brought) {
            if let Some(first) = all.first().copied() {
                list.set_many(all, Some(first));
                brought.clone_from(list);
            }
        }
    }

    /// Строка, показанная в списке вкладки: у костей, тел и соединений она своя, а не та, что выбрана в 3D-виде.
    pub(super) fn list_row(&self, list: List) -> Option<usize> {
        match OWN.iter().position(|own| *own == list) {
            Some(n) => self.form.own[n].first(),
            None => self.model.as_ref()?.selection.get(list).first(),
        }
    }

    /// Выполнить `act`, считая выбранным то, что выбрано в списке открытой вкладки.
    pub(super) fn in_list<R>(&mut self, act: impl FnOnce(&mut Self) -> R) -> R {
        let Some((n, list)) = OWN.into_iter().enumerate().find(|(_, list)| self.tab.list() == Some(*list)) else { return act(self) };
        let own = self.form.own[n].clone();
        let Some(model) = &mut self.model else { return act(self) };
        let shared = std::mem::replace(model.selection.of(list), own.clone());
        let result = act(self);
        let Some(model) = &mut self.model else { return result };
        let picked = model.selection.of(list);
        if *picked == own {
            *picked = shared;
        } else {
            self.form.own[n].clone_from(picked);
            self.form.seen[n].clone_from(picked);
        }
        result
    }

    fn form_page(&mut self, ui: &mut Ui, page: Rect) {
        self.follow_view();
        self.in_list(|a| a.form_body(ui, page));
        self.bone_type_ui(ui.ctx());
    }

    fn form_body(&mut self, ui: &mut Ui, page: Rect) {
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
            self.form.forget_row();
            self.form.kind = None;
            if self.form.shown.is_some_and(|s| s.0 != target.0) {
                self.form.focus = Focus::None;
            }
        }
        // Отмена и правка мимо формы показывают в поле новое значение.
        let moved = self.model.as_ref().is_some_and(|m| m.doc.revision() != self.form.revision);
        if moved {
            self.form.pasted = Default::default();
            self.form.offsets_seen = false;
        }
        if moved
            && !self.form.typed
            && self.form.editing
            && let Some(id) = ui.memory(|m| m.focused())
        {
            ui.memory_mut(|m| m.surrender_focus(id));
        }
        let (dx, dy) = ((page.width() - PAGE.x).max(0.0), (page.height() - PAGE.y).max(0.0));
        let mut wishes = Vec::new();
        let reveal = std::mem::take(&mut self.reveal);
        let all = std::mem::take(&mut self.select_all);
        let mut classic = Classic::new(ui, page.min, Color32::BLACK, label_font, ());
        classic.boxed = true;
        classic.live = true;
        let idle = index.is_none();
        // У тел, привязок и мягких тел без выбранного поля пустые.
        let blank = idle && matches!(tab, Tab::Bodies | Tab::Joints | Tab::SoftBodies);
        let mut form = Form {
            c: classic,
            dx,
            dy,
            low: dy,
            on: !idle,
            jump: None,
            idle,
            blank,
            tag: None,
            sheet: None,
            entered: false,
            from_menu: false,
            settled: false,
            shared: !matches!(tab, Tab::Morphs | Tab::Frames),
        };
        let focused = form.c.ui.memory(|m| m.focused());
        let state = &mut self.form;
        state.english = state.names.get(&tab).copied().unwrap_or(false);
        let Some(model) = &mut self.model else { return };
        let list = tab.list();
        // Правка из другого поля начинает новый шаг истории. Каждая буква — и сама отдельный шаг, как в PMX Editor.
        if std::mem::replace(&mut state.field, focused) != focused {
            model.doc.seal();
        }
        // Щелчок по другой строке уже сменил выбор, а набранное относится к прежнему.
        if !late {
            let chosen = list.map(|l| model.selection.get(l).all()).unwrap_or_default();
            if state.chosen != chosen {
                if tab == Tab::Morphs {
                    // Список смещений читается заново: снова видна первая строка первого морфа.
                    state.forget_row();
                }
                (state.chosen, state.kind, state.pasted) = (chosen, None, Default::default());
            }
        }
        state.chosen.retain(|i| list.is_some_and(|l| *i < l.len(model.doc.pmx())));
        let mut others = state.chosen.clone();
        others.retain(|i| Some(*i) != index);
        form.c.again = match tab {
            Tab::Vertices => state.vertices.len() > 1,
            Tab::Faces => state.faces.len() > 1,
            _ => !others.is_empty(),
        };
        let marks = self.settings.habits.mark_order;
        let limited = self.settings.habits.limit_colors;
        let sum = self.settings.habits.sum_weights;
        let before = match (list, index) {
            (Some(list), Some(index)) if !others.is_empty() => spread::before(model.doc.pmx(), list, index),
            _ => None,
        };
        let revision = model.doc.revision();
        // Поля рисуются раньше списка: щелчок по строке не отнимает у них набранное.
        match tab {
            Tab::Info => model::info(&mut form, model, state, &mut wishes),
            Tab::Vertices => model::vertices(&mut form, model, state, index, sum),
            Tab::Faces => model::faces(&mut form, model, state, index),
            Tab::Materials => model::material(&mut form, model, state, index, limited, &mut wishes),
            Tab::Bones => skeleton::bone(&mut form, model, state, index, marks, &mut wishes),
            Tab::Morphs => skeleton::morph(&mut form, model, state, index, &mut wishes),
            Tab::Frames => skeleton::frame(&mut form, model, state, index, &mut wishes),
            Tab::Bodies => physics::body(&mut form, model, state, index),
            Tab::Joints => physics::joint(&mut form, model, state, index, &mut wishes),
            Tab::SoftBodies => physics::soft_body(&mut form, model, state, index, &mut wishes),
            Tab::Textures | Tab::Check => {}
        }
        if let (Some(before), Some(index)) = (before, index)
            && model.doc.revision() != revision
            && !form.settled
        {
            model.doc.amend("Изменить выбранные", before.sections(), |p| {
                spread::spread(p, &before, index, &others);
                spread::spread_classic(p, &before, index, &others);
            });
        }
        // Поля меняют выбранные строки поштучно, а кнопки — список целиком: после отмены выбор у них разный.
        if model.doc.revision() != revision && form.shared && !others.is_empty() {
            model.doc.mark_rows(if form.settled { Vec::new() } else { self.form.chosen.clone() });
        }
        self.form.revision = model.doc.revision();
        self.form.names.insert(tab, self.form.english);
        (self.form.editing, self.form.typed) = (form.c.editing, form.c.typed);
        self.form.asked = None;
        wishes.extend(form.jump.take().map(|(tab, index)| Wish::Jump(tab, index)));
        self.form.shown = Some(if late { target } else { (tab, index) });
        if !late {
            self.form_list(&mut form, tab, index, reveal, all, &mut wishes);
        }
        let stops = std::mem::take(&mut form.c.stops);
        self.walk(ui, tab, stops, page.min, vec2(dx, dy));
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
            Tab::Vertices => self.form.vertices.contains(i),
            Tab::Faces => self.form.faces.contains(i),
            _ => list.is_some_and(|l| model.selection.get(l).contains(i)),
        };
        let text = |i: usize| row_text(p, tab, i);
        let left = form.left_half(self.form.split);
        let places = match tab {
            Tab::Frames => {
                let (jump, count, list) = form.main_places(true);
                let right = list.left() + (160.0 + left - LEFT_HALF).max(1.0);
                let list = Rect::from_min_max(list.min + vec2(0.0, 24.0), pos2(right, list.max.y));
                // Число рамок стоит рядом с подписью «Всего:», а поле номера — под ней.
                let count = Rect::from_min_max(pos2(list.left() + 5.0, count.top() + 1.0), pos2(list.right() - 55.0, count.bottom() + 1.0));
                (jump.translate(vec2(0.0, 24.0)), count, list)
            }
            _ => form.main_places(list.is_some()),
        };
        let facts = Facts { with_faces: self.faces_in_csv, ..Facts::of(model, list) };
        let mut asked = Vec::new();
        let mut menu = |ui: &mut Ui| {
            let items = list.map_or_else(super::menus::of_vertices, |list| super::menus::classic(list, facts));
            super::menus::draw(ui, &items, &mut asked);
        };
        let bones = if tab == Tab::Bones { pmx_doc::ops::bone_kind::kinds(p) } else { Vec::new() };
        let colors = |i: usize| kinds::of_row(p, tab, &bones, i);
        let colored = matches!(tab, Tab::Materials | Tab::Bones | Tab::Morphs | Tab::Bodies | Tab::Joints);
        let (chosen_count, main) = match (tab, list) {
            (Tab::Vertices, _) => (self.form.vertices.len(), self.form.vertices.primary()),
            (Tab::Faces, _) => (self.form.faces.len(), self.form.faces.primary()),
            (_, Some(list)) => (model.selection.get(list).len(), model.selection.get(list).primary()),
            _ => (0, index),
        };
        // После «Отобразить выделение» в поле номера стоит первая из строк, а не прочерк.
        let brought = match (tab, list) {
            (Tab::Vertices, _) => self.form.brought[0] == self.form.vertices,
            (Tab::Faces, _) => self.form.brought[1] == self.form.faces,
            (_, Some(list)) => {
                OWN.iter().position(|own| *own == list).is_some_and(|n| self.form.brought[n + 2] == *model.selection.get(list))
            }
            _ => false,
        };
        let rows = Rows {
            count,
            text: &text,
            chosen: &chosen,
            main,
            reveal,
            marked: None,
            checks: None,
            colors: colored.then_some(&colors),
            many: chosen_count > 1 && !brought,
        };
        if matches!(tab, Tab::Vertices | Tab::Faces) {
            (form.c.right, form.c.drag) = (Right::Alone, Drag::Line);
        } else {
            form.c.drag = Drag::Range(list.and_then(|l| model.selection.get(l).anchor()));
        }
        let title = super::legacy::TABS.iter().find(|(t, _)| *t == tab).map_or("", |(_, title)| crate::i18n::tr(title));
        let clip = form.c.ui.clip_rect();
        if tab == Tab::Frames {
            form.clip_to(0.0, left);
        }
        let (picked, action) = form.list(
            title,
            places,
            &rows,
            (list.is_some(), !matches!(tab, Tab::Materials | Tab::Morphs)),
            (tab != Tab::Faces).then_some(&mut menu),
        );
        form.c.ui.set_clip_rect(clip);
        if let (Some(list), Some(action)) = (list, action) {
            wishes.push(Wish::List(list, action));
        }
        if picked.is_some() {
            self.form.focus = Focus::Main;
        }
        wishes.append(&mut asked);
        let from = form.c.dragged.take();
        match (picked, list) {
            (Some((i, modifiers)), Some(list)) => {
                self.view_focus = false;
                pick_from(model.selection.of(list), from, i, count, modifiers);
            }
            (Some((i, modifiers)), None) => {
                self.view_focus = false;
                let picked = if tab == Tab::Vertices { &mut self.form.vertices } else { &mut self.form.faces };
                pick(picked, i, count, modifiers);
                let vertices: Vec<usize> = match tab {
                    Tab::Vertices => picked.all(),
                    _ => picked.all().into_iter().flat_map(|f| [0, 1, 2].map(|n| p.faces[f * 3 + n] as usize)).collect(),
                };
                model.remember_selection();
                model.select_vertices(vertices, SelectMode::Replace);
                self.form.mesh_seen.clone_from(&model.vertex_selection);
            }
            (None, Some(list)) if all => {
                let primary = model.selection.get(list).primary();
                model.selection.of(list).set_many(0..count, primary);
            }
            (None, None) if all => {
                let picked = if tab == Tab::Vertices { &mut self.form.vertices } else { &mut self.form.faces };
                picked.take_all(count);
                self.form.mesh_seen.clone_from(&model.vertex_selection);
            }
            _ => {}
        }
    }

    /// Главное окно растёт вниз под раскрытую часть вкладки: оно выше обычного на `by`.
    /// С `back` окно, которое уже не ниже, возвращается к обычной высоте.
    pub(super) fn stretch_window(&self, ctx: &egui::Context, by: f32, back: bool) {
        let size = ctx.input(|i| i.viewport().inner_rect).map(|r| r.size());
        if let Some(size) = size.filter(|_| self.form.apart) {
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(vec2(size.x, unfolded(size.y, by, back))));
        }
    }

    /// Насколько ещё сузится главное окно, которому уже велели ужаться.
    pub(super) fn shrinks_by(&self, ctx: &egui::Context) -> f32 {
        let now = ctx.input(|i| i.viewport().inner_rect).map_or(0.0, |r| r.width());
        self.form.full.filter(|full| self.form.apart && (full.x - now).abs() < 1.0).map_or(0.0, |full| (full.x - SMALL.x).max(0.0))
    }

    /// Главное окно рядом с отдельным 3D-видом — размером со старый редактор, а без него — прежнее.
    pub(super) fn fit_window(&mut self, ctx: &egui::Context) {
        // Окно первого запуска в маленькое главное не поместится: оно ужимается после него.
        let apart = self.legacy() && !self.settings.one_window && !self.windows.welcome;
        if std::mem::replace(&mut self.form.apart, apart) == apart {
            return;
        }
        let send = |command| ctx.send_viewport_cmd(command);
        if apart {
            self.form.full = ctx.input(|i| i.viewport().inner_rect).map(|r| r.size());
            send(egui::ViewportCommand::Maximized(false));
            send(egui::ViewportCommand::MinInnerSize(SMALL));
            send(egui::ViewportCommand::InnerSize(SMALL));
        } else {
            send(egui::ViewportCommand::InnerSize(self.form.full.take().unwrap_or(vec2(1360.0, 860.0))));
            send(egui::ViewportCommand::MinInnerSize(vec2(720.0, 480.0)));
        }
    }
}
