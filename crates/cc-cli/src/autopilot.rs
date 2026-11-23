//! A greedy rollout policy: hold RIGHT, and press JUMP, DOWN or a grab, or let go,
//! only when holding RIGHT alone would fail within the look-ahead window.
//!
//! It exists to produce golden tapes for Step 1. It is not the solver: it looks one
//! decision ahead, can be trapped, and finds no optimal runs. Step 5 (`cc-solve`)
//! replaces it with a search over decision points, and the Search Lab can show this
//! policy as the "greedy" baseline.

use cc_sim::course::Surface;
use cc_sim::{
    Events, Hand, Input, Mode, SimState, Tape, Track, hold_in_reach, ledge_in_reach,
    step,
};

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
/// falling. From Step 3 also: hold on with the hand that holds; take a bar or rope
/// ahead as soon as one is in reach; on monkey bars, the free hand takes the next bar
/// when it can; at the top of a wall run, catch the lip.
fn base_input(track: &Track, s: &SimState) -> Input {
    // A grab is a fresh press: a key held since the last tick grabs nothing new.
    let press = |hand: Hand| {
        if s.prev_input.has(hand.key()) {
            Input::NONE
        } else {
            hand.key()
        }
    };
    let ahead_of = |x: f32| {
        hold_in_reach(track, s).is_some_and(|i| track.holds[usize::from(i)].x > x)
    };
    match s.mode {
        Mode::Hanging { hold, hand, .. } => {
            let mut input = Input::RIGHT | hand.key();
            if ahead_of(track.holds[usize::from(hold)].x) {
                input |= press(hand.other());
            }
            input
        }
        Mode::Ledge { hand, .. } => Input::RIGHT | hand.key(),
        Mode::WallRun if ledge_in_reach(track, s).is_some() => {
            Input::RIGHT | press(Hand::Right)
        }
        Mode::Airborne => {
            // No brace above a trampoline: a brace stops the bounce.
            let mut input = if s.vy < 0.0 && !over_bed(track, s) {
                Input::RIGHT | Input::DOWN
            } else {
                Input::RIGHT
            };
            if ahead_of(s.x) {
                input |= press(Hand::Right);
            }
            input
        }
        _ => Input::RIGHT,
    }
}

/// Is there a trampoline bed under the feet?
fn over_bed(track: &Track, s: &SimState) -> bool {
    track.solids.iter().any(|b| {
        matches!(b.surface, Surface::Bed { .. })
            && (b.x0..=b.x1).contains(&s.x)
            && b.y1 <= s.y
    })
}
// ANCHOR_END: base_input

// ANCHOR: rollout
struct Rollout {
    /// Reached the goal and stayed on the ground, or caught a hold ahead.
    ok: bool,
    /// Farthest x at which the body stood on the ground (or the hold it caught)
    /// before the rollout ended.
    reach: f32,
}

/// Where a state is along the course: its feet, or the hold it hangs from.
fn progress(track: &Track, s: &SimState) -> f32 {
    match s.mode {
        Mode::Hanging { hold, .. } => track.holds[usize::from(hold)].x,
        _ => s.x,
    }
}

/// Apply `first` for one tick, then the base input. Does the run cover the look-ahead
/// distance without falling or running into anything?
fn rollout(track: &Track, s: &SimState, first: Input, steps: &mut u64) -> Rollout {
    let goal = s.x + LOOKAHEAD_M;
    let mut r = s.clone();
    let mut input = first;
    let mut settled = 0;
    let start = progress(track, s);
    let mut reach = start;
    for _ in 0..MAX_ROLLOUT_TICKS {
        step(track, &mut r, input);
        *steps += 1;
        if r.events.has(Events::BLOCKED | Events::HIT) {
            return Rollout { ok: false, reach };
        }
        if r.mode.is_grounded() {
            reach = reach.max(r.x);
        }
        // Catching a hold ahead is progress enough: whether and when to let go of it
        // is the next decision, taken from there. (One decision at a time; without
        // this, a lache would need two in one rollout.)
        if r.events.has(Events::GRABBED) && matches!(r.mode, Mode::Hanging { .. }) {
            let x = progress(track, &r);
            if x >= start + MIN_GAIN_M {
                return Rollout { ok: true, reach: x };
            }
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
        input = base_input(track, &r);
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

// ANCHOR: choice
/// A decision the policy can take instead of its base input.
#[derive(Clone, Copy)]
enum Choice {
    /// Press a button on top of the base input.
    Press(Input),
    /// Let go of every hold.
    Release,
}

impl Choice {
    /// In the order they are tried.
    const ALL: [Choice; 4] = [
        Choice::Press(Input::JUMP),
        Choice::Press(Input::DOWN),
        Choice::Press(Input::GRAB_R),
        Choice::Release,
    ];

    /// The input that takes this decision in state `s`, if it does anything there.
    fn input(self, base: Input, s: &SimState) -> Option<Input> {
        match self {
            // Only a fresh press does anything.
            Choice::Press(button) => {
                let input = base | button;
                input
                    .pressed_since(s.prev_input)
                    .has(button)
                    .then_some(input)
            }
            Choice::Release => s
                .mode
                .is_attached()
                .then(|| base.without(Input::GRAB_L | Input::GRAB_R)),
        }
    }
}
// ANCHOR_END: choice

// ANCHOR: autopilot
pub fn autopilot(track: &Track, max_ticks: u32) -> AutopilotResult {
    let mut s = SimState::spawn(track);
    let mut tape = Tape::new(track.fingerprint);
    let mut steps = 0;
    while !s.mode.is_final() && s.tick < max_ticks {
        let base = base_input(track, &s);
        let mut chosen = base;
        let base_run = rollout(track, &s, base, &mut steps);
        if !base_run.ok {
            for choice in Choice::ALL {
                let Some(candidate) = choice.input(base, &s) else {
                    continue;
                };
                if !worth_it(track, &s, candidate, &base_run, &mut steps) {
                    continue;
                }
                // ANCHOR: last_moment
                // Act at the last moment: if the same decision still works one tick
                // later, wait. Without this, the policy presses as early as possible
                // and, for example, slides toward a gap only because slowing down
                // postpones the fall past the look-ahead.
                let mut later = s.clone();
                step(track, &mut later, base);
                steps += 1;
                // Waiting must not itself fail: a hit (or a wall) on the tick waited
                // for is not undone by acting after it.
                let can_wait = s.vx.abs() >= MIN_WAIT_SPEED
                    && !later.mode.is_final()
                    && !later.events.has(Events::BLOCKED | Events::HIT)
                    && choice.input(base_input(track, &later), &later).is_some_and(
                        |c| worth_it(track, &later, c, &base_run, &mut steps),
                    );
                if !can_wait {
                    chosen = candidate;
                }
                break;
                // ANCHOR_END: last_moment
            }
        }
        tape.record(s.tick, chosen);
        step(track, &mut s, chosen);
        steps += 1;
    }
    AutopilotResult { tape, steps }
}
// ANCHOR_END: autopilot
