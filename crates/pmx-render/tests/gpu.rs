//! Проверки отрисовки на настоящей видеокарте, без окна.
//! На машине без видеокарты эти тесты пропускаются.

use std::path::Path;

use mmd_format::pmx::{Material, MaterialFlags, Pmx, Toon, Vertex};
use pmx_render::{Camera, FrameSettings, Headless, ModelGpu, PrepareOptions, prepare};

const SIZE: u32 = 64;

fn gpu() -> Option<Headless> {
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
