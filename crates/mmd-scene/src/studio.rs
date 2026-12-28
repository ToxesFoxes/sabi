//! Рабочий стол: проект, текущий кадр, что правится, отмена.

use std::collections::VecDeque;
use std::path::Path;
use std::sync::Arc;

use crate::asset::Asset;
use crate::edit::{Channel, Clipboard, PoseClip};
use crate::project::{Id, Project};
use crate::track::Lane;

/// Сколько правок можно отменить.
const UNDO: usize = 200;

/// Что правится: камера со светом и аксессуарами или модель.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Target {
    #[default]
    Stage,
    Model(Id),
}

#[derive(Clone)]
struct Snapshot {
    project: Project,
    frame: f32,
    target: Target,
}

#[derive(Default)]
pub struct Studio {
    pub project: Project,
    pub(crate) frame: f32,
    pub target: Target,
    pub accessory: Option<Id>,
    pub clipboard: Option<Clipboard>,
    pub pose: Option<PoseClip>,
    undo: VecDeque<Snapshot>,
    redo: Vec<Snapshot>,
    /// Тянущаяся правка: её метка и номер правки, при котором она началась.
    along: Option<(u64, u64)>,
    /// Растёт с каждой правкой: по нему видно, сохранён ли проект.
    revision: u64,
    saved: u64,
}

impl Studio {
    pub fn new() -> Self {
        Self::default()
    }

    /// Начать с готового проекта. Он показан таким, каким сохранён, с незаписанными правками.
    pub fn open(project: Project, frame: u32, target: Target) -> Self {
        let mut studio = Self { project, target, ..Self::default() };
        studio.accessory = studio.project.accessories.first().map(|a| a.id);
        studio.frame = frame as f32;
        studio
    }

    /// Запомнить, на каком кадре стоит уже расставленный проект.
    pub fn look_at(&mut self, frame: f32) {
        self.frame = frame;
    }

    pub fn frame(&self) -> f32 {
        self.frame
    }

    /// Номер кадра, на который ставятся ключи.
    pub fn at(&self) -> u32 {
        self.frame.max(0.0).floor() as u32
    }

    /// Перейти на кадр. Незаписанные правки пропадают.
    pub fn seek(&mut self, frame: f32) {
        let kept: Option<Vec<_>> = self.holds_stage().then(|| self.project.accessories.iter().map(|a| a.now).collect());
        self.play_to(frame);
        for (accessory, now) in self.project.accessories.iter_mut().zip(kept.into_iter().flatten()) {
            accessory.now = now;
        }
    }

    /// То же при проигрывании: аксессуары, как в MMD, играют всегда.
    pub fn play_to(&mut self, frame: f32) {
        self.frame = frame.max(0.0);
        let p = &self.project;
        let kept = self.holds_stage().then_some((p.camera_now, p.light_now, p.shadow_now, p.gravity_now));
        self.project.seek(self.frame);
        if let Some(kept) = kept {
            let p = &mut self.project;
            (p.camera_now, p.light_now, p.shadow_now, p.gravity_now) = kept;
        }
    }

    /// Правится модель, а за ключами сцены следить не велено: всё, кроме моделей, стоит на месте.
    pub fn holds_stage(&self) -> bool {
        self.target != Target::Stage && !self.project.settings.tracking
    }

    /// Выбрать, что правится. У сцены камера и свет встают по ключам, а модель, как в MMD, правится
    /// при обычном свете, если за светом сцены не велено следить.
    pub fn set_target(&mut self, target: Target) {
        let before = std::mem::replace(&mut self.target, target);
        if !self.holds_stage() {
            self.project.seek_stage(self.frame);
        } else if before == Target::Stage {
            self.project.light_now = Default::default();
        }
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn is_dirty(&self) -> bool {
        self.revision != self.saved
    }

    pub fn mark_saved(&mut self) {
        self.saved = self.revision;
    }

    fn snapshot(&self) -> Snapshot {
        Snapshot { project: self.project.clone(), frame: self.frame, target: self.target }
    }

    /// Запомнить состояние перед правкой. Вызывается один раз на всё движение мыши.
    pub fn checkpoint(&mut self) {
        self.undo.push_back(self.snapshot());
        if self.undo.len() > UNDO {
            self.undo.pop_front();
        }
        self.redo.clear();
        self.revision += 1;
    }

    /// Правка, которая тянется: пока `tag` тот же и между делом ничего не меняли, отмена одна на всё.
    pub fn edit_along<R>(&mut self, tag: u64, change: impl FnOnce(&mut Self) -> R) -> R {
        if self.along != Some((tag, self.revision)) {
            self.checkpoint();
            self.along = Some((tag, self.revision));
        }
        change(self)
    }

    /// Мышь отпустили: следующая правка — уже другая.
    pub fn end_edit(&mut self) {
        self.along = None;
    }

    /// Правка, которую можно отменить.
    pub fn edit<R>(&mut self, change: impl FnOnce(&mut Self) -> R) -> R {
        self.checkpoint();
        change(self)
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    fn restore(&mut self, snapshot: Snapshot) {
        (self.project, self.frame, self.target) = (snapshot.project, snapshot.frame, snapshot.target);
        self.accessory =
            self.accessory.filter(|id| self.project.accessory(*id).is_some()).or(self.project.accessories.first().map(|a| a.id));
        self.revision += 1;
    }

    pub fn undo(&mut self) {
        if let Some(snapshot) = self.undo.pop_back() {
            self.redo.push(self.snapshot());
            self.restore(snapshot);
        }
    }

    pub fn redo(&mut self) {
        if let Some(snapshot) = self.redo.pop() {
            self.undo.push_back(self.snapshot());
            self.restore(snapshot);
        }
    }

    pub fn load_model(&mut self, path: &Path) -> Result<Id, String> {
        let asset = Asset::load(path)?;
        Ok(self.add_model(asset))
    }

    pub fn add_model(&mut self, asset: Arc<Asset>) -> Id {
        self.edit(|s| {
            let id = s.project.add_model(asset);
            s.set_target(Target::Model(id));
            id
        })
    }

    pub fn load_accessory(&mut self, path: &Path) -> Result<Id, String> {
        let asset = Asset::load(path)?;
        Ok(self.edit(|s| {
            let id = s.project.add_accessory(asset);
            s.accessory = Some(id);
            id
        }))
    }

    pub fn remove_model(&mut self, id: Id) {
        self.edit(|s| {
            s.project.remove_model(id);
            if s.target == Target::Model(id) {
                s.set_target(Target::Stage);
            }
        });
    }

    pub fn remove_accessory(&mut self, id: Id) {
        self.edit(|s| {
            s.project.accessories.retain(|a| a.id != id);
            s.accessory = s.project.accessories.first().map(|a| a.id);
        });
    }

    pub fn model(&self) -> Option<&crate::project::Model> {
        match self.target {
            Target::Model(id) => self.project.model(id),
            Target::Stage => None,
        }
    }

    pub fn model_mut(&mut self) -> Option<&mut crate::project::Model> {
        match self.target {
            Target::Model(id) => self.project.model_mut(id),
            Target::Stage => None,
        }
    }

    /// Дорожки того, что правится, по порядку: у модели сначала показ, кости, потом морфы.
    pub fn lanes(&self) -> Vec<(Channel, &dyn Lane)> {
        self.project.lanes(self.target)
    }

    pub fn lanes_mut(&mut self) -> Vec<(Channel, &mut dyn Lane)> {
        self.project.lanes_mut(self.target)
    }

    pub fn lane(&self, channel: Channel) -> Option<&dyn Lane> {
        self.project.lane(self.target, channel)
    }
}

impl Project {
    pub fn lane(&self, target: Target, channel: Channel) -> Option<&dyn Lane> {
        let model = match target {
            Target::Model(id) => self.model(id),
            Target::Stage => None,
        };
        Some(match channel {
            Channel::Camera => &self.camera,
            Channel::Light => &self.light,
            Channel::Shadow => &self.shadow,
            Channel::Gravity => &self.gravity,
            Channel::Accessory(id) => &self.accessory(id)?.track,
            Channel::Show => &model?.show,
            Channel::Bone(b) => model?.bones.get(b)?,
            Channel::Morph(m) => model?.morphs.get(m)?,
        })
    }

    pub fn lanes(&self, target: Target) -> Vec<(Channel, &dyn Lane)> {
        let mut out: Vec<(Channel, &dyn Lane)> = Vec::new();
        match target {
            Target::Stage => {
                out.push((Channel::Camera, &self.camera));
                out.push((Channel::Light, &self.light));
                out.push((Channel::Shadow, &self.shadow));
                out.push((Channel::Gravity, &self.gravity));
                out.extend(self.accessories.iter().map(|a| (Channel::Accessory(a.id), &a.track as &dyn Lane)));
            }
            Target::Model(id) => {
                if let Some(m) = self.model(id) {
                    out.push((Channel::Show, &m.show));
                    out.extend(m.bones.iter().enumerate().map(|(i, t)| (Channel::Bone(i), t as &dyn Lane)));
                    out.extend(m.morphs.iter().enumerate().map(|(i, t)| (Channel::Morph(i), t as &dyn Lane)));
                }
            }
        }
        out
    }

    pub fn lanes_mut(&mut self, target: Target) -> Vec<(Channel, &mut dyn Lane)> {
        let mut out: Vec<(Channel, &mut dyn Lane)> = Vec::new();
        match target {
            Target::Stage => {
                out.push((Channel::Camera, &mut self.camera));
                out.push((Channel::Light, &mut self.light));
                out.push((Channel::Shadow, &mut self.shadow));
                out.push((Channel::Gravity, &mut self.gravity));
                out.extend(self.accessories.iter_mut().map(|a| (Channel::Accessory(a.id), &mut a.track as &mut dyn Lane)));
            }
            Target::Model(id) => {
                if let Some(m) = self.models.iter_mut().find(|m| m.id == id) {
                    out.push((Channel::Show, &mut m.show));
                    out.extend(m.bones.iter_mut().enumerate().map(|(i, t)| (Channel::Bone(i), t as &mut dyn Lane)));
                    out.extend(m.morphs.iter_mut().enumerate().map(|(i, t)| (Channel::Morph(i), t as &mut dyn Lane)));
                }
            }
        }
        out
    }
}
