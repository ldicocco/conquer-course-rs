# Warped Walls and Ledges

Step 3 fills the primitives table. At the end of Step 2, 14 of its 63 cells were
implemented and 21 were planned; at the end of Step 3 all 35 cells that mean something
are implemented, each with a test, and five new sample courses run from start to finish
under the autopilot. This chapter and the next two tell that story one column at a time,
in the order the plan gave: walls and ledges here, bars and ropes in Chapter 11,
trampolines and cannonballs in Chapter 12.

Walls come first because they need the least new machinery and teach the most about how
the referee grows. A warped wall is the curved wall of ninja courses that turns a sprint
into a climb: the faster you arrive, the higher you go. The table says how much higher
with a formula, so the game can print the speed a wall needs. At the top of the
run you catch the lip with your hands and pull yourself up. Catching an edge is a move
of its own, LedgeGrab, and the same code catches the top of an ordinary wall that is too
high to jump and the far edge of a gap you jumped a little short.

Before any of that, the chapter shows what Step 3 changed in the shape of the referee:
new pieces, typed solids, three new modes, a second input buffer, and a tick that now
has two paths. And it shows how the change was made without disturbing a single tick of
the runs recorded in Steps 1 and 2.

**In this chapter you will learn:**

- what Step 3 added to `Course`, `Track`, `Params` and `SimState`, and why the new
  state lives mostly inside `Mode`;
- how the tick splits into a free path and an attached path, and why the old path was
  kept byte for byte;
- how to prove a refactoring of the referee changed nothing, by diffing traces;
- the warped wall: speed into height, a formula for the rise, and a jump at the base;
- ledges: which corners count, the four conditions of a grab, and the pull-up;
- the grab buffer, and why a held key is not a grab.

## What Step 3 adds to the referee

### New pieces and typed solids

A course gains five pieces (in `crates/cc-sim/src/course.rs`):

```rust
{{#include ../../crates/cc-sim/src/course.rs:piece_step3}}
```

Two of them are solid boxes like the ground (the warped wall and the trampoline), two
are things to hang from (bars and ropes), and one is not in the lane at all (the cannon
stands beside it; its balls are). Each piece checks its own numbers in
`Piece::check`, which replaced the old loop in `Course::validate` when the number of
rules grew:

```rust
{{#include ../../crates/cc-sim/src/course.rs:piece_check}}
```

The first check, `is_finite`, rejects a NaN or an infinity in any of the piece's
numbers. After it, the pattern guards keep each rule next to the pieces it applies to:
every piece with an `x0` and an `x1` must not be empty, a beam needs thickness, bars
need a count (and a positive spacing if there is more than one), a rope a length, a
trampoline a restitution between 0 and 1, and a cannon positive numbers.

Until Step 2 the track was a list of anonymous boxes. Nothing more was needed: every
box did the same thing to a body, which was to stop it. Step 3 has boxes that do
something else as well. A warped wall's face turns speed upward, and a trampoline's top
bounces. So the compiled track now carries a `Solid` with a `Surface`, and three more
lists that `Track::new` computes once from the pieces:

```rust
{{#include ../../crates/cc-sim/src/course.rs:solid}}
```

`Surface` is the only thing `step` needs to know about a box beyond its extent. The
choice was between this and storing the `ObstacleKind` on every solid; a surface says
what touching does, which is what the step asks, while the kind says what the designer
placed, which the step doesn't care about. A wall, a beam and the ground are all
`Firm`.

### New body numbers

`Params` (`crates/cc-sim/src/params.rs`) gained eleven fields. Here are the ones this
chapter uses, with the rest that Step 3 added; Appendix C lists them all with their
values:

```rust
{{#include ../../crates/cc-sim/src/params.rs:params_step3}}
```

The warped wall needs two numbers (`wall_run_factor`, `wall_run_min_speed`), the ledge
one (`climb_speed`), and every grab one (`grab_buffer_ticks`). Reach is still
`arm_reach`, decided in Step 0 and never taken from a mesh. In Step 3 it was one meter
from the shoulder; since a revision after Step 10 it is 0.7 m, a real arm's length,
because the rigged runner of Chapter 20 showed how long a one-meter arm looks. The
numbers in this chapter are today's, and the end of "How it was built" says what the
change did to the warped course.

### New modes

The body can now be in three new modes (in `crates/cc-sim/src/sim.rs`, like the rest of
the tick):

```rust
{{#include ../../crates/cc-sim/src/sim.rs:mode_step3}}
```

`WallRun` carries no data: it is a body in the air pressed against a wall, with no air
control. `Hanging` (Chapter 11) and `Ledge` carry everything their motion needs. A body
on a ledge remembers which hand holds, which corner it holds, and which way it climbs.

That placement is deliberate. The state a search copies is `SimState`, and every field
added to it is paid for on every clone, in every mode. Data that only one mode needs
lives in that mode's variant, where it costs nothing when the body is running. `Mode`
grew from 4 to 16 bytes, because `Hanging` holds three `f32`s.

One field did have to go into `SimState` itself:

```rust
{{#include ../../crates/cc-sim/src/sim.rs:state}}
```

`grab_buffer` is the jump buffer's twin, one counter per hand. A press of Q or E sets
its counter to `grab_buffer_ticks` (15 ticks, 125 ms), and a grab happens if a hold
comes within reach while the counter is above zero and the key is still held. It lives
outside `Mode` because a press made in one mode is used in another: you press E while
running up a wall and the grab happens in the air a few ticks later. With the new mode
data and this field, `SimState` is 48 bytes, up from 32.

Why a buffer and not simply "a held key grabs"? Because a held key would grab
everything within reach, all the time. On monkey bars (Chapter 11), holding both keys
would swing you along the bars with no skill involved, and after letting go of a bar on
purpose, the other hand would grab it again on the next tick. A press is a decision; the
buffer forgives its timing by an eighth of a second, exactly as the jump buffer does.
Holding the key afterwards keeps the grip.

The helpers that go with the hands are small:

```rust
{{#include ../../crates/cc-sim/src/sim.rs:hand}}
```

```rust
{{#include ../../crates/cc-sim/src/sim.rs:shoulder}}
```

`shoulder` is where reach is measured from. Upright, it is `shoulder_height` above the
feet. Hanging, the body is a straight line from the hands down, and the shoulder is on
that line (Chapter 11). `center_of_mass` places a second point on the same line, the
one a swing turns about, and `wants_grab` is the buffer's test: pressed recently and
still held.

### Two paths through a tick

Step 1's tick had one path: velocity by mode, gravity, x, y, mode changes. A body that
hangs from a bar or a ledge doesn't fit that path. Its position comes from its mode
(an angle, or a climb), not from velocity and gravity. Rather than thread "unless
hanging" through every phase, the tick now dispatches:

```rust
{{#include ../../crates/cc-sim/src/sim.rs:step_head}}
```

```rust
{{#include ../../crates/cc-sim/src/sim.rs:step_dispatch}}
```

```rust
{{#include ../../crates/cc-sim/src/sim.rs:step_end}}
```

A free body (running, in the air, sliding, stumbling, or running up a wall) goes
through `fly`, which is Step 1's five phases moved into a function of their own. A
body that holds on goes through `hang` (Chapter 11) or `climb` (below). Then, for every
body: a grab if one is due, the grab buffers count down, cannonballs (Chapter 12; they
need the body's box from before the move, which is why `before` is saved first), the
kill plane and the finish.

The order is still fixed and still documented, and it grew rather than changed: the
phases of a free body are in the same order as before, and everything new happens
after them. That was a requirement, for the reason the next section explains.

## Changing the referee without changing a run

Three golden files were committed at the end of Step 2. Step 3 changes the bytes of
both things a golden file checks:

- the **course fingerprint** hashes every field of `Params`, and `Params` has eleven
  new fields, so every course has a new fingerprint and every old tape is rejected as
  "recorded on another course";
- the **state hash** hashes every field of `SimState`, and `grab_buffer` is new, so
  every final hash is different even if every position is the same.

So the golden test fails, as it should, and the rule of the project (Chapter 5) says
what to do: either the change is a bug, or it is deliberate, in which case the files are
rewritten with `cc-cli golden --write` and the commit says why. "Deliberate" needs
evidence here. The claim is that only the hashes changed and no run did, and a hash
can't show that, because both hashes were bound to change.

The evidence was a trace diff. The previous commit was checked out into a temporary
worktree and built, and each of the three golden tapes was traced on every tick with
the old binary:

```sh
cc-cli run training crates/cc-sim/tests/golden/training.golden.ron --trace 1
```

Then each tape's `course` field was patched to the new fingerprint and the same command
was run with the new binary. The traces print tick, time, position, velocity, mode,
input and events for every tick. Apart from the final summary line, they were
identical: 541, 1,193 and 1,408 lines, zero differences. Every tick of every old run
went through the new code to the same bits. Only then were the golden files rewritten,
and `git diff` confirmed that for the three old courses only two lines changed in each,
the hash and the fingerprint:

```text
-        final_hash: 5857112309105118899,
+        final_hash: 332726385450833587,
     ),
     tape: (
-        course: 1464760254159373225,
+        course: 14462520036437671733,
```

That is the training course's diff at the time; every later change to `Params`, such as
the arm's reach after Step 10, has given the courses new fingerprints since. The tapes
themselves, the `changes` lists, were byte for byte the same. The autopilot, which
writes them, was extended in Step 3 too (Chapter 11), and it still made exactly the same
decisions on the old courses.

Keeping the free path identical was a design constraint from the start of the step,
and it shaped the code. Two details show it. In the x phase, a new variable records
the surface of the face that stopped the body, but the clamp is still written
`nx = nx.min(stop)`, exactly as before; and the bed check in the landing phase is a new
`if let` in front of the old `if landed` block, which is unchanged. A neater rewrite of
those phases would probably also have produced identical traces, but then the trace
diff would have been testing the rewrite as well as the new features, and a difference
would have been harder to place.

## The warped wall

### Speed into height

A warped wall is solid like any wall. What makes it warped is its face at `x0`: hit it
fast enough, while running or in the air, and instead of stopping you run up it. Here
is the x phase of a free body; the new lines are the `front` variable and the branch
that calls `wall_run`:

```rust
{{#include ../../crates/cc-sim/src/sim.rs:step_move_x}}
```

`front` remembers the surface of the nearest face met while moving toward +x. Only
the `x0` face of a warped wall is curved, so a body moving toward −x is never turned
upward: from behind, a warped wall is an ordinary wall. The conditions to run up are
three: the face is warped, the body arrives at `wall_run_min_speed` (3 m/s) or faster,
and it is running or in the air. A slide into a warped wall just stops, as the table
says (Slide × WarpedWall).

The minimum speed is not only a rule of the game. Without it, a body that falls back
down along the face while holding RIGHT would gain a little horizontal speed from air
control every tick, hit the face again, and be turned upward again by a tiny amount,
tick after tick, sliding down the wall more slowly than gravity allows. Air control
adds about 3 cm/s per tick, far below 3 m/s, so the threshold removes that path
entirely.

The conversion itself:

```rust
{{#include ../../crates/cc-sim/src/sim.rs:wall_run}}
```

The run's speed becomes upward speed, scaled by `wall_run_factor` (0.8: the curve
doesn't return all of it). If the body was already moving up, because the runner
jumped just before the face, the two speeds combine like perpendicular vectors,
$\sqrt{(k v_x)^2 + v_y^2}$, rather than adding. Adding them would make a jump at the
base worth its full 4.2 m/s on top of the run, and the wall would stop being about
speed. Combining them the way kinetic energies add keeps the run the main thing and the
jump a bonus.

From there, `WallRun` is a free body with no horizontal motion:

```rust,ignore
// in fly(), phase 1:
Mode::WallRun => s.vx = 0.0,
```

Gravity slows the climb in phase 2, and at the end of phase 5, once the upward speed is
gone, the body becomes airborne:

```rust,ignore
if s.mode == Mode::WallRun && s.vy <= 0.0 {
    // The top of the wall run: from here the body falls, unless a hand grabs.
    s.mode = Mode::Airborne;
}
```

How high does it go? Under constant gravity a body launched upward at $v$ rises
$v^2/2g$, so a wall run started at horizontal speed $v_x$, moving up at $v_y$, rises

$$h = \frac{(k v_x)^2 + v_y^2}{2g}.$$

That is a function of `Params`:

```rust
{{#include ../../crates/cc-sim/src/params.rs:wall_run_rise}}
```

At full speed, $(0.8 \times 7)^2 / 19.62 = 1.60$ m. Add the overhead reach of 2.1 m and
the hands get to 3.7 m above the ground at the base. A jump at the base adds
$4.2^2/19.62 = 0.90$ m, for 4.6 m. These numbers are in `cc-cli params` (Appendix C).
The warped course's 4.0 m wall is therefore out of reach for a run alone and within
reach with a jump: the timing of one press decides it.

`wall_run_speed_needed` turns the formula around. It subtracts the overhead reach from
the lip's height to get the rise the feet need, takes away what a jump supplies, and
divides the speed that is left by `wall_run_factor`. The answer is `None` when even
`run_speed` falls short, and never below `wall_run_min_speed`, the slowest run that
turns upward at all.

### The formula on screen

The plan asked for the required speed in the debug view, because a formula is what
makes the wall learnable: you see the number before you try. While you run, the HUD
(`crates/cc-game/src/hud.rs`) shows `wall_run_speed_needed`, with and without a jump,
for the next warped wall within 30 m:

```rust
{{#include ../../crates/cc-game/src/hud.rs:warped_hint}}
```

On the warped course, running toward the wall, the HUD reads "warped wall 4.0 m: reach
the lip only with a jump, at 5.5 m/s": the lip is 1.9 m above the hands, a jump alone
supplies 0.9 m of that, and the remaining 1.0 m needs $\sqrt{2g \cdot 1.0}/0.8 = 5.5$
m/s of run. The formula is the continuous one; the simulator's answer differs by a few
centimeters, as the next test shows.

![Running at 7 m/s toward the warped wall, 7 m before its face, in a screenshot from Step 3, when the wall was 4.3 m tall and the arms 1 m long. The lip was 1.9 m above the hands then too, so the HUD gives today's speed: in reach only with a jump at 5.5 m/s or more. The green prediction (keep running) hits the face and rises 1.6 m, and the yellow one (jump now) arcs into the face.](../images/screens/ch10_warped_hint.png)

### Testing the rise

The Run × WarpedWall test, in `crates/cc-sim/tests/cells.rs` with the other cell tests,
runs into an 8 m warped wall from three distances, measures the highest point of each
wall run, and compares it with the formula at the speed the body had when it hit:

```rust
{{#include ../../crates/cc-sim/tests/cells.rs:warped_cells}}
```

The tolerance is 5 cm. The probe that came before the test measured a rise of 1.622 m
at 7 m/s against the formula's 1.598 m. The extra 2.4 cm is a one-tick error of the
kind Chapter 5 measured for jumps, with the opposite sign. A jump's speed loses a tick
of gravity before the body first moves; the wall run's conversion happens in the x
phase, after gravity, so the y phase of the same tick moves the body up at the full new
speed. A shorter run-up arrives slower and rises less, and a run-up of 0.2 m
reaches only 2 m/s, below the threshold, so the wall is just a wall (`BLOCKED`, no
`WALL_RUN`).

The Jump × WarpedWall test is stricter about the combination rule. It records the state
on the tick before the conversion, computes the upward speed the way the rule says,
and compares bit for bit: `assert_eq!(s.vy, (up * up + vy * vy).sqrt())`. Both sides
perform the same operations on the same `f32`s in the same order, so exact equality is
the right test; anything else would mean the rule in the code differs from the rule in
the table.

## Ledges

### Which corners are ledges

A ledge is a top corner you can hang from. `Track::new` finds them once, from ground,
walls and warped walls, with `ledges`; `holds`, beside it, lists the bars and ropes of
Chapter 11:

```rust
{{#include ../../crates/cc-sim/src/course.rs:holds_ledges}}
```

Each of those pieces has two top corners. A corner counts only if there is open air
both beside it, just below the top (where the body hangs), and just above it (where
the body ends up). The probes are a centimeter outside the corner. That one rule
removes all the corners that are not really corners: two pieces of ground that meet at
the same height (the probe beside the corner is inside the neighbor), a wall standing
on higher ground, the edge of ground next to a trampoline at the same height. Beams are
left out because they are crossed underneath (LedgeGrab × LowBeam is not applicable in
the table), and trampolines because a bed has no edge to hold.

`face` records which way the climb goes: +1 at a box's left corner, which a body
coming from the start climbs by moving toward +x, and −1 at its right corner.

### The four conditions of a grab

`ledge_in_reach` decides whether the body can hang from a ledge right now:

```rust
{{#include ../../crates/cc-sim/src/sim.rs:ledge_reach}}
```

Four conditions, each with a reason:

1. **The body faces the ledge and touches its face.** The gap between the body's side
   and the face must be between −0.1 mm and 5 cm. Hands catch what is in front of
   you, and only an edge you are against. Without this, a jump that passes near the
   corner of a wall on its way over it would snag on the corner.
2. **The corner is above the shoulder.** This is a hang, arms up. A corner below the
   shoulder is something you would step or vault onto, not hang from, and the rule
   keeps the training course's 0.7 m wall a jump, not a climb: a runner's shoulder is
   always above it.
3. **The corner is within `arm_reach` of the shoulder.** The same 0.7 m as
   everywhere. Standing against a wall, the shoulder is at 1.4 m and 0.2 m from the
   face, so a corner up to $1.4 + \sqrt{0.7^2 - 0.2^2} = 2.07$ m is in reach from the
   ground; at the top of a jump, just under 3.0 m.
4. **There is room to pull up.** Two boxes must be clear: the column above the body,
   from its feet up to a standing body on the top, and the path across the top to where
   the body will stand. A ledge under a ceiling is not a ledge you can climb.

The grab itself is in `grab`, which runs after the free path for every body that is
running, in the air or on a wall:

```rust
{{#include ../../crates/cc-sim/src/sim.rs:grab}}
```

A hand that `wants_grab` (pressed within the buffer, still held) takes a bar or rope if
one is in reach and otherwise a ledge. Holds come first because a body that could take
either is under the bar, not against a wall. The body stops where it is: `vx` and `vy`
become zero and the mode records the corner. A body that just let go of something this
tick (`RELEASED`) grabs nothing until the next tick, so a release can't be undone by a
press still in its buffer.

### Pulling up

On the ledge, `climb` moves the body and nothing else does:

```rust
{{#include ../../crates/cc-sim/src/sim.rs:climb}}
```

Two straight moves at `climb_speed` (2 m/s): up along the face until the feet are at
the top, then across onto the top until the body's back is over the edge. `approach`,
the same helper that accelerates a runner, moves the coordinates, so the last step of
each move lands exactly on its target and the climb ends on an exact position:
`(30.2, 4.0)` on the warped course, the corner plus half a body width. The room checked
at the grab is the room these two moves need, so a climb never collides with anything.

Letting go of the key before the climb ends drops the body: it becomes airborne with no
speed, falls along the face, and lands by the ordinary rules.

![Pulling up onto the lip of the warped wall, 0.5 s after the grab, in a screenshot from Step 3, when the wall was 4.3 m tall: one hand holds the corner and the body rises along the face at 2 m/s. The green prediction finishes the climb and runs on along the top; the orange one, "let go now", falls back to the foot of the wall.](../images/screens/ch10_pull_up.png)

A pull-up from a full hang (feet about 2.1 m below the corner) takes just over 1 s up
and 0.2 s across. That feels slow in a game, and it is meant to: catching the lip is a
recovery, and the fastest way over a wall you can jump is still a jump.

### The same code, three cells

LedgeGrab is one rule, and it covers three cells of the table because a ledge is a
property of a corner, not of a piece:

```rust
{{#include ../../crates/cc-sim/tests/cells.rs:ledge_cells}}
```

- **LedgeGrab × WarpedWall.** At the top of a wall run against a 4.0 m wall, the lip is
  out of reach without a jump at the base and in reach with one; the climb ends on top.
- **LedgeGrab × Wall.** Against a 1.9 m wall, E from standing climbs it. Against a
  2.7 m wall, the same press from standing does nothing, and after a jump it does.
  Letting go while hanging drops you back to the ground.
- **LedgeGrab × Gap.** A 7 m gap is about 1 m too long for a running jump at full speed.
  Without a grab, the runner hits the far face (`BLOCKED`) and falls. With E pressed
  once the edge is in reach, the runner catches it, pulls up, and runs on. The far edge
  comes into reach only after the shoulder has fallen below it, with the feet about
  1.4 m down the face: you hit the wall, slide, and catch.

The helper these tests share, `grab_when_in_reach`, presses E on the first tick that
`ledge_in_reach` or `hold_in_reach` reports something, and holds it from then on: the
player who reacts at once. Both reach functions are public, so tests, the autopilot and
the debug view use the referee's own answer to "is it in reach?" rather than a copy of
the rule.

### Bracing still works

Three of the four Brace cells of Step 3 needed no new code (the fourth, Brace ×
Trampoline, is a rule of the bed; Chapter 12). Dropping off the back platform of a
warped wall, letting go of a bar, letting go of a rope: each ends with a free body
falling onto ground, and the landing rules of Chapter 4 apply unchanged. The tests
check it anyway (`brace_off_a_warped_wall` uses the same helper as the Step 1 brace
tests), because "needs no code" is a claim, and a test is how a claim stays true.

## The warped course

The sample course for this chapter, `assets/courses/warped.course.ron`, puts the moves
in a row:

```ron
{{#include ../../assets/courses/warped.course.ron}}
```

The autopilot (Chapter 6, extended in Chapter 11) clears it. Its golden run, traced at
events only (an interval longer than the run leaves only the ticks with events):

```sh
cc-cli run warped crates/cc-sim/tests/golden/warped.golden.ron --trace 100000
```

```text
  tick    t (s)       x       y      vx      vy  mode                     input          events
   536    4.467  29.800   0.058   0.000   6.951  WallRun                  RIGHT|JUMP     JUMPED|WALL_RUN
   581    4.842  29.800   1.960   0.000   0.000  Ledge { hand: Right, x: 30.0, top: 4.0, face: 1 } RIGHT|GRAB_R   GRABBED
   729    6.075  30.200   4.000   0.000   0.000  Running                  RIGHT|GRAB_R   CLIMBED
   929    7.742  39.446   0.000   7.000   0.000  Running                  RIGHT|DOWN     LANDED|BRACED
  1072    8.933  47.788   0.000   0.000   0.000  Ledge { hand: Right, x: 48.0, top: 1.9, face: 1 } RIGHT|GRAB_R   GRABBED
  1212   10.100  48.200   1.900   0.000   0.000  Running                  RIGHT|GRAB_R   CLIMBED
  1362   11.350  54.496   0.000   7.000   0.000  Running                  RIGHT|DOWN     LANDED
  1491   12.425  62.021   0.000   7.000   0.000  Finished                 RIGHT          FINISHED
RunSummary { outcome: Finished, ticks: 1491, final_hash: 9882530625843979687 }  (12.425 s, 6 presses)
```

Tick 536 is the interesting line. The jump and the wall run happen in the same tick:
the autopilot pressed JUMP on the last tick before the face, the jump set
`vy = 4.2`, gravity took 0.08 off, and the x phase hit the face at 7 m/s:
$\sqrt{5.6^2 + 4.118^2} = 6.951$. Acting at the last moment, the autopilot's habit
from Chapter 6, is exactly right here, because a jump loses upward speed every tick
before the face. Forty-five ticks later the feet are at 1.96 m and the corner is
0.67 m from the shoulder, inside the 0.7 m reach: the grab. The climb from there takes
148 ticks, and the 4.0 m drop off the back needs a brace. The 1.9 m wall is climbed from
the ground with the same rule. The drop off it is below the 2.15 m that is safe without
a brace, so its landing reports no `BRACED`, although the autopilot holds DOWN out of
habit whenever it falls.

## How it was built

The step started with the parts that every obstacle would need: the new pieces in
`Course`, the typed solids and the derived lists in `Track`, the new `Params` fields
and the three modes. Then `step` was split into its free and attached paths, with the
free path moved verbatim into `fly`. The trace diff came right after the first build,
before any obstacle had a test, so that every later difference could only come from
the obstacles themselves.

The warped wall was next. The minimum speed was in its first version: the reason for
it (the slow slide down the face) came from thinking through "what happens after the
wall run ends" before any code ran. A probe test printed the rise at full speed,
1.622 m against the formula's 1.598 m, which set the cell test's tolerance at 5 cm.

Two choices about ledges were made to protect what already existed. "The corner is
above the shoulder" came from the training course: without it, a body brushing the
0.7 m wall at the start of a jump could catch it. "The body touches the face" came from
the same worry about jumps that pass close to an edge. Both were decided before the code
ran; the trace diff and the unchanged autopilot tapes confirmed them.

The cell tests had their own bugs, none of them in the simulator, and all of the same
kind. `run_until` checks its stop condition before it steps, so a test that waits for
`s.mode == Mode::Running` returns at once if the body is already running: the
`grab_the_top_of_a_wall` test's first version ended before the climb began, and the
assertion after it failed with the empty event list `-`. Waiting for the `CLIMBED`
event fixed it. Its stop condition also had to become `FnMut`, so that a test could
record values (a peak height, the state before a wall run) while waiting.

One change came much later. The rigged runner of Step 8 showed that a one-meter arm,
hanging at the runner's side, puts the hand at knee height, and after Step 10
`arm_reach` went from 1.0 to 0.7 m (Chapter 20). The overhead reach fell from 2.4 to 2.1
m, so the warped course came down by the same 0.3 m, to keep a hanging body's feet where
they were: the warped wall from 4.3 m (the classic 14-foot wall) to 4.0 m, and the
standing wall from 2.2 m to 1.9 m. The autopilot makes the same decisions on it; each
climb is 18 ticks shorter, and the run finishes in 12.425 s instead of 12.725 s. The
cell tests' walls came down by 0.3 m too.

## Common pitfalls

- **Expecting a held E to grab.** It grabs only within 125 ms of the press. Holding E
  all the way up a warped wall and arriving at the lip later does nothing; press near
  the top.
- **Placing a 4 m warped wall at the end of a short run-up.** The rise goes with the
  square of the speed: at 5 m/s the run alone reaches 0.8 m, not 1.6 m. `cc-cli params`
  and the HUD hint give the numbers.
- **Expecting to grab a corner from beside it.** A ledge is caught only by a body
  facing it and touching its face. Jumping up next to a wall's corner from behind, or
  catching it on the way past, doesn't count.
- **A ceiling over a ledge.** If there isn't room for a standing body on top, the ledge
  is not in reach at all; the debug view's reach circle stays gray.
- **Changing the free path "while you're there".** Any change to `fly` changes old
  runs. Diff traces before rewriting golden files.

## Summary

- Step 3 added five pieces, typed solids, ledges and holds computed once in
  `Track::new`, eleven `Params` fields, three modes and a grab buffer. `SimState` is 48
  bytes; most new state lives in the modes that need it.
- The tick dispatches: free bodies take Step 1's five phases, now in `fly`; held bodies
  are moved by `hang` or `climb`; grabs, hits, the kill plane and the finish come after.
- The free path was kept verbatim, and a tick-by-tick trace diff showed that every old
  run is unchanged before the golden files were rewritten for their new fingerprints
  and hashes.
- A warped wall turns speed into height: $h = ((k v_x)^2 + v_y^2) / 2g$, so the warped
  course's 4.0 m lip needs a jump at the base. The formula is in `Params` and on the
  HUD.
- A ledge is a corner with open air beside and above it. A grab needs the body facing
  and touching the face, the corner above the shoulder and within `arm_reach`, and room
  to pull up. The climb is two straight moves at `climb_speed`.
- One ledge rule covers three cells: warped walls, walls and gaps.

## Exercises

1. Make the warped wall's curve return all the speed (`wall_run_factor: 1.0`) in a
   course's `params` and find the highest lip the run alone reaches. Does the warped
   course's autopilot still jump?
   *Hint:* $7^2/19.62 + 2.1$; then run `cc-cli autopilot` on a copy of the course with
   the new `params` block.
2. Add a "wall jump": while in `WallRun` or falling along a face, a press of JUMP pushes
   the body away from the wall and up. Which cell of the primitives table would it
   need, and which golden files change?
   *Hint:* there is no `Move` for it; Step 0's table would need a new row, and the test
   `every_cell_is_filled_exactly_once` will tell you how many cells.
3. Show the ledge that is in reach in the HUD as text ("ledge 0.4 m above the hands"),
   computed with the referee's own function.
   *Hint:* `ledge_in_reach` returns the corner; the hands are at the shoulder plus
   `arm_reach` straight up.
4. Measure how much later than the best moment a jump can be pressed before the
   warped course's 4.0 m lip goes out of reach.
   *Hint:* there is no later moment: tick 535 is the last before the face. Measure
   earlier presses instead, each one tick before the last, until the lip is no longer
   in reach at the top of the wall run.
