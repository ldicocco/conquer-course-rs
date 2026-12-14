//! Cannonballs: hazards whose every position is a function of the tick.
//!
//! A ball is never stored in [`crate::SimState`]. Ball `k` of a cannon leaves the
//! muzzle at a tick computed from the cannon's seed and `k`, and flies at a constant
//! speed, so its position at any tick is a formula. The state a search copies stays
//! small, a replay needs nothing but the course, and the game draws the same balls the
//! referee checks by calling [`balls`].

use crate::DT;
use crate::course::{Cannon, Track};

// ANCHOR: splitmix
/// SplitMix64: one 64-bit output from one 64-bit input. Used as a counter-based
/// generator: number k of a stream is `splitmix64(seed + k)`, computed directly, with
/// no state to step (the reference SplitMix64 generator adds 0x9e3779b97f4a7c15 per
/// step instead of 1).
pub fn splitmix64(x: u64) -> u64 {
    let mut z = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}
// ANCHOR_END: splitmix

/// A cannonball in the lane.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ball {
    /// Which cannon fired it, and its number in that cannon's sequence: together they
    /// name the ball across ticks.
    pub cannon: usize,
    pub k: u32,
    pub x: f32,
    pub y: f32,
    pub radius: f32,
}

// ANCHOR: fire_tick
impl Cannon {
    /// The tick at which ball `k` leaves the muzzle: `k` periods, plus a delay of up
    /// to half a period drawn from the cannon's seed.
    pub fn fire_tick(&self, k: u32) -> u32 {
        let spread = u64::from(self.every_ticks / 2 + 1);
        let delay = splitmix64(self.seed.wrapping_add(u64::from(k))) % spread;
        let delay = u32::try_from(delay).expect("the delay is below every_ticks");
        k * self.every_ticks + delay
    }

    /// Where ball `k` is at `tick`, if it is in flight.
    pub fn ball(&self, index: usize, k: u32, tick: u32) -> Option<Ball> {
        let fired = self.fire_tick(k);
        let age = tick.checked_sub(fired)?;
        (age < self.lifetime_ticks).then_some(Ball {
            cannon: index,
            k,
            x: self.x - self.speed * (age as f32 * DT),
            y: self.y,
            radius: self.radius,
        })
    }
}
// ANCHOR_END: fire_tick

// ANCHOR: balls
/// Every ball in flight at `tick`.
pub fn balls(track: &Track, tick: u32) -> impl Iterator<Item = Ball> {
    track
        .cannons
        .iter()
        .enumerate()
        .flat_map(move |(index, c)| {
            // Ball k is fired no earlier than k periods in and lives lifetime_ticks, so
            // only a few values of k can be in flight now.
            // A course may make lifetime_ticks huge (a far range, a slow ball).
            let span = c.lifetime_ticks.saturating_add(c.every_ticks);
            let first = tick.saturating_sub(span) / c.every_ticks;
            let last = tick / c.every_ticks;
            (first..=last).filter_map(move |k| c.ball(index, k, tick))
        })
}
// ANCHOR_END: balls

// ANCHOR: touches
impl Ball {
    /// Does the ball touch the box from (x0, y0) to (x1, y1)? The distance from the
    /// center to the nearest point of the box, squared, against the radius squared.
    pub fn touches(&self, x0: f32, x1: f32, y0: f32, y1: f32) -> bool {
        let dx = self.x - self.x.clamp(x0, x1);
        let dy = self.y - self.y.clamp(y0, y1);
        dx * dx + dy * dy <= self.radius * self.radius
    }
}
// ANCHOR_END: touches

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splitmix_known_values() {
        // The first outputs of the reference SplitMix64 stream seeded with 0.
        assert_eq!(splitmix64(0), 0xe220_a839_7b1d_cdaf);
        assert_eq!(splitmix64(0x9e37_79b9_7f4a_7c15), 0x6e78_9e6a_a1b9_65f4);
    }

    #[test]
    fn fire_ticks_are_spread_within_half_a_period() {
        let c = Cannon {
            x: 10.0,
            y: 0.5,
            radius: 0.25,
            speed: 8.0,
            every_ticks: 120,
            lifetime_ticks: 150,
            seed: 42,
        };
        for k in 0..1000 {
            let t = c.fire_tick(k);
            assert!((k * 120..=k * 120 + 60).contains(&t), "ball {k} at {t}");
        }
        // Not all the same delay.
        let delays: Vec<u32> = (0..20).map(|k| c.fire_tick(k) - k * 120).collect();
        assert!(delays.iter().any(|&d| d != delays[0]));
    }

    #[test]
    fn a_ball_that_lives_forever_does_not_overflow() {
        let c = Cannon {
            x: 10.0,
            y: 0.5,
            radius: 0.25,
            speed: 1e-5,
            every_ticks: 120,
            lifetime_ticks: u32::MAX,
            seed: 7,
        };
        let track = Track {
            cannons: vec![c],
            ..Track::new(&crate::Course {
                name: String::new(),
                seed: 0,
                spawn: (0.0, 0.0),
                finish_x: 10.0,
                kill_y: -6.0,
                params: crate::Params::EARTH,
                pieces: Vec::new(),
            })
        };
        // Every ball fired by tick 1000 is still in flight.
        let fired = (0..10).filter(|&k| c.fire_tick(k) <= 1000).count();
        assert_eq!(balls(&track, 1000).count(), fired);
    }
}
