//! «Расширенное редактирование» и «Создание примитивов» прежнего вида.

use pmx_doc::primitive::Figure;
use pmx_render::glam::{EulerRot, Quat};

use super::tool::{drop_menu, sub, tool};
use super::*;
use crate::app::build::{Builder, Work, fresh};
use crate::app::legacy::menu_row;

/// Что окна помнят между кадрами.
pub(in crate::app) struct Shape {
    extra_page: usize,
    /// Режим, выбранный на каждой вкладке, и тот, что показан рядом с «Пуск».
    works: [Work; 3],
    told: Option<Work>,
    /// Плоскость, в которой ставят фигуру: XY, XZ, YZ.
    plane: usize,
    letters: bool,
}

impl Default for Shape {
    fn default() -> Self {
        Self { extra_page: 0, works: [Work::VertexFace, Work::BoneSeries, Work::BodyChain], told: None, plane: 0, letters: false }
    }
}

impl App {
    pub(in crate::app) fn old_build(&mut self, ctx: &egui::Context) {
        let (mut open, mut wish, mut work, mut start) = (true, None, None, false);
        let undo = [self.undo_name().is_some(), self.redo_name().is_some()];
        let Some(model) = &mut self.model else { return };
        let (shape, b, knife) = (&mut self.form.shape, &mut self.builder, &mut self.knife);
        if b.on {
            shape.told = Some(b.work);
        }
        let mut cut = false;
        tool(ctx, t!("Расширенное редактирование"), vec2(262.0, 428.0), &mut open, |f| {
            extended_menu(f, undo, &mut wish);
            let started = |f: &mut Form<'_>, y: f32, on: bool| {
                let before = std::mem::replace(&mut f.c.ink, if on { Color32::BLUE } else { Color32::from_gray(109) });
                let pressed = f.toggle(18.0, y, 65.0, 24.0, "", on);
                let place = f.at(18.0, y, 65.0, 24.0);
                f.c.ui.painter().text(place.center(), Align2::CENTER_CENTER, t!("Пуск"), font(11.5), f.c.ink);
                f.c.ink = before;
                pressed
            };
            f.group(6.0, 29.0, 251.0, 53.0, t!("Резать"));
            cut = started(f, 47.0, knife.on);
            if let Some(button) = f.c.last.take() {
                button.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, knife.on, t!("Пуск: резать")));
            }
            if f.check(95.0, 52.0, 140.0, t!("Спереди"), knife.facing) {
                knife.facing ^= true;
            }
            f.group(6.0, 88.0, 251.0, 257.0, t!("Добавление/Применение"));
            start = started(f, 106.0, b.on);
            if let Some(button) = f.c.last.take() {
                button.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, b.on, t!("Пуск")));
            }
            let told = shape.told.map_or("-".to_owned(), |w| format!("- {} -", title(w)));
            f.label(96.0, 112.0, 158.0, &told);
            let page = shape.extra_page;
            let rect = f.at(12.0, 137.0, 240.0, 208.0);
            f.tabs(rect, &[t!("Верш-Пол"), t!("Кость"), t!("Физ - Прив")], &mut shape.extra_page);
            if page != shape.extra_page {
                work = Some(shape.works[shape.extra_page]);
            }
            match shape.extra_page {
                0 => corners_page(f, shape, b, model, &mut work),
                1 => bones_page(f, shape, b, model, &mut work, &mut wish),
                _ => bodies_page(f, shape, b, &mut work),
            }
            f.group(6.0, 351.0, 251.0, 74.0, t!("Позиция курсора"));
            f.label(15.0, 375.0, 59.0, t!("Текущая:"));
            let place = b.cursor.map_or("( 0, 0, 0 )".to_owned(), |p| format!("( {:.2}, {:.2}, {:.2} )", p.x, p.y, p.z));
            f.label(80.0, 375.0, 172.0, &place);
            f.vector(15.0, 398.0, 60.0, t!("Центр:"));
            let mut origin: [f32; 3] = b.origin.into();
            wide_row(f, t!("Центр курсора"), ([81.0, 135.0, 189.0], 395.0, 48.0), &mut origin, 0.0);
            b.origin = origin.into();
        });
        self.dialogs.build = open;
        if cut {
            self.toggle_knife();
        }
        if start {
            self.switch_builder(!self.builder.on);
        }
        if let Some(work) = work {
            self.form.shape.works[self.form.shape.extra_page] = work;
            self.set_work(work);
        }
        match wish {
            Some(Wish::Run(command)) => drop(self.run_command(command, ctx)),
            Some(Wish::Apply(work)) => self.apply_built(work),
            Some(Wish::Unlink(whole)) => self.undo_series(whole),
            None => {}
        }
    }

    pub(in crate::app) fn old_figure(&mut self, ctx: &egui::Context) {
        let (mut open, mut create) = (true, false);
        let Some(model) = &mut self.model else {
            self.windows.figure = false;
            return;
        };
        let (tools, shape, d) = (&mut self.figures, &mut self.form.shape, &mut self.dialogs);
        tool(ctx, t!("Создание примитивов"), vec2(493.0, 248.0), &mut open, |f| {
            create = f.press(173.0, 7.0, 72.0, 25.0, t!("Создать"));
            for (x, y, w, title, flag) in [
                (12.0, 9.0, 160.0, t!("В выбранный материал"), &mut tools.into_selected),
                (12.0, 28.0, 77.0, t!("Кость"), &mut tools.bone),
                (90.0, 28.0, 80.0, t!("Каркас"), &mut tools.body),
            ] {
                if f.check(x, y, w, title, *flag) {
                    *flag ^= true;
                }
            }
            f.label(250.0, 16.0, 54.0, t!("Позиция:"));
            if let Some(typed) = f.row(t!("Место фигуры"), &[304.0, 360.0, 416.0], 13.0, 50.0, &tools.position, 1.0) {
                typed.put(&mut tools.position);
                d.place = tools.position;
            }
            f.label(12.0, 52.0, 40.0, t!("Имя:"));
            if let Some(name) = f.line(t!("Имя фигуры"), 52.0, 48.0, 110.0, &tools.name) {
                tools.name = name;
            }
            let names = numbered(model.doc.pmx().materials.iter().map(|m| m.name.as_str()));
            let text = |i: usize| names[i].clone();
            let main = model.selection.material.primary();
            let chosen = |i: usize| main == Some(i);
            let rows = Rows {
                count: names.len(),
                text: &text,
                chosen: &chosen,
                main,
                reveal: false,
                marked: None,
                checks: None,
                colors: None,
                many: false,
            };
            let rect = f.at(12.0, 73.0, 150.0, 160.0);
            if let Some((i, _)) = f.c.list(t!("Материал фигуры"), rect, &rows, None) {
                model.selection.material.set(Some(i));
            }
            let usual = [
                Figure::Plane { width: 10.0, height: 10.0, columns: 10, rows: 10 },
                Figure::Cube { size: [10.0; 3] },
                Figure::Sphere { radius: 5.0, slices: 12, stacks: 8 },
                Figure::Cylinder { bottom: 5.0, top: 5.0, height: 10.0, slices: 12, stacks: 8 },
                Figure::Torus { inner: 1.0, outer: 5.0, sides: 8, rings: 12 },
                Figure::Rope { length: 10.0, segments: 5 },
            ];
            let same = |a: &Figure, b: &Figure| std::mem::discriminant(a) == std::mem::discriminant(b);
            let mut page = if shape.letters { 6 } else { usual.iter().position(|f| same(f, &tools.figure)).unwrap_or(0) };
            let before = page;
            let rect = f.at(174.0, 43.0, 307.0, 193.0);
            let titles = [t!("Плоскость"), t!("Куб"), t!("Сфера"), t!("Цилиндр"), t!("Тор"), t!("Верёвка"), t!("Текст")];
            f.tabs(rect, &titles, &mut page);
            if page != before {
                shape.letters = page == 6;
                if let Some(figure) = usual.into_iter().nth(page) {
                    tools.figure = figure;
                }
                tools.soft = page == 5;
            }
            if shape.letters {
                if f.press(195.0, 85.0, 56.0, 23.0, t!("Шрифт")) {
                    d.choose_font();
                }
                let font = d.font.as_deref().map_or_else(|| "-".to_owned(), file_name);
                f.name(260.0, 90.0, 210.0, &font);
                if let Some(letters) = f.line(t!("Буквы"), 195.0, 114.0, 256.0, &d.letters) {
                    d.letters = letters;
                }
                for (y, title, value) in [(151.0, t!("Высота:"), &mut d.height), (179.0, t!("Толщина:"), &mut d.depth)] {
                    f.label(183.0, y + 3.0, 78.0, title);
                    if let Some(v) = f.num(&t!("Текст, {}", title), 264.0, y, 86.0, *value) {
                        *value = v.max(0.0);
                    }
                }
                return;
            }
            let mut y = 86.0;
            let mut field = |f: &mut Form<'_>, title: &str, value: f32| {
                f.label(183.0, y + 3.0, 80.0, title);
                let typed = f.num(&t!("Фигура, {}", title), 264.0, y, 86.0, value);
                y += 27.0;
                typed.map(|v| v.max(0.0))
            };
            let mut sizes: Vec<(&str, &mut f32)> = Vec::new();
            let mut counts: Vec<(&str, &mut usize)> = Vec::new();
            match &mut tools.figure {
                Figure::Plane { width, height, columns, rows } => {
                    sizes.extend([(t!("Ширина:"), width), (t!("Высота:"), height)]);
                    counts.extend([(t!("Делений u:"), columns), (t!("Делений v:"), rows)]);
                }
                Figure::Cube { size: [x, y, z] } => sizes.extend([(t!("Ширина:"), x), (t!("Высота:"), y), (t!("Глубина:"), z)]),
                Figure::Sphere { radius, slices, stacks } => {
                    sizes.push((t!("Радиус:"), radius));
                    counts.extend([(t!("Делений ↔:"), slices), (t!("Делений ↕:"), stacks)]);
                }
                Figure::Cylinder { bottom, top, height, slices, stacks } => {
                    sizes.extend([(t!("Снизу:"), bottom), (t!("Сверху:"), top), (t!("Высота:"), height)]);
                    counts.extend([(t!("Делений ↔:"), slices), (t!("Делений ↕:"), stacks)]);
                }
                Figure::Torus { inner, outer, sides, rings } => {
                    sizes.extend([(t!("Толщина:"), inner), (t!("Радиус:"), outer)]);
                    counts.extend([(t!("Делений ↔:"), sides), (t!("Делений ↕:"), rings)]);
                }
                Figure::Rope { length, segments } => {
                    sizes.push((t!("Длина:"), length));
                    counts.push((t!("Делений:"), segments));
                }
            }
            for (title, value) in sizes {
                *value = field(f, title, *value).unwrap_or(*value);
            }
            for (title, value) in counts {
                *value = field(f, title, *value as f32).map_or(*value, |v| (v.round() as usize).clamp(1, 512));
            }
            match page {
                0 => {
                    f.group(366.0, 82.0, 100.0, 92.0, t!("Направление"));
                    for (n, title) in ["X - Y", "X - Z", "Y - Z"].into_iter().enumerate() {
                        if f.radio(380.0, 102.0 + 22.0 * n as f32, 80.0, title, shape.plane == n) {
                            shape.plane = n;
                        }
                    }
                }
                5 if f.check(183.0, 150.0, 280.0, t!("Добавить мягкое тело"), tools.soft) => tools.soft ^= true,
                _ => {}
            }
        });
        let (letters, plane) = (shape.letters, shape.plane);
        self.windows.figure = open;
        if create && letters {
            if let Some(font) = self.dialogs.usual_font() {
                self.create_text(&font);
            }
        } else if create {
            let quarter = std::f32::consts::FRAC_PI_2;
            let turn = match (&self.figures.figure, plane) {
                (Figure::Plane { .. }, 1) => Quat::from_euler(EulerRot::XYZ, quarter, 0.0, 0.0),
                (Figure::Plane { .. }, 2) => Quat::from_euler(EulerRot::XYZ, 0.0, quarter, 0.0),
                _ => Quat::IDENTITY,
            };
            self.create_figure(turn);
        }
    }
}

enum Wish {
    Run(&'static str),
    Apply(Work),
    /// Вернуть связи всей цепочки или одной последней кости.
    Unlink(bool),
}

fn title(work: Work) -> &'static str {
    match work {
        Work::VertexFace => t!("Вершины и Полигоны"),
        Work::Vertex => t!("Вершины"),
        Work::Face => t!("Полиг."),
        Work::BoneSeries => t!("Серия костей"),
        Work::Bone => t!("Кость"),
        Work::BoneRelation => t!("Серия (первичная-вторичная)"),
        Work::BoneType => t!("Тип:"),
        Work::BodyChain => t!("Цепочка каркас-привязка"),
        Work::Body => t!("Добав. каркас"),
        Work::BodyToBone => t!("Объед. см. кост."),
        Work::BodyMode => t!("Тип каркаса"),
        Work::BodyShape => t!("Форма каркаса"),
        Work::BodyGroup => t!("Группа каркаса"),
        Work::Joint => t!("Привязки"),
        Work::JointToBodies => t!("Связь каркас-привязки"),
    }
}

/// Переключатель режима; Shift+правая кнопка на нём возвращает список рядом к первой строке.
fn choice(f: &mut Form<'_>, (x, y, w): (f32, f32, f32), what: Work, own: Work, work: &mut Option<Work>, list: Option<&mut usize>) {
    if f.radio(x, y, w, title(what), own == what) {
        *work = Some(what);
    }
    let back = f.c.last.as_ref().is_some_and(|r| r.secondary_clicked()) && f.c.ui.input(|i| i.modifiers.shift);
    if let (true, Some(list)) = (back, list) {
        *list = 0;
    }
}

/// Три числа с меню копирования на подписи; Shift+правая кнопка на ней возвращает обычные.
fn wide_row(f: &mut Form<'_>, name: &str, (xs, y, w): ([f32; 3], f32, f32), values: &mut [f32; 3], usual: f32) {
    if f.tag.as_ref().is_some_and(|t| t.secondary_clicked()) && f.c.ui.input(|i| i.modifiers.shift) {
        f.tag = None;
        *values = [usual; 3];
    }
    let written = |v: f32| if (v * 10.0).round() / 10.0 == v { format!("{v:.1}") } else { number(v) };
    if let Some(typed) = f.row_as(name, &xs, y, w, &*values, 1.0, &written) {
        typed.put(values);
    }
}

fn extended_menu(f: &mut Form<'_>, undo: [bool; 2], wish: &mut Option<Wish>) {
    f.own_keys(undo, |title| *wish = Some(Wish::Run(title)));
    f.menus(262.0, |ui| {
        drop_menu(ui, "Действие|E", |ui| {
            let mut ask = |ui: &mut Ui, text: &'static str, keys: &str, live: bool, made: Wish| {
                if menu_row(ui, text, keys, None, live).clicked() {
                    *wish = Some(made);
                    ui.close();
                }
            };
            ask(ui, "Отменить|U", "Ctrl+Z", undo[0], Wish::Run("Отменить"));
            ask(ui, "Вернуть|R", "Ctrl+Y", undo[1], Wish::Run("Повторить"));
            ui.separator();
            sub(ui, "Кость|B", |ui| ask(ui, "Применить тип|M", "", true, Wish::Apply(Work::BoneType)));
            sub(ui, "Каркас|D", |ui| {
                ask(ui, "Применить режим|M", "", true, Wish::Apply(Work::BodyMode));
                ask(ui, "Применить к схеме|K", "", true, Wish::Apply(Work::BodyShape));
                ask(ui, "Применить к группе|G", "", true, Wish::Apply(Work::BodyGroup));
            });
        });
    });
}

fn plain_rows<'a>(count: usize, text: &'a dyn Fn(usize) -> String, chosen: &'a dyn Fn(usize) -> bool, main: Option<usize>) -> Rows<'a> {
    Rows { count, text, chosen, main, reveal: true, marked: None, checks: None, colors: None, many: false }
}

fn corners_page(f: &mut Form<'_>, shape: &mut Shape, b: &mut Builder, model: &mut OpenModel, work: &mut Option<Work>) {
    let own = shape.works[0];
    if f.press(189.0, 163.0, 46.0, 23.0, t!("Сброс")) {
        b.vertices.clear();
    }
    choice(f, (24.0, 166.0, 160.0), Work::VertexFace, own, work, None);
    choice(f, (24.0, 190.0, 118.0), Work::Vertex, own, work, None);
    choice(f, (24.0, 214.0, 58.0), Work::Face, own, work, None);
    if f.check(85.0, 214.0, 100.0, t!("Непрерывно"), b.strip) {
        b.strip ^= true;
    }
    let text = |i: usize| b.vertices[i].to_string();
    let rect = f.at(148.0, 189.0, 87.0, 27.0);
    f.c.list(t!("Углы грани"), rect, &plain_rows(b.vertices.len(), &text, &|_| false, None), None);
    f.label(20.0, 245.0, 90.0, t!("Материалы:"));
    if f.press(179.0, 235.0, 63.0, 23.0, t!("Создать")) {
        let count = model.doc.pmx().materials.len();
        model.doc.edit("Добавить материал", Sections::MATERIALS, |p| {
            let name = fresh(t!("Новый материал"), p.materials.iter().map(|m| m.name.as_str()));
            p.materials.push(pmx::Material {
                name,
                diffuse: [1.0; 4],
                ambient: [1.0; 3],
                specular_power: 5.0,
                flags: pmx::MaterialFlags::EDGE,
                ..pmx::Material::default()
            });
        });
        model.reconcile();
        b.material = count;
    }
    let names = numbered(model.doc.pmx().materials.iter().map(|m| m.name.as_str()));
    let text = |i: usize| names[i].clone();
    let main = Some(b.material).filter(|m| *m < names.len()).or((!names.is_empty()).then_some(0));
    let chosen = |i: usize| main == Some(i);
    let rect = f.at(22.0, 260.0, 220.0, 76.0);
    let rows = Rows { reveal: false, ..plain_rows(names.len(), &text, &chosen, main) };
    if let Some((i, _)) = f.c.list(t!("Материал новых граней"), rect, &rows, None) {
        b.material = i;
    }
}

fn bones_page(f: &mut Form<'_>, shape: &mut Shape, b: &mut Builder, model: &OpenModel, work: &mut Option<Work>, wish: &mut Option<Wish>) {
    let own = shape.works[1];
    choice(f, (24.0, 166.0, 106.0), Work::BoneSeries, own, work, None);
    let ink = std::mem::replace(&mut f.c.ink, Color32::BLUE);
    f.label(132.0, 173.0, 13.0, "※");
    f.label(145.0, 173.0, 100.0, t!("Порядок индексов"));
    f.label(145.0, 185.0, 104.0, t!("может быть неверным"));
    f.c.ink = ink;
    choice(f, (24.0, 190.0, 97.0), Work::Bone, own, work, None);
    choice(f, (24.0, 214.0, 220.0), Work::BoneRelation, own, work, None);
    let types: Vec<String> = bone_types().iter().enumerate().map(|(n, name)| format!("{n} : {name}")).collect();
    f.c.tints = super::kinds::bones();
    if let Some(n) = f.combo(t!("Тип кости"), 101.0, 237.0, 134.0, &types, Some(b.bone_kind)) {
        b.bone_kind = n;
    }
    f.c.tints.clear();
    choice(f, (24.0, 238.0, 71.0), Work::BoneType, own, work, Some(&mut b.bone_kind));
    f.label(22.0, 261.0, 72.0, t!("Кость:"));
    let bones = &model.doc.pmx().bones;
    f.name(96.0, 261.0, 149.0, or_dash(b.bone.and_then(|i| bones.get(i)).map(|b| b.name.as_str())));
    let names: Vec<String> = b.bones.iter().filter_map(|i| bones.get(*i)).map(|b| b.name.clone()).collect();
    let text = |i: usize| names[i].clone();
    let last = names.len().checked_sub(1);
    let rect = f.at(22.0, 276.0, 171.0, 64.0);
    f.c.list(t!("Построенные кости"), rect, &plain_rows(names.len(), &text, &|i| Some(i) == last, last), None);
    if f.press(197.0, 276.0, 46.0, 20.0, t!("Прим.")) {
        b.clear();
    }
    if f.press(197.0, 298.0, 46.0, 20.0, t!("Сброс")) {
        *wish = Some(Wish::Unlink(true));
    }
    if f.press(197.0, 320.0, 46.0, 20.0, t!("Удал.")) {
        *wish = Some(Wish::Unlink(false));
    }
}

fn bodies_page(f: &mut Form<'_>, shape: &mut Shape, b: &mut Builder, work: &mut Option<Work>) {
    let own = shape.works[2];
    if f.press(195.0, 163.0, 46.0, 25.0, t!("Сброс")) {
        b.clear();
    }
    choice(f, (24.0, 166.0, 166.0), Work::BodyChain, own, work, None);
    choice(f, (24.0, 190.0, 98.0), Work::Body, own, work, None);
    f.vector(125.0, 192.0, 118.0, t!("Размер каркаса"));
    wide_row(f, t!("Размер каркаса"), ([132.0, 170.0, 208.0], 206.0, 35.0), &mut b.size, 1.0);
    choice(f, (24.0, 214.0, 106.0), Work::BodyToBone, own, work, None);
    let counted = |names: [&str; 3]| -> Vec<String> { names.iter().enumerate().map(|(n, name)| format!("{n} : {name}")).collect() };
    let groups: Vec<String> = (1..=16).map(|g| format!("G{g}")).collect();
    for (n, what, (x, w), items, tints) in [
        (0, Work::BodyMode, (121.0, 114.0), counted([t!("Статич."), t!("Динамич."), t!("Оба типа")]), super::kinds::modes()),
        (1, Work::BodyShape, (121.0, 114.0), counted([t!("Сфера"), t!("Куб"), t!("Капсула")]), super::kinds::shapes()),
        (2, Work::BodyGroup, (142.0, 93.0), groups, super::kinds::groups()),
    ] {
        let y = 238.0 + 24.0 * n as f32;
        f.c.tints = tints;
        if let Some(i) = f.combo(&t!("Новое: {}", title(what)), x, y - 1.0, w, &items, Some(b.body[n])) {
            b.body[n] = i;
        }
        f.c.tints.clear();
        choice(f, (24.0, y, x - 26.0), what, own, work, Some(&mut b.body[n]));
    }
    choice(f, (24.0, 316.0, 78.0), Work::Joint, own, work, None);
    choice(f, (103.0, 316.0, 146.0), Work::JointToBodies, own, work, None);
}

/// Виды костей, как их называл PMD.
fn bone_types() -> [&'static str; 10] {
    [
        t!("Вращение"),
        t!("Перемещение / вращение"),
        t!("ИК"),
        t!("Неизвестно"),
        t!("ИК под влиянием (вращ)"),
        t!("Под влиянием вращения"),
        t!("Присоединена к ИК"),
        t!("Скрытая"),
        t!("Кручения"),
        t!("Вращение связи"),
    ]
}
