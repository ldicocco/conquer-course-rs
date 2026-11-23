//! The body's numbers. Reach and power come from here, never from a mesh or an
//! animation, so every character, whatever it looks like, can clear the same courses.
//!
//! The numbers are a little generous for a real teenager (a running jump of 0.9 m is an
//! athlete's), but they are kept physically plausible: arm reach is about 1 m, not the
//! 2.4 m the original game had to fake in its animations.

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
    /// Distance from shoulder to fingertips, m (ledge and bar grabs, Step 3).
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
        arm_reach: 1.0,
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
    };
    // ANCHOR_END: earth

    // ANCHOR: derived
    /// Highest point of a jump above take-off, m (continuous formula).
    pub fn jump_apex(&self) -> f32 {
        self.jump_speed * self.jump_speed / (2.0 * self.gravity)
    }

    /// Height of a drop that lands exactly at `hard_landing_speed`, m.
    pub fn safe_drop_height(&self) -> f32 {
        self.hard_landing_speed * self.hard_landing_speed / (2.0 * self.gravity)
    }
    // ANCHOR_END: derived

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
        // A buffer of 0 ticks would make every jump press expire unused.
        let ticks = [
            ("jump_buffer_ticks", u16::from(self.jump_buffer_ticks)),
            ("slide_ticks", self.slide_ticks),
            ("stumble_ticks", self.stumble_ticks),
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
            .f32(self.stumble_speed_factor);
    }
}

/// A field of [`Params`] that fails [`Params::check`], and the rule it breaks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BadParam {
    pub field: &'static str,
    pub rule: &'static str,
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
    // ANCHOR: plausible
    fn body_numbers_are_plausible() {
        let p = Params::EARTH;
        // A strong running jump, not a superhero's.
        assert!(
            (0.8..=1.0).contains(&p.jump_apex()),
            "apex {}",
            p.jump_apex()
        );
        // Hands overhead reach about 2.4 m standing, like a 1.7 m teenager.
        let overhead = p.shoulder_height + p.arm_reach;
        assert!((2.2..=2.5).contains(&overhead), "overhead reach {overhead}");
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
