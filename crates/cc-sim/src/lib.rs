//! The ConquerCourse simulator: one deterministic step at 120 Hz.
//!
//! Everything that judges a run calls this crate: the game, the solver, the Dojo and
//! Labs, and the server. It depends on nothing but `serde` and `libm`, so it builds
//! for native targets and for `wasm32` alike, and a step is a plain function on a small
//! `Clone` struct that a search can copy millions of times.
//!
//! Determinism rules (enforced by tests and by `clippy.toml`):
//! - only `+ - * /` and `sqrt` on `f32`, which IEEE 754 makes exact everywhere;
//!   transcendental functions come from `libm` when they are needed;
//! - no `HashMap` iteration, no wall clock, no unseeded randomness;
//! - the state hash is computed field by field ([`hash::StableHasher`]).

pub mod cannon;
pub mod course;
pub mod hash;
pub mod input;
pub mod params;
pub mod primitives;
pub mod sim;
pub mod tape;

pub use cannon::{Ball, balls};
pub use course::{Course, CourseError, Piece, Track};
pub use input::Input;
pub use params::{BadParam, Params};
pub use sim::{Events, Hand, Mode, SimState, hold_in_reach, ledge_in_reach, step};
pub use tape::{
    BadTape, Golden, Outcome, RunSummary, Tape, WrongCourse, replay, summarize,
};

// ANCHOR: constants
/// Ticks per simulated second.
pub const TICK_HZ: u32 = 120;
/// Length of one tick in seconds.
pub const DT: f32 = 1.0 / TICK_HZ as f32;
// ANCHOR_END: constants

/// A tick count in seconds, for display. The simulator itself counts ticks.
pub const fn seconds(ticks: u32) -> f32 {
    ticks as f32 / TICK_HZ as f32
}
