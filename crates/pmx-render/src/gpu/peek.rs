//! Карта теней квадратом поверх готового кадра, в правом верхнем углу: для отладки.

use std::sync::OnceLock;

use super::{COLOR_FORMAT, RenderTarget, Renderer};

const SHADER: &str = "
@group(0) @binding(0) var map: texture_depth_2d;
@vertex fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    return vec4(f32(i % 2u) * 4.0 - 1.0, f32(i / 2u) * 4.0 - 1.0, 0.0, 1.0);
}
@group(0) @binding(1) var<uniform> place: vec4<f32>;
@fragment fn fs(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    let part = (at.xy - place.xy) / place.z;
    let depth = textureLoad(map, vec2<i32>(part * vec2<f32>(textureDimensions(map))), 0);
    // У Direct3D 9 карта одноцветная: недостающие зелёный и синий читаются единицей.
    return vec4(depth, 1.0, 1.0, 1.0);
}
";

#[derive(Default)]
pub(super) struct Peek(OnceLock<wgpu::RenderPipeline>);

impl Renderer {
    /// Показать карту теней последнего кадра.
    pub fn show_shadow_map(&self, device: &wgpu::Device, encoder: &mut wgpu::CommandEncoder, target: &RenderTarget) {
        use wgpu::util::DeviceExt;
        let pipeline = self.peek.0.get_or_init(|| {
            let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("показ карты теней"),
                source: wgpu::ShaderSource::Wgsl(SHADER.into()),
            });
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("показ карты теней"),
                layout: None,
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("vs"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some("fs"),
                    compilation_options: Default::default(),
                    targets: &[Some(COLOR_FORMAT.into())],
                }),
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                multiview_mask: None,
                cache: None,
            })
        });
        let side = (target.width / 3).min(target.height).max(1);
        let x = target.width - side;
        let place: Vec<u8> = [x as f32, 0.0, side as f32, 0.0].iter().flat_map(|v| v.to_le_bytes()).collect();
        let place = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("место карты теней"),
            contents: &place,
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("показ карты теней"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&self.shadow_map) },
                wgpu::BindGroupEntry { binding: 1, resource: place.as_entire_binding() },
            ],
        });
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("показ карты теней"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &target.color_view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &group, &[]);
        pass.set_scissor_rect(x, 0, side, side);
        pass.draw(0..3, 0..1);
    }
}
