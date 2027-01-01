//! Отрисовка на видеокарте. Модуль не знает про окно: он рисует в текстуру,
//! которую потом показывает интерфейс или сохраняет в файл проверочный запуск.

mod peek;
mod soft;
mod stage;

pub use stage::{Actor, Backcloth, Lens, LineSet, StageFrame, Sun, Wire};

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec2, Vec3, Vec4};
use mmd_format::pmx::Pmx;
use wgpu::util::DeviceExt;

use crate::bones::{BoneHandle, BoneInstance};
use crate::camera::Camera;
use crate::classic::{self, Classic, Plane, Shapes, Volumes};
use crate::prepare::{
    LineVertex, MaterialDesc, MeshVertex, PrepareOptions, PreparedModel, Strokes, TextureKey, bounds, describe_materials, geometry,
    load_texture,
};
use crate::shapes;
use soft::ShadowCover;
pub use soft::ShadowLook;
pub(crate) use soft::bone_spheres;

pub const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
/// Цель отрисовки хранит цвет в гамма-пространстве, как MMD.
pub const COLOR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
/// Обычное сглаживание: столько точек на пиксель держит любая видеокарта.
pub const SAMPLES: u32 = 4;

/// Качество картинки: выбирается при создании отрисовщика.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Quality {
    /// Сглаживание краёв: сколько точек на пиксель, единица — без него. Какие числа держит видеокарта, говорит `sample_counts`.
    pub samples: u32,
    /// Уменьшенные копии текстур и анизотропия вдали.
    pub mipmaps: bool,
    /// Карта теней вдвое подробнее.
    pub fine_shadow: bool,
}

impl Default for Quality {
    fn default() -> Self {
        Self { samples: SAMPLES, mipmaps: true, fine_shadow: false }
    }
}
const SHADOW_SIZE: u32 = 2048;
/// Режим показа для шейдера: цвет материала и текстура без света.
const FLAT_COLOR: f32 = 5.0;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Globals {
    view_proj: [[f32; 4]; 4],
    view: [[f32; 4]; 4],
    light_dir: [f32; 4],
    light_color: [f32; 4],
    camera_pos: [f32; 4],
    viewport: [f32; 4],
    /// Куда смотрит свет: вид из него для карты теней.
    shadow_view: [[f32; 4]; 4],
    /// Своя тень включена; длина нормалей; размер значка кости; вид значков как в PMX Editor.
    extra: [f32; 4],
    ground_color: [f32; 4],
    wire_color: [f32; 4],
    /// Место картинки позади сцены: левый верхний угол и размер в долях экрана. У самой сцены — глубина пола.
    backdrop: [f32; 4],
    normal_color: [f32; 4],
    /// Окружающий свет.
    ambient: [f32; 4],
    /// Тень, как у PMX Editor: сила, запас глубины, включена, с размытием.
    shade: [f32; 4],
    /// Тень PMX Editor: шаг между точками карты при размытии. Сцена: доля одной точки карты, пусто, вид тени MMD.
    soft: [f32; 4],
    /// Прежний вид: цвет один на грань; освещение «DirectX»; toon «Тип 2»; толщина контура. Сцена: первым — высота тени на полу.
    old: [f32; 4],
}

fn bytemuck_bytes(globals: &Globals) -> &[u8] {
    bytemuck::bytes_of(globals)
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct MaterialUniform {
    diffuse: [f32; 4],
    specular: [f32; 4],
    ambient: [f32; 4],
    edge_color: [f32; 4],
    params: [f32; 4],
    tints: [[f32; 4]; 6],
    /// Цвет вершин включён; свет аксессуара; остальное не занято.
    more: [f32; 4],
}

/// Настройки одного кадра.
/// Как показывать поверхность.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Shading {
    /// Как в MMD.
    #[default]
    Mmd,
    /// Текстура без света.
    Unlit,
    /// Направление нормалей цветом.
    Normals,
    /// Клетка по развёртке: видно растяжения и швы.
    Checker,
    /// Однотонная поверхность: видно форму.
    Clay,
}

#[derive(Clone, Debug)]
pub struct FrameSettings<'a> {
    pub shading: Shading,
    /// Закраска поверхности цветом веса (задаётся `Renderer::set_heat`).
    pub show_heat: bool,
    pub background: [f32; 3],
    /// Пустое место кадра прозрачное.
    pub transparent: bool,
    pub show_grid: bool,
    pub show_bones: bool,
    /// Размер значка кости в пикселях.
    pub bone_size: f32,
    /// Каркасы твёрдых тел.
    pub show_bodies: bool,
    /// Значки соединений.
    pub show_joints: bool,
    /// Точки вершин: все вершины и отдельно выбранные.
    pub show_points: bool,
    pub show_edges: bool,
    /// Во сколько раз контур толще обычного.
    pub edge_scale: f32,
    /// Рёбра граней поверх поверхности (задаются `Renderer::set_wire`).
    pub show_wire: bool,
    /// Рисовать только рёбра, без самой поверхности.
    pub hide_surface: bool,
    pub wire_color: [f32; 4],
    /// Нормали вершин отрезками такой длины; 0 — не показывать.
    pub normal_length: f32,
    pub normal_color: [f32; 3],
    /// Служебная графика как в 3D-окне PMX Editor; данные к ней даёт `Renderer::set_classic`.
    pub classic: Option<Classic>,
    /// Тень модели на полу.
    pub ground_shadow: bool,
    /// Тень модели на самой себе.
    pub self_shadow: bool,
    /// Направление, в котором летит свет.
    pub light_direction: Vec3,
    /// Яркость света; в MMD по умолчанию 154/255.
    pub light_color: [f32; 3],
    /// Материалы, которые не надо рисовать (по номеру материала).
    pub hidden_materials: &'a [bool],
    /// Готовая картинка вместо фона, теней, поверхности и контура: её нарисовали эффекты.
    pub picture: Option<&'a Picture>,
    /// Модели рядом с основной, в порядке отрисовки.
    pub guests: &'a [GuestView<'a>],
}

impl Default for FrameSettings<'_> {
    fn default() -> Self {
        Self {
            shading: Shading::Mmd,
            show_heat: false,
            background: [0.23, 0.24, 0.27],
            transparent: false,
            show_grid: true,
            show_bones: false,
            bone_size: 12.0,
            show_bodies: false,
            show_joints: false,
            show_points: false,
            show_edges: true,
            edge_scale: 1.0,
            show_wire: false,
            hide_surface: false,
            wire_color: [0.0, 0.0, 0.0, 0.6],
            normal_length: 0.0,
            normal_color: [0.3, 0.9, 1.0],
            classic: None,
            ground_shadow: false,
            self_shadow: false,
            light_direction: Vec3::new(-0.5, -1.0, 0.5),
            light_color: [154.0 / 255.0; 3],
            hidden_materials: &[],
            picture: None,
            guests: &[],
        }
    }
}

/// Отдельная модель рядом с основной: её ставят в 3D-вид плагины.
pub struct Guest {
    pub model: ModelGpu,
    globals: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
}

/// Перед чем рисуется отдельная модель.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Layer {
    /// Поверх сцены, но без записи глубины: следующие модели её закрывают.
    Flat,
    /// Вместе со сценой, с учётом глубины.
    #[default]
    Scene,
    /// Поверх всего.
    Top,
}

/// Как показать отдельную модель в этом кадре.
#[derive(Clone, Copy)]
pub struct GuestView<'a> {
    pub guest: &'a Guest,
    /// Где модель стоит в сцене.
    pub world: Mat4,
    /// Со светом и toon, как основная модель; иначе — просто цвет материала.
    pub lit: bool,
    pub layer: Layer,
}

impl std::fmt::Debug for GuestView<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GuestView").field("world", &self.world).field("lit", &self.lit).field("layer", &self.layer).finish()
    }
}

/// Текстура, в которую рисуется кадр, вместе со сглаживанием и глубиной.
pub struct RenderTarget {
    pub width: u32,
    pub height: u32,
    pub color: wgpu::Texture,
    pub color_view: wgpu::TextureView,
    /// Кадр со сглаживанием; без сглаживания рисуется сразу в `color`.
    msaa_view: Option<wgpu::TextureView>,
    depth_view: wgpu::TextureView,
    /// Где на экране своя тень (см. `Renderer::prepare_shadow`).
    mask: Option<soft::Mask>,
}

impl RenderTarget {
    pub fn new(device: &wgpu::Device, width: u32, height: u32) -> Self {
        Self::with(device, width, height, Quality::default())
    }

    /// Текстура для отрисовщика с тем же качеством.
    pub fn with(device: &wgpu::Device, width: u32, height: u32, quality: Quality) -> Self {
        let samples = quality.samples.max(1);
        let (width, height) = (width.max(1), height.max(1));
        let size = wgpu::Extent3d { width, height, depth_or_array_layers: 1 };
        let texture = |label, format, sample_count, usage| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size,
                mip_level_count: 1,
                sample_count,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
            })
        };
        let attachment = wgpu::TextureUsages::RENDER_ATTACHMENT;
        let color = texture("кадр", COLOR_FORMAT, 1, attachment | wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC);
        let msaa = (samples > 1).then(|| texture("кадр со сглаживанием", COLOR_FORMAT, samples, attachment));
        let depth = texture("глубина", DEPTH_FORMAT, samples, attachment);
        let view = |t: &wgpu::Texture| t.create_view(&wgpu::TextureViewDescriptor::default());
        Self { width, height, color_view: view(&color), msaa_view: msaa.as_ref().map(view), depth_view: view(&depth), color, mask: None }
    }
}

impl RenderTarget {
    /// Куда рисовать и куда сводить сглаженное.
    pub(crate) fn attachment(&self, load: wgpu::LoadOp<wgpu::Color>, store: wgpu::StoreOp) -> wgpu::RenderPassColorAttachment<'_> {
        let ops = |store| wgpu::Operations { load, store };
        match &self.msaa_view {
            Some(view) => {
                wgpu::RenderPassColorAttachment { view, depth_slice: None, resolve_target: Some(&self.color_view), ops: ops(store) }
            }
            None => wgpu::RenderPassColorAttachment {
                view: &self.color_view,
                depth_slice: None,
                resolve_target: None,
                ops: ops(wgpu::StoreOp::Store),
            },
        }
    }
}

/// Картинка, готовая к показу в кадре (см. `Renderer::picture`).
#[derive(Clone, Debug)]
pub struct Picture(wgpu::BindGroup);

struct MaterialGpu {
    bind_group: wgpu::BindGroup,
    /// Буфер с цветами материала и то, что в нём не зависит от цвета.
    uniform: wgpu::Buffer,
    params: [f32; 4],
    index_start: u32,
    index_count: u32,
    double_sided: bool,
    strokes: StrokesGpu,
    /// Меняется вместе с толщиной: контур нулевой толщины лёг бы на саму поверхность.
    edge: AtomicBool,
    ground_shadow: bool,
    cast_shadow: bool,
    /// Непрозрачность не нулевая: невидимый материал и тени не бросает. Меняется морфами.
    seen: AtomicBool,
}

enum StrokesGpu {
    Faces,
    Lines(wgpu::Buffer, u32),
    Points(Vec<std::ops::Range<u32>>),
}

/// Чем рисуется поверхность: с проверкой глубины или без неё.
struct Surface {
    cull: wgpu::RenderPipeline,
    double_sided: wgpu::RenderPipeline,
    /// Только обратные стороны: PMX Editor рисует их после лицевых.
    back: wgpu::RenderPipeline,
    lines: wgpu::RenderPipeline,
    points: wgpu::RenderPipeline,
}

/// Грани без скрытых: свой буфер и свои границы материалов.
struct Mask {
    buffer: wgpu::Buffer,
    ranges: Vec<std::ops::Range<u32>>,
}

impl Surface {
    /// Нарисовать материал. Вершины и грани модели уже подключены и остаются подключёнными.
    fn draw(&self, pass: &mut wgpu::RenderPass<'_>, model: &ModelGpu, m: &MaterialGpu, range: std::ops::Range<u32>, mirrored: bool) {
        pass.set_bind_group(1, &m.bind_group, &[]);
        match &m.strokes {
            StrokesGpu::Faces => {
                pass.set_pipeline(if m.double_sided || mirrored { &self.double_sided } else { &self.cull });
                pass.draw_indexed(range, 0, 0..1);
            }
            StrokesGpu::Lines(buffer, count) => {
                pass.set_pipeline(&self.lines);
                pass.set_index_buffer(buffer.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..*count, 0, 0..1);
                pass.set_index_buffer(model.faces().slice(..), wgpu::IndexFormat::Uint32);
            }
            StrokesGpu::Points(runs) => {
                pass.set_pipeline(&self.points);
                for run in runs {
                    pass.draw(0..6, run.clone());
                }
            }
        }
    }
}

impl ModelGpu {
    /// Наибольшая сторона картинок в видеопамяти.
    pub fn largest_picture(&self) -> u32 {
        self.textures.values().flatten().map(|v| v.texture().width().max(v.texture().height())).max().unwrap_or(0)
    }

    pub fn vertex_count(&self) -> usize {
        self.vertex_count
    }

    pub fn material_count(&self) -> usize {
        self.materials.len()
    }

    /// Область тени следует за позой: `global` — где сейчас кости, `None` — на своих местах.
    pub fn follow(&mut self, pmx: &Pmx, global: Option<&[Mat4]>) {
        let place = |(bone, sphere): (usize, &Option<(Vec3, f32)>)| {
            let (middle, size) = (*sphere)?;
            let moved = global.and_then(|g| g.get(bone)).zip(pmx.bones.get(bone));
            Some((moved.map_or(middle, |(g, b)| g.transform_point3(middle - Vec3::from(b.position))), size))
        };
        self.around = self.spheres.iter().enumerate().filter_map(place).collect();
    }

    /// Грани, которые сейчас рисуются: все или без скрытых.
    fn faces(&self) -> &wgpu::Buffer {
        self.mask.as_ref().map_or(&self.index_buffer, |mask| &mask.buffer)
    }
}

/// Модель, загруженная в видеопамять.
pub struct ModelGpu {
    vertex_buffer: wgpu::Buffer,
    index_buffer: wgpu::Buffer,
    mask: Option<Mask>,
    /// Рёбра граней: пары номеров вершин.
    wire: Option<(wgpu::Buffer, u32)>,
    /// Какие из рёбер принадлежат каждому материалу.
    wire_parts: Vec<std::ops::Range<u32>>,
    /// Сколько вершин в буфере: позу можно записать, только если их столько же.
    vertex_count: usize,
    materials: Vec<MaterialGpu>,
    /// Загруженные картинки; `None` — загрузить не удалось, повторять незачем.
    textures: HashMap<TextureKey, Option<wgpu::TextureView>>,
    bones: Bones,
    bodies: Lines,
    joints: Lines,
    /// Выделенный объект; рисуется поверх всего.
    highlight: Lines,
    heat: Lines,
    old: Old,
    /// Точки всех вершин (скрываются за поверхностью) и выбранных (видны всегда).
    dots: Points,
    marks: Points,
    pub bounds: (Vec3, Vec3),
    /// Охват вершин каждой кости и он же в текущей позе: по нему тень выбирает область.
    spheres: Vec<Option<(Vec3, f32)>>,
    around: Vec<(Vec3, f32)>,
}

/// Части графики в стиле PMX Editor.
#[derive(Default)]
struct Old {
    wires: Lines,
    chosen: Lines,
    axes: Lines,
    solids: Lines,
    boxes: Lines,
    edges: Lines,
    faces: Lines,
    solid_ends: Vec<u32>,
    joint_ends: Vec<[u32; 2]>,
    normals: Lines,
    /// Отрезки и грани ручки.
    handle: [Lines; 2],
    volumes: (Lines, Lines, Points),
}

pub struct Renderer {
    globals_buffer: wgpu::Buffer,
    globals_bind_group: wgpu::BindGroup,
    globals_layout: wgpu::BindGroupLayout,
    material_layout: wgpu::BindGroupLayout,
    surface: Surface,
    flat: Surface,
    additive: Surface,
    /// Каркас сцены: обычный и у моделей, чей цвет складывается. `None` — видеокарта так не умеет.
    painted_wires: Option<[Surface; 2]>,
    edge: wgpu::RenderPipeline,
    /// Он же одними рёбрами: для цветной сетки прежнего вида. Не всякая видеокарта так умеет.
    hollow_edge: Option<wgpu::RenderPipeline>,
    lines: wgpu::RenderPipeline,
    lines_overlay: wgpu::RenderPipeline,
    heat: wgpu::RenderPipeline,
    old_heat: wgpu::RenderPipeline,
    old_uv: wgpu::RenderPipeline,
    points: wgpu::RenderPipeline,
    points_overlay: wgpu::RenderPipeline,
    bone_beams: wgpu::RenderPipeline,
    bone_icons: wgpu::RenderPipeline,
    wire: wgpu::RenderPipeline,
    /// Рёбра граней, повёрнутых к камере, и рёбра двусторонних: для `Classic::facing_wire`.
    facing_wire: Option<[wgpu::RenderPipeline; 2]>,
    normals: wgpu::RenderPipeline,
    ground: wgpu::RenderPipeline,
    /// Тень на полу, которая красит каждый пиксель один раз: её можно делать прозрачной.
    ground_once: wgpu::RenderPipeline,
    ground_edge: wgpu::RenderPipeline,
    backdrop: wgpu::RenderPipeline,
    /// Своё место у каждой картинки позади сцены: видео и неподвижной.
    backdrops: Vec<(wgpu::Buffer, wgpu::BindGroup)>,
    shadow: wgpu::RenderPipeline,
    sun_shadow: wgpu::RenderPipeline,
    picture: wgpu::RenderPipeline,
    picture_layout: wgpu::BindGroupLayout,
    depth_only: wgpu::RenderPipeline,
    /// То же одними рёбрами: граней, повёрнутых к камере, и двусторонних.
    hollow_depth: Option<[wgpu::RenderPipeline; 2]>,
    floor: wgpu::RenderPipeline,
    floor_buffer: wgpu::Buffer,
    shadow_map: wgpu::TextureView,
    shadow_size: u32,
    shadow_layout: wgpu::BindGroupLayout,
    shadow_sampler: wgpu::Sampler,
    peek: peek::Peek,
    soft: soft::Soft,
    shadow_bind_group: wgpu::BindGroup,
    sampler_repeat: wgpu::Sampler,
    sampler_clamp: wgpu::Sampler,
    white: wgpu::TextureView,
    grid: Lines,
    old_grids: [Lines; 3],
    /// Стирает глубину: дальше рисуется поверх всего, но со своей глубиной.
    wipe: wgpu::RenderPipeline,
    solid: wgpu::RenderPipeline,
    solid_overlay: wgpu::RenderPipeline,
}

impl Renderer {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        Self::with(device, queue, Quality::default())
    }

    pub fn with(device: &wgpu::Device, queue: &wgpu::Queue, quality: Quality) -> Self {
        let samples = quality.samples.max(1);
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("модель"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shader.wgsl").into()),
        });

        let uniform_entry = |binding, visibility| wgpu::BindGroupLayoutEntry {
            binding,
            visibility,
            ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
            count: None,
        };
        let texture_entry = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let sampler_entry = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
            count: None,
        };
        let both = wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT;

        let globals_layout = device
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("кадр"), entries: &[uniform_entry(0, both)] });
        let material_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("материал"),
            entries: &[uniform_entry(0, both), texture_entry(1), texture_entry(2), texture_entry(3), sampler_entry(4), sampler_entry(5)],
        });

        let new_globals = || globals_buffer(device, &globals_layout);
        let (globals_buffer, globals_bind_group) = new_globals();

        let shadow_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("карта теней"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
                    count: None,
                },
                texture_entry(2),
                sampler_entry(3),
            ],
        });
        let shadow_size = if quality.fine_shadow { SHADOW_SIZE * 2 } else { SHADOW_SIZE };
        let shadow_map = shadow_map(device, shadow_size);
        let shadow_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("карта теней"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            compare: Some(wgpu::CompareFunction::LessEqual),
            ..Default::default()
        });

        let mesh_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("модель"),
            bind_group_layouts: &[Some(&globals_layout), Some(&material_layout), Some(&shadow_layout)],
            immediate_size: 0,
        });
        let line_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("линии"),
            bind_group_layouts: &[Some(&globals_layout)],
            immediate_size: 0,
        });

        let mesh_attributes = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x2, 3 => Float32x4, 4 => Float32];
        let mesh_buffers = [Some(wgpu::VertexBufferLayout {
            array_stride: size_of::<MeshVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &mesh_attributes,
        })];
        let line_attributes = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x4];
        let line_buffers = [Some(wgpu::VertexBufferLayout {
            array_stride: size_of::<LineVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &line_attributes,
        })];

        let targets = [Some(wgpu::ColorTargetState {
            format: COLOR_FORMAT,
            blend: Some(wgpu::BlendState::ALPHA_BLENDING),
            write_mask: wgpu::ColorWrites::ALL,
        })];

        struct Spec<'a> {
            label: &'a str,
            layout: &'a wgpu::PipelineLayout,
            vertex: &'a str,
            fragment: &'a str,
            buffers: &'a [Option<wgpu::VertexBufferLayout<'a>>],
            topology: wgpu::PrimitiveTopology,
            cull: Option<wgpu::Face>,
            depth_test: bool,
            /// Сложение цвета вместо смешивания.
            additive: bool,
            /// Второй раз тот же пиксель не красится.
            once: bool,
            /// Глубина пишется поверх любой прежней.
            wipe: bool,
            /// Только рёбра граней.
            hollow: bool,
        }
        let add = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::SrcAlpha,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Add,
        };
        let adding = [Some(wgpu::ColorTargetState {
            format: COLOR_FORMAT,
            blend: Some(wgpu::BlendState { color: add, alpha: add }),
            write_mask: wgpu::ColorWrites::ALL,
        })];
        let pipeline = |spec: Spec| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(spec.label),
                layout: Some(spec.layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some(spec.vertex),
                    compilation_options: Default::default(),
                    buffers: spec.buffers,
                },
                primitive: wgpu::PrimitiveState {
                    topology: spec.topology,
                    // В MMD, как в Direct3D, лицевая сторона обходится по часовой стрелке.
                    front_face: wgpu::FrontFace::Cw,
                    cull_mode: spec.cull,
                    polygon_mode: if spec.hollow { wgpu::PolygonMode::Line } else { wgpu::PolygonMode::Fill },
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH_FORMAT,
                    depth_write_enabled: Some(spec.depth_test),
                    depth_compare: Some(match (spec.depth_test, spec.once) {
                        _ if spec.wipe => wgpu::CompareFunction::Always,
                        (_, true) => wgpu::CompareFunction::Less,
                        (true, _) => wgpu::CompareFunction::LessEqual,
                        _ => wgpu::CompareFunction::Always,
                    }),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: wgpu::MultisampleState { count: samples, ..Default::default() },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(spec.fragment),
                    compilation_options: Default::default(),
                    targets: if spec.additive { &adding } else { &targets },
                }),
                multiview_mask: None,
                cache: None,
            })
        };

        let triangles = wgpu::PrimitiveTopology::TriangleList;
        // Для точек и нормалей буфер вершин читается по записи на точку, а не на угол.
        let normal_buffers = [Some(wgpu::VertexBufferLayout {
            array_stride: size_of::<MeshVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &mesh_attributes,
        })];
        let surface = |depth_test, additive, hollow| {
            let mesh = |label, vertex, buffers, topology, cull| {
                pipeline(Spec {
                    label,
                    layout: &mesh_layout,
                    vertex,
                    fragment: "fs_mesh",
                    buffers,
                    topology,
                    cull,
                    depth_test,
                    additive,
                    once: false,
                    wipe: false,
                    hollow,
                })
            };
            Surface {
                cull: mesh("модель", "vs_mesh", &mesh_buffers, triangles, Some(wgpu::Face::Back)),
                back: mesh("модель, обратные стороны", "vs_mesh", &mesh_buffers, triangles, Some(wgpu::Face::Front)),
                double_sided: mesh("модель, обе стороны", "vs_mesh", &mesh_buffers, triangles, None),
                lines: mesh("материал линиями", "vs_mesh", &mesh_buffers, wgpu::PrimitiveTopology::LineList, None),
                points: mesh("материал точками", "vs_dot", &normal_buffers, triangles, None),
            }
        };
        let hollow = device.features().contains(wgpu::Features::POLYGON_MODE_LINE);
        let painted_wires = hollow.then(|| [surface(true, false, true), surface(true, true, true)]);
        let (surface, flat, additive) = (surface(true, false, false), surface(false, false, false), surface(true, true, false));
        let edge = |label, hollow| {
            pipeline(Spec {
                label,
                layout: &mesh_layout,
                vertex: "vs_edge",
                fragment: "fs_edge",
                buffers: &mesh_buffers,
                topology: triangles,
                cull: Some(wgpu::Face::Front),
                depth_test: true,
                additive: false,
                once: false,
                wipe: false,
                hollow,
            })
        };
        let hollow_edge = hollow.then(|| edge("контур рёбрами", true));
        let edge = edge("контур", false);
        let line = |label, depth_test| {
            pipeline(Spec {
                label,
                layout: &line_layout,
                vertex: "vs_line",
                fragment: "fs_line",
                buffers: &line_buffers,
                topology: wgpu::PrimitiveTopology::LineList,
                cull: None,
                depth_test,
                additive: false,
                once: false,
                wipe: false,
                hollow: false,
            })
        };
        let point_attributes = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32, 2 => Float32x4];
        let point_buffers = [Some(wgpu::VertexBufferLayout {
            array_stride: size_of::<PointInstance>() as u64,
            // Одна запись на точку; сама точка — квадрат из двух треугольников.
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &point_attributes,
        })];
        let point = |label, depth_test| {
            pipeline(Spec {
                label,
                layout: &line_layout,
                vertex: "vs_point",
                fragment: "fs_line",
                buffers: &point_buffers,
                topology: triangles,
                cull: None,
                depth_test,
                additive: false,
                once: false,
                wipe: false,
                hollow: false,
            })
        };
        let bone_attributes =
            wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32, 2 => Float32x3, 3 => Float32, 4 => Float32x4, 5 => Float32x4];
        let bone_buffers = [Some(wgpu::VertexBufferLayout {
            array_stride: size_of::<BoneInstance>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &bone_attributes,
        })];
        let bone = |label, vertex, fragment| {
            pipeline(Spec {
                label,
                layout: &line_layout,
                vertex,
                fragment,
                buffers: &bone_buffers,
                topology: triangles,
                cull: None,
                depth_test: false,
                additive: false,
                once: false,
                wipe: false,
                hollow: false,
            })
        };
        let bone_beams = bone("лучи костей", "vs_bone_beam", "fs_bone_beam");
        let bone_icons = bone("значки костей", "vs_bone_icon", "fs_bone_icon");
        let points = point("точки", true);
        let points_overlay = point("точки поверх", false);
        let lines = line("линии", true);
        let lines_overlay = line("линии поверх", false);
        let heat = |label, fragment, cull| {
            pipeline(Spec {
                label,
                layout: &line_layout,
                vertex: "vs_line",
                fragment,
                buffers: &line_buffers,
                topology: triangles,
                cull,
                depth_test: true,
                additive: false,
                once: false,
                wipe: false,
                hollow: false,
            })
        };
        let old_heat = heat("закраска прежнего вида", "fs_line", Some(wgpu::Face::Back));
        let old_uv = heat("закраска развёрткой", "fs_uv", Some(wgpu::Face::Back));
        let heat = heat("закраска весом", "fs_line", None);

        let solid = |label, depth_test| {
            pipeline(Spec {
                label,
                layout: &line_layout,
                vertex: "vs_line",
                fragment: "fs_line",
                buffers: &line_buffers,
                topology: triangles,
                cull: Some(wgpu::Face::Back),
                depth_test,
                additive: false,
                once: false,
                wipe: false,
                hollow: false,
            })
        };
        let (solid, solid_overlay) = (solid("сплошные фигуры", true), solid("сплошные фигуры поверх", false));
        let wipe = pipeline(Spec {
            label: "стереть глубину",
            layout: &line_layout,
            vertex: "vs_far",
            fragment: "fs_far",
            buffers: &[],
            topology: triangles,
            cull: None,
            depth_test: true,
            additive: false,
            once: false,
            wipe: true,
            hollow: false,
        });
        let wire = pipeline(Spec {
            label: "рёбра граней",
            layout: &line_layout,
            vertex: "vs_wire",
            fragment: "fs_line",
            buffers: &mesh_buffers,
            topology: wgpu::PrimitiveTopology::LineList,
            cull: None,
            depth_test: true,
            additive: false,
            once: false,
            wipe: false,
            hollow: false,
        });
        let sides = |label, vertex, fragment| {
            [Some(wgpu::Face::Back), None].map(|cull| {
                pipeline(Spec {
                    label,
                    layout: &line_layout,
                    vertex,
                    fragment,
                    buffers: &mesh_buffers,
                    topology: triangles,
                    cull,
                    depth_test: true,
                    additive: false,
                    once: false,
                    wipe: false,
                    hollow: true,
                })
            })
        };
        let facing_wire = hollow.then(|| sides("рёбра повёрнутых к камере граней", "vs_wire", "fs_line"));
        let hollow_depth = hollow.then(|| sides("глубина рёбер", "vs_flat", "fs_nothing"));
        let normals = pipeline(Spec {
            label: "нормали",
            layout: &line_layout,
            vertex: "vs_normal",
            fragment: "fs_line",
            buffers: &normal_buffers,
            topology: wgpu::PrimitiveTopology::LineList,
            cull: None,
            depth_test: true,
            additive: false,
            once: false,
            wipe: false,
            hollow: false,
        });
        let picture_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("картинка"),
            entries: &[texture_entry(0), sampler_entry(1)],
        });
        let picture_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("картинка"),
            bind_group_layouts: &[Some(&globals_layout), Some(&picture_layout)],
            immediate_size: 0,
        });
        let picture = pipeline(Spec {
            label: "картинка",
            layout: &picture_pipeline_layout,
            vertex: "vs_picture",
            fragment: "fs_picture",
            buffers: &[],
            topology: triangles,
            cull: None,
            depth_test: false,
            additive: false,
            once: false,
            wipe: false,
            hollow: false,
        });
        // Цвет с нулевой непрозрачностью ничего не меняет, а глубина пишется.
        let depth_only = pipeline(Spec {
            label: "глубина модели",
            layout: &line_layout,
            vertex: "vs_flat",
            fragment: "fs_nothing",
            buffers: &mesh_buffers,
            topology: triangles,
            cull: None,
            depth_test: true,
            additive: false,
            once: false,
            wipe: false,
            hollow: false,
        });
        let floor = pipeline(Spec {
            label: "невидимый пол",
            layout: &line_layout,
            vertex: "vs_line",
            fragment: "fs_line",
            buffers: &line_buffers,
            topology: triangles,
            cull: None,
            depth_test: true,
            additive: false,
            once: false,
            wipe: false,
            hollow: false,
        });
        let floor_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("невидимый пол"),
            contents: bytemuck::cast_slice(&floor_corners()),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let ground = pipeline(Spec {
            label: "тень на полу",
            layout: &line_layout,
            vertex: "vs_ground",
            fragment: "fs_line",
            buffers: &mesh_buffers,
            topology: triangles,
            cull: None,
            depth_test: false,
            additive: false,
            once: false,
            wipe: false,
            hollow: false,
        });
        let ground_once = pipeline(Spec {
            label: "тень на полу сцены",
            layout: &line_layout,
            vertex: "vs_ground_scene",
            fragment: "fs_ground_once",
            buffers: &mesh_buffers,
            topology: triangles,
            cull: None,
            depth_test: true,
            additive: false,
            once: true,
            wipe: false,
            hollow: false,
        });
        let ground_edge = pipeline(Spec {
            label: "тень контура на полу сцены",
            layout: &mesh_layout,
            vertex: "vs_ground_edge",
            fragment: "fs_ground_once",
            buffers: &mesh_buffers,
            topology: triangles,
            cull: None,
            depth_test: true,
            additive: false,
            once: true,
            wipe: false,
            hollow: false,
        });
        let backdrop = pipeline(Spec {
            label: "картинка позади сцены",
            layout: &picture_pipeline_layout,
            vertex: "vs_backdrop",
            fragment: "fs_backdrop",
            buffers: &[],
            topology: triangles,
            cull: None,
            depth_test: false,
            additive: false,
            once: false,
            wipe: false,
            hollow: false,
        });
        let backdrops = (0..2).map(|_| new_globals()).collect();
        let casting = |vertex, bias| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("карта теней"),
                layout: Some(&line_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some(vertex),
                    compilation_options: Default::default(),
                    buffers: &mesh_buffers,
                },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH_FORMAT,
                    depth_write_enabled: Some(true),
                    depth_compare: Some(wgpu::CompareFunction::LessEqual),
                    stencil: Default::default(),
                    bias,
                }),
                multisample: Default::default(),
                fragment: None,
                multiview_mask: None,
                cache: None,
            })
        };
        // Без отступа поверхность затеняла бы сама себя полосами.
        let shadow = casting("vs_shadow", wgpu::DepthBiasState { constant: 2, slope_scale: 2.0, clamp: 0.0 });
        // У MMD отступа в карте нет: его заменяет вычитание 0,3 при чтении, а с отступом тень выходит слабее.
        let sun_shadow = casting("vs_sun", wgpu::DepthBiasState::default());

        let sampler = |label, mode| {
            device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some(label),
                address_mode_u: mode,
                address_mode_v: mode,
                address_mode_w: mode,
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                mipmap_filter: wgpu::MipmapFilterMode::Linear,
                lod_max_clamp: if quality.mipmaps { 32.0 } else { 0.0 },
                anisotropy_clamp: if quality.mipmaps { 8 } else { 1 },
                ..Default::default()
            })
        };
        let sampler_repeat = sampler("повтор", wgpu::AddressMode::Repeat);
        let sampler_clamp = sampler("край", wgpu::AddressMode::ClampToEdge);

        let white = upload_texture(device, queue, 1, 1, &[vec![255u8; 4]]);
        let shadow_bind_group = shadow_group(device, &shadow_layout, &shadow_map, &shadow_sampler, &white, &sampler_clamp);
        let floor_shadow_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("тень на полу"),
            bind_group_layouts: &[Some(&globals_layout), None, Some(&shadow_layout)],
            immediate_size: 0,
        });
        let shadow_map_shown = |label, vertex, topology| {
            pipeline(Spec {
                label,
                layout: &floor_shadow_layout,
                vertex,
                fragment: "fs_shadow_map",
                buffers: &[],
                topology,
                cull: None,
                depth_test: false,
                additive: false,
                once: false,
                wipe: false,
                hollow: false,
            })
        };
        let soft = soft::Soft::new(
            device,
            soft::Parts {
                shader: &shader,
                mesh: &mesh_layout,
                line: &line_layout,
                picture: &picture_pipeline_layout,
                buffers: &mesh_buffers,
                floor: pipeline(Spec {
                    label: "тень на полу из карты теней",
                    layout: &floor_shadow_layout,
                    vertex: "vs_floor_shadow",
                    fragment: "fs_floor_shadow",
                    buffers: &[],
                    topology: triangles,
                    cull: None,
                    depth_test: true,
                    additive: false,
                    once: false,
                    wipe: false,
                    hollow: false,
                }),
                map: [
                    shadow_map_shown("карта теней на экране", "vs_shadow_map", triangles),
                    shadow_map_shown("карта теней на экране, рёбра", "vs_shadow_map_wire", wgpu::PrimitiveTopology::LineList),
                ],
            },
        );
        let grid = Lines::new(device, &grid_lines());
        let old_grids = [Plane::Floor, Plane::Side, Plane::Front].map(|plane| Lines::new(device, &classic::grid(plane, 5.0)));

        Self {
            globals_buffer,
            globals_bind_group,
            globals_layout,
            material_layout,
            surface,
            flat,
            additive,
            painted_wires,
            facing_wire,
            hollow_depth,
            edge,
            hollow_edge,
            lines,
            lines_overlay,
            heat,
            old_heat,
            old_uv,
            points,
            points_overlay,
            bone_beams,
            bone_icons,
            wire,
            normals,
            ground,
            ground_once,
            ground_edge,
            backdrop,
            backdrops,
            shadow,
            sun_shadow,
            picture,
            picture_layout,
            depth_only,
            floor,
            floor_buffer,
            shadow_map,
            shadow_size,
            shadow_layout,
            shadow_sampler,
            peek: Default::default(),
            soft,
            shadow_bind_group,
            sampler_repeat,
            sampler_clamp,
            white,
            grid,
            old_grids,
            wipe,
            solid,
            solid_overlay,
        }
    }

    /// Подготовить картинку к показу через `FrameSettings::picture`.
    pub fn picture(&self, device: &wgpu::Device, view: &wgpu::TextureView) -> Picture {
        Picture(device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("картинка"),
            layout: &self.picture_layout,
            entries: &[
                texture_entry(0, view),
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.sampler_clamp) },
            ],
        }))
    }

    /// Перенести подготовленную модель в видеопамять.
    pub fn upload(&self, device: &wgpu::Device, queue: &wgpu::Queue, model: &PreparedModel) -> ModelGpu {
        self.upload_sized(device, queue, model, u32::MAX)
    }

    /// То же, но картинки не крупнее `side`: для модели, которую рисует кто-то другой.
    pub fn upload_sized(&self, device: &wgpu::Device, queue: &wgpu::Queue, model: &PreparedModel, side: u32) -> ModelGpu {
        let vertex_buffer = mesh_buffer(
            device,
            "вершины",
            bytemuck::cast_slice(&model.vertices),
            wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        );
        let index_buffer = mesh_buffer(device, "грани", bytemuck::cast_slice(&model.indices), wgpu::BufferUsages::INDEX);

        let textures: HashMap<TextureKey, Option<wgpu::TextureView>> = model
            .textures
            .iter()
            .map(|(key, image)| {
                let view = image.as_ref().map(|t| {
                    let skip = level_within(t.width, t.height, t.mips.len(), side);
                    upload_texture(device, queue, (t.width >> skip).max(1), (t.height >> skip).max(1), &t.mips[skip..])
                });
                (*key, view)
            })
            .collect();
        let materials = self.build_materials(device, &model.materials, &textures);

        ModelGpu {
            vertex_buffer,
            vertex_count: model.vertices.len(),
            index_buffer,
            mask: None,
            wire: None,
            wire_parts: Vec::new(),
            materials,
            textures,
            bones: Bones::new(device, model.bones.clone()),
            bodies: Lines::new(device, &model.body_lines),
            joints: Lines::new(device, &model.joint_lines),
            highlight: Lines::default(),
            heat: Lines::default(),
            old: Old::default(),
            dots: Points::default(),
            marks: Points::default(),
            bounds: model.bounds,
            around: model.spheres.iter().flatten().copied().collect(),
            spheres: model.spheres.clone(),
        }
    }

    /// Оставить от картинок модели только уровни не крупнее `side`: остальное место в видеопамяти освободится.
    pub fn lighten(&self, device: &wgpu::Device, queue: &wgpu::Queue, model: &mut ModelGpu, materials: &[MaterialDesc], side: u32) {
        let mut encoder = device.create_command_encoder(&Default::default());
        for (key, view) in &mut model.textures {
            let Some(view) = view.as_mut().filter(|_| !matches!(key, TextureKey::Given(_))) else { continue };
            let old = view.texture().clone();
            let levels = old.mip_level_count();
            let skip = level_within(old.width(), old.height(), levels as usize, side) as u32;
            if skip == 0 {
                continue;
            }
            let sized = |level: u32| wgpu::Extent3d {
                width: (old.width() >> level).max(1),
                height: (old.height() >> level).max(1),
                depth_or_array_layers: 1,
            };
            let new = empty_texture(device, sized(skip), (levels - skip) as usize);
            for level in skip..levels {
                let at = |texture, mip_level| wgpu::TexelCopyTextureInfo {
                    texture,
                    mip_level,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                };
                encoder.copy_texture_to_texture(at(&old, level), at(&new, level - skip), sized(level));
            }
            *view = new.create_view(&wgpu::TextureViewDescriptor::default());
        }
        queue.submit([encoder.finish()]);
        self.set_materials(device, model, materials);
    }

    /// Второй показ той же модели: сетка своя, а картинки общие — с диска ничего не читается.
    pub fn twin(&self, device: &wgpu::Device, source: &ModelGpu, pmx: &Pmx) -> ModelGpu {
        let mut twin = ModelGpu {
            vertex_buffer: source.vertex_buffer.clone(),
            vertex_count: 0,
            index_buffer: source.index_buffer.clone(),
            mask: None,
            wire: None,
            wire_parts: Vec::new(),
            materials: self.build_materials(device, &describe_materials(pmx), &source.textures),
            textures: source.textures.clone(),
            bones: Bones::new(device, Vec::new()),
            bodies: Lines::default(),
            joints: Lines::default(),
            highlight: Lines::default(),
            heat: Lines::default(),
            old: Old::default(),
            dots: Points::default(),
            marks: Points::default(),
            bounds: source.bounds,
            spheres: Vec::new(),
            around: Vec::new(),
        };
        self.sync_geometry(device, &mut twin, pmx);
        self.sync_physics(device, &mut twin, pmx);
        twin
    }

    /// Перенести в видеопамять отдельную модель.
    pub fn guest(&self, device: &wgpu::Device, queue: &wgpu::Queue, model: &PreparedModel) -> Guest {
        let (globals, bind_group) = globals_buffer(device, &self.globals_layout);
        Guest { model: self.upload(device, queue, model), globals, bind_group }
    }

    /// Дать модели готовую картинку RGBA8 под номером `number`: материал берёт
    /// её по ключу `TextureKey::Given`. Материалы надо обновить через `set_materials`.
    pub fn give_texture(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        model: &mut ModelGpu,
        number: usize,
        (width, height): (u32, u32),
        pixels: &[u8],
    ) {
        let whole = width > 0 && height > 0 && pixels.len() == width as usize * height as usize * 4;
        let view = whole.then(|| upload_texture(device, queue, width, height, &[pixels]));
        model.textures.insert(TextureKey::Given(number), view);
    }

    /// То же, но картинка уже в видеопамяти; `None` убирает её.
    pub fn give_view(&self, model: &mut ModelGpu, number: usize, view: Option<wgpu::TextureView>) {
        model.textures.insert(TextureKey::Given(number), view);
    }

    /// Заменить описания материалов. Берутся только уже загруженные картинки.
    pub fn set_materials(&self, device: &wgpu::Device, model: &mut ModelGpu, materials: &[MaterialDesc]) {
        model.materials = self.build_materials(device, materials, &model.textures);
    }

    fn build_materials(
        &self,
        device: &wgpu::Device,
        materials: &[MaterialDesc],
        textures: &HashMap<TextureKey, Option<wgpu::TextureView>>,
    ) -> Vec<MaterialGpu> {
        // Текстура, которую не удалось загрузить, для материала просто отсутствует.
        let find = |key: Option<TextureKey>| key.and_then(|k| textures.get(&k)).and_then(Option::as_ref);
        materials
            .iter()
            .map(|m| {
                let (texture, sphere, toon) = (find(m.texture), find(m.sphere), find(m.toon));
                let sphere_mode = if sphere.is_some() { m.sphere_mode } else { 0 };
                let uniform = MaterialUniform {
                    diffuse: m.diffuse,
                    specular: [m.specular[0], m.specular[1], m.specular[2], m.specular_power],
                    ambient: [m.ambient[0], m.ambient[1], m.ambient[2], f32::from(u8::from(m.receive_shadow))],
                    edge_color: m.edge_color,
                    params: [m.edge_size, sphere_mode as f32, texture.is_some() as u32 as f32, toon.is_some() as u32 as f32],
                    tints: m.tints,
                    more: [f32::from(u8::from(m.vertex_color)), f32::from(u8::from(m.accessory)), f32::from(u8::from(m.shaded)), 0.0],
                };
                let uniform_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("материал"),
                    contents: bytemuck::bytes_of(&uniform),
                    usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                });
                let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("материал"),
                    layout: &self.material_layout,
                    entries: &[
                        wgpu::BindGroupEntry { binding: 0, resource: uniform_buffer.as_entire_binding() },
                        texture_entry(1, texture.unwrap_or(&self.white)),
                        texture_entry(2, sphere.unwrap_or(&self.white)),
                        texture_entry(3, toon.unwrap_or(&self.white)),
                        wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::Sampler(&self.sampler_repeat) },
                        wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::Sampler(&self.sampler_clamp) },
                    ],
                });
                MaterialGpu {
                    bind_group,
                    uniform: uniform_buffer,
                    params: uniform.params,
                    index_start: m.index_start,
                    index_count: m.index_count,
                    double_sided: m.double_sided,
                    strokes: match &m.strokes {
                        Strokes::Faces => StrokesGpu::Faces,
                        Strokes::Lines(edges) => {
                            let buffer = mesh_buffer(device, "линии материала", bytemuck::cast_slice(edges), wgpu::BufferUsages::INDEX);
                            StrokesGpu::Lines(buffer, edges.len() as u32 * 2)
                        }
                        Strokes::Points(runs) => StrokesGpu::Points(runs.clone()),
                    },
                    edge: AtomicBool::new(m.edge && m.edge_size > 0.0),
                    ground_shadow: m.ground_shadow,
                    cast_shadow: m.cast_shadow,
                    seen: AtomicBool::new(m.diffuse[3] > 0.0),
                }
            })
            .collect()
    }

    /// Пересобрать вершины и грани после изменения геометрии. Картинки не
    /// перечитываются; материалы после этого надо обновить через `sync_materials`.
    pub fn sync_geometry(&self, device: &wgpu::Device, model: &mut ModelGpu, pmx: &Pmx) {
        let (vertices, indices) = geometry(pmx);
        model.bounds = bounds(pmx, &indices);
        model.spheres = bone_spheres(pmx);
        model.follow(pmx, None);
        model.vertex_buffer =
            mesh_buffer(device, "вершины", bytemuck::cast_slice(&vertices), wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST);
        model.vertex_count = vertices.len();
        model.index_buffer = mesh_buffer(device, "грани", bytemuck::cast_slice(&indices), wgpu::BufferUsages::INDEX);
        // Скрытые грани и рёбра относились к прежней сетке.
        model.mask = None;
        model.wire = None;
        model.wire_parts.clear();
    }

    /// Не рисовать грани, отмеченные в `hidden` (по номеру грани). Без
    /// отмеченных граней модель рисуется целиком.
    pub fn set_mask(&self, device: &wgpu::Device, model: &mut ModelGpu, pmx: &Pmx, hidden: &[bool]) {
        if !hidden.contains(&true) {
            model.mask = None;
            return;
        }
        let (kept, ranges) = crate::visible_faces(pmx, hidden);
        let buffer = mesh_buffer(device, "видимые грани", bytemuck::cast_slice(&kept), wgpu::BufferUsages::INDEX);
        model.mask = Some(Mask { buffer, ranges });
    }

    /// Задать рёбра для `FrameSettings::show_wire`: пары номеров вершин.
    /// Рёбра с номером, которого в модели нет, пропускаются.
    pub fn set_wire(&self, device: &wgpu::Device, model: &mut ModelGpu, edges: &[[u32; 2]]) {
        let known: Vec<[u32; 2]> = edges.iter().copied().filter(|e| e.iter().all(|v| (*v as usize) < model.vertex_count)).collect();
        let buffer = || mesh_buffer(device, "рёбра граней", bytemuck::cast_slice(&known), wgpu::BufferUsages::INDEX);
        model.wire = (!known.is_empty()).then(|| (buffer(), known.len() as u32 * 2));
    }

    /// То же для `Classic::colored_wire`: рёбра каждого материала отдельно.
    pub fn set_material_wire(&self, device: &wgpu::Device, model: &mut ModelGpu, edges: &[Vec<[u32; 2]>]) {
        let known = |e: &&[u32; 2]| e.iter().all(|v| (*v as usize) < model.vertex_count);
        let mut at = 0;
        let (mut all, mut parts) = (Vec::new(), Vec::new());
        for own in edges {
            all.extend(own.iter().filter(known).copied());
            let end = all.len() as u32 * 2;
            parts.push(at..end);
            at = end;
        }
        self.set_wire(device, model, &all);
        model.wire_parts = parts;
    }

    /// Привести материалы в видеопамяти в соответствие с моделью после правки.
    /// Геометрия не трогается; с диска читаются только картинки, которых ещё
    /// не было. Возвращает сообщения о картинках, которые загрузить не удалось.
    pub fn sync_materials(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        model: &mut ModelGpu,
        pmx: &Pmx,
        base_dir: &Path,
        options: &PrepareOptions,
    ) -> Vec<String> {
        let materials = describe_materials(pmx);
        let mut problems = Vec::new();
        for key in materials.iter().flat_map(MaterialDesc::texture_keys) {
            model.textures.entry(key).or_insert_with(|| match load_texture(pmx, base_dir, options, key) {
                Ok(image) => Some(upload_texture(device, queue, image.width, image.height, &image.mips)),
                Err(message) => {
                    problems.push(message);
                    None
                }
            });
        }
        model.materials = self.build_materials(device, &materials, &model.textures);
        problems
    }

    /// Модель загружал другой отрисовщик: материалам нужны способы чтения текстур этого.
    pub fn adopt(&self, device: &wgpu::Device, model: &mut ModelGpu, pmx: &Pmx) {
        model.materials = self.build_materials(device, &describe_materials(pmx), &model.textures);
    }

    /// Забыть загруженные картинки: нужно, когда изменилась сама таблица
    /// текстур и прежние номера больше не значат прежние файлы.
    pub fn forget_textures(&self, model: &mut ModelGpu) {
        model.textures.clear();
    }

    /// Записать вершины в позе поверх исходных. Число вершин должно
    /// совпадать с числом вершин модели; иначе запись не выполняется.
    pub fn write_vertices(&self, queue: &wgpu::Queue, model: &ModelGpu, vertices: &[MeshVertex]) -> bool {
        if vertices.len() != model.vertex_count || vertices.is_empty() {
            return false;
        }
        queue.write_buffer(&model.vertex_buffer, 0, bytemuck::cast_slice(vertices));
        true
    }

    /// Записать цвета материалов, изменённые морфами. Текстуры и порядок
    /// материалов при этом не меняются.
    pub fn write_material_colors(&self, queue: &wgpu::Queue, model: &ModelGpu, materials: &[MaterialDesc]) {
        for (gpu, m) in model.materials.iter().zip(materials) {
            gpu.seen.store(m.diffuse[3] > 0.0, Relaxed);
            gpu.edge.store(m.edge && m.edge_size > 0.0, Relaxed);
            let uniform = MaterialUniform {
                diffuse: m.diffuse,
                specular: [m.specular[0], m.specular[1], m.specular[2], m.specular_power],
                ambient: [m.ambient[0], m.ambient[1], m.ambient[2], f32::from(u8::from(m.receive_shadow))],
                edge_color: m.edge_color,
                params: [m.edge_size, gpu.params[1], gpu.params[2], gpu.params[3]],
                tints: m.tints,
                more: [f32::from(u8::from(m.vertex_color)), f32::from(u8::from(m.accessory)), f32::from(u8::from(m.shaded)), 0.0],
            };
            queue.write_buffer(&gpu.uniform, 0, bytemuck::bytes_of(&uniform));
        }
    }

    /// Показать такие кости. Если они те же, что и были, видеопамять не трогается.
    pub fn set_bones(&self, device: &wgpu::Device, model: &mut ModelGpu, handles: &[BoneHandle]) {
        let list: Vec<BoneInstance> = handles.iter().map(BoneInstance::from).collect();
        if list != model.bones.list {
            model.bones = Bones::new(device, list);
        }
    }

    /// Задать точки вершин: `dots` — все вершины, `marks` — выбранные.
    pub fn set_points(&self, device: &wgpu::Device, model: &mut ModelGpu, dots: &[PointInstance], marks: &[PointInstance]) {
        model.dots = Points::new(device, dots);
        model.marks = Points::new(device, marks);
    }

    /// Шаг сетки прежнего вида.
    pub fn set_grid_step(&mut self, device: &wgpu::Device, step: f32) {
        self.old_grids = [Plane::Floor, Plane::Side, Plane::Front].map(|plane| Lines::new(device, &classic::grid(plane, step)));
    }

    /// Перестроить показ тел и соединений после их правки.
    pub fn sync_physics(&self, device: &wgpu::Device, model: &mut ModelGpu, pmx: &Pmx) {
        model.bodies = Lines::new(device, &shapes::all_bodies(pmx));
        model.joints = Lines::new(device, &shapes::all_joints(pmx));
    }

    /// Задать графику в стиле PMX Editor: тела и соединения, выбранные грани, нормали выбранных вершин.
    pub fn set_classic(&self, device: &wgpu::Device, model: &mut ModelGpu, shapes: &Shapes, faces: &[LineVertex]) {
        let lines = |list| Lines::new(device, list);
        model.old = Old {
            wires: lines(&shapes.wires),
            chosen: lines(&shapes.chosen),
            axes: lines(&shapes.axes),
            solids: lines(&shapes.solids),
            boxes: lines(&shapes.boxes),
            edges: lines(&shapes.edges),
            faces: lines(faces),
            solid_ends: shapes.solid_ends.clone(),
            joint_ends: shapes.joint_ends.clone(),
            normals: std::mem::take(&mut model.old.normals),
            handle: std::mem::take(&mut model.old.handle),
            volumes: std::mem::take(&mut model.old.volumes),
        };
    }

    /// Задать анкеры: объёмы, их каркасы и точки.
    pub fn set_volumes(&self, device: &wgpu::Device, model: &mut ModelGpu, volumes: &Volumes) {
        let lines = |list| Lines::new(device, list);
        model.old.volumes = (lines(&volumes.solids), lines(&volumes.lines), Points::new(device, &volumes.points));
    }

    /// Нормали вершин прежнего вида: по две точки на отрезок.
    pub fn set_normal_lines(&self, device: &wgpu::Device, model: &mut ModelGpu, lines: &[LineVertex]) {
        model.old.normals = Lines::new(device, lines);
    }

    /// Ручка поверх всего: отрезки и грани в порядке рисования.
    pub fn set_handle(&self, device: &wgpu::Device, model: &mut ModelGpu, parts: [Vec<LineVertex>; 2]) {
        model.old.handle = parts.map(|part| Lines::new(device, &part));
    }

    /// Задать закраску поверхности: по три вершины на треугольник.
    pub fn set_heat(&self, device: &wgpu::Device, model: &mut ModelGpu, triangles: &[LineVertex]) {
        model.heat = Lines::new(device, triangles);
    }

    /// Задать линии выделения (пустой список убирает выделение).
    pub fn set_highlight(&self, device: &wgpu::Device, model: &mut ModelGpu, lines: &[LineVertex]) {
        model.highlight = Lines::new(device, lines);
    }

    /// Нарисовать кадр в `target`.
    pub fn render(
        &self,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target: &RenderTarget,
        camera: &Camera,
        model: Option<&ModelGpu>,
        settings: &FrameSettings,
    ) {
        let globals = frame_globals(target, camera, model, settings);
        queue.write_buffer(&self.globals_buffer, 0, bytemuck::bytes_of(&globals));
        self.render_scene(encoder, target, camera, model, settings);
        self.render_guests(queue, encoder, target, camera, &globals, settings);
    }

    /// Отдельные модели рисуются после сцены: сначала те, что без глубины, затем обычные, затем те, что поверх всего.
    fn render_guests(
        &self,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target: &RenderTarget,
        camera: &Camera,
        globals: &Globals,
        settings: &FrameSettings,
    ) {
        let layer = |layer| settings.guests.iter().filter(move |g| g.layer == layer);
        for view in settings.guests {
            let back = view.world.inverse();
            // Размер модели не должен менять ни света, ни отражения: в повороте остаются только направления.
            let turn = Mat4::from_cols_array(&std::array::from_fn(|i| {
                let column = view.world.col(i / 4).truncate();
                if i < 12 { column.normalize_or_zero().extend(0.0)[i % 4] } else { Vec3::ZERO.extend(1.0)[i % 4] }
            }));
            let light = back.transform_vector3(Vec3::from_slice(&globals.light_dir)).normalize_or(Vec3::NEG_Y);
            let [edge_width, edge_height, edge, _] = globals.viewport;
            let own = Globals {
                view_proj: (Mat4::from_cols_array_2d(&globals.view_proj) * view.world).to_cols_array_2d(),
                view: (Mat4::from_cols_array_2d(&globals.view) * turn).to_cols_array_2d(),
                light_dir: light.extend(0.0).into(),
                camera_pos: back.transform_point3(camera.eye()).extend(1.0).into(),
                viewport: [edge_width, edge_height, edge, if view.lit { 0.0 } else { FLAT_COLOR }],
                extra: [0.0; 4],
                shade: [0.0; 4],
                ..*globals
            };
            queue.write_buffer(&view.guest.globals, 0, bytemuck::bytes_of(&own));
        }

        let scene: Vec<&GuestView> = layer(Layer::Flat).chain(layer(Layer::Scene)).collect();
        // Каждой модели «поверх всего» — чистая глубина.
        let passes = [(false, scene)].into_iter().chain(layer(Layer::Top).map(|g| (true, vec![g])));
        for (clear, guests) in passes.filter(|(_, guests)| !guests.is_empty()) {
            let depth = if clear { wgpu::LoadOp::Clear(1.0) } else { wgpu::LoadOp::Load };
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("отдельные модели"),
                color_attachments: &[Some(target.attachment(wgpu::LoadOp::Load, wgpu::StoreOp::Store))],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &target.depth_view,
                    depth_ops: Some(wgpu::Operations { load: depth, store: wgpu::StoreOp::Store }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_bind_group(2, &self.shadow_bind_group, &[]);
            for GuestView { guest, layer, world, .. } in guests {
                let model = &guest.model;
                pass.set_bind_group(0, &guest.bind_group, &[]);
                pass.set_vertex_buffer(0, model.vertex_buffer.slice(..));
                pass.set_index_buffer(model.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                // Зеркальная матрица выворачивает грани: лицевой становится обратная сторона.
                let (flat, mirrored) = (*layer == Layer::Flat, world.determinant() < 0.0);
                for m in model.materials.iter().filter(|m| m.index_count > 0) {
                    let surface = if flat { &self.flat } else { &self.surface };
                    surface.draw(&mut pass, model, m, m.index_start..m.index_start + m.index_count, mirrored);
                }
                // Без глубины контур закрыл бы саму модель.
                pass.set_pipeline(&self.edge);
                for m in model.materials.iter().filter(|m| !flat && m.edge.load(Relaxed) && m.index_count > 0) {
                    pass.set_bind_group(1, &m.bind_group, &[]);
                    pass.draw_indexed(m.index_start..m.index_start + m.index_count, 0, 0..1);
                }
            }
        }
    }

    fn render_scene(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        target: &RenderTarget,
        camera: &Camera,
        model: Option<&ModelGpu>,
        settings: &FrameSettings,
    ) {
        let light = settings.light_direction.normalize_or(Vec3::NEG_Y);
        let shadowed = settings.self_shadow && settings.shading == Shading::Mmd;
        let visible = |i: usize| !settings.hidden_materials.get(i).copied().unwrap_or(false);
        // Что рисовать у каждого материала: всё или только не скрытые грани.
        let parts: Vec<(usize, &MaterialGpu, std::ops::Range<u32>)> = model
            .iter()
            .flat_map(|model| {
                model.materials.iter().enumerate().map(|(i, m)| {
                    let whole = m.index_start..m.index_start + m.index_count;
                    (i, m, model.mask.as_ref().map_or(whole, |mask| mask.ranges.get(i).cloned().unwrap_or(0..0)))
                })
            })
            .filter(|(i, _, range)| !range.is_empty() && visible(*i))
            .collect();
        let bind_mesh = |pass: &mut wgpu::RenderPass<'_>, model: &ModelGpu| {
            pass.set_vertex_buffer(0, model.vertex_buffer.slice(..));
            pass.set_index_buffer(model.faces().slice(..), wgpu::IndexFormat::Uint32);
        };

        // Тень прежнего редактора ложится иначе: через картинку «где тень».
        let own_look = settings.classic.and_then(|c| c.shadow);
        let map_shown = settings.classic.filter(|c| c.shadow_map && own_look.is_some() && model.is_some() && target.mask.is_some());
        let group = match (own_look, model) {
            (Some(look), Some(model)) if shadowed || settings.ground_shadow || map_shown.is_some() => {
                self.mark_shadow(encoder, target, model, &parts, &look, shadowed)
            }
            _ => None,
        };
        let shadowed = shadowed && own_look.is_none();
        if let Some(model) = model.filter(|_| shadowed) {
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
            bind_mesh(&mut pass, model);
            for (_, _, range) in parts.iter().filter(|(_, m, _)| m.cast_shadow && m.seen.load(Relaxed)) {
                pass.draw_indexed(range.clone(), 0, 0..1);
            }
        }

        let [r, g, b] = settings.background.map(f64::from);
        let a = if settings.transparent { 0.0 } else { 1.0 };
        // Глубина и точки сглаживания нужны дальше, только если есть отдельные модели.
        let store = if settings.guests.is_empty() { wgpu::StoreOp::Discard } else { wgpu::StoreOp::Store };
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("кадр"),
            color_attachments: &[Some(target.attachment(wgpu::LoadOp::Clear(wgpu::Color { r, g, b, a }), store))],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &target.depth_view,
                depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_bind_group(0, &self.globals_bind_group, &[]);

        if let Some(Picture(group)) = settings.picture {
            pass.set_pipeline(&self.picture);
            pass.set_bind_group(1, group, &[]);
            pass.draw(0..3, 0..1);
            if let Some(model) = model {
                bind_mesh(&mut pass, model);
                let hollow = self.hollow_depth.as_ref().filter(|_| settings.classic.is_some_and(|c| c.colored_wire));
                for (_, m, range) in &parts {
                    pass.set_pipeline(hollow.map_or(&self.depth_only, |sides| &sides[usize::from(m.double_sided)]));
                    pass.draw_indexed(range.clone(), 0, 0..1);
                }
            }
        }

        // Тень лежит под всем остальным; из-под пола её не видно.
        let own_surface = settings.picture.is_none();
        if let Some(model) =
            model.filter(|_| own_surface && settings.ground_shadow && light.y < -0.05 && own_look.is_none() && camera.eye().y > 0.0)
        {
            pass.set_pipeline(&self.ground);
            bind_mesh(&mut pass, model);
            for (_, _, range) in parts.iter().filter(|(_, m, _)| m.ground_shadow && m.seen.load(Relaxed)) {
                pass.draw_indexed(range.clone(), 0, 0..1);
            }
        }

        if own_look.is_some() && model.is_some() && target.mask.is_some() && settings.ground_shadow && own_surface {
            pass.set_pipeline(&self.soft.floor);
            pass.set_bind_group(2, &self.shadow_bind_group, &[]);
            pass.draw(0..6, 0..1);
        }

        if settings.show_grid {
            let behind = settings.classic.is_some_and(|c| c.grid_behind);
            pass.set_pipeline(if behind { &self.lines_overlay } else { &self.lines });
            settings.classic.map_or(&self.grid, |c| &self.old_grids[c.plane as usize]).draw(&mut pass);
        }

        if let Some(classic) = map_shown.filter(|_| own_surface) {
            let wire = classic.colored_wire || (settings.hide_surface && !settings.show_heat);
            pass.set_pipeline(&self.soft.map[usize::from(wire)]);
            pass.set_bind_group(2, &self.shadow_bind_group, &[]);
            pass.draw(0..if wire { 10 } else { 6 }, 0..1);
        }

        let Some(model) = model else { return };

        // Материалы рисуются в порядке списка, с записью глубины и смешиванием
        // по прозрачности — так же, как это делает MMD.
        bind_mesh(&mut pass, model);
        pass.set_bind_group(2, group.unwrap_or(&self.shadow_bind_group), &[]);
        // Цветная сетка — та же поверхность, но без заливки: изнанка видна только у двусторонних материалов.
        let colored_wire = own_surface && settings.classic.is_some_and(|c| c.colored_wire);
        let painted = self.painted_wires.as_ref().filter(|_| colored_wire).map(|wires| &wires[0]);
        let filled = (own_surface && !settings.hide_surface).then_some(&self.surface);
        for (surface, (_, m, range)) in painted.or(filled).into_iter().flat_map(|surface| parts.iter().map(move |part| (surface, part))) {
            if settings.classic.is_some() && m.double_sided && matches!(m.strokes, StrokesGpu::Faces) {
                pass.set_bind_group(1, &m.bind_group, &[]);
                for side in [&surface.cull, &surface.back] {
                    pass.set_pipeline(side);
                    pass.draw_indexed(range.clone(), 0, 0..1);
                }
                continue;
            }
            // Линии и точки сеткой не становятся.
            let surface = if matches!(m.strokes, StrokesGpu::Faces) { surface } else { &self.surface };
            surface.draw(&mut pass, model, m, range.clone(), false);
        }

        if colored_wire
            && painted.is_none()
            && let Some((buffer, _)) = &model.wire
        {
            pass.set_pipeline(&self.surface.lines);
            pass.set_index_buffer(buffer.slice(..), wgpu::IndexFormat::Uint32);
            for (i, m, _) in &parts {
                if let Some(own) = model.wire_parts.get(*i).filter(|own| !own.is_empty()) {
                    pass.set_bind_group(1, &m.bind_group, &[]);
                    pass.draw_indexed(own.clone(), 0, 0..1);
                }
            }
            pass.set_index_buffer(model.faces().slice(..), wgpu::IndexFormat::Uint32);
        }

        if settings.show_heat
            && let Some(buffer) = &model.heat.buffer
        {
            pass.set_pipeline(match settings.classic {
                Some(c) if c.uv => &self.old_uv,
                Some(_) => &self.old_heat,
                None => &self.heat,
            });
            pass.set_vertex_buffer(0, buffer.slice(..));
            pass.draw(0..model.heat.count, 0..1);
            pass.set_vertex_buffer(0, model.vertex_buffer.slice(..));
        }

        // PMX Editor обводит и раскраски вместо поверхности, а цветную сетку — такими же рёбрами.
        let edge = match settings.classic {
            Some(c) if c.colored_wire => self.hollow_edge.as_ref(),
            Some(_) => Some(&self.edge),
            None => (!settings.hide_surface).then_some(&self.edge),
        };
        if let Some(edge) = edge.filter(|_| own_surface && settings.show_edges && settings.shading == Shading::Mmd) {
            pass.set_pipeline(edge);
            for (_, m, range) in parts.iter().filter(|(_, m, _)| m.edge.load(Relaxed)) {
                pass.set_bind_group(1, &m.bind_group, &[]);
                pass.draw_indexed(range.clone(), 0, 0..1);
            }
        }

        if let Some(sides) = self.facing_wire.as_ref().filter(|_| settings.show_wire && settings.classic.is_some_and(|c| c.facing_wire)) {
            for (_, m, range) in &parts {
                match &m.strokes {
                    StrokesGpu::Faces => {
                        pass.set_pipeline(&sides[usize::from(m.double_sided)]);
                        pass.draw_indexed(range.clone(), 0, 0..1);
                    }
                    StrokesGpu::Lines(buffer, count) => {
                        pass.set_pipeline(&self.wire);
                        pass.set_index_buffer(buffer.slice(..), wgpu::IndexFormat::Uint32);
                        pass.draw_indexed(0..*count, 0, 0..1);
                        pass.set_index_buffer(model.faces().slice(..), wgpu::IndexFormat::Uint32);
                    }
                    StrokesGpu::Points(_) => {}
                }
            }
        } else if settings.show_wire
            && let Some((buffer, count)) = &model.wire
        {
            pass.set_pipeline(&self.wire);
            pass.set_index_buffer(buffer.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..*count, 0, 0..1);
        }

        if let Some(classic) = settings.classic {
            return self.render_classic(&mut pass, model, settings, classic);
        }

        if settings.normal_length > 0.0 && model.vertex_count > 0 {
            pass.set_pipeline(&self.normals);
            pass.draw(0..2, 0..model.vertex_count as u32);
        }

        if settings.show_points
            && let Some(buffer) = &model.dots.buffer
        {
            pass.set_pipeline(&self.points);
            pass.set_vertex_buffer(0, buffer.slice(..));
            pass.draw(0..6, 0..model.dots.count);
        }

        // Служебные линии рисуются поверх модели, без проверки глубины.
        let overlays = [(settings.show_bodies, &model.bodies), (settings.show_joints, &model.joints), (true, &model.highlight)];
        if settings.show_bones
            && let Some(buffer) = &model.bones.buffer
        {
            pass.set_vertex_buffer(0, buffer.slice(..));
            for part in [&self.bone_beams, &self.bone_icons] {
                pass.set_pipeline(part);
                pass.draw(0..6, 0..model.bones.list.len() as u32);
            }
        }
        pass.set_pipeline(&self.lines_overlay);
        for (shown, lines) in overlays {
            if let (true, Some(buffer)) = (shown, &lines.buffer) {
                pass.set_vertex_buffer(0, buffer.slice(..));
                pass.draw(0..lines.count, 0..1);
            }
        }

        // Выбранные вершины видны и сквозь модель.
        if settings.show_points
            && let Some(buffer) = &model.marks.buffer
        {
            pass.set_pipeline(&self.points_overlay);
            pass.set_vertex_buffer(0, buffer.slice(..));
            pass.draw(0..6, 0..model.marks.count);
        }
    }
}

impl Renderer {
    /// Тела, соединения, анкеры, кости, грани и точки в порядке PMX Editor: всё это лежит поверх модели.
    fn render_classic(&self, pass: &mut wgpu::RenderPass<'_>, model: &ModelGpu, settings: &FrameSettings, classic: Classic) {
        let old = &model.old;
        let wipe = |pass: &mut wgpu::RenderPass<'_>| {
            pass.set_pipeline(&self.wipe);
            pass.draw(0..3, 0..1);
        };
        if classic.body_solids {
            let mut from = 0;
            for (n, end) in (0..).zip(&old.solid_ends) {
                pass.set_pipeline(&self.solid_overlay);
                old.solids.part(pass, from..*end);
                pass.set_pipeline(&self.lines_overlay);
                old.axes.part(pass, n * 6..n * 6 + 6);
                from = *end;
            }
            pass.set_pipeline(&self.solid_overlay);
            old.solids.part(pass, from..old.solids.count);
        }
        pass.set_pipeline(&self.lines_overlay);
        if classic.body_lines {
            old.wires.draw(pass);
            old.chosen.draw(pass);
        }
        // Выделенные мягкие тела.
        model.highlight.draw(pass);
        if classic.joints && old.boxes.count > 0 {
            wipe(pass);
            let mut from = [0; 2];
            for end in &old.joint_ends {
                pass.set_pipeline(&self.solid);
                old.boxes.part(pass, from[0]..end[0]);
                pass.set_pipeline(&self.lines_overlay);
                old.edges.part(pass, from[1]..end[1]);
                from = *end;
            }
        }
        if classic.volumes {
            let (solids, lines, points) = &old.volumes;
            pass.set_pipeline(&self.solid_overlay);
            solids.draw(pass);
            pass.set_pipeline(&self.lines_overlay);
            lines.draw(pass);
            pass.set_pipeline(&self.points_overlay);
            points.draw(pass);
        }
        if settings.show_bones
            && let Some(buffer) = &model.bones.buffer
        {
            pass.set_vertex_buffer(0, buffer.slice(..));
            for part in [&self.bone_beams, &self.bone_icons] {
                pass.set_pipeline(part);
                pass.draw(0..6, 0..model.bones.list.len() as u32);
            }
        }
        if classic.faces && old.faces.count > 0 {
            wipe(pass);
            pass.set_pipeline(&self.old_heat);
            old.faces.draw(pass);
        }
        pass.set_pipeline(&self.points_overlay);
        model.dots.draw(pass);
        model.marks.draw(pass);
        pass.set_pipeline(&self.lines_overlay);
        old.normals.draw(pass);
        old.handle[0].draw(pass);
        pass.set_pipeline(&self.solid_overlay);
        old.handle[1].draw(pass);
    }
}

/// Буфер вершин или граней. Пустой буфер создать нельзя, поэтому у пустой
/// модели он из нескольких нулевых байт.
fn mesh_buffer(device: &wgpu::Device, label: &str, contents: &[u8], usage: wgpu::BufferUsages) -> wgpu::Buffer {
    let contents = if contents.is_empty() { &[0u8; 64][..] } else { contents };
    device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some(label), contents, usage })
}

fn texture_entry(binding: u32, view: &wgpu::TextureView) -> wgpu::BindGroupEntry<'_> {
    wgpu::BindGroupEntry { binding, resource: wgpu::BindingResource::TextureView(view) }
}

/// Точка вершины на экране: положение, размер в пикселях и цвет.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct PointInstance {
    pub position: [f32; 3],
    pub size: f32,
    pub color: [f32; 4],
}

#[derive(Default)]
struct Points {
    buffer: Option<wgpu::Buffer>,
    count: u32,
}

impl Points {
    fn new(device: &wgpu::Device, points: &[PointInstance]) -> Self {
        let buffer = (!points.is_empty()).then(|| {
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("точки"),
                contents: bytemuck::cast_slice(points),
                usage: wgpu::BufferUsages::VERTEX,
            })
        });
        Self { buffer, count: points.len() as u32 }
    }

    fn draw(&self, pass: &mut wgpu::RenderPass<'_>) {
        if let Some(buffer) = &self.buffer {
            pass.set_vertex_buffer(0, buffer.slice(..));
            pass.draw(0..6, 0..self.count);
        }
    }
}

/// Буфер отрезков в видеопамяти. Пустой набор буфера не имеет.
#[derive(Default)]
struct Lines {
    buffer: Option<wgpu::Buffer>,
    count: u32,
}

impl Lines {
    fn new(device: &wgpu::Device, lines: &[LineVertex]) -> Self {
        let buffer = (!lines.is_empty()).then(|| {
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("линии"),
                contents: bytemuck::cast_slice(lines),
                usage: wgpu::BufferUsages::VERTEX,
            })
        });
        Self { buffer, count: lines.len() as u32 }
    }

    fn draw(&self, pass: &mut wgpu::RenderPass<'_>) {
        self.part(pass, 0..self.count);
    }

    fn part(&self, pass: &mut wgpu::RenderPass<'_>, range: std::ops::Range<u32>) {
        if let Some(buffer) = self.buffer.as_ref().filter(|_| range.start < range.end) {
            pass.set_vertex_buffer(0, buffer.slice(..));
            pass.draw(range, 0..1);
        }
    }
}

/// Кости в видеопамяти и то, из чего они собраны.
struct Bones {
    list: Vec<BoneInstance>,
    buffer: Option<wgpu::Buffer>,
}

impl Bones {
    fn new(device: &wgpu::Device, list: Vec<BoneInstance>) -> Self {
        let buffer = (!list.is_empty()).then(|| mesh_buffer(device, "кости", bytemuck::cast_slice(&list), wgpu::BufferUsages::VERTEX));
        Self { list, buffer }
    }
}

fn globals_buffer(device: &wgpu::Device, layout: &wgpu::BindGroupLayout) -> (wgpu::Buffer, wgpu::BindGroup) {
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("кадр"),
        size: size_of::<Globals>() as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("кадр"),
        layout,
        entries: &[wgpu::BindGroupEntry { binding: 0, resource: buffer.as_entire_binding() }],
    });
    (buffer, bind_group)
}

/// Глубина плоскости Y = `height` в точке экрана: z = a·x + b·y + c. Чуть ближе к камере, чтобы пол не закрыл тень.
fn floor_depth(view_projection: Mat4, height: f32) -> Vec3 {
    let floor = view_projection.inverse().transpose() * Vec4::new(0.0, 1.0, 0.0, -height);
    let floor = -Vec3::new(floor.x, floor.y, floor.w) / floor.z;
    if floor.is_finite() { floor - Vec3::Z * 2e-6 } else { Vec3::ZERO }
}

fn shadow_map(device: &wgpu::Device, size: u32) -> wgpu::TextureView {
    device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some("карта теней"),
            size: wgpu::Extent3d { width: size, height: size, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        })
        .create_view(&wgpu::TextureViewDescriptor::default())
}

/// Карта теней и картинка «где тень» (если её нет — белая).
fn shadow_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    map: &wgpu::TextureView,
    compare: &wgpu::Sampler,
    mask: &wgpu::TextureView,
    clamp: &wgpu::Sampler,
) -> wgpu::BindGroup {
    use wgpu::BindingResource::{Sampler, TextureView};
    let entries = [TextureView(map), Sampler(compare), TextureView(mask), Sampler(clamp)];
    let entries: Vec<_> = (0..).zip(entries).map(|(binding, resource)| wgpu::BindGroupEntry { binding, resource }).collect();
    device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("карта теней"), layout, entries: &entries })
}

/// Общие для кадра данные шейдера.
fn frame_globals(target: &RenderTarget, camera: &Camera, model: Option<&ModelGpu>, settings: &FrameSettings) -> Globals {
    let (width, height) = (target.width as f32, target.height as f32);
    let view = camera.view();
    let view_proj: Mat4 = camera.projection(width / height) * view;
    // У Direct3D 9 середина точки — в её углу: весь кадр сдвинут на полточки вправо и вниз.
    let nudge = Vec3::new(1.0 / width, -1.0 / height, 0.0);
    let view_proj = if settings.classic.is_some() { Mat4::from_translation(nudge) * view_proj } else { view_proj };
    let light = settings.light_direction.normalize_or(Vec3::NEG_Y);
    // Вид из света охватывает модель с запасом: в позе она выходит за исходные границы.
    let mut shadow_view = model.map_or(Mat4::IDENTITY, |m| {
        Sun::around(light, (m.bounds.0 + m.bounds.1) * 0.5, m.bounds.0.distance(m.bounds.1).max(0.1) * 0.65).matrix()
    });
    let mut shadowed = settings.self_shadow && settings.shading == Shading::Mmd;
    // Тень на полу одноцветная: иначе перекрытия граней накладывались бы пятнами.
    let mut ground_color = [settings.background[0] * 0.6, settings.background[1] * 0.6, settings.background[2] * 0.6, 1.0];
    let (mut shade, mut soft) = ([0.0; 4], [0.0; 4]);
    if let Some(look) = settings.classic.and_then(|c| c.shadow) {
        ground_color = [63.0 / 255.0, 63.0 / 255.0, 63.0 / 255.0, look.floor];
        let around = model.map_or(&[][..], |m| &m.around).iter().copied();
        let cover = ShadowCover::new(settings.light_direction, around, look.region);
        shadow_view = cover.matrix();
        let on = shadowed && target.mask.is_some();
        shade = [look.own, look.margin, f32::from(u8::from(on)), f32::from(u8::from(look.blur))];
        let step = cover.step(&look);
        soft = [step.x, step.y, 0.0, 0.0];
        shadowed = false;
    }
    let (mut eye, mut old) = (camera.eye(), [0.0; 4]);
    if let Some(c) = settings.classic {
        let on = |flag| f32::from(u8::from(flag));
        let mut thick = settings.edge_scale;
        if camera.is_flat() {
            eye = camera.target + (eye - camera.target) / Camera::flat_scale(c.fov.max(0.01));
        } else {
            thick *= camera.fov_y.to_degrees() / 25.0;
        }
        old = [on(c.flat), on(c.shaded), on(c.steep_toon), thick];
    }
    Globals {
        shadow_view: shadow_view.to_cols_array_2d(),
        extra: [
            f32::from(u8::from(shadowed)),
            settings.normal_length,
            settings.bone_size.max(4.0),
            f32::from(u8::from(settings.classic.is_some())),
        ],
        ground_color,
        shade,
        soft,
        wire_color: settings.wire_color,
        backdrop: [0.0; 4],
        normal_color: [
            settings.normal_color[0],
            settings.normal_color[1],
            settings.normal_color[2],
            settings.classic.map_or(0.0, |c| f32::from(u8::from(c.no_toon) + 2 * u8::from(c.no_sphere))),
        ],
        ambient: Vec3::from(settings.classic.map_or([1.0; 3], |c| c.ambient)).extend(settings.light_direction.length()).into(),
        view_proj: view_proj.to_cols_array_2d(),
        view: view.to_cols_array_2d(),
        light_dir: light.extend(0.0).into(),
        light_color: [settings.light_color[0], settings.light_color[1], settings.light_color[2], 1.0],
        camera_pos: eye.extend(1.0).into(),
        old,
        viewport: [width, height, (height / 900.0).max(1.0) * settings.edge_scale, settings.shading as u8 as f32],
    }
}

/// С какого уровня картинка не крупнее `side`.
fn level_within(width: u32, height: u32, levels: usize, side: u32) -> usize {
    (0..levels).find(|level| (width.max(height) >> level) <= side).unwrap_or(levels.saturating_sub(1))
}

fn upload_texture(device: &wgpu::Device, queue: &wgpu::Queue, width: u32, height: u32, mips: &[impl AsRef<[u8]>]) -> wgpu::TextureView {
    let create = |level: usize| {
        let size = wgpu::Extent3d { width: (width >> level).max(1), height: (height >> level).max(1), depth_or_array_layers: 1 };
        (empty_texture(device, size, mips.len() - level), level)
    };
    // Не поместилась — берутся уровни помельче: лучше размытая ткань, чем пустой кадр.
    let (texture, first) = crate::refusal::lighter(device, mips.len(), create).unwrap_or_else(|| create(mips.len() - 1));
    let (width, height, mips) = ((width >> first).max(1), (height >> first).max(1), &mips[first..]);
    fill_texture(queue, &texture, width, height, mips);
    texture.create_view(&wgpu::TextureViewDescriptor::default())
}

fn empty_texture(device: &wgpu::Device, size: wgpu::Extent3d, levels: usize) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("текстура"),
        size,
        mip_level_count: levels as u32,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    })
}

fn fill_texture(queue: &wgpu::Queue, texture: &wgpu::Texture, width: u32, height: u32, mips: &[impl AsRef<[u8]>]) {
    for (level, pixels) in mips.iter().enumerate() {
        let (w, h) = ((width >> level).max(1), (height >> level).max(1));
        queue.write_texture(
            wgpu::TexelCopyTextureInfo { texture, mip_level: level as u32, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            pixels.as_ref(),
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(4 * w), rows_per_image: Some(h) },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
    }
}

/// Сетка на полу с шагом 5 единиц и цветные оси.
/// Пол MMD: величиной с сетку и чуть ниже неё, чтобы не спорить с её линиями. Цвета у него нет.
pub fn floor_corners() -> [LineVertex; 6] {
    [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, -1.0], [1.0, 1.0], [-1.0, 1.0f32]]
        .map(|[x, z]| LineVertex { position: [x * 50.0, -0.02, z * 50.0], color: [0.0; 4] })
}

fn grid_lines() -> Vec<LineVertex> {
    const HALF: i32 = 10;
    const STEP: f32 = 5.0;
    let extent = HALF as f32 * STEP;
    let minor = [1.0, 1.0, 1.0, 0.10];
    let mut lines = Vec::new();
    let mut line = |a: [f32; 3], b: [f32; 3], color: [f32; 4]| {
        lines.push(LineVertex { position: a, color });
        lines.push(LineVertex { position: b, color });
    };
    for i in -HALF..=HALF {
        if i == 0 {
            continue;
        }
        let p = i as f32 * STEP;
        line([p, 0.0, -extent], [p, 0.0, extent], minor);
        line([-extent, 0.0, p], [extent, 0.0, p], minor);
    }
    line([-extent, 0.0, 0.0], [extent, 0.0, 0.0], [0.9, 0.25, 0.25, 0.8]);
    line([0.0, 0.0, -extent], [0.0, 0.0, extent], [0.25, 0.45, 0.95, 0.8]);
    lines
}
