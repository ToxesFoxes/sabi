// В выпускной сборке не открывать консольное окно рядом с программой.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::path::PathBuf;

use eframe::egui;
use mmd_app::settings::Settings;
use mmd_app::{APP_NAME, App, Launch, version};

fn main() -> eframe::Result {
    sabi_ui::color::use_system_window();
    let launch =
        Launch { settings: Settings::default_path(), files: std::env::args_os().skip(1).map(PathBuf::from).collect(), ..Launch::default() };
    if let Some(folder) = Settings::default_path().as_deref().and_then(std::path::Path::parent) {
        sabi_ui::crash::watch(&folder.join("reports"), "dance", &format!("{APP_NAME} {}", version()));
    }
    #[cfg(windows)]
    if let Some(folder) = std::env::var_os("LOCALAPPDATA") {
        pmx_effect::keep_compiled(PathBuf::from(folder).join("Sabi").join("effects"));
    }
    let mut viewport = egui::ViewportBuilder::default()
        .with_title(APP_NAME)
        .with_inner_size([1584.0, 961.0])
        .with_min_inner_size([900.0, 600.0])
        .with_icon(sabi_ui::emblem::at_start(|| {
            eframe::icon_data::from_png_bytes(include_bytes!("../../../assets/sabi-dance.png")).expect("свой значок")
        }))
        .with_drag_and_drop(true);
    // Как MMD, окно открывается там, где его закрыли.
    if let Some(place) = launch.settings.as_deref().and_then(|p| Settings::load(p).window) {
        viewport = viewport.with_inner_size(place.size).with_maximized(place.maximized);
        if sabi_ui::native::is_on_screen(place.at, place.size[0]) {
            viewport = viewport.with_position(place.at);
        }
    }
    let mut options = eframe::NativeOptions { viewport, renderer: eframe::Renderer::Wgpu, ..Default::default() };
    if let eframe::egui_wgpu::WgpuSetup::CreateNew(setup) = &mut options.wgpu_options.wgpu_setup {
        setup.device_descriptor = pmx_render::frugal(setup.device_descriptor.clone());
    }
    let end = eframe::run_native(APP_NAME, options, Box::new(move |cc| Ok(Box::new(App::new(cc, launch)?))));
    if end.is_ok() {
        sabi_ui::crash::finish();
    }
    end
}
