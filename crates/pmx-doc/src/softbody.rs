//! Мягкие тела PMX 2.1: создание по материалу, закреплённые вершины и якоря.

use std::collections::BTreeSet;

use mmd_format::pmx::*;

/// Заготовка параметров под вид ткани.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preset {
    Cloth,
    /// Плотная ткань: меньше тянется и дольше сохраняет форму.
    Stiff,
    Rope,
    /// Упругий объём: шар, желе.
    Jelly,
}

pub const PRESETS: [(Preset, &str); 4] =
    [(Preset::Cloth, "ткань"), (Preset::Stiff, "плотная ткань"), (Preset::Rope, "верёвка"), (Preset::Jelly, "упругий объём")];

/// Подставить параметры заготовки, не трогая имени, материала и креплений.
pub fn apply_preset(body: &mut SoftBody, preset: Preset) {
    let base = SoftBody::default();
    let kept = SoftBody {
        name: body.name.clone(),
        name_en: body.name_en.clone(),
        material: body.material,
        group: body.group,
        collision_mask: body.collision_mask,
        anchors: std::mem::take(&mut body.anchors),
        pins: std::mem::take(&mut body.pins),
        ..base
    };
    *body = match preset {
        Preset::Cloth => SoftBody { flags: SoftBodyFlags::B_LINK, lst: 0.6, p_it: 2, dp: 0.01, ..kept },
        Preset::Stiff => SoftBody { flags: SoftBodyFlags::B_LINK, bending_link_distance: 3, p_it: 6, dp: 0.02, ..kept },
        Preset::Rope => SoftBody { shape: SoftBodyShape::Rope, p_it: 4, dp: 0.01, ..kept },
        Preset::Jelly => SoftBody { flags: SoftBodyFlags::B_LINK, pr: 100.0, mt: 0.05, p_it: 4, ..kept },
    };
}

/// Шаблоны старого вида: строки того же CSV, каким копируются мягкие тела. Имя тела — название шаблона.
pub const TEMPLATES: &str = r#"SoftBody,"Объект : Твёрдый","",0,"",0,,1,2,0,0,1,1,0.05,0,1,0,0,0,0,0,0.2,0,1,0.1,1,0.7,0.1,1,0.5,0.5,0.5,0.5,0,5,0,4,1,1,1
SoftBody,"Объект : Раздавить","",0,"",0,,1,2,0,0,1,1,0.05,0,1,0,0,0,0,0,0.2,0,1,0.1,1,0.7,0.1,1,0.5,0.5,0.5,0.5,0,1,0,4,0.1,1,1
SoftBody,"Ткань : Мягкий","",0,"",0,,0,2,0,0,0,1,0.05,0,1,0,0,0,0,0,0.2,0,1,0.1,1,0.7,0.1,1,0.5,0.5,0.5,0.5,0,1,0,4,0.2,1,1
SoftBody,"Ткань : Твёрдый","",0,"",0,,1,2,0,0,1,1,0.05,0,1,0,0,0,0,0,0.2,0,1,0.1,1,0.7,0.1,1,0.5,0.5,0.5,0.5,0,3,0,4,1,1,1
SoftBody,"Ткань : Падение","",0,"",0,,1,2,0,0,0,1,0.05,1,1,0,0.0003,0.004,0,0,0.2,0,1,0.1,1,0.7,0.1,1,0.5,0.5,0.5,0.5,0,1,0,4,1,1,1
SoftBody,"Верёвка : Мягкий","",0,"",0,,0,2,0,0,0,1,0.05,0,1,0,0,0,0,0,0.2,0,1,0.1,1,0.7,0.1,1,0.5,0.5,0.5,0.5,0,1,0,4,0.3,1,1
SoftBody,"Верёвка : Твёрдый","",0,"",0,,0,2,0,0,0,1,0.05,0,1,0,0,0,0,0,0.2,0,1,0.1,1,0.7,0.1,1,0.5,0.5,0.5,0.5,0,5,0,4,1,1,1
"#;

/// Перенести настройки, не трогая имени, вида, материала, массы, групп и креплений.
pub fn copy_config(from: &SoftBody, to: &mut SoftBody) {
    *to = SoftBody {
        name: std::mem::take(&mut to.name),
        name_en: std::mem::take(&mut to.name_en),
        shape: to.shape,
        material: to.material,
        group: to.group,
        collision_mask: to.collision_mask,
        total_mass: to.total_mass,
        margin: to.margin,
        aero_model: to.aero_model,
        anchors: std::mem::take(&mut to.anchors),
        pins: std::mem::take(&mut to.pins),
        ..from.clone()
    };
}

/// Новое мягкое тело на материале.
pub fn create(pmx: &mut Pmx, material: usize, preset: Preset) -> Option<usize> {
    let name = pmx.materials.get(material)?.name.clone();
    let name = crate::primitive::free_name(&name, pmx.soft_bodies.iter().map(|b| b.name.as_str()));
    let mut body = SoftBody { name, material: material as i32, ..SoftBody::default() };
    apply_preset(&mut body, preset);
    pmx.soft_bodies.push(body);
    Some(pmx.soft_bodies.len() - 1)
}

/// Вершины материала мягкого тела.
pub fn vertices(pmx: &Pmx, body: usize) -> Vec<usize> {
    let material = pmx.soft_bodies.get(body).and_then(|b| usize::try_from(b.material).ok());
    material.map(|m| crate::ops::uv::material_vertices(pmx, m)).unwrap_or_default()
}

/// Закрепить выбранные вершины (`on`) или отпустить их. Чужие материалу
/// вершины пропускаются. Возвращает число изменений.
pub fn pin(pmx: &mut Pmx, body: usize, chosen: &[usize], on: bool) -> usize {
    let own: BTreeSet<usize> = vertices(pmx, body).into_iter().collect();
    let Some(soft) = pmx.soft_bodies.get_mut(body) else { return 0 };
    let before = soft.pins.len();
    if on {
        let mut have: BTreeSet<u32> = soft.pins.iter().copied().collect();
        soft.pins.extend(chosen.iter().filter(|v| own.contains(v)).map(|v| *v as u32).filter(|v| have.insert(*v)));
        soft.pins.len() - before
    } else {
        let gone: BTreeSet<u32> = chosen.iter().map(|v| *v as u32).collect();
        soft.pins.retain(|v| !gone.contains(v));
        before - soft.pins.len()
    }
}

/// Привязать выбранные вершины к твёрдому телу.
pub fn anchor(pmx: &mut Pmx, body: usize, rigid: usize, chosen: &[usize], near: bool) -> usize {
    let own: BTreeSet<usize> = vertices(pmx, body).into_iter().collect();
    if rigid >= pmx.rigid_bodies.len() {
        return 0;
    }
    let Some(soft) = pmx.soft_bodies.get_mut(body) else { return 0 };
    let mut added = 0;
    for &vertex in chosen.iter().filter(|v| own.contains(v)) {
        let anchor = SoftBodyAnchor { rigid_body: rigid as i32, vertex: vertex as u32, near };
        if !soft.anchors.iter().any(|a| a.rigid_body == anchor.rigid_body && a.vertex == anchor.vertex) {
            soft.anchors.push(anchor);
            added += 1;
        }
    }
    added
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_soft_body_is_created_pinned_and_anchored() {
        let mut pmx = Pmx::default();
        pmx.vertices.resize(5, Vertex::default());
        pmx.faces = vec![0, 1, 2, 2, 1, 3];
        pmx.materials.push(Material { name: "плащ".into(), index_count: 6, ..Material::default() });
        pmx.rigid_bodies.push(RigidBody::default());
        assert_eq!(create(&mut pmx, 0, Preset::Cloth), Some(0));
        assert_eq!(create(&mut pmx, 9, Preset::Cloth), None);
        assert_eq!(vertices(&pmx, 0), [0, 1, 2, 3]);
        assert_eq!(pin(&mut pmx, 0, &[0, 1, 4], true), 2, "вершина 4 — не из этого материала");
        assert_eq!((pin(&mut pmx, 0, &[0], true), pin(&mut pmx, 0, &[0], false)), (0, 1));
        assert_eq!((anchor(&mut pmx, 0, 0, &[2, 3], true), anchor(&mut pmx, 0, 7, &[2], true)), (2, 0));
        apply_preset(&mut pmx.soft_bodies[0], Preset::Rope);
        let soft = &pmx.soft_bodies[0];
        assert_eq!((soft.shape, soft.name.as_str(), soft.pins.len(), soft.anchors.len()), (SoftBodyShape::Rope, "плащ", 1, 2));
    }
}
