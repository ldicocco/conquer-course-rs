//! The Dojo (Step 7): physics lessons, each a measurement of the referee next to the
//! textbook.

use cc_sim::{
    Events, Hand, Input, Mode, Params, Piece, SimState, TICK_HZ, Track, step,
};

use crate::course;

// ANCHOR: jump
/// One point of a flight: time `t`, s, and the feet's position (`x`, `y`), m.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    pub t: f32,
    pub x: f32,
    pub y: f32,
}

/// A jump in the lab: a flight from the ground at `speed` along x and
/// `Params::jump_speed` up, by three methods.
pub struct Jump {
    /// The referee's flight, tick by tick, from take-off to landing.
    pub referee: Vec<Point>,
    /// The parabola: x = v t, y = v_up t - g t² / 2, up to its landing.
    pub parabola: Vec<Point>,
    /// The referee's integration rule (semi-implicit Euler: speed, then position)
    /// at other steps: (step in Hz, flight).
    pub steps: Vec<(u32, Vec<Point>)>,
}

/// The referee's flight: a body in the air above flat ground with the jump's speeds,
/// no key held (no air control), until it lands.
fn referee_flight(speed: f32) -> Vec<Point> {
    let c = course(
        "Jump lab",
        200.0,
        vec![Piece::Ground {
            x0: -10.0,
            x1: 210.0,
            top: 0.0,
        }],
    );
    let track = Track::new(&c);
    let mut s = SimState::spawn(&track);
    s.x = 0.0;
    s.vx = speed;
    s.vy = track.params.jump_speed;
    s.mode = Mode::Airborne;
    s.coyote = 0;
    let mut points = vec![Point {
        t: 0.0,
        x: s.x,
        y: s.y,
    }];
    loop {
        step(&track, &mut s, Input::NONE);
        points.push(Point {
            t: cc_sim::seconds(s.tick),
            x: s.x,
            y: s.y,
        });
        if s.events.has(Events::LANDED) || s.tick > 10 * TICK_HZ {
            return points;
        }
    }
}

/// The same rule at another step: speed first, then position, in `f32`. At 120 Hz it
/// is the referee's flight bit for bit (the test checks it).
fn integrate(p: &Params, speed: f32, hz: u32) -> Vec<Point> {
    let dt = 1.0 / hz as f32;
    let (mut x, mut y, mut vy) = (0.0f32, 0.0f32, p.jump_speed);
    let mut points = vec![Point { t: 0.0, x, y }];
    for n in 1..=10 * hz {
        vy -= p.gravity * dt;
        x += speed * dt;
        y += vy * dt;
        let landed = y <= 0.0;
        points.push(Point {
            t: n as f32 / hz as f32,
            x,
            y: y.max(0.0),
        });
        if landed {
            break;
        }
    }
    points
}

pub fn jump(speed: f32) -> Jump {
    let p = Params::EARTH;
    let airtime = p.jump_airtime();
    let parabola = (0..=100)
        .map(|i| {
            let t = airtime * i as f32 / 100.0;
            Point {
                t,
                x: speed * t,
                y: p.jump_speed * t - 0.5 * p.gravity * t * t,
            }
        })
        .collect();
    Jump {
        referee: referee_flight(speed),
        parabola,
        steps: [30, 60, 120, 240]
            .into_iter()
            .map(|hz| (hz, integrate(&p, speed, hz)))
            .collect(),
    }
}

/// A flight's apex and range against the parabola's, m: (apex error, range error).
pub fn errors(flight: &[Point], speed: f32) -> (f32, f32) {
    let p = Params::EARTH;
    let range = speed * p.jump_airtime();
    let top = flight.iter().map(|point| point.y).fold(f32::MIN, f32::max);
    let end = flight.last().map_or(0.0, |point| point.x);
    (top - p.jump_apex(), end - range)
}
// ANCHOR_END: jump

// ANCHOR: pendulum
/// One amplitude of the swing lesson: the referee's period, the small-angle period
/// and the exact one, s.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Swing {
    pub amplitude: f32,
    pub referee: f32,
    pub small_angle: f32,
    pub exact: f32,
}

/// The complete elliptic integral of the first kind, K(k), by the arithmetic-geometric
/// mean: K = π / (2 AGM(1, √(1 - k²))). Six rounds are exact to f32.
fn elliptic_k(k: f32) -> f32 {
    let (mut a, mut b) = (1.0f32, (1.0 - k * k).sqrt());
    for _ in 0..6 {
        (a, b) = ((a + b) * 0.5, (a * b).sqrt());
    }
    std::f32::consts::PI / (2.0 * a)
}

/// Hang from a rope `grip` m below its anchor, let go of nothing, start at rest at
/// `amplitude` rad, and time the swing to the other side and back: the referee's
/// period, drag included (no pumping: no key but the hand's).
pub fn swing(amplitude: f32, grip: f32) -> Swing {
    let c = course(
        "Swing lab",
        200.0,
        vec![
            Piece::Ground {
                x0: -10.0,
                x1: 5.0,
                top: 0.0,
            },
            Piece::Rope {
                x: 20.0,
                top: 9.0,
                length: 6.0,
            },
        ],
    );
    let track = Track::new(&c);
    let p = &track.params;
    let mut s = SimState::spawn(&track);
    s.mode = Mode::Hanging {
        hold: 0,
        hand: Hand::Right,
        grip,
        angle: amplitude,
        omega: 0.0,
    };
    s.prev_input = Input::GRAB_R;
    // The period: from rest at one end, through the other end (the speed's sign flips
    // twice), back to rest.
    let mut flips = 0;
    let mut last = 0.0f32;
    while flips < 2 && s.tick < 60 * TICK_HZ {
        step(&track, &mut s, Input::GRAB_R);
        let Mode::Hanging { omega, .. } = s.mode else {
            break;
        };
        if last != 0.0 && omega.signum() != last.signum() {
            flips += 1;
        }
        if omega != 0.0 {
            last = omega;
        }
    }
    let len = grip + p.swing_length;
    let small_angle = 2.0 * std::f32::consts::PI * (len / p.gravity).sqrt();
    let exact =
        4.0 * (len / p.gravity).sqrt() * elliptic_k(libm::sinf(amplitude * 0.5));
    Swing {
        amplitude,
        referee: cc_sim::seconds(s.tick),
        small_angle,
        exact,
    }
}
// ANCHOR_END: pendulum

// ANCHOR: energy
/// One tick of the trampoline lesson: time, and the energies per kilogram, J/kg.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Energy {
    pub t: f32,
    pub kinetic: f32,
    pub potential: f32,
}

impl Energy {
    pub fn total(&self) -> f32 {
        self.kinetic + self.potential
    }
}

/// Drop a body from `height` m above a bed of `restitution`, holding no key, and record
/// its energy for `seconds`. Kinetic ½v², potential g·h above the bed.
pub fn bounce(height: f32, restitution: f32, seconds: f32) -> Vec<Energy> {
    let top = 0.2;
    let c = course(
        "Bounce lab",
        200.0,
        vec![
            Piece::Ground {
                x0: -10.0,
                x1: 5.0,
                top: 0.0,
            },
            Piece::Trampoline {
                x0: 5.0,
                x1: 15.0,
                top,
                restitution,
            },
        ],
    );
    let track = Track::new(&c);
    let g = track.params.gravity;
    let mut s = SimState::spawn(&track);
    (s.x, s.y, s.vx, s.vy) = (10.0, top + height, 0.0, 0.0);
    s.mode = Mode::Airborne;
    s.coyote = 0;
    let energy = |s: &SimState| Energy {
        t: cc_sim::seconds(s.tick),
        kinetic: 0.5 * (s.vx * s.vx + s.vy * s.vy),
        potential: g * (s.y - top),
    };
    let mut out = vec![energy(&s)];
    while cc_sim::seconds(s.tick) < seconds && !s.mode.is_final() {
        step(&track, &mut s, Input::NONE);
        out.push(energy(&s));
    }
    out
}
// ANCHOR_END: energy
