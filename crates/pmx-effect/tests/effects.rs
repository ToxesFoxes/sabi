//! Эффекты рисуются настоящим Direct3D 9, но в память: окон тест не открывает.
#![cfg(windows)]

use std::path::{Path, PathBuf};

use mmd_format::pmx::Pmx;
use pmx_effect::{Assignment, BoneAt, Engine, Frame, Order, Pointer};
use pmx_render::glam::{Mat4, Vec3};
use pmx_render::{Camera, FrameSettings, Headless, PrepareOptions, PreparedModel, prepare};

const SIZE: u32 = 200;

fn ball() -> Pmx {
    use pmx_doc::primitive::{Figure, FigureOptions, create};
    let mut pmx = Pmx::default();
    let options = FigureOptions { name: "шар".into(), position: [0.0; 3], material: None, bone: false, body: false, soft_body: false };
    create(&mut pmx, &Figure::Sphere { radius: 5.0, slices: 32, stacks: 24 }, &options);
    pmx.materials[0].diffuse = [0.8, 0.4, 0.2, 1.0];
    pmx.materials[0].ambient = [0.2, 0.1, 0.05];
    pmx.materials[0].specular_power = 0.0;
    pmx
}

struct Stand {
    engine: Engine,
    model: PreparedModel,
    camera: Camera,
    dir: PathBuf,
}

impl Stand {
    /// `None` — на машине нет DirectX 9: проверять нечем.
    fn new(name: &str) -> Option<Self> {
        let mut engine = Engine::new().map_err(|e| eprintln!("пропуск: {e}")).ok()?;
        let model = prepare(&ball(), Path::new("."), &PrepareOptions::default());
        engine.set_geometry(&model.vertices, &[], &model.indices).unwrap();
        engine.set_materials(&model.materials);
        for (key, image) in &model.textures {
            if let Some(image) = image {
                engine.set_texture(*key, image).unwrap();
            }
        }
        let dir = std::env::temp_dir().join(format!("pmx-effect-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        Some(Self { engine, model, camera: Camera { target: Vec3::ZERO, distance: 30.0, ..Camera::default() }, dir })
    }

    fn write(&self, name: &str, text: &str) -> PathBuf {
        let path = self.dir.join(name);
        std::fs::write(&path, text).unwrap();
        path
    }

    fn draw(&mut self, with: &Assignment, change: impl FnOnce(&mut Frame)) -> Vec<u8> {
        let mut frame = Frame {
            width: SIZE,
            height: SIZE,
            camera: &self.camera,
            background: [0.0, 0.0, 1.0],
            light_direction: Vec3::new(-0.5, -1.0, 0.5),
            light_color: [0.6; 3],
            self_shadow: false,
            ground_shadow: false,
            edges: false,
            edge_scale: 1.0,
            hidden: &[],
            bounds: self.model.bounds,
            time: 0.0,
            elapsed: 0.0,
            motion_time: 0.0,
            pointer: Pointer::default(),
            model_name: "шар.pmx",
            bone: &|name| (name == "центр").then_some(BoneAt { position: Vec3::new(0.0, 1.0, 0.0), matrix: Mat4::IDENTITY }),
            morph: &|_| None,
        };
        change(&mut frame);
        self.engine.render(&frame, with).unwrap()
    }
}

impl Drop for Stand {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Цвет точки: красный, зелёный, синий.
fn at(picture: &[u8], x: u32, y: u32) -> [u8; 3] {
    let i = ((y * SIZE + x) * 4) as usize;
    [picture[i + 2], picture[i + 1], picture[i]]
}

fn close(a: [u8; 3], b: [u8; 3], tolerance: u8) -> bool {
    a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= tolerance)
}

#[test]
fn without_effects_the_picture_matches_the_usual_view() {
    let Some(mut stand) = Stand::new("basic") else { return };
    for shadow in [false, true] {
        let ours = stand.draw(&Assignment::default(), |f| {
            f.self_shadow = shadow;
            f.edges = true;
        });
        let usual = Headless::new().unwrap();
        let gpu = usual.renderer.upload(&usual.device, &usual.queue, &stand.model);
        let settings = FrameSettings {
            background: [0.0, 0.0, 1.0],
            show_grid: false,
            light_color: [0.6; 3],
            self_shadow: shadow,
            ..FrameSettings::default()
        };
        let theirs = usual.render(SIZE, SIZE, &stand.camera, Some(&gpu), &settings).unwrap();
        if let Ok(dir) = std::env::var("PMX_FX_DUMP") {
            let ours: Vec<u8> = ours.chunks(4).flat_map(|c| [c[2], c[1], c[0]]).collect();
            let theirs: Vec<u8> = theirs.chunks(4).flat_map(|c| [c[0], c[1], c[2]]).collect();
            for (n, p) in [("ours", ours), ("theirs", theirs)] {
                std::fs::write(format!("{dir}/{n}.ppm"), [format!("P6 {SIZE} {SIZE} 255\n").into_bytes(), p].concat()).unwrap();
            }
        }
        let far = (0..SIZE * SIZE)
            .filter(|i| {
                let (x, y) = (i % SIZE, i / SIZE);
                let j = (i * 4) as usize;
                !close(at(&ours, x, y), [theirs[j], theirs[j + 1], theirs[j + 2]], 12)
            })
            .count();
        assert!(far < (SIZE * SIZE / 50) as usize, "тень {shadow}: отличаются {far} точек");
        assert_ne!(at(&ours, 100, 100), at(&ours, 2, 2), "шар нарисован");
    }
}

const OBJECT: &str = r#"
float4x4 M : WORLDVIEWPROJECTION;
float4 Paint : DIFFUSE < string Object = "Geometry"; >;
float3 Bone : CONTROLOBJECT < string name = "(self)"; string item = "центр"; >;
bool Alien : CONTROLOBJECT < string name = "other.x"; >;
float T : TIME;
float4 VS(float4 p : POSITION) : POSITION { return mul(p, M); }
float4 PS() : COLOR { return float4(Bone.y * Paint.r, Alien ? 1 : 0.25, T, 1); }
technique A < string MMDPass = "object"; string Subset = "0"; > { pass P { VertexShader = compile vs_2_0 VS(); PixelShader = compile ps_2_0 PS(); } }
technique E < string MMDPass = "edge"; > { }
"#;

#[test]
fn an_object_effect_gets_its_values() {
    let Some(mut stand) = Stand::new("object") else { return };
    let effect = stand.engine.load(&stand.write("object.fx", OBJECT)).unwrap();
    assert_eq!((effect.order, effect.moves()), (Order::Object, true));
    let with = Assignment { materials: vec![Some(effect)], scene: vec![] };
    let picture = stand.draw(&with, |f| f.time = 0.5);
    assert!(close(at(&picture, 100, 100), [204, 64, 128], 2), "{:?}", at(&picture, 100, 100));
    assert_eq!(at(&picture, 2, 2), [0, 0, 255], "вокруг — фон");
    // Ошибка компилятора называет строку.
    let broken = stand.engine.load(&stand.write("broken.fx", "float4 x = ;")).err().unwrap();
    assert!(broken.contains("(1,"), "{broken}");
}

const SCENE: &str = r#"
float Script : STANDARDSGLOBAL < string ScriptOutput = "color"; string ScriptClass = "scene"; string ScriptOrder = "postprocess"; >;
float2 Size : VIEWPORTPIXELSIZE;
float4 Back = { 0, 0, 0, 1 };
float Far = 1;
int Count = 3;
int Index;
texture Scene : RENDERCOLORTARGET < float2 ViewPortRatio = {1.0, 1.0}; string Format = "A8R8G8B8"; >;
texture Depth : RENDERDEPTHSTENCILTARGET < float2 ViewPortRatio = {1.0, 1.0}; >;
texture Side : OFFSCREENRENDERTARGET < int Width = 64; int Height = 64; float4 ClearColor = {0, 1, 0, 1}; string DefaultEffect = "*.pmx = side.fx;"; >;
sampler S = sampler_state { texture = <Scene>; MINFILTER = POINT; MAGFILTER = POINT; };
sampler O = sampler_state { texture = <Side>; MINFILTER = POINT; MAGFILTER = POINT; };
struct V { float4 p : POSITION; float2 uv : TEXCOORD0; };
V VS(float4 p : POSITION, float2 uv : TEXCOORD0) { V o; o.p = p; o.uv = uv + 0.5 / Size; return o; }
float4 Invert(float2 uv : TEXCOORD0) : COLOR { return float4(1 - tex2D(S, uv).rgb, 1); }
float4 Add(float2 uv : TEXCOORD0) : COLOR { return float4(tex2D(O, uv).rgb * Index / 8, 1); }
technique Main < string Script =
    "RenderColorTarget0=Scene; RenderDepthStencilTarget=Depth; ClearSetColor=Back; ClearSetDepth=Far; Clear=Color; Clear=Depth;"
    "ScriptExternal=Color; RenderColorTarget0=; RenderDepthStencilTarget=; Pass=Draw;"
    "LoopByCount=Count; LoopGetIndex=Index; Pass=Glow; LoopEnd=;"; > {
    pass Draw < string Script = "Draw=Buffer;"; > { AlphaBlendEnable = false; ZEnable = false; VertexShader = compile vs_3_0 VS(); PixelShader = compile ps_3_0 Invert(); }
    pass Glow < string Script = "Draw=Buffer;"; > { AlphaBlendEnable = true; SrcBlend = ONE; DestBlend = ONE; ZEnable = false; VertexShader = compile vs_3_0 VS(); PixelShader = compile ps_3_0 Add(); }
}
"#;

const SIDE: &str = r#"
float4x4 M : WORLDVIEWPROJECTION;
float4 VS(float4 p : POSITION) : POSITION { return mul(p, M); }
float4 PS() : COLOR { return float4(1, 0, 0, 1); }
technique A { pass P { VertexShader = compile vs_2_0 VS(); PixelShader = compile ps_2_0 PS(); } }
"#;

#[test]
fn a_scene_effect_processes_the_picture() {
    let Some(mut stand) = Stand::new("scene") else { return };
    stand.write("side.fx", SIDE);
    let object = stand.engine.load(&stand.write("object.fx", OBJECT)).unwrap();
    let scene = stand.engine.load(&stand.write("scene.fx", SCENE)).unwrap();
    assert_eq!((scene.order, scene.problems.clone()), (Order::After, vec![]));
    let with = Assignment { materials: vec![Some(object)], scene: vec![scene] };
    let picture = stand.draw(&with, |f| f.time = 0.5);
    // Шар: (204, 64, 128) наоборот — (51, 191, 127), и трижды добавлен красный сторонний кадр с долями 0, 1/8 и 2/8.
    assert!(close(at(&picture, 100, 100), [51 + 96, 191, 127], 3), "{:?}", at(&picture, 100, 100));
    // Вокруг: чёрная очистка сценария наоборот — белая.
    assert_eq!(at(&picture, 2, 2), [255, 255, 255]);
}

/// Настоящая модель со всеми текстурами выглядит как в обычном виде.
#[test]
fn a_real_model_looks_the_same_as_in_the_usual_view() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../моделька/распаковано/Ciri/osnova/Ciri.pmx");
    let Ok(bytes) = std::fs::read(&path) else { return };
    let Ok(mut engine) = Engine::new() else { return };
    let pmx = Pmx::from_bytes(&bytes).unwrap();
    let model = prepare(&pmx, path.parent().unwrap(), &PrepareOptions::default());
    engine.set_geometry(&model.vertices, &[], &model.indices).unwrap();
    engine.set_materials(&model.materials);
    for (key, image) in &model.textures {
        if let Some(image) = image {
            engine.set_texture(*key, image).unwrap();
        }
    }
    let camera = Camera { target: Vec3::new(0.0, 10.0, 0.0), distance: 45.0, ..Camera::default() };
    let (width, height) = (900, 900);
    let show = FrameSettings { show_grid: false, ..FrameSettings::default() };
    let frame = Frame {
        width,
        height,
        camera: &camera,
        background: show.background,
        light_direction: show.light_direction,
        light_color: show.light_color,
        self_shadow: false,
        ground_shadow: false,
        edges: false,
        edge_scale: 1.0,
        hidden: &[],
        bounds: model.bounds,
        time: 0.0,
        elapsed: 0.0,
        motion_time: 0.0,
        pointer: Pointer::default(),
        model_name: "Ciri",
        bone: &|_| None,
        morph: &|_| None,
    };
    let with = Assignment { materials: vec![None; model.materials.len()], scene: Vec::new() };
    engine.render(&frame, &with).unwrap();
    let start = std::time::Instant::now();
    for _ in 0..10 {
        engine.pose(&model.vertices).unwrap();
        engine.render(&frame, &with).unwrap();
    }
    eprintln!("кадр: {:.1} мс, вершин {}", start.elapsed().as_secs_f64() * 100.0, model.vertices.len());
    let ours = engine.render(&frame, &with).unwrap();
    let ours: Vec<u8> = ours.chunks(4).flat_map(|c| [c[2], c[1], c[0], 255]).collect();
    let usual = Headless::new().unwrap();
    let gpu = usual.renderer.upload(&usual.device, &usual.queue, &model);
    let show = FrameSettings { show_edges: false, self_shadow: false, ground_shadow: false, ..show };
    let theirs = usual.render(width, height, &camera, Some(&gpu), &show).unwrap();
    if let Some(dir) = std::env::var_os("PMX_FX_DUMP") {
        for (name, picture) in [("ciri-fx", &ours), ("ciri-usual", &theirs)] {
            let file = Path::new(&dir).join(name).with_extension("png");
            image::save_buffer(file, picture, width, height, image::ColorType::Rgba8).unwrap();
        }
    }
    // Края сглаживаются и текстуры уменьшаются по-разному, поэтому считаются только заметные расхождения.
    let far = ours.chunks(4).zip(theirs.chunks(4)).filter(|(a, b)| (0..3).any(|i| a[i].abs_diff(b[i]) > 40)).count();
    let share = far as f64 / f64::from(width * height);
    eprintln!("расходится точек: {:.2}%", share * 100.0);
    assert!(share < 0.02, "{share}");
}
