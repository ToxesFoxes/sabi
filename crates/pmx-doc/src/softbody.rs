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

/// Мягкое тело с теми значениями, с какими его создаёт PMX Editor.
pub fn fresh() -> SoftBody {
    SoftBody { flags: SoftBodyFlags::B_LINK | SoftBodyFlags::LINK_CROSS, margin: 0.05, ..SoftBody::default() }
}

/// Строка файла шаблонов: имя и настройки тела, а всё остальное как у нового.
pub fn template(body: &SoftBody) -> String {
    let mut own = SoftBody { name: body.name.clone(), ..fresh() };
    copy_config(body, &mut own);
    let text = crate::csv::rows(&Pmx { soft_bodies: vec![own], ..Pmx::default() }, crate::ops::List::SoftBodies, &[0]);
    text.lines().filter(|line| !line.starts_with(';')).collect()
}

/// Убрать повторы анкеров с тем же телом и вершиной: остаётся первый.
pub fn tidy_anchors(body: &mut SoftBody) {
    let mut seen = BTreeSet::new();
    body.anchors.retain(|a| seen.insert((a.rigid_body, a.vertex)));
}

/// Закреплённые вершины по порядку, без повторов и без тех, что уже держит анкер.
pub fn tidy_pins(body: &mut SoftBody) {
    let pins: BTreeSet<u32> = body.pins.iter().copied().collect();
    body.pins = pins.into_iter().filter(|v| body.anchors.iter().all(|a| a.vertex != *v)).collect();
}

/// Закрепить вершины, как PMX Editor: список приводится в порядок, а вершины не из материала тела убираются,
/// в том числе закреплённые раньше. Возвращает, сколько их убрано. Тело без материала не меняется.
pub fn pin_classic(pmx: &mut Pmx, body: usize, chosen: &[usize]) -> usize {
    let has_material = pmx.soft_bodies.get(body).is_some_and(|b| usize::try_from(b.material).is_ok_and(|m| m < pmx.materials.len()));
    if !has_material {
        return 0;
    }
    let own: BTreeSet<usize> = vertices(pmx, body).into_iter().collect();
    let soft = &mut pmx.soft_bodies[body];
    soft.pins.extend(chosen.iter().map(|v| *v as u32));
    tidy_pins(soft);
    let all = soft.pins.len();
    soft.pins.retain(|v| own.contains(&(*v as usize)));
    all - soft.pins.len()
}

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

    #[test]
    fn the_old_editor_keeps_pins_and_anchors_tidy() {
        let mut pmx = Pmx { vertices: vec![Vertex::default(); 6], faces: vec![0, 1, 2, 2, 1, 3], ..Pmx::default() };
        pmx.materials.push(Material { index_count: 6, ..Material::default() });
        let anchor = |rigid_body, vertex, near| SoftBodyAnchor { rigid_body, vertex, near };
        let anchors = vec![anchor(0, 3, false), anchor(1, 3, false), anchor(0, 3, true)];
        pmx.soft_bodies = vec![SoftBody { material: 0, pins: vec![5, 2], anchors, ..fresh() }, SoftBody { pins: vec![5, 2], ..fresh() }];
        tidy_anchors(&mut pmx.soft_bodies[0]);
        assert_eq!(pmx.soft_bodies[0].anchors, [anchor(0, 3, false), anchor(1, 3, false)]);
        // Вершины 5 и 4 — не из материала, вершину 3 держит анкер.
        assert_eq!(pin_classic(&mut pmx, 0, &[4, 3, 1, 0, 1]), 2);
        assert_eq!(pmx.soft_bodies[0].pins, [0, 1, 2]);
        assert_eq!((pin_classic(&mut pmx, 1, &[0]), pmx.soft_bodies[1].pins.as_slice()), (0, &[5, 2][..]), "материала нет");
    }

    #[test]
    fn a_template_holds_only_the_name_and_the_settings() {
        let pins = vec![1];
        let body =
            SoftBody {
                name: "плащ".into(), name_en: "cape".into(), material: 3, total_mass: 9.0, aero_model: 2, dp: 0.5, pins, ..fresh()
            };
        let text = template(&body);
        assert_eq!(text.lines().count(), 1);
        let mut pmx = Pmx::default();
        crate::csv::paste(&mut pmx, &text, Some(crate::ops::List::SoftBodies));
        assert_eq!(pmx.soft_bodies, [SoftBody { name: "плащ".into(), aero_model: 2, dp: 0.5, ..fresh() }]);
    }
}
