# Chapter 11 · Bars, Ropes and the Lache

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
  and the formula $d \le 2r\sin\theta$ that says when, with $r$ the arm's reach;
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

Reach is measured from the shoulder, as for ledges (`crates/cc-sim/src/sim.rs`):

```rust
/// The nearest hold (bar or rope) within arm_reach of the shoulder, above it, other
/// than the one held now, where the body can hang clear of every solid.
pub fn hold_in_reach(track: &Track, s: &SimState) -> Option<u16> {
    let p = &track.params;
    let (sx, sy) = s.shoulder(track);
    let held = match s.mode {
        Mode::Hanging { hold, .. } => Some(hold),
        _ => None,
    };
    let reach2 = p.arm_reach * p.arm_reach;
    track
        .holds
        .iter()
        .zip(0u16..)
        .filter(|&(h, i)| Some(i) != held && h.y > sy)
        .filter_map(|(h, i)| {
            // The hold's nearest point: the bar, or the rope hanging straight down.
            let gy = sy.clamp(h.y - h.length, h.y);
            let (dx, dy) = (h.x - sx, gy - sy);
            let d2 = dx * dx + dy * dy;
            (d2 <= reach2).then_some((i, d2))
        })
        .filter(|&(i, _)| {
            let pose = hang_pose(track, s, i);
            !track.overlaps(pose.x, pose.y, p.body_height)
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(i, _)| i)
}
```

A hold is in reach if its nearest point is within `arm_reach` of the shoulder and above
it. For a bar the nearest point is the bar; for a rope it is the point of the rope at
the shoulder's height, clamped to the rope's ends. A hold the body is already holding
doesn't count, and neither does one it couldn't hang from without its feet in a solid.
Among the rest, the nearest wins; `min_by` keeps the first of equals, so ties are broken
by the order of the pieces, which is deterministic.

The function returns a `u16`, the index stored in `Mode::Hanging`. The iterator zips the
holds with `0u16..`, so the index is a `u16` from the start, with no cast; validation
rejects a course with more than 65,535 holds, so the range never runs out.

## A body that hangs is a pendulum

### The state

The `Hanging` mode stores five things (Chapter 10): the hold, the hand, the grip (how
far down a rope the hands are; zero on a bar), the angle of the body from straight down
and its angular speed. Everything else is derived, as distances along the line at that
angle: the hands are at the grip, the shoulder `arm_reach` (0.7 m) beyond the hands,
the center of mass `swing_length` (1.2 m) beyond them, and the feet `overhead_reach`
(2.1 m) beyond them. One helper computes all of them:

```rust
/// The point `dist` m from a hold's anchor along a line at `angle` from straight down.
fn along(h: Hold, dist: f32, angle: f32) -> (f32, f32) {
    (h.x + dist * sinf(angle), h.y - dist * cosf(angle))
}
```

The body's box is still upright at the feet, because the referee only has boxes: a
swinging body is checked for collision as a standing body at the feet's position. That
approximation costs little. The feet are what touch things (a pendulum hangs its feet
lowest), and the game draws the figure along the line, not as a box (see the end of the
chapter).

### One tick on a hold

```rust
/// One tick on a bar or a rope: a pendulum about the hold, θ'' = −(g/L)·sin θ, pumped
/// by A/D and slowed by air drag. L is the distance from the anchor to the center of
/// mass: the grip plus swing_length.
fn hang(track: &Track, s: &mut SimState, input: Input, dir: i8) {
    let p = &track.params;
    let Mode::Hanging {
        hold,
        hand,
        grip,
        angle,
        omega,
    } = s.mode
    else {
        unreachable!("hang() needs a hanging body")
    };
    let h = track.holds[usize::from(hold)];
    let len = grip + p.swing_length;
    // A push works along the way the body already swings (or from rest), like
    // kicking your legs on a swing.
    let push = if dir != 0 && f32::from(dir) * omega >= 0.0 {
        f32::from(dir) * p.pump_accel
    } else {
        0.0
    };
    let drag = p.swing_drag * omega * omega.abs();
    let alpha = (push - p.gravity * sinf(angle)) / len - drag;
    let mut omega = omega + alpha * DT;
    let mut next = angle + omega * DT;
    if next.abs() > p.max_swing_angle {
        next = next.clamp(-p.max_swing_angle, p.max_swing_angle);
        omega = 0.0;
    }
    let (x, y) = along(h, grip + p.overhead_reach(), next);
    if track.overlaps(x, y, p.body_height) {
        // The feet would swing into something: the swing stops where it is.
        next = angle;
        omega = 0.0;
        s.events |= Events::BLOCKED;
    } else {
        (s.x, s.y) = (x, y);
    }
    s.mode = Mode::Hanging {
        hold,
        hand,
        grip,
        angle: next,
        omega,
    };
    // The velocity of the center of mass, along the swing.
    s.vx = omega * len * cosf(next);
    s.vy = omega * len * sinf(next);
    s.jump_buffer = s.jump_buffer.saturating_sub(1);
    s.bracing = false;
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
IEEE 754 doesn't require those to agree to the last bit (*Bevy Beyond Games*, Volume 2,
Chapter 11, found `libm` and Apple's math library disagreeing in the last bits of some
results). A pendulum feeds its angle back into itself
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
about eight. The same probe on today's shorter swing (`swing_length` 1.2 m instead of
1.5 m) still measures 0.40 rad after two seconds and 1.03 rad after fourteen: as the
formula says, the amplitude doesn't depend on the length.

The rope column also shows something the formula predicts. The amplitude doesn't
depend on $L$, but the speed does: at the same angle, a rope held 4 m down, a pendulum
over 5 m long, moves its rider about twice as fast as a bar, so the same pumping throws
you more than twice as far. That is how ropes are on real courses.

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

With $r = 0.7$ m, $2r = 1.4$ m: bars 0.6 m apart need $\sin\theta \ge 0.43$, a swing of
25°, and the bars course's 0.75 m need 32°. Nobody wrote this rule into the code. It
follows from the two rules that are there, "reach is `arm_reach` from the shoulder" and
"a hanging body is a straight line from the hand", and the Swing × Bars test in
`crates/cc-sim/tests/cells.rs` checks it on every tick. It comes after `jump_to_a_bar`
(Jump × Bars): a bar at 2.7 m is out of reach standing, where the hands reach 2.1 m,
and in reach at the top of a jump; one at 3.2 m is out of reach either way.

```rust
#[test]
fn jump_to_a_bar() {
    // Jump to bring a hand within arm_reach of a bar, and press Q or E to hang from
    // it. Standing, the hands reach 2.1 m; at the top of a jump, about 3.0 m.
    let p = Params::EARTH;
    for (y, reaches) in [(2.7, true), (3.2, false)] {
        let t = track(vec![ground(0.0, 50.0, 0.0), bars(1.0, y, 0.8, 1)]);
        // Standing is not enough.
        let mut s = SimState::spawn(&t);
        let e = run_until(&t, &mut s, |_| Input::GRAB_R, |s| s.tick >= 30);
        assert!(!e.has(Events::GRABBED));
        let mut s = SimState::spawn(&t);
        step(&t, &mut s, Input::JUMP);
        let input = |s: &SimState| grab_when_in_reach(&t, s, Input::NONE);
        run_until(&t, &mut s, input, |s| {
            attached(s) || s.mode == Mode::Running
        });
        assert_eq!(attached(&s), reaches, "bar at {y} m");
        if reaches {
            // Straight below the bar: the feet hang overhead_reach below it.
            assert_eq!(swing(&s).0, 0.0);
            assert!((s.y - (y - p.overhead_reach())).abs() < 1e-5);
        }
    }
}

#[test]
fn monkey_bars() {
    // Monkey bars: the free hand reaches the next bar only from a swing,
    // d ≤ 2·arm_reach·sin θ.
    let p = Params::EARTH;
    let d = 0.6;
    let t = track(vec![ground(0.0, 50.0, 0.0), bars(1.0, 2.7, d, 5)]);
    let mut s = hang_from(&t);
    assert_eq!(
        hold_in_reach(&t, &s),
        None,
        "hanging still, the next bar is too far"
    );
    // Pump with D, hold on with the holding hand, and press the free hand's key
    // whenever the next bar is in its reach.
    // (`run_until` checks before stepping, so skip the grab that hang_from saw.)
    step(&t, &mut s, Input::GRAB_R);
    let mut hands = vec![Hand::Right];
    let mut checked = 0;
    let input = |s: &SimState| {
        let Mode::Hanging {
            hold, hand, angle, ..
        } = s.mode
        else {
            return Input::RIGHT;
        };
        let next = hold_in_reach(&t, s).filter(|&i| i > hold);
        let formula = 2.0 * p.arm_reach * libm::sinf(angle) - d;
        if formula.abs() > 1e-3 {
            assert_eq!(next.is_some(), formula > 0.0, "angle {angle}");
            checked += 1;
        }
        let free = hand.other();
        if next.is_some() && !s.prev_input.has(free.key()) {
            Input::RIGHT | hand.key() | free.key()
        } else {
            Input::RIGHT | hand.key()
        }
    };
    let on_last = |s: &SimState| matches!(s.mode, Mode::Hanging { hold: 4, .. });
    let log = |s: &SimState| {
        if s.events.has(Events::GRABBED)
            && let Mode::Hanging { hand, .. } = s.mode
        {
            hands.push(hand);
        }
        on_last(s)
    };
    run_until(&t, &mut s, input, log);
    assert!(checked > 100);
    use Hand::{Left as L, Right as R};
    assert_eq!(hands, [R, L, R, L, R], "hands alternate");
}

/// Pump on hold 0 with D for `ticks`, holding E.
fn pumped(t: &Track, ticks: u32) -> SimState {
    let mut s = hang_from(t);
    let hold_on = Input::RIGHT | Input::GRAB_R;
    run_until(t, &mut s, |_| hold_on, |s| s.tick >= ticks);
    s
}

/// From a swing, let go at once and fly with D held, pressing Q when a hold comes
/// within reach. Returns the state when the body hangs again or lands.
fn let_go(t: &Track, from: &SimState) -> SimState {
    let mut s = from.clone();
    step(t, &mut s, Input::RIGHT);
    assert!(s.events.has(Events::RELEASED));
    let input = |s: &SimState| {
        let reach = hold_in_reach(t, s).is_some();
        if attached(s) || reach {
            Input::RIGHT | Input::GRAB_L
        } else {
            Input::RIGHT
        }
    };
    let done = |s: &SimState| attached(s) || s.mode.is_grounded() || s.mode.is_final();
    run_until(t, &mut s, input, done);
    s
}

#[test]
fn lache() {
    // Lache: fly on with the swing's tangential velocity and grab the next bar within
    // reach. Two bars 1.9 m apart, out of reach of each other's swing.
    let t = track(vec![ground(-20.0, 50.0, 0.0), bars(1.0, 2.7, 1.9, 2)]);
    let mut s = pumped(&t, 900);
    let hold_on = Input::RIGHT | Input::GRAB_R;
    let mut forward = 0;
    let mut backward = 0;
    for _ in 0..360 {
        // Releasing flies on with the swing's velocity, as computed by the same tick
        // holding on.
        let mut held = s.clone();
        step(&t, &mut held, hold_on);
        let mut flying = s.clone();
        step(&t, &mut flying, Input::RIGHT);
        assert_eq!((flying.vx, flying.vy), (held.vx, held.vy));
        assert_eq!(flying.mode, Mode::Airborne);

        let end = let_go(&t, &s);
        let caught = matches!(end.mode, Mode::Hanging { hold: 1, .. });
        if caught {
            // (Near the turnaround the speed is about zero either way.)
            assert!(
                flying.vx > -0.1,
                "caught after letting go on a backswing: {flying:?} {end:?}"
            );
            forward += 1;
        } else if flying.vx < -0.1 {
            backward += 1;
        }
        step(&t, &mut s, hold_on);
    }
    assert!(forward > 0, "no release reaches the second bar");
    assert!(backward > 0);
}

/// Let go of a hold over low ground and land, bracing in the air if asked.
fn drop_from(t: &Track, hanging: &SimState, brace: bool) -> (SimState, Events) {
    let mut s = hanging.clone();
    step(t, &mut s, Input::NONE);
    assert!(s.events.has(Events::RELEASED));
    let input = |_: &SimState| if brace { Input::DOWN } else { Input::NONE };
    let e = run_until(t, &mut s, input, |s| s.events.has(Events::LANDED));
    (s, e)
}

/// Dropping from a hold: landing faster than hard_landing_speed without a brace is a
/// stumble.
fn check_drop_rule(t: &Track, hanging: &SimState) {
    let (s, e) = drop_from(t, hanging, false);
    assert!(e.has(Events::HARD_LANDING), "{e:?}");
    assert!(matches!(s.mode, Mode::Stumbling { .. }));
    let (s, e) = drop_from(t, hanging, true);
    assert!(
        e.has(Events::BRACED) && !e.has(Events::HARD_LANDING),
        "{e:?}"
    );
    assert_eq!(s.mode, Mode::Running);
}

#[test]
fn brace_after_the_bars() {
    // Dropping from the bars: same rule as ground. A bar 2.7 m above a ledge, over
    // ground 3 m lower: the feet hang 0.6 m above the ledge's height, 3.6 m above
    // the ground.
    let t = track(vec![
        ground(0.0, 1.3, 0.0),
        ground(1.3, 60.0, -3.0),
        bars(1.0, 2.7, 0.8, 1),
    ]);
    let mut s = hang_from(&t);
    // Swing forward, out over the low ground.
    run_until(
        &t,
        &mut s,
        |_| Input::RIGHT | Input::GRAB_R,
        |s| s.x - HALF > 1.3,
    );
    check_drop_rule(&t, &s);
}
```

`monkey_bars` hangs from the first of five bars 0.6 m apart, asserts that the next is
out of reach, and then pumps with D while holding on. On every tick it compares the
referee's answer (`hold_in_reach` returns the next bar) with the formula
($2r\sin\theta - d > 0$), skipping the ticks within a millimeter of the boundary, where
the formula's real numbers and the referee's `f32`s may round differently. On the
current numbers it checks 536 ticks and never disagrees. The probe that preceded it,
with the arm of the time (1 m) and bars 0.8 m apart, found the first reach at
θ = 0.414 rad, on the first tick past where the formula puts it
($\arcsin 0.4 = 0.412$).

The switch itself is in the second half of `hang`:

```rust
// The free hand takes the nearest other hold in reach: hand over hand. Letting go
// of the holding key with no other hold taken is a release: the body flies off
// with the swing's velocity.
let free = hand.other();
if s.wants_grab(free, input)
    && let Some(i) = hold_in_reach(track, s)
{
    attach(track, s, i, free);
} else if !input.has(hand.key()) {
    let_go(track, s);
    s.events |= Events::RELEASED;
}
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
hold is ill-conditioned when the two are close, and a body 2.4 m long from hands to feet
(as it was then) continued along a badly defined direction goes anywhere.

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
/// Height of the center of mass above the feet, standing, m: the hands are
/// overhead_reach above the feet and swing_length above the center of mass.
fn com_height(p: &Params) -> f32 {
    p.overhead_reach() - p.swing_length
}

/// Leave a hold and fly. The body stands upright again around its center of mass, so
/// the flight starts where the swing left off; the velocity is already the center of
/// mass's. If there is no room upright, the feet stay where they are.
fn let_go(track: &Track, s: &mut SimState) {
    let p = &track.params;
    if matches!(s.mode, Mode::Hanging { .. }) {
        let (cx, cy) = s.center_of_mass(track);
        let feet = (cx, cy - com_height(p));
        if !track.overlaps(feet.0, feet.1, p.body_height) {
            (s.x, s.y) = feet;
        }
    }
    s.mode = Mode::Airborne;
    s.coyote = 0;
}
```

The center of mass of an upright body is `overhead_reach − swing_length` above the feet
(`com_height`), which follows from two numbers already in `Params`, so no new parameter
was needed. It is 2.1 − 1.2 = 0.9 m, at the hips, close to the 0.95 m of a real 1.7 m
body. In Step 3 it was 2.4 − 1.5, the same 0.9 m; when the arm was shortened after
Step 10, `swing_length` was shortened with it so that the center of mass stayed there,
and `body_numbers_are_plausible` (Chapter 2) now checks it. The same idea gave the third
and final version of the grab: keep the center of mass on the line from the hold through
where it is now, at `swing_length` from the hands:

```rust
/// Where the body hangs from a hold it grabs: the center of mass stays on the line
/// from the hold through where it is now, at swing_length from the hands, with the arm
/// straight. If the hands meet the hold at full reach, nothing moves; otherwise the
/// body drops (or rises) along that line until the arm is straight.
struct HangPose {
    grip: f32,
    angle: f32,
    x: f32,
    y: f32,
}

fn hang_pose(track: &Track, s: &SimState, i: u16) -> HangPose {
    let p = &track.params;
    let h = track.holds[usize::from(i)];
    let (cx, cy) = s.center_of_mass(track);
    let (dx, dy) = (cx - h.x, h.y - cy);
    let d = (dx * dx + dy * dy).sqrt();
    let angle = atan2f(dx, dy);
    // On a rope the hands take it wherever it passes the line; a bar has no length.
    let grip = (d - p.swing_length).clamp(0.0, h.length);
    let (x, y) = along(h, grip + p.overhead_reach(), angle);
    HangPose { grip, angle, x, y }
}

/// Take hold `i` with `hand`. Only the part of the velocity along the swing is kept;
/// the arm (or the rope) takes the rest. A grip holds no swing higher than
/// max_swing_angle: the speed beyond that is lost as the hands slide on the hold.
fn attach(track: &Track, s: &mut SimState, i: u16, hand: Hand) {
    let p = &track.params;
    let pose = hang_pose(track, s, i);
    let len = pose.grip + p.swing_length;
    let (sin, cos) = (sinf(pose.angle), cosf(pose.angle));
    // Energy: a swing that reaches max_swing_angle has v² = 2gL(cos θ − cos θmax) here.
    let room = 2.0 * p.gravity * len * (cos - cosf(p.max_swing_angle));
    let fastest = room.max(0.0).sqrt() / len;
    let omega = ((s.vx * cos + s.vy * sin) / len).clamp(-fastest, fastest);
    s.mode = Mode::Hanging {
        hold: i,
        hand,
        grip: pose.grip,
        angle: pose.angle,
        omega,
    };
    (s.x, s.y) = (pose.x, pose.y);
    (s.vx, s.vy) = (omega * len * cos, omega * len * sin);
    s.grab_buffer[hand.index()] = 0;
    s.jump_buffer = 0;
    s.coyote = 0;
    s.bracing = false;
    s.events |= Events::GRABBED;
}
```

`hang_pose` computes the pose and `attach` applies it. If the hands meet the hold at
full reach, nothing moves at all. If the hold is closer (the arm would be bent), the
body drops along the line until the arm is straight, which is what a real catch looks
like. An upright body's center of mass is 0.5 m below its shoulder, so a hold above
the shoulder is never closer to it than 0.5 m, and the direction `atan2f` measures is
well defined.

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
#[test]
fn jump_to_a_rope() {
    // Jump to bring a hand within arm_reach of the rope; the run's speed starts the
    // swing.
    let p = Params::EARTH;
    let t = track(vec![ground(0.0, 50.0, 0.0), rope(12.0, 7.0, 4.5)]);
    let mut s = SimState::spawn(&t);
    run_until(&t, &mut s, right, |s| s.x >= 10.0);
    step(&t, &mut s, RIGHT_JUMP);
    let mut before = s.clone();
    let input = |s: &SimState| grab_when_in_reach(&t, s, Input::RIGHT);
    run_until(&t, &mut s, input, |s| {
        if !attached(s) {
            before = s.clone();
        }
        attached(s)
    });
    let Mode::Hanging {
        grip, angle, omega, ..
    } = s.mode
    else {
        panic!("{s:?}")
    };
    assert!(
        grip > 0.0 && grip < 4.5,
        "holding the rope below its anchor: {grip}"
    );
    assert!(omega > 0.0, "swinging forward");
    // The part of the velocity along the swing is kept. (`before` is the state before
    // the grab's tick; that tick's air control and gravity change it a little.)
    let len = grip + p.swing_length;
    let along = before.vx * libm::cosf(angle) + before.vy * libm::sinf(angle);
    assert!(
        (omega * len - along).abs() < 0.15,
        "{} vs {along}",
        omega * len
    );
}

#[test]
fn swing_on_a_rope() {
    // Pendulum θ'' = −(g/L)·sin θ; letting go drops you.
    let p = Params::EARTH;
    let t = track_from(
        (12.0, 0.0),
        vec![ground(0.0, 50.0, 0.0), rope(12.0, 7.0, 4.5)],
    );
    let mut s = hang_from(&t);
    // Build a swing, then hold on without pumping and time it.
    let pump = Input::RIGHT | Input::GRAB_R;
    run_until(&t, &mut s, |_| pump, |s| s.tick >= 1000);
    let Mode::Hanging { grip, .. } = s.mode else {
        panic!()
    };
    let len = grip + p.swing_length;
    let mut crossings = Vec::new();
    let mut amplitude = 0.0f32;
    let mut prev = swing(&s).0;
    run_until(
        &t,
        &mut s,
        |_| Input::GRAB_R,
        |s| {
            let (angle, _) = swing(s);
            amplitude = amplitude.max(angle.abs());
            if prev < 0.0 && angle >= 0.0 {
                crossings.push(s.tick);
            }
            prev = angle;
            crossings.len() == 2
        },
    );
    let period = (crossings[1] - crossings[0]) as f32 / TICK_HZ as f32;
    let small = 2.0 * std::f32::consts::PI * (len / p.gravity).sqrt();
    // The period of a pendulum grows with the amplitude: T ≈ T₀·(1 + θ₀²/16).
    let expected = small * (1.0 + amplitude * amplitude / 16.0);
    assert!(amplitude > 0.3, "{amplitude}");
    assert!(
        (period - expected).abs() / expected < 0.02,
        "{period} s vs {expected} s"
    );
    // Letting go drops you.
    step(&t, &mut s, Input::NONE);
    assert!(s.events.has(Events::RELEASED));
    assert_eq!(s.mode, Mode::Airborne);
}

#[test]
fn release_a_rope() {
    // Fly off with the rope's tangential velocity.
    let t = track_from(
        (12.0, 0.0),
        vec![ground(0.0, 80.0, 0.0), rope(12.0, 7.0, 4.5)],
    );
    let mut s = hang_from(&t);
    let pump = Input::RIGHT | Input::GRAB_R;
    run_until(&t, &mut s, |_| pump, |s| s.tick >= 1000);
    let mut longest_forward = 0.0f32;
    let mut longest_backward = 0.0f32;
    for _ in 0..600 {
        let (angle, omega) = swing(&s);
        let mut held = s.clone();
        step(&t, &mut held, pump);
        let mut flying = s.clone();
        step(&t, &mut flying, Input::RIGHT);
        assert_eq!((flying.vx, flying.vy), (held.vx, held.vy));
        let x0 = flying.x;
        run_until(&t, &mut flying, none, |s| s.mode.is_grounded());
        let flight = flying.x - x0;
        if omega > 0.0 && angle > 0.0 {
            longest_forward = longest_forward.max(flight);
        } else if omega < 0.0 && angle < 0.0 {
            longest_backward = longest_backward.min(flight);
        }
        step(&t, &mut s, pump);
    }
    // Let go on the way up, forward or back, and you fly that way.
    assert!(longest_forward > 2.0, "{longest_forward}");
    assert!(longest_backward < -1.0, "{longest_backward}");
}

#[test]
fn brace_after_the_rope() {
    // Dropping from the rope: same rule as ground. The rope hangs over ground 3 m
    // below the take-off.
    let t = track(vec![
        ground(0.0, 11.0, 0.0),
        ground(11.0, 60.0, -3.0),
        rope(12.0, 7.0, 4.5),
    ]);
    let mut s = SimState::spawn(&t);
    run_until(&t, &mut s, right, |s| s.x >= 10.0);
    step(&t, &mut s, RIGHT_JUMP);
    let input = |s: &SimState| grab_when_in_reach(&t, s, Input::RIGHT);
    run_until(&t, &mut s, input, attached);
    run_until(&t, &mut s, |_| Input::GRAB_R, |s| s.x - HALF > 11.5);
    check_drop_rule(&t, &s);
}
```

`jump_to_a_rope` checks the grip and that the swing goes forward, and that ωL matches
the velocity along the swing from the tick before the grab within 15 cm/s (that tick's
air control and gravity change it a little before the grab sees it).

`swing_on_a_rope` builds a swing, stops pumping, and times one period between two
forward crossings of the vertical: 4.842 s. A pendulum's period grows with its
amplitude, $T \approx T_0(1 + \theta_0^2/16)$; with $L = 5.66$ m (a grip of 4.46 m plus
`swing_length`) the small-angle period $T_0 = 2\pi\sqrt{L/g}$ is 4.771 s, and at the
measured amplitude of 0.60 rad the correction gives 4.878 s. The simulator is 0.7% under
it, because drag shrinks the swing during the period and a smaller swing is faster. The
test allows 2%.

`release_a_rope` lets go on each of 600 ticks and checks two things: that the velocity
at the release is exactly the swing's (it compares against the same tick stepped while
holding on, bit for bit), and that letting go on the way up flies that way: the
farthest release on the way up in front flies at least 2 m forward, and the farthest
behind at least 1 m back. The farthest flights measured are 3.06 m forward and 1.93 m
back. Back is shorter because D pushes only while the body swings forward, so a swing
pumped with D goes higher in front than behind.

## The lache

`lache` is the test that found both placement bugs. Two bars 1.9 m apart are far out of
a hand's reach of each other, since $2r\sin\theta \le 1.38$ m even at the 80° stop. The
test pumps on the first bar, then tries letting go on each of 360 ticks, flies with D
held, and presses Q as soon as the second bar is in reach. It asserts that at least one
release catches the second bar, and that none that flies backward does. With the
current rules and numbers, 49 of the 360 releases catch it and 134 fly backward. (In
Step 3 the bars were 2.2 m apart; the shorter swing of the revision after Step 10
carries no release that far, and 2.1 m is already too far.)

Its first runs failed on the backward condition, which is how the two placement bugs
showed up. The first failure was a release at the forward turnaround. Its velocity was
−0.005 m/s, technically backward, and it caught the second bar by teleporting the body
(the shoulder version of the grab). The second was the same release caught by the feet
version, and it showed that the release itself had moved the shoulder 1.2 m. With both
fixed, a release at the turnaround can still drop onto the second bar, which is
legitimate, so the test accepts a catch from any release that moves backward at less
than 0.1 m/s, the speed at a turnaround.

## Teaching the autopilot to hang

The golden tapes are written by the autopilot of Chapter 6, a greedy policy that holds
RIGHT and presses a button only when a one-decision look-ahead says it must. To write
tapes for these courses, it had to learn three things: to hold on, to take holds, and to
let go.

### A base input that holds on

```rust
/// What the policy holds when it has nothing to decide: RIGHT, and a brace while
/// falling. From Step 3 also: hold on with the hand that holds; take a bar or rope
/// ahead as soon as one is in reach; on monkey bars, the free hand takes the next bar
/// when it can; at the top of a wall run, catch the lip.
pub fn base_input(track: &Track, s: &SimState) -> Input {
    // A grab is a fresh press: a key held since the last tick grabs nothing new.
    let press = |hand: Hand| {
        if s.prev_input.has(hand.key()) {
            Input::NONE
        } else {
            hand.key()
        }
    };
    let ahead_of = |x: f32| {
        hold_in_reach(track, s).is_some_and(|i| track.holds[usize::from(i)].x > x)
    };
    match s.mode {
        Mode::Hanging { hold, hand, .. } => {
            let mut input = Input::RIGHT | hand.key();
            if ahead_of(track.holds[usize::from(hold)].x) {
                input |= press(hand.other());
            }
            input
        }
        Mode::Ledge { hand, .. } => Input::RIGHT | hand.key(),
        Mode::WallRun if ledge_in_reach(track, s).is_some() => {
            Input::RIGHT | press(Hand::Right)
        }
        Mode::Airborne => {
            // No brace above a trampoline: a brace stops the bounce.
            let mut input = if s.vy < 0.0 && !over_bed(track, s) {
                Input::RIGHT | Input::DOWN
            } else {
                Input::RIGHT
            };
            if ahead_of(s.x) {
                input |= press(Hand::Right);
            }
            input
        }
        _ => Input::RIGHT,
    }
}

/// How far ahead a slide is worth considering, m: a slide from full speed covers about
/// this much before it ends.
const SLIDE_AHEAD: f32 = 6.0;

/// How far ahead a cannonball is worth sliding under, m: the ball and the runner close
/// in on each other, so a ball is reached from farther away than a beam.
const BALL_AHEAD: f32 = 14.0;

/// A slide only slows a runner down, unless there is something to pass under: a solid
/// whose underside is between the feet and the head, starting within `SLIDE_AHEAD`,
/// or a cannonball in flight within `BALL_AHEAD`, low enough to hit a standing body.
pub fn something_to_slide_under(track: &Track, s: &SimState) -> bool {
    let head = s.y + track.params.body_height;
    let beam = track.solids.iter().any(|b| {
        b.x1 > s.x && b.x0 < s.x + SLIDE_AHEAD && b.y0 > s.y + 0.05 && b.y0 < head
    });
    beam || balls(track, s.tick).any(|b| {
        b.x + b.radius > s.x && b.x < s.x + BALL_AHEAD && b.y - b.radius < head
    })
}

/// Is there a trampoline bed under the feet?
pub fn over_bed(track: &Track, s: &SimState) -> bool {
    track.solids.iter().any(|b| {
        matches!(b.surface, Surface::Bed { .. })
            && (b.x0..=b.x1).contains(&s.x)
            && b.y1 <= s.y
    })
}
```

The base input (in `crates/cc-solve/src/policy.rs`) is what the policy does when
nothing needs deciding, and it now includes
the habits of a hanging body. Hold on with the hand that holds. Take a bar or rope ahead
the moment it is in reach. On monkey bars, take the next bar with the free hand when it
can. At the top of a wall run, catch the lip. And don't brace above a trampoline
(Chapter 12). These are reflexes, not decisions: a player does them without thinking,
and the look-ahead would waste its single decision on them otherwise.

The decisions are now a small enum (since Step 5 in `cc-solve`, with the base input,
because the solver decides with the same choices; Chapter 14):

```rust
/// A decision the policy can take instead of its base input.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Choice {
    /// Press JUMP on top of the base input.
    Jump,
    /// Press DOWN: a slide on the ground, a brace above a trampoline.
    Slide,
    /// Press E: take a hold or a ledge in reach.
    Grab,
    /// Let go of every hold.
    Release,
}

impl Choice {
    /// In the order they are tried.
    pub const ALL: [Choice; 4] =
        [Choice::Jump, Choice::Slide, Choice::Grab, Choice::Release];

    /// The button this choice presses; a release presses none.
    pub const fn button(self) -> Option<Input> {
        match self {
            Choice::Jump => Some(Input::JUMP),
            Choice::Slide => Some(Input::DOWN),
            Choice::Grab => Some(Input::GRAB_R),
            Choice::Release => None,
        }
    }

    /// The input that takes this decision in state `s`, if it does anything there.
    pub fn input(self, base: Input, s: &SimState) -> Option<Input> {
        match self.button() {
            // Only a fresh press does anything.
            Some(button) => {
                let input = base | button;
                input
                    .pressed_since(s.prev_input)
                    .has(button)
                    .then_some(input)
            }
            None => s.mode.is_attached().then(|| base.without(Input::GRABS)),
        }
    }
}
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
there. In `rollout` (`crates/cc-cli/src/autopilot.rs`) it is the `GRABBED` check, which
ends the rollout as a success when the hold caught is at least `MIN_GAIN_M` (0.5 m)
ahead of where the rollout started:

```rust
/// The autopilot on one course: the track, and the simulator steps spent so far,
/// look-ahead included. Every step goes through [`Pilot::step`], which counts it.
struct Pilot<'a> {
    track: &'a Track,
    steps: u64,
}

struct Rollout {
    /// Reached the goal and stayed on the ground, or caught a hold ahead.
    ok: bool,
    /// Farthest x at which the body stood on the ground (or the hold it caught)
    /// before the rollout ended.
    reach: f32,
}

impl Pilot<'_> {
    /// One tick of the referee, counted.
    fn step(&mut self, s: &mut SimState, input: Input) {
        step(self.track, s, input);
        self.steps += 1;
    }

    /// Where a state is along the course: its feet, or the hold it hangs from.
    fn progress(&self, s: &SimState) -> f32 {
        match s.mode {
            Mode::Hanging { hold, .. } => self.track.holds[usize::from(hold)].x,
            _ => s.x,
        }
    }

    /// Apply `first` for one tick, then the base input. Does the run cover the
    /// look-ahead distance without falling or running into anything?
    fn rollout(&mut self, s: &SimState, first: Input) -> Rollout {
        let goal = s.x + LOOKAHEAD_M;
        let mut r = s.clone();
        let mut input = first;
        let mut settled = 0;
        let start = self.progress(s);
        let mut reach = start;
        for _ in 0..MAX_ROLLOUT_TICKS {
            self.step(&mut r, input);
            if r.events.has(Events::BLOCKED | Events::HIT) {
                return Rollout { ok: false, reach };
            }
            if r.mode.is_grounded() {
                reach = reach.max(r.x);
            }
            // Catching a hold ahead is progress enough: whether and when to let go of
            // it is the next decision, taken from there. (One decision at a time;
            // without this, a lache would need two in one rollout.)
            if r.events.has(Events::GRABBED) && matches!(r.mode, Mode::Hanging { .. }) {
                let x = self.progress(&r);
                if x >= start + MIN_GAIN_M {
                    return Rollout { ok: true, reach: x };
                }
            }
            match r.mode {
                Mode::Finished => {
                    return Rollout {
                        ok: true,
                        reach: f32::INFINITY,
                    };
                }
                Mode::Fallen => return Rollout { ok: false, reach },
                _ if r.x >= goal && r.mode.is_grounded() => {
                    settled += 1;
                    if settled >= SETTLE_TICKS {
                        return Rollout { ok: true, reach };
                    }
                }
                _ => settled = 0,
            }
            input = base_input(self.track, &r);
        }
        Rollout { ok: false, reach }
    }
}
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
   3.1 m were 3.6 m above it; no jump gets there, even with the 1 m arm of the time.
   They went to 2.6 m.
5. **The jump to the landing.** Catching the first bar at 7 m/s built a swing so big
   that letting go of it reached the landing directly. The landing was moved out, and
   then the runner was stuck on the second bar, because a pumped swing can't throw you
   as far as a running one. No position of the landing needed the second bar and allowed
   reaching it: the cap on the grab's swing came from here.
6. **Final.** With the cap, the landing 2.6 m past the second bar works.

After Step 10, when the arm's reach went from 1.0 to 0.7 m (Chapter 20), both sets of
bars came down by the same 0.3 m, so that a hanging body's feet are where they were: the
monkey bars to 2.6 m and the lache bars to 2.3 m. In the same revision `swing_length`
went from 1.5 to 1.2 m (see "How it was built"), so every swing is a shorter, faster
pendulum that carries less. The run below is today's golden run, traced at events only:
13.425 s, where Step 3's took 12.850 s.

```sh
cc-cli run bars crates/cc-sim/tests/golden/bars.golden.ron --trace 100000
```

```text
  tick    t (s)       x       y      vx      vy  mode                     input          events
   379    3.158  20.687   0.010   7.000   4.118  Airborne                 RIGHT|JUMP|DOWN JUMPED
   398    3.317  21.832   0.502   4.415   0.173  Hanging { hold: 1, ... } RIGHT|GRAB_R   GRABBED
   418    3.483  22.374   0.504   2.934  -0.177  Hanging { hold: 2, ... } RIGHT|GRAB_L|GRAB_R GRABBED
   451    3.758  23.065   0.508   1.898  -0.168  Hanging { hold: 3, ... } RIGHT|GRAB_L|GRAB_R GRABBED
   502    4.183  23.815   0.508   1.139  -0.100  Hanging { hold: 4, ... } RIGHT|GRAB_L|GRAB_R GRABBED
   579    4.825  24.541   0.510   0.507  -0.051  Hanging { hold: 5, ... } RIGHT|GRAB_L|GRAB_R GRABBED
   671    5.592  25.307   0.637   0.478   0.250  Airborne                 RIGHT          RELEASED
   732    6.100  26.075  -0.500   2.511   0.000  Running                  RIGHT|DOWN     LANDED
   965    8.042  38.678  -0.490   7.000   4.118  Airborne                 RIGHT|JUMP|DOWN JUMPED
  1001    8.342  40.587   0.241   4.283  -0.858  Hanging { hold: 6, ... } RIGHT|GRAB_R   GRABBED
  1065    8.875  42.145   1.042   0.456   1.459  Airborne                 RIGHT          RELEASED
  1118    9.317  41.951   0.780   2.600  -2.478  Hanging { hold: 7, ... } RIGHT|DOWN|GRAB_R GRABBED
  1203   10.025  44.539   1.023   0.458   1.386  Airborne                 RIGHT          RELEASED
  1289   10.742  45.907  -0.500   3.325   0.000  Running                  RIGHT|DOWN     LANDED
  1611   13.425  64.030  -0.500   7.000   0.000  Finished                 RIGHT          FINISHED
```

(The `Hanging` fields are shortened here; the real trace prints them all, and its last
line is the `RunSummary`.) The runner jumps at 7 m/s, past the first monkey bar, and
catches the second, hold 1. The capped swing then carries it across the remaining four
bars in 1.5 s, the hands alternating as the keys show, and it lets go of the last bar
0.77 s later. On the lache it catches bar 6 at tick 1001 and lets go 64 ticks later,
near the top of the swing, at 1.27 rad and 1.5 m/s. It catches bar 7 at tick 1118,
0.44 s into the flight, still behind it (at −0.76 rad, swinging forward), and lets go
of it at about the same angle as the first, to land.

![Crossing the monkey bars, 0.2 s after catching the third bar, hanging by the left hand (Q) and swinging forward. The green prediction is the swing if the runner holds on; the yellow one is "let go now", landing on the far side of the pit. The bars run across the lane, seen at an angle; the pale figure is the solver's route, the ideal ghost of Chapter 14.](../images/screens/ch11_monkey_bars.png)

The rope course, `assets/courses/rope.course.ron`, is simpler, because a rope has one
decision: when to let go. Its rope too hangs 0.3 m lower than in Step 3.

```ron
// Step 3: a rope over a pit. Jump to the rope and press E; the run starts the swing.
// Keep E held, pump with D, and let go on the way up to fly to the far side. The far
// side is 9.5 m from the edge: too far to jump.
(
    name: "Rope",
    spawn: (1.0, 0.0),
    finish_x: 50.0,
    pieces: [
        Ground(x0: 0.0, x1: 20.0, top: 0.0),
        Rope(x: 23.0, top: 7.2, length: 4.5),
        Ground(x0: 29.5, x1: 60.0, top: 0.0),
    ],
)
```

```text
  tick    t (s)       x       y      vx      vy  mode                     input          events
   379    3.158  20.687   0.010   7.000   4.118  Airborne                 RIGHT|JUMP|DOWN JUMPED
   413    3.442  22.617   0.773   6.896  -0.411  Hanging { hold: 0, ... } RIGHT|GRAB_R   GRABBED
   573    4.775  27.885   3.691   0.460   0.862  Airborne                 RIGHT          RELEASED
   688    5.733  30.179   0.000   4.294   0.000  Running                  RIGHT|DOWN     LANDED|BRACED
  1034    8.617  50.008   0.000   7.000   0.000  Finished                 RIGHT          FINISHED
```

The runner catches the rope 4.34 m below its anchor, near the bottom, and swings out
over the pit on the run's momentum, helped by the D its base input holds throughout. It
lets go 1.3 s later, still on the first forward swing, 3.69 m up, to land braced on the
far side, which starts 9.5 m from the edge it jumped from.

![Swinging over the pit, hanging by E: the runner lies along the rope at the simulator's angle, and the yellow "let go now" prediction lands on the far platform, where the pale ideal ghost (Chapter 14) already runs.](../images/screens/ch11_rope.png)

## The view follows the angle

In Step 3 the game drew a hanging figure on the line from its feet to its hands, at
exactly the simulator's angle, interpolated between the last two ticks like the
position, with a raised pair of arms, hidden the rest of the time, to put the hands on
the hold. Since Step 8 the rigged runner does the same with a skeleton: its body turns
to the swing's angle, and two-bone IK bends the arms onto the hold (Chapter 20). A
rope's pivot turns to the same angle while someone holds it; when nobody does, the view
lets it fall back to vertical smoothly, for looks only, since the referee considers a
free rope straight (`crates/cc-game/src/view.rs`):

```rust
/// A rope follows the simulator's angle while someone hangs from it: the runner, or
/// else the ghost. A free rope is not simulated (the referee treats it as hanging
/// straight); the view lets it settle back smoothly, for looks only.
fn swing_ropes(
    run: Res<Run>,
    ghost: Res<Ghost>,
    time: Res<Time>,
    fixed: Res<Time<Fixed>>,
    mut ropes: Query<(&mut RopeView, &mut Transform)>,
) {
    let held = |mode: Mode, rope: u16| match mode {
        Mode::Hanging { hold, angle, .. } if hold == rope => Some(angle),
        _ => None,
    };
    let pairs = [Who::Runner, Who::Ghost].map(|who| states(who, &run, &ghost));
    for (mut rope, mut transform) in &mut ropes {
        let swing = pairs.iter().flatten().find_map(|[p, c]| {
            held(c.mode, rope.hold).map(|now| (held(p.mode, rope.hold), now))
        });
        rope.drawn = match swing {
            Some((Some(a), b)) => a + (b - a) * fixed.overstep_fraction(),
            Some((None, b)) => b,
            None => rope.drawn * (-3.0 * time.delta_secs()).exp(),
        };
        transform.rotation = Quat::from_rotation_z(rope.drawn);
    }
}
```

`swing_ropes` looks for a holder among the runner and the ghost, and interpolates the
angle by the fixed clock's overstep when the rope was held on both of the last two
ticks. The debug view (`crates/cc-game/src/debug.rs`) draws the arm's reach as a circle
around the shoulder, green with a line to the hold or ledge when something is in reach,
and while hanging its second prediction is "let go now" instead of "jump now":

```rust
// The arm's reach around the shoulder: green when a hold or a ledge is in it.
let (sx, sy) = s.shoulder(track);
let (dx, dy) = (at.x - s.x, at.y - s.y);
let shoulder = Vec3::new(sx + dx, sy + dy, Z);
let hold = hold_in_reach(track, s).map(|i| {
    let h = track.holds[usize::from(i)];
    // The nearest point of the hold, as the simulator measures it.
    Vec3::new(h.x, sy.clamp(h.y - h.length, h.y), Z)
});
let ledge = ledge_in_reach(track, s).map(|l| Vec3::new(l.x, l.y, Z));
let target = hold.or(ledge);
let reach_color = if target.is_some() {
    Color::srgb(0.2, 0.9, 0.4)
} else {
    Color::srgba(0.8, 0.8, 0.8, 0.35)
};
gizmos.circle(
    Isometry3d::from_translation(shoulder),
    p.arm_reach,
    reach_color,
);
if let Some(t) = target {
    gizmos.line(shoulder, t, reach_color);
    gizmos.circle(Isometry3d::from_translation(t), 0.08, reach_color);
}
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

The revision after Step 10 that shortened the arm (Chapter 20) changed this chapter's
numbers but none of its rules. With `arm_reach` at 0.7 m, $2r$ is 1.4 m instead of 2 m,
so the monkey-bar test's bars went from 0.8 m to 0.6 m apart, and the test fixtures, the
bars course and the rope came down by 0.3 m. Shortening only the arm would have dropped
the upright center of mass, `overhead_reach − swing_length`, from 0.9 m to 0.6 m, near
the knees, so `swing_length` went from 1.5 to 1.2 m in the same revision and the center
of mass stayed at the hips. The bar became a shorter pendulum: its small-swing period
went from 2.46 s to 2.20 s, and a swing carries less. No release of the lache test
reached bars 2.2 m apart any more, so they moved to 1.9 m. In `release_a_rope`, whose
rope stayed where it was, the body now hangs about 0.3 m higher on it, and the farthest
flight forward went from 2.93 m to 3.06 m.

## Common pitfalls

- **Holding both keys on monkey bars.** A held key doesn't grab; the free hand needs a
  fresh press for every bar. Release and press, alternately.
- **Pumping against the swing.** A push against the motion does nothing (it doesn't
  slow you either). Push the way you are going, or alternate A and D in time.
- **Expecting to reach the next bar from a hang.** Reach needs a swing:
  $d \le 2r\sin\theta$. Bars 0.75 m apart, as on the bars course, need 32°; bars more
  than 1.38 m apart can't be reached at all.
- **Letting go at the bottom of the swing.** The speed is highest there, but it is
  horizontal; you fly lowest and land soonest. Let go on the way up.
- **Designing a pit wider than a swing can cross.** The farthest a pumped bar swing
  throws you is about 2.5 m past the bar; `cc-cli autopilot` will tell you if a course
  is impossible for it, though not why.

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
   $T_0 = 2\pi\sqrt{1.2/9.81} = 2.20$ s, the number `cc-cli params` prints.
