//! Чтение FBX (двоичного и текстового): сетка, кожа, кости, морфы, материалы.
//! Сам файл разбирает библиотека ufbx, она же переводит оси и единицы.

use std::borrow::Cow;
use std::collections::HashMap;

use crate::mesh::{Corner, Imported, MeshFile, MeshMaterial, fan, keep_picture};

pub fn is_fbx(data: &[u8]) -> bool {
    data.starts_with(b"Kaydara FBX Binary") || data.starts_with(b"; FBX")
}

fn vector(v: ufbx::Vec3) -> [f32; 3] {
    [v.x as f32, v.y as f32, v.z as f32]
}

/// Убрать с дороги пустые блоки верхнего уровня двоичного файла.
///
/// Блок без свойств и без вложенного списка (он кончается сразу после имени) ufbx читает неверно:
/// ищет в нём вложенные блоки и уходит за его конец. Такой `Takes` пишет «Trident FBX Writer»,
/// и файл не открывается вовсе. Сведений в пустом блоке нет, поэтому довольно сменить ему имя:
/// длина и смещения остаются прежними, а незнакомый блок библиотека пропускает.
fn without_bare_blocks(data: &[u8]) -> Cow<'_, [u8]> {
    const START: usize = 27;
    let mut data = Cow::Borrowed(data);
    // Байт 22 — порядок байтов: обратный порядок встречается лишь у древних программ.
    if !data.starts_with(b"Kaydara FBX Binary  \0\x1a\0") || data.len() < START {
        return data;
    }
    let version = u32::from_le_bytes([data[23], data[24], data[25], data[26]]);
    let width = if version >= 7500 { 8 } else { 4 };
    let mut at = START;
    while let Some(head) = data.get(at..at + 3 * width + 1) {
        let number = |k: usize| head[k * width..(k + 1) * width].iter().rev().fold(0u64, |sum, b| (sum << 8) | u64::from(*b));
        let (end, properties, name) = (number(0), number(1), at + head.len());
        let name = name..name + usize::from(head[3 * width]);
        let Ok(end) = usize::try_from(end) else { break };
        // Нулевая запись закрывает файл, а конец раньше имени или за файлом бывает только у испорченного.
        if end < name.end || end > data.len() {
            break;
        }
        if end == name.end && properties == 0 {
            data.to_mut()[name].fill(b'_');
        }
        at = end;
    }
    data
}

/// Разобрать FBX.
pub(crate) fn read(data: &[u8], name: &str) -> Result<Imported, String> {
    let options = ufbx::LoadOpts {
        target_axes: ufbx::CoordinateAxes::left_handed_y_up(),
        // Единица MMD — около 8 см.
        // Зеркалится сама сетка, а не корневой узел: нормали и обход граней библиотека правит сама.
        handedness_conversion_axis: ufbx::MirrorAxis::Z,
        target_unit_meters: 1.0 / f64::from(crate::gltf::PER_METRE),
        generate_missing_normals: true,
        ..ufbx::LoadOpts::default()
    };
    let scene = ufbx::load_memory(&without_bare_blocks(data), options).map_err(|e| format!("файл FBX не разобран: {}", &*e.description))?;
    let mut mesh = MeshFile { name: name.to_owned(), ..MeshFile::default() };
    let (mut files, mut notes) = (Vec::new(), Vec::new());
    // В FBX развёртка идёт снизу вверх, а «Trident FBX Writer» пишет её как в игре, сверху вниз.
    let from_top = scene.metadata.creator.starts_with("Trident FBX Writer");

    // Кости: всё, на чём держится кожа, и всё, что само названо костью. Узлы идут от корня.
    let mut bones: HashMap<u32, usize> = HashMap::new();
    let carriers: std::collections::HashSet<u32> =
        scene.skin_clusters.iter().filter_map(|c| c.bone_node.as_ref()).map(|n| n.element.typed_id).collect();
    if !carriers.is_empty() {
        for node in &scene.nodes {
            let id = node.element.typed_id;
            if node.is_root || !(carriers.contains(&id) || node.bone.is_some()) {
                continue;
            }
            let mut above = node.parent.as_deref();
            let parent = loop {
                match above {
                    None => break None,
                    Some(up) => match bones.get(&up.element.typed_id) {
                        Some(bone) => break Some(*bone),
                        None => above = up.parent.as_deref(),
                    },
                }
            };
            bones.insert(id, mesh.bones.len());
            mesh.bones.push((node.element.name.to_string(), parent, vector(node.node_to_world.cols3())));
        }
    }

    let mut materials: HashMap<Option<u32>, usize> = HashMap::new();
    let mut morphs: HashMap<u32, usize> = HashMap::new();
    for node in &scene.nodes {
        let Some(source) = &node.mesh else { continue };
        let to_world = &node.geometry_to_world;
        let (base, uv_base) = (mesh.positions.len(), mesh.uvs.len());
        // Готовая кожа библиотеки не годится: она пересчитывает нормали по граням и теряет авторские.
        let skin = source.skin_deformers.iter().next();
        let places: Vec<ufbx::Matrix> = (0..source.num_vertices)
            .map(|v| skin.filter(|s| v < s.vertices.len()).map_or(*to_world, |skin| ufbx::get_skin_vertex_matrix(skin, v, to_world)))
            .collect();
        let mirrored = places.first().is_some_and(|m| ufbx::matrix_determinant(m) < 0.0);
        let turns: Vec<ufbx::Matrix> = places.iter().map(ufbx::matrix_for_normals).collect();
        for (v, place) in source.vertices.iter().zip(&places) {
            mesh.positions.push(vector(ufbx::transform_position(place, *v)));
        }
        // Одна нормаль файла может стоять у разных вершин, а поворачивает её каждая по-своему.
        let mut turned: HashMap<(u32, u32), usize> = HashMap::new();
        let mut normal_at = |mesh: &mut MeshFile, corner: usize| -> Option<usize> {
            let (vertex, normal) = (*source.vertex_indices.get(corner)?, *source.vertex_normal.indices.get(corner)?);
            let (turn, value) = (turns.get(vertex as usize)?, source.vertex_normal.values.get(normal as usize)?);
            Some(*turned.entry((vertex, normal)).or_insert_with(|| {
                mesh.normals.push(vector(ufbx::transform_direction(turn, *value)));
                mesh.normals.len() - 1
            }))
        };
        mesh.uvs.extend(source.vertex_uv.values.iter().map(|v| [v.x as f32, if from_top { v.y as f32 } else { 1.0 - v.y as f32 }]));
        mesh.weights.resize(mesh.positions.len(), Vec::new());
        // Деталь без кожи держится на кости, к которой подвешена.
        let mut hanger = Some(node);
        while let Some(up) = hanger {
            if let Some(bone) = bones.get(&up.element.typed_id) {
                mesh.weights[base..].iter_mut().for_each(|w| w.push((*bone, 1.0)));
                break;
            }
            hanger = up.parent.as_deref();
        }
        if let Some(skin) = skin {
            for (i, vertex) in skin.vertices.iter().enumerate().take(source.num_vertices) {
                let from = vertex.weight_begin as usize;
                let list = skin.weights.get(from..from + vertex.num_weights as usize).unwrap_or_default();
                let own: Vec<(usize, f32)> = list
                    .iter()
                    .filter(|w| w.weight > 0.0)
                    .filter_map(|w| {
                        let carrier = skin.clusters.get(w.cluster_index as usize)?.bone_node.as_ref()?.element.typed_id;
                        Some((*bones.get(&carrier)?, w.weight as f32))
                    })
                    .collect();
                if let (false, Some(place)) = (own.is_empty(), mesh.weights.get_mut(base + i)) {
                    *place = own;
                }
            }
        }
        for channel in source.blend_deformers.iter().flat_map(|d| d.channels.iter()) {
            let Some(shape) = channel.target_shape.as_ref().or_else(|| channel.keyframes.last().map(|k| &k.shape)) else { continue };
            let morph = *morphs.entry(channel.element.typed_id).or_insert_with(|| {
                mesh.morphs.push((channel.element.name.to_string(), Vec::new()));
                mesh.morphs.len() - 1
            });
            for (vertex, offset) in shape.offset_vertices.iter().zip(&shape.position_offsets) {
                let Some(place) = places.get(*vertex as usize) else { continue };
                let moved = vector(ufbx::transform_direction(place, *offset));
                if moved.iter().any(|v| v.abs() > 1e-6) {
                    mesh.morphs[morph].1.push((base + *vertex as usize, moved));
                }
            }
        }
        let slots: Vec<usize> = source
            .materials
            .iter()
            .map(|m| {
                *materials.entry(Some(m.element.typed_id)).or_insert_with(|| {
                    mesh.materials.push(material(m, &mut files, mesh.materials.len()));
                    mesh.materials.len() - 1
                })
            })
            .collect();
        let bare = |mesh: &mut MeshFile, materials: &mut HashMap<Option<u32>, usize>| {
            *materials.entry(None).or_insert_with(|| {
                let color = [0.8, 0.8, 0.8, 1.0];
                mesh.materials.push(MeshMaterial {
                    name: "без материала".into(), diffuse: color, ambient: [0.4; 3], ..Default::default()
                });
                mesh.materials.len() - 1
            })
        };
        for (number, face) in source.faces.iter().enumerate() {
            let slot = source.face_material.get(number).and_then(|m| slots.get(*m as usize)).copied();
            let slot = slot.unwrap_or_else(|| bare(&mut mesh, &mut materials));
            let corners: Option<Vec<Corner>> = (face.index_begin..face.index_begin + face.num_indices)
                .map(|i| {
                    let i = i as usize;
                    let of = |list: &ufbx::List<u32>, count: usize, base: usize| {
                        list.get(i).map(|n| *n as usize).filter(|n| *n < count).map(|n| base + n)
                    };
                    let position = of(&source.vertex_indices, source.num_vertices, base)?;
                    let uv = of(&source.vertex_uv.indices, source.vertex_uv.values.len(), uv_base);
                    Some((position, uv, normal_at(&mut mesh, i)))
                })
                .collect();
            if let Some(mut corners) = corners {
                if mirrored {
                    corners.reverse();
                }
                mesh.triangles.extend(fan(&corners).map(|t| (t, slot)));
            }
        }
    }
    if mesh.triangles.is_empty() {
        return Err("в файле FBX нет ни одной сетки".to_owned());
    }
    if !scene.anim_stacks.is_empty() && !carriers.is_empty() {
        notes.push("движения из файла FBX не переносятся: только сама модель".to_owned());
    }
    if from_top && !mesh.uvs.is_empty() {
        notes.push("развёртка перевёрнута по вертикали: программа Trident записывает её вверх ногами".to_owned());
    }
    Ok(Imported { pmx: mesh.into_pmx(), notes, files })
}

/// Сдвиг из матрицы узла.
trait Place {
    fn cols3(&self) -> ufbx::Vec3;
}

impl Place for ufbx::Matrix {
    fn cols3(&self) -> ufbx::Vec3 {
        ufbx::transform_position(self, ufbx::Vec3 { x: 0.0, y: 0.0, z: 0.0 })
    }
}

fn material(source: &ufbx::Material, files: &mut Vec<(String, Vec<u8>)>, number: usize) -> MeshMaterial {
    let map = if source.fbx.diffuse_color.has_value { &source.fbx.diffuse_color } else { &source.pbr.base_color };
    let color = if map.has_value { map.value_vec4 } else { ufbx::Vec4 { x: 0.8, y: 0.8, z: 0.8, w: 1.0 } };
    // Где есть картинка, цвет в FBX обычно не действует, а в MMD на него умножают.
    let color = if map.texture.is_some() { [1.0; 3] } else { [color.x as f32, color.y as f32, color.z as f32] };
    let texture = map.texture.as_ref().map(|t| {
        let path = if t.relative_filename.is_empty() { &*t.filename } else { &*t.relative_filename };
        let name = path.rsplit(['/', '\\']).next().unwrap_or_default();
        if t.content.is_empty() { path.replace('/', "\\") } else { keep_picture(files, name, number, t.content.to_vec()) }
    });
    MeshMaterial {
        name: source.element.name.to_string(),
        diffuse: [color[0], color[1], color[2], 1.0],
        ambient: color.map(|v| v * 0.5),
        power: 5.0,
        texture: texture.unwrap_or_default(),
        ..MeshMaterial::default()
    }
}
