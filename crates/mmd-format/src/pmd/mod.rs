//! Формат PMD — предшественник PMX. Структуры повторяют файл, чтение и
//! запись корректного файла дают те же байты.

mod convert;
mod ex;
mod export;

use crate::text::{Cursor, FixedText, FormatError, Sink};

pub use convert::{kind, to_pmx};
pub use ex::read_ex;
pub use export::from_pmx;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PmdVertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
    pub bones: [u16; 2],
    /// Вес первой кости в процентах, 0..=100.
    pub weight: u8,
    /// Не ноль — контур у вершины выключен.
    pub no_edge: u8,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PmdMaterial {
    pub diffuse: [f32; 3],
    pub alpha: f32,
    pub specular_power: f32,
    pub specular: [f32; 3],
    pub ambient: [f32; 3],
    /// Номер в списке toon-текстур; 0xFF — нет.
    pub toon: u8,
    /// Не ноль — контур и тень на земле.
    pub edge: u8,
    pub index_count: u32,
    /// «текстура», «сфера.sph» или «текстура*сфера.spa».
    pub texture: FixedText<20>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PmdBone {
    pub name: FixedText<20>,
    /// 0xFFFF — нет родителя.
    pub parent: u16,
    /// Кость, на которую указывает хвост; 0 — нет.
    pub tail: u16,
    /// 0 вращение, 1 вращение и перемещение, 2 IK, 4 под влиянием IK,
    /// 5 наследует вращение, 6 цель IK, 7 скрытая, 8 скручивание,
    /// 9 наследует вращение с коэффициентом.
    pub kind: u8,
    /// Смысл зависит от вида: источник наследования либо коэффициент в процентах.
    pub ik_parent: u16,
    pub position: [f32; 3],
}

#[derive(Clone, Debug, PartialEq)]
pub struct PmdIk {
    pub bone: u16,
    pub target: u16,
    pub iterations: u16,
    /// Предел шага в четвертях радиана.
    pub weight: f32,
    pub links: Vec<u16>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PmdMorph {
    pub name: FixedText<20>,
    /// 0 — базовый морф, 1 брови, 2 глаза, 3 рот, 4 прочее.
    pub category: u8,
    /// У базового морфа — номер вершины и её позиция; у остальных — номер
    /// строки базового морфа и смещение.
    pub offsets: Vec<(u32, [f32; 3])>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PmdBoneDisplay {
    pub bone: u16,
    /// Номер рамки, считая с единицы.
    pub frame: u8,
}

/// Английские имена — необязательная часть файла.
#[derive(Clone, Debug, PartialEq)]
pub struct PmdEnglish {
    pub name: FixedText<20>,
    pub comment: FixedText<256>,
    pub bone_names: Vec<FixedText<20>>,
    /// Имена всех морфов, кроме базового.
    pub morph_names: Vec<FixedText<20>>,
    pub frame_names: Vec<FixedText<50>>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PmdBody {
    pub name: FixedText<20>,
    /// 0xFFFF — тело привязано к первой кости модели.
    pub bone: u16,
    pub group: u8,
    pub collision_mask: u16,
    pub shape: u8,
    pub size: [f32; 3],
    /// Позиция относительно кости (в PMX она абсолютная).
    pub position: [f32; 3],
    pub rotation: [f32; 3],
    pub mass: f32,
    pub linear_damping: f32,
    pub angular_damping: f32,
    pub restitution: f32,
    pub friction: f32,
    pub mode: u8,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PmdJoint {
    pub name: FixedText<20>,
    pub body_a: u32,
    pub body_b: u32,
    pub position: [f32; 3],
    pub rotation: [f32; 3],
    pub linear_lower: [f32; 3],
    pub linear_upper: [f32; 3],
    pub angular_lower: [f32; 3],
    pub angular_upper: [f32; 3],
    pub linear_spring: [f32; 3],
    pub angular_spring: [f32; 3],
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct PmdPhysics {
    pub bodies: Vec<PmdBody>,
    pub joints: Vec<PmdJoint>,
}

/// Расширения, появившиеся в формате позже. Старые файлы обрываются раньше,
/// поэтому каждое следующее расширение возможно только при наличии предыдущего.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct PmdExtensions {
    /// Английские имена; `None` — в файле стоит признак «английских имён нет».
    pub english: Option<PmdEnglish>,
    /// Десять имён toon-текстур.
    pub toons: Option<Box<[FixedText<100>; 10]>>,
    /// Физика. Бывает только вместе со списком toon-текстур.
    pub physics: Option<PmdPhysics>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Pmd {
    pub version: f32,
    pub name: FixedText<20>,
    pub comment: FixedText<256>,
    pub vertices: Vec<PmdVertex>,
    pub faces: Vec<u16>,
    pub materials: Vec<PmdMaterial>,
    pub bones: Vec<PmdBone>,
    pub iks: Vec<PmdIk>,
    /// Морфы; первым идёт базовый.
    pub morphs: Vec<PmdMorph>,
    /// Морфы, показываемые в панели выражений (номера в списке морфов).
    pub morph_display: Vec<u16>,
    pub frame_names: Vec<FixedText<50>>,
    pub bone_display: Vec<PmdBoneDisplay>,
    /// `None` — файл заканчивается сразу после списка рамок.
    pub extensions: Option<PmdExtensions>,
    /// Байты после конца известных данных.
    pub trailing: Vec<u8>,
}

impl Default for Pmd {
    fn default() -> Self {
        Self {
            version: 1.0,
            name: FixedText::default(),
            comment: FixedText::default(),
            vertices: Vec::new(),
            faces: Vec::new(),
            materials: Vec::new(),
            bones: Vec::new(),
            iks: Vec::new(),
            morphs: Vec::new(),
            morph_display: Vec::new(),
            frame_names: Vec::new(),
            bone_display: Vec::new(),
            extensions: Some(PmdExtensions::default()),
            trailing: Vec::new(),
        }
    }
}

/// Начинается ли файл как PMD.
pub fn is_pmd(data: &[u8]) -> bool {
    data.starts_with(b"Pmd")
}

impl Pmd {
    pub fn from_bytes(data: &[u8]) -> Result<Self, FormatError> {
        let mut c = Cursor::new(data);
        if c.take(3)? != b"Pmd" {
            return Err(FormatError { offset: 0, message: "это не PMD: файл начинается не с «Pmd»".to_owned() });
        }
        let version = c.f32()?;
        let name = c.fixed()?;
        let comment = c.fixed()?;

        c.what = "вершины";
        let n = c.u32()? as usize;
        let n = c.count(n, 38)?;
        let mut vertices = Vec::with_capacity(n);
        for _ in 0..n {
            vertices.push(PmdVertex {
                position: c.floats()?,
                normal: c.floats()?,
                uv: c.floats()?,
                bones: [c.u16()?, c.u16()?],
                weight: c.u8()?,
                no_edge: c.u8()?,
            });
        }

        c.what = "грани";
        let n = c.u32()? as usize;
        let n = c.count(n, 2)?;
        let mut faces = Vec::with_capacity(n);
        for _ in 0..n {
            faces.push(c.u16()?);
        }

        c.what = "материалы";
        let n = c.u32()? as usize;
        let n = c.count(n, 70)?;
        let mut materials = Vec::with_capacity(n);
        for _ in 0..n {
            materials.push(PmdMaterial {
                diffuse: c.floats()?,
                alpha: c.f32()?,
                specular_power: c.f32()?,
                specular: c.floats()?,
                ambient: c.floats()?,
                toon: c.u8()?,
                edge: c.u8()?,
                index_count: c.u32()?,
                texture: c.fixed()?,
            });
        }

        c.what = "кости";
        let n = c.u16()? as usize;
        let n = c.count(n, 39)?;
        let mut bones = Vec::with_capacity(n);
        for _ in 0..n {
            bones.push(PmdBone {
                name: c.fixed()?,
                parent: c.u16()?,
                tail: c.u16()?,
                kind: c.u8()?,
                ik_parent: c.u16()?,
                position: c.floats()?,
            });
        }

        c.what = "IK";
        let n = c.u16()? as usize;
        let n = c.count(n, 11)?;
        let mut iks = Vec::with_capacity(n);
        for _ in 0..n {
            let (bone, target) = (c.u16()?, c.u16()?);
            let links = c.u8()? as usize;
            let (iterations, weight) = (c.u16()?, c.f32()?);
            let links = c.count(links, 2)?;
            let links = (0..links).map(|_| c.u16()).collect::<Result<_, _>>()?;
            iks.push(PmdIk { bone, target, iterations, weight, links });
        }

        c.what = "морфы";
        let n = c.u16()? as usize;
        let n = c.count(n, 25)?;
        let mut morphs = Vec::with_capacity(n);
        for _ in 0..n {
            let name = c.fixed()?;
            let count = c.u32()? as usize;
            let category = c.u8()?;
            let count = c.count(count, 16)?;
            let mut offsets = Vec::with_capacity(count);
            for _ in 0..count {
                offsets.push((c.u32()?, c.floats()?));
            }
            morphs.push(PmdMorph { name, category, offsets });
        }

        c.what = "рамки отображения";
        let n = c.u8()? as usize;
        let morph_display = (0..n).map(|_| c.u16()).collect::<Result<_, _>>()?;
        let n = c.u8()? as usize;
        let frame_names: Vec<FixedText<50>> = (0..n).map(|_| c.fixed()).collect::<Result<_, _>>()?;
        let n = c.u32()? as usize;
        let n = c.count(n, 3)?;
        let mut bone_display = Vec::with_capacity(n);
        for _ in 0..n {
            bone_display.push(PmdBoneDisplay { bone: c.u16()?, frame: c.u8()? });
        }

        let extensions = if c.at_end() { None } else { Some(read_extensions(&mut c, bones.len(), morphs.len(), frame_names.len())?) };
        let trailing = c.rest().to_vec();
        Ok(Self {
            version,
            name,
            comment,
            vertices,
            faces,
            materials,
            bones,
            iks,
            morphs,
            morph_display,
            frame_names,
            bone_display,
            extensions,
            trailing,
        })
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut s = Sink::default();
        s.bytes(b"Pmd");
        s.f32(self.version);
        s.bytes(&self.name.0);
        s.bytes(&self.comment.0);

        s.u32(self.vertices.len() as u32);
        for v in &self.vertices {
            s.floats(&v.position);
            s.floats(&v.normal);
            s.floats(&v.uv);
            s.u16(v.bones[0]);
            s.u16(v.bones[1]);
            s.u8(v.weight);
            s.u8(v.no_edge);
        }
        s.u32(self.faces.len() as u32);
        for f in &self.faces {
            s.u16(*f);
        }
        s.u32(self.materials.len() as u32);
        for m in &self.materials {
            s.floats(&m.diffuse);
            s.f32(m.alpha);
            s.f32(m.specular_power);
            s.floats(&m.specular);
            s.floats(&m.ambient);
            s.u8(m.toon);
            s.u8(m.edge);
            s.u32(m.index_count);
            s.bytes(&m.texture.0);
        }
        s.u16(self.bones.len() as u16);
        for b in &self.bones {
            s.bytes(&b.name.0);
            s.u16(b.parent);
            s.u16(b.tail);
            s.u8(b.kind);
            s.u16(b.ik_parent);
            s.floats(&b.position);
        }
        s.u16(self.iks.len() as u16);
        for ik in &self.iks {
            s.u16(ik.bone);
            s.u16(ik.target);
            s.u8(ik.links.len() as u8);
            s.u16(ik.iterations);
            s.f32(ik.weight);
            for link in &ik.links {
                s.u16(*link);
            }
        }
        s.u16(self.morphs.len() as u16);
        for m in &self.morphs {
            s.bytes(&m.name.0);
            s.u32(m.offsets.len() as u32);
            s.u8(m.category);
            for (index, offset) in &m.offsets {
                s.u32(*index);
                s.floats(offset);
            }
        }
        s.u8(self.morph_display.len() as u8);
        for index in &self.morph_display {
            s.u16(*index);
        }
        s.u8(self.frame_names.len() as u8);
        for name in &self.frame_names {
            s.bytes(&name.0);
        }
        s.u32(self.bone_display.len() as u32);
        for d in &self.bone_display {
            s.u16(d.bone);
            s.u8(d.frame);
        }

        if let Some(ext) = &self.extensions {
            match &ext.english {
                None => s.u8(0),
                Some(en) => {
                    s.u8(1);
                    s.bytes(&en.name.0);
                    s.bytes(&en.comment.0);
                    for name in en.bone_names.iter().chain(&en.morph_names) {
                        s.bytes(&name.0);
                    }
                    for name in &en.frame_names {
                        s.bytes(&name.0);
                    }
                }
            }
            if let Some(toons) = &ext.toons {
                for toon in toons.iter() {
                    s.bytes(&toon.0);
                }
                if let Some(physics) = &ext.physics {
                    s.u32(physics.bodies.len() as u32);
                    for b in &physics.bodies {
                        s.bytes(&b.name.0);
                        s.u16(b.bone);
                        s.u8(b.group);
                        s.u16(b.collision_mask);
                        s.u8(b.shape);
                        s.floats(&b.size);
                        s.floats(&b.position);
                        s.floats(&b.rotation);
                        s.floats(&[b.mass, b.linear_damping, b.angular_damping, b.restitution, b.friction]);
                        s.u8(b.mode);
                    }
                    s.u32(physics.joints.len() as u32);
                    for j in &physics.joints {
                        s.bytes(&j.name.0);
                        s.u32(j.body_a);
                        s.u32(j.body_b);
                        for v in [
                            j.position,
                            j.rotation,
                            j.linear_lower,
                            j.linear_upper,
                            j.angular_lower,
                            j.angular_upper,
                            j.linear_spring,
                            j.angular_spring,
                        ] {
                            s.floats(&v);
                        }
                    }
                }
            }
        }
        s.bytes(&self.trailing);
        s.0
    }
}

fn read_extensions(c: &mut Cursor<'_>, bones: usize, morphs: usize, frames: usize) -> Result<PmdExtensions, FormatError> {
    c.what = "английские имена";
    let english = if c.u8()? != 0 {
        let name = c.fixed()?;
        let comment = c.fixed()?;
        let bone_names = (0..bones).map(|_| c.fixed()).collect::<Result<_, _>>()?;
        let morph_names = (0..morphs.saturating_sub(1)).map(|_| c.fixed()).collect::<Result<_, _>>()?;
        let frame_names = (0..frames).map(|_| c.fixed()).collect::<Result<_, _>>()?;
        Some(PmdEnglish { name, comment, bone_names, morph_names, frame_names })
    } else {
        None
    };
    if c.at_end() {
        return Ok(PmdExtensions { english, toons: None, physics: None });
    }

    c.what = "toon-текстуры";
    let mut toons = Box::new([FixedText::<100>::default(); 10]);
    for toon in toons.iter_mut() {
        *toon = c.fixed()?;
    }
    if c.at_end() {
        return Ok(PmdExtensions { english, toons: Some(toons), physics: None });
    }

    c.what = "твёрдые тела";
    let n = c.u32()? as usize;
    let n = c.count(n, 83)?;
    let mut bodies = Vec::with_capacity(n);
    for _ in 0..n {
        bodies.push(PmdBody {
            name: c.fixed()?,
            bone: c.u16()?,
            group: c.u8()?,
            collision_mask: c.u16()?,
            shape: c.u8()?,
            size: c.floats()?,
            position: c.floats()?,
            rotation: c.floats()?,
            mass: c.f32()?,
            linear_damping: c.f32()?,
            angular_damping: c.f32()?,
            restitution: c.f32()?,
            friction: c.f32()?,
            mode: c.u8()?,
        });
    }
    c.what = "соединения";
    let n = c.u32()? as usize;
    let n = c.count(n, 124)?;
    let mut joints = Vec::with_capacity(n);
    for _ in 0..n {
        joints.push(PmdJoint {
            name: c.fixed()?,
            body_a: c.u32()?,
            body_b: c.u32()?,
            position: c.floats()?,
            rotation: c.floats()?,
            linear_lower: c.floats()?,
            linear_upper: c.floats()?,
            angular_lower: c.floats()?,
            angular_upper: c.floats()?,
            linear_spring: c.floats()?,
            angular_spring: c.floats()?,
        });
    }
    Ok(PmdExtensions { english, toons: Some(toons), physics: Some(PmdPhysics { bodies, joints }) })
}
