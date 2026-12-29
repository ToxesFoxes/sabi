//! Снимок окна без самого окна: `SABI_MODEL` — что открыть, `SABI_SHOT` — куда положить картинку.
//! Без этих переменных тест ничего не делает.

use eframe::egui::{self, pos2, vec2};
use egui_kittest::Harness;
use pmx_app::settings::{Layout, Settings, Theme};
use pmx_app::{App, Launch};
use pmx_doc::ops::List;

#[test]
fn shot() {
    let Some(out) = std::env::var_os("SABI_SHOT") else { return };
    let get = |name: &str| std::env::var(name).ok();
    let settings = std::env::temp_dir().join(format!("sabi-editor-shot-{}.json", std::process::id()));
    let layout = if get("SABI_LOOK").as_deref() == Some("new") { Layout::New } else { Layout::Legacy };
    let theme = if get("SABI_THEME").as_deref() == Some("light") { Theme::Light } else { Theme::Dark };
    let language = get("SABI_LANG").unwrap_or_else(|| "ru".into());
    Settings { language, layout, theme, welcomed: true, check_updates: false, ..Settings::default() }.save(&settings).unwrap();
    if let Some(show) = get("SABI_SHOW") {
        let mut all: serde_json::Value = serde_json::from_slice(&std::fs::read(&settings).unwrap()).unwrap();
        let show: serde_json::Map<String, serde_json::Value> = serde_json::from_str(&show).unwrap();
        all["old_display"].as_object_mut().unwrap().extend(show);
        std::fs::write(&settings, serde_json::to_vec(&all).unwrap()).unwrap();
    }
    let size = get("SABI_WINDOW").and_then(|s| s.split_once('x').map(|(w, h)| vec2(w.parse().unwrap(), h.parse().unwrap())));
    let launch = Launch {
        model: get("SABI_MODEL").map(Into::into),
        tab: get("SABI_TAB"),
        show_bones: get("SABI_BONES").is_some(),
        settings: Some(settings.clone()),
        ..Launch::default()
    };
    let mut harness = Harness::builder()
        .with_size(size.unwrap_or(vec2(1510.0, 890.0)))
        .with_max_steps(1)
        .with_context_setup(|ctx| ctx.add_font_provider(std::sync::Arc::new(egui_system_font_provider::SystemFontProvider::new())))
        .wgpu_setup(eframe::egui_wgpu::WgpuSetupCreateNew::without_display_handle().into())
        .build_eframe(|cc| App::new(cc, launch).expect("отрисовка"));
    // Прежний вид одним окном: `SABI_ONE`; его 3D-вид настраивает `SABI_SHOW` — запись настроек в виде JSON.
    harness.state_mut().join_windows(get("SABI_ONE").is_some());
    for _ in 0..3000 {
        harness.step();
        if !harness.state().is_loading() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    if let Some(index) = get("SABI_PICK").and_then(|n| n.parse().ok()) {
        for list in [List::Materials, List::Bones, List::Morphs, List::Frames, List::Bodies, List::Joints, List::SoftBodies] {
            harness.state_mut().select(list, Some(index));
        }
    }
    let ctx: egui::Context = harness.ctx.clone();
    for name in get("SABI_RUN").unwrap_or_default().split(';').filter(|n| !n.is_empty()) {
        assert!(harness.state_mut().run_command(name, &ctx), "нет команды «{name}»");
    }
    if let Some(mode) = get("SABI_HANDLE").and_then(|n| n.parse().ok()) {
        harness.state_mut().show_handle(mode);
    }
    (0..6).for_each(|_| harness.step());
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
    // Щелчки левой кнопкой: «x,y;x,y».
    for at in get("SABI_TAP").iter().flat_map(|all| all.split(';')).filter_map(|p| p.split_once(',')) {
        let at = pos2(at.0.parse().unwrap(), at.1.parse().unwrap());
        harness.drag_at(at);
        harness.step();
        harness.drop_at(at);
        (0..4).for_each(|_| harness.step());
    }
    // Порядок обхода клавишей Tab: место каждого поля, по строке на нажатие.
    if let Some(list) = get("SABI_ORDER") {
        let mut lines = String::new();
        for _ in 0..90 {
            harness.key_press(egui::Key::Tab);
            harness.step();
            harness.step();
            let ctx = &harness.ctx;
            if let Some(r) = ctx.memory(|m| m.focused()).or_else(|| sabi_ui::classic::under(ctx)).and_then(|id| ctx.read_response(id)) {
                lines += &format!("{} {} {} {}\n", r.rect.min.x, r.rect.min.y, r.rect.width(), r.rect.height());
            }
        }
        std::fs::write(list, lines).unwrap();
    }
    harness.render().unwrap().save(out).unwrap();
    let _ = std::fs::remove_file(settings);
}
