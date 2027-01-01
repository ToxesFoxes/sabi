//! Сетка из файла другого формата (OBJ, X) и её превращение в модель PMX.

use crate::pmx::*;

/// Угол грани: позиция, развёртка, нормаль (номера в своих списках).
pub(crate) type Corner = (usize, Option<usize>, Option<usize>);

#[derive(Clone, Debug, Default)]
pub(crate) struct MeshMaterial {
    pub name: String,
    pub diffuse: [f32; 4],
    pub specular: [f32; 3],
    pub power: f32,
    pub ambient: [f32; 3],
    pub texture: String,
    pub sphere: String,
    /// На текстуре аксессуара MMD показывает экран.
    pub screen: bool,
}

/// Сетка в осях PMX: X вправо, Y вверх, Z от зрителя, развёртка сверху вниз.
#[derive(Clone, Debug, Default)]
pub(crate) struct MeshFile {
    pub name: String,
    pub positions: Vec<Vec3>,
    pub uvs: Vec<Vec2>,
    pub normals: Vec<Vec3>,
    pub materials: Vec<MeshMaterial>,
    /// Треугольники и номер материала каждого.
    pub triangles: Vec<([Corner; 3], usize)>,
    pub bones: Vec<(String, Option<usize>, Vec3)>,
    /// По позициям: кости и веса.
    pub weights: Vec<Vec<(usize, f32)>>,
    /// Вершины идут, как позиции в файле: так их ставит Direct3D. Копии позиции с другой нормалью или развёрткой — в конце.
    pub file_order: bool,
    /// Развёртка каждой позиции, если она своя у позиции, а не у угла: с ней остаются и вершины, не занятые гранями.
    pub position_uvs: Vec<Option<usize>>,
    /// Имя морфа и сдвиги позиций.
    pub morphs: Vec<(String, Vec<(usize, Vec3)>)>,
}

/// Модель из файла другого формата, замечания и картинки, лежавшие внутри него.
pub(crate) struct Imported {
    pub pmx: Pmx,
    pub notes: Vec<String>,
    pub files: Vec<(String, Vec<u8>)>,
}

/// Отложить картинку, вложенную в файл. Возвращает имя, под которым она будет записана.
pub(crate) fn keep_picture(files: &mut Vec<(String, Vec<u8>)>, name: &str, number: usize, bytes: Vec<u8>) -> String {
    if let Some((have, _)) = files.iter().find(|(_, old)| *old == bytes) {
        return have.clone();
    }
    let kind = match bytes.as_slice() {
        [0x89, b'P', b'N', b'G', ..] => "png",
        [0xFF, 0xD8, ..] => "jpg",
        [b'B', b'M', ..] => "bmp",
        [b'D', b'D', b'S', ..] => "dds",
        _ => name.rsplit_once('.').map_or("tga", |(_, e)| e),
    };
    let clean =
        |text: &str| -> String { text.chars().map(|c| if c.is_alphanumeric() || "-_ ".contains(c) { c } else { '_' }).take(60).collect() };
    let stem = clean(name.rsplit_once('.').map_or(name, |(stem, _)| stem).trim());
    let stem = if stem.is_empty() { format!("texture_{number}") } else { stem };
    let mut full = format!("{stem}.{}", clean(kind));
    if files.iter().any(|(have, _)| have.eq_ignore_ascii_case(&full)) {
        full = format!("{stem}_{number}.{}", clean(kind));
    }
    files.push((full.clone(), bytes));
    full
}

/// Разбить многоугольник на треугольники веером.
pub(crate) fn fan(corners: &[Corner]) -> impl Iterator<Item = [Corner; 3]> + '_ {
    (1..corners.len().saturating_sub(1)).map(|k| [corners[0], corners[k], corners[k + 1]])
}

/// Для каждого значения — номер первого такого же в списке.
fn first_equal<const N: usize>(list: &[[f32; N]]) -> Vec<usize> {
    let mut seen = std::collections::HashMap::new();
    // Прибавление нуля превращает −0 в 0.
    list.iter().enumerate().map(|(i, value)| *seen.entry(value.map(|v| (v + 0.0).to_bits())).or_insert(i)).collect()
}

impl MeshFile {
    pub(crate) fn into_pmx(mut self) -> Pmx {
        if self.materials.is_empty() {
            self.materials.push(MeshMaterial {
                name: "материал".into(),
                diffuse: [0.8, 0.8, 0.8, 1.0],
                ambient: [0.4; 3],
                ..Default::default()
            });
        }
        let last = self.materials.len() - 1;
        let mut pmx = Pmx { info: ModelInfo { name: self.name.clone(), ..ModelInfo::default() }, ..Pmx::default() };
        if self.bones.is_empty() {
            self.bones.push(("センター".into(), None, [0.0; 3]));
        }
        for (name, parent, position) in &self.bones {
            pmx.bones.push(Bone {
                name: name.clone(),
                name_en: if name == "センター" { "center".into() } else { String::new() },
                position: *position,
                parent: parent.map_or(NONE, |p| p as i32),
                tail_offset: [0.0, 1.0, 0.0],
                flags: BoneFlags::ROTATABLE | BoneFlags::MOVABLE | BoneFlags::VISIBLE | BoneFlags::ENABLED,
                ..Bone::default()
            });
        }
        // Нормалей в файле может не быть: тогда они считаются по граням.
        let mut smooth = vec![[0.0f32; 3]; self.positions.len()];
        for (corners, _) in &self.triangles {
            let p = corners.map(|c| self.positions[c.0]);
            let (u, v): (Vec3, Vec3) = (std::array::from_fn(|k| p[1][k] - p[0][k]), std::array::from_fn(|k| p[2][k] - p[0][k]));
            let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
            corners.iter().for_each(|c| (0..3).for_each(|k| smooth[c.0][k] += n[k]));
        }
        let unit = |n: Vec3| {
            let length = n.iter().map(|v| v * v).sum::<f32>().sqrt();
            if length > 1e-12 { n.map(|v| v / length) } else { [0.0, 1.0, 0.0] }
        };
        // Многие программы пишут нормаль и развёртку каждому углу отдельно, хотя значения одинаковы:
        // углы сравниваются по значениям, иначе вершин выходит по три на каждый треугольник.
        let (same_uv, same_normal) = (first_equal(&self.uvs), first_equal(&self.normals));
        let mut made: std::collections::HashMap<Corner, u32> = std::collections::HashMap::new();
        // По вершинам: номер позиции, если это первая её вершина.
        let mut first: Vec<Option<usize>> = Vec::new();
        let mut used = vec![false; self.positions.len()];
        let mut faces: Vec<Vec<u32>> = vec![Vec::new(); self.materials.len()];
        // Вершины без граней Direct3D оставляет, поэтому при порядке файла они добавляются после остальных.
        let mut seen = vec![false; self.positions.len()];
        self.triangles.iter().flat_map(|(corners, _)| corners).for_each(|c| seen[c.0] = true);
        let spare =
            self.position_uvs.iter().enumerate().filter(|(p, _)| self.file_order && !seen[*p]).map(|(p, uv)| (None, (p, *uv, None)));
        let corners = self.triangles.iter().flat_map(|(corners, material)| corners.iter().map(|c| (Some(*material), *c)));
        for (material, corner) in corners.chain(spare) {
            let corner = (corner.0, corner.1.map(|t| same_uv[t]), corner.2.map(|n| same_normal[n]));
            let index = *made.entry(corner).or_insert_with(|| {
                let mut list = self.weights.get(corner.0).cloned().unwrap_or_default();
                list.sort_by(|a, b| b.1.total_cmp(&a.1));
                list.truncate(4);
                let total: f32 = list.iter().map(|w| w.1).sum();
                let skinning = match list.as_slice() {
                    [] => Skinning::Bdef1 { bone: 0 },
                    [(bone, _)] => Skinning::Bdef1 { bone: *bone as i32 },
                    [(a, wa), (b, _)] => Skinning::Bdef2 { bones: [*a as i32, *b as i32], weight: wa / total },
                    many => {
                        let (mut bones, mut weights) = ([many[0].0 as i32; 4], [0.0; 4]);
                        many.iter().enumerate().for_each(|(k, (b, w))| (bones[k], weights[k]) = (*b as i32, w / total));
                        Skinning::Bdef4 { bones, weights }
                    }
                };
                first.push((!std::mem::replace(&mut used[corner.0], true)).then_some(corner.0));
                pmx.vertices.push(Vertex {
                    position: self.positions[corner.0],
                    normal: unit(corner.2.map_or(smooth[corner.0], |n| self.normals[n])),
                    uv: corner.1.map_or([0.0; 2], |t| self.uvs[t]),
                    skinning,
                    ..Vertex::default()
                });
                pmx.vertices.len() as u32 - 1
            });
            if let Some(material) = material {
                faces[material.min(last)].push(index);
            }
        }
        if self.file_order {
            let mut order: Vec<usize> = (0..first.len()).collect();
            order.sort_by_key(|v| first[*v].unwrap_or(usize::MAX));
            let mut place = vec![0u32; order.len()];
            order.iter().enumerate().for_each(|(new, old)| place[*old] = new as u32);
            pmx.vertices = order.iter().map(|v| pmx.vertices[*v].clone()).collect();
            faces.iter_mut().flatten().chain(made.values_mut()).for_each(|v| *v = place[*v as usize]);
        }
        // Одна позиция на стыке развёртки становится несколькими вершинами: морф двигает их все.
        let mut copies: std::collections::HashMap<usize, Vec<u32>> = std::collections::HashMap::new();
        if !self.morphs.is_empty() {
            made.iter().for_each(|(corner, vertex)| copies.entry(corner.0).or_default().push(*vertex));
        }
        for (name, moves) in &self.morphs {
            let own = |(position, offset): &(usize, Vec3)| {
                copies.get(position).into_iter().flatten().map(|v| VertexOffset { vertex: *v, offset: *offset }).collect::<Vec<_>>()
            };
            let mut offsets: Vec<VertexOffset> = moves.iter().flat_map(own).collect();
            offsets.sort_by_key(|o| o.vertex);
            pmx.morphs.push(Morph {
                name: name.clone(),
                name_en: String::new(),
                panel: MorphPanel::Other,
                offsets: MorphOffsets::Vertex(offsets),
            });
        }
        for (material, own) in self.materials.iter().zip(&faces) {
            let mut texture = |path: &str| {
                if path.is_empty() {
                    return NONE;
                }
                let at = pmx.textures.iter().position(|t| t == path).unwrap_or_else(|| {
                    pmx.textures.push(path.to_owned());
                    pmx.textures.len() - 1
                });
                at as i32
            };
            let (map, sphere) = (texture(&material.texture), texture(&material.sphere));
            pmx.materials.push(Material {
                name: material.name.clone(),
                diffuse: material.diffuse,
                specular: material.specular,
                specular_power: material.power,
                ambient: material.ambient,
                flags: MaterialFlags::GROUND_SHADOW
                    | MaterialFlags::CAST_SHADOW
                    | MaterialFlags::RECEIVE_SHADOW
                    | MaterialFlags::DOUBLE_SIDED,
                texture: map,
                sphere,
                sphere_mode: match material.sphere.to_lowercase() {
                    s if s.is_empty() => SphereMode::None,
                    s if s.ends_with(".spa") => SphereMode::Add,
                    _ => SphereMode::Multiply,
                },
                index_count: own.len() as i32,
                ..Material::default()
            });
            pmx.faces.extend(own);
        }
        pmx.display_frames.push(DisplayFrame {
            name: "Root".into(),
            name_en: "Root".into(),
            special: true,
            items: vec![FrameItem::Bone(0)],
        });
        pmx.display_frames.push(DisplayFrame {
            name: "表情".into(),
            name_en: "Exp".into(),
            special: true,
            items: (0..pmx.morphs.len()).map(|m| FrameItem::Morph(m as i32)).collect(),
        });
        if pmx.bones.len() > 1 {
            let items = (1..pmx.bones.len()).map(|b| FrameItem::Bone(b as i32)).collect();
            pmx.display_frames.push(DisplayFrame { name: "кости".into(), name_en: "bones".into(), special: false, items });
        }
        pmx
    }
}

/// Имена материалов без повторов и пробелов: в других форматах это
/// идентификаторы.
pub(crate) fn identifiers(pmx: &Pmx) -> Vec<String> {
    let mut used = std::collections::HashSet::new();
    pmx.materials
        .iter()
        .enumerate()
        .map(|(i, m)| {
            let base: String = m.name.chars().map(|c| if c.is_whitespace() || "{}\";,<>".contains(c) { '_' } else { c }).collect();
            let base = if base.is_empty() { format!("material_{i}") } else { base };
            let name = if used.contains(&base) { format!("{base}_{i}") } else { base };
            used.insert(name.clone());
            name
        })
        .collect()
}
