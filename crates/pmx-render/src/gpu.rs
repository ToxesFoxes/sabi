//! Отрисовка на видеокарте. Модуль не знает про окно: он рисует в текстуру,
//! которую потом показывает интерфейс или сохраняет в файл проверочный запуск.

use std::collections::HashMap;
use std::path::Path;

use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3};
use mmd_format::pmx::Pmx;
use wgpu::util::DeviceExt;

use crate::camera::Camera;
use crate::prepare::{
    LineVertex, MaterialDesc, MeshVertex, PrepareOptions, PreparedModel, TextureKey, bone_lines, bounds, describe_materials, geometry,
    load_texture,
};
use crate::shapes;

pub const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
/// Цель отрисовки хранит цвет в гамма-пространстве, как MMD.
pub const COLOR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const SAMPLES: u32 = 4;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Globals {
    view_proj: [[f32; 4]; 4],
    view: [[f32; 4]; 4],
    light_dir: [f32; 4],
    light_color: [f32; 4],
    camera_pos: [f32; 4],
    viewport: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct MaterialUniform {
    diffuse: [f32; 4],
    specular: [f32; 4],
    ambient: [f32; 4],
    edge_color: [f32; 4],
    params: [f32; 4],
}

/// Настройки одного кадра.
#[derive(Clone, Debug)]
pub struct FrameSettings<'a> {
    pub background: [f32; 3],
    pub show_grid: bool,
    pub show_bones: bool,
    /// Каркасы твёрдых тел.
    pub show_bodies: bool,
    /// Значки соединений.
    pub show_joints: bool,
    /// Точки вершин: все вершины и отдельно выбранные.
    pub show_points: bool,
    pub show_edges: bool,
    /// Направление, в котором летит свет.
    pub light_direction: Vec3,
    /// Яркость света; в MMD по умолчанию 154/255.
    pub light_color: [f32; 3],
    /// Материалы, которые не надо рисовать (по номеру материала).
    pub hidden_materials: &'a [bool],
}

impl Default for FrameSettings<'_> {
    fn default() -> Self {
        Self {
            background: [0.23, 0.24, 0.27],
            show_grid: true,
            show_bones: false,
            show_bodies: false,
            show_joints: false,
            show_points: false,
            show_edges: true,
            light_direction: Vec3::new(-0.5, -1.0, 0.5),
            light_color: [154.0 / 255.0; 3],
            hidden_materials: &[],
        }
    }
}

/// Текстура, в которую рисуется кадр, вместе со сглаживанием и глубиной.
pub struct RenderTarget {
    pub width: u32,
    pub height: u32,
    pub color: wgpu::Texture,
    pub color_view: wgpu::TextureView,
    msaa_view: wgpu::TextureView,
    depth_view: wgpu::TextureView,
}

impl RenderTarget {
    pub fn new(device: &wgpu::Device, width: u32, height: u32) -> Self {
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
        let msaa = texture("кадр со сглаживанием", COLOR_FORMAT, SAMPLES, attachment);
        let depth = texture("глубина", DEPTH_FORMAT, SAMPLES, attachment);
        let view = |t: &wgpu::Texture| t.create_view(&wgpu::TextureViewDescriptor::default());
        Self { width, height, color_view: view(&color), msaa_view: view(&msaa), depth_view: view(&depth), color }
    }
}

struct MaterialGpu {
    bind_group: wgpu::BindGroup,
    /// Буфер с цветами материала и то, что в нём не зависит от цвета.
    uniform: wgpu::Buffer,
    params: [f32; 4],
    index_start: u32,
    index_count: u32,
    double_sided: bool,
    edge: bool,
}

/// Модель, загруженная в видеопамять.
pub struct ModelGpu {
    vertex_buffer: wgpu::Buffer,
    index_buffer: wgpu::Buffer,
    /// Сколько вершин в буфере: позу можно записать, только если их столько же.
    vertex_count: usize,
    materials: Vec<MaterialGpu>,
    /// Загруженные картинки; `None` — загрузить не удалось, повторять незачем.
    textures: HashMap<TextureKey, Option<wgpu::TextureView>>,
    bones: Lines,
    bodies: Lines,
    joints: Lines,
    /// Выделенный объект; рисуется поверх всего.
    highlight: Lines,
    /// Точки всех вершин (скрываются за поверхностью) и выбранных (видны всегда).
    dots: Points,
    marks: Points,
    pub bounds: (Vec3, Vec3),
}

pub struct Renderer {
    globals_buffer: wgpu::Buffer,
    globals_bind_group: wgpu::BindGroup,
    material_layout: wgpu::BindGroupLayout,
    mesh_cull: wgpu::RenderPipeline,
    mesh_double_sided: wgpu::RenderPipeline,
    edge: wgpu::RenderPipeline,
    lines: wgpu::RenderPipeline,
    lines_overlay: wgpu::RenderPipeline,
    points: wgpu::RenderPipeline,
    points_overlay: wgpu::RenderPipeline,
    sampler_repeat: wgpu::Sampler,
    sampler_clamp: wgpu::Sampler,
    white: wgpu::TextureView,
    grid_buffer: wgpu::Buffer,
    grid_vertex_count: u32,
}

impl Renderer {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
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

        let globals_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("кадр"),
            size: size_of::<Globals>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let globals_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("кадр"),
            layout: &globals_layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: globals_buffer.as_entire_binding() }],
        });

        let mesh_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("модель"),
            bind_group_layouts: &[Some(&globals_layout), Some(&material_layout)],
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
        }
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
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH_FORMAT,
                    depth_write_enabled: Some(spec.depth_test),
                    depth_compare: Some(if spec.depth_test { wgpu::CompareFunction::LessEqual } else { wgpu::CompareFunction::Always }),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: wgpu::MultisampleState { count: SAMPLES, ..Default::default() },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(spec.fragment),
                    compilation_options: Default::default(),
                    targets: &targets,
                }),
                multiview_mask: None,
                cache: None,
            })
        };

        let triangles = wgpu::PrimitiveTopology::TriangleList;
        let mesh = |label, cull| {
            pipeline(Spec {
                label,
                layout: &mesh_layout,
                vertex: "vs_mesh",
                fragment: "fs_mesh",
                buffers: &mesh_buffers,
                topology: triangles,
                cull,
                depth_test: true,
            })
        };
        let mesh_cull = mesh("модель", Some(wgpu::Face::Back));
        let mesh_double_sided = mesh("модель, обе стороны", None);
        let edge = pipeline(Spec {
            label: "контур",
            layout: &mesh_layout,
            vertex: "vs_edge",
            fragment: "fs_edge",
            buffers: &mesh_buffers,
            topology: triangles,
            cull: Some(wgpu::Face::Front),
            depth_test: true,
        });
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
            })
        };
        let points = point("точки", true);
        let points_overlay = point("точки поверх", false);
        let lines = line("линии", true);
        let lines_overlay = line("линии поверх", false);

        let sampler = |label, mode| {
            device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some(label),
                address_mode_u: mode,
                address_mode_v: mode,
                address_mode_w: mode,
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                mipmap_filter: wgpu::MipmapFilterMode::Linear,
                anisotropy_clamp: 8,
                ..Default::default()
            })
        };
        let sampler_repeat = sampler("повтор", wgpu::AddressMode::Repeat);
        let sampler_clamp = sampler("край", wgpu::AddressMode::ClampToEdge);

        let white = upload_texture(device, queue, 1, 1, &[vec![255u8; 4]]);
        let grid = grid_lines();
        let grid_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("сетка"),
            contents: bytemuck::cast_slice(&grid),
            usage: wgpu::BufferUsages::VERTEX,
        });

        Self {
            globals_buffer,
            globals_bind_group,
            material_layout,
            mesh_cull,
            mesh_double_sided,
            edge,
            lines,
            lines_overlay,
            points,
            points_overlay,
            sampler_repeat,
            sampler_clamp,
            white,
            grid_buffer,
            grid_vertex_count: grid.len() as u32,
        }
    }

    /// Перенести подготовленную модель в видеопамять.
    pub fn upload(&self, device: &wgpu::Device, queue: &wgpu::Queue, model: &PreparedModel) -> ModelGpu {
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
            .map(|(key, image)| (*key, image.as_ref().map(|t| upload_texture(device, queue, t.width, t.height, &t.mips))))
            .collect();
        let materials = self.build_materials(device, &model.materials, &textures);

        ModelGpu {
            vertex_buffer,
            vertex_count: model.vertices.len(),
            index_buffer,
            materials,
            textures,
            bones: Lines::new(device, &model.bone_lines),
            bodies: Lines::new(device, &model.body_lines),
            joints: Lines::new(device, &model.joint_lines),
            highlight: Lines::default(),
            dots: Points::default(),
            marks: Points::default(),
            bounds: model.bounds,
        }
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
                    ambient: [m.ambient[0], m.ambient[1], m.ambient[2], 0.0],
                    edge_color: m.edge_color,
                    params: [m.edge_size, sphere_mode as f32, texture.is_some() as u32 as f32, toon.is_some() as u32 as f32],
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
                    edge: m.edge && m.edge_size > 0.0,
                }
            })
            .collect()
    }

    /// Пересобрать вершины и грани после изменения геометрии. Картинки не
    /// перечитываются; материалы после этого надо обновить через `sync_materials`.
    pub fn sync_geometry(&self, device: &wgpu::Device, model: &mut ModelGpu, pmx: &Pmx) {
        let (vertices, indices) = geometry(pmx);
        model.bounds = bounds(pmx, &indices);
        model.vertex_buffer =
            mesh_buffer(device, "вершины", bytemuck::cast_slice(&vertices), wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST);
        model.vertex_count = vertices.len();
        model.index_buffer = mesh_buffer(device, "грани", bytemuck::cast_slice(&indices), wgpu::BufferUsages::INDEX);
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

    /// Забыть загруженные картинки: нужно, когда изменилась сама таблица
    /// текстур и прежние номера больше не значат прежние файлы.
    pub fn forget_textures(&self, model: &mut ModelGpu) {
        model.textures.clear();
    }

    /// Перестроить показ костей после их правки.
    pub fn sync_bones(&self, device: &wgpu::Device, model: &mut ModelGpu, pmx: &Pmx) {
        model.bones = Lines::new(device, &bone_lines(pmx));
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
            let uniform = MaterialUniform {
                diffuse: m.diffuse,
                specular: [m.specular[0], m.specular[1], m.specular[2], m.specular_power],
                ambient: [m.ambient[0], m.ambient[1], m.ambient[2], 0.0],
                edge_color: m.edge_color,
                params: [m.edge_size, gpu.params[1], gpu.params[2], gpu.params[3]],
            };
            queue.write_buffer(&gpu.uniform, 0, bytemuck::bytes_of(&uniform));
        }
    }

    /// Показать кости в позе (или вернуть исходные, пересчитав их через `sync_bones`).
    pub fn set_bone_lines(&self, device: &wgpu::Device, model: &mut ModelGpu, lines: &[LineVertex]) {
        model.bones = Lines::new(device, lines);
    }

    /// Задать точки вершин: `dots` — все вершины, `marks` — выбранные.
    pub fn set_points(&self, device: &wgpu::Device, model: &mut ModelGpu, dots: &[PointInstance], marks: &[PointInstance]) {
        model.dots = Points::new(device, dots);
        model.marks = Points::new(device, marks);
    }

    /// Перестроить показ тел и соединений после их правки.
    pub fn sync_physics(&self, device: &wgpu::Device, model: &mut ModelGpu, pmx: &Pmx) {
        model.bodies = Lines::new(device, &shapes::all_bodies(pmx));
        model.joints = Lines::new(device, &shapes::all_joints(pmx));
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
        let (width, height) = (target.width as f32, target.height as f32);
        let view = camera.view();
        let view_proj: Mat4 = camera.projection(width / height) * view;
        let light = settings.light_direction.normalize_or(Vec3::NEG_Y);
        let globals = Globals {
            view_proj: view_proj.to_cols_array_2d(),
            view: view.to_cols_array_2d(),
            light_dir: light.extend(0.0).into(),
            light_color: [settings.light_color[0], settings.light_color[1], settings.light_color[2], 1.0],
            camera_pos: camera.eye().extend(1.0).into(),
            viewport: [width, height, (height / 900.0).max(1.0), 0.0],
        };
        queue.write_buffer(&self.globals_buffer, 0, bytemuck::bytes_of(&globals));

        let [r, g, b] = settings.background.map(f64::from);
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("кадр"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &target.msaa_view,
                depth_slice: None,
                resolve_target: Some(&target.color_view),
                ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color { r, g, b, a: 1.0 }), store: wgpu::StoreOp::Discard },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &target.depth_view,
                depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Discard }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_bind_group(0, &self.globals_bind_group, &[]);

        if settings.show_grid {
            pass.set_pipeline(&self.lines);
            pass.set_vertex_buffer(0, self.grid_buffer.slice(..));
            pass.draw(0..self.grid_vertex_count, 0..1);
        }

        let Some(model) = model else { return };
        let visible = |i: usize| !settings.hidden_materials.get(i).copied().unwrap_or(false);

        // Материалы рисуются в порядке списка, с записью глубины и смешиванием
        // по прозрачности — так же, как это делает MMD.
        pass.set_vertex_buffer(0, model.vertex_buffer.slice(..));
        pass.set_index_buffer(model.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
        for (i, m) in model.materials.iter().enumerate() {
            if m.index_count == 0 || !visible(i) {
                continue;
            }
            pass.set_pipeline(if m.double_sided { &self.mesh_double_sided } else { &self.mesh_cull });
            pass.set_bind_group(1, &m.bind_group, &[]);
            pass.draw_indexed(m.index_start..m.index_start + m.index_count, 0, 0..1);
        }

        if settings.show_edges {
            pass.set_pipeline(&self.edge);
            for (i, m) in model.materials.iter().enumerate() {
                if m.index_count == 0 || !m.edge || !visible(i) {
                    continue;
                }
                pass.set_bind_group(1, &m.bind_group, &[]);
                pass.draw_indexed(m.index_start..m.index_start + m.index_count, 0, 0..1);
            }
        }

        if settings.show_points
            && let Some(buffer) = &model.dots.buffer
        {
            pass.set_pipeline(&self.points);
            pass.set_vertex_buffer(0, buffer.slice(..));
            pass.draw(0..6, 0..model.dots.count);
        }

        // Служебные линии рисуются поверх модели, без проверки глубины.
        let overlays = [
            (settings.show_bones, &model.bones),
            (settings.show_bodies, &model.bodies),
            (settings.show_joints, &model.joints),
            (true, &model.highlight),
        ];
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
}

fn upload_texture(device: &wgpu::Device, queue: &wgpu::Queue, width: u32, height: u32, mips: &[Vec<u8>]) -> wgpu::TextureView {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("текстура"),
        size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        mip_level_count: mips.len() as u32,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    for (level, pixels) in mips.iter().enumerate() {
        let (w, h) = ((width >> level).max(1), (height >> level).max(1));
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: level as u32,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            pixels,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(4 * w), rows_per_image: Some(h) },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
    }
    texture.create_view(&wgpu::TextureViewDescriptor::default())
}

/// Сетка на полу с шагом 5 единиц и цветные оси.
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
