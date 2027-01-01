//! Числа и порядок, снятые с настоящего PMX Editor 0.2.3.6: те же команды на таких же моделях.

use mmd_format::pmx::*;
use pmx_doc::ops::bone_kind::{self, BoneKind};
use pmx_doc::ops::{self, List, classic};
use pmx_doc::{csv, merge};

fn bones(count: usize) -> Pmx {
    let mut p = merge::cleared();
    p.bones = (0..count)
        .map(|i| Bone { name: format!("b{i}"), flags: BoneFlags::ROTATABLE | BoneFlags::TAIL_IS_BONE, ..Bone::default() })
        .collect();
    p.display_frames = vec![
        DisplayFrame { name: "Root".into(), special: true, items: vec![FrameItem::Bone(0)], ..DisplayFrame::default() },
        DisplayFrame { name: "表情".into(), special: true, ..DisplayFrame::default() },
    ];
    p
}

#[test]
fn the_root_frame_stays_on_the_first_bone() {
    let mut p = bones(3);
    classic::add(&mut p, List::Bones, 0, "new").unwrap();
    assert_eq!((p.bones.len(), &p.display_frames[0].items), (4, &vec![FrameItem::Bone(0)]));
    let mut p = bones(3);
    classic::move_bones(&mut p, &[1], true, false).unwrap();
    assert_eq!((p.bones[0].name.as_str(), &p.display_frames[0].items), ("b1", &vec![FrameItem::Bone(0)]));
    // Прежняя первая кость осталась в рамке, где стояла новая.
    p.display_frames[0].items.push(FrameItem::Bone(1));
    classic::move_bones(&mut p, &[1], true, false).unwrap();
    assert_eq!(p.display_frames[0].items, [FrameItem::Bone(0), FrameItem::Bone(1)]);
}

#[test]
fn a_bone_turned_into_ik_can_bend() {
    let mut p = bones(2);
    bone_kind::convert(&mut p, &[1], BoneKind::Ik);
    assert!(p.bones[1].flags.contains(BoneFlags::IK));
    assert_eq!(p.bones[1].ik.limit_angle, 1.0);
}

#[test]
fn local_axes_of_a_bone_close_to_z_are_exact() {
    let mut p = bones(2);
    p.bones[0].position = [1.0, 0.968_647, -1.0];
    p.bones[1].position = [1.0, 1.0, 2.808_799_7];
    p.bones[0].tail_bone = 1;
    ops::skeleton::set_local_axes(&mut p, &[0]);
    for (found, wanted) in
        [(p.bones[0].local_x, [0.0, 0.008_231_37, 0.999_966_14]), (p.bones[0].local_z, [0.0, -0.999_966_14, 0.008_231_37])]
    {
        assert!(found.iter().zip(wanted).all(|(a, b): (_, f32)| (a - b).abs() < 2e-5), "{found:?}");
    }
}

#[test]
fn sdef_of_two_bones_in_one_place_has_its_centre_there() {
    let mut p = bones(2);
    let place = [-3.899_002, -2.75, -8.361_74];
    p.bones.iter_mut().for_each(|b| b.position = place);
    let skinning = Skinning::Sdef { bones: [0, 1], weight: 0.25, c: [1.0, 2.0, 3.0], r0: [0.0; 3], r1: [0.0; 3] };
    p.vertices.push(Vertex { skinning, ..Vertex::default() });
    ops::shape::normalize_sdef(&mut p);
    assert!(matches!(p.vertices[0].skinning, Skinning::Sdef { c, .. } if c == place));
}

#[test]
fn an_x_file_opens_without_flags_and_empty_materials() {
    let text = b"xof 0302txt 0064\nMesh { 3; 0;0;0;, 0;3;0;, 1;0;0;; 1; 3;0,1,2;; MeshMaterialList { 2; 1; 1; \
        Material a { 1;1;1;1;; 5; 0;0;0;; 0;0;0;; TextureFilename { \"b.bmp\"; } } Material c { 1;1;1;1;; 5; 0;0;0;; 0;0;0;; } } }";
    let (mut p, _) = mmd_format::xfile::read(text, "", 1.0).unwrap();
    assert_eq!(p.materials.len(), 2);
    classic::plain_x(&mut p, |n| format!("m{n}"));
    let m = &p.materials[0];
    assert_eq!((p.materials.len(), p.textures.len(), m.name.as_str(), m.index_count), (1, 0, "m1", 3));
    assert_eq!((m.flags, m.sphere_mode), (MaterialFlags::empty(), SphereMode::Multiply));
    assert_eq!(p.bones[0].tail_offset, [0.0; 3]);
}

#[test]
fn a_fraction_in_a_whole_column_is_zero() {
    for (text, layer) in [("2", 2), ("-3", -3), ("2.0", 2), ("1.5", 0), ("2.9", 0), ("1e1", 0), ("", 0), ("два", 0)] {
        let mut p = bones(1);
        let mut row: Vec<String> = csv::rows(&p, List::Bones, &[0]).lines().last().unwrap().split(',').map(str::to_owned).collect();
        row[3] = text.into();
        csv::paste_classic(&mut p, &row.join(","), Some(List::Bones));
        assert_eq!(p.bones[0].layer, layer, "{text}");
    }
}

#[test]
fn csv_keeps_what_the_original_keeps() {
    // Кость без IK пишется с пределом в один радиан и читается обратно такой же.
    let mut p = bones(1);
    let text = csv::rows(&p, List::Bones, &[0]);
    assert!(text.trim_end().ends_with(",\"\",0,57.29578"), "{text}");
    let was = p.clone();
    csv::paste_classic(&mut p, &text, Some(List::Bones));
    assert_eq!(p.bones, was.bones);

    // Незакрытая кавычка: поле кончается ближайшей запятой.
    csv::paste_classic(&mut p, "Header,2,0,1\r\nModelInfo,\"a\",\"b\",\"first\\r\\nsecond, 2 ,\"\"\r\n", None);
    assert_eq!((p.info.name.as_str(), p.info.comment.as_str(), p.info.comment_en.as_str()), ("a", "first\r\nsecond", "2"));

    // Заголовок называет один набор UV, а у прежней вершины занято два.
    p.header.additional_uv_count = 2;
    p.vertices = vec![Vertex { additional_uv: [[0.0; 4], [-5.925_235_7, -7.297_802, 0.0, 0.0], [0.0; 4], [0.0; 4]], ..Vertex::default() }];
    csv::paste_classic(&mut p, "Header,2,0,1\r\n", None);
    assert_eq!((p.header.additional_uv_count, p.vertices[0].additional_uv[1][0]), (2, -5.925_235_7));
}
