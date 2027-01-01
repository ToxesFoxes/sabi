//! Эффекты MikuMikuEffect (`.fx`).
//!
//! Эффект — программа для Direct3D 9 на языке D3DX Effects, и его вид зависит
//! от мелочей этой библиотеки: какие состояния он ставит, как читает
//! аннотации, что умеет старый компилятор шейдеров. Поэтому эффекты не
//! переводятся на другой язык, а выполняются тем же Direct3D 9, что и в MMD:
//! кадр рисуется в память, без окна, и отдаётся вызывающему картинкой.
//! Вне Windows этой библиотеки нет, и крейт умеет только читать `.emd` и `.emm`.

mod emd;
mod emm;
pub use emd::{Emd, read_emd, write_emd};
pub use emm::{Emm, EmmAside, Entry, Flaw, Table, check_emm, is_known_version, read_emm, write_emm};

#[cfg(windows)]
mod compile;
#[cfg(windows)]
mod d3dx;
#[cfg(windows)]
mod engine;
#[cfg(windows)]
mod fx;
#[cfg(windows)]
mod sensor;

#[cfg(windows)]
pub use compile::{Compiled, Compiler, Wake, keep_compiled};
#[cfg(windows)]
pub use engine::{
    Aside, Check, Cloth, Control, EdgeSource, Engine, Failure, Frame, Look, MoreUv, Object, Paint, Pointer, about_device, failed,
};
#[cfg(windows)]
pub use fx::{Effect, OffscreenPlan, Order, Ruled};
#[cfg(windows)]
pub use sensor::{Refusal, Sensor};
