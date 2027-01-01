//! Четыре места «кость, вес» вершины, как их хранил PMX Editor.
//!
//! В файле у BDEF1 одно место, у BDEF2 и SDEF — два. Старый редактор держал в памяти все четыре
//! и точки SDEF у любой вершины: сменив вид привязки и вернув его, получали прежние кости и веса.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};

use mmd_format::pmx::{NONE, Pmx, Skinning, Vec3};

/// Вид привязки, в порядке номеров PMX.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Deform {
    Bdef1,
    Bdef2,
    Bdef4,
    Sdef,
    Qdef,
}

impl Deform {
    pub const ALL: [Deform; 5] = [Deform::Bdef1, Deform::Bdef2, Deform::Bdef4, Deform::Sdef, Deform::Qdef];

    /// Сколько мест попадает в файл.
    pub fn count(self) -> usize {
        match self {
            Deform::Bdef1 => 1,
            Deform::Bdef2 | Deform::Sdef => 2,
            Deform::Bdef4 | Deform::Qdef => 4,
        }
    }
}

/// Привязка вершины вместе с тем, что её вид не использует.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Places {
    pub deform: Deform,
    pub bones: [i32; 4],
    pub weights: [f32; 4],
    /// Точки SDEF: C, R0 и R1.
    pub points: [Vec3; 3],
}

impl From<&Skinning> for Places {
    fn from(skinning: &Skinning) -> Self {
        let (bones, weights, _) = skinning.influences();
        let (deform, points) = match *skinning {
            Skinning::Bdef1 { .. } => (Deform::Bdef1, [[0.0; 3]; 3]),
            Skinning::Bdef2 { .. } => (Deform::Bdef2, [[0.0; 3]; 3]),
            Skinning::Bdef4 { .. } => (Deform::Bdef4, [[0.0; 3]; 3]),
            Skinning::Sdef { c, r0, r1, .. } => (Deform::Sdef, [c, r0, r1]),
            Skinning::Qdef { .. } => (Deform::Qdef, [[0.0; 3]; 3]),
        };
        Self { deform, bones, weights, points }
    }
}

impl Places {
    /// То, что попадёт в модель.
    pub fn skinning(&self) -> Skinning {
        let Places { deform, bones, weights, points: [c, r0, r1] } = *self;
        let (pair, weight) = ([bones[0], bones[1]], weights[0]);
        match deform {
            Deform::Bdef1 => Skinning::Bdef1 { bone: bones[0] },
            Deform::Bdef2 => Skinning::Bdef2 { bones: pair, weight },
            Deform::Bdef4 => Skinning::Bdef4 { bones, weights },
            Deform::Sdef => Skinning::Sdef { bones: pair, weight, c, r0, r1 },
            Deform::Qdef => Skinning::Qdef { bones, weights },
        }
    }

    /// Второй вес из двух — то, чего первому не хватает до единицы.
    pub fn complete(&mut self) {
        if self.deform.count() == 2 {
            self.weights[1] = 1.0 - self.weights[0];
        }
    }

    /// Кнопка «Нормализ.» старого редактора: места по убыванию веса (у SDEF — по номеру кости),
    /// вид — по числу ненулевых весов. Повторы одной кости не складываются. Без `sum` веса BDEF4
    /// и QDEF к единице не приводятся.
    pub fn normalize(&mut self, sum: bool) {
        for (bone, weight) in self.bones.iter().zip(&mut self.weights) {
            if *bone < 0 || !weight.is_finite() {
                *weight = 0.0;
            }
        }
        if self.deform != Deform::Sdef {
            self.sort();
        } else if self.bones[0] > self.bones[1] {
            self.bones.swap(0, 1);
            self.weights.swap(0, 1);
            self.points.swap(1, 2);
        }
        self.choose();
        match self.deform {
            Deform::Sdef => {
                self.bones[2..].fill(NONE);
                self.weights[2..].fill(0.0);
            }
            // У бывшей SDEF весь вес мог остаться на второй кости: старый редактор её терял.
            Deform::Bdef1 => self.sort(),
            _ => {}
        }
        let total: f32 = self.weights.iter().sum();
        if (sum || self.deform.count() < 4) && total != 0.0 && total != 1.0 {
            self.weights.iter_mut().for_each(|w| *w /= total);
        }
        for bone in &mut self.bones[..self.deform.count()] {
            *bone = (*bone).max(0);
        }
        self.choose();
    }

    /// Положить вес кости так, как это делает кисть старого редактора: она знает только два первых
    /// места. Новая кость садится на свободное или на слабое, второе получает остаток до единицы.
    pub fn lay(&mut self, bone: i32, new: impl Fn(f32) -> f32) {
        let at = match self.bones[..2].iter().position(|b| *b == bone) {
            Some(at) => at,
            None if self.bones[0] < 0 => 0,
            None if self.bones[1] < 0 => 1,
            None => usize::from(self.weights[0] >= self.weights[1]),
        };
        let weight = new(self.weights[at]).clamp(0.0, 1.0);
        (self.bones[at], self.weights[at]) = (bone, weight);
        if self.bones[1 - at] >= 0 {
            self.weights[1 - at] = 1.0 - weight;
        }
    }

    /// Веса между весами двух вершин; остаются `most` самых сильных костей.
    pub fn between(a: &Self, b: &Self, t: f32, most: usize) -> Self {
        let mut list: Vec<(i32, f32)> = Vec::new();
        for (own, share) in [(a, 1.0 - t), (b, t)] {
            for (bone, weight) in own.bones.iter().zip(own.weights) {
                match list.iter_mut().find(|w| w.0 == *bone) {
                    Some(own) => own.1 += weight * share,
                    None => list.push((*bone, weight * share)),
                }
            }
        }
        list.retain(|w| w.0 >= 0 && w.1 > 0.0);
        list.sort_by(|a, b| b.1.total_cmp(&a.1));
        let mut made = Self { deform: Deform::Bdef2, bones: [NONE; 4], weights: [0.0; 4], points: [[0.0; 3]; 3] };
        for (k, (bone, weight)) in list.into_iter().take(most.min(4)).enumerate() {
            (made.bones[k], made.weights[k]) = (bone, weight);
        }
        made
    }

    /// Закончить мазок кисти: вид выбирается по числу весов, у двух и больше костей — и кватернионный.
    /// Веса BDEF4 и QDEF остаются как есть, какой бы ни вышла их сумма.
    /// Кость, оставшаяся без веса, своё место сохраняет.
    pub fn settle(&mut self, qdef: bool) {
        self.deform = if qdef { Deform::Qdef } else { Deform::Bdef2 };
        self.normalize(false);
        self.complete();
    }

    /// Пункт «BDEF»: места по убыванию веса (у бывшей SDEF — по номеру кости), вид — по числу весов.
    /// Веса трёх и больше костей остаются как есть.
    pub fn plain(&mut self) {
        let spherical = self.deform == Deform::Sdef;
        if !spherical {
            self.deform = Deform::Bdef4;
        }
        self.normalize(false);
        if self.deform == Deform::Sdef {
            self.deform = Deform::Bdef2;
            self.choose();
        }
    }

    /// Пункт «QDEF»: места по убыванию веса, веса как есть. Вершина с одним весом получает BDEF1:
    /// двойной кватернион ей ни к чему. То же с вершиной, чей вес был только у несуществующей кости.
    pub fn quaternion(&mut self) {
        self.deform = Deform::Qdef;
        self.normalize(false);
        if self.weights == [0.0; 4] {
            self.deform = Deform::Bdef1;
        }
    }

    /// Распылить вес: до конца прохода места не переставляются и вид не меняется, иначе следующая
    /// порция легла бы на другие два места. Точки SDEF чужой кости не подходят.
    pub fn puff(&mut self, bone: i32, more: f32) {
        let own = self.bones[..2].contains(&bone);
        self.lay(bone, |weight| weight + more);
        match self.deform {
            Deform::Bdef1 => self.deform = Deform::Bdef2,
            Deform::Sdef if !own => self.deform = Deform::Bdef2,
            _ => {}
        }
    }

    /// Закончить распыление. SDEF с прежними костями остаётся SDEF.
    pub fn settle_puffs(&mut self, qdef: bool) {
        if self.deform != Deform::Sdef {
            return self.settle(qdef);
        }
        self.normalize(false);
        self.complete();
    }

    fn sort(&mut self) {
        let mut order = [0, 1, 2, 3];
        order.sort_by(|a: &usize, b| self.weights[*b].abs().total_cmp(&self.weights[*a].abs()));
        (self.bones, self.weights) = (order.map(|i| self.bones[i]), order.map(|i| self.weights[i]));
    }

    fn choose(&mut self) {
        let used = self.weights.iter().filter(|w| **w != 0.0).count();
        self.deform = match (self.deform, used) {
            (own @ (Deform::Sdef | Deform::Qdef), 0 | 2..) => own,
            (_, 0 | 1) => Deform::Bdef1,
            (_, 2) => Deform::Bdef2,
            _ => Deform::Bdef4,
        };
    }
}

/// Сколько прежних состояний вершины помнится: к ним возвращает отмена.
const STATES: usize = 8;

/// Места, которых в модели нет: помнятся, пока вершину не поправили иначе и пока у вершин и
/// костей прежние номера.
#[derive(Default)]
pub struct Kept {
    of: HashMap<usize, Vec<(Skinning, Places)>>,
    revision: Option<u64>,
    numbers: u64,
}

impl Kept {
    /// Забыть всё, если вершины или кости стали другими. `revision` — состояние документа.
    pub fn refresh(&mut self, revision: u64, pmx: &Pmx) {
        if self.revision.replace(revision) == Some(revision) {
            return;
        }
        let mut hash = DefaultHasher::new();
        pmx.vertices.len().hash(&mut hash);
        pmx.bones.iter().for_each(|b| b.name.hash(&mut hash));
        let numbers = hash.finish();
        if std::mem::replace(&mut self.numbers, numbers) != numbers {
            self.of.clear();
        }
    }

    pub fn places(&self, vertex: usize, skinning: &Skinning) -> Places {
        let states = self.of.get(&vertex).map_or(&[][..], Vec::as_slice);
        states.iter().find(|(own, _)| own == skinning).map_or_else(|| skinning.into(), |(_, places)| *places)
    }

    /// Запомнить места вершины. Возвращает привязку для модели.
    pub fn keep(&mut self, vertex: usize, places: Places) -> Skinning {
        let skinning = places.skinning();
        let plain = Places::from(&skinning) == places;
        if let Some(states) = self.of.get_mut(&vertex) {
            states.retain(|(own, _)| *own != skinning);
        }
        if !plain {
            let states = self.of.entry(vertex).or_default();
            if states.len() == STATES {
                states.remove(0);
            }
            states.push((skinning, places));
        }
        skinning
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn four(bones: [i32; 4], weights: [f32; 4]) -> Skinning {
        Skinning::Bdef4 { bones, weights }
    }

    #[test]
    fn unused_places_come_back_with_the_old_kind() {
        let (mut kept, start) = (Kept::default(), four([1, 2, 3, 4], [0.4, 0.3, 0.2, 0.1]));
        let turn = |kept: &mut Kept, skin: &Skinning, deform| {
            let mut places = kept.places(5, skin);
            places.deform = deform;
            kept.keep(5, places)
        };
        let two = turn(&mut kept, &start, Deform::Bdef2);
        assert_eq!(two, Skinning::Bdef2 { bones: [1, 2], weight: 0.4 }, "первый вес не пересчитан");
        assert_eq!(turn(&mut kept, &two, Deform::Bdef4), start);
        // Чужая правка вершины отменяет запомненное.
        let two = turn(&mut kept, &start, Deform::Bdef2);
        assert_eq!(kept.places(5, &Skinning::Bdef1 { bone: 1 }).bones, [1, -1, -1, -1]);
        assert_eq!(kept.places(6, &two).bones, [1, 2, -1, -1]);
        // Другие кости — тоже.
        let mut pmx = Pmx::default();
        kept.refresh(1, &pmx);
        let two = turn(&mut kept, &start, Deform::Bdef2);
        kept.refresh(2, &pmx);
        assert_eq!(kept.places(5, &two).bones, [1, 2, 3, 4]);
        pmx.bones.push(Default::default());
        kept.refresh(3, &pmx);
        assert_eq!(kept.places(5, &two).bones, [1, 2, -1, -1]);
    }

    #[test]
    fn a_painted_over_bone_keeps_its_place() {
        let mut kept = Kept::default();
        let paint = |kept: &mut Kept, skin: &Skinning, weight: f32, qdef| {
            let mut places = kept.places(0, skin);
            places.lay(2, |_| weight);
            places.settle(qdef);
            kept.keep(0, places)
        };
        let whole = paint(&mut kept, &Skinning::Bdef1 { bone: 1 }, 1.0, false);
        assert_eq!(whole, Skinning::Bdef1 { bone: 2 });
        assert_eq!(kept.places(0, &whole).bones, [2, 1, -1, -1]);
        let half = paint(&mut kept, &whole, 0.5, false);
        assert_eq!(half, Skinning::Bdef2 { bones: [2, 1], weight: 0.5 });
        // Отмена второго мазка возвращает и место без веса.
        assert_eq!(paint(&mut kept, &whole, 0.25, false), Skinning::Bdef2 { bones: [1, 2], weight: 0.75 });
        // Одна кость и у кватернионной кисти — BDEF1.
        assert_eq!(paint(&mut kept, &half, 1.0, true), Skinning::Bdef1 { bone: 2 });
        assert!(matches!(paint(&mut kept, &half, 0.25, true), Skinning::Qdef { bones: [1, 2, 0, 0], .. }));
        // Третья кость садится на слабое место из первых двух.
        let mut places = Places::from(&four([1, 3, 4, 5], [0.5, 0.25, 0.125, 0.125]));
        places.lay(2, |_| 0.5);
        assert_eq!(places.bones, [1, 2, 4, 5]);
        // Сумма трёх и больше весов к единице не приводится, двух — приводится.
        places.settle(false);
        assert_eq!(places.skinning(), four([1, 2, 4, 5], [0.5, 0.5, 0.125, 0.125]));
        let mut places = Places::from(&four([1, 3, 4, 5], [1.0, 0.5, 0.0, 0.0]));
        places.settle(true);
        assert!(matches!(places.skinning(), Skinning::Qdef { weights: [1.0, 0.5, 0.0, 0.0], .. }));
        let mut places = Places::from(&four([1, 3, 4, 5], [0.75, 0.25, 0.0, 0.0]));
        places.weights[0] = 0.25;
        places.settle(false);
        assert_eq!(places.skinning(), Skinning::Bdef2 { bones: [1, 3], weight: 0.5 });
    }

    #[test]
    fn a_laid_bone_gets_its_weight_on_either_place() {
        let laid = |weight, w, bone| {
            let mut places = Places::from(&Skinning::Bdef2 { bones: [1, 2], weight });
            places.lay(bone, |_| w);
            places.settle(false);
            places.skinning()
        };
        // Первый вес меньше второго: новая кость вытесняет первую. PMX Editor давал ей по ошибке вес 2.
        assert_eq!(laid(0.25, 0.5, 7), Skinning::Bdef2 { bones: [7, 2], weight: 0.5 });
        assert_eq!(laid(0.75, 0.25, 7), Skinning::Bdef2 { bones: [1, 7], weight: 0.75 });
        assert_eq!(laid(0.25, 0.75, 1), Skinning::Bdef2 { bones: [1, 2], weight: 0.75 });
    }

    #[test]
    fn normalizing_sorts_and_sums_only_when_asked() {
        let done = |skin: &Skinning, sum| {
            let mut places = Places::from(skin);
            places.normalize(sum);
            places.skinning()
        };
        let loose = four([1, 2, 1, 4], [0.5, 1.0, 0.25, 0.25]);
        assert_eq!(done(&loose, false), four([2, 1, 1, 4], [1.0, 0.5, 0.25, 0.25]));
        assert_eq!(done(&loose, true), four([2, 1, 1, 4], [0.5, 0.25, 0.125, 0.125]));
        // Вес без кости пропадает, а вид выбирается по тому, что осталось; у двух костей сумма всегда единица.
        assert_eq!(done(&four([-1, 2, 7, 0], [3.0, 0.5, 1.5, 0.0]), false), Skinning::Bdef2 { bones: [7, 2], weight: 0.75 });
        assert_eq!(done(&four([-1; 4], [0.0; 4]), true), Skinning::Bdef1 { bone: 0 });

        let (c, r0, r1) = ([1.0; 3], [2.0; 3], [3.0; 3]);
        let turned = Skinning::Sdef { bones: [5, 3], weight: 0.25, c, r0, r1 };
        assert_eq!(done(&turned, false), Skinning::Sdef { bones: [3, 5], weight: 0.75, c, r0: r1, r1: r0 });
        assert_eq!(done(&Skinning::Sdef { bones: [3, 5], weight: 0.0, c, r0, r1 }, true), Skinning::Bdef1 { bone: 5 });
    }
}
