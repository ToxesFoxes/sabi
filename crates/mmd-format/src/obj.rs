//! Wavefront OBJ с библиотекой материалов MTL.
//!
//! OBJ правосторонний, PMX левосторонний: по Z модель отражается, а обход
//! граней разворачивается. Развёртка в OBJ считается снизу вверх.

use std::fmt::Write;
use std::path::Path;

use crate::mesh::{Corner, MeshFile, MeshMaterial, fan, identifiers};
use crate::pmx::*;

/// Номер из OBJ: с единицы, отрицательный — от конца списка.
fn index(text: &str, count: usize) -> Option<usize> {
    let number: i64 = text.parse().ok()?;
    let index = if number > 0 { number - 1 } else { count as i64 + number };
    usize::try_from(index).ok().filter(|i| *i < count)
}

fn floats<const N: usize>(rest: &str, default: f32) -> [f32; N] {
    let mut parts = rest.split_whitespace();
    std::array::from_fn(|_| parts.next().and_then(|p| p.parse().ok()).filter(|v: &f32| v.is_finite()).unwrap_or(default))
}

/// Имя файла из строки карты: ключи вида `-s 1 1 1` стоят перед ним.
fn map_path(rest: &str) -> String {
    let mut words = rest.split_whitespace().peekable();
    if !rest.trim_start().starts_with('-') {
        return rest.trim().replace('/', "\\");
    }
    let mut last = Vec::new();
    while let Some(word) = words.next() {
        if word.starts_with('-') {
            while words.peek().is_some_and(|w| w.parse::<f32>().is_ok() || matches!(*w, "on" | "off")) {
                words.next();
            }
        } else {
            last.push(word);
        }
    }
    last.join(" ").replace('/', "\\")
}

fn read_mtl(text: &str) -> Vec<MeshMaterial> {
    let mut out: Vec<MeshMaterial> = Vec::new();
    for line in text.lines().map(str::trim) {
        let (word, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
        if word == "newmtl" {
            out.push(MeshMaterial {
                name: rest.trim().into(),
                diffuse: [0.8, 0.8, 0.8, 1.0],
                ambient: [0.4; 3],
                power: 5.0,
                ..Default::default()
            });
            continue;
        }
        let Some(m) = out.last_mut() else { continue };
        match word.to_ascii_lowercase().as_str() {
            "kd" => m.diffuse[..3].copy_from_slice(&floats::<3>(rest, 0.0)),
            "ka" => m.ambient = floats(rest, 0.0),
            "ks" => m.specular = floats(rest, 0.0),
            "ns" => m.power = floats::<1>(rest, 5.0)[0],
            "d" => m.diffuse[3] = floats::<1>(rest, 1.0)[0],
            "tr" => m.diffuse[3] = 1.0 - floats::<1>(rest, 0.0)[0],
            "map_kd" => m.texture = map_path(rest),
            "refl" => m.sphere = map_path(rest),
            _ => {}
        }
    }
    out
}

/// Разобрать OBJ. `library` по имени файла MTL возвращает его текст.
pub fn read(text: &str, name: &str, library: impl Fn(&str) -> Option<String>) -> Result<(Pmx, Vec<String>), String> {
    let mut mesh = MeshFile { name: name.to_owned(), ..MeshFile::default() };
    let mut notes = Vec::new();
    let mut material: Option<usize> = None;
    let (mut broken, mut lines) = (0usize, 0usize);
    // Длинная строка OBJ переносится обратной косой чертой.
    let text = text.replace("\\\r\n", " ").replace("\\\n", " ");
    for line in text.lines().map(str::trim) {
        let (word, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
        match word {
            "v" => {
                let [x, y, z] = floats(rest, 0.0);
                mesh.positions.push([x, y, -z]);
            }
            "vt" => {
                let [u, v] = floats(rest, 0.0);
                mesh.uvs.push([u, 1.0 - v]);
            }
            "vn" => {
                let [x, y, z] = floats(rest, 0.0);
                mesh.normals.push([x, y, -z]);
            }
            "mtllib" => match library(rest.trim()) {
                Some(text) => mesh.materials.extend(read_mtl(&text)),
                None => notes.push(format!("библиотека материалов «{}» не найдена", rest.trim())),
            },
            "usemtl" => {
                let wanted = rest.trim();
                material = Some(mesh.materials.iter().position(|m| m.name == wanted).unwrap_or_else(|| {
                    mesh.materials.push(MeshMaterial {
                        name: wanted.into(),
                        diffuse: [0.8, 0.8, 0.8, 1.0],
                        ambient: [0.4; 3],
                        ..Default::default()
                    });
                    mesh.materials.len() - 1
                }));
            }
            "f" => {
                let corners: Option<Vec<Corner>> = rest
                    .split_whitespace()
                    .map(|corner| {
                        let mut parts = corner.split('/');
                        let position = index(parts.next()?, mesh.positions.len())?;
                        let uv = parts.next().and_then(|t| index(t, mesh.uvs.len()));
                        Some((position, uv, parts.next().and_then(|t| index(t, mesh.normals.len()))))
                    })
                    .collect();
                match corners.filter(|c| c.len() >= 3) {
                    // Модель отражена, поэтому обход грани разворачивается.
                    Some(mut corners) => {
                        corners.reverse();
                        mesh.triangles.extend(fan(&corners).map(|t| (t, material.unwrap_or(0))));
                    }
                    None => broken += 1,
                }
            }
            "l" | "p" | "curv" | "surf" => lines += 1,
            _ => {}
        }
    }
    if mesh.positions.is_empty() {
        return Err("в файле OBJ нет вершин".to_owned());
    }
    if broken > 0 {
        notes.push(format!("граней с неверными номерами вершин пропущено: {broken}"));
    }
    if lines > 0 {
        notes.push(format!("линий, точек и кривых пропущено: {lines}"));
    }
    Ok((mesh.into_pmx(), notes))
}

/// Прочитать OBJ с диска вместе с библиотекой материалов рядом с ним.
pub fn load(path: &Path) -> Result<(Pmx, Vec<String>), String> {
    let text = |path: &Path| std::fs::read(path).ok().map(|bytes| crate::text::decode_any(&bytes));
    let source = text(path).ok_or("не удалось прочитать файл OBJ")?;
    let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    read(&source, &name, |library| text(&path.with_file_name(library)))
}

/// Записать сетку модели в OBJ и MTL. `library` — имя файла MTL.
pub fn write(pmx: &Pmx, library: &str) -> (String, String) {
    let names = identifiers(pmx);
    let mut obj = format!("# Sabi\nmtllib {library}\n");
    for v in &pmx.vertices {
        let _ = writeln!(obj, "v {} {} {}", v.position[0], v.position[1], -v.position[2]);
    }
    for v in &pmx.vertices {
        let _ = writeln!(obj, "vt {} {}", v.uv[0], 1.0 - v.uv[1]);
    }
    for v in &pmx.vertices {
        let _ = writeln!(obj, "vn {} {} {}", v.normal[0], v.normal[1], -v.normal[2]);
    }
    let mut mtl = "# Sabi\n".to_owned();
    let texture = |i: i32| usize::try_from(i).ok().and_then(|i| pmx.textures.get(i));
    let mut start = 0;
    for (m, name) in pmx.materials.iter().zip(&names) {
        let end = (start + m.index_count.max(0) as usize).min(pmx.faces.len());
        let _ = writeln!(obj, "g {name}\nusemtl {name}");
        for f in pmx.faces[start..end].as_chunks::<3>().0 {
            let [a, b, c] = [f[2] + 1, f[1] + 1, f[0] + 1];
            let _ = writeln!(obj, "f {a}/{a}/{a} {b}/{b}/{b} {c}/{c}/{c}");
        }
        start = end;
        let (d, a, s) = (m.diffuse, m.ambient, m.specular);
        let _ = writeln!(mtl, "newmtl {name}\nKd {} {} {}\nKa {} {} {}\nKs {} {} {}", d[0], d[1], d[2], a[0], a[1], a[2], s[0], s[1], s[2]);
        let _ = writeln!(mtl, "Ns {}\nd {}", m.specular_power, d[3]);
        if let Some(path) = texture(m.texture) {
            let _ = writeln!(mtl, "map_Kd {}", path.replace('\\', "/"));
        }
        mtl.push('\n');
    }
    (obj, mtl)
}
