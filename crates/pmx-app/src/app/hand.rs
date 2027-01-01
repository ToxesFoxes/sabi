//! Ручная поза: сдвиг, поворот и размер каждой кости, поставленные рукой.
//!
//! Кости различаются по номеру, а не по имени: у длинных имён первые пятнадцать
//! байт, которые помнит VMD, часто совпадают. Имена нужны, только чтобы поза
//! осталась при своих костях, когда список костей меняют.

use std::collections::{HashMap, VecDeque};

use pmx_anim::BoneShift;

use super::*;

#[derive(Clone, Debug, Default)]
pub(super) struct Hand {
    names: Vec<String>,
    /// `None` — кость не трогали.
    shifts: Vec<Option<BoneShift>>,
    /// Руку к кости приложили только ради размера: движение ведёт её и дальше, а размер остаётся.
    grown: Vec<bool>,
}

/// Отметка о размере — не сама поза: шага истории она не заводит.
impl PartialEq for Hand {
    fn eq(&self, other: &Self) -> bool {
        self.names == other.names && self.shifts == other.shifts
    }
}

impl Hand {
    /// Привести позу к нынешнему списку костей.
    pub fn fit(&mut self, pmx: &Pmx) {
        if self.names.len() == pmx.bones.len() && self.names.iter().zip(&pmx.bones).all(|(have, bone)| *have == bone.name) {
            return;
        }
        // Кости с одинаковыми именами получают свои положения по порядку.
        let mut had: HashMap<String, VecDeque<(Option<BoneShift>, bool)>> = HashMap::new();
        for ((name, shift), grown) in self.names.drain(..).zip(self.shifts.drain(..)).zip(self.grown.drain(..)) {
            had.entry(name).or_default().push_back((shift, grown));
        }
        for bone in &pmx.bones {
            let (shift, grown) = had.get_mut(&bone.name).and_then(VecDeque::pop_front).unwrap_or_default();
            self.shifts.push(shift);
            self.grown.push(grown);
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
            self.grown[bone] = false;
        }
    }

    pub fn clear_all(&mut self) {
        self.shifts.fill(None);
        self.forget_grown();
    }

    pub fn is_grown(&self, bone: usize) -> bool {
        self.grown.get(bone) == Some(&true)
    }

    /// Считать кости, которым меняли только размер, тронутыми, как все остальные.
    pub fn forget_grown(&mut self) {
        self.grown.fill(false);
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
        let (hand, driven) = (self.hand.get(bone), self.driven.get(bone).copied().flatten());
        // Кость стоит так, как её поставили последней: рука, берясь за кость, забывает позу движения.
        let shift = driven.or(hand)?;
        // Размеров в движении нет: он всегда тот, что поставлен рукой.
        Some(BoneShift { scale: hand.unwrap_or(shift).scale, ..shift })
    }

    /// Поставить кость рукой.
    pub fn put(&mut self, bone: usize, shift: BoneShift) {
        self.hand.set(bone, shift);
        self.free(bone);
    }

    /// Забыть, куда кость привело движение.
    fn free(&mut self, bone: usize) {
        self.touches += 1;
        if let Some(driven) = self.driven.get_mut(bone) {
            *driven = None;
        }
    }

    /// Вернуть запомненную ручную позу. Кости, которых она не меняет, остаются там, куда их привело движение.
    pub fn put_back(&mut self, hand: Hand) {
        let before = std::mem::replace(&mut self.hand, hand);
        for bone in (0..self.driven.len()).filter(|b| before.get(*b) != self.hand.get(*b)).collect::<Vec<_>>() {
            self.free(bone);
        }
    }

    /// Движение ведёт кость. С `exclude` те, которых касалась рука, оно не трогает.
    pub fn lead(&mut self, bone: usize, shift: BoneShift, exclude: bool) {
        let held = exclude && self.hand.get(bone).is_some() && !self.hand.is_grown(bone);
        if let Some(driven) = self.driven.get_mut(bone).filter(|_| !held) {
            *driven = Some(shift);
        }
    }

    /// Сменить размер кости. Если её ещё не трогали, движение будет вести её и дальше.
    pub fn grow(&mut self, bone: usize, scale: Vec3) {
        let shift = BoneShift { scale, ..self.shift(bone).unwrap_or_default() };
        let first = self.hand.get(bone).is_none();
        self.touches += 1;
        self.hand.set(bone, shift);
        if first && let Some(grown) = self.hand.grown.get_mut(bone) {
            *grown = true;
        }
    }

    /// Вернуть кость на место, как будто её не трогали.
    pub fn let_go(&mut self, bone: usize) {
        self.hand.clear(bone);
        self.free(bone);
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

    #[test]
    fn the_last_one_to_move_a_bone_decides() {
        let at = |x: f32| BoneShift { translation: Vec3::new(x, 0.0, 0.0), ..Default::default() };
        let mut playback = Playback::new(String::new(), Motion::default(), true);
        let bones = ["a", "b"].map(|n| pmx::Bone { name: n.into(), ..Default::default() }).to_vec();
        playback.hand.fit(&Pmx { bones, ..Pmx::default() });
        playback.driven.resize(2, None);
        let x = |playback: &Playback| [0, 1].map(|b| playback.shift(b).unwrap_or_default().translation.x);

        playback.put(0, at(1.0));
        let first = playback.hand.clone();
        for (exclude, shown) in [(true, [1.0, 5.0]), (false, [5.0, 5.0])] {
            [0, 1].into_iter().for_each(|b| playback.lead(b, at(5.0), exclude));
            assert_eq!(x(&playback), shown);
        }
        playback.put(0, at(2.0));
        assert_eq!(x(&playback), [2.0, 5.0]);
        // Отмена возвращает свою кость, а чужую оставляет там, куда её привело движение.
        playback.put_back(first);
        assert_eq!(x(&playback), [1.0, 5.0]);
    }
}
