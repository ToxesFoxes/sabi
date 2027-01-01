use std::f32::consts::{FRAC_PI_2, PI};
use std::fs;
use std::path::{Path, PathBuf};

use mmd_format::pmx::*;
use mmd_format::text::FixedText;
use mmd_format::vmd::{BoneKey, IkKey, MorphKey, Vmd};
use pmx_anim::glam::{Mat4, Quat, Vec3};
use pmx_anim::{BoneSample, BoneShift, Inputs, Motion, Rig, Track, deform, morphed_materials, morphed_materials_strictly};

fn bone(name: &str, parent: i32, position: [f32; 3]) -> Bone {
    Bone { name: name.into(), parent, position, ..Bone::default() }
}

fn vertex(position: [f32; 3], skinning: Skinning) -> Vertex {
    Vertex { position, normal: [0.0, 1.0, 0.0], skinning, ..Vertex::default() }
}

fn key(name: &str, frame: u32, position: [f32; 3], rotation: Quat) -> BoneKey {
    key_named(whole, name, frame, position, rotation)
}

/// Как обрезано длинное имя в файле: `whole` — по целым знакам, `FixedText::cut` — по байтам, как пишет MMD.
type Spelling = fn(&str) -> FixedText<15>;

fn whole(name: &str) -> FixedText<15> {
    name.into()
}

fn key_named(spelling: Spelling, name: &str, frame: u32, position: [f32; 3], rotation: Quat) -> BoneKey {
    BoneKey { name: spelling(name), frame, position, rotation: rotation.to_array(), interpolation: [20; 64] }
}

fn motion(keys: Vec<BoneKey>) -> Motion {
    Motion::from_vmd(&Vmd { bones: keys, ..Vmd::default() })
}

fn close(a: impl Into<Vec3>, b: impl Into<Vec3>) -> bool {
    (a.into() - b.into()).abs().max_element() < 1e-3
}

/// Три кости в ряд вверх и по вершине на каждой.
fn chain() -> Pmx {
    Pmx {
        bones: vec![bone("корень", -1, [0.0, 0.0, 0.0]), bone("середина", 0, [0.0, 5.0, 0.0]), bone("верх", 1, [0.0, 10.0, 0.0])],
        vertices: vec![
            vertex([1.0, 0.0, 0.0], Skinning::Bdef1 { bone: 0 }),
            vertex([0.0, 10.0, 0.0], Skinning::Bdef1 { bone: 1 }),
            vertex([0.0, 12.0, 0.0], Skinning::Bdef1 { bone: 2 }),
        ],
        ..Pmx::default()
    }
}

#[test]
fn without_a_motion_the_model_stays_in_its_original_pose() {
    let pmx = chain();
    let rig = Rig::new(&pmx);
    let pose = rig.pose(&pmx, None, 0.0);
    for (deformed, original) in deform(&pmx, &pose).iter().zip(&pmx.vertices) {
        assert!(close(deformed.position, original.position));
        assert!(close(deformed.normal, original.normal));
    }
    assert!(close(pose.bone_position(2), [0.0, 10.0, 0.0]));
}

#[test]
fn rotations_and_translations_carry_down_the_chain() {
    rotations_and_translations_carry_down_the_chain_with(whole);
}

fn rotations_and_translations_carry_down_the_chain_with(spelling: Spelling) {
    let key = |name, frame, position, rotation| key_named(spelling, name, frame, position, rotation);
    let pmx = chain();
    let rig = Rig::new(&pmx);
    let quarter = Quat::from_rotation_z(FRAC_PI_2);

    // Корень повёрнут на четверть оборота: вся цепочка ложится влево.
    let pose = rig.pose(&pmx, Some(&motion(vec![key("корень", 0, [0.0; 3], quarter)])), 0.0);
    assert!(close(pose.bone_position(1), [-5.0, 0.0, 0.0]));
    assert!(close(pose.bone_position(2), [-10.0, 0.0, 0.0]));
    let deformed = deform(&pmx, &pose);
    assert!(close(deformed[0].position, [0.0, 1.0, 0.0]));
    assert!(close(deformed[1].position, [-10.0, 0.0, 0.0]));
    assert!(close(deformed[1].normal, [-1.0, 0.0, 0.0]), "нормаль поворачивается вместе с вершиной");

    // Повороты родителя и потомка складываются.
    let both = motion(vec![key("корень", 0, [0.0; 3], quarter), key("середина", 0, [0.0; 3], quarter)]);
    let pose = rig.pose(&pmx, Some(&both), 0.0);
    assert!(close(pose.bone_position(1), [-5.0, 0.0, 0.0]));
    assert!(close(pose.bone_position(2), [-5.0, -5.0, 0.0]));
    assert!(close(deform(&pmx, &pose)[2].position, [-5.0, -7.0, 0.0]));

    // Перемещение корня сдвигает всё, перемещение середины — только её ветку.
    let moved = motion(vec![key("корень", 0, [1.0, 2.0, 3.0], Quat::IDENTITY), key("середина", 0, [0.0, 0.0, 4.0], Quat::IDENTITY)]);
    let deformed = deform(&pmx, &rig.pose(&pmx, Some(&moved), 0.0));
    assert!(close(deformed[0].position, [2.0, 2.0, 3.0]));
    assert!(close(deformed[2].position, [1.0, 14.0, 7.0]));
}

#[test]
fn a_motion_plays_between_its_keys() {
    let pmx = chain();
    let rig = Rig::new(&pmx);
    let swing = motion(vec![key("корень", 0, [0.0; 3], Quat::IDENTITY), key("корень", 30, [0.0; 3], Quat::from_rotation_z(FRAC_PI_2))]);
    let tip = |frame: f32| rig.pose(&pmx, Some(&swing), frame).bone_position(2);
    assert!(close(tip(0.0), [0.0, 10.0, 0.0]));
    // На середине отрезка — поворот на одну восьмую оборота.
    assert!(close(tip(15.0), [-10.0 * (PI / 4.0).sin(), 10.0 * (PI / 4.0).cos(), 0.0]));
    assert!(close(tip(30.0), [-10.0, 0.0, 0.0]));
    assert!(close(tip(500.0), [-10.0, 0.0, 0.0]));
}

#[test]
fn skinning_blends_bones_by_weight() {
    skinning_blends_bones_by_weight_with(whole);
}

fn skinning_blends_bones_by_weight_with(spelling: Spelling) {
    let key = |name, frame, position, rotation| key_named(spelling, name, frame, position, rotation);
    let mut pmx = chain();
    pmx.vertices = vec![
        vertex([0.0, 5.0, 0.0], Skinning::Bdef2 { bones: [0, 1], weight: 0.25 }),
        vertex([0.0, 5.0, 0.0], Skinning::Bdef4 { bones: [0, 1, 2, -1], weights: [0.5, 0.25, 0.25, 0.0] }),
        // Ссылка на несуществующую кость: вершина остаётся на месте, а не улетает.
        vertex([0.0, 5.0, 0.0], Skinning::Bdef1 { bone: 99 }),
    ];
    let rig = Rig::new(&pmx);
    let shift = motion(vec![key("середина", 0, [8.0, 0.0, 0.0], Quat::IDENTITY), key("верх", 0, [0.0, 0.0, 4.0], Quat::IDENTITY)]);
    let deformed = deform(&pmx, &rig.pose(&pmx, Some(&shift), 0.0));
    assert!(close(deformed[0].position, [6.0, 5.0, 0.0]), "три четверти веса на сдвинутой кости");
    assert!(close(deformed[1].position, [4.0, 5.0, 1.0]));
    assert!(close(deformed[2].position, [0.0, 5.0, 0.0]));
}

#[test]
fn spherical_skinning_follows_a_shared_rotation_rigidly() {
    let mut pmx = chain();
    // Центр сгиба — в суставе между костями.
    let sdef = Skinning::Sdef { bones: [1, 2], weight: 0.5, c: [0.0, 10.0, 0.0], r0: [0.0, 10.0, 0.0], r1: [0.0, 10.0, 0.0] };
    pmx.vertices = vec![vertex([1.0, 10.0, 0.0], sdef)];
    let rig = Rig::new(&pmx);
    assert!(close(deform(&pmx, &rig.pose(&pmx, None, 0.0))[0].position, [1.0, 10.0, 0.0]), "в исходной позе вершина на месте");

    // Обе кости повёрнуты одинаково (через общего предка): вершина поворачивается как жёсткая.
    let turned = motion(vec![key("корень", 0, [0.0; 3], Quat::from_rotation_z(FRAC_PI_2))]);
    let deformed = deform(&pmx, &rig.pose(&pmx, Some(&turned), 0.0));
    assert!(close(deformed[0].position, [-10.0, 1.0, 0.0]), "получено {:?}", deformed[0].position);

    // Сгиб в суставе: вершина остаётся на прежнем расстоянии от центра сгиба,
    // тогда как простое смешивание матриц притянуло бы её к центру.
    let bent = motion(vec![key("верх", 0, [0.0; 3], Quat::from_rotation_z(FRAC_PI_2))]);
    let position = Vec3::from(deform(&pmx, &rig.pose(&pmx, Some(&bent), 0.0))[0].position);
    assert!((position.distance(Vec3::new(0.0, 10.0, 0.0)) - 1.0).abs() < 1e-3, "получено {position}");
}

#[test]
fn inherited_rotation_and_translation_use_the_ratio() {
    inherited_rotation_and_translation_use_the_ratio_with(whole);
}

fn inherited_rotation_and_translation_use_the_ratio_with(spelling: Spelling) {
    let key = |name, frame, position, rotation| key_named(spelling, name, frame, position, rotation);
    let mut pmx = chain();
    let follower = |ratio: f32, flags: BoneFlags| Bone {
        flags: BoneFlags::ROTATABLE | flags,
        inherit_parent: 1,
        inherit_ratio: ratio,
        ..bone("ведомая", 0, [3.0, 0.0, 0.0])
    };
    pmx.bones.push(follower(0.5, BoneFlags::INHERIT_ROTATION));
    pmx.vertices = vec![vertex([3.0, 1.0, 0.0], Skinning::Bdef1 { bone: 3 })];
    let turn = motion(vec![key("середина", 0, [2.0, 0.0, 0.0], Quat::from_rotation_z(FRAC_PI_2))]);

    // Половина поворота источника.
    let at = |pmx: &Pmx| Vec3::from(deform(pmx, &Rig::new(pmx).pose(pmx, Some(&turn), 0.0))[0].position);
    let half = (PI / 4.0).sin();
    assert!(close(at(&pmx), [3.0 - half, half, 0.0]), "получено {}", at(&pmx));

    // Отрицательный коэффициент — поворот в обратную сторону.
    pmx.bones[3] = follower(-1.0, BoneFlags::INHERIT_ROTATION);
    assert!(close(at(&pmx), [4.0, 0.0, 0.0]), "получено {}", at(&pmx));

    // Наследование перемещения.
    pmx.bones[3] = follower(0.5, BoneFlags::INHERIT_TRANSLATION);
    assert!(close(at(&pmx), [4.0, 1.0, 0.0]), "получено {}", at(&pmx));

    // Без флага ссылка на источник ничего не значит.
    pmx.bones[3] = follower(1.0, BoneFlags::empty());
    assert!(close(at(&pmx), [3.0, 1.0, 0.0]));
}

/// Нога: бедро, колено, стопа и кость IK, к которой стопа должна тянуться.
fn leg() -> Pmx {
    let mut p = Pmx::default();
    let knee_limit = IkLimit { lower: [-PI, 0.0, 0.0], upper: [-0.5f32.to_radians(), 0.0, 0.0] };
    p.bones = vec![
        bone("бедро", -1, [0.0, 10.0, 0.0]),
        bone("колено", 0, [0.0, 5.0, 0.0]),
        bone("стопа", 1, [0.0, 0.0, 0.0]),
        Bone {
            flags: BoneFlags::ROTATABLE | BoneFlags::MOVABLE | BoneFlags::IK,
            ik: Ik {
                target: 2,
                loop_count: 40,
                limit_angle: 2.0,
                links: vec![IkLink { bone: 1, limit: Some(knee_limit) }, IkLink { bone: 0, limit: None }],
            },
            ..bone("нога ИК", -1, [0.0, 0.0, 0.0])
        },
    ];
    p
}

#[test]
fn ik_pulls_the_foot_to_its_goal_and_bends_the_knee_forward() {
    let pmx = leg();
    let rig = Rig::new(&pmx);
    for goal in [[0.0, 4.0, 0.0], [0.0, 3.0, -2.0], [2.0, 2.0, 1.0], [0.0, 0.5, 3.0]] {
        let lift = motion(vec![key("нога ИК", 0, goal, Quat::IDENTITY)]);
        let pose = rig.pose(&pmx, Some(&lift), 0.0);
        let (knee, foot) = (pose.bone_position(1), pose.bone_position(2));
        assert!(foot.distance(Vec3::from(goal)) < 0.1, "цель {goal:?}: стопа в {foot}");
        // Длины костей не меняются.
        assert!((knee.distance(Vec3::new(0.0, 10.0, 0.0)) - 5.0).abs() < 1e-3);
        assert!((knee.distance(foot) - 5.0).abs() < 1e-3);
    }
    // Стопа поднята строго вверх: колено выходит вперёд (модель смотрит в сторону −Z), а не назад.
    let pose = rig.pose(&pmx, Some(&motion(vec![key("нога ИК", 0, [0.0, 4.0, 0.0], Quat::IDENTITY)])), 0.0);
    let knee = pose.bone_position(1);
    assert!(knee.z < -1.0 && knee.x.abs() < 0.05, "колено в {knee}");

    // Цель дальше, чем достаёт нога: нога вытягивается в её сторону.
    let far = rig.pose(&pmx, Some(&motion(vec![key("нога ИК", 0, [0.0, -20.0, 0.0], Quat::IDENTITY)])), 0.0);
    assert!(far.bone_position(2).distance(Vec3::ZERO) < 0.1, "стопа в {}", far.bone_position(2));

    // В исходной позе нога остаётся на месте с точностью до обязательного
    // полуградусного сгиба колена, который MMD делает всегда.
    let rest = rig.pose(&pmx, None, 0.0);
    assert!(rest.bone_position(1).distance(Vec3::new(0.0, 5.0, 0.0)) < 0.1 && rest.bone_position(2).distance(Vec3::ZERO) < 0.1);
}

#[test]
fn a_motion_can_switch_ik_off() {
    let pmx = leg();
    let rig = Rig::new(&pmx);
    let switch = |frame, enabled| IkKey { frame, visible: 1, states: vec![("нога ИК".into(), enabled)] };
    let vmd = Vmd {
        bones: vec![key("нога ИК", 0, [0.0, 4.0, 0.0], Quat::IDENTITY)],
        ik: Some(vec![switch(0, 1), switch(10, 0)]),
        ..Vmd::default()
    };
    let motion = Motion::from_vmd(&vmd);
    assert!(rig.pose(&pmx, Some(&motion), 5.0).bone_position(2).distance(Vec3::new(0.0, 4.0, 0.0)) < 0.1);
    assert!(close(rig.pose(&pmx, Some(&motion), 10.0).bone_position(2), [0.0, 0.0, 0.0]), "с выключенным IK нога остаётся прямой");
}

#[test]
fn morphs_move_vertices_bones_and_materials() {
    morphs_move_vertices_bones_and_materials_with(whole);
}

fn morphs_move_vertices_bones_and_materials_with(spelling: Spelling) {
    let mut pmx = chain();
    pmx.materials = vec![Material { name: "а".into(), ..Material::default() }, Material { name: "б".into(), ..Material::default() }];
    let morph = |name: &str, offsets| Morph { name: name.into(), name_en: String::new(), panel: MorphPanel::Other, offsets };
    let material_offset = |material, op, value: f32| MaterialOffset {
        material,
        op,
        diffuse: [value; 4],
        specular: [value; 3],
        specular_power: value,
        ambient: [value; 3],
        edge_color: [value; 4],
        edge_size: value,
        texture: [value; 4],
        sphere: [value; 4],
        toon: [value; 4],
    };
    pmx.morphs = vec![
        morph(
            "вершина",
            MorphOffsets::Vertex(vec![VertexOffset { vertex: 2, offset: [2.0, 0.0, 0.0] }, VertexOffset { vertex: 99, offset: [1.0; 3] }]),
        ),
        morph("кость", MorphOffsets::Bone(vec![BoneOffset { bone: 1, translation: [0.0, 0.0, 6.0], rotation: [0.0, 0.0, 0.0, 1.0] }])),
        morph("группа", MorphOffsets::Group(vec![GroupOffset { morph: 0, ratio: 0.5 }, GroupOffset { morph: 1, ratio: 1.0 }])),
        morph("uv", MorphOffsets::Uv { channel: 0, offsets: vec![UvOffset { vertex: 0, offset: [0.5, 0.25, 0.0, 0.0] }] }),
        morph("прозрачность", MorphOffsets::Material(vec![material_offset(0, MaterialOp::Multiply, 0.0)])),
        morph("свечение", MorphOffsets::Material(vec![material_offset(-1, MaterialOp::Add, 0.2)])),
    ];
    let rig = Rig::new(&pmx);
    let weights = |pairs: &[(&str, f32)]| {
        let morphs = pairs.iter().map(|(name, weight)| MorphKey { name: spelling(name), frame: 0, weight: *weight }).collect();
        Motion::from_vmd(&Vmd { morphs, ..Vmd::default() })
    };

    // Вершинный морф на половину веса и UV-морф.
    let pose = rig.pose(&pmx, Some(&weights(&[("вершина", 0.5), ("uv", 1.0)])), 0.0);
    let deformed = deform(&pmx, &pose);
    assert!(close(deformed[2].position, [1.0, 12.0, 0.0]));
    assert_eq!(deformed[0].uv, [0.5, 0.25]);

    // Костный морф сдвигает кость и всё, что на ней держится.
    let deformed = deform(&pmx, &rig.pose(&pmx, Some(&weights(&[("кость", 0.5)])), 0.0));
    assert!(close(deformed[1].position, [0.0, 10.0, 3.0]));
    assert!(close(deformed[2].position, [0.0, 12.0, 3.0]));

    // Групповой морф раздаёт вес своим составляющим.
    let pose = rig.pose(&pmx, Some(&weights(&[("группа", 1.0)])), 0.0);
    assert_eq!(&pose.morph_weights[..2], [0.5, 1.0]);
    assert!(close(deform(&pmx, &pose)[2].position, [1.0, 12.0, 6.0]));

    // Материальные морфы: умножение у одного материала, сложение у всех.
    let pose = rig.pose(&pmx, Some(&weights(&[("прозрачность", 0.5), ("свечение", 1.0)])), 0.0);
    let materials: Vec<Material> = morphed_materials(&pmx, &pose).into_iter().map(|m| m.0).collect();
    assert!((materials[0].diffuse[3] - 0.7).abs() < 1e-5, "умножение на половину веса и добавка: {}", materials[0].diffuse[3]);
    assert!((materials[1].diffuse[3] - 1.2).abs() < 1e-5);
    assert!((materials[1].edge_size - 1.2).abs() < 1e-5);

    // Строка с −2 цель потеряла: в PMX Editor она не действует ни на что.
    let mut lost = pmx.clone();
    for morph in &mut lost.morphs {
        if let MorphOffsets::Material(rows) = &mut morph.offsets {
            rows.iter_mut().filter(|row| row.material == -1).for_each(|row| row.material = -2);
        }
    }
    assert_eq!(morphed_materials_strictly(&pmx, &pose)[1].0, materials[1]);
    assert_eq!(morphed_materials_strictly(&lost, &pose)[1].0, lost.materials[1]);
    let still: Vec<Material> = morphed_materials(&pmx, &rig.pose(&pmx, None, 0.0)).into_iter().map(|m| m.0).collect();
    assert_eq!(still, pmx.materials, "без морфов материалы не меняются");
}

#[test]
fn broken_skeletons_do_not_hang_or_produce_garbage() {
    let mut pmx = chain();
    // Кольцо из родителей, ссылки в никуда, нечисловые значения, IK на самого себя.
    pmx.bones[0].parent = 2;
    pmx.bones[1].position = [f32::NAN, 0.0, 0.0];
    pmx.bones.push(Bone {
        flags: BoneFlags::IK | BoneFlags::INHERIT_ROTATION,
        inherit_parent: 4,
        inherit_ratio: f32::INFINITY,
        ik: Ik {
            target: 4,
            loop_count: i32::MAX,
            limit_angle: f32::NAN,
            links: vec![IkLink { bone: 4, limit: None }, IkLink { bone: 77, limit: None }],
        },
        ..bone("сломанная", 55, [1.0, 1.0, 1.0])
    });
    pmx.vertices.push(vertex([f32::NAN, 0.0, 0.0], Skinning::Bdef2 { bones: [-5, 4], weight: f32::NAN }));
    let rig = Rig::new(&pmx);
    let wild = motion(vec![
        key("корень", 0, [f32::MAX, 0.0, 0.0], Quat::from_xyzw(0.0, 0.0, 0.0, 0.0)),
        key("сломанная", 0, [1.0; 3], Quat::from_rotation_x(1.0)),
    ]);
    let pose = rig.pose(&pmx, Some(&wild), 3.0);
    let deformed = deform(&pmx, &pose);
    assert_eq!(deformed.len(), pmx.vertices.len());
    // Вершины с числовыми исходными координатами остаются числовыми.
    assert!(deformed[0].position.iter().all(|v| v.is_finite()));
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

/// На настоящих моделях: без движения модель остаётся в исходной позе, а с
/// движением по стандартным костям MMD не разваливается.
#[test]
fn real_models_hold_their_pose_and_survive_a_motion() {
    let dance = motion(vec![
        key("センター", 0, [0.0, -3.0, 0.0], Quat::IDENTITY),
        key("上半身", 0, [0.0; 3], Quat::from_rotation_x(0.4)),
        key("左腕", 0, [0.0; 3], Quat::from_rotation_z(0.8)),
        key("右腕", 0, [0.0; 3], Quat::from_rotation_z(-0.8)),
        key("左足ＩＫ", 0, [0.0, 4.0, -3.0], Quat::IDENTITY),
        key("頭", 0, [0.0; 3], Quat::from_rotation_y(0.5)),
    ]);
    for (path, pmx) in real_models() {
        let name = path.display();
        let rig = Rig::new(&pmx);
        let started = std::time::Instant::now();
        let rest = deform(&pmx, &rig.pose(&pmx, None, 0.0));
        let elapsed = started.elapsed();
        let drift =
            rest.iter().zip(&pmx.vertices).map(|(d, v)| Vec3::from(d.position).distance(Vec3::from(v.position))).fold(0.0f32, f32::max);
        // Допуск — на сгиб колен, который модель требует при включённом IK: обычно
        // это полградуса, но встречаются и десять.
        let forced = pmx
            .bones
            .iter()
            .flat_map(|b| &b.ik.links)
            .filter_map(|link| link.limit)
            .fold(0.0f32, |most, limit| limit.lower.iter().zip(limit.upper).fold(most, |most, (low, high)| most.max(low.max(-high))));
        assert!(drift < 0.3 + forced * 3.0, "{name}: в исходной позе вершины сдвинулись на {drift}");

        let posed = deform(&pmx, &rig.pose(&pmx, Some(&dance), 0.0));
        assert!(posed.iter().all(|v| v.position.iter().chain(&v.normal).all(|x| x.is_finite())), "{name}: нечисловые координаты");
        let moved = posed.iter().zip(&rest).filter(|(a, b)| Vec3::from(a.position).distance(Vec3::from(b.position)) > 0.01).count();
        // Модель в сборе: ни одна вершина не улетела на километр.
        let reach = posed.iter().map(|v| Vec3::from(v.position).length()).fold(0.0f32, f32::max);
        let size = pmx.vertices.iter().map(|v| Vec3::from(v.position).length()).fold(0.0f32, f32::max);
        assert!(reach < size * 3.0 + 10.0, "{name}: вершина улетела на {reach} при размере модели {size}");
        println!(
            "{name}: поза за {:.1} мс, сдвиг в покое {drift:.2e}, в движении сдвинулось вершин {moved} из {}",
            elapsed.as_secs_f64() * 1e3,
            posed.len()
        );
    }
}

#[test]
fn a_bone_placed_from_outside_carries_its_children_and_survives_the_second_pass() {
    // Цепочка: корень → волос → кончик; «после» — кость, считаемая после физики, потомок кончика.
    let mut pmx = Pmx::default();
    let bone = |name: &str, parent: i32, y: f32| Bone { name: name.into(), parent, position: [0.0, y, 0.0], ..Bone::default() };
    pmx.bones = vec![bone("корень", -1, 0.0), bone("волос", 0, 1.0), bone("кончик", 1, 2.0), bone("после", 2, 3.0)];
    pmx.bones[3].flags.set(BoneFlags::AFTER_PHYSICS, true);
    let rig = Rig::new(&pmx);

    // Без вмешательства два прохода дают ту же позу, что и один.
    let whole = rig.pose(&pmx, None, 0.0);
    let staged = rig.begin(&pmx, None, 0.0, &[]);
    assert_eq!(staged.bone_count(), 4);
    assert_eq!(staged.global(2), whole.global[2]);
    assert_eq!(staged.finish().global, whole.global);

    // Физика унесла «волос» в сторону и повернула его на четверть оборота вокруг Z.
    let mut staged = rig.begin(&pmx, None, 0.0, &[]);
    let driven = Mat4::from_rotation_translation(Quat::from_rotation_z(std::f32::consts::FRAC_PI_2), Vec3::new(5.0, 1.0, 0.0));
    staged.set_global(1, driven);
    let pose = staged.finish();
    assert_eq!(pose.global[1], driven);
    let near = |a: Vec3, b: Vec3| (a - b).length() < 1e-5;
    // Потомки ушли следом: смещение «вверх на единицу» после поворота смотрит влево.
    assert!(near(pose.bone_position(2), Vec3::new(4.0, 1.0, 0.0)), "{:?}", pose.bone_position(2));
    assert!(near(pose.bone_position(3), Vec3::new(3.0, 1.0, 0.0)), "кость «после физики» считается от уже поставленного родителя");
    assert!(near(pose.bone_position(0), Vec3::ZERO), "предок не тронут");
}

/// Скрученная на пол-оборота рука: простое смешивание сжимает её в точку,
/// двойные кватернионы сохраняют толщину.
#[test]
fn dual_quaternion_skinning_keeps_the_volume_of_a_twisted_limb() {
    let mut pmx = chain();
    let half = [0.5, 0.5, 0.0, 0.0];
    pmx.vertices = vec![
        vertex([1.0, 15.0, 0.0], Skinning::Qdef { bones: [1, 2, -1, -1], weights: half }),
        vertex([1.0, 15.0, 0.0], Skinning::Bdef4 { bones: [1, 2, -1, -1], weights: half }),
    ];
    let rig = Rig::new(&pmx);
    let away = |v: [f32; 3]| (v[0] * v[0] + v[2] * v[2]).sqrt();
    assert!(close(deform(&pmx, &rig.pose(&pmx, None, 0.0))[0].position, [1.0, 15.0, 0.0]));
    let twist = motion(vec![key("верх", 0, [0.0; 3], Quat::from_rotation_y(3.1))]);
    let deformed = deform(&pmx, &rig.pose(&pmx, Some(&twist), 0.0));
    assert!((away(deformed[0].position) - 1.0).abs() < 1e-3, "получено {:?}", deformed[0].position);
    assert!(away(deformed[1].position) < 0.1);
    // Общий поворот и сдвиг обеих костей двигают вершину как жёсткую.
    let whole = motion(vec![key("корень", 0, [0.0, 0.0, 2.0], Quat::from_rotation_z(FRAC_PI_2))]);
    let deformed = deform(&pmx, &rig.pose(&pmx, Some(&whole), 0.0));
    assert!(close(deformed[0].position, deformed[1].position), "{deformed:?}");
}

/// Порядок материальных морфов в файле на итог не влияет, а окраска картинок доходит до отрисовки.
#[test]
fn material_morphs_do_not_depend_on_their_order() {
    let mut pmx = chain();
    pmx.materials.push(Material { diffuse: [0.5; 4], ..Material::default() });
    let offset = |op, value: f32| MaterialOffset {
        material: 0,
        op,
        diffuse: [value; 4],
        specular: [value; 3],
        specular_power: value,
        ambient: [value; 3],
        edge_color: [value; 4],
        edge_size: value,
        texture: [value; 4],
        sphere: [value; 4],
        toon: [value; 4],
    };
    for (name, op, value) in [("плюс", MaterialOp::Add, 0.25), ("раз", MaterialOp::Multiply, 0.5)] {
        pmx.morphs.push(Morph {
            name: name.into(),
            name_en: String::new(),
            panel: MorphPanel::Other,
            offsets: MorphOffsets::Material(vec![offset(op, value)]),
        });
    }
    let made = |pmx: &Pmx| {
        let rig = Rig::new(pmx);
        morphed_materials(pmx, &rig.pose_with(pmx, None, 0.0, &[1.0, 1.0])).remove(0)
    };
    let (material, tints) = made(&pmx);
    assert_eq!(material.diffuse, [0.5; 4], "сначала умножение, потом сложение: 0.5 × 0.5 + 0.25");
    assert_eq!((tints.texture, tints.toon), ([[0.5; 4], [0.25; 4]], [[0.5; 4], [0.25; 4]]));
    pmx.morphs.swap(0, 1);
    assert_eq!(made(&pmx), (material, tints));
}

#[test]
fn a_flip_morph_shows_one_of_its_morphs() {
    let mut pmx = chain();
    let go = |morph, ratio| GroupOffset { morph, ratio };
    let morph = |offsets| Morph { name: String::new(), name_en: String::new(), panel: MorphPanel::Other, offsets };
    pmx.morphs = vec![
        morph(MorphOffsets::Flip(vec![go(1, 0.5), go(2, 0.25), go(9, 1.0)])),
        morph(MorphOffsets::Vertex(Vec::new())),
        morph(MorphOffsets::Vertex(Vec::new())),
        // Переключатель внутри группы получает её долю веса.
        morph(MorphOffsets::Group(vec![go(0, 0.5)])),
    ];
    let rig = Rig::new(&pmx);
    let shown = |weights: [f32; 4]| {
        let all = rig.pose_shifted(&pmx, &[], &weights).morph_weights;
        [all[1], all[2]]
    };
    assert_eq!(shown([0.0; 4]), [0.0; 2]);
    // Трём морфам и пустому месту достаётся по четверти хода.
    assert_eq!(shown([0.2, 0.0, 0.0, 0.0]), [0.0; 2]);
    assert_eq!(shown([0.25, 0.0, 0.0, 0.0]), [0.5, 0.0]);
    assert_eq!(shown([0.6, 0.0, 1.0, 0.0]), [0.0, 0.25], "величина задаётся, а не прибавляется");
    assert_eq!(shown([1.0, 0.7, 0.0, 0.0]), [0.7, 0.0], "последнего морфа в модели нет");
    assert_eq!(shown([0.0, 0.0, 0.0, 1.0]), [0.0, 0.25]);
}

/// По цепочке влияния идёт и то, что средняя кость унаследовала, и её собственное движение: так и в PMX Editor, и в MMD.
#[test]
fn a_chain_of_influence_passes_the_own_movement_on() {
    let (own, above) = (Quat::from_rotation_x(0.4), Quat::from_rotation_z(0.6));
    let flags = BoneFlags::ROTATABLE | BoneFlags::INHERIT_ROTATION | BoneFlags::INHERIT_TRANSLATION;
    let under = |name: &str, source| Bone { flags, inherit_parent: source, inherit_ratio: 1.0, ..bone(name, -1, [0.0; 3]) };
    let pmx =
        Pmx { bones: vec![bone("первая", -1, [0.0; 3]), under("средняя", 0), under("третья", 1)], ..Pmx::default() };
    let shift = |rotation, x| BoneShift { rotation, translation: Vec3::new(x, 0.0, 0.0), ..BoneShift::default() };
    let shifts = [shift(above, 1.0), shift(own, 2.0), BoneShift::default()];
    let third = |editor| {
        let pose = Rig::new(&pmx).begin_with(&pmx, &Inputs { shifts: &shifts, editor, ..Inputs::default() }).finish();
        (pose.bone_position(2).x, Quat::from_mat4(&pose.global[2]))
    };
    for editor in [false, true] {
        let (x, turn) = third(editor);
        assert!((x - 3.0).abs() < 1e-5 && turn.angle_between(own * above) < 1e-3, "{editor}: {x} {turn}");
    }
}

#[test]
fn children_of_bodies_stay_where_they_were_in_pmx_editor() {
    let mut pmx = chain();
    pmx.bones.push(bone("после", 1, [0.0, 7.0, 0.0]));
    pmx.bones[3].flags |= BoneFlags::AFTER_PHYSICS;
    let rig = Rig::new(&pmx);
    let mut staged = rig.begin_with(&pmx, &Inputs { editor: true, ..Inputs::default() });
    staged.set_globals(&[(1, Mat4::from_translation(Vec3::new(4.0, 5.0, 0.0)))], &[]);
    let pose = staged.finish();
    assert!(close(pose.bone_position(1), [4.0, 5.0, 0.0]));
    assert!(close(pose.bone_position(2), [0.0, 10.0, 0.0]), "{}", pose.bone_position(2));
    assert!(close(pose.bone_position(3), [4.0, 7.0, 0.0]), "кость «после физики» идёт за родителем");

    // Кости тел «физика + кость» держатся друг за друга: место даёт родитель, поворот — тело.
    let quarter = Mat4::from_rotation_translation(Quat::from_rotation_z(FRAC_PI_2), Vec3::new(9.0, 9.0, 9.0));
    let mut staged = rig.begin_with(&pmx, &Inputs { editor: true, ..Inputs::default() });
    staged.set_globals(&[(1, quarter), (2, quarter)], &[1, 2]);
    let pose = staged.finish();
    assert!(close(pose.bone_position(1), [0.0, 5.0, 0.0]) && close(pose.bone_position(2), [-5.0, 5.0, 0.0]));
}

/// То же движение из MMD: длинные имена в нём обрезаны посреди знака.
#[test]
fn motions_with_names_cut_by_bytes_move_the_same() {
    rotations_and_translations_carry_down_the_chain_with(FixedText::cut);
    skinning_blends_bones_by_weight_with(FixedText::cut);
    inherited_rotation_and_translation_use_the_ratio_with(FixedText::cut);
    morphs_move_vertices_bones_and_materials_with(FixedText::cut);
}

/// Обрезанное по целым знакам имя кончика — это имя самой юбки: её ключи кончику не достаются, как бы ни были записаны.
#[test]
fn a_short_name_belongs_to_its_own_bone() {
    let (skirt, tip) = ("右前スカート裾", "右前スカート裾先");
    let pmx = Pmx { bones: vec![bone(tip, -1, [0.0; 3]), bone(skirt, -1, [0.0; 3])], ..Pmx::default() };
    let rig = Rig::new(&pmx);
    let moved = |keys: Vec<BoneKey>| {
        let pose = rig.pose(&pmx, Some(&motion(keys)), 0.0);
        [pose.bone_position(0).x, pose.bone_position(1).x]
    };
    let at = |spelling, name, x| key_named(spelling, name, 0, [x, 0.0, 0.0], Quat::IDENTITY);
    assert_eq!(moved(vec![at(whole, skirt, 1.0)]), [0.0, 1.0]);
    assert_eq!(moved(vec![at(FixedText::cut, tip, 2.0)]), [2.0, 0.0]);
    assert_eq!(moved(vec![at(FixedText::cut, tip, 2.0), at(whole, skirt, 1.0)]), [2.0, 1.0]);
    // Без соседа оба обрезка — одна и та же кость, а байтовый важнее.
    let alone = Pmx { bones: vec![bone(tip, -1, [0.0; 3])], ..Pmx::default() };
    let x = |keys| Rig::new(&alone).pose(&alone, Some(&motion(keys)), 0.0).bone_position(0).x;
    assert_eq!(x(vec![at(whole, tip, 3.0)]), 3.0);
    assert_eq!(x(vec![at(whole, tip, 3.0), at(FixedText::cut, tip, 2.0)]), 2.0);
}

/// Выключение IK находит кость при любом обрезке её имени.
#[test]
fn ik_keys_find_a_long_name_in_both_spellings() {
    // Места в ключе IK двадцать байт: посреди знака режется только имя длиннее, а до пятнадцати байт его обрезают другие программы.
    let name = "とても長い名前 のＩＫ";
    let tracks = Track::all([name].into_iter());
    let short = whole(name).text();
    for written in [FixedText::<20>::cut(name), FixedText::new(name), short.as_str().into()] {
        let shown = written.text();
        let ik = Some(vec![IkKey { frame: 0, visible: 1, states: vec![(written, 0)] }]);
        assert!(!Motion::from_vmd(&Vmd { ik, ..Vmd::default() }).ik_enabled(&tracks[0], 0.0), "{shown}");
    }
}

/// Кость берёт поворот у той, что считается позже неё: в MMD он доходит из прошлого расчёта, а чужой одолженный
/// сдвиг — нет (случаи odd23 и odd25 сверки с живой MMD).
#[test]
fn a_bone_takes_the_turn_of_a_later_one() {
    let flags = BoneFlags::ROTATABLE | BoneFlags::INHERIT_ROTATION | BoneFlags::INHERIT_TRANSLATION;
    let under =
        |name: &str, parent, source, ratio| Bone { flags, inherit_parent: source, inherit_ratio: ratio, ..bone(name, parent, [0.0; 3]) };
    let last = Bone { layer: 3, ..bone("поздняя", 1, [0.0; 3]) };
    let bones = vec![under("первая", -1, 2, 2.0), bone("корень", -1, [0.0; 3]), under("средняя", 1, 3, 0.5), last];
    let pmx = Pmx { bones, ..Pmx::default() };
    let shift =
        |angle, x| BoneShift { rotation: Quat::from_rotation_y(angle), translation: Vec3::new(x, 0.0, 0.0), ..BoneShift::default() };
    let shifts = [BoneShift::default(), BoneShift::default(), shift(0.3, 1.0), shift(0.4, 5.0)];
    let pose = Rig::new(&pmx).begin_with(&pmx, &Inputs { shifts: &shifts, ..Inputs::default() }).finish();
    let turn = Quat::from_mat4(&pose.global[0]);
    assert!(turn.angle_between(Quat::from_rotation_y(1.0)) < 1e-3, "{turn}");
    assert!((pose.bone_position(0).x - 2.0).abs() < 1e-5, "{}", pose.bone_position(0));
}

/// Корень, две ноги — прямая и с чуть согнутым коленом, цепочка связок и рука из трёх звеньев, среднее — с осью.
#[allow(clippy::approx_constant)] // С этим пределом колена снимались числа.
fn limbs_of_mmd() -> Pmx {
    let all = BoneFlags::ROTATABLE | BoneFlags::MOVABLE;
    let ik = |position, target, loop_count, limit_angle, links| Bone {
        flags: all | BoneFlags::IK,
        ik: Ik { target, loop_count, limit_angle, links },
        ..bone("", 0, position)
    };
    let free = |bone| IkLink { bone, limit: None };
    let knee = |bone| IkLink { bone, limit: Some(IkLimit { lower: [-3.14, 0.0, 0.0], upper: [-0.008, 0.0, 0.0] }) };
    let under = |source, ratio| Bone {
        flags: all | BoneFlags::INHERIT_ROTATION | BoneFlags::INHERIT_TRANSLATION,
        inherit_parent: source,
        inherit_ratio: ratio,
        ..bone("", 0, [5.0, 5.0, 0.0])
    };
    let mut bones = vec![
        bone("", -1, [0.0; 3]),
        bone("", 0, [1.0, 10.0, 0.0]),
        bone("", 1, [1.0, 5.0, 0.0]),
        bone("", 2, [1.0, 0.0, 0.0]),
        ik([1.0, 0.0, 0.0], 3, 40, 2.0, vec![knee(2), free(1)]),
        bone("", 0, [-1.0, 10.0, 0.0]),
        bone("", 5, [-1.0, 5.0, -0.2]),
        bone("", 6, [-1.0, 0.0, 0.0]),
        ik([-1.0, 0.0, 0.0], 7, 40, 2.0, vec![knee(6), free(5)]),
        bone("", 0, [5.0, 5.0, 0.0]),
        under(9, 0.5),
        under(10, -1.0),
        bone("", 11, [5.0, 6.0, 1.0]),
        bone("", 0, [0.0, 10.0, 3.0]),
        bone("", 13, [0.0, 8.0, 3.5]),
        bone("", 14, [0.0, 6.0, 3.0]),
        bone("", 15, [0.0, 4.0, 3.5]),
        ik([0.0, 4.0, 3.5], 16, 3, 9.0, vec![free(15), free(14), free(13)]),
    ];
    bones[14].flags |= BoneFlags::FIXED_AXIS;
    bones[14].fixed_axis = [0.0, 0.6, 0.8];
    let turn = BoneOffset { bone: 9, translation: [1.0, 0.0, 0.0], rotation: Quat::from_rotation_y(1.0).to_array() };
    let morph = Morph { name: String::new(), name_en: String::new(), panel: MorphPanel::Mouth, offsets: MorphOffsets::Bone(vec![turn]) };
    Pmx { bones, morphs: vec![morph], ..Pmx::default() }
}

/// Числа сняты с живой MMD 9.31: та же модель, те же ключи.
#[test]
fn bones_stand_where_mmd_puts_them() {
    let pmx = limbs_of_mmd();
    let rig = Rig::new(&pmx);
    let pose = |goal: [f32; 3]| {
        let mut bones = vec![BoneSample { translation: Vec3::ZERO, rotation: Quat::IDENTITY }; pmx.bones.len()];
        (bones[4].translation, bones[8].translation) = (goal.into(), goal.into());
        bones[17].translation = Vec3::from(goal) * 0.5 + Vec3::new(1.5, 0.0, 0.5);
        bones[9] = BoneSample { translation: Vec3::new(0.0, 2.0, 0.0), rotation: Quat::from_rotation_x(0.8) };
        bones[10] = BoneSample { translation: Vec3::new(0.0, 0.0, 3.0), rotation: Quat::from_rotation_z(0.6) };
        bones[11] = BoneSample { translation: Vec3::new(0.5, 0.0, 0.0), rotation: Quat::from_rotation_x(0.4) };
        rig.begin_with(&pmx, &Inputs { bones: &bones, morphs: &[0.5], ..Inputs::default() }).finish()
    };
    let check = |goal, wanted: &[(usize, [f32; 3])]| {
        let pose = pose(goal);
        for (bone, place) in wanted {
            let here = pose.bone_position(*bone);
            assert!(here.distance((*place).into()) < 2e-3, "цель {goal:?}, кость {bone}: {here}, в MMD {place:?}");
        }
    };
    check(
        [0.0, 3.0, -2.0],
        &[
            (2, [1.0, 7.4399, -4.2949]),
            (3, [1.0, 2.9981, -1.9992]),
            (6, [-1.0, 7.4418, -4.3006]),
            (10, [5.25, 6.0, 3.0]),
            (11, [5.25, 4.0, -3.0]),
            (12, [5.5073, 4.8395, -1.8914]),
            (14, [-0.1597, 7.9953, 3.4533]),
            (15, [-0.4567, 6.0305, 2.9042]),
            (16, [1.518, 5.4461, 3.0]),
        ],
    );
    let bent = [(2, [1.9358, 5.6369, -2.2555]), (6, [-0.0647, 5.6366, -2.2641]), (15, [0.6888, 6.1027, 3.5325]), (16, [2.36, 5.28, 4.416])];
    check([2.0, 2.0, 1.0], &bent);
    check([0.0, 0.5, 3.0], &[(2, [1.0, 5.0571, 0.7534]), (7, [-1.0, 0.5795, 2.974]), (16, [1.3412, 4.8587, 5.2353])]);
    check([0.0, -20.0, 0.0], &[(2, [1.0, 5.0, 0.0]), (3, [1.0, 0.0, 0.0]), (6, [-1.0, 5.0036, -0.275])]);
    check([0.0, 4.0, 0.0], &[(6, [-1.0, 6.9987, -4.004]), (7, [-1.0, 3.9972, -0.0002]), (16, [1.5025, 5.9933, 4.0017])]);
    // Совсем прямую ногу MMD в этом месте не сгибает вовсе, а здесь она гнётся, как соседняя.
    assert!(pose([0.0, 4.0, 0.0]).bone_position(3).distance(Vec3::new(1.0, 4.0, 0.0)) < 0.01);
}

/// Поза, посчитанная, как в окне «Трансформации» PMX Editor.
fn edited(pmx: &Pmx, shifts: &[BoneShift]) -> pmx_anim::Pose {
    Rig::new(pmx).begin_with(pmx, &Inputs { shifts, editor: true, ..Inputs::default() }).finish()
}

fn turned(rotation: Quat) -> BoneShift {
    BoneShift { rotation, ..BoneShift::default() }
}

#[test]
fn local_influence_takes_the_whole_place_of_its_source_in_pmx_editor() {
    let mut pmx = chain();
    let flags = BoneFlags::ROTATABLE | BoneFlags::INHERIT_ROTATION | BoneFlags::INHERIT_TRANSLATION;
    for (name, local) in [("обычная", BoneFlags::empty()), ("локальная", BoneFlags::INHERIT_LOCAL)] {
        let follower = Bone { flags: flags | local, inherit_parent: 1, inherit_ratio: 1.0, ..bone(name, -1, [0.0; 3]) };
        pmx.bones.push(follower);
    }
    // Сама кость-источник стоит, её ведёт родитель.
    let quarter = Quat::from_rotation_z(FRAC_PI_2);
    let pose = edited(&pmx, &[turned(quarter)]);
    assert!(close(pose.bone_position(3), [0.0; 3]) && Quat::from_mat4(&pose.global[3]).angle_between(Quat::IDENTITY) < 1e-3);
    assert!(close(pose.bone_position(4), [-5.0, -5.0, 0.0]), "{}", pose.bone_position(4));
    assert!(Quat::from_mat4(&pose.global[4]).angle_between(quarter) < 1e-3);
}

#[test]
fn a_bone_counted_before_its_parent_tears_off_in_pmx_editor() {
    let mut pmx = chain();
    let shift = [BoneShift { translation: Vec3::new(3.0, 0.0, 0.0), ..BoneShift::default() }];
    assert!(close(edited(&pmx, &shift).bone_position(2), [3.0, 10.0, 0.0]));
    // Слой родителя выше: потомок считается от кости, которой ещё нет на месте.
    pmx.bones[1].layer = 1;
    let pose = edited(&pmx, &shift);
    assert!(close(pose.bone_position(1), [3.0, 5.0, 0.0]) && close(pose.bone_position(2), [0.0, 5.0, 0.0]), "{}", pose.bone_position(2));
    assert!(close(deform(&pmx, &pose)[2].position, [0.0, 7.0, 0.0]), "вершины отрываются вместе с костью");
    let mmd = Rig::new(&pmx).begin_with(&pmx, &Inputs { shifts: &shift, ..Inputs::default() }).finish();
    assert!(close(mmd.bone_position(2), [3.0, 10.0, 0.0]));

    // Кость «после физики» для тел стоит на исходном месте, пока до неё не дошла очередь.
    pmx.bones[1].layer = 0;
    pmx.bones[2].flags |= BoneFlags::AFTER_PHYSICS;
    let rig = Rig::new(&pmx);
    let start = || rig.begin_with(&pmx, &Inputs { shifts: &shift, editor: true, ..Inputs::default() });
    assert!(close(start().globals()[2].w_axis.truncate(), [0.0, 10.0, 0.0]));
    assert!(close(start().finished_globals()[2].w_axis.truncate(), [3.0, 10.0, 0.0]));
}

#[test]
fn a_bone_morph_turns_after_the_bone_itself_in_pmx_editor() {
    let mut pmx = chain();
    let (own, first, second) = (Quat::from_rotation_x(0.9), Quat::from_rotation_y(0.7), Quat::from_rotation_z(0.5));
    let morph = |offsets| Morph { name: "м".into(), name_en: String::new(), panel: MorphPanel::Other, offsets };
    let turn = |by: Quat| morph(MorphOffsets::Bone(vec![BoneOffset { bone: 1, translation: [0.0; 3], rotation: by.to_array() }]));
    // Группа стоит первой, поэтому и её состав действует раньше.
    pmx.morphs = vec![morph(MorphOffsets::Group(vec![GroupOffset { morph: 2, ratio: 1.0 }])), turn(second), turn(first)];
    let shifts = [BoneShift::default(), turned(own)];
    let inputs = Inputs { shifts: &shifts, morphs: &[1.0, 1.0, 0.0], editor: true, ..Inputs::default() };
    let pose = Rig::new(&pmx).begin_with(&pmx, &inputs).finish();
    assert!(Quat::from_mat4(&pose.global[1]).angle_between(second * first * own) < 1e-3);
    assert!(pose.morphed[1].0.angle_between(second * first) < 1e-3);
}

/// Нога: бедро, колено, стопа, кость IK и кость на голени, которая считается раньше IK.
fn limb(limits: [Option<IkLimit>; 2], loops: i32, angle: f32) -> Pmx {
    let links = vec![IkLink { bone: 1, limit: limits[0] }, IkLink { bone: 0, limit: limits[1] }];
    let mut goal = bone("IK", -1, [0.0, 0.0, 0.0]);
    goal.flags |= BoneFlags::IK;
    goal.ik = Ik { target: 2, loop_count: loops, limit_angle: angle, links };
    Pmx {
        bones: vec![
            bone("бедро", -1, [0.0, 10.0, 0.0]),
            bone("колено", 0, [0.0, 5.0, 0.0]),
            bone("стопа", 1, [0.0, 0.0, 0.0]),
            bone("голень", 1, [0.0, 2.0, 0.0]),
            goal,
        ],
        ..Pmx::default()
    }
}

fn knee() -> IkLimit {
    IkLimit { lower: [-PI, 0.0, 0.0], upper: [-0.01, 0.0, 0.0] }
}

fn to(x: f32, y: f32, z: f32) -> [BoneShift; 5] {
    let mut shifts = [BoneShift::default(); 5];
    shifts[4].translation = Vec3::new(x, y, z);
    shifts
}

fn own_turn(pose: &pmx_anim::Pose, bone: usize, parent: usize) -> Quat {
    let turn = Quat::from_mat4(&(pose.global[parent].inverse() * pose.global[bone]));
    if turn.w < 0.0 { -turn } else { turn }
}

#[test]
fn ik_of_pmx_editor_bends_the_knee_and_reaches_the_goal() {
    let pmx = limb([Some(knee()), None], 40, 2.0);
    let pose = edited(&pmx, &to(1.0, 4.0, 0.5));
    assert!(pose.bone_position(2).distance(pose.bone_position(4)) < 0.05, "{}", pose.bone_position(2));
    let (axis, angle) = own_turn(&pose, 1, 0).to_axis_angle();
    assert!(angle > 0.5 && axis.x < -0.99, "колено гнётся только вокруг X и в свою сторону: {axis} {angle}");
    // Кость на голени посчитана раньше IK и за ней не идёт.
    assert!(close(pose.bone_position(3), [0.0, 2.0, 0.0]), "{}", pose.bone_position(3));
}

#[test]
fn a_step_of_ik_grows_towards_the_root_in_pmx_editor() {
    let pmx = limb([None, None], 1, 0.1);
    let pose = edited(&pmx, &to(20.0, 10.0, 0.0));
    let angle = |turn: Quat| turn.angle_between(Quat::IDENTITY);
    assert!((angle(own_turn(&pose, 1, 0)) - 0.1).abs() < 1e-3);
    assert!((angle(Quat::from_mat4(&pose.global[0])) - 0.2).abs() < 1e-3);
}

#[test]
fn a_link_with_zero_limits_keeps_its_own_turn_in_pmx_editor() {
    let shut = IkLimit { lower: [0.0; 3], upper: [0.0; 3] };
    let pmx = limb([Some(shut), None], 20, 2.0);
    let mut shifts = to(3.0, 4.0, 0.0);
    shifts[1] = turned(Quat::from_rotation_x(-0.6));
    let pose = edited(&pmx, &shifts);
    assert!(own_turn(&pose, 1, 0).angle_between(shifts[1].rotation) < 1e-3);
}

#[test]
fn ik_of_pmx_editor_always_starts_from_zero() {
    let pmx = limb([Some(knee()), None], 3, 0.3);
    let rig = Rig::new(&pmx);
    let shifts = to(2.0, 5.0, 1.0);
    let begin = |ik_from: &[Quat]| rig.begin_with(&pmx, &Inputs { shifts: &shifts, ik_from, editor: true, ..Inputs::default() });
    let first = begin(&[]);
    let turns = first.ik_rotations();
    let (first, second) = (first.finish(), begin(&turns).finish());
    assert!(close(first.bone_position(2), second.bone_position(2)));
    // Прежние повороты достаются только кости, посчитанной раньше IK.
    assert!(close(first.bone_position(3), [0.0, 2.0, 0.0]));
    assert!(second.bone_position(3).distance(Vec3::new(0.0, 2.0, 0.0)) > 0.1, "{}", second.bone_position(3));
}
