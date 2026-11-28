//! Lessons (Step 7): every number of the Dojo and the Labs comes from the referee.
//!
//! - [`dojo`]: physics. A jump against the parabola, and the integrator at other steps;
//!   a swing's period against its amplitude; a trampoline's energy.
//! - [`labs`]: computer science. Greedy against A* on the same course; the timing of
//!   two presses as a map; determinism, and how far one changed tick goes.
//!
//! The crate computes data, the game draws it (`cc-game/src/lab.rs`) and the command
//! line prints it (`cc-cli lab`). Like the solver it depends only on the referee, so a
//! lesson's numbers are the same in the game, in a browser, and in the book.

pub mod dojo;
pub mod labs;

/// A course written in the lesson itself: lessons need simple, exact settings.
pub(crate) fn course(
    name: &str,
    finish_x: f32,
    pieces: Vec<cc_sim::Piece>,
) -> cc_sim::Course {
    cc_sim::Course {
        name: name.to_string(),
        seed: 0,
        spawn: (1.0, 0.0),
        finish_x,
        kill_y: -6.0,
        params: cc_sim::Params::EARTH,
        pieces,
    }
}
