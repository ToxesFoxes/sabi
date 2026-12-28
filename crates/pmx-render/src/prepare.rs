//! Подготовка модели к отрисовке на процессоре: сборка буферов и чтение
//! текстур. Видеокарта здесь не нужна, поэтому всё это можно делать в
//! фоновом потоке, не подвешивая окно.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::bones::{BoneInstance, BoneView, bone_handles};
use bytemuck::{Pod, Zeroable};
use glam::Vec3;
use mmd_format::pmx::{MaterialFlags, Pmx, SphereMode, Toon};

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct MeshVertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
    pub uv1: [f32; 4],
    pub edge_scale: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct LineVertex {
    pub position: [f32; 3],
    pub color: [f32; 4],
}

/// Картинка RGBA8 со всеми уровнями детализации, от полного размера до 1×1.
pub struct TextureImage {
    pub width: u32,
    pub height: u32,
    pub mips: Vec<Vec<u8>>,
}

/// Какую картинку использует материал.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum TextureKey {
    /// Номер в таблице текстур модели.
    File(usize),
    /// Стандартная toon-текстура MMD, 0..=9.
    SharedToon(u8),
    /// Картинка, которую дали готовой (`Renderer::give_texture`).
    Given(usize),
}

/// Чем рисуется материал: в PMX 2.1 вместо граней бывают точки и линии.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Strokes {
    #[default]
    Faces,
    /// Рёбра граней: пары номеров вершин.
    Lines(Vec<[u32; 2]>),
    /// Номера вершин подряд: точки ставятся в вершины граней.
    Points(Vec<std::ops::Range<u32>>),
}

impl Strokes {
    fn of(flags: MaterialFlags, faces: &[u32], vertices: usize) -> Self {
        let whole = |t: &&[u32; 3]| t.iter().all(|v| (*v as usize) < vertices);
        let triangles = faces.as_chunks::<3>().0.iter().filter(whole);
        // Точки важнее: так решает и прежний редактор, если отмечено и то и другое.
        if flags.contains(MaterialFlags::POINTS) {
            let mut corners: Vec<u32> = triangles.flatten().copied().collect();
            corners.sort_unstable();
            corners.dedup();
            return Self::Points(corners.chunk_by(|a, b| a + 1 == *b).map(|run| run[0]..run[run.len() - 1] + 1).collect());
        }
        if flags.contains(MaterialFlags::LINES) {
            let mut edges: Vec<[u32; 2]> = triangles
                .flat_map(|&[a, b, c]| [[a, b], [b, c], [c, a]])
                .map(|[a, b]| [a.min(b), a.max(b)])
                .filter(|[a, b]| a != b)
                .collect();
            edges.sort_unstable();
            edges.dedup();
            return Self::Lines(edges);
        }
        Self::Faces
    }
}

/// Всё, что отрисовщику нужно знать о материале.
#[derive(Clone, Debug, PartialEq)]
pub struct MaterialDesc {
    pub index_start: u32,
    pub index_count: u32,
    pub diffuse: [f32; 4],
    pub specular: [f32; 3],
    pub specular_power: f32,
    pub ambient: [f32; 3],
    pub edge_color: [f32; 4],
    pub edge_size: f32,
    pub double_sided: bool,
    pub strokes: Strokes,
    /// Доп. UV1 вершины — её цвет (PMX 2.1).
    pub vertex_color: bool,
    pub edge: bool,
    /// Тень на полу, тень на другие материалы, приём чужой тени.
    pub ground_shadow: bool,
    pub cast_shadow: bool,
    pub receive_shadow: bool,
    /// Участвует ли объект в собственной тени вообще: выключатель MMD у всей модели. Без него toon читается по точкам.
    pub shaded: bool,
    pub texture: Option<TextureKey>,
    pub sphere: Option<TextureKey>,
    /// 0 — нет, 1 — умножение, 2 — сложение, 3 — вторая текстура по доп. UV.
    pub sphere_mode: u32,
    pub toon: Option<TextureKey>,
    /// Окраска текстуры, сферы и toon морфами: у каждой множитель и добавка.
    pub tints: [[f32; 4]; 6],
    /// Свет считается, как у аксессуаров MMD: плавная светотень вместо toon.
    pub accessory: bool,
}

/// Картинки показаны как есть.
pub const NO_TINTS: [[f32; 4]; 6] = [[1.0; 4], [0.0; 4], [1.0; 4], [0.0; 4], [1.0; 4], [0.0; 4]];

impl MaterialDesc {
    pub fn texture_keys(&self) -> impl Iterator<Item = TextureKey> {
        [self.texture, self.sphere, self.toon].into_iter().flatten()
    }
}

pub struct PreparedModel {
    pub vertices: Vec<MeshVertex>,
    pub indices: Vec<u32>,
    /// Картинки для материалов; `None` — загрузить не удалось.
    pub textures: Vec<(TextureKey, Option<TextureImage>)>,
    pub materials: Vec<MaterialDesc>,
    pub(crate) bones: Vec<BoneInstance>,
    pub body_lines: Vec<LineVertex>,
    pub joint_lines: Vec<LineVertex>,
    pub bounds: (Vec3, Vec3),
    pub(crate) spheres: Vec<Option<(Vec3, f32)>>,
    /// Что не удалось загрузить и почему — для показа пользователю.
    pub problems: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct PrepareOptions {
    /// Папка со стандартными toon01.bmp..toon10.bmp из MikuMikuDance.
    /// Если её нет, вместо них берутся приближённые градиенты.
    pub shared_toon_dir: Option<PathBuf>,
    /// Наибольшая сторона текстуры; более крупные уменьшаются.
    pub max_texture_size: u32,
}

impl Default for PrepareOptions {
    fn default() -> Self {
        Self { shared_toon_dir: None, max_texture_size: 8192 }
    }
}

/// Описать материалы модели для отрисовки: диапазоны граней, цвета, текстуры.
/// Работает быстро и не читает файлы, поэтому вызывается после каждой правки.
pub fn describe_materials(pmx: &Pmx) -> Vec<MaterialDesc> {
    let index_len = if pmx.vertices.is_empty() { 0 } else { pmx.faces.len() / 3 * 3 };
    let file = |index: i32| usize::try_from(index).ok().filter(|i| *i < pmx.textures.len()).map(TextureKey::File);
    let mut cursor = 0usize;
    pmx.materials
        .iter()
        .map(|m| {
            let start = cursor.min(index_len);
            let wanted = usize::try_from(m.index_count).unwrap_or(0);
            let count = wanted.min(index_len - start) / 3 * 3;
            cursor = cursor.saturating_add(wanted);

            let sphere_mode = match m.sphere_mode {
                SphereMode::Multiply => 1,
                SphereMode::Add => 2,
                SphereMode::SubTexture => 3,
                SphereMode::None | SphereMode::Unknown(_) => 0,
            };
            let strokes = Strokes::of(m.flags, &pmx.faces[start..start + count], pmx.vertices.len());
            // Контур и тени есть только у граней.
            let solid = strokes == Strokes::Faces;
            MaterialDesc {
                index_start: start as u32,
                index_count: count as u32,
                diffuse: m.diffuse,
                specular: m.specular,
                specular_power: m.specular_power,
                ambient: m.ambient,
                edge_color: m.edge_color,
                edge_size: m.edge_size,
                double_sided: m.flags.contains(MaterialFlags::DOUBLE_SIDED),
                strokes,
                vertex_color: m.flags.contains(MaterialFlags::VERTEX_COLOR),
                edge: solid && m.flags.contains(MaterialFlags::EDGE),
                ground_shadow: solid && m.flags.contains(MaterialFlags::GROUND_SHADOW),
                cast_shadow: solid && m.flags.contains(MaterialFlags::CAST_SHADOW),
                receive_shadow: m.flags.contains(MaterialFlags::RECEIVE_SHADOW),
                shaded: true,
                texture: file(m.texture),
                sphere: if sphere_mode == 0 { None } else { file(m.sphere) },
                sphere_mode,
                toon: match m.toon {
                    Toon::Texture(i) => file(i),
                    Toon::Shared(n) => Some(TextureKey::SharedToon(n)),
                },
                tints: NO_TINTS,
                accessory: false,
            }
        })
        .collect()
}

/// Буферы вершин и граней для видеокарты.
pub fn geometry(pmx: &Pmx) -> (Vec<MeshVertex>, Vec<u32>) {
    let vertices: Vec<MeshVertex> = pmx
        .vertices
        .iter()
        .map(|v| MeshVertex { position: v.position, normal: v.normal, uv: v.uv, uv1: v.additional_uv[0], edge_scale: v.edge_scale })
        .collect();

    // Треугольник со ссылкой на несуществующую вершину заменяется вырожденным:
    // видеокарте нельзя отдавать индексы за пределами буфера.
    let vertex_count = vertices.len() as u32;
    let mut indices = Vec::with_capacity(pmx.faces.len());
    for tri in pmx.faces.as_chunks::<3>().0 {
        if tri.iter().all(|i| *i < vertex_count) {
            indices.extend_from_slice(tri);
        } else {
            indices.extend_from_slice(&[0, 0, 0]);
        }
    }
    if vertex_count == 0 {
        indices.clear();
    }
    (vertices, indices)
}

pub fn prepare(pmx: &Pmx, base_dir: &Path, options: &PrepareOptions) -> PreparedModel {
    let (vertices, indices) = geometry(pmx);

    let materials = describe_materials(pmx);
    let mut keys: Vec<TextureKey> = materials.iter().flat_map(MaterialDesc::texture_keys).collect();
    keys.sort();
    keys.dedup();
    let (loaded, problems) = load_textures(pmx, base_dir, options, &keys);
    let textures = keys.into_iter().zip(loaded).collect();

    PreparedModel {
        bones: bone_handles(pmx, &BoneView::default()).iter().map(BoneInstance::from).collect(),
        body_lines: crate::shapes::all_bodies(pmx),
        joint_lines: crate::shapes::all_joints(pmx),
        bounds: bounds(pmx, &indices),
        spheres: crate::gpu::bone_spheres(pmx),
        vertices,
        indices,
        textures,
        materials,
        problems,
    }
}

/// Габариты видимой части модели. Учитываются только вершины, входящие
/// в грани: в моделях встречаются забытые вершины и служебные кости далеко
/// в стороне, из-за которых камера отъезжала бы на километр.
pub fn bounds(pmx: &Pmx, indices: &[u32]) -> (Vec3, Vec3) {
    fn extent(points: impl Iterator<Item = [f32; 3]>) -> Option<(Vec3, Vec3)> {
        points.map(Vec3::from).filter(|p| p.is_finite()).fold(None, |acc, p| match acc {
            None => Some((p, p)),
            Some((min, max)) => Some((min.min(p), max.max(p))),
        })
    }
    let mut used = vec![false; pmx.vertices.len()];
    for &i in indices {
        used[i as usize] = true;
    }
    extent(pmx.vertices.iter().zip(&used).filter(|(_, used)| **used).map(|(v, _)| v.position))
        .or_else(|| extent(pmx.bones.iter().map(|b| b.position)))
        .unwrap_or((Vec3::new(-10.0, 0.0, -10.0), Vec3::new(10.0, 20.0, 10.0)))
}

// ───────────────────────────── текстуры ─────────────────────────────

fn load_textures(pmx: &Pmx, base_dir: &Path, options: &PrepareOptions, keys: &[TextureKey]) -> (Vec<Option<TextureImage>>, Vec<String>) {
    let results: Vec<Mutex<Option<TextureImage>>> = keys.iter().map(|_| Mutex::new(None)).collect();
    let problems = Mutex::new(Vec::new());
    let next = AtomicUsize::new(0);
    let workers = std::thread::available_parallelism().map_or(4, |n| n.get()).min(keys.len().max(1));

    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(key) = keys.get(i) else { break };
                    match load_texture(pmx, base_dir, options, *key) {
                        Ok(image) => *results[i].lock().unwrap() = Some(image),
                        Err(message) => problems.lock().unwrap().push((i, message)),
                    }
                }
            });
        }
    });

    let mut problems = problems.into_inner().unwrap();
    problems.sort();
    let images = results.into_iter().map(|m| m.into_inner().unwrap()).collect();
    (images, problems.into_iter().map(|(_, message)| message).collect())
}

/// Прочитать одну картинку с диска (или построить стандартный toon).
pub fn load_texture(pmx: &Pmx, base_dir: &Path, options: &PrepareOptions, key: TextureKey) -> Result<TextureImage, String> {
    match key {
        TextureKey::File(i) => {
            let Some(name) = pmx.textures.get(i) else {
                return Err(format!("текстура №{i} не существует"));
            };
            if name.is_empty() {
                return Err(format!("текстура №{i}: пустой путь"));
            }
            let relative: PathBuf = name.split(['\\', '/']).collect();
            decode_file(&locate(base_dir, &relative), options.max_texture_size).map_err(|e| format!("текстура №{i} «{name}»: {e}"))
        }
        TextureKey::SharedToon(n) => {
            if let Some(dir) = &options.shared_toon_dir {
                let path = dir.join(format!("toon{:02}.bmp", n as u32 + 1));
                if let Ok(image) = decode_file(&path, options.max_texture_size) {
                    return Ok(image);
                }
            }
            Ok(builtin_toon(n))
        }
        TextureKey::Given(n) => Err(format!("картинка №{n} не задана")),
    }
}

/// Путь к файлу; если точного совпадения нет, регистр букв не учитывается.
/// На Windows он и так не важен, поэтому авторы моделей его не соблюдают.
fn locate(base_dir: &Path, relative: &Path) -> PathBuf {
    let exact = base_dir.join(relative);
    if cfg!(windows) || exact.exists() {
        return exact;
    }
    let mut at = base_dir.to_owned();
    for part in relative.components() {
        let wanted = part.as_os_str().to_string_lossy().to_lowercase();
        let found =
            std::fs::read_dir(&at).into_iter().flatten().flatten().find(|e| e.file_name().to_string_lossy().to_lowercase() == wanted);
        at = found.map_or_else(|| at.join(part), |e| e.path());
    }
    at
}

/// Прочитать картинку любого из форматов, которые бывают у моделей, без уменьшения.
pub fn read_picture(path: &Path) -> Result<TextureImage, String> {
    decode_file(path, u32::MAX)
}

fn decode_file(path: &Path, max_size: u32) -> Result<TextureImage, String> {
    let bytes = std::fs::read(path).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => "файл не найден".to_owned(),
        _ => format!("не удалось прочитать файл ({e})"),
    })?;
    // Формат определяется по содержимому: у .sph и .spa внутри обычно BMP,
    // а расширение часто не соответствует тому, что лежит в файле.
    // У TGA сигнатуры нет, поэтому он пробуется последним.
    let image = image::load_from_memory(&bytes)
        .or_else(|first| image::load_from_memory_with_format(&bytes, image::ImageFormat::Tga).map_err(|_| first))
        .map_err(|e| format!("не удалось разобрать картинку ({e})"))?;
    let rgba = image.into_rgba8();
    let (width, height) = rgba.dimensions();
    if width == 0 || height == 0 {
        return Err("картинка нулевого размера".to_owned());
    }
    Ok(build_mips(width, height, rgba.into_raw(), max_size))
}

/// Стандартные toon MMD: 32 строки сверху вниз, от света к тени. Записаны изломы — строка и цвет, между ними цвет меняется ровно.
fn builtin_toon(n: u8) -> TextureImage {
    type Ramp = &'static [(u8, [u8; 3])];
    const WHITE: [u8; 3] = [255; 3];
    const GOLD: [u8; 3] = [255, 237, 97];
    const RAMPS: [Ramp; 7] = [
        &[(15, WHITE), (16, [205, 205, 205])],
        &[(15, WHITE), (16, [245, 225, 225])],
        &[(15, WHITE), (16, [154, 154, 154])],
        &[(15, WHITE), (16, [248, 239, 235])],
        &[(18, WHITE), (19, [255, 254, 254]), (21, [255, 246, 242]), (22, [255, 240, 234]), (24, [255, 233, 224]), (26, [255, 231, 221])],
        &[
            (7, GOLD),
            (8, [255, 238, 106]),
            (9, [255, 246, 175]),
            (10, [255, 254, 242]),
            (11, [255, 242, 138]),
            (12, GOLD),
            (22, [254, 235, 94]),
            (23, [238, 218, 69]),
            (24, [209, 187, 24]),
            (25, [197, 174, 6]),
            (26, [195, 172, 3]),
        ],
        &[(0, WHITE)],
    ];
    let ramp = RAMPS[(n as usize).min(6)];
    let (width, height) = (4u32, 32u32);
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height as u8 {
        let next = ramp.iter().position(|(row, _)| *row >= y).unwrap_or(ramp.len() - 1);
        let ((from, a), (to, b)) = (ramp[next.saturating_sub(1)], ramp[next]);
        let t = if to > from { ((y as f32 - from as f32) / (to - from) as f32).clamp(0.0, 1.0) } else { 1.0 };
        for _ in 0..width {
            pixels.extend((0..3).map(|c| (a[c] as f32 + (b[c] as f32 - a[c] as f32) * t).round() as u8));
            pixels.push(255);
        }
    }
    TextureImage { width, height, mips: vec![pixels] }
}

/// Построить цепочку уровней детализации, начиная с первого, который
/// помещается в `max_size`.
fn build_mips(mut width: u32, mut height: u32, mut pixels: Vec<u8>, max_size: u32) -> TextureImage {
    while width.max(height) > max_size.max(1) {
        (width, height, pixels) = halve(width, height, &pixels);
    }
    let (base_width, base_height) = (width, height);
    let mut mips = Vec::new();
    while width > 1 || height > 1 {
        let (w, h, smaller) = halve(width, height, &pixels);
        mips.push(pixels);
        (width, height, pixels) = (w, h, smaller);
    }
    mips.push(pixels);
    TextureImage { width: base_width, height: base_height, mips }
}

/// Уменьшить вдвое усреднением блоков 2×2. Цвет взвешивается по прозрачности,
/// иначе вокруг прозрачных участков на мелких уровнях появляется тёмная кайма.
fn halve(width: u32, height: u32, src: &[u8]) -> (u32, u32, Vec<u8>) {
    let (w, h) = ((width / 2).max(1), (height / 2).max(1));
    let mut out = Vec::with_capacity((w * h * 4) as usize);
    let at = |x: u32, y: u32| {
        let i = ((y.min(height - 1) * width + x.min(width - 1)) * 4) as usize;
        [src[i] as u32, src[i + 1] as u32, src[i + 2] as u32, src[i + 3] as u32]
    };
    for y in 0..h {
        for x in 0..w {
            let block = [at(2 * x, 2 * y), at(2 * x + 1, 2 * y), at(2 * x, 2 * y + 1), at(2 * x + 1, 2 * y + 1)];
            let alpha: u32 = block.iter().map(|p| p[3]).sum();
            for c in 0..3 {
                // При полностью прозрачном блоке веса нулевые — берётся простое среднее.
                let weighted = block.iter().map(|p| p[c] * p[3]).sum::<u32>();
                let plain = block.iter().map(|p| p[c]).sum::<u32>() / 4;
                let value = (weighted + alpha / 2).checked_div(alpha).unwrap_or(plain);
                out.push(value as u8);
            }
            out.push(((alpha + 2) / 4) as u8);
        }
    }
    (w, h, out)
}

/// Грани без скрытых и новые границы материалов в них.
pub fn visible_faces(pmx: &Pmx, hidden: &[bool]) -> (Vec<u32>, Vec<std::ops::Range<u32>>) {
    let (_, indices) = geometry(pmx);
    let (mut kept, mut ranges) = (Vec::with_capacity(indices.len()), Vec::new());
    for m in describe_materials(pmx) {
        let start = kept.len() as u32;
        for at in (m.index_start..m.index_start + m.index_count).step_by(3) {
            if !hidden.get(at as usize / 3).copied().unwrap_or(false) {
                kept.extend_from_slice(&indices[at as usize..at as usize + 3]);
            }
        }
        ranges.push(start..kept.len() as u32);
    }
    (kept, ranges)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mip_chain_ends_at_one_pixel_and_respects_the_size_limit() {
        let image = build_mips(64, 16, vec![255; 64 * 16 * 4], 32);
        assert_eq!((image.width, image.height), (32, 8));
        let sizes: Vec<usize> = image.mips.iter().map(|m| m.len() / 4).collect();
        assert_eq!(sizes, vec![32 * 8, 16 * 4, 8 * 2, 4, 2, 1]);
    }

    #[test]
    fn transparent_pixels_do_not_darken_their_neighbours() {
        // Один непрозрачный красный пиксель и три прозрачных чёрных.
        let src = [255, 0, 0, 255, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        let (_, _, out) = halve(2, 2, &src);
        assert_eq!(out, vec![255, 0, 0, 64]);
    }

    #[test]
    fn triangles_with_missing_vertices_are_neutralised() {
        let mut pmx = Pmx::default();
        pmx.vertices.resize(3, Default::default());
        pmx.faces = vec![0, 1, 2, 0, 1, 9, 2, 1, 0];
        pmx.materials.push(mmd_format::pmx::Material { index_count: 6, ..Default::default() });
        pmx.materials.push(mmd_format::pmx::Material { index_count: 300, texture: 5, ..Default::default() });
        let model = prepare(&pmx, Path::new("."), &PrepareOptions::default());
        assert_eq!(model.indices, vec![0, 1, 2, 0, 0, 0, 2, 1, 0]);
        assert_eq!((model.materials[0].index_start, model.materials[0].index_count), (0, 6));
        // Второй материал заявляет больше граней, чем есть в модели.
        assert_eq!((model.materials[1].index_start, model.materials[1].index_count), (6, 3));
        assert!(model.materials[1].texture.is_none());
    }
}

#[cfg(test)]
mod toon_tests {
    use super::*;

    #[test]
    fn shared_toons_have_the_shades_of_mmd() {
        let row = |n, y: usize| {
            let image = builtin_toon(n);
            <[u8; 3]>::try_from(&image.mips[0][y * 16..][..3]).unwrap()
        };
        assert_eq!([row(0, 15), row(0, 16), row(0, 31)], [[255; 3], [205; 3], [205; 3]]);
        assert_eq!([row(1, 31), row(2, 31), row(3, 31)], [[245, 225, 225], [154; 3], [248, 239, 235]]);
        assert_eq!([row(4, 10), row(4, 23), row(4, 31)], [[255; 3], [255, 237, 229], [255, 231, 221]]);
        assert_eq!([row(5, 0), row(5, 10), row(5, 31)], [[255, 237, 97], [255, 254, 242], [195, 172, 3]]);
        assert_eq!([row(6, 31), row(9, 31)], [[255; 3]; 2]);
    }
}
