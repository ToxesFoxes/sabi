//! Отрисовка моделей PMX на wgpu в стиле MikuMikuDance.
//!
//! Работа разбита на две части. `prepare` собирает буферы и читает текстуры
//! на процессоре — это можно делать в фоновом потоке. `Renderer` переносит
//! результат в видеопамять и рисует кадр в текстуру.

pub mod bones;
mod camera;
pub mod classic;
mod front;
pub mod gizmo;
mod gpu;
mod headless;
pub mod pick;
mod prepare;
mod refusal;
pub mod shapes;

pub use camera::Camera;
pub use glam;
pub use gpu::ShadowLook;
pub use gpu::floor_corners;
pub use gpu::{
    Actor, Backcloth, COLOR_FORMAT, FrameSettings, Guest, GuestView, Layer, Lens, LineSet, ModelGpu, Picture, PointInstance, Quality,
    RenderTarget, Renderer, SAMPLES, Shading, StageFrame, Sun, Wire,
};
pub use headless::{Headless, read_back};
pub use pick::PickView;
pub use prepare::{
    LineVertex, MaterialDesc, MeshVertex, NO_TINTS, PrepareOptions, PreparedModel, Strokes, TextureImage, TextureKey, describe_materials,
    geometry, load_texture, prepare, read_picture, visible_faces,
};
pub use refusal::{caught, frugal, sample_counts, shrunk};
pub use wgpu;
