//! Своя тень, как в 3D-окне PMX Editor: сначала рисуется, какие точки экрана в тени,
//! эта картинка размывается уменьшением и только потом ложится на модель.

use super::*;

/// «Параметры тени».
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShadowLook {
    /// Сторона карты теней в точках.
    pub size: u32,
    pub blur: bool,
    /// Насколько далеко берутся соседние точки карты при размытии.
    pub spread: f32,
    /// Насколько темны своя тень и тень на полу, 0–1.
    pub own: f32,
    pub floor: f32,
    /// Запас глубины, чтобы поверхность не затеняла саму себя.
    pub margin: f32,
    /// Середина и размер области с тенью; `None` — вся модель.
    pub region: Option<(Vec3, f32)>,
}

impl Default for ShadowLook {
    fn default() -> Self {
        Self { size: 2048, blur: true, spread: 45.0, own: 0.3, floor: 0.7, margin: 0.003, region: None }
    }
}

/// Картинка «где тень» и её уменьшенные копии для одного вида.
pub(super) struct Mask {
    views: Vec<wgpu::TextureView>,
    /// Группы, из которых читается картинка с тем же номером.
    reads: Vec<wgpu::BindGroup>,
    depth: wgpu::TextureView,
    /// Чем пользуется сама модель: размытая картинка и неразмытая.
    soft: wgpu::BindGroup,
    sharp: wgpu::BindGroup,
    map: u32,
}

/// Конвейеры: точки в тени, перерисовка картинки, карта теней без отступа.
pub(super) struct Soft {
    mark: Side,
    copy: wgpu::RenderPipeline,
    cast: wgpu::RenderPipeline,
    pub(super) floor: wgpu::RenderPipeline,
    /// Сама карта теней: сплошная и рёбрами.
    pub(super) map: [wgpu::RenderPipeline; 2],
}

/// Уменьшение за шаг и размер последней картинки относительно вида.
const SHRINK: f32 = 0.75;
const LAST: f32 = 1.1;
const MASK_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::R8Unorm;

/// Один и тот же шейдер для лицевых граней и для двусторонних материалов.
struct Side {
    front: wgpu::RenderPipeline,
    both: wgpu::RenderPipeline,
}

pub(super) struct Parts<'a> {
    pub shader: &'a wgpu::ShaderModule,
    pub mesh: &'a wgpu::PipelineLayout,
    pub line: &'a wgpu::PipelineLayout,
    pub picture: &'a wgpu::PipelineLayout,
    pub buffers: &'a [Option<wgpu::VertexBufferLayout<'a>>],
    /// Тень на полу: рисуется вместе со сценой.
    pub floor: wgpu::RenderPipeline,
    pub map: [wgpu::RenderPipeline; 2],
}

fn depth_state() -> wgpu::DepthStencilState {
    wgpu::DepthStencilState {
        format: DEPTH_FORMAT,
        depth_write_enabled: Some(true),
        depth_compare: Some(wgpu::CompareFunction::LessEqual),
        stencil: Default::default(),
        bias: Default::default(),
    }
}

impl Soft {
    pub fn new(device: &wgpu::Device, parts: Parts) -> Self {
        let make = |label, layout, vertex, fragment: Option<&str>, buffers, cull, depth| {
            let targets = [Some(MASK_FORMAT.into())];
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(layout),
                vertex: wgpu::VertexState {
                    module: parts.shader,
                    entry_point: Some(vertex),
                    compilation_options: Default::default(),
                    buffers,
                },
                primitive: wgpu::PrimitiveState { front_face: wgpu::FrontFace::Cw, cull_mode: cull, ..Default::default() },
                depth_stencil: depth,
                multisample: Default::default(),
                fragment: fragment.map(|entry| wgpu::FragmentState {
                    module: parts.shader,
                    entry_point: Some(entry),
                    compilation_options: Default::default(),
                    targets: &targets,
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let mark = |cull| make("точки в тени", parts.mesh, "vs_mesh", Some("fs_shade_mask"), parts.buffers, cull, Some(depth_state()));
        Self {
            mark: Side { front: mark(Some(wgpu::Face::Back)), both: mark(None) },
            copy: make("размытие тени", parts.picture, "vs_whole", Some("fs_whole"), &[], None, None),
            cast: make("карта теней без отступа", parts.line, "vs_shadow", None, parts.buffers, None, Some(depth_state())),
            floor: parts.floor,
            map: parts.map,
        }
    }
}

impl Renderer {
    /// Подготовить вид к тени, как у PMX Editor: без этого `Classic::shadow` не рисуется.
    pub fn prepare_shadow(&mut self, device: &wgpu::Device, target: &mut RenderTarget, look: &ShadowLook) {
        let size = look.size.clamp(256, device.limits().max_texture_dimension_2d);
        if self.shadow_size != size {
            self.shadow_map = shadow_map(device, size);
            self.shadow_size = size;
            self.shadow_bind_group = self.shadow_group(device, &self.white);
        }
        if target.mask.as_ref().is_some_and(|m| m.map == size) {
            return;
        }
        let scaled = |k: f32| [target.width, target.height].map(|v| ((v as f32 * k) as u32).max(1));
        let sizes = [1.0, SHRINK, SHRINK * SHRINK, SHRINK * SHRINK * SHRINK, LAST].map(scaled);
        let texture = |[width, height]: [u32; 2], format, usage| {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some("точки в тени"),
                    size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT | usage,
                    view_formats: &[],
                })
                .create_view(&wgpu::TextureViewDescriptor::default())
        };
        let views: Vec<_> = sizes.iter().map(|s| texture(*s, MASK_FORMAT, wgpu::TextureUsages::TEXTURE_BINDING)).collect();
        target.mask = Some(Mask {
            reads: views.iter().map(|view| self.picture(device, view).0).collect(),
            depth: texture(sizes[0], DEPTH_FORMAT, wgpu::TextureUsages::empty()),
            soft: self.shadow_group(device, &views[views.len() - 1]),
            sharp: self.shadow_group(device, &views[0]),
            views,
            map: size,
        });
    }

    /// Карта теней вместе с картинкой «где тень».
    fn shadow_group(&self, device: &wgpu::Device, mask: &wgpu::TextureView) -> wgpu::BindGroup {
        shadow_group(device, &self.shadow_layout, &self.shadow_map, &self.shadow_sampler, mask, &self.sampler_clamp)
    }

    /// Нарисовать карту теней и, если нужна тень на самой модели, где она на экране.
    /// Возвращает то, из чего её читает поверхность.
    pub(super) fn mark_shadow<'t>(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        target: &'t RenderTarget,
        model: &ModelGpu,
        parts: &[(usize, &MaterialGpu, std::ops::Range<u32>)],
        look: &ShadowLook,
        own: bool,
    ) -> Option<&'t wgpu::BindGroup> {
        let mask = target.mask.as_ref()?;
        let depth = |view| {
            Some(wgpu::RenderPassDepthStencilAttachment {
                view,
                depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Store }),
                stencil_ops: None,
            })
        };
        let dark = |view| {
            Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
            })
        };
        let bind = |pass: &mut wgpu::RenderPass<'_>| {
            pass.set_bind_group(0, &self.globals_bind_group, &[]);
            pass.set_vertex_buffer(0, model.vertex_buffer.slice(..));
            pass.set_index_buffer(model.faces().slice(..), wgpu::IndexFormat::Uint32);
        };
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("карта теней"),
                depth_stencil_attachment: depth(&self.shadow_map),
                ..Default::default()
            });
            pass.set_pipeline(&self.soft.cast);
            bind(&mut pass);
            for (_, _, range) in parts.iter().filter(|(_, m, _)| m.cast_shadow && m.seen.load(Relaxed)) {
                pass.draw_indexed(range.clone(), 0, 0..1);
            }
        }
        if !own {
            return None;
        }
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("точки в тени"),
                color_attachments: &[dark(&mask.views[0])],
                depth_stencil_attachment: depth(&mask.depth),
                ..Default::default()
            });
            bind(&mut pass);
            pass.set_bind_group(2, &self.shadow_bind_group, &[]);
            for (_, m, range) in parts.iter().filter(|(_, m, _)| m.seen.load(Relaxed)) {
                pass.set_pipeline(if m.double_sided { &self.soft.mark.both } else { &self.soft.mark.front });
                pass.set_bind_group(1, &m.bind_group, &[]);
                pass.draw_indexed(range.clone(), 0, 0..1);
            }
        }
        if !look.blur {
            return Some(&mask.sharp);
        }
        for (from, to) in mask.reads.iter().zip(&mask.views[1..]) {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("размытие тени"),
                color_attachments: &[dark(to)],
                ..Default::default()
            });
            pass.set_pipeline(&self.soft.copy);
            pass.set_bind_group(0, &self.globals_bind_group, &[]);
            pass.set_bind_group(1, from, &[]);
            pass.draw(0..3, 0..1);
        }
        Some(&mask.soft)
    }
}

/// Что видит карта теней: вид из света и стороны области, по которым считается и размах размытия.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct ShadowCover {
    view: Mat4,
    whole: Vec2,
}

impl ShadowCover {
    /// Область вокруг модели: `spheres` — охват вершин каждой кости (см. `bone_spheres`).
    /// Длина `light` важна: PMX Editor не приводит направление света к единице.
    pub fn new(light: Vec3, spheres: impl Iterator<Item = (Vec3, f32)> + Clone, region: Option<(Vec3, f32)>) -> Self {
        let from = |middle: Vec3, size: f32| {
            let forward = light.normalize_or(Vec3::NEG_Y);
            // Отвесный свет не имеет верха: оригинал тогда теряет тень, здесь верхом становится глубина.
            let up = if forward.y.abs() > 0.9999 { Vec3::Z } else { Vec3::Y };
            let right = up.cross(forward).normalize();
            let up = forward.cross(right);
            let eye = middle - light * size;
            let row = |axis: Vec3| axis.extend(-axis.dot(eye));
            Mat4::from_cols(row(right), row(up), row(forward), Vec4::W).transpose()
        };
        let around = |view: Mat4| {
            let (mut min, mut max) = (Vec3::MAX, Vec3::MIN);
            for (middle, size) in spheres.clone() {
                let middle = view.transform_point3(middle);
                (min, max) = (min.min(middle - size), max.max(middle + size));
            }
            if min.x > max.x { (Vec3::ZERO, 1.0) } else { sphere(min, max) }
        };
        let (view, middle, size) = match region {
            None => {
                let (middle, size) = around(Mat4::IDENTITY);
                let view = from(middle, size);
                let (middle, size) = around(view);
                (view, middle, size)
            }
            Some((middle, size)) => (from(middle, size.max(0.01)), middle, size.max(0.01)),
        };
        let whole = Vec2::new(middle.x.abs(), middle.y.abs()) + size;
        // Ближняя граница — на `size` перед серединой, дальняя — на столько же за ней.
        let squeeze = Mat4::from_scale(Vec3::new(2.0 / whole.x, 2.0 / whole.y, 0.5 / size));
        Self { view: Mat4::from_translation(Vec3::new(0.0, 0.0, 0.5 - middle.z * 0.5 / size)) * squeeze * view, whole }
    }

    pub(super) fn matrix(&self) -> Mat4 {
        self.view
    }

    /// Половина точки карты, растянутая размытием, в долях карты.
    pub(super) fn step(&self, look: &ShadowLook) -> Vec2 {
        Vec2::splat(0.5 * look.spread / look.size.max(1) as f32) / self.whole
    }
}

fn sphere(min: Vec3, max: Vec3) -> (Vec3, f32) {
    let middle = (min + max) * 0.5;
    (middle, (max - middle).length() * 1.3)
}

/// Охват вершин каждой кости; `None` — на кости вершин нет.
pub fn bone_spheres(pmx: &Pmx) -> Vec<Option<(Vec3, f32)>> {
    let mut boxes = vec![(Vec3::MAX, Vec3::MIN); pmx.bones.len()];
    for vertex in &pmx.vertices {
        let at = Vec3::from(vertex.position);
        let (bones, weights, count) = vertex.skinning.influences();
        for (bone, weight) in bones.into_iter().zip(weights).take(count) {
            if let Some((min, max)) = usize::try_from(bone).ok().and_then(|b| boxes.get_mut(b)).filter(|_| weight != 0.0) {
                (*min, *max) = (min.min(at), max.max(at));
            }
        }
    }
    boxes.into_iter().map(|(min, max)| (min.x <= max.x).then(|| sphere(min, max))).collect()
}
