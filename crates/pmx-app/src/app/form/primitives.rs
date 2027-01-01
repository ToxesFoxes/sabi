//! «Создание примитивов» прежнего вида.

use pmx_doc::primitive::{self, Figure, old};
use sabi_ui::classic::Spin;
use sabi_ui::fonts::{self, Face};

use super::object::{BLUE, INKS, one};
use super::tool::tool;
use super::*;
use crate::app::build::fresh;

const TEXT: usize = 5;
const ROPE: usize = 6;

/// Длины: десятые доли, стрелки меняют целую часть.
const LENGTH: Spin = Spin { digits: 1, step: 1.0, min: 0.0 };
/// Толщина букв и отклонение их контура.
const FINE: Spin = Spin { digits: 1, step: 0.1, min: 0.0 };

/// Деления: целые числа не меньше `min`.
const fn count(min: usize) -> Spin {
    Spin { digits: 0, step: 1.0, min: min as f32 }
}

/// Что окно помнит, пока открыта программа. Модели и другим окнам это не видно.
pub(in crate::app) struct Primitives {
    page: usize,
    /// Новый материал, а не выбранный в списке.
    new: bool,
    edge: bool,
    bone: bool,
    body: bool,
    /// Имя повторяет название вкладки.
    auto: bool,
    name: String,
    position: [f32; 3],
    material: Option<usize>,
    /// Фигуры всех вкладок, кроме «Текст».
    figures: [Figure; 6],
    /// Плоскость, в которой лежит плоскость: X-Y, X-Z, Y-Z.
    facing: usize,
    uv: bool,
    soft: bool,
    face: Face,
    letters: String,
    deviation: f32,
    depth: f32,
}

impl Default for Primitives {
    fn default() -> Self {
        Self {
            page: TEXT,
            new: true,
            edge: true,
            bone: true,
            body: false,
            auto: true,
            name: String::new(),
            position: [0.0; 3],
            material: None,
            figures: [
                Figure::Plane { width: 10.0, height: 10.0, columns: 10, rows: 10 },
                Figure::Cube { size: [10.0; 3] },
                Figure::Sphere { radius: 5.0, slices: 12, stacks: 8 },
                Figure::Cylinder { bottom: 5.0, top: 5.0, height: 10.0, slices: 12, stacks: 8 },
                Figure::Torus { inner: 1.0, outer: 5.0, sides: 8, rings: 12 },
                Figure::Rope { length: 10.0, segments: 5 },
            ],
            facing: 0,
            uv: true,
            soft: true,
            face: Face::new("Microsoft Sans Serif", 28.0),
            letters: String::new(),
            deviation: 5.0,
            depth: 0.2,
        }
    }
}

fn titles() -> [&'static str; 7] {
    [t!("Плоскость"), t!("Куб"), t!("Сфера"), t!("Цилиндр"), t!("Торус"), t!("Текст"), t!("Верёвка")]
}

/// Поле со стрелками на странице и подпись слева от него.
fn sized(f: &mut Form<'_>, title: &str, (x, y): (f32, f32), value: f32, rule: Spin) -> f32 {
    f.label(183.0, 67.0 + y, x - 7.0, title);
    let rect = f.at(178.0 + x, 65.0 + y, 86.0, 19.0);
    f.c.spin(&t!("Фигура, {}", title), rect, value, rule, true).unwrap_or(value)
}

/// Чьё число правит строка: длина или число делений и наименьшее из них.
enum Value<'v> {
    Length(&'v mut f32),
    Count(&'v mut usize, usize),
}

/// Строки страницы: у каждой фигуры поля стоят по-своему.
fn page(f: &mut Form<'_>, figure: &mut Figure) {
    use Value::{Count, Length};
    let rows: Vec<(&str, f32, f32, Value<'_>)> = match figure {
        Figure::Plane { width, height, columns, rows } => vec![
            (t!("Ширина:"), 76.0, 21.0, Length(width)),
            (t!("Высота:"), 76.0, 48.0, Length(height)),
            (t!("Делений u:"), 77.0, 76.0, Count(columns, 1)),
            (t!("Делений v:"), 77.0, 103.0, Count(rows, 1)),
        ],
        Figure::Cube { size: [x, y, z] } => {
            vec![(t!("Ширина:"), 76.0, 21.0, Length(x)), (t!("Высота:"), 76.0, 48.0, Length(y)), (t!("Глубина:"), 76.0, 76.0, Length(z))]
        }
        Figure::Sphere { radius, slices, stacks } => vec![
            (t!("Радиус:"), 86.0, 21.0, Length(radius)),
            (t!("Делений↔ :"), 86.0, 48.0, Count(slices, 3)),
            (t!("Делений↕ :"), 86.0, 76.0, Count(stacks, 3)),
        ],
        // Стрелки у цилиндра стоят наоборот, как и в PMX Editor.
        Figure::Cylinder { bottom, top, height, slices, stacks } => vec![
            (t!("Расширение:"), 86.0, 21.0, Length(bottom)),
            (t!("Сужение:"), 86.0, 48.0, Length(top)),
            (t!("Высота:"), 86.0, 76.0, Length(height)),
            (t!("Делений↕ :"), 86.0, 106.0, Count(slices, 3)),
            (t!("Делений↔ :"), 86.0, 134.0, Count(stacks, 3)),
        ],
        // Внутренний радиус — толщина трубки, внешний — радиус кольца. В PMX Editor подписи переставлены.
        Figure::Torus { inner, outer, sides, rings } => vec![
            (t!("Внутр размер:"), 96.0, 21.0, Length(inner)),
            (t!("Внешн размер:"), 96.0, 48.0, Length(outer)),
            (t!("Делений↔ :"), 96.0, 76.0, Count(sides, 3)),
            (t!("Делений↕ :"), 96.0, 103.0, Count(rings, 3)),
        ],
        Figure::Rope { length, segments } => {
            vec![(t!("Длина:"), 76.0, 21.0, Length(length)), (t!("Делений:"), 76.0, 48.0, Count(segments, 0))]
        }
    };
    for (title, x, y, value) in rows {
        match value {
            Length(v) => *v = sized(f, title, (x, y), *v, LENGTH),
            Count(v, min) => *v = sized(f, title, (x, y), *v as f32, count(min)) as usize,
        }
    }
}

/// Направление плоскости: буквы осей того же цвета, что и сами оси.
fn facing(f: &mut Form<'_>, own: &mut Primitives) {
    if f.check(359.0, 84.0, 41.0, "UV", own.uv) {
        own.uv ^= true;
    }
    f.group(356.0, 106.0, 92.0, 84.0, t!("Направление"));
    for (n, [a, b]) in [[0, 1], [0, 2], [1, 2]].into_iter().enumerate() {
        let y = 125.0 + 22.0 * n as f32;
        if f.radio(377.0, y - 2.0, 60.0, "", own.facing == n) {
            own.facing = n;
        }
        let axes = ["X", "Y", "Z"];
        if let Some(radio) = f.c.last.take() {
            let (name, on) = (format!("{} - {}", axes[a], axes[b]), own.facing == n);
            radio.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, &name));
        }
        f.name_in(397.0, y, 12.0, axes[a], INKS[a]);
        f.name(409.0, y, 10.0, "-");
        f.name_in(420.0, y, 12.0, axes[b], INKS[b]);
    }
}

/// Страница «Текст». Возвращает, нажали ли «Шрифт».
fn letters(f: &mut Form<'_>, own: &mut Primitives, file: Option<&str>) -> bool {
    let asked = f.press(195.0, 85.0, 56.0, 23.0, t!("Шрифт"));
    let shown = f.at(260.0, 88.0, 191.0, 17.0);
    let text = file.map_or_else(|| format!("{} / {}", own.face.name, own.face.size), str::to_owned);
    let font = own.face.id(f.c.ui.ctx(), 12.0, font(11.5));
    let painter = f.c.ui.painter().with_clip_rect(shown.intersect(f.c.ui.clip_rect()));
    let place = painter.text(shown.left_center(), Align2::LEFT_CENTER, &text, font, Color32::BLACK);
    let id = f.c.ui.scope_id().with("имя шрифта");
    f.c.ui.interact(place, id, egui::Sense::hover()).widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &text));
    if let Some(letters) = f.line(t!("Буквы"), 195.0, 114.0, 256.0, &own.letters) {
        own.letters = letters;
    }
    own.deviation = sized(f, t!("Отклон:"), (60.0, 86.0), own.deviation, FINE);
    own.depth = sized(f, t!("Толщина:"), (60.0, 114.0), own.depth, FINE);
    asked
}

impl App {
    pub(in crate::app) fn old_figure(&mut self, ctx: &egui::Context) {
        let (mut open, mut create, mut asked) = (true, false, false);
        let Some(model) = &self.model else {
            self.windows.figure = false;
            return;
        };
        let own = &mut self.form.primitives;
        let materials = &model.doc.pmx().materials;
        own.material = own.material.filter(|m| *m < materials.len());
        // Без Windows шрифт — это файл.
        let file = if cfg!(windows) { None } else { self.dialogs.usual_font().as_deref().map(file_name) };
        tool(ctx, t!("Создание примитивов"), vec2(493.0, 248.0), &mut open, |f| {
            create = f.press(173.0, 7.0, 72.0, 25.0, t!("Создать"));
            let new = own.new;
            for (x, y, w, title, on, flag) in [
                (12.0, 10.0, 70.0, t!("Новый"), true, &mut own.new),
                (90.0, 10.0, 80.0, t!("Контур"), new, &mut own.edge),
                (12.0, 29.0, 77.0, t!("Кость"), true, &mut own.bone),
                (90.0, 29.0, 80.0, t!("Каркас"), true, &mut own.body),
                (12.0, 51.0, 72.0, t!("Имя(авто)"), true, &mut own.auto),
            ] {
                f.when(on, |f| *flag ^= f.check(x, y, w, title, *flag));
            }
            f.label(250.0, 16.0, 54.0, t!("Позиция:"));
            let places = [304.0, 360.0, 416.0];
            if let Some(typed) = f.row_as(t!("Место фигуры"), &places, 13.0, 50.0, &own.position, 1.0, &one) {
                typed.put(&mut own.position);
            }
            let text = |i: usize| format!("{i:02} : {}", materials[i].name);
            let chosen = |i: usize| own.material == Some(i);
            let (count, main) = (materials.len(), own.material);
            let rows =
                Rows { count, text: &text, chosen: &chosen, main, reveal: false, marked: None, checks: None, colors: None, many: false };
            let rect = f.at(12.0, 73.0, 150.0, 160.0);
            f.c.dim = own.new;
            if let Some((i, _)) = f.c.list(t!("Материал фигуры"), rect, &rows, None) {
                own.material = Some(i);
            }
            let rect = f.at(174.0, 43.0, 307.0, 193.0);
            f.tabs(rect, &titles(), &mut own.page);
            if own.auto {
                titles()[own.page].clone_into(&mut own.name);
            }
            let name = f.at(84.0, 48.0, 78.0, 19.0);
            if let Some(typed) = f.c.field_aligned(t!("Имя фигуры"), name, &own.name, !own.auto, Align2::LEFT_CENTER) {
                own.name = typed;
            }
            match own.page {
                TEXT => asked = letters(f, own, file.as_deref()),
                n => page(f, &mut own.figures[n.min(TEXT)]),
            }
            match own.page {
                0 => facing(f, own),
                ROPE => {
                    if f.check(245.0, 150.0, 200.0, t!("Добавить мягкое тело"), own.soft) {
                        own.soft ^= true;
                    }
                    let ink = std::mem::replace(&mut f.c.ink, BLUE);
                    f.label(205.0, 180.0, 268.0, t!("※Своя кость встаёт туда, где закреплена верёвка."));
                    f.c.ink = ink;
                }
                _ => {}
            }
        });
        self.windows.figure = open;
        if asked {
            self.ask_face();
        }
        if create {
            self.create_primitive();
        }
    }

    /// «Шрифт»: окно Windows, а без неё — выбор файла.
    fn ask_face(&mut self) {
        if !cfg!(windows) {
            self.dialogs.choose_font();
        } else if sabi_ui::color::system_window()
            && let Some(face) = fonts::ask(&self.form.primitives.face)
        {
            self.form.primitives.face = face;
        }
    }

    fn glyphs(&mut self) -> Option<Vec<primitive::text::Glyph>> {
        use primitive::text::{Glyph, Loop, glyphs};
        let own = &self.form.primitives;
        if !cfg!(windows) {
            let text = own.letters.clone();
            return glyphs(&std::fs::read(self.dialogs.usual_font()?).ok()?, &text).ok();
        }
        let turned = |l: fonts::Loop| Loop { start: l.start, steps: l.steps };
        let found = fonts::letters(&own.face, &own.letters)?;
        Some(found.into_iter().map(|l| Glyph { loops: l.loops.into_iter().map(turned).collect(), advance: l.advance }).collect())
    }

    /// «Создать». Нового выбирают, а материал, вкладка и список остаются какими были.
    fn create_primitive(&mut self) {
        let glyphs = if self.form.primitives.page == TEXT { self.glyphs() } else { None };
        let own = &self.form.primitives;
        let blank = match own.page {
            TEXT => glyphs.and_then(|g| old::letters(&g, own.face.size, own.deviation, own.depth)),
            n => old::figure(&own.figures[n.min(TEXT)], own.facing, own.uv),
        };
        let (Some(blank), Some(model)) = (blank, &mut self.model) else { return };
        let p = model.doc.pmx();
        let names = if own.name.is_empty() {
            [
                fresh(t!("Новый материал"), p.materials.iter().map(|m| m.name.as_str())),
                fresh(t!("Новая кость"), p.bones.iter().map(|b| b.name.as_str())),
                fresh(t!("Новый каркас"), p.rigid_bodies.iter().map(|b| b.name.as_str())),
                fresh(t!("Новое мягкое тело"), p.soft_bodies.iter().map(|b| b.name.as_str())),
            ]
        } else {
            [(); 4].map(|()| own.name.clone())
        };
        let options = old::Options {
            names,
            position: own.position,
            material: own.material.filter(|_| !own.new),
            edge: own.edge,
            bone: own.bone,
            body: own.body,
            soft: own.soft && own.page == ROPE,
        };
        let made = model.doc.edit("Создать фигуру", primitive::SECTIONS, |p| {
            if options.soft {
                // В PMX 2.0 мягких тел нет: сохранённая модель их бы потеряла.
                p.header.version = 2.1;
            }
            old::create(p, &blank, &options)
        });
        model.reconcile();
        if made.bone.is_some() {
            model.selection.bone.set(made.bone);
        }
        if made.body.is_some() {
            model.selection.body.set(made.body);
        }
        model.select_vertices(made.vertices, SelectMode::Replace);
        if self.view.gizmo {
            self.show_old_handle();
        }
    }
}
