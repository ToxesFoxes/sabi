//! Перевод PMX в PMD. PMD беднее: всё, что в него не помещается, упрощается,
//! и о каждом упрощении сообщается, чтобы потеря не прошла незамеченной.

use super::*;
use crate::pmx::*;
use crate::text::{encode_sjis, fits_sjis};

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
        let room = N - 1;
        if !fits_sjis(text, room) {
            self.add(&format!("{what} не помещаются в {room} байт Shift-JIS и обрезаны"));
        }
        terminated(text)
    }
}

/// Строка с нулём в конце: без него читающая программа захватит следующее поле.
fn terminated<const N: usize>(text: &str) -> FixedText<N> {
    let mut field = FixedText::default();
    let encoded = encode_sjis(text, N - 1);
    field.0[..encoded.len()].copy_from_slice(&encoded);
    field
}

/// Строки комментария в PMD разделены одним `\n`.
fn comment(text: &str) -> String {
    text.replace("\r\n", "\n")
}

fn bone16(index: i32, count: usize) -> u16 {
    usize::try_from(index).ok().filter(|i| *i < count).map_or(NO_BONE, |i| i as u16)
}

fn file_name(path: &str) -> &str {
    path.rsplit(['\\', '/']).next().unwrap_or(path)
}

/// Ближайшая кость, лежащая от кости `bone` точно по её закреплённой оси.
fn along(pmx: &Pmx, bone: usize) -> Option<usize> {
    let (from, axis) = (pmx.bones[bone].position, pmx.bones[bone].fixed_axis);
    let length = |v: [f32; 3]| v.iter().map(|c| c * c).sum::<f32>().sqrt();
    let placed = pmx.bones.iter().enumerate().filter_map(|(i, b)| {
        let way: [f32; 3] = std::array::from_fn(|k| b.position[k] - from[k]);
        let far = length(way);
        let cosine = way.iter().zip(axis).map(|(a, b)| a * b).sum::<f32>() / (far * length(axis));
        (i != bone && cosine > 0.99999).then_some((i, far))
    });
    placed.min_by(|a, b| a.1.total_cmp(&b.1)).map(|(i, _)| i)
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
    // Первой идёт кость с большим весом, как у оригинала.
    list.sort_by(|a, b| b.1.total_cmp(&a.1));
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
    let mut pmd = Pmd {
        name: losses.name(&pmx.info.name, "имя модели"),
        comment: losses.name(&comment(&pmx.info.comment), "комментарий"),
        ..Pmd::default()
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
                    let whole = texture(index);
                    let name = if fits_sjis(whole, 99) { whole } else { file_name(whole) }.to_owned();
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
            let sphere = match m.sphere_mode {
                SphereMode::Multiply | SphereMode::Add => texture(m.sphere),
                _ => {
                    if !texture(m.sphere).is_empty() {
                        losses.add("сферы в режиме «доп. текстура» отброшены");
                    }
                    ""
                }
            };
            if !sphere.is_empty() {
                let wanted = if m.sphere_mode == SphereMode::Add { ".spa" } else { ".sph" };
                if !sphere.to_lowercase().ends_with(wanted) {
                    losses.add("сферы, у которых расширение не .sph и не .spa, в PMD работать не будут: файл нужно переименовать");
                }
            }
            let join = |parts: [&str; 2]| parts.into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join("*");
            let mut images = join([texture(m.texture), sphere]);
            // Путь с папкой MMD понимает; имя без папки остаётся, только если путь не помещается.
            if images.contains(['\\', '/']) && !fits_sjis(&images, 19) {
                losses.add("пути текстур сокращены до имён файлов: текстуры должны лежать рядом с моделью");
                images = join([file_name(texture(m.texture)), file_name(sphere)]);
            }
            let self_shadow = m.flags.contains(MaterialFlags::RECEIVE_SHADOW | MaterialFlags::CAST_SHADOW);
            // Прозрачность ровно 0.98 в MMD означает «без собственной тени».
            // Двусторонним PMD считает всё, что хоть немного прозрачно, поэтому такому материалу достаётся 0.99.
            let alpha = match m.diffuse[3] {
                alpha if alpha >= 0.98 && !self_shadow => 0.98,
                alpha if alpha >= 1.0 && m.flags.contains(MaterialFlags::DOUBLE_SIDED) => 0.99,
                alpha => alpha,
            };
            // Контур и тень на земле в PMD — один признак. Как и оригинал, сохраняем оба, раз есть хоть один.
            let (edge, shadow) = (m.flags.contains(MaterialFlags::EDGE), m.flags.contains(MaterialFlags::GROUND_SHADOW));
            if shadow && !edge {
                losses.add("материалы с тенью на земле получили контур: в PMD это один признак");
            } else if edge && !shadow {
                losses.add("материалы с контуром получили тень на земле: в PMD это один признак");
            }
            PmdMaterial {
                diffuse: [m.diffuse[0], m.diffuse[1], m.diffuse[2]],
                alpha,
                specular_power: m.specular_power,
                specular: m.specular,
                ambient: m.ambient,
                toon,
                edge: u8::from(edge || shadow),
                index_count: m.index_count.max(0) as u32,
                texture: losses.name(&images, "имена текстур"),
            }
        })
        .collect();

    // Кости: вид в PMD один, поэтому из свойств выбирается главное.
    // Концы и звенья IK. Кость может быть звеном одного IK и концом другого — решает последний IK.
    let mut chained: Vec<Option<(u8, u16)>> = vec![None; bone_count];
    for (owner, b) in pmx.bones.iter().enumerate() {
        if !b.flags.contains(BoneFlags::IK) || bone16(b.ik.target, bone_count) == NO_BONE {
            continue;
        }
        chained[b.ik.target as usize] = Some((6, 0));
        for link in b.ik.links.iter().filter(|l| bone16(l.bone, bone_count) != NO_BONE) {
            chained[link.bone as usize] = Some((4, owner as u16));
        }
    }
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
            } else if b.flags.contains(BoneFlags::INHERIT_ROTATION) && bone16(b.inherit_parent, bone_count) != NO_BONE {
                let source = bone16(b.inherit_parent, bone_count);
                if b.inherit_ratio == 1.0 && (b.layer != 0 || b.flags.contains(BoneFlags::VISIBLE)) {
                    ik_parent = source;
                    5
                } else if b.inherit_ratio.abs() <= 327.0 {
                    tail = source;
                    ik_parent = (b.inherit_ratio * 100.0).round() as i16 as u16;
                    9
                } else {
                    losses.add("наследование с коэффициентом больше 327 отброшено");
                    0
                }
            } else if b.flags.contains(BoneFlags::FIXED_AXIS) {
                // Ось в PMD — направление на кость хвоста. У кости из PMD она помнится и при выключенном хвосте;
                // если её нет, ею становится та, на которую смотрит ось.
                if !b.flags.contains(BoneFlags::TAIL_IS_BONE) {
                    let known = Some(bone16(b.tail_bone, bone_count)).filter(|t| *t != NO_BONE);
                    tail = known.or_else(|| along(pmx, i).map(|t| t as u16)).unwrap_or(0);
                }
                8
            } else if let Some((kind, owner)) = chained[i] {
                ik_parent = owner;
                kind
            } else if !b.flags.contains(BoneFlags::VISIBLE) {
                7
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
                category: morph.panel.to_byte().min(4),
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
        // Имя рамки в PMD заканчивается переводом строки, английское — нет.
        pmd.frame_names.push(losses.name(&format!("{}\n", frame.name), "имена рамок"));
        frames_en.push(terminated(&frame.name_en));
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
        name: terminated(&pmx.info.name_en),
        comment: terminated(&comment(&pmx.info.comment_en)),
        bone_names: pmx.bones.iter().map(|b| terminated(&b.name_en)).collect(),
        morph_names: kept.iter().map(|(_, m, _)| terminated(&m.name_en)).collect(),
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
