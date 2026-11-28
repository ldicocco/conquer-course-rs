# Bars, Ropes and the Lache

Chapter 10 added obstacles you stand against. This one adds obstacles you hang from:
monkey bars, a rope over a pit, and the lache, the move where you let go of one bar at
the top of a swing and catch the next one in flight. All three are one mechanism in the
referee: a body that hangs by one hand from a point is a pendulum. The rope is a long
pendulum, a bar a short one, and the difference between swinging on a rope and crossing
monkey bars is only which hand holds and what is within reach of the other.

A pendulum is the first thing in the simulator that needs a sine. Step 1 kept the
referee to `+ - * /` and `sqrt`, which IEEE 754 makes exact everywhere; Step 3 brings in
the `libm` crate, as the plan said it would, and the determinism lint makes sure nothing
else sneaks in.

The chapter is also the story of three tunings and three corrections. The numbers that
make swinging feel right were found by measuring, rejecting and measuring again; the
way a body is placed when it grabs and when it lets go was wrong twice before the tests
and the sample course agreed with it. And the autopilot, which writes the golden tapes,
had to learn to hang, which taught it something about decisions that come in pairs.

**In this chapter you will learn:**

- how a hanging body is modeled as a pendulum about its hold, and why only the
  pendulum's angle and speed are stored;
- how pumping and air drag set the size of a swing, and how an energy balance chose
  the numbers;
- why the free hand of a monkey-bar swinger reaches the next bar only from a swing,
  and the formula $d \le 2r\sin\theta$ that says when;
- how a grab and a release place the body so that its center of mass moves
  continuously, and what went wrong with the first two versions;
- how the autopilot was extended to hang and let go, one decision at a time.

## Holds

Bars and ropes are not solid; nothing collides with them. They are listed in the track
as holds, in the order of the pieces, with a bar's rungs expanded one by one
(`holds` in `crates/cc-sim/src/course.rs`, shown in Chapter 10). A `Hold` is a point
and a length: a bar is a point with length zero, and a rope is its anchor with the
rope's length. The referee treats a rope nobody holds as hanging straight down; it
doesn't simulate a free rope swinging on its own, which would mean state that no
decision depends on.

Reach is measured from the shoulder, as for ledges:

```rust
{{#include ../../crates/cc-sim/src/sim.rs:hold_reach}}
```

A hold is in reach if its nearest point is within `arm_reach` of the shoulder and above
it. For a bar the nearest point is the bar; for a rope it is the point of the rope at
the shoulder's height, clamped to the rope's ends. A hold the body is already holding
doesn't count, and neither does one it couldn't hang from without its feet in a solid.
Among the rest, the nearest wins; `min_by` keeps the first of equals, so ties are broken
by the order of the pieces, which is deterministic.

The function returns a `u16`, the index stored in `Mode::Hanging`. The iterator zips the
holds with `0u16..`, so an index that doesn't fit can't be produced at all; validation
also rejects a course with more than 65,535 holds, so that case is never reached.

## A body that hangs is a pendulum

### The state

The `Hanging` mode stores five things (Chapter 10): the hold, the hand, the grip (how
far down a rope the hands are; zero on a bar), the angle of the body from straight down
and its angular speed. Everything else is derived: the hands are at the grip along the
line at that angle, the shoulder `arm_reach` farther, the feet `overhead_reach` (2.4 m)
farther, and the center of mass `swing_length` (1.5 m) below the hands. One helper
computes all of them:

```rust
{{#include ../../crates/cc-sim/src/sim.rs:along}}
```

The body's box is still upright at the feet, because the referee only has boxes: a
swinging body is checked for collision as a standing body at the feet's position. That
approximation costs little. The feet are what touch things (a pendulum hangs its feet
lowest), and the game draws the figure along the line, not as a box (Chapter 8's
placeholder figure gains arms for this; see the end of the chapter).

### One tick on a hold

```rust
{{#include ../../crates/cc-sim/src/sim.rs:hang}}
```

The equation is the pendulum's, $\ddot\theta = -(g/L)\sin\theta$, with $L$ the distance
from the anchor to the center of mass: on a bar `swing_length`, on a rope the grip plus
`swing_length`. Two terms are added to it.

**Pumping.** Holding A or D pushes the body with a tangential acceleration of
`pump_accel`, but only when the body already swings the way you push, or is at rest. A
child on a swing kicks forward on the way forward and tucks on the way back; kicking
against the motion would slow you down, and here it simply does nothing. With the rule
"push only along the motion", holding D adds energy on every forward half-swing and does
nothing on the way back. Holding A and D alternately, in time with the swing, adds
energy on both halves, twice as fast: a skill that the referee rewards without a special
case.

**Drag.** Air drag, `swing_drag` × ω × |ω|, takes energy out in proportion to the
square of the speed. It is what keeps pumping from building a swing without limit;
the next section explains why it is quadratic.

Integration is semi-implicit Euler, as everywhere in the referee: angular speed first,
then the angle with the new speed. If the angle would pass `max_swing_angle` (1.4 rad,
80°), it stops there; past a quarter turn the body would rise above the bar, which the
model of a hanging body can't represent. If the feet would swing into a solid, the swing
stops where it is and the tick reports `BLOCKED`.

Last, the velocity: `vx` and `vy` are set to the velocity of the center of mass,
$\omega L (\cos\theta, \sin\theta)$. Nothing in the hanging tick reads them; they are
there for whatever comes next. A release flies off with exactly this velocity, and the
debug view's arrow shows it.

### Deterministic sines

`sinf` and `cosf` come from `libm`, a pure-Rust port of the musl C library's math
functions. The difference matters: `f32::sin` calls the platform's math library, and
those differ in the last bit between macOS, Linux, Windows and WebAssembly (*Bevy Beyond
Games*, Volume 2, Chapter 11 measured it). A pendulum feeds its angle back into itself
every tick, so a one-bit difference in tick 10 is a different swing by tick 1,000 and
a different golden hash. `libm` computes the same bits everywhere because it is the same
code everywhere, compiled from Rust with only the IEEE operations that are exact.

The lint from Step 1 enforces it. `clippy.toml` bans `f32::sin`, `cos`, `atan2` and the
rest for the whole workspace, and `cc-sim` doesn't allow the ban to be lifted. The game
does lift it, because the view's smoothing never feeds back into a run.

## How big a swing

Pumping and drag decide how quickly a swing builds and how big it gets. Those two
numbers are what a player feels, and they took three tries.

The measurement was a probe: hang from a bar (or from a rope 4 m below its anchor),
hold D and E for 14 seconds, and record the largest angle of each two-second window.
Then, from the swing at the end, try letting go on each of the next 400 ticks and record
the farthest landing. The three tunings (the landing distances were measured with the
release rule of that time, which the end of this chapter changes):

| pump, m/s² | damping | bar, after 2 / 4 / 8 / 14 s | farthest landing, bar / rope |
|---|---|---|---|
| 2.5 | 0.1 ω (linear) | 0.51 / 0.99 / 1.40 / 1.40 rad | 5.3 m / 13.1 m |
| 1.6 | 0.3 ω (linear) | 0.30 / 0.51 / 0.67 / 0.90 rad | 2.6 m / 3.6 m |
| 2.0 | 0.2 ω\|ω\| (quadratic) | 0.40 / 0.72 / 0.90 / 1.00 rad | 2.8 m / 7.3 m |

The first tuning was far too strong: after eight seconds the bar swing hit the 80° stop
and stayed there, and a rope threw the body 13 meters. The second, with stronger linear
damping and a weaker pump, was tame but slow: fourteen seconds to reach 0.9 rad, which
in a game is forever.

The reason is in the shape of the damping. Pumping adds energy in proportion to the
amplitude $A$: the push does work over an arc of length about $2LA$ per cycle. Linear
damping removes energy in proportion to $A^2$. The two balance at an amplitude that
grows as pump/damping, and the swing approaches it exponentially, with a time constant
of $2/\gamma$, about 7 seconds for $\gamma = 0.3$. Make the damping strong enough to
cap the swing and it also makes the swing slow to build; there is no setting of a
linear damping that does both.

Quadratic drag, the usual model of air resistance, removes energy in proportion to
$A^3$. Small swings lose almost nothing, so they grow at the full rate of the pump,
$2 a_{pump}/g$ radians per cycle, and big swings lose a lot, so they stop growing. The
balance is independent of the length:

$$\frac{8}{3} c\, g L A^3 = 2 a_{pump} L A
\quad\Rightarrow\quad A = \sqrt{\frac{3\, a_{pump}}{4\, c\, g}}.$$

With a pump of 2.0 and a drag of 0.2 that is 0.87 rad, 50°, which `cc-cli params`
prints. The probe measured 1.0 rad: the pump works on forward half-swings only, and its
push is not the gentle sinusoid the formula assumes. Close enough to design with, and
the third row of the table is what shipped: 0.4 rad after two seconds, a full swing in
about eight.

The rope column also shows something the formula predicts. The amplitude doesn't
depend on $L$, but the speed does: at the same angle, a rope 6 m long moves its rider
about twice as fast as a bar 1.5 m long, so the same pumping throws you more than twice
as far. That is how ropes are on real courses.

## Monkey bars: reach from a swing

Hanging still under a bar, can the other hand reach the next one? With one hand on bar
0 the shoulder is `arm_reach` straight below it, and the free hand can reach anything
within `arm_reach` of the shoulder: a circle through bar 0 itself. Bar 1, a distance $d$
along, is outside that circle for any $d > 0$. Hanging still, you can't move along
monkey bars at all.

Swinging, the shoulder moves. At angle $\theta$ it is at
$r(\sin\theta, -\cos\theta)$ from bar 0, with $r$ the arm's reach, and bar 1 at
$(d, 0)$ is in reach when

$$(r\sin\theta - d)^2 + r^2\cos^2\theta \le r^2
\quad\Longleftrightarrow\quad d \le 2r\sin\theta.$$

Bars 0.8 m apart need $\sin\theta \ge 0.4$, a swing of 24°. Nobody wrote this rule into
the code. It follows from the two rules that are there, "reach is `arm_reach` from the
shoulder" and "a hanging body is a straight line from the hand", and the Swing × Bars
test checks it on every tick:

```rust
{{#include ../../crates/cc-sim/tests/cells.rs:bar_cells}}
```

`monkey_bars` hangs from the first of five bars 0.8 m apart, asserts that the next is
out of reach, and then pumps with D while holding on. On every tick it compares the
referee's answer (`hold_in_reach` returns the next bar) with the formula
($2r\sin\theta - d > 0$), skipping the ticks within a millimeter of the boundary, where
the formula's real numbers and the referee's `f32`s may round differently. On the
current numbers it checks 573 ticks and never disagrees. The probe that preceded it
found the first reach at θ = 0.414 rad, exactly where the formula puts it.

The switch itself is in the second half of `hang`:

```rust
{{#include ../../crates/cc-sim/src/sim.rs:switch_release}}
```

The free hand takes the nearest other hold in reach, if its key was pressed within the
grab buffer and is still held. The holding hand lets go as the new one closes, and the
roles swap. The grab buffer (Chapter 10) is what makes the hands alternate: after the
switch, the old holding key is probably still down, and a held key doesn't grab. You
release it and press it again for the next bar. The test records the hands, and they
come out right, left, right, left, right.

## Where a body goes when it grabs

### Three versions of `hang_pose`

When a hand closes on a hold, the body must be placed on the line from the hold. Where
on that line, and at what angle, is a choice, and it has to be made carefully, because
the body before the grab is an upright box and the body after it is a line from the
hand.

The first version kept the **shoulder** where it was. It pointed the arm from the
shoulder at the hold and continued the body along the same line. That is the smallest
change in where the hands are, and it worked for every test except one. The lache test
(below) released a body at the top of its swing, right next to the second bar at
shoulder height. The free hand caught it, the arm from the shoulder to the bar was
almost horizontal, and so was the body: the trace showed an angle of −1.51 rad and the
feet moved 2.2 m in one tick, from x = 2.99 to x = 0.80. The direction from shoulder to
hold is ill-conditioned when the two are close, and a 2.4 m body continued along a badly
defined direction goes anywhere.

The second version measured the angle from the hold to the **feet** instead, which are
always at least 1.4 m away. That fixed the horizontal body, and it exposed the next
problem, in the release.

### Letting go, and the center of mass

A release turns a body that hangs at an angle back into an upright box. The first
release kept the feet where they were and stood the body up on them. At the top of a
big swing the feet are far out along the line, so standing the body up on them moved its
shoulder from (1.84, 2.46) to (2.99, 3.06) in one tick, 1.2 m forward and 0.6 m up.
That made a lache absurdly easy: let go at the top, appear next to the next bar, catch
it.

The quantity that should be continuous through a release is the one physics says is:
the **center of mass**. Its velocity is what `hang` already computes, and a body in free
flight follows its center of mass. So the release stands the body up around it:

```rust
{{#include ../../crates/cc-sim/src/sim.rs:let_go}}
```

The center of mass of an upright body is `overhead_reach − swing_length` = 0.9 m above
the feet, which follows from the two numbers already in `Params`, so no new parameter
was needed. The same idea gave the third and final version of the grab: keep the center
of mass on the line from the hold through where it is now, at `swing_length` from the
hands:

```rust
{{#include ../../crates/cc-sim/src/sim.rs:attach}}
```

If the hands meet the hold at full reach, nothing moves at all. If the hold is closer
(the arm would be bent), the body drops along the line until the arm is straight, which
is what a real catch looks like. A center of mass 0.5 m below the shoulder is never
closer to a hold above the shoulder than about 0.5 m, so the direction is always well
defined.

### Keeping only the swing

`attach` keeps the part of the velocity along the swing, $\omega = (v_x\cos\theta +
v_y\sin\theta)/L$, and drops the part along the arm: the arm (or the rope) takes it.
Then it clamps ω to what a grip can hold. A swing that reaches `max_swing_angle` has, at
angle θ, the speed $\sqrt{2gL(\cos\theta - \cos\theta_{max})}$, by conservation of
energy. Faster than that, the hands slide on the hold and the extra speed is lost.

That clamp came from the bars course, below. Without it, a runner who catches a bar at
7 m/s gets a swing that slams into the 80° stop, which is unphysical and also made the
course impossible to design: a swing that big carries you past everything.

## Ropes

A rope uses all of the above with one difference: the grip is not zero. `hang_pose` puts
the hands wherever the rope crosses the line from the anchor through the center of mass,
`(d − swing_length)` from the anchor, clamped to the rope's length. Jumping to a rope at
speed, the hands take it near the bottom and the run's speed becomes the swing:

```rust
{{#include ../../crates/cc-sim/tests/cells.rs:rope_cells}}
```

`jump_to_a_rope` checks the grip and that the swing goes forward, and that ωL matches
the velocity along the swing from the tick before the grab within 15 cm/s (that tick's
air control and gravity change it a little before the grab sees it).

`swing_on_a_rope` builds a swing, stops pumping, and times one period between two
upward crossings of the vertical: 4.975 s. A pendulum's period grows with its
amplitude, $T \approx T_0(1 + \theta_0^2/16)$; with $L = 5.97$ m the small-angle period
$T_0 = 2\pi\sqrt{L/g}$ is 4.900 s, and at the measured amplitude of 0.60 rad the
correction gives 5.010 s. The simulator is 0.7% under it, because drag shrinks the swing
during the period and a smaller swing is faster. The test allows 2%.

`release_a_rope` lets go on each of 600 ticks and checks two things: that the velocity
at the release is exactly the swing's (it compares against the same tick stepped while
holding on, bit for bit), and that letting go on the way up flies that way, at least
2 m forward or 1 m back. The farthest flights measured are 2.93 m forward and 1.68 m
back; back is shorter because D is still held at the release, so the last tick of
pumping pushes forward.

## The lache

`lache` is the test that found both placement bugs. Two bars 2.2 m apart are out of a
hand's reach of each other, since $2r\sin\theta \le 2$ m even at the 80° stop. The test
pumps on the first bar, then tries letting go on each of 360 ticks, flies with D held,
and presses Q as soon as the second bar is in reach. It asserts that at least one
release catches the second bar, and that none that flies backward does. With the final
rules, 55 of the 360 releases catch it and 184 fly backward.

Its first runs failed on the backward condition, which is how the two placement bugs
showed up. The first failure was a release at the forward turnaround. Its velocity was
−0.005 m/s, technically backward, and it caught the second bar by teleporting the body
(the shoulder version of the grab). The second was the same release caught by the feet
version, and it showed that the release itself had moved the shoulder 1.2 m. With both
fixed, a release at the turnaround can still drop onto the second bar, which is
legitimate, so the test accepts a catch from any release faster than −0.1 m/s backward,
the speed at a turnaround.

## Teaching the autopilot to hang

The golden tapes are written by the autopilot of Chapter 6, a greedy policy that holds
RIGHT and presses a button only when a one-decision look-ahead says it must. To write
tapes for these courses, it had to learn three things: to hold on, to take holds, and to
let go.

### A base input that holds on

```rust
{{#include ../../crates/cc-solve/src/policy.rs:base_input}}
```

The base input is what the policy does when nothing needs deciding, and it now includes
the habits of a hanging body. Hold on with the hand that holds. Take a bar or rope ahead
the moment it is in reach. On monkey bars, take the next bar with the free hand when it
can. At the top of a wall run, catch the lip. And don't brace above a trampoline
(Chapter 12). These are reflexes, not decisions: a player does them without thinking,
and the look-ahead would waste its single decision on them otherwise.

The decisions are now a small enum (since Step 5 in `cc-solve`, with the base input,
because the solver decides with the same choices; Chapter 14):

```rust
{{#include ../../crates/cc-solve/src/policy.rs:choice}}
```

### One decision at a time

The autopilot judges a decision by a rollout: take it, follow the base input for up to
900 ticks, and see whether the runner covers the next 9 meters on the ground. That
breaks on a lache. Letting go of the first bar is good only if the second bar is then
caught *and later let go of*, and the base input never lets go. Every release from the
first bar looked like a fall into the pit, or an endless hang from the second, and the
autopilot hung from the first bar until the 10-minute limit.

The fix was to change what counts as success: catching a hold ahead of the one you
started on is progress enough, and letting go of it is the next decision, judged from
there. One line of `rollout`:

```rust
{{#include ../../crates/cc-cli/src/autopilot.rs:rollout}}
```

Progress is measured from the hold for a hanging state, from the feet otherwise. On the
three old courses nothing hangs, so the change can't alter their tapes, and it didn't.

### The bars course

The sample course took six versions, each found by running the autopilot and reading
its trace:

1. **Stuck on the last monkey bar.** The landing was 2 m beyond the last bar, farther
   than any release could carry. Moved to 0.55 m.
2. **Still stuck.** Every release now landed, but the look-ahead's 9 m included the
   lache's pit, which needs a jump of its own, and a rollout makes only one decision.
   The old courses keep obstacles that need decisions about 9 m apart, too. The run-up
   to the lache was lengthened to 12.7 m.
3. **A lache that wasn't.** The runner jumped from the edge, flew past the first lache
   bar, and caught the second directly: a running jump covers about 6 m. The bars were
   raised and moved so that only the first is in reach of a jump.
4. **Out of reach entirely.** The ground before the lache is at −0.5 m, so bars at
   3.1 m were 3.6 m above it; no jump gets there. They went to 2.6 m.
5. **The jump to the landing.** Catching the first bar at 7 m/s built a swing so big
   that letting go of it reached the landing directly. The landing was moved out, and
   then the runner was stuck on the second bar, because a pumped swing can't throw you
   as far as a running one. No position of the landing needed the second bar and allowed
   reaching it: the cap on the grab's swing came from here.
6. **Final.** With the cap, the landing 2.6 m past the second bar works.

The final run:

```text
  tick    t (s)       x       y      vx      vy  mode                     input          events
   379    3.158  20.687   0.010   7.000   4.118  Airborne                 RIGHT|JUMP|DOWN JUMPED
   398    3.317  21.825   0.501   4.939   0.154  Hanging { hold: 1, ... } RIGHT|GRAB_R   GRABBED
   413    3.442  22.277   0.510   3.923  -0.366  Hanging { hold: 2, ... } RIGHT|GRAB_L|GRAB_R GRABBED
   437    3.642  23.013   0.512   3.139  -0.312  Hanging { hold: 3, ... } RIGHT|GRAB_L|GRAB_R GRABBED
   466    3.883  23.734   0.515   2.559  -0.285  Hanging { hold: 4, ... } RIGHT|GRAB_L|GRAB_R GRABBED
   501    4.175  24.474   0.516   2.144  -0.249  Hanging { hold: 5, ... } RIGHT|GRAB_L|GRAB_R GRABBED
   588    4.900  25.799   0.927   0.439   0.429  Airborne                 RIGHT          RELEASED
   658    5.483  26.745  -0.500   2.772   0.000  Running                  RIGHT|DOWN     LANDED
   878    7.317  38.702  -0.490   7.000   4.118  Airborne                 RIGHT|JUMP|DOWN JUMPED
   913    7.608  40.573   0.238   4.817  -0.871  Hanging { hold: 6, ... } RIGHT|GRAB_R   GRABBED
   986    8.217  42.441   1.282   0.437   1.507  Airborne                 RIGHT          RELEASED
  1029    8.575  41.675   0.932   1.907  -1.972  Hanging { hold: 7, ... } RIGHT|DOWN|GRAB_R GRABBED
  1139    9.492  44.772   1.094   0.457   1.035  Airborne                 RIGHT          RELEASED
  1221   10.175  46.030  -0.500   3.190   0.000  Running                  RIGHT|DOWN     LANDED
  1542   12.850  64.045  -0.500   7.000   0.000  Finished                 RIGHT          FINISHED
```

(The `Hanging` fields are shortened here; the real trace prints them all.) The runner
catches the second monkey bar, hold 1, at 7 m/s. The capped swing then carries it across
the remaining four bars in 0.86 s, the hands alternating as the keys show, and it lets
go of the last bar 0.7 s later. On the lache it catches bar 6 at tick 913, lets go 73
ticks later at the top of the swing, catches bar 7 at tick 1029, 0.36 s into the flight,
and lets go again to land.

![Crossing the monkey bars, 0.3 s after catching the second bar: hanging by the left hand (Q) from the third, swinging forward. The green prediction is the swing if the runner holds on; the yellow one is "let go now", landing on the far side of the pit. The bars run across the lane, seen almost end-on.](../images/screens/ch11_monkey_bars.png)

The rope course is simpler, because a rope has one decision: when to let go.

```ron
{{#include ../../assets/courses/rope.course.ron}}
```

```text
  tick    t (s)       x       y      vx      vy  mode                     input          events
   379    3.158  20.687   0.010   7.000   4.118  Airborne                 RIGHT|JUMP|DOWN JUMPED
   412    3.433  22.553   0.762   6.875  -0.456  Hanging { hold: 0, ... } RIGHT|GRAB_R   GRABBED
   578    4.817  28.100   3.728   0.469   0.833  Airborne                 RIGHT          RELEASED
   693    5.775  30.402   0.000   4.302   0.000  Running                  RIGHT|DOWN     LANDED|BRACED
  1036    8.633  50.058   0.000   7.000   0.000  Finished                 RIGHT          FINISHED
```

The runner catches the rope 4.35 m below its anchor, near the bottom, swings out over
the pit on the run's momentum alone, and lets go 1.4 s later, 3.7 m up, to land braced
on the far side, which starts 9.5 m from the edge it jumped from.

![Swinging on the rope over the pit, hanging by E. The figure lies along the rope at the simulator's angle; the yellow "let go now" prediction lands on the far platform.](../images/screens/ch11_rope.png)

## The view follows the angle

The game draws a hanging figure on the line from its feet to its hands, at exactly the
simulator's angle, interpolated between the last two ticks like the position. A raised
pair of arms, hidden the rest of the time, puts the hands on the hold. A rope's pivot
turns to the same angle while someone holds it; when nobody does, the view lets it fall
back to vertical smoothly, for looks only, since the referee considers a free rope
straight:

```rust
{{#include ../../crates/cc-game/src/view.rs:swing_ropes}}
```

The debug view draws the arm's reach as a circle around the shoulder, green with a line
to the hold or ledge when something is in reach, and while hanging its second
prediction is "let go now" instead of "jump now":

```rust
{{#include ../../crates/cc-game/src/debug.rs:draw_reach}}
```

## How it was built

Holds and the pendulum were written together, after the ledges of Chapter 10. The
hanging tick was first tested by a probe, not a test. The probe jumped to a bar, held E,
pumped with D, and printed the angle every 20 ticks and the tick at which the next bar
came into reach. Its first two versions had bugs of their own: they pressed E at the
first tick and let the buffer expire before the bar was in reach, then let go of E after
grabbing. Both were the probe's input logic, and the third version printed the first
useful number, the reach at 0.414 rad.

The tuning followed, as the table above shows. Once the shape of the drag was right, the
numbers came from the formula rather than from trial.

The cell tests went in next. On their first run 31 of the 36 passed, and most of what
failed, then and in the next two rounds, was the tests' own doing: the wall test of
Chapter 10 stopped before it stepped; the monkey-bar test counted a grab made before it
started watching; two rope tests asked `run_until` for more than its 10-second limit;
the rope release test compared a release with D held against a swing pumped without it;
and the lache test let backward releases fly off the start of the ground and fall below
the kill plane, which its helper didn't count as an end, and classified releases by
their angular speed before the tick, which flips sign at the turnaround. With those
fixed, the lache test still failed, and that was the referee, twice, as told above.

The autopilot changes and the sample courses came last, and the courses are where the
cap on the grab's swing came from: no test had made the swing from a running catch big
enough to matter.

## Common pitfalls

- **Holding both keys on monkey bars.** A held key doesn't grab; the free hand needs a
  fresh press for every bar. Release and press, alternately.
- **Pumping against the swing.** A push against the motion does nothing (it doesn't
  slow you either). Push the way you are going, or alternate A and D in time.
- **Expecting to reach the next bar from a hang.** Reach needs a swing:
  $d \le 2r\sin\theta$. Bars 1 m apart need 30°.
- **Letting go at the bottom of the swing.** The speed is highest there, but it is
  horizontal; you fly lowest and land soonest. Let go on the way up.
- **Designing a pit wider than a swing can cross.** The farthest a pumped bar swing
  throws you is under 3 m past the bar; `cc-cli autopilot` will tell you if a course is
  impossible for it, though not why.

## Summary

- A hanging body is a pendulum about its hold. Only the hold, hand, grip, angle and
  angular speed are stored; hands, shoulder, feet and center of mass are derived.
- `sinf`, `cosf` and `atan2f` come from `libm`, so a swing computes the same bits on
  every platform; the lint keeps `std`'s versions out.
- Pumping pushes only along the motion; quadratic drag caps the swing at
  $\sqrt{3a/(4cg)}$, about 0.87 rad, while letting small swings grow at full speed.
- Monkey bars need a swing: the free hand reaches a bar $d$ away when $d \le
  2r\sin\theta$. The rule emerges from "reach from the shoulder", and a test checks it
  on every tick.
- Grabs and releases keep the center of mass continuous; a grab keeps only the
  velocity along the swing, capped at what reaches `max_swing_angle`.
- The autopilot holds on, takes holds and switches hands as reflexes, and counts a
  hold caught ahead as success, so a lache is two decisions taken one at a time.

## Exercises

1. Make pumping work against the motion too, as a brake, and find how long it takes to
   stop a full swing with A held.
   *Hint:* drop the `f32::from(dir) * omega >= 0.0` condition in `hang`, and time from
   1.0 rad to below 0.05 rad.
2. Add a "giant swing" bar where `max_swing_angle` is lifted to π, so the body can loop
   over the bar. What has to change in the model, and in the box used for collision?
   *Hint:* `Params::check` refuses angles past a quarter turn for a reason: the box at
   the feet stops being a body when the feet are above the hands.
3. Measure how far apart two lache bars can be for the autopilot to cross them, by
   editing the bars course and running `cc-cli autopilot bars`.
   *Hint:* the swing a grab can keep is capped, so the answer is set by
   `max_swing_angle` and `swing_length`, not by the run-up.
4. Write the pendulum test for a bar instead of a rope, and explain why a bar's period
   doesn't depend on where you hold it.
   *Hint:* on a bar the grip is always zero, so $L$ is `swing_length` and
   $T_0 = 2\pi\sqrt{1.5/9.81} = 2.46$ s, the number `cc-cli params` prints.
