//! Структуры PMX в том виде, в каком они лежат в файле.
//!
//! Ссылки между объектами — индексы, как в файле (`-1` значит «нет»).
//! Неизвестные значения перечислений и неизвестные биты флагов сохраняются,
//! чтобы файл, записанный другой программой, не терял данные при пересохранении.

use std::fmt;
use std::ops::{BitAnd, BitOr, BitOrAssign};

pub type Vec2 = [f32; 2];
pub type Vec3 = [f32; 3];
pub type Vec4 = [f32; 4];

/// Значение индекса «нет ссылки».
pub const NONE: i32 = -1;

macro_rules! byte_enum {
    ($(#[$m:meta])* $name:ident { $($(#[$vm:meta])* $var:ident = $val:literal),+ $(,)? }) => {
        $(#[$m])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        #[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
        pub enum $name {
            $($(#[$vm])* $var,)+
            /// Значение, которого нет в спецификации. Хранится как есть.
            Unknown(u8),
        }
        impl $name {
            pub fn from_byte(b: u8) -> Self {
                match b { $($val => Self::$var,)+ other => Self::Unknown(other) }
            }
            pub fn to_byte(self) -> u8 {
                match self { $(Self::$var => $val,)+ Self::Unknown(b) => b }
            }
        }
    };
}

macro_rules! bit_flags {
    ($(#[$m:meta])* $name:ident : $t:ty { $($(#[$cm:meta])* $c:ident = $v:expr),+ $(,)? }) => {
        $(#[$m])*
        #[derive(Clone, Copy, PartialEq, Eq, Hash, Default)]
        #[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
        pub struct $name(pub $t);
        impl $name {
            $($(#[$cm])* pub const $c: Self = Self($v);)+
            pub const fn empty() -> Self { Self(0) }
            pub const fn bits(self) -> $t { self.0 }
            pub const fn contains(self, other: Self) -> bool { self.0 & other.0 == other.0 }
            pub fn set(&mut self, other: Self, on: bool) {
                if on { self.0 |= other.0 } else { self.0 &= !other.0 }
            }
        }
        impl BitOr for $name { type Output = Self; fn bitor(self, r: Self) -> Self { Self(self.0 | r.0) } }
        impl BitOrAssign for $name { fn bitor_assign(&mut self, r: Self) { self.0 |= r.0 } }
        impl BitAnd for $name { type Output = Self; fn bitand(self, r: Self) -> Self { Self(self.0 & r.0) } }
        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                let mut rest = self.0;
                let mut first = true;
                write!(f, concat!(stringify!($name), "("))?;
                $(
                    if $v != 0 && rest & $v == $v {
                        if !first { write!(f, " | ")?; }
                        write!(f, stringify!($c))?;
                        first = false;
                        rest &= !$v;
                    }
                )+
                if rest != 0 || first {
                    if !first { write!(f, " | ")?; }
                    write!(f, "{:#x}", rest)?;
                }
                write!(f, ")")
            }
        }
    };
}

// ───────────────────────────── заголовок ─────────────────────────────

/// Кодировка всех строк файла.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Encoding {
    #[default]
    Utf16Le,
    Utf8,
}

/// Размер индекса в байтах.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum IndexSize {
    #[default]
    One = 1,
    Two = 2,
    Four = 4,
}

impl IndexSize {
    pub fn from_byte(b: u8) -> Option<Self> {
        match b {
            1 => Some(Self::One),
            2 => Some(Self::Two),
            4 => Some(Self::Four),
            _ => None,
        }
    }
    pub fn bytes(self) -> usize {
        self as usize
    }
    /// Минимальный размер знакового индекса для списка из `count` элементов.
    pub fn for_signed_count(count: usize) -> Self {
        if count < 128 {
            Self::One
        } else if count < 32768 {
            Self::Two
        } else {
            Self::Four
        }
    }
    /// Минимальный размер беззнакового индекса (индексы вершин).
    pub fn for_unsigned_count(count: usize) -> Self {
        if count < 256 {
            Self::One
        } else if count < 65536 {
            Self::Two
        } else {
            Self::Four
        }
    }
    pub fn for_signed_value(v: i32) -> Self {
        if (-128..=127).contains(&v) {
            Self::One
        } else if (-32768..=32767).contains(&v) {
            Self::Two
        } else {
            Self::Four
        }
    }
    pub fn for_unsigned_value(v: u32) -> Self {
        if v <= 0xFF {
            Self::One
        } else if v <= 0xFFFF {
            Self::Two
        } else {
            Self::Four
        }
    }
}

/// Размеры индексов каждого вида.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct IndexSizes {
    pub vertex: IndexSize,
    pub texture: IndexSize,
    pub material: IndexSize,
    pub bone: IndexSize,
    pub morph: IndexSize,
    pub rigid_body: IndexSize,
}

impl IndexSizes {
    /// Поэлементный максимум.
    pub fn max(self, o: Self) -> Self {
        Self {
            vertex: self.vertex.max(o.vertex),
            texture: self.texture.max(o.texture),
            material: self.material.max(o.material),
            bone: self.bone.max(o.bone),
            morph: self.morph.max(o.morph),
            rigid_body: self.rigid_body.max(o.rigid_body),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Header {
    /// Версия формата: 2.0 или 2.1.
    pub version: f32,
    pub encoding: Encoding,
    /// Сколько дополнительных UV-каналов записано у каждой вершины (0..=4).
    pub additional_uv_count: u8,
    /// Размеры индексов, с которыми файл был прочитан. При записи
    /// используются как нижняя граница (см. `IndexSizePolicy`).
    pub index_sizes: IndexSizes,
    /// Байты глобальных настроек сверх восьми стандартных (в обычных файлах пусто).
    pub extra_globals: Vec<u8>,
}

impl Default for Header {
    fn default() -> Self {
        Self {
            version: 2.0,
            encoding: Encoding::Utf16Le,
            additional_uv_count: 0,
            index_sizes: IndexSizes::default(),
            extra_globals: Vec::new(),
        }
    }
}

impl Header {
    /// Файл версии 2.1 (есть секция мягких тел, QDEF и прочее).
    pub fn is_v21(&self) -> bool {
        self.version >= 2.1
    }
}

#[derive(Clone, Debug, PartialEq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ModelInfo {
    pub name: String,
    pub name_en: String,
    pub comment: String,
    pub comment_en: String,
}

// ───────────────────────────── вершины ─────────────────────────────

/// Привязка вершины к костям.
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Skinning {
    Bdef1 {
        bone: i32,
    },
    /// Вес второй кости равен `1 - weight`.
    Bdef2 {
        bones: [i32; 2],
        weight: f32,
    },
    Bdef4 {
        bones: [i32; 4],
        weights: [f32; 4],
    },
    /// Сферическая деформация: как BDEF2 плюс три вектора.
    Sdef {
        bones: [i32; 2],
        weight: f32,
        c: Vec3,
        r0: Vec3,
        r1: Vec3,
    },
    /// Двойные кватернионы (только PMX 2.1).
    Qdef {
        bones: [i32; 4],
        weights: [f32; 4],
    },
}

impl Skinning {
    /// Пары «кость, вес» в порядке слотов.
    pub fn influences(&self) -> ([i32; 4], [f32; 4], usize) {
        match *self {
            Skinning::Bdef1 { bone } => ([bone, NONE, NONE, NONE], [1.0, 0.0, 0.0, 0.0], 1),
            Skinning::Bdef2 { bones, weight } | Skinning::Sdef { bones, weight, .. } => {
                ([bones[0], bones[1], NONE, NONE], [weight, 1.0 - weight, 0.0, 0.0], 2)
            }
            Skinning::Bdef4 { bones, weights } | Skinning::Qdef { bones, weights } => (bones, weights, 4),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Vertex {
    pub position: Vec3,
    pub normal: Vec3,
    pub uv: Vec2,
    /// Дополнительные UV. В файл попадают первые `Header::additional_uv_count`.
    pub additional_uv: [Vec4; 4],
    pub skinning: Skinning,
    /// Множитель толщины контура.
    pub edge_scale: f32,
}

impl Default for Vertex {
    fn default() -> Self {
        Self {
            position: [0.0; 3],
            normal: [0.0, 1.0, 0.0],
            uv: [0.0; 2],
            additional_uv: [[0.0; 4]; 4],
            skinning: Skinning::Bdef1 { bone: 0 },
            edge_scale: 1.0,
        }
    }
}

// ───────────────────────────── материалы ─────────────────────────────

bit_flags! {
    MaterialFlags: u8 {
        /// Рисовать обе стороны.
        DOUBLE_SIDED = 0x01,
        /// Тень на земле.
        GROUND_SHADOW = 0x02,
        /// Отбрасывать тень на другие объекты (попадать в карту теней).
        CAST_SHADOW = 0x04,
        /// Принимать тень.
        RECEIVE_SHADOW = 0x08,
        /// Рисовать контур.
        EDGE = 0x10,
        /// Цвет вершин из доп. UV1 (2.1).
        VERTEX_COLOR = 0x20,
        /// Рисовать точками (2.1).
        POINTS = 0x40,
        /// Рисовать линиями (2.1).
        LINES = 0x80,
    }
}

byte_enum! {
    SphereMode {
        None = 0,
        Multiply = 1,
        Add = 2,
        /// Вторая текстура по доп. UV1.
        SubTexture = 3,
    }
}

/// Toon-текстура материала.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Toon {
    /// Индекс в таблице текстур файла.
    Texture(i32),
    /// Встроенная toon01.bmp..toon10.bmp, значение 0..=9.
    Shared(u8),
}

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Material {
    pub name: String,
    pub name_en: String,
    pub diffuse: Vec4,
    pub specular: Vec3,
    pub specular_power: f32,
    pub ambient: Vec3,
    pub flags: MaterialFlags,
    pub edge_color: Vec4,
    pub edge_size: f32,
    pub texture: i32,
    pub sphere: i32,
    pub sphere_mode: SphereMode,
    pub toon: Toon,
    pub memo: String,
    /// Сколько индексов из списка граней относится к материалу (кратно трём).
    pub index_count: i32,
}

impl Default for Material {
    fn default() -> Self {
        Self {
            name: String::new(),
            name_en: String::new(),
            diffuse: [1.0; 4],
            specular: [0.0; 3],
            specular_power: 5.0,
            ambient: [0.5; 3],
            flags: MaterialFlags::empty(),
            edge_color: [0.0, 0.0, 0.0, 1.0],
            edge_size: 1.0,
            texture: NONE,
            sphere: NONE,
            sphere_mode: SphereMode::None,
            toon: Toon::Texture(NONE),
            memo: String::new(),
            index_count: 0,
        }
    }
}

// ───────────────────────────── кости ─────────────────────────────

bit_flags! {
    BoneFlags: u16 {
        /// Хвост указывает на кость (иначе хранится смещение).
        TAIL_IS_BONE = 0x0001,
        ROTATABLE = 0x0002,
        MOVABLE = 0x0004,
        VISIBLE = 0x0008,
        ENABLED = 0x0010,
        IK = 0x0020,
        /// Наследование берёт локальную, а не итоговую трансформацию.
        INHERIT_LOCAL = 0x0080,
        INHERIT_ROTATION = 0x0100,
        INHERIT_TRANSLATION = 0x0200,
        FIXED_AXIS = 0x0400,
        LOCAL_AXES = 0x0800,
        AFTER_PHYSICS = 0x1000,
        EXTERNAL_PARENT = 0x2000,
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct IkLimit {
    pub lower: Vec3,
    pub upper: Vec3,
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct IkLink {
    pub bone: i32,
    /// Ограничение углов (радианы).
    pub limit: Option<IkLimit>,
}

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Ik {
    pub target: i32,
    pub loop_count: i32,
    /// Предел угла за один шаг (радианы).
    pub limit_angle: f32,
    pub links: Vec<IkLink>,
}

impl Default for Ik {
    fn default() -> Self {
        Self { target: NONE, loop_count: 0, limit_angle: 0.0, links: Vec::new() }
    }
}

/// Кость. Необязательные блоки хранятся всегда, а пишутся в файл только те,
/// для которых выставлен флаг: так значения не теряются, если флаг временно снять.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Bone {
    pub name: String,
    pub name_en: String,
    pub position: Vec3,
    pub parent: i32,
    /// Слой трансформации.
    pub layer: i32,
    pub flags: BoneFlags,
    /// Хвост-смещение (пишется, если нет `TAIL_IS_BONE`).
    pub tail_offset: Vec3,
    /// Хвост-кость (пишется при `TAIL_IS_BONE`).
    pub tail_bone: i32,
    /// Источник наследования (при `INHERIT_ROTATION` или `INHERIT_TRANSLATION`).
    pub inherit_parent: i32,
    pub inherit_ratio: f32,
    /// Фиксированная ось (при `FIXED_AXIS`).
    pub fixed_axis: Vec3,
    /// Локальные оси (при `LOCAL_AXES`).
    pub local_x: Vec3,
    pub local_z: Vec3,
    /// Ключ внешнего родителя (при `EXTERNAL_PARENT`).
    pub external_key: i32,
    /// Данные IK (при `IK`).
    pub ik: Ik,
}

impl Default for Bone {
    fn default() -> Self {
        Self {
            name: String::new(),
            name_en: String::new(),
            position: [0.0; 3],
            parent: NONE,
            layer: 0,
            flags: BoneFlags::ROTATABLE | BoneFlags::VISIBLE | BoneFlags::ENABLED,
            tail_offset: [0.0; 3],
            tail_bone: NONE,
            inherit_parent: NONE,
            inherit_ratio: 1.0,
            fixed_axis: [0.0; 3],
            local_x: [1.0, 0.0, 0.0],
            local_z: [0.0, 0.0, 1.0],
            external_key: 0,
            ik: Ik::default(),
        }
    }
}

impl Bone {
    pub fn has_inherit(&self) -> bool {
        self.flags.contains(BoneFlags::INHERIT_ROTATION) || self.flags.contains(BoneFlags::INHERIT_TRANSLATION)
    }
}

// ───────────────────────────── морфы ─────────────────────────────

byte_enum! {
    /// Панель, на которой морф показывается в MMD.
    MorphPanel {
        System = 0,
        Eyebrow = 1,
        Eye = 2,
        Mouth = 3,
        Other = 4,
    }
}

byte_enum! {
    MaterialOp {
        Multiply = 0,
        Add = 1,
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct GroupOffset {
    pub morph: i32,
    pub ratio: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct VertexOffset {
    pub vertex: u32,
    pub offset: Vec3,
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct BoneOffset {
    pub bone: i32,
    pub translation: Vec3,
    /// Кватернион x, y, z, w.
    pub rotation: Vec4,
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct UvOffset {
    pub vertex: u32,
    pub offset: Vec4,
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct MaterialOffset {
    /// `-1` — все материалы.
    pub material: i32,
    pub op: MaterialOp,
    pub diffuse: Vec4,
    pub specular: Vec3,
    pub specular_power: f32,
    pub ambient: Vec3,
    pub edge_color: Vec4,
    pub edge_size: f32,
    pub texture: Vec4,
    pub sphere: Vec4,
    pub toon: Vec4,
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ImpulseOffset {
    pub rigid_body: i32,
    pub local: bool,
    pub velocity: Vec3,
    pub torque: Vec3,
}

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum MorphOffsets {
    Group(Vec<GroupOffset>),
    Vertex(Vec<VertexOffset>),
    Bone(Vec<BoneOffset>),
    /// `channel`: 0 — основной UV, 1..=4 — дополнительные.
    Uv {
        channel: u8,
        offsets: Vec<UvOffset>,
    },
    Material(Vec<MaterialOffset>),
    /// Только PMX 2.1.
    Flip(Vec<GroupOffset>),
    /// Только PMX 2.1.
    Impulse(Vec<ImpulseOffset>),
}

impl MorphOffsets {
    /// Байт типа, как в файле.
    pub fn kind_byte(&self) -> u8 {
        match self {
            MorphOffsets::Group(_) => 0,
            MorphOffsets::Vertex(_) => 1,
            MorphOffsets::Bone(_) => 2,
            MorphOffsets::Uv { channel, .. } => 3 + channel,
            MorphOffsets::Material(_) => 8,
            MorphOffsets::Flip(_) => 9,
            MorphOffsets::Impulse(_) => 10,
        }
    }
    pub fn len(&self) -> usize {
        match self {
            MorphOffsets::Group(v) | MorphOffsets::Flip(v) => v.len(),
            MorphOffsets::Vertex(v) => v.len(),
            MorphOffsets::Bone(v) => v.len(),
            MorphOffsets::Uv { offsets, .. } => offsets.len(),
            MorphOffsets::Material(v) => v.len(),
            MorphOffsets::Impulse(v) => v.len(),
        }
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    pub fn kind_name(&self) -> &'static str {
        match self {
            MorphOffsets::Group(_) => "групповой",
            MorphOffsets::Vertex(_) => "вершинный",
            MorphOffsets::Bone(_) => "костный",
            MorphOffsets::Uv { channel: 0, .. } => "UV",
            MorphOffsets::Uv { .. } => "доп. UV",
            MorphOffsets::Material(_) => "материальный",
            MorphOffsets::Flip(_) => "флип",
            MorphOffsets::Impulse(_) => "импульсный",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Morph {
    pub name: String,
    pub name_en: String,
    pub panel: MorphPanel,
    pub offsets: MorphOffsets,
}

// ───────────────────────────── рамки отображения ─────────────────────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum FrameItem {
    Bone(i32),
    Morph(i32),
}

#[derive(Clone, Debug, PartialEq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct DisplayFrame {
    pub name: String,
    pub name_en: String,
    /// Системная рамка («Root» и «表情»).
    pub special: bool,
    pub items: Vec<FrameItem>,
}

// ───────────────────────────── физика ─────────────────────────────

byte_enum! {
    BodyShape {
        Sphere = 0,
        Box = 1,
        Capsule = 2,
    }
}

byte_enum! {
    BodyMode {
        /// Следует за костью.
        Static = 0,
        /// Физика.
        Dynamic = 1,
        /// Физика с выравниванием по кости.
        DynamicWithBone = 2,
    }
}

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct RigidBody {
    pub name: String,
    pub name_en: String,
    pub bone: i32,
    pub group: u8,
    /// Маска групп столкновения как в файле: бит N выставлен — с группой N тело сталкивается.
    pub collision_mask: u16,
    pub shape: BodyShape,
    pub size: Vec3,
    pub position: Vec3,
    /// Углы Эйлера в радианах.
    pub rotation: Vec3,
    pub mass: f32,
    pub linear_damping: f32,
    pub angular_damping: f32,
    pub restitution: f32,
    pub friction: f32,
    pub mode: BodyMode,
}

impl Default for RigidBody {
    fn default() -> Self {
        Self {
            name: String::new(),
            name_en: String::new(),
            bone: NONE,
            group: 0,
            collision_mask: 0xFFFF,
            shape: BodyShape::Sphere,
            size: [1.0; 3],
            position: [0.0; 3],
            rotation: [0.0; 3],
            mass: 1.0,
            linear_damping: 0.5,
            angular_damping: 0.5,
            restitution: 0.0,
            friction: 0.5,
            mode: BodyMode::Static,
        }
    }
}

byte_enum! {
    JointKind {
        /// Единственный вид, доступный в PMX 2.0.
        Spring6Dof = 0,
        SixDof = 1,
        PointToPoint = 2,
        ConeTwist = 3,
        Slider = 4,
        Hinge = 5,
    }
}

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Joint {
    pub name: String,
    pub name_en: String,
    pub kind: JointKind,
    pub body_a: i32,
    pub body_b: i32,
    pub position: Vec3,
    pub rotation: Vec3,
    pub linear_lower: Vec3,
    pub linear_upper: Vec3,
    pub angular_lower: Vec3,
    pub angular_upper: Vec3,
    pub linear_spring: Vec3,
    pub angular_spring: Vec3,
}

impl Default for Joint {
    fn default() -> Self {
        Self {
            name: String::new(),
            name_en: String::new(),
            kind: JointKind::Spring6Dof,
            body_a: NONE,
            body_b: NONE,
            position: [0.0; 3],
            rotation: [0.0; 3],
            linear_lower: [0.0; 3],
            linear_upper: [0.0; 3],
            angular_lower: [0.0; 3],
            angular_upper: [0.0; 3],
            linear_spring: [0.0; 3],
            angular_spring: [0.0; 3],
        }
    }
}

byte_enum! {
    SoftBodyShape {
        TriMesh = 0,
        Rope = 1,
    }
}

bit_flags! {
    SoftBodyFlags: u8 {
        /// Строить B-Link.
        B_LINK = 0x01,
        /// Строить кластеры.
        CLUSTER = 0x02,
        /// Пересечение связей.
        LINK_CROSS = 0x04,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct SoftBodyAnchor {
    pub rigid_body: i32,
    pub vertex: u32,
    pub near: bool,
}

/// Мягкое тело (PMX 2.1). Имена параметров совпадают с параметрами Bullet.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct SoftBody {
    pub name: String,
    pub name_en: String,
    pub shape: SoftBodyShape,
    pub material: i32,
    pub group: u8,
    pub collision_mask: u16,
    pub flags: SoftBodyFlags,
    pub bending_link_distance: i32,
    pub cluster_count: i32,
    pub total_mass: f32,
    pub margin: f32,
    pub aero_model: i32,
    pub vcf: f32,
    pub dp: f32,
    pub dg: f32,
    pub lf: f32,
    pub pr: f32,
    pub vc: f32,
    pub df: f32,
    pub mt: f32,
    pub chr: f32,
    pub khr: f32,
    pub shr: f32,
    pub ahr: f32,
    pub srhr_cl: f32,
    pub skhr_cl: f32,
    pub sshr_cl: f32,
    pub sr_splt_cl: f32,
    pub sk_splt_cl: f32,
    pub ss_splt_cl: f32,
    pub v_it: i32,
    pub p_it: i32,
    pub d_it: i32,
    pub c_it: i32,
    pub lst: f32,
    pub ast: f32,
    pub vst: f32,
    pub anchors: Vec<SoftBodyAnchor>,
    pub pins: Vec<u32>,
}

impl Default for SoftBody {
    fn default() -> Self {
        Self {
            name: String::new(),
            name_en: String::new(),
            shape: SoftBodyShape::TriMesh,
            material: NONE,
            group: 0,
            collision_mask: 0xFFFF,
            flags: SoftBodyFlags::empty(),
            bending_link_distance: 2,
            cluster_count: 0,
            total_mass: 1.0,
            margin: 0.25,
            aero_model: 0,
            vcf: 1.0,
            dp: 0.0,
            dg: 0.0,
            lf: 0.0,
            pr: 0.0,
            vc: 0.0,
            df: 0.2,
            mt: 0.0,
            chr: 1.0,
            khr: 0.1,
            shr: 1.0,
            ahr: 0.7,
            srhr_cl: 0.1,
            skhr_cl: 1.0,
            sshr_cl: 0.5,
            sr_splt_cl: 0.5,
            sk_splt_cl: 0.5,
            ss_splt_cl: 0.5,
            v_it: 0,
            p_it: 1,
            d_it: 0,
            c_it: 4,
            lst: 1.0,
            ast: 1.0,
            vst: 1.0,
            anchors: Vec::new(),
            pins: Vec::new(),
        }
    }
}

// ───────────────────────────── модель ─────────────────────────────

/// Модель PMX целиком.
#[derive(Clone, Debug, PartialEq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Pmx {
    pub header: Header,
    pub info: ModelInfo,
    pub vertices: Vec<Vertex>,
    /// Индексы вершин, по три на треугольник.
    pub faces: Vec<u32>,
    /// Таблица путей к текстурам. Материалы ссылаются на неё индексами.
    pub textures: Vec<String>,
    pub materials: Vec<Material>,
    pub bones: Vec<Bone>,
    pub morphs: Vec<Morph>,
    pub display_frames: Vec<DisplayFrame>,
    pub rigid_bodies: Vec<RigidBody>,
    pub joints: Vec<Joint>,
    pub soft_bodies: Vec<SoftBody>,
    /// Байты после конца данных PMX (некоторые программы дописывают туда своё).
    pub trailing: Vec<u8>,
}

/// Возможности, которых нет в PMX 2.0.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct V21Features {
    pub qdef_vertices: usize,
    pub flip_morphs: usize,
    pub impulse_morphs: usize,
    pub extended_joints: usize,
    pub soft_bodies: usize,
    /// Флаги материала: цвет вершин, точки, линии.
    pub extended_materials: usize,
}

impl V21Features {
    /// Наименьшая версия, где всё это есть.
    pub fn required_version(&self) -> f32 {
        // Флаги материалов 2.1 лежат в том же байте, что и в 2.0, и не ломают
        // структуру файла, поэтому сами по себе версию не поднимают.
        if self.qdef_vertices + self.flip_morphs + self.impulse_morphs + self.extended_joints + self.soft_bodies > 0 { 2.1 } else { 2.0 }
    }

    pub fn any(&self) -> bool {
        *self != Self::default()
    }
}

impl fmt::Display for V21Features {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let parts = [
            (self.qdef_vertices, "вершин QDEF"),
            (self.flip_morphs, "флип-морфов"),
            (self.impulse_morphs, "импульсных морфов"),
            (self.extended_joints, "расширенных соединений"),
            (self.soft_bodies, "мягких тел"),
            (self.extended_materials, "материалов с флагами 2.1"),
        ];
        let mut first = true;
        for (n, what) in parts {
            if n > 0 {
                if !first {
                    write!(f, ", ")?;
                }
                write!(f, "{what}: {n}")?;
                first = false;
            }
        }
        Ok(())
    }
}

impl Pmx {
    /// Что в модели требует версии 2.1.
    pub fn v21_features(&self) -> V21Features {
        let ext_mat = MaterialFlags::VERTEX_COLOR.0 | MaterialFlags::POINTS.0 | MaterialFlags::LINES.0;
        V21Features {
            qdef_vertices: self.vertices.iter().filter(|v| matches!(v.skinning, Skinning::Qdef { .. })).count(),
            flip_morphs: self.morphs.iter().filter(|m| matches!(m.offsets, MorphOffsets::Flip(_))).count(),
            impulse_morphs: self.morphs.iter().filter(|m| matches!(m.offsets, MorphOffsets::Impulse(_))).count(),
            extended_joints: self.joints.iter().filter(|j| j.kind != JointKind::Spring6Dof).count(),
            soft_bodies: self.soft_bodies.len(),
            extended_materials: self.materials.iter().filter(|m| m.flags.0 & ext_mat != 0).count(),
        }
    }

    /// Минимальная версия формата, в которой модель сохраняется без потерь.
    pub fn required_version(&self) -> f32 {
        self.v21_features().required_version()
    }

    /// Число треугольников.
    pub fn triangle_count(&self) -> usize {
        self.faces.len() / 3
    }

    /// Минимальные размеры индексов для текущего количества объектов.
    pub fn minimal_index_sizes(&self) -> IndexSizes {
        IndexSizes {
            vertex: IndexSize::for_unsigned_count(self.vertices.len()),
            texture: IndexSize::for_signed_count(self.textures.len()),
            material: IndexSize::for_signed_count(self.materials.len()),
            bone: IndexSize::for_signed_count(self.bones.len()),
            morph: IndexSize::for_signed_count(self.morphs.len()),
            rigid_body: IndexSize::for_signed_count(self.rigid_bodies.len()),
        }
    }
}
