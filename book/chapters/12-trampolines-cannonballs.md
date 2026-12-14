# Chapter 12 · Trampolines and Cannonballs

The last two columns of the primitives table were added during the review before Step
3: a trampoline, which gives back the energy of a landing, and cannonballs, which the
original article's S key slid under. They are the two obstacles of Step 3 that move
something other than the runner. A trampoline bed throws the body up; a cannon fires
balls along the lane at times nobody chose by hand. Each raised a question the
referee hadn't faced: how does a surface do something to a body besides stopping it,
and how does a hazard move through a run without becoming part of the state a search
copies?

The answers are short. A bed is a solid whose `Surface` says "bounce", handled in the
landing phase. A cannonball is not state at all: its position at any tick is a formula
of the tick and the course's seed, computed by a counter-based random number generator
written in six lines. The chapter ends with the autopilot meeting its limit, and with
a bug the cannons found in the way it waits for the last moment.

**In this chapter you will learn:**

- how a trampoline bounce is computed: restitution, a jump on contact, a floor and a
  ceiling for the speed, and a brace that cancels it;
- why DOWN on a bed braces instead of sliding;
- how to make seeded hazards with no state, using SplitMix64 as a counter-based
  generator;
- how a hit is counted once per ball without remembering any ball;
- what a one-decision look-ahead can't do against dense fire, and how the cannons
  exposed a bug in "act at the last moment".

## Trampolines

### A bed is a surface

A trampoline is a box like the ground, solid all the way down, whose top is a bed:
`Surface::Bed { restitution }` (Chapter 10). The landing phase of a free body, phase 4
of `fly` in `crates/cc-sim/src/sim.rs`, notices which solid it landed on:

```rust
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
```

A landing counts as a landing on a bed if the bed is among the solids the feet touch
and the middle of the feet is over it. The second condition decides the case of a body
that straddles a bed and the ground beside it: the side the body's center is on wins.
After the loop, a bed counts only if its top is where the feet ended up, so a body
landing on a higher ledge next to a bed is not bounced by the bed below.

Then, in phase 5, a bed takes the place of an ordinary landing:

```rust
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
```

The new branch is the `if let Some(restitution) = bed` in front of the old code, which
is unchanged (Chapter 10 explains why that mattered).

### The bounce

```rust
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
```

Three rules make the bed:

1. **Restitution.** The body leaves at `restitution` times the speed it arrived with.
   A bed with 0.8 returns 64% of the energy of a fall, because energy goes with the
   square of the speed; a drop from 2.5 m comes back up to 1.6 m. Restitution belongs
   to the piece, not to `Params`: it describes the bed, not the body, and a course can
   have a soft bed and a hard one.
2. **A jump on contact adds `jump_speed`.** If a jump was pressed within the jump
   buffer, its speed is added to the rebound. This is how you pump a trampoline: each
   jump adds 4.2 m/s and each landing keeps 80% of the total, so the bounces grow until
   the ceiling, `bounce_max_speed` (9 m/s, a rise of 4.1 m), stops them. Without the
   ceiling, the bounces would converge to $4.2/(1 - 0.8) = 21$ m/s, a rise of 22 m.
3. **Holding DOWN braces.** The bed absorbs the landing and you stand on it, with no
   stumble however hard you landed: the table's Brace × Trampoline. A bed is soft, so
   a hard landing on it is never a stumble.

There is also a floor, `bounce_min_speed` (2 m/s). It answers the table's Run ×
Trampoline cell, "the bed is not ground: running onto it starts a low bounce". A runner
who steps onto a bed level with the ground arrives with no downward speed at all, and
0.8 × 0 is 0: without the floor the bed would be ground. With it, running onto a bed
starts a hop of 0.2 m, and each landing after that bounces at least as high. To stand
still on a bed you hold DOWN.

That leaves one more case. DOWN while running starts a slide, and a bed is "nothing firm
to slide on" (Slide × Trampoline is not applicable in the table). So the slide check
in phase 1 gained a third condition, written last so it is evaluated only when the
other two hold:

```rust
} else if pressed.has(Input::DOWN)
    && s.vx.abs() >= p.slide_min_speed
    && !track.on_bed(s.x, s.y)
{
```

`Track::on_bed` is the same "middle of the feet over a bed" test as the landing's. On
the old courses it is never reached with a bed to find, which is how the trace diff of
Chapter 10 stayed empty.

### Testing the bed

The three trampoline cells' tests, from `crates/cc-sim/tests/cells.rs`:

```rust
#[test]
fn run_onto_a_trampoline() {
    // The bed is not ground: running onto it starts a low bounce at bounce_min_speed.
    let p = Params::EARTH;
    let t = track(vec![
        ground(0.0, 10.0, 0.0),
        trampoline(10.0, 14.0, 0.0),
        ground(14.0, 60.0, 0.0),
    ]);
    let mut s = SimState::spawn(&t);
    run_until(&t, &mut s, right, |s| s.events.has(Events::BOUNCED));
    assert_eq!((s.mode, s.vy), (Mode::Airborne, p.bounce_min_speed));
    assert!((10.0..=14.0).contains(&s.x));
    // DOWN can't start a slide on the bed: it braces instead.
    let mut s = SimState::spawn(&t);
    run_until(&t, &mut s, right, |s| s.x >= 9.0);
    let e = run_until(&t, &mut s, |_| RIGHT_DOWN, |s| s.x >= 13.0);
    assert!(e.has(Events::SLID), "the slide starts on the ground");
    let mut s = SimState::spawn(&t);
    let input = |s: &SimState| {
        if s.x >= 10.5 {
            RIGHT_DOWN
        } else {
            Input::RIGHT
        }
    };
    let e = run_until(&t, &mut s, input, |s| s.x >= 13.0);
    assert!(!e.has(Events::SLID), "{e:?}");
}

/// Step off a platform 2 m above a trampoline bed and fall onto it. Returns the
/// state just before the tick that touches the bed.
fn above_the_bed(t: &Track) -> SimState {
    let mut s = SimState::spawn(t);
    run_until(t, &mut s, right, |s| s.mode == Mode::Airborne);
    let mut probe = s.clone();
    let mut before = s.clone();
    run_until(t, &mut probe, none, |s| {
        let touched = s.events.has(Events::BOUNCED | Events::LANDED);
        if !touched {
            before = s.clone();
        }
        touched
    });
    before
}

fn bed_course() -> Track {
    track_from(
        (1.0, 2.0),
        vec![
            ground(0.0, 3.0, 2.0),
            trampoline(3.0, 12.0, 0.0),
            ground(12.0, 60.0, 0.0),
        ],
    )
}

#[test]
fn bounce_on_a_trampoline() {
    // The bed returns restitution × impact speed; a jump pressed on contact adds
    // jump_speed (at most bounce_max_speed).
    let p = Params::EARTH;
    let t = bed_course();
    let before = above_the_bed(&t);
    let impact = -(before.vy - p.gravity * DT);
    for (input, extra) in [(Input::NONE, 0.0), (Input::JUMP, p.jump_speed)] {
        let mut s = before.clone();
        step(&t, &mut s, input);
        assert!(s.events.has(Events::BOUNCED), "{:?}", s.events);
        assert_eq!(s.events.has(Events::JUMPED), extra > 0.0);
        let expected = (0.8 * impact).max(p.bounce_min_speed) + extra;
        assert_eq!(s.vy, expected.min(p.bounce_max_speed));
    }
    // A jump on every contact pumps the bounce up to the cap.
    let mut s = before.clone();
    let mut fastest = 0.0f32;
    let tap = |s: &SimState| {
        let falling = s.vy < 0.0 && s.y < 0.3;
        if falling && !s.prev_input.has(Input::JUMP) {
            Input::JUMP
        } else {
            Input::NONE
        }
    };
    run_until(&t, &mut s, tap, |s| {
        fastest = fastest.max(s.vy);
        s.tick > 1000
    });
    assert_eq!(fastest, p.bounce_max_speed);
}

#[test]
fn brace_on_a_trampoline() {
    // Holding DOWN on contact absorbs the bounce: you stand on the bed.
    let t = bed_course();
    let mut s = above_the_bed(&t);
    step(&t, &mut s, Input::DOWN);
    assert!(s.events.has(Events::LANDED | Events::BRACED));
    assert!(!s.events.has(Events::HARD_LANDING), "the bed is soft");
    assert_eq!((s.mode, s.vy, s.y), (Mode::Running, 0.0, 0.0));
    let e = run_until(&t, &mut s, |_| Input::DOWN, |s| s.tick >= 300);
    assert!(!e.has(Events::BOUNCED));
    assert_eq!(s.y, 0.0);
    // Let go of DOWN and the bed bounces you again.
    step(&t, &mut s, Input::NONE);
    assert!(s.events.has(Events::BOUNCED));
}
```

`bounce_on_a_trampoline` takes the state one tick before the body touches the bed,
dropped from 2 m, and steps it twice: once with no input, once with JUMP. The expected
speeds are computed from the state with the rule's own operations
(`(0.8 * impact).max(min) + extra`, then `.min(max)`) and compared exactly. Then it
pumps: it taps JUMP on every descent and checks that the fastest bounce is exactly
`bounce_max_speed`. `brace_on_a_trampoline` holds DOWN on contact, stands on the bed
until tick 300 without a single bounce, and lets go of DOWN to be bounced again on the
next tick. `run_onto_a_trampoline` checks the low bounce, and also that DOWN pressed on the
bed starts no slide while the same press on the ground just before it does.

### The bounce course

The sample course is `assets/courses/bounce.course.ron`:

```ron
// Step 3: trampolines. Drop from a 2.5 m platform onto a bed and jump as you touch
// it: the bed returns 0.8 of the landing speed and the jump adds its own. That
// clears a 3 m wall that no jump from the ground could.
(
    name: "Bounce",
    spawn: (1.0, 2.5),
    finish_x: 45.0,
    pieces: [
        Ground(x0: 0.0, x1: 4.0, top: 2.5),
        Trampoline(x0: 4.0, x1: 14.0, top: 0.0, restitution: 0.8),
        Ground(x0: 14.0, x1: 60.0, top: 0.0),
        Wall(x0: 18.0, x1: 19.0, top: 3.0),
    ],
)
```

A 3 m wall is out of reach of any jump from the ground (apex 0.9 m), and of a ledge
grab too: from standing the hands catch a top up to 2.07 m, and after a jump just under
3 m (Chapter 10). The only way over is the bed: drop from the 2.5 m platform, land at
7 m/s, jump on contact. The autopilot does exactly that (its golden run, traced with
`--trace 100000`):

```text
  tick    t (s)       x       y      vx      vy  mode                     input          events
   182    1.517   9.196   0.000   7.000   9.000  Airborne                 RIGHT|JUMP     JUMPED|BOUNCED
   349    2.908  18.937   3.000   7.000   0.000  Running                  RIGHT|DOWN     LANDED
   447    3.725  24.654   0.000   7.000   0.000  Running                  RIGHT|DOWN     LANDED|BRACED
   796    6.633  45.012   0.000   7.000   0.000  Finished                 RIGHT          FINISHED
RunSummary { outcome: Finished, ticks: 796, final_hash: 2889723140389903909 }  (6.633 s, 4 presses)
```

The body hit the bed at about 7.0 m/s; 0.8 of that is 5.6 m/s, the jump adds 4.2, and
the sum, 9.8, is cut to 9.0: the very first bounce reaches the ceiling. The runner lands
on top of the wall 167 ticks later and drops off its back with a brace.

Look at the input column of the bounce: RIGHT|JUMP, with no DOWN, although the body had
been falling for 0.7 s; the two landings after it show RIGHT|DOWN. The autopilot's base
input braces whenever it falls, a good habit on ground and a fatal one on a bed, where
a brace stops the bounce. Its base input now leaves DOWN off when there is a bed under
the feet (`over_bed`, in the `base_input` shown in Chapter 11).

![Rising from the bed 1.8 s into the bounce course, 0.27 s after bouncing at 9 m/s: the predicted path (green) clears the 3 m wall and lands on its top.](../images/screens/ch12_bounce.png)

## Cannonballs

### Hazards without state

A cannon fires balls toward the start at a fixed speed, about once per period, at
times drawn from the course's seed. The obvious implementation stores the balls in
flight in `SimState` and spawns and moves them every tick. It has three costs. The
state a search copies grows by a list, which means an allocation per clone or a fixed
array sized for the worst case. Every ball must be hashed. And the randomness needs a
generator whose state is also in `SimState`, advanced in a fixed order.

None of that is needed, because a cannonball's flight is a formula. Ball $k$ of a cannon
leaves the muzzle at tick $f_k$ and moves at constant speed, so at tick $t$ it is at
$x_0 - v (t - f_k) \Delta t$, if it is in flight at all. All that is needed is $f_k$ as
a function of $k$ alone, with no generator to step through balls $0 \ldots k-1$ first.

That is what a **counter-based** random number generator is: a function from a counter
to a random-looking number, instead of a state that is advanced. SplitMix64 is the
smallest good one, a few multiplications and shifts (`crates/cc-sim/src/cannon.rs`):

```rust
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
```

Its usual use is as a stream generator that adds the constant `0x9e37…7c15` to its state
for each output, so its $k$-th output can already be computed directly, as
`splitmix64(seed + k · 0x9e37…7c15)`. The referee goes one step simpler and feeds it the
counter itself, `splitmix64(seed + k)`: the mixing steps scramble even consecutive
inputs. A unit test checks `splitmix64(0)` and `splitmix64(0x9e37…7c15)` against the
first two outputs of the reference stream seeded with zero. The plan had asked for "a
hand-written SplitMix64" to keep `cc-sim` free of dependencies beyond `serde` (and
`libm`, which came in for the pendulum); it turned out to need no state at all.

Each cannon gets its own seed when the track is built,
`splitmix64(course.seed ^ splitmix64(index))`, so two identical cannons on one course
fire at different times and renumbering the pieces changes the schedule (the
fingerprint changes too, so old tapes are rejected rather than replayed against
different balls). Then:

```rust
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
```

Ball $k$ fires $k$ periods in, plus a delay of up to half a period. The delay keeps
the fire irregular, so a course can't be learned as a metronome, while the minimum
spacing, half a period, keeps it fair. Every ball in flight at a tick:

```rust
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
```

Only a few values of $k$ can be in flight, because a ball lives `lifetime_ticks` and is
fired between $k$ and $k + \frac12$ periods in. The iterator computes those few, for
every cannon, with no allocation; it borrows the track, and in edition 2024 a returned
`impl Iterator` captures that borrow without a `+ '_`. Its integer arithmetic is exact, and its one float
expression is the same every time, so the balls are as deterministic as the runner.

### A hit, once

A ball is a circle, the body a box. They touch if the box's nearest point to the center
is within the radius:

```rust
impl Ball {
    /// Does the ball touch the box from (x0, y0) to (x1, y1)? The distance from the
    /// center to the nearest point of the box, squared, against the radius squared.
    pub fn touches(&self, x0: f32, x1: f32, y0: f32, y1: f32) -> bool {
        let dx = self.x - self.x.clamp(x0, x1);
        let dy = self.y - self.y.clamp(y0, y1);
        dx * dx + dy * dy <= self.radius * self.radius
    }
}
```

A ball takes several ticks to pass through a body: at a closing speed of 15 m/s it
covers the 0.9 m of overlap in about 7 ticks. A hit must count once, but there is no
list of balls to mark as "already hit". The answer is to judge each ball against the
tick before:

```rust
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
```

A ball hits on the tick it first touches the body: it touches now, at the new position
of both, and did not touch on the previous tick, at the old position of both. `step`
saves the body's box before moving it (`before`, in Chapter 10's dispatch), and
`Cannon::ball` recomputes the same ball, identified by `(cannon, k)`, one tick earlier.
The state to remember is the previous tick, and the previous tick is cheap to
recompute.

A hit pushes the body back toward the start at `knockback_speed`. On the ground it
stumbles, with the same stumble as a hard landing. In the air it just flies back. A
hanging or climbing body is knocked off, let go of with its center of mass where it
was (Chapter 11).

### Testing the balls

The three cannonball cells' tests share two helpers:

```rust
/// Every ball hit while following `input` until ball 0 is gone.
fn hits(t: &Track, mut s: SimState, input: impl FnMut(&SimState) -> Input) -> u32 {
    let c = &t.cannons[0];
    let gone = c.fire_tick(0) + c.lifetime_ticks;
    let mut count = 0;
    run_until(t, &mut s, input, |s| {
        count += u32::from(s.events.has(Events::HIT));
        s.tick >= gone
    });
    count
}

/// Distance from the body's front to the nearest ball's front, m.
fn ball_gap(t: &Track, s: &SimState) -> f32 {
    balls(t, s.tick)
        .map(|b| b.x - b.radius - (s.x + HALF))
        .filter(|&gap| gap > -1.0)
        .fold(f32::INFINITY, f32::min)
}

#[test]
fn run_into_a_cannonball() {
    // A ball that hits the body knocks it back at knockback_speed into a stumble;
    // each ball hits once.
    let p = Params::EARTH;
    let t = track_from((3.0, 0.0), vec![ground(0.0, 60.0, 0.0), cannon(0.3, 0.25)]);
    let mut s = SimState::spawn(&t);
    run_until(&t, &mut s, none, |s| s.events.has(Events::HIT));
    assert!(matches!(s.mode, Mode::Stumbling { .. }));
    assert_eq!(s.vx, -p.knockback_speed);
    assert_eq!(hits(&t, SimState::spawn(&t), none), 1);
}

#[test]
fn jump_over_a_cannonball() {
    // Jump over a ball fired low enough that its top is below the apex.
    let apex = Params::EARTH.jump_apex();
    for (y, radius, clears) in [(0.3, 0.25, true), (1.2, 0.25, false)] {
        assert_eq!(y + radius < apex, clears);
        let t = track_from((3.0, 0.0), vec![ground(0.0, 60.0, 0.0), cannon(y, radius)]);
        let jump = |s: &SimState| {
            if ball_gap(&t, s) < 2.0 {
                Input::JUMP
            } else {
                Input::NONE
            }
        };
        let got = hits(&t, SimState::spawn(&t), jump);
        assert_eq!(got == 0, clears, "ball at {y} m: {got} hits");
    }
}

#[test]
fn slide_under_a_cannonball() {
    // Slide under a ball fired above slide_height.
    let p = Params::EARTH;
    for (y, radius, clears) in [(1.25, 0.2, true), (0.3, 0.25, false)] {
        assert_eq!(y - radius > p.slide_height, clears);
        let t = track(vec![ground(0.0, 60.0, 0.0), cannon(y, radius)]);
        // Wait for the ball, run toward it, slide when it is close.
        let input = |s: &SimState| {
            let gap = ball_gap(&t, s);
            if gap > 12.0 {
                Input::NONE
            } else if gap < 4.0 {
                RIGHT_DOWN
            } else {
                Input::RIGHT
            }
        };
        let got = hits(&t, SimState::spawn(&t), input);
        assert_eq!(got == 0, clears, "ball at {y} m: {got} hits");
    }
    // Standing, the high ball hits.
    let t = track(vec![ground(0.0, 60.0, 0.0), cannon(1.25, 0.2)]);
    assert_eq!(hits(&t, SimState::spawn(&t), none), 1);
}
```

The tests don't need to know when balls are fired. They watch the balls through the
same public function the game uses and react to them, as a player does: `ball_gap` is
the distance from the body's front to the nearest ball's front, and the jump test jumps
when it is under 2 m. A low ball (center 0.3 m, radius 0.25 m, top 0.55 m, below the
0.9 m apex) is jumped cleanly; a high one (top 1.45 m) hits the jumper anyway. The
slide test waits for the ball, runs at it and slides when it is 4 m away: a high ball
(bottom 1.05 m, above the 0.8 m slide height) passes over, and a low one hits the
slider. `hits` counts the `HIT` events until the first ball is gone; standing still,
it is exactly 1.

### The cannons course

The sample course is `assets/courses/cannons.course.ron`:

```ron
// Step 3: cannonballs. Two cannons beside the lane fire toward the start. The first
// fires low balls (jump them), the second high ones (slide under them), a few
// seconds apart. When each ball leaves the muzzle comes from the course's seed: the
// same seed, the same balls.
(
    name: "Cannons",
    seed: 7,
    spawn: (1.0, 0.0),
    finish_x: 75.0,
    pieces: [
        Ground(x0: 0.0, x1: 90.0, top: 0.0),
        Cannon(x: 40.0, y: 0.3, radius: 0.25, speed: 8.0, every_ticks: 360, range: 32.0),
        Cannon(x: 85.0, y: 1.25, radius: 0.2, speed: 8.0, every_ticks: 600, range: 32.0),
    ],
)
```

The first version fired a ball every 150 ticks (1.25 s) from each cannon, and the
autopilot was hit 24 times. That is the limit of a one-decision look-ahead, not a bug.
The runner closes on the balls at 15 m/s, so with a ball every 1.25 s it meets two of
them in any 9 m of running. A rollout that jumps the first ball runs into the second,
and so does one that slides under it. Every decision fails, so the policy takes none
and runs into both. Two decisions, jump then slide, would clear it; that is what the
solver of Step 5 is for. The sample course's cannons fire about every 3 and every 5
seconds instead (periods of 360 and 600 ticks), and with its seed each look-ahead meets
one ball at a time. Its run:

```text
  tick    t (s)       x       y      vx      vy  mode                     input          events
   400    3.333  21.912   0.034   7.000   4.118  Airborne                 RIGHT|JUMP     JUMPED
   501    4.175  27.804   0.000   7.000   0.000  Running                  RIGHT|DOWN     LANDED
   596    4.967  33.346   0.034   7.000   4.118  Airborne                 RIGHT|JUMP     JUMPED
   697    5.808  39.237   0.000   7.000   0.000  Running                  RIGHT|DOWN     LANDED
  1128    9.400  64.380   0.000   7.000   0.000  Sliding { ticks_left: 72 } RIGHT|DOWN     SLID
  1320   11.000  75.017   0.000   7.000   0.000  Finished                 RIGHT          FINISHED
RunSummary { outcome: Finished, ticks: 1320, final_hash: 4358376969038546243 }  (11.000 s, 6 presses)
```

The first cannon fires its balls 0 and 1 at ticks 168 and 536, and the runner jumps them
at ticks 400 and 596, over x = 23 and 35. The second cannon's ball 1, fired at tick 824,
reaches the runner at x = 64.4, and the slide starts on the last tick before it would
touch.

![Sliding under a high cannonball at x = 64.7: the ball passes over the runner, who lies back under the ball's bottom at 1.05 m; the white hitbox is 0.8 m tall.](../images/screens/ch12_slide_under.png)

### The bug the cannons found

That last-tick slide is not how the first runs went. The version of the course just
before the final one, with the same cannons and periods, was hit once, by a high ball
that a slide should have avoided, and the autopilot didn't slide at all. Printing every
candidate it considered near the hit gave this, among a few hundred lines:

```text
worth 1066 RIGHT|DOWN: ok true reach 70.41 base 64.32
...
worth 1127 RIGHT|DOWN: ok true reach 73.97 base 64.32
worth 1128 RIGHT|DOWN: ok true reach 74.07 base 64.32
```

The slide worked from tick 1066 to the end, and the autopilot never took it. "Act at
the last moment" (Chapter 6) waits while the same decision still works one tick later.
It checks that by stepping the base input once to get `later`, and running the
decision's rollout from there. At tick 1127, stepping the base input *was the hit*:
`later` was a stumbling body at tick 1128. The rollout from a body that has already
been hit sees no hit in its own steps, so it said the slide still worked, and the
policy waited, through the hit. The rule had always assumed that waiting one tick can't
itself be the failure. With walls and gaps that was true, because they come at you no
faster than you run; a cannonball is the first obstacle that comes at you.

The fix is one condition in the wait (`crates/cc-cli/src/autopilot.rs`):

```rust
// Act at the last moment: if the same decision still works one tick
// later, wait. Without this, the policy presses as early as possible
// and, for example, slides toward a gap only because slowing down
// postpones the fall past the look-ahead.
let mut later = s.clone();
step(track, &mut later, base);
steps += 1;
// Waiting must not itself fail: a hit (or a wall) on the tick waited
// for is not undone by acting after it.
let can_wait = s.vx.abs() >= MIN_WAIT_SPEED
    && !later.mode.is_final()
    && !later.events.has(Events::BLOCKED | Events::HIT)
    && choice.input(base_input(track, &later), &later).is_some_and(
        |c| worth_it(track, &later, c, &base_run, &mut steps),
    );
if !can_wait {
    chosen = candidate;
}
```

`can_wait` holds only if the runner is moving (below `MIN_WAIT_SPEED` the policy never
waits), the tick waited for doesn't end the run, that tick has no `BLOCKED` or `HIT`
(the new condition), and the same choice, taken one tick later from the base input of
that tick, is still worth it. If any of these fails, the policy acts now. The old
courses make exactly the same decisions with the new condition, so their tapes didn't
change, and the cannons course, unchanged, now runs clean.

## The balls on screen

The game draws the referee's balls. It doesn't simulate them. A pool of 32 hidden
spheres is placed every frame from `cc_sim::balls` at the current tick, moved back by
the part of a tick the fixed clock hasn't simulated yet, the same interpolation as the
runner's:

```rust
/// Cannonballs, where the referee puts them: `cc_sim::balls` at the current tick, moved
/// back by the part of a tick not yet simulated.
fn place_balls(
    run: Res<Run>,
    active: Res<ActiveCourse>,
    fixed: Res<Time<Fixed>>,
    mut pool: Query<(&BallView, &mut Transform, &mut Visibility)>,
) {
    let track = &active.track;
    let behind = 1.0 - fixed.overstep_fraction();
    let in_flight: Vec<Ball> = balls(track, run.current.tick).take(BALL_POOL).collect();
    for (view, mut transform, mut visibility) in &mut pool {
        match in_flight.get(view.0) {
            Some(ball) => {
                let speed = track.cannons[ball.cannon].speed;
                let x = ball.x + speed * DT * behind;
                transform.translation = Vec3::new(x, ball.y, 0.0);
                transform.scale = Vec3::splat(ball.radius);
                *visibility = Visibility::Inherited;
            }
            None => *visibility = Visibility::Hidden,
        }
    }
}
```

The cannons themselves stand beside the lane, pointing at the start, so the runner
doesn't run through them; the balls fly in the lane. Because the view calls the same
function the referee calls, a ball on screen can't disagree with a ball in a hit.

![Jumping the first cannon's first ball at x = 22.9, 0.14 s after take-off: the ball, its top at 0.55 m, is about to pass under the runner's feet. The cannon itself is 17 m ahead, beside the lane.](../images/screens/ch12_jump_ball.png)

## Step 3 in numbers

At the end of Step 3:

- the primitives table has **35 implemented cells**, 0 planned, 28 not applicable, and
  `crates/cc-sim/tests/cells.rs` has one test for each implemented cell;
- **eight courses** have golden tapes, and `cc-cli golden` replays them all. Today it
  prints this (Chapter 17's `broken` course has no golden file, because it can't be
  finished):

  ```text
  bars: ok (Finished in 13.425 s, hash 8d53f82fcad1eb1b)
  bounce: ok (Finished in 6.633 s, hash 281a5be2c22a9e25)
  broken: no golden file
  cannons: ok (Finished in 11.000 s, hash 3c7c10c2fcc94543)
  flat: ok (Finished in 4.492 s, hash 9006ce3c613b91f3)
  gaps: ok (Finished in 9.925 s, hash 8090792e3ed3bbdc)
  rope: ok (Finished in 8.617 s, hash db6d46626ccd3e34)
  training: ok (Finished in 11.717 s, hash 049e14e27c3256b3)
  warped: ok (Finished in 12.425 s, hash 8925cd3e8b5965a7)
  ```

  At the end of Step 3, bars finished in 12.850 s, rope in 8.633 s and warped in
  12.725 s. After Step 10 those three courses came down by 0.3 m with the arm's reach
  (Chapter 20), and the swing was shortened with the arm (Chapter 11), which changed
  their runs and their hashes;
- the game's wiring test replays all eight through Bevy's fixed clock at three frame
  rates and through the live input path, and gets the referee's results;
- `SimState` is **48 bytes**, up from 32;
- the referee still runs about **60 million steps per second** on one core, on
  courses with pendulums nearly as fast as on courses without (at the end of Step 3,
  both measured 58 M; this is a run today):

  ```text
  2000 replays, 2812000 steps in 0.039 s: 72.0 M steps/s on one core (check 1303296a49455670)
  2000 replays, 3222000 steps in 0.050 s: 64.2 M steps/s on one core (check 2002f56087fcc2f0)
  ```

  (`cc-cli bench training` and `bench bars`, release build; repeated runs vary by
  about 10%. The sines are a small part of a tick, and most ticks of any run are a body
  running on the ground.)

## How it was built

The trampoline was the quickest column of the step. Its rules had been written into
the table at the review before Step 3, and the only thing found while building it was
the floor speed, without which Run × Trampoline's "low bounce" was a bounce of zero. Its
three tests passed on their first run.

The cannons were designed around the "no state" idea from the start. The plan named
SplitMix64; the decision to use it as a function of the ball's number rather than as a
stream came from asking what a ball's position depends on. Their tests passed on the
first run too, and the work was in the sample course and in the autopilot, in four
versions:

1. A ball every 150 ticks from each cannon: hit 24 times, two balls per look-ahead.
2. Periods of 360 ticks: hit once, near the high cannon's muzzle at x = 78, where a
   fresh ball can be fired into a look-ahead that already holds one. The cannon moved
   back to x = 85.
3. Hit once more, after a slide: the random delays had fired two high balls close
   together, two in one look-ahead again. The high cannon's period went to 600 ticks.
4. Hit once, with no slide at all, though a slide was clearly possible. Tracing the
   candidates found the wait bug, and with the fix this version is the final course.

## Common pitfalls

- **Holding DOWN while falling onto a bed.** You stop dead. Leave DOWN alone to bounce,
  and press JUMP just before contact to bounce higher.
- **Expecting a bed to be ground.** Running onto one bounces you; standing still on one
  takes DOWN held.
- **Storing hazards in the state.** If a hazard's motion doesn't depend on the runner,
  compute it from the tick. The state stays small and the replay stays a function of
  the inputs.
- **A stream generator in a referee.** If you do need random numbers that depend on the
  run, put the generator's state in `SimState` and advance it in a fixed place. A
  counter-based generator avoids the question when the numbers don't depend on the run.
- **Course design by intuition.** Two balls inside the look-ahead defeat the autopilot,
  not the player. The autopilot's limits are not the game's; Step 5's solver will judge
  what is possible.

## Summary

- A trampoline is a solid whose surface bounces. The rebound is restitution × impact
  speed, at least `bounce_min_speed`, plus `jump_speed` for a jump on contact, at most
  `bounce_max_speed`. DOWN braces, and on a bed DOWN never slides.
- A cannonball's position is a formula of the tick and the course's seed. SplitMix64
  used as a counter-based generator gives each ball's firing tick directly, so no ball
  is ever stored.
- A ball hits once: on the first tick it touches the body, judged against the tick
  before, recomputed.
- A hit knocks the body back, into a stumble on the ground or off its hold.
- The greedy autopilot can't dodge two balls in one look-ahead; the solver of Step 5
  will. Cannons exposed a bug in its last-moment rule: waiting must not itself be the
  failure.
- Step 3 ends with 35 implemented cells, eight golden courses, a 48-byte state and the
  same speed as before.

## Exercises

1. Give the trampoline a "dead spot": a bed that bounces only within 1 m of its center
   and is ground elsewhere. Where does the rule go, and which table cell's wording
   changes?
   *Hint:* the bed check in phase 4 already compares the feet's middle with the bed's
   extent.
2. Add a cannon that fires toward the finish, from behind the runner. What changes in
   `Cannon::ball`, and how would you mark the direction in the course file?
   *Hint:* the speed's sign; a negative `speed` is rejected by `Piece::check` now, so
   decide whether to allow it or add a field.
3. Make a cannon whose balls fall under gravity, in an arc. Is the position still a
   formula of the tick? Does `touches` still work?
   *Hint:* $y = y_0 + v_y a - \frac12 g a^2$ with $a$ the age; compute it with the same
   operations the simulator uses for a body, or the arc of the view and the referee
   could differ.
4. Run the autopilot on a copy of the cannons course with `every_ticks: 150` for both
   cannons, count the hits, and write down the two-decision plan that avoids them for
   the first pair of balls it meets.
   *Hint:* `cc-cli run cannons-copy tape.ron --trace 100000` lists every `HIT`; the plan
   is one jump and one slide, and the solver of Chapter 14 will search for such plans.
