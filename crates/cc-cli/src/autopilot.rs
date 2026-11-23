//! A greedy rollout policy: hold RIGHT, and press JUMP or DOWN only when holding RIGHT
//! alone would fail within the look-ahead window.
//!
//! It exists to produce golden tapes for Step 1. It is not the solver: it looks one
//! decision ahead, can be trapped, and finds no optimal runs. Step 5 (`cc-solve`)
//! replaces it with a search over decision points, and the Search Lab can show this
//! policy as the "greedy" baseline.

use cc_sim::{Events, Input, Mode, SimState, Tape, Track, step};

// ANCHOR: constants
/// Look-ahead distance, m. Distance, not time: with a time window, slowing down
/// "survives" by pushing the failure past the window.
const LOOKAHEAD_M: f32 = 9.0;
/// Give up a rollout after this many ticks (crawling under a long beam is slow).
const MAX_ROLLOUT_TICKS: u32 = 900;
/// After reaching the goal, the body must stay on the ground this many ticks. Without
/// it, a goal a few centimeters before an edge makes success depend on where the last
/// tick happens to land.
const SETTLE_TICKS: u32 = 12;
/// A press must get at least this much farther on the ground than not pressing, m.
const MIN_GAIN_M: f32 = 0.5;
/// Below this speed the policy never waits for a later press, m/s.
const MIN_WAIT_SPEED: f32 = 0.5;
// ANCHOR_END: constants

// ANCHOR: base_input
/// What the policy holds when it has nothing to decide: RIGHT, and a brace while
/// falling.
fn base_input(s: &SimState) -> Input {
    if s.mode == Mode::Airborne && s.vy < 0.0 {
        Input::RIGHT.with(Input::DOWN)
    } else {
        Input::RIGHT
    }
}
// ANCHOR_END: base_input

// ANCHOR: rollout
struct Rollout {
    /// Reached the goal and stayed on the ground.
    ok: bool,
    /// Farthest x at which the body stood on the ground before the rollout ended.
    reach: f32,
}

/// Apply `first` for one tick, then the base input. Does the run cover the look-ahead
/// distance without falling or running into anything?
fn rollout(track: &Track, s: &SimState, first: Input, steps: &mut u64) -> Rollout {
    let goal = s.x + LOOKAHEAD_M;
    let mut r = s.clone();
    let mut input = first;
    let mut settled = 0;
    let mut reach = s.x;
    for _ in 0..MAX_ROLLOUT_TICKS {
        step(track, &mut r, input);
        *steps += 1;
        if r.events.has(Events::BLOCKED) {
            return Rollout { ok: false, reach };
        }
        if r.mode.is_grounded() {
            reach = reach.max(r.x);
        }
        match r.mode {
            Mode::Finished => {
                return Rollout {
                    ok: true,
                    reach: f32::INFINITY,
                };
            }
            Mode::Fallen => return Rollout { ok: false, reach },
            _ if r.x >= goal && r.mode.is_grounded() => {
                settled += 1;
                if settled >= SETTLE_TICKS {
                    return Rollout { ok: true, reach };
                }
            }
            _ => settled = 0,
        }
        input = base_input(&r);
    }
    Rollout { ok: false, reach }
}
// ANCHOR_END: rollout

// ANCHOR: worth_it
/// Does pressing `candidate` now succeed, and get clearly farther than `base` does?
fn worth_it(
    track: &Track,
    s: &SimState,
    candidate: Input,
    base: &Rollout,
    steps: &mut u64,
) -> bool {
    let r = rollout(track, s, candidate, steps);
    r.ok && r.reach >= base.reach + MIN_GAIN_M
}
// ANCHOR_END: worth_it

pub struct AutopilotResult {
    pub tape: Tape,
    /// Simulator steps spent, including look-ahead.
    pub steps: u64,
}

// ANCHOR: autopilot
pub fn autopilot(track: &Track, max_ticks: u32) -> AutopilotResult {
    let mut s = SimState::spawn(track);
    let mut tape = Tape::new(track.fingerprint);
    let mut steps = 0;
    while !s.mode.is_final() && s.tick < max_ticks {
        let base = base_input(&s);
        let mut choice = base;
        let base_run = rollout(track, &s, base, &mut steps);
        if !base_run.ok {
            for extra in [Input::JUMP, Input::DOWN] {
                let candidate = base.with(extra);
                // Only a fresh press does anything.
                if !candidate.pressed_since(s.prev_input).has(extra)
                    || !worth_it(track, &s, candidate, &base_run, &mut steps)
                {
                    continue;
                }
                // ANCHOR: last_moment
                // Act at the last moment: if the same press still works one tick later,
                // wait. Without this, the policy presses as early as possible and, for
                // example, slides toward a gap only because slowing down postpones the
                // fall past the look-ahead.
                let mut later = s.clone();
                step(track, &mut later, base);
                steps += 1;
                let later_candidate = base_input(&later).with(extra);
                let can_wait = s.vx.abs() >= MIN_WAIT_SPEED
                    && !later.mode.is_final()
                    && later_candidate.pressed_since(later.prev_input).has(extra)
                    && worth_it(track, &later, later_candidate, &base_run, &mut steps);
                if !can_wait {
                    choice = candidate;
                }
                break;
                // ANCHOR_END: last_moment
            }
        }
        tape.record(s.tick, choice);
        step(track, &mut s, choice);
        steps += 1;
    }
    AutopilotResult { tape, steps }
}
// ANCHOR_END: autopilot
