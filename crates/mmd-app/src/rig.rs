//! Окно «physics model»: тела и соединения модели. Правится копия, в проект она уходит по «ОК».

use eframe::egui::Ui;
use mmd_format::pmx::{BodyMode, BodyShape, Bone, Joint, RigidBody};
use mmd_scene::{Id, Target};

use crate::app::App;
use crate::dialogs::Dialog;
use crate::i18n::{own, shown};
use crate::sheets::{Moved, Sheet, angle};

/// Скопированные тело и соединение. У MMD они переживают закрытие окна.
#[derive(Clone, Default)]
pub struct Copied {
    body: Option<RigidBody>,
    joint: Option<Joint>,
}

pub struct Rig {
    model: Id,
    pub bodies: Vec<RigidBody>,
    pub joints: Vec<Joint>,
    joints_shown: bool,
    body: usize,
    joint: usize,
    /// Какое место у MMD занимает каждое тело и каждое соединение: по нему новым дают имена.
    slots: [Vec<usize>; 2],
    copied: Copied,
}

impl Rig {
    pub fn new(app: &App) -> Option<Self> {
        let model = app.studio.model()?;
        let pmx = &model.asset.pmx;
        let mut rig = Self::of(model.id, pmx.rigid_bodies.clone(), pmx.joints.clone());
        rig.copied = app.copied_rig.clone();
        Some(rig)
    }

    fn of(model: Id, bodies: Vec<RigidBody>, joints: Vec<Joint>) -> Self {
        let slots = [(0..bodies.len()).collect(), (0..joints.len()).collect()];
        Self { model, bodies, joints, joints_shown: false, body: 0, joint: 0, slots, copied: Copied::default() }
    }

    /// Окно, открытое в прежнем виде: его тела и соединения видны на модели.
    pub fn opened(app: &App) -> Option<&Self> {
        app.dialogs.iter().find_map(|d| if let Dialog::Rig(rig) = d { Some(rig) } else { None }).filter(|_| app.is_legacy())
    }

    pub fn opened_mut(app: &mut App) -> Option<&mut Self> {
        let legacy = app.is_legacy();
        app.dialogs.iter_mut().find_map(|d| if let Dialog::Rig(rig) = d { Some(rig) } else { None }).filter(|_| legacy)
    }

    /// Номер для имени нового тела или соединения: первое свободное место.
    fn take_slot(&mut self, joints: bool) -> usize {
        let slots = &mut self.slots[usize::from(joints)];
        let free = (0..=slots.len()).find(|n| !slots.contains(n)).unwrap_or(slots.len());
        slots.push(free);
        free
    }

    /// Предел угла по Y дальше 90° Bullet не держит: MMD ставит 80°. Возвращает, сколько пределов поправлено.
    fn settle(&mut self, joint: usize) -> usize {
        let Some(j) = self.joints.get_mut(joint) else { return 0 };
        let mut count = 0;
        for limit in [&mut j.angular_lower[1], &mut j.angular_upper[1]] {
            // MMD сравнивает число из поля, а в нём два знака.
            let degrees = (limit.to_degrees() * 100.0).round() / 100.0;
            if degrees.abs() >= 90.0 {
                *limit = 80f32.copysign(degrees).to_radians();
                count += 1;
            }
        }
        count
    }

    /// Тянуть значок в углу вниз (`by` > 0) или вверх: крутит, двигает, а с Shift растит то, что выбрано в окне.
    pub fn pull(&mut self, turns: bool, axis: usize, by: f32, grow: bool) {
        let (place, rotation) = if self.joints_shown {
            let Some(j) = self.joints.get_mut(self.joint) else { return };
            (&mut j.position, &mut j.rotation)
        } else {
            let Some(b) = self.bodies.get_mut(self.body) else { return };
            if grow && !turns {
                b.size[axis] = (b.size[axis] - by * 0.05).max(LEAST);
                return;
            }
            (&mut b.position, &mut b.rotation)
        };
        if turns {
            rotation[axis] -= by * 0.01;
        } else {
            place[axis] -= by * 0.05;
        }
    }

    /// Каким цветом MMD обводит тело: красным — выбранное или соединённое, остальные — зелёным.
    pub fn body_color(&self, body: usize) -> [f32; 4] {
        let held = |j: &Joint| j.body_a == body as i32 || j.body_b == body as i32;
        if !self.joints_shown && body == self.body {
            [1.0, 0.0, 0.0, 1.0]
        } else if self.joints_shown && self.joints.get(self.joint).is_some_and(held) {
            [1.0, 0.295, 0.295, 1.0]
        } else {
            [0.61, 1.0, 0.0, 1.0]
        }
    }

    /// Соединение, вместо метки которого MMD рисует оси.
    pub fn chosen_joint(&self) -> Option<usize> {
        self.joints_shown.then_some(self.joint)
    }

    /// Тело убрали: номера в соединениях сдвигаются, а соединения с ним самим пропадают.
    fn delete_body(&mut self) {
        let gone = self.body as i32;
        self.bodies.remove(self.body);
        self.slots[0].remove(self.body);
        let mut stays = self.joints.iter().map(|j| j.body_a != gone && j.body_b != gone).collect::<Vec<_>>().into_iter();
        self.slots[1].retain(|_| stays.next().unwrap_or(true));
        self.joints.retain(|j| j.body_a != gone && j.body_b != gone);
        for end in self.joints.iter_mut().flat_map(|j| [&mut j.body_a, &mut j.body_b]) {
            *end -= i32::from(*end > gone);
        }
        self.body = self.body.min(self.bodies.len().saturating_sub(1));
        self.joint = self.joint.min(self.joints.len().saturating_sub(1));
    }

    fn delete_joint(&mut self) {
        self.joints.remove(self.joint);
        self.slots[1].remove(self.joint);
        self.joint = self.joint.min(self.joints.len().saturating_sub(1));
    }
}

/// Меньше размер и масса у MMD не бывают.
const LEAST: f32 = 0.1;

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

/// Буквы осей: в этом окне MMD они строчные.
fn axes() -> [&'static str; 3] {
    [own!("тело", "X"), own!("тело", "Y"), own!("тело", "Z")]
}

/// Три числа в строку: имя полей, подпись, её место и ширина полей.
fn triple(s: &mut Sheet, name: &str, label: &str, y: f32, values: &mut [f32; 3], scale: f32, digits: usize) {
    for (i, axis) in ["X", "Y", "Z"].into_iter().enumerate() {
        let x = [28.0, 64.0, 101.0][i];
        s.text(if i == 0 { 6.0 } else { x - 6.0 }, y + 2.0, if i == 0 { 21.0 } else { 5.5 }, if i == 0 { label } else { axes()[i] });
        if let Some(v) = s.number(&format!("{name} {axis}, {y}"), x, y, 26.0, values[i] * scale, digits) {
            values[i] = v / scale;
        }
    }
}

/// Подписи места и поворота.
fn labels() -> (String, String) {
    (own!("тело", "место {}", axes()[0]), own!("тело", "угол {}", axes()[0]))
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
    // Другую модель этими телами не правят.
    let Some(asset) = app.studio.model().filter(|m| app.studio.target == Target::Model(m.id) && m.id == rig.model).map(|m| m.asset.clone())
    else {
        return false;
    };
    let bones = &asset.pmx.bones;
    let bone_names: Vec<String> = bones.iter().map(|b| shown(&b.name, &b.name_en).to_owned()).collect();
    let legacy = app.is_legacy();
    // Сколько пределов угла поправлено и просили ли соединение без тел: об этом говорят отдельные окна.
    let (mut fixed, mut bodiless) = (0, false);
    let mut s = Sheet::new(ui, 190.0, 280.0).japanese(JAPANESE);
    for (x, w, text, joints) in [(43.0, 55.0, t!("тела"), false), (102.0, 50.0, t!("соединения"), true)] {
        if s.radio(x, 6.0, w, text, rig.joints_shown == joints) {
            if legacy && rig.joints_shown {
                fixed += rig.settle(rig.joint);
            }
            rig.joints_shown = joints;
        }
    }
    s.group(1.0, 18.0, 186.0, 238.0, if rig.joints_shown { t!("соединения") } else { t!("тела") });
    s.group(4.0, 69.0, 179.0, 91.0, t!("данные"));
    if rig.joints_shown {
        joints(&mut s, rig, bones, &bone_names, legacy, &mut fixed, &mut bodiless);
    } else {
        bodies(&mut s, rig, bones, &bone_names, legacy);
    }
    let take = !legacy && s.button([73.0, 262.0, 37.0, 14.0], t!("из файла…"), true);
    let answer = s.finish([25.0, 262.0], [115.0, 262.0], 43.0);
    if legacy {
        app.copied_rig.clone_from(&rig.copied);
        if answer == Some(true) {
            fixed += rig.settle(rig.joint);
        }
        if bodiless {
            app.inform(t!("добавить соединение"), t!("Тел нет.\nСначала добавьте тело."));
        }
        for _ in 0..fixed {
            app.inform(t!("предел угла"), t!("Предел по оси Y должен лежать между -90 и 90."));
        }
    }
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
/// `pastes` — вставлять есть что.
fn head(s: &mut Sheet, name: &str, items: &[String], chosen: &mut usize, pastes: bool) -> Option<usize> {
    if let Some(i) = s.combo(name, 22.0, 31.0, 53.0, items, Some(*chosen), !items.is_empty()) {
        *chosen = i;
    }
    let some = !items.is_empty();
    [
        ([34.0, 48.0, 37.0, 15.0], t!("добавить"), true),
        ([115.0, 31.0, 31.0, 12.0], own!("тело", "удалить"), some),
        ([115.0, 53.0, 23.0, 11.0], t!("копир."), some),
        ([144.0, 53.0, 23.0, 11.0], t!("встав."), pastes),
    ]
    .into_iter()
    .map(|(place, text, enabled)| s.button(place, text, enabled))
    .collect::<Vec<_>>()
    .into_iter()
    .position(|pressed| pressed)
}

fn bodies(s: &mut Sheet, rig: &mut Rig, bones: &[Bone], bone_names: &[String], legacy: bool) {
    let names: Vec<String> = rig.bodies.iter().map(|b| shown(&b.name, &b.name_en).to_owned()).collect();
    // Вставить в MMD можно всегда; пока ничего не скопировано, у нас это ничего не меняет.
    let pastes = legacy || !names.is_empty() && rig.copied.body.is_some();
    match head(s, t!("тело"), &names, &mut rig.body, pastes) {
        Some(0) => {
            let slot = rig.take_slot(false);
            rig.bodies.push(if legacy {
                new_body(slot, bones)
            } else {
                RigidBody { name: t!("тело {}", rig.bodies.len() + 1), ..RigidBody::default() }
            });
            rig.body = rig.bodies.len() - 1;
        }
        Some(1) => rig.delete_body(),
        Some(2) => rig.copied.body = rig.bodies.get(rig.body).cloned(),
        Some(_) => {
            if let (Some(to), Some(from)) = (rig.bodies.get_mut(rig.body), &rig.copied.body) {
                let kept = std::mem::take(to);
                // MMD забывает вставить группу, столкновения, упругость и трение: это огрех, и он не повторён.
                *to = RigidBody { name: kept.name, name_en: kept.name_en, ..from.clone() };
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
    let least = if legacy { LEAST } else { 0.0 };
    if let Some(v) = s.number(t!("масса"), 45.0, 117.0, 28.0, b.mass, 3) {
        b.mass = v.max(least);
    }
    s.text(80.0, 119.0, 25.0, t!("группа"));
    // Последняя группа у MMD названа: в ней пол.
    let groups: Vec<String> = (1..=15).map(|g| g.to_string()).chain([own!("тело", "16").to_owned()]).collect();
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
        BodyShape::Box => &[own!("тело", "ширина"), t!("высота"), t!("глубина")],
        BodyShape::Capsule => &[t!("радиус"), t!("высота")],
    };
    for (i, name) in sizes.iter().enumerate() {
        let x = [31.0, 83.0, 141.0][i];
        s.text(x - 22.0, 190.0, 21.0, name);
        if let Some(v) = s.number(&format!("{name}, {}", t!("тело")), x, 188.0, 22.0, b.size[i], 2) {
            b.size[i] = v.max(least);
        }
    }
    // Место показано от кости, как в MMD, а в файле оно от начала сцены.
    let from = index(b.bone, bones.len()).map_or([0.0; 3], |i| bones[i].position);
    let mut place: [f32; 3] = std::array::from_fn(|i| b.position[i] - from[i]);
    let before = place;
    let (at, round) = labels();
    triple(s, t!("место"), &at, 221.0, &mut place, 1.0, 2);
    if place != before {
        b.position = std::array::from_fn(|i| from[i] + place[i]);
    }
    triple(s, angle(), &round, 236.0, &mut b.rotation, 1f32.to_degrees(), 2);
}

/// Новое тело MMD: шар на первой кости, который сталкивается со всеми.
fn new_body(slot: usize, bones: &[Bone]) -> RigidBody {
    RigidBody {
        name: format!("BODY_{slot}"),
        bone: if bones.is_empty() { -1 } else { 0 },
        size: [2.0; 3],
        position: bones.first().map_or([0.0; 3], |b| b.position),
        ..RigidBody::default()
    }
}

fn joints(s: &mut Sheet, rig: &mut Rig, bones: &[Bone], bone_names: &[String], legacy: bool, fixed: &mut usize, bodiless: &mut bool) {
    let names: Vec<String> = rig.joints.iter().map(|j| shown(&j.name, &j.name_en).to_owned()).collect();
    let pastes = legacy || !names.is_empty() && rig.copied.joint.is_some();
    let before = rig.joint;
    let pressed = head(s, t!("соединение"), &names, &mut rig.joint, pastes);
    // MMD забирает числа из полей, когда соединение покидают, копируют или добавляют новое.
    if legacy && (rig.joint != before || matches!(pressed, Some(0 | 2))) {
        *fixed += rig.settle(before);
    }
    match pressed {
        Some(0) if legacy && rig.bodies.is_empty() => *bodiless = true,
        Some(0) => {
            let slot = rig.take_slot(true);
            rig.joints.push(if legacy {
                Joint { name: format!("JOINT_{slot}"), body_a: 0, body_b: 0, ..Joint::default() }
            } else {
                Joint { name: t!("соединение {}", rig.joints.len() + 1), ..Joint::default() }
            });
            rig.joint = rig.joints.len() - 1;
        }
        Some(1) => rig.delete_joint(),
        Some(2) => rig.copied.joint = rig.joints.get(rig.joint).cloned(),
        Some(_) => {
            if let (Some(to), Some(from)) = (rig.joints.get_mut(rig.joint), &rig.copied.joint) {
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
    let (at, round) = labels();
    triple(s, t!("место"), &at, 127.0, &mut j.position, 1.0, if legacy { 4 } else { 2 });
    triple(s, angle(), &round, 143.0, &mut j.rotation, 1f32.to_degrees(), 2);
    s.text(136.0, 130.0, 44.0, t!("на место кости"));
    if let Some(i) = s.combo(t!("на место кости"), 134.0, 139.0, 47.0, bone_names, None, true) {
        j.position = bones[i].position;
    }
    let (degree, digits) = (1f32.to_degrees(), if legacy { 2 } else { 1 });
    let (shift, turn) = (own!("пределы", "сдвиг {}", axes()[0]), own!("пределы", "угол {}", axes()[0]));
    for (y, name, label, low, high, scale) in [
        (174.0, t!("сдвиг"), shift, &mut j.linear_lower, &mut j.linear_upper, 1.0),
        (189.0, angle(), turn, &mut j.angular_lower, &mut j.angular_upper, degree),
    ] {
        for (i, axis) in ["X", "Y", "Z"].into_iter().enumerate() {
            let x = 28.0 + 53.0 * i as f32;
            s.text(if i == 0 { 6.0 } else { x - 5.0 }, y + 2.0, if i == 0 { 21.0 } else { 5.0 }, if i == 0 { &label } else { axes()[i] });
            s.text(x + 21.5, y + 1.0, 4.0, "-");
            for (dx, value, side) in [(0.0, &mut low[i], t!("от")), (26.0, &mut high[i], t!("до"))] {
                if let Some(v) = s.number(&format!("{name} {axis} {side}"), x + dx, y, 19.0, *value * scale, digits) {
                    *value = v / scale;
                }
            }
        }
    }
    triple(s, t!("сдвиг"), &own!("пружины", "сдвиг {}", axes()[0]), 222.0, &mut j.linear_spring, 1.0, 2);
    triple(s, angle(), &round, 237.0, &mut j.angular_spring, 1.0, 2);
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
        let mut rig = Rig::of(1, vec![RigidBody::default(); 4], vec![joint(0, 1), joint(2, 3), joint(0, 3)]);
        (rig.body, rig.joint) = (1, 2);
        rig.delete_body();
        let ends: Vec<_> = rig.joints.iter().map(|j| (j.body_a, j.body_b)).collect();
        assert_eq!(ends, [(1, 2), (0, 2)]);
        // Имена новым MMD даёт по первому свободному месту.
        assert_eq!([rig.take_slot(false), rig.take_slot(false), rig.take_slot(true), rig.take_slot(true)], [1, 4, 0, 3]);
    }

    /// Пределы MMD сравнивает с точностью до сотой градуса, а каждую поправку называет отдельно.
    #[test]
    fn limits_around_y_stay_under_ninety_degrees() {
        let limits = |low: f32, high: f32| {
            let (mut a, mut b) = ([0.0; 3], [0.0; 3]);
            (a[1], b[1], a[0]) = (low.to_radians(), high.to_radians(), -3.0);
            Joint { angular_lower: a, angular_upper: b, ..Joint::default() }
        };
        for (low, high, count, after) in [
            (-89.99, 89.9, 0, [-89.99, 89.9]),
            (-89.996, 120.0, 2, [-80.0, 80.0]),
            (95.0, 100.0, 2, [80.0, 80.0]),
            (0.0, 90.0, 1, [0.0, 80.0]),
        ] {
            let mut rig = Rig::of(1, Vec::new(), vec![limits(low, high)]);
            assert_eq!(rig.settle(0), count);
            let j = &rig.joints[0];
            for (got, wanted) in [j.angular_lower[1], j.angular_upper[1]].into_iter().zip(after) {
                assert!((got.to_degrees() - wanted).abs() < 1e-3, "{got} {wanted}");
            }
            assert_eq!(j.angular_lower[0], -3.0);
            assert_eq!((rig.settle(0), rig.settle(7)), (0, 0));
        }
    }

    /// Значки в углу правят то, что выбрано в окне, а Shift меняет размер тела.
    #[test]
    fn corner_signs_edit_the_chosen_part() {
        let mut rig = Rig::of(1, vec![RigidBody::default(); 2], vec![Joint::default()]);
        rig.body = 1;
        rig.pull(false, 1, -20.0, false);
        rig.pull(true, 2, -100.0, true);
        rig.pull(false, 0, 100.0, true);
        rig.joints_shown = true;
        rig.pull(false, 0, 10.0, true);
        assert_eq!(rig.bodies[0], RigidBody::default());
        assert_eq!(
            (rig.bodies[1].position, rig.bodies[1].rotation, rig.bodies[1].size),
            ([0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [0.1, 1.0, 1.0])
        );
        assert_eq!(rig.joints[0].position, [-0.5, 0.0, 0.0]);
    }
}
