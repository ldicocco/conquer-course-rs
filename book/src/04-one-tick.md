# One Tick

Everything the referee knows about a run is one small struct, and everything it does is
one function that advances that struct by 1/120 of a second. The game calls the
function from Bevy's fixed schedule, the autopilot calls it millions of times to look
ahead, the tests call it in loops, and the server will call it to replay submitted
runs. None of them can tell the others apart, which is the point.

This chapter reads that function, `step` in `crates/cc-sim/src/sim.rs`, from top to
bottom as Step 1 wrote it: about two hundred lines. (Step 3 moved its five phases,
unchanged, into a private function `fly` and added a path for bodies that hang from
their hands; Chapter 10 shows the split.) Those lines hold the whole of Step 1's game:
running, jumping with the two forgiveness rules every platform game needs, sliding
under beams, crawling when a slide ends in the wrong place, and landing well or badly.
On the way you will see why the order inside a tick is fixed and written down, why
velocity is updated before position, and why the simulator wants to be told which
buttons are *held* and works out the presses itself.

**In this chapter you will learn:**

- what a run's state is made of: `SimState`, `Mode`, `Events` and `Input`;
- the fixed order inside a tick, and why changing it changes every recorded run;
- semi-implicit Euler integration, and what it means for a jump;
- axis-separated collision against boxes, with a tolerance that keeps touching apart
  from overlapping;
- how running, jumping, coyote time, the jump buffer, sliding, crawling, bracing and
  stumbling are written as a small state machine;
- why inputs arrive as held buttons, and how opposite directions held together cancel.

## The state of a run

Here is the whole state:

```rust
{{#include ../../crates/cc-sim/src/sim.rs:state}}
```

In Step 1 it had twelve fields and took 32 bytes (`std::mem::size_of::<SimState>()`),
with no heap allocation. Step 3 added `grab_buffer` and larger modes, for 48 bytes
(Chapter 10). That size is a design constraint, not an accident: the autopilot in
Chapter 6 clones this struct for every candidate it considers, and the solver of Step 5
will clone it at every branch of its search. A state that owned a `Vec` would make every
clone an allocation.

The fields fall into four groups:

- **Kinematics**: `x`, `y` (the feet), `vx`, `vy`, and `facing`, which remembers the
  last direction held so a slide started from standstill knows which way to go.
- **Mode**: the discrete state of the body, below.
- **Memory of the input**: `prev_input`, the buttons held during the previous tick,
  from which presses are derived; and three small timers and flags that implement the
  forgiveness rules (`coyote`, `jump_buffer`) and the landing rule (`bracing`). Step 3
  added a fourth, `grab_buffer`, the jump buffer's twin for the hands.
- **Output**: `tick`, the number of ticks stepped so far, and `events`, what happened
  during the last tick.

A run starts at the course's spawn, standing, facing the finish:

```rust
{{#include ../../crates/cc-sim/src/sim.rs:spawn}}
```

`coyote` starts full, as it would be after a landing. Every tick on the ground refills
it anyway, so this matters only when the very first tick leaves the ground: a spawn on
the lip of an edge gets the same grace as any other run-off.

### Modes

The body is always in exactly one mode:

```rust
{{#include ../../crates/cc-sim/src/sim.rs:mode}}
```

The last three, `WallRun`, `Hanging` and `Ledge`, came with Step 3 (Chapters 10 and
11); this chapter is about the first six. Two modes carry a counter, which makes the
state machine's timing part of the mode itself: you can't be sliding without knowing
for how much longer. Two modes are final. Once a run has fallen or finished, `step`
returns immediately, and the run never moves again. Helpers name the groupings the rest
of the code needs (`is_attached` came with Step 3):

```rust
{{#include ../../crates/cc-sim/src/sim.rs:mode_impl}}
```

Only one mode has a different body: sliding makes the box 0.8 m tall instead of 1.7 m.

```rust
{{#include ../../crates/cc-sim/src/sim.rs:height}}
```

### Events

`events` is a bitmask of what happened during the last tick:

```rust
{{#include ../../crates/cc-sim/src/sim.rs:events}}
```

```rust
{{#include ../../crates/cc-sim/src/sim.rs:event_flags}}
```

Step 3 added six more flags, from `WALL_RUN` to `HIT` (Chapter 10). `Events::has` is
true if *any* of the given flags is set, so `e.has(Events::BLOCKED | Events::HIT)` asks
for either one, and `is_empty` says that nothing happened. In Step 1 the simulator never
used its own events to make decisions, and Step 3 made only one exception, inside a
single tick: a body that let go of a hold this tick can't grab again until the next.
Events exist for everyone downstream: the HUD prints "land, braced" (Chapter 9), the
debug view's prediction marks the ticks where a landing happens, the autopilot treats
`BLOCKED` (and, since Step 3, `HIT`) as failure, tests assert on them, and lessons read
them. (The rigged runner of Chapter 20 doesn't read them: its animation is a function of
the state.) Because `events` is cleared at the start of every step, it describes exactly
one tick. A consumer that runs less often than the simulator, like a game frame that
covers two or three ticks, must collect them as they happen; Chapter 7 shows how the
game does that.

### Input

The input of one tick is a bitmask of buttons, in `crates/cc-sim/src/input.rs`:

```rust
{{#include ../../crates/cc-sim/src/input.rs:input_struct}}
```

```rust
{{#include ../../crates/cc-sim/src/input.rs:buttons}}
```

The game maps keys to buttons (Chapter 7); the simulator never sees a key code. The
two hand buttons were defined in Step 1, although nothing used them until Step 3, so
the tapes recorded then kept their meaning when monkey bars arrived.

Three small operations do all the work:

```rust
{{#include ../../crates/cc-sim/src/input.rs:has_with}}
```

```rust
{{#include ../../crates/cc-sim/src/input.rs:pressed_since}}
```

```rust
{{#include ../../crates/cc-sim/src/input.rs:direction}}
```

`has` asks whether *all* the given buttons are held, and is false for the empty mask, so
a test of `NONE` never passes by accident. `pressed_since` keeps the buttons held now
that were not held before. `Input` also implements `BitOr` and `BitOrAssign`, so code
writes `Input::RIGHT | Input::JUMP`; `with` is the same operation for `const` items,
where trait operators can't be called. `BitXor` toggles buttons (`held ^ Input::JUMP`),
which the Labs use to flip one press and see what changes (Chapter 19).

**Held in, presses out.** The input of a tick is what is *held*, never what was
*pressed*. A press is derived inside `step` by comparing with `prev_input`. This has two
large consequences. First, a recording of a run needs to store only held masks: replay
them, and the presses happen again on the same ticks, by construction. Second, the
game never needs to ask Bevy whether a key was "just pressed" inside a fixed step. A
fixed step can run zero, one or several times per frame, and a "just pressed" flag is
per frame, so reading it in a fixed step either misses a press or counts it twice.
Chapter 7 returns to this; here it is enough that the referee has no such problem.

**Opposite directions cancel.** Holding LEFT and RIGHT together gives direction 0.
This is the "neutral" resolution of SOCD (simultaneous opposing cardinal directions),
the rule fighting games adopted when keyboards and leverless controllers made
pressing both directions at once physically possible. The original article mentions
SOCD in its appendix. Here the reason is simple: neither key should win just because
of the order the keyboard reported them in.

The input test checks presses, the direction and the debug format:

```rust
{{#include ../../crates/cc-sim/src/input.rs:input_test}}
```

## The order inside a tick

For a body that isn't holding on with its hands, `step` does five things, always in
the same order (since Step 3 they are in `fly`, which `step` calls for such a body):

![Inside one tick of a free body: presses are derived from the held mask; velocity, gravity, horizontal movement, vertical movement and mode changes follow in a fixed order; then grabs, cannonballs, the kill plane and the finish line are checked.](../images/ch04-tick.svg)

The order is part of the rules. Moving along x before y means that a body hitting a
corner diagonally is stopped by the wall before it is lifted by the floor; the
opposite order would let it hop onto ledges it shouldn't reach. Updating velocity
before gravity means a jump's take-off speed is reduced by one tick of gravity before
the first move. Each choice is defensible on its own; what is not negotiable is that
it never changes silently, because every golden tape (Chapter 5) depends on it. The
doc comment on `step` states the order, and the five phases are numbered in the code
so that they can be found and discussed.

Here is the head of the function:

```rust
{{#include ../../crates/cc-sim/src/sim.rs:step_head}}
```

Final modes return right after `events` is cleared, before anything else is touched,
including `tick`. A finished run keeps the position, tick and mode it had when it
crossed the line, however many more times something calls `step` on it. (Its hash,
which includes the events, changes once, on the first such call; `replay` stops when a
run ends, so it never makes that call.)

`pressed` holds the buttons that went down this tick. `dir` is -1, 0 or +1, and `facing`
follows it whenever a direction is held. A JUMP press doesn't jump directly: it loads
the **jump buffer**, which the mode logic consumes. That indirection is what makes the
buffer rule, below, a one-liner. The loop over `Hand::BOTH` does the same for Q and E;
it came with Step 3's grabs (Chapter 10).

## Phase 1: velocity by mode

The first phase is a `match` on the mode. It is the state machine: each arm decides
how the velocity changes and which mode comes next. Step 3 added the `WallRun` arm,
the arm for modes that never reach this path, and the `on_bed` condition that keeps a
slide off a trampoline (Chapters 10 and 12).

```rust
{{#include ../../crates/cc-sim/src/sim.rs:step_velocity}}
```

All speed changes go through one helper, which moves a value toward a target by at
most `rate * DT` and never overshoots:

```rust
{{#include ../../crates/cc-sim/src/sim.rs:approach}}
```

`approach` makes acceleration a rate in m/s², independent of the tick rate, and makes
top speed exact: at 10 m/s² from rest the runner reaches exactly 7.0 m/s after 84
ticks (0.7 s), not 6.9999 or 7.0001. The unit test `reaches_top_speed` checks both
the 83rd and the 84th tick, and a trace of every tick (Chapter 6) shows `vx` going from
`6.917` on tick 83 to `7.000` on tick 84 and staying there.

### Running

On the ground, the runner accelerates toward `dir * run_speed`. If no direction is held,
the target is zero and the rate is the stronger `ground_decel` (14 m/s²), so letting go
stops the runner in half a second from full speed. Then two possible transitions, in
priority order:

1. **A buffered jump** turns into a jump. The `jump` function sets the vertical speed
   and the mode:

   ```rust
   {{#include ../../crates/cc-sim/src/sim.rs:jump_fn}}
   ```

2. **A DOWN press** at a speed of at least 3 m/s starts a slide. A DOWN press while
   standing still does nothing: a slide is a running move.

### In the air

In the air the runner has some control (`air_accel`, 4 m/s², less than half the ground
rate) but only while a direction is held. Letting go in the air keeps the horizontal
speed, as a real body would: nothing pushes against the air.

The `coyote` counter is the first forgiveness rule. Every tick on the ground resets
it to `coyote_ticks` (eight ticks, 67 ms). Running off an edge turns the mode to
`Airborne` without a jump, and for those eight ticks a jump press still works. The
name comes from cartoons, where a coyote runs off a cliff and falls only once he
notices. Without it, a press a few milliseconds after the edge, which every player makes
sooner or later, would be a fall, and the player would rightly feel cheated, because
they *saw* themselves still on the edge at the frame they pressed.

The jump itself sets `coyote` to zero, so coyote time can't be used for a second jump in
the air.

### The jump buffer

The second forgiveness rule is in the head of `step` and the `Running` arm together. A
press loads `jump_buffer` with eight ticks; at the end of phase 1, the buffer counts
down by one. Whenever the runner is on the ground with a non-zero buffer, it jumps. So a
press made in the air shortly before landing makes the runner jump on the first tick
after the landing, instead of being lost. The press tick itself counts as the first of
the eight, so the first tick on the ground must come less than eight ticks after the
press: a press seven ticks before it jumps, a press eight ticks before it doesn't. The
cell test `jump_on_ground` (Chapter 2) checks exactly that boundary. Players press early
before landings all the time; this rule makes that habit work.

Both rules are tested together:

```rust
{{#include ../../crates/cc-sim/src/sim.rs:test_buffer_coyote}}
```

This test failed the first time it ran, and the failure was in the test, not in the
simulator. Its first version waited for the landing like this:

```rust,ignore
step(&t, &mut s, Input::JUMP);
while s.y > 0.02 || s.vy > 0.0 {
    step(&t, &mut s, Input::NONE);
}
step(&t, &mut s, Input::JUMP);
let e = run_for(&t, &mut s, Input::NONE, 6);
assert!(e.has(Events::LANDED) && e.has(Events::JUMPED), "{e:?}");
```

The assertion printed `-`: no events at all. The loop was meant to stop just before
the landing, at 2 cm above the ground. But near the end of a jump the body falls about
3.5 cm per tick, so it went from above 2 cm straight to the ground, and the loop
stopped *after* the landing. The "early" press then happened on the ground and jumped
immediately, in a step whose events the test wasn't collecting, and the six ticks that
followed were all in the air. The fix waits until the body is 15 cm above the ground
while falling, about four ticks before landing, and asserts that the press really
happened in the air. When a test of a timing rule fails, check first that the test
pressed at the time it thinks it did.

### Sliding and crawling

A slide lasts `slide_ticks` (72 ticks, 0.6 s), with a gentle deceleration of 2.5 m/s².
Its speed can't drop below `crawl_speed` (1.5 m/s), and it keeps its direction: there is
no steering in a slide, and no jumping out of one.

The interesting part is how it ends. When the counter reaches zero, the runner stands
up only if a standing body fits at its position (`track.overlaps` with the full body
height). If a beam is overhead, the mode stays `Sliding` with zero ticks left, and the
runner keeps moving at crawl speed until there is room to stand. The HUD calls this
state "crawling".

Why not simply stop? Because the alternative is a trap. A slide that ends under a
long beam would leave the runner standing *inside* the beam, which is not a legal
state, or stuck under it with nothing to do. Crawling out is what a person would do,
it can never produce an overlap, and it costs time, which is the right penalty for a
slide started too early. The test uses a 10 m beam, far longer than any slide, and
checks that the runner crawls out:

```rust
{{#include ../../crates/cc-sim/src/sim.rs:test_slide}}
```

This trace shows the start of the slide on the training course, one line per tick:

```text
   671    5.592  37.721   0.000   7.000   0.000  Running                  RIGHT          -
   672    5.600  37.779   0.000   7.000   0.000  Running                  RIGHT          -
   673    5.608  37.837   0.000   7.000   0.000  Sliding { ticks_left: 72 } RIGHT|DOWN     SLID
   674    5.617  37.896   0.000   6.979   0.000  Sliding { ticks_left: 71 } RIGHT          -
   675    5.625  37.954   0.000   6.958   0.000  Sliding { ticks_left: 70 } RIGHT          -
   676    5.633  38.011   0.000   6.937   0.000  Sliding { ticks_left: 69 } RIGHT          -
```

The speed drops by $2.5 \times \frac{1}{120} \approx 0.021$ m/s per tick. DOWN was
held for one tick only: the slide doesn't need it held.

### Stumbling and bracing

`Stumbling` is the only mode without control: the runner slows down at the ground rate
for 48 ticks (0.4 s) and then runs again. It is entered from a hard landing, in phase 5
(and, since Step 3, from a cannonball hit). The `bracing` flag is set at the end of
phase 1, from this tick's input: DOWN held while in the air.

## Phase 2: gravity

```rust
{{#include ../../crates/cc-sim/src/sim.rs:step_gravity}}
```

One line, applied in every mode, including on the ground. A grounded body gains a tiny
downward speed every tick (0.08 m/s), moves down by less than a millimeter in phase 4,
and is put back on the surface by the collision. That looks wasteful but buys
something valuable: there is no separate "is there still ground under me?" check. If
the ground is gone, nothing puts the body back, and phase 5 sees a grounded mode that
didn't land. Running off an edge is detected by the same code that detects landing.

### Semi-implicit Euler

Velocity changes in phases 1 and 2; position changes in phases 3 and 4, using the
*new* velocity. This is **semi-implicit** (or symplectic) Euler:

$$v_{n+1} = v_n + a\,\Delta t, \qquad x_{n+1} = x_n + v_{n+1}\,\Delta t$$

Plain (explicit) Euler would use the old velocity for the position. The difference
looks cosmetic, but it matters: explicit Euler adds energy to oscillating systems, so a
pendulum integrated with it swings higher and higher, while semi-implicit Euler keeps
the energy bounded. The rope of Step 3 is a pendulum. For a jump under constant gravity
both methods are off by a small, predictable amount, which Chapter 5 computes exactly
and turns into a test. *Bevy Beyond Games*, Volume 1, Chapter 9 discusses integrating a
model in a fixed step in more general terms.

## Phase 3: moving along x

```rust
{{#include ../../crates/cc-sim/src/sim.rs:step_move_x}}
```

Collision is resolved one axis at a time against the track's boxes, x first. The
`front` variable and the `wall_run` branch are Step 3's warped wall (Chapter 10); for
every other face the code is Step 1's.

The vertical extent used for the horizontal test is the body's box shrunk by `EPS`, the
0.1 mm tolerance from Chapter 3. A box is relevant only if it overlaps that extent:
the ground the runner stands on (top exactly at the feet) is excluded by the shrink,
so it never blocks running, while a wall face or a beam at head height does.

For a body moving right, a box blocks it only if the body was entirely to the left of
the box's left face before the move (`s.x + half <= b.x0 + EPS`) and would be past it
after the move. Then the new position is clamped flush against the face. Three details
make this robust:

- **Starting outside is required.** If, through some earlier bug, the body were
  already overlapping a box, this test would not snap it out sideways by surprise. It
  would simply not be blocked by that box. Validation (Chapter 3) and the crawl rule
  make that state unreachable, but the collision code doesn't rely on it.
- **`min` over all boxes.** If two boxes are in the way, the nearest face wins,
  whatever order the boxes are listed in.
- **Flush stays flush.** After a clamp, `s.x + half` equals `b.x0` (up to rounding). On
  the next tick the "was outside" test still passes, thanks to `+ EPS`, and the body is
  clamped again. A runner pushing against a wall stays exactly against it, with
  `vx = 0` and a `BLOCKED` event every tick.

The test is swept: it compares where the body was before the move with where it would
be after, never the end position alone. So a body can't tunnel through a wall, however
thin the wall and however fast the body: a move that would end beyond the far face
still started in front of the near one, and stops there. (In Step 1 a body moved at
most 7 m/s × 1/120 s ≈ 6 cm along x per tick anyway.) Cannonballs, the fast obstacles of
Step 3, are judged separately, after the free path (Chapter 12).

## Phase 4: moving along y

```rust
{{#include ../../crates/cc-sim/src/sim.rs:step_move_y}}
```

The `bed` variable is Step 3's: it remembers a trampoline under the middle of the feet
(Chapter 12). The vertical pass uses the body's *new* x, shrunk by `EPS`. Moving down, a
box lands the body if its feet were at or above the box's top and would go below it.
Moving up, a box bumps the head if the head was at or below the box's underside and
would go above it. Landing is resolved with `max` (the highest top wins), bumping with
`min`.

`impact` records the downward speed *before* the landing zeroes it. Phase 5 needs it to
decide whether the landing was hard.

A head bump sets `vy` to zero and the body starts falling on the next tick. It needs a
beam high enough to run under: on the training course the beam's underside is at 1.0 m,
so a standing runner is stopped by its face (phase 3) long before it could be under it,
and a sliding runner can't jump. Under a beam at 2.0 m, a running jump would be cut off
when the head reaches 2.0 m, that is, when the feet are 0.3 m off the ground
(Exercise 4).

## Phase 5: mode changes

```rust
{{#include ../../crates/cc-sim/src/sim.rs:step_modes}}
```

The bounce at the top and the wall-run rule at the bottom are Step 3's (Chapters 10
and 12). Otherwise, if the body landed this tick:

- From the air, it lands. The landing is **hard** if `impact` exceeds 6.5 m/s, which
  corresponds to a free fall of about 2.15 m. A hard landing while bracing is fine
  (`BRACED`); a hard landing without a brace becomes a stumble, and the horizontal
  speed drops to 40%.
- In every grounded mode, a landing refreshes the coyote counter if the runner is
  running.

If it did *not* land and was in a grounded mode, the ground has ended: the mode becomes
`Airborne`. Only running keeps its coyote ticks; sliding or stumbling off an edge does
not grant a late jump.

Finally the run can end. In Step 1 this check closed phase 5; since Step 3 it closes
`step` itself, after grabs and cannonballs, so that it applies to every body:

```rust
{{#include ../../crates/cc-sim/src/sim.rs:step_end}}
```

Falling below the kill plane is checked first, so a body that crosses the finish line
while falling into a pit has fallen, not finished. Crossing `finish_x` finishes the
run, wherever the body is vertically.

The test for the landing rule runs the same drop twice, once holding DOWN in the air and
once not:

```rust
{{#include ../../crates/cc-sim/src/sim.rs:test_brace}}
```

On the training course, the 3.1 m drop near the end is where this matters. With the
brace, the autopilot's run lands like this:

```text
  1160    9.667  65.684  -2.500   7.000   0.000  Running                  RIGHT|DOWN     LANDED|BRACED
  1406   11.717  80.034  -2.500   7.000   0.000  Finished                 RIGHT          FINISHED
```

The same tape with the last brace deleted (its two entries, `(1066, 10)` and
`(1160, 2)`, Chapter 5) lands at the same tick, at 7.8 m/s, and stumbles:

```text
  1160    9.667  65.684  -2.500   2.800   0.000  Stumbling { ticks_left: 48 } RIGHT          LANDED|HARD_LANDING
  1491   12.425  80.040  -2.500   7.000   0.000  Finished                 RIGHT          FINISHED
RunSummary { outcome: Finished, ticks: 1491, final_hash: 6246158627750863580 }  (12.425 s, 8 presses)
```

Speed drops from 7.0 to 2.8 m/s, the stumble lasts 0.4 s, and then the runner has to
accelerate again. The forgotten brace costs 85 ticks, 0.71 s: about 6% of an 11.7 s
run, enough to matter on a leaderboard and small enough not to end the run.

## Determinism inside the tick

In Step 1, everything in `step` was arithmetic on `f32` with `+`, `-`, `*`, `/`,
comparisons and `min`/`max`. There was no `sin`, no `sqrt`, no random number, no clock,
no iteration over a hash map. Step 3 added square roots, which IEEE 754 rounds exactly,
the pendulum's `sinf`, `cosf` and `atan2f` from the `libm` crate, and seeded cannonballs
(Chapters 5, 11 and 12); there is still no clock and no hash map. The loops over
`track.solids` go in a fixed order (sorted by left edge when the track is built,
Chapter 3), so even a result that could depend on it (which of two faces in the same
place sets `front`) comes out the same every time. That is why the state can be hashed
after any tick and compared across runs, machines and, eventually, the browser.
Chapter 5 is about making that property hold and keep holding; the last unit test of
`sim.rs` is its simplest form:

```rust
{{#include ../../crates/cc-sim/src/sim.rs:test_clone}}
```

A state cloned in the middle of a run and stepped with the same inputs stays equal to
the original, field for field and hash for hash. This is the property the autopilot and
the debug view's prediction rely on: a clone is a faithful "what if".

## How it was built

`step` was written in one sitting, after `Params`, `Course` and `Track` existed, and its
structure came from a list written before the code:

1. Read the input and derive presses.
2. Velocity by mode.
3. Gravity.
4. Move x, collide.
5. Move y, collide.
6. Mode changes: land, run off, fall, finish.

The list became the doc comment and the numbered phases. Some details were decided while
writing:

- **Coyote time and the jump buffer** were in from the start, at eight ticks each.
  Every platform game that feels fair has them, and adding them later would have
  changed every recorded tape.
- **Crawling** was added when the slide was designed. The first idea was to end the
  slide on time, and the question "what if the beam is still overhead?" had no good
  answer except crawling.
- **Gravity on the ground** replaced a support check before the first compile, once it
  was clear that the collision code already did the work.
- **The brace** came from the original article: S bends the knees when landing soon,
  and slides when running on the ground. Here those are two rules on one button, and
  the mode decides which applies.

The eight unit tests in `sim.rs` were written with the function. One of them, the jump
buffer test, failed on its first run for the reason described above. Another, the clone
test, didn't compile on its first try:

```rust,ignore
step(&t, &mut a, script(a.tick));
```

```text
error[E0503]: cannot use `a.tick` because it was mutably borrowed
```

Arguments are evaluated left to right, and `&mut a` is taken before `script(a.tick)`
reads `a.tick`. Rust's two-phase borrows relax this for method calls like
`v.push(v.len())`, but not for an explicit `&mut` argument to a free function. Reading
the input into a local first (`let i = script(a.tick); step(&t, &mut a, i);`) fixed it.

The rest of the tick's behavior was confirmed later, from the outside: by the textbook
check in Chapter 5, by the autopilot's runs in Chapter 6, and by watching the game in
Chapter 8.

## Common pitfalls

- **Reading the events of a single tick when several ran.** `events` is cleared every
  step; collect them per tick if you step more than once between looks.
- **Feeding presses instead of held buttons.** If a caller passes `JUMP` for one tick
  whenever a key goes down, the simulator works, but a replay built from key events
  instead of held masks will drift as soon as the timing of events and ticks differs.
  Always pass what is held.
- **Changing the order of the phases** "because it reads better". It changes every
  golden tape; Chapter 5 shows how you would find out.
- **Expecting a jump from a slide.** There is none; the press is buffered and happens
  only if the slide ends within the buffer.

## Summary

- A run is a `SimState` of 32 bytes in Step 1 (48 since Step 3); `step` advances it
  by one tick and is the only place where rules live.
- The order inside a tick is fixed: presses, velocity by mode, gravity, x, y, mode
  changes.
- Integration is semi-implicit Euler: velocity first, then position with the new
  velocity.
- Collision is axis-separated against boxes, with a 0.1 mm tolerance that keeps
  touching apart from overlapping; landing and running off an edge come from the same
  code.
- The modes form a small state machine: running, airborne, sliding (and crawling),
  stumbling, and the final fallen and finished. Step 3 adds wall runs, hanging and
  ledges.
- Coyote time and the jump buffer, eight ticks each, forgive the presses players
  actually make; opposite directions cancel.
- Inputs are held buttons; presses are derived inside, so replays reproduce them
  exactly.

## Exercises

1. Make holding JUMP longer produce a higher jump (variable jump height): when JUMP is
   released while rising, cut `vy` in half once. Which golden tapes change, and why?
   *Hint:* the autopilot's tapes release JUMP after one tick; run `cc-cli golden` and
   compare the hashes.
2. Allow a jump out of a slide when the slide has at least 20 ticks left, and change
   the primitives table to match.
   *Hint:* the `Sliding` arm needs the same buffer check as `Running`; then update the
   `Slide × Ground` rule.
3. Swap phases 3 and 4 (y before x) and find a course where a runner now reaches a
   ledge it couldn't reach before.
   *Hint:* jump diagonally into the corner of a box slightly higher than the jump's
   apex minus one tick of fall.
4. Build a course with a beam whose underside is at 2.0 m and measure, with a
   hand-written tape and `cc-cli run --trace 1`, how high the feet get when the runner
   jumps under it, and how many ticks the shortened jump lasts.
   *Hint:* the head bump happens on the tick the head would pass 2.0 m; compare the
   airtime with the 102 ticks of a full jump (Chapter 5).
