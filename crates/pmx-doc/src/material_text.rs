//! Свойства материала текстом: так PMX Editor передаёт их через буфер обмена.
//!
//! Первая строка — `[PMX_MATERIAL_TEXT]`, за ней по строке на свойство. Чего в тексте нет, то при
//! вставке не меняется.

use mmd_format::pmx::*;

use crate::csv::number;
use crate::ops::material::{Part, shared_toon, texture_number};

const HEADER: &str = "[PMX_MATERIAL_TEXT]";

fn tag(part: Part) -> &'static str {
    match part {
        Part::Name => "[Name]",
        Part::NameEn => "[NameE]",
        Part::Diffuse => "[Diffuse]",
        Part::Specular => "[Specular]",
        Part::Ambient => "[Ambient]",
        Part::Flags => "[Mode]",
        Part::Edge => "[Edge]",
        Part::Texture => "[Texture]",
        Part::Sphere => "[Sphere]",
        Part::Toon => "[Toon]",
        Part::Memo => "[Memo]",
    }
}

/// Флаги строки `[Mode]`; между своей тенью и цветом вершин в ней стоит вид рисования.
const MODE: [MaterialFlags; 4] =
    [MaterialFlags::DOUBLE_SIDED, MaterialFlags::GROUND_SHADOW, MaterialFlags::CAST_SHADOW, MaterialFlags::RECEIVE_SHADOW];

fn row(values: &[f32]) -> String {
    values.iter().map(|v| number(*v)).collect::<Vec<_>>().join(",")
}

/// Записать свойства `parts` материала.
pub fn write(pmx: &Pmx, m: &Material, parts: &[Part]) -> String {
    let path = |i: i32| usize::try_from(i).ok().and_then(|i| pmx.textures.get(i)).map_or("", String::as_str);
    let on = |flag| u8::from(m.flags.contains(flag));
    let mut lines = vec![HEADER.to_owned()];
    for &part in parts {
        let value = match part {
            Part::Name => m.name.clone(),
            Part::NameEn => m.name_en.clone(),
            Part::Diffuse => row(&m.diffuse),
            Part::Specular => format!("{},{}", row(&m.specular), number(m.specular_power)),
            Part::Ambient => row(&m.ambient),
            Part::Flags => {
                let draws = if on(MaterialFlags::POINTS) == 1 { 1 } else { on(MaterialFlags::LINES) * 2 };
                let [a, b, c, d] = MODE.map(on);
                format!("{a},{b},{c},{d},{draws},{}", on(MaterialFlags::VERTEX_COLOR))
            }
            Part::Edge => format!("{},{},{}", on(MaterialFlags::EDGE), number(m.edge_size), row(&m.edge_color)),
            Part::Texture => format!("\"{}\"", path(m.texture)),
            Part::Sphere => format!("\"{}\",{}", path(m.sphere), m.sphere_mode.to_byte()),
            Part::Toon => match m.toon {
                Toon::Shared(n) => format!("\"toon{:02}.bmp\"", u32::from(n) + 1),
                Toon::Texture(i) => format!("\"{}\"", path(i)),
            },
            Part::Memo => format!("\"{}\"", m.memo),
        };
        lines.push(format!("{} {value}", tag(part)));
    }
    lines.join("\r\n") + "\r\n"
}

/// Начинается ли этот кусок с такой метки, как бы её ни написали.
fn starts(text: &str, tag: &str) -> bool {
    text.get(..tag.len()).is_some_and(|head| head.eq_ignore_ascii_case(tag))
}

fn tagged(line: &str) -> Option<Part> {
    Part::ALL.into_iter().find(|part| starts(line.trim_start(), tag(*part)))
}

/// Это текст свойств материала.
pub fn is_material(text: &str) -> bool {
    starts(text.trim(), HEADER)
}

/// Разобрать текст на свойства и их значения. Примечание бывает в несколько строк и с кавычками.
fn split(text: &str) -> Vec<(Part, String)> {
    let mut found: Vec<(Part, String)> = Vec::new();
    for line in text.trim()[HEADER.len()..].split_inclusive('\n') {
        match tagged(line) {
            Some(part) => found.push((part, line.trim_start()[tag(part).len()..].to_owned())),
            None => {
                if let Some((Part::Memo, value)) = found.last_mut() {
                    value.push_str(line);
                }
            }
        }
    }
    found
}

fn unquoted(value: &str) -> Option<&str> {
    let inner = value.trim().strip_prefix('"')?;
    Some(inner.rfind('"').map_or(inner, |end| &inner[..end]))
}

/// Числа через запятую; непонятное — ноль, недостающее берётся из `rest`.
fn numbers<const N: usize>(value: &str, rest: [f32; N]) -> [f32; N] {
    let mut out = rest;
    let parse = |t: &str| t.trim().parse().ok().filter(|v: &f32| v.is_finite()).unwrap_or(0.0);
    out.iter_mut().zip(value.split(',')).for_each(|(v, text)| *v = parse(text));
    out
}

/// Применить текст к материалам `to`. `false` — это не свойства материала, модель не тронута.
pub fn paste(pmx: &mut Pmx, text: &str, to: &[usize]) -> bool {
    if !is_material(text) {
        return false;
    }
    let count = pmx.materials.len();
    let to: Vec<usize> = to.iter().copied().filter(|i| *i < count).collect();
    if to.is_empty() {
        return true;
    }
    for (part, value) in split(text) {
        let Some(change) = change(pmx, part, &value) else { continue };
        to.iter().for_each(|i| change(&mut pmx.materials[*i]));
    }
    true
}

type Change = Box<dyn Fn(&mut Material)>;

/// Что сделать с материалом по одной строке. Новые пути попадают в таблицу текстур.
fn change(pmx: &mut Pmx, part: Part, value: &str) -> Option<Change> {
    let plain = value.trim().to_owned();
    let on = |text: &str| text.trim() == "1";
    Some(match part {
        Part::Name => Box::new(move |m| m.name.clone_from(&plain)),
        Part::NameEn => Box::new(move |m| m.name_en.clone_from(&plain)),
        Part::Diffuse => {
            let color = numbers(value, [0.0, 0.0, 0.0, 1.0]);
            Box::new(move |m| m.diffuse = color)
        }
        Part::Specular => {
            let [r, g, b, power] = numbers(value, [0.0, 0.0, 0.0, 1.0]);
            Box::new(move |m| (m.specular, m.specular_power) = ([r, g, b], power))
        }
        Part::Ambient => {
            let color = numbers(value, [0.0; 3]);
            Box::new(move |m| m.ambient = color)
        }
        Part::Flags => {
            let cells: Vec<String> = value.split(',').map(|c| c.trim().to_owned()).collect();
            Box::new(move |m| {
                MODE.iter().zip(&cells).for_each(|(flag, cell)| m.flags.set(*flag, on(cell)));
                if let Some(draws @ ("0" | "1" | "2")) = cells.get(4).map(String::as_str) {
                    m.flags.set(MaterialFlags::POINTS, draws == "1");
                    m.flags.set(MaterialFlags::LINES, draws == "2");
                }
                if let Some(cell) = cells.get(5) {
                    m.flags.set(MaterialFlags::VERTEX_COLOR, on(cell));
                }
            })
        }
        Part::Edge => {
            let (edge, rest) = value.split_once(',').filter(|_| value.split(',').count() == 6)?;
            let (edge, [size, color @ ..]) = (on(edge), numbers(rest, [0.0; 5]));
            Box::new(move |m| {
                m.flags.set(MaterialFlags::EDGE, edge);
                (m.edge_size, m.edge_color) = (size, color);
            })
        }
        Part::Texture => {
            let index = texture_number(pmx, unquoted(value)?);
            Box::new(move |m| m.texture = index)
        }
        Part::Sphere => {
            let (path, mode) = value.rsplit_once(',')?;
            let index = texture_number(pmx, unquoted(path)?);
            let mode = SphereMode::from_byte(mode.trim().parse().unwrap_or(0));
            Box::new(move |m| (m.sphere, m.sphere_mode) = (index, mode))
        }
        Part::Toon => {
            let path = unquoted(value)?;
            let toon = shared_toon(path).map_or_else(|| Toon::Texture(texture_number(pmx, path)), Toon::Shared);
            Box::new(move |m| m.toon = toon)
        }
        Part::Memo => {
            let memo = unquoted(value)?.to_owned();
            Box::new(move |m| m.memo.clone_from(&memo))
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> (Pmx, Material) {
        let mut flags = MaterialFlags::empty();
        [MaterialFlags::DOUBLE_SIDED, MaterialFlags::LINES, MaterialFlags::EDGE].iter().for_each(|f| flags.set(*f, true));
        let material = Material {
            name: "髪[裏]".into(),
            name_en: "hair".into(),
            diffuse: [0.1, 0.25, 1.0, 0.5],
            specular: [0.5, 0.0, 0.0],
            specular_power: 5.0,
            ambient: [0.5; 3],
            flags,
            edge_color: [0.0, 0.0, 0.0, 1.0],
            edge_size: 1.5,
            texture: 0,
            sphere: 1,
            sphere_mode: SphereMode::Add,
            toon: Toon::Shared(2),
            memo: "первая \"строка\"\r\nвторая".into(),
            ..Material::default()
        };
        let pmx = Pmx { textures: vec!["tex\\a.png".into(), "b,1.spa".into()], ..Pmx::default() };
        (pmx, material)
    }

    #[test]
    fn the_text_is_the_one_of_the_old_editor_and_comes_back_in_another_model() {
        let (pmx, m) = sample();
        let text = write(&pmx, &m, &Part::ALL);
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(
            lines[..11],
            [
                "[PMX_MATERIAL_TEXT]",
                "[Name] 髪[裏]",
                "[NameE] hair",
                "[Diffuse] 0.1,0.25,1,0.5",
                "[Specular] 0.5,0,0,5",
                "[Ambient] 0.5,0.5,0.5",
                "[Mode] 1,0,0,0,2,0",
                "[Edge] 1,1.5,0,0,0,1",
                "[Texture] \"tex\\a.png\"",
                "[Sphere] \"b,1.spa\",2",
                "[Toon] \"toon03.bmp\"",
            ]
        );
        let mut other = Pmx { textures: vec!["своя.png".into()], materials: vec![Material::default(); 3], ..Pmx::default() };
        assert!(paste(&mut other, &text, &[0, 2, 9]));
        let wanted = Material { texture: 1, sphere: 2, ..m };
        assert_eq!((&other.materials[0], &other.materials[2]), (&wanted, &wanted));
        assert_eq!(other.materials[1], Material::default());
        assert_eq!(other.textures, ["своя.png", "tex\\a.png", "b,1.spa"]);
    }

    #[test]
    fn only_the_written_lines_are_pasted_and_the_edge_flag_goes_with_the_edge() {
        let (pmx, m) = sample();
        let blank = Material { name: "свой".into(), ..Material::default() };
        let mut other = Pmx { materials: vec![blank.clone()], ..Pmx::default() };
        let edge = |p: &Pmx| (p.materials[0].flags.contains(MaterialFlags::EDGE), p.materials[0].edge_size);
        let own = edge(&other);
        paste(&mut other, &write(&pmx, &m, &[Part::Flags]), &[0]);
        assert!(other.materials[0].flags.contains(MaterialFlags::LINES));
        assert_eq!((edge(&other), other.materials[0].name.as_str()), (own, "свой"));
        paste(&mut other, &write(&pmx, &m, &[Part::Edge]), &[0]);
        assert_eq!(edge(&other), (true, 1.5));

        // Текст, поправленный руками: регистр меток не важен, из неполных строк берётся что есть.
        other.materials[0] = blank;
        paste(&mut other, "[pmx_material_text]\n[edge] 1,2\n[Mode] 1\n[diffuse] 1, x\n[NAME]\n", &[0]);
        assert_eq!((edge(&other), other.materials[0].diffuse, other.materials[0].name.as_str()), (own, [1.0, 0.0, 0.0, 1.0], ""));
        let before = other.clone();
        assert!(!paste(&mut other, "Material,\"а\"", &[0]));
        assert_eq!(other, before);
    }
}
