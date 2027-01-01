//! Окно программы. В новом виде оно плавает внутри главного, а в прежнем это
//! отдельное окно системы, как у PMX Editor: главное там слишком мало для других.

use egui::{self, Id, Pos2, Vec2, ViewportBuilder, ViewportCommand, ViewportId, pos2, vec2};
use std::collections::HashMap;

/// Отдельные окна этого кадра.
#[derive(Clone, Default)]
struct Shown(Vec<ViewportId>);

/// Где стоят отдельные окна. Закрытое окно помнит своё место, как спрятанная форма.
#[derive(Clone, Default)]
struct Places(HashMap<ViewportId, Place>);

#[derive(Clone, Copy)]
struct Place {
    /// Куда окно просили встать и где оно на самом деле.
    asked: Pos2,
    seen: Pos2,
    /// За каким окном едет.
    owner: Option<ViewportId>,
    closed: bool,
    /// Открылось только что.
    fresh: bool,
}

/// Окно, за которым едут другие: где стояло и что велено.
#[derive(Clone, Copy)]
struct Leader {
    at: Pos2,
    rules: Rules,
    /// Сколько кадров ещё ждать, пока окно встанет туда, куда его поставила программа: дочерние уже сдвинуты.
    due: u8,
}

#[derive(Clone, Default)]
struct Leaders(HashMap<ViewportId, Leader>);

/// Номера открытых окон у Windows.
#[derive(Clone, Default)]
struct Handles(HashMap<ViewportId, isize>);

/// Номер окна у Windows, если она его уже показала.
fn handle(ctx: &egui::Context, id: ViewportId) -> Option<isize> {
    if id == ViewportId::ROOT {
        return crate::native::main();
    }
    ctx.data(|d| d.get_temp::<Handles>(key("номера"))?.0.get(&id).copied()).filter(|w| crate::native::is_open(*w))
}

/// Меню «Управление дочерним окном».
#[derive(Clone, Copy, Default)]
pub struct Rules {
    pub follow: bool,
    /// Не выпускать за край экрана.
    pub inside: bool,
    /// Окно, открытое с зажатой правой кнопкой, притягивает указатель.
    pub cursor: bool,
}

/// Мышь на экране: где она, зажаты ли Shift и правая кнопка.
#[derive(Clone, Copy, Default)]
struct Hand {
    at: Pos2,
    shift: bool,
    right: bool,
}

fn key(what: &str) -> Id {
    Id::unique(("отдельные окна", what))
}

/// Сказать окнам этого кадра, отдельные ли они. Не показанные в прошлом кадре считаются закрытыми.
pub fn begin(ctx: &egui::Context, apart: bool) {
    ctx.data_mut(|d| {
        d.insert_temp(key("режим"), apart);
        let shown = std::mem::take(d.get_temp_mut_or_default::<Shown>(key("список"))).0;
        for (id, place) in &mut d.get_temp_mut_or_default::<Places>(key("места")).0 {
            place.closed = !shown.contains(id);
        }
        d.get_temp_mut_or_default::<Leaders>(key("ведущие")).0.retain(|id, _| *id == ViewportId::ROOT || shown.contains(id));
    });
}

/// За каким окном едут окна, показанные дальше: `None` — ни за каким.
pub fn owned(ctx: &egui::Context, by: Option<ViewportId>) {
    ctx.data_mut(|d| d.insert_temp(key("хозяин"), by));
}

/// Окно ведёт за собой свои дочерние. Зовётся изнутри этого окна.
pub fn lead(ctx: &egui::Context, rules: Rules) {
    if !is_apart(ctx) {
        return;
    }
    point(ctx);
    let id = ctx.viewport_id();
    let Some((at, shift, screen)) = ctx.input(|i| i.viewport().outer_rect.map(|r| (r.min, i.modifiers.shift, i.viewport().monitor_size)))
    else {
        return;
    };
    let by = ctx.data_mut(|d| {
        let leaders = &mut d.get_temp_mut_or_default::<Leaders>(key("ведущие")).0;
        let leader = leaders.entry(id).or_insert(Leader { at, rules, due: 0 });
        leader.rules = rules;
        if leader.due > 0 && (at - leader.at).length() > 1.0 {
            leader.due -= 1;
            return None;
        }
        let by = at - leader.at;
        let placed = std::mem::take(&mut leader.due) > 0;
        leader.at = at;
        (!placed && by != Vec2::ZERO && rules.follow && !shift).then_some(by)
    });
    if let Some(by) = by {
        pull(ctx, id, by, screen.filter(|_| rules.inside));
    }
}

/// Сдвинуть дочерние окна вслед за ведущим.
fn pull(ctx: &egui::Context, leader: ViewportId, by: Vec2, screen: Option<Vec2>) {
    let places = ctx.data(|d| d.get_temp::<Places>(key("места"))).unwrap_or_default().0;
    for (child, place) in places.into_iter().filter(|(_, place)| place.owner == Some(leader)) {
        if place.closed {
            // Спрятанное окно сдвинется, когда его откроют.
            ctx.data_mut(|d| {
                if let Some(place) = d.get_temp_mut_or_default::<Places>(key("места")).0.get_mut(&child) {
                    place.seen += by;
                }
            });
        } else {
            shift_window(ctx, child, by, screen);
        }
    }
}

/// Запомнить, где на экране мышь.
fn point(ctx: &egui::Context) {
    let hand = ctx.input(|i| {
        let frame = i.viewport().inner_rect?;
        Some(Hand { at: frame.min + i.pointer.latest_pos()?.to_vec2(), shift: i.modifiers.shift, right: i.pointer.secondary_down() })
    });
    if let Some(hand) = hand {
        ctx.data_mut(|d| d.insert_temp(key("мышь"), hand));
    }
}

/// Место отдельного окна для `ViewportBuilder`. `first` — где ему встать в первый раз.
pub fn place(ctx: &egui::Context, id: ViewportId, first: impl FnOnce() -> Pos2) -> Pos2 {
    // Своё место окно узнаёт у того же `ctx`: под его замком программа ждала бы саму себя.
    let known = ctx.data(|d| d.get_temp::<Places>(key("места"))).and_then(|p| p.0.get(&id).copied());
    let at = known.map_or_else(first, |k| k.asked);
    ctx.data_mut(|d| {
        let owner: Option<ViewportId> = d.get_temp(key("хозяин")).flatten();
        let hand: Hand = d.get_temp(key("мышь")).unwrap_or_default();
        let rules = owner.and_then(|o| d.get_temp::<Leaders>(key("ведущие"))?.0.get(&o).map(|l| l.rules)).unwrap_or_default();
        d.get_temp_mut_or_default::<Shown>(key("список")).0.push(id);
        let places = &mut d.get_temp_mut_or_default::<Places>(key("места")).0;
        let mut place = known.unwrap_or(Place { asked: at, seen: at, owner, closed: true, fresh: true });
        place.owner = owner;
        place.fresh = place.closed;
        if std::mem::take(&mut place.closed) {
            if rules.follow && hand.shift {
                place.seen = hand.at;
            }
            place.asked = place.seen;
        }
        places.insert(id, place);
        place.asked
    })
}

/// Где отдельное окно стоит или встанет, когда его откроют.
pub fn spot(ctx: &egui::Context, id: ViewportId) -> Option<Pos2> {
    ctx.data(|d| d.get_temp::<Places>(key("места")))?.0.get(&id).map(|place| place.seen)
}

/// Где главное окно. Свёрнутое своего места не знает, и тогда это последнее известное.
pub fn root(ctx: &egui::Context) -> Option<Pos2> {
    let now = ctx.input(|i| i.raw.viewports.get(&ViewportId::ROOT)?.outer_rect).map(|r| r.min);
    let leader = ctx.data(|d| d.get_temp::<Leaders>(key("ведущие"))).and_then(|l| l.0.get(&ViewportId::ROOT).copied());
    leader.filter(|l| l.due > 0 || now.is_none()).map(|l| l.at).or(now)
}

/// Дочерние окна едут за ведущим сразу: им самим могут тут же назначить места.
fn carry(ctx: &egui::Context, id: ViewportId, at: Pos2) {
    let by = ctx.data_mut(|d| {
        let leader = d.get_temp_mut_or_default::<Leaders>(key("ведущие")).0.get_mut(&id)?;
        let by = at - leader.at;
        (leader.at, leader.due) = (at, 30);
        (leader.rules.follow && by != Vec2::ZERO).then_some(by)
    });
    if let Some(by) = by {
        pull(ctx, id, by, None);
    }
}

/// Поставить отдельное окно сюда; закрытое встанет, когда его откроют.
pub fn put(ctx: &egui::Context, id: ViewportId, at: Pos2) {
    carry(ctx, id, at);
    if id == ViewportId::ROOT {
        return ctx.send_viewport_cmd_to(id, ViewportCommand::OuterPosition(at));
    }
    let open = ctx.data_mut(|d| {
        let places = &mut d.get_temp_mut_or_default::<Places>(key("места")).0;
        let place = places.entry(id).or_insert(Place { asked: at, seen: at, owner: None, closed: true, fresh: true });
        place.seen = at;
        !place.closed
    });
    if open {
        ctx.send_viewport_cmd_to(id, ViewportCommand::OuterPosition(at));
    }
}

/// Запомнить настоящее место окна. Зовётся изнутри него каждый кадр.
pub fn settle(ctx: &egui::Context) {
    point(ctx);
    let id = ctx.viewport_id();
    if is_apart(ctx)
        && handle(ctx, id).is_none()
        && let Some(window) = ctx.input(|i| i.viewport().title.clone()).and_then(|title| crate::native::meet(&title))
    {
        ctx.data_mut(|d| d.get_temp_mut_or_default::<Handles>(key("номера")).0.insert(id, window));
        // egui помнит, что уже отдал тему окну с этим именем, а окно у Windows новое.
        let theme = match ctx.options(|o| o.theme_preference) {
            egui::ThemePreference::System => egui::SystemTheme::SystemDefault,
            egui::ThemePreference::Dark => egui::SystemTheme::Dark,
            egui::ThemePreference::Light => egui::SystemTheme::Light,
        };
        ctx.send_viewport_cmd(ViewportCommand::SetTheme(theme));
        ctx.data_mut(|d| d.insert_temp(key("заголовок").with(id), 3u8));
    }
    repaint_title(ctx, id);
    let at = ctx.input(|i| i.viewport().outer_rect.map(|r| r.min));
    let pull = ctx.data_mut(|d| {
        let hand: Hand = d.get_temp(key("мышь")).unwrap_or_default();
        let leaders = d.get_temp::<Leaders>(key("ведущие")).unwrap_or_default().0;
        let place = d.get_temp_mut_or_default::<Places>(key("места")).0.get_mut(&id)?;
        if let Some(at) = at {
            place.seen = at;
        }
        let rules = leaders.get(&place.owner?)?.rules;
        (place.fresh && rules.cursor && hand.right).then_some(())
    });
    // Окно, которое показывают без `Window`, забирает хозяина здесь.
    let owner = ctx.data(|d| d.get_temp::<Places>(key("места"))).and_then(|p| p.0.get(&id)?.owner);
    if let (Some(window), Some(owner)) = (handle(ctx, id), owner.and_then(|o| handle(ctx, o))) {
        crate::native::belong(window, Some(owner));
    }
    if pull.is_some() {
        ctx.send_viewport_cmd(ViewportCommand::CursorPosition(pos2(12.0, -20.0)));
    }
}

/// Новое окно рисует заголовок цветом Windows и меняет его на свой, только если попросить, когда оно уже видно.
fn repaint_title(ctx: &egui::Context, id: ViewportId) {
    let left = ctx.data_mut(|d| {
        let left = d.get_temp_mut_or_default::<u8>(key("заголовок").with(id));
        std::mem::replace(left, left.saturating_sub(1))
    });
    if left == 1
        && let Some(window) = handle(ctx, id)
    {
        crate::native::repaint_title(window);
    }
    if left > 0 {
        ctx.request_repaint();
    }
}

/// Закрыть это окно от мыши, пока `on`: ответа ждёт другое.
pub fn hold(ctx: &egui::Context, on: bool) {
    if on && is_apart(ctx) {
        let whole = ctx.content_rect();
        let area = egui::Area::new(Id::unique("ждёт ответа")).order(egui::Order::Foreground).fixed_pos(whole.min);
        area.show(ctx, |ui| ui.allocate_rect(whole, egui::Sense::click_and_drag()));
    }
}

/// Окно закрыли, не показав ему этого: в следующий раз его размер измеряется заново.
pub fn forget(ctx: &egui::Context, id: Id) {
    ctx.data_mut(|d| d.remove::<Memory>(id.with("отдельное окно")));
}

pub fn is_apart(ctx: &egui::Context) -> bool {
    !ctx.embed_viewports() && ctx.data(|d| d.get_temp(key("режим"))).unwrap_or(false)
}

/// Что помнит отдельное окно, пока открыто.
#[derive(Clone, Copy)]
struct Memory {
    /// Размер содержимого; пока он не измерен, окно не показано.
    size: Option<Vec2>,
    /// Размер, до которого окно растянули.
    real: Option<Vec2>,
    /// Окно уже встало на своё место.
    settled: bool,
}

#[must_use]
pub struct Window<'a> {
    title: String,
    id: Option<Id>,
    open: Option<&'a mut bool>,
    resizable: bool,
    collapsible: bool,
    place: egui::Pos2,
    width: Option<f32>,
    height: Option<f32>,
    fixed: Option<Vec2>,
    least: Option<Vec2>,
    /// Растягивается только в ширину.
    low: bool,
    most: Option<f32>,
    frame: Option<egui::Frame>,
    wanted: Option<Vec2>,
    dialog: bool,
    over: Option<ViewportId>,
    at_pointer: bool,
}

impl<'a> Window<'a> {
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            id: None,
            open: None,
            resizable: true,
            collapsible: false,
            place: pos2(420.0, 110.0),
            width: None,
            height: None,
            fixed: None,
            least: None,
            low: false,
            most: None,
            frame: None,
            wanted: None,
            dialog: false,
            over: None,
            at_pointer: false,
        }
    }

    /// Диалог Windows: встаёт посередине экрана и всегда выше главного окна.
    pub fn dialog(mut self) -> Self {
        self.dialog = true;
        self
    }

    /// Каждый раз открывается посередине этого окна.
    pub fn over(mut self, owner: ViewportId) -> Self {
        self.over = Some(owner);
        self
    }

    /// В этом кадре окно встаёт углом к указателю мыши.
    pub fn at_pointer(mut self, now: bool) -> Self {
        self.at_pointer = now;
        self
    }

    pub fn id(mut self, id: Id) -> Self {
        self.id = Some(id);
        self
    }

    pub fn open(mut self, open: &'a mut bool) -> Self {
        self.open = Some(open);
        self
    }

    pub fn resizable(mut self, on: bool) -> Self {
        self.resizable = on;
        self
    }

    pub fn collapsible(mut self, on: bool) -> Self {
        self.collapsible = on;
        self
    }

    pub fn default_pos(mut self, place: impl Into<egui::Pos2>) -> Self {
        self.place = place.into();
        self
    }

    pub fn default_width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }

    pub fn default_size(mut self, size: impl Into<Vec2>) -> Self {
        let size = size.into();
        (self.width, self.height) = (Some(size.x), Some(size.y));
        self
    }

    pub fn fixed_size(mut self, size: impl Into<Vec2>) -> Self {
        self.fixed = Some(size.into());
        self.resizable = false;
        self
    }

    /// Меньше этого отдельное окно не сжать.
    pub fn least(mut self, size: Vec2) -> Self {
        self.least = Some(size);
        self
    }

    /// Тянуть только в ширину: высота остаётся той, что задана в `least`.
    pub fn low(mut self) -> Self {
        self.low = true;
        self
    }

    /// Шире этого окно не растянуть.
    pub fn most(mut self, width: Option<f32>) -> Self {
        self.most = width;
        self
    }

    /// Размер, который растягиваемое окно принимает сейчас же.
    pub fn wanted(mut self, size: Option<Vec2>) -> Self {
        self.wanted = size;
        self
    }

    pub fn frame(mut self, frame: egui::Frame) -> Self {
        self.frame = Some(frame);
        self
    }

    pub fn show<R>(self, ctx: &egui::Context, draw: impl FnOnce(&mut egui::Ui) -> R) -> Option<R> {
        if is_apart(ctx) { self.show_apart(ctx, draw) } else { self.show_inside(ctx, draw) }
    }

    fn show_inside<R>(self, ctx: &egui::Context, draw: impl FnOnce(&mut egui::Ui) -> R) -> Option<R> {
        let id = self.id.unwrap_or_else(|| crate::classic::own(ctx, &self.title));
        let mut window = egui::Window::new(self.title)
            .id(id)
            .resizable([self.resizable, self.resizable && !self.low])
            .collapsible(self.collapsible)
            .default_pos(self.place);
        if let Some(at) = ctx.input(|i| i.pointer.latest_pos()).filter(|_| self.at_pointer) {
            window = window.current_pos(at);
        }
        if let Some(open) = self.open {
            window = window.open(open);
        }
        if let Some(width) = self.width {
            window = window.default_width(width);
        }
        if let Some(width) = self.most {
            window = window.max_width(width);
        }
        if let Some(height) = self.height {
            window = window.default_height(height);
        }
        if let Some(size) = self.fixed.or(self.wanted) {
            window = window.fixed_size(size);
        }
        if let Some(frame) = self.frame {
            window = window.frame(frame);
        }
        window.show(ctx, draw)?.inner
    }

    fn show_apart<R>(self, ctx: &egui::Context, draw: impl FnOnce(&mut egui::Ui) -> R) -> Option<R> {
        let id = self.id.unwrap_or_else(|| crate::classic::own(ctx, &self.title));
        let memory = id.with("отдельное окно");
        let put_away = |ctx: &egui::Context| {
            ctx.data_mut(|d| match d.get_temp::<Memory>(memory) {
                // Размер остаётся только у окон, которые растягивают.
                Some(kept) if self.resizable => {
                    d.insert_temp(memory, Memory { size: kept.real.or(kept.size), settled: false, ..kept });
                }
                Some(_) => d.remove::<Memory>(memory),
                None => {}
            });
        };
        if self.open.as_ref().is_some_and(|open| !**open) {
            put_away(ctx);
            return None;
        }
        // Окно могли закрыть и просто перестав показывать: его кнопкой или Esc.
        let left = ctx.data(|d| d.get_temp::<Places>(key("места"))).and_then(|p| p.0.get(&ViewportId(id)).map(|p| p.closed));
        if left == Some(true) {
            put_away(ctx);
        }
        let mut kept = ctx.data(|d| d.get_temp::<Memory>(memory)).unwrap_or(Memory { size: self.fixed, real: None, settled: false });
        // В окне со своей рамкой содержимое стоит от самого края.
        let bare = self.fixed.is_some() || self.frame.is_some();
        let edge = if bare { Vec2::ZERO } else { vec2(24.0, 16.0) };
        let first = vec2(self.width.unwrap_or(360.0), self.height.unwrap_or(684.0)) + edge;
        let viewport = ViewportId(id);
        if let Some(size) = self.wanted {
            if kept.size.is_some() {
                ctx.send_viewport_cmd_to(viewport, ViewportCommand::InnerSize(size));
            }
            kept.size = Some(size);
        }
        if let Some(hand) = ctx.data(|d| d.get_temp::<Hand>(key("мышь"))).filter(|_| self.at_pointer) {
            put(ctx, viewport, hand.at);
        }
        let mut place = place(ctx, viewport, || first_place(ctx, &self.title));
        let middle = match self.over {
            Some(owner) => ctx.input(|i| i.raw.viewports.get(&owner)?.outer_rect).map(|r| r.center()),
            None if self.dialog => crate::native::middle().map(|middle| Pos2::from(middle.map(|v| v / ctx.pixels_per_point()))),
            None => None,
        };
        if !kept.settled
            && let (Some(size), Some(middle)) = (kept.size, middle)
        {
            // Полоса с названием и кромки занимают ещё немного.
            place = middle - (size + vec2(6.0, 29.0)) * 0.5;
            ctx.data_mut(|d| {
                if let Some(known) = d.get_temp_mut_or_default::<Places>(key("места")).0.get_mut(&viewport) {
                    (known.asked, known.seen) = (place, place);
                }
            });
        }
        // Первый кадр окно спрятано: за это время ему отдают тему, рамку и место.
        let ready = kept.size.is_some() && kept.settled;
        let mut builder = ViewportBuilder::default()
            .with_title(self.title.as_str())
            .with_position(place)
            .with_inner_size(kept.size.unwrap_or(first))
            .with_resizable(self.resizable)
            .with_maximize_button(false)
            .with_minimize_button(false)
            .with_visible(ready);
        if let Some(least) = self.least {
            builder = builder.with_min_inner_size(least);
            if self.low {
                builder = builder.with_max_inner_size(vec2(self.most.unwrap_or(16384.0), least.y));
            }
        }
        let mut draw = Some(draw);
        let (inner, size, real, closed) = ctx.show_viewport_immediate(viewport, builder, |ui, _| {
            let ctx = ui.ctx().clone();
            settle(&ctx);
            let fill = self.frame.filter(|_| self.dialog).map_or(ctx.style_of(ctx.theme()).visuals.panel_fill, |f| f.fill);
            let margin = if bare { 0.0 } else { 8.0 };
            let frame = egui::Frame::new().fill(fill).inner_margin(margin);
            let shown = egui::CentralPanel::no_frame().frame(frame).show(ui, |ui| {
                if kept.size.is_none() && self.fixed.is_none() {
                    ui.set_max_width(self.width.unwrap_or(360.0));
                }
                // Сама панель всегда во всё окно, поэтому меряется вложенная в неё область.
                let inner = ui.scope(|ui| draw.take().map(|draw| draw(ui)));
                (inner.inner, inner.response.rect.size() + egui::Vec2::splat(margin * 2.0))
            });
            let (inner, size) = shown.inner;
            let closed = ctx.input(|i| i.viewport().close_requested());
            (inner, size.ceil(), ctx.input(|i| i.viewport().inner_rect).map(|r| r.size()), closed)
        });
        if let Some(window) = handle(ctx, viewport) {
            let owner = ctx.data(|d| d.get_temp::<Option<ViewportId>>(key("хозяин"))).flatten();
            let owner = if self.dialog { Some(ViewportId::ROOT) } else { owner };
            crate::native::belong(window, owner.and_then(|o| handle(ctx, o)));
            crate::native::plain(window);
        }
        let settled = kept.settled || kept.size.is_some();
        // Окно, размер которого не меняют, держится своего содержимого.
        let size = if self.fixed.is_some() || (self.resizable && kept.size.is_some()) { kept.size } else { Some(size) };
        if size != kept.size || !ready {
            ctx.request_repaint();
        }
        ctx.data_mut(|d| d.insert_temp(memory, Memory { size, real, settled }));
        if closed {
            put_away(ctx);
            if let Some(open) = self.open {
                *open = false;
            }
        }
        inner
    }
}

/// Куда окно встанет, пока его никто не двигал: над главным, со сдвигом, чтобы не закрывать друг друга целиком.
pub fn first_place(ctx: &egui::Context, title: &str) -> Pos2 {
    let parent = ctx.input(|i| i.viewport().outer_rect).map_or(pos2(60.0, 60.0), |r| r.min);
    let shift = (title.chars().map(|c| c as u32).sum::<u32>() % 7) as f32;
    parent + vec2(60.0 + shift * 24.0, 60.0 + shift * 24.0)
}

/// Сдвинуть отдельное окно вслед за ведущим.
fn shift_window(ctx: &egui::Context, window: ViewportId, by: Vec2, screen: Option<Vec2>) {
    let Some(rect) = ctx.input_for(window, |i| i.viewport().outer_rect) else { return };
    let mut at = rect.min + by;
    // Окно, стоявшее на этом экране, не уходит с него больше чем наполовину.
    if let Some(screen) = screen.filter(|s| egui::Rect::from_min_size(pos2(0.0, 0.0), *s).contains(rect.center())) {
        let half = rect.size() * 0.5;
        at = pos2(at.x.clamp(0.0, screen.x - half.x), at.y.clamp(0.0, screen.y - half.y));
    }
    ctx.send_viewport_cmd_to(window, ViewportCommand::OuterPosition(at));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Плагин ставит главное окно и сразу же — дочернее: второе не должно уехать ещё раз, когда первое доедет.
    #[test]
    fn a_window_put_after_its_leader_stays_there() {
        let ctx = egui::Context::default();
        ctx.set_embed_viewports(false);
        let (child, other) = (ViewportId::from_hash_of("дочернее"), ViewportId::from_hash_of("соседнее"));
        let frame = |at: Pos2| {
            let mut input = egui::RawInput::default();
            input.viewports.entry(ViewportId::ROOT).or_default().outer_rect = Some(egui::Rect::from_min_size(at, vec2(300.0, 200.0)));
            let mut output = ctx.run_ui(input, |ui| {
                begin(ui.ctx(), true);
                lead(ui.ctx(), Rules { follow: true, ..Rules::default() });
            });
            output.textures_delta.clear();
        };
        frame(pos2(100.0, 100.0));
        owned(&ctx, Some(ViewportId::ROOT));
        place(&ctx, child, || pos2(10.0, 10.0));
        place(&ctx, other, || pos2(20.0, 20.0));
        frame(pos2(100.0, 100.0));
        frame(pos2(100.0, 100.0));
        put(&ctx, ViewportId::ROOT, pos2(400.0, 100.0));
        assert_eq!(root(&ctx), Some(pos2(400.0, 100.0)));
        put(&ctx, child, pos2(500.0, 500.0));
        frame(pos2(100.0, 100.0));
        frame(pos2(400.0, 100.0));
        assert_eq!([child, other].map(|id| spot(&ctx, id)), [Some(pos2(500.0, 500.0)), Some(pos2(320.0, 20.0))]);
        // Потом всё снова едет вместе.
        frame(pos2(410.0, 100.0));
        assert_eq!(spot(&ctx, child), Some(pos2(510.0, 500.0)));
    }

    #[test]
    fn a_new_window_may_ask_where_its_parent_is() {
        let ctx = egui::Context::default();
        let at = place(&ctx, ViewportId::from_hash_of("проба"), || ctx.input(|i| i.content_rect().min) + vec2(7.0, 9.0));
        assert_eq!(place(&ctx, ViewportId::from_hash_of("проба"), || unreachable!()), at);
    }
}
