//! Позы всех моделей сцены на нынешний момент: кости, привязки к чужим моделям и общая физика.

use std::collections::HashMap;

use glam::{Mat4, Quat, Vec3};
use pmx_anim::{BoneSample, Inputs, Pose, Staged};
use pmx_physics::World;

use crate::project::{BoneRef, GravityValue, Id, Model, PlaceValue, Project};

/// Когда считать физику, как в меню «physical operation».
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PhysicsMode {
    /// Всегда, даже у костей, где она выключена ключом.
    Anytime,
    /// Как велят ключи костей.
    #[default]
    OnOff,
    /// То же, и повороты костей, найденные физикой, остаются в их нынешнем положении.
    Trace,
    Never,
}

/// Что произошло со временем с прошлого расчёта.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Staging {
    /// Скачок: тела встают на места по костям.
    Jump,
    /// Прошло столько секунд.
    Advance(f32),
    /// Время стоит: тела остаются где были, а кости берутся из нынешнего положения.
    Hold,
}

/// Где физика держит кость — так, как это записалось бы ключом.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Found {
    pub bone: usize,
    pub position: Vec3,
    pub rotation: Quat,
}

/// Через сколько секунд дрожащее притяжение меняется.
const GUST: f32 = 0.5;

/// Притяжение сцены в единицах физики.
#[derive(Default)]
struct Pull {
    /// Нынешнее; `None` — ещё не считалось.
    now: Option<Vec3>,
    /// Сколько секунд оно держится.
    held: f32,
    seed: u32,
}

impl Pull {
    /// Случайное число от нуля до единицы.
    fn random(&mut self) -> f32 {
        self.seed = self.seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (self.seed >> 8) as f32 / (1u32 << 24) as f32
    }

    /// Каким притяжение станет через столько секунд. Дрожит оно, как в MMD, рывками: сила только прибавляется,
    /// а направление чуть отклоняется от заданного.
    fn step(&mut self, gravity: &GravityValue, seconds: f32) -> Vec3 {
        let steady = gravity.direction.normalize_or_zero() * gravity.acceleration * 10.0;
        if !gravity.noisy {
            return *self.now.insert(steady);
        }
        self.held += seconds;
        if self.held > GUST {
            self.held = 0.0;
            let strength = gravity.acceleration + self.random() * 10.0 * gravity.noise as f32;
            let aside = Vec3::from_array(std::array::from_fn(|_| self.random() * 0.2 - 0.1));
            self.now = Some((gravity.direction + aside) * strength);
        }
        *self.now.get_or_insert(steady)
    }
}

#[derive(Default)]
pub struct Stage {
    /// Правила MMD: ключ, который включает или выключает физику кости, прочих тел не останавливает.
    pub classic: bool,
    poses: HashMap<Id, Pose>,
    world: Option<World>,
    /// Для каких моделей и с какими выключенными костями построен мир.
    built_for: Vec<Id>,
    held: Vec<Vec<bool>>,
    pull: Pull,
    /// Прежний вид: физика идёт шагами MMD.
    pub classic: bool,
}

/// Поза модели по её нынешнему состоянию и уже известным позам остальных.
fn begin<'a>(model: &'a Model, places: &HashMap<Id, Vec<Mat4>>) -> Staged<'a> {
    let bones: Vec<BoneSample> = model.now.bones.iter().map(|b| BoneSample { translation: b.position, rotation: b.rotation }).collect();
    let mut ik_off = vec![false; bones.len()];
    for (bone, on) in model.asset.ik.iter().zip(&model.now.show.ik) {
        ik_off[*bone] = !on;
    }
    let outside: Vec<(usize, Mat4)> = model
        .asset
        .parentable
        .iter()
        .zip(&model.now.show.parents)
        .filter_map(|(bone, parent)| {
            let parent = parent.filter(|p| p.model != model.id)?;
            Some((*bone, *places.get(&parent.model)?.get(parent.bone)?))
        })
        .collect();
    model.asset.rig.begin_with(
        &model.asset.pmx,
        &Inputs { bones: &bones, morphs: &model.now.morphs, ik_off: &ik_off, outside: &outside, ..Inputs::default() },
    )
}

impl Stage {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn pose(&self, model: Id) -> Option<&Pose> {
        self.poses.get(&model)
    }

    /// Положение кости в сцене.
    pub fn bone(&self, at: BoneRef) -> Option<Mat4> {
        self.poses.get(&at.model)?.global.get(at.bone).copied()
    }

    /// Положение аксессуара в сцене.
    pub fn accessory(&self, place: &PlaceValue) -> Mat4 {
        let base = place.parent.and_then(|p| self.bone(p)).unwrap_or(Mat4::IDENTITY);
        base * crate::project::Accessory::local(place)
    }

    /// Поворот камеры в сцене: следящая поворачивается вместе с костью.
    pub fn camera_turn(&self, project: &Project) -> glam::Quat {
        let camera = &project.camera_now;
        let bone = camera.follow.and_then(|f| self.bone(f)).map(|m| m.to_scale_rotation_translation().1);
        bone.unwrap_or_default() * camera.turn()
    }

    /// Точка, на которую смотрит камера: у следящей она отсчитывается от кости в осях камеры.
    pub fn camera_target(&self, project: &Project) -> Vec3 {
        let camera = &project.camera_now;
        match self.camera_bone(project) {
            Some(bone) => bone + self.camera_turn(project) * camera.target,
            None => camera.target,
        }
    }

    /// Где кость, за которой следит камера.
    pub fn camera_bone(&self, project: &Project) -> Option<Vec3> {
        let bone = project.camera_now.follow.and_then(|f| self.bone(f))?;
        Some(bone.w_axis.truncate())
    }

    /// Положение тела физики в сцене: номер модели считается по порядку расчёта.
    pub fn body(&self, model: Id, body: usize) -> Option<Mat4> {
        let index = self.built_for.iter().position(|m| *m == model)?;
        self.world.as_ref()?.body_of(index, body)
    }

    /// Забыть физику: при следующем расчёте тела встанут по костям.
    pub fn reset(&mut self) {
        self.world = None;
    }

    /// Посчитать позы всех моделей.
    pub fn update(&mut self, project: &Project, mode: PhysicsMode, staging: Staging) {
        let models: Vec<&Model> = project.order.iter().filter_map(|id| project.model(*id)).collect();
        // Чужие кости берутся из этого же расчёта, а у моделей, чья очередь ещё не дошла, — из прошлого.
        let mut places: HashMap<Id, Vec<Mat4>> = self.poses.iter().map(|(id, pose)| (*id, pose.global.clone())).collect();
        let mut staged = Vec::with_capacity(models.len());
        for model in &models {
            let begun = begin(model, &places);
            places.insert(model.id, begun.globals());
            staged.push(begun);
        }
        if mode == PhysicsMode::Never {
            self.world = None;
        } else {
            let bones: Vec<&[Mat4]> = models.iter().map(|m| places[&m.id].as_slice()).collect();
            let moved = self.simulate(project, &models, &bones, mode, staging);
            if let Some(world) = self.world.as_ref().filter(|_| moved) {
                for (index, model) in staged.iter_mut().enumerate() {
                    world.drive_model(index, model);
                }
            }
        }
        self.poses = models.iter().zip(staged).map(|(model, staged)| (model.id, staged.finish())).collect();
    }

    /// Сдвинуть тела. Ложь — они стоят, и кости за ними не идут.
    fn simulate(&mut self, project: &Project, models: &[&Model], bones: &[&[Mat4]], mode: PhysicsMode, staging: Staging) -> bool {
        let key: Vec<Id> = models.iter().map(|m| m.id).collect();
        let held: Vec<Vec<bool>> = models
            .iter()
            .map(|m| if mode == PhysicsMode::Anytime { Vec::new() } else { m.now.bones.iter().map(|b| b.physics_off).collect() })
            .collect();
        // Кто остался, продолжает движение: прежние тела ищутся по модели, а не по её месту в порядке.
        let from: Option<Vec<usize>> = key.iter().map(|id| self.built_for.iter().position(|old| old == id)).collect();
        let fresh = self.world.is_none() || from.is_none();
        if fresh || self.built_for != key || held != self.held {
            let mut world = World::empty(project.settings.floor);
            for ((model, bones), held) in models.iter().zip(bones).zip(&held) {
                world.add_held(&model.asset.pmx, bones, held);
            }
            if let (Some(old), Some(from)) = (&self.world, from) {
                if self.built_for == key && !self.classic {
                    world.carry(old);
                } else {
                    world.inherit(old, &from);
                }
            }
            (self.world, self.built_for, self.held) = (Some(world), key, held);
        }
        let Some(world) = &mut self.world else { return false };
        world.set_floor(project.settings.floor);
        world.mmd = self.classic;
        let seconds = if let Staging::Advance(seconds) = staging { seconds } else { 0.0 };
        world.set_gravity(self.pull.step(&project.gravity_now, seconds).to_array());
        match staging {
            Staging::Hold if !fresh => return false,
            Staging::Advance(seconds) if !fresh => {
                world.advance_all(bones, seconds);
            }
            // MMD трижды ставит тела на кости, и после каждого раза проходит один шаг.
            _ if self.classic => {
                for _ in 0..3 {
                    world.reset_all(bones);
                    world.advance_all(bones, pmx_physics::MMD_STEP);
                }
            }
            _ => {
                world.reset_all(bones);
                for _ in 0..10 {
                    world.advance_all(bones, pmx_physics::STEP);
                }
            }
        }
        true
    }

    /// Что физика сделала с выбранными костями модели; «anytime» не смотрит, выключена ли она у кости ключом.
    pub fn found(&self, model: &Model, mode: PhysicsMode) -> Vec<Found> {
        let led = |b: &usize| {
            let on = mode == PhysicsMode::Anytime || !model.now.bones[*b].physics_off;
            on && mode != PhysicsMode::Never && model.selected[*b] && model.asset.physical[*b]
        };
        self.found_at(model, (0..model.now.bones.len()).filter(led).collect())
    }

    /// Запомнить, где физика держит кости, которые какой-нибудь ключ от неё отпускает.
    pub fn remember(&self, project: &mut Project, mode: PhysicsMode) {
        if mode == PhysicsMode::Never {
            return;
        }
        for model in &mut project.models {
            let mut bones = model.released();
            bones.retain(|b| mode == PhysicsMode::Anytime || !model.now.bones[*b].physics_off);
            self.found_at(model, bones).iter().for_each(|f| model.remember(f));
        }
    }

    fn found_at(&self, model: &Model, bones: Vec<usize>) -> Vec<Found> {
        let Some(pose) = self.poses.get(&model.id).filter(|_| !bones.is_empty()) else { return Vec::new() };
        // Поза без физики показывает, что кость получает сверх своего: от связки поворота и от морфов.
        let places = self.poses.iter().map(|(id, pose)| (*id, pose.global.clone())).collect();
        let still = begin(model, &places).finish();
        let local = |pose: &Pose, bone: usize| {
            let slot = model.asset.parentable.iter().position(|b| *b == bone);
            let outside = slot.and_then(|s| model.now.show.parents[s]).filter(|p| p.model != model.id).and_then(|p| self.bone(p));
            let parent = usize::try_from(model.asset.pmx.bones[bone].parent).ok().and_then(|p| pose.global.get(p).copied());
            let (_, turn, place) = (outside.or(parent).unwrap_or_default().inverse() * pose.global[bone]).to_scale_rotation_translation();
            (turn, place)
        };
        let of = |bone: usize| {
            let own = model.now.bones[bone];
            let ((turn, place), (rest, origin)) = (local(pose, bone), local(&still, bone));
            let extra = own.rotation.inverse() * rest;
            Found { bone, position: place - origin + own.position, rotation: (turn * extra.inverse()).normalize() }
        };
        bones.into_iter().map(of).filter(|f| f.position.is_finite() && f.rotation.is_finite()).collect()
    }

    /// Перенести найденное физикой в нынешнее положение костей, чтобы его можно было записать ключом.
    /// Скрытых костей, чьи ключи MMD не исполняет, это по его правилам не касается: вернуть их было бы нечему.
    pub fn trace(&self, project: &mut Project, classic: bool) {
        for model in &mut project.models {
            let Some(pose) = self.poses.get(&model.id) else { continue };
            let asset = model.asset.clone();
            for (bone, _) in asset.physical.iter().enumerate().filter(|(_, p)| **p) {
                if model.now.bones[bone].physics_off || classic && asset.is_hidden(bone) {
                    continue;
                }
                let data = &asset.pmx.bones[bone];
                let parent = usize::try_from(data.parent).ok().filter(|p| *p < asset.pmx.bones.len());
                let (base, origin) =
                    parent.map_or((Mat4::IDENTITY, Vec3::ZERO), |p| (pose.global[p], Vec3::from(asset.pmx.bones[p].position)));
                let (_, turn, place) = (base.inverse() * pose.global[bone]).to_scale_rotation_translation();
                let now = &mut model.now.bones[bone];
                if turn.is_finite() && place.is_finite() {
                    now.rotation = turn;
                    if asset.bone_flag(bone, mmd_format::pmx::BoneFlags::MOVABLE) {
                        now.position = place - (Vec3::from(data.position) - origin);
                    }
                    model.now.changed[bone] = true;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pull_without_a_direction_is_aimed_up() {
        let mut gravity = GravityValue { direction: Vec3::ZERO, ..GravityValue::default() };
        assert_eq!(Pull::default().step(&gravity, 0.1), Vec3::ZERO);
        gravity.aim();
        assert_eq!(gravity.direction, Vec3::new(0.0, 0.1, 0.0));
        assert!((Pull::default().step(&gravity, 0.1).y - 98.0).abs() < 1e-3, "сила полная, как ни мала стрелка");
        let down = GravityValue::default();
        gravity = down;
        gravity.aim();
        assert_eq!(gravity, down);
    }

    #[test]
    fn a_noisy_pull_changes_twice_a_second_and_never_weakens() {
        let calm = GravityValue { direction: Vec3::new(0.0, -2.0, 0.0), ..GravityValue::default() };
        let mut pull = Pull::default();
        assert_eq!(pull.step(&calm, 0.3), Vec3::new(0.0, -98.0, 0.0), "длина направления без дрожания не важна");
        let noisy = GravityValue { noisy: true, ..calm };
        let mut seen = vec![pull.step(&noisy, 0.1)];
        assert_eq!(seen[0], Vec3::new(0.0, -98.0, 0.0), "первые полсекунды всё по-прежнему");
        for _ in 0..400 {
            let now = pull.step(&noisy, 0.1);
            if seen.last() != Some(&now) {
                seen.push(now);
            }
        }
        assert!((60..=81).contains(&seen.len()), "за сорок секунд сменилось {} раз", seen.len());
        for now in &seen[1..] {
            let strength = -now.y / 2.0;
            assert!((9.8 * 0.95..109.8 * 1.05).contains(&strength), "{now}");
            assert!(now.x.abs() <= 0.1 * 109.8 && now.z.abs() <= 0.1 * 109.8, "{now}");
        }
        assert!(seen.iter().any(|p| p.y < -140.0) && seen[1..].iter().any(|p| p.y > -80.0), "сила меняется сильно");
    }
}
