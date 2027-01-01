use std::fs;
use std::path::{Path, PathBuf};

use mmd_format::pmd::*;
use mmd_format::pmx::{
    self, BodyMode, BodyShape, BoneFlags, FrameItem, JointKind, MaterialFlags, MorphOffsets, MorphPanel, Skinning, SphereMode, Toon,
};
use mmd_format::text::FixedText;
use mmd_format::vmd::{self, BoneKey, CameraKey, IkKey, LightKey, MorphKey, ShadowKey, Vmd};
use mmd_format::{ModelFormat, open_model_bytes};

// ───────────────────────────── PMD ─────────────────────────────

fn pmd_bone(name: &str, parent: u16, tail: u16, kind: u8, ik_parent: u16, position: [f32; 3]) -> PmdBone {
    PmdBone { name: name.into(), parent, tail, kind, ik_parent, position }
}

/// Модель, в которой задействованы все виды костей и все разделы файла.
fn sample_pmd() -> Pmd {
    let vertex = |x: f32, bones: [u16; 2], weight: u8, no_edge: u8| PmdVertex {
        position: [x, 1.0, 0.0],
        normal: [0.0, 0.0, -1.0],
        uv: [0.5, 0.5],
        bones,
        weight,
        no_edge,
    };
    let material = |alpha: f32, toon: u8, edge: u8, index_count: u32, texture: &str| PmdMaterial {
        diffuse: [0.8, 0.7, 0.6],
        alpha,
        specular_power: 5.0,
        specular: [0.1, 0.2, 0.3],
        ambient: [0.4, 0.4, 0.4],
        toon,
        edge,
        index_count,
        texture: texture.into(),
    };
    let mut toons = Box::new([FixedText::<100>::default(); 10]);
    for (i, toon) in toons.iter_mut().enumerate() {
        *toon = format!("toon{:02}.bmp", i + 1).as_str().into();
    }
    toons[2] = "my_toon.bmp".into();
    let frame_name = |text: &str| {
        // Имена рамок в PMD заканчиваются переводом строки.
        let mut field: FixedText<50> = text.into();
        field.0[text.len()] = b'\n';
        field
    };
    let body = |name: &str, bone: u16, position: [f32; 3]| PmdBody {
        name: name.into(),
        bone,
        group: 2,
        collision_mask: 0xFFFB,
        shape: 2,
        size: [0.5, 2.0, 0.0],
        position,
        rotation: [0.0, 0.0, 1.5],
        mass: 1.5,
        linear_damping: 0.25,
        angular_damping: 0.75,
        restitution: 0.1,
        friction: 0.9,
        mode: 1,
    };

    Pmd {
        name: "テストモデル".into(),
        comment: "строка 1\nстрока 2".into(),
        vertices: vec![vertex(0.0, [1, 2], 100, 0), vertex(1.0, [1, 2], 0, 1), vertex(2.0, [1, 2], 30, 0), vertex(3.0, [2, 2], 50, 0)],
        faces: vec![0, 1, 2, 1, 2, 3],
        materials: vec![material(1.0, 0, 1, 3, "body.png*shine.sph"), material(0.98, 2, 0, 3, "glow.spa"), material(0.5, 0xFF, 0, 0, "")],
        bones: vec![
            pmd_bone("センター", 0xFFFF, 1, 1, 0, [0.0, 8.0, 0.0]),
            pmd_bone("左足", 0, 2, 0, 0, [1.0, 6.0, 0.0]),
            pmd_bone("左ひざ", 1, 3, 4, 0, [1.0, 3.0, 0.0]),
            pmd_bone("左足首", 2, 0, 6, 0, [1.0, 0.5, 0.0]),
            pmd_bone("左足ＩＫ", 0xFFFF, 0, 2, 0, [1.0, 0.5, 0.0]),
            pmd_bone("腕捩", 0, 1, 8, 0, [0.0, 6.0, 0.0]),
            pmd_bone("連動", 0, 0, 5, 1, [0.0, 7.0, 0.0]),
            pmd_bone("比率", 0, 2, 9, 50, [0.0, 7.5, 0.0]),
            pmd_bone("隠し", 0, 0, 7, 0, [0.0, 9.0, 0.0]),
        ],
        iks: vec![
            PmdIk { bone: 4, target: 3, iterations: 40, weight: 0.5, links: vec![2, 1] },
            // Второй IK на той же кости: в PMX ему нужна отдельная кость.
            PmdIk { bone: 4, target: 2, iterations: 3, weight: 0.25, links: vec![1] },
        ],
        morphs: vec![
            PmdMorph { name: "base".into(), category: 0, offsets: vec![(2, [2.0, 1.0, 0.0]), (3, [3.0, 1.0, 0.0])] },
            PmdMorph { name: "まばたき".into(), category: 2, offsets: vec![(1, [0.0, -0.1, 0.0]), (0, [0.0, -0.2, 0.0])] },
            PmdMorph { name: "あ".into(), category: 3, offsets: vec![(0, [0.0, 0.3, 0.0])] },
        ],
        morph_display: vec![2, 1],
        frame_names: vec![frame_name("legs"), frame_name("other")],
        bone_display: vec![
            PmdBoneDisplay { bone: 1, frame: 1 },
            PmdBoneDisplay { bone: 4, frame: 1 },
            PmdBoneDisplay { bone: 5, frame: 2 },
        ],
        extensions: Some(PmdExtensions {
            english: Some(PmdEnglish {
                name: "Test model".into(),
                comment: "English comment".into(),
                bone_names: ["center", "leg_L", "knee_L", "ankle_L", "leg IK_L", "twist", "follow", "ratio", "hidden"]
                    .map(Into::into)
                    .to_vec(),
                morph_names: vec!["blink".into(), "a".into()],
                frame_names: vec![frame_name("Legs"), frame_name("Other")],
            }),
            toons: Some(toons),
            physics: Some(PmdPhysics {
                bodies: vec![body("нога", 1, [0.0, -1.5, 0.0]), body("свободное", 0xFFFF, [0.5, 0.0, 0.0])],
                joints: vec![PmdJoint {
                    name: "сустав".into(),
                    body_a: 0,
                    body_b: 1,
                    position: [1.0, 2.0, 3.0],
                    rotation: [0.1, 0.2, 0.3],
                    linear_lower: [-1.0; 3],
                    linear_upper: [1.0; 3],
                    angular_lower: [-0.5; 3],
                    angular_upper: [0.5; 3],
                    linear_spring: [10.0; 3],
                    angular_spring: [20.0; 3],
                }],
            }),
        }),
        ..Pmd::default()
    }
}

#[test]
fn pmd_survives_writing_and_reading() {
    let pmd = sample_pmd();
    let bytes = pmd.to_bytes();
    let back = Pmd::from_bytes(&bytes).unwrap();
    assert_eq!(back, pmd);
    assert_eq!(back.to_bytes(), bytes);
    assert_eq!(back.name.text(), "テストモデル");
}

#[test]
fn old_pmd_files_may_end_after_any_optional_section() {
    let full = sample_pmd();
    let ext = full.extensions.clone().unwrap();
    let variants = [
        None,
        Some(PmdExtensions { english: None, toons: None, physics: None }),
        Some(PmdExtensions { english: ext.english.clone(), toons: None, physics: None }),
        Some(PmdExtensions { english: None, toons: ext.toons.clone(), physics: None }),
        Some(ext.clone()),
    ];
    for extensions in variants {
        let pmd = Pmd { extensions, ..full.clone() };
        let bytes = pmd.to_bytes();
        assert_eq!(Pmd::from_bytes(&bytes).unwrap(), pmd);
        // И такой файл переводится в PMX без ошибок целостности.
        let (pmx, _) = to_pmx(&pmd);
        let errors: Vec<_> = pmx::check(&pmx).into_iter().filter(|i| i.severity == pmx::Severity::Error).collect();
        assert_eq!(errors, vec![]);
    }
    // Неизвестные данные в конце сохраняются.
    let mut bytes = full.to_bytes();
    bytes.extend_from_slice(b"tail");
    let pmd = Pmd::from_bytes(&bytes).unwrap();
    assert_eq!(pmd.trailing, b"tail");
    assert_eq!(pmd.to_bytes(), bytes);
}

#[test]
fn damaged_pmd_files_are_rejected_without_panicking() {
    let bytes = sample_pmd().to_bytes();
    // Обрыв в любом месте обязательной части — ошибка.
    let required = Pmd { extensions: None, ..sample_pmd() }.to_bytes().len();
    for len in 0..required {
        assert!(Pmd::from_bytes(&bytes[..len]).is_err(), "обрезка до {len} байт прочиталась без ошибки");
    }
    // Порча любого байта не роняет ни чтение, ни перевод.
    for i in 0..bytes.len() {
        for value in [0x00, 0x7F, 0xFF] {
            let mut broken = bytes.clone();
            broken[i] = value;
            if let Ok(pmd) = Pmd::from_bytes(&broken) {
                let (pmx, _) = to_pmx(&pmd);
                let _ = pmx::check(&pmx);
                let _ = pmx.to_bytes();
            }
        }
    }
    assert!(Pmd::from_bytes(b"PMX \x00\x00\x00\x40").is_err());
}

#[test]
fn pmd_converts_to_pmx_the_way_pmx_editor_does() {
    let pmd = sample_pmd();
    let (pmx, notes) = to_pmx(&pmd);
    assert_eq!((pmx.info.name.as_str(), pmx.info.name_en.as_str()), ("テストモデル", "Test model"));
    assert_eq!(pmx.info.comment, "строка 1\r\nстрока 2", "строки PMX разделены двумя знаками");

    // Вершины: вес 100 и 0 — одна кость; иначе две кости, первой — с большим весом.
    assert_eq!(pmx.vertices[0].skinning, Skinning::Bdef1 { bone: 1 });
    assert_eq!(pmx.vertices[1].skinning, Skinning::Bdef1 { bone: 2 });
    assert_eq!(
        pmx.vertices[2].skinning,
        Skinning::Bdef2 { bones: [2, 1], weight: 1.0 - 30.0 * 0.01 },
        "тем же действием, что в PMX Editor"
    );
    assert_eq!(pmx.vertices[3].skinning, Skinning::Bdef1 { bone: 2 }, "две одинаковые кости — это одна кость");
    assert_eq!((pmx.vertices[0].edge_scale, pmx.vertices[1].edge_scale), (1.0, 0.0));
    assert_eq!(pmx.faces, vec![0, 1, 2, 1, 2, 3]);

    // Материалы: «текстура*сфера», режим сферы по расширению, toon по списку.
    assert_eq!(pmx.textures, vec!["body.png", "shine.sph", "glow.spa", "my_toon.bmp"]);
    let m = &pmx.materials;
    assert_eq!((m[0].texture, m[0].sphere, m[0].sphere_mode, m[0].toon), (0, 1, SphereMode::Multiply, Toon::Shared(0)));
    assert_eq!((m[1].texture, m[1].sphere, m[1].sphere_mode, m[1].toon), (-1, 2, SphereMode::Add, Toon::Texture(3)));
    assert_eq!((m[2].texture, m[2].sphere, m[2].sphere_mode, m[2].toon), (-1, -1, SphereMode::None, Toon::Texture(-1)));
    assert_eq!(m[0].diffuse, [0.8, 0.7, 0.6, 1.0]);
    let all = MaterialFlags::EDGE | MaterialFlags::GROUND_SHADOW | MaterialFlags::CAST_SHADOW | MaterialFlags::RECEIVE_SHADOW;
    assert_eq!(m[0].flags, all);
    assert_eq!(m[1].flags, MaterialFlags::DOUBLE_SIDED, "прозрачность 0.98 — без собственной тени");
    assert_eq!(m[2].flags, MaterialFlags::DOUBLE_SIDED | MaterialFlags::CAST_SHADOW | MaterialFlags::RECEIVE_SHADOW);
    assert_eq!(m.iter().map(|m| m.index_count).collect::<Vec<_>>(), [3, 3, 0]);

    // Кости по видам.
    let b = &pmx.bones;
    let base = BoneFlags::TAIL_IS_BONE | BoneFlags::ROTATABLE | BoneFlags::VISIBLE | BoneFlags::ENABLED;
    assert_eq!((b[0].name.as_str(), b[0].name_en.as_str(), b[0].parent, b[0].tail_bone), ("センター", "center", -1, 1));
    assert_eq!(b[0].flags, base | BoneFlags::MOVABLE);
    assert_eq!((b[1].flags, b[1].tail_bone), (base, 2));
    assert_eq!(b[3].tail_bone, -1, "ноль в PMD — хвоста нет");
    assert!(!b[3].flags.contains(BoneFlags::VISIBLE), "цель IK скрыта");
    // IK: кость, на которую ссылается список IK.
    assert!(b[4].flags.contains(BoneFlags::IK | BoneFlags::MOVABLE));
    assert_eq!((b[4].layer, b[4].ik.target, b[4].ik.loop_count, b[4].ik.limit_angle), (1, 3, 40, 2.0));
    assert_eq!(b[4].ik.links.iter().map(|l| l.bone).collect::<Vec<_>>(), [2, 1]);
    let knee = b[4].ik.links[0].limit.expect("у колена ограничение углов");
    assert!((knee.lower[0] + std::f32::consts::PI).abs() < 1e-6 && (knee.upper[0] + 0.5f32.to_radians()).abs() < 1e-6);
    assert_eq!(b[4].ik.links[1].limit, None);
    // Скручивание: фиксированная ось в сторону кости хвоста.
    assert!(b[5].flags.contains(BoneFlags::FIXED_AXIS) && !b[5].flags.contains(BoneFlags::TAIL_IS_BONE));
    assert_eq!(b[5].fixed_axis, [1.0, 0.0, 0.0]);
    assert_eq!((b[5].tail_bone, b[7].tail_bone), (1, 2), "хвост выключен, но номер помнится: он нужен при записи в PMD");
    // Наследование вращения: полное и с коэффициентом.
    assert!(b[6].flags.contains(BoneFlags::INHERIT_ROTATION));
    assert_eq!((b[6].inherit_parent, b[6].inherit_ratio, b[6].layer), (1, 1.0, 2));
    assert!(b[7].flags.contains(BoneFlags::INHERIT_ROTATION) && !b[7].flags.contains(BoneFlags::VISIBLE));
    assert_eq!((b[7].inherit_parent, b[7].inherit_ratio), (2, 0.5));
    assert!(!b[8].flags.contains(BoneFlags::VISIBLE));
    // Второй IK той же кости вынесен в отдельную скрытую кость.
    assert_eq!(b.len(), 10);
    assert_eq!((b[9].name.as_str(), b[9].parent, b[9].ik.target, b[9].ik.loop_count, b[9].ik.limit_angle), ("左足ＩＫ+", 4, 2, 3, 1.0));
    assert!(!b[9].flags.contains(BoneFlags::VISIBLE) && b[9].flags.contains(BoneFlags::IK));
    assert_eq!(b[9].layer, 1, "потомок считается не раньше родителя");
    assert!(notes.iter().any(|n| n.contains("несколько IK")), "{notes:?}");

    // Морфы: базовый убран, остальные ссылаются на вершины напрямую.
    assert_eq!(pmx.morphs.len(), 2);
    assert_eq!((pmx.morphs[0].name.as_str(), pmx.morphs[0].name_en.as_str(), pmx.morphs[0].panel), ("まばたき", "blink", MorphPanel::Eye));
    let MorphOffsets::Vertex(offsets) = &pmx.morphs[0].offsets else { panic!() };
    assert_eq!(offsets.iter().map(|o| (o.vertex, o.offset[1])).collect::<Vec<_>>(), [(3, -0.1), (2, -0.2)]);
    assert_eq!(pmx.morphs[1].panel, MorphPanel::Mouth);

    // Рамки: две системные, затем рамки костей; номера морфов сдвинуты на базовый.
    let f = &pmx.display_frames;
    assert_eq!(f.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["Root", "表情", "legs", "other"]);
    assert_eq!(f[0].items, vec![FrameItem::Bone(0)]);
    assert_eq!(f[1].items, vec![FrameItem::Morph(1), FrameItem::Morph(0)]);
    assert_eq!((f[2].name_en.as_str(), &f[2].items), ("Legs", &vec![FrameItem::Bone(1), FrameItem::Bone(4)]));
    assert_eq!(f[3].items, vec![FrameItem::Bone(5)]);

    // Тела: позиция из относительной становится абсолютной.
    let r = &pmx.rigid_bodies;
    assert_eq!((r[0].bone, r[0].position), (1, [1.0, 4.5, 0.0]));
    assert_eq!((r[1].bone, r[1].position), (-1, [0.5, 8.0, 0.0]), "тело без кости отсчитывается от первой кости");
    assert_eq!((r[0].group, r[0].collision_mask, r[0].shape, r[0].mode), (2, 0xFFFB, BodyShape::Capsule, BodyMode::Dynamic));
    assert_eq!((r[0].mass, r[0].linear_damping, r[0].angular_damping, r[0].restitution, r[0].friction), (1.5, 0.25, 0.75, 0.1, 0.9));
    let j = &pmx.joints[0];
    assert_eq!((j.kind, j.body_a, j.body_b, j.position, j.angular_spring), (JointKind::Spring6Dof, 0, 1, [1.0, 2.0, 3.0], [20.0; 3]));

    // Результат — корректная модель PMX 2.0, которая записывается и читается обратно.
    let errors: Vec<_> = pmx::check(&pmx).into_iter().filter(|i| i.severity == pmx::Severity::Error).collect();
    assert_eq!(errors, vec![]);
    assert_eq!(pmx.required_version(), 2.0);
    assert_eq!(pmx::Pmx::from_bytes(&pmx.to_bytes().unwrap()).unwrap(), as_saved(pmx));
}

/// Модель после записи в PMX: номера кости хвоста при выключенном хвосте в файле нет.
fn as_saved(mut pmx: pmx::Pmx) -> pmx::Pmx {
    pmx.bones.iter_mut().filter(|b| !b.flags.contains(BoneFlags::TAIL_IS_BONE)).for_each(|b| b.tail_bone = pmx::NONE);
    pmx
}

#[test]
fn models_are_recognised_by_content() {
    let pmd = sample_pmd();
    let opened = open_model_bytes(&pmd.to_bytes()).unwrap();
    assert_eq!(opened.format, ModelFormat::Pmd);
    assert_eq!(opened.pmx, to_pmx(&pmd).0);

    let pmx_bytes = opened.pmx.to_bytes().unwrap();
    let again = open_model_bytes(&pmx_bytes).unwrap();
    assert_eq!((again.format, again.pmx), (ModelFormat::Pmx, as_saved(opened.pmx)));
    assert!(open_model_bytes(b"not a model at all").is_err());
}

// ───────────────────────────── VMD ─────────────────────────────

fn sample_vmd() -> Vmd {
    let mut interpolation = [0u8; 64];
    for (i, byte) in interpolation.iter_mut().enumerate() {
        *byte = (i * 3 % 128) as u8;
    }
    let bone = |name: &str, frame: u32| BoneKey {
        name: name.into(),
        frame,
        position: [1.0, 2.0, 3.0],
        rotation: [0.0, 0.0, 0.0, 1.0],
        interpolation,
    };
    let mut model_name = vec![0u8; 20];
    model_name[..5].copy_from_slice(b"model");
    // После конца имени MMD оставляет в поле мусор.
    model_name[6..].fill(0xFD);
    Vmd {
        model_name,
        bones: vec![bone("センター", 0), bone("左足ＩＫ", 30), bone("センター", 60), bone("нет её", 10)],
        morphs: vec![
            MorphKey { name: "まばたき".into(), frame: 5, weight: 1.0 },
            MorphKey { name: "あ".into(), frame: 90, weight: 0.5 },
            MorphKey { name: "ω".into(), frame: 7, weight: 0.25 },
        ],
        cameras: Some(vec![CameraKey {
            frame: 120,
            distance: -45.0,
            position: [0.0, 10.0, 0.0],
            rotation: [0.1, 0.2, 0.0],
            interpolation: [20; 24],
            fov: 30,
            orthographic: 0,
        }]),
        lights: Some(vec![LightKey { frame: 0, color: [0.6; 3], direction: [-0.5, -1.0, 0.5] }]),
        shadows: Some(vec![ShadowKey { frame: 0, mode: 1, distance: 0.1 }]),
        ik: Some(vec![IkKey { frame: 0, visible: 1, states: vec![("左足ＩＫ".into(), 1), ("右足ＩＫ".into(), 0)] }]),
        ..Vmd::default()
    }
}

#[test]
fn vmd_survives_writing_and_reading() {
    let motion = sample_vmd();
    let bytes = motion.to_bytes();
    let back = Vmd::from_bytes(&bytes).unwrap();
    assert_eq!(back, motion);
    assert_eq!(back.to_bytes(), bytes);
    assert_eq!(back.model_name(), "model");
    assert_eq!(back.last_frame(), 120);
    assert!(!back.is_camera_motion());

    // Старые файлы обрываются после любого из поздних разделов.
    for sections in 0..4 {
        let mut old = motion.clone();
        if sections < 4 {
            old.ik = None;
        }
        if sections < 3 {
            old.shadows = None;
        }
        if sections < 2 {
            old.lights = None;
        }
        if sections < 1 {
            old.cameras = None;
        }
        let bytes = old.to_bytes();
        assert_eq!(Vmd::from_bytes(&bytes).unwrap(), old, "разделов после морфов: {sections}");
    }
}

/// Ключ камеры первого вида короче: одна кривая на всё и никакого угла обзора. Теней и IK там нет.
#[test]
fn the_first_format_has_short_camera_keys() {
    let second = Vmd { bones: Vec::new(), morphs: Vec::new(), shadows: None, ik: None, ..sample_vmd() };
    let mut bytes = b"Vocaloid Motion Data file\0\0\0\0\0model\0\0\0\0\0".to_vec();
    bytes.extend([0; 8]);
    let data = second.to_bytes();
    let camera = 50 + 8;
    bytes.extend(&data[camera..camera + 4 + 32]);
    bytes.extend([10, 20, 30, 40]);
    bytes.extend(&data[camera + 4 + 61..]);
    bytes.extend(b"tail");
    let first = Vmd::from_bytes(&bytes).unwrap();
    let key = &first.cameras.as_ref().unwrap()[0];
    let curves: Vec<u8> = [10, 20, 30, 40].repeat(6);
    let same = CameraKey { interpolation: curves.try_into().unwrap(), fov: 45, ..second.cameras.as_ref().unwrap()[0] };
    assert_eq!(*key, same);
    assert_eq!((&first.lights, &first.shadows, &first.ik), (&second.lights, &None, &None));
    assert_eq!(first.to_bytes(), bytes);
}

#[test]
fn damaged_vmd_files_are_rejected_without_panicking() {
    let bytes = sample_vmd().to_bytes();
    let required = Vmd { cameras: None, lights: None, shadows: None, ik: None, ..sample_vmd() }.to_bytes().len();
    for len in 0..required {
        assert!(Vmd::from_bytes(&bytes[..len]).is_err(), "обрезка до {len} байт прочиталась без ошибки");
    }
    for i in 0..bytes.len() {
        let mut broken = bytes.clone();
        broken[i] = 0xFF;
        let _ = Vmd::from_bytes(&broken);
    }
    assert!(Vmd::from_bytes(&sample_pmd().to_bytes()).is_err());
    assert!(vmd::is_vmd(&bytes) && !vmd::is_vmd(b"Pmd"));
}

#[test]
fn a_motion_is_matched_against_a_model_by_names() {
    let (mut model, _) = to_pmx(&sample_pmd());
    // Имя длиннее 15 байт Shift-JIS: движение не сможет к нему обратиться.
    model.bones[8].name = "とても長い名前のボーン".into();
    model.morphs[1].name = "😀".into();
    let report = vmd::match_motion(&sample_vmd(), &model);
    assert_eq!((report.bones, report.morphs), (3, 3));
    assert_eq!(report.missing_bones, vec!["нет её"]);
    assert_eq!(report.missing_morphs, vec!["ω", "あ"]);
    assert_eq!(report.unreachable_bones, vec!["とても長い名前のボーン"]);
    assert_eq!(report.unreachable_morphs, vec!["😀"]);

    // Длинное имя узнаётся и обрезанным посреди знака, как пишет MMD, и по целым знакам, как пишут другие.
    type Spelling = fn(&str) -> FixedText<15>;
    for spelling in [FixedText::cut as Spelling, |name| FixedText::new(name)] {
        let mut motion = sample_vmd();
        motion.bones.truncate(1);
        motion.bones[0].name = spelling("とても長い名前のボーン");
        assert!(vmd::match_motion(&motion, &model).missing_bones.is_empty(), "{}", motion.bones[0].name.text());
    }
}

// ───────────────────────── настоящие файлы ─────────────────────────

fn collect(dir: &Path, extension: &str, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            let name = entry.file_name();
            if name != "target" && name != ".git" && name != "_re" && name != "scratchpad" {
                collect(&path, extension, out);
            }
        } else if path.extension().is_some_and(|e| e.eq_ignore_ascii_case(extension)) {
            out.push(path);
        }
    }
}

/// Настоящие файлы PMD и VMD, какие найдутся рядом с проектом, читаются и
/// записываются обратно байт в байт.
#[test]
fn real_pmd_and_vmd_files_roundtrip_byte_for_byte() {
    let root =
        std::env::var_os("PMX_TEST_MODELS").map(PathBuf::from).unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.."));
    let (mut motions, mut models) = (Vec::new(), Vec::new());
    collect(&root, "vmd", &mut motions);
    collect(&root, "pmd", &mut models);
    for path in &motions {
        let bytes = fs::read(path).unwrap();
        let motion = Vmd::from_bytes(&bytes).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        assert!(motion.to_bytes() == bytes, "{}: запись не совпала с исходным файлом", path.display());
    }
    for path in &models {
        let bytes = fs::read(path).unwrap();
        let model = Pmd::from_bytes(&bytes).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        assert!(model.to_bytes() == bytes, "{}: запись не совпала с исходным файлом", path.display());
        let (pmx, _) = to_pmx(&model);
        pmx.to_bytes().unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    }
    println!("проверено файлов: VMD {}, PMD {}", motions.len(), models.len());
}
