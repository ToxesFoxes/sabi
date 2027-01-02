//! Кнопки, поля и списки прежних видов: стоят по точным местам, как в окнах MMD и PMX Editor.

use egui::{
    self, Align2, Color32, CornerRadius, FontFamily, FontId, Id, Mesh, Pos2, Rect, Response, Role, Sense, Shape, Stroke, StrokeKind, Ui,
    WidgetInfo, pos2, vec2,
};

/// Перелив фона: цвет сверху и снизу.
pub type Shade = (Color32, Color32);

/// Шрифт кнопок и полей. Семейства «classic» и «classic bold» заводит программа.
fn plain(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("classic".into()))
}

fn strong(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("classic bold".into()))
}

pub const BLUE: Color32 = Color32::from_rgb(0, 95, 184);
const GREY: Color32 = Color32::from_rgb(160, 160, 160);

/// `C` — цвета программы, если они ей нужны под рукой.
/// Что делают клавиши там, где остановился Tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Take {
    /// Печатают.
    Text,
    /// Пробел и Enter нажимают.
    Press,
    /// Стрелки ходят по строкам.
    Keys,
    /// Стрелки меняют вкладку.
    Header,
}

/// Место, на котором может остановиться Tab.
#[derive(Clone, Copy, Debug)]
pub struct Stop {
    pub rect: Rect,
    pub id: Id,
    pub take: Take,
}

/// Список, выпадающий список или поле, которому достаются клавиши.
pub fn under(ctx: &egui::Context) -> Option<Id> {
    ctx.data(|d| d.get_temp(under_keys()))
}

/// Щёлкнули мимо: клавиши больше ничьи.
pub fn leave(ctx: &egui::Context) {
    ctx.data_mut(|d| d.remove::<Id>(under_keys()));
}

/// Поле, в которое пришли клавишей Tab: фокус у него уже есть, а текст ещё не выделен.
fn entered() -> Id {
    Id::unique("вошли клавишей")
}

/// Отдать клавиши этому месту. Списки фокуса egui не держат: стрелки в них разбираются сами.
pub fn stand(ctx: &egui::Context, stop: Stop) {
    ctx.data_mut(|d| {
        d.insert_temp(under_keys(), stop.id);
        d.insert_temp(entered(), stop.id);
    });
    ctx.memory_mut(|m| match (stop.take, m.focused()) {
        (Take::Keys, Some(id)) => m.surrender_focus(id),
        (Take::Keys, None) => {}
        _ => m.request_focus(stop.id),
    });
}

pub struct Classic<'a, C = ()> {
    pub ui: &'a mut Ui,
    /// Левый верхний угол окна.
    pub origin: Pos2,
    pub colors: C,
    /// Шрифт подписей.
    pub label: fn(&str, f32) -> FontId,
    /// Число посередине поля, а не у правого края.
    pub middle: bool,
    /// Цвет подписей.
    pub ink: Color32,
    /// Поля с кромкой, как в отдельных окнах Windows.
    pub framed: bool,
    /// Поля в тонкой рамке: текст слева, числа справа.
    pub boxed: bool,
    /// Поле сейчас правят.
    pub editing: bool,
    /// В нём уже набрано не то, что было.
    pub typed: bool,
    /// Поле, нарисованное последним.
    pub last: Option<Response>,
    /// Всё серое: идёт проигрывание.
    pub locked: bool,
    /// Набранное отдаётся сразу, с каждой буквой, а не когда из поля вышли.
    pub live: bool,
    /// Набранное сразу отдаётся, даже если оно совпало с показанным: правят сразу несколько объектов.
    pub again: bool,
    /// Набранное отдаётся только по Enter, даже если это то же число.
    pub by_enter: bool,
    /// Поле перехода по номеру: каждый щелчок выделяет в нём всё.
    pub jumps: bool,
    /// Поля главного окна MMD: набранное уходит по Enter или когда щёлкнули в другое такое поле, Escape ничего
    /// не отменяет, а щелчок только ставит курсор.
    pub mmd: bool,
    /// Ползунок сдвинули впервые с тех пор, как на нём нажали кнопку мыши.
    pub begun: bool,
    /// Строка списка, по которой только что щёлкнули дважды.
    pub doubled: Option<usize>,
    /// Строку списка выбрали левой кнопкой, а не правой и не стрелками.
    pub pressed: bool,
    /// В список, нарисованный последним, только что пришли: щёлкнули по нему, хоть мимо строк, или встали клавишей Tab.
    pub taken: bool,
    /// Следующий список строк серый и не отвечает.
    pub dim: bool,
    /// Что делает правая кнопка в следующем списке.
    pub right: Right,
    /// Что выбирает мышь, которую ведут по следующему списку.
    pub drag: Drag,
    /// Меню следующего списка открывается и там, где строк нет.
    pub bare: bool,
    /// Строка, от которой выбор довели мышью до той, что вернул список.
    pub dragged: Option<usize>,
    /// Цветные квадратики у строк следующего выпадающего списка.
    pub tints: Vec<Color32>,
    /// Всё, на чём может остановиться Tab, в порядке рисования.
    pub stops: Vec<Stop>,
    /// Где нарисованы кнопки, поля, списки, галочки и ползунки, которые сейчас отвечают мыши.
    pub alive: Vec<Rect>,
}

/// Как считает поле со стрелками.
#[derive(Clone, Copy, Debug)]
pub struct Spin {
    /// Знаков после точки.
    pub digits: usize,
    pub step: f32,
    pub min: f32,
}

/// Метка окна, которое сейчас рисуется: у одинаковых окон двух 3D-видов она разная.
fn mark() -> Id {
    Id::unique("метка окна")
}

/// Дальше рисуются окна с этой меткой; ноль — главного окна. Возвращает прежнюю метку.
pub fn set_mark(ctx: &egui::Context, of: u8) -> u8 {
    ctx.data_mut(|d| std::mem::replace(d.get_temp_mut_or_default(mark()), of))
}

/// Имя, своё у каждой метки.
pub fn own(ctx: &egui::Context, name: impl std::hash::Hash + std::fmt::Debug) -> Id {
    match ctx.data(|d| d.get_temp::<u8>(mark())).unwrap_or(0) {
        0 => Id::unique(name),
        of => Id::unique((of, name)),
    }
}

/// Строки списка Windows.
pub struct Rows<'r> {
    pub count: usize,
    pub text: &'r dyn Fn(usize) -> String,
    pub chosen: &'r dyn Fn(usize) -> bool,
    /// Главная из выбранных: от неё идут стрелками.
    pub main: Option<usize>,
    /// Прокрутить так, чтобы главную было видно.
    pub reveal: bool,
    /// Строки, с которыми что-то не так: они красные.
    pub marked: Option<&'r dyn Fn(usize) -> bool>,
    /// У каждой строки галочка.
    pub checks: Option<&'r dyn Fn(usize) -> bool>,
    /// Один-два цветных квадратика перед строкой.
    pub colors: Option<&'r dyn Fn(usize) -> Tints>,
    /// Выбрано несколько: правая кнопка добавляет строку к ним.
    pub many: bool,
}

/// Что правая кнопка делает со строкой, которая ещё не выбрана.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Right {
    /// Добавляет к выбранным, а если выбрана одна — выбирает вместо неё.
    #[default]
    Join,
    /// Выбирает одну её; с Ctrl и Shift выбор не меняется.
    Alone,
    /// Ничего: меню относится к тому, что уже выбрано.
    Keep,
}

/// Что выбирает мышь, которую ведут по строкам с нажатой левой кнопкой.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Drag {
    #[default]
    Off,
    /// Строку под указателем, а с Shift — всё до неё. Выбор меняется сразу.
    Line,
    /// Всё от нажатой строки до указателя. Выбор меняется, когда кнопку отпустили. Внутри — строка,
    /// от которой выбор тянется с Shift.
    Range(Option<usize>),
}

/// По строкам ведут мышь.
#[derive(Clone, Copy)]
struct Led {
    from: usize,
    now: usize,
    keys: egui::Modifiers,
    /// Когда прокрутить список ещё на строку: указатель выше или ниже него.
    next: f64,
    /// О выборе уже сказано.
    told: bool,
}

impl Led {
    /// Строки, через которые провели.
    fn span(&self, anchor: Option<usize>) -> std::ops::RangeInclusive<usize> {
        let from = if self.keys.shift { anchor.unwrap_or(self.from) } else { self.from };
        from.min(self.now)..=from.max(self.now)
    }
}

pub type Tints = [Option<Color32>; 2];

/// Нарисовать квадратики у левого края строки. Возвращает, где начинается текст.
fn boxes(painter: &egui::Painter, row: Rect, tints: Tints) -> f32 {
    let side = row.height() - 1.0;
    let width = if tints[1].is_some() { side * 2.0 / 3.0 } else { side };
    let mut left = 0.0;
    for color in tints.into_iter().flatten() {
        painter.rect_filled(Rect::from_min_size(row.min + vec2(left, 0.0), vec2(width, side)), 0.0, color);
        left += width + 1.0;
    }
    left + 1.0
}

/// Что сейчас под клавишами: список, выпадающий список или поле.
fn under_keys() -> Id {
    Id::unique("перечень под стрелками")
}

/// Поле MMD, из которого ушли, щёлкнув мимо полей, и что в нём осталось набрано.
fn left_field() -> Id {
    Id::unique("брошенное поле")
}

/// На сколько строк повернули колесо; вверх — больше нуля.
fn turned(event: &egui::Event) -> i32 {
    let egui::Event::MouseWheel { unit, delta, .. } = event else { return 0 };
    let lines = if *unit == egui::MouseWheelUnit::Point { delta.y / 16.0 } else { delta.y * 3.0 };
    lines.round() as i32
}

/// Высота строки списка.
const ROW: f32 = 14.0;

/// Залить прямоугольник переливом сверху вниз.
pub fn shade(ui: &Ui, rect: Rect, colors: Shade) {
    shade_on(ui.painter(), rect, colors);
}

pub fn shade_on(painter: &egui::Painter, rect: Rect, (top, bottom): Shade) {
    let mut mesh = Mesh::default();
    for (at, color) in [(rect.left_top(), top), (rect.right_top(), top), (rect.right_bottom(), bottom), (rect.left_bottom(), bottom)] {
        mesh.colored_vertex(at, color);
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(Shape::mesh(mesh));
}

/// Число в начале текста, как его читает `atof`: «12abc» — 12, «1,5» — 1, пустое и буквы — ноль.
pub fn atof(text: &str) -> f32 {
    let text = text.trim_start();
    if !text.trim_start_matches(['+', '-']).starts_with(|c: char| c == '.' || c.is_ascii_digit()) {
        return 0.0;
    }
    text.char_indices().map(|(at, c)| at + c.len_utf8()).rev().find_map(|end| text[..end].parse().ok()).unwrap_or(0.0)
}

/// То же для целых, как `atoi`: «12.7» — 12.
pub fn atoi(text: &str) -> i32 {
    let text = text.trim_start();
    let digits = text.strip_prefix(['+', '-']).unwrap_or(text);
    let digits = &digits[..digits.find(|c: char| !c.is_ascii_digit()).unwrap_or(digits.len())];
    let value = digits.parse().unwrap_or(if digits.is_empty() { 0 } else { i32::MAX });
    if text.starts_with('-') { -value } else { value }
}

/// Ширина полосы прокрутки списков и полей.
pub const BAR: f32 = 13.0;

/// Полоса прокрутки Windows: серая ручка на светлом.
pub fn windows_bar(ui: &mut Ui) {
    ui.spacing_mut().scroll = egui::style::ScrollStyle { bar_width: BAR, bar_inner_margin: 0.0, ..egui::style::ScrollStyle::solid() };
    ui.visuals_mut().extreme_bg_color = Color32::from_gray(240);
    let widgets = &mut ui.visuals_mut().widgets;
    for (state, shade) in [(&mut widgets.inactive, 205), (&mut widgets.hovered, 166), (&mut widgets.active, 96)] {
        (state.bg_fill, state.corner_radius) = (Color32::from_gray(shade), CornerRadius::ZERO);
    }
}

/// Подпись, ужатая по ширине: у кнопок MMD размеры постоянные, а слова на других языках длиннее.
pub fn fit(ui: &Ui, text: &str, font: FontId, width: f32) -> FontId {
    let wide = ui.painter().layout_no_wrap(text.to_owned(), font.clone(), Color32::BLACK).size().x;
    if wide <= width { font } else { FontId::new((font.size * width / wide).max(7.0), font.family) }
}

impl<'a, C> Classic<'a, C> {
    pub fn new(ui: &'a mut Ui, origin: Pos2, ink: Color32, label: fn(&str, f32) -> FontId, colors: C) -> Self {
        Self {
            ui,
            origin,
            colors,
            label,
            middle: false,
            ink,
            framed: false,
            boxed: false,
            editing: false,
            typed: false,
            last: None,
            locked: false,
            live: false,
            again: false,
            by_enter: false,
            jumps: false,
            mmd: false,
            begun: false,
            doubled: None,
            pressed: false,
            dim: false,
            right: Right::Join,
            drag: Drag::Off,
            bare: false,
            taken: false,
            dragged: None,
            tints: Vec::new(),
            stops: Vec::new(),
            alive: Vec::new(),
        }
    }

    /// Здесь может остановиться Tab.
    pub fn stop(&mut self, on: bool, rect: Rect, id: Id, take: Take) {
        if on {
            self.alive.push(rect);
            self.stops.push(Stop { rect, id, take });
        }
    }

    pub fn at(&self, x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect::from_min_size(self.origin + vec2(x, y), vec2(w, h))
    }

    pub fn panel(&mut self, rect: Rect, colors: Shade, title: &str) {
        let painter = self.ui.painter();
        painter.rect_filled(rect.expand(1.0), 0.0, Color32::BLACK);
        shade(self.ui, rect, colors);
        // Справа и слева от надписи — место кнопки «−»; на узкой панели её нет.
        let room = if rect.width() > 60.0 { rect.width() - 26.0 } else { rect.width() + 4.0 };
        let font = fit(self.ui, title, (self.label)(title, 12.0), room);
        self.ui.painter().text(pos2(rect.center().x, rect.top() + 7.0), Align2::CENTER_CENTER, title, font, self.ink);
    }

    pub fn text(&mut self, x: f32, y: f32, text: &str) {
        self.ui.painter().text(self.origin + vec2(x, y), Align2::LEFT_TOP, text, (self.label)(text, 12.0), self.ink);
    }

    /// Подпись не шире указанного.
    pub fn text_in(&mut self, x: f32, y: f32, width: f32, text: &str) {
        let font = fit(self.ui, text, (self.label)(text, 12.0), width);
        self.ui.painter().text(self.origin + vec2(x, y + 7.0), Align2::LEFT_CENTER, text, font, self.ink);
    }

    /// Подпись галочки или переключателя: у погашенного она серая, как рисует Windows.
    fn caption(&mut self, x: f32, y: f32, width: f32, text: &str, enabled: bool) {
        let ink = self.ink;
        if !enabled && ink.intensity() < 0.5 {
            self.ink = Color32::from_gray(109);
        }
        self.text_in(x, y, width, text);
        self.ink = ink;
    }

    /// Кнопка: `on` — нажатая, голубая с жирной синей надписью.
    pub fn button(&mut self, rect: Rect, text: &str, on: bool, enabled: bool) -> Response {
        self.push(rect, text, text, None, on, enabled)
    }

    /// Кнопка с жирной цветной буквой; `name` — что она значит.
    pub fn lettered(&mut self, name: &str, rect: Rect, text: &str, color: Color32, enabled: bool) -> Response {
        self.push(rect, name, text, Some(color), false, enabled)
    }

    fn push(&mut self, rect: Rect, name: &str, text: &str, color: Option<Color32>, on: bool, enabled: bool) -> Response {
        let enabled = enabled && !self.locked;
        let id = self.ui.scope_id().with(("кнопка", rect.min.x.to_bits(), rect.min.y.to_bits()));
        let response = self.ui.interact(rect, id, if enabled { Sense::click() } else { Sense::hover() });
        response.widget_info(|| WidgetInfo::selected(Role::Button, enabled, on, name));
        self.stop(enabled, rect, id, Take::Press);
        let hot = enabled && response.hovered();
        let fill = match (enabled, response.is_pointer_button_down_on(), hot || on) {
            (false, ..) => Color32::from_gray(244),
            (_, true, _) => Color32::from_rgb(198, 224, 246),
            (_, _, true) => Color32::from_rgb(204, 228, 247),
            _ => Color32::from_gray(253),
        };
        let line = if on || hot { BLUE } else { Color32::from_gray(208) };
        let round = CornerRadius::same(if rect.height() > 16.0 { 4 } else { 3 });
        let painter = self.ui.painter();
        painter.rect(rect, round, fill, Stroke::new(1.0, line), StrokeKind::Inside);
        // У MMD надпись нажатой кнопки жирная и синяя, в окнах Windows — обычная.
        let marked = on && !self.boxed;
        let font = match color {
            Some(_) => strong(12.0),
            None if marked => strong(11.0),
            None => plain(if self.boxed { 11.5 } else { 11.0 }),
        };
        let font = fit(self.ui, text, font, rect.width() - 4.0);
        let color = match (enabled, marked) {
            (false, _) => GREY,
            (_, true) => BLUE,
            _ if color.is_some() => color.unwrap_or_default(),
            _ if self.boxed => self.ink,
            _ => Color32::BLACK,
        };
        self.ui.painter().text(rect.center(), Align2::CENTER_CENTER, text, font, color);
        response
    }

    /// Поле с числом. Число уходит в программу по Enter или когда поле покинули.
    pub fn number(&mut self, name: &str, rect: Rect, value: f32, digits: usize, enabled: bool) -> Option<f32> {
        let text = format!("{:.digits$}", value + 0.0);
        self.field(name, rect, &text, enabled).and_then(|t| self.read(&t))
    }

    fn read(&self, text: &str) -> Option<f32> {
        let value = if self.mmd { Some(atof(text)) } else { text.trim().replace(',', ".").parse().ok() };
        value.filter(|v| v.is_finite())
    }

    /// Целое число поля MMD.
    pub fn integer(&mut self, name: &str, rect: Rect, value: i32) -> Option<i32> {
        self.field(name, rect, &value.to_string(), true).map(|t| atoi(&t))
    }

    /// Поле Windows с двумя стрелками. Число меняют они, клавиши вверх и вниз и колесо: по три шага на щелчок.
    pub fn spin(&mut self, name: &str, rect: Rect, value: f32, rule: Spin, enabled: bool) -> Option<f32> {
        let enabled = enabled && !self.locked;
        let id = own(self.ui.ctx(), ("поле", name));
        let mut steps = 0;
        if enabled && self.ui.memory(|m| m.has_focus(id)) {
            steps += self.ui.input_mut(|i| {
                let hit = |i: &mut egui::InputState, key| i.count_and_consume_key(egui::Modifiers::NONE, key) as i32;
                hit(i, egui::Key::ArrowUp) - hit(i, egui::Key::ArrowDown)
            });
        }
        if enabled && self.ui.rect_contains_pointer(rect) {
            steps += self.ui.input(|i| i.events.iter().map(turned).sum::<i32>());
        }
        let edit = Rect::from_min_max(rect.min, rect.max - vec2(17.0, 0.0));
        let mut touched = false;
        for (by, sign) in [(1, "+"), (-1, "-")] {
            let half = rect.height() * 0.5;
            let top = if by > 0 { rect.top() } else { rect.top() + half };
            let place = Rect::from_min_size(pos2(edit.right() - 1.0, top), vec2(18.0, half));
            let (pushed, held) = self.arrow(&format!("{name} {sign}"), place, by, enabled);
            steps += pushed * by;
            touched |= held;
        }
        let read = |text: &str| text.trim().replace(',', ".").parse::<f32>().ok().filter(|v| v.is_finite()).map(|v| v.max(rule.min));
        let mut now = value;
        if steps != 0 {
            // Шагают от того, что уже набрано.
            let typed: Option<String> = self.ui.data_mut(|d| d.remove_temp(id));
            let from = typed.and_then(|t| read(&t)).unwrap_or(value);
            let exact = f64::from(from) + f64::from(steps) * f64::from(rule.step);
            now = ((exact * 1e4).round() / 1e4).max(f64::from(rule.min)) as f32;
        }
        let shown = format!("{now:.*}", rule.digits);
        let typed = self.field_aligned(name, edit, &shown, enabled, Align2::RIGHT_CENTER).and_then(|t| read(&t));
        if touched {
            self.ui.memory_mut(|m| m.request_focus(id));
        }
        Some(typed.unwrap_or(now)).filter(|v| *v != value)
    }

    /// Стрелка у поля: сколько раз она сработала и держат ли её. Удержанная повторяется всё быстрее.
    fn arrow(&mut self, name: &str, rect: Rect, by: i32, enabled: bool) -> (i32, bool) {
        let id = own(self.ui.ctx(), ("стрелка", name));
        let response = self.ui.interact(rect, id, if enabled { Sense::CLICK } else { Sense::hover() });
        response.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, name));
        let held = enabled && response.is_pointer_button_down_on();
        // Когда сработает снова и через сколько ещё раз.
        let next: Option<(f64, f64)> = self.ui.data(|d| d.get_temp(id));
        let now = self.ui.input(|i| i.time);
        let (pushed, next) = match next {
            None => (i32::from(held || response.clicked()), (now + 0.5, 0.35)),
            Some((at, pause)) if held && now >= at => (1, (now + pause, (pause * 0.7).max(0.02))),
            Some(wait) => (0, wait),
        };
        if held {
            self.ui.data_mut(|d| d.insert_temp(id, next));
            self.ui.ctx().request_repaint_after_secs((next.0 - now) as f32);
        } else {
            self.ui.data_mut(|d| d.remove::<(f64, f64)>(id));
        }
        let (fill, line) = match (enabled, held, response.hovered()) {
            (true, true, _) => (Color32::from_rgb(204, 228, 247), BLUE),
            (true, _, true) => (Color32::from_rgb(229, 241, 251), BLUE),
            _ => (Color32::from_gray(240), Color32::from_gray(171)),
        };
        let (c, up) = (rect.center(), by as f32);
        let painter = self.ui.painter();
        painter.rect(rect, 0.0, fill, Stroke::new(1.0, line), StrokeKind::Inside);
        let ink = if enabled { Color32::from_gray(64) } else { GREY };
        let points = vec![c + vec2(-3.0, 1.5 * up), c + vec2(0.0, -1.5 * up), c + vec2(3.0, 1.5 * up)];
        painter.add(Shape::convex_polygon(points, ink, Stroke::NONE));
        // Отпущенная кнопка отбирает фокус у поля ещё раз.
        (pushed, held || enabled && response.clicked())
    }

    /// Число со знаком: «+0.5».
    pub fn signed(&mut self, name: &str, rect: Rect, value: f32) -> Option<f32> {
        let text = format!("{:+.1}", value + 0.0);
        self.field(name, rect, &text, true).and_then(|t| self.read(&t))
    }

    /// Целое число; пустое поле — `None` внутри.
    pub fn whole(&mut self, name: &str, rect: Rect, value: Option<u32>) -> Option<Option<u32>> {
        let text = value.map(|v| v.to_string()).unwrap_or_default();
        if !self.mmd {
            return self.field(name, rect, &text, true).map(|t| t.trim().parse().ok());
        }
        // Границы MMD читает из полей, когда они понадобятся: набранное действует сразу.
        let live = std::mem::replace(&mut self.live, true);
        let typed = self.field(name, rect, &text, true);
        self.live = live;
        typed.map(|t| (!t.trim().is_empty()).then(|| atoi(&t).max(0) as u32))
    }

    /// Поле с текстом: возвращает введённое, когда ввод закончен.
    pub fn field(&mut self, name: &str, rect: Rect, value: &str, enabled: bool) -> Option<String> {
        let align = match (self.middle, self.framed) {
            (true, _) => Align2::CENTER_CENTER,
            (_, true) => Align2::LEFT_CENTER,
            _ => Align2::RIGHT_CENTER,
        };
        self.field_aligned(name, rect, value, enabled, align)
    }

    pub fn field_aligned(&mut self, name: &str, rect: Rect, value: &str, enabled: bool, align: Align2) -> Option<String> {
        let enabled = enabled && !self.locked;
        let id = own(self.ui.ctx(), ("поле", name));
        self.stop(enabled, rect, id, Take::Text);
        self.ui.painter().rect_filled(rect, 0.0, Color32::WHITE);
        if !self.framed && !self.boxed {
            // Поле утоплено: сверху и слева серая кромка.
            let (painter, edge) = (self.ui.painter(), Stroke::new(1.0, Color32::from_gray(160)));
            painter.hline(rect.x_range(), rect.top() + 0.5, edge);
            painter.vline(rect.left() + 0.5, rect.y_range(), edge);
        }
        if self.framed {
            let painter = self.ui.painter();
            painter.rect_stroke(rect, 2.0, Stroke::new(1.0, Color32::from_gray(225)), StrokeKind::Inside);
            let line = if self.ui.memory(|m| m.has_focus(id)) { Stroke::new(2.0, BLUE) } else { Stroke::new(1.0, Color32::from_gray(140)) };
            painter.hline(rect.x_range(), rect.bottom() - 0.5, line);
        }
        if self.boxed {
            let fill = if enabled { Color32::WHITE } else { Color32::from_gray(244) };
            let line = if self.ui.memory(|m| m.has_focus(id)) { BLUE } else { Color32::from_gray(171) };
            self.ui.painter().rect(rect, 0.0, fill, Stroke::new(1.0, line), StrokeKind::Inside);
        }
        let mut kept: Option<String> = self.ui.data(|d| d.get_temp(id));
        // Поле MMD, в котором ещё ничего не набрали, показывает то, что есть сейчас.
        let untouched = self.mmd && kept.is_some() && kept == self.ui.data(|d| d.get_temp::<String>(id.with("до правки")));
        if untouched {
            kept = Some(value.to_owned());
        }
        let mut text = kept.clone().unwrap_or_else(|| value.to_owned());
        let side: i8 = if self.framed {
            5
        } else if self.boxed {
            3
        } else {
            2
        };
        let edit = egui::TextEdit::singleline(&mut text)
            .id(id)
            .font(plain(11.5))
            .text_color(if enabled { Color32::BLACK } else { GREY })
            .align(align)
            .frame(egui::Frame::NONE.inner_margin(egui::Margin::symmetric(if self.boxed { side } else { 0 }, 0)))
            .interactive(enabled)
            .desired_width(rect.width() - 2.0 * f32::from(side))
            .min_size(rect.size() - vec2(2.0 * f32::from(side), 0.0));
        let edit = if self.mmd {
            edit.event_filter(egui::EventFilter { horizontal_arrows: true, vertical_arrows: true, tab: false, escape: true })
        } else {
            edit
        };
        let mut child = self.ui.new_child(egui::UiBuilder::new().max_rect(rect));
        child.set_clip_rect(rect.intersect(self.ui.clip_rect()));
        child.spacing_mut().interact_size.y = rect.height();
        let output = edit.show(&mut child);
        let response = output.response;
        response.widget_info(|| {
            let mut info = WidgetInfo::text_edit(enabled, value, &text, "");
            info.label = Some(name.to_owned());
            info
        });
        self.last = Some(response.response.clone());
        // Tab выделяет в поле всё, а щелчок в окнах прежнего редактора только ставит курсор.
        let clicked = self.ui.input(|i| i.pointer.primary_down() || i.pointer.primary_released());
        let entered = self.ui.data_mut(|d| {
            let here = d.get_temp::<Id>(entered()) == Some(id);
            if here {
                d.remove::<Id>(entered());
            }
            here
        });
        let whole = entered
            || if self.mmd {
                false
            } else if self.jumps {
                response.gained_focus() || clicked && (response.is_pointer_button_down_on() || response.clicked())
            } else {
                response.gained_focus() && !(self.boxed && clicked)
            };
        if whole {
            let mut state = output.state;
            let end = egui::text::CCursor::new(text.chars().count());
            state.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), end)));
            state.store(self.ui.ctx(), id);
        }
        if self.mmd && !self.live {
            return self.mmd_field(id, &response, text, kept.is_some(), value);
        }
        if response.lost_focus() {
            self.ui.data_mut(|d| d.remove::<String>(id));
            if self.by_enter {
                return self.ui.input(|i| i.key_pressed(egui::Key::Enter)).then_some(text);
            }
            if self.live {
                return (response.changed() && (self.again || text != value)).then_some(text);
            }
            let cancelled = self.ui.input(|i| i.key_pressed(egui::Key::Escape));
            return kept.filter(|t| !cancelled && t != value);
        }
        if response.has_focus() {
            self.editing = true;
            let live = self.live && !self.by_enter;
            self.typed |= !live && text != value;
            self.ui.data_mut(|d| {
                d.insert_temp(under_keys(), id);
                d.insert_temp(id, text.clone());
            });
            if live && response.changed() && (self.again || text != value) {
                return Some(text);
            }
        }
        None
    }

    /// Поле главного окна MMD: набранное отдаёт Enter или переход в другое такое поле, даже если число прежнее.
    /// Щёлкнули мимо полей — оно пропадает.
    fn mmd_field(&self, id: Id, response: &Response, text: String, kept: bool, value: &str) -> Option<String> {
        let (ctx, before) = (self.ui.ctx(), id.with("до правки"));
        let known = |id: Id| id.with("поле MMD");
        let pressed = ctx.input(|i| i.pointer.any_pressed());
        ctx.data_mut(|d| {
            d.insert_temp(known(id), true);
            // Новый щелчок: набранное до прошлого уже не понадобится.
            if pressed && d.get_temp::<(Id, String)>(left_field()).is_some_and(|left| left.0 == id) {
                d.remove::<(Id, String)>(left_field());
            }
        });
        if response.has_focus() {
            ctx.data_mut(|d| {
                d.insert_temp(under_keys(), id);
                if !kept || !response.changed() && d.get_temp::<String>(id) == d.get_temp::<String>(before) {
                    d.insert_temp(before, value.to_owned());
                }
                d.insert_temp(id, text);
            });
            return None;
        }
        if !kept {
            return None;
        }
        let next = ctx.memory(|m| m.focused());
        let enter = ctx.input(|i| i.key_pressed(egui::Key::Enter));
        if response.lost_focus() && next.is_none() && !enter {
            // Поле, в которое щёлкнули, ещё может нарисоваться позже этого.
            ctx.data_mut(|d| d.insert_temp(id, text));
            ctx.request_repaint();
            return None;
        }
        ctx.data_mut(|d| {
            d.remove::<String>(id);
            d.remove::<String>(before);
        });
        // В этом кадре ещё видно набранное.
        ctx.request_repaint();
        let moved = next.is_some_and(|next| ctx.data(|d| d.get_temp::<bool>(known(next))).is_some());
        if response.lost_focus() && (enter || moved) {
            return Some(text);
        }
        ctx.data_mut(|d| d.insert_temp(left_field(), (id, text)));
        None
    }

    /// Число, которое осталось в поле MMD, когда из него ушли последним щелчком.
    pub fn left_number(&self, name: &str) -> Option<f32> {
        let id = own(self.ui.ctx(), ("поле", name));
        let left = |d: &egui::util::IdTypeMap| d.get_temp::<(Id, String)>(left_field()).filter(|left| left.0 == id).map(|left| left.1);
        let text = self.ui.data(|d| d.get_temp::<String>(id).or_else(|| left(d)))?;
        self.read(&text)
    }

    /// Поставить курсор в поле и выделить в нём всё: следующая вставка заменит прежнее.
    pub fn enter_field(&self, field: &Response, text: &str) {
        let ctx = self.ui.ctx();
        let mut state = egui::TextEdit::load_state(ctx, field.id).unwrap_or_default();
        let end = egui::text::CCursor::new(text.chars().count());
        state.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), end)));
        state.store(ctx, field.id);
        field.request_focus();
    }

    /// Раскрывающийся список. Возвращает выбранную строку.
    pub fn combo(&mut self, name: &str, rect: Rect, items: &[String], chosen: Option<usize>, enabled: bool) -> Option<usize> {
        let enabled = enabled && !self.locked;
        let id = own(self.ui.ctx(), ("список", name));
        let response = self.ui.interact(rect, id, if enabled { Sense::click() } else { Sense::hover() });
        self.stop(enabled, rect, id, Take::Keys);
        let shown = chosen.and_then(|i| items.get(i)).map_or("", String::as_str);
        response.widget_info(|| {
            let mut info = WidgetInfo::labeled(Role::ComboBox, enabled, name);
            info.current_text_value = Some(shown.to_owned());
            info
        });
        let painter = self.ui.painter();
        let line = if response.hovered() && enabled { BLUE } else { Color32::from_gray(190) };
        painter.rect(rect, 0.0, Color32::from_gray(253), Stroke::new(1.0, line), StrokeKind::Inside);
        let tints = std::mem::take(&mut self.tints);
        let tint = |i: usize| tints.get(i).copied();
        let left = if tints.is_empty() { 4.0 } else { rect.height() + 1.0 };
        if let Some(color) = chosen.and_then(tint) {
            let side = rect.height() - 6.0;
            painter.rect_filled(Rect::from_min_size(rect.min + vec2(3.0, 3.0), vec2(side, side)), 0.0, color);
        }
        let inner = Rect::from_min_max(rect.min + vec2(left, 0.0), rect.max - vec2(18.0, 0.0));
        let clip = painter.with_clip_rect(inner.intersect(self.ui.clip_rect()));
        clip.text(inner.left_center(), Align2::LEFT_CENTER, shown, plain(11.5), if enabled { Color32::BLACK } else { GREY });
        let c = pos2(rect.right() - 11.0, rect.center().y);
        painter.add(Shape::line(
            vec![c + vec2(-4.0, -2.0), c + vec2(0.0, 2.0), c + vec2(4.0, -2.0)],
            Stroke::new(1.0, Color32::from_gray(80)),
        ));
        let mut picked = None;
        egui::Popup::menu(&response).gap(0.0).width(rect.width().max(90.0)).show(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                for (i, item) in items.iter().enumerate() {
                    let row = match tint(i) {
                        Some(color) => {
                            let row = ui.selectable_label(chosen == Some(i), format!("      {item}"));
                            let side = row.rect.height() - 2.0;
                            ui.painter().rect_filled(
                                Rect::from_min_size(row.rect.min + vec2(1.0, 1.0), vec2(side.min(14.0), side)),
                                0.0,
                                color,
                            );
                            row
                        }
                        None => ui.selectable_label(chosen == Some(i), item),
                    };
                    if chosen == Some(i) && response.clicked() {
                        row.scroll_to_me(Some(egui::Align::Center));
                    }
                    if row.clicked() {
                        picked = Some(i);
                    }
                }
            });
        });
        self.last = Some(response.clone());
        if response.clicked() {
            self.ui.data_mut(|d| d.insert_temp(under_keys(), id));
        }
        // Колесо и стрелки меняют строку, только если в список щёлкнули, как в Windows.
        let active = self.ui.data(|d| d.get_temp::<Id>(under_keys())) == Some(id);
        if enabled && active && picked.is_none() && !egui::Popup::is_any_open(self.ui.ctx()) {
            let mut step = 0.0;
            if response.hovered() {
                step = self.ui.input(|i| {
                    i.events.iter().map(|e| if let egui::Event::MouseWheel { delta, .. } = e { delta.y } else { 0.0 }).sum::<f32>()
                });
            }
            if self.ui.memory(|m| m.focused().is_none()) {
                step += self.ui.input_mut(|i| {
                    let hit = |i: &mut egui::InputState, key| i.count_and_consume_key(egui::Modifiers::NONE, key) as f32;
                    hit(i, egui::Key::ArrowUp) - hit(i, egui::Key::ArrowDown)
                });
            }
            let now = chosen.map_or(-1, |c| c as i64);
            let next = (now - step.signum() as i64 * i64::from(step != 0.0)).clamp(now.min(0), items.len().max(1) as i64 - 1);
            picked = (next != now && next >= 0 && !items.is_empty()).then_some(next as usize);
        }
        picked.filter(|i| Some(*i) != chosen)
    }

    pub fn check(&mut self, x: f32, y: f32, width: f32, text: &str, on: bool, enabled: bool) -> bool {
        let enabled = enabled && !self.locked;
        let rect = self.at(x, y, width, 14.0);
        let id = self.ui.scope_id().with(("галочка", rect.min.x.to_bits(), rect.min.y.to_bits()));
        let response = self.ui.interact(rect, id, if enabled { Sense::click() } else { Sense::hover() });
        response.widget_info(|| WidgetInfo::selected(Role::CheckBox, enabled, on, text));
        self.stop(enabled, rect, id, Take::Press);
        let mark = Rect::from_min_size(rect.min + vec2(0.0, 1.0), vec2(12.0, 12.0));
        self.tick(mark, on, enabled, response.hovered(), false);
        self.caption(x + 16.0, y, width - 16.0, text, enabled);
        self.last = Some(response.clone());
        response.clicked()
    }

    pub fn radio(&mut self, x: f32, y: f32, width: f32, text: &str, on: bool, enabled: bool) -> bool {
        let enabled = enabled && !self.locked;
        let rect = self.at(x, y, width, 14.0);
        let id = self.ui.scope_id().with(("выбор", rect.min.x.to_bits(), rect.min.y.to_bits()));
        let response = self.ui.interact(rect, id, if enabled { Sense::click() } else { Sense::hover() });
        response.widget_info(|| WidgetInfo::selected(Role::RadioButton, enabled, on, text));
        // Из переключателей Tab останавливается только на выбранном, а щелчок забирает любой.
        self.stop(enabled && on, rect, id, Take::Press);
        if enabled && !on {
            self.alive.push(rect);
        }
        self.tick(Rect::from_min_size(rect.min + vec2(0.0, 1.0), vec2(12.0, 12.0)), on, enabled, response.hovered(), true);
        self.caption(x + 16.0, y, width - 16.0, text, enabled);
        self.last = Some(response.clone());
        response.clicked()
    }

    /// Рамка с названием вокруг группы полей.
    pub fn group(&mut self, rect: Rect, title: &str) {
        let line = Rect::from_min_max(rect.min + vec2(0.0, 6.0), rect.max);
        let painter = self.ui.painter();
        painter.rect_stroke(line, 0.0, Stroke::new(1.0, Color32::from_gray(218)), StrokeKind::Inside);
        let text = painter.layout_no_wrap(title.to_owned(), (self.label)(title, 11.5), self.ink);
        let at = rect.min + vec2(9.0, 0.0);
        painter.rect_filled(Rect::from_min_size(at - vec2(2.0, 0.0), text.size() + vec2(4.0, 0.0)), 0.0, self.ui.visuals().panel_fill);
        painter.galley(at, text, self.ink);
    }

    /// В этот список щёлкали последним.
    pub fn in_list(&self, name: &str) -> bool {
        self.ui.data(|d| d.get_temp::<Id>(under_keys())) == Some(own(self.ui.ctx(), ("перечень", name)))
    }

    /// Список строк. Возвращает строку, которую выбрали мышью или стрелками, и зажатые клавиши.
    pub fn list(
        &mut self,
        name: &str,
        rect: Rect,
        rows: &Rows<'_>,
        menu: Option<&mut dyn FnMut(&mut Ui)>,
    ) -> Option<(usize, egui::Modifiers)> {
        let id = own(self.ui.ctx(), ("перечень", name));
        let active = under_keys();
        let (live, right) = (!std::mem::take(&mut self.dim), std::mem::take(&mut self.right));
        let (drag, bare) = (std::mem::take(&mut self.drag), std::mem::take(&mut self.bare));
        self.stop(live, rect, id, Take::Keys);
        self.ui.painter().rect(rect, 0.0, Color32::WHITE, Stroke::new(1.0, Color32::from_gray(130)), StrokeKind::Inside);
        let inner = rect.shrink(1.0);
        let mut picked = None;
        // Стрелки ходят по тому списку, в который щёлкнули последним, пока не печатают в поле.
        let free = self.ui.memory(|m| m.focused().is_none());
        if live && free && rows.count > 0 && self.ui.data(|d| d.get_temp::<Id>(active)) == Some(id) {
            let page = (inner.height() / ROW).floor().max(2.0) as i64 - 1;
            // С Shift стрелки тянут выбор за собой.
            let held = self.ui.input(|i| i.modifiers);
            let modifiers = if held.shift { egui::Modifiers::SHIFT } else { egui::Modifiers::NONE };
            let whole = rows.count as i64;
            let step = self.ui.input_mut(|i| {
                let ends = [(egui::Key::Home, -whole), (egui::Key::End, whole)];
                let keys = [(egui::Key::ArrowUp, -1), (egui::Key::ArrowDown, 1), (egui::Key::PageUp, -page), (egui::Key::PageDown, page)];
                keys.into_iter().chain(ends).map(|(key, by)| i.count_and_consume_key(egui::Modifiers::NONE, key) as i64 * by).sum::<i64>()
            });
            if step != 0 {
                let from = rows.main.map_or(if step > 0 { -1 } else { rows.count as i64 }, |m| m as i64);
                picked = Some(((from + step).clamp(0, rows.count as i64 - 1) as usize, modifiers));
            }
        }
        let place = id.with("прокрутка");
        let before: f32 = self.ui.data(|d| d.get_temp(place)).unwrap_or(0.0);
        let mut area = egui::ScrollArea::vertical().id_salt(id).auto_shrink(false);
        if let Some(main) = picked.map(|p| p.0).or(rows.main.filter(|_| rows.reveal)) {
            let top = main as f32 * ROW;
            area = area.vertical_scroll_offset(before.clamp((top + ROW - inner.height()).max(0.0), top));
        }
        let leading = id.with("ведение");
        let mut led = self.ui.data(|d| d.get_temp::<Led>(leading)).filter(|l| drag != Drag::Off && l.from.max(l.now) < rows.count);
        let was = led.map(|l| l.now);
        if let Some(led) = &mut led
            && let Some(offset) = self.lead(led, inner, before, rows.count)
        {
            area = area.vertical_scroll_offset(offset);
        }
        // Щелчок мимо строк отдаёт списку клавиши, а выбор не меняет: так делает список Windows.
        let blank = live.then(|| self.ui.interact(inner, id.with("пустое место"), Sense::CLICK));
        // Имена строк не зависят от того, что нарисовано раньше: иначе открытое у строки меню терялось бы.
        let mut child = self.ui.new_child(egui::UiBuilder::new().scope_id(id.with("строки")).max_rect(inner));
        child.set_clip_rect(inner.intersect(self.ui.clip_rect()));
        child.spacing_mut().item_spacing = egui::Vec2::ZERO;
        if !live {
            child.disable();
        }
        windows_bar(&mut child);
        let opens = |r: &Response| r.secondary_clicked() || egui::Popup::is_id_open(&r.ctx, r.id.with("popup"));
        let mut came = live
            && self.ui.data_mut(|d| {
                let here = d.get_temp::<Id>(active) == Some(id) && d.get_temp::<Id>(entered()) == Some(id);
                if here {
                    d.remove::<Id>(entered());
                }
                here
            });
        if blank.as_ref().is_some_and(Response::clicked) {
            self.ui.data_mut(|d| d.insert_temp(active, id));
            came = true;
        }
        let mut asked = blank.filter(|r| bare && opens(r));
        let chosen = |i: usize| match (led, drag) {
            (Some(led), Drag::Range(anchor)) => {
                let inside = led.span(anchor).contains(&i);
                // С Ctrl пройденное становится таким, какой стала нажатая строка, а прочее не меняется.
                if !led.keys.command || led.keys.shift { inside } else { (rows.chosen)(if inside { led.from } else { i }) != inside }
            }
            _ => (rows.chosen)(i),
        };
        let mut taken = None;
        let (mut doubled, mut pressed) = (None, false);
        let shown = area.show_rows(&mut child, ROW, rows.count, |ui, range| {
            for i in range {
                let (row, response) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::CLICK);
                let (text, on) = ((rows.text)(i), chosen(i));
                let ticked = rows.checks.map(|c| c(i));
                let (role, state) = ticked.map_or((Role::ListBoxOption, on), |ticked| (Role::CheckBox, ticked));
                // Пустую строку чтец с экрана называет её номером.
                let title = if text.is_empty() { i.to_string() } else { text.clone() };
                response.widget_info(|| WidgetInfo::selected(role, live, state, &title));
                if on {
                    ui.painter().rect_filled(row, 0.0, Color32::from_rgb(0, 120, 215));
                }
                let color = match (on, rows.marked.is_some_and(|m| m(i))) {
                    (true, _) => Color32::WHITE,
                    (_, true) => Color32::from_rgb(220, 0, 0),
                    _ => Color32::BLACK,
                };
                let left = if let Some(ticked) = ticked {
                    tick(
                        ui.painter(),
                        Rect::from_min_size(row.min + vec2(2.0, 1.0), vec2(12.0, 12.0)),
                        ticked,
                        true,
                        response.hovered(),
                        false,
                    );
                    17.0
                } else if let Some(colors) = rows.colors {
                    boxes(ui.painter(), row, colors(i))
                } else {
                    2.0
                };
                ui.painter().text(row.left_center() + vec2(left, 0.0), Align2::LEFT_CENTER, text, plain(11.5), color);
                let held = ui.input(|i| i.modifiers);
                let takes = match right {
                    Right::Join => true,
                    Right::Alone => !held.command && !held.shift,
                    Right::Keep => false,
                };
                if response.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_pressed()) {
                    taken = Some(Led { from: i, now: i, keys: held, next: 0.0, told: false });
                }
                if response.clicked() || response.secondary_clicked() && !on && takes {
                    let modifiers = match (response.clicked(), rows.many && right == Right::Join) {
                        (true, _) => held,
                        (_, true) => egui::Modifiers::COMMAND,
                        _ => egui::Modifiers::NONE,
                    };
                    picked = Some((i, modifiers));
                    pressed = response.clicked();
                    ui.data_mut(|d| d.insert_temp(active, id));
                }
                if response.double_clicked() {
                    doubled = Some(i);
                }
                if opens(&response) {
                    asked = Some(response);
                }
            }
        });
        self.dragged = None;
        if let Some(led) = &mut led
            && !pressed
        {
            let released = self.ui.input(|i| i.pointer.primary_released());
            let moved = drag == Drag::Line && was != Some(led.now) && (led.keys.shift || !led.keys.command);
            if moved || released && !led.told {
                let to = if moved || drag != Drag::Line { led.now } else { led.from };
                picked = Some((to, led.keys));
                self.dragged = (drag != Drag::Line && !led.keys.shift && led.from != to).then_some(led.from);
                led.told = true;
                self.ui.data_mut(|d| d.insert_temp(active, id));
            }
        }
        let down = self.ui.input(|i| i.pointer.primary_down());
        self.ui.data_mut(|d| match taken.filter(|_| drag != Drag::Off).or(led).filter(|_| down && live) {
            Some(led) => drop(d.insert_temp(leading, led)),
            None => d.remove::<Led>(leading),
        });
        (self.doubled, self.pressed) = (doubled, pressed);
        self.taken = came || picked.is_some();
        self.ui.data_mut(|d| d.insert_temp(place, shown.state.clamped_offset().y));
        if let (Some(menu), Some(response)) = (menu, asked) {
            egui::Popup::context_menu(&response).show(menu);
        }
        picked
    }

    /// Куда довели мышь по строкам списка на месте `inner`, прокрученного на `offset`. За краем список
    /// прокручивается сам: возвращает, докуда.
    fn lead(&self, led: &mut Led, inner: Rect, offset: f32, count: usize) -> Option<f32> {
        let (down, at, time) = self.ui.input(|i| (i.pointer.primary_down(), i.pointer.latest_pos(), i.time));
        let at = at.filter(|_| down)?.y;
        let row = |y: f32| ((y / ROW).max(0.0) as usize).min(count - 1);
        let side = f32::from(i8::from(at > inner.bottom()) - i8::from(at < inner.top()));
        if side == 0.0 {
            led.now = row(at - inner.top() + offset);
            return None;
        }
        let due = time >= led.next;
        if due {
            led.next = time + REPEAT.1;
        }
        self.ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64((led.next - time).max(0.0)));
        let room = (count as f32 * ROW - inner.height()).max(0.0);
        let offset = if due { (offset + side * ROW).clamp(0.0, room) } else { offset };
        led.now = row(if side < 0.0 { offset } else { offset + inner.height() - 1.0 });
        due.then_some(offset)
    }

    /// Нарисовать галочку или кружок, который сам на щелчок не отвечает.
    pub fn tick(&self, mark: Rect, on: bool, enabled: bool, hot: bool, round: bool) {
        tick(self.ui.painter(), mark, on, enabled, hot, round);
    }
}

/// За что взяли полосу прокрутки.
#[derive(Clone, Copy, PartialEq)]
enum Part {
    Arrow(f32),
    Track(f32),
    /// Где нажали и сколько от начала бегунка.
    Thumb {
        from: f32,
        grab: f32,
    },
}

#[derive(Clone, Copy)]
struct Hold {
    part: Part,
    /// Когда сделать следующий шаг.
    next: f64,
    /// Бегунок уже повели.
    led: bool,
    /// Число уже менялось.
    moved: bool,
}

/// Через сколько секунд шаг полосы прокрутки повторяется в первый раз и потом.
const REPEAT: (f64, f64) = (0.4, 0.05);

/// Галочка или кружок выбора.
fn tick(painter: &egui::Painter, mark: Rect, on: bool, enabled: bool, hot: bool, round: bool) {
    let fill = match (on, enabled) {
        (true, true) => BLUE,
        (_, false) => Color32::from_gray(200),
        _ => Color32::from_gray(250),
    };
    let line = Stroke::new(1.0, if on || hot && enabled { BLUE } else { Color32::from_gray(140) });
    if round {
        painter.circle(mark.center(), 6.0, fill, line);
        if on {
            painter.circle_filled(mark.center(), 2.5, Color32::WHITE);
        }
    } else {
        painter.rect(mark, 2.0, fill, line, StrokeKind::Inside);
        if on {
            let c = mark.center();
            let tick = vec![c + vec2(-3.0, 0.0), c + vec2(-1.0, 2.5), c + vec2(3.5, -2.5)];
            painter.add(Shape::line(tick, Stroke::new(1.5, Color32::WHITE)));
        }
    }
}

/// Дорожка ползунка на экране.
struct Groove {
    /// Где ползунок в самом начале и куда он оттуда едет.
    start: Pos2,
    way: egui::Vec2,
    /// Какую долю дорожки занимает половина бегунка.
    half: f32,
}

impl Groove {
    /// Доля дорожки под указателем; за её краями — меньше нуля и больше единицы.
    fn share(&self, at: Pos2) -> f32 {
        (at - self.start).dot(self.way) / self.way.length_sq()
    }
}

impl<C> Classic<'_, C> {
    /// Ползунок, который встаёт под указатель. Возвращает отклик и новое значение, пока его тянут.
    pub fn slider(
        &mut self,
        name: &str,
        rect: Rect,
        value: f32,
        (low, high): (f32, f32),
        ticks: usize,
        enabled: bool,
    ) -> (Response, Option<f32>) {
        let enabled = enabled && !self.locked;
        let (response, groove) = self.groove(name, rect, value, (low, high), ticks, enabled);
        let moved = (enabled && (response.dragged() || response.clicked()))
            .then(|| response.interact_pointer_pos())
            .flatten()
            .map(|p| low + (high - low) * groove.share(p).clamp(0.0, 1.0));
        (response, moved)
    }

    /// Остановка Tab на ползунке `name`, который только что нарисовали. Возвращает, на сколько делений его
    /// сдвинули клавишами: стрелки — на одно, PageUp и PageDown — на пять, Home и End — до края.
    pub fn slider_keys(&mut self, name: &str, rect: Rect, steps: i32, enabled: bool) -> i32 {
        let id = own(self.ui.ctx(), ("ползунок", name));
        let enabled = enabled && !self.locked;
        self.stop(enabled, rect, id, Take::Keys);
        if !enabled {
            return 0;
        }
        if self.ui.ctx().read_response(id).is_some_and(|r| r.is_pointer_button_down_on()) {
            self.ui.data_mut(|d| d.insert_temp(under_keys(), id));
        }
        if under(self.ui.ctx()) != Some(id) || self.ui.memory(|m| m.focused().is_some()) {
            return 0;
        }
        use egui::Key;
        let keys = [
            (Key::ArrowLeft, -1),
            (Key::ArrowUp, -1),
            (Key::ArrowRight, 1),
            (Key::ArrowDown, 1),
            (Key::PageUp, -5),
            (Key::PageDown, 5),
            (Key::Home, -steps),
            (Key::End, steps),
        ];
        self.ui.input_mut(|i| keys.into_iter().map(|(key, by)| i.count_and_consume_key(egui::Modifiers::NONE, key) as i32 * by).sum())
    }

    /// Ползунок Windows с целыми делениями. Щелчок по дорожке сдвигает его на пятую часть к указателю, и если
    /// держать кнопку, шаг повторяется; взятый бегунок едет за мышью, не прыгая под неё серединой.
    pub fn trackbar(&mut self, name: &str, rect: Rect, value: i32, (low, high): (i32, i32), ticks: usize, enabled: bool) -> Option<i32> {
        let enabled = enabled && !self.locked;
        let (response, groove) = self.groove(name, rect, value as f32, (low as f32, high as f32), ticks, enabled);
        self.begun = false;
        let id = response.id;
        let Some(at) = response.interact_pointer_pos().filter(|_| enabled && response.is_pointer_button_down_on()) else {
            self.ui.data_mut(|d| d.remove::<Hold>(id));
            return None;
        };
        let now = value.clamp(low, high);
        let (at, spot) = (groove.share(at), (now - low) as f32 / (high - low) as f32);
        let (pressed, time) = self.ui.input(|i| (i.pointer.primary_pressed(), i.time));
        let part = match at - spot {
            off if off.abs() <= groove.half => Part::Thumb { from: at, grab: off },
            off => Part::Track(off.signum()),
        };
        let mut held =
            if pressed { Hold { part, next: time, led: false, moved: false } } else { self.ui.data(|d| d.get_temp::<Hold>(id))? };
        let wanted = match held.part {
            Part::Thumb { from, grab } => {
                held.led |= at != from;
                held.led.then(|| low + ((at - grab).clamp(0.0, 1.0) * (high - low) as f32).round() as i32)
            }
            Part::Arrow(sign) | Part::Track(sign) => {
                let due = time >= held.next;
                if due {
                    held.next = time + if pressed { REPEAT.0 } else { REPEAT.1 };
                }
                self.ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64((held.next - time).max(0.0)));
                (due && part == held.part).then(|| (now + sign as i32 * ((high - low) / 5)).clamp(low, high))
            }
        };
        let moved = wanted.filter(|v| *v != now);
        self.begun = moved.is_some() && !held.moved;
        held.moved |= moved.is_some();
        self.ui.data_mut(|d| d.insert_temp(id, held));
        moved
    }

    /// Нарисовать ползунок.
    fn groove(&mut self, name: &str, rect: Rect, value: f32, (low, high): (f32, f32), ticks: usize, enabled: bool) -> (Response, Groove) {
        let id = own(self.ui.ctx(), ("ползунок", name));
        let upright = rect.height() > rect.width();
        let response = self.ui.interact(rect, id, if enabled { Sense::click_and_drag() } else { Sense::hover() });
        response.widget_info(|| WidgetInfo::slider(enabled, f64::from(value), name));
        if enabled {
            self.alive.push(rect);
        }
        // У низких ползунков указатель меньше, а дорожка короче.
        let small = !upright && rect.height() <= 20.0;
        let (edge, wide, tall) = if small { (7.0, 3.5, 12.0) } else { (4.0, 5.0, 17.0) };
        let inset = edge + wide + if small { 0.0 } else { 1.0 };
        let (track, length) = if upright {
            (Rect::from_center_size(rect.center() - vec2(2.0, 0.0), vec2(4.0, rect.height() - 8.0)), rect.height() - 20.0)
        } else {
            (Rect::from_min_size(rect.left_top() + vec2(edge, 8.0), vec2(rect.width() - 2.0 * edge, 4.0)), rect.width() - 2.0 * inset)
        };
        let painter = self.ui.painter();
        painter.rect(track, 0.0, Color32::from_rgb(231, 234, 234), Stroke::new(1.0, Color32::from_gray(214)), StrokeKind::Inside);
        let spot = |t: f32| {
            if upright {
                pos2(track.center().x, rect.bottom() - 10.0 - length * t)
            } else {
                pos2(rect.left() + inset + length * t, track.center().y)
            }
        };
        for i in 0..ticks {
            let at = spot(i as f32 / (ticks.max(2) - 1) as f32);
            let (a, b) =
                if upright { (vec2(10.0, 0.0), vec2(13.0, 0.0)) } else { (vec2(0.0, tall * 0.75 - 1.0), vec2(0.0, tall * 0.75 + 2.0)) };
            painter.line_segment([at + a, at + b], Stroke::new(1.0, Color32::from_gray(200)));
        }
        let t = ((value - low) / (high - low)).clamp(0.0, 1.0);
        let c = spot(t);
        let hot = response.hovered() || response.dragged();
        let fill = match (enabled, hot) {
            (false, _) => Color32::from_gray(190),
            (_, true) => Color32::from_gray(23),
            _ => Color32::from_rgb(0, 120, 215),
        };
        if upright {
            // Остриё смотрит на деления.
            let (l, r) = (c.x - 5.0, c.x + 4.0);
            let shape = vec![pos2(l, c.y - 4.0), pos2(r, c.y - 4.0), pos2(r + 4.0, c.y), pos2(r, c.y + 4.0), pos2(l, c.y + 4.0)];
            painter.add(Shape::convex_polygon(shape, fill, Stroke::NONE));
        } else {
            // Указатель с остриём вниз.
            let (l, r, top) = (c.x - wide, c.x + wide, c.y - if small { 5.0 } else { 8.0 });
            let neck = top + tall - wide;
            let shape = vec![pos2(l, top), pos2(r, top), pos2(r, neck), pos2(c.x, top + tall), pos2(l, neck)];
            painter.add(Shape::convex_polygon(shape, fill, Stroke::NONE));
        }
        let start = spot(0.0);
        (response, Groove { start, way: spot(1.0) - start, half: if upright { 4.0 } else { wide } / length })
    }

    /// Полоса прокрутки Windows: `span` — видно, `total` — всего. Возвращает новое начало. Стрелка сдвигает
    /// на строку, щелчок мимо бегунка — на страницу; если держать кнопку, шаг повторяется.
    pub fn scrollbar(&mut self, name: &str, rect: Rect, first: f32, span: f32, total: f32) -> Option<f32> {
        let id = own(self.ui.ctx(), ("прокрутка", name));
        let upright = rect.height() > rect.width();
        let response = self.ui.interact(rect, id, Sense::CLICK | Sense::DRAG);
        self.alive.push(rect);
        self.ui.painter().rect_filled(rect, 0.0, Color32::from_gray(240));
        let length = if upright { rect.height() } else { rect.width() };
        let total = total.max(span);
        let thumb = (length * span / total.max(1e-3)).max(18.0).min(length);
        let room = (total - span).max(0.0);
        let start = if room > 0.0 { (first / room).clamp(0.0, 1.0) * (length - thumb) } else { 0.0 };
        let wide = response.hovered() || response.dragged();
        let half = if wide { 3.0 } else { 1.0 };
        // Под указателем, как в Windows 11, видны стрелки: щелчок по ним сдвигает на одну строку.
        let along = |p: Pos2| if upright { p.y - rect.top() } else { p.x - rect.left() };
        if wide && length > 60.0 {
            for (at, sign) in [(6.0, -1.0), (length - 6.0, 1.0)] {
                let c = if upright { pos2(rect.center().x, rect.top() + at) } else { pos2(rect.left() + at, rect.center().y) };
                let (tip, side) = if upright { (vec2(0.0, 2.5 * sign), vec2(3.5, 0.0)) } else { (vec2(2.5 * sign, 0.0), vec2(0.0, 3.5)) };
                let shape = vec![c + tip, c - tip + side, c - tip - side];
                self.ui.painter().add(Shape::convex_polygon(shape, Color32::from_gray(133), Stroke::NONE));
            }
        }
        let bar = if upright {
            Rect::from_min_size(pos2(rect.center().x - half, rect.top() + start), vec2(half * 2.0, thumb))
        } else {
            Rect::from_min_size(pos2(rect.left() + start, rect.center().y - half), vec2(thumb, half * 2.0))
        };
        self.ui.painter().rect_filled(bar.shrink2(if upright { vec2(0.0, 2.0) } else { vec2(2.0, 0.0) }), half, Color32::from_gray(133));
        let at = along(response.interact_pointer_pos().filter(|_| response.is_pointer_button_down_on())?);
        let (pressed, now) = self.ui.input(|i| (i.pointer.primary_pressed(), i.time));
        let part = match at {
            _ if length > 60.0 && at < 12.0 => Part::Arrow(-1.0),
            _ if length > 60.0 && at > length - 12.0 => Part::Arrow(1.0),
            _ if at < start => Part::Track(-1.0),
            _ if at >= start + thumb => Part::Track(1.0),
            _ => Part::Thumb { from: at, grab: at - start },
        };
        let held = if pressed { Hold { part, next: now, led: false, moved: false } } else { self.ui.data(|d| d.get_temp::<Hold>(id))? };
        let (mut next, mut led) = (held.next, held.led);
        let moved = match held.part {
            // Пока бегунок только взяли, он стоит.
            Part::Thumb { from, grab } => {
                led |= at != from;
                (led && room > 0.0 && length > thumb).then(|| ((at - grab) / (length - thumb)).clamp(0.0, 1.0) * room)
            }
            // Шаг повторяется, пока указатель остаётся там, где нажали.
            Part::Arrow(sign) | Part::Track(sign) => {
                let due = now >= next;
                if due {
                    next = now + if pressed { REPEAT.0 } else { REPEAT.1 };
                }
                self.ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64((next - now).max(0.0)));
                let step = if matches!(held.part, Part::Arrow(_)) { sign } else { sign * span };
                (due && part == held.part).then(|| (first + step).max(0.0))
            }
        };
        self.ui.data_mut(|d| d.insert_temp(id, Hold { next, led, ..held }));
        moved
    }
}
