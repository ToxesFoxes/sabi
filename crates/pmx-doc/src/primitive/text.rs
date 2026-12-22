//! Объёмный текст: контуры букв из файла шрифта, залитые гранями.

use glam::{Vec2, Vec3};
use mmd_format::pmx::Pmx;
use ttf_parser::{Face, OutlineBuilder};

use super::{Created, FigureOptions, Outline, Shape, build};

pub struct Text<'a> {
    pub text: &'a str,
    /// Содержимое файла TTF, OTF или TTC.
    pub font: &'a [u8],
    /// Высота строки.
    pub height: f32,
    /// Толщина букв; 0 — плоские.
    pub depth: f32,
}

/// Собирает контуры букв, разбивая кривые на отрезки.
#[derive(Default)]
struct Pen {
    contours: Vec<Vec<Vec2>>,
    at: Vec2,
    shift: Vec2,
}

const STEPS: usize = 5;

impl Pen {
    fn put(&mut self, p: Vec2) {
        self.at = p;
        let p = p + self.shift;
        if let Some(contour) = self.contours.last_mut()
            && contour.last().is_none_or(|last| last.distance_squared(p) > 1e-6)
        {
            contour.push(p);
        }
    }
}

impl OutlineBuilder for Pen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.contours.push(Vec::new());
        self.put(Vec2::new(x, y));
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.put(Vec2::new(x, y));
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let (a, b, c) = (self.at, Vec2::new(x1, y1), Vec2::new(x, y));
        for t in (1..=STEPS).map(|k| k as f32 / STEPS as f32) {
            self.put(a.lerp(b, t).lerp(b.lerp(c, t), t));
        }
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let (a, b, c, d) = (self.at, Vec2::new(x1, y1), Vec2::new(x2, y2), Vec2::new(x, y));
        for t in (1..=STEPS).map(|k| k as f32 / STEPS as f32) {
            let (ab, bc, cd) = (a.lerp(b, t), b.lerp(c, t), c.lerp(d, t));
            self.put(ab.lerp(bc, t).lerp(bc.lerp(cd, t), t));
        }
    }
    fn close(&mut self) {}
}

fn area(contour: &[Vec2]) -> f32 {
    contour.iter().zip(contour.iter().cycle().skip(1)).map(|(a, b)| a.perp_dot(*b)).sum::<f32>() * 0.5
}

fn inside(point: Vec2, contour: &[Vec2]) -> bool {
    let mut odd = false;
    for (a, b) in contour.iter().zip(contour.iter().cycle().skip(1)) {
        if (a.y > point.y) != (b.y > point.y) && point.x < (b.x - a.x) * (point.y - a.y) / (b.y - a.y) + a.x {
            odd = !odd;
        }
    }
    odd
}

fn shape(text: &Text<'_>) -> Result<Shape, String> {
    let face = Face::parse(text.font, 0).map_err(|e| format!("файл шрифта не читается: {e}"))?;
    let mut pen = Pen::default();
    let line = f32::from(face.height()).max(1.0);
    let mut missing = 0;
    for (row, line_text) in text.text.lines().enumerate() {
        pen.shift = Vec2::new(0.0, -(row as f32) * line);
        for c in line_text.chars() {
            let Some(glyph) = face.glyph_index(c) else {
                missing += 1;
                continue;
            };
            face.outline_glyph(glyph, &mut pen);
            pen.shift.x += f32::from(face.glyph_hor_advance(glyph).unwrap_or(0));
        }
    }
    let mut contours: Vec<Vec<Vec2>> = pen.contours;
    contours.iter_mut().for_each(|c| {
        // Последняя точка часто повторяет первую.
        if c.len() > 1 && c[0].distance_squared(c[c.len() - 1]) < 1e-6 {
            c.pop();
        }
    });
    contours.retain(|c| c.len() >= 3 && area(c).abs() > 1e-3);
    if contours.is_empty() {
        return Err(if missing > 0 { "в этом шрифте нет таких букв" } else { "текст пустой" }.to_owned());
    }
    // Контур внутри нечётного числа других — отверстие ближайшего из них.
    let around = |i: usize| (0..contours.len()).filter(|&j| j != i && inside(contours[i][0], &contours[j])).collect::<Vec<_>>();
    let nests: Vec<Vec<usize>> = (0..contours.len()).map(around).collect();
    let scale = text.height / line;
    let points = || contours.iter().flatten();
    let (low, high) = points().fold((Vec2::INFINITY, Vec2::NEG_INFINITY), |(l, h), p| (l.min(*p), h.max(*p)));
    let (middle, size) = ((low + high) * 0.5, (high - low).max(Vec2::splat(1e-6)));
    let place = |p: Vec2, z: f32| ((p - middle) * scale).extend(z);
    let uv = |p: Vec2| [(p.x - low.x) / size.x, (high.y - p.y) / size.y];
    let half = text.depth.max(0.0) * 0.5;

    let mut s = Shape::default();
    for (i, outer) in contours.iter().enumerate().filter(|(i, _)| nests[*i].len().is_multiple_of(2)) {
        let holes = (0..contours.len()).filter(|&h| nests[h].len() == nests[i].len() + 1 && nests[h].contains(&i));
        let (mut flat, mut starts) = (outer.clone(), Vec::new());
        for hole in holes {
            starts.push(flat.len());
            flat.extend(&contours[hole]);
        }
        let numbers: Vec<f64> = flat.iter().flat_map(|p| [f64::from(p.x), f64::from(p.y)]).collect();
        let triangles = earcutr::earcut(&numbers, &starts, 2).map_err(|_| "контур буквы не заливается".to_owned())?;
        for (z, normal) in [(-half, Vec3::NEG_Z), (half, Vec3::Z)].into_iter().take(if half > 0.0 { 2 } else { 1 }) {
            let base = s.points.len() as u32;
            s.points.extend(flat.iter().map(|p| (place(*p, z), normal, uv(*p))));
            for t in triangles.as_chunks::<3>().0 {
                s.face(t.map(|v| base + v as u32));
            }
        }
    }
    if half > 0.0 {
        for (i, contour) in contours.iter().enumerate() {
            // Стенка смотрит от закрашенного: у отверстия — внутрь него.
            let hole = nests[i].len() % 2 == 1;
            let sign = if (area(contour) > 0.0) == hole { -1.0 } else { 1.0 };
            for (a, b) in contour.iter().zip(contour.iter().cycle().skip(1)) {
                let along = (*b - *a).normalize_or_zero();
                let normal = (Vec2::new(along.y, -along.x) * sign).extend(0.0);
                let base = s.points.len() as u32;
                for (p, z) in [(*a, -half), (*b, -half), (*a, half), (*b, half)] {
                    s.points.push((place(p, z), normal, uv(p)));
                }
                s.face([base, base + 1, base + 2]);
                s.face([base + 1, base + 3, base + 2]);
            }
        }
    }
    Ok(s)
}

/// Добавить текст в модель.
pub fn create(pmx: &mut Pmx, text: &Text<'_>, options: &FigureOptions) -> Result<Created, String> {
    let shape = shape(text)?;
    let reach = shape.points.iter().fold(Vec3::splat(0.01), |r, p| r.max(p.0.abs()));
    Ok(build(pmx, &shape, Outline::text(reach.into()), options))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_become_a_closed_mesh_with_holes() {
        // Шрифт берётся из системы: свой в проект ради теста не кладётся.
        let known =
            ["C:/Windows/Fonts/arial.ttf", "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf", "/System/Library/Fonts/Helvetica.ttc"];
        let Some(font) = known.iter().find_map(|f| std::fs::read(f).ok()) else { return };
        let options =
            FigureOptions {
                name: "текст".into(), position: [0.0, 5.0, 0.0], material: None, bone: false, body: true, soft_body: false
            };
        let mut p = Pmx::default();
        let made = create(&mut p, &Text { text: "ОB\ni", font: &font, height: 2.0, depth: 0.5 }, &options).unwrap();
        assert!(made.vertices.len() > 100 && p.rigid_bodies.len() == 1);
        // Объём замкнутой фигуры, посчитанный по граням, равен площади букв на толщину
        // и положителен: все грани смотрят наружу, отверстия не залиты.
        let corner = |v: u32| Vec3::from(p.vertices[v as usize].position);
        let volume: f32 = p.faces.as_chunks::<3>().0.iter().map(|t| corner(t[0]).dot(corner(t[1]).cross(corner(t[2]))) / 6.0).sum();
        let front: f32 = p
            .faces
            .as_chunks::<3>()
            .0
            .iter()
            .map(|t| t.map(|v| (corner(v), p.vertices[v as usize].normal)))
            .filter(|t| t.iter().all(|c| c.1 == [0.0, 0.0, -1.0]))
            .map(|[a, b, c]| (b.0 - a.0).cross(c.0 - a.0).length() / 2.0)
            .sum();
        assert!(front > 0.1 && (volume - front * 0.5).abs() < front * 0.01, "объём {volume}, лицо {front}");
        let flat = create(&mut p, &Text { text: "a", font: &font, height: 1.0, depth: 0.0 }, &options).unwrap();
        assert!(p.vertices[flat.vertices].iter().all(|v| v.position[2] == 0.0));
        assert!(create(&mut p, &Text { text: " ", font: &font, height: 1.0, depth: 0.0 }, &options).is_err());
        assert!(create(&mut p, &Text { text: "a", font: b"junk", height: 1.0, depth: 0.0 }, &options).is_err());
    }
}
