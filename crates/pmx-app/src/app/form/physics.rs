//! Вкладки «Каркасы», «Привязки» и «Мягкие тела».

use std::borrow::Cow;
use std::sync::LazyLock;

use mmd_format::pmx::{BodyMode, BodyShape, Joint, JointKind, RigidBody, SoftBody, SoftBodyAnchor, SoftBodyShape};
use pmx_doc::softbody;

use super::*;

const DEGREES: f32 = 180.0 / std::f32::consts::PI;

/// «Не отталкиваться от»: шестнадцать галочек и те же номера строкой.
fn passes(form: &mut Form<'_>, mask: u16) -> Option<u16> {
    form.group(180.0, 185.0, 148.0, 117.0, t!("Не отталкиваться от"));
    let mut next = None;
    let on = form.on;
    for group in 0..16u16 {
        let (x, y) = (192.0 + 16.0 * f32::from(group % 8), if group < 8 { 216.0 } else { 249.0 });
        form.c.ui.painter().rect_filled(form.at(x - 2.0, y - 15.0, 16.0, 13.0), 0.0, super::kinds::group(group.into()));
        form.write(form.at(x - 3.0, y - 15.0, 19.0, 13.0), &(group + 1).to_string(), Align2::CENTER_CENTER, 10.5);
        let passes = on && mask & (1 << group) == 0;
        let hit = form.check(x, y, 14.0, "", passes);
        let title = t!("Не отталкиваться от группы {}", group + 1);
        let Some(response) = form.c.last.take() else { continue };
        response.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, on, passes, &title));
        if hit {
            next = Some(mask ^ (1 << group));
        }
    }
    let list: Vec<String> = (0..16).filter(|g| on && mask & (1 << g) == 0).map(|g| (g + 1).to_string()).collect();
    form.part(false, |f| f.line(t!("Группы без столкновений"), 191.0, 274.0, 80.0, &list.join(" ")));
    next
}

/// «-» и пронумерованные имена: место в списке на единицу больше номера.
fn choices<'n>(names: impl Iterator<Item = &'n str>) -> Vec<String> {
    std::iter::once("-".to_owned()).chain(numbered(names)).collect()
}

fn chosen(form: &Form<'_>, index: i32, count: usize) -> Option<usize> {
    form.on.then(|| usize::try_from(index).ok().filter(|i| *i < count).map_or(0, |i| i + 1))
}

fn groups() -> Vec<String> {
    (1..=16).map(|n| n.to_string()).collect()
}

fn axes(form: &Form<'_>, xs: &[f32], y: f32) {
    xs.iter().zip(["x", "y", "z"]).for_each(|(x, axis)| form.label(x - 13.0, y + 3.0, 12.0, axis));
}

pub(super) fn body(form: &mut Form<'_>, model: &mut OpenModel, state: &mut FormState, index: Option<usize>) {
    let s = Sections::BODIES;
    // Набранное достаётся всем выбранным, даже если у первого оно такое и было.
    let each = state.chosen.clone();
    let doc = &mut model.doc;
    let blank = RigidBody { size: [0.0; 3], mass: 0.0, linear_damping: 0.0, angular_damping: 0.0, friction: 0.0, ..RigidBody::default() };
    let b = index.and_then(|i| doc.pmx().rigid_bodies.get(i)).cloned().unwrap_or(blank);
    let i = index.unwrap_or(0);
    let on = form.on;
    form.label(186.0, 17.0, 48.0, t!("Имя:"));
    let english = state.english;
    if let Some(v) = form.title(237.0, 14.0, 146.0, &b.name, &b.name_en, english) {
        doc.edit("Имя тела", s, |p| {
            for i in &each {
                let body = &mut p.rigid_bodies[*i];
                rename(&mut body.name, &mut body.name_en, english, &v);
            }
        });
    }
    form.language(389.0, 13.0, &mut state.english);
    form.guide((441.0, 17.0, 68.0), t!("Связ. кость:"), Tab::Bones, b.bone);
    let bones = choices(doc.pmx().bones.iter().map(|b| b.name.as_str()));
    if let Some(v) = form.combo(t!("Связанная кость"), 511.0, 12.0, 117.0, &bones, chosen(form, b.bone, bones.len() - 1)) {
        doc.edit("Кость тела", s, |p| p.rigid_bodies[i].bone = v as i32 - 1);
    }
    form.label(188.0, 52.0, 60.0, t!("Тип:"));
    for (x, w, title, mode) in [
        (255.0, 89.0, t!("Статический"), BodyMode::Static),
        (347.0, 101.0, t!("Динамический"), BodyMode::Dynamic),
        (462.0, 90.0, t!("Оба типа"), BodyMode::DynamicWithBone),
    ] {
        if form.radio(x, 51.0, w, title, on && b.mode == mode) {
            doc.edit("Режим тела", s, |p| p.rigid_bodies[i].mode = mode);
        }
    }
    // Черта цвета, которым вид тела помечен в списке.
    for (x, w, mode) in [(270.0, 60.0, BodyMode::Static), (362.0, 55.0, BodyMode::Dynamic), (449.0, 120.0, BodyMode::DynamicWithBone)] {
        form.c.ui.painter().rect_filled(form.at(x, 66.0, w, 2.0), 0.0, super::kinds::mode(mode));
    }
    form.group(180.0, 86.0, 151.0, 46.0, t!("Форма"));
    for (x, w, title, shape) in [
        (184.0, 38.0, t!("Сф."), BodyShape::Sphere),
        (223.0, 39.0, t!("Куб"), BodyShape::Box),
        (263.0, 66.0, t!("Капсула"), BodyShape::Capsule),
    ] {
        if form.radio(x, 104.0, w, title, on && b.shape == shape) {
            doc.edit("Форма тела", s, |p| p.rigid_bodies[i].shape = shape);
        }
    }
    form.label(190.0, 156.0, 50.0, t!("Группа:"));
    if let Some(v) = form.combo(t!("Группа тела"), 242.0, 153.0, 61.0, &groups(), on.then_some(b.group.into())) {
        doc.edit("Группа тела", s, |p| p.rigid_bodies[i].group = v as u8);
    }
    if let Some(mask) = passes(form, b.collision_mask) {
        doc.edit("Группы столкновения тела", s, |p| p.rigid_bodies[i].collision_mask = mask);
    }

    form.group(337.0, 86.0, 296.0, 113.0, t!("Размер и положение"));
    let sizes: &[&str] = match b.shape {
        _ if !on => &["-"; 3],
        BodyShape::Box => &[t!("Ширина"), t!("Высота"), t!("Глубина")],
        BodyShape::Capsule => &[t!("Радиус"), t!("Высота")],
        _ => &[t!("Радиус")],
    };
    let mut cells = Vec::new();
    for (n, title) in sizes.iter().enumerate() {
        let x = 356.0 + 93.0 * n as f32;
        if n == 0 {
            form.vector(x, 108.0, 80.0, title)
        } else {
            form.label(x, 108.0, 80.0, title)
        }
        cells.push(Cell { name: t!("Размер {}", n + 1), at: (x, 123.0, 80.0), value: b.size[n], on: true });
    }
    if let Some(row) = form.cells(&cells, 1.0, &number) {
        doc.edit("Размер тела", s, |p| each.iter().for_each(|i| row.put(&mut p.rigid_bodies[*i].size)));
    }
    let xs = [402.0, 483.0, 564.0];
    axes(form, &xs, 149.0);
    axes(form, &xs, 174.0);
    form.vector(347.0, 152.0, 41.0, t!("Поз.:"));
    if let Some(row) = form.row(t!("Позиция"), &xs, 149.0, 62.0, &b.position, 1.0) {
        doc.edit("Позиция тела", s, |p| each.iter().for_each(|i| row.put(&mut p.rigid_bodies[*i].position)));
    }
    form.vector(347.0, 177.0, 41.0, t!("Вращ.:"));
    if let Some(row) = form.row_as(t!("Поворот"), &xs, 174.0, 62.0, &b.rotation, DEGREES, &|v| rounded(v, 2, 4)) {
        doc.edit("Поворот тела", s, |p| each.iter().for_each(|i| row.put(&mut p.rigid_bodies[*i].rotation)));
    }

    form.group(337.0, 205.0, 296.0, 97.0, t!("Параметры физики"));
    type Field = fn(&mut RigidBody) -> &mut f32;
    let fields: [(f32, f32, f32, f32, &str, &str, Field); 5] = [
        (339.0, 431.0, 226.0, 55.0, t!("Масса:"), "Масса тела", |b| &mut b.mass),
        (339.0, 431.0, 250.0, 55.0, t!("Амортиз. движ.:"), "Затухание движения", |b| &mut b.linear_damping),
        (339.0, 431.0, 274.0, 55.0, t!("Амортиз. вращ.:"), "Затухание вращения", |b| &mut b.angular_damping),
        (498.0, 549.0, 250.0, 75.0, t!("Эласт.:"), "Упругость тела", |b| &mut b.restitution),
        (498.0, 549.0, 274.0, 75.0, t!("Трение:"), "Трение тела", |b| &mut b.friction),
    ];
    let mut old = b.clone();
    for (at, x, y, w, title, label, field) in fields {
        form.label(at, y + 3.0, x - at - 3.0, title);
        if let Some(v) = form.num(title.trim_end_matches(':'), x, y, w, *field(&mut old)) {
            doc.edit(label, s, |p| each.iter().for_each(|i| *field(&mut p.rigid_bodies[*i]) = v));
        }
    }
}

const JOINTS: [&str; 6] =
    ["Упругость 6DOF (стандарт)", "6DOF", "P2P (точечная)", "ConeTwist (вращ. конуса)", "Slider (движ. оси)", "Hinge (вращ. оси)"];

/// Поворот, при котором рабочая ось привязки смотрит вдоль выбранной: в градусах.
fn facing(kind: JointKind, axis: usize) -> [f32; 3] {
    match (kind, axis) {
        (JointKind::Hinge, 1) => [0.0, -90.0, 0.0],
        (JointKind::Hinge, 2) => [0.0, 90.0, 0.0],
        (JointKind::Hinge, 3) => [90.0, 0.0, 0.0],
        (JointKind::Hinge, 4) => [-90.0, 0.0, 0.0],
        (JointKind::Hinge, 6) | (JointKind::ConeTwist | JointKind::Slider, 2) => [0.0, 180.0, 0.0],
        (JointKind::ConeTwist | JointKind::Slider, 3) => [0.0, 0.0, 90.0],
        (JointKind::ConeTwist | JointKind::Slider, 4) => [0.0, 0.0, -90.0],
        (JointKind::ConeTwist | JointKind::Slider, 5) => [0.0, 90.0, 0.0],
        (JointKind::ConeTwist | JointKind::Slider, 6) => [0.0, -90.0, 0.0],
        _ => [0.0; 3],
    }
}

/// Что из ограничений и упругости значимо у этого вида привязки и как оно подписано.
struct Look {
    /// Пределы сдвига и поворота: нижние и верхние поля по осям.
    limits: [[[bool; 3]; 2]; 2],
    /// Подписи пределов сдвига и поворота.
    captions: [bool; 2],
    springs: bool,
    direction: bool,
    words: Words,
}

/// Подписи, которые меняются с видом: ряд сдвига у пределов, ряды упругости и её рамка.
struct Words {
    moves: &'static str,
    spring: [&'static str; 2],
    title: &'static str,
}

/// Подписи, пока ни одной привязки ещё не показывали.
fn unseen() -> Words {
    Words { moves: t!("Движ.:"), spring: [t!("Движ.:"), t!("Вращ.:")], title: t!("Параметры упругости") }
}

fn look(kind: JointKind) -> Look {
    let (all, none, x) = ([true; 3], [false; 3], [true, false, false]);
    let usual = Look {
        limits: [[all; 2]; 2],
        captions: [true; 2],
        springs: true,
        direction: false,
        words: Words { moves: t!("Движ:"), spring: [t!("Движ:"), t!("Вращ:")], title: t!("Упругость") },
    };
    match kind {
        JointKind::Spring6Dof | JointKind::Unknown(_) => usual,
        JointKind::SixDof => Look { springs: false, ..usual },
        JointKind::PointToPoint => Look { limits: [[none; 2]; 2], captions: [false; 2], springs: false, ..usual },
        JointKind::ConeTwist => Look {
            limits: [[[true, false, true]; 2], [all, none]],
            direction: true,
            words: Words { moves: "dp :", spring: ["fc :", "MtA :"], title: t!("Параметры / угол мотора") },
            ..usual
        },
        JointKind::Slider => {
            Look { limits: [[x; 2]; 2], direction: true, words: Words { title: t!("Мотор"), ..usual.words }, ..usual }
        }
        JointKind::Hinge => Look {
            limits: [[none; 2], [x; 2]],
            captions: [false, true],
            direction: true,
            words: Words { spring: ["fc :", t!("Вращ:")], title: t!("Параметры / мотор"), ..usual.words },
            ..usual
        },
    }
}

/// Справка о видах привязок: своя из `_data/JointExplain.txt`, а без неё — наша.
fn help() -> Cow<'static, str> {
    static OWN: LazyLock<Option<String>> = LazyLock::new(|| super::kinds::own_text("JointExplain.txt"));
    OWN.as_deref().map_or_else(|| usual_help().into(), Cow::from)
}

fn usual_help() -> String {
    let about = [
        t!("Обычная привязка MMD: пределы сдвига и поворота по каждой оси и пружины, возвращающие тело назад."),
        t!("То же без пружин. Только PMX 2.1."),
        t!("Тела держатся в одной точке и свободно вращаются вокруг неё. Только PMX 2.1."),
        t!("Вращение внутри конуса вокруг оси X и скручивание вдоль неё. Только PMX 2.1."),
        t!("Сдвиг вдоль оси X и поворот вокруг неё. Только PMX 2.1."),
        t!("Вращение вокруг одной оси, как у двери. Только PMX 2.1."),
    ];
    let mut text = format!("{}\n", t!("Повороты и пределы поворота показаны в градусах."));
    for (title, about) in JOINTS.iter().zip(about) {
        text.push_str(&format!("\n■ {}\n{about}\n", crate::i18n::tr(title)));
    }
    text
}

pub(super) fn joint(form: &mut Form<'_>, model: &mut OpenModel, state: &mut FormState, index: Option<usize>, wishes: &mut Vec<Wish>) {
    let s = Sections::JOINTS;
    let each = state.chosen.clone();
    let doc = &mut model.doc;
    let j = index.and_then(|i| doc.pmx().joints.get(i)).cloned().unwrap_or_default();
    let i = index.unwrap_or(0);
    let on = form.on;
    form.label(184.0, 17.0, 50.0, t!("Имя:"));
    let english = state.english;
    if let Some(v) = form.title(237.0, 14.0, 146.0, &j.name, &j.name_en, english) {
        doc.edit("Имя соединения", s, |p| {
            for i in &each {
                let joint = &mut p.joints[*i];
                rename(&mut joint.name, &mut joint.name_en, english, &v);
            }
        });
    }
    form.language(389.0, 13.0, &mut state.english);
    form.label(443.0, 18.0, 29.0, t!("Тип:"));
    let kinds: Vec<String> = JOINTS.iter().map(|k| crate::i18n::tr(k).to_owned()).collect();
    let kind = on.then_some(usize::from(j.kind.to_byte()));
    form.c.tints = super::kinds::joints();
    if let Some(v) = form.combo(t!("Вид соединения"), 473.0, 14.0, 160.0, &kinds, kind) {
        doc.edit("Вид соединения", s, |p| p.joints[i].kind = JointKind::from_byte(v as u8));
    }
    let bodies = choices(doc.pmx().rigid_bodies.iter().map(|b| b.name.as_str()));
    for (x, title, body, second) in [(258.0, t!("Каркас А:"), j.body_a, false), (466.0, t!("Каркас Б:"), j.body_b, true)] {
        form.guide((x - 60.0, 47.0, 57.0), title, Tab::Bodies, body);
        let now = chosen(form, body, bodies.len() - 1);
        if let Some(v) = form.combo(title.trim_end_matches(':'), x, 44.0, 122.0, &bodies, now) {
            doc.edit(if second { "Тело B соединения" } else { "Тело A соединения" }, s, |p| {
                *if second { &mut p.joints[i].body_b } else { &mut p.joints[i].body_a } = v as i32 - 1;
            });
        }
    }

    form.group(186.0, 72.0, 316.0, 72.0, t!("Позиция и вращение"));
    let xs = [243.0, 333.0, 421.0];
    axes(form, &xs, 91.0);
    axes(form, &xs, 117.0);
    form.vector(188.0, 94.0, 40.0, t!("Поз.:"));
    if let Some(row) = form.row(t!("Позиция"), &xs, 91.0, 67.0, &j.position, 1.0) {
        doc.edit("Позиция соединения", s, |p| each.iter().for_each(|i| row.put(&mut p.joints[*i].position)));
    }
    form.vector(188.0, 120.0, 40.0, t!("Вращ.:"));
    if let Some(row) = form.row(t!("Поворот"), &xs, 117.0, 67.0, &j.rotation, DEGREES) {
        doc.edit("Поворот соединения", s, |p| each.iter().for_each(|i| row.put(&mut p.joints[*i].rotation)));
    }
    let bones = numbered(doc.pmx().bones.iter().map(|b| b.name.as_str()));
    state.joint_bone = state.joint_bone.filter(|b| *b < bones.len());
    if let Some(v) = form.combo(t!("Кость для привязки"), 508.0, 71.0, 108.0, &bones, state.joint_bone) {
        state.joint_bone = Some(v);
    }
    // Пока кость не выбрана, кнопка ничего не делает.
    if form.press(508.0, 93.0, 109.0, 23.0, t!("← Позиция кости"))
        && let Some(place) = state.joint_bone.map(|b| doc.pmx().bones[b].position)
    {
        form.settled = true;
        doc.edit("Позиция соединения", s, |p| each.iter().for_each(|i| p.joints[*i].position = place));
    }
    if on {
        state.joint_kind = Some(j.kind);
    }
    let words = state.joint_kind.map_or_else(unseen, |kind| look(kind).words);
    let look = look(if on { j.kind } else { JointKind::Spring6Dof });
    form.part(look.direction, |form| {
        form.label(503.0, 123.0, 47.0, t!("←Напр."));
        let directions = ["-", "X", "-X", "Y", "-Y", "Z", "-Z"].map(str::to_owned);
        if let Some(v) = form.combo(t!("Направление оси"), 551.0, 120.0, 75.0, &directions, state.joint_axis) {
            state.joint_axis = Some(v);
            if v > 0 {
                // У каждого вида привязки своя рабочая ось.
                form.settled = true;
                doc.edit("Поворот соединения", s, |p| {
                    for i in &each {
                        p.joints[*i].rotation = facing(p.joints[*i].kind, v).map(|a| a / DEGREES);
                    }
                });
            }
        }
    });

    // Рамка закрыта целиком, только когда закрыты оба ряда.
    form.part(look.captions.contains(&true), |f| f.group(186.0, 153.0, 440.0, 67.0, t!("Ограничения")));
    for (n, (y, title, name, lower, upper, label)) in [
        (168.0, words.moves, t!("Движ."), j.linear_lower, j.linear_upper, "Пределы сдвига"),
        (193.0, t!("Вращ.:"), t!("Вращ."), j.angular_lower, j.angular_upper, "Пределы поворота"),
    ]
    .into_iter()
    .enumerate()
    {
        let scale = if n == 0 { 1.0 } else { DEGREES };
        form.part(look.captions[n], |f| f.label(188.0, y + 3.0, 40.0, title));
        // Черта сереет только вместе со всей рамкой, а буква — вместе с подписью ряда.
        let any = look.captions.contains(&true);
        for axis in 0..3 {
            let letter = ["X", "Y", "Z"][axis];
            let x = [243.0, 373.0, 504.0][axis];
            let [low, high] = look.limits[n].map(|side| side[axis]);
            form.part(look.captions[n], |f| f.vector(x - 13.0, y + 3.0, 12.0, ["x", "y", "z"][axis]));
            form.part(any, |f| f.label(x + 54.0, y + 3.0, 8.0, "-"));
            let cells = [
                Cell { name: format!("{} {letter}", t!("{} от", name)), at: (x, y, 50.0), value: lower[axis], on: low },
                Cell { name: format!("{} {letter}", t!("{} до", name)), at: (x + 63.0, y, 50.0), value: upper[axis], on: high },
            ];
            let written = |v: f32| if n == 0 { number(v) } else { rounded(v, 2, 4) };
            if let Some(row) = form.cells(&cells, scale, &written) {
                doc.edit(label, s, |p| {
                    for i in &each {
                        let j = &mut p.joints[*i];
                        let (a, b) =
                            if n == 0 { (&mut j.linear_lower, &mut j.linear_upper) } else { (&mut j.angular_lower, &mut j.angular_upper) };
                        let mut pair = [a[axis], b[axis]];
                        row.put(&mut pair);
                        (a[axis], b[axis]) = (pair[0], pair[1]);
                    }
                });
            }
        }
    }
    if form.press(526.0, 226.0, 100.0, 23.0, t!("Сбросить ↑")) {
        form.settled = true;
        doc.edit("Сбросить пределы", s, |p| {
            for i in &each {
                let j = &mut p.joints[*i];
                (j.angular_lower, j.angular_upper) = ([0.0; 3], [0.0; 3]);
                // У конуса в сдвиге по X и Z лежат его собственные параметры.
                let free: &[usize] = if j.kind == JointKind::ConeTwist { &[1] } else { &[0, 1, 2] };
                free.iter().for_each(|a| (j.linear_lower[*a], j.linear_upper[*a]) = (0.0, 0.0));
            }
        });
    }
    let idle = form.idle;
    (form.on, form.idle) = (on && look.springs, idle && look.springs);
    form.group(186.0, 229.0, 318.0, 67.0, words.title);
    axes(form, &xs, 244.0);
    axes(form, &xs, 269.0);
    form.vector(188.0, 247.0, 40.0, words.spring[0]);
    if let Some(row) = form.row(t!("Упругость сдвига"), &xs, 244.0, 67.0, &j.linear_spring, 1.0) {
        doc.edit("Пружина сдвига", s, |p| each.iter().for_each(|i| row.put(&mut p.joints[*i].linear_spring)));
    }
    form.vector(188.0, 272.0, 40.0, words.spring[1]);
    // У конуса здесь углы, к которым тянет мотор.
    let scale = if j.kind == JointKind::ConeTwist { DEGREES } else { 1.0 };
    if let Some(row) = form.row(t!("Упругость вращения"), &xs, 269.0, 67.0, &j.angular_spring, scale) {
        doc.edit("Пружина поворота", s, |p| each.iter().for_each(|i| row.put(&mut p.joints[*i].angular_spring)));
    }
    (form.on, form.idle) = (on, idle);
    if form.press(510.0, 255.0, 107.0, 23.0, t!("← Сбросить")) {
        form.settled = true;
        doc.edit("Сбросить параметры", s, |p| {
            for i in &each {
                let j: &mut Joint = &mut p.joints[*i];
                match j.kind {
                    JointKind::ConeTwist => {
                        // Мягкость, ослабление и сила возврата конуса — как у Bullet.
                        (j.linear_lower[0], j.linear_upper[0]) = (0.0, 1.0);
                        (j.linear_lower[2], j.linear_upper[2]) = (0.0, 0.0);
                        (j.linear_spring, j.angular_spring) = ([1.0, 0.3, 1.0], [0.0; 3]);
                    }
                    JointKind::Hinge => (j.linear_spring, j.angular_spring) = ([0.9, 0.3, 1.0], [0.0; 3]),
                    _ => (j.linear_spring, j.angular_spring) = ([0.0; 3], [0.0; 3]),
                }
            }
        });
    }
    form.on = true;
    if form.press(539.0, 284.0, 94.0, 23.0, t!("Помощь ↓")) {
        wishes.push(Wish::Unfold(200.0));
    }
    // Справка под страницей видна, когда окно выше обычного, кто бы его ни растянул. Её читают и копируют, но не правят.
    let tall = PAGE.y + form.dy - 316.0;
    if tall > 4.0 {
        form.sheet = Some(Color32::from_gray(240));
        form.long_area(t!("Виды привязок"), form.at(186.0, 316.0, 447.0, tall), &help());
        form.sheet = None;
    }
    form.on = on;
}

pub(super) fn soft_body(form: &mut Form<'_>, model: &mut OpenModel, state: &mut FormState, index: Option<usize>, wishes: &mut Vec<Wish>) {
    let s = Sections::SOFT_BODIES;
    let vertices = model.selected_vertices();
    let blank = SoftBody { total_mass: 0.0, margin: 0.0, ..SoftBody::default() };
    let b = index.and_then(|i| model.doc.pmx().soft_bodies.get(i)).cloned().unwrap_or(blank);
    let i = index.unwrap_or(0);
    let on = form.on;
    let each = state.chosen.clone();
    let doc = &mut model.doc;
    form.label(186.0, 17.0, 72.0, t!("Имя:"));
    let english = state.english;
    if let Some(v) = form.title(262.0, 14.0, 121.0, &b.name, &b.name_en, english) {
        doc.edit("Имя мягкого тела", s, |p| {
            for i in &each {
                let body = &mut p.soft_bodies[*i];
                rename(&mut body.name, &mut body.name_en, english, &v);
            }
        });
    }
    form.language(389.0, 13.0, &mut state.english);
    form.label(465.0, 17.0, 50.0, t!("Форма:"));
    let shapes = [t!("Треуг. сетка"), t!("Верёвка")].map(str::to_owned);
    let shape = on.then_some(usize::from(b.shape == SoftBodyShape::Rope));
    if let Some(v) = form.combo(t!("Вид мягкого тела"), 517.0, 14.0, 91.0, &shapes, shape) {
        doc.edit("Вид мягкого тела", s, |p| p.soft_bodies[i].shape = SoftBodyShape::from_byte(v as u8));
    }
    form.guide((196.0, 46.0, 64.0), t!("Материал:"), Tab::Materials, b.material);
    let materials = choices(doc.pmx().materials.iter().map(|m| m.name.as_str()));
    if let Some(v) = form.combo(t!("Материал мягкого тела"), 262.0, 43.0, 186.0, &materials, chosen(form, b.material, materials.len() - 1))
    {
        doc.edit("Материал мягкого тела", s, |p| p.soft_bodies[i].material = v as i32 - 1);
    }
    let on_screen = state.soft.only;
    let material = if on { b.material } else { -1 };
    if form.c.check(500.0 + form.dx, 46.0, 76.0, t!("Материал"), on_screen, true) {
        state.soft.only ^= true;
        wishes.push(Wish::Soft(soft::Ask::Only(material)));
    } else if on_screen && state.soft.shown != material {
        wishes.push(Wish::Soft(soft::Ask::Follow(material)));
    }
    form.label(175.0, 90.0, 84.0, t!("Общ. масса:"));
    if let Some(v) = form.num(t!("Общая масса"), 262.0, 87.0, 61.0, b.total_mass) {
        doc.edit("Параметр мягкого тела", s, |p| each.iter().for_each(|i| p.soft_bodies[*i].total_mass = v));
    }
    form.label(175.0, 120.0, 84.0, t!("Край столкн.:"));
    if let Some(v) = form.num(t!("Край столкновения"), 262.0, 117.0, 61.0, b.margin) {
        doc.edit("Параметр мягкого тела", s, |p| each.iter().for_each(|i| p.soft_bodies[*i].margin = v));
    }
    form.label(190.0, 156.0, 50.0, t!("Группа:"));
    if let Some(v) = form.combo(t!("Группа мягкого тела"), 242.0, 153.0, 61.0, &groups(), on.then_some(b.group.into())) {
        doc.edit("Группа мягкого тела", s, |p| p.soft_bodies[i].group = v as u8);
    }
    if let Some(mask) = passes(form, b.collision_mask) {
        doc.edit("Группы столкновения мягкого тела", s, |p| p.soft_bodies[i].collision_mask = mask);
    }

    form.group(336.0, 69.0, 292.0, 101.0, t!("Анкер"));
    let count = b.anchors.len();
    state.row.truncate(count);
    let main = state.row.primary();
    let bodies = choices(doc.pmx().rigid_bodies.iter().map(|b| b.name.as_str()));
    let text = |n: usize| {
        let a = &b.anchors[n];
        let name = or_dash(item(&doc.pmx().rigid_bodies, a.rigid_body).map(|b| b.name.as_str()).filter(|n| !n.is_empty()));
        format!("{n} : {}{} - {}", if a.near { "[N] " } else { "" }, name, a.vertex)
    };
    let rows = Rows {
        count,
        text: &text,
        chosen: &|n| state.row.contains(n),
        main,
        reveal: false,
        marked: None,
        checks: None,
        colors: None,
        many: state.row.len() > 1,
    };
    let rect = form.at(347.0, 87.0, 101.0, 76.0);
    let mut asked = state.asked.take();
    let mut can = vec![RowAct::All];
    if main.is_some() {
        can.extend([ListAction::Remove, ListAction::Up, ListAction::Down].map(RowAct::Do));
    }
    let mut menu = |ui: &mut Ui| super::super::menus::of_rows(ui, super::super::menus::ANCHOR_MENU, &can, &mut asked);
    (form.c.right, form.c.drag, form.c.bare) = (Right::Keep, Drag::Range(state.row.anchor()), true);
    let picked = form.c.list(t!("Анкеры"), rect, &rows, Some(&mut menu));
    if form.c.taken {
        state.focus = Focus::Rows;
    }
    if let Some((n, modifiers)) = picked {
        pick_from(&mut state.row, form.c.dragged.take(), n, count, modifiers);
        let a = &b.anchors[n];
        state.anchor_body = usize::try_from(a.rigid_body).map_or(Some(0), |b| Some(b + 1));
        (state.anchor_vertex, state.anchor_near) = (a.vertex.to_string(), a.near);
        wishes.push(Wish::Soft(soft::Ask::Anchor(*a)));
    }
    let asked = asked.filter(|a| on && can.contains(a));
    if asked == Some(RowAct::All) {
        state.row.set_many(0..count, main);
    }
    if let Some(RowAct::Do(what)) = asked {
        let order = skeleton::reorder(count, &state.row.all(), what);
        // Привязки правят только у первого из выбранных тел.
        form.shared = false;
        doc.edit(if what == ListAction::Remove { "Убрать привязки" } else { "Порядок привязок" }, s, |p| {
            p.soft_bodies[i].anchors = order.iter().map(|n| b.anchors[*n]).collect()
        });
        skeleton::follow(&mut state.row, &order);
    }
    form.label(459.0, 93.0, 38.0, t!("Кркс:"));
    state.anchor_body = state.anchor_body.filter(|b| *b < bodies.len());
    if let Some(v) = form.combo(t!("Каркас анкера"), 499.0, 90.0, 122.0, &bodies, state.anchor_body) {
        state.anchor_body = Some(v);
    }
    form.label(497.0, 120.0, 56.0, t!("Вершина:"));
    let (rect, live) = (form.at(556.0, 117.0, 65.0, 20.0), form.live());
    if let Some(v) = form.c.field_aligned(t!("Вершина анкера"), rect, &state.anchor_vertex, live, Align2::RIGHT_CENTER) {
        state.anchor_vertex = v;
    }
    if form.check(495.0, 145.0, 60.0, t!("Ближн."), state.anchor_near) {
        state.anchor_near ^= true;
    }
    if form.press(556.0, 141.0, 65.0, 23.0, t!("Прим. ↑"))
        && let Some(v) = vertices.first()
    {
        state.anchor_vertex = v.to_string();
    }
    // Кнопки доступны всегда, но без тела или с неверным номером вершины ничего не делают.
    let vertex = state.anchor_vertex.trim().parse::<u32>().ok().filter(|v| (*v as usize) < doc.pmx().vertices.len());
    let body = state.anchor_body.and_then(|b| b.checked_sub(1));
    let anchor = body.zip(vertex).map(|(b, vertex)| SoftBodyAnchor { rigid_body: b as i32, vertex, near: state.anchor_near });
    if form.press(451.0, 115.0, 43.0, 23.0, t!("Доб."))
        && let Some(anchor) = anchor
    {
        form.settled = true;
        doc.edit("Привязать вершины к телу", s, |p| {
            for i in &each {
                p.soft_bodies[*i].anchors.push(anchor);
                softbody::tidy_anchors(&mut p.soft_bodies[*i]);
            }
        });
        state.row.set(None);
    }
    let rows = state.row.all();
    if form.press(451.0, 142.0, 43.0, 23.0, t!("Обн."))
        && let (Some(anchor), false) = (anchor, rows.is_empty())
    {
        form.settled = true;
        doc.edit("Привязать вершины к телу", s, |p| {
            let b = &mut p.soft_bodies[i];
            rows.iter().for_each(|n| b.anchors[*n] = anchor);
            softbody::tidy_anchors(b);
        });
    }

    form.group(336.0, 176.0, 292.0, 80.0, t!("Pin Вершины"));
    let pins: Vec<String> = b.pins.iter().map(u32::to_string).collect();
    let rect = form.at(346.0, 196.0, 161.0, 50.0);
    // Набранное принимается по Enter.
    if form.c.ui.memory(|m| m.focused().is_none()) {
        state.soft.typed = None;
    }
    let shown = state.soft.typed.clone().unwrap_or_else(|| pins.join(","));
    if let Some(typed) = form.area(t!("Закреплённые вершины"), rect, &shown) {
        if form.c.ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            // Перевод строки от самого Enter мог попасть в середину числа.
            let total = doc.pmx().vertices.len() as u32;
            let text = typed.replace(['\r', '\n'], "");
            let next: Vec<u32> = text.split(',').filter_map(|n| n.trim().parse().ok()).filter(|v| *v < total).collect();
            form.settled = true;
            doc.edit("Закрепить вершины", s, |p| {
                for i in &each {
                    p.soft_bodies[*i].pins.clone_from(&next);
                    softbody::tidy_pins(&mut p.soft_bodies[*i]);
                }
            });
            state.soft.typed = None;
        } else {
            state.soft.typed = Some(typed.replace(['\r', '\n'], ","));
        }
    }
    if form.press(513.0, 194.0, 108.0, 23.0, t!("Добавить")) && !vertices.is_empty() {
        form.settled = true;
        // Каждое из выбранных тел оставляет только вершины своего материала.
        let gone = doc
            .edit("Закрепить вершины", s, |p| each.iter().map(|b| softbody::pin_classic(p, *b, &vertices)).sum::<usize>());
        if gone > 0 {
            wishes.push(Wish::Say(t!("Вершин из других материалов: {}. Они не закреплены.", gone)));
        }
    }
    if form.press(513.0, 223.0, 60.0, 23.0, t!("Сброс")) {
        form.settled = true;
        doc.edit("Отпустить вершины", s, |p| each.iter().for_each(|i| p.soft_bodies[*i].pins.clear()));
    }
    let select = form.press(573.0, 223.0, 55.0, 23.0, t!("Выбор")) && !b.pins.is_empty();
    soft::panel(form, doc, state, &each, &b, wishes);
    if select {
        model.select_vertices(b.pins.iter().map(|v| *v as usize), SelectMode::Replace);
    }
}
