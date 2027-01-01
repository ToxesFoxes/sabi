//! Кадр сцены MMD: несколько моделей и аксессуаров, вершины которых уже стоят на своих местах.

use std::sync::atomic::Ordering::Relaxed;

use glam::{Mat4, Vec3, Vec4};

use super::{Globals, Lines, MaterialGpu, ModelGpu, Picture, RenderTarget, Renderer, bytemuck_bytes, floor_depth};
use crate::camera::Camera;
use crate::prepare::LineVertex;

/// Камера света, из которой рисуется карта теней.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sun {
    pub view: Mat4,
    pub projection: Mat4,
    /// 0 — ровная карта вокруг модели; 1 и 2 — виды собственной тени MMD.
    pub kind: u8,
}

impl Sun {
    pub fn matrix(&self) -> Mat4 {
        self.projection * self.view
    }

    /// Ровная карта, которая охватывает шар.
    pub fn around(light: Vec3, middle: Vec3, reach: f32) -> Self {
        let light = light.normalize_or(Vec3::NEG_Y);
        let right = light.cross(if light.y.abs() > 0.99 { Vec3::Z } else { Vec3::Y }).normalize();
        let row = |axis: Vec3| axis.extend(-axis.dot(middle));
        let view = Mat4::from_cols(row(right), row(right.cross(light)), row(light), Vec4::W).transpose();
        let scale = Mat4::from_scale(Vec3::new(1.0 / reach, 1.0 / reach, 0.5 / reach));
        Self { view, projection: Mat4::from_translation(Vec3::new(0.0, 0.0, 0.5)) * scale, kind: 0 }
    }

    /// Камера света MMD: снята с оригинала пробным эффектом. Свет стоит в 50 длинах своего вектора позади глаза,
    /// и всё, что дальше него, тени не бросает. `distance` — как в файле: (10000 − число на панели) / 100000.
    pub fn mmd(light: Vec3, lens: &Lens, mode: u8, distance: f32) -> Self {
        let (forward, ahead) = (lens.forward(), light.normalize_or(Vec3::NEG_Y));
        // Вдоль света MMD карту построить не может: осей нет, и теней тоже.
        let right = forward.cross(ahead).normalize_or_zero();
        let place = lens.eye - light * 50.0;
        let row = |axis: Vec3, from: Vec3| axis.extend(-axis.dot(from));
        let up = ahead.cross(right);
        let view = Mat4::from_cols(row(right, lens.eye), row(up, lens.eye), row(ahead, place), Vec4::W).transpose();
        // Чем ближе взгляд к направлению света, тем меньше карта растянута к глазу.
        let along = forward.dot(ahead).abs();
        let apart = 1.0 - along;
        let (wide, near) = if mode == 2 { (3.0, 1.0) } else { (2.0, 0.5) };
        let t = ((along - 0.8) * 10.0).clamp(0.0, 1.0);
        let end = apart.min(0.1);
        let mix = |a: f32, b: f32| a + (b - a) * t;
        let (scale, pull, shift) = (mix(wide, 1.0) * distance, mix(near, end), mix(1.0, end));
        let projection = Mat4::from_cols(
            Vec4::new(scale, 0.0, 0.0, 0.0),
            Vec4::new(0.0, scale, scale * pull * 0.5, scale * pull),
            Vec4::new(0.0, 0.0, distance * 0.15, 0.0),
            Vec4::new(0.0, -shift, 0.0, 1.0),
        );
        Self { view, projection, kind: mode.clamp(1, 2) }
    }
}

/// Откуда смотрит кадр.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lens {
    pub view: Mat4,
    pub projection: Mat4,
    pub eye: Vec3,
}

impl Lens {
    /// Камера MMD: `turn` — её поворот, `distance` — от глаза до точки, `fov` — в градусах.
    /// `flat` — без перспективы: в точке масштаб тот же, что с ней.
    pub fn new(target: Vec3, turn: glam::Quat, distance: f32, fov: f32, flat: bool, aspect: f32) -> Self {
        let eye = target - turn * Vec3::Z * distance;
        let view = Mat4::from_quat(turn.inverse()) * Mat4::from_translation(-eye);
        let half = (fov.clamp(0.5, 175.0).to_radians() * 0.5).tan();
        let aspect = aspect.max(1e-3);
        let projection = if flat {
            let height = half * distance.abs().max(0.1);
            // Плоскому виду глаз не нужен: видно и то, что позади него.
            let (near, far) = (-5000.0, 10_000.0);
            Mat4::from_cols(
                Vec4::new(1.0 / (height * aspect), 0.0, 0.0, 0.0),
                Vec4::new(0.0, 1.0 / height, 0.0, 0.0),
                Vec4::new(0.0, 0.0, 1.0 / (far - near), 0.0),
                Vec4::new(0.0, 0.0, -near / (far - near), 1.0),
            )
        } else {
            let (near, far) = (1.0, 100_000.0);
            let range = far / (far - near);
            Mat4::from_cols(
                Vec4::new(1.0 / (half * aspect), 0.0, 0.0, 0.0),
                Vec4::new(0.0, 1.0 / half, 0.0, 0.0),
                Vec4::new(0.0, 0.0, range, 1.0),
                Vec4::new(0.0, 0.0, -near * range, 0.0),
            )
        };
        Self { view, projection, eye }
    }

    pub fn from_camera(camera: &Camera, aspect: f32) -> Self {
        Self { view: camera.view(), projection: camera.projection(aspect), eye: camera.eye() }
    }

    pub fn view_projection(&self) -> Mat4 {
        self.projection * self.view
    }

    /// Точка сцены на картинке этого размера; `None` — она за камерой.
    pub fn project(&self, point: Vec3, width: f32, height: f32) -> Option<glam::Vec2> {
        let clip = self.view_projection() * point.extend(1.0);
        (clip.w > 1e-4 && clip.z >= 0.0).then(|| glam::vec2((clip.x / clip.w * 0.5 + 0.5) * width, (0.5 - clip.y / clip.w * 0.5) * height))
    }

    /// Сколько единиц сцены в одном пикселе у этой точки.
    pub fn units_per_pixel(&self, point: Vec3, height: f32) -> f32 {
        2.0 * self.depth(point) / (self.projection.y_axis.y * height.max(1.0))
    }

    /// Глубина точки; без перспективы — всегда единица.
    pub fn depth(&self, point: Vec3) -> f32 {
        (self.view_projection() * point.extend(1.0)).w.abs().max(1e-3)
    }

    pub fn right(&self) -> Vec3 {
        self.view.row(0).truncate()
    }
    pub fn up(&self) -> Vec3 {
        self.view.row(1).truncate()
    }
    pub fn forward(&self) -> Vec3 {
        self.view.row(2).truncate()
    }
}

/// Модель или аксессуар в кадре.
#[derive(Clone, Copy)]
pub struct Actor<'a> {
    pub model: &'a ModelGpu,
    /// Цвет складывается с тем, что уже нарисовано.
    pub additive: bool,
    pub ground_shadow: bool,
    /// Участвует в карте теней.
    pub cast_shadow: bool,
}

/// Чем рисуется каркас.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wire {
    /// Чёрными рёбрами, заданными `Renderer::set_wire`.
    Black,
    /// Самими гранями без заливки, как в MMD: у линий свет, текстура и toon материала.
    /// Умеет не всякая видеокарта: см. `Renderer::paints_wires`.
    Painted,
}

/// Картинка позади сцены: место в пикселях кадра.
#[derive(Clone, Copy)]
pub struct Backcloth<'a> {
    pub picture: &'a Picture,
    pub at: [f32; 2],
    pub size: [f32; 2],
}

/// Отрезки сцены, загруженные в видеопамять.
pub struct LineSet(Lines);

#[derive(Clone, Copy)]
pub struct StageFrame<'a> {
    pub lens: Lens,
    pub background: [f32; 3],
    /// Оставить пустое место прозрачным: для картинок в файл. Окну такой кадр не годится.
    pub transparent: bool,
    pub backcloths: &'a [Backcloth<'a>],
    /// Сетка и оси: рисуются до моделей, с глубиной. Вместе с ними MMD ставит невидимый пол: сверху он закрывает всё,
    /// что ниже нуля, а снизу сквозь него видно.
    pub lines: &'a [&'a LineSet],
    /// Нарисовать до моделей; тень на полу ложится после них.
    pub before: &'a [Actor<'a>],
    /// Модели. Контуры ложатся после поверхностей всех моделей.
    pub models: &'a [Actor<'a>],
    /// Нарисовать последними.
    pub after: &'a [Actor<'a>],
    pub light_direction: Vec3,
    pub light_color: [f32; 3],
    /// Цвет тени на полу; `None` — тени нет.
    pub ground_shadow: Option<[f32; 4]>,
    /// Откуда смотрит карта теней. `None` — теней друг на друге нет.
    pub sun: Option<Sun>,
    pub edges: bool,
    /// Рёбра граней вместо поверхности.
    pub wireframe: Option<Wire>,
}

/// Тень на полу MMD сплющивает в ноль, а рисует на десятую выше: снято с его матрицы.
const SHADOW_HEIGHT: f32 = 0.1;

impl Renderer {
    pub fn line_set(&self, device: &wgpu::Device, lines: &[LineVertex]) -> LineSet {
        LineSet(Lines::new(device, lines))
    }

    /// Умеет ли видеокарта рисовать каркас цветами материалов.
    pub fn paints_wires(&self) -> bool {
        self.painted_wires.is_some()
    }

    pub fn render_stage(&self, queue: &wgpu::Queue, encoder: &mut wgpu::CommandEncoder, target: &RenderTarget, frame: &StageFrame) {
        let (width, height) = (target.width as f32, target.height as f32);
        let light = frame.light_direction.normalize_or(Vec3::NEG_Y);
        let shadow_view = frame.sun.map_or(Mat4::IDENTITY, |s| s.matrix());
        let globals = |backdrop: [f32; 4]| Globals {
            view_proj: frame.lens.view_projection().to_cols_array_2d(),
            view: frame.lens.view.to_cols_array_2d(),
            light_dir: light.extend(0.0).into(),
            light_color: [frame.light_color[0], frame.light_color[1], frame.light_color[2], 1.0],
            camera_pos: frame.lens.eye.extend(1.0).into(),
            viewport: [width, height, (height / 900.0).max(0.5), 0.0],
            shadow_view: shadow_view.to_cols_array_2d(),
            extra: [f32::from(u8::from(frame.sun.is_some())), 0.0, 12.0, 0.0],
            ground_color: frame.ground_shadow.unwrap_or([0.0; 4]),
            wire_color: [0.0, 0.0, 0.0, 1.0],
            backdrop,
            normal_color: [0.0; 4],
            ambient: [1.0; 4],
            shade: [0.0; 4],
            soft: [1.0 / self.shadow_map.texture().width() as f32, 0.0, frame.sun.map_or(0.0, |s| f32::from(s.kind)), 0.0],
            old: [SHADOW_HEIGHT, 0.0, 0.0, 0.0],
        };
        let floor = floor_depth(frame.lens.view_projection(), SHADOW_HEIGHT);
        queue.write_buffer(&self.globals_buffer, 0, bytemuck_bytes(&globals(floor.extend(0.0).into())));
        for (cloth, (buffer, _)) in frame.backcloths.iter().zip(&self.backdrops) {
            let (x, y) = (cloth.at[0] / width * 2.0 - 1.0, 1.0 - cloth.at[1] / height * 2.0);
            let place = [x, y, cloth.size[0] / width * 2.0, -cloth.size[1] / height * 2.0];
            queue.write_buffer(buffer, 0, bytemuck_bytes(&globals(place)));
        }
        let parts = |actor: &Actor| -> Vec<(usize, std::ops::Range<u32>)> {
            actor
                .model
                .materials
                .iter()
                .enumerate()
                .filter(|(_, m)| m.index_count > 0 && m.seen.load(Relaxed))
                .map(|(i, m)| (i, range(m)))
                .collect()
        };
        let everyone = || frame.before.iter().chain(frame.models).chain(frame.after);

        if frame.sun.is_some() {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("карта теней"),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.shadow_map,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Store }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(if frame.sun.is_some_and(|s| s.kind > 0) { &self.sun_shadow } else { &self.shadow });
            pass.set_bind_group(0, &self.globals_bind_group, &[]);
            for actor in everyone().filter(|a| a.cast_shadow) {
                bind(&mut pass, actor.model);
                for (i, range) in parts(actor) {
                    if actor.model.materials[i].cast_shadow {
                        pass.draw_indexed(range, 0, 0..1);
                    }
                }
            }
        }

        let [r, g, b] = frame.background.map(f64::from);
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("сцена"),
            color_attachments: &[Some(target.attachment(
                wgpu::LoadOp::Clear(wgpu::Color { r, g, b, a: if frame.transparent { 0.0 } else { 1.0 } }),
                wgpu::StoreOp::Discard,
            ))],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &target.depth_view,
                depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Discard }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        for (cloth, (_, group)) in frame.backcloths.iter().zip(&self.backdrops) {
            pass.set_pipeline(&self.backdrop);
            pass.set_bind_group(0, group, &[]);
            pass.set_bind_group(1, &cloth.picture.0, &[]);
            pass.draw(0..6, 0..1);
        }
        pass.set_bind_group(0, &self.globals_bind_group, &[]);
        pass.set_bind_group(2, &self.shadow_bind_group, &[]);

        if !frame.lines.is_empty() && frame.lens.eye.y > 0.0 {
            pass.set_pipeline(&self.floor);
            pass.set_vertex_buffer(0, self.floor_buffer.slice(..));
            pass.draw(0..6, 0..1);
        }
        pass.set_pipeline(&self.lines);
        for LineSet(lines) in frame.lines {
            if let Some(buffer) = &lines.buffer {
                pass.set_vertex_buffer(0, buffer.slice(..));
                pass.draw(0..lines.count, 0..1);
            }
        }
        let draw = |pass: &mut wgpu::RenderPass<'_>, actor: &Actor| {
            let model = actor.model;
            bind(pass, model);
            if frame.wireframe == Some(Wire::Black) {
                if let Some((buffer, count)) = &model.wire {
                    pass.set_pipeline(&self.wire);
                    pass.set_index_buffer(buffer.slice(..), wgpu::IndexFormat::Uint32);
                    pass.draw_indexed(0..*count, 0, 0..1);
                }
                return;
            }
            let painted = self.painted_wires.as_ref().filter(|_| frame.wireframe.is_some());
            let [surface, additive] = painted.map_or([&self.surface, &self.additive], |wires| wires.each_ref());
            let surface = if actor.additive { additive } else { surface };
            for (i, range) in parts(actor) {
                surface.draw(pass, model, &model.materials[i], range, false);
            }
        };
        frame.before.iter().for_each(|actor| draw(&mut pass, actor));
        if frame.ground_shadow.is_some() && light.y < 0.0 {
            pass.set_pipeline(&self.ground_once);
            for actor in everyone().filter(|a| a.ground_shadow) {
                bind(&mut pass, actor.model);
                for (i, range) in parts(actor) {
                    if actor.model.materials[i].ground_shadow {
                        pass.draw_indexed(range, 0, 0..1);
                    }
                }
            }
            if frame.edges && frame.wireframe.is_none() {
                pass.set_pipeline(&self.ground_edge);
                for actor in frame.models.iter().filter(|a| a.ground_shadow && !a.additive) {
                    bind(&mut pass, actor.model);
                    for (i, range) in parts(actor) {
                        let m = &actor.model.materials[i];
                        if m.ground_shadow && m.edge.load(Relaxed) {
                            pass.set_bind_group(1, &m.bind_group, &[]);
                            pass.draw_indexed(range, 0, 0..1);
                        }
                    }
                }
            }
        }
        frame.models.iter().for_each(|actor| draw(&mut pass, actor));
        if frame.edges && frame.wireframe.is_none() {
            pass.set_pipeline(&self.edge);
            // Модели, чей цвет складывается, MMD рисует без контура.
            for actor in frame.models.iter().filter(|a| !a.additive) {
                bind(&mut pass, actor.model);
                for (i, range) in parts(actor) {
                    let m = &actor.model.materials[i];
                    if m.edge.load(Relaxed) {
                        pass.set_bind_group(1, &m.bind_group, &[]);
                        pass.draw_indexed(range, 0, 0..1);
                    }
                }
            }
        }
        frame.after.iter().for_each(|actor| draw(&mut pass, actor));
    }
}

fn range(m: &MaterialGpu) -> std::ops::Range<u32> {
    m.index_start..m.index_start + m.index_count
}

fn bind(pass: &mut wgpu::RenderPass<'_>, model: &ModelGpu) {
    pass.set_vertex_buffer(0, model.vertex_buffer.slice(..));
    pass.set_index_buffer(model.faces().slice(..), wgpu::IndexFormat::Uint32);
}
