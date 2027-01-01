//! Действия над ключами и нынешним положением: всё, что в MMD делают кнопки панелей и меню «edit».
//!
//! Действия сами не запоминают состояние для отмены: их оборачивают в [`Studio::edit`].

use glam::{Quat, Vec3};
use pmx_anim::Pose;

use crate::asset::Panel;
use crate::project::{
    BoneValue, CameraValue, Curve, GravityValue, Id, LINEAR, LightValue, Model, NO_BONE, Outer, PlaceValue, ShadowValue, ShowValue,
};
use crate::stage::{Found, Places};
use crate::studio::{Studio, Target};
use crate::track::{Key, Lane, Track};

/// Кость, которую рукоятка ведёт сама: выбранная подвижная, чей родитель не выбран и которую не везёт
/// предок подальше — другая такая кость или крутящаяся `turning`. MMD смотрит только на родителя,
/// и за невыбранной костью посередине такая кость сдвигалась и крутилась дважды.
fn leads(m: &Model, bone: usize, turning: Option<usize>) -> bool {
    let parent = |b: usize| usize::try_from(m.asset.pmx.bones[b].parent).ok().filter(|p| *p < m.selected.len());
    let taken = |b: usize| m.selected[b] && m.asset.is_movable(b) && !parent(b).is_some_and(|p| m.selected[p]);
    // Счёт предков ограничен: в испорченной модели родители могут ходить по кругу.
    let mut above = std::iter::successors(parent(bone), |b| parent(*b)).take(m.selected.len()).filter(|b| *b != bone);
    taken(bone) && !above.any(|b| Some(b) == turning || taken(b))
}

/// Строка шкалы.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Channel {
    Camera,
    Light,
    Shadow,
    Gravity,
    Accessory(Id),
    Show,
    Bone(usize),
    Morph(usize),
}

/// Какие строки берут кнопки «v-sel» и «range-sel».
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RangeKind {
    All,
    /// Выбранные кости.
    SelectedBones,
    AllBones,
    /// Морфы, выбранные на панелях.
    SelectedMorphs,
    AllMorphs,
    Show,
    One(Channel),
    AllAccessories,
}

#[derive(Clone, Debug, PartialEq)]
enum Value {
    Bone(String, BoneValue),
    Morph(String, f32),
    Show(ShowValue),
    Camera(CameraValue),
    Light(LightValue),
    Shadow(ShadowValue),
    Gravity(GravityValue),
    Place(Id, PlaceValue),
}

/// Скопированные ключи. Кадры отсчитываются от первого из них, кости и морфы — по именам.
#[derive(Clone, Debug, PartialEq)]
pub struct Clipboard {
    keys: Vec<(u32, Value)>,
    /// С какого кадра скопировано.
    pub from: u32,
}

/// Скопированная поза: выбранные кости с их положением.
#[derive(Clone, Debug, PartialEq)]
pub struct PoseClip {
    pub bones: Vec<(String, Vec3, Quat)>,
}

/// Имя кости с другой стороны тела.
pub fn mirrored_name(name: &str) -> String {
    name.chars()
        .map(|c| match c {
            '左' => '右',
            '右' => '左',
            other => other,
        })
        .collect()
}

fn mirror(position: Vec3, rotation: Quat) -> (Vec3, Quat) {
    (Vec3::new(-position.x, position.y, position.z), Quat::from_xyzw(rotation.x, -rotation.y, -rotation.z, rotation.w))
}

/// «auto» MMD: сгладить место кости по соседним ключам, по каждой оси отдельно. Если кость идёт через ключ
/// дальше в ту же сторону, она проходит его не замедляясь, а где поворачивает назад или стоит — плавно
/// останавливается. Поворот и ось, по которой кость с прошлого ключа не сдвинулась, прямые.
fn smooth_key(track: &mut Track<BoneValue>, frame: u32) {
    let value = |frame: Option<u32>| Some((frame?, track.get(frame?)?.value));
    let Some((_, mut here)) = value(Some(frame)) else { return };
    let (mut before, mut after) = (value(track.before(frame)), value(track.after(frame)));
    let older = before.and_then(|(f, _)| value(track.before(f)));
    // Конец кривой, которая приходит к ключу, и начало той, что из него выходит.
    let joint = |through: bool| if through { ([87, 87], [40, 40]) } else { ([64, 127], [64, 0]) };
    here.curves = [LINEAR; 4];
    if let Some((_, from)) = &mut before {
        for axis in 0..3 {
            let step = here.position[axis] - from.position[axis];
            if here.position[axis] == from.position[axis] {
                continue;
            }
            let (end, start) = joint(older.is_some_and(|(_, v)| (from.position[axis] - v.position[axis]) * step > 0.0));
            if older.is_some() {
                from.curves[axis][2..].copy_from_slice(&end);
            }
            here.curves[axis][..2].copy_from_slice(&start);
            let (end, start) = joint(after.is_some_and(|(_, v)| (v.position[axis] - here.position[axis]) * step > 0.0));
            here.curves[axis][2..].copy_from_slice(&end);
            if let Some((_, to)) = &mut after {
                to.curves[axis][..2].copy_from_slice(&start);
            }
        }
    }
    for (frame, value) in [before, Some((frame, here)), after].into_iter().flatten() {
        track.set(frame, value);
    }
}

/// Убрать ключ кости при «auto»: следующий за ним, а без него прошлый, сглаживается заново.
fn remove_smoothly(track: &mut Track<BoneValue>, frame: u32) {
    track.remove(frame);
    if let Some(next) = track.after(frame).or(track.before(frame)) {
        smooth_key(track, next);
    }
}

/// Вставить ключ кости по правилам MMD: поворот ложится на заданную ось, а место пишется только тем костям,
/// у которых оно бывает. У прочих остаётся место ключа, что здесь уже стоял.
pub(crate) fn insert_fitted(m: &mut Model, bone: usize, frame: u32, mut value: BoneValue) {
    value.rotation = m.asset.fitted(bone, value.rotation);
    if !m.asset.takes_place(bone) {
        value.position = m.bones[bone].get(frame).map_or(Vec3::ZERO, |k| k.value.position);
    }
    m.bones[bone].insert(frame, Key { value, selected: true });
}

/// Забрать с дорожки ключи от этого кадра и дальше.
fn take_tail<T: crate::track::Blend>(track: &mut Track<T>, from: u32) -> Vec<(u32, T)> {
    let tail = track.range(from, u32::MAX).map(|(f, k)| (f, k.value.clone())).collect();
    track.retain(|f, _| f < from);
    tail
}

/// Последний кадр, до которого можно растянуть движение: номера кадров в файлах MMD со знаком.
const LAST: u32 = i32::MAX as u32;

impl Studio {
    // ─────────────── выбор ключей ───────────────

    fn wanted(&self, kind: RangeKind) -> Box<dyn Fn(Channel) -> bool> {
        let selected: Vec<usize> = self.model().map(|m| m.selected_bones().collect()).unwrap_or_default();
        let rows = |m: &crate::project::Model| m.morph_rows.iter().enumerate().filter(|(_, s)| **s).map(|(i, _)| i).collect();
        let morphs: Vec<usize> = self
            .model()
            .map(|m| if self.classic { rows(m) } else { m.panel_morphs.iter().flatten().copied().collect() })
            .unwrap_or_default();
        Box::new(move |c| match kind {
            RangeKind::All => true,
            RangeKind::SelectedBones => matches!(c, Channel::Bone(b) if selected.contains(&b)),
            RangeKind::AllBones => matches!(c, Channel::Bone(_)),
            RangeKind::SelectedMorphs => matches!(c, Channel::Morph(m) if morphs.contains(&m)),
            RangeKind::AllMorphs => matches!(c, Channel::Morph(_)),
            RangeKind::Show => c == Channel::Show,
            RangeKind::One(one) => c == one,
            RangeKind::AllAccessories => matches!(c, Channel::Accessory(_)),
        })
    }

    pub fn clear_key_selection(&mut self) {
        self.lanes_mut().into_iter().for_each(|(_, lane)| lane.set_selected(false, &|_| true));
    }

    /// Как в MMD: только что записанные ключи остаются выбранными, а прежний выбор снимается.
    fn choose_new(&mut self, new: impl Fn(Channel) -> bool) {
        let at = self.at();
        self.lanes_mut().into_iter().for_each(|(c, lane)| lane.set_selected(false, &|f| f != at || !new(c)));
        self.lanes_mut().into_iter().filter(|(c, _)| new(*c)).for_each(|(_, lane)| lane.set_selected(true, &|f| f == at));
    }

    /// Выбрать ключи отрезка кадров в строках этого вида. По правилам MMD снимается только прежний выбор
    /// этих же строк, а «выбранные кости», «выбранное лицо» и отдельная строка модели лишь добавляют.
    pub fn select_range(&mut self, kind: RangeKind, from: u32, to: u32, add: bool) {
        let wanted = self.wanted(kind);
        let adds = matches!(
            kind,
            RangeKind::SelectedBones
                | RangeKind::SelectedMorphs
                | RangeKind::Show
                | RangeKind::One(Channel::Show | Channel::Bone(_) | Channel::Morph(_))
        );
        if !add && !(self.classic && adds) {
            let whole = !self.classic;
            for (_, lane) in self.lanes_mut().into_iter().filter(|(c, _)| whole || wanted(*c)) {
                lane.set_selected(false, &|_| true);
            }
        }
        for (_, lane) in self.lanes_mut().into_iter().filter(|(c, _)| wanted(*c)) {
            lane.set_selected(true, &|f| (from..=to).contains(&f));
        }
    }

    /// «v-sel» MMD: где выбран хоть один ключ, выбрать все ключи того же кадра.
    pub fn select_columns(&mut self) {
        let frames: std::collections::HashSet<u32> =
            self.lanes().iter().flat_map(|(_, lane)| lane.frames().filter(|(_, s)| *s).map(|(f, _)| f)).collect();
        self.lanes_mut().into_iter().for_each(|(_, lane)| lane.set_selected(true, &|f| frames.contains(&f)));
    }

    /// Тронули камеру, свет или аксессуар: в MMD подсвечивается их строка, если она ещё не подсвечена.
    pub fn touch_row(&mut self, row: Channel) {
        if self.classic && !self.stage_rows.contains(&row) {
            self.stage_rows = vec![row];
        }
    }

    /// Подсветить записанную строку. В MMD уже подсвеченная остаётся среди прочих.
    fn light_row(&mut self, row: Channel) {
        if self.classic {
            self.touch_row(row);
        } else {
            self.stage_rows = vec![row];
        }
    }

    /// Выбрать или снять один ключ.
    pub fn select_key(&mut self, channels: &[Channel], frame: u32, add: bool) {
        let was = channels.iter().all(|c| self.lane(*c).and_then(|l| l.has(frame)) != Some(false));
        if !add {
            self.clear_key_selection();
        }
        for (_, lane) in self.lanes_mut().into_iter().filter(|(c, _)| channels.contains(c)) {
            lane.set_selected(!(add && was), &|f| f == frame);
        }
    }

    pub fn has_selected_keys(&self) -> bool {
        self.lanes().iter().any(|(_, lane)| lane.frames().any(|(_, s)| s))
    }

    pub fn delete_selected_keys(&mut self) {
        if self.smooth
            && let Some(m) = self.model_mut()
        {
            for track in &mut m.bones {
                let gone: Vec<u32> = track.selected().map(|(f, _)| f).collect();
                gone.into_iter().for_each(|f| remove_smoothly(track, f));
            }
        }
        let was = (self.classic && self.target == Target::Stage).then(|| self.project.clone());
        self.lanes_mut().into_iter().for_each(|(_, lane)| lane.delete_selected());
        // Ключ кадра 0 не пропадает, а возвращается к исходному. Угол обзора и перспективу камеры, как и тень
        // аксессуара, MMD при этом не трогает.
        if let Some(was) = was {
            let chosen = |frame: u32, selected: bool| frame == 0 && selected;
            if let Some((_, old)) = was.camera.keys().next().filter(|(f, k)| chosen(*f, k.selected)) {
                let value = CameraValue { fov: old.value.fov, flat: old.value.flat, ..*self.project.camera.rest() };
                self.project.camera.set(0, value);
            }
            for (old, new) in was.accessories.iter().zip(&mut self.project.accessories) {
                if let Some((_, old)) = old.track.keys().next().filter(|(f, k)| chosen(*f, k.selected)) {
                    let value = PlaceValue { shadow: old.value.shadow, ..*new.track.rest() };
                    new.track.set(0, value);
                }
            }
        }
        self.refresh();
    }

    /// Взять нынешнее состояние из ключей заново: ключи под текущим кадром изменились. По правилам MMD
    /// перечитывается только то, что правится: незаписанные позы других моделей и сцена остаются.
    pub fn refresh(&mut self) {
        match self.target {
            _ if !self.classic => self.seek(self.frame),
            Target::Stage => self.seek_stage(self.frame),
            Target::Model(id) => self.reread(id),
        }
    }

    /// То же для одной модели.
    fn reread(&mut self, id: Id) {
        let (frame, reading) = (self.frame, self.reading());
        if let Some(m) = self.project.model_mut(id) {
            m.seek(frame, reading);
        }
    }

    /// То же после правки одной строки: камеру и свет MMD перечитывает по отдельности.
    fn refresh_row(&mut self, row: Option<Channel>) {
        let (p, frame) = (&mut self.project, self.frame);
        match row.filter(|_| self.classic) {
            Some(Channel::Camera) => p.camera_now = p.camera.at(frame),
            Some(Channel::Light) => p.light_now = p.light.at(frame),
            _ => self.refresh(),
        }
    }

    /// Есть ли у костей модели ключи, которые сдвинет или уберёт вставка и удаление кадра.
    pub fn has_bones_to_shift(&self) -> bool {
        let from = self.at().max(1);
        self.model().is_some_and(|m| m.bones.iter().any(|t| t.last_frame() >= from))
    }

    /// Сдвинуть выбранные ключи на столько кадров.
    pub fn shift_selected_keys(&mut self, by: i64) {
        let first = self.lanes().iter().flat_map(|(_, l)| l.frames().filter(|(_, s)| *s).map(|(f, _)| f)).min().unwrap_or(0);
        let by = by.max(-i64::from(first));
        for (_, lane) in self.lanes_mut() {
            lane.shift(&|f, selected| Some(if selected { (i64::from(f) + by) as u32 } else { f }));
        }
        self.refresh();
    }

    // ─────────────── копирование ключей ───────────────

    /// Скопировать выбранные ключи. В MMD копирование без выбранных ключей забывает скопированные прежде.
    pub fn copy_keys(&mut self) -> bool {
        let mut keys = Vec::new();
        match self.target {
            Target::Stage => {
                let p = &self.project;
                keys.extend(p.camera.selected().map(|(f, v)| (f, Value::Camera(*v))));
                keys.extend(p.light.selected().map(|(f, v)| (f, Value::Light(*v))));
                keys.extend(p.shadow.selected().map(|(f, v)| (f, Value::Shadow(*v))));
                keys.extend(p.gravity.selected().map(|(f, v)| (f, Value::Gravity(*v))));
                for a in &p.accessories {
                    keys.extend(a.track.selected().map(|(f, v)| (f, Value::Place(a.id, *v))));
                }
            }
            Target::Model(id) => {
                let Some(m) = self.project.model(id) else { return false };
                keys.extend(m.show.selected().map(|(f, v)| (f, Value::Show(v.clone()))));
                for (track, bone) in m.bones.iter().zip(&m.asset.pmx.bones) {
                    keys.extend(track.selected().map(|(f, v)| (f, Value::Bone(bone.name.clone(), *v))));
                }
                for (track, morph) in m.morphs.iter().zip(&m.asset.pmx.morphs) {
                    keys.extend(track.selected().map(|(f, v)| (f, Value::Morph(morph.name.clone(), *v))));
                }
            }
        }
        let own = usize::from(self.target != Target::Stage);
        let Some(from) = keys.iter().map(|(f, _)| *f).min() else {
            if self.classic {
                self.clipboards[own] = None;
            }
            return false;
        };
        keys.iter_mut().for_each(|(f, _)| *f -= from);
        self.clipboards[own] = Some(Clipboard { keys, from });
        true
    }

    /// Вставить ключи с текущего кадра. `reversed` меняет левую и правую стороны.
    pub fn paste_keys(&mut self, reversed: bool) {
        let at = self.at();
        self.paste_keys_at(at, reversed);
    }

    /// Есть ли что вставить другой кости или другому аксессуару.
    pub fn can_paste_onto_chosen(&self) -> bool {
        self.clipboard().is_some_and(|c| c.keys.iter().any(|(_, v)| matches!(v, Value::Bone(..) | Value::Place(..))))
    }

    /// Есть ли что вставить кнопкой «revers» MMD: она знает только кости.
    pub fn can_paste_reversed(&self) -> bool {
        self.target != Target::Stage && self.clipboard().is_some_and(|c| c.keys.iter().any(|(_, v)| matches!(v, Value::Bone(..))))
    }

    pub fn has_active_bone(&self) -> bool {
        self.model().is_some_and(|m| m.active < m.bones.len())
    }

    /// Вставить скопированные ключи костей выбранной кости, а ключи аксессуаров — выбранному аксессуару.
    pub fn paste_keys_onto_chosen(&mut self) {
        let Some(clipboard) = self.clipboard().cloned() else { return };
        // Без активной кости вставлять некуда, и прежний выбор остаётся.
        if self.classic && self.target != Target::Stage && !self.has_active_bone() {
            return;
        }
        self.clear_key_selection();
        let (at, target, accessory, classic) = (self.at(), self.target, self.accessory, self.classic);
        for (offset, value) in clipboard.keys {
            let frame = at + offset;
            match value {
                Value::Place(_, value) if target == Target::Stage => {
                    if let Some(a) = accessory.and_then(|id| self.project.accessory_mut(id)) {
                        a.track.insert(frame, Key { value, selected: true });
                    }
                }
                Value::Bone(_, value) => {
                    let Some(m) = self.model_mut().filter(|m| m.active < m.bones.len()) else { continue };
                    let bone = m.active;
                    if classic {
                        insert_fitted(m, bone, frame, value);
                    } else {
                        m.bones[bone].insert(frame, Key { value, selected: true });
                    }
                }
                _ => {}
            }
        }
        self.refresh();
    }

    pub fn paste_keys_at(&mut self, at: u32, reversed: bool) {
        let classic = self.classic;
        let bones = classic && reversed;
        if bones && !self.can_paste_reversed() {
            return;
        }
        let Some(clipboard) = self.clipboard().cloned() else { return };
        self.clear_key_selection();
        let target = self.target;
        for (offset, value) in clipboard.keys {
            let frame = at + offset;
            let p = &mut self.project;
            if target == Target::Stage {
                match value {
                    Value::Camera(value) => p.camera.insert(frame, Key { value, selected: true }),
                    Value::Light(value) => p.light.insert(frame, Key { value, selected: true }),
                    Value::Shadow(value) => p.shadow.insert(frame, Key { value, selected: true }),
                    Value::Gravity(value) => p.gravity.insert(frame, Key { value, selected: true }),
                    Value::Place(id, value) => {
                        if let Some(a) = p.accessory_mut(id) {
                            a.track.insert(frame, Key { value, selected: true });
                        }
                    }
                    _ => {}
                }
                continue;
            }
            let Some(m) = self.model_mut() else { return };
            match value {
                Value::Bone(name, mut value) => {
                    let mut bone = m.asset.bone(&name);
                    if reversed {
                        // Кости без пары MMD оставляет её отражённый ключ.
                        bone = m.asset.bone(&mirrored_name(&name)).or(bone.filter(|_| classic));
                        (value.position, value.rotation) = mirror(value.position, value.rotation);
                    }
                    let Some(bone) = bone else { continue };
                    if classic && !reversed {
                        insert_fitted(m, bone, frame, value);
                        continue;
                    }
                    // Отражённому ключу MMD пишет место у любой кости.
                    if classic {
                        value.rotation = m.asset.fitted(bone, value.rotation);
                    }
                    m.bones[bone].insert(frame, Key { value, selected: true });
                }
                // «Revers» в MMD вставляет одни кости.
                _ if bones => {}
                Value::Morph(name, value) => {
                    if let Some(morph) = m.asset.morph(&name) {
                        m.morphs[morph].insert(frame, Key { value, selected: true });
                    }
                }
                Value::Show(value) if value.ik.len() == m.asset.ik.len() && value.parents.len() == m.asset.parentable.len() => {
                    m.show.insert(frame, Key { value, selected: true });
                }
                _ => {}
            }
        }
        self.refresh();
    }

    // ─────────────── запись нынешнего состояния ───────────────

    /// Перенести в позу то, что нашла физика: [`crate::Stage::found`]. Так MMD пишет ключи костей с физикой.
    pub fn take_found(&mut self, found: &[Found]) {
        if let Some(m) = self.model_mut() {
            for f in found {
                (m.now.bones[f.bone].position, m.now.bones[f.bone].rotation) = (f.position, f.rotation);
            }
        }
    }

    /// Записать выбранные кости ключами текущего кадра. `curves` — кривые для новых ключей.
    pub fn register_bones(&mut self, curves: Option<[Curve; 4]>) {
        let (frame, smooth) = (self.at(), self.smooth);
        let physics_off = self.classic.then_some(!self.physics_button);
        let Some(m) = self.model_mut() else { return };
        for bone in 0..m.bones.len() {
            if m.selected[bone] {
                // Кость без тела признак не задаёт: в прежнем ключе он остаётся каким был, а в новом его нет.
                if let Some(off) = physics_off {
                    let kept = || m.bones[bone].get(frame).is_some_and(|k| k.value.physics_off);
                    m.now.bones[bone].physics_off = if m.asset.physical[bone] { off } else { kept() };
                }
                let mut value = m.now.bones[bone];
                value.curves = curves.unwrap_or_else(|| m.bones[bone].get(frame).map_or([LINEAR; 4], |k| k.value.curves));
                m.bones[bone].set(frame, value);
                if smooth {
                    smooth_key(&mut m.bones[bone], frame);
                }
                m.now.changed[bone] = false;
            }
        }
        let written = m.selected.clone();
        self.choose_new(|c| matches!(c, Channel::Bone(b) if written[b]));
    }

    pub fn register_morph(&mut self, morph: usize) {
        let frame = self.at();
        if let Some(m) = self.model_mut()
            && let (Some(track), Some(weight)) = (m.morphs.get_mut(morph), m.now.morphs.get(morph))
        {
            track.set(frame, *weight);
        }
        self.choose_new(|c| c == Channel::Morph(morph));
    }

    pub fn register_all_morphs(&mut self) {
        (0..self.model().map_or(0, |m| m.morphs.len())).for_each(|morph| self.register_morph(morph));
        self.choose_new(|c| matches!(c, Channel::Morph(_)));
    }

    pub fn register_show(&mut self) {
        let frame = self.at();
        if let Some(m) = self.model_mut() {
            m.show.set(frame, m.now.show.clone());
        }
        self.choose_new(|c| c == Channel::Show);
    }

    pub fn register_camera(&mut self, curves: Option<[Curve; 6]>) {
        let frame = self.at();
        let mut value = self.project.camera_now;
        // «auto» MMD у камеры не сглаживает, а выпрямляет.
        let old = self.project.camera.get(frame).filter(|_| !self.smooth);
        value.curves = curves.unwrap_or_else(|| old.map_or([LINEAR; 6], |k| k.value.curves));
        // Угол обзора в ключе MMD — целое число, а между ключами он бывает и дробным.
        if self.classic {
            value.fov = value.fov.trunc();
        }
        self.project.camera.set(frame, value);
        self.light_row(Channel::Camera);
        self.choose_new(|c| c == Channel::Camera);
    }

    pub fn register_light(&mut self) {
        self.project.light.set(self.at(), self.project.light_now);
        self.light_row(Channel::Light);
        self.choose_new(|c| c == Channel::Light);
    }

    pub fn register_shadow(&mut self) {
        self.project.shadow.set(self.at(), self.project.shadow_now);
        self.light_row(Channel::Shadow);
        self.choose_new(|c| c == Channel::Shadow);
    }

    pub fn register_gravity(&mut self) {
        self.project.gravity.set(self.at(), self.project.gravity_now);
        self.light_row(Channel::Gravity);
        self.choose_new(|c| c == Channel::Gravity);
    }

    /// Записать всё, чьи строки подсвечены на шкале сцены.
    pub fn register_rows(&mut self, curves: Option<[Curve; 6]>) {
        let rows = self.stage_rows.clone();
        let chosen = self.accessory;
        for row in &rows {
            match row {
                Channel::Camera => self.register_camera(curves),
                Channel::Light => self.register_light(),
                Channel::Shadow => self.register_shadow(),
                Channel::Gravity => self.register_gravity(),
                Channel::Accessory(id) => {
                    self.accessory = Some(*id);
                    self.register_accessory();
                }
                _ => {}
            }
        }
        self.accessory = chosen;
        self.stage_rows.clone_from(&rows);
        self.choose_new(|c| rows.contains(&c));
    }

    pub fn register_accessory(&mut self) {
        let frame = self.at();
        if let Some(a) = self.accessory.and_then(|id| self.project.accessory_mut(id)) {
            a.track.set(frame, a.now);
        }
        let own = self.accessory;
        match own {
            Some(id) => self.light_row(Channel::Accessory(id)),
            None if self.classic => {}
            None => self.stage_rows.clear(),
        }
        self.choose_new(|c| own.is_some_and(|id| c == Channel::Accessory(id)));
    }

    // ─────────────── поза ───────────────

    /// Повернуть выбранные кости. `turn` — поворот в осях сцены или, если `local`, в осях самой кости.
    pub fn turn_bones(&mut self, pose: &Pose, turn: Quat, local: bool) {
        let Some(m) = self.model_mut() else { return };
        let asset = m.asset.clone();
        for bone in 0..m.bones.len() {
            if !m.selected[bone] || !asset.bone_flag(bone, mmd_format::pmx::BoneFlags::ROTATABLE) {
                continue;
            }
            let now = &mut m.now.bones[bone];
            let mut turn = turn;
            let data = &asset.pmx.bones[bone];
            if data.flags.contains(mmd_format::pmx::BoneFlags::FIXED_AXIS) {
                // Кость с заданной осью крутится только вокруг неё.
                let axis = Vec3::from(data.fixed_axis).normalize_or(Vec3::X);
                let global = pose.global[bone].to_scale_rotation_translation().1;
                let own = if local { turn } else { global.inverse() * turn * global };
                turn = Quat::from_axis_angle(axis, 2.0 * own.xyz().dot(axis).atan2(own.w));
                now.rotation = (now.rotation * turn).normalize();
            } else if local {
                now.rotation = (now.rotation * turn).normalize();
            } else {
                // Поворот сцены переводится в оси родителя: в них хранится поворот кости.
                let base = pose.global[bone].to_scale_rotation_translation().1 * now.rotation.inverse();
                now.rotation = (base.inverse() * turn * base * now.rotation).normalize();
            }
            m.now.changed[bone] = true;
        }
    }

    /// Повернуть по правилам MMD: `axis` — ось в сцене. Крутится одна активная кость, а прочие выбранные
    /// подвижные обходят её по кругу. Дети выбранных костей едут за родителями сами.
    pub fn turn_active(&mut self, pose: &Pose, axis: Vec3, angle: f32) {
        let Some(m) = self.model_mut() else { return };
        let (asset, active) = (m.asset.clone(), m.active);
        let (Some(data), Some(global)) = (asset.pmx.bones.get(active), pose.global.get(active)) else { return };
        let now = &mut m.now.bones[active];
        let fixed =
            asset.bone_flag(active, mmd_format::pmx::BoneFlags::FIXED_AXIS) && !asset.bone_flag(active, mmd_format::pmx::BoneFlags::IK);
        let base = global.to_scale_rotation_translation().1 * now.rotation.inverse();
        let own = if fixed { Vec3::from(data.fixed_axis) } else { base.inverse() * axis };
        let turn = Quat::from_axis_angle(own.normalize_or(Vec3::X), angle);
        now.rotation = (turn * now.rotation).normalize();
        m.now.changed[active] = true;
        // Прочие идут по кругу в осях сцены, а место и поворот каждой хранятся в осях её родителя. MMD берёт вместо
        // них оси родителя активной кости, и при наклонённом корпусе кости улетают в сторону.
        let round = base * turn * base.inverse();
        let centre = global.w_axis.truncate();
        for bone in (0..m.bones.len()).filter(|b| *b != active) {
            if !leads(m, bone, Some(active)) {
                continue;
            }
            let from = pose.global[bone].w_axis.truncate() - centre;
            let now = &mut m.now.bones[bone];
            let base = pose.global[bone].to_scale_rotation_translation().1 * now.rotation.inverse();
            now.position += base.inverse() * (round * from - from);
            now.rotation = (base.inverse() * round * base * now.rotation).normalize();
            m.now.changed[bone] = true;
        }
    }

    /// Сдвинуть выбранные кости. По правилам MMD выбранный ребёнок выбранной кости едет за ней и сам не сдвигается.
    pub fn move_bones(&mut self, pose: &Pose, by: Vec3, local: bool) {
        let classic = self.classic;
        let Some(m) = self.model_mut() else { return };
        let asset = m.asset.clone();
        for bone in 0..m.bones.len() {
            let able =
                if classic { leads(m, bone, None) } else { m.selected[bone] && asset.bone_flag(bone, mmd_format::pmx::BoneFlags::MOVABLE) };
            if !able {
                continue;
            }
            let now = &mut m.now.bones[bone];
            let base = pose.global[bone].to_scale_rotation_translation().1 * now.rotation.inverse();
            now.position += if local { now.rotation * by } else { base.inverse() * by };
            m.now.changed[bone] = true;
        }
    }

    /// Вернуть выбранные кости в исходное положение.
    pub fn reset_bones(&mut self) {
        if self.classic {
            return self.reset_bones_classic();
        }
        self.change_bones(|now| (now.position, now.rotation) = (Vec3::ZERO, Quat::IDENTITY));
    }

    /// То же по правилам MMD: у первой кости остаются X и Z, а кости без родителя встают туда, куда их
    /// привела бы первая. Незаписанными считаются только те, что и правда сдвинулись. Первую MMD отметить
    /// забывает: это огрех, и он не повторён.
    fn reset_bones_classic(&mut self) {
        let Some(m) = self.model_mut() else { return };
        let asset = m.asset.clone();
        for (bone, source) in asset.pmx.bones.iter().enumerate().filter(|(b, _)| m.selected[*b]) {
            let root = m.now.bones[0];
            let to = if bone == 0 {
                (root.position.with_y(0.0), Quat::IDENTITY)
            } else if source.parent < 0 {
                let origin = Vec3::from(source.position);
                (root.rotation * origin - origin + root.position, root.rotation)
            } else {
                (Vec3::ZERO, Quat::IDENTITY)
            };
            let now = &mut m.now.bones[bone];
            if (now.position, now.rotation) != to {
                (now.position, now.rotation) = to;
                m.now.changed[bone] = true;
            }
        }
    }

    /// Изменить выбранные кости.
    pub fn change_bones(&mut self, mut change: impl FnMut(&mut BoneValue)) {
        if let Some(m) = self.model_mut() {
            for bone in 0..m.bones.len() {
                if m.selected[bone] {
                    change(&mut m.now.bones[bone]);
                    m.now.changed[bone] = true;
                }
            }
        }
    }

    /// Изменить одну активную кость: «числовой ввод» и «обнулить углы» MMD остальных выбранных не трогают.
    pub fn change_active(&mut self, change: impl FnOnce(&mut BoneValue)) {
        if let Some(m) = self.model_mut()
            && let Some(now) = m.now.bones.get_mut(m.active)
        {
            change(now);
            m.now.changed[m.active] = true;
        }
    }

    pub fn copy_pose(&mut self) -> bool {
        let Some(m) = self.model() else { return false };
        let bones: Vec<_> =
            m.selected_bones().map(|b| (m.asset.pmx.bones[b].name.clone(), m.now.bones[b].position, m.now.bones[b].rotation)).collect();
        let some = !bones.is_empty();
        self.pose = some.then_some(PoseClip { bones }).or(self.pose.take());
        some
    }

    pub fn paste_pose(&mut self, reversed: bool) {
        let Some(clip) = self.pose.clone() else { return };
        let classic = self.classic;
        if let Some(m) = self.model_mut() {
            // В MMD выбранными остаются те кости, что получили позу.
            if classic {
                m.selected.fill(false);
            }
            for (mut name, mut position, mut rotation) in clip.bones {
                if reversed {
                    name = mirrored_name(&name);
                    (position, rotation) = mirror(position, rotation);
                }
                if let Some(bone) = m.asset.bone(&name) {
                    (m.now.bones[bone].position, m.now.bones[bone].rotation) = (position, rotation);
                    m.now.changed[bone] = true;
                    if classic {
                        (m.selected[bone], m.active) = (true, bone);
                    }
                }
            }
        }
    }

    /// Подсветить морфы на шкале: в MMD это такой же выбор строк, как у костей.
    pub fn select_morphs(&mut self, morphs: &[usize], add: bool) {
        let Some(m) = self.model_mut() else { return };
        if !add {
            m.selected.fill(false);
            m.morph_rows.fill(false);
            m.show_row = false;
        }
        for morph in morphs {
            if let Some(panel) = m.asset.panels.iter().position(|p| p.contains(morph))
                && morphs.len() == 1
            {
                m.panel_morphs[panel] = Some(*morph);
            }
            m.morph_rows[*morph] = true;
        }
    }

    /// Выбор морфа в списке панели лица по правилам MMD: подсвечивается только его строка, а кости и строка показа
    /// остаются как были.
    pub fn light_morph(&mut self, morph: usize) {
        if let Some(m) = self.model_mut() {
            m.morph_rows.fill(false);
            m.morph_rows[morph] = true;
        }
    }

    /// Окно английских имён MMD выделяет на модели ту кость, которую в нём выбрали, или ни одной. Остальные строки
    /// шкалы остаются как были.
    pub fn choose_named(&mut self, bone: Option<usize>) {
        if let Some(m) = self.model_mut() {
            m.selected.fill(false);
            m.active = NO_BONE;
            if let Some(bone) = bone.filter(|b| *b < m.selected.len()) {
                (m.selected[bone], m.active) = (true, bone);
            }
        }
    }

    /// «select all» MMD: видимые кости и концы IK прибавляются к выбранным, остальное не меняется — и активная кость тоже.
    pub fn mark_visible_bones(&mut self) {
        if let Some(m) = self.model_mut() {
            for bone in 0..m.selected.len() {
                m.selected[bone] |= m.asset.bone_flag(bone, mmd_format::pmx::BoneFlags::VISIBLE) || m.asset.is_ik_end(bone);
            }
        }
    }

    pub fn select_bones(&mut self, wants: impl Fn(usize) -> bool, add: bool) {
        if let Some(m) = self.model_mut() {
            if !add {
                m.morph_rows.fill(false);
                m.show_row = false;
            }
            for bone in 0..m.selected.len() {
                m.selected[bone] = wants(bone) || (add && m.selected[bone]);
            }
            if !m.selected.get(m.active).copied().unwrap_or(false) {
                m.active = m.selected.iter().position(|s| *s).unwrap_or(m.active);
            }
        }
    }

    pub fn select_bone(&mut self, bone: usize, add: bool) {
        if let Some(m) = self.model_mut()
            && bone < m.selected.len()
        {
            if add {
                m.selected[bone] = !m.selected[bone];
            } else {
                m.selected.fill(false);
                m.morph_rows.fill(false);
                m.show_row = false;
                m.selected[bone] = true;
            }
            if m.selected[bone] {
                m.active = bone;
            }
        }
    }

    /// Щелчок MMD: `hits` — кости под указателем по порядку номеров. Берётся первая после активной, а если
    /// таких нет — первая. С Shift переключаются все сразу. Морфы на шкале остаются выбранными.
    pub fn pick_bones(&mut self, hits: &[usize], toggle: bool) {
        let Some(m) = self.model_mut() else { return };
        if toggle {
            for &bone in hits {
                m.selected[bone] = !m.selected[bone];
                if m.selected[bone] {
                    m.active = bone;
                } else if m.active == bone {
                    m.active = NO_BONE;
                }
            }
            return;
        }
        let after = hits.iter().find(|b| m.active == NO_BONE || **b > m.active);
        if let Some(&bone) = after.or(hits.first()) {
            m.selected.fill(false);
            (m.selected[bone], m.active) = (true, bone);
        }
    }

    /// Рамка MMD, пока её тянут: выбраны кости внутри, с Shift — и всё выбранное раньше.
    pub fn frame_bones(&mut self, inside: &[usize], add: bool) {
        if let Some(m) = self.model_mut() {
            for (bone, chosen) in m.selected.iter_mut().enumerate() {
                *chosen = inside.contains(&bone) || add && *chosen;
            }
        }
    }

    /// Рамку MMD отпустили: решается, какая кость теперь активная.
    pub fn end_frame(&mut self, add: bool) {
        let Some(m) = self.model_mut() else { return };
        if !m.selected.get(m.active).is_some_and(|s| *s) {
            if !add {
                m.active = NO_BONE;
            }
            if m.selected.first() == Some(&true) {
                m.active = 0;
            }
        }
        let mut chosen = m.selected.iter().enumerate().filter(|(_, s)| **s);
        if let (Some((only, _)), None) = (chosen.next(), chosen.next()) {
            m.active = only;
        }
    }

    /// Кости, которые изменены и не записаны. В MMD активной кости после этого нет, а строки морфов и показа
    /// остаются подсвеченными.
    pub fn select_unregistered(&mut self) {
        let classic = self.classic;
        let Some(m) = self.model_mut() else { return };
        let changed = m.now.changed.clone();
        if classic {
            (m.selected, m.active) = (changed, NO_BONE);
        } else {
            self.select_bones(|b| changed[b], false);
        }
    }

    /// Привязать кость так, чтобы она осталась на месте.
    pub fn attach(&mut self, bone: usize, parent: Outer, places: &Places) {
        let Some(m) = self.model_mut() else { return };
        let Some(slot) = m.asset.slot(bone) else { return };
        let mut show = m.now.show.clone();
        show.parents[slot] = parent;
        let Some((position, rotation)) = places.seat(m, &show, bone) else { return };
        m.now.show = show;
        (m.now.bones[bone].position, m.now.bones[bone].rotation) = (position, rotation);
        m.now.changed[bone] = true;
    }

    /// «OP register» MMD: назначить внешних родителей всей модели и записать их ключом показа. Сами кости не меняются.
    pub fn register_outer(&mut self, show: &ShowValue) {
        if let Some(m) = self.model_mut() {
            (m.now.show.root, m.now.show.parents) = (show.root, show.parents.clone());
        }
        self.register_show();
    }

    /// «frame register» MMD: выбрать и записать одну эту кость там, где она стояла, но относительно родителя
    /// из `show`. Самого родителя это не назначает.
    pub fn register_seat(&mut self, bone: usize, show: &ShowValue, places: &Places, curves: Option<[Curve; 4]>) {
        let Some(m) = self.model_mut() else { return };
        let Some((position, rotation)) = places.seat(m, show, bone) else { return };
        (m.now.bones[bone].position, m.now.bones[bone].rotation) = (position, rotation);
        m.selected = (0..m.bones.len()).map(|b| b == bone).collect();
        self.register_bones(curves);
    }

    // ─────────────── кривые ───────────────

    /// Кадр ключа, чью кривую показывает панель: отрезок, на котором стоит текущий кадр.
    pub fn curve_frame(&self, channel: Channel) -> Option<u32> {
        let lane = self.lane(channel)?;
        let frame = self.at();
        let key = if lane.has(frame).is_some() { Some(frame) } else { lane.next(frame) };
        key.filter(|f| *f > 0)
    }

    /// Кривые активной кости или камеры на текущем отрезке.
    pub fn curves(&self) -> Option<Vec<Curve>> {
        match self.target {
            Target::Stage => self.curve_frame(Channel::Camera).and_then(|f| self.project.camera.get(f)).map(|k| k.value.curves.to_vec()),
            Target::Model(_) => {
                let m = self.model()?;
                let frame = self.curve_frame(Channel::Bone(m.active))?;
                m.bones[m.active].get(frame).map(|k| k.value.curves.to_vec())
            }
        }
    }

    /// Задать кривые: у выбранных костей (или камеры) на текущем отрезке. `None` в списке — не менять.
    pub fn set_curves(&mut self, curves: &[Option<Curve>]) {
        let apply = |own: &mut [Curve]| own.iter_mut().zip(curves).for_each(|(own, new)| *own = new.unwrap_or(*own));
        if self.target == Target::Stage {
            if let Some(frame) = self.curve_frame(Channel::Camera) {
                self.project.camera.each(|f, _| f == frame, |k| apply(&mut k.value.curves));
            }
            return;
        }
        let bones: Vec<usize> = self.model().map(|m| m.selected_bones().collect()).unwrap_or_default();
        for bone in bones {
            let frame = self.curve_frame(Channel::Bone(bone));
            if let (Some(frame), Some(m)) = (frame, self.model_mut()) {
                m.bones[bone].each(|f, _| f == frame, |k| apply(&mut k.value.curves));
            }
        }
    }

    /// Кривые выбранных на шкале ключей: камеры или костей модели.
    pub fn selected_curves(&self) -> Vec<Vec<Curve>> {
        match self.model() {
            Some(m) => m.bones.iter().flat_map(|t| t.selected()).map(|(_, k)| k.curves.to_vec()).collect(),
            None => self.project.camera.selected().map(|(_, k)| k.curves.to_vec()).collect(),
        }
    }

    /// Задать кривые выбранным на шкале ключам. `None` в списке — не менять.
    pub fn set_selected_curves(&mut self, curves: &[Option<Curve>]) {
        let apply = |own: &mut [Curve]| own.iter_mut().zip(curves).for_each(|(own, new)| *own = new.unwrap_or(*own));
        if self.target == Target::Stage {
            self.project.camera.each(|_, k| k.selected, |k| apply(&mut k.value.curves));
        } else if let Some(m) = self.model_mut() {
            for track in &mut m.bones {
                track.each(|_, k| k.selected, |k| apply(&mut k.value.curves));
            }
        }
    }

    // ─────────────── меню «edit» ───────────────

    /// Вставить (`by` = 1) или убрать (`by` = −1) кадр у этих строк.
    pub fn shift_frames(&mut self, kind: RangeKind, by: i32) {
        let (at, wanted) = (self.at(), self.wanted(kind));
        // Кости, у которых ключ кадра 1 ложится на нулевой: при «auto» сглаживается ключ за ними.
        let mut landed = Vec::new();
        if self.smooth
            && by < 0
            && let Some(m) = self.model_mut()
        {
            for (bone, track) in m.bones.iter_mut().enumerate().filter(|(b, _)| wanted(Channel::Bone(*b))) {
                if at == 0 && track.get(1).is_some() {
                    landed.push(bone);
                } else if at > 0 && track.get(at).is_some() {
                    remove_smoothly(track, at);
                }
            }
        }
        for (_, lane) in self.lanes_mut().into_iter().filter(|(c, _)| wanted(*c)) {
            lane.shift(&|f, _| {
                if by > 0 {
                    Some(if f >= at.max(1) { f + 1 } else { f })
                } else if f == at && f > 0 {
                    None
                } else {
                    Some(if f > at { f - 1 } else { f })
                }
            });
        }
        if let Some(m) = self.model_mut() {
            for bone in landed {
                let track = &mut m.bones[bone];
                smooth_key(track, track.after(0).unwrap_or(0));
            }
        }
        self.refresh_row(if let RangeKind::One(row) = kind { Some(row) } else { None });
    }

    /// Растянуть отрезок кадров в `factor` раз; ключи после него сдвигаются.
    pub fn stretch(&mut self, from: u32, to: u32, factor: f32, bones: bool, morphs: bool, show: bool) {
        // Как MMD: множитель, от которого весь отрезок сошёлся бы в точку, пропускается.
        if to <= from || !factor.is_finite() || factor < 1e-5 {
            return;
        }
        if self.classic && self.target != Target::Stage {
            return self.stretch_classic(from, to, factor, [bones, morphs, show]);
        }
        let new_end = from.saturating_add(((to - from) as f32 * factor).round() as u32).min(LAST);
        let wanted = |c: Channel| match c {
            Channel::Morph(_) | Channel::Light => morphs,
            Channel::Show | Channel::Shadow | Channel::Gravity | Channel::Accessory(_) => show,
            Channel::Bone(_) | Channel::Camera => bones,
        };
        for (_, lane) in self.lanes_mut().into_iter().filter(|(c, _)| wanted(*c)) {
            lane.shift(&|f, _| {
                Some(match f {
                    f if f <= from => f,
                    f if f <= to => from.saturating_add(((f - from) as f32 * factor).round() as u32).min(LAST),
                    f => (f - to).saturating_add(new_end).min(LAST),
                })
            });
        }
        self.refresh();
    }

    /// То же по правилам MMD: дробная часть кадра отбрасывается, а ключи вставляются заново и остаются
    /// выбранными. Кости, лицо и «показ» идут по очереди, и каждый снимает выбор с остальных.
    fn stretch_classic(&mut self, from: u32, to: u32, factor: f32, [bones, morphs, show]: [bool; 3]) {
        if factor == 1.0 {
            return;
        }
        let smooth = self.smooth;
        let cut = |frames: u32| from.saturating_add((frames as f32 * factor) as u32);
        let place = |f: u32| if f > to { cut(to - from).saturating_add(f - to) } else { cut(f - from) }.min(LAST);
        if bones {
            self.choose_from(from, |c| matches!(c, Channel::Bone(_)));
            let Some(m) = self.model_mut() else { return };
            for bone in 0..m.bones.len() {
                let track = &mut m.bones[bone];
                let tail: Vec<(u32, BoneValue)> = track.range(from, u32::MAX).map(|(f, k)| (f, k.value)).collect();
                if smooth {
                    tail.iter().for_each(|(f, _)| remove_smoothly(track, *f));
                } else {
                    track.retain(|f, _| f < from);
                }
                tail.into_iter().for_each(|(f, value)| insert_fitted(m, bone, place(f), value));
            }
        }
        if morphs {
            self.choose_from(from, |c| matches!(c, Channel::Morph(_)));
            let Some(m) = self.model_mut() else { return };
            for track in &mut m.morphs {
                for (f, value) in take_tail(track, from) {
                    track.insert(place(f), Key { value, selected: true });
                }
            }
        }
        if show {
            // Ключ кадра 0 у «показа» стоит на месте.
            self.choose_from(from.max(1), |c| c == Channel::Show);
            let Some(m) = self.model_mut() else { return };
            for (f, value) in take_tail(&mut m.show, from.max(1)) {
                m.show.insert(place(f), Key { value, selected: true });
            }
        }
        self.refresh();
    }

    /// Выбрать в своих строках ключи от этого кадра; если они есть, выбор прочих строк снимается.
    fn choose_from(&mut self, from: u32, own: impl Fn(Channel) -> bool) {
        let some = self.lanes().iter().any(|(c, lane)| own(*c) && lane.last() >= from);
        for (c, lane) in self.lanes_mut() {
            if own(c) {
                lane.set_selected(false, &|f| f < from);
                lane.set_selected(true, &|f| f >= from);
            } else if some {
                lane.set_selected(false, &|_| true);
            }
        }
    }

    /// Умножить и сдвинуть место и углы выбранных ключей костей; углы в градусах, как в окне MMD.
    pub fn scale_bone_keys(&mut self, place: [(f32, f32); 3], angle: [(f32, f32); 3]) {
        let Some(m) = self.model_mut() else { return };
        for track in &mut m.bones {
            track.each(
                |_, k| k.selected,
                |k| {
                    let v = &mut k.value;
                    v.position = Vec3::from_array(std::array::from_fn(|i| v.position[i] * place[i].0 + place[i].1));
                    let now = crate::rotation_to_angles(v.rotation);
                    v.rotation = crate::angles_to_rotation(std::array::from_fn(|i| now[i] * angle[i].0 + angle[i].1));
                },
            );
        }
        self.refresh();
    }

    /// То же для камеры: место, углы (градусы, X с обратным знаком), расстояние, угол обзора.
    pub fn scale_camera_keys(&mut self, place: [(f32, f32); 3], angle: [(f32, f32); 3], distance: (f32, f32), fov: (f32, f32)) {
        let classic = self.classic;
        self.project.camera.each(
            |_, k| k.selected,
            |k| {
                let v = &mut k.value;
                v.target = Vec3::from_array(std::array::from_fn(|i| v.target[i] * place[i].0 + place[i].1));
                let mut now = v.angles();
                (0..3).for_each(|i| now[i] = now[i] * angle[i].0 + angle[i].1);
                v.set_angles(now);
                v.distance = v.distance * distance.0 - distance.1;
                let wide = v.fov * fov.0 + fov.1;
                if !classic {
                    v.fov = wide.clamp(1.0, 125.0);
                } else if fov != (1.0, 0.0) {
                    // Угол обзора в ключах MMD целый, и пределов ему здесь не ставят.
                    v.fov = wide as i32 as f32;
                }
            },
        );
        self.refresh_row(Some(Channel::Camera));
    }

    pub fn scale_morph_keys(&mut self, by: f32, plus: f32) {
        if let Some(m) = self.model_mut() {
            m.morphs.iter_mut().for_each(|t| t.each(|_, k| k.selected, |k| k.value = k.value * by + plus));
        }
        self.refresh();
    }

    /// Прибавить сдвиг к выбранным ключам кости «センター», а по правилам MMD — каждой кости без родителя.
    pub fn bias_center(&mut self, by: Vec3) {
        let classic = self.classic;
        if let Some(m) = self.model_mut() {
            let asset = m.asset.clone();
            let centre = asset.bone("センター");
            for (bone, track) in m.bones.iter_mut().enumerate() {
                if if classic { asset.pmx.bones[bone].parent < 0 } else { centre == Some(bone) } {
                    track.each(|_, k| k.selected, |k| k.value.position += by);
                }
            }
        }
        self.refresh();
    }

    /// Убрать ключи, без которых движение не изменится: такие же, как оба соседа.
    pub fn delete_unused_keys(&mut self) -> usize {
        if self.classic {
            return self.delete_unused_classic();
        }
        fn unused<T: crate::track::Blend>(track: &mut crate::track::Track<T>, same: impl Fn(&T, &T) -> bool) -> usize {
            let keys: Vec<(u32, T)> = track.keys().map(|(f, k)| (f, k.value.clone())).collect();
            let gone: Vec<u32> = (1..keys.len())
                .filter(|&i| same(&keys[i - 1].1, &keys[i].1) && keys.get(i + 1).is_none_or(|next| same(&keys[i].1, &next.1)))
                .map(|i| keys[i].0)
                .collect();
            track.retain(|f, _| !gone.contains(&f));
            gone.len()
        }
        let removed = match self.model_mut() {
            Some(m) => {
                let bones: usize = m
                    .bones
                    .iter_mut()
                    .map(|t| unused(t, |a, b| (a.position, a.rotation, a.physics_off) == (b.position, b.rotation, b.physics_off)))
                    .sum();
                bones + m.morphs.iter_mut().map(|t| unused(t, |a, b| a == b)).sum::<usize>() + unused(&mut m.show, |a, b| a == b)
            }
            None => 0,
        };
        self.refresh();
        removed
    }

    /// То же по правилам MMD: последний ключ строки остаётся всегда, концы IK и скрытые кости не трогаются,
    /// а прежний выбор снимается. Сам MMD не смотрит на признак физики и стирает ключи, которые её переключают.
    fn delete_unused_classic(&mut self) -> usize {
        fn mark<T: crate::track::Blend>(track: &mut Track<T>, same: impl Fn(&T, &T) -> bool) -> usize {
            let keys: Vec<(u32, T)> = track.keys().map(|(f, k)| (f, k.value.clone())).collect();
            let spare = |w: &&[(u32, T)]| same(&w[0].1, &w[1].1) && same(&w[1].1, &w[2].1);
            let gone: std::collections::HashSet<u32> = keys.windows(3).filter(spare).map(|w| w[1].0).collect();
            track.select(true, |f| gone.contains(&f));
            gone.len()
        }
        self.clear_key_selection();
        let Some(m) = self.model_mut() else { return 0 };
        let asset = m.asset.clone();
        let bones = m.bones.iter_mut().enumerate().filter(|(b, _)| !asset.is_passed_over(*b));
        let mut gone: usize =
            bones.map(|(_, t)| mark(t, |a, b| (a.position, a.rotation, a.physics_off) == (b.position, b.rotation, b.physics_off))).sum();
        gone += m.morphs.iter_mut().map(|t| mark(t, |a, b| a == b)).sum::<usize>();
        gone += mark(&mut m.show, |a, b| a == b);
        self.delete_selected_keys();
        gone
    }

    // ─────────────── меню «facial expression» ───────────────

    pub fn delete_panel_keys(&mut self, panel: Panel) {
        if let Some(m) = self.model_mut() {
            for morph in m.asset.clone().panels[panel as usize].iter() {
                m.morphs[*morph].retain(|_, _| false);
            }
        }
        self.refresh();
    }

    /// Сдвинуть ключи морфов панели. По правилам MMD ключ, которому досталось место у нуля или раньше, пропадает.
    pub fn shift_panel_keys(&mut self, panel: Panel, by: i32) {
        let classic = self.classic;
        let place = |f: u32| match i64::from(f) + i64::from(by) {
            _ if f == 0 => Some(0),
            to if to <= 0 && classic => None,
            to => Some(to.max(0) as u32),
        };
        if let Some(m) = self.model_mut() {
            for morph in m.asset.clone().panels[panel as usize].iter() {
                m.morphs[*morph].move_keys(|f, _| place(f));
            }
        }
        self.refresh();
    }

    /// Поставить моргания в случайных местах отрезка: закрыть и открыть глаза за шесть кадров.
    /// Возвращает, сколько раз модель моргнёт; `None` — моргать ей нечем.
    pub fn random_blinks(&mut self, from: u32, to: u32, mut seed: u32) -> Option<usize> {
        let m = self.model_mut()?;
        let morph = m.asset.morph("まばたき")?;
        let mut count = 0;
        let mut next = |low: u32, high: u32| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            low + (seed >> 8) % (high - low)
        };
        let mut frame = from + next(0, 60);
        while frame + 6 <= to {
            for (offset, weight) in [(0, 0.0), (2, 1.0), (4, 1.0), (6, 0.0)] {
                m.morphs[morph].set(frame + offset, weight);
            }
            frame += 6 + next(30, 180);
            count += 1;
        }
        self.refresh();
        Some(count)
    }

    /// То же, как в MMD: промежуток — случайные 51–230 кадров, а не чаще чем через три моргания модель
    /// моргает дважды подряд. Последнее моргание может выйти за конец отрезка. Новые ключи прибавляются к выбранным.
    pub fn classic_blinks(&mut self, from: u32, to: u32, mut seed: u32) -> Option<usize> {
        let mut wait = self.blink_wait;
        let m = self.model_mut()?;
        let morph = m.asset.morph("まばたき")?;
        let (mut frame, mut count) = (from, 0);
        while frame < to {
            seed = seed.wrapping_mul(214_013).wrapping_add(2_531_011);
            let gap = (seed >> 16 & 0x7FFF) * 230 / 0x7FFF;
            if gap < 90 && wait <= 0 {
                (frame, wait) = (frame.saturating_add(7), 3);
            } else if gap > 50 {
                (frame, wait) = (frame.saturating_add(gap), wait.wrapping_sub(1));
            } else {
                continue;
            }
            for (offset, weight) in [(0, 0.0), (2, 1.0), (3, 1.0), (6, 0.0)] {
                m.morphs[morph].set_chosen(frame.saturating_add(offset), weight);
            }
            count += 1;
        }
        self.blink_wait = wait;
        self.refresh();
        Some(count)
    }

    pub fn reset_morphs(&mut self) {
        if let Some(m) = self.model_mut() {
            m.now.morphs.fill(0.0);
        }
    }

    // ─────────────── меню «physical operation» ───────────────

    pub fn select_physical_bones(&mut self) {
        let physical = self.model().map(|m| m.asset.physical.clone()).unwrap_or_default();
        self.select_bones(|b| physical[b], false);
        // В MMD активной становится последняя из них.
        if self.classic
            && let Some(last) = physical.iter().rposition(|p| *p)
            && let Some(m) = self.model_mut()
        {
            m.active = last;
        }
    }

    /// Выбрать ключи, на которых физика костей включена.
    pub fn select_physics_keys(&mut self) {
        self.clear_key_selection();
        if let Some(m) = self.model_mut() {
            for (track, _) in m.bones.iter_mut().zip(&m.asset.physical).filter(|(_, p)| **p) {
                track.each(|_, k| !k.value.physics_off, |k| k.selected = true);
            }
        }
    }

    pub fn set_physics_of_selected_keys(&mut self, on: bool) {
        if let Some(m) = self.model_mut() {
            for (track, _) in m.bones.iter_mut().zip(&m.asset.physical).filter(|(_, p)| **p) {
                track.each(|_, k| k.selected, |k| k.value.physics_off = !on);
            }
        }
        self.refresh();
    }

    // ─────────────── переходы ───────────────

    /// Строки, по ключам которых ходят кнопки «.<» и «>.»: выбранные кости или камера.
    fn walk_lanes(&self) -> Vec<&dyn Lane> {
        if self.classic {
            let chosen = |c: Channel| match (c, self.model()) {
                (Channel::Bone(b), Some(m)) => m.selected[b],
                (Channel::Morph(i), Some(m)) => m.morph_rows[i],
                (Channel::Show, Some(m)) => m.show_row,
                _ => self.stage_rows.contains(&c),
            };
            return self.lanes().into_iter().filter(|(c, _)| chosen(*c)).map(|(_, l)| l).collect();
        }
        let wanted = self.wanted(match self.target {
            Target::Stage => RangeKind::One(Channel::Camera),
            Target::Model(_) => RangeKind::SelectedBones,
        });
        self.lanes().into_iter().filter(|(c, _)| wanted(*c)).map(|(_, l)| l).collect()
    }

    pub fn previous_key(&self) -> Option<u32> {
        let frame = self.at();
        self.walk_lanes().iter().filter_map(|l| l.previous(frame)).max()
    }

    pub fn next_key(&self) -> Option<u32> {
        let frame = self.at();
        self.walk_lanes().iter().filter_map(|l| l.next(frame)).min()
    }
}

impl CameraValue {
    /// Углы, как их показывает панель: градусы, X с обратным знаком.
    /// Три числа места, как их показывает MMD: у следящей камеры третье — расстояние до кости.
    pub fn place(&self) -> [f32; 3] {
        [self.target.x, self.target.y, if self.follow.is_some() { -self.distance } else { self.target.z }]
    }

    pub fn set_place(&mut self, [x, y, z]: [f32; 3]) {
        if self.follow.is_some() {
            (self.target, self.distance) = (Vec3::new(x, y, 0.0), -z);
        } else {
            self.target = Vec3::new(x, y, z);
        }
    }

    /// Место, как оно лежит в файлах: третье число следящей камеры повторяет расстояние.
    pub(crate) fn stored(&self) -> [f32; 3] {
        [self.target.x, self.target.y, if self.follow.is_some() { self.distance } else { self.target.z }]
    }

    /// Сдвинуть камеру вправо и вверх в её собственных осях.
    pub fn pan(&mut self, right: f32, up: f32) {
        let by = Vec3::new(right, up, 0.0);
        self.target += if self.follow.is_some() { by } else { self.turn() * by };
    }

    pub fn angles(&self) -> [f32; 3] {
        let r = self.rotation;
        [-r.x, r.y, r.z].map(|v| v.to_degrees() + 0.0)
    }

    pub fn set_angles(&mut self, degrees: [f32; 3]) {
        let [x, y, z] = degrees.map(f32::to_radians);
        self.rotation = Vec3::new(-x, y, z);
    }

    /// Поворот камеры в сцене.
    pub fn turn(&self) -> Quat {
        let r = self.rotation;
        Quat::from_rotation_y(-r.y) * Quat::from_rotation_x(-r.x) * Quat::from_rotation_z(-r.z)
    }

    pub fn set_turn(&mut self, turn: Quat) {
        let (y, x, z) = turn.to_euler(glam::EulerRot::YXZ);
        self.rotation = -Vec3::new(x, y, z);
    }
}
