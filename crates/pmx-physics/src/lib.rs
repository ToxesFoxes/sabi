//! Физика модели: твёрдые тела и соединения PMX, посчитанные движком rapier.
//!
//! Устроено как в MMD. Тело «следует за костью» ставится туда, куда его ведёт
//! кость, и толкает остальные. Тело «физика» движется само, и его кость идёт
//! за ним. Тело «физика с выравниванием» отдаёт кости только свой поворот.
//! Соединение держит два тела друг относительно друга в заданных пределах и
//! может тянуть их пружиной к исходному положению.

use glam::{EulerRot, Mat3, Mat4, Quat, Vec3};
use mmd_format::pmx::{BodyMode, BodyShape, Pmx};
use pmx_anim::Staged;
use rapier3d::math as rm;
use rapier3d::prelude::{
    CoefficientCombineRule, ColliderBuilder, GenericJointBuilder, Group, InteractionGroups, InteractionTestMode, JointAxesMask, JointAxis,
    MotorModel, PhysicsWorld, RigidBodyBuilder, RigidBodyHandle,
};

/// Шаг расчёта, секунды. Мельче кадра: цепочки лёгких тел на тугих соединениях
/// при крупном шаге разбалтываются.
pub const STEP: f32 = 1.0 / 120.0;
/// Больше стольких шагов за один вызов не делается: если кадр рисовался долго,
/// физика отстаёт, а не подвешивает программу.
const MAX_STEPS: usize = 8;
/// Ускорение свободного падения в единицах MMD (одна единица — около 8 см).
const GRAVITY: f32 = 9.8 * 10.0;

/// Как тело связано с костью.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// Тело ведёт кость.
    Follow,
    /// Кость ведёт тело целиком.
    Free,
    /// Кость берёт у тела только поворот.
    FreeKeepPosition,
}

struct Body {
    handle: RigidBodyHandle,
    bone: Option<usize>,
    kind: Kind,
    /// Тело относительно своей кости: положение тела = положение кости × `offset`.
    offset: Mat4,
    inverse_offset: Mat4,
    /// Куда тело, ведомое костью, было поставлено на прошлом шаге.
    last_target: Mat4,
}

/// Мир физики одной модели.
pub struct World {
    physics: PhysicsWorld,
    /// По номерам тел модели; `None` — тело с негодными числами в расчёт не взято.
    bodies: Vec<Option<Body>>,
    /// Тела, ведущие кости, в порядке номеров костей: родитель ставится раньше потомка.
    drivers: Vec<usize>,
    /// Время, ещё не превращённое в шаги.
    pending: f32,
    joints: usize,
}

fn rotation(euler: [f32; 3]) -> Quat {
    Quat::from_mat3(&Mat3::from_euler(EulerRot::YXZ, euler[1], euler[0], euler[2]))
}

fn to_pose(m: Mat4) -> rm::Pose {
    let (_, turn, place) = m.to_scale_rotation_translation();
    rm::Pose::from_parts(rm::Vector::from_array(place.to_array()), rm::Rotation::from_array(turn.normalize().to_array()))
}

fn from_pose(pose: &rm::Pose) -> Mat4 {
    Mat4::from_rotation_translation(Quat::from_array(pose.rotation.to_array()), Vec3::from_array(pose.translation.to_array()))
}

/// Затухание MMD (доля скорости, теряемая за секунду) в затухание rapier.
fn damping(lost_per_second: f32) -> f32 {
    if !lost_per_second.is_finite() {
        return 0.0;
    }
    -(1.0 - lost_per_second.clamp(0.0, 0.9999)).ln()
}

fn finite(values: &[f32]) -> bool {
    values.iter().all(|v| v.is_finite())
}

fn bone_global(bones: &[Mat4], bone: Option<usize>) -> Mat4 {
    bone.and_then(|b| bones.get(b)).copied().unwrap_or(Mat4::IDENTITY)
}

impl World {
    /// Построить мир по телам и соединениям модели. `bones` — текущие
    /// положения костей: тела сразу встают туда, где им место в этой позе.
    pub fn new(pmx: &Pmx, bones: &[Mat4]) -> Self {
        let mut physics = PhysicsWorld::new();
        physics.gravity = rm::Vector::new(0.0, -GRAVITY, 0.0);
        physics.integration_parameters.dt = STEP;
        physics.integration_parameters.num_solver_iterations = 8;

        let mut rests: Vec<Option<Mat4>> = Vec::with_capacity(pmx.rigid_bodies.len());
        let mut bodies: Vec<Option<Body>> = Vec::with_capacity(pmx.rigid_bodies.len());
        for body in &pmx.rigid_bodies {
            if !finite(&body.position) || !finite(&body.rotation) || !finite(&body.size) || !body.mass.is_finite() {
                rests.push(None);
                bodies.push(None);
                continue;
            }
            let rest = Mat4::from_rotation_translation(rotation(body.rotation), body.position.into());
            let bone = usize::try_from(body.bone).ok().filter(|b| *b < pmx.bones.len());
            // В исходной позе кость стоит без поворота в своей точке.
            let bind = bone.map_or(Mat4::IDENTITY, |b| Mat4::from_translation(pmx.bones[b].position.into()));
            let offset = bind.inverse() * rest;
            let start = bone_global(bones, bone) * offset;
            let kind = match body.mode {
                BodyMode::Static | BodyMode::Unknown(_) => Kind::Follow,
                BodyMode::Dynamic => Kind::Free,
                BodyMode::DynamicWithBone => Kind::FreeKeepPosition,
            };
            let builder = match kind {
                Kind::Follow => RigidBodyBuilder::kinematic_position_based(),
                Kind::Free | Kind::FreeKeepPosition => RigidBodyBuilder::dynamic()
                    .linear_damping(damping(body.linear_damping))
                    .angular_damping(damping(body.angular_damping))
                    .can_sleep(false),
            };
            let handle = physics.insert_body(builder.pose(to_pose(start)));

            let size = Vec3::from(body.size).abs().max(Vec3::splat(1e-3));
            let shape = match body.shape {
                BodyShape::Box => ColliderBuilder::cuboid(size.x, size.y, size.z),
                BodyShape::Capsule => ColliderBuilder::capsule_y(size.y * 0.5, size.x),
                BodyShape::Sphere | BodyShape::Unknown(_) => ColliderBuilder::ball(size.x),
            };
            // Группа тела и группы, с которыми оно сталкивается: двое сталкиваются,
            // только если каждый допускает группу другого.
            let groups = InteractionGroups::new(
                Group::from_bits_truncate(1u32 << (body.group & 15)),
                Group::from_bits_truncate(u32::from(body.collision_mask)),
                InteractionTestMode::And,
            );
            let collider = shape
                .mass(body.mass.max(1e-4))
                .friction(if body.friction.is_finite() { body.friction.max(0.0) } else { 0.5 })
                .restitution(if body.restitution.is_finite() { body.restitution.clamp(0.0, 1.0) } else { 0.0 })
                // Как в Bullet, на котором работает MMD: трение и упругость пары — произведение.
                .friction_combine_rule(CoefficientCombineRule::Multiply)
                .restitution_combine_rule(CoefficientCombineRule::Multiply)
                .collision_groups(groups);
            physics.insert_collider(collider, Some(handle));

            rests.push(Some(rest));
            bodies.push(Some(Body { handle, bone, kind, offset, inverse_offset: offset.inverse(), last_target: start }));
        }

        let mut joints = 0;
        for joint in &pmx.joints {
            let pick = |index: i32| usize::try_from(index).ok().filter(|i| *i < bodies.len());
            let (Some(a), Some(b)) = (pick(joint.body_a), pick(joint.body_b)) else { continue };
            let (Some(body_a), Some(body_b), Some(rest_a), Some(rest_b)) = (&bodies[a], &bodies[b], rests[a], rests[b]) else { continue };
            if a == b || !finite(&joint.position) || !finite(&joint.rotation) {
                continue;
            }
            // Система координат соединения, записанная относительно каждого из тел в исходной позе.
            let frame = Mat4::from_rotation_translation(rotation(joint.rotation), joint.position.into());
            let axes = [
                (JointAxis::LinX, joint.linear_lower[0], joint.linear_upper[0], joint.linear_spring[0]),
                (JointAxis::LinY, joint.linear_lower[1], joint.linear_upper[1], joint.linear_spring[1]),
                (JointAxis::LinZ, joint.linear_lower[2], joint.linear_upper[2], joint.linear_spring[2]),
                (JointAxis::AngX, joint.angular_lower[0], joint.angular_upper[0], joint.angular_spring[0]),
                (JointAxis::AngY, joint.angular_lower[1], joint.angular_upper[1], joint.angular_spring[1]),
                (JointAxis::AngZ, joint.angular_lower[2], joint.angular_upper[2], joint.angular_spring[2]),
            ];
            // Ось с нулевыми пределами заперта наглухо: так движок держит её жёстко,
            // а не как очень узкий коридор, который под нагрузкой проседает.
            let shut = |low: f32, high: f32| low.abs() < 1e-6 && high.abs() < 1e-6;
            let locked = axes
                .iter()
                .filter(|(_, low, high, _)| shut(*low, *high))
                .fold(JointAxesMask::empty(), |mask, (axis, ..)| mask | JointAxesMask::from(*axis));
            let mut builder = GenericJointBuilder::new(locked)
                .local_frame1(to_pose(rest_a.inverse() * frame))
                .local_frame2(to_pose(rest_b.inverse() * frame));
            for (axis, low, high, spring) in axes {
                if shut(low, high) {
                    continue;
                }
                // Нижний предел выше верхнего означает «ось свободна».
                if low.is_finite() && high.is_finite() && low <= high {
                    builder = builder.limits(axis, [low, high]);
                }
                // Пружина тянет к исходному положению с силой, пропорциональной отклонению.
                if spring.is_finite() && spring != 0.0 {
                    builder = builder.motor_model(axis, MotorModel::ForceBased).motor_position(axis, 0.0, spring.abs(), 0.0);
                }
            }
            physics.insert_impulse_joint(body_a.handle, body_b.handle, builder.build());
            joints += 1;
        }

        let mut drivers: Vec<usize> =
            (0..bodies.len()).filter(|&i| bodies[i].as_ref().is_some_and(|b| b.kind != Kind::Follow && b.bone.is_some())).collect();
        drivers.sort_by_key(|&i| bodies[i].as_ref().and_then(|b| b.bone));
        Self { physics, bodies, drivers, pending: 0.0, joints }
    }

    /// Сколько тел и соединений вошло в расчёт.
    pub fn counts(&self) -> (usize, usize) {
        (self.bodies.iter().flatten().count(), self.joints)
    }

    /// Вернуть все тела на места, заданные костями, и остановить их. Нужно
    /// после скачка по времени: иначе тела рванулись бы к новой позе через всю сцену.
    pub fn reset(&mut self, bones: &[Mat4]) {
        for body in self.bodies.iter_mut().flatten() {
            let place = bone_global(bones, body.bone) * body.offset;
            body.last_target = place;
            if let Some(rigid) = self.physics.bodies.get_mut(body.handle) {
                rigid.set_position(to_pose(place), true);
                rigid.set_linvel(rm::Vector::ZERO, true);
                rigid.set_angvel(rm::Vector::ZERO, true);
            }
        }
        self.pending = 0.0;
    }

    /// Продвинуть физику на `seconds`. `bones` — положения костей, посчитанные
    /// до физики: по ним ставятся тела, ведомые костями. Возвращает число сделанных шагов.
    pub fn advance(&mut self, bones: &[Mat4], seconds: f32) -> usize {
        if !seconds.is_finite() || seconds <= 0.0 {
            return 0;
        }
        self.pending += seconds;
        let wanted = (self.pending / STEP).floor() as usize;
        let steps = wanted.min(MAX_STEPS);
        self.pending = if wanted > MAX_STEPS { 0.0 } else { self.pending - steps as f32 * STEP };
        for step in 1..=steps {
            // Ведомые тела идут к новому месту равными долями, а не скачком на первом шаге.
            let share = step as f32 / steps as f32;
            for body in self.bodies.iter().flatten().filter(|b| b.kind == Kind::Follow) {
                let target = bone_global(bones, body.bone) * body.offset;
                let (_, from_turn, from_place) = body.last_target.to_scale_rotation_translation();
                let (_, to_turn, to_place) = target.to_scale_rotation_translation();
                let between = Mat4::from_rotation_translation(from_turn.slerp(to_turn, share), from_place.lerp(to_place, share));
                if let Some(rigid) = self.physics.bodies.get_mut(body.handle) {
                    rigid.set_next_kinematic_position(to_pose(between));
                }
            }
            self.physics.step();
        }
        if steps > 0 {
            for body in self.bodies.iter_mut().flatten().filter(|b| b.kind == Kind::Follow) {
                body.last_target = bone_global(bones, body.bone) * body.offset;
            }
        }
        steps
    }

    /// Положение тела в пространстве модели. `None` — тело в расчёт не взято.
    pub fn body(&self, index: usize) -> Option<Mat4> {
        let body = self.bodies.get(index)?.as_ref()?;
        let pose = from_pose(self.physics.bodies.get(body.handle)?.position());
        pose.is_finite().then_some(pose)
    }

    /// Поставить кости туда, куда их привели тела. Кости идут от корня к
    /// концам, чтобы потомок считался от уже поставленного родителя.
    pub fn drive(&self, staged: &mut Staged<'_>) {
        for &index in &self.drivers {
            let (Some(body), Some(pose)) = (self.bodies[index].as_ref(), self.body(index)) else { continue };
            let Some(bone) = body.bone.filter(|b| *b < staged.bone_count()) else { continue };
            let mut global = pose * body.inverse_offset;
            if body.kind == Kind::FreeKeepPosition {
                // Место кости задаёт поза, от тела берётся только поворот.
                global.w_axis = staged.global(bone).w_axis;
            }
            staged.set_global(bone, global);
        }
    }
}
