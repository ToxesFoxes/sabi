//! Формат DirectX X: в нём хранят аксессуары MMD. Читаются текстовый,
//! двоичный и сжатый варианты; пишется текстовый. Аксессуары в MMD в десять
//! раз мельче моделей, поэтому при чтении и записи задаётся масштаб.

use std::collections::HashMap;
use std::fmt::Write;

use miniz_oxide::inflate::core::{DecompressorOxide, decompress, inflate_flags};

use crate::mesh::{Corner, MeshFile, MeshMaterial, fan, identifiers};
use crate::pmx::*;
use crate::text::{decode_any, decode_sjis};

/// Во сколько раз аксессуар увеличивается, становясь моделью.
pub const ACCESSORY_SCALE: f32 = 10.0;

#[derive(Clone, Debug, PartialEq)]
enum Token {
    Name(String),
    Text(String),
    Number(f64),
    Open,
    Close,
}

/// Объект файла X: вид, имя, числа и строки подряд, вложенные объекты и ссылки.
#[derive(Clone, Debug, Default)]
struct Node {
    kind: String,
    name: String,
    numbers: Vec<f64>,
    texts: Vec<String>,
    children: Vec<Node>,
    links: Vec<String>,
}

/// Слова самого текстового формата. Материал с таким именем (в любом регистре) Direct3D не разбирает. Перебраны
/// запуском PMX Editor; имена шаблонов (`Mesh`, `Material`…) и прочие виды чисел (`BYTE`, `INT`…) он принимает.
const RESERVED: [&str; 16] = [
    "word",
    "dword",
    "float",
    "double",
    "char",
    "uchar",
    "sword",
    "sdword",
    "string",
    "unicode",
    "cstring",
    "ulonglong",
    "template",
    "array",
    "binary",
    "binary_resource",
];

/// Прочтёт ли Direct3D имя: латиница, цифры и `_`, цифра не впереди, не слово формата.
fn readable(name: &str) -> bool {
    !name.starts_with(|c: char| c.is_ascii_digit())
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        && !RESERVED.iter().any(|word| word.eq_ignore_ascii_case(name))
}

pub fn is_x(data: &[u8]) -> bool {
    data.starts_with(b"xof ")
}

fn text_tokens(data: &[u8]) -> Vec<Token> {
    let text = decode_any(data);
    let mut out = Vec::new();
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '{' => out.push(Token::Open),
            '}' => out.push(Token::Close),
            '"' => {
                let inside: String = chars.by_ref().take_while(|c| *c != '"').collect();
                out.push(Token::Text(inside.replace("\\\\", "\\")));
            }
            '#' => chars.by_ref().take_while(|c| *c != '\n').for_each(drop),
            '/' if chars.peek() == Some(&'/') => chars.by_ref().take_while(|c| *c != '\n').for_each(drop),
            // Обозначение шаблона `<…>` на разбор не влияет.
            '<' => chars.by_ref().take_while(|c| *c != '>').for_each(drop),
            c if c.is_whitespace() || matches!(c, ';' | ',' | '[' | ']') => {}
            first => {
                let mut word = String::from(first);
                while let Some(c) = chars.peek().copied().filter(|c| !c.is_whitespace() && !";,{}\"[]<>".contains(*c)) {
                    word.push(c);
                    chars.next();
                }
                out.push(match word.parse::<f64>() {
                    Ok(number) if first.is_ascii_digit() || matches!(first, '-' | '+' | '.') => Token::Number(number),
                    _ => Token::Name(word),
                });
            }
        }
    }
    out
}

fn binary_tokens(data: &[u8], wide: bool) -> Result<Vec<Token>, String> {
    let mut at = 0usize;
    let mut take = |n: usize| -> Result<&[u8], String> {
        let part = data.get(at..at.saturating_add(n)).ok_or("двоичный файл X обрывается")?;
        at += n;
        Ok(part)
    };
    let mut out = Vec::new();
    let u32_of = |b: &[u8]| u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
    while let Ok(code) = take(2) {
        match u16::from_le_bytes([code[0], code[1]]) {
            1 => {
                let n = u32_of(take(4)?) as usize;
                out.push(Token::Name(decode_sjis(take(n)?)));
            }
            2 => {
                let n = u32_of(take(4)?) as usize;
                out.push(Token::Text(decode_sjis(take(n)?)));
                take(2)?;
            }
            3 => out.push(Token::Number(f64::from(u32_of(take(4)?)))),
            5 => drop(take(16)?),
            6 => {
                let n = u32_of(take(4)?) as usize;
                out.extend(take(n.saturating_mul(4))?.as_chunks::<4>().0.iter().map(|b| Token::Number(f64::from(u32::from_le_bytes(*b)))));
            }
            7 => {
                let n = u32_of(take(4)?) as usize;
                let part = take(n.saturating_mul(if wide { 8 } else { 4 }))?;
                if wide {
                    out.extend(part.as_chunks::<8>().0.iter().map(|b| Token::Number(f64::from_le_bytes(*b))));
                } else {
                    out.extend(part.as_chunks::<4>().0.iter().map(|b| Token::Number(f64::from(f32::from_le_bytes(*b)))));
                }
            }
            10 => out.push(Token::Open),
            11 => out.push(Token::Close),
            31 => out.push(Token::Name("template".into())),
            _ => {}
        }
    }
    Ok(out)
}

/// Распаковать MSZIP: блоки deflate, каждый помнит предыдущие 32 КБ.
fn unzip(data: &[u8]) -> Result<Vec<u8>, String> {
    let total = data.get(..4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize).ok_or("сжатый файл X обрывается")?;
    if total > 1 << 30 {
        return Err("сжатый файл X повреждён".to_owned());
    }
    let mut out = vec![0u8; total];
    // Первые 16 байт заголовка входят в распакованный размер.
    let (mut at, mut done) = (4usize, 16usize);
    while at + 6 <= data.len() && done < total {
        let packed = u16::from_le_bytes([data[at + 2], data[at + 3]]) as usize;
        let block = data.get(at + 6..at + 4 + packed).filter(|_| &data[at + 4..at + 6] == b"CK").ok_or("сжатый файл X повреждён")?;
        let flags = inflate_flags::TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF;
        let (_, _, wrote) = decompress(&mut DecompressorOxide::new(), block, &mut out, done, flags);
        if wrote == 0 {
            return Err("сжатый файл X не распаковывается".to_owned());
        }
        done += wrote;
        at += 4 + packed;
    }
    Ok(out.split_off(16.min(total)))
}

fn parse(tokens: Vec<Token>) -> Vec<Node> {
    fn body(tokens: &mut std::iter::Peekable<std::vec::IntoIter<Token>>, node: &mut Node, depth: usize) {
        let mut names: Vec<String> = Vec::new();
        while let Some(token) = tokens.next() {
            match token {
                Token::Close => break,
                Token::Number(number) => node.numbers.push(number),
                Token::Text(text) => node.texts.push(text),
                Token::Name(name) => names.push(name),
                Token::Open => {
                    let mut child = Node::default();
                    let mut head = names.drain(..);
                    child.kind = head.next().unwrap_or_default();
                    child.name = head.next().unwrap_or_default();
                    drop(head);
                    if child.kind.is_empty() {
                        // `{ Имя }` — ссылка на объект, описанный раньше.
                        while let Some(token) = tokens.next().filter(|t| *t != Token::Close) {
                            if let Token::Name(name) = token {
                                node.links.push(name);
                            }
                        }
                        continue;
                    }
                    if depth < 200 {
                        body(tokens, &mut child, depth + 1);
                    }
                    if child.kind != "template" {
                        node.children.push(child);
                    }
                }
            }
        }
    }
    let mut root = Node::default();
    body(&mut tokens.into_iter().peekable(), &mut root, 0);
    root.children
}

type Matrix = [f64; 16];
const IDENTITY: Matrix = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];

/// Произведение матриц в записи DirectX (точка — строка слева).
fn multiply(a: &Matrix, b: &Matrix) -> Matrix {
    std::array::from_fn(|i| (0..4).map(|k| a[i / 4 * 4 + k] * b[k * 4 + i % 4]).sum())
}

fn transform(m: &Matrix, p: [f64; 3], w: f64) -> [f64; 3] {
    std::array::from_fn(|k| p[0] * m[k] + p[1] * m[4 + k] + p[2] * m[8 + k] + w * m[12 + k])
}

struct Reader<'a> {
    mesh: MeshFile,
    scale: f64,
    shared: HashMap<&'a str, &'a Node>,
    notes: Vec<String>,
}

impl<'a> Reader<'a> {
    fn material(&mut self, node: &Node) -> usize {
        let n = |i: usize, default: f64| node.numbers.get(i).copied().unwrap_or(default) as f32;
        let file = node.children.iter().find(|c| c.kind.eq_ignore_ascii_case("TextureFilename")).and_then(|c| c.texts.first());
        // Как в PMD: «текстура*сфера».
        let (mut texture, mut sphere) = (String::new(), String::new());
        let file = file.map_or("", String::as_str);
        for part in file.split('*').filter(|p| !p.is_empty()) {
            let lower = part.to_lowercase();
            if lower.ends_with(".sph") || lower.ends_with(".spa") { sphere = part.to_owned() } else { texture = part.to_owned() }
        }
        let number = self.mesh.materials.len() + 1;
        self.mesh.materials.push(MeshMaterial {
            name: if node.name.is_empty() { format!("Материал {number}") } else { node.name.clone() },
            diffuse: [n(0, 0.8), n(1, 0.8), n(2, 0.8), n(3, 1.0)],
            power: n(4, 5.0),
            specular: [n(5, 0.0), n(6, 0.0), n(7, 0.0)],
            // Собственное свечение аксессуара в MMD работает как цвет окружения.
            ambient: [n(8, 0.0), n(9, 0.0), n(10, 0.0)],
            texture,
            sphere,
            // MMD ищет имя по всей строке, вместе с папкой, и только если в ней нет сферы.
            screen: file.contains("screen.bmp") && !file.contains('*'),
        });
        self.mesh.materials.len() - 1
    }

    fn read_mesh(&mut self, node: &'a Node, matrix: &Matrix) -> Result<(), String> {
        let broken = || "сетка в файле X обрывается".to_owned();
        let n = &node.numbers;
        let count = *n.first().ok_or_else(broken)? as usize;
        let points = n.get(1..).and_then(|n| n.get(..count.saturating_mul(3))).ok_or_else(broken)?;
        let (base, uv_base, normal_base) = (self.mesh.positions.len(), self.mesh.uvs.len(), self.mesh.normals.len());
        for p in points.as_chunks::<3>().0 {
            self.mesh.positions.push(transform(matrix, *p, 1.0).map(|v| (v * self.scale) as f32));
        }
        let polygons = |n: &[f64], from: usize| -> Option<Vec<Vec<usize>>> {
            let faces = *n.get(from)? as usize;
            let (mut at, mut out) = (from + 1, Vec::new());
            for _ in 0..faces {
                let corners = *n.get(at)? as usize;
                out.push(n.get(at + 1..)?.get(..corners)?.iter().map(|v| *v as usize).collect());
                at += 1 + corners;
            }
            Some(out)
        };
        let faces = polygons(n, 1 + count * 3).ok_or_else(broken)?;
        let child = |kind: &str| node.children.iter().find(|c| c.kind.eq_ignore_ascii_case(kind));

        let mut face_normals = None;
        if let Some(normals) = child("MeshNormals") {
            let total = normals.numbers.first().map_or(0, |v| *v as usize);
            if let Some(list) = normals.numbers.get(1..1 + total * 3) {
                self.mesh.normals.extend(list.as_chunks::<3>().0.iter().map(|v| transform(matrix, *v, 0.0).map(|v| v as f32)));
                face_normals = polygons(&normals.numbers, 1 + total * 3).filter(|f| f.len() == faces.len());
            }
        }
        let normal_count = self.mesh.normals.len() - normal_base;
        let mut has_uv = false;
        if let Some(coords) = child("MeshTextureCoords") {
            let total = coords.numbers.first().map_or(0, |v| *v as usize);
            if let Some(list) = coords.numbers.get(1..1 + total * 2).filter(|_| total == count) {
                self.mesh.uvs.extend(list.as_chunks::<2>().0.iter().map(|v| v.map(|v| v as f32)));
                has_uv = true;
            }
        }
        self.mesh.position_uvs.extend((0..points.len() / 3).map(|v| has_uv.then_some(uv_base + v)));
        let mut material_of: Vec<usize> = Vec::new();
        if let Some(list) = child("MeshMaterialList") {
            let indices: Vec<usize> = list.numbers.iter().skip(2).map(|v| *v as usize).collect();
            let shared: Vec<&'a Node> = list.links.iter().filter_map(|l| self.shared.get(l.as_str()).copied()).collect();
            let own: Vec<usize> = list
                .children
                .iter()
                .filter(|c| c.kind.eq_ignore_ascii_case("Material"))
                .chain(shared)
                .map(|material| self.material(material))
                .collect();
            if !own.is_empty() {
                // Если номеров меньше, чем граней, последний действует до конца.
                let pick = |face: usize| indices.get(face).or(indices.last()).copied().unwrap_or(0).min(own.len() - 1);
                material_of = (0..faces.len()).map(|face| own[pick(face)]).collect();
            }
        }
        if material_of.is_empty() {
            let plain = self.material(&Node::default());
            material_of = vec![plain; faces.len()];
        }
        let mut skipped = 0;
        for (number, face) in faces.iter().enumerate() {
            if face.len() < 3 || face.iter().any(|v| *v >= count) {
                skipped += 1;
                continue;
            }
            let corners: Vec<Corner> = face
                .iter()
                .enumerate()
                .map(|(k, v)| {
                    let normal =
                        face_normals.as_ref().and_then(|f| f[number].get(k)).filter(|n| **n < normal_count).map(|n| normal_base + n);
                    (base + v, has_uv.then_some(uv_base + v), normal)
                })
                .collect();
            self.mesh.triangles.extend(fan(&corners).map(|t| (t, material_of[number])));
        }
        if skipped > 0 {
            self.notes.push(format!("граней с неверными номерами вершин пропущено: {skipped}"));
        }
        // Кожа: кости находятся по именам кадров.
        for skin in node.children.iter().filter(|c| c.kind.eq_ignore_ascii_case("SkinWeights")) {
            let name = skin.texts.first().map_or("", String::as_str);
            let Some(bone) = self.mesh.bones.iter().position(|b| b.0 == name) else { continue };
            let total = skin.numbers.first().map_or(0, |v| *v as usize);
            let (Some(vertices), Some(weights)) = (skin.numbers.get(1..1 + total), skin.numbers.get(1 + total..1 + total * 2)) else {
                continue;
            };
            self.mesh.weights.resize(self.mesh.positions.len(), Vec::new());
            for (vertex, weight) in vertices.iter().zip(weights) {
                if (*vertex as usize) < count {
                    self.mesh.weights[base + *vertex as usize].push((bone, *weight as f32));
                }
            }
        }
        Ok(())
    }

    fn walk(&mut self, node: &'a Node, matrix: &Matrix, bone: Option<usize>, bones: bool, pass: bool) -> Result<(), String> {
        match node.kind.to_ascii_lowercase().as_str() {
            "frame" => {
                let own = node.children.iter().find(|c| c.kind.eq_ignore_ascii_case("FrameTransformMatrix"));
                let own: Option<Matrix> = own.and_then(|c| c.numbers.get(..16)).and_then(|m| m.try_into().ok());
                let matrix = multiply(&own.unwrap_or(IDENTITY), matrix);
                let mut here = bone;
                if bones && !pass && !node.name.is_empty() {
                    let place = transform(&matrix, [0.0; 3], 1.0).map(|v| (v * self.scale) as f32);
                    self.mesh.bones.push((node.name.clone(), bone, place));
                    here = Some(self.mesh.bones.len() - 1);
                }
                node.children.iter().try_for_each(|child| self.walk(child, &matrix, here, bones, pass))
            }
            "mesh" if pass => self.read_mesh(node, matrix),
            _ => Ok(()),
        }
    }
}

/// Разобрать файл X. Вторым значением возвращаются замечания.
pub fn read(data: &[u8], name: &str, scale: f32) -> Result<(Pmx, Vec<String>), String> {
    let (mut mesh, notes) = read_mesh(data, name, scale)?;
    mesh.file_order = true;
    if mesh.normals.is_empty() {
        smooth(&mut mesh);
    }
    Ok((mesh.into_pmx(), notes))
}

/// Разобрать файл X так, как это делает MMD с аксессуарами. Нормали берутся из файла, только если есть
/// и развёртка; иначе они говорят лишь о том, какие углы граней сглажены вместе, а сами считаются заново.
pub fn read_accessory(data: &[u8], name: &str) -> Result<Pmx, String> {
    Ok(read_with_screens(data, name)?.0)
}

/// То же и номера материалов, на которых MMD показывает экран.
pub fn read_with_screens(data: &[u8], name: &str) -> Result<(Pmx, Vec<usize>), String> {
    let (mut mesh, _) = read_mesh(data, name, ACCESSORY_SCALE)?;
    let screens = mesh.materials.iter().enumerate().filter(|(_, m)| m.screen).map(|(i, _)| i).collect();
    if !mesh.uvs.is_empty() && !mesh.normals.is_empty() {
        return Ok((mesh.into_pmx(), screens));
    }
    smooth(&mut mesh);
    Ok((mesh.into_pmx(), screens))
}

/// Посчитать нормали так, как это делает Direct3D: грань весит столько, каков её угол у вершины.
fn smooth(mesh: &mut MeshFile) {
    let mut numbers: HashMap<(usize, Option<[u32; 3]>), usize> = HashMap::new();
    let mut normals: Vec<[f32; 3]> = Vec::new();
    for (corners, _) in &mut mesh.triangles {
        let points = corners.map(|c| wide(mesh.positions[c.0]));
        for (k, corner) in corners.iter_mut().enumerate() {
            let key = (corner.0, corner.2.map(|n| mesh.normals[n].map(f32::to_bits)));
            let number = *numbers.entry(key).or_insert_with(|| {
                normals.push([0.0; 3]);
                normals.len() - 1
            });
            let (a, b) = (minus(points[(k + 1) % 3], points[k]), minus(points[(k + 2) % 3], points[k]));
            let across = [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
            let length = |v: [f64; 3]| v.iter().map(|v| v * v).sum::<f64>().sqrt();
            let (sine, cosine) = (length(across), a.iter().zip(b).map(|(a, b)| a * b).sum::<f64>());
            if sine > 0.0 {
                // Грань весит столько, каков её угол у этой вершины.
                let weight = sine.atan2(cosine) / sine;
                normals[number].iter_mut().zip(across).for_each(|(n, v)| *n += (v * weight) as f32);
            }
            corner.2 = Some(number);
        }
    }
    mesh.normals = normals;
}

fn wide(v: [f32; 3]) -> [f64; 3] {
    v.map(f64::from)
}

fn minus(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|k| a[k] - b[k])
}

fn read_mesh(data: &[u8], name: &str, scale: f32) -> Result<(MeshFile, Vec<String>), String> {
    if !is_x(data) || data.len() < 16 {
        return Err("это не файл X: он начинается не с «xof»".to_owned());
    }
    let wide = &data[12..16] == b"0064";
    let tokens = match &data[8..12] {
        b"txt " => text_tokens(&data[16..]),
        b"bin " => binary_tokens(&data[16..], wide)?,
        b"tzip" => text_tokens(&unzip(&data[16..])?),
        b"bzip" => binary_tokens(&unzip(&data[16..])?, wide)?,
        _ => return Err("неизвестная разновидность файла X".to_owned()),
    };
    let nodes = parse(tokens);
    fn find<'a>(nodes: &'a [Node], shared: &mut HashMap<&'a str, &'a Node>, skinned: &mut bool) {
        for node in nodes {
            if node.kind.eq_ignore_ascii_case("Material") && !node.name.is_empty() {
                shared.insert(node.name.as_str(), node);
            }
            *skinned |= node.kind.eq_ignore_ascii_case("SkinWeights");
            find(&node.children, shared, skinned);
        }
    }
    let (mut shared, mut skinned) = (HashMap::new(), false);
    find(&nodes, &mut shared, &mut skinned);
    let mesh = MeshFile { name: name.to_owned(), ..MeshFile::default() };
    let mut reader = Reader { mesh, scale: f64::from(scale), shared, notes: Vec::new() };
    // Сначала кости, затем сетки: вес ссылается на кадр, который может стоять ниже.
    for pass in [false, true] {
        for node in &nodes {
            reader.walk(node, &IDENTITY, None, skinned, pass)?;
        }
    }
    if reader.mesh.positions.is_empty() {
        return Err("в файле X нет ни одной сетки".to_owned());
    }
    Ok((reader.mesh, reader.notes))
}

/// Записать сетку модели текстовым файлом X в кодировке Shift-JIS.
pub fn write(pmx: &Pmx, scale: f32) -> Vec<u8> {
    let mut out = String::from("xof 0302txt 0064\r\n\r\nMesh {\r\n");
    let _ = write!(out, " {};\r\n", pmx.vertices.len());
    let end = |last: bool| if last { ";" } else { "," };
    let total = pmx.vertices.len();
    for (i, v) in pmx.vertices.iter().enumerate() {
        let p = v.position.map(|c| c * scale);
        let _ = write!(out, " {:.6};{:.6};{:.6};{}\r\n", p[0], p[1], p[2], end(i + 1 == total));
    }
    let owned: usize = pmx.materials.iter().map(|m| m.index_count.max(0) as usize).sum::<usize>().min(pmx.faces.len());
    let faces = pmx.faces[..owned].as_chunks::<3>().0;
    let list = |out: &mut String| {
        let _ = write!(out, " {};\r\n", faces.len());
        for (i, f) in faces.iter().enumerate() {
            let _ = write!(out, " 3;{},{},{};{}\r\n", f[0], f[1], f[2], end(i + 1 == faces.len()));
        }
    };
    list(&mut out);
    let _ = write!(out, " MeshMaterialList {{\r\n {};\r\n {};\r\n", pmx.materials.len(), faces.len());
    let mut face = 0;
    for (i, m) in pmx.materials.iter().enumerate() {
        for _ in 0..m.index_count.max(0) / 3 {
            face += 1;
            if face <= faces.len() {
                let _ = write!(out, " {i}{}\r\n", end(face == faces.len()));
            }
        }
    }
    let texture = |i: i32| usize::try_from(i).ok().and_then(|i| pmx.textures.get(i)).cloned().unwrap_or_default();
    for (i, (m, name)) in pmx.materials.iter().zip(identifiers(pmx)).enumerate() {
        // Из-за одного такого имени весь файл не откроют ни MMD, ни PMX Editor.
        let name = if readable(&name) { name } else { format!("material_{i}") };
        let (d, s, a) = (m.diffuse, m.specular, m.ambient);
        let _ = write!(out, " Material {name} {{\r\n  {:.6};{:.6};{:.6};{:.6};;\r\n  {:.6};\r\n", d[0], d[1], d[2], d[3], m.specular_power);
        let _ = write!(out, "  {:.6};{:.6};{:.6};;\r\n  {:.6};{:.6};{:.6};;\r\n", s[0], s[1], s[2], a[0], a[1], a[2]);
        let files: Vec<String> = [texture(m.texture), texture(m.sphere)].into_iter().filter(|t| !t.is_empty()).collect();
        if !files.is_empty() {
            let _ = write!(out, "  TextureFilename {{ \"{}\"; }}\r\n", files.join("*").replace('\\', "\\\\"));
        }
        out.push_str(" }\r\n");
    }
    out.push_str(" }\r\n MeshNormals {\r\n");
    let _ = write!(out, " {};\r\n", pmx.vertices.len());
    for (i, v) in pmx.vertices.iter().enumerate() {
        let n = v.normal;
        let _ = write!(out, " {:.6};{:.6};{:.6};{}\r\n", n[0], n[1], n[2], end(i + 1 == total));
    }
    list(&mut out);
    let _ = write!(out, " }}\r\n MeshTextureCoords {{\r\n {};\r\n", pmx.vertices.len());
    for (i, v) in pmx.vertices.iter().enumerate() {
        let _ = write!(out, " {:.6};{:.6};{}\r\n", v.uv[0], v.uv[1], end(i + 1 == total));
    }
    out.push_str(" }\r\n}\r\n");
    encoding_rs::SHIFT_JIS.encode(&out).0.into_owned()
}
