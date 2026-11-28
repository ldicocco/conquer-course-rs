//! The state of a run and the step that advances it by one tick.

use std::fmt;
use std::ops::{BitOr, BitOrAssign};

use libm::{atan2f, cosf, sinf};
use serde::{Deserialize, Serialize};

use crate::DT;
use crate::cannon::balls;
use crate::course::{EPS, Hold, Ledge, Surface, Track};
use crate::hash::StableHasher;
use crate::input::Input;
use crate::params::Params;

// ANCHOR: hand
/// A hand, and the key that closes it: Q for the left, E for the right.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Hand {
    Left,
    Right,
}

impl Hand {
    /// Both hands, in the order a grab checks them when both keys were pressed.
    pub const BOTH: [Hand; 2] = [Hand::Right, Hand::Left];

    pub const fn key(self) -> Input {
        match self {
            Hand::Left => Input::GRAB_L,
            Hand::Right => Input::GRAB_R,
        }
    }

    pub const fn other(self) -> Hand {
        match self {
            Hand::Left => Hand::Right,
            Hand::Right => Hand::Left,
        }
    }

    /// Index into [`SimState::grab_buffer`].
    pub const fn index(self) -> usize {
        match self {
            Hand::Left => 0,
            Hand::Right => 1,
        }
    }
}
// ANCHOR_END: hand

// ANCHOR: mode
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Mode {
    /// On the ground, standing or running.
    Running,
    Airborne,
    Sliding {
        ticks_left: u16,
    },
    /// After a hard landing or a cannonball: slowed, no control.
    Stumbling {
        ticks_left: u16,
    },
    /// Fell below the kill plane. Final.
    Fallen,
    /// Crossed the finish line. Final.
    Finished,
    // ANCHOR: mode_step3
    /// Running up a warped wall: no control; gravity slows the climb.
    WallRun,
    /// Hanging by one hand from a bar or a rope: a pendulum about the hold.
    Hanging {
        /// Index into [`Track::holds`].
        hold: u16,
        hand: Hand,
        /// Distance from the hold's anchor to the hands, m (0 on a bar).
        grip: f32,
        /// Angle of the body from straight down, radians; positive with the feet
        /// toward +x.
        angle: f32,
        /// Angular speed, rad/s.
        omega: f32,
    },
    /// Hanging from the ledge at (`x`, `top`) and pulling up onto it. `face` is the
    /// direction of the climb, as in [`Ledge`].
    Ledge {
        hand: Hand,
        x: f32,
        top: f32,
        face: i8,
    },
    // ANCHOR_END: mode_step3
}
// ANCHOR_END: mode

impl Mode {
    // ANCHOR: mode_impl
    pub const fn is_final(self) -> bool {
        matches!(self, Mode::Fallen | Mode::Finished)
    }

    pub const fn is_grounded(self) -> bool {
        matches!(
            self,
            Mode::Running | Mode::Sliding { .. } | Mode::Stumbling { .. }
        )
    }

    /// Held in place by the hands: the mode, not gravity, moves the body.
    pub const fn is_attached(self) -> bool {
        matches!(self, Mode::Hanging { .. } | Mode::Ledge { .. })
    }
    // ANCHOR_END: mode_impl

    fn hash_into(self, h: &mut StableHasher) {
        match self {
            Mode::Running => h.u8(0),
            Mode::Airborne => h.u8(1),
            Mode::Sliding { ticks_left } => h.u8(2).u16(ticks_left),
            Mode::Stumbling { ticks_left } => h.u8(3).u16(ticks_left),
            Mode::Fallen => h.u8(4),
            Mode::Finished => h.u8(5),
            Mode::WallRun => h.u8(6),
            Mode::Hanging {
                hold,
                hand,
                grip,
                angle,
                omega,
            } => h
                .u8(7)
                .u16(hold)
                .u8(u8::from(hand == Hand::Right))
                .f32(grip)
                .f32(angle)
                .f32(omega),
            Mode::Ledge { hand, x, top, face } => h
                .u8(8)
                .u8(u8::from(hand == Hand::Right))
                .f32(x)
                .f32(top)
                .u8(face.cast_unsigned()),
        };
    }
}

// ANCHOR: events
/// What happened during the last tick, for sound, animation, the debug view and
/// lessons. Cleared at the start of every step.
#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Events(pub u16);
// ANCHOR_END: events

impl Events {
    // ANCHOR: event_flags
    pub const JUMPED: Events = Events(1 << 0);
    pub const LANDED: Events = Events(1 << 1);
    pub const HARD_LANDING: Events = Events(1 << 2);
    pub const BRACED: Events = Events(1 << 3);
    pub const SLID: Events = Events(1 << 4);
    pub const BLOCKED: Events = Events(1 << 5);
    pub const HEAD_BUMP: Events = Events(1 << 6);
    pub const FELL: Events = Events(1 << 7);
    pub const FINISHED: Events = Events(1 << 8);
    // ANCHOR_END: event_flags
    // ANCHOR: event_flags_step3
    pub const WALL_RUN: Events = Events(1 << 9);
    pub const GRABBED: Events = Events(1 << 10);
    pub const RELEASED: Events = Events(1 << 11);
    pub const CLIMBED: Events = Events(1 << 12);
    pub const BOUNCED: Events = Events(1 << 13);
    pub const HIT: Events = Events(1 << 14);
    // ANCHOR_END: event_flags_step3

    const NAMES: [(Events, &'static str); 15] = [
        (Events::JUMPED, "JUMPED"),
        (Events::LANDED, "LANDED"),
        (Events::HARD_LANDING, "HARD_LANDING"),
        (Events::BRACED, "BRACED"),
        (Events::SLID, "SLID"),
        (Events::BLOCKED, "BLOCKED"),
        (Events::HEAD_BUMP, "HEAD_BUMP"),
        (Events::FELL, "FELL"),
        (Events::FINISHED, "FINISHED"),
        (Events::WALL_RUN, "WALL_RUN"),
        (Events::GRABBED, "GRABBED"),
        (Events::RELEASED, "RELEASED"),
        (Events::CLIMBED, "CLIMBED"),
        (Events::BOUNCED, "BOUNCED"),
        (Events::HIT, "HIT"),
    ];

    pub const fn has(self, e: Events) -> bool {
        self.0 & e.0 != 0
    }

    /// Nothing happened.
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }
}

impl BitOr for Events {
    type Output = Events;

    fn bitor(self, rhs: Events) -> Events {
        Events(self.0 | rhs.0)
    }
}

impl BitOrAssign for Events {
    fn bitor_assign(&mut self, rhs: Events) {
        self.0 |= rhs.0;
    }
}

impl fmt::Debug for Events {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut names = Events::NAMES
            .iter()
            .filter(|&&(e, _)| self.has(e))
            .map(|&(_, name)| name);
        match names.next() {
            None => f.write_str("-"),
            Some(first) => {
                f.write_str(first)?;
                names.try_for_each(|name| write!(f, "|{name}"))
            }
        }
    }
}

// ANCHOR: state
/// Everything a run needs to continue. `Clone` is cheap: the solver copies it at every
/// branch.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SimState {
    pub tick: u32,
    /// Feet position (center bottom of the body), m.
    pub x: f32,
    pub y: f32,
    pub vx: f32,
    pub vy: f32,
    /// +1 facing the finish, -1 facing back.
    pub facing: i8,
    pub mode: Mode,
    pub prev_input: Input,
    /// Ticks left in which a jump is still allowed after leaving the ground.
    pub coyote: u8,
    /// Ticks left in which a pressed jump is still waiting to happen.
    pub jump_buffer: u8,
    /// Ticks left in which a press of Q (left) or E (right) can still grab, indexed by
    /// [`Hand::index`].
    pub grab_buffer: [u8; 2],
    /// DOWN was held in the air during the last tick.
    pub bracing: bool,
    pub events: Events,
}
// ANCHOR_END: state

impl SimState {
    // ANCHOR: spawn
    pub fn spawn(track: &Track) -> SimState {
        SimState {
            tick: 0,
            x: track.spawn.0,
            y: track.spawn.1,
            vx: 0.0,
            vy: 0.0,
            facing: 1,
            mode: Mode::Running,
            prev_input: Input::NONE,
            coyote: track.params.coyote_ticks,
            jump_buffer: 0,
            grab_buffer: [0, 0],
            bracing: false,
            events: Events::default(),
        }
    }
    // ANCHOR_END: spawn

    // ANCHOR: height
    /// Current body height, m.
    pub fn height(&self, track: &Track) -> f32 {
        match self.mode {
            Mode::Sliding { .. } => track.params.slide_height,
            _ => track.params.body_height,
        }
    }
    // ANCHOR_END: height

    // ANCHOR: shoulder
    /// The shoulder: above the feet when upright, on the line from the hold to the
    /// feet when hanging. Reach is measured from here.
    pub fn shoulder(&self, track: &Track) -> (f32, f32) {
        let p = &track.params;
        match self.mode {
            Mode::Hanging {
                hold, grip, angle, ..
            } => along(track.holds[usize::from(hold)], grip + p.arm_reach, angle),
            _ => (self.x, self.y + p.shoulder_height),
        }
    }

    /// The center of mass: on the swing while hanging, `com_height` above the feet
    /// otherwise. A grab and a release keep it where it is (Chapter 11), so it moves
    /// continuously when the feet jump; the solver measures progress with it (Step 5).
    pub fn center_of_mass(&self, track: &Track) -> (f32, f32) {
        let p = &track.params;
        match self.mode {
            Mode::Hanging {
                hold, grip, angle, ..
            } => along(track.holds[usize::from(hold)], grip + p.swing_length, angle),
            _ => (self.x, self.y + com_height(p)),
        }
    }

    /// Was `hand`'s key pressed less than grab_buffer_ticks ago, and is it still held?
    pub fn wants_grab(&self, hand: Hand, input: Input) -> bool {
        self.grab_buffer[hand.index()] > 0 && input.has(hand.key())
    }
    // ANCHOR_END: shoulder

    // ANCHOR: state_hash
    /// A stable hash of the whole state, field by field.
    pub fn hash(&self) -> u64 {
        let mut h = StableHasher::new();
        h.u32(self.tick)
            .f32(self.x)
            .f32(self.y)
            .f32(self.vx)
            .f32(self.vy)
            .u8(self.facing.cast_unsigned());
        self.mode.hash_into(&mut h);
        h.u16(self.prev_input.0)
            .u8(self.coyote)
            .u8(self.jump_buffer)
            .u8(self.grab_buffer[0])
            .u8(self.grab_buffer[1])
            .u8(u8::from(self.bracing))
            .u16(self.events.0);
        h.finish()
    }
    // ANCHOR_END: state_hash
}

// ANCHOR: approach
/// Move `v` toward `target` by at most `rate * DT`.
fn approach(v: f32, target: f32, rate: f32) -> f32 {
    let step = rate * DT;
    if v < target {
        (v + step).min(target)
    } else {
        (v - step).max(target)
    }
}
// ANCHOR_END: approach

// ANCHOR: along
/// The point `dist` m from a hold's anchor along a line at `angle` from straight down.
fn along(h: Hold, dist: f32, angle: f32) -> (f32, f32) {
    (h.x + dist * sinf(angle), h.y - dist * cosf(angle))
}
// ANCHOR_END: along

// ANCHOR: step_head
/// Advance the run by one tick (1/120 s) with the buttons held during that tick.
///
/// A free body (running, in the air, sliding, stumbling, running up a wall) follows
/// a fixed order: read the input, update the velocity for the current mode, apply
/// gravity, move along x and resolve collisions, move along y and resolve collisions,
/// then change mode (landing, bouncing, falling off). Velocity is updated before
/// position: semi-implicit Euler. A body held by its hands is moved by its mode
/// instead. Then, for every body: grabs, cannonballs, the kill plane and the finish.
pub fn step(track: &Track, s: &mut SimState, input: Input) {
    s.events = Events::default();
    if s.mode.is_final() {
        return;
    }
    let p = &track.params;
    let pressed = input.pressed_since(s.prev_input);
    let dir = input.direction();
    if dir != 0 {
        s.facing = dir;
    }

    if pressed.has(Input::JUMP) {
        s.jump_buffer = p.jump_buffer_ticks;
    }
    for hand in Hand::BOTH {
        if pressed.has(hand.key()) {
            s.grab_buffer[hand.index()] = p.grab_buffer_ticks;
        }
    }
    // ANCHOR_END: step_head

    // ANCHOR: step_dispatch
    let before = (s.x, s.y, s.height(track));
    match s.mode {
        Mode::Hanging { .. } => hang(track, s, input, dir),
        Mode::Ledge { .. } => climb(track, s, input),
        _ => fly(track, s, input, pressed, dir),
    }
    grab(track, s, input);
    for ticks in &mut s.grab_buffer {
        *ticks = ticks.saturating_sub(1);
    }
    hits(track, s, before);
    // ANCHOR_END: step_dispatch

    // ANCHOR: step_end
    if s.y < track.kill_y {
        s.mode = Mode::Fallen;
        s.events |= Events::FELL;
    } else if s.x >= track.finish_x {
        s.mode = Mode::Finished;
        s.events |= Events::FINISHED;
    }

    s.prev_input = input;
    s.tick += 1;
}
// ANCHOR_END: step_end

/// One tick of a free body: steps 1 to 5 of [`step`].
fn fly(track: &Track, s: &mut SimState, input: Input, pressed: Input, dir: i8) {
    let p = &track.params;
    // ANCHOR: step_velocity
    // 1. Velocity, by mode.
    match s.mode {
        Mode::Running => {
            let target = f32::from(dir) * p.run_speed;
            let rate = if dir == 0 {
                p.ground_decel
            } else {
                p.run_accel
            };
            s.vx = approach(s.vx, target, rate);
            if s.jump_buffer > 0 {
                jump(track, s);
            } else if pressed.has(Input::DOWN)
                && s.vx.abs() >= p.slide_min_speed
                && !track.on_bed(s.x, s.y)
            {
                s.mode = Mode::Sliding {
                    ticks_left: p.slide_ticks,
                };
                s.events |= Events::SLID;
            }
        }
        Mode::Airborne => {
            if dir != 0 {
                s.vx = approach(s.vx, f32::from(dir) * p.run_speed, p.air_accel);
            }
            if s.coyote > 0 && s.jump_buffer > 0 {
                jump(track, s);
            }
            s.coyote = s.coyote.saturating_sub(1);
        }
        Mode::Sliding { ticks_left } => {
            let sign = if s.vx < 0.0 {
                -1.0
            } else if s.vx > 0.0 {
                1.0
            } else {
                f32::from(s.facing)
            };
            let speed = approach(s.vx.abs(), 0.0, p.slide_decel).max(p.crawl_speed);
            s.vx = sign * speed;
            let ticks_left = ticks_left.saturating_sub(1);
            s.mode = if ticks_left == 0 && !track.overlaps(s.x, s.y, p.body_height) {
                Mode::Running
            } else {
                Mode::Sliding { ticks_left }
            };
        }
        Mode::Stumbling { ticks_left } => {
            s.vx = approach(s.vx, 0.0, p.ground_decel);
            let ticks_left = ticks_left.saturating_sub(1);
            s.mode = if ticks_left == 0 {
                Mode::Running
            } else {
                Mode::Stumbling { ticks_left }
            };
        }
        // Pressed against the wall; gravity alone slows the climb.
        Mode::WallRun => s.vx = 0.0,
        Mode::Hanging { .. } | Mode::Ledge { .. } | Mode::Fallen | Mode::Finished => {
            unreachable!("not a free body")
        }
    }
    s.jump_buffer = s.jump_buffer.saturating_sub(1);
    s.bracing = s.mode == Mode::Airborne && input.has(Input::DOWN);
    // ANCHOR_END: step_velocity

    // ANCHOR: step_gravity
    // 2. Gravity.
    s.vy -= p.gravity * DT;
    // ANCHOR_END: step_gravity

    // ANCHOR: step_move_x
    // 3. Move along x.
    let half = p.body_width * 0.5;
    let height = s.height(track);
    let (bottom, top) = (s.y + EPS, s.y + height - EPS);
    let mut nx = s.x + s.vx * DT;
    let mut blocked = false;
    // The surface of the nearest face that stops a body moving toward +x.
    let mut front = Surface::Firm;
    for b in &track.solids {
        if b.y1 <= bottom || b.y0 >= top {
            continue;
        }
        if s.vx > 0.0 && s.x + half <= b.x0 + EPS && nx + half > b.x0 {
            let stop = b.x0 - half;
            if stop <= nx {
                front = b.surface;
            }
            nx = nx.min(stop);
            blocked = true;
        } else if s.vx < 0.0 && s.x - half >= b.x1 - EPS && nx - half < b.x1 {
            nx = nx.max(b.x1 + half);
            blocked = true;
        }
    }
    if blocked {
        let runs_up = front == Surface::Warped
            && s.vx >= p.wall_run_min_speed
            && matches!(s.mode, Mode::Running | Mode::Airborne);
        if runs_up {
            wall_run(p, s);
        } else {
            s.vx = 0.0;
            s.events |= Events::BLOCKED;
        }
    }
    s.x = nx;
    // ANCHOR_END: step_move_x

    // ANCHOR: step_move_y
    // 4. Move along y.
    let (left, right) = (s.x - half + EPS, s.x + half - EPS);
    let impact = -s.vy;
    let mut ny = s.y + s.vy * DT;
    let mut landed = false;
    let mut bumped = false;
    // A trampoline bed under the middle of the feet, and its height.
    let mut bed = None;
    for b in &track.solids {
        if b.x1 <= left || b.x0 >= right {
            continue;
        }
        if s.vy <= 0.0 && s.y >= b.y1 - EPS && ny < b.y1 {
            ny = ny.max(b.y1);
            landed = true;
            if let Surface::Bed { restitution } = b.surface
                && (b.x0..=b.x1).contains(&s.x)
            {
                bed = Some((restitution, b.y1));
            }
        } else if s.vy > 0.0 && s.y + height <= b.y0 + EPS && ny + height > b.y0 {
            ny = ny.min(b.y0 - height);
            bumped = true;
        }
    }
    s.y = ny;
    if bumped {
        s.vy = 0.0;
        s.events |= Events::HEAD_BUMP;
    }
    // ANCHOR_END: step_move_y

    // ANCHOR: step_modes
    // 5. Mode changes.
    let bed = bed
        .filter(|&(_, top)| top == ny)
        .map(|(restitution, _)| restitution);
    if let Some(restitution) = bed {
        bounce(p, s, input, impact, restitution);
    } else if landed {
        s.vy = 0.0;
        if s.mode == Mode::Airborne {
            s.events |= Events::LANDED;
            let hard = impact > p.hard_landing_speed;
            // `bracing` was set from this tick's input before the landing.
            if hard && s.bracing {
                s.events |= Events::BRACED;
                s.mode = Mode::Running;
            } else if hard {
                s.events |= Events::HARD_LANDING;
                s.vx *= p.stumble_speed_factor;
                s.mode = Mode::Stumbling {
                    ticks_left: p.stumble_ticks,
                };
            } else {
                s.mode = Mode::Running;
            }
            s.bracing = false;
        }
        if s.mode == Mode::Running {
            s.coyote = p.coyote_ticks;
        }
    } else if s.mode.is_grounded() {
        // Ran or slid off an edge. Only running keeps the coyote grace.
        if s.mode != Mode::Running {
            s.coyote = 0;
        }
        s.mode = Mode::Airborne;
    }
    if s.mode == Mode::WallRun && s.vy <= 0.0 {
        // The top of the wall run: from here the body falls, unless a hand grabs.
        s.mode = Mode::Airborne;
    }
}
// ANCHOR_END: step_modes

// ANCHOR: jump_fn
fn jump(track: &Track, s: &mut SimState) {
    s.vy = track.params.jump_speed;
    s.mode = Mode::Airborne;
    s.jump_buffer = 0;
    s.coyote = 0;
    s.events |= Events::JUMPED;
}
// ANCHOR_END: jump_fn

// ANCHOR: wall_run
/// Hitting a warped wall's face fast enough: the curve turns the run upward. The
/// run's upward speed and any jump's add like perpendicular vectors, so a jump at the
/// base adds height without adding its full speed.
fn wall_run(p: &Params, s: &mut SimState) {
    let up = p.wall_run_factor * s.vx;
    let vy = s.vy.max(0.0);
    s.vy = (up * up + vy * vy).sqrt();
    s.vx = 0.0;
    s.mode = Mode::WallRun;
    s.coyote = 0;
    s.events |= Events::WALL_RUN;
}
// ANCHOR_END: wall_run

// ANCHOR: bounce
/// Landing on a trampoline bed: bounce back up with `restitution` of the impact
/// speed (at least bounce_min_speed), plus jump_speed if a jump was pressed in time,
/// at most bounce_max_speed. Holding DOWN braces: the bed absorbs the landing and you
/// stand on it.
fn bounce(p: &Params, s: &mut SimState, input: Input, impact: f32, restitution: f32) {
    s.bracing = false;
    if input.has(Input::DOWN) {
        s.vy = 0.0;
        if s.mode == Mode::Airborne {
            s.events |= Events::LANDED | Events::BRACED;
            s.mode = Mode::Running;
        }
        if s.mode == Mode::Running {
            s.coyote = p.coyote_ticks;
        }
        return;
    }
    let mut v = (restitution * impact).max(p.bounce_min_speed);
    if s.jump_buffer > 0 {
        v += p.jump_speed;
        s.jump_buffer = 0;
        s.events |= Events::JUMPED;
    }
    s.vy = v.min(p.bounce_max_speed);
    s.mode = Mode::Airborne;
    s.coyote = 0;
    s.events |= Events::BOUNCED;
}
// ANCHOR_END: bounce

// ANCHOR: hang
/// One tick on a bar or a rope: a pendulum about the hold, θ'' = −(g/L)·sin θ, pumped
/// by A/D and slowed by air drag. L is the distance from the anchor to the center of
/// mass: the grip plus swing_length.
fn hang(track: &Track, s: &mut SimState, input: Input, dir: i8) {
    let p = &track.params;
    let Mode::Hanging {
        hold,
        hand,
        grip,
        angle,
        omega,
    } = s.mode
    else {
        unreachable!("hang() needs a hanging body")
    };
    let h = track.holds[usize::from(hold)];
    let len = grip + p.swing_length;
    // A push works along the way the body already swings (or from rest), like
    // kicking your legs on a swing.
    let push = if dir != 0 && f32::from(dir) * omega >= 0.0 {
        f32::from(dir) * p.pump_accel
    } else {
        0.0
    };
    let drag = p.swing_drag * omega * omega.abs();
    let alpha = (push - p.gravity * sinf(angle)) / len - drag;
    let mut omega = omega + alpha * DT;
    let mut next = angle + omega * DT;
    if next.abs() > p.max_swing_angle {
        next = next.clamp(-p.max_swing_angle, p.max_swing_angle);
        omega = 0.0;
    }
    let (x, y) = along(h, grip + p.overhead_reach(), next);
    if track.overlaps(x, y, p.body_height) {
        // The feet would swing into something: the swing stops where it is.
        next = angle;
        omega = 0.0;
        s.events |= Events::BLOCKED;
    } else {
        (s.x, s.y) = (x, y);
    }
    s.mode = Mode::Hanging {
        hold,
        hand,
        grip,
        angle: next,
        omega,
    };
    // The velocity of the center of mass, along the swing.
    s.vx = omega * len * cosf(next);
    s.vy = omega * len * sinf(next);
    s.jump_buffer = s.jump_buffer.saturating_sub(1);
    s.bracing = false;
    // ANCHOR_END: hang

    // ANCHOR: switch_release
    // The free hand takes the nearest other hold in reach: hand over hand. Letting go
    // of the holding key with no other hold taken is a release: the body flies off
    // with the swing's velocity.
    let free = hand.other();
    if s.wants_grab(free, input)
        && let Some(i) = hold_in_reach(track, s)
    {
        attach(track, s, i, free);
    } else if !input.has(hand.key()) {
        let_go(track, s);
        s.events |= Events::RELEASED;
    }
    // ANCHOR_END: switch_release
}

// ANCHOR: let_go
/// Height of the center of mass above the feet, standing, m: the hands are
/// overhead_reach above the feet and swing_length above the center of mass.
fn com_height(p: &Params) -> f32 {
    p.overhead_reach() - p.swing_length
}

/// Leave a hold and fly. The body stands upright again around its center of mass, so
/// the flight starts where the swing left off; the velocity is already the center of
/// mass's. If there is no room upright, the feet stay where they are.
fn let_go(track: &Track, s: &mut SimState) {
    let p = &track.params;
    if let Mode::Hanging {
        hold, grip, angle, ..
    } = s.mode
    {
        let (cx, cy) =
            along(track.holds[usize::from(hold)], grip + p.swing_length, angle);
        let feet = (cx, cy - com_height(p));
        if !track.overlaps(feet.0, feet.1, p.body_height) {
            (s.x, s.y) = feet;
        }
    }
    s.mode = Mode::Airborne;
    s.coyote = 0;
}
// ANCHOR_END: let_go

// ANCHOR: climb
/// One tick on a ledge: pull up along the face at climb_speed, then step onto the
/// top. Letting go of the key drops you.
fn climb(track: &Track, s: &mut SimState, input: Input) {
    let p = &track.params;
    let Mode::Ledge { hand, x, top, face } = s.mode else {
        unreachable!("climb() needs a body on a ledge")
    };
    s.jump_buffer = s.jump_buffer.saturating_sub(1);
    s.bracing = false;
    if !input.has(hand.key()) {
        (s.vx, s.vy) = (0.0, 0.0);
        s.mode = Mode::Airborne;
        s.coyote = 0;
        s.events |= Events::RELEASED;
        return;
    }
    if s.y < top {
        s.y = approach(s.y, top, p.climb_speed);
        (s.vx, s.vy) = (0.0, p.climb_speed);
    } else {
        let face = f32::from(face);
        let target = x + face * p.body_width * 0.5;
        s.x = approach(s.x, target, p.climb_speed);
        (s.vx, s.vy) = (face * p.climb_speed, 0.0);
        if s.x == target {
            s.vx = 0.0;
            s.mode = Mode::Running;
            s.coyote = p.coyote_ticks;
            s.events |= Events::CLIMBED;
        }
    }
}
// ANCHOR_END: climb

// ANCHOR: grab
/// A free body grabs with a hand whose key was pressed less than grab_buffer_ticks
/// ago and is still held: a bar or a rope if one is in reach, else a ledge.
fn grab(track: &Track, s: &mut SimState, input: Input) {
    let free = matches!(s.mode, Mode::Running | Mode::Airborne | Mode::WallRun);
    if !free || s.events.has(Events::RELEASED) {
        return;
    }
    let Some(hand) = Hand::BOTH.into_iter().find(|&h| s.wants_grab(h, input)) else {
        return;
    };
    if let Some(i) = hold_in_reach(track, s) {
        attach(track, s, i, hand);
    } else if let Some(l) = ledge_in_reach(track, s) {
        s.mode = Mode::Ledge {
            hand,
            x: l.x,
            top: l.y,
            face: l.face,
        };
        (s.vx, s.vy) = (0.0, 0.0);
        s.grab_buffer[hand.index()] = 0;
        s.jump_buffer = 0;
        s.coyote = 0;
        s.bracing = false;
        s.events |= Events::GRABBED;
    }
}
// ANCHOR_END: grab

// ANCHOR: hold_reach
/// The nearest hold (bar or rope) within arm_reach of the shoulder, above it, other
/// than the one held now, where the body can hang clear of every solid.
pub fn hold_in_reach(track: &Track, s: &SimState) -> Option<u16> {
    let p = &track.params;
    let (sx, sy) = s.shoulder(track);
    let held = match s.mode {
        Mode::Hanging { hold, .. } => Some(hold),
        _ => None,
    };
    let reach2 = p.arm_reach * p.arm_reach;
    track
        .holds
        .iter()
        .zip(0u16..)
        .filter(|&(h, i)| Some(i) != held && h.y > sy)
        .filter_map(|(h, i)| {
            // The hold's nearest point: the bar, or the rope hanging straight down.
            let gy = sy.clamp(h.y - h.length, h.y);
            let (dx, dy) = (h.x - sx, gy - sy);
            let d2 = dx * dx + dy * dy;
            (d2 <= reach2).then_some((i, d2))
        })
        .filter(|&(i, _)| {
            let pose = hang_pose(track, s, i);
            !track.overlaps(pose.x, pose.y, p.body_height)
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(i, _)| i)
}

// ANCHOR_END: hold_reach

// ANCHOR: ledge_reach
/// How close to a face the body must be to grab its ledge, m.
const LEDGE_TOUCH: f32 = 0.05;

/// The first ledge the body can hang from: it faces the ledge and touches its face,
/// the corner is above the shoulder and within arm_reach, and there is room to pull up
/// and step onto the top.
pub fn ledge_in_reach(track: &Track, s: &SimState) -> Option<Ledge> {
    if s.mode.is_attached() {
        return None;
    }
    let p = &track.params;
    let half = p.body_width * 0.5;
    let (sx, sy) = s.shoulder(track);
    let reach2 = p.arm_reach * p.arm_reach;
    track.ledges.iter().copied().find(|l| {
        let face = f32::from(l.face);
        let gap = face * (l.x - s.x) - half;
        let (dx, dy) = (l.x - sx, l.y - sy);
        let target = l.x + face * half;
        let stand = l.y + p.body_height;
        l.face == s.facing
            && (-EPS..=LEDGE_TOUCH).contains(&gap)
            && l.y > sy
            && dx * dx + dy * dy <= reach2
            && track.free(s.x - half, s.x + half, s.y, stand)
            && track.free(s.x.min(target) - half, s.x.max(target) + half, l.y, stand)
    })
}
// ANCHOR_END: ledge_reach

// ANCHOR: attach
/// Where the body hangs from a hold it grabs: the center of mass stays on the line
/// from the hold through where it is now, at swing_length from the hands, with the arm
/// straight. If the hands meet the hold at full reach, nothing moves; otherwise the
/// body drops (or rises) along that line until the arm is straight.
struct HangPose {
    grip: f32,
    angle: f32,
    x: f32,
    y: f32,
}

fn hang_pose(track: &Track, s: &SimState, i: u16) -> HangPose {
    let p = &track.params;
    let h = track.holds[usize::from(i)];
    let (cx, cy) = match s.mode {
        Mode::Hanging {
            hold, grip, angle, ..
        } => along(track.holds[usize::from(hold)], grip + p.swing_length, angle),
        _ => (s.x, s.y + com_height(p)),
    };
    let (dx, dy) = (cx - h.x, h.y - cy);
    let d = (dx * dx + dy * dy).sqrt();
    let angle = atan2f(dx, dy);
    // On a rope the hands take it wherever it passes the line; a bar has no length.
    let grip = (d - p.swing_length).clamp(0.0, h.length);
    let (x, y) = along(h, grip + p.overhead_reach(), angle);
    HangPose { grip, angle, x, y }
}

/// Take hold `i` with `hand`. Only the part of the velocity along the swing is kept;
/// the arm (or the rope) takes the rest. A grip holds no swing higher than
/// max_swing_angle: the speed beyond that is lost as the hands slide on the hold.
fn attach(track: &Track, s: &mut SimState, i: u16, hand: Hand) {
    let p = &track.params;
    let pose = hang_pose(track, s, i);
    let len = pose.grip + p.swing_length;
    let (sin, cos) = (sinf(pose.angle), cosf(pose.angle));
    // Energy: a swing that reaches max_swing_angle has v² = 2gL(cos θ − cos θmax) here.
    let room = 2.0 * p.gravity * len * (cos - cosf(p.max_swing_angle));
    let fastest = room.max(0.0).sqrt() / len;
    let omega = ((s.vx * cos + s.vy * sin) / len).clamp(-fastest, fastest);
    s.mode = Mode::Hanging {
        hold: i,
        hand,
        grip: pose.grip,
        angle: pose.angle,
        omega,
    };
    (s.x, s.y) = (pose.x, pose.y);
    (s.vx, s.vy) = (omega * len * cos, omega * len * sin);
    s.grab_buffer[hand.index()] = 0;
    s.jump_buffer = 0;
    s.coyote = 0;
    s.bracing = false;
    s.events |= Events::GRABBED;
}
// ANCHOR_END: attach

// ANCHOR: hits
/// Cannonballs. A ball hits once: on the first tick it touches the body, judged
/// against where the ball and the body were on the tick before. A hit pushes the body
/// back; on the ground it stumbles, and hands let go.
fn hits(track: &Track, s: &mut SimState, before: (f32, f32, f32)) {
    if track.cannons.is_empty() {
        return;
    }
    let p = &track.params;
    let half = p.body_width * 0.5;
    let (bx, by, bh) = before;
    let height = s.height(track);
    let touched_before = |c: usize, k: u32| {
        track.cannons[c]
            .ball(c, k, s.tick)
            .is_some_and(|b| b.touches(bx - half, bx + half, by, by + bh))
    };
    let hit = balls(track, s.tick + 1).any(|b| {
        b.touches(s.x - half, s.x + half, s.y, s.y + height)
            && !touched_before(b.cannon, b.k)
    });
    if !hit {
        return;
    }
    s.events |= Events::HIT;
    s.vx = -p.knockback_speed;
    if s.mode.is_grounded() {
        s.mode = Mode::Stumbling {
            ticks_left: p.stumble_ticks,
        };
    } else {
        // Knocked off a hold or a wall, or pushed in the air.
        let_go(track, s);
    }
}
// ANCHOR_END: hits

#[cfg(test)]
mod tests {
    use super::*;
    use crate::course::{Course, Piece};
    use crate::params::Params;

    fn course(pieces: Vec<Piece>) -> Track {
        let c = Course {
            name: "test".into(),
            seed: 0,
            spawn: (1.0, 0.0),
            finish_x: 200.0,
            kill_y: -6.0,
            params: Params::EARTH,
            pieces,
        };
        c.validate().unwrap();
        Track::new(&c)
    }

    fn flat() -> Track {
        course(vec![Piece::Ground {
            x0: 0.0,
            x1: 300.0,
            top: 0.0,
        }])
    }

    fn run_for(track: &Track, s: &mut SimState, input: Input, ticks: u32) -> Events {
        let mut all = Events::default();
        for _ in 0..ticks {
            step(track, s, input);
            all |= s.events;
        }
        all
    }

    #[test]
    fn standing_still_stays_put() {
        let t = flat();
        let mut s = SimState::spawn(&t);
        run_for(&t, &mut s, Input::NONE, 600);
        assert_eq!((s.x, s.y, s.vx, s.vy), (1.0, 0.0, 0.0, 0.0));
        assert_eq!(s.mode, Mode::Running);
    }

    #[test]
    fn reaches_top_speed() {
        let t = flat();
        let mut s = SimState::spawn(&t);
        // 7 m/s at 10 m/s² takes 0.7 s = 84 ticks.
        run_for(&t, &mut s, Input::RIGHT, 83);
        assert!(s.vx < 7.0);
        run_for(&t, &mut s, Input::RIGHT, 1);
        assert_eq!(s.vx, 7.0);
    }

    #[test]
    fn holding_jump_jumps_once() {
        let t = flat();
        let mut s = SimState::spawn(&t);
        let e = run_for(&t, &mut s, Input::JUMP, 240);
        assert!(e.has(Events::JUMPED) && e.has(Events::LANDED));
        assert_eq!(s.mode, Mode::Running);
        // Still holding: no second jump.
        let e = run_for(&t, &mut s, Input::JUMP, 120);
        assert!(!e.has(Events::JUMPED));
    }

    #[test]
    // ANCHOR: test_buffer_coyote
    fn jump_buffer_and_coyote() {
        // Buffer: press 5 ticks before landing → jumps on landing.
        let t = flat();
        let mut s = SimState::spawn(&t);
        step(&t, &mut s, Input::JUMP);
        // Falling at about 4 m/s: 0.15 m above the ground is about 4 ticks before landing.
        while s.vy > 0.0 || s.y > 0.15 {
            step(&t, &mut s, Input::NONE);
        }
        step(&t, &mut s, Input::JUMP);
        assert_eq!(s.mode, Mode::Airborne, "the press must happen in the air");
        let e = run_for(&t, &mut s, Input::NONE, 6);
        assert!(e.has(Events::LANDED) && e.has(Events::JUMPED), "{e:?}");

        // Coyote: run off an edge, press jump 4 ticks later → still jumps.
        let t = course(vec![Piece::Ground {
            x0: 0.0,
            x1: 10.0,
            top: 0.0,
        }]);
        let mut s = SimState::spawn(&t);
        while s.mode != Mode::Airborne {
            step(&t, &mut s, Input::RIGHT);
        }
        run_for(&t, &mut s, Input::RIGHT, 3);
        step(&t, &mut s, Input::RIGHT | Input::JUMP);
        assert!(s.events.has(Events::JUMPED));
    }
    // ANCHOR_END: test_buffer_coyote

    #[test]
    // ANCHOR: test_wall
    fn a_wall_blocks_a_runner() {
        let t = course(vec![
            Piece::Ground {
                x0: 0.0,
                x1: 50.0,
                top: 0.0,
            },
            Piece::Wall {
                x0: 10.0,
                x1: 10.5,
                top: 1.5,
            },
        ]);
        let mut s = SimState::spawn(&t);
        let e = run_for(&t, &mut s, Input::RIGHT, 300);
        assert!(e.has(Events::BLOCKED));
        assert_eq!(s.x, 10.0 - 0.2);
        assert_eq!(s.vx, 0.0);
    }
    // ANCHOR_END: test_wall

    #[test]
    // ANCHOR: test_slide
    fn slide_passes_under_a_beam_and_crawls_if_needed() {
        let t = course(vec![
            Piece::Ground {
                x0: 0.0,
                x1: 60.0,
                top: 0.0,
            },
            Piece::LowBeam {
                x0: 12.0,
                x1: 22.0,
                bottom: 1.0,
                thickness: 0.3,
            },
        ]);
        // Standing: blocked.
        let mut s = SimState::spawn(&t);
        run_for(&t, &mut s, Input::RIGHT, 300);
        assert!(s.x < 12.0);
        // Sliding at speed: the 10 m beam outlasts the slide, so it crawls out.
        let mut s = SimState::spawn(&t);
        while s.x < 10.0 {
            step(&t, &mut s, Input::RIGHT);
        }
        step(&t, &mut s, Input::RIGHT | Input::DOWN);
        assert!(s.events.has(Events::SLID));
        let mut crawled = false;
        while s.x < 23.0 && s.tick < 2000 {
            step(&t, &mut s, Input::RIGHT);
            crawled |= matches!(s.mode, Mode::Sliding { ticks_left: 0 });
        }
        assert!(crawled);
        assert!(s.x >= 23.0);
    }
    // ANCHOR_END: test_slide

    #[test]
    // ANCHOR: test_brace
    fn hard_landing_needs_a_brace() {
        let make = || {
            course(vec![
                Piece::Ground {
                    x0: 0.0,
                    x1: 5.0,
                    top: 0.0,
                },
                Piece::Ground {
                    x0: 5.0,
                    x1: 40.0,
                    top: -3.0,
                },
            ])
        };
        for (brace, expect) in [(false, Events::HARD_LANDING), (true, Events::BRACED)] {
            let t = make();
            let mut s = SimState::spawn(&t);
            let mut all = Events::default();
            while s.tick < 400 {
                let air = s.mode == Mode::Airborne;
                let input = if brace && air {
                    Input::RIGHT | Input::DOWN
                } else {
                    Input::RIGHT
                };
                step(&t, &mut s, input);
                all |= s.events;
            }
            assert!(all.has(expect), "brace={brace}: {all:?}");
        }
    }
    // ANCHOR_END: test_brace

    #[test]
    // ANCHOR: test_clone
    fn clone_and_continue_matches() {
        let t = course(vec![
            Piece::Ground {
                x0: 0.0,
                x1: 20.0,
                top: 0.0,
            },
            Piece::Ground {
                x0: 22.0,
                x1: 60.0,
                top: 0.0,
            },
        ]);
        let script = |tick: u32| match tick {
            200 => Input::RIGHT | Input::JUMP,
            400..=410 => Input::RIGHT | Input::DOWN,
            _ => Input::RIGHT,
        };
        let mut a = SimState::spawn(&t);
        for _ in 0..150 {
            let i = script(a.tick);
            step(&t, &mut a, i);
        }
        let mut b = a.clone();
        for _ in 0..400 {
            let i = script(a.tick);
            step(&t, &mut a, i);
            let i = script(b.tick);
            step(&t, &mut b, i);
        }
        assert_eq!(a, b);
        assert_eq!(a.hash(), b.hash());
    }
    // ANCHOR_END: test_clone
}
