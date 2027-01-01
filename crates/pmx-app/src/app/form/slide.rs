//! «Регулятор морфа» и «PoseSlider» прежнего вида.

use std::collections::{HashMap, HashSet};

use mmd_format::vpd::{Vpd, VpdBone};
use pmx_render::glam::{Quat, Vec3};

use super::tool::{Item, drop_menu, drop_rows, rows, stretch, stretch_as, sub};
use super::*;

const ROW: f32 = 20.0;
const GROUPS: &str = "[MSGROUP]";

#[derive(Default)]
pub(in crate::app) struct Slides {
    page: usize,
    top: f32,
    /// Отмеченные ползунки: вкладка и морф.
    marked: HashSet<(usize, usize)>,
    /// Числа, набранные в полях: поле хранит их как есть, а сдвинутое ползунком — с двумя знаками.
    typed: HashMap<String, f32>,
    poses: Between,
}

/// Две позы, между которыми ходят ползунки: общий и свой у каждой кости.
struct Between {
    /// Поза, которой ещё не дали, — стойка без движения.
    a: Option<Vpd>,
    b: Option<Vpd>,
    parts: Vec<Part>,
    master: f32,
    sync: bool,
    top: f32,
    path: Option<PathBuf>,
}

impl Default for Between {
    fn default() -> Self {
        Self { a: None, b: None, parts: Vec::new(), master: 0.0, sync: true, top: 0.0, path: None }
    }
}

/// То, чем позы различаются.
#[derive(Clone, Debug, PartialEq)]
struct Part {
    name: String,
    ends: Ends,
    /// Доля от А до Б.
    share: f32,
    marked: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Ends {
    Morph(f32, f32),
    Bone([[f32; 3]; 2], [[f32; 4]; 2]),
}

/// Поза, в которой названы все кости и морфы модели.
fn whole(p: &Pmx, vpd: Option<&Vpd>) -> Vpd {
    let mut all = vpd.cloned().unwrap_or_default();
    for bone in &p.bones {
        if !all.bones.iter().any(|b| b.name == bone.name) {
            all.bones.push(VpdBone { name: bone.name.clone(), translation: [0.0; 3], rotation: [0.0, 0.0, 0.0, 1.0] });
        }
    }
    for morph in &p.morphs {
        if !all.morphs.iter().any(|m| m.0 == morph.name) {
            all.morphs.push((morph.name.clone(), 0.0));
        }
    }
    all
}

impl Between {
    /// Перечислить строки заново для другой или изменившейся модели, не сдвинув ползунков.
    fn renew(&mut self, p: &Pmx) {
        let kind = |ends: Ends| matches!(ends, Ends::Morph(..));
        let (had, top) = (std::mem::take(&mut self.parts), self.top);
        // Стойка запоминается с именами нынешней модели: строка переименованной потом кости остаётся.
        for pose in [&mut self.a, &mut self.b] {
            pose.get_or_insert_with(|| whole(p, None));
        }
        self.refresh(p);
        for part in &mut self.parts {
            if let Some(old) = had.iter().find(|old| old.name == part.name && kind(old.ends) == kind(part.ends)) {
                part.share = old.share;
            }
        }
        self.top = top;
    }

    /// Перечислить то, что есть в обеих позах и в них различается.
    fn refresh(&mut self, p: &Pmx) {
        let [a, b] = [&self.a, &self.b].map(|pose| pose.clone().unwrap_or_else(|| whole(p, None)));
        let mut parts: Vec<Part> = Vec::new();
        let mut add = |name: &String, ends: Ends| {
            if !name.is_empty()
                && !parts.iter().any(|p| p.name == *name && matches!(p.ends, Ends::Morph(..)) == matches!(ends, Ends::Morph(..)))
            {
                parts.push(Part { name: name.clone(), ends, share: 0.0, marked: false });
            }
        };
        for (name, to) in &b.morphs {
            let from = a.morphs.iter().find(|m| m.0 == *name).map(|m| m.1);
            if let Some(from) = from.filter(|from| from != to) {
                add(name, Ends::Morph(from, *to));
            }
        }
        for to in &b.bones {
            let from = a.bones.iter().find(|b| b.name == to.name);
            if let Some(from) = from.filter(|f| f.translation != to.translation || f.rotation != to.rotation) {
                add(&to.name, Ends::Bone([from.translation, to.translation], [from.rotation, to.rotation]));
            }
        }
        (self.parts, self.top) = (parts, 0.0);
    }

    /// Разнести общий ползунок по строкам. Без отметок за ним идут все; с отметками —
    /// отмеченные, а без синхронизации, наоборот, остальные.
    fn follow(&mut self, sync: bool) {
        let some = self.parts.iter().any(|p| p.marked);
        let master = self.master;
        self.parts.iter_mut().filter(|p| !some || p.marked == sync).for_each(|p| p.share = master);
    }

    /// Различаются ли позы хоть одной костью: без этого PMX Editor их не сохраняет.
    fn moves_bones(&self) -> bool {
        self.parts.iter().any(|p| matches!(p.ends, Ends::Bone(..)))
    }

    /// Текст файла `.spd`: сначала кости, затем морфы, по две строки на каждое имя.
    fn to_text(&self) -> String {
        let join = |all: &[f32]| all.iter().map(f32::to_string).collect::<Vec<_>>().join(",");
        let mut lines = (String::new(), String::new());
        for part in &self.parts {
            let (to, row) = match part.ends {
                Ends::Bone([ta, tb], [ra, rb]) => (&mut lines.0, join(&[ta.as_slice(), &tb, &ra, &rb].concat())),
                Ends::Morph(a, b) => (&mut lines.1, join(&[a, b])),
            };
            *to += &format!("\"{}\"\r\n{row}\r\n", part.name);
        }
        format!("[SPD2]\r\n{}{}", lines.0, lines.1)
    }

    fn from_text(text: &str) -> Option<Self> {
        let mut lines = text.trim_start_matches('\u{feff}').lines().map(str::trim).filter(|l| !l.is_empty());
        lines.next().filter(|l| ["[SPD]", "[SPD2]"].contains(l))?;
        let (mut morphs, mut bones) = (Vec::new(), Vec::new());
        while let (Some(name), Some(row)) = (lines.next(), lines.next()) {
            let name = name.trim_matches('"').to_owned();
            let v: Vec<f32> = row.split(',').filter_map(|v| v.trim().parse().ok()).filter(|v: &f32| v.is_finite()).collect();
            let part = |ends| Part { name, ends, share: 0.0, marked: false };
            match v[..] {
                [a, b] => morphs.push(part(Ends::Morph(a, b))),
                [ax, ay, az, bx, by, bz, a0, a1, a2, a3, b0, b1, b2, b3] => {
                    bones.push(part(Ends::Bone([[ax, ay, az], [bx, by, bz]], [[a0, a1, a2, a3], [b0, b1, b2, b3]])));
                }
                _ => {}
            }
        }
        morphs.extend(bones);
        let [a, b] = [0, 1].map(|end| {
            let mut pose = Vpd::default();
            for part in &morphs {
                match part.ends {
                    Ends::Morph(a, b) => pose.morphs.push((part.name.clone(), [a, b][end])),
                    Ends::Bone(t, r) => pose.bones.push(VpdBone { name: part.name.clone(), translation: t[end], rotation: r[end] }),
                }
            }
            Some(pose)
        });
        Some(Self { a, b, parts: morphs, ..Self::default() })
    }
}

/// Что показать в строке с ползунком.
struct Line<'l> {
    key: &'l str,
    name: &'l str,
    value: f32,
    marked: bool,
    /// Можно ли двигать; галочка доступна и без этого.
    free: bool,
}

/// Строка с галочкой, именем, ползунком и полем. Возвращает новое значение и щёлкнули ли галочку.
fn slide(f: &mut Form<'_>, (x, y, w): (f32, f32, f32), line: &Line, typed: &mut HashMap<String, f32>) -> (Option<f32>, bool) {
    let Line { key, name, value, marked, free } = *line;
    let ticked = f.check(x + 3.0, y + 2.0, 15.0, "", marked);
    if let Some(mark) = &f.c.last {
        mark.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, marked, t!("Отметка: {}", key)));
    }
    let mut new = None;
    f.when(free, |f| {
        let ink = if f.live() { Color32::BLACK } else { Color32::from_gray(130) };
        f.name_in(x + 24.0, y + 3.0, 96.0, name, ink);
        let track = (x + 121.0, y + 1.0, w - 163.0, 18.0);
        new = drag_or_type(f, [&t!("Морф {}", key), &t!("Сила: {}", key)], track, (x + w - 42.0, y), value, typed);
    });
    (new, ticked)
}

/// Ползунок от 0 до 1 и поле при нём. За края выходит только набранное в поле.
fn drag_or_type(
    f: &mut Form<'_>,
    [track, field]: [&str; 2],
    place: (f32, f32, f32, f32),
    (x, y): (f32, f32),
    value: f32,
    typed: &mut HashMap<String, f32>,
) -> Option<f32> {
    let text = if typed.get(field) == Some(&value) { number(value) } else { format!("{value:.2}") };
    if let Some(v) = f.track(track, place, value.clamp(0.0, 1.0), (0.0, 1.0)) {
        typed.remove(field);
        return Some(hundredths(v));
    }
    let v = f.num_as(field, x, y, 40.0, text)?;
    typed.insert(field.to_owned(), v);
    Some(v)
}

fn hundredths(v: f32) -> f32 {
    (v * 100.0).round() / 100.0
}

/// Прокрутка строк: полоса справа, когда они не помещаются, и колесо мыши. Возвращает
/// первую видимую строку, число видимых и ширину, которая им осталась.
fn scroll(f: &mut Form<'_>, name: &str, (x, y, w, h): (f32, f32, f32, f32), count: usize, top: &mut f32) -> (usize, usize, f32) {
    let fit = (h / ROW).floor().max(1.0);
    if count as f32 <= fit {
        *top = 0.0;
        return (0, count, w);
    }
    let bar = f.at(x + w - 17.0, y, 17.0, h);
    if let Some(v) = f.c.scrollbar(name, bar, *top, fit, count as f32) {
        *top = v;
    }
    let area = f.at(x, y, w, h);
    if f.c.ui.rect_contains_pointer(area) {
        *top -= f.c.ui.input(|i| i.smooth_scroll_delta().y) / ROW;
    }
    *top = top.clamp(0.0, count as f32 - fit);
    (top.round() as usize, fit as usize, w - 17.0)
}

/// Морфы вкладки. На общей — все, как в модели; на остальных — те, что стоят в рамках
/// отображения, в порядке рамок: брови, глаза, губы, другое.
fn on_page(page: usize, p: &Pmx) -> Vec<usize> {
    use pmx::MorphPanel::{Eye, Eyebrow, Mouth, Other};
    let Some(panel) = page.checked_sub(1).map(|n| [Eyebrow, Eye, Mouth, Other][n.min(3)]) else {
        return (0..p.morphs.len()).collect();
    };
    let mut found = Vec::new();
    for item in p.display_frames.iter().flat_map(|frame| &frame.items) {
        let pmx::FrameItem::Morph(index) = *item else { continue };
        let Ok(index) = usize::try_from(index) else { continue };
        if p.morphs.get(index).is_some_and(|m| m.panel == panel) && !found.contains(&index) {
            found.push(index);
        }
    }
    found
}

/// Похож ли брошенный в окно файл на группы морфов: другие PMX Editor пропускает молча.
fn is_group(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("txt"))
        && std::fs::read(path).is_ok_and(|bytes| groups_in(&String::from_utf8_lossy(&bytes)).is_some())
}

/// Строки с группами, если это файл с ними.
fn groups_in(text: &str) -> Option<std::str::Lines<'_>> {
    let mut lines = text.trim_start_matches('\u{feff}').lines();
    lines.next().filter(|l| *l == GROUPS)?;
    Some(lines)
}

#[derive(Clone, Copy)]
enum MorphWish {
    Clear,
    Undo,
    Redo,
    Mark(bool),
    Load,
    Save,
    Set(f32),
}

#[derive(Clone, Copy)]
enum PoseWish {
    Open,
    Save,
    Load(bool),
    Sync,
    Init,
    Undo,
    Redo,
    Take(bool),
    Unmark,
    Swap,
}

impl App {
    /// Ползунки морфов по панелям. Отмеченные на открытой вкладке ходят вместе.
    pub(in crate::app) fn old_morphs(&mut self, ctx: &egui::Context) {
        if !self.dialogs.morphs || !self.legacy() {
            return;
        }
        let (undo, redo) = (self.undo_name().is_some(), self.redo_name().is_some());
        let Some(model) = &mut self.model else { return };
        let (mut open, mut wish, mut moved, mut dropped) = (true, None, None, None);
        let s = &mut self.form.slides;
        stretch(ctx, t!("Регулятор морфа"), vec2(246.0, 334.0), &mut open, |f, size| {
            use MorphWish::*;
            let head = [
                Item::Row("Сброс|I", "", None, true, Clear),
                Item::Line,
                Item::Row("Отменить|U", "Ctrl+Z", None, undo, Undo),
                Item::Row("Вернуть|R", "Ctrl+Y", None, redo, Redo),
                Item::Line,
                Item::Row("Выбрать всё|G", "", None, true, Mark(true)),
                Item::Row("Снять выбор|R", "Ctrl+Q", None, true, Mark(false)),
                Item::Line,
                Item::Row("Загрузить группу…|L", "", None, true, Load),
                Item::Row("Сохранить группу…|S", "", None, true, Save),
                Item::Line,
            ];
            let values = [
                Item::Row("0|0", "Ctrl+Left", None, true, Set(0.0)),
                Item::Row("0.25|2", "", None, true, Set(0.25)),
                Item::Row("0.5|5", "Ctrl+Up", None, true, Set(0.5)),
                Item::Row("0.75|7", "", None, true, Set(0.75)),
                Item::Row("1|1", "Ctrl+Right", None, true, Set(1.0)),
            ];
            f.menus(size.x, |ui| {
                drop_menu(ui, "Правка|E", |ui| {
                    rows(ui, &head, &mut wish);
                    sub(ui, "Применить значение|C", |ui| rows(ui, &values, &mut wish));
                });
            });
            f.hot(&head, &mut wish);
            f.hot(&values, &mut wish);
            let rect = f.at(0.0, 26.0, size.x, size.y - 26.0);
            let before = s.page;
            f.tabs(rect, &[t!("Все"), t!("Брови"), t!("Глаза"), t!("Губы"), t!("Другое")], &mut s.page);
            if before != s.page {
                s.top = 0.0;
            }
            let morphs = &model.doc.pmx().morphs;
            let shown = on_page(s.page, model.doc.pmx());
            let area = (7.0, 51.0, size.x - 14.0, size.y - 58.0);
            let (first, fit, w) = scroll(f, "ползунки морфов", area, shown.len(), &mut s.top);
            for (row, morph) in shown.into_iter().skip(first).take(fit).enumerate() {
                let (name, own) = (&morphs[morph].name, (s.page, morph));
                let value = model.morph_weights.get(morph).copied().unwrap_or(0.0);
                let line = Line { key: name, name, value, marked: s.marked.contains(&own), free: true };
                let (new, ticked) = slide(f, (7.0, 51.0 + ROW * row as f32, w), &line, &mut s.typed);
                if ticked && !s.marked.remove(&own) {
                    s.marked.insert(own);
                }
                moved = new.map(|v| (morph, v)).or(moved);
            }
            dropped = f.c.ui.input(|i| i.raw.dropped_files.first().map(|d| d.path().to_owned()));
        });
        let page = s.page;
        let marked: Vec<usize> = s.marked.iter().filter(|m| m.0 == page).map(|m| m.1).collect();
        self.dialogs.morphs = open;
        if let Some((morph, v)) = moved {
            self.enter_pose();
            if marked.contains(&morph) {
                marked.iter().for_each(|m| self.set_morph_weight(*m, hundredths(v)));
            } else {
                self.set_morph_weight(morph, v);
            }
        }
        if let Some(path) = dropped.filter(|path| is_group(path)) {
            self.load_morph_group(&path);
        }
        let files = || sabi_ui::files::FileDialog::new().add_filter(t!("Текстовые файлы"), &["txt"]).add_filter(t!("Все файлы"), &["*"]);
        match wish {
            Some(MorphWish::Clear) => {
                self.enter_pose();
                self.model.iter_mut().for_each(|m| m.morph_weights.fill(0.0));
            }
            Some(MorphWish::Undo) => drop(self.run_command("Отменить", ctx)),
            Some(MorphWish::Redo) => drop(self.run_command("Повторить", ctx)),
            Some(MorphWish::Mark(on)) => {
                let Some(model) = &self.model else { return };
                let s = &mut self.form.slides;
                s.marked.retain(|m| m.0 != page);
                if on {
                    s.marked.extend(on_page(page, model.doc.pmx()).into_iter().map(|i| (page, i)));
                }
            }
            Some(MorphWish::Load) => {
                if let Some(path) = files().pick_file() {
                    self.load_morph_group(&path);
                }
            }
            Some(MorphWish::Save) => {
                let text = self.morph_group();
                if let Some(path) = files().save_file()
                    && let Err(e) = std::fs::write(&path, text)
                {
                    self.error = Some(format!("{}: {e}", file_name(&path)));
                }
            }
            Some(MorphWish::Set(v)) if !marked.is_empty() => {
                self.enter_pose();
                marked.into_iter().for_each(|m| self.set_morph_weight(m, v));
            }
            _ => {}
        }
    }

    /// Имена отмеченных морфов: по строке на вкладку.
    fn morph_group(&self) -> String {
        let Some(p) = self.model.as_ref().map(|m| m.doc.pmx()) else { return String::new() };
        let marked = &self.form.slides.marked;
        let line = |page: usize| {
            let own = on_page(page, p).into_iter().filter(|i| marked.contains(&(page, *i)));
            own.map(|i| p.morphs[i].name.as_str()).filter(|name| !name.is_empty()).collect::<Vec<_>>().join(",")
        };
        let lines: Vec<String> = std::iter::once(GROUPS.to_owned()).chain((0..5).map(line)).collect();
        lines.join("\r\n") + "\r\n"
    }

    fn load_morph_group(&mut self, path: &Path) {
        let Some(model) = &self.model else { return };
        let Ok(bytes) = std::fs::read(path) else {
            self.error = Some(t!("Ошибка чтения.").to_owned());
            return;
        };
        let text = String::from_utf8_lossy(&bytes);
        let Some(lines) = groups_in(&text) else {
            self.error = Some(t!("В файле не найдены группы.").to_owned());
            return;
        };
        let p = model.doc.pmx();
        let marked = &mut self.form.slides.marked;
        marked.clear();
        for (page, line) in lines.take(5).enumerate() {
            let names: HashSet<&str> = line.split(',').filter(|n| !n.is_empty()).collect();
            let own = on_page(page, p).into_iter().filter(|i| names.contains(p.morphs[*i].name.as_str()));
            marked.extend(own.map(|i| (page, i)));
        }
    }

    /// Модель сменилась: у открытой заново поз в «PoseSlider» нет, у прежней строки собираются снова.
    pub(in crate::app) fn renew_poses(&mut self, p: &Pmx, clear: bool) {
        let poses = &mut self.form.slides.poses;
        if clear {
            poses.clear();
        }
        poses.renew(p);
    }

    pub(super) fn old_poses(&mut self, ctx: &egui::Context) {
        if !self.dialogs.poses {
            return;
        }
        let (undo, redo) = (self.undo_name().is_some(), self.redo_name().is_some());
        let Some(p) = self.model.as_ref().map(|m| m.doc.pmx()) else { return };
        let Slides { poses, typed, .. } = &mut self.form.slides;
        let (mut open, mut wish, mut moved, mut dropped) = (true, None, false, None);
        let title = match &poses.path {
            Some(path) => format!("PoseSlider - {}", path.file_stem().unwrap_or_default().to_string_lossy()),
            None => "PoseSlider".to_owned(),
        };
        // Меньше всего окно с рамкой — 300 на 200.
        let sizes = (vec2(284.0, 378.0), vec2(284.0, 161.0));
        stretch_as(ctx, "PoseSlider", &title, sizes, None, &mut open, |f, size| {
            use PoseWish::*;
            let file = [
                Item::Row("Открыть|O", "", None, true, Open),
                Item::Row("Сохранить|S", "", None, true, Save),
                Item::Line,
                Item::Row("Загрузить позу А…|A", "", None, true, Load(false)),
                Item::Row("Загрузить позу Б…|B", "", None, true, Load(true)),
            ];
            let edit = [
                Item::Row("Синхронизация|S", "", Some(poses.sync), true, Sync),
                Item::Line,
                Item::Row("Сброс|I", "", None, true, Init),
                Item::Line,
                Item::Row("Отменить|U", "Ctrl+Z", None, undo, Undo),
                Item::Row("Вернуть|R", "Ctrl+Y", None, redo, Redo),
                Item::Line,
                Item::Row("Применить позу А|A", "", None, true, Take(false)),
                Item::Row("Применить позу Б|B", "", None, true, Take(true)),
                Item::Line,
                Item::Row("Отменить выбор|C", "", None, true, Unmark),
                Item::Line,
                Item::Row("Поменять местами А-Б|R", "", None, true, Swap),
            ];
            f.menus(size.x, |ui| {
                drop_rows(ui, "Файл|F", &file, &mut wish);
                drop_rows(ui, "Правка|E", &edit, &mut wish);
            });
            f.hot(&edit, &mut wish);
            let files = f.c.ui.input(|i| i.raw.dropped_files.first().map(|d| d.path().to_owned()));
            let pointer = f.c.ui.input(|i| i.pointer.latest_pos());
            let mut over = None;
            for (x, title, second) in [(12.0, t!("Поза А"), false), (size.x - 61.0, t!("Поза Б"), true)] {
                let rect = f.at(x, 35.0, 49.0, 31.0);
                let id = f.c.ui.scope_id().with(("поза", second));
                let response = f.c.ui.interact(rect, id, egui::Sense::click_and_drag());
                response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, title));
                f.c.ui.painter().rect_stroke(rect, 0.0, Stroke::new(1.0, Color32::from_gray(100)), StrokeKind::Inside);
                f.write(rect.shrink(2.0), title, Align2::CENTER_CENTER, 11.5);
                if response.drag_started() || response.clicked() {
                    (poses.master, moved) = (f32::from(second), true);
                }
                if pointer.is_some_and(|at| rect.contains(at)) {
                    over = Some(second);
                }
            }
            dropped = files.map(|path| (path, over));
            let track = (67.0, 42.0, size.x - 176.0, 18.0);
            if let Some(v) = drag_or_type(f, [t!("От А до Б"); 2], track, (size.x - 108.0, 41.0), poses.master, typed) {
                (poses.master, moved) = (v, true);
            }
            let rect = f.at(11.0, 80.0, size.x - 22.0, size.y - 90.0);
            f.c.ui.painter().rect_stroke(rect, 0.0, Stroke::new(1.0, Color32::from_gray(160)), StrokeKind::Inside);
            let area = (12.0, 81.0, size.x - 24.0, size.y - 92.0);
            let (first, fit, w) = scroll(f, "ползунки поз", area, poses.parts.len(), &mut poses.top);
            let morphs = poses.parts.iter().any(|p| matches!(p.ends, Ends::Morph(..)));
            for (row, part) in poses.parts.iter_mut().skip(first).take(fit).enumerate() {
                let (sign, known) = match part.ends {
                    Ends::Morph(..) => ("M:", p.morphs.iter().any(|m| m.name == part.name)),
                    Ends::Bone(..) => (if morphs { "B:" } else { "" }, p.bones.iter().any(|b| b.name == part.name)),
                };
                let name = if known { format!("{sign}{}", part.name) } else { format!("△({sign}{})", part.name) };
                f.when(known, |f| {
                    let at = (12.0, 81.0 + ROW * row as f32, w);
                    // Своим ползунком ходит только отмеченная строка.
                    let key = t!("поза, {}", part.name);
                    let line = Line { key: &key, name: &name, value: part.share, marked: part.marked, free: part.marked };
                    let (new, ticked) = slide(f, at, &line, typed);
                    part.marked ^= ticked;
                    if let Some(v) = new {
                        (part.share, moved) = (v, true);
                    }
                });
            }
        });
        self.dialogs.poses = open;
        match wish {
            Some(PoseWish::Sync) => poses.sync ^= true,
            Some(PoseWish::Unmark) => poses.parts.iter_mut().for_each(|p| p.marked = false),
            Some(PoseWish::Init) => poses.clear(),
            Some(PoseWish::Swap) => {
                std::mem::swap(&mut poses.a, &mut poses.b);
                poses.refresh(p);
            }
            _ => {}
        }
        if moved {
            poses.follow(poses.sync != ctx.input(|i| i.modifiers.shift));
            self.show_between();
        }
        self.pose_wish(wish, ctx);
        if let Some((path, over)) = dropped {
            match (path.extension().and_then(|e| e.to_str()).unwrap_or_default().to_lowercase().as_str(), over) {
                ("spd", None) => self.open_between(&path),
                ("vpd", Some(second)) => self.load_end(&path, second, true),
                _ => {}
            }
        }
    }

    fn pose_wish(&mut self, wish: Option<PoseWish>, ctx: &egui::Context) {
        match wish {
            Some(PoseWish::Undo) => drop(self.run_command("Отменить", ctx)),
            Some(PoseWish::Redo) => drop(self.run_command("Повторить", ctx)),
            Some(PoseWish::Take(second)) => {
                let ask = t!("Текущая поза станет позой {}. Продолжить?", if second { t!("Б") } else { t!("А") });
                self.confirm(ask, ctx, move |a, _| {
                    let now = a.current_vpd();
                    let Some(p) = a.model.as_ref().map(|m| m.doc.pmx()) else { return };
                    a.form.slides.poses.end(second, whole(p, now.as_ref()), p);
                });
            }
            Some(PoseWish::Load(second)) => {
                let dialog = sabi_ui::files::FileDialog::new().add_filter(t!("Файлы поз"), &["vpd"]);
                if let Some(path) = dialog.add_filter(t!("Все файлы"), &["*"]).pick_file() {
                    self.load_end(&path, second, false);
                }
            }
            Some(PoseWish::Open) => {
                if let Some(path) = self.between_dialog().pick_file() {
                    self.open_between(&path);
                }
            }
            Some(PoseWish::Save) if self.form.slides.poses.moves_bones() => {
                let Some(path) = self.between_dialog().save_file() else { return };
                match std::fs::write(&path, self.form.slides.poses.to_text()) {
                    Ok(()) => self.form.slides.poses.path = Some(path),
                    Err(e) => self.error = Some(format!("{}: {e}", file_name(&path))),
                }
            }
            _ => {}
        }
    }

    /// Окно выбора файла с двумя позами: на месте прежнего файла, а поначалу — в папке PoseSlider рядом с настройками.
    fn between_dialog(&self) -> sabi_ui::files::FileDialog {
        let dialog = sabi_ui::files::FileDialog::new().add_filter(t!("Файлы регулятора поз"), &["spd"]).add_filter(t!("Все файлы"), &["*"]);
        if let Some(path) = &self.form.slides.poses.path {
            let folder = path.parent().unwrap_or(Path::new(""));
            return dialog.set_directory(folder).set_file_name(file_name(path));
        }
        let Some(folder) = self.data_folder.as_ref().map(|data| data.join("PoseSlider")) else { return dialog };
        // У PMX Editor эта папка есть с самого начала.
        let _ = std::fs::create_dir_all(&folder);
        dialog.set_directory(folder)
    }

    /// В прежнем виде о негодном файле говорится, только если его выбрали в меню, а не бросили мышью.
    fn load_end(&mut self, path: &Path, second: bool, dropped: bool) {
        let read = std::fs::read(path).map_err(|e| e.to_string()).and_then(|b| Vpd::from_bytes(&b));
        let Some(p) = self.model.as_ref().map(|m| m.doc.pmx()) else { return };
        match read {
            Ok(vpd) => self.form.slides.poses.end(second, vpd, p),
            Err(_) if dropped && self.legacy() => {}
            Err(e) => self.error = Some(format!("{}: {e}", file_name(path))),
        }
    }

    fn open_between(&mut self, path: &Path) {
        let read = std::fs::read(path).ok().and_then(|b| Between::from_text(&String::from_utf8_lossy(&b)));
        let poses = &mut self.form.slides.poses;
        match read {
            Some(made) => *poses = Between { path: Some(path.to_owned()), sync: poses.sync, master: poses.master, ..made },
            None => self.error = Some(t!("{}: это не файл с двумя позами", file_name(path))),
        }
    }

    /// Поставить модель туда, где стоят ползунки.
    fn show_between(&mut self) {
        if self.form.slides.poses.parts.is_empty() {
            return;
        }
        self.enter_pose();
        let Some(p) = self.model.as_ref().map(|m| m.doc.pmx()) else { return };
        let find = |part: &Part| match part.ends {
            Ends::Morph(..) => p.morphs.iter().position(|m| m.name == part.name),
            Ends::Bone(..) => p.bones.iter().position(|b| b.name == part.name),
        };
        let found: Vec<_> = self.form.slides.poses.parts.iter().filter_map(|part| Some((find(part)?, part.ends, part.share))).collect();
        for (index, ends, t) in found {
            match ends {
                Ends::Morph(a, b) => self.set_morph_weight(index, a + (b - a) * t),
                Ends::Bone([ta, tb], [ra, rb]) => {
                    let turn = Quat::from_array(ra).normalize().slerp(Quat::from_array(rb).normalize(), t);
                    // Сдвиг Б прибавляется к сдвигу А, а не сменяет его: так считает PMX Editor.
                    self.set_pose(index, (Vec3::from(ta) + Vec3::from(tb) * t).into(), turn.to_array());
                }
            }
        }
    }
}

impl Between {
    /// Забыть обе позы. Общий ползунок и синхронизация остаются.
    fn clear(&mut self) {
        *self = Self { master: self.master, sync: self.sync, ..Self::default() };
    }

    fn end(&mut self, second: bool, pose: Vpd, p: &Pmx) {
        *(if second { &mut self.b } else { &mut self.a }) = Some(pose);
        self.refresh(p);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model() -> Pmx {
        let bones = ["頭", "首"].map(|n| pmx::Bone { name: n.into(), ..pmx::Bone::default() }).into();
        Pmx { bones, ..Pmx::default() }
    }

    #[test]
    fn two_poses_survive_the_file() {
        let p = model();
        let mut poses = Between::default();
        let bone = VpdBone { name: "頭".into(), translation: [2.0, 0.0, 0.5], rotation: [0.0, 0.0, 0.0, 1.0] };
        // Второй позы нет: сравнивают со стойкой без движения.
        poses.end(true, Vpd { bones: vec![bone], ..Vpd::default() }, &p);
        assert_eq!(poses.parts.len(), 1);
        assert!(poses.moves_bones());
        poses.parts.push(Part { name: "あ".into(), ends: Ends::Morph(0.0, 0.75), share: 0.0, marked: false });
        let read = Between::from_text(&poses.to_text()).unwrap();
        assert_eq!((&read.parts[0], &read.parts[1]), (&poses.parts[1], &poses.parts[0]));
        assert!(Between::from_text("мусор").is_none());
        poses.parts.remove(0);
        assert!(!poses.parts.is_empty() && !poses.moves_bones(), "одни морфы не сохраняются");
    }

    #[test]
    fn marked_sliders_follow_the_common_one() {
        let part = |marked| Part { name: "頭".into(), ends: Ends::Morph(0.0, 1.0), share: 0.25, marked };
        let shares = |marks: [bool; 2], sync| {
            let mut poses = Between { parts: marks.map(part).into(), master: 1.0, ..Between::default() };
            poses.follow(sync);
            [poses.parts[0].share, poses.parts[1].share]
        };
        assert_eq!(shares([false, false], true), [1.0, 1.0]);
        assert_eq!(shares([true, false], true), [1.0, 0.25]);
        assert_eq!(shares([true, false], false), [0.25, 1.0]);
    }
}
