//! «PMX 1.0» — расширенный PMD первых версий PMX Editor: те же части, что в PMD, но строки любой длины
//! и номера нужной ширины. Сам редактор его давно не пишет, а читать умеет для старых плагинов.

use std::collections::HashMap;

use super::convert::{Textures, material, to_pmx};
use super::{Pmd, PmdBone, PmdIk, PmdMaterial, PmdVertex};
use crate::pmx::*;
use crate::text::{Cursor, FixedText, FormatError, decode_sjis};

/// Ширина номеров в файле.
struct Sizes {
    vertex: u8,
    bone: u8,
    morph: u8,
    body: u8,
}

/// Номер шириной `size` байт; без `signed` старший бит — часть числа.
fn index(c: &mut Cursor<'_>, size: u8, signed: bool) -> Result<i32, FormatError> {
    Ok(match (size, signed) {
        (1, true) => i32::from(c.u8()? as i8),
        (1, false) => i32::from(c.u8()?),
        (2, true) => i32::from(c.u16()? as i16),
        (2, false) => i32::from(c.u16()?),
        (4, _) => c.u32()? as i32,
        _ => return Err(c.error(format!("неизвестная ширина номера {size}"))),
    })
}

fn string(c: &mut Cursor<'_>) -> Result<String, FormatError> {
    let length = usize::try_from(c.u32()? as i32).unwrap_or(0);
    Ok(decode_sjis(c.take(length)?))
}

/// Список: число элементов и они сами, каждый не короче `least` байт.
fn list<T>(
    c: &mut Cursor<'_>,
    what: &'static str,
    least: usize,
    mut item: impl FnMut(&mut Cursor<'_>) -> Result<T, FormatError>,
) -> Result<Vec<T>, FormatError> {
    c.what = what;
    let count = usize::try_from(c.u32()? as i32).unwrap_or(0);
    let count = c.count(count, least)?;
    (0..count).map(|_| item(c)).collect()
}

/// Номер в полях PMD; всё, чего в них нет, значит «никуда».
fn short(index: i32) -> u16 {
    u16::try_from(index).unwrap_or(u16::MAX)
}

/// Прочитать файл и перевести его в PMX по тем же правилам, что и PMD.
pub fn read_ex(data: &[u8]) -> Result<Pmx, FormatError> {
    let mut c = Cursor::new(data);
    if c.take(4)? != b"Pmx " {
        return Err(FormatError { offset: 0, message: "это не PMX 1.0: файл начинается не с «Pmx»".to_owned() });
    }
    c.f32()?;
    let length = usize::from(c.u8()?);
    let &[vertex, bone, morph, _, body, ..] = c.take(length)? else {
        return Err(c.error("в заголовке нет ширины номеров"));
    };
    let sizes = Sizes { vertex, bone, morph, body };
    c.f32()?;
    let info = ModelInfo { name: string(&mut c)?, name_en: string(&mut c)?, comment: string(&mut c)?, comment_en: string(&mut c)? };
    // Признак английских имён: сами имена лежат в файле и без него.
    c.u8()?;
    let bone_index = |c: &mut Cursor<'_>| index(c, sizes.bone, true);
    let vertex_index = |c: &mut Cursor<'_>| index(c, sizes.vertex, false);

    let mut pmd = Pmd {
        vertices: list(&mut c, "вершины", 36, |c| {
            Ok(PmdVertex {
                position: c.floats()?,
                normal: c.floats()?,
                uv: c.floats()?,
                bones: [short(bone_index(c)?), short(bone_index(c)?)],
                weight: c.u8()?,
                no_edge: c.u8()?,
            })
        })?,
        ..Pmd::default()
    };
    let faces = list(&mut c, "грани", 1, |c| vertex_index(c).map(|v| v as u32))?;
    let materials = list(&mut c, "материалы", 65, |c| {
        let name = string(c)?;
        let [r, g, b, alpha] = c.floats()?;
        let [sr, sg, sb, specular_power] = c.floats()?;
        let plain = PmdMaterial {
            diffuse: [r, g, b],
            alpha,
            specular_power,
            specular: [sr, sg, sb],
            ambient: c.floats()?,
            toon: u8::try_from(c.u32()? as i32).unwrap_or(u8::MAX),
            edge: c.u8()?,
            index_count: c.u32()?,
            texture: FixedText::default(),
        };
        let (texture, sphere) = (string(c)?, string(c)?);
        let mode = match c.u8()? {
            _ if sphere.is_empty() => SphereMode::None,
            2 => SphereMode::Add,
            _ => SphereMode::Multiply,
        };
        Ok((name, plain, (texture, sphere, mode)))
    })?;
    let bones = list(&mut c, "кости", 24, |c| {
        let names = [string(c)?, string(c)?];
        let [parent, tail, kind, source] = [bone_index(c)?, bone_index(c)?, bone_index(c)?, bone_index(c)?];
        let plain = PmdBone {
            name: names[0].as_str().into(),
            parent: short(parent),
            tail: short(tail),
            kind: u8::try_from(kind).unwrap_or(0),
            ik_parent: short(source),
            position: c.floats()?,
        };
        Ok((names, plain, source))
    })?;
    pmd.bones = bones.iter().map(|(_, plain, _)| *plain).collect();
    pmd.iks = list(&mut c, "IK", 14, |c| {
        Ok(PmdIk {
            bone: short(bone_index(c)?),
            target: short(bone_index(c)?),
            iterations: short(c.u32()? as i32),
            weight: c.f32()?,
            links: list(c, "звенья IK", 1, bone_index)?.into_iter().map(short).collect(),
        })
    })?;
    let morphs = list(&mut c, "морфы", 13, |c| {
        Ok(Morph {
            name: string(c)?,
            name_en: string(c)?,
            panel: MorphPanel::from_byte(c.u8()?),
            offsets: MorphOffsets::Vertex(list(c, "смещения морфа", 13, |c| {
                Ok(VertexOffset { vertex: vertex_index(c)? as u32, offset: c.floats()? })
            })?),
        })
    })?;
    let shown = list(&mut c, "рамка выражений", 1, |c| index(c, sizes.morph, true).map(FrameItem::Morph))?;
    let frames = list(&mut c, "рамки отображения", 12, |c| {
        let (name, name_en) = (string(c)?, string(c)?);
        Ok(DisplayFrame {
            name, name_en, special: false, items: list(c, "кости рамки", 1, |c| bone_index(c).map(FrameItem::Bone))?
        })
    })?;
    let mut number = 0;
    let toons = list(&mut c, "toon-текстуры", 1, |c| {
        number += 1;
        if c.u8()? > 0 { string(c) } else { Ok(format!("toon{number:02}.bmp")) }
    })?;
    let bodies = list(&mut c, "физические тела", 65, |c| {
        Ok(RigidBody {
            name: string(c)?,
            name_en: String::new(),
            bone: bone_index(c)?,
            group: c.u8()?,
            collision_mask: c.u16()?,
            shape: BodyShape::from_byte(c.u8()?),
            size: c.floats()?,
            position: c.floats()?,
            rotation: c.floats()?,
            mass: c.f32()?,
            linear_damping: c.f32()?,
            angular_damping: c.f32()?,
            restitution: c.f32()?,
            friction: c.f32()?,
            mode: BodyMode::from_byte(c.u8()?),
        })
    })?;
    let joints = list(&mut c, "соединения", 102, |c| {
        Ok(Joint {
            name: string(c)?,
            name_en: String::new(),
            kind: JointKind::Spring6Dof,
            body_a: index(c, sizes.body, true)?,
            body_b: index(c, sizes.body, true)?,
            position: c.floats()?,
            rotation: c.floats()?,
            linear_lower: c.floats()?,
            linear_upper: c.floats()?,
            angular_lower: c.floats()?,
            angular_upper: c.floats()?,
            linear_spring: c.floats()?,
            angular_spring: c.floats()?,
        })
    })?;

    let (mut pmx, _) = to_pmx(&pmd);
    let mut textures = Textures::default();
    pmx.materials = materials
        .into_iter()
        .map(|(name, plain, maps)| Material { name, name_en: String::new(), ..material(&plain, maps, &toons, &mut textures) })
        .collect();
    pmx.textures = textures.paths;
    (pmx.info, pmx.faces, pmx.morphs, pmx.rigid_bodies, pmx.joints) = (info, faces, morphs, bodies, joints);
    name_bones(&mut pmx, &bones);
    pmx.display_frames[1].items = shown;
    pmx.display_frames.extend(frames);
    Ok(pmx)
}

/// Имена и доли поворота, которые не поместились в поля PMD. Лишним IK перевод добавил свои кости после остальных.
fn name_bones(pmx: &mut Pmx, bones: &[([String; 2], PmdBone, i32)]) {
    let parents: HashMap<usize, usize> = pmx.bones.iter().enumerate().skip(bones.len()).map(|(i, b)| (i, b.parent as usize)).collect();
    for (i, bone) in pmx.bones.iter_mut().enumerate() {
        let ([name, name_en], plain, source) = &bones[parents.get(&i).copied().unwrap_or(i)];
        bone.name = if i < bones.len() { name.clone() } else { format!("{name}+") };
        bone.name_en.clone_from(name_en);
        if plain.kind == super::kind::INHERIT_RATIO {
            bone.inherit_ratio = *source as f32 / 100.0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::{Sink, encode_sjis_text};

    fn text(s: &mut Sink, text: &str) {
        let bytes = encode_sjis_text(text).unwrap();
        s.u32(bytes.len() as u32);
        s.bytes(&bytes);
    }

    fn file() -> Vec<u8> {
        let mut s = Sink::default();
        s.bytes(b"Pmx ");
        s.f32(1.0);
        s.bytes(&[5, 1, 1, 1, 1, 1]);
        s.f32(1.0);
        ["модель", "model", "о ней", "about"].iter().for_each(|t| text(&mut s, t));
        s.u8(1);
        s.u32(3);
        for (bones, weight) in [([0, 1], 30), ([1, 255], 100), ([2, 0], 0)] {
            s.floats(&[1.0, 2.0, 3.0, 0.0, 0.0, -1.0, 0.5, 0.25]);
            s.bytes(&bones);
            s.bytes(&[weight, 0]);
        }
        s.u32(3);
        s.bytes(&[0, 1, 2]);
        s.u32(1);
        text(&mut s, "ткань");
        s.floats(&[0.1, 0.2, 0.3, 0.5, 0.6, 0.7, 0.8, 9.0, 0.4, 0.5, 0.6]);
        s.u32(1);
        s.u8(1);
        s.u32(3);
        text(&mut s, "очень длинное имя картинки.png");
        text(&mut s, "блик.spa");
        s.u8(2);
        s.u32(4);
        for (name, [parent, tail, kind, source]) in
            [("корень с очень длинным именем", [-1, 1, 1, 0]), ("左ひざ", [0, 0, 4, 2]), ("IK", [0, 0, 2, 0]), ("доля", [0, 1, 9, -50])]
        {
            text(&mut s, name);
            text(&mut s, "en");
            s.bytes(&[parent, tail, kind, source].map(|v: i8| v as u8));
            s.floats(&[0.0, 1.0, 0.0]);
        }
        s.u32(2);
        for target in [0, 1] {
            s.bytes(&[2, target]);
            s.u32(8);
            s.f32(0.25);
            s.u32(1);
            s.u8(1);
        }
        s.u32(1);
        text(&mut s, "улыбка");
        text(&mut s, "smile");
        s.u8(3);
        s.u32(1);
        s.u8(2);
        s.floats(&[0.0, 1.0, 0.0]);
        s.u32(1);
        s.u8(0);
        s.u32(1);
        text(&mut s, "тело");
        text(&mut s, "body");
        s.u32(2);
        s.bytes(&[1, 0]);
        s.u32(2);
        s.u8(0);
        s.u8(1);
        text(&mut s, "own.bmp");
        s.u32(1);
        text(&mut s, "капсула");
        s.bytes(&[0, 3]);
        s.u16(0xFFF0);
        s.u8(2);
        s.floats(&[1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 0.0, 0.0, 0.0, 1.5, 0.1, 0.2, 0.3, 0.4]);
        s.u8(1);
        s.u32(1);
        text(&mut s, "связь");
        s.bytes(&[0, 255]);
        s.floats(&[7.0; 24]);
        s.0
    }

    #[test]
    fn every_part_of_the_first_pmx_is_read() {
        let p = read_ex(&file()).unwrap();
        assert_eq!((p.info.name.as_str(), p.info.comment_en.as_str()), ("модель", "about"));
        assert!(matches!(p.vertices[0].skinning, Skinning::Bdef2 { bones: [0, 1], weight } if (weight - 0.3).abs() < 1e-6));
        assert_eq!([1, 2].map(|i| p.vertices[i].skinning.clone()), [Skinning::Bdef1 { bone: 1 }, Skinning::Bdef1 { bone: 0 }]);
        assert_eq!(p.faces, [0, 1, 2]);
        let m = &p.materials[0];
        assert_eq!((m.name.as_str(), m.sphere_mode, m.toon, m.specular_power), ("ткань", SphereMode::Add, Toon::Texture(2), 9.0));
        assert_eq!(p.textures, ["очень длинное имя картинки.png", "блик.spa", "own.bmp"]);
        let names: Vec<_> = p.bones.iter().map(|b| b.name.as_str()).collect();
        assert_eq!(names, ["корень с очень длинным именем", "左ひざ", "IK", "доля", "IK+"]);
        assert_eq!((p.bones[3].inherit_ratio, p.bones[3].inherit_parent), (-0.5, 1));
        assert_eq!((p.bones[2].ik.target, p.bones[4].ik.target, p.bones[4].parent), (0, 1, 2));
        assert!(p.bones[2].ik.links[0].limit.is_some());
        assert_eq!(p.morphs[0].offsets, MorphOffsets::Vertex(vec![VertexOffset { vertex: 2, offset: [0.0, 1.0, 0.0] }]));
        assert_eq!(p.display_frames[1].items, [FrameItem::Morph(0)]);
        assert_eq!((p.display_frames[2].name_en.as_str(), p.display_frames[2].items.len()), ("body", 2));
        // Место тела здесь записано сразу в модели, а не от кости.
        assert_eq!((p.rigid_bodies[0].position, p.rigid_bodies[0].group), ([4.0, 5.0, 6.0], 3));
        assert_eq!((p.joints[0].body_a, p.joints[0].body_b), (0, -1));
    }

    #[test]
    fn a_broken_file_is_an_error() {
        let whole = file();
        assert!(read_ex(b"PMX \0\0\0\x40").is_err());
        for end in 0..whole.len() {
            assert!(read_ex(&whole[..end]).is_err(), "{end}");
        }
    }
}
