//! Деформация модели по готовой позе: морфы вершин и UV, затем привязка
//! вершин к костям.

use glam::{Mat3, Mat4, Quat, Vec3};
use mmd_format::pmx::{Material, MaterialOp, MorphOffsets, Pmx, Skinning};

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

fn deform_vertex(skinning: &Skinning, skin: &[Mat4], position: Vec3, normal: Vec3) -> (Vec3, Vec3) {
    let blended = match *skinning {
        Skinning::Bdef1 { bone } => bone_matrix(skin, bone),
        Skinning::Bdef2 { bones, weight } => bone_matrix(skin, bones[0]) * weight + bone_matrix(skin, bones[1]) * (1.0 - weight),
        Skinning::Bdef4 { bones, weights } | Skinning::Qdef { bones, weights } => {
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

/// Материалы с учётом материальных морфов. Меняются цвета и контур;
/// окраска текстур морфами не учитывается.
pub fn morphed_materials(pmx: &Pmx, pose: &Pose) -> Vec<Material> {
    let mut materials = pmx.materials.clone();
    for (morph, &weight) in pmx.morphs.iter().zip(&pose.morph_weights) {
        let (MorphOffsets::Material(offsets), true) = (&morph.offsets, weight != 0.0) else { continue };
        for offset in offsets {
            // Смещение с номером -1 относится ко всем материалам.
            let targets = match usize::try_from(offset.material) {
                Ok(index) if index < materials.len() => index..index + 1,
                Ok(_) => continue,
                Err(_) => 0..materials.len(),
            };
            for material in &mut materials[targets] {
                let blend = |value: &mut f32, by: f32| match offset.op {
                    MaterialOp::Add => *value += by * weight,
                    // Умножение на вес 0 не меняет ничего, на вес 1 — умножает на значение морфа.
                    MaterialOp::Multiply | MaterialOp::Unknown(_) => *value *= 1.0 + (by - 1.0) * weight,
                };
                for i in 0..4 {
                    blend(&mut material.diffuse[i], offset.diffuse[i]);
                    blend(&mut material.edge_color[i], offset.edge_color[i]);
                }
                for i in 0..3 {
                    blend(&mut material.specular[i], offset.specular[i]);
                    blend(&mut material.ambient[i], offset.ambient[i]);
                }
                blend(&mut material.specular_power, offset.specular_power);
                blend(&mut material.edge_size, offset.edge_size);
            }
        }
    }
    materials
}
