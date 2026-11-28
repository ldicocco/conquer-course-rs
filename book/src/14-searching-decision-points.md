# Searching over Decision Points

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
{{#include ../../crates/cc-solve/src/policy.rs:base_input}}
```

A decision is one of four choices taken on one tick instead of the base input: jump,
slide, grab, let go.

```rust
{{#include ../../crates/cc-solve/src/policy.rs:choice}}
```

A run is then a list of decisions with their ticks, and everything between them is the
base policy. That is a plan:

```rust
{{#include ../../crates/cc-solve/src/plan.rs:plan}}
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
{{#include ../../crates/cc-solve/src/search.rs:expand}}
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
{{#include ../../crates/cc-solve/src/policy.rs:useful}}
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
{{#include ../../crates/cc-solve/src/search.rs:key}}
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
{{#include ../../crates/cc-solve/src/search.rs:node}}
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
{{#include ../../crates/cc-solve/src/search.rs:speed_bound}}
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
{{#include ../../crates/cc-sim/src/sim.rs:shoulder}}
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
{{#include ../../crates/cc-solve/src/search.rs:search}}
```

The priority function shows all three strategies of the solver. `Greedy` orders by
distance alone; `AStar` by ticks plus the bound; `Weighted` multiplies the bound by a
weight, which comes up below.

### The test that keeps it honest

The search counts the largest one-tick move of the center of mass in `Stats::max_step`
(`count_step` measures each step from the progress before it), and a test checks it
against the bound on every course:

```rust
{{#include ../../crates/cc-solve/tests/solver.rs:routes_test}}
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
{{#include ../../crates/cc-solve/tests/solver.rs:astar_bound_test}}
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
{{#include ../../crates/cc-solve/src/policy.rs:slide_under}}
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
{{#include ../../crates/cc-solve/src/search.rs:types}}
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
{{#include ../../crates/cc-solve/tests/solver.rs:astar_test}}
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
{{#include ../../crates/cc-solve/tests/solver.rs:no_route_test}}
```

Its first version raised the wall to 3 m and expected no route. The solver found one:
a jump, then a grab of the wall's top edge within arm's reach, and a pull-up (the ledge
rule of Chapter 10). The test was wrong, not the solver, and the wall is now 8 m.
(Since Chapter 20 shortened the arms, the hands reach about 3.0 m at the top of a jump,
and a 3 m wall stops the solver again; the test keeps its 8 m.)

A route comes back as a plan and a tape. The search keeps a parent pointer and the
press per node, and rebuilds the plan by walking back from the finished node:

```rust
{{#include ../../crates/cc-solve/src/search.rs:solution}}
```

## A search that never blocks a frame

### Resumable

A search of a couple of seconds can't run inside a frame. PLAN.md asked for a search
that can be stopped and resumed from the start, and it is one by construction:
everything it needs lives in the `Search` struct, and `run` expands at most a budget of
nodes before it returns:

```rust
{{#include ../../crates/cc-solve/src/search.rs:run}}
```

A test checks that slicing changes nothing: a search run seven nodes at a time ends
with the same route and the same statistics as one run to completion.

```rust
{{#include ../../crates/cc-solve/tests/solver.rs:resumable_test}}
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
{{#include ../../crates/cc-game/src/solver.rs:job}}
```

Natively the job runs on Bevy's `AsyncComputeTaskPool`, on another thread (*Bevy
Beyond Games*, Volume 1, Chapter 13). In a browser there are no threads, so the same
job is advanced by 2,000 nodes per frame, a few milliseconds. The mode is a setting of
the plugin:

```rust
{{#include ../../crates/cc-game/src/solver.rs:plugin}}
```

Starting a job drops the previous one. A task is cancelled when it is dropped, but
only at an `await`: a search loop with none would run to the end on its pool thread,
however stale. So the task yields after every slice of 10,000 nodes:

```rust
{{#include ../../crates/cc-game/src/solver.rs:start_job}}
```

The verdict is polled every frame with `check_ready`, which returns the task's output
if it has finished without waiting:

```rust
{{#include ../../crates/cc-game/src/solver.rs:advance_job}}
```

The HUD shows the verdict in one line: "solver: searching (12345 nodes)", then
"solver: fastest 11.72 s; measuring the windows", then "solver: fastest 11.72 s,
hardest press 291 ms"; or "solver: no route; stuck at x = 29.8 m".

The sliced mode is the browser's, so it is the one a headless test drives:

```rust
{{#include ../../crates/cc-game/tests/solver.rs:sliced_test}}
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
{{#include ../../crates/cc-game/src/solver.rs:ideal_ghost}}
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
