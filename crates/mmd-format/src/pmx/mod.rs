//! Формат PMX 2.0 / 2.1.

mod check;
mod error;
mod read;
mod types;
mod write;

use std::fs;
use std::io::{self, Write as _};
use std::path::Path;

pub use check::{Issue, Severity, bones_are_near, check};
pub use error::{LoadError, ReadError, ReadErrorKind, SaveError, Section, Warning, WriteError};
pub use types::*;
pub use write::{IndexSizePolicy, VersionPolicy, WriteOptions};

impl Pmx {
    /// Разобрать файл из памяти.
    pub fn from_bytes(data: &[u8]) -> Result<Self, ReadError> {
        read::read(data).map(|(pmx, _)| pmx)
    }

    /// Закрыта ли модель от правки: авторы меняют четвёртый знак заголовка «PMX ». Редакторы её не открывают,
    /// а MMD смотрит на первые три и показывает.
    pub fn is_sealed(data: &[u8]) -> bool {
        data.len() > 4 && data.starts_with(b"PMX") && data[3] != b' '
    }

    /// Разобрать файл для показа: закрытую от правки модель тоже. Редактору такое чтение не годится.
    pub fn from_bytes_to_show(data: &[u8]) -> Result<Self, ReadError> {
        if !Self::is_sealed(data) {
            return Self::from_bytes(data);
        }
        let mut open = data.to_vec();
        open[3] = b' ';
        Self::from_bytes(&open)
    }

    /// Разобрать файл и вернуть замечания о странностях, не мешающих чтению.
    pub fn from_bytes_with_warnings(data: &[u8]) -> Result<(Self, Vec<Warning>), ReadError> {
        read::read(data)
    }

    /// Разобрать повреждённый файл: модель, прочитанная до первой ошибки, и сама ошибка.
    pub fn from_bytes_partly(data: &[u8]) -> (Self, Option<ReadError>) {
        read::read_partly(data)
    }

    /// Записать в память с настройками по умолчанию: версия и размеры индексов
    /// сохраняются, поэтому корректный файл воспроизводится байт в байт.
    pub fn to_bytes(&self) -> Result<Vec<u8>, WriteError> {
        write::write(self, &WriteOptions::default())
    }

    pub fn to_bytes_with(&self, options: &WriteOptions) -> Result<Vec<u8>, WriteError> {
        write::write(self, options)
    }

    pub fn load(path: impl AsRef<Path>) -> Result<Self, LoadError> {
        let data = fs::read(path).map_err(LoadError::Io)?;
        Self::from_bytes(&data).map_err(LoadError::Format)
    }

    pub fn load_with_warnings(path: impl AsRef<Path>) -> Result<(Self, Vec<Warning>), LoadError> {
        let data = fs::read(path).map_err(LoadError::Io)?;
        Self::from_bytes_with_warnings(&data).map_err(LoadError::Format)
    }

    /// Сохранить в файл. Данные сначала целиком пишутся во временный файл рядом,
    /// и только потом он заменяет старый: сбой посреди сохранения не портит модель.
    pub fn save(&self, path: impl AsRef<Path>) -> Result<(), SaveError> {
        self.save_with(path, &WriteOptions::default())
    }

    pub fn save_with(&self, path: impl AsRef<Path>, options: &WriteOptions) -> Result<(), SaveError> {
        let bytes = self.to_bytes_with(options).map_err(SaveError::Format)?;
        write_atomic(path.as_ref(), &bytes).map_err(SaveError::Io)
    }
}

/// Записать файл целиком: сначала во временный рядом, потом на место старого.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut tmp_name = path.file_name().unwrap_or_default().to_os_string();
    tmp_name.push(format!(".{}.tmp", std::process::id()));
    let tmp = path.with_file_name(tmp_name);
    let result = (|| {
        let mut f = fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}
