//! Чтение glTF, GLB и VRM: сетка, кожа, кости, морфы, материалы.
//!
//! Оси glTF — правые, модель смотрит в +Z, единица — метр. У MMD оси левые,
//! модель смотрит в −Z, единица — 8 см: Z меняет знак, обход граней — тоже.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use gltf::accessor::DataType;
use gltf::buffer::Source as BufferSource;
use gltf::mesh::Mode;

use crate::mesh::{Imported, MeshFile, MeshMaterial};

/// Единиц MMD в метре.
pub(crate) const PER_METRE: f32 = 12.5;

type Matrix = [[f32; 4]; 4];
const IDENTITY: Matrix = [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]];

/// Произведение матриц, записанных по столбцам.
fn multiply(a: &Matrix, b: &Matrix) -> Matrix {
    std::array::from_fn(|column| std::array::from_fn(|row| (0..4).map(|k| a[k][row] * b[column][k]).sum()))
}

fn apply(m: &Matrix, v: [f32; 3], w: f32) -> [f32; 3] {
    std::array::from_fn(|row| m[0][row] * v[0] + m[1][row] * v[1] + m[2][row] * v[2] + m[3][row] * w)
}

/// Матрица для нормалей (алгебраические дополнения) и зеркалит ли исходная:
/// отрицательный масштаб меняет обход граней.
fn for_normals(m: &Matrix) -> (Matrix, bool) {
    let cross = |a: [f32; 4], b: [f32; 4]| [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0], 0.0];
    let columns = [cross(m[1], m[2]), cross(m[2], m[0]), cross(m[0], m[1])];
    let mirrors = (0..3).map(|k| m[0][k] * columns[0][k]).sum::<f32>() < 0.0;
    let [x, y, z] = columns.map(|c| c.map(|v| if mirrors { -v } else { v }));
    ([x, y, z, IDENTITY[3]], mirrors)
}

/// Числа массива подряд. Все размеры и границы проверяются: файл может врать.
fn numbers(buffers: &[Vec<u8>], accessor: &gltf::Accessor<'_>) -> Option<Vec<f64>> {
    const MOST: usize = 1 << 28;
    let (kind, width) = (accessor.data_type(), accessor.dimensions().multiplicity());
    let total = accessor.count().checked_mul(width).filter(|n| *n <= MOST)?;
    let read = |view: &gltf::buffer::View<'_>, offset: usize, count: usize, kind: DataType, width: usize| -> Option<Vec<f64>> {
        let data = buffers.get(view.buffer().index())?;
        let data = data.get(view.offset()..view.offset().checked_add(view.length())?)?;
        let size = kind.size();
        let stride = view.stride().unwrap_or(size * width);
        if count == 0 {
            return Some(Vec::new());
        }
        if stride < size * width
            || count > data.len()
            || (count - 1).checked_mul(stride)?.checked_add(offset)?.checked_add(size * width)? > data.len()
        {
            return None;
        }
        let number = |at: usize| {
            let b = &data[at..at + size];
            match kind {
                DataType::I8 => f64::from(b[0].cast_signed()),
                DataType::U8 => f64::from(b[0]),
                DataType::I16 => f64::from(i16::from_le_bytes([b[0], b[1]])),
                DataType::U16 => f64::from(u16::from_le_bytes([b[0], b[1]])),
                DataType::U32 => f64::from(u32::from_le_bytes([b[0], b[1], b[2], b[3]])),
                DataType::F32 => f64::from(f32::from_le_bytes([b[0], b[1], b[2], b[3]])),
            }
        };
        Some((0..count).flat_map(|i| (0..width).map(move |k| offset + i * stride + k * size)).map(number).collect())
    };
    let mut out = match accessor.view() {
        Some(view) => read(&view, accessor.offset(), accessor.count(), kind, width)?,
        None => vec![0.0; total],
    };
    if let Some(sparse) = accessor.sparse() {
        let (places, values) = (sparse.indices(), sparse.values());
        let index = match places.index_type() {
            gltf::accessor::sparse::IndexType::U8 => DataType::U8,
            gltf::accessor::sparse::IndexType::U16 => DataType::U16,
            gltf::accessor::sparse::IndexType::U32 => DataType::U32,
        };
        let at = read(&places.view(), places.offset(), sparse.count(), index, 1)?;
        let values = read(&values.view(), values.offset(), sparse.count(), kind, width)?;
        for (at, value) in at.iter().zip(values.chunks(width)) {
            let from = *at as usize * width;
            out.get_mut(from..from + width)?.copy_from_slice(value);
        }
    }
    let most = match kind {
        _ if !accessor.normalized() => 1.0,
        DataType::I8 => 127.0,
        DataType::U8 => 255.0,
        DataType::I16 => 32767.0,
        DataType::U16 => 65535.0,
        DataType::U32 | DataType::F32 => 1.0,
    };
    if most != 1.0 {
        out.iter_mut().for_each(|v| *v = (*v / most).max(-1.0));
    }
    Some(out)
}

/// Массив из строк по `N` чисел; `None`, если в файле он другой ширины.
fn rows<const N: usize>(buffers: &[Vec<u8>], accessor: Option<gltf::Accessor<'_>>) -> Option<Vec<[f32; N]>> {
    let accessor = accessor.filter(|a| a.dimensions().multiplicity() == N)?;
    let numbers = numbers(buffers, &accessor)?;
    Some(numbers.as_chunks::<N>().0.iter().map(|row| row.map(|v| v as f32)).collect())
}

pub fn is_glb(data: &[u8]) -> bool {
    data.starts_with(b"glTF")
}

/// Содержимое ссылки `data:…;base64,…`.
fn inline(uri: &str) -> Option<Vec<u8>> {
    let (_, text) = uri.strip_prefix("data:")?.split_once(";base64,")?;
    let (mut out, mut bits, mut have) = (Vec::with_capacity(text.len() / 4 * 3), 0u32, 0);
    for c in text.bytes().take_while(|c| *c != b'=') {
        let value = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => return None,
        };
        (bits, have) = (bits << 6 | u32::from(value), have + 6);
        if have >= 8 {
            have -= 8;
            out.push((bits >> have) as u8);
        }
    }
    Some(out)
}

/// Имя файла из ссылки: `%20` и подобное раскрывается.
fn file_of(uri: &str) -> String {
    let (bytes, mut out, mut at) = (uri.as_bytes(), Vec::new(), 0);
    while at < bytes.len() {
        let code = (bytes[at] == b'%').then(|| bytes.get(at + 1..at + 3)).flatten();
        match code.and_then(|c| std::str::from_utf8(c).ok()).and_then(|c| u8::from_str_radix(c, 16).ok()) {
            Some(byte) => (out.push(byte), at += 3).1,
            None => (out.push(bytes[at]), at += 1).1,
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

struct Reader<'a> {
    buffers: &'a [Vec<u8>],
    mesh: MeshFile,
    files: Vec<(String, Vec<u8>)>,
    notes: Vec<String>,
    /// Материал файла → материал модели.
    materials: HashMap<Option<usize>, usize>,
    /// Узел файла → кость модели.
    bones: HashMap<usize, usize>,
    globals: HashMap<usize, Matrix>,
    /// Морфы: сетка и номер цели → морф модели.
    morphs: HashMap<(usize, usize), usize>,
    /// Модель смотрит в −Z ещё в файле (VRM 0.x): её надо повернуть кругом.
    turned: bool,
    /// Узлы, уже пройденные в этом проходе: испорченный файл может замкнуть их в кольцо.
    seen: HashSet<usize>,
    images: &'a [gltf::json::Image],
    /// Участки данных: буфер, начало, длина.
    views: Vec<(usize, usize, usize)>,
    skipped: usize,
}

impl Reader<'_> {
    fn place(&self, v: [f32; 3]) -> [f32; 3] {
        if self.turned { [-v[0], v[1], v[2]] } else { [v[0], v[1], -v[2]] }
    }

    fn material(&mut self, material: &gltf::Material<'_>) -> usize {
        if let Some(have) = self.materials.get(&material.index()) {
            return *have;
        }
        let look = material.pbr_metallic_roughness();
        let color = look.base_color_factor();
        let number = self.mesh.materials.len() + 1;
        let texture = look.base_color_texture().map(|t| self.texture(&t.texture().source())).unwrap_or_default();
        self.mesh.materials.push(MeshMaterial {
            name: material.name().map_or_else(|| format!("Материал {number}"), str::to_owned),
            diffuse: color,
            ambient: [color[0] * 0.5, color[1] * 0.5, color[2] * 0.5],
            power: 5.0,
            texture,
            ..MeshMaterial::default()
        });
        self.materials.insert(material.index(), number - 1);
        number - 1
    }

    fn texture(&mut self, image: &gltf::Image<'_>) -> String {
        let Some(source) = self.images.get(image.index()) else { return String::new() };
        let bytes = match (&source.uri, source.buffer_view) {
            (Some(uri), _) if !uri.starts_with("data:") => return file_of(uri).replace('/', "\\"),
            (Some(uri), _) => inline(uri),
            (None, Some(view)) => self
                .views
                .get(view.value())
                .and_then(|(buffer, from, length)| Some(self.buffers.get(*buffer)?.get(*from..from.checked_add(*length)?)?.to_vec())),
            (None, None) => None,
        };
        let Some(bytes) = bytes else {
            self.notes.push(format!("картинка №{} не читается", image.index()));
            return String::new();
        };
        crate::mesh::keep_picture(&mut self.files, image.name().unwrap_or_default(), image.index(), bytes)
    }

    fn walk(&mut self, node: &gltf::Node<'_>, above: &Matrix, bone: Option<usize>, pass: bool, depth: usize) {
        if depth > 512 || !self.seen.insert(node.index()) {
            return;
        }
        let global = multiply(above, &node.transform().matrix());
        let mut here = bone;
        if let Some(own) = self.bones.get(&node.index()).copied() {
            if !pass {
                let position = self.place(apply(&global, [0.0; 3], 1.0)).map(|v| v * PER_METRE);
                self.mesh.bones[own].1 = bone;
                self.mesh.bones[own].2 = position;
            }
            here = Some(own);
        }
        if pass {
            if let Some(mesh) = node.mesh() {
                self.read_mesh(&mesh, node.skin().as_ref(), &global, here);
            }
        } else {
            self.globals.insert(node.index(), global);
        }
        for child in node.children() {
            self.walk(&child, &global, here, pass, depth + 1);
        }
    }

    fn read_mesh(&mut self, mesh: &gltf::Mesh<'_>, skin: Option<&gltf::Skin<'_>>, global: &Matrix, bone: Option<usize>) {
        let buffers = self.buffers;
        // Кость и матрица «из сетки в мир» на каждую кость кожи.
        let joints: Vec<(Option<usize>, Matrix)> = skin.map_or_else(Vec::new, |skin| {
            let inverse: Vec<Matrix> = rows::<16>(buffers, skin.inverse_bind_matrices())
                .map(|list| list.iter().map(|m| std::array::from_fn(|c| std::array::from_fn(|r| m[c * 4 + r]))).collect())
                .unwrap_or_default();
            let whole = |(i, joint): (usize, gltf::Node<'_>)| {
                let place = self.globals.get(&joint.index()).copied().unwrap_or(IDENTITY);
                (self.bones.get(&joint.index()).copied(), multiply(&place, inverse.get(i).unwrap_or(&IDENTITY)))
            };
            skin.joints().enumerate().map(whole).collect()
        });
        let names: Vec<String> = mesh
            .extras()
            .as_ref()
            .and_then(|extras| serde_json::from_str::<serde_json::Value>(extras.get()).ok())
            .and_then(|extras| serde_json::from_value(extras.get("targetNames")?.clone()).ok())
            .unwrap_or_default();
        for primitive in mesh.primitives() {
            let find = |what: gltf::Semantic| primitive.get(&what);
            let Some(positions) = rows::<3>(buffers, find(gltf::Semantic::Positions)) else {
                self.skipped += 1;
                continue;
            };
            let mut weights: Vec<Vec<(usize, f32)>> = vec![Vec::new(); positions.len()];
            for set in 0..2 {
                let (joint_set, weight_set) = (gltf::Semantic::Joints(set), gltf::Semantic::Weights(set));
                if let (Some(numbers), Some(values)) = (rows::<4>(buffers, find(joint_set)), rows::<4>(buffers, find(weight_set))) {
                    for (own, (numbers, values)) in weights.iter_mut().zip(numbers.into_iter().zip(values)) {
                        let real = |(n, w): (f32, f32)| (w > 0.0 && (n as usize) < joints.len()).then_some((n as usize, w));
                        own.extend(numbers.into_iter().zip(values).filter_map(real));
                    }
                }
            }
            let matrices: Vec<Matrix> = weights
                .iter()
                .map(|list| {
                    let total: f32 = list.iter().map(|w| w.1).sum();
                    if total <= 0.0 {
                        return *global;
                    }
                    let mixed = |c: usize, r: usize| list.iter().map(|(j, w)| joints[*j].1[c][r] * w).sum::<f32>() / total;
                    std::array::from_fn(|c| std::array::from_fn(|r| mixed(c, r)))
                })
                .collect();
            let (base, uv_base, normal_base) = (self.mesh.positions.len(), self.mesh.uvs.len(), self.mesh.normals.len());
            for (p, m) in positions.iter().zip(&matrices) {
                let place = self.place(apply(m, *p, 1.0)).map(|v| v * PER_METRE);
                self.mesh.positions.push(place);
            }
            for list in &weights {
                let own: Vec<(usize, f32)> = list.iter().filter_map(|(j, w)| Some((joints[*j].0?, *w))).collect();
                // Деталь без кожи держится на кости, к которой подвешена.
                self.mesh.weights.push(if own.is_empty() { bone.map(|b| (b, 1.0)).into_iter().collect() } else { own });
            }
            if let Some(normals) = rows::<3>(buffers, find(gltf::Semantic::Normals)) {
                for (n, m) in normals.into_iter().zip(&matrices) {
                    let normal = self.place(apply(&for_normals(m).0, n, 0.0));
                    self.mesh.normals.push(normal);
                }
            }
            if let Some(uvs) = rows::<2>(buffers, find(gltf::Semantic::TexCoords(0))) {
                self.mesh.uvs.extend(uvs);
            }
            for (target, offsets) in primitive.morph_targets().enumerate() {
                let Some(offsets) = rows::<3>(buffers, offsets.positions()) else { continue };
                let list = &mut self.mesh.morphs;
                let morph = *self.morphs.entry((mesh.index(), target)).or_insert_with(|| {
                    let name = names.get(target).cloned().unwrap_or_else(|| format!("морф {}", list.len() + 1));
                    list.push((name, Vec::new()));
                    list.len() - 1
                });
                for (i, (offset, m)) in offsets.into_iter().zip(&matrices).enumerate() {
                    let moved = self.place(apply(m, offset, 0.0)).map(|v| v * PER_METRE);
                    if moved.iter().any(|v| v.abs() > 1e-6) {
                        self.mesh.morphs[morph].1.push((base + i, moved));
                    }
                }
            }
            let (uv_count, normal_count) = (self.mesh.uvs.len() - uv_base, self.mesh.normals.len() - normal_base);
            let corner = |i: u32| {
                let i = i as usize;
                (i < positions.len())
                    .then(|| (base + i, (i < uv_count).then_some(uv_base + i), (i < normal_count).then_some(normal_base + i)))
            };
            let order: Vec<u32> = match primitive.indices() {
                Some(indices) => numbers(buffers, &indices).unwrap_or_default().into_iter().map(|i| i as u32).collect(),
                None => (0..positions.len() as u32).collect(),
            };
            let triangles: Vec<[u32; 3]> = match primitive.mode() {
                Mode::Triangles => order.as_chunks::<3>().0.to_vec(),
                Mode::TriangleStrip => {
                    order.windows(3).enumerate().map(|(i, t)| if i % 2 == 0 { [t[0], t[1], t[2]] } else { [t[1], t[0], t[2]] }).collect()
                }
                Mode::TriangleFan => (1..order.len().saturating_sub(1)).map(|k| [order[0], order[k], order[k + 1]]).collect(),
                _ => {
                    self.skipped += 1;
                    continue;
                }
            };
            let material = self.material(&primitive.material());
            // Смена знака Z разворачивает грани; деталь, отражённая в самом файле, уже развёрнута.
            let straight = matrices.first().is_some_and(|m| for_normals(m).1);
            for [a, b, c] in triangles {
                let (first, last) = if straight { (a, c) } else { (c, a) };
                if let (Some(a), Some(b), Some(c)) = (corner(first), corner(b), corner(last)) {
                    self.mesh.triangles.push(([a, b, c], material));
                }
            }
        }
    }
}

/// Разобрать glTF или GLB. `folder` — где искать соседние файлы.
pub(crate) fn read(data: &[u8], name: &str, folder: &Path) -> Result<Imported, String> {
    // Проверка внутри библиотеки сама падает на испорченных номерах; для нас это просто негодный файл.
    let file = std::panic::catch_unwind(|| gltf::Gltf::from_slice(data)).map_err(|_| "файл glTF испорчен".to_owned())?;
    let file = file.map_err(|e| format!("файл glTF не разобран: {e}"))?;
    let mut buffers = Vec::new();
    for buffer in file.buffers() {
        let bytes = match buffer.source() {
            BufferSource::Bin => file.blob.clone(),
            BufferSource::Uri(uri) if uri.starts_with("data:") => inline(uri),
            BufferSource::Uri(uri) => std::fs::read(folder.join(file_of(uri))).ok(),
        };
        let bytes = bytes.filter(|b| b.len() >= buffer.length());
        buffers.push(bytes.ok_or_else(|| format!("нет данных glTF №{}: соседний файл .bin потерян или обрезан", buffer.index()))?);
    }
    let mut reader = Reader {
        buffers: &buffers,
        mesh: MeshFile { name: name.to_owned(), ..MeshFile::default() },
        files: Vec::new(),
        notes: Vec::new(),
        materials: HashMap::new(),
        bones: HashMap::new(),
        globals: HashMap::new(),
        morphs: HashMap::new(),
        turned: file.extensions_used().any(|e| e == "VRM"),
        seen: HashSet::new(),
        images: &file.as_json().images,
        views: file.views().map(|v| (v.buffer().index(), v.offset(), v.length())).collect(),
        skipped: 0,
    };
    let mut joints: Vec<gltf::Node<'_>> = file.skins().flat_map(|s| s.joints().collect::<Vec<_>>()).collect();
    joints.sort_by_key(gltf::Node::index);
    joints.dedup_by_key(|n| n.index());
    for joint in &joints {
        let title = joint.name().map_or_else(|| format!("bone_{}", joint.index()), str::to_owned);
        reader.bones.insert(joint.index(), reader.mesh.bones.len());
        reader.mesh.bones.push((title, None, [0.0; 3]));
    }
    let scene = file.default_scene().or_else(|| file.scenes().next()).ok_or("в файле glTF нет сцены")?;
    for pass in [false, true] {
        reader.seen.clear();
        scene.nodes().for_each(|node| reader.walk(&node, &IDENTITY, None, pass, 0));
    }
    if reader.mesh.positions.is_empty() {
        return Err("в файле glTF нет ни одной сетки".to_owned());
    }
    if reader.skipped > 0 {
        reader.notes.push(format!("частей сетки, которые не прочитать (линии, точки, сжатие Draco), пропущено: {}", reader.skipped));
    }
    Ok(Imported { pmx: reader.mesh.into_pmx(), notes: reader.notes, files: reader.files })
}
