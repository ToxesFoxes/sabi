//! Помощник по проверкам: для каждого замечания — что оно значит для
//! человека и чем его исправить.

use std::collections::BTreeSet;

use mmd_format::pmx::*;

use crate::ops::{self, List, batch, mesh, shape};
use crate::{cleanup, frames, names};

/// Совет по замечанию.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Advice {
    /// Чем это грозит, простыми словами.
    pub why: &'static str,
    /// Что сделает исправление; `None` — исправить может только человек.
    pub fix: Option<&'static str>,
}

/// Совет по коду замечания.
pub fn advice(code: &str) -> Advice {
    let (why, fix) = match code {
        "header.version_too_low" => ("Файл не сохранится: в PMX 2.0 таких возможностей нет.", "Поднять версию до 2.1"),
        "header.uv_truncated" => ("Часть дополнительных UV пропадёт при сохранении.", "Записывать все заполненные UV"),
        "vertex.non_finite" => ("MMD может не открыть модель или показать «взорванную» сетку.", "Заменить нечисловые значения нулями"),
        "vertex.bone_out_of_range" => ("MMD падает на вершине без кости.", "Привязать такие вершины к имеющейся кости"),
        "vertex.weight_sum" | "vertex.weight_range" => ("Вершина уезжает к началу координат при движении.", "Привести веса к сумме 1"),
        "vertex.zero_normal" => ("Такие места будут чёрными или слишком светлыми.", "Посчитать нормали заново"),
        "vertex.qdef" => ("MMD не умеет QDEF: вершины останутся на месте.", "Перевести в обычную привязку"),
        "vertex.sdef_bones" => {
            ("SDEF рассчитан на сгиб между соседними костями: здесь он может дать вмятину.", "Перевести в обычную привязку")
        }
        "texture.unused" => ("Лишний груз: на вид не влияет.", "Удалить неиспользуемые текстуры"),
        "vertex.unused" => ("Лишний груз: на вид не влияет.", "Удалить вершины без граней"),
        "face.not_triangles" | "material.index_total" | "material.bad_index_count" => {
            ("MMD может не открыть модель: границы материалов не сходятся.", "Собрать границы материалов заново")
        }
        "face.vertex_out_of_range" => ("MMD падает на такой грани.", "Удалить такие грани"),
        "face.degenerate" => ("На вид не влияет, но портит расчёт нормалей.", "Удалить вырожденные грани"),
        "material.texture_out_of_range" | "material.sphere_out_of_range" | "material.toon_out_of_range" => {
            ("Материал ссылается в никуда.", "Снять такие ссылки")
        }
        "material.shared_toon_range" | "material.sphere_mode" => {
            ("Значения нет в формате, программы поймут его по-разному.", "Поставить обычное значение")
        }
        "material.non_finite" => ("Материал может пропасть с экрана.", "Поставить обычные значения"),
        "bone.none" => ("Модель без костей MMD не примет.", "Добавить кость «センター»"),
        "bone.non_finite" => ("Кость уводит за собой всю модель.", "Поставить обычные значения"),
        "bone.parent_out_of_range" | "bone.parent_self" | "bone.parent_cycle" => {
            ("MMD зависает или падает на такой цепочке костей.", "Снять неверного родителя")
        }
        "bone.parent_order" => ("Кость считается раньше родителя и отстаёт на кадр.", "Упорядочить кости"),
        "bone.tail_out_of_range" => ("Кость рисуется неверно.", "Снять неверный хвост"),
        "bone.inherit_out_of_range" | "bone.inherit_self" => ("Наследовать не от кого.", "Выключить наследование"),
        "bone.inherit_cycle" => ("Кости наследуют друг от друга по кругу: поза зависит от порядка расчёта.", "Разорвать кольцо"),
        "bone.zero_axis" => ("Кость с нулевой осью нельзя повернуть.", "Снять фиксированную ось"),
        "bone.ik_target_out_of_range" | "bone.ik_no_links" => ("Такой IK ничего не двигает.", "Выключить IK"),
        "bone.ik_link_out_of_range" | "bone.ik_link_loop" => ("Неверное звено ломает расчёт IK.", "Убрать неверные звенья"),
        "morph.group_self" | "morph.group_nested" => ("MMD не применяет группу внутри группы.", "Убрать такие строки"),
        "morph.uv_channel" => ("Морф меняет UV, которых в модели нет.", "Добавить модели недостающие UV"),
        "morph.material_op" => ("Действие морфа неизвестно.", "Считать его умножением"),
        "morph.ref_out_of_range" => ("MMD может упасть, когда морф включат.", "Убрать неверные строки"),
        "morph.panel" => ("Морф может не появиться в MMD.", "Перенести в панель «Прочее»"),
        "frame.no_root" | "frame.no_exp" | "frame.extra_system" | "frame.bone_repeated" | "frame.morph_repeated" => {
            ("В MMD кости и морфы задвоятся или пропадут из списка.", "Почистить рамки")
        }
        "frame.ref_out_of_range" => ("MMD падает на таком элементе рамки.", "Убрать неверные элементы"),
        "frame.empty" => ("Пустая строка в списке MMD.", "Удалить пустые рамки"),
        "frame.bone_missing" => ("Эти кости нельзя будет анимировать.", "Собрать их в рамку «その他»"),
        "frame.morph_missing" => ("Этими морфами нельзя будет пользоваться.", "Добавить их в рамку «表情»"),
        "body.bone_out_of_range" => ("Тело ни за чем не следует.", "Отвязать тело от несуществующей кости"),
        "body.non_finite" | "joint.non_finite" => ("Физика «взрывается»: модель разлетается.", "Поставить обычные значения"),
        "body.group_range" | "body.shape" | "body.mode" | "joint.kind" => ("Значения нет в формате.", "Поставить обычное значение"),
        "body.mass" => ("Тело без массы физика двигать не умеет.", "Поставить массу 1"),
        "joint.body_out_of_range" | "joint.same_body" => ("Такое соединение роняет физику MMD.", "Удалить такие соединения"),
        "softbody.material_out_of_range" => ("Мягкому телу не из чего сделать ткань.", "Удалить такие мягкие тела"),
        "softbody.ref_out_of_range" => ("Крепление ссылается в никуда.", "Убрать неверные крепления"),
        _ if code.ends_with(".empty_name") => ("По имени объект находят движения и другие программы.", "Дать имена по номерам"),
        _ if code.ends_with(".duplicate_name") => ("Движение найдёт только первый из одноимённых.", "Сделать имена разными"),
        "bone.motion_name" | "morph.motion_name" => {
            return Advice {
                why: "Движения узнают объект по короткому японскому имени: записать для него анимацию MMD не сможет.",
                fix: None,
            };
        }
        "body.no_bone" => {
            return Advice {
                why: "Такое тело ничего не двигает и ни за чем не следует.", fix: None
            };
        }
        "body.overlap" => {
            return Advice {
                why: "Тела выталкивают друг друга, и волосы или юбка дрожат. Разведите их или снимите столкновение их групп.",
                fix: None,
            };
        }
        "joint.static_pair" => {
            return Advice {
                why: "Оба тела следуют за костями: соединение ничего не делает.", fix: None
            };
        }
        "morph.empty" => {
            return Advice {
                why: "Обычно это разделители списка: трогать их не нужно.", fix: None
            };
        }
        _ => return Advice { why: "", fix: None },
    };
    Advice { why, fix: Some(fix) }
}

fn list_of(code: &str) -> Option<List> {
    Some(match code.split('.').next()? {
        "material" => List::Materials,
        "bone" => List::Bones,
        "morph" => List::Morphs,
        "body" => List::Bodies,
        "joint" => List::Joints,
        _ => return None,
    })
}

fn tame<const N: usize>(values: &mut [f32; N], default: f32) {
    values.iter_mut().filter(|v| !v.is_finite()).for_each(|v| *v = default);
}

/// Исправить все замечания с этим кодом. Возвращает `false`, если такого
/// исправления нет.
pub fn fix(pmx: &mut Pmx, code: &str) -> bool {
    let (vertices, bones, materials) = (pmx.vertices.len(), pmx.bones.len(), pmx.materials.len());
    let (morphs, bodies, textures) = (pmx.morphs.len(), pmx.rigid_bodies.len(), pmx.textures.len());
    let sound = |index: i32, count: usize| usize::try_from(index).is_ok_and(|i| i < count);
    match code {
        "header.version_too_low" => pmx.header.version = 2.1,
        "header.uv_truncated" => {
            let used = (0..4).rev().find(|c| pmx.vertices.iter().any(|v| v.additional_uv[*c] != [0.0; 4]));
            pmx.header.additional_uv_count = used.map_or(0, |c| c as u8 + 1);
        }
        "morph.uv_channel" => {
            let used =
                pmx.morphs.iter().filter_map(|m| if let MorphOffsets::Uv { channel, .. } = m.offsets { Some(channel) } else { None });
            pmx.header.additional_uv_count = used.max().unwrap_or(0).max(pmx.header.additional_uv_count).min(4);
        }
        "vertex.non_finite" => {
            for v in &mut pmx.vertices {
                tame(&mut v.position, 0.0);
                tame(&mut v.normal, 0.0);
                tame(&mut v.uv, 0.0);
                if !v.edge_scale.is_finite() {
                    v.edge_scale = 1.0;
                }
                if v.skinning.influences().1.iter().any(|w| !w.is_finite()) {
                    v.skinning = crate::weights::normalize(&v.skinning);
                }
            }
        }
        "vertex.bone_out_of_range" => {
            batch::fix_vertex_bones(pmx);
        }
        "vertex.weight_sum" | "vertex.weight_range" => {
            batch::normalize_weights(pmx);
        }
        "vertex.zero_normal" => {
            batch::fix_normals(pmx);
            // У вершины без граней считать нормаль не по чему.
            pmx.vertices.iter_mut().filter(|v| v.normal == [0.0; 3]).for_each(|v| v.normal = [0.0, 1.0, 0.0]);
        }
        "vertex.qdef" => {
            let all: Vec<usize> = (0..vertices).filter(|v| matches!(pmx.vertices[*v].skinning, Skinning::Qdef { .. })).collect();
            shape::set_qdef(pmx, &all, false);
        }
        "vertex.sdef_bones" => {
            let all: Vec<usize> = (0..vertices).collect();
            let bad: Vec<usize> = all.into_iter().filter(|v| stray_sdef(pmx, *v)).collect();
            for v in bad {
                if let Skinning::Sdef { bones, weight, .. } = pmx.vertices[v].skinning {
                    pmx.vertices[v].skinning = Skinning::Bdef2 { bones, weight };
                }
            }
        }
        "texture.unused" => {
            ops::remove_unused_textures(pmx);
        }
        "bone.inherit_cycle" => {
            while let Some(bone) = check(pmx).iter().find(|i| i.code == code).and_then(|i| i.index) {
                pmx.bones[bone].inherit_parent = NONE;
                for flag in [BoneFlags::INHERIT_ROTATION, BoneFlags::INHERIT_TRANSLATION, BoneFlags::INHERIT_LOCAL] {
                    pmx.bones[bone].flags.set(flag, false);
                }
            }
        }
        "vertex.unused" => {
            let loose = mesh::loose_vertices(pmx);
            ops::remove_vertices(pmx, &loose);
        }
        "face.not_triangles" | "material.index_total" | "material.bad_index_count" => mend_ranges(pmx),
        "face.vertex_out_of_range" => {
            let bad: Vec<usize> = mesh::triangles(pmx)
                .iter()
                .enumerate()
                .filter(|(_, t)| pmx.faces[t.start..t.start + 3].iter().any(|v| *v as usize >= vertices))
                .map(|(n, _)| n)
                .collect();
            mesh::remove_triangles(pmx, &bad);
        }
        "face.degenerate" => {
            let bad = mesh::degenerate_triangles(pmx);
            mesh::remove_triangles(pmx, &bad);
        }
        "material.texture_out_of_range" => pmx.materials.iter_mut().filter(|m| !sound(m.texture, textures)).for_each(|m| m.texture = NONE),
        "material.sphere_out_of_range" => pmx.materials.iter_mut().filter(|m| !sound(m.sphere, textures)).for_each(|m| m.sphere = NONE),
        "material.toon_out_of_range" => {
            for m in &mut pmx.materials {
                if matches!(m.toon, Toon::Texture(t) if !sound(t, textures)) {
                    m.toon = Toon::Texture(NONE);
                }
            }
        }
        "material.shared_toon_range" => {
            pmx.materials.iter_mut().filter(|m| matches!(m.toon, Toon::Shared(n) if n > 9)).for_each(|m| m.toon = Toon::Shared(0))
        }
        "material.sphere_mode" => pmx
            .materials
            .iter_mut()
            .filter(|m| matches!(m.sphere_mode, SphereMode::Unknown(_)))
            .for_each(|m| m.sphere_mode = SphereMode::None),
        "material.non_finite" => {
            for m in &mut pmx.materials {
                tame(&mut m.diffuse, 1.0);
                tame(&mut m.specular, 0.0);
                tame(&mut m.ambient, 0.5);
                tame(&mut m.edge_color, 1.0);
                m.specular_power = if m.specular_power.is_finite() { m.specular_power } else { 5.0 };
                m.edge_size = if m.edge_size.is_finite() { m.edge_size } else { 1.0 };
            }
        }
        "bone.none" => pmx.bones.extend(crate::merge::blank().bones),
        "bone.non_finite" => {
            for b in &mut pmx.bones {
                tame(&mut b.position, 0.0);
                tame(&mut b.tail_offset, 0.0);
                b.inherit_ratio = if b.inherit_ratio.is_finite() { b.inherit_ratio } else { 0.0 };
            }
        }
        "bone.parent_out_of_range" | "bone.parent_self" => {
            for (i, b) in pmx.bones.iter_mut().enumerate() {
                if b.parent == i as i32 || (b.parent != NONE && !sound(b.parent, bones)) {
                    b.parent = NONE;
                }
            }
        }
        "bone.parent_cycle" => {
            for start in 0..bones {
                let mut seen = BTreeSet::from([start]);
                let mut current = start;
                while let Some(parent) = usize::try_from(pmx.bones[current].parent).ok().filter(|p| *p < bones) {
                    if !seen.insert(parent) {
                        pmx.bones[current].parent = NONE;
                        break;
                    }
                    current = parent;
                }
            }
        }
        "bone.parent_order" => {
            // Кольцо из родителей упорядочить нельзя: сначала оно размыкается.
            fix(pmx, "bone.parent_out_of_range");
            fix(pmx, "bone.parent_cycle");
            batch::sort_bones(pmx);
        }
        "bone.tail_out_of_range" => {
            pmx.bones.iter_mut().filter(|b| b.tail_bone != NONE && !sound(b.tail_bone, bones)).for_each(|b| b.tail_bone = NONE)
        }
        "bone.inherit_out_of_range" | "bone.inherit_self" => {
            for (i, b) in pmx.bones.iter_mut().enumerate() {
                if !sound(b.inherit_parent, bones) || b.inherit_parent == i as i32 {
                    b.inherit_parent = NONE;
                    for flag in [BoneFlags::INHERIT_ROTATION, BoneFlags::INHERIT_TRANSLATION, BoneFlags::INHERIT_LOCAL] {
                        b.flags.set(flag, false);
                    }
                }
            }
        }
        "bone.zero_axis" => {
            pmx.bones.iter_mut().filter(|b| b.fixed_axis == [0.0; 3]).for_each(|b| b.flags.set(BoneFlags::FIXED_AXIS, false))
        }
        "bone.ik_target_out_of_range" | "bone.ik_no_links" => {
            for b in &mut pmx.bones {
                if b.flags.contains(BoneFlags::IK) && (!sound(b.ik.target, bones) || b.ik.links.is_empty()) {
                    b.flags.set(BoneFlags::IK, false);
                    b.ik = Ik::default();
                }
            }
        }
        "bone.ik_link_out_of_range" | "bone.ik_link_loop" => {
            for (i, b) in pmx.bones.iter_mut().enumerate() {
                let target = b.ik.target;
                b.ik.links.retain(|l| sound(l.bone, bones) && l.bone != target && l.bone != i as i32);
            }
        }
        "morph.group_self" | "morph.group_nested" => {
            let groups: BTreeSet<i32> =
                pmx.morphs.iter().enumerate().filter(|(_, m)| matches!(m.offsets, MorphOffsets::Group(_))).map(|(i, _)| i as i32).collect();
            for (i, m) in pmx.morphs.iter_mut().enumerate() {
                if let MorphOffsets::Group(rows) | MorphOffsets::Flip(rows) = &mut m.offsets {
                    rows.retain(|r| r.morph != i as i32 && !groups.contains(&r.morph));
                }
            }
        }
        "morph.material_op" => {
            for m in &mut pmx.morphs {
                if let MorphOffsets::Material(rows) = &mut m.offsets {
                    rows.iter_mut().filter(|r| matches!(r.op, MaterialOp::Unknown(_))).for_each(|r| r.op = MaterialOp::Multiply);
                }
            }
        }
        "morph.ref_out_of_range" => {
            for m in &mut pmx.morphs {
                match &mut m.offsets {
                    MorphOffsets::Group(rows) | MorphOffsets::Flip(rows) => rows.retain(|r| sound(r.morph, morphs)),
                    MorphOffsets::Vertex(rows) => rows.retain(|r| (r.vertex as usize) < vertices),
                    MorphOffsets::Uv { offsets, .. } => offsets.retain(|r| (r.vertex as usize) < vertices),
                    MorphOffsets::Bone(rows) => rows.retain(|r| sound(r.bone, bones)),
                    MorphOffsets::Material(rows) => rows.retain(|r| r.material == NONE || sound(r.material, materials)),
                    MorphOffsets::Impulse(rows) => rows.retain(|r| sound(r.rigid_body, bodies)),
                }
            }
        }
        "morph.panel" => {
            pmx.morphs.iter_mut().filter(|m| matches!(m.panel, MorphPanel::Unknown(_))).for_each(|m| m.panel = MorphPanel::Other)
        }
        "frame.no_root" | "frame.no_exp" | "frame.extra_system" | "frame.bone_repeated" | "frame.morph_repeated" => {
            frames::clean(pmx);
        }
        "frame.ref_out_of_range" => {
            for frame in &mut pmx.display_frames {
                frame.items.retain(|item| match *item {
                    FrameItem::Bone(b) => sound(b, bones),
                    FrameItem::Morph(m) => sound(m, morphs),
                });
            }
        }
        "frame.empty" => {
            frames::remove_empty(pmx);
        }
        "frame.bone_missing" => {
            let framed: BTreeSet<i32> = pmx
                .display_frames
                .iter()
                .flat_map(|f| &f.items)
                .filter_map(|i| if let FrameItem::Bone(b) = i { Some(*b) } else { None })
                .collect();
            let wanted = |b: &Bone| {
                b.flags.contains(BoneFlags::VISIBLE) && (b.flags.contains(BoneFlags::ROTATABLE) || b.flags.contains(BoneFlags::MOVABLE))
            };
            let items: Vec<FrameItem> =
                (0..bones as i32).filter(|b| !framed.contains(b) && wanted(&pmx.bones[*b as usize])).map(FrameItem::Bone).collect();
            match pmx.display_frames.iter_mut().find(|f| f.name == "その他" && !f.special) {
                Some(frame) => frame.items.extend(items),
                None => pmx.display_frames.push(DisplayFrame { name: "その他".into(), name_en: "other".into(), special: false, items }),
            }
        }
        "frame.morph_missing" => {
            if !pmx.display_frames.iter().any(|f| f.special && f.name == frames::EXP_NAME) {
                frames::clean(pmx);
            }
            batch::frame_missing_morphs(pmx);
        }
        "body.bone_out_of_range" => pmx.rigid_bodies.iter_mut().filter(|b| !sound(b.bone, bones)).for_each(|b| b.bone = NONE),
        "body.non_finite" => {
            for b in &mut pmx.rigid_bodies {
                tame(&mut b.size, 1.0);
                tame(&mut b.position, 0.0);
                tame(&mut b.rotation, 0.0);
                for (value, default) in [
                    (&mut b.mass, 1.0),
                    (&mut b.linear_damping, 0.5),
                    (&mut b.angular_damping, 0.5),
                    (&mut b.restitution, 0.0),
                    (&mut b.friction, 0.5),
                ] {
                    *value = if value.is_finite() { *value } else { default };
                }
            }
        }
        "body.group_range" => pmx.rigid_bodies.iter_mut().for_each(|b| b.group = b.group.min(15)),
        "body.shape" => {
            pmx.rigid_bodies.iter_mut().filter(|b| matches!(b.shape, BodyShape::Unknown(_))).for_each(|b| b.shape = BodyShape::Sphere)
        }
        "body.mode" => {
            pmx.rigid_bodies.iter_mut().filter(|b| matches!(b.mode, BodyMode::Unknown(_))).for_each(|b| b.mode = BodyMode::Static)
        }
        "body.mass" => pmx.rigid_bodies.iter_mut().filter(|b| b.mode != BodyMode::Static && b.mass <= 0.0).for_each(|b| b.mass = 1.0),
        "joint.body_out_of_range" => {
            let bad: Vec<usize> =
                (0..pmx.joints.len()).filter(|j| !sound(pmx.joints[*j].body_a, bodies) || !sound(pmx.joints[*j].body_b, bodies)).collect();
            ops::remove(pmx, List::Joints, &bad);
        }
        "joint.same_body" => {
            cleanup::remove_useless_joints(pmx);
        }
        "joint.non_finite" => {
            for j in &mut pmx.joints {
                for values in [
                    &mut j.position,
                    &mut j.rotation,
                    &mut j.linear_lower,
                    &mut j.linear_upper,
                    &mut j.angular_lower,
                    &mut j.angular_upper,
                    &mut j.linear_spring,
                    &mut j.angular_spring,
                ] {
                    tame(values, 0.0);
                }
            }
        }
        "joint.kind" => {
            pmx.joints.iter_mut().filter(|j| matches!(j.kind, JointKind::Unknown(_))).for_each(|j| j.kind = JointKind::Spring6Dof)
        }
        "softbody.material_out_of_range" => pmx.soft_bodies.retain(|b| sound(b.material, materials)),
        "softbody.ref_out_of_range" => {
            for b in &mut pmx.soft_bodies {
                b.anchors.retain(|a| sound(a.rigid_body, bodies) && (a.vertex as usize) < vertices);
                b.pins.retain(|p| (*p as usize) < vertices);
            }
        }
        _ if code.ends_with(".empty_name") => {
            let Some(list) = list_of(code) else { return false };
            let mut all = names::names(pmx, list, names::Language::Japanese);
            for i in 0..all.len() {
                if all[i].is_empty() {
                    all[i] = crate::primitive::free_name(&format!("№{i}"), all.iter().map(String::as_str));
                }
            }
            let _ = names::set_names(pmx, list, names::Language::Japanese, &all);
        }
        _ if code.ends_with(".duplicate_name") => {
            let Some(list) = list_of(code) else { return false };
            names::make_unique(pmx, list, names::Language::Japanese);
        }
        _ => return false,
    }
    true
}

/// Держится ли вершина через SDEF на костях, не связанных друг с другом.
fn stray_sdef(pmx: &Pmx, vertex: usize) -> bool {
    matches!(pmx.vertices[vertex].skinning, Skinning::Sdef { bones, .. } if !bones_are_near(&pmx.bones, bones[0], bones[1]))
}

/// Пересчитать границы материалов: отрицательные и дробные участки
/// выправляются, а грани, оставшиеся без материала, получают свой.
fn mend_ranges(pmx: &mut Pmx) {
    pmx.faces.truncate(pmx.faces.len() / 3 * 3);
    let mut left = pmx.faces.len() as i32;
    for m in &mut pmx.materials {
        m.index_count = (m.index_count.max(0) / 3 * 3).min(left);
        left -= m.index_count;
    }
    if left > 0 {
        let name = crate::primitive::free_name("без материала", pmx.materials.iter().map(|m| m.name.as_str()));
        pmx.materials.push(Material { name, diffuse: [0.8, 0.8, 0.8, 1.0], ambient: [0.4; 3], index_count: left, ..Material::default() });
    }
}

/// Исправить всё, что исправляется, начиная с самого опасного. Замечания уровня «заметка»
/// не трогаются: они не ошибки. Возвращает коды исправленного.
pub fn fix_all(pmx: &mut Pmx) -> Vec<&'static str> {
    let mut done: Vec<&'static str> = Vec::new();
    // Одно исправление может открыть другое замечание, поэтому проверка повторяется.
    for _ in 0..8 {
        let next = check(pmx).into_iter().find(|i| i.severity != Severity::Info && !done.contains(&i.code) && advice(i.code).fix.is_some());
        let Some(issue) = next else { break };
        let mut round: Vec<&'static str> = Vec::new();
        for issue in std::iter::once(issue).chain(check(pmx)) {
            if issue.severity != Severity::Info && !round.contains(&issue.code) && fix(pmx, issue.code) {
                round.push(issue.code);
            }
        }
        done.extend(round.into_iter().filter(|c| !done.contains(c)).collect::<Vec<_>>());
    }
    done
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Модель, в которой сломано почти всё, что умеет находить проверка.
    fn wreck() -> Pmx {
        let nan = f32::NAN;
        let mut p = Pmx::default();
        for (n, skinning) in [
            Skinning::Bdef1 { bone: 99 },
            Skinning::Bdef2 { bones: [0, 1], weight: 1.5 },
            Skinning::Bdef4 { bones: [0, 1, 2, 0], weights: [0.5, 0.1, 0.0, 0.0] },
            Skinning::Qdef { bones: [0; 4], weights: [1.0, 0.0, 0.0, 0.0] },
            Skinning::Bdef1 { bone: 0 },
        ]
        .into_iter()
        .enumerate()
        {
            p.vertices.push(Vertex { position: [n as f32, (n * n) as f32, 0.0], normal: [0.0; 3], skinning, ..Vertex::default() });
        }
        p.vertices[1].position[0] = nan;
        p.vertices[2].additional_uv[1] = [1.0; 4];
        p.faces = vec![0, 1, 2, 0, 0, 1, 2, 3, 50, 1, 2, 3, 1];
        let material = |index_count| Material { index_count, texture: 9, sphere: 9, ..Material::default() };
        p.materials =
            vec![material(3), material(-1), Material { name: "а".into(), ..material(4) }, Material { name: "а".into(), ..material(0) }];
        p.materials[0].toon = Toon::Texture(7);
        p.materials[1].toon = Toon::Shared(77);
        p.materials[2].sphere_mode = SphereMode::Unknown(9);
        p.materials[3].edge_size = nan;
        let visible = BoneFlags::ROTATABLE | BoneFlags::VISIBLE | BoneFlags::ENABLED;
        let bone = |name: &str, parent| Bone { name: name.into(), parent, flags: visible, ..Bone::default() };
        p.bones = vec![
            bone("", 3),
            bone("б", 1),
            bone("б", 55),
            bone("в", 4),
            bone("г", 3),
            bone("д", 9),
            bone("е", -1),
            bone("ж", -1),
            bone("з", -1),
            bone("и", -1),
        ];
        p.bones[0].position[1] = nan;
        p.bones[1].flags = visible | BoneFlags::TAIL_IS_BONE | BoneFlags::FIXED_AXIS;
        (p.bones[1].tail_bone, p.bones[1].fixed_axis) = (44, [0.0; 3]);
        p.bones[2].flags = visible | BoneFlags::INHERIT_ROTATION;
        p.bones[2].inherit_parent = 44;
        p.bones[3].flags = visible | BoneFlags::INHERIT_ROTATION;
        p.bones[3].inherit_parent = 3;
        for (b, from) in [(9, 5), (5, 9)] {
            p.bones[b].flags = visible | BoneFlags::INHERIT_ROTATION;
            p.bones[b].inherit_parent = from;
        }
        p.vertices[4].skinning = Skinning::Sdef { bones: [6, 7], weight: 0.5, c: [0.0; 3], r0: [0.0; 3], r1: [0.0; 3] };
        p.textures = vec!["лишняя.png".into()];
        let link = |bone| IkLink { bone, limit: None };
        for (b, target, links) in [(6, 77, vec![link(1)]), (7, 1, vec![]), (8, 1, vec![link(88), link(8), link(1)])] {
            p.bones[b].flags = visible | BoneFlags::IK;
            p.bones[b].ik = Ik { target, loop_count: 1, limit_angle: 1.0, links };
        }
        let morph = |name: &str, offsets| Morph { name: name.into(), name_en: String::new(), panel: MorphPanel::Other, offsets };
        let to = |morph| GroupOffset { morph, ratio: 1.0 };
        let paint = MaterialOffset { op: MaterialOp::Unknown(5), ..crate::morphs::neutral_material(MaterialOp::Multiply) };
        p.morphs = vec![
            morph("", MorphOffsets::Group(vec![to(0), to(1), to(66)])),
            morph("м", MorphOffsets::Group(vec![to(2)])),
            morph("м", MorphOffsets::Uv { channel: 3, offsets: vec![UvOffset { vertex: 99, offset: [0.0; 4] }] }),
            morph("н", MorphOffsets::Material(vec![paint])),
        ];
        p.morphs[3].panel = MorphPanel::Unknown(9);
        let frame = |name: &str, special, items| DisplayFrame { name: name.into(), name_en: String::new(), special, items };
        p.display_frames = vec![
            frame("Центр", true, vec![FrameItem::Bone(0), FrameItem::Bone(0)]),
            frame("пусто", false, vec![]),
            frame("Лица", true, vec![FrameItem::Morph(1), FrameItem::Morph(1), FrameItem::Bone(99)]),
        ];
        let body = |name: &str| RigidBody { name: name.into(), bone: 77, ..RigidBody::default() };
        p.rigid_bodies = vec![body(""), body("т"), body("т")];
        p.rigid_bodies[0].size[0] = nan;
        p.rigid_bodies[1] = RigidBody { group: 20, shape: BodyShape::Unknown(8), mode: BodyMode::Unknown(8), ..body("т") };
        p.rigid_bodies[2] = RigidBody { mass: 0.0, mode: BodyMode::Dynamic, ..body("т") };
        for name in ["первое", "второе"] {
            p.rigid_bodies.push(RigidBody { bone: 1, mode: BodyMode::Static, ..body(name) });
        }
        for name in ["третье", "четвёртое"] {
            p.rigid_bodies.push(RigidBody { bone: NONE, mode: BodyMode::Dynamic, collision_mask: 0xFFFF, size: [1.0; 3], ..body(name) });
        }
        p.joints = vec![
            Joint { body_a: 0, body_b: 44, ..Joint::default() },
            Joint { body_a: 1, body_b: 1, ..Joint::default() },
            Joint { body_a: 3, body_b: 4, ..Joint::default() },
            Joint { body_a: 0, body_b: 1, kind: JointKind::Unknown(9), position: [nan; 3], ..Joint::default() },
        ];
        p.soft_bodies = vec![
            SoftBody { material: 66, ..SoftBody::default() },
            SoftBody {
                material: 0,
                pins: vec![99],
                anchors: vec![SoftBodyAnchor { rigid_body: 55, vertex: 0, near: false }],
                ..SoftBody::default()
            },
        ];
        p
    }

    #[test]
    fn every_finding_has_advice_and_its_fix_removes_it() {
        let wreck = wreck();
        let codes: BTreeSet<&str> = check(&wreck).iter().map(|i| i.code).collect();
        assert!(codes.len() >= 45, "образец должен ломать почти всё: {} — {codes:?}", codes.len());
        let new = ["vertex.sdef_bones", "texture.unused", "bone.inherit_cycle", "body.no_bone", "body.overlap", "joint.static_pair"];
        assert!(new.iter().all(|c| codes.contains(c)), "{codes:?}");
        for code in codes {
            let advice = advice(code);
            assert!(!advice.why.is_empty(), "{code}: нет пояснения");
            let mut pmx = wreck.clone();
            assert_eq!(fix(&mut pmx, code), advice.fix.is_some(), "{code}");
            if advice.fix.is_some() {
                assert!(!check(&pmx).iter().any(|i| i.code == code), "{code}: замечание осталось");
            }
        }
    }

    #[test]
    fn everything_is_fixed_at_once() {
        let mut pmx = wreck();
        let done = fix_all(&mut pmx);
        let left: Vec<_> = check(&pmx).into_iter().filter(|i| i.severity != Severity::Info).collect();
        assert!(left.is_empty(), "осталось: {left:?}\nисправлено: {done:?}");
        assert_eq!(Pmx::from_bytes(&pmx.to_bytes().unwrap()).unwrap(), pmx);
        let again = pmx.clone();
        assert!(fix_all(&mut pmx).is_empty());
        assert_eq!(pmx, again, "здоровую модель помощник не трогает");
    }
}
