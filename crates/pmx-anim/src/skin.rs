//! Деформация модели по готовой позе: морфы вершин и UV, затем привязка
//! вершин к костям.

use std::collections::HashMap;

use glam::{Mat3, Mat4, Quat, Vec3, Vec4};
use rayon::prelude::*;

use mmd_format::pmx::{Material, MaterialOffset, MaterialOp, MorphOffsets, Pmx, Skinning, Vertex};

use crate::rig::Pose;

/// Вершина после деформации.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Deformed {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
    pub uv1: [f32; 4],
}

fn bone_matrix(skin: &[Mat4], bone: i32) -> Mat4 {
    usize::try_from(bone).ok().and_then(|i| skin.get(i)).copied().unwrap_or(Mat4::IDENTITY)
}

/// Привязка двойными кватернионами: повороты костей смешиваются без потери
/// объёма, поэтому скрученная рука не сжимается в «фантик». Размер костей смешивается отдельно от поворота.
fn deform_dual(bones: [i32; 4], weights: [f32; 4], skin: &[Mat4], position: Vec3, normal: Vec3) -> (Vec3, Vec3) {
    let (mut real, mut dual, mut size, mut whole) = (Vec4::ZERO, Vec4::ZERO, Vec3::ZERO, 0.0);
    let mut first = None;
    for (bone, weight) in bones.into_iter().zip(weights).filter(|(_, w)| *w != 0.0) {
        let (own, turn, place) = parted_askew(&bone_matrix(skin, bone));
        let shift = Quat::from_vec4(place.extend(0.0)) * turn;
        (size, whole) = (size + own * weight, whole + weight);
        // Кватернионы q и −q — один и тот же поворот: складывать надо те, что ближе к первому.
        let weight = if first.get_or_insert(turn).dot(turn) < 0.0 { -weight } else { weight };
        real += Vec4::from(turn) * weight;
        dual += Vec4::from(shift) * 0.5 * weight;
    }
    let length = real.length();
    if length < 1e-6 {
        return (position, normal);
    }
    let size = if size == Vec3::splat(whole) { Vec3::ONE } else { size / whole };
    let turn = Quat::from_vec4(real / length);
    let shift = Quat::from_vec4(dual / length) * turn.conjugate();
    (turn * (position * size) + Vec3::new(shift.x, shift.y, shift.z) * 2.0, (turn * (normal * size)).normalize_or_zero())
}

/// Размер, поворот и сдвиг матрицы кости.
fn parted(m: &Mat4) -> (Vec3, Quat, Vec3) {
    let size = Vec3::new(m.x_axis.truncate().length(), m.y_axis.truncate().length(), m.z_axis.truncate().length());
    if (size - Vec3::ONE).abs().max_element() < 1e-4 {
        return (Vec3::ONE, Quat::from_mat4(m), m.w_axis.truncate());
    }
    if size.min_element() < 1e-6 { (size, Quat::IDENTITY, m.w_axis.truncate()) } else { m.to_scale_rotation_translation() }
}

/// То же для QDEF. Под неравно растянутым родителем оси кости стоят не под прямым углом, и один поворот из них
/// не следует: берётся тот, что выходит в PMX Editor из её осей, сделанных единичными. Его длина бывает не единица.
fn parted_askew(m: &Mat4) -> (Vec3, Quat, Vec3) {
    let (size, turn, place) = parted(m);
    if size == Vec3::ONE || size.min_element() < 1e-6 {
        return (size, turn, place);
    }
    let [x, y, z] = [m.x_axis.truncate() / size.x, m.y_axis.truncate() / size.y, m.z_axis.truncate() / size.z];
    let (trace, most) = (x.x + y.y + z.z, x.x.max(y.y).max(z.z));
    let root = |square: f32| (1.0 + square).max(1e-12).sqrt() * 2.0;
    let turn = if trace > 0.0 {
        let s = root(trace);
        Quat::from_xyzw((y.z - z.y) / s, (z.x - x.z) / s, (x.y - y.x) / s, s / 4.0)
    } else if x.x == most {
        let s = root(x.x - y.y - z.z);
        Quat::from_xyzw(s / 4.0, (x.y + y.x) / s, (z.x + x.z) / s, (y.z - z.y) / s)
    } else if y.y == most {
        let s = root(y.y - x.x - z.z);
        Quat::from_xyzw((x.y + y.x) / s, s / 4.0, (y.z + z.y) / s, (z.x - x.z) / s)
    } else {
        let s = root(z.z - x.x - y.y);
        Quat::from_xyzw((z.x + x.z) / s, (y.z + z.y) / s, s / 4.0, (x.y - y.x) / s)
    };
    (size, turn, place)
}

/// Точка сгиба SDEF, какой её считает PMX Editor, открывая «Трансформации»: ближайшая к вершине на прямой между костями.
pub fn centred(pmx: &Pmx, skinning: Skinning, position: [f32; 3]) -> Skinning {
    let Skinning::Sdef { bones, weight, r0, r1, .. } = skinning else { return skinning };
    let [Some(from), Some(to)] = bones.map(|b| pmx.bones.get(usize::try_from(b).ok()?)).map(|b| b.map(|b| Vec3::from(b.position))) else {
        return skinning;
    };
    let way = (to - from).normalize_or_zero();
    Skinning::Sdef { bones, weight, c: (from + way * way.dot(Vec3::from(position) - from)).into(), r0, r1 }
}

/// Место и нормаль одной вершины по матрицам костей, как их даёт `Pose::skin`. `even` — делить на сумму четырёх
/// весов, если она не единица: так делает PMX Editor.
pub fn skin_vertex(skinning: &Skinning, skin: &[Mat4], sdef_scale: bool, even: bool, position: Vec3, normal: Vec3) -> (Vec3, Vec3) {
    let blended = match *skinning {
        Skinning::Bdef1 { bone } => bone_matrix(skin, bone),
        Skinning::Bdef2 { bones, weight } => bone_matrix(skin, bones[0]) * weight + bone_matrix(skin, bones[1]) * (1.0 - weight),
        Skinning::Qdef { bones, weights } => return deform_dual(bones, weights, skin, position, normal),
        Skinning::Bdef4 { bones, weights } => {
            let mut sum = Mat4::ZERO;
            for (bone, weight) in bones.into_iter().zip(weights) {
                if weight != 0.0 {
                    sum += bone_matrix(skin, bone) * weight;
                }
            }
            let whole = sum.w_axis.w;
            if even && whole != 0.0 { sum * whole.recip() } else { sum }
        }
        Skinning::Sdef { bones, weight, c, r0, r1 } => {
            // Сферическая привязка: вершина вращается вокруг центра сгиба
            // усреднённым поворотом двух костей, а не «сплющивается», как при
            // простом смешивании матриц.
            let (m0, m1) = (bone_matrix(skin, bones[0]), bone_matrix(skin, bones[1]));
            let (w0, w1) = (weight, 1.0 - weight);
            let (centre, r0, r1) = (Vec3::from(c), Vec3::from(r0), Vec3::from(r1));
            let shared = r0 * w0 + r1 * w1;
            let c0 = (centre + (centre + r0 - shared)) * 0.5;
            let c1 = (centre + (centre + r1 - shared)) * 0.5;
            // Повороты берутся без размера костей: растянутая матрица поворотом не является.
            let ((s0, q0, _), (s1, q1, _)) = (parted(&m0), parted(&m1));
            let rotation = Mat3::from_quat(q0.slerp(q1, w1));
            let arm = if sdef_scale { (position - centre) * (s0 * w0 + s1 * w1) } else { position - centre };
            let moved = rotation * arm + m0.transform_point3(c0) * w0 + m1.transform_point3(c1) * w1;
            return (moved, (rotation * normal).normalize_or_zero());
        }
    };
    (blended.transform_point3(position), blended.transform_vector3(normal).normalize_or_zero())
}

/// Меньшие куски работы дороже раздавать ядрам, чем считать.
const PIECE: usize = 2048;

/// Рассчитать вершины модели в позе.
pub fn deform(pmx: &Pmx, pose: &Pose) -> Vec<Deformed> {
    let mut out = Vec::new();
    deform_into(pmx, pose, &mut out, |_, vertex| vertex);
    out
}

/// То же сразу в готовом для показа виде: `make` получает номер вершины и саму вершину.
/// Список переиспользуется: у больших моделей новая память на каждый кадр дороже самого счёта.
pub fn deform_into<T: Send>(pmx: &Pmx, pose: &Pose, out: &mut Vec<T>, make: impl Fn(usize, Deformed) -> T + Sync) {
    let skinned = |i: usize, mut vertex: Deformed| {
        let Vertex { skinning, position, .. } = pmx.vertices[i];
        let skinning = if pose.editor { centred(pmx, skinning, position) } else { skinning };
        let (position, normal) =
            skin_vertex(&skinning, &pose.skin, pose.sdef_scale, pose.editor, Vec3::from(vertex.position), Vec3::from(vertex.normal));
        // Битая привязка не должна давать нечисловых координат: вершина остаётся на месте.
        if position.is_finite() {
            vertex.position = position.into();
            vertex.normal = normal.into();
        }
        make(i, vertex)
    };
    let rest = |i: usize| {
        let v = &pmx.vertices[i];
        Deformed { position: v.position, normal: v.normal, uv: v.uv, uv1: v.additional_uv[0] }
    };
    (0..pmx.vertices.len()).into_par_iter().with_min_len(PIECE).map(|i| skinned(i, rest(i))).collect_into_vec(out);

    // Морфы меняют вершины ещё в исходной позе. Тронутых мало, и они считаются заново.
    let mut touched: HashMap<usize, Deformed> = HashMap::new();
    for (morph, &weight) in pmx.morphs.iter().zip(&pose.morph_weights).filter(|(_, w)| **w != 0.0) {
        match &morph.offsets {
            MorphOffsets::Vertex(offsets) => {
                for offset in offsets.iter().filter(|o| (o.vertex as usize) < pmx.vertices.len()) {
                    let vertex = touched.entry(offset.vertex as usize).or_insert_with_key(|i| rest(*i));
                    for axis in 0..3 {
                        vertex.position[axis] += offset.offset[axis] * weight;
                    }
                }
            }
            MorphOffsets::Uv { channel, offsets } if *channel <= 1 => {
                for offset in offsets.iter().filter(|o| (o.vertex as usize) < pmx.vertices.len()) {
                    let vertex = touched.entry(offset.vertex as usize).or_insert_with_key(|i| rest(*i));
                    let to = if *channel == 0 { &mut vertex.uv[..] } else { &mut vertex.uv1[..] };
                    to.iter_mut().zip(offset.offset).for_each(|(value, by)| *value += by * weight);
                }
            }
            _ => {}
        }
    }
    for (i, vertex) in touched {
        out[i] = skinned(i, vertex);
    }
}

/// Окраска картинок материала морфами: множитель и добавка для текстуры, сферы и toon.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tints {
    pub texture: [[f32; 4]; 2],
    pub sphere: [[f32; 4]; 2],
    pub toon: [[f32; 4]; 2],
}

/// Все числа материала, которые меняют морфы, подряд.
const VALUES: usize = 28;

fn offset_values(o: &MaterialOffset) -> [f32; VALUES] {
    let mut all = [0.0; VALUES];
    all[..4].copy_from_slice(&o.diffuse);
    all[4..7].copy_from_slice(&o.specular);
    all[7] = o.specular_power;
    all[8..11].copy_from_slice(&o.ambient);
    all[11..15].copy_from_slice(&o.edge_color);
    all[15] = o.edge_size;
    all[16..20].copy_from_slice(&o.texture);
    all[20..24].copy_from_slice(&o.sphere);
    all[24..].copy_from_slice(&o.toon);
    all
}

/// Материалы и окраска их картинок с учётом материальных морфов. Сначала
/// собираются все умножения, потом все сложения, как в MMD: порядок морфов в
/// модели на результат не влияет.
pub fn morphed_materials(pmx: &Pmx, pose: &Pose) -> Vec<(Material, Tints)> {
    tinted_materials(pmx, pose.morph_weights.iter().copied().enumerate(), |material| material < 0)
}

/// То же по правилу PMX Editor: ко всем материалам относится только номер −1, а строка с −2 цель потеряла.
/// Морф, до которого вес дошёл и сам, и через группу, умножает дважды.
pub fn morphed_materials_strictly(pmx: &Pmx, pose: &Pose) -> Vec<(Material, Tints)> {
    let all = |material| material == -1;
    if pose.editor {
        return tinted_materials(pmx, pose.uses.iter().copied(), all);
    }
    tinted_materials(pmx, pose.morph_weights.iter().copied().enumerate(), all)
}

fn tinted_materials(pmx: &Pmx, uses: impl Iterator<Item = (usize, f32)>, all: impl Fn(i32) -> bool) -> Vec<(Material, Tints)> {
    let mut changes = vec![([1.0f32; VALUES], [0.0f32; VALUES]); pmx.materials.len()];
    for (morph, weight) in uses {
        let Some(MorphOffsets::Material(offsets)) = pmx.morphs.get(morph).map(|m| &m.offsets).filter(|_| weight != 0.0) else { continue };
        for offset in offsets {
            let targets = match usize::try_from(offset.material) {
                Ok(index) if index < changes.len() => index..index + 1,
                Err(_) if all(offset.material) => 0..changes.len(),
                _ => continue,
            };
            let values = offset_values(offset);
            for (multiply, add) in &mut changes[targets] {
                for (i, by) in values.iter().enumerate() {
                    match offset.op {
                        MaterialOp::Add => add[i] += by * weight,
                        // Умножение на вес 0 не меняет ничего, на вес 1 — умножает на значение морфа.
                        MaterialOp::Multiply | MaterialOp::Unknown(_) => multiply[i] *= 1.0 + (by - 1.0) * weight,
                    }
                }
            }
        }
    }
    let four = |all: &[f32; VALUES], at: usize| -> [f32; 4] { std::array::from_fn(|i| all[at + i]) };
    pmx.materials
        .iter()
        .zip(changes)
        .map(|(source, (multiply, add))| {
            let mut material = source.clone();
            let Material { diffuse, specular, specular_power, ambient, edge_color, edge_size, .. } = &mut material;
            let numbers = diffuse.iter_mut().chain(specular).chain([specular_power]).chain(ambient).chain(edge_color).chain([edge_size]);
            for (i, value) in numbers.enumerate() {
                *value = *value * multiply[i] + add[i];
            }
            let tint = |at| [four(&multiply, at), four(&add, at)];
            (material, Tints { texture: tint(16), sphere: tint(20), toon: tint(24) })
        })
        .collect()
}
