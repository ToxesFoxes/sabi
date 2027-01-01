//! Форматы MikuMikuDance.
//!
//! Этот крейт ничего не знает про редактор, окна и видеокарту: только байты
//! файла и их точное представление в памяти. Главное свойство — чтение и
//! последующая запись корректного файла дают те же байты.

pub mod fbx;
pub mod gltf;
mod mesh;
pub mod obj;
pub mod obj_plain;
pub mod pmd;
pub mod pmm;
pub mod pmx;
pub mod text;
mod unity;
pub mod vmd;
pub mod vpd;
pub mod xfile;
pub mod zip;

pub use pmx::write_atomic as write_file;

use std::fmt;
use std::path::Path;

/// В каком формате лежала модель на диске.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelFormat {
    Pmx,
    /// Старый формат; в память модель попадает переведённой в PMX.
    Pmd,
    /// Сетка Wavefront OBJ.
    Obj,
    /// Аксессуар DirectX X.
    X,
    Fbx,
    /// glTF, GLB или VRM.
    Gltf,
}

impl ModelFormat {
    pub fn name(self) -> &'static str {
        match self {
            ModelFormat::Pmx => "PMX",
            ModelFormat::Pmd => "PMD",
            ModelFormat::Obj => "OBJ",
            ModelFormat::X => "X",
            ModelFormat::Fbx => "FBX",
            ModelFormat::Gltf => "glTF",
        }
    }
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
    /// Файл другого формата не разобрался: пояснение для человека.
    Mesh(String),
}

impl fmt::Display for OpenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            OpenError::Io(e) => write!(f, "не удалось прочитать файл: {e}"),
            OpenError::Pmx(e) => write!(f, "{e}"),
            OpenError::Pmd(e) => write!(f, "{e}"),
            OpenError::Mesh(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for OpenError {}

/// Разобрать модель PMX, PMD или X. Формат определяется по содержимому, а не по расширению.
pub fn open_model_bytes(data: &[u8]) -> Result<OpenedModel, OpenError> {
    if xfile::is_x(data) {
        let (pmx, notes) = xfile::read(data, "", xfile::ACCESSORY_SCALE).map_err(OpenError::Mesh)?;
        return Ok(OpenedModel { pmx, format: ModelFormat::X, notes });
    }
    if pmd::is_pmd(data) {
        let pmd = pmd::Pmd::from_bytes(data).map_err(OpenError::Pmd)?;
        let (pmx, notes) = pmd::to_pmx(&pmd);
        Ok(OpenedModel { pmx, format: ModelFormat::Pmd, notes })
    } else {
        let (pmx, warnings) = pmx::Pmx::from_bytes_with_warnings(data).map_err(OpenError::Pmx)?;
        Ok(OpenedModel { pmx, format: ModelFormat::Pmx, notes: warnings.iter().map(ToString::to_string).collect() })
    }
}

/// Записать картинки, вложенные в файл модели, в папку рядом с ним: PMX хранит
/// только пути. Уже лежащие там файлы не перезаписываются.
fn import(path: &Path, format: ModelFormat, read: Result<mesh::Imported, String>) -> Result<OpenedModel, OpenError> {
    let mesh::Imported { mut pmx, mut notes, files } = read.map_err(OpenError::Mesh)?;
    if !files.is_empty() {
        let folder = format!("{}_textures", path.file_stem().map(|s| s.to_string_lossy()).unwrap_or_default());
        let place = path.with_file_name(&folder);
        let mut failed = std::fs::create_dir_all(&place).is_err();
        for (name, bytes) in &files {
            let target = place.join(name);
            failed |= !target.exists() && std::fs::write(&target, bytes).is_err();
            pmx.textures.iter_mut().filter(|t| *t == name).for_each(|t| *t = format!("{folder}\\{name}"));
        }
        notes.push(format!("картинки из файла {} в папку {folder}", if failed { "не удалось записать" } else { "записаны" }));
    }
    if format == ModelFormat::Fbx {
        unity::dress(&mut pmx, path.parent().unwrap_or(Path::new(".")), &mut notes);
    }
    Ok(OpenedModel { pmx, format, notes })
}

/// Расширения файлов, которые открывает [`open_model`].
pub const MODEL_EXTENSIONS: [&str; 8] = ["pmx", "pmd", "x", "obj", "fbx", "glb", "gltf", "vrm"];

/// Прочитать модель PMX, PMD, X или OBJ из файла.
pub fn open_model(path: impl AsRef<Path>) -> Result<OpenedModel, OpenError> {
    let path = path.as_ref();
    let stem = || path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    // У OBJ нет опознавательного знака в начале: он узнаётся по расширению.
    if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("obj")) {
        let (pmx, notes) = obj::load(path).map_err(OpenError::Mesh)?;
        return Ok(OpenedModel { pmx, format: ModelFormat::Obj, notes });
    }
    let data = std::fs::read(path).map_err(OpenError::Io)?;
    let is = |kinds: &[&str]| path.extension().is_some_and(|e| kinds.iter().any(|k| e.eq_ignore_ascii_case(k)));
    if fbx::is_fbx(&data) || is(&["fbx"]) {
        return import(path, ModelFormat::Fbx, fbx::read(&data, &stem()));
    }
    if gltf::is_glb(&data) || is(&["gltf", "glb", "vrm"]) {
        let folder = path.parent().unwrap_or(Path::new("."));
        return import(path, ModelFormat::Gltf, gltf::read(&data, &stem(), folder));
    }
    let mut opened = open_model_bytes(&data)?;
    if opened.format == ModelFormat::X {
        opened.pmx.info.name = stem();
    }
    Ok(opened)
}
