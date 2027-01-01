//! Модели, которые плагины старого редактора ставят в 3D-вид рядом с основной
//! («Линейка», «Доска с рисунком»), и события мыши и клавиш для этих плагинов.
//!
//! События уходят хозяину плагинов по одному: следующее ждёт, пока плагин
//! ответит на прошлое. Так он успевает переставить 3D-курсор при нажатии, и
//! перетаскивание считается уже от нового места.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use pmx_anim::BoneShift;
use pmx_render::glam::{Mat4, Quat, Vec2, Vec4};
use pmx_render::pick::hit;
use pmx_render::{Guest, GuestView, Layer, Strokes, TextureKey};

use super::*;

/// Номера событий, которые понимают плагины.
mod kind {
    pub const CLICK: u32 = 0;
    pub const DOUBLE_CLICK: u32 = 1;
    pub const MOVE: u32 = 2;
    pub const DOWN: u32 = 3;
    pub const UP: u32 = 4;
    pub const WHEEL: u32 = 5;
    pub const KEY_DOWN: u32 = 11;
    pub const KEY_UP: u32 = 12;
    pub const SELECTED: u32 = 21;
    pub const CHANGED: u32 = 22;
    pub const UNDO: u32 = 23;
    pub const REDO: u32 = 24;
    pub const MODEL_OVER: u32 = 1011;
    pub const MODEL_DOWN: u32 = 1012;
    pub const MODEL_UP: u32 = 1013;
    pub const MODEL_ENTER: u32 = 1014;
    pub const MODEL_LEAVE: u32 = 1015;
    pub const MODEL_DRAG: u32 = 1016;
    pub const MODEL_DRAG_END: u32 = 1017;
    pub const MODEL_CLICK: u32 = 1018;
    pub const MODEL_DOUBLE_CLICK: u32 = 1019;
}

/// Больше картинки плагины не рисуют, а размер приходит снаружи.
const LARGEST_PICTURE: u32 = 8192;
/// Дольше этого плагин отвечает, только если открыл своё окно: события, накопленные за это время, ему не нужны.
const LONG_ANSWER: Duration = Duration::from_secs(1);

struct GuestModel {
    name: String,
    pmx: Pmx,
    world: Mat4,
    visible: bool,
    lit: bool,
    depth: bool,
    top: bool,
    /// 0 — стоит как поставили, 1 — всегда лицом к камере, 2 — поворачивается к ней вокруг вертикали.
    billboard: u8,
    /// Есть у моделей, которым плагин двигает кости и морфы.
    rig: Option<Rig>,
    shifts: Vec<BoneShift>,
    weights: Vec<f32>,
    pose: Option<Pose>,
    posed: Vec<Deformed>,
    /// Вершины на своих местах: по ним ищут модель под мышью.
    points: Vec<[f32; 3]>,
    /// Ключ каждого материала: по нему плагин узнаёт, что задели мышью. 0 — ничего.
    keys: Vec<u32>,
    /// Материалы с картинкой, нарисованной плагином.
    drawn: BTreeSet<usize>,
    /// Материалы, какими они нарисованы.
    look: Vec<MaterialDesc>,
    gpu: Guest,
}

impl GuestModel {
    fn layer(&self) -> Layer {
        match (self.top, self.depth) {
            (true, _) => Layer::Top,
            (false, true) => Layer::Scene,
            (false, false) => Layer::Flat,
        }
    }

    fn world(&self, camera: &Mat4) -> Mat4 {
        // Поворот, обратный повороту камеры, ставит модель лицом к ней.
        let facing = Mat4::from_mat3(pmx_render::glam::Mat3::from_mat4(*camera)).transpose();
        let turn = match self.billboard {
            1 => facing,
            2 => {
                let forward = facing.z_axis;
                Mat4::from_rotation_y(forward.x.atan2(forward.z))
            }
            _ => return self.world,
        };
        let mut world = self.world;
        world.w_axis = Vec4::W;
        world = turn * world;
        world.w_axis = self.world.w_axis;
        world
    }

    fn materials(&self) -> Vec<MaterialDesc> {
        let mut list = self.pose.as_ref().map_or_else(|| describe_materials(&self.pmx), |pose| posed_materials(&self.pmx, pose));
        for (i, desc) in list.iter_mut().enumerate() {
            if self.drawn.contains(&i) {
                desc.texture = Some(TextureKey::Given(i));
            }
        }
        list
    }

    /// Материал под указателем и расстояние до него.
    fn hit(&self, spot: &Spot, camera: &Mat4, dot: f32) -> Option<(usize, f32)> {
        let world = self.world(camera);
        let back = world.inverse();
        if !back.is_finite() {
            return None;
        }
        let (origin, direction) = spot.view.ray(spot.local);
        // Луч переводится к модели, а не модель к лучу: длина направления при этом меняется вместе с ней.
        let ray = (back.transform_point3(origin), back.transform_vector3(direction));
        let place = |v: u32| {
            let at = world.transform_point3((*self.points.get(v as usize)?).into());
            Some((spot.view.project(at.into())?, origin.distance(at)))
        };
        let near = |a: Option<f32>, b: f32| Some(a.map_or(b, |a| a.min(b)));
        let distance = |desc: &MaterialDesc| match &desc.strokes {
            Strokes::Faces => {
                let faces = self.pmx.faces.get(desc.index_start as usize..(desc.index_start + desc.index_count) as usize)?;
                hit(ray, &self.points, faces.as_chunks::<3>().0.iter().copied().enumerate()).map(|(_, far)| far)
            }
            Strokes::Points(runs) => {
                let side = (desc.edge_size * dot * 0.5).max(1.0);
                let touched =
                    runs.iter().cloned().flatten().filter_map(place).filter(|(at, _)| (*at - spot.local).abs().max_element() <= side);
                touched.fold(None, |best, (_, far)| near(best, far))
            }
            Strokes::Lines(edges) => edges.iter().fold(None, |best, [a, b]| {
                let (Some((a, far_a)), Some((b, far_b))) = (place(*a), place(*b)) else { return best };
                let along = ((spot.local - a).dot(b - a) / (b - a).length_squared().max(1e-6)).clamp(0.0, 1.0);
                // По линии толщиной в точку иначе не попасть.
                if a.lerp(b, along).distance(spot.local) <= 3.0 { near(best, far_a + (far_b - far_a) * along) } else { best }
            }),
        };
        let found = self.look.iter().enumerate().filter_map(|(i, desc)| Some((i, distance(desc)?)));
        // Что нарисовано позже, то при равной глубине и видно. Точки и линии сходятся в одних вершинах
        // не с точностью до знака, поэтому для них «равная» — с небольшим запасом.
        found.fold(None, |best: Option<(usize, f32)>, (i, far)| {
            let Some((old, nearest)) = best else { return Some((i, far)) };
            let solid = [i, old].iter().all(|m| self.look[*m].strokes == Strokes::Faces);
            let limit = if solid { nearest } else { nearest * 1.005 };
            if far <= limit { Some((i, far)) } else { best }
        })
    }
}

/// Место указателя: точка для плагина и всё, чтобы найти её в сцене.
#[derive(Clone, Copy)]
struct Spot {
    /// Точка 3D-вида, как её видит плагин.
    at: [i32; 2],
    local: Vec2,
    view: PickView,
}

impl Spot {
    /// Точка сцены под указателем: на плоскости экрана, проведённой через 3D-курсор.
    fn point(&self, cursor: Vec3) -> Vec3 {
        let ((origin, direction), forward) = (self.view.ray(self.local), self.view.forward());
        let slope = direction.dot(forward);
        if slope.abs() < 1e-6 { Vec3::ZERO } else { origin + direction * ((cursor - origin).dot(forward) / slope) }
    }
}

/// Модель плагина и ключ её материала.
type Target = (u32, u32);

struct MouseEvent {
    kind: u32,
    target: Option<Target>,
    button: usize,
    clicks: u8,
    wheel: i32,
    spot: Spot,
    modifiers: egui::Modifiers,
    /// Откуда тянут.
    from: Option<Spot>,
}

enum GuestEvent {
    Mouse(Box<MouseEvent>),
    /// Номер события и его число: клавиша или вид выбранного.
    Plain(u32, u32),
}

impl GuestEvent {
    /// Из подряд идущих движений мыши важно только последнее.
    fn replaces(&self, old: &GuestEvent) -> bool {
        let (GuestEvent::Mouse(new), GuestEvent::Mouse(old)) = (self, old) else { return false };
        matches!(new.kind, kind::MOVE | kind::MODEL_OVER | kind::MODEL_DRAG)
            && (new.kind, new.target, new.button) == (old.kind, old.target, old.button)
    }
}

/// Что было с моделью в прошлый раз, чтобы сообщить плагинам об изменениях.
#[derive(Clone, Default, PartialEq)]
struct Seen {
    revision: u64,
    /// По этому видно, что выбор вершин и граней пора сравнить.
    choice: (u64, bool),
    vertices: Vec<usize>,
    faces: Vec<usize>,
    objects: [Vec<usize>; 3],
    anchors: BTreeSet<(usize, usize)>,
}

impl Seen {
    /// Чей выбор сменился: плагины знают вершины, грани, кости, тела, соединения и точки анкеров по этим числам.
    fn chosen_since(&self, old: &Seen) -> impl Iterator<Item = u32> + use<> {
        let [bones, bodies, joints] = [0, 1, 2].map(|n| self.objects[n] != old.objects[n]);
        let changed = [self.vertices != old.vertices, self.faces != old.faces, bones, bodies, joints, self.anchors != old.anchors];
        [1, 2, 4, 8, 16, 32].into_iter().zip(changed).filter(|(_, changed)| *changed).map(|(flag, _)| flag)
    }
}

#[derive(Default)]
pub(super) struct Guests {
    models: BTreeMap<u32, GuestModel>,
    last_id: u32,
    last_key: u32,
    /// Сколько плагинов слушают сам 3D-вид и какие модели слушают мышь.
    views: usize,
    heard: BTreeSet<u32>,
    queue: VecDeque<GuestEvent>,
    /// Когда ушло событие, на которое ещё не ответили.
    sent: Option<Instant>,
    /// Модель под указателем.
    under: Option<Target>,
    /// Что тянут каждой из трёх кнопок.
    drags: [Option<(Target, Spot)>; 3],
    /// Где это началось в сцене: известно, когда плагин ответит на нажатие.
    starts: [Option<Vec3>; 3],
    pressed: [bool; 3],
    /// Последнее нажатие: кнопка, время, место. Второе рядом с ним — двойной щелчок.
    last_press: Option<(usize, f64, egui::Pos2)>,
    clicks: u8,
    /// Куда мышь сдвинулась в том же кадре, в котором нажали левую кнопку.
    late: Option<egui::Pos2>,
    /// Левый верхний угол 3D-вида на экране.
    screen: egui::Pos2,
    /// Масштаб интерфейса: плагины считают точки без него.
    zoom: f32,
    /// Сколько точек экрана в одном пикселе точечного материала.
    dot: f32,
    seen: Option<Seen>,
}

impl Guests {
    /// Нужны ли кому-нибудь события мыши.
    pub fn listening(&self) -> bool {
        self.views > 0 || !self.heard.is_empty()
    }

    /// Ждёт ли плагин, занятый событием, ответов редактора. Если он молчит долго, у него открыто своё окно.
    pub fn answering(&self) -> bool {
        self.sent.is_some_and(|at| at.elapsed() < Duration::from_millis(200))
    }

    /// Модели для отрисовки глазами этой камеры.
    pub fn views(&self, camera: &Mat4) -> Vec<GuestView<'_>> {
        let shown = self.models.values().filter(|m| m.visible);
        shown.map(|m| GuestView { guest: &m.gpu, world: m.world(camera), lit: m.lit, layer: m.layer() }).collect()
    }

    /// Что из слушающего мышь видно в этой точке.
    fn find(&self, spot: &Spot, camera: &Mat4) -> Option<Target> {
        let hits = |layer| {
            // Новые модели рисуются поверх старых.
            let models = self.models.iter().rev().filter(move |(_, m)| m.visible && m.layer() == layer);
            models.filter_map(move |(id, m)| m.hit(spot, camera, self.dot).map(|(material, far)| (*id, m, material, far)))
        };
        let scene = || hits(Layer::Scene).min_by(|a, b| a.3.total_cmp(&b.3));
        let (id, model, material, _) = hits(Layer::Top).next().or_else(scene).or_else(|| hits(Layer::Flat).next())?;
        let key = model.keys.get(material).copied().filter(|k| *k != 0)?;
        self.heard.contains(&id).then_some((id, key))
    }

    fn push(&mut self, event: GuestEvent) {
        if self.queue.back().is_some_and(|old| event.replaces(old)) {
            self.queue.pop_back();
        }
        self.queue.push_back(event);
    }

    fn drop_model(&mut self, id: u32) {
        self.models.remove(&id);
        self.heard.remove(&id);
        self.under = self.under.filter(|(under, _)| *under != id);
        for drag in &mut self.drags {
            *drag = drag.filter(|((dragged, _), _)| *dragged != id);
        }
        self.queue.retain(|e| !matches!(e, GuestEvent::Mouse(m) if m.target.is_some_and(|(t, _)| t == id)));
    }
}

/// Кнопка мыши: её место в списках и номер, под которым её знают плагины.
fn button_index(button: egui::PointerButton) -> Option<usize> {
    match button {
        egui::PointerButton::Primary => Some(0),
        egui::PointerButton::Secondary => Some(1),
        egui::PointerButton::Middle => Some(2),
        _ => None,
    }
}

const BUTTONS: [u32; 3] = [0x10_0000, 0x20_0000, 0x40_0000];

/// Номер клавиши в Windows вместе с Shift, Ctrl и Alt. Нужен, только когда саму Windows спросить нельзя.
fn key_code(key: egui::Key, modifiers: egui::Modifiers) -> Option<u32> {
    use egui::Key;
    let code = match key {
        Key::ArrowLeft => 37,
        Key::ArrowUp => 38,
        Key::ArrowRight => 39,
        Key::ArrowDown => 40,
        Key::Backspace => 8,
        Key::Tab => 9,
        Key::Enter => 13,
        Key::Escape => 27,
        Key::Space => 32,
        Key::PageUp => 33,
        Key::PageDown => 34,
        Key::End => 35,
        Key::Home => 36,
        Key::Insert => 45,
        Key::Delete => 46,
        Key::ShiftLeft | Key::ShiftRight => 16,
        Key::ControlLeft | Key::ControlRight => 17,
        Key::AltLeft | Key::AltRight => 18,
        Key::Colon | Key::Semicolon => 186,
        Key::Plus | Key::Equals => 187,
        Key::Comma => 188,
        Key::Minus => 189,
        Key::Period => 190,
        Key::Slash | Key::Questionmark => 191,
        Key::Backtick => 192,
        Key::OpenBracket | Key::OpenCurlyBracket => 219,
        Key::Backslash | Key::Pipe => 220,
        Key::CloseBracket | Key::CloseCurlyBracket => 221,
        Key::Quote => 222,
        other => match other.name().as_bytes() {
            [c @ (b'0'..=b'9' | b'A'..=b'Z')] => u32::from(*c),
            [b'F', number @ ..] => 111 + std::str::from_utf8(number).ok()?.parse::<u32>().ok().filter(|n| (1..=24).contains(n))?,
            _ => return None,
        },
    };
    Some(code | u32::from(modifiers.shift) << 16 | u32::from(modifiers.command) << 17 | u32::from(modifiers.alt) << 18)
}

fn floats<const N: usize>(text: &str) -> Option<[f32; N]> {
    bridge::numbers::<f32>(text).try_into().ok().filter(|v: &[f32; N]| v.iter().all(|x| x.is_finite()))
}

fn words(values: impl IntoIterator<Item = f32>) -> Vec<String> {
    vec![bridge::joined(values)]
}

impl App {
    /// Команда плагина о его модели. Пустой ответ значит, что такой модели, кости или материала нет.
    pub(super) fn guest_command(&mut self, words_in: &[&str], ctx: &egui::Context) -> Result<Vec<String>, String> {
        let word = |i: usize| words_in.get(i).copied().unwrap_or_default();
        let number = |i: usize| word(i).parse::<usize>().unwrap_or(usize::MAX);
        let nothing = || Ok(vec![String::new()]);
        ctx.request_repaint();
        match word(0) {
            "add" => return self.add_guest(word(1), word(2), word(3), word(4), word(5) == "1", word(6) == "1"),
            "find" => {
                let matches = |name: &str| if word(2) == "1" { name.contains(word(1)) } else { name == word(1) };
                let found = self.guests.models.iter().filter(|(_, m)| matches(&m.name)).map(|(id, _)| *id);
                return Ok(vec![bridge::joined(found)]);
            }
            "listen" => {
                match word(1) {
                    "views" => self.guests.views = word(2).parse().unwrap_or(0),
                    _ => self.guests.heard = bridge::numbers(word(2)).into_iter().collect(),
                }
                return Ok(Vec::new());
            }
            _ => {}
        }
        let id = word(1).parse().unwrap_or(0);
        if word(0) == "drop" {
            self.guests.drop_model(id);
            return Ok(Vec::new());
        }
        let key = self.guests.last_key + 1;
        let Some(model) = self.guests.models.get_mut(&id) else { return nothing() };
        let (device, queue) = (&self.gpu.device, &self.gpu.queue);
        let mut repaint_materials = false;
        match word(0) {
            "name" => return Ok(vec![model.name.clone()]),
            "flag" => {
                let place = match word(2) {
                    "visible" => &mut model.visible,
                    "light" => &mut model.lit,
                    "depth" => &mut model.depth,
                    _ => &mut model.top,
                };
                if !word(3).is_empty() {
                    *place = word(3) == "1";
                }
                return Ok(vec![u8::from(*place).to_string()]);
            }
            "world" => {
                if let Some(world) = floats::<16>(word(2)) {
                    model.world = Mat4::from_cols_array(&world);
                }
                return Ok(words(model.world.to_cols_array()));
            }
            "billboard" => model.billboard = word(2).parse().unwrap_or(0),
            // Растяжение, поворот и сдвиг: пустое слово оставляет прежнее значение.
            "bone" => {
                if let Some(shift) = model.shifts.get_mut(number(2)) {
                    if let Some(scale) = floats::<3>(word(3)) {
                        shift.scale = scale.into();
                    }
                    if let Some(turn) = floats::<4>(word(4)).map(Quat::from_array).filter(|q| q.length_squared() > 1e-12) {
                        shift.rotation = turn.normalize();
                    }
                    if let Some(offset) = floats::<3>(word(5)) {
                        shift.translation = offset.into();
                    }
                }
            }
            "morph" => {
                if let (Some(weight), Some([value])) = (model.weights.get_mut(number(2)), floats::<1>(word(3))) {
                    *weight = value;
                }
            }
            "rest" if word(2) == "bones" => model.shifts.fill(BoneShift::default()),
            "rest" => model.weights.fill(0.0),
            "pose" => {
                if let Some(rig) = &model.rig {
                    let pose = rig.pose_shifted(&model.pmx, &model.shifts, &model.weights);
                    model.posed = pmx_anim::deform(&model.pmx, &pose);
                    model.points = model.posed.iter().map(|d| d.position).collect();
                    self.renderer.write_vertices(queue, &model.gpu.model, &posed_vertices(&model.pmx, &model.posed));
                    model.pose = Some(pose);
                    model.look = model.materials();
                    self.renderer.write_material_colors(queue, &model.gpu.model, &model.look);
                }
            }
            "keys" => {
                let chosen: Vec<usize> = bridge::numbers(word(2));
                for (i, place) in model.keys.iter_mut().enumerate() {
                    if chosen.is_empty() || chosen.contains(&i) {
                        *place = key;
                    }
                }
                self.guests.last_key = key;
                return Ok(vec![key.to_string()]);
            }
            "unkey" => {
                let old = word(2).parse().unwrap_or(0);
                let known = old != 0 && model.keys.contains(&old);
                model.keys.iter_mut().filter(|k| **k == old).for_each(|k| *k = 0);
                return Ok(vec![u8::from(known).to_string()]);
            }
            "point" => return model.points.get(number(2)).map_or_else(nothing, |p| Ok(words(*p))),
            "normal" => {
                let rest = || model.pmx.vertices.get(number(2)).map(|v| v.normal);
                return model.posed.get(number(2)).map(|d| d.normal).or_else(rest).map_or_else(nothing, |n| Ok(words(n)));
            }
            "joint" => {
                let rest = || model.pmx.bones.get(number(2)).map(|b| b.position);
                let posed = model.pose.as_ref().and_then(|p| p.global.get(number(2))).map(|m| m.w_axis.truncate().to_array());
                return posed.or_else(rest).map_or_else(nothing, |p| Ok(words(p)));
            }
            "matrix" => {
                let rest = || model.pmx.bones.get(number(2)).map(|_| Mat4::IDENTITY);
                let posed = model.pose.as_ref().and_then(|p| p.skin.get(number(2)).copied());
                return posed.or_else(rest).map_or_else(nothing, |m| Ok(words(m.to_cols_array())));
            }
            "color" => {
                if let (Some(material), Some([r, g, b, a])) = (model.pmx.materials.get_mut(number(2)), floats::<4>(word(4))) {
                    match word(3) {
                        "0" => material.diffuse = [r, g, b, a],
                        "1" => (material.specular, material.specular_power) = ([r, g, b], a),
                        "2" => material.ambient = [r, g, b],
                        _ => material.edge_color = [r, g, b, a],
                    }
                    repaint_materials = true;
                }
            }
            "edge" => {
                if let (Some(material), Some([size])) = (model.pmx.materials.get_mut(number(2)), floats::<1>(word(4))) {
                    material.flags.set(pmx::MaterialFlags::EDGE, word(3) == "1");
                    material.edge_size = size;
                    repaint_materials = true;
                }
            }
            "sides" => {
                if let Some(material) = model.pmx.materials.get_mut(number(2)) {
                    material.flags.set(pmx::MaterialFlags::DOUBLE_SIDED, word(3) == "1");
                    repaint_materials = true;
                }
            }
            "picture" => {
                let (width, height) = (word(3).parse::<u32>().unwrap_or(0), word(4).parse::<u32>().unwrap_or(0));
                let fits = |side: u32| (1..=LARGEST_PICTURE).contains(&side);
                if number(2) >= model.pmx.materials.len() || !fits(width) || !fits(height) {
                    return nothing();
                }
                let mut pixels = match word(5) {
                    "" => vec![0; width as usize * height as usize * 4],
                    path => take_file(path)?,
                };
                // Windows хранит цвет в порядке «синий, зелёный, красный».
                pixels.as_chunks_mut::<4>().0.iter_mut().for_each(|p| p.swap(0, 2));
                self.renderer.give_texture(device, queue, &mut model.gpu.model, number(2), (width, height), &pixels);
                model.drawn.insert(number(2));
                repaint_materials = true;
            }
            other => return Err(t!("плагин попросил то, чего здесь нет: {}", other)),
        }
        if repaint_materials {
            model.look = model.materials();
            self.renderer.set_materials(device, &mut model.gpu.model, &model.look);
        }
        Ok(Vec::new())
    }

    fn add_guest(&mut self, path: &str, dir: &str, name: &str, world: &str, visible: bool, moving: bool) -> Result<Vec<String>, String> {
        let pmx = Pmx::from_bytes(&take_file(path)?).map_err(|e| e.to_string())?;
        let dir = PathBuf::from(dir);
        // Плагин может назвать и саму папку, и файл модели в ней.
        let dir = if dir.is_dir() { dir } else { dir.parent().map(Path::to_owned).unwrap_or_default() };
        let options =
            PrepareOptions { max_texture_size: LARGEST_PICTURE.min(self.prepare_options().max_texture_size), ..self.prepare_options() };
        let gpu = self.renderer.guest(&self.gpu.device, &self.gpu.queue, &pmx_render::prepare(&pmx, &dir, &options));
        self.guests.last_id += 1;
        let id = self.guests.last_id;
        let model = GuestModel {
            name: name.to_owned(),
            world: floats::<16>(world).map_or(Mat4::IDENTITY, |m| Mat4::from_cols_array(&m)),
            visible,
            lit: false,
            depth: true,
            top: false,
            billboard: 0,
            rig: moving.then(|| Rig::new(&pmx)),
            shifts: if moving { vec![BoneShift::default(); pmx.bones.len()] } else { Vec::new() },
            weights: if moving { vec![0.0; pmx.morphs.len()] } else { Vec::new() },
            pose: None,
            posed: Vec::new(),
            points: pmx.vertices.iter().map(|v| v.position).collect(),
            keys: vec![0; pmx.materials.len()],
            drawn: BTreeSet::new(),
            look: describe_materials(&pmx),
            gpu,
            pmx,
        };
        self.guests.models.insert(id, model);
        Ok(vec![id.to_string()])
    }

    /// Раздать плагинам события мыши и клавиш этого кадра. Возвращает `true`,
    /// если левая, правая или средняя кнопка занята моделью плагина: тогда сам
    /// редактор мышь не трогает.
    pub(super) fn guest_events(&mut self, ui: &egui::Ui, response: &egui::Response, rect: egui::Rect, view: &PickView) -> bool {
        if !self.guests.listening() {
            return false;
        }
        let over = response.contains_pointer();
        let pixels = ui.pixels_per_point();
        self.guests.dot = (rect.height() * pixels / 900.0).max(1.0) / pixels;
        let mut taken = self.guests.drags.iter().any(Option::is_some);
        let camera = self.camera.view();
        let (origin, zoom) = (self.view_area.min, self.guests.zoom);
        let spot = |at: egui::Pos2| {
            let seen = (at - origin) * zoom;
            Spot { at: [seen.x.round() as i32, seen.y.round() as i32], local: Vec2::new(at.x - rect.min.x, at.y - rect.min.y), view: *view }
        };
        let (events, time, modifiers) = ui.input(|i| (i.events.clone(), i.time, i.modifiers));
        let mut place = ui.input(|i| i.pointer.latest_pos());
        // Чем занялась левая кнопка, видно только после прошлого кадра.
        let mut moved = self.guests.late.take();
        let mut fresh = false;
        for event in events {
            match event {
                egui::Event::PointerMoved(at) => (moved, place) = (Some(at), Some(at)),
                egui::Event::PointerButton { pos, button, pressed, modifiers } => {
                    let Some(button) = button_index(button) else { continue };
                    if let Some(at) = moved.take() {
                        self.guest_move(spot(at), over, &camera, modifiers);
                    }
                    let spot = spot(pos);
                    if pressed && over {
                        self.guest_press(button, spot, pos, time, &camera, modifiers);
                        fresh |= button == 0;
                    } else if !pressed {
                        self.guest_release(button, spot, &camera, modifiers);
                        if button == 0 {
                            (self.old.selecting, fresh) = (false, false);
                        }
                    }
                    taken |= self.guests.drags.iter().any(Option::is_some);
                }
                egui::Event::MouseWheel { unit, delta, modifiers, .. } if over && self.guests.views > 0 => {
                    let Some(at) = place else { continue };
                    // Один щелчок колеса плагины знают как 120.
                    let step = if unit == egui::MouseWheelUnit::Point { 120.0 / 50.0 } else { 120.0 };
                    let wheel = (delta.y * step).round() as i32;
                    self.guest_mouse(kind::WHEEL, None, None, 0, wheel, spot(at), modifiers, None);
                }
                _ => {}
            }
        }
        if fresh && !taken && self.legacy() {
            self.guests.late = moved;
            ui.ctx().request_repaint();
        } else if let Some(at) = moved {
            self.guest_move(spot(at), over, &camera, modifiers);
        }
        self.send_guest_event();
        taken
    }

    /// Клавиши, нажатые над 3D-видом. Собираются раньше команд редактора: те забирают свои сочетания.
    pub(super) fn guest_keys(&mut self, ctx: &egui::Context) {
        let mut keys = sabi_ui::native::take_keys();
        let over = ctx.input(|i| i.pointer.latest_pos()).is_some_and(|at| self.view_area.contains(at));
        if self.guests.views == 0 || !over || ctx.egui_wants_keyboard_input() {
            return;
        }
        if keys.is_empty() && !sabi_ui::native::has_main() {
            keys = ctx.input(|i| {
                let known = |event: &egui::Event| match event {
                    egui::Event::Key { key, pressed, modifiers, .. } => Some((*pressed, key_code(*key, *modifiers)?)),
                    _ => None,
                };
                i.events.iter().filter_map(known).collect()
            });
        }
        for (down, code) in keys {
            self.guests.push(GuestEvent::Plain(if down { kind::KEY_DOWN } else { kind::KEY_UP }, code));
        }
        self.send_guest_event();
    }

    #[expect(clippy::too_many_arguments, reason = "все части одного события мыши")]
    fn guest_mouse(
        &mut self,
        kind: u32,
        target: Option<Target>,
        button: Option<usize>,
        clicks: u8,
        wheel: i32,
        spot: Spot,
        modifiers: egui::Modifiers,
        from: Option<Spot>,
    ) {
        let button = button.unwrap_or(BUTTONS.len());
        self.guests.push(GuestEvent::Mouse(Box::new(MouseEvent { kind, target, button, clicks, wheel, spot, modifiers, from })));
    }

    fn guest_move(&mut self, spot: Spot, over: bool, camera: &Mat4, modifiers: egui::Modifiers) {
        let dragged = self.guests.drags;
        if dragged.iter().all(Option::is_none) && self.old.selecting {
            return;
        }
        if dragged.iter().any(Option::is_some) {
            for (button, drag) in dragged.into_iter().enumerate() {
                if let Some((target, from)) = drag {
                    self.guest_mouse(kind::MODEL_DRAG, Some(target), Some(button), 0, 0, spot, modifiers, Some(from));
                }
            }
        } else {
            let (now, before) = (if over { self.guests.find(&spot, camera) } else { None }, self.guests.under);
            let held = self.guests.pressed.iter().position(|p| *p);
            let changed = now != before;
            let (over, crossed) = ((kind::MODEL_OVER, now), [(kind::MODEL_LEAVE, before), (kind::MODEL_ENTER, now)]);
            // PMX Editor сообщал «мышь над моделью» раньше, чем «ушла» и «вошла».
            let order = if self.legacy() { [over, crossed[0], crossed[1]] } else { [crossed[0], crossed[1], over] };
            for (kind, target) in order {
                if target.is_some() && (changed || kind == kind::MODEL_OVER) {
                    self.guest_mouse(kind, target, held, 0, 0, spot, modifiers, None);
                }
            }
            self.guests.under = now;
        }
        if self.guests.views > 0 && over {
            let held = self.guests.pressed.iter().position(|p| *p);
            self.guest_mouse(kind::MOVE, None, held, 0, 0, spot, modifiers, None);
        }
    }

    fn guest_press(&mut self, button: usize, spot: Spot, at: egui::Pos2, time: f64, camera: &Mat4, modifiers: egui::Modifiers) {
        let twice = |(b, t, p): (usize, f64, egui::Pos2)| b == button && time - t < 0.5 && p.distance(at) <= 4.0;
        let second = self.guests.last_press.is_some_and(twice);
        // Третье нажатие подряд начинает счёт заново.
        self.guests.last_press = (!second).then_some((button, time, at));
        self.guests.clicks = if second { 2 } else { 1 };
        self.guests.pressed[button] = true;
        let (clicks, target) = (self.guests.clicks, self.guests.find(&spot, camera));
        if let Some(target) = target {
            self.guest_mouse(kind::MODEL_DOWN, Some(target), Some(button), clicks, 0, spot, modifiers, None);
            self.guests.drags[button] = Some((target, spot));
        }
        if self.guests.views > 0 {
            self.guest_mouse(kind::DOWN, None, Some(button), clicks, 0, spot, modifiers, None);
        }
    }

    fn guest_release(&mut self, button: usize, spot: Spot, camera: &Mat4, modifiers: egui::Modifiers) {
        if !std::mem::take(&mut self.guests.pressed[button]) {
            return;
        }
        let (clicks, target, views) = (self.guests.clicks, self.guests.find(&spot, camera), self.guests.views > 0);
        let (view_kind, model_kind) =
            if clicks == 2 { (kind::DOUBLE_CLICK, kind::MODEL_DOUBLE_CLICK) } else { (kind::CLICK, kind::MODEL_CLICK) };
        if target.is_some() {
            self.guest_mouse(model_kind, target, Some(button), clicks, 0, spot, modifiers, None);
        }
        if views {
            self.guest_mouse(view_kind, None, Some(button), clicks, 0, spot, modifiers, None);
        }
        if let Some((dragged, from)) = self.guests.drags[button].take() {
            self.guest_mouse(kind::MODEL_DRAG_END, Some(dragged), Some(button), clicks, 0, spot, modifiers, Some(from));
        }
        if target.is_some() {
            self.guest_mouse(kind::MODEL_UP, target, Some(button), clicks, 0, spot, modifiers, None);
        }
        if views {
            self.guest_mouse(kind::UP, None, Some(button), clicks, 0, spot, modifiers, None);
        }
    }

    /// Запомнить, где 3D-вид стоит на экране: плагины открывают там свои меню.
    pub(super) fn place_guests(&mut self, ctx: &egui::Context) {
        let window = ctx.input(|i| i.viewport().inner_rect).map_or(egui::Pos2::ZERO, |r| r.min);
        self.guests.zoom = ctx.zoom_factor();
        self.guests.screen = window + self.view_area.min.to_vec2();
    }

    /// Место 3D-вида на экране и его размер в точках, которыми считают плагины.
    pub(super) fn guest_area(&self) -> ([f32; 2], [f32; 2]) {
        let (at, size, zoom) = (self.guests.screen, self.view_area.size().max(egui::Vec2::splat(1.0)), self.guests.zoom.max(0.1));
        ([(at.x * zoom).round(), (at.y * zoom).round()], [(size.x * zoom).round(), (size.y * zoom).round()])
    }

    /// Сказать плагинам, что модель или выбор изменились.
    pub(super) fn guest_news(&mut self) {
        if self.guests.views == 0 {
            self.guests.seen = None;
            return;
        }
        let Some(model) = &self.model else { return };
        let objects = [List::Bones, List::Bodies, List::Joints].map(|list| model.selection.get(list).all());
        let (revision, choice) = (model.doc.revision(), (model.selection_version, model.faces_follow));
        let same = self.guests.seen.as_ref().filter(|seen| (seen.revision, seen.choice) == (revision, choice));
        let (vertices, faces) =
            same.map_or_else(|| (model.selected_vertices(), model.chosen_faces()), |seen| (seen.vertices.clone(), seen.faces.clone()));
        let now = Seen { revision, choice, vertices, faces, objects, anchors: self.anchors.chosen.clone() };
        let Some(before) = &self.guests.seen else {
            self.guests.seen = Some(now);
            return;
        };
        if *before == now {
            return;
        }
        // О каждом виде — своё событие.
        let selected = now.chosen_since(before);
        let changed = before.revision != now.revision;
        self.guests.seen = Some(now);
        for flag in selected {
            self.guests.push(GuestEvent::Plain(kind::SELECTED, flag));
        }
        if changed {
            self.guests.push(GuestEvent::Plain(kind::CHANGED, 0));
        }
        self.send_guest_event();
    }

    /// События, которые ещё не ушли плагинам, кроме мыши: номер и значение.
    pub fn plugin_events(&self) -> Vec<(u32, u32)> {
        let plain = |event: &GuestEvent| if let GuestEvent::Plain(kind, value) = event { Some((*kind, *value)) } else { None };
        self.guests.queue.iter().filter_map(plain).collect()
    }

    /// Номера событий мыши, которые ещё не ушли плагинам.
    pub fn plugin_mouse_events(&self) -> Vec<u32> {
        let mouse = |event: &GuestEvent| if let GuestEvent::Mouse(mouse) = event { Some(mouse.kind) } else { None };
        self.guests.queue.iter().filter_map(mouse).collect()
    }

    pub(super) fn guest_undone(&mut self, redone: bool) {
        if self.guests.views > 0 {
            self.guests.push(GuestEvent::Plain(if redone { kind::REDO } else { kind::UNDO }, 0));
        }
    }

    /// Плагин закончил с прошлым событием.
    pub(super) fn guest_answered(&mut self) {
        if self.guests.sent.take().is_some_and(|at| at.elapsed() > LONG_ANSWER) {
            self.guests.queue.clear();
            self.guests.drags = [None; 3];
        }
        self.send_guest_event();
    }

    fn send_guest_event(&mut self) {
        if self.guests.sent.is_some() {
            return;
        }
        let Some(event) = self.guests.queue.pop_front() else { return };
        let line = match event {
            GuestEvent::Plain(kind, value) => vec!["event".to_owned(), kind.to_string(), value.to_string()],
            GuestEvent::Mouse(e) => {
                let cursor = Vec3::from(self.bridge.cursor);
                let point = e.spot.point(cursor);
                let ([x, y], (id, key)) = (e.spot.at, e.target.unwrap_or_default());
                let button = BUTTONS.get(e.button).copied().unwrap_or(0);
                let modifiers = u8::from(e.modifiers.shift) | u8::from(e.modifiers.command) << 1 | u8::from(e.modifiers.alt) << 2;
                let (mut start, mut drag) = (String::new(), String::new());
                if let Some(from) = e.from
                    && let Some(place) = self.guests.starts.get_mut(e.button)
                {
                    let began = *place.get_or_insert_with(|| from.point(cursor));
                    start = bridge::joined(from.at);
                    drag = bridge::joined((point - began).to_array());
                }
                if e.kind == kind::MODEL_DOWN {
                    self.guests.starts[e.button] = None;
                }
                vec![
                    "event".to_owned(),
                    e.kind.to_string(),
                    modifiers.to_string(),
                    id.to_string(),
                    key.to_string(),
                    bridge::joined([button as i32, i32::from(e.clicks), x, y, e.wheel]),
                    bridge::joined(point.to_array()),
                    start,
                    drag,
                ]
            }
        };
        self.guests.sent = Some(Instant::now());
        self.tell(&line.iter().map(String::as_str).collect::<Vec<_>>());
    }

    /// Модели, поставленные плагинами: имя, видна ли, место. Для проверок.
    pub fn plugin_models(&self) -> Vec<(String, bool, [f32; 3])> {
        self.guests.models.values().map(|m| (m.name.clone(), m.visible, m.world.w_axis.truncate().to_array())).collect()
    }
}

/// Прочитать файл, который хозяин плагинов оставил для нас, и убрать его.
fn take_file(path: &str) -> Result<Vec<u8>, String> {
    let bytes = std::fs::read(path).map_err(|e| t!("не удалось прочитать файл: {}", e))?;
    // Удаляется только своё: путь прислала чужая программа.
    if bridge::temp_folder().is_ok_and(|folder| Path::new(path).starts_with(folder)) {
        let _ = std::fs::remove_file(path);
    }
    Ok(bytes)
}
