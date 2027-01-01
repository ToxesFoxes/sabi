// В выпускной сборке не открывать консольное окно рядом с программой.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::path::PathBuf;

use eframe::egui;
use pmx_app::settings::Settings;
use pmx_app::{APP_NAME, App, Launch};

fn main() -> eframe::Result {
    let mut launch = Launch { settings: Settings::default_path(), updates: pmx_app::update::Source::official(), ..Launch::default() };
    sabi_ui::color::use_system_window();
    let mut args = std::env::args_os().skip(1);
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--screenshot") => launch.screenshot = args.next().map(PathBuf::from),
            Some("--tab") => launch.tab = args.next().and_then(|s| s.into_string().ok()),
            Some("--bones") => launch.show_bones = true,
            _ => launch.model = Some(PathBuf::from(arg)),
        }
    }

    if let Some(folder) = Settings::default_path().as_deref().and_then(std::path::Path::parent) {
        sabi_ui::crash::watch(&folder.join("reports"), "sabi", &pmx_app::version_line());
    }
    #[cfg(windows)]
    if let Some(folder) = std::env::var_os("LOCALAPPDATA") {
        pmx_effect::keep_compiled(PathBuf::from(folder).join("Sabi").join("effects"));
    }
    // Прежний вид открывается сразу окном PMX Editor, а не ужимается на глазах.
    let legacy = launch.settings.as_deref().is_some_and(|p| Settings::load(p).layout == pmx_app::settings::Layout::Legacy);
    if legacy
        && launch.screenshot.is_none()
        && let Ok(picture) = eframe::icon_data::from_png_bytes(include_bytes!("../../../assets/splash.png"))
    {
        sabi_ui::splash::show(picture.width, picture.height, &picture.rgba);
    }
    let (size, least) = if legacy { (pmx_app::LEGACY_WINDOW, pmx_app::LEGACY_WINDOW) } else { ([1360.0, 860.0], [720.0, 480.0]) };
    let mut options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(APP_NAME)
            .with_inner_size(size)
            .with_min_inner_size(least)
            .with_icon(eframe::icon_data::from_png_bytes(include_bytes!("../../../assets/sabi.png")).expect("свой значок"))
            .with_drag_and_drop(true)
            // Служебный запуск для снимка не должен отбирать фокус у того, чем занят человек.
            .with_active(launch.screenshot.is_none()),
        renderer: eframe::Renderer::Wgpu,
        ..Default::default()
    };
    if let eframe::egui_wgpu::WgpuSetup::CreateNew(setup) = &mut options.wgpu_options.wgpu_setup {
        setup.device_descriptor = pmx_render::frugal(setup.device_descriptor.clone());
    }
    let end = eframe::run_native(APP_NAME, options, Box::new(move |cc| Ok(Box::new(App::new(cc, launch)?))));
    if end.is_ok() {
        sabi_ui::crash::finish();
    }
    end
}
