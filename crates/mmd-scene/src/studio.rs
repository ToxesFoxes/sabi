//! Рабочий стол: проект, текущий кадр, что правится, отмена.

use std::collections::VecDeque;
use std::path::Path;
use std::sync::Arc;

use crate::asset::Asset;
use crate::edit::{Channel, Clipboard, PoseClip};
use crate::project::{Id, Project, Reading};
use crate::stage::PhysicsMode;
use crate::track::Lane;
use crate::vac::Vac;

/// Сколько правок можно отменить.
const UNDO: usize = 200;
/// Сколько из них по правилам MMD остаются у каждой модели, сколько бы ни правили другие.
const OWN_UNDO: usize = 30;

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
    /// Снято, когда с кадра ушли, не записав позу.
    left: bool,
}

/// Отменённая правка: что было до неё и что после.
struct Undone {
    before: Snapshot,
    after: Snapshot,
}

pub struct Studio {
    pub project: Project,
    pub(crate) frame: f32,
    pub target: Target,
    pub accessory: Option<Id>,
    /// Правила MMD: у камеры и у каждой модели своя отмена, а кнопки ходят по подсвеченным строкам шкалы.
    pub classic: bool,
    /// «auto» MMD: кривые у записанных ключей встают сами, а у костей ещё и у соседних с ними.
    pub smooth: bool,
    /// Кнопка «physics» MMD: нажата — в ключах костей с физикой она включена, отжата — выключена.
    pub physics_button: bool,
    /// Подсвеченные строки шкалы сцены.
    pub stage_rows: Vec<Channel>,
    /// Скопированные ключи: у сцены свои, у моделей свои.
    pub(crate) clipboards: [Option<Clipboard>; 2],
    pub pose: Option<PoseClip>,
    /// Сколько ещё морганий до двойного: счёт идёт дальше и от запуска к запуску.
    pub(crate) blink_wait: i8,
    undo: VecDeque<Snapshot>,
    redo: Vec<Undone>,
    /// Тянущаяся правка: её метка и номер правки, при котором она началась.
    along: Option<(u64, u64)>,
    /// Растёт с каждой правкой: по нему видно, сохранён ли проект.
    revision: u64,
    saved: u64,
}

impl Default for Studio {
    fn default() -> Self {
        Self {
            project: Project::default(),
            frame: 0.0,
            target: Target::Stage,
            accessory: None,
            classic: false,
            smooth: false,
            physics_button: true,
            stage_rows: vec![Channel::Camera],
            clipboards: [None, None],
            pose: None,
            blink_wait: 0,
            undo: VecDeque::new(),
            redo: Vec::new(),
            along: None,
            revision: 0,
            saved: 0,
        }
    }
}

impl Studio {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clipboard(&self) -> Option<&Clipboard> {
        self.clipboards[usize::from(self.target != Target::Stage)].as_ref()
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

    /// Номер кадра, на который ставятся ключи. Приведение само отбрасывает дробь и не уходит ниже нуля; с `max` и `floor`
    /// перед ним rustc 1.99.1 падает в сборке для выпуска.
    pub fn at(&self) -> u32 {
        self.frame as u32
    }

    /// Перейти на кадр. Незаписанные правки пропадают.
    pub fn seek(&mut self, frame: f32) {
        let kept: Option<Vec<_>> = self.holds_stage().then(|| self.project.accessories.iter().map(|a| a.now).collect());
        self.read(frame, self.reading());
        for (accessory, now) in self.project.accessories.iter_mut().zip(kept.into_iter().flatten()) {
            accessory.now = now;
        }
    }

    /// Как читаются ключи на месте: от физики MMD отпускает кость заранее только в режиме «trace».
    pub(crate) fn reading(&self) -> Reading {
        Reading { classic: self.classic, release: self.classic && self.project.settings.physics == PhysicsMode::Trace }
    }

    /// То же при проигрывании: аксессуары, как в MMD, играют всегда. `release` — отпускать ли кости от физики
    /// заранее: на ходу MMD делает это и в режиме «on/off».
    pub fn play_to(&mut self, frame: f32, release: bool) {
        self.read(frame, Reading { classic: self.classic, release: self.classic && release });
    }

    /// Поставить по ключам камеру, свет и аксессуары.
    pub fn seek_stage(&mut self, frame: f32) {
        self.project.seek_stage(frame, self.classic);
    }

    fn read(&mut self, frame: f32, reading: Reading) {
        self.frame = frame.max(0.0);
        let p = &self.project;
        let kept = self.holds_stage().then_some((p.camera_now, p.light_now, p.shadow_now, p.gravity_now));
        self.project.seek_by(self.frame, reading);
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
            self.seek_stage(self.frame);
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

    /// Отметить несохранённое изменение, которое отмена не возвращает: звук, фон, толщину контура.
    pub fn touch(&mut self) {
        self.revision += 1;
    }

    fn snapshot(&self) -> Snapshot {
        Snapshot { project: self.project.clone(), frame: self.frame, target: self.target, left: false }
    }

    /// Запомнить состояние перед правкой. Вызывается один раз на всё движение мыши.
    pub fn checkpoint(&mut self) {
        self.remember(self.snapshot());
        self.revision += 1;
    }

    fn remember(&mut self, snapshot: Snapshot) {
        let (classic, target) = (self.classic, snapshot.target);
        self.push_undo(snapshot);
        self.redo.retain(|s| classic && s.before.target != target);
    }

    fn push_undo(&mut self, snapshot: Snapshot) {
        self.undo.push_back(snapshot);
        if self.undo.len() > UNDO
            && let Some(extra) = self.extra()
        {
            self.undo.remove(extra);
        }
    }

    /// Какое состояние забыть, когда их стало слишком много.
    fn extra(&self) -> Option<usize> {
        if !self.classic {
            return Some(0);
        }
        let count = |target| self.undo.iter().filter(|s| s.target == target).count();
        self.undo.iter().position(|s| count(s.target) > OWN_UNDO)
    }

    /// Перед уходом с кадра MMD запоминает позу каждой модели, у которой есть незаписанные кости: отмена
    /// вернёт и позу, и кадр.
    pub fn leave_frame(&mut self) {
        if self.classic {
            self.poses(None).into_iter().for_each(|s| self.remember(s));
            self.along = None;
        }
    }

    /// Незаписанные позы всех моделей, кроме `except`.
    fn poses(&self, except: Option<Id>) -> Vec<Snapshot> {
        let posed = self.project.models.iter().filter(|m| Some(m.id) != except && m.now.changed.contains(&true));
        posed.map(|m| Snapshot { target: Target::Model(m.id), left: true, ..self.snapshot() }).collect()
    }

    /// Вернуться на кадр правки этой модели. MMD меняет только номер кадра, а остальную сцену оставляет на старом;
    /// здесь на кадр встаёт всё, а незаписанные позы других моделей вернёт их отмена. Их возврат при этом не пропадает.
    fn come_back(&mut self, id: Id, frame: f32) {
        if self.frame != frame {
            self.poses(Some(id)).into_iter().for_each(|s| self.push_undo(s));
            self.seek(frame);
        }
    }

    /// Изменение проекта, которое в MMD не отменяется: загрузка и удаление моделей, настройки сцены.
    pub fn change<R>(&mut self, change: impl FnOnce(&mut Self) -> R) -> R {
        if self.classic {
            self.revision += 1;
        } else {
            self.checkpoint();
        }
        change(self)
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
        !self.undo.is_empty() && (!self.classic || self.undo.iter().any(|s| s.target == self.target))
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty() && (!self.classic || self.redo.iter().any(|s| s.before.target == self.target))
    }

    fn restore(&mut self, snapshot: Snapshot) {
        if self.classic {
            return self.restore_part(snapshot);
        }
        (self.project, self.frame, self.target) = (snapshot.project, snapshot.frame, snapshot.target);
        self.accessory =
            self.accessory.filter(|id| self.project.accessory(*id).is_some()).or(self.project.accessories.first().map(|a| a.id));
        self.revision += 1;
    }

    /// Вернуть только то, что правится сейчас; выбор строк остаётся.
    fn restore_part(&mut self, snapshot: Snapshot) {
        let (old, reading) = (snapshot.project, self.reading());
        match self.target {
            Target::Model(id) => {
                // Правка ключей и уход с кадра возвращают и кадр, а правка позы — нет.
                let keys = self.project.model(id).zip(old.model(id)).is_some_and(|(now, old)| !now.same_keys(old));
                if keys || snapshot.left {
                    self.come_back(id, snapshot.frame);
                }
                if let (Some(now), Some(old)) = (self.project.model_mut(id), old.model(id)) {
                    now.put_back(old);
                    if self.frame != snapshot.frame {
                        now.seek(self.frame, reading);
                    }
                }
                self.revision += 1;
                return;
            }
            Target::Stage => {
                let p = &mut self.project;
                (p.camera, p.camera_now) = (old.camera, old.camera_now);
                (p.light, p.light_now) = (old.light, old.light_now);
                (p.shadow, p.shadow_now) = (old.shadow, old.shadow_now);
                (p.gravity, p.gravity_now) = (old.gravity, old.gravity_now);
                for a in old.accessories {
                    if let Some(now) = p.accessory_mut(a.id) {
                        *now = a;
                    }
                }
            }
        }
        if self.frame != snapshot.frame {
            self.refresh();
        }
        self.revision += 1;
    }

    /// Возврат правки модели по правилам MMD: ключи встают вместе с кадром правки, а поза берётся из них.
    /// Возвращённая поза ложится на тот кадр, где стоим.
    fn repeat_part(&mut self, id: Id, before: &Snapshot, after: &Snapshot) {
        let reading = self.reading();
        let (Some(now), Some(old), Some(new)) = (self.project.model(id), before.project.model(id), after.project.model(id)) else {
            return;
        };
        let whole = !new.same_keys(old) || before.left;
        if whole && !now.same_keys(new) {
            self.come_back(id, before.frame);
        }
        let Some(now) = self.project.model_mut(id) else { return };
        if whole {
            now.put_back(new);
            now.seek(self.frame, reading);
        } else if self.frame == before.frame {
            now.put_back(new);
        } else {
            for bone in (0..new.now.bones.len()).filter(|b| new.now.bones[*b] != old.now.bones[*b]) {
                (now.now.bones[bone], now.now.changed[bone]) = (new.now.bones[bone], new.now.changed[bone]);
            }
        }
        self.revision += 1;
    }

    /// Последнее запомненное состояние, которое сейчас можно вернуть.
    fn latest(&self, list: impl DoubleEndedIterator<Item = Target> + ExactSizeIterator) -> Option<usize> {
        list.enumerate().rev().find(|(_, t)| !self.classic || *t == self.target).map(|(i, _)| i)
    }

    pub fn undo(&mut self) {
        let last = self.latest(self.undo.iter().map(|s| s.target));
        if let Some(before) = last.and_then(|i| self.undo.remove(i)) {
            self.redo.push(Undone { before: before.clone(), after: self.snapshot() });
            self.restore(before);
        }
    }

    /// Поставить выбранные ключи на `by` кадров от тех мест, где они стояли, когда их взяли мышью.
    /// Ключи не обгоняют соседей, а ключ нулевого кадра не двигается.
    pub fn drag_selected_keys(&mut self, by: i64) {
        let Some(old) = self.undo.back().map(|s| s.project.clone()) else { return };
        match self.target {
            Target::Model(id) => {
                if let (Some(now), Some(old)) = (self.project.model_mut(id), old.model(id)) {
                    (now.bones, now.morphs, now.show) = (old.bones.clone(), old.morphs.clone(), old.show.clone());
                }
            }
            Target::Stage => {
                let p = &mut self.project;
                (p.camera, p.light, p.shadow, p.gravity) = (old.camera, old.light, old.shadow, old.gravity);
                for a in old.accessories {
                    if let Some(now) = p.accessory_mut(a.id) {
                        now.track = a.track;
                    }
                }
            }
        }
        for (_, lane) in self.lanes_mut() {
            let mut frames: Vec<(u32, bool)> = lane.frames().collect();
            if !frames.iter().any(|(_, s)| *s) {
                continue;
            }
            if by > 0 {
                frames.reverse();
            }
            let mut last: Option<i64> = None;
            let mut places = std::collections::HashMap::new();
            for (frame, selected) in frames {
                let mut to = i64::from(frame);
                if selected && frame > 0 {
                    to = match last {
                        Some(last) if by > 0 => (to + by).min(last - 1),
                        last if by < 0 => (to + by).max(last.unwrap_or(-1) + 1),
                        _ => to + by,
                    };
                }
                last = Some(to);
                places.insert(frame, to as u32);
            }
            lane.shift(&|f, _| places.get(&f).copied());
        }
        self.refresh();
    }

    pub fn redo(&mut self) {
        let last = self.latest(self.redo.iter().map(|s| s.before.target));
        let Some(Undone { before, after }) = last.map(|i| self.redo.remove(i)) else { return };
        match self.target {
            Target::Model(id) if self.classic => {
                self.repeat_part(id, &before, &after);
                self.undo.push_back(before);
            }
            _ => {
                self.undo.push_back(self.snapshot());
                self.restore(after);
            }
        }
    }

    pub fn load_model(&mut self, path: &Path) -> Result<Id, String> {
        let asset = Asset::load(path)?;
        Ok(self.add_model(asset))
    }

    pub fn add_model(&mut self, asset: Arc<Asset>) -> Id {
        self.change(|s| {
            let id = s.project.add_model(asset);
            s.set_target(Target::Model(id));
            id
        })
    }

    /// Поставить прочитанный аксессуар, с `.vac` — туда, куда он велит. Тени у нового `.x` по правилам MMD нет.
    pub fn bring_accessory(&mut self, asset: Arc<Asset>, vac: Option<&Vac>) -> Id {
        let (classic, target) = (self.classic, self.target);
        let id = self.project.add_accessory(asset);
        match vac {
            Some(vac) => self.project.place_accessory(id, vac, target, classic),
            None if classic => self.project.accessory_mut(id).into_iter().for_each(|a| {
                a.now.shadow = false;
                a.track = crate::track::Track::new(a.now);
            }),
            None => {}
        }
        id
    }

    pub fn load_accessory(&mut self, path: &Path) -> Result<Id, String> {
        let asset = Asset::load(path)?;
        Ok(self.change(|s| {
            let id = s.bring_accessory(asset, None);
            s.accessory = Some(id);
            id
        }))
    }

    pub fn remove_model(&mut self, id: Id) {
        self.change(|s| {
            s.project.remove_model(id);
            if s.target == Target::Model(id) {
                s.set_target(Target::Stage);
            }
        });
    }

    pub fn remove_accessory(&mut self, id: Id) {
        self.change(|s| {
            s.stage_rows.retain(|c| *c != Channel::Accessory(id));
            // После удаления MMD подсвечивает одну камеру, что бы ни было подсвечено до него.
            if s.classic || s.stage_rows.is_empty() {
                s.stage_rows = vec![Channel::Camera];
            }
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
