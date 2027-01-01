//! Что программа помнит между запусками.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Два вида окна.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Look {
    /// Как в MMD: те же места и подписи.
    #[default]
    Legacy,
    Modern,
}

/// Где стояло окно программы, в точках экрана.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Place {
    pub at: [f32; 2],
    pub size: [f32; 2],
    pub maximized: bool,
}

impl Place {
    /// Где окно теперь, если в прошлый раз оно было в `old`. Развёрнутое помнит прежний размер, а свёрнутое и
    /// полноэкранное — всё прежнее.
    pub(crate) fn of(window: &eframe::egui::ViewportInfo, old: Option<Self>) -> Option<Self> {
        let (Some(outer), Some(inner)) = (window.outer_rect, window.inner_rect) else { return old };
        if window.minimized == Some(true) || window.fullscreen == Some(true) {
            return old;
        }
        let maximized = window.maximized == Some(true);
        let now = Self { at: outer.min.into(), size: inner.size().into(), maximized };
        Some(old.filter(|_| maximized).map_or(now, |old| Self { maximized, ..old }))
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub language: String,
    /// На каком языке программа была до английского: туда возвращает пункт меню.
    pub other_language: String,
    pub look: Look,
    pub recent: Vec<PathBuf>,
    /// Последняя папка каждого рода файлов.
    pub folders: BTreeMap<String, PathBuf>,
    /// Открывать каждый раз прошлую папку, а не ту, что рядом с программой.
    pub same_folder: bool,
    /// Цвета прежнего вида в порядке файла `Data\color.txt`; пусто — обычные цвета MMD.
    pub colors: Vec<[u8; 3]>,
    /// Доля ширины окна под левой частью в прежнем виде.
    pub split: f32,
    pub volume: f32,
    pub sound_with_frame: bool,
    pub sound_off: bool,
    pub auto_curve: bool,
    pub antialias: bool,
    pub mipmap: bool,
    /// «Fshadow»: карта теней вдвое подробнее.
    pub fine_shadow: bool,
    pub save_cpu: bool,
    pub physics_play: bool,
    pub accent: [u8; 3],
    pub dark: bool,
    pub scale: f32,
    /// «Auto Reload» и «Auto Save Mapping File» из меню MMEffect.
    pub effects_reload: bool,
    pub effects_save: bool,
    /// «Skip Device Validation»: не спрашивать видеокарту, возьмётся ли она за технику эффекта.
    pub effects_unchecked: bool,
    /// Расположение панелей нового вида.
    #[serde(deserialize_with = "crate::layouts::Layouts::read")]
    pub layouts: crate::layouts::Layouts,
    pub window: Option<Place>,
    /// Размер картинки прежнего вида.
    pub screen: [u32; 2],
    /// Прежний вид: открыто ли отдельное окно и стоит ли оно поверх других.
    pub separate: bool,
    pub on_top: bool,
    /// Где отдельное окно прежнего вида стояло в последний раз.
    pub apart: Option<Place>,
    /// Окно «Что нового в этой программе» уже показывали.
    pub welcomed: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            language: "ru".into(),
            other_language: "ru".into(),
            look: Look::Legacy,
            recent: Vec::new(),
            folders: BTreeMap::new(),
            same_folder: true,
            colors: Vec::new(),
            split: 350.0 / 1280.0,
            volume: 1.0,
            sound_with_frame: false,
            sound_off: false,
            auto_curve: true,
            antialias: true,
            mipmap: true,
            fine_shadow: false,
            save_cpu: false,
            physics_play: false,
            accent: [61, 123, 255],
            dark: true,
            scale: 1.0,
            effects_reload: true,
            effects_save: true,
            effects_unchecked: false,
            layouts: Default::default(),
            window: None,
            screen: [640, 360],
            separate: false,
            on_top: false,
            apart: None,
            welcomed: false,
        }
    }
}

impl Settings {
    pub fn default_path() -> Option<PathBuf> {
        let base =
            std::env::var_os("APPDATA").map(PathBuf::from).or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".config")))?;
        Some(base.join("Sabi").join("dance.json"))
    }

    pub fn load(path: &Path) -> Self {
        std::fs::read_to_string(path).ok().and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default()
    }

    /// Забыть то, чего MMD между запусками не помнит: эти пункты меню у него каждый раз стоят как в первый.
    pub fn start_as_mmd(&mut self) {
        let Self { sound_with_frame, sound_off, antialias, mipmap, fine_shadow, physics_play, effects_reload, .. } = Self::default();
        *self = Self { sound_with_frame, sound_off, antialias, mipmap, fine_shadow, physics_play, effects_reload, ..std::mem::take(self) };
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
        }
        std::fs::write(path, serde_json::to_string_pretty(self).map_err(|e| e.to_string())?).map_err(|e| e.to_string())
    }

    pub fn remember(&mut self, path: &Path) {
        self.recent.retain(|p| p != path);
        self.recent.insert(0, path.to_owned());
        self.recent.truncate(10);
    }
}

#[cfg(test)]
mod place_tests {
    use super::Place;
    use eframe::egui::{Rect, ViewportInfo, pos2, vec2};

    #[test]
    fn a_window_remembers_its_ordinary_size() {
        let old = Place { at: [10.0, 20.0], size: [300.0, 200.0], maximized: false };
        let rect = Rect::from_min_size(pos2(50.0, 60.0), vec2(700.0, 400.0));
        let window = |maximized, small| ViewportInfo {
            outer_rect: Some(rect),
            inner_rect: Some(rect),
            maximized: Some(maximized),
            minimized: Some(small),
            ..ViewportInfo::default()
        };
        let moved = Place { at: [50.0, 60.0], size: [700.0, 400.0], maximized: false };
        assert_eq!(Place::of(&window(false, false), Some(old)), Some(moved));
        assert_eq!(Place::of(&window(true, false), Some(old)), Some(Place { maximized: true, ..old }));
        assert_eq!(Place::of(&window(false, true), Some(old)), Some(old));
        assert_eq!(Place::of(&ViewportInfo::default(), Some(old)), Some(old));
    }
}
