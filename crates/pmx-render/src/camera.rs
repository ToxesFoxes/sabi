use glam::{Mat4, Vec3, Vec4};

/// Камера, вращающаяся вокруг точки. Система координат как в MMD:
/// левая, Y вверх, модель смотрит в сторону −Z.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    pub target: Vec3,
    pub distance: f32,
    /// Поворот вокруг вертикали, радианы. Ноль — вид спереди.
    pub yaw: f32,
    /// Наклон, радианы. Положительный — камера выше цели.
    pub pitch: f32,
    /// Вертикальный угол обзора, радианы.
    pub fov_y: f32,
}

impl Default for Camera {
    fn default() -> Self {
        Self { target: Vec3::new(0.0, 10.0, 0.0), distance: 45.0, yaw: 0.0, pitch: 0.0, fov_y: 30f32.to_radians() }
    }
}

impl Camera {
    const PITCH_LIMIT: f32 = 1.553; // 89°

    /// Направление от цели к камере.
    fn back(&self) -> Vec3 {
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        Vec3::new(sy * cp, sp, -cy * cp)
    }

    pub fn eye(&self) -> Vec3 {
        self.target + self.back() * self.distance
    }

    /// Матрица вида для левой системы координат (как `D3DXMatrixLookAtLH`).
    pub fn view(&self) -> Mat4 {
        let eye = self.eye();
        let forward = (self.target - eye).normalize_or(Vec3::Z);
        let right = Vec3::Y.cross(forward).normalize_or(Vec3::X);
        let up = forward.cross(right);
        Mat4::from_cols(
            Vec4::new(right.x, up.x, forward.x, 0.0),
            Vec4::new(right.y, up.y, forward.y, 0.0),
            Vec4::new(right.z, up.z, forward.z, 0.0),
            Vec4::new(-right.dot(eye), -up.dot(eye), -forward.dot(eye), 1.0),
        )
    }

    /// Перспективная проекция для левой системы, глубина от 0 до 1
    /// (как `D3DXMatrixPerspectiveFovLH`).
    pub fn projection(&self, aspect: f32) -> Mat4 {
        // Почти параллельный вид смотрит издалека: запас глубины нужен только вокруг модели.
        let (near, far) = if self.is_flat() {
            (self.distance * 0.3, self.distance * 2.0)
        } else {
            ((self.distance * 0.02).clamp(0.01, 10.0), self.distance * 20.0 + 2000.0)
        };
        let h = 1.0 / (self.fov_y * 0.5).tan();
        let w = h / aspect.max(1e-3);
        let range = far / (far - near);
        Mat4::from_cols(
            Vec4::new(w, 0.0, 0.0, 0.0),
            Vec4::new(0.0, h, 0.0, 0.0),
            Vec4::new(0.0, 0.0, range, 1.0),
            Vec4::new(0.0, 0.0, -near * range, 0.0),
        )
    }

    /// Угол обзора вида без перспективы. Настоящая параллельная проекция не
    /// нужна: с такого расстояния сходимость линий незаметна, а выбор мышью и
    /// манипулятор работают без особых случаев.
    const FLAT: f32 = 0.0175;

    pub fn is_flat(&self) -> bool {
        self.fov_y <= Self::FLAT * 1.5
    }

    /// Включить или выключить перспективу, сохранив размер модели на экране.
    pub fn set_flat(&mut self, flat: bool) {
        if flat != self.is_flat() {
            let fov = if flat { Self::FLAT } else { Self::default().fov_y };
            self.distance *= (self.fov_y * 0.5).tan() / (fov * 0.5).tan();
            self.fov_y = fov;
        }
    }

    /// Сменить угол обзора, сохранив размер модели на экране.
    pub fn set_fov(&mut self, fov_y: f32) {
        if !self.is_flat() && fov_y > Self::FLAT * 2.0 && fov_y < 3.0 && (fov_y - self.fov_y).abs() > 1e-5 {
            self.distance *= (self.fov_y * 0.5).tan() / (fov_y * 0.5).tan();
            self.fov_y = fov_y;
        }
    }

    /// Повернуть камеру к стороне модели.
    pub fn look_from(&mut self, yaw_degrees: f32, pitch_degrees: f32) {
        self.yaw = yaw_degrees.to_radians();
        self.pitch = pitch_degrees.to_radians().clamp(-Self::PITCH_LIMIT, Self::PITCH_LIMIT);
    }

    /// Вращение мышью: смещение в пикселях.
    pub fn orbit(&mut self, dx: f32, dy: f32) {
        self.yaw -= dx * 0.008;
        self.pitch = (self.pitch + dy * 0.008).clamp(-Self::PITCH_LIMIT, Self::PITCH_LIMIT);
    }

    /// Сдвиг мышью: точка под курсором следует за ним.
    pub fn pan(&mut self, dx: f32, dy: f32, viewport_height: f32) {
        let forward = -self.back();
        let right = Vec3::Y.cross(forward).normalize_or_zero();
        let up = forward.cross(right);
        let per_pixel = 2.0 * self.distance * (self.fov_y * 0.5).tan() / viewport_height.max(1.0);
        self.target += (-right * dx + up * dy) * per_pixel;
    }

    /// Приближение колесом: положительное значение приближает.
    pub fn zoom(&mut self, steps: f32) {
        self.distance = (self.distance * 0.9f32.powf(steps)).clamp(0.05, 100_000.0);
    }

    /// Поставить камеру так, чтобы ограничивающий объём целиком попал в кадр.
    pub fn frame(&mut self, min: Vec3, max: Vec3, aspect: f32) {
        self.target = (min + max) * 0.5;
        let half = ((max - min) * 0.5).max(Vec3::splat(0.25));
        // Объём может быть повёрнут к камере любой стороной, поэтому по
        // горизонтали берётся его наибольший поперечник.
        let half_width = half.x.hypot(half.z);
        let tan_v = (self.fov_y * 0.5).tan();
        let tan_h = tan_v * aspect.max(1e-3);
        self.distance = (half.y / tan_v).max(half_width / tan_h) * 1.08 + half_width;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Куда точка попадает на экране: x вправо и y вверх от −1 до 1, глубина от 0 до 1.
    fn project(camera: &Camera, aspect: f32, point: Vec3) -> Vec3 {
        let clip = camera.projection(aspect) * camera.view() * point.extend(1.0);
        clip.truncate() / clip.w
    }

    #[test]
    fn front_view_keeps_mmd_axes() {
        let camera = Camera::default();
        let centre = project(&camera, 1.0, camera.target);
        assert!(centre.x.abs() < 1e-5 && centre.y.abs() < 1e-5);
        assert!((0.0..1.0).contains(&centre.z));
        // Камера стоит со стороны −Z, поэтому +X модели на экране справа, +Y сверху.
        assert!(camera.eye().z < camera.target.z);
        assert!(project(&camera, 1.0, camera.target + Vec3::X).x > 0.0);
        assert!(project(&camera, 1.0, camera.target + Vec3::Y).y > 0.0);
        // Что дальше от камеры, то глубже.
        assert!(project(&camera, 1.0, camera.target + Vec3::Z).z > centre.z);
    }

    #[test]
    fn framing_fits_the_whole_box_at_any_rotation() {
        let (min, max) = (Vec3::new(-8.0, 0.0, -2.0), Vec3::new(8.0, 21.0, 3.0));
        for aspect in [0.5, 1.0, 2.2] {
            for yaw in [0.0f32, 0.7, 1.57, 3.0] {
                let mut camera = Camera::default();
                camera.frame(min, max, aspect);
                camera.yaw = yaw;
                for corner in 0..8 {
                    let pick = |bit: u32, a: f32, b: f32| if corner >> bit & 1 == 0 { a } else { b };
                    let p = project(&camera, aspect, Vec3::new(pick(0, min.x, max.x), pick(1, min.y, max.y), pick(2, min.z, max.z)));
                    assert!(p.x.abs() <= 1.0 && p.y.abs() <= 1.0, "угол {corner} вне кадра при повороте {yaw} и соотношении {aspect}: {p}");
                }
            }
        }
    }

    #[test]
    fn panning_moves_the_scene_with_the_cursor() {
        let mut camera = Camera::default();
        let anchor = camera.target;
        // Мышь ушла вправо и вниз: точка, бывшая в центре, должна уйти туда же.
        camera.pan(50.0, 30.0, 800.0);
        let moved = project(&camera, 1.0, anchor);
        assert!(moved.x > 0.0 && moved.y < 0.0, "{moved}");
        // 50 пикселей при высоте вида 800 — это 50 / 400 половины экрана.
        assert!((moved.x - 50.0 / 400.0).abs() < 1e-3, "{moved}");
    }
}
