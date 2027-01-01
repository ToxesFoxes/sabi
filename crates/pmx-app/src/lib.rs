//! Окно редактора. Вынесено в библиотеку, чтобы интерфейс можно было
//! проверять тестами без открытия настоящего окна.

#[macro_use]
extern crate sabi_ui;

pub mod i18n;

mod app;
mod append;
mod batch;
mod clock;
mod faces;
mod gizmo;
mod icons;
pub mod layouts;
mod loader;
mod morphs;
pub(crate) use sabi_ui::pane;
mod panels;
mod props;
mod selection;
pub mod sets;
pub mod settings;
mod skeleton;
mod theme;
mod thumbs;
pub mod update;
mod uv_editor;
mod vertices;

use std::ffi::OsString;
use std::path::PathBuf;

pub use app::{APP_NAME, App, FxInfo, version_line};
pub use batch::Batch;
pub use vertices::BrushMode;

/// Поле главного окна PMX Editor.
pub const LEGACY_WINDOW: [f32; 2] = [644.0, 362.0];

/// Параметры запуска.
#[derive(Default)]
pub struct Launch {
    /// Модель, которую надо открыть сразу.
    pub model: Option<PathBuf>,
    /// Служебное: дождаться загрузки, сохранить снимок окна и выйти.
    pub screenshot: Option<PathBuf>,
    /// Служебное: вкладка, открытая при запуске.
    pub tab: Option<String>,
    pub show_bones: bool,
    /// Файл настроек; без него программа берёт обычные и ничего не записывает.
    pub settings: Option<PathBuf>,
    /// Откуда брать обновления; без него программа в сеть не ходит.
    pub updates: Option<update::Source>,
}

impl Launch {
    /// Разобрать параметры командной строки. В прежнем виде из них берётся последняя модель PMX или PMD, как у
    /// PMX Editor; если её нет — последняя модель другого вида. Прочее он молча пропускал.
    pub fn take_args(&mut self, args: impl IntoIterator<Item = OsString>, legacy: bool) {
        let mut files = Vec::new();
        let mut args = args.into_iter();
        while let Some(arg) = args.next() {
            match arg.to_str() {
                Some("--screenshot") => self.screenshot = args.next().map(PathBuf::from),
                Some("--tab") => self.tab = args.next().and_then(|s| s.into_string().ok()),
                Some("--bones") => self.show_bones = true,
                _ => files.push(PathBuf::from(arg)),
            }
        }
        let last = |kinds: &[&str]| {
            let is = |f: &&PathBuf| f.extension().is_some_and(|e| kinds.iter().any(|k| e.eq_ignore_ascii_case(k)));
            files.iter().rev().find(is).cloned()
        };
        self.model = if legacy {
            last(&["pmx", "pmd"]).or_else(|| last(&["x", "obj", "fbx", "glb", "gltf", "vrm", "zip"]))
        } else {
            files.last().cloned()
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_old_look_opens_the_last_model_among_the_arguments() {
        let model = |args: &[&str], legacy| {
            let mut launch = Launch::default();
            launch.take_args(args.iter().map(OsString::from), legacy);
            launch.model.map(|m| m.display().to_string())
        };
        let args = ["а.pmx", "б.PMD", "--bones", "шляпа.x", "заметки.txt", "-fxc"];
        assert_eq!(model(&args, true).as_deref(), Some("б.PMD"));
        assert_eq!(model(&args[3..], true).as_deref(), Some("шляпа.x"));
        assert_eq!(model(&args[4..], true), None);
        assert_eq!(model(&args, false).as_deref(), Some("-fxc"), "новый вид берёт последнее, что дали");
    }
}
