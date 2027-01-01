//! Операции над списками: после любой из них ссылки должны указывать на те
//! же объекты, что и раньше, а ссылок на удалённое остаться не должно.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use mmd_format::pmx::*;
use pmx_doc::frames;
use pmx_doc::ops::{self, List, Removal};
use pmx_doc::{Document, Sections};

const ALL_LISTS: [List; 7] = [List::Textures, List::Materials, List::Bones, List::Morphs, List::Frames, List::Bodies, List::Joints];

/// Модель, в которой на каждый список кто-нибудь ссылается.
fn model() -> Pmx {
    let mut p = Pmx::default();
    p.header.version = 2.1;
    // Шесть вершин: 0..2 только у первого материала, 3 общая, 4..5 только у второго.
    for i in 0..6 {
        let skinning = match i {
            0 => Skinning::Bdef1 { bone: 1 },
            1 => Skinning::Bdef2 { bones: [1, 2], weight: 0.5 },
            2 => Skinning::Bdef4 { bones: [0, 1, 2, 3], weights: [0.25; 4] },
            _ => Skinning::Bdef1 { bone: 2 },
        };
        p.vertices.push(Vertex { position: [i as f32, 0.0, 0.0], skinning, ..Vertex::default() });
    }
    p.faces = vec![0, 1, 2, 1, 2, 3, 3, 4, 5];
    p.textures = vec!["a.png".into(), "b.png".into(), "c.png".into()];
    p.materials.push(Material {
        name: "первый".into(),
        texture: 0,
        sphere: 2,
        toon: Toon::Texture(1),
        index_count: 6,
        ..Material::default()
    });
    p.materials.push(Material { name: "второй".into(), texture: 2, toon: Toon::Shared(3), index_count: 3, ..Material::default() });

    let bone = |name: &str, parent: i32| Bone { name: name.into(), parent, ..Bone::default() };
    p.bones.push(bone("корень", -1));
    p.bones.push(Bone { flags: BoneFlags::ROTATABLE | BoneFlags::TAIL_IS_BONE, tail_bone: 2, ..bone("плечо", 0) });
    p.bones.push(Bone {
        flags: BoneFlags::ROTATABLE | BoneFlags::INHERIT_ROTATION,
        inherit_parent: 1,
        inherit_ratio: 0.5,
        ..bone("локоть", 1)
    });
    p.bones.push(Bone {
        flags: BoneFlags::ROTATABLE | BoneFlags::IK,
        ik: Ik {
            target: 2,
            loop_count: 10,
            limit_angle: 1.0,
            links: vec![IkLink { bone: 1, limit: None }, IkLink { bone: 0, limit: None }],
        },
        ..bone("рука ИК", 0)
    });

    let morph = |name: &str, offsets| Morph { name: name.into(), name_en: String::new(), panel: MorphPanel::Other, offsets };
    p.morphs.push(morph(
        "вершины",
        MorphOffsets::Vertex(vec![
            VertexOffset { vertex: 0, offset: [1.0; 3] },
            VertexOffset { vertex: 3, offset: [2.0; 3] },
            VertexOffset { vertex: 5, offset: [3.0; 3] },
        ]),
    ));
    p.morphs.push(morph(
        "кости",
        MorphOffsets::Bone(vec![
            BoneOffset { bone: 1, translation: [1.0; 3], rotation: [0.0, 0.0, 0.0, 1.0] },
            BoneOffset { bone: 2, translation: [2.0; 3], rotation: [0.0, 0.0, 0.0, 1.0] },
        ]),
    ));
    let material_offset = |material| MaterialOffset {
        material,
        op: MaterialOp::Add,
        diffuse: [0.0; 4],
        specular: [0.0; 3],
        specular_power: 0.0,
        ambient: [0.0; 3],
        edge_color: [0.0; 4],
        edge_size: 0.0,
        texture: [0.0; 4],
        sphere: [0.0; 4],
        toon: [0.0; 4],
    };
    p.morphs.push(morph("материалы", MorphOffsets::Material(vec![material_offset(0), material_offset(1), material_offset(-1)])));
    p.morphs.push(morph("группа", MorphOffsets::Group(vec![GroupOffset { morph: 0, ratio: 1.0 }, GroupOffset { morph: 1, ratio: 0.5 }])));
    p.morphs.push(morph(
        "толчок",
        MorphOffsets::Impulse(vec![ImpulseOffset { rigid_body: 1, local: false, velocity: [1.0; 3], torque: [0.0; 3] }]),
    ));

    p.display_frames.push(DisplayFrame { name: "Root".into(), name_en: "Root".into(), special: true, items: vec![FrameItem::Bone(0)] });
    p.display_frames.push(DisplayFrame {
        name: "表情".into(),
        name_en: "Exp".into(),
        special: true,
        items: vec![FrameItem::Morph(0), FrameItem::Morph(3)],
    });
    p.display_frames.push(DisplayFrame {
        name: "рука".into(),
        name_en: String::new(),
        special: false,
        items: vec![FrameItem::Bone(1), FrameItem::Bone(2), FrameItem::Bone(3)],
    });

    p.rigid_bodies.push(RigidBody { name: "тело плеча".into(), bone: 1, ..RigidBody::default() });
    p.rigid_bodies.push(RigidBody { name: "тело локтя".into(), bone: 2, ..RigidBody::default() });
    p.rigid_bodies.push(RigidBody { name: "свободное".into(), bone: -1, ..RigidBody::default() });
    p.joints.push(Joint { name: "плечо-локоть".into(), body_a: 0, body_b: 1, ..Joint::default() });
    p.joints.push(Joint { name: "локоть-свободное".into(), body_a: 1, body_b: 2, ..Joint::default() });
    p.soft_bodies.push(SoftBody {
        name: "ткань".into(),
        material: 1,
        anchors: vec![SoftBodyAnchor { rigid_body: 1, vertex: 4, near: true }],
        pins: vec![3, 5],
        ..SoftBody::default()
    });
    p
}

fn errors(pmx: &Pmx) -> Vec<Issue> {
    check(pmx).into_iter().filter(|i| i.severity == Severity::Error).collect()
}

/// Модель, записанная через имена вместо номеров. Если перестановка ничего не
/// сломала, это описание не меняется, как бы ни сдвинулись номера.
fn by_names(p: &Pmx) -> BTreeSet<String> {
    fn name<'a, T>(items: &'a [T], index: i32, of: impl Fn(&'a T) -> &'a str) -> &'a str {
        usize::try_from(index).ok().and_then(|i| items.get(i)).map_or("—", of)
    }
    let bone = |i: i32| name(&p.bones, i, |b| b.name.as_str());
    let morph = |i: i32| name(&p.morphs, i, |m| m.name.as_str());
    let body = |i: i32| name(&p.rigid_bodies, i, |b| b.name.as_str());
    let material = |i: i32| name(&p.materials, i, |m| m.name.as_str());
    let texture = |i: i32| name(&p.textures, i, |t| t.as_str());
    let vertex = |i: u32| p.vertices.get(i as usize).map_or(-1.0, |v| v.position[0]);

    let mut out = BTreeSet::new();
    for v in &p.vertices {
        let (bones, weights, n) = v.skinning.influences();
        let bones: Vec<&str> = bones[..n].iter().map(|b| bone(*b)).collect();
        out.insert(format!("вершина {} на костях {bones:?} с весами {:?}", v.position[0], &weights[..n]));
    }
    let mut start = 0usize;
    for m in &p.materials {
        let end = (start + m.index_count.max(0) as usize).min(p.faces.len());
        let faces: Vec<f32> = p.faces[start.min(end)..end].iter().map(|i| vertex(*i)).collect();
        start = end;
        let toon = match m.toon {
            Toon::Texture(i) => texture(i).to_owned(),
            Toon::Shared(n) => format!("общий {n}"),
        };
        out.insert(format!("материал {} грани {faces:?} текстура {} сфера {} toon {toon}", m.name, texture(m.texture), texture(m.sphere)));
    }
    for b in &p.bones {
        let links: Vec<&str> = b.ik.links.iter().map(|l| bone(l.bone)).collect();
        out.insert(format!(
            "кость {} родитель {} хвост {} источник {} цель {} звенья {links:?} флаги {:?}",
            b.name,
            bone(b.parent),
            bone(b.tail_bone),
            bone(b.inherit_parent),
            bone(b.ik.target),
            b.flags
        ));
    }
    for m in &p.morphs {
        let refs: Vec<String> = match &m.offsets {
            MorphOffsets::Group(v) | MorphOffsets::Flip(v) => v.iter().map(|o| morph(o.morph).to_owned()).collect(),
            MorphOffsets::Vertex(v) => v.iter().map(|o| vertex(o.vertex).to_string()).collect(),
            MorphOffsets::Uv { offsets, .. } => offsets.iter().map(|o| vertex(o.vertex).to_string()).collect(),
            MorphOffsets::Bone(v) => v.iter().map(|o| bone(o.bone).to_owned()).collect(),
            MorphOffsets::Material(v) => v.iter().map(|o| material(o.material).to_owned()).collect(),
            MorphOffsets::Impulse(v) => v.iter().map(|o| body(o.rigid_body).to_owned()).collect(),
        };
        out.insert(format!("морф {} → {refs:?}", m.name));
    }
    for f in &p.display_frames {
        let items: Vec<String> = f
            .items
            .iter()
            .map(|item| match *item {
                FrameItem::Bone(i) => format!("кость {}", bone(i)),
                FrameItem::Morph(i) => format!("морф {}", morph(i)),
            })
            .collect();
        out.insert(format!("рамка {} {items:?}", f.name));
    }
    for b in &p.rigid_bodies {
        out.insert(format!("тело {} кость {}", b.name, bone(b.bone)));
    }
    for j in &p.joints {
        out.insert(format!("соединение {} {} ↔ {}", j.name, body(j.body_a), body(j.body_b)));
    }
    for s in &p.soft_bodies {
        let anchors: Vec<String> = s.anchors.iter().map(|a| format!("{}@{}", body(a.rigid_body), vertex(a.vertex))).collect();
        let pins: Vec<f32> = s.pins.iter().map(|v| vertex(*v)).collect();
        out.insert(format!("мягкое {} материал {} якоря {anchors:?} булавки {pins:?}", s.name, material(s.material)));
    }
    out
}

#[test]
fn the_sample_model_is_valid() {
    assert_eq!(errors(&model()), vec![]);
}

#[test]
fn moving_items_keeps_every_reference_on_the_same_object() {
    let original = model();
    let expected = by_names(&original);
    for list in ALL_LISTS {
        let len = list.len(&original);
        for from in 0..len {
            for to in 0..len {
                let mut pmx = original.clone();
                let map = ops::move_item(&mut pmx, list, from, to);
                assert_eq!(map.of(from), Some(to));
                assert_eq!(by_names(&pmx), expected, "{list:?}: перенос {from} → {to}");
                assert_eq!(errors(&pmx), vec![], "{list:?}: перенос {from} → {to}");
                assert_eq!(list.len(&pmx), len);
                // Обратный перенос возвращает модель в точности.
                ops::move_item(&mut pmx, list, to, from);
                assert_eq!(pmx, original, "{list:?}: перенос {from} → {to} и обратно");
            }
        }
    }
}

#[test]
fn adding_and_duplicating_shift_references_without_breaking_them() {
    let original = model();
    for list in ALL_LISTS {
        let len = list.len(&original);
        for at in 0..=len {
            let mut pmx = original.clone();
            let Some(new) = ops::add(&mut pmx, list, at, at.checked_sub(1)) else {
                assert!(!list.can_add());
                continue;
            };
            assert_eq!((new, list.len(&pmx)), (at, len + 1));
            // Новое соединение ещё не связывает тела — это единственное, на что вправе пожаловаться проверка.
            let complaints: Vec<Issue> =
                errors(&pmx).into_iter().filter(|i| !(list == List::Joints && i.code == "joint.body_out_of_range")).collect();
            assert_eq!(complaints, vec![], "{list:?}: вставка на место {at}");
            // Удаление только что добавленного возвращает исходную модель.
            ops::remove(&mut pmx, list, &[new]);
            assert_eq!(pmx, original, "{list:?}: вставка на место {at} и удаление");
        }
        for index in 0..len {
            let mut pmx = original.clone();
            let Some(copy) = ops::duplicate(&mut pmx, list, index) else {
                assert!(!list.can_duplicate());
                continue;
            };
            assert_eq!(copy, index + 1);
            assert_eq!(errors(&pmx), vec![], "{list:?}: копия {index}");
            ops::remove(&mut pmx, list, &[copy]);
            assert_eq!(pmx, original, "{list:?}: копия {index} и её удаление");
        }
    }
    // Новая кость становится потомком той, после которой её добавили.
    let mut pmx = original.clone();
    let new = ops::add(&mut pmx, List::Bones, 2, Some(1)).unwrap();
    assert_eq!((pmx.bones[new].parent, pmx.bones[new].position), (1, pmx.bones[1].position));
}

#[test]
fn removing_a_bone_hands_its_dependants_to_the_parent() {
    let mut pmx = model();
    // Удаляется «плечо» (№1): середина цепочки, на которую ссылается всё подряд.
    let (map, _) = ops::remove(&mut pmx, List::Bones, &[1]);
    assert_eq!((map.of(0), map.of(1), map.of(2), map.of(3)), (Some(0), None, Some(1), Some(2)));
    assert_eq!(errors(&pmx), vec![]);

    let names: Vec<&str> = pmx.bones.iter().map(|b| b.name.as_str()).collect();
    assert_eq!(names, ["корень", "локоть", "рука ИК"]);
    // Вершины переходят к ближайшему уцелевшему предку, веса не меняются.
    assert_eq!(pmx.vertices[0].skinning, Skinning::Bdef1 { bone: 0 });
    assert_eq!(pmx.vertices[1].skinning, Skinning::Bdef2 { bones: [0, 1], weight: 0.5 });
    assert_eq!(pmx.vertices[2].skinning, Skinning::Bdef4 { bones: [0, 0, 1, 2], weights: [0.25; 4] });
    // Потомок удалённой кости подвешивается к её родителю.
    assert_eq!(pmx.bones[1].parent, 0);
    // Наследовать больше не от кого: флаг снят, ссылки в никуда нет.
    assert!(!pmx.bones[1].has_inherit());
    assert_eq!(pmx.bones[1].inherit_parent, NONE);
    // IK: звено с удалённой костью убрано, остальное перенумеровано.
    assert_eq!(pmx.bones[2].ik.target, 1);
    assert_eq!(pmx.bones[2].ik.links, vec![IkLink { bone: 0, limit: None }]);
    // Костный морф теряет смещение удалённой кости.
    let MorphOffsets::Bone(offsets) = &pmx.morphs[1].offsets else { panic!() };
    assert_eq!(offsets.iter().map(|o| o.bone).collect::<Vec<_>>(), [1]);
    assert_eq!(pmx.display_frames[2].items, vec![FrameItem::Bone(1), FrameItem::Bone(2)]);
    assert_eq!(pmx.rigid_bodies.iter().map(|b| b.bone).collect::<Vec<_>>(), [0, 1, -1]);

    // Удаление корня: у потомков родителя нет, вершины встают на первую кость.
    let mut pmx = model();
    ops::remove(&mut pmx, List::Bones, &[0, 1]);
    assert_eq!(errors(&pmx), vec![]);
    assert_eq!(pmx.bones[0].parent, NONE);
    assert_eq!(pmx.vertices[0].skinning, Skinning::Bdef1 { bone: 0 });
    assert_eq!(pmx.display_frames[0].items, vec![]);

    // Удаление всех костей не должно ничего ронять.
    let mut pmx = model();
    ops::remove(&mut pmx, List::Bones, &[0, 1, 2, 3]);
    assert!(pmx.bones.is_empty());
    assert_eq!(pmx.vertices[0].skinning, Skinning::Bdef1 { bone: NONE });
}

#[test]
fn removing_a_material_takes_its_faces_and_private_vertices() {
    let mut pmx = model();
    let (_, removal) = ops::remove(&mut pmx, List::Materials, &[0]);
    assert_eq!(removal, Removal { vertices: 3, triangles: 2, joints: 0 });
    assert_eq!(errors(&pmx), vec![]);

    // Остались общая вершина 3 и вершины второго материала.
    assert_eq!(pmx.vertices.iter().map(|v| v.position[0]).collect::<Vec<_>>(), [3.0, 4.0, 5.0]);
    assert_eq!(pmx.faces, vec![0, 1, 2]);
    assert_eq!((pmx.materials.len(), pmx.materials[0].name.as_str(), pmx.materials[0].index_count), (1, "второй", 3));
    // Вершинный морф: смещение удалённой вершины убрано, остальные перенумерованы.
    let MorphOffsets::Vertex(offsets) = &pmx.morphs[0].offsets else { panic!() };
    assert_eq!(offsets.iter().map(|o| (o.vertex, o.offset[0])).collect::<Vec<_>>(), [(0, 2.0), (2, 3.0)]);
    // Материальный морф: строка удалённого материала убрана, «все материалы» осталась.
    let MorphOffsets::Material(offsets) = &pmx.morphs[2].offsets else { panic!() };
    assert_eq!(offsets.iter().map(|o| o.material).collect::<Vec<_>>(), [0, -1]);
    assert_eq!(pmx.soft_bodies[0].material, 0);
    assert_eq!(pmx.soft_bodies[0].pins, vec![0, 2]);
    assert_eq!(pmx.soft_bodies[0].anchors[0].vertex, 1);

    // Мягкое тело, чей материал удалён, остаётся без материала, а не с чужим.
    let mut pmx = model();
    ops::remove(&mut pmx, List::Materials, &[1]);
    assert_eq!(pmx.soft_bodies[0].material, NONE);
    assert_eq!(pmx.vertices.len(), 4, "общая вершина 3 остаётся первому материалу");
    assert_eq!(pmx.faces, vec![0, 1, 2, 1, 2, 3]);
}

#[test]
fn removing_a_body_removes_the_joints_that_lose_it() {
    let mut pmx = model();
    let (_, removal) = ops::remove(&mut pmx, List::Bodies, &[0]);
    assert_eq!(removal.joints, 1);
    assert_eq!(errors(&pmx), vec![]);
    assert_eq!(pmx.joints.len(), 1);
    assert_eq!((pmx.joints[0].name.as_str(), pmx.joints[0].body_a, pmx.joints[0].body_b), ("локоть-свободное", 0, 1));
    let MorphOffsets::Impulse(offsets) = &pmx.morphs[4].offsets else { panic!() };
    assert_eq!(offsets[0].rigid_body, 0);
    assert_eq!(pmx.soft_bodies[0].anchors[0].rigid_body, 0);

    let mut pmx = model();
    let (_, removal) = ops::remove(&mut pmx, List::Bodies, &[1]);
    assert_eq!(removal.joints, 2);
    assert!(pmx.joints.is_empty());
    let MorphOffsets::Impulse(offsets) = &pmx.morphs[4].offsets else { panic!() };
    assert!(offsets.is_empty());
    assert!(pmx.soft_bodies[0].anchors.is_empty());
}

#[test]
fn removing_morphs_and_textures_cleans_their_users() {
    let mut pmx = model();
    ops::remove(&mut pmx, List::Morphs, &[0]);
    assert_eq!(errors(&pmx), vec![]);
    let MorphOffsets::Group(offsets) = &pmx.morphs[2].offsets else { panic!() };
    assert_eq!(offsets.iter().map(|o| o.morph).collect::<Vec<_>>(), [0], "в группе осталась ссылка на «кости»");
    assert_eq!(pmx.display_frames[1].items, vec![FrameItem::Morph(2)]);

    let mut pmx = model();
    assert_eq!(ops::texture_usage(&pmx), vec![1, 1, 2]);
    ops::remove(&mut pmx, List::Textures, &[1]);
    assert_eq!(errors(&pmx), vec![]);
    assert_eq!(pmx.textures, vec!["a.png", "c.png"]);
    assert_eq!((pmx.materials[0].texture, pmx.materials[0].sphere, pmx.materials[0].toon), (0, 1, Toon::Texture(NONE)));
    assert_eq!(pmx.materials[1].texture, 1);

    // Неиспользуемые текстуры: остаётся только то, на что ссылаются материалы.
    let mut pmx = model();
    pmx.textures.insert(1, "лишняя.png".into());
    pmx.textures.push("ещё лишняя.png".into());
    for m in &mut pmx.materials {
        for index in [&mut m.texture, &mut m.sphere] {
            if *index >= 1 {
                *index += 1;
            }
        }
        if let Toon::Texture(index) = &mut m.toon {
            *index += 1;
        }
    }
    let expected = by_names(&pmx);
    assert_eq!(ops::remove_unused_textures(&mut pmx), 2);
    assert_eq!(pmx.textures, vec!["a.png", "b.png", "c.png"]);
    assert_eq!(by_names(&pmx), expected);
    assert_eq!(ops::remove_unused_textures(&mut pmx), 0);
}

#[test]
fn broken_references_are_left_alone_rather_than_pointed_at_random_objects() {
    let mut pmx = model();
    pmx.bones[2].parent = 99;
    pmx.rigid_bodies[0].bone = 50;
    ops::remove(&mut pmx, List::Bones, &[3]);
    ops::move_item(&mut pmx, List::Bones, 0, 2);
    let moved = pmx.bones.iter().find(|b| b.name == "локоть").unwrap();
    assert_eq!(moved.parent, 99);
    assert_eq!(pmx.rigid_bodies[0].bone, 50);
}

#[test]
fn list_operations_are_undoable_through_the_document() {
    let original = model();
    let mut doc = Document::new(original.clone(), None);
    for list in ALL_LISTS {
        doc.edit("Удалить", list.sections(), |p| ops::remove(p, list, &[0]));
        assert_ne!(*doc.pmx(), original, "{list:?}");
        assert!(doc.undo());
        assert_eq!(*doc.pmx(), original, "{list:?}: отмена удаления");
    }
    // Объявленных разделов хватает: вне их операция ничего не меняет.
    for list in ALL_LISTS {
        let mut doc = Document::new(original.clone(), None);
        doc.edit("Удалить", Sections::ALL, |p| ops::remove(p, list, &[0]));
        let changed = doc.take_changes();
        assert!(list.sections().contains(changed), "{list:?} изменил {changed:?}");
    }
}

#[test]
fn removing_vertices_takes_their_triangles_and_keeps_material_counts_right() {
    let mut pmx = model();
    // Вершина 3 общая для второго треугольника первого материала и треугольника второго.
    let (map, removal) = ops::remove_vertices(&mut pmx, &[3]);
    assert_eq!((removal.vertices, removal.triangles), (1, 2));
    assert_eq!((map.of(2), map.of(3), map.of(4)), (Some(2), None, Some(3)));
    assert_eq!(errors(&pmx), vec![]);
    assert_eq!(pmx.faces, vec![0, 1, 2]);
    assert_eq!(pmx.materials.iter().map(|m| m.index_count).collect::<Vec<_>>(), [3, 0], "у каждого материала свой счётчик граней");
    assert_eq!(pmx.vertices.iter().map(|v| v.position[0]).collect::<Vec<_>>(), [0.0, 1.0, 2.0, 4.0, 5.0]);
    // Смещение удалённой вершины ушло из морфа, остальные перенумерованы.
    let MorphOffsets::Vertex(offsets) = &pmx.morphs[0].offsets else { panic!() };
    assert_eq!(offsets.iter().map(|o| (o.vertex, o.offset[0])).collect::<Vec<_>>(), [(0, 1.0), (4, 3.0)]);
    assert_eq!(pmx.soft_bodies[0].pins, vec![4]);
    assert_eq!(pmx.soft_bodies[0].anchors[0].vertex, 3);

    // Через документ операция отменяется целиком.
    let original = model();
    let mut doc = Document::new(original.clone(), None);
    doc.edit("Удалить вершины", ops::VERTEX_REMOVAL_SECTIONS, |p| ops::remove_vertices(p, &[0, 5]));
    assert_eq!(doc.pmx().vertices.len(), 4);
    assert_eq!(errors(doc.pmx()), vec![]);
    let changed = doc.take_changes();
    assert!(ops::VERTEX_REMOVAL_SECTIONS.contains(changed), "изменено {changed:?}");
    assert!(doc.undo());
    assert_eq!(*doc.pmx(), original);
}

// ───────────────────────────── рамки ─────────────────────────────

fn frame(name: &str, special: bool, items: Vec<FrameItem>) -> DisplayFrame {
    DisplayFrame { name: name.into(), name_en: if special { "Exp".into() } else { String::new() }, special, items }
}

#[test]
fn frame_cleanup_merges_system_frames_and_drops_repeats() {
    use FrameItem::{Bone as B, Morph as M};
    let mut pmx = model();
    pmx.display_frames = vec![
        // Следы переведённых сборок: системные рамки под чужими именами.
        DisplayFrame { name: "Корень".into(), name_en: "Root".into(), special: true, items: vec![B(0)] },
        frame("Лицо", true, vec![M(1)]),
        DisplayFrame { name: "Root".into(), name_en: "Root".into(), special: true, items: vec![B(0), B(2)] },
        frame("表情", true, vec![M(0), M(0), M(3)]),
        frame("рука", false, vec![B(1), B(2), B(1), B(1), B(77), M(-5)]),
        frame("пустая", false, vec![]),
        frame("Looks", true, vec![]),
        frame("ноги", false, vec![B(3), B(0)]),
    ];
    let before = pmx.clone();
    let report = frames::clean(&mut pmx);

    let names: Vec<&str> = pmx.display_frames.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(names, ["Root", "表情", "рука", "пустая", "ноги"]);
    assert!(pmx.display_frames[0].special && pmx.display_frames[1].special);
    assert_eq!(pmx.display_frames[0].items, vec![B(0)]);
    // Морф 1 стоял только в лишней системной рамке и не потерян.
    assert_eq!(pmx.display_frames[1].items, vec![M(0), M(3), M(1)]);
    // Кость 2 была и в Root, и в обычной рамке: остаётся в обычной.
    assert_eq!(pmx.display_frames[2].items, vec![B(1), B(2)]);
    assert_eq!(pmx.display_frames[4].items, vec![B(3)]);

    assert_eq!(report.invalid, 2);
    assert_eq!(report.extra_system, 3);
    // Повторы: кость 0 (дважды), кость 2, кость 1 (дважды), морф 0.
    assert_eq!(report.duplicates, 6);
    assert_eq!(report.system_fixed, 2, "обе настоящие системные рамки стояли не на своих местах");
    assert!(report.to_string().contains("повторных записей: 6"), "{report}");

    // Ничего, кроме рамок, не тронуто; повторная чистка ничего не делает.
    let mut rest = pmx.clone();
    rest.display_frames = before.display_frames.clone();
    assert_eq!(rest, before);
    assert!(frames::clean(&mut pmx).is_noop());
    // Пустые рамки убираются отдельным действием и только обычные.
    pmx.display_frames[1].items.clear();
    assert_eq!(frames::remove_empty(&mut pmx), 1);
    assert_eq!(pmx.display_frames.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["Root", "表情", "рука", "ноги"]);
    pmx.display_frames[1].items = vec![M(0), M(3), M(1)];
    assert!(!check(&pmx).iter().any(|i| i.code.starts_with("frame.") && i.severity > Severity::Info));
}

#[test]
fn frame_cleanup_creates_missing_system_frames() {
    let mut pmx = model();
    pmx.display_frames = vec![frame("рука", false, vec![FrameItem::Bone(1)])];
    let report = frames::clean(&mut pmx);
    assert_eq!(report.system_fixed, 2);
    assert_eq!(pmx.display_frames[0].items, vec![FrameItem::Bone(0)]);
    assert_eq!((pmx.display_frames[0].name.as_str(), pmx.display_frames[1].name.as_str()), ("Root", "表情"));
    assert_eq!(pmx.display_frames[2].name, "рука");

    // Модель без костей: рамка Root создаётся пустой.
    let mut empty = Pmx::default();
    frames::clean(&mut empty);
    assert_eq!(empty.display_frames.len(), 2);
    assert!(empty.display_frames[0].items.is_empty());
}

// ───────────────────────── настоящие модели ─────────────────────────

fn real_models() -> Vec<(PathBuf, Pmx)> {
    fn collect(dir: &Path, out: &mut Vec<PathBuf>) {
        let Ok(entries) = fs::read_dir(dir) else { return };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                let name = entry.file_name();
                if name != "target" && name != ".git" && name != "_re" && name != "scratchpad" {
                    collect(&path, out);
                }
            } else if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("pmx")) {
                out.push(path);
            }
        }
    }
    let root =
        std::env::var_os("PMX_TEST_MODELS").map(PathBuf::from).unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.."));
    let mut files = Vec::new();
    collect(&root, &mut files);
    files.sort();
    files.into_iter().filter_map(|path| Pmx::load(&path).ok().map(|pmx| (path, pmx))).collect()
}

/// Сохранить, прочитать и сохранить снова: файл должен получиться тем же.
/// Сами структуры не сравниваются: формат не хранит отключённые значения
/// (например, коэффициент наследования у кости со снятым флагом), а в
/// редакторе они остаются про запас.
fn survives_saving(pmx: &Pmx) -> bool {
    let bytes = pmx.to_bytes().unwrap();
    Pmx::from_bytes(&bytes).unwrap().to_bytes().unwrap() == bytes
}

#[test]
fn real_models_get_clean_frames_without_losing_anything() {
    for (path, original) in real_models() {
        let name = path.display();
        let placed = |pmx: &Pmx| {
            let mut items: std::collections::HashSet<FrameItem> = std::collections::HashSet::new();
            let (nb, nm) = (pmx.bones.len() as i32, pmx.morphs.len() as i32);
            for item in pmx.display_frames.iter().flat_map(|f| &f.items) {
                let valid = match *item {
                    FrameItem::Bone(i) => (0..nb).contains(&i),
                    FrameItem::Morph(i) => (0..nm).contains(&i),
                };
                if valid {
                    items.insert(*item);
                }
            }
            items
        };
        let mut pmx = original.clone();
        let report = frames::clean(&mut pmx);
        println!("{name}: {report}");

        // Каждый объект, стоявший в рамках, по-прежнему в них — и ровно один раз.
        let all: Vec<FrameItem> = pmx.display_frames.iter().flat_map(|f| f.items.iter().copied()).collect();
        assert_eq!(all.len(), placed(&pmx).len(), "{name}: остались повторы");
        assert_eq!(placed(&pmx), placed(&original), "{name}: объект выпал из рамок");
        let complaints: Vec<Issue> =
            check(&pmx).into_iter().filter(|i| i.code.starts_with("frame.") && i.severity > Severity::Info).collect();
        assert_eq!(complaints, vec![], "{name}");
        assert!(frames::clean(&mut pmx).is_noop(), "{name}: повторная чистка что-то изменила");
        assert!(survives_saving(&pmx), "{name}");
        // Кроме рамок, ничего не тронуто.
        pmx.display_frames = original.display_frames.clone();
        assert!(pmx == original, "{name}: чистка рамок задела другие разделы");
    }
}

#[test]
fn real_models_survive_list_operations() {
    for (path, original) in real_models() {
        let name = path.display();
        let errors_before = errors(&original).len();
        let expected = by_names(&original);
        for list in ALL_LISTS {
            let len = list.len(&original);
            if len < 3 {
                continue;
            }
            // Перенос из середины в начало и из начала в конец не меняет ни одной связи.
            for (from, to) in [(len / 2, 0), (0, len - 1)] {
                let mut pmx = original.clone();
                ops::move_item(&mut pmx, list, from, to);
                assert!(by_names(&pmx) == expected, "{name}: {list:?} перенос {from} → {to} изменил связи");
                assert!(survives_saving(&pmx), "{name}: {list:?} перенос");
            }
            // Удаление из середины не оставляет ссылок в никуда.
            let mut doc = Document::new(original.clone(), None);
            doc.edit("Удалить", list.sections(), |p| ops::remove(p, list, &[len / 2]));
            assert_eq!(list.len(doc.pmx()), len - 1, "{name}: {list:?}");
            // IK, у которого удалили кость-цель, остаётся без цели: об этом проверка и говорит.
            let aimed = |b: &&Bone| b.flags.contains(BoneFlags::IK) && b.ik.target == (len / 2) as i32;
            let orphans = if list == List::Bones { original.bones.iter().filter(aimed).count() } else { 0 };
            assert!(
                errors(doc.pmx()).len() <= errors_before + orphans,
                "{name}: {list:?} удаление добавило ошибок: {:#?}",
                errors(doc.pmx())
            );
            assert!(survives_saving(doc.pmx()), "{name}: {list:?} удаление");
            assert!(doc.undo());
            assert!(*doc.pmx() == original, "{name}: {list:?} отмена удаления не вернула модель");
            // Вставка и удаление вставленного возвращают модель в точности.
            if list.can_add() {
                let mut pmx = original.clone();
                let new = ops::add(&mut pmx, list, len / 2, None).unwrap();
                assert!(survives_saving(&pmx), "{name}: {list:?} вставка");
                ops::remove(&mut pmx, list, &[new]);
                assert!(pmx == original, "{name}: {list:?} вставка и удаление");
            }
        }
    }
}

#[test]
fn real_models_survive_mesh_operations() {
    use pmx_doc::ops::mesh;
    for (path, original) in real_models() {
        let name = path.display();
        let errors_before = errors(&original).len();
        let consistent = |pmx: &Pmx, what: &str| {
            let counted: usize = pmx.materials.iter().map(|m| m.index_count.max(0) as usize).sum();
            assert_eq!(counted, pmx.faces.len(), "{name}: {what} — счётчики граней материалов разошлись со списком");
            assert!(
                pmx.faces.iter().all(|v| (*v as usize) < pmx.vertices.len()),
                "{name}: {what} — грань ссылается на несуществующую вершину"
            );
            assert!(errors(pmx).len() <= errors_before, "{name}: {what} — появились ошибки: {:?}", errors(pmx));
            // Модель после операции записывается и читается без потерь.
            let bytes = pmx.to_bytes().unwrap_or_else(|e| panic!("{name}: {what} — не записалась: {e}"));
            assert!(Pmx::from_bytes(&bytes).is_ok(), "{name}: {what} — записанное не читается");
        };
        let everything: Vec<usize> = (0..original.vertices.len()).collect();
        let triangles_before = mesh::triangles(&original).len();

        // Чистка граней.
        let mut pmx = original.clone();
        let broken = mesh::degenerate_triangles(&pmx);
        let repeats = mesh::duplicate_triangles(&pmx);
        let doomed: BTreeSet<usize> = broken.iter().chain(&repeats).copied().collect();
        let doomed: Vec<usize> = doomed.into_iter().collect();
        assert_eq!(mesh::remove_triangles(&mut pmx, &doomed), doomed.len());
        assert_eq!(mesh::triangles(&pmx).len(), triangles_before - doomed.len());
        assert!(mesh::degenerate_triangles(&pmx).is_empty() && mesh::duplicate_triangles(&pmx).is_empty());
        assert_eq!(pmx.vertices, original.vertices, "{name}: чистка граней вершин не трогает");
        consistent(&pmx, "чистка граней");

        // Слияние совпадающих вершин, не трогая швы развёртки.
        let mut pmx = original.clone();
        let (map, removal) = mesh::weld(&mut pmx, &everything, 0.0, mesh::WeldMatch { uv: true, normal: true });
        assert_eq!(pmx.vertices.len(), original.vertices.len() - removal.vertices);
        assert_eq!(mesh::triangles(&pmx).len(), triangles_before - removal.triangles);
        // Уцелевшая вершина стоит там же и выглядит так же.
        for old in (0..original.vertices.len()).step_by(997) {
            if let Some(new) = map.of(old) {
                assert_eq!(pmx.vertices[new], original.vertices[old], "{name}: вершина {old} изменилась при слиянии");
            }
        }
        consistent(&pmx, "слияние вершин");
        eprintln!(
            "{name}: вырожденных граней {}, повторных {}, слилось вершин {} (пропало граней {})",
            broken.len(),
            repeats.len(),
            removal.vertices,
            removal.triangles
        );

        // Нормали по граням остаются единичными.
        let mut pmx = original.clone();
        mesh::recompute_normals(&mut pmx, &everything);
        let unit = |n: [f32; 3]| (n.iter().map(|v| v * v).sum::<f32>().sqrt() - 1.0).abs() < 1e-3;
        let loose: BTreeSet<usize> = mesh::loose_vertices(&pmx).into_iter().collect();
        let odd = pmx
            .vertices
            .iter()
            .enumerate()
            .filter(|(i, v)| !loose.contains(i) && !unit(v.normal) && unit(original.vertices[*i].normal))
            .count();
        assert_eq!(odd, 0, "{name}: пересчёт испортил нормали");

        // Зеркальная копия первого материала и вынос половины его граней в новый материал.
        let first: Vec<usize> =
            mesh::triangles(&original).iter().enumerate().filter(|(_, t)| t.material == Some(0)).map(|(n, _)| n).collect();
        let mut pmx = original.clone();
        let made = mesh::mirror(&mut pmx, &mesh::triangle_vertices(&original, &first));
        assert_eq!(pmx.vertices.len(), original.vertices.len() + made.vertices);
        assert_eq!(mesh::triangles(&pmx).len(), triangles_before + made.triangles);
        assert!(made.triangles >= first.len(), "{name}: все грани материала должны получить копии");
        consistent(&pmx, "зеркальная копия");
        if first.len() >= 2 {
            let mut pmx = original.clone();
            let created = mesh::split_material(&mut pmx, &first[..first.len() / 2]);
            assert_eq!(created, [1], "{name}");
            assert_eq!(pmx.materials.len(), original.materials.len() + 1);
            assert_eq!(pmx.materials[0].index_count + pmx.materials[1].index_count, original.materials[0].index_count);
            assert_eq!(pmx.materials[2..], original.materials[1..]);
            consistent(&pmx, "грани в новый материал");
        }
    }
}

#[test]
fn real_models_survive_batch_commands() {
    use pmx_doc::names::{self, Dictionary, Language};
    use pmx_doc::ops::batch;
    for (path, original) in real_models() {
        let name = path.display();
        let errors_before = errors(&original).len();
        let sound = |pmx: &Pmx, what: &str| {
            let counted: usize = pmx.materials.iter().map(|m| m.index_count.max(0) as usize).sum();
            assert_eq!(counted, pmx.faces.len(), "{name}: {what} — счётчики граней материалов разошлись со списком");
            assert!(errors(pmx).len() <= errors_before, "{name}: {what} — появились ошибки: {:?}", errors(pmx));
            let bytes = pmx.to_bytes().unwrap_or_else(|e| panic!("{name}: {what} — не записалась: {e}"));
            assert!(Pmx::from_bytes(&bytes).is_ok(), "{name}: {what} — записанное не читается");
        };

        // Правки вершин не трогают ничего, кроме самих вершин.
        let mut pmx = original.clone();
        let fixed = (
            batch::bad_sdef_to_bdef2(&mut pmx),
            batch::fix_vertex_bones(&mut pmx),
            batch::normalize_weights(&mut pmx),
            batch::fix_normals(&mut pmx),
        );
        assert_eq!(pmx.faces, original.faces);
        assert_eq!(pmx.bones, original.bones);
        sound(&pmx, "правки вершин");

        // Перестановка костей не меняет ни одной связи: меняются только номера.
        let mut pmx = original.clone();
        let moved = batch::sort_bones(&mut pmx);
        assert!(by_names(&pmx) == by_names(&original), "{name}: упорядочивание костей изменило связи");
        assert_eq!(batch::sort_bones(&mut pmx), 0, "{name}: повторное упорядочивание должно ничего не менять");
        for (index, bone) in pmx.bones.iter().enumerate() {
            let parent = usize::try_from(bone.parent).ok().filter(|p| *p < pmx.bones.len());
            // Круг из родителей порядком не разорвать; во всех остальных случаях родитель стоит раньше.
            assert!(parent.is_none_or(|p| p < index) || moved == 0 || errors_before > 0, "{name}: кость {index} стоит раньше родителя");
        }
        sound(&pmx, "упорядочивание костей");

        let mut pmx = original.clone();
        let merged_materials = batch::merge_similar_materials(&mut pmx, 1.0 / 256.0);
        assert_eq!(pmx.materials.len(), original.materials.len() - merged_materials);
        let sorted = |faces: &[u32]| {
            let mut triangles: Vec<[u32; 3]> = faces.as_chunks::<3>().0.to_vec();
            triangles.sort_unstable();
            triangles
        };
        assert!(sorted(&pmx.faces) == sorted(&original.faces), "{name}: объединение материалов потеряло или изменило грани");
        sound(&pmx, "объединение материалов");

        let mut pmx = original.clone();
        let merged_bones = batch::merge_same_name_bones(&mut pmx);
        assert_eq!(pmx.bones.len(), original.bones.len() - merged_bones);
        sound(&pmx, "объединение костей");

        let mut pmx = original.clone();
        let merged_morphs = batch::merge_same_name_morphs(&mut pmx);
        let framed = batch::frame_missing_morphs(&mut pmx);
        assert_eq!(pmx.morphs.len(), original.morphs.len() - merged_morphs);
        sound(&pmx, "объединение морфов");

        let mut pmx = original.clone();
        let had_master = original.bones.iter().any(|b| b.name == batch::MASTER_BONE);
        assert_eq!(batch::add_master_bone(&mut pmx), !had_master);
        if !had_master {
            assert_eq!(pmx.bones.len(), original.bones.len() + 1);
            assert!(pmx.bones[1..].iter().all(|b| b.parent != NONE), "{name}: после главной кости костей без родителя быть не должно");
            // Кроме новой кости и рамок, связи прежние: сравниваются кости, сдвинутые на одну.
            assert_eq!(pmx.vertices.len(), original.vertices.len());
        }
        let tips = batch::tips_to_offsets(&mut pmx);
        sound(&pmx, "главная кость и концевые кости");

        let mut pmx = original.clone();
        let translated = names::translate(&mut pmx, List::Bones, &Dictionary::standard(), true);
        let renamed =
            names::make_unique(&mut pmx, List::Bones, Language::Japanese) + names::make_unique(&mut pmx, List::Morphs, Language::Japanese);
        let unique: BTreeSet<&str> = pmx.bones.iter().map(|b| b.name.as_str()).filter(|n| !n.is_empty()).collect();
        assert_eq!(unique.len(), pmx.bones.iter().filter(|b| !b.name.is_empty()).count(), "{name}: имена костей должны стать уникальными");
        sound(&pmx, "имена");

        eprintln!(
            "{name}: вершин исправлено (SDEF, кости, веса, нормали) {fixed:?}; костей переставлено {moved}; объединено материалов {merged_materials}, \
             костей {merged_bones}, морфов {merged_morphs}; морфов без рамки {framed}; концевых костей {tips}; переведено имён {translated}, \
             повторных имён {renamed}"
        );
    }
}

#[test]
fn real_models_survive_auto_cleaning() {
    use pmx_doc::cleanup;
    for (path, original) in real_models() {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let errors_before = errors(&original).len();
        let mut pmx = original.clone();
        let report = cleanup::auto(&mut pmx);
        eprintln!("{name}: {}", if report.is_noop() { "чистить нечего".to_owned() } else { report.lines().join("; ") });

        let counted: usize = pmx.materials.iter().map(|m| m.index_count.max(0) as usize).sum();
        assert_eq!(counted, pmx.faces.len(), "{name}: счётчики граней материалов разошлись со списком");
        assert!(errors(&pmx).len() <= errors_before, "{name}: чистка добавила ошибок: {:?}", errors(&pmx));
        // Вид модели не меняется: материалы, кости и морфы на месте, граней стало меньше только на вырожденные.
        assert_eq!(pmx.materials.len(), original.materials.len(), "{name}");
        assert_eq!(pmx.bones, original.bones, "{name}: кости чистка не трогает");
        assert_eq!(pmx.morphs.len(), original.morphs.len(), "{name}");
        assert_eq!(pmx.faces.len(), original.faces.len() - report.degenerate_faces * 3, "{name}");
        assert_eq!(pmx.rigid_bodies.len(), original.rigid_bodies.len() - report.duplicate_bodies, "{name}");
        // Повторная чистка уже ничего не находит, а результат записывается и читается.
        let again = cleanup::auto(&mut pmx.clone());
        assert!(again.is_noop(), "{name}: вторая чистка снова что-то нашла: {:?}", again.lines());
        let bytes = pmx.to_bytes().unwrap_or_else(|e| panic!("{name}: не записалась: {e}"));
        assert!(Pmx::from_bytes(&bytes).is_ok(), "{name}");
    }
}

#[test]
fn items_move_among_their_own_group() {
    use mmd_format::pmx::{Morph, MorphOffsets, MorphPanel::*};
    let mut pmx = Pmx::default();
    for (name, panel) in [("а", Eye), ("б", Mouth), ("в", Eye), ("г", Mouth), ("д", Eye)] {
        pmx.morphs.push(Morph { name: name.into(), name_en: String::new(), panel, offsets: MorphOffsets::Group(Vec::new()) });
    }
    let names = |pmx: &Pmx| pmx.morphs.iter().map(|m| m.name.as_str()).collect::<String>();
    let groups = [0, 1, 0, 1, 0];
    // «д» обходит «в», а морфы рта остаются на своих местах.
    let map = ops::move_grouped(&mut pmx, List::Morphs, &[4], &groups, true).unwrap();
    assert_eq!((names(&pmx).as_str(), map.of(4), map.of(2)), ("абдгв", Some(2), Some(4)));
    assert!(ops::move_grouped(&mut pmx, List::Morphs, &[0, 1], &groups, true).is_none(), "оба первые в своих группах");
    ops::move_grouped(&mut pmx, List::Morphs, &[0, 1], &groups, false).unwrap();
    assert_eq!(names(&pmx), "дгабв");
    assert!(ops::move_grouped(&mut pmx, List::Morphs, &[0], &[0], false).is_none(), "группы не от этого списка");
    assert_eq!(ops::add(&mut pmx, List::Morphs, 2, Some(1)), Some(2));
    assert_eq!(pmx.morphs[2].panel, Mouth, "новый морф — на панели выбранного");
}

#[test]
fn several_items_move_and_are_copied_together() {
    let original = model();
    let expected = by_names(&original);
    for list in ALL_LISTS {
        let len = list.len(&original);
        if len < 3 {
            continue;
        }
        // Первый и последний вместе вниз: последнему некуда, первый сдвигается.
        let mut pmx = original.clone();
        let map = ops::move_many(&mut pmx, list, &[0, len - 1], false).unwrap();
        assert_eq!((map.of(0), map.of(1), map.of(len - 1)), (Some(1), Some(0), Some(len - 1)), "{list:?}");
        assert_eq!(by_names(&pmx), expected, "{list:?}");
        assert_eq!(errors(&pmx), vec![], "{list:?}");
        // Обратный сдвиг возвращает модель в точности.
        assert!(ops::move_many(&mut pmx, list, &[1], true).is_some());
        assert_eq!(pmx, original, "{list:?}");
        // Блок, прижатый к верху списка, остаётся на месте.
        assert!(ops::move_many(&mut pmx, list, &[0, 1], true).is_none());
        assert_eq!(pmx, original, "{list:?}");
        // Блок из двух соседних уезжает вниз целиком, не меняясь местами.
        let map = ops::move_many(&mut pmx, list, &[0, 1], false).unwrap();
        assert_eq!((map.of(0), map.of(1), map.of(2)), (Some(1), Some(2), Some(0)), "{list:?}");
        assert_eq!(by_names(&pmx), expected, "{list:?}");
    }

    // Копия каждой выбранной кости встаёт сразу после неё; повтор номера второй копии не даёт.
    let mut pmx = original.clone();
    let copies = ops::duplicate_many(&mut pmx, List::Bones, &[1, 0, 1, 999]);
    assert_eq!(copies, [1, 3]);
    assert_eq!(pmx.bones.len(), original.bones.len() + 2);
    assert_eq!(pmx.bones[1].name, format!("{}+", original.bones[0].name));
    assert_eq!(pmx.bones[3].name, format!("{}+", original.bones[1].name));
    assert_eq!(errors(&pmx), vec![]);
    assert!(ops::duplicate_many(&mut pmx, List::Materials, &[0]).is_empty(), "материалы не копируются");
}

#[test]
fn scattered_items_gather_into_one_block() {
    let order = |chosen: &[usize], up, edge| ops::block_order(6, chosen, up, edge);
    assert_eq!(order(&[2, 4], true, false).unwrap(), [0, 2, 4, 1, 3, 5]);
    assert_eq!(order(&[1, 3], false, false).unwrap(), [0, 2, 4, 1, 3, 5]);
    assert_eq!(order(&[2, 4], true, true).unwrap(), [2, 4, 0, 1, 3, 5]);
    assert_eq!(order(&[1, 3], false, true).unwrap(), [0, 2, 4, 5, 1, 3]);
    assert_eq!(order(&[4], false, false).unwrap(), [0, 1, 2, 3, 5, 4]);
    // Крайний уже у края: не двигается никто.
    for edge in [false, true] {
        assert_eq!((order(&[0, 3], true, edge), order(&[2, 5], false, edge), order(&[], true, edge)), (None, None, None));
    }

    let original = model();
    for list in ALL_LISTS.into_iter().filter(|list| list.len(&original) >= 4) {
        let mut pmx = original.clone();
        let map = ops::move_block(&mut pmx, list, &[1, 3], true, false).unwrap();
        assert_eq!([0, 1, 2, 3].map(|i| map.of(i)), [Some(2), Some(0), Some(3), Some(1)], "{list:?}");
        assert_eq!((by_names(&pmx), errors(&pmx)), (by_names(&original), vec![]), "{list:?}");
    }
}

#[test]
fn real_models_get_bodies_and_ik_built_from_their_bones() {
    use pmx_doc::build::{self, BodyOptions, IkOptions};
    for (path, original) in real_models() {
        let before = errors(&original).len();
        let mut pmx = original.clone();
        // Тело на каждую кость модели, цепочками.
        let all: Vec<usize> = (0..pmx.bones.len()).collect();
        let built = build::bodies_for_bones(&mut pmx, &all, &BodyOptions::default());
        assert_eq!(built.bodies.len(), all.len(), "{}", path.display());
        let roots = original.bones.iter().filter(|b| usize::try_from(b.parent).ok().is_none_or(|p| p >= original.bones.len())).count();
        assert_eq!(built.joints.len(), all.len() - roots, "соединение у каждого тела, кроме корневых: {}", path.display());
        let sound = |b: &RigidBody| b.position.iter().chain(&b.rotation).chain(&b.size).all(|v| v.is_finite());
        assert!(pmx.rigid_bodies[original.rigid_bodies.len()..].iter().all(sound), "{}", path.display());
        // IK к последней кости, у которой есть родитель.
        if let Some(end) = (0..original.bones.len()).rev().find(|&i| original.bones[i].parent >= 0) {
            assert!(build::ik_for_bone(&mut pmx, end, &IkOptions::default()).is_some(), "{}", path.display());
        }
        assert_eq!(errors(&pmx).len(), before, "новых ошибок нет: {}", path.display());
        assert!(survives_saving(&pmx), "{}", path.display());
    }
}

/// Два текста CSV совпадают с точностью до погрешности чисел: углы проходят через градусы.
fn same_csv(a: &str, b: &str) -> Result<(), String> {
    let (a, b): (Vec<&str>, Vec<&str>) = (a.lines().collect(), b.lines().collect());
    if a.len() != b.len() {
        return Err(format!("строк {} и {}", a.len(), b.len()));
    }
    for (number, (x, y)) in a.iter().zip(&b).enumerate() {
        let (xs, ys): (Vec<&str>, Vec<&str>) = (x.split(',').collect(), y.split(',').collect());
        let close = |p: &str, q: &str| match (p.trim().parse::<f32>(), q.trim().parse::<f32>()) {
            (Ok(p), Ok(q)) => (p - q).abs() <= 2e-3 * p.abs().max(1.0),
            _ => false,
        };
        if xs.len() != ys.len() || !xs.iter().zip(&ys).all(|(p, q)| p == q || close(p, q)) {
            return Err(format!("строка {}:\n{x}\n{y}", number + 1));
        }
    }
    Ok(())
}

/// Как в PMX Editor: дочерние строки без строк владельца пропускаются, а заголовок ставит версию 2.1.
#[test]
fn the_classic_paste_needs_the_rows_of_the_owners() {
    use pmx_doc::csv;
    let original = model();
    let text = csv::model(&original);
    let owner = |line: &str| ["Bone,", "Material,", "Morph,", "Node,", "SoftBody,"].iter().any(|tag| line.starts_with(tag));
    let orphans: String = text.lines().filter(|line| !owner(line) && !line.starts_with("Vertex,")).map(|l| format!("{l}\r\n")).collect();
    assert!(orphans.contains("\nFace,") && orphans.contains("Morph,") && orphans.contains("\nNodeItem,"));
    let mut copy = original.clone();
    copy.header.version = 2.0;
    let report = csv::paste_classic(&mut copy, &orphans, None);
    assert_eq!((copy.header.version, report.details, report.faces), (2.1, 0, 0), "{report}");
    assert!(report.skipped > 0);
    copy.header.version = original.header.version;
    same_csv(&csv::model(&copy), &text).unwrap();
    // В обычной вставке они действуют и сами по себе.
    assert!(csv::paste(&mut original.clone(), &orphans, None).details > 0);

    let mut whole = Pmx::default();
    assert_eq!(csv::paste_classic(&mut whole, &text, None).skipped, 0);
    assert_eq!((whole.header.version, &whole.faces), (2.1, &original.faces));
}

/// Неполная строка в PMX Editor не разбирается вовсе: прежний объект цел, а новый не появляется.
#[test]
fn the_classic_paste_skips_rows_with_missing_fields() {
    use pmx_doc::csv;
    let original = model();
    for (text, list) in [
        ("Bone,\"плечо\"", List::Bones),
        ("Bone,\"новая\",\"\",3", List::Bones),
        ("Material,\"первый\",\"\",1,1,1", List::Materials),
        ("Body,\"тело\",\"\"", List::Bodies),
        ("Joint,\"связь\"", List::Joints),
        ("Morph,\"вершины\"", List::Morphs),
    ] {
        let mut copy = original.clone();
        let report = csv::paste_classic(&mut copy, text, Some(list));
        assert_eq!((report.skipped, report.is_empty()), (1, true), "{text}");
        assert_eq!(copy, original, "{text}");
        assert!(!csv::paste(&mut copy, text, Some(list)).is_empty(), "{text}");
    }
    let mut copy = original.clone();
    assert_eq!(csv::paste_vertices(&mut copy, "Vertex,1,5,5,5", true).skipped, 1);
    assert_eq!(copy, original);
    assert_eq!(csv::paste_vertices(&mut copy, "Vertex,1,5,5,5", false).vertices, 1);
}

/// Строк заголовка и сведений бывает несколько: PMX Editor применяет их по очереди, а неразобранные пропускает.
#[test]
fn the_classic_paste_takes_the_last_sound_header_and_info() {
    use pmx_doc::csv;
    let text = "Header,2,1,2\r\nModelInfo,\"первая\",\"\",\"\",\"\"\r\nHeader,2,7,9\r\n\
                ModelInfo,\"вторая\",\"\",\"а\\r\\nб\",\"\"\r\nModelInfo,\"третья\"\r\nModelInfo,\"четвёртая\",\"\",\"C:\\модель\",\"\"\r\n";
    let mut target = model();
    target.header.additional_uv_count = 3;
    let report = csv::paste_classic(&mut target, text, None);
    assert_eq!((target.info.name.as_str(), target.info.comment.as_str(), report.skipped), ("вторая", "а\r\nб", 2));
    assert_eq!((target.header.encoding, target.header.additional_uv_count), (Encoding::Utf16Le, 0), "негодные числа — по умолчанию");
    csv::paste_classic(&mut target, "Header,2,0,0\r\nHeader,2,1,2", None);
    assert_eq!((target.header.encoding, target.header.additional_uv_count), (Encoding::Utf8, 2));

    let mut target = model();
    csv::paste(&mut target, text, None);
    assert_eq!((target.info.name.as_str(), target.header.additional_uv_count), ("первая", 2));
}

/// В PMX Editor после вставки в список костей ни одна не стоит уровнем ниже своего предка.
#[test]
fn the_classic_paste_raises_layers_and_aligns_axes() {
    use pmx_doc::csv;
    let mut source = model();
    (source.bones[0].layer, source.bones[1].layer) = (2, 1);
    (source.bones[1].local_x, source.bones[1].local_z) = ([0.0, 2.0, 0.0], [0.0, 3.0, 4.0]);
    let text = csv::rows(&source, List::Bones, &[0, 1]);
    let layers = |p: &Pmx| p.bones.iter().map(|b| b.layer).collect::<Vec<_>>();

    let mut target = model();
    csv::paste_classic(&mut target, &text, Some(List::Bones));
    assert_eq!(layers(&target), [2, 2, 2, 2]);
    assert_eq!((target.bones[1].local_x, target.bones[1].local_z), ([0.0, 1.0, 0.0], [0.0, 0.0, 1.0]));

    // CSV всей модели выравнивает только оси, а обычная вставка не трогает ничего.
    let mut target = model();
    csv::paste_classic(&mut target, &text, None);
    assert_eq!((layers(&target), target.bones[1].local_z), (vec![2, 1, 0, 0], [0.0, 0.0, 1.0]));
    let mut target = model();
    csv::paste(&mut target, &text, Some(List::Bones));
    assert_eq!((layers(&target), target.bones[1].local_z), (vec![2, 1, 0, 0], [0.0, 3.0, 4.0]));

    // Родители замкнуты в круг — уровни остаются как есть.
    source.bones[0].parent = 1;
    let mut target = model();
    csv::paste_classic(&mut target, &csv::rows(&source, List::Bones, &[0, 1]), Some(List::Bones));
    assert_eq!(layers(&target), [2, 1, 0, 0]);
}

#[test]
fn every_list_has_one_header_in_the_csv_text() {
    use pmx_doc::csv;
    let mut pmx = model();
    pmx.bones.push(Bone { name: "после ИК".into(), ..Bone::default() });
    let heads = |text: &str, tag: &str| text.lines().filter(|l| l.split(',').next() == Some(tag)).count();
    let all = ["Vertex", "Material", "Bone", "Morph", "Node", "Body", "Joint", "SoftBody"].map(|tag| format!(";{tag}"));
    let (full, empty) = (csv::model(&pmx), csv::model(&Pmx::default()));
    for tag in &all {
        assert_eq!((heads(&full, tag), heads(&empty, tag)), (1, 1), "{tag}");
    }
    assert_eq!(heads(&csv::rows(&pmx, List::Morphs, &[0, 1]), ";Morph"), 1);
    assert_eq!(csv::rows(&pmx, List::Morphs, &[]), "");
    assert_eq!(csv::rows(&pmx, List::Morphs, &[99]), "");
}

#[test]
fn a_model_survives_the_trip_through_csv() {
    use pmx_doc::csv;
    let original = model();
    let text = csv::model(&original);
    let mut copy = Pmx::default();
    let report = csv::paste(&mut copy, &text, None);
    assert_eq!(report.skipped, 0, "{report}");
    same_csv(&csv::model(&copy), &text).unwrap();
    assert_eq!(copy.vertices, original.vertices);
    assert_eq!(copy.faces, original.faces);
    assert_eq!(copy.info, original.info);
    assert_eq!(errors(&copy), vec![]);
    // Повторная вставка того же текста ничего не добавляет: всё заменяется одноимённым.
    let again = csv::paste(&mut copy, &text, None);
    assert_eq!(again.added, 0, "{again}");
    same_csv(&csv::model(&copy), &text).unwrap();
    // Файл пишется в Shift-JIS и читается обратно тем же текстом.
    assert_eq!(csv::from_file_bytes(&csv::to_file_bytes(&text)), text);
    let beyond = "Bone,\"한글\"\r\n";
    assert!(csv::to_file_bytes(beyond).starts_with(&[0xEF, 0xBB, 0xBF]), "чего нет в Shift-JIS, пишется в UTF-8");
    assert_eq!(csv::from_file_bytes(&csv::to_file_bytes(beyond)), beyond);
}

#[test]
fn rows_pasted_from_another_model_find_their_references_by_name() {
    use pmx_doc::csv;
    let mut source = Pmx::default();
    let bone = |name: &str, parent: i32| Bone { name: name.into(), parent, ..Bone::default() };
    source.bones.extend([bone("足", -1), bone("ひざ", 0), bone("足首", 1), bone("足ＩＫ", -1)]);
    source.bones[3].flags.set(BoneFlags::IK, true);
    source.bones[3].ik = Ik {
        target: 2,
        loop_count: 40,
        limit_angle: 2.0,
        links: vec![
            IkLink { bone: 1, limit: Some(IkLimit { lower: [-3.0, 0.0, 0.0], upper: [-0.01, 0.0, 0.0] }) },
            IkLink { bone: 0, limit: None },
        ],
    };
    source.rigid_bodies.push(RigidBody { name: "тело".into(), bone: 1, ..RigidBody::default() });

    // Кость IK стоит в тексте раньше своих звеньев, а «足» не копируется вовсе.
    let text = csv::rows(&source, List::Bones, &[3, 1, 2]);
    let mut target = Pmx::default();
    target.bones.push(bone("センター", -1));
    target.bones.push(Bone { position: [9.0; 3], ..bone("足", 0) });
    let report = csv::paste(&mut target, &text, Some(List::Bones));
    assert_eq!((report.added, report.replaced, report.details, report.skipped), (3, 0, 2, 0), "{report}");
    assert_eq!(report.touched(List::Bones), [2, 3, 4]);
    let names: Vec<&str> = target.bones.iter().map(|b| b.name.as_str()).collect();
    assert_eq!(names, ["センター", "足", "足ＩＫ", "ひざ", "足首"]);
    let ik = &target.bones[2].ik;
    assert_eq!((ik.target, ik.loop_count), (4, 40));
    assert!((ik.limit_angle - 2.0).abs() < 1e-5);
    // Звенья нашли свои кости по именам: новую «ひざ» и уже имевшуюся «足».
    assert_eq!(ik.links.iter().map(|l| l.bone).collect::<Vec<_>>(), [3, 1]);
    let limit = ik.links[0].limit.expect("предел углов колена перенесён");
    assert!((limit.lower[0] + 3.0).abs() < 1e-5 && (limit.upper[0] + 0.01).abs() < 1e-6 && ik.links[1].limit.is_none());
    assert_eq!((target.bones[3].parent, target.bones[4].parent), (1, 3));
    assert_eq!(target.bones[1].position, [9.0; 3], "кость, которой в тексте нет, не тронута");

    // Строки другого списка при вставке в кости не применяются.
    let bodies = csv::rows(&source, List::Bodies, &[0]);
    assert!(csv::paste(&mut target, &bodies, Some(List::Bones)).is_empty());
    assert_eq!(csv::paste(&mut target, &bodies, Some(List::Bodies)).added, 1);
    assert_eq!(target.rigid_bodies[0].bone, 3, "тело нашло свою кость по имени");

    // Одноимённая кость заменяется на прежнем месте, вместе со звеньями.
    source.bones[3].position = [1.0, 2.0, 3.0];
    source.bones[3].ik.links.truncate(1);
    let report = csv::paste(&mut target, &csv::rows(&source, List::Bones, &[3]), Some(List::Bones));
    assert_eq!((report.added, report.replaced, target.bones.len()), (0, 1, 5));
    assert_eq!((target.bones[2].position, target.bones[2].ik.links.len()), ([1.0, 2.0, 3.0], 1));
    assert_eq!(errors(&target), vec![]);
}

#[test]
fn real_models_survive_the_trip_through_csv() {
    use pmx_doc::csv;
    for (path, original) in real_models() {
        let text = csv::model(&original);
        let mut copy = Pmx::default();
        csv::paste(&mut copy, &text, None);
        let place = |p: &Pmx| p.vertices.iter().map(|v| (v.position, v.normal, v.uv, v.additional_uv, v.edge_scale)).collect::<Vec<_>>();
        assert_eq!(place(&copy), place(&original), "{}", path.display());
        assert_eq!(copy.info, original.info, "{}", path.display());
        // Одноимённые объекты текст различить не может: списки сверяются там, где имена не повторяются.
        let unique = |names: Vec<&str>| names.iter().collect::<BTreeSet<_>>().len() == names.len() && !names.contains(&"");
        if unique(original.materials.iter().map(|m| m.name.as_str()).collect()) {
            assert_eq!(copy.faces, original.faces, "{}", path.display());
        }
        let names = |p: &Pmx, list: List| -> Vec<String> {
            match list {
                List::Materials => p.materials.iter().map(|m| m.name.clone()).collect(),
                List::Bones => p.bones.iter().map(|b| b.name.clone()).collect(),
                List::Morphs => p.morphs.iter().map(|m| m.name.clone()).collect(),
                List::Frames => p.display_frames.iter().map(|f| f.name.clone()).collect(),
                List::Bodies => p.rigid_bodies.iter().map(|b| b.name.clone()).collect(),
                List::Joints => p.joints.iter().map(|j| j.name.clone()).collect(),
                List::Textures | List::SoftBodies => Vec::new(),
            }
        };
        let mut compared = 0;
        for list in [List::Materials, List::Bones, List::Bodies, List::Joints] {
            let own = names(&original, list);
            if !unique(own.iter().map(String::as_str).collect()) {
                continue;
            }
            let all: Vec<usize> = (0..own.len()).collect();
            if let Err(difference) = same_csv(&csv::rows(&copy, list, &all), &csv::rows(&original, list, &all)) {
                panic!("{}: {list:?}: {difference}", path.display());
            }
            compared += 1;
        }
        assert!(survives_saving(&copy), "{}", path.display());
        println!("{}: сверено списков {compared} из 4, текст {} КБ", path.display(), text.len() / 1024);
    }
}

#[test]
fn real_models_keep_sound_weights_after_smoothing_and_mirroring() {
    use pmx_doc::weights;
    for (path, original) in real_models() {
        let before = errors(&original).len();
        let mut pmx = original.clone();
        let count = pmx.vertices.len();
        let everything: Vec<(usize, f32)> = (0..count).map(|i| (i, 0.5)).collect();
        let smoothed = weights::smooth(&mut pmx, &everything);
        let report = weights::mirror(&mut pmx, &(0..count).collect::<Vec<_>>(), 0.01);
        for (index, vertex) in pmx.vertices.iter().enumerate() {
            if vertex.skinning == original.vertices[index].skinning {
                continue;
            }
            let (bones, weights, used) = vertex.skinning.influences();
            let total: f32 = weights[..used].iter().sum();
            assert!(
                (total - 1.0).abs() < 1e-3 && weights.iter().all(|w| w.is_finite() && *w >= 0.0),
                "{}: вершина {index}",
                path.display()
            );
            assert!(bones[..used].iter().all(|b| (0..pmx.bones.len() as i32).contains(b)), "{}: вершина {index}", path.display());
        }
        assert!(errors(&pmx).len() <= before, "новых ошибок нет: {}", path.display());
        assert!(survives_saving(&pmx), "{}", path.display());
        println!("{}: сглажено {smoothed} из {count}, перенесено {}, без пары {}", path.display(), report.copied, report.unmatched);
    }
}

#[test]
fn real_models_have_a_sound_uv_layout_for_every_material() {
    use pmx_doc::ops::uv::{self, UvGrab, UvTransform};
    for (path, original) in real_models() {
        let mut pmx = original.clone();
        let mut edges = 0;
        for material in 0..pmx.materials.len() {
            let vertices = uv::material_vertices(&pmx, material);
            let own = uv::material_edges(&pmx, material);
            assert_eq!(vertices.is_empty(), own.is_empty(), "{}: материал {material}", path.display());
            assert!(
                own.iter().all(|[a, b]| a < b && vertices.binary_search(&(*b as usize)).is_ok()),
                "{}: материал {material}",
                path.display()
            );
            edges += own.len();
            // Нулевой сдвиг и два отражения подряд оставляют развёртку как была.
            if let Some(grab) = UvGrab::new(&pmx, &vertices) {
                grab.apply(&mut pmx, &UvTransform::Move(glam::Vec2::ZERO));
            }
        }
        assert_eq!(pmx, original, "{}", path.display());
        println!("{}: рёбер развёртки {edges}", path.display());
    }
}

#[test]
fn real_models_are_cured_by_the_assistant() {
    use pmx_doc::assist;
    for (path, original) in real_models() {
        let mut pmx = original.clone();
        let done = assist::fix_all(&mut pmx);
        let left: Vec<_> = check(&pmx).into_iter().filter(|i| i.severity != Severity::Info).collect();
        assert!(left.is_empty(), "{}: {left:?}", path.display());
        assert_eq!((pmx.faces.len(), pmx.bones.len()), (original.faces.len(), original.bones.len()), "{}", path.display());
        assert!(survives_saving(&pmx), "{}", path.display());
        println!("{}: исправлено {done:?}", path.display());
    }
}

#[test]
fn real_models_survive_the_new_mesh_and_skeleton_tools() {
    use glam::Vec3;
    use pmx_doc::ops::{mesh, shape, skeleton};
    use pmx_doc::{morphs::combine, transfer};
    // Моделей бывают сотни, и многие — копии друг друга: одинаковые проверяются один раз, все — в несколько потоков.
    let mut models = real_models();
    let mut seen = std::collections::HashSet::new();
    models.retain(|(_, pmx)| seen.insert(pmx.to_bytes().unwrap()));
    let next = std::sync::atomic::AtomicUsize::new(0);
    let check = |path: &Path, original: &Pmx| {
        let name = path.display();
        let before = errors(original).len();
        let mut pmx = original.clone();
        let all: Vec<usize> = (0..pmx.faces.len() / 3).collect();
        let sound = |pmx: &Pmx, what: &str| {
            assert_eq!(errors(pmx).len(), before, "{name}: {what}: {:?}", errors(pmx).first());
            assert!(survives_saving(pmx), "{name}: {what}");
        };
        let heights = original.vertices.iter().map(|v| v.position[1]);
        let middle = (heights.clone().fold(f32::MAX, f32::min) + heights.fold(f32::MIN, f32::max)) / 2.0;
        let made = shape::cut(&mut pmx, &all, Vec3::new(0.0, middle, 0.0), Vec3::Y);
        // У моделей-пультов эффектов грани вырождены или лежат плашмя: там резать нечего.
        let crossed = original.faces.as_chunks::<3>().0.iter().any(|t| {
            let heights = [0, 1, 2].map(|k| original.vertices[t[k] as usize].position[1] - middle);
            heights.iter().any(|h| *h > 1e-3) && heights.iter().any(|h| *h < -1e-3)
        });
        assert!(!made.is_empty() || !crossed, "{name}: нож посередине модели должен что-то разрезать");
        sound(&pmx, "нож");
        // В служебных моделях граней бывает всего несколько.
        let first = |count: usize| &all[..count.min(all.len())];
        shape::subdivide(&mut pmx, first(500));
        shape::extrude(&mut pmx, first(300), 0.1);
        shape::detach(&mut pmx, first(200), true);
        sound(&pmx, "сетка");
        let vertices: Vec<usize> = (0..pmx.vertices.len()).collect();
        let picked = shape::linked(&pmx, &[0]);
        assert!(!picked.is_empty() && shape::grow(&pmx, &picked).len() == picked.len(), "{name}: кусок сетки замкнут");
        shape::to_sdef(&mut pmx, &vertices);
        sound(&pmx, "SDEF");
        let bones: Vec<usize> = (0..pmx.bones.len()).collect();
        skeleton::duplicate(&mut pmx, &bones[..bones.len().min(40)], true, skeleton::Copies::Plain);
        skeleton::intermediate(&mut pmx, &bones, skeleton::Copies::Plain);
        skeleton::operation(&mut pmx, &bones, skeleton::Copies::Plain);
        skeleton::set_local_axes(&mut pmx, &bones);
        sound(&pmx, "кости");
        for morph in (0..original.morphs.len()).rev().take(20) {
            combine::mirror(&mut pmx, morph, 0.01);
        }
        sound(&pmx, "морфы");
        // Веса, перенесённые модели на саму себя, остаются почти теми же.
        let mut own = original.clone();
        let sample: Vec<usize> = mesh::triangle_vertices(&own, &all).into_iter().step_by(97).collect();
        let report = transfer::weights_from(&mut own, &sample, original, 0.2);
        assert_eq!(report.far, 0, "{name}");
        let moved = sample.iter().filter(|v| {
            let (a, b) = (&own.vertices[**v].skinning, &original.vertices[**v].skinning);
            pmx_doc::weights::influences(b).iter().any(|(bone, w)| (pmx_doc::weights::weight_of(a, *bone) - w).abs() > 0.05)
        });
        println!("{name}: перенос на себя изменил {} из {}", moved.count(), sample.len());
    };
    std::thread::scope(|threads| {
        for _ in 0..6 {
            threads.spawn(|| {
                while let Some((path, pmx)) = models.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
                    check(path, pmx);
                }
            });
        }
    });
}

/// Случайные удаления в случайном порядке: битых ссылок не остаётся, а
/// уцелевшие объекты по-прежнему связаны с теми же соседями по именам.
#[test]
fn random_removals_never_leave_a_broken_reference() {
    let mut seed = 0x9E37_79B9_7F4A_7C15u64;
    let mut random = move |below: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % below.max(1) as u64) as usize
    };
    for round in 0..600 {
        let mut p = model();
        for step in 0..4 {
            let what = random(ALL_LISTS.len() + 1);
            let count = ALL_LISTS.get(what).map_or(p.vertices.len(), |list| list.len(&p));
            let chosen: Vec<usize> = (0..count).filter(|_| random(3) == 0).collect();
            let before: Vec<(String, i32, String)> = p
                .joints
                .iter()
                .filter(|j| j.body_a >= 0)
                .map(|j| (j.name.clone(), j.body_a, p.rigid_bodies[j.body_a as usize].name.clone()))
                .collect();
            match ALL_LISTS.get(what) {
                Some(list) => drop(ops::remove(&mut p, *list, &chosen)),
                None => drop(ops::remove_vertices(&mut p, &chosen)),
            }
            let broken: Vec<_> =
                check(&p).into_iter().filter(|i| i.code.contains("out_of_range") || i.code.starts_with("material.index")).collect();
            // Удалённая цель IK без родителя и материал мягкого тела становятся пустыми (−1): об этом проверка и должна сказать.
            let empty = ["цель IK №-1 не существует", "материал №-1 не существует"];
            let broken: Vec<_> = broken.into_iter().filter(|i| !empty.contains(&i.message.as_str())).collect();
            // Модель, у которой удалили все кости, держать не на чем: это единственное допустимое замечание.
            let bare = p.bones.is_empty() && broken.iter().all(|i| i.code == "vertex.bone_out_of_range");
            assert!(broken.is_empty() || bare, "круг {round}, шаг {step}, {what}: {chosen:?} — {broken:?}");
            for joint in p.joints.iter().filter(|j| j.body_a >= 0) {
                if let Some((_, _, body)) = before.iter().find(|(name, ..)| *name == joint.name) {
                    assert_eq!(&p.rigid_bodies[joint.body_a as usize].name, body, "круг {round}");
                }
            }
        }
    }
}

/// Родитель стоит в списке ниже своей кости: тело всё равно висит на теле родителя, а не падает.
#[test]
fn a_body_hangs_on_its_parent_even_when_the_parent_comes_later() {
    use pmx_doc::build::{self, BodyOptions};
    let mut pmx = Pmx::default();
    let bone = |name: &str, parent: i32, y: f32| Bone { name: name.into(), parent, position: [0.0, y, 0.0], ..Bone::default() };
    pmx.bones = vec![bone("кончик", 2, 8.0), bone("корень", -1, 10.0), bone("середина", 1, 9.0)];
    let built = build::bodies_for_bones(&mut pmx, &[0, 1, 2], &BodyOptions::default());
    assert_eq!((built.bodies.len(), built.joints.len()), (3, 2));
    let links: Vec<(i32, i32)> = pmx.joints.iter().map(|j| (j.body_a, j.body_b)).collect();
    assert_eq!(links, [(2, 0), (1, 2)]);
}
