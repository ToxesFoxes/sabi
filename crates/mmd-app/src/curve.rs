//! Кривые сглаживания: одна панель на оба вида окна.

use eframe::egui::{self, Color32, Pos2, Rect, Role, Sense, Shape, Stroke, StrokeKind, Ui, WidgetInfo, pos2, vec2};
use mmd_scene::{Curve, Target};

use crate::app::App;
use crate::settings::Look;

/// В списке кривых ничего не выбрано.
pub const NO_ROW: usize = usize::MAX;

/// Строки списка: название и номера кривых ключа.
pub fn rows(app: &App) -> Vec<(&'static str, &'static [usize])> {
    let mut rows: Vec<(&'static str, &'static [usize])> =
        vec![(t!("ось X"), &[0]), (t!("ось Y"), &[1]), (t!("ось Z"), &[2]), (t!("поворот"), &[3])];
    if app.studio.target == Target::Stage {
        rows.extend([
            (crate::i18n::own!("кривая", "расстояние"), [4usize].as_slice()),
            (t!("угол обзора"), &[5]),
            (t!("всё сразу"), &[0, 1, 2, 3, 4, 5]),
        ]);
    } else {
        rows.push((t!("всё сразу"), &[0, 1, 2, 3]));
    }
    rows
}

fn wanted(app: &App) -> &'static [usize] {
    let rows = rows(app);
    match rows.get(app.curves.row) {
        Some(row) => row.1,
        None if by_selection(app) => &[],
        None => rows[0].1,
    }
}

/// Прежний вид, как в MMD, правит ключи, выбранные на шкале, а новый — отрезок, на котором стоит кадр.
fn by_selection(app: &App) -> bool {
    app.settings.look == Look::Legacy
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

/// Одинаковы ли у всех выбранных ключей показанные кривые: оси между собой не сравниваются.
pub fn alike(app: &App) -> bool {
    let (which, keys) = (wanted(app), app.studio.selected_curves());
    keys.iter().all(|k| which.iter().all(|i| k[*i] == keys[0][*i]))
}

/// Кривая на панели: у ключа под рукой, а в новом виде и заготовка для новых ключей.
pub fn now(app: &App) -> Curve {
    let index = wanted(app).first().copied().unwrap_or(0);
    if by_selection(app) {
        return app.studio.selected_curves().first().map_or(mmd_scene::LINEAR, |c| c[index]);
    }
    app.studio.curves().filter(|_| !app.settings.auto_curve).and_then(|c| c.get(index).copied()).unwrap_or(app.curves.own[index])
}

/// Скопировать кривые панели. В прежнем виде «всё сразу» берёт каждую ось свою, а одна строка — одну
/// кривую для всех осей.
pub fn copy(app: &mut App) {
    if !by_selection(app) {
        app.curves.copied = Some([now(app); 6]);
        return;
    }
    let Some(key) = app.studio.selected_curves().into_iter().next() else { return };
    app.curves.copied = Some(match wanted(app) {
        [] => return,
        [one] => [key[*one]; 6],
        // У кости нет расстояния и угла обзора: в буфере остаются прежние.
        _ => {
            let old = app.curves.copied.unwrap_or([mmd_scene::LINEAR; 6]);
            std::array::from_fn(|i| key.get(i).copied().unwrap_or(old[i]))
        }
    });
}

/// Вставить скопированное: каждую кривую в свою строку.
pub fn paste(app: &mut App) {
    if let Some(copied) = app.curves.copied {
        write(app, |i| copied[i], true);
    }
}

/// Задать кривую на панели и ключам на текущем отрезке.
pub fn set(app: &mut App, curve: Curve, remember: bool) {
    write(app, |_| curve, remember);
}

fn write(app: &mut App, curve: impl Fn(usize) -> Curve, remember: bool) {
    if wanted(app).is_empty() {
        return;
    }
    let mut change = vec![None; 6];
    for index in wanted(app) {
        change[*index] = Some(curve(*index));
    }
    let chosen = by_selection(app);
    if !chosen {
        for (own, new) in app.curves.own.iter_mut().zip(&change) {
            *own = new.unwrap_or(*own);
        }
    }
    if if chosen { app.studio.selected_curves().is_empty() } else { app.settings.auto_curve } {
        return;
    }
    if remember {
        app.studio.checkpoint();
    }
    if chosen {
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

/// Холст прежнего вида, точка в точку как в MMD: крестик берётся, только если нажать не дальше четырёх
/// точек от его середины.
fn old_canvas(app: &mut App, ui: &mut Ui, rect: Rect, style: &Style) {
    let response = ui.interact(rect, egui::Id::unique("кривая"), Sense::drag());
    response.widget_info(|| WidgetInfo::labeled(Role::Unknown, true, t!("кривая сглаживания")));
    let place = |x: u8, y: u8| pos2(rect.left() + f32::from(x), rect.top() + 127.0 - f32::from(y));
    let single = |app: &App| <[Curve; 1]>::try_from(shown(app)).ok().map(|[c]| c);
    if response.drag_started()
        && app.play.is_none()
        && let (Some(c), Some(at)) = (single(app), ui.input(|i| i.pointer.press_origin()))
    {
        let near = |knob: Pos2| (at.x - knob.x).abs() < 5.0 && (at.y - knob.y).abs() < 5.0;
        app.curves.drag = [place(c[0], c[1]), place(c[2], c[3])].into_iter().position(near);
        if app.curves.drag.is_some() {
            app.studio.checkpoint();
        }
    }
    if let (Some(knob), Some(at)) = (app.curves.drag, response.interact_pointer_pos())
        && response.dragged()
        && ui.input(|i| i.pointer.delta() != egui::Vec2::ZERO)
    {
        let part = |t: f32| t.floor().clamp(0.0, 127.0) as u8;
        let mut curve = now(app);
        (curve[knob * 2], curve[knob * 2 + 1]) = (part(at.x - rect.left()), part(rect.top() + 127.0 - at.y));
        set(app, curve, false);
    }
    if response.drag_stopped() {
        app.curves.drag = None;
    }

    ui.painter().rect(rect, 0.0, style.back, Stroke::new(1.0, style.line.gamma_multiply(0.4)), StrokeKind::Outside);
    let (painter, middle) = (ui.painter_at(rect), vec2(0.5, 0.5));
    // Сама кривая у MMD идёт до 128 и на точку выше крестиков.
    let lifted = |x: f32, y: f32| pos2(rect.left() + x, rect.top() + 126.0 - y) + middle;
    for c in shown(app) {
        let [x1, y1, x2, y2] = c.map(f32::from);
        let points = [lifted(0.0, 0.0), lifted(x1, y1), lifted(x2, y2), lifted(128.0, 128.0)];
        let line = (0..100).map(|i| bezier(points, i as f32 / 100.0)).collect();
        painter.add(Shape::line(line, Stroke::new(1.0, Color32::from_rgb(0, 0, 255))));
    }
    let Some(c) = single(app) else { return };
    let knobs = [place(c[0], c[1]) + middle, place(c[2], c[3]) + middle];
    for at in knobs {
        for d in [vec2(3.0, 3.0), vec2(3.0, -3.0)] {
            painter.line_segment([at - d, at + d], Stroke::new(2.0, style.knob));
        }
    }
    for (corner, knob) in [place(0, 0), place(127, 127)].into_iter().zip(knobs) {
        painter.line_segment([corner + middle, knob], Stroke::new(1.0, style.line));
    }
}

pub fn canvas(app: &mut App, ui: &mut Ui, rect: Rect, style: Style) {
    if style.legacy {
        return old_canvas(app, ui, rect, &style);
    }
    let response = ui.interact(rect, egui::Id::unique("кривая"), Sense::click_and_drag());
    response.widget_info(|| WidgetInfo::labeled(Role::Unknown, true, t!("кривая сглаживания")));
    let curve = now(app);
    let place =
        |x: u8, y: u8| pos2(rect.left() + f32::from(x) / 127.0 * rect.width(), rect.bottom() - f32::from(y) / 127.0 * rect.height());
    let knobs = [place(curve[0], curve[1]), place(curve[2], curve[3])];
    if response.drag_started()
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
    let [a, b] = [place(curve[0], curve[1]), place(curve[2], curve[3])];
    let ends = [place(0, 0), place(127, 127)];
    for i in 1..4 {
        let t = i as f32 / 4.0;
        let line = Stroke::new(1.0, style.line.gamma_multiply(0.12));
        painter.hline(rect.x_range(), egui::lerp(rect.y_range(), t), line);
        painter.vline(egui::lerp(rect.x_range(), t), rect.y_range(), line);
    }
    painter.line_segment([ends[0], a], Stroke::new(1.0, style.knob));
    painter.line_segment([ends[1], b], Stroke::new(1.0, style.knob));
    let line = (0..=32).map(|i| bezier([ends[0], a, b, ends[1]], i as f32 / 32.0)).collect();
    painter.add(Shape::line(line, Stroke::new(2.0, style.line)));
    for at in [a, b] {
        painter.circle(at, 5.0, style.back, Stroke::new(2.0, style.knob));
    }
}
