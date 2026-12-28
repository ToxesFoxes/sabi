//! Позы всех моделей сцены на нынешний момент: кости, привязки к чужим моделям и общая физика.

use std::collections::HashMap;

use glam::{Mat4, Vec3};
use pmx_anim::{BoneSample, Inputs, Pose, Staged};
use pmx_physics::World;

use crate::project::{BoneRef, Id, Model, PlaceValue, Project};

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
}

#[derive(Default)]
pub struct Stage {
    poses: HashMap<Id, Pose>,
    world: Option<World>,
    /// Для каких моделей и с какими выключенными костями построен мир.
    built_for: (Vec<Id>, bool),
    held: Vec<Vec<bool>>,
    noise: u32,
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
        let index = self.built_for.0.iter().position(|m| *m == model)?;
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
            self.simulate(project, &models, &bones, mode, staging);
            if let Some(world) = &self.world {
                for (index, model) in staged.iter_mut().enumerate() {
                    world.drive_model(index, model);
                }
            }
        }
        self.poses = models.iter().zip(staged).map(|(model, staged)| (model.id, staged.finish())).collect();
    }

    fn simulate(&mut self, project: &Project, models: &[&Model], bones: &[&[Mat4]], mode: PhysicsMode, staging: Staging) {
        let key = (models.iter().map(|m| m.id).collect::<Vec<_>>(), project.settings.floor);
        let held: Vec<Vec<bool>> = models
            .iter()
            .map(|m| if mode == PhysicsMode::Anytime { Vec::new() } else { m.now.bones.iter().map(|b| b.physics_off).collect() })
            .collect();
        let fresh = self.world.is_none() || self.built_for != key;
        if fresh || held != self.held {
            let mut world = World::empty(project.settings.floor);
            for ((model, bones), held) in models.iter().zip(bones).zip(&held) {
                world.add_held(&model.asset.pmx, bones, held);
            }
            if let Some(old) = self.world.as_ref().filter(|_| !fresh) {
                world.carry(old);
            }
            (self.world, self.built_for, self.held) = (Some(world), key, held);
        }
        let Some(world) = &mut self.world else { return };
        let gravity = &project.gravity_now;
        let mut force = gravity.direction.normalize_or_zero() * gravity.acceleration * 10.0;
        if gravity.noisy {
            // Дрожание ветра: случайная добавка по каждой оси.
            force += Vec3::from_array(std::array::from_fn(|_| {
                self.noise = self.noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                ((self.noise >> 8) as f32 / (1u32 << 23) as f32 - 1.0) * gravity.noise as f32
            }));
        }
        world.set_gravity(force.to_array());
        match staging {
            Staging::Advance(seconds) if !fresh => {
                world.advance_all(bones, seconds);
            }
            _ => {
                world.reset_all(bones);
                for _ in 0..10 {
                    world.advance_all(bones, pmx_physics::STEP);
                }
            }
        }
    }

    /// Перенести найденное физикой в нынешнее положение костей, чтобы его можно было записать ключом.
    pub fn trace(&self, project: &mut Project) {
        for model in &mut project.models {
            let Some(pose) = self.poses.get(&model.id) else { continue };
            let asset = model.asset.clone();
            for (bone, _) in asset.physical.iter().enumerate().filter(|(_, p)| **p) {
                if model.now.bones[bone].physics_off {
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
