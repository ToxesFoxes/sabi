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
