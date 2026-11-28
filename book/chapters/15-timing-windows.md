# Chapter 15 · Timing Windows and the Drum Lane

A route tells you which keys to press and on which tick. A player can't press on a
tick; a player presses within some tens of milliseconds of the right moment, and the
question that matters for a course is how many. The original game showed it as a
"taiko-style drum lane": the key prompts scroll toward a line, and their spacing shows
the rhythm of the course. PLAN.md asks for that lane, with windows measured by the
simulator: move each press a tick at a time and see when the run stops working.

The plan's sentence hides a question that took three attempts to answer: *stops working
how?* This chapter is about that question. The answer gives each press of a route a
window, gives each route a difficulty (its narrowest window), and gives the game a drum
lane in which a wide note is an easy press and a thin one a precise press.

**In this chapter you will learn:**

- why "move one press, keep the others" makes nearly every window one tick wide, and
  why "move one press, re-plan the rest" makes them all as wide as the probe allows;
- how a scripted search, the same keys in the same order, defines a window that
  matches what a player does;
- why a window needs a pace limit (cannonballs) and a large enough probe budget (false
  misses);
- how windows are measured a slice at a time, like the search;
- what the windows of the eight courses say about them, including a trick the solver
  found on the warped wall;
- how the drum lane draws the windows and grades your presses.

## What a window is

### First attempt: keep every other press

The plan's description reads naturally as: take the route's plan, move press $i$ by
$\delta$ ticks, keep every other press at its own tick, and play the plan; the window is
the range of $\delta$ for which the run still finishes. That is what the first version
did, and on the training course the windows looked reasonable. On the bars course every
press had a window of one tick, including a jump at 0.63 s on flat ground.

The reason is in the plan's representation. A jump at full speed one tick earlier lands
one tick earlier, and the run is not quite the same afterward: a different landing tick,
a brace that starts on another tick, a few millimeters elsewhere. The later presses,
pinned to their absolute ticks, were chosen by A* for the original run, and A* chooses
them at the very edge of what works (ties go to the deepest node, and the deepest node
presses last). A millimeter later in the run, a press at the edge misses. The window of
the first press measured the fragility of all the presses after it.

A player doesn't play that way. Jump a little early and you adjust the next jump; you
don't press it on the tick the route said.

### Second attempt: re-plan the rest

So the second version moved press $i$, played the run up to it, and asked a search
whether the course could still be finished from there. Now every window was as wide as
the probe allowed (half a second each way) on most courses. Jump the training course's
gap half a second early, and you land before the gap; the re-plan simply adds another
jump. The window said the press doesn't matter, when it means the press can be replaced.

Capping the re-plan at the route's number of presses didn't fix it: on the cannons
course, the presses that remained could be spent anywhere, so every window was again
full.

### Third attempt: the same keys, in order

What a player adapts is the *timing* of what follows, not the keys. So a moved press
works if the route's remaining presses, the same keys in the same order, can still be
played at some ticks and finish the course. That is a search with a script: at each
node only the next key of the script may be pressed, and a finish counts only when the
script is used up.

```rust
/// Allow only these choices, in this order, and count a finish only once all of
/// them are used: "can these presses, at some ticks, still finish the course?"
/// Must be set before the first [`Search::run`].
pub fn with_script(mut self, script: Vec<Choice>) -> Search {
    self.script = Some(script);
    self
}
```

Two details make it work. In `expand`, a choice that is not the script's next is
skipped. And the duplicate key gains the position in the script: the same state with
one press used and with two used are different nodes, because what may follow differs.
(Without that, the state with fewer presses would count as "cheaper" and win, and the
script would be skipped.)

The search starts in the middle of the run, so it needs `Search::resume`, which takes
the state and the presses that led to it. A route found from there is the prefix
followed by the presses found, and it replays from the spawn like any other.

### Pace

The scripted windows were believable on seven courses. On the cannons course, every
window was still a full second. A cannonball only knocks the runner back (Chapter 12):
jump at the wrong time, get hit, stumble, and finish anyway, half a second later. So a
moved press must also keep the pace: the run must finish within a quarter of a second
of the route.

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Window {
    pub press: Press,
    /// How many ticks earlier the press still lets the run finish.
    pub early: u32,
    /// How many ticks later.
    pub late: u32,
}

impl Window {
    /// Ticks in the window, the press's own included.
    pub fn width(&self) -> u32 {
        self.early + self.late + 1
    }
}

/// Each probe's search may expand this many nodes; past it, the moved press counts as
/// a miss. A miss is the safe answer: a window is never shown wider than it is. At
/// 4,000 nodes, misses made some windows 1 tick wide that are about 90 wide; from 100,000
/// to 1,000,000 no window of the eight courses changes.
const PROBE_NODES: usize = 100_000;

/// A moved press must still let the run finish within this many ticks of the route:
/// a quarter of a second. Without it, a jump over a cannonball would have a window of
/// any width, since a hit only knocks the runner back.
pub const PACE_TICKS: u32 = 30;
```

### The probe budget

Each probe of a moved press is a search, and a search has a node limit. The first limit
was 4,000 nodes, to keep the windows cheap. With it, the warped course's first jump had
a window of one tick. Raising the limit to 100,000 gave the same press 91 ticks: the
small limit had cut off searches that would have succeeded, and each cut counted as a
miss. A miss is the safe answer (a window is never shown wider than it is), but a window
of one tick where there are 91 is not safe, it is wrong. From 100,000 to 1,000,000
nodes no window of the eight courses changes, so the limit is 100,000.

## Measuring windows a slice at a time

A course's windows take several hundred probes (up to 120 per press), and a probe up
to 100,000 nodes. Natively, search and windows together take under a second on every
course but the cannons (about 2.2 s, nearly all of it the search). In a browser the
work must be spread over frames like the search, so `WindowSearch` keeps the probe in
progress and spends a budget of node expansions across probes:

```rust
/// The windows of a route's presses, measured a slice at a time: a game can spread
/// the work over frames, as it does the search (Chapter 14).
pub struct WindowSearch {
    track: Track,
    plan: Plan,
    reach: u32,
    /// The route's own time plus `PACE_TICKS`.
    max_ticks: u32,
    done: Vec<Window>,
    /// The window of the press being measured, so far.
    early: u32,
    late: u32,
    probing_late: bool,
    /// The probe in progress, if any.
    probe: Option<Box<Search>>,
}

/// A probe of one moved press.
enum Probe {
    /// Decided without a search: the moved press finished, fell, or is out of range.
    Known(bool),
    /// A search to run: can the rest of the route still be played?
    Search(Box<Search>),
}

impl WindowSearch {
    /// Measure at most `reach` ticks each way. `max_ticks` is the longest run the plan
    /// may take; the windows allow its own time plus `PACE_TICKS`.
    pub fn new(track: &Track, plan: Plan, reach: u32, max_ticks: u32) -> WindowSearch {
        let route = run_plan(track, &plan, max_ticks).0.tick;
        WindowSearch {
            track: track.clone(),
            plan,
            reach,
            max_ticks: route + PACE_TICKS,
            done: Vec::new(),
            early: 0,
            late: 0,
            probing_late: false,
            probe: None,
        }
    }

    /// The next probe of press `i`: moved one tick farther on the current side. The
    /// presses before it stay; the ones after it become the script.
    fn next_probe(&self, i: usize) -> Probe {
        let presses = &self.plan.presses;
        let press = presses[i];
        let d = if self.probing_late {
            self.late
        } else {
            self.early
        } + 1;
        let floor = presses[..i].last().map_or(0, |p| p.tick + 1);
        let tick = if self.probing_late {
            Some(press.tick + d)
        } else {
            press.tick.checked_sub(d).filter(|&t| t >= floor)
        };
        let Some(tick) = tick.filter(|_| d <= self.reach) else {
            return Probe::Known(false);
        };
        let mut prefix = Plan {
            presses: presses[..=i].to_vec(),
        };
        prefix.presses[i].tick = tick;
        let s = state_at(&self.track, &prefix, tick + 1);
        match s.mode {
            Mode::Finished => Probe::Known(s.tick <= self.max_ticks),
            Mode::Fallen => Probe::Known(false),
            _ => {
                let limits = Limits {
                    max_nodes: PROBE_NODES,
                    max_ticks: self.max_ticks,
                };
                let rest = presses[i + 1..].iter().map(|p| p.choice).collect();
                let search =
                    Search::resume(&self.track, s, prefix, Strategy::QUICK, limits)
                        .with_script(rest);
                Probe::Search(Box::new(search))
            }
        }
    }

    /// The press being measured moved one tick farther on the current side, or not.
    fn record(&mut self, press: Press, fits: bool) {
        match (fits, self.probing_late) {
            (true, false) => self.early += 1,
            (true, true) => self.late += 1,
            (false, false) => self.probing_late = true,
            (false, true) => {
                self.done.push(Window {
                    press,
                    early: self.early,
                    late: self.late,
                });
                (self.early, self.late, self.probing_late) = (0, 0, false);
            }
        }
    }

    /// Spend about `budget` node expansions. `Some` with every window once all are
    /// measured.
    pub fn run(&mut self, budget: usize) -> Option<&[Window]> {
        let mut left = budget;
        while left > 0 {
            let i = self.done.len();
            let Some(&press) = self.plan.presses.get(i) else {
                break;
            };
            let fits = match self.probe.take() {
                Some(mut search) => {
                    let chunk = left.min(1_000);
                    left -= chunk;
                    match search.run(chunk) {
                        Status::Searching => {
                            self.probe = Some(search);
                            continue;
                        }
                        status => matches!(status, Status::Solved(_)),
                    }
                }
                None => {
                    // Playing the prefix costs about as much as expanding a node.
                    left -= 1;
                    match self.next_probe(i) {
                        Probe::Known(fits) => fits,
                        Probe::Search(search) => {
                            self.probe = Some(search);
                            continue;
                        }
                    }
                }
            };
            self.record(press, fits);
        }
        (self.done.len() == self.plan.presses.len()).then_some(&self.done)
    }
}

/// Every window at once.
pub fn timing_windows(
    track: &Track,
    plan: &Plan,
    reach: u32,
    max_ticks: u32,
) -> Vec<Window> {
    let mut search = WindowSearch::new(track, plan.clone(), reach, max_ticks);
    loop {
        if let Some(windows) = search.run(100_000) {
            return windows.to_vec();
        }
    }
}
```

Each press is measured outward, earlier first and then later, one tick per probe,
stopping at the first tick that doesn't work: a window is the run of ticks around the
press, not every tick that happens to work. A press never moves onto or before the tick
of the press that precedes it (`floor` in `next_probe`), so the order of the keys is
kept. Playing the run up to a moved press costs one unit of the budget, about what a
node costs; a probe that this decides (the run finished or fell on the moved press
itself) needs nothing more, and a probe that needs a search runs it in chunks of at
most 1,000 nodes, so one probe can span several slices.

The test checks the windows of the gaps course against what the course should give, and
that measuring in slices of 500 gives the same windows:

```rust
fn windows_measure_each_press_of_the_route() {
    let track = track("gaps");
    let Status::Solved(route) = solve(&track, Strategy::QUICK, Limits::default()).0
    else {
        panic!("gaps has a route");
    };
    let windows = timing_windows(&track, &route.plan, 60, 72_000);
    let presses: Vec<_> = windows.iter().map(|w| w.press).collect();
    assert_eq!(presses, route.plan.presses);
    for w in &windows {
        // The route jumps each gap at the last moment: a tick later, it falls...
        assert_eq!(w.late, 0, "{w:?}");
        // ...but a jump can come a good third of a second earlier and still carry.
        assert!(w.early >= 30, "{w:?}");
    }
    // Measured in slices, the windows are the same.
    let mut search = WindowSearch::new(&track, route.plan.clone(), 60, 72_000);
    let sliced = loop {
        if let Some(found) = search.run(500) {
            break found.to_vec();
        }
    };
    assert_eq!(sliced, windows);
    let d = difficulty(&windows).unwrap();
    assert_eq!(
        d.narrowest,
        windows.iter().map(|w| w.width()).min().unwrap()
    );
}
```

## What the windows say

`cc-cli solve --windows` prints them:

```sh
cargo run -p cc-cli --release -- solve training --windows
```

```text
A*: 38311 expanded, 64223 kept, 727932 duplicates, 1673296 steps, 0.086 s
route: Finished in 11.717 s (1406 ticks), 4 presses, hash 049e14e27c3256b3
    378    3.150 s  jump   W    window  61 ticks (508 ms): -60 / +0
    507    4.225 s  jump   W    window  35 ticks (291 ms): -34 / +0
    672    5.600 s  slide  S    window  61 ticks (508 ms): -60 / +0
    864    7.200 s  jump   W    window  57 ticks (475 ms): -56 / +0
difficulty: narrowest window 35 ticks (291 ms), mean 53.5 ticks
```

The windows are lopsided: up to 60 ticks earlier (the measurement stops at half a
second), never later. A* presses at the last moment, as Chapter 14 explained, so on
this course its route sits at the late edge of every window. The gap can be jumped half
a second early, because a jump at 7 m/s carries about 6 m and the gap is 2.5 m wide; it
can't be jumped a tick late. The wall is the hardest press: a jump more than 34 ticks
early comes down on the wall instead of over it.

The difficulty of a route is its narrowest window, the moment that asks the most of a
player. For the eight courses:

| Course | Presses | Narrowest | Mean | The hardest press |
|---|---|---|---|---|
| flat | 0 | none | none | nothing to press |
| gaps | 4 | 333 ms | 52.5 ticks | the last gap |
| training | 4 | 291 ms | 53.5 ticks | the jump over the wall |
| warped | 5 | 16 ms | 49.4 ticks | the grab of the second wall |
| bars | 7 | 8 ms | 28.0 ticks | the jump to the bars |

| Course | Presses | Narrowest | Mean | The hardest press |
|---|---|---|---|---|
| rope | 2 | 341 ms | 44.5 ticks | the jump to the rope |
| bounce | 1 | 58 ms | 7.0 ticks | the jump on the bed |
| cannons | 3 | 491 ms | 59.7 ticks | the jumps over the balls |

Three courses have a press that a person can hardly make: 8 ms on the bars, 16 ms on
the warped course, 58 ms on the bounce. These are the *fastest* routes, and the fastest
route is not the friendliest: it takes every press at an edge and every shortcut. The
bars route runs off the end of the runway and jumps on the last tick of coyote time
(Chapter 4), catches the third monkey bar, lets go 0.09 s later and flies over the
rest. That saves 3.53 s, and the jump's window is a single tick, the route's own,
with no room on either side. That is the material of Chapter 17's "make it easier",
which moves pieces to widen the narrowest window.

The warped course's route has a press no person would think of: a let go at 5.725 s, in
the middle of the pull-up onto the warped wall. The trace shows what it does:

```sh
cargo run -p cc-cli --release -- solve warped --out /tmp/warped.tape.ron
cargo run -p cc-cli --release -- run warped /tmp/warped.tape.ron --trace 100000 \
    | awk '$1 >= 530 && $1 <= 710'
```

```text
   536    4.467  29.800   0.926   0.000   5.603  WallRun                  RIGHT          WALL_RUN
   565    4.708  29.800   1.983   0.000   0.000  Ledge { hand: Right, x: 30.0, top: 4.0, face: 1 } RIGHT|GRAB_R   GRABBED
   688    5.733  29.817   4.000   0.000   0.000  Airborne                 RIGHT          RELEASED
   689    5.742  29.817   4.000   0.033   0.000  Running                  RIGHT          LANDED
```

Letting go when the feet reach the top of the wall ends the pull-up there: the body is
in the air for one tick and lands on the top. The same run holding on would finish the
climb at tick 711 (measured by playing the plan without the release), so the release
saves 22 ticks, 0.18 s. The route does it again at 9.375 s, on top of the 1.9 m wall.
Nothing in the rules forbids it, and nothing in the rules intended it. A search finds
what the rules allow, not what the designer meant, which is one more reason to have a
referee that can be searched: the shortcut is now known, measured, and a decision for
the primitives table rather than a discovery by a player.

## The drum lane

### Notes as windows

The lane is a `bevy_ui` strip above the help line, in `crates/cc-game/src/drum.rs`.
Its scale is fixed: 240 pixels per second of run time, and the line where you press is
120 pixels from the left.

```rust
/// Pixels per second of run time.
const PX_PER_S: f32 = 240.0;
/// Where the line is, from the strip's left edge.
const LINE_PX: f32 = 120.0;
const HEIGHT_PX: f32 = 40.0;

#[derive(Component)]
struct Lane;

/// One note: the window it stands for.
#[derive(Component)]
struct Note(Window);
```

When the solver's verdict arrives (Chapter 14), each window becomes a note: a box as
long as the window, in the color of its key, with the key's letter on it and a dark
marker where the route itself presses:

```rust
/// The color of a key's notes.
fn color(choice: Choice) -> Color {
    match choice {
        Choice::Press(Input::JUMP) => Color::srgb(0.35, 0.75, 0.95),
        Choice::Press(Input::DOWN) => Color::srgb(0.95, 0.6, 0.2),
        Choice::Press(_) => Color::srgb(0.7, 0.5, 0.95),
        Choice::Release => Color::srgb(0.95, 0.85, 0.3),
    }
}

/// A new verdict: one note per window, inside the lane.
fn spawn_notes(
    mut commands: Commands,
    verdict: Res<Verdict>,
    lane: Single<Entity, With<Lane>>,
    old: Query<Entity, With<Note>>,
) {
    for note in &old {
        commands.entity(note).despawn();
    }
    let Verdict::Solved { windows, .. } = &*verdict else {
        return;
    };
    for &window in windows {
        let width = seconds(window.width()) * PX_PER_S;
        // Where in the note the route's own press is.
        let marker = seconds(window.early) * PX_PER_S;
        let (_, key) = window.press.choice.label();
        commands.entity(*lane).with_child((
            Note(window),
            Node {
                position_type: PositionType::Absolute,
                width: px(width.max(4.0)),
                height: percent(100),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            BackgroundColor(color(window.press.choice).with_alpha(0.55)),
            children![
                (
                    Node {
                        position_type: PositionType::Absolute,
                        left: px(marker),
                        width: px(2),
                        height: percent(100),
                        ..default()
                    },
                    BackgroundColor(Color::srgb(0.1, 0.1, 0.12)),
                ),
                (Text::new(key), label(16.0)),
            ],
        ));
    }
}
```

A wide note is an easy press. A thin one, such as the bars course's jump to the bars,
is a press to practice. The marker shows where in the window the route presses, often
at an edge (the late edge for every press of the training course; the early edge for
the let-gos on the bars and the rope), so aiming at the middle of a note is safer than
following the route.

Every frame, the notes move with the run's clock (interpolated by the fixed clock's
overstep, like the runner; Chapter 8) and are graded:

```rust
/// Move the notes with the run's clock, and color the ones that have passed.
fn scroll_notes(
    phase: Res<State<Phase>>,
    run: Res<Run>,
    fixed: Res<Time<Fixed>>,
    mut lane: Single<&mut Visibility, With<Lane>>,
    mut notes: Query<(&Note, &mut Node, &mut BackgroundColor)>,
) {
    **lane = match phase.get() {
        Phase::Menu | Phase::Edit | Phase::Lab => Visibility::Hidden,
        _ => Visibility::Inherited,
    };
    let now = (run.current.tick as f32 + fixed.overstep_fraction()) / TICK_HZ as f32;
    for (Note(window), mut node, mut background) in &mut notes {
        let start = window.press.tick.saturating_sub(window.early);
        let t = seconds(start);
        node.left = px(LINE_PX + (t - now) * PX_PER_S);
        let end = window.press.tick + window.late;
        let base = color(window.press.choice);
        background.0 = if pressed_in(&run.tape, window) {
            Color::srgb(0.3, 0.85, 0.35)
        } else if run.current.tick > end {
            Color::srgb(0.85, 0.25, 0.25).with_alpha(0.7)
        } else {
            base.with_alpha(0.55)
        };
    }
}
```

A note turns green as soon as the run takes its decision inside the window, and red
when the window has passed without it. The decision is read from the run's own tape,
where a press is a button that became held and a release is the grab keys that stopped
being held:

```rust
/// Did the run take this decision inside the window? A press is a button that became
/// held; a release is the grab keys that stopped being held.
fn pressed_in(tape: &Tape, window: &Window) -> bool {
    let (from, to) = (
        window.press.tick.saturating_sub(window.early),
        window.press.tick + window.late,
    );
    // Each change beside the mask held before it.
    let held_before =
        std::iter::once(Input::NONE).chain(tape.changes.iter().map(|&(_, held)| held));
    tape.changes
        .iter()
        .zip(held_before)
        .any(|(&(tick, now), before)| {
            let edge = match window.press.choice {
                Choice::Press(button) => now.pressed_since(before).has(button),
                Choice::Release => {
                    let grabs = Input::GRAB_L | Input::GRAB_R;
                    before.0 & grabs.0 != 0 && now.0 & grabs.0 == 0
                }
            };
            edge && (from..=to).contains(&tick)
        })
}
```

This is the only place in the game that looks for edges in a tape, and it looks after
the fact, to grade; the simulator derived the same edges itself when the run happened
(Chapter 4).

![The training course at 5.34 s, replaying the golden run: the line is inside the slide note's window, with the route's own press marked at the note's right edge; the next jump's note follows. The HUD gives the solver's verdict: fastest 11.72 s, hardest press 291 ms.](../images/screens/ch15_drum_lane.png)

### What the lane is not

The lane shows the solver's route. Once a player leaves it (a slower start, a different
way over an obstacle), the notes are a rhythm to aim at, not a promise: the windows were
measured on the route, with the presses before each one where the route put them. A lane
that re-measures windows from the player's actual run as it happens would need a probe
search per press per frame. The windows are measured once per course, and the lane says
what they are: the timing of the fastest run, with how much room each press has.

## How it was built

The windows were written after the search and before the game, and the three
definitions above are the order they were tried in, each found wanting by
`cc-cli solve --windows` on a course: the first by the bars (all one tick), the second
by training (a gap that could be jumped anywhere) and cannons (presses with nowhere
they mattered), the scripted one by cannons again (the pace) and warped (the probe
budget).
Each failure was visible in one line of output, which is why the command prints every
window rather than only the difficulty.

The probe budget was measured, not chosen, by comparing 4,000, 100,000 and 1,000,000
nodes on every course. The pace limit closed the cannons' windows and, it turned out,
the late side of two of the training course's: jumping the wall a little late used to
"work" by stopping against the wall and jumping again from a standstill, which
finishes, a second slower. With the pace limit that is a miss, as it should be.

Making the windows resumable came last, when the game needed them in a browser. The
first resumable version counted probes, not nodes, and a probe can be 100,000 nodes;
counting nodes spreads the work evenly over frames.

The drum lane went in with the verdict, and the screenshots chose its place: above the
help line, below everything else, so it never covers the runner.

## Common pitfalls

- **Pinning later presses to their ticks.** A route's presses are tuned to each other;
  moving one breaks the rest, and every window measures the most fragile one.
- **Re-planning without constraints.** A search will replace a press rather than adapt
  to it. Fix the keys; free their timing.
- **Forgetting that failure can be slow rather than fatal.** A hit that only costs time
  makes every window wide unless the run must keep its pace.
- **Treating a truncated probe as an answer.** A miss from a node limit is not a miss;
  measure the limit until the windows stop changing.
- **Reading the fastest route as the intended one.** It takes every edge and every
  shortcut; its windows show where a course is hard for the solver, which may be a
  shortcut nobody needs.

## Summary

- A press's window is the run of ticks around it at which the route's remaining keys,
  in order, can still be played at some ticks to a finish within 0.25 s of the route.
  It is measured by moving the press one tick at a time and running a scripted
  weighted-A* probe from there.
- The definition took three attempts: keeping the later presses pinned made the windows
  one tick wide; re-planning freely made them as wide as the probe; a script of the same
  keys, a pace limit and a probe budget of 100,000 nodes gave windows that match play.
- A route's difficulty is its narrowest window: from 491 ms (cannons) down to 8 ms, a
  single tick (bars, a jump on the last tick of coyote time). The fastest route takes
  every press at an edge and finds shortcuts, such as letting go at the top of a
  pull-up.
- `WindowSearch` measures windows a slice of node expansions at a time, like `Search`.
- The drum lane draws each window as a note as long as the window, scrolls it with the
  run's clock, and grades it green or red from the run's tape.

## Exercises

1. Change the pace limit to 10 ticks and to 60, and compare the windows of the cannons
   course and the training course.
   *Hint:* only the cannons should care about values this size; check why.
2. Make the windows symmetric for the drum lane: center each note on the middle of its
   window instead of starting it at the window's early edge. What does the marker show
   then?
   *Hint:* the note's position is computed from `press.tick - early` in `scroll_notes`.
3. Add a "perfect" grade: a press within two ticks of the route's own tick turns the
   note white instead of green.
   *Hint:* `pressed_in` already finds the tick of the edge; return it instead of a bool.
4. Decide about the warped wall's shortcut: change the ledge rule so that letting go
   above the top does not end the pull-up, add a test in `tests/cells.rs`, and see what
   the solver finds then. What happens to the golden files, and why?
   *Hint:* the golden tapes hold on until the climb ends; check whether any of them lets
   go during a pull-up before deciding whether they must be rewritten.
