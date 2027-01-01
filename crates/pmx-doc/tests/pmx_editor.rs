//! Числа здесь получены от самого PMX Editor 0.2.3.6: его методы запущены на этих же моделях.
//! Где он ошибается, это сказано у проверки, а верное число посчитано.

use mmd_format::pmx::{Bone, BoneFlags, Material, Morph, MorphOffsets, MorphPanel, Pmx, Skinning, Vertex, VertexOffset};
use pmx_doc::ops::{classic, mesh, shape};
use pmx_doc::places::Places;

const POINTS: [[f32; 3]; 3] = [[9.0; 3], [1.0, 2.0, 3.0], [4.0, 5.0, 6.0]];

fn sdef(bones: [i32; 2], weight: f32) -> Skinning {
    let [c, r0, r1] = POINTS;
    Skinning::Sdef { bones, weight, c, r0, r1 }
}

fn two(bones: [i32; 2], weight: f32) -> Skinning {
    Skinning::Bdef2 { bones, weight }
}

/// Полоса 2×1 из двух материалов; у каждой вершины своя привязка.
fn strip() -> Pmx {
    let (bones, weights) = ([1, 2, 3, 0], [0.25, 0.5, 0.125, 0.0]);
    let skins = [
        two([1, 2], 0.25),
        Skinning::Bdef4 { bones, weights },
        sdef([1, 2], 0.25),
        Skinning::Qdef { bones: [2, 1, 3, 0], weights },
        two([1, 2], 1.0),
        sdef([3, 3], 0.5),
    ];
    let places = [[0.0, 0.0, 0.0], [0.0, 1.0, 0.0], [1.0, 1.0, 0.0], [1.0, 0.0, 0.0], [2.0, 1.0, 0.0], [2.0, 0.0, 0.0]];
    let rows = [2, 3].map(|vertex| VertexOffset { vertex, offset: [vertex as f32, 0.0, 0.0] });
    Pmx {
        vertices: places.into_iter().zip(skins).map(|(position, skinning)| Vertex { position, skinning, ..Vertex::default() }).collect(),
        faces: vec![0, 1, 2, 0, 2, 3, 3, 2, 4, 3, 4, 5],
        materials: vec![Material { index_count: 6, ..Material::default() }; 2],
        bones: [[0.0; 3], [0.0, 2.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 3.0]].map(|position| Bone { position, ..Bone::default() }).to_vec(),
        morphs: vec![Morph {
            name: "m".into(),
            name_en: String::new(),
            panel: MorphPanel::Other,
            offsets: MorphOffsets::Vertex(rows.to_vec()),
        }],
        ..Pmx::default()
    }
}

fn skins(p: &Pmx) -> Vec<Skinning> {
    p.vertices.iter().map(|v| v.skinning).collect()
}

#[test]
fn bdef_and_qdef_sort_the_places_and_leave_the_sums() {
    let all = [0, 1, 2, 3, 4, 5];
    let sorted = [0.5, 0.25, 0.125, 0.0];
    let mut p = strip();
    classic::set_deform(&mut p, &all, false);
    let four = |bones| Skinning::Bdef4 { bones, weights: sorted };
    let wanted =
        [two([2, 1], 0.75), four([2, 1, 3, 0]), two([1, 2], 0.25), four([1, 2, 3, 0]), Skinning::Bdef1 { bone: 1 }, two([3, 3], 0.5)];
    assert_eq!(skins(&p), wanted);

    let mut p = strip();
    classic::set_deform(&mut p, &all, true);
    // Пустые места PMX Editor писал костью −1, у нас там кость 0.
    let pair = |bones: [i32; 2], w: f32| Skinning::Qdef { bones: [bones[0], bones[1], 0, 0], weights: [w, 1.0 - w, 0.0, 0.0] };
    let four = |bones| Skinning::Qdef { bones, weights: sorted };
    let wanted =
        [pair([2, 1], 0.75), four([2, 1, 3, 0]), pair([2, 1], 0.75), four([1, 2, 3, 0]), Skinning::Bdef1 { bone: 1 }, pair([3, 3], 0.5)];
    assert_eq!(skins(&p), wanted);

    let mut p = strip();
    p.vertices[0].skinning = Skinning::Bdef4 { bones: [2, 3, -1, 1], weights: [0.0, 0.0, 0.5, 0.0] };
    classic::set_deform(&mut p, &[0], true);
    assert_eq!(p.vertices[0].skinning, Skinning::Bdef1 { bone: 2 });
}

#[test]
fn torn_faces_take_vertices_and_morph_rows_corner_by_corner() {
    let mut p = strip();
    assert_eq!(shape::detach_corners(&mut p, &[0, 1, 2], true), 6);
    assert_eq!(p.faces, [0, 1, 2, 6, 7, 8, 9, 10, 11, 3, 4, 5]);
    let from: Vec<usize> = p.vertices[6..].iter().map(|v| strip().vertices.iter().position(|o| o == v).unwrap()).collect();
    assert_eq!(from, [0, 2, 3, 3, 2, 4]);
    let MorphOffsets::Vertex(rows) = &p.morphs[0].offsets else { panic!() };
    assert_eq!(
        rows.iter().map(|r| (r.vertex, r.offset[0])).collect::<Vec<_>>(),
        [(2, 2.0), (3, 3.0), (7, 2.0), (10, 2.0), (8, 3.0), (9, 3.0)]
    );
}

#[test]
fn the_knife_puts_new_pieces_at_the_end_of_the_material() {
    let mut p = strip();
    // Прямая от (−0,5; 0,5) до (2,5; 0,6).
    let off = |v: [f32; 3]| (v[1] - 0.5) * 3.0 - (v[0] + 0.5) * 0.1;
    let made = shape::cut_edges(&mut p, &[0, 1, 2], |a, b| (off(a) * off(b) < 0.0).then(|| off(a) / (off(a) - off(b))));
    assert_eq!(made.len(), 4);
    assert_eq!(p.faces, [1, 2, 7, 3, 0, 7, 7, 6, 1, 7, 0, 6, 7, 8, 3, 7, 2, 8, 2, 4, 9, 3, 4, 5, 9, 8, 2, 9, 3, 8]);
    assert_eq!([0, 1].map(|m| p.materials[m].index_count), [18, 12]);
    for (v, at) in [(6, [0.0, 0.51666665]), (7, [0.5344827, 0.5344827]), (8, [1.0, 0.55]), (9, [1.5689656, 0.56896555])] {
        assert!((0..2).all(|k| (p.vertices[v].position[k] - at[k]).abs() < 1e-5), "{:?}", p.vertices[v].position);
    }
}

#[test]
fn the_centre_of_an_sdef_vertex_with_bones_in_one_place_is_that_place() {
    let mut p = strip();
    assert_eq!(shape::normalize_sdef(&mut p), 2);
    for (v, at) in [(2, [0.6, 0.8, 0.0]), (5, [0.0, 0.0, 3.0])] {
        let Skinning::Sdef { c, .. } = p.vertices[v].skinning else { panic!() };
        assert!((0..3).all(|k| (c[k] - at[k]).abs() < 1e-5), "{c:?}");
    }
}

#[test]
fn a_bone_is_in_front_of_a_face_by_its_nearest_point() {
    use classic::Nearest;
    let bones = |p: &mut Pmx, all: &[([f32; 3], [f32; 3])]| {
        p.bones =
            all.iter().map(|(position, tail_offset)| Bone { position: *position, tail_offset: *tail_offset, ..Bone::default() }).collect();
    };
    let mut p = Pmx {
        vertices: [[-1.0, -1.0, 0.0], [1.0, -1.0, 0.0], [0.0, 2.0, 0.0]].map(|position| Vertex { position, ..Vertex::default() }).to_vec(),
        faces: vec![0, 1, 2],
        materials: vec![Material { index_count: 3, ..Material::default() }],
        ..Pmx::default()
    };
    // Запущенный PMX Editor ошибается в обоих случаях: он судит о стороне по продолжению кости
    // за её начало. Числа здесь посчитаны руками.
    // Обе кости позади грани, продолжение первой проходит перед ней: 26 против 36.
    // Первая перед гранью, её продолжение позади: 26 · 25 против 36.
    for (z, nearest) in [(-1.0, 0), (1.0, 1)] {
        bones(&mut p, &[([5.0, 0.0, z], [4.0, 0.0, z]), ([0.0, 0.0, -6.0], [0.0; 3])]);
        assert_eq!(classic::bind_to_nearest(&mut p, &[0, 1, 2], &[0, 1], Nearest { along: true, by_face: true }), 3);
        assert_eq!(skins(&p), [Skinning::Bdef1 { bone: nearest }; 3], "{z}");
    }
}

#[test]
fn of_bones_with_a_common_end_the_first_is_taken() {
    let mut p = strip();
    let joint = [0.1, 0.2, -5.3];
    for n in 1..100 {
        let n = n as f32;
        let from = [0.37 * n, -0.73 * n, -5.3 - 0.19 * n];
        p.bones = vec![Bone { position: from, tail_bone: 1, ..Bone::default() }, Bone { position: joint, ..Bone::default() }];
        p.bones[0].flags |= BoneFlags::TAIL_IS_BONE;
        p.bones[1].tail_offset = [0.3, 0.1, -2.0];
        classic::bind_to_nearest(&mut p, &[0], &[0, 1], classic::Nearest { along: true, by_face: false });
        assert_eq!(p.vertices[0].skinning, Skinning::Bdef1 { bone: 0 }, "{n}");
    }
}

#[test]
fn only_the_chosen_bones_are_taken_by_their_own_numbers() {
    // С выбранными костями 2 и 3 PMX Editor брал по номеру в списке выбранных кость 0.
    for by_face in [false, true] {
        let mut p = strip();
        classic::bind_to_nearest(&mut p, &[0, 1, 2, 3, 4, 5], &[2, 3], classic::Nearest { along: false, by_face });
        assert_eq!(skins(&p), [Skinning::Bdef1 { bone: 2 }; 6]);
    }
}

#[test]
fn sprayed_places_are_sorted_only_when_the_stroke_ends() {
    let puffed = |bone: i32, more: f32| -> Vec<Skinning> {
        let end = |skin: &Skinning| {
            let mut places = Places::from(skin);
            (0..2).for_each(|_| places.puff(bone, more));
            places.settle_puffs(false);
            places.skinning()
        };
        skins(&strip()).iter().map(end).collect()
    };
    let close = |a: &Skinning, b: &Skinning| {
        let ((bones, w, n), (own, x, m)) = (a.influences(), b.influences());
        assert!(std::mem::discriminant(a) == std::mem::discriminant(b) && n == m && bones[..n] == own[..n], "{a:?} {b:?}");
        assert!((0..n).all(|k| (w[k] - x[k]).abs() < 1e-5), "{a:?} {b:?}");
    };
    let four = |bones, a: f32| Skinning::Bdef4 { bones, weights: [a, 1.0 - a, 0.125, 0.0] };
    let new = puffed(3, 0.3);
    // Вершину 2 с чужой костью PMX Editor оставлял SDEF с прежними точками: это его ошибка.
    let wanted = [
        two([3, 2], 0.85),
        four([3, 2, 3, 0], 0.85),
        two([3, 2], 0.85),
        // Третья — бывшая QDEF.
        four([3, 1, 3, 0], 0.85),
        two([3, 1], 0.6),
        Skinning::Bdef1 { bone: 3 },
    ];
    new.iter().zip(&wanted).for_each(|(a, b)| close(a, b));
    // Со своими костями SDEF остаётся SDEF: вес кости 1 стал 0,45.
    let own = puffed(1, 0.1);
    close(&own[2], &sdef([1, 2], 0.45));
    close(&own[1], &four([2, 1, 3, 0], 0.55));
    close(&own[3], &four([1, 2, 3, 0], 0.7));
}

#[test]
fn faces_that_look_at_each_other_leave_the_normal_alone() {
    let mut p = strip();
    (p.vertices[0].position, p.vertices[1].position) = ([0.1, 0.2, 0.7], [0.3, 1.1, 0.13]);
    p.faces = vec![0, 1, 2, 1, 0, 2];
    p.materials.truncate(1);
    assert_eq!(mesh::average_face_normals(&mut p, &[0, 1, 2]), 0);
    assert_eq!(mesh::recompute_normals(&mut p, &[0, 1, 2]), 0);
}
