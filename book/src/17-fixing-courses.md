# Fixing Courses without AI

The original article's editor had a button labeled "Ask AI for ideas". When a course
couldn't be finished, it sent the course to a language model and showed what the model
suggested. The article was candid about the result: the ideas had to be checked by the
simulator anyway, because a model's sense of what a body can jump is not the
simulator's. This project's rule (Chapter 1) is no AI at runtime, and PLAN.md replaces
the button with search: "Suggest fixes" by seeded simulated annealing, and "Make it
easier" by hill climbing, each judged by the solver of Chapter 14.

The difference is not only the absence of a model. A suggestion from search comes with
its proof: the route the solver found on the changed course, which the referee replays
to a finish. It is reproducible: the same seed gives the same suggestions. And it is
explainable: every suggestion is a list of pieces moved by so many centimeters, and the
book can show why those and not others.

**In this chapter you will learn:**

- how to score a course with the solver, resumably: route, farthest progress, narrowest
  timing window;
- how "make it easier" climbs, one 10 cm or 5 cm move at a time, around the hardest
  press, and what it found on the warped course;
- how "suggest fixes" anneals the positions of the pieces around where a course stops
  its runners, with a seeded generator;
- why the raw results of annealing need polishing, and how the polish was made cheap;
- what three seeds found on a broken course, and the rule their fixes reveal;
- how both run off the frame in the editor and show their results.

## A course, scored

`crates/cc-solve/src/tune.rs` works on courses, not runs. A course is changed by moving
pieces:

```rust
{{#include ../../crates/cc-solve/src/tune.rs:nudge}}
```

`nudge` moves a piece along and up; `anchor` is the point it moves (a start and a height:
a top, an underside, a bar, an anchor), and `extent` is where along the course the piece
matters. A cannon's extent is the lane behind it, where its balls fly. A change is a
piece before and after, the same `Change` the editor's history stores (Chapter 16):

```rust
{{#include ../../crates/cc-solve/src/tune.rs:change}}
```

`moved` applies one move and keeps the result only if `Course::validate` accepts it: a
move that lifts the ground from under the spawn is not a candidate.

What the helpers need to know about a course is three numbers: whether it has a route
and how long it takes, how far the search got if not, and the narrowest timing window of
the route and where it is. An `Evaluation` computes them, resumably, with the solver's
own parts:

```rust
{{#include ../../crates/cc-solve/src/tune.rs:score}}
```

It runs weighted A* ($w = 1.5$, Chapter 14) with a node limit, then, if asked, the
windows of the route it found. The windows are measured only a quarter of a second each
way: a window wider than that is easy enough, and the candidates differ in the narrow
ones. Measuring less is what keeps the helpers fast enough to try dozens of candidates.

## Make it easier

### Hill climbing around the hardest press

A course is hard where its narrowest window is (Chapter 15). "Make it easier" widens
that window by moving pieces a little:

```rust
{{#include ../../crates/cc-solve/src/tune.rs:easier}}
```

Each round, it takes the pieces within 6 m of the hardest press, tries each of four moves
on each (10 cm earlier or later, 5 cm lower or higher: PLAN.md's numbers), scores every
valid candidate, and keeps the best one if it is easier than the course it started from.
Easier means a wider narrowest window, or an equal one and a faster route; a course with
no route is never easier. When no candidate is easier, the climb stops, at most after 25
rounds.

Two choices keep it cheap. Only the pieces near the hardest press move: a piece 30 m
away can't change a press that happens here. And it is plain hill climbing, taking the
best single move each round. A move that helps only together with another move is
missed, which is what local search gives up for speed.

The state machine is the same shape as the search's: an `Evaluation` in progress, the
candidates of the round still to judge, and the best so far. `run(budget)` advances
whichever evaluation is current by at most 2,000 nodes at a time, so the editor can
drive it a slice per frame.

### What it found

```sh
cargo run -p cc-cli --release -- easier warped
```

```text
before: clearable in 11.933 s; narrowest window 2 ticks (16 ms) at x = 47.8 m
after:  clearable in 11.942 s; narrowest window 26 ticks (216 ms) at x = 47.6 m
1 pieces moved, 29.0 s of search
  piece  3 Wall       (48.00, 2.20) -> (47.80, 2.30)  moved 0.30 m
```

The warped course's hardest press was the grab of the second wall, 16 ms wide (Chapter
15). Moving that wall 20 cm earlier and making it 10 cm taller widens the window to
216 ms, for 9 ms of route time. Why a taller wall makes its grab easier the climb
doesn't say; it measured it. It is a change a designer would probably not have tried,
which is the point of asking a search.

On a short course with a 3.2 m wall, which takes a jump and a grab of the top:

```text
before: clearable in 5.383 s; narrowest window 20 ticks (166 ms) at x = 11.8 m
after:  clearable in 4.933 s; narrowest window 25 ticks (208 ms) at x = 11.8 m
1 pieces moved, 6.0 s of search
  piece  1 Wall       (12.00, 3.20) -> (12.00, 2.30)  moved 0.90 m
```

The climb lowered the wall 5 cm at a time. The window stopped widening at 25 ticks long
before the end; the later rounds made the route faster (the tie-break), 0.45 s in all.
That is the climb's objective at work, and a reminder that "easier" here means "a wider
narrowest window, then faster", not necessarily what a designer means.

On the bounce course no single move helps: its hardest press, a 58 ms jump on the bed,
is a local optimum for 10 cm and 5 cm moves, and the climb stops at once. The test uses
the 3.2 m wall, where the answer is known:

```rust
{{#include ../../crates/cc-solve/tests/tune.rs:easier_test}}
```

Its first version started from a 2.6 m wall and failed: at 2.6 m the window is already as
wide as lowering makes it, and there was nothing to climb.

## Suggest fixes

### A broken course

A course that can't be finished needs a different search: there is no window to widen,
only a place where every runner stops. `assets/courses/broken.course.ron` is one:

```ron
{{#include ../../assets/courses/broken.course.ron}}
```

Making it took three tries, because the solver kept finishing it. A gap of 6.6 m, wider
than a jump at full speed carries (about 6 m), was crossed by catching the far edge with
the hands and pulling up; so were gaps of 7, 7.5, 8 and 8.5 m. A wall is a better
obstacle to break: a jump and a grab of its top clear a 3.2 m wall and not a 3.4 m one,
so at 3.6 m the course is broken by 0.2 to 0.4 m.

```sh
cargo run -p cc-cli --release -- solve broken
```

```text
A*: 36696 expanded, 37853 kept, 128005 duplicates, 1006309 steps, 0.045 s
NoRoute: no route found; the farthest state reached x = 44.80 m
```

A* proves there is no route by exhausting the reachable states, 36,696 of them; the
farthest any got is 44.80 m, the foot of the wall. (The editor's live verdict says the
same: "no route; stuck at x = 44.8 m".)

### Annealing

Simulated annealing explores by random moves, accepting every move that helps and, with
a probability that shrinks as the search cools, moves that don't, so that it can leave a
local optimum that hill climbing would be stuck in:

```rust
{{#include ../../crates/cc-solve/src/tune.rs:fix}}
```

The pieces that may move are those within 4 m behind and 8 m ahead of where the course
stops runners. A move picks one of them and moves it along or up by a multiple of 5 cm,
up to 60 cm along or 40 cm up. The *energy* the search climbs is the farthest progress
for a course with no route, in meters; a clearable course scores more than any course
is long, less the size of its change, so that among clearable courses the smallest
change wins.

The acceptance rule is the textbook one: a move that lowers the energy by $\Delta$ is
accepted with probability $e^{-\Delta / T}$. The temperature starts at 1 m of progress
and is multiplied by 0.97 every step, 120 steps per chain, three chains from the
original course. The random numbers come from SplitMix64 used as a counter-based
generator, as for the cannonballs (Chapter 12): the $n$th number is a function of the
seed and $n$, not of anything that happened before it. A test checks that the same seed
gives the same fixes even when the work is sliced differently:

```rust
{{#include ../../crates/cc-solve/tests/tune.rs:seed_test}}
```

### Polishing

The first version kept every clearable course it met, the smallest three. On the broken
course, in 8.8 seconds:

```text
proposal 1: clearable in 10.275 s, 0.80 m of change
  piece  2 Ground     (37.50, 0.00) -> (37.45, 0.35)  moved 0.40 m
  piece  3 Wall       (45.00, 3.60) -> (44.90, 3.35)  moved 0.35 m
  piece  4 Ground     (50.00, 0.00) -> (50.05, -0.00)  moved 0.05 m
```

Clearable, and mostly noise: annealing wanders, and the random moves that did no harm
stay in the course. The ground ahead moved 5 cm; the wall moved 10 cm along; the ground
before the wall moved both up (which matters) and back (which doesn't). A designer
wants the moves that matter.

So each result is polished: undo every change that isn't needed, the largest first, as
long as the course stays clearable; then shrink the remaining changes toward the
original, 5 cm at a time, while it stays clearable:

```rust
{{#include ../../crates/cc-solve/src/tune.rs:polish}}
```

The first polish ran on every clearable course annealing met, and the fixer went from 9
seconds to 143 (with seed 0) and 192 (seed 2). A polish tries many courses that are
*not* clearable (that is how it finds which changes matter), and a search on a course
with no route runs to its node limit. The fix was to polish only at the end, the six
smallest clearable courses found, one after the other; and the polish became a phase of
the resumable state machine, each trial an `Evaluation`, so that the editor in a browser
never blocks on it.

The first polished results also showed the same fix twice. Two courses can differ only
in the last bit of a float: a piece nudged up 5 cm and down 5 cm is not quite where it
was. Fixes are compared by their changes rounded to millimeters (`fix_key`).

### What the seeds found

```sh
cargo run -p cc-cli --release -- fix broken
```

```text
course: no route; stuck at x = 44.80 m
1 proposals in 14.1 s
proposal 1: clearable in 10.408 s, 0.35 m of change
  piece  2 Ground     (37.50, 0.00) -> (37.50, 0.35)  moved 0.35 m
```

Raise the ground before the wall by 35 cm. Seeds 1 and 2:

```text
proposal 1: clearable in 10.408 s, 0.35 m of change
  piece  2 Ground     (37.50, 0.00) -> (37.50, 0.30)  moved 0.30 m
  piece  3 Wall       (45.00, 3.60) -> (45.00, 3.55)  moved 0.05 m
```

```text
proposal 1: clearable in 10.408 s, 0.35 m of change
  piece  2 Ground     (37.50, 0.00) -> (37.50, 0.05)  moved 0.05 m
  piece  3 Wall       (45.00, 3.60) -> (45.00, 3.30)  moved 0.30 m
proposal 2: clearable in 10.408 s, 0.35 m of change
  piece  2 Ground     (37.50, 0.00) -> (37.50, 0.10)  moved 0.10 m
  piece  3 Wall       (45.00, 3.60) -> (45.00, 3.35)  moved 0.25 m
proposal 3: clearable in 10.408 s, 0.35 m of change
  piece  2 Ground     (37.50, 0.00) -> (37.50, 0.30)  moved 0.30 m
  piece  3 Wall       (45.00, 3.60) -> (45.00, 3.55)  moved 0.05 m
```

Every fix closes the same 35 cm, split differently between raising the ground and
lowering the wall: the wall may stand at most 3.25 m above the ground in front of it.
Annealing moved other pieces too, and pieces along the course; the polish removed every
one of those moves, because none was needed. The suggestions together state the course's constraint more clearly than any
single one: an explanation a designer can use on the next course.

Each suggestion's route is real: the test of the fixer replays every proposal's route on
its course with the referee, and checks that only pieces near the stuck point moved:

```rust
{{#include ../../crates/cc-solve/tests/tune.rs:fix_test}}
```

## In the editor

Both helpers are buttons in the editor's panel (Chapter 16): "Make it easier" when the
verdict has a route, "Suggest fixes" when it has none. They run as `Work`, natively on
the async pool and a slice per frame in a browser. When they finish, the changes are
drawn as teal outlines where the pieces would go, with the route found on the changed
course as a teal line, and the camera moves to them. "Apply" turns the changes into one
edit, which one undo takes back.

![The World Editor in a browser, on the broken course after "Suggest fixes": the panel lists one fix, piece 2 raised by 0.35 m (its teal outline), and the teal line is the route the solver found on the fixed course: the second gap, then a jump onto the wall, a grab of its top, the climb and the drop beyond. The verdict for the course as it is still says "no route; stuck at x = 44.8 m".](../images/screens/ch17_suggest_fixes.png)

The screenshot was taken in headless Chrome (Chapter 16 explains why), 150 seconds
after the page started loading, with the fix found. Natively the fixer takes 14 seconds;
in a browser it has one thread, 2,000 nodes per frame and WebAssembly rather than native
code.

## How it was built

The helpers were written and measured from the command line before the editor existed,
with `cc-cli easier` and `cc-cli fix`. The order of discoveries was: a broken course
that wasn't (the gaps), the wall's threshold, the first annealing results with their
noise, the polish, its cost, the duplicates, and the move of the polish to the end. Each
was visible in one run of `cc-cli fix`, which is why the command prints every change of
every proposal.

"Make it easier" was simpler: its only surprise was the test's first wall, already as
easy as lowering could make it. Its runs are slow (29 s on the warped course, natively)
because each candidate's windows are measured with the scripted probes of Chapter 15;
measuring only a quarter of a second each way was the main saving.

## Common pitfalls

- **Keeping raw annealing results.** Random moves that did no harm stay; polish by
  undoing and shrinking under the same judge.
- **Polishing everything.** A polish tests unclearable courses, which are the expensive
  ones; polish the few best results once.
- **Comparing courses by their floats.** Back-and-forth moves leave last-bit
  differences; compare rounded changes.
- **Moving pieces that can't matter.** Restrict moves to pieces near the hardest press or
  the stuck point; everything else costs time and adds noise.
- **Trusting a broken course to be broken.** Ledges, buffers and coyote time make a
  referee more forgiving than intuition; ask the solver.
- **Calling the result "easier" without saying what easier means.** Here: a wider
  narrowest window, then a faster route.

## Summary

- `tune.rs` moves pieces (`nudge`), describes changes (`Change`) and scores courses with
  a resumable `Evaluation`: weighted A* and windows measured a quarter of a second each
  way.
- "Make it easier" is hill climbing over 10 cm and 5 cm moves of the pieces within 6 m of
  the hardest press, keeping the best move each round; on the warped course it widened
  the hardest press from 16 ms to 216 ms by moving one wall 20 cm earlier and 10 cm
  higher.
- "Suggest fixes" anneals the pieces around the stuck point, with SplitMix64 as a seeded
  counter-based generator, then polishes the six smallest results by undoing and
  shrinking changes. On the broken course every fix closes the same 0.35 m between the
  ground and the wall.
- Every suggestion carries the route that proves it, is reproducible by its seed, and
  is shown in the editor as teal outlines and a route, applied as one undoable edit.

## Exercises

1. Give "make it easier" a move that changes a piece's length (`x1` only), and measure
   the warped and bars courses again.
   *Hint:* add the move to `EASIER_MOVES` as a separate kind; `nudge` moves whole pieces.
2. Make the fixer prefer moving a piece the designer has not locked: add a set of locked
   pieces to `FixSettings` and leave them out of `movable`.
   *Hint:* the editor could lock the selected piece with a checkbox.
3. Replace annealing by a deterministic search over the movable pieces: try every
   combination of moves of up to two pieces in 5 cm steps. Compare the time and the
   fixes on the broken course.
   *Hint:* with two pieces and 16 steps each way on two axes, count the candidates
   before you run it.
4. Score fixes by their windows too: among clearable courses, prefer the one whose
   narrowest window is widest, then the smallest change.
   *Hint:* `Evaluation::new(course, true, nodes)`; and see what it costs.
5. Break the training course in three different ways (a gap, a wall, a beam too low) and
   check that the fixer finds each one's rule.
   *Hint:* `cc-cli fix` on a path to your copy; look at the seeds' proposals together.
