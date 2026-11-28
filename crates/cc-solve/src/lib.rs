//! The solver (Step 5): the referee asked "can this course be cleared, and how fast?"
//!
//! - [`policy`]: what a run does between decisions (the autopilot's base input) and
//!   the decisions themselves.
//! - [`plan`]: a run as the ticks of its decisions, played by the referee.
//! - [`search`]: greedy best-first and A* over decision points, resumable.
//! - [`windows`]: timing windows of a plan's presses, and a route's difficulty.
//! - [`tune`]: "make it easier" and "suggest fixes" (Step 6), judged by the search.
//!
//! Like the server, the solver judges nothing itself: every state it considers is
//! `cc_sim::step`'s, and every route it returns is a tape that `cc_sim::replay`
//! finishes. It depends on `cc-sim` and nothing else (and `libm` for one cosine), so
//! it builds for WebAssembly as the game does.

pub mod plan;
pub mod policy;
pub mod search;
pub mod tune;
pub mod windows;

pub use plan::{Plan, Press, run_plan, state_at};
pub use policy::{Choice, base_input};
pub use search::{
    Limits, Search, Solution, Stats, Status, Strategy, progress, solve, speed_bound,
};
pub use tune::{
    Change, Easier, Evaluation, FixSettings, MakeEasier, Proposal, Score, SuggestFixes,
    nudge,
};
pub use windows::{Difficulty, Window, WindowSearch, difficulty, timing_windows};
