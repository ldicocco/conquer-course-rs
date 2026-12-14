# Chapter 3 · A World in a Lane

Before a simulator can step anything, it needs a world to step in. For a referee that
world has to be small, exact and boring: a few numbers that describe a body, a few
boxes that describe a course, and a guarantee that the same file always produces the
same world, bit for bit. Everything exciting, including the 3D scenery, the camera
and the figure that leans into a run, lives outside the referee and is allowed to be
approximate. Inside, nothing is approximate unless it is stated and measured.

This chapter builds that world. It starts with units and axes, then follows the path a
course takes from a text file to the data structure the simulator steps against. Along
the way you will see two types that look redundant at first, `Course` and `Track`,
and why keeping them apart is worth the second type. You will also see the course
fingerprint, the hash that ties every recorded run to the exact course it was recorded
on, and the reason the course's name is deliberately left out of it.

**In this chapter you will learn:**

- why the referee works in a two-dimensional lane while the game draws three
  dimensions;
- how `Params` holds the body's numbers, and why reach lives there and not in a mesh;
- how a course is written in RON, parsed without the simulator depending on any
  format, and validated before anything steps on it;
- why the simulator steps a compiled `Track` rather than the `Course` itself;
- what the course fingerprint covers, and why renaming a course keeps its tapes
  valid;
- how a contact tolerance of a tenth of a millimeter decides whether a body is "on" a
  surface or "inside" it.

## Units, axes and the lane

The original game is drawn in 3D, and so is this one (Chapter 8). But every obstacle
it teaches is a side-on problem: how far a jump carries, how high a wall is, whether
the head clears a beam. The article comes to the same view: after building a 3D World
Slicer, its author realized that "finding a single clearable lane cutting through a 3D
world is just as interesting" as free movement. So the referee works in a **lane**:
two coordinates, no depth.

- **x** runs along the course, toward the finish. Positive is forward.
- **y** is up. Ground is usually at `y = 0`, but nothing requires it; the training
  course has a lower section at `y = -2.5`.
- **Units are SI**: meters, seconds, meters per second. Nothing is in pixels or
  "units". When a lesson in the Dojo (Chapter 18) puts the formula's 5.99 m jump next
  to the referee's 5.95 m (Chapter 5), both numbers are meters, and the lesson can
  compare them directly.
- A body's **position is its feet**: the center of the bottom edge of its box. That
  makes "standing on the ground" mean `y == top`, and the body's height is simply
  added upward.

Time is a fixed tick. The constants live in `crates/cc-sim/src/lib.rs`:

```rust
/// Ticks per simulated second.
pub const TICK_HZ: u32 = 120;
/// Length of one tick in seconds.
pub const DT: f32 = 1.0 / TICK_HZ as f32;
```

`DT` is computed once from `TICK_HZ` as an `f32`. Every place that integrates uses this
one constant, so there is exactly one rounding of 1/120 in the whole program. Chapter
5 shows why that matters more than it seems.

## The body's numbers

Chapter 2 introduced `Params` as the place where the body's abilities are decided up
front. Here is the full struct from `crates/cc-sim/src/params.rs`:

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
}
```

The last eleven fields, from `grab_buffer_ticks` on, came with Step 3's obstacles;
Chapters 10 to 12 introduce them. Three design choices are visible in the struct.

**Every ability is a number.** How high a jump goes, how far a hand reaches, how hard
a landing may be before the knees give: all of these are fields. Nothing about the
character's ability lives in an animation, a mesh or a collider shape. The original
game learned this the hard way. Its simulator let a hand grab a ledge 2.4 m from the
hips while a real arm reaches about 1 m, and the animation had to cheat by blending.
Here `arm_reach` is 0.7 m, from the shoulder to the grip. The ledge grab of Step 3
measures reach with exactly that number (Chapter 10), and the animation of Step 8
follows the referee, not the other way around: its skeleton is built from `Params`
(Chapter 20). That is also how the number changed. The skeleton showed that the first
value, 1.0 m, gave arms that hung to the knees, and the fix went into `Params`, not
into the mesh.

**Durations are counted in ticks where the rule is about ticks.** `coyote_ticks`,
`jump_buffer_ticks`, `slide_ticks`, `stumble_ticks` and Step 3's `grab_buffer_ticks`
are integers. They are compared to counters that decrease by one per tick, and an
integer counter can't drift. Rates (`run_accel`, `slide_decel`) stay in SI units,
because they multiply `DT`.

**`#[serde(default)]` on the whole struct.** A course file can override one field,
say to lower gravity, and inherit the rest from the default, which is the Earth
preset:

```rust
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
```

Derived quantities are computed from the continuous formulas, and are used by the
tests and by `cc-cli params` (the third, `overhead_reach`, was added in Step 3):

```rust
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
```

`cc-cli params` prints every field together with the derived quantities; Appendix C is
generated from it. These are the numbers the rest of the book keeps returning to:

```text
...
jump apex, v²/2g                            0.899 m
airtime of a jump on flat ground, 2v/g      0.856 s
jump range at run_speed                      5.99 m
time to run_speed from rest                  0.70 s
overhead reach, shoulder + arm               2.10 m
highest safe drop without a brace            2.15 m
slide duration                               0.60 s
coyote time                                    67 ms
jump buffer                                    67 ms
...
```

A unit test keeps them honest. If someone later "improves the feel" by doubling the
jump speed, this test fails and asks them to justify it:

```rust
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
```

## Pieces: what a course is made of

A course is a list of pieces. Step 1 had three kinds, defined in
`crates/cc-sim/src/course.rs`. Step 3 added the five at the end of the enum, which
Chapters 10 to 12 describe:

```rust
/// One piece of a course. Gaps are not pieces: a gap is where there is no ground.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Piece {
    /// Solid ground from `x0` to `x1` with its surface at `top`; solid all the way
    /// down.
    Ground { x0: f32, x1: f32, top: f32 },
    /// A wall: like ground, but narrow and meant to be jumped over or climbed. A
    /// separate kind so that editors, lessons and the primitives table can tell them
    /// apart.
    Wall { x0: f32, x1: f32, top: f32 },
    /// A beam across the lane with its underside at `bottom`: slide under it.
    LowBeam {
        x0: f32,
        x1: f32,
        bottom: f32,
        thickness: f32,
    },
    /// A wall whose face at `x0` curves into the ground: running into it turns speed
    /// into height (Step 3). From the other side it is an ordinary wall.
    WarpedWall { x0: f32, x1: f32, top: f32 },
    /// `count` bars across the lane at height `y`, `spacing` apart from `x0` on: monkey
    /// bars, or a single bar to swing from.
    Bars {
        x0: f32,
        y: f32,
        spacing: f32,
        count: u16,
    },
    /// A rope hanging from (`x`, `top`), `length` m long.
    Rope { x: f32, top: f32, length: f32 },
    /// A trampoline whose bed, at `top`, returns `restitution` of the landing speed.
    Trampoline {
        x0: f32,
        x1: f32,
        top: f32,
        restitution: f32,
    },
    /// A cannon at (`x`, `y`) that fires balls of `radius` toward the start at `speed`
    /// m/s, about every `every_ticks` ticks; each ball flies `range` m. The exact
    /// times come from the course's seed. The cannon itself stands beside the lane.
    Cannon {
        x: f32,
        y: f32,
        radius: f32,
        speed: f32,
        every_ticks: u16,
        range: f32,
    },
}
```

`Ground` and `Wall` are the same shape to the referee: a solid that reaches from its
`top` all the way down. A `Wall` is a separate variant only so that the people and
programs who reason about courses can tell them apart: the game draws them
differently, the editor (Chapter 16) adds and lists them as different kinds, and the
primitives table has a `Wall` column with its own rules. (Step 3 found no rule that
needed the difference: a ledge grab catches the top corner of a wall and the edge of
ground at a gap alike, Chapter 10.) `kind()` maps each variant to its column of the
primitives table.

A `LowBeam` is the only piece with an underside: a solid box from `bottom` to `bottom
+ thickness`. Standing bodies hit it; sliding bodies (0.8 m tall) pass under it if
`bottom` is above 0.8 m.

**Gaps are not pieces.** A gap is the absence of ground. This sounds like a small
decision, but it removes a whole class of inconsistencies: there is no way to place a
gap that overlaps a piece, no gap whose width disagrees with the ground around it.
The width of a gap is simply the distance between two ground pieces. The primitives
table still has a `Gap` column, because a gap is an obstacle even though it isn't a
piece.

## The course file

The course as a designer writes it is a plain struct:

```rust
/// A course as written by a designer or an editor.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Course {
    pub name: String,
    /// Seed for anything random on the course (cannonballs, Step 3). Part of the
    /// fingerprint, so a replay on a reseeded course is rejected.
    #[serde(default)]
    pub seed: u64,
    /// Where the feet start.
    pub spawn: (f32, f32),
    /// Crossing this x finishes the run.
    pub finish_x: f32,
    /// Falling below this y ends the run.
    #[serde(default = "default_kill_y")]
    pub kill_y: f32,
    /// Left out when written if it is [`Params::EARTH`], as course files leave it out
    /// (Step 4: it is most of a shared course's size).
    #[serde(default, skip_serializing_if = "Params::is_earth")]
    pub params: Params,
    pub pieces: Vec<Piece>,
}
```

Every field that is not essential has a default: `seed` is 0, `kill_y` is -6 m, and
`params` is the Earth preset. (`skip_serializing_if` works the other way: a course
with the Earth preset is written without `params`, by the editor or into a share link,
because the parameters would be most of a shared course's size; Chapter 13.) The
smallest valid course is therefore short. This is `assets/courses/flat.course.ron`,
complete:

```ron
// The simplest course: run to the finish.
(
    name: "Flat",
    spawn: (1.0, 0.0),
    finish_x: 30.0,
    pieces: [
        Ground(x0: 0.0, x1: 40.0, top: 0.0),
    ],
)
```

The format is RON (Rusty Object Notation), which maps one to one onto serde's data
model: structs are `( ... )`, enum variants are written by name with their fields in
parentheses, and comments are allowed. Here is the training course, which uses every
Step 1 move once:

```ron
// Every Step 1 move once: gap, low wall, beam to slide under, step up, and a
// 3.1 m drop that needs a brace (hold S/↓ before landing).
(
    name: "Training",
    spawn: (1.0, 0.0),
    finish_x: 80.0,
    pieces: [
        Ground(x0: 0.0, x1: 20.0, top: 0.0),
        // gap 20.0 .. 22.5
        Ground(x0: 22.5, x1: 50.0, top: 0.0),
        Wall(x0: 30.0, x1: 30.6, top: 0.7),
        LowBeam(x0: 38.0, x1: 40.5, bottom: 1.0, thickness: 0.4),
        Ground(x0: 50.0, x1: 60.0, top: 0.6),
        Ground(x0: 60.0, x1: 85.0, top: -2.5),
    ],
)
```

Its numbers were not chosen by eye. A few of them, worked out with the formulas from
`Params`:

- **The gap** is 2.5 m. A jump at full speed covers about 6 m, so the take-off window
  is wide: replays of one-press tapes clear the gap with a take-off anywhere from
  about 3.5 m before the edge to the last coyote tick after it.
- **The wall** is 0.7 m high and 0.6 m thick. A jump at 4.2 m/s stays above 0.7 m
  between about 0.23 s and 0.63 s after take-off: 0.4 s, or 2.8 m of travel at 7 m/s,
  for a box that needs to clear 0.6 + 0.4 m. Easy, on purpose: it's the first wall.
- **The beam** has its underside at 1.0 m (a standing body at 1.7 m hits it; a
  sliding body at 0.8 m passes) and is 2.5 m long. A slide lasts 0.6 s and covers
  about 3.75 m from full speed, so there is roughly 0.85 m (14 ticks) of slack for
  starting it.
- **The step** up to 0.6 m needs a jump; running into its face is blocked.
- **The drop** from 0.6 m down to -2.5 m is 3.1 m, plus the arc of running off the
  edge. Landing speed is about $\sqrt{2 g h} \approx 7.8$ m/s, above the 6.5 m/s
  limit: without a brace, the runner stumbles (Chapter 4 shows the cost).
- **`kill_y`** stays at its default of -6 m. The first sketch of the simulator had a
  fixed kill plane at -3 m, which would have been half a meter below this course's
  lower ground: far too close. Designing the drop turned the kill plane into a
  course field with a default that leaves 3.5 m of margin below the lowest ground.

## Parsing without a format

The referee depends on `serde` but on no format crate. The game, the command-line
tool, the tests and the share links read courses with the `ron` crate; the server
(Step 9) receives them inside JSON messages, as share-link text. Which format a caller
uses is not the referee's business, so `Course` offers a parse helper that takes the
deserializer as a function:

```rust
/// Parse with any deserializer, e.g. `Course::parse_with(text, ron::from_str)`,
/// then validate. The crate itself depends on no format: the game, the CLI and the
/// tests use `ron` (the server reads the RON of a share link carried in its JSON
/// messages).
pub fn parse_with<'a, E: fmt::Display>(
    text: &'a str,
    parse: impl FnOnce(&'a str) -> Result<Course, E>,
) -> Result<Course, CourseError> {
    let course = parse(text).map_err(|e| CourseError::Parse(e.to_string()))?;
    course.validate()?;
    Ok(course)
}
```

A caller writes `Course::parse_with(&text, ron::from_str)` and gets back either a
validated course or a `CourseError`. Parse errors are turned into strings, so the
referee's error type doesn't depend on `ron::Error`.

The explicit lifetime `'a` is there for a reason the compiler insisted on. The first
version of this function was written as

```rust
pub fn parse_with<E: std::fmt::Display>(
    text: &str,
    parse: impl FnOnce(&str) -> Result<Course, E>,
) -> Result<Course, CourseError>
```

and the first caller, `Course::parse_with(&text, ron::from_str)`, failed to compile:

```text
error: implementation of `FnOnce` is not general enough
   = note: `fn(&'2 str) -> _ {ron::from_str::<'2, Course>}` must implement
           `FnOnce<(&'1 str,)>`, for any lifetime `'1`...
   = note: ...but it actually implements `FnOnce<(&'2 str,)>`, for some specific
           lifetime `'2`
```

`impl FnOnce(&str)` means "a function that accepts a string slice of *any* lifetime".
`ron::from_str::<'de, T>` is generic over a deserializer lifetime `'de` that it may
borrow from, so a single instantiation of it works for one lifetime only. Tying both to
the same `'a` says what is really needed: the function is called once, on this text.

An even earlier draft had a `Course::from_ron` method that returned an error telling the
caller to use something else, because `ron` was only a dev-dependency of the crate. It
was removed before it ever had a caller. A stub that exists only to redirect people is
documentation pretending to be code.

## Validation: no course steps until it is sane

Parsing proves a file has the right shape. Validation proves its numbers make sense:

```rust
pub fn validate(&self) -> Result<(), CourseError> {
    let fields = [
        ("spawn", self.spawn.0),
        ("spawn", self.spawn.1),
        ("finish_x", self.finish_x),
        ("kill_y", self.kill_y),
    ];
    for (field, v) in fields {
        if !v.is_finite() {
            return Err(CourseError::NotFiniteField { field });
        }
    }
    self.params.check()?;
    for (index, piece) in self.pieces.iter().enumerate() {
        piece.check(index)?;
    }
    if self.finish_x <= self.spawn.0 {
        return Err(CourseError::FinishBeforeSpawn);
    }
    if self.kill_y >= self.spawn.1 {
        return Err(CourseError::KillAboveSpawn);
    }
    let track = Track::new(self);
    if track.holds.len() > usize::from(u16::MAX) {
        return Err(CourseError::TooManyHolds);
    }
    let (x, y) = self.spawn;
    if track.overlaps(x, y, self.params.body_height) {
        return Err(CourseError::SpawnInsideSolid);
    }
    if !track.supported(x, y) {
        return Err(CourseError::SpawnNotOnGround);
    }
    Ok(())
}
```

The checks, in order:

1. **Every number is finite**: the spawn, the finish and the kill plane first, and
   each piece's numbers before its other rules (check 3). A NaN in a course would
   poison every comparison it touches, and comparisons with NaN are always false, so
   a body could fall through a piece, or never cross a NaN finish line, without any
   error. This check comes first so that the following ones compare real numbers.
2. **The body's numbers are usable** (`Params::check`, below).
3. **Every piece follows the rules of its kind** (`Piece::check`): finite numbers, a
   positive width, a positive thickness for a beam.
4. **The finish is ahead of the spawn, and the kill plane below the spawn.** A kill
   plane above the spawn would end every run on its first tick.
5. **At most 65,535 bars and ropes**, the most a hold index can count.
6. **The body at the spawn doesn't overlap any solid.**
7. **The spawn stands on a surface.** A spawn in mid-air would start the run with a
   fall, which is legal physics but almost certainly a typo.

Step 1 checked the pieces inline and had no fifth check. Step 3 moved the per-piece
checks into `Piece::check`, with a rule for each new kind of piece (Chapter 10), and
added the fifth along with bars and ropes, whose holds a `u16` index counts.

A course may override any field of `Params`, so the parameters are checked too:

```rust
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
```

Gravity, the body's sizes and the main speeds and accelerations must be positive.
Numbers for which zero still makes sense (`arm_reach`, `air_accel`, the minimum speeds,
the drags and the knockback) must be zero or more. The slide may be no taller than the
body, a stumble keeps between none and all of its speed, and every duration except
`coyote_ticks` lasts at least one tick (a course without coyote time is harsher, not
broken). Step 3 added two rules for its own fields: a swing must stay below a quarter
turn, and the slowest bounce can't be faster than the fastest.

These are not limits on how hard a course may be. A course with lower gravity or a
slower runner is still a course. They rule out numbers that break the rules
themselves: a stumble of zero ticks used to underflow its counter and stop the referee
with a panic, and a jump buffer of zero ticks would let every press expire unused. The
error names the field and the rule, for example
`params.stumble_ticks must be at least 1 tick`. A test breaks one field at a time and
checks that `check` names it:

```rust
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
```

`earth_with` takes a `fn(&mut Params)`, which the non-capturing closures in the list
coerce to, and returns a changed copy of the Earth preset. Comparing
`map_err(|b| b.field)` checks which field was blamed, without repeating the rule's
text.

The last two checks of the list ask their questions of the compiled `Track` described
below, the structure the simulator steps against. Here is what the command-line tool
says about a spawn half a meter above the ground, and about a wall placed where the
runner stands:

```text
error: the spawn point is not on top of a piece
error: the body at the spawn point overlaps a piece
```

And here are two parse errors, a misspelled piece kind and a misspelled field:

```text
error: cannot parse course: 7:9-7:15: Unexpected variant named `Gruond` in enum `Piece`, expected one of `Ground`, `Wall`, `LowBeam`, `WarpedWall`, `Bars`, `Rope`, `Trampoline`, or `Cannon` instead
error: cannot parse course: 7:43: Unexpected missing field named `top` in `Ground`
```

The unit tests in `course.rs` check the same cases, and a few more, without the file
system:

```rust
fn validation() {
    assert_eq!(flat().validate(), Ok(()));
    let mut c = flat();
    c.spawn = (1.0, 0.5);
    assert_eq!(c.validate(), Err(CourseError::SpawnNotOnGround));
    let mut c = flat();
    c.pieces.push(Piece::Wall {
        x0: 0.9,
        x1: 1.1,
        top: 1.0,
    });
    assert_eq!(c.validate(), Err(CourseError::SpawnInsideSolid));
    let mut c = flat();
    c.pieces[0] = Piece::Ground {
        x0: 5.0,
        x1: 5.0,
        top: 0.0,
    };
    assert_eq!(c.validate(), Err(CourseError::EmptyPiece { index: 0 }));
    let mut c = flat();
    c.finish_x = f32::NAN;
    let field = "finish_x";
    assert_eq!(c.validate(), Err(CourseError::NotFiniteField { field }));
    let mut c = flat();
    c.kill_y = 0.5;
    assert_eq!(c.validate(), Err(CourseError::KillAboveSpawn));
    let mut c = flat();
    c.params.stumble_ticks = 0;
    assert!(matches!(c.validate(), Err(CourseError::BadParam(_))));
}
```

> [!WARNING]
> Validation catches missing fields, but not extra ones. A piece written as
> `Ground(x0: 0.0, x1: 40.0, top: 0.0, height: 2.0)` parses without complaint and the
> `height` is silently ignored, because serde accepts unknown fields unless told
> otherwise. Exercise 2 fixes this.

## From Course to Track

`Course` is what a person writes: pieces with names that mean something to a designer,
defaults, a name for the menu. The simulator wants something else: a flat list of
boxes, sorted, with the constants it needs at hand. That is `Track`:

```rust
/// A course compiled for stepping: solid boxes sorted by `x0`, the ledges, holds and
/// cannons found in it, plus the constants.
#[derive(Clone, Debug)]
pub struct Track {
    pub params: Params,
    pub solids: Vec<Solid>,
    pub ledges: Vec<Ledge>,
    pub holds: Vec<Hold>,
    pub cannons: Vec<Cannon>,
    pub spawn: (f32, f32),
    pub finish_x: f32,
    pub kill_y: f32,
    pub fingerprint: u64,
}
```

In Step 1 `solids` was a `Vec<Aabb>` and the last three lists didn't exist. Step 3 gave
each solid a surface and added the ledges, holds and cannons (Chapter 10); what this
chapter says about the boxes holds for both versions.

![A course travels from a RON file through parsing and validation to the compiled Track, which also stores the course's fingerprint, computed without its name, and which step() reads 120 times a second.](../images/ch03-course-to-track.svg)

The compilation is one pass over the pieces:

```rust
pub fn new(course: &Course) -> Track {
    // Ground and walls are solid down to below the kill plane.
    let floor = course.kill_y - 1.0;
    let column = |x0, x1, top, surface| Solid {
        x0,
        x1,
        y0: floor,
        y1: top,
        surface,
    };
    let mut solids: Vec<Solid> = course
        .pieces
        .iter()
        .filter_map(|piece| match *piece {
            Piece::Ground { x0, x1, top } | Piece::Wall { x0, x1, top } => {
                Some(column(x0, x1, top, Surface::Firm))
            }
            Piece::WarpedWall { x0, x1, top } => {
                Some(column(x0, x1, top, Surface::Warped))
            }
            Piece::Trampoline {
                x0,
                x1,
                top,
                restitution,
            } => Some(column(x0, x1, top, Surface::Bed { restitution })),
            Piece::LowBeam {
                x0,
                x1,
                bottom,
                thickness,
            } => Some(Solid {
                x0,
                x1,
                y0: bottom,
                y1: bottom + thickness,
                surface: Surface::Firm,
            }),
            Piece::Bars { .. } | Piece::Rope { .. } | Piece::Cannon { .. } => None,
        })
        .collect();
    // A stable order (sort_by is stable) so that the same course always gives the
    // same track.
    solids.sort_by(|a, b| a.x0.total_cmp(&b.x0));
    let mut track = Track {
        params: course.params,
        solids,
        ledges: Vec::new(),
        holds: holds(course),
        cannons: cannons(course),
        spawn: course.spawn,
        finish_x: course.finish_x,
        kill_y: course.kill_y,
        fingerprint: course.fingerprint(),
    };
    track.ledges = ledges(course, &track);
    track
}
```

Ground and walls (and, since Step 3, warped walls and trampolines) become boxes that
reach one meter below the kill plane; bars, ropes and cannons are not solid. Making them
deep, instead of thin slabs, matters for collisions: a body that comes in fast from the
side hits a full-height face, so there is no thin edge to slip past, and a body below
the top of a piece is always inside a solid, never under it.

The boxes are sorted by their left edge with `sort_by`, which is a stable sort, and
with `total_cmp`, which gives a total order even for the floats that validation has
already excluded. The same course therefore always gives the same `Track`, with its
solids in the same order. The order matters less than you might think, because the
collision code in Chapter 4 takes the minimum or maximum over all hits, which is
order-independent. But "the same input gives the same data structure" is a property
that costs nothing here and saves hours of doubt later.

Why compile at all? Three reasons:

- **Speed.** The simulator runs about 60 to 100 million steps per second on one core
  (Chapter 6). Matching on a piece enum, adding `bottom + thickness` and picking
  floors in every step would waste a good part of that. `Track` does it once.
- **One geometry for everyone.** The validation above, the simulator, the solver, the
  debug view's predictions (Chapter 9) and the editor's verdict (Chapter 16) all ask
  the same questions of the same boxes. If the editor computed overlaps from `Piece`
  directly, sooner or later it would disagree with the referee about whether a beam
  blocks a slide.
- **The fingerprint travels with it.** `Track::new` computes the course fingerprint
  once and stores it, so `replay` (Chapter 5) can reject a tape recorded on another
  course without rehashing the course every time.

`Aabb` is a plain box (the track's solids were `Aabb`s until Step 3; the view still
uses the type), and `EPS` is the contact tolerance:

```rust
/// An axis-aligned box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Aabb {
    pub x0: f32,
    pub x1: f32,
    pub y0: f32,
    pub y1: f32,
}

/// Small tolerance for contacts, m. A body resting exactly on a surface is "on" it,
/// not "inside" it.
pub(crate) const EPS: f32 = 1e-4;
```

## Two questions every part of the program asks

`Track` answers two geometric questions. The first: does a body with its feet at
`(x, y)` and a given height overlap any solid?

```rust
/// Does a body with feet at (x, y) and the given height overlap any solid?
pub fn overlaps(&self, x: f32, y: f32, height: f32) -> bool {
    let half = self.params.body_width * 0.5;
    !self.free(x - half, x + half, y, y + height)
}

/// Is the box from (x0, y0) to (x1, y1) clear of every solid? Touching is clear.
pub fn free(&self, x0: f32, x1: f32, y0: f32, y1: f32) -> bool {
    let (l, r, b, t) = (x0 + EPS, x1 - EPS, y0 + EPS, y1 - EPS);
    !self
        .solids
        .iter()
        .any(|s| s.x0 < r && s.x1 > l && s.y0 < t && s.y1 > b)
}
```

Since Step 3 the test itself lives in `Track::free`, which asks the same question of
any box; the new rules use it to check, for example, that there is room to pull up onto
a ledge. The box is shrunk by `EPS` on every side before testing. Without that, a body
standing exactly on the ground (`y == top`) would overlap the ground box along a line of
zero thickness and count as "inside" it, and a body pressed flush against a wall after
a collision would count as overlapping the wall. With the shrink, touching is not
overlapping. A tenth of a millimeter is far below anything a player could see, and
far above the rounding error of `f32` at the coordinates of a course (at 100 m, one
unit in the last place of an `f32` is about 8 micrometers).

The second question: is there a surface directly under the feet?

```rust
/// Is there a surface directly under feet at (x, y)?
pub fn supported(&self, x: f32, y: f32) -> bool {
    let half = self.params.body_width * 0.5;
    let (l, r) = (x - half + EPS, x + half - EPS);
    self.solids
        .iter()
        .any(|s| s.x0 < r && s.x1 > l && (s.y1 - y).abs() <= 1e-3)
}
```

This one uses a looser tolerance, 1 mm, on the vertical distance between the feet and
a top. Validation uses it to reject floating spawns. The simulator itself does not
ask it every tick: as Chapter 4 explains, a grounded body applies gravity and lets the
collision resolution snap it back onto the surface, which detects running off an edge
for free.

Notice what the horizontal test implies: the body's box is 0.4 m wide, so a body is
still supported while any part of its box (minus the tolerance) is above the ground.
On the training course the first ground ends at x = 20.0, and a runner whose feet are
at x = 20.15 is still running. The autopilot in Chapter 6 learned to use exactly that
margin, and its jumps over the first gap take off at x = 20.16.

## The fingerprint

A tape records inputs, not positions. Replayed on a different course, the same inputs
produce a different run, so a tape is only meaningful together with the course it was
recorded on. The fingerprint is a 64-bit hash of everything about a course that can
change a run:

```rust
/// A stable fingerprint of everything that affects a run. The name is left out,
/// so renaming a course keeps its tapes valid.
pub fn fingerprint(&self) -> u64 {
    let mut h = StableHasher::new();
    h.u64(self.seed)
        .f32(self.spawn.0)
        .f32(self.spawn.1)
        .f32(self.finish_x)
        .f32(self.kill_y);
    self.params.hash_into(&mut h);
    // `validate` keeps a course far below 2^32 pieces.
    h.u32(u32::try_from(self.pieces.len()).unwrap_or(u32::MAX));
    for piece in &self.pieces {
        match *piece {
            Piece::Ground { x0, x1, top } => h.u8(0).f32(x0).f32(x1).f32(top),
            Piece::Wall { x0, x1, top } => h.u8(1).f32(x0).f32(x1).f32(top),
            Piece::LowBeam {
                x0,
                x1,
                bottom,
                thickness,
            } => h.u8(2).f32(x0).f32(x1).f32(bottom).f32(thickness),
            Piece::WarpedWall { x0, x1, top } => h.u8(3).f32(x0).f32(x1).f32(top),
            Piece::Bars {
                x0,
                y,
                spacing,
                count,
            } => h.u8(4).f32(x0).f32(y).f32(spacing).u16(count),
            Piece::Rope { x, top, length } => h.u8(5).f32(x).f32(top).f32(length),
            Piece::Trampoline {
                x0,
                x1,
                top,
                restitution,
            } => h.u8(6).f32(x0).f32(x1).f32(top).f32(restitution),
            Piece::Cannon {
                x,
                y,
                radius,
                speed,
                every_ticks,
                range,
            } => h
                .u8(7)
                .f32(x)
                .f32(y)
                .f32(radius)
                .f32(speed)
                .u16(every_ticks)
                .f32(range),
        };
    }
    h.finish()
}
```

It uses `StableHasher`, the FNV-1a hasher described in Chapter 5, so the same course
gives the same fingerprint on every platform and with every Rust version. Floats are
hashed by their bit patterns, so moving the finish by one centimeter changes the
fingerprint, and so does changing gravity in `params`. Each piece is prefixed with a
tag byte (0 to 7, one per kind) so that a wall and a ground with the same numbers hash
differently, and the number of pieces is hashed before them so that lists of
different lengths can't collide by concatenation.

**The name is left out.** Renaming "Training" to "Warm-up" changes nothing about how a
run unfolds, so it shouldn't invalidate the tapes recorded on it, the ghosts racing
on it or the leaderboard attached to it. Everything that *does* affect a run is in:
the seed (the cannonballs of Step 3 depend on it, Chapter 12), spawn, finish, kill
plane, every body parameter and every piece. The test says exactly this:

```rust
fn fingerprint_ignores_name_only() {
    let a = flat();
    let mut b = flat();
    b.name = "renamed".into();
    assert_eq!(a.fingerprint(), b.fingerprint());
    b.finish_x += 0.01;
    assert_ne!(a.fingerprint(), b.fingerprint());
}
```

When a tape is replayed on the wrong course, the error says which fingerprints
disagree. Here the training course's golden tape is replayed on the flat course
(`cc-cli run flat crates/cc-sim/tests/golden/training.golden.ron`; `run` reads the
tape out of a golden file):

```text
error: tape was recorded on course b6befcb5d981161a, not 07b262d9409ee51b
```

> [!NOTE]
> The fingerprint hashes the *validated, parsed* course, not the file's bytes.
> Reformatting the RON, reordering fields or adding comments doesn't change it. Two
> pieces listed in a different order do, because `pieces` is hashed in file order.
> Sorting pieces before hashing would make the fingerprint order-independent; it
> hasn't been needed yet.

## How it was built

The lane, the units and the decision that positions are feet came straight from the
plan (PLAN.md, section 2) and were never revisited. What changed while writing the
code was smaller and more instructive.

**Params came before pieces.** The body's numbers were fixed in Step 0, together with
the primitives table (Chapter 2), and the test `body_numbers_are_plausible` was written
at the same time. (One of them, the arm reach, was lowered after Step 10, once the
rigged runner of Step 8 had shown it; Chapter 2 tells how.) Only then were the pieces
defined, and the training course was designed by computing clearances from those
numbers, not by trial and error. The course worked the first time it was run, which is
the point: if the numbers come first, a course is arithmetic.

**`Params` moved into the course.** The first sketch had the body's numbers as global
constants. They became a struct with a `Default` before any code depended on them,
because the plan expected lessons to change gravity, and because a server verifying a
run must use exactly the numbers the run was recorded with. Putting `params` in
`Course`, and therefore in the fingerprint, gives both for free.

**The parse helper went through three versions**: the `from_ron` stub that redirected
callers (removed), the version without an explicit lifetime (rejected by the compiler
on its first call, from `cc-cli`), and the current one. The compiler error was the
first build failure of the project, and it was fixed in one line.

**The kill plane moved.** It started as a constant at -3 m and became the course field
`kill_y` with a default of -6 m while the drop on the training course was being
designed, as described above.

**What is missing, on purpose.** There is no `Piece::Gap`, no piece rotation and no
slope. Slopes would make "on the ground" a function instead of a comparison, and the
original game managed without them. If a later step needs them, the place to add them
is `Track`, and everything that asks `Track` its two questions will follow.

## Common pitfalls

- **Comparing feet to tops without a tolerance.** Use `Track::overlaps` and
  `Track::supported`; don't write new comparisons against `solids` in other crates.
- **Using a course without validating it.** `Course` has public fields, so a program
  can build one in code. Call `validate()` before stepping, as the tests in this
  chapter do.
- **Expecting a renamed or reformatted course to break its tapes.** The fingerprint
  ignores the name and the formatting, and nothing else.
- **Putting an ability in the view.** If a rule depends on how long an arm *looks*,
  it belongs in `Params` first.

## Summary

- The referee lives in a 2D lane with SI units; positions are the feet; time is a fixed
  tick of `DT = 1/120` s.
- `Params` holds every ability as a number, with Earth defaults and a plausibility
  test. Reach is a parameter, never a mesh.
- Courses are RON files of `Ground`, `Wall` and `LowBeam` pieces (Step 3 adds five
  more kinds); gaps are absences.
- `Course::parse_with` takes any deserializer, and validation rejects non-finite
  numbers, unusable body numbers, empty pieces, misplaced finishes, and spawns that
  float or overlap.
- `Track` compiles a course into sorted solid boxes once, and answers the two
  geometric questions everyone asks, with a 0.1 mm contact tolerance.
- The fingerprint hashes everything that can change a run and nothing that can't, so
  tapes survive renames and are rejected on other courses.

## Exercises

1. Add a `Course::gaps()` method that returns the gaps of a course as `(x0, x1)` pairs,
   computed from the ground and wall pieces, and a test on the training course
   (expected: one gap, 20.0 to 22.5).
   *Hint:* sort the top-level solids by `x0`, then walk them looking for a `x0` that is
   greater than the largest `x1` seen so far.
2. Make unknown fields in course files an error, and check that the `height: 2.0`
   example from this chapter is rejected.
   *Hint:* `#[serde(deny_unknown_fields)]` on `Course`; for the enum variants, check
   how serde applies it to struct variants of an externally tagged enum.
3. Write a course with a gap that cannot be cleared at full speed, and predict from
   `cc-cli params` how wide it must be. Then confirm with `cc-cli autopilot`.
   *Hint:* the range is about 6 m, but the body's 0.4 m width and the coyote ticks
   both work in the runner's favor.
4. Make the fingerprint independent of the order in which pieces are listed, and
   explain what you would lose.
   *Hint:* sorting changes which piece is "piece 3" in validation errors; consider
   hashing a sorted copy only.
