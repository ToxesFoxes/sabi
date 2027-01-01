//! Позы и движения: по ключам VMD рассчитывается положение костей модели
//! и деформируются её вершины. Физика не считается: части модели, которые
//! в MMD ведёт физика (волосы, юбки), движутся вместе со своими костями.

mod motion;
mod rig;
mod scene;
mod skin;

pub use glam;
pub use motion::{BoneSample, Motion, Track, bezier, bezier_in, motion_name};
pub use rig::{BoneShift, Inputs, Pose, Rig, Staged};
pub use scene::{CameraSample, CameraTrack, LightTrack};
pub use skin::{Deformed, Tints, centred, deform, deform_into, morphed_materials, morphed_materials_strictly, skin_vertex};
