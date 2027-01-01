//! 3D-вид: кадр сцены, камера мышью, выбор костей, кольца поворота и стрелки сдвига.

use std::time::Instant;

use eframe::egui::emath::GuiRounding as _;
use eframe::egui::{
    self, Align2, Color32, Event, FontId, PointerButton, Pos2, Rect, Role, Sense, Shape, Stroke, StrokeKind, Ui, Vec2, WidgetInfo, pos2,
    vec2,
};
use eframe::egui_wgpu::wgpu;
use mmd_format::pmx::{BodyMode, BoneFlags, RigidBody};
use mmd_scene::{BoneRef, CameraValue, Channel, PhysicsMode, Pivot, Target};
use pmx_render::bones::{BoneHandle, BoneKind, BoneView, bone_handles};
use pmx_render::glam::{Mat3, Mat4, Quat, Vec3};
use pmx_render::{Lens, RenderTarget};

use crate::app::App;
use crate::hand::{self, Part};
use crate::rig::Rig;
use crate::settings::Place;
use crate::theme;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tool {
    #[default]
    Select,
    Box,
    Rotate,
    Move,
    /// Ни одна кнопка не нажата: костей и осей не видно, мышь их не трогает.
    Off,
}

impl Tool {
    /// Номер в проекте MMD.
    pub fn number(self) -> i32 {
        match self {
            Tool::Select => 0,
            Tool::Box => 1,
            Tool::Off => 2,
            Tool::Rotate => 3,
            Tool::Move => 4,
        }
    }
    pub fn from_number(number: i32) -> Self {
        match number {
            1 => Tool::Box,
            2 => Tool::Off,
            3 => Tool::Rotate,
            4 => Tool::Move,
            _ => Tool::Select,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Drag {
    Turn,
    Pan,
    Zoom,
    /// Кольцо поворота: ось и направление на экране, в котором угол растёт.
    Ring(usize, Vec2),
    /// Свободный поворот внутри колец.
    Ball,
    Arrow(usize, Vec2),
    /// Сдвиг в плоскости экрана.
    Slide,
    /// Рукоятка прежнего вида.
    Hand(Part),
    /// Значок в углу: поворот или сдвиг вокруг оси.
    Corner(bool, usize),
    Box(Pos2),
}

struct Viewport {
    /// Нарисована прежним отрисовщиком: нужна новая цель.
    stale: bool,
    /// Какой размер просили: при нехватке видеопамяти кадр бывает мельче.
    asked: (u32, u32),
    /// Когда мелкий кадр в последний раз пробовали вернуть к полному размеру.
    tried: Instant,
    target: RenderTarget,
    texture: egui::TextureId,
}

#[derive(Default)]
pub struct View {
    pub ctx: Option<egui::Context>,
    targets: [Option<Viewport>; 2],
    /// Кадры движка эффектов по окнам.
    pub(crate) sheets: [crate::backdrop::Painted; 2],
    /// Когда видеокарта отказалась дать место под кадр.
    refused: Option<Instant>,
    pub wireframe: bool,
    pub ghost: bool,
    pub hide_models: bool,
    pub bodies: bool,
    /// Галочки меню «motion capture»: отразить, терять кости, показывать красного человека.
    pub kinect: [bool; 3],
    /// Shift+G: карта теней в углу картинки.
    pub shadow_map: bool,
    pub full_screen: bool,
    pub separate: bool,
    pub on_top: bool,
    pub tool: Tool,
    /// Оси кости вместо осей сцены.
    pub local: bool,
    /// Прежний вид, камера: значки в углу двигают выбранный аксессуар.
    pub accessory: bool,
    /// Какую модель правили последней.
    pub edited: Option<mmd_scene::Id>,
    /// Вид ведёт кость камеры, а его пытаются повернуть мышью.
    pub refused_turn: bool,
    /// То же для колеса: надпись держится один кадр.
    refused_wheel: bool,
    /// Где держится указатель, пока тянут значок в углу.
    anchor: Option<(i32, i32)>,
    drag: Option<Drag>,
    /// Рамка выбора прежнего вида: точка, где нажали.
    frame: Option<Pos2>,
    /// Открытое отдельное окно прежнего вида: где оно открылось и где стоит теперь.
    apart: Option<[Place; 2]>,
    /// Кадр, запомненный кнопкой «set».
    pub mark: u32,
    /// Где в прошлый раз стоял вид: место картинки в окне и объектив.
    pub last: Option<(Rect, Lens)>,
}

impl View {
    pub fn new() -> Self {
        Self { local: true, kinect: [true, false, true], ..Self::default() }
    }

    pub fn drop_target(&mut self) {
        // Текстуры остаются у egui под теми же номерами, но рисовать в них надо заново.
        for view in self.targets.iter_mut().flatten() {
            view.stale = true;
        }
        self.sheets = Default::default();
    }
}

const RING: f32 = 45.0;
const RED: Color32 = Color32::from_rgb(230, 0, 20);
const GREEN: Color32 = Color32::from_rgb(0, 170, 30);
const BLUE: Color32 = Color32::from_rgb(20, 90, 230);

/// Самый большой прямоугольник с такими сторонами внутри отведённого места.
pub fn fit(area: Rect, size: [u32; 2]) -> Rect {
    let ratio = size[0].max(1) as f32 / size[1].max(1) as f32;
    let (w, h) = if area.width() / area.height().max(1.0) > ratio {
        (area.height() * ratio, area.height())
    } else {
        (area.width(), area.width() / ratio)
    };
    Rect::from_center_size(area.center(), vec2(w, h)).round_ui()
}

/// Нарисовать кадр сцены в текстуру окна номер `slot`.
fn draw(app: &mut App, ctx: &egui::Context, slot: usize, rect: Rect, lens: Lens) -> Option<egui::TextureId> {
    let scale = ctx.pixels_per_point();
    let limit = app.gpu.device.limits().max_texture_dimension_2d;
    let [w, h] = [rect.width(), rect.height()].map(|v| ((v * scale).round() as u32).clamp(1, limit));
    let device = &app.gpu.device;
    // Мелкий кадр — временная мера: память могла освободиться.
    let mut grown = None;
    if let Some(v) = app.view.targets[slot].as_mut().filter(|v| !v.stale && v.asked == (w, h) && v.target.width < w) {
        if v.tried.elapsed().as_secs_f32() > 2.0 {
            v.tried = Instant::now();
            grown = pmx_render::caught(device, || RenderTarget::with(device, w, h, app.quality)).ok();
        } else {
            ctx.request_repaint_after(std::time::Duration::from_secs(2));
        }
    }
    if grown.is_some() || app.view.targets[slot].as_ref().is_none_or(|v| v.stale || v.asked != (w, h)) {
        // Просить каждый кадр незачем: память освобождается не так быстро.
        if app.view.refused.is_some_and(|at| at.elapsed().as_secs_f32() < 1.0) {
            ctx.request_repaint_after(std::time::Duration::from_secs(1));
            return None;
        }
        let target = match grown.map_or_else(|| RenderTarget::fitting(device, w, h, app.quality), Ok) {
            Ok(target) => target,
            Err(e) => {
                sabi_ui::crash::trouble(format!("3D-вид {w}×{h}: {e}"));
                app.view.refused = Some(Instant::now());
                return None;
            }
        };
        app.view.refused = None;
        sabi_ui::crash::note(format!("3D-вид {}×{} из {w}×{h}", target.width, target.height));
        let smaller = target.width < w;
        let mut egui = app.gpu.renderer.write();
        let texture = match app.view.targets[slot].take() {
            Some(old) => {
                egui.update_egui_texture_from_wgpu_texture(device, &target.color_view, wgpu::FilterMode::Linear, old.texture);
                old.texture
            }
            None => egui.register_native_texture(device, &target.color_view, wgpu::FilterMode::Linear),
        };
        app.view.targets[slot] = Some(Viewport { stale: false, asked: (w, h), tried: Instant::now(), target, texture });
        drop(egui);
        if smaller {
            app.say(t!("Видеопамяти не хватает: сцена рисуется мельче"));
        }
    }
    let [w, h] = app.view.targets[slot].as_ref().map_or([w, h], |v| [v.target.width, v.target.height]);
    let shown = app.shown();
    let whole = app.effect_frame(slot, lens, [w, h], shown, ctx);
    let device = &app.gpu.device;
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("3D-вид") });
    let view = app.view.targets[slot].as_ref().expect("цель отрисовки только что создана");
    app.cast.render(
        device,
        &app.gpu.queue,
        &app.renderer,
        &mut encoder,
        &view.target,
        &app.studio.project,
        lens,
        shown,
        &app.backs,
        whole.as_ref(),
    );
    app.gpu.queue.submit([encoder.finish()]);
    Some(view.texture)
}

/// Показать сцену в отведённом месте вместе со значками и мышью.
pub fn show(app: &mut App, ui: &mut Ui, area: Rect, slot: usize) {
    ui.painter().rect_filled(area, 0.0, Color32::BLACK);
    hold(app);
    let rect = fit(area, app.studio.project.settings.size);
    if rect.width() < 2.0 || rect.height() < 2.0 {
        return;
    }
    let response = ui.interact(area, view_id(slot), Sense::click_and_drag());
    response.widget_info(|| WidgetInfo::labeled(Role::Unknown, true, t!("3D-вид")));
    let lens = crate::cast::lens(&app.stage, &app.studio.project, rect.width() / rect.height());
    // Кость, которую не сдвинуть, MMD сам переводит на «вращать».
    if app.is_legacy() && app.view.tool == Tool::Move && able(app) == (true, false) {
        app.view.tool = Tool::Rotate;
    }
    if app.play.is_none() || app.studio.target != Target::Stage {
        mouse(app, ui, &response, rect, &lens);
    }
    // Мышь могла сдвинуть камеру: кадр рисуется уже новой.
    let target = app.stage.camera_target(&app.studio.project);
    let lens = crate::cast::lens(&app.stage, &app.studio.project, rect.width() / rect.height());
    app.view.last = Some((rect, lens));
    let texture = draw(app, ui.ctx(), slot, rect, lens);
    if matches!(app.studio.project.settings.capture, 1 | 2) && app.cast.has_screens() {
        // Кадр виден на текстурах самого кадра: он меняется, даже когда в сцене всё стоит.
        app.again(ui.ctx());
    }
    match texture {
        Some(texture) => {
            ui.painter().image(texture, rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
        None => {
            let text = t!("Видеокарте не хватает памяти, чтобы нарисовать сцену");
            ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, text, egui::FontId::proportional(14.0), Color32::WHITE);
        }
    }
    overlay(app, ui, rect, &lens, target);
}

impl App {
    /// Где на экране нарисована сцена.
    pub fn picture(&self) -> Option<Rect> {
        self.view.last.as_ref().map(|(rect, _)| *rect)
    }

    /// Где на экране кость правимой модели.
    pub fn bone_place(&self, bone: usize) -> Option<Pos2> {
        let Target::Model(id) = self.studio.target else { return None };
        let (rect, lens) = self.view.last.as_ref()?;
        spot(lens, *rect, self.stage.pose(id)?.global.get(bone)?.w_axis.truncate())
    }
}

fn view_id(slot: usize) -> egui::Id {
    egui::Id::unique(("3D-вид", slot))
}

/// Активная кость: её место, оси в сцене и те же оси в самой кости.
struct Handle {
    at: Vec3,
    axes: Mat3,
    own: Mat3,
    turns: bool,
    moves: bool,
}

fn handle(app: &App) -> Option<Handle> {
    let Target::Model(id) = app.studio.target else { return None };
    let m = app.studio.model()?;
    if !*m.selected.get(m.active)? {
        return None;
    }
    let global = app.stage.pose(id)?.global.get(m.active)?;
    let bone = &m.asset.pmx.bones[m.active];
    let own = if app.view.local && bone.flags.contains(BoneFlags::LOCAL_AXES) {
        let x = Vec3::from(bone.local_x).normalize_or(Vec3::X);
        let y = Vec3::from(bone.local_z).cross(x).normalize_or(Vec3::Y);
        Mat3::from_cols(x, y, x.cross(y))
    } else {
        Mat3::IDENTITY
    };
    let turn = Mat3::from_quat(global.to_scale_rotation_translation().1);
    Some(Handle {
        at: global.w_axis.truncate(),
        axes: if app.view.local { turn * own } else { Mat3::IDENTITY },
        own: if app.view.local { own } else { Mat3::IDENTITY },
        // Рукоятки MMD работают с любой костью: негодную не даёт взять кнопка.
        turns: app.is_legacy() || bone.flags.contains(BoneFlags::ROTATABLE),
        moves: app.is_legacy() || bone.flags.contains(BoneFlags::MOVABLE),
    })
}

/// Можно ли в прежнем виде вращать и двигать: от этого зависят кнопки и значки в углу. Если кроме активной выбраны
/// другие кости, MMD разрешает и то и другое, только когда активная двигается, а среди других есть IK.
pub fn able(app: &App) -> (bool, bool) {
    if app.studio.target == Target::Stage {
        return (true, true);
    }
    if app.play.is_some() {
        return (false, false);
    }
    let Some(m) = app.studio.model().filter(|m| m.selected.get(m.active) == Some(&true)) else { return (false, false) };
    // Без активной кости значки в MMD серые и тогда, когда открыто окно тел.
    if Rig::opened(app).is_some() {
        return (true, true);
    }
    let mut others = m.selected_bones().filter(|b| *b != m.active).peekable();
    let moves = m.asset.is_movable(m.active);
    if others.peek().is_none() {
        return (true, moves);
    }
    let both = moves && others.any(|b| m.asset.bone_flag(b, BoneFlags::IK));
    (both, both)
}

/// Кольцо вокруг оси на экране: точка за точкой.
fn ring(handle: &Handle, lens: &Lens, rect: Rect, axis: usize) -> Vec<Pos2> {
    let radius = lens.units_per_pixel(handle.at, rect.height()) * RING;
    let (u, v) = (handle.axes.col((axis + 1) % 3), handle.axes.col((axis + 2) % 3));
    (0..=48)
        .filter_map(|i| {
            let (s, c) = (i as f32 / 48.0 * std::f32::consts::TAU).sin_cos();
            lens.project(handle.at + (u * c + v * s) * radius, rect.width(), rect.height()).map(|p| rect.min + vec2(p.x, p.y))
        })
        .collect()
}

fn near_line(line: &[Pos2], at: Pos2) -> Option<(f32, usize)> {
    let distance = |i: usize| {
        let (a, b) = (line[i], line[i + 1]);
        let t = ((at - a).dot(b - a) / (b - a).length_sq().max(1e-6)).clamp(0.0, 1.0);
        at.distance(a + (b - a) * t)
    };
    (0..line.len().saturating_sub(1)).map(|i| (distance(i), i)).min_by(|a, b| a.0.total_cmp(&b.0))
}

/// Стрелка сдвига: конец на экране.
fn arrow(handle: &Handle, lens: &Lens, rect: Rect, axis: usize) -> Option<(Pos2, Pos2)> {
    let length = lens.units_per_pixel(handle.at, rect.height()) * RING;
    let place = |p| lens.project(p, rect.width(), rect.height()).map(|p| rect.min + vec2(p.x, p.y));
    Some((place(handle.at)?, place(handle.at + handle.axes.col(axis) * length)?))
}

/// Во сколько раз крупнее обычного рисовать то, что лежит поверх кадра. У MMD это доля ширины кадра,
/// и только рукоятки поворота и сдвига всегда одного размера.
fn grade(app: &App, rect: Rect) -> f32 {
    if app.is_legacy() { rect.width() / 1141.0 } else { 1.0 }
}

/// Единица, в которой MMD отмеряет от края кадра значки в углу и то, насколько тянется фоновая картинка.
pub fn unit(rect: Rect) -> f32 {
    rect.width() * 1.2 / 1280.0
}

/// Место значка в правом нижнем углу: верхний ряд поворачивает, нижний двигает.
fn corner(rect: Rect, k: f32, turns: bool, axis: usize) -> Rect {
    let place = vec2([115.0, 73.0, 32.0][axis], if turns { 68.0 } else { 26.0 });
    Rect::from_center_size(rect.max - place * k, vec2(36.0, 32.0) * k)
}

/// Где значок отвечает мыши. В MMD это не то же место, где он нарисован.
fn corner_zone(app: &App, rect: Rect, turns: bool, axis: usize) -> Rect {
    if !app.is_legacy() {
        return corner(rect, grade(app, rect), turns, axis);
    }
    let from = vec2([127.0, 86.0, 48.0][axis], if turns { 80.0 } else { 40.0 });
    Rect::from_min_size(rect.max - from * unit(rect), vec2(35.0, 30.0) * unit(rect))
}

fn corner_words(rect: Rect, k: f32) -> Rect {
    Rect::from_center_size(rect.max - vec2(75.0, 107.0) * k, vec2(80.0, 24.0) * k)
}

/// Где слово осей отвечает мыши. В MMD это полоса шире самого слова.
fn words_zone(app: &App, rect: Rect) -> Rect {
    if !app.is_legacy() {
        return corner_words(rect, grade(app, rect));
    }
    Rect::from_min_size(rect.max - vec2(120.0, 115.0) * unit(rect), vec2(105.0, 25.0) * unit(rect))
}

/// Значок в углу картинки под указателем. Серого в прежнем виде для мыши нет.
fn corner_at(app: &App, rect: Rect, at: Pos2) -> Option<Drag> {
    let (turning, moving) = if app.is_legacy() { able(app) } else { (true, true) };
    let all = [(true, turning), (false, moving)]
        .into_iter()
        .filter(|(_, live)| *live)
        .flat_map(|(turns, _)| (0..3).map(move |axis| (turns, axis)));
    all.into_iter().find(|(turns, axis)| corner_zone(app, rect, *turns, *axis).contains(at)).map(|(turns, axis)| Drag::Corner(turns, axis))
}

/// Что под указателем в прежнем виде: рукоятка важнее значков в углу, а слово осей важнее и её.
fn sign_at(app: &App, rect: Rect, lens: &Lens, at: Pos2) -> Option<Drag> {
    if on_words(app, rect, at) {
        return None;
    }
    let part = handle(app).and_then(|h| part_at(app, &h, lens, rect, at));
    part.map(Drag::Hand).or_else(|| corner_at(app, rect, at))
}

/// Под указателем слово осей.
fn on_words(app: &App, rect: Rect, at: Pos2) -> bool {
    words_zone(app, rect).contains(at)
}

fn grab(app: &App, rect: Rect, lens: &Lens, at: Pos2) -> Option<Drag> {
    if app.is_legacy() {
        return sign_at(app, rect, lens, at);
    }
    if let Some(drag) = corner_at(app, rect, at) {
        return Some(drag);
    }
    match (app.view.tool, handle(app)) {
        (Tool::Rotate, Some(h)) if h.turns => {
            let rings = (0..3).filter_map(|axis| {
                let line = ring(&h, lens, rect, axis);
                let (distance, i) = near_line(&line, at)?;
                Some((distance, axis, line[i + 1] - line[i]))
            });
            if let Some((_, axis, along)) = rings.filter(|r| r.0 < 8.0).min_by(|a, b| a.0.total_cmp(&b.0)) {
                // Отрезок кольца — 1/48 оборота: так движение мыши переводится в угол.
                return Some(Drag::Ring(axis, along));
            }
            let c = lens.project(h.at, rect.width(), rect.height())?;
            ((rect.min + vec2(c.x, c.y)).distance(at) < RING).then_some(Drag::Ball)
        }
        (Tool::Move, Some(h)) if h.moves => {
            let arrows = (0..3).filter_map(|axis| {
                let (a, b) = arrow(&h, lens, rect, axis)?;
                Some((near_line(&[a, b], at)?.0, axis, b - a))
            });
            if let Some((_, axis, along)) = arrows.filter(|a| a.0 < 8.0).min_by(|a, b| a.0.total_cmp(&b.0)) {
                return Some(Drag::Arrow(axis, along));
            }
            let c = lens.project(h.at, rect.width(), rect.height())?;
            ((rect.min + vec2(c.x, c.y)).distance(at) < RING).then_some(Drag::Slide)
        }
        (Tool::Box, _) => Some(Drag::Box(at)),
        _ => None,
    }
}

/// Часть рукоятки прежнего вида под указателем.
fn part_at(app: &App, h: &Handle, lens: &Lens, rect: Rect, at: Pos2) -> Option<Part> {
    let d = at - spot(lens, rect, h.at)?;
    match app.view.tool {
        Tool::Rotate if h.turns => hand::turn_part(d),
        Tool::Move if h.moves => hand::move_part(d),
        _ => None,
    }
}

/// Вид ведёт кость правимой модели, за которой следит камера.
pub fn is_led(app: &App) -> bool {
    let Target::Model(id) = app.studio.target else { return false };
    let project = &app.studio.project;
    app.is_legacy() && project.settings.tracking && project.camera_now.follow.is_some_and(|f| f.model == id)
}

/// Не дать повернуть вид, который ведёт кость: об этом скажет надпись над картинкой.
pub fn refuses(app: &mut App) -> bool {
    let led = is_led(app);
    app.view.refused_turn |= led;
    led
}

/// Третье число места у следящей камеры сцены MMD каждый кадр ставит расстоянием до кости. Кнопки вида, правая
/// кнопка с Ctrl и колесо отдельного окна правят само расстояние, и от них ничего не остаётся.
pub fn keeps_distance(app: &App) -> bool {
    app.is_legacy() && app.studio.target == Target::Stage && app.studio.project.camera_now.follow.is_some()
}

/// Клавиша L и щелчок по слову в углу: оси кости, оси сцены, а у камеры ещё и аксессуар.
pub fn next_axes(app: &mut App) {
    let view = &mut app.view;
    let third = app.settings.look == crate::settings::Look::Legacy && app.studio.target == Target::Stage;
    (view.local, view.accessory) = match (view.local, view.accessory) {
        (true, _) => (false, false),
        (false, false) if third => (false, true),
        _ => (true, false),
    };
}

/// Повернуть кости вокруг оси рукоятки.
fn turn(app: &mut App, axis: usize, angle: f32) {
    let Target::Model(id) = app.studio.target else { return };
    let Some(h) = handle(app) else { return };
    let (local, legacy) = (app.view.local, app.is_legacy());
    if let Some(pose) = app.stage.pose(id) {
        if legacy {
            return app.studio.turn_active(pose, h.axes.col(axis), angle);
        }
        app.studio.turn_bones(pose, Quat::from_axis_angle(h.own.col(axis).normalize_or(Vec3::X), angle), local);
    }
}
fn shift(app: &mut App, by: Vec3, local: bool) {
    let Target::Model(id) = app.studio.target else { return };
    if let Some(pose) = app.stage.pose(id) {
        app.studio.move_bones(pose, by, local);
    }
}

/// Камеру сцены тронули: прежний вид подсвечивает её строку на шкале.
pub fn touch_camera(app: &mut App) {
    if app.studio.target == Target::Stage {
        app.studio.touch_row(Channel::Camera);
    }
}

/// С Shift мышь в MMD двигает всё вдесятеро быстрее, с Ctrl — вдесятеро медленнее.
pub fn pace(keys: egui::Modifiers) -> f32 {
    match (keys.shift, keys.command) {
        (true, _) => 10.0,
        (_, true) => 0.1,
        _ => 1.0,
    }
}

/// Сдвинуть камеру вслед за мышью. В прежнем виде шаг постоянный, как у MMD, в новом точка сцены остаётся
/// под указателем: `step` — шаг MMD на одну точку, `pace` — во сколько раз он крупнее от клавиш, `units` — размер
/// точки экрана в сцене.
pub fn slide(app: &mut App, by: Vec2, step: f32, pace: f32, units: f32) {
    let stage = app.studio.target == Target::Stage;
    let camera = &mut app.studio.project.camera_now;
    let step = match app.settings.look {
        crate::settings::Look::Modern => units * step * pace / 0.05,
        // Следящая камера сдвигается тем быстрее, чем она дальше, а у самой кости — как издалека.
        _ if stage && camera.follow.is_some() => {
            let far = camera.distance.abs();
            let far = if far <= 0.3 { 10.0 } else { far.max(1.0) };
            far * camera.fov * 2e-5 * pace
        }
        _ => step * pace,
    };
    camera.pan(-by.x * step, by.y * step);
}

pub fn orbit(camera: &mut CameraValue, by: Vec2) {
    let speed = 0.01;
    camera.rotation.y -= by.x * speed;
    camera.rotation.x -= by.y * speed;
}

/// Что делает с видом правая кнопка. Из двух клавиш в прежнем виде важнее Shift, в новом — Ctrl.
fn lead(app: &App, keys: egui::Modifiers) -> Drag {
    let pan = keys.shift && app.studio.target != Target::Stage;
    if keys.command && !(pan && app.is_legacy()) {
        Drag::Zoom
    } else if pan {
        Drag::Pan
    } else {
        Drag::Turn
    }
}

fn mouse(app: &mut App, ui: &mut Ui, response: &egui::Response, rect: Rect, lens: &Lens) {
    let (modifiers, mut delta, pointer) = ui.input(|i| (i.modifiers, i.pointer.delta(), i.pointer.latest_pos()));
    let camera = |app: &mut App, change: &dyn Fn(&mut CameraValue)| change(&mut app.studio.project.camera_now);
    if !ui.input(|i| i.pointer.any_down()) {
        (app.view.refused_turn, app.view.anchor) = (false, None);
    }
    if std::mem::take(&mut app.view.refused_wheel) {
        app.view.refused_turn = true;
        ui.ctx().request_repaint();
    }
    // Значок в углу подсвечивает строку уже нажатием.
    if ui.input(|i| i.pointer.primary_pressed())
        && response.contains_pointer()
        && pointer.is_some_and(|at| corner_at(app, rect, at).is_some())
    {
        match app.studio.accessory.filter(|_| app.view.accessory && app.studio.target == Target::Stage) {
            Some(id) => app.studio.touch_row(Channel::Accessory(id)),
            None => touch_camera(app),
        }
    }
    // Пока модель играет, в прежнем виде мышь двигает только камеру.
    let still = !app.is_legacy() || app.play.is_none();
    // Слово осей MMD меняет уже нажатием, куда бы мышь потом ни повели.
    if app.is_legacy()
        && still
        && ui.input(|i| i.pointer.primary_pressed())
        && response.contains_pointer()
        && pointer.is_some_and(|at| on_words(app, rect, at))
    {
        next_axes(app);
    }
    if !still && !matches!(app.view.drag, Some(Drag::Turn | Drag::Pan | Drag::Zoom)) {
        app.view.drag = None;
    }
    if app.is_legacy() {
        touch_bones(app, ui, response, rect, lens);
        if still && response.contains_pointer() && pointer.is_some_and(|at| is_hot(app, rect, lens, at)) {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        // Строку камеры подсвечивает и правая кнопка, которую просто держат.
        let held = ui.input(|i| i.pointer.secondary_down() && !i.pointer.secondary_pressed());
        if held && !app.view.accessory && response.is_pointer_button_down_on() {
            touch_camera(app);
        }
    }
    if response.drag_started() {
        let origin = ui.input(|i| i.pointer.press_origin()).unwrap_or_default();
        // Пока egui отличал щелчок от движения, мышь уже ушла: этот путь не теряется.
        delta = pointer.map_or(delta, |p| p - origin);
        let drag = if response.dragged_by(PointerButton::Secondary) {
            Some(lead(app, modifiers))
        } else if response.dragged_by(PointerButton::Middle) {
            Some(Drag::Pan)
        } else {
            still.then(|| grab(app, rect, lens, origin)).flatten()
        };
        // Значки в углу правят открытое окно тел, а не проект, а рукоятка поворота при нём не делает ничего.
        let rig = Rig::opened(app).is_some()
            && match drag {
                Some(Drag::Hand(part)) => part.turns(),
                drag => matches!(drag, Some(Drag::Corner(..))),
            };
        if !rig && matches!(drag, Some(Drag::Ring(..) | Drag::Ball | Drag::Arrow(..) | Drag::Slide | Drag::Hand(_) | Drag::Corner(..))) {
            if app.is_legacy() && app.studio.target == Target::Stage {
                // Камеру и аксессуар, которые тянут значками, MMD не отменяет.
                app.studio.touch();
            } else {
                app.studio.checkpoint();
            }
        }
        app.view.drag = drag;
    }
    // Клавиши в MMD можно нажать и отпустить на ходу.
    if app.is_legacy()
        && response.dragged_by(PointerButton::Secondary)
        && matches!(app.view.drag, Some(Drag::Turn | Drag::Pan | Drag::Zoom))
    {
        app.view.drag = Some(lead(app, modifiers));
    }
    if response.dragged()
        && let Some(Drag::Corner(turns, axis)) = app.view.drag
    {
        let by = tow(app, response, delta).y;
        if by != 0.0 {
            match Rig::opened_mut(app) {
                Some(rig) => rig.pull(turns, axis, by, modifiers.shift),
                None => corner_drag(app, turns, axis, by, pace(modifiers)),
            }
        }
    }
    let camera_units = lens.units_per_pixel(app.stage.camera_target(&app.studio.project), rect.height());
    let wide = |by: Vec2| lens.right() * by.x - lens.up() * by.y;
    if response.dragged() && delta != Vec2::ZERO {
        let held = matches!(app.view.drag, Some(Drag::Turn | Drag::Pan | Drag::Zoom)) && refuses(app);
        // Сдвиг средней кнопкой в MMD строку не подсвечивает.
        if !held && !app.view.accessory && matches!(app.view.drag, Some(Drag::Turn | Drag::Zoom)) {
            touch_camera(app);
        }
        match app.view.drag.filter(|_| !held) {
            Some(Drag::Turn) => swing(app, delta),
            // Правая кнопка с Shift сдвигает вид вдвое быстрее средней.
            Some(Drag::Pan) if response.dragged_by(PointerButton::Secondary) => slide(app, delta, 0.1, 1.0, camera_units),
            Some(Drag::Pan) => slide(app, delta, 0.05, pace(modifiers), camera_units),
            Some(Drag::Zoom) if keeps_distance(app) => {}
            Some(Drag::Zoom) => camera(app, &|c| c.distance -= delta.y * 0.1),
            Some(Drag::Ring(axis, along)) => turn(
                app,
                axis,
                delta.dot(along) / along.length_sq().max(0.05) * (std::f32::consts::TAU / 48.0) * (along.length() / 6.0).min(1.0),
            ),
            Some(Drag::Ball) => {
                if let Target::Model(id) = app.studio.target
                    && let Some(pose) = app.stage.pose(id)
                {
                    let axis = (lens.up() * delta.x + lens.right() * delta.y).normalize_or(Vec3::Y);
                    app.studio.turn_bones(pose, Quat::from_axis_angle(-axis, delta.length() * 0.01), false);
                }
            }
            Some(Drag::Arrow(axis, along)) => {
                if let Some(h) = handle(app) {
                    let units = lens.units_per_pixel(h.at, rect.height()) * RING * delta.dot(along) / along.length_sq().max(25.0);
                    shift(app, h.axes.col(axis) * units, false);
                }
            }
            Some(Drag::Slide) => {
                if let Some(h) = handle(app) {
                    shift(app, wide(delta) * lens.units_per_pixel(h.at, rect.height()), false);
                }
            }
            Some(Drag::Hand(part)) => {
                if let (Some(h), Some(at), Target::Model(id)) = (handle(app), pointer, app.studio.target)
                    && let Some(c) = spot(lens, rect, h.at)
                    && let Some(pose) = app.stage.pose(id)
                {
                    if !part.turns() {
                        let camera = &app.studio.project.camera_now;
                        let screen = sabi_ui::native::largest_screen().unwrap_or([1920.0, 1080.0]);
                        let units = hand::reach(camera, lens.depth(h.at), rect.size(), screen.into());
                        let by = hand::shift(part, lens, delta * units * pace(modifiers));
                        app.studio.move_bones(pose, by, false);
                    } else if Rig::opened(app).is_none() {
                        let (axis, angle) = hand::turn(part, lens, at - delta - c, at - c, hand::turn_pace(pace(modifiers)));
                        app.studio.turn_active(pose, axis, angle);
                    }
                }
            }
            _ => {}
        }
    }
    if response.drag_stopped()
        && let Some(Drag::Box(from)) = app.view.drag.take()
        && let Some(to) = pointer
    {
        let zone = Rect::from_two_pos(from, to);
        let inside: Vec<usize> =
            handles(app, false).iter().filter(|h| spot(lens, rect, h.head).is_some_and(|p| zone.contains(p))).map(|h| h.bone).collect();
        app.studio.select_bones(|b| inside.contains(&b), modifiers.shift || modifiers.command);
    }
    if !response.dragged() {
        app.view.drag = None;
    }
    if response.clicked()
        && let Some(at) = response.interact_pointer_pos().filter(|_| !app.is_legacy())
    {
        if on_words(app, rect, at) {
            next_axes(app);
        } else {
            pick(app, lens, rect, at, modifiers.shift || modifiers.command);
        }
    }
    // В окнах прежнего вида колесо и правый двойной щелчок слушают и панели вокруг картинки.
    let alone = response.id == view_id(0) && app.view.full_screen;
    if response.double_clicked_by(PointerButton::Secondary) {
        use crate::command::Command;
        match (app.is_legacy(), pointer) {
            (true, Some(at)) if alone => twice(app, ui.ctx(), at),
            (true, _) => {}
            _ if app.play.is_some() => {}
            _ => {
                let command = if app.studio.target == Target::Stage { Command::NextTarget } else { Command::ToStage };
                app.run(command, &ui.ctx().clone());
            }
        }
    }
    if response.hovered() && (!app.is_legacy() || alone) {
        wheel(app, ui);
    }
}

/// Двойной щелчок правой кнопкой выше нижних панелей прежнего вида: от сцены он ведёт к модели, а у модели
/// включает «выбор» или прячет кости. `at` — место в окне с картинкой.
pub(crate) fn twice(app: &mut App, ctx: &egui::Context, at: Pos2) {
    use crate::command::Command;
    if app.play.is_some() {
        return;
    }
    if app.studio.target == Target::Stage {
        return app.run(Command::NextTarget, ctx);
    }
    app.run(Command::ToolSelect, ctx);
    if let Some(rect) = app.picture() {
        throw(app, ctx, rect, at);
    }
}

/// Двойной щелчок правой кнопкой в MMD ещё и переносит указатель: без «выбора» — к значкам в углу, а от них,
/// когда «выбор» включился, — к шкале главного окна.
fn throw(app: &App, ctx: &egui::Context, rect: Rect, at: Pos2) {
    let k = unit(rect);
    let (window, to) = if app.view.tool == Tool::Off {
        (if app.view.separate { apart_id() } else { egui::ViewportId::ROOT }, rect.max - vec2(110.0, 65.0) * k)
    } else if Rect::from_min_max(rect.max - vec2(127.0, 80.0) * k, rect.max).contains(at) {
        (egui::ViewportId::ROOT, pos2(40.0, 150.0 + crate::legacy::MENU))
    } else {
        return;
    };
    ctx.send_viewport_cmd_to(window, egui::ViewportCommand::Focus);
    ctx.send_viewport_cmd_to(window, egui::ViewportCommand::CursorPosition(to));
}

/// Прежний вид: над этим местом картинки указатель — рука.
fn is_hot(app: &App, rect: Rect, lens: &Lens, at: Pos2) -> bool {
    on_words(app, rect, at) || sign_at(app, rect, lens, at).is_some()
}

/// Путь мыши, пока тянут значок: указатель спрятан и стоит на месте, и край экрана тянуть не мешает.
/// `moved` — путь, который видит сам egui.
pub fn tow(app: &mut App, response: &egui::Response, moved: Vec2) -> Vec2 {
    response.ctx.set_cursor_icon(egui::CursorIcon::None);
    if response.drag_started() {
        app.view.anchor = sabi_ui::native::tug(None).map(|t| t.0);
        return moved;
    }
    sabi_ui::native::tug(app.view.anchor).map_or(moved, |(_, (x, y))| vec2(x, y) / response.ctx.pixels_per_point())
}

/// Колесо мыши приближает и отдаляет камеру, а прежний вид ещё и подсвечивает её строку — и тогда, когда
/// правится модель. Вид, который ведёт кость правимой модели, колесо не трогает.
pub fn wheel(app: &mut App, ui: &Ui) {
    if app.play.is_none() && is_led(app) {
        if wheel_steps(ui) != 0.0 {
            app.view.refused_wheel = true;
            ui.ctx().request_repaint();
        }
        return;
    }
    if zoom(app, ui) {
        app.studio.touch_row(Channel::Camera);
    }
}

/// То же без подсветки: так отвечает отдельное окно.
pub fn zoom(app: &mut App, ui: &Ui) -> bool {
    let steps = wheel_steps(ui);
    if steps != 0.0 {
        let modern = app.settings.look == crate::settings::Look::Modern;
        let c = &mut app.studio.project.camera_now;
        c.distance += steps * if modern { (c.distance.abs() * 0.08).max(0.5) } else { 6.0 };
    }
    steps != 0.0
}

/// На сколько щелчков повернули колесо за этот кадр.
fn wheel_steps(ui: &Ui) -> f32 {
    let step = |e: &Event| {
        if let Event::MouseWheel { delta, unit, .. } = e {
            delta.y * if *unit == egui::MouseWheelUnit::Point { 0.02 } else { 1.0 }
        } else {
            0.0
        }
    };
    ui.input(|i| i.events.iter().map(step).sum())
}

/// Тянуть значок в углу вниз (`by` > 0) или вверх: крутит или двигает кость, а без модели — камеру.
/// Скорости и направления — как в MMD.
fn corner_drag(app: &mut App, turns: bool, axis: usize, by: f32, pace: f32) {
    let turned = by * hand::turn_pace(pace);
    let by = by * pace;
    if app.studio.target == Target::Stage && app.view.accessory {
        if let Some(a) = app.studio.accessory.and_then(|id| app.studio.project.accessory_mut(id)) {
            if turns {
                a.now.rotation[axis] += by * 0.02;
            } else {
                a.now.position[axis] -= by * 0.05;
            }
        }
        return;
    }
    if app.studio.target == Target::Stage {
        let (local, legacy) = (app.view.local, app.is_legacy());
        let camera = &mut app.studio.project.camera_now;
        if turns {
            camera.rotation[axis] += by * 0.02;
        } else if local && camera.follow.is_none() {
            let mut along = Vec3::ZERO;
            along[axis] = by * 0.05;
            camera.target += camera.turn() * along;
        } else if legacy && axis == 2 && camera.follow.is_some() {
            // Поле показывает это число с обратным знаком, а значок правит его как есть.
            camera.distance += by * 0.05;
        } else {
            let mut place = camera.place();
            place[axis] += by * 0.05;
            camera.set_place(place);
        }
        return;
    }
    if turns {
        turn(app, axis, -turned * 0.01);
    } else if let Some(h) = handle(app) {
        shift(app, h.axes.col(axis) * by * if axis == 2 { 0.05 } else { -0.05 }, false);
    }
}

fn spot(lens: &Lens, rect: Rect, at: Vec3) -> Option<Pos2> {
    lens.project(at, rect.width(), rect.height()).map(|p| rect.min + vec2(p.x, p.y))
}

/// Кости, которые MMD рисует и даёт выбрать, по порядку номеров. Скрытых нет, даже если они выбраны.
fn classic_handles(app: &App) -> Vec<BoneHandle> {
    let (Target::Model(id), Some(m)) = (app.studio.target, app.studio.model()) else { return Vec::new() };
    let selected: Vec<usize> = m.selected_bones().collect();
    let moved: Vec<usize> = m.now.changed.iter().enumerate().filter(|(_, c)| **c).map(|(i, _)| i).collect();
    let pose = app.stage.pose(id).map(|p| p.global.as_slice());
    bone_handles(&m.asset.pmx, &BoneView { pose, selected: &selected, moved: &moved, hidden: false, strict: true })
}

/// Кость ведёт физика, и MMD её не показывает. При «следе» такие кости видны.
fn led_by_physics(app: &App, bone: usize) -> bool {
    app.studio.model().is_some_and(|m| match app.physics() {
        PhysicsMode::Anytime => m.asset.physical[bone],
        PhysicsMode::OnOff => m.asset.physical[bone] && !m.now.bones[bone].physics_off,
        _ => false,
    })
}

/// Щелчок и рамка прежнего вида: MMD выбирает кости уже нажатием, а рамкой — каждый кадр.
fn touch_bones(app: &mut App, ui: &Ui, response: &egui::Response, rect: Rect, lens: &Lens) {
    let (pressed, down, shift, pointer) =
        ui.input(|i| (i.pointer.primary_pressed(), i.pointer.primary_down(), i.modifiers.shift, i.pointer.latest_pos()));
    let model = matches!(app.studio.target, Target::Model(_)) && app.play.is_none();
    // Второе нажатие двойного щелчка Windows шлёт отдельно, и MMD его здесь не слушает.
    let twice = response.id == view_id(0) && !app.view.full_screen && app.timeline.twice;
    let free = |at: &Pos2| rect.contains(*at) && corner_at(app, rect, *at).is_none() && !on_words(app, rect, *at);
    if let Some(at) = pointer.filter(free).filter(|_| model && pressed && !twice && response.contains_pointer()) {
        match app.view.tool {
            Tool::Select => {
                let scale = ui.ctx().pixels_per_point();
                let near = |h: &BoneHandle| spot(lens, rect, h.head).is_some_and(|p| ((p - at) * scale).round().length_sq() < 64.0);
                let hits: Vec<usize> =
                    classic_handles(app).iter().filter(|h| !led_by_physics(app, h.bone) && near(h)).map(|h| h.bone).collect();
                app.studio.pick_bones(&hits, shift);
            }
            Tool::Box => app.view.frame = Some(at),
            _ => {}
        }
    }
    let Some(from) = app.view.frame else { return };
    if let Some(to) = pointer.filter(|_| model) {
        let zone = Rect::from_two_pos(from, to);
        let inside = |p: Pos2| p.x > zone.left() && p.x < zone.right() && p.y > zone.top() && p.y < zone.bottom();
        // Рамка берёт и те кости, которые ведёт физика.
        let bones: Vec<usize> =
            classic_handles(app).iter().filter(|h| spot(lens, rect, h.head).is_some_and(inside)).map(|h| h.bone).collect();
        app.studio.frame_bones(&bones, shift);
    }
    if !down {
        app.view.frame = None;
        app.studio.end_frame(shift);
    }
}

fn handles(app: &App, only_selected: bool) -> Vec<BoneHandle> {
    let (Target::Model(id), Some(m)) = (app.studio.target, app.studio.model()) else { return Vec::new() };
    let selected: Vec<usize> = m.selected_bones().collect();
    let moved: Vec<usize> = m.now.changed.iter().enumerate().filter(|(_, c)| **c).map(|(i, _)| i).collect();
    let pose = app.stage.pose(id).map(|p| p.global.as_slice());
    let mut all = bone_handles(&m.asset.pmx, &BoneView { pose, selected: &selected, moved: &moved, hidden: false, strict: false });
    // Кости, которые ведёт физика, руками не поставить: MMD их не показывает.
    let driven = |b: usize| app.physics() != PhysicsMode::Never && m.asset.physical[b] && !m.now.bones[b].physics_off;
    all.retain(|h| (h.selected || !only_selected) && (h.selected || !driven(h.bone)));
    all
}

/// Кость под указателем. Если в одном месте их несколько, повторный щелчок берёт следующую.
fn pick(app: &mut App, lens: &Lens, rect: Rect, at: Pos2, add: bool) {
    if app.studio.target == Target::Stage || app.view.tool == Tool::Off {
        return;
    }
    let mut near: Vec<(f32, usize)> = handles(app, false)
        .iter()
        .filter_map(|h| Some((spot(lens, rect, h.head)?.distance(at), h.bone)))
        .filter(|(d, _)| *d < 8.0 * grade(app, rect))
        .collect();
    near.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    let active = app.studio.model().map(|m| m.active);
    let next = near.iter().position(|(_, b)| Some(*b) == active).map_or(0, |i| (i + 1) % near.len());
    if let Some((_, bone)) = near.get(next) {
        app.studio.select_bone(*bone, add);
    }
}

/// Счётчик кадров MMD: сколько их было за последнюю полную секунду.
#[derive(Default)]
pub(crate) struct Beat {
    passed: f32,
    count: u32,
    shown: u32,
}

impl Beat {
    /// Ещё один кадр; `passed` — секунды с прошлого.
    pub(crate) fn step(&mut self, passed: f32) {
        self.passed += passed;
        if self.passed > 1.0 {
            // Чуть недобранные 30 и 60 MMD округляет.
            self.shown = match self.count.saturating_sub(1) {
                29 => 30,
                59 => 60,
                count => count,
            };
            (self.passed, self.count) = (0.0, 0);
        }
        self.count += 1;
    }

    /// Три места под число. `None` — за секунду не набралось и кадра, `idle` — кадры рисуются только по надобности.
    fn text(&self, idle: bool) -> Option<String> {
        match self.shown {
            0 => None,
            _ if idle => Some(" --".to_owned()),
            shown => Some(format!("{shown:>3}")),
        }
    }
}

/// Цифры номера кадра и времени у надписи проигрывания MMD, каждая на своём месте в 12 точек, и место слова
/// «кадр». Под номер отведено не меньше трёх мест, поэтому до тысячного кадра надпись не сдвигается.
/// Минуты считаются внутри часа: MMD через час пять минут пишет 01:65:00, и это его ошибка.
fn playing_digits(at: u32) -> (f32, Vec<(f32, char)>) {
    let mut cells = Vec::new();
    let mut x = 15.0;
    let mut put = |x: &mut f32, text: String| {
        for c in text.chars() {
            if c != ' ' {
                cells.push((*x, c));
            }
            *x += 12.0;
        }
    };
    let seconds = at / 30;
    put(&mut x, format!("{at:>3}"));
    let word = x + 4.0;
    x = word + 75.0;
    put(&mut x, format!("{:02}", seconds / 3600));
    x += 12.5;
    put(&mut x, format!("{:02}", seconds / 60 % 60));
    x += 12.5;
    put(&mut x, format!("{:02}", seconds % 60));
    (word, cells)
}

/// Номер кадра и время на картинке, пока сцена играет. Слово, скобки и двоеточия у MMD — один рисунок.
fn playing_caption(ui: &Ui, painter: &egui::Painter, rect: Rect, k: f32, at: u32) {
    let (start, cells) = playing_digits(at);
    let word = crate::i18n::own!("игра", "кадр");
    let font = theme::title(word, 21.0 * k);
    let small = crate::widgets::fit(ui, word, font.clone(), 62.0 * k);
    let signs = [(75.0, Align2::RIGHT_CENTER, "("), (105.25, Align2::CENTER_CENTER, ":"), (141.75, Align2::CENTER_CENTER, ":")];
    for (shift, color) in [(2.0, Color32::BLACK), (0.0, Color32::WHITE)] {
        let put = |x: f32, align, text: &str, font: &egui::FontId| {
            painter.text(rect.left_top() + vec2(x + shift, 17.0 + shift) * k, align, text, font.clone(), color);
        };
        cells.iter().for_each(|(x, c)| put(*x, Align2::LEFT_CENTER, &c.to_string(), &font));
        put(start, Align2::LEFT_CENTER, word, &small);
        signs.iter().for_each(|(x, align, text)| put(start + x, *align, text, &font));
        put(start + 172.0, Align2::LEFT_CENTER, ")", &font);
    }
}

/// Синяя надпись на светлой тени; каждой цифре отведено 12 точек.
fn counter(painter: &egui::Painter, rect: Rect, k: f32, number: Option<String>) {
    let mut parts: Vec<(f32, String)> = Vec::new();
    match number {
        None => parts.push((30.0, t!("1fps или меньше").to_owned())),
        Some(number) => {
            parts.extend(number.chars().enumerate().filter(|(_, c)| *c != ' ').map(|(i, c)| (15.0 + 12.0 * i as f32, c.to_string())));
            parts.push((15.0 + 12.0 * number.len() as f32 + 4.0, "fps".to_owned()));
        }
    }
    for (shift, color) in [(2.0, Color32::from_gray(0xE0)), (0.0, Color32::from_rgb(0, 0, 255))] {
        for (x, text) in &parts {
            let place = rect.left_bottom() + vec2(x + shift, shift - 19.0) * k;
            painter.text(place, Align2::LEFT_CENTER, text, theme::classic_bold(20.0 * k), color);
        }
    }
}

fn overlay(app: &App, ui: &Ui, rect: Rect, lens: &Lens, target: Vec3) {
    let painter = ui.painter_at(rect);
    let playing = app.play.is_some();
    let settings = &app.studio.project.settings;
    if let Some(rig) = Rig::opened(app) {
        shapes(app, rig, &painter, rect, lens);
    } else if app.view.bodies {
        bodies(app, &painter, rect, lens);
    }
    let k = grade(app, rect);
    if settings.information && app.is_legacy() {
        counter(&painter, rect, k, app.beat.text(app.settings.save_cpu && !playing));
    } else if settings.information {
        let text = format!("{:.0}fps", app.fps);
        painter.text(
            rect.left_bottom() + vec2(27.0, -19.0) * k,
            Align2::LEFT_CENTER,
            text,
            theme::classic_bold(20.0 * k),
            Color32::from_rgb(0, 0, 255),
        );
    }
    if playing {
        // Номер кадра и время, как в MMD.
        let at = app.studio.at();
        let seconds = at / 30;
        let time = format!("{:02}:{:02}:{:02}", seconds / 3600, seconds / 60 % 60, seconds % 60);
        if settings.information && app.is_legacy() {
            playing_caption(ui, &painter, rect, k, at);
        } else if settings.information {
            let text = t!("кадр {} ({})", at, time);
            for (shift, color) in [(2.0, Color32::BLACK), (0.0, Color32::WHITE)] {
                let place = rect.left_top() + vec2(17.0 + shift, 17.0 + shift) * k;
                painter.text(place, Align2::LEFT_CENTER, &text, theme::title(&text, 21.0 * k), color);
            }
        }
        return;
    }
    crate::kinect::draw(app, &painter, rect);
    if app.studio.target == Target::Stage {
        // Точка, на которую смотрит камера, или кость, за которой она следит.
        let target = app.stage.camera_bone(&app.studio.project).unwrap_or(target);
        if let Some(p) = spot(lens, rect, target) {
            let pink = Color32::from_rgb(240, 20, 90);
            painter.circle_stroke(p, 7.5 * k, Stroke::new(1.5 * k, pink));
            painter.circle_filled(p, 4.5 * k, pink);
        }
    } else {
        let pointer = ui.input(|i| i.pointer.latest_pos());
        if app.is_legacy() {
            axes(app, &painter, rect, lens, pointer);
            classic_skeleton(app, &painter, rect, lens);
        } else {
            skeleton(app, &painter, rect, lens);
        }
        gizmo(app, &painter, rect, lens, pointer);
    }
    if let (Some(from), Some(to)) = (app.view.frame.filter(|_| app.is_legacy()), ui.input(|i| i.pointer.latest_pos())) {
        let line = Stroke::new(1.0 / painter.pixels_per_point(), Color32::from_rgb(0, 0, 255));
        painter.rect_stroke(Rect::from_two_pos(from, to), 0.0, line, StrokeKind::Middle);
    }
    if let (Some(Drag::Box(from)), Some(to)) = (app.view.drag, ui.input(|i| i.pointer.latest_pos())) {
        let zone = Rect::from_two_pos(from, to);
        painter.rect(
            zone,
            0.0,
            Color32::from_rgba_unmultiplied(255, 120, 60, 30),
            Stroke::new(1.0, Color32::from_rgb(255, 90, 40)),
            StrokeKind::Inside,
        );
    }
    corners(app, ui, &painter, rect, lens);
}

fn skeleton(app: &App, painter: &egui::Painter, rect: Rect, lens: &Lens) {
    let picking = matches!(app.view.tool, Tool::Select | Tool::Box);
    if app.view.tool == Tool::Off || !picking && app.view.drag.is_some() {
        return;
    }
    for h in handles(app, !picking) {
        let Some(head) = spot(lens, rect, h.head) else { continue };
        let (blue, orange) = (Color32::from_rgb(102, 102, 230), Color32::from_rgb(247, 150, 30));
        let own = match h.kind {
            _ if h.selected => Color32::from_rgb(240, 20, 90),
            _ if h.moved => Color32::from_rgb(0, 170, 60),
            _ => blue,
        };
        let chained = matches!(h.kind, BoneKind::Ik | BoneKind::IkChain) && !h.selected;
        if picking && let Some(tail) = h.tail.and_then(|t| spot(lens, rect, t)) {
            tail_lines(painter, head, tail, 1.0, if h.kind == BoneKind::IkChain && !h.selected { orange } else { own });
        }
        mark(painter, head, 1.0, h.kind, own, chained.then_some(orange), (if h.selected { 3.0 } else { 2.0 }, 9.0));
    }
}

/// Две линии от краёв значка к концу кости.
fn tail_lines(painter: &egui::Painter, head: Pos2, tail: Pos2, k: f32, color: Color32) {
    let side = (tail - head).normalized().rot90() * 8.0 * k;
    for from in [head + side, head - side] {
        painter.line_segment([from, tail], Stroke::new(1.0, color));
    }
}

/// Значок кости. `rim` — второй цвет у костей с IK, `square` — ширина каймы квадрата и размер его середины.
fn mark(painter: &egui::Painter, head: Pos2, k: f32, kind: BoneKind, own: Color32, rim: Option<Color32>, square: (f32, f32)) {
    if matches!(kind, BoneKind::Move | BoneKind::Ik) {
        let whole = Rect::from_center_size(head, vec2(16.0, 16.0) * k);
        let (width, core) = square;
        painter.rect_stroke(whole, 0.0, Stroke::new(width * k, own), StrokeKind::Inside);
        if let Some(rim) = rim {
            painter.rect_stroke(whole.shrink(width * k), 0.0, Stroke::new((4.0 - width) * k, rim), StrokeKind::Inside);
        }
        painter.rect_filled(Rect::from_center_size(head, Vec2::splat(core * k)), 0.0, own);
        return;
    }
    painter.circle_stroke(head, 7.5 * k, Stroke::new(1.5 * k, rim.unwrap_or(own)));
    if kind == BoneKind::Twist {
        for d in [vec2(5.3, 5.3), vec2(5.3, -5.3)] {
            painter.line_segment([head - d * k, head + d * k], Stroke::new(1.5 * k, own));
        }
    } else {
        painter.circle_filled(head, 4.5 * k, own);
    }
}

/// Кости прежнего вида. При «выбор» и «рамкой» видны все, при «вращать» и «сдвиг» — активная с линией к хвосту
/// и те выбранные, что пойдут за ней. Сначала рисуются все линии, потом значки, последней — активная.
fn classic_skeleton(app: &App, painter: &egui::Painter, rect: Rect, lens: &Lens) {
    let Some(m) = app.studio.model().filter(|_| app.view.tool != Tool::Off) else { return };
    let picking = matches!(app.view.tool, Tool::Select | Tool::Box);
    let (k, orange) = (grade(app, rect), Color32::from_rgb(247, 148, 29));
    let all: Vec<(BoneHandle, Pos2)> = classic_handles(app).into_iter().filter_map(|h| Some((h, spot(lens, rect, h.head)?))).collect();
    let is_active = |h: &BoneHandle| h.selected && h.bone == m.active;
    let flag = |h: &BoneHandle, flag| m.asset.bone_flag(h.bone, flag);
    let bones = &m.asset.pmx.bones;
    // Включённые IK и то, звено ли кость хоть одного из данных.
    let working: Vec<usize> = m.asset.ik.iter().zip(&m.now.show.ik).filter(|(_, on)| **on).map(|(ik, _)| *ik).collect();
    let linked = |iks: &[usize], bone: usize| iks.iter().any(|ik| bones[*ik].ik.links.iter().any(|l| l.bone == bone as i32));
    let tail = |h: &BoneHandle| {
        // У кости с заданной осью линий нет, а хвост в первой кости MMD считает отсутствующим.
        let none = h.kind == BoneKind::Twist || flag(h, BoneFlags::TAIL_IS_BONE) && m.asset.pmx.bones[h.bone].tail_bone == 0;
        h.tail.filter(|_| !none && !led_by_physics(app, h.bone)).and_then(|t| spot(lens, rect, t))
    };
    for (h, head) in all.iter().filter(|_| picking) {
        let color = match h.kind {
            _ if is_active(h) => Color32::from_rgb(255, 0, 0),
            _ if h.selected => Color32::from_rgb(200, 0, 0),
            _ if h.moved => Color32::from_rgb(100, 255, 100),
            BoneKind::IkChain if linked(&working, h.bone) => Color32::from_rgb(255, 155, 0),
            _ => Color32::from_rgb(100, 100, 230),
        };
        if let Some(tail) = tail(h) {
            tail_lines(painter, *head, tail, k, color);
        }
    }
    // От каждого включённого IK к кости, которую он тянет, идёт чёрная линия.
    for ik in working.iter().filter(|_| picking) {
        let place = |bone: usize| all.iter().find(|(h, _)| h.bone == bone).map(|(_, at)| *at);
        if let (Some(from), Some(to)) = (place(*ik), usize::try_from(bones[*ik].ik.target).ok().and_then(place)) {
            painter.line_segment([from, to], Stroke::new(1.0, Color32::BLACK));
        }
    }
    let active = all.iter().find(|(h, _)| is_active(h));
    if let Some((h, head)) = active.filter(|(h, _)| flag(h, BoneFlags::TAIL_IS_BONE))
        && let Some(tail) = tail(h)
    {
        tail_lines(painter, *head, tail, k, Color32::from_rgb(255, 50, 50));
    }
    let sign = |h: &BoneHandle, head: Pos2, own: Color32| {
        let kind = match h.kind {
            // Кость, которую IK тянет к цели, у MMD обычная.
            BoneKind::IkChain if !linked(&m.asset.ik, h.bone) => BoneKind::Rotate,
            // Звено IK с заданной осью — крест в оранжевом ободе.
            BoneKind::IkChain if flag(h, BoneFlags::FIXED_AXIS) => BoneKind::Twist,
            kind => kind,
        };
        let rim = (h.kind == BoneKind::Ik || h.kind == BoneKind::IkChain && kind != BoneKind::Rotate).then_some(orange);
        mark(painter, head, k, kind, own, rim, (if is_active(h) { 3.0 } else { 2.0 }, 8.0));
    };
    for (h, head) in all.iter().filter(|(h, _)| !is_active(h)) {
        let shown = if picking { !led_by_physics(app, h.bone) } else { h.selected && m.asset.is_movable(h.bone) };
        if shown {
            let own = match (h.selected, h.moved) {
                (true, _) => Color32::from_rgb(217, 11, 14),
                (_, true) => Color32::from_rgb(0, 255, 0),
                _ => Color32::from_rgb(100, 100, 230),
            };
            sign(h, *head, own);
        }
    }
    // Значок активной кости физика прячет, только когда её включает ключ.
    if let Some((h, head)) = active.filter(|(h, _)| app.physics() == PhysicsMode::Anytime || !led_by_physics(app, h.bone)) {
        sign(h, *head, Color32::from_rgb(237, 20, 91));
        if h.kind == BoneKind::Ik {
            painter.rect_filled(Rect::from_center_size(*head, vec2(6.0, 6.0) * k), 0.0, Color32::from_rgb(255, 0, 255));
        }
    }
}

/// Оси у активной кости прежнего вида, пока указатель на живом значке в углу или его тянут. Размер на экране
/// от расстояния не зависит, а Z, как у MMD, смотрит назад.
fn axes(app: &App, painter: &egui::Painter, rect: Rect, lens: &Lens, pointer: Option<Pos2>) {
    let (Some(h), Some(m)) = (handle(app), app.studio.model()) else { return };
    let sign = match app.view.drag {
        None => pointer.and_then(|at| sign_at(app, rect, lens, at)).filter(|sign| matches!(sign, Drag::Corner(..))),
        drag => drag,
    };
    let live = match sign {
        Some(Drag::Corner(..)) => true,
        // MMD показывает оси и тогда, когда тянут правую стрелку рукоятки сдвига.
        Some(Drag::Hand(Part::Right)) => true,
        _ => false,
    };
    let fixed = m.asset.bone_flag(m.active, BoneFlags::FIXED_AXIS) && !m.asset.bone_flag(m.active, BoneFlags::IK);
    if !live || fixed || Rig::opened(app).is_some() {
        return;
    }
    let Some(centre) = spot(lens, rect, h.at) else { return };
    let size = lens.eye.distance(h.at) * app.studio.project.camera_now.fov * 0.001;
    let dots = size / lens.units_per_pixel(h.at, rect.height());
    let arms =
        [(Vec3::X, Color32::from_rgb(255, 0, 9)), (Vec3::Y, Color32::from_rgb(10, 255, 0)), (-Vec3::Z, Color32::from_rgb(0, 11, 255))];
    let mut arms = arms.map(|(along, color)| (h.at + h.axes * along * 2.55 * size, color));
    // Дальние рисуются раньше ближних.
    arms.sort_by(|a, b| lens.eye.distance_squared(b.0).total_cmp(&lens.eye.distance_squared(a.0)));
    for (end, color) in arms {
        if let Some(end) = spot(lens, rect, end) {
            for (width, color) in [(0.115, Color32::BLACK), (0.072, color)] {
                painter
                    .line_segment([centre, end], Stroke::new((width * dots).max(if color == Color32::BLACK { 2.5 } else { 1.2 }), color));
            }
        }
    }
    for (side, color) in [(0.274, Color32::BLACK), (0.235, Color32::from_rgb(254, 255, 0))] {
        painter.rect_filled(Rect::from_center_size(centre, Vec2::splat(side * dots)), 0.0, color);
    }
}

fn gizmo(app: &App, painter: &egui::Painter, rect: Rect, lens: &Lens, pointer: Option<Pos2>) {
    let Some(h) = handle(app) else { return };
    if app.is_legacy() {
        // Пока за рукоятку держатся, её не видно; камера и значки в углу её не прячут.
        let Some(c) = spot(lens, rect, h.at).filter(|_| !matches!(app.view.drag, Some(Drag::Hand(_)))) else { return };
        let hot = match pointer.and_then(|at| sign_at(app, rect, lens, at)) {
            Some(Drag::Hand(part)) => Some(part),
            _ => None,
        };
        match app.view.tool {
            Tool::Rotate if h.turns => hand::draw_turn(painter, c, hot),
            Tool::Move if h.moves => hand::draw_move(painter, c, hot),
            _ => {}
        }
        return;
    }
    let held = |axis: usize| matches!(app.view.drag, Some(Drag::Ring(a, _) | Drag::Arrow(a, _)) if a == axis);
    // У колец MMD свои цвета: X красное, Y синее, Z зелёное.
    match app.view.tool {
        Tool::Rotate if h.turns => {
            for (axis, (r, g, b)) in [(230, 30, 30), (40, 130, 230), (20, 210, 70)].into_iter().enumerate() {
                let line = ring(&h, lens, rect, axis);
                let strong = if held(axis) { 235 } else { 130 };
                painter.add(Shape::line(line, Stroke::new(9.0, Color32::from_rgba_unmultiplied(r, g, b, strong))));
            }
        }
        Tool::Move if h.moves => {
            for (axis, color) in [RED, GREEN, BLUE].into_iter().enumerate() {
                if let Some((from, to)) = arrow(&h, lens, rect, axis) {
                    let color = if held(axis) { color } else { color.gamma_multiply(0.75) };
                    painter.line_segment([from, to], Stroke::new(4.0, color));
                    let along = (to - from).normalized() * 12.0;
                    let head = vec![to + along, to + along.rot90() * 0.6, to - along.rot90() * 0.6];
                    painter.add(Shape::convex_polygon(head, color, Stroke::NONE));
                }
            }
        }
        _ => {}
    }
}

fn corners(app: &App, ui: &Ui, painter: &egui::Painter, rect: Rect, lens: &Lens) {
    if !app.is_legacy() && (rect.width() < 260.0 || rect.height() < 200.0) {
        return;
    }
    let k = grade(app, rect);
    let pointer = ui.input(|i| i.pointer.latest_pos());
    let font = theme::serif;
    let modern = app.settings.look == crate::settings::Look::Modern;
    let words = match (app.view.local, app.view.accessory) {
        (true, _) => t!("оси кости"),
        (_, true) => t!("оси аксессуара"),
        _ => t!("оси сцены"),
    };
    let zone = corner_words(rect, k);
    painter.text(
        zone.center(),
        Align2::CENTER_CENTER,
        words,
        if modern { FontId::proportional(16.0) } else { font(23.0 * k) },
        Color32::from_rgb(68, 78, 214),
    );
    let bone = handle(app);
    let stage = app.studio.target == Target::Stage;
    let (turning, moving) = able(app);
    let sign = pointer.filter(|_| !modern).and_then(|at| sign_at(app, rect, lens, at));
    for (turns, able) in [(true, turning), (false, moving)].into_iter().filter(|_| !modern) {
        for (axis, (letter, color)) in [("X", RED), ("Y", GREEN), ("Z", BLUE)].into_iter().enumerate() {
            let place = corner(rect, k, turns, axis);
            let hot = [sign, app.view.drag].contains(&Some(Drag::Corner(turns, axis)));
            hand::draw_sign(painter, place.center(), k, &hand::Sign { turns, letter, color, hot, able, camera: stage });
        }
    }
    if !modern {
        return;
    }
    for turns in [true, false] {
        let able = app.studio.target == Target::Stage || bone.as_ref().is_some_and(|h| if turns { h.turns } else { h.moves });
        for (axis, (letter, color)) in [("X", RED), ("Y", GREEN), ("Z", BLUE)].into_iter().enumerate() {
            let place = corner(rect, k, turns, axis);
            let hot = pointer.is_some_and(|p| place.contains(p)) || app.view.drag == Some(Drag::Corner(turns, axis));
            let grey = if hot { Color32::from_gray(60) } else { Color32::from_gray(120) };
            let c = place.center();
            let dark = Color32::from_gray(45);
            if turns {
                for (width, color) in [(6.5, dark), (4.0, grey)] {
                    painter.add(egui::epaint::EllipseShape {
                        center: c + vec2(0.0, 1.0),
                        radius: vec2(13.5, 10.0),
                        fill: Color32::TRANSPARENT,
                        stroke: Stroke::new(width, color),
                        angle: 0.0,
                    });
                }
            } else {
                for d in [vec2(1.0, 0.0), vec2(-1.0, 0.0), vec2(0.0, 1.0), vec2(0.0, -1.0)] {
                    let long = if d.x == 0.0 { 15.0 } else { 18.0 };
                    let (base, tip, side) = (c + d * (long - 7.0), c + d * long, vec2(d.y, d.x) * 6.0);
                    painter.line_segment([c, base], Stroke::new(6.0, dark));
                    painter.line_segment([c, base], Stroke::new(4.0, grey));
                    painter.add(Shape::convex_polygon(vec![tip, base + side, base - side], grey, Stroke::new(1.0, dark)));
                }
            }
            let color = if able { color } else { Color32::from_gray(150) };
            for shift in [vec2(-1.0, 0.0), vec2(1.0, 0.0), vec2(0.0, -1.0), vec2(0.0, 1.0)] {
                painter.text(c + shift, Align2::CENTER_CENTER, letter, font(30.0), Color32::from_gray(20));
            }
            painter.text(c, Align2::CENTER_CENTER, letter, font(30.0), color);
        }
    }
}

/// Место тела, которое идёт за костью.
fn beside_bone(app: &App, model: &mmd_scene::Model, bone: usize, body: &RigidBody) -> Option<Mat4> {
    let start = Mat4::from_rotation_translation(Quat::from_mat3(&pmx_render::shapes::rotation(body.rotation)), body.position.into());
    let rest = Mat4::from_translation(model.asset.pmx.bones.get(bone)?.position.into());
    Some(app.stage.bone(BoneRef { model: model.id, bone })? * rest.inverse() * start)
}

fn draw_body(painter: &egui::Painter, rect: Rect, lens: &Lens, body: &RigidBody, place: Mat4, color: [f32; 4]) {
    let still = RigidBody { position: [0.0; 3], rotation: [0.0; 3], ..body.clone() };
    let mut lines = Vec::new();
    pmx_render::shapes::body_lines(&still, color, &mut lines);
    let [r, g, b, _] = color.map(|c| (c * 255.0) as u8);
    let stroke = Stroke::new(1.0, Color32::from_rgb(r, g, b));
    for pair in lines.as_chunks::<2>().0 {
        let ends = [&pair[0], &pair[1]].map(|v| spot(lens, rect, place.transform_point3(v.position.into())));
        if let [Some(a), Some(b)] = ends {
            painter.line_segment([a, b], stroke);
        }
    }
}

fn bodies(app: &App, painter: &egui::Painter, rect: Rect, lens: &Lens) {
    for model in app.studio.project.models.iter().filter(|m| m.now.show.visible) {
        for (i, body) in model.asset.pmx.rigid_bodies.iter().enumerate() {
            let placed = if app.physics() == PhysicsMode::Never { None } else { app.stage.body(model.id, i) };
            let follow = || beside_bone(app, model, usize::try_from(body.bone).ok()?, body);
            let Some(place) = placed.or_else(follow) else { continue };
            let color = match body.mode {
                BodyMode::Static => [0.61, 1.0, 0.0, 1.0],
                BodyMode::Dynamic => [1.0, 0.0, 0.0, 1.0],
                _ => [1.0, 0.6, 0.0, 1.0],
            };
            draw_body(painter, rect, lens, body, place, color);
        }
    }
}

/// Тела и соединения открытого окна прежнего вида поверх модели: тела — где их кости, соединения — где стоят в файле.
fn shapes(app: &App, rig: &Rig, painter: &egui::Painter, rect: Rect, lens: &Lens) {
    let Some(model) = app.studio.model() else { return };
    for (i, body) in rig.bodies.iter().enumerate() {
        if let Some(place) = beside_bone(app, model, usize::try_from(body.bone).unwrap_or(0), body) {
            draw_body(painter, rect, lens, body, place, rig.body_color(i));
        }
    }
    let chosen = rig.chosen_joint();
    let others = (0..rig.joints.len()).filter(|i| Some(*i) != chosen);
    for i in others.chain(chosen) {
        let Some(joint) = rig.joints.get(i) else { continue };
        let turn = pmx_render::shapes::rotation(joint.rotation);
        let mark = Mark { at: joint.position.into(), turn, painter, rect, lens };
        if Some(i) == chosen { mark.axes() } else { mark.cube(0.15, 0.18) }
    }
}

/// Метка соединения.
struct Mark<'a> {
    at: Vec3,
    turn: Mat3,
    painter: &'a egui::Painter,
    rect: Rect,
    lens: &'a Lens,
}

impl Mark<'_> {
    /// Жёлтый кубик в чёрном: половина его стороны и половина стороны с каймой.
    fn cube(&self, half: f32, edge: f32) {
        // Кайма у MMD — изнанка кубика побольше.
        for (half, front, color) in [(edge, false, Color32::BLACK), (half, true, Color32::from_rgb(255, 255, 0))] {
            for axis in 0..3 {
                for side in [-half, half] {
                    let (mut middle, mut u, mut v) = (Vec3::ZERO, Vec3::ZERO, Vec3::ZERO);
                    (middle[axis], u[(axis + 1) % 3], v[(axis + 2) % 3]) = (side, half, half);
                    let seen = (self.lens.eye - self.at - self.turn * middle).dot(self.turn * middle) > 0.0;
                    let corners = [u + v, u - v, -u - v, v - u].map(|c| spot(self.lens, self.rect, self.at + self.turn * (middle + c)));
                    if let ([Some(a), Some(b), Some(c), Some(d)], true) = (corners, seen == front) {
                        self.painter.add(Shape::convex_polygon(vec![a, b, c, d], color, Stroke::NONE));
                    }
                }
            }
        }
    }

    /// Оси выбранного соединения: X красная, Y зелёная, Z синяя и смотрит назад.
    fn axes(&self) {
        const LONG: f32 = 3.8;
        let size = 1.0 / self.lens.units_per_pixel(self.at, self.rect.height());
        let away = |axis: Vec3| (self.at + axis - self.lens.eye).length();
        let mut axes = [
            (self.turn * Vec3::X * LONG, Color32::from_rgb(255, 0, 9)),
            (self.turn * Vec3::Y * LONG, Color32::from_rgb(10, 255, 0)),
            (self.turn * Vec3::NEG_Z * LONG, Color32::from_rgb(0, 11, 255)),
        ];
        axes.sort_by(|a, b| away(b.0).total_cmp(&away(a.0)));
        let middle = (self.at - self.lens.eye).length();
        let line = |axis: Vec3, color: Color32| {
            if let (Some(from), Some(to)) = (spot(self.lens, self.rect, self.at), spot(self.lens, self.rect, self.at + axis)) {
                for (width, color) in [(0.18, Color32::BLACK), (0.11, color)] {
                    self.painter.line_segment([from, to], Stroke::new((width * size).max(1.0), color));
                }
            }
        };
        let (far, near): (Vec<_>, Vec<_>) = axes.into_iter().partition(|(axis, _)| away(*axis) >= middle);
        far.into_iter().for_each(|(axis, color)| line(axis, color));
        self.cube(0.18, 0.21);
        near.into_iter().for_each(|(axis, color)| line(axis, color));
    }
}

/// Поставить камеру с одной из сторон. При правке модели вид ещё и возвращается на место.
pub fn side(app: &mut App, degrees: [f32; 2]) {
    // Пока вид ведёт кость правимой модели, кнопки вида в MMD ничего не делают.
    if app.play.is_none() && is_led(app) {
        return;
    }
    touch_camera(app);
    // Вид снизу у модели MMD ставит ближе прочих.
    let near = degrees[0] < 0.0 && app.is_legacy() && app.studio.target != Target::Stage;
    let level = degrees[0] == 0.0;
    let kept = keeps_distance(app);
    let project = &mut app.studio.project;
    let camera = &mut project.camera_now;
    camera.set_angles([degrees[0], degrees[1], 0.0]);
    if !kept {
        camera.distance = if near { -30.0 } else { -45.0 };
    }
    if app.studio.target != Target::Stage {
        let up = if level && project.settings.pivot != Pivot::Bone { 10.0 } else { 0.0 };
        camera.follow = None;
        camera.target = project.pivot + camera.turn() * Vec3::Y * up;
    }
}

/// Для чего отсчитана точка вращения вида: вид следует за ней, только пока выбрано то же самое.
#[derive(Clone, Copy, PartialEq)]
pub struct Held {
    target: Target,
    pivot: Pivot,
    bone: Option<usize>,
}

impl Held {
    pub fn of(app: &App) -> Self {
        let pivot = app.studio.project.settings.pivot;
        let bone = app.studio.model().filter(|_| pivot == Pivot::Bone).map(|m| m.active);
        Self { target: app.studio.target, pivot, bone }
    }
}

/// При правке модели вид стоит на месте или идёт за моделью либо костью — галочки «model» и «bone».
pub fn hold(app: &mut App) {
    let Target::Model(id) = app.studio.target else {
        app.held = None;
        return;
    };
    if app.view.edited.replace(id) != Some(id) || app.held.is_none() {
        // У MMD выбранные оси сцены остаются и у другой модели, а «аксессуар» сменяют оси кости.
        app.view.local |= app.view.accessory || !app.is_legacy();
    }
    app.view.accessory = false;
    let Some(pose) = app.stage.pose(id) else { return };
    let held = Held::of(app);
    let bone = match held.pivot {
        Pivot::Origin => None,
        Pivot::Model => Some(app.studio.model().and_then(|m| m.asset.bone("センター")).unwrap_or(0)),
        Pivot::Bone => held.bone,
    };
    let point = bone.and_then(|b| pose.global.get(b)).map_or(Vec3::ZERO, |m| m.w_axis.truncate());
    if !point.is_finite() {
        return;
    }
    if app.studio.holds_stage() && app.studio.project.camera_now.follow.is_some() {
        app.hold_camera(None);
    }
    let project = &mut app.studio.project;
    if app.held.replace(held) == Some(held) && !project.settings.tracking {
        project.camera_now.target += point - project.pivot;
    }
    project.pivot = point;
}

/// Повернуть вид мышью. Камера сцены вращается вокруг своей точки, а при правке модели, как в MMD, —
/// вокруг начала координат, модели или кости.
fn swing(app: &mut App, by: Vec2) {
    let project = &mut app.studio.project;
    let camera = &mut project.camera_now;
    if app.studio.target == Target::Stage || camera.follow.is_some() {
        return orbit(camera, by);
    }
    let place = camera.turn().inverse() * (camera.target - project.pivot);
    orbit(camera, by);
    camera.target = project.pivot + camera.turn() * Vec3::new(place.x, place.y, 0.0);
    camera.distance += place.z;
}

pub fn full_screen(app: &mut App, ui: &mut Ui) {
    let area = ui.max_rect();
    show(app, ui, area, 0);
}

fn apart_id() -> egui::ViewportId {
    egui::ViewportId::from_hash_of("отдельное окно")
}

/// Отдельное окно с картинкой: например, на втором экране.
pub fn separate(app: &mut App, ctx: &egui::Context) {
    if !app.view.separate {
        return keep_apart(app);
    }
    let level = if app.view.on_top { egui::WindowLevel::AlwaysOnTop } else { egui::WindowLevel::Normal };
    let size = app.studio.project.settings.size.map(|v| v as f32);
    let builder = egui::ViewportBuilder::default()
        .with_title(if app.is_legacy() { crate::app::APP_NAME.to_owned() } else { t!("{}: картинка", crate::app::APP_NAME) })
        .with_inner_size(size)
        .with_window_level(level);
    let legacy = app.is_legacy();
    let builder = if legacy { reopened(app, builder) } else { builder };
    ctx.show_viewport_immediate(apart_id(), builder, |ui, class| {
        let area = ui.max_rect();
        if legacy {
            if class == egui::ViewportClass::Immediate {
                listen(app, ui.ctx());
            }
            crate::legacy::apart(app, ui);
        } else {
            show(app, ui, area, 1);
        }
        if ui.input(|i| i.viewport().close_requested()) {
            app.view.separate = false;
            ui.ctx().request_repaint_of(egui::ViewportId::ROOT);
        }
    });
}

/// Отдельное окно MMD открывается там, где его закрыли. Просят об этом каждый кадр об одном и том же, иначе
/// окно не дало бы себя сдвинуть.
fn reopened(app: &mut App, builder: egui::ViewportBuilder) -> egui::ViewportBuilder {
    let first = Place { at: [92.0, 69.0], size: [770.0, 480.0], maximized: false };
    let last = app.settings.apart.unwrap_or(first);
    let [opened, _] = *app.view.apart.get_or_insert([last; 2]);
    let builder = builder.with_inner_size(opened.size).with_maximized(opened.maximized);
    if sabi_ui::native::is_on_screen(opened.at, opened.size[0]) { builder.with_position(opened.at) } else { builder }
}

/// Запомнить, где стоит или стояло отдельное окно.
pub fn keep_apart(app: &mut App) {
    if let Some([_, now]) = app.view.apart.take() {
        app.settings.apart = Some(now);
    }
}

/// Отдельное окно слушает те же клавиши и брошенные файлы, что и главное.
fn listen(app: &mut App, ctx: &egui::Context) {
    crate::app::leave_buttons(ctx);
    app.pressed_outside |= ctx.input(|i| i.pointer.any_down());
    app.drops(ctx);
    app.walk_fields(ctx);
    app.keys(ctx);
    sabi_ui::pane::hold(ctx, app.dialogs.iter().any(|d| d.waits(true)));
    if let Some([_, now]) = &mut app.view.apart
        && let Some(place) = ctx.input(|i| Place::of(i.viewport(), Some(*now)))
    {
        *now = place;
    }
}

#[cfg(test)]
mod tests {
    use super::{Beat, playing_digits};

    /// Число меняется раз в секунду, а недобранные до 30 и 60 округляются.
    #[test]
    fn frames_are_counted_by_whole_seconds() {
        let mut beat = Beat::default();
        assert_eq!(beat.text(false), None);
        let run = |beat: &mut Beat, fps: f32, seconds: f32| (0..(fps * seconds) as u32).for_each(|_| beat.step(1.0 / fps));
        run(&mut beat, 59.5, 0.9);
        assert_eq!(beat.text(true), None, "секунда ещё не прошла");
        run(&mut beat, 59.5, 2.0);
        assert_eq!(beat.text(false).as_deref(), Some(" 60"));
        assert_eq!(beat.text(true).as_deref(), Some(" --"));
        run(&mut beat, 144.5, 2.5);
        assert_eq!(beat.text(false).as_deref(), Some("144"));
        beat.step(1.5);
        beat.step(1.5);
        assert_eq!(beat.text(true), None, "и без экономии, и с ней");
    }

    /// До тысячного кадра слово и время стоят на месте, а число прижато к ним. После часа минуты начинаются заново.
    #[test]
    fn the_caption_of_playback_stands_still() {
        let read = |at| {
            let (word, cells) = playing_digits(at);
            (word, cells.iter().map(|c| c.1).collect::<String>(), cells[0].0)
        };
        assert_eq!(read(7), (55.0, "7000000".to_owned(), 39.0));
        assert_eq!(read(45), (55.0, "45000001".to_owned(), 27.0));
        assert_eq!(read(450), (55.0, "450000015".to_owned(), 15.0));
        assert_eq!(read(1000), (67.0, "1000000033".to_owned(), 15.0));
        assert_eq!(read(65 * 60 * 30).1, "117000010500");
        let places: Vec<f32> = playing_digits(7).1[1..].iter().map(|c| c.0 - 55.0).collect();
        assert_eq!(places, [75.0, 87.0, 111.5, 123.5, 148.0, 160.0]);
    }
}
