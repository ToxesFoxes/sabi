//! Морф как разница двух моделей: собрать, показать в нужной силе, отразить слева направо.

use glam::Vec3;
use mmd_format::pmx::{MorphOffsets, Pmx, UvOffset, Vertex, VertexOffset};

/// Чем вершины `edited` отличаются от вершин `base` больше чем на `limit`.
/// `kind`: 0 — место, 1 — UV, 2..=5 — дополнительные UV.
pub fn difference(base: &Pmx, edited: &Pmx, kind: usize, limit: f32) -> MorphOffsets {
    let moved = |d: &[f32]| d.iter().any(|v| v.abs() > limit);
    let pairs = base.vertices.iter().zip(&edited.vertices).enumerate();
    if kind == 0 {
        let rows =
            pairs.map(|(i, (a, b))| VertexOffset { vertex: i as u32, offset: std::array::from_fn(|k| b.position[k] - a.position[k]) });
        return MorphOffsets::Vertex(rows.filter(|r| moved(&r.offset)).collect());
    }
    let rows = pairs.map(|(i, (a, b))| {
        let offset = match kind {
            1 => [b.uv[0] - a.uv[0], b.uv[1] - a.uv[1], 0.0, 0.0],
            n => std::array::from_fn(|k| b.additional_uv[n - 2][k] - a.additional_uv[n - 2][k]),
        };
        UvOffset { vertex: i as u32, offset }
    });
    MorphOffsets::Uv { channel: kind as u8 - 1, offsets: rows.filter(|r| moved(&r.offset)).collect() }
}

/// Сдвинуть вершины и развёртку так, как это делает морф силой `value`.
pub fn apply(pmx: &mut Pmx, offsets: &MorphOffsets, value: f32) {
    match offsets {
        MorphOffsets::Vertex(rows) => {
            for row in rows {
                if let Some(v) = pmx.vertices.get_mut(row.vertex as usize) {
                    (0..3).for_each(|k| v.position[k] += row.offset[k] * value);
                }
            }
        }
        MorphOffsets::Uv { channel, offsets } => {
            for row in offsets {
                let Some(v) = pmx.vertices.get_mut(row.vertex as usize) else { continue };
                match channel {
                    0 => (0..2).for_each(|k| v.uv[k] += row.offset[k] * value),
                    n => (0..4).for_each(|k| v.additional_uv[usize::from(*n) - 1][k] += row.offset[k] * value),
                }
            }
        }
        _ => {}
    }
}

/// Вернуть вершине место и развёртку, какие у неё были.
pub fn restore(v: &mut Vertex, from: &Vertex) {
    (v.position, v.normal, v.uv, v.additional_uv) = (from.position, from.normal, from.uv, from.additional_uv);
}

/// Самая близкая к точке вершина; из одинаково близких — та, что в `wanted`.
struct Near<'a> {
    order: Vec<(f32, u32)>,
    pmx: &'a Pmx,
}

impl<'a> Near<'a> {
    /// Дальше этого пару не ищут.
    const REACH: f32 = 1024.0;

    fn new(pmx: &'a Pmx) -> Self {
        let mut order: Vec<_> = pmx.vertices.iter().enumerate().map(|(i, v)| (v.position[0], i as u32)).collect();
        order.sort_by(|a, b| a.0.total_cmp(&b.0));
        Self { order, pmx }
    }

    fn find(&self, at: Vec3, wanted: &[bool]) -> Option<usize> {
        let middle = self.order.partition_point(|(x, _)| *x < at.x);
        let mut best: Option<(f32, bool, usize)> = None;
        // Вправо и влево от точки, пока одна только разница по X не больше найденного расстояния.
        for side in [true, false] {
            let mut n = middle;
            loop {
                let one = if side { self.order.get(n) } else { n.checked_sub(1).map(|n| &self.order[n]) };
                let Some(&(x, i)) = one else { break };
                if (x - at.x).abs() > best.map_or(Self::REACH, |b| b.0) {
                    break;
                }
                let i = i as usize;
                let far = Vec3::from(self.pmx.vertices[i].position).distance(at);
                let own = !wanted.get(i).copied().unwrap_or(false);
                if far <= Self::REACH && best.is_none_or(|b| (far, own) < (b.0, b.1)) {
                    best = Some((far, own, i));
                }
                n = if side { n + 1 } else { n - 1 };
            }
        }
        best.map(|b| b.2)
    }
}

/// Отразить сдвиг вершин `from` на вершины по другую сторону плоскости X = 0.
/// Пары ищутся по исходной модели. Возвращает, сколько вершин сдвинуто.
pub fn mirror(base: &Pmx, edited: &mut Pmx, from: &[usize]) -> usize {
    let mut moved = vec![false; base.vertices.len()];
    let (mut low, mut high) = (Vec3::INFINITY, Vec3::NEG_INFINITY);
    for &v in from.iter().filter(|v| **v < base.vertices.len()) {
        moved[v] = true;
        let at = Vec3::from(base.vertices[v].position) * Vec3::new(-1.0, 1.0, 1.0);
        (low, high) = (low.min(at), high.max(at));
    }
    (low, high) = (low - 1.0, high + 1.0);
    let near = Near::new(base);
    let count = base.vertices.len().min(edited.vertices.len());
    let mut done = 0;
    for v in (0..count).filter(|v| !moved[*v]) {
        let at = Vec3::from(base.vertices[v].position);
        if !(at.cmpge(low).all() && at.cmple(high).all()) {
            continue;
        }
        let Some(pair) = near.find(at * Vec3::new(-1.0, 1.0, 1.0), &moved).filter(|p| moved[*p] && *p < count) else { continue };
        let by = Vec3::from(edited.vertices[pair].position) - Vec3::from(base.vertices[pair].position);
        edited.vertices[v].position = (Vec3::from(edited.vertices[v].position) + by * Vec3::new(-1.0, 1.0, 1.0)).into();
        done += 1;
    }
    done
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model() -> Pmx {
        let mut pmx = Pmx::default();
        for x in [-2.0, 2.0, 2.0, 5.0, 0.0] {
            pmx.vertices.push(Vertex { position: [x, 1.0, 0.0], ..Default::default() });
        }
        pmx
    }

    #[test]
    fn a_morph_is_the_difference_of_two_models() {
        let (base, mut edited) = (model(), model());
        edited.vertices[1].position[1] += 0.5;
        edited.vertices[3].position[2] += 0.000001;
        edited.vertices[4].uv = [0.25, 0.0];
        let MorphOffsets::Vertex(rows) = difference(&base, &edited, 0, 0.00001) else { panic!("вершины") };
        assert_eq!(rows, [VertexOffset { vertex: 1, offset: [0.0, 0.5, 0.0] }]);
        let uv = difference(&base, &edited, 1, 0.00001);
        let mut half = model();
        apply(&mut half, &uv, 0.5);
        assert_eq!(half.vertices[4].uv, [0.125, 0.0]);
        assert_eq!(half.vertices[1], base.vertices[1]);
    }

    #[test]
    fn a_change_is_mirrored_to_the_nearest_vertex_across() {
        let (base, mut edited) = (model(), model());
        edited.vertices[1].position = [2.5, 1.5, 0.0];
        assert_eq!(mirror(&base, &mut edited, &[1]), 1);
        assert_eq!(edited.vertices[0].position, [-2.5, 1.5, 0.0]);
        // Ни сосед с той же стороны, ни середина с места не сошли.
        assert_eq!(edited.vertices[2..], base.vertices[2..]);
    }
}
