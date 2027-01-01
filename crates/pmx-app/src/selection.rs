//! Что выбрано в списках. В историю правок не входит.

use std::collections::BTreeSet;

use pmx_doc::ops::{List, Remap};

/// Выбор в одном списке: несколько объектов, один из них главный. Свойства
/// главного показаны справа, на нём стоят оси манипулятора.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Picked {
    primary: Option<usize>,
    /// Все выбранные, включая главный.
    all: BTreeSet<usize>,
    /// Они же в том порядке, в каком их выбирали.
    order: Vec<usize>,
    /// Строка, от которой тянется выбор с Shift.
    anchor: Option<usize>,
}

impl Picked {
    /// Главный из выбранных.
    pub fn primary(&self) -> Option<usize> {
        self.primary
    }

    /// Первый по номеру.
    pub fn first(&self) -> Option<usize> {
        self.all.first().copied()
    }

    /// Выбранный раньше остальных.
    pub fn lead(&self) -> Option<usize> {
        self.order.first().copied()
    }

    /// Строка, от которой тянется выбор с Shift.
    pub fn anchor(&self) -> Option<usize> {
        self.anchor.or(self.primary)
    }

    pub fn len(&self) -> usize {
        self.all.len()
    }

    pub fn contains(&self, index: usize) -> bool {
        self.all.contains(&index)
    }

    /// Все выбранные по возрастанию номеров.
    pub fn all(&self) -> Vec<usize> {
        self.all.iter().copied().collect()
    }

    /// Выбранные, кроме главного.
    pub fn others(&self) -> Vec<usize> {
        self.all.iter().copied().filter(|i| Some(*i) != self.primary).collect()
    }

    /// Главный первым, за ним остальные.
    pub fn primary_first(&self) -> Vec<usize> {
        self.primary.into_iter().chain(self.others()).collect()
    }

    /// Выбрать один объект или снять выбор.
    pub fn set(&mut self, index: Option<usize>) {
        self.all = index.into_iter().collect();
        self.order = index.into_iter().collect();
        self.primary = index;
        self.anchor = index;
    }

    /// Выбрать несколько объектов. Главным становится `primary`, если он среди
    /// них, иначе последний по номеру.
    pub fn set_many(&mut self, indices: impl IntoIterator<Item = usize>, primary: Option<usize>) {
        let all = indices.into_iter().collect();
        if self.all != all {
            self.all = all;
            self.order = self.all();
        }
        self.primary = primary.filter(|i| self.all.contains(i)).or_else(|| self.all.last().copied());
        self.anchor = self.primary;
    }

    /// Добавить объекты к уже выбранным; главным становится последний добавленный.
    pub fn add(&mut self, indices: impl IntoIterator<Item = usize>) {
        for index in indices {
            if self.all.insert(index) {
                self.order.push(index);
            }
            self.primary = Some(index);
        }
        self.anchor = self.primary;
    }

    /// Простой щелчок по строке: выбирается она одна; щелчок по единственной
    /// выбранной снимает выбор.
    pub fn click(&mut self, index: usize) {
        let only = self.all.len() == 1 && self.primary == Some(index);
        self.set((!only).then_some(index));
    }

    /// Щелчок с Ctrl: объект добавляется к выбранным или убирается из них.
    pub fn toggle(&mut self, index: usize) {
        if self.all.remove(&index) {
            self.order.retain(|i| *i != index);
            if self.primary == Some(index) {
                self.primary = self.all.last().copied();
            }
        } else {
            self.all.insert(index);
            self.order.push(index);
            self.primary = Some(index);
        }
        self.anchor = self.primary;
    }

    /// Тянуть следующий выбор с Shift от этой строки, выбрана она или нет.
    pub fn hold(&mut self, index: usize) {
        self.anchor = Some(index);
    }

    /// Выбрать все строки списка. Главный и порядок уже выбранных остаются.
    pub fn take_all(&mut self, count: usize) {
        let primary = self.primary;
        let before = std::mem::take(&mut self.order);
        self.set_many(0..count, primary);
        self.arrange(before);
    }

    /// Порядок после смены набора: прежние стоят как стояли, новые — за ними по номерам.
    fn arrange(&mut self, before: Vec<usize>) {
        let old: BTreeSet<usize> = before.iter().copied().collect();
        let kept = before.into_iter().filter(|i| self.all.contains(i));
        self.order = kept.chain(self.all.iter().copied().filter(|i| !old.contains(i))).collect();
    }

    /// Щелчок с Shift: выбирается всё от прежней строки до этой. `shown` —
    /// строки списка в том порядке, в каком они на экране (с учётом поиска).
    pub fn extend_to(&mut self, index: usize, shown: &[usize]) {
        let place = |wanted: usize| shown.iter().position(|&i| i == wanted);
        let anchor = self.anchor.or(self.primary).unwrap_or(index);
        let (Some(from), Some(to)) = (place(anchor), place(index)) else {
            self.set(Some(index));
            return;
        };
        self.all = shown[from.min(to)..=from.max(to)].iter().copied().collect();
        let before = std::mem::take(&mut self.order);
        self.arrange(before);
        self.primary = Some(index);
        self.anchor = Some(anchor);
    }

    /// Список переставили или из него что-то удалили: выбор едет за объектами.
    pub fn remap(&mut self, map: &Remap) {
        self.all = self.all.iter().filter_map(|&i| map.of(i)).collect();
        self.order = self.order.iter().filter_map(|&i| map.of(i)).collect();
        self.primary = self.primary.and_then(|i| map.of(i)).or_else(|| self.all.last().copied());
        self.anchor = self.primary;
    }

    /// Список стал короче в обход операций со списком (отмена, повтор):
    /// номера за его концом ничего не значат.
    pub fn truncate(&mut self, len: usize) {
        if self.all.last().is_some_and(|&i| i >= len) {
            self.all.retain(|&i| i < len);
            self.order.retain(|&i| i < len);
            self.primary = self.primary.filter(|&i| i < len).or_else(|| self.all.last().copied());
            self.anchor = self.primary;
        }
    }
}

#[derive(Default)]
pub(crate) struct Selection {
    pub material: Picked,
    pub bone: Picked,
    pub morph: Picked,
    pub body: Picked,
    pub joint: Picked,
    pub soft_body: Picked,
    pub texture: Picked,
    pub frame: Picked,
}

impl Selection {
    /// Выбор в указанном списке.
    pub fn of(&mut self, list: List) -> &mut Picked {
        match list {
            List::Textures => &mut self.texture,
            List::Materials => &mut self.material,
            List::Bones => &mut self.bone,
            List::Morphs => &mut self.morph,
            List::Frames => &mut self.frame,
            List::Bodies => &mut self.body,
            List::Joints => &mut self.joint,
            List::SoftBodies => &mut self.soft_body,
        }
    }

    pub fn get(&self, list: List) -> &Picked {
        match list {
            List::Textures => &self.texture,
            List::Materials => &self.material,
            List::Bones => &self.bone,
            List::Morphs => &self.morph,
            List::Frames => &self.frame,
            List::Bodies => &self.body,
            List::Joints => &self.joint,
            List::SoftBodies => &self.soft_body,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clicks_with_and_without_modifiers() {
        let mut picked = Picked::default();
        picked.click(4);
        assert_eq!((picked.primary(), picked.all()), (Some(4), vec![4]));
        picked.toggle(7);
        picked.toggle(2);
        assert_eq!((picked.primary(), picked.all()), (Some(2), vec![2, 4, 7]));
        assert_eq!(picked.primary_first(), vec![2, 4, 7]);
        assert_eq!(picked.others(), vec![4, 7]);
        // Ctrl по главному убирает его, главным становится другой выбранный.
        picked.toggle(2);
        assert_eq!((picked.primary(), picked.all()), (Some(7), vec![4, 7]));
        // Простой щелчок по одному из нескольких оставляет только его.
        picked.click(4);
        assert_eq!(picked.all(), vec![4]);
        picked.click(4);
        assert_eq!((picked.primary(), picked.len()), (None, 0));
    }

    #[test]
    fn shift_starts_from_a_row_that_is_no_longer_chosen() {
        let shown = [0, 1, 2, 3, 4, 5];
        let mut picked = Picked::default();
        picked.set_many([0, 4], Some(4));
        picked.toggle(4);
        picked.hold(4);
        assert_eq!((picked.primary(), picked.anchor()), (Some(0), Some(4)));
        picked.extend_to(2, &shown);
        assert_eq!(picked.all(), [2, 3, 4]);
    }

    #[test]
    fn shift_takes_the_rows_between_as_they_stand_on_screen() {
        // Поиск оставил на экране только эти строки.
        let shown = [1, 3, 5, 8, 9];
        let mut picked = Picked::default();
        picked.click(3);
        picked.extend_to(8, &shown);
        assert_eq!((picked.primary(), picked.all()), (Some(8), vec![3, 5, 8]));
        // Следующий Shift тянется от той же строки, а не от последней.
        picked.extend_to(1, &shown);
        assert_eq!((picked.primary(), picked.all()), (Some(1), vec![1, 3]));
        // Строки, от которой тянуть, на экране нет: выбирается одна.
        picked.set(Some(4));
        picked.extend_to(9, &shown);
        assert_eq!(picked.all(), vec![9]);
    }

    #[test]
    fn the_one_picked_first_is_remembered() {
        let mut picked = Picked::default();
        picked.set(Some(5));
        picked.toggle(2);
        assert_eq!((picked.lead(), picked.first(), picked.primary()), (Some(5), Some(2), Some(2)));
        // Shift добавляет строки за теми, что уже выбраны.
        picked.set(Some(5));
        picked.extend_to(3, &[1, 2, 3, 4, 5]);
        assert_eq!((picked.lead(), picked.all()), (Some(5), vec![3, 4, 5]));
        picked.toggle(5);
        assert_eq!(picked.lead(), Some(3));
        picked.toggle(1);
        picked.take_all(6);
        assert_eq!((picked.lead(), picked.len()), (Some(3), 6));
        picked.remap(&Remap::removal(6, &[0, 3]));
        assert_eq!(picked.lead(), Some(2), "третьей не стало, первая теперь четвёртая");
        picked.truncate(2);
        assert_eq!(picked.lead(), Some(0));
        picked.set_many([4, 2], Some(4));
        assert_eq!(picked.lead(), Some(2));
    }

    #[test]
    fn selection_follows_the_objects_when_the_list_changes() {
        let mut picked = Picked::default();
        picked.set_many([1, 2, 5], Some(2));
        picked.remap(&Remap::removal(6, &[0, 2]));
        assert_eq!((picked.primary(), picked.all()), (Some(3), vec![0, 3]), "главный удалён — главным стал другой");
        picked.truncate(2);
        assert_eq!((picked.primary(), picked.all()), (Some(0), vec![0]));
        picked.truncate(0);
        assert_eq!(picked.primary(), None);
    }
}
