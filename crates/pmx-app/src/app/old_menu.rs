//! Меню «Правка» 3D-окна прежнего вида: действия, которые в PMX Editor
//! устроены не так, как их нынешние тёзки. Они спрашивают, прежде чем менять
//! модель, говорят итог окошком и не трогают лишнего выбора.

use std::collections::BTreeSet;

use pmx_doc::anchors::Anchor;
use pmx_doc::ops::{classic, mesh, reflect, shape, skeleton};

use super::form::entry::{ENTRY, Entry};
use super::*;

/// Выбранное по видам: вершины, грани, кости, тела, соединения — и точки анкеров.
#[derive(Clone, Default, PartialEq)]
struct Choice {
    kinds: [Vec<usize>; 5],
    points: BTreeSet<(usize, usize)>,
}

/// Память «Вернуть выбор»: у каждого вида своя.
#[derive(Default)]
pub(super) struct Past {
    seen: Choice,
    kept: Choice,
    /// Для какой модели и для какого числа объектов в ней запомнено.
    model: (u64, [usize; 5]),
}

/// Что с выбранными гранями после правки.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum After {
    /// Те же грани и те же вершины.
    Same,
    /// Те же грани, а выбранные вершины — их углы.
    Corners,
    /// Грани не выбраны, вершины прежние.
    NoFaces,
    Nothing,
}

impl App {
    /// Что выбрано сейчас.
    fn choice(&self) -> Choice {
        let Some(model) = &self.model else { return Choice::default() };
        let s = &model.selection;
        let kinds = [model.selected_vertices(), model.chosen_faces(), s.bone.all(), s.body.all(), s.joint.all()];
        Choice { kinds, points: self.anchors.chosen.clone() }
    }

    /// Выбор сменился: прежний, если он не был пустым, запоминается.
    pub(super) fn note_choice(&mut self) {
        let Some(model) = &self.model else { return };
        let p = model.doc.pmx();
        let key = (model.serial, [p.vertices.len(), p.faces.len(), p.bones.len(), p.rigid_bodies.len(), p.joints.len()]);
        let now = self.choice();
        let past = &mut self.old.past;
        if past.model.0 != key.0 {
            *past = Past { model: key, ..Past::default() };
        }
        for (k, now) in now.kinds.into_iter().enumerate() {
            if past.model.1[k] != key.1[k] {
                // Прежние номера больше ничего не значат.
                past.kept.kinds[k].clear();
            } else if past.seen.kinds[k] != now && !past.seen.kinds[k].is_empty() {
                past.kept.kinds[k] = std::mem::take(&mut past.seen.kinds[k]);
            }
            past.seen.kinds[k] = now;
        }
        if past.seen.points != now.points && !past.seen.points.is_empty() {
            past.kept.points = std::mem::take(&mut past.seen.points);
        }
        past.seen.points = now.points;
        past.model = key;
    }

    /// Выбрать это; у видов с выключенной кнопкой выбора не остаётся.
    fn put_choice(&mut self, choice: Choice) {
        let (on, pick) = (self.view.kinds, self.anchors.pick);
        self.note_choice();
        let Some(model) = &mut self.model else { return };
        let mut at = 0;
        let [vertices, faces, bones, bodies, joints] = choice.kinds.map(|chosen| {
            at += 1;
            if on[at - 1] { chosen } else { Vec::new() }
        });
        model.select_vertices(vertices, SelectMode::Replace);
        if on[1] {
            model.choose_faces(faces);
        }
        let s = &mut model.selection;
        if !bones.is_empty() || !self.old.keep_bones {
            s.bone.set_many(bones, None);
        }
        s.body.set_many(bodies, None);
        s.joint.set_many(joints, None);
        let count = |a: usize| self.anchor_list().get(a).map_or(0, Anchor::free_points);
        self.anchors.chosen = choice.points.into_iter().filter(|(a, k)| pick && *k < count(*a)).collect();
        self.note_choice();
        self.show_old_handle();
    }

    /// Всё, что видно и чья кнопка включена.
    fn everything(&self) -> Choice {
        let Some(model) = &self.model else { return Choice::default() };
        let (p, on, shown) = (model.doc.pmx(), self.view.kinds, self.old_visible_vertices());
        let all = |k: usize, count: usize| if on[k] { (0..count).collect() } else { Vec::new() };
        let mut kinds = [
            all(0, shown.len()),
            if on[1] { mesh::selected_triangles(p, &shown) } else { Vec::new() },
            all(2, p.bones.len()),
            all(3, p.rigid_bodies.len()),
            all(4, p.joints.len()),
        ];
        kinds[0].retain(|v| shown[*v]);
        for (chosen, unseen) in kinds[3..].iter_mut().zip(&self.unseen) {
            chosen.retain(|i| !unseen.contains(i));
        }
        let anchors = if self.anchors.pick { self.anchor_list().len() } else { 0 };
        Choice { kinds, points: (0..anchors).flat_map(|n| self.all_points(n)).collect() }
    }

    /// Ctrl+A в 3D-окне: все виды разом.
    pub(super) fn choose_everything(&mut self) {
        self.put_choice(self.everything());
    }

    /// Ctrl+R: выбранное и невыбранное меняются местами у каждого вида.
    pub(super) fn invert_choice(&mut self) {
        let (mut rest, now) = (self.everything(), self.choice());
        let on = self.view.kinds;
        for (k, now) in now.kinds.iter().enumerate().filter(|(k, _)| on[*k]) {
            let now: BTreeSet<_> = now.iter().collect();
            rest.kinds[k].retain(|i| !now.contains(i));
        }
        if self.anchors.pick {
            rest.points.retain(|point| !now.points.contains(point));
        }
        // Старый редактор сначала выбирал всё, а уже потом убирал лишнее: к этому «всему» и возвращаются.
        let all = self.everything();
        self.put_choice(rest);
        for (kept, all) in self.old.past.kept.kinds.iter_mut().zip(all.kinds).filter(|(_, all)| !all.is_empty()) {
            *kept = all;
        }
        if !all.points.is_empty() {
            self.old.past.kept.points = all.points;
        }
    }

    /// Ctrl+Q: выбор, который был до последнего изменения.
    pub(super) fn restore_choice(&mut self) {
        self.note_choice();
        self.put_choice(self.old.past.kept.clone());
    }

    // ───────────────────────────── полигоны ─────────────────────────────

    /// Правка выбранных граней.
    pub(super) fn edit_faces<R>(&mut self, label: &str, after: After, apply: impl FnOnce(&mut Pmx, &[usize]) -> R) {
        let corners = self.view.kinds[0];
        let Some(model) = &mut self.model else { return };
        let (faces, vertices) = (model.chosen_faces(), model.selected_vertices());
        if faces.is_empty() {
            return;
        }
        model.doc.edit(label, mesh::SECTIONS | Sections::MORPHS, |p| apply(p, &faces));
        model.reconcile();
        let vertices = match after {
            After::Same | After::NoFaces => vertices,
            After::Corners if corners => mesh::triangle_vertices(model.doc.pmx(), &faces).into_iter().collect(),
            After::Corners | After::Nothing => Vec::new(),
        };
        model.select_vertices(vertices, SelectMode::Replace);
        model.keep_faces(if matches!(after, After::Same | After::Corners) { faces } else { Vec::new() });
        self.show_old_handle();
    }

    pub(super) fn turn_diagonal(&mut self) {
        if !self.legacy() {
            return self.on_faces("Повернуть диагональ", |p, f| {
                if let [x, y] = f {
                    shape::flip_diagonal(p, *x, *y);
                }
            });
        }
        let mut trouble = None;
        self.edit_faces("Повернуть диагональ", After::Same, |p, f| {
            trouble = match f {
                [x, y] => (!classic::swap_diagonal(p, *x, *y)).then(|| t!("Полигоны не являются смежными.")),
                _ => Some(t!("Выберите две смежные грани.")),
            };
        });
        if let Some(trouble) = trouble {
            self.error = Some(trouble.to_owned());
        }
    }

    pub(super) fn turn_faces(&mut self) {
        if !self.legacy() {
            return self.count_faces("Вывернуть грани", mesh::flip_triangles);
        }
        self.edit_faces("Вывернуть грани", After::Same, mesh::flip_triangles);
    }

    pub(super) fn tear_faces(&mut self, label: &'static str, each: bool) {
        let tear = move |p: &mut Pmx, f: &[usize]| {
            shape::detach(p, f, each);
        };
        if !self.legacy() {
            return self.on_faces(label, tear);
        }
        if !each {
            return self.exclude_faces(label);
        }
        self.edit_faces(label, After::Corners, tear);
    }

    /// «Исключить»: от выбранных граней отходит всё остальное, а щель закрывают полоски.
    fn exclude_faces(&mut self, label: &str) {
        let corners_too = self.view.kinds[0];
        let Some(model) = &self.model else { return };
        let (faces, vertices) = (model.chosen_faces(), model.selected_vertices());
        if faces.is_empty() {
            return;
        }
        let corners = mesh::triangle_vertices(model.doc.pmx(), &faces);
        // Опустевшее убирается, даже если края у выбранных граней нет и раздваивать нечего.
        self.edit_and_tidy(label, |p| shape::exclude(p, &faces).max(1));
        let Some(model) = &mut self.model else { return };
        // Полоски сдвинули номера граней следующих материалов: выбранные находят по их углам.
        let mut marked = vec![false; model.doc.pmx().vertices.len()];
        corners.iter().for_each(|v| marked[*v] = true);
        let faces = mesh::selected_triangles(model.doc.pmx(), &marked);
        model.select_vertices(if corners_too { corners } else { vertices }, SelectMode::Replace);
        model.keep_faces(faces);
        self.show_old_handle();
    }

    pub(super) fn remove_faces(&mut self) {
        if !self.legacy() {
            return self.count_faces("Удалить грани", mesh::remove_triangles);
        }
        self.edit_faces("Удалить грани", After::NoFaces, mesh::remove_triangles);
    }

    /// Убрать лишние грани, которые отберёт `find` среди выбранных, и сказать, сколько их было.
    pub(super) fn remove_found(&mut self, label: &'static str, none: &'static str, find: impl Fn(&Pmx, &[usize]) -> Vec<usize>) {
        let Some(model) = &mut self.model else { return };
        let extra = find(model.doc.pmx(), &model.chosen_faces());
        if extra.is_empty() {
            return self.remark(none);
        }
        let vertices = model.selected_vertices();
        model.doc.edit(label, mesh::SECTIONS, |p| mesh::remove_triangles(p, &extra));
        model.reconcile();
        model.select_vertices(vertices, SelectMode::Replace);
        model.keep_faces(Vec::new());
        self.result(t!("Удалено полигонов: {}.", extra.len()));
    }

    /// «Выбрать смежные вершины»: углы выбранных граней.
    pub(super) fn choose_corners(&mut self) {
        let corners = |m: &OpenModel| mesh::triangle_vertices(m.doc.pmx(), &m.chosen_faces()).into_iter().collect();
        if !self.legacy() {
            return self.choose_vertices(corners);
        }
        let Some(model) = &mut self.model else { return };
        let (vertices, faces): (Vec<usize>, _) = (corners(model), model.chosen_faces());
        model.select_vertices(vertices, SelectMode::Replace);
        model.choose_faces(faces);
    }

    /// Выбор граней растекается по общим рёбрам на весь кусок сетки.
    pub(super) fn spread_faces(&mut self) {
        let on = self.view.kinds;
        let shown = self.old_visible_vertices();
        let Some(model) = &mut self.model else { return };
        let p = model.doc.pmx();
        let from = if !on[1] && model.vertex_selection.contains(&true) {
            mesh::selected_triangles(p, &model.vertex_selection)
        } else {
            model.chosen_faces()
        };
        if from.is_empty() {
            return;
        }
        let all = mesh::triangles(p);
        let seen = |n: &usize| p.faces[all[*n].start..][..3].iter().all(|v| shown.get(*v as usize) == Some(&true));
        let faces: Vec<usize> = classic::sharing_faces(p, &from).into_iter().filter(seen).collect();
        if on[0] {
            let vertices = mesh::triangle_vertices(p, &faces);
            model.select_vertices(vertices, SelectMode::Replace);
        }
        model.choose_faces(faces);
    }

    // ───────────────────────────── отражение ─────────────────────────────

    /// «Отразить модель»: левое становится правым, вместе с именами.
    pub(super) fn reflect_model(&mut self, ctx: &egui::Context) {
        let text = [
            t!("Отразить модель?"),
            t!("Вместе с формой модели в названиях её частей поменяются местами «лево» и «право»."),
            "",
            t!("Продолжить?"),
        ];
        self.confirm(text.join("\n"), ctx, |app, _| {
            app.edit("Отразить модель", Sections::ALL, reflect::mirror_model);
        });
    }

    /// Выбрано ли в 3D-окне хоть что-нибудь, у чего бывает зеркальная копия.
    pub(super) fn can_mirror(&self) -> bool {
        if !self.legacy() {
            let some = |list| self.model.as_ref().is_some_and(|m| m.selection.get(list).len() > 0);
            return [List::Bones, List::Bodies, List::Joints].into_iter().any(some);
        }
        let Some(model) = &self.model else { return false };
        let (on, s) = (self.view.kinds, &model.selection);
        (on[0] && model.vertex_selection.contains(&true))
            || (on[1] && model.has_faces())
            || (on[2] && s.bone.len() > 0)
            || (on[3] && s.body.len() > 0)
            || (on[4] && s.joint.len() > 0)
    }

    /// «Создать зеркальный»: копии всего выбранного с другой стороны. Выбор остаётся прежним.
    pub(super) fn copy_to_other_side(&mut self, ctx: &egui::Context) {
        self.confirm(
            t!("Создать зеркальное отображение выбранного объекта?"),
            ctx,
            |app, _| {
                let chosen = app.old_chosen();
                let with_faces = app.view.kinds[0] && app.view.kinds[1];
                let Some(model) = &mut app.model else { return };
                let vertices = model.selected_vertices();
                let faces = if with_faces { model.chosen_faces() } else { Vec::new() };
                let faces =
                    model.doc.edit("Создать зеркальный", Sections::ALL, |p| reflect::copy_mirrored(p, &chosen, &faces));
                model.reconcile();
                model.select_vertices(vertices, SelectMode::Replace);
                if with_faces {
                    model.keep_faces(faces);
                }
                app.show_old_handle();
            },
        );
    }

    /// Парные кости встают напротив выбранных и сами становятся выбранными.
    pub(super) fn reflect_bones(&mut self) {
        let Some(model) = &mut self.model else { return };
        let chosen = model.selection.bone.all();
        let pairs = model.doc.edit("Отразить выделение", Sections::BONES, |p| reflect::mirror_positions(p, &chosen));
        model.selection.bone.set_many(pairs, None);
    }

    // ───────────────────────────── кости и веса ─────────────────────────────

    pub(super) fn gather_ik(&mut self, ctx: &egui::Context) {
        let Some(model) = &self.model else { return };
        let chosen = model.selection.bone.all();
        if chosen.len() <= 1 {
            return;
        }
        let bones = &model.doc.pmx().bones;
        let found: Vec<usize> = chosen.iter().copied().filter(|b| bones[*b].flags.contains(pmx::BoneFlags::IK)).collect();
        let ik = match found[..] {
            [ik] => ik,
            [] => {
                self.error = Some(t!("Среди выбранных костей нет кости ИК.").to_owned());
                return;
            }
            _ => {
                self.error = Some(t!("Выберите только одну кость ИК.").to_owned());
                return;
            }
        };
        let limits = if self.legacy() { super::form::kinds::ik_limits().clone() } else { classic::IkLimits::default() };
        self.confirm(t!("Создать ИК из выбранной кости?"), ctx, move |app, _| {
            // Пустой правкой история не пополняется.
            let done = app.edit("Создать ИК", Sections::BONES, |p| classic::gather_ik(p, ik, &chosen, &limits));
            if done == Some(true) {
                app.result(t!("ИК создана."));
            }
        });
    }

    /// Оси выбранных костей: сколько костей изменилось, говорит окошко.
    pub(super) fn set_axes(&mut self, label: &'static str, how: fn(&mut Pmx, &[usize]) -> usize) {
        if !self.legacy() {
            return self.on_bones(label, |p, b| {
                how(p, b);
                b.to_vec()
            });
        }
        let chosen = self.selected_all(List::Bones);
        match self.edit(label, Sections::BONES, |p| how(p, &chosen)) {
            None | Some(0) => self.result(t!("Целевая кость не найдена.")),
            Some(count) => self.result(t!("{} костей изменено.", count)),
        }
    }

    pub(super) fn clear_axes(&mut self) {
        let clear = |p: &mut Pmx, b: &[usize]| {
            skeleton::clear_local_axes(p, b);
            b.to_vec()
        };
        if !self.legacy() {
            return self.on_bones("Убрать локальные оси", clear);
        }
        let chosen = self.selected_all(List::Bones);
        self.edit("Убрать локальные оси", Sections::BONES, |p| clear(p, &chosen));
        // Считаются и те кости, у которых своих осей не было.
        self.result(t!("{} изменено костей.", chosen.len()));
    }

    /// Вид привязки выбранных вершин; `done` — слово итога.
    pub(super) fn set_binding(&mut self, label: &'static str, done: &'static str, how: impl FnOnce(&mut Pmx, &[usize])) {
        self.on_vertices(label, Sections::VERTICES, how);
        if self.legacy() {
            self.result(done);
        }
    }

    pub(super) fn level_weight(&mut self, even: bool, ctx: &egui::Context) {
        if !self.legacy() {
            return self.level_weights(even.then_some(1.0));
        }
        // Без кости старый редактор молчит.
        if !self.model.as_ref().is_some_and(|m| m.selection.bone.len() > 0) {
            return;
        }
        let (text, amount) = if even {
            (t!("Усреднить веса выбранных вершин?"), 1.0)
        } else {
            (t!("Сгладить веса выбранных вершин?"), 0.5)
        };
        self.confirm(text, ctx, move |app, _| app.level_weights(Some(amount)));
    }

    /// «Параметр сглаживания…»: набранная доля сразу применяется к выбранным вершинам.
    pub(super) fn ask_smoothing(&mut self) {
        let chosen = |m: &OpenModel| m.vertex_selection.contains(&true) && m.selection.bone.len() > 0;
        if !self.model.as_ref().is_some_and(chosen) {
            return;
        }
        let text = t!("Коэффициент сглаживания: 0.0–1.0\n0.0 — без изменений | 0.5 — как «Сгладить» | 1.0 — как «Усреднить»");
        let entry = Entry { note: text.to_owned(), wide: 309.0, text: "0.0".to_owned() };
        self.type_in(t!("Коэффициент сглаживания"), entry, |app, typed| {
            if let Some(amount) = typed.as_deref().and_then(number) {
                app.level_weights(Some(amount));
            }
        });
    }

    pub(super) fn soften_normals(&mut self) {
        if !self.legacy() {
            return self
                .count_edit("Сгладить нормали", Sections::VERTICES, |p, v, t| mesh::smooth_normals(p, v, t.weld_distance));
        }
        let entry = Entry { note: String::new(), wide: ENTRY, text: "0.001".to_owned() };
        self.type_in(t!("Расстояние ближ верш"), entry, |app, typed| {
            // Отказ от ввода старый редактор понимает как согласие с тем, что предложил.
            let Some(distance) = typed.map_or(Some(0.001), |typed| number(&typed)) else {
                app.error = Some(t!("Ближайшая вершина неверна.").to_owned());
                return;
            };
            let count =
                app.counted_edit("Сгладить нормали", Sections::VERTICES, |p, v, _| classic::average_near(p, v, distance));
            app.result(match count {
                0 => t!("Рядом с вершиной не найден").to_owned(),
                _ => t!("{} в среднем нормалей у ближайших вершин.", count),
            });
        });
    }

    /// Толщина контура выбранных вершин, какая угодно.
    pub(super) fn ask_edge(&mut self) {
        self.enter_in(t!("Множитель контура"), 164.0, "1.0".to_owned(), |app, typed| {
            if let Some(size) = number(&typed) {
                app.set_edges(size);
            }
        });
    }

    /// «Объединить ближние…»: смотрят только на расстояние.
    pub(super) fn ask_join_near(&mut self) {
        if self.selected_vertices().len() < 2 {
            return;
        }
        self.enter(t!("Наибольшее расстояние"), "0.001".to_owned(), |app, typed| {
            let distance = number(&typed).unwrap_or(0.0);
            if distance < 0.0 {
                app.error = Some(t!("Расстояние задано неверно.").to_owned());
                return;
            }
            let share = app.settings.habits.average_normals;
            app.busily(t!("Обработка"), move |app| {
                app.count_and_tidy("Слить близкие вершины", |p, v| classic::join_near(p, v, distance, share));
            });
        });
    }
}

/// Число, как его понимал старый редактор; `None` — это не число.
pub(super) fn number(text: &str) -> Option<f32> {
    text.trim().replace(',', ".").parse().ok().filter(|v: &f32| v.is_finite())
}
