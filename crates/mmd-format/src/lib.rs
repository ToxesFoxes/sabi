//! Форматы MikuMikuDance.
//!
//! Этот крейт ничего не знает про редактор, окна и видеокарту: только байты
//! файла и их точное представление в памяти. Главное свойство — чтение и
//! последующая запись корректного файла дают те же байты.

pub mod pmd;
pub mod pmx;
pub mod text;
pub mod vmd;
pub mod vpd;

use std::fmt;
use std::path::Path;

/// В каком формате лежала модель на диске.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelFormat {
    Pmx,
    /// Старый формат; в память модель попадает переведённой в PMX.
    Pmd,
}

/// Модель, прочитанная из файла любого поддерживаемого формата.
#[derive(Clone, Debug)]
pub struct OpenedModel {
    pub pmx: pmx::Pmx,
    pub format: ModelFormat,
    /// Странности файла и то, что при переводе из PMD пришлось изменить.
    pub notes: Vec<String>,
}

#[derive(Debug)]
pub enum OpenError {
    Io(std::io::Error),
    Pmx(pmx::ReadError),
    Pmd(text::FormatError),
}

impl fmt::Display for OpenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            OpenError::Io(e) => write!(f, "не удалось прочитать файл: {e}"),
            OpenError::Pmx(e) => write!(f, "{e}"),
            OpenError::Pmd(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for OpenError {}

/// Разобрать модель PMX или PMD. Формат определяется по содержимому, а не по расширению.
pub fn open_model_bytes(data: &[u8]) -> Result<OpenedModel, OpenError> {
    if pmd::is_pmd(data) {
        let pmd = pmd::Pmd::from_bytes(data).map_err(OpenError::Pmd)?;
        let (pmx, notes) = pmd::to_pmx(&pmd);
        Ok(OpenedModel { pmx, format: ModelFormat::Pmd, notes })
    } else {
        let (pmx, warnings) = pmx::Pmx::from_bytes_with_warnings(data).map_err(OpenError::Pmx)?;
        Ok(OpenedModel { pmx, format: ModelFormat::Pmx, notes: warnings.iter().map(ToString::to_string).collect() })
    }
}

/// Прочитать модель PMX или PMD из файла.
pub fn open_model(path: impl AsRef<Path>) -> Result<OpenedModel, OpenError> {
    let data = std::fs::read(path).map_err(OpenError::Io)?;
    open_model_bytes(&data)
}
