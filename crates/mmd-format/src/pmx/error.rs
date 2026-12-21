use std::fmt;
use std::io;

use super::types::V21Features;

/// Раздел файла — чтобы в сообщении было видно, где именно проблема.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Section {
    Header,
    ModelInfo,
    Vertices,
    Faces,
    Textures,
    Materials,
    Bones,
    Morphs,
    DisplayFrames,
    RigidBodies,
    Joints,
    SoftBodies,
    Trailer,
}

impl Section {
    pub fn name(self) -> &'static str {
        match self {
            Section::Header => "заголовок",
            Section::ModelInfo => "сведения о модели",
            Section::Vertices => "вершины",
            Section::Faces => "грани",
            Section::Textures => "текстуры",
            Section::Materials => "материалы",
            Section::Bones => "кости",
            Section::Morphs => "морфы",
            Section::DisplayFrames => "рамки отображения",
            Section::RigidBodies => "твёрдые тела",
            Section::Joints => "соединения",
            Section::SoftBodies => "мягкие тела",
            Section::Trailer => "конец файла",
        }
    }
}

impl fmt::Display for Section {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum ReadErrorKind {
    UnexpectedEof {
        needed: usize,
        available: usize,
    },
    BadMagic([u8; 4]),
    /// Закрытый формат PMX 1.0 («Pmx »): он устроен иначе и не поддерживается.
    LegacyVersion1,
    UnsupportedVersion(f32),
    BadGlobalsCount(u8),
    BadEncoding(u8),
    BadIndexSize {
        what: &'static str,
        value: u8,
    },
    TooManyAdditionalUv(u8),
    NegativeCount(i32),
    /// Заявлено больше элементов, чем может поместиться в остатке файла.
    CountTooLarge {
        count: usize,
        max: usize,
    },
    NegativeTextLength(i32),
    UnknownDeform(u8),
    UnknownMorphKind(u8),
    UnknownFrameItem(u8),
}

/// Ошибка разбора: что случилось, в каком разделе, у какого элемента и по какому смещению.
#[derive(Clone, Debug, PartialEq)]
pub struct ReadError {
    pub offset: usize,
    pub section: Section,
    pub index: Option<usize>,
    pub kind: ReadErrorKind,
}

impl fmt::Display for ReadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use ReadErrorKind::*;
        match &self.kind {
            UnexpectedEof { needed, available } => write!(f, "файл обрывается: нужно ещё {needed} байт, осталось {available}")?,
            BadMagic(m) => write!(f, "это не PMX: файл начинается с {m:02X?}")?,
            LegacyVersion1 => write!(f, "закрытый формат PMX 1.0 не поддерживается")?,
            UnsupportedVersion(v) => write!(f, "неподдерживаемая версия PMX {v}")?,
            BadGlobalsCount(n) => write!(f, "в заголовке {n} байт настроек, нужно не меньше 8")?,
            BadEncoding(b) => write!(f, "неизвестная кодировка строк {b}")?,
            BadIndexSize { what, value } => write!(f, "недопустимый размер индекса ({what}): {value}")?,
            TooManyAdditionalUv(n) => write!(f, "дополнительных UV {n}, допустимо не больше 4")?,
            NegativeCount(n) => write!(f, "отрицательное количество элементов {n}")?,
            CountTooLarge { count, max } => write!(f, "заявлено {count} элементов, а в остатке файла поместится не больше {max}")?,
            NegativeTextLength(n) => write!(f, "отрицательная длина строки {n}")?,
            UnknownDeform(b) => write!(f, "неизвестный тип привязки вершины {b}")?,
            UnknownMorphKind(b) => write!(f, "неизвестный тип морфа {b}")?,
            UnknownFrameItem(b) => write!(f, "неизвестный тип элемента рамки {b}")?,
        }
        write!(f, " (раздел «{}»", self.section)?;
        if let Some(i) = self.index {
            write!(f, ", элемент №{i}")?;
        }
        write!(f, ", смещение 0x{:X})", self.offset)
    }
}

impl std::error::Error for ReadError {}

/// Замечание при чтении: файл разобран, но в этом месте он нестандартный.
#[derive(Clone, Debug, PartialEq)]
pub struct Warning {
    pub offset: usize,
    pub section: Section,
    pub index: Option<usize>,
    pub message: String,
}

impl fmt::Display for Warning {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} (раздел «{}»", self.message, self.section)?;
        if let Some(i) = self.index {
            write!(f, ", элемент №{i}")?;
        }
        write!(f, ", смещение 0x{:X})", self.offset)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum WriteError {
    /// Модель содержит возможности 2.1, а сохранить просят как 2.0.
    /// Редактор-оригинал в этом случае молча портил данные.
    RequiresV21(V21Features),
    BadVersion(f32),
    BadAdditionalUvCount(u8),
    /// Список длиннее, чем позволяет 32-битный счётчик формата.
    TooLong {
        section: Section,
        len: usize,
    },
}

impl fmt::Display for WriteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            WriteError::RequiresV21(feat) => {
                write!(f, "модель нельзя сохранить как PMX 2.0 без потерь ({feat}); нужна версия 2.1")
            }
            WriteError::BadVersion(v) => write!(f, "недопустимая версия PMX {v}"),
            WriteError::BadAdditionalUvCount(n) => write!(f, "дополнительных UV {n}, допустимо не больше 4"),
            WriteError::TooLong { section, len } => {
                write!(f, "слишком длинный список в разделе «{section}»: {len}")
            }
        }
    }
}

impl std::error::Error for WriteError {}

#[derive(Debug)]
pub enum LoadError {
    Io(io::Error),
    Format(ReadError),
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LoadError::Io(e) => write!(f, "не удалось прочитать файл: {e}"),
            LoadError::Format(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for LoadError {}

#[derive(Debug)]
pub enum SaveError {
    Io(io::Error),
    Format(WriteError),
}

impl fmt::Display for SaveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SaveError::Io(e) => write!(f, "не удалось записать файл: {e}"),
            SaveError::Format(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for SaveError {}
