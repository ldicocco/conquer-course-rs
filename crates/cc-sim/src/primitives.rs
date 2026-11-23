//! Step 0: the moves × obstacles table.
//!
//! The original game built obstacles one at a time and discovered the rules along the
//! way; its author's first advice was to list every pairing of moves and obstacles up
//! front and to fail the build on an empty cell. This module is that table. Adding a
//! variant to [`Move`] or [`ObstacleKind`] makes `every_cell_is_filled_exactly_once`
//! fail until each new pair has a row.

// ANCHOR: listed_enum
/// Declares an enum together with `ALL`, a list of its variants generated from the same
/// tokens, so the list can never miss one.
macro_rules! listed_enum {
    (
        $(#[$meta:meta])*
        pub enum $name:ident { $($(#[$vmeta:meta])* $variant:ident),+ $(,)? }
    ) => {
        $(#[$meta])*
        pub enum $name { $($(#[$vmeta])* $variant),+ }
        impl $name {
            pub const ALL: &'static [$name] = &[$($name::$variant),+];
        }
    };
}
// ANCHOR_END: listed_enum

// ANCHOR: enums
listed_enum! {
    /// What the body can do.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
    pub enum Move {
        Run,
        Jump,
        Slide,
        /// Bend the knees for a hard landing.
        Brace,
        /// Catch an edge with the hands and pull up.
        LedgeGrab,
        /// Hang and swing: monkey bars, rope.
        Swing,
        /// Let go in mid-swing and fly (lache).
        Release,
    }
}

listed_enum! {
    /// What a course is made of. `Gap` is not a piece (it is the absence of ground) but
    /// it is an obstacle, so it has a column. `Cannonball` is a moving obstacle: balls
    /// fired along the lane, timed from the course's seed (Step 3).
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
    pub enum ObstacleKind {
        Ground,
        Gap,
        Wall,
        LowBeam,
        WarpedWall,
        Bars,
        Rope,
        Trampoline,
        Cannonball,
    }
}
// ANCHOR_END: enums

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
// ANCHOR: status_cell
pub enum Status {
    /// The simulator implements this pair and tests cover it.
    Implemented,
    /// Designed, to be built in a later step.
    Planned,
    /// The pair has no meaning; `rule` says why.
    NotApplicable,
}

#[derive(Clone, Copy, Debug)]
pub struct Cell {
    pub mv: Move,
    pub on: ObstacleKind,
    pub status: Status,
    /// Keys involved, as the player sees them.
    pub keys: &'static str,
    /// The rule, in one line. Numbers refer to [`crate::Params`].
    pub rule: &'static str,
}
// ANCHOR_END: status_cell

// ANCHOR: aliases
const fn c(
    mv: Move,
    on: ObstacleKind,
    status: Status,
    keys: &'static str,
    rule: &'static str,
) -> Cell {
    Cell {
        mv,
        on,
        status,
        keys,
        rule,
    }
}

use Move as M;
use ObstacleKind as O;
use Status::{Implemented as Done, NotApplicable as NA, Planned};
// ANCHOR_END: aliases

// ANCHOR: table_run
// One row per line: this is data, and reads best as a table.
#[rustfmt::skip]
// ANCHOR: table
pub const TABLE: &[Cell] = &[
    // Run
    c(M::Run, O::Ground, Done, "A/D ←/→", "accelerate to run_speed; slow down when released; both held = neutral"),
    c(M::Run, O::Gap, Done, "", "running off an edge starts a fall; a jump is allowed for coyote_ticks more"),
    c(M::Run, O::Wall, Done, "", "a wall stops horizontal motion; the top of a wall is ground"),
    c(M::Run, O::LowBeam, Done, "", "a standing body hits a beam whose underside is below its head"),
    c(M::Run, O::WarpedWall, Planned, "", "run speed at the base sets how high the wall run goes"),
    c(M::Run, O::Bars, NA, "", "bars hang overhead; running passes beneath them"),
    c(M::Run, O::Rope, NA, "", "a rope hangs overhead; running passes beneath it"),
    c(M::Run, O::Trampoline, Planned, "", "the bed is not ground: running onto it starts a low bounce"),
    c(M::Run, O::Cannonball, Planned, "", "a ball that hits the body knocks it back into a stumble"),
// ANCHOR_END: table_run
    // Jump
    c(M::Jump, O::Ground, Done, "W/↑/Space", "on press: vy = jump_speed; a press up to jump_buffer_ticks before landing counts"),
    c(M::Jump, O::Gap, Done, "W/↑/Space", "clears about run_speed × 2·jump_speed/g (≈6 m) at full speed"),
    c(M::Jump, O::Wall, Done, "W/↑/Space", "clears a wall whose top is below the apex (≈0.9 m) or lands on it"),
    c(M::Jump, O::LowBeam, Done, "W/↑/Space", "the head hits the underside; vertical speed drops to zero"),
    c(M::Jump, O::WarpedWall, Planned, "W/↑/Space", "a jump at the base starts the wall run"),
    c(M::Jump, O::Bars, Planned, "W then Q/E", "jump to bring a hand within arm_reach of the first bar"),
    c(M::Jump, O::Rope, Planned, "W then hold E", "jump to bring a hand within arm_reach of the rope"),
    c(M::Jump, O::Trampoline, Planned, "W/↑/Space", "the bed returns its restitution × impact speed; a jump pressed on contact adds jump_speed"),
    c(M::Jump, O::Cannonball, Planned, "W/↑/Space", "jump over a ball fired low enough that its top is below the apex"),
    // Slide
    c(M::Slide, O::Ground, Done, "S/↓ while running", "needs speed ≥ slide_min_speed; body slide_height tall for slide_ticks"),
    c(M::Slide, O::Gap, Done, "", "sliding off an edge starts a fall"),
    c(M::Slide, O::Wall, Done, "", "a wall stops the slide"),
    c(M::Slide, O::LowBeam, Done, "S/↓", "passes beams higher than slide_height; crawls on if the slide ends beneath one"),
    c(M::Slide, O::WarpedWall, Planned, "", "behaves like a wall: the slide stops at the base"),
    c(M::Slide, O::Bars, NA, "", "bars are overhead"),
    c(M::Slide, O::Rope, NA, "", "a rope is overhead"),
    c(M::Slide, O::Trampoline, NA, "", "the bed gives under the body; there is nothing firm to slide on"),
    c(M::Slide, O::Cannonball, Planned, "S/↓ while running", "slide under a ball fired above slide_height"),
    // Brace
    c(M::Brace, O::Ground, Done, "hold S/↓ in the air", "landing faster than hard_landing_speed without a brace is a stumble"),
    c(M::Brace, O::Gap, NA, "", "nothing to land on"),
    c(M::Brace, O::Wall, Done, "hold S/↓ in the air", "dropping from a wall top: same rule as ground"),
    c(M::Brace, O::LowBeam, NA, "", "a beam is not a landing surface"),
    c(M::Brace, O::WarpedWall, Planned, "hold S/↓ in the air", "dropping off the back platform"),
    c(M::Brace, O::Bars, Planned, "hold S/↓ after letting go", "dropping from the bars"),
    c(M::Brace, O::Rope, Planned, "hold S/↓ after letting go", "dropping from the rope"),
    c(M::Brace, O::Trampoline, Planned, "hold S/↓ in the air", "bracing on landing absorbs the bounce: you stop on the bed"),
    c(M::Brace, O::Cannonball, NA, "", "a ball is not a landing surface"),
    // LedgeGrab
    c(M::LedgeGrab, O::Ground, NA, "", "flat ground has no edge to hang from"),
    c(M::LedgeGrab, O::Gap, Planned, "E", "catch the far edge when a hand is within arm_reach of it, then pull up"),
    c(M::LedgeGrab, O::Wall, Planned, "E", "catch the top of a wall too high to jump, then pull up"),
    c(M::LedgeGrab, O::LowBeam, NA, "", "a beam is crossed underneath, not climbed"),
    c(M::LedgeGrab, O::WarpedWall, Planned, "E", "catch the lip at the top of the wall run"),
    c(M::LedgeGrab, O::Bars, NA, "", "bars are caught with Swing"),
    c(M::LedgeGrab, O::Rope, NA, "", "a rope is caught with Swing"),
    c(M::LedgeGrab, O::Trampoline, NA, "", "a bed has no edge to hang from"),
    c(M::LedgeGrab, O::Cannonball, NA, "", "a flying ball can't be held"),
    // Swing
    c(M::Swing, O::Ground, NA, "", "nothing to hang from"),
    c(M::Swing, O::Gap, NA, "", "nothing to hang from"),
    c(M::Swing, O::Wall, NA, "", "walls are climbed with LedgeGrab"),
    c(M::Swing, O::LowBeam, NA, "", "too low to hang from"),
    c(M::Swing, O::WarpedWall, NA, "", "walls are climbed with LedgeGrab"),
    c(M::Swing, O::Bars, Planned, "Q/E alternately", "monkey bars: each grab needs the next bar within arm_reach of the free hand"),
    c(M::Swing, O::Rope, Planned, "hold E; A/D pump", "pendulum θ'' = −(g/L)·sin θ; letting go of E drops you"),
    c(M::Swing, O::Trampoline, NA, "", "nothing to hang from"),
    c(M::Swing, O::Cannonball, NA, "", "nothing to hang from"),
    // Release
    c(M::Release, O::Ground, NA, "", "no swing to release"),
    c(M::Release, O::Gap, NA, "", "no swing to release"),
    c(M::Release, O::Wall, NA, "", "no swing to release"),
    c(M::Release, O::LowBeam, NA, "", "no swing to release"),
    c(M::Release, O::WarpedWall, NA, "", "no swing to release"),
    c(M::Release, O::Bars, Planned, "let go of Q/E", "lache: fly on with the swing's tangential velocity to the next bar"),
    c(M::Release, O::Rope, Planned, "let go of E", "fly off with the rope's tangential velocity"),
    c(M::Release, O::Trampoline, NA, "", "no swing to release"),
    c(M::Release, O::Cannonball, NA, "", "no swing to release"),
];
// ANCHOR_END: table

/// The cell for a pair. Panics only if the table is incomplete, which the tests rule
/// out.
// ANCHOR: cell_fn
pub fn cell(mv: Move, on: ObstacleKind) -> &'static Cell {
    TABLE
        .iter()
        .find(|c| c.mv == mv && c.on == on)
        .unwrap_or_else(|| panic!("primitives table has no cell for {mv:?} × {on:?}"))
}
// ANCHOR_END: cell_fn

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    // ANCHOR: table_test
    fn every_cell_is_filled_exactly_once() {
        let mut missing = Vec::new();
        let mut doubled = Vec::new();
        for &mv in Move::ALL {
            for &on in ObstacleKind::ALL {
                match TABLE.iter().filter(|c| c.mv == mv && c.on == on).count() {
                    0 => missing.push((mv, on)),
                    1 => {}
                    _ => doubled.push((mv, on)),
                }
            }
        }
        assert!(
            missing.is_empty(),
            "empty cells in the primitives table: {missing:?}"
        );
        assert!(doubled.is_empty(), "cells listed twice: {doubled:?}");
        assert_eq!(TABLE.len(), Move::ALL.len() * ObstacleKind::ALL.len());
    }
    // ANCHOR_END: table_test

    #[test]
    // ANCHOR: table_why
    fn every_cell_says_why() {
        for c in TABLE {
            assert!(!c.rule.is_empty(), "{:?} × {:?} has no rule", c.mv, c.on);
            if c.status != Status::NotApplicable && c.mv != Move::Run {
                // Every active move except plain running is triggered by a key...
                let passive = c.keys.is_empty();
                // ...or is the consequence of another move (falling off, being stopped).
                let consequence = matches!(
                    c.on,
                    ObstacleKind::Gap | ObstacleKind::Wall | ObstacleKind::WarpedWall
                );
                assert!(
                    !passive || consequence,
                    "{:?} × {:?} names no key",
                    c.mv,
                    c.on
                );
            }
        }
    }
    // ANCHOR_END: table_why
}
