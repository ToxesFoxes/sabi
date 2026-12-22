//! Поиск пропавших текстур: путь в модели ведёт в никуда, а сам файл лежит
//! рядом в другой папке или с другим расширением.

use std::path::{Path, PathBuf};

use mmd_format::pmx::Pmx;

/// Глубже и больше этого папка модели не просматривается.
const DEPTH: usize = 5;
const FILES: usize = 20_000;

fn walk(folder: &Path, depth: usize, found: &mut Vec<PathBuf>) {
    let mut entries: Vec<PathBuf> = std::fs::read_dir(folder).into_iter().flatten().flatten().map(|e| e.path()).collect();
    entries.sort();
    for path in entries {
        if found.len() >= FILES {
            return;
        }
        if !path.is_dir() {
            found.push(path);
        } else if depth < DEPTH {
            walk(&path, depth + 1, found);
        }
    }
}

fn parts(path: &str) -> Vec<String> {
    path.split(['\\', '/']).filter(|p| !p.is_empty() && *p != ".").map(str::to_lowercase).collect()
}

/// Для каждой текстуры без файла — её номер и путь к найденному. Стандартные
/// toon-текстуры MMD лежат не у модели, их отсутствие нормально.
pub fn find(pmx: &Pmx, folder: &Path) -> Vec<(usize, String)> {
    let standard = |name: &str| name.len() == 10 && name.starts_with("toon") && name.ends_with(".bmp");
    let missing: Vec<(usize, Vec<String>)> = pmx
        .textures
        .iter()
        .enumerate()
        .filter(|(_, path)| !path.is_empty() && !folder.join(path.replace('\\', "/")).is_file())
        .map(|(i, path)| (i, parts(path)))
        .filter(|(_, path)| path.last().is_some_and(|name| !standard(name)))
        .collect();
    if missing.is_empty() {
        return Vec::new();
    }
    let mut files = Vec::new();
    walk(folder, 0, &mut files);
    let files: Vec<(String, Vec<String>)> = files
        .iter()
        .filter_map(|f| f.strip_prefix(folder).ok()?.to_str().map(|f| (f.replace('/', "\\"), parts(f))))
        .filter(|(_, path)| {
            let picture = ["bmp", "png", "jpg", "jpeg", "tga", "dds", "gif", "sph", "spa"];
            path.last().and_then(|name| name.rsplit_once('.')).is_some_and(|(_, e)| picture.contains(&e))
        })
        .collect();
    let stem = |name: &String| name.rsplit_once('.').map_or(name.clone(), |(stem, _)| stem.to_owned());
    // Сфера и обычная картинка с одним именем — разные вещи.
    let sphere = |name: &String| name.ends_with(".sph") || name.ends_with(".spa");
    missing
        .into_iter()
        .filter_map(|(index, wanted)| {
            let name = wanted.last()?;
            let score = |path: &Vec<String>| {
                let have = path.last()?;
                let exact = have == name;
                if !exact && (stem(have) != stem(name) || sphere(have) != sphere(name)) {
                    return None;
                }
                let shared = wanted.iter().rev().skip(1).zip(path.iter().rev().skip(1)).take_while(|(a, b)| a == b).count();
                Some((exact, shared, std::cmp::Reverse(path.len())))
            };
            let best = files.iter().rev().filter_map(|(text, path)| Some((score(path)?, text))).max_by_key(|(score, _)| *score)?;
            Some((index, best.1.clone()))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_moved_texture_is_found_by_its_name() {
        let folder = std::env::temp_dir().join(format!("pmx-lost-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        for file in ["tex/Face.PNG", "old/deep/face.png", "tex/body.png", "tex/metal.sph", "note.txt", "here.png"] {
            let path = folder.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, b"x").unwrap();
        }
        let names = ["C:\\work\\tex\\face.png", "body.tga", "metal.bmp", "note.txt", "here.png", "toon03.bmp", "", "none.png"];
        let pmx = Pmx { textures: names.map(String::from).to_vec(), ..Pmx::default() };
        assert_eq!(find(&pmx, &folder), [(0, "tex\\Face.PNG".to_owned()), (1, "tex\\body.png".to_owned())]);
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
