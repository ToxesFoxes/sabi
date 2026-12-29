//! Какие вершины не заслонены гранями. PMX Editor проверяет это видеокартой, рисуя модель
//! во вспомогательную картинку; здесь та же картинка считается на процессоре.

use glam::{DVec3, Vec3};

use crate::pick::PickView;

/// Точка картинки: глубина ближайшей грани и её угол, ближайший к точке.
#[derive(Clone, Copy)]
struct Cell {
    depth: f32,
    corner: u32,
}

const EMPTY: Cell = Cell { depth: 1.0, corner: u32::MAX };
/// Ближе этого к плоскости камеры вершина считается стоящей позади неё.
const BEHIND: f64 = 1e-6;

struct Corner {
    /// Место на картинке, умноженное на `w`, и само `w`.
    at: DVec3,
    /// Глубина, умноженная на `w`.
    depth: f64,
}

impl PickView {
    /// Видна ли каждая вершина. Размер вида должен быть в точках экрана.
    ///
    /// `triangles` — видимые грани и двусторонние ли они. `by_face`: вершина видна, если рядом с ней видна
    /// часть её собственной грани; иначе — если перед ней ничего нет. `reach` — границы глубины камеры.
    pub fn front_vertices(&self, positions: &[[f32; 3]], triangles: &[([u32; 3], bool)], by_face: bool, reach: [f32; 2]) -> Vec<bool> {
        let size = self.size();
        let (width, height) = ((size.x as usize).clamp(1, 8192), (size.y as usize).clamp(1, 8192));
        let (eye, forward) = (self.eye(), self.forward());
        let away: Vec<f32> = positions.iter().map(|p| (Vec3::from(*p) - eye).dot(forward)).collect();
        // Границы глубины поджаты к модели: иначе её точности не хватает.
        let nearest = away.iter().copied().fold(f32::MAX, f32::min);
        let farthest = away.iter().copied().fold(f32::MIN, f32::max);
        let near = f64::from((nearest * 0.9).max(reach[0]));
        let far = f64::from((farthest * 1.1).min(reach[1])).max(near + 1e-3);
        let flat = self.is_flat();
        let corners: Vec<Corner> = positions
            .iter()
            .zip(&away)
            .map(|(p, away)| {
                let clip = self.clip(*p).as_dvec4();
                let x = (clip.x + clip.w) * 0.5 * width as f64;
                let y = (clip.w - clip.y) * 0.5 * height as f64;
                let depth = (f64::from(*away) - near) / (far - near) * if flat { 1.0 } else { far };
                Corner { at: DVec3::new(x, y, clip.w), depth }
            })
            .collect();

        let mut cells = vec![EMPTY; width * height];
        let workers = std::thread::available_parallelism().map_or(1, |n| n.get()).min(8);
        let rows = height.div_ceil(workers);
        std::thread::scope(|scope| {
            for (n, band) in cells.chunks_mut(rows * width).enumerate() {
                let corners = &corners;
                scope.spawn(move || {
                    for (triangle, both) in triangles {
                        fill(band, width, n * rows, corners, *triangle, *both);
                    }
                });
            }
        });

        let inside = |v: f64, end: f64| (0.0..=end).contains(&v);
        let seen = |(i, corner): (usize, &Corner)| {
            let w = corner.at.z;
            if w.partial_cmp(&BEHIND) != Some(std::cmp::Ordering::Greater) {
                return false;
            }
            let (x, y, depth) = (corner.at.x / w, corner.at.y / w, corner.depth / w);
            if !inside(x, width as f64) || !inside(y, height as f64) || !inside(depth, 1.0) {
                return false;
            }
            let (x, y) = ((x as usize).min(width - 1), (y as usize).min(height - 1));
            if !by_face {
                return depth * 0.99 < f64::from(cells[y * width + x].depth);
            }
            (y.saturating_sub(1)..=(y + 1).min(height - 1))
                .any(|y| (x.saturating_sub(1)..=(x + 1).min(width - 1)).any(|x| cells[y * width + x].corner == i as u32))
        };
        corners.iter().enumerate().map(seen).collect()
    }
}

/// Закрасить треугольником строки картинки, начиная с `top`.
fn fill(band: &mut [Cell], width: usize, top: usize, corners: &[Corner], triangle: [u32; 3], both: bool) {
    let [Some(a), Some(b), Some(c)] = triangle.map(|v| corners.get(v as usize)) else { return };
    let own = [a, b, c];
    if own.iter().all(|c| c.at.z <= BEHIND) {
        return;
    }
    let area = a.at.dot(b.at.cross(c.at));
    // Лицом к камере обход идёт по часовой стрелке.
    if !area.is_normal() || (area < 0.0 && !both) {
        return;
    }
    let sides = [b.at.cross(c.at) / area, c.at.cross(a.at) / area, a.at.cross(b.at) / area];
    let end = band.len() / width;
    // Грань, часть которой позади камеры, может занять любое место картинки.
    let span = |axis: usize, from: usize, count: usize| -> std::ops::Range<usize> {
        if own.iter().any(|c| c.at.z <= BEHIND) {
            return 0..count;
        }
        let places = own.map(|c| c.at[axis] / c.at.z - from as f64);
        let (low, high) = (places.iter().copied().fold(f64::MAX, f64::min), places.iter().copied().fold(f64::MIN, f64::max));
        (low.max(0.0) as usize)..((high.max(-1.0) + 1.0) as usize).min(count)
    };
    let columns = span(0, 0, width);
    for row in span(1, top, end) {
        for column in columns.clone() {
            let at = DVec3::new(column as f64 + 0.5, (top + row) as f64 + 0.5, 1.0);
            let part = sides.map(|side| side.dot(at));
            if part.iter().any(|p| *p < 0.0) {
                continue;
            }
            let depth = part[0] * a.depth + part[1] * b.depth + part[2] * c.depth;
            let cell = &mut band[row * width + column];
            if !(0.0..=1.0).contains(&depth) || depth as f32 > cell.depth {
                continue;
            }
            let nearest = if part[0] >= part[1] && part[0] >= part[2] { 0 } else { 1 + usize::from(part[2] > part[1]) };
            *cell = Cell { depth: depth as f32, corner: triangle[nearest] };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Camera;

    type Scene = (Vec<[f32; 3]>, Vec<([u32; 3], bool)>);

    /// Два квадрата друг за другом: ближний закрывает середину дальнего.
    fn scene() -> Scene {
        let square = |half: f32, z: f32| [[-half, 10.0 - half, z], [-half, 10.0 + half, z], [half, 10.0 + half, z], [half, 10.0 - half, z]];
        let mut positions = square(4.0, -2.0).to_vec();
        positions.extend(square(1.0, 2.0));
        positions.extend(square(6.0, 3.0));
        let faces = [0, 4, 8].into_iter().flat_map(|n| [([n, n + 1, n + 2], false), ([n, n + 2, n + 3], false)]).collect();
        (positions, faces)
    }

    fn view() -> PickView {
        let mut camera = Camera::default();
        camera.place(Vec3::new(0.0, 10.0, -60.0), Vec3::new(0.0, 10.0, 0.0), Vec3::Y);
        PickView::new(&camera, 600.0, 600.0)
    }

    #[test]
    fn a_nearer_face_hides_what_is_behind_it() {
        let (positions, faces) = scene();
        for by_face in [true, false] {
            let seen = view().front_vertices(&positions, &faces, by_face, [1.0, 100_000.0]);
            assert_eq!(seen[..4], [true; 4], "{by_face}");
            assert_eq!(seen[4..8], [false; 4], "{by_face}");
            assert_eq!(seen[8..], [true; 4], "{by_face}");
        }
    }

    #[test]
    fn a_face_seen_from_behind_does_not_count() {
        let (positions, mut faces) = scene();
        faces.iter_mut().for_each(|(t, _)| t.swap(1, 2));
        assert!(!view().front_vertices(&positions, &faces, true, [1.0, 100_000.0]).contains(&true));
        faces.iter_mut().for_each(|(_, both)| *both = true);
        assert!(view().front_vertices(&positions, &faces, true, [1.0, 100_000.0])[0]);
    }
}
