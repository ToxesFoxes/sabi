//! Создание тел, соединений и IK по костям: то, что в оригинале делали
//! руками по одной штуке — тело на каждую кость пряди, соединение между
//! каждой парой тел.

use glam::{Mat3, Vec3};
use mmd_format::pmx::*;

use crate::Sections;
use crate::transform::matrix_euler;

/// Разделы, которые меняет создание тел и соединений.
pub const BODY_SECTIONS: Sections = Sections::BODIES.union(Sections::JOINTS);
/// Разделы, которые меняет создание IK.
pub const IK_SECTIONS: Sections = Sections::BONES.union(Sections::FRAMES);

#[derive(Clone, Debug, PartialEq)]
pub struct BodyOptions {
    pub shape: BodyShape,
    /// Цепочка: тело верхней кости каждой ветви следует за костью, остальные
    /// отданы физике и привязаны соединениями к телу кости-предка. Без
    /// цепочки все тела следуют за костями, соединений нет.
    pub chain: bool,
    /// Толщина тела в долях длины кости.
    pub thickness: f32,
    /// Толщину задаёт сетка: вершины, которые держит кость.
    pub fit: bool,
    /// Группа столкновений, 0–15.
    pub group: u8,
    /// Не сталкиваться с телами своей группы: соседние тела пряди перекрываются.
    pub ignore_own_group: bool,
    pub mass: f32,
    /// Насколько соединение даёт телу отклониться, градусы.
    pub swing: f32,
}

impl Default for BodyOptions {
    fn default() -> Self {
        Self {
            shape: BodyShape::Capsule,
            chain: true,
            thickness: 0.2,
            fit: false,
            group: 0,
            ignore_own_group: true,
            mass: 1.0,
            swing: 20.0,
        }
    }
}

/// Номера созданного.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Built {
    pub bodies: Vec<usize>,
    pub joints: Vec<usize>,
}

fn bone_at(pmx: &Pmx, index: i32) -> Option<usize> {
    usize::try_from(index).ok().filter(|i| *i < pmx.bones.len())
}

/// Откуда и докуда идёт кость: до кости, на которую указывает хвост, до конца
/// смещения хвоста, а если хвоста нет — до первой кости-потомка.
fn segment(pmx: &Pmx, index: usize) -> (Vec3, Vec3) {
    let bone = &pmx.bones[index];
    let head = Vec3::from(bone.position);
    let tail = if bone.flags.contains(BoneFlags::TAIL_IS_BONE) {
        bone_at(pmx, bone.tail_bone).map_or(head, |t| pmx.bones[t].position.into())
    } else {
        head + Vec3::from(bone.tail_offset)
    };
    if (tail - head).length() > 1e-4 {
        return (head, tail);
    }
    let child = pmx.bones.iter().find(|b| b.parent == index as i32 && (Vec3::from(b.position) - head).length() > 1e-4);
    (head, child.map_or(head, |b| b.position.into()))
}

/// Насколько от оси кости отстоят её вершины: почти все, кроме самых далёких
/// (складка или бант не должны раздувать тело).
fn radius_from_mesh(pmx: &Pmx, bone: usize, head: Vec3, axis: Vec3) -> Option<f32> {
    let mut far: Vec<f32> = pmx
        .vertices
        .iter()
        .filter(|v| crate::weights::weight_of(&v.skinning, bone as i32) >= 0.5)
        .map(|v| (Vec3::from(v.position) - head).reject_from_normalized(axis).length())
        .filter(|d| d.is_finite())
        .collect();
    if far.len() < 3 {
        return None;
    }
    far.sort_by(f32::total_cmp);
    Some(far[far.len() * 4 / 5])
}

/// Создать по телу на каждую кость из `bones`. Тело лежит вдоль кости, от её
/// начала до конца, и названо её именем. Новые тела и соединения встают в
/// конец своих списков, так что прежние номера не сдвигаются.
pub fn bodies_for_bones(pmx: &mut Pmx, bones: &[usize], options: &BodyOptions) -> Built {
    let mut chosen: Vec<usize> = bones.iter().copied().filter(|&i| i < pmx.bones.len()).collect();
    chosen.sort_unstable();
    chosen.dedup();
    let group = options.group.min(15);
    let mask = if options.ignore_own_group { !(1u16 << group) } else { 0xFFFF };
    let mut built = Built::default();
    // Тела идут подряд в порядке костей, поэтому номер тела известен и тогда, когда
    // родитель стоит в списке ниже своей кости и его тело ещё не создано.
    let first = pmx.rigid_bodies.len();
    let body_of = |bone: usize| chosen.binary_search(&bone).ok().map(|place| first + place);
    for &bone in &chosen {
        // Ближайший предок, для которого тело тоже создаётся: к нему тело привяжет соединение.
        let ancestor = {
            let mut current = bone;
            let mut found = None;
            for _ in 0..pmx.bones.len() {
                let Some(parent) = bone_at(pmx, pmx.bones[current].parent) else { break };
                if chosen.binary_search(&parent).is_ok() {
                    found = Some(parent);
                    break;
                }
                current = parent;
            }
            found
        };
        let (head, end) = segment(pmx, bone);
        let length = (end - head).length();
        let (shape, size, position, rotation) = if length > 1e-4 {
            // Тело стоит вдоль своей оси Y: она ложится на кость.
            let y = (end - head) / length;
            let across = y.cross(Vec3::Z);
            let x = if across.length() > 1e-3 { across.normalize() } else { y.cross(Vec3::X).normalize() };
            let rotation = matrix_euler(Mat3::from_cols(x, y, x.cross(y)));
            let measured = options.fit.then(|| radius_from_mesh(pmx, bone, head, y)).flatten();
            let radius = measured.unwrap_or(length * options.thickness).max(0.01);
            let size = match options.shape {
                // У капсулы высота — длина прямой части, без закруглений.
                BodyShape::Capsule => [radius, (length - 2.0 * radius).max(0.0), 0.0],
                BodyShape::Box => [radius, length / 2.0, radius],
                BodyShape::Sphere | BodyShape::Unknown(_) => [length / 2.0, 0.0, 0.0],
            };
            let shape = if matches!(options.shape, BodyShape::Unknown(_)) { BodyShape::Sphere } else { options.shape };
            (shape, size, (head + end) / 2.0, rotation)
        } else {
            // У кости нет длины: шар на её месте.
            (BodyShape::Sphere, [0.5, 0.0, 0.0], head, [0.0; 3])
        };
        let source = &pmx.bones[bone];
        let hangs = options.chain && ancestor.is_some();
        let body = RigidBody {
            name: source.name.clone(),
            name_en: source.name_en.clone(),
            bone: bone as i32,
            group,
            collision_mask: mask,
            shape,
            size,
            position: position.into(),
            rotation,
            mass: options.mass,
            mode: if hangs { BodyMode::Dynamic } else { BodyMode::Static },
            ..RigidBody::default()
        };
        let (name, name_en) = (source.name.clone(), source.name_en.clone());
        let index = pmx.rigid_bodies.len();
        pmx.rigid_bodies.push(body);
        built.bodies.push(index);
        if let (true, Some(parent)) = (hangs, ancestor.and_then(body_of)) {
            let swing = options.swing.max(0.0).to_radians();
            // Вокруг собственной оси пряди крутиться почти незачем.
            let limit = [swing, swing * 0.25, swing];
            built.joints.push(pmx.joints.len());
            pmx.joints.push(Joint {
                name,
                name_en,
                body_a: parent as i32,
                body_b: index as i32,
                // Соединение стоит в начале кости: там тело качается относительно предка.
                position: head.into(),
                rotation,
                angular_lower: limit.map(|v| -v),
                angular_upper: limit,
                ..Joint::default()
            });
        }
    }
    built
}

#[derive(Clone, Debug, PartialEq)]
pub struct IkOptions {
    /// Сколько костей выше по цепочке сгибает IK.
    pub links: usize,
    pub loop_count: i32,
    /// Предел поворота за один шаг, градусы.
    pub limit_angle: f32,
}

impl Default for IkOptions {
    fn default() -> Self {
        // Как у ног стандартных моделей MMD: 40 повторов, шаг 2 радиана.
        Self { links: 2, loop_count: 40, limit_angle: 2.0f32.to_degrees() }
    }
}

/// Создать кость IK, которая тянет к себе кость `end`, сгибая кости выше неё
/// по цепочке родителей. Новая кость встаёт в конец списка, на место `end`, и
/// попадает в ту же рамку. Возвращает её номер; `None`, если у кости нет родителей.
pub fn ik_for_bone(pmx: &mut Pmx, end: usize, options: &IkOptions) -> Option<usize> {
    pmx.bones.get(end)?;
    let mut links: Vec<usize> = Vec::new();
    let mut current = end;
    while links.len() < options.links.max(1) {
        let Some(parent) = bone_at(pmx, pmx.bones[current].parent).filter(|p| *p != end && !links.contains(p)) else { break };
        links.push(parent);
        current = parent;
    }
    let top = *links.last()?;
    // Кость IK не должна зависеть от цепочки, которую тянет: её родитель — корень над цепочкой.
    let mut root = None;
    let mut current = top;
    for _ in 0..pmx.bones.len() {
        let Some(parent) = bone_at(pmx, pmx.bones[current].parent) else { break };
        root = Some(parent);
        current = parent;
    }
    let target = &pmx.bones[end];
    let knee = IkLimit { lower: [-std::f32::consts::PI, 0.0, 0.0], upper: [-0.5f32.to_radians(), 0.0, 0.0] };
    let bone = Bone {
        name: format!("{}ＩＫ", target.name),
        name_en: if target.name_en.is_empty() { String::new() } else { format!("{} IK", target.name_en) },
        position: target.position,
        parent: root.map_or(NONE, |r| r as i32),
        flags: BoneFlags::ROTATABLE | BoneFlags::MOVABLE | BoneFlags::VISIBLE | BoneFlags::ENABLED | BoneFlags::IK,
        tail_offset: [0.0, 0.0, 1.0],
        ik: Ik {
            target: end as i32,
            loop_count: options.loop_count.max(1),
            limit_angle: options.limit_angle.to_radians(),
            links: links
                .iter()
                // Колено гнётся только назад — как в стандартных моделях.
                .map(|&bone| IkLink { bone: bone as i32, limit: pmx.bones[bone].name.contains("ひざ").then_some(knee) })
                .collect(),
        },
        ..Bone::default()
    };
    let new = pmx.bones.len();
    pmx.bones.push(bone);
    // Без рамки кость не получит ключей в MMD: она встаёт рядом с концом цепочки.
    for frame in &mut pmx.display_frames {
        if let Some(at) = frame.items.iter().position(|item| *item == FrameItem::Bone(end as i32)) {
            frame.items.insert(at + 1, FrameItem::Bone(new as i32));
            break;
        }
    }
    Some(new)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transform::euler_matrix;

    fn close(a: [f32; 3], b: [f32; 3]) -> bool {
        (Vec3::from(a) - Vec3::from(b)).length() < 1e-4
    }

    /// Голова и прядь из трёх костей, висящая вниз; вторая прядь из одной кости.
    fn hair() -> Pmx {
        let mut pmx = Pmx::default();
        let bone = |name: &str, parent: i32, position: [f32; 3], tail: [f32; 3]| Bone {
            name: name.into(),
            name_en: format!("{name} en"),
            parent,
            position,
            tail_offset: tail,
            ..Bone::default()
        };
        pmx.bones.push(bone("голова", -1, [0.0, 10.0, 0.0], [0.0, 1.0, 0.0]));
        pmx.bones.push(bone("прядь1", 0, [0.0, 10.0, 1.0], [0.0, -2.0, 0.0]));
        pmx.bones.push(bone("прядь2", 1, [0.0, 8.0, 1.0], [0.0, -2.0, 0.0]));
        pmx.bones.push(bone("прядь3", 2, [0.0, 6.0, 1.0], [0.0, 0.0, 0.0]));
        pmx.bones.push(bone("бант", 0, [2.0, 10.0, 0.0], [3.0, 0.0, 0.0]));
        pmx
    }

    #[test]
    fn a_strand_becomes_a_hanging_chain() {
        let mut pmx = hair();
        let built = bodies_for_bones(&mut pmx, &[3, 1, 2, 4, 1, 99], &BodyOptions { group: 3, ..BodyOptions::default() });
        assert_eq!(built, Built { bodies: vec![0, 1, 2, 3], joints: vec![0, 1] });

        let names: Vec<&str> = pmx.rigid_bodies.iter().map(|b| b.name.as_str()).collect();
        assert_eq!(names, ["прядь1", "прядь2", "прядь3", "бант"]);
        let modes: Vec<BodyMode> = pmx.rigid_bodies.iter().map(|b| b.mode).collect();
        // Верх пряди и бант следуют за костями: выше них в выборе никого нет.
        assert_eq!(modes, [BodyMode::Static, BodyMode::Dynamic, BodyMode::Dynamic, BodyMode::Static]);

        let first = &pmx.rigid_bodies[0];
        assert_eq!((first.bone, first.group, first.collision_mask, first.shape), (1, 3, !(1 << 3), BodyShape::Capsule));
        assert!(close(first.position, [0.0, 9.0, 1.0]), "тело — посередине кости: {:?}", first.position);
        assert!(close(first.size, [0.4, 1.2, 0.0]), "{:?}", first.size);
        assert!((euler_matrix(first.rotation).y_axis - Vec3::NEG_Y).length() < 1e-4, "ось тела лежит вдоль кости");
        // У последней кости пряди длины нет: на её месте шар.
        assert_eq!((pmx.rigid_bodies[2].shape, pmx.rigid_bodies[2].position), (BodyShape::Sphere, [0.0, 6.0, 1.0]));
        // Бант лежит горизонтально.
        assert!((euler_matrix(pmx.rigid_bodies[3].rotation).y_axis - Vec3::X).length() < 1e-4);
        assert!((euler_matrix(pmx.rigid_bodies[3].rotation).determinant() - 1.0).abs() < 1e-4);

        let joint = &pmx.joints[0];
        assert_eq!((joint.name.as_str(), joint.body_a, joint.body_b), ("прядь2", 0, 1));
        assert!(close(joint.position, [0.0, 8.0, 1.0]), "соединение стоит в начале кости");
        assert!(joint.angular_upper[0] > 0.3 && joint.angular_lower[0] < -0.3 && joint.linear_upper == [0.0; 3]);
        assert_eq!((pmx.joints[1].body_a, pmx.joints[1].body_b), (1, 2));
        assert!(check(&pmx).iter().all(|issue| issue.severity != Severity::Error), "{:?}", check(&pmx));
    }

    #[test]
    fn thickness_can_be_measured_by_the_mesh() {
        let mut pmx = hair();
        for (x, z) in [(0.3, 1.0), (-0.3, 1.0), (0.0, 1.3), (0.0, 0.7), (0.3, 1.0), (0.0, 5.0)] {
            pmx.vertices.push(Vertex { position: [x, 9.0, z], skinning: Skinning::Bdef1 { bone: 1 }, ..Vertex::default() });
        }
        let options = BodyOptions { fit: true, ..BodyOptions::default() };
        bodies_for_bones(&mut pmx, &[1, 2], &options);
        assert!((pmx.rigid_bodies[0].size[0] - 0.3).abs() < 1e-5, "{:?}", pmx.rigid_bodies[0].size);
        assert!((pmx.rigid_bodies[1].size[0] - 0.4).abs() < 1e-5, "у кости без вершин — доля длины");
    }

    #[test]
    fn without_a_chain_every_body_follows_its_bone() {
        let mut pmx = hair();
        let options = BodyOptions { chain: false, shape: BodyShape::Box, ignore_own_group: false, ..BodyOptions::default() };
        let built = bodies_for_bones(&mut pmx, &[1, 2], &options);
        assert_eq!((built.bodies.len(), built.joints.len()), (2, 0));
        assert!(pmx.rigid_bodies.iter().all(|b| b.mode == BodyMode::Static && b.collision_mask == 0xFFFF));
        assert!(close(pmx.rigid_bodies[0].size, [0.4, 1.0, 0.4]));
    }

    #[test]
    fn an_ik_bone_pulls_the_end_of_a_leg() {
        let mut pmx = Pmx::default();
        for (name, parent, y) in [("センター", -1, 10.0), ("左足", 0, 9.0), ("左ひざ", 1, 5.0), ("左足首", 2, 1.0)] {
            pmx.bones.push(Bone { name: name.into(), parent, position: [1.0, y, 0.0], ..Bone::default() });
        }
        pmx.display_frames.push(DisplayFrame {
            name: "足".into(),
            items: vec![FrameItem::Bone(3), FrameItem::Bone(2)],
            ..DisplayFrame::default()
        });
        let new = ik_for_bone(&mut pmx, 3, &IkOptions::default()).unwrap();
        assert_eq!(new, 4);
        let bone = &pmx.bones[4];
        assert_eq!((bone.name.as_str(), bone.parent, bone.position), ("左足首ＩＫ", 0, [1.0, 1.0, 0.0]));
        assert!(bone.flags.contains(BoneFlags::IK) && bone.flags.contains(BoneFlags::MOVABLE));
        assert_eq!((bone.ik.target, bone.ik.loop_count), (3, 40));
        assert!((bone.ik.limit_angle - 2.0).abs() < 1e-5);
        assert_eq!(bone.ik.links.iter().map(|l| l.bone).collect::<Vec<_>>(), [2, 1]);
        assert!(bone.ik.links[0].limit.is_some() && bone.ik.links[1].limit.is_none(), "назад гнётся только колено");
        assert_eq!(pmx.display_frames[0].items, [FrameItem::Bone(3), FrameItem::Bone(4), FrameItem::Bone(2)]);
        assert!(check(&pmx).iter().all(|issue| issue.severity != Severity::Error), "{:?}", check(&pmx));

        // Цепочка короче, чем просили: в звенья идут все, кто есть. У корня звеньев нет вовсе.
        let short = ik_for_bone(&mut pmx, 1, &IkOptions { links: 5, ..IkOptions::default() }).unwrap();
        assert_eq!((pmx.bones[short].ik.links.len(), pmx.bones[short].parent), (1, -1));
        assert_eq!(ik_for_bone(&mut pmx, 0, &IkOptions::default()), None);
        assert_eq!(ik_for_bone(&mut pmx, 99, &IkOptions::default()), None);
    }
}
