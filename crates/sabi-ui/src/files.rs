//! Окна «Открыть» и «Сохранить». Их хозяин — окно, где сейчас работают, а остальные окна программы ждут, пока файл
//! не выберут: так было и в старых программах.

use std::path::{Path, PathBuf};

/// То же, что у `rfd`, но с хозяином.
#[derive(Clone, Default)]
pub struct FileDialog(rfd::FileDialog);

impl FileDialog {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_title(self, title: impl Into<String>) -> Self {
        Self(self.0.set_title(title))
    }

    pub fn add_filter(self, name: impl Into<String>, extensions: &[impl ToString]) -> Self {
        Self(self.0.add_filter(name, extensions))
    }

    pub fn set_file_name(self, name: impl Into<String>) -> Self {
        Self(self.0.set_file_name(name))
    }

    pub fn set_directory(self, folder: impl AsRef<Path>) -> Self {
        Self(self.0.set_directory(folder))
    }

    pub fn pick_file(self) -> Option<PathBuf> {
        self.ask(rfd::FileDialog::pick_file)
    }

    pub fn pick_files(self) -> Option<Vec<PathBuf>> {
        self.ask(rfd::FileDialog::pick_files)
    }

    pub fn pick_folder(self) -> Option<PathBuf> {
        self.ask(rfd::FileDialog::pick_folder)
    }

    pub fn save_file(self) -> Option<PathBuf> {
        self.ask(rfd::FileDialog::save_file)
    }

    #[cfg(windows)]
    fn ask<R>(self, show: impl FnOnce(rfd::FileDialog) -> R) -> R {
        let Some(modal) = crate::native::Modal::new() else { return show(self.0) };
        show(self.0.set_parent(&modal))
    }

    #[cfg(not(windows))]
    fn ask<R>(self, show: impl FnOnce(rfd::FileDialog) -> R) -> R {
        show(self.0)
    }
}
