//! Сцена MMD без окна: модели и аксессуары с ключами, камера, свет, правка
//! шкалы кадров с отменой, позы, физика и проекты `.pmm`.
//!
//! Правило одно, как в MMD: на экране всегда «нынешнее» состояние (`now`).
//! Переход на кадр заполняет его из ключей, правка меняет только его, а
//! «register» записывает его ключом.

mod asset;
mod edit;
mod file;
mod project;
mod stage;
mod studio;
mod track;
mod vac;

pub use asset::{Asset, Panel, RowGroup};
pub use edit::{Channel, Clipboard, PoseClip, RangeKind, mirrored_name};
pub use file::{Desk, Missing, Opened, Resolution, camera_vmd, find_file, model_vmd};
pub use glam;
pub use pmx_physics::MMD_STEP;
pub use project::*;
pub use stage::{Found, PhysicsMode, Places, Stage, Staging};
pub use studio::{Studio, Target};
pub use track::{Blend, Key, Lane, Track};
pub use vac::Vac;

/// Поворот по углам в том виде, в каком их показывает MMD: градусы, Y и Z с обратным знаком.
pub fn angles_to_rotation(degrees: [f32; 3]) -> glam::Quat {
    let [x, y, z] = degrees.map(f32::to_radians);
    glam::Quat::from_euler(glam::EulerRot::YXZ, -y, x, -z)
}

pub fn rotation_to_angles(rotation: glam::Quat) -> [f32; 3] {
    let (y, x, z) = rotation.normalize().to_euler(glam::EulerRot::YXZ);
    [x, -y, -z].map(|v| v.to_degrees() + 0.0)
}
