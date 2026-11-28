//! Clips from state: what the runner looks like is a function of the referee's
//! state, and nothing flows back.
//!
//! [`drive`] reads a [`SimState`] and says which clips to show, at which phase and
//! weight, how far to tilt the body, and where the hands must be. It keeps no memory:
//! a replay, a ghost or a jump to any tick looks the same every time, because the
//! same state gives the same pose.

use cc_sim::course::Hold;
use cc_sim::{Mode, SimState, Track, hold_in_reach, ledge_in_reach};
use glam::Vec2;

use crate::clips::Clip;

// ANCHOR: constants
/// Distance run in one full running cycle (two steps), m. The phase comes from the
/// distance, not the time, so the feet keep pace with the ground at any speed.
pub const STRIDE: f32 = 2.6;
/// Height climbed in one cycle up a warped wall, m.
pub const WALL_STRIDE: f32 = 1.0;
/// The running clip is fully in from this speed, m/s; slower, it blends with
/// standing.
pub const FULL_RUN: f32 = 1.5;
/// One breath while standing, in ticks of the simulator's clock.
pub const BREATH_TICKS: u32 = 240;
/// Angular speed at which a swing's legs are fully trailing or piked, rad/s.
pub const SWING_OMEGA: f32 = 3.0;
/// On a rope, the second hand holds this far below the first, m: nearer its
/// shoulder, so in reach (above, it would be arm_reach + HAND_GAP away).
pub const HAND_GAP: f32 = 0.15;
// ANCHOR_END: constants

// ANCHOR: drive_types
/// One clip to show.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layer {
    pub clip: Clip,
    /// Where in the clip, 0 to 1.
    pub phase: f32,
    /// How much of it, 0 to 1. The weights of a [`Drive`] add up to 1.
    pub weight: f32,
}

/// The pose a state asks for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Drive {
    /// At most two clips: the second has weight 0 when there is only one.
    pub layers: [Layer; 2],
    /// The whole body's angle about the lane's z axis, around the feet, radians: the
    /// swing's angle while hanging (the referee's body is a straight line from the
    /// feet to the hands), 0 otherwise.
    pub tilt: f32,
    /// Where each hand must be, in the lane (x, y), by [`cc_sim::Hand::index`]: on
    /// the hold or the ledge it holds, or reaching for one the referee says is in
    /// reach. `None` leaves the hand to the clip.
    pub hands: [Option<Vec2>; 2],
}
// ANCHOR_END: drive_types

fn layer(clip: Clip, phase: f32, weight: f32) -> Layer {
    Layer {
        clip,
        phase,
        weight,
    }
}

/// The fractional part: a phase that wraps around.
fn wrap(v: f32) -> f32 {
    v - v.floor()
}

/// The point `dist` m from a hold's anchor along a line at `angle` from straight
/// down (the referee's own geometry).
fn along(h: Hold, dist: f32, angle: f32) -> Vec2 {
    Vec2::new(
        h.x + dist * libm::sinf(angle),
        h.y - dist * libm::cosf(angle),
    )
}

/// The point of a hold nearest a shoulder at height `sy`, as the referee measures
/// reach: the bar, or the rope hanging straight down.
fn nearest(h: Hold, sy: f32) -> Vec2 {
    Vec2::new(h.x, sy.clamp(h.y - h.length, h.y))
}

// ANCHOR: drive
/// The pose for state `s` on `track`.
pub fn drive(track: &Track, s: &SimState) -> Drive {
    let p = &track.params;
    let one = |clip, phase| [layer(clip, phase, 1.0), layer(Clip::Idle, 0.0, 0.0)];
    let ticks = |left: u16, total: u16| 1.0 - f32::from(left) / f32::from(total.max(1));
    let layers = match s.mode {
        Mode::Running => {
            let run = (s.vx.abs() / FULL_RUN).min(1.0);
            let ran = f32::from(s.facing) * s.x / STRIDE;
            let breath = (s.tick % BREATH_TICKS) as f32 / BREATH_TICKS as f32;
            [
                layer(Clip::Run, wrap(ran), run),
                layer(Clip::Idle, breath, 1.0 - run),
            ]
        }
        Mode::Airborne => {
            // Take-off at +jump_speed, the apex at 0, falling at -jump_speed.
            let rise = (p.jump_speed - s.vy) / (2.0 * p.jump_speed);
            let brace = if s.bracing { 1.0 } else { 0.0 };
            [
                layer(Clip::Air, rise.clamp(0.0, 1.0), 1.0 - brace),
                layer(Clip::Brace, 0.0, brace),
            ]
        }
        Mode::Sliding { ticks_left } => {
            one(Clip::Slide, ticks(ticks_left, p.slide_ticks))
        }
        Mode::Stumbling { ticks_left } => {
            one(Clip::Stumble, ticks(ticks_left, p.stumble_ticks))
        }
        Mode::WallRun => one(Clip::WallRun, wrap(s.y / WALL_STRIDE)),
        Mode::Hanging { omega, .. } => {
            let swing = (omega / SWING_OMEGA).clamp(-1.0, 1.0);
            one(Clip::Hang, 0.5 + 0.5 * swing)
        }
        Mode::Ledge { x, top, face, .. } => {
            one(Clip::Climb, climbed(track, s, x, top, face))
        }
        Mode::Finished => one(Clip::Finish, 0.0),
        Mode::Fallen => one(Clip::Fall, 0.0),
    };
    let tilt = match s.mode {
        Mode::Hanging { angle, .. } => angle,
        _ => 0.0,
    };
    Drive {
        layers,
        tilt,
        hands: hands(track, s),
    }
}
// ANCHOR_END: drive

// ANCHOR: climbed
/// How far a pull-up has gone, as the Climb clip's phase: up to 0.75 while the feet
/// rise from a hang at full reach to the ledge's top, the rest while they step onto
/// it.
fn climbed(track: &Track, s: &SimState, x: f32, top: f32, face: i8) -> f32 {
    let p = &track.params;
    let reach = p.overhead_reach();
    if s.y < top {
        0.75 * ((s.y - (top - reach)) / reach).clamp(0.0, 1.0)
    } else {
        let target = x + f32::from(face) * p.body_width * 0.5;
        let left = (target - s.x).abs() / p.body_width;
        0.75 + 0.25 * (1.0 - left).clamp(0.0, 1.0)
    }
}
// ANCHOR_END: climbed

// ANCHOR: hands
/// Where the hands go. Holding: on the hold (the referee's point, at its angle) or
/// on the ledge. Free: toward a hold or a ledge only when the referee's own reach
/// test says a grab would succeed, so the reaching arms tell the player that Q or E
/// works now.
fn hands(track: &Track, s: &SimState) -> [Option<Vec2>; 2] {
    match s.mode {
        Mode::Hanging {
            hold,
            hand,
            grip,
            angle,
            ..
        } => {
            let h = track.holds[usize::from(hold)];
            let free = if h.length > 0.0 {
                // A rope: both hands on it, the free one a little lower.
                Some(along(h, (grip + HAND_GAP).min(h.length), angle))
            } else {
                // A bar: the free hand reaches for the next bar if it is in reach.
                let (_, sy) = s.shoulder(track);
                hold_in_reach(track, s)
                    .map(|i| nearest(track.holds[usize::from(i)], sy))
            };
            let mut out = [None; 2];
            out[hand.index()] = Some(along(h, grip, angle));
            out[hand.other().index()] = free;
            out
        }
        Mode::Ledge { x, top, .. } => [Some(Vec2::new(x, top)); 2],
        Mode::Running | Mode::Airborne | Mode::WallRun => {
            let (_, sy) = s.shoulder(track);
            let target = hold_in_reach(track, s)
                .map(|i| nearest(track.holds[usize::from(i)], sy))
                .or_else(|| ledge_in_reach(track, s).map(|l| Vec2::new(l.x, l.y)));
            [target; 2]
        }
        Mode::Sliding { .. }
        | Mode::Stumbling { .. }
        | Mode::Fallen
        | Mode::Finished => [None; 2],
    }
}
// ANCHOR_END: hands

// ANCHOR: between
/// A state between two consecutive ticks, for drawing at the frame's time: the
/// continuous numbers interpolated, everything else from `after`. A swing's angle is
/// interpolated only when both ticks hang from the same hold.
pub fn between(before: &SimState, after: &SimState, t: f32) -> SimState {
    let mix = |a: f32, b: f32| a + (b - a) * t;
    let mut s = after.clone();
    s.x = mix(before.x, after.x);
    s.y = mix(before.y, after.y);
    s.vx = mix(before.vx, after.vx);
    s.vy = mix(before.vy, after.vy);
    if let (
        Mode::Hanging {
            hold: was,
            angle: a0,
            omega: w0,
            ..
        },
        Mode::Hanging {
            hold, angle, omega, ..
        },
    ) = (before.mode, &mut s.mode)
        && was == *hold
    {
        *angle = mix(a0, *angle);
        *omega = mix(w0, *omega);
    }
    s
}
// ANCHOR_END: between
