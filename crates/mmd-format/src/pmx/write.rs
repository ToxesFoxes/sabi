//! Запись PMX в память.

use super::error::{Section, WriteError};
use super::types::*;

/// Какую версию формата писать.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum VersionPolicy {
    /// Версия из заголовка. Если модель в неё не помещается без потерь — ошибка.
    #[default]
    Keep,
    /// Наименьшая версия, в которую модель помещается без потерь.
    Auto,
    /// Версия из заголовка, а если модель в неё не помещается — 2.1.
    Enough,
    /// 2.0, а чего в ней нет, заменяется: QDEF — на BDEF4, флип-морф — на группу, любое соединение — на обычное
    /// с пружиной. Импульсные морфы и мягкие тела в файл не попадают.
    Flat,
}

/// Какие размеры индексов писать.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum IndexSizePolicy {
    /// Не меньше, чем было в прочитанном файле (и больше, если модель выросла).
    #[default]
    Preserve,
    /// Наименьшие возможные.
    Minimal,
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct WriteOptions {
    pub version: VersionPolicy,
    pub index_sizes: IndexSizePolicy,
}

impl WriteOptions {
    /// Для копий, которые делаются без спроса: записать их нужно при любой версии в заголовке.
    pub const ENOUGH: Self = Self { version: VersionPolicy::Enough, index_sizes: IndexSizePolicy::Preserve };
}

#[derive(Clone, Copy)]
enum Kind {
    Texture,
    Material,
    Bone,
    Morph,
    RigidBody,
}

struct Writer {
    out: Vec<u8>,
    encoding: Encoding,
    sizes: IndexSizes,
    version: f32,
    /// Размеры, которых реально потребовали записанные значения.
    needed: IndexSizes,
}

impl Writer {
    fn u8(&mut self, v: u8) {
        self.out.push(v);
    }
    fn u16(&mut self, v: u16) {
        self.out.extend_from_slice(&v.to_le_bytes());
    }
    fn i32(&mut self, v: i32) {
        self.out.extend_from_slice(&v.to_le_bytes());
    }
    fn f32(&mut self, v: f32) {
        self.out.extend_from_slice(&v.to_le_bytes());
    }
    fn floats(&mut self, v: &[f32]) {
        for x in v {
            self.out.extend_from_slice(&x.to_le_bytes());
        }
    }
    fn count(&mut self, n: usize) {
        // Длины списков проверены заранее в `check_lengths`.
        self.i32(n as i32);
    }
    fn text(&mut self, s: &str) {
        match self.encoding {
            Encoding::Utf8 => {
                self.i32(s.len() as i32);
                self.out.extend_from_slice(s.as_bytes());
            }
            Encoding::Utf16Le => {
                let at = self.out.len();
                self.i32(0);
                for u in s.encode_utf16() {
                    self.out.extend_from_slice(&u.to_le_bytes());
                }
                let len = (self.out.len() - at - 4) as i32;
                self.out[at..at + 4].copy_from_slice(&len.to_le_bytes());
            }
        }
    }
    fn raw_index(&mut self, size: IndexSize, v: i32) {
        match size {
            IndexSize::One => self.u8(v as u8),
            IndexSize::Two => self.u16(v as u16),
            IndexSize::Four => self.i32(v),
        }
    }
    fn index(&mut self, kind: Kind, v: i32) {
        let need = IndexSize::for_signed_value(v);
        let size = match kind {
            Kind::Texture => {
                self.needed.texture = self.needed.texture.max(need);
                self.sizes.texture
            }
            Kind::Material => {
                self.needed.material = self.needed.material.max(need);
                self.sizes.material
            }
            Kind::Bone => {
                self.needed.bone = self.needed.bone.max(need);
                self.sizes.bone
            }
            Kind::Morph => {
                self.needed.morph = self.needed.morph.max(need);
                self.sizes.morph
            }
            Kind::RigidBody => {
                self.needed.rigid_body = self.needed.rigid_body.max(need);
                self.sizes.rigid_body
            }
        };
        self.raw_index(size, v);
    }
    fn vertex_index(&mut self, v: u32) {
        self.needed.vertex = self.needed.vertex.max(IndexSize::for_unsigned_value(v));
        self.raw_index(self.sizes.vertex, v as i32);
    }

    // ─────────────── разделы ───────────────

    fn header(&mut self, h: &Header) {
        self.out.extend_from_slice(b"PMX ");
        self.f32(self.version);
        self.u8(8 + h.extra_globals.len() as u8);
        self.u8(match h.encoding {
            Encoding::Utf16Le => 0,
            Encoding::Utf8 => 1,
        });
        self.u8(h.additional_uv_count);
        let s = self.sizes;
        for size in [s.vertex, s.texture, s.material, s.bone, s.morph, s.rigid_body] {
            self.u8(size as u8);
        }
        self.out.extend_from_slice(&h.extra_globals);
    }

    fn vertex(&mut self, v: &Vertex, uv_count: usize) {
        self.floats(&v.position);
        self.floats(&v.normal);
        self.floats(&v.uv);
        for uv in v.additional_uv.iter().take(uv_count) {
            self.floats(uv);
        }
        match &v.skinning {
            Skinning::Bdef1 { bone } => {
                self.u8(0);
                self.index(Kind::Bone, *bone);
            }
            Skinning::Bdef2 { bones, weight } => {
                self.u8(1);
                self.index(Kind::Bone, bones[0]);
                self.index(Kind::Bone, bones[1]);
                self.f32(*weight);
            }
            Skinning::Bdef4 { bones, weights } | Skinning::Qdef { bones, weights } => {
                // В 2.0 вида QDEF нет.
                self.u8(if matches!(v.skinning, Skinning::Qdef { .. }) && self.version >= 2.1 { 4 } else { 2 });
                for b in bones {
                    self.index(Kind::Bone, *b);
                }
                self.floats(weights);
            }
            Skinning::Sdef { bones, weight, c, r0, r1 } => {
                self.u8(3);
                self.index(Kind::Bone, bones[0]);
                self.index(Kind::Bone, bones[1]);
                self.f32(*weight);
                self.floats(c);
                self.floats(r0);
                self.floats(r1);
            }
        }
        self.f32(v.edge_scale);
    }

    fn material(&mut self, m: &Material) {
        self.text(&m.name);
        self.text(&m.name_en);
        self.floats(&m.diffuse);
        self.floats(&m.specular);
        self.f32(m.specular_power);
        self.floats(&m.ambient);
        self.u8(m.flags.0);
        self.floats(&m.edge_color);
        self.f32(m.edge_size);
        self.index(Kind::Texture, m.texture);
        self.index(Kind::Texture, m.sphere);
        self.u8(m.sphere_mode.to_byte());
        match m.toon {
            Toon::Texture(i) => {
                self.u8(0);
                self.index(Kind::Texture, i);
            }
            Toon::Shared(n) => {
                self.u8(1);
                self.u8(n);
            }
        }
        self.text(&m.memo);
        self.i32(m.index_count);
    }

    fn bone(&mut self, b: &Bone) {
        self.text(&b.name);
        self.text(&b.name_en);
        self.floats(&b.position);
        self.index(Kind::Bone, b.parent);
        self.i32(b.layer);
        self.u16(b.flags.0);
        if b.flags.contains(BoneFlags::TAIL_IS_BONE) {
            self.index(Kind::Bone, b.tail_bone);
        } else {
            self.floats(&b.tail_offset);
        }
        if b.has_inherit() {
            self.index(Kind::Bone, b.inherit_parent);
            self.f32(b.inherit_ratio);
        }
        if b.flags.contains(BoneFlags::FIXED_AXIS) {
            self.floats(&b.fixed_axis);
        }
        if b.flags.contains(BoneFlags::LOCAL_AXES) {
            self.floats(&b.local_x);
            self.floats(&b.local_z);
        }
        if b.flags.contains(BoneFlags::EXTERNAL_PARENT) {
            self.i32(b.external_key);
        }
        if b.flags.contains(BoneFlags::IK) {
            self.index(Kind::Bone, b.ik.target);
            self.i32(b.ik.loop_count);
            self.f32(b.ik.limit_angle);
            self.count(b.ik.links.len());
            for l in &b.ik.links {
                self.index(Kind::Bone, l.bone);
                match &l.limit {
                    Some(lim) => {
                        self.u8(1);
                        self.floats(&lim.lower);
                        self.floats(&lim.upper);
                    }
                    None => self.u8(0),
                }
            }
        }
    }

    fn morph(&mut self, m: &Morph) {
        self.text(&m.name);
        self.text(&m.name_en);
        self.u8(m.panel.to_byte());
        self.u8(m.offsets.kind_byte());
        self.count(m.offsets.len());
        match &m.offsets {
            MorphOffsets::Group(v) | MorphOffsets::Flip(v) => {
                for o in v {
                    self.index(Kind::Morph, o.morph);
                    self.f32(o.ratio);
                }
            }
            MorphOffsets::Vertex(v) => {
                for o in v {
                    self.vertex_index(o.vertex);
                    self.floats(&o.offset);
                }
            }
            MorphOffsets::Bone(v) => {
                for o in v {
                    self.index(Kind::Bone, o.bone);
                    self.floats(&o.translation);
                    self.floats(&o.rotation);
                }
            }
            MorphOffsets::Uv { offsets, .. } => {
                for o in offsets {
                    self.vertex_index(o.vertex);
                    self.floats(&o.offset);
                }
            }
            MorphOffsets::Material(v) => {
                for o in v {
                    self.index(Kind::Material, o.material);
                    self.u8(o.op.to_byte());
                    self.floats(&o.diffuse);
                    self.floats(&o.specular);
                    self.f32(o.specular_power);
                    self.floats(&o.ambient);
                    self.floats(&o.edge_color);
                    self.f32(o.edge_size);
                    self.floats(&o.texture);
                    self.floats(&o.sphere);
                    self.floats(&o.toon);
                }
            }
            MorphOffsets::Impulse(v) => {
                for o in v {
                    self.index(Kind::RigidBody, o.rigid_body);
                    self.u8(o.local as u8);
                    self.floats(&o.velocity);
                    self.floats(&o.torque);
                }
            }
        }
    }

    fn display_frame(&mut self, d: &DisplayFrame) {
        self.text(&d.name);
        self.text(&d.name_en);
        self.u8(d.special as u8);
        self.count(d.items.len());
        for item in &d.items {
            match *item {
                FrameItem::Bone(i) => {
                    self.u8(0);
                    self.index(Kind::Bone, i);
                }
                FrameItem::Morph(i) => {
                    self.u8(1);
                    self.index(Kind::Morph, i);
                }
            }
        }
    }

    fn rigid_body(&mut self, b: &RigidBody) {
        self.text(&b.name);
        self.text(&b.name_en);
        self.index(Kind::Bone, b.bone);
        self.u8(b.group);
        self.u16(b.collision_mask);
        self.u8(b.shape.to_byte());
        self.floats(&b.size);
        self.floats(&b.position);
        self.floats(&b.rotation);
        self.f32(b.mass);
        self.f32(b.linear_damping);
        self.f32(b.angular_damping);
        self.f32(b.restitution);
        self.f32(b.friction);
        self.u8(b.mode.to_byte());
    }

    fn joint(&mut self, j: &Joint) {
        self.text(&j.name);
        self.text(&j.name_en);
        self.u8(j.kind.to_byte());
        self.index(Kind::RigidBody, j.body_a);
        self.index(Kind::RigidBody, j.body_b);
        self.floats(&j.position);
        self.floats(&j.rotation);
        self.floats(&j.linear_lower);
        self.floats(&j.linear_upper);
        self.floats(&j.angular_lower);
        self.floats(&j.angular_upper);
        self.floats(&j.linear_spring);
        self.floats(&j.angular_spring);
    }

    fn soft_body(&mut self, s: &SoftBody) {
        self.text(&s.name);
        self.text(&s.name_en);
        self.u8(s.shape.to_byte());
        self.index(Kind::Material, s.material);
        self.u8(s.group);
        self.u16(s.collision_mask);
        self.u8(s.flags.0);
        self.i32(s.bending_link_distance);
        self.i32(s.cluster_count);
        self.f32(s.total_mass);
        self.f32(s.margin);
        self.i32(s.aero_model);
        self.floats(&[s.vcf, s.dp, s.dg, s.lf, s.pr, s.vc, s.df, s.mt, s.chr, s.khr, s.shr, s.ahr]);
        self.floats(&[s.srhr_cl, s.skhr_cl, s.sshr_cl, s.sr_splt_cl, s.sk_splt_cl, s.ss_splt_cl]);
        self.i32(s.v_it);
        self.i32(s.p_it);
        self.i32(s.d_it);
        self.i32(s.c_it);
        self.floats(&[s.lst, s.ast, s.vst]);
        self.count(s.anchors.len());
        for a in &s.anchors {
            self.index(Kind::RigidBody, a.rigid_body);
            self.vertex_index(a.vertex);
            self.u8(a.near as u8);
        }
        self.count(s.pins.len());
        for p in &s.pins {
            self.vertex_index(*p);
        }
    }

    fn model(&mut self, p: &Pmx) {
        self.header(&p.header);
        self.text(&p.info.name);
        self.text(&p.info.name_en);
        self.text(&p.info.comment);
        self.text(&p.info.comment_en);

        let uv_count = p.header.additional_uv_count as usize;
        self.count(p.vertices.len());
        for v in &p.vertices {
            self.vertex(v, uv_count);
        }
        self.count(p.faces.len());
        for f in &p.faces {
            self.vertex_index(*f);
        }
        self.count(p.textures.len());
        for t in &p.textures {
            self.text(t);
        }
        self.count(p.materials.len());
        for m in &p.materials {
            self.material(m);
        }
        self.count(p.bones.len());
        for b in &p.bones {
            self.bone(b);
        }
        self.count(p.morphs.len());
        for m in &p.morphs {
            self.morph(m);
        }
        self.count(p.display_frames.len());
        for d in &p.display_frames {
            self.display_frame(d);
        }
        self.count(p.rigid_bodies.len());
        for b in &p.rigid_bodies {
            self.rigid_body(b);
        }
        self.count(p.joints.len());
        for j in &p.joints {
            self.joint(j);
        }
        if self.version >= 2.1 {
            self.count(p.soft_bodies.len());
            for s in &p.soft_bodies {
                self.soft_body(s);
            }
        }
        self.out.extend_from_slice(&p.trailing);
    }
}

fn fits(used: IndexSizes, needed: IndexSizes) -> bool {
    used.max(needed) == used
}

fn check_lengths(p: &Pmx) -> Result<(), WriteError> {
    let limit = i32::MAX as usize;
    let too_long = |section, len: usize| if len > limit { Err(WriteError::TooLong { section, len }) } else { Ok(()) };
    too_long(Section::Vertices, p.vertices.len())?;
    too_long(Section::Faces, p.faces.len())?;
    too_long(Section::Textures, p.textures.len())?;
    too_long(Section::Materials, p.materials.len())?;
    too_long(Section::Bones, p.bones.len())?;
    too_long(Section::Morphs, p.morphs.len())?;
    too_long(Section::DisplayFrames, p.display_frames.len())?;
    too_long(Section::RigidBodies, p.rigid_bodies.len())?;
    too_long(Section::Joints, p.joints.len())?;
    too_long(Section::SoftBodies, p.soft_bodies.len())?;
    if p.header.extra_globals.len() > 247 {
        return Err(WriteError::TooLong { section: Section::Header, len: p.header.extra_globals.len() });
    }
    Ok(())
}

/// Та же модель без всего, чего нет в 2.0.
fn flat(p: &Pmx) -> Pmx {
    let mut p = p.clone();
    p.header.version = 2.0;
    for vertex in &mut p.vertices {
        if let Skinning::Qdef { bones, weights } = vertex.skinning {
            vertex.skinning = Skinning::Bdef4 { bones, weights };
        }
    }
    p.joints.iter_mut().for_each(|joint| joint.kind = JointKind::Spring6Dof);
    p.soft_bodies.clear();
    // Оригинал оставлял ссылкам на морфы прежние номера, и после выброшенных морфов они вели к чужим.
    let mut next = 0;
    let places: Vec<Option<i32>> = (p.morphs.iter())
        .map(|morph| {
            let kept = !matches!(morph.offsets, MorphOffsets::Impulse(_));
            next += i32::from(kept);
            kept.then_some(next - 1)
        })
        .collect();
    // Ссылка никуда так и остаётся ссылкой никуда.
    let place = |morph: &mut i32| match usize::try_from(*morph).ok().and_then(|i| places.get(i)) {
        Some(found) => found.map(|new| *morph = new).is_some(),
        None => true,
    };
    p.morphs.retain(|morph| !matches!(morph.offsets, MorphOffsets::Impulse(_)));
    for morph in &mut p.morphs {
        if let MorphOffsets::Group(rows) | MorphOffsets::Flip(rows) = &mut morph.offsets {
            rows.retain_mut(|row| place(&mut row.morph));
            morph.offsets = MorphOffsets::Group(std::mem::take(rows));
        }
    }
    for frame in &mut p.display_frames {
        frame.items.retain_mut(|item| match item {
            FrameItem::Morph(morph) => place(morph),
            FrameItem::Bone(_) => true,
        });
    }
    p
}

pub(super) fn write(p: &Pmx, options: &WriteOptions) -> Result<Vec<u8>, WriteError> {
    if p.header.additional_uv_count > 4 {
        return Err(WriteError::BadAdditionalUvCount(p.header.additional_uv_count));
    }
    check_lengths(p)?;

    let version = match options.version {
        VersionPolicy::Keep => {
            let v = p.header.version;
            if !(2.0..=2.1).contains(&v) {
                return Err(WriteError::BadVersion(v));
            }
            if v < 2.1 && p.required_version() > v {
                return Err(WriteError::RequiresV21(p.v21_features()));
            }
            v
        }
        VersionPolicy::Auto => p.required_version(),
        VersionPolicy::Enough => p.header.version.clamp(p.required_version(), 2.1),
        VersionPolicy::Flat => {
            return write(&flat(p), &WriteOptions { version: VersionPolicy::Keep, ..*options });
        }
    };

    let minimal = p.minimal_index_sizes();
    let mut sizes = match options.index_sizes {
        IndexSizePolicy::Preserve => p.header.index_sizes.max(minimal),
        IndexSizePolicy::Minimal => minimal,
    };

    // Размеры индексов выбираются по количеству объектов, но в модели может
    // лежать ссылка за пределы списка. Оригинал в таком случае молча обрезал
    // значение; здесь запись повторяется с расширенным индексом.
    let mut capacity = 0;
    loop {
        let mut w =
            Writer { out: Vec::with_capacity(capacity), encoding: p.header.encoding, sizes, version, needed: IndexSizes::default() };
        w.model(p);
        if fits(sizes, w.needed) {
            return Ok(w.out);
        }
        capacity = w.out.len() * 2;
        sizes = sizes.max(w.needed);
    }
}
