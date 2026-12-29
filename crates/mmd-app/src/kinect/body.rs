//! Поза по суставам: так же, как её считает MMD, со всеми его допущениями.

use pmx_render::glam::{Mat3, Quat, Vec3, vec3};

/// Сустав, которого датчик не видит, лежит на этой высоте.
const LOST: f32 = -999.0;

const CENTER: usize = 0;
const WAIST: usize = 1;
const NECK: usize = 2;
const HEAD: usize = 3;
const FACE: usize = 22;

/// Суставы одной стороны тела. Человек стоит к датчику лицом, поэтому его левая сторона — правая у модели.
struct Side {
    shoulder: usize,
    elbow: usize,
    hand: usize,
    tip: usize,
    collar: usize,
    hip: usize,
    knee: usize,
    ankle: usize,
    toe: usize,
}

const FIRST: Side = Side { shoulder: 4, elbow: 5, hand: 6, tip: 7, collar: 20, hip: 12, knee: 13, ankle: 14, toe: 15 };
const SECOND: Side = Side { shoulder: 8, elbow: 9, hand: 10, tip: 11, collar: 21, hip: 16, knee: 17, ankle: 18, toe: 19 };

/// Номера суставов в библиотеке и их места здесь.
const JOINTS: [(i32, usize); 23] = [
    (0, 0),
    (1, 2),
    (2, 3),
    (3, 4),
    (4, 5),
    (5, 6),
    (6, 8),
    (7, 9),
    (8, 10),
    (9, 12),
    (10, 13),
    (11, 14),
    (12, 16),
    (13, 17),
    (14, 18),
    (15, 1),
    (16, 7),
    (17, 11),
    (18, 15),
    (19, 19),
    (20, 20),
    (21, 21),
    (22, 22),
];

/// Какие суставы знает библиотека этой версии.
pub fn joints(version: u8) -> impl Iterator<Item = (i32, usize)> {
    JOINTS.into_iter().take(if version >= 15 {
        23
    } else if version == 14 {
        20
    } else {
        18
    })
}

/// Что записывается ключом кости.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Turn,
    Move,
    Both,
}

/// Кости, которые ведёт датчик: имя, с какой версии библиотеки кость пишется и что в неё пишут.
pub const BONES: [(&str, u8, Kind); 18] = [
    ("センター", 13, Kind::Move),
    ("上半身", 13, Kind::Turn),
    ("首", 14, Kind::Turn),
    ("下半身", 13, Kind::Turn),
    ("左腕", 13, Kind::Turn),
    ("右腕", 13, Kind::Turn),
    ("左ひじ", 13, Kind::Turn),
    ("右ひじ", 13, Kind::Turn),
    ("左手首", 14, Kind::Turn),
    ("右手首", 14, Kind::Turn),
    ("左肩", 15, Kind::Turn),
    ("右肩", 15, Kind::Turn),
    ("左足", 13, Kind::Turn),
    ("右足", 13, Kind::Turn),
    ("左ひざ", 13, Kind::Turn),
    ("右ひざ", 13, Kind::Turn),
    ("左足ＩＫ", 13, Kind::Both),
    ("右足ＩＫ", 13, Kind::Both),
];

/// Повороты половины тела.
#[derive(Clone, Copy, Default)]
struct Limbs {
    collar: Quat,
    arm: Quat,
    elbow: Quat,
    wrist: Quat,
    leg: Quat,
    knee: Quat,
    foot: Quat,
}

pub struct Body {
    joints: [Vec3; 23],
    past: [Vec<Vec3>; 23],
    chest: Quat,
    neck: Quat,
    hips: Quat,
    /// Правая сторона модели и левая.
    limbs: [Limbs; 2],
    /// Длина ноги человека и сколько его миллиметров в единице модели.
    leg: Option<f32>,
    scale: f32,
    /// Поправки ступней: вверх и в стороны.
    lift: f32,
    spread: f32,
}

impl Default for Body {
    fn default() -> Self {
        Self {
            joints: [vec3(0.0, LOST, 0.0); 23],
            past: Default::default(),
            chest: Quat::IDENTITY,
            neck: Quat::IDENTITY,
            hips: Quat::IDENTITY,
            limbs: [Limbs::default(); 2],
            leg: None,
            scale: 90.0,
            lift: 10.0,
            spread: 1.0,
        }
    }
}

/// Чего ждёт модель.
pub struct Wish {
    pub mirror: bool,
    /// Сбрасывать кости, чьи суставы потеряны.
    pub lost: bool,
    /// Включён ли IK левой и правой ноги.
    pub feet: [bool; 2],
    /// Высота костей «左足» и «左足首».
    pub leg: Option<f32>,
    pub ankle: Option<f32>,
}

/// Как понимать направление от сустава к суставу.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Aim {
    /// Рука: лежит вдоль X.
    Along,
    /// Вниз, поворот вокруг себя гасится целиком.
    Down,
    /// Вниз, поворот гасится настолько, насколько нога отведена.
    Leg,
    /// Только поворот вокруг вертикали.
    Around,
    /// То же по направлению взгляда.
    Face,
}

/// Сперва `a`, потом `b`.
fn then(a: Quat, b: Quat) -> Quat {
    b * a
}

fn unit(v: Vec3) -> Vec3 {
    v.normalize_or_zero()
}

fn turn_z(angle: f32) -> Quat {
    Quat::from_rotation_z(angle)
}

/// Кратчайший поворот от одного направления к другому.
fn between(from: Vec3, to: Vec3) -> Quat {
    let axis = from.cross(to).normalize_or_zero();
    if axis == Vec3::ZERO { Quat::IDENTITY } else { Quat::from_axis_angle(axis, from.dot(to).clamp(-1.0, 1.0).acos()) }
}

/// Поворот кости, которая смотрит из `from` в `to`, когда её родитель повёрнут на `parent`.
fn aim(parent: Quat, from: Vec3, to: Vec3, kind: Aim) -> Quat {
    let d = then(parent.inverse(), Quat::from_rotation_y(std::f32::consts::PI)) * (to - from);
    let d = unit(if kind == Aim::Face { d.with_y(0.0) } else { d });
    let flat = d.x.hypot(d.z);
    // Прямо вверх или вниз: стороны света нет, и MMD здесь делит ноль на ноль.
    let (c, s) = match kind {
        _ if flat < 1e-6 => (1.0, 0.0),
        Aim::Face => (-d.z / flat, d.x / flat),
        _ => (d.x / flat, d.z / flat),
    };
    let yaw = Mat3::from_cols(vec3(c, 0.0, -s), Vec3::Y, vec3(s, 0.0, c));
    let sharp = |v: f32| v.clamp(-1.0, 1.0).acos();
    let back = match kind {
        Aim::Down => sharp(c).copysign(s),
        Aim::Leg => {
            let rest = sharp(s.abs()) * flat * if c < 0.0 { 1.0 } else { -1.0 };
            sharp(c).copysign(s) - rest
        }
        _ => 0.0,
    };
    let whole = match kind {
        Aim::Along => Mat3::from_cols(vec3(flat, -d.y, 0.0), vec3(d.y, flat, 0.0), Vec3::Z) * yaw,
        Aim::Down | Aim::Leg => {
            Mat3::from_rotation_y(-back) * Mat3::from_cols(vec3(-d.y, -flat, 0.0), vec3(flat, -d.y, 0.0), Vec3::Z) * yaw
        }
        Aim::Around | Aim::Face => yaw,
    };
    let q = Quat::from_mat3(&whole);
    Quat::from_xyzw(q.x, -q.y, q.z, q.w)
}

impl Body {
    /// Запомнить суставы и сгладить их по последним `count` кадрам.
    pub fn take(&mut self, joints: impl Iterator<Item = (usize, Vec3)>, count: usize) {
        for (slot, at) in joints {
            self.joints[slot] = at;
        }
        let count = count.clamp(1, 30);
        for (at, past) in self.joints.iter_mut().zip(&mut self.past) {
            past.push(*at);
            past.drain(..past.len().saturating_sub(count));
            let seen: Vec<Vec3> = past.iter().copied().filter(|p| p.y != LOST).collect();
            if !seen.is_empty() {
                *at = seen.iter().sum::<Vec3>() / seen.len() as f32;
            }
        }
    }

    fn has(&self, slots: &[usize]) -> bool {
        slots.iter().all(|s| self.joints[*s].y != LOST)
    }

    /// Повернуть кости по суставам. Потерянная кость остаётся как была или, если так просили, выпрямляется.
    fn measure(&mut self, lost: bool) {
        let p = self.joints;
        if self.leg.is_none() {
            let side = [&FIRST, &SECOND].into_iter().find(|s| self.has(&[s.hip, s.knee, s.ankle]));
            self.leg = side.map(|s| p[s.knee].distance(p[s.hip]) + p[s.ankle].distance(p[s.knee]));
        }
        let shoulders = (p[FIRST.shoulder] + p[SECOND.shoulder]) * 0.5;
        if self.has(&[NECK, WAIST, FIRST.shoulder, SECOND.shoulder]) {
            let lean = between(Vec3::Y, unit(p[NECK] - p[WAIST]));
            self.chest = then(aim(lean, p[SECOND.shoulder], p[FIRST.shoulder], Aim::Around), lean);
        } else if lost {
            self.chest = Quat::IDENTITY;
        }
        self.neck = Quat::IDENTITY;
        if self.has(&[NECK, CENTER, HEAD]) {
            self.neck = aim(self.chest, p[HEAD], p[NECK], Aim::Down);
            if self.has(&[FACE]) {
                self.neck = then(aim(then(self.neck, self.chest), p[FACE], p[HEAD], Aim::Face), self.neck);
            }
        }
        let hips = (p[FIRST.hip] + p[SECOND.hip]) * 0.5;
        if self.has(&[WAIST, FIRST.hip, SECOND.hip]) {
            let lean = between(Vec3::Y, unit(p[WAIST] - hips));
            self.hips = then(aim(lean, p[SECOND.hip], p[FIRST.hip], Aim::Around), lean);
        } else if lost {
            self.hips = Quat::IDENTITY;
        }
        for (i, side) in [&FIRST, &SECOND].into_iter().enumerate() {
            let mut limbs = self.limbs[i];
            self.arm(&mut limbs, side, shoulders, lost);
            self.leg(&mut limbs, side, lost);
            self.limbs[i] = limbs;
        }
    }

    fn arm(&self, limbs: &mut Limbs, side: &Side, middle: Vec3, lost: bool) {
        let p = &self.joints;
        // Вторая сторона — зеркальная: направления берутся задом наперёд, наклоны — с другим знаком.
        let (sign, second) = if side.shoulder == FIRST.shoulder { (1.0, false) } else { (-1.0, true) };
        let along =
            |parent, from: Vec3, to: Vec3| if second { aim(parent, to, from, Aim::Along) } else { aim(parent, from, to, Aim::Along) };
        // В покое рука модели опущена: плечо на 35°, предплечье на 30°.
        let (drop, bend) = (turn_z(-0.610_865_1 * sign), turn_z(-std::f32::consts::FRAC_PI_6 * sign));
        limbs.collar = Quat::IDENTITY;
        if self.has(&[FIRST.shoulder, SECOND.shoulder, side.collar]) {
            limbs.collar = between(unit(p[side.shoulder] - middle), unit(p[side.collar] - middle));
        }
        let base = then(limbs.collar, self.chest);
        let (mut upper, mut lower) = (Quat::IDENTITY, Quat::IDENTITY);
        if self.has(&[NECK, side.shoulder, side.elbow]) {
            upper = if self.has(&[side.collar]) {
                along(base, p[side.collar], p[side.elbow])
            } else {
                along(self.chest, p[side.shoulder], p[side.elbow])
            };
            limbs.arm = then(drop, upper);
        } else if lost {
            limbs.arm = drop.inverse();
        }
        let bent = |q: Quat| then(then(bend, q), bend.inverse());
        if self.has(&[side.shoulder, side.elbow, side.hand]) {
            lower = along(then(upper, base), p[side.elbow], p[side.hand]);
            limbs.elbow = bent(lower);
        } else if lost {
            limbs.elbow = Quat::IDENTITY;
        }
        if self.has(&[side.elbow, side.hand, side.tip]) {
            let still = p[side.hand] == p[side.tip];
            let parent = then(then(lower, upper), base);
            limbs.wrist = if still { Quat::IDENTITY } else { bent(along(parent, p[side.hand], p[side.tip])) };
        } else if lost {
            limbs.wrist = Quat::IDENTITY;
        }
    }

    fn leg(&self, limbs: &mut Limbs, side: &Side, lost: bool) {
        let p = &self.joints;
        if self.has(&[CENTER, side.hip, side.knee]) {
            limbs.leg = aim(self.hips, p[side.hip], p[side.knee], Aim::Leg);
        } else if lost {
            limbs.leg = Quat::IDENTITY;
        }
        if self.has(&[CENTER, side.knee, side.ankle]) {
            limbs.knee = aim(then(limbs.leg, self.hips), p[side.knee], p[side.ankle], Aim::Down);
        } else if lost {
            limbs.knee = Quat::IDENTITY;
        }
        limbs.foot = then(then(limbs.knee, limbs.leg), self.hips);
        if self.has(&[side.ankle, side.toe]) {
            let (shin, foot) = (unit(p[side.ankle] - p[side.knee]), unit(p[side.toe] - p[side.ankle]));
            let step = p[side.toe] - p[side.ankle];
            // Носок назад или вдоль голени — датчик ошибся, и ступня идёт за голенью.
            let wrong = shin.dot(foot) < -0.3 || step.z > 0.0 && step.x.abs() < 75.0 && shin.dot(foot) > 0.5;
            if !wrong {
                limbs.foot = between(unit(vec3(0.0, -0.7, -1.0)), foot);
            }
        }
    }

    /// Место и поворот каждой кости из `BONES`; пусто — кость остаётся как была.
    pub fn pose(&mut self, wish: Wish) -> [(Option<Vec3>, Option<Quat>); BONES.len()] {
        self.measure(wish.lost);
        if self.scale == 90.0
            && let (Some(leg), Some(tall)) = (self.leg, wish.leg.filter(|y| *y != -1.0 && *y != 0.0))
        {
            self.scale = leg / tall;
            self.lift = -self.joints[FIRST.ankle].y / self.scale;
            if let Some(ankle) = wish.ankle.filter(|y| *y != -1.0) {
                self.lift += ankle / self.scale;
            }
            self.spread = 80.0 / self.scale;
        }
        let flip = |q: Quat| if wish.mirror { q } else { Quat::from_xyzw(q.x, -q.y, -q.z, q.w) };
        let swap = |v: Vec3| if wish.mirror { v } else { vec3(-v.x, v.y, v.z) };
        // Правую сторону модели ведёт первая сторона человека; без отражения — вторая.
        let (left, right) = if wish.mirror { (1, 0) } else { (0, 1) };
        let [l, r] = [left, right].map(|i| self.limbs[i]);
        let center = self.has(&[CENTER]).then(|| swap(self.joints[CENTER] / self.scale));
        let foot = |i: usize, turn: Quat| {
            let (slot, spread) = if i == 0 { (FIRST.ankle, self.spread) } else { (SECOND.ankle, -self.spread) };
            if self.has(&[slot]) {
                (Some(swap(self.joints[slot] / self.scale + vec3(spread, self.lift, 0.0))), Some(flip(turn)))
            } else {
                (center.filter(|_| wish.lost), None)
            }
        };
        let turn = |q: Quat| (None, Some(flip(q)));
        let knee = |q: Quat, led: bool| turn(if led { Quat::IDENTITY } else { q });
        [
            (center, Some(Quat::IDENTITY)),
            turn(self.chest),
            turn(self.neck),
            turn(self.hips),
            turn(l.arm),
            turn(r.arm),
            turn(l.elbow),
            turn(r.elbow),
            turn(l.wrist),
            turn(r.wrist),
            turn(l.collar),
            turn(r.collar),
            turn(l.leg),
            turn(r.leg),
            knee(l.knee, wish.feet[0]),
            knee(r.knee, wish.feet[1]),
            foot(left, l.foot),
            foot(right, r.foot),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Человек лицом к датчику: первая сторона слева на картинке.
    fn standing() -> [Vec3; 23] {
        let mut p = [vec3(0.0, LOST, 0.0); 23];
        let mut put = |slot: usize, x: f32, y: f32, z: f32| p[slot] = vec3(x, y, z);
        put(CENTER, 0.0, 200.0, 0.0);
        put(WAIST, 0.0, 100.0, 0.0);
        put(NECK, 0.0, 500.0, 0.0);
        put(HEAD, 0.0, 700.0, 0.0);
        for (side, x) in [(&FIRST, -1.0), (&SECOND, 1.0)] {
            put(side.shoulder, 180.0 * x, 480.0, 0.0);
            put(side.elbow, 450.0 * x, 480.0, 0.0);
            put(side.hand, 700.0 * x, 480.0, 0.0);
            put(side.tip, 700.0 * x, 480.0, 0.0);
            put(side.hip, 90.0 * x, 0.0, 0.0);
            put(side.knee, 90.0 * x, -400.0, 0.0);
            put(side.ankle, 90.0 * x, -800.0, 0.0);
        }
        p
    }

    fn pose(joints: [Vec3; 23], mirror: bool) -> [(Option<Vec3>, Option<Quat>); BONES.len()] {
        let mut body = Body::default();
        body.take(joints.into_iter().enumerate(), 1);
        body.pose(Wish { mirror, lost: true, feet: [false; 2], leg: Some(10.0), ankle: Some(1.0) })
    }

    fn turn(pose: &[(Option<Vec3>, Option<Quat>); BONES.len()], name: &str) -> Quat {
        pose[BONES.iter().position(|b| b.0 == name).unwrap()].1.unwrap()
    }

    /// Куда смотрит рука и предплечье модели.
    fn arm(pose: &[(Option<Vec3>, Option<Quat>); BONES.len()], side: &str, x: f32) -> [Vec3; 2] {
        let of = |name: &str| turn(pose, &format!("{side}{name}"));
        let upper = turn(pose, "上半身") * of("肩") * of("腕");
        let rest = |angle: f32| vec3(x * angle.cos(), -angle.sin(), 0.0);
        [upper * rest(0.610_865_1), upper * of("ひじ") * rest(std::f32::consts::FRAC_PI_6)]
    }

    #[test]
    fn limbs_point_where_the_joints_do() {
        let mut p = standing();
        // Плечи развёрнуты, корпус наклонён, рука поднята вперёд и согнута.
        p[NECK] = vec3(60.0, 480.0, -90.0);
        p[FIRST.shoulder] = vec3(-110.0, 470.0, -120.0);
        p[SECOND.shoulder] = vec3(220.0, 450.0, -20.0);
        p[FIRST.elbow] = vec3(-330.0, 560.0, -260.0);
        p[FIRST.hand] = vec3(-300.0, 800.0, -300.0);
        p[SECOND.elbow] = vec3(380.0, 250.0, 40.0);
        p[SECOND.hand] = vec3(420.0, 60.0, -90.0);
        for mirror in [true, false] {
            let pose = pose(p, mirror);
            for (side, name) in [(&FIRST, "右"), (&SECOND, "左")] {
                // Без отражения левую руку модели ведёт правая рука человека, и наоборот.
                let (name, x) = match (name, mirror) {
                    ("右", true) => ("右", -1.0),
                    ("左", true) => ("左", 1.0),
                    ("右", false) => ("左", 1.0),
                    _ => ("右", -1.0),
                };
                let flip = |v: Vec3| if mirror { v } else { vec3(-v.x, v.y, v.z) };
                let wanted = [p[side.elbow] - p[side.shoulder], p[side.hand] - p[side.elbow]].map(|v| flip(unit(v)));
                // Плечо MMD опускает на 35°, предплечье на 30°, и пять градусов разницы так и остаются.
                for ((is, must), far) in arm(&pose, name, x).into_iter().zip(wanted).zip([0.001, 0.09]) {
                    assert!(is.distance(must) < far, "{name} отражение {mirror}: {is} вместо {must}");
                }
            }
        }
    }

    #[test]
    fn legs_and_size_follow_the_person() {
        let mut p = standing();
        p[FIRST.knee] = vec3(-150.0, -250.0, -300.0);
        p[FIRST.ankle] = vec3(-140.0, -620.0, -180.0);
        let pose = pose(p, true);
        let leg = turn(&pose, "下半身") * turn(&pose, "右足");
        for (is, must) in
            [(leg * Vec3::NEG_Y, p[FIRST.knee] - p[FIRST.hip]), (leg * turn(&pose, "右ひざ") * Vec3::NEG_Y, p[FIRST.ankle] - p[FIRST.knee])]
        {
            assert!(is.distance(unit(must)) < 0.02, "{is} вместо {}", unit(must));
        }
        // Нога модели — 10 единиц, а у человека столько миллиметров, сколько в ней намерено.
        let length = p[FIRST.knee].distance(p[FIRST.hip]) + p[FIRST.ankle].distance(p[FIRST.knee]);
        assert!((pose[0].0.unwrap().y - 200.0 / (length / 10.0)).abs() < 1e-3);
    }

    #[test]
    fn a_lost_joint_keeps_or_drops_the_bone() {
        let mut p = standing();
        p[FIRST.elbow].y = 700.0;
        for (lost, straight) in [(false, false), (true, true)] {
            let wish = || Wish { mirror: true, lost, feet: [false; 2], leg: Some(10.0), ankle: None };
            let mut body = Body::default();
            body.take(p.into_iter().enumerate(), 1);
            let was = turn(&body.pose(wish()), "右腕");
            let mut gone = p;
            gone[FIRST.elbow].y = LOST;
            body.take(gone.into_iter().enumerate(), 1);
            let now = turn(&body.pose(wish()), "右腕");
            assert_eq!(was.angle_between(now) > 0.1, straight);
        }
    }

    #[test]
    fn joints_are_smoothed_over_the_last_frames() {
        let mut body = Body::default();
        for x in [0.0, 30.0, 60.0] {
            body.take([(NECK, vec3(x, 1.0, 0.0))].into_iter(), 2);
        }
        assert_eq!(body.joints[NECK].x, 45.0);
        body.take([(NECK, vec3(0.0, LOST, 0.0))].into_iter(), 2);
        assert_eq!(body.joints[NECK].x, 60.0, "потерянный кадр не портит среднее");
    }
}
