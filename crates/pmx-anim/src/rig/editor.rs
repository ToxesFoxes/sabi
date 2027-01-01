//! Расчёт поз окна «Трансформации» и проигрывателя PMX Editor. От MMD он отличается тем, что место кости
//! считается один раз, в её очередь, от того места, где родитель стоит сейчас: кость, посчитанная раньше
//! родителя, отрывается от него, и так видна ошибка порядка деформации. Свой здесь и расчёт IK.

use glam::{Mat3, Mat4, Quat, Vec3};
use mmd_format::pmx::{MorphOffsets, Pmx};

use super::{IkData, Rig, State, valid};

/// Ближе этого (в квадрате) цель IK считается достигнутой.
const REACHED: f32 = 1e-8;
/// Дальше этого средний из трёх углов звена не заходит: за ним остальные два сливаются.
const STEEP: f32 = 1.535_889;

/// Какие морфы и с каким весом действуют, по порядку: состав группы стоит на её месте, а группа внутри группы не в счёт.
pub(super) fn uses(pmx: &Pmx, weights: &[f32]) -> Vec<(usize, f32)> {
    let mut all = Vec::new();
    for (i, (morph, &weight)) in pmx.morphs.iter().zip(weights).enumerate().filter(|(_, (_, w))| **w != 0.0) {
        let MorphOffsets::Group(rows) = &morph.offsets else {
            all.push((i, weight));
            continue;
        };
        let members = rows.iter().filter_map(|row| Some((valid(row.morph, pmx.morphs.len())?, weight * row.ratio)));
        all.extend(members.filter(|(member, weight)| *weight != 0.0 && !matches!(pmx.morphs[*member].offsets, MorphOffsets::Group(_))));
    }
    all
}

/// Что дают костям костные морфы: повороты складываются от первого морфа к последнему.
pub(super) fn morphed(pmx: &Pmx, uses: &[(usize, f32)]) -> Vec<(Quat, Vec3)> {
    let mut given = vec![(Quat::IDENTITY, Vec3::ZERO); pmx.bones.len()];
    for &(morph, weight) in uses {
        let MorphOffsets::Bone(rows) = &pmx.morphs[morph].offsets else { continue };
        for row in rows {
            let Some(bone) = valid(row.bone, pmx.bones.len()) else { continue };
            let (turn, shift) = &mut given[bone];
            let rotation = Quat::from_array(row.rotation);
            if rotation.length_squared() > 1e-12 {
                *turn = (Quat::IDENTITY.slerp(rotation.normalize(), weight) * *turn).normalize();
            }
            *shift += Vec3::from(row.translation) * weight;
        }
    }
    given
}

/// Полное движение кости от родителя, без её места в модели, и поворот IK в нём.
pub(super) fn whole(s: &State) -> (Mat4, Quat) {
    let ik = if s.in_ik { s.ik_rotation } else { Quat::IDENTITY };
    let (own, translation) = s.own;
    (Mat4::from_scale_rotation_translation(Vec3::ONE + s.growth, (ik * own).normalize(), translation), ik)
}

impl Rig {
    /// Приготовить кости к расчёту: до своей очереди каждая стоит в начале координат, а тело её видит на исходном месте.
    pub(super) fn ready_as_editor(&self, state: &mut [State], ik_off: &[bool]) {
        for (s, node) in state.iter_mut().zip(&self.nodes) {
            (s.ik_rotation, s.shown) = (s.ik_from, Mat4::from_translation(node.bind));
        }
        for (i, node) in self.nodes.iter().enumerate() {
            if let Some(ik) = node.ik.as_ref().filter(|_| !ik_off.get(i).copied().unwrap_or(false)) {
                ik.links.iter().for_each(|link| state[link.bone].in_ik = true);
            }
        }
    }

    pub(super) fn run_as_editor(&self, state: &mut [State], ik_off: &[bool], after_physics: bool) {
        let turn = || self.order.iter().copied().filter(|i| self.nodes[*i].after_physics == after_physics);
        for i in turn().collect::<Vec<_>>() {
            if state[i].pinned {
                continue;
            }
            self.place_whole(state, i, ik_off, 0);
        }
        // Вершины идут за костью такой, какой она стала к концу своей очереди.
        turn().for_each(|i| state[i].shown = state[i].global);
    }

    /// Посчитать кость вместе с её IK. Цель IK бывает и сама костью IK: её IK срабатывает первым. `depth` — сколько их уже
    /// вложено: два IK, ставшие целями друг друга, у PMX Editor не кончаются никогда.
    fn place_whole(&self, state: &mut [State], i: usize, ik_off: &[bool], depth: usize) {
        self.place(state, i);
        let on = !ik_off.get(i).copied().unwrap_or(false);
        if let Some(ik) = self.nodes[i].ik.as_ref().filter(|_| on && depth < 8) {
            self.reach(state, i, ik, ik_off, depth);
        }
    }

    /// Посчитать кость целиком: своё движение, влияние и поворот IK.
    fn place(&self, state: &mut [State], i: usize) {
        let node = &self.nodes[i];
        let (mut rotation, mut translation) = (state[i].rotation, state[i].translation);
        if let Some(source) = node.inherit {
            let (s, from) = (state[source], &self.nodes[source]);
            if node.inherit_rotation {
                // «Локально» — значит, вместе со всем, что источнику передали его родители.
                let mut turn = match (node.inherit_local, from.inherit_rotation) {
                    (true, _) => turn_of(&s.global),
                    (false, true) => s.passed_rotation,
                    (false, false) => s.rotation,
                };
                if s.in_ik && !node.inherit_local {
                    turn = s.ik_rotation * turn;
                }
                rotation *= Quat::IDENTITY.slerp(turn.normalize(), node.inherit_ratio);
                state[i].passed_rotation = rotation;
            }
            if node.inherit_translation {
                let shift = match (node.inherit_local, from.inherit_translation) {
                    (true, _) => s.global.w_axis.truncate() - from.bind,
                    (false, true) => s.passed_translation,
                    (false, false) => s.translation,
                };
                translation += shift * node.inherit_ratio;
                state[i].passed_translation = translation;
            }
        }
        state[i].own = (rotation, translation);
        self.settle(state, i);
    }

    /// Поставить кость по уже известным поворотам от того места, где сейчас родитель.
    fn settle(&self, state: &mut [State], i: usize) {
        let node = &self.nodes[i];
        let s = &state[i];
        if s.pinned {
            return;
        }
        let local = Mat4::from_translation(node.offset) * whole(s).0;
        state[i].global = node.parent.map_or(local, |parent| state[parent].global * local);
    }

    /// Подтянуть цель IK к кости `goal`. Расчёт всегда начинается с нулевых поворотов, и его итог — последний шаг.
    fn reach(&self, state: &mut [State], goal: usize, ik: &IkData, ik_off: &[bool], depth: usize) {
        if ik.links.is_empty() {
            return;
        }
        ik.links.iter().for_each(|link| state[link.bone].ik_rotation = Quat::IDENTITY);
        let wanted = at(&state[goal]);
        let reached = |state: &[State]| at(&state[ik.target]).distance_squared(wanted) < REACHED;
        self.place_whole(state, ik.target, ik_off, depth + 1);
        if reached(state) {
            return;
        }
        ik.links.iter().rev().for_each(|link| self.place(state, link.bone));
        self.place(state, ik.target);
        if reached(state) {
            return;
        }
        for round in 0..ik.loops {
            for n in 0..ik.links.len() {
                self.turn_link(state, ik, n, wanted, round < ik.loops / 2);
            }
            if reached(state) {
                break;
            }
        }
    }

    /// Повернуть звено. В первой половине повторов (`early`) звено с одной осью гнётся только вокруг неё,
    /// а угол за пределом отражается от него.
    fn turn_link(&self, state: &mut [State], ik: &IkData, n: usize, wanted: Vec3, early: bool) {
        let link = &ik.links[n];
        let only = link.limit.map(|(low, high)| [0, 1, 2].map(|a| low[a] != 0.0 || high[a] != 0.0));
        if only == Some([false; 3]) {
            return;
        }
        let here = at(&state[link.bone]);
        let (from, to) = ((here - at(&state[ik.target])).normalize_or_zero(), (here - wanted).normalize_or_zero());
        let parent = self.nodes[link.bone].parent.map_or(Mat3::IDENTITY, |parent| Mat3::from_mat4(state[parent].global));
        let across = from.cross(to);
        let along = |axis: Vec3| if across.dot(parent * axis) >= 0.0 { axis } else { -axis };
        let axis = match only.filter(|_| early) {
            Some([true, false, false]) => along(Vec3::X),
            Some([false, true, false]) => along(Vec3::Y),
            Some([false, false, true]) => along(Vec3::Z),
            _ => (parent.transpose() * across).normalize_or_zero(),
        };
        // Предел шага растёт к началу цепочки.
        let angle = from.dot(to).clamp(-1.0, 1.0).acos().min(ik.limit_angle * (n + 1) as f32);
        let own = state[link.bone].own.0;
        let mut turn = state[link.bone].ik_rotation;
        if axis != Vec3::ZERO {
            turn = (Quat::from_axis_angle(axis, angle) * turn).normalize();
        }
        if let Some(limit) = link.limit {
            turn = (limited(turn * own, limit, early) * own.inverse()).normalize();
        }
        state[link.bone].ik_rotation = turn;
        ik.links[..=n].iter().rev().for_each(|link| self.settle(state, link.bone));
        self.place(state, ik.target);
    }
}

pub(super) fn at(state: &State) -> Vec3 {
    state.global.w_axis.truncate()
}

/// Поворот без размера. Сжатая в точку кость считается не повёрнутой.
fn turn_of(place: &Mat4) -> Quat {
    let axes = Mat3::from_mat4(*place);
    let turn = Mat3::from_cols(axes.x_axis.normalize_or(Vec3::X), axes.y_axis.normalize_or(Vec3::Y), axes.z_axis.normalize_or(Vec3::Z));
    Some(Quat::from_mat3(&turn)).filter(|turn| turn.is_finite()).unwrap_or(Quat::IDENTITY)
}

/// Удержать поворот звена в пределах. Порядок углов зависит от того, какая ось не выходит за четверть оборота.
pub(super) fn limited(rotation: Quat, (low, high): (Vec3, Vec3), mirror: bool) -> Quat {
    use std::f32::consts::FRAC_PI_2;
    let m = Mat3::from_quat(rotation);
    let (x, y, z) = (m.x_axis, m.y_axis, m.z_axis);
    let steep = |sin: f32| sin.clamp(-1.0, 1.0).asin().clamp(-STEEP, STEEP);
    let held = |angles: Vec3| {
        let one = |a: usize| hold(angles[a], low[a], high[a], mirror);
        (Quat::from_rotation_x(one(0)), Quat::from_rotation_y(one(1)), Quat::from_rotation_z(one(2)))
    };
    let narrow = |a: usize| -FRAC_PI_2 < low[a] && high[a] < FRAC_PI_2;
    if narrow(0) {
        let (x, y, z) = held(Vec3::new(steep(-z.y), z.x.atan2(z.z), x.y.atan2(y.y)));
        y * x * z
    } else if narrow(1) {
        let (x, y, z) = held(Vec3::new(y.z.atan2(z.z), steep(-x.z), x.y.atan2(x.x)));
        z * y * x
    } else {
        let (x, y, z) = held(Vec3::new(y.z.atan2(y.y), z.x.atan2(x.x), steep(-y.x)));
        x * z * y
    }
}

fn hold(angle: f32, low: f32, high: f32, mirror: bool) -> f32 {
    let (edge, back) = if angle < low {
        (low, 2.0 * low - angle)
    } else if angle > high {
        (high, 2.0 * high - angle)
    } else {
        return angle;
    };
    if mirror && (low..=high).contains(&back) { back } else { edge }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn angles_within_the_limits_are_kept_in_every_order() {
        let turn = Quat::from_rotation_z(0.5) * Quat::from_rotation_y(-0.4) * Quat::from_rotation_x(0.3);
        let wide = Vec3::splat(3.0);
        for order in [Vec3::new(1.5, 3.0, 3.0), Vec3::new(3.0, 1.5, 3.0), wide] {
            assert!(limited(turn, (-order, order), true).angle_between(turn) < 1e-3, "{order}");
        }
    }

    #[test]
    fn an_angle_beyond_the_limit_is_mirrored_only_at_first() {
        assert!((hold(-0.2, 0.0, 1.0, true) - 0.2).abs() < 1e-6);
        assert!((hold(1.3, 0.0, 1.0, true) - 0.7).abs() < 1e-6);
        assert_eq!((hold(-0.2, 0.0, 1.0, false), hold(-1.5, 0.0, 1.0, true), hold(0.5, 0.0, 1.0, true)), (0.0, 0.0, 0.5));
    }
}
