//! Правка развёртки: текстурных координат вершин. Как и в 3D, преобразование
//! применяется к состоянию на момент захвата, поэтому перетаскивание мышью
//! не копит ошибок округления.

use glam::Vec2;
use mmd_format::pmx::{Pmx, Vertex};

use super::material_ranges;

/// Преобразование на плоскости развёртки.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum UvTransform {
    Move(Vec2),
    Rotate { pivot: Vec2, angle: f32 },
    Scale { pivot: Vec2, factors: Vec2 },
}

impl UvTransform {
    pub fn point(&self, p: Vec2) -> Vec2 {
        match *self {
            UvTransform::Move(delta) => p + delta,
            UvTransform::Rotate { pivot, angle } => pivot + Vec2::from_angle(angle).rotate(p - pivot),
            UvTransform::Scale { pivot, factors } => pivot + (p - pivot) * factors,
        }
    }
}

/// Координаты вершины в наборе: 0 — основная развёртка, 1..=4 — первые два
/// числа дополнительной, 5..=8 — её последние два.
pub fn coords(vertex: &Vertex, channel: usize) -> [f32; 2] {
    if let Some(uv) = channel.checked_sub(5).and_then(|c| vertex.additional_uv.get(c)) {
        return [uv[2], uv[3]];
    }
    match channel.checked_sub(1).and_then(|c| vertex.additional_uv.get(c)) {
        Some(uv) => [uv[0], uv[1]],
        None => vertex.uv,
    }
}

pub fn set_coords(vertex: &mut Vertex, channel: usize, uv: [f32; 2]) {
    if let Some(slot) = channel.checked_sub(5).and_then(|c| vertex.additional_uv.get_mut(c)) {
        (slot[2], slot[3]) = (uv[0], uv[1]);
        return;
    }
    match channel.checked_sub(1).and_then(|c| vertex.additional_uv.get_mut(c)) {
        Some(slot) => (slot[0], slot[1]) = (uv[0], uv[1]),
        None => vertex.uv = uv,
    }
}

/// Точки развёртки в том виде, в каком они были в момент захвата.
#[derive(Clone, Debug, PartialEq)]
pub struct UvGrab {
    taken: Vec<(usize, [f32; 2])>,
    channel: usize,
}

impl UvGrab {
    /// Точки вершин с этими номерами. `None`, если брать нечего.
    pub fn new(pmx: &Pmx, vertices: &[usize]) -> Option<Self> {
        Self::of_channel(pmx, vertices, 0)
    }

    /// То же для набора координат `channel` (см. [`coords`]).
    pub fn of_channel(pmx: &Pmx, vertices: &[usize], channel: usize) -> Option<Self> {
        let taken: Vec<_> = vertices.iter().filter_map(|&i| pmx.vertices.get(i).map(|v| (i, coords(v, channel)))).collect();
        (!taken.is_empty()).then_some(UvGrab { taken, channel })
    }

    /// Прямоугольник, занятый точками: наименьшие и наибольшие координаты.
    pub fn bounds(&self) -> (Vec2, Vec2) {
        let points = self.taken.iter().map(|(_, uv)| Vec2::from(*uv)).filter(|p| p.is_finite());
        let (min, max) = points.fold((Vec2::INFINITY, Vec2::NEG_INFINITY), |(min, max), p| (min.min(p), max.max(p)));
        if min.is_finite() && max.is_finite() { (min, max) } else { (Vec2::ZERO, Vec2::ZERO) }
    }

    /// Середина занятого прямоугольника: вокруг неё точки вращаются и растягиваются.
    pub fn centre(&self) -> Vec2 {
        let (min, max) = self.bounds();
        (min + max) * 0.5
    }

    /// Поставить точки туда, куда их переносит преобразование из состояния на момент захвата.
    pub fn apply(&self, pmx: &mut Pmx, transform: &UvTransform) {
        for (index, uv) in &self.taken {
            if let Some(vertex) = pmx.vertices.get_mut(*index) {
                set_coords(vertex, self.channel, transform.point(Vec2::from(*uv)).into());
            }
        }
    }
}

/// Как PMX Editor держит развёртку в пределах.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UvBounds {
    /// Ушедшее за край целиком возвращается с другой стороны; иначе упирается в край.
    pub looped: bool,
    /// Нижняя граница — −1, а не 0.
    pub wide: bool,
}

impl UvGrab {
    /// То же, что [`UvGrab::apply`], но в пределах листа.
    pub fn apply_within(&self, pmx: &mut Pmx, transform: &UvTransform, bounds: UvBounds) {
        let low = if bounds.wide { -1.0 } else { 0.0 };
        let mut points: Vec<Vec2> = self.taken.iter().map(|(_, uv)| transform.point(Vec2::from(*uv))).collect();
        if !bounds.looped {
            points.iter_mut().for_each(|p| *p = p.max(Vec2::splat(low)).min(Vec2::ONE));
        } else if let UvTransform::Move(delta) = *transform {
            let least = points.iter().copied().fold(Vec2::INFINITY, Vec2::min);
            let most = points.iter().copied().fold(Vec2::NEG_INFINITY, Vec2::max);
            for axis in 0..2 {
                let back = match delta[axis] {
                    d if d > 0.0 && most[axis] > 1.0 => -1.0,
                    d if d < 0.0 && least[axis] < low => 1.0,
                    _ => continue,
                };
                points.iter_mut().for_each(|p| p[axis] += back);
            }
        }
        for ((index, _), point) in self.taken.iter().zip(points) {
            if let Some(vertex) = pmx.vertices.get_mut(*index) {
                set_coords(vertex, self.channel, point.into());
            }
        }
    }
}

/// Отразить точки относительно середины занятого ими прямоугольника: по
/// горизонтали (меняется U) или по вертикали (меняется V).
pub fn flip(pmx: &mut Pmx, vertices: &[usize], channel: usize, horizontal: bool) {
    if let Some(grab) = UvGrab::of_channel(pmx, vertices, channel) {
        let factors = if horizontal { Vec2::new(-1.0, 1.0) } else { Vec2::new(1.0, -1.0) };
        grab.apply(pmx, &UvTransform::Scale { pivot: grab.centre(), factors });
    }
}

/// Вписать точки в квадрат от 0 до 1, не меняя пропорций: большая сторона
/// занятого прямоугольника становится единицей, угол встаёт в начало координат.
pub fn fit(pmx: &mut Pmx, vertices: &[usize], channel: usize) {
    let Some(grab) = UvGrab::of_channel(pmx, vertices, channel) else { return };
    let (min, max) = grab.bounds();
    let side = (max - min).max_element();
    if side > 1e-9 {
        let scale = 1.0 / side;
        for (index, uv) in &grab.taken {
            set_coords(&mut pmx.vertices[*index], channel, ((Vec2::from(*uv) - min) * scale).into());
        }
    }
}

/// Скопировать координаты из одного набора в другой. Если такого набора в
/// модели ещё нет, он появляется.
pub fn copy_channel(pmx: &mut Pmx, vertices: &[usize], from: usize, to: usize) {
    pmx.header.additional_uv_count = pmx.header.additional_uv_count.max(to.min(4) as u8);
    for &index in vertices {
        if let Some(vertex) = pmx.vertices.get_mut(index) {
            let uv = coords(vertex, from);
            set_coords(vertex, to, uv);
        }
    }
}

/// Сшить развёртку: вершины, стоящие на модели в одной точке, получают
/// общие координаты — среднее. Возвращает число сшитых мест.
pub fn sew(pmx: &mut Pmx, vertices: &[usize], channel: usize) -> usize {
    let mut places: std::collections::HashMap<[u32; 3], Vec<usize>> = std::collections::HashMap::new();
    for &index in vertices {
        if let Some(vertex) = pmx.vertices.get(index) {
            places.entry(vertex.position.map(|c| (c + 0.0).to_bits())).or_default().push(index);
        }
    }
    let mut sewn = 0;
    for members in places.values().filter(|m| m.len() > 1) {
        let sum = members.iter().fold(Vec2::ZERO, |sum, i| sum + Vec2::from(coords(&pmx.vertices[*i], channel)));
        let mean: [f32; 2] = (sum / members.len() as f32).into();
        if members.iter().any(|i| coords(&pmx.vertices[*i], channel) != mean) {
            members.iter().for_each(|i| set_coords(&mut pmx.vertices[*i], channel, mean));
            sewn += 1;
        }
    }
    sewn
}

/// Какие места в списке граней занимает материал; пусто, если такого материала нет.
pub fn material_faces(pmx: &Pmx, material: usize) -> std::ops::Range<usize> {
    material_ranges(pmx).get(material).cloned().unwrap_or(0..0)
}

/// Вершины, из которых сложены грани материала, по возрастанию номеров.
pub fn material_vertices(pmx: &Pmx, material: usize) -> Vec<usize> {
    let Some(range) = material_ranges(pmx).get(material).cloned() else { return Vec::new() };
    let mut used: Vec<usize> = pmx.faces[range].iter().map(|v| *v as usize).filter(|v| *v < pmx.vertices.len()).collect();
    used.sort_unstable();
    used.dedup();
    used
}

/// Рёбра граней материала без повторов: пары номеров вершин, меньший первым.
pub fn material_edges(pmx: &Pmx, material: usize) -> Vec<[u32; 2]> {
    let Some(range) = material_ranges(pmx).get(material).cloned() else { return Vec::new() };
    let count = pmx.vertices.len() as u32;
    let mut edges: Vec<[u32; 2]> = Vec::with_capacity(range.len());
    for face in pmx.faces[range].as_chunks::<3>().0 {
        if face.iter().any(|v| *v >= count) {
            continue;
        }
        for (a, b) in [(face[0], face[1]), (face[1], face[2]), (face[2], face[0])] {
            if a != b {
                edges.push([a.min(b), a.max(b)]);
            }
        }
    }
    edges.sort_unstable();
    edges.dedup();
    edges
}

#[cfg(test)]
mod tests {
    use std::f32::consts::FRAC_PI_2;

    use mmd_format::pmx::Material;

    use super::*;

    /// Два треугольника с общей стороной в двух материалах; развёртка — прямоугольник 2×1.
    fn sheet() -> Pmx {
        let mut pmx = Pmx::default();
        for uv in [[0.0, 0.0], [2.0, 0.0], [2.0, 1.0], [0.0, 1.0]] {
            pmx.vertices.push(Vertex { uv, ..Vertex::default() });
        }
        pmx.faces = vec![0, 1, 2, 0, 2, 3];
        pmx.materials.push(Material { index_count: 3, ..Material::default() });
        pmx.materials.push(Material { index_count: 3, ..Material::default() });
        pmx
    }

    fn close(a: [f32; 2], b: [f32; 2]) -> bool {
        (Vec2::from(a) - Vec2::from(b)).length() < 1e-5
    }

    #[test]
    fn moved_past_the_edge_comes_back_from_the_other_side() {
        let vertex = |u| Vertex { uv: [u, 0.5], ..Vertex::default() };
        let start = Pmx { vertices: vec![vertex(0.5), vertex(0.9)], ..Pmx::default() };
        let grab = UvGrab::new(&start, &[0, 1]).unwrap();
        let moved = |by: f32, looped, wide| {
            let mut p = start.clone();
            grab.apply_within(&mut p, &UvTransform::Move(Vec2::new(by, 0.0)), UvBounds { looped, wide });
            [0, 1].map(|i| (p.vertices[i].uv[0] * 100.0).round() / 100.0)
        };
        assert_eq!(moved(0.2, true, false), [-0.3, 0.1]);
        assert_eq!(moved(0.2, false, false), [0.7, 1.0]);
        assert_eq!(moved(-0.6, true, false), [0.9, 1.3]);
        assert_eq!(moved(-0.6, true, true), [-0.1, 0.3]);
        assert_eq!(moved(-0.6, false, false), [0.0, 0.3]);
    }

    #[test]
    fn points_move_turn_and_stretch_from_the_grabbed_state() {
        let mut pmx = sheet();
        let grab = UvGrab::new(&pmx, &[0, 1, 2, 99]).unwrap();
        assert_eq!(grab.bounds(), (Vec2::ZERO, Vec2::new(2.0, 1.0)));
        assert_eq!(grab.centre(), Vec2::new(1.0, 0.5));
        assert_eq!(UvGrab::new(&pmx, &[99]), None);

        grab.apply(&mut pmx, &UvTransform::Move(Vec2::new(0.5, -1.0)));
        assert!(close(pmx.vertices[1].uv, [2.5, -1.0]));
        // Следующее преобразование считается от исходного состояния, а не от сдвинутого.
        grab.apply(&mut pmx, &UvTransform::Rotate { pivot: Vec2::ZERO, angle: FRAC_PI_2 });
        assert!(close(pmx.vertices[1].uv, [0.0, 2.0]), "{:?}", pmx.vertices[1].uv);
        grab.apply(&mut pmx, &UvTransform::Scale { pivot: grab.centre(), factors: Vec2::new(0.5, 2.0) });
        assert!(close(pmx.vertices[0].uv, [0.5, -0.5]) && close(pmx.vertices[2].uv, [1.5, 1.5]));
        assert_eq!(pmx.vertices[3].uv, [0.0, 1.0], "невзятая точка не тронута");
    }

    #[test]
    fn points_are_flipped_and_fitted_into_the_unit_square() {
        let mut pmx = sheet();
        flip(&mut pmx, &[0, 1, 2, 3], 0, true);
        assert!(close(pmx.vertices[0].uv, [2.0, 0.0]) && close(pmx.vertices[2].uv, [0.0, 1.0]));
        flip(&mut pmx, &[0, 1, 2, 3], 0, false);
        assert!(close(pmx.vertices[0].uv, [2.0, 1.0]) && close(pmx.vertices[2].uv, [0.0, 0.0]));

        // Большая сторона становится единицей, пропорции сохраняются.
        let mut pmx = sheet();
        pmx.vertices.iter_mut().for_each(|v| v.uv = [v.uv[0] + 5.0, v.uv[1] - 3.0]);
        fit(&mut pmx, &[0, 1, 2, 3], 0);
        assert!(close(pmx.vertices[0].uv, [0.0, 0.0]) && close(pmx.vertices[2].uv, [1.0, 0.5]));
        // Точки в одном месте вписывать не во что.
        let mut dot = sheet();
        dot.vertices.iter_mut().for_each(|v| v.uv = [0.3, 0.3]);
        fit(&mut dot, &[0, 1, 2, 3], 0);
        assert_eq!(dot.vertices[0].uv, [0.3, 0.3]);
    }

    #[test]
    fn extra_sets_are_copied_moved_and_seams_are_sewn() {
        let mut pmx = sheet();
        copy_channel(&mut pmx, &[1, 2], 0, 2);
        assert_eq!(
            (pmx.header.additional_uv_count, pmx.vertices[1].additional_uv[1], pmx.vertices[0].additional_uv[1]),
            (2, [2.0, 0.0, 0.0, 0.0], [0.0; 4])
        );
        let grab = UvGrab::of_channel(&pmx, &[1], 2).unwrap();
        grab.apply(&mut pmx, &UvTransform::Move(Vec2::ONE));
        assert_eq!((coords(&pmx.vertices[1], 2), pmx.vertices[1].uv), ([3.0, 1.0], [2.0, 0.0]), "основная развёртка не тронута");
        // Все четыре вершины образца стоят в одной точке модели.
        assert_eq!(sew(&mut pmx, &[0, 2], 0), 1);
        assert_eq!((pmx.vertices[0].uv, pmx.vertices[2].uv, pmx.vertices[1].uv), ([1.0, 0.5], [1.0, 0.5], [2.0, 0.0]));
        assert_eq!(sew(&mut pmx, &[0, 2], 0), 0);
    }

    #[test]
    fn a_material_knows_its_vertices_and_edges() {
        let pmx = sheet();
        assert_eq!(material_vertices(&pmx, 0), [0, 1, 2]);
        assert_eq!(material_vertices(&pmx, 1), [0, 2, 3]);
        assert_eq!(material_edges(&pmx, 1), [[0, 2], [0, 3], [2, 3]]);
        assert!(material_vertices(&pmx, 7).is_empty() && material_edges(&pmx, 7).is_empty());
    }
}
