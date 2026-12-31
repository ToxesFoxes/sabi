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

/// Места, которых в модели нет: помнятся, пока вершину не поправили иначе и пока у вершин и
/// костей прежние номера.
#[derive(Default)]
pub struct Kept {
    of: HashMap<usize, (Skinning, Places)>,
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
        self.of.get(&vertex).filter(|(own, _)| own == skinning).map_or_else(|| skinning.into(), |(_, places)| *places)
    }

    /// Запомнить места вершины. Возвращает привязку для модели.
    pub fn keep(&mut self, vertex: usize, places: Places) -> Skinning {
        let skinning = places.skinning();
        if Places::from(&skinning) == places {
            self.of.remove(&vertex);
        } else {
            self.of.insert(vertex, (skinning, places));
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
