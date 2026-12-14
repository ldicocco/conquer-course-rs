//! The base policy and the choices on top of it: what a run does between decisions,
//! and the decisions themselves.
//!
//! The policy was the autopilot's (Chapters 6 and 11); Step 5 moved it here so that
//! the autopilot and the solver share it. A run of the solver, a replay of its plan
//! and a timing-window probe all call these functions, so they agree on every tick.

use cc_sim::course::Surface;
use cc_sim::{
    Hand, Input, Mode, SimState, Track, balls, hold_in_reach, ledge_in_reach,
};

// ANCHOR: base_input
/// What the policy holds when it has nothing to decide: RIGHT, and a brace while
/// falling. From Step 3 also: hold on with the hand that holds; take a bar or rope
/// ahead as soon as one is in reach; on monkey bars, the free hand takes the next bar
/// when it can; at the top of a wall run, catch the lip.
pub fn base_input(track: &Track, s: &SimState) -> Input {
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

// ANCHOR: slide_under
/// How far ahead a slide is worth considering, m: a slide from full speed covers about
/// this much before it ends.
const SLIDE_AHEAD: f32 = 6.0;

/// How far ahead a cannonball is worth sliding under, m: the ball and the runner close
/// in on each other, so a ball is reached from farther away than a beam.
const BALL_AHEAD: f32 = 14.0;

/// A slide only slows a runner down, unless there is something to pass under: a solid
/// whose underside is between the feet and the head, starting within `SLIDE_AHEAD`,
/// or a cannonball in flight within `BALL_AHEAD`, low enough to hit a standing body.
pub fn something_to_slide_under(track: &Track, s: &SimState) -> bool {
    let head = s.y + track.params.body_height;
    let beam = track.solids.iter().any(|b| {
        b.x1 > s.x && b.x0 < s.x + SLIDE_AHEAD && b.y0 > s.y + 0.05 && b.y0 < head
    });
    beam || balls(track, s.tick).any(|b| {
        b.x + b.radius > s.x && b.x < s.x + BALL_AHEAD && b.y - b.radius < head
    })
}
// ANCHOR_END: slide_under

/// Is there a trampoline bed under the feet?
pub fn over_bed(track: &Track, s: &SimState) -> bool {
    track.solids.iter().any(|b| {
        matches!(b.surface, Surface::Bed { .. })
            && (b.x0..=b.x1).contains(&s.x)
            && b.y1 <= s.y
    })
}
// ANCHOR_END: base_input

// ANCHOR: choice
/// A decision the policy can take instead of its base input.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Choice {
    /// Press JUMP on top of the base input.
    Jump,
    /// Press DOWN: a slide on the ground, a brace above a trampoline.
    Slide,
    /// Press E: take a hold or a ledge in reach.
    Grab,
    /// Let go of every hold.
    Release,
}

impl Choice {
    /// In the order they are tried.
    pub const ALL: [Choice; 4] =
        [Choice::Jump, Choice::Slide, Choice::Grab, Choice::Release];

    /// The button this choice presses; a release presses none.
    pub const fn button(self) -> Option<Input> {
        match self {
            Choice::Jump => Some(Input::JUMP),
            Choice::Slide => Some(Input::DOWN),
            Choice::Grab => Some(Input::GRAB_R),
            Choice::Release => None,
        }
    }

    /// The input that takes this decision in state `s`, if it does anything there.
    pub fn input(self, base: Input, s: &SimState) -> Option<Input> {
        match self.button() {
            // Only a fresh press does anything.
            Some(button) => {
                let input = base | button;
                input
                    .pressed_since(s.prev_input)
                    .has(button)
                    .then_some(input)
            }
            None => s.mode.is_attached().then(|| base.without(Input::GRABS)),
        }
    }
}
// ANCHOR_END: choice

// ANCHOR: useful
impl Choice {
    /// Could this choice change anything in state `s`? The search tries a choice only
    /// where it can: a jump on the ground (or in coyote time), a slide at speed on the
    /// ground, a grab with something in reach, a release while holding. Pressing JUMP
    /// in the air only buffers a jump for the landing, which the search reaches anyway
    /// by waiting until the landing tick and pressing then; except above a trampoline,
    /// where the landing is the bounce and there is no landing tick to wait for. There,
    /// DOWN braces too, which stops the bounce (the base policy never braces on a bed).
    /// A slide is tried only with something to slide under
    /// (`something_to_slide_under`).
    pub fn useful(self, track: &Track, s: &SimState) -> bool {
        let falling_on_bed =
            s.mode == Mode::Airborne && s.vy < 0.0 && over_bed(track, s);
        match self {
            Choice::Jump => {
                s.mode.is_grounded()
                    || (s.mode == Mode::Airborne && s.coyote > 0)
                    || falling_on_bed
            }
            Choice::Slide => {
                (s.mode == Mode::Running
                    && s.vx.abs() >= track.params.slide_min_speed
                    && something_to_slide_under(track, s))
                    || falling_on_bed
            }
            Choice::Grab => {
                matches!(s.mode, Mode::Airborne | Mode::WallRun)
                    && (hold_in_reach(track, s).is_some()
                        || ledge_in_reach(track, s).is_some())
            }
            Choice::Release => s.mode.is_attached(),
        }
    }

    /// A short name, and the key a player presses for it (for the drum lane).
    pub fn label(self) -> (&'static str, &'static str) {
        match self {
            Choice::Jump => ("jump", "W"),
            Choice::Slide => ("slide", "S"),
            Choice::Grab => ("grab", "E"),
            Choice::Release => ("let go", "-E"),
        }
    }
}
// ANCHOR_END: useful
