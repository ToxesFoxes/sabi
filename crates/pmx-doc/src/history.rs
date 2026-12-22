use mmd_format::pmx::*;

use crate::Sections;

/// Шаг истории: прежнее содержимое разделов, изменённых правкой.
pub(crate) struct Entry {
    pub label: String,
    pub saved: Saved,
    pub revision_before: u64,
    pub revision_after: u64,
    pub merge_key: Option<u64>,
}

/// Примерный объём данных в байтах — чтобы история не съела всю память.
trait Footprint {
    fn footprint(&self) -> usize;
}

macro_rules! flat_footprint {
    ($($ty:ty),+) => {$(
        impl Footprint for Vec<$ty> {
            fn footprint(&self) -> usize {
                self.len() * size_of::<$ty>()
            }
        }
    )+};
}

flat_footprint!(Vertex, u32, Material, RigidBody, Joint);

impl Footprint for Header {
    fn footprint(&self) -> usize {
        size_of::<Self>()
    }
}

impl Footprint for ModelInfo {
    fn footprint(&self) -> usize {
        self.name.len() + self.name_en.len() + self.comment.len() + self.comment_en.len()
    }
}

impl Footprint for Vec<String> {
    fn footprint(&self) -> usize {
        self.iter().map(|s| s.len() + size_of::<String>()).sum()
    }
}

impl Footprint for Vec<Bone> {
    fn footprint(&self) -> usize {
        self.iter().map(|b| size_of::<Bone>() + b.ik.links.len() * size_of::<IkLink>()).sum()
    }
}

impl Footprint for Vec<Morph> {
    fn footprint(&self) -> usize {
        // У морфов основной объём — в списках смещений, а не в самой структуре.
        self.iter()
            .map(|m| {
                let item = match &m.offsets {
                    MorphOffsets::Group(_) | MorphOffsets::Flip(_) => size_of::<GroupOffset>(),
                    MorphOffsets::Vertex(_) => size_of::<VertexOffset>(),
                    MorphOffsets::Bone(_) => size_of::<BoneOffset>(),
                    MorphOffsets::Uv { .. } => size_of::<UvOffset>(),
                    MorphOffsets::Material(_) => size_of::<MaterialOffset>(),
                    MorphOffsets::Impulse(_) => size_of::<ImpulseOffset>(),
                };
                size_of::<Morph>() + m.offsets.len() * item
            })
            .sum()
    }
}

impl Footprint for Vec<DisplayFrame> {
    fn footprint(&self) -> usize {
        self.iter().map(|f| size_of::<DisplayFrame>() + f.items.len() * size_of::<FrameItem>()).sum()
    }
}

impl Footprint for Vec<SoftBody> {
    fn footprint(&self) -> usize {
        self.iter().map(|s| size_of::<SoftBody>() + s.anchors.len() * size_of::<SoftBodyAnchor>() + s.pins.len() * 4).sum()
    }
}

macro_rules! saved_sections {
    ($($flag:ident => $field:ident: $ty:ty),+ $(,)?) => {
        /// Копии разделов модели. `None` — раздел не сохранялся.
        #[derive(Default)]
        pub(crate) struct Saved {
            $($field: Option<$ty>,)+
        }

        impl Saved {
            pub fn capture(pmx: &Pmx, sections: Sections) -> Self {
                Self { $($field: sections.contains(Sections::$flag).then(|| pmx.$field.clone()),)+ }
            }

            /// Обменять сохранённые разделы с разделами модели.
            pub fn swap(&mut self, pmx: &mut Pmx) {
                $(if let Some(value) = &mut self.$field {
                    std::mem::swap(value, &mut pmx.$field);
                })+
            }

            /// Какие из сохранённых разделов отличаются от того, что сейчас в модели.
            pub fn differing(&self, pmx: &Pmx) -> Sections {
                let mut out = Sections::NONE;
                $(if self.$field.as_ref().is_some_and(|value| *value != pmx.$field) {
                    out |= Sections::$flag;
                })+
                out
            }

            /// Добрать разделы, которых здесь ещё нет.
            pub fn absorb(&mut self, other: Self) {
                $(if self.$field.is_none() {
                    self.$field = other.$field;
                })+
            }

            /// Оставить только указанные разделы.
            pub fn retain(&mut self, keep: Sections) {
                $(if !keep.contains(Sections::$flag) {
                    self.$field = None;
                })+
            }

            pub fn sections(&self) -> Sections {
                let mut out = Sections::NONE;
                $(if self.$field.is_some() {
                    out |= Sections::$flag;
                })+
                out
            }

            pub fn bytes(&self) -> usize {
                0 $(+ self.$field.as_ref().map_or(0, Footprint::footprint))+
            }
        }
    };
}

saved_sections! {
    HEADER => header: Header,
    INFO => info: ModelInfo,
    VERTICES => vertices: Vec<Vertex>,
    FACES => faces: Vec<u32>,
    TEXTURES => textures: Vec<String>,
    MATERIALS => materials: Vec<Material>,
    BONES => bones: Vec<Bone>,
    MORPHS => morphs: Vec<Morph>,
    FRAMES => display_frames: Vec<DisplayFrame>,
    BODIES => rigid_bodies: Vec<RigidBody>,
    JOINTS => joints: Vec<Joint>,
    SOFT_BODIES => soft_bodies: Vec<SoftBody>,
}
