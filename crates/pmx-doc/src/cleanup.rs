//! Авточистка: одной командой убрать из модели мусор, удаление которого не
//! меняет ни её вида, ни поведения в MMD. Всё, что может быть сделано
//! нарочно (пустые рамки-разделители, одноимённые кости, схожие материалы,
//! изнаночные грани), сюда не входит — для этого есть отдельные команды.

use std::collections::HashMap;

use mmd_format::pmx::{BodyShape, Joint, MorphOffsets, Pmx, RigidBody};

use crate::frames::{self, FrameCleanup};
use crate::ops::{self, List, batch, mesh};

/// Насколько могут расходиться числа, чтобы считаться одинаковыми.
const SAME: f32 = 1e-4;

fn close(a: &[f32], b: &[f32]) -> bool {
    a.iter().zip(b).all(|(a, b)| (a - b).abs() <= SAME || (a.is_nan() && b.is_nan()))
}

/// Два тела ведут себя одинаково: та же кость, форма, размер, место и свойства. Имена не сравниваются.
fn same_body(a: &RigidBody, b: &RigidBody) -> bool {
    // У шара значим только радиус, у капсулы — радиус и высота; остальные числа размера в файле бывают любыми.
    let sizes = match a.shape {
        BodyShape::Sphere => 1,
        BodyShape::Capsule => 2,
        BodyShape::Box | BodyShape::Unknown(_) => 3,
    };
    a.bone == b.bone
        && a.shape == b.shape
        && a.mode == b.mode
        && a.group == b.group
        && a.collision_mask == b.collision_mask
        && close(&a.size[..sizes], &b.size[..sizes])
        && close(&a.position, &b.position)
        && close(&a.rotation, &b.rotation)
        && close(
            &[a.mass, a.linear_damping, a.angular_damping, a.restitution, a.friction],
            &[b.mass, b.linear_damping, b.angular_damping, b.restitution, b.friction],
        )
}

/// Тела-дубли: для каждого тела, повторяющего более раннее, — номер этого более раннего.
pub fn duplicate_bodies(pmx: &Pmx) -> Vec<(usize, usize)> {
    // Сравнивать каждое с каждым незачем: дубли стоят на одной кости.
    let mut by_bone: HashMap<i32, Vec<usize>> = HashMap::new();
    let mut found = Vec::new();
    for (index, body) in pmx.rigid_bodies.iter().enumerate() {
        let earlier = by_bone.entry(body.bone).or_default();
        match earlier.iter().find(|&&kept| same_body(&pmx.rigid_bodies[kept], body)) {
            Some(&kept) => found.push((index, kept)),
            None => earlier.push(index),
        }
    }
    found
}

/// Убрать тела-дубли: остаётся первое из одинаковых, соединения, импульсные
/// морфы и мягкие тела, ссылавшиеся на дубль, переходят на оставшееся.
/// Возвращает число удалённых тел.
pub fn merge_duplicate_bodies(pmx: &mut Pmx) -> usize {
    let pairs = duplicate_bodies(pmx);
    if pairs.is_empty() {
        return 0;
    }
    let kept_of: HashMap<i32, i32> = pairs.iter().map(|(extra, kept)| (*extra as i32, *kept as i32)).collect();
    let follow = |body: &mut i32| {
        if let Some(kept) = kept_of.get(body) {
            *body = *kept;
        }
    };
    for joint in &mut pmx.joints {
        follow(&mut joint.body_a);
        follow(&mut joint.body_b);
    }
    for morph in &mut pmx.morphs {
        if let MorphOffsets::Impulse(rows) = &mut morph.offsets {
            rows.iter_mut().for_each(|row| follow(&mut row.rigid_body));
        }
    }
    for soft in &mut pmx.soft_bodies {
        soft.anchors.iter_mut().for_each(|anchor| follow(&mut anchor.rigid_body));
    }
    let doomed: Vec<usize> = pairs.iter().map(|(extra, _)| *extra).collect();
    ops::remove(pmx, List::Bodies, &doomed);
    doomed.len()
}

fn same_joint(a: &Joint, b: &Joint) -> bool {
    a.kind == b.kind
        && a.body_a == b.body_a
        && a.body_b == b.body_b
        && close(&a.position, &b.position)
        && close(&a.rotation, &b.rotation)
        && close(&a.linear_lower, &b.linear_lower)
        && close(&a.linear_upper, &b.linear_upper)
        && close(&a.angular_lower, &b.angular_lower)
        && close(&a.angular_upper, &b.angular_upper)
        && close(&a.linear_spring, &b.linear_spring)
        && close(&a.angular_spring, &b.angular_spring)
}

/// Убрать соединения, которые ничего не делают: связывающие тело с самим собой
/// и повторяющие более раннее соединение тех же тел. Возвращает число тех и других.
pub fn remove_useless_joints(pmx: &mut Pmx) -> (usize, usize) {
    let count = pmx.rigid_bodies.len() as i32;
    let mut doomed = Vec::new();
    let (mut to_itself, mut repeats) = (0, 0);
    let mut seen: HashMap<(i32, i32), Vec<usize>> = HashMap::new();
    for (index, joint) in pmx.joints.iter().enumerate() {
        if joint.body_a == joint.body_b && (0..count).contains(&joint.body_a) {
            to_itself += 1;
            doomed.push(index);
            continue;
        }
        let earlier = seen.entry((joint.body_a, joint.body_b)).or_default();
        if earlier.iter().any(|&kept| same_joint(&pmx.joints[kept], joint)) {
            repeats += 1;
            doomed.push(index);
        } else {
            earlier.push(index);
        }
    }
    ops::remove(pmx, List::Joints, &doomed);
    (to_itself, repeats)
}

/// Что убрала авточистка.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CleanReport {
    /// Вершины, привязанные к несуществующим костям.
    pub vertex_bones: usize,
    /// Грани, которые ничего не рисуют.
    pub degenerate_faces: usize,
    /// Вершины, не входящие ни в одну грань.
    pub loose_vertices: usize,
    pub duplicate_bodies: usize,
    pub joints_to_itself: usize,
    pub duplicate_joints: usize,
    pub unused_textures: usize,
    pub frames: FrameCleanup,
    /// Морфы, которых не было ни в одной рамке.
    pub morphs_framed: usize,
}

impl CleanReport {
    /// Что сделано, по строке на каждое действие, которое что-то изменило.
    pub fn lines(&self) -> Vec<String> {
        let mut lines = Vec::new();
        let mut add = |count: usize, text: &str| {
            if count > 0 {
                lines.push(format!("{text}: {count}"));
            }
        };
        add(self.duplicate_bodies, "Удалено тел-дублей");
        add(self.joints_to_itself, "Удалено соединений тела с самим собой");
        add(self.duplicate_joints, "Удалено повторных соединений");
        add(self.vertex_bones, "Исправлено вершин с привязкой к несуществующей кости");
        add(self.degenerate_faces, "Удалено граней, которые ничего не рисуют");
        add(self.loose_vertices, "Удалено вершин без граней");
        add(self.unused_textures, "Удалено неиспользуемых текстур");
        add(self.morphs_framed, "Добавлено в рамку «表情» морфов, не видных в MMD");
        if !self.frames.is_noop() {
            lines.push(format!("Рамки: {}", self.frames));
        }
        lines
    }

    pub fn is_noop(&self) -> bool {
        self.lines().is_empty()
    }
}

/// Выполнить всю безопасную чистку разом.
pub fn auto(pmx: &mut Pmx) -> CleanReport {
    let mut report = CleanReport { vertex_bones: batch::fix_vertex_bones(pmx), ..CleanReport::default() };
    let broken = mesh::degenerate_triangles(pmx);
    report.degenerate_faces = mesh::remove_triangles(pmx, &broken);
    // Вершины, которые держались только на удалённых гранях, тоже уходят.
    let loose = mesh::loose_vertices(pmx);
    report.loose_vertices = ops::remove_vertices(pmx, &loose).1.vertices;
    report.duplicate_bodies = merge_duplicate_bodies(pmx);
    (report.joints_to_itself, report.duplicate_joints) = remove_useless_joints(pmx);
    report.unused_textures = ops::remove_unused_textures(pmx);
    report.frames = frames::clean(pmx);
    report.morphs_framed = batch::frame_missing_morphs(pmx);
    report
}

#[cfg(test)]
// Тестовые модели собираются по частям: так видно, что в каждой из них важно.
#[allow(clippy::field_reassign_with_default)]
mod tests {
    use mmd_format::pmx::{Bone, DisplayFrame, FrameItem, ImpulseOffset, Material, Morph, MorphPanel, Skinning, Vertex};

    use super::*;

    fn body(name: &str, bone: i32, x: f32) -> RigidBody {
        RigidBody {
            name: name.into(),
            bone,
            shape: BodyShape::Sphere,
            size: [1.0, 0.0, 0.0],
            position: [x, 0.0, 0.0],
            ..RigidBody::default()
        }
    }

    fn joint(a: i32, b: i32) -> Joint {
        Joint { body_a: a, body_b: b, ..Joint::default() }
    }

    #[test]
    fn duplicate_bodies_are_merged_and_everything_follows_the_survivor() {
        let mut pmx = Pmx::default();
        pmx.bones = vec![Bone::default(), Bone::default()];
        // Тело 2 повторяет тело 0 (отличаются имя и незначащие числа размера шара), тело 3 — на другой кости.
        pmx.rigid_bodies = vec![
            body("а", 0, 0.0),
            body("б", 0, 5.0),
            RigidBody { size: [1.0, 7.0, 9.0], ..body("а, копия", 0, 0.00001) },
            body("в", 1, 0.0),
        ];
        pmx.joints = vec![joint(2, 1), joint(0, 1), joint(3, 2), joint(1, 1), joint(1, 9)];
        let impulse = ImpulseOffset { rigid_body: 2, local: false, velocity: [0.0; 3], torque: [0.0; 3] };
        pmx.morphs.push(Morph {
            name: "м".into(),
            name_en: String::new(),
            panel: MorphPanel::Other,
            offsets: MorphOffsets::Impulse(vec![impulse]),
        });

        assert_eq!(duplicate_bodies(&pmx), [(2, 0)]);
        assert_eq!(merge_duplicate_bodies(&mut pmx), 1);
        assert_eq!(pmx.rigid_bodies.iter().map(|b| b.name.as_str()).collect::<Vec<_>>(), ["а", "б", "в"]);
        // Соединения дубля перешли на оставшееся тело; тело «в» сменило номер с 3 на 2.
        let pairs = |pmx: &Pmx| pmx.joints.iter().map(|j| (j.body_a, j.body_b)).collect::<Vec<_>>();
        assert_eq!(pairs(&pmx), [(0, 1), (0, 1), (2, 0), (1, 1), (1, 9)]);
        assert!(matches!(&pmx.morphs[0].offsets, MorphOffsets::Impulse(rows) if rows[0].rigid_body == 0));
        assert_eq!(merge_duplicate_bodies(&mut pmx), 0);

        // После слияния тел два соединения стали одинаковыми; ещё одно связывает тело с самим собой.
        assert_eq!(remove_useless_joints(&mut pmx), (1, 1));
        assert_eq!(pairs(&pmx), [(0, 1), (2, 0), (1, 9)], "соединение с несуществующим телом не трогается: это дело проверки");

        // Тела на одном месте, но с разными свойствами — не дубли.
        let mut pmx = Pmx::default();
        pmx.rigid_bodies = vec![
            body("а", 0, 0.0),
            RigidBody { mass: 5.0, ..body("тяжёлое", 0, 0.0) },
            RigidBody { group: 3, ..body("другая группа", 0, 0.0) },
        ];
        assert!(duplicate_bodies(&pmx).is_empty());
    }

    #[test]
    fn auto_cleaning_removes_only_what_changes_nothing() {
        let mut pmx = Pmx::default();
        pmx.bones = vec![Bone { name: "кость".into(), ..Bone::default() }];
        pmx.vertices = vec![Vertex::default(); 5];
        for (index, vertex) in pmx.vertices.iter_mut().enumerate() {
            vertex.position = [index as f32, (index * index) as f32, 0.0];
        }
        pmx.vertices[1].skinning = Skinning::Bdef1 { bone: 7 };
        // Грань, грань с повторной вершиной и её изнаночный двойник; вершина 4 ни в одну грань не входит.
        pmx.faces = vec![0, 1, 2, 3, 3, 0, 2, 1, 0];
        pmx.textures = vec!["нужная.png".into(), "лишняя.png".into()];
        pmx.materials = vec![Material { name: "м".into(), texture: 0, index_count: 9, ..Material::default() }];
        pmx.rigid_bodies = vec![body("а", 0, 0.0), body("а", 0, 0.0)];
        pmx.joints = vec![joint(0, 1)];
        let offsets = MorphOffsets::Vertex(Vec::new());
        pmx.morphs = vec![Morph { name: "без рамки".into(), name_en: String::new(), panel: MorphPanel::Other, offsets }];
        let frame = |name: &str, special, items| DisplayFrame { name: name.into(), name_en: String::new(), special, items };
        pmx.display_frames = vec![
            frame("Root", true, vec![FrameItem::Bone(0), FrameItem::Bone(0)]),
            frame("表情", true, vec![]),
            frame("─────", false, vec![]),
        ];

        let report = auto(&mut pmx);
        assert_eq!(
            (report.duplicate_bodies, report.joints_to_itself, report.duplicate_joints),
            (1, 1, 0),
            "соединение двух дублей стало соединением с самим собой"
        );
        assert_eq!(
            (report.vertex_bones, report.degenerate_faces, report.loose_vertices, report.unused_textures, report.morphs_framed),
            (1, 1, 2, 1, 1)
        );
        assert_eq!(pmx.faces, vec![0, 1, 2, 2, 1, 0], "изнаночный двойник грани остался: он рисует обратную сторону");
        assert_eq!((pmx.vertices.len(), pmx.textures.len(), pmx.rigid_bodies.len(), pmx.joints.len()), (3, 1, 1, 0));
        assert_eq!(pmx.display_frames.len(), 3, "пустая рамка-разделитель не тронута");
        assert_eq!(pmx.display_frames[0].items, vec![FrameItem::Bone(0)]);
        assert_eq!(pmx.display_frames[1].items, vec![FrameItem::Morph(0)]);
        assert_eq!(report.lines().len(), 8, "{:?}", report.lines());

        // Вторая чистка уже ничего не находит.
        let again = auto(&mut pmx);
        assert!(again.is_noop(), "{:?}", again.lines());
    }
}
