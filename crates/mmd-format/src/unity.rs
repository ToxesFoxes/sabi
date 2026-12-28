//! Материалы Unity рядом с моделью.
//!
//! Программы, достающие модели из игр на Unity, кладут в FBX одни имена материалов, а сами
//! материалы — отдельными файлами: `Materials/имя.json` и картинки в `Textures`.

use std::collections::HashMap;
use std::path::Path;

use serde_json::Value;

use crate::pmx::{NONE, Pmx};

const PICTURES: [&str; 6] = ["png", "tga", "dds", "bmp", "jpg", "jpeg"];
/// Основная картинка: имя зависит от того, какими шейдерами пользуется игра.
const MAIN: [&str; 3] = ["_MainTex", "_BaseMap", "_BaseColorMap"];
const COLOR: [&str; 2] = ["_Color", "_BaseColor"];

/// Файлы папки модели и названных папок в ней: имя без расширения строчными буквами → путь от модели.
/// Имена из описаний только ищутся среди них, поэтому увести за пределы папки не могут.
fn files(root: &Path, folders: &[&str], kinds: &[&str]) -> HashMap<String, String> {
    let mut found = HashMap::new();
    let list = |folder: &Path| -> Vec<(String, bool)> {
        let mut names: Vec<_> = std::fs::read_dir(folder)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| Some((e.file_name().into_string().ok()?, e.path().is_dir())))
            .collect();
        names.sort();
        names
    };
    let own = list(root);
    let inner = own.iter().filter(|(name, folder)| *folder && folders.iter().any(|f| f.eq_ignore_ascii_case(name)));
    let places = inner.map(|(name, _)| (root.join(name), format!("{name}\\"))).chain([(root.to_owned(), String::new())]);
    for (place, prefix) in places {
        for (name, _) in list(&place).iter().filter(|(_, folder)| !folder) {
            let Some((stem, kind)) = name.rsplit_once('.') else { continue };
            if kinds.iter().any(|k| k.eq_ignore_ascii_case(kind)) {
                found.entry(stem.to_lowercase()).or_insert_with(|| format!("{prefix}{name}"));
            }
        }
    }
    found
}

/// Дать материалам без картинки картинку, цвет и прозрачность из описаний Unity.
pub(crate) fn dress(pmx: &mut Pmx, root: &Path, notes: &mut Vec<String>) {
    if pmx.materials.iter().all(|m| m.texture != NONE) {
        return;
    }
    let sheets = files(root, &["Materials", "Material"], &["json"]);
    if sheets.is_empty() {
        return;
    }
    let pictures = files(root, &["Textures", "Texture", "Texture2D"], &PICTURES);
    let (mut dressed, mut missing, mut tiled) = (0, Vec::new(), Vec::new());
    for material in pmx.materials.iter_mut().filter(|m| m.texture == NONE) {
        let Some(sheet) = sheets.get(&material.name.to_lowercase()) else { continue };
        let Ok(text) = std::fs::read_to_string(root.join(sheet.replace('\\', "/"))) else { continue };
        let Ok(sheet) = serde_json::from_str::<Value>(text.trim_start_matches('\u{feff}')) else { continue };
        let saved = &sheet["m_SavedProperties"];
        let Some((map, name)) = MAIN.iter().find_map(|key| {
            let map = &saved["m_TexEnvs"][*key];
            map["m_Texture"]["Name"].as_str().filter(|n| !n.is_empty()).map(|n| (map, n))
        }) else {
            continue;
        };
        let Some(picture) = pictures.get(&name.to_lowercase()) else {
            missing.push(name.to_owned());
            continue;
        };
        let at = pmx.textures.iter().position(|t| t == picture).unwrap_or_else(|| {
            pmx.textures.push(picture.clone());
            pmx.textures.len() - 1
        });
        material.texture = at as i32;
        dressed += 1;
        // Без цвета в описании картинка показывается как есть.
        let color = COLOR.iter().map(|key| &saved["m_Colors"][*key]).find(|c| c.is_object());
        let part = |key: &str| color.and_then(|c| c[key].as_f64()).map_or(1.0, |v| v.clamp(0.0, 1.0) as f32);
        let color = [part("r"), part("g"), part("b")];
        // Прозрачность цвета действует лишь у шейдеров, которые смешивают материал с тем, что под ним.
        let blended = saved["m_Floats"]["_DstBlend"].as_f64().is_some_and(|v| v != 0.0);
        material.diffuse = [color[0], color[1], color[2], if blended { part("a") } else { 1.0 }];
        material.ambient = color.map(|v| v * 0.5);
        let is = |key: &str, plain: f64| ["X", "Y"].iter().all(|axis| map[key][*axis].as_f64().is_none_or(|v| (v - plain).abs() < 1e-6));
        if !is("m_Scale", 1.0) || !is("m_Offset", 0.0) {
            tiled.push(material.name.clone());
        }
    }
    if dressed > 0 {
        notes.push(format!("картинки подключены по описаниям материалов рядом с моделью: {dressed}"));
    }
    if !missing.is_empty() {
        missing.sort();
        missing.dedup();
        notes.push(format!("рядом с моделью нет картинок: {}", missing.join(", ")));
    }
    if !tiled.is_empty() {
        notes.push(format!("повтор и сдвиг картинки не перенесены у материалов: {}", tiled.join(", ")));
    }
}
