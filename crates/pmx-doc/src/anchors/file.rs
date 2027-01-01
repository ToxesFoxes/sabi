//! Файл `.psk`: анкеры, а по желанию кости, их морфы, тела и привязки. Тот же XML, что писал PMX Editor.

use std::fmt::Write;

use mmd_format::pmx::{MorphOffsets, Pmx};

use super::{Anchor, Guide, Mode, Shape};
use crate::csv;
use crate::ops::List;

/// Содержимое файла.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Skeleton {
    pub anchors: Vec<Anchor>,
    /// Строки костей, морфов костей, тел и привязок.
    pub bones: Vec<String>,
    pub morphs: Vec<String>,
    pub bodies: Vec<String>,
    pub joints: Vec<String>,
    /// Имена, на которые анкеры ссылаются.
    links: Vec<Links>,
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Links {
    parent: String,
    mirror: String,
    bone: String,
    materials: Vec<String>,
    except_materials: Vec<String>,
}

/// Что загрузить и какие списки перед этим очистить: кости, морфы костей, тела, привязки, анкеры.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Choice {
    pub load: [bool; 5],
    pub clear: [bool; 5],
}

impl Choice {
    pub const ANCHORS: Self = Self { load: [false, false, false, false, true], clear: [false, false, false, false, true] };
}

fn escaped(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// Записать анкеры, а с `all` — и остальной скелет.
pub fn write(pmx: &Pmx, anchors: &[Anchor], all: bool) -> String {
    let mut out = String::from(
        "<?xml version=\"1.0\"?>\r\n<SkeletonData xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xmlns:xsd=\"http://www.w3.org/2001/XMLSchema\">\r\n",
    );
    let name = |list: Option<&String>| list.map(String::as_str).unwrap_or_default().to_owned();
    if !anchors.is_empty() {
        out += "  <Anchor>\r\n";
        for a in anchors {
            out += "    <AnchorData>\r\n";
            let mut row = |tag: &str, value: String| {
                let _ = write!(out, "      <{tag}>{}</{tag}>\r\n", escaped(&value));
            };
            let bone = usize::try_from(a.bone).ok().and_then(|b| pmx.bones.get(b)).map(|b| &b.name);
            row("Name", a.name.clone());
            row("ParentAnchor", name(a.parent.and_then(|n| anchors.get(n)).map(|a| &a.name)));
            row("Shape", (Shape::ALL.iter().position(|s| *s == a.shape).unwrap_or(0) + 1).to_string());
            row("Bone", name(bone));
            row("EnableWeight", a.weighs.to_string());
            row("WeightMode", Mode::ALL.iter().position(|m| *m == a.mode).unwrap_or(0).to_string());
            row("IsMirror", a.reflected.to_string());
            row("MirrorAnchor", name(a.mirror.and_then(|n| anchors.get(n)).map(|a| &a.name)));
            row("GuideType", Guide::ALL.iter().position(|g| *g == a.guide).unwrap_or(0).to_string());
            row("Visible", a.visible.to_string());
            row("MaskVertex", numbers(&a.vertices));
            row("ExceptVertex", numbers(&a.except_vertices));
            out += "      <Position>\r\n";
            for [x, y, z] in &a.points {
                let _ = write!(
                    out,
                    "        <Vector3>\r\n          <X>{x}</X>\r\n          <Y>{y}</Y>\r\n          <Z>{z}</Z>\r\n        </Vector3>\r\n"
                );
            }
            let [r, g, b] = a.color;
            let _ = write!(
                out,
                "      </Position>\r\n      <Color>\r\n        <Red>{r}</Red>\r\n        <Green>{g}</Green>\r\n        <Blue>{b}</Blue>\r\n        <Alpha>1</Alpha>\r\n      </Color>\r\n"
            );
            for (tag, list) in [("MaskMaterials", &a.materials), ("ExceptMaterials", &a.except_materials)] {
                let names: Vec<String> = list.iter().filter_map(|m| pmx.materials.get(*m)).map(|m| m.name.clone()).collect();
                strings(&mut out, "      ", tag, &names, true);
            }
            out += "    </AnchorData>\r\n";
        }
        out += "  </Anchor>\r\n";
    }
    if all {
        let every = |list: List| body_rows(&csv::rows(pmx, list, &(0..list.len(pmx)).collect::<Vec<_>>()));
        let of_bones: Vec<usize> = (0..pmx.morphs.len()).filter(|m| matches!(pmx.morphs[*m].offsets, MorphOffsets::Bone(_))).collect();
        strings(&mut out, "  ", "BoneText", &every(List::Bones), false);
        strings(&mut out, "  ", "BoneMorphText", &body_rows(&csv::rows(pmx, List::Morphs, &of_bones)), false);
        strings(&mut out, "  ", "BodyText", &every(List::Bodies), false);
        strings(&mut out, "  ", "JointText", &every(List::Joints), false);
    }
    let _ = write!(out, "  <Version>1</Version>\r\n  <PmxVersion>{}</PmxVersion>\r\n</SkeletonData>", pmx.header.version);
    out
}

/// Строки без заголовков списков.
fn body_rows(text: &str) -> Vec<String> {
    text.lines().filter(|l| !l.is_empty() && !l.starts_with(';')).map(str::to_owned).collect()
}

fn numbers(list: &[usize]) -> String {
    list.iter().map(usize::to_string).collect::<Vec<_>>().join(",")
}

fn strings(out: &mut String, pad: &str, tag: &str, list: &[String], even_empty: bool) {
    if list.is_empty() {
        if even_empty {
            let _ = write!(out, "{pad}<{tag} />\r\n");
        }
        return;
    }
    let _ = write!(out, "{pad}<{tag}>\r\n");
    for text in list {
        let _ = write!(out, "{pad}  <string>{}</string>\r\n", escaped(text));
    }
    let _ = write!(out, "{pad}</{tag}>\r\n");
}

/// Узел XML: имя, вложенные узлы и текст.
struct Node<'a> {
    name: &'a str,
    inner: Vec<Node<'a>>,
    text: String,
}

impl<'a> Node<'a> {
    fn find(&self, name: &str) -> Option<&Node<'a>> {
        self.inner.iter().find(|n| n.name == name)
    }

    fn text(&self, name: &str) -> &str {
        self.find(name).map_or("", |n| n.text.as_str())
    }

    fn number(&self, name: &str) -> f32 {
        self.text(name).trim().parse().ok().filter(|v: &f32| v.is_finite()).unwrap_or(0.0)
    }

    fn strings(&self, name: &str) -> Vec<String> {
        self.find(name).map_or(Vec::new(), |n| n.inner.iter().map(|s| s.text.clone()).collect())
    }
}

/// Разобрать простой XML: без атрибутов, которые что-то значат. `None` — это не он.
fn parse(text: &str) -> Option<Node<'_>> {
    let mut open: Vec<Node> = vec![Node { name: "", inner: Vec::new(), text: String::new() }];
    let mut rest = text;
    while let Some(start) = rest.find('<') {
        let end = start + rest[start..].find('>')?;
        let tag = &rest[start + 1..end];
        open.last_mut()?.text += &rest[..start];
        rest = &rest[end + 1..];
        if tag.starts_with(['?', '!']) {
            continue;
        }
        if let Some(name) = tag.strip_prefix('/') {
            let mut node = open.pop().filter(|n| n.name == name.trim())?;
            node.text = plain(&node.text);
            open.last_mut()?.inner.push(node);
            continue;
        }
        let name = tag.split(|c: char| c.is_whitespace() || c == '/').next()?;
        let node = Node { name, inner: Vec::new(), text: String::new() };
        if tag.ends_with('/') { open.last_mut()?.inner.push(node) } else { open.push(node) }
    }
    let mut root = open.pop().filter(|_| open.is_empty())?;
    root.inner.pop()
}

fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out += &rest[..at];
        rest = &rest[at + 1..];
        let Some(end) = rest.find(';') else {
            out.push('&');
            continue;
        };
        let code = &rest[..end];
        let number = code.strip_prefix("#x").map(|n| u32::from_str_radix(n, 16)).or(code.strip_prefix('#').map(str::parse));
        match code {
            "amp" => out.push('&'),
            "lt" => out.push('<'),
            "gt" => out.push('>'),
            "quot" => out.push('"'),
            "apos" => out.push('\''),
            _ => out.extend(number.and_then(Result::ok).and_then(char::from_u32)),
        }
        rest = &rest[end + 1..];
    }
    out + rest
}

/// Прочитать файл. `None` — это не скелет.
pub fn read(text: &str) -> Option<Skeleton> {
    let root = parse(text.trim_start_matches('\u{feff}')).filter(|r| r.name == "SkeletonData")?;
    let mut out = Skeleton {
        bones: root.strings("BoneText"),
        morphs: root.strings("BoneMorphText"),
        bodies: root.strings("BodyText"),
        joints: root.strings("JointText"),
        ..Skeleton::default()
    };
    for node in root.find("Anchor").map_or(&[][..], |n| &n.inner) {
        let Some(shape) = Shape::ALL.get((node.number("Shape") as usize).wrapping_sub(1)).copied() else { continue };
        let points = node.find("Position").map_or(&[][..], |n| &n.inner);
        let points: Vec<[f32; 3]> = points.iter().map(|p| ["X", "Y", "Z"].map(|axis| p.number(axis))).collect();
        if points.len() != shape.point_count() {
            continue;
        }
        let list = |name: &str| node.text(name).split(',').filter_map(|n| n.trim().parse().ok()).collect();
        let flag = |name: &str, usual: bool| node.find(name).map_or(usual, |n| n.text.trim() == "true");
        out.anchors.push(Anchor {
            name: node.text("Name").to_owned(),
            color: ["Red", "Green", "Blue"].map(|c| node.find("Color").map_or(0.5, |n| n.number(c)).clamp(0.0, 1.0)),
            reflected: flag("IsMirror", false),
            visible: flag("Visible", true),
            weighs: flag("EnableWeight", true),
            mode: Mode::ALL.get(node.number("WeightMode") as usize).copied().unwrap_or(Mode::Bdef2),
            guide: Guide::ALL.get(node.number("GuideType") as usize).copied().unwrap_or(Guide::Axis),
            vertices: list("MaskVertex"),
            except_vertices: list("ExceptVertex"),
            ..Anchor::new(shape, points)
        });
        out.links.push(Links {
            parent: node.text("ParentAnchor").to_owned(),
            mirror: node.text("MirrorAnchor").to_owned(),
            bone: node.text("Bone").to_owned(),
            materials: node.strings("MaskMaterials"),
            except_materials: node.strings("ExceptMaterials"),
        });
    }
    Some(out)
}

impl Skeleton {
    /// Есть ли в файле кости, морфы костей, тела, привязки и анкеры.
    pub fn has(&self) -> [bool; 5] {
        let rows = [&self.bones, &self.morphs, &self.bodies, &self.joints].map(|list| !list.is_empty());
        [rows[0], rows[1], rows[2], rows[3], !self.anchors.is_empty()]
    }

    /// Перенести выбранное в модель и список анкеров. С `classic` строки читаются, как в PMX Editor: неполные
    /// пропускаются, а оси костей выравниваются.
    pub fn put(&self, pmx: &mut Pmx, list: &mut Vec<Anchor>, choice: Choice, classic: bool) {
        let has = self.has();
        let wanted = |n: usize| choice.load[n] && has[n];
        for (n, (rows, kind)) in
            [(&self.bones, List::Bones), (&self.morphs, List::Morphs), (&self.bodies, List::Bodies), (&self.joints, List::Joints)]
                .into_iter()
                .enumerate()
        {
            if !wanted(n) {
                continue;
            }
            if choice.clear[n] {
                match kind {
                    List::Bones => pmx.bones.clear(),
                    List::Bodies => pmx.rigid_bodies.clear(),
                    List::Joints => pmx.joints.clear(),
                    _ => {}
                }
            }
            let text = rows.join("\n");
            if classic {
                csv::paste_skeleton(pmx, &text, kind);
            } else {
                csv::paste(pmx, &text, Some(kind));
            }
        }
        if wanted(4) {
            if choice.clear[4] {
                list.clear();
            }
            self.put_anchors(pmx, list);
        }
    }

    fn put_anchors(&self, pmx: &Pmx, list: &mut Vec<Anchor>) {
        let first = list.len();
        let own = |name: &str| self.anchors.iter().position(|a| !name.is_empty() && a.name == name).map(|n| n + first);
        for (anchor, links) in self.anchors.iter().zip(&self.links) {
            let materials = |names: &[String]| names.iter().filter_map(|n| pmx.materials.iter().position(|m| m.name == *n)).collect();
            let mut anchor = anchor.clone();
            anchor.bone = pmx.bones.iter().position(|b| b.name == links.bone).map_or(-1, |b| b as i32);
            (anchor.materials, anchor.except_materials) = (materials(&links.materials), materials(&links.except_materials));
            (anchor.parent, anchor.mirror) = (own(&links.parent), own(&links.mirror));
            anchor.reflected &= anchor.mirror.is_some();
            for set in [&mut anchor.vertices, &mut anchor.except_vertices] {
                set.retain(|v| *v < pmx.vertices.len());
            }
            list.push(anchor);
        }
    }
}
