//! Кадр сцены MMD: несколько моделей и аксессуаров, вершины которых уже стоят на своих местах.

use std::sync::atomic::Ordering::Relaxed;

use glam::{Mat4, Vec3, Vec4};

use super::{Globals, Lines, MaterialGpu, ModelGpu, Picture, RenderTarget, Renderer, bytemuck_bytes, light_view};
use crate::camera::Camera;
use crate::prepare::LineVertex;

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
        let w = (self.view_projection() * point.extend(1.0)).w.abs().max(1e-3);
        2.0 * w / (self.projection.y_axis.y * height.max(1.0))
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
    pub actors: &'a [Actor<'a>],
    pub light_direction: Vec3,
    pub light_color: [f32; 3],
    /// Цвет тени на полу; `None` — тени нет.
    pub ground_shadow: Option<[f32; 4]>,
    /// Что должна охватить карта теней: середина и радиус. `None` — теней друг на друге нет.
    pub shadow_reach: Option<(Vec3, f32)>,
    pub edges: bool,
    /// Рёбра граней вместо поверхности.
    pub wireframe: bool,
}

impl Renderer {
    pub fn line_set(&self, device: &wgpu::Device, lines: &[LineVertex]) -> LineSet {
        LineSet(Lines::new(device, lines))
    }

    pub fn render_stage(&self, queue: &wgpu::Queue, encoder: &mut wgpu::CommandEncoder, target: &RenderTarget, frame: &StageFrame) {
        let (width, height) = (target.width as f32, target.height as f32);
        let light = frame.light_direction.normalize_or(Vec3::NEG_Y);
        let shadow_view = frame.shadow_reach.map_or(Mat4::IDENTITY, |(middle, reach)| light_view(light, middle, reach));
        let globals = |backdrop: [f32; 4]| Globals {
            view_proj: frame.lens.view_projection().to_cols_array_2d(),
            view: frame.lens.view.to_cols_array_2d(),
            light_dir: light.extend(0.0).into(),
            light_color: [frame.light_color[0], frame.light_color[1], frame.light_color[2], 1.0],
            camera_pos: frame.lens.eye.extend(1.0).into(),
            viewport: [width, height, (height / 900.0).max(0.5), 0.0],
            shadow_view: shadow_view.to_cols_array_2d(),
            extra: [f32::from(u8::from(frame.shadow_reach.is_some())), 0.0, 12.0, 0.0],
            ground_color: frame.ground_shadow.unwrap_or([0.0; 4]),
            wire_color: [0.0, 0.0, 0.0, 1.0],
            backdrop,
            normal_color: [0.0; 4],
            ambient: [1.0; 4],
        };
        // Глубина пола в точке экрана: z = a·x + b·y + c. Чуть ближе к камере, чтобы пол не закрыл тень.
        let floor = frame.lens.view_projection().inverse().transpose() * Vec4::Y;
        let floor = -Vec3::new(floor.x, floor.y, floor.w) / floor.z;
        let floor = if floor.is_finite() { floor - Vec3::Z * 2e-6 } else { Vec3::ZERO };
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
        let everyone = || frame.before.iter().chain(frame.actors);

        if frame.shadow_reach.is_some() {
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
            pass.set_pipeline(&self.shadow);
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
            if frame.wireframe {
                if let Some((buffer, count)) = &model.wire {
                    pass.set_pipeline(&self.wire);
                    pass.set_index_buffer(buffer.slice(..), wgpu::IndexFormat::Uint32);
                    pass.draw_indexed(0..*count, 0, 0..1);
                }
                return;
            }
            let surface = if actor.additive { &self.additive } else { &self.surface };
            for (i, range) in parts(actor) {
                surface.draw(pass, model, &model.materials[i], range, false);
            }
            if frame.edges {
                pass.set_pipeline(&self.edge);
                for (i, range) in parts(actor) {
                    let m = &model.materials[i];
                    if m.edge {
                        pass.set_bind_group(1, &m.bind_group, &[]);
                        pass.draw_indexed(range, 0, 0..1);
                    }
                }
            }
        };
        frame.before.iter().for_each(|actor| draw(&mut pass, actor));
        if frame.ground_shadow.is_some() && light.y < -0.05 {
            pass.set_pipeline(&self.ground_once);
            for actor in everyone().filter(|a| a.ground_shadow) {
                bind(&mut pass, actor.model);
                for (i, range) in parts(actor) {
                    if actor.model.materials[i].ground_shadow {
                        pass.draw_indexed(range, 0, 0..1);
                    }
                }
            }
        }
        frame.actors.iter().for_each(|actor| draw(&mut pass, actor));
    }
}

fn range(m: &MaterialGpu) -> std::ops::Range<u32> {
    m.index_start..m.index_start + m.index_count
}

fn bind(pass: &mut wgpu::RenderPass<'_>, model: &ModelGpu) {
    pass.set_vertex_buffer(0, model.vertex_buffer.slice(..));
    pass.set_index_buffer(model.faces().slice(..), wgpu::IndexFormat::Uint32);
}
