//! Окно «physics model»: тела и соединения модели. Правится копия, в проект она уходит по «ОК».

use eframe::egui::Ui;
use mmd_format::pmx::{BodyMode, BodyShape, Bone, Joint, RigidBody};

use crate::app::App;
use crate::i18n::shown;
use crate::sheets::{Moved, Sheet, angle};

pub struct Rig {
    pub bodies: Vec<RigidBody>,
    pub joints: Vec<Joint>,
    joints_shown: bool,
    body: usize,
    joint: usize,
    copied_body: Option<RigidBody>,
    copied_joint: Option<Joint>,
}

impl Rig {
    pub fn new(app: &App) -> Option<Self> {
        let pmx = &app.studio.model()?.asset.pmx;
        Some(Self {
            bodies: pmx.rigid_bodies.clone(),
            joints: pmx.joints.clone(),
            joints_shown: false,
            body: 0,
            joint: 0,
            copied_body: None,
            copied_joint: None,
        })
    }

    /// Тело убрали: номера в соединениях сдвигаются, а соединения с ним самим пропадают.
    fn delete_body(&mut self) {
        let gone = self.body as i32;
        self.bodies.remove(self.body);
        self.joints.retain(|j| j.body_a != gone && j.body_b != gone);
        for end in self.joints.iter_mut().flat_map(|j| [&mut j.body_a, &mut j.body_b]) {
            *end -= i32::from(*end > gone);
        }
        self.body = self.body.min(self.bodies.len().saturating_sub(1));
        self.joint = self.joint.min(self.joints.len().saturating_sub(1));
    }
}

/// Группы, с которыми тело не сталкивается: «1 4».
fn apart(mask: u16) -> String {
    (0..16).filter(|g| mask & (1 << g) == 0).map(|g| (g + 1).to_string()).collect::<Vec<_>>().join(" ")
}

fn mask(text: &str) -> u16 {
    let groups = text.split(|c: char| !c.is_ascii_digit()).filter_map(|n| n.parse::<u16>().ok()).filter(|n| (1..=16).contains(n));
    groups.fold(0xFFFF, |mask, n| mask & !(1 << (n - 1)))
}

fn index(at: i32, len: usize) -> Option<usize> {
    usize::try_from(at).ok().filter(|i| *i < len)
}

/// Три числа в строку: подпись, её место и ширина полей.
fn triple(s: &mut Sheet, name: &str, y: f32, values: &mut [f32; 3], scale: f32) {
    for (i, axis) in ["X", "Y", "Z"].into_iter().enumerate() {
        let x = [28.0, 64.0, 101.0][i];
        s.text(
            if i == 0 { 6.0 } else { x - 6.0 },
            y + 2.0,
            if i == 0 { 21.0 } else { 5.5 },
            &if i == 0 { format!("{name} X") } else { axis.into() },
        );
        if let Some(v) = s.number(&format!("{name} {axis}, {y}"), x, y, 26.0, values[i] * scale, 2) {
            values[i] = v / scale;
        }
    }
}

/// Чем японское окно отличается от английского.
const JAPANESE: &[Moved] = &[
    ([43.0, 6.0], [53.0, 6.0, 30.0, 0.0]),
    ([102.0, 6.0], [92.0, 6.0, 48.0, 0.0]),
    ([90.0, 82.0], [95.0, 82.0, 30.0, 0.0]),
    ([18.0, 101.0], [20.0, 101.0, 50.0, 0.0]),
    ([77.0, 101.0], [75.0, 101.0, 44.0, 0.0]),
    ([45.0, 117.0], [43.0, 117.0, 0.0, 0.0]),
    ([80.0, 119.0], [76.0, 119.0, 23.0, 0.0]),
    ([106.0, 117.0], [100.0, 117.0, 30.0, 0.0]),
    ([23.0, 133.0], [23.0, 133.0, 32.0, 0.0]),
    ([23.0, 147.0], [23.0, 147.0, 32.0, 0.0]),
    ([100.0, 133.0], [103.0, 133.0, 33.0, 0.0]),
    ([100.0, 147.0], [103.0, 147.0, 33.0, 0.0]),
    ([65.0, 131.0], [56.0, 131.0, 0.0, 0.0]),
    ([65.0, 145.0], [56.0, 145.0, 0.0, 0.0]),
    ([142.0, 131.0], [137.0, 131.0, 0.0, 0.0]),
    ([142.0, 145.0], [137.0, 145.0, 0.0, 0.0]),
    ([34.0, 174.0], [34.0, 174.0, 24.0, 0.0]),
    ([9.0, 190.0], [16.0, 190.0, 15.0, 0.0]),
    ([61.0, 190.0], [68.0, 190.0, 15.0, 0.0]),
    ([119.0, 190.0], [123.0, 190.0, 18.0, 0.0]),
    ([44.0, 97.0], [45.0, 97.0, 0.0, 0.0]),
];

pub fn show(app: &mut App, ui: &mut Ui, rig: &mut Rig) -> bool {
    let Some(asset) = app.studio.model().map(|m| m.asset.clone()) else { return false };
    let bones = &asset.pmx.bones;
    let bone_names: Vec<String> = bones.iter().map(|b| shown(&b.name, &b.name_en).to_owned()).collect();
    let legacy = app.is_legacy();
    let mut s = Sheet::new(ui, 190.0, 280.0).japanese(JAPANESE);
    for (x, w, text, joints) in [(43.0, 55.0, t!("тела"), false), (102.0, 50.0, t!("соединения"), true)] {
        if s.radio(x, 6.0, w, text, rig.joints_shown == joints) {
            rig.joints_shown = joints;
        }
    }
    s.group(1.0, 18.0, 186.0, 238.0, if rig.joints_shown { t!("соединения") } else { t!("тела") });
    s.group(4.0, 69.0, 179.0, 91.0, t!("данные"));
    if rig.joints_shown {
        joints(&mut s, rig, bones, &bone_names);
    } else {
        bodies(&mut s, rig, bones, &bone_names);
    }
    let take = !legacy && s.button([73.0, 262.0, 37.0, 14.0], t!("из файла…"), true);
    let answer = s.finish([25.0, 262.0], [115.0, 262.0], 43.0);
    if take && let Some(path) = app.pick("model", t!("физика модели"), &["pmx", "pmd"]) {
        crate::enhance::take_physics(app, &path);
        return false;
    }
    if answer == Some(true) {
        let (bodies, joints) = (std::mem::take(&mut rig.bodies), std::mem::take(&mut rig.joints));
        if (&bodies, &joints) != (&asset.pmx.rigid_bodies, &asset.pmx.joints) {
            crate::enhance::change(app, |p| (p.rigid_bodies, p.joints) = (bodies, joints));
        }
        crate::enhance::remind(app);
    }
    answer.is_none()
}

/// Верх окна: список и кнопки. Возвращает нажатую: добавить, удалить, копировать, вставить.
fn head(s: &mut Sheet, name: &str, items: &[String], chosen: &mut usize, copied: bool) -> Option<usize> {
    if let Some(i) = s.combo(name, 22.0, 31.0, 53.0, items, Some(*chosen), !items.is_empty()) {
        *chosen = i;
    }
    let some = !items.is_empty();
    [
        ([34.0, 48.0, 37.0, 15.0], t!("добавить"), true),
        ([115.0, 31.0, 31.0, 12.0], t!("удалить"), some),
        ([115.0, 53.0, 23.0, 11.0], t!("копир."), some),
        ([144.0, 53.0, 23.0, 11.0], t!("встав."), some && copied),
    ]
    .into_iter()
    .map(|(place, text, enabled)| s.button(place, text, enabled))
    .collect::<Vec<_>>()
    .into_iter()
    .position(|pressed| pressed)
}

fn bodies(s: &mut Sheet, rig: &mut Rig, bones: &[Bone], bone_names: &[String]) {
    let names: Vec<String> = rig.bodies.iter().map(|b| shown(&b.name, &b.name_en).to_owned()).collect();
    match head(s, t!("тело"), &names, &mut rig.body, rig.copied_body.is_some()) {
        Some(0) => {
            rig.bodies.push(RigidBody { name: t!("тело {}", rig.bodies.len() + 1), ..RigidBody::default() });
            rig.body = rig.bodies.len() - 1;
        }
        Some(1) => rig.delete_body(),
        Some(2) => rig.copied_body = rig.bodies.get(rig.body).cloned(),
        Some(_) => {
            if let (Some(to), Some(from)) = (rig.bodies.get_mut(rig.body), &rig.copied_body) {
                *to = RigidBody { name: std::mem::take(&mut to.name), name_en: std::mem::take(&mut to.name_en), ..from.clone() };
            }
        }
        None => {}
    }
    s.group(4.0, 163.0, 179.0, 44.0, t!("форма"));
    s.group(4.0, 210.0, 126.0, 43.0, t!("положение"));
    let Some(b) = rig.bodies.get_mut(rig.body) else { return };
    s.text(8.0, 82.0, 24.0, t!("имя"));
    if let Some(name) = s.field(t!("имя тела"), 33.0, 80.0, 46.0, &b.name) {
        b.name = name;
    }
    s.text(90.0, 82.0, 35.0, t!("на кости"));
    if let Some(i) = s.combo(t!("на кости"), 126.0, 80.0, 55.0, bone_names, index(b.bone, bones.len()), true) {
        b.bone = i as i32;
    }
    for (x, w, text, dynamic) in [(18.0, 58.0, t!("за костью"), false), (77.0, 42.0, t!("свободно"), true)] {
        if s.radio(x, 101.0, w, text, (b.mode != BodyMode::Static) == dynamic) {
            b.mode = if dynamic { BodyMode::Dynamic } else { BodyMode::Static };
        }
    }
    let held = b.mode == BodyMode::DynamicWithBone;
    if s.check(120.0, 101.0, 60.0, t!("держаться кости"), held) && b.mode != BodyMode::Static {
        b.mode = if held { BodyMode::Dynamic } else { BodyMode::DynamicWithBone };
    }
    s.text(23.0, 119.0, 21.0, t!("масса"));
    if let Some(v) = s.number(t!("масса"), 45.0, 117.0, 28.0, b.mass, 3) {
        b.mass = v.max(0.0);
    }
    s.text(80.0, 119.0, 25.0, t!("группа"));
    let groups: Vec<String> = (1..=16).map(|g| g.to_string()).collect();
    if let Some(i) = s.combo(t!("группа"), 106.0, 117.0, 25.0, &groups, Some(usize::from(b.group)), true) {
        b.group = i as u8;
    }
    if let Some(text) = s.field(t!("не сталкиваться с группами"), 134.0, 117.0, 46.0, &apart(b.collision_mask)) {
        b.collision_mask = mask(&text);
    }
    for (x, y, name, value) in [
        (65.0, 131.0, t!("трение сдвига"), &mut b.linear_damping),
        (142.0, 131.0, t!("трение поворота"), &mut b.angular_damping),
        (65.0, 145.0, t!("упругость"), &mut b.restitution),
        (142.0, 145.0, t!("трение"), &mut b.friction),
    ] {
        s.text(x - 42.0, y + 2.0, 41.0, name);
        if let Some(v) = s.number(name, x, y, 28.0, *value, 3) {
            *value = v;
        }
    }
    for (x, w, text, shape) in [
        (34.0, 40.0, t!("шар"), BodyShape::Sphere),
        (76.0, 40.0, t!("брусок"), BodyShape::Box),
        (118.0, 45.0, t!("капсула"), BodyShape::Capsule),
    ] {
        if s.radio(x, 174.0, w, text, b.shape == shape) {
            b.shape = shape;
        }
    }
    let sizes: &[&str] = match b.shape {
        BodyShape::Sphere | BodyShape::Unknown(_) => &[t!("радиус")],
        BodyShape::Box => &[t!("ширина"), t!("высота"), t!("глубина")],
        BodyShape::Capsule => &[t!("радиус"), t!("высота")],
    };
    for (i, name) in sizes.iter().enumerate() {
        let x = [31.0, 83.0, 141.0][i];
        s.text(x - 22.0, 190.0, 21.0, name);
        if let Some(v) = s.number(&format!("{name}, {}", t!("тело")), x, 188.0, 22.0, b.size[i], 2) {
            b.size[i] = v.max(0.0);
        }
    }
    // Место показано от кости, как в MMD, а в файле оно от начала сцены.
    let from = index(b.bone, bones.len()).map_or([0.0; 3], |i| bones[i].position);
    let mut place: [f32; 3] = std::array::from_fn(|i| b.position[i] - from[i]);
    let before = place;
    triple(s, t!("место"), 221.0, &mut place, 1.0);
    if place != before {
        b.position = std::array::from_fn(|i| from[i] + place[i]);
    }
    triple(s, angle(), 236.0, &mut b.rotation, 1f32.to_degrees());
}

fn joints(s: &mut Sheet, rig: &mut Rig, bones: &[Bone], bone_names: &[String]) {
    let names: Vec<String> = rig.joints.iter().map(|j| shown(&j.name, &j.name_en).to_owned()).collect();
    match head(s, t!("соединение"), &names, &mut rig.joint, rig.copied_joint.is_some()) {
        Some(0) => {
            rig.joints.push(Joint { name: t!("соединение {}", rig.joints.len() + 1), ..Joint::default() });
            rig.joint = rig.joints.len() - 1;
        }
        Some(1) => {
            rig.joints.remove(rig.joint);
            rig.joint = rig.joint.min(rig.joints.len().saturating_sub(1));
        }
        Some(2) => rig.copied_joint = rig.joints.get(rig.joint).cloned(),
        Some(_) => {
            if let (Some(to), Some(from)) = (rig.joints.get_mut(rig.joint), &rig.copied_joint) {
                *to = Joint { name: std::mem::take(&mut to.name), name_en: std::mem::take(&mut to.name_en), ..from.clone() };
            }
        }
        None => {}
    }
    s.group(4.0, 163.0, 180.0, 43.0, t!("пределы"));
    s.group(4.0, 210.0, 126.0, 43.0, t!("пружины"));
    let bodies: Vec<String> = rig.bodies.iter().map(|b| shown(&b.name, &b.name_en).to_owned()).collect();
    let Some(j) = rig.joints.get_mut(rig.joint) else { return };
    s.text(8.0, 82.0, 24.0, t!("имя"));
    if let Some(name) = s.field(t!("имя соединения"), 33.0, 80.0, 46.0, &j.name) {
        j.name = name;
    }
    for (x, name, end) in [(30.0, t!("тело A"), &mut j.body_a), (109.0, t!("тело B"), &mut j.body_b)] {
        s.text(x + 14.0, 97.0, 36.0, name);
        if let Some(i) = s.combo(name, x, 107.0, 53.0, &bodies, index(*end, bodies.len()), true) {
            *end = i as i32;
        }
    }
    triple(s, t!("место"), 127.0, &mut j.position, 1.0);
    triple(s, angle(), 143.0, &mut j.rotation, 1f32.to_degrees());
    s.text(136.0, 130.0, 44.0, t!("на место кости"));
    if let Some(i) = s.combo(t!("на место кости"), 134.0, 139.0, 47.0, bone_names, None, true) {
        j.position = bones[i].position;
    }
    let degree = 1f32.to_degrees();
    for (y, name, low, high, scale) in [
        (174.0, t!("сдвиг"), &mut j.linear_lower, &mut j.linear_upper, 1.0),
        (189.0, angle(), &mut j.angular_lower, &mut j.angular_upper, degree),
    ] {
        for (i, axis) in ["X", "Y", "Z"].into_iter().enumerate() {
            let x = 28.0 + 53.0 * i as f32;
            s.text(
                if i == 0 { 6.0 } else { x - 5.0 },
                y + 2.0,
                if i == 0 { 21.0 } else { 5.0 },
                &if i == 0 { format!("{name} X") } else { axis.into() },
            );
            s.text(x + 21.5, y + 1.0, 4.0, "-");
            for (dx, value, side) in [(0.0, &mut low[i], t!("от")), (26.0, &mut high[i], t!("до"))] {
                if let Some(v) = s.number(&format!("{name} {axis} {side}"), x + dx, y, 19.0, *value * scale, 1) {
                    *value = v / scale;
                }
            }
        }
    }
    triple(s, t!("сдвиг"), 222.0, &mut j.linear_spring, 1.0);
    triple(s, angle(), 237.0, &mut j.angular_spring, 1.0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_are_written_as_numbers() {
        assert_eq!(apart(0xFFFF), "");
        assert_eq!((apart(mask("1, 4")), mask("1 4")), ("1 4".to_owned(), 0xFFF6));
    }

    #[test]
    fn joints_survive_the_loss_of_a_body() {
        let joint = |a, b| Joint { body_a: a, body_b: b, ..Joint::default() };
        let mut rig = Rig {
            bodies: vec![RigidBody::default(); 4],
            joints: vec![joint(0, 1), joint(2, 3), joint(0, 3)],
            joints_shown: false,
            body: 1,
            joint: 2,
            copied_body: None,
            copied_joint: None,
        };
        rig.delete_body();
        let ends: Vec<_> = rig.joints.iter().map(|j| (j.body_a, j.body_b)).collect();
        assert_eq!(ends, [(1, 2), (0, 2)]);
    }
}
