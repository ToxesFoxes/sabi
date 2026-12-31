//! Снимок окна без самого окна: `SABI_FILES` — что открыть (через `;`), `SABI_SHOT` — куда положить картинку.
//! Без этих переменных тест ничего не делает.

use eframe::egui::{self, pos2, vec2};
use egui_kittest::Harness;
use mmd_app::command::Command;
use mmd_app::settings::{Look, Settings};
use mmd_app::{App, Launch};

#[test]
fn shot() {
    let Some(out) = std::env::var_os("SABI_SHOT") else { return };
    let get = |name: &str| std::env::var(name).ok();
    let files = get("SABI_FILES").unwrap_or_default().split(';').filter(|f| !f.is_empty()).map(Into::into).collect();
    let settings = std::env::temp_dir().join(format!("sabi-shot-{}.json", std::process::id()));
    let look = if get("SABI_LOOK").as_deref() == Some("new") { Look::Modern } else { Look::Legacy };
    let mut own = Settings { language: get("SABI_LANG").unwrap_or_else(|| "en".into()), look, ..Settings::default() };
    if let Some(layout) = get("SABI_LAYOUT") {
        own.layouts.current = layout;
    }
    own.save(&settings).unwrap();
    let size = get("SABI_WINDOW").and_then(|s| s.split_once('x').map(|(w, h)| vec2(w.parse().unwrap(), h.parse().unwrap())));
    let launch = Launch { files, settings: Some(settings.clone()), headless: true, ..Launch::default() };
    // Настоящая видеокарта, как в окне: программная отрисовка тяжёлые модели не вытягивает.
    let mut setup = eframe::egui_wgpu::WgpuSetupCreateNew::without_display_handle();
    setup.device_descriptor = pmx_render::frugal(setup.device_descriptor);
    let mut harness = Harness::builder()
        .with_size(size.unwrap_or(vec2(1584.0, 971.0)))
        .with_max_steps(1)
        .with_context_setup(|ctx| ctx.add_font_provider(std::sync::Arc::new(egui_system_font_provider::SystemFontProvider::new())))
        .wgpu_setup(eframe::egui_wgpu::WgpuSetup::CreateNew(setup))
        .build_eframe(|cc| App::new(cc, launch).expect("отрисовка"));
    for _ in 0..3000 {
        harness.step();
        harness.state_mut().accept_terms();
        if !harness.state().is_loading() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    if let Some(frame) = get("SABI_FRAME") {
        let frame = frame.parse().unwrap();
        harness.state_mut().go(frame);
    }
    // Спрятать аксессуары и модели по номерам: так ищется то, что рисуется неверно.
    for i in get("SABI_HIDE").unwrap_or_default().split(',').filter_map(|i| i.parse::<usize>().ok()) {
        harness.state_mut().studio_mut().project.accessories[i].now.visible = false;
    }
    for i in get("SABI_HIDE_MODELS").unwrap_or_default().split(',').filter_map(|i| i.parse::<usize>().ok()) {
        harness.state_mut().studio_mut().project.models[i].now.show.visible = false;
    }
    for name in get("SABI_RUN").unwrap_or_default().split(',') {
        if let Some(command) = Command::ALL.iter().find(|c| format!("{c:?}") == name) {
            let ctx: egui::Context = harness.ctx.clone();
            harness.state_mut().run(*command, &ctx);
        }
    }
    harness.state_mut().close_dialogs();
    if let Some(path) = get("SABI_SAVE") {
        assert!(harness.state_mut().save_project(std::path::Path::new(&path)));
    }
    if let Some(path) = get("SABI_PICTURE") {
        harness.state_mut().save_picture(std::path::Path::new(&path)).unwrap();
    }
    // Первый кадр ставит сцену, дальше физика успокаивается, как в окне.
    harness.step();
    harness.state_mut().rest(get("SABI_REST").and_then(|s| s.parse().ok()).unwrap_or(3.0));
    (0..5).for_each(|_| harness.step());
    // Эффекты собираются в стороне.
    while harness.state().busy().is_some() {
        std::thread::sleep(std::time::Duration::from_millis(5));
        (0..3).for_each(|_| harness.step());
    }
    // Сколько раз открыть те же файлы заново и сколько секунд держать сцену: для замеров памяти.
    let number = |name: &str| get(name).and_then(|s| s.parse::<f32>().ok()).unwrap_or(0.0);
    let hold = |harness: &mut Harness<App>| {
        let start = std::time::Instant::now();
        while harness.state().is_loading() || harness.state().busy().is_some() || start.elapsed().as_secs_f32() < number("SABI_HOLD") {
            std::thread::sleep(std::time::Duration::from_millis(5));
            harness.step();
        }
    };
    hold(&mut harness);
    for _ in 0..number("SABI_AGAIN") as usize {
        let ctx = harness.ctx.clone();
        for file in get("SABI_FILES").unwrap_or_default().split(';').filter(|f| !f.is_empty()) {
            harness.state_mut().open_file(std::path::Path::new(file), &ctx);
        }
        hold(&mut harness);
    }
    // Окна открываются уже после всего.
    for name in get("SABI_OPEN").unwrap_or_default().split(',') {
        if let Some(command) = Command::ALL.iter().find(|c| format!("{c:?}") == name) {
            let ctx: egui::Context = harness.ctx.clone();
            harness.state_mut().run(*command, &ctx);
        }
    }
    // Кадр с эффектами показывается на шаг позже.
    (0..3).for_each(|_| harness.step());
    // Перенос панели, пойманный на полпути: «откуда x, y, куда x, y».
    if let Some(way) = get("SABI_DRAG") {
        let n: Vec<f32> = way.split(',').map(|v| v.parse().unwrap()).collect();
        harness.drag_at(pos2(n[0], n[1]));
        harness.step();
        for part in [0.5, 1.0] {
            harness.hover_at(pos2(n[0], n[1]).lerp(pos2(n[2], n[3]), part));
            (0..2).for_each(|_| harness.step());
        }
    }
    // Щелчки по готовому окну: «x,y;x,y».
    for place in get("SABI_CLICK").unwrap_or_default().split(';').filter_map(|p| p.split_once(',')) {
        let at = pos2(place.0.parse().unwrap(), place.1.parse().unwrap());
        harness.hover_at(at);
        harness.step();
        harness.drag_at(at);
        harness.step();
        harness.drop_at(at);
        (0..3).for_each(|_| harness.step());
    }
    harness.state().effect_problems().iter().for_each(|p| println!("эффект: {p}"));
    harness.render().unwrap().save(out).unwrap();
    let _ = std::fs::remove_file(settings);
}
