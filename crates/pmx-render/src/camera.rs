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
    /// Наклон кадра вокруг линии взгляда, радианы.
    pub roll: f32,
    /// Вертикальный угол обзора, радианы.
    pub fov_y: f32,
    /// Границы глубины, как их набрали в прежнем виде; `None` — подбираются по расстоянию.
    pub depth: Option<[f32; 2]>,
    /// Угол обзора из настроек прежнего вида, градусы: без перспективы по нему узнаётся показанное расстояние.
    pub shown_fov: f32,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            target: Vec3::new(0.0, 10.0, 0.0),
            distance: 45.0,
            yaw: 0.0,
            pitch: 0.0,
            roll: 0.0,
            fov_y: 30f32.to_radians(),
            depth: None,
            shown_fov: 25.0,
        }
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

    /// Вправо, вверх и вперёд на экране. Работает при любом наклоне, даже вниз головой.
    pub fn axes(&self) -> (Vec3, Vec3, Vec3) {
        let forward = -self.back();
        let flat = Vec3::new(self.yaw.cos(), 0.0, self.yaw.sin());
        let up = forward.cross(flat);
        let (sin, cos) = self.roll.sin_cos();
        (flat * cos + up * sin, up * cos - flat * sin, forward)
    }

    pub fn eye(&self) -> Vec3 {
        self.target + self.back() * self.distance
    }

    /// Матрица вида для левой системы координат (как `D3DXMatrixLookAtLH`).
    pub fn view(&self) -> Mat4 {
        let eye = self.eye();
        let (right, up, forward) = self.axes();
        Mat4::from_cols(
            Vec4::new(right.x, up.x, forward.x, 0.0),
            Vec4::new(right.y, up.y, forward.y, 0.0),
            Vec4::new(right.z, up.z, forward.z, 0.0),
            Vec4::new(-right.dot(eye), -up.dot(eye), -forward.dot(eye), 1.0),
        )
    }

    /// Границы глубины, считая от глаза.
    pub fn reach(&self) -> [f32; 2] {
        match (self.depth, self.is_flat()) {
            // PMX Editor без перспективы отодвигал модель ещё на 30 единиц, а глаз здесь стоит дальше показанного.
            (Some([near, far]), true) => {
                let shift = self.distance - self.distance / Self::flat_scale(self.shown_fov) - 30.0;
                let near = (near + shift).max(self.distance * 0.01);
                [near, (far + shift).max(near * 1.01)]
            }
            (Some([near, far]), false) => {
                let near = near.max(1e-3);
                [near, far.max(near * 1.01)]
            }
            // Почти параллельный вид смотрит издалека: запас глубины нужен только вокруг модели.
            (None, true) => [self.distance * 0.3, self.distance * 2.0],
            (None, false) => [(self.distance * 0.02).clamp(0.01, 10.0), self.distance * 20.0 + 2000.0],
        }
    }

    /// Перспективная проекция для левой системы, глубина от 0 до 1
    /// (как `D3DXMatrixPerspectiveFovLH`).
    pub fn projection(&self, aspect: f32) -> Mat4 {
        let [near, far] = self.reach();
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

    /// Угол в один градус, набранный в прежнем виде, — ещё не вид без перспективы.
    pub fn is_flat(&self) -> bool {
        self.fov_y == Self::FLAT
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
        self.roll = 0.0;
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
        let (right, up, _) = self.axes();
        let per_pixel = 2.0 * self.distance * (self.fov_y * 0.5).tan() / viewport_height.max(1.0);
        self.target += (-right * dx + up * dy) * per_pixel;
    }

    /// Исходный вид 3D-окна PMX Editor: глаз в точке (0, 18, −52), цель — (0, 10, 0).
    pub fn classic() -> Self {
        let mut camera = Self { fov_y: 25f32.to_radians(), ..Self::default() };
        camera.place(Vec3::new(0.0, 18.0, -52.0), Vec3::new(0.0, 10.0, 0.0), Vec3::Y);
        camera
    }

    /// Поставить камеру в `eye` лицом к `target`; `up` — где у кадра верх.
    pub fn place(&mut self, eye: Vec3, target: Vec3, up: Vec3) {
        let away = eye - target;
        self.target = target;
        self.distance = away.length().max(1e-4);
        self.aim(-away / self.distance, up);
    }

    /// Направить взгляд, сохранив цель.
    fn aim(&mut self, forward: Vec3, up: Vec3) {
        self.pitch = (-forward.y).clamp(-1.0, 1.0).asin();
        // При взгляде строго вниз или вверх поворот вокруг вертикали задаёт верх кадра.
        let level = if forward.x.hypot(forward.z) > 1e-4 { forward } else { up * -forward.y.signum() };
        self.yaw = (-level.x).atan2(level.z);
        self.roll = 0.0;
        let (right, own, _) = self.axes();
        self.roll = (-up.dot(right)).atan2(up.dot(own));
    }

    /// Поворот вокруг точки: сначала вокруг вертикали мира, затем вокруг горизонтали экрана. Углы в радианах.
    pub fn turn_about(&mut self, centre: Vec3, around: f32, over: f32) {
        use glam::Quat;
        let (right, up, forward) = self.axes();
        let turn = Quat::from_rotation_y(-around);
        let turn = Quat::from_axis_angle(turn * right, over) * turn;
        self.target = centre + turn * (self.target - centre);
        if self.roll == 0.0 {
            // Без наклона кадра углы складываются точно, и вид можно перевернуть через верх.
            (self.yaw, self.pitch) = (self.yaw + around, self.pitch + over);
        } else {
            self.aim(turn * forward, turn * up);
        }
    }

    /// Наклон кадра вокруг точки: камера описывает дугу вокруг неё, а смотрит туда же. Угол в радианах.
    pub fn roll_about(&mut self, centre: Vec3, angle: f32) {
        let turn = glam::Quat::from_axis_angle(self.axes().2, angle);
        self.target = centre + turn * (self.target - centre);
        self.roll += angle;
    }

    /// Сдвиг в плоскости экрана в единицах модели: на столько уедет изображение.
    pub fn slide(&mut self, dx: f32, dy: f32) {
        let (right, up, _) = self.axes();
        self.target += up * dy - right * dx;
    }

    /// Приблизить глаз на столько единиц. Дойдя до цели, вид с перспективой едет дальше вместе с ней.
    /// `flat_scale` — во сколько раз расстояние вида без перспективы больше показанного.
    pub fn step(&mut self, units: f32, flat_scale: f32) {
        if self.is_flat() {
            let next = self.distance - units * flat_scale;
            if next > flat_scale * 1e-3 {
                self.distance = next;
            }
        } else if self.distance - units > 1e-3 {
            self.distance -= units;
        } else {
            self.target += self.axes().2 * units;
        }
    }

    /// Во сколько раз расстояние без перспективы больше того, что показывал PMX Editor:
    /// он рисовал единицу модели размером 56·высота/(расстояние·угол) точек.
    pub fn flat_scale(fov_degrees: f32) -> f32 {
        fov_degrees / (56.0 * 2.0 * (Self::FLAT * 0.5).tan())
    }

    /// Включить или выключить перспективу по правилам PMX Editor: расстояние остаётся прежним числом.
    pub fn set_flat_classic(&mut self, flat: bool, fov_degrees: f32) {
        if flat != self.is_flat() {
            let scale = Self::flat_scale(fov_degrees);
            self.distance *= if flat { scale } else { 1.0 / scale };
            self.fov_y = if flat { Self::FLAT } else { fov_degrees.to_radians() };
        }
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
    fn classic_camera_turns_over_the_top_about_its_centre() {
        let mut camera = Camera::classic();
        assert!(camera.eye().distance(Vec3::new(0.0, 18.0, -52.0)) < 1e-3);
        let centre = Vec3::new(1.0, 2.0, 3.0);
        let (from_eye, from_target) = (camera.eye().distance(centre), camera.target.distance(centre));
        for _ in 0..50 {
            camera.turn_about(centre, 0.3, 0.2);
        }
        assert!((camera.eye().distance(centre) - from_eye).abs() < 1e-2 && (camera.target.distance(centre) - from_target).abs() < 1e-2);
        // С наклоном кадра поворот вокруг горизонтали экрана не меняет эту горизонталь.
        let mut camera = Camera { roll: 0.5, yaw: 0.3, pitch: 0.4, ..Camera::default() };
        let (right, up, _) = camera.axes();
        camera.turn_about(Vec3::ZERO, 0.0, 0.7);
        let (after, tipped, _) = camera.axes();
        assert!(right.distance(after) < 1e-4, "{right} {after}");
        assert!((up.dot(tipped) - 0.7f32.cos()).abs() < 1e-4);
        // Взгляд сверху: верх кадра — куда попросили.
        camera.place(Vec3::Y * 62.0, Vec3::Y * 10.0, Vec3::Z);
        assert!(camera.axes().1.distance(Vec3::Z) < 1e-4 && camera.axes().0.distance(Vec3::X) < 1e-4);
        camera.place(Vec3::Y * -42.0, Vec3::Y * 10.0, Vec3::NEG_Z);
        assert!(camera.axes().1.distance(Vec3::NEG_Z) < 1e-4, "{:?}", camera.axes());
    }

    #[test]
    fn rolling_about_a_point_keeps_it_in_its_place() {
        let mut camera = Camera { yaw: 0.3, pitch: 0.4, ..Camera::default() };
        let (centre, ahead) = (Vec3::new(1.0, 2.0, 3.0), camera.axes().2);
        let (before, target) = (project(&camera, 1.5, centre), camera.target);
        camera.roll_about(centre, 0.8);
        assert!(project(&camera, 1.5, centre).distance(before) < 1e-4);
        assert!(camera.target.distance(target) > 1.0 && camera.axes().2.distance(ahead) < 1e-6);
    }

    #[test]
    fn classic_flat_view_has_the_old_scale() {
        let mut camera = Camera::classic();
        camera.place(Vec3::new(0.0, 10.0, -52.0), Vec3::new(0.0, 10.0, 0.0), Vec3::Y);
        camera.set_flat_classic(true, 25.0);
        // 56 · высота / (52 · 25) точек на единицу; половина высоты — единица на экране.
        let shown = project(&camera, 1.0, Vec3::new(1.0, 10.0, 0.0)).x;
        assert!((shown - 2.0 * 56.0 / (52.0 * 25.0)).abs() < 1e-3, "{shown}");
        camera.step(2.0, Camera::flat_scale(25.0));
        camera.set_flat_classic(false, 25.0);
        assert!((camera.distance - 50.0).abs() < 1e-3);
        camera.step(60.0, 1.0);
        assert!(camera.target.z > 59.0, "дальше цели едут оба: {camera:?}");
    }

    #[test]
    fn typed_depth_cuts_the_flat_view_where_the_old_editor_did() {
        let mut camera = Camera::classic();
        camera.place(Vec3::new(0.0, 10.0, -52.0), Vec3::new(0.0, 10.0, 0.0), Vec3::Y);
        camera.set_flat_classic(true, 25.0);
        camera.depth = Some([1.0, 100.0]);
        // Показанное расстояние — 52, и ещё 30 прибавлял сам редактор: видно от −81 до 18 за целью.
        let deep = |z: f32| project(&camera, 1.0, Vec3::new(0.0, 10.0, z)).z;
        assert!(deep(-80.0) > 0.0 && deep(-82.0) < 0.0, "{} {}", deep(-80.0), deep(-82.0));
        assert!(deep(17.0) < 1.0 && deep(19.0) > 1.0, "{} {}", deep(17.0), deep(19.0));
        // Негодные границы картинку не ломают.
        for flat in [true, false] {
            camera.set_flat_classic(flat, 25.0);
            camera.depth = Some([-5.0, -7.0]);
            assert!(camera.projection(1.0).is_finite() && camera.reach()[0] > 0.0 && camera.reach()[1] > camera.reach()[0]);
        }
    }

    #[test]
    fn one_degree_is_still_a_perspective() {
        let mut camera = Camera { fov_y: 1f32.to_radians(), ..Camera::default() };
        assert!(!camera.is_flat());
        camera.set_flat_classic(true, 1.0);
        assert!(camera.is_flat());
        camera.set_flat_classic(false, 1.0);
        assert!(!camera.is_flat());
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
