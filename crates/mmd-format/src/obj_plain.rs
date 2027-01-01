//! OBJ так, как его читал и писал плагин старого PMX Editor: числа переносятся без единой перемены, поэтому
//! модель из другой программы приходит отражённой, а развёртка перевёрнутой. Грани без материала пропадают.

use std::collections::HashMap;
use std::fmt::Write;
use std::path::Path;

use crate::pmx::*;
use crate::text::{decode_sjis, encode_sjis};

fn number(text: &str) -> f32 {
    text.parse().ok().filter(|v: &f32| v.is_finite()).unwrap_or(0.0)
}

fn numbers<const N: usize>(words: &[&str]) -> Option<[f32; N]> {
    (words.len() > N).then(|| std::array::from_fn(|n| number(words[n + 1])))
}

/// Материал библиотеки: имени плагин ему не давал.
struct Paint {
    key: String,
    material: Material,
    texture: String,
    faces: Vec<u32>,
}

fn read_library(text: &str) -> Vec<Paint> {
    let mut all: Vec<Paint> = Vec::new();
    // Повторённое имя продолжает тот материал, который читали последним.
    for line in text.lines() {
        let words: Vec<&str> = line.trim().split(' ').filter(|w| !w.is_empty()).collect();
        let Some(word) = words.first() else { continue };
        if let ("newmtl", Some(key)) = (*word, words.get(1))
            && !all.iter().any(|m| m.key == *key)
        {
            let material = Material {
                diffuse: [0.0, 0.0, 0.0, 1.0],
                specular: [0.0; 3],
                specular_power: 0.0,
                ambient: [0.0; 3],
                flags: MaterialFlags::empty(),
                sphere_mode: SphereMode::Multiply,
                ..Material::default()
            };
            all.push(Paint { key: (*key).to_owned(), material, texture: String::new(), faces: Vec::new() });
        }
        let Some(Paint { material: m, texture, .. }) = all.last_mut() else { continue };
        match *word {
            "map_Kd" if words.len() > 1 => *texture = words[1].to_owned(),
            "Ka" => m.ambient = numbers(&words).unwrap_or(m.ambient),
            "Kd" => {
                if let Some(color) = numbers::<3>(&words) {
                    m.diffuse[..3].copy_from_slice(&color);
                }
            }
            "Ks" => m.specular = numbers(&words).unwrap_or(m.specular),
            "Ns" if words.len() > 1 => m.specular_power = number(words[1]),
            "d" if words.len() > 1 => m.diffuse[3] = number(words[1]),
            _ => {}
        }
    }
    all
}

/// Разобрать OBJ в пустую модель `pmx`. `library` по имени файла MTL возвращает его текст.
pub fn read(mut pmx: Pmx, text: &str, library: impl Fn(&str) -> Option<String>) -> Pmx {
    let (mut places, mut normals, mut uvs) = (Vec::new(), Vec::new(), Vec::new());
    // Вторая библиотека заменяет первую, но уже названные материалы остаются.
    let (mut paints, mut known) = (Vec::<Paint>::new(), None);
    let (mut now, mut order) = (None, Vec::new());
    let mut made: HashMap<[i64; 3], u32> = HashMap::new();
    for line in text.lines() {
        let words: Vec<&str> = line.trim().split(' ').filter(|w| !w.is_empty()).collect();
        let Some(word) = words.first() else { continue };
        match (*word, known) {
            ("mtllib", _) if words.len() > 1 => {
                known = library(words[1]).map(|text| {
                    let from = paints.len();
                    paints.extend(read_library(&text));
                    from
                });
            }
            ("v", _) => places.extend(numbers::<3>(&words)),
            ("vt", _) => uvs.extend(numbers::<2>(&words)),
            ("vn", _) => normals.extend(numbers::<3>(&words)),
            ("usemtl", Some(from)) if words.len() > 1 => {
                // Материал, названный снова, встаёт в список ещё раз.
                if let Some(at) = paints[from..].iter().position(|m| m.key == words[1]).map(|n| n + from) {
                    now = Some(at);
                    order.push(at);
                }
            }
            ("f", Some(_)) if matches!(words.len(), 4 | 5) => {
                let Some(paint) = now.and_then(|at| paints.get_mut(at)) else { continue };
                let corners: Vec<u32> = words[1..]
                    .iter()
                    .map(|corner| {
                        let mut parts = corner.split('/').map(|n| n.parse::<i32>().map_or(-1, |n| i64::from(n) - 1));
                        let key: [i64; 3] = std::array::from_fn(|_| parts.next().unwrap_or(-1));
                        *made.entry(key).or_insert_with(|| {
                            let [v, t, n] = key.map(|n| usize::try_from(n).ok());
                            pmx.vertices.push(Vertex {
                                position: v.and_then(|i| places.get(i).copied()).unwrap_or_default(),
                                normal: n.and_then(|i| normals.get(i).copied()).unwrap_or_default(),
                                uv: t.and_then(|i| uvs.get(i).copied()).unwrap_or_default(),
                                skinning: Skinning::Bdef1 { bone: 0 },
                                ..Vertex::default()
                            });
                            pmx.vertices.len() as u32 - 1
                        })
                    })
                    .collect();
                paint.faces.extend_from_slice(&corners[..3]);
                if let [a, _, c, d] = corners[..] {
                    paint.faces.extend([c, d, a]);
                }
            }
            _ => {}
        }
    }
    for Paint { material, texture, faces, .. } in order.iter().map(|at| &paints[*at]) {
        let mut material = Material { index_count: faces.len() as i32, ..material.clone() };
        if !texture.is_empty() {
            let at = pmx.textures.iter().position(|t| t == texture).unwrap_or_else(|| {
                pmx.textures.push(texture.clone());
                pmx.textures.len() - 1
            });
            material.texture = at as i32;
        }
        pmx.materials.push(material);
        pmx.faces.extend(faces);
    }
    pmx
}

/// Прочитать OBJ с диска вместе с библиотекой материалов рядом с ним.
pub fn load(blank: Pmx, path: &Path) -> Result<Pmx, String> {
    let text = |path: &Path| std::fs::read(path).ok().map(|bytes| decode_sjis(&bytes));
    let source = text(path).ok_or("не удалось прочитать файл OBJ")?;
    Ok(read(blank, &source, |library| text(&path.with_file_name(library))))
}

/// Записать сетку модели в OBJ и MTL. `library` — имя файла MTL. `None` — нет вершин или материалов.
pub fn write(pmx: &Pmx, library: &str) -> Option<[Vec<u8>; 2]> {
    if pmx.vertices.is_empty() || pmx.materials.is_empty() {
        return None;
    }
    let (mut obj, mut mtl) = (format!("# {}\r\n\r\nmtllib {library}\r\n\r\n", pmx.info.name), String::new());
    for v in &pmx.vertices {
        let _ = write!(obj, "v {} {} {}\r\n", v.position[0], v.position[1], v.position[2]);
    }
    obj.push_str("\r\n");
    for v in &pmx.vertices {
        let _ = write!(obj, "vt {} {}\r\n", v.uv[0], v.uv[1]);
    }
    obj.push_str("\r\n");
    for v in &pmx.vertices {
        let _ = write!(obj, "vn {} {} {}\r\n", v.normal[0], v.normal[1], v.normal[2]);
    }
    obj.push_str("\r\ng obj1\r\n");
    let mut start = 0;
    for (n, m) in pmx.materials.iter().enumerate() {
        let end = (start + m.index_count.max(0) as usize).min(pmx.faces.len());
        let _ = write!(obj, "usemtl m{n}\r\n");
        for f in pmx.faces[start..end].as_chunks::<3>().0 {
            let [a, b, c] = f.map(|v| v + 1);
            let _ = write!(obj, "f {a}/{a}/{a} {b}/{b}/{b} {c}/{c}/{c}\r\n");
        }
        start = end;
        let _ = write!(mtl, "newmtl m{n}\r\n");
        if let Some(path) = usize::try_from(m.texture).ok().and_then(|i| pmx.textures.get(i)).filter(|t| !t.is_empty()) {
            let _ = write!(mtl, "map_Kd {path}\r\n");
        }
        let (d, a, s) = (m.diffuse, m.ambient, m.specular);
        let _ = write!(mtl, "Ka {} {} {}\r\nKd {} {} {}\r\nKs {} {} {}\r\n", a[0], a[1], a[2], d[0], d[1], d[2], s[0], s[1], s[2]);
        let _ = write!(mtl, "Ns {}\r\nd {}\r\n\r\n", m.specular_power, d[3]);
    }
    Some([obj, mtl].map(|text| encode_sjis(&text, usize::MAX)))
}

#[cfg(test)]
mod tests {
    use super::*;

    const MTL: &str = "newmtl красный\nKd 1 0.5 0\nd 0.25\nmap_Kd tex\\a.png\nnewmtl синий\nKa 0 0 1";

    fn library(name: &str) -> Option<String> {
        (name == "a.mtl").then(|| MTL.to_owned())
    }

    #[test]
    fn numbers_come_as_they_are() {
        let text = "mtllib a.mtl b.mtl\nv 1 2 3\nv 4 5 6\nv 7 8 9\nv 1 1 1\nvt 0.25 0.75\nvn 0 0 1\nf 1 2 3\nusemtl красный\n\
                    f 1/1/1 2/1/1 3/1/1 4/1/1\nf 1 2 3 4 1\nusemtl синий\nf 1/1/1 9 3\nusemtl нет такого\nf 3/1/1 2/1/1 1/1/1\nusemtl красный";
        let pmx = read(Pmx::default(), text, library);
        // До `usemtl` и с пятью углами граней нет, незнакомое имя прежнего материала не меняет,
        // а названный снова встаёт в список вместе со своими гранями.
        assert_eq!(pmx.materials.iter().map(|m| m.index_count).collect::<Vec<_>>(), [6, 6, 6]);
        assert_eq!(pmx.faces, [0, 1, 2, 2, 3, 0, 0, 4, 5, 2, 1, 0, 0, 1, 2, 2, 3, 0]);
        let v = &pmx.vertices[0];
        assert_eq!((v.position, v.uv, v.normal), ([1.0, 2.0, 3.0], [0.25, 0.75], [0.0, 0.0, 1.0]));
        assert_eq!(pmx.vertices[4].position, [0.0; 3]);
        let m = &pmx.materials[0];
        assert_eq!((m.name.as_str(), m.diffuse, m.texture, pmx.textures[0].as_str()), ("", [1.0, 0.5, 0.0, 0.25], 0, "tex\\a.png"));
        // Без библиотеки материалов не читается ничего.
        assert!(read(Pmx::default(), "v 1 2 3\nusemtl красный\nf 1 1 1", library).vertices.is_empty());
    }

    #[test]
    fn a_written_model_reads_back_the_same() {
        let text = "mtllib a.mtl\nv 1 2 3\nv 4 5 6\nv 7 8 9\nvt 0.25 0.75\nvn 0 0 1\nusemtl красный\nf 1/1/1 2/1/1 3/1/1";
        let mut pmx = read(Pmx::default(), text, library);
        pmx.info.name = "モデル".into();
        let [obj, mtl] = write(&pmx, "a.mtl").unwrap().map(|bytes| decode_sjis(&bytes));
        assert!(
            obj.starts_with("# モデル\r\n\r\nmtllib a.mtl\r\n\r\nv 1 2 3\r\n")
                && obj.ends_with("g obj1\r\nusemtl m0\r\nf 1/1/1 2/2/2 3/3/3\r\n")
        );
        assert!(mtl.contains("map_Kd tex\\a.png\r\n") && mtl.ends_with("d 0.25\r\n\r\n"));
        let back = read(Pmx::default(), &obj, |_| Some(mtl.clone()));
        assert_eq!((&back.vertices, &back.materials, &back.faces), (&pmx.vertices, &pmx.materials, &pmx.faces));
        assert!(write(&Pmx::default(), "a.mtl").is_none());
    }
}
