//! Отрисовка без окна: в память, чтобы сохранить картинку в файл.

use std::sync::Mutex;

use crate::camera::Camera;
use crate::gpu::{COLOR_FORMAT, FrameSettings, ModelGpu, RenderTarget, Renderer};

pub struct Headless {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub renderer: Renderer,
    pub adapter_name: String,
}

/// Открытая видеокарта, одна на программу: драйвер NVIDIA порой зависает, если одно устройство закрывают,
/// пока открывают другое.
static OPENED: Mutex<Option<(wgpu::Device, wgpu::Queue, String)>> = Mutex::new(None);

fn open() -> Result<(wgpu::Device, wgpu::Queue, String), String> {
    let mut opened = OPENED.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(ready) = &*opened {
        return Ok(ready.clone());
    }
    let instance = wgpu::Instance::default();
    let adapter =
        pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            ..Default::default()
        }))
        .map_err(|e| format!("не найдена видеокарта: {e}"))?;
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("pmx-render"),
        required_features: adapter.features() & crate::refusal::HOLLOW,
        required_limits: wgpu::Limits::default().using_resolution(adapter.limits()),
        ..Default::default()
    }))
    .map_err(|e| format!("не удалось открыть видеокарту: {e}"))?;
    Ok(opened.insert((device, queue, adapter.get_info().name)).clone())
}

impl Headless {
    pub fn new() -> Result<Self, String> {
        let (device, queue, adapter_name) = open()?;
        let renderer = Renderer::new(&device, &queue);
        Ok(Self { adapter_name, device, queue, renderer })
    }

    /// Наибольшая сторона текстуры, которую примет видеокарта.
    pub fn max_texture_size(&self) -> u32 {
        self.device.limits().max_texture_dimension_2d
    }

    /// Нарисовать кадр и вернуть пиксели RGBA8 построчно, без отступов.
    pub fn render(
        &self,
        width: u32,
        height: u32,
        camera: &Camera,
        model: Option<&ModelGpu>,
        settings: &FrameSettings,
    ) -> Result<Vec<u8>, String> {
        let target = RenderTarget::new(&self.device, width, height);
        read_back(&self.device, &self.queue, &target, |encoder| {
            self.renderer.render(&self.queue, encoder, &target, camera, model, settings);
        })
    }
}

/// Нарисовать кадр и забрать пиксели `target` из видеопамяти: RGBA8 построчно, без отступов.
pub fn read_back(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    target: &RenderTarget,
    draw: impl FnOnce(&mut wgpu::CommandEncoder),
) -> Result<Vec<u8>, String> {
    let (width, height) = (target.width, target.height);
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("кадр") });
    draw(&mut encoder);

    // Строки в буфере должны быть выровнены на 256 байт.
    let unpadded = width * 4;
    let padded = unpadded.div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("снимок"),
        size: padded as u64 * height as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    debug_assert_eq!(COLOR_FORMAT, wgpu::TextureFormat::Rgba8Unorm);
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo { texture: &target.color, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(padded), rows_per_image: Some(height) },
        },
        wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
    );
    queue.submit([encoder.finish()]);

    let slice = buffer.slice(..);
    let (sender, receiver) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |result| {
        let _ = sender.send(result);
    });
    // Зависший драйвер — это ошибка, а не вечное ожидание.
    let wait = wgpu::PollType::Wait { submission_index: None, timeout: Some(std::time::Duration::from_secs(60)) };
    device.poll(wait).map_err(|e| format!("сбой видеокарты: {e}"))?;
    receiver.recv().map_err(|e| e.to_string())?.map_err(|e| format!("не удалось прочитать кадр: {e}"))?;

    let mapped = slice.get_mapped_range().map_err(|e| format!("не удалось прочитать кадр: {e}"))?;
    let mut pixels = Vec::with_capacity((unpadded * height) as usize);
    for row in mapped.chunks_exact(padded as usize) {
        pixels.extend_from_slice(&row[..unpadded as usize]);
    }
    Ok(pixels)
}
