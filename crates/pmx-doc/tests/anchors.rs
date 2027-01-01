use mmd_format::pmx::{Bone, BoneFlags, Material, Pmx, Skinning, Vertex};
use pmx_doc::anchors::{
    Anchor, Guide, Mode, Shape, add_child, add_mirror, add_numbered_mirror, along_bone, duplicate, file, from_weights, inside, remove,
    weigh,
};
use pmx_doc::{Document, Sections};

/// Рука из двух костей вдоль X и вершины вдоль неё.
fn arm() -> Pmx {
    let mut p = Pmx::default();
    let bone = |name: &str, x: f32, parent: i32| Bone {
        name: name.into(),
        position: [x, 0.0, 0.0],
        parent,
        tail_offset: [2.0, 0.0, 0.0],
        ..Bone::default()
    };
    p.bones = vec![bone("左腕", 0.0, -1), bone("左ひじ", 2.0, 0), bone("右腕", 0.0, -1), bone("右ひじ", -2.0, 2)];
    p.vertices = (0..=40).map(|n| Vertex { position: [n as f32 * 0.1, 0.1, 0.05], ..Vertex::default() }).collect();
    p.faces = (0..39).flat_map(|n| [n, n + 1, n + 2]).collect();
    p.materials.push(Material { name: "кожа".into(), index_count: 60, ..Material::default() });
    p.materials.push(Material { name: "ткань".into(), index_count: 57, ..Material::default() });
    p
}

fn pair(pmx: &Pmx, shape: Shape) -> Vec<Anchor> {
    let mut list = Vec::new();
    for bone in 0..2 {
        list.extend(along_bone(pmx, &list, bone, shape, false));
    }
    list
}

#[test]
fn neighbours_share_the_vertices_between_them() {
    for shape in Shape::ALL {
        for guide in Guide::ALL {
            let mut pmx = arm();
            let mut list = pair(&pmx, shape);
            list.iter_mut().for_each(|a| a.guide = guide);
            assert!(weigh::apply(&mut pmx, &list, &[0, 1], false) > 0, "{shape:?} {guide:?}");
            assert_eq!(pmx.vertices[5].skinning, Skinning::Bdef1 { bone: 0 }, "{shape:?} {guide:?}");
            assert_eq!(pmx.vertices[35].skinning, Skinning::Bdef1 { bone: 1 }, "{shape:?} {guide:?}");
            assert!(matches!(pmx.vertices[20].skinning, Skinning::Bdef2 { .. }), "{shape:?} {guide:?}");
        }
    }
}

#[test]
fn a_mask_limits_the_vertices() {
    let mut pmx = arm();
    let mut list = pair(&pmx, Shape::Capsule);
    let all = inside(&pmx, &list, 0).len();
    list[0].except_vertices = vec![3, 4];
    assert_eq!(inside(&pmx, &list, 0).len(), all - 2);
    list[0].materials = vec![1];
    assert!(inside(&pmx, &list, 0).iter().all(|v| *v >= 20));
    (list[0].materials, list[0].vertices) = (vec![], vec![5]);
    assert_eq!(inside(&pmx, &list, 0), [5]);
    list[1].weighs = false;
    assert_eq!(weigh::apply(&mut pmx, &list, &[1], false), 0);
}

#[test]
fn mirrors_children_and_copies_keep_their_links() {
    let pmx = arm();
    let mut list = pair(&pmx, Shape::Cylinder);
    let mirror = add_mirror(&mut list, &pmx, 1).unwrap();
    assert_eq!((list[mirror].name.as_str(), list[mirror].bone, list[mirror].points[0][0]), ("右ひじA1", 3, -list[1].points[0][0]));
    assert!(duplicate(&mut list, mirror, false).is_none(), "отражение не повторяется");
    assert_eq!(add_child(&mut list, 0, Shape::Sphere), Some(1));
    assert_eq!((list[1].parent, list[1].bone, list[2].mirror, list[3].mirror), (Some(0), -1, Some(3), Some(2)));
    let copy = duplicate(&mut list, 2, true).unwrap();
    let pair = list[copy].mirror.unwrap();
    assert_eq!((list[copy].name.as_str(), list[pair].mirror, list[pair].reflected), ("左ひじA1+", Some(copy), true));
    remove(&mut list, &[0]);
    assert_eq!(list.len(), 4, "вместе с анкером ушло его дополнение");
    remove(&mut list, &[0]);
    assert_eq!(list.len(), 2, "вместе с анкером ушло отражение");
    assert_eq!((list[0].mirror, list[1].mirror), (Some(1), Some(0)));
}

#[test]
fn a_numbered_mirror_takes_the_first_free_name() {
    let pmx = arm();
    let mut list = pair(&pmx, Shape::Cylinder);
    (list[0].name, list[1].name) = ("左腕A3".into(), "右腕A1".into());
    let place = add_numbered_mirror(&mut list, &pmx, 0).unwrap();
    assert_eq!((list[place].name.as_str(), list[place].mirror), ("右腕A2", Some(0)));
    let mut list = pair(&pmx, Shape::Cylinder);
    list[0].name = "abc".into();
    let place = add_numbered_mirror(&mut list, &pmx, 0).unwrap();
    assert_eq!(list[place].name, "M-abc1");
}

#[test]
fn every_shape_turns_into_every_other() {
    let pmx = arm();
    for from in Shape::ALL {
        let anchor = along_bone(&pmx, &[], 0, from, false).unwrap();
        for to in Shape::ALL {
            let made = anchor.reshaped(to);
            assert_eq!(made.points.len(), to.point_count());
            assert!(made.contains([1.0, 0.0, 0.0].into()), "{from:?} → {to:?}");
        }
    }
}

#[test]
fn a_skeleton_file_reads_back() {
    let pmx = arm();
    let mut list = pair(&pmx, Shape::Cube);
    list[0].name = "<а & б>".into();
    (list[0].materials, list[1].except_vertices, list[1].mode) = (vec![1], vec![2, 7], Mode::Sdef);
    add_child(&mut list, 0, Shape::Capsule);
    add_mirror(&mut list, &pmx, 2);
    let read = file::read(&file::write(&pmx, &list, true)).unwrap();
    assert_eq!(read.has(), [true, false, false, false, true]);
    let (mut other, mut back) = (arm(), Vec::new());
    other.bones.reverse();
    read.put(&mut other, &mut back, file::Choice { load: [true; 5], clear: [true; 5] }, true);
    assert_eq!((back, &other.bones), (list, &pmx.bones));
    assert!(file::read("<SkeletonData><Anchor></SkeletonData>").is_none());
    assert!(file::read("мусор").is_none());
}

#[test]
fn anchors_are_undone_together_with_the_model() {
    let mut doc = Document::new(arm(), None);
    let list = pair(doc.pmx(), Shape::Cube);
    assert!(doc.edit_anchors("Добавить анкеры", Sections::NONE, None, |a, _| *a = list.clone()));
    assert!(doc.edit_anchors("Веса", Sections::VERTICES, None, |a, p| {
        weigh::apply(p, a, &[0, 1], false);
    }));
    let weighed = doc.pmx().clone();
    doc.edit("Удалить кость", Sections::BONES, |p| {
        p.bones.remove(0);
    });
    assert_eq!((doc.anchors()[0].bone, doc.anchors()[1].bone), (-1, 0), "номера костей сдвинулись");
    assert!(doc.undo());
    assert_eq!((doc.anchors(), doc.pmx()), (&list[..], &weighed));
    assert!(doc.undo() && doc.undo());
    assert!(doc.anchors().is_empty() && !doc.is_dirty());
    assert!(doc.redo());
    assert_eq!(doc.anchors(), list);
    assert!(!doc.edit_anchors("Ничего", Sections::NONE, None, |_, _| {}));
}

#[test]
fn anchors_grow_around_existing_weights() {
    let mut pmx = arm();
    for (n, v) in pmx.vertices.iter_mut().enumerate() {
        v.skinning = Skinning::Bdef1 { bone: i32::from(n > 20) };
    }
    let list = from_weights(&pmx);
    assert_eq!(list.len(), 2);
    assert_eq!(inside(&pmx, &list, 0), (0..=20).collect::<Vec<_>>());
    assert_eq!(inside(&pmx, &list, 1), (21..=40).collect::<Vec<_>>());
}

#[test]
fn bones_of_a_skeleton_file_are_read_like_csv_of_the_old_editor() {
    let axes = |p: &mut Pmx| {
        p.bones[1].flags |= BoneFlags::LOCAL_AXES;
        (p.bones[1].local_x, p.bones[1].local_z) = ([2.0, 0.0, 0.0], [1.0, 0.0, 1.0]);
    };
    let mut source = Pmx { bones: vec![Bone { name: "а".into(), layer: 3, ..Bone::default() }, Bone::default()], ..Pmx::default() };
    (source.bones[1].name, source.bones[1].parent) = ("б".into(), 0);
    axes(&mut source);
    let mut read = file::read(&file::write(&source, &[], true)).unwrap();
    read.bones.push("Bone,\"неполная\",\"\",0".into());
    let choice = file::Choice { load: [true; 5], clear: [true; 5] };
    let (mut old, mut plain) = (Pmx::default(), Pmx::default());
    read.put(&mut old, &mut Vec::new(), choice, true);
    read.put(&mut plain, &mut Vec::new(), choice, false);
    assert_eq!((old.bones.len(), plain.bones.len()), (2, 3));
    assert_eq!((old.bones[1].local_x, old.bones[1].local_z.map(f32::round)), ([1.0, 0.0, 0.0], [0.0, 0.0, 1.0]));
    assert_eq!(plain.bones[1].local_x, [2.0, 0.0, 0.0]);
    assert_eq!(old.bones[1].layer, 0, "уровень предка не навязывается");
}

#[test]
fn anchors_lose_numbers_the_model_does_not_have() {
    let mut anchor = Anchor::new(Shape::Sphere, vec![[0.0; 3], [1.0, 0.0, 0.0]]);
    (anchor.bone, anchor.vertices, anchor.materials) = (1, vec![0, 5], vec![2]);
    let pmx = Pmx { bones: vec![Bone::default()], vertices: vec![Default::default(); 2], ..Pmx::default() };
    let mut list = vec![anchor];
    pmx_doc::anchors::fit(&mut list, &pmx);
    assert_eq!((list[0].bone, &list[0].vertices[..], list[0].materials.len()), (-1, &[0][..], 0));
}
