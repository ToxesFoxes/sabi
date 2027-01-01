//! Мягкие тела в мире Bullet, по правилам PMX Editor.

use glam::{Mat4, Vec3};
use mmd_format::pmx::*;
use pmx_doc::primitive::{self, Figure, FigureOptions};
use pmx_physics::World;

fn figure(figure: Figure, position: [f32; 3]) -> Pmx {
    let mut pmx = pmx_doc::merge::blank();
    let options = FigureOptions { name: "ткань".into(), position, material: None, bone: false, body: false, soft_body: true };
    primitive::create(&mut pmx, &figure, &options);
    pmx
}

/// Полотно `side` на `side`, верхний край закреплён.
fn curtain(side: usize) -> Pmx {
    figure(Figure::Plane { width: 4.0, height: 4.0, columns: side, rows: side }, [0.0, 10.0, 0.0])
}

/// То же полотно, лежащее на высоте `y`, без креплений.
fn sheet(side: usize, y: f32) -> Pmx {
    let mut pmx = curtain(side);
    let middle = pmx.vertices.iter().map(|v| v.position[1]).sum::<f32>() / pmx.vertices.len() as f32;
    for v in &mut pmx.vertices {
        v.position = [v.position[0], y, v.position[1] - middle];
    }
    pmx.soft_bodies[0].pins.clear();
    pmx
}

fn home(pmx: &Pmx) -> Vec<Mat4> {
    pmx.bones.iter().map(|b| Mat4::from_translation(b.position.into())).collect()
}

fn built(pmx: &Pmx, floor: bool) -> World {
    let mut world = World::empty(floor);
    world.editor = true;
    world.add(pmx, &home(pmx));
    world
}

fn run(world: &mut World, bones: &[Mat4], seconds: f32) {
    for _ in 0..(seconds * 60.0) as usize {
        world.advance(bones, 1.0 / 60.0);
    }
}

fn places(world: &World, pmx: &Pmx) -> Vec<Vec3> {
    let mut all: Vec<Vec3> = pmx.vertices.iter().map(|v| v.position.into()).collect();
    world.cloth().into_iter().for_each(|(vertex, at, _)| all[vertex] = at.into());
    all
}

fn lowest(all: &[Vec3]) -> f32 {
    all.iter().map(|p| p.y).fold(f32::MAX, f32::min)
}

#[test]
fn a_curtain_hangs_on_its_pins_and_falls_without_them() {
    let mut pmx = curtain(8);
    let mut world = built(&pmx, false);
    run(&mut world, &home(&pmx), 3.0);
    let after = places(&world, &pmx);
    for pin in &pmx.soft_bodies[0].pins {
        assert!(after[*pin as usize].distance(pmx.vertices[*pin as usize].position.into()) < 1e-4, "край закреплён");
    }
    let low = lowest(&after);
    assert!((6.0..8.05).contains(&low), "полотно висит и не растянулось: {low}");
    assert!(world.cloth().iter().all(|(_, _, n)| (Vec3::from(*n).length() - 1.0).abs() < 1e-3));
    pmx.soft_bodies[0].pins.clear();
    let mut world = built(&pmx, false);
    run(&mut world, &home(&pmx), 1.0);
    assert!(lowest(&places(&world, &pmx)) < -20.0, "без креплений падает");
}

#[test]
fn cloth_lies_down_on_the_floor() {
    let pmx = sheet(10, 3.0);
    let mut world = built(&pmx, true);
    run(&mut world, &home(&pmx), 4.0);
    let after = places(&world, &pmx);
    let margin = pmx.soft_bodies[0].margin;
    assert!(
        after.iter().all(|p| (-0.05..margin + 0.2).contains(&p.y)),
        "{}..{}",
        lowest(&after),
        after.iter().map(|p| p.y).fold(f32::MIN, f32::max)
    );
}

/// Пол PMX Editor состоит в шестнадцатой группе: кто с ней не сталкивается, проходит сквозь него.
#[test]
fn the_floor_of_pmx_editor_is_in_the_sixteenth_group() {
    let mut pmx = sheet(6, 2.0);
    pmx.rigid_bodies.push(RigidBody {
        bone: -1,
        size: [0.5, 0.0, 0.0],
        position: [20.0, 2.0, 0.0],
        mode: BodyMode::Dynamic,
        ..RigidBody::default()
    });
    for (mask, lies) in [(0xFFFF, true), (0x8000, true), (0x7FFF, false), (0x0001, false)] {
        (pmx.soft_bodies[0].collision_mask, pmx.rigid_bodies[0].collision_mask) = (mask, mask);
        let mut world = built(&pmx, true);
        run(&mut world, &home(&pmx), 2.0);
        let (cloth, ball) = (lowest(&places(&world, &pmx)), world.body(0).unwrap().w_axis.y);
        assert_eq!((cloth > -0.1, ball > 0.3), (lies, lies), "{mask:04X}: {cloth} {ball}");
        assert!(lies || (cloth < -20.0 && ball < -20.0), "{mask:04X}: {cloth} {ball}");
    }

    // Трение пола — половина: брошенный вдоль него ящик едет v² / (2 · µ · g), где µ — половина трения ящика.
    let mut pmx = pmx_doc::merge::blank();
    pmx.rigid_bodies.push(RigidBody {
        bone: -1,
        size: [1.0, 0.2, 1.0],
        position: [0.0, 0.2, 0.0],
        mass: 1.0,
        friction: 1.0,
        linear_damping: 0.0,
        angular_damping: 0.0,
        shape: BodyShape::Box,
        mode: BodyMode::Dynamic,
        ..RigidBody::default()
    });
    let mut world = built(&pmx, true);
    world.pushes = vec![pmx_physics::Push { body: 0, world: [Vec3::X * 20.0, Vec3::ZERO], ..Default::default() }];
    world.advance(&home(&pmx), 1.0 / 60.0);
    world.pushes.clear();
    run(&mut world, &home(&pmx), 2.0);
    let way = world.body(0).unwrap().w_axis.x;
    assert!((3.3..5.0).contains(&way), "{way}");
}

/// Продолжая с показанной позы, твёрдые тела встают по костям, а ткань висит, где висела.
#[test]
fn bodies_are_put_back_without_the_cloth() {
    let mut pmx = curtain(8);
    pmx.rigid_bodies.push(RigidBody {
        bone: 0,
        size: [0.5, 0.0, 0.0],
        position: [20.0, 2.0, 0.0],
        mode: BodyMode::Dynamic,
        ..RigidBody::default()
    });
    pmx.vertices.iter_mut().for_each(|v| v.position = [v.position[0], 10.0, v.position[1]]);
    let bones = home(&pmx);
    let (mut world, mut other) = (built(&pmx, false), built(&pmx, false));
    run(&mut world, &bones, 4.0);
    run(&mut other, &bones, 4.0);
    let hung = places(&world, &pmx);
    assert!(lowest(&hung) < 8.0, "{}", lowest(&hung));
    world.reset_bodies(&bones);
    assert_eq!(places(&world, &pmx), hung);
    assert!((world.body(0).unwrap().w_axis.y - 2.0).abs() < 1e-4);
    run(&mut world, &bones, 5.0 / 60.0);
    // Качается она дальше так же, как та, которую не трогали.
    run(&mut other, &bones, 5.0 / 60.0);
    let apart = places(&world, &pmx).iter().zip(places(&other, &pmx)).map(|(a, b)| a.distance(b)).fold(0.0, f32::max);
    assert!(apart < 1e-2, "{apart}");
    world.reset(&bones);
    assert!((lowest(&places(&world, &pmx)) - 10.0).abs() < 1e-3);
}

/// Отпечаток узнаёт другие грани и места вершин, а настройки тела его не меняют.
#[test]
fn a_stamp_tells_one_cloth_from_another() {
    use pmx_physics::cloth::stamp;
    let pmx = curtain(4);
    let own = stamp(&pmx);
    assert!(own.is_some());
    let changed = |change: fn(&mut Pmx)| {
        let mut other = pmx.clone();
        change(&mut other);
        stamp(&other)
    };
    assert_eq!(changed(|p| p.soft_bodies[0].total_mass *= 2.0), own);
    assert_eq!(changed(|p| p.soft_bodies.clear()), None);
    assert_ne!(changed(|p| p.vertices.reverse()), own);
    assert_ne!(changed(|p| p.faces.rotate_left(3)), own);
}

#[test]
fn cloth_covers_a_ball_and_pushes_a_light_one() {
    let mut pmx = sheet(12, 6.0);
    pmx.rigid_bodies.push(RigidBody { bone: 0, size: [1.5, 0.0, 0.0], position: [0.0, 3.0, 0.0], ..RigidBody::default() });
    // За один проход Bullet растягивает ткань так, что шар проходит сквозь неё; так же и в PMX Editor.
    pmx.soft_bodies[0].p_it = 4;
    let mut world = built(&pmx, false);
    run(&mut world, &home(&pmx), 1.0);
    let after = places(&world, &pmx);
    let middle = after.iter().min_by(|a, b| a.x.hypot(a.z).total_cmp(&b.x.hypot(b.z))).unwrap();
    assert!((4.1..5.2).contains(&middle.y), "середина лежит на шаре: {middle:?}");
    assert!(after.iter().all(|p| p.distance(Vec3::new(0.0, 3.0, 0.0)) > 1.2), "ткань не проходит сквозь шар");

    pmx.soft_bodies[0].collision_mask = 0;
    let mut world = built(&pmx, false);
    run(&mut world, &home(&pmx), 1.0);
    assert!(lowest(&places(&world, &pmx)) < -10.0 && places(&world, &pmx).iter().all(|p| p.y < 0.0), "без столкновений падает мимо");

    // Тело, отданное физике, ложится на натянутое полотно, а мимо полотна падает.
    let mut pmx = sheet(12, 6.0);
    pmx.soft_bodies[0].pins = (0..pmx.vertices.len() as u32).filter(|v| pmx.vertices[*v as usize].position[0].abs() > 1.99).collect();
    (pmx.soft_bodies[0].p_it, pmx.soft_bodies[0].total_mass) = (10, 3.0);
    let ball = RigidBody {
        bone: -1,
        size: [0.8, 0.0, 0.0],
        position: [0.0, 8.0, 0.0],
        mass: 0.1,
        mode: BodyMode::Dynamic,
        ..RigidBody::default()
    };
    pmx.rigid_bodies.push(ball);
    let mut world = built(&pmx, false);
    run(&mut world, &home(&pmx), 1.0);
    let held = world.body(0).unwrap().w_axis.y;
    assert!(held > 3.0, "полотно держит шар: {held}");
}

#[test]
fn pins_follow_the_bones() {
    let pmx = curtain(6);
    let mut world = built(&pmx, false);
    let mut bones = home(&pmx);
    for _ in 0..60 {
        bones.iter_mut().for_each(|b| b.w_axis.x += 0.05);
        world.advance(&bones, 1.0 / 60.0);
    }
    run(&mut world, &bones, 3.0);
    let after = places(&world, &pmx);
    for pin in &pmx.soft_bodies[0].pins {
        let there = Vec3::from(pmx.vertices[*pin as usize].position) + Vec3::X * 3.0;
        assert!(after[*pin as usize].distance(there) < 1e-3, "{} {there}", after[*pin as usize]);
    }
    let centre = after.iter().sum::<Vec3>() / after.len() as f32;
    assert!((centre.x - 3.0).abs() < 0.5, "полотно пришло за краем: {centre}");
    // Сброс ставит ткань по позе сразу, без полёта через сцену.
    bones.iter_mut().for_each(|b| b.w_axis.x += 100.0);
    world.reset(&bones);
    for (at, v) in places(&world, &pmx).iter().zip(&pmx.vertices) {
        assert!(at.distance(Vec3::from(v.position) + Vec3::X * 103.0) < 1e-2);
    }
}

#[test]
fn anchors_tie_cloth_to_bodies() {
    // Верёвка висит на теле, которое ведёт кость.
    let mut pmx = figure(Figure::Rope { length: 5.0, segments: 10 }, [0.0, 10.0, 0.0]);
    let pins = std::mem::take(&mut pmx.soft_bodies[0].pins);
    pmx.rigid_bodies.push(RigidBody { bone: 0, size: [0.1; 3], position: [0.0, 10.5, 0.0], collision_mask: 0, ..RigidBody::default() });
    pmx.soft_bodies[0].anchors = pins.iter().map(|v| SoftBodyAnchor { rigid_body: 0, vertex: *v, near: false }).collect();
    pmx.soft_bodies[0].p_it = 4;
    let mut world = built(&pmx, false);
    run(&mut world, &home(&pmx), 2.0);
    let after = places(&world, &pmx);
    let tied = after[pins[0] as usize].distance(pmx.vertices[pins[0] as usize].position.into());
    assert!(tied < 0.3, "{tied}");
    let low = lowest(&after);
    assert!((3.0..5.5).contains(&low), "{low}");
    assert_eq!(world.cloth_state()[0].0.anchors as usize, pins.len());

    // «Рядом»: тело, отданное физике, само стоит на своём узле.
    let mut pmx = curtain(6);
    let corner = (0..pmx.vertices.len()).min_by(|a, b| pmx.vertices[*a].position[1].total_cmp(&pmx.vertices[*b].position[1])).unwrap();
    let at = pmx.vertices[corner].position;
    pmx.rigid_bodies.push(RigidBody {
        bone: -1,
        size: [0.1; 3],
        position: at,
        mass: 0.1,
        mode: BodyMode::Dynamic,
        collision_mask: 0,
        ..RigidBody::default()
    });
    pmx.soft_bodies[0].anchors = vec![SoftBodyAnchor { rigid_body: 0, vertex: corner as u32, near: true }];
    let mut world = built(&pmx, false);
    run(&mut world, &home(&pmx), 1.0);
    let body = world.body(0).unwrap().w_axis.truncate();
    assert!(body.distance(places(&world, &pmx)[corner]) < 1e-4);
}

#[test]
fn settings_reach_bullet() {
    let mut pmx = curtain(4);
    let vertices = pmx.vertices.len();
    let pins = pmx.soft_bodies[0].pins.len() as f32;
    pmx.rigid_bodies.push(RigidBody { bone: 0, position: [0.0, 30.0, 0.0], ..RigidBody::default() });
    let soft = &mut pmx.soft_bodies[0];
    (soft.group, soft.collision_mask, soft.flags, soft.bending_link_distance) = (3, 0x1234, SoftBodyFlags::B_LINK, 2);
    (soft.total_mass, soft.margin, soft.aero_model) = (5.0, 0.125, 4);
    (soft.vcf, soft.dp, soft.dg, soft.lf, soft.pr, soft.vc) = (0.01, 0.02, 0.03, 0.04, 0.05, 0.06);
    (soft.df, soft.mt, soft.chr, soft.khr, soft.shr, soft.ahr) = (0.07, 0.08, 0.09, 0.10, 0.11, 0.12);
    (soft.srhr_cl, soft.skhr_cl, soft.sshr_cl) = (0.13, 0.14, 0.15);
    (soft.sr_splt_cl, soft.sk_splt_cl, soft.ss_splt_cl) = (0.16, 0.17, 0.18);
    (soft.v_it, soft.p_it, soft.d_it, soft.c_it) = (1, 2, 3, 5);
    (soft.lst, soft.ast, soft.vst) = (0.21, 0.22, 0.23);
    soft.anchors = vec![SoftBodyAnchor { rigid_body: 0, vertex: soft.pins[0] + 1, near: false }];
    let (counts, read) = built(&pmx, false).cloth_state()[0];
    assert_eq!((read.collision_group, read.collision_mask), (3, 0x1234));
    assert_eq!((read.margin, read.aero_model), (0.125, 4));
    let share = 5.0 / vertices as f32;
    assert!((read.total_mass - (5.0 - share * pins)).abs() < 1e-3, "масса поровну, закреплённые её не имеют: {}", read.total_mass);
    let config: [f32; 18] = std::array::from_fn(|i| (i + 1) as f32 * 0.01);
    assert_eq!(read.config.map(|v| (v * 100.0).round()), config.map(|v| (v * 100.0).round()));
    assert_eq!((read.iterations, read.stiffness), ([1, 2, 3, 5], [0.21, 0.22, 0.23]));
    assert_eq!((counts.nodes as usize, counts.faces as usize), (vertices, pmx.faces.len() / 3));
    assert!(counts.bending_links > 0 && counts.clusters == 0 && counts.pins as f32 == pins && counts.anchors <= 1);

    let soft = &mut pmx.soft_bodies[0];
    (soft.flags, soft.cluster_count) = (SoftBodyFlags::CLUSTER | SoftBodyFlags::LINK_CROSS, 4);
    let (counts, _) = built(&pmx, false).cloth_state()[0];
    assert!(counts.bending_links == 0 && (2..=5).contains(&counts.clusters), "{counts:?}");
}

/// Связи через вершину те же, что находит сам Bullet: пары на расстоянии ровно `distance` рёбер.
#[test]
fn bending_links_join_nodes_at_the_given_distance() {
    for distance in [1, 2, 3, 5] {
        let mut pmx = curtain(5);
        pmx.soft_bodies[0].pins.clear();
        (pmx.soft_bodies[0].flags, pmx.soft_bodies[0].bending_link_distance) = (SoftBodyFlags::B_LINK, distance);
        let n = pmx.vertices.len();
        let mut way = vec![vec![1000; n]; n];
        for f in pmx.faces.as_chunks::<3>().0 {
            for (a, b) in [(0, 1), (1, 2), (2, 0)] {
                let (a, b) = (f[a] as usize, f[b] as usize);
                (way[a][b], way[b][a]) = (1, 1);
            }
        }
        for k in 0..n {
            for i in 0..n {
                for j in 0..n {
                    way[i][j] = way[i][j].min(way[i][k] + way[k][j]);
                }
            }
        }
        let wanted = (0..n).flat_map(|i| (0..i).map(move |j| (i, j))).filter(|(i, j)| distance > 1 && way[*i][*j] == distance).count();
        let (counts, _) = built(&pmx, false).cloth_state()[0];
        assert_eq!(counts.bending_links as usize, wanted, "{distance}");
    }
}

#[test]
fn clusters_collide_too() {
    let mut pmx = sheet(8, 6.0);
    pmx.rigid_bodies.push(RigidBody { bone: 0, size: [1.5, 0.0, 0.0], position: [0.0, 3.0, 0.0], ..RigidBody::default() });
    (pmx.soft_bodies[0].flags, pmx.soft_bodies[0].cluster_count) = (SoftBodyFlags::CLUSTER, 16);
    let mut world = built(&pmx, false);
    run(&mut world, &home(&pmx), 0.7);
    let after = places(&world, &pmx);
    let middle = after.iter().min_by(|a, b| a.x.hypot(a.z).total_cmp(&b.x.hypot(b.z))).unwrap();
    assert!(middle.y > 3.5, "{middle:?}");
}

/// Что бы ни было в файле, расчёт не падает и не виснет, а твёрдые тела считаются дальше.
#[test]
fn broken_soft_bodies_do_no_harm() {
    type Spoil = fn(&mut Pmx);
    let spoils: [(&str, Spoil); 22] = [
        ("нет материала", |p| p.soft_bodies[0].material = 99),
        ("отрицательный материал", |p| p.soft_bodies[0].material = -1),
        ("пустой материал", |p| p.materials.last_mut().unwrap().index_count = 0),
        ("граней меньше, чем сказано", |p| p.materials.last_mut().unwrap().index_count = i32::MAX / 3 * 3),
        ("грани без вершин", |p| p.faces.iter_mut().for_each(|f| *f = u32::MAX)),
        ("всё в одной точке", |p| p.vertices.iter_mut().for_each(|v| v.position = [1.0; 3])),
        ("всё в одной точке, скорости", |p| {
            p.vertices.iter_mut().for_each(|v| v.position = [1.0; 3]);
            p.soft_bodies[0].v_it = 4;
        }),
        ("место — не число", |p| p.vertices[3].position[1] = f32::NAN),
        ("место в бесконечности", |p| p.vertices[3].position[1] = 1e30),
        ("числа — не числа", |p| {
            let s = &mut p.soft_bodies[0];
            for v in [&mut s.vcf, &mut s.dp, &mut s.dg, &mut s.lf, &mut s.pr, &mut s.vc, &mut s.df, &mut s.mt, &mut s.chr, &mut s.khr] {
                *v = f32::NAN;
            }
            (s.total_mass, s.margin, s.lst, s.ahr) = (f32::NAN, f32::INFINITY, f32::NEG_INFINITY, f32::NAN);
        }),
        ("огромные числа", |p| {
            let s = &mut p.soft_bodies[0];
            (s.dg, s.lf, s.pr, s.vc, s.mt, s.margin, s.total_mass) = (1e30, 1e30, 1e30, 1e30, 1e30, 1e30, 1e-30);
            s.aero_model = 3;
        }),
        ("давление у плоского", |p| p.soft_bodies[0].pr = 1000.0),
        ("объём у плоского", |p| (p.soft_bodies[0].vc, p.soft_bodies[0].mt) = (1.0, 1.0)),
        ("проходов без конца", |p| {
            let s = &mut p.soft_bodies[0];
            (s.v_it, s.p_it, s.d_it, s.c_it) = (i32::MAX, i32::MAX, i32::MAX, i32::MAX);
        }),
        ("проходов меньше нуля", |p| {
            let s = &mut p.soft_bodies[0];
            (s.v_it, s.p_it, s.d_it, s.c_it, s.aero_model) = (-1, -5, i32::MIN, -1, -7);
        }),
        ("чужие привязки", |p| {
            p.soft_bodies[0].anchors = vec![
                SoftBodyAnchor { rigid_body: 77, vertex: 0, near: true },
                SoftBodyAnchor { rigid_body: -1, vertex: 0, near: true },
                SoftBodyAnchor { rigid_body: 0, vertex: 99_999, near: true },
                SoftBodyAnchor { rigid_body: 1, vertex: 0, near: true },
            ];
            p.soft_bodies[0].pins.push(99_999);
        }),
        ("закреплено всё", |p| {
            p.soft_bodies[0].pins = (0..p.vertices.len() as u32).collect();
            p.soft_bodies[0].anchors = vec![SoftBodyAnchor { rigid_body: 1, vertex: 0, near: true }];
            p.soft_bodies[0].v_it = 3;
        }),
        ("связи без конца", |p| {
            (p.soft_bodies[0].flags, p.soft_bodies[0].bending_link_distance) = (SoftBodyFlags(7), i32::MAX)
        }),
        ("связи назад", |p| (p.soft_bodies[0].flags, p.soft_bodies[0].bending_link_distance) = (SoftBodyFlags(7), i32::MIN)),
        ("кластеров без конца", |p| {
            (p.soft_bodies[0].flags, p.soft_bodies[0].cluster_count) = (SoftBodyFlags::CLUSTER, i32::MAX)
        }),
        ("верёвка из кластеров", |p| {
            (p.soft_bodies[0].flags, p.soft_bodies[0].cluster_count) = (SoftBodyFlags::CLUSTER, i32::MAX);
            p.soft_bodies[0].shape = SoftBodyShape::Rope;
        }),
        ("кластеры в одной точке", |p| {
            p.vertices.iter_mut().for_each(|v| v.position = [0.0, 3.0, 0.0]);
            (p.soft_bodies[0].flags, p.soft_bodies[0].cluster_count) = (SoftBodyFlags::CLUSTER, -4);
        }),
    ];
    for (name, spoil) in spoils {
        let mut pmx = sheet(8, 4.0);
        pmx.rigid_bodies.push(RigidBody {
            bone: -1,
            size: [0.5; 3],
            position: [0.0, 6.0, 0.0],
            mass: 1.0,
            mode: BodyMode::Dynamic,
            ..RigidBody::default()
        });
        pmx.rigid_bodies.push(RigidBody { bone: 0, size: [1.0; 3], position: [0.0, 2.0, 0.0], ..RigidBody::default() });
        spoil(&mut pmx);
        let bones = home(&pmx);
        let mut world = built(&pmx, true);
        run(&mut world, &bones, 1.0);
        let ball = world.body(0).unwrap_or_else(|| panic!("{name}: тело потеряно"));
        assert!(ball.is_finite(), "{name}: {ball}");
        assert!(world.cloth().iter().all(|(_, at, n)| at.iter().chain(n).all(|v| v.is_finite())), "{name}");
        world.reset(&bones);
        run(&mut world, &bones, 0.1);
    }
}

/// Мир, в котором мягкого тела нет или считать его нечем, даёт те же числа до последнего знака.
#[test]
fn a_world_without_soft_bodies_is_the_same() {
    let mut pmx = pmx_doc::merge::blank();
    for i in 0..12 {
        let body = RigidBody {
            bone: if i == 0 { 0 } else { -1 },
            size: [0.4, 0.6, 0.3],
            position: [0.3 * i as f32, 8.0 - i as f32 * 0.7, 0.1 * i as f32],
            rotation: [0.1 * i as f32, 0.2, 0.0],
            mass: 1.0 + i as f32 * 0.1,
            shape: [BodyShape::Box, BodyShape::Sphere, BodyShape::Capsule][i % 3],
            mode: if i == 0 { BodyMode::Static } else { BodyMode::Dynamic },
            ..RigidBody::default()
        };
        pmx.rigid_bodies.push(body);
        if i > 0 {
            let joint =
                Joint { body_a: i as i32 - 1, body_b: i as i32, position: [0.3 * i as f32, 8.3 - i as f32 * 0.7, 0.0], ..Joint::default() };
            pmx.joints.push(joint);
        }
    }
    let track = |pmx: &Pmx| {
        let mut world = built(pmx, true);
        run(&mut world, &home(pmx), 2.0);
        (0..12).map(|i| world.body(i).unwrap().to_cols_array().map(f32::to_bits)).collect::<Vec<_>>()
    };
    let alone = track(&pmx);
    let mut with = pmx.clone();
    with.soft_bodies.push(SoftBody { material: 50, ..SoftBody::default() });
    assert_eq!(alone, track(&with));
    // Мягкое тело, которое ничего не касается, твёрдым не мешает и в своём мире.
    let cloth = curtain(3);
    let mut far = pmx.clone();
    far.vertices = cloth.vertices.clone();
    far.faces = cloth.faces.clone();
    far.materials = cloth.materials.clone();
    far.soft_bodies = cloth.soft_bodies.clone();
    far.soft_bodies[0].collision_mask = 0;
    let beside = track(&far);
    let place = |all: &[[u32; 16]], i: usize| Vec3::new(f32::from_bits(all[i][12]), f32::from_bits(all[i][13]), f32::from_bits(all[i][14]));
    (0..12).for_each(|i| assert!(place(&alone, i).distance(place(&beside, i)) < 1e-3, "{i}"));
}

/// Ткань из нескольких кусков: шов, у которого вершины двойные, или оборки. Для таких дерево граней Bullet
/// строилось бы вечно.
#[test]
fn cloth_of_several_pieces_is_built() {
    let (mut pmx, other) = (curtain(8), sheet(6, 3.0));
    let (vertices, faces) = (pmx.vertices.len() as u32, other.faces.len() as i32);
    pmx.vertices.extend(other.vertices);
    let material = pmx.soft_bodies[0].material as usize;
    assert_eq!(material, pmx.materials.len() - 1);
    pmx.faces.extend(other.faces.iter().map(|v| v + vertices));
    pmx.materials[material].index_count += faces;
    let mut world = built(&pmx, true);
    run(&mut world, &home(&pmx), 1.0);
    let (counts, _) = world.cloth_state()[0];
    assert_eq!(counts.nodes as usize, pmx.vertices.len());
    assert!(!counts.is_broken());
    let after = places(&world, &pmx);
    assert!(lowest(&after[..vertices as usize]) > 5.0 && lowest(&after[vertices as usize..]) < 1.0);
}

/// Узлы, улетевшие за пределы чисел, убирают из мира одно мягкое тело; заново поставленное считается опять.
#[test]
fn a_runaway_body_leaves_the_world_and_comes_back() {
    use mmd_anim_physics_bullet::{BulletWorld, RigidBodyDesc, SoftBodyDesc};
    let pmx = sheet(4, 3.0);
    let settings = built(&pmx, false).cloth_state()[0].1;
    let positions: Vec<[f32; 3]> = pmx.vertices.iter().map(|v| v.position).collect();
    let faces: Vec<[i32; 3]> = pmx.faces.as_chunks::<3>().0.iter().map(|f| f.map(|v| v as i32)).collect();
    let desc = SoftBodyDesc { settings, rope: false, positions: &positions, faces: &faces, pins: &[], anchors: &[] };
    assert!(BulletWorld::new().unwrap().add_soft_body(&desc).is_err(), "обычный мир мягких тел не берёт");

    let mut world = BulletWorld::new_soft().unwrap();
    let ball = world.add_rigidbody(RigidBodyDesc::dynamic_sphere(0.5, [0.0, 3.2, 0.0], 1.0)).unwrap();
    let soft = world.add_soft_body(&desc).unwrap();
    for node in 0..positions.len() as i32 {
        world.push_soft_body_node(soft, node, [9e8, -9e8, 9e8]).unwrap();
    }
    world.step_with_fixed_substep(1.0 / 60.0, 0, 1.0 / 60.0).unwrap();
    assert!(world.soft_body_counts(soft).unwrap().is_broken());
    for _ in 0..30 {
        world.step_with_fixed_substep(1.0 / 60.0, 0, 1.0 / 60.0).unwrap();
    }
    let at = world.rigidbody_transform(ball).unwrap().position;
    assert!(at[1] < 0.0 && at.iter().all(|v| v.abs() < 50.0), "{at:?}");

    assert!(world.set_soft_body_nodes(soft, &positions[1..], None).is_err());
    let mut bad = positions.clone();
    bad[2][0] = f32::NAN;
    assert!(world.set_soft_body_nodes(soft, &bad, None).is_err());
    world.set_soft_body_nodes(soft, &positions, None).unwrap();
    assert!(!world.soft_body_counts(soft).unwrap().is_broken());
    world.step_with_fixed_substep(1.0 / 60.0, 0, 1.0 / 60.0).unwrap();
    let y = world.soft_body_nodes(soft).unwrap().positions[0][1];
    assert!((2.9..3.0).contains(&y), "{y}");
}
