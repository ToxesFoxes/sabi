//! CSV-текст оригинального редактора: им модель и строки списков
//! сохраняются в файл и копируются в буфер обмена. Формат повторён точно,
//! чтобы текст переносился между этим редактором и оригиналом в обе стороны.
//!
//! Строка — запись: первое поле называет её вид, дальше идут значения через
//! запятую. Имена и пути стоят в кавычках, ссылки на другие объекты записаны
//! их именами, углы — в градусах. Строки, начинающиеся с «;», — пояснения.
//! Дочерние строки (звенья IK, строки морфа, элементы рамки, грани) привязаны
//! к родителю его именем в первом поле.
//!
//! При вставке объект с именем, которое в модели уже есть, заменяет
//! прежний, а новый встаёт в конец списка.

use std::collections::HashMap;
use std::fmt;

use glam::{EulerRot, Mat3, Quat, Vec3};
use mmd_format::pmx::*;

use crate::Sections;
use crate::ops::List;
use crate::transform::matrix_euler;

// ───────────────────────────── заголовки блоков ─────────────────────────────

const H_HEADER: &str = ";Header,ver,文字エンコード(0:UTF16/1:UTF8),追加UV数";
const H_INFO: &str = ";ModelInfo,モデル名,モデル名(英),コメント,コメント(英)";
const H_VERTEX: &str = ";Vertex,頂点Index,位置_x,位置_y,位置_z,法線_x,法線_y,法線_z,エッジ倍率,UV_u,UV_v,追加UV1_x,追加UV1_y,追加UV1_z,追加UV1_w,追加UV2_x,追加UV2_y,追加UV2_z,追加UV2_w,追加UV3_x,追加UV3_y,追加UV3_z,追加UV3_w,追加UV4_x,追加UV4_y,追加UV4_z,追加UV4_w,ウェイト変形タイプ(0:BDEF1/1:BDEF2/2:BDEF4/3:SDEF/4:QDEF),ウェイト1_ボーン名,ウェイト1_ウェイト値,ウェイト2_ボーン名,ウェイト2_ウェイト値,ウェイト3_ボーン名,ウェイト3_ウェイト値,ウェイト4_ボーン名,ウェイト4_ウェイト値,C_x,C_y,C_z,R0_x,R0_y,R0_z,R1_x,R1_y,R1_z";
const H_FACE: &str = ";Face,親材質名,面Index,頂点Index1,頂点Index2,頂点Index3";
const H_MATERIAL: &str = ";Material,材質名,材質名(英),拡散色_R,拡散色_G,拡散色_B,拡散色_A(非透過度),反射色_R,反射色_G,反射色_B,反射強度,環境色_R,環境色_G,環境色_B,両面描画(0/1),地面影(0/1),セルフ影マップ(0/1),セルフ影(0/1),頂点色(0/1),描画(0:Tri/1:Point/2:Line),エッジ(0/1),エッジサイズ,エッジ色_R,エッジ色_G,エッジ色_B,エッジ色_A,テクスチャパス,スフィアテクスチャパス,スフィアモード(0:無効/1:乗算/2:加算/3:サブテクスチャ),Toonテクスチャパス,メモ";
const H_BONE: &str = ";Bone,ボーン名,ボーン名(英),変形階層,物理後(0/1),位置_x,位置_y,位置_z,回転(0/1),移動(0/1),IK(0/1),表示(0/1),操作(0/1),親ボーン名,表示先(0:オフセット/1:ボーン),表示先ボーン名,オフセット_x,オフセット_y,オフセット_z,ローカル付与(0/1),回転付与(0/1),移動付与(0/1),付与率,付与親名,軸制限(0/1),制限軸_x,制限軸_y,制限軸_z,ローカル軸(0/1),ローカルX軸_x,ローカルX軸_y,ローカルX軸_z,ローカルZ軸_x,ローカルZ軸_y,ローカルZ軸_z,外部親(0/1),外部親Key,IKTarget名,IKLoop,IK単位角[deg]";
const H_IK_LINK: &str = ";IKLink,親ボーン名,Linkボーン名,角度制限(0/1),XL[deg],XH[deg],YL[deg],YH[deg],ZL[deg],ZH[deg]";
const H_MORPH: &str = ";Morph,モーフ名,モーフ名(英),パネル(0:無効/1:眉(左下)/2:目(左上)/3:口(右上)/4:その他(右下)),モーフ種類(0:グループモーフ/1:頂点モーフ/2:ボーンモーフ/3:UV(Tex)モーフ/4:追加UV1モーフ/5:追加UV2モーフ/6:追加UV3モーフ/7:追加UV4モーフ/8:材質モーフ/9:フリップモーフ/10:インパルスモーフ)";
const H_VERTEX_MORPH: &str = ";VertexMorph,親モーフ名,頂点Index,位置オフセット_x,位置オフセット_y,位置オフセット_z";
const H_UV_MORPH: &str = ";UVMorph,親モーフ名,頂点Index,UVオフセット_x,UVオフセット_y,UVオフセット_z,UVオフセット_w";
const H_BONE_MORPH: &str = ";BoneMorph,親モーフ名,ボーン名,移動量_x,移動量_y,移動量_z,回転量_x[deg],回転量_y[deg],回転量_z[deg]";
const H_IMPULSE_MORPH: &str = ";ImpulseMorph,親モーフ名,剛体名,ローカル(0/1),加速_x,加速_y,加速_z,トルク_x,トルク_y,トルク_z";
const H_MATERIAL_MORPH: &str = ";MaterialMorph,親モーフ名,材質名,演算タイプ(0:乗算/1:加算),拡散色_R,拡散色_G,拡散色_B,拡散色_A(非透過度),反射色_R,反射色_G,反射色_B,反射強度,環境色_R,環境色_G,環境色_B,エッジサイズ,エッジ色_R,エッジ色_G,エッジ色_B,エッジ色_A,Tex_R,Tex_G,Tex_B,Tex_A,スフィア_R,スフィア_G,スフィア_B,スフィア_A,Toon_R,Toon_G,Toon_B,Toon_A";
const H_GROUP_MORPH: &str = ";GroupMorph(フリップモーフ共用),親モーフ名,モーフ名,影響度";
const H_NODE: &str = ";Node,表示枠名,表示枠名(英)";
const H_NODE_ITEM: &str = ";NodeItem,親表示枠名,対象(0:ボーン/1:モーフ),ボーン名／モーフ名";
const H_BODY: &str = ";Body,剛体名,剛体名(英),関連ボーン名,剛体タイプ(0:Bone/1:物理演算/2:物理演算+ボーン追従),グループ(0~15),非衝突グループ文字列(ex:1 2 3 4),形状(0:球/1:箱/2:カプセル),サイズ_x,サイズ_y,サイズ_z,位置_x,位置_y,位置_z,回転_x[deg],回転_y[deg],回転_z[deg],質量,移動減衰,回転減衰,反発力,摩擦力";
const H_JOINT: &str = ";Joint,Joint名,Joint名(英),剛体名A,剛体名B,Jointタイプ(0:ﾊﾞﾈ付6DOF/1:6DOF/2:P2P/3:ConeTwist/4:Slider/5:Hinge/),位置_x,位置_y,位置_z,回転_x[deg],回転_y[deg],回転_z[deg],移動下限_x,移動下限_y,移動下限_z,移動上限_x,移動上限_y,移動上限_z,回転下限_x[deg],回転下限_y[deg],回転下限_z[deg],回転上限_x[deg],回転上限_y[deg],回転上限_z[deg],バネ定数-移動_x,バネ定数-移動_y,バネ定数-移動_z,バネ定数-回転_x,バネ定数-回転_y,バネ定数-回転_z";

const H_SOFT_BODY: &str = ";SoftBody,SoftBody名,SoftBody名(英),形状(0:TriMesh/1:Rope),関連材質名,グループ(0~15),非衝突グループ文字列(ex:1 2 3 4),B-Link(0/1),B-Link距離,クラスタ(0/1),クラスタ数,リンク交雑(0/1),総質量,衝突マージン,Aero(0-4),VCF,DP,DG,LF,PR,VC,DF,MT,CHR,KHR,SHR,AHR,SRHR_CL,SKHR_CL,SSHR_CL,SR_SPLT_CL,SK_SPLT_CL,SS_SPLT_CL,V_IT,P_IT,D_IT,C_IT,LST,AST,VST";
const H_SOFT_ANCHOR: &str = ";SoftBodyAnchor,親SoftBody名,剛体名,頂点Index,Near(0/1)";
const H_SOFT_PIN: &str = ";SoftBodyPin,親SoftBody名,頂点Index";

// ───────────────────────────── запись ─────────────────────────────

/// Текст в кавычках; кавычка внутри удваивается.
fn quoted(text: &str) -> String {
    format!("\"{}\"", text.replace('"', "\"\""))
}

/// Многострочный текст одной строкой: так же, как его экранирует оригинал
/// (правила `Regex.Escape` из .NET).
fn escaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 8);
    for ch in text.chars() {
        match ch {
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{c}' => out.push_str("\\f"),
            '\\' | '*' | '+' | '?' | '|' | '{' | '[' | '(' | ')' | '^' | '$' | '.' | '#' | ' ' => {
                out.push('\\');
                out.push(ch);
            }
            other => out.push(other),
        }
    }
    quoted(&out)
}

fn unescaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            out.push(ch);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some('t') => out.push('\t'),
            Some('f') => out.push('\u{c}'),
            Some(other) => out.push(other),
            None => {}
        }
    }
    out
}

/// Разберёт ли этот текст .NET: неизвестный знак после «\\» и «\\» в конце там ошибка.
fn unescapes(text: &str) -> bool {
    let mut chars = text.chars();
    let hex = |chars: &mut std::str::Chars<'_>, count: usize| (0..count).all(|_| chars.next().is_some_and(|c| c.is_ascii_hexdigit()));
    while let Some(ch) = chars.next() {
        let fine = ch != '\\'
            || match chars.next() {
                Some('x') => hex(&mut chars, 2),
                Some('u') => hex(&mut chars, 4),
                Some('c') => chars.next().is_some_and(|c| matches!(c.to_ascii_uppercase(), '@'..='_')),
                Some('0'..='7' | 'a' | 'b' | 'e' | 'f' | 'n' | 'r' | 't' | 'v') => true,
                Some(other) => !(other.is_alphanumeric() || other == '_'),
                None => false,
            };
        if !fine {
            return false;
        }
    }
    true
}

fn flag(on: bool) -> String {
    if on { "1" } else { "0" }.to_owned()
}

/// Имя объекта по ссылке; у ссылки «нет» — пустое.
fn name_of<T>(items: &[T], index: i32, name: impl Fn(&T) -> &str) -> String {
    quoted(usize::try_from(index).ok().and_then(|i| items.get(i)).map_or("", name))
}

/// Число так, как его пишет .NET: значащие цифры `digits` («d.dddd») и степень десяти. Очень малые и большие — в виде 1E-05.
fn dotnet(digits: &str) -> String {
    let Some((digits, power)) = digits.split_once('e') else { return digits.to_owned() };
    let power: i32 = power.parse().unwrap_or(0);
    let (sign, digits) = digits.strip_prefix('-').map_or(("", digits), |rest| ("-", rest));
    let digits = digits.replace('.', "");
    let digits = digits.trim_end_matches('0');
    let point = |digits: &str, at: usize| {
        if digits.len() > at { format!("{}.{}", &digits[..at], &digits[at..]) } else { format!("{digits:0<at$}") }
    };
    match power {
        -4..0 => format!("{sign}0.{}{digits}", "0".repeat((-power - 1) as usize)),
        0..7 => format!("{sign}{}", point(digits, power as usize + 1)),
        _ => format!("{sign}{}E{}{:02}", point(digits, 1), if power < 0 { '-' } else { '+' }, power.abs()),
    }
}

/// Семь значащих цифр, как пишет оригинал, а если `back` по ним не узнаёт прежнего числа — столько, сколько
/// нужно: вставка своего же текста не должна портить модель.
fn exact(value: f32, back: impl Fn(f32) -> bool) -> String {
    if value == 0.0 {
        return "0".to_owned();
    }
    if !value.is_finite() {
        return value.to_string();
    }
    let short = dotnet(&format!("{value:.6e}"));
    if short.parse().is_ok_and(back) { short } else { dotnet(&format!("{value:e}")) }
}

pub(crate) fn number(value: f32) -> String {
    exact(value, |read| read == value)
}

fn numbers(out: &mut Vec<String>, values: &[f32]) {
    out.extend(values.iter().map(|v| number(*v)));
}

fn degrees(out: &mut Vec<String>, values: &[f32]) {
    out.extend(values.iter().map(|v| exact(v.to_degrees(), |read| read.to_radians() == *v)));
}

/// Текст, который собирается по строке.
struct Writer {
    lines: Vec<String>,
}

impl Writer {
    fn head(&mut self, header: &str) {
        self.lines.push(header.to_owned());
    }

    fn row(&mut self, fields: Vec<String>) {
        self.lines.push(fields.join(","));
    }

    fn finish(self) -> String {
        let mut text = self.lines.join("\r\n");
        if !text.is_empty() {
            text.push_str("\r\n");
        }
        text
    }
}

fn toon_text(pmx: &Pmx, toon: Toon) -> String {
    match toon {
        Toon::Shared(n) => quoted(&format!("toon{:02}.bmp", u32::from(n) + 1)),
        Toon::Texture(index) => name_of(&pmx.textures, index, String::as_str),
    }
}

fn vertex_row(w: &mut Writer, pmx: &Pmx, index: usize) {
    let v = &pmx.vertices[index];
    let mut row = vec!["Vertex".to_owned(), index.to_string()];
    numbers(&mut row, &v.position);
    numbers(&mut row, &v.normal);
    row.push(number(v.edge_scale));
    numbers(&mut row, &v.uv);
    for uv in &v.additional_uv {
        numbers(&mut row, uv);
    }
    let (kind, sdef) = match v.skinning {
        Skinning::Bdef1 { .. } => (0, None),
        Skinning::Bdef2 { .. } => (1, None),
        Skinning::Bdef4 { .. } => (2, None),
        Skinning::Sdef { c, r0, r1, .. } => (3, Some([c, r0, r1])),
        Skinning::Qdef { .. } => (4, None),
    };
    row.push(kind.to_string());
    let (bones, weights, _) = v.skinning.influences();
    for slot in 0..4 {
        row.push(name_of(&pmx.bones, bones[slot], |b| &b.name));
        row.push(number(weights[slot]));
    }
    for part in sdef.unwrap_or([[0.0; 3]; 3]) {
        numbers(&mut row, &part);
    }
    w.row(row);
}

fn material_row(w: &mut Writer, pmx: &Pmx, m: &Material) {
    let mut row = vec!["Material".to_owned(), quoted(&m.name), quoted(&m.name_en)];
    numbers(&mut row, &m.diffuse);
    numbers(&mut row, &m.specular);
    row.push(number(m.specular_power));
    numbers(&mut row, &m.ambient);
    for bit in [
        MaterialFlags::DOUBLE_SIDED,
        MaterialFlags::GROUND_SHADOW,
        MaterialFlags::CAST_SHADOW,
        MaterialFlags::RECEIVE_SHADOW,
        MaterialFlags::VERTEX_COLOR,
    ] {
        row.push(flag(m.flags.contains(bit)));
    }
    let draw = if m.flags.contains(MaterialFlags::POINTS) {
        1
    } else if m.flags.contains(MaterialFlags::LINES) {
        2
    } else {
        0
    };
    row.push(draw.to_string());
    row.push(flag(m.flags.contains(MaterialFlags::EDGE)));
    row.push(number(m.edge_size));
    numbers(&mut row, &m.edge_color);
    row.push(name_of(&pmx.textures, m.texture, String::as_str));
    row.push(name_of(&pmx.textures, m.sphere, String::as_str));
    row.push(m.sphere_mode.to_byte().to_string());
    row.push(toon_text(pmx, m.toon));
    row.push(escaped(&m.memo));
    w.row(row);
}

/// Грани материалов `materials`, блоком на каждый.
fn face_rows(w: &mut Writer, pmx: &Pmx, materials: &[usize]) {
    let ranges = crate::ops::material_ranges(pmx);
    for &index in materials {
        let Some(range) = ranges.get(index).filter(|r| !r.is_empty()) else { continue };
        w.head(H_FACE);
        let name = quoted(&pmx.materials[index].name);
        for (number, face) in pmx.faces[range.clone()].as_chunks::<3>().0.iter().enumerate() {
            w.row(vec!["Face".to_owned(), name.clone(), number.to_string(), face[0].to_string(), face[1].to_string(), face[2].to_string()]);
        }
    }
}

fn bone_rows(w: &mut Writer, pmx: &Pmx, b: &Bone, head: bool) {
    let bone = |index: i32| name_of(&pmx.bones, index, |b| &b.name);
    let has = |bit: BoneFlags| flag(b.flags.contains(bit));
    let mut row = vec!["Bone".to_owned(), quoted(&b.name), quoted(&b.name_en), b.layer.to_string(), has(BoneFlags::AFTER_PHYSICS)];
    numbers(&mut row, &b.position);
    for bit in [BoneFlags::ROTATABLE, BoneFlags::MOVABLE, BoneFlags::IK, BoneFlags::VISIBLE, BoneFlags::ENABLED] {
        row.push(has(bit));
    }
    row.push(bone(b.parent));
    row.push(has(BoneFlags::TAIL_IS_BONE));
    row.push(bone(b.tail_bone));
    numbers(&mut row, &b.tail_offset);
    for bit in [BoneFlags::INHERIT_LOCAL, BoneFlags::INHERIT_ROTATION, BoneFlags::INHERIT_TRANSLATION] {
        row.push(has(bit));
    }
    row.push(number(b.inherit_ratio));
    row.push(bone(b.inherit_parent));
    row.push(has(BoneFlags::FIXED_AXIS));
    numbers(&mut row, &b.fixed_axis);
    row.push(has(BoneFlags::LOCAL_AXES));
    numbers(&mut row, &b.local_x);
    numbers(&mut row, &b.local_z);
    row.push(has(BoneFlags::EXTERNAL_PARENT));
    row.push(b.external_key.to_string());
    row.push(bone(b.ik.target));
    row.push(b.ik.loop_count.to_string());
    // У кости без IK оригинал хранит предел в 1 радиан: «57.29578», а не ноль.
    degrees(&mut row, &[if b.ik == Ik::default() { 1.0 } else { b.ik.limit_angle }]);
    w.row(row);
    if b.ik.links.is_empty() {
        return;
    }
    if head {
        w.head(H_IK_LINK);
    }
    for link in &b.ik.links {
        let mut row = vec!["IKLink".to_owned(), quoted(&b.name), bone(link.bone), flag(link.limit.is_some())];
        let limit = link.limit.unwrap_or(IkLimit { lower: [0.0; 3], upper: [0.0; 3] });
        for axis in 0..3 {
            degrees(&mut row, &[limit.lower[axis], limit.upper[axis]]);
        }
        w.row(row);
    }
}

fn morph_rows(w: &mut Writer, pmx: &Pmx, m: &Morph, head: bool) {
    w.row(vec!["Morph".to_owned(), quoted(&m.name), quoted(&m.name_en), m.panel.to_byte().to_string(), m.offsets.kind_byte().to_string()]);
    if m.offsets.is_empty() {
        return;
    }
    let parent = quoted(&m.name);
    let block = |w: &mut Writer, header: &str| {
        if head {
            w.head(header);
        }
    };
    match &m.offsets {
        MorphOffsets::Vertex(offsets) => {
            block(w, H_VERTEX_MORPH);
            for o in offsets {
                let mut row = vec!["VertexMorph".to_owned(), parent.clone(), o.vertex.to_string()];
                numbers(&mut row, &o.offset);
                w.row(row);
            }
        }
        MorphOffsets::Uv { offsets, .. } => {
            block(w, H_UV_MORPH);
            for o in offsets {
                let mut row = vec!["UVMorph".to_owned(), parent.clone(), o.vertex.to_string()];
                numbers(&mut row, &o.offset);
                w.row(row);
            }
        }
        MorphOffsets::Bone(offsets) => {
            block(w, H_BONE_MORPH);
            for o in offsets {
                let mut row = vec!["BoneMorph".to_owned(), parent.clone(), name_of(&pmx.bones, o.bone, |b| &b.name)];
                numbers(&mut row, &o.translation);
                degrees(&mut row, &matrix_euler(Mat3::from_quat(Quat::from_array(o.rotation).normalize())));
                w.row(row);
            }
        }
        MorphOffsets::Impulse(offsets) => {
            block(w, H_IMPULSE_MORPH);
            for o in offsets {
                let mut row =
                    vec!["ImpulseMorph".to_owned(), parent.clone(), name_of(&pmx.rigid_bodies, o.rigid_body, |b| &b.name), flag(o.local)];
                numbers(&mut row, &o.velocity);
                numbers(&mut row, &o.torque);
                w.row(row);
            }
        }
        MorphOffsets::Material(offsets) => {
            block(w, H_MATERIAL_MORPH);
            for o in offsets {
                let mut row = vec![
                    "MaterialMorph".to_owned(),
                    parent.clone(),
                    name_of(&pmx.materials, o.material, |m| &m.name),
                    o.op.to_byte().to_string(),
                ];
                numbers(&mut row, &o.diffuse);
                numbers(&mut row, &o.specular);
                row.push(number(o.specular_power));
                numbers(&mut row, &o.ambient);
                row.push(number(o.edge_size));
                for part in [o.edge_color, o.texture, o.sphere, o.toon] {
                    numbers(&mut row, &part);
                }
                w.row(row);
            }
        }
        MorphOffsets::Group(offsets) | MorphOffsets::Flip(offsets) => {
            block(w, H_GROUP_MORPH);
            for o in offsets {
                w.row(vec!["GroupMorph".to_owned(), parent.clone(), name_of(&pmx.morphs, o.morph, |m| &m.name), number(o.ratio)]);
            }
        }
    }
}

fn frame_rows(w: &mut Writer, pmx: &Pmx, f: &DisplayFrame, head: bool) {
    w.row(vec!["Node".to_owned(), quoted(&f.name), quoted(&f.name_en)]);
    if f.items.is_empty() {
        return;
    }
    if head {
        w.head(H_NODE_ITEM);
    }
    for item in &f.items {
        let (kind, name) = match *item {
            FrameItem::Bone(index) => (0, name_of(&pmx.bones, index, |b| &b.name)),
            FrameItem::Morph(index) => (1, name_of(&pmx.morphs, index, |m| &m.name)),
        };
        w.row(vec!["NodeItem".to_owned(), quoted(&f.name), kind.to_string(), name]);
    }
}

fn body_row(w: &mut Writer, pmx: &Pmx, b: &RigidBody) {
    // Группы, с которыми тело НЕ сталкивается, номерами с единицы.
    let passes: String = (0..16).filter(|g| b.collision_mask & (1 << g) == 0).map(|g| format!("{} ", g + 1)).collect();
    let mut row = vec![
        "Body".to_owned(),
        quoted(&b.name),
        quoted(&b.name_en),
        name_of(&pmx.bones, b.bone, |b| &b.name),
        b.mode.to_byte().to_string(),
        b.group.to_string(),
        passes,
        b.shape.to_byte().to_string(),
    ];
    numbers(&mut row, &b.size);
    numbers(&mut row, &b.position);
    degrees(&mut row, &b.rotation);
    numbers(&mut row, &[b.mass, b.linear_damping, b.angular_damping, b.restitution, b.friction]);
    w.row(row);
}

fn joint_row(w: &mut Writer, pmx: &Pmx, j: &Joint) {
    let body = |index: i32| name_of(&pmx.rigid_bodies, index, |b| &b.name);
    let mut row =
        vec!["Joint".to_owned(), quoted(&j.name), quoted(&j.name_en), body(j.body_a), body(j.body_b), j.kind.to_byte().to_string()];
    numbers(&mut row, &j.position);
    degrees(&mut row, &j.rotation);
    numbers(&mut row, &j.linear_lower);
    numbers(&mut row, &j.linear_upper);
    degrees(&mut row, &j.angular_lower);
    degrees(&mut row, &j.angular_upper);
    numbers(&mut row, &j.linear_spring);
    numbers(&mut row, &j.angular_spring);
    w.row(row);
}

/// Группы, с которыми тело НЕ сталкивается, номерами с единицы.
fn passes(mask: u16) -> String {
    (0..16).filter(|g| mask & (1 << g) == 0).map(|g| format!("{} ", g + 1)).collect()
}

fn mask_from(text: &str) -> u16 {
    text.split_whitespace()
        .filter_map(|n| n.parse::<u32>().ok())
        .filter(|n| (1..=16).contains(n))
        .fold(0xFFFF, |mask, n| mask & !(1 << (n - 1)))
}

fn soft_body_rows(w: &mut Writer, pmx: &Pmx, b: &SoftBody) {
    let has = |bit: SoftBodyFlags| flag(b.flags.contains(bit));
    let mut row = vec![
        "SoftBody".to_owned(),
        quoted(&b.name),
        quoted(&b.name_en),
        b.shape.to_byte().to_string(),
        name_of(&pmx.materials, b.material, |m| &m.name),
        b.group.to_string(),
        passes(b.collision_mask),
        has(SoftBodyFlags::B_LINK),
        b.bending_link_distance.to_string(),
        has(SoftBodyFlags::CLUSTER),
        b.cluster_count.to_string(),
        has(SoftBodyFlags::LINK_CROSS),
    ];
    numbers(&mut row, &[b.total_mass, b.margin]);
    row.push(b.aero_model.to_string());
    numbers(&mut row, &[b.vcf, b.dp, b.dg, b.lf, b.pr, b.vc, b.df, b.mt, b.chr, b.khr, b.shr, b.ahr]);
    numbers(&mut row, &[b.srhr_cl, b.skhr_cl, b.sshr_cl, b.sr_splt_cl, b.sk_splt_cl, b.ss_splt_cl]);
    row.extend([b.v_it, b.p_it, b.d_it, b.c_it].map(|v| v.to_string()));
    numbers(&mut row, &[b.lst, b.ast, b.vst]);
    w.row(row);
    if !b.anchors.is_empty() {
        w.head(H_SOFT_ANCHOR);
    }
    for a in &b.anchors {
        let rigid = name_of(&pmx.rigid_bodies, a.rigid_body, |b| &b.name);
        w.row(vec!["SoftBodyAnchor".to_owned(), quoted(&b.name), rigid, a.vertex.to_string(), flag(a.near)]);
    }
    if !b.pins.is_empty() {
        w.head(H_SOFT_PIN);
    }
    for pin in &b.pins {
        w.row(vec!["SoftBodyPin".to_owned(), quoted(&b.name), pin.to_string()]);
    }
}

fn soft_body_from(r: &Row, materials: &Table) -> SoftBody {
    let mut flags = SoftBodyFlags::empty();
    for (column, bit) in [(7, SoftBodyFlags::B_LINK), (9, SoftBodyFlags::CLUSTER), (11, SoftBodyFlags::LINK_CROSS)] {
        flags.set(bit, r.on(column));
    }
    let [vcf, dp, dg, lf, pr, vc, df, mt, chr, khr, shr, ahr]: [f32; 12] = r.floats(15);
    let [srhr_cl, skhr_cl, sshr_cl, sr_splt_cl, sk_splt_cl, ss_splt_cl]: [f32; 6] = r.floats(27);
    let [lst, ast, vst]: [f32; 3] = r.floats(37);
    SoftBody {
        name: r.text(1).to_owned(),
        name_en: r.text(2).to_owned(),
        shape: SoftBodyShape::from_byte(r.int(3) as u8),
        material: materials.get(r.text(4)),
        group: r.int(5).clamp(0, 15) as u8,
        collision_mask: mask_from(r.text(6)),
        flags,
        bending_link_distance: r.int(8),
        cluster_count: r.int(10),
        total_mass: r.float(12),
        margin: r.float(13),
        aero_model: r.int(14),
        vcf,
        dp,
        dg,
        lf,
        pr,
        vc,
        df,
        mt,
        chr,
        khr,
        shr,
        ahr,
        srhr_cl,
        skhr_cl,
        sshr_cl,
        sr_splt_cl,
        sk_splt_cl,
        ss_splt_cl,
        v_it: r.int(33),
        p_it: r.int(34),
        d_it: r.int(35),
        c_it: r.int(36),
        lst,
        ast,
        vst,
        anchors: Vec::new(),
        pins: Vec::new(),
    }
}

/// Заголовок списка один на все его строки и стоит, даже если строк нет.
fn list_rows(w: &mut Writer, pmx: &Pmx, list: List, indices: &[usize], faces: bool) {
    match list {
        List::Textures => {}
        List::SoftBodies => {
            w.head(H_SOFT_BODY);
            indices.iter().for_each(|&i| soft_body_rows(w, pmx, &pmx.soft_bodies[i]));
        }
        List::Materials => {
            w.head(H_MATERIAL);
            indices.iter().for_each(|&i| material_row(w, pmx, &pmx.materials[i]));
            if faces {
                face_rows(w, pmx, indices);
            }
        }
        List::Bones => {
            w.head(H_BONE);
            indices.iter().for_each(|&i| bone_rows(w, pmx, &pmx.bones[i], true));
        }
        List::Morphs => {
            w.head(H_MORPH);
            indices.iter().for_each(|&i| morph_rows(w, pmx, &pmx.morphs[i], true));
        }
        List::Frames => {
            w.head(H_NODE);
            indices.iter().for_each(|&i| frame_rows(w, pmx, &pmx.display_frames[i], true));
        }
        List::Bodies => {
            w.head(H_BODY);
            indices.iter().for_each(|&i| body_row(w, pmx, &pmx.rigid_bodies[i]));
        }
        List::Joints => {
            w.head(H_JOINT);
            indices.iter().for_each(|&i| joint_row(w, pmx, &pmx.joints[i]));
        }
    }
}

/// Текст выбранных строк; без них нет и заголовка.
fn chosen_rows(pmx: &Pmx, list: List, indices: &[usize], faces: bool) -> String {
    let mut w = Writer { lines: Vec::new() };
    let present: Vec<usize> = indices.iter().copied().filter(|i| *i < list.len(pmx)).collect();
    if !present.is_empty() {
        list_rows(&mut w, pmx, list, &present, faces);
    }
    w.finish()
}

/// Строки списка `list` с номерами `indices` вместе с их дочерними строками.
pub fn rows(pmx: &Pmx, list: List, indices: &[usize]) -> String {
    chosen_rows(pmx, list, indices, false)
}

/// Материалы с номерами `indices` вместе с их гранями.
pub fn materials_with_faces(pmx: &Pmx, indices: &[usize]) -> String {
    chosen_rows(pmx, List::Materials, indices, true)
}

/// Вершины с номерами `indices`.
pub fn vertices(pmx: &Pmx, indices: &[usize]) -> String {
    let mut w = Writer { lines: Vec::new() };
    let mut chosen = indices.iter().copied().filter(|i| *i < pmx.vertices.len()).peekable();
    if chosen.peek().is_some() {
        w.head(H_VERTEX);
    }
    chosen.for_each(|i| vertex_row(&mut w, pmx, i));
    w.finish()
}

/// Вся модель.
pub fn model(pmx: &Pmx) -> String {
    let mut w = Writer { lines: Vec::new() };
    w.head(H_HEADER);
    let encoding = if pmx.header.encoding == Encoding::Utf8 { 1 } else { 0 };
    w.row(vec!["Header".to_owned(), number(pmx.header.version), encoding.to_string(), pmx.header.additional_uv_count.to_string()]);
    w.head(H_INFO);
    let info = &pmx.info;
    w.row(vec!["ModelInfo".to_owned(), quoted(&info.name), quoted(&info.name_en), escaped(&info.comment), escaped(&info.comment_en)]);
    w.head(H_VERTEX);
    (0..pmx.vertices.len()).for_each(|i| vertex_row(&mut w, pmx, i));
    let all = |len: usize| (0..len).collect::<Vec<_>>();
    list_rows(&mut w, pmx, List::Materials, &all(pmx.materials.len()), true);
    for list in [List::Bones, List::Morphs, List::Frames, List::Bodies, List::Joints, List::SoftBodies] {
        list_rows(&mut w, pmx, list, &all(list.len(pmx)), false);
    }
    w.finish()
}

/// Текст в виде файла: в Shift-JIS, как пишет оригинал. Если в тексте есть
/// знаки, которых в этой кодировке нет, — в UTF-8 с меткой в начале: такой
/// файл оригинал не прочтёт, но и имён не испортит.
pub fn to_file_bytes(text: &str) -> Vec<u8> {
    mmd_format::text::encode_sjis_text(text).unwrap_or_else(|| [&[0xEF, 0xBB, 0xBF][..], text.as_bytes()].concat())
}

/// Текст из файла: UTF-8, если файл в нём, иначе Shift-JIS.
pub fn from_file_bytes(bytes: &[u8]) -> String {
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    match std::str::from_utf8(bytes) {
        Ok(text) => text.to_owned(),
        Err(_) => mmd_format::text::decode_sjis(bytes),
    }
}

// ───────────────────────────── разбор ─────────────────────────────

/// Поле в кавычках (вместе с ними) и то, что после его запятой. Удвоенная кавычка поля не закрывает.
fn quoted_end(text: &str) -> Option<(&str, &str)> {
    let mut at = 1;
    text.strip_prefix('"')?;
    loop {
        at += text[at..].find('"')? + 1;
        if !text[at..].starts_with('"') {
            return text[at..].trim_start().strip_prefix(',').map(|after| (&text[..at], after));
        }
        at += 1;
    }
}

/// Разобрать строку на поля. `None` — пустая строка или пояснение.
fn split(line: &str) -> Option<Vec<String>> {
    if line.trim().is_empty() || line.starts_with(';') {
        return None;
    }
    // Каждое поле кончается запятой; последнему она дописывается.
    let line = format!("{line},");
    let (mut fields, mut rest) = (Vec::new(), line.as_str());
    while !rest.is_empty() {
        rest = rest.trim_start();
        // Поле в кавычках — только если за закрывающей сразу запятая. Иначе кавычки ничего не закрывают, и
        // поле идёт до ближайшей запятой: так же режет строку оригинал.
        let (field, after) = quoted_end(rest).or_else(|| rest.split_once(',')).unwrap_or((rest, ""));
        let field = field.trim();
        let field = field.strip_prefix('"').unwrap_or(field);
        fields.push(field.strip_suffix('"').unwrap_or(field).replace("\"\"", "\""));
        rest = after;
    }
    Some(fields)
}

/// Поля одной записи. Недостающее поле читается как пустое, непонятное число — как ноль.
struct Row(Vec<String>);

impl Row {
    fn text(&self, column: usize) -> &str {
        self.0.get(column).map_or("", String::as_str)
    }

    fn float(&self, column: usize) -> f32 {
        self.text(column).parse().unwrap_or(0.0)
    }

    /// Целое число. «1.5» — ноль, как в оригинале; «1.0» он тоже читал нулём, но это ошибка: число целое.
    fn int(&self, column: usize) -> i32 {
        let text = self.text(column).trim();
        let whole = || text.split_once('.').filter(|(_, rest)| rest.bytes().all(|b| b == b'0')).and_then(|(n, _)| n.parse().ok());
        text.parse().ok().or_else(whole).unwrap_or(0)
    }

    fn on(&self, column: usize) -> bool {
        self.int(column) == 1
    }

    fn floats<const N: usize>(&self, from: usize) -> [f32; N] {
        std::array::from_fn(|i| self.float(from + i))
    }

    fn radians<const N: usize>(&self, from: usize) -> [f32; N] {
        std::array::from_fn(|i| self.float(from + i).to_radians())
    }
}

/// Имена объектов списка и их номера. Из одноимённых имя достаётся первому.
struct Table {
    index: HashMap<String, usize>,
    len: usize,
}

impl Table {
    fn of<T>(items: &[T], name: impl Fn(&T) -> &str) -> Self {
        let mut index = HashMap::new();
        for (i, item) in items.iter().enumerate() {
            index.entry(name(item).to_owned()).or_insert(i);
        }
        Self { index, len: items.len() }
    }

    /// Ссылка на объект с таким именем; «нет», если имя пустое или неизвестное.
    fn get(&self, name: &str) -> i32 {
        if name.is_empty() { NONE } else { self.index.get(name).map_or(NONE, |i| *i as i32) }
    }

    /// Номер объекта с таким именем, а для нового имени — номер, под которым он встанет в конец.
    fn reserve(&mut self, name: &str) -> usize {
        if let Some(&index) = self.index.get(name) {
            return index;
        }
        self.index.insert(name.to_owned(), self.len);
        self.len += 1;
        self.len - 1
    }
}

/// Что сделала вставка.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Pasted {
    /// Номера добавленных и заменённых объектов по спискам.
    touched: HashMap<&'static str, Vec<usize>>,
    pub added: usize,
    pub replaced: usize,
    pub vertices: usize,
    pub faces: usize,
    /// Дочерних строк: звеньев IK, строк морфов, элементов рамок.
    pub details: usize,
    /// Строк, которые применить не удалось: без имени, с неизвестным родителем.
    pub skipped: usize,
}

fn key(list: List) -> &'static str {
    match list {
        List::Textures => "текстуры",
        List::Materials => "материалы",
        List::Bones => "кости",
        List::Morphs => "морфы",
        List::Frames => "рамки",
        List::Bodies => "тела",
        List::Joints => "соединения",
        List::SoftBodies => "мягкие тела",
    }
}

impl Pasted {
    /// Номера добавленных и заменённых объектов списка.
    pub fn touched(&self, list: List) -> &[usize] {
        self.touched.get(key(list)).map_or(&[], Vec::as_slice)
    }

    /// Вставка ничего не изменила.
    pub fn is_empty(&self) -> bool {
        self.added + self.replaced + self.vertices + self.faces + self.details == 0
    }
}

impl fmt::Display for Pasted {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut parts = Vec::new();
        for (count, what) in [
            (self.added, "добавлено"),
            (self.replaced, "заменено одноимённых"),
            (self.vertices, "вершин"),
            (self.faces, "граней"),
            (self.details, "дочерних строк"),
            (self.skipped, "пропущено строк"),
        ] {
            if count > 0 {
                parts.push(format!("{what}: {count}"));
            }
        }
        if parts.is_empty() { write!(f, "подходящих строк нет") } else { write!(f, "{}", parts.join(", ")) }
    }
}

/// Разделы, которые может изменить вставка.
pub fn sections(only: Option<List>) -> Sections {
    match only {
        None => Sections::ALL,
        Some(List::Textures) => Sections::NONE,
        Some(List::Materials) => Sections::MATERIALS | Sections::TEXTURES | Sections::FACES,
        Some(List::Bones) => Sections::BONES,
        Some(List::Morphs) => Sections::MORPHS,
        Some(List::Frames) => Sections::FRAMES,
        Some(List::Bodies) => Sections::BODIES,
        Some(List::Joints) => Sections::JOINTS,
        Some(List::SoftBodies) => Sections::SOFT_BODIES,
    }
}

/// Поставить объекты на зарезервированные места: заменить имеющиеся, новые дописать в конец.
fn place<T>(items: &mut Vec<T>, list: List, made: Vec<(usize, T)>, keep: impl Fn(&T, &mut T), report: &mut Pasted) {
    for (target, mut item) in made {
        if let Some(old) = items.get_mut(target) {
            keep(old, &mut item);
            *old = item;
            report.replaced += 1;
        } else {
            items.push(item);
            report.added += 1;
        }
        let touched = report.touched.entry(key(list)).or_default();
        if !touched.contains(&target) {
            touched.push(target);
        }
    }
}

/// Номер текстуры с таким путём; путь, которого в таблице нет, в неё добавляется.
fn texture(pmx: &mut Pmx, path: &str) -> i32 {
    if path.is_empty() {
        return NONE;
    }
    let index = pmx.textures.iter().position(|t| t == path).unwrap_or_else(|| {
        pmx.textures.push(path.to_owned());
        pmx.textures.len() - 1
    });
    index as i32
}

fn toon(pmx: &mut Pmx, text: &str) -> Toon {
    let shared =
        text.strip_prefix("toon").and_then(|rest| rest.strip_suffix(".bmp")).filter(|n| n.len() == 2).and_then(|n| n.parse::<u8>().ok());
    match shared {
        Some(number @ 1..=10) => Toon::Shared(number - 1),
        _ => Toon::Texture(texture(pmx, text)),
    }
}

fn bone_from(r: &Row, bones: &Table) -> Bone {
    let mut ik = Ik { target: bones.get(r.text(37)), loop_count: r.int(38), limit_angle: r.float(39).to_radians(), links: Vec::new() };
    if r.text(10) != "1" && ik.target == NONE && ik.loop_count == 0 && (ik.limit_angle - 1.0).abs() < 1e-6 {
        // Так записана кость, у которой IK никогда не было.
        ik = Ik::default();
    }
    let mut flags = BoneFlags::empty();
    for (column, bit) in [
        (4, BoneFlags::AFTER_PHYSICS),
        (8, BoneFlags::ROTATABLE),
        (9, BoneFlags::MOVABLE),
        (10, BoneFlags::IK),
        (11, BoneFlags::VISIBLE),
        (12, BoneFlags::ENABLED),
        (14, BoneFlags::TAIL_IS_BONE),
        (19, BoneFlags::INHERIT_LOCAL),
        (20, BoneFlags::INHERIT_ROTATION),
        (21, BoneFlags::INHERIT_TRANSLATION),
        (24, BoneFlags::FIXED_AXIS),
        (28, BoneFlags::LOCAL_AXES),
        (35, BoneFlags::EXTERNAL_PARENT),
    ] {
        flags.set(bit, r.on(column));
    }
    Bone {
        name: r.text(1).to_owned(),
        name_en: r.text(2).to_owned(),
        layer: r.int(3),
        position: r.floats(5),
        parent: bones.get(r.text(13)),
        flags,
        tail_bone: bones.get(r.text(15)),
        tail_offset: r.floats(16),
        inherit_ratio: r.float(22),
        inherit_parent: bones.get(r.text(23)),
        fixed_axis: r.floats(25),
        local_x: r.floats(29),
        local_z: r.floats(32),
        external_key: r.int(36),
        ik,
    }
}

/// Оси единичной длины, Z — под прямым углом к X: так оригинал выравнивает их у каждой прочитанной кости.
fn align_axes(bone: &mut Bone) {
    let (x, z) = (Vec3::from(bone.local_x).normalize_or_zero(), Vec3::from(bone.local_z).normalize_or_zero());
    (bone.local_x, bone.local_z) = (x.into(), x.cross(z.cross(x)).normalize_or_zero().into());
}

fn body_from(r: &Row, bones: &Table) -> RigidBody {
    let mut mask = 0xFFFFu16;
    for group in r.text(6).split_whitespace().filter_map(|n| n.parse::<u32>().ok()).filter(|n| (1..=16).contains(n)) {
        mask &= !(1 << (group - 1));
    }
    RigidBody {
        name: r.text(1).to_owned(),
        name_en: r.text(2).to_owned(),
        bone: bones.get(r.text(3)),
        mode: BodyMode::from_byte(r.int(4) as u8),
        group: r.int(5).clamp(0, 15) as u8,
        collision_mask: mask,
        shape: BodyShape::from_byte(r.int(7) as u8),
        size: r.floats(8),
        position: r.floats(11),
        rotation: r.radians(14),
        mass: r.float(17),
        linear_damping: r.float(18),
        angular_damping: r.float(19),
        restitution: r.float(20),
        friction: r.float(21),
    }
}

fn joint_from(r: &Row, bodies: &Table) -> Joint {
    Joint {
        name: r.text(1).to_owned(),
        name_en: r.text(2).to_owned(),
        body_a: bodies.get(r.text(3)),
        body_b: bodies.get(r.text(4)),
        kind: JointKind::from_byte(r.int(5) as u8),
        position: r.floats(6),
        rotation: r.radians(9),
        linear_lower: r.floats(12),
        linear_upper: r.floats(15),
        angular_lower: r.radians(18),
        angular_upper: r.radians(21),
        linear_spring: r.floats(24),
        angular_spring: r.floats(27),
    }
}

fn vertex_from(r: &Row, bones: &Table) -> Vertex {
    let bone = |slot: usize| bones.get(r.text(28 + slot * 2));
    let weight = |slot: usize| r.float(29 + slot * 2);
    let four = || ([bone(0), bone(1), bone(2), bone(3)], [weight(0), weight(1), weight(2), weight(3)]);
    let skinning = match r.int(27) {
        1 => Skinning::Bdef2 { bones: [bone(0), bone(1)], weight: weight(0) },
        2 => Skinning::Bdef4 { bones: four().0, weights: four().1 },
        3 => Skinning::Sdef { bones: [bone(0), bone(1)], weight: weight(0), c: r.floats(36), r0: r.floats(39), r1: r.floats(42) },
        4 => Skinning::Qdef { bones: four().0, weights: four().1 },
        _ => Skinning::Bdef1 { bone: bone(0) },
    };
    Vertex {
        position: r.floats(2),
        normal: r.floats(5),
        edge_scale: r.float(8),
        uv: r.floats(9),
        additional_uv: std::array::from_fn(|set| r.floats(11 + set * 4)),
        skinning,
    }
}

fn material_from(pmx: &mut Pmx, r: &Row) -> Material {
    let mut flags = MaterialFlags::empty();
    for (column, bit) in [
        (14, MaterialFlags::DOUBLE_SIDED),
        (15, MaterialFlags::GROUND_SHADOW),
        (16, MaterialFlags::CAST_SHADOW),
        (17, MaterialFlags::RECEIVE_SHADOW),
        (18, MaterialFlags::VERTEX_COLOR),
        (20, MaterialFlags::EDGE),
    ] {
        flags.set(bit, r.on(column));
    }
    flags.set(MaterialFlags::POINTS, r.int(19) == 1);
    flags.set(MaterialFlags::LINES, r.int(19) == 2);
    Material {
        name: r.text(1).to_owned(),
        name_en: r.text(2).to_owned(),
        diffuse: r.floats(3),
        specular: r.floats(7),
        specular_power: r.float(10),
        ambient: r.floats(11),
        flags,
        edge_size: r.float(21),
        edge_color: r.floats(22),
        texture: texture(pmx, r.text(26)),
        sphere: texture(pmx, r.text(27)),
        sphere_mode: SphereMode::from_byte(r.int(28) as u8),
        toon: toon(pmx, r.text(29)),
        memo: unescaped(r.text(30)),
        index_count: 0,
    }
}

fn empty_offsets(kind: i32) -> MorphOffsets {
    match kind {
        0 => MorphOffsets::Group(Vec::new()),
        2 => MorphOffsets::Bone(Vec::new()),
        3..=7 => MorphOffsets::Uv { channel: (kind - 3) as u8, offsets: Vec::new() },
        8 => MorphOffsets::Material(Vec::new()),
        9 => MorphOffsets::Flip(Vec::new()),
        10 => MorphOffsets::Impulse(Vec::new()),
        _ => MorphOffsets::Vertex(Vec::new()),
    }
}

/// Грани из текста: в пределах материала грань с имеющимся номером заменяется, остальные дописываются.
fn paste_faces(pmx: &mut Pmx, rows: &[Row], report: &mut Pasted) {
    let materials = Table::of(&pmx.materials, |m| &m.name);
    let mut by_material: HashMap<usize, Vec<&Row>> = HashMap::new();
    for row in rows {
        match usize::try_from(materials.get(row.text(1))) {
            Ok(material) => by_material.entry(material).or_default().push(row),
            Err(_) => report.skipped += 1,
        }
    }
    if by_material.is_empty() {
        return;
    }
    let ranges = crate::ops::material_ranges(pmx);
    let owned_end = ranges.last().map_or(0, |r| r.end);
    let mut faces = Vec::with_capacity(pmx.faces.len() + rows.len() * 3);
    for (material, range) in ranges.iter().enumerate() {
        let mut own: Vec<u32> = pmx.faces[range.clone()].to_vec();
        for row in by_material.get(&material).map_or(&[][..], Vec::as_slice) {
            let corners: [u32; 3] = std::array::from_fn(|k| u32::try_from(row.int(3 + k)).unwrap_or(0));
            match usize::try_from(row.int(2)).ok().filter(|n| (n + 1) * 3 <= own.len()) {
                Some(number) => own[number * 3..number * 3 + 3].copy_from_slice(&corners),
                None => own.extend(corners),
            }
            report.faces += 1;
        }
        pmx.materials[material].index_count = own.len() as i32;
        faces.extend(own);
    }
    // Грани, не принадлежащие ни одному материалу, остаются в хвосте списка.
    faces.extend_from_slice(&pmx.faces[owned_end.min(pmx.faces.len())..]);
    pmx.faces = faces;
}

/// Вершины из текста: вершина с имеющимся номером заменяется, остальные дописываются.
fn paste_vertex_rows(pmx: &mut Pmx, rows: Vec<Row>, report: &mut Pasted) {
    let bones = Table::of(&pmx.bones, |b| &b.name);
    for row in rows {
        let vertex = vertex_from(&row, &bones);
        match usize::try_from(row.int(1)) {
            Ok(index) if index < pmx.vertices.len() => pmx.vertices[index] = vertex,
            Ok(_) => pmx.vertices.push(vertex),
            Err(_) => {
                report.skipped += 1;
                continue;
            }
        }
        report.vertices += 1;
    }
}

/// Применить к модели только строки вершин — вставка на вкладке вершин. С `classic` неполные строки пропускаются.
pub fn paste_vertices(pmx: &mut Pmx, text: &str, classic: bool) -> Pasted {
    let mut report = Pasted::default();
    let mut rows: Vec<Row> = text.lines().filter_map(split).filter(|fields| fields[0] == "Vertex").map(Row).collect();
    if classic {
        report.skipped += drop_short("Vertex", &mut rows);
    }
    paste_vertex_rows(pmx, rows, &mut report);
    report
}

/// Применить текст к модели. С `only` берутся только строки этого списка и
/// его дочерние — так вставляют из буфера в список; без него — всё, включая
/// заголовок, сведения о модели, вершины и грани.
pub fn paste(pmx: &mut Pmx, text: &str, only: Option<List>) -> Pasted {
    paste_by(pmx, text, only, false)
}

/// То же по правилам PMX Editor: из строк заголовка и сведений о модели действует последняя, заголовок всегда
/// ставит версию 2.1, дочерние строки действуют, только
/// если в тексте есть и строки их владельцев, неполные строки пропускаются, а оси костей выравниваются. После
/// вставки в список костей ни одна не считается раньше своего предка.
pub fn paste_classic(pmx: &mut Pmx, text: &str, only: Option<List>) -> Pasted {
    let report = paste_by(pmx, text, only, true);
    if only == Some(List::Bones) {
        crate::ops::classic::raise_layers(pmx);
    }
    report
}

/// То же, но уровни костей остаются какими были: так читаются строки из `.psk`.
pub fn paste_skeleton(pmx: &mut Pmx, text: &str, only: List) -> Pasted {
    paste_by(pmx, text, Some(only), true)
}

/// Строки владельцев и строки, которые без них ничего не значат.
const OWNERS: [(List, &str, &[&str]); 5] = [
    (List::Bones, "Bone", &["IKLink"]),
    (List::Materials, "Material", &["Face"]),
    (List::Morphs, "Morph", &["VertexMorph", "UVMorph", "BoneMorph", "ImpulseMorph", "MaterialMorph", "GroupMorph"]),
    (List::Frames, "Node", &["NodeItem"]),
    (List::SoftBodies, "SoftBody", &["SoftBodyAnchor", "SoftBodyPin"]),
];

/// Сколько полей, считая метку, нужно строке каждого вида.
const WIDTHS: [(&str, usize); 21] = [
    ("Header", 4),
    ("ModelInfo", 5),
    ("Vertex", 45),
    ("Face", 6),
    ("Material", 31),
    ("Bone", 40),
    ("IKLink", 10),
    ("Morph", 5),
    ("VertexMorph", 6),
    ("UVMorph", 7),
    ("BoneMorph", 9),
    ("ImpulseMorph", 10),
    ("MaterialMorph", 32),
    ("GroupMorph", 4),
    ("Node", 3),
    ("NodeItem", 4),
    ("Body", 22),
    ("Joint", 30),
    ("SoftBody", 40),
    ("SoftBodyAnchor", 5),
    ("SoftBodyPin", 3),
];

/// Убрать строки, где полей меньше, чем нужно. Возвращает, сколько их было.
fn drop_short(tag: &str, rows: &mut Vec<Row>) -> usize {
    let width = WIDTHS.iter().find(|(name, _)| *name == tag).map_or(0, |(_, width)| *width);
    let before = rows.len();
    rows.retain(|row| row.0.len() >= width);
    before - rows.len()
}

fn paste_by(pmx: &mut Pmx, text: &str, only: Option<List>, classic: bool) -> Pasted {
    let mut by_tag: HashMap<String, Vec<Row>> = HashMap::new();
    for fields in text.lines().filter_map(split) {
        by_tag.entry(fields[0].clone()).or_default().push(Row(fields));
    }
    let wanted = |list: List| only.is_none_or(|o| o == list);
    let mut report = Pasted::default();
    // Сколько наборов UV было в модели до строки заголовка.
    let mut declared = 0;
    if classic {
        for (_, owner, children) in OWNERS.iter().filter(|(list, ..)| wanted(*list)) {
            if !by_tag.contains_key(*owner) {
                report.skipped += children.iter().filter_map(|tag| by_tag.remove(*tag)).map(|rows| rows.len()).sum::<usize>();
            }
        }
        report.skipped += by_tag.iter_mut().map(|(tag, rows)| drop_short(tag, rows)).sum::<usize>();
    }
    let mut take = |tag: &str| by_tag.remove(tag).unwrap_or_default();
    // Строки без имени объектом не становятся.
    let named = |rows: Vec<Row>, report: &mut Pasted| -> Vec<Row> {
        let (good, bad): (Vec<Row>, Vec<Row>) = rows.into_iter().partition(|r| !r.text(1).is_empty());
        report.skipped += bad.len();
        good
    };

    if only.is_none() {
        // Старый редактор применял такие строки по очереди: действует последняя, которая разобралась.
        let (headers, mut infos) = (take("Header"), take("ModelInfo"));
        if classic {
            let before = infos.len();
            infos.retain(|row| unescapes(row.text(3)) && unescapes(row.text(4)));
            report.skipped += before - infos.len();
        }
        if let Some(row) = if classic { headers.last() } else { headers.first() } {
            declared = pmx.header.additional_uv_count;
            let version = row.float(1);
            if classic {
                pmx.header.version = 2.1;
            } else if version == 2.0 || version == 2.1 {
                pmx.header.version = version;
            }
            pmx.header.encoding = if row.int(2) == 1 { Encoding::Utf8 } else { Encoding::Utf16Le };
            match u8::try_from(row.int(3)) {
                Ok(count @ 0..=4) => pmx.header.additional_uv_count = count,
                // Вместо негодного числа — то, с которого начинается новый заголовок.
                _ if classic => pmx.header.additional_uv_count = 0,
                _ => {}
            }
        }
        if let Some(row) = if classic { infos.last() } else { infos.first() } {
            pmx.info = ModelInfo {
                name: row.text(1).to_owned(),
                name_en: row.text(2).to_owned(),
                comment: unescaped(row.text(3)),
                comment_en: unescaped(row.text(4)),
            };
        }
    }

    if wanted(List::Bones) {
        let rows = named(take("Bone"), &mut report);
        let mut table = Table::of(&pmx.bones, |b| &b.name);
        // Сначала все имена получают номера: кость может ссылаться на ту, что стоит в тексте ниже.
        let targets: Vec<usize> = rows.iter().map(|r| table.reserve(r.text(1))).collect();
        let mut made: Vec<(usize, Bone)> = targets.into_iter().zip(rows.iter().map(|r| bone_from(r, &table))).collect();
        if classic {
            made.iter_mut().for_each(|(_, bone)| align_axes(bone));
        }
        place(&mut pmx.bones, List::Bones, made, |_, _| {}, &mut report);
        for row in take("IKLink") {
            let (parent, link) = (table.get(row.text(1)), table.get(row.text(2)));
            let Some(bone) = usize::try_from(parent).ok().and_then(|i| pmx.bones.get_mut(i)).filter(|_| link >= 0) else {
                report.skipped += 1;
                continue;
            };
            let angles: [f32; 6] = row.radians(4);
            let limit = row.on(3).then_some(IkLimit { lower: [angles[0], angles[2], angles[4]], upper: [angles[1], angles[3], angles[5]] });
            match bone.ik.links.iter_mut().find(|l| l.bone == link) {
                Some(existing) => existing.limit = limit,
                None => bone.ik.links.push(IkLink { bone: link, limit }),
            }
            report.details += 1;
        }
    }

    if only.is_none() {
        // Заголовок может назвать меньше наборов UV, чем занято: числа у прежних вершин и у строк текста остаются.
        let used = |v: &Vertex| v.additional_uv.iter().rposition(|uv| *uv != [0.0; 4]).map_or(0, |set| set as u8 + 1);
        let before = pmx.vertices.iter().map(used).max().unwrap_or(0).min(declared);
        let rows = take("Vertex");
        let bones = Table::of(&pmx.bones, |b| &b.name);
        let pasted = rows.iter().map(|row| used(&vertex_from(row, &bones))).max().unwrap_or(0);
        if classic {
            pmx.header.additional_uv_count = pmx.header.additional_uv_count.max(before).max(pasted);
        }
        paste_vertex_rows(pmx, rows, &mut report);
    }

    if wanted(List::Bodies) {
        let rows = named(take("Body"), &mut report);
        let bones = Table::of(&pmx.bones, |b| &b.name);
        let mut table = Table::of(&pmx.rigid_bodies, |b| &b.name);
        let made = rows.iter().map(|r| (table.reserve(r.text(1)), body_from(r, &bones))).collect();
        place(&mut pmx.rigid_bodies, List::Bodies, made, |_, _| {}, &mut report);
    }

    if wanted(List::Joints) {
        let rows = named(take("Joint"), &mut report);
        let bodies = Table::of(&pmx.rigid_bodies, |b| &b.name);
        let mut table = Table::of(&pmx.joints, |j| &j.name);
        let made = rows.iter().map(|r| (table.reserve(r.text(1)), joint_from(r, &bodies))).collect();
        place(&mut pmx.joints, List::Joints, made, |_, _| {}, &mut report);
    }

    if wanted(List::Materials) {
        let rows = named(take("Material"), &mut report);
        let mut table = Table::of(&pmx.materials, |m| &m.name);
        let made: Vec<(usize, Material)> = rows.iter().map(|r| (table.reserve(r.text(1)), material_from(pmx, r))).collect();
        // Заменённый материал сохраняет свои грани.
        place(&mut pmx.materials, List::Materials, made, |old, new| new.index_count = old.index_count, &mut report);
        paste_faces(pmx, &take("Face"), &mut report);
    }

    if wanted(List::Morphs) {
        let rows = named(take("Morph"), &mut report);
        let mut table = Table::of(&pmx.morphs, |m| &m.name);
        let made = rows
            .iter()
            .map(|r| {
                let morph = Morph {
                    name: r.text(1).to_owned(),
                    name_en: r.text(2).to_owned(),
                    panel: MorphPanel::from_byte(r.int(3) as u8),
                    offsets: empty_offsets(r.int(4)),
                };
                (table.reserve(r.text(1)), morph)
            })
            .collect();
        place(&mut pmx.morphs, List::Morphs, made, |_, _| {}, &mut report);
        let bones = Table::of(&pmx.bones, |b| &b.name);
        let bodies = Table::of(&pmx.rigid_bodies, |b| &b.name);
        let materials = Table::of(&pmx.materials, |m| &m.name);
        for tag in ["VertexMorph", "UVMorph", "BoneMorph", "ImpulseMorph", "MaterialMorph", "GroupMorph"] {
            for r in take(tag) {
                let parent = usize::try_from(table.get(r.text(1))).ok().and_then(|i| pmx.morphs.get_mut(i));
                // Строка годится только морфу своего вида.
                let fits = match (parent, tag) {
                    (Some(Morph { offsets: MorphOffsets::Vertex(offsets), .. }), "VertexMorph") => {
                        offsets.push(VertexOffset { vertex: r.int(2).max(0) as u32, offset: r.floats(3) });
                        true
                    }
                    (Some(Morph { offsets: MorphOffsets::Uv { offsets, .. }, .. }), "UVMorph") => {
                        offsets.push(UvOffset { vertex: r.int(2).max(0) as u32, offset: r.floats(3) });
                        true
                    }
                    (Some(Morph { offsets: MorphOffsets::Bone(offsets), .. }), "BoneMorph") => {
                        let [x, y, z]: [f32; 3] = r.radians(6);
                        let rotation = Quat::from_euler(EulerRot::YXZ, y, x, z).to_array();
                        offsets.push(BoneOffset { bone: bones.get(r.text(2)), translation: r.floats(3), rotation });
                        true
                    }
                    (Some(Morph { offsets: MorphOffsets::Impulse(offsets), .. }), "ImpulseMorph") => {
                        offsets.push(ImpulseOffset {
                            rigid_body: bodies.get(r.text(2)),
                            local: r.on(3),
                            velocity: r.floats(4),
                            torque: r.floats(7),
                        });
                        true
                    }
                    (Some(Morph { offsets: MorphOffsets::Material(offsets), .. }), "MaterialMorph") => {
                        offsets.push(MaterialOffset {
                            material: materials.get(r.text(2)),
                            op: MaterialOp::from_byte(r.int(3) as u8),
                            diffuse: r.floats(4),
                            specular: r.floats(8),
                            specular_power: r.float(11),
                            ambient: r.floats(12),
                            edge_size: r.float(15),
                            edge_color: r.floats(16),
                            texture: r.floats(20),
                            sphere: r.floats(24),
                            toon: r.floats(28),
                        });
                        true
                    }
                    (Some(Morph { offsets: MorphOffsets::Group(offsets) | MorphOffsets::Flip(offsets), .. }), "GroupMorph") => {
                        offsets.push(GroupOffset { morph: table.get(r.text(2)), ratio: r.float(3) });
                        true
                    }
                    _ => false,
                };
                if fits {
                    report.details += 1;
                } else {
                    report.skipped += 1;
                }
            }
        }
    }

    if wanted(List::Frames) {
        let rows = named(take("Node"), &mut report);
        let mut table = Table::of(&pmx.display_frames, |f| &f.name);
        let made = rows
            .iter()
            .map(|r| {
                let name = r.text(1).to_owned();
                // Системных рамок две, и узнаются они по именам.
                let special = (name == "Root" || name == "表情") && !pmx.display_frames.iter().any(|f| f.special && f.name == name);
                (table.reserve(&name), DisplayFrame { name, name_en: r.text(2).to_owned(), special, items: Vec::new() })
            })
            .collect();
        // Системная рамка остаётся системной и при своём имени: меняется только содержимое.
        let keep = |old: &DisplayFrame, new: &mut DisplayFrame| {
            if old.special {
                (new.name, new.name_en, new.special) = (old.name.clone(), old.name_en.clone(), true);
            }
        };
        place(&mut pmx.display_frames, List::Frames, made, keep, &mut report);
        let bones = Table::of(&pmx.bones, |b| &b.name);
        let morphs = Table::of(&pmx.morphs, |m| &m.name);
        for r in take("NodeItem") {
            let item = match r.int(2) {
                0 => Some(FrameItem::Bone(bones.get(r.text(3)))),
                1 => Some(FrameItem::Morph(morphs.get(r.text(3)))),
                _ => None,
            }
            .filter(|item| !matches!(item, FrameItem::Bone(NONE) | FrameItem::Morph(NONE)));
            let frame = usize::try_from(table.get(r.text(1))).ok().and_then(|i| pmx.display_frames.get_mut(i));
            match (frame, item) {
                (Some(frame), Some(item)) if !frame.items.contains(&item) => {
                    frame.items.push(item);
                    report.details += 1;
                }
                _ => report.skipped += 1,
            }
        }
    }
    if wanted(List::SoftBodies) {
        let rows = named(take("SoftBody"), &mut report);
        let materials = Table::of(&pmx.materials, |m| &m.name);
        let bodies = Table::of(&pmx.rigid_bodies, |b| &b.name);
        let mut table = Table::of(&pmx.soft_bodies, |b| &b.name);
        let made = rows.iter().map(|r| (table.reserve(r.text(1)), soft_body_from(r, &materials))).collect();
        place(&mut pmx.soft_bodies, List::SoftBodies, made, |_, _| {}, &mut report);
        for (tag, pin) in [("SoftBodyAnchor", false), ("SoftBodyPin", true)] {
            for r in take(tag) {
                let Some(body) = usize::try_from(table.get(r.text(1))).ok().and_then(|i| pmx.soft_bodies.get_mut(i)) else {
                    report.skipped += 1;
                    continue;
                };
                if pin {
                    body.pins.push(r.int(2).max(0) as u32);
                } else {
                    body.anchors.push(SoftBodyAnchor { rigid_body: bodies.get(r.text(2)), vertex: r.int(3).max(0) as u32, near: r.on(4) });
                }
                report.details += 1;
            }
        }
    }
    report
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_are_split_the_way_the_original_does() {
        assert_eq!(split(";Bone,имя"), None);
        assert_eq!(split("   "), None);
        let fields = split(r#"Bone, "a,b" ,"say ""hi""",1.5,,"#).unwrap();
        assert_eq!(fields, ["Bone", "a,b", "say \"hi\"", "1.5", "", ""]);
        assert_eq!(split(r#"Body,"",0"#).unwrap(), ["Body", "", "0"]);
        assert_eq!(split("Joint,1 2 16 ,x").unwrap(), ["Joint", "1 2 16", "x"]);
    }

    /// Запись чисел у .NET: семь цифр и степень, но не в ущерб самому числу.
    #[test]
    fn numbers_look_like_the_ones_of_the_original() {
        for (value, text) in [
            (0.0, "0"),
            (-0.0, "0"),
            (1.0, "1"),
            (-12.5, "-12.5"),
            (100.0, "100"),
            (0.1, "0.1"),
            (0.0001, "0.0001"),
            (0.000_123, "0.000123"),
            (0.00001, "1E-05"),
            (-0.000_012_5, "-1.25E-05"),
            (1e-12, "1E-12"),
            (1_234_567.0, "1234567"),
            (1e7, "1E+07"),
            (1.5e10, "1.5E+10"),
            (1.0 / 3.0, "0.33333334"),
        ] {
            assert_eq!(number(value), text);
            assert_eq!(text.parse::<f32>().unwrap(), value);
        }
        let mut out = Vec::new();
        degrees(&mut out, &[90.0, -45.0, 30.0, 2.0, 0.1].map(f32::to_radians));
        assert_eq!(out, ["90", "-45", "30", "2", "0.1"]);
    }

    #[test]
    fn multiline_text_survives_escaping() {
        let text = "Строка 1.\r\nСтрока (2) #3\t\\ конец";
        let written = escaped(text);
        assert!(!written.contains('\n') && written.contains("\\r\\n") && written.contains("\\ "));
        assert_eq!(unescaped(&split(&format!("ModelInfo,{written}")).unwrap()[1]), text);
    }

    #[test]
    fn a_body_row_matches_the_original_format() {
        let mut pmx = Pmx::default();
        pmx.bones.push(Bone { name: "頭".into(), ..Bone::default() });
        pmx.rigid_bodies.push(RigidBody {
            name: "髪, \"左\"".into(),
            bone: 0,
            group: 2,
            collision_mask: !(1 | 1 << 15),
            shape: BodyShape::Capsule,
            size: [0.5, 2.0, 0.0],
            rotation: [std::f32::consts::FRAC_PI_2, 0.0, 0.0],
            mode: BodyMode::Dynamic,
            ..RigidBody::default()
        });
        let text = rows(&pmx, List::Bodies, &[0, 7]);
        let lines: Vec<&str> = text.split("\r\n").collect();
        assert_eq!(lines[0], H_BODY);
        assert_eq!(lines[1], "Body,\"髪, \"\"左\"\"\",\"\",\"頭\",1,2,1 16 ,2,0.5,2,0,0,0,0,90,0,0,1,0.5,0.5,0,0.5");
        assert_eq!(lines.len(), 3, "текст кончается переводом строки");

        // Вставка того же текста заменяет одноимённое тело и ничего не меняет.
        let before = pmx.clone();
        let report = paste(&mut pmx, &text, Some(List::Bodies));
        assert_eq!((report.replaced, report.added, report.touched(List::Bodies)), (1, 0, &[0][..]));
        assert_eq!(pmx, before);
    }
}
