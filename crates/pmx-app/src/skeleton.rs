//! Меню «Скелет»: тела и соединения по выбранным костям, кость IK.

use eframe::egui;
use mmd_format::pmx::BodyShape;
use pmx_doc::build::{self, BodyOptions, IkOptions};

use crate::app::{OpenModel, WARNING_COLOR};
use crate::props::{combo_row, number_row};

const SHAPES: [(BodyShape, &str); 3] = [(BodyShape::Capsule, "капсула"), (BodyShape::Box, "коробка"), (BodyShape::Sphere, "шар")];

/// Состояние окон меню «Скелет». Настройки сохраняются между вызовами.
#[derive(Default)]
pub struct SkeletonTools {
    pub bodies_open: bool,
    pub ik_open: bool,
    body: BodyOptions,
    ik: IkOptions,
}

/// Окна меню «Скелет». Возвращает сообщение для строки состояния, когда что-то создано.
pub fn windows(ctx: &egui::Context, model: &mut OpenModel, tools: &mut SkeletonTools) -> Option<String> {
    bodies_window(ctx, model, tools).or_else(|| ik_window(ctx, model, tools))
}

fn bodies_window(ctx: &egui::Context, model: &mut OpenModel, tools: &mut SkeletonTools) -> Option<String> {
    if !tools.bodies_open {
        return None;
    }
    let mut notice = None;
    let (mut open, mut done) = (true, false);
    crate::pane::Window::new(t!("Тела по костям"))
        .open(&mut open)
        .collapsible(false)
        .default_pos(egui::pos2(380.0, 70.0))
        .default_width(400.0)
        .show(ctx, |ui| {
            let bones = model.selection.bone.all();
            let options = &mut tools.body;
            if bones.is_empty() {
                ui.colored_label(WARNING_COLOR, t!("Выберите кости на вкладке «Кости»: с Ctrl и Shift их можно выбрать несколько."));
            } else {
                ui.label(t!("Выбрано костей: {}. На каждую будет создано тело вдоль неё, с её именем.", bones.len()));
            }
            ui.add_space(4.0);
            egui::Grid::new("тела по костям").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                let titles: Vec<String> = SHAPES.iter().map(|(_, title)| crate::i18n::tr(title).to_owned()).collect();
                let current = SHAPES.iter().position(|(shape, _)| *shape == options.shape).unwrap_or(0);
                if let Some(pick) = combo_row(ui, t!("Форма"), t!("форма тел по костям"), current, &titles) {
                    options.shape = SHAPES[pick].0;
                }
                if let Some(v) = number_row(ui, t!("Толщина, доля длины"), options.thickness, 0.01, 0.01..=2.0) {
                    options.thickness = v;
                }
                if let Some(v) = number_row(ui, t!("Группа"), f32::from(options.group) + 1.0, 1.0, 1.0..=16.0) {
                    options.group = (v.round() as u8).clamp(1, 16) - 1;
                }
                if options.chain {
                    if let Some(v) = number_row(ui, t!("Масса"), options.mass, 0.01, 0.001..=1000.0) {
                        options.mass = v;
                    }
                    if let Some(v) = number_row(ui, t!("Размах соединений, °"), options.swing, 0.5, 0.0..=180.0) {
                        options.swing = v;
                    }
                }
            });
            ui.checkbox(&mut options.chain, t!("Цепочка для физики")).on_hover_text(t!(
                "Тело верхней из выбранных костей каждой ветви следует за костью, остальные отданы физике и привязаны соединениями к телу \
                 кости-предка: так делают волосы, юбки, хвосты. Без цепочки все тела следуют за костями, соединений нет."
            ));
            ui.checkbox(&mut options.fit, t!("Толщина по сетке"))
                .on_hover_text(t!("Радиус тела — по вершинам, которые держит кость; где их нет, берётся доля длины"));
            ui.checkbox(&mut options.ignore_own_group, t!("Не сталкиваться с телами своей группы"))
                .on_hover_text(t!("Соседние тела пряди перекрываются: если они сталкиваются друг с другом, прядь трясёт"));
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if ui.add_enabled(!bones.is_empty(), egui::Button::new(t!("Создать тела"))).clicked() {
                    let options = options.clone();
                    let built = model.doc.edit("Создать тела по костям", build::BODY_SECTIONS, |p| {
                        build::bodies_for_bones(p, &bones, &options)
                    });
                    // Созданное выбрано в своих списках: его сразу можно поправить разом.
                    model.selection.body.set_many(built.bodies.iter().copied(), None);
                    model.selection.joint.set_many(built.joints.iter().copied(), None);
                    notice = Some(t!("Создано тел: {}, соединений: {}", built.bodies.len(), built.joints.len()));
                    done = true;
                }
                if ui.button(t!("Закрыть")).clicked() {
                    done = true;
                }
            });
        });
    if done || !open {
        tools.bodies_open = false;
    }
    notice
}

fn ik_window(ctx: &egui::Context, model: &mut OpenModel, tools: &mut SkeletonTools) -> Option<String> {
    if !tools.ik_open {
        return None;
    }
    let mut notice = None;
    let (mut open, mut done) = (true, false);
    crate::pane::Window::new(t!("Кость IK"))
        .open(&mut open)
        .collapsible(false)
        .default_pos(egui::pos2(380.0, 70.0))
        .default_width(400.0)
        .show(ctx, |ui| {
            let end = model.selection.bone.primary();
            let options = &mut tools.ik;
            match end.and_then(|i| model.doc.pmx().bones.get(i)) {
                Some(bone) => ui.label(t!(
                    "Конец цепочки — кость «{}». Новая кость IK встанет на её место и будет тянуть её к себе, сгибая кости выше.",
                    bone.name
                )),
                None => ui.colored_label(WARNING_COLOR, t!("Выберите на вкладке «Кости» конец цепочки: например, лодыжку или запястье.")),
            };
            ui.add_space(4.0);
            egui::Grid::new("кость ik").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                if let Some(v) = number_row(ui, t!("Звеньев выше"), options.links as f32, 1.0, 1.0..=32.0) {
                    options.links = v.round().clamp(1.0, 32.0) as usize;
                }
                if let Some(v) = number_row(ui, t!("Повторов"), options.loop_count as f32, 1.0, 1.0..=255.0) {
                    options.loop_count = v.round() as i32;
                }
                if let Some(v) = number_row(ui, t!("Предел шага, °"), options.limit_angle, 1.0, 0.1..=360.0) {
                    options.limit_angle = v;
                }
            });
            ui.weak(t!("Кости с «ひざ» в имени получают предел «гнётся только назад», как колени стандартных моделей."));
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if ui.add_enabled(end.is_some(), egui::Button::new(t!("Создать IK"))).clicked()
                    && let Some(end) = end
                {
                    let options = options.clone();
                    match model.doc.edit("Создать кость IK", build::IK_SECTIONS, |p| build::ik_for_bone(p, end, &options)) {
                        Some(new) => {
                            let bone = &model.doc.pmx().bones[new];
                            notice = Some(t!("Создана кость «{}», звеньев: {}", bone.name, bone.ik.links.len()));
                            model.selection.bone.set(Some(new));
                            done = true;
                        }
                        None => notice = Some(t!("У этой кости нет родителей: сгибать нечего").to_owned()),
                    }
                }
                if ui.button(t!("Закрыть")).clicked() {
                    done = true;
                }
            });
        });
    if done || !open {
        tools.ik_open = false;
    }
    notice
}
