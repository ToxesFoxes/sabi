//! Обмен с другими форматами: PMD, OBJ, X.

use std::path::{Path, PathBuf};

use mmd_format::pmx::*;
use mmd_format::{obj, open_model_bytes, pmd, xfile};

/// Два треугольника в двух материалах, кость-потомок, IK, морф, тела и соединение.
fn sample() -> Pmx {
    let mut p =
        Pmx { info: ModelInfo { name: "образец".into(), name_en: "sample".into(), ..ModelInfo::default() }, ..Pmx::default() };
    for (n, [x, y]) in [[0.0, 0.0], [0.0, 2.0], [2.0, 2.0], [2.0, 0.0]].into_iter().enumerate() {
        let skinning = if n % 2 == 0 { Skinning::Bdef1 { bone: 0 } } else { Skinning::Bdef2 { bones: [1, 0], weight: 0.75 } };
        p.vertices.push(Vertex { position: [x, y, 1.0], normal: [0.0, 0.0, -1.0], uv: [x / 2.0, y / 2.0], skinning, ..Vertex::default() });
    }
    p.faces = vec![0, 1, 2, 0, 2, 3];
    p.textures = vec!["a.png".into(), "b.spa".into()];
    let flat = Material {
        index_count: 3,
        flags: MaterialFlags::RECEIVE_SHADOW | MaterialFlags::CAST_SHADOW,
        diffuse: [0.5, 0.25, 1.0, 1.0],
        specular_power: 5.0,
        toon: Toon::Shared(1),
        ..Material::default()
    };
    p.materials.push(Material { name: "a".into(), texture: 0, sphere: 1, sphere_mode: SphereMode::Add, ..flat.clone() });
    p.materials.push(Material { name: "b".into(), ..flat });
    let flags = BoneFlags::ROTATABLE | BoneFlags::VISIBLE | BoneFlags::ENABLED | BoneFlags::TAIL_IS_BONE;
    for (name, parent) in [("足", -1), ("ひざ", 0), ("足首", 1), ("足ＩＫ", -1)] {
        p.bones.push(Bone {
            name: name.into(),
            parent,
            position: [0.0, 3.0 - p.bones.len() as f32, 0.0],
            flags,
            tail_bone: -1,
            ..Bone::default()
        });
    }
    p.bones[3].flags = flags | BoneFlags::IK | BoneFlags::MOVABLE;
    p.bones[3].ik =
        Ik { target: 2, loop_count: 40, limit_angle: 2.0, links: vec![IkLink { bone: 1, limit: None }, IkLink { bone: 0, limit: None }] };
    p.morphs.push(Morph {
        name: "あ".into(),
        name_en: "a".into(),
        panel: MorphPanel::Mouth,
        offsets: MorphOffsets::Vertex(vec![VertexOffset { vertex: 2, offset: [0.0, 0.5, 0.0] }]),
    });
    p.display_frames.push(DisplayFrame { name: "Root".into(), special: true, items: vec![FrameItem::Bone(0)], ..DisplayFrame::default() });
    p.display_frames
        .push(DisplayFrame { name: "表情".into(), special: true, items: vec![FrameItem::Morph(0)], ..DisplayFrame::default() });
    p.display_frames.push(DisplayFrame {
        name: "足".into(),
        items: vec![FrameItem::Bone(1), FrameItem::Bone(3)],
        ..DisplayFrame::default()
    });
    for bone in [0, 1] {
        p.rigid_bodies.push(RigidBody { name: format!("тело{bone}"), bone, position: [1.0, 2.0, 3.0], ..RigidBody::default() });
    }
    p.joints.push(Joint { name: "связь".into(), body_a: 0, body_b: 1, ..Joint::default() });
    p
}

#[test]
fn a_model_survives_the_trip_to_pmd_and_back() {
    let original = sample();
    let (written, notes) = pmd::from_pmx(&original).unwrap();
    assert!(notes.is_empty(), "{notes:?}");
    let back = open_model_bytes(&written.to_bytes()).unwrap().pmx;
    assert_eq!(back.vertices, original.vertices);
    assert_eq!(back.faces, original.faces);
    assert_eq!(back.morphs, original.morphs);
    assert_eq!(
        back.display_frames,
        original
            .display_frames
            .iter()
            .cloned()
            .map(|mut f| {
                f.name_en = match f.name.as_str() {
                    "Root" => "Root".into(),
                    "表情" => "Exp".into(),
                    _ => String::new(),
                };
                f
            })
            .collect::<Vec<_>>()
    );
    assert_eq!(back.rigid_bodies, original.rigid_bodies);
    assert_eq!(back.joints, original.joints);
    let ik = &back.bones[3].ik;
    assert_eq!((ik.target, ik.loop_count, ik.limit_angle, ik.links.len()), (2, 40, 2.0, 2));
    let m = &back.materials[0];
    assert_eq!((back.textures[m.texture as usize].as_str(), back.textures[m.sphere as usize].as_str()), ("a.png", "b.spa"));
    assert_eq!((m.sphere_mode, m.toon, m.diffuse), (SphereMode::Add, Toon::Shared(1), original.materials[0].diffuse));
}

#[test]
fn what_pmd_cannot_hold_is_reported_and_too_big_models_are_refused() {
    let mut p = sample();
    p.vertices[0].skinning = Skinning::Bdef4 { bones: [0, 1, 2, 3], weights: [0.1, 0.4, 0.3, 0.2] };
    p.morphs.push(Morph { name: "г".into(), name_en: String::new(), panel: MorphPanel::Other, offsets: MorphOffsets::Group(Vec::new()) });
    p.soft_bodies.push(SoftBody::default());
    let (written, notes) = pmd::from_pmx(&p).unwrap();
    assert_eq!((written.vertices[0].bones, written.vertices[0].weight), ([1, 2], 57));
    for word in ["четырьмя костями", "кроме вершинных", "мягкие тела"] {
        assert!(notes.iter().any(|n| n.contains(word)), "{word}: {notes:?}");
    }
    p.vertices.resize(70_000, Vertex::default());
    assert!(pmd::from_pmx(&p).unwrap_err().contains("70000"));
}

/// Сетка та же с точностью до порядка вершин: треугольники сравниваются по углам.
fn triangles(p: &Pmx) -> Vec<Vec<[i32; 8]>> {
    let round = |v: f32| (v * 1000.0).round() as i32;
    let mut out: Vec<Vec<[i32; 8]>> = p
        .faces
        .chunks(3)
        .map(|f| {
            let corner = |i: u32| {
                let v = &p.vertices[i as usize];
                let (a, n, t) = (v.position, v.normal, v.uv);
                [a[0], a[1], a[2], n[0], n[1], n[2], t[0], t[1]].map(round)
            };
            let mut corners: Vec<_> = f.iter().map(|i| corner(*i)).collect();
            // Обход сохраняется, начало — любое.
            let first = (0..3).min_by_key(|k| corners[*k]).unwrap();
            corners.rotate_left(first);
            corners
        })
        .collect();
    out.sort();
    out
}

#[test]
fn meshes_survive_obj_and_x() {
    let original = sample();
    let (text, library) = obj::write(&original, "образец.mtl");
    let (from_obj, notes) = obj::read(&text, "образец", |name| (name == "образец.mtl").then(|| library.clone())).unwrap();
    assert!(notes.is_empty(), "{notes:?}");
    assert_eq!(triangles(&from_obj), triangles(&original));
    let names: Vec<(&str, i32)> = from_obj.materials.iter().map(|m| (m.name.as_str(), m.index_count)).collect();
    assert_eq!(names, [("a", 3), ("b", 3)]);
    assert_eq!((from_obj.textures.as_slice(), from_obj.materials[0].diffuse), (&["a.png".to_owned()][..], [0.5, 0.25, 1.0, 1.0]));

    let bytes = xfile::write(&original, 0.1);
    let (from_x, notes) = xfile::read(&bytes, "образец", 10.0).unwrap();
    assert!(notes.is_empty(), "{notes:?}");
    assert_eq!(triangles(&from_x), triangles(&original));
    assert_eq!(from_x.textures, original.textures);
    assert_eq!((from_x.materials[0].sphere_mode, from_x.materials[1].index_count), (SphereMode::Add, 3));
    for p in [&from_obj, &from_x] {
        assert!(check(p).iter().all(|i| i.severity != Severity::Error), "{:?}", check(p));
        assert_eq!(Pmx::from_bytes(&p.to_bytes().unwrap()).unwrap(), *p);
    }
}

#[test]
fn obj_details_quads_negative_indices_and_missing_normals() {
    let text = "v 0 0 0\nv 0 1 0\nv 1 1 0\nv 1 0 0\nusemtl red\nf -4 -3 -2 -1\nf 1 2 99\nl 1 2\n";
    let (p, notes) = obj::read(text, "q", |_| None).unwrap();
    assert_eq!((p.faces.len(), p.vertices.len(), p.materials[0].name.as_str()), (6, 4, "red"));
    assert!((p.vertices[0].normal[2].abs() - 1.0).abs() < 1e-6, "нормаль посчитана по грани");
    assert_eq!(notes.len(), 2, "{notes:?}");
    assert!(obj::read("# пусто", "q", |_| None).is_err());
}

#[test]
fn x_frames_shared_materials_and_the_binary_variant() {
    let text = r#"xof 0303txt 0032
template Foo { <3D82AB5E-62DA-11cf-AB39-0020AF71E433> DWORD a; array FLOAT b[a]; }
Material Red { 1.0;0.0;0.0;1.0;; 5.0; 0.0;0.0;0.0;; 0.2;0.0;0.0;; TextureFilename { "tex\\a.png"; } }
Frame Root { FrameTransformMatrix { 1,0,0,0, 0,1,0,0, 0,0,1,0, 0,5,0,1;; }
 Frame Tip { FrameTransformMatrix { 1,0,0,0, 0,1,0,0, 0,0,1,0, 1,0,0,1;; } }
 Mesh { 3; 0;0;0;, 0;1;0;, 1;0;0;; 1; 3;0,1,2;;
  MeshMaterialList { 1; 1; 0;; { Red } }
  SkinWeights { "Tip"; 2; 1,2; 1.0,0.5; 1,0,0,0,0,1,0,0,0,0,1,0,0,0,0,1;; }
  SkinWeights { "Root"; 2; 0,2; 1.0,0.5; 1,0,0,0,0,1,0,0,0,0,1,0,0,0,0,1;; } } }"#;
    let (p, _) = xfile::read(text.as_bytes(), "x", 1.0).unwrap();
    assert_eq!(
        p.bones.iter().map(|b| (b.name.as_str(), b.parent, b.position)).collect::<Vec<_>>(),
        [("Root", -1, [0.0, 5.0, 0.0]), ("Tip", 0, [1.0, 5.0, 0.0])]
    );
    assert_eq!(p.vertices[1].position, [0.0, 6.0, 0.0], "кадр сдвинул сетку");
    assert_eq!(p.vertices[1].skinning, Skinning::Bdef1 { bone: 1 });
    assert!(matches!(p.vertices[2].skinning, Skinning::Bdef2 { weight, .. } if weight == 0.5));
    assert_eq!((p.materials[0].name.as_str(), p.textures[0].as_str()), ("Red", "tex\\a.png"));

    // Та же сетка двоичными токенами.
    let mut b = b"xof 0303bin 0032".to_vec();
    let word = |b: &mut Vec<u8>, v: u16| b.extend(v.to_le_bytes());
    let name = |b: &mut Vec<u8>, n: &str| {
        word(b, 1);
        b.extend((n.len() as u32).to_le_bytes());
        b.extend(n.as_bytes());
    };
    let ints = |b: &mut Vec<u8>, list: &[u32]| {
        word(b, 6);
        b.extend((list.len() as u32).to_le_bytes());
        list.iter().for_each(|v| b.extend(v.to_le_bytes()));
    };
    name(&mut b, "Mesh");
    word(&mut b, 10);
    ints(&mut b, &[3]);
    word(&mut b, 7);
    b.extend(9u32.to_le_bytes());
    [0.0f32, 0.0, 0.0, 0.0, 1.0, 0.0, 1.0, 0.0, 0.0].iter().for_each(|v| b.extend(v.to_le_bytes()));
    ints(&mut b, &[1, 3, 0, 1, 2]);
    word(&mut b, 11);
    let (p, _) = xfile::read(&b, "x", 1.0).unwrap();
    assert_eq!((p.vertices.len(), p.faces.as_slice()), (3, &[0, 1, 2][..]));

    // И сжатая: один блок MSZIP.
    let body = &text.as_bytes()[16..];
    let packed = miniz_oxide::deflate::compress_to_vec(body, 6);
    let mut z = b"xof 0303tzip0032".to_vec();
    z.extend((body.len() as u32 + 16).to_le_bytes());
    z.extend((body.len() as u16).to_le_bytes());
    z.extend((packed.len() as u16 + 2).to_le_bytes());
    z.extend(b"CK");
    z.extend(&packed);
    assert_eq!(xfile::read(&z, "x", 1.0).unwrap().0.vertices.len(), 3);
    assert!(xfile::read(b"xof 0303tzip0032\xff\xff", "x", 1.0).is_err());
}

fn collect(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect(&path, out);
        } else if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("pmx")) {
            out.push(path);
        }
    }
}

#[test]
fn real_models_go_through_every_format() {
    let mut paths = Vec::new();
    collect(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../моделька"), &mut paths);
    for path in paths {
        let Ok(original) = Pmx::load(&path) else { continue };
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let owned: i32 = original.materials.iter().map(|m| m.index_count).sum();
        let (text, library) = obj::write(&original, "m.mtl");
        let (from_obj, _) = obj::read(&text, "m", |_| Some(library.clone())).unwrap();
        assert_eq!(from_obj.faces.len() as i32, owned, "{name}: OBJ");
        let (from_x, notes) = xfile::read(&xfile::write(&original, 0.1), "m", 10.0).unwrap();
        assert_eq!(from_x.faces.len() as i32, owned, "{name}: X {notes:?}");
        match pmd::from_pmx(&original) {
            Ok((written, notes)) => {
                let back = open_model_bytes(&written.to_bytes()).unwrap().pmx;
                assert_eq!(
                    (back.vertices.len(), &back.faces, back.bones.len()),
                    (original.vertices.len(), &original.faces, original.bones.len()),
                    "{name}"
                );
                println!("{name}: PMD записан, замечаний {}", notes.len());
            }
            Err(e) => {
                assert!(original.vertices.len() > 65535, "{name}: {e}");
                println!("{name}: {e}");
            }
        }
    }
}

/// Испортить файл сотнями способов: вырезать кусок, подменить байт, повторить
/// часть. Разбор обязан вернуть ошибку или модель, но не упасть и не зависнуть.
fn spoil(bytes: &[u8], mut parse: impl FnMut(&[u8])) {
    // Простой повторяемый генератор: при ошибке испорченный файл получится тем же.
    let mut seed = 0x2545_F491_4F6C_DD1Du64;
    let mut random = move |below: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % below.max(1) as u64) as usize
    };
    for step in (0..bytes.len()).step_by(bytes.len().div_ceil(400)) {
        parse(&bytes[..step]);
    }
    let nasty: [&[u8]; 9] = [b"-1", b"999999999999", b"nan", b"1e39", b"/", b"{", b"}", b";", b"\xFF\xFE"];
    for _ in 0..1500 {
        let mut broken = bytes.to_vec();
        for _ in 0..=random(3) {
            let (from, length) = (random(broken.len()), random(12));
            let to = (from + length).min(broken.len());
            match random(4) {
                0 => broken[from] = random(256) as u8,
                1 => drop(broken.drain(from..to)),
                2 => drop(broken.splice(from..to, nasty[random(nasty.len())].iter().copied())),
                _ => {
                    let piece = broken[from..to].to_vec();
                    broken.splice(from..from, piece);
                }
            }
            if broken.is_empty() {
                break;
            }
        }
        parse(&broken);
    }
}

#[test]
fn spoiled_files_of_every_text_format_never_crash_the_reader() {
    let (text, library) = obj::write(&sample(), "a.mtl");
    spoil(text.as_bytes(), |data| drop(obj::read(&String::from_utf8_lossy(data), "а", |_| Some(library.clone()))));
    spoil(library.as_bytes(), |data| drop(obj::read(&text, "а", |_| Some(String::from_utf8_lossy(data).into_owned()))));
    spoil(&xfile::write(&sample(), 10.0), |data| drop(xfile::read(data, "а", 10.0)));
    let pose = "Vocaloid Pose Data file\r\n\r\nмодель.osm;\r\n2;\r\n\r\nBone0{足\r\n  0.1,0.2,0.3;\r\n  0.0,0.0,0.0,1.0;\r\n}\r\n\r\nBone1{ひざ\r\n  0,0,0;\r\n  0,0,0.7,0.7;\r\n}\r\n";
    let (pose, _, _) = encoding_rs::SHIFT_JIS.encode(pose);
    assert!(mmd_format::vpd::Vpd::from_bytes(&pose).is_ok());
    spoil(&pose, |data| drop(mmd_format::vpd::Vpd::from_bytes(data)));
}

/// MMD берёт нормали аксессуара из файла, только если есть развёртка; иначе считает их сам, не сглаживая
/// рёбра, у которых в файле разные нормали.
#[test]
fn accessory_normals_follow_mmd() {
    let roof = |extra: &str| {
        let text = format!(
            "xof 0302txt 0064\nMesh m {{\n6;\n0;0;2;,\n2;0;0;,\n2;-2;0;,\n0;-2;2;,\n4;0;2;,\n4;-2;2;;\n2;\n4;0,1,2,3;,\n4;1,4,5,2;;\n{extra}}}\n"
        );
        xfile::read_accessory(text.as_bytes(), "крыша").unwrap()
    };
    let normals = |extra: &str| roof(extra).vertices.iter().map(|v| v.normal).collect::<Vec<_>>();
    let ridge = |list: &[[f32; 3]]| list.iter().filter(|n| n[2] < -0.99).count();
    let flat = "MeshNormals {\n2;\n-1;0;-1;,\n1;0;-1;;\n2;\n4;0,0,0,0;,\n4;1,1,1,1;;\n}\n";
    let same = "MeshNormals {\n2;\n0;1;0;,\n0;1;0;;\n2;\n4;0,0,0,0;,\n4;1,1,1,1;;\n}\n";
    let map = "MeshTextureCoords {\n6;\n0;0;,\n0;0;,\n0;0;,\n0;0;,\n0;0;,\n0;0;;\n}\n";
    assert_eq!(ridge(&normals("")), 2, "без нормалей гребень сглажен");
    assert_eq!(ridge(&normals(flat)), 0, "разные нормали делят гребень");
    assert_eq!(normals(flat).len(), 8);
    assert_eq!(ridge(&normals(same)), 2, "одинаковые — нет, а сами не действуют");
    assert!(normals(&format!("{same}{map}")).iter().all(|n| *n == [0.0, 1.0, 0.0]), "с развёрткой нормали как в файле");
}

/// Экран MMD показывает на текстуре, в строке которой есть `screen.bmp` этими же буквами и нет звёздочки.
#[test]
fn the_screen_of_an_accessory_is_known_by_its_name() {
    let screens = |file: &str| {
        let text = format!(
            "xof 0302txt 0064\nMesh m {{\n3;\n0;0;0;,\n0;1;0;,\n1;0;0;;\n1;\n3;0,1,2;;\nMeshMaterialList {{ 1; 1; 0;;\n\
             Material {{ 1.0;1.0;1.0;1.0;; 5.0; 0.0;0.0;0.0;; 0.0;0.0;0.0;; TextureFilename {{ \"{file}\"; }} }} }} }}\n"
        );
        xfile::read_with_screens(text.as_bytes(), "щит").unwrap().1
    };
    for (file, screen) in [
        ("screen.bmp", true),
        ("myscreen.bmp", true),
        ("screen.bmp.d/a.png", true),
        ("SCREEN.BMP", false),
        ("screen.bmp*a.sph", false),
        ("a.sph*screen.bmp", false),
        ("a.bmp", false),
    ] {
        assert_eq!(screens(file) == [0], screen, "{file}");
    }
}

/// Числа сняты с самого PMX Editor: он записал такие же модели.
#[test]
fn pmd_is_written_the_way_pmx_editor_does() {
    let mut p = sample();
    p.info.comment = "one\r\ntwo".into();
    p.info.name = "LightBloomController2".into();
    p.display_frames[2].name_en = "legs".into();
    p.materials[0].flags = MaterialFlags::GROUND_SHADOW | MaterialFlags::RECEIVE_SHADOW;
    p.materials[1].flags = MaterialFlags::DOUBLE_SIDED | MaterialFlags::RECEIVE_SHADOW | MaterialFlags::CAST_SHADOW;
    p.textures = vec!["tex\\a.png".into(), "very long folder\\b.spa".into()];
    p.morphs[0].panel = MorphPanel::System;
    // Кость 2 — конец первого IK и звено второго, причём скрытое.
    p.bones[2].flags.set(BoneFlags::VISIBLE, false);
    let second = Ik { target: 0, loop_count: 3, limit_angle: 1.0, links: vec![IkLink { bone: 2, limit: None }] };
    p.bones.push(Bone { name: "つま先ＩＫ".into(), ik: second, ..p.bones[3].clone() });
    // Хвост выключен, но ось смотрит на кость 1.
    p.bones.push(Bone {
        name: "捩り".into(),
        position: [5.0, 2.0, 0.0],
        flags: BoneFlags::FIXED_AXIS | BoneFlags::VISIBLE,
        fixed_axis: [-1.0, 0.0, 0.0],
        ..Bone::default()
    });
    let (w, _) = pmd::from_pmx(&p).unwrap();
    assert_eq!((w.comment.text().as_str(), w.name.text().as_str()), ("one\ntwo", "LightBloomControlle"), "в конце имени остаётся ноль");
    let english = w.extensions.as_ref().unwrap().english.as_ref().unwrap();
    assert_eq!((w.frame_names[0].text().as_str(), english.frame_names[0].text().as_str()), ("足\n", "legs"));
    assert_eq!(w.materials.iter().map(|m| (m.alpha, m.edge)).collect::<Vec<_>>(), [(0.98, 1), (0.99, 0)]);
    assert_eq!(w.materials[0].texture.text(), "a.png*b.spa", "вместе пути не помещаются");
    assert_eq!(w.morphs[1].category, 0);
    assert_eq!((w.bones[2].kind, w.bones[2].ik_parent, w.bones[1].kind, w.bones[0].kind), (4, 4, 4, 6));
    assert_eq!((w.bones[5].kind, w.bones[5].tail), (8, 1));
    // У кости, прочитанной из PMD, хвост помнится: ближайшая кость на оси не ищется.
    p.bones[5].tail_bone = 3;
    assert_eq!(pmd::from_pmx(&p).unwrap().0.bones[5].tail, 3);
    // Доля поворота бывает отрицательной: −1 записывается как 65436 и так же читается.
    p.bones[5] = Bone { flags: BoneFlags::INHERIT_ROTATION, inherit_parent: 1, inherit_ratio: -1.0, ..p.bones[5].clone() };
    let (w, _) = pmd::from_pmx(&p).unwrap();
    assert_eq!((w.bones[5].kind, w.bones[5].tail, w.bones[5].ik_parent), (9, 1, 65436));
    assert_eq!(open_model_bytes(&w.to_bytes()).unwrap().pmx.bones[5].inherit_ratio, -1.0);
    p.materials[0].sphere_mode = SphereMode::SubTexture;
    assert_eq!(pmd::from_pmx(&p).unwrap().0.materials[0].texture.text(), "tex\\a.png");
}

/// Контур и тень на земле в PMD — один признак: оригинал ставит его, если есть хоть одно из двух. О том, чего в модели
/// не было, сказано в потерях.
#[test]
fn an_outline_gained_in_pmd_is_reported() {
    for (flags, edge, said) in [
        (MaterialFlags::GROUND_SHADOW, 1, Some("получили контур")),
        (MaterialFlags::EDGE, 1, Some("получили тень")),
        (MaterialFlags::EDGE | MaterialFlags::GROUND_SHADOW, 1, None),
        (MaterialFlags::empty(), 0, None),
    ] {
        let mut p = sample();
        p.materials.iter_mut().for_each(|m| m.flags = flags);
        let (w, lost) = pmd::from_pmx(&p).unwrap();
        assert_eq!(w.materials[0].edge, edge);
        let found: Vec<_> = lost.iter().filter(|l| l.contains("один признак")).collect();
        assert_eq!(found.len(), usize::from(said.is_some()), "{lost:?}");
        assert!(said.is_none_or(|s| found[0].contains(s)), "{lost:?}");
    }
}

/// Direct3D оставляет вершинам места из файла, вершины другой нормали ставит в конец, а незанятые не выбрасывает.
#[test]
fn x_vertices_keep_the_order_of_the_file() {
    let text = "xof 0302txt 0064\nMesh { 5; 0;0;0;, 1;0;0;, 2;0;0;, 3;1;0;, 4;0;0;; 2; 3;4,3,1;, 3;3,0,1;; \
        MeshNormals { 2; 0;0;1;, 0;1;0;; 2; 3;0,0,0;, 3;1,0,0;; } }";
    let (p, _) = xfile::read(text.as_bytes(), "", 1.0).unwrap();
    assert_eq!(p.vertices.iter().map(|v| v.position[0]).collect::<Vec<_>>(), [0.0, 1.0, 2.0, 3.0, 4.0, 3.0]);
    assert_eq!(p.faces, [4, 3, 1, 5, 0, 1]);
}

/// Имена в файле X: те, на которых PMX Editor (Direct3D) отвечает «Parse error», заменяются.
#[test]
fn x_material_names_are_ones_direct3d_can_parse() {
    let mut p = sample();
    for (name, written) in
        [("a_b1", "a_b1"), ("髪", "material_0"), ("1a", "material_0"), ("a-b.c(1)", "material_0"), ("a|b!@", "material_0"), ("Mesh", "Mesh"), ("BYTE", "BYTE"), ("floats", "floats")]
            .into_iter()
            .chain("word dword float double char uchar sword sdword string unicode cstring ulonglong template array binary binary_resource FLOAT String".split(' ').map(|w| (w, "material_0")))
    {
        p.materials[0].name = name.into();
        let text = String::from_utf8_lossy(&xfile::write(&p, 1.0)).into_owned();
        assert!(text.contains(&format!("Material {written} {{")), "{name}");
    }
}

/// Нормали файла, в котором их нет: числа выдал Direct3D внутри PMX Editor.
#[test]
fn missing_x_normals_weigh_faces_by_their_angle() {
    let text = "xof 0302txt 0064\nMesh { 4; 0;0;0;, 0;3;0;, 1;0;0;, 0;0;2;; 3; 3;0,1,2;, 3;0,2,3;, 3;0,3,1;; }";
    let (p, _) = xfile::read(text.as_bytes(), "", 1.0).unwrap();
    for (place, wanted) in [
        ([0.0, 0.0, 0.0], [-0.577_350_26, -0.577_350_26, -0.577_350_26]),
        ([0.0, 3.0, 0.0], [-0.877_253_95, 0.0, -0.480_026_63]),
        ([1.0, 0.0, 0.0], [0.0, -0.663_320_96, -0.748_335_06]),
        ([0.0, 0.0, 2.0], [-0.904_408_3, -0.426_668_17, 0.0]),
    ] {
        let found = p.vertices.iter().find(|v| v.position == place).unwrap().normal;
        assert!(found.iter().zip(wanted).all(|(a, b): (_, f32)| (a - b).abs() < 1e-5), "{place:?}: {found:?}");
    }
}
