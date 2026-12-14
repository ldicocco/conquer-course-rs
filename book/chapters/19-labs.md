# Chapter 19 · The Labs

The Dojo teaches the physics of the course. The Labs teach the computer science that
the rest of this book used to build it: searching, timing, determinism. The original
article had a Search Lab, which compared greedy search and A* on the same course, and
PLAN.md adds two more: a Timing Lab, a map of how the timing of presses decides a run,
and a Determinism Lab, which runs a tape twice and then changes one bit of input.

Like the Dojo, the Labs compute everything with the referee and the solver, so they are
not illustrations of the ideas but measurements of this project. One of them corrected
an expectation of mine: a changed bit of input doesn't always change the run.

**In this chapter you will learn:**

- how the Search Lab runs greedy, weighted A* and A* side by side, resumably, and
  draws the states each one explored;
- what the explored states show about each strategy on the gaps course;
- how the Timing Lab maps two presses moved together, and what the map of the rope
  course shows that a window can't;
- how the Determinism Lab flips one button on one tick, and why some flips vanish while
  one tick without RIGHT costs 0.7 seconds;
- how the Labs keep their promise not to block a frame.

## The Search Lab

### Three searches, one after the other

```rust
/// One strategy's attempt at a course.
#[derive(Clone, Debug)]
pub struct Attempt {
    pub strategy: Strategy,
    pub stats: Stats,
    /// The route's time, ticks, if it found one.
    pub ticks: Option<u32>,
    /// Where the search looked: (tick, x) of the states it kept, at most `sample`.
    pub explored: Vec<(u32, f32)>,
}

/// Each strategy on the same course with the same node limit, one after the other,
/// resumably: `run(budget)` expands about `budget` nodes and returns the attempts once
/// all three are done.
pub struct Comparison {
    track: Track,
    max_nodes: usize,
    sample: usize,
    /// The strategies still to run, in order.
    pending: VecDeque<Strategy>,
    current: Option<(Strategy, Search)>,
    done: Vec<Attempt>,
}

impl Comparison {
    pub fn new(course: &Course, max_nodes: usize, sample: usize) -> Comparison {
        Comparison {
            track: Track::new(course),
            max_nodes,
            sample,
            pending: VecDeque::from([
                Strategy::Greedy,
                Strategy::QUICK,
                Strategy::AStar,
            ]),
            current: None,
            done: Vec::new(),
        }
    }

    pub fn run(&mut self, budget: usize) -> Option<&[Attempt]> {
        let mut left = budget;
        while left > 0 {
            let Some((strategy, search)) = &mut self.current else {
                let Some(strategy) = self.pending.pop_front() else {
                    break;
                };
                let limits = Limits {
                    max_nodes: self.max_nodes,
                    ..Limits::default()
                };
                let search = Search::new(&self.track, strategy, limits);
                self.current = Some((strategy, search));
                continue;
            };
            let chunk = left.min(10_000);
            left -= chunk;
            let ticks = match search.run(chunk) {
                Status::Searching => continue,
                Status::Solved(route) => Some(route.ticks),
                Status::NoRoute | Status::OutOfNodes => None,
            };
            let all = search.explored();
            let every = all.len().div_ceil(self.sample.max(1)).max(1);
            self.done.push(Attempt {
                strategy: *strategy,
                stats: search.stats(),
                ticks,
                explored: all.step_by(every).map(|s| (s.tick, s.x)).collect(),
            });
            self.current = None;
        }
        (self.pending.is_empty() && self.current.is_none()).then_some(&self.done)
    }
}

/// All three at once: greedy, weighted A*, A*.
pub fn compare(course: &Course, max_nodes: usize, sample: usize) -> Vec<Attempt> {
    let mut comparison = Comparison::new(course, max_nodes, sample);
    loop {
        if let Some(done) = comparison.run(100_000) {
            return done.to_vec();
        }
    }
}
```

`Comparison` runs the three strategies of Chapter 14 on the same course with the same
node limit: greedy best-first, weighted A* ($w = 1.5$) and A*. It is resumable like the
search itself, because a comparison is three searches and A* alone can take a second
or two: `run(budget)` advances whichever search is current by at most 10,000 nodes per
slice. One `match` on the search's status decides what a slice ends with: still
searching, a route, or none (no route or out of nodes); only the last two record an
attempt and clear the current search. A test checks that a comparison run 777 nodes at
a time gives exactly the attempts of one run whole.

Its first version had a bug that only slicing finds. When all three searches were done,
`run` reached `self.pending.pop()?`, which returned `None`, "not finished", before it
could reach the line that reports the result. The whole-comparison wrapper then called
`run` forever, and the first test run of the crate hung until it was stopped. `None`
from an empty queue is not "not done"; the fix is to break out of the loop and let the
final check decide.

To show where each search looked, `cc-solve` gained one method: the states a search
kept, in the order it kept them.

```rust
/// Every state the search kept, in the order it kept them (Step 7: the Search Lab
/// draws where a strategy looked).
pub fn explored(&self) -> impl ExactSizeIterator<Item = &SimState> {
    self.nodes.iter().map(|n| &n.state)
}
```

The lab keeps a sample of them as (time, x) pairs, at most 4,000 in the game's window:
every `every`-th state, where `every` is the number of states divided by the sample's
size, rounded up. Because `explored` returns an `ExactSizeIterator`, its `len()` is
known without collecting the states first, and `step_by` samples them straight from the
search's nodes, which can number half a million.

### What the search saw

```sh
cargo run -p cc-cli --release -- lab search --course gaps
```

```text
greedy                      106 expanded, route 16.850 s
weighted A* (w = 1.5)       380 expanded, route 9.925 s
A*                         7784 expanded, route 9.925 s
```

The table is Chapter 14's. The plot is new: each strategy's explored states as points,
time across and distance up.

```rust
fn start_compare(lab: &mut Lab, course: &Course, mode: SolveMode) {
    let mut comparison = labs::Comparison::new(course, 500_000, 4_000);
    lab.search = Work::start(mode, move |budget| {
        comparison.run(budget).map(<[Attempt]>::to_vec)
    });
}

fn search_tab(ui: &mut egui::Ui, lab: &mut Lab, course: &Course, mode: SolveMode) {
    ui.horizontal(|ui| {
        let busy = lab.search.busy();
        if ui
            .add_enabled(!busy, egui::Button::new("Compare on this course"))
            .clicked()
        {
            start_compare(lab, course, mode);
        }
        if busy {
            ui.spinner();
        }
    });
    for a in &lab.attempts {
        let route = a.ticks.map_or("no route".to_string(), |t| {
            format!("{:.3} s", cc_sim::seconds(t))
        });
        ui.label(format!(
            "{:<22} {:>8} expanded  route {route}",
            a.strategy.to_string(),
            a.stats.expanded
        ));
    }
    Plot::new("explored")
        .legend(Legend::default())
        .show(ui, |plot| {
            for a in &lab.attempts {
                let points = plot_points(
                    a.explored
                        .iter()
                        .map(|&(tick, x)| (cc_sim::seconds(tick), x)),
                );
                plot.points(Points::new(a.strategy.to_string(), points).radius(1.0));
            }
        });
}
```

![The Search Lab on the gaps course, under the three counts of the table (greedy 106 expanded, weighted A* 380, A* 7,784): the states each strategy kept, time across and distance up. A* and weighted A* lie along one straight line at 7 m/s, with short flat spurs at the gaps; greedy's states form a second line that falls behind at every gap, where it falls in and climbs out, and ends about 6.9 s after A*'s.](../images/screens/ch19_search.png)

A run at full speed is a straight line at 7 m/s. A*'s states hug that line: the
heuristic of Chapter 14 is a bound on exactly that slope, and A* expands only nodes
whose cost plus bound is below the route's, so what it keeps stays close to the line.
Greedy's line falls behind at every gap, in flat steps where x stands still for 1.3
to 1.6 s. Greedy prefers the state that is farthest along, and a runner who has run
off the edge and is pressed against the gap's far side (x = 16.8 m at the first gap,
half the body's width short of the ground at 17 m) is farther along than one still on
the edge, about to jump (Chapter 14). So greedy's route never jumps: it falls into each
gap, grabs the far edge, climbs out and starts again from a standstill. Its route is a
staircase: run, fall in, climb out, run. The short flat spurs on A*'s line are such
states too, runners that fell in: A* looks at a few and drops them, because their time
grows while their x doesn't.

Weighted A*'s points lie on A*'s line, with fewer of them: it trusts progress more than
time, so it keeps the states that run at full speed and few of the others. On this
course that costs it nothing.

## The Timing Lab

### Two presses at once

Chapter 15 measured a window by moving one press. The Timing Lab moves two, on a grid,
and records whether the run finishes and when:

```rust
/// The timing map: the outcome of a plan with two of its presses moved, on a grid of
/// offsets. `cells[i][j]` is the finish tick (or `None`, no finish) with press `a`
/// moved by `offsets[i]` and press `b` by `offsets[j]`; the other presses stay.
/// `timing_map` gives `None` if the plan has no press `a` or `b`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TimingMap {
    pub offsets: Vec<i32>,
    pub cells: Vec<Vec<Option<u32>>>,
}

/// The map a row at a time: a row is 81 replays of the plan, a few milliseconds.
pub struct TimingSearch {
    track: Track,
    plan: Plan,
    a: usize,
    b: usize,
    map: TimingMap,
}

impl TimingSearch {
    pub fn new(
        track: &Track,
        plan: &Plan,
        a: usize,
        b: usize,
        reach: i32,
    ) -> Option<Self> {
        (a.max(b) < plan.presses.len()).then(|| TimingSearch {
            track: track.clone(),
            plan: plan.clone(),
            a,
            b,
            map: TimingMap {
                offsets: (-reach..=reach).collect(),
                cells: Vec::new(),
            },
        })
    }

    /// The outcome with press `a` moved by `da` and press `b` by `db`.
    fn cell(&self, da: i32, db: i32) -> Option<u32> {
        let mut moved = self.plan.clone();
        let shifted = |tick: u32, d: i32| tick.checked_add_signed(d);
        moved.presses[self.a].tick = shifted(self.plan.presses[self.a].tick, da)?;
        moved.presses[self.b].tick = shifted(self.plan.presses[self.b].tick, db)?;
        moved.presses.sort_by_key(|p| p.tick);
        let (end, _) = run_plan(&self.track, &moved, 72_000);
        (end.mode == cc_sim::Mode::Finished).then_some(end.tick)
    }

    /// Compute the next row; the whole map once every row is done.
    pub fn run(&mut self) -> Option<&TimingMap> {
        let rows = self.map.offsets.len();
        if let Some(&da) = self.map.offsets.get(self.map.cells.len()) {
            let row = self
                .map
                .offsets
                .iter()
                .map(|&db| self.cell(da, db))
                .collect();
            self.map.cells.push(row);
        }
        (self.map.cells.len() == rows).then_some(&self.map)
    }
}

/// The whole map at once; `None` if the plan has no press `a` or `b`.
pub fn timing_map(
    track: &Track,
    plan: &Plan,
    a: usize,
    b: usize,
    reach: i32,
) -> Option<TimingMap> {
    let mut search = TimingSearch::new(track, plan, a, b, reach)?;
    loop {
        if let Some(map) = search.run() {
            return Some(map.clone());
        }
    }
}
```

Each cell replays the plan with its first two presses moved and the others where they
were (Chapter 15's first definition of a window, which is right for a map: the map
shows what a fixed plan does, not what a player would adapt). A row of 81 cells is 81
replays, natively from about a millisecond on gaps to 15 on the rope course;
`TimingSearch` computes a row per call, so in a browser the map builds over 81 frames.
The plan is weighted A*'s route, found first with `Strategy::QUICK`, as in the editor.
`TimingMap` derives `Default`: the empty map is what the window keeps when there is
nothing to map (no route, or fewer than two presses).

The map is painted cell by cell: dark where the run doesn't finish, green where it
finishes soonest on the map (normally in the route's own time), toward orange the
later it finishes.

```rust
/// The map painted cell by cell: dark where the run does not finish, green where it
/// finishes in the fastest time on the map, through yellow to orange the later it
/// finishes. The route's own presses are the outlined cell in the middle.
fn paint_map(ui: &mut egui::Ui, map: &TimingMap) {
    let (Some(&lo), Some(&hi)) = (map.offsets.first(), map.offsets.last()) else {
        return;
    };
    let n = map.offsets.len();
    let finishes = || map.cells.iter().flatten().flatten().copied();
    let best = finishes().min().unwrap_or(0);
    let worst = finishes().max().unwrap_or(1);
    let side =
        (ui.available_height().min(ui.available_width() - 160.0) - 30.0).max(100.0);
    let cell = side / n as f32;
    let size = egui::vec2(side + 160.0, side + 24.0);
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let painter = ui.painter_at(rect);
    let origin = rect.min;
    for (i, row) in map.cells.iter().enumerate() {
        for (j, outcome) in row.iter().enumerate() {
            let color = match outcome {
                None => egui::Color32::from_rgb(28, 30, 36),
                Some(t) => {
                    let late = (t - best) as f32 / (worst - best).max(1) as f32;
                    let red = (60.0 + 190.0 * late.sqrt()) as u8;
                    let green = (200.0 - 110.0 * late) as u8;
                    egui::Color32::from_rgb(red, green, 70)
                }
            };
            let min = origin + egui::vec2(j as f32 * cell, i as f32 * cell);
            let square = egui::Rect::from_min_size(min, egui::vec2(cell, cell));
            painter.rect_filled(square, 0.0, color);
        }
    }
    let middle = (n / 2) as f32 * cell;
    let mark = egui::Rect::from_min_size(
        origin + egui::vec2(middle, middle),
        egui::vec2(cell, cell),
    );
    let stroke = egui::Stroke::new(1.5, egui::Color32::WHITE);
    painter.rect_stroke(mark, 0.0, stroke, egui::StrokeKind::Outside);
    let text = |at: egui::Vec2, s: String| {
        let font = egui::FontId::proportional(13.0);
        painter.text(
            origin + at,
            egui::Align2::LEFT_TOP,
            s,
            font,
            egui::Color32::LIGHT_GRAY,
        );
    };
    text(
        egui::vec2(0.0, side + 4.0),
        format!("second press: {lo:+} ticks (left) to {hi:+} (right)"),
    );
    text(
        egui::vec2(side + 8.0, 0.0),
        format!("first press:\n{lo:+} ticks (top)"),
    );
    text(
        egui::vec2(side + 8.0, side - 36.0),
        format!("first press:\n{hi:+} ticks (bottom)"),
    );
}
```

The let-else at the top takes the first and last offsets for the labels, and returns
before painting anything if the map is empty.

The first version used egui_plot's heatmap, which printed a value in every cell, drew
"doesn't finish" in white and numbered its axes by cell; painting 6,561 rectangles
directly was simpler than configuring it away.

### Rectangles and slopes

On the gaps course the map is a rectangle:

```text
rows: press 0 moved -40..+40 ticks (every 8); columns: press 1; '#' finishes in the route's time, '+' later, '.' no finish
 -40 #####################....................
 -32 #####################....................
 ...
  +0 #####################....................
  +8 .........................................
```

Each jump works from 40 ticks early (the edge of the map) to its own tick, and neither
cares when the other was pressed: at full speed a jump doesn't change where the runner
is afterward (the Determinism Lab below shows that in bits). Two independent windows
make a rectangle.

The command prints every eighth row and every second column; the window paints all
6,561 cells. The rope course is different:

```sh
cargo run -p cc-cli --release -- lab timing --course rope
```

```text
 -40 .........................................
 ...
 -16 .........................................
  -8 .....................###+++++++++++++++++
  +0 ....................###++++++++++++++++++
  +8 ....................##+++++++++++++++++++
 +16 ....................#++++++++++++++++++++
 +24 .....................++++++++++++++++++++
 +32 .........................................
 +40 .........................................
```

![The Timing Lab on the rope course (route 7.358 s): the jump (rows) moved from 40 ticks early to 40 late, the release (columns) likewise. Only jumps from 10 ticks early to 30 late catch the rope; for those, the release works from about its own tick on, with a ragged left edge, and the run finishes later (toward orange) the later the release. The route's own presses, outlined, sit at the green edge.](../images/screens/ch19_timing.png)

The full map says more than the printed rows. A jump more than 10 ticks early misses
the rope, and so does one more than 30 ticks late: the 41-tick window Chapter 15
measured for this jump (there around A*'s route, whose jump comes a tick later than in
the weighted route mapped here, so the same ticks read -11 / +29). For every jump
inside it, the release has a window of its own, from its own tick to the edge of the
map, and the left edge of that window is not straight: near either end of the jump's
window, the earliest release that works comes one or two ticks later. The two presses
interact. Among the runs that finish, a wedge keeps the route's time: jumps from 10
ticks early to 19 late, with a release that may come up to six ticks late after the
earliest jumps but only on one tick after the latest; a later jump leaves the release
less to spare. Every further tick of delay on the release costs time, up to 23 ticks
at the right edge. A window is a line through this map; the map shows the shape of the
whole.

## The Determinism Lab

### One bit

Chapter 5 made a promise: the same keys give the same bits. The Determinism Lab checks
it and then pokes at it, by flipping one button on one tick of a golden tape:

```rust
/// Two runs of a tape compared tick by tick.
pub struct Divergence {
    /// The final hashes of the two runs.
    pub hashes: (u64, u64),
    /// The first tick at which the states differ in any bit, if any.
    pub first: Option<u32>,
    /// How far apart the feet are, m, each tick until both runs end.
    pub distance: Vec<(u32, f32)>,
    /// The ticks at which each run ended, and whether it finished.
    pub ends: [(u32, bool); 2],
}

/// The tape with one button flipped on one tick: pressed where it was not, or not
/// pressed where it was. The smallest change of input there is.
pub fn flip(tape: &Tape, tick: u32, button: Input) -> Tape {
    let last = tape.changes.last().map_or(0, |&(t, _)| t);
    let mut out = Tape::new(tape.course);
    for t in 0..=last.max(tick) + 1 {
        let held = tape.input_at(t);
        let input = if t == tick { held ^ button } else { held };
        out.record(t, input);
    }
    out
}

/// Replay two tapes side by side on one course.
pub fn diverge(track: &Track, a: &Tape, b: &Tape, max_ticks: u32) -> Divergence {
    let mut s = [SimState::spawn(track), SimState::spawn(track)];
    let tapes = [a, b];
    let mut first = None;
    let mut distance = Vec::new();
    while (!s[0].mode.is_final() || !s[1].mode.is_final())
        && s[0].tick.max(s[1].tick) < max_ticks
    {
        for (state, tape) in s.iter_mut().zip(tapes) {
            if !state.mode.is_final() {
                let input: Input = tape.input_at(state.tick);
                step(track, state, input);
            }
        }
        let tick = s[0].tick.max(s[1].tick);
        if first.is_none() && s[0] != s[1] {
            first = Some(tick);
        }
        distance.push((tick, (s[0].x - s[1].x).abs()));
    }
    Divergence {
        hashes: (s[0].hash(), s[1].hash()),
        first,
        distance,
        ends: s
            .each_ref()
            .map(|state| (state.tick, state.mode == cc_sim::Mode::Finished)),
    }
}
```

`flip` rebuilds the tape with one button toggled on one tick: pressed where it was not,
or released where it was held, the smallest change of input there is. `held ^ button`
is the `BitXor` that `Input` implements for this: it toggles the button's bit and
leaves the others. The new tape records every tick up to one past the flip (or past
the last change), and `record` keeps only the ticks where the input changes, so the
result is an ordinary tape. `diverge` replays both tapes side by side and reports the
first tick whose states differ in any bit, how far apart the feet are every tick, how
each run ended (`each_ref` maps the array of two states without moving them), and
both final hashes.

```sh
cargo run -p cc-cli --release -- lab determinism
```

```text
twice: hashes 049e14e27c3256b3 049e14e27c3256b3, first difference None
JUMP pressed a tick early (tick 368): first difference Some(369), same final hash: true, ends (1406, true) / (1406, true), farthest apart 0.000 m
JUMP held a tick longer (tick 370): first difference Some(371), same final hash: true, ends (1406, true) / (1406, true), farthest apart 0.000 m
RIGHT let go for a tick (tick 200): first difference Some(201), same final hash: false, ends (1406, true) / (1491, true), farthest apart 4.954 m
JUMP pressed on flat ground (tick 200): first difference Some(201), same final hash: true, ends (1406, true) / (1406, true), farthest apart 0.000 m
```

The golden run twice: the same hash, no difference on any tick. That is the promise.

### Flips that vanish

I expected every flip to change the run. Three of the four don't.

**JUMP a tick early.** The states differ from tick 369, when the body leaves the ground
a tick early and is a little higher than the other on every tick of the flight. But x
is the same on every tick: in the air at full speed, x grows by `vx·DT` per tick exactly
as on the ground, so the feet are never apart along the course. Once both have landed,
y and every other field agree too, and the final hashes are equal. The first version
of the test asserted different hashes and failed; the lesson is the reverse of what I
wrote.

**JUMP held a tick longer.** A jump happens on the press (Chapter 4), so holding the
key one tick longer changes nothing physical. It changes one field: `prev_input`, the
keys of the previous tick, from which the next tick's presses are derived. That field
differs for one tick (tick 371) and then agrees again. The states were different in
one bit; the run was the same.

**JUMP on flat ground.** A jump at full speed on open ground, landing on open ground:
the same as the early jump, a hop that leaves no trace.

The referee forgets: differences that don't change where the runner is, how fast, or
what it holds are absorbed, bit for bit. That is not a weakness of determinism; it is
what makes a tape short and a ghost robust.

### A tick that costs 0.7 seconds

**RIGHT let go for one tick** at 1.67 s is different. The runner loses one tick of
acceleration, which it makes up at once: the runs are 1.2 mm apart along the course.
For the next eight seconds the two runs stay within millimeters, and the plot is flat.
Then they part by 5 m.

![The Determinism Lab: RIGHT let go for one tick at 200. The distance between the two runs stays near zero until 9.7 s, rises to 4.95 m within about a second, stays there until the golden run finishes at 11.7 s, and falls back to zero as the flipped run reaches the finish 85 ticks later. Final hashes 049e14e27c3256b3 and c2a164162eb7259b.](../images/screens/ch19_determinism.png)

A trace of both runs at the 3.1 m drop near the end of the course shows why. The
golden run lands on tick 1160, braced: its tape holds DOWN from tick 1066 to 1160. The
flipped run, 1.2 mm behind, lands on tick 1161, when the tape has already let go of
DOWN. It lands hard: its speed drops to 2.8 m/s, a 48-tick stumble slows it to a stop,
and it finishes 85 ticks late.

```text
golden 1160 x 65.684 y -2.500 vx 7.000 Running LANDED|BRACED
flipped 1161 x 65.741 y -2.500 vx 2.800 Stumbling { ticks_left: 48 } LANDED|HARD_LANDING
```

A millimeter became 0.7 seconds, not because the referee is chaotic, but because a
tape is pinned to ticks. The tape braces until tick 1160 because the run it recorded
landed on tick 1160; any run that lands a tick later finds the brace gone. This is the
same fragility Chapter 15 met in its first definition of a window, from the other side:
a recorded tape is a plan for one exact run, and a player (or a solver) that adapts
would simply hold DOWN a tick longer.

```rust
fn a_tape_replays_the_same_and_one_bit_changes_the_rest() {
    let course = load("training");
    let track = Track::new(&course);
    let g = golden("training");
    let same = diverge(&track, &g.tape, &g.tape, 72_000);
    assert_eq!(same.hashes.0, same.hashes.1);
    assert_eq!(same.first, None);
    assert_eq!(same.hashes.0, g.expected.final_hash);
    // The first jump is pressed on tick 369. Pressed one tick early instead: the runs
    // part on that tick (the state after it is tick 369)... and meet again. At full
    // speed x grows by the same step whether the body is in the air or not, so once
    // both have landed they are the same bits, and the final hashes are equal.
    let jump = g.tape.changes[1].0;
    let early = flip(&g.tape, jump - 1, Input::JUMP);
    let d = diverge(&track, &g.tape, &early, 72_000);
    assert_eq!(d.first, Some(jump));
    assert_eq!(d.hashes.0, d.hashes.1);
    // RIGHT let go for one tick on flat ground: the runner loses a little speed, every
    // later press comes at a slightly different place, and the run ends 85 ticks later.
    let lag = flip(&g.tape, 200, Input::RIGHT);
    let d = diverge(&track, &g.tape, &lag, 72_000);
    assert_eq!(d.first, Some(201));
    assert_ne!(d.hashes.0, d.hashes.1);
    assert_eq!((d.ends[0].0, d.ends[1].0), (1406, 1491));
}
```

## Not blocking a frame

Both computer-science labs are long in a browser: a comparison is up to three searches,
a map 6,561 replays. Their first versions ran as one slice of `Work`, "resumable" in
name only, which natively is fine (another thread) and in a browser would have frozen
the page for a second or more. Chapter 14 set the rule that nothing blocks a frame, so
both became resumable: the comparison by node budget, the map by rows. The Dojo's
lessons stay direct: a few thousand steps each. In the browser build, opened in headless
Chrome with `&lab=search` on the gaps course, the Search Lab showed the same three lines
and the same counts as natively (112, 465 and 7,787 expansions at the time), computed a
slice per frame.

## How it was built

The data came first (`cc-lab`), measured with `cc-cli lab`, then the window. The
Determinism Lab's first test encoded my expectation (a flip changes the final hash) and
failed on the very first flip; the command's output then showed which flips vanish and
which matter, and the trace explained the one that mattered. The Search Lab's hang was
found by the first test run, and the slice test was written to keep it found. The
heatmap was replaced after its first screenshot, and the determinism tab's default
changed from the flip that vanishes to the one that matters after its first screenshot
showed a flat line.

Two candidate "trap" courses for the Search Lab, made to lure greedy into a dead end,
were measured and not kept. On the first, greedy found the route in 45 expansions. The
second, a crawl tunnel with a dead-end road on its roof, did trap greedy (130,828
expansions, a route 2.4 s slower), but A* needed 145,580 expansions on it too, so it
showed the trap and not the contrast. The gaps course shows the contrast plainly, and
the plot of explored states shows its cause.

## Common pitfalls

- **Returning "not done" from an empty queue.** In a resumable loop, `?` on `pop` is a
  trap: decide completion explicitly.
- **Resumable in name only.** A job that does all its work in its first slice blocks
  the frame like any other.
- **Expecting every bit to matter.** The referee absorbs differences that don't change
  position, speed or grip; measure before you claim chaos.
- **Blaming the referee for a tape's fragility.** A tape is pinned to ticks; a run that
  drifts by a tick meets inputs meant for another run.

## Summary

- The Search Lab runs greedy, weighted A* and A* resumably on the active course and
  plots the states each kept: on gaps, A* and weighted A* hug the full-speed line, and
  greedy's staircase falls into every gap.
- The Timing Lab maps the first two presses moved over ±40 ticks: independent windows
  are a rectangle (gaps); interacting ones bend its edges (rope).
- The Determinism Lab flips one button on one tick of the golden training tape. A jump
  a tick early, held a tick longer or on open ground parts the states and then
  reconverges to the same final hash; RIGHT let go for one tick leaves the run 1.2 mm
  behind, which makes it land a tick after the tape's brace ends, and costs 0.71 s.
- Every lab is computed by the referee, tested, and resumable where it is long.

## Exercises

1. Plot the explored states of the warped course with and without
   `something_to_slide_under` (Chapter 14) and look at where the drowned search spent its
   nodes.
   *Hint:* `Comparison::new` takes any course; give `Choice::useful` a flag.
2. Add a third axis to the Timing Lab: a slider that picks which pair of presses to map.
   *Hint:* `TimingSearch::new` takes the two indices.
3. Make the Determinism Lab find, automatically, the flip of RIGHT (one tick, anywhere in
   the run) that costs the most time, and the latest tick at which a flip still costs
   nothing.
   *Hint:* 1,400 flips are 1,400 replays: run them as `Work`.
4. Replay the flipped tape of RIGHT at tick 200 with the brace extended by one tick, and
   check that it then finishes in 1,406 ticks.
   *Hint:* `flip(&flip(tape, 200, RIGHT), 1160, DOWN)`.
