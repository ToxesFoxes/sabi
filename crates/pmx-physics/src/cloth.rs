//! Мягкие тела в мире Bullet: строятся и считаются так же, как в PMX Editor.
//!
//! Узлы тела — вершины его материала в том порядке, в каком их называют грани. Вершины шва, стоящие в одной
//! точке, у PMX Editor остаются разными узлами, и ткань по шву расходится: соединять их должен автор модели.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};

use glam::{Mat4, Vec3};
use mmd_anim_physics_bullet::{BulletWorld, RigidBodyHandle, SoftBodyDesc, SoftBodyHandle, SoftBodySettings};
use mmd_format::pmx::{Pmx, Skinning, SoftBody, SoftBodyFlags, SoftBodyShape};
use pmx_anim::{Deformed, centred, skin_vertex};

/// Узел привязан к телу и в исходной позе стоит у него.
struct Near {
    node: i32,
    body: usize,
}

/// Вершина, которую ведёт мягкое тело: место и привязка к костям, чтобы вернуть её в позу.
struct Node {
    vertex: usize,
    rest: Vec3,
    skinning: Skinning,
}

pub(crate) struct Cloth {
    pub handle: SoftBodyHandle,
    nodes: Vec<Node>,
    /// Номера узлов, закреплённых намертво: они идут за своими вершинами.
    pins: Vec<usize>,
    near: Vec<Near>,
}

/// Матрицы для вершин по местам костей.
pub(crate) fn skin(bones: &[Mat4], home: &[Vec3]) -> Vec<Mat4> {
    bones.iter().zip(home).map(|(bone, at)| *bone * Mat4::from_translation(-*at)).collect()
}

fn settings(soft: &SoftBody) -> SoftBodySettings {
    let has = |flag| soft.flags.contains(flag);
    SoftBodySettings {
        collision_group: u16::from(soft.group & 15),
        collision_mask: soft.collision_mask,
        bending_distance: has(SoftBodyFlags::B_LINK).then_some(soft.bending_link_distance),
        clusters: has(SoftBodyFlags::CLUSTER).then_some(soft.cluster_count),
        mixed_links: has(SoftBodyFlags::LINK_CROSS),
        total_mass: soft.total_mass,
        margin: soft.margin,
        aero_model: soft.aero_model,
        config: [
            soft.vcf,
            soft.dp,
            soft.dg,
            soft.lf,
            soft.pr,
            soft.vc,
            soft.df,
            soft.mt,
            soft.chr,
            soft.khr,
            soft.shr,
            soft.ahr,
            soft.srhr_cl,
            soft.skhr_cl,
            soft.sshr_cl,
            soft.sr_splt_cl,
            soft.sk_splt_cl,
            soft.ss_splt_cl,
        ],
        iterations: [soft.v_it, soft.p_it, soft.d_it, soft.c_it],
        stiffness: [soft.lst, soft.ast, soft.vst],
    }
}

/// Грани материала мягкого тела, у которых есть все три вершины.
fn faces_of(pmx: &Pmx, soft: &SoftBody) -> Vec<[usize; 3]> {
    let Some(material) = usize::try_from(soft.material).ok().filter(|m| *m < pmx.materials.len()) else { return Vec::new() };
    let length = |m: usize| pmx.materials[m].index_count.max(0) as usize;
    let start: usize = (0..material).map(length).sum::<usize>().min(pmx.faces.len());
    let own = &pmx.faces[start..(start + length(material)).min(pmx.faces.len())];
    let whole = |f: &[usize; 3]| f.iter().all(|v| *v < pmx.vertices.len());
    own.as_chunks::<3>().0.iter().map(|f| f.map(|v| v as usize)).filter(whole).collect()
}

/// Есть ли в модели хоть одно мягкое тело, которое можно посчитать.
pub(crate) fn has_cloth(pmx: &Pmx) -> bool {
    pmx.soft_bodies.iter().any(|soft| !faces_of(pmx, soft).is_empty())
}

/// Отпечаток того, из чего сделаны мягкие тела модели: граней и мест их вершин. По нему узнают, что посчитанная
/// раньше ткань — от этой же модели. `None` — считать в модели нечего.
pub fn stamp(pmx: &Pmx) -> Option<u64> {
    let mut hasher = DefaultHasher::new();
    for soft in &pmx.soft_bodies {
        let faces = faces_of(pmx, soft);
        faces.hash(&mut hasher);
        faces.iter().flatten().for_each(|v| pmx.vertices[*v].position.map(f32::to_bits).hash(&mut hasher));
    }
    has_cloth(pmx).then(|| hasher.finish())
}

impl Cloth {
    /// Добавить мягкое тело в мир. Твёрдые тела в это время стоят на исходных местах: от них считаются привязки.
    /// `None` — считать нечего, или его числа Bullet не принял.
    pub fn new(world: &mut BulletWorld, pmx: &Pmx, soft: &SoftBody, bodies: &[Option<RigidBodyHandle>]) -> Option<Self> {
        let faces = faces_of(pmx, soft);
        let mut node_of: HashMap<usize, i32> = HashMap::new();
        let (mut nodes, mut positions): (Vec<Node>, Vec<[f32; 3]>) = (Vec::new(), Vec::new());
        for &vertex in faces.iter().flatten() {
            node_of.entry(vertex).or_insert_with(|| {
                let v = &pmx.vertices[vertex];
                positions.push(v.position);
                nodes.push(Node { vertex, rest: v.position.into(), skinning: centred(pmx, v.skinning, v.position) });
                nodes.len() as i32 - 1
            });
        }
        let node = |vertex: u32| node_of.get(&(vertex as usize)).copied();
        let mut pins: Vec<i32> = soft.pins.iter().filter_map(|v| node(*v)).collect();
        pins.sort_unstable();
        pins.dedup();
        let (mut anchors, mut near) = (Vec::new(), Vec::new());
        for anchor in &soft.anchors {
            let Ok(body) = usize::try_from(anchor.rigid_body) else { continue };
            let (Some(node), Some(Some(handle))) = (node(anchor.vertex), bodies.get(body)) else { continue };
            anchors.push((node, *handle));
            if anchor.near {
                near.push(Near { node, body });
            }
        }
        let faces: Vec<[i32; 3]> = faces.iter().map(|f| f.map(|v| node_of[&v])).collect();
        let handle = world
            .add_soft_body(&SoftBodyDesc {
                settings: settings(soft),
                rope: soft.shape == SoftBodyShape::Rope,
                positions: &positions,
                faces: &faces,
                pins: &pins,
                anchors: &anchors,
            })
            .ok()?;
        Some(Self { handle, nodes, pins: pins.into_iter().map(|n| n as usize).collect(), near })
    }

    fn posed(node: &Node, skin: &[Mat4]) -> Vec3 {
        let at = skin_vertex(&node.skinning, skin, false, true, node.rest, Vec3::Y).0;
        if at.is_finite() { at } else { node.rest }
    }

    /// Поставить ткань туда, где её показывают кости, и остановить. PMX Editor этого не делает, и после
    /// скачка по времени ткань летит к модели через всю сцену.
    pub fn place(&self, world: &mut BulletWorld, skin: &[Mat4]) {
        let places: Vec<[f32; 3]> = self.nodes.iter().map(|node| Self::posed(node, skin).into()).collect();
        let _ = world.set_soft_body_nodes(self.handle, &places, None);
    }

    /// Отвести закреплённые узлы за костями.
    pub fn hold(&self, world: &mut BulletWorld, skin: &[Mat4]) {
        for &pin in &self.pins {
            let _ = world.move_soft_body_node(self.handle, pin as i32, Self::posed(&self.nodes[pin], skin).into());
        }
    }

    /// Привязки «рядом»: к телу, которое ведёт кость, узел подтягивается, а тело, отданное физике, само встаёт
    /// на узел. `leads` говорит, ведёт ли тело кость.
    pub fn draw_near(&self, world: &mut BulletWorld, body: impl Fn(usize) -> Option<(RigidBodyHandle, bool)>) {
        if self.near.is_empty() || self.is_broken(world) {
            return;
        }
        let Ok(nodes) = world.soft_body_nodes(self.handle) else { return };
        for near in &self.near {
            let Some((handle, leads)) = body(near.body) else { continue };
            let Ok(mut place) = world.rigidbody_transform(handle) else { continue };
            let at = nodes.positions[near.node as usize];
            if leads {
                let way = Vec3::from(place.position) - Vec3::from(at);
                let _ = world.push_soft_body_node(self.handle, near.node, way.into());
            } else {
                place.position = at;
                let _ = world.set_rigidbody_transform(handle, place);
            }
        }
    }

    /// Взять места и скорости узлов у такого же тела из прежнего мира.
    pub fn take(&self, world: &mut BulletWorld, was: &Cloth, old: &BulletWorld) {
        let same = self.nodes.len() == was.nodes.len() && self.nodes.iter().zip(&was.nodes).all(|(a, b)| a.vertex == b.vertex);
        if same && let Ok(nodes) = old.soft_body_nodes(was.handle) {
            let _ = world.set_soft_body_nodes(self.handle, &nodes.positions, Some(&nodes.velocities));
        }
    }

    /// Числа разошлись, и тело убрано из расчёта до следующего сброса.
    pub fn is_broken(&self, world: &BulletWorld) -> bool {
        world.soft_body_counts(self.handle).map_or(true, |counts| counts.is_broken())
    }

    /// Вершины там, куда их привела ткань. Нормаль нулевая, если у вершины нет граней в расчёте (верёвка).
    pub fn vertices(&self, world: &BulletWorld) -> Vec<(usize, [f32; 3], [f32; 3])> {
        if self.is_broken(world) {
            return Vec::new();
        }
        let Ok(now) = world.soft_body_nodes(self.handle) else { return Vec::new() };
        self.nodes.iter().zip(now.positions).zip(now.normals).map(|((node, at), normal)| (node.vertex, at, normal)).collect()
    }
}

/// Поставить вершины модели туда, куда ушла ткань. Где своей нормали у ткани нет, остаётся нормаль позы.
pub fn put(cloth: &[(usize, [f32; 3], [f32; 3])], posed: &mut [Deformed]) {
    for (vertex, at, normal) in cloth {
        if let Some(v) = posed.get_mut(*vertex) {
            v.position = *at;
            if *normal != [0.0; 3] {
                v.normal = *normal;
            }
        }
    }
}
