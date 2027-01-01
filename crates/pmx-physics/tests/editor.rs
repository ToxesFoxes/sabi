//! Твёрдые тела в «Трансформациях» и проигрывателе PMX Editor: как ведут себя пол, соединения и подтянутые тела.
//! Числа движения с оригиналом не сверяются: у него Bullet 2.75, у нас новее, и так решено оставить.

use glam::{Mat4, Vec3};
use mmd_format::pmx::*;
use pmx_physics::World;

/// Неподвижный шар и подвижное тело, у каждого своя кость.
fn pair(falls: (BodyShape, [f32; 3]), low: f32, high: [f32; 3]) -> Pmx {
    let mut p = Pmx::default();
    p.header.version = 2.1;
    for (i, ((shape, size), position)) in [((BodyShape::Sphere, [0.3, 0.0, 0.0]), [0.0, low, 0.0]), (falls, high)].into_iter().enumerate() {
        p.bones.push(Bone { name: format!("b{i}"), position, parent: -1, ..Bone::default() });
        let mode = if i == 0 { BodyMode::Static } else { BodyMode::Dynamic };
        p.rigid_bodies.push(RigidBody {
            name: format!("t{i}"),
            bone: i as _,
            shape,
            size,
            position,
            mode,
            mass: 1.0,
            friction: 0.5,
            group: i as u8,
            collision_mask: 0xffff,
            linear_damping: 0.0,
            angular_damping: 0.0,
            restitution: 0.0,
            ..RigidBody::default()
        });
    }
    p
}

/// Тонкая капсула на соединении с неподвижным шаром; друг друга они не задевают.
fn hung(joint: Joint) -> Pmx {
    let mut p = pair((BodyShape::Capsule, [0.1, 1.0, 0.0]), 20.0, [0.8, 19.0, 0.0]);
    p.rigid_bodies.iter_mut().for_each(|body| body.collision_mask = 0);
    p.joints.push(Joint { name: "s".into(), body_a: 0, body_b: 1, position: [0.0, 20.0, 0.0], ..joint });
    p
}

fn world(pmx: &Pmx, bones: &[Mat4]) -> World {
    let mut world = World::empty(true);
    world.editor = true;
    world.pull = Some(2.0);
    world.set_gravity([0.0, -98.1, 0.0]);
    world.add(pmx, bones);
    world
}

fn run(world: &mut World, bones: &[Mat4], steps: usize) {
    for _ in 0..steps {
        world.advance(bones, 1.0 / 60.0);
    }
}

fn bones(pmx: &Pmx) -> Vec<Mat4> {
    pmx.bones.iter().map(|b| Mat4::from_translation(b.position.into())).collect()
}

fn place(world: &World) -> Vec3 {
    world.body(1).unwrap().w_axis.truncate()
}

/// Ящик, упавший углом, ложится на пол, а не тонет в нём.
#[test]
fn a_tilted_box_comes_to_rest_on_the_floor() {
    let mut pmx = pair((BodyShape::Box, [0.5, 0.3, 0.4]), 50.0, [0.0, 2.0, 0.0]);
    pmx.rigid_bodies[1].rotation = [0.4, 0.0, 0.3];
    let bones = bones(&pmx);
    let mut world = world(&pmx, &bones);
    run(&mut world, &bones, 600);
    let y = place(&world).y;
    assert!((0.25..0.55).contains(&y), "{}", place(&world));
}

/// Мотор ползунка доводит тело до предела. Место снято с работающего PMX Editor 0.2.3.6.
#[test]
fn a_slider_motor_brings_the_body_to_its_limit() {
    let pmx = hung(Joint {
        kind: JointKind::Slider,
        linear_lower: [-1.0, 0.0, 0.0],
        linear_upper: [1.0, 0.0, 0.0],
        linear_spring: [1.0, 5.0, 100.0],
        ..Joint::default()
    });
    let bones = bones(&pmx);
    let mut world = world(&pmx, &bones);
    run(&mut world, &bones, 40);
    assert!(place(&world).distance(Vec3::new(1.799736, 19.0, 0.0)) < 1e-3, "{}", place(&world));
}

/// Опора прыгает на 10 вбок: тело подтягивается к ней и останавливается, а не уносится скоростью, с которой отставало.
#[test]
fn a_pulled_body_stops() {
    let pmx = hung(Joint { angular_lower: [0.0, 0.0, -0.5], angular_upper: [3.0; 3], ..Joint::default() });
    let mut bones = bones(&pmx);
    let mut world = world(&pmx, &bones);
    run(&mut world, &bones, 5);
    bones[0] = Mat4::from_translation(Vec3::X * 10.0) * bones[0];
    run(&mut world, &bones, 1);
    let pulled = place(&world);
    assert!(pulled.distance(Vec3::new(10.0, 20.0, 0.0)) < 2.0, "{pulled}");
    run(&mut world, &bones, 1);
    let next = place(&world);
    assert!(next.distance(pulled) < 0.3, "{pulled}, потом {next}");
}
