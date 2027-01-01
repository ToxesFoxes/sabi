//! Картинка и видео позади сцены.

use std::path::Path;
use std::sync::mpsc::{Receiver, Sender, channel};

use eframe::{egui, egui_wgpu, egui_wgpu::wgpu};
use mmd_scene::{Backdrop, Settings};
use pmx_render::{Backcloth, Picture, Renderer};

/// Номер каждой новой картинки: по нему движок эффектов видит, что фон сменился.
static SERIAL: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

struct Still {
    serial: u64,
    pixels: image::RgbaImage,
    /// Картинка в видеопамяти; пропадает вместе с прежним отрисовщиком.
    picture: Option<Picture>,
    view: Option<wgpu::TextureView>,
}

/// Фон, каким его видят эффекты: точки, место и величина в точках кадра.
pub struct Sheet<'a> {
    pub serial: u64,
    pub pixels: &'a image::RgbaImage,
    pub at: [f32; 2],
    pub size: [f32; 2],
}

impl Still {
    fn new(pixels: image::RgbaImage) -> Self {
        let serial = SERIAL.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        Self { serial, pixels, picture: None, view: None }
    }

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
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        self.picture = Some(renderer.picture(&gpu.device, &view));
        self.view = Some(view);
    }
}

/// Просьба показать секунду видео; `true` — ответ нужен обязательно.
type Wish = (f64, bool);

/// Фоновое видео: читает и разжимает его отдельный поток.
struct Film {
    ask: Sender<Wish>,
    images: Receiver<Option<image::RgbaImage>>,
    asked: f64,
    size: [u32; 2],
    still: Option<Still>,
}

impl Film {
    fn open(path: &Path, ctx: &egui::Context) -> Result<Self, String> {
        let (ask, wishes) = channel::<Wish>();
        let (give, images) = channel();
        let (tell, opened) = channel();
        let (path, ctx) = (path.to_owned(), ctx.clone());
        std::thread::spawn(move || {
            let mut movie = match crate::media::Movie::open(&path) {
                Ok(movie) => movie,
                Err(e) => return drop(tell.send(Err(e))),
            };
            let _ = tell.send(Ok(movie.size().into()));
            while let Ok(mut wish) = wishes.recv() {
                // Если просьбы копятся, нужна только последняя.
                while !wish.1
                    && let Ok(newer) = wishes.try_recv()
                {
                    wish = newer;
                }
                let image = movie.frame(wish.0);
                if (image.is_some() || wish.1) && give.send(image).is_err() {
                    return;
                }
                ctx.request_repaint();
            }
        });
        let size = opened.recv().map_err(|e| e.to_string())??;
        Ok(Self { ask, images, asked: f64::NAN, size, still: None })
    }
}

#[derive(Default)]
pub struct Backs {
    picture: Option<Still>,
    film: Option<Film>,
}

impl Backs {
    pub fn load_picture(&mut self, path: &Path, gpu: &egui_wgpu::RenderState, renderer: &Renderer) -> bool {
        let Some(pixels) = std::fs::read(path).ok().and_then(|d| crate::pictures::read(&d)) else { return false };
        let limit = gpu.device.limits().max_texture_dimension_2d;
        let pixels = if pixels.width() > limit || pixels.height() > limit { pixels.thumbnail(limit, limit) } else { pixels };
        let mut still = Still::new(pixels.to_rgba8());
        still.upload(gpu, renderer);
        self.picture = Some(still);
        true
    }

    pub fn picture_size(&self) -> [u32; 2] {
        self.picture.as_ref().map_or([1, 1], |s| s.pixels.dimensions().into())
    }

    /// Размеры загруженного: кадр видео и картинка.
    pub fn sizes(&self) -> [Option<[u32; 2]>; 2] {
        [self.film.as_ref().map(|f| f.size), self.picture.as_ref().map(|s| s.pixels.dimensions().into())]
    }

    /// Открыть видео. Возвращает размер его кадра.
    pub fn load_video(&mut self, path: &Path, ctx: &egui::Context) -> Result<[u32; 2], String> {
        self.film = None;
        let film = Film::open(path, ctx)?;
        let size = film.size;
        self.film = Some(film);
        Ok(size)
    }

    /// Показать эту секунду видео; `wait` — дождаться кадра, а не брать тот, что готов.
    pub fn film(&mut self, seconds: f64, wait: bool, gpu: &egui_wgpu::RenderState, renderer: &Renderer) {
        let Some(film) = &mut self.film else { return };
        if (seconds != film.asked || wait) && film.ask.send((seconds, wait)).is_ok() {
            film.asked = seconds;
        }
        let first = if wait { film.images.recv().ok().flatten() } else { None };
        if let Some(pixels) = film.images.try_iter().flatten().last().or(first) {
            let mut still = Still::new(pixels);
            still.upload(gpu, renderer);
            film.still = Some(still);
        }
    }

    /// Нынешний кадр фонового видео.
    pub fn film_view(&self) -> Option<&wgpu::TextureView> {
        self.film.as_ref()?.still.as_ref()?.view.as_ref()
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// Отрисовщик сменился: картинки надо загрузить в видеопамять ещё раз.
    pub fn refresh(&mut self, gpu: &egui_wgpu::RenderState, renderer: &Renderer) {
        for still in self.picture.iter_mut().chain(self.film.as_mut().and_then(|f| f.still.as_mut())) {
            still.upload(gpu, renderer);
        }
    }

    pub fn film_pixels(&self) -> Option<&image::RgbaImage> {
        Some(&self.film.as_ref()?.still.as_ref()?.pixels)
    }

    /// То же, что `cloths`, но точками.
    pub fn sheets(&self, settings: &Settings, wide: f32) -> Vec<Sheet<'_>> {
        let film = self.film.as_ref().and_then(|f| f.still.as_ref());
        let mut out = Vec::new();
        for (still, back) in [(film, &settings.video), (self.picture.as_ref(), &settings.picture)] {
            if let Some(still) = still.filter(|_| back.shown && back.path.is_some()) {
                let (at, size) = spot(still.pixels.dimensions(), back, wide);
                out.push(Sheet { serial: still.serial, pixels: &still.pixels, at, size });
            }
        }
        out
    }

    /// Что и где стоит на кадре этого размера.
    pub fn cloths(&self, settings: &Settings, size: [f32; 2]) -> Vec<Backcloth<'_>> {
        fn ready_picture(s: Option<&Still>) -> Option<(&Picture, (u32, u32))> {
            s.and_then(|s| Some((s.picture.as_ref()?, s.pixels.dimensions())))
        }
        let film = self.film.as_ref().and_then(|f| f.still.as_ref());
        [place(ready_picture(film), &settings.video, size[0]), place(ready_picture(self.picture.as_ref()), &settings.picture, size[0])]
            .into_iter()
            .flatten()
            .collect()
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

/// То же, как это делает MMD: во всю ширину кадра, а лишнее по высоте обрезано поровну. Отступ сверху MMD
/// считает в точках картинки на экране, и фон встаёт не посередине: это огрех, и он не повторён.
pub fn stretched(path: &Path, [w, h]: [u32; 2], frame: [u32; 2]) -> Backdrop {
    let scale = WIDE / w.max(1) as f32;
    let tall = WIDE * frame[1] as f32 / frame[0].max(1) as f32;
    let y = ((tall - h.max(1) as f32 * scale) * 0.5) as i32;
    Backdrop { path: Some(path.to_owned()), shown: true, x: 0, y, scale }
}

fn place<'a>(picture: Option<(&'a Picture, (u32, u32))>, back: &Backdrop, wide: f32) -> Option<Backcloth<'a>> {
    let (picture, size) = picture.filter(|_| back.shown && back.path.is_some())?;
    let (at, size) = spot(size, back, wide);
    Some(Backcloth { picture, at, size })
}

/// Место и величина картинки на кадре такой ширины.
fn spot((w, h): (u32, u32), back: &Backdrop, wide: f32) -> ([f32; 2], [f32; 2]) {
    let scale = wide / WIDE;
    let fit = back.scale * scale;
    ([back.x as f32 * scale, back.y as f32 * scale], [w as f32 * fit, h as f32 * fit])
}

/// Готовый кадр движка эффектов картинкой для обычного вида. Место под неё одно на все кадры.
#[derive(Default)]
pub struct Painted {
    size: [u32; 2],
    made: Option<(wgpu::Texture, Picture)>,
    /// Когда видеокарта отказалась дать место.
    refused: Option<std::time::Instant>,
}

#[cfg(windows)]
impl Painted {
    /// Показать точки BGRA. Пусто — видеокарте не хватило памяти.
    pub fn show(&mut self, pixels: &[u8], size: [u32; 2], gpu: &egui_wgpu::RenderState, renderer: &Renderer) -> Option<Picture> {
        let [width, height] = size;
        let whole = wgpu::Extent3d { width, height, depth_or_array_layers: 1 };
        if self.size != size || self.made.is_none() {
            // Просить каждый кадр незачем: память освобождается не так быстро.
            if self.refused.is_some_and(|at| at.elapsed().as_secs_f32() < 1.0) {
                return None;
            }
            self.made = None;
            let make = || {
                gpu.device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("кадр с эффектами"),
                    size: whole,
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::Bgra8Unorm,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                    view_formats: &[],
                })
            };
            let Ok(texture) = pmx_render::caught(&gpu.device, make) else {
                sabi_ui::crash::note(format!("видеопамяти не хватило на кадр с эффектами {width}×{height}"));
                self.refused = Some(std::time::Instant::now());
                return None;
            };
            let picture = renderer.picture(&gpu.device, &texture.create_view(&wgpu::TextureViewDescriptor::default()));
            (self.size, self.made, self.refused) = (size, Some((texture, picture)), None);
        }
        let (texture, picture) = self.made.as_ref()?;
        let layout = wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(width * 4), rows_per_image: None };
        gpu.queue.write_texture(texture.as_image_copy(), pixels, layout, whole);
        Some(picture.clone())
    }
}
