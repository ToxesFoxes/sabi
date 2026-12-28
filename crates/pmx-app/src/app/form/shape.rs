//! «Параметры объекта», «Расширенное редактирование» и «Создание примитивов» прежнего вида.

use pmx_doc::primitive::Figure;
use pmx_render::glam::{EulerRot, Quat, Vec2, Vec3};

use super::tool::tool;
use super::*;
use crate::app::classic::BoneType;
use crate::app::select::Build;

/// Что окна помнят между кадрами.
pub(in crate::app) struct Shape {
    extra_page: usize,
    pub bone_type: usize,
    pub body: [usize; 3],
    pub body_size: [f32; 3],
    /// Плоскость, в которой ставят фигуру: XY, XZ, YZ.
    plane: usize,
    letters: bool,
}

impl Default for Shape {
    fn default() -> Self {
        Self { extra_page: 0, bone_type: 0, body: [0; 3], body_size: [0.0; 3], plane: 0, letters: false }
    }
}

const BONE_TYPES: [BoneType; 5] = [BoneType::Turns, BoneType::Moves, BoneType::Ik, BoneType::Twist, BoneType::Hidden];

impl App {
    pub(in crate::app) fn old_build(&mut self, ctx: &egui::Context) {
        let (mut open, mut wish) = (true, None);
        let undo = [self.undo_name().is_some(), self.redo_name().is_some()];
        let before = self.view.build;
        let Some(model) = &mut self.model else { return };
        let (view, shape) = (&mut self.view, &mut self.form.shape);
        let (mut knife, mut start) = (false, false);
        let facing = &mut self.vertex_tools.facing_only;
        tool(ctx, t!("Расширенное редактирование"), vec2(262.0, 428.0), &mut open, |f| {
            f.menus(262.0, |ui| {
                ui.menu_button(t!("Правка"), |ui| {
                    for (title, on) in ["Отменить", "Повторить"].into_iter().zip(undo) {
                        if ui.add_enabled(on, egui::Button::new(crate::i18n::tr(title))).clicked() {
                            wish = Some(title);
                        }
                    }
                });
            });
            f.group(6.0, 29.0, 251.0, 53.0, t!("Резать"));
            knife = f.toggle(18.0, 47.0, 65.0, 24.0, t!("Нож"), self.knife.on);
            if f.check(95.0, 51.0, 158.0, t!("Только лицевая сторона"), *facing) {
                *facing ^= true;
            }
            f.group(6.0, 88.0, 251.0, 257.0, t!("Добавление и применение"));
            start = f.toggle(18.0, 106.0, 65.0, 24.0, t!("Пуск"), view.build.is_some());
            let hint = match (view.build, view.corners.len()) {
                (None, _) => "-".to_owned(),
                (Some(Build::Faces | Build::OnlyFaces), n) => t!("Вершин: {} из 3", n),
                (Some(_), _) => t!("Щёлкайте в 3D-виде").to_owned(),
            };
            f.label(92.0, 112.0, 160.0, &hint);
            let page = shape.extra_page;
            let rect = f.at(12.0, 134.0, 240.0, 208.0);
            f.tabs(rect, &[t!("Верш-Пол"), t!("Кость"), t!("Физ-Прив")], &mut shape.extra_page);
            if page != shape.extra_page {
                (view.wanted, view.build) = ([Build::Faces, Build::Bones, Build::BodyChain][shape.extra_page], None);
            }
            let radio = |f: &mut Form<'_>, x: f32, y: f32, w: f32, title: &str, what: Build, view: &mut crate::app::select::ViewTools| {
                if f.radio(x, y, w, title, view.wanted == what) {
                    view.wanted = what;
                    view.build = view.build.and(Some(what));
                    view.corners.clear();
                }
            };
            let reset = f.at(190.0, 163.0, 53.0, 23.0);
            if f.c.button(reset, t!("Сброс"), false, !view.corners.is_empty()).clicked() {
                view.corners.clear();
            }
            match shape.extra_page {
                0 => {
                    radio(f, 24.0, 166.0, 164.0, t!("Вершины и полигоны"), Build::Faces, view);
                    radio(f, 24.0, 190.0, 100.0, t!("Вершины"), Build::Vertices, view);
                    radio(f, 24.0, 214.0, 66.0, t!("Полиг."), Build::OnlyFaces, view);
                    if f.check(92.0, 213.0, 110.0, t!("Непрерывно"), view.strip) {
                        view.strip ^= true;
                    }
                    if f.check(128.0, 189.0, 120.0, t!("К вершинам"), view.snap) {
                        view.snap ^= true;
                    }
                    f.label(20.0, 245.0, 90.0, t!("Материалы:"));
                    if f.press(166.0, 235.0, 78.0, 22.0, t!("Создать")) {
                        let count = model.doc.pmx().materials.len();
                        model.doc.edit("Добавить материал", Sections::MATERIALS, |p| {
                            p.materials.push(pmx::Material { name: t!("материал{}", count), ..pmx::Material::default() });
                        });
                        model.reconcile();
                        model.selection.material.set(Some(count));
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
                    let rect = f.at(22.0, 260.0, 220.0, 76.0);
                    if let Some((i, _)) = f.c.list(t!("Материал новых граней"), rect, &rows, None) {
                        model.selection.material.set(Some(i));
                    }
                }
                1 => {
                    radio(f, 24.0, 166.0, 160.0, t!("Серия костей"), Build::Bones, view);
                    radio(f, 24.0, 190.0, 160.0, t!("Кость"), Build::Bone, view);
                    radio(f, 24.0, 238.0, 76.0, t!("Тип:"), Build::BoneType, view);
                    let types = [t!("Вращение"), t!("Вращение и движение"), "IK", t!("Кручение"), t!("Скрытая")].map(str::to_owned);
                    if let Some(n) = f.combo(t!("Тип кости"), 101.0, 236.0, 134.0, &types, Some(shape.bone_type)) {
                        shape.bone_type = n;
                    }
                    f.label(22.0, 262.0, 72.0, t!("Кость:"));
                    let main = model.selection.bone.primary();
                    f.name(96.0, 262.0, 149.0, or_dash(main.and_then(|b| model.doc.pmx().bones.get(b)).map(|b| b.name.as_str())));
                    let names: Vec<String> = view
                        .corners
                        .iter()
                        .filter(|_| view.build == Some(Build::Bones))
                        .filter_map(|b| model.doc.pmx().bones.get(*b).map(|bone| format!("{b} : {}", bone.name)))
                        .collect();
                    let text = |i: usize| names[i].clone();
                    let rows = Rows {
                        count: names.len(),
                        text: &text,
                        chosen: &|_| false,
                        main: None,
                        reveal: false,
                        marked: None,
                        checks: None,
                        colors: None,
                        many: false,
                    };
                    let rect = f.at(22.0, 278.0, 171.0, 58.0);
                    f.c.list(t!("Построенные кости"), rect, &rows, None);
                }
                _ => {
                    radio(f, 24.0, 166.0, 162.0, t!("Цепочка каркас-привязка"), Build::BodyChain, view);
                    radio(f, 24.0, 190.0, 104.0, t!("Каркас"), Build::Body, view);
                    f.label(20.0, 213.0, 110.0, t!("Размер каркаса"));
                    for (n, x) in [132.0, 170.0, 208.0].into_iter().enumerate() {
                        let name = t!("Размер каркаса {}", ["X", "Y", "Z"][n]);
                        if let Some(v) = f.num(&name, x, 210.0, 35.0, shape.body_size[n]) {
                            shape.body_size[n] = v.max(0.0);
                        }
                    }
                    let modes = [t!("Статич."), t!("Динамич."), t!("Оба типа")].map(str::to_owned);
                    let kinds = [t!("Сфера"), t!("Куб"), t!("Капсула")].map(str::to_owned);
                    let groups: Vec<String> = (1..=16).map(|g| g.to_string()).collect();
                    for (n, title, what, items) in [
                        (0, t!("Тип каркаса"), Build::BodyMode, &modes[..]),
                        (1, t!("Форма каркаса"), Build::BodyShape, &kinds),
                        (2, t!("Группа каркаса"), Build::BodyGroup, &groups),
                    ] {
                        let y = 238.0 + 24.0 * n as f32;
                        radio(f, 24.0, y, 108.0, title, what, view);
                        if let Some(i) = f.combo(&t!("Новое: {}", title), 133.0, y - 2.0, 104.0, items, Some(shape.body[n])) {
                            shape.body[n] = i;
                        }
                    }
                    radio(f, 24.0, 314.0, 84.0, t!("Привязки"), Build::Joint, view);
                    radio(f, 109.0, 314.0, 138.0, t!("Связать каркасы"), Build::Link, view);
                }
            }
            f.group(6.0, 351.0, 251.0, 74.0, t!("Центр вращения камеры"));
            f.label(15.0, 384.0, 60.0, t!("Центр:"));
            let target: [f32; 3] = self.camera.target.into();
            if let Some(typed) = f.row(t!("Центр камеры"), &[81.0, 135.0, 189.0], 381.0, 48.0, &target, 1.0) {
                let mut at = target;
                typed.put(&mut at);
                self.camera.target = at.into();
            }
        });
        if start {
            view.build = if view.build.is_some() { None } else { Some(view.wanted) };
        }
        self.dialogs.build = open;
        if knife {
            self.toggle_knife();
            self.view.build = None;
        }
        if !open {
            self.view.build = None;
        }
        if self.view.build != before {
            self.view.corners.clear();
            if self.view.build.is_some() {
                self.knife.on = false;
            }
            // То, по чему щёлкают, должно быть видно.
            match self.view.build {
                Some(Build::Faces | Build::Vertices | Build::OnlyFaces) => self.show_kind(Tab::Vertices),
                Some(Build::BodyMode | Build::BodyShape | Build::BodyGroup | Build::Link) => self.show_kind(Tab::Bodies),
                Some(_) => self.show_kind(Tab::Bones),
                None => {}
            }
        }
        if let Some(title) = wish {
            self.run_command(title, ctx);
        }
    }

    /// Щелчок по кости или телу, пока включено «Расширенное редактирование».
    pub(in crate::app) fn build_on(&mut self, build: Build, view: &PickView, at: Vec2) {
        let bodies = matches!(build, Build::BodyMode | Build::BodyShape | Build::BodyGroup | Build::Link);
        let (kind, list) = if bodies { (Tab::Bodies, List::Bodies) } else { (Tab::Bones, List::Bones) };
        if !self.pick_object(kind, view, at, false) {
            return;
        }
        let Some(target) = self.model.as_ref().and_then(|m| m.selection.get(list).primary()) else { return };
        let previous = self.view.corners.last().copied();
        let (body, size) = (self.form.shape.body, self.form.shape.body_size);
        if build == Build::BoneType {
            return self.set_bone_type(BONE_TYPES[self.form.shape.bone_type]);
        }
        let Some(model) = &mut self.model else { return };
        use pmx_doc::ops::classic::{base_bodies, base_joints};
        let sections = Sections::BODIES | Sections::JOINTS | Sections::FRAMES;
        match build {
            Build::Body | Build::BodyChain => {
                let made = model.doc.edit("Построить тело", sections, |p| {
                    let mode = if build == Build::BodyChain { pmx::BodyMode::Dynamic } else { pmx::BodyMode::Static };
                    let made = base_bodies(p, &[target], mode).first().copied()?;
                    if build == Build::Body && size.iter().any(|v| *v > 0.0) {
                        p.rigid_bodies[made].size = size;
                    }
                    if let Some(previous) = previous.filter(|b| build == Build::BodyChain && *b < made) {
                        let joint = base_joints(p, &[target]).first().copied()?;
                        (p.joints[joint].body_a, p.joints[joint].body_b) = (previous as i32, made as i32);
                    }
                    Some(made)
                });
                self.view.corners = made.into_iter().collect();
            }
            Build::Joint => {
                model.doc.edit("Построить соединение", sections, |p| base_joints(p, &[target]));
            }
            Build::Link => match previous.filter(|b| *b != target) {
                Some(previous) => {
                    model.doc.edit("Связать тела", sections, |p| {
                        let (Some(a), Some(b)) = (p.rigid_bodies.get(previous), p.rigid_bodies.get(target)) else { return };
                        let limit = 10f32.to_radians();
                        let joint = pmx::Joint {
                            name: b.name.clone(),
                            name_en: b.name_en.clone(),
                            body_a: previous as i32,
                            body_b: target as i32,
                            position: ((Vec3::from(a.position) + Vec3::from(b.position)) * 0.5).into(),
                            angular_lower: [-limit; 3],
                            angular_upper: [limit; 3],
                            ..pmx::Joint::default()
                        };
                        p.joints.push(joint);
                    });
                    self.view.corners.clear();
                }
                None => self.view.corners = vec![target],
            },
            _ => {
                model.doc.edit("Изменить тело", Sections::BODIES, |p| {
                    let target = &mut p.rigid_bodies[target];
                    match build {
                        Build::BodyMode => {
                            target.mode = [pmx::BodyMode::Static, pmx::BodyMode::Dynamic, pmx::BodyMode::DynamicWithBone][body[0]];
                        }
                        Build::BodyShape => {
                            target.shape = [pmx::BodyShape::Sphere, pmx::BodyShape::Box, pmx::BodyShape::Capsule][body[1]];
                        }
                        _ => target.group = body[2] as u8,
                    }
                });
            }
        }
        model.reconcile();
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
