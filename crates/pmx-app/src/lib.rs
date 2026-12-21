//! Окно редактора. Вынесено в библиотеку, чтобы интерфейс можно было
//! проверять тестами без открытия настоящего окна.

mod app;
mod append;
mod batch;
mod faces;
mod gizmo;
mod loader;
mod morphs;
mod panels;
mod props;
mod selection;
mod skeleton;
mod vertices;

use std::path::PathBuf;

pub use app::{APP_NAME, App};
pub use batch::Batch;
pub use vertices::BrushMode;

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
}
