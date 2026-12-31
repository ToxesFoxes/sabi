# Vendored crates

`mmd-anim-physics-bullet` 0.5.8 (MIT, https://crates.io/crates/mmd-anim-physics-bullet) with the Bullet Physics
sources it bundles (zlib, see `vendor/bullet3/LICENSE.txt`).

Two lines are changed in `native/mmd_bullet_api.cpp`, both marked with "Sabi:". They make joints and contacts work
as in Bullet 2.75, the version inside MikuMikuDance.

Two functions are added, also marked with "Sabi:": `push_rigidbody` and `stop_rigidbody` in `native/mmd_bullet_api.cpp`,
its header and `src/native.rs`. Impulse morphs of PMX 2.1 need them.
