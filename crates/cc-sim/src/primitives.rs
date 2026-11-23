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
use Status::{Implemented as Done, NotApplicable as NA};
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
    c(M::Run, O::WarpedWall, Done, "", "hitting the curved face at wall_run_min_speed or more runs up it: rise = (wall_run_factor·vx)²/2g"),
    c(M::Run, O::Bars, NA, "", "bars hang overhead; running passes beneath them"),
    c(M::Run, O::Rope, NA, "", "a rope hangs overhead; running passes beneath it"),
    c(M::Run, O::Trampoline, Done, "", "the bed is not ground: running onto it starts a low bounce at bounce_min_speed"),
    c(M::Run, O::Cannonball, Done, "", "a ball that hits the body knocks it back at knockback_speed into a stumble; each ball hits once"),
// ANCHOR_END: table_run
    // Jump
    c(M::Jump, O::Ground, Done, "W/↑/Space", "on press: vy = jump_speed; a press up to jump_buffer_ticks before landing counts"),
    c(M::Jump, O::Gap, Done, "W/↑/Space", "clears about run_speed × 2·jump_speed/g (≈6 m) at full speed"),
    c(M::Jump, O::Wall, Done, "W/↑/Space", "clears a wall whose top is below the apex (≈0.9 m) or lands on it"),
    c(M::Jump, O::LowBeam, Done, "W/↑/Space", "the head hits the underside; vertical speed drops to zero"),
    c(M::Jump, O::WarpedWall, Done, "W/↑/Space", "a jump just before the base adds its upward speed: rise = ((wall_run_factor·vx)² + vy²)/2g"),
    c(M::Jump, O::Bars, Done, "W, then Q or E", "jump to bring a hand within arm_reach of a bar, and press Q or E to hang from it"),
    c(M::Jump, O::Rope, Done, "W, then Q or E", "jump to bring a hand within arm_reach of the rope; the run's speed starts the swing"),
    c(M::Jump, O::Trampoline, Done, "W/↑/Space", "the bed returns restitution × impact speed; a jump pressed on contact adds jump_speed (at most bounce_max_speed)"),
    c(M::Jump, O::Cannonball, Done, "W/↑/Space", "jump over a ball fired low enough that its top is below the apex"),
    // Slide
    c(M::Slide, O::Ground, Done, "S/↓ while running", "needs speed ≥ slide_min_speed; body slide_height tall for slide_ticks"),
    c(M::Slide, O::Gap, Done, "", "sliding off an edge starts a fall"),
    c(M::Slide, O::Wall, Done, "", "a wall stops the slide"),
    c(M::Slide, O::LowBeam, Done, "S/↓", "passes beams higher than slide_height; crawls on if the slide ends beneath one"),
    c(M::Slide, O::WarpedWall, Done, "", "behaves like a wall: the slide stops at the base"),
    c(M::Slide, O::Bars, NA, "", "bars are overhead"),
    c(M::Slide, O::Rope, NA, "", "a rope is overhead"),
    c(M::Slide, O::Trampoline, NA, "", "the bed gives under the body; there is nothing firm to slide on"),
    c(M::Slide, O::Cannonball, Done, "S/↓ while running", "slide under a ball fired above slide_height"),
    // Brace
    c(M::Brace, O::Ground, Done, "hold S/↓ in the air", "landing faster than hard_landing_speed without a brace is a stumble"),
    c(M::Brace, O::Gap, NA, "", "nothing to land on"),
    c(M::Brace, O::Wall, Done, "hold S/↓ in the air", "dropping from a wall top: same rule as ground"),
    c(M::Brace, O::LowBeam, NA, "", "a beam is not a landing surface"),
    c(M::Brace, O::WarpedWall, Done, "hold S/↓ in the air", "dropping off the back platform: same rule as ground"),
    c(M::Brace, O::Bars, Done, "hold S/↓ after letting go", "dropping from the bars: same rule as ground"),
    c(M::Brace, O::Rope, Done, "hold S/↓ after letting go", "dropping from the rope: same rule as ground"),
    c(M::Brace, O::Trampoline, Done, "hold S/↓", "holding DOWN on contact absorbs the bounce: you stand on the bed"),
    c(M::Brace, O::Cannonball, NA, "", "a ball is not a landing surface"),
    // LedgeGrab
    c(M::LedgeGrab, O::Ground, NA, "", "flat ground has no edge to hang from"),
    c(M::LedgeGrab, O::Gap, Done, "Q or E, held", "falling short against the far edge, catch it once a hand is within arm_reach; hold to pull up"),
    c(M::LedgeGrab, O::Wall, Done, "Q or E, held", "touching a wall too high to jump, catch its top within arm_reach; hold to pull up"),
    c(M::LedgeGrab, O::LowBeam, NA, "", "a beam is crossed underneath, not climbed"),
    c(M::LedgeGrab, O::WarpedWall, Done, "Q or E, held", "catch the lip at the top of the wall run; hold to pull up"),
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
    c(M::Swing, O::Bars, Done, "Q/E alternately; A/D pump", "monkey bars: the free hand reaches the next bar only from a swing, d ≤ 2·arm_reach·sin θ"),
    c(M::Swing, O::Rope, Done, "Q or E, held; A/D pump", "pendulum θ'' = −(g/L)·sin θ; letting go drops you"),
    c(M::Swing, O::Trampoline, NA, "", "nothing to hang from"),
    c(M::Swing, O::Cannonball, NA, "", "nothing to hang from"),
    // Release
    c(M::Release, O::Ground, NA, "", "no swing to release"),
    c(M::Release, O::Gap, NA, "", "no swing to release"),
    c(M::Release, O::Wall, NA, "", "no swing to release"),
    c(M::Release, O::LowBeam, NA, "", "no swing to release"),
    c(M::Release, O::WarpedWall, NA, "", "no swing to release"),
    c(M::Release, O::Bars, Done, "let go of Q/E", "lache: fly on with the swing's tangential velocity and grab the next bar within reach"),
    c(M::Release, O::Rope, Done, "let go of Q/E", "fly off with the rope's tangential velocity"),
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
