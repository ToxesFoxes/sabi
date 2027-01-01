//! Расчёт позы скелета: локальные повороты и смещения костей превращаются
//! в их положение в пространстве модели. Порядок действий тот же, что у MMD:
//! кости считаются по слоям, затем по номерам; наследование и IK
//! применяются в свой черёд.

use glam::{Mat4, Quat, Vec3};
use mmd_format::pmx::{BoneFlags, MorphOffsets, Pmx};

use crate::motion::{BoneSample, Motion, Track};

mod editor;
mod mmd;

#[derive(Clone, Copy)]
struct IkLinkData {
    bone: usize,
    /// Пределы углов по осям, если звено ограничено.
    limit: Option<(Vec3, Vec3)>,
    /// Ось, вокруг которой кость только и вертится.
    axis: Option<Vec3>,
    /// Колено модели PMD: MMD узнаёт его по имени и гнёт в одну сторону.
    knee: bool,
}

struct IkData {
    target: usize,
    loops: usize,
    limit_angle: f32,
    links: Vec<IkLinkData>,
}

/// Неизменная часть кости.
struct Node {
    parent: Option<usize>,
    children: Vec<usize>,
    /// Положение в исходной позе.
    bind: Vec3,
    /// Смещение от родителя в исходной позе.
    offset: Vec3,
    /// Кость, от которой наследуется поворот или перемещение.
    inherit: Option<usize>,
    inherit_rotation: bool,
    inherit_translation: bool,
    inherit_local: bool,
    inherit_ratio: f32,
    after_physics: bool,
    ik: Option<IkData>,
    /// Имя, под которым кость ищется в движении.
    track: Track,
}

/// Меняющаяся часть кости во время расчёта.
#[derive(Clone, Copy)]
struct State {
    /// На сколько кость больше обычного по каждой оси; ноль — обычная.
    growth: Vec3,
    translation: Vec3,
    rotation: Quat,
    ik_rotation: Quat,
    /// Поворот, с которого IK начинает искать.
    ik_from: Quat,
    /// Кость входит в цепочку включённого IK.
    in_ik: bool,
    inherited_rotation: Quat,
    inherited_translation: Vec3,
    /// Унаследованное вместе с собственным движением: это PMX Editor передаёт дальше по цепочке.
    passed_rotation: Quat,
    passed_translation: Vec3,
    /// У PMX Editor — поворот и сдвиг кости от родителя без поворота IK.
    own: (Quat, Vec3),
    local: Mat4,
    global: Mat4,
    /// У PMX Editor — место, по которому идут вершины и тела: к концу очереди кости или от её тела.
    shown: Mat4,
    /// Положение кости задано извне (её ведёт физика) и по родителю не пересчитывается.
    pinned: bool,
    /// Кость привязана к чужой: её положение отсчитывается отсюда, а не от родителя.
    outside: Option<Mat4>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            growth: Vec3::ZERO,
            translation: Vec3::ZERO,
            rotation: Quat::IDENTITY,
            ik_rotation: Quat::IDENTITY,
            ik_from: Quat::IDENTITY,
            in_ik: false,
            inherited_rotation: Quat::IDENTITY,
            inherited_translation: Vec3::ZERO,
            passed_rotation: Quat::IDENTITY,
            passed_translation: Vec3::ZERO,
            own: (Quat::IDENTITY, Vec3::ZERO),
            local: Mat4::IDENTITY,
            global: Mat4::IDENTITY,
            shown: Mat4::IDENTITY,
            pinned: false,
            outside: None,
        }
    }
}

/// Скелет модели, подготовленный к расчёту поз.
pub struct Rig {
    nodes: Vec<Node>,
    /// Порядок расчёта: сначала кости «до физики», затем «после физики»;
    /// внутри — по слою и номеру.
    order: Vec<usize>,
    /// То же для MMD, см. `mmd::turns`.
    turns: Vec<(bool, i32, usize, usize)>,
    /// Сколько раз повторить расчёт, см. `mmd::late`.
    late: usize,
    roots: Vec<usize>,
    morph_tracks: Vec<Track>,
    /// Модель из файла PMD: IK у неё свой.
    pmd: bool,
}

/// Как кость сдвинута из исходной позы.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoneShift {
    pub scale: Vec3,
    pub rotation: Quat,
    pub translation: Vec3,
}

impl Default for BoneShift {
    fn default() -> Self {
        Self { scale: Vec3::ONE, rotation: Quat::IDENTITY, translation: Vec3::ZERO }
    }
}

/// Готовая поза.
#[derive(Clone)]
pub struct Pose {
    /// Положение каждой кости в пространстве модели.
    pub global: Vec<Mat4>,
    /// Матрицы для вершин: переводят точку из исходной позы в текущую.
    pub skin: Vec<Mat4>,
    /// Веса морфов с уже раскрытыми групповыми морфами.
    pub morph_weights: Vec<f32>,
    /// Размер костей меняет и вершины SDEF.
    pub sdef_scale: bool,
    /// Посчитано, как в «Трансформациях» PMX Editor: вершины и материалы следуют его же правилам.
    pub editor: bool,
    /// Какие морфы действуют и с каким весом, по порядку; один морф бывает здесь и сам, и через группу.
    /// Только при расчёте PMX Editor, иначе список пуст.
    pub uses: Vec<(usize, f32)>,
    /// Поворот и сдвиг каждой кости от костных морфов. Только при расчёте PMX Editor, иначе список пуст.
    pub morphed: Vec<(Quat, Vec3)>,
    /// Движение каждой кости от родителя — своё, влияние, морф и IK вместе, но без физики — и доля IK в повороте.
    /// Только при расчёте PMX Editor, иначе список пуст.
    pub whole: Vec<(Mat4, Quat)>,
    /// Последний поворот IK каждой кости, и той, чей IK сейчас выключен: с ним начнётся следующий расчёт, если
    /// повороты IK не сбрасываются (`Inputs::ik_from`).
    pub ik_turns: Vec<Quat>,
}

impl Pose {
    /// Где сейчас начало кости.
    pub fn bone_position(&self, bone: usize) -> Vec3 {
        self.global[bone].w_axis.truncate()
    }
}

/// Из чего считается поза, если всё уже выбрано на нужный кадр. Списки идут по
/// номерам костей и морфов; чего в них не хватает, стоит в исходном положении.
#[derive(Clone, Copy, Default)]
pub struct Inputs<'a> {
    pub bones: &'a [BoneSample],
    /// То же вместе с размером костей; если список не пуст, `bones` не нужен.
    pub shifts: &'a [BoneShift],
    /// С каких поворотов звеньев начинать IK; без списка — с нулевых. У PMX Editor с ними стоят
    /// только кости, посчитанные раньше своего IK, а сам он начинает с нулевых.
    pub ik_from: &'a [Quat],
    pub morphs: &'a [f32],
    /// Выключенные кости IK.
    pub ik_off: &'a [bool],
    /// Кости, привязанные к чужим: номер и положение чужой кости.
    pub outside: &'a [(usize, Mat4)],
    /// Считать, как «Трансформации» PMX Editor, а не как MMD.
    pub editor: bool,
}

/// Поза в работе: кости «до физики» уже посчитаны, кости «после физики» — ещё нет.
pub struct Staged<'a> {
    rig: &'a Rig,
    /// Кости, чей IK сейчас выключен.
    ik_off: Vec<bool>,
    editor: bool,
    state: Vec<State>,
    morph_weights: Vec<f32>,
    uses: Vec<(usize, f32)>,
    morphed: Vec<(Quat, Vec3)>,
}

/// Морф-переключатель показывает ровно один из своих морфов — тот, до которого дошёл его вес, — и задаёт ему величину.
/// Идут по порядку, сами и внутри групп, поэтому следующие видят работу предыдущих.
fn flip(pmx: &Pmx, weights: &mut [f32]) {
    let turn = |morph: usize, weight: f32, weights: &mut [f32]| {
        let MorphOffsets::Flip(offsets) = &pmx.morphs[morph].offsets else { return };
        if offsets.is_empty() || weight <= 0.0 || !weight.is_finite() {
            return;
        }
        let place = if weight >= 1.0 { offsets.len() } else { ((offsets.len() + 1) as f32 * weight) as usize };
        let Some(chosen) = place.checked_sub(1).and_then(|n| offsets.get(n)) else { return };
        if let Some(target) = valid(chosen.morph, weights.len()) {
            weights[target] = chosen.ratio;
        }
    };
    for morph in 0..pmx.morphs.len().min(weights.len()) {
        let weight = weights[morph];
        turn(morph, weight, weights);
        if let MorphOffsets::Group(offsets) = &pmx.morphs[morph].offsets {
            for offset in offsets {
                if let Some(member) = valid(offset.morph, pmx.morphs.len()) {
                    turn(member, weight * offset.ratio, weights);
                }
            }
        }
    }
}

impl Staged<'_> {
    /// Веса морфов с уже раскрытыми групповыми морфами.
    pub fn morph_weights(&self) -> &[f32] {
        &self.morph_weights
    }

    /// Посчитать по порядку кости одной из двух очередей.
    fn run(&mut self, after_physics: bool) {
        let rig = self.rig;
        if self.editor {
            return rig.run_as_editor(&mut self.state, &self.ik_off, after_physics);
        }
        self.run_as_mmd(after_physics);
    }

    pub fn bone_count(&self) -> usize {
        self.state.len()
    }

    /// Положение кости в пространстве модели на этот момент расчёта.
    pub fn global(&self, bone: usize) -> Mat4 {
        self.state[bone].global
    }

    /// Положения всех костей на этот момент расчёта: по ним ставятся тела. У PMX Editor кости
    /// «после физики» до своей очереди стоят для тел на исходных местах.
    pub fn globals(&self) -> Vec<Mat4> {
        self.state.iter().map(|s| if self.editor { s.shown } else { s.global }).collect()
    }

    /// То же, когда посчитаны и кости «после физики».
    pub fn finished_globals(mut self) -> Vec<Mat4> {
        self.run(true);
        self.globals()
    }

    /// Повороты, найденные IK.
    pub fn ik_rotations(&self) -> Vec<Quat> {
        self.state.iter().map(|s| s.ik_rotation).collect()
    }

    /// Поставить кость в заданное положение. Так её ведёт физика: положение
    /// больше не зависит от родителя, а потомки кости пересчитываются за ней.
    pub fn set_global(&mut self, bone: usize, global: Mat4) {
        let Some(state) = self.state.get_mut(bone) else { return };
        if !global.is_finite() {
            return;
        }
        (state.global, state.shown, state.pinned) = (global, global, true);
        if self.editor {
            return;
        }
        let rig = self.rig;
        for &child in &rig.nodes[bone].children {
            rig.update_global(&mut self.state, child);
        }
    }

    /// Поставить кости по телам, как это делает PMX Editor: потомки за ними не идут. Костям из `kept`
    /// тело даёт только поворот, а место — родитель, каким он был до физики или уже стал в этом же списке.
    pub fn set_globals(&mut self, places: &[(usize, Mat4)], kept: &[usize]) {
        for (bone, place) in places.iter().filter(|(_, place)| place.is_finite()) {
            if let Some(state) = self.state.get_mut(*bone) {
                state.shown = *place;
            }
        }
        for &bone in kept {
            let Some(node) = self.rig.nodes.get(bone) else { continue };
            let at = node.parent.map_or(node.offset, |parent| self.state[parent].global.transform_point3(node.offset));
            let state = &mut self.state[bone];
            state.shown.w_axis = at.extend(1.0);
            state.global = state.shown;
        }
        self.state.iter_mut().for_each(|state| state.global = state.shown);
    }

    /// Досчитать кости «после физики» и выдать готовую позу.
    pub fn finish(mut self) -> Pose {
        self.run(true);
        let global: Vec<Mat4> = self.state.iter().map(|s| s.global).collect();
        let skin = self.globals().iter().zip(&self.rig.nodes).map(|(g, node)| *g * Mat4::from_translation(-node.bind)).collect();
        let ik_turns = self.ik_rotations();
        let whole = if self.editor { self.state.iter().map(editor::whole).collect() } else { Vec::new() };
        let Staged { morph_weights, editor, uses, morphed, .. } = self;
        Pose { global, skin, morph_weights, sdef_scale: false, editor, uses, morphed, whole, ik_turns }
    }
}

fn valid(index: i32, len: usize) -> Option<usize> {
    usize::try_from(index).ok().filter(|i| *i < len)
}

/// Кость `ancestor` стоит выше кости `bone` по цепочке родителей (или это она сама).
fn is_ancestor(nodes: &[Node], ancestor: usize, mut bone: usize) -> bool {
    for _ in 0..=nodes.len() {
        if bone == ancestor {
            return true;
        }
        match nodes[bone].parent {
            Some(parent) => bone = parent,
            None => return false,
        }
    }
    false
}

impl Rig {
    pub fn new(pmx: &Pmx) -> Self {
        let count = pmx.bones.len();
        let tracks = Track::all(pmx.bones.iter().map(|b| b.name.as_str()));
        let mut nodes: Vec<Node> = pmx
            .bones
            .iter()
            .zip(tracks)
            .enumerate()
            .map(|(i, (bone, track))| {
                let finite = |v: [f32; 3]| if v.iter().all(|x| x.is_finite()) { Vec3::from(v) } else { Vec3::ZERO };
                let flags = bone.flags;
                // Кость не может быть своим же источником наследования.
                let inherit = valid(bone.inherit_parent, count).filter(|p| *p != i && bone.has_inherit());
                let ik = flags.contains(BoneFlags::IK).then(|| valid(bone.ik.target, count)).flatten().map(|target| IkData {
                    target,
                    loops: bone.ik.loop_count.clamp(0, 256) as usize,
                    limit_angle: if bone.ik.limit_angle.is_finite() { bone.ik.limit_angle } else { 0.0 },
                    links: bone
                        .ik
                        .links
                        .iter()
                        .filter_map(|link| {
                            let limit = link
                                .limit
                                .map(|l| (Vec3::from(l.lower).min(Vec3::from(l.upper)), Vec3::from(l.lower).max(Vec3::from(l.upper))));
                            let bone = valid(link.bone, count)?;
                            let flags = pmx.bones[bone].flags;
                            let axis =
                                flags.contains(BoneFlags::FIXED_AXIS).then(|| Vec3::from(pmx.bones[bone].fixed_axis).normalize_or_zero());
                            Some(IkLinkData { bone, limit, axis, knee: false })
                        })
                        .collect(),
                });
                Node {
                    parent: valid(bone.parent, count).filter(|p| *p != i),
                    children: Vec::new(),
                    bind: finite(bone.position),
                    offset: Vec3::ZERO,
                    inherit,
                    inherit_rotation: flags.contains(BoneFlags::INHERIT_ROTATION),
                    inherit_translation: flags.contains(BoneFlags::INHERIT_TRANSLATION),
                    inherit_local: flags.contains(BoneFlags::INHERIT_LOCAL),
                    inherit_ratio: if bone.inherit_ratio.is_finite() { bone.inherit_ratio } else { 0.0 },
                    after_physics: flags.contains(BoneFlags::AFTER_PHYSICS),
                    ik,
                    track,
                }
            })
            .collect();

        // Кольцо из родителей сделало бы расчёт бесконечным: кость, замыкающая
        // кольцо, считается корневой.
        for i in 0..count {
            if let Some(parent) = nodes[i].parent
                && is_ancestor(&nodes, i, parent)
            {
                nodes[i].parent = None;
            }
        }
        let mut roots = Vec::new();
        for i in 0..count {
            match nodes[i].parent {
                Some(parent) => {
                    nodes[i].offset = nodes[i].bind - nodes[parent].bind;
                    nodes[parent].children.push(i);
                }
                None => {
                    nodes[i].offset = nodes[i].bind;
                    roots.push(i);
                }
            }
        }

        let mut order: Vec<usize> = (0..count).collect();
        order.sort_by_key(|&i| (nodes[i].after_physics, pmx.bones[i].layer, i));
        let turns = mmd::turns(pmx, &nodes, false);
        Self {
            late: mmd::late(&nodes, &turns),
            nodes,
            order,
            turns,
            roots,
            morph_tracks: Track::all(pmx.morphs.iter().map(|m| m.name.as_str())),
            pmd: false,
        }
    }

    /// То же для модели, прочитанной из файла PMD: её IK MMD считает по старым правилам.
    pub fn of_pmd(pmx: &Pmx) -> Self {
        let mut rig = Self::new(pmx);
        rig.pmd = true;
        rig.turns = mmd::turns(pmx, &rig.nodes, true);
        rig.late = mmd::late(&rig.nodes, &rig.turns);
        for link in rig.nodes.iter_mut().filter_map(|node| node.ik.as_mut()).flat_map(|ik| &mut ik.links) {
            link.axis = None;
            link.limit = None;
            link.knee = ["左ひざ", "右ひざ"].iter().any(|knee| pmx.bones[link.bone].name.starts_with(knee));
        }
        rig
    }

    pub fn bone_count(&self) -> usize {
        self.nodes.len()
    }

    fn update_local(&self, state: &mut [State], i: usize) {
        let s = &mut state[i];
        let own = if s.in_ik { s.ik_rotation * s.rotation } else { s.rotation };
        s.passed_rotation = (own * s.inherited_rotation).normalize();
        s.passed_translation = s.translation + s.inherited_translation;
        let offset = if s.outside.is_some() { Vec3::ZERO } else { self.nodes[i].offset };
        s.local = Mat4::from_scale_rotation_translation(Vec3::ONE + s.growth, s.passed_rotation, offset + s.passed_translation);
    }

    /// Пересчитать положение кости и всех её потомков.
    fn update_global(&self, state: &mut [State], start: usize) {
        let mut stack = vec![start];
        while let Some(i) = stack.pop() {
            if !state[i].pinned {
                state[i].global = match (state[i].outside, self.nodes[i].parent) {
                    (Some(place), _) => place * state[i].local,
                    (None, Some(parent)) => state[parent].global * state[i].local,
                    (None, None) => state[i].local,
                };
            }
            stack.extend_from_slice(&self.nodes[i].children);
        }
    }

    /// Связка берёт у источника всё его движение от родителя: и своё, и унаследованное, и от IK.
    fn update_inherited(&self, state: &mut [State], i: usize) {
        let node = &self.nodes[i];
        let Some(source) = node.inherit else { return };
        let from = state[source];
        if node.inherit_rotation {
            state[i].inherited_rotation = Quat::IDENTITY.slerp(from.passed_rotation, node.inherit_ratio);
        }
        if node.inherit_translation {
            state[i].inherited_translation = from.passed_translation * node.inherit_ratio;
        }
        self.update_local(state, i);
    }

    /// Рассчитать позу на кадре движения. Без движения получается исходная поза.
    pub fn pose(&self, pmx: &Pmx, motion: Option<&Motion>, frame: f32) -> Pose {
        self.pose_with(pmx, motion, frame, &[])
    }

    /// То же, но к весам морфов из движения прибавляются `extra` — веса по
    /// номерам морфов модели. Так морфы показывают без всякого движения.
    pub fn pose_with(&self, pmx: &Pmx, motion: Option<&Motion>, frame: f32, extra: &[f32]) -> Pose {
        self.begin(pmx, motion, frame, extra).finish()
    }

    /// Начать расчёт позы: посчитать кости, которые MMD считает до физики.
    /// Дальше физика может поставить свои кости туда, куда их привели тела
    /// (`Staged::set_global`), после чего `Staged::finish` досчитывает кости
    /// «после физики» и выдаёт готовую позу.
    pub fn begin(&self, pmx: &Pmx, motion: Option<&Motion>, frame: f32, extra: &[f32]) -> Staged<'_> {
        let mut state = vec![State::default(); self.nodes.len()];
        let mut weights = vec![0.0f32; pmx.morphs.len()];
        let mut ik_off = Vec::new();
        if let Some(motion) = motion {
            for (node, s) in self.nodes.iter().zip(&mut state) {
                if let Some(sample) = motion.bone_of(&node.track, frame) {
                    (s.translation, s.rotation) = (sample.translation, sample.rotation);
                }
            }
            for (weight, track) in weights.iter_mut().zip(&self.morph_tracks) {
                *weight = motion.morph_of(track, frame).unwrap_or(0.0);
            }
            ik_off = self.nodes.iter().map(|node| node.ik.is_some() && !motion.ik_enabled(&node.track, frame)).collect();
        }
        for (weight, extra) in weights.iter_mut().zip(extra) {
            if extra.is_finite() {
                *weight += extra;
            }
        }
        self.stage(pmx, state, weights, ik_off, false)
    }

    /// То же по готовым числам кадра.
    pub fn begin_with(&self, pmx: &Pmx, inputs: &Inputs) -> Staged<'_> {
        let mut state = vec![State::default(); self.nodes.len()];
        for (s, sample) in state.iter_mut().zip(inputs.bones) {
            (s.translation, s.rotation) = (sample.translation, sample.rotation);
        }
        for (s, shift) in state.iter_mut().zip(inputs.shifts) {
            (s.growth, s.rotation, s.translation) = (shift.scale - Vec3::ONE, shift.rotation, shift.translation);
        }
        for (s, from) in state.iter_mut().zip(inputs.ik_from) {
            s.ik_from = *from;
        }
        for (bone, place) in inputs.outside {
            if let Some(s) = state.get_mut(*bone) {
                s.outside = Some(*place);
            }
        }
        let mut weights: Vec<f32> = inputs.morphs.iter().map(|w| if w.is_finite() { *w } else { 0.0 }).collect();
        weights.resize(pmx.morphs.len(), 0.0);
        self.stage(pmx, state, weights, inputs.ik_off.to_vec(), inputs.editor)
    }

    /// Поза, заданная прямо: сдвиг каждой кости по её номеру и веса морфов.
    pub fn pose_shifted(&self, pmx: &Pmx, shifts: &[BoneShift], weights: &[f32]) -> Pose {
        let mut state = vec![State::default(); self.nodes.len()];
        for (s, shift) in state.iter_mut().zip(shifts) {
            (s.growth, s.rotation, s.translation) = (shift.scale - Vec3::ONE, shift.rotation, shift.translation);
        }
        let mut weights: Vec<f32> = weights.iter().map(|w| if w.is_finite() { *w } else { 0.0 }).collect();
        weights.resize(pmx.morphs.len(), 0.0);
        self.stage(pmx, state, weights, Vec::new(), false).finish()
    }

    fn stage(&self, pmx: &Pmx, mut state: Vec<State>, mut morph_weights: Vec<f32>, ik_off: Vec<bool>, editor: bool) -> Staged<'_> {
        flip(pmx, &mut morph_weights);
        // Групповой морф раздаёт свой вес составляющим морфам.
        let direct = morph_weights.clone();
        for (morph, &weight) in pmx.morphs.iter().zip(&direct) {
            if let (MorphOffsets::Group(offsets), true) = (&morph.offsets, weight != 0.0) {
                for offset in offsets {
                    if let Some(target) =
                        valid(offset.morph, morph_weights.len()).filter(|t| !matches!(pmx.morphs[*t].offsets, MorphOffsets::Group(_)))
                    {
                        morph_weights[target] += weight * offset.ratio;
                    }
                }
            }
        }
        if editor {
            // У PMX Editor поворот морфа идёт после поворота самой кости.
            let uses = editor::uses(pmx, &direct);
            let morphed = editor::morphed(pmx, &uses);
            for (s, (turn, shift)) in state.iter_mut().zip(&morphed) {
                s.rotation = *turn * s.rotation;
                s.translation += *shift;
            }
            self.ready_as_editor(&mut state, &ik_off);
            let mut staged = Staged { rig: self, ik_off, editor, state, morph_weights, uses, morphed };
            staged.run(false);
            return staged;
        }
        // Костные морфы добавляются к движению костей.
        for (morph, &weight) in pmx.morphs.iter().zip(&morph_weights) {
            if let (MorphOffsets::Bone(offsets), true) = (&morph.offsets, weight != 0.0) {
                for offset in offsets {
                    let Some(bone) = valid(offset.bone, state.len()) else { continue };
                    let rotation = Quat::from_array(offset.rotation);
                    if rotation.length_squared() > 1e-12 {
                        state[bone].rotation = Quat::IDENTITY.slerp(rotation.normalize(), weight) * state[bone].rotation;
                    }
                    state[bone].translation += Vec3::from(offset.translation) * weight;
                }
            }
        }

        for i in 0..self.nodes.len() {
            self.update_local(&mut state, i);
        }
        for &root in &self.roots {
            self.update_global(&mut state, root);
        }
        let mut staged = Staged { rig: self, ik_off, editor, state, morph_weights, uses: Vec::new(), morphed: Vec::new() };
        staged.run(false);
        staged
    }
}
