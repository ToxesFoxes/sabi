// В выпускной сборке не открывать консольное окно рядом с программой.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::path::PathBuf;

use eframe::egui;
use mmd_app::settings::Settings;
use mmd_app::{APP_NAME, App, Launch};

fn main() -> eframe::Result {
    let launch =
        Launch { settings: Settings::default_path(), files: std::env::args_os().skip(1).map(PathBuf::from).collect(), headless: false };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(APP_NAME)
            .with_inner_size([1584.0, 961.0])
            .with_min_inner_size([900.0, 600.0])
            .with_drag_and_drop(true),
        renderer: eframe::Renderer::Wgpu,
        ..Default::default()
    };
    eframe::run_native(APP_NAME, options, Box::new(move |cc| Ok(Box::new(App::new(cc, launch)?))))
}
