//! Plans: a run as the ticks of its decisions. Between decisions the base policy
//! drives, so a plan of a dozen presses describes a whole run, and moving one press
//! (a timing window) re-plays everything after it with the policy adapting.

use cc_sim::{SimState, Tape, Track, step};

use crate::policy::{Choice, base_input};

// ANCHOR: plan
/// One decision: at `tick`, take `choice` instead of the base input.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Press {
    pub tick: u32,
    pub choice: Choice,
}

/// A run as its decisions, in order of their ticks.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Plan {
    pub presses: Vec<Press>,
}

/// Play a plan from the spawn: the base policy every tick, a press at its tick (if it
/// does anything there; a press that has become useless is skipped, as a player's
/// would be). Stops when the run ends or at `max_ticks`. Returns the final state and
/// the tape of held inputs, which replays to the same state with `cc_sim::replay`.
pub fn run_plan(track: &Track, plan: &Plan, max_ticks: u32) -> (SimState, Tape) {
    let mut s = SimState::spawn(track);
    let mut tape = Tape::new(track.fingerprint);
    let mut presses = plan.presses.iter().peekable();
    while !s.mode.is_final() && s.tick < max_ticks {
        let base = base_input(track, &s);
        let mut input = base;
        // Presses at ticks already passed (out of order) are dropped.
        while presses.next_if(|p| p.tick < s.tick).is_some() {}
        if let Some(press) = presses.next_if(|p| p.tick == s.tick) {
            input = press.choice.input(base, &s).unwrap_or(base);
        }
        tape.record(s.tick, input);
        step(track, &mut s, input);
    }
    (s, tape)
}
// ANCHOR_END: plan

// ANCHOR: state_at
/// The state a plan reaches at `tick` (or where it ends, if it ends before).
pub fn state_at(track: &Track, plan: &Plan, tick: u32) -> SimState {
    run_plan(track, plan, tick).0
}
// ANCHOR_END: state_at
