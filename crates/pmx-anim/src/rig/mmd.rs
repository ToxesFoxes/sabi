//! Расчёт поз MMD 9.31: слой считается целиком — кости, потом его IK, потом то, что идёт за звеньями IK.
//! Порядок действий и числа взяты из самой программы (функция 0x1400ba200), а итог сверен с живой MMD.

use std::f32::consts::PI;

use glam::{Mat3, Quat, Vec3};
use mmd_format::pmx::Pmx;

use super::editor::{at, limited};
use super::{IkData, IkLinkData, Node, Rig, Staged, State};

/// Направления от звена на конец цепочки и на кость IK ближе этого (в квадрате): цель достигнута.
const REACHED: f32 = 1e-7;

/// Наименьший сгиб колена модели PMD, полградуса.
const LEAST_BEND: f32 = PI / 360.0;

impl Staged<'_> {
    /// Посчитать по слоям кости одной из двух очередей: «до физики» или «после».
    pub(super) fn run_as_mmd(&mut self, after_physics: bool) {
        // Связка от кости, которую MMD считает позже, берёт у неё итог прошлого расчёта. Стоящая поза от этого верна,
        // а в движении MMD отстаёт на расчёт; здесь считается заново, пока не сойдётся, и отставания нет.
        for _ in 0..self.rig.late {
            self.run_once(after_physics);
            for (i, _) in self.rig.nodes.iter().enumerate().filter(|(_, node)| node.after_physics == after_physics) {
                (self.state[i].ik_rotation, self.state[i].in_ik) = (Quat::IDENTITY, false);
                self.rig.update_local(&mut self.state, i);
                // От прошлого расчёта остаётся только поворот: сдвиг MMD каждый раз начинает с собственного.
                self.state[i].passed_translation = self.state[i].translation;
            }
        }
        self.run_once(after_physics);
    }

    fn run_once(&mut self, after_physics: bool) {
        let (rig, state) = (self.rig, &mut self.state);
        let turn: Vec<(i32, usize)> = rig.turns.iter().filter(|t| t.0 == after_physics).map(|t| (t.1, t.3)).collect();
        for layer in turn.chunk_by(|a, b| a.0 == b.0) {
            let bones = || layer.iter().map(|(_, bone)| *bone);
            for bone in bones() {
                rig.update_inherited(state, bone);
                rig.settle_as_mmd(state, bone);
            }
            let mut on: Vec<usize> = bones().filter(|bone| !self.ik_off.get(*bone).copied().unwrap_or(false)).collect();
            on.sort_unstable();
            for goal in on {
                if let Some(ik) = &rig.nodes[goal].ik {
                    rig.solve_ik(state, goal, ik);
                }
            }
            for bone in bones() {
                if !state[bone].in_ik && rig.follows_ik(state, bone) {
                    rig.update_inherited(state, bone);
                    rig.settle_as_mmd(state, bone);
                }
            }
        }
        // MMD детей повёрнутых звеньев может оставить на старом месте; здесь они встают за своими родителями.
        rig.roots.iter().for_each(|root| rig.update_global(state, *root));
    }
}

/// Очередь костей, какой её строит MMD: «после физики», слой, сколько над костью родителей, номер.
/// Ребёнок не считается раньше родителя, а всё, что висит на звеньях и концах IK, — слоем позже них. Кость, чья связка
/// идёт от звена, и всё, что на ней, остаётся в своём слое.
pub(super) fn turns(pmx: &Pmx, nodes: &[Node], pmd: bool) -> Vec<(bool, i32, usize, usize)> {
    let (mut links, mut ends) = (vec![false; nodes.len()], vec![false; nodes.len()]);
    for ik in nodes.iter().filter_map(|node| node.ik.as_ref()) {
        ik.links.iter().for_each(|link| links[link.bone] = true);
        ends[ik.target] = true;
    }
    let led = |bone: usize| links[bone] || ends[bone];
    let mut layers: Vec<i32> = pmx.bones.iter().map(|bone| bone.layer).collect();
    let mut follows = vec![false; nodes.len()];
    let mut turns = Vec::with_capacity(nodes.len());
    for i in 0..nodes.len() {
        let parent = nodes[i].parent;
        follows[i] = parent.is_some_and(|p| follows[p]) || nodes[i].inherit.is_some_and(|source| links[source]);
        if let Some(parent) = parent.filter(|_| !pmd && !follows[i]) {
            layers[i] = layers[i].max(layers[parent]) + i32::from(led(parent) && !led(i));
        }
        let depth = std::iter::successors(parent, |bone| nodes[*bone].parent).count();
        turns.push((nodes[i].after_physics, layers[i], depth, i));
    }
    turns.sort_unstable();
    turns
}

/// Сколько раз повторить расчёт, чтобы дошло всё одолженное у костей, которые считаются позже. Обычно ни разу.
pub(super) fn late(nodes: &[Node], turns: &[(bool, i32, usize, usize)]) -> usize {
    let mut place = vec![0; nodes.len()];
    turns.iter().enumerate().for_each(|(at, turn)| place[turn.3] = at);
    let waits = |i: usize| {
        nodes[i]
            .inherit
            .is_some_and(|from| place[from] > place[i] && nodes[from].after_physics == nodes[i].after_physics && !above(nodes, i, from))
    };
    (0..nodes.len()).filter(|i| waits(*i)).count().min(3)
}

/// Лежит ли кость `bone` над костью `under`: одолжить у собственного потомка — круг, который не сходится.
fn above(nodes: &[Node], bone: usize, under: usize) -> bool {
    std::iter::successors(nodes[under].parent, |at| nodes[*at].parent).any(|at| at == bone)
}

impl Rig {
    /// Идёт ли связка кости, своя или через другие связки, от звена включённого IK.
    fn follows_ik(&self, state: &[State], bone: usize) -> bool {
        let mut source = self.nodes[bone].inherit;
        for _ in 0..self.nodes.len() {
            match source {
                Some(from) if state[from].in_ik => return true,
                Some(from) => source = self.nodes[from].inherit,
                None => return false,
            }
        }
        false
    }

    /// Подтянуть цель IK к кости `goal`, поворачивая звенья цепочки по очереди. Итог — последний шаг.
    fn solve_ik(&self, state: &mut [State], goal: usize, ik: &IkData) {
        if ik.links.is_empty() {
            return;
        }
        // Связку поворота MMD у звеньев и у конца цепочки при расчёте IK не учитывает.
        for bone in ik.links.iter().map(|link| link.bone).chain([ik.target]) {
            state[bone].inherited_rotation = Quat::IDENTITY;
            self.update_local(state, bone);
        }
        ik.links.iter().for_each(|link| state[link.bone].in_ik = true);
        // До первого шага звенья и конец цепочки стоят там, где их застал расчёт: стопа после IK ноги — на новом
        // месте, а её носок ещё на прежнем. От этого зависит, как стопа провернётся.
        let wanted = at(&state[goal]);
        // Повторов не меньше, чем шагов предельной длины в четырёх полуоборотах.
        let least = if self.pmd || ik.limit_angle <= 0.0 { 0 } else { (4.0 * PI / ik.limit_angle).min(360.0) as usize };
        let loops = ik.loops.max(least);
        'search: for round in 0..loops {
            for n in 0..ik.links.len() {
                if !self.turn_link_as_mmd(state, ik, n, wanted, round < loops / 2)
                    && !((round, n) == (0, 0) && self.unlock(state, ik, wanted))
                {
                    break 'search;
                }
                ik.links[..=n].iter().rev().for_each(|link| self.settle_as_mmd(state, link.bone));
                self.settle_as_mmd(state, ik.target);
            }
        }
    }

    /// Совсем прямая нога, чья цель лежит на ней самой, в MMD не сгибается: конец уже «смотрит» на цель, хотя до неё
    /// далеко. Это огрех, и здесь такому колену даётся наименьший сгиб, какой ему разрешён, а дальше идёт обычный расчёт.
    fn unlock(&self, state: &mut [State], ik: &IkData, wanted: Vec3) -> bool {
        let link = &ik.links[0];
        let here = at(&state[link.bone]);
        if here.distance(wanted) > here.distance(at(&state[ik.target])) * 0.999 {
            return false;
        }
        let bend = match link.limit {
            Some(limit) => limited(state[link.bone].rotation, limit, false),
            None if link.knee => Quat::from_rotation_x(-LEAST_BEND),
            None => return false,
        };
        state[link.bone].ik_rotation = (bend * state[link.bone].rotation.inverse()).normalize();
        self.update_local(state, link.bone);
        bend.angle_between(state[link.bone].rotation) > 1e-4
    }

    /// Поставить одну кость по родителю, не трогая её детей.
    fn settle_as_mmd(&self, state: &mut [State], bone: usize) {
        if state[bone].pinned {
            return;
        }
        let base = state[bone].outside.or_else(|| self.nodes[bone].parent.map(|parent| state[parent].global));
        state[bone].global = base.map_or(state[bone].local, |base| base * state[bone].local);
    }

    /// Повернуть звено. Ложь — конец цепочки уже смотрит на цель. В первой половине повторов (`early`) звено
    /// с одной осью гнётся только вокруг неё, а угол за пределом отражается от него.
    fn turn_link_as_mmd(&self, state: &mut [State], ik: &IkData, n: usize, wanted: Vec3, early: bool) -> bool {
        let link = &ik.links[n];
        let here = at(&state[link.bone]);
        let (from, to) = ((here - at(&state[ik.target])).normalize_or_zero(), (here - wanted).normalize_or_zero());
        if from.distance_squared(to) < REACHED {
            return false;
        }
        let parent = match (state[link.bone].outside, self.nodes[link.bone].parent) {
            (Some(place), _) => Mat3::from_mat4(place),
            (None, Some(parent)) => Mat3::from_mat4(state[parent].global),
            (None, None) => Mat3::IDENTITY,
        };
        let across = from.cross(to);
        let along = |axis: Vec3| if across.dot(parent * axis) >= 0.0 { axis } else { -axis };
        let (mut axis, mut share) = ((parent.transpose() * across).normalize_or_zero(), 1.0);
        if link.knee {
            axis = along(Vec3::X);
        } else if let Some(only) = link.single_axis().filter(|_| early) {
            axis = along(only);
        } else if let Some(fixed) = link.axis {
            (share, axis) = (axis.dot(fixed), fixed);
        }
        // Предел шага растёт к началу цепочки.
        let limit = ik.limit_angle * (n + 1) as f32;
        let angle = (from.dot(to).clamp(-1.0, 1.0).acos() * share).clamp(-limit, limit);
        let own = state[link.bone].rotation;
        let mut turn = state[link.bone].ik_rotation * own;
        if axis != Vec3::ZERO {
            turn = (Quat::from_axis_angle(axis, angle) * turn).normalize();
        }
        if link.knee {
            // Колено PMD назад не гнётся: лишний изгиб отражается.
            if turn.y * turn.z + turn.x * turn.w > 0.0 {
                turn.x = -turn.x;
            }
        } else if let Some(limit) = link.limit {
            turn = limited(turn, limit, early);
        }
        state[link.bone].ik_rotation = (turn * own.inverse()).normalize();
        self.update_local(state, link.bone);
        true
    }
}

impl IkLinkData {
    /// Единственная ось, вокруг которой звену разрешено гнуться.
    fn single_axis(&self) -> Option<Vec3> {
        let (low, high) = self.limit?;
        let still = [0, 1, 2].map(|a| low[a] == 0.0 && high[a] == 0.0);
        match still {
            [_, true, true] => Some(Vec3::X),
            [true, _, true] => Some(Vec3::Y),
            [true, true, _] => Some(Vec3::Z),
            _ => None,
        }
    }
}
