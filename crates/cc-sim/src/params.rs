//! The body's numbers. Reach and power come from here, never from a mesh or an
//! animation, so every character, whatever it looks like, can clear the same courses.
//!
//! The numbers are a little generous for a real teenager (a running jump of 0.9 m is an
//! athlete's), but they are kept physically plausible: an arm reaches 0.7 m from
//! shoulder to grip, a real arm's length, not the 2.4 m the original game had to fake
//! in its animations.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::hash::StableHasher;

// ANCHOR: params_struct
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Params {
    /// m/s². Labs may change it; the courses are designed for Earth.
    pub gravity: f32,
    /// Width of the body's box, m.
    pub body_width: f32,
    /// Height standing, running and in the air, m.
    pub body_height: f32,
    /// Height while sliding, m.
    pub slide_height: f32,
    /// Shoulder height above the feet, m (ledge and bar grabs, Step 3).
    pub shoulder_height: f32,
    /// Distance from the shoulder to the grip, the middle of the closed hand, m (ledge
    /// and bar grabs, Step 3).
    pub arm_reach: f32,

    /// Top running speed, m/s.
    pub run_speed: f32,
    /// Acceleration on the ground toward the held direction, m/s².
    pub run_accel: f32,
    /// Deceleration on the ground with no direction held, m/s².
    pub ground_decel: f32,
    /// Acceleration in the air toward the held direction, m/s² (air control).
    pub air_accel: f32,

    /// Vertical speed at take-off, m/s. Apex = jump_speed² / 2g.
    pub jump_speed: f32,
    /// After running off an edge, a jump is still allowed for this many ticks.
    pub coyote_ticks: u8,
    /// A jump pressed in the air happens on landing if the first tick on the ground
    /// comes less than this many ticks after the press.
    pub jump_buffer_ticks: u8,

    /// Minimum speed to start a slide, m/s.
    pub slide_min_speed: f32,
    /// Duration of a slide, ticks.
    pub slide_ticks: u16,
    /// Deceleration while sliding, m/s².
    pub slide_decel: f32,
    /// Speed kept when a slide ends with no room to stand up, m/s.
    pub crawl_speed: f32,

    /// Landing faster than this (m/s, downward) without bracing makes you stumble.
    pub hard_landing_speed: f32,
    /// Duration of a stumble, ticks.
    pub stumble_ticks: u16,
    /// Horizontal speed kept after a hard landing, as a fraction.
    pub stumble_speed_factor: f32,

    // ANCHOR: params_step3
    /// A press of Q or E grabs if a hold comes within reach less than this many ticks
    /// later, like the jump buffer. Keeping the key held keeps the grip.
    pub grab_buffer_ticks: u8,
    /// Speed of the pull-up from a ledge, m/s.
    pub climb_speed: f32,
    /// Fraction of the horizontal speed turned upward at the base of a warped wall.
    pub wall_run_factor: f32,
    /// Slower than this (m/s), a warped wall is just a wall.
    pub wall_run_min_speed: f32,
    /// Distance from the hands to the body's center of mass while hanging, m: the
    /// length of the pendulum on a bar (on a rope, the grip is added). The center of
    /// mass is then `overhead_reach() - swing_length` above the feet.
    pub swing_length: f32,
    /// Tangential acceleration from pumping (A/D) while hanging, m/s². It only acts
    /// when the body already moves the way you push.
    pub pump_accel: f32,
    /// Air drag on a swing: an angular deceleration of swing_drag × ω², 1/rad. It
    /// caps the swing that pumping can build at about √(0.75·pump_accel / (drag·g)).
    pub swing_drag: f32,
    /// Largest swing angle from straight down, radians.
    pub max_swing_angle: f32,
    /// Slowest bounce off a trampoline bed, m/s: walking onto it still bounces.
    pub bounce_min_speed: f32,
    /// Fastest bounce off a trampoline bed, m/s.
    pub bounce_max_speed: f32,
    /// Horizontal speed a cannonball gives the body, m/s (toward the start).
    pub knockback_speed: f32,
    // ANCHOR_END: params_step3
}
// ANCHOR_END: params_struct

impl Params {
    // ANCHOR: earth
    pub const EARTH: Params = Params {
        gravity: 9.81,
        body_width: 0.4,
        body_height: 1.7,
        slide_height: 0.8,
        shoulder_height: 1.4,
        arm_reach: 0.7,
        run_speed: 7.0,
        run_accel: 10.0,
        ground_decel: 14.0,
        air_accel: 4.0,
        jump_speed: 4.2,
        coyote_ticks: 8,
        jump_buffer_ticks: 8,
        slide_min_speed: 3.0,
        slide_ticks: 72,
        slide_decel: 2.5,
        crawl_speed: 1.5,
        hard_landing_speed: 6.5,
        stumble_ticks: 48,
        stumble_speed_factor: 0.4,
        grab_buffer_ticks: 15,
        climb_speed: 2.0,
        wall_run_factor: 0.8,
        wall_run_min_speed: 3.0,
        swing_length: 1.2,
        pump_accel: 2.0,
        swing_drag: 0.2,
        max_swing_angle: 1.4,
        bounce_min_speed: 2.0,
        bounce_max_speed: 9.0,
        knockback_speed: 3.0,
    };
    // ANCHOR_END: earth

    // ANCHOR: derived
    /// Highest point of a jump above take-off, m (continuous formula).
    pub fn jump_apex(&self) -> f32 {
        self.jump_speed * self.jump_speed / (2.0 * self.gravity)
    }

    /// Time in the air of a jump that lands at its take-off height, s (continuous
    /// formula).
    pub fn jump_airtime(&self) -> f32 {
        2.0 * self.jump_speed / self.gravity
    }

    /// Height of a drop that lands exactly at `hard_landing_speed`, m.
    pub fn safe_drop_height(&self) -> f32 {
        self.hard_landing_speed * self.hard_landing_speed / (2.0 * self.gravity)
    }

    /// Height of the hands above the feet, standing with arms up, m.
    pub fn overhead_reach(&self) -> f32 {
        self.shoulder_height + self.arm_reach
    }
    // ANCHOR_END: derived

    // ANCHOR: wall_run_rise
    /// How far the feet rise on a warped wall hit at horizontal speed `vx` while
    /// moving up at `vy` (continuous formula). The run's upward speed and the jump's
    /// add like perpendicular vectors: (k·vx)² + vy².
    pub fn wall_run_rise(&self, vx: f32, vy: f32) -> f32 {
        let up = self.wall_run_factor * vx;
        let vy = vy.max(0.0);
        (up * up + vy * vy) / (2.0 * self.gravity)
    }

    /// The slowest run that brings the hands to a lip `height` m above the ground at
    /// the base, with or without a jump at the base (continuous formula). `None` if no
    /// run speed is enough.
    pub fn wall_run_speed_needed(&self, height: f32, jump: bool) -> Option<f32> {
        let rise = (height - self.overhead_reach()).max(0.0);
        let vy = if jump { self.jump_speed } else { 0.0 };
        let up2 = 2.0 * self.gravity * rise - vy * vy;
        // A course may set wall_run_min_speed above run_speed: then nothing reaches.
        let v =
            (up2.max(0.0).sqrt() / self.wall_run_factor).max(self.wall_run_min_speed);
        (v <= self.run_speed).then_some(v)
    }
    // ANCHOR_END: wall_run_rise

    // ANCHOR: check
    /// Are these numbers usable? A course may override any field, so the referee
    /// checks them before stepping: a zero-tick stumble or a negative gravity is not a
    /// harder course, it is a broken one.
    pub fn check(&self) -> Result<(), BadParam> {
        let bad = |field, rule| Err(BadParam { field, rule });
        let positive = [
            ("gravity", self.gravity),
            ("body_width", self.body_width),
            ("body_height", self.body_height),
            ("slide_height", self.slide_height),
            ("shoulder_height", self.shoulder_height),
            ("run_speed", self.run_speed),
            ("run_accel", self.run_accel),
            ("ground_decel", self.ground_decel),
            ("jump_speed", self.jump_speed),
            ("crawl_speed", self.crawl_speed),
            ("hard_landing_speed", self.hard_landing_speed),
            ("climb_speed", self.climb_speed),
            ("wall_run_factor", self.wall_run_factor),
            ("swing_length", self.swing_length),
            ("max_swing_angle", self.max_swing_angle),
            ("bounce_max_speed", self.bounce_max_speed),
        ];
        for (field, v) in positive {
            if !(v.is_finite() && v > 0.0) {
                return bad(field, "must be a positive number");
            }
        }
        let non_negative = [
            ("arm_reach", self.arm_reach),
            ("air_accel", self.air_accel),
            ("slide_min_speed", self.slide_min_speed),
            ("slide_decel", self.slide_decel),
            ("stumble_speed_factor", self.stumble_speed_factor),
            ("wall_run_min_speed", self.wall_run_min_speed),
            ("pump_accel", self.pump_accel),
            ("swing_drag", self.swing_drag),
            ("bounce_min_speed", self.bounce_min_speed),
            ("knockback_speed", self.knockback_speed),
        ];
        for (field, v) in non_negative {
            if !(v.is_finite() && v >= 0.0) {
                return bad(field, "must be zero or a positive number");
            }
        }
        if self.slide_height > self.body_height {
            return bad("slide_height", "must not exceed body_height");
        }
        if self.stumble_speed_factor > 1.0 {
            return bad("stumble_speed_factor", "must be between 0 and 1");
        }
        // Past a quarter turn the body would swing above the bar.
        if self.max_swing_angle >= std::f32::consts::FRAC_PI_2 {
            return bad("max_swing_angle", "must be less than a quarter turn");
        }
        if self.bounce_min_speed > self.bounce_max_speed {
            return bad("bounce_min_speed", "must not exceed bounce_max_speed");
        }
        // A buffer of 0 ticks would make every jump press expire unused.
        let ticks = [
            ("jump_buffer_ticks", u16::from(self.jump_buffer_ticks)),
            ("slide_ticks", self.slide_ticks),
            ("stumble_ticks", self.stumble_ticks),
            ("grab_buffer_ticks", u16::from(self.grab_buffer_ticks)),
        ];
        for (field, v) in ticks {
            if v == 0 {
                return bad(field, "must be at least 1 tick");
            }
        }
        Ok(())
    }
    // ANCHOR_END: check

    pub(crate) fn hash_into(&self, h: &mut StableHasher) {
        h.f32(self.gravity)
            .f32(self.body_width)
            .f32(self.body_height)
            .f32(self.slide_height)
            .f32(self.shoulder_height)
            .f32(self.arm_reach)
            .f32(self.run_speed)
            .f32(self.run_accel)
            .f32(self.ground_decel)
            .f32(self.air_accel)
            .f32(self.jump_speed)
            .u8(self.coyote_ticks)
            .u8(self.jump_buffer_ticks)
            .f32(self.slide_min_speed)
            .u16(self.slide_ticks)
            .f32(self.slide_decel)
            .f32(self.crawl_speed)
            .f32(self.hard_landing_speed)
            .u16(self.stumble_ticks)
            .f32(self.stumble_speed_factor)
            .u8(self.grab_buffer_ticks)
            .f32(self.climb_speed)
            .f32(self.wall_run_factor)
            .f32(self.wall_run_min_speed)
            .f32(self.swing_length)
            .f32(self.pump_accel)
            .f32(self.swing_drag)
            .f32(self.max_swing_angle)
            .f32(self.bounce_min_speed)
            .f32(self.bounce_max_speed)
            .f32(self.knockback_speed);
    }
}

/// A field of [`Params`] that fails [`Params::check`], and the rule it breaks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BadParam {
    pub field: &'static str,
    pub rule: &'static str,
}

impl fmt::Display for BadParam {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {}", self.field, self.rule)
    }
}

impl std::error::Error for BadParam {}

impl Params {
    /// For serde's `skip_serializing_if`, which passes a reference.
    pub fn is_earth(&self) -> bool {
        *self == Params::EARTH
    }
}

impl Default for Params {
    fn default() -> Self {
        Params::EARTH
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_wall_run_below_its_minimum_speed() {
        let p = Params::EARTH;
        let lip = p.overhead_reach() + 0.5;
        let v = p.wall_run_speed_needed(lip, false).unwrap();
        assert!((p.wall_run_min_speed..=p.run_speed).contains(&v), "{v}");
        let slow = Params {
            wall_run_min_speed: p.run_speed + 1.0,
            ..p
        };
        assert_eq!(slow.wall_run_speed_needed(lip, false), None);
    }

    #[test]
    // ANCHOR: plausible
    fn body_numbers_are_plausible() {
        let p = Params::EARTH;
        // A strong running jump, not a superhero's.
        assert!(
            (0.8..=1.0).contains(&p.jump_apex()),
            "apex {}",
            p.jump_apex()
        );
        // Hands overhead reach about 2.1 m standing, like a real 1.7 m person's.
        let overhead = p.overhead_reach();
        assert!((2.0..=2.3).contains(&overhead), "overhead reach {overhead}");
        // Hanging, the center of mass is about 0.9 m above the feet, at the hips, as
        // a real body's is (about 0.55 of its height).
        let com = overhead - p.swing_length;
        assert!((0.85..=1.0).contains(&com), "center of mass {com}");
        // Dropping off a wall top of about 2 m is fine; higher needs a brace.
        assert!((1.8..=2.5).contains(&p.safe_drop_height()));
        assert!(p.slide_height < p.body_height);
    }
    // ANCHOR_END: plausible

    #[test]
    // ANCHOR: check_test
    fn broken_numbers_are_rejected() {
        assert_eq!(Params::EARTH.check(), Ok(()));
        let earth_with = |change: fn(&mut Params)| {
            let mut p = Params::EARTH;
            change(&mut p);
            p
        };
        let broken = [
            (earth_with(|p| p.stumble_ticks = 0), "stumble_ticks"),
            (earth_with(|p| p.gravity = -9.81), "gravity"),
            (earth_with(|p| p.run_speed = f32::NAN), "run_speed"),
            (earth_with(|p| p.slide_height = 2.0), "slide_height"),
            (
                earth_with(|p| p.stumble_speed_factor = 1.5),
                "stumble_speed_factor",
            ),
        ];
        for (p, field) in broken {
            assert_eq!(p.check().map_err(|b| b.field), Err(field));
        }
    }
    // ANCHOR_END: check_test
}
