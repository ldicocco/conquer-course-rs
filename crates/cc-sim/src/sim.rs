//! The state of a run and the step that advances it by one tick.

use std::fmt;
use std::ops::{BitOr, BitOrAssign};

use serde::{Deserialize, Serialize};

use crate::DT;
use crate::course::{EPS, Track};
use crate::hash::StableHasher;
use crate::input::Input;

// ANCHOR: mode
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mode {
    /// On the ground, standing or running.
    Running,
    Airborne,
    Sliding {
        ticks_left: u16,
    },
    /// After a hard landing: slowed, no control.
    Stumbling {
        ticks_left: u16,
    },
    /// Fell below the kill plane. Final.
    Fallen,
    /// Crossed the finish line. Final.
    Finished,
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
    // ANCHOR_END: mode_impl

    fn hash_into(self, h: &mut StableHasher) {
        match self {
            Mode::Running => h.u8(0),
            Mode::Airborne => h.u8(1),
            Mode::Sliding { ticks_left } => h.u8(2).u16(ticks_left),
            Mode::Stumbling { ticks_left } => h.u8(3).u16(ticks_left),
            Mode::Fallen => h.u8(4),
            Mode::Finished => h.u8(5),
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

    const NAMES: [(Events, &'static str); 9] = [
        (Events::JUMPED, "JUMPED"),
        (Events::LANDED, "LANDED"),
        (Events::HARD_LANDING, "HARD_LANDING"),
        (Events::BRACED, "BRACED"),
        (Events::SLID, "SLID"),
        (Events::BLOCKED, "BLOCKED"),
        (Events::HEAD_BUMP, "HEAD_BUMP"),
        (Events::FELL, "FELL"),
        (Events::FINISHED, "FINISHED"),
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

// ANCHOR: step_head
/// Advance the run by one tick (1/120 s) with the buttons held during that tick.
///
/// The order inside a tick is fixed: read the input, update the velocity for the
/// current mode, apply gravity, move along x and resolve collisions, move along y and
/// resolve collisions, then change mode (landing, falling off, finishing).
/// Velocity is updated before position: semi-implicit Euler.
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
    // ANCHOR_END: step_head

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
            } else if pressed.has(Input::DOWN) && s.vx.abs() >= p.slide_min_speed {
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
        Mode::Fallen | Mode::Finished => unreachable!(),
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
    for b in &track.solids {
        if b.y1 <= bottom || b.y0 >= top {
            continue;
        }
        if s.vx > 0.0 && s.x + half <= b.x0 + EPS && nx + half > b.x0 {
            nx = nx.min(b.x0 - half);
            blocked = true;
        } else if s.vx < 0.0 && s.x - half >= b.x1 - EPS && nx - half < b.x1 {
            nx = nx.max(b.x1 + half);
            blocked = true;
        }
    }
    if blocked {
        s.vx = 0.0;
        s.events |= Events::BLOCKED;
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
    for b in &track.solids {
        if b.x1 <= left || b.x0 >= right {
            continue;
        }
        if s.vy <= 0.0 && s.y >= b.y1 - EPS && ny < b.y1 {
            ny = ny.max(b.y1);
            landed = true;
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
    if landed {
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
