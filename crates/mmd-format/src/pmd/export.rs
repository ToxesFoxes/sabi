//! Перевод PMX в PMD. PMD беднее: всё, что в него не помещается, упрощается,
//! и о каждом упрощении сообщается, чтобы потеря не прошла незамеченной.

use super::*;
use crate::pmx::*;
use crate::text::fits_sjis;

const NO_BONE: u16 = 0xFFFF;

/// Замечания о потерях: одинаковые собираются в одно с числом случаев.
#[derive(Default)]
struct Losses(Vec<(String, usize)>);

impl Losses {
    fn add(&mut self, what: &str) {
        match self.0.iter_mut().find(|(have, _)| have == what) {
            Some((_, count)) => *count += 1,
            None => self.0.push((what.to_owned(), 1)),
        }
    }

    fn name<const N: usize>(&mut self, text: &str, what: &str) -> FixedText<N> {
        if !fits_sjis(text, N) {
            self.add(&format!("{what} не помещаются в {N} байт Shift-JIS и обрезаны"));
        }
        FixedText::new(text)
    }
}

fn bone16(index: i32, count: usize) -> u16 {
    usize::try_from(index).ok().filter(|i| *i < count).map_or(NO_BONE, |i| i as u16)
}

fn file_name(path: &str) -> &str {
    path.rsplit(['\\', '/']).next().unwrap_or(path)
}

/// Две самые весомые кости вершины и вес первой в процентах.
fn two_bones(skinning: &Skinning, count: usize) -> ([u16; 2], u8, bool) {
    let (bones, weights, used) = skinning.influences();
    let mut list: Vec<(u16, f32)> = Vec::new();
    for slot in 0..used {
        let bone = bone16(bones[slot], count);
        if bone != NO_BONE && weights[slot] > 0.0 {
            match list.iter_mut().find(|(b, _)| *b == bone) {
                Some(entry) => entry.1 += weights[slot],
                None => list.push((bone, weights[slot])),
            }
        }
    }
    let dropped = list.len() > 2;
    if dropped {
        list.sort_by(|a, b| b.1.total_cmp(&a.1));
    }
    match list.as_slice() {
        [] => ([0, 0], 100, false),
        [(only, _)] => ([*only, *only], 100, false),
        [(a, wa), (b, wb), ..] => ([*a, *b], (wa / (wa + wb) * 100.0).round() as u8, dropped),
    }
}

/// Перевести PMX в PMD. Ошибка — если модель в PMD не помещается в принципе;
/// вторым значением возвращаются сведения о потерях.
pub fn from_pmx(pmx: &Pmx) -> Result<(Pmd, Vec<String>), String> {
    let bone_count = pmx.bones.len();
    for (count, what) in [(pmx.vertices.len(), "вершин"), (bone_count, "костей"), (pmx.morphs.len() + 1, "морфов")] {
        if count > 65535 {
            return Err(format!("в PMD не помещается {count} {what}: предел — 65535"));
        }
    }
    if pmx.materials.len() > 65535 {
        return Err("в PMD не помещается столько материалов".to_owned());
    }
    let mut losses = Losses::default();
    let mut pmd =
        Pmd {
            name: losses.name(&pmx.info.name, "имя модели"), comment: losses.name(&pmx.info.comment, "комментарий"), ..Pmd::default()
        };

    pmd.vertices = pmx
        .vertices
        .iter()
        .map(|v| {
            let (bones, weight, dropped) = two_bones(&v.skinning, bone_count);
            if dropped {
                losses.add("вершины с тремя и четырьмя костями оставлены на двух самых весомых");
            }
            if matches!(v.skinning, Skinning::Sdef { .. } | Skinning::Qdef { .. }) {
                losses.add("вершины SDEF и QDEF стали обычными");
            }
            PmdVertex { position: v.position, normal: v.normal, uv: v.uv, bones, weight, no_edge: u8::from(v.edge_scale <= 0.0) }
        })
        .collect();
    pmd.faces = pmx.faces.iter().map(|v| *v as u16).collect();

    // Свои toon-текстуры: в PMD их ровно десять, занятые стандартными места не трогаются.
    let mut toons: Vec<String> = (1..=10).map(|n| format!("toon{n:02}.bmp")).collect();
    let mut taken: Vec<bool> = (0..10u8).map(|n| pmx.materials.iter().any(|m| m.toon == Toon::Shared(n))).collect();
    let texture = |index: i32| usize::try_from(index).ok().and_then(|i| pmx.textures.get(i)).map_or("", String::as_str);
    pmd.materials = pmx
        .materials
        .iter()
        .map(|m| {
            let toon = match m.toon {
                Toon::Shared(n) => n,
                Toon::Texture(index) if texture(index).is_empty() => 0xFF,
                Toon::Texture(index) => {
                    let name = file_name(texture(index)).to_owned();
                    let have = toons.iter().position(|t| *t == name);
                    match have.or_else(|| taken.iter().position(|t| !t)) {
                        Some(slot) => {
                            taken[slot] = true;
                            toons[slot] = name;
                            slot as u8
                        }
                        None => {
                            losses.add("материалы, которым не хватило места среди десяти toon-текстур, остались без toon");
                            0xFF
                        }
                    }
                }
            };
            let mut parts = Vec::new();
            if !texture(m.texture).is_empty() {
                parts.push(file_name(texture(m.texture)).to_owned());
            }
            let sphere = file_name(texture(m.sphere)).to_owned();
            if !sphere.is_empty() {
                match m.sphere_mode {
                    SphereMode::Multiply | SphereMode::Add => {
                        let wanted = if m.sphere_mode == SphereMode::Add { ".spa" } else { ".sph" };
                        if !sphere.to_lowercase().ends_with(wanted) {
                            losses.add("сферы, у которых расширение не .sph и не .spa, в PMD работать не будут: файл нужно переименовать");
                        }
                        parts.push(sphere);
                    }
                    _ => losses.add("сферы в режиме «доп. текстура» отброшены"),
                }
            }
            if texture(m.texture).contains(['\\', '/']) {
                losses.add("пути текстур сокращены до имён файлов: текстуры должны лежать рядом с моделью");
            }
            let self_shadow = m.flags.contains(MaterialFlags::RECEIVE_SHADOW);
            // Прозрачность ровно 0.98 в MMD означает «без собственной тени».
            let alpha = if !self_shadow && m.diffuse[3] >= 0.98 { 0.98 } else { m.diffuse[3] };
            PmdMaterial {
                diffuse: [m.diffuse[0], m.diffuse[1], m.diffuse[2]],
                alpha,
                specular_power: m.specular_power,
                specular: m.specular,
                ambient: m.ambient,
                toon,
                edge: u8::from(m.flags.contains(MaterialFlags::EDGE)),
                index_count: m.index_count.max(0) as u32,
                texture: losses.name(&parts.join("*"), "имена текстур"),
            }
        })
        .collect();

    // Кости: вид в PMD один, поэтому из свойств выбирается главное.
    let is_target = |i: usize| pmx.bones.iter().any(|b| b.flags.contains(BoneFlags::IK) && b.ik.target == i as i32);
    let in_chain = |i: usize| pmx.bones.iter().any(|b| b.flags.contains(BoneFlags::IK) && b.ik.links.iter().any(|l| l.bone == i as i32));
    let ik_owner = |i: usize| {
        let of = |b: &&Bone| b.flags.contains(BoneFlags::IK) && b.ik.links.iter().any(|l| l.bone == i as i32);
        pmx.bones.iter().position(|b| of(&b)).map_or(0, |i| i as u16)
    };
    pmd.bones = pmx
        .bones
        .iter()
        .enumerate()
        .map(|(i, b)| {
            let mut tail = if b.flags.contains(BoneFlags::TAIL_IS_BONE) { bone16(b.tail_bone, bone_count) } else { NO_BONE };
            if tail == NO_BONE {
                tail = 0;
                if !b.flags.contains(BoneFlags::TAIL_IS_BONE) && b.tail_offset != [0.0; 3] {
                    losses.add("хвосты костей, заданные смещением, отброшены");
                }
            }
            let mut ik_parent = 0;
            let kind = if b.flags.contains(BoneFlags::IK) {
                2
            } else if b.flags.contains(BoneFlags::FIXED_AXIS) {
                8
            } else if b.flags.contains(BoneFlags::INHERIT_ROTATION) && bone16(b.inherit_parent, bone_count) != NO_BONE {
                let source = bone16(b.inherit_parent, bone_count);
                if b.inherit_ratio == 1.0 {
                    ik_parent = source;
                    5
                } else if (0.0..=655.0).contains(&b.inherit_ratio) {
                    tail = source;
                    ik_parent = (b.inherit_ratio * 100.0).round() as u16;
                    9
                } else {
                    losses.add("наследование с отрицательным коэффициентом отброшено");
                    0
                }
            } else if is_target(i) {
                6
            } else if !b.flags.contains(BoneFlags::VISIBLE) {
                7
            } else if in_chain(i) {
                ik_parent = ik_owner(i);
                4
            } else if b.flags.contains(BoneFlags::MOVABLE) {
                1
            } else {
                0
            };
            if b.flags.contains(BoneFlags::INHERIT_TRANSLATION) {
                losses.add("наследование перемещения у костей отброшено");
            }
            if b.flags.contains(BoneFlags::AFTER_PHYSICS) || b.flags.contains(BoneFlags::EXTERNAL_PARENT) {
                losses.add("признаки костей «после физики» и «внешний родитель» отброшены");
            }
            PmdBone {
                name: losses.name(&b.name, "имена костей"),
                parent: bone16(b.parent, bone_count),
                tail,
                kind,
                ik_parent,
                position: b.position,
            }
        })
        .collect();
    for (i, b) in pmx.bones.iter().enumerate().filter(|(_, b)| b.flags.contains(BoneFlags::IK)) {
        let target = bone16(b.ik.target, bone_count);
        if target == NO_BONE {
            losses.add("IK без цели отброшены");
            continue;
        }
        pmd.iks.push(PmdIk {
            bone: i as u16,
            target,
            iterations: b.ik.loop_count.clamp(0, 65535) as u16,
            weight: b.ik.limit_angle / 4.0,
            links: b.ik.links.iter().map(|l| bone16(l.bone, bone_count)).filter(|l| *l != NO_BONE).take(255).collect(),
        });
    }

    // Морфы: PMD знает только вершинные; их вершины собираются в базовый морф.
    let kept: Vec<(usize, &Morph, &Vec<VertexOffset>)> = pmx
        .morphs
        .iter()
        .enumerate()
        .filter_map(|(i, m)| match &m.offsets {
            MorphOffsets::Vertex(offsets) => Some((i, m, offsets)),
            _ => {
                losses.add("морфы, кроме вершинных, отброшены");
                None
            }
        })
        .collect();
    let mut row_of: std::collections::BTreeMap<u32, u32> = std::collections::BTreeMap::new();
    for offset in kept.iter().flat_map(|(_, _, offsets)| offsets.iter()) {
        if (offset.vertex as usize) < pmx.vertices.len() {
            row_of.insert(offset.vertex, 0);
        }
    }
    row_of.values_mut().enumerate().for_each(|(row, slot)| *slot = row as u32);
    if !kept.is_empty() {
        pmd.morphs.push(PmdMorph {
            name: FixedText::new("base"),
            category: 0,
            offsets: row_of.keys().map(|v| (*v, pmx.vertices[*v as usize].position)).collect(),
        });
        for (_, morph, offsets) in &kept {
            pmd.morphs.push(PmdMorph {
                name: losses.name(&morph.name, "имена морфов"),
                category: match morph.panel {
                    MorphPanel::Eyebrow => 1,
                    MorphPanel::Eye => 2,
                    MorphPanel::Mouth => 3,
                    _ => 4,
                },
                offsets: offsets.iter().filter_map(|o| Some((*row_of.get(&o.vertex)?, o.offset))).collect(),
            });
        }
    }

    // Рамки: системные в PMD не записываются, остальных не больше 255.
    let morph_row = |index: i32| kept.iter().position(|(i, _, _)| *i as i32 == index).map(|row| row as u16 + 1);
    let mut frames_en = Vec::new();
    for frame in &pmx.display_frames {
        for item in &frame.items {
            if let FrameItem::Morph(index) = item
                && let Some(row) = morph_row(*index)
                && !pmd.morph_display.contains(&row)
                && pmd.morph_display.len() < 255
            {
                pmd.morph_display.push(row);
            }
        }
        if frame.special {
            continue;
        }
        if pmd.frame_names.len() >= 255 {
            losses.add("рамки сверх 255 отброшены");
            continue;
        }
        // Имя рамки в PMD заканчивается переводом строки.
        pmd.frame_names.push(losses.name(&format!("{}\n", frame.name), "имена рамок"));
        frames_en.push(FixedText::new(&format!("{}\n", frame.name_en)));
        let number = pmd.frame_names.len() as u8;
        for item in &frame.items {
            if let FrameItem::Bone(index) = item
                && bone16(*index, bone_count) != NO_BONE
            {
                pmd.bone_display.push(PmdBoneDisplay { bone: *index as u16, frame: number });
            }
        }
    }

    let english = PmdEnglish {
        name: FixedText::new(&pmx.info.name_en),
        comment: FixedText::new(&pmx.info.comment_en),
        bone_names: pmx.bones.iter().map(|b| FixedText::new(&b.name_en)).collect(),
        morph_names: kept.iter().map(|(_, m, _)| FixedText::new(&m.name_en)).collect(),
        frame_names: frames_en,
    };
    let bodies = pmx
        .rigid_bodies
        .iter()
        .map(|b| {
            let bone = bone16(b.bone, bone_count);
            // Позиция тела в PMD отсчитывается от кости; у тела без кости — от первой.
            let origin = pmx.bones.get(if bone == NO_BONE { 0 } else { bone as usize }).map_or([0.0; 3], |b| b.position);
            PmdBody {
                name: losses.name(&b.name, "имена тел"),
                bone,
                group: b.group,
                collision_mask: b.collision_mask,
                shape: b.shape.to_byte(),
                size: b.size,
                position: std::array::from_fn(|k| b.position[k] - origin[k]),
                rotation: b.rotation,
                mass: b.mass,
                linear_damping: b.linear_damping,
                angular_damping: b.angular_damping,
                restitution: b.restitution,
                friction: b.friction,
                mode: b.mode.to_byte(),
            }
        })
        .collect();
    let mut joints = Vec::new();
    for j in &pmx.joints {
        let (Ok(a), Ok(b)) = (u32::try_from(j.body_a), u32::try_from(j.body_b)) else {
            losses.add("соединения без тела отброшены");
            continue;
        };
        if j.kind != JointKind::Spring6Dof {
            losses.add("соединения всех видов стали пружинными");
        }
        joints.push(PmdJoint {
            name: losses.name(&j.name, "имена соединений"),
            body_a: a,
            body_b: b,
            position: j.position,
            rotation: j.rotation,
            linear_lower: j.linear_lower,
            linear_upper: j.linear_upper,
            angular_lower: j.angular_lower,
            angular_upper: j.angular_upper,
            linear_spring: j.linear_spring,
            angular_spring: j.angular_spring,
        });
    }
    if !pmx.soft_bodies.is_empty() {
        losses.add("мягкие тела отброшены");
    }
    let toons: Vec<FixedText<100>> = toons.iter().map(|t| losses.name(t, "имена toon-текстур")).collect();
    pmd.extensions = Some(PmdExtensions {
        english: Some(english),
        toons: toons.try_into().ok().map(Box::new),
        physics: Some(PmdPhysics { bodies, joints }),
    });
    let notes = losses.0.into_iter().map(|(what, count)| if count > 1 { format!("{what} (случаев: {count})") } else { what }).collect();
    Ok((pmd, notes))
}
