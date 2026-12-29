//! «Доработка модели»: английские имена, картинки теней и физика из другой модели. Меняется копия в проекте, не файл.

use std::collections::HashMap;
use std::path::Path;

use mmd_format::pmx::Pmx;
use mmd_scene::Asset;

use crate::app::App;

/// Изменить модель, которую правят. Кости и морфы должны остаться на своих местах: на них стоят ключи.
pub fn change(app: &mut App, change: impl FnOnce(&mut Pmx)) {
    let Some(asset) = app.studio.model().map(|m| m.asset.clone()) else { return };
    let mut pmx = asset.pmx.clone();
    change(&mut pmx);
    debug_assert!(pmx.bones.len() == asset.pmx.bones.len() && pmx.morphs.len() == asset.pmx.morphs.len());
    let changed = Asset::new(asset.path.clone(), pmx);
    app.studio.edit(|s| {
        if let Some(m) = s.model_mut() {
            m.name_en.clone_from(&changed.pmx.info.name_en);
            m.asset = changed;
        }
    });
    app.enhanced = true;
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

/// Заменить общую картинку теней с этим номером своим файлом.
pub fn set_toon(app: &mut App, number: u8, file: &Path) {
    let path = file.display().to_string();
    change(app, |pmx| {
        let index = pmx.textures.iter().position(|t| *t == path).unwrap_or_else(|| {
            pmx.textures.push(path);
            pmx.textures.len() - 1
        });
        for material in &mut pmx.materials {
            if material.toon == mmd_format::pmx::Toon::Shared(number) {
                material.toon = mmd_format::pmx::Toon::Texture(index as i32);
            }
        }
    });
}
