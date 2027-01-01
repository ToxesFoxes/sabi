//! Слияние моделей: добавленная часть остаётся связана сама с собой,
//! одноимённые кости и морфы срастаются, пути текстур ведут к тем же файлам.

use std::fs;
use std::path::{Path, PathBuf};

use mmd_format::pmx::*;
use pmx_doc::merge::{self, MergeOptions};

fn errors(pmx: &Pmx) -> Vec<Issue> {
    check(pmx).into_iter().filter(|i| i.severity == Severity::Error).collect()
}

fn bone(name: &str, parent: i32) -> Bone {
    Bone { name: name.into(), parent, ..Bone::default() }
}

fn morph(name: &str, offsets: MorphOffsets) -> Morph {
    Morph { name: name.into(), name_en: String::new(), panel: MorphPanel::Other, offsets }
}

fn frame(name: &str, special: bool, items: Vec<FrameItem>) -> DisplayFrame {
    DisplayFrame { name: name.into(), name_en: String::new(), special, items }
}

fn triangle(bones: [i32; 3]) -> Vec<Vertex> {
    bones
        .iter()
        .enumerate()
        .map(|(i, &bone)| Vertex { position: [i as f32, 0.0, 0.0], skinning: Skinning::Bdef1 { bone }, ..Vertex::default() })
        .collect()
}

/// Тело модели: треугольник, материал с текстурой, две кости, морф «あ».
fn body() -> Pmx {
    let mut pmx = Pmx::default();
    pmx.info.name = "Тело".into();
    pmx.vertices = triangle([0, 1, 1]);
    pmx.faces = vec![0, 1, 2];
    pmx.textures = vec!["tex\\body.png".into()];
    pmx.materials = vec![Material { name: "тело".into(), texture: 0, index_count: 3, ..Material::default() }];
    pmx.bones = vec![bone("センター", NONE), bone("頭", 0)];
    pmx.morphs = vec![morph("あ", MorphOffsets::Vertex(vec![VertexOffset { vertex: 0, offset: [0.0, 1.0, 0.0] }]))];
    pmx.display_frames = vec![
        frame("Root", true, vec![FrameItem::Bone(0)]),
        frame("表情", true, vec![FrameItem::Morph(0)]),
        frame("体", false, vec![FrameItem::Bone(1)]),
    ];
    pmx.rigid_bodies = vec![RigidBody { name: "голова".into(), bone: 1, ..RigidBody::default() }];
    pmx
}

/// Лента: свой треугольник на костях «頭» и «リボン», свои материал, морфы, тела и соединение.
fn ribbon() -> Pmx {
    let mut pmx = Pmx::default();
    pmx.info.name = "Лента".into();
    pmx.vertices = triangle([1, 2, 2]);
    pmx.faces = vec![0, 1, 2];
    pmx.textures = vec!["tex/BODY.png".into(), "ribbon.png".into()];
    pmx.materials =
        vec![Material { name: "лента".into(), texture: 1, sphere: 0, toon: Toon::Texture(0), index_count: 3, ..Material::default() }];
    pmx.bones = vec![bone("センター", NONE), bone("頭", 0), Bone { tail_bone: 1, ..bone("リボン", 1) }];
    pmx.bones[2].ik.links = vec![IkLink { bone: 1, limit: None }];
    let neutral = pmx_doc::morphs::neutral_material(MaterialOp::Add);
    pmx.morphs = vec![
        morph("あ", MorphOffsets::Vertex(vec![VertexOffset { vertex: 1, offset: [0.0, 2.0, 0.0] }])),
        morph("лента", MorphOffsets::Group(vec![GroupOffset { morph: 0, ratio: 1.0 }, GroupOffset { morph: 9, ratio: 1.0 }])),
        morph("поворот", MorphOffsets::Bone(vec![BoneOffset { bone: 2, translation: [0.0; 3], rotation: [0.0, 0.0, 0.0, 1.0] }])),
        morph("цвет", MorphOffsets::Material(vec![MaterialOffset { material: 0, ..neutral }, MaterialOffset { material: -1, ..neutral }])),
    ];
    pmx.display_frames = vec![
        frame("Root", true, vec![FrameItem::Bone(0)]),
        frame("表情", true, vec![FrameItem::Morph(0), FrameItem::Morph(1)]),
        frame("体", false, vec![FrameItem::Bone(1), FrameItem::Bone(2)]),
        frame("髪", false, vec![FrameItem::Bone(2)]),
    ];
    pmx.rigid_bodies = vec![
        RigidBody { name: "лента".into(), bone: 2, ..RigidBody::default() },
        RigidBody { name: "узел".into(), bone: 1, ..RigidBody::default() },
    ];
    pmx.joints = vec![Joint { name: "привязь".into(), body_a: 1, body_b: 0, ..Joint::default() }];
    pmx
}

#[test]
fn the_added_model_stays_wired_to_itself_and_grows_onto_the_same_bones() {
    let mut pmx = body();
    let report = merge::append(&mut pmx, &ribbon(), &MergeOptions::default());

    // Кости «センター» и «頭» срослись с имеющимися, добавилась только «リボン».
    assert_eq!(pmx.bones.iter().map(|b| b.name.as_str()).collect::<Vec<_>>(), ["センター", "頭", "リボン"]);
    assert_eq!((report.bones_added, report.bones_merged), (1, 2));
    assert_eq!((pmx.bones[2].parent, pmx.bones[2].tail_bone, pmx.bones[2].ik.links[0].bone), (1, 1, 1));
    // Вершины ленты держатся на тех же по имени костях, грани — на своих вершинах.
    assert_eq!(pmx.vertices.iter().map(|v| v.skinning).collect::<Vec<_>>()[3..], [1, 2, 2].map(|bone| Skinning::Bdef1 { bone }));
    assert_eq!(pmx.faces, [0, 1, 2, 3, 4, 5]);
    assert_eq!(pmx.materials.iter().map(|m| m.index_count).collect::<Vec<_>>(), [3, 3]);

    // Текстура, которая уже была (пусть и записана иначе), не дублируется.
    assert_eq!(pmx.textures, ["tex\\body.png", "ribbon.png"]);
    assert_eq!((report.textures_added, report.textures_shared), (1, 1));
    let cloth = &pmx.materials[1];
    assert_eq!((cloth.texture, cloth.sphere, cloth.toon), (1, 0, Toon::Texture(0)));

    // Одноимённый морф принял строку ленты; остальные добавились со своими ссылками.
    assert_eq!((report.morphs_added, report.morphs_merged), (3, 1));
    let rows = |index: usize| pmx.morphs[index].offsets.clone();
    assert_eq!(
        rows(0),
        MorphOffsets::Vertex(vec![
            VertexOffset { vertex: 0, offset: [0.0, 1.0, 0.0] },
            VertexOffset { vertex: 4, offset: [0.0, 2.0, 0.0] }
        ])
    );
    // Ссылка на несуществующий морф стала ссылкой «нет», а не указала на чужой морф.
    assert_eq!(rows(1), MorphOffsets::Group(vec![GroupOffset { morph: 0, ratio: 1.0 }, GroupOffset { morph: -1, ratio: 1.0 }]));
    assert!(matches!(rows(2), MorphOffsets::Bone(rows) if rows[0].bone == 2));
    assert!(matches!(rows(3), MorphOffsets::Material(rows) if rows[0].material == 1 && rows[1].material == -1));

    // Рамки: системные не дублируются, одноимённая обычная принимает новое, новая добавляется.
    let frames: Vec<(&str, Vec<FrameItem>)> = pmx.display_frames.iter().map(|f| (f.name.as_str(), f.items.clone())).collect();
    assert_eq!(frames[0], ("Root", vec![FrameItem::Bone(0)]));
    assert_eq!(frames[1], ("表情", vec![FrameItem::Morph(0), FrameItem::Morph(1)]));
    assert_eq!(frames[2], ("体", vec![FrameItem::Bone(1), FrameItem::Bone(2)]));
    assert_eq!(frames[3], ("髪", vec![FrameItem::Bone(2)]));
    assert_eq!((frames.len(), report.frames_added), (4, 1));

    // Тела и соединение ленты.
    assert_eq!(pmx.rigid_bodies.iter().map(|b| b.bone).collect::<Vec<_>>(), [1, 2, 1]);
    assert_eq!((pmx.joints[0].body_a, pmx.joints[0].body_b), (2, 1));
    assert_eq!((report.vertices, report.triangles, report.materials, report.bodies, report.joints), (3, 1, 1, 2, 1));
    // Единственная ошибка — та самая ссылка в никуда, которая была в добавленной модели.
    assert!(errors(&pmx).iter().all(|e| e.code == "morph.ref_out_of_range") && errors(&pmx).len() <= 1, "{:?}", errors(&pmx));
    assert!(report.to_string().contains("костей 1 (ещё 2 срослось с имеющимися)"), "{report}");
    // Результат записывается и читается.
    assert_eq!(Pmx::from_bytes(&pmx.to_bytes().unwrap()).unwrap().bones.len(), 3);
}

#[test]
fn without_merging_everything_is_added_side_by_side() {
    let mut pmx = body();
    let options = MergeOptions { merge_bones: false, merge_morphs: false, ..MergeOptions::default() };
    let report = merge::append(&mut pmx, &ribbon(), &options);
    assert_eq!(pmx.bones.iter().map(|b| b.name.as_str()).collect::<Vec<_>>(), ["センター", "頭", "センター", "頭", "リボン"]);
    assert_eq!((report.bones_added, report.bones_merged, report.morphs_added, report.morphs_merged), (3, 0, 4, 0));
    assert_eq!(pmx.bones[4].parent, 3);
    assert_eq!(pmx.vertices[3].skinning, Skinning::Bdef1 { bone: 3 });
    // Корневая кость добавленной модели не лезет в «Root»: ей заведена рамка с именем модели.
    assert_eq!(pmx.display_frames[0].items, vec![FrameItem::Bone(0)]);
    let own = pmx.display_frames.iter().find(|f| f.name == "Лента").expect("рамка добавленной модели");
    assert_eq!(own.items, vec![FrameItem::Bone(2)]);
    assert_eq!(pmx.display_frames[1].items, vec![FrameItem::Morph(0), FrameItem::Morph(1), FrameItem::Morph(2)]);
    // Единственная ошибка — та самая ссылка в никуда, которая была в добавленной модели.
    assert!(errors(&pmx).iter().all(|e| e.code == "morph.ref_out_of_range") && errors(&pmx).len() <= 1, "{:?}", errors(&pmx));
}

/// Как в PMX Editor: системные рамки срастаются по именам, а кости — по всей общей модели.
#[test]
fn the_classic_way_joins_frames_and_bones_by_names_alone() {
    let classic = |merge_bones| MergeOptions { merge_bones, merge_morphs: false, classic: true, ..MergeOptions::default() };
    let mut pmx = body();
    let report = merge::append(&mut pmx, &ribbon(), &classic(false));
    let names = |p: &Pmx| p.display_frames.iter().map(|f| f.name.clone()).collect::<Vec<_>>();
    assert_eq!(names(&pmx), ["Root", "表情", "体", "髪"]);
    assert_eq!(pmx.display_frames[0].items, [FrameItem::Bone(0), FrameItem::Bone(2)]);
    assert_eq!(pmx.display_frames[1].items, [0, 1, 2].map(FrameItem::Morph));
    assert_eq!((pmx.bones.len(), report.frames_added), (5, 1));

    // Повторы были и в открытой модели: они сливаются тоже, а безымянные кости остаются врозь.
    let mut pmx = body();
    pmx.bones.extend([bone("", 0), bone("頭", 0), bone("", 1)]);
    pmx.vertices[2].skinning = Skinning::Bdef1 { bone: 3 };
    let report = merge::append(&mut pmx, &ribbon(), &classic(true));
    assert_eq!(pmx.bones.iter().map(|b| b.name.as_str()).collect::<Vec<_>>(), ["センター", "頭", "", "", "リボン"]);
    assert_eq!((report.bones_merged, pmx.bones[4].parent), (3, 1));
    assert_eq!([2, 3, 4].map(|v| pmx.vertices[v].skinning), [1, 1, 4].map(|bone| Skinning::Bdef1 { bone }));
    assert_eq!(pmx.display_frames[0].items, [FrameItem::Bone(0)]);

    // Системной рамки в модели не было: она появляется, но чужая системная остаётся обычной.
    let (mut pmx, mut other) = (body(), ribbon());
    pmx.display_frames.clear();
    other.display_frames[1].name = "своя".into();
    merge::append(&mut pmx, &other, &classic(false));
    assert_eq!(pmx.display_frames.iter().map(|f| f.special).collect::<Vec<_>>(), [true, false, false, false]);
}

#[test]
fn frames_can_be_joined_by_name_alone() {
    let mut pmx = body();
    let source = ribbon();
    let before = pmx.display_frames.clone();
    let options = MergeOptions { merge_bones: false, merge_morphs: false, classic: true, ..MergeOptions::default() };
    let report = merge::append(&mut pmx, &source, &options);
    // Корневая кость добавленной модели встаёт в общий «Root», рамки с именем модели нет.
    assert_eq!(pmx.display_frames[0].items, [FrameItem::Bone(0), FrameItem::Bone(2)]);
    assert!(pmx.display_frames.iter().all(|f| f.name != "Лента"));
    let new = source.display_frames.iter().filter(|f| before.iter().all(|have| have.name != f.name)).count();
    assert_eq!((pmx.display_frames.len(), report.frames_added), (before.len() + new, new));
}

#[test]
fn the_added_model_can_be_scaled_and_moved() {
    let mut source = ribbon();
    source.vertices[1].position = [1.0, 2.0, 3.0];
    source.bones[2].position = [0.0, 5.0, 0.0];
    source.bones[2].tail_offset = [0.0, 1.0, 0.0];
    source.rigid_bodies[0].position = [0.0, 5.0, 0.0];
    source.rigid_bodies[0].size = [1.0, 2.0, 3.0];
    source.joints[0].linear_upper = [0.5, 0.0, 0.0];
    let mut pmx = body();
    let options = MergeOptions { scale: 2.0, offset: [10.0, 0.0, 0.0], merge_morphs: false, ..MergeOptions::default() };
    merge::append(&mut pmx, &source, &options);
    assert_eq!(pmx.vertices[4].position, [12.0, 4.0, 6.0]);
    assert_eq!((pmx.bones[2].position, pmx.bones[2].tail_offset), ([10.0, 10.0, 0.0], [0.0, 2.0, 0.0]));
    assert_eq!((pmx.rigid_bodies[1].position, pmx.rigid_bodies[1].size), ([10.0, 10.0, 0.0], [2.0, 4.0, 6.0]));
    assert_eq!(pmx.joints[0].linear_upper, [1.0, 0.0, 0.0]);
    assert!(
        matches!(&pmx.morphs[1].offsets, MorphOffsets::Vertex(rows) if rows[0].offset == [0.0, 4.0, 0.0]),
        "смещение в морфе растёт вместе с моделью"
    );
    assert_eq!(pmx.vertices[0].position, [0.0, 0.0, 0.0], "основная модель не тронута");
    // Бессмысленный масштаб считается единицей.
    let mut same = body();
    merge::append(&mut same, &ribbon(), &MergeOptions { scale: f32::NAN, ..MergeOptions::default() });
    assert_eq!(same.vertices[4].position, ribbon().vertices[1].position);
}

#[test]
fn texture_paths_are_rewritten_to_reach_the_same_files() {
    let rebase = |texture: &str, from: &str, to: &str| merge::rebase_texture(texture, Path::new(from), Path::new(to));
    assert_eq!(rebase("tex\\a.png", "models/hair", "models/hair"), "tex\\a.png", "в той же папке путь не меняется");
    assert_eq!(rebase("tex\\a.png", "models/hair", "models/body"), "..\\hair\\tex\\a.png");
    assert_eq!(rebase("tex/a.png", "models/body/parts/hair", "models/body"), "parts\\hair\\tex\\a.png");
    assert_eq!(rebase("..\\shared\\t.png", "models/hair", "models/body"), "..\\shared\\t.png");
    assert_eq!(rebase("a.png", "models/./hair/../hair", "models/hair"), "a.png");
    assert_eq!(rebase("", "models/hair", "models/body"), "");
    #[cfg(windows)]
    {
        assert_eq!(
            rebase("tex\\a.png", "C:\\Models\\hair", "c:\\models\\body"),
            "..\\hair\\tex\\a.png",
            "регистр букв в путях Windows не важен"
        );
        assert_eq!(rebase("tex\\a.png", "D:\\x", "C:\\y"), "D:\\x\\tex\\a.png", "с другого диска — только полным путём");
        assert_eq!(rebase("C:\\common\\t.png", "D:\\x", "C:\\models\\body"), "..\\..\\common\\t.png");
    }

    // При слиянии пути переписываются, а совпавшие после этого текстуры не дублируются.
    let mut pmx = body();
    let options =
        MergeOptions { source_dir: Some("models/ribbon".into()), target_dir: Some("models/body".into()), ..MergeOptions::default() };
    let report = merge::append(&mut pmx, &ribbon(), &options);
    assert_eq!(pmx.textures, ["tex\\body.png", "..\\ribbon\\tex\\BODY.png", "..\\ribbon\\ribbon.png"]);
    assert_eq!((report.textures_added, report.textures_shared), (2, 0));
}

#[test]
fn a_blank_model_is_a_valid_starting_point() {
    let pmx = merge::blank();
    assert!(check(&pmx).iter().all(|issue| issue.severity < Severity::Warning), "{:?}", check(&pmx));
    assert_eq!(Pmx::from_bytes(&pmx.to_bytes().unwrap()).unwrap(), pmx);
    // К пустой модели добавляется настоящая: её кость «センター» срастается с имеющейся.
    let mut built = merge::blank();
    let report = merge::append(&mut built, &body(), &MergeOptions::default());
    assert_eq!((report.bones_added, report.bones_merged), (1, 1));
    assert!(errors(&built).is_empty());
}

fn real_models() -> Vec<(PathBuf, Pmx)> {
    fn collect(dir: &Path, out: &mut Vec<PathBuf>) {
        let Ok(entries) = fs::read_dir(dir) else { return };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                collect(&path, out);
            } else if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("pmx")) {
                out.push(path);
            }
        }
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let mut paths = Vec::new();
    collect(&root.join("моделька"), &mut paths);
    paths.sort();
    paths.into_iter().filter_map(|path| Pmx::load(&path).ok().map(|pmx| (path, pmx))).collect()
}

/// Куда ведёт путь текстуры из папки модели: без «.», «..» и различий в регистре и разделителях.
fn resolved(dir: &Path, texture: &str) -> String {
    let stated = PathBuf::from(texture.replace('\\', "/"));
    let full = if stated.is_absolute() { stated } else { dir.join(stated) };
    let mut parts: Vec<String> = Vec::new();
    for part in full.to_string_lossy().replace('\\', "/").split('/') {
        match part {
            "" | "." => {}
            ".." if parts.last().is_some_and(|p| p != "..") => drop(parts.pop()),
            other => parts.push(other.to_lowercase()),
        }
    }
    parts.join("/")
}

#[test]
fn real_models_merge_into_each_other() {
    let models = real_models();
    for pair in models.windows(2) {
        let ((base_path, base), (extra_path, extra)) = (&pair[0], &pair[1]);
        let name = format!("{} + {}", base_path.file_name().unwrap().to_string_lossy(), extra_path.file_name().unwrap().to_string_lossy());
        let (base_dir, extra_dir) = (base_path.parent().unwrap(), extra_path.parent().unwrap());
        for merge_same in [true, false] {
            let options = MergeOptions {
                merge_bones: merge_same,
                merge_morphs: merge_same,
                source_dir: Some(extra_dir.to_owned()),
                target_dir: Some(base_dir.to_owned()),
                ..MergeOptions::default()
            };
            let mut pmx = base.clone();
            let report = merge::append(&mut pmx, extra, &options);

            assert_eq!(pmx.vertices.len(), base.vertices.len() + extra.vertices.len(), "{name}");
            assert_eq!(pmx.bones.len(), base.bones.len() + report.bones_added, "{name}");
            assert_eq!(report.bones_added + report.bones_merged, extra.bones.len(), "{name}");
            assert_eq!(pmx.morphs.len(), base.morphs.len() + report.morphs_added, "{name}");
            let counted: usize = pmx.materials.iter().map(|m| m.index_count.max(0) as usize).sum();
            assert_eq!(counted, pmx.faces.len(), "{name}: счётчики граней материалов разошлись со списком");
            assert!(errors(&pmx).len() <= errors(base).len() + errors(extra).len(), "{name}: слияние добавило ошибок: {:?}", errors(&pmx));

            // Каждая добавленная вершина стоит на прежнем месте и держится на костях с теми же именами.
            let bone_name = |model: &Pmx, bone: i32| usize::try_from(bone).ok().and_then(|b| model.bones.get(b)).map(|b| b.name.clone());
            for index in (0..extra.vertices.len()).step_by(211) {
                let (was, now) = (&extra.vertices[index], &pmx.vertices[base.vertices.len() + index]);
                assert_eq!(was.position, now.position, "{name}: вершина {index}");
                let (was_bones, _, count) = was.skinning.influences();
                let (now_bones, _, _) = now.skinning.influences();
                for slot in 0..count {
                    let expected = bone_name(extra, was_bones[slot]).or_else(|| bone_name(&pmx, 0));
                    assert_eq!(bone_name(&pmx, now_bones[slot]), expected, "{name}: вершина {index}, кость в ячейке {slot}");
                }
            }
            // Каждый добавленный материал смотрит на тот же файл текстуры, что и раньше.
            for (index, was) in extra.materials.iter().enumerate() {
                let now = &pmx.materials[base.materials.len() + index];
                let file = |model: &Pmx, dir: &Path, texture: i32| {
                    usize::try_from(texture).ok().and_then(|t| model.textures.get(t)).map(|t| resolved(dir, t))
                };
                assert_eq!(file(&pmx, base_dir, now.texture), file(extra, extra_dir, was.texture), "{name}: текстура материала {index}");
                assert_eq!(file(&pmx, base_dir, now.sphere), file(extra, extra_dir, was.sphere), "{name}: сфера материала {index}");
            }
            // Результат записывается и читается таким же.
            let bytes = pmx.to_bytes().unwrap_or_else(|e| panic!("{name}: не записалась: {e}"));
            assert_eq!(Pmx::from_bytes(&bytes).unwrap().vertices.len(), pmx.vertices.len(), "{name}");
            if merge_same {
                eprintln!(
                    "{name}: {report}; текстур новых {}, общих {}; рамок новых {}",
                    report.textures_added, report.textures_shared, report.frames_added
                );
            }
        }
    }
}

/// С новым размером точка C встаёт на линию между костями; без одной из костей она растёт со всей моделью.
#[test]
fn a_new_size_puts_the_sdef_centre_on_the_line_between_the_bones() {
    let sdef = |bones| Skinning::Sdef { bones, weight: 0.5, c: [7.0, 1.0, 1.0], r0: [1.0, 0.0, 0.0], r1: [3.0, 0.0, 0.0] };
    let mut pmx = Pmx {
        bones: [[0.0; 3], [0.0, 4.0, 0.0], [0.0, 4.0, 0.0]].map(|position| Bone { position, ..Bone::default() }).to_vec(),
        ..Pmx::default()
    };
    for bones in [[0, 1], [1, 2], [0, 9]] {
        pmx.vertices.push(Vertex { position: [1.0, 3.0, 0.0], skinning: sdef(bones), ..Vertex::default() });
    }
    let points = |pmx: &Pmx| {
        let point = |v: &Vertex| if let Skinning::Sdef { c, r0, .. } = v.skinning { (c, r0) } else { panic!("SDEF") };
        pmx.vertices.iter().map(point).collect::<Vec<_>>()
    };
    let mut same = pmx.clone();
    merge::resize(&mut pmx, 2.0);
    let r0 = [2.0, 0.0, 0.0];
    assert_eq!(points(&pmx), [([0.0, 6.0, 0.0], r0), ([0.0, 8.0, 0.0], r0), ([14.0, 2.0, 2.0], r0)]);
    // И с размером 1 тоже.
    merge::resize(&mut same, 1.0);
    assert_eq!(points(&same)[0].0, [0.0, 3.0, 0.0]);
}
