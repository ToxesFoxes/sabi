//! Sabi Dance: MikuMikuDance на Rust. Окно поверх сцены из `mmd-scene`.

#[macro_use]
extern crate sabi_ui;

mod app;
mod ask;
mod backdrop;
pub mod cast;
mod colors;
pub mod command;
mod curve;
mod dialogs;
#[cfg(windows)]
mod effect_frame;
mod effects;
mod enhance;
mod export;
mod fault;
mod files;
mod hand;
mod i18n;
mod kinect;
pub mod layouts;
mod legacy;
mod lips;
mod mapping;
mod media;
mod modern;
mod picker;
mod pictures;
mod report;
mod rig;
mod run;
pub mod settings;
mod sheets;
mod sound;
mod theme;
mod timeline;
mod view;
mod widgets;

pub use app::{APP_NAME, App, Launch, version};
