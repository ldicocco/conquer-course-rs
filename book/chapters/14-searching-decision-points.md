# Chapter 14 · Searching over Decision Points

Until now, the project could tell you what happens when you press a sequence of keys.
Step 5 makes it answer the other question: which keys should you press? The answer
decides whether a course can be cleared at all, gives the fastest run as a ghost to
race, and, in Chapter 15, measures how precise each press of that run must be. The
original article built the same thing, a Search Lab that compared greedy search with
A*, and wrote that it was the hardest part to get right. PLAN.md rated this step the
riskiest: the design of the decision points decides whether a search finishes in time.

It nearly didn't. The first version of the solver ran out of nodes on four of the eight
courses. This chapter follows the search from that version to the one that
solves every course with plain A* in under three seconds, and explains what changed:
not the search algorithm, which is textbook, but what counts as a decision, how
progress is measured, and what the heuristic may assume. Every number in the chapter
comes from `cc-cli solve`.

**In this chapter you will learn:**

- why the search decides on presses at decision points instead of on every tick, and
  what a node, a child and a pass are;
- how states are deduplicated by quantizing them, and why ties are broken by presses;
- how A*'s heuristic is derived from `Params`, why it measures the center of mass
  instead of the feet, and how the push of a grab was found and budgeted;
- why a heuristic's slack, not the branching factor, decided whether the search
  finished, and how offering a slide only where it can matter fixed it;
- how greedy best-first, A* and weighted A* compare on the eight courses;
- how the search is made resumable, and how the game runs it on a thread natively and
  a slice per frame in a browser.

## The question and the answer

The solver lives in a new crate, `crates/cc-solve`, which depends on `cc-sim` and,
for one cosine, `libm`. Like everything else that judges a run, it decides nothing
itself: every state it looks at comes from `cc_sim::step`, and every route it returns
is a tape that `cc_sim::replay` finishes. The command line shows the whole answer:

```sh
cargo run -p cc-cli --release -- solve training
```

```text
A*: 38311 expanded, 64223 kept, 727932 duplicates, 1673296 steps, 0.088 s
route: Finished in 11.717 s (1406 ticks), 4 presses, hash 049e14e27c3256b3
    378    3.150 s  jump   W
    507    4.225 s  jump   W
    672    5.600 s  slide  S
    864    7.200 s  jump   W
```

Four presses: the gap, the wall, the beam and the drop. The final hash is the golden
file's (Chapter 5): on this course, the fastest route the solver can find is exactly
the autopilot's run, tick for tick. On three other courses it is not, and those are
the interesting ones.

## Decisions, not ticks

### The base policy

A run of 12 seconds is 1,440 ticks, and at every tick a player holds one of 64 masks.
Searching over masks per tick is hopeless and also pointless: on most ticks nothing is
being decided. A player holds RIGHT, braces before a hard landing, holds on to a bar,
and takes a bar ahead when it comes into reach, all without thinking. The autopilot
of Chapters 6 and 11 already encodes these reflexes as its base input. Step 5 moved
the base input and the choices into `crates/cc-solve/src/policy.rs`, so the autopilot
and the solver share them:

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

A decision is one of four choices taken on one tick instead of the base input: jump,
slide, grab, let go.

```rust
/// A decision the policy can take instead of its base input.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Choice {
    /// Press a button on top of the base input.
    Press(Input),
    /// Let go of every hold.
    Release,
}

impl Choice {
    /// In the order they are tried.
    pub const ALL: [Choice; 4] = [
        Choice::Press(Input::JUMP),
        Choice::Press(Input::DOWN),
        Choice::Press(Input::GRAB_R),
        Choice::Release,
    ];

    /// The input that takes this decision in state `s`, if it does anything there.
    pub fn input(self, base: Input, s: &SimState) -> Option<Input> {
        match self {
            // Only a fresh press does anything.
            Choice::Press(button) => {
                let input = base | button;
                input
                    .pressed_since(s.prev_input)
                    .has(button)
                    .then_some(input)
            }
            Choice::Release => s
                .mode
                .is_attached()
                .then(|| base.without(Input::GRAB_L | Input::GRAB_R)),
        }
    }
}
```

A run is then a list of decisions with their ticks, and everything between them is the
base policy. That is a plan:

```rust
/// One decision: at `tick`, take `choice` instead of the base input.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Press {
    pub tick: u32,
    pub choice: Choice,
}

/// A run as its decisions, in order of their ticks.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Plan {
    pub presses: Vec<Press>,
}

/// Play a plan from the spawn: the base policy every tick, a press at its tick (if it
/// does anything there; a press that has become useless is skipped, as a player's
/// would be). Stops when the run ends or at `max_ticks`. Returns the final state and
/// the tape of held inputs, which replays to the same state with `cc_sim::replay`.
pub fn run_plan(track: &Track, plan: &Plan, max_ticks: u32) -> (SimState, Tape) {
    let mut s = SimState::spawn(track);
    let mut tape = Tape::new(track.fingerprint);
    let mut presses = plan.presses.iter().peekable();
    while !s.mode.is_final() && s.tick < max_ticks {
        let base = base_input(track, &s);
        let mut input = base;
        // Presses at ticks already passed (out of order) are dropped.
        while presses.next_if(|p| p.tick < s.tick).is_some() {}
        if let Some(press) = presses.next_if(|p| p.tick == s.tick) {
            input = press.choice.input(base, &s).unwrap_or(base);
        }
        tape.record(s.tick, input);
        step(track, &mut s, input);
    }
    (s, tape)
}
```

`run_plan` is the one function that turns decisions into ticks. The search, the
reconstruction of a route and the timing windows of Chapter 15 all call the same
`base_input` and `Choice::input`, so a plan replays to exactly the state the search
reached. The search checks that with a `debug_assert_eq!` on every route it returns,
and the tests check it explicitly, so it is checked in release builds too.

### A node and its children

A node of the search is a state and the presses that led to it. To expand a node, the
search runs the base policy for a window of 24 ticks (0.2 s). On every tick of the
window, each useful choice makes a child: the state one tick after pressing it. The
state at the end of the window makes one more child, the *pass*.

![Expanding a node: the base policy runs 24 ticks; on each tick, each useful choice makes a child one tick after the press; the state after the whole window is the pass child.](../images/ch14-expand.svg)

```rust
/// The children of a node: every useful choice on every tick of the window, and
/// the state after the window.
fn expand(&mut self, parent: u32) {
    self.stats.expanded += 1;
    let node = &self.nodes[parent as usize];
    let mut s = node.state.clone();
    let presses = node.presses;
    for _ in 0..WINDOW {
        if s.tick >= self.limits.max_ticks {
            return;
        }
        let base = base_input(&self.track, &s);
        let from = progress(&self.track, &s);
        for choice in Choice::ALL {
            if !choice.useful(&self.track, &s) {
                continue;
            }
            let Some(input) = choice.input(base, &s) else {
                continue;
            };
            if self.script.as_ref().is_some_and(|script| {
                script.get(usize::from(presses)) != Some(&choice)
            }) {
                continue;
            }
            let mut child = s.clone();
            step(&self.track, &mut child, input);
            self.count_step(from, &child);
            let press = Press {
                tick: s.tick,
                choice,
            };
            self.add(child, parent, Some(press), presses.saturating_add(1));
        }
        step(&self.track, &mut s, base);
        self.count_step(from, &s);
        if s.mode.is_final() {
            // A finish (or a fall) inside the window ends the pass here.
            self.add(s, parent, None, presses);
            return;
        }
    }
    self.add(s, parent, None, presses);
}
```

The search decides *what* to press and *on which tick*, to the tick, but it never
searches the ticks in which nothing is decided: they are one base step each, shared by
all the children of the window. Expanding a node costs 24 base steps plus one step per
child: 28 to 45 simulator steps on average, depending on the course. With the duplicate
check and the open list, A* expands about 270,000 (cannons) to 800,000 (warped) nodes
per second on one core.

### Useful choices

A choice is tried only where it can change something:

```rust
impl Choice {
    /// Could this choice change anything in state `s`? The search tries a choice only
    /// where it can: a jump on the ground (or in coyote time), a slide at speed on the
    /// ground, a grab with something in reach, a release while holding. Pressing JUMP
    /// in the air only buffers a jump for the landing, which the search reaches anyway
    /// by waiting until the landing tick and pressing then; except above a trampoline,
    /// where the landing is the bounce and there is no landing tick to wait for. There,
    /// DOWN braces too, which stops the bounce (the base policy never braces on a bed).
    /// A slide is tried only with something to slide under
    /// (`something_to_slide_under`).
    pub fn useful(self, track: &Track, s: &SimState) -> bool {
        let falling_on_bed =
            s.mode == Mode::Airborne && s.vy < 0.0 && over_bed(track, s);
        match self {
            Choice::Press(Input::JUMP) => {
                s.mode.is_grounded()
                    || (s.mode == Mode::Airborne && s.coyote > 0)
                    || falling_on_bed
            }
            Choice::Press(Input::DOWN) => {
                (s.mode == Mode::Running
                    && s.vx.abs() >= track.params.slide_min_speed
                    && something_to_slide_under(track, s))
                    || falling_on_bed
            }
            Choice::Press(_) => {
                matches!(s.mode, Mode::Airborne | Mode::WallRun)
                    && (hold_in_reach(track, s).is_some()
                        || ledge_in_reach(track, s).is_some())
            }
            Choice::Release => s.mode.is_attached(),
        }
    }

    /// A short name, and the key a player presses for it (for the drum lane).
    pub fn label(self) -> (&'static str, &'static str) {
        match self {
            Choice::Press(Input::JUMP) => ("jump", "W"),
            Choice::Press(Input::DOWN) => ("slide", "S"),
            Choice::Press(_) => ("grab", "E"),
            Choice::Release => ("let go", "-E"),
        }
    }
}
```

A jump in the air does nothing except buffer a jump for the landing, and the search
can reach that by waiting until the landing tick and pressing then. Except above a
trampoline, where the landing *is* the bounce: there is no tick on the ground to press
on. The first version of the filter forgot that, and the solver found 7.783 s on the
bounce course, where the autopilot had 6.633 s. A solver that is slower than a greedy
policy is wrong by definition, and that comparison is now a test (below).

The slide's condition has its own section, because it decided whether the search
finished at all.

### The duplicate check

Many children reach the same state. A jump on flat ground at full speed costs no time:
the runner flies at the same horizontal speed and lands where it would have run, at
the same tick. Two states that are the same should be one node. States are compared by
a key, quantized so that states closer than 2 cm and 5 cm/s are the same:

```rust
/// A state, quantized for the duplicate check. Two states with the same key are
/// treated as the same node; the one reached at the earlier tick is kept.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Key {
    body: [i32; 4],
    tick: u32,
    mode: [i32; 6],
    flags: u64,
}

fn q(v: f32, step: f32) -> i32 {
    (v / step).round() as i32
}

/// `with_tick`: courses with cannons, where where-you-are does not decide what
/// happens next without when-you-are (the balls are a formula of the tick).
fn key(s: &SimState, with_tick: bool) -> Key {
    let hand = |h: cc_sim::Hand| i32::try_from(h.index()).unwrap_or(0);
    let mode = match s.mode {
        Mode::Running => [0, 0, 0, 0, 0, 0],
        Mode::Airborne => [1, 0, 0, 0, 0, 0],
        Mode::Sliding { ticks_left } => [2, i32::from(ticks_left), 0, 0, 0, 0],
        Mode::Stumbling { ticks_left } => [3, i32::from(ticks_left), 0, 0, 0, 0],
        Mode::Fallen => [4, 0, 0, 0, 0, 0],
        Mode::Finished => [5, 0, 0, 0, 0, 0],
        Mode::WallRun => [6, 0, 0, 0, 0, 0],
        Mode::Hanging {
            hold,
            hand: h,
            grip,
            angle,
            omega,
        } => [
            7,
            i32::from(hold),
            hand(h),
            q(grip, POS),
            q(angle, ANGLE),
            q(omega, VEL),
        ],
        Mode::Ledge {
            hand: h,
            x,
            top,
            face,
        } => [8, hand(h), q(x, POS), q(top, POS), i32::from(face), 0],
    };
    let [g0, g1] = s.grab_buffer;
    let flags = u64::from(s.prev_input.0)
        | u64::from(s.coyote) << 16
        | u64::from(s.jump_buffer) << 24
        | u64::from(g0) << 32
        | u64::from(g1) << 40
        | u64::from(s.bracing) << 48
        | u64::from(s.facing.cast_unsigned()) << 56;
    Key {
        body: [q(s.x, POS), q(s.y, POS), q(s.vx, VEL), q(s.vy, VEL)],
        tick: if with_tick { s.tick } else { 0 },
        mode,
        flags,
    }
}

/// FxHash's mixing step: fast, and the same on every run (std's default hasher is
/// seeded randomly; the search never iterates the map, so only speed is at stake).
#[derive(Default)]
struct Fx(u64);

impl Hasher for Fx {
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.write_u64(u64::from(b));
        }
    }

    fn write_u64(&mut self, v: u64) {
        self.0 = (self.0.rotate_left(5) ^ v).wrapping_mul(0x517c_c1b7_2722_0a95);
    }

    fn write_u32(&mut self, v: u32) {
        self.write_u64(u64::from(v));
    }

    fn write_i32(&mut self, v: i32) {
        self.write_u64(u64::from(v.cast_unsigned()));
    }

    fn write_usize(&mut self, v: usize) {
        self.write_u64(v as u64);
    }

    fn finish(&self) -> u64 {
        self.0
    }
}
```

The key covers everything that affects what happens next: position, velocity, the mode
and its data, the previous input (which decides what counts as a press), and the
buffers. The tick is part of it only on courses with cannons, where the balls make
*when* as important as *where* (Chapter 12).

The map from keys to costs uses a small FxHash-style hasher. The project's rule
against `HashMap` is about iteration order in the referee (Chapter 5); the search never
iterates the map, so only speed is at stake, and std's default hasher is both slow and
seeded at random.

The cost of reaching a state is the tick first and the number of presses second. The
first version compared ticks only, and its route for the flat course, which needs no
press at all, had four jumps in it: equally fast, and pointless. With presses as the
tie-breaker, of two equally fast routes the one with fewer presses wins. The open list
breaks ties the same way:

```rust
struct Node {
    state: SimState,
    parent: u32,
    /// The press that made this node, if any (a pass has none).
    press: Option<Press>,
    /// Presses on the path to this node.
    presses: u16,
}

/// What reaching a state cost: ticks first, then presses. Of two routes equally fast,
/// the one with fewer presses is kept, so a route has no presses that change nothing
/// (on flat ground a jump costs no time, and many routes would tie).
type Cost = (u32, u16);

/// An entry of the open list. The heap pops the lowest `priority`; among equals the
/// fewest presses, then the highest `g` (the deepest node, closest to an answer),
/// then the oldest.
#[derive(PartialEq, Eq)]
struct Entry {
    priority: u32,
    presses: u16,
    g: u32,
    node: u32,
}

impl Ord for Entry {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .priority
            .cmp(&self.priority)
            .then(other.presses.cmp(&self.presses))
            .then(self.g.cmp(&other.g))
            .then(other.node.cmp(&self.node))
    }
}

impl PartialOrd for Entry {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
```

Among nodes of equal priority, the one with fewer presses goes first, then the deepest
(highest tick, closest to an answer), then the oldest, which makes the order, and so
the route, deterministic.

## A* and its heuristic

### The bound

A* orders nodes by $f = g + h$: the ticks so far, plus a lower bound on the ticks left.
If $h$ never overestimates, the first finished node A* takes from the open list is a
fastest route. The bound is the distance left divided by the fastest anything can
move:

```rust
/// The fastest the center of mass can move along x, m/s: A*'s heuristic divides the
/// distance left by it, and it must never be too low, or the heuristic would
/// overestimate.
///
/// Running and flying are capped at `run_speed` (the air only steers toward it, and a
/// release keeps the swing's speed). A swing is capped by its angle: the center of
/// mass, at L = grip + `swing_length` from the hold, is fastest at the bottom, with at
/// most the energy of the highest angle plus a quarter swing of pumping:
/// v² ≤ 2gL(1 − cos θmax) + 2·a_pump·L·θmax.
pub fn speed_bound(track: &Track) -> f32 {
    let p = &track.params;
    let theta = p.max_swing_angle;
    let swing = |grip: f32| {
        let l = grip + p.swing_length;
        (2.0 * p.gravity * l * (1.0 - libm::cosf(theta))
            + 2.0 * p.pump_accel * l * theta)
            .sqrt()
    };
    track
        .holds
        .iter()
        .flat_map(|h| [swing(0.0), swing(h.length)])
        .fold(p.run_speed, f32::max)
}

/// A grab puts the center of mass on the line from the hold, `swing_length` from it,
/// so a hand that takes a bar from closer than that pushes the body away from the
/// bar: forward, if the bar is behind. Measured with plain A* on the bars course:
/// 0.3089 m in one tick, 0.2506 m more than the 0.0583 m of a tick at 7 m/s (with
/// the 1 m arm of Steps 3–8, at most 8 cm). Not a speed, a distance per grab: the
/// heuristic subtracts this much per hold of the course from the distance left, which
/// is sound while no route grabs more often than the course has holds.
pub const GRAB_SLACK: f32 = 0.3;

/// How far along the course a state is, m: the center of mass's x, which a release
/// never moves and a grab moves by at most `GRAB_SLACK` beyond the tick's speed (the
/// feet's x can jump by a meter when the body is hung from a bar).
pub fn progress(track: &Track, s: &SimState) -> f32 {
    s.center_of_mass(track).0
}
```

The derivation is in the comment. Running and flying are capped at `run_speed`. A swing
is capped by its angle: with the center of mass at distance $L$ from the hold, the
energy at the bottom of the swing is at most the energy at `max_swing_angle` plus a
quarter swing of pumping:

$$v^2 \le 2gL(1-\cos\theta_{max}) + 2\,a_{pump}\,L\,\theta_{max}.$$

For the monkey bars ($L$ = `swing_length`, 1.2 m) that is 5.12 m/s, below 7 m/s, so on
seven courses the bound is `run_speed` and $h$ is "run the rest at full speed". On the
rope course, a grip at the bottom of the 4.5 m rope makes $L$ = 5.7 m and the bound
11.17 m/s, while the fastest one-tick move A* ever makes there is 7.12 m/s: the bound
is safe but loose, and that is why the rope course needs 93,865 expansions for a route
of two presses.

### Measuring progress by the center of mass

The first heuristic measured the distance left from the feet. A test asked the search to
report the largest distance any state moved along x in one tick, and to compare it with
the bound. On the bars course it was 1.01 m: a grab re-hangs the body from the bar,
keeping the center of mass where it was (Chapter 11), and the feet jump. A heuristic
on the feet was not even consistent, let alone admissible.

The center of mass is the quantity the simulator keeps continuous on purpose, so the
solver measures progress with it. Step 5 added one read-only function to `cc-sim` for
that, built from the simulator's own helpers:

```rust
/// The shoulder: above the feet when upright, on the line from the hold to the
/// feet when hanging. Reach is measured from here.
pub fn shoulder(&self, track: &Track) -> (f32, f32) {
    let p = &track.params;
    match self.mode {
        Mode::Hanging {
            hold, grip, angle, ..
        } => along(track.holds[usize::from(hold)], grip + p.arm_reach, angle),
        _ => (self.x, self.y + p.shoulder_height),
    }
}

/// The center of mass: on the swing while hanging, `com_height` above the feet
/// otherwise. A grab and a release keep it where it is (Chapter 11), so it moves
/// continuously when the feet jump; the solver measures progress with it (Step 5).
pub fn center_of_mass(&self, track: &Track) -> (f32, f32) {
    let p = &track.params;
    match self.mode {
        Mode::Hanging {
            hold, grip, angle, ..
        } => along(track.holds[usize::from(hold)], grip + p.swing_length, angle),
        _ => (self.x, self.y + com_height(p)),
    }
}

/// Was `hand`'s key pressed less than grab_buffer_ticks ago, and is it still held?
pub fn wants_grab(&self, hand: Hand, input: Input) -> bool {
    self.grab_buffer[hand.index()] > 0 && input.has(hand.key())
}
```

`center_of_mass` is the second function in that block. The test then failed by a much
smaller margin: 0.0593 m in one tick against a bound of 0.0583 m. A short probe that
stepped the bars course with every choice on every tick found the tick: always an
`Airborne` state becoming `Hanging`, a grab. The grab places the body on the line from
the hold, close to where the center of mass was but not exactly; the difference is
about a millimeter.

The first fix was a 5% margin on the speed: $V = 1.05 \times$ `run_speed`. It made the
heuristic admissible and the search much worse. At 7.35 m/s instead of 7, a run at full
speed no longer has a constant $f$; every tick at full speed *raises* $f$ by a little,
and A* goes back to explore slower states. The flat course went from 545 expansions to
6,523, and the cannons course ran out of nodes again. The overshoot is not a speed; it
is a distance that happens at a grab. So it was budgeted as one, 1 cm per hold of the
course (ten times the measured millimeter), subtracted from the distance left, and
the speed bound stayed exact. (The budget is 30 cm per hold today; the next section
says why.)

```rust
pub struct Search {
    track: Track,
    strategy: Strategy,
    limits: Limits,
    /// Ticks per meter at the speed bound: A*'s heuristic is distance × this.
    ticks_per_m: f32,
    /// Distance the grabs ahead may cover beyond the speed bound, m.
    slack: f32,
    with_tick: bool,
    /// The presses that led to the root, when the search starts mid-run.
    prefix: Vec<Press>,
    /// If set, the only choices allowed, in this order, all of them (timing windows).
    script: Option<Vec<Choice>>,
    nodes: Vec<Node>,
    open: BinaryHeap<Entry>,
    /// The lowest cost at which each quantized state was reached.
    best: HashMap<Key, Cost, BuildHasherDefault<Fx>>,
    status: Status,
    stats: Stats,
}

impl Search {
    pub fn new(track: &Track, strategy: Strategy, limits: Limits) -> Search {
        Search::resume(
            track,
            SimState::spawn(track),
            Plan::default(),
            strategy,
            limits,
        )
    }

    /// Search from the middle of a run: `start` must be the state `prefix` reaches
    /// (`state_at(track, &prefix, start.tick)`), and a solution's plan is the prefix
    /// followed by the presses found. Timing windows use it to ask "can the run still
    /// finish from here?".
    pub fn resume(
        track: &Track,
        start: SimState,
        prefix: Plan,
        strategy: Strategy,
        limits: Limits,
    ) -> Search {
        let mut search = Search {
            ticks_per_m: 1.0 / (speed_bound(track) * DT),
            slack: GRAB_SLACK * track.holds.len() as f32,
            with_tick: !track.cannons.is_empty(),
            track: track.clone(),
            strategy,
            limits,
            prefix: prefix.presses,
            script: None,
            nodes: Vec::new(),
            open: BinaryHeap::new(),
            best: HashMap::default(),
            status: Status::Searching,
            stats: Stats {
                farthest: start.x,
                ..Stats::default()
            },
        };
        search.add(start, 0, None, 0);
        search
    }

    /// Allow only these choices, in this order, and count a finish only once all of
    /// them are used: "can these presses, at some ticks, still finish the course?"
    /// Must be set before the first [`Search::run`].
    pub fn with_script(mut self, script: Vec<Choice>) -> Search {
        self.script = Some(script);
        self
    }

    pub fn status(&self) -> &Status {
        &self.status
    }

    pub fn stats(&self) -> Stats {
        self.stats
    }

    pub fn strategy(&self) -> Strategy {
        self.strategy
    }

    /// Every state the search kept, in the order it kept them (Step 7: the Search Lab
    /// draws where a strategy looked).
    pub fn explored(&self) -> impl ExactSizeIterator<Item = &SimState> {
        self.nodes.iter().map(|n| &n.state)
    }

    /// The open list's order. A*: ticks so far plus the fewest ticks the distance
    /// left can take. Greedy: the distance left alone, in millimeters.
    fn priority(&self, s: &SimState) -> u32 {
        let left = (self.track.finish_x - progress(&self.track, s)).max(0.0);
        let bound = (left - self.slack).max(0.0) * self.ticks_per_m;
        match self.strategy {
            Strategy::AStar => s.tick + bound.ceil() as u32,
            Strategy::Weighted { tenths } => {
                let w = f32::from(tenths) / 10.0;
                s.tick + (w * bound).ceil() as u32
            }
            Strategy::Greedy => (left * 1000.0) as u32,
        }
    }

    /// Keep a child unless it fell, or its state was already reached at no more cost.
    fn add(
        &mut self,
        state: SimState,
        parent: u32,
        press: Option<Press>,
        presses: u16,
    ) {
        if state.mode == Mode::Fallen {
            return;
        }
        let k = self.key(&state, presses);
        let cost = (state.tick, presses);
        if self.best.get(&k).is_some_and(|&best| best <= cost) {
            self.stats.duplicates += 1;
            return;
        }
        self.best.insert(k, cost);
        self.stats.farthest = self.stats.farthest.max(state.x);
        let node = u32::try_from(self.nodes.len()).expect("fewer than 2^32 nodes");
        self.open.push(Entry {
            priority: self.priority(&state),
            presses,
            g: state.tick,
            node,
        });
        self.nodes.push(Node {
            state,
            parent,
            press,
            presses,
        });
        self.stats.generated += 1;
    }
```

The priority function shows all three strategies of the solver. `Greedy` orders by
distance alone; `AStar` by ticks plus the bound; `Weighted` multiplies the bound by a
weight, which comes up below.

### The test that keeps it honest

The search counts the largest one-tick move of the center of mass in `Stats::max_step`
(`count_step` measures each step from the progress before it), and a test checks it
against the bound on every course:

```rust
fn routes_replay_and_beat_the_autopilot() {
    for name in COURSES {
        let track = track(name);
        let (status, stats) = solve(&track, Strategy::QUICK, Limits::default());
        let Status::Solved(route) = status else {
            panic!("{name}: {status:?}");
        };
        // The referee replays the tape to a finish, at the route's tick.
        let (_, summary) = replay(&track, &route.tape, 72_000).unwrap();
        assert_eq!(summary.outcome, Outcome::Finished, "{name}");
        assert_eq!(summary.ticks, route.ticks, "{name}");
        // The plan, played by the policy, is the same run.
        let (end, tape) = run_plan(&track, &route.plan, 72_000);
        assert_eq!(
            (end.tick, tape),
            (route.ticks, route.tape.clone()),
            "{name}"
        );
        // Never slower than the greedy autopilot that made the golden tapes.
        let autopilot = golden(name).expected.ticks;
        assert!(
            route.ticks <= autopilot,
            "{name}: {} > {autopilot}",
            route.ticks
        );
        // The heuristic's premise: no step moves the center of mass faster than the
        // bound, give or take a grab's push.
        let bound = speed_bound(&track) * DT + GRAB_SLACK;
        assert!(
            stats.max_step <= bound,
            "{name}: a step of {} m, bound {bound} m",
            stats.max_step
        );
    }
}
```

The same test replays each route with the referee, checks that the plan plays the same
run, and requires the route to be no slower than the autopilot's golden run. If a
change to the simulator ever made something faster than the bound (a new obstacle that
launches the runner, say), this test would fail before A* quietly returned a route that
is not the fastest.

That test searches with `Strategy::QUICK`, the weighted A* of later in this chapter,
which stays quick in a debug build. Plain A* explores far more states, among them some
the weighted search never reaches, so a second test runs it on the three courses where
hands grab:

```rust
fn astar_keeps_the_speed_bound_where_hands_grab() {
    // Plain A* explores states the weighted search never reaches, among them grabs of
    // bars already passed, which push the body forward: the bound must cover them.
    for name in ["bars", "rope", "warped"] {
        let track = track(name);
        let (status, stats) = solve(&track, Strategy::AStar, Limits::default());
        assert!(matches!(status, Status::Solved(_)), "{name}: {status:?}");
        let bound = speed_bound(&track) * DT + GRAB_SLACK;
        assert!(
            stats.max_step <= bound,
            "{name}: a step of {} m, bound {bound} m",
            stats.max_step
        );
    }
}
```

The second test came with the revision that shortened the runner's arms (Chapter 20),
and it failed at once. Among the states plain A* expands on the bars course are grabs
of a monkey bar the body has already passed. A grab hangs the center of mass
`swing_length` from the bar, on the line through where it was; a body closer than that
and ahead of the bar is pushed forward. With the 0.7 m arm and the 1.2 m swing the push
reaches 0.31 m in one tick, 0.25 m more than a tick at full speed and twenty-five times
the old budget. (With the old 1 m arm it had already happened, on 18 steps and by at
most 8 cm: no test ran plain A* on bars, so nothing caught it.) The budget,
`GRAB_SLACK`, is now 30 cm per hold, which covers the largest push measured, and the
test keeps it covering. Halfway through that revision, with the arm shortened but not
yet the swing, the old budget had cost two ticks: A* returned 9.708 s on bars where
9.692 s was possible. With today's numbers both budgets happen to find a 9.892 s route,
but only the new one proves that it is the fastest.

## Why the first search drowned

### Slack, not branching

With the tie-breaking in place and the bounce fixed, plain A* gave this:

| Course | Expanded | Time | Route |
|---|---|---|---|
| gaps | 21,115 | 0.065 s | 9.925 s |
| training | 187,674 | 0.513 s | 11.717 s |
| warped | 403,351 | out of nodes | stuck at 29.80 m |
| bars | 478,054 | out of nodes | stuck at 19.87 m |
| rope | 510,149 | out of nodes | stuck at 16.37 m |
| bounce | 621 | 0.002 s | 6.633 s |
| cannons | 487,921 | out of nodes | stuck at 68.22 m |

(These runs had a limit of one million nodes.) On the warped course the search never
got past the foot of the wall, at 29.8 m. The reason is the heuristic's *slack*: the
difference between the bound and the truth. The bound for the warped course is 1,046
ticks ("run the 61 m at 7 m/s"); the best route took 1,431 then (1,412 since Chapter 20
shortened the arms), because running up the wall, catching the lip and pulling up take
time without moving along x. A* must expand every node whose $f$ is below the best
route's 1,431. Any state that has wasted up to 385 ticks compared with running flat out
qualifies, and on a 30 m runway with a slide available on every tick, the number of
ways to waste up to three seconds is astronomical: each slide decelerates, each
combination of slides is a distinct state.

The branching factor was never the problem. The problem was that the decision model
offered a choice, a slide on open ground, that can only lose time, and the heuristic
couldn't see that it loses time until much later.

### Weighted A*

The standard answer to a loose heuristic is weighted A*: $f = g + w \cdot h$ with
$w > 1$. It trusts progress more than elapsed time, so it dives toward the finish, and
its route is at most $w$ times slower than the best. The measurements of $w$ from 1 to
3 on the courses as they were:

- $w = 1.5$ solved five courses, two of them (bars, cannons) for the first time; warped
  and rope still ran out of nodes.
- $w = 2$ solved all but warped, in a few hundred expansions each.
- $w = 3$ solved warped too (11.950 s), but its routes on gaps and training were 2.4 s
  and 1.6 s slower than the best.

No single weight was right for every course, and every weight above 1 gives up the
proof that the route is the fastest.

### A slide needs something to slide under

The better answer was in the decision model. A slide on open ground only slows the
runner down. It is worth trying where there is something to pass under: a solid whose
underside is between the feet and the head, just ahead, or a cannonball in flight that
will reach the runner:

```rust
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
```

This is domain knowledge, and it is the kind PLAN.md asked for: decision points are
"when grounded, at the top of a swing, near a grab", not every tick. It does not make
any route impossible that the base policy and a slide could make; it only stops the
search from considering slides where a slide is all loss. (On a course with cannons the
first version allowed a slide anywhere, which left the cannons course out of nodes; the
ball check fixed that too.)

With it, plain A* solves all eight courses:

| Course | Expanded | Time | Route | Autopilot |
|---|---|---|---|---|
| flat | 133 | 0.000 s | 4.492 s | 4.492 s |
| gaps | 7,784 | 0.015 s | 9.925 s | 9.925 s |
| training | 38,311 | 0.088 s | 11.717 s | 11.717 s |
| warped | 27,101 | 0.034 s | 11.767 s | 12.425 s |
| bars | 151,625 | 0.351 s | 9.892 s | 13.425 s |

| Course | Expanded | Time | Route | Autopilot |
|---|---|---|---|---|
| rope | 93,865 | 0.128 s | 7.358 s | 8.617 s |
| bounce | 219 | 0.001 s | 6.633 s | 6.633 s |
| cannons | 526,477 | 1.936 s | 11.000 s | 11.000 s |

(Release build, one core of an M4 Pro; the times include building the route. These are
today's measurements, with the shorter arms of Chapter 20 on warped, bars and rope.
The cannons course has no holds and its search is unchanged; it takes about 1.7 to
1.9 s now, against 2.55 s measured under other conditions when the chapter was first
written.) Where the autopilot's run is the fastest the decisions allow, A* finds that
exact run. Where it is not, A* is faster: by 0.66 s on warped, 1.26 s on rope and
3.53 s on bars, where it jumps from the end of the runway straight to the third monkey
bar, lets go at once and flies to the far platform, instead of swinging bar to bar.
The autopilot, which looks one decision ahead, never considered that.

![The bars course, replaying the autopilot's golden run at 3.76 s while it still swings on the monkey bars; the see-through ideal ghost, the solver's route, has already let go and is flying toward the far platform. The drum lane at the bottom shows the release the autopilot never played, in red. The screenshot predates the shorter arms of Chapter 20: the bars hung 0.3 m higher, and the HUD's hardest press, 41 ms then, is one tick now.](../images/screens/ch14_ideal_ghost.png)

## Three strategies

The same search runs three ways, chosen by `Strategy`:

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Strategy {
    /// Best-first by distance to the finish: fast to find a route, not the fastest
    /// route.
    Greedy,
    /// Best-first by ticks so far plus a lower bound on the ticks left: the fastest
    /// route the decisions allow.
    AStar,
    /// A* with the bound multiplied by `tenths / 10` (15: 1.5): it trusts progress
    /// more than time, so it expands far fewer nodes, and its route is at most that
    /// many times slower than A*'s (in practice, within a tick on seven courses, and 7
    /// ticks slower on bars).
    Weighted { tenths: u16 },
}

impl Strategy {
    /// Fast enough for a probe or a live verdict, and close to A*.
    pub const QUICK: Strategy = Strategy::Weighted { tenths: 15 };
}

impl fmt::Display for Strategy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Strategy::Greedy => f.write_str("greedy"),
            Strategy::AStar => f.write_str("A*"),
            Strategy::Weighted { tenths } => {
                write!(f, "weighted A* (w = {}.{})", tenths / 10, tenths % 10)
            }
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// Give up after this many nodes (memory: about 100 bytes each).
    pub max_nodes: usize,
    /// No run longer than this.
    pub max_ticks: u32,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            max_nodes: 2_000_000,
            max_ticks: 2 * 60 * TICK_HZ,
        }
    }
}

/// A route to the finish: its plan, the tape it plays, and its time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Solution {
    pub plan: Plan,
    pub tape: Tape,
    pub ticks: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    /// Not finished: call [`Search::run`] again.
    Searching,
    Solved(Solution),
    /// Every reachable decision was tried; none finishes.
    NoRoute,
    /// The node limit was reached before an answer.
    OutOfNodes,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stats {
    /// Nodes taken from the open list and expanded.
    pub expanded: u64,
    /// Children kept (not duplicates).
    pub generated: u64,
    /// Children dropped because an equal state was already reached as early.
    pub duplicates: u64,
    /// Simulator steps, all included.
    pub steps: u64,
    /// The farthest x any state reached: where the course stops a failed search.
    pub farthest: f32,
    /// The largest move of the center of mass along x in one tick, m: A*'s heuristic
    /// is sound only while this stays within `speed_bound × DT` (plus `GRAB_SLACK`
    /// on the tick of a grab).
    pub max_step: f32,
}
```

**Greedy best-first** orders by distance left alone. It finds a route quickly and a
fast route by accident:

| Course | Expanded | Route | A* route |
|---|---|---|---|
| gaps | 106 | 16.850 s | 9.925 s |
| training | 84 | 15.200 s | 11.717 s |
| warped | 82 | 13.275 s | 11.767 s |
| bars | 344 | 14.450 s | 9.892 s |
| cannons | 240 | 13.383 s | 11.000 s |

Greedy expands the node that is farthest along, whatever it cost to get there. On gaps,
a runner who has fallen into a gap and is pressed against its far side is farther along
than one still on the edge, about to jump. So greedy's route never jumps: it falls into
each gap, grabs the far edge and climbs out from a standstill, 6.9 s slower than A*'s
route.

**Weighted A*** with $w = 1.5$, now that the decision model is right, is within one tick
of A* on seven courses and 7 ticks slower on bars. Where A* works hardest it expands a
hundred to a thousand times fewer nodes (bars: 1,180 instead of 151,625; cannons: 489
instead of 526,477). On the rope course it saves about half (48,509): 1.5 times the
rope's loose bound still assumes the runner could move at 7.45 m/s, faster than it can,
so the weighted search still explores like A*. The windows of Chapter 15 use it for
their many small searches, as `Strategy::QUICK`.

**A*** is the reference: the fastest route the decisions allow, proved by an admissible
heuristic. The game uses it for the
ideal ghost.

A test makes the order of the three a rule on the small courses:

```rust
fn astar_is_never_slower_than_weighted_or_greedy() {
    // The small courses: plain A* finishes quickly there even in a debug build.
    for name in ["flat", "gaps", "bounce"] {
        let track = track(name);
        let ticks = |strategy| match solve(&track, strategy, Limits::default()).0 {
            Status::Solved(route) => route.ticks,
            other => panic!("{name} {strategy:?}: {other:?}"),
        };
        let astar = ticks(Strategy::AStar);
        assert!(astar <= ticks(Strategy::QUICK), "{name}");
        assert!(astar <= ticks(Strategy::Greedy), "{name}");
    }
}
```

The Search Lab of Chapter 19 puts greedy, weighted A* and A* side by side on the gaps
course and draws the states each one explored.

## Answers and non-answers

The search ends one of three ways: a route, `NoRoute` when the open list is empty, or
`OutOfNodes` at the node limit. A failed search still knows something useful: the
farthest any state got, which is where the course stops a runner. `cc-cli solve` prints
it, the game's HUD prints it (below), and the World Editor of Chapter 16 uses it as its
verdict. A test raises the training course's 0.7 m wall:

```rust
fn a_course_with_no_route_says_where_it_stops() {
    // The training course with its 0.7 m wall raised to 8 m: no jump, and no jump and
    // a grab at the top, clears it. (At 3 m the solver climbed it: a jump and a ledge
    // grab, which the first version of this test didn't think of.)
    let path = root().join("assets/courses/training.course.ron");
    let text = std::fs::read_to_string(path).unwrap();
    let mut course = Course::parse_with(&text, ron::from_str).unwrap();
    for piece in &mut course.pieces {
        if let cc_sim::Piece::Wall { top, .. } = piece {
            *top = 8.0;
        }
    }
    let track = Track::new(&course);
    let (status, stats) = solve(&track, Strategy::QUICK, Limits::default());
    assert_eq!(status, Status::NoRoute);
    assert!((29.0..30.1).contains(&stats.farthest), "{}", stats.farthest);
}
```

Its first version raised the wall to 3 m and expected no route. The solver found one:
a jump, then a grab of the wall's top edge within arm's reach, and a pull-up (the ledge
rule of Chapter 10). The test was wrong, not the solver, and the wall is now 8 m.
(Since Chapter 20 shortened the arms, the hands reach about 3.0 m at the top of a jump,
and a 3 m wall stops the solver again; the test keeps its 8 m.)

A route comes back as a plan and a tape. The search keeps a parent pointer and the
press per node, and rebuilds the plan by walking back from the finished node:

```rust
/// The presses on the path to `node`, played again from the spawn. The replay
/// must end in the node's own state: the search and the plan share every function
/// that decides a tick.
fn solution(&self, node: u32) -> Solution {
    let mut presses = Vec::new();
    let mut i = node;
    while i != 0 {
        let n = &self.nodes[i as usize];
        presses.extend(n.press);
        i = n.parent;
    }
    presses.reverse();
    let plan = Plan {
        presses: [self.prefix.as_slice(), &presses].concat(),
    };
    let (end, tape) = run_plan(&self.track, &plan, self.limits.max_ticks);
    debug_assert_eq!(end, self.nodes[node as usize].state);
    Solution {
        ticks: end.tick,
        plan,
        tape,
    }
}
```

## A search that never blocks a frame

### Resumable

A search of a couple of seconds can't run inside a frame. PLAN.md asked for a search
that can be stopped and resumed from the start, and it is one by construction:
everything it needs lives in the `Search` struct, and `run` expands at most a budget of
nodes before it returns:

```rust
/// Expand at most `budget` nodes, then return the status. Call again while it is
/// [`Status::Searching`].
pub fn run(&mut self, budget: usize) -> &Status {
    for _ in 0..budget {
        if self.status != Status::Searching {
            break;
        }
        let Some(entry) = self.open.pop() else {
            self.status = Status::NoRoute;
            break;
        };
        let node = &self.nodes[entry.node as usize];
        let state = &node.state;
        // A state reached again, cheaper, after this entry was queued: skip it.
        let k = self.key(state, node.presses);
        if self
            .best
            .get(&k)
            .is_some_and(|&best| best < (state.tick, node.presses))
        {
            continue;
        }
        if state.mode == Mode::Finished {
            // With a script, a finish counts only once every press is used.
            let unused = self
                .script
                .as_ref()
                .is_some_and(|script| script.len() != usize::from(node.presses));
            if unused {
                continue;
            }
            let solution = self.solution(entry.node);
            self.status = Status::Solved(solution);
            break;
        }
        if self.nodes.len() >= self.limits.max_nodes {
            self.status = Status::OutOfNodes;
            break;
        }
        self.expand(entry.node);
    }
    &self.status
}
```

A test checks that slicing changes nothing: a search run seven nodes at a time ends
with the same route and the same statistics as one run to completion.

```rust
fn a_search_in_slices_is_the_same_search() {
    let track = track("training");
    let (whole, whole_stats) = solve(&track, Strategy::QUICK, Limits::default());
    let mut search = Search::new(&track, Strategy::QUICK, Limits::default());
    let mut slices = 0;
    while *search.run(7) == Status::Searching {
        slices += 1;
    }
    assert!(
        slices > 10,
        "the test should cut the search into many slices"
    );
    assert_eq!(*search.status(), whole);
    assert_eq!(search.stats(), whole_stats);
}
```

`Search::resume` starts a search in the middle of a run, from a state and the presses
that led to it; Chapter 15's windows need it, and so does `with_script`, which comes up
there too.

### Two drivers for one job

In the game, `crates/cc-game/src/solver.rs` solves the active course whenever it
changes. The work is a `Job`: the A* search, then the timing windows of its route, a
slice at a time. (Since Step 6 the search's settings are a resource, `SolverSettings`:
A* in play, weighted A* while editing; Chapter 16.)

```rust
/// The whole work for one course: search, then windows. `advance` does a slice of it.
pub struct Job {
    search: Search,
    windows: Option<(Solution, Stats, WindowSearch)>,
    track: Track,
}

/// Which search the job runs. Play: A*, the fastest route. The editor: weighted A*
/// with a smaller limit, so that a verdict comes back while you edit (Step 6).
#[derive(Resource, Clone, Copy, Debug)]
pub struct SolverSettings {
    pub strategy: Strategy,
    pub max_nodes: usize,
}

impl SolverSettings {
    pub const PLAY: SolverSettings = SolverSettings {
        strategy: Strategy::AStar,
        max_nodes: 2_000_000,
    };
    pub const EDIT: SolverSettings = SolverSettings {
        strategy: Strategy::QUICK,
        max_nodes: 300_000,
    };
}

impl Default for SolverSettings {
    fn default() -> Self {
        SolverSettings::PLAY
    }
}

impl Job {
    pub fn new(track: &Track, settings: SolverSettings) -> Job {
        let limits = Limits {
            max_ticks: MAX_TICKS,
            max_nodes: settings.max_nodes,
        };
        Job {
            search: Search::new(track, settings.strategy, limits),
            windows: None,
            track: track.clone(),
        }
    }

    /// Spend about `budget` node expansions; the verdict so far.
    pub fn advance(&mut self, budget: usize) -> Verdict {
        if let Some((route, stats, windows)) = &mut self.windows {
            return match windows.run(budget) {
                Some(found) => Verdict::Solved {
                    route: route.clone(),
                    stats: *stats,
                    windows: found.to_vec(),
                },
                None => Verdict::Measuring {
                    route: route.clone(),
                    stats: *stats,
                },
            };
        }
        let stats = self.search.stats();
        match self.search.run(budget).clone() {
            Status::Searching => Verdict::Searching {
                expanded: stats.expanded,
            },
            Status::Solved(route) => {
                let stats = self.search.stats();
                let windows = WindowSearch::new(
                    &self.track,
                    route.plan.clone(),
                    REACH,
                    MAX_TICKS,
                );
                self.windows = Some((route.clone(), stats, windows));
                Verdict::Measuring { route, stats }
            }
            Status::NoRoute | Status::OutOfNodes => {
                let stats = self.search.stats();
                Verdict::NoRoute {
                    farthest: stats.farthest,
                    stats,
                }
            }
        }
    }

    pub fn finished(verdict: &Verdict) -> bool {
        matches!(verdict, Verdict::Solved { .. } | Verdict::NoRoute { .. })
    }
}
```

Natively the job runs on Bevy's `AsyncComputeTaskPool`, on another thread (*Bevy
Beyond Games*, Volume 1, Chapter 13). In a browser there are no threads, so the same
job is advanced by 2,000 nodes per frame, a few milliseconds. The mode is a setting of
the plugin:

```rust
/// How the job is driven.
#[derive(Resource, Clone, Copy, Debug)]
pub enum SolveMode {
    /// On the async compute pool (native).
    Background,
    /// A slice of `budget` node expansions per frame (browser, tests).
    Sliced { budget: usize },
}

impl SolveMode {
    pub fn for_platform() -> SolveMode {
        if cfg!(target_arch = "wasm32") {
            // About 2,000 nodes take 2 to 4 ms in a browser.
            SolveMode::Sliced { budget: 2_000 }
        } else {
            SolveMode::Background
        }
    }
}

/// The job in progress.
#[derive(Resource, Default)]
enum Running {
    #[default]
    Nothing,
    Sliced(Box<Job>),
    /// The task, and the nodes it has expanded so far (for the HUD).
    Background(Task<Verdict>, Arc<AtomicU64>),
}

pub struct SolverPlugin(pub SolveMode);

impl Plugin for SolverPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(self.0)
            .init_resource::<SolverSettings>()
            .init_resource::<Verdict>()
            .init_resource::<Running>()
            .add_systems(
                Update,
                (
                    start_job.run_if(resource_changed::<ActiveCourse>),
                    advance_job,
                    ideal_ghost,
                )
                    .chain(),
            );
    }
}
```

Starting a job drops the previous one. A task is cancelled when it is dropped, but
only at an `await`: a search loop with none would run to the end on its pool thread,
however stale. So the task yields after every slice of 10,000 nodes:

```rust
/// A new course: drop the old job (a task is cancelled when it is dropped, at its next
/// yield) and start one for this course.
fn start_job(
    active: Res<ActiveCourse>,
    mode: Res<SolveMode>,
    settings: Res<SolverSettings>,
    mut running: ResMut<Running>,
    mut verdict: ResMut<Verdict>,
) {
    let mut job = Job::new(&active.track, *settings);
    *verdict = Verdict::Searching { expanded: 0 };
    *running = match *mode {
        SolveMode::Sliced { .. } => Running::Sliced(Box::new(job)),
        SolveMode::Background => {
            let expanded = Arc::new(AtomicU64::new(0));
            let progress = expanded.clone();
            let task = AsyncComputeTaskPool::get().spawn(async move {
                loop {
                    let verdict = job.advance(10_000);
                    if Job::finished(&verdict) {
                        return verdict;
                    }
                    if let Verdict::Searching { expanded } = verdict {
                        progress.store(expanded, Ordering::Relaxed);
                    }
                    // Let the pool cancel the task here if the course changed.
                    yield_now().await;
                }
            });
            Running::Background(task, expanded)
        }
    };
}
```

The verdict is polled every frame with `check_ready`, which returns the task's output
if it has finished without waiting:

```rust
fn advance_job(
    mode: Res<SolveMode>,
    mut running: ResMut<Running>,
    mut verdict: ResMut<Verdict>,
) {
    let done = match &mut *running {
        Running::Nothing => return,
        Running::Sliced(job) => {
            let SolveMode::Sliced { budget } = *mode else {
                return;
            };
            *verdict = job.advance(budget);
            Job::finished(&verdict)
        }
        Running::Background(task, expanded) => match check_ready(task) {
            Some(found) => {
                *verdict = found;
                true
            }
            None => {
                if let Verdict::Searching { .. } = *verdict {
                    *verdict = Verdict::Searching {
                        expanded: expanded.load(Ordering::Relaxed),
                    };
                }
                false
            }
        },
    };
    if done {
        *running = Running::Nothing;
    }
}
```

The HUD shows the verdict in one line: "solver: searching (12345 nodes)", then
"solver: fastest 11.72 s; measuring the windows", then "solver: fastest 11.72 s,
hardest press 291 ms"; or "solver: no route; stuck at x = 29.8 m".

The sliced mode is the browser's, so it is the one a headless test drives:

```rust
fn a_sliced_solver_reaches_the_verdict_without_blocking_a_frame() {
    let course = cc_game::load_course("training").unwrap();
    let track = Track::new(&course);
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, StatesPlugin))
        .add_plugins(RunPlugin {
            course,
            source: InputSource::Live,
            start: Phase::Menu,
        })
        .add_plugins(SolverPlugin(SolveMode::Sliced { budget: 2_000 }))
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
            16,
        )));
    let mut frames = 0;
    while !matches!(app.world().resource::<Verdict>(), Verdict::Solved { .. }) {
        app.update();
        frames += 1;
        assert!(frames < 10_000, "no verdict after {frames} frames");
    }
    // More than one frame: the work was spread out.
    assert!(frames > 5, "{frames} frames");
    let Verdict::Solved { route, windows, .. } = app.world().resource::<Verdict>()
    else {
        unreachable!();
    };
    let Status::Solved(direct) = solve(&track, Strategy::AStar, Limits::default()).0
    else {
        panic!("training has a route");
    };
    assert_eq!(route, &direct);
    assert_eq!(windows.len(), route.plan.presses.len());
    let ghost = app.world().resource::<Ghost>().0.as_ref().unwrap();
    assert_eq!(ghost.origin, GhostOrigin::Ideal);
    assert_eq!(ghost.summary.ticks, route.ticks);
}
```

It runs the training course in a Bevy app with `MinimalPlugins`, 2,000 nodes per
frame, and requires the verdict's route to be the one `solve` finds in one go (the
command line's), with one window per press, and the ghost to be the ideal one.

The browser build was checked the same way as in Chapter 13, in headless Chrome: by
the time of the screenshot below, 25 seconds after the page started loading (the
download included), the sliced solver had found the route and measured its windows.

![The browser build on the training course, 1.57 s into a run: the HUD's verdict, "fastest 11.72 s, hardest press 291 ms", is the native one; the see-through ideal ghost runs half a meter ahead; the drum lane shows the next notes.](../images/screens/ch14_browser_solver.png)

### The ideal ghost

PLAN.md called the fastest route "the ideal ghost". When a course has no ghost (no run
of yours, no shared run), the solver's route becomes one:

```rust
/// With no ghost to race, the solver's route is the ghost: the ideal run, which shows
/// the way until you have a run of your own.
fn ideal_ghost(
    verdict: Res<Verdict>,
    active: Res<ActiveCourse>,
    mut ghost: ResMut<Ghost>,
) {
    if !verdict.is_changed() || ghost.0.is_some() {
        return;
    }
    let route = match &*verdict {
        Verdict::Measuring { route, .. } | Verdict::Solved { route, .. } => route,
        _ => return,
    };
    if let Ok(ideal) =
        GhostRun::new(&active.track, route.tape.clone(), GhostOrigin::Ideal)
    {
        ghost.0 = Some(ideal);
    }
}
```

Chapter 13's rule for the ghost gained one arm, `GhostOrigin::Ideal => true`: an ideal
ghost stands in only until you finish a run of your own, whatever its time. Racing a
route that lets go of the monkey bars after one bar is a good way to learn it exists;
being unable ever to replace it would not be.

## How it was built

The order of the work was: move the policy, write the plan and its runner, the search
with A* and greedy, the command, then measure. The first measurement (`flat` with four
pointless jumps) gave the presses tie-breaker. The second gave the table of the
drowned searches.

Weighted A* was the first fix tried, with an environment variable as the weight so that
one binary could be measured at several weights; it showed that no weight worked
everywhere. Looking at where the warped search spent its nodes (at the foot of the
wall, and on the runway before it) led to the slack argument and the slide filter. The
weight stayed, as a strategy, because once the decision model was right it became a
fast and close approximation.

The heuristic's test was written before any claim about optimality, and it failed
twice in useful ways: the feet's meter-long jump at a grab, then the center of mass's
millimeter. The margin on the speed was the obvious fix and the wrong one; the
expansion counts said so within a minute. A third failure came much later, in the
revision that shortened the arms: a second test, running plain A* instead of the
weighted search, found grabs that pushed the body 25 cm farther than a tick's speed on
the bars course, and the budget grew from 1 cm to 30 cm per hold.

The game came last: the job, the two drivers, and the test of the sliced one. The
browser build needed no change: the solver is plain Rust on `cc-sim`, and the sliced
mode is the browser's default.

## Common pitfalls

- **Searching ticks instead of decisions.** Most ticks decide nothing; make them base
  steps shared by all the children of a window.
- **Offering choices that can only lose.** A loose heuristic makes them expensive in a
  way the branching factor doesn't show. Decide where a choice can matter.
- **Measuring progress with a quantity that jumps.** The feet jump at a grab; the
  center of mass doesn't. A heuristic needs a continuous measure.
- **Turning a distance error into a speed margin.** A margin on the speed is paid on
  every tick; the push of a grab is paid once per hold.
- **Trusting a heuristic without a test.** Count the fastest step the search takes and
  compare it with the bound.
- **Ties broken by accident.** Equal-cost routes differ in presses and in order; break
  ties on purpose, or the routes change from build to build.
- **A task that can't be cancelled.** A loop with no `await` runs to its end after its
  task is dropped. Yield between slices.

## Summary

- `cc-solve` searches over decisions (jump, slide, grab, let go) on any tick of a
  24-tick window of base policy; everything else is the base policy, shared with the
  autopilot. A route is a plan, a list of presses, played by `run_plan`.
- States are deduplicated by a quantized key (2 cm, 5 cm/s; the tick only with
  cannons); ties are broken by fewer presses, then by depth, then by age.
- A*'s heuristic is the distance left, measured at the center of mass, divided by the
  fastest speed `Params` allow (`run_speed` on seven courses), less 30 cm per hold
  for the push of a grab. Tests check the premise on every step of a weighted search
  of each course and of plain A* on the courses with grabs.
- The first search drowned in slack: slides on open ground. Offering a slide only near
  something to slide under made plain A* solve all eight courses in under three
  seconds; its routes match the autopilot on five and beat it by 0.66 to 3.53 s on
  three.
- Greedy finds routes in a few hundred expansions at most, up to 6.9 s slower; weighted
  A* ($w = 1.5$) is within 3% of A*, with far fewer expansions where A* works hardest.
- The search is resumable; the game solves the active course on a thread natively and
  2,000 nodes per frame in a browser, shows the verdict, and races the route as the
  ideal ghost until you have a run of your own.

## Exercises

1. Shrink the window from 24 ticks to 8 and measure A* on the eight courses. What
   happens to the expansions, the steps and the time, and why do the routes not change?
   *Hint:* a press can still fall on any tick; count how many pass children a run of
   12 seconds makes.
2. Remove `something_to_slide_under` from `Choice::useful` and solve the warped course
   with $w$ = 1, 1.5, 2 and 3. Plot expansions against $w$.
   *Hint:* `--max-nodes` keeps a drowning search short.
3. Add a choice, "stop": release RIGHT for one tick. Which course gets a faster route,
   if any, and what does it cost in expansions?
   *Hint:* a stop slows the runner down, so think about where waiting could pay: a
   cannonball, a swinging rope.
4. Make greedy break ties toward the faster node and compare its routes on gaps.
   *Hint:* `Entry`'s ordering is shared by all strategies; the priority alone differs.
5. Build a course where the autopilot fails and A* succeeds, and save it in
   `assets/courses/`.
   *Hint:* the autopilot takes one decision at a time; make a jump that is only worth
   it because of the second press after it.
