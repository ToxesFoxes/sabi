//! Архив для отладки: сцена или модель вместе со всеми файлами, из которых она собрана, и журнал программы.
//! Программа только сохраняет его на диск; передаёт архив сам человек.

#[macro_use]
extern crate sabi_ui;

mod desk;
mod gather;
mod pack;

pub use desk::{Desk, Source};
pub use gather::{Gather, Item, Kind, Places};
pub use pack::{Draft, Extra, Picks, write};
