//! Проверки отрисовки на настоящей видеокарте, без окна.
//! На машине без видеокарты эти тесты пропускаются.

use std::path::Path;

use mmd_format::pmx::{Material, MaterialFlags, Pmx, Toon, Vertex};
use pmx_render::bones::{BoneHandle, BoneKind};
use pmx_render::{Camera, FrameSettings, Guest, GuestView, Headless, Layer, LineVertex, ModelGpu, PrepareOptions, prepare};

const SIZE: u32 = 64;

fn gpu() -> Option<Headless> {
    // Устройства создаются по одному: десяток сразу драйвер изредка не переживает.
    static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    match Headless::new() {
        Ok(gpu) => Some(gpu),
        Err(e) => {
            eprintln!("тест пропущен: {e}");
            None
        }
    }
}

/// Квадрат 10×10 лицом к камере, закрашенный ровным цветом без теней.
fn quad(ambient: [f32; 3]) -> Pmx {
    let mut p = Pmx::default();
    let corners = [[-5.0, 0.0], [-5.0, 10.0], [5.0, 10.0], [5.0, 0.0]];
    let uvs = [[0.0, 1.0], [0.0, 0.0], [1.0, 0.0], [1.0, 1.0]];
    for (c, uv) in corners.into_iter().zip(uvs) {
        p.vertices.push(Vertex { position: [c[0], c[1], 0.0], normal: [0.0, 0.0, -1.0], uv, ..Vertex::default() });
    }
    // Обход по часовой стрелке, если смотреть спереди, — лицевая сторона в MMD.
    p.faces = vec![0, 1, 2, 0, 2, 3];
    p.materials.push(Material {
        diffuse: [0.0, 0.0, 0.0, 1.0],
        ambient,
        specular_power: 0.0,
        toon: Toon::Texture(-1),
        index_count: 6,
        ..Material::default()
    });
    p
}

fn camera() -> Camera {
    Camera { target: [0.0, 5.0, 0.0].into(), distance: 30.0, ..Camera::default() }
}

fn settings() -> FrameSettings<'static> {
    FrameSettings { background: [0.0, 0.0, 0.0], show_grid: false, ..FrameSettings::default() }
}

fn centre(pixels: &[u8]) -> [u8; 4] {
    let at = ((SIZE / 2 * SIZE + SIZE / 2) * 4) as usize;
    [pixels[at], pixels[at + 1], pixels[at + 2], pixels[at + 3]]
}

#[test]
fn material_edits_reach_the_screen_without_reloading_the_model() {
    let Some(gpu) = gpu() else { return };
    let dir = std::env::temp_dir().join(format!("pmx-render-gpu-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    image::save_buffer(dir.join("blue.png"), &[0, 0, 255, 255].repeat(4), 2, 2, image::ColorType::Rgba8).unwrap();
    let options = PrepareOptions::default();
    let render = |model: &ModelGpu| centre(&gpu.render(SIZE, SIZE, &camera(), Some(model), &settings()).unwrap());

    let mut pmx = quad([1.0, 0.0, 0.0]);
    let prepared = prepare(&pmx, &dir, &options);
    assert!(prepared.problems.is_empty());
    let mut model = gpu.renderer.upload(&gpu.device, &gpu.queue, &prepared);
    assert_eq!(render(&model), [255, 0, 0, 255], "лицевая сторона видна и закрашена цветом материала");

    // Цвет.
    pmx.materials[0].ambient = [0.0, 1.0, 0.0];
    let problems = gpu.renderer.sync_materials(&gpu.device, &gpu.queue, &mut model, &pmx, &dir, &options);
    assert!(problems.is_empty());
    assert_eq!(render(&model), [0, 255, 0, 255]);

    // Текстура, которой при загрузке у модели не было: читается с диска в момент правки.
    pmx.textures.push("blue.png".into());
    pmx.materials[0].ambient = [1.0, 1.0, 1.0];
    pmx.materials[0].texture = 0;
    let problems = gpu.renderer.sync_materials(&gpu.device, &gpu.queue, &mut model, &pmx, &dir, &options);
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(render(&model), [0, 0, 255, 255]);

    // Морф гасит картинку: половина синего, а при нулевой непрозрачности картинки не видно вовсе.
    let mut painted = pmx_render::describe_materials(&pmx);
    painted[0].tints[0] = [1.0, 1.0, 0.5, 1.0];
    gpu.renderer.write_material_colors(&gpu.queue, &model, &painted);
    assert!((126..=129).contains(&render(&model)[2]), "{:?}", render(&model));
    painted[0].tints[0] = [0.0; 4];
    gpu.renderer.write_material_colors(&gpu.queue, &model, &painted);
    assert_eq!(render(&model), [255, 255, 255, 255]);

    // Файла нет: сообщение об этом, материал рисуется без текстуры.
    pmx.textures.push("нет такого.png".into());
    pmx.materials[0].texture = 1;
    let problems = gpu.renderer.sync_materials(&gpu.device, &gpu.queue, &mut model, &pmx, &dir, &options);
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].contains("нет такого.png"));
    assert_eq!(render(&model), [255, 255, 255, 255]);

    // Полупрозрачность смешивается с фоном.
    pmx.materials[0].texture = -1;
    pmx.materials[0].diffuse[3] = 0.5;
    gpu.renderer.sync_materials(&gpu.device, &gpu.queue, &mut model, &pmx, &dir, &options);
    let [r, g, b, _] = render(&model);
    assert!((126..=129).contains(&r) && r == g && g == b, "ожидался серый, получено {r} {g} {b}");

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn back_faces_are_culled_unless_the_material_is_double_sided() {
    let Some(gpu) = gpu() else { return };
    let options = PrepareOptions::default();
    let mut pmx = quad([1.0, 1.0, 1.0]);
    let mut model = gpu.renderer.upload(&gpu.device, &gpu.queue, &prepare(&pmx, Path::new("."), &options));
    // Камера заходит сзади.
    let behind = Camera { yaw: std::f32::consts::PI, ..camera() };
    let render = |model: &ModelGpu| centre(&gpu.render(SIZE, SIZE, &behind, Some(model), &settings()).unwrap());
    assert_eq!(render(&model), [0, 0, 0, 255], "изнанка односторонней грани не рисуется");

    pmx.materials[0].flags = MaterialFlags::DOUBLE_SIDED;
    gpu.renderer.sync_materials(&gpu.device, &gpu.queue, &mut model, &pmx, Path::new("."), &options);
    assert_eq!(render(&model), [255, 255, 255, 255]);
}

#[test]
fn hidden_materials_and_empty_models_draw_nothing() {
    let Some(gpu) = gpu() else { return };
    let options = PrepareOptions::default();
    let model = gpu.renderer.upload(&gpu.device, &gpu.queue, &prepare(&quad([1.0, 1.0, 1.0]), Path::new("."), &options));
    let hidden = FrameSettings { hidden_materials: &[true], ..settings() };
    assert_eq!(centre(&gpu.render(SIZE, SIZE, &camera(), Some(&model), &hidden).unwrap()), [0, 0, 0, 255]);

    // Пустая модель не должна ронять отрисовку.
    let empty = gpu.renderer.upload(&gpu.device, &gpu.queue, &prepare(&Pmx::default(), Path::new("."), &options));
    assert_eq!(centre(&gpu.render(SIZE, SIZE, &camera(), Some(&empty), &settings()).unwrap()), [0, 0, 0, 255]);
}

#[test]
fn physics_overlays_are_drawn_where_the_bodies_are() {
    use mmd_format::pmx::{BodyMode, BodyShape, RigidBody};
    use pmx_render::shapes;

    let Some(gpu) = gpu() else { return };
    const SIDE: u32 = 128;
    let mut pmx = Pmx::default();
    pmx.rigid_bodies.push(RigidBody {
        shape: BodyShape::Sphere,
        size: [5.0, 0.0, 0.0],
        position: [0.0, 5.0, 0.0],
        mode: BodyMode::Dynamic,
        ..RigidBody::default()
    });
    let mut model = gpu.renderer.upload(&gpu.device, &gpu.queue, &prepare(&pmx, Path::new("."), &PrepareOptions::default()));

    // Самый яркий пиксель в окрестности 5×5 вокруг точки.
    let brightest = |model: &ModelGpu, show_bodies: bool, x: u32, y: u32| {
        let frame = FrameSettings { show_bodies, ..settings() };
        let pixels = gpu.render(SIDE, SIDE, &camera(), Some(model), &frame).unwrap();
        let mut best = [0u8; 3];
        for py in y - 2..=y + 2 {
            for px in x - 2..=x + 2 {
                let at = ((py * SIDE + px) * 4) as usize;
                if pixels[at..at + 3].iter().map(|c| *c as u32).sum::<u32>() > best.iter().map(|c| *c as u32).sum() {
                    best = [pixels[at], pixels[at + 1], pixels[at + 2]];
                }
            }
        }
        best
    };
    // Камера смотрит с 30 единиц под углом обзора 30°: единица длины — около 8 пикселей.
    // Точка на окружности шара под 45° и точка внутри неё, мимо всех линий.
    let (on_circle, inside) = ((92, 36), (78, 50));

    let outline = brightest(&model, true, on_circle.0, on_circle.1);
    assert!(
        outline[0] > 60 && outline[0] > outline[1] && outline[0] > outline[2],
        "ожидался красноватый контур тела, получено {outline:?}"
    );
    assert_eq!(brightest(&model, true, inside.0, inside.1), [0, 0, 0], "внутри каркаса пусто");
    assert_eq!(brightest(&model, false, on_circle.0, on_circle.1), [0, 0, 0], "без показа тел ничего не рисуется");

    // Выделение рисуется всегда и белым.
    let mut lines = Vec::new();
    shapes::body_lines(&pmx.rigid_bodies[0], shapes::HIGHLIGHT, &mut lines);
    gpu.renderer.set_highlight(&gpu.device, &mut model, &lines);
    let highlighted = brightest(&model, false, on_circle.0, on_circle.1);
    assert!(highlighted.iter().all(|c| *c > 60) && highlighted[0] == highlighted[1], "ожидалось белое выделение, получено {highlighted:?}");
    gpu.renderer.set_highlight(&gpu.device, &mut model, &[]);
    assert_eq!(brightest(&model, false, on_circle.0, on_circle.1), [0, 0, 0]);

    // После правки тело рисуется на новом месте.
    pmx.rigid_bodies[0].size[0] = 2.5;
    gpu.renderer.sync_physics(&gpu.device, &mut model, &pmx);
    assert_eq!(brightest(&model, true, on_circle.0, on_circle.1), [0, 0, 0], "тело уменьшилось вдвое");
    assert!(brightest(&model, true, 78, 50)[0] > 60, "новая окружность проходит через бывшую внутреннюю точку");
}

#[test]
fn geometry_changes_reach_the_screen_without_reloading_textures() {
    let Some(gpu) = gpu() else { return };
    let dir = std::env::temp_dir().join(format!("pmx-render-geometry-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    image::save_buffer(dir.join("blue.png"), &[0, 0, 255, 255].repeat(4), 2, 2, image::ColorType::Rgba8).unwrap();
    let options = PrepareOptions::default();
    let render = |model: &ModelGpu| centre(&gpu.render(SIZE, SIZE, &camera(), Some(model), &settings()).unwrap());

    let mut pmx = quad([1.0, 1.0, 1.0]);
    pmx.textures.push("blue.png".into());
    pmx.materials[0].texture = 0;
    let mut model = gpu.renderer.upload(&gpu.device, &gpu.queue, &prepare(&pmx, &dir, &options));
    assert_eq!(render(&model), [0, 0, 255, 255]);

    // Файл картинки исчезает: если бы геометрия пересобиралась вместе с
    // текстурами, материал остался бы без неё.
    std::fs::remove_dir_all(&dir).unwrap();

    // Все грани удалены — рисовать нечего.
    let faces = std::mem::take(&mut pmx.faces);
    pmx.materials[0].index_count = 0;
    gpu.renderer.sync_geometry(&gpu.device, &mut model, &pmx);
    let problems = gpu.renderer.sync_materials(&gpu.device, &gpu.queue, &mut model, &pmx, &dir, &options);
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(render(&model), [0, 0, 0, 255]);

    // Грани вернулись (как при отмене) — картинка та же, текстура на месте.
    pmx.faces = faces;
    pmx.materials[0].index_count = 6;
    gpu.renderer.sync_geometry(&gpu.device, &mut model, &pmx);
    gpu.renderer.sync_materials(&gpu.device, &gpu.queue, &mut model, &pmx, &dir, &options);
    assert_eq!(render(&model), [0, 0, 255, 255]);
}

#[test]
fn vertex_points_are_drawn_and_only_marks_show_through_the_model() {
    use pmx_render::PointInstance;
    let Some(gpu) = gpu() else { return };
    let mut model =
        gpu.renderer.upload(&gpu.device, &gpu.queue, &prepare(&quad([1.0, 1.0, 1.0]), Path::new("."), &PrepareOptions::default()));
    let render = |model: &ModelGpu, show_points: bool| {
        centre(&gpu.render(SIZE, SIZE, &camera(), Some(model), &FrameSettings { show_points, ..settings() }).unwrap())
    };
    let point = |z: f32, color: [f32; 4]| PointInstance { position: [0.0, 5.0, z], size: 6.0, color };
    let (green, blue) = ([0.0, 1.0, 0.0, 1.0], [0.0, 0.0, 1.0, 1.0]);

    // Точка перед поверхностью видна, за поверхностью — нет.
    gpu.renderer.set_points(&gpu.device, &mut model, &[point(-1.0, green)], &[]);
    assert_eq!(render(&model, true), [0, 255, 0, 255]);
    assert_eq!(render(&model, false), [255, 255, 255, 255], "без показа точек видна сама модель");
    gpu.renderer.set_points(&gpu.device, &mut model, &[point(1.0, green)], &[]);
    assert_eq!(render(&model, true), [255, 255, 255, 255], "точка за поверхностью скрыта");

    // Точка, лежащая прямо на поверхности, не тонет в ней.
    gpu.renderer.set_points(&gpu.device, &mut model, &[point(0.0, green)], &[]);
    assert_eq!(render(&model, true), [0, 255, 0, 255]);

    // Выбранная вершина видна и сквозь модель.
    gpu.renderer.set_points(&gpu.device, &mut model, &[], &[point(1.0, blue)]);
    assert_eq!(render(&model, true), [0, 0, 255, 255]);
    gpu.renderer.set_points(&gpu.device, &mut model, &[], &[]);
    assert_eq!(render(&model, true), [255, 255, 255, 255]);
}

#[test]
fn hidden_faces_wire_and_normals_follow_their_switches() {
    let Some(gpu) = gpu() else { return };
    let pmx = quad([1.0, 1.0, 1.0]);
    let mut model = gpu.renderer.upload(&gpu.device, &gpu.queue, &prepare(&pmx, Path::new("."), &PrepareOptions::default()));
    let shot = |model: &ModelGpu, s: &FrameSettings| gpu.render(SIZE, SIZE, &camera(), Some(model), s).unwrap();
    let lit = |pixels: &[u8]| pixels.as_chunks::<4>().0.iter().filter(|p| p[0] > 128).count();
    let whole = lit(&shot(&model, &settings()));
    gpu.renderer.set_mask(&gpu.device, &mut model, &pmx, &[true, false]);
    let half = lit(&shot(&model, &settings()));
    assert!(half > whole / 3 && half < whole * 2 / 3, "скрыта одна грань из двух: {half} из {whole}");
    gpu.renderer.set_mask(&gpu.device, &mut model, &pmx, &[true, true]);
    assert_eq!(lit(&shot(&model, &settings())), 0);
    gpu.renderer.set_mask(&gpu.device, &mut model, &pmx, &[]);
    assert_eq!(lit(&shot(&model, &settings())), whole);

    // Одни рёбра, без поверхности; ребро с несуществующей вершиной не мешает.
    gpu.renderer.set_wire(&gpu.device, &mut model, &[[0, 1], [1, 2], [2, 3], [3, 0], [0, 77]]);
    let wire = FrameSettings { show_wire: true, hide_surface: true, wire_color: [1.0; 4], ..settings() };
    let drawn = shot(&model, &wire);
    let lines = drawn.as_chunks::<4>().0.iter().filter(|p| p[0] > 40).count();
    assert!(lines > 20 && centre(&drawn) == [0, 0, 0, 255], "{lines} {:?}", centre(&drawn));
    let mut camera = camera();
    camera.look_from(90.0, 0.0);
    let side = |length| gpu.render(SIZE, SIZE, &camera, Some(&model), &FrameSettings { normal_length: length, ..settings() }).unwrap();
    let blue = |pixels: Vec<u8>| pixels.as_chunks::<4>().0.iter().filter(|p| p[2] > 60).count();
    assert!(blue(side(3.0)) > blue(side(0.0)) + 5);
}

#[test]
fn the_model_throws_a_shadow_on_the_floor_and_on_itself() {
    let Some(gpu) = gpu() else { return };
    let dir = std::env::temp_dir().join(format!("pmx-render-shadow-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // Toon: сверху белый, снизу чёрный.
    image::save_buffer(dir.join("toon.png"), &[255, 255, 255, 255, 0, 0, 0, 255], 1, 2, image::ColorType::Rgba8).unwrap();
    // Большой квадрат принимает тень, малый висит между ним и светом.
    let mut pmx = quad([1.0, 1.0, 1.0]);
    pmx.textures.push("toon.png".into());
    pmx.materials[0].toon = Toon::Texture(0);
    pmx.materials[0].flags = MaterialFlags::RECEIVE_SHADOW;
    let first = pmx.vertices.len() as u32;
    for v in pmx.vertices.clone() {
        let [x, y, _] = v.position;
        pmx.vertices.push(Vertex { position: [x * 0.3 + 3.0, (y - 5.0) * 0.3 + 5.0, -3.0], ..v });
    }
    pmx.faces.extend([0, 1, 2, 0, 2, 3].map(|v| v + first));
    let caster =
        Material { flags: MaterialFlags::CAST_SHADOW | MaterialFlags::GROUND_SHADOW, ambient: [0.0, 1.0, 0.0], ..pmx.materials[0].clone() };
    pmx.materials.push(caster);
    let model = gpu.renderer.upload(&gpu.device, &gpu.queue, &prepare(&pmx, &dir, &PrepareOptions::default()));
    pmx.materials[0].flags = MaterialFlags(0);
    let free = gpu.renderer.upload(&gpu.device, &gpu.queue, &prepare(&pmx, &dir, &PrepareOptions::default()));
    let _ = std::fs::remove_dir_all(&dir);
    let base = FrameSettings { light_direction: [-1.0, 0.0, 1.0].into(), show_edges: false, ..settings() };
    let shot = |s: &FrameSettings| centre(&gpu.render(SIZE, SIZE, &camera(), Some(&model), s).unwrap());
    assert!(shot(&base)[0] > 200, "без теней середина освещена: {:?}", shot(&base));
    assert!(shot(&FrameSettings { self_shadow: true, ..base.clone() })[0] < 60, "малый квадрат заслоняет свет");
    let clear = {
        let mut materials = pmx_render::describe_materials(&pmx);
        materials[0].receive_shadow = true;
        materials[1].diffuse[3] = 0.0;
        materials
    };
    gpu.renderer.write_material_colors(&gpu.queue, &model, &clear);
    assert!(shot(&FrameSettings { self_shadow: true, ..base.clone() })[0] > 200, "невидимый материал тени не бросает");
    gpu.renderer.write_material_colors(&gpu.queue, &model, &pmx_render::describe_materials(&pmx));
    // Материал, не принимающий тень, светотень всё равно считает как MMD: три косинуса до полного света, а не toon по точкам.
    let side = |angle: f32| {
        let light_direction = [-angle.cos(), 0.0, angle.sin()].into();
        let s = FrameSettings { self_shadow: true, light_direction, ..base.clone() };
        centre(&gpu.render(SIZE, SIZE, &camera(), Some(&free), &s).unwrap())[0]
    };
    assert!(side(0.8) > 200, "на него ничего не падает: {}", side(0.8));
    assert!((60..200).contains(&side(0.17)), "вполовину отвёрнут: {}", side(0.17));

    let mut above = camera();
    above.look_from(180.0, 60.0);
    let floor = FrameSettings { background: [0.5; 3], light_direction: [0.0, -1.0, 1.0].into(), show_edges: false, ..settings() };
    let dark = |ground_shadow| {
        let pixels = gpu.render(SIZE, SIZE, &above, Some(&model), &FrameSettings { ground_shadow, ..floor.clone() }).unwrap();
        pixels.as_chunks::<4>().0.iter().filter(|p| p[0].abs_diff(77) < 4 && p[0] == p[1] && p[1] == p[2]).count()
    };
    assert_eq!(dark(false), 0);
    assert!(dark(true) > 10, "тень на полу: {}", dark(true));
}

/// Отдельные модели: место, порядок поверх сцены, свет и готовая картинка.
#[test]
fn separate_models_are_drawn_beside_the_main_one() {
    use pmx_render::glam::{Mat4, Vec3};
    use pmx_render::{TextureKey, describe_materials};
    let Some(gpu) = gpu() else { return };
    let load = |pmx: &Pmx| prepare(pmx, Path::new("."), &PrepareOptions::default());
    let main = gpu.renderer.upload(&gpu.device, &gpu.queue, &load(&quad([1.0, 0.0, 0.0])));
    let mut plain = quad([0.0; 3]);
    plain.materials[0].diffuse = [0.0, 1.0, 0.0, 1.0];
    let green = gpu.renderer.guest(&gpu.device, &gpu.queue, &load(&plain));
    plain.materials[0].diffuse = [0.0, 0.0, 1.0, 1.0];
    let blue = gpu.renderer.guest(&gpu.device, &gpu.queue, &load(&plain));
    let at = |z: f32| Mat4::from_translation(Vec3::new(0.0, 0.0, z));
    let shot =
        |guests: &[GuestView]| centre(&gpu.render(SIZE, SIZE, &camera(), Some(&main), &FrameSettings { guests, ..settings() }).unwrap());
    fn view(guest: &Guest, z: f32, layer: Layer) -> GuestView<'_> {
        GuestView { guest, world: Mat4::from_translation(Vec3::new(0.0, 0.0, z)), lit: false, layer }
    }

    assert_eq!(shot(&[view(&green, -1.0, Layer::Scene)]), [0, 255, 0, 255], "ближе основной модели");
    assert_eq!(shot(&[view(&green, 1.0, Layer::Scene)]), [255, 0, 0, 255], "за основной моделью");
    assert_eq!(shot(&[view(&green, 1.0, Layer::Top)]), [0, 255, 0, 255], "поверх всего");
    assert_eq!(shot(&[view(&green, 1.0, Layer::Flat)]), [0, 255, 0, 255], "без проверки глубины");
    // Рисуется раньше, хотя в списке позже; следующая модель её закрывает.
    assert_eq!(shot(&[view(&blue, -1.0, Layer::Scene), view(&green, -2.0, Layer::Flat)]), [0, 0, 255, 255]);
    let lit = GuestView { guest: &green, world: at(-1.0), lit: true, layer: Layer::Scene };
    assert_eq!(shot(&[lit]), [0, 154, 0, 255], "со светом цвет умножается на яркость света");

    let mut blue = blue;
    gpu.renderer.give_texture(&gpu.device, &gpu.queue, &mut blue.model, 0, (1, 1), &[255, 255, 0, 255]);
    let mut materials = describe_materials(&plain);
    materials[0].diffuse = [1.0; 4];
    materials[0].texture = Some(TextureKey::Given(0));
    gpu.renderer.set_materials(&gpu.device, &mut blue.model, &materials);
    assert_eq!(shot(&[view(&blue, -1.0, Layer::Scene)]), [255, 255, 0, 255], "готовая картинка");
}

/// Материалы PMX 2.1: точками, линиями и с цветом вершин.
#[test]
fn materials_are_drawn_with_points_lines_and_vertex_colors() {
    let Some(gpu) = gpu() else { return };
    let shot = |pmx: &Pmx| {
        let model = gpu.renderer.upload(&gpu.device, &gpu.queue, &prepare(pmx, Path::new("."), &PrepareOptions::default()));
        gpu.render(SIZE, SIZE, &camera(), Some(&model), &FrameSettings { show_edges: false, ..settings() }).unwrap()
    };
    let lit = |pixels: &[u8]| pixels.chunks(4).filter(|p| p[0] > 100).count();
    let solid = quad([1.0, 0.0, 0.0]);
    let whole = lit(&shot(&solid));
    // Вершина, которой нет, не должна ничего уронить.
    let mut points = solid.clone();
    points.faces.extend([0, 1, 99]);
    points.materials[0].index_count = 9;
    points.materials[0].flags = MaterialFlags::POINTS;
    points.materials[0].edge_size = 5.0;
    let dots = lit(&shot(&points));
    assert!((60..=140).contains(&dots), "четыре квадрата 5×5: {dots}");
    let mut lines = points.clone();
    lines.materials[0].flags = MaterialFlags::LINES;
    let pixels = shot(&lines);
    assert!(lit(&pixels) > 40 && lit(&pixels) < whole / 3, "{} из {whole}", lit(&pixels));
    let mut painted = quad([1.0; 3]);
    painted.header.additional_uv_count = 1;
    painted.materials[0].flags = MaterialFlags::VERTEX_COLOR;
    painted.vertices.iter_mut().for_each(|v| v.additional_uv[0] = [0.0, 1.0, 0.0, 1.0]);
    assert_eq!(centre(&shot(&painted)), [0, 255, 0, 255]);
}

/// Камера света MMD: числа сняты с самой программы пробным эффектом.
#[test]
fn the_light_looks_like_in_mmd() {
    use pmx_render::glam::{Mat4, Quat, Vec3};
    use pmx_render::{Lens, Sun};
    let near = |a: Mat4, b: [[f32; 4]; 4], slack: f32| a.abs_diff_eq(Mat4::from_cols_array_2d(&b), slack);
    let lens = Lens::new(Vec3::new(-0.25, 27.25, 45.0), Quat::IDENTITY, 45.0, 30.0, false, 1.0);
    let view = [[0.894427, 0.182574, -0.408248, 0.0], [-0.447214, 0.365148, -0.816497, 0.0], [0.0, 0.912871, 0.408248, 0.0]];
    let view = [view[0], view[1], view[2], [12.410193, -9.904663, 83.38474, 1.0]];
    let slant = Vec3::new(-0.5, -1.0, 0.5);
    for (mode, distance, scale, bend, tilt, depth) in [
        (1, 0.01125, 0.0225, 0.005625, 0.01125, 0.0016875),
        (2, 0.01125, 0.03375, 0.016875, 0.03375, 0.0016875),
        (1, 0.05, 0.1, 0.025, 0.05, 0.0075),
    ] {
        let sun = Sun::mmd(slant, &lens, mode, distance);
        assert!(near(sun.view, view, 2e-3), "{:?}", sun.view);
        let projection = [[scale, 0.0, 0.0, 0.0], [0.0, scale, bend, tilt], [0.0, 0.0, depth, 0.0], [0.0, -1.0, 0.0, 1.0]];
        assert!(near(sun.projection, projection, 1e-5), "{:?}", sun.projection);
    }
    // Свет почти вдоль взгляда: карта растянута меньше.
    for (mode, along, scale, bend, tilt, shift) in [
        (2, 0.82f32, 0.13, 0.0533, 0.1066, 0.82),
        (1, 0.9, 0.05, 0.0025, 0.005, 0.1),
        (2, 0.97, 0.05, 0.00075, 0.0015, 0.03),
        (1, -0.9, 0.05, 0.0025, 0.005, 0.1),
    ] {
        let sun = Sun::mmd(Vec3::new(0.0, -(1.0 - along * along).sqrt(), along), &lens, mode, 0.05);
        let projection = [[scale, 0.0, 0.0, 0.0], [0.0, scale, bend, tilt], [0.0, 0.0, 0.0075, 0.0], [0.0, -shift, 0.0, 1.0]];
        assert!(near(sun.projection, projection, 1e-4), "{along}: {:?}", sun.projection);
    }
}

/// Контур материала можно выключить, не загружая модель заново.
#[test]
fn an_outline_is_switched_off_with_the_colors() {
    let Some(gpu) = gpu() else { return };
    let mut pmx = quad([1.0; 3]);
    pmx.materials[0].flags |= MaterialFlags::EDGE;
    pmx.materials[0].edge_color = [0.0, 1.0, 0.0, 1.0];
    pmx.materials[0].edge_size = 3.0;
    // Контур рисуется изнанкой: у плоского листа её надо добавить.
    let back: Vec<u32> = pmx.faces.iter().rev().copied().collect();
    pmx.faces.extend(back);
    pmx.materials[0].index_count *= 2;
    pmx.vertices.iter_mut().for_each(|v| v.normal = [v.position[0].signum(), v.position[1].signum(), 0.0]);
    let prepared = prepare(&pmx, Path::new("."), &PrepareOptions::default());
    let model = gpu.renderer.upload(&gpu.device, &gpu.queue, &prepared);
    let green = |edge: bool| {
        let mut materials = prepared.materials.clone();
        materials[0].edge = edge;
        gpu.renderer.write_material_colors(&gpu.queue, &model, &materials);
        let settings = FrameSettings { show_edges: true, ..settings() };
        let pixels = gpu.render(SIZE, SIZE, &camera(), Some(&model), &settings).unwrap();
        pixels.chunks(4).filter(|p| p[1] > 150 && p[0] < 90 && p[2] < 90).count()
    };
    assert!(green(true) > 0);
    assert_eq!(green(false), 0);
    assert!(green(true) > 0, "и вернуть обратно");
}

/// Вместе с сеткой MMD ставит невидимый пол: он закрывает то, что ниже нуля, но только если смотреть сверху.
#[test]
fn the_grid_brings_an_invisible_floor() {
    use pmx_render::glam::Vec3;
    use pmx_render::{Actor, Lens, LineVertex, StageFrame, read_back};
    let Some(gpu) = gpu() else { return };
    let mut pmx = quad([0.0; 3]);
    pmx.materials[0].diffuse = [0.0, 1.0, 0.0, 1.0];
    pmx.materials[0].flags |= MaterialFlags::DOUBLE_SIDED;
    pmx.vertices.iter_mut().for_each(|v| v.position[1] -= 20.0);
    let model = gpu.renderer.upload(&gpu.device, &gpu.queue, &prepare(&pmx, Path::new("."), &PrepareOptions::default()));
    let far = [LineVertex { position: [900.0; 3], color: [0.0; 4] }; 2];
    let grid = gpu.renderer.line_set(&gpu.device, &far);
    let shot = |pitch: f32, lines: &[&pmx_render::LineSet]| {
        let mut camera = camera();
        camera.look_from(0.0, pitch);
        camera.target = Vec3::new(0.0, -15.0, 0.0);
        let frame = StageFrame {
            transparent: false,
            lens: Lens::from_camera(&camera, 1.0),
            background: [1.0, 0.0, 0.0],
            backcloths: &[],
            lines,
            before: &[],
            models: &[],
            after: &[Actor { model: &model, additive: false, ground_shadow: false, cast_shadow: false }],
            light_direction: Vec3::NEG_Y,
            light_color: [1.0; 3],
            ground_shadow: None,
            sun: None,
            edges: false,
            wireframe: None,
        };
        let target = pmx_render::RenderTarget::new(&gpu.device, SIZE, SIZE);
        let pixels = read_back(&gpu.device, &gpu.queue, &target, |e| gpu.renderer.render_stage(&gpu.queue, e, &target, &frame));
        centre(&pixels.unwrap())[1] > 100
    };
    assert!(shot(60.0, &[]), "без сетки пола нет");
    assert!(!shot(60.0, &[&grid]), "сверху не видно");
    assert!(shot(-30.0, &[&grid]), "снизу видно");
}

/// Сцена MMD без сетки: модели и аксессуары, нарисованные последними.
fn stage<'a>(gpu: &Headless, pitch: f32, change: impl FnOnce(&mut pmx_render::StageFrame<'a>)) -> Vec<u8> {
    use pmx_render::{Lens, StageFrame, read_back};
    let mut camera = camera();
    camera.look_from(0.0, pitch);
    let mut frame = StageFrame {
        transparent: false,
        lens: Lens::from_camera(&camera, 1.0),
        background: [0.0; 3],
        backcloths: &[],
        lines: &[],
        before: &[],
        models: &[],
        after: &[],
        light_direction: pmx_render::glam::Vec3::NEG_Y,
        light_color: [1.0; 3],
        ground_shadow: None,
        sun: None,
        edges: true,
        wireframe: None,
    };
    change(&mut frame);
    let target = pmx_render::RenderTarget::new(&gpu.device, SIZE, SIZE);
    read_back(&gpu.device, &gpu.queue, &target, |e| gpu.renderer.render_stage(&gpu.queue, e, &target, &frame)).unwrap()
}

fn load(gpu: &Headless, pmx: &Pmx) -> ModelGpu {
    gpu.renderer.upload(&gpu.device, &gpu.queue, &prepare(pmx, Path::new("."), &PrepareOptions::default()))
}

/// Квадрат с зелёным контуром.
fn outlined() -> Pmx {
    let mut pmx = quad([1.0, 0.0, 0.0]);
    pmx.materials[0].flags |= MaterialFlags::EDGE;
    pmx.materials[0].edge_color = [0.0, 1.0, 0.0, 1.0];
    pmx.materials[0].edge_size = 3.0;
    let back: Vec<u32> = pmx.faces.iter().rev().copied().collect();
    pmx.faces.extend(back);
    pmx.materials[0].index_count *= 2;
    pmx.vertices.iter_mut().for_each(|v| v.normal = [v.position[0].signum(), if v.position[1] > 5.0 { 1.0 } else { -1.0 }, 0.0]);
    pmx
}

fn count(pixels: &[u8], fits: impl Fn([u8; 3]) -> bool) -> usize {
    pixels.chunks(4).filter(|p| fits([p[0], p[1], p[2]])).count()
}

/// Контуры ложатся после поверхностей всех моделей, но до аксессуаров, которые рисуются последними.
/// У моделей, чей цвет складывается, их нет.
#[test]
fn outlines_follow_every_model_of_the_scene() {
    use pmx_render::Actor;
    let Some(gpu) = gpu() else { return };
    // Полупрозрачная стена перед моделью: она пишет глубину и закрывает контур, нарисованный после неё.
    let mut wall = quad([0.0, 0.0, 1.0]);
    wall.materials[0].diffuse[3] = 0.5;
    wall.vertices.iter_mut().for_each(|v| v.position = [v.position[0] * 3.0, v.position[1] * 3.0 - 10.0, -2.0]);
    let (model, wall) = (load(&gpu, &outlined()), load(&gpu, &wall));
    let actor = |model, additive| Actor { model, additive, ground_shadow: false, cast_shadow: false };
    fn green(gpu: &Headless, models: &[Actor], after: &[Actor]) -> usize {
        count(&stage(gpu, 0.0, |f| (f.models, f.after) = (models, after)), |[_, g, _]| g > 90)
    }
    assert!(green(&gpu, &[actor(&model, false)], &[]) > 0);
    assert_eq!(green(&gpu, &[actor(&model, true)], &[]), 0, "сложение цвета — без контура");
    assert_eq!(green(&gpu, &[actor(&model, false), actor(&wall, false)], &[]), 0, "контур рисуется после стены и за ней не виден");
    assert!(green(&gpu, &[actor(&model, false)], &[actor(&wall, false)]) > 0, "а аксессуар ложится поверх контура");
}

/// Морф поднимает непрозрачность выше единицы, но полупрозрачная картинка от этого сплошной не становится.
#[test]
fn a_picture_keeps_its_holes_under_too_much_opacity() {
    let Some(gpu) = gpu() else { return };
    let mut pmx = quad([1.0, 0.0, 0.0]);
    pmx.materials[0].texture = 0;
    pmx.materials[0].diffuse[3] = 4.0;
    pmx.textures = vec!["half.png".into()];
    let dir = std::env::temp_dir().join(format!("sabi-half-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    image::RgbaImage::from_pixel(4, 4, image::Rgba([255, 255, 255, 64])).save(dir.join("half.png")).unwrap();
    let model = gpu.renderer.upload(&gpu.device, &gpu.queue, &prepare(&pmx, &dir, &PrepareOptions::default()));
    std::fs::remove_dir_all(&dir).unwrap();
    let actor = pmx_render::Actor { model: &model, additive: false, ground_shadow: false, cast_shadow: false };
    let red = centre(&stage(&gpu, 0.0, |f| f.models = std::slice::from_ref(&actor)))[0];
    assert!((60..=68).contains(&red), "{red}");
}

/// Тень на полу MMD лежит на десятую выше нуля, и раздутый контур в неё входит: размеры сверены со снимками MMD.
#[test]
fn the_ground_shadow_is_raised_and_swollen_by_the_outline() {
    use pmx_render::glam::Vec3;
    let Some(gpu) = gpu() else { return };
    let shadow = |pmx: &Pmx, height: Option<f32>| {
        let model = load(&gpu, pmx);
        let actor = pmx_render::Actor { model: &model, additive: false, ground_shadow: true, cast_shadow: false };
        let pixels = stage(&gpu, 60.0, |f| {
            (f.models, f.light_direction, f.ground_shadow) =
                (std::slice::from_ref(&actor), Vec3::new(0.0, -1.0, 1.0), Some([0.0, 0.0, 1.0, 1.0]));
            if let Some(y) = height {
                let level = Camera { target: [0.0, y, 0.0].into(), distance: 11.0, ..camera() };
                f.light_direction.z = -1.0;
                f.lens = pmx_render::Lens::from_camera(&level, 1.0);
            }
        });
        let half = pixels.len() / 2;
        [&pixels[..half], &pixels[half..]].map(|part| count(part, |[r, g, b]| b > 100 && r < 50 && g < 50))
    };
    // Контур прозрачен: видно только то, что он добавил тени.
    let mut pmx = outlined();
    pmx.materials[0].flags |= MaterialFlags::GROUND_SHADOW;
    pmx.materials[0].edge_color[3] = 0.0;
    let swollen: usize = shadow(&pmx, None).iter().sum();
    pmx.materials[0].flags.0 &= !MaterialFlags::EDGE.0;
    let thin: usize = shadow(&pmx, None).iter().sum();
    assert!(swollen > thin + 20, "{thin} {swollen}");
    // Глаз между нулём и одной десятой видит тень снизу, над горизонтом.
    let [over, under] = shadow(&pmx, Some(0.05));
    assert!(over > 0 && under == 0, "{over} {under}");
}

/// Тень на полу есть при любом свете сверху вниз, а точки ниже пола проецируются, как остальные.
#[test]
fn the_ground_shadow_is_a_plain_projection() {
    use pmx_render::glam::Vec3;
    let Some(gpu) = gpu() else { return };
    let shadow = |pmx: &Pmx, light: Vec3| {
        let model = load(&gpu, pmx);
        let actor = pmx_render::Actor { model: &model, additive: false, ground_shadow: true, cast_shadow: false };
        let pixels = stage(&gpu, 60.0, |f| {
            (f.models, f.light_direction, f.ground_shadow) = (std::slice::from_ref(&actor), light, Some([0.0, 0.0, 1.0, 1.0]));
        });
        count(&pixels, |[r, _, b]| b > 200 && r < 50)
    };
    let mut model = quad([1.0, 0.0, 0.0]);
    model.materials[0].flags |= MaterialFlags::GROUND_SHADOW;
    assert!(shadow(&model, Vec3::new(0.0, -0.02, 1.0)) > 50, "свет почти вдоль пола");
    assert_eq!(shadow(&model, Vec3::new(0.0, 0.02, 1.0)), 0, "свет снизу тени не даёт");
    let mut sunk = model.clone();
    sunk.vertices.iter_mut().for_each(|v| v.position[1] -= 10.0);
    assert!(shadow(&sunk, Vec3::new(0.0, -1.0, -0.5)) > 50, "вся модель ниже пола");
}

/// Линии каркаса — того же цвета, что и материал.
#[test]
fn the_wireframe_keeps_the_colors_of_materials() {
    use pmx_render::{Actor, Wire};
    let Some(gpu) = gpu() else { return };
    if !gpu.renderer.paints_wires() {
        return eprintln!("тест пропущен: видеокарта не рисует грани без заливки");
    }
    let model = load(&gpu, &quad([1.0, 0.0, 0.0]));
    let actor = |additive| [Actor { model: &model, additive, ground_shadow: false, cast_shadow: false }];
    for additive in [false, true] {
        let models = actor(additive);
        let pixels = stage(&gpu, 0.0, |f| (f.models, f.wireframe) = (&models, Some(Wire::Painted)));
        let red = count(&pixels, |[r, g, b]| r > 60 && g == 0 && b == 0);
        assert!((40..600).contains(&red), "{additive}: {red}");
    }
}

/// Вид PMX Editor: квадрат освещён прямо, окружающий свет белый.
fn old_settings(change: impl FnOnce(&mut pmx_render::classic::Classic)) -> FrameSettings<'static> {
    let mut classic = pmx_render::classic::Classic { ambient: [1.0; 3], fov: 25.0, ..Default::default() };
    change(&mut classic);
    FrameSettings { light_direction: [0.0, 0.0, 1.0].into(), light_color: [0.5; 3], classic: Some(classic), ..settings() }
}

fn old_centre(gpu: &Headless, model: &ModelGpu, settings: &FrameSettings) -> [f32; 3] {
    let [r, g, b, _] = centre(&gpu.render(SIZE, SIZE, &camera(), Some(model), settings).unwrap());
    [r, g, b].map(|v| f32::from(v) / 255.0)
}

fn close(found: [f32; 3], wanted: [f32; 3]) -> bool {
    found.iter().zip(wanted).all(|(a, b)| (a - b).abs() < 0.006)
}

/// Свет и блик прежнего вида: обе формулы — из шейдера PMX Editor.
#[test]
fn the_old_look_lights_vertices_by_its_own_formulas() {
    let Some(gpu) = gpu() else { return };
    let mut pmx = quad([0.1, 0.2, 0.3]);
    pmx.materials[0].diffuse = [0.4, 0.3, 0.2, 1.0];
    pmx.materials[0].specular = [0.2, 0.1, 0.0];
    let model = load(&gpu, &pmx);
    // Свет прямой, степень блика 0: его доля — единица.
    let mmd = old_centre(&gpu, &model, &old_settings(|_| ()));
    assert!(close(mmd, [0.3 + 0.14 + 0.07, 0.35 + 0.07 + 0.07, 0.4 + 0.07]), "{mmd:?}");
    let directx = old_centre(&gpu, &model, &old_settings(|c| c.shaded = true));
    assert!(close(directx, [0.28 + 0.175 + 0.07, 0.27 + 0.15 + 0.07, 0.22 + 0.125 + 0.07]), "{directx:?}");
    // От света отвёрнута: ни блика, ни рассеянного света.
    let away = FrameSettings { light_direction: [0.0, 0.0, -1.0].into(), ..old_settings(|c| c.shaded = true) };
    assert!(close(old_centre(&gpu, &model, &away), [0.15, 0.19, 0.19]), "{:?}", old_centre(&gpu, &model, &away));
    // Рёбра красятся тем же светом.
    let mut wired = load(&gpu, &pmx);
    gpu.renderer.set_wire(&gpu.device, &mut wired, &[[0, 2]]);
    let wire = |change: fn(&mut pmx_render::classic::Classic)| {
        let light_direction = [0.0, 0.0, -1.0].into();
        let s = FrameSettings {
            show_wire: true,
            hide_surface: true,
            wire_color: [0.2, 0.2, 0.2, 1.0],
            light_direction,
            ..old_settings(change)
        };
        gpu.render(SIZE, SIZE, &camera(), Some(&wired), &s).unwrap().iter().step_by(4).copied().max().unwrap()
    };
    assert!(wire(|_| ()).abs_diff(94) < 3, "{}", wire(|_| ()));
    assert!(wire(|c| c.shaded = true).abs_diff(38) < 3, "{}", wire(|c| c.shaded = true));
}

/// Режим «Плоский»: цвет один на грань, у первой её вершины.
#[test]
fn the_flat_mode_paints_a_face_with_its_first_vertex() {
    let Some(gpu) = gpu() else { return };
    let mut pmx = quad([0.0; 3]);
    pmx.materials[0].diffuse = [1.0; 4];
    pmx.vertices[1..].iter_mut().for_each(|v| v.normal = [0.0, 0.0, 1.0]);
    let model = load(&gpu, &pmx);
    let tones = |flat| {
        let pixels = gpu.render(SIZE, SIZE, &camera(), Some(&model), &old_settings(|c| (c.shaded, c.flat) = (true, flat))).unwrap();
        let inner = (28..36).flat_map(|y| (28..36).map(move |x| (y * SIZE as usize + x) * 4));
        inner.map(|i| pixels[i]).collect::<std::collections::BTreeSet<u8>>()
    };
    assert!(tones(false).len() > 4, "{:?}", tones(false));
    assert_eq!(tones(true).len(), 1, "обе грани начинаются с вершины 0: {:?}", tones(true));
    assert!(tones(true).first() > tones(false).last());
}

/// Toon: «Тип 2» берёт квадрат места на картинке, а по горизонтали служит развёртка.
#[test]
fn the_second_toon_type_squares_the_ramp() {
    let Some(gpu) = gpu() else { return };
    let dir = std::env::temp_dir().join(format!("pmx-render-toon-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // Красный растёт сверху вниз, зелёный — слева направо.
    let ramp: Vec<u8> = (0..=255u8).flat_map(|y| (0..=255u8).flat_map(move |x| [y, x, 255, 255])).collect();
    image::save_buffer(dir.join("toon.png"), &ramp, 256, 256, image::ColorType::Rgba8).unwrap();
    let mut pmx = quad([1.0; 3]);
    pmx.textures.push("toon.png".into());
    pmx.materials[0].toon = Toon::Texture(0);
    let model = gpu.renderer.upload(&gpu.device, &gpu.queue, &prepare(&pmx, &dir, &PrepareOptions::default()));
    let _ = std::fs::remove_dir_all(&dir);
    // Свет сбоку: косинус ноль, место на картинке — середина.
    let shot = |change: fn(&mut pmx_render::classic::Classic)| {
        old_centre(&gpu, &model, &FrameSettings { light_direction: [1.0, 0.0, 0.0].into(), ..old_settings(change) })
    };
    let near = |found: [f32; 3], wanted: [f32; 3]| found.iter().zip(wanted).all(|(a, b)| (a - b).abs() < 0.03);
    assert!(near(shot(|_| ()), [0.5, 0.5, 1.0]), "{:?}", shot(|_| ()));
    assert!(near(shot(|c| c.steep_toon = true), [0.25, 0.5, 1.0]), "{:?}", shot(|c| c.steep_toon = true));
    assert!(near(shot(|c| c.no_toon = true), [1.0; 3]), "{:?}", shot(|c| c.no_toon = true));
}

/// Контур прежнего вида имеет толщину в пространстве: вблизи он шире, вдали тоньше, угол обзора её растягивает.
#[test]
fn the_old_outline_grows_as_the_camera_comes_closer() {
    let Some(gpu) = gpu() else { return };
    let mut pmx = outlined();
    // Оболочка отходит назад, за саму модель.
    pmx.vertices.iter_mut().for_each(|v| v.normal[2] = 1.0);
    let model = load(&gpu, &pmx);
    let width = |distance: f32, flat: bool, change: fn(&mut FrameSettings)| {
        let mut camera = Camera { target: [5.0, 5.0, 0.0].into(), distance, fov_y: 25f32.to_radians(), ..Camera::default() };
        camera.set_flat_classic(flat, 25.0);
        let mut s = old_settings(|_| ());
        change(&mut s);
        let pixels = gpu.render(512, 512, &camera, Some(&model), &s).unwrap();
        // Сглаженные края складываются в доли точки.
        pixels[256 * 512 * 4..257 * 512 * 4].chunks(4).map(|p| f32::from(p[1]) / 255.0 * f32::from(u8::from(p[1] > p[0]))).sum::<f32>()
    };
    let wanted = |distance: f32| 3.0 * 0.015 * (0.1 * distance).sqrt() * 512.0 / (2.0 * distance * 12.5f32.to_radians().tan());
    for distance in [12.0, 30.0, 42.0] {
        let found = width(distance, false, |_| ());
        assert!((found - wanted(distance)).abs() < 0.8, "{distance}: {found} вместо {}", wanted(distance));
    }
    let flat = width(30.0, true, |_| ());
    assert!((flat - wanted(30.0)).abs() < 0.8, "без перспективы: {flat}");
    assert!(width(30.0, false, |s| s.edge_scale = 4.0) > 10.0);
    // Раскраска вместо поверхности контура не отменяет.
    assert!(width(30.0, false, |s| s.hide_surface = true) > 2.0);
    if gpu.device.features().contains(wgpu::Features::POLYGON_MODE_LINE) {
        let wire = width(30.0, false, |s| {
            (s.hide_surface, s.edge_scale) = (true, 8.0);
            s.classic.as_mut().unwrap().colored_wire = true;
        });
        assert!((0.3..3.0).contains(&wire), "у цветной сетки контур — только рёбра: {wire}");
    }
}

/// Точки, где модель видна на чёрном.
fn seen(gpu: &Headless, camera: &Camera, model: &ModelGpu, settings: &FrameSettings) -> usize {
    gpu.render(SIZE, SIZE, camera, Some(model), settings).unwrap().as_chunks::<4>().0.iter().filter(|p| p[0] > 20).count()
}

/// Сетка прежнего вида: рёбра граней, отвёрнутых от камеры, видны только у двусторонних материалов и в «Сетка2».
#[test]
fn the_old_wire_hides_faces_turned_away() {
    let Some(gpu) = gpu() else { return };
    if !gpu.renderer.paints_wires() {
        return;
    }
    let mut pmx = quad([1.0; 3]);
    let edges = [[0, 1], [1, 2], [0, 2], [2, 3], [0, 3]];
    let (front, mut back) = (camera(), camera());
    back.look_from(180.0, 0.0);
    let colored = || FrameSettings { hide_surface: true, ..old_settings(|c| c.colored_wire = true) };
    let black = |facing| {
        let wire_color = [1.0; 4];
        FrameSettings { show_wire: true, hide_surface: true, wire_color, ..old_settings(|c| c.facing_wire = facing) }
    };
    for double_sided in [false, true] {
        pmx.materials[0].flags.set(MaterialFlags::DOUBLE_SIDED, double_sided);
        let mut model = load(&gpu, &pmx);
        // Рёбра, заданные отдельно, нужны только «Сетка2».
        gpu.renderer.set_wire(&gpu.device, &mut model, &edges);
        for settings in [colored(), black(true)] {
            let (near, away) = (seen(&gpu, &front, &model, &settings), seen(&gpu, &back, &model, &settings));
            assert!((40..600).contains(&near), "{near}");
            assert_eq!(away > 40, double_sided, "{away}");
        }
        assert!(seen(&gpu, &back, &model, &black(false)) > 40);
    }
}

/// Выбранные грани дальней стороны сквозь модель не просвечивают.
#[test]
fn chosen_faces_turned_away_are_not_painted() {
    let Some(gpu) = gpu() else { return };
    let pmx = quad([0.0; 3]);
    let mut model = load(&gpu, &pmx);
    let faces: Vec<LineVertex> =
        pmx.faces.iter().map(|v| LineVertex { position: pmx.vertices[*v as usize].position, color: [1.0, 0.0, 0.0, 1.0] }).collect();
    gpu.renderer.set_classic(&gpu.device, &mut model, &Default::default(), &faces);
    let settings = FrameSettings { hide_surface: true, show_edges: false, ..old_settings(|c| c.faces = true) };
    let mut back = camera();
    back.look_from(180.0, 0.0);
    assert!(seen(&gpu, &camera(), &model, &settings) > 300);
    assert_eq!(seen(&gpu, &back, &model, &settings), 0);
}

/// Луч кости прежнего вида: нет начала в кадре — нет и луча, а хвост за спиной камеры луча не отменяет.
#[test]
fn an_old_beam_needs_its_start_in_front_of_the_camera() {
    let Some(gpu) = gpu() else { return };
    let mut model = load(&gpu, &quad([0.0; 3]));
    // Камера стоит в z = -30 и смотрит на +z.
    let mut drawn = |head: f32, tail: f32, classic: bool| {
        let at = |z: f32, x: f32| [x, 6.0, z].into();
        let (head, tail) = (at(head, 0.5), Some(at(tail, 3.0)));
        let bone = BoneHandle { bone: 0, kind: BoneKind::Rotate, head, tail, selected: true, moved: false };
        gpu.renderer.set_bones(&gpu.device, &mut model, &[bone]);
        let look = if classic { old_settings(|_| ()) } else { settings() };
        let shown = FrameSettings { show_bones: true, hide_surface: true, show_edges: false, bone_size: 4.0, ..look };
        seen(&gpu, &camera(), &model, &shown) > 20
    };
    for classic in [false, true] {
        assert!(drawn(0.0, 0.0, classic), "{classic}");
        assert!(drawn(-20.0, -40.0, classic), "хвост за спиной, {classic}");
        assert_eq!(drawn(-40.0, -10.0, classic), !classic, "начало за спиной, {classic}");
        assert!(!drawn(-40.0, -50.0, classic));
    }
}

/// Собственная тень: чем ярче свет, тем она темнее; без toon убавляется яркость, с ним цвет идёт к его низу.
#[test]
fn the_old_shadow_depends_on_the_light() {
    let Some(mut gpu) = gpu() else { return };
    let dir = std::env::temp_dir().join(format!("pmx-render-old-shade-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    image::save_buffer(dir.join("toon.png"), &[255, 255, 255, 255, 128, 128, 128, 255], 1, 2, image::ColorType::Rgba8).unwrap();
    let mut pmx = quad([0.43, 0.33, 0.23]);
    // Область тени считается по костям.
    pmx.bones.push(mmd_format::pmx::Bone::default());
    pmx.textures.push("toon.png".into());
    pmx.materials[0].toon = Toon::Texture(0);
    pmx.materials[0].flags = MaterialFlags::RECEIVE_SHADOW;
    let first = pmx.vertices.len() as u32;
    for v in pmx.vertices.clone() {
        let [x, y, _] = v.position;
        pmx.vertices.push(Vertex { position: [x * 0.5 + 6.0, y, -6.0], ..v });
    }
    pmx.faces.extend([0, 1, 2, 0, 2, 3].map(|v| v + first));
    pmx.materials.push(Material { flags: MaterialFlags::CAST_SHADOW, ..pmx.materials[0].clone() });
    let model = gpu.renderer.upload(&gpu.device, &gpu.queue, &prepare(&pmx, &dir, &PrepareOptions::default()));
    let _ = std::fs::remove_dir_all(&dir);
    let look = pmx_render::ShadowLook { size: 1024, blur: false, spread: 0.0, own: 0.4, floor: 0.7, margin: 0.003, region: None };
    let mut target = pmx_render::RenderTarget::new(&gpu.device, SIZE, SIZE);
    gpu.renderer.prepare_shadow(&gpu.device, &mut target, &look);
    let shot = |light: f32, no_toon: bool, self_shadow: bool| {
        let s = old_settings(|c| (c.shadow, c.no_toon) = (Some(look), no_toon));
        let s = FrameSettings { light_direction: [-1.0, 0.0, 1.0].into(), light_color: [light; 3], self_shadow, ..s };
        let pixels = pmx_render::read_back(&gpu.device, &gpu.queue, &target, |encoder| {
            gpu.renderer.render(&gpu.queue, encoder, &target, &camera(), Some(&model), &s);
        });
        let [r, g, b, _] = centre(&pixels.unwrap());
        [r, g, b].map(|v| f32::from(v) / 255.0)
    };
    let open = [0.5, 0.4, 0.3];
    assert!(close(shot(0.5, true, false), open), "{:?}", shot(0.5, true, false));
    for light in [0.25, 0.5, 1.0] {
        let k = 0.4 * light;
        let gray = 0.299 * open[0] + 0.587 * open[1] + 0.114 * open[2];
        let plain = shot(light, true, true);
        assert!(close(plain, open.map(|c| c - gray * k)), "{light}: {plain:?}");
        let tooned = shot(light, false, true);
        assert!(close(tooned, open.map(|c| c * (1.0 - 4.0 * k * 127.0 / 255.0))), "{light}: {tooned:?}");
    }
}
