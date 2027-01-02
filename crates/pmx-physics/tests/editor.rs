//! Твёрдые тела PMX Editor. Числа сняты с работающего PMX Editor 0.2.3.6: место второго тела после стольких-то шагов.

use glam::{Mat4, Vec3};
use mmd_format::pmx::*;
use pmx_physics::World;

/// Неподвижное тело и подвижное, у каждого своя кость.
fn pair(under: (BodyShape, [f32; 3]), falls: (BodyShape, [f32; 3]), low: f32, high: [f32; 3]) -> Pmx {
    let mut p = Pmx::default();
    p.header.version = 2.1;
    for (i, ((shape, size), position)) in [(under, [0.0, low, 0.0]), (falls, high)].into_iter().enumerate() {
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

/// Случаи, чьи числа сняты с PMX Editor 0.2.3.6.
fn measured(case: usize) -> Pmx {
    use BodyShape::{Box, Capsule, Sphere};
    let ball = (Sphere, [0.3, 0.0, 0.0]);
    let plate = (Box, [1.0, 0.2, 1.0]);
    let mut p = match case {
        0 => pair(ball, ball, 50.0, [0.0, 20.0, 0.0]),
        1 => pair(ball, ball, 50.0, [0.0, 2.0, 0.0]),
        2 => pair(plate, (Box, [0.3, 0.4, 0.25]), 5.0, [0.9, 6.2, 0.1]),
        3 => pair((Capsule, [0.5, 1.0, 0.0]), (Box, [0.3, 0.4, 0.25]), 5.0, [0.2, 7.0, 0.1]),
        4 => pair(plate, (Capsule, [0.1, 1.0, 0.0]), 5.0, [0.95, 6.5, 0.0]),
        _ => pair(ball, (Capsule, [0.1, 1.0, 0.0]), 20.0, [0.8, 19.0, 0.0]),
    };
    let body = &mut p.rigid_bodies[1];
    match case {
        0 => (body.linear_damping, body.angular_damping) = (0.5, 0.5),
        1 => body.restitution = 0.8,
        _ => {}
    }
    if case >= 5 {
        for body in &mut p.rigid_bodies {
            body.collision_mask = 0;
        }
        let turn = [[0.0, 0.0, 0.5], [0.0, 0.0, 0.5], [0.0, 0.0, 0.5], [0.0; 3], [0.0, 0.0, 0.5], [0.0, 0.0, 0.5]][case - 5];
        let kind =
            [JointKind::Spring6Dof, JointKind::SixDof, JointKind::Hinge, JointKind::Slider, JointKind::Spring6Dof, JointKind::Spring6Dof]
                [case - 5];
        let back = turn.map(|t: f32| if t == 0.0 { 0.0 } else { -t });
        let mut joint = Joint {
            name: "s".into(),
            kind,
            body_a: 0,
            body_b: 1,
            position: [0.0, 20.0, 0.0],
            angular_lower: back,
            angular_upper: turn,
            ..Joint::default()
        };
        match case {
            5 => joint.angular_spring = [0.0, 0.0, 200.0],
            8 => {
                joint.linear_lower = [-1.0, 0.0, 0.0];
                joint.linear_upper = [1.0, 0.0, 0.0];
                joint.linear_spring = [1.0, 5.0, 100.0];
            }
            10 => joint.angular_upper = [3.0; 3],
            9 => {
                joint.linear_lower = [-5.0; 3];
                joint.linear_upper = [5.0; 3];
            }
            _ => {}
        }
        p.joints.push(joint);
    }
    p
}

/// Случай и места подвижного тела: номер шага и точка.
type Shown<'a> = (usize, &'a [(usize, [f32; 3])]);

#[test]
fn bodies_move_as_in_a_running_pmx_editor() {
    let shown: [Shown; 9] = [
        // Падение с затуханием, отскок от пола, тонкая капсула на краю плиты.
        (0, &[(20, [0.0, 14.734267, 0.0]), (40, [0.0, 0.878545, 0.0])]),
        (1, &[(12, [0.0, 0.45664, 0.0]), (20, [0.0, 1.51676, 0.0]), (30, [0.0, 0.38941, 0.0])]),
        (4, &[(20, [0.95359, 5.796513, -0.002295]), (40, [1.086938, 5.769205, -0.091369])]),
        // Соединения: пружинное у предела, обычное, шарнир, ползунок с мотором, свободная ось.
        (5, &[(4, [0.699703, 18.909248, 0.0]), (12, [0.252198, 18.742643, 0.0]), (30, [0.22263, 18.735468, 0.0])]),
        (6, &[(8, [0.366979, 18.765385, 0.0]), (12, [0.131718, 18.723438, 0.0]), (20, [0.274246, 18.74907, 0.0])]),
        (7, &[(8, [0.8, 18.982504, 0.0]), (40, [0.8, 18.979105, 0.0])]),
        (8, &[(8, [1.466667, 19.0, 0.0]), (20, [1.777094, 19.0, 0.0]), (40, [1.799736, 19.0, 0.0])]),
        (9, &[(20, [0.8, 13.393284, 0.0]), (30, [0.8, 13.859861, 0.0]), (40, [0.8, 13.729624, 0.0])]),
        // После пятого шага опора прыгает на 10 вбок: тело подтягивается к ней и останавливается.
        (
            10,
            &[
                (5, [0.627206, 18.87289, 0.0]),
                (6, [9.236112, 18.97215, 0.0]),
                (10, [8.730182, 20.080803, 0.0]),
                (20, [8.866679, 20.597284, 0.0]),
            ],
        ),
    ];
    for (case, places) in shown {
        let pmx = measured(case);
        let mut bones: Vec<Mat4> = pmx.bones.iter().map(|b| Mat4::from_translation(b.position.into())).collect();
        let mut world = World::empty(true);
        world.editor = true;
        world.pull = Some(2.0);
        world.set_gravity([0.0, -98.1, 0.0]);
        world.add(&pmx, &bones);
        for step in 1..=40 {
            if case == 10 && step == 6 {
                bones[0] = Mat4::from_translation(Vec3::X * 10.0) * bones[0];
            }
            world.advance(&bones, 1.0 / 60.0);
            if let Some((_, place)) = places.iter().find(|(n, _)| *n == step) {
                let ours = world.body(1).unwrap().w_axis.truncate();
                assert!(ours.distance((*place).into()) < 1e-3, "случай {case}, шаг {step}: {ours}, а не {place:?}");
            }
        }
    }
}

/// Ящик, упавший углом, ложится на пол, а не тонет в нём.
#[test]
fn a_tilted_box_comes_to_rest_on_the_floor() {
    let mut pmx = pair((BodyShape::Sphere, [0.3, 0.0, 0.0]), (BodyShape::Box, [0.5, 0.3, 0.4]), 50.0, [0.0, 2.0, 0.0]);
    pmx.rigid_bodies[1].rotation = [0.4, 0.0, 0.3];
    let bones: Vec<Mat4> = pmx.bones.iter().map(|b| Mat4::from_translation(b.position.into())).collect();
    let mut world = World::empty(true);
    world.editor = true;
    world.add(&pmx, &bones);
    (0..600).for_each(|_| _ = world.advance(&bones, 1.0 / 60.0));
    let y = world.body(1).unwrap().w_axis.y;
    assert!((0.25..0.55).contains(&y), "{}", y);
}
