//! Рукоятки кости прежнего вида, как в MMD: крест с ободом для поворота и рука с двумя стрелками для сдвига.
//! Они лежат в плоскости экрана: вправо — это вправо на экране, а не вдоль оси кости.

use eframe::egui::emath::TSTransform;
use eframe::egui::{Color32, Mesh, Painter, Pos2, Shape, Stroke, StrokeKind, Vec2, pos2, vec2};
use mmd_scene::CameraValue;
use pmx_render::Lens;
use pmx_render::glam::Vec3;

/// За что взялась мышь.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    /// Лежачая полоса: влево и вправо.
    Across,
    /// Стоячая полоса: вверх и вниз.
    Along,
    /// Обод: вокруг взгляда.
    Round,
    Right,
    Up,
    /// Рука: сразу в обе стороны.
    Palm,
}

impl Part {
    /// Часть рукоятки поворота, а не сдвига.
    pub fn turns(self) -> bool {
        matches!(self, Part::Across | Part::Along | Part::Round)
    }
}

/// Часть рукоятки поворота под указателем; `d` отсчитано от кости. Обод важнее полос.
pub fn turn_part(d: Vec2) -> Option<Part> {
    let arm = |v: f32| (7.0..35.0).contains(&v.abs());
    match d.length_sq() {
        r if r > 1225.0 && r < 2025.0 => Some(Part::Round),
        _ if d.x.abs() < 7.0 && arm(d.y) => Some(Part::Along),
        _ if d.y.abs() < 7.0 && arm(d.x) => Some(Part::Across),
        _ => None,
    }
}

/// Часть рукоятки сдвига под указателем.
pub fn move_part(d: Vec2) -> Option<Part> {
    if d.x > -13.0 && d.x < 11.0 && d.y > -16.0 && d.y < 8.0 {
        Some(Part::Palm)
    } else if d.x.abs() < 8.0 && d.y > -61.0 && d.y < -42.0 {
        Some(Part::Up)
    } else if d.y.abs() < 8.0 && d.x > 41.0 && d.x < 61.0 {
        Some(Part::Right)
    } else {
        None
    }
}

/// Ось в сцене и угол поворота: мышь прошла от `from` до `to` (от кости), `pace` — быстрее или медленнее.
pub fn turn(part: Part, lens: &Lens, from: Vec2, to: Vec2, pace: f32) -> (Vec3, f32) {
    let by = (to - from) * pace * 0.01;
    match part {
        Part::Across => (lens.up(), -by.x),
        Part::Along => (lens.right(), -by.y),
        Part::Round if from.length_sq() > 1.0 && to.length_sq() > 1.0 => {
            let angle = (from.x * to.y - from.y * to.x).atan2(from.dot(to));
            // У MMD с Ctrl кость скачет на 36°, когда указатель проходит над ней: это огрех, и он не повторён.
            (lens.right().cross(lens.up()), -angle * pace)
        }
        _ => (Vec3::Z, 0.0),
    }
}

/// Сколько единиц сцены кость проходит вправо и вверх за одну точку мыши. MMD считает это от размера монитора
/// `screen`, а не от угла обзора, поэтому точно под указателем кость не остаётся. `depth` — глубина кости,
/// `picture` — размер картинки.
pub fn reach(camera: &CameraValue, depth: f32, picture: Vec2, screen: Vec2) -> Vec2 {
    let unit = picture.x * 1.2 / 1280.0;
    let rate = if camera.flat { vec2(0.9, 0.95) * -camera.distance } else { vec2(1.0, 1.05) };
    vec2(picture.x / picture.y / screen.x, 1.0 / screen.y) * rate * depth / unit
}

/// Сдвиг в осях сцены на `by` единиц вправо и вниз по экрану. MMD забывает здесь наклон камеры вбок и поворот
/// кости, которая её ведёт, и кость уходит от мыши в сторону: это огрех, и он не повторён.
pub fn shift(part: Part, lens: &Lens, by: Vec2) -> Vec3 {
    let (right, up) = (lens.right() * by.x, lens.up() * -by.y);
    match part {
        Part::Right => right,
        Part::Up => up,
        Part::Palm => right + up,
        _ => Vec3::ZERO,
    }
}

/// Насколько быстрее или медленнее поворот с Shift и Ctrl: у поворота Shift ускоряет впятеро, а не вдесятеро.
pub fn turn_pace(pace: f32) -> f32 {
    pace.min(5.0)
}

const DARK: Color32 = Color32::from_rgb(19, 19, 19);
const HOT: Color32 = Color32::from_rgb(255, 255, 0);

fn glass(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(r, g, b, 115)
}

/// Четырёхугольник с плавным переходом от первых двух углов к двум другим.
fn blend(painter: &Painter, corners: [Pos2; 4], from: Color32, to: Color32) {
    let mut mesh = Mesh::default();
    for (at, color) in corners.into_iter().zip([from, from, to, to]) {
        mesh.colored_vertex(at, color);
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(Shape::mesh(mesh));
}

pub fn draw_turn(painter: &Painter, c: Pos2, hot: Option<Part>) {
    let shine = Color32::from_rgba_unmultiplied(248, 248, 0, 179);
    let edge = Stroke::new(1.0, Color32::from_rgba_unmultiplied(19, 19, 19, 120));
    let pick = |part: Part, colors: [Color32; 2]| if hot == Some(part) { [shine; 2] } else { colors };
    let band = |colors: [Color32; 2], upright: bool| {
        let place = |along: f32, across: f32| c + if upright { vec2(across, along) } else { vec2(along, across) };
        for (from, to) in [(-36.0, -6.0), (6.0, 36.0)] {
            let color = |v: f32| colors[0].lerp_to_gamma(colors[1], (v + 36.0) / 72.0);
            blend(painter, [place(from, -5.0), place(from, 5.0), place(to, 5.0), place(to, -5.0)], color(from), color(to));
            painter.line_segment([place(from, -5.0), place(to, -5.0)], edge);
            painter.line_segment([place(from, 5.0), place(to, 5.0)], edge);
        }
    };
    band(pick(Part::Along, [glass(255, 91, 38), glass(192, 0, 0)]), true);
    band(pick(Part::Across, [glass(0, 216, 255), glass(0, 28, 255)]), false);
    let [ring, _] = pick(Part::Round, [glass(0, 225, 30); 2]);
    painter.circle_stroke(c, 40.0, Stroke::new(9.0, ring));
    painter.circle_stroke(c, 45.0, edge);
    painter.circle_stroke(c, 35.5, edge);
}

pub fn draw_move(painter: &Painter, c: Pos2, hot: Option<Part>) {
    let edge = Stroke::new(1.0, Color32::from_gray(40));
    let shaft = |a: Pos2, b: Pos2| {
        for (width, color) in [(3.5, Color32::from_gray(70)), (1.8, Color32::from_gray(225))] {
            painter.line_segment([a, b], Stroke::new(width, color));
        }
    };
    shaft(c, c - vec2(0.0, 49.0));
    shaft(c, c + vec2(47.0, 0.0));
    let head = |points: [Vec2; 3], own: [Color32; 2], on: bool| {
        let [a, b, tip] = points.map(|p| c + p);
        let [light, deep] = if on { [HOT; 2] } else { own };
        let mut mesh = Mesh::default();
        for (at, color) in [(a, light), (b, deep), (tip, deep)] {
            mesh.colored_vertex(at, color);
        }
        mesh.add_triangle(0, 1, 2);
        painter.add(Shape::mesh(mesh));
        painter.add(Shape::closed_line(vec![a, b, tip], edge));
    };
    let green = [Color32::from_rgb(150, 255, 150), Color32::from_rgb(60, 215, 90)];
    let red = [Color32::from_rgb(255, 120, 235), Color32::from_rgb(225, 65, 72)];
    head([vec2(-8.0, -48.5), vec2(8.0, -48.5), vec2(0.0, -62.0)], green, hot == Some(Part::Up));
    head([vec2(47.0, -8.0), vec2(47.0, 8.0), vec2(61.0, 0.0)], red, hot == Some(Part::Right));
    // Ладонь: пальцы — толстые штрихи с тёмной каймой.
    let fingers =
        [[-3.5, -4.0, -11.5, -8.0], [-2.5, -6.0, -5.0, -14.5], [0.0, -7.0, 0.5, -16.0], [2.5, -6.0, 5.0, -14.5], [4.0, -2.0, 9.5, -10.0]];
    let skin = if hot == Some(Part::Palm) { Color32::from_rgb(255, 0, 0) } else { Color32::WHITE };
    for (grow, color) in [(1.0, Color32::from_gray(90)), (0.0, skin)] {
        for [x, y, u, v] in fingers {
            let (from, to) = (c + vec2(x, y), c + vec2(u, v));
            painter.line_segment([from, to], Stroke::new(2.6 + grow * 2.0, color));
            painter.circle_filled(to, 1.3 + grow, color);
        }
        painter.circle_filled(c + vec2(-0.5, 0.5), 6.3 + grow, color);
    }
    painter.circle_filled(c + vec2(-0.5, 0.5), 4.5, Color32::WHITE);
}

/// Что за значок в углу и как он сейчас нарисован.
pub struct Sign {
    pub turns: bool,
    pub letter: &'static str,
    pub color: Color32,
    pub hot: bool,
    pub able: bool,
    /// Камерный значок: у сцены в углу буквы стоит маленькая камера.
    pub camera: bool,
}

/// Значок в углу картинки: буква оси и стрелки сдвига либо круговая стрелка. `k` — во сколько раз крупнее обычного.
pub fn draw_sign(painter: &Painter, c: Pos2, k: f32, sign: &Sign) {
    let first = painter.add(Shape::Noop);
    sign_shapes(painter, c, sign);
    let last = painter.add(Shape::Noop);
    // Значок рисуется обычным и растягивается от своей середины, как картинка у MMD.
    let grow = TSTransform::new(c.to_vec2() * (1.0 - k), k);
    painter.ctx().graphics_mut(|g| g.entry(painter.layer_id()).transform_range(first, last, grow));
}

fn sign_shapes(painter: &Painter, c: Pos2, sign: &Sign) {
    let grey = Color32::from_gray(127);
    let body = if sign.hot && sign.able { HOT } else { grey };
    let letter = || {
        let font = crate::theme::serif(30.0);
        for d in [vec2(-1.0, 0.0), vec2(1.0, 0.0), vec2(0.0, -1.0), vec2(0.0, 1.0)] {
            painter.text(c + d, eframe::egui::Align2::CENTER_CENTER, sign.letter, font.clone(), DARK);
        }
        let color = if sign.able { sign.color } else { grey };
        painter.text(c, eframe::egui::Align2::CENTER_CENTER, sign.letter, font, color);
    };
    if sign.turns {
        let place = |i: usize| {
            let (s, k) = (i as f32 / 40.0 * std::f32::consts::TAU).sin_cos();
            pos2(c.x + s * 14.0, c.y + 1.0 - k * 10.5)
        };
        // Нижняя дуга со стрелкой проходит перед буквой, верхняя — за ней.
        let arc = |parts: &[(usize, usize)]| {
            for (width, color) in [(7.0, DARK), (4.6, body)] {
                for (from, to) in parts {
                    painter.add(Shape::line((*from..=*to).map(place).collect(), Stroke::new(width, color)));
                }
            }
        };
        arc(&[(0, 13), (27, 40)]);
        letter();
        arc(&[(12, 18), (22, 28)]);
        let tip = place(20) + vec2(-1.5, 0.0);
        painter.add(Shape::convex_polygon(vec![tip, tip + vec2(6.0, -5.5), tip + vec2(6.0, 5.5)], body, Stroke::new(1.0, DARK)));
    } else {
        for d in [vec2(1.0, 0.0), vec2(-1.0, 0.0), vec2(0.0, 1.0), vec2(0.0, -1.0)] {
            let long = if d.x == 0.0 { 15.0 } else { 18.0 };
            let (base, tip, side) = (c + d * (long - 7.0), c + d * long, vec2(d.y, d.x) * 6.0);
            painter.line_segment([c, base], Stroke::new(6.5, DARK));
            painter.line_segment([c, base], Stroke::new(4.5, body));
            painter.add(Shape::convex_polygon(vec![tip, base + side, base - side], body, Stroke::new(1.0, DARK)));
        }
        letter();
    }
    if sign.camera {
        let case = eframe::egui::Rect::from_min_size(c + vec2(-13.0, 4.0), vec2(12.0, 9.0));
        painter.rect(case, 0.0, Color32::from_gray(180), Stroke::new(1.0, DARK), StrokeKind::Inside);
        let nose = vec![case.right_center(), case.right_center() + vec2(4.0, -3.0), case.right_center() + vec2(4.0, 3.0)];
        painter.add(Shape::convex_polygon(nose, Color32::from_gray(180), Stroke::new(1.0, DARK)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pointer_finds_every_part() {
        for (x, y, part) in [
            (20.0, 0.0, Some(Part::Across)),
            (-20.0, 3.0, Some(Part::Across)),
            (0.0, -20.0, Some(Part::Along)),
            (28.0, 28.0, Some(Part::Round)),
            (40.0, 0.0, Some(Part::Round)),
            (15.0, 15.0, None),
            (0.0, 0.0, None),
        ] {
            assert_eq!(turn_part(vec2(x, y)), part, "{x} {y}");
        }
        for (x, y, part) in [
            (50.0, 0.0, Some(Part::Right)),
            (0.0, -50.0, Some(Part::Up)),
            (0.0, 0.0, Some(Part::Palm)),
            (30.0, 0.0, None),
            (0.0, 50.0, None),
        ] {
            assert_eq!(move_part(vec2(x, y)), part, "{x} {y}");
        }
    }

    /// Ждать числа, посчитанные по формуле MMD руками.
    #[test]
    fn a_bone_is_moved_by_the_size_of_the_monitor() {
        let camera = CameraValue { flat: false, distance: -45.0, ..CameraValue::default() };
        let picture = vec2(1280.0, 720.0);
        let close = |a: Vec2, b: Vec2| assert!((a - b).length() < 1e-5, "{a:?} {b:?}");
        close(reach(&camera, 48.0, picture, vec2(1920.0, 1080.0)), vec2(0.037_037, 0.038_889));
        close(reach(&camera, 48.0, picture, vec2(2560.0, 1440.0)), vec2(0.027_778, 0.029_167));
        // Угол обзора ничего не меняет, а без перспективы вместо глубины — расстояние камеры.
        close(reach(&CameraValue { fov: 90.0, ..camera }, 48.0, picture, vec2(1920.0, 1080.0)), vec2(0.037_037, 0.038_889));
        close(reach(&CameraValue { flat: true, ..camera }, 1.0, picture, vec2(1920.0, 1080.0)), vec2(0.031_25, 0.032_986));
    }

    #[test]
    fn a_shift_goes_where_the_mouse_goes() {
        let lens =
            |rotation: Vec3| Lens::new(Vec3::ZERO, CameraValue { rotation, ..CameraValue::default() }.turn(), 45.0, 30.0, false, 1.0);
        let level = lens(Vec3::ZERO);
        assert!(shift(Part::Palm, &level, vec2(2.0, -3.0)).distance(Vec3::new(2.0, 3.0, 0.0)) < 1e-5);
        for rotation in [Vec3::new(0.0, 0.0, 1.0), Vec3::new(0.4, 0.7, -1.0)] {
            let lens = lens(rotation);
            let seen = |part: Part, by: Vec2| {
                let to = shift(part, &lens, by);
                vec2(to.dot(lens.right()), -to.dot(lens.up()))
            };
            assert!((seen(Part::Palm, vec2(2.0, -3.0)) - vec2(2.0, -3.0)).length() < 1e-5);
            assert!((seen(Part::Right, vec2(2.0, 9.0)) - vec2(2.0, 0.0)).length() < 1e-5);
            assert!((seen(Part::Up, vec2(9.0, -3.0)) - vec2(0.0, -3.0)).length() < 1e-5);
        }
        let tilted = shift(Part::Right, &lens(Vec3::new(0.0, 0.0, 1.0)), vec2(1.0, 0.0));
        assert!(tilted.y.abs() > 0.8, "наклонённая камера наклоняет и сдвиг: {tilted}");
    }
}
