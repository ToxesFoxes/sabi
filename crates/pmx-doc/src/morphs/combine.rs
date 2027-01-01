//! Действия над морфами целиком: объединение, разделение, зеркало, усиление,
//! сборка в группу, морф из разницы двух моделей.

use std::collections::{BTreeSet, HashMap};

use glam::{Quat, Vec3};
use mmd_format::pmx::*;

use crate::ops::mesh::other_side;
use crate::ops::skeleton::mirrored_bone;
use crate::ops::{self, List};
use crate::primitive::free_name;

fn add<const N: usize>(a: [f32; N], b: [f32; N]) -> [f32; N] {
    std::array::from_fn(|k| a[k] + b[k])
}

fn scaled<const N: usize>(a: [f32; N], k: f32) -> [f32; N] {
    a.map(|v| v * k)
}

/// Вставить морф сразу после `after` и записать его в ту же рамку.
fn insert_after(pmx: &mut Pmx, after: usize, morph: Morph) -> usize {
    ops::make_room(pmx, List::Morphs, after + 1);
    pmx.morphs.insert(after + 1, morph);
    for frame in &mut pmx.display_frames {
        if let Some(at) = frame.items.iter().position(|i| *i == FrameItem::Morph(after as i32)) {
            frame.items.insert(at + 1, FrameItem::Morph(after as i32 + 1));
            break;
        }
    }
    after + 1
}

/// Объединить морфы одного вида в первый из них. С `sum` смещения одной и
/// той же вершины, кости или тела складываются, иначе действует первое.
/// С `classic` импульсы одного тела складываются, как в PMX Editor, даже если один в его осях, а другой — в общих.
/// Остальные морфы удаляются. Возвращает число присоединённых.
pub fn join(pmx: &mut Pmx, morphs: &[usize], sum: bool, classic: bool) -> usize {
    let mut chosen: Vec<usize> = morphs.iter().copied().filter(|m| *m < pmx.morphs.len()).collect();
    chosen.sort_unstable();
    chosen.dedup();
    let Some((&first, rest)) = chosen.split_first() else { return 0 };
    let kind = pmx.morphs[first].offsets.kind_byte();
    let rest: Vec<usize> = rest.iter().copied().filter(|m| pmx.morphs[*m].offsets.kind_byte() == kind).collect();
    /// Как прибавить строку к такой же.
    type Sum<'a, T> = Option<&'a dyn Fn(&mut T, &T)>;
    /// Присоединить строки: одинаковые по ключу складываются или пропускаются.
    fn merge<T: Copy, K: std::hash::Hash + Eq>(into: &mut Vec<T>, more: &[T], key: impl Fn(&T) -> K, sum: Sum<'_, T>) {
        let mut at: HashMap<K, usize> = into.iter().enumerate().rev().map(|(i, o)| (key(o), i)).collect();
        for row in more {
            match at.get(&key(row)) {
                Some(i) => {
                    if let Some(sum) = sum {
                        sum(&mut into[*i], row);
                    }
                }
                None => {
                    at.insert(key(row), into.len());
                    into.push(*row);
                }
            }
        }
    }
    for &index in &rest {
        let more = pmx.morphs[index].offsets.clone();
        match (&mut pmx.morphs[first].offsets, &more) {
            (MorphOffsets::Vertex(into), MorphOffsets::Vertex(more)) => {
                let plus = |a: &mut VertexOffset, b: &VertexOffset| a.offset = add(a.offset, b.offset);
                merge(into, more, |o| o.vertex, sum.then_some(&plus));
            }
            (MorphOffsets::Uv { offsets: into, .. }, MorphOffsets::Uv { offsets: more, .. }) => {
                let plus = |a: &mut UvOffset, b: &UvOffset| a.offset = add(a.offset, b.offset);
                merge(into, more, |o| o.vertex, sum.then_some(&plus));
            }
            (MorphOffsets::Bone(into), MorphOffsets::Bone(more)) => {
                let plus = |a: &mut BoneOffset, b: &BoneOffset| {
                    a.translation = add(a.translation, b.translation);
                    a.rotation = (Quat::from_array(b.rotation) * Quat::from_array(a.rotation)).normalize().to_array();
                };
                merge(into, more, |o| o.bone, sum.then_some(&plus));
            }
            (MorphOffsets::Impulse(into), MorphOffsets::Impulse(more)) => {
                let plus = |a: &mut ImpulseOffset, b: &ImpulseOffset| {
                    (a.velocity, a.torque) = (add(a.velocity, b.velocity), add(a.torque, b.torque));
                };
                merge(into, more, |o| (o.rigid_body, o.local && !classic), sum.then_some(&plus));
            }
            (MorphOffsets::Group(into), MorphOffsets::Group(more)) | (MorphOffsets::Flip(into), MorphOffsets::Flip(more)) => {
                let plus = |a: &mut GroupOffset, b: &GroupOffset| a.ratio += b.ratio;
                merge(into, more, |o| o.morph, sum.then_some(&plus));
            }
            (MorphOffsets::Material(into), MorphOffsets::Material(more)) => {
                let plus = |a: &mut MaterialOffset, b: &MaterialOffset| {
                    let times = |x: f32, y: f32| if a.op == MaterialOp::Add { x + y } else { x * y };
                    fn each<const N: usize>(x: [f32; N], y: [f32; N], f: &dyn Fn(f32, f32) -> f32) -> [f32; N] {
                        std::array::from_fn(|k| f(x[k], y[k]))
                    }
                    *a = MaterialOffset {
                        material: a.material,
                        op: a.op,
                        diffuse: each(a.diffuse, b.diffuse, &times),
                        specular: each(a.specular, b.specular, &times),
                        specular_power: times(a.specular_power, b.specular_power),
                        ambient: each(a.ambient, b.ambient, &times),
                        edge_color: each(a.edge_color, b.edge_color, &times),
                        edge_size: times(a.edge_size, b.edge_size),
                        texture: each(a.texture, b.texture, &times),
                        sphere: each(a.sphere, b.sphere, &times),
                        toon: each(a.toon, b.toon, &times),
                    };
                };
                // Умножение и сложение одного материала — разные строки и с `classic`: PMX Editor сводил их в одну,
                // и «×3» с «+4» превращалось в «×7», а без сложения вторая строка пропадала.
                merge(into, more, |o| (o.material, o.op), sum.then_some(&plus));
            }
            _ => {}
        }
    }
    if !rest.is_empty() {
        ops::remove(pmx, List::Morphs, &rest);
    }
    rest.len()
}

/// Забрать у морфа строки выбранных вершин. `None`, если в его строках не вершины.
fn take_rows(own: &mut Morph, vertices: &[usize]) -> Option<MorphOffsets> {
    let chosen: BTreeSet<u32> = vertices.iter().map(|v| *v as u32).collect();
    Some(match &mut own.offsets {
        MorphOffsets::Vertex(rows) => {
            let (out, stay): (Vec<_>, Vec<_>) = std::mem::take(rows).into_iter().partition(|o| chosen.contains(&o.vertex));
            *rows = stay;
            MorphOffsets::Vertex(out)
        }
        MorphOffsets::Uv { channel, offsets } => {
            let (out, stay): (Vec<_>, Vec<_>) = std::mem::take(offsets).into_iter().partition(|o| chosen.contains(&o.vertex));
            *offsets = stay;
            MorphOffsets::Uv { channel: *channel, offsets: out }
        }
        _ => return None,
    })
}

/// Вынести строки выбранных вершин в отдельный морф. `None`, если делить нечего.
pub fn split(pmx: &mut Pmx, morph: usize, vertices: &[usize]) -> Option<usize> {
    let own = pmx.morphs.get_mut(morph)?;
    let taken = take_rows(own, vertices)?;
    if taken.is_empty() || own.offsets.is_empty() {
        // Всё ушло или ничего не взято: морф остаётся каким был.
        if !taken.is_empty() {
            own.offsets = taken;
        }
        return None;
    }
    let (panel, name) = (own.panel, own.name.clone());
    let name = free_name(&name, pmx.morphs.iter().map(|m| m.name.as_str()));
    Some(insert_after(pmx, morph, Morph { name, name_en: String::new(), panel, offsets: taken }))
}

/// То же, как в PMX Editor: оба имени у половин прежние, а если выбраны все вершины морфа, первая
/// половина остаётся пустой.
pub fn split_classic(pmx: &mut Pmx, morph: usize, vertices: &[usize]) -> Option<usize> {
    let own = pmx.morphs.get_mut(morph)?;
    let offsets = take_rows(own, vertices).filter(|taken| !taken.is_empty())?;
    let half = Morph { name: own.name.clone(), name_en: own.name_en.clone(), panel: own.panel, offsets };
    Some(insert_after(pmx, morph, half))
}

/// Усилить или ослабить морф: все смещения умножаются на `factor`.
pub fn scale(pmx: &mut Pmx, morph: usize, factor: f32) -> bool {
    let Some(morph) = pmx.morphs.get_mut(morph).filter(|_| factor.is_finite()) else { return false };
    match &mut morph.offsets {
        MorphOffsets::Vertex(rows) => rows.iter_mut().for_each(|o| o.offset = scaled(o.offset, factor)),
        MorphOffsets::Uv { offsets, .. } => offsets.iter_mut().for_each(|o| o.offset = scaled(o.offset, factor)),
        MorphOffsets::Bone(rows) => rows.iter_mut().for_each(|o| {
            o.translation = scaled(o.translation, factor);
            let (axis, angle) = Quat::from_array(o.rotation).normalize().to_axis_angle();
            // Поворот берётся кратчайшим: иначе половина от 350° стала бы 175°.
            let angle = if angle > std::f32::consts::PI { angle - std::f32::consts::TAU } else { angle };
            o.rotation = Quat::from_axis_angle(axis, angle * factor).to_array();
        }),
        MorphOffsets::Impulse(rows) => {
            rows.iter_mut().for_each(|o| (o.velocity, o.torque) = (scaled(o.velocity, factor), scaled(o.torque, factor)))
        }
        MorphOffsets::Group(rows) | MorphOffsets::Flip(rows) => rows.iter_mut().for_each(|o| o.ratio *= factor),
        MorphOffsets::Material(_) => return false,
    }
    true
}

/// Собрать морфы в новый групповой (или флип) морф.
pub fn group(pmx: &mut Pmx, morphs: &[usize], flip: bool) -> Option<usize> {
    let rows: Vec<GroupOffset> = morphs
        .iter()
        .filter(|m| pmx.morphs.get(**m).is_some_and(|m| !matches!(m.offsets, MorphOffsets::Group(_) | MorphOffsets::Flip(_))))
        .map(|m| GroupOffset { morph: *m as i32, ratio: 1.0 })
        .collect();
    let last = *morphs.iter().filter(|m| **m < pmx.morphs.len()).max()?;
    if rows.is_empty() {
        return None;
    }
    let name = free_name(if flip { "переключатель" } else { "группа" }, pmx.morphs.iter().map(|m| m.name.as_str()));
    let offsets = if flip { MorphOffsets::Flip(rows) } else { MorphOffsets::Group(rows) };
    Some(insert_after(pmx, last, Morph { name, name_en: String::new(), panel: MorphPanel::Other, offsets }))
}

/// Для каждой вершины — номер вершины, стоящей зеркально (X = 0).
fn mirrored_vertices(pmx: &Pmx, tolerance: f32) -> Vec<Option<usize>> {
    let cell = |p: Vec3| (p / tolerance).floor().as_i64vec3();
    let mut grid: HashMap<glam::I64Vec3, Vec<usize>> = HashMap::new();
    for (i, v) in pmx.vertices.iter().enumerate() {
        grid.entry(cell(v.position.into())).or_default().push(i);
    }
    let find = |v: &Vertex| {
        let wanted = Vec3::from(v.position) * Vec3::new(-1.0, 1.0, 1.0);
        let home = cell(wanted);
        let mut best: Option<(f32, usize)> = None;
        for step in 0..27 {
            let at = home + glam::I64Vec3::new(step % 3 - 1, step / 3 % 3 - 1, step / 9 - 1);
            for &i in grid.get(&at).map_or(&[][..], Vec::as_slice) {
                let other = &pmx.vertices[i];
                let gap = Vec3::from(other.position).distance(wanted);
                // В шве несколько вершин стоят в одной точке: пару выдаёт нормаль.
                let turn = 1.0 - Vec3::from(other.normal).dot(Vec3::from(v.normal) * Vec3::new(-1.0, 1.0, 1.0));
                let score = gap + turn * tolerance * 0.1;
                if gap <= tolerance && best.is_none_or(|(have, _)| score < have) {
                    best = Some((score, i));
                }
            }
        }
        best.map(|(_, i)| i)
    };
    pmx.vertices.iter().map(find).collect()
}

/// Что получилось при зеркальном копировании морфа.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MirroredMorph {
    pub morph: usize,
    /// Строки, которым на другой стороне не нашлось пары.
    pub unmatched: usize,
}

/// Зеркальная копия вершинного, UV, костного или группового морфа:
/// «ウィンク» левого глаза становится правым. Копия встаёт сразу после оригинала.
pub fn mirror(pmx: &mut Pmx, morph: usize, tolerance: f32) -> Option<MirroredMorph> {
    let own = pmx.morphs.get(morph)?.clone();
    let mut unmatched = 0;
    let mut count = |found: Option<usize>| {
        unmatched += usize::from(found.is_none());
        found
    };
    let offsets = match &own.offsets {
        MorphOffsets::Vertex(rows) => {
            let pair = mirrored_vertices(pmx, tolerance.max(1e-6));
            let flip = |r: &VertexOffset, v: usize| VertexOffset { vertex: v as u32, offset: [-r.offset[0], r.offset[1], r.offset[2]] };
            MorphOffsets::Vertex(rows.iter().filter_map(|r| Some(flip(r, count(*pair.get(r.vertex as usize)?)?))).collect())
        }
        MorphOffsets::Uv { channel, offsets } => {
            let pair = mirrored_vertices(pmx, tolerance.max(1e-6));
            let copy =
                offsets.iter().filter_map(|r| Some(UvOffset { vertex: count(*pair.get(r.vertex as usize)?)? as u32, ..*r })).collect();
            MorphOffsets::Uv { channel: *channel, offsets: copy }
        }
        MorphOffsets::Bone(rows) => {
            let copy = rows.iter().map(|r| {
                let bone = usize::try_from(r.bone).ok();
                let pair = count(bone.and_then(|b| mirrored_bone(pmx, b)).or(bone)).map_or(NONE, |b| b as i32);
                let (t, q) = (r.translation, r.rotation);
                BoneOffset { bone: pair, translation: [-t[0], t[1], t[2]], rotation: [q[0], -q[1], -q[2], q[3]] }
            });
            MorphOffsets::Bone(copy.collect())
        }
        MorphOffsets::Group(rows) | MorphOffsets::Flip(rows) => {
            let copy: Vec<GroupOffset> = rows
                .iter()
                .map(|r| {
                    let name = usize::try_from(r.morph).ok().and_then(|m| pmx.morphs.get(m)).and_then(|m| other_side(&m.name));
                    let pair = name.and_then(|n| pmx.morphs.iter().position(|m| m.name == n));
                    GroupOffset { morph: pair.map_or(r.morph, |p| p as i32), ratio: r.ratio }
                })
                .collect();
            if matches!(own.offsets, MorphOffsets::Group(_)) { MorphOffsets::Group(copy) } else { MorphOffsets::Flip(copy) }
        }
        _ => return None,
    };
    let taken: Vec<&str> = pmx.morphs.iter().map(|m| m.name.as_str()).collect();
    let name = free_name(&other_side(&own.name).unwrap_or_else(|| format!("{}反", own.name)), taken.into_iter());
    let made = insert_after(pmx, morph, Morph { name, name_en: other_side(&own.name_en).unwrap_or_default(), panel: own.panel, offsets });
    // Групповой морф ссылается на номера: вставка их уже сдвинула, а сама копия записана старыми.
    if let MorphOffsets::Group(rows) | MorphOffsets::Flip(rows) = &mut pmx.morphs[made].offsets {
        rows.iter_mut().filter(|r| r.morph >= made as i32).for_each(|r| r.morph += 1);
    }
    Some(MirroredMorph { morph: made, unmatched })
}

/// Вершинный морф из разницы с другой моделью: у неё те же вершины в том же
/// порядке, но сдвинутые. Так переносят лепку, сделанную в другой программе.
pub fn from_difference(pmx: &mut Pmx, other: &Pmx, name: &str) -> Result<usize, String> {
    if pmx.vertices.len() != other.vertices.len() {
        return Err(format!("вершин в моделях разное число: {} и {}", pmx.vertices.len(), other.vertices.len()));
    }
    let offsets: Vec<VertexOffset> = pmx
        .vertices
        .iter()
        .zip(&other.vertices)
        .enumerate()
        .map(|(i, (a, b))| VertexOffset { vertex: i as u32, offset: std::array::from_fn(|k| b.position[k] - a.position[k]) })
        .filter(|o| Vec3::from(o.offset).length() > 1e-5)
        .collect();
    if offsets.is_empty() {
        return Err("вершины моделей стоят одинаково: разницы нет".to_owned());
    }
    let name = free_name(name, pmx.morphs.iter().map(|m| m.name.as_str()));
    pmx.morphs.push(Morph { name, name_en: String::new(), panel: MorphPanel::Other, offsets: MorphOffsets::Vertex(offsets) });
    Ok(pmx.morphs.len() - 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(vertex: u32, x: f32) -> VertexOffset {
        VertexOffset { vertex, offset: [x, 1.0, 0.0] }
    }

    fn face() -> Pmx {
        let mut pmx = Pmx::default();
        for x in [-1.0, 1.0, 0.0, 5.0] {
            pmx.vertices.push(Vertex { position: [x, 0.0, 0.0], ..Vertex::default() });
        }
        let morph = |name: &str, offsets| Morph { name: name.into(), name_en: String::new(), panel: MorphPanel::Eye, offsets };
        pmx.morphs.push(morph("左目", MorphOffsets::Vertex(vec![row(1, 0.5), row(3, 0.25)])));
        pmx.morphs.push(morph("б", MorphOffsets::Vertex(vec![row(1, 1.0), row(2, 0.0)])));
        pmx.morphs.push(morph("в", MorphOffsets::Group(vec![GroupOffset { morph: 1, ratio: 0.5 }])));
        pmx.display_frames
            .push(DisplayFrame { items: vec![FrameItem::Morph(0), FrameItem::Morph(1), FrameItem::Morph(2)], ..DisplayFrame::default() });
        pmx
    }

    #[test]
    fn pushes_of_one_body_are_one_row_only_as_in_pmx_editor() {
        let push = |local, x| ImpulseOffset { rigid_body: 3, local, velocity: [x, 0.0, 0.0], torque: [0.0, x, 0.0] };
        let joined = |sum, classic| {
            let mut pmx = face();
            pmx.morphs[0].offsets = MorphOffsets::Impulse(vec![push(true, 1.0)]);
            pmx.morphs[1].offsets = MorphOffsets::Impulse(vec![push(false, 2.0)]);
            assert_eq!(join(&mut pmx, &[0, 1], sum, classic), 1);
            pmx.morphs[0].offsets.clone()
        };
        assert_eq!(joined(true, true), MorphOffsets::Impulse(vec![push(true, 3.0)]));
        assert_eq!(joined(false, true), MorphOffsets::Impulse(vec![push(true, 1.0)]), "вторая строка отброшена");
        for sum in [true, false] {
            assert_eq!(joined(sum, false), MorphOffsets::Impulse(vec![push(true, 1.0), push(false, 2.0)]));
        }
    }

    #[test]
    fn multiplying_and_adding_rows_of_one_material_stay_apart() {
        let tint = |op, v: f32| MaterialOffset {
            material: 2,
            op,
            diffuse: [v; 4],
            specular: [v; 3],
            specular_power: v,
            ambient: [v; 3],
            edge_color: [v; 4],
            edge_size: v,
            texture: [v; 4],
            sphere: [v; 4],
            toon: [v; 4],
        };
        let (times, plus) = (tint(MaterialOp::Multiply, 3.0), tint(MaterialOp::Add, 4.0));
        for (sum, classic) in [(true, true), (false, true), (true, false), (false, false)] {
            let mut pmx = face();
            pmx.morphs[0].offsets = MorphOffsets::Material(vec![times]);
            pmx.morphs[1].offsets = MorphOffsets::Material(vec![plus]);
            assert_eq!(join(&mut pmx, &[0, 1], sum, classic), 1);
            assert_eq!(pmx.morphs[0].offsets, MorphOffsets::Material(vec![times, plus]));
        }
    }

    #[test]
    fn morphs_are_joined_split_and_scaled() {
        let mut pmx = face();
        assert_eq!(join(&mut pmx, &[1, 0, 2], true, false), 1, "групповой морф — другого вида");
        assert_eq!(
            pmx.morphs[0].offsets,
            MorphOffsets::Vertex(vec![VertexOffset { vertex: 1, offset: [1.5, 2.0, 0.0] }, row(3, 0.25), row(2, 0.0)])
        );
        assert!(pmx.morphs[1].offsets.is_empty(), "ссылка на присоединённый морф убрана");
        let mut pmx = face();
        join(&mut pmx, &[0, 1], false, false);
        assert!(matches!(&pmx.morphs[0].offsets, MorphOffsets::Vertex(rows) if rows[0] == row(1, 0.5)));

        let mut pmx = face();
        assert_eq!(split(&mut pmx, 0, &[3, 2]), Some(1));
        assert_eq!((pmx.morphs[0].offsets.len(), pmx.morphs[1].name.as_str(), pmx.morphs.len()), (1, "左目2", 4));
        assert_eq!(pmx.morphs[3].offsets, MorphOffsets::Group(vec![GroupOffset { morph: 2, ratio: 0.5 }]), "ссылка сдвинулась");
        assert_eq!(pmx.display_frames[0].items.len(), 4);
        assert_eq!((split(&mut pmx, 0, &[1]), pmx.morphs[0].offsets.len()), (None, 1));

        assert!(scale(&mut pmx, 0, 2.0));
        assert!(matches!(&pmx.morphs[0].offsets, MorphOffsets::Vertex(rows) if rows[0].offset == [1.0, 2.0, 0.0]));
        let turn = Quat::from_rotation_y(1.0).to_array();
        pmx.morphs[0].offsets = MorphOffsets::Bone(vec![BoneOffset { bone: 0, translation: [2.0; 3], rotation: turn }]);
        scale(&mut pmx, 0, 0.5);
        let MorphOffsets::Bone(rows) = &pmx.morphs[0].offsets else { unreachable!() };
        assert!(rows[0].translation == [1.0; 3] && Quat::from_array(rows[0].rotation).angle_between(Quat::from_rotation_y(0.5)) < 1e-3);
    }

    #[test]
    fn halves_of_a_morph_keep_its_names_in_the_classic_way() {
        let mut pmx = face();
        pmx.morphs[0].name_en = "left".into();
        assert_eq!(split_classic(&mut pmx, 0, &[0, 2]), None);
        assert_eq!(split_classic(&mut pmx, 0, &[1, 3]), Some(1), "первая половина остаётся пустой");
        let half =
            |n: usize| (pmx.morphs[n].name.as_str(), pmx.morphs[n].name_en.as_str(), pmx.morphs[n].panel, pmx.morphs[n].offsets.len());
        assert_eq!([half(0), half(1)], [("左目", "left", MorphPanel::Eye, 0), ("左目", "left", MorphPanel::Eye, 2)]);
        assert_eq!(pmx.display_frames[0].items, [0, 1, 2, 3].map(FrameItem::Morph));
        assert!(matches!(&pmx.morphs[3].offsets, MorphOffsets::Group(rows) if rows[0].morph == 2));
    }

    #[test]
    fn morphs_are_mirrored_grouped_and_taken_from_another_model() {
        let mut pmx = face();
        assert_eq!(mirror(&mut pmx, 0, 0.01), Some(MirroredMorph { morph: 1, unmatched: 1 }));
        assert_eq!((pmx.morphs[1].name.as_str(), &pmx.morphs[1].offsets), ("右目", &MorphOffsets::Vertex(vec![row(0, -0.5)])));
        // Группа с левым морфом превращается в группу с правым.
        pmx.morphs.push(Morph {
            name: "左группа".into(),
            name_en: String::new(),
            panel: MorphPanel::Other,
            offsets: MorphOffsets::Group(vec![GroupOffset { morph: 0, ratio: 1.0 }]),
        });
        let made = mirror(&mut pmx, 4, 0.01).unwrap().morph;
        assert_eq!(pmx.morphs[made].offsets, MorphOffsets::Group(vec![GroupOffset { morph: 1, ratio: 1.0 }]));
        let made = group(&mut pmx, &[0, 1], false).unwrap();
        assert_eq!((made, pmx.morphs[made].offsets.len()), (2, 2));

        let mut other = pmx.clone();
        other.vertices[2].position[1] = 3.0;
        let made = from_difference(&mut pmx, &other, "лепка").unwrap();
        assert_eq!(pmx.morphs[made].offsets, MorphOffsets::Vertex(vec![VertexOffset { vertex: 2, offset: [0.0, 3.0, 0.0] }]));
        assert!(from_difference(&mut pmx, &other.clone(), "x").is_ok());
        other.vertices.pop();
        assert!(from_difference(&mut pmx, &other, "x").is_err());
    }
}
