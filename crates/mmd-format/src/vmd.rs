//! Формат движений VMD. Чтение и запись корректного файла дают те же байты.

use std::collections::BTreeSet;

use crate::pmx::Pmx;
use crate::text::{Cursor, FixedText, FormatError, Sink};

const MAGIC_V2: &[u8] = b"Vocaloid Motion Data 0002";
const MAGIC_V1: &[u8] = b"Vocaloid Motion Data file";

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoneKey {
    pub name: FixedText<15>,
    pub frame: u32,
    pub position: [f32; 3],
    /// Кватернион x, y, z, w.
    pub rotation: [f32; 4],
    /// Кривые сглаживания как в файле.
    pub interpolation: [u8; 64],
}

impl BoneKey {
    /// Кривые X, Y, Z и поворота: x1, y1, x2, y2 каждой.
    ///
    /// MMD 9 хранит на месте первых чисел Z и поворота признак физики, а сами
    /// числа остаются только в следующей строке таблицы, сдвинутой на одно место.
    pub fn curves(&self) -> [[u8; 4]; 4] {
        let ip = &self.interpolation;
        let mut curves = std::array::from_fn(|c| [ip[c], ip[c + 4], ip[c + 8], ip[c + 12]]);
        if self.physics_mark().is_some() {
            (curves[2][0], curves[3][0]) = (ip[17], ip[18]);
        }
        curves
    }

    /// То же, но каждая кривая из своей строки таблицы: так читает MMD. В его файлах строки согласованы.
    pub fn curves_by_rows(&self) -> [[u8; 4]; 4] {
        std::array::from_fn(|c| std::array::from_fn(|n| self.interpolation[c * 16 + n * 4]))
    }

    fn physics_mark(&self) -> Option<bool> {
        match (self.interpolation[2], self.interpolation[3]) {
            // Нули бывают и настоящими числами кривой: тогда они повторены в следующей строке.
            (0, 0) => Some(false),
            (0x63, 0x0F) => Some(true),
            _ => None,
        }
    }

    /// Ключ выключает физику кости.
    pub fn physics_off(&self) -> bool {
        self.physics_mark() == Some(true)
    }

    /// Таблица сглаживания так, как её пишет MMD 9.
    pub fn pack(curves: [[u8; 4]; 4], physics_off: bool) -> [u8; 64] {
        let mut first = [0u8; 16];
        for (c, curve) in curves.iter().enumerate() {
            for (n, v) in curve.iter().enumerate() {
                first[n * 4 + c] = *v;
            }
        }
        let mut table = [0u8; 64];
        for (shift, row) in table.as_chunks_mut::<16>().0.iter_mut().enumerate() {
            row[..16 - shift].copy_from_slice(&first[shift..]);
        }
        (table[2], table[3]) = if physics_off { (0x63, 0x0F) } else { (0, 0) };
        table
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MorphKey {
    pub name: FixedText<15>,
    pub frame: u32,
    pub weight: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CameraKey {
    pub frame: u32,
    pub distance: f32,
    pub position: [f32; 3],
    pub rotation: [f32; 3],
    pub interpolation: [u8; 24],
    pub fov: u32,
    /// Не ноль — перспектива выключена.
    pub orthographic: u8,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LightKey {
    pub frame: u32,
    pub color: [f32; 3],
    pub direction: [f32; 3],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShadowKey {
    pub frame: u32,
    pub mode: u8,
    pub distance: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct IkKey {
    pub frame: u32,
    /// Модель показана.
    pub visible: u8,
    /// Имя кости IK и включён ли он.
    pub states: Vec<(FixedText<20>, u8)>,
}

/// Движение. Разделы после морфов появились в формате позже: `None` значит,
/// что файл заканчивается раньше этого раздела.
#[derive(Clone, Debug, PartialEq)]
pub struct Vmd {
    /// Первые 30 байт файла: подпись и то, что MMD оставил после неё.
    pub magic: [u8; 30],
    /// Имя модели: 20 байт в нынешней версии формата, 10 в первой.
    pub model_name: Vec<u8>,
    pub bones: Vec<BoneKey>,
    pub morphs: Vec<MorphKey>,
    pub cameras: Option<Vec<CameraKey>>,
    pub lights: Option<Vec<LightKey>>,
    pub shadows: Option<Vec<ShadowKey>>,
    pub ik: Option<Vec<IkKey>>,
    pub trailing: Vec<u8>,
}

impl Default for Vmd {
    fn default() -> Self {
        let mut magic = [0u8; 30];
        magic[..MAGIC_V2.len()].copy_from_slice(MAGIC_V2);
        Self {
            magic,
            model_name: vec![0; 20],
            bones: Vec::new(),
            morphs: Vec::new(),
            cameras: Some(Vec::new()),
            lights: Some(Vec::new()),
            shadows: Some(Vec::new()),
            ik: Some(Vec::new()),
            trailing: Vec::new(),
        }
    }
}

/// Начинается ли файл как VMD.
pub fn is_vmd(data: &[u8]) -> bool {
    data.starts_with(b"Vocaloid Motion Data")
}

/// Прочитать список: счётчик и элементы постоянного размера.
fn list<T>(
    c: &mut Cursor<'_>,
    what: &'static str,
    size: usize,
    mut item: impl FnMut(&mut Cursor<'_>) -> Result<T, FormatError>,
) -> Result<Vec<T>, FormatError> {
    c.what = what;
    let n = c.u32()? as usize;
    let n = c.count(n, size)?;
    (0..n).map(|_| item(c)).collect()
}

impl Vmd {
    pub fn from_bytes(data: &[u8]) -> Result<Self, FormatError> {
        let mut c = Cursor::new(data);
        let magic: [u8; 30] = c.array()?;
        let name_length = if magic.starts_with(MAGIC_V2) {
            20
        } else if magic.starts_with(MAGIC_V1) {
            10
        } else {
            return Err(FormatError { offset: 0, message: "это не VMD: нет подписи «Vocaloid Motion Data»".to_owned() });
        };
        let model_name = c.take(name_length)?.to_vec();

        let bones = list(&mut c, "кости", 111, |c| {
            Ok(BoneKey { name: c.fixed()?, frame: c.u32()?, position: c.floats()?, rotation: c.floats()?, interpolation: c.array()? })
        })?;
        let morphs = list(&mut c, "морфы", 23, |c| Ok(MorphKey { name: c.fixed()?, frame: c.u32()?, weight: c.f32()? }))?;

        let mut vmd = Self { magic, model_name, bones, morphs, cameras: None, lights: None, shadows: None, ik: None, trailing: Vec::new() };
        if c.at_end() {
            return Ok(vmd);
        }
        let second = vmd.is_second();
        vmd.cameras = Some(list(&mut c, "камера", if second { 61 } else { 36 }, |c| {
            let (frame, distance, position, rotation) = (c.u32()?, c.f32()?, c.floats()?, c.floats()?);
            let (interpolation, fov, orthographic) = if second {
                (c.array()?, c.u32()?, c.u8()?)
            } else {
                // Первый вид знал одну кривую на всё, а угла обзора у него не было: MMD берёт 45°.
                let curve: [u8; 4] = c.array()?;
                (std::array::from_fn(|i| curve[i % 4]), 45, 0)
            };
            Ok(CameraKey { frame, distance, position, rotation, interpolation, fov, orthographic })
        })?);
        if c.at_end() {
            return Ok(vmd);
        }
        vmd.lights = Some(list(&mut c, "свет", 28, |c| Ok(LightKey { frame: c.u32()?, color: c.floats()?, direction: c.floats()? }))?);
        if c.at_end() || !second {
            // Теней и IK в первом виде не бывает: что бы ни шло дальше, MMD этого не читает.
            vmd.trailing = c.rest().to_vec();
            return Ok(vmd);
        }
        vmd.shadows = Some(list(&mut c, "тень", 9, |c| Ok(ShadowKey { frame: c.u32()?, mode: c.u8()?, distance: c.f32()? }))?);
        if c.at_end() {
            return Ok(vmd);
        }
        vmd.ik = Some(list(&mut c, "IK и видимость", 9, |c| {
            let (frame, visible) = (c.u32()?, c.u8()?);
            let n = c.u32()? as usize;
            let n = c.count(n, 21)?;
            let states = (0..n).map(|_| Ok((c.fixed()?, c.u8()?))).collect::<Result<_, FormatError>>()?;
            Ok(IkKey { frame, visible, states })
        })?);
        vmd.trailing = c.rest().to_vec();
        Ok(vmd)
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut s = Sink::default();
        s.bytes(&self.magic);
        s.bytes(&self.model_name);
        s.u32(self.bones.len() as u32);
        for k in &self.bones {
            s.bytes(&k.name.0);
            s.u32(k.frame);
            s.floats(&k.position);
            s.floats(&k.rotation);
            s.bytes(&k.interpolation);
        }
        s.u32(self.morphs.len() as u32);
        for k in &self.morphs {
            s.bytes(&k.name.0);
            s.u32(k.frame);
            s.f32(k.weight);
        }
        // Каждый следующий раздел пишется, только если есть все предыдущие.
        let Some(cameras) = &self.cameras else { return s.0 };
        s.u32(cameras.len() as u32);
        for k in cameras {
            s.u32(k.frame);
            s.f32(k.distance);
            s.floats(&k.position);
            s.floats(&k.rotation);
            if self.is_second() {
                s.bytes(&k.interpolation);
                s.u32(k.fov);
                s.u8(k.orthographic);
            } else {
                s.bytes(&k.interpolation[..4]);
            }
        }
        let Some(lights) = &self.lights else { return s.0 };
        s.u32(lights.len() as u32);
        for k in lights {
            s.u32(k.frame);
            s.floats(&k.color);
            s.floats(&k.direction);
        }
        if !self.is_second() {
            s.bytes(&self.trailing);
            return s.0;
        }
        let Some(shadows) = &self.shadows else { return s.0 };
        s.u32(shadows.len() as u32);
        for k in shadows {
            s.u32(k.frame);
            s.u8(k.mode);
            s.f32(k.distance);
        }
        let Some(ik) = &self.ik else { return s.0 };
        s.u32(ik.len() as u32);
        for k in ik {
            s.u32(k.frame);
            s.u8(k.visible);
            s.u32(k.states.len() as u32);
            for (name, enabled) in &k.states {
                s.bytes(&name.0);
                s.u8(*enabled);
            }
        }
        s.bytes(&self.trailing);
        s.0
    }

    /// Имя модели, для которой записано движение.
    pub fn model_name(&self) -> String {
        let end = self.model_name.iter().position(|b| *b == 0).unwrap_or(self.model_name.len());
        crate::text::decode_sjis(&self.model_name[..end])
    }

    /// Сделано ли движение для модели с таким именем. Длинное имя в файл целиком не помещается, и сверяется
    /// только то, что поместилось: MMD сравнивает с полным именем и своё же движение принимает за чужое.
    pub fn is_of(&self, model: &str) -> bool {
        let room = self.model_name.len();
        let end = self.model_name.iter().position(|b| *b == 0).unwrap_or(room);
        let written = &self.model_name[..end];
        // Мы обрезаем имя по границе знака, а MMD — где придётся, хоть посреди него.
        let whole = crate::text::encode_sjis(model, room + 1);
        written == crate::text::encode_sjis(model, room) || end == room && whole.starts_with(written)
    }

    /// Номер последнего кадра.
    pub fn last_frame(&self) -> u32 {
        let frames = self.bones.iter().map(|k| k.frame).chain(self.morphs.iter().map(|k| k.frame));
        let extra = self.cameras.iter().flatten().map(|k| k.frame).chain(self.lights.iter().flatten().map(|k| k.frame));
        frames.chain(extra).max().unwrap_or(0)
    }

    /// Файл с подписью «0002»: прежняя на десять байт короче отводит место имени модели.
    pub fn is_second(&self) -> bool {
        self.magic.starts_with(MAGIC_V2)
    }

    /// Движение камеры и света, а не модели.
    pub fn is_camera_motion(&self) -> bool {
        self.bones.is_empty() && self.morphs.is_empty() && self.cameras.as_ref().is_some_and(|c| !c.is_empty())
    }
}

/// Насколько движение подходит модели. MMD связывает ключи с костями и
/// морфами по именам: ключи для имён, которых в модели нет, просто не сработают.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct MotionMatch {
    /// Сколько разных костей и морфов затрагивает движение.
    pub bones: usize,
    pub morphs: usize,
    /// Имена из движения, которых нет в модели.
    pub missing_bones: Vec<String>,
    pub missing_morphs: Vec<String>,
    /// Имена модели, которые длиннее 15 байт в Shift-JIS или не записываются в
    /// ней: VMD не сможет к ним обратиться вовсе.
    pub unreachable_bones: Vec<String>,
    pub unreachable_morphs: Vec<String>,
}

/// Сверить движение с моделью.
pub fn match_motion(vmd: &Vmd, pmx: &Pmx) -> MotionMatch {
    fn compare<'a>(used: BTreeSet<String>, model: impl Iterator<Item = &'a str> + Clone) -> (usize, Vec<String>, Vec<String>) {
        // В движении имя обрезано до 15 байт, поэтому имена модели сравниваются в том же виде: MMD режет по байтам,
        // другие программы — по целым знакам.
        let forms = |name| [FixedText::<15>::cut(name).text(), FixedText::<15>::new(name).text()];
        let reachable: BTreeSet<String> = model.clone().flat_map(forms).collect();
        let missing = used.iter().filter(|name| !reachable.contains(*name)).cloned().collect();
        let unreachable = model.filter(|name| !crate::text::fits_sjis(name, 15)).map(str::to_owned).collect();
        (used.len(), missing, unreachable)
    }
    let (bones, missing_bones, unreachable_bones) =
        compare(vmd.bones.iter().map(|k| k.name.text()).collect(), pmx.bones.iter().map(|b| b.name.as_str()));
    let (morphs, missing_morphs, unreachable_morphs) =
        compare(vmd.morphs.iter().map(|k| k.name.text()).collect(), pmx.morphs.iter().map(|m| m.name.as_str()));
    MotionMatch { bones, morphs, missing_bones, missing_morphs, unreachable_bones, unreachable_morphs }
}
