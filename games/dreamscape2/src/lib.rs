//! **Dreamscape: Reforged** — the dream-escape roguelike, rebuilt from
//! scratch on the newest Jame engine systems.
//!
//! The library half is headless game logic (dream generation, cards, run
//! state, meta persistence). `session::Session` owns the world, the rules,
//! the per-frame `update` and the egui screens, and runs without a GPU when
//! built through `Session::headless` — which is how `tests/descent.rs` and
//! `tests/stress.rs` drive a whole run. `main.rs` adds only the window: GPU
//! resources, the renderer and the egui frame.

pub mod booklet;
pub mod cards;
pub mod gen;
pub mod rng;
pub mod run;
pub mod session;
