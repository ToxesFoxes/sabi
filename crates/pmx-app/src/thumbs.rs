//! Картинки текстур в панели свойств и слежение за их файлами.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::SystemTime;

use eframe::egui;
use pmx_render::{PrepareOptions, TextureKey, load_texture};

use crate::app::OpenModel;

/// Уменьшенная картинка и её настоящий размер; `None` — файл не читается.
type Preview = Option<(egui::TextureHandle, [usize; 2])>;

pub struct Thumbs {
    /// Наибольшая сторона картинки в видеопамяти.
    limit: u32,
    shown: HashMap<PathBuf, (Option<SystemTime>, Preview)>,
}

pub fn modified(path: &std::path::Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

impl Default for Thumbs {
    fn default() -> Self {
        Self::with_limit(512)
    }
}

impl Thumbs {
    pub fn with_limit(limit: u32) -> Self {
        Self { limit, shown: HashMap::new() }
    }

    /// Картинка текстуры и её настоящий размер. Файл перечитывается, когда он изменился.
    pub fn picture(&mut self, ctx: &egui::Context, model: &OpenModel, texture: usize) -> Preview {
        let pmx = model.doc.pmx();
        let name = pmx.textures.get(texture)?;
        let path = model.base_dir().join(name);
        let stamp = modified(&path);
        if self.shown.get(&path).is_none_or(|(have, _)| *have != stamp) {
            // Полный размер узнаётся по заголовку файла, сама картинка для показа уменьшается.
            let full = image::image_dimensions(&path).ok().map(|(w, h)| [w as usize, h as usize]);
            let options = PrepareOptions { shared_toon_dir: None, max_texture_size: self.limit };
            let made = load_texture(pmx, &model.base_dir(), &options, TextureKey::File(texture)).ok().and_then(|image| {
                let size = [image.width as usize, image.height as usize];
                let pixels = image.mips.first().filter(|p| p.len() == size[0] * size[1] * 4)?;
                let picture = egui::ColorImage::from_rgba_unmultiplied(size, pixels);
                Some((ctx.load_texture("картинка", picture, egui::TextureOptions::LINEAR), full.unwrap_or(size)))
            });
            self.shown.insert(path.clone(), (stamp, made));
        }
        self.shown.get(&path)?.1.clone()
    }

    /// Показать картинку текстуры с размером.
    pub fn preview(&mut self, ui: &mut egui::Ui, model: &OpenModel, texture: usize) {
        ui.add_space(8.0);
        match self.picture(ui.ctx(), model, texture) {
            Some((picture, [width, height])) => {
                ui.weak(format!("{width} × {height}"));
                let side = ui.available_width().min(340.0);
                ui.add(egui::Image::new(&picture).max_size(egui::vec2(side, side)).alt_text(t!("Картинка текстуры")));
            }
            _ => drop(ui.weak(t!("Картинка не читается: файла нет или формат неизвестен."))),
        }
    }
}
