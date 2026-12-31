//! Готовые фигуры: плоскость, куб, сфера, цилиндр, тор, верёвка. Новая
//! фигура встаёт в конец списков вершин и граней.

use std::f32::consts::{PI, TAU};

use glam::Vec3;
use mmd_format::pmx::*;

use crate::Sections;

pub mod old;
pub mod text;

/// Разделы, которые меняет создание фигуры.
pub const SECTIONS: Sections = Sections::ALL;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Figure {
    Plane {
        width: f32,
        height: f32,
        columns: usize,
        rows: usize,
    },
    Cube {
        size: [f32; 3],
    },
    Sphere {
        radius: f32,
        slices: usize,
        stacks: usize,
    },
    /// Цилиндр; с разными радиусами — усечённый конус, с нулевым верхним — конус.
    Cylinder {
        bottom: f32,
        top: f32,
        height: f32,
        slices: usize,
        stacks: usize,
    },
    Torus {
        inner: f32,
        outer: f32,
        sides: usize,
        rings: usize,
    },
    /// Верёвка: цепочка плоских звеньев, висящая вниз, для мягкого тела.
    Rope {
        length: f32,
        segments: usize,
    },
}

impl Figure {
    pub fn name(&self) -> &'static str {
        match self {
            Figure::Plane { .. } => "плоскость",
            Figure::Cube { .. } => "куб",
            Figure::Sphere { .. } => "сфера",
            Figure::Cylinder { .. } => "цилиндр",
            Figure::Torus { .. } => "тор",
            Figure::Rope { .. } => "верёвка",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct FigureOptions {
    pub name: String,
    pub position: [f32; 3],
    /// Материал, в который встают грани; `None` — новый.
    pub material: Option<usize>,
    /// Своя кость в середине фигуры.
    pub bone: bool,
    /// Тело по размеру фигуры на этой кости (или без кости).
    pub body: bool,
    /// Мягкое тело на новом материале (PMX 2.1).
    pub soft_body: bool,
}

/// Что появилось.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Created {
    pub vertices: std::ops::Range<usize>,
    pub material: usize,
    pub bone: Option<usize>,
    pub body: Option<usize>,
    pub soft_body: Option<usize>,
}

#[derive(Default)]
struct Shape {
    points: Vec<(Vec3, Vec3, [f32; 2])>,
    faces: Vec<u32>,
}

impl Shape {
    /// Сетка `columns` × `rows` по функции от долей (u, v). Лицо — туда, куда смотрит нормаль.
    fn grid(&mut self, columns: usize, rows: usize, at: impl Fn(f32, f32) -> (Vec3, Vec3)) {
        let base = self.points.len() as u32;
        for row in 0..=rows {
            for column in 0..=columns {
                let (u, v) = (column as f32 / columns as f32, row as f32 / rows as f32);
                let (point, normal) = at(u, v);
                self.points.push((point, normal, [u, v]));
            }
        }
        let width = columns as u32 + 1;
        for row in 0..rows as u32 {
            for column in 0..columns as u32 {
                let a = base + row * width + column;
                for face in [[a, a + 1, a + width], [a + 1, a + width + 1, a + width]] {
                    self.face(face);
                }
            }
        }
    }

    /// Добавить грань, повернув обход так, чтобы она смотрела вдоль нормалей. Вырожденные пропускаются.
    fn face(&mut self, face: [u32; 3]) {
        let [a, b, c] = face.map(|i| self.points[i as usize]);
        let normal = (b.0 - a.0).cross(c.0 - a.0);
        if normal.length_squared() < 1e-14 {
            return;
        }
        let out = normal.dot(a.1 + b.1 + c.1) >= 0.0;
        self.faces.extend(if out { face } else { [face[0], face[2], face[1]] });
    }
}

fn shape(figure: &Figure) -> Shape {
    let mut s = Shape::default();
    let round = |u: f32| Vec3::new((u * TAU).sin(), 0.0, -(u * TAU).cos());
    match *figure {
        Figure::Plane { width, height, columns, rows } => {
            s.grid(columns.max(1), rows.max(1), |u, v| (Vec3::new((u - 0.5) * width, (0.5 - v) * height, 0.0), Vec3::NEG_Z))
        }
        Figure::Cube { size } => {
            let half = Vec3::from(size) * 0.5;
            for (normal, right, down) in [
                (Vec3::NEG_Z, Vec3::X, Vec3::NEG_Y),
                (Vec3::Z, Vec3::NEG_X, Vec3::NEG_Y),
                (Vec3::X, Vec3::Z, Vec3::NEG_Y),
                (Vec3::NEG_X, Vec3::NEG_Z, Vec3::NEG_Y),
                (Vec3::Y, Vec3::X, Vec3::NEG_Z),
                (Vec3::NEG_Y, Vec3::X, Vec3::Z),
            ] {
                s.grid(1, 1, |u, v| ((normal + right * (u * 2.0 - 1.0) + down * (v * 2.0 - 1.0)) * half, normal));
            }
        }
        Figure::Sphere { radius, slices, stacks } => s.grid(slices.max(3), stacks.max(2), |u, v| {
            let normal = round(u) * (v * PI).sin() + Vec3::Y * (v * PI).cos();
            (normal * radius, normal)
        }),
        Figure::Cylinder { bottom, top, height, slices, stacks } => {
            let slices = slices.max(3);
            let slope = (bottom - top) / height.max(1e-6);
            s.grid(slices, stacks.max(1), |u, v| {
                (round(u) * (top + (bottom - top) * v) + Vec3::Y * (0.5 - v) * height, (round(u) + Vec3::Y * slope).normalize_or(Vec3::Y))
            });
            for (radius, y, normal) in [(top, 0.5, Vec3::Y), (bottom, -0.5, Vec3::NEG_Y)] {
                if radius > 0.0 {
                    let base = s.points.len() as u32;
                    s.points.push((Vec3::Y * y * height, normal, [0.5, 0.5]));
                    for k in 0..=slices {
                        let side = round(k as f32 / slices as f32);
                        s.points.push((side * radius + Vec3::Y * y * height, normal, [0.5 + side.x * 0.5, 0.5 - side.z * 0.5]));
                    }
                    (1..=slices as u32).for_each(|k| s.face([base, base + k, base + k + 1]));
                }
            }
        }
        Figure::Torus { inner, outer, sides, rings } => {
            // `inner` — толщина самого кольца, `outer` — расстояние от середины до оси кольца.
            s.grid(rings.max(3), sides.max(3), |u, v| {
                let normal = round(u) * (v * TAU).cos() + Vec3::Y * (v * TAU).sin();
                (round(u) * outer + normal * inner, normal)
            });
        }
        Figure::Rope { length, segments } => {
            let width = length / segments.max(1) as f32 * 0.02;
            s.grid(1, segments.max(1), |u, v| (Vec3::new((u - 0.5) * width, -v * length, 0.0), Vec3::NEG_Z));
        }
    }
    s
}

/// Имя, которого ещё нет среди `taken`: при повторе добавляется номер.
pub(crate) fn free_name<'a>(wanted: &str, taken: impl Iterator<Item = &'a str> + Clone) -> String {
    let mut name = wanted.to_owned();
    let mut number = 2;
    while taken.clone().any(|t| t == name) {
        name = format!("{wanted}{number}");
        number += 1;
    }
    name
}

/// Чем фигура представлена в физике.
struct Outline {
    shape: BodyShape,
    size: [f32; 3],
    /// Середина тела относительно начала фигуры.
    middle: Vec3,
    rope: bool,
}

impl Outline {
    fn text(half: [f32; 3]) -> Self {
        Self { shape: BodyShape::Box, size: half, middle: Vec3::ZERO, rope: false }
    }

    fn of(figure: &Figure) -> Self {
        let (shape, size) = match *figure {
            Figure::Plane { width, height, .. } => (BodyShape::Box, [width / 2.0, height / 2.0, 0.05]),
            Figure::Cube { size } => (BodyShape::Box, size.map(|v| v / 2.0)),
            Figure::Sphere { radius, .. } => (BodyShape::Sphere, [radius, 0.0, 0.0]),
            Figure::Cylinder { bottom, top, height, .. } => {
                let radius = bottom.max(top);
                (BodyShape::Capsule, [radius, (height - radius * 2.0).max(0.0), 0.0])
            }
            Figure::Torus { inner, outer, .. } => (BodyShape::Box, [inner + outer, inner, inner + outer]),
            Figure::Rope { length, .. } => (BodyShape::Box, [0.1, length / 2.0, 0.1]),
        };
        let hang = if let Figure::Rope { length, .. } = figure { length * 0.5 } else { 0.0 };
        Self { shape, size, middle: Vec3::NEG_Y * hang, rope: hang > 0.0 }
    }
}

/// Добавить фигуру в модель.
pub fn create(pmx: &mut Pmx, figure: &Figure, options: &FigureOptions) -> Created {
    build(pmx, &shape(figure), Outline::of(figure), options)
}

/// Вершины фигуры в конец модели; без своей кости их держит нулевая.
fn add_vertices(pmx: &mut Pmx, shape: &Shape, offset: Vec3, bone: Option<usize>) {
    let bone = bone.map_or(0, |b| b as i32);
    pmx.vertices.extend(shape.points.iter().map(|(point, normal, uv)| Vertex {
        position: (*point + offset).into(),
        normal: (*normal).into(),
        uv: *uv,
        skinning: Skinning::Bdef1 { bone },
        ..Vertex::default()
    }));
}

/// Грани фигуры, чьи вершины начинаются с `first`, — в конец материала.
fn add_faces(pmx: &mut Pmx, shape: &Shape, first: usize, material: usize) {
    let end = super::ops::material_ranges(pmx)[material].end;
    pmx.materials[material].index_count += shape.faces.len() as i32;
    pmx.faces.splice(end..end, shape.faces.iter().map(|v| v + first as u32));
}

fn build(pmx: &mut Pmx, shape: &Shape, outline: Outline, options: &FigureOptions) -> Created {
    let offset = Vec3::from(options.position);
    let first = pmx.vertices.len();
    let own = options.bone.then(|| {
        pmx.bones.push(Bone {
            name: free_name(&options.name, pmx.bones.iter().map(|b| b.name.as_str())),
            parent: if pmx.bones.is_empty() { NONE } else { 0 },
            position: options.position,
            tail_offset: [0.0, 1.0, 0.0],
            flags: BoneFlags::ROTATABLE | BoneFlags::MOVABLE | BoneFlags::VISIBLE | BoneFlags::ENABLED,
            ..Bone::default()
        });
        pmx.bones.len() - 1
    });
    if let Some(bone) = own {
        // Без рамки кость нельзя анимировать в MMD.
        pmx.display_frames.push(DisplayFrame {
            name: options.name.clone(),
            items: vec![FrameItem::Bone(bone as i32)],
            ..DisplayFrame::default()
        });
    }
    add_vertices(pmx, shape, offset, own);
    let target = options.material.filter(|m| *m < pmx.materials.len());
    let material = target.unwrap_or_else(|| {
        pmx.materials.push(Material {
            name: free_name(&options.name, pmx.materials.iter().map(|m| m.name.as_str())),
            diffuse: [0.8, 0.8, 0.8, 1.0],
            ambient: [0.4; 3],
            specular_power: 5.0,
            flags: MaterialFlags::GROUND_SHADOW | MaterialFlags::CAST_SHADOW | MaterialFlags::RECEIVE_SHADOW,
            toon: Toon::Shared(0),
            ..Material::default()
        });
        pmx.materials.len() - 1
    });
    add_faces(pmx, shape, first, material);

    let body = options.body.then(|| {
        let middle = offset + outline.middle;
        pmx.rigid_bodies.push(RigidBody {
            name: options.name.clone(),
            bone: own.map_or(NONE, |b| b as i32),
            shape: outline.shape,
            size: outline.size,
            position: middle.into(),
            ..RigidBody::default()
        });
        pmx.rigid_bodies.len() - 1
    });
    let soft_body = options.soft_body.then(|| {
        // Верхний край держится: иначе ткань сразу упала бы.
        let top = shape.points.iter().map(|p| p.0.y).fold(f32::NEG_INFINITY, f32::max);
        let pins = shape.points.iter().enumerate().filter(|(_, p)| (p.0.y - top).abs() < 1e-5).map(|(i, _)| (first + i) as u32).collect();
        pmx.soft_bodies.push(SoftBody {
            name: options.name.clone(),
            shape: if outline.rope { SoftBodyShape::Rope } else { SoftBodyShape::TriMesh },
            material: material as i32,
            pins,
            ..SoftBody::default()
        });
        pmx.soft_bodies.len() - 1
    });
    Created { vertices: first..pmx.vertices.len(), material, bone: own, body, soft_body }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn figures() -> Vec<Figure> {
        vec![
            Figure::Plane { width: 2.0, height: 1.0, columns: 3, rows: 2 },
            Figure::Cube { size: [1.0, 2.0, 3.0] },
            Figure::Sphere { radius: 1.5, slices: 12, stacks: 8 },
            Figure::Cylinder { bottom: 1.0, top: 0.0, height: 2.0, slices: 10, stacks: 2 },
            Figure::Torus { inner: 0.3, outer: 1.0, sides: 6, rings: 12 },
            Figure::Rope { length: 5.0, segments: 10 },
        ]
    }

    #[test]
    fn every_figure_is_sound_and_faces_outwards() {
        for figure in figures() {
            let mut pmx = crate::merge::blank();
            let options =
                FigureOptions { name: "ф".into(), position: [5.0, 0.0, 0.0], material: None, bone: true, body: true, soft_body: false };
            let made = create(&mut pmx, &figure, &options);
            assert!(pmx.faces.len() >= 6 && pmx.materials[0].index_count as usize == pmx.faces.len(), "{figure:?}");
            assert!(
                check(&pmx).iter().all(|i| i.severity != Severity::Error && i.code != "face.degenerate"),
                "{figure:?}: {:?}",
                check(&pmx)
            );
            assert_eq!((made.bone, made.body, made.vertices.len()), (Some(1), Some(0), pmx.vertices.len()));
            // Нормаль грани совпадает по стороне с нормалями вершин, а у замкнутых фигур смотрит наружу.
            let closed = !matches!(figure, Figure::Plane { .. } | Figure::Rope { .. });
            let mut volume = 0.0;
            for f in pmx.faces.as_chunks::<3>().0 {
                let v = f.map(|i| &pmx.vertices[i as usize]);
                let p = v.map(|v| Vec3::from(v.position) - Vec3::X * 5.0);
                let n = (p[1] - p[0]).cross(p[2] - p[0]);
                assert!(n.dot(Vec3::from(v[0].normal)) > 0.0, "{figure:?}");
                volume += p[0].dot(p[1].cross(p[2])) / 6.0;
            }
            assert!(!closed || volume > 0.5, "{figure:?}: объём {volume}");
        }
    }

    #[test]
    fn a_figure_joins_an_existing_material_and_can_be_soft() {
        let mut pmx = crate::merge::blank();
        let plain = FigureOptions { name: "а".into(), position: [0.0; 3], material: None, bone: false, body: false, soft_body: false };
        create(&mut pmx, &figures()[0], &plain);
        create(&mut pmx, &figures()[1], &plain);
        assert_eq!(pmx.materials[1].name, "а2");
        let before = pmx.materials[1].index_count;
        // Грани встают в свой материал, не сдвигая чужие.
        create(&mut pmx, &figures()[2], &FigureOptions { material: Some(0), ..plain.clone() });
        assert_eq!(pmx.materials.len(), 2);
        assert_eq!(pmx.materials[1].index_count, before);
        assert_eq!(pmx.materials.iter().map(|m| m.index_count as usize).sum::<usize>(), pmx.faces.len());
        let made = create(&mut pmx, &figures()[5], &FigureOptions { soft_body: true, ..plain });
        let soft = &pmx.soft_bodies[made.soft_body.unwrap()];
        assert_eq!((soft.shape, soft.material, soft.pins.len()), (SoftBodyShape::Rope, 2, 2));
    }
}
