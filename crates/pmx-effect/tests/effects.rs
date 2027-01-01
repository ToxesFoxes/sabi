//! Эффекты рисуются настоящим Direct3D 9, но в память: окон тест не открывает.
#![cfg(windows)]

use std::path::{Path, PathBuf};
use std::rc::Rc;

use mmd_format::pmx::Pmx;
use pmx_effect::{Check, Cloth, Control, Effect, Engine, Frame, Look, Object, Order, Paint, Pointer};
use pmx_render::glam::{Mat4, Vec3};
use pmx_render::{Camera, FrameSettings, Headless, Lens, LineVertex, PrepareOptions, PreparedModel, Sun, prepare};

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
        let mut engine = Engine::new().map_err(|e| assert!(!e.contains("error"), "свой эффект не собрался: {e}")).ok()?;
        let model = prepare(&ball(), Path::new("."), &PrepareOptions::default());
        engine.set_geometry(0, &model.vertices, &[], &model.indices).unwrap();
        engine.set_materials(0, &model.materials);
        for (key, image) in &model.textures {
            if let Some(image) = image {
                engine.set_texture(0, *key, image).unwrap();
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

    /// Шар с этим эффектом и, если есть, эффект всего кадра.
    fn draw(&mut self, paint: Paint, scene: Option<Rc<Effect>>, change: impl FnOnce(&mut Frame)) -> Vec<u8> {
        let mut objects = vec![Object { paint, ..object(0, "шар.pmx") }];
        objects.extend(scene.map(|e| Object { scene: Some(e), ..object(9, "кадр.x") }));
        self.stage(&objects, change)
    }

    fn stage<'a>(&mut self, objects: &'a [Object<'a>], change: impl FnOnce(&mut Frame<'a>)) -> Vec<u8> {
        let mut frame = Frame { objects, ..frame(SIZE, &self.camera) };
        frame.background = [0.0, 0.0, 1.0];
        frame.light_direction = Vec3::new(-0.5, -1.0, 0.5);
        frame.light_color = [0.6; 3];
        change(&mut frame);
        self.engine.render(&frame).unwrap()
    }
}

fn object(mesh: u32, name: &str) -> Object<'_> {
    Object {
        mesh,
        name,
        accessory: name.ends_with(".x"),
        shown: true,
        world: Mat4::IDENTITY,
        away: false,
        hidden: &[],
        masked: &[],
        additive: false,
        ground_shadow: false,
        cast_shadow: true,
        paint: Paint::Plain,
        scene: None,
        control: &|name| (name == "центр").then_some(Control::Bone(Mat4::from_translation(Vec3::Y))),
        attached: None,
    }
}

fn frame(size: u32, camera: &Camera) -> Frame<'static> {
    Frame {
        width: size,
        height: size,
        lens: Lens::from_camera(camera, 1.0),
        background: [1.0; 3],
        cloths: &[],
        lines: &[],
        light_direction: Vec3::NEG_Y,
        light_color: [0.6; 3],
        shadow: None,
        ground_shadow: None,
        smooth: true,
        wireframe: false,
        late: false,
        edges: false,
        ghost: false,
        edge_source: Default::default(),
        edge_scale: 1.0,
        time: 0.0,
        elapsed: 0.0,
        motion_time: 0.0,
        motion_elapsed: 0.0,
        pointer: Pointer::default(),
        objects: &[],
        before_ground: 0,
        aside: &|_, _, _| None,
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
        let (min, max) = stand.model.bounds;
        let ours = stand.draw(Paint::Plain, None, |f| {
            f.shadow = shadow.then(|| Sun::around(f.light_direction, (min + max) * 0.5, min.distance(max) * 0.65));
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
    let picture = stand.draw(Paint::One(effect), None, |f| f.time = 0.5);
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

/// Хозяин карты и эффект, который на неё только ссылается: без единой пометки о размере.
const OWNER: &str = r#"
float4x4 M : WORLDVIEWPROJECTION;
shared texture LinkedMap : OFFSCREENRENDERTARGET < int Width = 32; int Height = 32; float4 ClearColor = {1, 0.5, 0, 1}; string DefaultEffect = "* = hide;"; >;
float4 VS(float4 p : POSITION) : POSITION { return mul(p, M); }
float4 PS() : COLOR { return float4(0, 0, 1, 1); }
technique A { pass P { VertexShader = compile vs_2_0 VS(); PixelShader = compile ps_2_0 PS(); } }
"#;
const GUEST: &str = r#"
float4x4 M : WORLDVIEWPROJECTION;
shared texture LinkedMap : OFFSCREENRENDERTARGET;
sampler S = sampler_state { texture = <LinkedMap>; MINFILTER = POINT; MAGFILTER = POINT; };
float4 VS(float4 p : POSITION) : POSITION { return mul(p, M); }
float4 PS() : COLOR { return tex2D(S, float2(0.5, 0.5)); }
technique A { pass P { VertexShader = compile vs_2_0 VS(); PixelShader = compile ps_2_0 PS(); } }
"#;

#[test]
fn a_shared_map_belongs_to_the_effect_that_describes_it() {
    let Some(mut stand) = Stand::new("linked") else { return };
    let owner = stand.engine.load(&stand.write("owner.fx", OWNER)).unwrap();
    let guest = stand.engine.load(&stand.write("guest.fx", GUEST)).unwrap();
    let place = |x: f32| Mat4::from_translation(Vec3::new(x, 0.0, 0.0)) * Mat4::from_scale(Vec3::splat(0.5));
    let ball = |x: f32, effect: &Rc<Effect>| Object { world: place(x), paint: Paint::One(effect.clone()), ..object(0, "шар.pmx") };
    // Порядок объектов не важен.
    for objects in [[ball(-5.0, &guest), ball(5.0, &owner)], [ball(5.0, &owner), ball(-5.0, &guest)]] {
        let picture = stand.stage(&objects, |_| ());
        assert!(close(at(&picture, 38, 100), [255, 128, 0], 3), "{:?}", at(&picture, 38, 100));
        assert!(close(at(&picture, 162, 100), [0, 0, 255], 3));
    }
}

#[test]
fn a_scene_effect_processes_the_picture() {
    let Some(mut stand) = Stand::new("scene") else { return };
    stand.write("side.fx", SIDE);
    let object = stand.engine.load(&stand.write("object.fx", OBJECT)).unwrap();
    let scene = stand.engine.load(&stand.write("scene.fx", SCENE)).unwrap();
    assert_eq!((scene.order, scene.problems.clone()), (Order::After, vec![]));
    let picture = stand.draw(Paint::Each(vec![Some(object)]), Some(scene), |f| f.time = 0.5);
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
    engine.set_geometry(0, &model.vertices, &[], &model.indices).unwrap();
    engine.set_materials(0, &model.materials);
    for (key, image) in &model.textures {
        if let Some(image) = image {
            engine.set_texture(0, *key, image).unwrap();
        }
    }
    let camera = Camera { target: Vec3::new(0.0, 10.0, 0.0), distance: 45.0, ..Camera::default() };
    let (width, height) = (900, 900);
    let show = FrameSettings { show_grid: false, ..FrameSettings::default() };
    let objects = [object(0, "Ciri")];
    let frame = Frame {
        background: show.background,
        light_direction: show.light_direction,
        light_color: show.light_color,
        objects: &objects,
        ..frame(width, &camera)
    };
    engine.render(&frame).unwrap();
    let start = std::time::Instant::now();
    for _ in 0..10 {
        engine.pose(0, &model.vertices).unwrap();
        engine.render(&frame).unwrap();
    }
    eprintln!("кадр: {:.1} мс, вершин {}", start.elapsed().as_secs_f64() * 100.0, model.vertices.len());
    let ours = engine.render(&frame).unwrap();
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

const NAMED: &str = r#"
float4x4 M : WORLDVIEWPROJECTION;
float Size : CONTROLOBJECT < string name = "(self)"; >;
float Si : CONTROLOBJECT < string name = "(self)"; string item = "Si"; >;
float3 Other : CONTROLOBJECT < string name = "b.x"; >;
bool Here : CONTROLOBJECT < string name = "b.x"; >;
float Nowhere : CONTROLOBJECT < string name = "c.x"; >;
shared texture Common : RENDERCOLORTARGET < int Width = 4; int Height = 4; >;
float4 VS(float4 p : POSITION, int i : _INDEX) : POSITION { return mul(p, M) + (i < 0 ? 1 : 0); }
float4 PS() : COLOR { return float4(Size / 20, Here ? Other.x / 10 + Si / 100 : 0, Nowhere / 20, 1); }
technique A < string MMDPass = "object"; > { pass P { VertexShader = compile vs_3_0 VS(); PixelShader = compile ps_3_0 PS(); } }
"#;

const ATTACHED: &str = r#"
float4x4 M : WORLDVIEWPROJECTION;
float3 Center : CONTROLOBJECT < string name = "(AttachedModel)"; string item = "центр"; >;
bool Model : CONTROLOBJECT < string name = "(AttachedModel)"; >;
float4x4 Bone : CONTROLOBJECT < string name = "(AttachedModel)"; string item = "(AttachedBone)"; >;
float4x4 Same : CONTROLOBJECT < string name = "a.pmx"; string item = "(AttachedBone)"; >;
float Alien : CONTROLOBJECT < string name = "(self)"; string item = "(AttachedBone)"; >;
float Unknown : CONTROLOBJECT < string name = "(Nobody)"; >;
float4 VS(float4 p : POSITION) : POSITION { return mul(p, M); }
float4 PS() : COLOR {
    return float4(Model ? Center.y / 4 : 0, Bone._41 / 20 + Same._42 / 20 + Alien, Unknown / 2, 1);
}
technique A < string MMDPass = "object"; > { pass P { VertexShader = compile vs_3_0 VS(); PixelShader = compile ps_3_0 PS(); } }
"#;

/// Аксессуар узнаёт модель и кость, к которым привязан, а без привязки их нет.
#[test]
fn an_accessory_knows_what_it_is_attached_to() {
    let Some(mut stand) = Stand::new("attached") else { return };
    let effect = stand.engine.load(&stand.write("attached.fx", ATTACHED)).unwrap();
    assert!(effect.problems.is_empty(), "{:?}", effect.problems);
    let mut objects = [
        Object { shown: true, away: true, ..object(0, "a.pmx") },
        Object {
            paint: Paint::One(effect),
            attached: Some((0, Mat4::from_translation(Vec3::new(5.0, 10.0, 0.0)))),
            control: &|_| None,
            ..object(0, "b.x")
        },
    ];
    let seen = at(&stand.stage(&objects, |_| ()), 100, 100);
    assert!(close(seen, [64, 191, 128], 3), "{seen:?}");
    objects[1].attached = None;
    let seen = at(&stand.stage(&objects, |_| ()), 100, 100);
    assert!(close(seen, [0, 0, 128], 3), "{seen:?}");
}

/// Эффект рассказывает, что загрузил, показывает свой код, а проверка видеокартой его не портит.
#[test]
fn an_effect_tells_its_story() {
    let Some(mut stand) = Stand::new("story") else { return };
    let side = stand.write("side.fx", SIDE);
    let scene = stand.write("scene.fx", &format!("{SCENE}\ntexture Gone < string ResourceName = \"нет.png\"; >;\n"));
    let loaded = stand.engine.load(&scene).unwrap();
    let story = &loaded.story;
    assert!(story.starts_with(&format!("Loading effect file: {}\n", scene.display())), "{story}");
    assert!(story.contains("\nInfo: new OffScreen RenderTarget: Side\n"), "{story}");
    assert!(story.contains(&format!("\nLoading texture file: {}\n", scene.with_file_name("нет.png").display())), "{story}");
    assert!(story.ends_with(&format!("done.\n\nLoading effect file: {}\ndone.\n\n", side.display())), "{story}");
    assert!(stand.engine.disassemble(&loaded).unwrap().contains("technique"));
    assert!(pmx_effect::about_device().unwrap().contains("\nShaderVersion: vs_3_0, ps_3_0\n"));

    let named = stand.write("named.fx", NAMED);
    let mut pictures = [Check::Any, Check::Device, Check::Shaders].map(|check| {
        stand.engine.check = check;
        let effect = stand.engine.load(&named).unwrap();
        assert!(!effect.story.contains("Error"), "{}", effect.story);
        stand.draw(Paint::One(effect), None, |_| ())
    });
    pictures[1..].iter_mut().for_each(|p| p.truncate(4 * 200 * 110));
    assert!(pictures[1..].iter().all(|p| pictures[0].starts_with(p)));
}

/// Сцена из нескольких объектов: у каждого своё место, а один эффект на всех получает значения того, кого рисует.
#[test]
fn a_stage_of_objects_shares_effects() {
    let Some(mut stand) = Stand::new("stage") else { return };
    let named = stand.engine.load(&stand.write("named.fx", NAMED)).unwrap();
    assert!(named.problems.is_empty(), "{:?}", named.problems);
    let place = |x: f32, size: f32| Mat4::from_translation(Vec3::new(x, 0.0, 0.0)) * Mat4::from_scale(Vec3::splat(size));
    let si = |name: &str| (name == "Si").then_some(Control::Number(20.0));
    let objects = [
        Object { world: place(-5.0, 0.5), paint: Paint::One(named.clone()), ..object(0, "a.pmx") },
        Object { world: place(5.0, 0.8), paint: Paint::One(named.clone()), control: &si, ..object(0, "b.x") },
    ];
    let picture = stand.stage(&objects, |_| ());
    let (left, right) = (at(&picture, 38, 100), at(&picture, 162, 100));
    assert!(close(left, [6, 128, 128], 3), "{left:?}");
    assert!(close(right, [10, 128 + 51, 128], 3), "{right:?}");
    assert_eq!(at(&picture, 100, 30), [0, 0, 255]);

    // Невидимый объект не рисуется, и эффекты об этом знают.
    let mut objects = objects;
    objects[1].shown = false;
    let picture = stand.stage(&objects, |_| ());
    assert_eq!(at(&picture, 162, 100), [0, 0, 255]);
    assert!(close(at(&picture, 38, 100), [6, 0, 128], 3));

    // Сторонний кадр эффекта всего кадра: правило эффекта, а поверх него — назначение человека.
    stand.write("side.fx", SIDE);
    let scene = stand.engine.load(&stand.write("scene.fx", SCENE)).unwrap();
    assert_eq!(scene.asides().map(|a| a.0).collect::<Vec<_>>(), ["Side"]);
    let objects = [object(0, "шар.pmx"), Object { scene: Some(scene), ..object(9, "кадр.x") }];
    let usual = stand.stage(&objects, |_| ());
    let hidden = stand.stage(&objects, |f| f.aside = &|owner, name, i| ((owner, name, i) == (1, "Side", 0)).then_some(None));
    // Шар в стороннем кадре красный; без него там зелёная очистка.
    let (usual, hidden) = (at(&usual, 100, 100), at(&hidden, 100, 100));
    assert!(usual[0] > hidden[0] + 80 && hidden[1] > usual[1].saturating_add(40), "{usual:?} {hidden:?}");

    // Один скрытый материал: в стороннем кадре его нет, а в самом он остаётся. И наоборот.
    let look = |_: usize, name: &str, i: usize| (name == "Side" && i == 0).then(|| Some(Look { paint: Paint::Plain, hidden: vec![true] }));
    let covered = stand.stage(&objects, |f| f.aside = &look);
    assert_eq!(at(&covered, 100, 100), hidden);
    let mut masked = objects;
    masked[0].masked = &[true];
    let masked = at(&stand.stage(&masked, |_| ()), 100, 100);
    assert!(masked != usual && masked[0] > hidden[0], "{masked:?}");

    // Подложка и линии лежат позади объектов.
    stand.engine.set_cloth(0, (1, 1), &[255, 0, 0, 255]).unwrap();
    let cloth = [Cloth { slot: 0, at: [0.0, 0.0], size: [100.0, 200.0] }];
    let line = [[-20.0, 6.0, 0.0], [20.0, 6.0, 0.0]].map(|position| LineVertex { position, color: [0.0, 1.0, 0.0, 1.0] });
    let picture = stand.stage(&[object(0, "шар.pmx")], |f| (f.cloths, f.lines) = (&cloth, &line));
    assert_eq!((at(&picture, 20, 150), at(&picture, 180, 150)), ([255, 0, 0], [0, 0, 255]));
    assert!((0..60).any(|y| at(&picture, 150, y)[1] > 60), "линия нарисована");
    assert_ne!(at(&picture, 95, 100), [255, 0, 0], "шар поверх подложки");
}

const PASSES: &str = r#"
float4x4 M : WORLDVIEWPROJECTION;
float4 EgColor;
float4 VS(float4 p : POSITION) : POSITION { return mul(p, M); }
float4 Red() : COLOR { return float4(1, 0, 0, 1); }
float4 Own() : COLOR { return float4(0, EgColor.g, 0, 1); }
technique A < string MMDPass = "object"; > { pass P { VertexShader = compile vs_3_0 VS(); PixelShader = compile ps_3_0 Red(); } }
technique B < string MMDPass = "object_ss"; > { pass P { VertexShader = compile vs_3_0 VS(); PixelShader = compile ps_3_0 Own(); } }
"#;

/// Проходом с тенью MMD рисует и те материалы, что тень не принимают; решает выключатель у всего объекта.
/// Прозрачный целиком материал модели не рисуется, а аксессуара — рисуется: точки красит его эффект.
#[test]
fn passes_and_hidden_materials_are_chosen_like_in_mmd() {
    let Some(mut stand) = Stand::new("passes") else { return };
    let effect = stand.engine.load(&stand.write("passes.fx", PASSES)).unwrap();
    let shadow = |f: &mut Frame| f.shadow = Some(Sun::around(f.light_direction, Vec3::ZERO, 8.0));
    let mut materials = stand.model.materials.clone();
    materials[0].receive_shadow = false;
    stand.engine.set_materials(0, &materials);
    // 0,4 × 0,6 + 0,1 — цвет, который MMD зовёт в своих шейдерах EgColor.
    let lit = [0, 87, 0];
    let picture = stand.draw(Paint::One(effect.clone()), None, shadow);
    assert!(close(at(&picture, 100, 100), lit, 2), "{:?}", at(&picture, 100, 100));
    assert_eq!(at(&stand.draw(Paint::One(effect.clone()), None, |_| ()), 100, 100), [255, 0, 0]);
    materials[0].shaded = false;
    stand.engine.set_materials(0, &materials);
    assert_eq!(at(&stand.draw(Paint::One(effect.clone()), None, shadow), 100, 100), [255, 0, 0]);

    materials[0].diffuse[3] = 0.0;
    stand.engine.set_materials(0, &materials);
    let mut seen = |name| {
        let objects = [Object { paint: Paint::One(effect.clone()), ..object(0, name) }];
        at(&stand.stage(&objects, |_| ()), 100, 100)
    };
    assert_eq!(seen("шар.pmx"), [0, 0, 255]);
    assert_eq!(seen("шар.x"), [255, 0, 0]);
}

const SMALL: &str = r#"
float Script : STANDARDSGLOBAL < string ScriptClass = "scene"; string ScriptOrder = "postprocess"; > = 0.8;
float2 Size : VIEWPORTPIXELSIZE;
texture Depth : RENDERDEPTHSTENCILTARGET;
texture Small : RENDERCOLORTARGET < float2 ViewPortRatio = {0.25, 0.25}; >;
sampler S = sampler_state { texture = <Small>; };
void VS(float4 p : POSITION, float2 t : TEXCOORD0, out float4 o : POSITION, out float2 u : TEXCOORD0) { o = p; u = t; }
float4 Write() : COLOR { return float4(Size / 255, 0, 1); }
float4 Read(float2 u : TEXCOORD0) : COLOR { return tex2D(S, u); }
technique T < string Script = "RenderColorTarget0=Small; Pass=A; RenderColorTarget0=; Pass=B;"; > {
    pass A < string Script = "Draw=Buffer;"; > { AlphaBlendEnable = false; VertexShader = compile vs_3_0 VS(); PixelShader = compile ps_3_0 Write(); }
    pass B < string Script = "Draw=Buffer;"; > { AlphaBlendEnable = false; ZEnable = false; VertexShader = compile vs_3_0 VS(); PixelShader = compile ps_3_0 Read(); }
}
"#;

/// Размер окна в эффекте — это размер кадра, даже когда рисуют в маленькую картинку: иначе размытие расползается.
#[test]
fn the_viewport_size_does_not_follow_the_target() {
    let Some(mut stand) = Stand::new("small") else { return };
    let effect = stand.engine.load(&stand.write("small.fx", SMALL)).unwrap();
    assert!(effect.problems.is_empty(), "{:?}", effect.problems);
    let picture = stand.draw(Paint::Plain, Some(effect), |_| ());
    assert!(close(at(&picture, 100, 100), [SIZE as u8, SIZE as u8, 0], 1), "{:?}", at(&picture, 100, 100));
}

/// Сборка в стороне: включения, сохранение на диск и замена изменившихся файлов.
#[test]
fn effects_are_compiled_aside_and_kept() {
    use pmx_effect::Compiler;
    let folder = std::env::temp_dir().join(format!("sabi-сборка-{}", std::process::id()));
    let kept = folder.join("готовое");
    std::fs::create_dir_all(folder.join("части")).unwrap();
    let write = |name: &str, text: &str| std::fs::write(folder.join(name), text).unwrap();
    let technique = "technique T { pass P { PixelShader = compile ps_2_0 PS(); } }";
    write("части/a.fxsub", "#include \"b.fxsub\"");
    write("части/b.fxsub", "float4 PS() : COLOR { return 0.5; }");
    write("side.fx", &format!("#include \"части/a.fxsub\"\n{technique}"));
    let target = "texture Map : OFFSCREENRENDERTARGET < string DefaultEffect = \"self = hide; * = side.fx\"; >;";
    write("main.fx", &format!("{target}\n#include \"части/a.fxsub\"\n{technique}"));
    let (main, side) = (folder.join("main.fx"), folder.join("side.fx"));
    let wake: pmx_effect::Wake = std::sync::Arc::new(|| ());
    let wait = |c: &std::sync::Arc<Compiler>| {
        while !c.ready(&main, &wake) {
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    };
    let first = Compiler::new(Some(kept.clone())).unwrap();
    wait(&first);
    let ready = first.get(&main);
    assert!(ready.code.is_ok(), "{:?}", ready.code.as_ref().err());
    assert_eq!(ready.nested, std::slice::from_ref(&side));
    assert_eq!(std::fs::read_dir(&kept).unwrap().count(), 2, "сохранены оба");
    assert!(!first.refresh(&main));

    // Другой запуск берёт готовое, пока включённый файл прежний.
    let again = Compiler::new(Some(kept.clone())).unwrap();
    assert_eq!(again.get(&main).code, ready.code);
    write("части/b.fxsub", "float4 PS() : COLOR { return wrong; }");
    assert!(again.refresh(&main));
    wait(&again);
    // Порядок эффекта узнаётся и без рисования, и у сохранённого, и у изменившегося файла.
    let post = "float S : STANDARDSGLOBAL < string ScriptClass = \"scene\"; string ScriptOrder = \"postprocess\"; > = 0.8;";
    let plain = "float4 PS() : COLOR { return 0.5; }";
    write("post.fx", &format!("{post}\n{plain}\n{technique}"));
    let after = folder.join("post.fx");
    assert_eq!(again.order(&after), Ok(Order::After));
    assert_eq!(Compiler::new(Some(kept.clone())).unwrap().order(&after), Ok(Order::After));
    write("post.fx", &format!("{plain}\n{technique}"));
    assert_eq!(again.order(&after), Ok(Order::Object));
    assert!(again.refresh(&after), "рисующий ещё узнает, что файл изменился");
    assert!(again.order(&side).is_err());
    let error = again.get(&side).code.clone().unwrap_err();
    assert!(error.contains("error X3") && error.contains("b.fxsub("), "{error}");
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn the_shadow_map_does_not_replace_the_picture_of_an_effect() {
    let Some(mut stand) = Stand::new("slot") else { return };
    // Своя картинка в первой ячейке: MMD держит там карту теней, но эффект её перекрывает.
    let own = stand.write(
        "own.fx",
        "float4x4 m : WORLDVIEWPROJECTION;
        texture Paint : RENDERCOLORTARGET<int Width=4; int Height=4;>;
        texture Depth : RENDERDEPTHSTENCILTARGET<int Width=4; int Height=4;>;
        sampler S = sampler_state { texture = <Paint>; };
        float4 Green = float4(0, 1, 0, 1);
        float4 vs(float4 p : POSITION) : POSITION { return mul(p, m); }
        float4 ps() : COLOR { return tex2D(S, float2(0.5, 0.5)); }
        technique A<string MMDPass=\"object_ss\"; string Script=\"RenderColorTarget0=Paint;RenderDepthStencilTarget=Depth;\"
            \"ClearSetColor=Green;Clear=Color;RenderColorTarget0=;RenderDepthStencilTarget=;Pass=P;\";> {
            pass P { VertexShader = compile vs_3_0 vs(); PixelShader = compile ps_3_0 ps(); }
        }",
    );
    // А безымянный сэмплер первой ячейки видит саму карту.
    let theirs = stand.write(
        "map.fx",
        "float4x4 m : WORLDVIEWPROJECTION; sampler S : register(s0);
        float4 vs(float4 p : POSITION) : POSITION { return mul(p, m); }
        float4 ps() : COLOR { return float4(tex2D(S, float2(0.01, 0.01)).r > 0.9, 0, 0, 1); }
        technique A<string MMDPass=\"object_ss\";> { pass P { VertexShader = compile vs_3_0 vs(); PixelShader = compile ps_3_0 ps(); } }",
    );
    for (path, wanted) in [(own, [0, 255, 0]), (theirs, [255, 0, 0])] {
        let effect = stand.engine.load(&path).unwrap();
        let picture = stand.draw(Paint::One(effect), None, |f| f.shadow = Some(Sun::around(f.light_direction, Vec3::ZERO, 20.0)));
        assert_eq!(at(&picture, SIZE / 2, SIZE / 2), wanted, "{}", path.display());
    }
}

#[test]
fn a_late_frame_is_the_previous_one() {
    let Some(mut stand) = Stand::new("late") else { return };
    let mut corner =
        |blue: f32, late: bool| at(&stand.draw(Paint::Plain, None, |f| (f.background, f.late) = ([0.0, 0.0, blue], late)), 2, 2)[2];
    assert_eq!(corner(1.0, true), 255, "предыдущего ещё нет");
    assert_eq!(corner(0.0, true), 255);
    assert_eq!(corner(1.0, true), 0);
    assert_eq!(corner(0.0, false), 0, "точный кадр не отстаёт");
}

const GHOST: &str = r#"
float4x4 M : WORLDVIEWPROJECTION;
bool transp;
float4 VS(float4 p : POSITION) : POSITION { return mul(p, M); }
float4 PS() : COLOR { return transp ? float4(1, 0, 0, 1) : float4(0, 1, 0, 1); }
technique A < string MMDPass = "object"; > { pass P { VertexShader = compile vs_2_0 VS(); PixelShader = compile ps_2_0 PS(); } }
"#;

/// Сеткой рисуется и эффект объекта, а эффект всего кадра обрабатывает уже готовую сетку целиком.
#[test]
fn a_wireframe_keeps_the_effects() {
    let Some(mut stand) = Stand::new("wire") else { return };
    stand.write("side.fx", SIDE);
    let object = stand.engine.load(&stand.write("object.fx", OBJECT)).unwrap();
    let scene = stand.engine.load(&stand.write("scene.fx", SCENE)).unwrap();
    let count =
        |picture: &[u8], wanted: &dyn Fn([u8; 3]) -> bool| (0..SIZE * SIZE).filter(|i| wanted(at(picture, i % SIZE, i / SIZE))).count();
    // Фон синий, у шара с эффектом красного много.
    let red = |c: [u8; 3]| c[0] > 60;
    let mut drawn = |wireframe| {
        let paint = Paint::Each(vec![Some(object.clone())]);
        count(&stand.draw(paint, None, |f| (f.time, f.wireframe) = (0.5, wireframe)), &red)
    };
    let (filled, hollow) = (drawn(false), drawn(true));
    assert!(hollow > 200 && hollow < filled * 4 / 5, "{hollow} из {filled}");
    assert_eq!(drawn(false), filled, "заливка возвращается");
    let picture = stand.draw(Paint::Plain, Some(scene), |f| f.wireframe = true);
    assert_eq!(at(&picture, 2, 2), [255, 255, 255], "весь кадр обработан: чёрная очистка стала белой");
}

/// Контуры ложатся после всех моделей и не рисуются у тех, чей цвет складывается; тень на полу есть и при низком свете.
#[test]
fn outlines_and_shadows_follow_mmd() {
    let Some(mut stand) = Stand::new("outlines") else { return };
    stand.model.materials[0].edge = true;
    (stand.model.materials[0].edge_size, stand.model.materials[0].edge_color) = (4.0, [0.0, 1.0, 0.0, 1.0]);
    let wall = pmx_render::MaterialDesc { edge: false, diffuse: [0.0, 0.0, 0.0, 0.5], ..stand.model.materials[0].clone() };
    stand.engine.set_materials(0, &stand.model.materials);
    stand.engine.set_geometry(1, &stand.model.vertices, &[], &stand.model.indices).unwrap();
    stand.engine.set_materials(1, &[wall]);
    // Полупрозрачный шар побольше накрывает первый целиком.
    let cover = |name| Object { world: Mat4::from_scale(Vec3::splat(1.6)), ..object(1, name) };
    let green = |picture: &[u8]| (0..SIZE * SIZE).filter(|i| at(picture, i % SIZE, i / SIZE)[1] > 100).count();
    let mut edged = |objects: &[Object]| green(&stand.stage(objects, |f| f.edges = true));
    assert!(edged(&[object(0, "a.pmx")]) > 100);
    assert_eq!(edged(&[Object { additive: true, ..object(0, "a.pmx") }]), 0, "сложение цвета");
    assert_eq!(edged(&[object(0, "a.pmx"), cover("b.pmx")]), 0, "контур рисуется после второй модели и за ней не виден");
    assert!(edged(&[object(0, "a.pmx"), cover("b.x")]) > 100, "аксессуар рисуется после контура");

    stand.camera.look_from(0.0, 60.0);
    let objects = [Object { ground_shadow: true, world: Mat4::from_translation(Vec3::Y * 2.0), ..object(0, "a.pmx") }];
    let mut shadow = |y: f32| {
        let picture = stand.stage(&objects, |f| {
            (f.light_direction, f.ground_shadow) = (Vec3::new(1.0, y, 0.0), Some([1.0, 1.0, 0.0, 1.0]));
        });
        (0..SIZE * SIZE).filter(|i| at(&picture, i % SIZE, i / SIZE) == [255, 255, 0]).count()
    };
    assert!(shadow(-0.03) > 300, "свет почти вдоль пола");
    assert_eq!(shadow(0.03), 0);

    let effect = stand.engine.load(&stand.write("ghost.fx", GHOST)).unwrap();
    for (name, ghost, color) in [("a.pmx", false, [0, 255, 0]), ("a.pmx", true, [255, 0, 0]), ("a.x", true, [0, 255, 0])] {
        let objects = [Object { paint: Paint::One(effect.clone()), ..object(0, name) }];
        assert_eq!(at(&stand.stage(&objects, |f| f.ghost = ghost), 100, 100), color, "{name}, {ghost}");
    }
}

/// Сценарий без учёта регистра рисует в одну грань кубической картинки, а читаются все.
const CUBE: &str = r#"
float4x4 M : WORLDVIEWPROJECTION;
float3 Way;
textureCUBE Box : RENDERCOLORTARGET < int Width = 8; int Height = 4; string Format = "A8R8G8B8"; >;
texture Z : RENDERDEPTHSTENCILTARGET < int Width = 8; int Height = 8; >;
samplerCUBE S = sampler_state { texture = <Box>; MINFILTER = POINT; MAGFILTER = POINT; };
float4 Red = float4(1, 0, 0, 1);
float4 Green = float4(0, 1, 0, 1);
float4 VS(float4 p : POSITION) : POSITION { return mul(p, M); }
float4 Seen() : COLOR { return float4(texCUBE(S, float3(1, 0, 0)).r, texCUBE(S, float3(0, 0, 1)).g, texCUBE(S, float3(-1, 0, 0)).r, 1); }
technique A < string Script =
    "rendercolortarget0=Box[0];renderdepthstenciltarget=Z;clearsetcolor=Red;clear=color;"
    "RENDERCOLORTARGET=Box[4];ClearSetColor=Green;Clear=Color;RenderColorTarget0=;RenderDepthStencilTarget=;pass=P;"; > {
    pass P { VertexShader = compile vs_3_0 VS(); PixelShader = compile ps_3_0 Seen(); }
}
"#;

#[test]
fn scripts_draw_into_faces_of_a_cube() {
    let Some(mut stand) = Stand::new("cube") else { return };
    stand.engine.check = Check::Device;
    let effect = stand.engine.load(&stand.write("cube.fx", CUBE)).unwrap();
    let picture = stand.draw(Paint::One(effect), None, |_| ());
    assert_eq!(at(&picture, 100, 100), [255, 255, 0], "грань +X красная, +Z зелёная, а третья пуста");
}

/// Три техники одного цвета каждая; `list` — что о них сказано в `STANDARDSGLOBAL`.
fn colored(list: &str, script: &str) -> String {
    format!(
        "float4x4 M : WORLDVIEWPROJECTION; float S : STANDARDSGLOBAL < {list} > = 0.8;
        float4 VS(float4 p : POSITION) : POSITION {{ return mul(p, M); }}
        float4 PS(uniform float4 c) : COLOR {{ return c; }}
        technique Red < string MMDPass = \"object\"; string Script = \"{script}\"; > {{
            pass P {{ VertexShader = compile vs_3_0 VS(); PixelShader = compile ps_3_0 PS(float4(1, 0, 0, 1)); }} }}
        technique Green {{ pass P {{ VertexShader = compile vs_3_0 VS(); PixelShader = compile ps_3_0 PS(float4(0, 1, 0, 1)); }} }}"
    )
}

#[test]
fn only_listed_techniques_are_used() {
    let Some(mut stand) = Stand::new("listed") else { return };
    let plain = at(&stand.draw(Paint::Plain, None, |_| ()), 100, 100);
    for (i, (list, wanted)) in [
        ("string Script = \"technique = Green; Technique=Red;\";", [0, 255, 0]),
        ("string Script = \"Technique=Technique?None:Red;\";", [255, 0, 0]),
        ("string ScriptOutput = \"color\";", [255, 0, 0]),
        // Список есть, но пуст: техник у эффекта нет, и рисует обычный вид.
        ("string Script = \"\";", plain),
    ]
    .into_iter()
    .enumerate()
    {
        let effect = stand.engine.load(&stand.write(&format!("{i}.fx"), &colored(list, "Pass=P;"))).unwrap();
        let warned = effect.story.contains("Warning: unknown technique name: None  (parameter: S)\n");
        assert_eq!(warned, i == 1, "{}", effect.story);
        assert_eq!(at(&stand.draw(Paint::One(effect), None, |_| ()), 100, 100), wanted, "{list}");
    }
}

/// Сценарий техники, в котором выполнять нечего, не рисует ничего, а техника без сценария рисует все проходы.
#[test]
fn an_empty_script_of_a_technique_draws_nothing() {
    let Some(mut stand) = Stand::new("empty") else { return };
    for (i, script) in ["Pass=P;", "", "Sing=Song;"].into_iter().enumerate() {
        let effect = stand.engine.load(&stand.write(&format!("{i}.fx"), &colored("", script))).unwrap();
        let picture = stand.draw(Paint::One(effect), None, |_| ());
        let wanted = if i == 0 { [255, 0, 0] } else { at(&picture, 2, 2) };
        assert_eq!(at(&picture, 100, 100), wanted, "{script}");
        assert_ne!(at(&picture, 2, 2), [255, 0, 0]);
    }
}

/// Там, где техники выбираются как в MME, эффект с ошибкой в сценарии не загружается; новый вид его берёт.
#[test]
fn an_effect_with_a_broken_script_is_refused_like_in_mme() {
    let Some(mut stand) = Stand::new("refused") else { return };
    for (i, (list, script, error)) in [
        ("string Script = \"Technique=Blue;\";", "", "Error: unknown technique name: Blue  (parameter: S)"),
        ("", "Pass=Q;", "Error: unknown pass name: Q  (technique: Red)"),
        ("", "RenderColorTarget0=None;Pass=P;", "Error: unknown texture name: None  (technique: Red)"),
    ]
    .into_iter()
    .enumerate()
    {
        let path = stand.write(&format!("{i}.fx"), &colored(list, script));
        stand.engine.check = Check::Device;
        assert_eq!(stand.engine.load(&path).err().as_deref(), Some(error));
        stand.engine.check = Check::Any;
        assert!(stand.engine.load(&path).is_ok());
    }
    // Ошибка в технике, которой в списке нет, не мешает.
    stand.engine.check = Check::Device;
    assert!(stand.engine.load(&stand.write("unlisted.fx", &colored("string Script = \"Technique=Green;\";", "Pass=Q;"))).is_ok());
}

/// Проход выполняет весь свой сценарий: выбирает цели, очищает их, рисует там, где сказано, а без `Draw` — нигде.
const STEPS: &str = r#"
float Script : STANDARDSGLOBAL < string ScriptClass = "scene"; string ScriptOrder = "postprocess"; > = 0.8;
float2 Size : VIEWPORTPIXELSIZE;
float4 Red = { 1, 0, 0, 1 };
int Count = 2;
texture First : RENDERCOLORTARGET < float2 ViewPortRatio = {1.0, 1.0}; string Format = "A8R8G8B8"; >;
texture Second : RENDERCOLORTARGET < float2 ViewPortRatio = {1.0, 1.0}; string Format = "A8R8G8B8"; >;
sampler F = sampler_state { texture = <First>; MINFILTER = POINT; MAGFILTER = POINT; };
sampler S = sampler_state { texture = <Second>; MINFILTER = POINT; MAGFILTER = POINT; };
struct V { float4 p : POSITION; float2 uv : TEXCOORD0; };
V VS(float4 p : POSITION, float2 uv : TEXCOORD0) { V o; o.p = p; o.uv = uv + 0.5 / Size; return o; }
// Прозрачность очистки видна в зелёном.
float4 Both(float2 uv : TEXCOORD0) : COLOR { float4 c = uv.x < 0.5 ? tex2D(F, uv) : tex2D(S, uv); return float4(c.r, c.a, c.b, 1); }
float4 Dim() : COLOR { return float4(0.25, 0, 0, 1); }
float4 White() : COLOR { return 1; }
technique T {
    pass Mix < string Script = "RenderColorTarget0=First;Clear=Color;ClearSetColor=Red;RenderColorTarget0=Second;Clear=Color;RenderColorTarget0=;Draw=Buffer;"; > {
        AlphaBlendEnable = false; ZEnable = false; VertexShader = compile vs_3_0 VS(); PixelShader = compile ps_3_0 Both(); }
    pass Twice < string Script = "LoopByCount=Count;Draw=Buffer;LoopEnd=;"; > {
        AlphaBlendEnable = true; SrcBlend = ONE; DestBlend = ONE; ZEnable = false; VertexShader = compile vs_3_0 VS(); PixelShader = compile ps_3_0 Dim(); }
    pass Silent < string Script = "RenderColorTarget0=;"; > {
        AlphaBlendEnable = false; ZEnable = false; VertexShader = compile vs_3_0 VS(); PixelShader = compile ps_3_0 White(); }
}
"#;

#[test]
fn a_pass_follows_its_whole_script() {
    let Some(mut stand) = Stand::new("steps") else { return };
    let effect = stand.engine.load(&stand.write("steps.fx", STEPS)).unwrap();
    assert!(effect.problems.is_empty(), "{:?}", effect.problems);
    let picture = stand.draw(Paint::Plain, Some(effect), |_| ());
    // Пока цвет не назван, очищает цвет самого кадра, прозрачный; потом — названный.
    assert!(close(at(&picture, 50, 100), [128, 0, 255], 2), "{:?}", at(&picture, 50, 100));
    assert!(close(at(&picture, 150, 100), [255, 255, 0], 2), "{:?}", at(&picture, 150, 100));
}
