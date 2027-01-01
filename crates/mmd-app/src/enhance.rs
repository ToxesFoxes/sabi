//! «Доработка модели»: английские имена, картинки теней и физика из другой модели. Меняется копия в проекте, не файл.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use mmd_format::pmx::Pmx;

use crate::app::App;

/// Изменить модель, которую правят. Кости и морфы должны остаться на своих местах: на них стоят ключи.
pub fn change(app: &mut App, change: impl FnOnce(&mut Pmx)) {
    let Some(asset) = app.studio.model().map(|m| m.asset.clone()) else { return };
    let mut pmx = asset.pmx.clone();
    change(&mut pmx);
    debug_assert!(pmx.bones.len() == asset.pmx.bones.len() && pmx.morphs.len() == asset.pmx.morphs.len());
    let same_bodies = (&pmx.rigid_bodies, &pmx.joints) == (&asset.pmx.rigid_bodies, &asset.pmx.joints);
    let changed = asset.changed(pmx);
    app.studio.edit(|s| {
        if let Some(m) = s.model_mut() {
            m.name_en.clone_from(&changed.pmx.info.name_en);
            m.asset = changed;
        }
    });
    app.enhanced = true;
    // Имена и картинки MMD меняет на ходу: волосы и одежда остаются, где были.
    if same_bodies && app.is_legacy() {
        return;
    }
    app.stage.reset();
    app.jump = true;
}

/// Взять тела и соединения из другой модели; кости находятся по именам.
pub fn take_physics(app: &mut App, path: &Path) {
    let other = match mmd_format::open_model(path) {
        Ok(opened) => opened.pmx,
        Err(e) => return app.fail(e.to_string()),
    };
    let Some(own) = app.studio.model().map(|m| m.asset.clone()) else { return };
    let names: HashMap<&str, i32> = own.pmx.bones.iter().zip(0..).map(|(b, i)| (b.name.as_str(), i)).collect();
    let mut bodies = other.rigid_bodies.clone();
    for body in &mut bodies {
        let name = usize::try_from(body.bone).ok().and_then(|b| other.bones.get(b)).map(|b| b.name.as_str());
        body.bone = name.and_then(|n| names.get(n)).copied().unwrap_or(-1);
    }
    let count = bodies.len();
    change(app, |pmx| (pmx.rigid_bodies, pmx.joints) = (bodies, other.joints));
    app.say(t!("тел взято из модели: {}", count));
}

/// Напоминание MMD после «ОК»: файл модели от правки не изменился.
pub fn remind(app: &mut App) {
    if app.is_legacy() {
        app.inform(t!("доработка модели"), t!("Сохраните итог правки как новую модель: «сохранить доработанную модель»."));
    }
}

/// Заменить общие картинки теней с этими номерами своими файлами.
pub fn set_toons(app: &mut App, files: &[(u8, PathBuf)]) {
    use mmd_format::pmx::Toon;
    let Some(own) = app.studio.model().map(|m| m.id) else { return };
    // Уже заменённую картинку меняют снова: общей её больше не называет ни один материал.
    let before: Vec<Option<PathBuf>> = files.iter().map(|(n, path)| app.toons.insert((own, *n), path.clone())).collect();
    change(app, |pmx| {
        let mut moves = Vec::new();
        for ((number, path), before) in files.iter().zip(before) {
            let path = path.display().to_string();
            let old = before.and_then(|b| pmx.textures.iter().position(|t| Path::new(t) == b));
            let new = pmx.textures.iter().position(|t| *t == path).unwrap_or_else(|| {
                pmx.textures.push(path);
                pmx.textures.len() - 1
            });
            moves.push((Toon::Shared(*number), new));
            moves.extend(old.map(|old| (Toon::Texture(old as i32), new)));
        }
        for material in &mut pmx.materials {
            if let Some((_, new)) = moves.iter().find(|(from, _)| *from == material.toon) {
                material.toon = Toon::Texture(*new as i32);
            }
        }
    });
}
