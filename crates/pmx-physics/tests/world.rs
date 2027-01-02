//! Физика: тела падают, сталкиваются по группам, держатся на соединениях и ведут кости.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use glam::{Mat4, Quat, Vec3};
use mmd_format::pmx::{BodyMode, BodyShape, Bone, ImpulseOffset, Joint, JointKind, Morph, MorphOffsets, MorphPanel, Pmx, RigidBody};
use pmx_anim::{Inputs, Rig};
use pmx_physics::{World, pushes};

/// Тело-шар без затухания, сталкивается со всеми группами.
fn ball(position: [f32; 3], mode: BodyMode, bone: i32) -> RigidBody {
    RigidBody {
        bone,
        shape: BodyShape::Sphere,
        size: [0.5, 0.0, 0.0],
        position,
        mass: 1.0,
        linear_damping: 0.0,
        angular_damping: 0.0,
        collision_mask: 0xFFFF,
        mode,
        ..RigidBody::default()
    }
}

fn bone(name: &str, parent: i32, position: [f32; 3]) -> Bone {
    Bone { name: name.into(), parent, position, ..Bone::default() }
}

fn rest(pmx: &Pmx) -> Vec<Mat4> {
    pmx.bones.iter().map(|b| Mat4::from_translation(b.position.into())).collect()
}

fn run(world: &mut World, bones: &[Mat4], seconds: f32) {
    // Как в окне: время приходит кадрами по 1/60 секунды.
    for _ in 0..(seconds * 60.0).round() as usize {
        world.advance(bones, 1.0 / 60.0);
    }
}

fn place(world: &World, body: usize) -> Vec3 {
    world.body(body).expect("тело в расчёте").w_axis.truncate()
}

/// MMD считает шагом 1/60 секунды, самое большее десять шагов за вызов.
#[test]
fn a_world_of_mmd_makes_its_steps() {
    let mut pmx = Pmx::default();
    pmx.rigid_bodies.push(ball([0.0, 100.0, 0.0], BodyMode::Dynamic, -1));
    let mut world = World::new(&pmx, &[]);
    assert_eq!([1.0 / 60.0, 0.5].map(|s| world.advance(&[], s)), [2, 8]);
    world.reset(&[]);
    world.mmd = true;
    assert_eq!([1.0 / 120.0, 1.0 / 120.0, 0.101, 0.5].map(|s| world.advance(&[], s)), [0, 1, 6, 10]);
}

/// Соединение в точке `position`; пределы и пружины задаёт вызывающий.
fn joint(a: i32, b: i32, position: [f32; 3]) -> Joint {
    Joint { body_a: a, body_b: b, position, ..Joint::default() }
}

const FREE: ([f32; 3], [f32; 3]) = ([1.0; 3], [-1.0; 3]);
const LOCKED: ([f32; 3], [f32; 3]) = ([0.0; 3], [0.0; 3]);

#[test]
fn a_free_body_falls_as_fast_as_in_mmd() {
    let mut pmx = Pmx::default();
    pmx.rigid_bodies.push(ball([0.0, 100.0, 0.0], BodyMode::Dynamic, -1));
    let mut world = World::new(&pmx, &[]);
    assert_eq!(world.counts(), (1, 0));
    run(&mut world, &[], 0.5);
    // За полсекунды при ускорении 98 единиц/с² тело проходит 12,25 единицы.
    let fallen = 100.0 - place(&world, 0).y;
    assert!((fallen - 12.25).abs() < 0.8, "упало на {fallen}");
    assert!(place(&world, 0).x.abs() < 1e-4, "вбок тело не уходит");

    // Затухание 0,9 отнимает у скорости девять десятых за секунду: тело падает заметно медленнее.
    pmx.rigid_bodies[0].linear_damping = 0.9;
    let mut damped = World::new(&pmx, &[]);
    run(&mut damped, &[], 0.5);
    let slower = 100.0 - place(&damped, 0).y;
    assert!(slower > 4.0 && slower < fallen * 0.8, "с затуханием упало на {slower}");
}

/// Волосы присланной модели тянулись до пола: затухание 1 в MMD гасит и тяжесть,
/// а новый Bullet сам по себе добавляет её после него.
#[test]
fn full_damping_takes_gravity_away() {
    let mut pmx = Pmx::default();
    pmx.bones.push(bone("голова", -1, [0.0, 20.0, 0.0]));
    pmx.rigid_bodies.push(ball([0.0, 20.0, 0.0], BodyMode::Static, 0));
    for n in 1..15 {
        let y = 20.0 - 0.38 * n as f32;
        pmx.rigid_bodies.push(RigidBody {
            collision_mask: 0,
            linear_damping: 1.0,
            angular_damping: 1.0,
            ..ball([0.0, y, 0.0], BodyMode::Dynamic, -1)
        });
        pmx.joints.push(Joint { body_a: n - 1, body_b: n, position: [0.0, y + 0.19, 0.0], ..Joint::default() });
    }
    // Тело само по себе.
    pmx.rigid_bodies.push(RigidBody { linear_damping: 1.0, ..ball([50.0, 20.0, 0.0], BodyMode::Dynamic, -1) });
    let bones = rest(&pmx);
    for mmd in [true, false] {
        let mut world = World::empty(false);
        world.mmd = mmd;
        world.add(&pmx, &bones);
        run(&mut world, &bones, 4.0);
        assert!((place(&world, 15).y - 20.0).abs() < 0.1, "падает: {}", place(&world, 15).y);
        let end = place(&world, 14).y;
        assert!((end - (20.0 - 0.38 * 14.0)).abs() < 1.0, "конец цепочки уехал на {end}");
    }
}

#[test]
fn bodies_collide_only_when_their_groups_allow_it() {
    let mut pmx = Pmx::default();
    pmx.bones.push(bone("пол", -1, [0.0; 3]));
    // Пол — коробка в группе 3, ведомая костью; над ним шар в группе 0.
    pmx.rigid_bodies.push(RigidBody {
        bone: 0,
        shape: BodyShape::Box,
        size: [10.0, 1.0, 10.0],
        position: [0.0, -1.0, 0.0],
        group: 3,
        collision_mask: 0xFFFF,
        mode: BodyMode::Static,
        ..RigidBody::default()
    });
    pmx.rigid_bodies.push(ball([0.0, 3.0, 0.0], BodyMode::Dynamic, -1));
    let bones = rest(&pmx);

    let mut world = World::new(&pmx, &bones);
    run(&mut world, &bones, 2.0);
    let landed = place(&world, 1).y;
    assert!((landed - 0.5).abs() < 0.1, "шар лежит на полу: {landed}");

    // Шар перестал допускать группу 3: пола для него больше нет.
    pmx.rigid_bodies[1].collision_mask = !(1 << 3);
    let mut world = World::new(&pmx, &bones);
    run(&mut world, &bones, 2.0);
    assert!(place(&world, 1).y < -50.0, "шар пролетел сквозь пол: {}", place(&world, 1).y);
}

#[test]
fn a_body_led_by_its_bone_goes_where_the_bone_goes() {
    let mut pmx = Pmx::default();
    pmx.bones.push(bone("рука", -1, [0.0, 10.0, 0.0]));
    pmx.rigid_bodies.push(ball([1.0, 10.0, 0.0], BodyMode::Static, 0));
    let mut bones = rest(&pmx);
    let mut world = World::new(&pmx, &bones);
    run(&mut world, &bones, 0.5);
    assert!((place(&world, 0) - Vec3::new(1.0, 10.0, 0.0)).length() < 1e-4, "ведомое тело не падает");

    // Кость уехала и повернулась на четверть оборота: тело стоит на прежнем месте относительно неё.
    bones[0] = Mat4::from_rotation_translation(Quat::from_rotation_z(std::f32::consts::FRAC_PI_2), Vec3::new(5.0, 10.0, 0.0));
    run(&mut world, &bones, 0.2);
    assert!((place(&world, 0) - Vec3::new(5.0, 11.0, 0.0)).length() < 1e-3, "{:?}", place(&world, 0));
}

/// Якорь на кости 0 и груз на кости 1 под ним, связанные соединением в точке якоря.
fn pendulum(linear: ([f32; 3], [f32; 3]), angular: ([f32; 3], [f32; 3])) -> Pmx {
    let mut pmx = Pmx::default();
    pmx.bones.push(bone("якорь", -1, [0.0, 10.0, 0.0]));
    pmx.bones.push(bone("груз", 0, [0.0, 7.0, 0.0]));
    pmx.rigid_bodies.push(ball([0.0, 10.0, 0.0], BodyMode::Static, 0));
    pmx.rigid_bodies.push(RigidBody { linear_damping: 0.9, angular_damping: 0.9, ..ball([0.0, 7.0, 0.0], BodyMode::Dynamic, 1) });
    // Якорь и груз друг с другом не сталкиваются.
    pmx.rigid_bodies[0].collision_mask = 0;
    pmx.joints.push(Joint {
        linear_lower: linear.0,
        linear_upper: linear.1,
        angular_lower: angular.0,
        angular_upper: angular.1,
        ..joint(0, 1, [0.0, 10.0, 0.0])
    });
    pmx
}

#[test]
fn a_joint_holds_a_hanging_body_and_swings_it_after_its_anchor() {
    let pmx = pendulum(LOCKED, FREE);
    let mut bones = rest(&pmx);
    let mut world = World::new(&pmx, &bones);
    assert_eq!(world.counts(), (2, 1));
    run(&mut world, &bones, 2.0);
    // Груз не упал: он висит на своей длине под якорем.
    assert!((place(&world, 1) - Vec3::new(0.0, 7.0, 0.0)).length() < 0.1, "{:?}", place(&world, 1));

    // Якорь рывком уезжает вбок: груз мотает, но он остаётся на привязи и со временем повисает под якорем.
    bones[0] = Mat4::from_translation(Vec3::new(4.0, 10.0, 0.0));
    run(&mut world, &bones, 0.1);
    let swinging = place(&world, 1);
    assert!((swinging.distance(Vec3::new(4.0, 10.0, 0.0)) - 3.0).abs() < 0.3, "длина привязи сохраняется: {swinging:?}");
    assert!((swinging - Vec3::new(4.0, 7.0, 0.0)).length() > 0.5, "сразу после рывка груз ещё качается: {swinging:?}");
    run(&mut world, &bones, 6.0);
    assert!((place(&world, 1) - Vec3::new(4.0, 7.0, 0.0)).length() < 0.3, "{:?}", place(&world, 1));
}

#[test]
fn locked_angles_make_the_body_follow_its_anchor_rigidly() {
    let pmx = pendulum(LOCKED, LOCKED);
    let mut bones = rest(&pmx);
    let mut world = World::new(&pmx, &bones);
    run(&mut world, &bones, 1.0);
    // Якорь поворачивается на четверть оборота вокруг Z: груз, висевший снизу, уходит вбок.
    bones[0] = Mat4::from_rotation_translation(Quat::from_rotation_z(std::f32::consts::FRAC_PI_2), Vec3::new(0.0, 10.0, 0.0));
    run(&mut world, &bones, 2.0);
    let turned = place(&world, 1);
    assert!((turned - Vec3::new(3.0, 10.0, 0.0)).length() < 0.4, "{turned:?}");
}

#[test]
fn angle_limits_stop_the_swing_and_springs_pull_back() {
    // Груз может качаться вокруг Z не дальше чем на 0,3 радиана в каждую сторону.
    let limit = ([0.0, 0.0, -0.3], [0.0, 0.0, 0.3]);
    let pmx = pendulum(LOCKED, limit);
    let mut bones = rest(&pmx);
    let mut world = World::new(&pmx, &bones);
    // Якорь лёг набок: без предела груз повис бы прямо вниз, с пределом — не дальше 0,3 радиана от оси якоря.
    bones[0] = Mat4::from_rotation_translation(Quat::from_rotation_z(std::f32::consts::FRAC_PI_2), Vec3::new(0.0, 10.0, 0.0));
    run(&mut world, &bones, 4.0);
    let arm = place(&world, 1) - Vec3::new(0.0, 10.0, 0.0);
    let from_axis = arm.normalize().dot(Vec3::X).clamp(-1.0, 1.0).acos();
    assert!((arm.length() - 3.0).abs() < 0.3, "длина привязи: {arm:?}");
    assert!(from_axis < 0.45, "груз отклонился на {from_axis} рад при пределе 0,3");
    assert!(arm.y < -0.3, "в пределах дозволенного груз всё же провис: {arm:?}");

    // Свободное по вертикали соединение с пружиной: груз повисает там, где пружина уравновешивает вес.
    let mut pmx = pendulum(([0.0, 1.0, 0.0], [0.0, -1.0, 0.0]), LOCKED);
    pmx.joints[0].linear_spring = [0.0, 49.0, 0.0];
    pmx.rigid_bodies[1].linear_damping = 0.9;
    let bones = rest(&pmx);
    let mut world = World::new(&pmx, &bones);
    run(&mut world, &bones, 6.0);
    // Вес 98 при жёсткости 49 растягивает пружину на две единицы.
    let sag = 7.0 - place(&world, 1).y;
    assert!((sag - 2.0).abs() < 0.3, "пружина растянулась на {sag}");
}

#[test]
fn bodies_put_their_bones_where_they_are() {
    let mut pmx = pendulum(LOCKED, FREE);
    pmx.bones.push(bone("кончик", 1, [0.0, 6.0, 0.0]));
    let rig = Rig::new(&pmx);
    let mut bones = rest(&pmx);
    let mut world = World::new(&pmx, &bones);
    bones[0] = Mat4::from_translation(Vec3::new(4.0, 10.0, 0.0));
    run(&mut world, &bones, 6.0);

    let mut staged = rig.begin(&pmx, None, 0.0, &[]);
    world.drive(&mut staged);
    let pose = staged.finish();
    // Кость груза стоит там же, где тело, а её потомок — на своём месте под ней.
    assert!((pose.bone_position(1) - place(&world, 1)).length() < 1e-4);
    assert!((pose.bone_position(2) - pose.bone_position(1)).length() - 1.0 < 1e-3);
    assert!(pose.bone_position(1).x > 3.0, "{:?}", pose.bone_position(1));

    // «Физика с выравниванием»: кость остаётся на месте, заданном позой, и берёт у тела только поворот.
    pmx.rigid_bodies[1].mode = BodyMode::DynamicWithBone;
    let mut world = World::new(&pmx, &rest(&pmx));
    run(&mut world, &bones, 1.0);
    let mut staged = rig.begin(&pmx, None, 0.0, &[]);
    world.drive(&mut staged);
    assert_eq!(staged.finish().bone_position(1), Vec3::new(0.0, 7.0, 0.0));
}

#[test]
fn broken_bodies_and_joints_are_left_out() {
    let mut pmx = Pmx::default();
    pmx.rigid_bodies.push(ball([0.0, 5.0, 0.0], BodyMode::Dynamic, 99));
    pmx.rigid_bodies.push(ball([f32::NAN, 0.0, 0.0], BodyMode::Dynamic, -1));
    pmx.rigid_bodies.push(RigidBody { size: [0.0; 3], mass: 0.0, ..ball([3.0, 5.0, 0.0], BodyMode::Dynamic, -1) });
    pmx.joints.push(joint(0, 1, [0.0; 3]));
    pmx.joints.push(joint(0, 0, [0.0; 3]));
    pmx.joints.push(joint(0, 42, [0.0; 3]));
    let mut world = World::new(&pmx, &[]);
    assert_eq!(world.counts(), (2, 0), "тело с нечисловым положением и соединения с ним в расчёт не идут");
    run(&mut world, &[], 0.5);
    assert!(world.body(0).is_some() && world.body(1).is_none() && world.body(2).is_some());
    // Бессмысленное время ничего не ломает.
    assert_eq!(world.advance(&[], f32::NAN), 0);
    assert_eq!(world.advance(&[], -1.0), 0);
    assert!(world.advance(&[], 100.0) <= 8, "после долгой паузы физика не пытается наверстать всё разом");
}

fn real_models() -> Vec<(PathBuf, Pmx)> {
    fn collect(dir: &Path, out: &mut Vec<PathBuf>) {
        let Ok(entries) = fs::read_dir(dir) else { return };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                let name = entry.file_name();
                if name != "target" && name != ".git" && name != "_re" && name != "scratchpad" {
                    collect(&path, out);
                }
            } else if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("pmx")) {
                out.push(path);
            }
        }
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let mut paths = Vec::new();
    collect(&root.join("моделька"), &mut paths);
    paths.sort();
    paths.into_iter().filter_map(|path| Pmx::load(&path).ok().map(|pmx| (path, pmx))).collect()
}

#[test]
fn real_models_settle_instead_of_exploding() {
    for (path, pmx) in real_models() {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let rig = Rig::new(&pmx);
        let bones = rig.pose(&pmx, None, 0.0).global;
        let mut world = World::new(&pmx, &bones);
        let (bodies, joints) = world.counts();
        let start: Vec<Option<Vec3>> = (0..pmx.rigid_bodies.len()).map(|i| world.body(i).map(|m| m.w_axis.truncate())).collect();

        let clock = Instant::now();
        let mut steps = 0;
        for _ in 0..180 {
            steps += world.advance(&bones, 1.0 / 60.0);
        }
        let per_step = clock.elapsed().as_secs_f64() * 1000.0 / steps.max(1) as f64;

        // Тела, которые через соединения держатся за ведомое костью тело. Остальным положено падать:
        // тело без кости и без привязи в MMD тоже улетает вниз.
        let mut held: Vec<bool> = pmx.rigid_bodies.iter().map(|b| b.mode == BodyMode::Static).collect();
        loop {
            let before = held.iter().filter(|h| **h).count();
            for joint in &pmx.joints {
                let (Ok(a), Ok(b)) = (usize::try_from(joint.body_a), usize::try_from(joint.body_b)) else { continue };
                if a < held.len() && b < held.len() && (held[a] || held[b]) {
                    (held[a], held[b]) = (true, true);
                }
            }
            if held.iter().filter(|h| **h).count() == before {
                break;
            }
        }
        let adrift = held.iter().filter(|h| !**h).count();

        // За три секунды в исходной позе тела оседают, но никуда не улетают.
        let mut farthest = 0.0f32;
        let mut culprit = String::new();
        let mut lost = 0;
        for (index, from) in start.iter().enumerate() {
            let Some(from) = from else { continue };
            if !held[index] {
                assert!(world.body(index).is_some(), "{name}: положение падающего тела стало нечисловым");
                continue;
            }
            match world.body(index) {
                Some(now) => {
                    let moved = now.w_axis.truncate().distance(*from);
                    if moved > farthest {
                        farthest = moved;
                        let body = &pmx.rigid_bodies[index];
                        let jointed = pmx.joints.iter().filter(|j| j.body_a == index as i32 || j.body_b == index as i32).count();
                        culprit = format!("№{index} «{}» режим {:?} кость {} соединений {jointed}", body.name, body.mode, body.bone);
                    }
                }
                None => lost += 1,
            }
        }
        // И после того, как тела поставили кости, поза остаётся числовой.
        let mut staged = rig.begin(&pmx, None, 0.0, &[]);
        world.drive(&mut staged);
        let pose = staged.finish();
        let sound = pose.global.iter().all(|m| m.is_finite());
        eprintln!(
            "{name}: тел {bodies}, соединений {joints}, шагов {steps} по {per_step:.2} мс, дальше всех ушло тело {culprit} на {farthest:.2}, потеряно {lost}, без привязи {adrift}"
        );
        assert!(sound, "{name}: поза после физики содержит нечисловые значения");
        assert_eq!(lost, 0, "{name}: положение тела стало нечисловым");
        assert!(farthest < 12.0, "{name}: тело улетело на {farthest} единиц — физика разлетелась");
    }
}

#[test]
fn a_chain_built_from_bones_hangs_from_its_root() {
    use pmx_doc::build::{self, BodyOptions};
    // Прядь из четырёх костей торчит вбок: под физикой она должна повиснуть, не оторвавшись.
    let mut pmx = Pmx::default();
    pmx.bones.push(Bone { name: "голова".into(), parent: -1, position: [0.0, 10.0, 0.0], ..Bone::default() });
    for n in 0..4 {
        pmx.bones.push(Bone {
            name: format!("прядь{n}"),
            parent: n,
            position: [2.0 * n as f32, 10.0, 0.0],
            tail_offset: [2.0, 0.0, 0.0],
            ..Bone::default()
        });
    }
    let built = build::bodies_for_bones(&mut pmx, &[1, 2, 3, 4], &BodyOptions { swing: 60.0, ..BodyOptions::default() });
    assert_eq!((built.bodies.len(), built.joints.len()), (4, 3));

    let bones = rest(&pmx);
    let mut world = World::new(&pmx, &bones);
    let place = |world: &World, body: usize| world.body(body).unwrap().w_axis.truncate();
    let (root, tip) = (place(&world, 0), place(&world, 3));
    for _ in 0..180 {
        world.advance(&bones, 1.0 / 60.0);
    }
    let hung = place(&world, 3);
    assert!(hung.is_finite(), "{hung:?}");
    assert!((place(&world, 0) - root).length() < 1e-4, "верхнее тело следует за костью и стоит");
    assert!(hung.y < tip.y - 0.5, "конец пряди провис: {hung:?}");
    // Соединения держат: конец не дальше от корня, чем был, с запасом на растяжение.
    assert!((hung - root).length() < (tip - root).length() + 1.0, "{hung:?}");
}

#[test]
fn bodies_come_to_rest_on_the_floor_when_there_is_one() {
    let mut pmx = Pmx::default();
    pmx.rigid_bodies.push(RigidBody { size: [0.5, 0.0, 0.0], ..ball([0.0, 5.0, 0.0], BodyMode::Dynamic, -1) });
    // Тело, ведомое костью, пол не замечает, даже стоя ниже него.
    pmx.bones.push(Bone { name: "кость".into(), position: [3.0, -2.0, 0.0], ..Bone::default() });
    pmx.rigid_bodies.push(ball([3.0, -2.0, 0.0], BodyMode::Static, 0));
    let bones = rest(&pmx);
    let height = |world: &World, body: usize| world.body(body).unwrap().w_axis.y;

    let mut world = World::with_floor(&pmx, &bones, true);
    for _ in 0..180 {
        world.advance(&bones, 1.0 / 60.0);
    }
    assert!((height(&world, 0) - 0.5).abs() < 0.05, "шар лежит на полу: {}", height(&world, 0));
    assert!((height(&world, 1) + 2.0).abs() < 1e-4, "ведомое тело осталось на своей кости");

    let mut bottomless = World::new(&pmx, &bones);
    for _ in 0..180 {
        bottomless.advance(&bones, 1.0 / 60.0);
    }
    assert!(height(&bottomless, 0) < -50.0, "без пола шар падает дальше: {}", height(&bottomless, 0));
}

#[test]
fn real_models_stay_put_with_the_floor_on() {
    for (path, pmx) in real_models() {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let bones = Rig::new(&pmx).pose(&pmx, None, 0.0).global;
        let place = |world: &World, body: usize| world.body(body).map(|m| m.w_axis.truncate());
        // Что пол меняет: тела, отданные физике, не должны от него разлетаться.
        let (mut floored, mut bare) = (World::with_floor(&pmx, &bones, true), World::new(&pmx, &bones));
        for _ in 0..180 {
            floored.advance(&bones, 1.0 / 60.0);
            bare.advance(&bones, 1.0 / 60.0);
        }
        let (mut farthest, mut below) = (0.0f32, 0);
        for body in 0..pmx.rigid_bodies.len() {
            let (Some(with), Some(without)) = (place(&floored, body), place(&bare, body)) else { continue };
            assert!(with.is_finite(), "{name}: тело {body}");
            farthest = farthest.max((with - without).length());
            below += usize::from(Vec3::from(pmx.rigid_bodies[body].position).y < 0.0 && pmx.rigid_bodies[body].mode != BodyMode::Static);
        }
        println!("{name}: с полом тела стоят не дальше {farthest:.2} от мест без пола; тел физики ниже пола изначально: {below}");
        assert!(farthest < 30.0, "{name}: пол раскидал тела на {farthest}");
    }
}

/// Две модели в одном мире: шар одной лежит на ящике другой.
#[test]
fn bodies_of_two_models_collide() {
    let one = |body: RigidBody| Pmx { rigid_bodies: vec![body], ..Default::default() };
    let shelf = one(RigidBody {
        size: [5.0, 1.0, 5.0],
        shape: BodyShape::Box,
        mode: BodyMode::Static,
        bone: -1,
        mass: 1.0,
        collision_mask: 0xFFFF,
        ..Default::default()
    });
    let ball = one(RigidBody {
        position: [0.0, 6.0, 0.0],
        size: [1.0; 3],
        shape: BodyShape::Sphere,
        mode: BodyMode::Dynamic,
        bone: -1,
        mass: 1.0,
        friction: 0.5,
        collision_mask: 0xFFFF,
        ..Default::default()
    });
    let mut world = World::empty(false);
    assert_eq!((world.add(&shelf, &[]), world.add(&ball, &[])), (0, 1));
    for _ in 0..240 {
        world.advance_all(&[&[], &[]], 1.0 / 60.0);
    }
    let height = world.body_of(1, 0).unwrap().w_axis.y;
    assert!((1.7..2.3).contains(&height), "шар должен лежать на ящике, а он на высоте {height}");
}

/// Физика кости выключена ключом: её тело стоит, где кость.
#[test]
fn a_held_bone_does_not_fall() {
    let pmx = Pmx {
        bones: vec![Bone { position: [0.0, 10.0, 0.0], parent: -1, ..Default::default() }],
        rigid_bodies: vec![RigidBody {
            position: [0.0, 10.0, 0.0],
            size: [1.0; 3],
            mode: BodyMode::Dynamic,
            bone: 0,
            mass: 1.0,
            ..Default::default()
        }],
        ..Default::default()
    };
    let bones = [Mat4::from_translation(Vec3::new(0.0, 10.0, 0.0))];
    let mut world = World::empty(false);
    world.add_held(&pmx, &bones, &[true]);
    for _ in 0..30 {
        world.advance(&bones, 1.0 / 60.0);
    }
    assert!((world.body(0).unwrap().w_axis.y - 10.0).abs() < 0.01);
    let mut free = World::new(&pmx, &bones);
    free.carry(&world);
    let mut world = free;
    for _ in 0..30 {
        world.advance(&bones, 1.0 / 60.0);
    }
    assert!(world.body(0).unwrap().w_axis.y < 5.0, "после включения тело падает");
}

/// Импульсный морф добавляет телу скорость каждую шестидесятую секунды, а пустая его строка останавливает тело.
#[test]
fn impulse_morphs_push_and_stop_bodies() {
    let mut turned = ball([0.0, 10.0, 0.0], BodyMode::Dynamic, 0);
    // Ось X самого тела смотрит вдоль минус Z мира.
    turned.rotation = [0.0, std::f32::consts::FRAC_PI_2, 0.0];
    let still = |x: f32| RigidBody { linear_damping: 0.0, position: [x, 10.0, 0.0], ..ball([0.0; 3], BodyMode::Dynamic, 0) };
    let row = |rigid_body, local, velocity| ImpulseOffset { rigid_body, local, velocity, torque: [0.0; 3] };
    let morph =
        |rows| Morph { name: String::new(), name_en: String::new(), panel: MorphPanel::Other, offsets: MorphOffsets::Impulse(rows) };
    let pmx = Pmx {
        bones: vec![bone("корень", -1, [0.0; 3])],
        rigid_bodies: vec![still(-20.0), RigidBody { linear_damping: 0.0, ..turned }, still(20.0), still(40.0)],
        morphs: vec![
            morph(vec![row(0, false, [2.0, 0.0, 0.0]), row(1, true, [2.0, 0.0, 0.0]), row(3, false, [0.0; 3]), row(9, false, [1.0; 3])]),
            morph(vec![row(2, false, [0.0, 0.0, 4.0])]),
        ],
        ..Pmx::default()
    };
    let mass = pmx.rigid_bodies[0].mass;
    let bones = rest(&pmx);
    let mut world = World::new(&pmx, &bones);
    world.set_gravity([0.0, -10.0, 0.0]);
    world.pushes = pushes(&pmx, &[0.5, 0.0]);
    assert_eq!(world.pushes.len(), 4);
    let ticks = 30;
    run(&mut world, &bones, ticks as f32 / 60.0);
    // Толчок в половину веса; за n-й отрезок тело проходит путь со скоростью n толчков.
    let far = 1.0 / mass * (ticks * (ticks + 1) / 2) as f32 / 60.0;
    let gone = |body: usize| place(&world, body) - Vec3::from(pmx.rigid_bodies[body].position);
    assert!((gone(0).x - far).abs() < far * 0.02, "{} вместо {far}", gone(0).x);
    assert!((gone(1).z + far).abs() < far * 0.02 && gone(1).x.abs() < 0.01, "{}", gone(1));
    assert!(gone(2).z == 0.0 && gone(2).y < -1.0, "морф с нулевым весом не толкает: {}", gone(2));
    assert!(gone(3).y > -0.2, "останавливаемое тело почти не падает: {}", gone(3));
    assert!(pushes(&pmx, &[0.0, 0.0]).is_empty());

    // Момент раскручивает тело, а место его не трогает.
    let mut spun = pmx.clone();
    spun.morphs[1].offsets = MorphOffsets::Impulse(vec![ImpulseOffset { torque: [0.0, 0.05, 0.0], ..row(2, true, [0.0; 3]) }]);
    world.reset(&bones);
    world.set_gravity([0.0; 3]);
    world.pushes = pushes(&spun, &[0.0, 1.0]);
    run(&mut world, &bones, 0.25);
    let turned = world.body(2).unwrap().transform_vector3(Vec3::X);
    assert!(turned.z < -0.01 && turned.y.abs() < 1e-3, "{turned}");
    assert!((place(&world, 2) - Vec3::from(pmx.rigid_bodies[2].position)).length() < 1e-3);
}

/// Мир, который считает соединения и тела без костей, как PMX Editor.
fn editor_world(pmx: &Pmx, bones: &[Mat4]) -> World {
    let mut world = World::empty(false);
    world.editor = true;
    world.add(pmx, bones);
    world
}

/// У каждого вида соединений PMX 2.1 поля значат своё, и тела оно держит по-своему.
#[test]
fn joints_of_every_kind_work_as_in_pmx_editor() {
    let anchor = Vec3::new(0.0, 10.0, 0.0);
    let hung = |kind, change: &dyn Fn(&mut Joint)| {
        let mut pmx = pendulum(FREE, FREE);
        pmx.joints[0].kind = kind;
        change(&mut pmx.joints[0]);
        let bones = rest(&pmx);
        let mut world = editor_world(&pmx, &bones);
        assert_eq!(world.counts(), (2, 1), "{kind:?}");
        run(&mut world, &bones, 2.0);
        world
    };
    let arm = |world: &World| place(world, 1) - anchor;
    let none = |_: &mut Joint| {};

    // Свободные пределы держат только те виды, у которых сдвига нет вовсе.
    for kind in [JointKind::PointToPoint, JointKind::ConeTwist, JointKind::Hinge] {
        let arm = arm(&hung(kind, &none));
        assert!((arm.length() - 3.0).abs() < 0.2, "{kind:?}: {arm}");
    }
    for kind in [JointKind::Spring6Dof, JointKind::SixDof] {
        assert!(arm(&hung(kind, &none)).length() > 10.0, "{kind:?} без пределов не держит");
    }

    // Пружины есть только у первого вида, и у каждой оси своя жёсткость.
    let sprung = |joint: &mut Joint| {
        (joint.linear_lower, joint.linear_upper) = ([0.0, 1.0, 0.0], [0.0, -1.0, 0.0]);
        (joint.angular_lower, joint.angular_upper) = LOCKED;
        joint.linear_spring = [0.0, 49.0, 500.0];
    };
    let sag = -3.0 - arm(&hung(JointKind::Spring6Dof, &sprung)).y;
    assert!((sag - 2.0).abs() < 0.3, "пружина Y растянулась на {sag}");
    // Соединение повёрнуто: вниз смотрит его ось Z.
    let along_z = |joint: &mut Joint| {
        joint.rotation = [std::f32::consts::FRAC_PI_2, 0.0, 0.0];
        (joint.linear_lower, joint.linear_upper) = ([0.0, 0.0, 1.0], [0.0, 0.0, -1.0]);
        (joint.angular_lower, joint.angular_upper) = LOCKED;
        joint.linear_spring = [0.0, 500.0, 49.0];
    };
    let sag = -3.0 - arm(&hung(JointKind::Spring6Dof, &along_z)).y;
    assert!((sag - 2.0).abs() < 0.3, "пружина Z растянулась на {sag}");
    assert!(arm(&hung(JointKind::SixDof, &sprung)).y < -10.0);

    // Ползун ездит только вдоль своей оси X, здесь она смотрит вниз.
    let slide = |joint: &mut Joint| {
        joint.rotation = [0.0, 0.0, -std::f32::consts::FRAC_PI_2];
        (joint.linear_lower[0], joint.linear_upper[0]) = (-1.0, 2.0);
    };
    let down = arm(&hung(JointKind::Slider, &slide));
    assert!((down - Vec3::new(0.0, -5.0, 0.0)).length() < 0.2, "{down}");

    // Мотор петли крутит груз вокруг оси Z, но только когда включён единицей.
    let motor = |on: f32| move |joint: &mut Joint| joint.angular_spring = [on, 8.0, 1000.0];
    let still = arm(&hung(JointKind::Hinge, &motor(0.5)));
    assert!((still - Vec3::new(0.0, -3.0, 0.0)).length() < 0.1, "{still}");
    let mut world = hung(JointKind::Hinge, &motor(1.0));
    let bones = [Mat4::from_translation(anchor), Mat4::from_translation(Vec3::new(0.0, 7.0, 0.0))];
    let top = (0..120).map(|_| (run(&mut world, &bones, 1.0 / 60.0), arm(&world).y).1).fold(f32::MIN, f32::max);
    assert!(top > 2.0, "мотор переносит груз через верх: {top}");

    // Мотор конуса поворачивает груз к заданному углу.
    let twist = |joint: &mut Joint| {
        (joint.angular_lower, joint.linear_lower[0]) = ([3.0; 3], 0.01);
        (joint.linear_lower[2], joint.linear_upper[2]) = (1.0, 1000.0);
        (joint.linear_spring, joint.angular_spring) = ([1.0, 0.3, 1.0], [0.0, 0.0, 1.0]);
    };
    let turned = arm(&hung(JointKind::ConeTwist, &twist));
    // Такой сильный мотор при шаге PMX Editor немного оттягивает груз от точки соединения.
    assert!(turned.x.abs() > 1.0 && (turned.length() - 3.0).abs() < 0.6, "{turned}");

    // Обычный мир знает один вид соединений.
    let mut pmx = pendulum(FREE, FREE);
    pmx.joints[0].kind = JointKind::PointToPoint;
    let bones = rest(&pmx);
    let mut world = World::new(&pmx, &bones);
    run(&mut world, &bones, 2.0);
    assert!(arm(&world).y < -10.0);
}

/// Тело без кости у PMX Editor ходит за первой костью, но само её не ведёт.
#[test]
fn a_body_without_a_bone_follows_the_first_one_in_pmx_editor() {
    let mut pmx = Pmx::default();
    pmx.bones.push(bone("корень", -1, [0.0, 10.0, 0.0]));
    pmx.rigid_bodies.push(ball([1.0, 12.0, 0.0], BodyMode::Static, -1));
    pmx.rigid_bodies.push(ball([5.0, 12.0, 0.0], BodyMode::Dynamic, 99));
    let moved = [Mat4::from_translation(Vec3::new(3.0, 10.0, 0.0))];
    let mut world = editor_world(&pmx, &rest(&pmx));
    run(&mut world, &moved, 0.1);
    assert!((place(&world, 0) - Vec3::new(4.0, 12.0, 0.0)).length() < 1e-3, "{}", place(&world, 0));
    world.reset(&moved);
    assert!((place(&world, 1) - Vec3::new(8.0, 12.0, 0.0)).length() < 1e-3, "{}", place(&world, 1));

    run(&mut world, &moved, 0.5);
    let rig = Rig::new(&pmx);
    let mut staged = rig.begin_with(&pmx, &Inputs { editor: true, ..Inputs::default() });
    world.drive(&mut staged);
    assert_eq!(staged.finish().bone_position(0), Vec3::new(0.0, 10.0, 0.0));

    // В обычном мире такое тело стоит на месте.
    let mut world = World::new(&pmx, &rest(&pmx));
    run(&mut world, &moved, 0.1);
    assert_eq!(place(&world, 0), Vec3::new(1.0, 12.0, 0.0));
}

/// Пол кладут и убирают на ходу: тело не возвращается на место и не теряет скорости.
#[test]
fn the_floor_comes_and_goes_under_moving_bodies() {
    let mut pmx = Pmx::default();
    pmx.rigid_bodies.push(RigidBody { size: [0.5, 0.0, 0.0], ..ball([0.0, 20.0, 0.0], BodyMode::Dynamic, -1) });
    let bones = rest(&pmx);
    let height = |world: &World| world.body(0).unwrap().w_axis.y;
    let run = |world: &mut World, frames: usize| {
        for _ in 0..frames {
            world.advance(&bones, 1.0 / 60.0);
        }
    };

    let (mut switched, mut still) = (World::new(&pmx, &bones), World::new(&pmx, &bones));
    [&mut switched, &mut still].into_iter().for_each(|w| run(w, 15));
    switched.set_floor(true);
    assert_eq!(height(&switched), height(&still));
    [&mut switched, &mut still].into_iter().for_each(|w| run(w, 5));
    assert!((height(&switched) - height(&still)).abs() < 1e-3, "падает так же быстро");
    run(&mut switched, 120);
    assert!((height(&switched) - 0.5).abs() < 0.05, "лёг на пол: {}", height(&switched));
    switched.set_floor(false);
    run(&mut switched, 60);
    assert!(height(&switched) < -20.0, "пола больше нет: {}", height(&switched));

    let mut laid = World::with_floor(&pmx, &bones, true);
    laid.set_floor(false);
    laid.set_floor(true);
    run(&mut laid, 180);
    assert!((height(&laid) - 0.5).abs() < 0.05, "пол вернулся на место: {}", height(&laid));
}

/// Кость без своего тела у MMD едет за родителем, которого ведёт физика, а у PMX Editor стоит на месте.
#[test]
fn bones_without_bodies_do_not_follow_the_physics_in_pmx_editor() {
    let pmx = Pmx {
        bones: vec![bone("волос", -1, [0.0, 10.0, 0.0]), bone("кончик", 0, [0.0, 8.0, 0.0])],
        rigid_bodies: vec![ball([0.0, 10.0, 0.0], BodyMode::Dynamic, 0)],
        ..Pmx::default()
    };
    let (rig, bones) = (Rig::new(&pmx), rest(&pmx));
    let tip = |mut world: World, editor| {
        run(&mut world, &bones, 0.5);
        let mut staged = rig.begin_with(&pmx, &Inputs { editor, ..Inputs::default() });
        world.drive(&mut staged);
        let pose = staged.finish();
        assert!(pose.bone_position(0).y < 5.0);
        pose.bone_position(1).y
    };
    assert!(tip(World::new(&pmx, &bones), false) < 3.0);
    assert_eq!(tip(editor_world(&pmx, &bones), true), 8.0);
}

/// Шаг PMX Editor — одна шестидесятая секунды, а ведомое тело он ставит на место сразу, перед первым шагом.
#[test]
fn pmx_editor_makes_whole_steps_and_puts_led_bodies_at_once() {
    let pmx = pendulum(LOCKED, FREE);
    let bones = rest(&pmx);
    let moved: Vec<Mat4> = bones.iter().map(|b| Mat4::from_translation(Vec3::X) * *b).collect();
    let (mut whole, mut halves) = (editor_world(&pmx, &bones), editor_world(&pmx, &bones));
    assert_eq!(whole.advance(&moved, 1.0 / 30.0), 2);
    halves.advance(&moved, 1.0 / 60.0);
    halves.advance(&moved, 1.0 / 60.0);
    assert!((place(&whole, 1) - place(&halves, 1)).length() < 1e-5, "{} {}", place(&whole, 1), place(&halves, 1));
    assert!(place(&whole, 1).x > 1e-3, "груз поехал за якорем: {}", place(&whole, 1));
}
