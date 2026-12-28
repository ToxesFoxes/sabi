//! Манипулятор: стрелки, кольца и метки поверх 3D-вида, за которые объект
//! двигают, вращают и растягивают мышью. Здесь только расчёт — где рукоятки
//! на экране, в какую попала мышь и что означает её перетаскивание.

use glam::{Mat3, Vec2, Vec3};

use crate::pick::PickView;

/// Что делает манипулятор.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Move,
    Rotate,
    Scale,
}

/// Рукоятка манипулятора.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handle {
    /// Стрелка или кольцо оси с этим номером.
    Axis(usize),
    /// Метка в середине: движение в плоскости экрана или равномерный масштаб.
    Centre,
}

/// Результат перетаскивания рукоятки с начала движения мыши.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Drag {
    /// Сдвиг в координатах модели.
    Move(Vec3),
    /// Поворот вокруг оси (единичный вектор) на угол в радианах.
    Rotate { axis: Vec3, angle: f32 },
    /// Во сколько раз растянуть вдоль каждой из осей манипулятора.
    Scale(Vec3),
}

/// Манипулятор, поставленный в точку модели и видимый через `PickView`.
#[derive(Clone, Copy, Debug)]
pub struct Gizmo {
    pub origin: Vec3,
    /// Оси манипулятора — столбцы матрицы.
    pub basis: Mat3,
    pub mode: Mode,
    /// Длина стрелки в единицах модели.
    size: f32,
    centre: Vec2,
    view: PickView,
}

impl Gizmo {
    /// Длина стрелок и радиус колец на экране.
    pub const LENGTH: f32 = 80.0;
    /// На каком расстоянии от рукоятки мышь её ещё берёт.
    const GRAB: f32 = 7.0;
    const CENTRE_GRAB: f32 = 9.0;
    const RING_SEGMENTS: usize = 64;
    /// Какая доля стрелки у середины пуста, чтобы не мешать средней метке.
    const GAP: f32 = 0.2;

    /// `None`, если точка позади камеры: манипулятор показать негде.
    pub fn new(view: &PickView, origin: Vec3, basis: Mat3, mode: Mode) -> Option<Self> {
        let centre = view.project(origin.into())?;
        let size = view.units_per_pixel(origin) * Self::LENGTH;
        (size.is_finite() && size > 0.0).then_some(Self { origin, basis, mode, size, centre, view: *view })
    }

    /// Тот же манипулятор, но в `scale` раз крупнее на экране.
    pub fn scaled(self, scale: f32) -> Self {
        Self { size: self.size * scale, ..self }
    }

    /// Единичный вектор оси.
    pub fn axis(&self, index: usize) -> Vec3 {
        self.basis.col(index % 3).normalize_or(Vec3::AXES[index % 3])
    }

    /// Середина манипулятора на экране.
    pub fn centre(&self) -> Vec2 {
        self.centre
    }

    /// Есть ли у манипулятора средняя метка: у вращения её нет.
    pub fn has_centre(&self) -> bool {
        self.mode != Mode::Rotate
    }

    /// Ломаная, которой рукоятка оси рисуется на экране: отрезок стрелки или кольцо.
    pub fn outline(&self, index: usize) -> Vec<Vec2> {
        let axis = self.axis(index);
        match self.mode {
            Mode::Rotate => {
                let (u, v) = (self.axis(index + 1), self.axis(index + 2));
                (0..=Self::RING_SEGMENTS)
                    .filter_map(|i| {
                        let angle = std::f32::consts::TAU * i as f32 / Self::RING_SEGMENTS as f32;
                        self.view.project((self.origin + (u * angle.cos() + v * angle.sin()) * self.size).into())
                    })
                    .collect()
            }
            Mode::Move | Mode::Scale => {
                [Self::GAP, 1.0].into_iter().filter_map(|k| self.view.project((self.origin + axis * self.size * k).into())).collect()
            }
        }
    }

    /// Рукоятка под точкой экрана.
    pub fn hit(&self, point: Vec2) -> Option<Handle> {
        if self.has_centre() && point.distance(self.centre) <= Self::CENTRE_GRAB {
            return Some(Handle::Centre);
        }
        let mut best: Option<(usize, f32)> = None;
        for index in 0..3 {
            let outline = self.outline(index);
            let distance = outline.windows(2).map(|pair| distance_to_segment(point, pair[0], pair[1])).fold(f32::INFINITY, f32::min);
            if distance <= Self::GRAB && best.is_none_or(|(_, d)| distance < d) {
                best = Some((index, distance));
            }
        }
        best.map(|(index, _)| Handle::Axis(index))
    }

    /// Что означает перетаскивание рукоятки из точки `from` в точку `to`.
    /// `None` — движение мыши в этом ракурсе ничего определённого не задаёт.
    pub fn drag(&self, handle: Handle, from: Vec2, to: Vec2) -> Option<Drag> {
        let drag = match (self.mode, handle) {
            (Mode::Move, Handle::Axis(index)) => {
                let axis = self.axis(index);
                Drag::Move(axis * (self.along(axis, to)? - self.along(axis, from)?))
            }
            (Mode::Move, Handle::Centre) => {
                // Плоскость экрана, а не плоскость, обращённая к камере: при виде спереди
                // объект в стороне от середины вида не должен уезжать в глубину.
                let facing = self.view.forward();
                Drag::Move(self.on_plane(facing, to, 0.0)? - self.on_plane(facing, from, 0.0)?)
            }
            (Mode::Rotate, Handle::Axis(index)) => {
                let axis = self.axis(index);
                // Кольцо, на которое смотрят под заметным углом, поворачивается точно за мышью.
                let angle = match (self.on_plane(axis, from, 0.25), self.on_plane(axis, to, 0.25)) {
                    (Some(u), Some(v)) => axis.dot(u.cross(v)).atan2(u.dot(v)),
                    // Кольцо видно с ребра: мышь ведут вдоль него, радиус кольца — один радиан.
                    _ => {
                        let front = (self.view.eye() - self.origin).normalize_or(Vec3::Z);
                        let tangent = self.view.project((self.origin + axis.cross(front) * self.size).into())? - self.centre;
                        (to - from).dot(tangent.normalize_or_zero()) / Self::LENGTH
                    }
                };
                Drag::Rotate { axis, angle }
            }
            (Mode::Rotate, Handle::Centre) => return None,
            (Mode::Scale, Handle::Axis(index)) => {
                let axis = self.axis(index);
                let factor = 1.0 + (self.along(axis, to)? - self.along(axis, from)?) / self.size;
                let mut factors = Vec3::ONE;
                factors[index % 3] = factor.max(0.01);
                Drag::Scale(factors)
            }
            // Вправо и вверх — больше, влево и вниз — меньше.
            (Mode::Scale, Handle::Centre) => Drag::Scale(Vec3::splat((((to.x - from.x) - (to.y - from.y)) / 150.0).exp())),
        };
        let finite = match drag {
            Drag::Move(v) | Drag::Scale(v) => v.is_finite(),
            Drag::Rotate { angle, .. } => angle.is_finite(),
        };
        finite.then_some(drag)
    }

    /// Положение вдоль оси манипулятора, ближайшее к лучу из точки экрана.
    fn along(&self, axis: Vec3, point: Vec2) -> Option<f32> {
        let (eye, direction) = self.view.ray(point);
        let lean = axis.dot(direction);
        // Ось смотрит почти в камеру: по движению мыши её не измерить.
        let spread = 1.0 - lean * lean;
        if spread < 0.03 {
            return None;
        }
        let offset = self.origin - eye;
        Some((lean * direction.dot(offset) - axis.dot(offset)) / spread)
    }

    /// Точка плоскости, проходящей через середину манипулятора, под точкой
    /// экрана — относительно середины. `min_slope` — насколько круто луч должен
    /// входить в плоскость, чтобы точке можно было верить.
    fn on_plane(&self, normal: Vec3, point: Vec2, min_slope: f32) -> Option<Vec3> {
        let (eye, direction) = self.view.ray(point);
        let slope = direction.dot(normal);
        if slope.abs() <= min_slope.max(1e-6) {
            return None;
        }
        let distance = (self.origin - eye).dot(normal) / slope;
        (distance > 0.0).then(|| eye + direction * distance - self.origin)
    }
}

fn distance_to_segment(point: Vec2, a: Vec2, b: Vec2) -> f32 {
    let along = b - a;
    let t = if along.length_squared() > 1e-12 { ((point - a).dot(along) / along.length_squared()).clamp(0.0, 1.0) } else { 0.0 };
    point.distance(a + along * t)
}

#[cfg(test)]
mod tests {
    use glam::Quat;

    use super::*;
    use crate::camera::Camera;

    const CENTRE: Vec2 = Vec2::new(200.0, 200.0);

    /// Манипулятор в точке (0, 5, 0); камера спереди, на расстоянии 30.
    fn gizmo(mode: Mode) -> Gizmo {
        let origin = Vec3::new(0.0, 5.0, 0.0);
        let view = PickView::new(&Camera { target: origin, distance: 30.0, ..Camera::default() }, 400.0, 400.0);
        Gizmo::new(&view, origin, Mat3::IDENTITY, mode).unwrap()
    }

    fn close(a: Vec3, b: Vec3) -> bool {
        (a - b).length() < 1e-2
    }

    #[test]
    fn handles_have_the_same_size_on_screen_and_are_found_under_the_cursor() {
        let g = gizmo(Mode::Move);
        let x = g.outline(0);
        assert!((x[1] - (CENTRE + Vec2::new(Gizmo::LENGTH, 0.0))).length() < 0.5, "стрелка X идёт вправо: {x:?}");
        assert!((g.outline(1)[1] - (CENTRE - Vec2::new(0.0, Gizmo::LENGTH))).length() < 0.5, "стрелка Y идёт вверх");
        assert_eq!(g.hit(CENTRE + Vec2::new(50.0, 3.0)), Some(Handle::Axis(0)));
        assert_eq!(g.hit(CENTRE + Vec2::new(-2.0, -60.0)), Some(Handle::Axis(1)));
        assert_eq!(g.hit(CENTRE + Vec2::new(3.0, 3.0)), Some(Handle::Centre));
        assert_eq!(g.hit(CENTRE + Vec2::new(50.0, 50.0)), None);
        // Издалека манипулятор на экране такой же.
        let view = PickView::new(&Camera { target: g.origin, distance: 200.0, ..Camera::default() }, 400.0, 400.0);
        let far = Gizmo::new(&view, g.origin, Mat3::IDENTITY, Mode::Move).unwrap();
        assert!((far.outline(0)[1].x - (CENTRE.x + Gizmo::LENGTH)).abs() < 0.5);

        // Кольцо вокруг оси Z обращено к камере и видно окружностью.
        let ring = gizmo(Mode::Rotate);
        assert_eq!(ring.hit(CENTRE + Vec2::splat(Gizmo::LENGTH * std::f32::consts::FRAC_1_SQRT_2)), Some(Handle::Axis(2)));
        // Средней метки у вращения нет: в середине лежат только кольца, видимые с ребра.
        assert_ne!(ring.hit(CENTRE), Some(Handle::Centre));
    }

    #[test]
    fn moving_follows_the_mouse_along_the_axis() {
        let g = gizmo(Mode::Move);
        let step = g.size / Gizmo::LENGTH;
        let Some(Drag::Move(right)) = g.drag(Handle::Axis(0), CENTRE + Vec2::new(40.0, 0.0), CENTRE + Vec2::new(80.0, 25.0)) else {
            panic!()
        };
        assert!(close(right, Vec3::X * 40.0 * step), "движение поперёк оси не учитывается: {right:?}");
        let Some(Drag::Move(up)) = g.drag(Handle::Axis(1), CENTRE, CENTRE + Vec2::new(0.0, -30.0)) else { panic!() };
        assert!(close(up, Vec3::Y * 30.0 * step), "вверх по экрану — вверх по Y: {up:?}");
        // Средняя метка двигает в плоскости экрана.
        let Some(Drag::Move(free)) = g.drag(Handle::Centre, CENTRE, CENTRE + Vec2::new(20.0, -10.0)) else { panic!() };
        assert!(close(free, Vec3::new(20.0, 10.0, 0.0) * step), "{free:?}");
        // Ось Z смотрит прямо от камеры: по движению мыши её не измерить.
        assert_eq!(g.drag(Handle::Axis(2), CENTRE, CENTRE + Vec2::new(5.0, 5.0)), None);
    }

    #[test]
    fn rotating_follows_the_mouse_around_the_ring() {
        let g = gizmo(Mode::Rotate);
        // Четверть оборота по кольцу Z: от правой точки к верхней.
        let (right, top) = (CENTRE + Vec2::new(Gizmo::LENGTH, 0.0), CENTRE - Vec2::new(0.0, Gizmo::LENGTH));
        let Some(Drag::Rotate { axis, angle }) = g.drag(Handle::Axis(2), right, top) else { panic!() };
        assert!(close(axis, Vec3::Z));
        // Поворот переводит то, что было справа (+X), наверх (+Y) — вслед за мышью.
        assert!(close(Quat::from_axis_angle(axis, angle) * Vec3::X, Vec3::Y), "угол {angle}");

        // Кольцо X видно с ребра: мышь ведут вдоль него, длина радиуса — один радиан.
        let Some(Drag::Rotate { axis, angle }) = g.drag(Handle::Axis(0), CENTRE, CENTRE - Vec2::new(0.0, Gizmo::LENGTH)) else { panic!() };
        assert!((angle.abs() - 1.0).abs() < 1e-3, "угол {angle}");
        // Ближняя к камере точка кольца уходит туда же, куда мышь: вверх.
        let front = Vec3::new(0.0, 0.0, -1.0);
        assert!((Quat::from_axis_angle(axis, angle) * front).y > 0.5);
    }

    #[test]
    fn scaling_stretches_along_one_axis_or_all_at_once() {
        let g = gizmo(Mode::Scale);
        let tip = CENTRE + Vec2::new(Gizmo::LENGTH, 0.0);
        let Some(Drag::Scale(wide)) = g.drag(Handle::Axis(0), tip, tip + Vec2::new(Gizmo::LENGTH, 0.0)) else { panic!() };
        assert!(close(wide, Vec3::new(2.0, 1.0, 1.0)), "{wide:?}");
        // Как далеко ни уводи мышь назад, объект не выворачивается наизнанку.
        let Some(Drag::Scale(flat)) = g.drag(Handle::Axis(0), tip, tip - Vec2::new(300.0, 0.0)) else { panic!() };
        assert!(flat.x > 0.0 && flat.x < 0.05);
        let Some(Drag::Scale(all)) = g.drag(Handle::Centre, CENTRE, CENTRE + Vec2::new(150.0, 0.0)) else { panic!() };
        assert!(close(all, Vec3::splat(std::f32::consts::E)));
    }
}
