//! Проекты MMD: настоящие файлы должны пережить чтение и запись байт в байт.

use std::path::{Path, PathBuf};

use mmd_format::pmm::{Keys, MorphKey, Pmm, is_pmm};

fn projects(folder: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            if path.file_name().is_none_or(|n| n != "target" && n != ".git" && n != "scratchpad") {
                projects(&path, out);
            }
        } else if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("pmm")) {
            out.push(path);
        }
    }
}

/// Файлы лежат рядом с репозиторием и в него не входят: без них проверка пропускается.
#[test]
fn real_projects_survive_reading_and_writing() {
    let mut found = Vec::new();
    projects(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.."), &mut found);
    let mut keys = 0;
    for path in &found {
        let bytes = std::fs::read(path).unwrap();
        if !is_pmm(&bytes) || !bytes.starts_with(b"Polygon Movie maker 0002") {
            println!("пропущен: {}", path.display());
            continue;
        }
        let pmm = Pmm::from_bytes(&bytes).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        assert!(pmm.to_bytes() == bytes, "{} изменился", path.display());
        assert!(pmm.tail.is_some(), "{}: конец файла не разобран", path.display());
        assert!(pmm.trailing.len() <= 1 + 5 * 256, "{}: осталось лишних байт: {}", path.display(), pmm.trailing.len());
        assert!((1..=20_000).contains(&pmm.layout.width), "{}: ширина {}", path.display(), pmm.layout.width);
        for model in &pmm.models {
            assert!(model.path.text().to_lowercase().contains(".pm"), "{}: путь модели {}", path.display(), model.path.text());
            let chains = model.bone_keys.chains();
            let total: usize = chains.iter().map(Vec::len).sum();
            assert_eq!(total, model.bone_keys.initial.len() + model.bone_keys.more.len(), "{}: цепочки потеряли ключи", path.display());
            for (_, key) in chains.iter().flatten() {
                let length: f32 = key.rotation.iter().map(|v| v * v).sum();
                assert!((length - 1.0).abs() < 0.01, "{}: поворот {:?}", path.display(), key.rotation);
            }
            assert_eq!(Keys::link(chains.clone()).chains(), chains, "дорожки собираются обратно");
            keys += total;
        }
    }
    println!("проектов: {}, ключей костей: {keys}", found.len());
}

#[test]
fn tracks_become_chains_and_back() {
    let key = |weight| MorphKey { weight, selected: 0 };
    let tracks = vec![vec![(0, key(0.0)), (10, key(1.0)), (30, key(0.5))], vec![(0, key(0.2))], vec![(0, key(0.0)), (5, key(0.7))]];
    let keys = Keys::link(tracks.clone());
    assert_eq!((keys.initial.len(), keys.more.len()), (3, 3));
    assert_eq!(keys.more.iter().map(|(n, _)| *n).collect::<Vec<_>>(), [3, 4, 5], "номера идут подряд после начальных");
    assert_eq!(keys.chains(), tracks);
}

#[test]
fn a_broken_project_is_an_error_not_a_crash() {
    assert!(Pmm::from_bytes(b"Vocaloid").is_err());
    let mut bytes = Pmm::magic().to_vec();
    bytes.extend([0xFF; 200]);
    assert!(Pmm::from_bytes(&bytes).is_err());
    assert!(Pmm::from_bytes(b"Polygon Movie maker 0001\0\0\0\0\0\0\0\0\0\0\0\0").unwrap_err().message.contains("старой версией"));
}
