//! Нарисовать модель в PNG без окна:
//!
//!   cargo run --release -p pmx-render --example render -- модель.pmx кадр.png [ключи]
//!
//! Ключи: --size ШxВ, --yaw градусы, --pitch градусы, --zoom множитель,
//! --height доля (0 — ступни, 1 — макушка: куда смотрит камера),
//! --bones, --bodies, --joints, --no-edges, --no-grid, --toon-dir папка,
//! --physics секунды — дать физике поработать столько времени перед снимком,
//! --vmd движение.vmd и --frame номер — показать модель в позе из движения,
//! --old — как в 3D-окне PMX Editor, --own-shadow сила, --no-blur — его тень,
//! --eye x,y,z --at x,y,z --fov градусы — поставить камеру точно,
//! --demo-pose — поза из встроенного пробного движения по стандартным костям MMD

use std::path::{Path, PathBuf};
use std::time::Instant;

use mmd_format::pmx::Pmx;
use pmx_render::{Camera, FrameSettings, Headless, PrepareOptions, prepare};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let mut paths = Vec::new();
    let (mut width, mut height) = (1280u32, 960u32);
    let (mut yaw, mut pitch, mut zoom) = (0.0f32, 0.0f32, 1.0f32);
    let mut settings = FrameSettings::default();
    let mut toon_dir = None;
    let mut look_height: Option<f32> = None;
    let (mut vmd_path, mut frame, mut demo_pose) = (None, 0.0f32, false);
    // Сколько секунд дать физике поработать перед снимком.
    let mut physics = 0.0f32;
    let (mut old, mut look, mut eye, mut at, mut fov) = (false, pmx_render::ShadowLook::default(), None, [0.0f32; 3], None);
    let point = |text: String| -> Result<[f32; 3], Box<dyn std::error::Error>> {
        let v: Vec<f32> = text.split(',').map(str::parse).collect::<Result<_, _>>()?;
        v.try_into().map_err(|_| "нужны три числа через запятую".into())
    };
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or(format!("после {arg} нужно значение"));
        match arg.as_str() {
            "--size" => {
                let v = value()?;
                let (w, h) = v.split_once(['x', 'х']).ok_or("размер задаётся как ШxВ")?;
                (width, height) = (w.parse()?, h.parse()?);
            }
            "--yaw" => yaw = value()?.parse()?,
            "--pitch" => pitch = value()?.parse()?,
            "--zoom" => zoom = value()?.parse()?,
            "--height" => look_height = Some(value()?.parse()?),
            "--toon-dir" => toon_dir = Some(PathBuf::from(value()?)),
            "--vmd" => vmd_path = Some(PathBuf::from(value()?)),
            "--frame" => frame = value()?.parse()?,
            "--demo-pose" => demo_pose = true,
            "--physics" => physics = value()?.parse()?,
            "--old" => old = true,
            "--own-shadow" => (settings.self_shadow, look.own) = (true, value()?.parse()?),
            "--no-blur" => look.blur = false,
            "--eye" => eye = Some(point(value()?)?),
            "--at" => at = point(value()?)?,
            "--fov" => fov = Some(value()?.parse::<f32>()?),
            "--bones" => settings.show_bones = true,
            "--bodies" => settings.show_bodies = true,
            "--joints" => settings.show_joints = true,
            "--no-edges" => settings.show_edges = false,
            "--no-grid" => settings.show_grid = false,
            _ => paths.push(arg),
        }
    }
    let [model_path, out_path] = paths.as_slice() else {
        return Err("нужно указать модель и файл для картинки".into());
    };
    let model_path = Path::new(model_path);

    let started = Instant::now();
    let pmx = Pmx::load(model_path)?;
    let read = started.elapsed();

    let mut gpu = Headless::new()?;
    if old {
        let quality = pmx_render::Quality { mipmaps: false, ..Default::default() };
        gpu.renderer = pmx_render::Renderer::with(&gpu.device, &gpu.queue, quality);
    }
    let started = Instant::now();
    let options = PrepareOptions { shared_toon_dir: toon_dir, max_texture_size: gpu.max_texture_size() };
    let prepared = prepare(&pmx, model_path.parent().unwrap_or(Path::new(".")), &options);
    let prepare_time = started.elapsed();
    for problem in &prepared.problems {
        eprintln!("замечание: {problem}");
    }

    let started = Instant::now();
    let mut model = gpu.renderer.upload(&gpu.device, &gpu.queue, &prepared);
    let motion = match (&vmd_path, demo_pose) {
        (Some(path), _) => Some(pmx_anim::Motion::from_vmd(&mmd_format::vmd::Vmd::from_bytes(&std::fs::read(path)?)?)),
        (None, true) => Some(demo_motion()),
        (None, false) => None,
    };
    if motion.is_some() || physics > 0.0 {
        let rig = pmx_anim::Rig::new(&pmx);
        let mut staged = rig.begin(&pmx, motion.as_ref(), frame, &[]);
        if physics > 0.0 {
            // Модель стоит в позе, а тела оседают под своим весом.
            let bones = staged.globals();
            let mut world = pmx_physics::World::new(&pmx, &bones);
            let started = Instant::now();
            let mut steps = 0;
            for _ in 0..(physics * 60.0).round() as usize {
                steps += world.advance(&bones, 1.0 / 60.0);
            }
            let (bodies, joints) = world.counts();
            eprintln!("физика: тел {bodies}, соединений {joints}, шагов {steps} за {:.1} мс", started.elapsed().as_secs_f64() * 1000.0);
            world.drive(&mut staged);
        }
        let pose = staged.finish();
        let vertices: Vec<pmx_render::MeshVertex> = pmx_anim::deform(&pmx, &pose)
            .iter()
            .zip(&pmx.vertices)
            .map(|(d, v)| pmx_render::MeshVertex { position: d.position, normal: d.normal, uv: d.uv, uv1: d.uv1, edge_scale: v.edge_scale })
            .collect();
        gpu.renderer.write_vertices(&gpu.queue, &model, &vertices);
        let shown = pmx_render::bones::BoneView { pose: Some(&pose.global), ..Default::default() };
        gpu.renderer.set_bones(&gpu.device, &mut model, &pmx_render::bones::bone_handles(&pmx, &shown));
    }
    let mut camera = Camera::default();
    camera.frame(model.bounds.0, model.bounds.1, width as f32 / height as f32);
    camera.yaw = yaw.to_radians();
    camera.pitch = pitch.to_radians();
    camera.distance /= zoom;
    if let Some(h) = look_height {
        camera.target.y = model.bounds.0.y + (model.bounds.1.y - model.bounds.0.y) * h;
    }
    if let Some(fov) = fov {
        camera.set_fov(fov.to_radians());
    }
    if let Some(eye) = eye {
        camera.place(eye.into(), at.into(), pmx_anim::glam::Vec3::Y);
    }
    let mut target = pmx_render::RenderTarget::new(&gpu.device, width, height);
    if old {
        (settings.ground_shadow, settings.background) = (true, [30.0 / 255.0; 3]);
        settings.light_color = [0.5; 3];
        settings.classic = Some(pmx_render::classic::Classic { ambient: [1.0; 3], shadow: Some(look), ..Default::default() });
        gpu.renderer.prepare_shadow(&gpu.device, &mut target, &look);
    }
    let pixels = pmx_render::read_back(&gpu.device, &gpu.queue, &target, |encoder| {
        gpu.renderer.render(&gpu.queue, encoder, &target, &camera, Some(&model), &settings);
    })?;
    let draw = started.elapsed();

    image::save_buffer(out_path, &pixels, width, height, image::ColorType::Rgba8)?;
    println!(
        "{}: чтение {:.0} мс, подготовка и текстуры ({} шт.) {:.0} мс, видеокарта {:.0} мс [{}]",
        out_path,
        read.as_secs_f64() * 1e3,
        prepared.textures.len(),
        prepare_time.as_secs_f64() * 1e3,
        draw.as_secs_f64() * 1e3,
        gpu.adapter_name
    );
    Ok(())
}

/// Пробная поза по стандартным костям MMD: наклон, руки вниз, поднятая нога, поворот головы.
fn demo_motion() -> pmx_anim::Motion {
    use mmd_format::vmd::{BoneKey, Vmd};
    use pmx_anim::glam::Quat;
    let key = |name: &str, position: [f32; 3], rotation: Quat| BoneKey {
        name: name.into(),
        frame: 0,
        position,
        rotation: rotation.to_array(),
        interpolation: [20; 64],
    };
    let still = [0.0; 3];
    pmx_anim::Motion::from_vmd(&Vmd {
        bones: vec![
            key("上半身", still, Quat::from_rotation_x(0.25)),
            key("頭", still, Quat::from_rotation_y(0.6)),
            key("左腕", still, Quat::from_rotation_z(0.9)),
            key("右腕", still, Quat::from_rotation_z(-0.6)),
            key("右ひじ", still, Quat::from_rotation_y(1.2)),
            key("左足ＩＫ", [0.0, 5.0, -3.0], Quat::IDENTITY),
            key("右足ＩＫ", [-1.5, 0.0, 1.0], Quat::IDENTITY),
        ],
        ..Vmd::default()
    })
}
