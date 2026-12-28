use std::ops::{BitOr, BitOrAssign};

/// Набор разделов модели.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Sections(u16);

impl Sections {
    pub const NONE: Self = Self(0);
    pub const HEADER: Self = Self(1 << 0);
    pub const INFO: Self = Self(1 << 1);
    pub const VERTICES: Self = Self(1 << 2);
    pub const FACES: Self = Self(1 << 3);
    pub const TEXTURES: Self = Self(1 << 4);
    pub const MATERIALS: Self = Self(1 << 5);
    pub const BONES: Self = Self(1 << 6);
    pub const MORPHS: Self = Self(1 << 7);
    pub const FRAMES: Self = Self(1 << 8);
    pub const BODIES: Self = Self(1 << 9);
    pub const JOINTS: Self = Self(1 << 10);
    pub const SOFT_BODIES: Self = Self(1 << 11);
    pub const ALL: Self = Self((1 << 12) - 1);
    /// Анкеры: в файл модели они не входят, поэтому и в `ALL` их нет.
    pub const ANCHORS: Self = Self(1 << 12);

    /// Объединение наборов (годится для констант).
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// Входят ли все разделы `other` в этот набор.
    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    /// Есть ли хотя бы один общий раздел.
    pub const fn intersects(self, other: Self) -> bool {
        self.0 & other.0 != 0
    }
}

impl BitOr for Sections {
    type Output = Self;
    fn bitor(self, rhs: Self) -> Self {
        Self(self.0 | rhs.0)
    }
}

impl BitOrAssign for Sections {
    fn bitor_assign(&mut self, rhs: Self) {
        self.0 |= rhs.0;
    }
}

impl std::fmt::Debug for Sections {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        const NAMES: [&str; 13] = [
            "HEADER",
            "INFO",
            "VERTICES",
            "FACES",
            "TEXTURES",
            "MATERIALS",
            "BONES",
            "MORPHS",
            "FRAMES",
            "BODIES",
            "JOINTS",
            "SOFT_BODIES",
            "ANCHORS",
        ];
        let names: Vec<&str> = NAMES.iter().enumerate().filter(|(i, _)| self.0 >> i & 1 == 1).map(|(_, n)| *n).collect();
        write!(f, "Sections({})", names.join(" | "))
    }
}
