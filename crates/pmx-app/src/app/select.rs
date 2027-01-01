//! Инструменты выбора и построения в 3D-виде: чем выбирать, что выбирать,
//! маска, построение вершин, граней и костей щелчками.

use pmx_doc::ops::shape;
use pmx_render::glam::Vec2;

use super::*;
use crate::settings::Layout;

/// Чем выбирают в 3D-виде.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SelectTool {
    /// Только щелчок.
    Point,
    #[default]
    Rect,
    /// Обводка от руки.
    Lasso,
    /// Круг под указателем: всё, по чему он прошёл.
    Circle,
    /// Грань под указателем.
    Face,
    /// Круг, который растягивают от середины.
    Ring,
    /// Левая кнопка ничего не выбирает.
    Off,
}

/// Виды объектов 3D-вида в порядке кнопок старого редактора.
pub(super) const KINDS: [Tab; 5] = [Tab::Vertices, Tab::Faces, Tab::Bones, Tab::Bodies, Tab::Joints];

/// Что строят щелчки.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Build {
    /// Каждые три точки — грань.
    Faces,
    /// Каждая следующая кость — потомок предыдущей.
    Bones,
}

pub(super) struct ViewTools {
    pub tool: SelectTool,
    /// Какие виды объектов выбирает мышь в виде Legacy и какой из них держит манипулятор.
    pub kinds: [bool; 5],
    pub main: Tab,
    pub gizmo: bool,
    /// Радиус круга выбора в точках экрана.
    pub radius: f32,
    path: Vec<egui::Pos2>,
    /// Были ли видны выбранные грани и нажата ли их кнопка, когда в последний раз брали инструмент граней.
    pub faces_before: [bool; 2],
    pub build: Option<Build>,
    /// Точки начатой грани или последняя кость цепочки.
    pub corners: Vec<usize>,
    /// Следующая грань продолжает предыдущую: достаточно одной новой точки.
    pub strip: bool,
    /// Брать готовую вершину, если щелчок рядом с ней.
    pub snap: bool,
    pub saved_camera: Option<Camera>,
}

impl Default for ViewTools {
    fn default() -> Self {
        Self {
            tool: SelectTool::default(),
            kinds: [true, false, false, false, false],
            main: Tab::Vertices,
            gizmo: true,
            radius: 40.0,
            path: Vec::new(),
            faces_before: [false; 2],
            build: None,
            corners: Vec::new(),
            strip: false,
            snap: true,
            saved_camera: None,
        }
    }
}

/// Область, которой выбирают, в координатах 3D-вида.
enum Region {
    Click(Vec2),
    Rect(Vec2, Vec2),
    Lasso(Vec<Vec2>),
    Circle(Vec2, f32),
    /// Всё, что задел круг, пройдя от точки до точки: между кадрами мышь прыгает далеко.
    Swept(Vec2, Vec2, f32),
}

impl Region {
    fn holds(&self, p: Vec2) -> bool {
        match self {
            Region::Click(_) => false,
            Region::Rect(a, b) => {
                let (min, max) = (a.min(*b), a.max(*b));
                p.cmpge(min).all() && p.cmple(max).all()
            }
            Region::Circle(centre, radius) => centre.distance(p) <= *radius,
            Region::Swept(a, b, radius) => {
                let along = ((p - *a).dot(*b - *a) / a.distance_squared(*b).max(1e-6)).clamp(0.0, 1.0);
                a.lerp(*b, along).distance(p) <= *radius
            }
            Region::Lasso(path) => {
                let mut inside = false;
                for (a, b) in path.iter().zip(path.iter().cycle().skip(1)) {
                    if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
                        inside = !inside;
                    }
                }
                inside
            }
        }
    }
}

const PRIMARY: egui::PointerButton = egui::PointerButton::Primary;

impl App {
    pub(super) fn legacy(&self) -> bool {
        self.settings.layout == Layout::Legacy
    }

    /// Какие виды объектов сейчас показаны и выбираются в 3D-виде.
    pub(super) fn view_kinds(&self) -> Vec<Tab> {
        if !self.legacy() {
            return vec![self.tab];
        }
        let own = KINDS.iter().zip(self.view.kinds).filter(|(_, on)| *on).map(|(tab, _)| *tab);
        // Мягкие тела своей кнопки не имеют: они видны, пока открыт их список.
        own.chain((self.tab == Tab::SoftBodies).then_some(Tab::SoftBodies)).collect()
    }

    /// Вид объектов, который двигает манипулятор и которым заняты кисти.
    pub(super) fn view_tab(&self) -> Tab {
        if !self.legacy() {
            return self.tab;
        }
        if self.tab == Tab::Morphs && self.model.as_ref().is_some_and(|m| m.morph_edit) {
            return Tab::Morphs;
        }
        let kinds = self.view_kinds();
        if kinds.contains(&self.view.main) { self.view.main } else { kinds.first().copied().unwrap_or(Tab::Info) }
    }

    /// Показать вид объектов в 3D: включить его кнопку, а в новом виде — перейти на вкладку.
    pub(super) fn show_kind(&mut self, kind: Tab) {
        if let Some(at) = KINDS.iter().position(|k| *k == kind)
            && self.legacy()
        {
            self.set_old_kind(at, true);
            self.view.main = kind;
        }
    }

    pub(super) fn toggle_kind(&mut self, kind: Tab) {
        let Some(at) = KINDS.iter().position(|k| *k == kind) else { return };
        if !self.legacy() {
            self.go_to(kind);
        } else if self.view.kinds[at] {
            self.set_old_kind(at, false);
        } else {
            self.show_kind(kind);
        }
    }

    pub(super) fn set_tool(&mut self, tool: SelectTool) {
        if self.legacy() { self.set_old_tool(tool) } else { self.view.tool = tool }
    }

    pub(super) fn kind_on(&self, kind: Tab) -> bool {
        self.view_kinds().contains(&kind)
    }

    /// Левая кнопка в 3D-виде выбирает, а не вращает камеру.
    pub(super) fn left_selects(&self) -> bool {
        self.model.is_some()
            && self.view.tool != SelectTool::Off
            && (self.picks_vertices()
                || ((self.settings.mouse.left_selects || self.legacy()) && self.view_kinds().iter().any(|k| KINDS.contains(k))))
    }

    /// Выбор мышью в 3D-виде нынешним инструментом: вершины, грани, кости, тела, соединения.
    pub(super) fn select_in_view(&mut self, ui: &egui::Ui, response: &egui::Response, rect: egui::Rect) {
        let (pointer, pressed, modifiers) = ui.input(|i| (i.pointer.latest_pos(), i.pointer.press_origin(), i.modifiers));
        let Some(now) = pointer else { return };
        let (started, dragging, stopped) =
            (response.drag_started_by(PRIMARY), response.dragged_by(PRIMARY), response.drag_stopped_by(PRIMARY));
        let clicked = response.clicked_by(PRIMARY);
        if started {
            // Начало — там, где кнопку нажали, а не там, где движение распознано как перетаскивание.
            self.vertex_tools.drag_start = pressed.or(pointer);
            self.view.path = self.vertex_tools.drag_start.into_iter().collect();
        }
        let before = self.view.path.last().copied().unwrap_or(now);
        if dragging && self.view.path.last().is_none_or(|last| last.distance(now) > 2.0) {
            self.view.path.push(now);
        }
        let tool = self.view.tool;
        let start = self.vertex_tools.drag_start.unwrap_or(now);
        self.selection_rect = (tool == SelectTool::Rect && dragging).then(|| egui::Rect::from_two_pos(start, now));

        // Координаты мыши переводятся в координаты 3D-вида.
        let local = |p: egui::Pos2| Vec2::new(p.x - rect.min.x, p.y - rect.min.y);
        // Движение в пару пикселей — это щелчок дрогнувшей рукой, а не выбор пустой области.
        let still = start.distance(now) < 3.0;
        let region = match tool {
            SelectTool::Off => None,
            SelectTool::Circle if clicked || dragging => Some(Region::Swept(local(before), local(now), self.view.radius)),
            SelectTool::Face if clicked || dragging => Some(Region::Click(local(now))),
            _ if clicked || (stopped && still) => Some(Region::Click(local(now))),
            SelectTool::Rect if stopped => Some(Region::Rect(local(start), local(now))),
            SelectTool::Lasso if stopped => Some(Region::Lasso(self.view.path.iter().map(|p| local(*p)).collect())),
            SelectTool::Ring if stopped => Some(Region::Circle(local(start), start.distance(now))),
            _ => None,
        };
        if stopped {
            self.vertex_tools.drag_start = None;
            self.view.path.clear();
        }
        let Some(region) = region else { return };
        // Щелчок с Ctrl по кости или телу добавляет его к выбранным; у вершин Ctrl убирает.
        let mut mode = match (modifiers.command, modifiers.shift) {
            (true, _) => SelectMode::Remove,
            (_, true) => SelectMode::Add,
            _ => SelectMode::Replace,
        };
        // Круг и грань под указателем набирают выбор, пока кнопка зажата.
        let gathering = matches!(tool, SelectTool::Circle | SelectTool::Face) && dragging && !started;
        if gathering && mode == SelectMode::Replace {
            mode = SelectMode::Add;
        }
        self.apply_region(&region, mode, rect, !gathering, modifiers.command);
        // Выбор виден со следующего кадра; неподвижный круг кадров не требует.
        if !gathering || ui.input(|i| i.pointer.is_moving()) {
            ui.ctx().request_repaint();
        }
    }

    fn apply_region(&mut self, region: &Region, mode: SelectMode, rect: egui::Rect, fresh: bool, toggle: bool) {
        let view = PickView::new(&self.camera, rect.width(), rect.height());
        let reach = self.settings.mouse.reach;
        let kinds = self.view_kinds();
        if self.picks_vertices() {
            let taken = self.vertices_in(region, &view, reach);
            let objects = kinds.iter().any(|k| matches!(k, Tab::Bones | Tab::Bodies | Tab::Joints));
            let Some(model) = &mut self.model else { return };
            if fresh {
                model.remember_selection();
            }
            // Щелчок по вершине не должен заодно менять выбор костей и тел.
            let hit = !taken.is_empty();
            model.select_vertices(taken, mode);
            if !objects || (hit && matches!(region, Region::Click(_))) {
                return;
            }
        }
        for kind in kinds {
            match (kind, region) {
                (Tab::Bones | Tab::Bodies | Tab::Joints, Region::Click(at)) => {
                    if self.pick_object(kind, &view, *at, toggle || mode == SelectMode::Add) {
                        return;
                    }
                }
                (Tab::Bones | Tab::Bodies | Tab::Joints, _) => self.objects_in(kind, &view, |p| region.holds(p), mode),
                _ => {}
            }
        }
    }

    /// Вершины под областью; у граней берутся вершины грани под указателем.
    fn vertices_in(&self, region: &Region, view: &PickView, reach: f32) -> Vec<usize> {
        let Some(model) = &self.model else { return Vec::new() };
        let (positions, normals) = self.shown_vertices();
        let facing_only = self.vertex_tools.facing_only;
        let pickable = model.pickable();
        let allowed = |i: usize| pickable[i] && (!facing_only || self.in_front(i, view, positions[i], normals[i]));
        let by_face = self.view.tool == SelectTool::Face || (self.kind_on(Tab::Faces) && !self.kind_on(Tab::Vertices));
        match region {
            Region::Click(at) if by_face => {
                let pmx = model.doc.pmx();
                self.face_under(view, *at, &positions).map(|n| mesh::triangle_vertices(pmx, &[n])).unwrap_or_default()
            }
            Region::Click(at) => pick::nearest(view, &positions, *at, reach, allowed).into_iter().collect(),
            _ => (0..positions.len()).filter(|&i| view.project(positions[i]).is_some_and(|p| region.holds(p)) && allowed(i)).collect(),
        }
    }

    /// Номер видимой грани под точкой 3D-вида.
    pub(super) fn face_under(&self, view: &PickView, at: Vec2, positions: &[[f32; 3]]) -> Option<usize> {
        let masked = self.model.as_ref()?.masked_faces();
        self.face_among(view, at, positions, |n, _, _| !masked.get(n).copied().unwrap_or(false))
    }

    /// Ближайшая под точкой грань видимых материалов из тех, что пропускает `allowed`:
    /// он получает номер грани, её материал и углы.
    pub(super) fn face_among(
        &self,
        view: &PickView,
        at: Vec2,
        positions: &[[f32; 3]],
        allowed: impl Fn(usize, Option<usize>, [u32; 3]) -> bool,
    ) -> Option<usize> {
        let model = self.model.as_ref()?;
        let pmx = model.doc.pmx();
        let hidden = |m: usize| model.hidden.get(m).copied().unwrap_or(false);
        let shown = mesh::triangles(pmx)
            .into_iter()
            .enumerate()
            .filter(|(_, t)| !t.material.is_some_and(hidden))
            .map(|(n, t)| (n, t.material, [pmx.faces[t.start], pmx.faces[t.start + 1], pmx.faces[t.start + 2]]))
            .filter(|(n, material, corners)| allowed(*n, *material, *corners))
            .map(|(n, _, corners)| (n, corners));
        pick::triangle(view, positions, shown, at)
    }

    /// Выбрать кости, тела или соединения, чьи середины попали в область.
    pub(super) fn objects_in(&mut self, kind: Tab, view: &PickView, holds: impl Fn(Vec2) -> bool, mode: SelectMode) {
        let Some(list) = kind.list() else { return };
        let Some(model) = &mut self.model else { return };
        let pmx = model.doc.pmx();
        // Кости ищут там, где они нарисованы: в позе, а скрытые — только если их показали.
        let shown: Vec<(usize, [f32; 3])> = match list {
            List::Bones => self.bones.iter().map(|h| (h.bone, h.head.into())).collect(),
            List::Bodies => shown_physics(pmx, self.playback.as_ref()).0.iter().map(|b| b.position).enumerate().collect(),
            _ => shown_physics(pmx, self.playback.as_ref()).1.iter().map(|j| j.position).enumerate().collect(),
        };
        let mut found: Vec<usize> = shown.into_iter().filter(|(_, at)| view.project(*at).is_some_and(&holds)).map(|(i, _)| i).collect();
        if let Some(unseen) = [List::Bodies, List::Joints].iter().position(|l| *l == list).map(|n| &self.unseen[n]) {
            found.retain(|i| !unseen.contains(i));
        }
        found.sort_unstable();
        // Пустая рамка снимает выбор, как и щелчок по пустому месту.
        if found.is_empty() {
            if mode == SelectMode::Replace {
                model.selection.of(list).set(None);
            }
            return;
        }
        let picked = model.selection.of(list);
        match mode {
            SelectMode::Replace => picked.set_many(found, None),
            SelectMode::Add => picked.add(found),
            SelectMode::Remove => {
                let kept: Vec<usize> = picked.all().into_iter().filter(|i| !found.contains(i)).collect();
                picked.set_many(kept, picked.primary());
            }
        }
        self.filter.clear();
        self.reveal = true;
    }

    /// Обводка, круги и начатая грань поверх 3D-вида.
    pub(super) fn paint_tool(&self, painter: &egui::Painter, rect: egui::Rect, view: &PickView, pointer: Option<egui::Pos2>) {
        let stroke = egui::Stroke::new(1.5, Color32::from_rgb(255, 160, 40));
        let here = pointer.filter(|at| rect.contains(*at));
        if let Some(build) = self.view.build {
            let Some(p) = self.document().map(Document::pmx) else { return };
            let place = |i: &usize| match build {
                Build::Faces => p.vertices.get(*i).map(|v| v.position),
                Build::Bones => p.bones.get(*i).map(|b| b.position),
            };
            let corners = self.view.corners.iter().filter_map(place).filter_map(|at| view.project(at));
            let points: Vec<egui::Pos2> = corners.map(|at| egui::pos2(rect.min.x + at.x, rect.min.y + at.y)).chain(here).collect();
            for at in &points {
                painter.circle_stroke(*at, 4.0, stroke);
            }
            painter.line(points, stroke);
            return;
        }
        if !self.left_selects() {
            return;
        }
        match (self.view.tool, self.vertex_tools.drag_start, here) {
            (SelectTool::Circle, _, Some(at)) => {
                painter.circle_stroke(at, self.view.radius, stroke);
            }
            (SelectTool::Ring, Some(from), Some(at)) => {
                painter.circle_stroke(from, from.distance(at), stroke);
            }
            (SelectTool::Lasso, Some(_), _) => {
                painter.line(self.view.path.clone(), stroke);
            }
            _ => {}
        }
    }

    // ───────────────────────────── маска ─────────────────────────────

    /// Скрыть выбранные вершины вместе с их гранями; с `rest` — всё, кроме них.
    pub(super) fn mask_selection(&mut self, rest: bool) {
        let legacy = self.legacy();
        let Some(model) = &mut self.model else { return };
        if !model.vertex_selection.contains(&true) {
            self.say(t!("Сначала выберите вершины или грани"));
            return;
        }
        // Прежний вид показывал ровно выбранное, хотя бы оно и было скрыто.
        let afresh = rest && legacy;
        let mask = model.vertex_selection.iter().zip(&model.masked).map(|(chosen, masked)| *masked && !afresh || *chosen != rest).collect();
        model.set_mask(mask);
        let count = model.masked.iter().filter(|m| **m).count();
        self.say(t!("Скрыто вершин: {}. Модель при этом не меняется", count));
    }

    /// Показать скрытое. Старый редактор при этом заново накладывал маску окна «Маскировка».
    pub(super) fn unmask(&mut self) {
        if self.legacy() {
            return self.apply_mask();
        }
        self.form.forget_mask();
        if let Some(model) = &mut self.model {
            model.set_mask(vec![false; model.masked.len()]);
            model.hidden.fill(false);
        }
    }

    pub(super) fn invert_mask(&mut self) {
        if let Some(model) = &mut self.model {
            model.set_mask(model.masked.iter().map(|m| !m).collect());
        }
    }

    /// Вернуть выбор вершин, который был до последнего изменения.
    pub(super) fn restore_selection(&mut self) {
        if self.legacy() {
            return self.restore_choice();
        }
        let Some(model) = &mut self.model else { return };
        if model.past_selection.len() == model.vertex_selection.len() {
            std::mem::swap(&mut model.past_selection, &mut model.vertex_selection);
            model.selection_version += 1;
        }
    }

    /// Добавить к выбранным вершины не дальше `reach` от них.
    pub(super) fn select_near(&mut self, reach: f32) {
        self.choose_vertices(|m| {
            let p = m.doc.pmx();
            let chosen: Vec<Vec3> = m.selected_vertices().iter().map(|v| p.vertices[*v].position.into()).collect();
            // Вершины раскладываются по клеткам размером с расстояние: соседи — только в ближних клетках.
            let cell = |at: Vec3| (at / reach.max(1e-6)).floor().as_ivec3();
            let mut cells: std::collections::HashMap<_, Vec<Vec3>> = std::collections::HashMap::new();
            chosen.into_iter().for_each(|at| cells.entry(cell(at)).or_default().push(at));
            let near = |at: Vec3| {
                let home = cell(at);
                (0..27).any(|k| {
                    let step = pmx_render::glam::IVec3::new(k % 3 - 1, k / 3 % 3 - 1, k / 9 - 1);
                    cells.get(&(home + step)).is_some_and(|c| c.iter().any(|have| have.distance(at) <= reach))
                })
            };
            (0..p.vertices.len()).filter(|v| m.vertex_selection[*v] || near(p.vertices[*v].position.into())).collect()
        });
    }

    // ───────────────────────────── построение ─────────────────────────────

    /// Точка модели под указателем; `at` — от угла вида.
    pub(super) fn surface_at(&self, at: egui::Vec2, view: &PickView) -> Option<Vec3> {
        let at = Vec2::new(at.x, at.y);
        let (positions, _) = self.shown_vertices();
        let n = self.face_under(view, at, &positions)?;
        self.place_on_face(n, at, view, &positions)
    }

    /// Где луч через точку вида пересекает плоскость этой грани.
    pub(super) fn place_on_face(&self, n: usize, at: Vec2, view: &PickView, positions: &[[f32; 3]]) -> Option<Vec3> {
        let (origin, direction) = view.ray(at);
        let f = &self.document()?.pmx().faces;
        let [a, b, c] = [0, 1, 2].map(|k| Vec3::from(positions[f[n * 3 + k] as usize]));
        let normal = (b - a).cross(c - a);
        let along = (a - origin).dot(normal) / direction.dot(normal);
        along.is_finite().then(|| origin + direction * along)
    }

    pub(super) fn build_in_view(&mut self, ui: &egui::Ui, rect: egui::Rect, view: &PickView) {
        let (Some(at), Some(build)) = (ui.input(|i| i.pointer.interact_pos()), self.view.build) else { return };
        let at = Vec2::new(at.x - rect.min.x, at.y - rect.min.y);
        let (positions, _) = self.shown_vertices();
        let (origin, direction) = view.ray(at);
        // Точка — на поверхности под указателем, а мимо модели — в плоскости экрана через центр вращения.
        let on_face = self.surface_at(egui::vec2(at.x, at.y), view);
        let forward = view.forward();
        let place = on_face.unwrap_or_else(|| {
            let depth = (self.camera.target - origin).dot(forward) / direction.dot(forward);
            origin + direction * depth
        });
        match build {
            Build::Faces => {
                let near = self.view.snap.then(|| pick::nearest(view, &positions, at, 8.0, |_| true)).flatten();
                self.build_corner(near, place, forward);
            }
            Build::Bones => self.build_bone(place),
        }
        ui.ctx().request_repaint();
    }

    fn build_corner(&mut self, near: Option<usize>, place: Vec3, forward: Vec3) {
        let mut corners = std::mem::take(&mut self.view.corners);
        let Some(model) = &mut self.model else { return };
        let material = model.selection.material.primary();
        let count = model.doc.pmx().vertices.len();
        corners.retain(|c| *c < count);
        let corner = near.unwrap_or(count);
        if corners.contains(&corner) {
            self.view.corners = corners;
            return;
        }
        corners.push(corner);
        let done = corners.len() == 3;
        model.doc.edit("Построить грань", mesh::SECTIONS, |p| {
            if near.is_none() {
                p.vertices.push(pmx::Vertex { position: place.into(), normal: (-forward).into(), ..pmx::Vertex::default() });
            }
            if !done {
                return;
            }
            let own: Vec<Vec3> = corners.iter().map(|c| p.vertices[*c].position.into()).collect();
            let mut face = [corners[0], corners[1], corners[2]].map(|c| c as u32);
            // Лицо грани — к тому, кто её строит.
            if (own[1] - own[0]).cross(own[2] - own[0]).dot(forward) > 0.0 {
                face.swap(1, 2);
            }
            shape::add_triangle(p, material, face);
        });
        model.reconcile();
        model.select_vertices(corners.iter().copied(), SelectMode::Replace);
        if done {
            // Полоса продолжается от последнего ребра.
            corners = if self.view.strip { corners.split_off(1) } else { Vec::new() };
        }
        self.view.corners = corners;
    }

    fn build_bone(&mut self, place: Vec3) {
        use pmx::BoneFlags as F;
        let Some(model) = &mut self.model else { return };
        let count = model.doc.pmx().bones.len();
        let last = self.view.corners.last().copied().filter(|b| *b < count);
        let parent = last.or(model.selection.bone.primary()).map_or(pmx::NONE, |b| b as i32);
        model.doc.edit("Построить кость", Sections::BONES | Sections::FRAMES, |p| {
            p.bones.push(pmx::Bone {
                name: t!("кость{}", count),
                parent,
                position: place.into(),
                tail_offset: [0.0, 0.5, 0.0],
                flags: F::ROTATABLE | F::VISIBLE | F::ENABLED,
                ..pmx::Bone::default()
            });
            if let Some(last) = last {
                p.bones[last].flags |= F::TAIL_IS_BONE;
                p.bones[last].tail_bone = count as i32;
            }
        });
        model.reconcile();
        model.selection.bone.set(Some(count));
        self.view.corners = vec![count];
    }
}
