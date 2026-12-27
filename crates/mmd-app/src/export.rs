//! Запись картинок и видео.

use std::path::Path;

use eframe::egui;
use mmd_scene::{Staging, Target};
use pmx_render::{RenderTarget, read_back};

use crate::app::App;
use crate::cast::Shown;

/// Нарисовать нынешнюю сцену без сетки и значков.
pub fn frame(app: &mut App, target: &RenderTarget) -> Result<image::RgbaImage, String> {
    let project = &app.studio.project;
    let lens = crate::cast::lens(&project.camera_now, app.stage.camera_target(project), target.width as f32 / target.height as f32);
    let shown = Shown { axes: false, wireframe: app.view.wireframe, ghost: false, hidden: false, ground: true };
    let cloths = app.backs.cloths(&project.settings, [target.width as f32, target.height as f32]);
    let (device, queue) = (&app.gpu.device, &app.gpu.queue);
    let pixels = read_back(device, queue, target, |encoder| {
        app.cast.render(device, queue, &app.renderer, encoder, target, project, lens, shown, &cloths);
    })?;
    image::RgbaImage::from_raw(target.width, target.height, pixels).ok_or_else(|| "размер кадра".into())
}

pub fn picture(app: &mut App, path: &Path) -> Result<(), String> {
    let [w, h] = app.studio.project.settings.size;
    let target = RenderTarget::with(&app.gpu.device, w, h, app.quality);
    let image = frame(app, &target)?;
    let done = match path.extension() {
        // JPEG не знает прозрачности.
        Some(e) if e.eq_ignore_ascii_case("jpg") || e.eq_ignore_ascii_case("jpeg") => {
            let file = std::fs::File::create(path).map_err(|e| t!("не удалось сохранить: {}", e))?;
            let rgb = image::DynamicImage::ImageRgba8(image).to_rgb8();
            image::codecs::jpeg::JpegEncoder::new_with_quality(std::io::BufWriter::new(file), 95).encode_image(&rgb)
        }
        _ => image::DynamicImage::ImageRgba8(image).to_rgb8().save(path),
    };
    done.map_err(|e| t!("не удалось сохранить: {}", e))
}

/// Идущая запись видео.
pub struct Export {
    pub frame: u32,
}

/// Сделать очередную часть записи: окно при этом живо.
pub fn step(app: &mut App, _ctx: &egui::Context) {
    if app.export.is_none() {
        return;
    }
    let was = (app.studio.frame(), app.studio.target);
    app.stand(was.0, Staging::Jump);
    if was.1 == Target::Stage {
        app.export = None;
    }
}

/// Что записать: заполняется в окне.
pub struct Plan {
    pub from: u32,
    pub to: u32,
}

impl Plan {
    pub fn new(app: &App) -> Self {
        Self { from: 0, to: app.studio.project.last_frame() }
    }
}

pub fn dialog(_app: &mut App, ui: &mut egui::Ui, plan: &mut Plan) -> bool {
    ui.add(egui::DragValue::new(&mut plan.from));
    ui.add(egui::DragValue::new(&mut plan.to));
    true
}
