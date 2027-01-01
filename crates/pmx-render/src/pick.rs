//! Выбор вершин, костей и других точек модели по их положению на экране.

use glam::{Mat4, Vec2, Vec3};

use crate::camera::Camera;

/// Вид, через который смотрят на модель: всё нужное, чтобы узнать, где
/// точка модели окажется на экране.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PickView {
    view_proj: Mat4,
    inverse: Mat4,
    eye: Vec3,
    size: Vec2,
}

impl PickView {
    /// `width` и `height` — размер 3D-вида в тех же единицах, в которых
    /// потом задаются точки и прямоугольники выбора.
    pub fn new(camera: &Camera, width: f32, height: f32) -> Self {
        let size = Vec2::new(width.max(1.0), height.max(1.0));
        let view_proj = camera.projection(size.x / size.y) * camera.view();
        Self { view_proj, inverse: view_proj.inverse(), eye: camera.eye(), size }
    }

    /// Положение точки на экране: x вправо, y вниз, от левого верхнего угла.
    /// `None` — точка позади камеры.
    pub fn project(&self, point: [f32; 3]) -> Option<Vec2> {
        let clip = self.view_proj * Vec3::from(point).extend(1.0);
        // Нечисловое значение тоже отсекается: сравнение с ним ложно.
        if clip.w.partial_cmp(&1e-6) != Some(std::cmp::Ordering::Greater) {
            return None;
        }
        let ndc = clip.truncate() / clip.w;
        Some(Vec2::new((ndc.x * 0.5 + 0.5) * self.size.x, (0.5 - ndc.y * 0.5) * self.size.y))
    }

    /// Доля пути от `a` к `b` в пространстве по доле `seen` того же пути на экране: с перспективой они разные.
    pub fn share(&self, a: [f32; 3], b: [f32; 3], seen: f32) -> f32 {
        let (near, far) = (self.clip(a).w * seen, self.clip(b).w * (1.0 - seen));
        near / (near + far)
    }

    pub(crate) fn size(&self) -> Vec2 {
        self.size
    }

    pub(crate) fn clip(&self, point: [f32; 3]) -> glam::Vec4 {
        self.view_proj * Vec3::from(point).extend(1.0)
    }

    /// Нет ли у вида перспективы.
    pub(crate) fn is_flat(&self) -> bool {
        self.view_proj.row(3).truncate().length_squared() < 1e-12
    }

    /// Обращена ли поверхность с такой нормалью к камере.
    pub fn faces_camera(&self, point: [f32; 3], normal: [f32; 3]) -> bool {
        Vec3::from(normal).dot(self.eye - Vec3::from(point)) > 0.0
    }

    /// Луч от камеры через точку экрана: начало и единичное направление.
    pub fn ray(&self, point: Vec2) -> (Vec3, Vec3) {
        let ndc = Vec3::new(point.x / self.size.x * 2.0 - 1.0, 1.0 - point.y / self.size.y * 2.0, 1.0);
        let far = self.inverse.project_point3(ndc);
        (self.eye, (far - self.eye).normalize_or(Vec3::Z))
    }

    /// Куда смотрит камера: направление через середину вида.
    pub fn forward(&self) -> Vec3 {
        self.ray(self.size * 0.5).1
    }

    /// Откуда смотрит камера.
    pub fn eye(&self) -> Vec3 {
        self.eye
    }

    /// Сколько единиц модели приходится на одну точку экрана рядом с `point`.
    pub fn units_per_pixel(&self, point: Vec3) -> f32 {
        let Some(screen) = self.project(point.into()) else { return 0.0 };
        let (a, b) = (self.ray(screen).1, self.ray(screen + Vec2::X).1);
        self.eye.distance(point) * a.distance(b)
    }

    fn depth(&self, point: [f32; 3]) -> f32 {
        self.eye.distance_squared(Vec3::from(point))
    }
}

/// Вершины, попавшие в прямоугольник на экране. `allowed` отсеивает
/// вершины, которые выбирать нельзя (скрытые, отвёрнутые от камеры).
pub fn in_rect(view: &PickView, positions: &[[f32; 3]], a: Vec2, b: Vec2, allowed: impl Fn(usize) -> bool) -> Vec<usize> {
    let (min, max) = (a.min(b), a.max(b));
    (0..positions.len())
        .filter(|&i| view.project(positions[i]).is_some_and(|p| p.x >= min.x && p.x <= max.x && p.y >= min.y && p.y <= max.y) && allowed(i))
        .collect()
}

/// Вершина, ближайшая к точке на экране, не дальше `radius`. Из вершин,
/// совпавших на экране, берётся ближайшая к камере.
pub fn nearest(view: &PickView, positions: &[[f32; 3]], point: Vec2, radius: f32, allowed: impl Fn(usize) -> bool) -> Option<usize> {
    let mut best: Option<(usize, f32, f32)> = None;
    for (i, position) in positions.iter().enumerate() {
        let Some(screen) = view.project(*position) else { continue };
        let distance = screen.distance(point);
        if distance > radius || !allowed(i) {
            continue;
        }
        let depth = view.depth(*position);
        // Разница меньше полупикселя на экране не различима: решает глубина.
        let better = best.is_none_or(|(_, d, z)| distance < d - 0.5 || ((distance - d).abs() <= 0.5 && depth < z));
        if better {
            best = Some((i, distance, depth));
        }
    }
    best.map(|(i, _, _)| i)
}

/// Треугольник под точкой экрана: из тех, что пересекает луч от камеры,
/// ближайший к ней. Грань берётся с любой стороны. `triangles` выдаёт номер
/// треугольника и номера трёх его вершин; с несуществующей вершиной пропускается.
pub fn triangle(view: &PickView, positions: &[[f32; 3]], triangles: impl Iterator<Item = (usize, [u32; 3])>, point: Vec2) -> Option<usize> {
    hit(view.ray(point), positions, triangles).map(|(number, _)| number)
}

/// Ближайший треугольник, который пересекает луч (начало и направление), и
/// расстояние до него в длинах направления.
pub fn hit(
    (origin, direction): (Vec3, Vec3),
    positions: &[[f32; 3]],
    triangles: impl Iterator<Item = (usize, [u32; 3])>,
) -> Option<(usize, f32)> {
    let corner = |v: u32| positions.get(v as usize).map(|p| Vec3::from(*p));
    let mut best: Option<(usize, f32)> = None;
    for (number, [a, b, c]) in triangles {
        let (Some(a), Some(b), Some(c)) = (corner(a), corner(b), corner(c)) else { continue };
        // Пересечение луча с треугольником по Мёллеру — Трумбору.
        let (ab, ac) = (b - a, c - a);
        let p = direction.cross(ac);
        let det = ab.dot(p);
        if det.abs() < 1e-12 {
            continue;
        }
        let from_a = origin - a;
        let u = from_a.dot(p) / det;
        let q = from_a.cross(ab);
        let v = direction.dot(q) / det;
        let distance = ac.dot(q) / det;
        let inside = u >= 0.0 && v >= 0.0 && u + v <= 1.0;
        if inside && distance > 0.0 && best.is_none_or(|(_, nearest)| distance < nearest) {
            best = Some((number, distance));
        }
    }
    best
}

/// Все точки не дальше `radius` от места на экране: сначала ближайшие на
/// экране, из совпавших — ближайшие к камере. Нужен там, где объекты часто
/// стоят в одной точке (кости), чтобы повторный щелчок перебирал их.
pub fn near_points(view: &PickView, positions: &[[f32; 3]], point: Vec2, radius: f32) -> Vec<usize> {
    let mut found: Vec<(usize, f32, f32)> = positions
        .iter()
        .enumerate()
        .filter_map(|(i, p)| {
            let distance = view.project(*p)?.distance(point);
            (distance <= radius).then(|| (i, distance, view.depth(*p)))
        })
        .collect();
    // Расстояния на экране округляются до точки: мельчайшая разница не должна решать порядок.
    found.sort_by(|a, b| (a.1.round(), a.2, a.0).partial_cmp(&(b.1.round(), b.2, b.0)).unwrap_or(std::cmp::Ordering::Equal));
    found.into_iter().map(|(i, _, _)| i).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view() -> PickView {
        // Камера спереди, смотрит на точку (0, 5, 0) с расстояния 30.
        PickView::new(&Camera { target: Vec3::new(0.0, 5.0, 0.0), distance: 30.0, ..Camera::default() }, 400.0, 400.0)
    }

    #[test]
    fn points_land_where_the_camera_sees_them() {
        let v = view();
        let centre = v.project([0.0, 5.0, 0.0]).unwrap();
        assert!((centre - Vec2::new(200.0, 200.0)).length() < 1e-3);
        // Вправо по X — вправо на экране, вверх по Y — вверх на экране (меньше y).
        assert!(v.project([1.0, 5.0, 0.0]).unwrap().x > 200.0);
        assert!(v.project([0.0, 6.0, 0.0]).unwrap().y < 200.0);
        // Точка за спиной камеры на экран не попадает.
        assert_eq!(v.project([0.0, 5.0, -100.0]), None);
        // Модель смотрит в сторону −Z, туда же, откуда смотрит камера.
        assert!(v.faces_camera([0.0, 5.0, 0.0], [0.0, 0.0, -1.0]));
        assert!(!v.faces_camera([0.0, 5.0, 0.0], [0.0, 0.0, 1.0]));
    }

    #[test]
    fn a_ray_passes_through_the_point_it_was_cast_at() {
        let v = view();
        for point in [[0.0, 5.0, 0.0], [4.0, 9.0, 3.0], [-6.0, 1.0, -8.0]] {
            let (origin, direction) = v.ray(v.project(point).unwrap());
            let to_point = Vec3::from(point) - origin;
            assert!(to_point.cross(direction).length() < 1e-3, "луч проходит мимо {point:?}");
            assert!(to_point.dot(direction) > 0.0);
        }
        // Точка на расстоянии одной экранной точки от центра стоит в `units_per_pixel` от него.
        let centre = Vec3::new(0.0, 5.0, 0.0);
        let step = v.units_per_pixel(centre);
        let moved = v.project((centre + Vec3::X * step).into()).unwrap();
        assert!((moved.x - 201.0).abs() < 1e-2, "{moved:?}");
    }

    #[test]
    fn a_click_takes_the_front_triangle_under_the_cursor() {
        let v = view();
        // Два треугольника друг за другом вокруг точки (0, 5); второй ближе к камере и обращён от неё.
        let points = [[-2.0, 3.0, 4.0], [0.0, 8.0, 4.0], [2.0, 3.0, 4.0], [-2.0, 3.0, -4.0], [2.0, 3.0, -4.0], [0.0, 8.0, -4.0]];
        let faces = [(0, [0, 1, 2]), (1, [3, 4, 5]), (2, [0, 1, 99])];
        let centre = Vec2::new(200.0, 200.0);
        assert_eq!(triangle(&v, &points, faces.into_iter(), centre), Some(1));
        assert_eq!(triangle(&v, &points, faces.into_iter().filter(|(n, _)| *n != 1), centre), Some(0));
        assert_eq!(triangle(&v, &points, faces.into_iter(), Vec2::new(20.0, 20.0)), None);
    }

    #[test]
    fn points_under_the_cursor_come_nearest_first() {
        let v = view();
        // Точки 0 и 2 стоят в одном месте экрана, 2 ближе к камере; 1 — в стороне.
        let points = [[0.0, 5.0, 2.0], [0.2, 5.0, 0.0], [0.0, 5.0, -2.0], [5.0, 5.0, 0.0]];
        assert_eq!(near_points(&v, &points, Vec2::new(200.0, 200.0), 10.0), vec![2, 0, 1]);
        assert!(near_points(&v, &points, Vec2::new(20.0, 20.0), 10.0).is_empty());
    }

    #[test]
    fn a_rectangle_selects_what_is_inside_it() {
        let v = view();
        let points = [[0.0, 5.0, 0.0], [3.0, 5.0, 0.0], [-3.0, 5.0, 0.0], [0.0, 5.0, -100.0]];
        let inside = |a: (f32, f32), b: (f32, f32)| in_rect(&v, &points, Vec2::from(a), Vec2::from(b), |_| true);
        assert_eq!(inside((190.0, 190.0), (210.0, 210.0)), vec![0]);
        // Углы прямоугольника можно задавать в любом порядке.
        assert_eq!(inside((400.0, 400.0), (195.0, 0.0)), vec![0, 1]);
        assert_eq!(inside((0.0, 0.0), (400.0, 400.0)), vec![0, 1, 2], "точка позади камеры не выбирается");
        assert_eq!(in_rect(&v, &points, Vec2::ZERO, Vec2::splat(400.0), |i| i != 1), vec![0, 2]);
    }

    #[test]
    fn a_click_takes_the_nearest_vertex_and_prefers_the_front_one() {
        let v = view();
        // Вершины 0 и 1 стоят друг за другом, 1 ближе к камере.
        let points = [[0.0, 5.0, 2.0], [0.0, 5.0, -2.0], [1.0, 5.0, 0.0]];
        let centre = Vec2::new(200.0, 200.0);
        assert_eq!(nearest(&v, &points, centre, 8.0, |_| true), Some(1));
        assert_eq!(nearest(&v, &points, centre, 8.0, |i| i != 1), Some(0));
        let third = v.project(points[2]).unwrap();
        assert_eq!(nearest(&v, &points, third + Vec2::new(3.0, 0.0), 8.0, |_| true), Some(2));
        assert_eq!(nearest(&v, &points, Vec2::new(10.0, 10.0), 8.0, |_| true), None, "щелчок мимо ничего не выбирает");
    }
}
