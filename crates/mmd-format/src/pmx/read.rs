//! Разбор PMX из памяти.
//!
//! Каждое чтение проверяет границы, каждый счётчик сверяется с остатком файла,
//! поэтому на битом или обрезанном файле получается внятная ошибка, а не мусор
//! в модели и не попытка выделить гигабайты памяти.

use super::error::{ReadError, ReadErrorKind, Section, Warning};
use super::types::*;

type Res<T> = Result<T, ReadError>;

struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
    encoding: Encoding,
    /// Файл версии 1.0: строки в Shift-JIS, настройки короче.
    shift_jis: bool,
    sizes: IndexSizes,
    section: Section,
    item: Option<usize>,
    warnings: Vec<Warning>,
    /// Из обрезанного файла берётся всё, что в нём есть, а не только целые списки.
    partly: bool,
}

impl<'a> Reader<'a> {
    fn err_at(&self, offset: usize, kind: ReadErrorKind) -> ReadError {
        ReadError { offset, section: self.section, index: self.item, kind }
    }

    fn warn_at(&mut self, offset: usize, message: String) {
        self.warnings.push(Warning { offset, section: self.section, index: self.item, message });
    }

    fn remaining(&self) -> usize {
        self.data.len() - self.pos
    }

    fn take(&mut self, n: usize) -> Res<&'a [u8]> {
        let available = self.remaining();
        if n > available {
            return Err(self.err_at(self.pos, ReadErrorKind::UnexpectedEof { needed: n, available }));
        }
        let s = &self.data[self.pos..self.pos + n];
        self.pos += n;
        Ok(s)
    }

    fn u8(&mut self) -> Res<u8> {
        Ok(self.take(1)?[0])
    }

    fn u16(&mut self) -> Res<u16> {
        let b = self.take(2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }

    fn i32(&mut self) -> Res<i32> {
        let b = self.take(4)?;
        Ok(i32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn f32(&mut self) -> Res<f32> {
        let b = self.take(4)?;
        Ok(f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn floats<const N: usize>(&mut self) -> Res<[f32; N]> {
        let b = self.take(4 * N)?;
        let mut out = [0.0f32; N];
        for (o, c) in out.iter_mut().zip(b.as_chunks::<4>().0) {
            *o = f32::from_le_bytes(*c);
        }
        Ok(out)
    }

    /// Счётчик элементов. `min_item` — наименьший возможный размер элемента в байтах.
    fn count(&mut self, min_item: usize) -> Res<usize> {
        let at = self.pos;
        let n = self.i32()?;
        if n < 0 {
            return Err(self.err_at(at, ReadErrorKind::NegativeCount(n)));
        }
        let count = n as usize;
        let max = self.remaining() / min_item.max(1);
        if count > max {
            return Err(self.err_at(at, ReadErrorKind::CountTooLarge { count, max }));
        }
        Ok(count)
    }

    fn text(&mut self) -> Res<String> {
        let at = self.pos;
        let len = self.i32()?;
        if len < 0 {
            return Err(self.err_at(at, ReadErrorKind::NegativeTextLength(len)));
        }
        let bytes = self.take(len as usize)?;
        if self.shift_jis {
            let (text, damaged) = encoding_rs::SHIFT_JIS.decode_without_bom_handling(bytes);
            if damaged {
                self.warn_at(at, "строка содержит некорректный Shift-JIS, повреждённые символы заменены".into());
            }
            return Ok(text.into_owned());
        }
        match self.encoding {
            Encoding::Utf8 => match std::str::from_utf8(bytes) {
                Ok(s) => Ok(s.to_owned()),
                Err(_) => {
                    self.warn_at(at, "строка содержит некорректный UTF-8, повреждённые символы заменены".into());
                    Ok(String::from_utf8_lossy(bytes).into_owned())
                }
            },
            Encoding::Utf16Le => {
                if bytes.len() % 2 != 0 {
                    self.warn_at(at, "нечётная длина строки UTF-16, последний байт отброшен".into());
                }
                let units = bytes.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c));
                let mut out = String::with_capacity(bytes.len() / 2);
                let mut damaged = false;
                for ch in char::decode_utf16(units) {
                    match ch {
                        Ok(c) => out.push(c),
                        Err(_) => {
                            damaged = true;
                            out.push(char::REPLACEMENT_CHARACTER);
                        }
                    }
                }
                if damaged {
                    self.warn_at(at, "строка содержит некорректный UTF-16, повреждённые символы заменены".into());
                }
                Ok(out)
            }
        }
    }

    /// Знаковый индекс (кость, материал, текстура, морф, тело).
    fn index(&mut self, size: IndexSize) -> Res<i32> {
        Ok(match size {
            IndexSize::One => self.u8()? as i8 as i32,
            IndexSize::Two => self.u16()? as i16 as i32,
            IndexSize::Four => self.i32()?,
        })
    }

    /// Индекс вершины: беззнаковый для 1 и 2 байт.
    fn vertex_index(&mut self) -> Res<u32> {
        Ok(match self.sizes.vertex {
            IndexSize::One => self.u8()? as u32,
            IndexSize::Two => self.u16()? as u32,
            IndexSize::Four => self.i32()? as u32,
        })
    }

    fn bone_index(&mut self) -> Res<i32> {
        self.index(self.sizes.bone)
    }

    // ─────────────── разделы ───────────────

    fn header(&mut self) -> Res<Header> {
        let magic = self.take(4)?;
        let magic = [magic[0], magic[1], magic[2], magic[3]];
        if &magic == b"Pmx " {
            return self.header_v1();
        }
        if &magic != b"PMX " {
            return Err(self.err_at(0, ReadErrorKind::BadMagic(magic)));
        }
        let version = self.f32()?;
        if !(2.0..=2.1).contains(&version) {
            return Err(self.err_at(4, ReadErrorKind::UnsupportedVersion(version)));
        }
        let at = self.pos;
        let globals_count = self.u8()?;
        if globals_count < 8 {
            return Err(self.err_at(at, ReadErrorKind::BadGlobalsCount(globals_count)));
        }
        let at = self.pos;
        let g = self.take(globals_count as usize)?;
        let encoding = match g[0] {
            0 => Encoding::Utf16Le,
            1 => Encoding::Utf8,
            b => return Err(self.err_at(at, ReadErrorKind::BadEncoding(b))),
        };
        if g[1] > 4 {
            return Err(self.err_at(at + 1, ReadErrorKind::TooManyAdditionalUv(g[1])));
        }
        let size = |i: usize, what: &'static str| {
            IndexSize::from_byte(g[i]).ok_or(ReadError {
                offset: at + i,
                section: Section::Header,
                index: None,
                kind: ReadErrorKind::BadIndexSize { what, value: g[i] },
            })
        };
        let index_sizes = IndexSizes {
            vertex: size(2, "вершины")?,
            texture: size(3, "текстуры")?,
            material: size(4, "материалы")?,
            bone: size(5, "кости")?,
            morph: size(6, "морфы")?,
            rigid_body: size(7, "твёрдые тела")?,
        };
        let extra_globals = g[8..].to_vec();
        if !extra_globals.is_empty() {
            self.warn_at(at + 8, format!("в заголовке {} лишних байт настроек, они сохранены как есть", extra_globals.len()));
        }
        self.encoding = encoding;
        self.sizes = index_sizes;
        Ok(Header { version, encoding, additional_uv_count: g[1], index_sizes, extra_globals })
    }

    /// Заголовок PMX 1.0. Дальше файл устроен как 2.0, отличаются порядок
    /// размеров индексов (размера индекса текстуры нет, он всегда 1) и строки.
    /// Модель переводится в 2.0: в старом виде её уже никто не читает.
    fn header_v1(&mut self) -> Res<Header> {
        self.take(4)?;
        let at = self.pos;
        let count = self.u8()?;
        if count < 5 {
            return Err(self.err_at(at, ReadErrorKind::BadGlobalsCount(count)));
        }
        let at = self.pos;
        let g = self.take(count as usize)?;
        let size = |i: usize, what: &'static str| {
            let kind = ReadErrorKind::BadIndexSize { what, value: g[i] };
            IndexSize::from_byte(g[i]).ok_or(ReadError { offset: at + i, section: Section::Header, index: None, kind })
        };
        self.sizes = IndexSizes {
            vertex: size(0, "вершины")?,
            bone: size(1, "кости")?,
            morph: size(2, "морфы")?,
            material: size(3, "материалы")?,
            rigid_body: size(4, "твёрдые тела")?,
            texture: IndexSize::One,
        };
        self.shift_jis = true;
        self.warn_at(0, "файл старой версии PMX 1.0: он переведён в 2.0 и сохранится как 2.0".into());
        Ok(Header { index_sizes: self.sizes, ..Header::default() })
    }

    fn model_info(&mut self) -> Res<ModelInfo> {
        Ok(ModelInfo { name: self.text()?, name_en: self.text()?, comment: self.text()?, comment_en: self.text()? })
    }

    fn vertex(&mut self, uv_count: usize) -> Res<Vertex> {
        let position = self.floats::<3>()?;
        let normal = self.floats::<3>()?;
        let uv = self.floats::<2>()?;
        let mut additional_uv = [[0.0f32; 4]; 4];
        for slot in additional_uv.iter_mut().take(uv_count) {
            *slot = self.floats::<4>()?;
        }
        let at = self.pos;
        let kind = self.u8()?;
        let skinning = match kind {
            0 => Skinning::Bdef1 { bone: self.bone_index()? },
            1 => {
                let bones = [self.bone_index()?, self.bone_index()?];
                Skinning::Bdef2 { bones, weight: self.f32()? }
            }
            2 | 4 => {
                let bones = [self.bone_index()?, self.bone_index()?, self.bone_index()?, self.bone_index()?];
                let weights = self.floats::<4>()?;
                if kind == 2 { Skinning::Bdef4 { bones, weights } } else { Skinning::Qdef { bones, weights } }
            }
            3 => {
                let bones = [self.bone_index()?, self.bone_index()?];
                let weight = self.f32()?;
                let c = self.floats::<3>()?;
                let r0 = self.floats::<3>()?;
                let r1 = self.floats::<3>()?;
                Skinning::Sdef { bones, weight, c, r0, r1 }
            }
            other => return Err(self.err_at(at, ReadErrorKind::UnknownDeform(other))),
        };
        let edge_scale = self.f32()?;
        Ok(Vertex { position, normal, uv, additional_uv, skinning, edge_scale })
    }

    fn material(&mut self) -> Res<Material> {
        let name = self.text()?;
        let name_en = self.text()?;
        let diffuse = self.floats::<4>()?;
        let specular = self.floats::<3>()?;
        let specular_power = self.f32()?;
        let ambient = self.floats::<3>()?;
        let flags = MaterialFlags(self.u8()?);
        let edge_color = self.floats::<4>()?;
        let edge_size = self.f32()?;
        let texture = self.index(self.sizes.texture)?;
        let sphere = self.index(self.sizes.texture)?;
        let sphere_mode = SphereMode::from_byte(self.u8()?);
        let at = self.pos;
        let toon = match self.u8()? {
            0 => Toon::Texture(self.index(self.sizes.texture)?),
            flag => {
                if flag != 1 {
                    self.warn_at(at, format!("флаг общего toon равен {flag}, ожидалось 0 или 1"));
                }
                Toon::Shared(self.u8()?)
            }
        };
        let memo = self.text()?;
        let index_count = self.i32()?;
        Ok(Material {
            name,
            name_en,
            diffuse,
            specular,
            specular_power,
            ambient,
            flags,
            edge_color,
            edge_size,
            texture,
            sphere,
            sphere_mode,
            toon,
            memo,
            index_count,
        })
    }

    fn bone(&mut self) -> Res<Bone> {
        let mut b = Bone {
            name: self.text()?,
            name_en: self.text()?,
            position: self.floats::<3>()?,
            parent: self.bone_index()?,
            layer: self.i32()?,
            flags: BoneFlags(self.u16()?),
            ..Bone::default()
        };
        if b.flags.contains(BoneFlags::TAIL_IS_BONE) {
            b.tail_bone = self.bone_index()?;
        } else {
            b.tail_offset = self.floats::<3>()?;
        }
        if b.has_inherit() {
            b.inherit_parent = self.bone_index()?;
            b.inherit_ratio = self.f32()?;
        }
        if b.flags.contains(BoneFlags::FIXED_AXIS) {
            b.fixed_axis = self.floats::<3>()?;
        }
        if b.flags.contains(BoneFlags::LOCAL_AXES) {
            b.local_x = self.floats::<3>()?;
            b.local_z = self.floats::<3>()?;
        }
        if b.flags.contains(BoneFlags::EXTERNAL_PARENT) {
            b.external_key = self.i32()?;
        }
        if b.flags.contains(BoneFlags::IK) {
            let target = self.bone_index()?;
            let loop_count = self.i32()?;
            let limit_angle = self.f32()?;
            let n = self.count(self.sizes.bone.bytes() + 1)?;
            let mut links = Vec::with_capacity(n);
            for _ in 0..n {
                let bone = self.bone_index()?;
                let limit = if self.u8()? != 0 { Some(IkLimit { lower: self.floats::<3>()?, upper: self.floats::<3>()? }) } else { None };
                links.push(IkLink { bone, limit });
            }
            b.ik = Ik { target, loop_count, limit_angle, links };
        }
        Ok(b)
    }

    fn morph(&mut self) -> Res<Morph> {
        let name = self.text()?;
        let name_en = self.text()?;
        let panel = MorphPanel::from_byte(self.u8()?);
        let at = self.pos;
        let kind = self.u8()?;
        let vs = self.sizes.vertex.bytes();
        let offsets = match kind {
            0 | 9 => {
                let n = self.count(self.sizes.morph.bytes() + 4)?;
                let mut v = Vec::with_capacity(n);
                for _ in 0..n {
                    v.push(GroupOffset { morph: self.index(self.sizes.morph)?, ratio: self.f32()? });
                }
                if kind == 0 { MorphOffsets::Group(v) } else { MorphOffsets::Flip(v) }
            }
            1 => {
                let n = self.count(vs + 12)?;
                let mut v = Vec::with_capacity(n);
                for _ in 0..n {
                    v.push(VertexOffset { vertex: self.vertex_index()?, offset: self.floats::<3>()? });
                }
                MorphOffsets::Vertex(v)
            }
            2 => {
                let n = self.count(self.sizes.bone.bytes() + 28)?;
                let mut v = Vec::with_capacity(n);
                for _ in 0..n {
                    v.push(BoneOffset { bone: self.bone_index()?, translation: self.floats::<3>()?, rotation: self.floats::<4>()? });
                }
                MorphOffsets::Bone(v)
            }
            3..=7 => {
                let n = self.count(vs + 16)?;
                let mut v = Vec::with_capacity(n);
                for _ in 0..n {
                    v.push(UvOffset { vertex: self.vertex_index()?, offset: self.floats::<4>()? });
                }
                MorphOffsets::Uv { channel: kind - 3, offsets: v }
            }
            8 => {
                let n = self.count(self.sizes.material.bytes() + 1 + 28 * 4)?;
                let mut v = Vec::with_capacity(n);
                for _ in 0..n {
                    v.push(MaterialOffset {
                        material: self.index(self.sizes.material)?,
                        op: MaterialOp::from_byte(self.u8()?),
                        diffuse: self.floats::<4>()?,
                        specular: self.floats::<3>()?,
                        specular_power: self.f32()?,
                        ambient: self.floats::<3>()?,
                        edge_color: self.floats::<4>()?,
                        edge_size: self.f32()?,
                        texture: self.floats::<4>()?,
                        sphere: self.floats::<4>()?,
                        toon: self.floats::<4>()?,
                    });
                }
                MorphOffsets::Material(v)
            }
            10 => {
                let n = self.count(self.sizes.rigid_body.bytes() + 1 + 24)?;
                let mut v = Vec::with_capacity(n);
                for _ in 0..n {
                    v.push(ImpulseOffset {
                        rigid_body: self.index(self.sizes.rigid_body)?,
                        local: self.u8()? != 0,
                        velocity: self.floats::<3>()?,
                        torque: self.floats::<3>()?,
                    });
                }
                MorphOffsets::Impulse(v)
            }
            other => return Err(self.err_at(at, ReadErrorKind::UnknownMorphKind(other))),
        };
        Ok(Morph { name, name_en, panel, offsets })
    }

    fn display_frame(&mut self) -> Res<DisplayFrame> {
        let name = self.text()?;
        let name_en = self.text()?;
        let special = self.u8()? != 0;
        let n = self.count(2)?;
        let mut items = Vec::with_capacity(n);
        for _ in 0..n {
            let at = self.pos;
            items.push(match self.u8()? {
                0 => FrameItem::Bone(self.bone_index()?),
                1 => FrameItem::Morph(self.index(self.sizes.morph)?),
                other => return Err(self.err_at(at, ReadErrorKind::UnknownFrameItem(other))),
            });
        }
        Ok(DisplayFrame { name, name_en, special, items })
    }

    fn rigid_body(&mut self) -> Res<RigidBody> {
        Ok(RigidBody {
            name: self.text()?,
            name_en: self.text()?,
            bone: self.bone_index()?,
            group: self.u8()?,
            collision_mask: self.u16()?,
            shape: BodyShape::from_byte(self.u8()?),
            size: self.floats::<3>()?,
            position: self.floats::<3>()?,
            rotation: self.floats::<3>()?,
            mass: self.f32()?,
            linear_damping: self.f32()?,
            angular_damping: self.f32()?,
            restitution: self.f32()?,
            friction: self.f32()?,
            mode: BodyMode::from_byte(self.u8()?),
        })
    }

    fn joint(&mut self) -> Res<Joint> {
        Ok(Joint {
            name: self.text()?,
            name_en: self.text()?,
            kind: JointKind::from_byte(self.u8()?),
            body_a: self.index(self.sizes.rigid_body)?,
            body_b: self.index(self.sizes.rigid_body)?,
            position: self.floats::<3>()?,
            rotation: self.floats::<3>()?,
            linear_lower: self.floats::<3>()?,
            linear_upper: self.floats::<3>()?,
            angular_lower: self.floats::<3>()?,
            angular_upper: self.floats::<3>()?,
            linear_spring: self.floats::<3>()?,
            angular_spring: self.floats::<3>()?,
        })
    }

    fn soft_body(&mut self) -> Res<SoftBody> {
        let mut s = SoftBody {
            name: self.text()?,
            name_en: self.text()?,
            shape: SoftBodyShape::from_byte(self.u8()?),
            material: self.index(self.sizes.material)?,
            group: self.u8()?,
            collision_mask: self.u16()?,
            flags: SoftBodyFlags(self.u8()?),
            bending_link_distance: self.i32()?,
            cluster_count: self.i32()?,
            total_mass: self.f32()?,
            margin: self.f32()?,
            aero_model: self.i32()?,
            vcf: self.f32()?,
            dp: self.f32()?,
            dg: self.f32()?,
            lf: self.f32()?,
            pr: self.f32()?,
            vc: self.f32()?,
            df: self.f32()?,
            mt: self.f32()?,
            chr: self.f32()?,
            khr: self.f32()?,
            shr: self.f32()?,
            ahr: self.f32()?,
            srhr_cl: self.f32()?,
            skhr_cl: self.f32()?,
            sshr_cl: self.f32()?,
            sr_splt_cl: self.f32()?,
            sk_splt_cl: self.f32()?,
            ss_splt_cl: self.f32()?,
            v_it: self.i32()?,
            p_it: self.i32()?,
            d_it: self.i32()?,
            c_it: self.i32()?,
            lst: self.f32()?,
            ast: self.f32()?,
            vst: self.f32()?,
            anchors: Vec::new(),
            pins: Vec::new(),
        };
        let vs = self.sizes.vertex.bytes();
        let n = self.count(self.sizes.rigid_body.bytes() + vs + 1)?;
        s.anchors.reserve_exact(n);
        for _ in 0..n {
            s.anchors.push(SoftBodyAnchor {
                rigid_body: self.index(self.sizes.rigid_body)?,
                // Оригинал читал этот индекс как знаковый, хотя писал как беззнаковый,
                // и ломал привязки на моделях с большим числом вершин.
                vertex: self.vertex_index()?,
                near: self.u8()? != 0,
            });
        }
        let n = self.count(vs)?;
        s.pins.reserve_exact(n);
        for _ in 0..n {
            s.pins.push(self.vertex_index()?);
        }
        Ok(s)
    }

    /// Прочитать список: счётчик, затем элементы; номер элемента попадает в ошибки.
    /// Элементы, прочитанные до ошибки, остаются в `out`.
    fn list<T>(&mut self, out: &mut Vec<T>, section: Section, min_item: usize, mut f: impl FnMut(&mut Self) -> Res<T>) -> Res<()> {
        self.section = section;
        self.item = None;
        let n = match self.count(min_item) {
            Err(ReadError { kind: ReadErrorKind::CountTooLarge { count, .. }, .. }) if self.partly => count,
            counted => counted?,
        };
        out.reserve(n.min(self.remaining() / min_item.max(1)));
        for i in 0..n {
            self.item = Some(i);
            out.push(f(self)?);
        }
        self.item = None;
        Ok(())
    }
}

pub(super) fn read(data: &[u8]) -> Res<(Pmx, Vec<Warning>)> {
    let mut pmx = Pmx::default();
    let mut r = reader(data, false);
    fill(&mut r, &mut pmx)?;
    Ok((pmx, r.warnings))
}

/// Прочитать сколько получится: модель до первой ошибки и сама ошибка.
pub(super) fn read_partly(data: &[u8]) -> (Pmx, Option<ReadError>) {
    let mut pmx = Pmx::default();
    let error = fill(&mut reader(data, true), &mut pmx).err();
    (pmx, error)
}

fn reader(data: &[u8], partly: bool) -> Reader<'_> {
    Reader {
        data,
        pos: 0,
        encoding: Encoding::Utf16Le,
        shift_jis: false,
        sizes: IndexSizes::default(),
        section: Section::Header,
        item: None,
        warnings: Vec::new(),
        partly,
    }
}

fn fill(r: &mut Reader<'_>, pmx: &mut Pmx) -> Res<()> {
    pmx.header = r.header()?;
    r.section = Section::ModelInfo;
    pmx.info = r.model_info()?;

    let uv_count = pmx.header.additional_uv_count as usize;
    let bs = r.sizes.bone.bytes();
    let ts = r.sizes.texture.bytes();
    let rs = r.sizes.rigid_body.bytes();

    r.list(&mut pmx.vertices, Section::Vertices, 32 + 16 * uv_count + 1 + bs + 4, |r| r.vertex(uv_count))?;
    r.list(&mut pmx.faces, Section::Faces, r.sizes.vertex.bytes(), |r| r.vertex_index())?;
    r.list(&mut pmx.textures, Section::Textures, 4, |r| r.text())?;
    r.list(&mut pmx.materials, Section::Materials, 4 * 3 + 65 + 2 * ts + 3 + 4, |r| r.material())?;
    r.list(&mut pmx.bones, Section::Bones, 4 * 2 + 12 + bs + 4 + 2 + bs, |r| r.bone())?;
    r.list(&mut pmx.morphs, Section::Morphs, 4 * 2 + 2 + 4, |r| r.morph())?;
    r.list(&mut pmx.display_frames, Section::DisplayFrames, 4 * 2 + 1 + 4, |r| r.display_frame())?;
    r.list(&mut pmx.rigid_bodies, Section::RigidBodies, 4 * 2 + bs + 4 + 36 + 20 + 1, |r| r.rigid_body())?;
    r.list(&mut pmx.joints, Section::Joints, 4 * 2 + 1 + 2 * rs + 96, |r| r.joint())?;
    if pmx.header.is_v21() {
        r.list(&mut pmx.soft_bodies, Section::SoftBodies, 4 * 2 + 100, |r| r.soft_body())?;
    }

    r.section = Section::Trailer;
    r.item = None;
    pmx.trailing = r.data[r.pos..].to_vec();
    if !pmx.trailing.is_empty() {
        r.warn_at(r.pos, format!("после данных модели осталось {} байт, они сохранены как есть", pmx.trailing.len()));
    }

    if !pmx.header.is_v21() {
        let f = pmx.v21_features();
        let structural = f.qdef_vertices + f.flip_morphs + f.impulse_morphs + f.extended_joints;
        if structural > 0 {
            r.warnings.push(Warning {
                offset: 4,
                section: Section::Header,
                index: None,
                message: format!("файл помечен как PMX {:.1}, но содержит возможности 2.1 ({f})", pmx.header.version),
            });
        }
    }

    Ok(())
}
