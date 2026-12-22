//! Проверка целостности модели: битые ссылки, нечисловые значения,
//! несостыковки между разделами. Ничего не исправляет, только сообщает.

use std::collections::HashMap;
use std::fmt;

use super::error::Section;
use super::types::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Severity {
    Info,
    Warning,
    Error,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Issue {
    pub severity: Severity,
    /// Постоянный идентификатор вида проблемы, например `bone.parent_cycle`.
    pub code: &'static str,
    pub section: Section,
    /// Номер элемента (для массовых проблем — первый из затронутых).
    pub index: Option<usize>,
    pub message: String,
}

impl fmt::Display for Issue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let sev = match self.severity {
            Severity::Info => "заметка",
            Severity::Warning => "внимание",
            Severity::Error => "ОШИБКА",
        };
        write!(f, "[{sev}] {}", self.section)?;
        if let Some(i) = self.index {
            write!(f, " №{i}")?;
        }
        write!(f, ": {}", self.message)
    }
}

struct Checker<'a> {
    p: &'a Pmx,
    out: Vec<Issue>,
}

/// Счётчик массовой проблемы: сколько раз встретилась и где впервые.
#[derive(Default)]
struct Tally {
    count: usize,
    first: Option<usize>,
}

impl Tally {
    fn hit(&mut self, i: usize) {
        if self.first.is_none() {
            self.first = Some(i);
        }
        self.count += 1;
    }
}

fn finite(v: &[f32]) -> bool {
    v.iter().all(|x| x.is_finite())
}

impl<'a> Checker<'a> {
    fn push(&mut self, severity: Severity, code: &'static str, section: Section, index: Option<usize>, message: String) {
        self.out.push(Issue { severity, code, section, index, message });
    }

    fn tally(&mut self, t: Tally, severity: Severity, code: &'static str, section: Section, what: &str) {
        if t.count > 0 {
            self.push(severity, code, section, t.first, format!("{what}: {} шт.", t.count));
        }
    }

    fn in_range(i: i32, len: usize) -> bool {
        i >= 0 && (i as usize) < len
    }

    /// Ссылка допустима, если указывает внутрь списка или равна -1.
    fn opt_ref(i: i32, len: usize) -> bool {
        i == NONE || Self::in_range(i, len)
    }

    fn header(&mut self) {
        let p = self.p;
        let need = p.required_version();
        if p.header.version < need {
            self.push(
                Severity::Error,
                "header.version_too_low",
                Section::Header,
                None,
                format!("версия {:.1}, но модель использует возможности 2.1 ({})", p.header.version, p.v21_features()),
            );
        }
        let declared = p.header.additional_uv_count as usize;
        let used = (0..4).rev().find(|&ch| p.vertices.iter().any(|v| v.additional_uv[ch] != [0.0; 4])).map_or(0, |ch| ch + 1);
        if used > declared {
            self.push(
                Severity::Warning,
                "header.uv_truncated",
                Section::Header,
                None,
                format!("у вершин заполнено {used} доп. UV, а в файл попадёт только {declared}"),
            );
        }
    }

    fn vertices(&mut self) {
        let p = self.p;
        let nb = p.bones.len();
        let mut apart = Tally::default();
        let (mut nan, mut bad_bone, mut bad_sum, mut bad_weight, mut zero_normal, mut qdef) =
            (Tally::default(), Tally::default(), Tally::default(), Tally::default(), Tally::default(), Tally::default());
        for (i, v) in p.vertices.iter().enumerate() {
            if !finite(&v.position) || !finite(&v.normal) || !finite(&v.uv) || !v.edge_scale.is_finite() {
                nan.hit(i);
            }
            if v.normal == [0.0; 3] {
                zero_normal.hit(i);
            }
            let (bones, weights, n) = v.skinning.influences();
            let mut broken = false;
            for k in 0..n {
                // Слот с нулевым весом может быть пустым, это обычная практика.
                let ok = if weights[k] == 0.0 && n > 1 { Self::opt_ref(bones[k], nb) } else { Self::in_range(bones[k], nb) };
                broken |= !ok;
            }
            if broken {
                bad_bone.hit(i);
            }
            if !finite(&weights) {
                nan.hit(i);
            } else {
                match v.skinning {
                    Skinning::Bdef2 { weight, .. } | Skinning::Sdef { weight, .. } => {
                        if !(0.0..=1.0).contains(&weight) {
                            bad_weight.hit(i);
                        }
                    }
                    Skinning::Bdef4 { weights, .. } | Skinning::Qdef { weights, .. } => {
                        if (weights.iter().sum::<f32>() - 1.0).abs() > 1e-3 {
                            bad_sum.hit(i);
                        }
                        if weights.iter().any(|w| *w < 0.0) {
                            bad_weight.hit(i);
                        }
                    }
                    Skinning::Bdef1 { .. } => {}
                }
            }
            match v.skinning {
                Skinning::Qdef { .. } => qdef.hit(i),
                Skinning::Sdef { bones, .. } if !broken && !bones_are_near(&p.bones, bones[0], bones[1]) => apart.hit(i),
                _ => {}
            }
        }
        let s = Section::Vertices;
        self.tally(apart, Severity::Info, "vertex.sdef_bones", s, "привязка SDEF к костям, которые не связаны друг с другом");
        self.tally(nan, Severity::Error, "vertex.non_finite", s, "нечисловые координаты, нормаль, UV или вес (NaN/Inf)");
        self.tally(bad_bone, Severity::Error, "vertex.bone_out_of_range", s, "привязка к несуществующей кости");
        self.tally(bad_sum, Severity::Warning, "vertex.weight_sum", s, "сумма весов не равна 1");
        self.tally(bad_weight, Severity::Warning, "vertex.weight_range", s, "вес вне диапазона 0..1");
        self.tally(zero_normal, Severity::Warning, "vertex.zero_normal", s, "нулевая нормаль");
        self.tally(qdef, Severity::Info, "vertex.qdef", s, "привязка QDEF (MMD её не поддерживает)");
    }

    fn faces(&mut self) {
        let p = self.p;
        let nv = p.vertices.len();
        if !p.faces.len().is_multiple_of(3) {
            self.push(
                Severity::Error,
                "face.not_triangles",
                Section::Faces,
                None,
                format!("число индексов {} не кратно трём", p.faces.len()),
            );
        }
        let mut used = vec![false; nv];
        let (mut out_of_range, mut degenerate) = (Tally::default(), Tally::default());
        for (t, tri) in p.faces.chunks(3).enumerate() {
            for &i in tri {
                match used.get_mut(i as usize) {
                    Some(u) => *u = true,
                    None => out_of_range.hit(t),
                }
            }
            if tri.len() == 3 && (tri[0] == tri[1] || tri[1] == tri[2] || tri[0] == tri[2]) {
                degenerate.hit(t);
            }
        }
        let s = Section::Faces;
        self.tally(out_of_range, Severity::Error, "face.vertex_out_of_range", s, "ссылка на несуществующую вершину");
        self.tally(degenerate, Severity::Info, "face.degenerate", s, "вырожденные треугольники (совпадающие вершины)");
        let unused = used.iter().filter(|u| !**u).count();
        if unused > 0 {
            let first = used.iter().position(|u| !*u);
            self.push(
                Severity::Info,
                "vertex.unused",
                Section::Vertices,
                first,
                format!("вершины, не входящие ни в одну грань: {unused} шт."),
            );
        }
    }

    /// Движение VMD узнаёт объект по имени в 15 байт Shift-JIS: длиннее или
    /// с чужими знаками — и анимировать его в MMD нельзя.
    fn motion_names<'n>(&mut self, section: Section, names: impl Iterator<Item = (&'n str, bool)>, code: &'static str) {
        let (mut bad, mut examples) = (Tally::default(), Vec::new());
        for (i, (name, _)) in names.enumerate().filter(|(_, (name, used))| *used && !crate::text::fits_sjis(name, 15)) {
            bad.hit(i);
            if examples.len() < 3 {
                examples.push(format!("«{name}»"));
            }
        }
        if bad.count > 0 {
            let more = if bad.count > examples.len() { " и другие" } else { "" };
            let message = format!("имена не помещаются в движение VMD: {} шт. ({}{more})", bad.count, examples.join(", "));
            self.push(Severity::Info, code, section, bad.first, message);
        }
    }

    fn names<T>(
        &mut self,
        section: Section,
        items: &[T],
        name: impl Fn(&T) -> &str,
        dup: Severity,
        code_empty: &'static str,
        code_dup: &'static str,
    ) {
        // Массовые находки сводятся в одну строку с примерами: на реальных
        // моделях повторов бывают десятки, и построчный вывод прячет остальное.
        let mut seen: HashMap<&str, usize> = HashMap::new();
        let mut empty = Tally::default();
        let mut repeats = Tally::default();
        let mut examples: Vec<String> = Vec::new();
        for (i, it) in items.iter().enumerate() {
            let n = name(it);
            if n.is_empty() {
                empty.hit(i);
            } else if let Some(&first) = seen.get(n) {
                repeats.hit(i);
                if examples.len() < 3 {
                    examples.push(format!("«{n}» у №{first} и №{i}"));
                }
            } else {
                seen.insert(n, i);
            }
        }
        self.tally(empty, Severity::Warning, code_empty, section, "пустое имя");
        if repeats.count > 0 {
            let more = if repeats.count > examples.len() { " и другие" } else { "" };
            let message = format!("повторяющиеся имена: {} шт. ({}{more})", repeats.count, examples.join(", "));
            self.push(dup, code_dup, section, repeats.first, message);
        }
    }

    fn materials(&mut self) {
        let p = self.p;
        let mut used = vec![false; p.textures.len()];
        for m in &p.materials {
            let toon = if let Toon::Texture(t) = m.toon { t } else { -1 };
            for texture in [m.texture, m.sphere, toon] {
                if let Some(slot) = usize::try_from(texture).ok().and_then(|t| used.get_mut(t)) {
                    *slot = true;
                }
            }
        }
        let mut unused = Tally::default();
        used.iter().enumerate().filter(|(_, used)| !**used).for_each(|(i, _)| unused.hit(i));
        self.tally(unused, Severity::Info, "texture.unused", Section::Textures, "текстуры, на которые не ссылается ни один материал");
        let nt = p.textures.len();
        let s = Section::Materials;
        let mut total: i64 = 0;
        for (i, m) in p.materials.iter().enumerate() {
            if m.index_count < 0 || m.index_count % 3 != 0 {
                self.push(
                    Severity::Error,
                    "material.bad_index_count",
                    s,
                    Some(i),
                    format!("число индексов граней {} (должно быть неотрицательным и кратным трём)", m.index_count),
                );
            }
            total += m.index_count as i64;
            if !Self::opt_ref(m.texture, nt) {
                self.push(Severity::Error, "material.texture_out_of_range", s, Some(i), format!("текстура №{} не существует", m.texture));
            }
            if !Self::opt_ref(m.sphere, nt) {
                self.push(Severity::Error, "material.sphere_out_of_range", s, Some(i), format!("сфера №{} не существует", m.sphere));
            }
            match m.toon {
                Toon::Texture(t) if !Self::opt_ref(t, nt) => {
                    self.push(Severity::Error, "material.toon_out_of_range", s, Some(i), format!("toon-текстура №{t} не существует"));
                }
                Toon::Shared(n) if n > 9 => {
                    self.push(Severity::Warning, "material.shared_toon_range", s, Some(i), format!("общий toon №{n} вне диапазона 0..9"));
                }
                _ => {}
            }
            if let SphereMode::Unknown(b) = m.sphere_mode {
                self.push(Severity::Warning, "material.sphere_mode", s, Some(i), format!("неизвестный режим сферы {b}"));
            }
            let floats_ok = finite(&m.diffuse)
                && finite(&m.specular)
                && finite(&m.ambient)
                && finite(&m.edge_color)
                && m.specular_power.is_finite()
                && m.edge_size.is_finite();
            if !floats_ok {
                self.push(Severity::Error, "material.non_finite", s, Some(i), "нечисловые значения цвета или контура (NaN/Inf)".into());
            }
        }
        if total != p.faces.len() as i64 {
            self.push(
                Severity::Error,
                "material.index_total",
                s,
                None,
                format!("материалы покрывают {total} индексов граней, а в модели их {}", p.faces.len()),
            );
        }
        self.names(s, &p.materials, |m| &m.name, Severity::Info, "material.empty_name", "material.duplicate_name");
    }

    fn bones(&mut self) {
        let p = self.p;
        let nb = p.bones.len();
        let s = Section::Bones;
        if nb == 0 {
            self.push(Severity::Error, "bone.none", s, None, "в модели нет ни одной кости".into());
        }
        for (i, b) in p.bones.iter().enumerate() {
            if !finite(&b.position) {
                self.push(Severity::Error, "bone.non_finite", s, Some(i), "нечисловая позиция (NaN/Inf)".into());
            }
            if !Self::opt_ref(b.parent, nb) {
                self.push(Severity::Error, "bone.parent_out_of_range", s, Some(i), format!("родитель №{} не существует", b.parent));
            } else if b.parent == i as i32 {
                self.push(Severity::Error, "bone.parent_self", s, Some(i), "кость назначена родителем самой себе".into());
            } else if b.parent != NONE {
                // Цикл: идём вверх по родителям не дольше, чем костей в модели.
                let mut cur = b.parent;
                let mut steps = 0;
                while Self::in_range(cur, nb) && steps <= nb {
                    if cur == i as i32 {
                        self.push(Severity::Error, "bone.parent_cycle", s, Some(i), "цепочка родителей замкнута в кольцо".into());
                        break;
                    }
                    cur = p.bones[cur as usize].parent;
                    steps += 1;
                }
                let parent = &p.bones[b.parent as usize];
                let after_parent = b.flags.contains(BoneFlags::AFTER_PHYSICS) && !parent.flags.contains(BoneFlags::AFTER_PHYSICS);
                if b.parent as usize > i && b.layer <= parent.layer && !after_parent {
                    self.push(
                        Severity::Warning,
                        "bone.parent_order",
                        s,
                        Some(i),
                        format!("родитель №{} стоит ниже по списку и не раньше по слою: кость посчитается до родителя", b.parent),
                    );
                }
            }
            if b.flags.contains(BoneFlags::TAIL_IS_BONE) && !Self::opt_ref(b.tail_bone, nb) {
                self.push(
                    Severity::Error,
                    "bone.tail_out_of_range",
                    s,
                    Some(i),
                    format!("хвост указывает на несуществующую кость №{}", b.tail_bone),
                );
            }
            if b.has_inherit() {
                if !Self::in_range(b.inherit_parent, nb) {
                    self.push(
                        Severity::Error,
                        "bone.inherit_out_of_range",
                        s,
                        Some(i),
                        format!("источник наследования №{} не существует", b.inherit_parent),
                    );
                } else if b.inherit_parent == i as i32 {
                    self.push(Severity::Error, "bone.inherit_self", s, Some(i), "кость наследует трансформацию от самой себя".into());
                } else {
                    let mut cur = b.inherit_parent;
                    for _ in 0..nb {
                        if cur == i as i32 {
                            let message = "наследование замкнуто в кольцо";
                            self.push(Severity::Warning, "bone.inherit_cycle", s, Some(i), message.into());
                            break;
                        }
                        match usize::try_from(cur).ok().and_then(|c| p.bones.get(c)).filter(|b| b.has_inherit()) {
                            Some(next) => cur = next.inherit_parent,
                            None => break,
                        }
                    }
                }
                if !b.inherit_ratio.is_finite() {
                    self.push(Severity::Error, "bone.non_finite", s, Some(i), "нечисловой коэффициент наследования".into());
                }
            }
            if b.flags.contains(BoneFlags::FIXED_AXIS) && b.fixed_axis == [0.0; 3] {
                self.push(Severity::Warning, "bone.zero_axis", s, Some(i), "фиксированная ось нулевая".into());
            }
            if b.flags.contains(BoneFlags::IK) {
                if !Self::in_range(b.ik.target, nb) {
                    self.push(
                        Severity::Error,
                        "bone.ik_target_out_of_range",
                        s,
                        Some(i),
                        format!("цель IK №{} не существует", b.ik.target),
                    );
                }
                if b.ik.links.is_empty() {
                    self.push(Severity::Warning, "bone.ik_no_links", s, Some(i), "у IK нет звеньев".into());
                }
                for (k, l) in b.ik.links.iter().enumerate() {
                    if !Self::in_range(l.bone, nb) {
                        self.push(
                            Severity::Error,
                            "bone.ik_link_out_of_range",
                            s,
                            Some(i),
                            format!("звено IK №{k} ссылается на несуществующую кость №{}", l.bone),
                        );
                    } else if l.bone == i as i32 || l.bone == b.ik.target {
                        self.push(
                            Severity::Warning,
                            "bone.ik_link_loop",
                            s,
                            Some(i),
                            format!("звено IK №{k} совпадает с самой костью IK или с её целью"),
                        );
                    }
                }
            }
        }
        self.names(s, &p.bones, |b| &b.name, Severity::Warning, "bone.empty_name", "bone.duplicate_name");
        let operable =
            p.bones.iter().map(|b| (b.name.as_str(), b.flags.contains(BoneFlags::VISIBLE) && b.flags.contains(BoneFlags::ENABLED)));
        self.motion_names(s, operable, "bone.motion_name");
    }

    fn morphs(&mut self) {
        let p = self.p;
        let s = Section::Morphs;
        let (nv, nb, nm, nmat, nr) = (p.vertices.len(), p.bones.len(), p.morphs.len(), p.materials.len(), p.rigid_bodies.len());
        let mut empty = Tally::default();
        for (i, m) in p.morphs.iter().enumerate() {
            let mut bad = 0usize;
            match &m.offsets {
                MorphOffsets::Group(v) | MorphOffsets::Flip(v) => {
                    for o in v {
                        if !Self::in_range(o.morph, nm) {
                            bad += 1;
                        } else if o.morph == i as i32 {
                            self.push(Severity::Error, "morph.group_self", s, Some(i), "групповой морф ссылается на самого себя".into());
                        } else if matches!(p.morphs[o.morph as usize].offsets, MorphOffsets::Group(_)) {
                            self.push(
                                Severity::Warning,
                                "morph.group_nested",
                                s,
                                Some(i),
                                format!("группа содержит другую группу №{} (MMD такое не применяет)", o.morph),
                            );
                        }
                    }
                }
                MorphOffsets::Vertex(v) => bad += v.iter().filter(|o| o.vertex as usize >= nv).count(),
                MorphOffsets::Uv { channel, offsets } => {
                    bad += offsets.iter().filter(|o| o.vertex as usize >= nv).count();
                    if *channel > p.header.additional_uv_count {
                        self.push(
                            Severity::Warning,
                            "morph.uv_channel",
                            s,
                            Some(i),
                            format!("морф меняет доп. UV{channel}, а в модели их {}", p.header.additional_uv_count),
                        );
                    }
                }
                MorphOffsets::Bone(v) => bad += v.iter().filter(|o| !Self::in_range(o.bone, nb)).count(),
                MorphOffsets::Material(v) => {
                    bad += v.iter().filter(|o| !Self::opt_ref(o.material, nmat)).count();
                    if v.iter().any(|o| matches!(o.op, MaterialOp::Unknown(_))) {
                        self.push(Severity::Warning, "morph.material_op", s, Some(i), "неизвестная операция материального морфа".into());
                    }
                }
                MorphOffsets::Impulse(v) => bad += v.iter().filter(|o| !Self::in_range(o.rigid_body, nr)).count(),
            }
            if bad > 0 {
                self.push(Severity::Error, "morph.ref_out_of_range", s, Some(i), format!("ссылки на несуществующие объекты: {bad} шт."));
            }
            if m.offsets.is_empty() {
                empty.hit(i);
            }
            if let MorphPanel::Unknown(b) = m.panel {
                self.push(Severity::Warning, "morph.panel", s, Some(i), format!("неизвестная панель {b}"));
            }
        }
        self.tally(empty, Severity::Info, "morph.empty", s, "пустые морфы (часто это разделители в списке)");
        self.names(s, &p.morphs, |m| &m.name, Severity::Warning, "morph.empty_name", "morph.duplicate_name");
        self.motion_names(s, p.morphs.iter().map(|m| (m.name.as_str(), !m.offsets.is_empty())), "morph.motion_name");
    }

    fn display_frames(&mut self) {
        let p = self.p;
        let s = Section::DisplayFrames;
        let (nb, nm) = (p.bones.len(), p.morphs.len());
        // Оригинал узнаёт системные рамки по имени. Переведённые сборки пишут
        // другое имя, после чего следующая сборка не находит «свою» рамку и
        // добавляет ещё одну пару. Так в моделях копятся лишние системные рамки.
        for (i, expected, code) in [(0usize, "Root", "frame.no_root"), (1, "表情", "frame.no_exp")] {
            let message = match p.display_frames.get(i) {
                Some(f) if f.special && f.name == expected => continue,
                Some(f) if f.special => {
                    format!("системная рамка названа «{}» вместо «{expected}» (след переведённого редактора)", f.name)
                }
                _ => format!("рамка №{i} должна быть системной «{expected}»"),
            };
            self.push(Severity::Warning, code, s, Some(i), message);
        }
        let extra: Vec<(usize, &str)> =
            p.display_frames.iter().enumerate().skip(2).filter(|(_, f)| f.special).map(|(i, f)| (i, f.name.as_str())).collect();
        if let Some(&(first, _)) = extra.first() {
            let names: Vec<String> = extra.iter().map(|(i, n)| format!("№{i} «{n}»")).collect();
            self.push(
                Severity::Warning,
                "frame.extra_system",
                s,
                Some(first),
                format!("лишние системные рамки: {} шт. ({})", extra.len(), names.join(", ")),
            );
        }
        let mut bone_seen = vec![0u32; nb];
        let mut morph_seen = vec![0u32; nm];
        for (i, f) in p.display_frames.iter().enumerate() {
            let mut bad = 0usize;
            for item in &f.items {
                match *item {
                    FrameItem::Bone(b) if Self::in_range(b, nb) => bone_seen[b as usize] += 1,
                    FrameItem::Morph(m) if Self::in_range(m, nm) => morph_seen[m as usize] += 1,
                    _ => bad += 1,
                }
            }
            if bad > 0 {
                self.push(Severity::Error, "frame.ref_out_of_range", s, Some(i), format!("ссылки на несуществующие объекты: {bad} шт."));
            }
        }
        let mut empty = Tally::default();
        for (i, f) in p.display_frames.iter().enumerate() {
            if f.items.is_empty() && !f.special {
                empty.hit(i);
            }
        }
        self.tally(empty, Severity::Info, "frame.empty", s, "пустые рамки");
        let report = |seen: &[u32], want: fn(u32) -> bool| (seen.iter().filter(|c| want(**c)).count(), seen.iter().position(|c| want(*c)));
        let surplus = |seen: &[u32]| seen.iter().map(|c| c.saturating_sub(1) as usize).sum::<usize>();
        let (n, first) = report(&bone_seen, |c| c > 1);
        if n > 0 {
            self.push(
                Severity::Warning,
                "frame.bone_repeated",
                Section::Bones,
                first,
                format!("кости, входящие в рамки больше одного раза: {n} шт. (лишних записей: {})", surplus(&bone_seen)),
            );
        }
        let (n, first) = report(&morph_seen, |c| c > 1);
        if n > 0 {
            self.push(
                Severity::Warning,
                "frame.morph_repeated",
                Section::Morphs,
                first,
                format!("морфы, входящие в рамки больше одного раза: {n} шт. (лишних записей: {})", surplus(&morph_seen)),
            );
        }
        let hidden_bones: Vec<usize> = (0..nb)
            .filter(|&i| {
                bone_seen[i] == 0
                    && p.bones[i].flags.contains(BoneFlags::VISIBLE)
                    && (p.bones[i].flags.contains(BoneFlags::ROTATABLE) || p.bones[i].flags.contains(BoneFlags::MOVABLE))
            })
            .collect();
        if let Some(&first) = hidden_bones.first() {
            self.push(
                Severity::Info,
                "frame.bone_missing",
                Section::Bones,
                Some(first),
                format!("видимые управляемые кости вне рамок (в MMD недоступны): {} шт.", hidden_bones.len()),
            );
        }
        let (n, first) = report(&morph_seen, |c| c == 0);
        if n > 0 {
            self.push(
                Severity::Info,
                "frame.morph_missing",
                Section::Morphs,
                first,
                format!("морфы вне рамок (в MMD недоступны): {n} шт."),
            );
        }
    }

    fn physics(&mut self) {
        let p = self.p;
        let (nb, nr, nv, nmat) = (p.bones.len(), p.rigid_bodies.len(), p.vertices.len(), p.materials.len());
        let s = Section::RigidBodies;
        for (i, b) in p.rigid_bodies.iter().enumerate() {
            if !Self::opt_ref(b.bone, nb) {
                self.push(Severity::Error, "body.bone_out_of_range", s, Some(i), format!("кость №{} не существует", b.bone));
            }
            let floats_ok = finite(&b.size)
                && finite(&b.position)
                && finite(&b.rotation)
                && finite(&[b.mass, b.linear_damping, b.angular_damping, b.restitution, b.friction]);
            if !floats_ok {
                self.push(Severity::Error, "body.non_finite", s, Some(i), "нечисловые параметры (NaN/Inf)".into());
            }
            if b.group > 15 {
                self.push(Severity::Warning, "body.group_range", s, Some(i), format!("группа {} вне диапазона 0..15", b.group));
            }
            if let BodyShape::Unknown(x) = b.shape {
                self.push(Severity::Warning, "body.shape", s, Some(i), format!("неизвестная форма {x}"));
            }
            match b.mode {
                BodyMode::Unknown(x) => self.push(Severity::Warning, "body.mode", s, Some(i), format!("неизвестный режим {x}")),
                BodyMode::Static => {}
                _ if floats_ok && b.mass <= 0.0 => {
                    self.push(Severity::Warning, "body.mass", s, Some(i), "физическое тело с неположительной массой".into());
                }
                _ => {}
            }
        }
        let (mut loose, mut pushing) = (Tally::default(), Tally::default());
        for (i, b) in p.rigid_bodies.iter().enumerate() {
            if b.bone < 0 {
                loose.hit(i);
            }
            let moves = |b: &RigidBody| b.mode != BodyMode::Static;
            if p.rigid_bodies[..i].iter().any(|other| (moves(b) || moves(other)) && touch(b, other)) {
                pushing.hit(i);
            }
        }
        self.tally(loose, Severity::Info, "body.no_bone", s, "тела без кости");
        self.tally(pushing, Severity::Info, "body.overlap", s, "тела заходят друг в друга и толкаются");
        self.names(s, &p.rigid_bodies, |b| &b.name, Severity::Info, "body.empty_name", "body.duplicate_name");

        let s = Section::Joints;
        let mut idle = Tally::default();
        for (i, j) in p.joints.iter().enumerate() {
            for (side, body) in [("A", j.body_a), ("B", j.body_b)] {
                if !Self::in_range(body, nr) {
                    self.push(Severity::Error, "joint.body_out_of_range", s, Some(i), format!("тело {side} №{body} не существует"));
                }
            }
            if j.body_a == j.body_b && Self::in_range(j.body_a, nr) {
                self.push(Severity::Warning, "joint.same_body", s, Some(i), "соединение связывает тело с самим собой".into());
            } else if Self::in_range(j.body_a, nr) && Self::in_range(j.body_b, nr) {
                let (a, b) = (&p.rigid_bodies[j.body_a as usize], &p.rigid_bodies[j.body_b as usize]);
                if a.mode == BodyMode::Static && b.mode == BodyMode::Static {
                    idle.hit(i);
                }
            }
            let all = [
                j.position,
                j.rotation,
                j.linear_lower,
                j.linear_upper,
                j.angular_lower,
                j.angular_upper,
                j.linear_spring,
                j.angular_spring,
            ];
            if !all.iter().all(|v| finite(v)) {
                self.push(Severity::Error, "joint.non_finite", s, Some(i), "нечисловые параметры (NaN/Inf)".into());
            }
            if let JointKind::Unknown(x) = j.kind {
                self.push(Severity::Warning, "joint.kind", s, Some(i), format!("неизвестный вид соединения {x}"));
            }
        }

        self.tally(idle, Severity::Info, "joint.static_pair", s, "соединения между телами, которые оба следуют за костями");

        let s = Section::SoftBodies;
        for (i, sb) in p.soft_bodies.iter().enumerate() {
            if !Self::in_range(sb.material, nmat) {
                self.push(
                    Severity::Error,
                    "softbody.material_out_of_range",
                    s,
                    Some(i),
                    format!("материал №{} не существует", sb.material),
                );
            }
            let bad = sb.anchors.iter().filter(|a| !Self::in_range(a.rigid_body, nr) || a.vertex as usize >= nv).count()
                + sb.pins.iter().filter(|v| **v as usize >= nv).count();
            if bad > 0 {
                self.push(Severity::Error, "softbody.ref_out_of_range", s, Some(i), format!("ссылки на несуществующие объекты: {bad} шт."));
            }
        }
    }
}

/// Ось тела: точки, вокруг которых есть `radius` сплошного тела. У коробки
/// берётся вписанный шар.
fn core(b: &RigidBody) -> ([[f32; 3]; 5], f32) {
    let (half, radius) = match b.shape {
        BodyShape::Capsule => (b.size[1] * 0.5, b.size[0]),
        BodyShape::Box => (0.0, b.size[0].min(b.size[1]).min(b.size[2])),
        _ => (0.0, b.size[0]),
    };
    // Куда смотрит ось Y после поворота вокруг Z, X и Y.
    let [x, y, z] = b.rotation;
    let (side, up, deep) = (-z.sin(), z.cos() * x.cos(), z.cos() * x.sin());
    let axis = [side * y.cos() + deep * y.sin(), up, deep * y.cos() - side * y.sin()];
    let point = |k: usize| std::array::from_fn(|c| b.position[c] + axis[c] * half * (k as f32 * 0.5 - 1.0));
    (std::array::from_fn(point), radius)
}

/// Допускают ли тела столкновение друг с другом и заходят ли одно в другое заметно.
fn touch(a: &RigidBody, b: &RigidBody) -> bool {
    let allows = |a: &RigidBody, b: &RigidBody| a.collision_mask & (1u16.checked_shl(b.group.into()).unwrap_or(0)) != 0;
    if !allows(a, b) || !allows(b, a) {
        return false;
    }
    let ((one, r1), (two, r2)) = (core(a), core(b));
    let far = |p: &[f32; 3], q: &[f32; 3]| (0..3).map(|c| (p[c] - q[c]).powi(2)).sum::<f32>().sqrt();
    one.iter().any(|p| two.iter().any(|q| far(p, q) < (r1 + r2) * 0.7))
}

/// Сгибаются ли кости друг относительно друга: одна — предок другой, или у них общий родитель.
pub fn bones_are_near(bones: &[Bone], a: i32, b: i32) -> bool {
    let parent = |bone: i32| usize::try_from(bone).ok().and_then(|i| bones.get(i)).map_or(-1, |b| b.parent);
    let above = |low: i32, high: i32| {
        std::iter::successors(Some(low), |b| Some(parent(*b))).take(bones.len()).take_while(|b| *b >= 0).any(|b| b == high)
    };
    a == b || (parent(a) >= 0 && parent(a) == parent(b)) || above(a, b) || above(b, a)
}

/// Проверить модель. Результат отсортирован: сначала ошибки.
pub fn check(pmx: &Pmx) -> Vec<Issue> {
    let mut c = Checker { p: pmx, out: Vec::new() };
    c.header();
    c.vertices();
    c.faces();
    c.materials();
    c.bones();
    c.morphs();
    c.display_frames();
    c.physics();
    let mut out = c.out;
    out.sort_by_key(|issue| std::cmp::Reverse(issue.severity));
    out
}
