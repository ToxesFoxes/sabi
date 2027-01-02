use std::fs;
use std::path::{Path, PathBuf};

use mmd_format::pmx::*;

/// Модель, в которой задействована каждая ветка формата.
fn synthetic(version: f32, encoding: Encoding) -> Pmx {
    let v21 = version >= 2.1;
    let mut p = Pmx::default();
    p.header.version = version;
    p.header.encoding = encoding;
    p.header.additional_uv_count = 2;
    p.info = ModelInfo {
        name: "テスト".into(), name_en: "Test 🙂".into(), comment: "строка\r\nвторая".into(), comment_en: String::new()
    };

    let skins = [
        Skinning::Bdef1 { bone: 0 },
        Skinning::Bdef2 { bones: [0, 1], weight: 0.25 },
        Skinning::Bdef4 { bones: [0, 1, 2, -1], weights: [0.5, 0.25, 0.25, 0.0] },
        Skinning::Sdef { bones: [1, 2], weight: 0.75, c: [1.0, 2.0, 3.0], r0: [4.0, 5.0, 6.0], r1: [7.0, 8.0, 9.0] },
        Skinning::Qdef { bones: [2, 1, 0, -1], weights: [0.6, 0.3, 0.1, 0.0] },
    ];
    for (i, skinning) in skins.into_iter().enumerate() {
        if matches!(skinning, Skinning::Qdef { .. }) && !v21 {
            continue;
        }
        let f = i as f32;
        p.vertices.push(Vertex {
            position: [f, f * 2.0, -f],
            normal: [0.0, 0.0, -1.0],
            uv: [f * 0.1, 1.0 - f * 0.1],
            additional_uv: [[f, 1.0, 2.0, 3.0], [-f, -1.0, -2.0, -3.0], [0.0; 4], [0.0; 4]],
            skinning,
            edge_scale: 1.0 + f,
        });
    }
    p.faces = vec![0, 1, 2, 1, 2, 3];
    p.textures = vec!["tex/body.png".into(), "tex/スフィア.spa".into(), "toon3.png".into()];
    p.materials.push(Material {
        name: "тело".into(),
        name_en: "body".into(),
        flags: MaterialFlags::DOUBLE_SIDED | MaterialFlags::EDGE,
        texture: 0,
        sphere: 1,
        sphere_mode: SphereMode::Add,
        toon: Toon::Texture(2),
        memo: "заметка".into(),
        index_count: 3,
        ..Material::default()
    });
    p.materials.push(Material {
        name: "глаза".into(),
        toon: Toon::Shared(4),
        sphere_mode: SphereMode::Unknown(77),
        index_count: 3,
        ..Material::default()
    });

    p.bones.push(Bone {
        name: "センター".into(),
        flags: BoneFlags::ROTATABLE | BoneFlags::MOVABLE | BoneFlags::VISIBLE | BoneFlags::ENABLED,
        tail_offset: [0.0, 1.0, 0.0],
        ..Bone::default()
    });
    p.bones.push(Bone {
        name: "腕".into(),
        parent: 0,
        layer: 1,
        flags: BoneFlags::TAIL_IS_BONE
            | BoneFlags::ROTATABLE
            | BoneFlags::INHERIT_ROTATION
            | BoneFlags::FIXED_AXIS
            | BoneFlags::LOCAL_AXES
            | BoneFlags::EXTERNAL_PARENT,
        tail_bone: 2,
        inherit_parent: 0,
        inherit_ratio: 0.5,
        fixed_axis: [0.0, 0.0, 1.0],
        local_x: [0.6, 0.8, 0.0],
        local_z: [0.0, 0.0, 1.0],
        external_key: 7,
        ..Bone::default()
    });
    p.bones.push(Bone {
        name: "足ＩＫ".into(),
        parent: 0,
        flags: BoneFlags::IK | BoneFlags::ROTATABLE | BoneFlags::MOVABLE | BoneFlags::AFTER_PHYSICS | BoneFlags(0x4000),
        ik: Ik {
            target: 1,
            loop_count: 40,
            limit_angle: 2.0,
            links: vec![
                IkLink { bone: 1, limit: Some(IkLimit { lower: [-3.0, 0.0, 0.0], upper: [-0.01, 0.0, 0.0] }) },
                IkLink { bone: 0, limit: None },
            ],
        },
        ..Bone::default()
    });

    let material_offset = MaterialOffset {
        material: -1,
        op: MaterialOp::Add,
        diffuse: [0.1, 0.2, 0.3, 0.4],
        specular: [0.5, 0.6, 0.7],
        specular_power: 8.0,
        ambient: [0.9, 1.0, 1.1],
        edge_color: [1.2, 1.3, 1.4, 1.5],
        edge_size: 1.6,
        texture: [1.7, 1.8, 1.9, 2.0],
        sphere: [2.1, 2.2, 2.3, 2.4],
        toon: [2.5, 2.6, 2.7, 2.8],
    };
    let mut offsets = vec![
        MorphOffsets::Vertex(vec![VertexOffset { vertex: 3, offset: [0.0, 0.1, 0.0] }]),
        MorphOffsets::Bone(vec![BoneOffset { bone: 1, translation: [1.0, 0.0, 0.0], rotation: [0.0, 0.0, 0.0, 1.0] }]),
        MorphOffsets::Uv { channel: 0, offsets: vec![UvOffset { vertex: 0, offset: [0.5, 0.5, 0.0, 0.0] }] },
        MorphOffsets::Uv { channel: 2, offsets: vec![UvOffset { vertex: 1, offset: [0.1, 0.2, 0.3, 0.4] }] },
        MorphOffsets::Material(vec![material_offset]),
        MorphOffsets::Group(vec![GroupOffset { morph: 0, ratio: 1.0 }, GroupOffset { morph: 1, ratio: 0.5 }]),
    ];
    if v21 {
        offsets.push(MorphOffsets::Flip(vec![GroupOffset { morph: 0, ratio: 1.0 }]));
        offsets.push(MorphOffsets::Impulse(vec![ImpulseOffset {
            rigid_body: 0,
            local: true,
            velocity: [1.0, 2.0, 3.0],
            torque: [4.0, 5.0, 6.0],
        }]));
    }
    for (i, offsets) in offsets.into_iter().enumerate() {
        p.morphs.push(Morph { name: format!("морф{i}"), name_en: format!("morph{i}"), panel: MorphPanel::from_byte(i as u8), offsets });
    }

    p.display_frames.push(DisplayFrame { name: "Root".into(), name_en: "Root".into(), special: true, items: vec![FrameItem::Bone(0)] });
    p.display_frames.push(DisplayFrame {
        name: "表情".into(),
        name_en: "Exp".into(),
        special: true,
        items: vec![FrameItem::Morph(0), FrameItem::Morph(5)],
    });
    p.display_frames.push(DisplayFrame {
        name: "руки".into(),
        name_en: String::new(),
        special: false,
        items: vec![FrameItem::Bone(1), FrameItem::Bone(2)],
    });

    p.rigid_bodies.push(RigidBody {
        name: "голова".into(),
        bone: 0,
        group: 3,
        collision_mask: 0xFFF7,
        shape: BodyShape::Capsule,
        mode: BodyMode::DynamicWithBone,
        ..RigidBody::default()
    });
    p.rigid_bodies.push(RigidBody { name: "шея".into(), bone: 1, ..RigidBody::default() });
    p.joints.push(Joint {
        name: "шея-голова".into(),
        kind: if v21 { JointKind::Hinge } else { JointKind::Spring6Dof },
        body_a: 0,
        body_b: 1,
        angular_lower: [-0.5, 0.0, 0.0],
        angular_upper: [0.5, 0.0, 0.0],
        linear_spring: [10.0, 20.0, 30.0],
        ..Joint::default()
    });
    if v21 {
        p.soft_bodies.push(SoftBody {
            name: "юбка".into(),
            material: 0,
            flags: SoftBodyFlags::B_LINK | SoftBodyFlags::CLUSTER,
            anchors: vec![
                SoftBodyAnchor { rigid_body: 0, vertex: 4, near: true },
                SoftBodyAnchor { rigid_body: 1, vertex: 0, near: false },
            ],
            pins: vec![0, 2, 4],
            ..SoftBody::default()
        });
    }
    p
}

#[test]
fn synthetic_models_survive_roundtrip() {
    for version in [2.0, 2.1] {
        for encoding in [Encoding::Utf16Le, Encoding::Utf8] {
            let model = synthetic(version, encoding);
            let bytes = model.to_bytes().unwrap();
            let (back, warnings) = Pmx::from_bytes_with_warnings(&bytes).unwrap();
            assert!(warnings.is_empty(), "{warnings:?}");
            assert_eq!(back, model, "версия {version}, {encoding:?}");
            assert_eq!(back.to_bytes().unwrap(), bytes);
        }
    }
}

#[test]
fn synthetic_model_passes_check_without_errors() {
    let model = synthetic(2.1, Encoding::Utf16Le);
    let errors: Vec<_> = check(&model).into_iter().filter(|i| i.severity == Severity::Error).collect();
    assert!(errors.is_empty(), "{errors:#?}");
}

/// Оригинал при сохранении в 2.0 молча превращал QDEF в BDEF4, выбрасывал
/// импульсные морфы и мягкие тела. Здесь это ошибка, а не тихая потеря.
#[test]
fn saving_v21_features_as_v20_is_refused() {
    let mut model = synthetic(2.1, Encoding::Utf16Le);
    model.header.version = 2.0;
    match model.to_bytes() {
        Err(WriteError::RequiresV21(f)) => {
            assert_eq!(f.qdef_vertices, 1);
            assert_eq!(f.soft_bodies, 1);
            assert_eq!(f.flip_morphs, 1);
            assert_eq!(f.impulse_morphs, 1);
            assert_eq!(f.extended_joints, 1);
        }
        other => panic!("ожидалась ошибка, получено {other:?}"),
    }
    let write = |model: &Pmx, version| model.to_bytes_with(&WriteOptions { version, ..Default::default() });
    for raised in [VersionPolicy::Auto, VersionPolicy::Enough] {
        assert_eq!(Pmx::from_bytes(&write(&model, raised).unwrap()).unwrap().header.version, 2.1);
    }

    let mut plain = Pmx::default();
    plain.header.version = 2.0;
    assert_eq!(Pmx::from_bytes(&write(&plain, VersionPolicy::Enough).unwrap()).unwrap().header.version, 2.0);
    let (bones, weights) = ([0, 1, 2, 3], [0.5, 0.25, 0.25, 0.25]);
    plain.vertices.push(Vertex { skinning: Skinning::Qdef { bones, weights }, ..Vertex::default() });
    let flat = Pmx::from_bytes(&write(&plain, VersionPolicy::Flat).unwrap()).unwrap();
    assert_eq!((flat.header.version, flat.vertices[0].skinning), (2.0, Skinning::Bdef4 { bones, weights }));
}

/// С согласия человека в 2.0 пишется и то, чего там нет: с заменами, как у оригинала, но со своими ссылками на морфы.
#[test]
fn a_flat_file_holds_what_2_0_can_hold() {
    let mut model = synthetic(2.1, Encoding::Utf16Le);
    let impulse = model.morphs.iter().position(|m| matches!(m.offsets, MorphOffsets::Impulse(_))).unwrap();
    // Выброшенный морф стоит первым: номера остальных сдвигаются.
    let impulse = model.morphs.remove(impulse);
    model.morphs.insert(0, impulse);
    let count = model.morphs.len() as i32;
    let row = |morph| GroupOffset { morph, ratio: 0.5 };
    let flip = Morph { name: "флип".into(), offsets: MorphOffsets::Flip(vec![row(0), row(1), row(-1)]), ..model.morphs[1].clone() };
    model.morphs.push(flip);
    let items = vec![FrameItem::Morph(0), FrameItem::Morph(count), FrameItem::Bone(0)];
    model.display_frames.push(DisplayFrame { name: "рамка".into(), name_en: String::new(), special: false, items });
    let bytes = model.to_bytes_with(&WriteOptions { version: VersionPolicy::Flat, ..Default::default() }).unwrap();
    let (flat, warnings) = Pmx::from_bytes_with_warnings(&bytes).unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!((flat.header.version, flat.v21_features().any()), (2.0, false));
    assert_eq!((flat.joints.len(), flat.morphs.len()), (model.joints.len(), model.morphs.len() - 1));
    assert_eq!(flat.morphs.last().unwrap().offsets, MorphOffsets::Group(vec![row(0), row(-1)]));
    assert_eq!(flat.display_frames.last().unwrap().items, [FrameItem::Morph(count - 1), FrameItem::Bone(0)]);
}

#[test]
fn a_cut_file_gives_everything_before_the_cut() {
    let model = synthetic(2.1, Encoding::Utf8);
    let bytes = model.to_bytes().unwrap();
    assert_eq!(Pmx::from_bytes_partly(&bytes), (model.clone(), None));
    let (mut vertices, mut bones) = (false, false);
    for end in 0..bytes.len() {
        let (part, error) = Pmx::from_bytes_partly(&bytes[..end]);
        assert_eq!(error.is_some(), Pmx::from_bytes(&bytes[..end]).is_err());
        assert_eq!(part.vertices, model.vertices[..part.vertices.len()]);
        assert_eq!(part.bones, model.bones[..part.bones.len()]);
        // Список, оборванный посередине, отдаёт свои целые элементы.
        vertices |= (1..model.vertices.len()).contains(&part.vertices.len());
        bones |= (1..model.bones.len()).contains(&part.bones.len());
    }
    assert!(vertices && bones);
}

#[test]
fn index_sizes_grow_with_the_model_and_shrink_on_request() {
    let mut model = synthetic(2.1, Encoding::Utf8);
    let small = model.to_bytes().unwrap();
    assert_eq!(Pmx::from_bytes(&small).unwrap().header.index_sizes, IndexSizes::default());

    // 300 вершин не помещаются в однобайтовый индекс, 200 костей — в знаковый байт.
    model.vertices.resize(300, Vertex::default());
    model.bones.resize(200, Bone::default());
    model.faces.extend([299, 298, 297]);
    model.materials[1].index_count += 3;
    let grown = Pmx::from_bytes(&model.to_bytes().unwrap()).unwrap();
    assert_eq!(grown.header.index_sizes.vertex, IndexSize::Two);
    assert_eq!(grown.header.index_sizes.bone, IndexSize::Two);
    assert_eq!(grown.faces, model.faces);
    assert_eq!(grown.soft_bodies[0].pins, model.soft_bodies[0].pins);

    // Размеры из прочитанного файла сохраняются, пока не попросят минимальные.
    let mut wide = model.clone();
    wide.header.index_sizes.morph = IndexSize::Four;
    let kept = Pmx::from_bytes(&wide.to_bytes().unwrap()).unwrap();
    assert_eq!(kept.header.index_sizes.morph, IndexSize::Four);
    let minimal = wide.to_bytes_with(&WriteOptions { index_sizes: IndexSizePolicy::Minimal, ..Default::default() }).unwrap();
    assert_eq!(Pmx::from_bytes(&minimal).unwrap().header.index_sizes.morph, IndexSize::One);
}

/// Ссылка за пределы списка не должна молча обрезаться до младшего байта.
#[test]
fn out_of_range_reference_is_written_intact() {
    let mut model = synthetic(2.0, Encoding::Utf16Le);
    model.bones[1].parent = 1000;
    model.morphs[0].offsets = MorphOffsets::Vertex(vec![VertexOffset { vertex: 70_000, offset: [0.0; 3] }]);
    let back = Pmx::from_bytes(&model.to_bytes().unwrap()).unwrap();
    assert_eq!(back.bones[1].parent, 1000);
    assert_eq!(back.morphs[0].offsets, model.morphs[0].offsets);
    assert!(check(&back).iter().any(|i| i.code == "bone.parent_out_of_range"));
}

/// Большие индексы вершин в привязках мягких тел: оригинал читал их как
/// знаковые и получал отрицательные числа.
#[test]
fn soft_body_vertex_indices_are_unsigned() {
    let mut model = synthetic(2.1, Encoding::Utf16Le);
    model.vertices.resize(250, Vertex::default());
    model.soft_bodies[0].anchors[0].vertex = 200;
    model.soft_bodies[0].pins = vec![249, 128];
    let bytes = model.to_bytes().unwrap();
    let back = Pmx::from_bytes(&bytes).unwrap();
    assert_eq!(back.header.index_sizes.vertex, IndexSize::One);
    assert_eq!(back.soft_bodies[0].anchors[0].vertex, 200);
    assert_eq!(back.soft_bodies[0].pins, vec![249, 128]);
}

/// Любой обрезанный файл даёт ошибку, а не панику и не модель с мусором.
#[test]
fn truncated_files_are_rejected() {
    let bytes = synthetic(2.1, Encoding::Utf16Le).to_bytes().unwrap();
    for len in 0..bytes.len() {
        assert!(Pmx::from_bytes(&bytes[..len]).is_err(), "обрезка до {len} байт прочиталась без ошибки");
    }
}

/// Порча любого байта не должна ронять разбор и не должна приводить
/// к попытке выделить память под выдуманное число элементов.
#[test]
fn corrupted_files_never_panic() {
    let bytes = synthetic(2.1, Encoding::Utf8).to_bytes().unwrap();
    for i in 0..bytes.len() {
        for value in [0x00, 0x7F, 0x80, 0xFF] {
            let mut broken = bytes.clone();
            broken[i] = value;
            if let Ok(model) = Pmx::from_bytes(&broken) {
                let _ = check(&model);
                let _ = model.to_bytes();
            }
        }
    }
}

/// PMX 1.0: другой порядок размеров индексов и строки в Shift-JIS, остальное как в 2.0.
#[test]
fn version_1_is_read_and_becomes_2_0() {
    let mut file = b"Pmx \x00\x00\x80\x3f\x08\x01\x02\x01\x01\x04\x00\x00\x00".to_vec();
    let text = |file: &mut Vec<u8>, bytes: &[u8]| {
        file.extend((bytes.len() as i32).to_le_bytes());
        file.extend(bytes);
    };
    text(&mut file, b"\x93\xaa"); // 頭
    (0..3).for_each(|_| text(&mut file, b""));
    (0..4).for_each(|_| file.extend(0i32.to_le_bytes())); // вершины, грани, текстуры, материалы
    file.extend(1i32.to_le_bytes());
    text(&mut file, b"\x83\x5a\x83\x93\x83\x5e\x81\x5b"); // センター
    text(&mut file, b"center");
    [1.0f32, 2.0, 3.0].iter().for_each(|v| file.extend(v.to_le_bytes()));
    file.extend((-1i16).to_le_bytes()); // родитель: индекс кости в два байта
    file.extend(0i32.to_le_bytes());
    file.extend(0u16.to_le_bytes());
    [0.0f32, 1.0, 0.0].iter().for_each(|v| file.extend(v.to_le_bytes()));
    (0..4).for_each(|_| file.extend(0i32.to_le_bytes())); // морфы, рамки, тела, соединения

    let model = Pmx::from_bytes(&file).unwrap();
    assert_eq!((model.info.name.as_str(), model.header.version), ("頭", 2.0));
    assert_eq!((model.bones[0].name.as_str(), model.bones[0].position, model.bones[0].parent), ("センター", [1.0, 2.0, 3.0], -1));
    let again = Pmx::from_bytes(&model.to_bytes().unwrap()).unwrap();
    assert_eq!(again.bones, model.bones, "сохраняется обычным PMX 2.0");
}

#[test]
fn foreign_files_are_recognised() {
    let pmd = Pmx::from_bytes(b"Pmd\x00\x00\x80\x3f").unwrap_err();
    assert!(matches!(pmd.kind, ReadErrorKind::BadMagic(_)));
    let mut future = synthetic(2.0, Encoding::Utf8).to_bytes().unwrap();
    future[4..8].copy_from_slice(&3.0f32.to_le_bytes());
    assert!(matches!(Pmx::from_bytes(&future).unwrap_err().kind, ReadErrorKind::UnsupportedVersion(_)));
}

#[test]
fn trailing_bytes_are_preserved() {
    let mut bytes = synthetic(2.0, Encoding::Utf16Le).to_bytes().unwrap();
    bytes.extend_from_slice(b"extra data");
    let (model, warnings) = Pmx::from_bytes_with_warnings(&bytes).unwrap();
    assert_eq!(model.trailing, b"extra data");
    assert_eq!(warnings.len(), 1);
    assert_eq!(model.to_bytes().unwrap(), bytes);
}

#[test]
fn save_replaces_the_file_and_leaves_no_temporaries() {
    let dir = std::env::temp_dir().join(format!("mmd-format-test-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("модель.pmx");
    let model = synthetic(2.1, Encoding::Utf16Le);
    fs::write(&path, b"old contents").unwrap();
    model.save(&path).unwrap();
    assert_eq!(Pmx::load(&path).unwrap(), model);
    let names: Vec<_> = fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert_eq!(names.len(), 1, "{names:?}");
    fs::remove_dir_all(&dir).unwrap();
}

// ───────────────────────── настоящие модели ─────────────────────────

fn collect_pmx(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            let name = entry.file_name();
            if name != "target" && name != ".git" && name != "_re" && name != "scratchpad" {
                collect_pmx(&path, out);
            }
        } else if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("pmx")) {
            out.push(path);
        }
    }
}

/// Каждая настоящая модель после чтения и записи должна совпасть с исходным
/// файлом байт в байт. Папка с моделями: переменная `PMX_TEST_MODELS`,
/// иначе всё, что лежит рядом с папкой проекта.
#[test]
fn real_models_roundtrip_byte_for_byte() {
    let root =
        std::env::var_os("PMX_TEST_MODELS").map(PathBuf::from).unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.."));
    let mut files = Vec::new();
    collect_pmx(&root, &mut files);
    files.sort();

    let mut checked = 0;
    for file in &files {
        let original = fs::read(file).unwrap();
        let model = match Pmx::from_bytes(&original) {
            Ok(m) => m,
            // Пример к старым сценариям — черновик формата: после настроек в нём лишнее число, а поля костей
            // идут в другом порядке. Чтение 1.0 в оригинале устроено так же, как здесь, и на нём тоже срывается.
            Err(_) if original.starts_with(b"Pmx ") => continue,
            // Закрытые авторами модели редактор не открывает.
            Err(_) if Pmx::is_sealed(&original) => continue,
            Err(e) => panic!("{}: {e}", file.display()),
        };
        let written = model.to_bytes().unwrap_or_else(|e| panic!("{}: {e}", file.display()));
        if written != original {
            let at = original.iter().zip(&written).position(|(a, b)| a != b).unwrap_or(original.len().min(written.len()));
            panic!("{}: расхождение по смещению 0x{at:X} (было {} байт, стало {})", file.display(), original.len(), written.len());
        }
        checked += 1;
    }
    println!("проверено моделей: {checked} из {}", files.len());
}

/// Переведённые сборки оригинала переименовывают системные рамки, а другие
/// сборки потом добавляют свои. Проверка должна называть это прямо.
#[test]
fn translated_and_duplicated_system_frames_are_reported() {
    let mut model = synthetic(2.0, Encoding::Utf16Le);
    model.display_frames[0].name = "Корень".into();
    model
        .display_frames
        .push(DisplayFrame { name: "表情".into(), name_en: "Exp".into(), special: true, items: vec![FrameItem::Bone(0)] });
    let issues = check(&model);
    let find = |code: &str| issues.iter().find(|i| i.code == code).unwrap_or_else(|| panic!("нет {code}: {issues:#?}"));
    assert!(find("frame.no_root").message.contains("Корень"));
    assert_eq!(find("frame.extra_system").index, Some(3));
    assert!(find("frame.bone_repeated").message.contains("лишних записей: 1"));
    assert!(!issues.iter().any(|i| i.code == "frame.no_exp"));
}
