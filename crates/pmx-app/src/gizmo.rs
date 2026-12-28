//! Манипулятор в 3D-виде: рукоятки, за которые выбранное двигают, вращают и
//! растягивают мышью. Расчёт рукояток — в `pmx_render::gizmo`, изменение
//! модели — в `pmx_doc::transform`; здесь мышь, отрисовка и кнопки.

use eframe::egui::{self, Color32};
use pmx_doc::transform::{Grab, Transform};
use pmx_render::gizmo::{Drag, Gizmo, Handle, Mode};
use pmx_render::glam::{Mat3, Quat, Vec2, Vec3};
use pmx_render::pick::PickView;

use crate::app::{OpenModel, Tab};
use crate::icons::{self, Icon};

pub const AXIS_COLORS: [Color32; 3] = [Color32::from_rgb(235, 80, 80), Color32::from_rgb(110, 210, 90), Color32::from_rgb(90, 140, 255)];
const LIT: Color32 = Color32::from_rgb(255, 225, 70);

/// Рукоятка, которую сейчас тянут.
struct Active {
    handle: Handle,
    /// Где мышь взяла рукоятку, в координатах 3D-вида.
    start: Vec2,
    /// Манипулятор, каким он был в момент захвата: от него считается всё перетаскивание.
    gizmo: Gizmo,
    grab: Grab,
    /// Ключ, по которому правки одного перетаскивания сливаются в один шаг истории.
    key: u64,
    /// Последнее применённое преобразование.
    last: Option<Transform>,
}

/// Рукоятка манипулятора позы, которую сейчас тянут.
struct FreeActive {
    handle: Handle,
    start: Vec2,
    gizmo: Gizmo,
    serial: u64,
    /// Последнее сообщённое преобразование.
    last: Option<Transform>,
}

/// Во что перетаскивание рукоятки превращает взятое.
fn as_transform(gizmo: &Gizmo, drag: Drag) -> Transform {
    match drag {
        Drag::Move(delta) => Transform::Move(delta),
        Drag::Rotate { axis, angle } => Transform::Rotate { pivot: gizmo.origin, rotation: Quat::from_axis_angle(axis, angle) },
        Drag::Scale(factors) => Transform::Scale { pivot: gizmo.origin, basis: gizmo.basis, factors },
    }
}

pub(crate) struct GizmoTools {
    pub mode: Mode,
    /// Оси манипулятора совпадают с собственными осями объекта, а не модели.
    pub local: bool,
    /// Вместе с костью преобразуются все её потомки.
    pub with_children: bool,
    /// Во сколько раз рукоятки крупнее обычных.
    pub scale: f32,
    /// Пока рукоятку тянут, манипулятора не видно.
    pub shy: bool,
    active: Option<Active>,
    free: Option<FreeActive>,
    hovered: Option<Handle>,
    serial: u64,
}

impl Default for GizmoTools {
    fn default() -> Self {
        Self {
            mode: Mode::Move,
            local: false,
            with_children: false,
            scale: 1.0,
            shy: false,
            active: None,
            free: None,
            hovered: None,
            serial: 0,
        }
    }
}

/// Есть ли на вкладке что двигать манипулятором.
pub(crate) fn has_gizmo(tab: Tab) -> bool {
    matches!(tab, Tab::Vertices | Tab::Faces | Tab::Bones | Tab::Bodies | Tab::Joints)
}

impl GizmoTools {
    /// Что манипулятор возьмёт на этой вкладке.
    pub fn grab(&self, tab: Tab, model: &OpenModel) -> Option<Grab> {
        let pmx = model.doc.pmx();
        match tab {
            Tab::Vertices | Tab::Faces => Grab::vertices(pmx, &model.selected_vertices()),
            // Правка вершинного морфа: двигаются не вершины, а их смещения в морфе.
            Tab::Morphs if model.morph_edit => Grab::morph_vertices(pmx, model.selection.morph.primary()?, &model.selected_vertices()),
            Tab::Bones => Grab::bones(pmx, &model.selection.bone.primary_first(), self.with_children),
            Tab::Bodies => Grab::bodies(pmx, &model.selection.body.primary_first()),
            // У соединения нет размера: растягивать нечего.
            Tab::Joints if self.mode != Mode::Scale => Grab::joints(pmx, &model.selection.joint.primary_first()),
            _ => None,
        }
    }

    fn gizmo(&self, tab: Tab, model: &OpenModel, view: &PickView) -> Option<(Gizmo, Grab)> {
        let grab = self.grab(tab, model)?;
        // Размер тела задан вдоль его собственных осей, поэтому растягивается оно только вдоль них.
        let local = self.local || (self.mode == Mode::Scale && grab.is_bodies());
        let basis = if local { grab.basis(model.doc.pmx()) } else { Mat3::IDENTITY };
        Some((Gizmo::new(view, grab.pivot(), basis, self.mode)?.scaled(self.scale), grab))
    }

    /// Бросить рукоятку, если её держали: вкладку сменили или манипулятор отключён.
    pub fn release(&mut self) {
        self.active = None;
        self.free = None;
        self.hovered = None;
    }

    /// Обработать мышь в 3D-виде. Возвращает `true`, если левая кнопка занята
    /// манипулятором и ни камере, ни выбору доставаться не должна.
    pub fn interact(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        rect: egui::Rect,
        view: &PickView,
        tab: Tab,
        model: &mut OpenModel,
    ) -> bool {
        let primary = egui::PointerButton::Primary;
        let local = |p: egui::Pos2| Vec2::new(p.x - rect.min.x, p.y - rect.min.y);
        let pointer = ui.input(|i| i.pointer.latest_pos()).map(local);

        if let Some(active) = &mut self.active {
            if !response.dragged_by(primary) {
                // Кнопку отпустили: перетаскивание — один шаг истории, следующее начнёт новый.
                self.active = None;
                model.doc.seal();
                ui.ctx().request_repaint();
                return true;
            }
            let transform =
                pointer.and_then(|now| active.gizmo.drag(active.handle, active.start, now)).map(|drag| as_transform(&active.gizmo, drag));
            if let Some(transform) = transform
                && active.last != Some(transform)
            {
                let grab = &active.grab;
                model.doc.edit_held(grab.label(&transform), grab.sections(), active.key, |pmx| grab.apply(pmx, &transform));
                active.last = Some(transform);
                // Модель в 3D-виде обновится в следующем кадре.
                ui.ctx().request_repaint();
            }
            return true;
        }

        let current = self.gizmo(tab, model, view);
        self.hovered = match (&current, pointer) {
            (Some((gizmo, _)), Some(point)) if response.hovered() => gizmo.hit(point),
            _ => None,
        };
        if response.drag_started_by(primary) {
            // Рукоятку берут там, где кнопку нажали, а не там, где движение распознано как перетаскивание.
            let pressed = ui.input(|i| i.pointer.press_origin()).map(local).or(pointer);
            if let (Some((gizmo, grab)), Some(start)) = (current, pressed)
                && let Some(handle) = gizmo.hit(start)
            {
                self.serial += 1;
                self.active = Some(Active { handle, start, gizmo, grab, key: 0x6769_7A6D_0000_0000 | self.serial, last: None });
                self.hovered = Some(handle);
                return true;
            }
        }
        // Щелчок по рукоятке — не выбор того, что под ней.
        self.hovered.is_some() && response.clicked_by(primary)
    }

    /// Нарисовать манипулятор поверх 3D-вида.
    pub fn paint(&self, painter: &egui::Painter, rect: egui::Rect, view: &PickView, tab: Tab, model: &OpenModel) {
        let gizmo = match &self.active {
            // Пока рукоятку тянут, манипулятор едет за объектом, но оси держит прежние.
            Some(_) if self.shy => return,
            Some(active) => {
                let moved = match active.last {
                    Some(Transform::Move(delta)) => delta,
                    _ => Vec3::ZERO,
                };
                Gizmo::new(view, active.gizmo.origin + moved, active.gizmo.basis, active.gizmo.mode).map(|g| g.scaled(self.scale))
            }
            None => self.gizmo(tab, model, view).map(|(gizmo, _)| gizmo),
        };
        let Some(gizmo) = gizmo else { return };
        let lit = self.active.as_ref().map(|a| a.handle).or(self.hovered);
        draw(painter, rect, &gizmo, lit);
    }

    /// Манипулятор, не привязанный к модели: стоит в точке `origin` и сообщает,
    /// как его протащили от места захвата. Нужен режиму позы: там меняется не
    /// модель. Возвращает, занята ли левая кнопка, и текущее перетаскивание с
    /// его номером (у каждого перетаскивания он свой).
    pub fn interact_free(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        rect: egui::Rect,
        view: &PickView,
        origin: Vec3,
    ) -> (bool, Option<(u64, Transform)>) {
        let primary = egui::PointerButton::Primary;
        let local = |p: egui::Pos2| Vec2::new(p.x - rect.min.x, p.y - rect.min.y);
        let pointer = ui.input(|i| i.pointer.latest_pos()).map(local);
        self.active = None;
        // У позы нет размера: растягивать нечего.
        if self.mode == Mode::Scale {
            self.mode = Mode::Rotate;
        }
        if let Some(free) = &mut self.free {
            if !response.dragged_by(primary) {
                self.free = None;
                ui.ctx().request_repaint();
                return (true, None);
            }
            let transform =
                pointer.and_then(|now| free.gizmo.drag(free.handle, free.start, now)).map(|drag| as_transform(&free.gizmo, drag));
            // Пока мышь стоит, сообщать нечего: поза уже такая.
            if transform.is_none() || transform == free.last {
                return (true, None);
            }
            free.last = transform;
            // Поза в 3D-виде обновится в следующем кадре.
            ui.ctx().request_repaint();
            return (true, transform.map(|transform| (free.serial, transform)));
        }
        let gizmo = Gizmo::new(view, origin, Mat3::IDENTITY, self.mode);
        self.hovered = match (&gizmo, pointer) {
            (Some(gizmo), Some(point)) if response.hovered() => gizmo.hit(point),
            _ => None,
        };
        if response.drag_started_by(primary) {
            let pressed = ui.input(|i| i.pointer.press_origin()).map(local).or(pointer);
            if let (Some(gizmo), Some(start)) = (gizmo, pressed)
                && let Some(handle) = gizmo.hit(start)
            {
                self.serial += 1;
                self.free = Some(FreeActive { handle, start, gizmo, serial: self.serial, last: None });
                self.hovered = Some(handle);
                return (true, None);
            }
        }
        (self.hovered.is_some() && response.clicked_by(primary), None)
    }

    /// Нарисовать манипулятор позы в точке `origin`.
    pub fn paint_free(&self, painter: &egui::Painter, rect: egui::Rect, view: &PickView, origin: Vec3) {
        if let Some(gizmo) = Gizmo::new(view, origin, Mat3::IDENTITY, self.mode) {
            draw(painter, rect, &gizmo, self.free.as_ref().map(|f| f.handle).or(self.hovered));
        }
    }

    /// Кнопки манипулятора в левом верхнем углу 3D-вида.
    /// Меню правой кнопки у рукоятки. `true` — манипулятор просят убрать.
    pub fn menu(&mut self, response: &egui::Response, tab: Tab) -> bool {
        let open = egui::Popup::is_id_open(&response.ctx, response.id.with("popup"));
        if !open && !(response.secondary_clicked() && self.hovered.is_some()) {
            return false;
        }
        let mut hide = false;
        egui::Popup::context_menu(response).show(|ui| {
            for (mode, title) in [(Mode::Move, t!("Двигать")), (Mode::Rotate, t!("Вращать")), (Mode::Scale, t!("Растягивать"))]
            {
                if ui.add_enabled(tab != Tab::Joints || mode != Mode::Scale, egui::Button::selectable(self.mode == mode, title)).clicked() {
                    self.mode = mode;
                    ui.close();
                }
            }
            ui.separator();
            if !matches!(tab, Tab::Vertices | Tab::Faces | Tab::Morphs) {
                ui.checkbox(&mut self.local, t!("Оси объекта"));
            }
            if tab == Tab::Bones {
                ui.checkbox(&mut self.with_children, t!("С потомками"));
            }
            if ui.button(t!("Скрыть")).clicked() {
                hide = true;
                ui.close();
            }
        });
        hide
    }

    pub fn toolbar(&mut self, ui: &mut egui::Ui, rect: egui::Rect, tab: Tab, blocked: bool, posing: bool, keys: [&str; 3]) {
        if (tab == Tab::Joints || posing) && self.mode == Mode::Scale {
            self.mode = Mode::Move;
        }
        let place = egui::Rect::from_min_size(rect.min + egui::vec2(10.0, 8.0), egui::vec2((rect.width() - 16.0).max(0.0), 30.0));
        ui.scope_builder(egui::UiBuilder::new().max_rect(place).layout(egui::Layout::left_to_right(egui::Align::Center)), |ui| {
            crate::theme::overlay(ui).show(ui, |ui| {
                ui.horizontal(|ui| {
                    if blocked {
                        ui.weak(t!("В режиме позы и при загруженном движении модель здесь не правится"));
                        return;
                    }
                    for ((mode, icon, title), keys) in [
                        (Mode::Move, Icon::Move, t!("Двигать")),
                        (Mode::Rotate, Icon::Rotate, t!("Вращать")),
                        (Mode::Scale, Icon::Scale, t!("Растягивать")),
                    ]
                    .into_iter()
                    .zip(keys)
                    {
                        if (tab == Tab::Joints || posing) && mode == Mode::Scale {
                            continue;
                        }
                        if icons::named_button(ui, true, self.mode == mode, icon, title, &format!("{title}   {keys}")).clicked() {
                            self.mode = mode;
                        }
                    }
                    if posing {
                        ui.separator();
                        ui.weak(t!("поза: модель не меняется"));
                        return;
                    }
                    if !matches!(tab, Tab::Vertices | Tab::Faces | Tab::Morphs) {
                        ui.separator();
                        ui.checkbox(&mut self.local, t!("Оси объекта")).on_hover_text(t!(
                            "Манипулятор повёрнут так же, как само тело или соединение; у кости — по её локальным осям, если они заданы"
                        ));
                    }
                    if tab == Tab::Bones {
                        ui.checkbox(&mut self.with_children, t!("С потомками"))
                            .on_hover_text(t!("Вместе с костью преобразуются все кости, идущие от неё"));
                    }
                });
            });
        });
    }
}

/// Нарисовать рукоятки манипулятора; `lit` — рукоятка под мышью или в руке.
fn draw(painter: &egui::Painter, rect: egui::Rect, gizmo: &Gizmo, lit: Option<Handle>) {
    let screen = |p: Vec2| egui::pos2(rect.min.x + p.x, rect.min.y + p.y);
    for (index, base) in AXIS_COLORS.into_iter().enumerate() {
        let color = if lit == Some(Handle::Axis(index)) { LIT } else { base };
        let points: Vec<egui::Pos2> = gizmo.outline(index).into_iter().map(screen).collect();
        let Some(&tip) = points.last() else { continue };
        painter.add(egui::Shape::line(points, egui::Stroke::new(2.5, color)));
        match gizmo.mode {
            Mode::Move => {
                painter.circle_filled(tip, 4.5, color);
            }
            Mode::Scale => {
                painter.rect_filled(egui::Rect::from_center_size(tip, egui::Vec2::splat(9.0)), 0.0, color);
            }
            Mode::Rotate => {}
        }
    }
    if gizmo.has_centre() {
        let color = if lit == Some(Handle::Centre) { LIT } else { Color32::WHITE };
        // Только обводка: то, что стоит под меткой (вершина, кость), должно быть видно.
        painter.circle_stroke(screen(gizmo.centre()), 6.0, egui::Stroke::new(1.5, color));
    }
}
