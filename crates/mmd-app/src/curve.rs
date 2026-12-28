//! Кривые сглаживания: одна панель на оба вида окна.

use eframe::egui::{self, Color32, Pos2, Rect, Role, Sense, Shape, Stroke, StrokeKind, Ui, WidgetInfo, pos2, vec2};
use mmd_scene::{Curve, Target};

use crate::app::App;
use crate::settings::Look;

/// Строки списка: название и номера кривых ключа.
pub fn rows(app: &App) -> Vec<(&'static str, &'static [usize])> {
    let mut rows: Vec<(&'static str, &'static [usize])> =
        vec![(t!("ось X"), &[0]), (t!("ось Y"), &[1]), (t!("ось Z"), &[2]), (t!("поворот"), &[3])];
    if app.studio.target == Target::Stage {
        rows.extend([(t!("расстояние"), [4usize].as_slice()), (t!("угол обзора"), &[5]), (t!("всё сразу"), &[0, 1, 2, 3, 4, 5])]);
    } else {
        rows.push((t!("всё сразу"), &[0, 1, 2, 3]));
    }
    rows
}

fn wanted(app: &App) -> &'static [usize] {
    let rows = rows(app);
    rows.get(app.curves.row).unwrap_or(&rows[0]).1
}

/// Прежний вид, как в MMD, правит ключи, выбранные на шкале, а новый — отрезок, на котором стоит кадр.
fn by_selection(app: &App) -> bool {
    app.settings.look == Look::Legacy && !app.settings.auto_curve
}

/// Все кривые на панели. Ничего не выбрано — пусто, ключей несколько — линии рисуются вместе.
pub fn shown(app: &App) -> Vec<Curve> {
    if !by_selection(app) {
        return vec![now(app)];
    }
    let which = wanted(app);
    let mut all: Vec<Curve> = app.studio.selected_curves().iter().flat_map(|c| which.iter().map(|i| c[*i])).collect();
    all.sort_unstable();
    all.dedup();
    all
}

/// Кривая на панели: у ключа под рукой или заготовка для новых ключей.
pub fn now(app: &App) -> Curve {
    let index = wanted(app)[0];
    if by_selection(app) {
        return app.studio.selected_curves().first().map_or(app.curves.own[index], |c| c[index]);
    }
    app.studio.curves().filter(|_| !app.settings.auto_curve).and_then(|c| c.get(index).copied()).unwrap_or(app.curves.own[index])
}

/// Задать кривую на панели и ключам на текущем отрезке.
pub fn set(app: &mut App, curve: Curve, remember: bool) {
    let which = wanted(app);
    let mut change = vec![None; 6];
    for index in which {
        change[*index] = Some(curve);
        app.curves.own[*index] = curve;
    }
    if app.settings.auto_curve {
        return;
    }
    if remember {
        app.studio.checkpoint();
    }
    if by_selection(app) {
        app.studio.set_selected_curves(&change);
    } else {
        app.studio.set_curves(&change);
    }
}

pub struct Style {
    pub back: Color32,
    pub line: Color32,
    pub knob: Color32,
    /// Красные крестики вместо кружков с рычагами.
    pub legacy: bool,
}

/// Точка кривой Безье по четырём опорным.
fn bezier(p: [Pos2; 4], t: f32) -> Pos2 {
    let s = 1.0 - t;
    let mix = |[a, b, c, d]: [f32; 4]| s * s * s * a + 3.0 * s * s * t * b + 3.0 * s * t * t * c + t * t * t * d;
    pos2(mix(p.map(|p| p.x)), mix(p.map(|p| p.y)))
}

pub fn canvas(app: &mut App, ui: &mut Ui, rect: Rect, style: Style) {
    let response = ui.interact(rect, egui::Id::unique("кривая"), Sense::click_and_drag());
    response.widget_info(|| WidgetInfo::labeled(Role::Unknown, true, t!("кривая сглаживания")));
    let single = shown(app).len() == 1;
    let curve = now(app);
    let place =
        |x: u8, y: u8| pos2(rect.left() + f32::from(x) / 127.0 * rect.width(), rect.bottom() - f32::from(y) / 127.0 * rect.height());
    let knobs = [place(curve[0], curve[1]), place(curve[2], curve[3])];
    if single
        && response.drag_started()
        && let Some(at) = ui.input(|i| i.pointer.press_origin())
    {
        // Берётся ближайшая точка: попадать точно в крестик не нужно.
        app.curves.drag = Some(usize::from(knobs[1].distance(at) < knobs[0].distance(at)));
        if !app.settings.auto_curve {
            app.studio.checkpoint();
        }
    }
    if let (Some(knob), Some(at)) = (app.curves.drag, response.interact_pointer_pos().filter(|_| response.dragged())) {
        let part = |t: f32| (t.clamp(0.0, 1.0) * 127.0).round() as u8;
        let (x, y) = (part((at.x - rect.left()) / rect.width()), part((rect.bottom() - at.y) / rect.height()));
        let mut curve = curve;
        (curve[knob * 2], curve[knob * 2 + 1]) = (x, y);
        set(app, curve, false);
    }
    if response.drag_stopped() {
        app.curves.drag = None;
    }

    let painter = ui.painter_at(rect.expand(6.0));
    painter.rect(rect, 0.0, style.back, Stroke::new(1.0, style.line.gamma_multiply(0.4)), StrokeKind::Outside);
    let all = shown(app);
    let line_of = |curve: &Curve| -> Vec<Pos2> {
        let points = [place(0, 0), place(curve[0], curve[1]), place(curve[2], curve[3]), place(127, 127)];
        (0..=32).map(|i| bezier(points, i as f32 / 32.0)).collect()
    };
    if style.legacy {
        // Линии ключей синие, а заготовка для новых ключей чёрная.
        let line = if app.settings.auto_curve { style.line } else { Color32::from_rgb(0, 0, 230) };
        painter.extend(all.iter().map(|c| Shape::line(line_of(c), Stroke::new(1.0, line))));
    }
    let [curve] = all[..] else { return };
    let [a, b] = [place(curve[0], curve[1]), place(curve[2], curve[3])];
    let ends = [place(0, 0), place(127, 127)];
    if !style.legacy {
        for i in 1..4 {
            let t = i as f32 / 4.0;
            let line = Stroke::new(1.0, style.line.gamma_multiply(0.12));
            painter.hline(rect.x_range(), egui::lerp(rect.y_range(), t), line);
            painter.vline(egui::lerp(rect.x_range(), t), rect.y_range(), line);
        }
        painter.line_segment([ends[0], a], Stroke::new(1.0, style.knob));
        painter.line_segment([ends[1], b], Stroke::new(1.0, style.knob));
    }
    if !style.legacy {
        painter.add(Shape::line(line_of(&curve), Stroke::new(2.0, style.line)));
    }
    for at in [a, b] {
        if style.legacy {
            for d in [vec2(3.5, 3.5), vec2(3.5, -3.5)] {
                painter.line_segment([at - d, at + d], Stroke::new(1.5, style.knob));
            }
        } else {
            painter.circle(at, 5.0, style.back, Stroke::new(2.0, style.knob));
        }
    }
}
