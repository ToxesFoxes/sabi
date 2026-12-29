//! 3D-вид: выбор мышью, кисть, точки вершин, отрисовка.

use super::*;

/// Камеры боковых видов: спереди, сбоку, сверху, без перспективы.
pub(super) fn side_cameras() -> [Camera; 3] {
    [(0.0, 0.0), (-90.0, 0.0), (0.0, 89.0)].map(|(yaw, pitch)| {
        let mut camera = Camera::default();
        camera.set_flat(true);
        camera.look_from(yaw, pitch);
        camera
    })
}

/// Цвет веса: от синего (мало) через зелёный к красному (вся вершина).
pub(crate) fn heat_color(weight: f32) -> [f32; 3] {
    let t = weight * 2.0 - 1.0;
    [t.clamp(0.0, 1.0), 1.0 - t.abs(), (-t).clamp(0.0, 1.0)]
}

impl App {
    /// Закрашивать ли поверхность весом выбранной кости.
    fn heat_shown(&self) -> bool {
        use crate::settings::OldMode as M;
        if self.legacy() && matches!(self.settings.show().old.mode, M::Weight | M::WeightType | M::Uv | M::Uva) {
            return self.model.is_some();
        }
        self.view_tab() == Tab::Vertices && self.vertex_tools.heat && self.vertex_tools.bone >= 0
    }

    /// Перечитать текстуры, файлы которых изменились на диске.
    pub(super) fn watch_textures(&mut self, ctx: &egui::Context) {
        const EVERY: Duration = Duration::from_secs(1);
        ctx.request_repaint_after(EVERY);
        if self.watched_at.elapsed() < EVERY {
            return;
        }
        self.watched_at = Instant::now();
        let Some(model) = &self.model else { return };
        let dir = model.base_dir();
        let stamps: Vec<_> = model.doc.pmx().textures.iter().map(|t| crate::thumbs::modified(&dir.join(t))).collect();
        let changed = self.texture_stamps.len() == stamps.len() && self.texture_stamps != stamps;
        self.texture_stamps = stamps;
        if changed {
            self.reload_textures();
        }
    }

    /// Прочитать все текстуры модели заново.
    pub fn reload_textures(&mut self) {
        let options = self.prepare_options();
        let Some(model) = &mut self.model else { return };
        let dir = model.base_dir();
        self.renderer.forget_textures(&mut model.gpu);
        self.effects.forget_textures();
        self.renderer.sync_materials(&self.gpu.device, &self.gpu.queue, &mut model.gpu, model.doc.pmx(), &dir, &options);
        self.say(t!("Текстуры перечитаны"));
    }

    /// Где точка модели находится в окне. `None` — позади камеры или 3D-вид ещё не показан.
    pub fn screen_point(&self, point: [f32; 3]) -> Option<egui::Pos2> {
        let rect = self.view_rect;
        if !rect.is_positive() {
            return None;
        }
        let at = PickView::new(&self.camera, rect.width(), rect.height()).project(point)?;
        Some(egui::pos2(rect.min.x + at.x, rect.min.y + at.y))
    }

    /// Сила морфа в предпросмотре.
    pub fn morph_weight(&self, morph: usize) -> f32 {
        self.model.as_ref().and_then(|m| m.morph_weights.get(morph)).copied().unwrap_or(0.0)
    }

    /// Задать силу морфа в предпросмотре. В модель это ничего не записывает.
    pub fn set_morph_weight(&mut self, morph: usize, weight: f32) {
        if let Some(stored) = self.model.as_mut().and_then(|m| m.morph_weights.get_mut(morph)) {
            *stored = weight;
        }
    }

    /// Положения и нормали вершин в том виде, в каком модель сейчас показана:
    /// в позе, если загружено движение, иначе исходные.
    pub(super) fn shown_vertices(&self) -> (Vec<[f32; 3]>, Vec<[f32; 3]>) {
        let Some(model) = &self.model else { return (Vec::new(), Vec::new()) };
        let pmx = model.doc.pmx();
        let posed = match (&self.playback, &self.preview) {
            (Some(playback), _) => Some(&playback.posed),
            (None, Some(preview)) => Some(&preview.posed),
            (None, None) => None,
        };
        match posed {
            Some(posed) if posed.len() == pmx.vertices.len() => {
                (posed.iter().map(|v| v.position).collect(), posed.iter().map(|v| v.normal).collect())
            }
            _ => (pmx.vertices.iter().map(|v| v.position).collect(), pmx.vertices.iter().map(|v| v.normal).collect()),
        }
    }

    /// Вершинный морф, который сейчас правят в 3D-виде.
    pub(super) fn morph_editing(&self) -> Option<usize> {
        let model = self.model.as_ref()?;
        if self.tab != Tab::Morphs || !model.morph_edit || self.playback.is_some() {
            return None;
        }
        let index = model.selection.morph.primary()?;
        matches!(model.doc.pmx().morphs.get(index)?.offsets, MorphOffsets::Vertex(_)).then_some(index)
    }

    /// На этой вкладке в 3D-виде выбирают вершины.
    pub(super) fn picks_vertices(&self) -> bool {
        let kinds = self.view_kinds();
        self.model.is_some() && (kinds.contains(&Tab::Vertices) || kinds.contains(&Tab::Faces) || self.morph_editing().is_some())
    }

    /// Веса морфов, с которыми модель надо показать. Морфы видны только на своей
    /// вкладке: на остальных правят саму модель, и она должна быть как в файле.
    pub(super) fn preview_weights(&self) -> Option<Vec<f32>> {
        let model = self.model.as_ref()?;
        if self.tab != Tab::Morphs || self.playback.is_some() {
            return None;
        }
        // Морф, который правят, показан один и в полную силу: вершины стоят
        // ровно там, куда он их ставит, и манипулятор двигает то, что видно.
        if let Some(index) = self.morph_editing() {
            let mut weights = vec![0.0; model.morph_weights.len()];
            *weights.get_mut(index)? = 1.0;
            return Some(weights);
        }
        model.morph_weights.iter().any(|w| *w != 0.0).then(|| model.morph_weights.clone())
    }

    /// Показать модель с морфами предпросмотра или вернуть её в исходный вид.
    pub(super) fn update_preview(&mut self) {
        let Some(weights) = self.preview_weights() else {
            if self.preview.take().is_some() {
                self.preview_serial += 1;
                // Движение, если оно загружено, само показывает модель в своей позе.
                if self.playback.is_none() {
                    self.restore_rest();
                }
            }
            return;
        };
        let Some(model) = &mut self.model else { return };
        let pmx = model.doc.pmx();
        let revision = model.doc.revision();
        let key = (revision, weights.iter().map(|w| w.to_bits()).collect::<Vec<_>>());
        if self.preview.as_ref().is_some_and(|p| p.key == key) {
            return;
        }
        if self.preview_rig.as_ref().is_none_or(|(_, built_for)| *built_for != revision) {
            self.preview_rig = Some((Rig::new(pmx), revision));
        }
        let Some((rig, _)) = &self.preview_rig else { return };
        let pose = rig.pose_with(pmx, None, 0.0, &weights);
        let posed = pmx_anim::deform(pmx, &pose);
        show_pose(&self.renderer, &self.gpu, &mut model.gpu, pmx, &pose, &posed);
        self.preview = Some(Preview { key, posed, pose });
        self.preview_serial += 1;
    }

    /// Кисть весов: пока левая кнопка зажата, вершины под кистью получают мазок
    /// за мазком. Весь проход от нажатия до отпускания — один шаг отмены.
    pub(super) fn brush_in_view(&mut self, ui: &egui::Ui, response: &egui::Response, rect: egui::Rect) {
        let primary = egui::PointerButton::Primary;
        let (pointer, pressed) = ui.input(|i| (i.pointer.latest_pos(), i.pointer.press_origin()));
        if self.dialogs.paint && self.legacy() && self.pipette(ui, response, rect) {
            return;
        }
        if self.vertex_tools.brush_mode == BrushMode::Line {
            return self.weight_line(response, rect, pointer, pressed);
        }
        if response.drag_started_by(primary) {
            self.vertex_tools.stroke += 1;
            self.vertex_tools.last_dab = None;
        }
        // Первый мазок ложится там, где кнопку нажали; щелчок без движения — тоже мазок.
        let at = if response.drag_started_by(primary) {
            pressed.or(pointer)
        } else if response.dragged_by(primary) {
            pointer
        } else if response.clicked_by(primary) {
            self.vertex_tools.stroke += 1;
            self.vertex_tools.last_dab = None;
            pointer
        } else {
            None
        };
        let Some(at) = at else { return };
        let radius = self.vertex_tools.brush_radius.max(1.0);
        // Следующий мазок — когда кисть отошла от прошлого на четверть радиуса:
        // так сила прохода не зависит от частоты кадров.
        if self.vertex_tools.last_dab.is_some_and(|last| last.distance(at) < radius * 0.25) {
            return;
        }
        self.vertex_tools.last_dab = Some(at);

        let (positions, normals) = self.shown_vertices();
        let view = PickView::new(&self.camera, rect.width(), rect.height());
        let tools = &self.vertex_tools;
        let (bone, mode, strength, target, facing_only) =
            (tools.bone, tools.brush_mode, tools.brush_strength, tools.weight, tools.facing_only);
        let key = 0x6272_7573_6800_0000 | tools.stroke;
        let Some(model) = &mut self.model else { return };
        let pmx = model.doc.pmx();
        let boneless = matches!(mode, BrushMode::Smooth | BrushMode::Four | BrushMode::Uv);
        if !boneless && usize::try_from(bone).ok().is_none_or(|b| b >= pmx.bones.len()) {
            self.notice = Some((t!("Кисть красит вес кости: выберите кость на вкладке вершин").to_owned(), Instant::now()));
            return;
        }
        let pickable = model.pickable();
        let suits = crate::vertices::suitable(model, tools);
        let allowed = |i: usize| pickable[i] && suits[i] && (!facing_only || view.faces_camera(positions[i], normals[i]));
        let centre = pmx_render::glam::Vec2::new(at.x - rect.min.x, at.y - rect.min.y);
        let reach = pmx_render::glam::Vec2::splat(radius);
        // Сила спадает от середины кисти к краю.
        let touched: Vec<(usize, f32)> = pick::in_rect(&view, &positions, centre - reach, centre + reach, allowed)
            .into_iter()
            .filter_map(|i| {
                let distance = (view.project(positions[i])? - centre).length();
                (distance < radius).then(|| (i, 1.0 - distance / radius))
            })
            .collect();
        if touched.is_empty() {
            return;
        }
        let label = if mode == BrushMode::Uv { "Кисть UV" } else { "Кисть весов" };
        model.doc.edit_held(label, Sections::VERTICES, key, |p| {
            use pmx_doc::weights::{Brush, paint, rebuild, set_weight, smooth};
            match mode {
                BrushMode::Add => drop(paint(p, bone, &touched, Brush::Add, strength)),
                BrushMode::Subtract => drop(paint(p, bone, &touched, Brush::Subtract, strength)),
                BrushMode::Blend => drop(paint(p, bone, &touched, Brush::Blend { target }, strength)),
                BrushMode::Smooth => {
                    let scaled: Vec<(usize, f32)> = touched.iter().map(|&(i, force)| (i, force * strength)).collect();
                    smooth(p, &scaled);
                }
                BrushMode::Fill | BrushMode::Line => {
                    for (i, _) in &touched {
                        p.vertices[*i].skinning = set_weight(&p.vertices[*i].skinning, bone, target);
                    }
                }
                BrushMode::Four => {
                    let count = p.bones.len();
                    let shares: Vec<(i32, f32)> =
                        tools.four.into_iter().filter(|(b, w)| *w > 0.0 && usize::try_from(*b).is_ok_and(|b| b < count)).collect();
                    for (i, _) in touched.iter().filter(|_| !shares.is_empty()) {
                        p.vertices[*i].skinning = rebuild(&p.vertices[*i].skinning, &shares);
                    }
                }
                BrushMode::Uv => {
                    if tools.uv_channel < usize::from(p.header.additional_uv_count) {
                        for (i, _) in &touched {
                            tools.blend_uv(&mut p.vertices[*i].additional_uv[tools.uv_channel]);
                        }
                    }
                }
            }
            if tools.qdef && mode != BrushMode::Uv {
                p.header.version = 2.1;
                ops::shape::set_qdef(p, &touched.iter().map(|t| t.0).collect::<Vec<_>>(), true);
            }
        });
        ui.ctx().request_repaint();
    }

    /// Щелчок с Shift берёт кость, с Ctrl — вес или UV вершины под указателем.
    fn pipette(&mut self, ui: &egui::Ui, response: &egui::Response, rect: egui::Rect) -> bool {
        let keys = ui.input(|i| i.modifiers);
        if !(keys.shift || keys.command) {
            return false;
        }
        let primary = egui::PointerButton::Primary;
        let Some(at) = response.interact_pointer_pos().filter(|_| response.clicked_by(primary)) else { return true };
        let view = PickView::new(&self.camera, rect.width(), rect.height());
        let at = pmx_render::glam::Vec2::new(at.x - rect.min.x, at.y - rect.min.y);
        let (positions, _) = self.shown_vertices();
        let Some(model) = &self.model else { return true };
        let p = model.doc.pmx();
        let tools = &mut self.vertex_tools;
        if keys.shift {
            let bones: Vec<[f32; 3]> = p.bones.iter().map(|b| b.position).collect();
            if let Some(bone) = pick::nearest(&view, &bones, at, 30.0, |_| true) {
                tools.bone = bone as i32;
            }
            return true;
        }
        let pickable = model.pickable();
        let Some(vertex) = pick::nearest(&view, &positions, at, 30.0, |i| pickable[i]).and_then(|i| p.vertices.get(i)) else { return true };
        match tools.brush_mode {
            BrushMode::Uv => tools.uv_value = vertex.additional_uv.get(tools.uv_channel).copied().unwrap_or(tools.uv_value),
            BrushMode::Four => {
                tools.four = [(-1, 0.0); 4];
                tools.four.iter_mut().zip(pmx_doc::weights::influences(&vertex.skinning)).for_each(|(place, own)| *place = own);
            }
            _ => tools.weight = pmx_doc::weights::weight_of(&vertex.skinning, tools.bone),
        }
        true
    }

    /// Линия, вдоль которой вес меняется от начального до конечного.
    fn weight_line(&mut self, response: &egui::Response, rect: egui::Rect, pointer: Option<egui::Pos2>, pressed: Option<egui::Pos2>) {
        let primary = egui::PointerButton::Primary;
        if response.drag_started_by(primary) {
            self.vertex_tools.drag_start = pressed;
        }
        if !response.drag_stopped_by(primary) {
            return;
        }
        let (Some(from), Some(to)) = (self.vertex_tools.drag_start.take(), pointer) else { return };
        let local = |at: egui::Pos2| pmx_render::glam::Vec2::new(at.x - rect.min.x, at.y - rect.min.y);
        let (from, to) = (local(from), local(to));
        let along = to - from;
        let (positions, normals) = self.shown_vertices();
        let view = PickView::new(&self.camera, rect.width(), rect.height());
        let tools = &self.vertex_tools;
        let (bone, [first, last], facing_only) = (tools.bone, tools.range, tools.facing_only);
        let Some(model) = &mut self.model else { return };
        if along.length() < 2.0 || usize::try_from(bone).ok().is_none_or(|b| b >= model.doc.pmx().bones.len()) {
            return;
        }
        let pickable = model.pickable();
        let suits = crate::vertices::suitable(model, tools);
        let some = model.vertex_selection.contains(&true);
        let touched: Vec<(usize, f32)> = (0..positions.len())
            .filter(|i| pickable[*i] && suits[*i] && (!facing_only || view.faces_camera(positions[*i], normals[*i])))
            .filter_map(|i| {
                let at = view.project(positions[i])? - from;
                let part = at.dot(along) / along.length_squared();
                let aside = (at - along * part).length();
                // С выбором меняются все выбранные: за концами линии — крайним весом.
                let near = if some { model.vertex_selection[i] } else { (0.0..=1.0).contains(&part) && aside <= tools.brush_radius };
                near.then(|| (i, first + (last - first) * part.clamp(0.0, 1.0)))
            })
            .collect();
        if !touched.is_empty() {
            model.doc.edit("Переход веса", Sections::VERTICES, |p| {
                for (i, weight) in &touched {
                    p.vertices[*i].skinning = pmx_doc::weights::set_weight(&p.vertices[*i].skinning, bone, *weight);
                }
            });
        }
    }

    /// Где точка развёртки находится в окне. `None`, пока окно развёртки не открыто.
    pub fn uv_point(&self, uv: [f32; 2]) -> Option<egui::Pos2> {
        self.uv.point(uv)
    }

    /// Включить кисть весов с такими настройками — то же, что галочка и поля на вкладке вершин.
    pub fn set_weight_brush(&mut self, bone: i32, mode: BrushMode, radius: f32, strength: f32) {
        let tools = &mut self.vertex_tools;
        (tools.brush, tools.bone, tools.brush_mode, tools.brush_radius, tools.brush_strength) = (true, bone, mode, radius, strength);
    }

    /// Выбор кости, тела или соединения щелчком в 3D-виде. Повторный щелчок по
    /// тому же месту перебирает объекты, стоящие друг за другом. С `add` (зажат
    /// Ctrl) объект добавляется к выбранным или убирается из них.
    pub(super) fn pick_object(&mut self, kind: Tab, view: &PickView, point: pmx_render::glam::Vec2, add: bool) -> bool {
        let reach = self.settings.mouse.reach + 1.0;
        let Some(model) = &mut self.model else { return false };
        let pmx = model.doc.pmx();
        let (list, found): (List, Vec<usize>) = match kind {
            Tab::Bones => (List::Bones, bones::bones_under(view, &self.bones, point, reach, self.settings.show().bone_size)),
            Tab::Bodies => {
                let (origin, direction) = view.ray(point);
                // Пока показана поза, тела ищут там, где они нарисованы.
                let mut hits: Vec<(usize, f32)> = shown_physics(pmx, self.playback.as_ref())
                    .0
                    .iter()
                    .enumerate()
                    .filter_map(|(i, body)| Some((i, shapes::body_hit(body, origin, direction)?)))
                    .collect();
                hits.sort_by(|a, b| a.1.total_cmp(&b.1));
                (List::Bodies, hits.into_iter().map(|(i, _)| i).collect())
            }
            Tab::Joints => {
                let positions: Vec<[f32; 3]> = shown_physics(pmx, self.playback.as_ref()).1.iter().map(|j| j.position).collect();
                (List::Joints, pick::near_points(view, &positions, point, reach))
            }
            _ => return false,
        };
        let picked = model.selection.of(list);
        // Щелчок по пустому месту снимает выбор, как и у вершин. С Ctrl выбор набирают: промах его не сбивает.
        if found.is_empty() {
            if !add {
                picked.set(None);
            }
            return false;
        }
        if add {
            picked.toggle(found[0]);
        } else {
            let next = match picked.primary().and_then(|current| found.iter().position(|&i| i == current)) {
                Some(at) => found[(at + 1) % found.len()],
                None => found[0],
            };
            picked.set(Some(next));
        }
        // Выбранное должно быть видно в списке, даже если его скрывал поиск.
        self.filter.clear();
        self.reveal = true;
        true
    }

    /// Выбор костей, тел и соединений рамкой: левая кнопка с зажатым Ctrl.
    /// С Shift найденное добавляется к уже выбранному. Возвращает `true`,
    /// пока левая кнопка занята рамкой.
    pub(super) fn box_objects(&mut self, ui: &egui::Ui, response: &egui::Response, rect: egui::Rect, view: &PickView) -> bool {
        let primary = egui::PointerButton::Primary;
        let kind = self.view_tab();
        if !matches!(kind, Tab::Bones | Tab::Bodies | Tab::Joints) {
            return false;
        }
        let (ctrl, shift, pointer, origin) =
            ui.input(|i| (i.modifiers.command, i.modifiers.shift, i.pointer.latest_pos(), i.pointer.press_origin()));
        if response.drag_started_by(primary) && ctrl {
            self.object_box = origin.or(pointer);
        }
        let Some(start) = self.object_box else { return false };
        let frame = pointer.map(|now| egui::Rect::from_two_pos(start, now));
        if response.dragged_by(primary) {
            self.selection_rect = frame;
            return true;
        }
        self.object_box = None;
        self.selection_rect = None;
        // Рамка в пару пикселей — это щелчок дрогнувшей рукой: им занимается выбор щелчком.
        let Some(frame) = frame.filter(|f| response.drag_stopped_by(primary) && f.width().max(f.height()) >= 3.0) else { return false };
        let local = |p: egui::Pos2| pmx_render::glam::Vec2::new(p.x - rect.min.x, p.y - rect.min.y);
        let (min, max) = (local(frame.min), local(frame.max));
        let mode = if shift { SelectMode::Add } else { SelectMode::Replace };
        self.objects_in(kind, view, |p| p.cmpge(min).all() && p.cmple(max).all(), mode);
        true
    }

    /// Где кости стоят сейчас: в позе, если она показана, иначе как в модели.
    pub(super) fn update_bones(&mut self) {
        let Some(model) = &self.model else {
            self.bones.clear();
            return;
        };
        let pmx = model.doc.pmx();
        let pose = match (&self.playback, &self.preview) {
            (Some(playback), _) => playback.pose.as_ref(),
            (None, preview) => preview.as_ref().map(|p| &p.pose),
        };
        // В ручной позе сдвинутые кости зелёные, как в PMX Editor.
        let hand = self.playback.as_ref().filter(|p| p.manual).map(|p| &p.hand);
        let moved: Vec<usize> = hand.map_or_else(Vec::new, |hand| (0..pmx.bones.len()).filter(|i| hand.moves(*i)).collect());
        // Выбор относится к вкладке костей: на других красная кость сбивала бы с толку.
        // В прежнем виде выбранная кость красная всегда.
        let selected = if self.legacy() || self.view_kinds().contains(&Tab::Bones) { model.selection.bone.all() } else { Vec::new() };
        let view = BoneView {
            pose: pose.map(|p| p.global.as_slice()),
            selected: &selected,
            moved: &moved,
            hidden: self.settings.show().hidden_bones,
            strict: self.legacy(),
        };
        self.bones = bones::bone_handles(pmx, &view);
        if let Some(model) = &mut self.model {
            self.renderer.set_bones(&self.gpu.device, &mut model.gpu, &self.bones);
            model.gpu.follow(model.doc.pmx(), pose.map(|p| p.global.as_slice()));
        }
    }

    /// Имя кости под указателем и кольцо вокруг её значка.
    fn paint_bone_hint(&self, painter: &egui::Painter, rect: egui::Rect, view: &PickView, at: egui::Pos2) {
        let size = self.settings.show().bone_size;
        let point = pmx_render::glam::Vec2::new(at.x - rect.min.x, at.y - rect.min.y);
        let found = bones::bones_under(view, &self.bones, point, self.settings.mouse.reach + 1.0, size);
        let Some(handle) = found.first().and_then(|bone| self.bones.iter().find(|h| h.bone == *bone)) else { return };
        let Some(bone) = self.document().and_then(|d| d.pmx().bones.get(handle.bone)) else { return };
        if let Some(head) = view.project(handle.head.into()) {
            let ring = egui::Stroke::new(1.5, Color32::from_rgb(255, 235, 160));
            painter.circle_stroke(rect.min + egui::vec2(head.x, head.y), size * 0.5 + 3.0, ring);
        }
        let (name, second) = modern::shown_name(self.settings.names, &bone.name, &bone.name_en);
        let mut text = format!("{name}  {second}").trim_end().to_owned();
        if found.len() > 1 {
            // Повторный щелчок перебирает кости, стоящие в одном месте.
            text += &format!("  +{}", found.len() - 1);
        }
        let font = egui::TextStyle::Body.resolve(&painter.ctx().global_style());
        let galley = painter.layout_no_wrap(text, font, Color32::WHITE);
        let mut corner = at + egui::vec2(16.0, 12.0);
        corner.x = corner.x.min(rect.max.x - galley.size().x - 8.0);
        corner.y = corner.y.min(rect.max.y - galley.size().y - 6.0);
        let back = egui::Rect::from_min_size(corner, galley.size()).expand2(egui::vec2(6.0, 3.0));
        painter.rect_filled(back, 4.0, Color32::from_black_alpha(190));
        painter.galley(corner, galley, Color32::WHITE);
    }

    /// Перестроить точки вершин в 3D-виде, если изменилось то, от чего они зависят.
    pub(super) fn update_points(&mut self) {
        if !self.picks_vertices() && !self.legacy() {
            return;
        }
        let legacy = self.legacy();
        let morph = self.morph_editing();
        let Some(model) = &self.model else { return };
        let key = PointsKey {
            revision: model.doc.revision(),
            selection: model.selection_version,
            pose: self.playback.as_ref().and_then(|p| p.shown),
            preview: self.preview_serial,
            morph,
            mask: model.mask_version,
            display: *self.settings.show(),
            weight_bone: if self.kind_on(Tab::Vertices) { self.vertex_tools.bone } else { -1 },
            hidden: model.hidden.clone(),
            heat: self.heat_shown(),
            bones: if legacy { model.selection.bone.all() } else { Vec::new() },
            eye: (legacy && self.vertex_tools.facing_only).then(|| self.camera.eye()),
        };
        if self.points_key.as_ref() == Some(&key) {
            return;
        }
        let (positions, normals) = self.shown_vertices();
        let pmx = model.doc.pmx();
        let pickable = self.old_visible_vertices();
        let facing = |i: usize| key.eye.is_none_or(|eye| (eye - Vec3::from(positions[i])).dot(normals[i].into()) > 0.0);
        let show = *self.settings.show();
        let (dot_size, mark_size) = (show.dot_size, show.mark_size);
        let ([r, g, b], [mr, mg, mb]) = (show.dot_color, show.mark_color);
        let (plain, chosen) = ([r, g, b, if legacy { 1.0 } else { 0.5 }], [mr, mg, mb, 1.0]);
        let weight_bone = usize::try_from(key.weight_bone).ok().filter(|b| *b < pmx.bones.len());
        // При правке морфа цветом выделены вершины, которые он уже сдвигает.
        let mut in_morph = vec![false; positions.len()];
        if let Some(morph) = morph {
            for vertex in pmx_doc::morphs::vertices(pmx, morph) {
                if let Some(flag) = in_morph.get_mut(vertex) {
                    *flag = true;
                }
            }
        }
        let mut heat = Vec::new();
        if legacy && self.heat_shown() && !self.vertex_tools.brush {
            heat = self.old_heat(&positions);
        } else if let Some(bone) = weight_bone.filter(|_| self.heat_shown()) {
            let hidden = |m: Option<usize>| m.is_some_and(|m| model.hidden.get(m).copied().unwrap_or(false));
            let masked = model.masked_faces();
            let shown = |n: usize| !masked.get(n).copied().unwrap_or(false);
            for (_, t) in mesh::triangles(pmx).iter().enumerate().filter(|(n, t)| !hidden(t.material) && shown(*n)) {
                let corners = [0, 1, 2].map(|k| pmx.faces[t.start + k] as usize);
                if corners.iter().all(|v| *v < positions.len()) {
                    heat.extend(corners.map(|v| {
                        let weight = pmx_doc::weights::weight_of(&pmx.vertices[v].skinning, bone as i32);
                        let [r, g, b] = if weight > 0.0 { heat_color(weight) } else { [0.08, 0.08, 0.12] };
                        LineVertex { position: positions[v], color: [r, g, b, 0.8] }
                    }));
                }
            }
        }
        let mut dots = Vec::with_capacity(positions.len());
        let mut marks = Vec::new();
        for (i, position) in positions.iter().enumerate() {
            if !pickable[i] || !facing(i) {
                continue;
            }
            let lit = if legacy && show.old.weight_colors && morph.is_none() {
                let weight: f32 = key.bones.iter().map(|b| pmx_doc::weights::weight_of(&pmx.vertices[i].skinning, *b as i32)).sum();
                let [r, g, b] = if weight > 0.0 { heat_color(weight.min(1.0)) } else { show.old.none_color };
                Some([r, g, b, 1.0])
            } else if morph.is_some() {
                in_morph[i].then_some([0.35, 1.0, 0.5, 1.0])
            } else {
                // Вес выбранной кости показан цветом: от синего через зелёный к красному.
                let weight = weight_bone.map_or(0.0, |bone| pmx_doc::weights::weight_of(&pmx.vertices[i].skinning, bone as i32));
                let [r, g, b] = heat_color(weight);
                (weight > 0.0).then_some([r, g, b, 1.0])
            };
            let lit_size = if legacy { dot_size } else { dot_size + 1.5 };
            let (color, size) = lit.map_or((plain, dot_size), |color| (color, lit_size));
            dots.push(PointInstance { position: *position, size, color });
            if show.marks && model.vertex_selection[i] {
                marks.push(PointInstance { position: *position, size: mark_size, color: chosen });
                // У выбранной вершины её цвет виден в середине метки, а не закрыт ею.
                if lit.is_some() && !legacy {
                    marks.push(PointInstance { position: *position, size: mark_size * 0.45, color });
                }
            }
        }
        let Some(model) = &mut self.model else { return };
        self.renderer.set_points(&self.gpu.device, &mut model.gpu, &dots, &marks);
        self.renderer.set_heat(&self.gpu.device, &mut model.gpu, &heat);
        self.points_key = Some(key);
    }

    /// Довести всё производное от документа до его текущего состояния:
    /// буферы видеокарты, результаты проверки, выбор в списках.
    pub(super) fn sync_model(&mut self, ctx: &egui::Context) {
        let options = self.prepare_options();
        let old = self.legacy().then(|| *self.settings.show());
        // У тел, соединений и граней прежнего вида выделение своё.
        let mut kinds = self.view_kinds();
        kinds.retain(|kind| old.is_none() || *kind == Tab::SoftBodies);
        use crate::settings::OldMode as M;
        let colored = old.is_some_and(|show| show.old.mode == M::Wire);
        let wire = old.map_or(self.settings.show().wire, |show| show.old.mode.has_wire());
        let Some(model) = &mut self.model else { return };
        let (device, queue) = (&self.gpu.device, &self.gpu.queue);
        let base_dir = model.base_dir();

        let changes = model.doc.take_changes();
        let geometry = changes.intersects(Sections::VERTICES | Sections::FACES);
        if geometry {
            self.renderer.sync_geometry(device, &mut model.gpu, model.doc.pmx());
        }
        if changes.intersects(Sections::TEXTURES) {
            self.renderer.forget_textures(&mut model.gpu);
            self.effects.forget_textures();
            model.texture_notes.clear();
        }
        // Диапазоны граней материалов зависят от геометрии, поэтому после её смены они пересчитываются.
        if geometry || changes.intersects(Sections::MATERIALS | Sections::TEXTURES) {
            let problems = self.renderer.sync_materials(device, queue, &mut model.gpu, model.doc.pmx(), &base_dir, &options);
            model.texture_notes.extend(problems);
        }
        // Пока показана поза, тела рисует она: при правке модели поза пересчитывается сама.
        if changes.intersects(Sections::BODIES | Sections::JOINTS) && self.playback.is_none() {
            self.renderer.sync_physics(device, &mut model.gpu, model.doc.pmx());
        }

        model.reconcile();
        // После смены сетки маска и рёбра в видеопамяти сброшены: их надо задать заново.
        if changes.intersects(Sections::FACES) {
            model.faces_serial += 1;
        }
        if geometry || changes.intersects(Sections::MATERIALS) || model.mask_shown != model.mask_version {
            let hidden = model.hidden_faces(old.is_some());
            self.renderer.set_mask(device, &mut model.gpu, model.doc.pmx(), &hidden);
            model.mask_shown = model.mask_version;
        }
        if wire {
            let key = (model.faces_serial, model.mask_version, colored, model.hidden.clone());
            let stale = model.wire.as_ref().is_none_or(|(have, _)| *have != key);
            if stale {
                model.wire = Some((key, if colored { Vec::new() } else { model.shown_edges(old.is_some()) }));
            }
            if (stale || geometry || !model.wire_shown)
                && let Some((_, edges)) = &model.wire
            {
                if colored {
                    let edges = model.material_edges();
                    self.renderer.set_material_wire(device, &mut model.gpu, &edges);
                } else {
                    self.renderer.set_wire(device, &mut model.gpu, edges);
                }
            }
        }
        model.wire_shown = wire;
        let pmx = model.doc.pmx();

        // Выделение выбранного объекта в 3D-виде перестраивается, когда
        // сменился выбор или сам объект.
        let selected = |tab: &Tab| match tab {
            // Выбранную кость показывает её собственный значок.
            Tab::Bodies => model.selection.body.all(),
            Tab::Joints => model.selection.joint.all(),
            Tab::SoftBodies => model.selection.soft_body.all(),
            // У граней выделение зависит от выбора вершин, а не от строки списка.
            Tab::Faces => vec![model.selection_version as usize],
            _ => Vec::new(),
        };
        let selected: Vec<(Tab, Vec<usize>)> = kinds.iter().map(|tab| (*tab, selected(tab))).filter(|(_, own)| !own.is_empty()).collect();
        // Выделение зависит и от позы: в ней тела стоят не там, где в модели.
        let state = (model.doc.revision() << 32) | (self.pose_serial & 0xFFFF_FFFF);
        let highlighted = (!selected.is_empty()).then_some((selected, state));
        let (shown_bodies, shown_joints) = shown_physics(pmx, self.playback.as_ref());
        if highlighted != model.highlighted {
            let mut lines = Vec::new();
            for (tab, indices) in highlighted.iter().flat_map(|(own, _)| own) {
                match tab {
                    Tab::Bodies => indices.iter().for_each(|&i| shapes::body_lines(&shown_bodies[i], shapes::HIGHLIGHT, &mut lines)),
                    Tab::Joints => indices.iter().for_each(|&i| shapes::joint_lines(&shown_joints[i], shapes::HIGHLIGHT, &mut lines)),
                    Tab::SoftBodies => {
                        // Сетка мягкого тела, а красным — закреплённые вершины.
                        let place = |v: u32| pmx.vertices.get(v as usize).map(|v| v.position);
                        for body in indices.iter().map(|&i| &pmx.soft_bodies[i]) {
                            let material = usize::try_from(body.material).unwrap_or(usize::MAX);
                            for edge in ops::uv::material_edges(pmx, material) {
                                lines.extend(
                                    edge.iter().filter_map(|v| Some(LineVertex { position: place(*v)?, color: [0.4, 0.8, 1.0, 0.6] })),
                                );
                            }
                            for at in body.pins.iter().filter_map(|v| place(*v)) {
                                for axis in 0..3 {
                                    for step in [-0.08, 0.08] {
                                        let mut position = at;
                                        position[axis] += step;
                                        lines.push(LineVertex { position, color: [1.0, 0.3, 0.2, 1.0] });
                                    }
                                }
                            }
                        }
                    }
                    Tab::Faces => {
                        // Контуры выбранных граней. На огромном выборе рисуется только его начало.
                        const LIMIT: usize = 50_000;
                        const COLOR: [f32; 4] = [1.0, 0.6, 0.1, 1.0];
                        let all = mesh::triangles(pmx);
                        for number in model.chosen_faces().into_iter().take(LIMIT) {
                            let start = all[number].start;
                            let corner = |k: usize| pmx.vertices[pmx.faces[start + k] as usize].position;
                            for (from, to) in [(0, 1), (1, 2), (2, 0)] {
                                lines.push(LineVertex { position: corner(from), color: COLOR });
                                lines.push(LineVertex { position: corner(to), color: COLOR });
                            }
                        }
                    }
                    _ => {}
                }
            }
            self.renderer.set_highlight(device, &mut model.gpu, &lines);
            model.highlighted = highlighted;
        }

        self.apply_smoothing();
        self.update_old_graphics();
        let Some(model) = &mut self.model else { return };
        let pmx = model.doc.pmx();

        // Проверка пересчитывается, когда правка закончена, а не на каждом
        // шаге перетаскивания ползунка.
        let dragging = ctx.input(|i| i.pointer.any_down());
        if model.checked_revision != model.doc.revision() && !dragging {
            model.issues = pmx::check(pmx);
            model.checked_revision = model.doc.revision();
        }
        if ctx.input(|i| i.pointer.any_released()) {
            model.doc.seal();
        }
    }

    /// 3D-вид: один или четыре сразу. Мышь работает в том виде, где её нажали.
    pub(super) fn viewport_ui(&mut self, ui: &mut egui::Ui) {
        let whole = ui.available_rect_before_wrap();
        self.view_area = whole;
        self.place_guests(ui.ctx());
        if !self.quad {
            self.hot_pane = 0;
            self.pane_ui(ui, whole, 0, true);
        } else {
            ui.painter().rect_filled(whole, 0.0, ui.visuals().widgets.noninteractive.bg_stroke.color);
            let legacy = self.legacy();
            let middle = if legacy { whole.min + whole.size() * self.old.cross } else { whole.center() };
            let gap = 1.0;
            let mut panes = [
                egui::Rect::from_min_max(egui::pos2(middle.x + gap, middle.y + gap), whole.max),
                egui::Rect::from_min_max(whole.min, middle - egui::vec2(gap, gap)),
                egui::Rect::from_min_max(egui::pos2(middle.x + gap, whole.min.y), egui::pos2(whole.max.x, middle.y - gap)),
                egui::Rect::from_min_max(egui::pos2(whole.min.x, middle.y + gap), egui::pos2(middle.x - gap, whole.max.y)),
            ];
            if legacy {
                // Главный вид слева сверху, правее — сверху, под ним — сбоку и спереди.
                panes = [panes[1], panes[0], panes[3], panes[2]];
                self.old_cross(ui, whole);
            }
            let (pointer, held) = ui.input(|i| (i.pointer.latest_pos(), i.pointer.any_down() || i.pointer.any_released()));
            if !held && let Some(pane) = pointer.and_then(|at| panes.iter().position(|p| p.contains(at))) {
                self.hot_pane = pane;
            }
            for (pane, rect) in panes.into_iter().enumerate() {
                if pane > 0 {
                    std::mem::swap(&mut self.camera, &mut self.side_cameras[pane - 1]);
                }
                self.pane_ui(ui, rect, pane, pane == self.hot_pane && !self.is_crossing());
                if pane > 0 {
                    std::mem::swap(&mut self.camera, &mut self.side_cameras[pane - 1]);
                    if legacy {
                        continue;
                    }
                    let title = ["", t!("Спереди"), t!("Сбоку"), t!("Сверху")][pane];
                    let color = ui.visuals().weak_text_color();
                    ui.painter().text(
                        rect.right_bottom() - egui::vec2(8.0, if pane == 3 { 56.0 } else { 6.0 }),
                        egui::Align2::RIGHT_BOTTOM,
                        title,
                        egui::FontId::proportional(13.0),
                        color,
                    );
                }
            }
        }
        self.sync_sides();
        self.frame_model = false;
        self.frame_sides = false;
        if self.model.is_none() && self.loading.is_none() {
            self.start_page(ui, whole);
        }
        if self.model.is_some() && !self.legacy() {
            self.overlays(ui, whole);
        }
        if self.model.is_some() {
            self.frames_with_model += 1;
        }
    }

    /// Нож: линия, проведённая левой кнопкой, режет грани под собой.
    /// Конец линии ножа: в прежнем виде Shift держит её под углом, кратным 45°.
    fn knife_end(&self, ui: &egui::Ui, from: egui::Pos2, to: egui::Pos2) -> egui::Pos2 {
        if !(self.legacy() && ui.input(|i| i.modifiers.shift)) {
            return to;
        }
        let path = to - from;
        let step = std::f32::consts::FRAC_PI_4;
        let turn = (path.angle() / step).round();
        from + match turn as i32 % 4 {
            0 => egui::vec2(path.x, 0.0),
            2 | -2 => egui::vec2(0.0, path.y),
            _ => egui::Vec2::angled(turn * step) * path.length(),
        }
    }

    /// Нож прежнего вида: режутся рёбра, которые линия пересекла на экране.
    fn old_cut(&mut self, view: &PickView, [from, to]: [pmx_render::glam::Vec2; 2], eye: Vec3, normal: Vec3) {
        use pmx_doc::ops::shape::cut_edges;
        let (faces_on, facing) = (self.view.kinds[1], self.knife.facing);
        let Some(model) = &mut self.model else { return };
        let pmx = model.doc.pmx();
        let all = mesh::triangles(pmx);
        let chosen = if faces_on { model.chosen_faces() } else { Vec::new() };
        let corners = |n: usize| -> [u32; 3] { std::array::from_fn(|k| pmx.faces[all[n].start + k]) };
        let seen = |v: u32| pmx.vertices.get(v as usize).and_then(|v| view.project(v.position));
        let mut faces: Vec<usize> = if chosen.is_empty() { (0..all.len()).collect() } else { chosen.clone() };
        faces.retain(|n| {
            let vertices = corners(*n);
            let shown = vertices.iter().all(|v| !model.masked.get(*v as usize).copied().unwrap_or(false));
            let [Some(a), Some(b), Some(c)] = vertices.map(seen) else { return false };
            shown && !(facing && (b - a).perp_dot(c - a) <= 0.0)
        });
        let own: std::collections::HashSet<u32> = chosen.iter().flat_map(|n| corners(*n)).collect();
        let crossed = |a: [f32; 3], b: [f32; 3]| {
            let (p, q) = (view.project(a)?, view.project(b)?);
            let (edge, line) = (q - p, to - from);
            let cross = edge.perp_dot(line);
            if cross == 0.0 {
                return None;
            }
            let (on_edge, on_line) = ((from - p).perp_dot(line) / cross, (from - p).perp_dot(edge) / cross);
            if !((0.0..=1.0).contains(&on_edge) && (0.0..=1.0).contains(&on_line)) {
                return None;
            }
            // Место — в пространстве, а не на экране: вблизи они расходятся.
            let (a, b) = (normal.dot(Vec3::from(a) - eye), normal.dot(Vec3::from(b) - eye));
            Some(a / (a - b)).filter(|t| t.is_finite()).map(|t| t.clamp(0.0, 1.0))
        };
        // Пока ничего не задето, шага в истории нет.
        let position = |v: u32| pmx.vertices[v as usize].position;
        let touched = faces.iter().any(|n| {
            let [a, b, c] = corners(*n);
            [(a, b), (b, c), (c, a)].into_iter().any(|(a, b)| crossed(position(a), position(b)).is_some())
        });
        if !touched {
            return;
        }
        let sections = Sections::VERTICES | Sections::FACES | Sections::MATERIALS | Sections::MORPHS;
        let made = model.doc.edit("Разрезать сетку", sections, |p| cut_edges(p, &faces, crossed));
        model.reconcile();
        if !chosen.is_empty() {
            let first = made.first().copied().unwrap_or(usize::MAX) as u32;
            let pmx = model.doc.pmx();
            let all = mesh::triangles(pmx);
            let inside = |v: u32| v >= first || own.contains(&v);
            let found = (0..all.len()).filter(|n| (0..3).all(|k| inside(pmx.faces[all[*n].start + k]))).collect();
            model.choose_faces(found);
        }
    }

    fn knife_in_view(&mut self, ui: &egui::Ui, response: &egui::Response, rect: egui::Rect, view: &PickView) {
        let primary = egui::PointerButton::Primary;
        let (pointer, pressed) = ui.input(|i| (i.pointer.latest_pos(), i.pointer.press_origin()));
        if response.drag_started_by(primary) {
            self.knife.from = pressed.or(pointer);
        }
        if self.legacy() && ui.input(|i| i.pointer.button_pressed(egui::PointerButton::Secondary)) {
            self.knife.from = None;
        }
        let (Some(from), Some(to)) = (self.knife.from, pointer) else { return };
        let to = self.knife_end(ui, from, to);
        if !response.drag_stopped_by(primary) {
            return;
        }
        self.knife.from = None;
        let local = |p: egui::Pos2| pmx_render::glam::Vec2::new(p.x - rect.min.x, p.y - rect.min.y);
        let (a, b) = (local(from), local(to));
        if a.distance(b) < 3.0 {
            return;
        }
        let (eye, first) = view.ray(a);
        let normal = first.cross(view.ray(b).1);
        if self.legacy() {
            self.old_cut(view, [a, b], eye, normal);
            ui.ctx().request_repaint();
            return;
        }
        // Режутся только грани, которых линия касается на экране, а не всё, что лежит в плоскости разреза.
        let along = (b - a) / a.distance(b);
        let (length, view) = (a.distance(b), *view);
        self.cut_where(eye, normal, move |corners| {
            let shares: Vec<f32> = corners.iter().filter_map(|p| Some((view.project(*p)? - a).dot(along))).collect();
            shares.len() == 3 && shares.iter().any(|s| *s > 0.0) && shares.iter().any(|s| *s < length)
        });
        ui.ctx().request_repaint();
    }

    /// Как рисовать вид `pane`; `scale` — точек экрана в единице размера.
    fn view_settings<'a>(
        &'a self,
        pane: usize,
        scale: f32,
        dark: bool,
        guests: &'a [pmx_render::GuestView<'a>],
        picture: Option<&'a pmx_render::Picture>,
    ) -> FrameSettings<'a> {
        let legacy = self.legacy();
        let hidden: &[bool] = self.model.as_ref().map_or(&[], |m| &m.hidden);
        let kinds = self.view_kinds();
        let show = *self.settings.show();
        let [r, g, b] = show.wire_color;
        use crate::settings::OldMode as M;
        let mode = show.old.mode;
        FrameSettings {
            normal_color: if legacy { show.old.normal_color } else { FrameSettings::default().normal_color },
            classic: legacy.then(|| self.old_graphics(pane)),
            guests,
            show_grid: self.show_grid,
            // На вкладке костей, тел или соединений они видны и без галочки в меню.
            show_bones: self.show_bones || (!legacy && kinds.contains(&Tab::Bones)),
            bone_size: show.bone_size * scale,
            show_points: (legacy || self.picks_vertices()) && show.points,
            show_bodies: self.show_bodies || (!legacy && kinds.contains(&Tab::Bodies)),
            show_joints: self.show_joints || (!legacy && kinds.contains(&Tab::Joints)),
            show_edges: self.show_edges && (!legacy || matches!(mode, M::Solid | M::Flat | M::SolidWire | M::Wire)),
            hidden_materials: hidden,
            shading: self.shading,
            show_heat: self.heat_shown(),
            background: crate::theme::view_background(&self.settings, dark),
            edge_scale: show.edge_scale,
            show_wire: if legacy { mode.has_wire() && mode != M::Wire } else { show.wire },
            hide_surface: if legacy { matches!(mode, M::Wire | M::EdgeWire) } else { show.wire && show.wire_only },
            wire_color: [r, g, b, if legacy { 1.0 } else { 0.7 }],
            normal_length: if show.normals { show.normal_length } else { 0.0 },
            ground_shadow: show.ground_shadow && (!legacy || matches!(mode, M::Solid | M::Flat | M::SolidWire)),
            self_shadow: show.self_shadow,
            light_direction: show.light.into(),
            light_color: show.light_color,
            picture,
            transparent: false,
        }
    }

    /// Нарисовать главный вид в `target` и вернуть его точки. `transparent` — на месте фона прозрачность.
    pub(super) fn snap_view(&mut self, target: &mut RenderTarget, transparent: bool) -> Result<Vec<u8>, String> {
        let show = self.settings.show();
        if show.ground_shadow || show.self_shadow {
            let look = self.old_shadow();
            self.renderer.prepare_shadow(&self.gpu.device, target, &look);
        }
        let settings = FrameSettings { transparent, ..self.view_settings(0, 1.0, false, &[], None) };
        let (device, queue) = (&self.gpu.device, &self.gpu.queue);
        let model = self.model.as_ref().map(|m| &m.gpu);
        pmx_render::read_back(device, queue, target, |encoder| {
            self.renderer.render(queue, encoder, target, &self.camera, model, &settings);
        })
    }

    /// Один 3D-вид. `live` — мышь сейчас работает в нём; остальные только показывают.
    fn pane_ui(&mut self, ui: &mut egui::Ui, rect: egui::Rect, pane: usize, live: bool) {
        let sense = if live { egui::Sense::click_and_drag() } else { egui::Sense::hover() };
        let response = ui.interact(rect, ui.scope_id().with(("3D-вид", pane)), sense);
        let scale = ui.pixels_per_point();
        let playing = self.player.is_some();
        let (width, height) = ((rect.width() * scale).round().max(1.0) as u32, (rect.height() * scale).round().max(1.0) as u32);

        if pane == 0 {
            self.view_rect = rect;
            if !self.legacy() {
                self.camera.set_fov(self.settings.show().fov.to_radians());
            } else if !self.camera.is_flat() {
                self.camera.fov_y = self.settings.show().fov.to_radians();
            }
        }
        let legacy = self.legacy();
        self.camera.depth = legacy.then(|| self.settings.show().old.depth);
        let view = PickView::new(&self.camera, rect.width(), rect.height());
        let primary = egui::PointerButton::Primary;
        // Модель плагина, за которую взялись мышью, забирает мышь себе.
        let taken = live && self.guest_events(ui, &response, rect, &view);
        let response = if taken { ui.interact(rect, response.id.with("занят"), egui::Sense::hover()) } else { response };
        let live = live && !taken;
        // В проигрывателе мышь водит только камеру, а двойной щелчок показывает параметры.
        if playing && live && response.double_clicked_by(egui::PointerButton::Primary) {
            self.pl().windows.settings ^= true;
        }

        // Манипулятор забирает левую кнопку, когда её нажали на рукоятке.
        // В прежнем виде он остался только у морфов и позы: остальное двигает своя ручка.
        let with_gizmo = ((gizmo::has_gizmo(self.view_tab()) && (!legacy || (self.is_posing() && self.stage.is_none())))
            || self.morph_editing().is_some())
            && self.model.is_some()
            && self.view.gizmo;
        let posed = self.playback.is_some();
        // С кистью весов левая кнопка красит: манипулятор ей мешал бы.
        let cutting = self.knife.on && self.model.is_some();
        let building = (self.view.build.is_some() || (legacy && self.builder.on)) && self.model.is_some() && !cutting;
        let brushing = (self.view_tab() == Tab::Vertices && self.vertex_tools.brush) || cutting || building;
        // В режиме позы манипулятор стоит на показанной кости и меняет позу, а не модель.
        let pose_origin = self.pose_origin();
        let mut busy = !live;
        if !live {
            // Вид без мыши: манипулятор остаётся у того вида, где его взяли.
        } else if let Some(origin) = pose_origin {
            let (taken, dragged) = self.gizmo.interact_free(ui, &response, rect, &view, origin);
            busy = taken;
            if let Some((serial, transform)) = dragged {
                self.apply_pose_drag(serial, transform);
            }
        } else {
            let tab = self.view_tab();
            match &mut self.model {
                Some(model) if with_gizmo && !posed && !brushing => busy = self.gizmo.interact(ui, &response, rect, &view, tab, model),
                _ => self.gizmo.release(),
            }
            if with_gizmo && !posed && !brushing && self.gizmo.menu(&response, tab) {
                self.view.gizmo = false;
            }
        }

        busy |= playing;
        // Рамка с Ctrl выбирает кости, тела и соединения; без Ctrl левая кнопка вращает камеру.
        let free = legacy && live && !busy && !cutting && !building && !brushing && self.morph_editing().is_none();
        if live && legacy {
            if free {
                self.handle_menu(&response);
            }
            self.old_mouse(ui, &response, rect, pane, &view, free);
        }
        let selecting = legacy || self.left_selects() || cutting || building || (self.picks_vertices() && brushing);
        let boxing = !busy && !selecting && self.box_objects(ui, &response, rect, &view);

        // Управление камерой.
        let (shift, ctrl) = ui.input(|i| (i.modifiers.shift, i.modifiers.command));
        let mouse = self.settings.mouse;
        let delta = response.drag_delta() * scale;
        let (turn, slide) = if mouse.swap {
            (egui::PointerButton::Middle, egui::PointerButton::Secondary)
        } else {
            (egui::PointerButton::Secondary, egui::PointerButton::Middle)
        };
        let rotating = (!selecting && !busy && !boxing && response.dragged_by(primary)) || (!legacy && response.dragged_by(turn));
        if legacy {
            // Камерой прежнего вида занят old_mouse.
        } else if response.dragged_by(slide) || (rotating && shift) {
            self.camera.pan(delta.x * mouse.pan_speed, delta.y * mouse.pan_speed, height as f32);
        } else if rotating {
            self.camera.orbit(delta.x * mouse.rotate_speed, delta.y * mouse.rotate_speed);
        }
        if response.hovered() && !legacy {
            let (scroll, pinch) = ui.input(|i| (i.smooth_scroll_delta().y, i.zoom_delta()));
            if scroll != 0.0 {
                self.camera.zoom(scroll / 40.0 * mouse.zoom_speed * if mouse.invert_zoom { -1.0 } else { 1.0 });
            }
            if pinch != 1.0 {
                self.camera.distance /= pinch;
            }
        }
        if response.double_clicked_by(primary) && !selecting {
            self.frame_model = true;
        }
        // Как в PMX Editor: двойной щелчок правой кнопкой возвращает исходный вид — модель спереди
        // целиком, а с Ctrl переносит центр вращения на поверхность под указателем.
        if response.double_clicked_by(egui::PointerButton::Secondary) && !shift && !legacy {
            let under = response.interact_pointer_pos().filter(|_| ctrl).and_then(|at| self.surface_at(at - rect.min, &view));
            match under {
                Some(point) => self.camera.target = point,
                None => {
                    if !ctrl && pane == 0 {
                        self.camera.look_from(0.0, 0.0);
                    }
                    self.frame_model = true;
                }
            }
        }
        // Нажатие и отпускание на одном месте — щелчок, даже если кнопку держали
        // так долго, что это уже считается перетаскиванием.
        if response.drag_started_by(primary) {
            self.pressed_at = ui.input(|i| i.pointer.press_origin());
        }
        let released = ui.input(|i| i.pointer.interact_pos());
        let held_still =
            response.drag_stopped_by(primary) && matches!((self.pressed_at, released), (Some(from), Some(to)) if from.distance(to) < 3.0);
        if live && cutting && !busy {
            self.knife_in_view(ui, &response, rect, &view);
        } else if live && building && !busy {
            if response.clicked_by(primary) || held_still {
                self.build_in_view(ui, rect, &view);
            }
        } else if selecting && !busy && brushing {
            self.brush_in_view(ui, &response, rect);
        } else if selecting && !busy && !free {
            self.select_in_view(ui, &response, rect);
        } else if live && !boxing {
            self.selection_rect = None;
            self.vertex_tools.drag_start = None;
        }
        if !selecting
            && !busy
            && !boxing
            && (response.clicked_by(primary) || held_still)
            && let Some(at) = released
        {
            if self.view.tool != SelectTool::Off {
                self.pick_object(self.view_tab(), &view, pmx_render::glam::Vec2::new(at.x - rect.min.x, at.y - rect.min.y), ctrl);
            }
            ui.ctx().request_repaint();
        }
        if (self.frame_model || (pane > 0 && self.frame_sides))
            && let Some(model) = &self.model
        {
            let (min, max) = model.gpu.bounds;
            self.camera.frame(min, max, width as f32 / height as f32);
        }

        // Цель отрисовки пересоздаётся при изменении размера вида.
        let device = &self.gpu.device;
        let fits = self.viewports[pane].as_ref().is_some_and(|v| v.asked == (width, height));
        if !fits {
            let target = match RenderTarget::fitting(device, width, height, self.quality) {
                Ok(target) => target,
                Err(e) => {
                    sabi_ui::crash::trouble(format!("3D-вид {width}×{height}: {e}"));
                    return;
                }
            };
            let mut egui_renderer = self.gpu.renderer.write();
            let texture = match self.viewports[pane].take() {
                Some(old) => {
                    egui_renderer.update_egui_texture_from_wgpu_texture(device, &target.color_view, wgpu::FilterMode::Linear, old.texture);
                    old.texture
                }
                None => egui_renderer.register_native_texture(device, &target.color_view, wgpu::FilterMode::Linear),
            };
            self.viewports[pane] = Some(Viewport { asked: (width, height), target, texture });
        }
        if live && legacy {
            self.refresh_old_handle();
        }
        let picture = if pane == 0 { self.effect_picture(ui, rect, (width, height)) } else { None };
        let shadows = self.settings.show();
        if legacy && (shadows.ground_shadow || shadows.self_shadow) {
            let look = self.old_shadow();
            if let Some(viewport) = &mut self.viewports[pane] {
                self.renderer.prepare_shadow(&self.gpu.device, &mut viewport.target, &look);
            }
        }
        let Some(viewport) = &self.viewports[pane] else { return };

        let kinds = self.view_kinds();
        let guests = self.guests.views(&self.camera.view());
        let settings = self.view_settings(pane, ui.pixels_per_point(), ui.visuals().dark_mode, &guests, picture.as_ref());
        let mut encoder = self.gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("3D-вид") });
        self.renderer.render(&self.gpu.queue, &mut encoder, &viewport.target, &self.camera, self.model.as_ref().map(|m| &m.gpu), &settings);
        self.gpu.queue.submit([encoder.finish()]);

        let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
        ui.painter().image(viewport.texture, rect, uv, Color32::WHITE);
        if let Some(frame) = self.selection_rect.filter(|_| live) {
            let painter = ui.painter().with_clip_rect(rect);
            painter.rect_filled(frame, 0.0, Color32::from_rgba_unmultiplied(255, 160, 40, 30));
            painter.rect_stroke(frame, 0.0, egui::Stroke::new(1.0, Color32::from_rgb(255, 160, 40)), egui::StrokeKind::Inside);
        }

        // Линия ножа.
        if live && let (Some(from), Some(to)) = (self.knife.from, ui.input(|i| i.pointer.latest_pos())) {
            let to = self.knife_end(ui, from, to);
            ui.painter().with_clip_rect(rect).line_segment([from, to], egui::Stroke::new(1.5, Color32::from_rgb(255, 90, 70)));
        }
        if legacy && !playing {
            let painter = ui.painter().with_clip_rect(rect);
            self.old_paint_view(&painter, rect, &view, live && free);
            self.camera_strip(ui, rect, pane);
        }
        if live && !cutting && (building || !brushing) && !free {
            self.paint_tool(&ui.painter().with_clip_rect(rect), rect, &view, ui.input(|i| i.pointer.latest_pos()));
        }
        // Круг кисти весов под указателем.
        if live
            && brushing
            && !building
            && !cutting
            && let Some(at) = ui.input(|i| i.pointer.latest_pos()).filter(|at| rect.contains(*at))
        {
            let stroke = egui::Stroke::new(1.5, Color32::from_rgb(255, 160, 40));
            let painter = ui.painter().with_clip_rect(rect);
            painter.circle_stroke(at, self.vertex_tools.brush_radius, stroke);
            if let Some(from) = self.vertex_tools.drag_start.filter(|_| self.vertex_tools.brush_mode == BrushMode::Line) {
                painter.line_segment([from, at], stroke);
            }
        }

        // Имя кости под указателем, пока мышь ничего не тащит.
        if live
            && !legacy
            && kinds.contains(&Tab::Bones)
            && !brushing
            && !cutting
            && !building
            && response.hovered()
            && let Some(at) = ui.input(|i| i.pointer.latest_pos().filter(|at| rect.contains(*at) && !i.pointer.any_down()))
        {
            self.paint_bone_hint(&ui.painter().with_clip_rect(rect), rect, &view, at);
        }

        if with_gizmo {
            let posing = self.is_posing() && self.view_tab() == Tab::Bones;
            if let Some(origin) = pose_origin {
                self.gizmo.paint_free(&ui.painter().with_clip_rect(rect), rect, &view, origin);
            } else if let Some(model) = self.model.as_ref().filter(|_| !posed && !brushing) {
                self.gizmo.paint(&ui.painter().with_clip_rect(rect), rect, &view, self.view_tab(), model);
            }
            // С кистью весов манипулятора нет, и его кнопки только сбивали бы с толку.
            if !brushing && pane == 0 {
                let keys = ["Манипулятор: двигать", "Манипулятор: вращать", "Манипулятор: растягивать"].map(|t| self.keys.of(t));
                // В новом виде над ним стоят режимы.
                let top = if self.legacy() || self.quad { 0.0 } else { 44.0 };
                let rect = egui::Rect::from_min_max(rect.min + egui::vec2(0.0, top), rect.max);
                self.gizmo.toolbar(ui, rect, self.view_tab(), posed && !posing, posing, keys);
            }
        }
    }
}
