//! Поза PMX Editor. Числа сняты с работающего PMX Editor 0.2.3.6.

use mmd_format::pmx::*;
use mmd_format::vmd::{BoneKey, Vmd};
use pmx_anim::glam::{Quat, Vec3};
use pmx_anim::{BoneShift, Inputs, Motion, Pose, Rig, deform, morphed_materials_strictly};

/// Модель, чьи числа сняты с PMX Editor 0.2.3.6: шесть вершин с каждым видом привязки и IK, чья цель сама ведёт IK.
fn bent() -> Pmx {
    let bone = |name: &str, parent: i32, position: [f32; 3]| {
        let mut bone = Bone { name: name.into(), parent, position, ..Bone::default() };
        bone.flags |= BoneFlags::ROTATABLE | BoneFlags::MOVABLE | BoneFlags::ENABLED | BoneFlags::VISIBLE;
        bone
    };
    let ik = |target: i32, links: &[i32]| Ik {
        target,
        loop_count: 20,
        limit_angle: 1.0,
        links: links.iter().map(|&bone| IkLink { bone, limit: None }).collect(),
    };
    let mut pmx = Pmx::default();
    pmx.header.version = 2.1;
    pmx.bones = vec![
        bone("b0", -1, [0.0, 0.0, 0.0]),
        bone("b1", 0, [0.0, 1.0, 0.0]),
        bone("b2", 1, [0.0, 2.0, 0.0]),
        bone("b3", -1, [3.0, 0.0, 0.0]),
        bone("b4", 3, [3.0, 2.0, 0.0]),
        bone("b5", 4, [3.0, 4.0, 0.5]),
        bone("b6", 4, [3.5, 4.0, 0.0]),
        bone("b7", 6, [3.5, 5.0, 0.0]),
        bone("b8", -1, [4.0, 3.0, 0.0]),
    ];
    (pmx.bones[5].ik, pmx.bones[8].ik) = (ik(7, &[4]), ik(5, &[4, 3]));
    for goal in [5, 8] {
        pmx.bones[goal].flags |= BoneFlags::IK;
    }
    let sdef = Skinning::Sdef { bones: [0, 1], weight: 0.5, c: [0.2, 1.0, 0.0], r0: [0.0, 0.5, 0.0], r1: [0.0, 1.5, 0.0] };
    let skinnings = [
        Skinning::Bdef4 { bones: [0, 1, 2, 0], weights: [0.6, 0.6, 0.3, 0.0] },
        sdef,
        Skinning::Qdef { bones: [0, 1, 2, 0], weights: [0.5, 0.3, 0.2, 0.0] },
    ];
    pmx.vertices = skinnings
        .into_iter()
        .map(|skinning| Vertex { position: [0.3, 1.1, 0.2], normal: [0.0, 1.0, 0.0], skinning, ..Vertex::default() })
        .collect();
    pmx.faces = vec![0, 1, 2];
    pmx.materials = vec![Material { name: "m".into(), index_count: 3, diffuse: [1.0; 4], ..Material::default() }];
    let half = MaterialOffset {
        material: 0,
        op: MaterialOp::Multiply,
        diffuse: [0.5; 4],
        specular: [1.0; 3],
        specular_power: 1.0,
        ambient: [1.0; 3],
        edge_color: [1.0; 4],
        edge_size: 1.0,
        texture: [1.0; 4],
        sphere: [1.0; 4],
        toon: [1.0; 4],
    };
    pmx.morphs = vec![
        Morph {
            name: "темнее".into(), offsets: MorphOffsets::Material(vec![half]), name_en: String::new(), panel: MorphPanel::Other
        },
        Morph {
            name: "группа".into(),
            offsets: MorphOffsets::Group(vec![GroupOffset { morph: 0, ratio: 1.0 }]),
            name_en: String::new(),
            panel: MorphPanel::Other,
        },
    ];
    pmx
}

/// Поза, в которой снимались числа. `size` — размер нижней кости.
fn posed(pmx: &Pmx, size: [f32; 3]) -> Pose {
    let mut shifts = vec![BoneShift::default(); pmx.bones.len()];
    shifts[0].scale = size.into();
    shifts[1].rotation = Quat::from_xyzw(0.0, 0.0, 0.5, 0.866_025_4);
    shifts[2].rotation = Quat::from_xyzw(0.707_106_77, 0.0, 0.0, 0.707_106_77);
    shifts[8].translation = Vec3::new(0.5, 0.0, 0.5);
    let inputs = Inputs { shifts: &shifts, morphs: &[1.0, 1.0], editor: true, ..Inputs::default() };
    let mut pose = Rig::new(pmx).begin_with(pmx, &inputs).finish();
    pose.sdef_scale = true;
    pose
}

fn near(ours: [f32; 3], theirs: [f32; 3], what: &str) {
    assert!(Vec3::from(ours).distance(theirs.into()) < 2e-4, "{what}: {ours:?}, а не {theirs:?}");
}

#[test]
fn vertices_follow_bones_as_in_a_running_pmx_editor() {
    let pmx = bent();
    // BDEF4 с суммой весов 1,5, SDEF с чужой точкой сгиба и QDEF.
    let plain = deform(&pmx, &posed(&pmx, [1.0; 3]));
    near(plain[0].position, [0.036795, 1.295885, -0.02], "BDEF4");
    near(plain[1].position, [0.108253, 1.1625, 0.2], "SDEF");
    near(plain[2].position, [0.219357, 1.208968, -0.097246], "QDEF");
    // SDEF у растянутой кости оригинал считает с ошибкой, она не повторена.
    let stretched = deform(&pmx, &posed(&pmx, [1.5; 3]));
    near(stretched[0].position, [0.055192, 1.943827, -0.03], "BDEF4 у растянутой кости");
    near(stretched[2].position, [0.329036, 1.813452, -0.14587], "QDEF у растянутой кости");
    // Размер по осям разный: оси верхних костей стоят не под прямым углом.
    let askew = deform(&pmx, &posed(&pmx, [1.5, 1.25, 1.0]));
    near(askew[0].position, [0.055192, 1.619856, -0.02], "BDEF4 у перекошенной кости");
    near(askew[2].position, [0.299747, 1.604815, -0.106907], "QDEF у перекошенной кости");
}

/// «Сбрасывать повороты звеньев» выключено: звено помнит поворот и за то время, пока его IK выключен.
#[test]
fn links_keep_their_turns_while_ik_is_off_as_in_a_running_pmx_editor() {
    let pmx = bent();
    let rig = Rig::new(&pmx);
    let mut shifts = vec![BoneShift::default(); pmx.bones.len()];
    let mut turns = Vec::new();
    let mut shown = |shifts: &[BoneShift], off: bool| {
        let inputs = Inputs { shifts, ik_from: &turns, ik_off: &[off; 9], editor: true, ..Inputs::default() };
        let pose = rig.begin_with(&pmx, &inputs).finish();
        turns.clone_from(&pose.ik_turns);
        pose.skin[6].w_axis.truncate()
    };
    shown(&shifts, false);
    shifts[8].translation = Vec3::new(0.5, 0.0, 0.5);
    // Кость 6 стоит за звеном, но сама не звено: она остаётся там, куда её привёл прошлый поворот.
    for (off, theirs) in [(false, [-1.2591, 2.559443, 0.0]), (true, [0.0; 3]), (false, [0.777676, 1.940875, 2.918749])] {
        let ours = shown(&shifts, off);
        // Поворот прошёл через два подбора подряд: сдвиг позы на миллионную меняет ответ на тысячные.
        assert!(ours.distance(theirs.into()) < 1e-2, "IK выключен: {off}: {ours}, а не {theirs:?}");
    }
}

#[test]
fn a_target_that_leads_its_own_ik_is_reached_as_in_a_running_pmx_editor() {
    let pmx = bent();
    let pose = posed(&pmx, [1.0; 3]);
    for (bone, theirs) in [(3, [0.015516, -0.304676, 0.005172]), (5, [-0.487092, 2.906425, 1.104019]), (7, [0.021673, 3.797666, 0.94761])] {
        let ours = pose.skin[bone].w_axis.truncate();
        // Подбор кончается за десятки шагов с арккосинусом, последние знаки у каждого свои.
        assert!(ours.distance(theirs.into()) < 3e-3, "{}: {ours}, а не {theirs:?}", pmx.bones[bone].name);
    }
}

#[test]
fn a_morph_reached_twice_multiplies_twice_in_pmx_editor() {
    let pmx = bent();
    let materials = morphed_materials_strictly(&pmx, &posed(&pmx, [1.0; 3]));
    assert_eq!(materials[0].0.diffuse, [0.25; 4]);
}

#[test]
fn steep_curves_and_keys_of_one_frame_give_what_a_running_pmx_editor_gives() {
    let mut steep = [20; 64];
    for channel in 0..4 {
        (steep[channel], steep[4 + channel], steep[8 + channel], steep[12 + channel]) = (127, 0, 0, 127);
    }
    let key =
        |frame, x| BoneKey { name: "b0".into(), frame, position: [x, 0.0, 0.0], rotation: [0.0, 0.0, 0.0, 1.0], interpolation: steep };
    // В нулевом кадре два ключа: действует последний.
    let motion = Motion::for_editor(&Vmd { bones: vec![key(0, 5.0), key(0, 1.0), key(30, 11.0)], ..Vmd::default() });
    for (frame, theirs) in [(0.0, 1.0), (10.0, 1.633_124), (14.0, 3.125_566), (14.5, 3.669_609), (15.5, 8.330_39), (20.0, 10.366_877)] {
        let ours = motion.bone("b0", frame).unwrap().translation.x;
        assert!((ours - theirs).abs() < 2e-4, "кадр {frame}: {ours}, а не {theirs}");
    }
}
