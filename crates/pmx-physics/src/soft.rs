//! Мягкие тела: ткань, верёвка, упругий объём. Считаются методом положений
//! (XPBD): вершины падают, рёбра держат длину, закреплённые вершины едут за
//! костями, а привязанные — за твёрдыми телами. Это предпросмотр: Bullet, на
//! который рассчитаны параметры формата, считает их своим способом.

use std::collections::{BTreeSet, HashMap};

use glam::{Mat4, Vec3};
use mmd_format::pmx::{BodyShape, Pmx, SoftBody, SoftBodyFlags, SoftBodyShape};
use pmx_anim::Deformed;

use crate::{GRAVITY, World};

const STEP: f32 = 1.0 / 120.0;
const MAX_STEPS: usize = 8;

struct Link {
    a: usize,
    b: usize,
    length: f32,
    /// Доля поправки за один проход: 1 — ребро не тянется.
    stiffness: f32,
}

struct Cloth {
    /// Узел — место на сетке; вершины шва, стоящие в одной точке, делят узел.
    node_of: Vec<(usize, usize)>,
    faces: Vec<[usize; 3]>,
    now: Vec<Vec3>,
    before: Vec<Vec3>,
    /// Узлы, закреплённые намертво: идут за своей вершиной.
    pinned: Vec<(usize, usize)>,
    /// Узел, твёрдое тело и место узла в осях тела.
    anchored: Vec<(usize, usize, Vec3)>,
    links: Vec<Link>,
    passes: usize,
    damping: f32,
    margin: f32,
    pressure: f32,
    volume: f32,
    group: u8,
    mask: u16,
}

/// Мягкие тела одной модели.
pub struct SoftWorld {
    cloths: Vec<Cloth>,
    pending: f32,
}

fn volume(nodes: &[Vec3], faces: &[[usize; 3]]) -> f32 {
    faces.iter().map(|f| nodes[f[0]].dot(nodes[f[1]].cross(nodes[f[2]])) / 6.0).sum()
}

impl Cloth {
    fn new(pmx: &Pmx, soft: &SoftBody, posed: &[Deformed]) -> Option<Self> {
        let material = usize::try_from(soft.material).ok().filter(|m| *m < pmx.materials.len())?;
        let start: usize = pmx.materials[..material].iter().map(|m| m.index_count.max(0) as usize).sum();
        let own = pmx.faces.get(start..start + pmx.materials[material].index_count.max(0) as usize)?;
        let mut places: HashMap<[u32; 3], usize> = HashMap::new();
        let (mut node_of, mut rest, mut now, mut of_vertex) = (Vec::new(), Vec::new(), Vec::new(), HashMap::new());
        for &vertex in own {
            let v = vertex as usize;
            if of_vertex.contains_key(&v) {
                continue;
            }
            let (place, shown) = (pmx.vertices.get(v)?.position, posed.get(v)?.position);
            let node = *places.entry(place.map(|c| (c + 0.0).to_bits())).or_insert_with(|| {
                rest.push(Vec3::from(place));
                now.push(Vec3::from(shown));
                rest.len() - 1
            });
            of_vertex.insert(v, node);
            node_of.push((v, node));
        }
        if rest.iter().any(|p| !p.is_finite()) || rest.len() < 2 {
            return None;
        }
        let faces: Vec<[usize; 3]> = own.as_chunks::<3>().0.iter().map(|f| f.map(|v| of_vertex[&(v as usize)])).collect();
        let mut near: Vec<BTreeSet<usize>> = vec![BTreeSet::new(); rest.len()];
        for f in &faces {
            for (a, b) in [(f[0], f[1]), (f[1], f[2]), (f[2], f[0])] {
                if a != b {
                    near[a].insert(b);
                    near[b].insert(a);
                }
            }
        }
        let stretch = if soft.lst.is_finite() { soft.lst.clamp(0.02, 1.0) } else { 1.0 };
        let mut links: Vec<Link> = Vec::new();
        for (a, around) in near.iter().enumerate() {
            for &b in around.iter().filter(|b| **b > a) {
                links.push(Link { a, b, length: rest[a].distance(rest[b]), stiffness: stretch });
            }
        }
        // Связи через одну вершину не дают ткани складываться как бумаге.
        if soft.flags.contains(SoftBodyFlags::B_LINK) || soft.shape == SoftBodyShape::Rope {
            let bend = stretch * if soft.bending_link_distance > 2 { 0.5 } else { 0.2 };
            let far = |a: usize| near[a].iter().flat_map(|n| near[*n].iter().copied()).collect::<BTreeSet<usize>>();
            for a in 0..rest.len() {
                links.extend(far(a).into_iter().filter(|b| *b > a && !near[a].contains(b)).map(|b| Link {
                    a,
                    b,
                    length: rest[a].distance(rest[b]),
                    stiffness: bend,
                }));
            }
        }
        let node = |v: u32| of_vertex.get(&(v as usize)).copied();
        let place_of = |body: usize| {
            let b = pmx.rigid_bodies.get(body)?;
            Some(Mat4::from_rotation_translation(crate::rotation(b.rotation), b.position.into()))
        };
        Some(Self {
            pinned: soft.pins.iter().filter_map(|v| Some((node(*v)?, *v as usize))).collect(),
            anchored: soft
                .anchors
                .iter()
                .filter_map(|a| {
                    let (node, body) = (node(a.vertex)?, usize::try_from(a.rigid_body).ok()?);
                    Some((node, body, place_of(body)?.inverse().transform_point3(rest[node])))
                })
                .collect(),
            volume: volume(&rest, &faces),
            passes: (soft.p_it.max(1) as usize * 6).min(60),
            damping: if soft.dp.is_finite() { soft.dp.clamp(0.0, 1.0) } else { 0.0 },
            margin: if soft.margin.is_finite() { soft.margin.clamp(0.0, 1.0) * 0.2 } else { 0.0 },
            pressure: if soft.pr.is_finite() { soft.pr.max(0.0) } else { 0.0 },
            group: soft.group & 15,
            mask: soft.collision_mask,
            before: now.clone(),
            now,
            node_of,
            faces,
            links,
        })
    }

    fn step(&mut self, posed: &[Deformed], share: f32, world: Option<&World>, obstacles: &[Obstacle], floor: bool) {
        let keep = 1.0 - self.damping.max(0.004);
        for (now, before) in self.now.iter_mut().zip(&mut self.before) {
            let speed = (*now - *before) * keep;
            *before = *now;
            // Скорость ограничена: рывок позы не должен разорвать ткань.
            *now += speed.clamp_length_max(2.0) + world.map_or(Vec3::NEG_Y * GRAVITY, |w| w.gravity.into()) * STEP * STEP;
        }
        let mut fixed = vec![false; self.now.len()];
        for &(node, vertex) in &self.pinned {
            if let Some(v) = posed.get(vertex) {
                self.now[node] = self.before[node].lerp(v.position.into(), share);
                fixed[node] = true;
            }
        }
        for &(node, body, local) in &self.anchored {
            if let Some(place) = world.and_then(|w| w.body(body)) {
                self.now[node] = place.transform_point3(local);
                fixed[node] = true;
            }
        }
        for _ in 0..self.passes {
            for link in &self.links {
                let (free_a, free_b) = (!fixed[link.a], !fixed[link.b]);
                if !free_a && !free_b {
                    continue;
                }
                let gap = self.now[link.b] - self.now[link.a];
                let length = gap.length();
                if length < 1e-9 {
                    continue;
                }
                let push = gap * ((length - link.length) / length * link.stiffness);
                match (free_a, free_b) {
                    (true, true) => {
                        self.now[link.a] += push * 0.5;
                        self.now[link.b] -= push * 0.5;
                    }
                    (true, false) => self.now[link.a] += push,
                    _ => self.now[link.b] -= push,
                }
            }
        }
        // Давление держит объём замкнутой сетки.
        if self.pressure > 0.0 && self.volume.abs() > 1e-6 {
            let lost = (1.0 - volume(&self.now, &self.faces) / self.volume).clamp(-1.0, 1.0);
            let force = lost * (self.pressure / 100.0).min(1.0) * 0.3 * self.volume.signum();
            let old = self.now.clone();
            for f in &self.faces {
                let normal = (old[f[1]] - old[f[0]]).cross(old[f[2]] - old[f[0]]).normalize_or_zero();
                f.iter().filter(|n| !fixed[**n]).for_each(|n| self.now[*n] += normal * force);
            }
        }
        for obstacle in obstacles.iter().filter(|o| self.mask & (1 << o.group) != 0 && o.mask & (1 << self.group) != 0) {
            for (node, now) in self.now.iter_mut().enumerate().filter(|(n, _)| !fixed[*n]) {
                if let Some(out) = obstacle.push_out(*now, self.margin) {
                    *now = out;
                    // Трение: скользящий по телу узел теряет часть скорости.
                    self.before[node] = self.before[node].lerp(out, 0.2);
                }
            }
        }
        if floor {
            for (node, now) in self.now.iter_mut().enumerate().filter(|(_, p)| p.y < 0.0) {
                now.y = 0.0;
                self.before[node] = self.before[node].lerp(*now, 0.3);
            }
        }
    }
}

/// Твёрдое тело, мешающее ткани, в нынешнем положении.
struct Obstacle {
    place: Mat4,
    inverse: Mat4,
    shape: BodyShape,
    size: Vec3,
    group: u8,
    mask: u16,
    reach: f32,
}

impl Obstacle {
    /// Ближайшая точка снаружи тела, если `p` внутри.
    fn push_out(&self, p: Vec3, margin: f32) -> Option<Vec3> {
        if p.distance_squared(self.place.w_axis.truncate()) > (self.reach + margin).powi(2) {
            return None;
        }
        let local = self.inverse.transform_point3(p);
        let out = match self.shape {
            BodyShape::Box => {
                let size = self.size + Vec3::splat(margin);
                let depth = size - local.abs();
                if depth.min_element() <= 0.0 {
                    return None;
                }
                let axis = depth.min_position();
                let mut out = local;
                out[axis] = size[axis] * if local[axis] < 0.0 { -1.0 } else { 1.0 };
                out
            }
            shape => {
                let half = if shape == BodyShape::Capsule { self.size.y * 0.5 } else { 0.0 };
                let centre = Vec3::Y * local.y.clamp(-half, half);
                let radius = self.size.x + margin;
                let gap = local - centre;
                if gap.length_squared() >= radius * radius {
                    return None;
                }
                centre + gap.normalize_or(Vec3::X) * radius
            }
        };
        Some(self.place.transform_point3(out))
    }
}

impl SoftWorld {
    /// `posed` — вершины в нынешней позе: ткань начинает с них.
    pub fn new(pmx: &Pmx, posed: &[Deformed]) -> Self {
        Self { cloths: pmx.soft_bodies.iter().filter_map(|b| Cloth::new(pmx, b, posed)).collect(), pending: 0.0 }
    }

    pub fn is_empty(&self) -> bool {
        self.cloths.is_empty()
    }

    /// Вернуть ткань туда, где её показывает поза, и остановить.
    pub fn reset(&mut self, posed: &[Deformed]) {
        for cloth in &mut self.cloths {
            for &(vertex, node) in &cloth.node_of {
                if let Some(v) = posed.get(vertex) {
                    (cloth.now[node], cloth.before[node]) = (v.position.into(), v.position.into());
                }
            }
        }
        self.pending = 0.0;
    }

    /// Продвинуть расчёт на `seconds`.
    pub fn advance(&mut self, pmx: &Pmx, posed: &[Deformed], world: Option<&World>, floor: bool, seconds: f32) {
        if !seconds.is_finite() || seconds <= 0.0 || self.is_empty() {
            return;
        }
        self.pending += seconds;
        let wanted = (self.pending / STEP).floor() as usize;
        let steps = wanted.min(MAX_STEPS);
        self.pending = if wanted > MAX_STEPS { 0.0 } else { self.pending - steps as f32 * STEP };
        let obstacles: Vec<Obstacle> = pmx
            .rigid_bodies
            .iter()
            .enumerate()
            .filter_map(|(i, b)| {
                let place = world?.body(i)?;
                let size = Vec3::from(b.size);
                let reach = match b.shape {
                    BodyShape::Box => size.length(),
                    BodyShape::Capsule => size.x + size.y * 0.5,
                    _ => size.x,
                };
                Some(Obstacle { place, inverse: place.inverse(), shape: b.shape, size, group: b.group & 15, mask: b.collision_mask, reach })
            })
            .collect();
        for step in 1..=steps {
            // Закреплённые вершины идут к новому месту равными долями.
            let share = 1.0 / (steps - step + 1) as f32;
            self.cloths.iter_mut().for_each(|c| c.step(posed, share, world, &obstacles, floor));
        }
    }

    /// Вершины, которые ведёт ткань.
    pub fn vertices(&self) -> impl Iterator<Item = usize> {
        self.cloths.iter().flat_map(|cloth| cloth.node_of.iter().map(|(vertex, _)| *vertex))
    }

    /// Поставить вершины модели туда, куда ушла ткань, и пересчитать их нормали.
    pub fn apply(&self, posed: &mut [Deformed]) {
        for cloth in &self.cloths {
            if cloth.now.iter().any(|p| !p.is_finite()) {
                continue;
            }
            let mut normals = vec![Vec3::ZERO; cloth.now.len()];
            for f in &cloth.faces {
                let normal = (cloth.now[f[1]] - cloth.now[f[0]]).cross(cloth.now[f[2]] - cloth.now[f[0]]);
                f.iter().for_each(|n| normals[*n] += normal);
            }
            for &(vertex, node) in &cloth.node_of {
                if let Some(v) = posed.get_mut(vertex) {
                    v.position = cloth.now[node].into();
                    v.normal = normals[node].normalize_or(v.normal.into()).into();
                }
            }
        }
    }
}
