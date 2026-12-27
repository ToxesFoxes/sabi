//! Картинка и видео позади сцены.

use std::path::Path;

use eframe::{egui, egui_wgpu, egui_wgpu::wgpu};
use mmd_scene::{Backdrop, Settings};
use pmx_render::{Backcloth, Picture, Renderer};

struct Still {
    pixels: image::RgbaImage,
    /// Картинка в видеопамяти; пропадает вместе с прежним отрисовщиком.
    picture: Option<Picture>,
}

impl Still {
    fn upload(&mut self, gpu: &egui_wgpu::RenderState, renderer: &Renderer) {
        let (width, height) = self.pixels.dimensions();
        let size = wgpu::Extent3d { width, height, depth_or_array_layers: 1 };
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("фон"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        gpu.queue.write_texture(
            texture.as_image_copy(),
            &self.pixels,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(width * 4), rows_per_image: None },
            size,
        );
        self.picture = Some(renderer.picture(&gpu.device, &texture.create_view(&wgpu::TextureViewDescriptor::default())));
    }
}

#[derive(Default)]
pub struct Backs {
    picture: Option<Still>,
}

impl Backs {
    pub fn load_picture(&mut self, path: &Path, gpu: &egui_wgpu::RenderState, renderer: &Renderer) -> bool {
        let Some(pixels) = std::fs::read(path).ok().and_then(|d| image::load_from_memory(&d).ok()) else { return false };
        let limit = gpu.device.limits().max_texture_dimension_2d;
        let pixels = if pixels.width() > limit || pixels.height() > limit { pixels.thumbnail(limit, limit) } else { pixels };
        let mut still = Still { pixels: pixels.to_rgba8(), picture: None };
        still.upload(gpu, renderer);
        self.picture = Some(still);
        true
    }

    pub fn picture_size(&self) -> [u32; 2] {
        self.picture.as_ref().map_or([1, 1], |s| s.pixels.dimensions().into())
    }

    pub fn load_video(&mut self, _path: &Path, _ctx: &egui::Context) {}

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// Отрисовщик сменился: картинки надо загрузить в видеопамять ещё раз.
    pub fn refresh(&mut self, gpu: &egui_wgpu::RenderState, renderer: &Renderer) {
        if let Some(still) = &mut self.picture {
            still.upload(gpu, renderer);
        }
    }

    /// Что и где стоит на кадре этого размера.
    pub fn cloths(&self, settings: &Settings, size: [f32; 2]) -> Vec<Backcloth<'_>> {
        let still = self.picture.as_ref().and_then(|s| Some((s.picture.as_ref()?, s.pixels.dimensions())));
        [place(still, &settings.picture, size[0])].into_iter().flatten().collect()
    }
}

/// Ширина кадра, в точках которого MMD записывает место и величину фона, каким бы ни было окно.
pub const WIDE: f32 = 1280.0;

/// Только что выбранный фон: вписан в кадр и стоит посередине.
pub fn fitted(path: &Path, [w, h]: [u32; 2], frame: [u32; 2]) -> Backdrop {
    let tall = WIDE * frame[1] as f32 / frame[0].max(1) as f32;
    let (w, h) = (w.max(1) as f32, h.max(1) as f32);
    let scale = (WIDE / w).min(tall / h);
    let middle = |room: f32, own: f32| ((room - own * scale) * 0.5).round() as i32;
    Backdrop { path: Some(path.to_owned()), shown: true, x: middle(WIDE, w), y: middle(tall, h), scale }
}

fn place<'a>(picture: Option<(&'a Picture, (u32, u32))>, back: &Backdrop, wide: f32) -> Option<Backcloth<'a>> {
    let (picture, (w, h)) = picture.filter(|_| back.shown && back.path.is_some())?;
    let scale = wide / WIDE;
    let fit = back.scale * scale;
    Some(Backcloth { picture, at: [back.x as f32 * scale, back.y as f32 * scale], size: [w as f32 * fit, h as f32 * fit] })
}
