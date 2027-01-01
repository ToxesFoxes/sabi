//! Кадр сцены против снимка MMD. Нужны проект и модель из песочницы: без них проверка пропускается.
//! С `SABI_PLAIN` кадр такой, как в «сохранить картинку» MMD: без осей, по правилам прежнего вида, физика — как в проекте.
//! `SABI_PMM=проект.pmm SABI_OUT=кадр.png [SABI_FRAME=30] [SABI_SIZE=1142x630] [SABI_PLAIN=1] cargo test -p mmd-app --test picture`

use mmd_app::cast::{Cast, Ready, Shown, lens};
use mmd_scene::{PhysicsMode, Project, Resolution, Stage, Staging};
use pmx_render::{Headless, PrepareOptions, RenderTarget, read_back};

#[test]
fn a_frame_of_a_real_project() {
    let (Some(path), Some(out)) = (std::env::var_os("SABI_PMM"), std::env::var_os("SABI_OUT")) else { return };
    let path = std::path::PathBuf::from(path);
    let pmm = mmd_format::pmm::Pmm::from_bytes(&std::fs::read(&path).unwrap()).unwrap();
    let mut project =
        Project::from_pmm(&pmm, Some(&path), &mut |m| if m.differs { Resolution::Fit } else { Resolution::Skip }).unwrap().project;
    let frame: f32 = std::env::var("SABI_FRAME").map_or(0.0, |f| f.parse().unwrap());
    let plain = std::env::var_os("SABI_PLAIN").is_some();
    project.seek_by(frame, mmd_scene::Reading { classic: plain, release: false });
    let size = std::env::var("SABI_SIZE").unwrap_or("1142x630".into());
    let (w, h) = size.split_once('x').map(|(w, h)| (w.parse().unwrap(), h.parse().unwrap())).unwrap();
    let gpu = Headless::new().unwrap();
    let mut stage = Stage::new();
    stage.classic = plain;
    let physics = if plain { project.settings.physics } else { PhysicsMode::OnOff };
    stage.update(&project, physics, Staging::Jump);
    let mut cast = Cast::default();
    for (id, asset) in cast.missing(&project, false) {
        cast.put(&gpu.device, &gpu.queue, &gpu.renderer, id, &Ready::new(asset, &PrepareOptions::default()), false);
    }
    let shown =
        Shown { axes: !plain, wireframe: false, ghost: false, hidden: false, finish: true, transparent: false, map: false, classic: true };
    cast.update(&gpu.device, &gpu.queue, &gpu.renderer, &project, &stage, shown);
    let target = RenderTarget::new(&gpu.device, w, h);
    let lens = lens(&stage, &project, w as f32 / h as f32);
    let pixels = read_back(&gpu.device, &gpu.queue, &target, |encoder| {
        cast.render(&gpu.device, &gpu.queue, &gpu.renderer, encoder, &target, &project, lens, shown, &Default::default(), None);
    })
    .unwrap();
    image::save_buffer(out, &pixels, w, h, image::ColorType::Rgba8).unwrap();
}
