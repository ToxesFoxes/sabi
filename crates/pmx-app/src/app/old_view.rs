//! 3D-окно прежнего вида: камера, мышь и выбор — по правилам PMX Editor.

use pmx_doc::taken::Taken;
use pmx_render::ShadowLook;
use pmx_render::classic::{Classic, Plane, Shapes, Style};
use pmx_render::glam::Vec2;

use super::handle::{HandleMode, OldHandle};
use super::select::SelectTool;
use super::*;
use crate::settings::OldMode;

/// Нажата ли клавиша цифры на цифровом блоке: egui её от верхнего ряда не отличает.
#[cfg(windows)]
pub(super) fn on_numpad(digit: u8) -> bool {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_NUMPAD0};
    // SAFETY: функция только читает состояние клавиши.
    let state = unsafe { GetAsyncKeyState((VK_NUMPAD0 + u16::from(digit)).into()) };
    state as u16 & 0x8001 != 0
}

#[cfg(not(windows))]
pub(super) fn on_numpad(_: u8) -> bool {
    false
}

/// Цифры с цифрового блока. 1 и 3 ничего не делают, но и инструмента не меняют.
const NUMPAD: [(u8, egui::Key); 8] = [
    (2, egui::Key::Num2),
    (8, egui::Key::Num8),
    (4, egui::Key::Num4),
    (6, egui::Key::Num6),
    (5, egui::Key::Num5),
    (0, egui::Key::Num0),
    (1, egui::Key::Num1),
    (3, egui::Key::Num3),
];

/// Цвет черты, замыкающей обводку: серая, а на таком же сером фоне — чёрная.
fn closing_line(background: [f32; 3]) -> Color32 {
    let same = background.iter().all(|c| (c * 255.0).round() == 128.0);
    if same { Color32::BLACK } else { Color32::from_gray(128) }
}

/// Места углов этих граней.
fn corners_of_faces(pmx: &pmx::Pmx, faces: &[usize]) -> Vec<[Vec3; 3]> {
    let place = |v: &u32| pmx.vertices.get(*v as usize).map(|v| Vec3::from(v.position));
    let corners = |f: &usize| {
        Some(match pmx.faces.as_chunks::<3>().0.get(*f)? {
            [a, b, c] => [place(a)?, place(b)?, place(c)?],
        })
    };
    faces.iter().filter_map(corners).collect()
}

/// Что делает протяжка мышью по значку или по виду.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CameraDeed {
    Turn,
    Slide,
    Zoom,
    Roll,
}

/// Левая кнопка нажата и что-то делает.
enum Press {
    /// Выбирают: где нажали и сдвинулась ли мышь.
    Select { from: egui::Pos2, path: Vec<egui::Pos2> },
    /// Инструмент «Φ» тащит выбранное в плоскости экрана.
    Slide { taken: Taken, moved: Vec2, unit: f32, key: u64, changed: bool },
    /// Тянут ручку.
    Handle,
    /// «Φ» тащит кость позы.
    Bone { start: Vec3, moved: Vec2, unit: f32, changed: bool },
}

pub(super) struct OldView {
    /// Вокруг чего вращается камера.
    pub turn_about: Vec3,
    /// Сколько строк «Центра вращения камеры» в меню значка камеры: этот пункт есть не во всяком окне.
    pub turn_rows: usize,
    /// Своё исходное положение камеры и сохранённое состояние.
    pub home: Option<Camera>,
    pub kept: Option<Camera>,
    pub locked: bool,
    pub no_turn: bool,
    pub no_home: bool,
    /// Инструмент граней сам включает выбор и показ граней.
    pub auto_face: bool,
    /// Грани берутся только лицом к камере: «Перед» в «Управлении выделением».
    pub front_faces: bool,
    /// Боковые виды смотрят с обратной стороны: спереди, сбоку, сверху.
    pub reversed: [bool; 3],
    pub handle: OldHandle,
    /// Щелчок мимо костей не снимает их выбора.
    pub keep_bones: bool,
    /// Что было показано, пока кнопка вида не включила показ сама.
    before: [bool; 5],
    /// Где сходятся четыре вида, доля от размера.
    pub cross: egui::Vec2,
    /// Какие границы видов тянут: ту, что левее и правее, и ту, что выше и ниже.
    crossing: [bool; 2],
    pub mipmaps: bool,
    /// Окошко о смене Mip-текстур на экране: сколько кадров. Сама смена — после него.
    pub mip_wait: Option<u8>,
    /// Границы глубины боковых видов, пока «Диапазон Z» меняет их только у главного.
    pub side_depth: Option<[f32; 2]>,
    /// Камеру тянут правой кнопкой и средней: обе действуют сразу, каждая своё.
    camera_drag: [bool; 2],
    press: Option<Press>,
    /// Левая кнопка нажата мимо ручки и выбирает: плагины движений мыши в это время не слышат.
    pub selecting: bool,
    /// Мышь: где была в прошлом кадре и куда её переставили.
    last: Option<egui::Pos2>,
    warp: Option<egui::Pos2>,
    /// Сколько точек экрана в точке окна: в точках экрана заданы размеры точек вершин и анкеров.
    pub pixels: f32,
    /// Что было выбрано, когда ставили ручку.
    placed: Option<HandleKey>,
    /// Боковой вид, за которым должны подтянуться остальные.
    pub leader: Option<usize>,
    serial: u64,
    /// Прежний выбор, к которому возвращает Ctrl+Q.
    pub past: super::old_menu::Past,
}

impl Default for OldView {
    fn default() -> Self {
        Self {
            turn_about: Vec3::ZERO,
            turn_rows: 4,
            home: None,
            kept: None,
            locked: false,
            no_turn: false,
            no_home: false,
            auto_face: true,
            front_faces: true,
            reversed: [false; 3],
            handle: OldHandle::default(),
            before: [true, false, true, false, false],
            cross: egui::vec2(0.5, 0.5),
            keep_bones: false,
            crossing: [false; 2],
            mipmaps: false,
            mip_wait: None,
            side_depth: None,
            camera_drag: [false; 2],
            pixels: 1.0,
            press: None,
            selecting: false,
            last: None,
            warp: None,
            placed: None,
            leader: None,
            serial: 0,
            past: Default::default(),
        }
    }
}

/// Редакция модели, выбор вершин, костей, тел и соединений, включённые виды.
type HandleKey = (u64, u64, [Vec<usize>; 3], [bool; 5], Vec<(usize, usize)>);

const LEFT: egui::PointerButton = egui::PointerButton::Primary;
const RIGHT: egui::PointerButton = egui::PointerButton::Secondary;
const MIDDLE: egui::PointerButton = egui::PointerButton::Middle;

/// Исходный вид прежнего редактора. Без перспективы взгляд строго горизонтален.
fn classic_camera(flat: bool) -> Camera {
    let mut camera = Camera::classic();
    if flat {
        let eye = camera.eye();
        camera.place(Vec3::new(eye.x, camera.target.y, eye.z), camera.target, Vec3::Y);
    }
    camera
}

/// Вид, который включает цифра: места глаза от своего исходного положения не зависят,
/// а сверху и снизу он стоит ближе, чем с боков.
fn numpad_camera(digit: u8, flat: bool) -> Option<Camera> {
    let mut camera = classic_camera(flat);
    let (eye, target) = (camera.eye(), camera.target);
    let turned = |degrees: f32| target + Quat::from_rotation_y(degrees.to_radians()) * (eye - target);
    match digit {
        2 => {}
        8 => camera.place(turned(180.0), target, Vec3::Y),
        4 => camera.place(turned(90.0), target, Vec3::Y),
        6 => camera.place(turned(-90.0), target, Vec3::Y),
        5 => camera.place(Vec3::Y * 52.0, target, Vec3::Z),
        0 => camera.place(Vec3::Y * -10.0, target, Vec3::NEG_Z),
        _ => return None,
    }
    Some(camera)
}

/// У каких координат камеры и цели разворот бокового вида меняет знак. Верх кадра остаётся прежним.
fn turned_side(pane: usize) -> Vec3 {
    if pane == 3 { Vec3::new(-1.0, -1.0, 1.0) } else { Vec3::new(-1.0, 1.0, -1.0) }
}

/// Камера бокового вида прежнего редактора: 1 — спереди, 2 — сбоку, 3 — сверху.
pub(super) fn side_camera(pane: usize, reversed: bool, fov: f32) -> Camera {
    let target = Vec3::Y * 10.0;
    let (away, up) = match pane {
        1 => (Vec3::NEG_Z, Vec3::Y),
        2 => (Vec3::NEG_X, Vec3::Y),
        _ => (Vec3::Y, Vec3::Z),
    };
    let side = if reversed { turned_side(pane) } else { Vec3::ONE };
    let mut camera = Camera::classic();
    camera.place((target + away * 52.0) * side, target * side, up);
    camera.set_flat_classic(true, fov);
    camera
}

/// Плоскость сетки вида с этим номером.
pub(super) fn plane(pane: usize) -> Plane {
    [Plane::Floor, Plane::Front, Plane::Side, Plane::Floor][pane.min(3)]
}

impl App {
    /// То же у главного окна: прежний вид начинает с сохранённого показа, как PMX Editor с файла `_PmxView.vdt`.
    pub(super) fn open_look(&mut self) {
        self.enter_look();
        if !self.legacy() {
            (self.show_grid, self.show_edges) = (self.settings.show_grid, self.settings.show_edges);
            return;
        }
        self.dim_light();
        self.settings.old_display = crate::settings::Display::classic();
        if let Some(saved) = self.settings.old_show.clone() {
            self.put_show(saved);
        } else if let Some(text) = self.shipped_look() {
            self.put_look(&text);
        }
        self.place_sides();
    }

    /// Перейти к камере и показу, с которых начинал выбранный вид программы.
    pub(super) fn enter_look(&mut self) {
        let legacy = self.legacy();
        self.camera = if legacy { Camera::classic() } else { Camera::default() };
        self.side_cameras = view::side_cameras();
        if legacy {
            self.place_sides();
            (self.show_grid, self.show_edges) = (true, true);
        }
        (self.show_bones, self.show_bodies, self.show_joints) = (legacy, false, false);
        self.frame_model = !legacy && self.model.is_some();
        self.frame_sides = !legacy;
        self.view.tool = SelectTool::default();
        self.view.kinds = [true, false, false, false, false];
        self.view.main = Tab::Vertices;
        self.view.faces_before = [false; 2];
        self.view.radius = if legacy { 20.0 } else { 40.0 };
        self.view.gizmo = true;
        // Инструмент уже новый, возвращать старый ножу нечего.
        self.knife.before = None;
        self.stop_knife();
        self.shading = Shading::Mmd;
        self.vertex_tools.facing_only = !legacy;
        self.vertex_tools.heat = false;
        self.points_key = None;
        self.old = OldView::default();
        if let Some(model) = &mut self.model {
            model.highlighted = None;
            model.old_drawn = None;
            model.wire = None;
            // Прежний вид из-за маски граней не прячет, а новый прячет.
            model.mask_version += 1;
        }
        if !legacy {
            self.show_loose();
        }
    }

    fn place_sides(&mut self) {
        let fov = self.settings.show().fov;
        self.side_cameras = [1, 2, 3].map(|pane| side_camera(pane, self.old.reversed[pane - 1], fov));
    }

    /// Развернуть боковой вид на обратную сторону. Пока он рисуется, его камера стоит на месте главной.
    fn reverse_side(&mut self, pane: usize) {
        self.old.reversed[pane - 1] ^= true;
        let turned = side_camera(pane, self.old.reversed[pane - 1], self.settings.show().fov);
        self.camera = Camera { target: self.camera.target * turned_side(pane), distance: self.camera.distance, ..turned };
    }

    /// Показывается ли вид объектов: флажок окна «Параметры отображения».
    pub(super) fn kind_shown(&mut self, at: usize) -> &mut bool {
        let show = self.settings.show_mut();
        match at {
            0 => &mut show.marks,
            1 => &mut show.old.faces,
            2 => &mut self.show_bones,
            3 => &mut show.old.solids,
            _ => &mut self.show_joints,
        }
    }

    /// Кнопка вида объектов: включая выбор, она включает и показ, а выключая — убирает, если раньше его не было.
    pub(super) fn set_old_kind(&mut self, at: usize, on: bool) {
        if self.view.kinds[at] == on {
            return;
        }
        self.view.kinds[at] = on;
        if on {
            self.old.before[at] = *self.kind_shown(at);
            *self.kind_shown(at) = true;
        } else if !self.old.before[at] {
            *self.kind_shown(at) = false;
        }
        self.sync_face_choice();
        if self.old.handle.at.is_some() {
            self.show_old_handle();
        }
    }

    /// В прежнем виде грани выбираются вместе с вершинами, только пока нажата кнопка «П».
    pub(super) fn sync_face_choice(&mut self) {
        let follow = !self.legacy() || self.view.kinds[1];
        if let Some(model) = &mut self.model {
            model.follow_vertices(follow);
        }
    }

    /// Нажатие в 3D-виде снимает выбор у видов объектов, чьи кнопки выключены.
    fn drop_unused_choice(&mut self) {
        let on = self.view.kinds;
        if !self.anchors.pick {
            self.anchors.chosen.clear();
        }
        let Some(model) = &mut self.model else { return };
        let faces = if on[1] { model.chosen_faces() } else { Vec::new() };
        let had = model.has_faces();
        if !on[0] && model.vertex_selection.contains(&true) {
            model.select_vertices([], SelectMode::Replace);
            model.choose_faces(faces);
        } else if !on[1] && had {
            model.choose_faces(faces);
        }
        let s = &mut model.selection;
        for (on, list) in [(on[2] || self.old.keep_bones, &mut s.bone), (on[3], &mut s.body), (on[4], &mut s.joint)] {
            if !on && list.len() > 0 {
                list.set(None);
            }
        }
    }

    /// Инструмент выбора. У граней он включает их кнопку и показ, а когда с него уходят, они снова такие, как были.
    /// Старый редактор ставил их так при любой смене инструмента, и «П» отжималась от перехода с □ на ○.
    pub(super) fn set_old_tool(&mut self, tool: SelectTool) {
        let was = std::mem::replace(&mut self.view.tool, tool);
        if was == tool || !self.old.auto_face || self.knife.on {
            return;
        }
        if tool == SelectTool::Face {
            self.view.faces_before = [*self.kind_shown(1), self.view.kinds[1]];
            // Кнопка первой: иначе она запомнит показ уже включённым и, отжатая, выбранные грани не уберёт.
            self.set_old_kind(1, true);
            *self.kind_shown(1) = true;
        } else if was == SelectTool::Face {
            let [shown, on] = self.view.faces_before;
            self.set_old_kind(1, on);
            *self.kind_shown(1) = shown;
        }
    }

    // ───────────────────────────── ручка ─────────────────────────────

    /// Всё выбранное, чьи кнопки включены.
    pub(super) fn old_taken(&self) -> Taken {
        let Some(model) = &self.model else { return Taken::default() };
        let own = self.old_chosen();
        let taken = Taken::new(model.doc.pmx(), own.each_ref().map(Vec::as_slice));
        let points = self.anchors.chosen.iter().copied().filter(|_| self.anchors.pick);
        taken.with_anchors(model.doc.anchors(), points)
    }

    /// Номера выбранных вершин, костей, тел и соединений, чьи кнопки включены.
    pub(super) fn old_chosen(&self) -> pmx_doc::pairs::Lists {
        let Some(model) = &self.model else { return Default::default() };
        let on = self.view.kinds;
        let own = |on: bool, list: &dyn Fn() -> Vec<usize>| if on { list() } else { Vec::new() };
        let vertices = own(on[0], &|| model.selected_vertices());
        let bones = own(on[2], &|| model.selection.bone.all());
        let bodies = own(on[3], &|| model.selection.body.all());
        let joints = own(on[4], &|| model.selection.joint.all());
        [vertices, bones, bodies, joints]
    }

    /// Поставить всё выбранное, чьи кнопки включены, в одну точку по отмеченным осям.
    pub(super) fn put_taken(&mut self, to: Vec3, axes: [bool; 3]) {
        let taken = self.old_taken();
        if taken == Taken::default() {
            return;
        }
        let key = self.pull_key();
        let Some(model) = &mut self.model else { return };
        model.doc.pull("Поставить в точку", &taken, key, &pmx_doc::taken::Pull::Put { to, axes });
        model.doc.seal();
    }

    /// Новый ключ шага истории для правки, которую тянут мышью.
    fn pull_key(&mut self) -> u64 {
        self.old.serial += 1;
        0x6F6C_6470_0000_0000 | self.old.serial
    }

    /// Поставить ручку посередине выбранного; без выбора она прячется.
    pub(super) fn show_old_handle(&mut self) {
        if self.stage.is_some() {
            return self.place_bone_handle();
        }
        self.old.handle.at = if self.view.gizmo && self.playback.is_none() { self.old_taken().middle() } else { None };
        self.old.handle.hovered = None;
    }

    /// После отмены, но не после повтора, прежний вид показывает и спрятанную ручку.
    pub(super) fn old_undone(&mut self) {
        if self.legacy() && self.stage.is_none() && self.old.press.is_none() {
            self.show_old_handle();
        }
    }

    fn handle_key(&self) -> Option<HandleKey> {
        let model = self.model.as_ref()?;
        let s = &model.selection;
        Some((
            model.doc.revision(),
            model.selection_version,
            [s.bone.all(), s.body.all(), s.joint.all()],
            self.view.kinds,
            self.anchors.chosen.iter().copied().collect(),
        ))
    }

    /// Ручка следует за выбранным, если его сменили не мышью в 3D-виде.
    pub(super) fn refresh_old_handle(&mut self) {
        if self.stage.is_some() {
            if self.old.handle.at.is_some() {
                self.place_bone_handle();
            }
            return;
        }
        let key = self.handle_key();
        if key == self.old.placed {
            return;
        }
        self.old.placed = key;
        self.note_choice();
        if self.old.press.is_none() && self.old.handle.at.is_some() {
            self.show_old_handle();
        }
    }

    /// Без перспективы или с ней.
    pub(super) fn toggle_flat(&mut self) {
        let flat = !self.camera.is_flat();
        if self.legacy() { self.set_old_flat(flat) } else { self.camera.set_flat(flat) }
    }

    /// То же в прежнем виде: с «Диапазон Z» дальняя граница главного вида без перспективы в сто раз ближе.
    pub(super) fn set_old_flat(&mut self, flat: bool) {
        let show = self.settings.show_mut();
        if flat != self.camera.is_flat() && show.old.auto_depth {
            self.old.side_depth.get_or_insert(show.old.depth);
            show.old.depth[1] *= if flat { 0.01 } else { 100.0 };
        }
        self.camera.set_flat_classic(flat, show.fov);
    }

    /// То же при чтении сохранённого показа: дальняя граница в нём уже та, что была у главного вида, а у боковых
    /// без перспективы она прежняя, в сто раз дальше. PMX Editor от повторного чтения отодвигал и главную.
    pub(super) fn take_flat(&mut self, flat: bool) {
        let show = self.settings.show();
        let [near, far] = show.old.depth;
        self.old.side_depth = (flat && show.old.auto_depth).then_some([near, far * 100.0]);
        self.camera.set_flat_classic(flat, show.fov);
    }

    /// Границы глубины вида с этим номером.
    pub(super) fn old_depth(&self, pane: usize) -> [f32; 2] {
        self.old.side_depth.filter(|_| pane > 0).unwrap_or(self.settings.show().old.depth)
    }

    /// Показать модель целиком; прежний вид возвращает исходную камеру.
    pub(super) fn whole_view(&mut self) {
        if self.legacy() { self.old_home(0) } else { self.frame_model = true }
    }

    /// Нормали; в прежнем виде вместе с нормалями выбранных вершин.
    pub(super) fn toggle_normals(&mut self) {
        let show = self.settings.show_mut();
        show.normals ^= true;
        show.old.chosen_normals = show.normals;
    }

    /// Рёбра поверх поверхности.
    pub(super) fn toggle_wire(&mut self) {
        let legacy = self.legacy();
        let show = self.settings.show_mut();
        if legacy {
            show.old.mode = if show.old.mode == OldMode::SolidWire { OldMode::Solid } else { OldMode::SolidWire };
        } else {
            show.wire ^= true;
        }
    }

    pub(super) fn toggle_handle(&mut self) {
        self.view.gizmo ^= true;
        if self.legacy() {
            self.show_old_handle();
        }
    }

    // ───────────────────────────── камера ─────────────────────────────

    /// Вернуть камеру в исходное положение: своё, если его задали.
    /// Запреты касаются только главного вида.
    pub(super) fn old_home(&mut self, pane: usize) {
        if pane == 0 && (self.old.locked || self.old.no_home || self.old.no_turn) {
            return;
        }
        let fov = self.settings.show().fov;
        if pane > 0 {
            self.camera = side_camera(pane, self.old.reversed[pane - 1], fov);
            self.old.leader = Some(pane);
            return;
        }
        self.camera_home();
    }

    /// Поставить камеру в исходное положение, что бы ей ни запретили. Перспектива остаётся какой была.
    pub(super) fn camera_home(&mut self) {
        let flat = self.camera.is_flat();
        self.camera = self.old.home.unwrap_or_else(|| classic_camera(flat));
        self.camera.set_flat_classic(flat, self.settings.show().fov);
    }

    /// Клавиши цифрового блока: виды спереди, сбоку, сверху и снизу.
    pub(super) fn old_look_from(&mut self, digit: u8) {
        let fov = self.settings.show().fov;
        let flat = self.camera.is_flat();
        let Some(mut camera) = numpad_camera(digit, flat) else { return };
        camera.set_flat_classic(flat, fov);
        self.camera = camera;
    }

    /// Виды с цифрового блока. Клавиша изымается, чтобы та же цифра не сменила инструмент.
    pub(super) fn numpad_keys(&mut self, ctx: &egui::Context) {
        for (digit, key) in NUMPAD {
            let hit = ctx.input(|i| i.modifiers.is_none() && i.key_pressed(key));
            if hit && on_numpad(digit) {
                ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, key));
                self.old_look_from(digit);
            }
        }
    }

    /// Точка вращения камеры: начало координат или середина выбранного.
    pub(super) fn old_turn_about(&mut self, kind: Option<Tab>) {
        let Some(model) = &self.model else { return };
        let p = model.doc.pmx();
        let points: Vec<Vec3> = match kind {
            None => vec![Vec3::ZERO],
            Some(Tab::Bones) => model.selection.bone.all().into_iter().map(|i| p.bones[i].position.into()).collect(),
            Some(Tab::Faces) => corners_of_faces(p, &model.chosen_faces()).into_iter().flatten().collect(),
            Some(_) => model.selected_vertices().iter().map(|v| p.vertices[*v].position.into()).collect(),
        };
        if points.is_empty() {
            return;
        }
        let centre = points.iter().sum::<Vec3>() / points.len() as f32;
        self.old.turn_about = centre;
        if kind == Some(Tab::Faces) {
            // Камера встаёт напротив граней.
            let faces = corners_of_faces(p, &model.chosen_faces());
            let away = faces.iter().map(|[a, b, c]| (b - a).cross(c - a).normalize_or_zero()).sum::<Vec3>().normalize_or(Vec3::NEG_Z);
            let flat = self.camera.is_flat();
            let mut camera = Camera::classic();
            camera.place(centre + away * 10.0, centre, if away.y.abs() > 0.999 { Vec3::Z } else { Vec3::Y });
            camera.set_flat_classic(flat, self.settings.show().fov);
            self.camera = camera;
        }
    }

    /// Сдвинуть камеру нынешнего вида: `by` — движение мыши в точках экрана с множителем клавиш.
    pub(super) fn old_camera(&mut self, deed: CameraDeed, by: Vec2, pane: usize) {
        if self.old.locked && pane == 0 {
            return;
        }
        let fov = self.settings.show().fov;
        let turns = pane == 0 && !self.old.no_turn;
        match deed {
            CameraDeed::Turn if turns => self.camera.turn_about(self.old.turn_about, -by.x.to_radians(), by.y.to_radians()),
            CameraDeed::Roll if turns => self.camera.roll_about(self.old.turn_about, by.x.to_radians()),
            CameraDeed::Slide => self.camera.slide(by.x * 0.1, by.y * 0.1),
            CameraDeed::Zoom => self.camera.step(by.y, Camera::flat_scale(fov)),
            _ => return,
        }
        if pane > 0 {
            self.old.leader = Some(pane);
        }
    }

    /// Остальные боковые виды следуют за тем, который сдвинули.
    pub(super) fn sync_sides(&mut self) {
        let Some(pane) = self.old.leader.take().filter(|_| self.settings.habits.linked_sides) else { return };
        let lead = self.side_cameras[pane - 1];
        // Если развёрнут только один из видов спереди и сверху, вбок они смотрят зеркально.
        let mirror = if self.old.reversed[0] == self.old.reversed[2] { 1.0 } else { -1.0 };
        for (at, camera) in self.side_cameras.iter_mut().enumerate().filter(|(at, _)| at + 1 != pane) {
            camera.distance = lead.distance;
            match (pane, at + 1) {
                (1, 3) | (3, 1) => camera.target.x = lead.target.x * mirror,
                (1, 2) | (2, 1) => camera.target.y = lead.target.y,
                _ => {}
            }
        }
    }

    // ───────────────────────────── мышь ─────────────────────────────

    /// Переставить указатель; его прыжок не считается движением.
    fn warp(&mut self, ui: &egui::Ui, to: egui::Pos2) {
        ui.ctx().send_viewport_cmd(egui::ViewportCommand::CursorPosition(to));
        self.old.warp = Some(to);
    }

    /// На сколько мышь ушла с прошлого кадра, не считая перестановок.
    fn travel(&mut self, now: egui::Pos2) -> Vec2 {
        let last = self.old.last.replace(now).unwrap_or(now);
        if let Some(to) = self.old.warp.filter(|to| to.distance(now) < 24.0 && last.distance(now) > 24.0) {
            self.old.warp = None;
            let rest = now - to;
            return Vec2::new(rest.x, rest.y);
        }
        let by = now - last;
        Vec2::new(by.x, by.y)
    }

    /// Мышь в 3D-виде. `free` — левая кнопка выбирает и тянет ручку, а не занята ножом, кистью или позой.
    pub(super) fn old_mouse(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        rect: egui::Rect,
        pane: usize,
        view: &PickView,
        free: bool,
    ) {
        let scale = ui.pixels_per_point();
        self.old.pixels = scale;
        let height = (rect.height() * scale).max(1.0);
        let (now, keys) = ui.input(|i| (i.pointer.latest_pos(), i.modifiers));
        let Some(now) = now else { return };
        let travel = self.travel(now);
        let over = response.contains_pointer() && !self.over_strip(rect, pane, now);
        let local = Vec2::new(now.x - rect.min.x, now.y - rect.min.y);
        let rate = if keys.shift {
            10.0
        } else if keys.command {
            0.1
        } else {
            1.0
        };
        let (pressed, down, wheel) = ui.input(|i| {
            let wheel: f32 = i
                .events
                .iter()
                .filter_map(|e| match e {
                    egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta, .. } => Some(delta.y / 40.0),
                    egui::Event::MouseWheel { delta, .. } => Some(delta.y),
                    _ => None,
                })
                .sum();
            let ask = |f: &dyn Fn(egui::PointerButton) -> bool| [LEFT, RIGHT, MIDDLE].map(f);
            (ask(&|b| i.pointer.button_pressed(b)), ask(&|b| i.pointer.button_down(b)), wheel)
        });
        self.old.selecting &= down[0];
        let round = matches!(self.view.tool, SelectTool::Circle | SelectTool::Ring) || self.vertex_tools.brush;

        // Ручка подсвечивает часть под мышью, пока ничего не тянут.
        let fov = self.settings.show().fov;
        if self.old.press.is_none() && self.old.camera_drag == [false; 2] {
            let point = (over && free).then_some(local);
            self.old.handle.hover(view, &self.camera, height, fov, point);
        }

        // Камера: правая кнопка вращает, средняя двигает, колесо приближает.
        if over {
            let on_handle = self.old.handle.hovered.is_some() && free;
            self.old.camera_drag[0] |= pressed[1] && !on_handle;
            self.old.camera_drag[1] |= pressed[2];
        }
        for (at, deed, held) in [(0, CameraDeed::Turn, down[1]), (1, CameraDeed::Slide, down[2])] {
            self.old.camera_drag[at] &= held;
            if self.old.camera_drag[at] {
                self.old_camera(with_alt(deed, keys), travel * scale * rate, pane);
                if travel != Vec2::ZERO {
                    ui.ctx().request_repaint();
                }
            }
        }
        if over && wheel != 0.0 {
            if keys.alt && round {
                self.view.radius = (self.view.radius + wheel * 5.0).max(1.0);
            } else {
                self.old_camera(CameraDeed::Zoom, Vec2::new(0.0, wheel * rate), pane);
            }
        }
        if response.double_clicked_by(MIDDLE) && keys.alt && round {
            self.view.radius = 20.0;
        }
        if response.double_clicked_by(RIGHT) && over {
            if keys.command {
                self.old.turn_about = self.old_surface(local, view).unwrap_or(Vec3::ZERO);
            } else if !keys.shift {
                self.old_home(pane);
            }
        }
        // Окно расширенной правки показывает место курсора и до «Пуска».
        if self.dialogs.build && over && !self.builder.on {
            self.builder.follow(view, local);
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
        }
        if self.model.is_none() {
            return;
        }
        if self.builder.on {
            let press = (over && pressed[0], down[0], pressed[1]);
            self.build_mouse(ui, view, local, over, press);
        } else if free {
            self.old_left(ui, now, rect, view, (over && pressed[0], down[0]), (travel, travel * scale * rate));
        } else if !self.knife.on && !self.vertex_tools.brush {
            return;
        }
        if response.double_clicked_by(LEFT) && over && self.stage.is_none() {
            self.old_double_click(ui, free && !self.builder.on, keys);
        }
    }

    /// Двойной щелчок: от выбранной кости выбор идёт к потомкам, а когда не выбрано
    /// ничего, открывается или закрывается окно «Параметры отображения».
    fn old_double_click(&mut self, ui: &egui::Ui, free: bool, keys: egui::Modifiers) {
        let held = keys.shift || keys.command;
        if free && !held && !keys.alt && self.view.kinds[2] && self.selected(List::Bones).is_some() {
            self.run_command("Кости с потомками", ui.ctx());
            self.show_old_handle();
        }
        let faces = self.view.kinds[1] && self.model.as_ref().is_some_and(|m| m.has_faces());
        // При рисовании веса Shift и Ctrl заняты своим делом.
        if !faces && !(self.vertex_tools.brush && held) && self.old_taken() == Taken::default() {
            self.dialogs.display ^= true;
        }
    }

    fn old_left(
        &mut self,
        ui: &egui::Ui,
        now: egui::Pos2,
        rect: egui::Rect,
        view: &PickView,
        (pressed, down): (bool, bool),
        (travel, turned): (Vec2, Vec2),
    ) {
        let local = |p: egui::Pos2| Vec2::new(p.x - rect.min.x, p.y - rect.min.y);
        let mode = ui.input(|i| match (i.modifiers.shift, i.modifiers.command) {
            (true, _) => SelectMode::Add,
            (_, true) => SelectMode::Remove,
            _ => SelectMode::Replace,
        });
        let tool = self.view.tool;
        // В «Трансформациях» кость одна: с Shift и Ctrl там не выбирают.
        let idle = self.stage.is_some() && mode != SelectMode::Replace;
        let screen = |p: Vec2| egui::pos2(rect.min.x + p.x, rect.min.y + p.y);
        if pressed && self.old.press.is_none() {
            let shown = self.old.handle.at.is_some();
            if self.old.handle.hovered.is_some() {
                self.grab_handle(view);
                return;
            }
            if !idle || tool == SelectTool::Ring {
                self.old.handle.at = None;
            }
            if self.stage.is_none() {
                self.note_choice();
                self.drop_unused_choice();
            }
            self.old.selecting = true;
            if tool == SelectTool::Off {
                // Выбирать нечем, но ручка вернётся, когда кнопку отпустят.
                self.old.press = Some(Press::Select { from: now, path: vec![now] });
                ui.ctx().request_repaint();
                return;
            }
            if let Some(model) = &mut self.model {
                model.remember_selection();
            }
            self.note_choice();
            let at = local(now);
            match tool {
                // Мимо ручки «Φ» выбирает и с клавишами.
                _ if idle && tool != SelectTool::Ring => {}
                SelectTool::Face => self.point_face(view, at, mode),
                SelectTool::Circle => self.arc_select(view, at, mode, false),
                SelectTool::Ring if shown => self.arc_select(view, at, mode, true),
                SelectTool::Ring if self.stage.is_some() => {
                    if let Some(start) = self.stage_bone_at() {
                        let unit = view.units_per_pixel(start);
                        self.old.press = Some(Press::Bone { start, moved: Vec2::ZERO, unit, changed: false });
                        return;
                    }
                }
                SelectTool::Ring => {
                    let taken = self.begin_taken();
                    if let Some(middle) = taken.middle() {
                        let key = self.pull_key();
                        let unit = view.units_per_pixel(middle);
                        self.old.press = Some(Press::Slide { taken, moved: Vec2::ZERO, unit, key, changed: false });
                        return;
                    }
                }
                SelectTool::Lasso => {}
                _ => self.point_select(view, at, mode),
            }
            if tool == SelectTool::Rect && self.selected_vertices().is_empty() {
                self.faces_by_vertices();
            }
            if tool == SelectTool::Point && self.stage.is_none() {
                // Указатель прыгает на ручку и сразу берётся за её середину.
                self.show_old_handle();
                if let Some(middle) = self.old.handle.at.and_then(|at| view.project(at.into())) {
                    let fov = self.settings.show().fov;
                    let height = rect.height() * ui.pixels_per_point();
                    self.old.handle.hover(view, &self.camera, height, fov, Some(middle));
                    self.warp(ui, screen(middle));
                    self.grab_handle(view);
                    return;
                }
            }
            self.old.press = Some(Press::Select { from: now, path: vec![now] });
            ui.ctx().request_repaint();
            return;
        }
        // Инструмент «Φ» выбирает ближайшее прямо под движущейся мышью.
        if self.old.press.is_none() {
            let moving = travel != Vec2::ZERO && rect.contains(now) && self.old.camera_drag == [false; 2];
            if tool == SelectTool::Ring && moving && !idle && self.old.handle.at.is_none() {
                self.arc_select(view, local(now), mode, true);
            }
            return;
        }
        let forward = self.camera.axes();
        let mut press = self.old.press.take();
        match &mut press {
            Some(Press::Bone { start, moved, unit, changed }) => {
                *moved += travel;
                if travel != Vec2::ZERO {
                    *changed = true;
                    let to = *start + (forward.0 * moved.x - forward.1 * moved.y) * *unit;
                    self.carry_bone(to, mode == SelectMode::Add);
                }
                if !down && !*changed {
                    self.show_old_handle();
                }
            }
            Some(Press::Handle) if self.stage.is_some() && travel != Vec2::ZERO && down => {
                if let Some(pull) = self.old.handle.drag_bone(travel, turned) {
                    self.pull_bone(pull, mode == SelectMode::Add);
                }
            }
            Some(Press::Handle) => {
                if self.stage.is_some() {
                } else if let Some(model) = &mut self.model
                    && travel != Vec2::ZERO
                {
                    self.old.handle.drag(travel, turned, model);
                }
                let hides = self.old.handle.held.as_ref().is_some_and(|h| h.hides(self.old.handle.mode));
                if hides && down {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::None);
                    // У края экрана мыши некуда идти: она возвращается к середине вида.
                    let home = rect.center();
                    if self.old.warp.is_none() && now.distance(home) > rect.size().min_elem() * 0.4 {
                        self.warp(ui, home);
                    }
                }
                if !down {
                    self.old.handle.held = None;
                    self.old.placed = self.handle_key();
                    if let Some(model) = &mut self.model {
                        model.doc.seal();
                    }
                }
            }
            Some(Press::Slide { taken, moved, unit, key, changed }) => {
                *moved += travel;
                if travel != Vec2::ZERO
                    && let Some(model) = &mut self.model
                {
                    *changed = true;
                    let delta = (forward.0 * moved.x - forward.1 * moved.y) * *unit;
                    let pull = pmx_doc::taken::Pull::Move(delta);
                    model.doc.pull("Переместить выбранное", taken, *key, &pull);
                }
                if !down {
                    if *changed {
                        if let Some(model) = &mut self.model {
                            model.doc.seal();
                        }
                    } else {
                        self.show_old_handle();
                        if let Some(middle) = self.old.handle.at.and_then(|at| view.project(at.into())) {
                            self.warp(ui, screen(middle));
                        }
                    }
                }
            }
            Some(Press::Select { from, path }) => {
                if path.last() != Some(&now) {
                    path.push(now);
                }
                let moved = path.len() > 1;
                let (a, b) = (local(*from), local(now));
                let (low, high) = (a.min(b), a.max(b));
                let size = Vec2::new(rect.width(), rect.height());
                let inside = |p: Vec2| framed(p, [low, high], 0.0);
                // Кости рамкой берутся и рядом с рамкой, но не за краем вида.
                let bone = |p: Vec2| framed(p, [low, high], 5.0) && framed(p, [Vec2::ZERO, size], 0.0);
                // При кнопке «П» щелчок рамкой — тоже рамка, только без площади.
                let click = !down && self.view.kinds[1] && self.stage.is_none();
                match tool {
                    _ if idle => {}
                    SelectTool::Rect if moved || click => {
                        let bones = held(self.old_centres(2, view), &bone);
                        self.select_where(view, mode, !down, &inside, bones);
                    }
                    SelectTool::Circle if moved && down => self.arc_select(view, b, mode, false),
                    SelectTool::Ring if moved && down => self.arc_select(view, b, mode, true),
                    SelectTool::Face if moved && down => self.point_face(view, b, mode),
                    SelectTool::Lasso if !down => {
                        let points: Vec<Vec2> = path.iter().map(|p| local(*p)).collect();
                        let inside = |p: Vec2| wound(&points, p);
                        let bones = held(self.bone_places(view), &inside);
                        self.select_where(view, mode, true, &inside, bones);
                    }
                    _ => {}
                }
                // В «Трансформациях» после протяжки «Φ» ручка остаётся спрятанной.
                let pulled = self.stage.is_some() && tool == SelectTool::Ring && now != *from;
                if !down && !pulled {
                    self.show_old_handle();
                }
            }
            None => {}
        }
        if down {
            self.old.press = press;
        }
        // Дальше кадры идут по движению мыши.
        if !down || travel != Vec2::ZERO {
            ui.ctx().request_repaint();
        }
    }

    fn grab_handle(&mut self, view: &PickView) {
        let taken = self.begin_taken();
        if self.old.handle.grab(view, &self.camera, taken) {
            self.old.press = Some(Press::Handle);
        }
    }

    // ───────────────────────────── выбор ─────────────────────────────

    /// Применить найденное к выбору списка: пустая находка без клавиш снимает выбор.
    fn old_pick(&mut self, list: List, found: Vec<usize>, mode: SelectMode) {
        if self.stage.is_some() && list == List::Bones {
            if found.is_empty() && self.old.keep_bones {
                return;
            }
            // Щелчок по той же кости тоже возвращает ей ограничения.
            self.st().unlock &= found.is_empty();
            return self.stage_pick(found.first().copied());
        }
        let Some(model) = &mut self.model else { return };
        let picked = model.selection.of(list);
        if list == List::Bones && found.is_empty() && self.old.keep_bones {
            return;
        }
        match mode {
            SelectMode::Replace => picked.set_many(found, None),
            SelectMode::Add => picked.add(found),
            SelectMode::Remove => {
                let kept: Vec<usize> = picked.all().into_iter().filter(|i| !found.contains(i)).collect();
                if list == List::Bones && kept.is_empty() && self.old.keep_bones {
                    return;
                }
                picked.set_many(kept, None);
            }
        }
        self.reveal = true;
    }

    /// Вершины, которые видны и доступны выбору.
    pub(super) fn old_vertices(&self, view: &PickView) -> Vec<(usize, Vec2)> {
        let Some(model) = &self.model else { return Vec::new() };
        let (positions, normals) = self.shown_vertices();
        let pickable = self.old_visible_vertices();
        let front = self.vertex_tools.facing_only;
        debug_assert_eq!(positions.len(), model.doc.pmx().vertices.len());
        (0..positions.len())
            .filter(|&i| pickable[i] && (!front || self.in_front(i, view, positions[i], normals[i])))
            .filter_map(|i| Some((i, view.project(positions[i])?)))
            .collect()
    }

    /// Видна ли вершина при включённом «Спереди». В прежнем виде её прячут грани перед ней,
    /// в новом — направление нормали.
    pub(super) fn in_front(&self, vertex: usize, view: &PickView, position: [f32; 3], normal: [f32; 3]) -> bool {
        if self.legacy() { self.front_seen.get(vertex).copied().unwrap_or(true) } else { view.faces_camera(position, normal) }
    }

    /// Точки вершин и отрезки нормалей в порядке номеров вершин.
    pub(super) fn old_points(
        &self,
        key: &PointsKey,
        positions: &[[f32; 3]],
        normals: &[[f32; 3]],
        shown: impl Fn(usize) -> bool,
    ) -> (Vec<PointInstance>, Vec<LineVertex>) {
        let (mut dots, mut lines) = (Vec::new(), Vec::new());
        let Some(model) = &self.model else { return (dots, lines) };
        let (show, vertices) = (self.settings.show(), &model.doc.pmx().vertices);
        let paint = |[r, g, b]: [f32; 3]| [r, g, b, 1.0];
        let bone = key.bones.first().map_or(-1, |b| *b as i32);
        let weight = |i: usize| match pmx_doc::weights::bound(&vertices[i].skinning, bone) {
            // Обычно от синего к красному; вершина может быть привязана к кости и с нулевым весом.
            Some(weight) => {
                let [light, full] = show.old.weight_ends.map(Vec3::from);
                light.lerp(full, weight.clamp(0.0, 1.0)).into()
            }
            None => show.old.none_color,
        };
        let seen: Vec<usize> = (0..positions.len()).filter(|i| shown(*i)).collect();
        // Набрать можно любой размер, а рисует Direct3D от одной точки.
        let dot_size = show.dot_size.clamp(1.0, 8192.0);
        let chosen = |i: usize| model.vertex_selection.get(i).copied().unwrap_or(false);
        let painting = key.painting && show.old.weight_colors;
        if painting && show.marks {
            // Под кистью весов выбор виден каймой вокруг цвета веса.
            let size = dot_size + 2.0;
            dots.extend(seen.iter().filter(|i| chosen(**i)).map(|i| PointInstance {
                position: positions[*i],
                size,
                color: paint(show.mark_color),
            }));
        }
        for &i in &seen {
            let color = if show.marks && chosen(i) && !painting {
                show.mark_color
            } else if show.old.weight_colors && (show.points || show.marks) {
                weight(i)
            } else if show.points {
                show.dot_color
            } else {
                continue;
            };
            dots.push(PointInstance { position: positions[i], size: dot_size, color: paint(color) });
        }
        if show.normals || show.old.chosen_normals {
            for i in seen {
                let color = if show.old.chosen_normals && chosen(i) {
                    show.old.chosen_normal_color
                } else if show.normals {
                    show.old.normal_color
                } else {
                    continue;
                };
                let (at, along) = (Vec3::from(positions[i]), Vec3::from(normals[i]) * show.normal_length);
                lines.extend([at, at + along].map(|p| LineVertex { position: p.into(), color: paint(color) }));
            }
        }
        (dots, lines)
    }

    /// Видимые вершины с учётом кнопки «Вес».
    pub(super) fn old_visible_vertices(&self) -> Vec<bool> {
        let Some(model) = &self.model else { return Vec::new() };
        let mut shown = model.pickable();
        if self.legacy() && self.settings.show().old.weighted_only {
            let bones = model.selection.bone.all();
            for (shown, vertex) in shown.iter_mut().zip(&model.doc.pmx().vertices) {
                *shown &= bones.iter().any(|b| pmx_doc::weights::bound(&vertex.skinning, *b as i32).is_some());
            }
        }
        shown
    }

    /// Середины костей, тел или соединений на экране. Тех, что скрыл плагин, среди них нет.
    pub(super) fn old_centres(&self, at: usize, view: &PickView) -> Vec<(usize, Vec2)> {
        let Some(model) = &self.model else { return Vec::new() };
        let place = |(i, p): (usize, [f32; 3])| Some((i, view.project(p)?));
        let (bodies, joints) = shown_physics(model.doc.pmx(), self.playback.as_ref());
        match at {
            2 => self.bones.iter().map(|h| (h.bone, h.head.into())).filter_map(place).collect(),
            3 => bodies.iter().map(|b| b.position).enumerate().filter(|(i, _)| !self.unseen[0].contains(i)).filter_map(place).collect(),
            _ => joints.iter().map(|j| j.position).enumerate().filter(|(i, _)| !self.unseen[1].contains(i)).filter_map(place).collect(),
        }
    }

    /// Середины всех костей на экране, и скрытых: круг, «Φ» и обводка берут и то, чего не видно.
    pub(super) fn bone_places(&self, view: &PickView) -> Vec<(usize, Vec2)> {
        let Some(model) = &self.model else { return Vec::new() };
        let pose = match (&self.playback, &self.preview) {
            (Some(playback), _) => playback.pose.as_ref(),
            (None, preview) => preview.as_ref().map(|p| &p.pose),
        };
        let posed = |i: usize| pose.and_then(|p| p.global.get(i)).map(|m| m.w_axis.truncate().into());
        let bones = model.doc.pmx().bones.iter().enumerate();
        bones.filter_map(|(i, b)| Some((i, view.project(posed(i).unwrap_or(b.position))?))).collect()
    }

    /// В «Трансформациях» среди костей под мышью сначала идут те, что можно двигать.
    fn prefer_movable(&self, found: &mut Vec<(usize, Vec2)>) {
        let Some(model) = self.model.as_ref().filter(|_| self.stage.is_some()) else { return };
        let bones = &model.doc.pmx().bones;
        let moves = |f: &(usize, Vec2)| bones.get(f.0).is_some_and(|b| b.flags.contains(pmx::BoneFlags::MOVABLE));
        if found.iter().any(moves) {
            found.retain(moves);
        }
    }

    /// Щелчок: каждый включённый вид объектов выбирается сам по себе.
    /// Ближайшее к мыши среди объектов этого вида, если она на нём стоит.
    pub(super) fn old_under(&self, kind: usize, view: &PickView, at: Vec2) -> Option<usize> {
        let near = |list: &[(usize, Vec2)]| list.iter().min_by(|a, b| a.1.distance(at).total_cmp(&b.1.distance(at))).copied();
        if kind == 0 {
            // Вершина — квадрат размером с точку; из наложившихся видна та, что нарисована последней.
            let half = self.settings.show().dot_size.clamp(1.0, 8192.0) * 0.5 / self.old.pixels;
            let covers = |p: Vec2| (p - half).cmple(at).all() && at.cmplt(p + half).all();
            return self.old_vertices(view).into_iter().rfind(|(_, p)| covers(*p)).map(|f| f.0);
        }
        let centres = self.old_centres(kind, view);
        if kind == 2 {
            return near(&centres).filter(|(_, p)| (*p - at).abs().max_element() <= 5.0).map(|f| f.0);
        }
        let (origin, direction) = view.ray(at);
        let half = self.settings.show().old.joint_size * 0.5;
        let (bodies, joints) = shown_physics(self.model.as_ref()?.doc.pmx(), self.playback.as_ref());
        near(&centres).map(|f| f.0).filter(|i| {
            if kind == 3 {
                return shapes::body_hit(&bodies[*i], origin, direction).is_some();
            }
            let j = &joints[*i];
            let size = [half; 3];
            let cube =
                pmx::RigidBody { shape: pmx::BodyShape::Box, size, position: j.position, rotation: j.rotation, ..Default::default() };
            shapes::body_hit(&cube, origin, direction).is_some()
        })
    }

    fn point_select(&mut self, view: &PickView, at: Vec2, mode: SelectMode) {
        if self.view.kinds[0] {
            let found = self.old_under(0, view, at);
            if let Some(model) = &mut self.model {
                model.select_vertices(found, mode);
            }
        }
        if self.view.kinds[2] {
            let mut under: Vec<(usize, Vec2)> = self.old_centres(2, view);
            under.retain(|(_, p)| (*p - at).abs().max_element() <= 5.0);
            let found = if self.stage.is_some() {
                self.prefer_movable(&mut under);
                under.first()
            } else {
                // Повторный щелчок перебирает по номерам кости, стоящие в одном месте.
                let now = self.model.as_ref().and_then(|m| m.selection.bone.first());
                match under.iter().position(|(i, _)| Some(*i) == now) {
                    Some(own) => under.get((own + 1) % under.len()),
                    None => under.iter().min_by(|a, b| a.1.distance(at).total_cmp(&b.1.distance(at))),
                }
            };
            self.old_pick(List::Bones, found.map(|f| f.0).into_iter().collect(), mode);
        }
        self.click_anchor(view, at, mode);
        for (kind, list) in [(3, List::Bodies), (4, List::Joints)] {
            if self.view.kinds[kind] {
                let hit = self.old_under(kind, view, at);
                self.old_pick(list, hit.into_iter().collect(), mode);
            }
        }
    }

    /// Выбор областью; кости под ней найдены заранее. Вершины и точки анкеров выбираются, только
    /// когда кнопку отпустили.
    fn select_where(&mut self, view: &PickView, mode: SelectMode, done: bool, inside: &dyn Fn(Vec2) -> bool, bones: Vec<usize>) {
        if self.anchors.show && self.anchors.pick && done {
            let found = self.anchor_points(view).into_iter().filter(|(_, p)| inside(*p)).map(|f| f.0).collect();
            self.pick_points(found, mode);
        }
        if self.view.kinds[0] && done {
            let found = held(self.old_vertices(view), inside);
            if let Some(model) = &mut self.model {
                model.select_vertices(found, mode);
            }
        }
        if done {
            self.faces_by_vertices();
        }
        if self.view.kinds[2] {
            self.old_pick(List::Bones, bones, mode);
        }
        for (kind, list) in [(3, List::Bodies), (4, List::Joints)] {
            if self.view.kinds[kind] {
                self.old_pick(list, held(self.old_centres(kind, view), inside), mode);
            }
        }
    }

    /// При кнопке «П» рамка и обводка оставляют выбранными только грани, у которых выбраны все вершины.
    fn faces_by_vertices(&mut self) {
        if !self.view.kinds[1] || self.stage.is_some() {
            return;
        }
        if let Some(model) = &mut self.model {
            let faces = mesh::selected_triangles(model.doc.pmx(), &model.vertex_selection);
            model.choose_faces(faces);
        }
    }

    /// Всё в круге под мышью, а с `nearest` — одно самое близкое к его середине.
    fn arc_select(&mut self, view: &PickView, at: Vec2, mode: SelectMode, nearest: bool) {
        let radius = self.view.radius;
        if self.anchors.show && self.anchors.pick {
            let mut found = self.anchor_points(view);
            found.retain(|(_, p)| p.distance(at) <= radius);
            if nearest {
                found.sort_by(|a, b| a.1.distance(at).total_cmp(&b.1.distance(at)));
                found.truncate(1);
            }
            self.pick_points(found.into_iter().map(|f| f.0).collect(), mode);
        }
        let under = |mut list: Vec<(usize, Vec2)>| {
            list.retain(|(_, p)| p.distance(at) <= radius);
            list
        };
        let held = |mut list: Vec<(usize, Vec2)>| -> Vec<usize> {
            if nearest {
                list.sort_by(|a, b| a.1.distance(at).total_cmp(&b.1.distance(at)));
                list.truncate(1);
            }
            list.into_iter().map(|(i, _)| i).collect()
        };
        if self.view.kinds[0] {
            let found = held(under(self.old_vertices(view)));
            if let Some(model) = &mut self.model {
                model.select_vertices(found, mode);
            }
        }
        if self.view.kinds[2] {
            let mut bones = under(self.bone_places(view));
            self.prefer_movable(&mut bones);
            self.old_pick(List::Bones, held(bones), mode);
        }
        for (kind, list) in [(3, List::Bodies), (4, List::Joints)] {
            if self.view.kinds[kind] {
                self.old_pick(list, held(under(self.old_centres(kind, view))), mode);
            }
        }
    }

    /// Повёрнута ли эта грань лицом к лучу через точку вида.
    fn fronts(view: &PickView, at: Vec2, positions: &[[f32; 3]], corners: [u32; 3]) -> bool {
        let [Some(a), Some(b), Some(c)] = corners.map(|v| positions.get(v as usize).map(|p| Vec3::from(*p))) else { return false };
        (b - a).cross(c - a).dot(view.ray(at).1) < 0.0
    }

    /// Грань, которую берёт инструмент △. Ближайшая закрывает дальние, и если её вершины
    /// скрыты маской, не берётся никакая. При «Перед» изнанка видна только у двусторонних материалов.
    fn old_face(&self, view: &PickView, at: Vec2, positions: &[[f32; 3]]) -> Option<usize> {
        let pmx = self.document()?.pmx();
        let both =
            |m: Option<usize>| m.and_then(|m| pmx.materials.get(m)).is_some_and(|m| m.flags.contains(pmx::MaterialFlags::DOUBLE_SIDED));
        let front = self.old.front_faces;
        let found =
            self.face_among(view, at, positions, |_, m, corners| !front || both(m) || Self::fronts(view, at, positions, corners))?;
        let seen = self.old_visible_vertices();
        pmx.faces.get(found * 3..found * 3 + 3)?.iter().all(|v| seen.get(*v as usize) == Some(&true)).then_some(found)
    }

    /// Точка модели под указателем, вокруг которой будет вращаться камера. Скрытое маской
    /// пропускается, а при «Перед» — и изнанка любого материала.
    fn old_surface(&self, at: Vec2, view: &PickView) -> Option<Vec3> {
        let (positions, _) = self.shown_vertices();
        let (front, seen) = (self.old.front_faces, self.old_visible_vertices());
        let found = self.face_among(view, at, &positions, |_, _, corners| {
            corners.iter().all(|v| seen.get(*v as usize) == Some(&true)) && (!front || Self::fronts(view, at, &positions, corners))
        })?;
        self.place_on_face(found, at, view, &positions)
    }

    /// Грань под мышью, если нажата «П»; её вершины выбираются вместе с ней, а кости и физика — нет.
    fn point_face(&mut self, view: &PickView, at: Vec2, mode: SelectMode) {
        let (positions, _) = self.shown_vertices();
        let picks = self.view.kinds[1];
        let found = if picks { self.old_face(view, at, &positions) } else { None };
        let (with_vertices, keep_bones) = (self.view.kinds[0], self.old.keep_bones);
        let Some(model) = &mut self.model else { return };
        let mut faces = model.chosen_faces();
        match (found, mode) {
            (Some(face), SelectMode::Replace) => faces = vec![face],
            (Some(face), SelectMode::Add) if !faces.contains(&face) => faces.push(face),
            (Some(face), SelectMode::Remove) => faces.retain(|f| *f != face),
            (None, SelectMode::Replace) if picks => faces.clear(),
            _ => {}
        }
        if with_vertices {
            let vertices = mesh::triangle_vertices(model.doc.pmx(), &faces);
            model.select_vertices(vertices, SelectMode::Replace);
        }
        model.choose_faces(faces);
        if !keep_bones {
            model.selection.bone.set(None);
        }
        [&mut model.selection.body, &mut model.selection.joint].into_iter().for_each(|s| s.set(None));
    }

    // ───────────────────────────── отрисовка ─────────────────────────────

    /// Рамка, круг, обводка и ручка поверх вида.
    pub(super) fn old_paint_view(&self, painter: &egui::Painter, rect: egui::Rect, live: bool) {
        let pointer = painter.ctx().input(|i| i.pointer.latest_pos()).filter(|at| live && rect.contains(*at));
        let red = egui::Stroke::new(1.0, Color32::RED);
        let gray = egui::Stroke::new(1.0, Color32::from_gray(127));
        match (self.view.tool, &self.old.press, pointer) {
            (SelectTool::Circle | SelectTool::Ring, _, Some(at)) if !self.builder.on => {
                circle_mark(painter, at, self.view.radius);
            }
            (SelectTool::Rect, Some(Press::Select { from, path }), Some(at)) if path.len() > 1 => {
                painter.rect_stroke(egui::Rect::from_two_pos(*from, at), 0.0, gray, egui::StrokeKind::Inside);
            }
            (SelectTool::Lasso, Some(Press::Select { path, .. }), _) if path.len() > 1 => {
                painter.line(path.clone(), red);
                let dark = painter.ctx().global_style().visuals.dark_mode;
                let back = crate::theme::view_background(&self.settings, dark);
                painter.line_segment([path[path.len() - 1], path[0]], egui::Stroke::new(1.0, closing_line(back)));
            }
            _ => {}
        }
    }

    /// Поверхность режимов «Вес», «Тип веса» и «UV»: по три вершины на треугольник.
    pub(super) fn old_heat(&self, positions: &[[f32; 3]]) -> Vec<LineVertex> {
        use pmx_doc::weights::weight_of;
        let Some(model) = &self.model else { return Vec::new() };
        let (pmx, show) = (model.doc.pmx(), self.settings.show().old);
        let bones: Vec<i32> = model.selection.bone.all().into_iter().take(3).map(|b| b as i32).collect();
        let mut soft = vec![false; pmx.vertices.len()];
        if show.mode == OldMode::WeightType {
            let of = |t: &&mesh::Triangle| pmx.soft_bodies.iter().any(|s| usize::try_from(s.material).ok() == t.material);
            for t in mesh::triangles(pmx).iter().filter(of) {
                for v in &pmx.faces[t.start..t.start + 3] {
                    soft.get_mut(*v as usize).into_iter().for_each(|s| *s = true);
                }
            }
        }
        let color = |(i, v): (usize, &pmx::Vertex)| match show.mode {
            OldMode::WeightType if soft[i] => [1.0, 0.784_313_7, 0.392_156_9, 1.0],
            OldMode::WeightType => match v.skinning {
                pmx::Skinning::Bdef1 { .. } => [0.784_313_7, 1.0, 0.392_156_9, 1.0],
                pmx::Skinning::Bdef2 { .. } => [0.149_019_6, 0.6, 1.0, 1.0],
                pmx::Skinning::Bdef4 { .. } => [0.196_078_4, 0.509_804, 0.478_431_4, 1.0],
                pmx::Skinning::Sdef { .. } => [0.615_686_3, 0.478_431_4, 1.0, 1.0],
                pmx::Skinning::Qdef { .. } => [1.0, 0.501_960_8, 0.501_960_8, 1.0],
            },
            OldMode::Uv => [v.uv[0].abs(), 0.0, v.uv[1].abs(), 1.0],
            OldMode::Uva => {
                let [x, y, z, w] = v.additional_uv.get(show.uva).copied().unwrap_or_default();
                [x, y, z, if show.fixed_w { 1.0 } else { w }].map(|c| c.clamp(0.0, 1.0))
            }
            _ => {
                // Первые три выбранные кости: красная, зелёная и синяя.
                let mut color = Vec3::splat(0.7);
                for (bone, own) in bones.iter().zip([Vec3::X, Vec3::Y, Vec3::Z]) {
                    color = color.lerp(own, weight_of(&v.skinning, *bone));
                }
                color.clamp(Vec3::ZERO, Vec3::ONE).extend(1.0).to_array()
            }
        };
        let colors: Vec<[f32; 4]> = pmx.vertices.iter().enumerate().map(color).collect();
        let hidden = |m: Option<usize>| m.is_some_and(|m| model.hidden.get(m).copied().unwrap_or(false));
        let mut out = Vec::with_capacity(pmx.faces.len());
        for t in mesh::triangles(pmx).iter().filter(|t| !hidden(t.material)) {
            let corners = [0, 1, 2].map(|k| pmx.faces[t.start + k] as usize);
            if corners.iter().all(|v| *v < positions.len()) {
                let point = |v: usize| LineVertex { position: positions[v], color: colors[v] };
                let [a, b, c] = corners;
                out.extend([a, b, c].map(point));
                let both = |m: usize| pmx.materials[m].flags.contains(pmx::MaterialFlags::DOUBLE_SIDED);
                if t.material.is_some_and(both) {
                    out.extend([a, c, b].map(point));
                }
            }
        }
        out
    }

    /// Перестроить тела, соединения, выбранные грани и нормали прежнего вида, если они изменились.
    pub(super) fn update_old_graphics(&mut self) {
        if !self.legacy() {
            return;
        }
        self.update_volumes();
        let show = *self.settings.show();
        if show.old.grid_step != self.grid_step {
            self.grid_step = show.old.grid_step;
            self.renderer.set_grid_step(&self.gpu.device, self.grid_step);
        }
        let Some(model) = &self.model else { return };
        let chosen = [model.selection.body.all(), model.selection.joint.all()];
        let pose = self.pose_serial.wrapping_add(self.preview_serial << 32);
        let key = (model.doc.revision(), pose, (model.selection_version, model.mask_version), chosen, show);
        if model.old_drawn.as_ref() == Some(&key) {
            return;
        }
        let pmx = model.doc.pmx();
        let (bodies, joints) = shown_physics(pmx, self.playback.as_ref());
        let style = Style {
            groups: &form::kinds::colors().groups,
            kinds: &form::kinds::colors().joints,
            bodies: show.old.body_colors,
            body_axes: show.old.body_axes,
            joint: show.old.joint_color,
            joint_size: show.old.joint_size,
        };
        let (bodies, chosen_bodies) = links::seen(bodies, &key.3[0], &self.unseen[0]);
        let (joints, chosen_joints) = links::seen(joints, &key.3[1], &self.unseen[1]);
        let shapes = Shapes::new(&bodies, &joints, (&chosen_bodies, &chosen_joints), &style);
        let (positions, _) = self.shown_vertices();
        let mut faces = Vec::new();
        if show.old.faces {
            let all = mesh::triangles(pmx);
            let [r, g, b] = show.old.face_color;
            for t in model.chosen_faces().into_iter().filter_map(|n| all.get(n)) {
                let corners = [0, 1, 2].map(|k| pmx.faces[t.start + k] as usize);
                if corners.iter().all(|v| *v < positions.len()) {
                    faces.extend(corners.map(|v| LineVertex { position: positions[v], color: [r, g, b, show.old.face_alpha] }));
                }
            }
        }
        let Some(model) = &mut self.model else { return };
        self.renderer.set_classic(&self.gpu.device, &mut model.gpu, &shapes, &faces);
        model.old_drawn = Some(key);
    }

    /// Что из служебной графики показать в виде с этим номером.
    pub(super) fn old_graphics(&self, pane: usize) -> Classic {
        let show = self.settings.show();
        Classic {
            plane: plane(pane),
            body_lines: self.show_bodies && !self.shows_fix(),
            body_solids: show.old.solids && !self.shows_fix(),
            joints: self.show_joints && !self.shows_fix(),
            faces: show.old.faces,
            uv: show.old.mode == OldMode::Uv,
            colored_wire: show.old.mode == OldMode::Wire,
            facing_wire: show.old.mode != OldMode::EdgeWire,
            no_toon: show.old.toon == 0,
            steep_toon: show.old.toon == 2,
            shaded: !show.old.shaded,
            flat: show.old.mode == OldMode::Flat,
            fov: show.fov,
            no_sphere: !show.old.sphere,
            grid_behind: show.old.grid_behind,
            ambient: show.old.ambient,
            shadow: Some(self.old_shadow()),
            shadow_map: self.form.look.map && (show.ground_shadow || show.self_shadow) && show.old.mode.has_shadow_map(),
            volumes: self.anchors.show,
        }
    }

    /// После кадра в этих режимах PMX Editor забывает, что карту теней просили показать.
    pub(super) fn forget_shadow_map(&mut self) {
        if matches!(self.settings.show().old.mode, OldMode::SolidWire | OldMode::Weight | OldMode::WeightType | OldMode::Uv) {
            self.form.look.map = false;
        }
    }

    pub(super) fn old_shadow(&self) -> ShadowLook {
        let own = self.settings.show().old.shadow;
        ShadowLook {
            size: own.size,
            blur: own.blur,
            spread: own.spread,
            own: own.own,
            floor: own.floor,
            margin: own.margin,
            region: own.manual.then(|| (own.middle.into(), own.range)),
        }
    }

    /// Потянуть за границу четырёх видов или за перекрестье: тогда едут обе.
    pub(super) fn old_cross(&mut self, ui: &egui::Ui, whole: egui::Rect, panes: &[egui::Rect; 4]) {
        const GRAB: f32 = 10.0;
        const LEAST: egui::Vec2 = egui::vec2(106.0, 60.0);
        if self.settings.habits.fixed_split {
            return;
        }
        let at = whole.min + whole.size() * self.old.cross;
        let (now, pressed, down) = ui.input(|i| (i.pointer.latest_pos(), i.pointer.button_pressed(LEFT), i.pointer.button_down(LEFT)));
        let Some(now) = now else { return };
        // Значки камеры лежат поверх границ.
        let free = ui.rect_contains_pointer(whole) && !panes.iter().enumerate().any(|(pane, rect)| self.over_strip(*rect, pane, now));
        let on = [(now.x - at.x).abs(), (now.y - at.y).abs()].map(|away| free && away <= GRAB);
        let held = self.is_crossing();
        let shown = if held {
            self.old.crossing
        } else if down {
            [false; 2]
        } else {
            on
        };
        if let Some(icon) = match shown {
            [true, true] => Some(egui::CursorIcon::Move),
            [true, false] => Some(egui::CursorIcon::ResizeHorizontal),
            [false, true] => Some(egui::CursorIcon::ResizeVertical),
            _ => None,
        } {
            ui.ctx().set_cursor_icon(icon);
        }
        if !down {
            self.old.crossing = [false; 2];
        } else if pressed && !held {
            self.old.crossing = on;
        }
        // За краем окна граница стоит, где была; от одного нажатия она тоже не едет.
        if !self.is_crossing() || !whole.contains(now) || ui.input(|i| i.pointer.delta()) == egui::Vec2::ZERO {
            return;
        }
        // Граница держится чуть правее и ниже указателя.
        let place = now - whole.min + egui::vec2(5.0, 5.0);
        let place = place.max(LEAST).min(whole.size() - LEAST).max(egui::Vec2::ZERO) / whole.size();
        if self.old.crossing[0] {
            self.old.cross.x = place.x;
        }
        if self.old.crossing[1] {
            self.old.cross.y = place.y;
        }
    }

    /// Меню ручки: правая кнопка на её части.
    pub(super) fn handle_menu(&mut self, response: &egui::Response) {
        use super::legacy::menu_row;
        let open = egui::Popup::is_id_open(&response.ctx, response.id.with("popup"));
        if !open && !(response.secondary_clicked() && self.old.handle.hovered.is_some()) {
            return;
        }
        egui::Popup::context_menu(response).show(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            if menu_row(ui, "Скрыть|Z", "", None, true).clicked() {
                ui.close();
                self.old.handle.at = None;
            }
            for (n, (mode, label)) in HandleMode::ALL.into_iter().enumerate() {
                if matches!(n, 0 | 3 | 8) {
                    ui.separator();
                }
                if menu_row(ui, label, "", Some(self.old.handle.mode == mode), true).clicked() {
                    ui.close();
                    self.old.handle.mode = mode;
                }
            }
        });
    }

    /// Уменьшенные копии текстур и анизотропия: сначала окошко об этом, потом сама смена.
    pub(super) fn toggle_mipmaps(&mut self) {
        self.old.mip_wait = Some(0);
    }

    /// Сглаживание краёв и текстур: от него зависит весь отрисовщик.
    pub(super) fn apply_smoothing(&mut self) {
        let legacy = self.legacy();
        let old = &self.settings.show().old;
        let samples = match (legacy, old.smooth) {
            (false, _) => pmx_render::SAMPLES,
            (true, false) => 1,
            // Файл мог прийти с другой видеокарты.
            (true, true) => {
                Some(old.samples).filter(|n| *n == pmx_render::SAMPLES || self.sample_counts().contains(n)).unwrap_or(pmx_render::SAMPLES)
            }
        };
        let mipmaps = !legacy || self.old.mipmaps;
        if (samples, mipmaps) == (self.quality.samples, self.quality.mipmaps) {
            return;
        }
        (self.quality.samples, self.quality.mipmaps) = (samples, mipmaps);
        self.renderer = Renderer::with(&self.gpu.device, &self.gpu.queue, self.quality);
        if let Some(model) = &mut self.model {
            self.renderer.adopt(&self.gpu.device, &mut model.gpu, model.doc.pmx());
        }
        self.grid_step = 5.0;
        self.viewports.iter_mut().flatten().for_each(|v| v.asked = (0, 0));
    }

    /// Какое сглаживание держит видеокарта: по скольку точек на пиксель.
    pub(super) fn sample_counts(&self) -> Vec<u32> {
        pmx_render::sample_counts(&self.gpu.adapter, &self.gpu.device)
    }

    /// Место значков камеры в углу вида.
    fn strip_rect(rect: egui::Rect, pane: usize) -> egui::Rect {
        let size = egui::vec2(if pane == 0 { 96.0 } else { 70.0 }, 24.0);
        egui::Rect::from_min_size(egui::pos2(rect.right() - size.x, rect.top()), size)
    }

    fn over_strip(&self, rect: egui::Rect, pane: usize, at: egui::Pos2) -> bool {
        Self::strip_rect(rect, pane).contains(at)
    }

    /// Значки камеры: вращение, сдвиг, приближение, наклон; у боковых видов вместо вращения — сторона.
    pub(super) fn camera_strip(&mut self, ui: &mut egui::Ui, rect: egui::Rect, pane: usize) {
        let place = Self::strip_rect(rect, pane);
        let names: &[(&str, CameraDeed)] = if pane == 0 {
            &[
                (t!("Камера: вращение"), CameraDeed::Turn),
                (t!("Камера: сдвиг"), CameraDeed::Slide),
                (t!("Камера: приближение"), CameraDeed::Zoom),
                (t!("Камера: наклон"), CameraDeed::Roll),
            ]
        } else {
            &[
                (t!("Камера: сторона"), CameraDeed::Turn),
                (t!("Камера: сдвиг"), CameraDeed::Slide),
                (t!("Камера: приближение"), CameraDeed::Zoom),
            ]
        };
        let line = egui::Stroke::new(1.0, Color32::from_gray(120));
        let step = if pane == 0 { 24.0 } else { 23.0 };
        for (n, (name, deed)) in names.iter().enumerate() {
            let own = egui::Rect::from_min_size(place.min + egui::vec2(step * n as f32, 0.0), egui::vec2(24.0, 24.0)).intersect(place);
            let response = ui.interact(own, ui.scope_id().with(("камера", pane, n)), egui::Sense::click_and_drag());
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{name} {pane}")));
            let side = pane > 0 && n == 0;
            let held = !side && response.is_pointer_button_down_on();
            let locked = pane == 0 && (self.old.locked || (self.old.no_turn && matches!(deed, CameraDeed::Turn | CameraDeed::Roll)));
            let fill = match (locked, held) {
                (true, _) => Color32::from_gray(169),
                (_, true) => Color32::from_rgb(224, 255, 255),
                _ => Color32::from_rgb(215, 228, 242),
            };
            if side {
                let (sign, ink, fill) = side_sign(pane, self.old.reversed[pane - 1]);
                ui.painter().rect(own, 0.0, fill, line, egui::StrokeKind::Inside);
                ui.painter().text(own.center(), egui::Align2::CENTER_CENTER, sign, egui::FontId::proportional(12.0), ink);
                if response.clicked() {
                    self.reverse_side(pane);
                }
                continue;
            }
            ui.painter().rect(own, 0.0, fill, line, egui::StrokeKind::Inside);
            camera_sign(ui.painter(), own.center(), *deed);
            if response.dragged_by(LEFT) {
                let by = response.drag_delta() * ui.pixels_per_point();
                let rate = ui.input(|i| {
                    if i.modifiers.shift {
                        10.0
                    } else if i.modifiers.command {
                        0.1
                    } else {
                        1.0
                    }
                });
                let by = Vec2::new(by.x, by.y) * rate;
                let by = if *deed == CameraDeed::Zoom { Vec2::new(0.0, -by.y * 0.25) } else { by };
                self.old_camera(with_alt(*deed, ui.input(|i| i.modifiers)), by, pane);
            }
            response.context_menu(|ui| self.camera_menu(ui, pane));
        }
    }

    fn camera_menu(&mut self, ui: &mut egui::Ui, pane: usize) {
        use super::legacy::{SUBMENU, menu_row};
        let ctx = ui.ctx().clone();
        ui.spacing_mut().item_spacing.y = 0.0;
        if menu_row(ui, "Сброс|R", "", None, true).clicked() {
            ui.close();
            self.old_home(pane);
        }
        if pane > 0 {
            return;
        }
        let row = menu_row(ui, "Управление камерой|V", SUBMENU, None, true);
        egui::containers::menu::SubMenu::new().show(ui, &row, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            if menu_row(ui, "Закрепить|L", "", Some(self.old.locked), true).clicked() {
                ui.close();
                (self.old.locked, self.old.no_turn) = (!self.old.locked, false);
            }
            if menu_row(ui, "Запретить вращение|T", "", Some(self.old.no_turn), true).clicked() {
                ui.close();
                (self.old.no_turn, self.old.locked) = (!self.old.no_turn, false);
            }
            ui.separator();
            if menu_row(ui, "Сохранить состояние|S", "", None, true).clicked() {
                ui.close();
                self.old.kept = Some(self.camera);
            }
            if menu_row(ui, "Восстановить|R", "", None, true).clicked() {
                ui.close();
                match self.old.kept {
                    None => {}
                    Some(kept) if kept.is_flat() == self.camera.is_flat() => self.camera = kept,
                    Some(_) => self.error = Some(t!("Не удаётся восстановить режимы проекции.").to_owned()),
                }
            }
        });
        let row = menu_row(ui, "Сброс|I", SUBMENU, None, true);
        egui::containers::menu::SubMenu::new().show(ui, &row, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            if menu_row(ui, "Сброс крепления|L", "", Some(self.old.no_home), true).clicked() {
                ui.close();
                self.old.no_home ^= true;
            }
            ui.separator();
            if menu_row(ui, "Текущее состояниие как основное|S", "", Some(self.old.home.is_some()), true).clicked()
            {
                ui.close();
                self.old.home = Some(self.camera);
            }
            if menu_row(ui, "Вернуться к начальному состоянию|R", "", None, true).clicked() {
                ui.close();
                // Камера остаётся, где стоит: забывается только место.
                if self.old.home.is_some() {
                    self.confirm(t!("Вернуть положение сброса к исходному?"), &ctx, |a, _| {
                        a.old.home = None
                    });
                }
            }
        });
        ui.separator();
        if self.old.turn_rows == 0 {
            return;
        }
        let row = menu_row(ui, "Центр вращения камеры|C", SUBMENU, None, true);
        egui::containers::menu::SubMenu::new().show(ui, &row, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            // «Дополнительное окно» называет строки по-своему.
            let [vertex, bone, face] = match self.second_view {
                Some(_) => ["Прикрепить к вершине|V", "К кости|B", "К полигону|F"],
                None => ["Вершина|V", "Кость|B", "Полигон|F"],
            };
            for (label, title, kind) in [
                ("Сброс|I", "Вращать вокруг модели", None),
                (vertex, "Вращать вокруг вершин", Some(Tab::Vertices)),
                (bone, "Вращать вокруг кости", Some(Tab::Bones)),
                (face, "Вращать вокруг граней", Some(Tab::Faces)),
            ]
            .into_iter()
            .take(self.old.turn_rows)
            {
                if menu_row(ui, label, self.keys.of(title), None, true).clicked() {
                    ui.close();
                    self.old_turn_about(kind);
                }
                if kind.is_none() {
                    ui.separator();
                }
            }
        });
    }

    pub(super) fn is_crossing(&self) -> bool {
        self.old.crossing.contains(&true)
    }
}

/// Круг инструментов с крестиком в пять точек экрана посередине.
pub(super) fn circle_mark(painter: &egui::Painter, at: egui::Pos2, radius: f32) {
    let red = egui::Stroke::new(1.0, Color32::RED);
    painter.circle_stroke(at, radius, red);
    // Крестик проходит серединой той точки экрана, на которой стоит мышь.
    let scale = painter.ctx().pixels_per_point();
    let (half, at) = (2.5 / scale, ((at.to_vec2() * scale).floor() / scale + egui::Vec2::splat(0.5 / scale)).to_pos2());
    for arm in [egui::vec2(half, 0.0), egui::vec2(0.0, half)] {
        painter.line_segment([at - arm, at + arm], red);
    }
}

/// Знак стороны бокового вида, его цвет и заливка кнопки.
fn side_sign(pane: usize, reversed: bool) -> (&'static str, Color32, Color32) {
    let (sign, ink) = match (pane, reversed) {
        (1, false) => ("前", (0, 0, 255)),
        (1, true) => ("後", (0, 0, 127)),
        (2, false) => ("右", (255, 0, 0)),
        (2, true) => ("左", (255, 0, 0)),
        (_, false) => ("上", (0, 127, 0)),
        (_, true) => ("下", (0, 63, 0)),
    };
    (sign, Color32::from_rgb(ink.0, ink.1, ink.2), Color32::from_gray(if reversed { 198 } else { 235 }))
}

/// Пока держат Alt, вращение камеры становится наклоном кадра: нажать и отпустить его можно и на ходу.
fn with_alt(deed: CameraDeed, keys: egui::Modifiers) -> CameraDeed {
    if deed == CameraDeed::Turn && keys.alt { CameraDeed::Roll } else { deed }
}

/// Стоит ли точка в рамке, раздвинутой на `reach` точек: места сравниваются с точностью до точки экрана.
fn framed(p: Vec2, [low, high]: [Vec2; 2], reach: f32) -> bool {
    let margin = Vec2::splat(reach + 0.5);
    p.cmpge(low - margin).all() && p.cmplt(high + margin).all()
}

/// Рисунок на значке камеры: линии и головы стрелок в клетке 24 на 24. Тень — то же самое,
/// сдвинутое вниз и вправо.
fn camera_sign(painter: &egui::Painter, at: egui::Pos2, deed: CameraDeed) {
    use egui::{Stroke, vec2};
    let blue = Color32::from_rgb(0, 148, 255);
    type Spots<'a> = &'a [(f32, f32)];
    let draw = |lines: &[Spots], heads: &[[(f32, f32); 3]], width: f32, shade: f32| {
        for (shift, ink) in [(shade, Color32::from_black_alpha(220)), (0.0, blue)] {
            let place = |(x, y): &(f32, f32)| at + vec2(x - 12.0 + shift, y - 12.0 + shift);
            for line in lines {
                painter.line(line.iter().map(place).collect(), Stroke::new(width, ink));
            }
            for head in heads {
                painter.add(egui::Shape::convex_polygon(head.iter().map(place).collect(), ink, Stroke::NONE));
            }
        }
    };
    match deed {
        // Две тонкие орбиты; концы каждой — стрелки навстречу друг другу.
        CameraDeed::Turn => draw(
            &[
                &[(13.5, 4.0), (12.0, 1.7), (10.8, 3.0), (10.3, 7.0), (10.3, 17.0), (10.8, 21.0), (12.0, 22.3), (13.5, 20.0)],
                &[(5.0, 10.0), (2.0, 10.8), (1.7, 12.3), (4.0, 13.5), (9.0, 14.0), (15.0, 14.0), (20.0, 13.5), (22.3, 12.3), (21.0, 10.5)],
            ],
            &[
                [(11.3, 4.5), (15.5, 3.3), (14.2, 8.0)],
                [(11.3, 19.3), (13.5, 15.0), (15.5, 19.5)],
                [(4.5, 7.8), (8.8, 9.6), (5.8, 12.0)],
                [(20.3, 7.8), (20.3, 12.0), (15.8, 9.4)],
            ],
            1.2,
            0.7,
        ),
        CameraDeed::Slide => draw(
            &[&[(2.0, 11.5), (22.0, 11.5)], &[(11.5, 2.0), (11.5, 22.0)]],
            &[
                [(11.5, 1.0), (14.5, 7.0), (8.5, 7.0)],
                [(11.5, 22.0), (8.5, 17.0), (14.5, 17.0)],
                [(1.0, 11.5), (7.0, 8.7), (7.0, 14.3)],
                [(22.3, 11.5), (16.7, 14.3), (16.7, 8.7)],
            ],
            1.3,
            1.0,
        ),
        // Дальний конец стрелки маленький, ближний — большой.
        CameraDeed::Zoom => draw(
            &[&[(14.5, 6.0), (10.5, 14.0)]],
            &[[(16.2, 1.0), (16.2, 8.0), (11.0, 5.0)], [(6.0, 11.5), (15.3, 15.3), (6.5, 21.5)]],
            2.2,
            1.2,
        ),
        CameraDeed::Roll => {
            let round = |k: usize| {
                let turn = std::f32::consts::FRAC_PI_2 * (1.0 + 3.05 * k as f32 / 24.0);
                (10.8 + 7.8 * turn.cos(), 11.0 + 7.8 * turn.sin())
            };
            let arc: Vec<(f32, f32)> = (0..=24).map(round).collect();
            draw(&[&arc], &[[(13.8, 10.5), (22.0, 13.2), (15.5, 20.0)]], 2.6, 1.2);
        }
    }
}

/// Номера тех, чьи середины попали в область.
fn held(list: Vec<(usize, Vec2)>, inside: &dyn Fn(Vec2) -> bool) -> Vec<usize> {
    list.into_iter().filter(|(_, p)| inside(*p)).map(|(i, _)| i).collect()
}

/// Внутри ли точка обводки: считаются обороты, поэтому самопересечения дыр не оставляют.
fn wound(path: &[Vec2], p: Vec2) -> bool {
    let mut turns = 0;
    for (a, b) in path.iter().zip(path.iter().cycle().skip(1)) {
        let side = (b.x - a.x) * (p.y - a.y) - (p.x - a.x) * (b.y - a.y);
        if a.y <= p.y && b.y > p.y && side > 0.0 {
            turns += 1;
        } else if a.y > p.y && b.y <= p.y && side < 0.0 {
            turns -= 1;
        }
    }
    turns != 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lasso_keeps_what_it_crosses_twice() {
        let square = |k: f32| [Vec2::new(-k, -k), Vec2::new(k, -k), Vec2::new(k, k), Vec2::new(-k, k)];
        let twice: Vec<Vec2> = square(2.0).into_iter().chain(square(1.0)).collect();
        assert!(wound(&twice, Vec2::ZERO) && wound(&twice, Vec2::new(1.5, 0.0)) && !wound(&twice, Vec2::new(3.0, 0.0)));
    }

    #[test]
    fn the_numpad_never_changes_the_tool() {
        for digit in 0..legacy::TOOLS.len() as u8 {
            assert!(NUMPAD.iter().any(|(d, _)| *d == digit), "{digit}");
        }
        assert!(numpad_camera(3, false).is_none());
    }

    #[test]
    fn the_lasso_is_closed_by_a_line_seen_on_gray() {
        let gray = 128.0 / 255.0;
        assert_eq!(closing_line([gray; 3]), Color32::BLACK);
        assert_eq!(closing_line([1.0; 3]), Color32::from_gray(128));
        assert_eq!(closing_line([gray, gray, 1.0]), Color32::from_gray(128));
    }

    #[test]
    fn numpad_views_stand_where_the_old_editor_puts_them() {
        let eye = |digit, flat| numpad_camera(digit, flat).unwrap().eye();
        for (digit, flat, at) in [
            (2, false, [0.0, 18.0, -52.0]),
            (2, true, [0.0, 10.0, -52.0]),
            (4, false, [-52.0, 18.0, 0.0]),
            (8, false, [0.0, 18.0, 52.0]),
            (5, false, [0.0, 52.0, 0.0]),
            (0, false, [0.0, -10.0, 0.0]),
        ] {
            assert!(eye(digit, flat).distance(at.into()) < 1e-3, "{digit}: {}", eye(digit, flat));
        }
        assert!(numpad_camera(1, false).is_none());
        // Сверху верх кадра смотрит вдаль, снизу — на зрителя.
        assert!(numpad_camera(5, false).unwrap().axes().1.distance(Vec3::Z) < 1e-3);
        assert!(numpad_camera(0, false).unwrap().axes().1.distance(Vec3::NEG_Z) < 1e-3);
    }

    #[test]
    fn side_views_look_as_in_the_old_editor() {
        let front = side_camera(1, false, 25.0);
        assert!(front.axes().0.distance(Vec3::X) < 1e-3 && front.axes().2.distance(Vec3::Z) < 1e-3);
        let side = side_camera(2, false, 25.0);
        assert!(side.axes().2.distance(Vec3::X) < 1e-3, "слева направо: {:?}", side.axes());
        let top = side_camera(3, false, 25.0);
        assert!(top.axes().2.distance(Vec3::NEG_Y) < 1e-3 && top.axes().0.distance(Vec3::X) < 1e-3);
        assert!(side_camera(1, true, 25.0).axes().2.distance(Vec3::NEG_Z) < 1e-3);
        // Снизу +Z остаётся вверху кадра, поэтому +X уходит влево, а цель — под пол.
        let below = side_camera(3, true, 25.0);
        assert!(below.axes().1.distance(Vec3::Z) < 1e-3 && below.axes().0.distance(Vec3::NEG_X) < 1e-3, "{:?}", below.axes());
        assert!(below.target.distance(Vec3::Y * -10.0) < 1e-3);
    }
}
