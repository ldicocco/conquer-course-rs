# Appendix C · The Body's Numbers

> [!NOTE]
> This appendix is generated from the code by `cargo run -p cc-cli -- params --markdown`
> and grows as `Params` does. It reflects the end of Step 2.

Every number that limits what the body can do is a field of `Params`
(`crates/cc-sim/src/params.rs`). Courses use `Params::EARTH` unless they override it;
lessons may change it (Chapter 2 explains why reach belongs here and not to a mesh).

## Values

| Field | Value | Unit |
|---|---|---|
| `gravity` | 9.81 | m/s² |
| `body_width` | 0.4 | m |
| `body_height` | 1.7 | m |
| `slide_height` | 0.8 | m |
| `shoulder_height` | 1.4 | m |
| `arm_reach` | 1 | m |
| `run_speed` | 7 | m/s |
| `run_accel` | 10 | m/s² |
| `ground_decel` | 14 | m/s² |
| `air_accel` | 4 | m/s² |
| `jump_speed` | 4.2 | m/s |
| `coyote_ticks` | 8 | ticks |
| `jump_buffer_ticks` | 8 | ticks |
| `slide_min_speed` | 3 | m/s |
| `slide_ticks` | 72 | ticks |
| `slide_decel` | 2.5 | m/s² |
| `crawl_speed` | 1.5 | m/s |
| `hard_landing_speed` | 6.5 | m/s |
| `stumble_ticks` | 48 | ticks |
| `stumble_speed_factor` | 0.4 |  |
| `grab_buffer_ticks` | 15 | ticks |
| `climb_speed` | 2 | m/s |
| `wall_run_factor` | 0.8 |  |
| `wall_run_min_speed` | 3 | m/s |
| `swing_length` | 1.5 | m |
| `pump_accel` | 2 | m/s² |
| `swing_drag` | 0.2 | 1/rad |
| `max_swing_angle` | 1.4 | rad |
| `bounce_min_speed` | 2 | m/s |
| `bounce_max_speed` | 9 | m/s |
| `knockback_speed` | 3 | m/s |

| Derived quantity | Value | Unit |
|---|---|---|
| jump apex, v²/2g | 0.899 | m |
| airtime of a jump on flat ground, 2v/g | 0.856 | s |
| jump range at run_speed | 5.99 | m |
| time to run_speed from rest | 0.70 | s |
| overhead reach, shoulder + arm | 2.40 | m |
| highest safe drop without a brace | 2.15 | m |
| slide duration | 0.60 | s |
| coyote time | 67 | ms |
| jump buffer | 67 | ms |
| grab buffer | 125 | ms |
| wall run rise at run_speed, (k·v)²/2g | 1.60 | m |
| warped-wall lip in reach, running | 4.00 | m |
| warped-wall lip in reach, with a jump | 4.90 | m |
| bar swing period (small), 2π√(L/g) | 2.46 | s |
| swing amplitude pumping sustains | 0.87 | rad |

Derived quantities use the continuous formulas. The simulator's stepped values differ
slightly, for reasons Chapter 5 explains. For example, the measured range of a running
jump is within about 1.5 ticks' worth of distance of 5.99 m.

## The fields

The doc comment of each field states its meaning and unit:

```rust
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
    /// length of the pendulum on a bar (on a rope, the grip is added).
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
}
```

## Plausibility

A test keeps the values within the range of a real, athletic teenager. Changing a
value outside it fails `cargo test`:

```rust
fn body_numbers_are_plausible() {
    let p = Params::EARTH;
    // A strong running jump, not a superhero's.
    assert!(
        (0.8..=1.0).contains(&p.jump_apex()),
        "apex {}",
        p.jump_apex()
    );
    // Hands overhead reach about 2.4 m standing, like a 1.7 m teenager.
    let overhead = p.overhead_reach();
    assert!((2.2..=2.5).contains(&overhead), "overhead reach {overhead}");
    // Dropping off a wall top of about 2 m is fine; higher needs a brace.
    assert!((1.8..=2.5).contains(&p.safe_drop_height()));
    assert!(p.slide_height < p.body_height);
}
```
