//! Слияние моделей: добавить к одной модели всё содержимое другой — одежду,
//! причёску, аксессуар. Номера во всех ссылках добавленной части сдвигаются
//! так, чтобы она осталась связана сама с собой, а одноимённые кости и морфы
//! по желанию срастаются с уже имеющимися.

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::path::{Component, Path, PathBuf};

use glam::Vec3;
use mmd_format::pmx::{Bone, BoneFlags, DisplayFrame, FrameItem, MorphOffsets, NONE, Pmx, Skinning, Toon};

use crate::frames;
use crate::ops::{material_ranges, skinning_bones};

/// Как добавлять модель.
#[derive(Clone, Debug, PartialEq)]
pub struct MergeOptions {
    /// Кость добавляемой модели с тем же именем, что у имеющейся, не
    /// добавляется: всё, что на ней держалось, переходит на имеющуюся. Так
    /// одежда, привязанная к стандартному скелету, садится на скелет модели.
    pub merge_bones: bool,
    /// Строки морфа с тем же именем и того же вида дописываются в имеющийся морф.
    pub merge_morphs: bool,
    /// Во сколько раз увеличить добавляемую модель.
    pub scale: f32,
    /// Куда сдвинуть добавляемую модель (после увеличения).
    pub offset: [f32; 3],
    /// Папки добавляемой и основной модели. Если заданы обе, пути текстур
    /// переписываются так, чтобы от основной модели вели к тем же файлам.
    pub source_dir: Option<PathBuf>,
    pub target_dir: Option<PathBuf>,
    /// Как в PMX Editor: рамки срастаются только по именам, и системные тоже, а с `merge_bones`
    /// в первую одноимённую уходит каждая кость общей модели, и безымянная.
    pub classic: bool,
}

impl Default for MergeOptions {
    fn default() -> Self {
        Self { merge_bones: true, merge_morphs: true, scale: 1.0, offset: [0.0; 3], source_dir: None, target_dir: None, classic: false }
    }
}

/// Что добавилось.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MergeReport {
    pub vertices: usize,
    pub triangles: usize,
    pub materials: usize,
    pub textures_added: usize,
    /// Текстуры, которые в основной модели уже были: добавленные материалы ссылаются на них.
    pub textures_shared: usize,
    pub bones_added: usize,
    pub bones_merged: usize,
    pub morphs_added: usize,
    pub morphs_merged: usize,
    pub frames_added: usize,
    pub bodies: usize,
    pub joints: usize,
    pub soft_bodies: usize,
    /// То, о чём человеку стоит знать.
    pub notes: Vec<String>,
}

impl fmt::Display for MergeReport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "вершин {}, граней {}, материалов {}", self.vertices, self.triangles, self.materials)?;
        write!(f, ", костей {}", self.bones_added)?;
        if self.bones_merged > 0 {
            write!(f, " (ещё {} срослось с имеющимися)", self.bones_merged)?;
        }
        write!(f, ", морфов {}", self.morphs_added)?;
        if self.morphs_merged > 0 {
            write!(f, " (ещё {} дописано в имеющиеся)", self.morphs_merged)?;
        }
        write!(f, ", тел {}, соединений {}", self.bodies, self.joints)
    }
}

/// Пустая модель, с которой можно начать: одна кость «センター» и две
/// системные рамки, без которых MMD модель не примет.
pub fn blank() -> Pmx {
    let mut pmx = Pmx::default();
    pmx.info.name = "Новая модель".to_owned();
    pmx.info.name_en = "New model".to_owned();
    pmx.bones.push(Bone {
        name: "センター".to_owned(),
        name_en: "center".to_owned(),
        flags: BoneFlags::ROTATABLE | BoneFlags::MOVABLE | BoneFlags::VISIBLE | BoneFlags::ENABLED,
        tail_offset: [0.0, 1.0, 0.0],
        ..Bone::default()
    });
    let frame =
        |name: &str, name_en: &str, items| DisplayFrame { name: name.to_owned(), name_en: name_en.to_owned(), special: true, items };
    pmx.display_frames = vec![frame(frames::ROOT_NAME, "Root", vec![FrameItem::Bone(0)]), frame(frames::EXP_NAME, "Exp", Vec::new())];
    pmx
}

/// Пустая модель, какой её получали плагины старого редактора: без имени и с одной центральной костью.
pub fn cleared() -> Pmx {
    let mut pmx = blank();
    pmx.info = Default::default();
    pmx.bones[0].tail_offset = [0.0; 3];
    pmx
}

/// Увеличить модель в `scale` раз и сдвинуть на `offset`: вершины, кости,
/// тела с их размерами, соединения с их линейными пределами, смещения в морфах.
pub fn transform(pmx: &mut Pmx, scale: f32, offset: [f32; 3]) {
    let scale = if scale.is_finite() && scale > 0.0 { scale } else { 1.0 };
    let offset = if offset.iter().all(|v| v.is_finite()) { offset } else { [0.0; 3] };
    if scale == 1.0 && offset == [0.0; 3] {
        return;
    }
    let point = |p: [f32; 3]| -> [f32; 3] { std::array::from_fn(|i| p[i] * scale + offset[i]) };
    let length = |v: [f32; 3]| v.map(|x| x * scale);
    for vertex in &mut pmx.vertices {
        vertex.position = point(vertex.position);
        if let Skinning::Sdef { c, r0, r1, .. } = &mut vertex.skinning {
            (*c, *r0, *r1) = (point(*c), point(*r0), point(*r1));
        }
    }
    for bone in &mut pmx.bones {
        bone.position = point(bone.position);
        bone.tail_offset = length(bone.tail_offset);
    }
    for body in &mut pmx.rigid_bodies {
        body.position = point(body.position);
        body.size = length(body.size);
    }
    for joint in &mut pmx.joints {
        joint.position = point(joint.position);
        joint.linear_lower = length(joint.linear_lower);
        joint.linear_upper = length(joint.linear_upper);
    }
    for morph in &mut pmx.morphs {
        match &mut morph.offsets {
            MorphOffsets::Vertex(rows) => rows.iter_mut().for_each(|row| row.offset = length(row.offset)),
            MorphOffsets::Bone(rows) => rows.iter_mut().for_each(|row| row.translation = length(row.translation)),
            _ => {}
        }
    }
}

/// Изменить размер модели, как это делал PMX Editor: точка C вершин SDEF встаёт на линию между
/// их костями. Без одной из костей линии нет, и точка меняется со всей моделью: PMX Editor
/// оставлял её на прежнем месте, хотя R0 и R1 увеличивал.
pub fn resize(pmx: &mut Pmx, scale: f32) {
    transform(pmx, scale, [0.0; 3]);
    let place = |bone: i32| usize::try_from(bone).ok().and_then(|i| pmx.bones.get(i)).map(|b| Vec3::from(b.position));
    for vertex in &mut pmx.vertices {
        let Skinning::Sdef { bones, c, .. } = &mut vertex.skinning else { continue };
        if let [Some(from), Some(to)] = bones.map(place) {
            let axis = (to - from).normalize_or_zero();
            *c = (axis * axis.dot(Vec3::from(vertex.position) - from) + from).into();
        }
    }
}

// ───────────────────────────── пути текстур ─────────────────────────────

fn same_name(a: &std::ffi::OsStr, b: &std::ffi::OsStr) -> bool {
    // В Windows регистр букв в путях не различается.
    if cfg!(windows) { a.eq_ignore_ascii_case(b) } else { a == b }
}

/// Убрать из пути «.» и «..», не обращаясь к диску.
fn tidy(path: &Path) -> Vec<Component<'_>> {
    let mut parts: Vec<Component<'_>> = Vec::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir if matches!(parts.last(), Some(Component::Normal(_))) => drop(parts.pop()),
            other => parts.push(other),
        }
    }
    parts
}

/// Переписать путь текстуры, заданный относительно папки `source_dir`, так,
/// чтобы от папки `target_dir` он вёл к тому же файлу. Если папки на разных
/// дисках, получается полный путь. Разделитель — обратная косая черта, как принято в PMX.
pub fn rebase_texture(texture: &str, source_dir: &Path, target_dir: &Path) -> String {
    if texture.is_empty() {
        return String::new();
    }
    let (from, to) = (tidy(source_dir), tidy(target_dir));
    if from.len() == to.len() && from.iter().zip(&to).all(|(a, b)| same_name(a.as_os_str(), b.as_os_str())) {
        return texture.to_owned();
    }
    let stated = PathBuf::from(texture.replace('\\', "/"));
    let full = if stated.is_absolute() { stated } else { source_dir.join(stated) };
    let full = tidy(&full);
    let shared = full.iter().zip(&to).take_while(|(a, b)| same_name(a.as_os_str(), b.as_os_str())).count();
    let text = |parts: &[Component<'_>]| parts.iter().map(|p| p.as_os_str().to_string_lossy().into_owned()).collect::<Vec<_>>();
    // Общего начала нет вовсе или оно обрывается на корне диска: относительным путём туда не дойти.
    let rooted = |parts: &[Component<'_>]| parts.first().is_some_and(|p| matches!(p, Component::Prefix(_) | Component::RootDir));
    let reachable = shared > 0 || (!rooted(&full) && !rooted(&to));
    if !reachable || to[shared..].iter().any(|p| !matches!(p, Component::Normal(_))) {
        let mut absolute = PathBuf::new();
        full.iter().for_each(|part| absolute.push(part.as_os_str()));
        return absolute.to_string_lossy().replace('/', "\\");
    }
    let mut steps: Vec<String> = vec!["..".to_owned(); to.len() - shared];
    steps.extend(text(&full[shared..]));
    steps.join("\\")
}

fn texture_key(path: &str) -> String {
    path.replace('\\', "/").to_lowercase()
}

// ───────────────────────────── слияние ─────────────────────────────

/// Номер объекта в общей модели по его номеру в добавляемой. Ссылка «нет»
/// остаётся ссылкой «нет»; ссылка на несуществующий объект тоже становится ею,
/// иначе она указала бы на случайный объект основной модели.
fn mapped(map: &[i32], index: i32) -> i32 {
    usize::try_from(index).ok().and_then(|i| map.get(i)).copied().unwrap_or(NONE)
}

fn shifted(count: usize, by: usize, index: i32) -> i32 {
    match usize::try_from(index) {
        Ok(i) if i < count => (i + by) as i32,
        _ => NONE,
    }
}

/// Добавить к `target` всё содержимое `source`.
pub fn append(target: &mut Pmx, source: &Pmx, options: &MergeOptions) -> MergeReport {
    let mut report = MergeReport::default();
    let mut source = source.clone();
    transform(&mut source, options.scale, options.offset);
    if source.required_version() > target.header.version {
        report.notes.push(format!(
            "Добавленная модель использует возможности PMX {:.1}: чтобы сохранить результат, смените версию модели на вкладке «Сведения»",
            source.required_version()
        ));
    }
    target.header.additional_uv_count = target.header.additional_uv_count.max(source.header.additional_uv_count);
    let (vertex_base, material_base, body_base) = (target.vertices.len(), target.materials.len(), target.rigid_bodies.len());

    // Текстуры: путь переписывается под папку основной модели; уже имеющаяся текстура не дублируется.
    let mut known: HashMap<String, i32> = target.textures.iter().enumerate().rev().map(|(i, t)| (texture_key(t), i as i32)).collect();
    let mut texture_map = Vec::with_capacity(source.textures.len());
    for texture in &source.textures {
        let path = match (&options.source_dir, &options.target_dir) {
            (Some(from), Some(to)) => rebase_texture(texture, from, to),
            _ => texture.clone(),
        };
        match known.get(&texture_key(&path)) {
            Some(&index) => {
                texture_map.push(index);
                report.textures_shared += 1;
            }
            None => {
                let index = target.textures.len() as i32;
                known.insert(texture_key(&path), index);
                target.textures.push(path);
                texture_map.push(index);
                report.textures_added += 1;
            }
        }
    }

    // Кости: сначала решается, куда попадёт каждая, затем добавляются новые с исправленными ссылками.
    let by_name: HashMap<&str, usize> =
        target.bones.iter().enumerate().rev().filter(|(_, b)| !b.name.is_empty()).map(|(i, b)| (b.name.as_str(), i)).collect();
    let mut next = target.bones.len();
    let mut is_new = Vec::with_capacity(source.bones.len());
    let bone_map: Vec<i32> = source
        .bones
        .iter()
        .map(|bone| match by_name.get(bone.name.as_str()).filter(|_| options.merge_bones && !options.classic) {
            Some(&existing) => {
                is_new.push(false);
                existing as i32
            }
            None => {
                is_new.push(true);
                next += 1;
                (next - 1) as i32
            }
        })
        .collect();
    for (bone, _) in source.bones.iter().zip(&is_new).filter(|(_, new)| **new) {
        let mut bone = bone.clone();
        bone.parent = mapped(&bone_map, bone.parent);
        bone.tail_bone = mapped(&bone_map, bone.tail_bone);
        bone.inherit_parent = mapped(&bone_map, bone.inherit_parent);
        bone.ik.target = mapped(&bone_map, bone.ik.target);
        bone.ik.links.iter_mut().for_each(|link| link.bone = mapped(&bone_map, link.bone));
        target.bones.push(bone);
    }
    report.bones_added = is_new.iter().filter(|new| **new).count();
    report.bones_merged = is_new.len() - report.bones_added;

    // Вершины и грани.
    for vertex in &source.vertices {
        let mut vertex = vertex.clone();
        skinning_bones(&mut vertex.skinning).iter_mut().for_each(|bone| *bone = mapped(&bone_map, *bone).max(0));
        target.vertices.push(vertex);
    }
    report.vertices = source.vertices.len();
    // Грани добавляемых материалов встают сразу за гранями имеющихся — перед
    // гранями, не принадлежащими ни одному материалу, если такие есть.
    let owned_end = material_ranges(target).last().map_or(0, |r| r.end);
    let ranges = material_ranges(&source);
    let mut added_faces = Vec::with_capacity(source.faces.len());
    for (material, range) in source.materials.iter().zip(&ranges) {
        let mut material = material.clone();
        material.texture = mapped(&texture_map, material.texture);
        material.sphere = mapped(&texture_map, material.sphere);
        if let Toon::Texture(index) = material.toon {
            material.toon = Toon::Texture(mapped(&texture_map, index));
        }
        material.index_count = range.len() as i32;
        added_faces.extend(source.faces[range.clone()].iter().map(|v| *v + vertex_base as u32));
        target.materials.push(material);
    }
    report.materials = source.materials.len();
    report.triangles = added_faces.len() / 3;
    target.faces.splice(owned_end..owned_end, added_faces);

    // Морфы: одноимённый морф того же вида принимает строки добавляемого.
    let existing: HashMap<(String, u8), usize> = target
        .morphs
        .iter()
        .enumerate()
        .rev()
        .filter(|(_, m)| !m.name.is_empty())
        .map(|(i, m)| ((m.name.clone(), m.offsets.kind_byte()), i))
        .collect();
    let mut next = target.morphs.len();
    let mut joins = Vec::with_capacity(source.morphs.len());
    let morph_map: Vec<i32> = source
        .morphs
        .iter()
        .map(|morph| match existing.get(&(morph.name.clone(), morph.offsets.kind_byte())).filter(|_| options.merge_morphs) {
            Some(&into) => {
                joins.push(Some(into));
                into as i32
            }
            None => {
                joins.push(None);
                next += 1;
                (next - 1) as i32
            }
        })
        .collect();
    for (morph, join) in source.morphs.iter().zip(&joins) {
        let mut offsets = morph.offsets.clone();
        match &mut offsets {
            MorphOffsets::Vertex(rows) => rows.iter_mut().for_each(|row| row.vertex += vertex_base as u32),
            MorphOffsets::Uv { offsets, .. } => offsets.iter_mut().for_each(|row| row.vertex += vertex_base as u32),
            MorphOffsets::Bone(rows) => rows.iter_mut().for_each(|row| row.bone = mapped(&bone_map, row.bone)),
            MorphOffsets::Material(rows) => {
                rows.iter_mut().for_each(|row| row.material = shifted(source.materials.len(), material_base, row.material))
            }
            MorphOffsets::Group(rows) | MorphOffsets::Flip(rows) => {
                rows.iter_mut().for_each(|row| row.morph = mapped(&morph_map, row.morph))
            }
            MorphOffsets::Impulse(rows) => {
                rows.iter_mut().for_each(|row| row.rigid_body = shifted(source.rigid_bodies.len(), body_base, row.rigid_body))
            }
        }
        match join {
            Some(into) => {
                match (&mut target.morphs[*into].offsets, offsets) {
                    (MorphOffsets::Vertex(rows), MorphOffsets::Vertex(more)) => rows.extend(more),
                    (MorphOffsets::Uv { offsets: rows, .. }, MorphOffsets::Uv { offsets: more, .. }) => rows.extend(more),
                    (MorphOffsets::Bone(rows), MorphOffsets::Bone(more)) => rows.extend(more),
                    (MorphOffsets::Material(rows), MorphOffsets::Material(more)) => rows.extend(more),
                    (MorphOffsets::Impulse(rows), MorphOffsets::Impulse(more)) => rows.extend(more),
                    (MorphOffsets::Group(rows), MorphOffsets::Group(more)) | (MorphOffsets::Flip(rows), MorphOffsets::Flip(more)) => {
                        rows.extend(more)
                    }
                    // Вид совпадает по построению.
                    _ => {}
                }
                report.morphs_merged += 1;
            }
            None => {
                target.morphs.push(mmd_format::pmx::Morph { offsets, ..morph.clone() });
                report.morphs_added += 1;
            }
        }
    }

    // Тела, соединения, мягкие тела.
    for body in &source.rigid_bodies {
        target.rigid_bodies.push(mmd_format::pmx::RigidBody { bone: mapped(&bone_map, body.bone), ..body.clone() });
    }
    for joint in &source.joints {
        let (count, mut joint) = (source.rigid_bodies.len(), joint.clone());
        (joint.body_a, joint.body_b) = (shifted(count, body_base, joint.body_a), shifted(count, body_base, joint.body_b));
        target.joints.push(joint);
    }
    for soft in &source.soft_bodies {
        let mut soft = soft.clone();
        soft.material = shifted(source.materials.len(), material_base, soft.material);
        for anchor in &mut soft.anchors {
            anchor.rigid_body = shifted(source.rigid_bodies.len(), body_base, anchor.rigid_body);
            anchor.vertex += vertex_base as u32;
        }
        soft.pins.iter_mut().for_each(|pin| *pin += vertex_base as u32);
        target.soft_bodies.push(soft);
    }
    (report.bodies, report.joints, report.soft_bodies) = (source.rigid_bodies.len(), source.joints.len(), source.soft_bodies.len());

    if options.classic {
        append_frames_by_name(target, &source, &bone_map, &morph_map, &mut report);
        if options.merge_bones {
            report.bones_merged = crate::ops::classic::merge_same_name_bones(target);
        }
    } else {
        append_frames(target, &source, &bone_map, &is_new, &morph_map, &mut report);
    }
    report
}

/// Та же запись рамки по номерам общей модели. `None` — она никуда не ведёт.
fn moved(item: &FrameItem, bone_map: &[i32], morph_map: &[i32]) -> Option<FrameItem> {
    let item = match *item {
        FrameItem::Bone(bone) => FrameItem::Bone(mapped(bone_map, bone)),
        FrameItem::Morph(morph) => FrameItem::Morph(mapped(morph_map, morph)),
    };
    (!matches!(item, FrameItem::Bone(NONE) | FrameItem::Morph(NONE))).then_some(item)
}

/// Перенести рамки, как PMX Editor: каждую — в первую с тем же именем, а если такой нет — в конец.
fn append_frames_by_name(target: &mut Pmx, source: &Pmx, bone_map: &[i32], morph_map: &[i32], report: &mut MergeReport) {
    // Рамки самой добавляемой модели между собой не срастаются.
    let own = target.display_frames.len();
    for frame in &source.display_frames {
        let items: Vec<FrameItem> = frame.items.iter().filter_map(|item| moved(item, bone_map, morph_map)).collect();
        if let Some(same) = target.display_frames[..own].iter_mut().find(|f| f.name == frame.name) {
            same.items.extend(items);
        } else {
            // Системных рамок две: третья с чужим именем испортила бы файл.
            let special = frame.special && [frames::ROOT_NAME, frames::EXP_NAME].contains(&frame.name.as_str());
            target.display_frames.push(DisplayFrame { special, items, ..frame.clone() });
            report.frames_added += 1;
        }
    }
}

/// Перенести рамки. Обычная рамка срастается с одноимённой или добавляется.
/// Системные рамки не добавляются: их морфы уходят в «表情» основной модели,
/// а новые кости — в обычную рамку с именем добавленной модели (в «Root» MMD
/// ждёт одну кость).
fn append_frames(target: &mut Pmx, source: &Pmx, bone_map: &[i32], is_new: &[bool], morph_map: &[i32], report: &mut MergeReport) {
    let convert = |item: &FrameItem| moved(item, bone_map, morph_map);
    let extend = |target: &mut Pmx, at: usize, items: Vec<FrameItem>| {
        let mut seen: HashSet<FrameItem> = target.display_frames[at].items.iter().copied().collect();
        target.display_frames[at].items.extend(items.into_iter().filter(|item| seen.insert(*item)));
    };

    let (mut loose_bones, mut loose_morphs) = (Vec::new(), Vec::new());
    for frame in &source.display_frames {
        if frame.special {
            for item in &frame.items {
                match *item {
                    // Кость, сросшаяся с имеющейся, уже стоит в рамках основной модели.
                    FrameItem::Bone(bone) if usize::try_from(bone).ok().and_then(|b| is_new.get(b)).copied().unwrap_or(false) => {
                        loose_bones.extend(convert(item))
                    }
                    FrameItem::Bone(_) => {}
                    FrameItem::Morph(_) => loose_morphs.extend(convert(item)),
                }
            }
            continue;
        }
        let items: Vec<FrameItem> = frame.items.iter().filter_map(convert).collect();
        match target.display_frames.iter().position(|f| !f.special && f.name == frame.name) {
            Some(at) => extend(target, at, items),
            None => {
                target.display_frames.push(DisplayFrame { items: Vec::new(), ..frame.clone() });
                let at = target.display_frames.len() - 1;
                extend(target, at, items);
                report.frames_added += 1;
            }
        }
    }

    if !loose_morphs.is_empty() {
        let at = match target.display_frames.iter().position(|f| f.special && f.name == frames::EXP_NAME) {
            Some(at) => at,
            None => {
                let at = target.display_frames.len().min(1);
                target.display_frames.insert(
                    at,
                    DisplayFrame { name: frames::EXP_NAME.to_owned(), name_en: "Exp".to_owned(), special: true, items: Vec::new() },
                );
                at
            }
        };
        extend(target, at, loose_morphs);
    }
    if !loose_bones.is_empty() {
        let name = if source.info.name.is_empty() { "追加".to_owned() } else { source.info.name.clone() };
        let at = match target.display_frames.iter().position(|f| !f.special && f.name == name) {
            Some(at) => at,
            None => {
                target.display_frames.push(DisplayFrame { name, name_en: source.info.name_en.clone(), special: false, items: Vec::new() });
                report.frames_added += 1;
                target.display_frames.len() - 1
            }
        };
        extend(target, at, loose_bones);
    }
}
