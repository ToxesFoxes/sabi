//! Перевод PMD в PMX. Правила взяты из поведения PMX Editor, чтобы модель,
//! открытая здесь, получалась такой же, как при открытии там.

use std::collections::HashMap;

use super::{Pmd, PmdBone, PmdMaterial};
use crate::pmx::*;

/// Ограничение колена для IK: сгибается только назад.
const KNEE_NAMES: [&str; 2] = ["左ひざ", "右ひざ"];
const KNEE_LIMIT: IkLimit = IkLimit { lower: [-std::f32::consts::PI, 0.0, 0.0], upper: [-0.5 * std::f32::consts::PI / 180.0, 0.0, 0.0] };

/// Виды костей PMD.
pub mod kind {
    pub const ROTATE_MOVE: u8 = 1;
    pub const IK: u8 = 2;
    pub const INHERIT_ROTATION: u8 = 5;
    pub const IK_TARGET: u8 = 6;
    pub const HIDDEN: u8 = 7;
    pub const TWIST: u8 = 8;
    pub const INHERIT_RATIO: u8 = 9;
}

/// Имя стандартной toon-текстуры MMD с данным номером (0..=9).
fn standard_toon(index: usize) -> String {
    format!("toon{:02}.bmp", index + 1)
}

/// Таблица текстур PMX, собираемая по мере надобности: в PMD её нет,
/// материалы хранят имена файлов.
#[derive(Default)]
pub(super) struct Textures {
    pub(super) paths: Vec<String>,
    index: HashMap<String, i32>,
}

impl Textures {
    fn get(&mut self, path: &str) -> i32 {
        if path.is_empty() {
            return NONE;
        }
        if let Some(&i) = self.index.get(path) {
            return i;
        }
        let i = self.paths.len() as i32;
        self.paths.push(path.to_owned());
        self.index.insert(path.to_owned(), i);
        i
    }
}

/// Строки комментария в PMD разделены одним `\n`, в PMX — `\r\n`.
fn comment(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\n', "\r\n")
}

fn bone_ref(index: u16, count: usize) -> i32 {
    if (index as usize) < count { index as i32 } else { NONE }
}

/// Картинка, сфера и её вид.
type Maps = (String, String, SphereMode);

fn maps(m: &PmdMaterial) -> Maps {
    // В одном поле PMD лежит и текстура, и сфера: «текстура*сфера».
    let (mut texture, mut sphere, mut sphere_mode) = (String::new(), String::new(), SphereMode::None);
    for part in m.texture.text().split('*') {
        let lower = part.to_lowercase();
        if lower.ends_with(".sph") {
            (sphere, sphere_mode) = (part.to_owned(), SphereMode::Multiply);
        } else if lower.ends_with(".spa") {
            (sphere, sphere_mode) = (part.to_owned(), SphereMode::Add);
        } else {
            texture = part.to_owned();
        }
    }
    (texture, sphere, sphere_mode)
}

pub(super) fn material(m: &PmdMaterial, (texture, sphere, sphere_mode): Maps, toons: &[String], textures: &mut Textures) -> Material {
    let mut flags = MaterialFlags::empty();
    flags.set(MaterialFlags::EDGE, m.edge != 0);
    flags.set(MaterialFlags::GROUND_SHADOW, m.edge != 0);
    // Прозрачность ровно 0.98 в MMD означает «без собственной тени».
    flags.set(MaterialFlags::CAST_SHADOW, m.alpha != 0.98);
    flags.set(MaterialFlags::RECEIVE_SHADOW, m.alpha != 0.98);
    flags.set(MaterialFlags::DOUBLE_SIDED, m.alpha < 1.0);

    // Порядок важен: таблица текстур заполняется так же, как у PMX Editor, —
    // текстура, сфера, затем toon.
    let (texture, sphere) = (textures.get(&texture), textures.get(&sphere));
    let toon = match toons.get(m.toon as usize) {
        None => Toon::Texture(NONE),
        Some(name) => match (0..10).find(|&i| name.eq_ignore_ascii_case(&standard_toon(i))) {
            Some(i) => Toon::Shared(i as u8),
            None => Toon::Texture(textures.get(name)),
        },
    };

    Material {
        diffuse: [m.diffuse[0], m.diffuse[1], m.diffuse[2], m.alpha],
        specular: m.specular,
        specular_power: m.specular_power,
        ambient: m.ambient,
        flags,
        edge_color: [0.0, 0.0, 0.0, 1.0],
        edge_size: 1.0,
        texture,
        sphere,
        sphere_mode,
        toon,
        index_count: m.index_count as i32,
        ..Material::default()
    }
}

fn bone(pmd: &Pmd, index: usize, has_ik_entry: bool) -> Bone {
    let b: &PmdBone = &pmd.bones[index];
    let count = pmd.bones.len();
    let mut flags = BoneFlags::TAIL_IS_BONE | BoneFlags::ROTATABLE | BoneFlags::VISIBLE | BoneFlags::ENABLED;
    let mut out = Bone {
        name: b.name.text(),
        name_en: pmd
            .extensions
            .as_ref()
            .and_then(|e| e.english.as_ref())
            .and_then(|e| e.bone_names.get(index))
            .map(|n| n.text())
            .unwrap_or_default(),
        position: b.position,
        parent: bone_ref(b.parent, count),
        // Ноль в PMD означает «хвоста нет», а не «хвост указывает на первую кость».
        tail_bone: if b.tail == 0 { NONE } else { bone_ref(b.tail, count) },
        ..Bone::default()
    };
    let mut is_ik = has_ik_entry;
    match b.kind {
        kind::ROTATE_MOVE => flags.set(BoneFlags::MOVABLE, true),
        kind::IK => is_ik = true,
        kind::INHERIT_ROTATION => {
            flags.set(BoneFlags::INHERIT_ROTATION, true);
            out.inherit_parent = bone_ref(b.ik_parent, count);
            out.inherit_ratio = 1.0;
            out.layer = 2;
        }
        kind::IK_TARGET | kind::HIDDEN => flags.set(BoneFlags::VISIBLE, false),
        kind::TWIST => {
            // Ось скручивания — направление на кость хвоста.
            flags.set(BoneFlags::FIXED_AXIS, true);
            // Номер этой кости остаётся: хвост выключен, но по нему кость пишется обратно в PMD и видна в CSV.
            flags.set(BoneFlags::TAIL_IS_BONE, false);
            let target = pmd.bones.get(b.tail as usize).unwrap_or(&pmd.bones[0]).position;
            let axis = [target[0] - b.position[0], target[1] - b.position[1], target[2] - b.position[2]];
            let length = axis.iter().map(|v| v * v).sum::<f32>().sqrt();
            out.fixed_axis = if length > 0.0 { axis.map(|v| v / length) } else { [0.0; 3] };
        }
        kind::INHERIT_RATIO => {
            // В этом виде поле хвоста хранит источник, а поле IK — коэффициент в процентах.
            flags.set(BoneFlags::INHERIT_ROTATION, true);
            flags.set(BoneFlags::TAIL_IS_BONE, false);
            flags.set(BoneFlags::VISIBLE, false);
            out.inherit_parent = bone_ref(b.tail, count);
            // Доля со знаком: у PMX Editor это 16-битное число со знаком.
            out.inherit_ratio = b.ik_parent as i16 as f32 * 0.01;
        }
        _ => {}
    }
    if is_ik {
        flags.set(BoneFlags::MOVABLE, true);
        flags.set(BoneFlags::IK, true);
        out.layer = 1;
    }
    out.flags = flags;
    out
}

/// Перевести PMD в PMX. Вторым значением возвращаются замечания о том, что
/// при переводе пришлось изменить или что могло перенестись неточно.
pub fn to_pmx(pmd: &Pmd) -> (Pmx, Vec<String>) {
    let mut notes = Vec::new();
    let ext = pmd.extensions.as_ref();
    let english = ext.and_then(|e| e.english.as_ref());
    let bone_count = pmd.bones.len();

    let info = ModelInfo {
        name: pmd.name.text(),
        name_en: english.map(|e| e.name.text()).unwrap_or_default(),
        comment: comment(&pmd.comment.text()),
        comment_en: english.map(|e| comment(&e.comment.text())).unwrap_or_default(),
    };
    let mut pmx = Pmx { info, ..Pmx::default() };

    // Тем же действием, что и оригинал: 0.99 и 99 × 0.01 в последнем знаке различаются.
    let share = |percent: u8| f32::from(percent) * 0.01;
    pmx.vertices = pmd
        .vertices
        .iter()
        .map(|v| {
            let bones = [bone_ref(v.bones[0], bone_count), bone_ref(v.bones[1], bone_count)];
            let skinning = if v.weight >= 100 || v.bones[0] == v.bones[1] {
                Skinning::Bdef1 { bone: bones[0] }
            } else if v.weight == 0 {
                Skinning::Bdef1 { bone: bones[1] }
            } else if v.weight < 50 {
                // Первой оригинал ставит кость с большим весом.
                Skinning::Bdef2 { bones: [bones[1], bones[0]], weight: 1.0 - share(v.weight) }
            } else {
                Skinning::Bdef2 { bones, weight: share(v.weight) }
            };
            Vertex {
                position: v.position,
                normal: v.normal,
                uv: v.uv,
                additional_uv: [[0.0; 4]; 4],
                skinning,
                edge_scale: if v.no_edge != 0 { 0.0 } else { 1.0 },
            }
        })
        .collect();
    pmx.faces = pmd.faces.iter().map(|i| *i as u32).collect();

    // Имена toon-текстур: из файла, а если этого раздела нет — стандартные.
    let toons: Vec<String> = match ext.and_then(|e| e.toons.as_ref()) {
        Some(list) => list.iter().map(|t| t.text()).collect(),
        None => (0..10).map(standard_toon).collect(),
    };
    let mut textures = Textures::default();
    pmx.materials = pmd
        .materials
        .iter()
        .enumerate()
        .map(|(i, m)| Material { name: format!("Материал {}", i + 1), ..material(m, maps(m), &toons, &mut textures) })
        .collect();
    pmx.textures = textures.paths;

    // ── кости и IK ──
    let mut first_ik: HashMap<usize, usize> = HashMap::new();
    for (n, ik) in pmd.iks.iter().enumerate() {
        if (ik.bone as usize) < bone_count {
            first_ik.entry(ik.bone as usize).or_insert(n);
        }
    }
    pmx.bones = (0..bone_count).map(|i| bone(pmd, i, first_ik.contains_key(&i))).collect();

    let link = |index: u16| {
        let name = pmd.bones[index as usize].name.text();
        IkLink { bone: index as i32, limit: KNEE_NAMES.contains(&name.as_str()).then_some(KNEE_LIMIT) }
    };
    let mut extra_bones = Vec::new();
    for (n, ik) in pmd.iks.iter().enumerate() {
        let owner = ik.bone as usize;
        if owner >= bone_count {
            notes.push(format!("IK №{n} ссылается на несуществующую кость №{owner} и пропущен"));
            continue;
        }
        let data = Ik {
            target: bone_ref(ik.target, bone_count),
            loop_count: ik.iterations as i32,
            limit_angle: ik.weight * 4.0,
            links: ik.links.iter().filter(|l| (**l as usize) < bone_count).map(|l| link(*l)).collect(),
        };
        if first_ik[&owner] == n {
            pmx.bones[owner].ik = data;
        } else {
            // В PMX у кости один IK. Второй IK той же кости PMD получает
            // собственную скрытую кость-потомка, как это делает PMX Editor.
            let mut copy = pmx.bones[owner].clone();
            copy.name.push('+');
            copy.parent = owner as i32;
            copy.flags.set(BoneFlags::VISIBLE, false);
            copy.flags.set(BoneFlags::TAIL_IS_BONE, false);
            copy.tail_bone = NONE;
            copy.tail_offset = [0.0; 3];
            copy.ik = data;
            notes.push(format!("у кости «{}» несколько IK: для лишнего добавлена кость «{}»", pmx.bones[owner].name, copy.name));
            extra_bones.push(copy);
        }
    }
    pmx.bones.extend(extra_bones);

    // PMD считает IK в порядке своего списка, PMX — в порядке костей.
    let order: Vec<u16> = pmd.iks.iter().map(|ik| ik.bone).collect();
    if order.windows(2).any(|pair| pair[0] > pair[1]) {
        notes.push("порядок IK в PMD не совпадает с порядком костей: в PMX они будут считаться в порядке костей".to_owned());
    }

    // Кость не может считаться раньше родителя: слой потомка не меньше слоя любого предка.
    for i in 0..pmx.bones.len() {
        let (mut layer, mut current) = (pmx.bones[i].layer, pmx.bones[i].parent);
        for _ in 0..pmx.bones.len() {
            let Some(parent) = usize::try_from(current).ok().and_then(|p| pmx.bones.get(p)) else { break };
            layer = layer.max(parent.layer);
            current = parent.parent;
        }
        pmx.bones[i].layer = layer;
    }

    // ── морфы: базовый морф PMD в PMX не нужен, остальные ссылаются на вершины напрямую ──
    if let Some((base, others)) = pmd.morphs.split_first() {
        pmx.morphs = others
            .iter()
            .enumerate()
            .map(|(i, m)| Morph {
                name: m.name.text(),
                name_en: english.and_then(|e| e.morph_names.get(i)).map(|n| n.text()).unwrap_or_default(),
                panel: MorphPanel::from_byte(m.category),
                offsets: MorphOffsets::Vertex(
                    m.offsets
                        .iter()
                        .map(|(row, offset)| VertexOffset { vertex: base.offsets.get(*row as usize).map_or(0, |b| b.0), offset: *offset })
                        .collect(),
                ),
            })
            .collect();
    }

    // ── рамки ──
    let root_items = if bone_count > 0 { vec![FrameItem::Bone(0)] } else { Vec::new() };
    pmx.display_frames.push(DisplayFrame { name: "Root".to_owned(), name_en: "Root".to_owned(), special: true, items: root_items });
    pmx.display_frames.push(DisplayFrame {
        name: "表情".to_owned(),
        name_en: "Exp".to_owned(),
        special: true,
        // Номера в PMD считают и базовый морф, которого в PMX нет.
        items: pmd.morph_display.iter().filter(|i| **i >= 1).map(|i| FrameItem::Morph(*i as i32 - 1)).collect(),
    });
    // Имя рамки в PMD заканчивается переводом строки.
    let frame_name = |name: &crate::text::FixedText<50>| name.text().trim_end_matches(['\n', '\r']).to_owned();
    for (n, name) in pmd.frame_names.iter().enumerate() {
        pmx.display_frames.push(DisplayFrame {
            name: frame_name(name),
            name_en: english.and_then(|e| e.frame_names.get(n)).map(frame_name).unwrap_or_default(),
            special: false,
            items: pmd
                .bone_display
                .iter()
                .filter(|d| d.frame as usize == n + 1)
                .map(|d| FrameItem::Bone(bone_ref(d.bone, bone_count)))
                .collect(),
        });
    }

    // ── физика ──
    if let Some(physics) = ext.and_then(|e| e.physics.as_ref()) {
        pmx.rigid_bodies = physics
            .bodies
            .iter()
            .map(|b| {
                let bone = bone_ref(b.bone, bone_count);
                // Позиция тела в PMD отсчитывается от кости; у тела без кости — от первой.
                let origin = pmd.bones.get(bone.max(0) as usize).map_or([0.0; 3], |bone| bone.position);
                RigidBody {
                    name: b.name.text(),
                    name_en: String::new(),
                    bone,
                    group: b.group,
                    collision_mask: b.collision_mask,
                    shape: BodyShape::from_byte(b.shape),
                    size: b.size,
                    position: [origin[0] + b.position[0], origin[1] + b.position[1], origin[2] + b.position[2]],
                    rotation: b.rotation,
                    mass: b.mass,
                    linear_damping: b.linear_damping,
                    angular_damping: b.angular_damping,
                    restitution: b.restitution,
                    friction: b.friction,
                    mode: BodyMode::from_byte(b.mode),
                }
            })
            .collect();
        let body_count = physics.bodies.len();
        let body_ref = |index: u32| if (index as usize) < body_count { index as i32 } else { NONE };
        pmx.joints = physics
            .joints
            .iter()
            .map(|j| Joint {
                name: j.name.text(),
                name_en: String::new(),
                kind: JointKind::Spring6Dof,
                body_a: body_ref(j.body_a),
                body_b: body_ref(j.body_b),
                position: j.position,
                rotation: j.rotation,
                linear_lower: j.linear_lower,
                linear_upper: j.linear_upper,
                angular_lower: j.angular_lower,
                angular_upper: j.angular_upper,
                linear_spring: j.linear_spring,
                angular_spring: j.angular_spring,
            })
            .collect();
    }

    if !pmd.trailing.is_empty() {
        notes.push(format!("в конце файла PMD {} байт неизвестных данных, в PMX они не переносятся", pmd.trailing.len()));
    }
    (pmx, notes)
}
