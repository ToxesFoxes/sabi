//! Деформация модели по готовой позе: морфы вершин и UV, затем привязка
//! вершин к костям.

use glam::{Mat3, Mat4, Quat, Vec3, Vec4};
use mmd_format::pmx::{Material, MaterialOffset, MaterialOp, MorphOffsets, Pmx, Skinning};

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
/// объёма, поэтому скрученная рука не сжимается в «фантик».
fn deform_dual(bones: [i32; 4], weights: [f32; 4], skin: &[Mat4], position: Vec3, normal: Vec3) -> (Vec3, Vec3) {
    let (mut real, mut dual) = (Vec4::ZERO, Vec4::ZERO);
    for (bone, weight) in bones.into_iter().zip(weights).filter(|(_, w)| *w != 0.0) {
        let matrix = bone_matrix(skin, bone);
        let turn = Quat::from_mat4(&matrix);
        let shift = Quat::from_vec4(matrix.w_axis.truncate().extend(0.0)) * turn;
        // Кватернионы q и −q — один и тот же поворот: складывать надо ближние.
        let weight = if real.dot(Vec4::from(turn)) < 0.0 { -weight } else { weight };
        real += Vec4::from(turn) * weight;
        dual += Vec4::from(shift) * 0.5 * weight;
    }
    let length = real.length();
    if length < 1e-6 {
        return (position, normal);
    }
    let turn = Quat::from_vec4(real / length);
    let shift = Quat::from_vec4(dual / length) * turn.conjugate();
    (turn * position + Vec3::new(shift.x, shift.y, shift.z) * 2.0, (turn * normal).normalize_or_zero())
}

fn deform_vertex(skinning: &Skinning, skin: &[Mat4], position: Vec3, normal: Vec3) -> (Vec3, Vec3) {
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
            sum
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
            let rotation = Mat3::from_quat(Quat::from_mat4(&m0).slerp(Quat::from_mat4(&m1), w1));
            let moved = rotation * (position - centre) + m0.transform_point3(c0) * w0 + m1.transform_point3(c1) * w1;
            return (moved, (rotation * normal).normalize_or_zero());
        }
    };
    (blended.transform_point3(position), blended.transform_vector3(normal).normalize_or_zero())
}

/// Рассчитать вершины модели в позе.
pub fn deform(pmx: &Pmx, pose: &Pose) -> Vec<Deformed> {
    let mut out: Vec<Deformed> =
        pmx.vertices.iter().map(|v| Deformed { position: v.position, normal: v.normal, uv: v.uv, uv1: v.additional_uv[0] }).collect();

    // Морфы меняют вершины ещё в исходной позе.
    for (morph, &weight) in pmx.morphs.iter().zip(&pose.morph_weights) {
        if weight == 0.0 {
            continue;
        }
        match &morph.offsets {
            MorphOffsets::Vertex(offsets) => {
                for offset in offsets {
                    if let Some(vertex) = out.get_mut(offset.vertex as usize) {
                        for axis in 0..3 {
                            vertex.position[axis] += offset.offset[axis] * weight;
                        }
                    }
                }
            }
            MorphOffsets::Uv { channel, offsets } if *channel <= 1 => {
                for offset in offsets {
                    let Some(vertex) = out.get_mut(offset.vertex as usize) else { continue };
                    if *channel == 0 {
                        vertex.uv[0] += offset.offset[0] * weight;
                        vertex.uv[1] += offset.offset[1] * weight;
                    } else {
                        for axis in 0..4 {
                            vertex.uv1[axis] += offset.offset[axis] * weight;
                        }
                    }
                }
            }
            _ => {}
        }
    }

    // Привязка к костям — самая тяжёлая часть, поэтому она делится между ядрами процессора.
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).min(16);
    let chunk = out.len().div_ceil(threads).max(1024);
    std::thread::scope(|scope| {
        for (deformed, source) in out.chunks_mut(chunk).zip(pmx.vertices.chunks(chunk)) {
            scope.spawn(move || {
                for (vertex, original) in deformed.iter_mut().zip(source) {
                    let (position, normal) =
                        deform_vertex(&original.skinning, &pose.skin, Vec3::from(vertex.position), Vec3::from(vertex.normal));
                    // Битая привязка не должна давать нечисловых координат: вершина остаётся на месте.
                    if position.is_finite() {
                        vertex.position = position.into();
                        vertex.normal = normal.into();
                    }
                }
            });
        }
    });
    out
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
    let mut changes = vec![([1.0f32; VALUES], [0.0f32; VALUES]); pmx.materials.len()];
    for (morph, &weight) in pmx.morphs.iter().zip(&pose.morph_weights) {
        let (MorphOffsets::Material(offsets), true) = (&morph.offsets, weight != 0.0) else { continue };
        for offset in offsets {
            // Смещение с номером -1 относится ко всем материалам.
            let targets = match usize::try_from(offset.material) {
                Ok(index) if index < changes.len() => index..index + 1,
                Ok(_) => continue,
                Err(_) => 0..changes.len(),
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
