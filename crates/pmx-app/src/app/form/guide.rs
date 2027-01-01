//! «Помощник выделения» прежнего вида: собранное, готовые наборы и позиция.

use super::tool::{Item, hinted_menu, rows, stretch};
use super::*;
use crate::app::select::KINDS;
use crate::selection::Picked;
use crate::settings::GuideSet;

/// Вершины, грани, кости, тела и соединения по порядку номеров.
pub(super) type Taken = [Vec<usize>; 5];

/// Точки анкеров: анкер и номер его точки.
pub(super) type Points = std::collections::BTreeSet<(usize, usize)>;

pub(in crate::app) struct Guide {
    taken: Taken,
    /// Собранное до последней перемены: к нему возвращает «Отменить выделение».
    before: Taken,
    /// Собранные точки анкеров и какими они были до последней перемены. В списках окна их нет.
    points: Points,
    points_before: Points,
    page: usize,
    /// Выбранные строки каждого списка.
    rows: [Picked; 5],
    at: [f32; 3],
    set: Option<usize>,
    /// Выбранный набор сразу выбирается и в 3D-виде.
    at_once: bool,
}

impl Default for Guide {
    fn default() -> Self {
        let (taken, before, points, points_before, rows) = Default::default();
        Self { taken, before, points, points_before, page: 0, rows, at: [0.0; 3], set: None, at_once: true }
    }
}

impl Guide {
    /// Открыта другая модель: собранные номера были от прежней.
    pub(in crate::app) fn forget(&mut self) {
        (self.taken, self.points, self.rows) = Default::default();
    }

    fn put(&mut self, taken: Taken, points: Points) {
        self.before = std::mem::replace(&mut self.taken, taken);
        self.points_before = std::mem::replace(&mut self.points, points);
        self.rows = Default::default();
    }

    /// Уйти от номеров, которых в модели больше нет.
    fn trim(&mut self, p: &Pmx) {
        trim(&mut self.taken, p);
        trim(&mut self.before, p);
        self.rows.iter_mut().zip(&self.taken).for_each(|(rows, own)| rows.truncate(own.len()));
    }
}

#[derive(Clone, Copy)]
enum Wish {
    Add,
    Name,
    Up,
    Down,
    Remove,
    Keep,
    AtOnce,
    Back,
    Clear,
}

impl App {
    pub(in crate::app) fn old_guide(&mut self, ctx: &egui::Context) {
        let shown = self.view_kinds();
        let points = self.picked_points();
        let mut chosen = None;
        let Some(model) = &mut self.model else { return };
        let s = &mut self.form.guide;
        let sets = &self.settings.guide_sets;
        s.trim(model.doc.pmx());
        s.set = s.set.filter(|n| *n < sets.len());
        let (mut open, mut wish) = (true, None);
        let keys = ctx.input(|i| i.modifiers);
        let mode = match (keys.shift, keys.command) {
            (true, _) => SelectMode::Add,
            (_, true) => SelectMode::Remove,
            _ => SelectMode::Replace,
        };
        stretch(ctx, t!("Помощник выделения"), vec2(226.0, 413.0), &mut open, |f, size| {
            let p = model.doc.pmx();
            f.label(3.0, 6.0, 5.0, "⁞");
            let names: Vec<String> = sets.iter().enumerate().map(|(n, s)| format!("{n} : {}", s.name)).collect();
            if let Some(n) = f.combo(t!("Готовый набор"), 9.0, 2.0, 121.0, &names, s.set) {
                s.set = Some(n);
                // Точек анкеров готовый набор не помнит.
                s.put(joined(&s.taken, by_names(p, &sets[n]), mode), joined_points(&s.points, &Points::new(), mode));
                if s.at_once {
                    choose(model, s.taken.clone().map(Some));
                    chosen = Some(s.points.clone());
                }
            }
            if f.press(132.0, 2.0, 25.0, 21.0, " + ") {
                wish = Some(Wish::Add);
            }
            if let Some(button) = f.c.last.take() {
                button.on_hover_text(t!("Добавить шаблон"));
            }
            let items = [
                Item::Row("Имя|N", "", None, true, Wish::Name),
                Item::Line,
                Item::Row("Поднять|U", "", None, true, Wish::Up),
                Item::Row("Опустить|D", "", None, true, Wish::Down),
                Item::Line,
                Item::Row("Удалить|R", "", None, true, Wish::Remove),
                Item::Line,
                Item::Row("Сохранять|S", "", Some(!self.settings.guide_forget), true, Wish::Keep),
                Item::Line,
                Item::Row("Выбирать во время|A", "", Some(s.at_once), true, Wish::AtOnce),
                Item::Line,
                Item::Row("Отменить выделение|P", "", None, true, Wish::Back),
            ];
            f.menus_at(159.0, 64.0, |ui| {
                hinted_menu(ui, "Правка ▾", t!("Изменить шаблон"), |ui| rows(ui, &items, &mut wish));
            });
            let ink = std::mem::replace(&mut f.c.ink, Color32::BLUE);
            f.label(84.0, 35.0, 140.0, t!("Добав:Shift+ Удал:Ctrl+"));
            f.c.ink = ink;
            if f.press(8.0, 38.0, 71.0, 28.0, t!("Загрузить")) {
                s.put(joined(&s.taken, collect(model, &shown), mode), joined_points(&s.points, &points, mode));
            }
            if f.press(90.0, 49.0, 55.0, 23.0, t!("Очист")) {
                wish = Some(Wish::Clear);
            }
            if f.press(151.0, 49.0, 72.0, 23.0, t!("Оч. лист")) {
                let mut taken = s.taken.clone();
                taken[s.page].clear();
                s.put(taken, s.points.clone());
            }
            f.group(4.0, 72.0, 159.0, 46.0, t!("Позиция"));
            let rect = f.at(4.0, 72.0, 159.0, 46.0);
            let tag = f.c.ui.interact(rect, f.c.ui.scope_id().with("позиция помощника"), egui::Sense::CLICK);
            tag.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, t!("Позиция")));
            f.tag = Some(tag);
            if let Some(typed) = f.row(t!("Позиция помощника"), &[11.0, 60.0, 109.0], 90.0, 49.0, &s.at, 1.0) {
                typed.put(&mut s.at);
            }
            if f.press(175.0, 77.0, 47.0, 23.0, t!("Выбр")) {
                let mut kinds = Taken::default();
                kinds[s.page] = s.taken[s.page].clone();
                let kinds = if mode == SelectMode::Replace { kinds } else { joined(&collect(model, &shown), kinds, mode) };
                choose(model, kinds.map(Some));
                chosen = Some(joined_points(&points, &Points::new(), mode));
            }
            if f.press(169.0, 104.0, 53.0, 23.0, t!("Всё")) {
                let kinds =
                    if mode == SelectMode::Replace { s.taken.clone() } else { joined(&collect(model, &shown), s.taken.clone(), mode) };
                choose(model, kinds.map(Some));
                chosen = Some(joined_points(&points, &s.points, mode));
            }
            f.label(6.0, 121.0, 151.0, &s.taken[s.page].len().to_string());
            let rect = f.at(4.0, 133.0, size.x - 7.0, size.y - 136.0);
            f.tabs(rect, &[t!("Верш"), t!("Полиг"), t!("Кости"), t!("Кркс"), t!("Прив")], &mut s.page);
            let p = model.doc.pmx();
            let (page, tab, own) = (s.page, KINDS[s.page], &s.taken[s.page]);
            let picked = &mut s.rows[page];
            let text = |n: usize| row_text(p, tab, own[n]);
            let chosen = |n: usize| picked.contains(n);
            let rows = Rows {
                count: own.len(),
                text: &text,
                chosen: &chosen,
                main: picked.primary(),
                reveal: false,
                marked: None,
                checks: None,
                colors: None,
                many: picked.len() > 1,
            };
            let rect = f.at(5.0, 156.0, size.x - 9.0, size.y - 160.0);
            let Some((n, keys)) = f.c.list(t!("Собранное помощником"), rect, &rows, None) else { return };
            match (keys.command, keys.shift) {
                (true, _) => picked.toggle(n),
                (_, true) => picked.extend_to(n, &(0..own.len()).collect::<Vec<_>>()),
                _ => picked.set(Some(n)),
            }
            let these: Vec<usize> = picked.all().into_iter().map(|n| own[n]).collect();
            let Some(first) = these.first() else { return };
            if let Some(place) = place_of(p, page, *first) {
                s.at = place;
            }
            let mut kinds: [Option<Vec<usize>>; 5] = Default::default();
            kinds[page] = Some(these);
            choose(model, kinds);
        });
        self.dialogs.sets = open;
        if let Some(points) = chosen {
            self.choose_known_points(points);
        }
        if let Some(wish) = wish {
            self.guide_wish(wish, ctx);
        }
    }

    /// Просьба плагина к «Помощнику выделения»: «Загрузить», «Всё» и список вершин.
    pub(in crate::app) fn guide_words(&mut self, what: &str, new: Option<&str>) -> Option<String> {
        let shown = self.view_kinds();
        let points = self.picked_points();
        let model = self.model.as_mut()?;
        let s = &mut self.form.guide;
        s.trim(model.doc.pmx());
        match (what, new) {
            ("take", _) => s.put(collect(model, &shown), points),
            ("choose", _) => {
                choose(model, s.taken.clone().map(Some));
                let points = s.points.clone();
                self.choose_known_points(points);
            }
            ("vertices", None) => return Some(crate::app::bridge::joined(&s.taken[0])),
            ("vertices", Some(list)) => {
                let mut taken = s.taken.clone();
                taken[0] = crate::app::bridge::numbers(list);
                trim(&mut taken, model.doc.pmx());
                s.put(taken, s.points.clone());
            }
            _ => return None,
        }
        Some(String::new())
    }

    /// Выбранные точки анкеров, если их выбор включён.
    pub(super) fn picked_points(&self) -> Points {
        if self.anchors.pick { self.anchors.chosen.clone() } else { Points::new() }
    }

    fn guide_wish(&mut self, wish: Wish, ctx: &egui::Context) {
        let s = &mut self.form.guide;
        let sets = &mut self.settings.guide_sets;
        match (wish, s.set.filter(|n| *n < sets.len())) {
            (Wish::Add, _) => {
                let Some(model) = &self.model else { return };
                if s.taken.iter().all(Vec::is_empty) && s.points.is_empty() {
                    self.error = Some(t!("Нет выбранных элементов.").to_owned());
                    return;
                }
                let made = named(model.doc.pmx(), &s.taken);
                let mut free = 1;
                while sets.iter().any(|s| s.name == t!("Пресет{}", free)) {
                    free += 1;
                }
                self.enter("Имя конфигурации", t!("Пресет{}", free), |a, name| {
                    a.settings.guide_sets.push(GuideSet { name, ..made });
                    a.form.guide.set = Some(a.settings.guide_sets.len() - 1);
                });
            }
            (Wish::Name, Some(n)) => {
                let name = sets[n].name.clone();
                self.enter("Имя конфигурации", name, move |a, name| {
                    if let Some(set) = a.settings.guide_sets.get_mut(n) {
                        set.name = name;
                    }
                });
            }
            (Wish::Up, Some(n)) if n > 0 => {
                sets.swap(n, n - 1);
                s.set = Some(n - 1);
            }
            (Wish::Down, Some(n)) if n + 1 < sets.len() => {
                sets.swap(n, n + 1);
                s.set = Some(n + 1);
            }
            (Wish::Remove, Some(n)) => {
                let ask = t!("Вы уверены, что хотите удалить выбранный пресет?");
                self.confirm(ask, ctx, move |a, _| {
                    let sets = &mut a.settings.guide_sets;
                    if n < sets.len() {
                        sets.remove(n);
                    }
                    a.form.guide.set = (!sets.is_empty()).then(|| n.saturating_sub(1));
                });
            }
            (Wish::Keep, _) => self.settings.guide_forget ^= true,
            (Wish::AtOnce, _) => s.at_once ^= true,
            (Wish::Back, _) => {
                let (before, points) = (std::mem::take(&mut s.before), std::mem::take(&mut s.points_before));
                s.put(before, points);
            }
            (Wish::Clear, _) => self.confirm(t!("Сбросить всё?"), ctx, |a, _| a.form.guide.put(Taken::default(), Points::new())),
            _ => {}
        }
    }

    /// Поставить выбранное в 3D-виде на позицию помощника или, с `first`, туда,
    /// где первый собранный им объект того же вида. Точек анкеров помощник не собирает.
    pub(in crate::app) fn put_by_guide(&mut self, axes: [bool; 3], first: bool) {
        if !first {
            return self.put_taken(self.form.guide.at.into(), axes);
        }
        let shown = self.view_kinds();
        let Some(model) = &mut self.model else { return };
        let s = &mut self.form.guide;
        s.trim(model.doc.pmx());
        let p = model.doc.pmx();
        let to = |page: usize| s.taken[page].first().and_then(|i| place_of(p, page, *i));
        let places: [Option<[f32; 3]>; 5] = std::array::from_fn(to);
        let of = |tab: Tab, all: Vec<usize>| if shown.contains(&tab) { all } else { Vec::new() };
        let vertices = of(Tab::Vertices, model.selected_vertices());
        let [bones, bodies, joints] = [(Tab::Bones, List::Bones), (Tab::Bodies, List::Bodies), (Tab::Joints, List::Joints)]
            .map(|(tab, list)| of(tab, model.selection.get(list).all()));
        let kinds = [(0, &vertices), (2, &bones), (3, &bodies), (4, &joints)];
        if kinds.iter().all(|(page, all)| all.is_empty() || places[*page].is_none()) {
            return;
        }
        let sections = Sections::VERTICES | Sections::BONES | Sections::BODIES | Sections::JOINTS;
        model.doc.edit("Поставить в точку", sections, |p| {
            let put = |page: usize, place: &mut [f32; 3]| {
                let Some(to) = places[page] else { return };
                (0..3).filter(|k| axes[*k]).for_each(|k| place[k] = to[k]);
            };
            vertices.iter().for_each(|i| put(0, &mut p.vertices[*i].position));
            bones.iter().for_each(|i| put(2, &mut p.bones[*i].position));
            bodies.iter().for_each(|i| put(3, &mut p.rigid_bodies[*i].position));
            joints.iter().for_each(|i| put(4, &mut p.joints[*i].position));
        });
    }
}

pub(super) fn trim(all: &mut Taken, p: &Pmx) {
    let counts = [p.vertices.len(), p.faces.len() / 3, p.bones.len(), p.rigid_bodies.len(), p.joints.len()];
    all.iter_mut().zip(counts).for_each(|(own, count)| own.retain(|i| *i < count));
}

/// Прежнее вместе с новым, без него или только новое.
pub(super) fn joined(old: &Taken, new: Taken, mode: SelectMode) -> Taken {
    let mut all = old.clone();
    for (own, new) in all.iter_mut().zip(new) {
        match mode {
            SelectMode::Replace => *own = new,
            SelectMode::Add => own.extend(new),
            SelectMode::Remove => own.retain(|i| !new.contains(i)),
        }
        own.sort_unstable();
        own.dedup();
    }
    all
}

/// То же для точек анкеров.
pub(super) fn joined_points(old: &Points, new: &Points, mode: SelectMode) -> Points {
    match mode {
        SelectMode::Replace => new.clone(),
        SelectMode::Add => old | new,
        SelectMode::Remove => old - new,
    }
}

/// Где стоит объект; у грани одного места нет.
fn place_of(p: &Pmx, page: usize, i: usize) -> Option<[f32; 3]> {
    match page {
        0 => Some(p.vertices.get(i)?.position),
        2 => Some(p.bones.get(i)?.position),
        3 => Some(p.rigid_bodies.get(i)?.position),
        4 => Some(p.joints.get(i)?.position),
        _ => None,
    }
}

/// Выбранное сейчас в 3D-виде — из видов `shown`, чьи кнопки нажаты.
pub(super) fn collect(model: &OpenModel, shown: &[Tab]) -> Taken {
    let of = |list| {
        let mut all = model.selection.get(list).all();
        all.sort_unstable();
        all
    };
    let mut all = [model.selected_vertices(), model.chosen_faces(), of(List::Bones), of(List::Bodies), of(List::Joints)];
    all.iter_mut().zip(KINDS).filter(|(_, tab)| !shown.contains(tab)).for_each(|(own, _)| own.clear());
    all
}

/// Выбрать в 3D-виде ровно это; виды без списка остаются как были.
pub(super) fn choose(model: &mut OpenModel, kinds: [Option<Vec<usize>>; 5]) {
    let [vertices, faces, bones, bodies, joints] = kinds;
    model.remember_selection();
    let faces = faces.or_else(|| model.own_faces());
    if let Some(vertices) = vertices {
        model.select_vertices(vertices, SelectMode::Replace);
    }
    if let Some(faces) = faces {
        model.choose_faces(faces);
    }
    for (list, own) in [(List::Bones, bones), (List::Bodies, bodies), (List::Joints, joints)] {
        if let Some(own) = own {
            let first = own.first().copied();
            model.selection.of(list).set_many(own, first);
        }
    }
}

/// Набор помнит номера вершин и граней, а кости, тела и соединения — по именам.
fn named(p: &Pmx, [vertices, faces, bones, bodies, joints]: &Taken) -> GuideSet {
    GuideSet {
        name: String::new(),
        vertices: vertices.clone(),
        faces: faces.clone(),
        bones: bones.iter().map(|i| p.bones[*i].name.clone()).collect(),
        bodies: bodies.iter().map(|i| p.rigid_bodies[*i].name.clone()).collect(),
        joints: joints.iter().map(|i| p.joints[*i].name.clone()).collect(),
    }
}

fn by_names(p: &Pmx, set: &GuideSet) -> Taken {
    fn find<T>(all: &[T], name: impl Fn(&T) -> &str, wanted: &[String]) -> Vec<usize> {
        let mut found: Vec<usize> = wanted.iter().filter_map(|w| all.iter().position(|o| name(o) == w)).collect();
        found.sort_unstable();
        found.dedup();
        found
    }
    let within = |all: &[usize], count: usize| all.iter().copied().filter(|i| *i < count).collect();
    [
        within(&set.vertices, p.vertices.len()),
        within(&set.faces, p.faces.len() / 3),
        find(&p.bones, |b| &b.name, &set.bones),
        find(&p.rigid_bodies, |b| &b.name, &set.bodies),
        find(&p.joints, |j| &j.name, &set.joints),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_set_finds_bones_by_name_in_another_model() {
        let bones = |names: &[&str]| names.iter().map(|n| pmx::Bone { name: (*n).into(), ..pmx::Bone::default() }).collect();
        let first = Pmx { bones: bones(&["頭", "首"]), ..Pmx::default() };
        let other = Pmx { bones: bones(&["腰", "首", "頭"]), ..Pmx::default() };
        let mut taken = Taken::default();
        (taken[0], taken[2]) = (vec![5], vec![0, 1]);
        let found = by_names(&other, &named(&first, &taken));
        assert_eq!((found[0].len(), &found[2]), (0, &vec![1, 2]));
        let more = joined(&found, [vec![], vec![], vec![0], vec![], vec![]], SelectMode::Add);
        assert_eq!(more[2], [0, 1, 2]);
        assert_eq!(joined(&more, found, SelectMode::Remove)[2], [0]);
    }
}
