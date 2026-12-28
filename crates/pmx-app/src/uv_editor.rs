//! Окно развёртки: текстурные координаты материала поверх его текстуры.
//! Точки выбирают щелчком и рамкой, двигают, вращают и растягивают мышью.
//! Выбор общий с 3D-видом: точка развёртки — это вершина модели.

use std::sync::Arc;

use eframe::egui::{self, Color32, Pos2, Rect};
use mmd_format::pmx::Pmx;
use pmx_doc::Sections;
use pmx_doc::ops::uv::{self, UvGrab, UvTransform};
use pmx_render::glam::Vec2;
use pmx_render::{PrepareOptions, TextureKey, load_texture};

use crate::app::OpenModel;
use crate::vertices::SelectMode;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Select,
    Move,
    Rotate,
    Scale,
}

/// Точки, которые сейчас тянут мышью.
struct Drag {
    start: Pos2,
    grab: UvGrab,
    /// Ключ, по которому правки одного перетаскивания сливаются в один шаг истории.
    key: u64,
    last: Option<UvTransform>,
}

/// От чего зависит нарисованная сетка развёртки.
#[derive(PartialEq)]
struct WireKey {
    revision: u64,
    selection: u64,
    material: usize,
    channel: usize,
    view: [u32; 7],
}

/// Вершины и рёбра материала и то, по чему видно, что грани не менялись.
struct Geometry {
    key: (usize, usize, usize, u64),
    vertices: Arc<Vec<usize>>,
    edges: Arc<Vec<[u32; 2]>>,
}

pub struct UvTools {
    pub open: bool,
    pub material: usize,
    /// Набор координат: 0 — основной, дальше дополнительные.
    channel: usize,
    mode: Mode,
    /// Точка развёртки в середине холста и число точек экрана на единицу UV.
    /// Нулевой масштаб — подобрать так, чтобы квадрат 0–1 был виден целиком.
    centre: Vec2,
    zoom: f32,
    canvas: Rect,
    drag: Option<Drag>,
    /// Где нажата левая кнопка: отсюда тянется рамка выбора.
    pressed: Option<Pos2>,
    serial: u64,
    /// Картинка текстуры и путь, по которому она прочитана.
    texture: Option<(String, Option<egui::TextureHandle>)>,
    geometry: Option<Geometry>,
    wire: Option<(WireKey, Arc<egui::Mesh>)>,
}

impl Default for UvTools {
    fn default() -> Self {
        Self {
            open: false,
            material: 0,
            channel: 0,
            mode: Mode::Select,
            centre: Vec2::splat(0.5),
            zoom: 0.0,
            canvas: Rect::NOTHING,
            drag: None,
            pressed: None,
            serial: 0,
            texture: None,
            geometry: None,
            wire: None,
        }
    }
}

impl UvTools {
    fn to_screen(&self, uv: Vec2) -> Pos2 {
        let offset = (uv - self.centre) * self.zoom;
        self.canvas.center() + egui::vec2(offset.x, offset.y)
    }

    fn to_uv(&self, point: Pos2) -> Vec2 {
        let offset = point - self.canvas.center();
        self.centre + Vec2::new(offset.x, offset.y) / self.zoom
    }

    /// Где точка развёртки находится в окне. `None`, пока окно развёртки не показано.
    pub fn point(&self, uv: [f32; 2]) -> Option<Pos2> {
        (self.open && self.zoom > 0.0 && self.canvas.is_positive()).then(|| self.to_screen(uv.into()))
    }

    /// Вершины и рёбра материала. Пересчитываются, только когда изменились его грани.
    fn geometry(&mut self, pmx: &Pmx) -> (Arc<Vec<usize>>, Arc<Vec<[u32; 2]>>) {
        let range = uv::material_faces(pmx, self.material);
        let sum = pmx.faces[range.clone()]
            .iter()
            .enumerate()
            .fold(0u64, |sum, (n, v)| sum.wrapping_mul(31).wrapping_add(u64::from(*v) ^ n as u64));
        let key = (self.material, range.start, range.end, sum);
        if self.geometry.as_ref().is_none_or(|g| g.key != key) {
            self.geometry = Some(Geometry {
                key,
                vertices: Arc::new(uv::material_vertices(pmx, self.material)),
                edges: Arc::new(uv::material_edges(pmx, self.material)),
            });
        }
        let geometry = self.geometry.as_ref().expect("только что построено");
        (geometry.vertices.clone(), geometry.edges.clone())
    }

    /// Картинка текстуры материала. Читается с диска один раз и уменьшается: это фон, а не сама текстура.
    fn background(&mut self, ctx: &egui::Context, model: &OpenModel) -> Option<egui::TextureId> {
        let pmx = model.doc.pmx();
        let index = usize::try_from(pmx.materials.get(self.material)?.texture).ok().filter(|i| *i < pmx.textures.len());
        let Some(index) = index else {
            self.texture = None;
            return None;
        };
        let path = model.base_dir().join(&pmx.textures[index]).to_string_lossy().into_owned();
        if self.texture.as_ref().is_none_or(|(have, _)| *have != path) {
            let options = PrepareOptions { shared_toon_dir: None, max_texture_size: 1024 };
            let handle = load_texture(pmx, &model.base_dir(), &options, TextureKey::File(index)).ok().and_then(|image| {
                let size = [image.width as usize, image.height as usize];
                let pixels = image.mips.first().filter(|pixels| pixels.len() == size[0] * size[1] * 4)?;
                Some(ctx.load_texture(
                    "фон развёртки",
                    egui::ColorImage::from_rgba_unmultiplied(size, pixels),
                    egui::TextureOptions::LINEAR,
                ))
            });
            self.texture = Some((path, handle));
        }
        self.texture.as_ref()?.1.as_ref().map(egui::TextureHandle::id)
    }

    /// Сетка развёртки одним куском: рёбра и точки. Строится заново, только
    /// когда изменились модель, выбор или вид.
    fn wire(&mut self, model: &OpenModel, vertices: &[usize], edges: &[[u32; 2]]) -> Arc<egui::Mesh> {
        let bits = |v: f32| v.to_bits();
        let (c, z, r) = (self.centre, self.zoom, self.canvas);
        let key = WireKey {
            revision: model.doc.revision(),
            selection: model.selection_version,
            material: self.material,
            channel: self.channel,
            view: [bits(c.x), bits(c.y), bits(z), bits(r.min.x), bits(r.min.y), bits(r.max.x), bits(r.max.y)],
        };
        if let Some((have, mesh)) = &self.wire
            && *have == key
        {
            return mesh.clone();
        }
        let pmx = model.doc.pmx();
        let at = |index: usize| self.to_screen(uv::coords(&pmx.vertices[index], self.channel).into());
        let seen = self.canvas.expand(6.0);
        let mut mesh = egui::Mesh::default();
        let quad = |mesh: &mut egui::Mesh, corners: [Pos2; 4], color: Color32| {
            let base = mesh.vertices.len() as u32;
            corners.into_iter().for_each(|corner| mesh.colored_vertex(corner, color));
            mesh.add_triangle(base, base + 1, base + 2);
            mesh.add_triangle(base + 2, base + 1, base + 3);
        };
        let line = Color32::from_rgba_unmultiplied(255, 255, 255, 140);
        for &[a, b] in edges {
            let (p, q) = (at(a as usize), at(b as usize));
            if !Rect::from_two_pos(p, q).intersects(seen) || !p.is_finite() || !q.is_finite() {
                continue;
            }
            // Ребро — полоска шириной в точку экрана.
            let across = (q - p).normalized().rot90() * 0.5;
            quad(&mut mesh, [p + across, p - across, q + across, q - across], line);
        }
        for &index in vertices {
            let p = at(index);
            if !seen.contains(p) {
                continue;
            }
            let (half, color) = if model.vertex_selection[index] {
                (2.2, Color32::from_rgb(255, 150, 30))
            } else {
                (1.2, Color32::from_rgb(200, 215, 240))
            };
            let (dx, dy) = (egui::vec2(half, 0.0), egui::vec2(0.0, half));
            quad(&mut mesh, [p - dx - dy, p + dx - dy, p - dx + dy, p + dx + dy], color);
        }
        let mesh = Arc::new(mesh);
        self.wire = Some((key, mesh.clone()));
        mesh
    }
}

/// Действие кнопки над выбранными точками.
#[derive(Clone, Copy)]
enum Action {
    FlipU,
    FlipV,
    Turn,
    Fit,
    Sew,
    Copy,
}

/// Окно развёртки.
pub fn window(ctx: &egui::Context, model: &mut OpenModel, tools: &mut UvTools) {
    if !tools.open {
        return;
    }
    let mut open = true;
    egui::Window::new(t!("Развёртка UV"))
        .open(&mut open)
        .collapsible(false)
        .default_pos(egui::pos2(380.0, 60.0))
        .default_size([640.0, 620.0])
        .min_size([420.0, 360.0])
        .show(ctx, |ui| contents(ui, model, tools));
    if !open {
        tools.open = false;
        tools.drag = None;
        tools.pressed = None;
    }
}

/// То же без окна.
pub fn contents(ui: &mut egui::Ui, model: &mut OpenModel, tools: &mut UvTools) {
    let count = model.doc.pmx().materials.len();
    if count == 0 {
        ui.weak(t!("В модели нет материалов: развёртку показать не на чем."));
        return;
    }
    tools.material = tools.material.min(count - 1);
    let names: Vec<String> = model.doc.pmx().materials.iter().enumerate().map(|(i, m)| format!("{i}: {}", m.name)).collect();
    ui.horizontal(|ui| {
        let label = ui.label(t!("Материал"));
        egui::ComboBox::from_id_salt("материал развёртки")
            .selected_text(names[tools.material].as_str())
            .width(230.0)
            .show_ui(ui, |ui| {
                for (index, name) in names.iter().enumerate() {
                    if ui.selectable_label(index == tools.material, name).clicked() {
                        tools.material = index;
                    }
                }
            })
            .response
            .labelled_by(label.id);
        ui.separator();
        for (mode, title, hint) in [
            (Mode::Select, t!("Выбор"), t!("Левая кнопка: щелчок — точка, рамка — все точки внутри. Shift добавляет, Ctrl убирает")),
            (Mode::Move, t!("Сдвиг"), t!("Левая кнопка двигает выбранные точки; щелчок по-прежнему выбирает")),
            (Mode::Rotate, t!("Поворот"), t!("Движение мыши вправо и влево вращает выбранные точки вокруг их середины")),
            (Mode::Scale, t!("Масштаб"), t!("Вправо и влево — по U, вверх и вниз — по V; с Shift — одинаково по обеим осям")),
        ] {
            if ui.selectable_label(tools.mode == mode, title).on_hover_text(hint).clicked() {
                tools.mode = mode;
            }
        }
    });
    ui.horizontal_wrapped(|ui| {
        ui.label(t!("Набор"));
        for (channel, title) in [t!("основной"), t!("доп. 1"), t!("доп. 2"), t!("доп. 3"), t!("доп. 4")].into_iter().enumerate()
        {
            let exists = channel <= model.doc.pmx().header.additional_uv_count as usize;
            if ui.add_enabled(exists, egui::Button::selectable(tools.channel == channel, title)).clicked() {
                tools.channel = channel;
            }
        }
    });
    tools.channel = tools.channel.min(model.doc.pmx().header.additional_uv_count as usize);
    let channel = tools.channel;
    let (own, edges) = tools.geometry(model.doc.pmx());
    let chosen: Vec<usize> = own.iter().copied().filter(|&i| model.vertex_selection[i]).collect();
    let mut action = None;
    ui.horizontal_wrapped(|ui| {
        if ui.small_button(t!("Все точки")).on_hover_text(t!("Выбрать все точки этого материала")).clicked()
        {
            model.select_vertices(own.iter().copied(), SelectMode::Replace);
        }
        for (title, hint, result) in [
            (t!("Отразить по U"), t!("Отразить выбранные точки слева направо относительно их середины"), Action::FlipU),
            (t!("Отразить по V"), t!("Отразить выбранные точки сверху вниз относительно их середины"), Action::FlipV),
            (t!("Повернуть на 90°"), t!("Повернуть выбранные точки на четверть оборота вокруг их середины"), Action::Turn),
            (t!("Сшить"), t!("Вершины, стоящие на модели в одной точке, получают общее место на развёртке"), Action::Sew),
            (t!("В следующий набор"), t!("Скопировать выбранные точки в следующий дополнительный набор"), Action::Copy),
            (t!("Вписать в квадрат"), t!("Растянуть выбранные точки на весь квадрат от 0 до 1, не меняя пропорций"), Action::Fit),
        ] {
            if ui.add_enabled(!chosen.is_empty(), egui::Button::new(title).small()).on_hover_text(hint).clicked() {
                action = Some(result);
            }
        }
        if ui.small_button(t!("Показать всё")).on_hover_text(t!("Вернуть вид к квадрату от 0 до 1")).clicked()
        {
            tools.zoom = 0.0;
        }
    });
    ui.weak(t!("Выбрано точек: {} из {} · колесо — масштаб вида · правая кнопка — сдвиг вида", chosen.len(), own.len()));
    match action {
        Some(Action::FlipU) => {
            model.doc.edit("Отразить UV по горизонтали", Sections::VERTICES, |p| uv::flip(p, &chosen, channel, true))
        }
        Some(Action::FlipV) => {
            model.doc.edit("Отразить UV по вертикали", Sections::VERTICES, |p| uv::flip(p, &chosen, channel, false))
        }
        Some(Action::Turn) => model.doc.edit("Повернуть UV на 90°", Sections::VERTICES, |p| {
            if let Some(grab) = UvGrab::of_channel(p, &chosen, channel) {
                grab.apply(p, &UvTransform::Rotate { pivot: grab.centre(), angle: std::f32::consts::FRAC_PI_2 });
            }
        }),
        Some(Action::Fit) => model.doc.edit("Вписать UV в квадрат", Sections::VERTICES, |p| uv::fit(p, &chosen, channel)),
        Some(Action::Sew) => {
            model.doc.edit("Сшить развёртку", Sections::VERTICES, |p| uv::sew(p, &chosen, channel));
        }
        Some(Action::Copy) if channel < 4 => {
            model.doc.edit("Скопировать UV", Sections::VERTICES | Sections::HEADER, |p| {
                uv::copy_channel(p, &chosen, channel, channel + 1)
            });
        }
        Some(Action::Copy) | None => {}
    }
    // Точка числами: место одной или середина нескольких. Строка стоит и без
    // выбора: иначе холст прыгал бы под мышью.
    {
        let grab = UvGrab::of_channel(model.doc.pmx(), &chosen, channel);
        let centre = grab.as_ref().map_or(Vec2::ZERO, UvGrab::centre);
        let mut next = centre;
        ui.horizontal(|ui| {
            let label = ui.label(t!("Место"));
            for (value, prefix) in [(&mut next.x, "U "), (&mut next.y, "V ")] {
                ui.add_enabled(grab.is_some(), egui::DragValue::new(value).speed(0.001).max_decimals(5).prefix(prefix))
                    .labelled_by(label.id);
            }
            if ui.small_button(t!("Сохранить картинкой…")).on_hover_text(t!("Сетка развёртки в PNG: по ней рисуют текстуру")).clicked()
                && let Some(path) = rfd::FileDialog::new().add_filter("PNG", &["png"]).set_file_name("uv.png").save_file()
            {
                let _ = layout_image(model.doc.pmx(), tools.material, channel, 2048).save(path);
            }
        });
        if let Some(grab) = grab.filter(|_| next != centre) {
            model.doc.edit_merged("Место UV", Sections::VERTICES, 0x7576_706C, |p| grab.apply(p, &UvTransform::Move(next - centre)));
        }
    }

    let size = ui.available_size().max(egui::vec2(200.0, 200.0));
    let (canvas, response) = ui.allocate_exact_size(size, egui::Sense::click_and_drag());
    tools.canvas = canvas;
    if tools.zoom <= 0.0 {
        tools.zoom = canvas.width().min(canvas.height()) * 0.9;
        tools.centre = Vec2::splat(0.5);
    }

    // Вид: колесо меняет масштаб вокруг указателя, правая и средняя кнопки двигают.
    let (scroll, pointer, pressed, shift, ctrl) =
        ui.input(|i| (i.smooth_scroll_delta().y, i.pointer.latest_pos(), i.pointer.press_origin(), i.modifiers.shift, i.modifiers.command));
    if response.hovered()
        && scroll != 0.0
        && let Some(at) = pointer
    {
        let before = tools.to_uv(at);
        tools.zoom = (tools.zoom * (scroll / 240.0).exp()).clamp(10.0, 500_000.0);
        tools.centre += before - tools.to_uv(at);
    }
    if response.dragged_by(egui::PointerButton::Secondary) || response.dragged_by(egui::PointerButton::Middle) {
        let delta = response.drag_delta();
        tools.centre -= Vec2::new(delta.x, delta.y) / tools.zoom;
    }

    // Левая кнопка: выбор или правка выбранных точек.
    let primary = egui::PointerButton::Primary;
    let select_mode = if ctrl {
        SelectMode::Remove
    } else if shift {
        SelectMode::Add
    } else {
        SelectMode::Replace
    };
    if response.drag_started_by(primary) {
        tools.pressed = pressed.or(pointer);
        if tools.mode != Mode::Select
            && let (Some(start), Some(grab)) = (tools.pressed, UvGrab::of_channel(model.doc.pmx(), &chosen, tools.channel))
        {
            tools.serial += 1;
            tools.drag = Some(Drag { start, grab, key: 0x7576_6564_0000_0000 | tools.serial, last: None });
        }
    }
    let mut frame = None;
    let mut clicked = response.clicked_by(primary).then_some(pointer).flatten();
    if let Some(drag) = &mut tools.drag
        && response.dragged_by(primary)
        && let Some(now) = pointer
    {
        let delta = now - drag.start;
        let pivot = drag.grab.centre();
        let (label, transform) = match tools.mode {
            Mode::Rotate => (t!("Повернуть UV"), UvTransform::Rotate { pivot, angle: delta.x * 0.01 }),
            Mode::Scale => {
                let (along, up) = (1.0 + delta.x / 100.0, 1.0 - delta.y / 100.0);
                (t!("Растянуть UV"), UvTransform::Scale { pivot, factors: if shift { Vec2::splat(along) } else { Vec2::new(along, up) } })
            }
            _ => (t!("Сдвинуть UV"), UvTransform::Move(Vec2::new(delta.x, delta.y) / tools.zoom)),
        };
        if drag.last != Some(transform) {
            let grab = &drag.grab;
            model.doc.edit_held(label, Sections::VERTICES, drag.key, |p| grab.apply(p, &transform));
            drag.last = Some(transform);
            // Модель в 3D-виде обновится в следующем кадре.
            ui.ctx().request_repaint();
        }
    } else if tools.drag.is_none()
        && response.dragged_by(primary)
        && let (Some(start), Some(now)) = (tools.pressed, pointer)
    {
        frame = Some(Rect::from_two_pos(start, now));
    }
    if response.drag_stopped_by(primary) {
        let moved = match (tools.pressed, pointer) {
            (Some(start), Some(now)) => Some((start, now)),
            _ => None,
        };
        let dragging = tools.drag.take().is_some();
        if dragging {
            model.doc.seal();
        }
        match moved {
            // Нажатие и отпускание на одном месте — щелчок, даже если кнопку держали долго.
            Some((start, now)) if start.distance(now) < 3.0 => clicked = Some(now),
            Some((start, now)) if !dragging => {
                let rect = Rect::from_two_pos(start, now);
                let pmx = model.doc.pmx();
                let inside: Vec<usize> = own
                    .iter()
                    .copied()
                    .filter(|&i| rect.contains(tools.to_screen(uv::coords(&pmx.vertices[i], tools.channel).into())))
                    .collect();
                model.select_vertices(inside, select_mode);
            }
            _ => {}
        }
        tools.pressed = None;
    }
    if let Some(at) = clicked {
        /// На каком расстоянии от точки щелчок её ещё берёт.
        const REACH: f32 = 8.0;
        let pmx = model.doc.pmx();
        let near: Vec<(usize, f32)> = own
            .iter()
            .map(|&i| (i, tools.to_screen(uv::coords(&pmx.vertices[i], tools.channel).into()).distance(at)))
            .filter(|(_, distance)| *distance <= REACH)
            .collect();
        match near.iter().map(|(_, distance)| *distance).min_by(f32::total_cmp) {
            // Точки, стоящие в одном месте (общая вершина двух граней шва), берутся вместе.
            Some(nearest) => {
                let picked: Vec<usize> = near.iter().filter(|(_, distance)| *distance <= nearest + 0.5).map(|(i, _)| *i).collect();
                model.select_vertices(picked, select_mode);
            }
            None if select_mode == SelectMode::Replace => model.select_vertices([], SelectMode::Replace),
            None => {}
        }
    }

    // Рисование: фон, текстура в квадрате 0–1, сетка развёртки, рамка выбора.
    let painter = ui.painter().with_clip_rect(canvas);
    painter.rect_filled(canvas, 0.0, Color32::from_gray(24));
    let unit = Rect::from_min_max(tools.to_screen(Vec2::ZERO), tools.to_screen(Vec2::ONE));
    if let Some(texture) = tools.background(ui.ctx(), model) {
        let whole = Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
        painter.image(texture, unit, whole, Color32::from_gray(190));
    }
    painter.rect_stroke(unit, 0.0, egui::Stroke::new(1.0, Color32::from_gray(120)), egui::StrokeKind::Outside);
    painter.add(egui::Shape::mesh(tools.wire(model, &own, &edges)));
    if let Some(frame) = frame {
        painter.rect_filled(frame, 0.0, Color32::from_rgba_unmultiplied(255, 160, 40, 30));
        painter.rect_stroke(frame, 0.0, egui::Stroke::new(1.0, Color32::from_rgb(255, 160, 40)), egui::StrokeKind::Inside);
    }
}

/// Сетка развёртки материала картинкой `side` × `side` на прозрачном фоне.
pub fn layout_image(pmx: &Pmx, material: usize, channel: usize, side: u32) -> image::RgbaImage {
    let mut picture = image::RgbaImage::new(side, side);
    for [a, b] in uv::material_edges(pmx, material) {
        let at = |v: u32| Vec2::from(uv::coords(&pmx.vertices[v as usize], channel)) * side as f32;
        let (from, to) = (at(a), at(b));
        if !from.is_finite() || !to.is_finite() {
            continue;
        }
        let steps = ((to - from).abs().max_element().ceil() as usize).clamp(1, side as usize * 4);
        for step in 0..=steps {
            let p = from.lerp(to, step as f32 / steps as f32);
            if p.x >= 0.0 && p.y >= 0.0 && (p.x as u32) < side && (p.y as u32) < side {
                picture.put_pixel(p.x as u32, p.y as u32, image::Rgba([255, 255, 255, 255]));
            }
        }
    }
    picture
}
