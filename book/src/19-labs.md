# The Labs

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
{{#include ../../crates/cc-lab/src/labs.rs:search}}
```

`Comparison` runs the three strategies of Chapter 14 on the same course with the same
node limit: greedy best-first, weighted A* ($w = 1.5$) and A*. It is resumable like the
search itself, because a comparison is three searches and A* alone can take a second
or two: `run(budget)` advances whichever search is current by at most 10,000 nodes per
slice. A test checks that a comparison run 777 nodes at a time gives exactly the
attempts of one run whole.

Its first version had a bug that only slicing finds. When all three searches were done,
`run` reached `self.pending.pop()?`, which returned `None`, "not finished", before it
could reach the line that reports the result. The whole-comparison wrapper then called
`run` forever, and the first test run of the crate hung until it was stopped. `None`
from an empty queue is not "not done"; the fix is to break out of the loop and let the
final check decide.

To show where each search looked, `cc-solve` gained one method: the states a search
kept, in the order it kept them.

```rust
{{#include ../../crates/cc-solve/src/search.rs:explored}}
```

The lab keeps a sample of them, at most 4,000, as (time, x) pairs.

### What the search saw

```sh
cargo run -p cc-cli --release -- lab search --course gaps
```

```text
greedy                      112 expanded, route 17.717 s
weighted A* (w = 1.5)       465 expanded, route 9.925 s
A*                         7787 expanded, route 9.925 s
```

The table is Chapter 14's. The plot is new: each strategy's explored states as points,
time across and distance up.

```rust
{{#include ../../crates/cc-game/src/lab.rs:search_tab}}
```

![The Search Lab on the gaps course: the states each strategy kept, time across and distance up. A* and weighted A* lie along one straight line, running at 7 m/s with short flat steps at the gaps; greedy's states form a second line that falls behind at every gap, where it stood still before jumping, and ends seven seconds later.](../images/screens/ch19_search.png)

A run at full speed is a straight line at 7 m/s. A*'s states hug that line: the
heuristic of Chapter 14 is a bound on exactly that slope, and A* expands only nodes
whose cost plus bound is below the route's, so what it keeps stays close to the line.
Greedy's line falls behind at every gap, in flat steps where x stands still for more
than a second. Greedy prefers the state that is farthest along, and before a gap the
farthest state is the one that has stopped at its edge; a jump from there is possible
but slow, and greedy expands it before any state that is still behind the edge, such
as the ones that would jump at speed. Its route is a staircase: run, stop at the edge,
jump, run.

Weighted A*'s points lie on A*'s line, with fewer of them: it trusts progress more than
time, so it keeps the states that run at full speed and few of the others. On this
course that costs it nothing.

## The Timing Lab

### Two presses at once

Chapter 15 measured a window by moving one press. The Timing Lab moves two, on a grid,
and records whether the run finishes and when:

```rust
{{#include ../../crates/cc-lab/src/labs.rs:timing}}
```

Each cell replays the plan with its first two presses moved and the others where they
were (Chapter 15's first definition of a window, which is right for a map: the map
shows what a fixed plan does, not what a player would adapt). A row of 81 cells is 81
replays, a few milliseconds; `TimingSearch` computes a row per call, so the map builds
over a few dozen frames.

The map is painted cell by cell: dark where the run doesn't finish, green where it
finishes in the route's time, toward orange the later it finishes.

```rust
{{#include ../../crates/cc-game/src/lab.rs:paint_map}}
```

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

The rope course is different:

```text
 -40 .........................................
 ...
  -8 .........................................
  +0 ...................##++++++++++++++++++++
  +8 ...................#+++++++++++++++++++++
 +16 ...................++++++++++++++++++++++
 +24 ...................++++++++++++++++++++++
 +32 ....................+++++++++++++++++++++
 +40 .........................................
```

![The Timing Lab on the rope course: the jump (rows) moved from 40 ticks early to 40 late, the release (columns) likewise. Nothing works with an early jump; with a later jump, the release works from about its own tick on, with a slanted left edge, and the run finishes later (toward orange) the later the release. The route's own presses, outlined, sit at the green edge.](../images/screens/ch19_timing.png)

No early jump catches the rope (Chapter 15 measured the jump's window as two ticks
early at most). A later jump does, up to about a third of a second, and then the
release has a window of its own whose left edge slants: a later jump means a later
catch, and the release can't come before the swing that needs it. The two presses
interact. And among the runs that finish, only a sliver keeps the route's time: on this
map, every tick of delay on the release costs time. A window is a line through this
map; the map shows the shape of the whole.

## The Determinism Lab

### One bit

Chapter 5 made a promise: the same keys give the same bits. The Determinism Lab checks
it and then pokes at it, by flipping one button on one tick of a golden tape:

```rust
{{#include ../../crates/cc-lab/src/labs.rs:determinism}}
```

`flip` rebuilds the tape with one button toggled on one tick: pressed where it was not,
or released where it was held, the smallest change of input there is. `diverge` replays
both tapes side by side and reports the first tick whose states differ in any bit, how
far apart the feet are every tick, and both final hashes.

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

![The Determinism Lab: RIGHT let go for one tick at 200. The distance between the two runs stays near zero for eight seconds, rises to 4.95 m at about 9.7 s, stays there, and falls back to zero at the finish, 85 ticks later for the flipped run. Final hashes 049e14e27c3256b3 and c2a164162eb7259b.](../images/screens/ch19_determinism.png)

A trace of both runs at the 3.1 m drop near the end of the course shows why. The
golden run lands on tick 1160, braced: its tape holds DOWN from tick 1066 to 1160. The
flipped run, 1.2 mm behind, lands on tick 1161, when the tape has already let go of
DOWN. It lands hard, stumbles for 48 ticks at 2.8 m/s, and finishes 85 ticks late.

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
{{#include ../../crates/cc-lab/tests/lessons.rs:determinism_test}}
```

## Not blocking a frame

Both computer-science labs are long in a browser: a comparison is up to three searches,
a map 6,561 replays. Their first versions ran as one slice of `Work`, "resumable" in
name only, which natively is fine (another thread) and in a browser would have frozen
the page for a second or more. Chapter 14 set the rule that nothing blocks a frame, so
both became resumable: the comparison by node budget, the map by rows. The Dojo's
lessons stay direct: a few thousand steps each. In the browser build, opened in headless
Chrome with `&lab=search` on the gaps course, the Search Lab showed the same three lines
and the same counts as natively (112, 465 and 7,787 expansions), computed a slice per
frame.

## How it was built

The data came first (`cc-lab`), measured with `cc-cli lab`, then the window. The
Determinism Lab's first test encoded my expectation (a flip changes the final hash) and
failed on the very first flip; the command's output then showed which flips vanish and
which matter, and the trace explained the one that mattered. The Search Lab's hang was
found by the first test run, and the slice test was written to keep it found. The
heatmap was replaced after its first screenshot, the determinism tab's default changed
from the flip that vanishes to the one that matters after its first screenshot showed
a flat line.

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
  greedy's staircase stops at every edge.
- The Timing Lab maps the first two presses moved over ±40 ticks: independent windows
  are a rectangle (gaps); interacting ones slant (rope).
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
