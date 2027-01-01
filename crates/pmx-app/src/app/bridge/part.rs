//! Правка плагина: он присылает всю модель, какой её помнит, и называет то, что изменил.

use mmd_format::pmx::{BoneFlags, Pmx};

/// Взять из `from` названные элементы, а без номеров — весь список.
fn put<T: Clone>(to: &mut Vec<T>, from: &[T], picked: Option<&[usize]>) {
    let Some(picked) = picked else { return *to = from.to_vec() };
    for &i in picked {
        if let (Some(to), Some(from)) = (to.get_mut(i), from.get(i)) {
            to.clone_from(from);
        }
    }
}

/// Граней у материалов столько, сколько в общем списке, и все стоят на своих вершинах.
fn sound(p: &Pmx) -> bool {
    let own: i64 = p.materials.iter().map(|m| i64::from(m.index_count)).sum();
    own == p.faces.len() as i64 && p.faces.iter().all(|v| (*v as usize) < p.vertices.len())
}

/// Нынешняя модель, в которой из `next` взято только `kind`. Остальное человек мог изменить уже после того,
/// как плагин прочитал модель. Если часть к нынешней модели не подходит, берётся вся модель плагина.
pub(super) fn merged(now: &Pmx, next: Pmx, kind: &str, picked: Option<&[usize]>) -> Pmx {
    let mut p = now.clone();
    match kind {
        "header" => p.header = next.header.clone(),
        "info" => p.info = next.info.clone(),
        "vertices" => put(&mut p.vertices, &next.vertices, picked),
        "faces" => {
            p.faces.clone_from(&next.faces);
            p.materials.iter_mut().zip(&next.materials).for_each(|(m, from)| m.index_count = from.index_count);
        }
        "materials" => {
            p.textures.clone_from(&next.textures);
            put(&mut p.materials, &next.materials, picked);
            if p.materials.len() == now.materials.len() {
                p.materials.iter_mut().zip(&now.materials).for_each(|(m, was)| m.index_count = was.index_count);
            } else {
                p.faces.clone_from(&next.faces);
            }
        }
        "bones" => put(&mut p.bones, &next.bones, picked),
        // Прежний вид модели держит цепочки IK отдельно от костей и отдаёт их всегда все.
        "chains" => {
            put(&mut p.bones, &next.bones, picked);
            for (b, from) in p.bones.iter_mut().zip(&next.bones).filter(|(_, from)| from.flags.contains(BoneFlags::IK)) {
                b.flags.set(BoneFlags::IK, true);
                b.ik.clone_from(&from.ik);
            }
        }
        "morphs" => put(&mut p.morphs, &next.morphs, picked),
        "frames" => p.display_frames.clone_from(&next.display_frames),
        "bodies" => put(&mut p.rigid_bodies, &next.rigid_bodies, picked),
        "joints" => put(&mut p.joints, &next.joints, picked),
        "soft" => put(&mut p.soft_bodies, &next.soft_bodies, picked),
        "none" => {}
        _ => return next,
    }
    if sound(&p) || !sound(now) { p } else { next }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mmd_format::pmx::{Bone, Material, RigidBody, Vertex};

    fn model() -> Pmx {
        let material = |name: &str| Material { name: name.into(), index_count: 3, ..Material::default() };
        Pmx {
            vertices: vec![Vertex::default(); 3],
            faces: vec![0, 1, 2, 2, 1, 0],
            materials: vec![material("а"), material("б")],
            bones: vec![Bone::default(); 2],
            rigid_bodies: vec![RigidBody::default(); 2],
            ..Pmx::default()
        }
    }

    #[test]
    fn only_the_named_part_is_taken() {
        let mut now = model();
        // Это человек изменил, пока окно плагина было открыто.
        now.bones[0].name = "моё".into();
        now.materials[1].name = "моё".into();
        let mut next = model();
        next.materials[0].name = "плагин".into();
        next.rigid_bodies[1].name = "плагин".into();
        let names = |p: &Pmx| [&p.bones[0].name, &p.materials[0].name, &p.materials[1].name, &p.rigid_bodies[1].name].map(Clone::clone);
        let take = |kind: &str, picked: Option<&[usize]>| names(&merged(&now, next.clone(), kind, picked));
        assert_eq!(take("materials", Some(&[0, 99])), ["моё", "плагин", "моё", ""]);
        assert_eq!(take("materials", None), ["моё", "плагин", "б", ""]);
        assert_eq!(take("bodies", None), ["моё", "а", "моё", "плагин"]);
        assert_eq!(take("none", None), names(&now));
        assert_eq!(take("all", None), names(&next));
    }

    #[test]
    fn a_part_that_does_not_fit_brings_the_whole_model() {
        let mut now = model();
        now.vertices.push(Vertex::default());
        now.faces.extend([1, 2, 3]);
        now.materials[1].index_count += 3;
        // Граней в нынешней модели больше: материалы плагина без них остались бы пустыми.
        let mut next = model();
        next.materials.push(Material::default());
        let whole = merged(&now, next.clone(), "materials", None);
        assert!(sound(&whole));
        assert_eq!(whole.materials.len(), 3);
        // Вершин стало меньше, чем нужно граням.
        next.vertices.truncate(3);
        assert_eq!(merged(&now, next.clone(), "vertices", None), next);
        // Грани приходят вместе со счётом у материалов.
        let mut more = now.clone();
        more.faces.extend([0, 1, 2]);
        more.materials[0].index_count += 3;
        assert!(sound(&merged(&now, more, "faces", None)));
    }
}
