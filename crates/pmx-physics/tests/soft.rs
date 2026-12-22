//! Мягкие тела: ткань висит на закреплённых вершинах, ложится на тела и пол.

use glam::{Mat4, Vec3};
use mmd_format::pmx::*;
use pmx_anim::{Deformed, Rig, deform};
use pmx_doc::primitive::{self, Figure, FigureOptions};
use pmx_physics::World;
use pmx_physics::soft::SoftWorld;

fn cloth(figure: Figure, position: [f32; 3]) -> Pmx {
    let mut pmx = pmx_doc::merge::blank();
    let options = FigureOptions { name: "ткань".into(), position, material: None, bone: false, body: false, soft_body: true };
    primitive::create(&mut pmx, &figure, &options);
    pmx
}

fn posed(pmx: &Pmx) -> (Vec<Mat4>, Vec<Deformed>) {
    let pose = Rig::new(pmx).pose(pmx, None, 0.0);
    let shown = deform(pmx, &pose);
    (pose.global, shown)
}

fn run(pmx: &Pmx, floor: bool, seconds: f32) -> Vec<Vec3> {
    let (bones, mut shown) = posed(pmx);
    let mut world = World::with_floor(pmx, &bones, floor);
    let mut soft = SoftWorld::new(pmx, &shown);
    let start = shown.clone();
    for _ in 0..(seconds * 60.0) as usize {
        world.advance(&bones, 1.0 / 60.0);
        soft.advance(pmx, &start, Some(&world), floor, 1.0 / 60.0);
    }
    soft.apply(&mut shown);
    shown.iter().map(|v| Vec3::from(v.position)).collect()
}

#[test]
fn a_curtain_hangs_and_keeps_its_size() {
    let mut pmx = cloth(Figure::Plane { width: 4.0, height: 4.0, columns: 8, rows: 8 }, [0.0, 10.0, 0.0]);
    let before: Vec<Vec3> = pmx.vertices.iter().map(|v| v.position.into()).collect();
    let after = run(&pmx, false, 3.0);
    for pin in &pmx.soft_bodies[0].pins {
        assert!(after[*pin as usize].distance(before[*pin as usize]) < 1e-4, "верхний край закреплён");
    }
    let low = after.iter().map(|p| p.y).fold(f32::MAX, f32::min);
    assert!((7.0..=8.05).contains(&low), "низ провис немного, ткань не растянулась: {low}");
    // Без креплений ткань падает и ложится на пол.
    pmx.soft_bodies[0].pins.clear();
    let after = run(&pmx, true, 4.0);
    assert!(after.iter().all(|p| p.y > -1e-3 && p.is_finite()));
    assert!(after.iter().map(|p| p.y).fold(f32::MAX, f32::min) < 0.05);
}

#[test]
fn cloth_rests_on_a_ball_and_ignores_other_groups() {
    let mut pmx = cloth(Figure::Plane { width: 4.0, height: 4.0, columns: 12, rows: 12 }, [0.0, 0.0, 0.0]);
    for v in &mut pmx.vertices {
        // Полотно лежит горизонтально над шаром.
        v.position = [v.position[0], 6.0, v.position[1]];
    }
    pmx.soft_bodies[0].pins.clear();
    pmx.rigid_bodies.push(RigidBody { bone: 0, size: [1.5, 0.0, 0.0], position: [0.0, 3.0, 0.0], ..RigidBody::default() });
    let after = run(&pmx, false, 1.5);
    let middle = after.iter().min_by(|a, b| (a.x.hypot(a.z)).total_cmp(&b.x.hypot(b.z))).unwrap();
    assert!((middle.y - 4.5).abs() < 0.4, "середина лежит на шаре: {middle:?}");
    assert!(after.iter().all(|p| p.distance(Vec3::new(0.0, 3.0, 0.0)) > 1.4), "ткань не проходит сквозь шар");
    pmx.soft_bodies[0].collision_mask = 0;
    assert!(run(&pmx, false, 1.5).iter().all(|p| p.y < 0.0), "без столкновений ткань падает мимо");
}

#[test]
fn a_rope_follows_the_body_it_is_tied_to() {
    let mut pmx = cloth(Figure::Rope { length: 5.0, segments: 10 }, [0.0, 10.0, 0.0]);
    let pins = std::mem::take(&mut pmx.soft_bodies[0].pins);
    pmx.rigid_bodies.push(RigidBody { bone: 0, size: [0.1; 3], position: [0.0, 10.5, 0.0], ..RigidBody::default() });
    pmx.soft_bodies[0].anchors = pins.iter().map(|v| SoftBodyAnchor { rigid_body: 0, vertex: *v, near: true }).collect();
    let after = run(&pmx, false, 2.0);
    assert!(after[pins[0] as usize].distance(Vec3::from(pmx.vertices[pins[0] as usize].position)) < 1e-3);
    let low = after.iter().map(|p| p.y).fold(f32::MAX, f32::min);
    assert!((4.7..5.3).contains(&low), "{low}");
}
