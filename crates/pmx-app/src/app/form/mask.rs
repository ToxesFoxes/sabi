//! «Маскировка» прежнего вида: какие вершины видны и доступны выбору.

use super::tool::{Item, drop_rows, rows, stretch};
use super::*;
use crate::app::bridge::{joined, numbers};
use pmx_doc::places::Kept;

const SIZE: egui::Vec2 = vec2(209.0, 341.0);

/// По чему решают, что скрыто.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum MaskBy {
    Nothing,
    /// Видны вершины с номерами от и до.
    Range,
    /// Видны вершины, которые держатся на отмеченных костях.
    Bones,
    /// Видны вершины отмеченных морфов.
    Morphs,
    /// Видны вершины отмеченных материалов.
    #[default]
    Materials,
}

/// Что окно помнит между кадрами.
pub(in crate::app) struct Mask {
    by: MaskBy,
    range: [i32; 2],
    bones: Vec<bool>,
    morphs: Vec<bool>,
    materials: Vec<bool>,
    /// «Показ»: неотмеченные материалы не рисуются.
    parts: bool,
    /// Считать и кости, которые держат вершину слабее чем наполовину.
    weak: bool,
    /// Строка материала идёт за выбранными в 3D гранями.
    follow: bool,
    /// Выбранная строка костей выбирает кость и в 3D-виде.
    sync: bool,
    /// Выбранные строки материалов, костей и морфов.
    row: [Option<usize>; 3],
    /// По какому виду модели посчитана маска.
    of: (u64, usize),
    faces: u64,
    /// Сколько вершин и граней стало, когда построитель поставил вершину: пока их столько, она видна.
    built: Option<(usize, usize)>,
}

impl Default for Mask {
    fn default() -> Self {
        Self {
            by: MaskBy::Materials,
            range: [0; 2],
            bones: Vec::new(),
            morphs: Vec::new(),
            materials: Vec::new(),
            parts: true,
            weak: false,
            follow: true,
            sync: false,
            row: [None; 3],
            of: (0, 0),
            faces: 0,
            built: None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Wish {
    Run(&'static str),
    FromVertices,
    FromFaces,
    WithoutFaces,
    Follow,
    Weak,
    TakeBones,
    ResetBones,
    Sync,
    Again,
    Faces,
    NoFaces,
    Split,
    Move(bool),
    /// Отметить все материалы, снять все отметки или обратить их.
    Tick(Option<bool>),
    Erase(bool),
    SplitMorph,
}

impl Mask {
    fn fit(&mut self, p: &Pmx) {
        self.bones.resize(p.bones.len(), false);
        self.morphs.resize(p.morphs.len(), false);
        self.materials.resize(p.materials.len(), true);
    }

    /// Открыта другая модель: отметки переходят к ней по номерам. Отмеченного номера в ней нет — видно всё.
    fn carry(&mut self, p: &Pmx) {
        let lost = |list: &[bool], what: bool, count: usize| {
            list.iter().enumerate().filter(|(_, on)| **on == what).take(count).any(|(i, _)| i >= count)
        };
        if lost(&self.materials, false, p.materials.len())
            || lost(&self.bones, true, p.bones.len())
            || lost(&self.morphs, true, p.morphs.len())
        {
            self.by = MaskBy::Nothing;
        }
        self.fit(p);
    }

    /// Какие вершины остаются видны; `None` — все.
    fn shown(&self, p: &Pmx, kept: &Kept) -> Option<Vec<bool>> {
        let count = p.vertices.len();
        let on = |list: &[bool], i: usize| list.get(i).copied().unwrap_or(false);
        let of = |found: &mut dyn Iterator<Item = usize>| {
            let mut shown = vec![false; count];
            for vertex in found {
                if let Some(shown) = shown.get_mut(vertex) {
                    *shown = true;
                }
            }
            shown
        };
        match self.by {
            MaskBy::Nothing => None,
            MaskBy::Range => {
                let [from, to] = self.range;
                Some((0..count).map(|v| (from.min(to)..=from.max(to)).contains(&(v as i32))).collect())
            }
            MaskBy::Bones => {
                // Каждое место считается само по себе, и то, где вес нулевой, тоже.
                let held = |(i, v): (usize, &pmx::Vertex)| {
                    let places = kept.places(i, &v.skinning);
                    let holds = |(b, w): (i32, f32)| b >= 0 && (self.weak || w >= 0.5) && on(&self.bones, b as usize);
                    places.bones.into_iter().zip(places.weights).any(holds)
                };
                Some(p.vertices.iter().enumerate().map(held).collect())
            }
            MaskBy::Morphs => {
                let morphs = (0..p.morphs.len()).filter(|m| on(&self.morphs, *m));
                Some(of(&mut morphs.flat_map(|m| pmx_doc::morphs::vertices(p, m))))
            }
            MaskBy::Materials => {
                let faces = mesh::triangles(p).into_iter().filter(|t| t.material.is_some_and(|m| on(&self.materials, m)));
                Some(of(&mut faces.flat_map(|t| p.faces[t.start..t.start + 3].iter().map(|v| *v as usize))))
            }
        }
    }
}

/// Материалы этих граней по порядку.
fn materials_of(p: &Pmx, faces: &[usize]) -> Vec<usize> {
    let all = mesh::triangles(p);
    let found: std::collections::BTreeSet<usize> = faces.iter().filter_map(|n| all.get(*n)?.material).collect();
    found.into_iter().collect()
}

impl FormState {
    /// Маскировка снята: видны все вершины.
    pub fn forget_mask(&mut self) {
        self.mask.by = MaskBy::Nothing;
        self.mask.materials.fill(true);
    }
}

impl App {
    /// Скрыть то, что велит окно «Маскировка», и ничего сверх того.
    pub(in crate::app) fn apply_mask(&mut self) {
        let Some(model) = &mut self.model else { return };
        let (mask, p) = (&mut self.form.mask, model.doc.pmx());
        mask.fit(p);
        mask.built = None;
        model.kept.refresh(model.doc.revision(), p);
        let shown = mask.shown(p, &model.kept);
        let hides = mask.by == MaskBy::Materials && mask.parts;
        model.hidden = mask.materials.iter().map(|on| hides && !on).collect();
        mask.of = (model.faces_serial, p.vertices.len());
        let count = p.vertices.len();
        let masked = shown.as_ref().map_or_else(|| vec![false; count], |shown| shown.iter().map(|on| !on).collect());
        if masked == model.masked {
            return;
        }
        // Выбранные грани, у которых вершины остались видны, выбор сохраняют. PMX Editor здесь ошибался: номера
        // углов граней он искал среди номеров видимых вершин, и от выбора оставалась случайная часть.
        let faces = model.own_faces().map(|mut faces| {
            let all = mesh::triangles(p);
            let on = |v: &u32| shown.as_ref().is_none_or(|s| s.get(*v as usize).copied().unwrap_or(false));
            faces.retain(|n| all.get(*n).is_some_and(|t| p.faces[t.start..t.start + 3].iter().all(on)));
            faces
        });
        model.set_mask(masked);
        if let Some(faces) = faces {
            model.choose_faces(faces);
        }
    }

    /// Новая модель открывается с прежней маской.
    pub(in crate::app) fn carry_mask(&mut self) {
        let legacy = self.legacy();
        let Some(model) = self.model.as_ref().filter(|_| legacy) else { return };
        self.form.mask.carry(model.doc.pmx());
        self.apply_mask();
    }

    /// Новый вид вершины без граней не прячет; прежний, вернувшись, спрячет их снова.
    pub(in crate::app) fn show_loose(&mut self) {
        let mask = &mut self.form.mask;
        let Some(model) = self.model.as_mut().filter(|_| mask.by == MaskBy::Materials && mask.materials.iter().all(|on| *on)) else {
            return;
        };
        mask.of = (0, usize::MAX);
        let p = model.doc.pmx();
        let mut loose = vec![true; p.vertices.len()];
        p.faces.iter().for_each(|v| loose.get_mut(*v as usize).into_iter().for_each(|loose| *loose = false));
        let masked = model.masked.iter().zip(loose).map(|(masked, loose)| *masked && !loose).collect();
        model.set_mask(masked);
    }

    /// Построитель поставил вершину: она видна, хотя граней у неё ещё нет.
    pub(in crate::app) fn show_built(&mut self) {
        let Some(p) = self.model.as_ref().map(|m| m.doc.pmx()) else { return };
        self.form.mask.built = Some((p.vertices.len(), p.faces.len()));
    }

    /// Оставить видимыми только вершины этого морфа, как если бы его отметили в «Маскировке».
    pub(in crate::app) fn mask_to_morph(&mut self, morph: usize) {
        let count = self.model.as_ref().map_or(0, |m| m.doc.pmx().morphs.len());
        self.form.mask.by = MaskBy::Morphs;
        self.form.mask.morphs = (0..count).map(|m| m == morph).collect();
        self.apply_mask();
    }

    /// «Показать все вершины» редактора морфа: вид маски — «Все», а её номера снова нули.
    pub(in crate::app) fn show_every_vertex(&mut self) {
        (self.form.mask.by, self.form.mask.range) = (MaskBy::Nothing, [0; 2]);
        self.apply_mask();
    }

    /// Решает ли сейчас список материалов, что видно.
    pub(in crate::app) fn masks_materials(&self) -> bool {
        self.form.mask.by == MaskBy::Materials
    }

    /// Материалы, отмеченные в «Маскировке».
    pub(in crate::app) fn ticked_materials(&mut self) -> Vec<usize> {
        let Some(model) = &self.model else { return Vec::new() };
        self.form.mask.fit(model.doc.pmx());
        self.form.mask.materials.iter().enumerate().filter(|(_, on)| **on).map(|(i, _)| i).collect()
    }

    /// Отметить в «Маскировке» ровно эти материалы и прятать остальные.
    pub(in crate::app) fn mask_to_materials(&mut self, shown: Vec<bool>) {
        let mask = &mut self.form.mask;
        (mask.by, mask.parts, mask.materials) = (MaskBy::Materials, true, shown);
        self.apply_mask();
    }

    /// Показывать по отметкам материалов, какими бы они ни были, или показывать всё.
    pub(in crate::app) fn switch_materials(&mut self, on: bool) {
        let mask = &mut self.form.mask;
        (mask.by, mask.parts) = (if on { MaskBy::Materials } else { MaskBy::Nothing }, on);
        self.apply_mask();
    }

    /// Отметить все материалы, если прячут именно по ним.
    pub(in crate::app) fn tick_all_materials(&mut self) {
        let mask = &mut self.form.mask;
        if mask.by == MaskBy::Materials && mask.parts {
            mask.materials.fill(true);
            self.apply_mask();
        }
    }

    /// Держать маску в согласии с моделью и строку материала — с гранями, выбранными в 3D.
    pub(in crate::app) fn follow_mask(&mut self, ctx: &egui::Context) {
        let legacy = self.legacy();
        if let Some(model) = &mut self.model {
            model.follow_names(legacy);
        }
        if !legacy {
            return;
        }
        let faces_on = self.view.kinds[1];
        let Some(model) = &mut self.model else { return };
        let (mask, p) = (&mut self.form.mask, model.doc.pmx());
        // Материалы прячут и другие окна: отметки — всегда то, что видно.
        if mask.by == MaskBy::Materials && mask.parts && model.hidden.len() == p.materials.len() {
            mask.materials = model.hidden.iter().map(|h| !h).collect();
        }
        if self.dialogs.mask && mask.follow && faces_on && mask.faces != model.selection_version {
            mask.faces = model.selection_version;
            if let Some(first) = materials_of(p, &model.chosen_faces()).first() {
                mask.row[0] = Some(*first);
            }
        }
        if mask.built == Some((p.vertices.len(), p.faces.len())) {
            mask.of = (model.faces_serial, p.vertices.len());
        }
        if !ctx.input(|i| i.pointer.any_down()) {
            self.renew_mask();
        }
    }

    /// Пересчитать маску, если грани или число вершин с прошлого раза изменились. Правка к этому времени
    /// уже назвала новый выбор, и он остаётся, даже если граней у вершин больше нет.
    fn renew_mask(&mut self) {
        let Some(model) = &self.model else { return };
        let mask = &self.form.mask;
        if mask.by == MaskBy::Nothing || mask.of == (model.faces_serial, model.doc.pmx().vertices.len()) {
            return;
        }
        let (vertices, faces) = (model.selected_vertices(), model.own_faces());
        self.apply_mask();
        let Some(model) = &mut self.model else { return };
        if model.selected_vertices() != vertices {
            model.select_vertices(vertices, SelectMode::Replace);
        }
        if let Some(faces) = faces.filter(|faces| model.chosen_faces() != *faces) {
            model.choose_faces(faces);
        }
    }

    pub(in crate::app) fn old_mask(&mut self, ctx: &egui::Context) {
        let (mut open, mut wish, mut changed, mut bone) = (true, None, false, None);
        let undo = [self.undo_name().is_some(), self.redo_name().is_some()];
        let Some(model) = &mut self.model else { return };
        let mask = &mut self.form.mask;
        let p = model.doc.pmx();
        mask.fit(p);
        let vertices = model.vertex_selection.contains(&true);
        let count = p.materials.len();
        let ticked = mask.materials.iter().filter(|on| **on).count();
        let row = mask.row[0].filter(|row| *row < count);
        let edit = [
            Item::Row("Отменить|U", "Ctrl+Z", None, undo[0], Wish::Run("Отменить")),
            Item::Row("Вернуть|R", "Ctrl+Y", None, undo[1], Wish::Run("Повторить")),
            Item::Line,
            Item::Row("Выбрать из вершин|V", "Ctrl+W", None, true, Wish::FromVertices),
            Item::Row("Выбрать из полигонов|F", "Ctrl+Q", None, true, Wish::FromFaces),
            Item::Line,
            Item::Row("Исключить выбор из полигонов|E", "Ctrl+X", None, true, Wish::WithoutFaces),
            Item::Row("Автовыделение материала из полигонов|S", "Ctrl+F", Some(mask.follow), true, Wish::Follow),
        ];
        let bones = [
            Item::Row("Обновить список|U", "Ctrl+U", None, true, Wish::Again),
            Item::Row("Включать под влиянием|W", "", Some(mask.weak), true, Wish::Weak),
            Item::Line,
            Item::Row("Выбрать из выделения|L", "", None, true, Wish::TakeBones),
            Item::Row("Сброс|I", "", None, true, Wish::ResetBones),
            Item::Line,
            Item::Row("Синхронизировать выбор|S", "", Some(mask.sync), true, Wish::Sync),
        ];
        let of_material = [
            Item::Row("Выделить полигоны|F", "Ctrl+F", None, ticked > 0, Wish::Faces),
            Item::Row("Отменить выбор|I", "Ctrl+Q", None, true, Wish::NoFaces),
            Item::Line,
            Item::Row("Разделить на новый материал|S", "Ctrl+S", None, ticked == 1 && vertices, Wish::Split),
            Item::Line,
            Item::Row("Поднять|U", "Ctrl+Up", None, row.is_some_and(|r| r > 0), Wish::Move(true)),
            Item::Row("Опустить|D", "Ctrl+Down", None, row.is_some_and(|r| r + 1 < count), Wish::Move(false)),
            Item::Line,
            Item::Row("Выбрать всё|A", "Ctrl+A", None, true, Wish::Tick(Some(true))),
            Item::Row("Отменить выбор|B", "Ctrl+C", None, true, Wish::Tick(Some(false))),
            Item::Row("Инвертировать выбор|R", "Ctrl+R", None, true, Wish::Tick(None)),
            Item::Line,
            Item::Row("Удалить выбранный материал|P", "Ctrl+P", None, ticked > 0, Wish::Erase(false)),
            Item::Row("Удалить скрытые части материала|V", "Ctrl+U", None, mask.parts && ticked < count, Wish::Erase(true)),
        ];
        let one = mask.morphs.iter().filter(|on| **on).count() == 1;
        let of_morph = [Item::Row("Разделить на новый морф|S", "Ctrl+S", None, one && vertices, Wish::SplitMorph)];
        stretch(ctx, t!("Маскировка"), SIZE, &mut open, |f, size| {
            // Клавиши меню списка главнее, пока в списке работали последним.
            let list = [t!("Материалы маски"), t!("Морфы маски")].map(|name| f.c.in_list(name));
            match mask.by {
                MaskBy::Materials if list[0] => f.hot(&of_material, &mut wish),
                MaskBy::Morphs if list[1] => f.hot(&of_morph, &mut wish),
                _ => {}
            }
            f.hot(&edit, &mut wish);
            f.hot(&bones, &mut wish);
            f.menus(size.x, |ui| {
                drop_rows(ui, "Правка|E", &edit, &mut wish);
                drop_rows(ui, "Кости|B", &bones, &mut wish);
            });
            for (x, y, w, title, by) in [
                (5.0, 28.0, 110.0, t!("Нормально"), MaskBy::Nothing),
                (5.0, 50.0, 58.0, t!("↔"), MaskBy::Range),
                (5.0, 72.0, 110.0, t!("Вес"), MaskBy::Bones),
                (126.0, 72.0, 80.0, t!("Морф"), MaskBy::Morphs),
                (5.0, 94.0, 58.0, t!("Матер"), MaskBy::Materials),
            ] {
                if f.radio(x, y, w, title, mask.by == by) {
                    mask.by = by;
                    changed = true;
                }
            }
            // Маска следует за каждой набранной цифрой.
            f.c.live = true;
            f.when(mask.by == MaskBy::Range, |f| {
                for (n, (x, name)) in [(66.0, t!("Маска: от вершины")), (146.0, t!("Маска: до вершины"))].into_iter().enumerate()
                {
                    if let Some(v) = f.int(name, x, 49.0, 53.0, mask.range[n]) {
                        mask.range[n] = v;
                        changed = true;
                    }
                }
            });
            f.c.live = false;
            f.label(125.0, 53.0, 20.0, t!("до"));
            f.when(mask.by == MaskBy::Materials, |f| {
                if f.toggle(66.0, 92.0, 53.0, 22.0, t!("Показ"), mask.parts) {
                    mask.parts ^= true;
                    changed = true;
                }
                for (x, sign, what) in
                    [(123.0, "+", Wish::Tick(Some(true))), (150.0, "-", Wish::Tick(None)), (177.0, "±", Wish::WithoutFaces)]
                {
                    if f.press(x, 92.0, 26.0, 23.0, sign) {
                        wish = Some(what);
                    }
                }
            });
            let rect = f.at(13.0, 118.0, 185.0 + size.x - SIZE.x, 214.0 + size.y - SIZE.y);
            let named = |names: &mut dyn Iterator<Item = &str>| -> Vec<String> {
                names.enumerate().map(|(i, name)| format!("{i}: {name}")).collect()
            };
            let (kind, name, names, list) = match mask.by {
                MaskBy::Bones => (1, t!("Кости маски"), named(&mut p.bones.iter().map(|b| b.name.as_str())), &mut mask.bones),
                MaskBy::Morphs => (2, t!("Морфы маски"), named(&mut p.morphs.iter().map(|m| m.name.as_str())), &mut mask.morphs),
                _ => (0, t!("Материалы маски"), named(&mut p.materials.iter().map(|m| m.name.as_str())), &mut mask.materials),
            };
            let mut menu = |ui: &mut Ui| rows(ui, if kind == 0 { &of_material[..] } else { &of_morph[..] }, &mut wish);
            let menu: Option<&mut dyn FnMut(&mut Ui)> = if kind == 1 { None } else { Some(&mut menu) };
            f.when(!matches!(mask.by, MaskBy::Nothing | MaskBy::Range), |f| {
                let Some((i, tick)) = f.checks(name, rect, &names, &|i| list[i], mask.row[kind], menu) else { return };
                if tick {
                    list[i] ^= true;
                    changed = true;
                }
                mask.row[kind] = Some(i);
                bone = (kind == 1 && mask.sync).then_some(i);
            });
        });
        self.dialogs.mask = open;
        if let Some(bone) = bone {
            model.selection.bone.set(Some(bone));
        }
        if changed {
            self.apply_mask();
        }
        if let Some(wish) = wish {
            self.mask_wish(wish, ctx);
        }
    }

    /// Вопрос плагина о «Маскировке»; `new` меняет ответ.
    pub(in crate::app) fn mask_words(&mut self, what: &str, new: Option<&str>) -> Option<String> {
        const ORDER: [MaskBy; 5] = [MaskBy::Nothing, MaskBy::Range, MaskBy::Materials, MaskBy::Bones, MaskBy::Morphs];
        let model = self.model.as_mut()?;
        let (mask, p) = (&mut self.form.mask, model.doc.pmx());
        mask.fit(p);
        let numbers = new.map(numbers::<i64>);
        let first = numbers.as_ref().and_then(|n| n.first().copied());
        let (what, kind) = what.split_once(':').unwrap_or((what, ""));
        let kind = ["materials", "bones", "morphs"].iter().position(|k| *k == kind);
        let mut changed = false;
        let answer = match (what, kind) {
            ("object", _) => {
                if let Some(by) = first.and_then(|n| ORDER.get(usize::try_from(n).ok()?)) {
                    (mask.by, changed) = (*by, true);
                }
                ORDER.iter().position(|by| *by == mask.by).unwrap_or(0).to_string()
            }
            ("from" | "to", _) => {
                let end = &mut mask.range[usize::from(what == "to")];
                if let Some(n) = first {
                    (*end, changed) = (n.clamp(i32::MIN.into(), i32::MAX.into()) as i32, true);
                }
                end.to_string()
            }
            ("parts", _) => {
                if let Some(n) = first {
                    (mask.parts, changed) = (n != 0, true);
                }
                u8::from(mask.parts).to_string()
            }
            ("sync", _) => {
                mask.sync = first.map_or(mask.sync, |n| n != 0);
                u8::from(mask.sync).to_string()
            }
            ("row", Some(kind)) => {
                let count = [p.materials.len(), p.bones.len(), p.morphs.len()][kind];
                if let Some(n) = first {
                    mask.row[kind] = usize::try_from(n).ok().filter(|n| *n < count);
                    if let Some(bone) = mask.row[1].filter(|_| kind == 1 && mask.sync) {
                        model.selection.bone.set(Some(bone));
                    }
                }
                mask.row[kind].filter(|n| *n < count).map_or_else(|| "-1".to_owned(), |n| n.to_string())
            }
            ("checks", Some(kind)) => {
                let list = match kind {
                    0 => &mut mask.materials,
                    1 => &mut mask.bones,
                    _ => &mut mask.morphs,
                };
                if let Some(picked) = numbers {
                    list.fill(false);
                    // На неверном номере старый редактор останавливался.
                    for n in picked {
                        let Some(on) = usize::try_from(n).ok().and_then(|n| list.get_mut(n)) else { break };
                        *on = true;
                    }
                    changed = true;
                }
                joined(list.iter().enumerate().filter(|(_, on)| **on).map(|(i, _)| i))
            }
            _ => return None,
        };
        if changed {
            self.apply_mask();
        }
        Some(answer)
    }

    fn mask_wish(&mut self, wish: Wish, ctx: &egui::Context) {
        let Some(model) = &mut self.model else { return };
        let (mask, p) = (&mut self.form.mask, model.doc.pmx());
        match wish {
            Wish::Run(title) => {
                self.run_command(title, ctx);
                return;
            }
            Wish::Follow => return mask.follow ^= true,
            Wish::Sync => return mask.sync ^= true,
            Wish::Weak => mask.weak ^= true,
            // PMX Editor здесь ошибался: отметки костей пропадали, а маска держалась на прежних.
            Wish::Again => {}
            Wish::FromVertices | Wish::FromFaces | Wish::WithoutFaces => {
                let faces = if wish == Wish::FromVertices {
                    // Годится грань, у которой выбрана хотя бы одна вершина.
                    let chosen = |v: &u32| model.vertex_selection.get(*v as usize).copied().unwrap_or(false);
                    let all = mesh::triangles(p);
                    (0..all.len()).filter(|n| p.faces[all[*n].start..all[*n].start + 3].iter().any(chosen)).collect()
                } else {
                    model.chosen_faces()
                };
                if faces.is_empty() {
                    return;
                }
                let found = materials_of(p, &faces);
                for (i, on) in mask.materials.iter_mut().enumerate() {
                    *on = if wish == Wish::WithoutFaces { *on && !found.contains(&i) } else { found.contains(&i) };
                }
                mask.by = MaskBy::Materials;
            }
            Wish::TakeBones => {
                let chosen = model.selection.bone.all();
                if chosen.is_empty() {
                    return;
                }
                mask.bones.iter_mut().enumerate().for_each(|(i, on)| *on = chosen.contains(&i));
            }
            Wish::ResetBones => mask.bones.fill(false),
            Wish::Tick(what) => mask.materials.iter_mut().for_each(|on| *on = what.unwrap_or(!*on)),
            Wish::Faces => {
                let on = |m: Option<usize>| m.is_some_and(|m| mask.materials.get(m).copied().unwrap_or(false));
                let faces = mesh::triangles(p).iter().enumerate().filter(|(_, t)| on(t.material)).map(|(n, _)| n).collect();
                return model.choose_faces(faces);
            }
            Wish::NoFaces => return model.choose_faces(Vec::new()),
            Wish::Split => {
                let question = t!("Разбивка выделения в новый материал. Продолжить?");
                return self.confirm(question, ctx, |a, _| a.split_masked());
            }
            Wish::SplitMorph => {
                let question = t!("Разделение выделенного диапазона в новой вершине морфом. Продолжить?");
                return self.confirm(question, ctx, |a, _| {
                    let vertices = a.model.as_ref().map(|m| m.selected_vertices()).unwrap_or_default();
                    let Some(morph) = a.form.mask.morphs.iter().position(|on| *on) else { return };
                    a.edit("Разделить морф", Sections::MORPHS | Sections::FRAMES, |p| {
                        pmx_doc::morphs::combine::split_classic(p, morph, &vertices);
                    });
                });
            }
            Wish::Move(up) => {
                let Some(row) = mask.row[0] else { return };
                mask.row[0] = Some(if up { row.saturating_sub(1) } else { row + 1 });
                let action = if up { ListAction::Up } else { ListAction::Down };
                return self.with_materials(vec![row], |a| a.list_action(List::Materials, action));
            }
            Wish::Erase(hidden) => {
                let question = if hidden {
                    t!("Удалить материалы, которых сейчас не видно?")
                } else {
                    t!("Удалить отмеченные материалы?")
                };
                return self.confirm(question, ctx, move |a, _| a.erase_masked(hidden));
            }
        }
        self.apply_mask();
    }

    /// Правка списка материалов, после которой их выбор остаётся прежним.
    fn with_materials(&mut self, chosen: Vec<usize>, act: impl FnOnce(&mut Self)) {
        let Some(model) = &mut self.model else { return };
        let before = std::mem::take(&mut model.selection.material);
        model.selection.material.set_many(chosen, None);
        act(self);
        let Some(model) = &mut self.model else { return };
        model.selection.material = before;
        model.selection.material.truncate(model.doc.pmx().materials.len());
    }

    /// Грани отмеченного материала, у которых выбраны все вершины, — в новый материал.
    fn split_masked(&mut self) {
        let Some(at) = self.form.mask.materials.iter().position(|on| *on) else { return };
        let Some(model) = &mut self.model else { return };
        let p = model.doc.pmx();
        let all = mesh::triangles(p);
        let mut faces = mesh::selected_triangles(p, &model.vertex_selection);
        faces.retain(|n| all[*n].material == Some(at));
        let made = model.doc.edit("Отделить в новый материал", mesh::SECTIONS, |p| {
            let made = pmx_doc::ops::classic::split_material(p, at, &faces);
            if let Some(new) = made {
                t!("Новый").clone_into(&mut p.materials[new].name);
            }
            made
        });
        // Новый материал отмечен и виден. PMX Editor здесь ошибался: отметки он возвращал по прежним номерам,
        // и вместо отделённого показывал последний материал списка.
        if let Some(new) = made {
            self.form.mask.materials.insert(new, true);
        }
        model.reconcile();
        self.apply_mask();
    }

    /// Удалить материалы вместе с вершинами, которые больше никому не нужны, и опустевшими морфами.
    fn erase_masked(&mut self, hidden: bool) {
        let gone: Vec<usize> = self.form.mask.materials.iter().enumerate().filter(|(_, on)| **on != hidden).map(|(i, _)| i).collect();
        if gone.is_empty() {
            return;
        }
        let Some(model) = &mut self.model else { return };
        model.selection.material.set_many(gone, None);
        let morphs = self.drop_materials();
        let count = self.document().map_or(0, |d| d.pmx().materials.len());
        let mask = &mut self.form.mask;
        // Перечитав списки, старый редактор искал в них прежние номера. Номер за концом списка
        // снимал маску, и после удаления отмеченных оставшееся было видно, хотя отметок нет.
        let lost = mask.materials.iter().rposition(|on| !on).is_some_and(|last| last >= count);
        if !hidden && lost {
            mask.by = MaskBy::Nothing;
        }
        mask.materials = vec![hidden; count];
        let Some(model) = &mut self.model else { return };
        model.reconcile();
        self.apply_mask();
        if morphs > 0 {
            self.result(t!("Удалено и морфов: {}", morphs));
        }
    }
}
