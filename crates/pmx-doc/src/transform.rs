//! Перемещение, поворот и масштаб частей модели: вершин, костей, тел и
//! соединений. Преобразование всегда применяется к состоянию, снятому в
//! момент захвата, а не к текущему: пока мышь тянет рукоятку, результат не
//! накапливает ошибок округления и не зависит от числа промежуточных шагов.

use std::collections::HashMap;

use glam::{EulerRot, Mat3, Mat4, Quat, Vec3};
use mmd_format::pmx::{BodyShape, BoneFlags, MorphOffsets, Pmx, VertexOffset};

use crate::Sections;

/// Матрица поворота из углов Эйлера PMX (радианы): сначала вокруг Z, затем X, затем Y.
pub fn euler_matrix(euler: [f32; 3]) -> Mat3 {
    Mat3::from_euler(EulerRot::YXZ, euler[1], euler[0], euler[2])
}

/// Углы Эйлера PMX, дающие такой поворот.
pub fn matrix_euler(matrix: Mat3) -> [f32; 3] {
    let (y, x, z) = Quat::from_mat3(&matrix).to_euler(EulerRot::YXZ);
    [x, y, z]
}

/// Преобразование в координатах модели.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Transform {
    Move(Vec3),
    Rotate {
        pivot: Vec3,
        rotation: Quat,
    },
    /// Растяжение от точки `pivot` вдоль осей `basis` (столбцы) в `factors` раз.
    Scale {
        pivot: Vec3,
        basis: Mat3,
        factors: Vec3,
    },
}

impl Transform {
    fn linear(&self) -> Mat3 {
        match *self {
            Transform::Move(_) => Mat3::IDENTITY,
            Transform::Rotate { rotation, .. } => Mat3::from_quat(rotation),
            Transform::Scale { basis, factors, .. } => basis * Mat3::from_diagonal(factors) * basis.transpose(),
        }
    }

    /// Куда попадает точка.
    pub fn point(&self, p: Vec3) -> Vec3 {
        match *self {
            Transform::Move(delta) => p + delta,
            Transform::Rotate { pivot, .. } | Transform::Scale { pivot, .. } => pivot + self.linear() * (p - pivot),
        }
    }

    /// Во что превращается смещение между двумя точками.
    pub fn vector(&self, v: Vec3) -> Vec3 {
        self.linear() * v
    }

    /// Во что превращается нормаль поверхности. При неравномерном растяжении
    /// нормаль наклоняется не туда же, куда сама поверхность.
    pub fn normal(&self, n: Vec3) -> Vec3 {
        match *self {
            Transform::Move(_) => n,
            Transform::Rotate { rotation, .. } => rotation * n,
            Transform::Scale { basis, factors, .. } => {
                let turned = basis * Mat3::from_diagonal(factors.recip()) * basis.transpose() * n;
                if turned.is_finite() { turned.normalize_or(n) } else { n }
            }
        }
    }
}

/// Середина объёма, занятого точками: она не смещается туда, где точек гуще.
fn middle(points: impl Iterator<Item = Vec3>) -> Vec3 {
    let (min, max) = points.filter(|p| p.is_finite()).fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(min, max), p| (min.min(p), max.max(p)));
    if min.is_finite() && max.is_finite() { (min + max) * 0.5 } else { Vec3::ZERO }
}

/// Кость в том виде, в каком она была в момент захвата.
#[derive(Clone, Debug, PartialEq)]
pub struct BoneRest {
    index: usize,
    position: [f32; 3],
    tail_offset: [f32; 3],
    fixed_axis: [f32; 3],
    local_x: [f32; 3],
    local_z: [f32; 3],
}

/// То, что взято манипулятором, в состоянии на момент захвата.
#[derive(Clone, Debug, PartialEq)]
pub enum Grab {
    /// Вершины: номер, положение, нормаль.
    Vertices(Vec<(usize, [f32; 3], [f32; 3])>),
    /// Кость и, если просили, все её потомки. Первая в списке — сама кость.
    Bones(Vec<BoneRest>),
    Body {
        index: usize,
        shape: BodyShape,
        size: [f32; 3],
        position: [f32; 3],
        rotation: [f32; 3],
    },
    Joint {
        index: usize,
        position: [f32; 3],
        rotation: [f32; 3],
    },
    /// Вершины в том виде, в каком их показывает вершинный морф в полную силу:
    /// номер вершины, её исходное положение и смещение из морфа. Преобразование
    /// меняет не саму вершину, а её смещение в морфе.
    MorphVertices {
        morph: usize,
        taken: Vec<(usize, [f32; 3], [f32; 3])>,
    },
    /// Несколько объектов разом: преобразуются вместе, вокруг общей середины.
    /// Первый — главный: его собственные оси становятся осями манипулятора.
    Many(Vec<Grab>),
}

impl Grab {
    /// Вершины с этими номерами. `None`, если брать нечего.
    pub fn vertices(pmx: &Pmx, indices: &[usize]) -> Option<Self> {
        let taken: Vec<_> = indices.iter().filter_map(|&i| pmx.vertices.get(i).map(|v| (i, v.position, v.normal))).collect();
        (!taken.is_empty()).then_some(Grab::Vertices(taken))
    }

    /// Кость, а с `with_children` — и все кости, которые от неё зависят по цепочке родителей.
    pub fn bone(pmx: &Pmx, index: usize, with_children: bool) -> Option<Self> {
        pmx.bones.get(index)?;
        let mut taken = vec![index];
        if with_children {
            // У исправной модели родитель стоит раньше потомка, но полагаться на это нельзя:
            // потомки ищутся по цепочке родителей, а зацикленная цепочка обрывается.
            let descends = |mut bone: usize| {
                for _ in 0..pmx.bones.len() {
                    let Some(parent) = usize::try_from(pmx.bones[bone].parent).ok().filter(|p| *p < pmx.bones.len()) else { return false };
                    if parent == index {
                        return true;
                    }
                    bone = parent;
                }
                false
            };
            taken.extend((0..pmx.bones.len()).filter(|&i| i != index && descends(i)));
        }
        let rest = |i: usize| {
            let b = &pmx.bones[i];
            BoneRest {
                index: i,
                position: b.position,
                tail_offset: b.tail_offset,
                fixed_axis: b.fixed_axis,
                local_x: b.local_x,
                local_z: b.local_z,
            }
        };
        Some(Grab::Bones(taken.into_iter().map(rest).collect()))
    }

    /// Вершины с этими номерами под вершинным морфом. `None`, если морф не
    /// вершинный или брать нечего.
    pub fn morph_vertices(pmx: &Pmx, morph: usize, indices: &[usize]) -> Option<Self> {
        let MorphOffsets::Vertex(offsets) = &pmx.morphs.get(morph)?.offsets else { return None };
        // Если вершина записана в морфе дважды, действует первая запись.
        let known: HashMap<u32, [f32; 3]> = offsets.iter().rev().map(|o| (o.vertex, o.offset)).collect();
        let taken: Vec<_> = indices
            .iter()
            .filter_map(|&i| {
                let offset = u32::try_from(i).ok().and_then(|v| known.get(&v)).copied().unwrap_or_default();
                pmx.vertices.get(i).map(|v| (i, v.position, offset))
            })
            .collect();
        (!taken.is_empty()).then_some(Grab::MorphVertices { morph, taken })
    }

    pub fn body(pmx: &Pmx, index: usize) -> Option<Self> {
        let b = pmx.rigid_bodies.get(index)?;
        Some(Grab::Body { index, shape: b.shape, size: b.size, position: b.position, rotation: b.rotation })
    }

    pub fn joint(pmx: &Pmx, index: usize) -> Option<Self> {
        let j = pmx.joints.get(index)?;
        Some(Grab::Joint { index, position: j.position, rotation: j.rotation })
    }

    fn many(mut taken: Vec<Grab>) -> Option<Self> {
        match taken.len() {
            0 => None,
            1 => taken.pop(),
            _ => Some(Grab::Many(taken)),
        }
    }

    /// Несколько костей, главная первой; с `with_children` — каждая со своими потомками.
    pub fn bones(pmx: &Pmx, indices: &[usize], with_children: bool) -> Option<Self> {
        Self::many(indices.iter().filter_map(|&i| Grab::bone(pmx, i, with_children)).collect())
    }

    /// Несколько тел, главное первым.
    pub fn bodies(pmx: &Pmx, indices: &[usize]) -> Option<Self> {
        Self::many(indices.iter().filter_map(|&i| Grab::body(pmx, i)).collect())
    }

    /// Несколько соединений, главное первым.
    pub fn joints(pmx: &Pmx, indices: &[usize]) -> Option<Self> {
        Self::many(indices.iter().filter_map(|&i| Grab::joint(pmx, i)).collect())
    }

    /// Взяты только тела: растягивать их можно лишь вдоль собственных осей.
    pub fn is_bodies(&self) -> bool {
        match self {
            Grab::Body { .. } => true,
            Grab::Many(taken) => taken.iter().all(Grab::is_bodies),
            _ => false,
        }
    }

    /// Разделы модели, которые меняет преобразование взятого.
    pub fn sections(&self) -> Sections {
        match self {
            Grab::Vertices(_) => Sections::VERTICES,
            Grab::Bones(_) => Sections::BONES,
            Grab::Body { .. } => Sections::BODIES,
            Grab::Joint { .. } => Sections::JOINTS,
            Grab::MorphVertices { .. } => Sections::MORPHS,
            Grab::Many(taken) => taken.iter().fold(Sections::NONE, |all, grab| all | grab.sections()),
        }
    }

    /// Точка, вокруг которой взятое вращается и растягивается. У вершин это
    /// середина занимаемого ими объёма: она не смещается туда, где вершин гуще.
    pub fn pivot(&self) -> Vec3 {
        match self {
            Grab::Vertices(taken) => middle(taken.iter().map(|(_, p, _)| Vec3::from(*p))),
            // Морф показан в полную силу: вершины стоят там, куда он их сдвигает.
            Grab::MorphVertices { taken, .. } => middle(taken.iter().map(|(_, p, offset)| Vec3::from(*p) + Vec3::from(*offset))),
            Grab::Bones(taken) => taken.first().map_or(Vec3::ZERO, |b| b.position.into()),
            Grab::Body { position, .. } | Grab::Joint { position, .. } => (*position).into(),
            Grab::Many(taken) => middle(taken.iter().map(Grab::pivot)),
        }
    }

    /// Собственные оси взятого: поворот тела или соединения, локальные оси кости.
    /// У вершин и у кости без локальных осей они совпадают с осями модели.
    pub fn basis(&self, pmx: &Pmx) -> Mat3 {
        let basis = match self {
            Grab::Vertices(_) | Grab::MorphVertices { .. } => Mat3::IDENTITY,
            Grab::Bones(taken) => match taken.first().and_then(|b| pmx.bones.get(b.index)) {
                Some(bone) if bone.flags.contains(BoneFlags::LOCAL_AXES) => {
                    // Как в MMD: Y достраивается по X и Z, затем Z выправляется.
                    let x = Vec3::from(bone.local_x).normalize_or_zero();
                    let y = Vec3::from(bone.local_z).cross(x).normalize_or_zero();
                    Mat3::from_cols(x, y, x.cross(y))
                }
                _ => Mat3::IDENTITY,
            },
            Grab::Body { rotation, .. } | Grab::Joint { rotation, .. } => euler_matrix(*rotation),
            Grab::Many(taken) => taken.first().map_or(Mat3::IDENTITY, |grab| grab.basis(pmx)),
        };
        // Вырожденные или нечисловые оси манипулятору не годятся.
        if basis.is_finite() && basis.determinant().abs() > 0.5 { basis } else { Mat3::IDENTITY }
    }

    /// Как назвать правку в истории.
    pub fn label(&self, transform: &Transform) -> &'static str {
        match (self, transform) {
            (Grab::Vertices(_), Transform::Move(_)) => "Переместить вершины",
            (Grab::Vertices(_), Transform::Rotate { .. }) => "Повернуть вершины",
            (Grab::Vertices(_), Transform::Scale { .. }) => "Масштабировать вершины",
            (Grab::Bones(_), Transform::Move(_)) => "Переместить кость",
            (Grab::Bones(_), Transform::Rotate { .. }) => "Повернуть кость",
            (Grab::Bones(_), Transform::Scale { .. }) => "Масштабировать кость",
            (Grab::Body { .. }, Transform::Move(_)) => "Переместить тело",
            (Grab::Body { .. }, Transform::Rotate { .. }) => "Повернуть тело",
            (Grab::Body { .. }, Transform::Scale { .. }) => "Изменить размер тела",
            (Grab::Joint { .. }, Transform::Move(_)) => "Переместить соединение",
            (Grab::Joint { .. }, Transform::Rotate { .. }) => "Повернуть соединение",
            (Grab::Joint { .. }, Transform::Scale { .. }) => "Масштабировать соединение",
            (Grab::MorphVertices { .. }, _) => "Изменить морф",
            (Grab::Many(taken), _) => match (taken.first(), transform) {
                (Some(Grab::Bones(_)), Transform::Move(_)) => "Переместить кости",
                (Some(Grab::Bones(_)), Transform::Rotate { .. }) => "Повернуть кости",
                (Some(Grab::Bones(_)), Transform::Scale { .. }) => "Масштабировать кости",
                (Some(Grab::Body { .. }), Transform::Move(_)) => "Переместить тела",
                (Some(Grab::Body { .. }), Transform::Rotate { .. }) => "Повернуть тела",
                (Some(Grab::Body { .. }), Transform::Scale { .. }) => "Изменить размер тел",
                (Some(Grab::Joint { .. }), Transform::Move(_)) => "Переместить соединения",
                (Some(Grab::Joint { .. }), Transform::Rotate { .. }) => "Повернуть соединения",
                (Some(Grab::Joint { .. }), Transform::Scale { .. }) => "Масштабировать соединения",
                _ => "Преобразовать выбранное",
            },
        }
    }

    /// Поставить взятое туда, куда его переносит преобразование из состояния
    /// на момент захвата. Объекты, которых в модели уже нет, пропускаются.
    pub fn apply(&self, pmx: &mut Pmx, transform: &Transform) {
        let point = |p: [f32; 3]| -> [f32; 3] { transform.point(p.into()).into() };
        match self {
            Grab::Vertices(taken) => {
                for (index, position, normal) in taken {
                    let Some(vertex) = pmx.vertices.get_mut(*index) else { continue };
                    vertex.position = point(*position);
                    vertex.normal = transform.normal((*normal).into()).into();
                }
            }
            Grab::Bones(taken) => {
                for rest in taken {
                    let Some(bone) = pmx.bones.get_mut(rest.index) else { continue };
                    bone.position = point(rest.position);
                    // Поля, которые формат не хранит при снятом флаге, не трогаются.
                    if !bone.flags.contains(BoneFlags::TAIL_IS_BONE) {
                        bone.tail_offset = transform.vector(rest.tail_offset.into()).into();
                    }
                    // Оси — направления: они поворачиваются, но не растягиваются.
                    if let Transform::Rotate { rotation, .. } = *transform {
                        let turn = |axis: [f32; 3]| -> [f32; 3] { (rotation * Vec3::from(axis)).into() };
                        if bone.flags.contains(BoneFlags::FIXED_AXIS) {
                            bone.fixed_axis = turn(rest.fixed_axis);
                        }
                        if bone.flags.contains(BoneFlags::LOCAL_AXES) {
                            (bone.local_x, bone.local_z) = (turn(rest.local_x), turn(rest.local_z));
                        }
                    }
                }
            }
            Grab::Body { index, shape, size, position, rotation } => {
                let Some(body) = pmx.rigid_bodies.get_mut(*index) else { return };
                body.position = point(*position);
                match *transform {
                    Transform::Move(_) => {}
                    Transform::Rotate { rotation: turn, .. } => {
                        body.rotation = matrix_euler(Mat3::from_quat(turn) * euler_matrix(*rotation))
                    }
                    // Размер тела растёт вдоль его собственных осей.
                    Transform::Scale { factors, .. } => {
                        // Из нескольких множителей действует тот, что сильнее отличается от единицы.
                        let strongest = |a: f32, b: f32| if a.ln().abs() >= b.ln().abs() { a } else { b };
                        body.size = match shape {
                            BodyShape::Box => [size[0] * factors.x, size[1] * factors.y, size[2] * factors.z],
                            // Капсула стоит вдоль Y: поперёк — радиус, вдоль — высота.
                            BodyShape::Capsule => [size[0] * strongest(factors.x, factors.z), size[1] * factors.y, size[2]],
                            BodyShape::Sphere | BodyShape::Unknown(_) => {
                                [size[0] * strongest(strongest(factors.x, factors.y), factors.z), size[1], size[2]]
                            }
                        };
                    }
                }
            }
            Grab::MorphVertices { morph, taken } => {
                let Some(MorphOffsets::Vertex(offsets)) = pmx.morphs.get_mut(*morph).map(|m| &mut m.offsets) else { return };
                let mut slots: HashMap<u32, usize> = HashMap::new();
                for (slot, offset) in offsets.iter().enumerate() {
                    slots.entry(offset.vertex).or_insert(slot);
                }
                for (index, position, offset) in taken {
                    let Ok(vertex) = u32::try_from(*index) else { continue };
                    let rest = Vec3::from(*position);
                    let moved: [f32; 3] = (transform.point(rest + Vec3::from(*offset)) - rest).into();
                    match slots.get(&vertex) {
                        Some(&slot) => offsets[slot].offset = moved,
                        // Вершина, которую морф ещё не трогал, попадает в него, только когда сдвинулась.
                        None if moved != [0.0; 3] => offsets.push(VertexOffset { vertex, offset: moved }),
                        None => {}
                    }
                }
            }
            // Объект, попавший в список дважды (потомок двух взятых костей), оба раза
            // ставится из одного и того же исходного состояния в одно и то же место.
            Grab::Many(taken) => taken.iter().for_each(|grab| grab.apply(pmx, transform)),
            Grab::Joint { index, position, rotation } => {
                let Some(joint) = pmx.joints.get_mut(*index) else { return };
                joint.position = point(*position);
                if let Transform::Rotate { rotation: turn, .. } = *transform {
                    joint.rotation = matrix_euler(Mat3::from_quat(turn) * euler_matrix(*rotation));
                }
            }
        }
    }
}

/// Сделать позу исходным состоянием модели: кости, тела, соединения и
/// смещения вершинных морфов встают туда, куда их привела поза. `global` —
/// положения костей в позе, `skin` — матрицы, переводящие точку из исходной
/// позы в текущую. Сами вершины ставит вызывающий: только он знает, как они
/// деформированы (SDEF, морфы).
///
/// То, что поза не сдвинула, остаётся прежним до последнего бита: иначе
/// погрешность счёта «изменила» бы всю модель.
pub fn rebase(pmx: &mut Pmx, global: &[Mat4], skin: &[Mat4]) {
    /// Матрица, которая ничего не двигает.
    fn still(matrix: &Mat4) -> bool {
        matrix.abs_diff_eq(Mat4::IDENTITY, 1e-4)
    }
    let of_bone = |bone: i32| usize::try_from(bone).ok().and_then(|i| skin.get(i)).copied().filter(Mat4::is_finite);
    // Смещение вершинного морфа поворачивается вместе со своей вершиной.
    let turns: Vec<Option<Mat3>> = pmx
        .vertices
        .iter()
        .map(|vertex| {
            let (bones, weights, count) = vertex.skinning.influences();
            let (mut sum, mut total, mut moved) = (Mat3::ZERO, 0.0, false);
            for slot in 0..count {
                if let Some(matrix) = of_bone(bones[slot]) {
                    sum += Mat3::from_mat4(matrix) * weights[slot];
                    total += weights[slot];
                    moved |= !still(&matrix);
                }
            }
            if moved && total > 1e-6 { Some(sum * (1.0 / total)) } else { None }
        })
        .collect();
    for morph in &mut pmx.morphs {
        if let MorphOffsets::Vertex(offsets) = &mut morph.offsets {
            for offset in offsets {
                if let Some(Some(turn)) = turns.get(offset.vertex as usize) {
                    offset.offset = (*turn * Vec3::from(offset.offset)).into();
                }
            }
        }
    }
    for ((bone, global), skin) in pmx.bones.iter_mut().zip(global).zip(skin) {
        if !global.is_finite() || still(skin) {
            continue;
        }
        let turn = Mat3::from_mat4(*global);
        let turned = |v: [f32; 3]| -> [f32; 3] { (turn * Vec3::from(v)).into() };
        bone.position = global.w_axis.truncate().into();
        // Поля, которые формат не хранит при снятом флаге, не трогаются.
        if !bone.flags.contains(BoneFlags::TAIL_IS_BONE) {
            bone.tail_offset = turned(bone.tail_offset);
        }
        if bone.flags.contains(BoneFlags::FIXED_AXIS) {
            bone.fixed_axis = turned(bone.fixed_axis);
        }
        if bone.flags.contains(BoneFlags::LOCAL_AXES) {
            (bone.local_x, bone.local_z) = (turned(bone.local_x), turned(bone.local_z));
        }
    }
    let body_bones: Vec<i32> = pmx.rigid_bodies.iter().map(|b| b.bone).collect();
    for body in &mut pmx.rigid_bodies {
        if let Some(matrix) = of_bone(body.bone).filter(|m| !still(m)) {
            body.position = matrix.transform_point3(body.position.into()).into();
            body.rotation = matrix_euler(Mat3::from_mat4(matrix) * euler_matrix(body.rotation));
        }
    }
    // Соединение едет за костью своего первого тела, а если у того кости нет — второго.
    for joint in &mut pmx.joints {
        let bone_of = |body: i32| usize::try_from(body).ok().and_then(|i| body_bones.get(i)).copied().and_then(of_bone);
        if let Some(matrix) = bone_of(joint.body_a).or_else(|| bone_of(joint.body_b)).filter(|m| !still(m)) {
            joint.position = matrix.transform_point3(joint.position.into()).into();
            joint.rotation = matrix_euler(Mat3::from_mat4(matrix) * euler_matrix(joint.rotation));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::f32::consts::FRAC_PI_2;

    use mmd_format::pmx::{Bone, Joint, RigidBody, Vertex};

    use super::*;

    fn close(a: [f32; 3], b: [f32; 3]) -> bool {
        (Vec3::from(a) - Vec3::from(b)).length() < 1e-4
    }

    fn quarter_turn(pivot: [f32; 3]) -> Transform {
        Transform::Rotate { pivot: pivot.into(), rotation: Quat::from_rotation_z(FRAC_PI_2) }
    }

    #[test]
    fn euler_angles_survive_the_trip_through_a_matrix() {
        for euler in [[0.3, -1.2, 2.0], [0.0, 0.0, 0.0], [-1.0, 3.0, -0.4], [1.2, 0.1, 0.0]] {
            let matrix = euler_matrix(euler);
            let back = euler_matrix(matrix_euler(matrix));
            assert!((matrix.x_axis - back.x_axis).length() + (matrix.y_axis - back.y_axis).length() < 1e-4, "{euler:?}");
        }
    }

    #[test]
    fn a_pose_becomes_the_rest_state() {
        use mmd_format::pmx::{Morph, MorphPanel, Skinning};
        let mut pmx = Pmx::default();
        pmx.bones.push(Bone { parent: -1, tail_offset: [0.0, 1.0, 0.0], ..Bone::default() });
        pmx.bones.push(Bone { parent: 0, position: [0.0, 2.0, 0.0], tail_offset: [0.0, 1.0, 0.0], ..Bone::default() });
        pmx.vertices.push(Vertex { position: [0.0, 3.0, 0.0], skinning: Skinning::Bdef1 { bone: 1 }, ..Vertex::default() });
        pmx.rigid_bodies.push(RigidBody { bone: 1, position: [0.0, 3.0, 0.0], ..RigidBody::default() });
        pmx.rigid_bodies.push(RigidBody { bone: -1, position: [7.0, 0.0, 0.0], ..RigidBody::default() });
        pmx.joints.push(Joint { body_a: 1, body_b: 0, position: [0.0, 2.0, 0.0], ..Joint::default() });
        pmx.morphs.push(Morph {
            name: "вверх".into(),
            name_en: String::new(),
            panel: MorphPanel::Other,
            offsets: MorphOffsets::Vertex(vec![VertexOffset { vertex: 0, offset: [0.0, 1.0, 0.0] }]),
        });
        // Вторая кость повёрнута на четверть оборота вокруг Z: всё, что на ней, ложится влево.
        let turn = Mat4::from_rotation_z(FRAC_PI_2);
        let global = [Mat4::IDENTITY, Mat4::from_translation(Vec3::new(0.0, 2.0, 0.0)) * turn];
        let skin = [Mat4::IDENTITY, global[1] * Mat4::from_translation(Vec3::new(0.0, -2.0, 0.0))];
        rebase(&mut pmx, &global, &skin);

        assert!(close(pmx.bones[1].position, [0.0, 2.0, 0.0]) && close(pmx.bones[1].tail_offset, [-1.0, 0.0, 0.0]));
        assert_eq!(pmx.bones[0].tail_offset, [0.0, 1.0, 0.0], "неповёрнутая кость не тронута");

        // Поза, которая ничего не сдвинула, не меняет в модели ни бита, даже с погрешностью счёта.
        let before = pmx.clone();
        let noise = Mat4::from_translation(Vec3::splat(2e-7));
        let global: Vec<Mat4> = pmx.bones.iter().map(|b| noise * Mat4::from_translation(b.position.into())).collect();
        rebase(&mut pmx, &global, &[noise, noise]);
        assert_eq!(pmx, before);
        assert!(close(pmx.rigid_bodies[0].position, [-1.0, 2.0, 0.0]), "{:?}", pmx.rigid_bodies[0].position);
        assert!((pmx.rigid_bodies[0].rotation[2].abs() - FRAC_PI_2).abs() < 1e-4);
        assert_eq!(pmx.rigid_bodies[1].position, [7.0, 0.0, 0.0], "тело без кости стоит");
        // Соединение едет за костью второго тела: у первого кости нет.
        assert!(close(pmx.joints[0].position, [0.0, 2.0, 0.0]) && (pmx.joints[0].rotation[2].abs() - FRAC_PI_2).abs() < 1e-4);
        let MorphOffsets::Vertex(offsets) = &pmx.morphs[0].offsets else { unreachable!() };
        assert!(close(offsets[0].offset, [-1.0, 0.0, 0.0]), "смещение морфа повернулось вместе с вершиной");
    }

    #[test]
    fn several_objects_are_taken_as_one() {
        let mut pmx = Pmx::default();
        for x in [-2.0, 2.0, 50.0] {
            pmx.rigid_bodies.push(RigidBody { position: [x, 0.0, 0.0], ..RigidBody::default() });
        }
        // Главное тело названо первым; номера, которого нет, пропускаются.
        let grab = Grab::bodies(&pmx, &[1, 0, 9]).unwrap();
        assert!(grab.is_bodies());
        assert_eq!(grab.pivot(), Vec3::ZERO, "ось — посередине между взятыми");
        assert_eq!(grab.label(&Transform::Move(Vec3::X)), "Переместить тела");
        assert_eq!(grab.sections(), Sections::BODIES);
        grab.apply(&mut pmx, &quarter_turn([0.0; 3]));
        assert!(close(pmx.rigid_bodies[0].position, [0.0, -2.0, 0.0]), "{:?}", pmx.rigid_bodies[0].position);
        assert!(close(pmx.rigid_bodies[1].position, [0.0, 2.0, 0.0]));
        assert!((pmx.rigid_bodies[0].rotation[2].abs() - FRAC_PI_2).abs() < 1e-4, "тела повернулись и сами");
        assert_eq!(pmx.rigid_bodies[2].position, [50.0, 0.0, 0.0], "невзятое тело не тронуто");
        // Один объект остаётся обычным захватом, пустой список — ничем.
        assert!(matches!(Grab::bodies(&pmx, &[2]), Some(Grab::Body { .. })));
        assert_eq!(Grab::joints(&pmx, &[0]), None);

        // Кости берутся каждая со своими потомками.
        pmx.bones.push(Bone { parent: -1, ..Bone::default() });
        pmx.bones.push(Bone { parent: 0, position: [0.0, 1.0, 0.0], ..Bone::default() });
        pmx.bones.push(Bone { parent: -1, position: [5.0, 0.0, 0.0], ..Bone::default() });
        pmx.bones.push(Bone { parent: -1, position: [9.0, 0.0, 0.0], ..Bone::default() });
        let grab = Grab::bones(&pmx, &[0, 2], true).unwrap();
        assert!(!grab.is_bodies());
        assert_eq!(grab.label(&quarter_turn([0.0; 3])), "Повернуть кости");
        grab.apply(&mut pmx, &Transform::Move(Vec3::new(0.0, 0.0, 1.0)));
        assert_eq!(pmx.bones.iter().map(|b| b.position[2]).collect::<Vec<_>>(), [1.0, 1.0, 1.0, 0.0]);
    }

    #[test]
    fn vertices_move_turn_and_stretch_together_with_their_normals() {
        let mut pmx = Pmx::default();
        for position in [[1.0, 0.0, 0.0], [3.0, 0.0, 0.0], [9.0, 9.0, 9.0]] {
            pmx.vertices.push(Vertex { position, normal: [1.0, 0.0, 0.0], ..Vertex::default() });
        }
        let grab = Grab::vertices(&pmx, &[0, 1, 77]).unwrap();
        assert_eq!(grab.pivot(), Vec3::new(2.0, 0.0, 0.0));
        assert_eq!(Grab::vertices(&pmx, &[]), None);

        grab.apply(&mut pmx, &Transform::Move(Vec3::new(0.0, 5.0, 0.0)));
        assert!(close(pmx.vertices[0].position, [1.0, 5.0, 0.0]) && close(pmx.vertices[0].normal, [1.0, 0.0, 0.0]));
        // Следующее преобразование считается от исходного состояния, а не от сдвинутого.
        grab.apply(&mut pmx, &quarter_turn([2.0, 0.0, 0.0]));
        assert!(close(pmx.vertices[0].position, [2.0, -1.0, 0.0]), "{:?}", pmx.vertices[0].position);
        assert!(close(pmx.vertices[1].position, [2.0, 1.0, 0.0]));
        assert!(close(pmx.vertices[0].normal, [0.0, 1.0, 0.0]));
        assert_eq!(pmx.vertices[2].position, [9.0, 9.0, 9.0], "невзятая вершина не тронута");

        // Растяжение вдоль X: наклонная нормаль отклоняется к Y и остаётся единичной.
        pmx.vertices[0].normal = [std::f32::consts::FRAC_1_SQRT_2, std::f32::consts::FRAC_1_SQRT_2, 0.0];
        let grab = Grab::vertices(&pmx, &[0]).unwrap();
        let stretch = Transform::Scale { pivot: Vec3::ZERO, basis: Mat3::IDENTITY, factors: Vec3::new(3.0, 1.0, 1.0) };
        grab.apply(&mut pmx, &stretch);
        assert!(close(pmx.vertices[0].position, [6.0, -1.0, 0.0]));
        let n = Vec3::from(pmx.vertices[0].normal);
        assert!((n.length() - 1.0).abs() < 1e-5 && n.y > n.x * 2.9);
    }

    #[test]
    fn moving_vertices_under_a_morph_changes_the_morph_and_not_the_vertices() {
        use mmd_format::pmx::{Morph, MorphPanel};
        let mut pmx = Pmx::default();
        for position in [[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [4.0, 0.0, 0.0]] {
            pmx.vertices.push(Vertex { position, ..Vertex::default() });
        }
        let offsets = MorphOffsets::Vertex(vec![VertexOffset { vertex: 1, offset: [0.0, 1.0, 0.0] }]);
        pmx.morphs.push(Morph { name: "а".into(), name_en: String::new(), panel: MorphPanel::Other, offsets });
        pmx.morphs.push(Morph {
            name: "б".into(),
            name_en: String::new(),
            panel: MorphPanel::Other,
            offsets: MorphOffsets::Bone(Vec::new()),
        });
        let vertices = pmx.vertices.clone();
        assert_eq!(Grab::morph_vertices(&pmx, 1, &[0]), None, "костный морф вершинами не правится");

        let grab = Grab::morph_vertices(&pmx, 0, &[0, 1, 9]).unwrap();
        // Вершина 1 показана уже сдвинутой морфом: середина считается по показанному.
        assert_eq!(grab.pivot(), Vec3::new(1.0, 0.5, 0.0));
        assert_eq!(grab.sections(), Sections::MORPHS);
        grab.apply(&mut pmx, &Transform::Move(Vec3::new(0.0, 0.0, 3.0)));
        let MorphOffsets::Vertex(offsets) = &pmx.morphs[0].offsets else { panic!() };
        assert_eq!(offsets[0], VertexOffset { vertex: 1, offset: [0.0, 1.0, 3.0] }, "прежнее смещение дополнено");
        assert_eq!(offsets[1], VertexOffset { vertex: 0, offset: [0.0, 0.0, 3.0] }, "новая вершина вошла в морф");
        assert_eq!(offsets.len(), 2);
        assert_eq!(pmx.vertices, vertices, "сами вершины стоят");

        // Преобразование считается от состояния на момент захвата: возврат на место даёт прежний морф.
        grab.apply(&mut pmx, &Transform::Move(Vec3::ZERO));
        let MorphOffsets::Vertex(offsets) = &pmx.morphs[0].offsets else { panic!() };
        assert_eq!(offsets[0].offset, [0.0, 1.0, 0.0]);
        assert_eq!(offsets[1].offset, [0.0, 0.0, 0.0]);
    }

    #[test]
    fn a_bone_takes_its_children_along_only_when_asked() {
        let mut pmx = Pmx::default();
        pmx.bones.push(Bone { position: [0.0, 1.0, 0.0], tail_offset: [0.0, 2.0, 0.0], ..Bone::default() });
        pmx.bones.push(Bone { parent: 0, position: [0.0, 3.0, 0.0], ..Bone::default() });
        pmx.bones.push(Bone { parent: 1, position: [1.0, 3.0, 0.0], ..Bone::default() });
        pmx.bones.push(Bone { position: [5.0, 5.0, 5.0], ..Bone::default() });
        let original = pmx.clone();

        Grab::bone(&pmx, 0, false).unwrap().apply(&mut pmx, &Transform::Move(Vec3::X));
        assert_eq!(pmx.bones[0].position, [1.0, 1.0, 0.0]);
        assert_eq!(pmx.bones[1..], original.bones[1..], "без потомков двигается одна кость");

        let mut pmx = original.clone();
        let grab = Grab::bone(&pmx, 0, true).unwrap();
        assert_eq!(grab.pivot(), Vec3::new(0.0, 1.0, 0.0));
        grab.apply(&mut pmx, &quarter_turn([0.0, 1.0, 0.0]));
        assert!(close(pmx.bones[0].position, [0.0, 1.0, 0.0]), "сама кость стоит на оси поворота");
        assert!(close(pmx.bones[0].tail_offset, [-2.0, 0.0, 0.0]), "хвост поворачивается: {:?}", pmx.bones[0].tail_offset);
        assert!(close(pmx.bones[1].position, [-2.0, 1.0, 0.0]));
        assert!(close(pmx.bones[2].position, [-2.0, 2.0, 0.0]), "внук идёт следом: {:?}", pmx.bones[2].position);
        assert_eq!(pmx.bones[3], original.bones[3], "посторонняя кость не тронута");

        // Зацикленные родители не подвешивают поиск потомков.
        let mut looped = original.clone();
        looped.bones[0].parent = 2;
        assert!(Grab::bone(&looped, 3, true).is_some());
        assert_eq!(Grab::bone(&pmx, 9, true), None);
    }

    #[test]
    fn bodies_and_joints_keep_their_own_rotation_in_step() {
        let mut pmx = Pmx::default();
        pmx.rigid_bodies.push(RigidBody {
            shape: BodyShape::Box,
            size: [1.0, 2.0, 3.0],
            position: [1.0, 0.0, 0.0],
            ..RigidBody::default()
        });
        pmx.rigid_bodies.push(RigidBody { shape: BodyShape::Capsule, size: [1.0, 4.0, 0.0], ..RigidBody::default() });
        pmx.rigid_bodies.push(RigidBody { shape: BodyShape::Sphere, size: [2.0, 0.0, 0.0], ..RigidBody::default() });
        pmx.joints.push(Joint { position: [0.0, 1.0, 0.0], rotation: [0.2, 0.0, 0.0], ..Joint::default() });

        let grab = Grab::body(&pmx, 0).unwrap();
        grab.apply(&mut pmx, &quarter_turn([0.0, 0.0, 0.0]));
        assert!(close(pmx.rigid_bodies[0].position, [0.0, 1.0, 0.0]));
        // Собственная ось X тела теперь смотрит вдоль Y модели.
        assert!((euler_matrix(pmx.rigid_bodies[0].rotation) * Vec3::X - Vec3::Y).length() < 1e-4);
        assert_eq!(grab.basis(&pmx), Mat3::IDENTITY, "оси взятого — на момент захвата");

        let stretch = |factors: [f32; 3]| Transform::Scale { pivot: Vec3::ZERO, basis: Mat3::IDENTITY, factors: factors.into() };
        let mut sized = pmx.clone();
        for index in 0..3 {
            Grab::body(&pmx, index).unwrap().apply(&mut sized, &stretch([2.0, 1.0, 1.0]));
        }
        assert!(close(sized.rigid_bodies[0].size, [2.0, 2.0, 3.0]));
        assert!(close(sized.rigid_bodies[1].size, [2.0, 4.0, 0.0]), "поперёк капсулы растёт радиус");
        assert!(close(sized.rigid_bodies[2].size, [4.0, 0.0, 0.0]), "у шара растёт радиус");
        Grab::body(&pmx, 1).unwrap().apply(&mut sized, &stretch([1.0, 0.5, 1.0]));
        assert!(close(sized.rigid_bodies[1].size, [1.0, 2.0, 0.0]), "вдоль капсулы меняется высота");

        let grab = Grab::joint(&pmx, 0).unwrap();
        let before = euler_matrix(pmx.joints[0].rotation);
        grab.apply(&mut pmx, &quarter_turn([0.0, 0.0, 0.0]));
        assert!(close(pmx.joints[0].position, [-1.0, 0.0, 0.0]));
        let expected = Mat3::from_quat(Quat::from_rotation_z(FRAC_PI_2)) * before;
        assert!((euler_matrix(pmx.joints[0].rotation) * Vec3::Y - expected * Vec3::Y).length() < 1e-4);
        assert_eq!(grab.sections(), Sections::JOINTS);
    }
}
