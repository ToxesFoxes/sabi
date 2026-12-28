//! Ручная поза: сдвиг, поворот и размер каждой кости, поставленные рукой.
//!
//! Кости различаются по номеру, а не по имени: у длинных имён первые пятнадцать
//! байт, которые помнит VMD, часто совпадают. Имена нужны, только чтобы поза
//! осталась при своих костях, когда список костей меняют.

use std::collections::{HashMap, VecDeque};

use pmx_anim::BoneShift;

use super::*;

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Hand {
    names: Vec<String>,
    /// `None` — кость не трогали.
    shifts: Vec<Option<BoneShift>>,
}

impl Hand {
    /// Привести позу к нынешнему списку костей.
    pub fn fit(&mut self, pmx: &Pmx) {
        if self.names.len() == pmx.bones.len() && self.names.iter().zip(&pmx.bones).all(|(have, bone)| *have == bone.name) {
            return;
        }
        // Кости с одинаковыми именами получают свои положения по порядку.
        let mut had: HashMap<String, VecDeque<Option<BoneShift>>> = HashMap::new();
        for (name, shift) in self.names.drain(..).zip(self.shifts.drain(..)) {
            had.entry(name).or_default().push_back(shift);
        }
        for bone in &pmx.bones {
            self.shifts.push(had.get_mut(&bone.name).and_then(VecDeque::pop_front).flatten());
            self.names.push(bone.name.clone());
        }
    }

    pub fn get(&self, bone: usize) -> Option<BoneShift> {
        self.shifts.get(bone).copied().flatten()
    }

    pub fn set(&mut self, bone: usize, shift: BoneShift) {
        if let Some(place) = self.shifts.get_mut(bone) {
            *place = Some(shift);
        }
    }

    pub fn clear(&mut self, bone: usize) {
        if let Some(place) = self.shifts.get_mut(bone) {
            *place = None;
        }
    }

    pub fn clear_all(&mut self) {
        self.shifts.fill(None);
    }

    pub fn shifts(&self) -> &[Option<BoneShift>] {
        &self.shifts
    }

    /// Кость стоит не там, где в модели.
    pub fn moves(&self, bone: usize) -> bool {
        self.get(bone).is_some_and(|s| !is_still(&s))
    }

    pub fn is_still(&self) -> bool {
        self.shifts.iter().flatten().all(is_still)
    }
}

/// Кость стоит как в модели.
pub(super) fn is_still(s: &BoneShift) -> bool {
    s.translation.length_squared() < 1e-12 && s.rotation.w.abs() > 1.0 - 1e-7 && s.scale == Vec3::ONE
}

impl Playback {
    /// Как кость сдвинута в ручной позе: рукой или движением, которое её ведёт.
    pub fn shift(&self, bone: usize) -> Option<BoneShift> {
        let driven = self.driven.get(bone).copied().flatten();
        if self.led { driven.or(self.hand.get(bone)) } else { self.hand.get(bone).or(driven) }
    }

    /// Сдвиг и поворот кости в показанном кадре или в ручной позе.
    pub fn sample(&self, bone: usize, name: &str) -> Option<BoneSample> {
        if self.manual {
            self.shift(bone).map(|s| BoneSample { translation: s.translation, rotation: s.rotation })
        } else {
            self.motion.bone(&motion_name(name), self.frame)
        }
    }

    /// Поза всех костей по номерам.
    pub fn shifts(&self, count: usize) -> Vec<BoneShift> {
        (0..count).map(|i| self.shift(i).unwrap_or_default()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pose_stays_with_its_bones() {
        let named = |names: &[&str]| Pmx {
            bones: names.iter().map(|n| pmx::Bone { name: (*n).to_owned(), ..Default::default() }).collect(),
            ..Pmx::default()
        };
        let mut hand = Hand::default();
        hand.fit(&named(&["a", "b", "b"]));
        hand.set(2, BoneShift { translation: Vec3::X, ..Default::default() });
        assert!(hand.get(1).is_none() && !hand.is_still());
        hand.fit(&named(&["new", "a", "b", "b"]));
        assert_eq!((hand.get(2), hand.get(3).map(|s| s.translation)), (None, Some(Vec3::X)));
        hand.fit(&named(&["a"]));
        assert!(hand.is_still());
    }
}
