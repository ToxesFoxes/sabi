//! Чтение glTF и FBX: файлы собраны здесь же.

use std::path::PathBuf;

use mmd_format::pmx::*;
use mmd_format::{ModelFormat, open_model};

fn folder(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("mmd-scenes-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

/// Нормаль каждой грани смотрит туда же, куда нормали её вершин: обход по правилу PMX.
fn faces_look_outwards(pmx: &Pmx) -> bool {
    pmx.faces.as_chunks::<3>().0.iter().all(|t| {
        let [a, b, c] = t.map(|v| &pmx.vertices[v as usize]);
        let side = |p: &Vertex| -> [f32; 3] { std::array::from_fn(|k| p.position[k] - a.position[k]) };
        let (u, v) = (side(b), side(c));
        let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
        n.iter().zip(&a.normal).map(|(x, y)| x * y).sum::<f32>() > 0.0
    })
}

fn near(a: [f32; 3], b: [f32; 3]) -> bool {
    a.iter().zip(&b).all(|(a, b)| (a - b).abs() < 1e-3)
}

const PNG: [u8; 12] = [0x89, b'P', b'N', b'G', 13, 10, 26, 10, 0, 0, 0, 0];

/// GLB: квадрат лицом в +Z на двух костях, морф и вложенная картинка.
fn glb(extension: &str) -> Vec<u8> {
    let mut bin: Vec<u8> = Vec::new();
    let mut views = Vec::new();
    let mut add = |bytes: Vec<u8>| {
        views.push(format!(r#"{{"buffer":0,"byteOffset":{},"byteLength":{}}}"#, bin.len(), bytes.len()));
        bin.extend(bytes);
        bin.resize(bin.len().next_multiple_of(4), 0);
    };
    let floats = |v: &[f32]| v.iter().flat_map(|f| f.to_le_bytes()).collect::<Vec<u8>>();
    add(floats(&[0.0, 0.0, 0.1, 1.0, 0.0, 0.1, 1.0, 2.0, 0.1, 0.0, 2.0, 0.1]));
    add(floats(&[0.0, 0.0, 1.0].repeat(4)));
    add(floats(&[0.0, 1.0, 1.0, 1.0, 1.0, 0.0, 0.0, 0.0]));
    add(vec![0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0]);
    add(floats(&[[1.0, 0.0, 0.0, 0.0], [1.0, 0.0, 0.0, 0.0], [0.25, 0.75, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0]].concat()));
    add([0u16, 1, 2, 0, 2, 3].iter().flat_map(|i| i.to_le_bytes()).collect());
    let matrix = |y: f32| [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, y, 0.0, 1.0];
    add(floats(&[matrix(0.0), matrix(-1.0)].concat()));
    add(floats(&[0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.08, 0.0, 0.0, 0.0]));
    add(PNG.to_vec());
    let json = format!(
        r#"{{"asset":{{"version":"2.0"}}{extension},"scene":0,"scenes":[{{"nodes":[0,2]}}],
        "nodes":[{{"name":"hips","children":[1]}},{{"name":"spine","translation":[0,1,0]}},{{"mesh":0,"skin":0}}],
        "skins":[{{"joints":[0,1],"inverseBindMatrices":6}}],
        "meshes":[{{"extras":{{"targetNames":["smile"]}},"primitives":[{{"attributes":{{"POSITION":0,"NORMAL":1,"TEXCOORD_0":2,"JOINTS_0":3,"WEIGHTS_0":4}},"indices":5,"material":0,"targets":[{{"POSITION":7}}]}}]}}],
        "materials":[{{"name":"skin","pbrMetallicRoughness":{{"baseColorFactor":[1,0.5,0.5,1],"baseColorTexture":{{"index":0}}}}}}],
        "textures":[{{"source":0}}],"images":[{{"bufferView":8,"mimeType":"image/png","name":"face/../x"}}],
        "accessors":[
        {{"bufferView":0,"componentType":5126,"count":4,"type":"VEC3","min":[0,0,0.1],"max":[1,2,0.1]}},
        {{"bufferView":1,"componentType":5126,"count":4,"type":"VEC3"}},{{"bufferView":2,"componentType":5126,"count":4,"type":"VEC2"}},
        {{"bufferView":3,"componentType":5121,"count":4,"type":"VEC4"}},{{"bufferView":4,"componentType":5126,"count":4,"type":"VEC4"}},
        {{"bufferView":5,"componentType":5123,"count":6,"type":"SCALAR"}},{{"bufferView":6,"componentType":5126,"count":2,"type":"MAT4"}},
        {{"bufferView":7,"componentType":5126,"count":4,"type":"VEC3","min":[0,0,0],"max":[0,0,0.08]}}],
        "bufferViews":[{}],"buffers":[{{"byteLength":{}}}]}}"#,
        views.join(","),
        bin.len()
    );
    let mut json = json.into_bytes();
    json.resize(json.len().next_multiple_of(4), b' ');
    let total = (12 + 8 + json.len() + 8 + bin.len()) as u32;
    let mut out = [b"glTF".as_slice(), &2u32.to_le_bytes(), &total.to_le_bytes()].concat();
    out.extend([&(json.len() as u32).to_le_bytes()[..], b"JSON", &json, &(bin.len() as u32).to_le_bytes(), b"BIN\0", &bin].concat());
    out
}

#[test]
fn a_glb_brings_its_skin_bones_morphs_and_pictures() {
    let folder = folder("glb");
    let path = folder.join("девочка.glb");
    std::fs::write(&path, glb("")).unwrap();
    let opened = open_model(&path).unwrap();
    let p = &opened.pmx;
    assert_eq!((opened.format, p.info.name.as_str()), (ModelFormat::Gltf, "девочка"));
    // Метры становятся единицами MMD, а лицо смотрит в −Z.
    let top = p.vertices.iter().find(|v| near(v.position, [12.5, 25.0, -1.25])).expect("верхний угол на месте");
    assert_eq!((top.normal, top.uv), ([0.0, 0.0, -1.0], [1.0, 0.0]));
    assert!(matches!(top.skinning, Skinning::Bdef2 { bones: [1, 0], weight } if (weight - 0.75).abs() < 1e-5), "{:?}", top.skinning);
    assert!(faces_look_outwards(p));
    let bones: Vec<_> = p.bones.iter().map(|b| (b.name.as_str(), b.parent, b.position)).collect();
    assert_eq!(bones, [("hips", -1, [0.0; 3]), ("spine", 0, [0.0, 12.5, 0.0])]);
    let MorphOffsets::Vertex(moves) = &p.morphs[0].offsets else { panic!("морф вершинный") };
    assert!(p.morphs[0].name == "smile" && moves.len() == 1 && near(moves[0].offset, [0.0, 0.0, -1.0]), "{moves:?}");
    // Картинка извлечена рядом, её имя обезврежено.
    assert_eq!(p.textures, ["девочка_textures\\face__.png"].map(String::from));
    assert_eq!(std::fs::read(folder.join("девочка_textures/face__.png")).unwrap(), PNG);
    assert!(!check(p).iter().any(|i| i.severity == Severity::Error), "{:?}", check(p));

    // Модель VRM 0.x смотрит в файле в −Z: она поворачивается, а не отражается глубиной.
    let vrm = folder.join("аватар.vrm");
    std::fs::write(&vrm, glb(r#","extensionsUsed":["VRM"]"#)).unwrap();
    let p = open_model(&vrm).unwrap().pmx;
    assert!(p.vertices.iter().any(|v| near(v.position, [-12.5, 25.0, 1.25])) && faces_look_outwards(&p));

    // Деталь без кожи, отражённая масштабом узла: нормали и грани остаются согласованы.
    let plain = glb("");
    let from = plain.windows(18).position(|w| w == br#"{"mesh":0,"skin":0"#).unwrap();
    let length = u32::from_le_bytes(plain[12..16].try_into().unwrap()) as usize;
    let mut json = [&plain[20..from], br#"{"mesh":0,"scale":[-1,1,1]"#, &plain[from + 18..20 + length]].concat();
    json.resize(json.len().next_multiple_of(4), b' ');
    let mut whole = [&plain[..12], &(json.len() as u32).to_le_bytes(), b"JSON", &json, &plain[20 + length..]].concat();
    let total = whole.len() as u32;
    whole[8..12].copy_from_slice(&total.to_le_bytes());
    std::fs::write(&path, whole).unwrap();
    let p = open_model(&path).unwrap().pmx;
    assert!(p.vertices.iter().any(|v| near(v.position, [-12.5, 25.0, -1.25]) && v.normal == [0.0, 0.0, -1.0]) && faces_look_outwards(&p));
    std::fs::remove_dir_all(&folder).unwrap();
}

/// Текстовый FBX в сантиметрах: квадрат лицом в +Z, кость, морф, материал с картинкой.
const FBX: &str = r#"; FBX 7.4.0 project file
FBXHeaderExtension:  {
	FBXHeaderVersion: 1003
	FBXVersion: 7400
}
GlobalSettings:  {
	Version: 1000
	Properties70:  {
		P: "UpAxis", "int", "Integer", "",1
		P: "UpAxisSign", "int", "Integer", "",1
		P: "FrontAxis", "int", "Integer", "",2
		P: "FrontAxisSign", "int", "Integer", "",1
		P: "CoordAxis", "int", "Integer", "",0
		P: "CoordAxisSign", "int", "Integer", "",1
		P: "UnitScaleFactor", "double", "Number", "",1
	}
}
Objects:  {
	Geometry: 100, "Geometry::plane", "Mesh" {
		Vertices: *12 {
			a: 0,0,10,100,0,10,100,200,10,0,200,10
		}
		PolygonVertexIndex: *4 {
			a: 0,1,2,-4
		}
		LayerElementNormal: 0 {
			MappingInformationType: "ByPolygonVertex"
			ReferenceInformationType: "Direct"
			Normals: *12 {
				a: 0,0,1,0,0,1,0,0,1,0,0,1
			}
		}
		LayerElementUV: 0 {
			MappingInformationType: "ByPolygonVertex"
			ReferenceInformationType: "Direct"
			UV: *8 {
				a: 0,0,1,0,1,1,0,1
			}
		}
		LayerElementMaterial: 0 {
			MappingInformationType: "AllSame"
			ReferenceInformationType: "IndexToDirect"
			Materials: *1 {
				a: 0
			}
		}
		Layer: 0 {
			LayerElement:  {
				Type: "LayerElementNormal"
				TypedIndex: 0
			}
			LayerElement:  {
				Type: "LayerElementUV"
				TypedIndex: 0
			}
			LayerElement:  {
				Type: "LayerElementMaterial"
				TypedIndex: 0
			}
		}
	}
	Geometry: 101, "Geometry::smile", "Shape" {
		Indexes: *1 {
			a: 2
		}
		Vertices: *3 {
			a: 0,0,8
		}
		Normals: *3 {
			a: 0,0,0
		}
	}
	Model: 200, "Model::body", "Mesh" {
		Version: 232
	}
	Model: 201, "Model::hips", "LimbNode" {
		Version: 232
		Properties70:  {
			P: "Lcl Translation", "Lcl Translation", "", "A",0,100,0
		}
	}
	Material: 300, "Material::skin", "" {
		Version: 102
		ShadingModel: "lambert"
		Properties70:  {
			P: "DiffuseColor", "Color", "", "A",1,0.5,0.5
		}
	}
	Texture: 400, "Texture::face", "" {
		Type: "TextureVideoClip"
		FileName: "C:/work/face.png"
		RelativeFilename: "tex/face.png"
	}
	Deformer: 500, "Deformer::skin", "Skin" {
		Version: 101
	}
	Deformer: 501, "SubDeformer::hips", "Cluster" {
		Version: 100
		Indexes: *4 {
			a: 0,1,2,3
		}
		Weights: *4 {
			a: 1,1,1,1
		}
		Transform: *16 {
			a: 1,0,0,0,0,1,0,0,0,0,1,0,0,-100,0,1
		}
		TransformLink: *16 {
			a: 1,0,0,0,0,1,0,0,0,0,1,0,0,100,0,1
		}
	}
	Deformer: 502, "Deformer::shapes", "BlendShape" {
		Version: 100
	}
	Deformer: 503, "SubDeformer::smile", "BlendShapeChannel" {
		Version: 100
		DeformPercent: 0
		FullWeights: *1 {
			a: 100
		}
	}
}
Connections:  {
	C: "OO",200,0
	C: "OO",201,0
	C: "OO",100,200
	C: "OO",300,200
	C: "OP",400,300, "DiffuseColor"
	C: "OO",500,100
	C: "OO",501,500
	C: "OO",201,501
	C: "OO",502,100
	C: "OO",503,502
	C: "OO",101,503
}
"#;

#[test]
fn an_fbx_brings_its_skin_bones_morphs_and_texture_paths() {
    let folder = folder("fbx");
    let path = folder.join("девочка.fbx");
    std::fs::write(&path, FBX).unwrap();
    let opened = open_model(&path).unwrap();
    let p = &opened.pmx;
    assert_eq!(opened.format, ModelFormat::Fbx);
    let places: Vec<_> = p.vertices.iter().map(|v| v.position).collect();
    let top = p.vertices.iter().position(|v| near(v.position, [12.5, 25.0, -1.25]));
    let top = top.unwrap_or_else(|| panic!("верхний угол на месте: {places:?}"));
    assert!(near(p.vertices[top].normal, [0.0, 0.0, -1.0]) && p.vertices[top].uv == [1.0, 0.0], "{:?}", p.vertices[top]);
    assert!(faces_look_outwards(p));
    assert_eq!(p.bones.len(), 1);
    assert!(p.bones[0].name == "hips" && near(p.bones[0].position, [0.0, 12.5, 0.0]), "{:?}", p.bones[0]);
    assert_eq!(p.vertices[top].skinning, Skinning::Bdef1 { bone: 0 });
    let MorphOffsets::Vertex(moves) = &p.morphs[0].offsets else { panic!("морф вершинный") };
    assert!(moves.len() == 1 && moves[0].vertex as usize == top && near(moves[0].offset, [0.0, 0.0, -1.0]), "{moves:?}");
    assert_eq!((p.materials[0].name.as_str(), p.textures.as_slice()), ("skin", ["tex\\face.png".to_owned()].as_slice()));

    // Деталь без кожи, отражённая масштабом узла.
    let flipped = FBX.replace("\tC: \"OO\",500,100\n", "").replacen(
        "\"Mesh\" {\n\t\tVersion: 232\n",
        "\"Mesh\" {\n\t\tVersion: 232\n\t\tProperties70:  {\n\t\t\tP: \"Lcl Scaling\", \"Lcl Scaling\", \"\", \"A\",-1,1,1\n\t\t}\n",
        1,
    );
    std::fs::write(&path, flipped).unwrap();
    let p = open_model(&path).unwrap().pmx;
    assert!(p.vertices.iter().any(|v| near(v.position, [-12.5, 25.0, -1.25]) && near(v.normal, [0.0, 0.0, -1.0])), "{:?}", p.vertices);
    assert!(faces_look_outwards(&p));
    std::fs::remove_dir_all(&folder).unwrap();
}

/// Двоичный FBX: квадрат 0–1 из двух треугольников, нормаль и развёртка записаны каждому углу.
/// Блок `Takes` пуст: с меткой конца вложенного списка (13 или 25 нулей) или без неё.
fn binary_fbx(version: u32, takes_closed: bool) -> Vec<u8> {
    fn text(s: &str) -> Vec<u8> {
        [&b"S"[..], &(s.len() as u32).to_le_bytes(), s.replace("::", "\0\x01").as_bytes()].concat()
    }
    fn long(v: i64) -> Vec<u8> {
        [&b"L"[..], &v.to_le_bytes()].concat()
    }
    fn array(kind: u8, count: usize, bytes: Vec<u8>) -> Vec<u8> {
        let head: Vec<u8> = [count as u32, 0, bytes.len() as u32].iter().flat_map(|v| v.to_le_bytes()).collect();
        [&[kind][..], &head, &bytes].concat()
    }
    let doubles = |v: &[f64]| array(b'd', v.len(), v.iter().flat_map(|v| v.to_le_bytes()).collect());
    let ints = |v: &[i32]| array(b'i', v.len(), v.iter().flat_map(|v| v.to_le_bytes()).collect());
    let wide = version >= 7500;
    let zero = vec![0u8; if wide { 25 } else { 13 }];
    struct Block(&'static str, Vec<Vec<u8>>, Option<Vec<Block>>);
    fn write(out: &mut Vec<u8>, block: &Block, wide: bool, zero: &[u8]) {
        let start = out.len();
        let own = block.1.concat();
        let numbers = |end: usize| -> Vec<u8> {
            let list = [end, block.1.len(), own.len()];
            list.iter().flat_map(|v| if wide { (*v as u64).to_le_bytes().to_vec() } else { (*v as u32).to_le_bytes().to_vec() }).collect()
        };
        out.extend(numbers(0));
        out.push(block.0.len() as u8);
        out.extend(block.0.as_bytes());
        out.extend(&own);
        if let Some(inner) = &block.2 {
            inner.iter().for_each(|b| write(out, b, wide, zero));
            out.extend(zero);
        }
        let head = numbers(out.len());
        out[start..start + head.len()].copy_from_slice(&head);
    }
    let layer = |name: &'static str, values: &'static str, data: Vec<u8>| {
        Block(
            name,
            vec![[&b"I"[..], &0i32.to_le_bytes()].concat()],
            Some(vec![
                Block("MappingInformationType", vec![text("ByPolygonVertex")], None),
                Block("ReferenceInformationType", vec![text("Direct")], None),
                Block(values, vec![data], None),
            ]),
        )
    };
    let geometry = Block(
        "Geometry",
        vec![long(100), text("plane::Geometry"), text("Mesh")],
        Some(vec![
            Block("Vertices", vec![doubles(&[0., 0., 0., 1., 0., 0., 1., 1., 0., 0., 1., 0.])], None),
            Block("PolygonVertexIndex", vec![ints(&[0, 1, -3, 0, 2, -4])], None),
            layer("LayerElementNormal", "Normals", doubles(&[0., 0., 1.].repeat(6))),
            layer("LayerElementUV", "UV", doubles(&[0., 0., 1., 0., 1., 1., 0., 0., 1., 1., 0., 1.])),
        ]),
    );
    let model = Block("Model", vec![long(200), text("body::Model"), text("Mesh")], Some(Vec::new()));
    let link = |from, to| Block("C", vec![text("OO"), long(from), long(to)], None);
    let blocks = [
        // Не найдя раздела, ufbx сразу просматривает файл до конца и ошибки уже не встречает.
        Block("FBXHeaderExtension", Vec::new(), Some(Vec::new())),
        Block("GlobalSettings", Vec::new(), Some(Vec::new())),
        Block("Documents", Vec::new(), Some(Vec::new())),
        Block("Definitions", Vec::new(), Some(Vec::new())),
        Block("Objects", Vec::new(), Some(vec![geometry, model])),
        Block("Connections", Vec::new(), Some(vec![link(200, 0), link(100, 200)])),
        Block("Takes", Vec::new(), takes_closed.then(Vec::new)),
    ];
    let mut out = b"Kaydara FBX Binary  \0\x1a\0".to_vec();
    out.extend(version.to_le_bytes());
    blocks.iter().for_each(|b| write(&mut out, b, wide, &zero));
    out.extend(&zero);
    // Хвост файла: без него ошибка чтения пустого блока осталась бы незаметной.
    out.extend([0xfa, 0xbc, 0xab, 0x09, 0xd0, 0xc8, 0xd4, 0x66, 0xb1, 0x76, 0xfb, 0x83, 0x1c, 0xf7, 0x26, 0x7e]);
    out.extend([0; 7]);
    out.extend(version.to_le_bytes());
    out.extend([0; 120]);
    out.extend([0xf8, 0x5a, 0x8c, 0x6a, 0xde, 0xf5, 0xd9, 0x7e, 0xec, 0xe9, 0x0c, 0xe3, 0x75, 0x8f, 0x29, 0x0b]);
    out
}

#[test]
fn an_empty_block_without_its_end_mark_does_not_stop_an_fbx() {
    let folder = folder("bare");
    let path = folder.join("a.fbx");
    for version in [7400, 7500] {
        let read = |closed| {
            std::fs::write(&path, binary_fbx(version, closed)).unwrap();
            open_model(&path).unwrap_or_else(|e| panic!("версия {version}, метка {closed}: {e}")).pmx
        };
        let (closed, bare) = (read(true), read(false));
        assert_eq!(closed, bare);
        // Шесть углов, но углов с разными значениями четыре.
        assert_eq!((bare.faces.len(), bare.vertices.len()), (6, 4));
        assert!(faces_look_outwards(&bare));
    }
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn an_fbx_by_trident_has_its_uv_the_other_way_up() {
    let folder = folder("trident");
    let path = folder.join("a.fbx");
    let read = |creator: &str| {
        let head = format!("\tFBXVersion: 7400\n\tCreator: \"{creator}\"\n");
        std::fs::write(&path, FBX.replace("\tFBXVersion: 7400\n", &head)).unwrap();
        let opened = open_model(&path).unwrap();
        (opened.pmx.vertices.iter().map(|v| v.uv).collect::<Vec<_>>(), opened.notes.len())
    };
    let ((plain, quiet), (trident, told)) = (read("Blender"), read("Trident FBX Writer"));
    assert_eq!((quiet, told), (0, 1));
    assert_eq!(trident, plain.iter().map(|[u, v]| [*u, 1.0 - v]).collect::<Vec<_>>());
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn an_fbx_is_dressed_by_unity_materials_lying_next_to_it() {
    let folder = folder("unity");
    let path = folder.join("a.fbx");
    let bare = FBX.replace("\tC: \"OP\",400,300, \"DiffuseColor\"\n", "");
    let sheet = |picture: &str, blend: &str| {
        format!(
            "\u{feff}{{\"m_SavedProperties\": {{\"m_TexEnvs\": {{\"_MainTex\": {{\"m_Texture\": {{\"Name\": \"{picture}\"}}, \
             \"m_Scale\": {{\"X\": 1.0, \"Y\": 1.0}}, \"m_Offset\": {{\"X\": 0.0, \"Y\": 0.0}}}}}}, \
             \"m_Floats\": {{{blend}}}, \"m_Colors\": {{\"_Color\": {{\"r\": 2.0, \"g\": 0.5, \"b\": 0.0, \"a\": 0.25}}}}}}}}"
        )
    };
    let put = |sheet: String| std::fs::write(folder.join("materials/Skin.json"), sheet).unwrap();
    std::fs::create_dir_all(folder.join("materials")).unwrap();
    std::fs::create_dir_all(folder.join("Textures")).unwrap();
    std::fs::write(folder.join("Textures/Face_01.PNG"), PNG).unwrap();
    std::fs::write(&path, &bare).unwrap();

    // Описания нет: материал остаётся как в файле.
    let opened = open_model(&path).unwrap();
    assert!(opened.pmx.textures.is_empty() && opened.notes.is_empty(), "{:?}", opened.notes);

    put(sheet("face_01", ""));
    let opened = open_model(&path).unwrap();
    let skin = &opened.pmx.materials[0];
    assert_eq!((opened.pmx.textures.as_slice(), skin.texture), (["Textures\\Face_01.PNG".to_owned()].as_slice(), 0));
    assert_eq!((skin.diffuse, skin.ambient), ([1.0, 0.5, 0.0, 1.0], [0.5, 0.25, 0.0]));
    assert_eq!(opened.notes.len(), 1, "{:?}", opened.notes);
    put(sheet("face_01", "\"_DstBlend\": 10.0"));
    assert_eq!(open_model(&path).unwrap().pmx.materials[0].diffuse[3], 0.25);

    // Картинки нет или имя уводит из папки: материал не тронут, об этом сказано. Мусор пропускается.
    for name in ["нет такой", "../Textures/face_01"] {
        put(sheet(name, ""));
        let opened = open_model(&path).unwrap();
        assert!(opened.pmx.textures.is_empty() && opened.notes.len() == 1 && opened.notes[0].contains(name), "{:?}", opened.notes);
    }
    for junk in ["", "{", "[]", "{\"m_SavedProperties\": 5}"] {
        put(junk.to_owned());
        assert!(open_model(&path).unwrap().pmx.textures.is_empty());
    }

    // Своя картинка файла важнее.
    put(sheet("face_01", ""));
    std::fs::write(&path, FBX).unwrap();
    assert_eq!(open_model(&path).unwrap().pmx.textures, ["tex\\face.png"].map(String::from));
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn spoiled_scenes_never_crash_the_reader() {
    let folder = folder("spoiled");
    for (name, bytes) in [("a.glb", glb("")), ("a.fbx", FBX.as_bytes().to_vec()), ("b.fbx", binary_fbx(7400, false))] {
        let path = folder.join(name);
        let mut seed = 0x2545_F491u64;
        for step in 0..900usize {
            let mut broken = bytes.clone();
            for _ in 0..3 {
                seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
                let at = (seed >> 33) as usize % broken.len();
                match step % 3 {
                    0 => broken[at] = (seed >> 20) as u8,
                    // Цифра вместо цифры: файл остаётся правильным по виду, но числа в нём врут.
                    1 => {
                        if let Some(digit) = broken[at..].iter_mut().find(|b| b.is_ascii_digit()) {
                            *digit = b'0' + (seed >> 20) as u8 % 10;
                        }
                    }
                    _ => broken.truncate(at.max(1)),
                }
            }
            std::fs::write(&path, &broken).unwrap();
            let _ = open_model(&path);
        }
    }
    std::fs::remove_dir_all(&folder).unwrap();
}
