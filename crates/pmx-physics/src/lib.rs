//! Физика модели: твёрдые тела и соединения PMX, посчитанные движком Bullet — тем же, что в MMD.
//!
//! Устроено как в MMD. Тело «следует за костью» ставится туда, куда его ведёт
//! кость, и толкает остальные. Тело «физика» движется само, и его кость идёт
//! за ним. Тело «физика с выравниванием» отдаёт кости только свой поворот.
//! Соединение держит два тела друг относительно друга в заданных пределах и
//! может тянуть их пружиной к исходному положению.

pub mod cloth;
pub mod soft;

use glam::{EulerRot, Mat3, Mat4, Quat, Vec3};
use mmd_anim_physics_bullet::{BulletWorld, RigidBodyDesc, RigidBodyHandle, RigidBodyShape, SixDofSpringJointDesc, Transform};
pub use mmd_anim_physics_bullet::{SoftBodyCounts, SoftBodySettings};
use mmd_format::pmx::{BodyMode, BodyShape, Joint, JointKind, MorphOffsets, Pmx};
use pmx_anim::{Deformed, Staged};

use cloth::Cloth;

/// Шаг расчёта, секунды. Мельче кадра: цепочки лёгких тел на тугих соединениях
/// при крупном шаге разбалтываются.
pub const STEP: f32 = 1.0 / 120.0;
/// Больше стольких шагов за один вызов не делается: если кадр рисовался долго,
/// физика отстаёт, а не подвешивает программу.
const MAX_STEPS: usize = 8;
/// Шаг расчёта MMD и PMX Editor, секунды.
pub const MMD_STEP: f32 = 1.0 / 60.0;
/// Сколько таких шагов MMD делает за один вызов самое большее.
const MMD_MAX_STEPS: usize = 10;
/// Насколько телу дают уйти от запертого соединения в MMD и PMX Editor: дальше его возвращают на место.
pub const FAR: f32 = 2.0;
/// Через сколько шагов повторяются толчки импульсных морфов.
const PUSH_EVERY: usize = 2;
/// Ускорение свободного падения в единицах MMD (одна единица — около 8 см).
pub(crate) const GRAVITY: f32 = 9.8 * 10.0;

/// Половина толщины плиты пола.
const THICKNESS: f32 = 50.0;
/// Трение и упругость пола в PMX Editor.
const EDITOR_FLOOR: (f32, f32) = (0.5, 0.9);
/// Куда опускается убранный пол.
const SUNK: f32 = -1e7;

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
    /// Тело может вести свою кость: оно правда к ней привязано.
    tied: bool,
    kind: Kind,
    /// Тело относительно своей кости: положение тела = положение кости × `offset`.
    offset: Mat4,
    inverse_offset: Mat4,
    /// Куда тело, ведомое костью, было поставлено на прошлом шаге.
    last_target: Mat4,
}

/// Тела одной модели.
struct Group {
    /// По номерам тел модели; `None` — тело с негодными числами в расчёт не взято.
    bodies: Vec<Option<Body>>,
    /// Тела, ведущие кости, в порядке номеров костей: родитель ставится раньше потомка.
    drivers: Vec<usize>,
    joints: usize,
    /// Соединения без хода: два тела и наибольшее расстояние между ними.
    locked: Vec<(usize, usize, f32)>,
    /// Мягкие тела. Считаются только по правилам PMX Editor.
    cloths: Vec<Cloth>,
    /// Где кости стоят в исходной позе: по ним к костям привязаны вершины мягких тел.
    home: Vec<Vec3>,
}

/// Мир физики: одна модель или несколько, тела которых сталкиваются между собой.
/// Модели нумеруются в том порядке, в котором их добавили.
pub struct World {
    /// `None` — движок не запустился: тела остаются на местах.
    physics: Option<BulletWorld>,
    models: Vec<Group>,
    /// Время, ещё не превращённое в шаги.
    pending: f32,
    gravity: [f32; 3],
    floor: bool,
    /// Плиты пола и группа столкновений каждой. Убранный пол лежит далеко внизу.
    slabs: Vec<(u16, RigidBodyHandle)>,
    /// С чем сталкиваются тела, отданные физике: под них кладётся пол.
    masks: Vec<u16>,
    /// Тела «физика + кость» отдают кости только поворот, а место у неё своё.
    pub fit: bool,
    /// Подтягивать тела, которые уехали от запертого соединения дальше этого.
    pub pull: Option<f32>,
    /// Считать, как PMX Editor: соединения каждого вида PMX 2.1 — свои, тело без кости
    /// ходит за первой костью, шаг — одна шестидесятая секунды, а мягкие тела считаются вместе с твёрдыми.
    /// Ставится до того, как добавлены модели.
    pub editor: bool,
    /// Считать, как MMD: шагом `MMD_STEP`, а ведомые тела ставить на новое место сразу.
    pub mmd: bool,
    /// Толчки импульсных морфов первой модели: тела получают их шестьдесят раз в секунду.
    pub pushes: Vec<Push>,
    /// Сколько шагов сделано с тех пор, как тела стояли на местах.
    beat: usize,
}

/// Толчок одного тела: в осях мира и в осях самого тела, сдвиг и поворот.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Push {
    pub body: usize,
    pub world: [Vec3; 2],
    pub own: [Vec3; 2],
    /// Вместо толчка остановить тело.
    pub stop: bool,
}

/// Толчки от импульсных морфов с такими весами (группы уже раскрыты). Пустая строка морфа останавливает тело.
pub fn pushes(pmx: &Pmx, weights: &[f32]) -> Vec<Push> {
    let mut all: Vec<Push> = Vec::new();
    for (morph, &weight) in pmx.morphs.iter().zip(weights) {
        let (MorphOffsets::Impulse(rows), true) = (&morph.offsets, weight != 0.0 && weight.is_finite()) else { continue };
        for row in rows.iter().filter(|r| finite(&r.velocity) && finite(&r.torque)) {
            let Ok(body) = usize::try_from(row.rigid_body) else { continue };
            let place = all.iter().position(|p| p.body == body).unwrap_or_else(|| {
                all.push(Push { body, ..Push::default() });
                all.len() - 1
            });
            let push = &mut all[place];
            let [linear, turn] = if row.local { &mut push.own } else { &mut push.world };
            *linear += Vec3::from(row.velocity) * weight;
            *turn += Vec3::from(row.torque) * weight;
            push.stop |= row.velocity == [0.0; 3] && row.torque == [0.0; 3];
        }
    }
    all
}

fn rotation(euler: [f32; 3]) -> Quat {
    Quat::from_mat3(&Mat3::from_euler(EulerRot::YXZ, euler[1], euler[0], euler[2]))
}

fn to_pose(m: Mat4) -> Transform {
    let (_, turn, place) = m.to_scale_rotation_translation();
    Transform { position: place.to_array(), rotation_xyzw: turn.normalize().to_array() }
}

fn from_pose(pose: &Transform) -> Mat4 {
    Mat4::from_rotation_translation(Quat::from_array(pose.rotation_xyzw), Vec3::from_array(pose.position))
}

/// Углы в том порядке, в котором их собирает Bullet: Z, Y, X.
fn bullet_euler(turn: Quat) -> [f32; 3] {
    let (z, y, x) = turn.to_euler(EulerRot::ZYX);
    [x, y, z]
}

fn finite(values: &[f32]) -> bool {
    values.iter().all(|v| v.is_finite())
}

fn bone_global(bones: &[Mat4], bone: Option<usize>) -> Mat4 {
    bone.and_then(|b| bones.get(b)).copied().unwrap_or(Mat4::IDENTITY)
}

/// Соединение не пускает тела друг от друга: разрешён только поворот.
fn holds(joint: &Joint) -> bool {
    let still = |axis: usize| joint.linear_lower[axis] == 0.0 && joint.linear_upper[axis] == 0.0;
    match joint.kind {
        JointKind::PointToPoint | JointKind::ConeTwist | JointKind::Hinge => true,
        JointKind::Slider => still(0),
        JointKind::Spring6Dof | JointKind::SixDof => (0..3).all(still),
        JointKind::Unknown(_) => false,
    }
}

impl World {
    /// Построить мир по телам и соединениям модели. `bones` — текущие
    /// положения костей: тела сразу встают туда, где им место в этой позе.
    pub fn new(pmx: &Pmx, bones: &[Mat4]) -> Self {
        Self::with_floor(pmx, bones, false)
    }

    /// Сменить силу тяжести: у MMD это 98 единиц вниз.
    pub fn set_gravity(&mut self, gravity: [f32; 3]) {
        self.gravity = gravity;
        if let Some(world) = &mut self.physics {
            let _ = world.set_gravity(gravity);
        }
    }

    /// То же, но с полом в плоскости Y = 0, если `floor`: тела, отданные
    /// физике, ложатся на него, а не падают без конца.
    pub fn with_floor(pmx: &Pmx, bones: &[Mat4], floor: bool) -> Self {
        let mut world = Self::empty(floor);
        world.add(pmx, bones);
        world
    }

    /// Положить или убрать пол. Тела остаются, где были, и не теряют скорости.
    pub fn set_floor(&mut self, floor: bool) {
        if floor == self.floor {
            return;
        }
        self.floor = floor;
        if floor {
            self.lay_floor();
        }
        let place = Transform::from_translation([0.0, if floor { -THICKNESS } else { SUNK }, 0.0]);
        if let Some(world) = &mut self.physics {
            for (_, slab) in &self.slabs {
                let _ = world.set_rigidbody_transform(*slab, place);
            }
        }
    }

    /// Пол — толстые плиты, верх которых лежит в плоскости Y = 0. Плита состоит в
    /// одной группе столкновений, поэтому их кладётся столько, чтобы у каждого тела
    /// нашлась своя. Тело, которое ни с чем не сталкивается, проходит и сквозь пол.
    ///
    /// У PMX Editor пол один, в шестнадцатой группе: кто с ней не сталкивается, проходит сквозь него.
    fn lay_floor(&mut self) {
        let Some(world) = &mut self.physics else { return };
        // Трение и упругость пары — произведение: единица оставляет их такими, как у тела.
        let (friction, restitution) = if self.editor { EDITOR_FLOOR } else { (1.0, 1.0) };
        for mask in if self.editor { &[1 << 15] } else { &self.masks[..] } {
            if self.slabs.iter().any(|(group, _)| mask & 1 << group != 0) {
                continue;
            }
            let group = mask.trailing_zeros() as u16;
            let slab = world.add_rigidbody(RigidBodyDesc {
                shape: RigidBodyShape::Box { half_extents: [10_000.0, THICKNESS, 10_000.0] },
                position: [0.0, -THICKNESS, 0.0],
                rotation_euler: [0.0; 3],
                mass: 0.0,
                linear_damping: 0.0,
                angular_damping: 0.0,
                friction,
                restitution,
                collision_group: group,
                collision_mask: 0xFFFF,
            });
            if let Ok(slab) = slab {
                self.slabs.push((group, slab));
            }
        }
    }

    /// Мир без моделей.
    pub fn empty(floor: bool) -> Self {
        let mut world = Self {
            physics: BulletWorld::new().ok(),
            models: Vec::new(),
            pending: 0.0,
            gravity: [0.0; 3],
            floor,
            slabs: Vec::new(),
            masks: Vec::new(),
            fit: true,
            pull: None,
            editor: false,
            mmd: false,
            pushes: Vec::new(),
            beat: 0,
        };
        world.set_gravity([0.0, -GRAVITY, 0.0]);
        world
    }

    /// Добавить модель. Тела остальных моделей остаются, где были. Возвращает её номер.
    pub fn add(&mut self, pmx: &Pmx, bones: &[Mat4]) -> usize {
        self.add_held(pmx, bones, &[])
    }

    /// То же, но у отмеченных костей физика выключена: их тела идут за костями.
    pub fn add_held(&mut self, pmx: &Pmx, bones: &[Mat4], held: &[bool]) -> usize {
        // Мир с мягкими телами Bullet устроен иначе. Остальным моделям он не нужен, и они считаются в прежнем.
        let soft = self.editor && cloth::has_cloth(pmx);
        if soft && self.models.is_empty() && self.slabs.is_empty() && self.physics.is_some() {
            self.physics = BulletWorld::new_soft().ok();
            self.set_gravity(self.gravity);
        }
        let physics = &mut self.physics;
        let mut bodies: Vec<Option<Body>> = Vec::with_capacity(pmx.rigid_bodies.len());
        for body in &pmx.rigid_bodies {
            if !finite(&body.position) || !finite(&body.rotation) || !finite(&body.size) || !body.mass.is_finite() {
                bodies.push(None);
                continue;
            }
            let rest = Mat4::from_rotation_translation(rotation(body.rotation), body.position.into());
            let own = usize::try_from(body.bone).ok().filter(|b| *b < pmx.bones.len());
            let bone = own.or((self.editor && !pmx.bones.is_empty()).then_some(0));
            // В исходной позе кость стоит без поворота в своей точке.
            let bind = bone.map_or(Mat4::IDENTITY, |b| Mat4::from_translation(pmx.bones[b].position.into()));
            let offset = bind.inverse() * rest;
            let start = bone_global(bones, bone) * offset;
            let kind = match body.mode {
                _ if own.is_some_and(|b| held.get(b) == Some(&true)) => Kind::Follow,
                BodyMode::Static | BodyMode::Unknown(_) => Kind::Follow,
                BodyMode::Dynamic => Kind::Free,
                BodyMode::DynamicWithBone => Kind::FreeKeepPosition,
            };
            let size = Vec3::from(body.size).abs().max(Vec3::splat(1e-3));
            let or = |value: f32, default: f32| if value.is_finite() { value.max(0.0) } else { default };
            // Тело встаёт в исходную позу: от неё отсчитываются соединения.
            let made = physics.as_mut().and_then(|world| {
                let desc = RigidBodyDesc {
                    shape: match body.shape {
                        BodyShape::Box => RigidBodyShape::Box { half_extents: size.to_array() },
                        BodyShape::Capsule => RigidBodyShape::Capsule { radius: size.x, height: size.y },
                        BodyShape::Sphere | BodyShape::Unknown(_) => RigidBodyShape::Sphere { radius: size.x },
                    },
                    position: body.position,
                    rotation_euler: bullet_euler(rotation(body.rotation)),
                    // Нулевая масса в Bullet значит «тело двигают снаружи».
                    mass: if kind == Kind::Follow { 0.0 } else { body.mass.max(1e-4) },
                    linear_damping: or(body.linear_damping, 0.0).min(1.0),
                    angular_damping: or(body.angular_damping, 0.0).min(1.0),
                    friction: or(body.friction, 0.5),
                    restitution: or(body.restitution, 0.0).min(1.0),
                    collision_group: u16::from(body.group & 15),
                    collision_mask: body.collision_mask,
                };
                world.add_rigidbody(desc).ok()
            });
            let Some(handle) = made else {
                bodies.push(None);
                continue;
            };

            bodies.push(Some(Body {
                handle,
                bone,
                tied: own.is_some(),
                kind,
                offset,
                inverse_offset: offset.inverse(),
                last_target: start,
            }));
        }

        let (mut joints, mut locked) = (0, Vec::new());
        for joint in &pmx.joints {
            let pick = |index: i32| usize::try_from(index).ok().filter(|i| *i < bodies.len());
            let (Some(a), Some(b)) = (pick(joint.body_a), pick(joint.body_b)) else { continue };
            let (Some(body_a), Some(body_b)) = (&bodies[a], &bodies[b]) else { continue };
            if a == b || !finite(&joint.position) || !finite(&joint.rotation) {
                continue;
            }
            if holds(joint) {
                let away = |body: usize| Vec3::from(pmx.rigid_bodies[body].position).distance(joint.position.into());
                locked.push((a, b, away(a) + away(b)));
            }
            let sane = |v: [f32; 3], default: f32| v.map(|v| if v.is_finite() { v } else { default });
            // Пределы идут в Bullet как есть: нижний выше верхнего у него означает
            // «ось свободна», равные — «заперта».
            let desc = SixDofSpringJointDesc {
                rigidbody_a: body_a.handle,
                rigidbody_b: body_b.handle,
                position: joint.position,
                rotation_euler: bullet_euler(rotation(joint.rotation)),
                translation_lower_limit: sane(joint.linear_lower, 1.0),
                translation_upper_limit: sane(joint.linear_upper, -1.0),
                rotation_lower_limit: sane(joint.angular_lower, 1.0),
                rotation_upper_limit: sane(joint.angular_upper, -1.0),
                spring_translation_factor: sane(joint.linear_spring, 0.0),
                spring_rotation_factor: sane(joint.angular_spring, 0.0),
            };
            joints += usize::from(physics.as_mut().is_some_and(|world| {
                match self.editor {
                    true => world.add_editor_joint(joint.kind.to_byte(), desc).is_ok(),
                    false => world
                        .add_6dof_spring_joint(SixDofSpringJointDesc {
                            spring_translation_factor: desc.spring_translation_factor.map(f32::abs),
                            spring_rotation_factor: desc.spring_rotation_factor.map(f32::abs),
                            ..desc
                        })
                        .is_ok(),
                }
            }));
        }
        let mut cloths = Vec::new();
        if let Some(world) = physics.as_mut().filter(|_| soft) {
            let handles: Vec<_> = bodies.iter().map(|b| b.as_ref().map(|b| b.handle)).collect();
            cloths.extend(pmx.soft_bodies.iter().filter_map(|soft| Cloth::new(world, pmx, soft, &handles)));
        }
        let moved = pmx.rigid_bodies.iter().filter(|b| b.mode != BodyMode::Static).map(|b| b.collision_mask);
        for mask in moved.filter(|mask| *mask != 0) {
            if !self.masks.contains(&mask) {
                self.masks.push(mask);
            }
        }
        if self.floor {
            self.lay_floor();
        }

        let mut drivers: Vec<usize> =
            (0..bodies.len()).filter(|&i| bodies[i].as_ref().is_some_and(|b| b.kind != Kind::Follow && b.tied)).collect();
        drivers.sort_by_key(|&i| bodies[i].as_ref().and_then(|b| b.bone));
        let home = pmx.bones.iter().map(|b| b.position.into()).collect();
        self.models.push(Group { bodies, drivers, joints, locked, cloths, home });
        self.place(self.models.len() - 1, bones, true);
        self.models.len() - 1
    }

    /// Взять положения тел из прежнего мира с теми же моделями: он строится
    /// заново, когда у костей включают или выключают физику.
    pub fn carry(&mut self, old: &World) {
        self.take_places(old, &(0..self.models.len()).collect::<Vec<_>>());
    }

    /// То же, когда часть моделей убрали или поменяли местами: `from` — каким по счёту каждая нынешняя модель
    /// стояла в прежнем мире. Тела не останавливаются.
    pub fn inherit(&mut self, old: &World, from: &[usize]) {
        self.take_places(old, from);
        let (Some(world), Some(before)) = (&mut self.physics, &old.physics) else { return };
        for (group, was) in self.models.iter().zip(from.iter().filter_map(|m| old.models.get(*m))) {
            for (body, was) in group.bodies.iter().zip(&was.bodies) {
                let (Some(body), Some(was)) = (body, was) else { continue };
                if let Ok([linear, turn]) = before.rigidbody_velocity(was.handle)
                    && body.kind != Kind::Follow
                {
                    let _ = world.set_rigidbody_velocity(body.handle, linear, turn);
                }
            }
        }
    }

    fn take_places(&mut self, old: &World, from: &[usize]) {
        for (group, model) in self.models.iter().zip(from) {
            for (index, body) in group.bodies.iter().enumerate() {
                if let (Some(body), Some(pose), Some(world)) = (body, old.body_of(*model, index), &mut self.physics) {
                    let _ = world.set_rigidbody_transform(body.handle, to_pose(pose));
                }
            }
        }
        if let Some(world) = &mut self.physics {
            let _ = world.settle_to_current();
        }
        if let (Some(world), Some(before)) = (&mut self.physics, &old.physics) {
            for (group, was) in self.models.iter().zip(from.iter().filter_map(|m| old.models.get(*m))) {
                group.cloths.iter().zip(&was.cloths).for_each(|(cloth, was)| cloth.take(world, was, before));
            }
        }
        self.pending = old.pending;
    }

    /// Сколько тел и соединений вошло в расчёт.
    pub fn counts(&self) -> (usize, usize) {
        self.models.iter().fold((0, 0), |(bodies, joints), g| (bodies + g.bodies.iter().flatten().count(), joints + g.joints))
    }

    /// Вернуть все тела на места, заданные костями, и остановить их. Нужно
    /// после скачка по времени: иначе тела рванулись бы к новой позе через всю сцену.
    pub fn reset(&mut self, bones: &[Mat4]) {
        self.reset_all(&[bones]);
    }

    /// То же для нескольких моделей: положения костей каждой, по порядку моделей.
    pub fn reset_all(&mut self, bones: &[&[Mat4]]) {
        for (model, bones) in bones.iter().enumerate().take(self.models.len()) {
            self.place(model, bones, true);
        }
        (self.pending, self.beat) = (0.0, 0);
    }

    /// То же для тел первой модели, а её ткань остаётся, где висит, и не теряет скорости. Так расчёт продолжают
    /// с показанной позы: твёрдые тела в ней уже учтены, а мягкие кости не двигают.
    pub fn reset_bodies(&mut self, bones: &[Mat4]) {
        if !self.models.is_empty() {
            self.place(0, bones, false);
        }
        (self.pending, self.beat) = (0.0, 0);
    }

    /// Поставить тела одной модели по костям; `cloth` — вместе с тканью. Ткань, которую убрали из расчёта,
    /// возвращается в позу в любом случае.
    fn place(&mut self, model: usize, bones: &[Mat4], cloth: bool) {
        for body in self.models[model].bodies.iter_mut().flatten() {
            let place = bone_global(bones, body.bone) * body.offset;
            body.last_target = place;
            if let Some(world) = &mut self.physics {
                let _ = world.set_rigidbody_transform(body.handle, to_pose(place));
            }
        }
        if let Some(world) = &mut self.physics {
            let _ = world.settle_to_current();
            let group = &self.models[model];
            if !group.cloths.is_empty() {
                let skin = cloth::skin(bones, &group.home);
                for one in &group.cloths {
                    if cloth || one.is_broken(world) {
                        one.place(world, &skin);
                    }
                }
            }
        }
    }

    /// Дать телам улечься после сброса, не двигая кости: иначе натянутые
    /// соединения дёргаются на первом же показанном кадре.
    pub fn settle(&mut self, bones: &[Mat4], steps: usize) {
        for _ in 0..steps {
            self.advance(bones, self.step());
        }
        self.pending = 0.0;
    }

    /// Длина одного шага расчёта.
    fn step(&self) -> f32 {
        if self.as_original() { MMD_STEP } else { STEP }
    }

    /// Крупный шаг оригиналов: ведомые тела встают на место сразу, толчки — на каждом шаге.
    fn as_original(&self) -> bool {
        self.editor || self.mmd
    }

    /// Продвинуть физику на `seconds`. `bones` — положения костей, посчитанные
    /// до физики: по ним ставятся тела, ведомые костями. Возвращает число сделанных шагов.
    pub fn advance(&mut self, bones: &[Mat4], seconds: f32) -> usize {
        self.advance_all(&[bones], seconds)
    }

    /// То же для нескольких моделей: положения костей каждой, по порядку моделей.
    pub fn advance_all(&mut self, bones: &[&[Mat4]], seconds: f32) -> usize {
        if !seconds.is_finite() || seconds <= 0.0 {
            return 0;
        }
        self.pending += seconds;
        let (length, most) = (self.step(), if self.mmd { MMD_MAX_STEPS } else { MAX_STEPS });
        let wanted = (self.pending / length).floor() as usize;
        let steps = wanted.min(most);
        self.pending = if wanted > most { 0.0 } else { self.pending - steps as f32 * length };
        if steps > 0
            && let Some(world) = &mut self.physics
        {
            for (group, bones) in self.models.iter().zip(bones).filter(|(group, _)| !group.cloths.is_empty()) {
                let skin = cloth::skin(bones, &group.home);
                group.cloths.iter().for_each(|cloth| cloth.hold(world, &skin));
            }
        }
        for step in 1..=steps {
            // Ведомые тела идут к новому месту равными долями, а не скачком на первом шаге.
            // MMD и PMX Editor ставят их туда сразу.
            let share = if self.as_original() { 1.0 } else { step as f32 / steps as f32 };
            for (group, bones) in self.models.iter().zip(bones) {
                for body in group.bodies.iter().flatten().filter(|b| b.kind == Kind::Follow) {
                    let target = bone_global(bones, body.bone) * body.offset;
                    let (_, from_turn, from_place) = body.last_target.to_scale_rotation_translation();
                    let (_, to_turn, to_place) = target.to_scale_rotation_translation();
                    let between = Mat4::from_rotation_translation(from_turn.slerp(to_turn, share), from_place.lerp(to_place, share));
                    if let Some(world) = &mut self.physics {
                        let _ = world.set_rigidbody_transform(body.handle, to_pose(between));
                    }
                }
            }
            // PMX Editor толкает тела перед каждым своим шагом, а его шаг — одна шестидесятая секунды.
            if self.as_original() || self.beat.is_multiple_of(PUSH_EVERY) {
                self.push();
            }
            self.beat = self.beat.wrapping_add(1);
            if let Some(world) = &mut self.physics {
                // Ноль подшагов: Bullet делает ровно один шаг заданной длины.
                let _ = world.step_with_fixed_substep(length, 0, length);
            }
        }
        if steps > 0 {
            if let Some(world) = &mut self.physics {
                for group in &self.models {
                    let body = |index: usize| {
                        let body = group.bodies.get(index)?.as_ref()?;
                        Some((body.handle, body.kind == Kind::Follow))
                    };
                    group.cloths.iter().for_each(|cloth| cloth.draw_near(world, body));
                }
            }
            self.pull_far();
            for (group, bones) in self.models.iter_mut().zip(bones) {
                for body in group.bodies.iter_mut().flatten().filter(|b| b.kind == Kind::Follow) {
                    body.last_target = bone_global(bones, body.bone) * body.offset;
                }
            }
        }
        steps
    }

    fn push(&mut self) {
        let (Some(world), Some(group)) = (&mut self.physics, self.models.first()) else { return };
        for push in &self.pushes {
            let Some(body) = group.bodies.get(push.body).and_then(Option::as_ref) else { continue };
            if push.stop {
                let _ = world.stop_rigidbody(body.handle);
                continue;
            }
            for (local, [linear, turn]) in [(false, push.world), (true, push.own)] {
                let _ = world.push_rigidbody(body.handle, local, linear.to_array(), turn.to_array());
            }
        }
    }

    /// Вернуть к паре тела, которые вытянуло из запертого соединения.
    fn pull_far(&mut self) {
        let (Some(least), models) = (self.pull, self.models.len()) else { return };
        for model in 0..models {
            for (mut a, mut b, distance) in self.models[model].locked.clone() {
                let led = |body: usize| self.models[model].bodies[body].as_ref().is_some_and(|b| b.kind == Kind::Follow);
                // Тело, которое ведёт кость, с места не сдвинуть: возвращается другое.
                if !self.editor && led(b) {
                    (a, b) = (b, a);
                }
                let (Some(from), Some(mut far)) = (self.body_of(model, a), self.body_of(model, b)) else { continue };
                let way = (from.w_axis - far.w_axis).truncate();
                let extra = way.length() - distance;
                let Some(body) = self.models[model].bodies[b].as_ref().filter(|_| extra > least) else { continue };
                far.w_axis += (way.normalize_or_zero() * extra).extend(0.0);
                if let Some(world) = &mut self.physics {
                    let _ = world.set_rigidbody_transform(body.handle, to_pose(far));
                    // Подтянутое тело останавливается. Иначе скорость, с которой оно убегало, тут же уносит его снова.
                    let _ = world.set_rigidbody_velocity(body.handle, [0.0; 3], [0.0; 3]);
                }
            }
        }
    }

    /// Положение тела в пространстве модели. `None` — тело в расчёт не взято.
    pub fn body(&self, index: usize) -> Option<Mat4> {
        self.body_of(0, index)
    }

    pub fn body_of(&self, model: usize, index: usize) -> Option<Mat4> {
        let body = self.models.get(model)?.bodies.get(index)?.as_ref()?;
        let pose = from_pose(&self.physics.as_ref()?.rigidbody_transform(body.handle).ok()?);
        pose.is_finite().then_some(pose)
    }

    /// Вершины первой модели, которые ведут мягкие тела: номер, место и нормаль, нулевая у верёвки.
    /// Тела, чьи числа разошлись, сюда не входят: их вершины остаются в позе.
    pub fn cloth(&self) -> Vec<(usize, [f32; 3], [f32; 3])> {
        let (Some(world), Some(group)) = (&self.physics, self.models.first()) else { return Vec::new() };
        group.cloths.iter().flat_map(|cloth| cloth.vertices(world)).collect()
    }

    /// Поставить вершины первой модели туда, куда их привели мягкие тела.
    pub fn put_cloth(&self, posed: &mut [Deformed]) {
        cloth::put(&self.cloth(), posed);
    }

    /// Что Bullet держит о мягких телах первой модели: из чего они построены и с какими настройками.
    pub fn cloth_state(&self) -> Vec<(SoftBodyCounts, SoftBodySettings)> {
        let (Some(world), Some(group)) = (&self.physics, self.models.first()) else { return Vec::new() };
        let state = |cloth: &Cloth| Some((world.soft_body_counts(cloth.handle).ok()?, world.soft_body_settings(cloth.handle).ok()?));
        group.cloths.iter().filter_map(state).collect()
    }

    /// Поставить кости туда, куда их привели тела. Кости идут от корня к
    /// концам, чтобы потомок считался от уже поставленного родителя.
    pub fn drive(&self, staged: &mut Staged<'_>) {
        self.drive_model(0, staged);
    }

    pub fn drive_model(&self, model: usize, staged: &mut Staged<'_>) {
        let Some(group) = self.models.get(model) else { return };
        if self.editor {
            return self.drive_as_editor(model, staged);
        }
        for &index in &group.drivers {
            let (Some(body), Some(pose)) = (group.bodies[index].as_ref(), self.body_of(model, index)) else { continue };
            let Some(bone) = body.bone.filter(|b| *b < staged.bone_count()) else { continue };
            let mut global = pose * body.inverse_offset;
            if body.kind == Kind::FreeKeepPosition && self.fit {
                // Место кости задаёт поза, от тела берётся только поворот.
                global.w_axis = staged.global(bone).w_axis;
            }
            staged.set_global(bone, global);
        }
    }

    /// PMX Editor сначала ставит все кости по телам, идя по номерам тел, а потом возвращает на места
    /// кости тел «физика + кость».
    fn drive_as_editor(&self, model: usize, staged: &mut Staged<'_>) {
        let group = &self.models[model];
        let mut order = group.drivers.clone();
        order.sort_unstable();
        let (mut places, mut kept) = (Vec::new(), Vec::new());
        for index in order {
            let (Some(body), Some(pose)) = (group.bodies[index].as_ref(), self.body_of(model, index)) else { continue };
            let Some(bone) = body.bone else { continue };
            places.push((bone, pose * body.inverse_offset));
            if body.kind == Kind::FreeKeepPosition && self.fit {
                kept.push(bone);
            }
        }
        staged.set_globals(&places, &kept);
    }
}
