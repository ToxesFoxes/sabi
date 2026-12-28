//! Окно программы. В новом виде оно плавает внутри главного, а в прежнем это
//! отдельное окно системы, как у PMX Editor: главное там слишком мало для других.

use eframe::egui::{self, Id, Vec2, ViewportBuilder, ViewportCommand, ViewportId, pos2, vec2};

/// Открытые отдельные окна: они едут за главным.
#[derive(Clone, Default)]
struct Shown(Vec<ViewportId>);

fn key(what: &str) -> Id {
    Id::unique(("отдельные окна", what))
}

/// Сказать окнам этого кадра, отдельные ли они. Возвращает те, что были показаны в прошлом.
pub(crate) fn begin(ctx: &egui::Context, apart: bool) -> Vec<ViewportId> {
    ctx.data_mut(|d| {
        d.insert_temp(key("режим"), apart);
        std::mem::take(d.get_temp_mut_or_default::<Shown>(key("список"))).0
    })
}

pub(crate) fn is_apart(ctx: &egui::Context) -> bool {
    !ctx.embed_viewports() && ctx.data(|d| d.get_temp(key("режим"))).unwrap_or(false)
}

/// Что помнит отдельное окно, пока открыто.
#[derive(Clone, Copy)]
struct Memory {
    place: egui::Pos2,
    /// Размер содержимого; пока он не измерен, окно не показано.
    size: Option<Vec2>,
}

#[must_use]
pub(crate) struct Window<'a> {
    title: String,
    id: Option<Id>,
    open: Option<&'a mut bool>,
    resizable: bool,
    collapsible: bool,
    place: egui::Pos2,
    width: Option<f32>,
    height: Option<f32>,
    fixed: Option<Vec2>,
    frame: Option<egui::Frame>,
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
            frame: None,
        }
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

    pub fn frame(mut self, frame: egui::Frame) -> Self {
        self.frame = Some(frame);
        self
    }

    pub fn show<R>(self, ctx: &egui::Context, draw: impl FnOnce(&mut egui::Ui) -> R) -> Option<R> {
        if is_apart(ctx) { self.show_apart(ctx, draw) } else { self.show_inside(ctx, draw) }
    }

    fn show_inside<R>(self, ctx: &egui::Context, draw: impl FnOnce(&mut egui::Ui) -> R) -> Option<R> {
        let id = self.id.unwrap_or_else(|| sabi_ui::classic::own(ctx, &self.title));
        let mut window =
            egui::Window::new(self.title).id(id).resizable(self.resizable).collapsible(self.collapsible).default_pos(self.place);
        if let Some(open) = self.open {
            window = window.open(open);
        }
        if let Some(width) = self.width {
            window = window.default_width(width);
        }
        if let Some(height) = self.height {
            window = window.default_height(height);
        }
        if let Some(size) = self.fixed {
            window = window.fixed_size(size);
        }
        if let Some(frame) = self.frame {
            window = window.frame(frame);
        }
        window.show(ctx, draw)?.inner
    }

    fn show_apart<R>(self, ctx: &egui::Context, draw: impl FnOnce(&mut egui::Ui) -> R) -> Option<R> {
        let id = self.id.unwrap_or_else(|| sabi_ui::classic::own(ctx, &self.title));
        let memory = id.with("отдельное окно");
        if self.open.as_ref().is_some_and(|open| !**open) {
            ctx.data_mut(|d| d.remove::<Memory>(memory));
            return None;
        }
        let kept = ctx.data(|d| d.get_temp::<Memory>(memory)).unwrap_or_else(|| {
            // Окна встают над главным, со сдвигом, чтобы не закрывать друг друга целиком.
            let parent = ctx.input(|i| i.viewport().outer_rect).map_or(pos2(60.0, 60.0), |r| r.min);
            let shift = (self.title.chars().map(|c| c as u32).sum::<u32>() % 7) as f32;
            Memory { place: parent + vec2(60.0 + shift * 24.0, 60.0 + shift * 24.0), size: self.fixed }
        });
        let first = vec2(self.width.unwrap_or(360.0) + 24.0, self.height.map_or(700.0, |h| h + 16.0));
        let viewport = ViewportId(id);
        let builder = ViewportBuilder::default()
            .with_title(self.title.as_str())
            .with_position(kept.place)
            .with_inner_size(kept.size.unwrap_or(first))
            .with_resizable(self.resizable)
            .with_maximize_button(false)
            .with_minimize_button(false)
            .with_visible(kept.size.is_some());
        ctx.data_mut(|d| d.get_temp_mut_or_default::<Shown>(key("список")).0.push(viewport));
        let mut draw = Some(draw);
        let (inner, size, closed) = ctx.show_viewport_immediate(viewport, builder, |ui, _| {
            let ctx = ui.ctx().clone();
            let fill = ctx.style_of(ctx.theme()).visuals.panel_fill;
            let margin = if self.fixed.is_some() { 0.0 } else { 8.0 };
            let frame = egui::Frame::new().fill(fill).inner_margin(margin);
            let shown = egui::CentralPanel::no_frame().frame(frame).show(ui, |ui| {
                if kept.size.is_none() && self.fixed.is_none() {
                    ui.set_max_width(self.width.unwrap_or(360.0));
                }
                let inner = draw.take().map(|draw| draw(ui));
                (inner, ui.min_rect().size() + egui::Vec2::splat(margin * 2.0))
            });
            let (inner, size) = shown.inner;
            let closed = ctx.input(|i| i.viewport().close_requested());
            (inner, size.ceil(), closed)
        });
        // Окно, размер которого не меняют, держится своего содержимого.
        let size = if self.fixed.is_some() || (self.resizable && kept.size.is_some()) { kept.size } else { Some(size) };
        if size != kept.size {
            ctx.request_repaint();
        }
        ctx.data_mut(|d| d.insert_temp(memory, Memory { size, ..kept }));
        if let (true, Some(open)) = (closed, self.open) {
            *open = false;
        }
        if closed {
            ctx.data_mut(|d| d.remove::<Memory>(memory));
        }
        inner
    }
}

/// Сдвинуть отдельное окно вслед за главным.
pub(crate) fn shift(ctx: &egui::Context, window: ViewportId, by: Vec2, screen: Option<Vec2>) {
    let Some(rect) = ctx.input_for(window, |i| i.viewport().outer_rect) else { return };
    let mut at = rect.min + by;
    // Окно, стоявшее на этом экране, не уходит с него больше чем наполовину.
    if let Some(screen) = screen.filter(|s| egui::Rect::from_min_size(pos2(0.0, 0.0), *s).contains(rect.center())) {
        let half = rect.size() * 0.5;
        at = pos2(at.x.clamp(-half.x, screen.x - half.x), at.y.clamp(0.0, screen.y - half.y));
    }
    ctx.send_viewport_cmd_to(window, ViewportCommand::OuterPosition(at));
}
