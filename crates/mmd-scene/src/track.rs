//! Дорожка ключей. Копируется дёшево: ключи общие, пока копию не правят.

use std::collections::BTreeMap;
use std::ops::Bound::{Excluded, Unbounded};
use std::sync::Arc;

/// Значение ключа, которое умеет переходить в следующее.
pub trait Blend: Clone {
    /// Значение на доле `t` пути от `self` к `next`. Кривые берутся у `next`:
    /// ключ хранит кривую отрезка, который им заканчивается.
    /// `cut` — между ключами один кадр.
    fn blend(&self, next: &Self, t: f32, cut: bool) -> Self;

    /// То же по правилам MMD: часть чисел он не ведёт плавно, а держит до следующего ключа.
    fn blend_classic(&self, next: &Self, t: f32, cut: bool) -> Self {
        self.blend(next, t, cut)
    }
}

impl Blend for f32 {
    fn blend(&self, next: &Self, t: f32, _: bool) -> Self {
        self + (next - self) * t
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Key<T> {
    pub value: T,
    pub selected: bool,
}

/// Ключ вместе со своим кадром.
type At<'a, T> = (u32, &'a Key<T>);

/// На кадре 0 ключ есть всегда.
#[derive(Clone, Debug, PartialEq)]
pub struct Track<T> {
    keys: Arc<BTreeMap<u32, Key<T>>>,
    /// Значение кадра 0, когда его ключ удалён.
    rest: T,
}

impl<T: Blend> Track<T> {
    /// Дорожка с одним ключом — исходным положением.
    pub fn new(rest: T) -> Self {
        Self { keys: Arc::new(BTreeMap::from([(0, Key { value: rest.clone(), selected: false })])), rest }
    }

    pub fn rest(&self) -> &T {
        &self.rest
    }

    /// Кадр 0 не пустует.
    fn keep_first(&mut self) {
        if !self.keys.contains_key(&0) {
            let rest = self.rest.clone();
            Arc::make_mut(&mut self.keys).insert(0, Key { value: rest, selected: false });
        }
    }

    pub fn keys(&self) -> impl DoubleEndedIterator<Item = (u32, &Key<T>)> {
        self.keys.iter().map(|(frame, key)| (*frame, key))
    }

    pub fn range(&self, from: u32, to: u32) -> impl Iterator<Item = (u32, &Key<T>)> {
        self.keys.range(from..=to.max(from)).map(|(frame, key)| (*frame, key))
    }

    pub fn len(&self) -> usize {
        self.keys.len()
    }

    /// Те же ключи с теми же значениями; что из них выбрано, не важно.
    pub fn same(&self, other: &Self) -> bool
    where
        T: PartialEq,
    {
        let alike = || self.keys().zip(other.keys()).all(|((a, x), (b, y))| a == b && x.value == y.value);
        Arc::ptr_eq(&self.keys, &other.keys) || self.len() == other.len() && alike()
    }

    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }

    pub fn get(&self, frame: u32) -> Option<&Key<T>> {
        self.keys.get(&frame)
    }

    pub fn last_frame(&self) -> u32 {
        self.keys.keys().next_back().copied().unwrap_or(0)
    }

    pub fn before(&self, frame: u32) -> Option<u32> {
        self.keys.range(..frame).next_back().map(|(f, _)| *f)
    }

    pub fn after(&self, frame: u32) -> Option<u32> {
        self.keys.range((Excluded(frame), Unbounded)).next().map(|(f, _)| *f)
    }

    /// Записать ключ. Выбор ключа, который здесь уже был, сохраняется.
    pub fn set(&mut self, frame: u32, value: T) {
        let selected = self.keys.get(&frame).is_some_and(|k| k.selected);
        Arc::make_mut(&mut self.keys).insert(frame, Key { value, selected });
    }

    /// Записать ключ и выбрать его.
    pub fn set_chosen(&mut self, frame: u32, value: T) {
        self.insert(frame, Key { value, selected: true });
    }

    pub fn insert(&mut self, frame: u32, key: Key<T>) {
        Arc::make_mut(&mut self.keys).insert(frame, key);
    }

    /// Убрать ключ. На кадре 0 вместо него остаётся исходное положение.
    pub fn remove(&mut self, frame: u32) {
        if self.keys.contains_key(&frame) {
            Arc::make_mut(&mut self.keys).remove(&frame);
            self.keep_first();
        }
    }

    /// Изменить ключи по одному. Дорожка не копируется, если менять нечего.
    pub fn each(&mut self, mut wants: impl FnMut(u32, &Key<T>) -> bool, mut change: impl FnMut(&mut Key<T>)) {
        if self.keys.iter().any(|(f, k)| wants(*f, k)) {
            for (frame, key) in Arc::make_mut(&mut self.keys) {
                if wants(*frame, key) {
                    change(key);
                }
            }
        }
    }

    pub fn select(&mut self, selected: bool, mut within: impl FnMut(u32) -> bool) {
        self.each(|f, k| k.selected != selected && within(f), |k| k.selected = selected);
    }

    pub fn has_selected(&self) -> bool {
        self.keys.values().any(|k| k.selected)
    }

    pub fn selected(&self) -> impl Iterator<Item = (u32, &T)> {
        self.keys.iter().filter(|(_, k)| k.selected).map(|(f, k)| (*f, &k.value))
    }

    /// Оставить только подходящие ключи.
    pub fn retain(&mut self, mut keep: impl FnMut(u32, &Key<T>) -> bool) {
        if self.keys.iter().any(|(f, k)| !keep(*f, k)) {
            Arc::make_mut(&mut self.keys).retain(|f, k| keep(*f, k));
            self.keep_first();
        }
    }

    /// Переставить ключи на новые кадры. Ключ, которому места не нашлось (`None`), пропадает.
    pub fn move_keys(&mut self, mut to: impl FnMut(u32, &Key<T>) -> Option<u32>) {
        if self.keys.iter().all(|(f, k)| to(*f, k) == Some(*f)) {
            return;
        }
        let (mut still, mut moved) = (BTreeMap::new(), BTreeMap::new());
        for (frame, key) in Arc::unwrap_or_clone(std::mem::take(&mut self.keys)) {
            match to(frame, &key) {
                Some(target) if target == frame => still.insert(frame, key),
                Some(target) => moved.insert(target, key),
                None => None,
            };
        }
        // Переставленный ключ ложится поверх стоявшего на его новом месте.
        still.append(&mut moved);
        self.keys = Arc::new(still);
        self.keep_first();
    }

    /// Ключ, который действует на кадре, и следующий за ним.
    pub fn around(&self, frame: f32) -> (At<'_, T>, Option<At<'_, T>>) {
        let whole = frame.max(0.0).floor() as u32;
        let (from, key) = self.keys.range(..=whole).next_back().or_else(|| self.keys.iter().next()).expect("дорожка не бывает пустой");
        let next = self.keys.range((Excluded(whole.max(*from)), Unbounded)).next();
        ((*from, key), next.map(|(to, next)| (*to, next)))
    }

    /// Значение на кадре, в том числе дробном.
    pub fn at(&self, frame: f32) -> T {
        self.at_by(frame, false)
    }

    /// То же; `classic` — по правилам MMD.
    pub fn at_by(&self, frame: f32, classic: bool) -> T {
        let ((from, key), next) = self.around(frame);
        let Some((to, next)) = next.filter(|_| frame > from as f32) else { return key.value.clone() };
        let (t, cut) = ((frame - from as f32) / (to - from) as f32, to - from == 1);
        if classic { key.value.blend_classic(&next.value, t, cut) } else { key.value.blend(&next.value, t, cut) }
    }
}

/// Дорожка без оглядки на то, что в ней лежит: для шкалы и действий над всеми ключами сразу.
pub trait Lane {
    fn frames(&self) -> Box<dyn Iterator<Item = (u32, bool)> + '_>;
    fn has(&self, frame: u32) -> Option<bool>;
    fn previous(&self, frame: u32) -> Option<u32>;
    fn next(&self, frame: u32) -> Option<u32>;
    fn last(&self) -> u32;
    fn set_selected(&mut self, selected: bool, within: &dyn Fn(u32) -> bool);
    fn delete_selected(&mut self);
    fn delete(&mut self, frames: &dyn Fn(u32) -> bool);
    /// Переставить ключи; `None` — убрать.
    fn shift(&mut self, to: &dyn Fn(u32, bool) -> Option<u32>);
}

impl<T: Blend> Lane for Track<T> {
    fn frames(&self) -> Box<dyn Iterator<Item = (u32, bool)> + '_> {
        Box::new(self.keys().map(|(f, k)| (f, k.selected)))
    }
    fn has(&self, frame: u32) -> Option<bool> {
        self.get(frame).map(|k| k.selected)
    }
    fn previous(&self, frame: u32) -> Option<u32> {
        self.before(frame)
    }
    fn next(&self, frame: u32) -> Option<u32> {
        self.after(frame)
    }
    fn last(&self) -> u32 {
        self.last_frame()
    }
    fn set_selected(&mut self, selected: bool, within: &dyn Fn(u32) -> bool) {
        self.select(selected, within);
    }
    fn delete_selected(&mut self) {
        self.retain(|_, k| !k.selected);
    }
    fn delete(&mut self, frames: &dyn Fn(u32) -> bool) {
        self.retain(|f, _| !frames(f));
    }
    fn shift(&mut self, to: &dyn Fn(u32, bool) -> Option<u32>) {
        self.move_keys(|f, k| to(f, k.selected));
    }
}
