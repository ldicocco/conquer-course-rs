# Chapter 17 · Fixing Courses without AI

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
  press, and what it finds on the bars and rope courses, a tall wall and the warped
  course;
- how "suggest fixes" anneals the positions of the pieces around where a course stops
  its runners, with a seeded generator;
- why the raw results of annealing need polishing, and how the polish was made cheap;
- what three seeds found on a broken course, and the rule their fixes reveal;
- how both run off the frame in the editor and show their results.

## A course, scored

`crates/cc-solve/src/tune.rs` works on courses, not runs. A course is changed by moving
pieces:

```rust
/// The piece moved by `dx` along the course and `dy` up, m.
pub fn nudge(piece: &Piece, dx: f32, dy: f32) -> Piece {
    match *piece {
        Piece::Ground { x0, x1, top } => Piece::Ground {
            x0: x0 + dx,
            x1: x1 + dx,
            top: top + dy,
        },
        Piece::Wall { x0, x1, top } => Piece::Wall {
            x0: x0 + dx,
            x1: x1 + dx,
            top: top + dy,
        },
        Piece::LowBeam {
            x0,
            x1,
            bottom,
            thickness,
        } => Piece::LowBeam {
            x0: x0 + dx,
            x1: x1 + dx,
            bottom: bottom + dy,
            thickness,
        },
        Piece::WarpedWall { x0, x1, top } => Piece::WarpedWall {
            x0: x0 + dx,
            x1: x1 + dx,
            top: top + dy,
        },
        Piece::Bars {
            x0,
            y,
            spacing,
            count,
        } => Piece::Bars {
            x0: x0 + dx,
            y: y + dy,
            spacing,
            count,
        },
        Piece::Rope { x, top, length } => Piece::Rope {
            x: x + dx,
            top: top + dy,
            length,
        },
        Piece::Trampoline {
            x0,
            x1,
            top,
            restitution,
        } => Piece::Trampoline {
            x0: x0 + dx,
            x1: x1 + dx,
            top: top + dy,
            restitution,
        },
        Piece::Cannon {
            x,
            y,
            radius,
            speed,
            every_ticks,
            range,
        } => Piece::Cannon {
            x: x + dx,
            y: y + dy,
            radius,
            speed,
            every_ticks,
            range,
        },
    }
}

/// A piece's reference point: its start along the course and the height that
/// matters (a top, an underside, a bar, an anchor). `nudge` moves it by (dx, dy).
pub fn anchor(piece: &Piece) -> (f32, f32) {
    match *piece {
        Piece::Ground { x0, top, .. }
        | Piece::Wall { x0, top, .. }
        | Piece::WarpedWall { x0, top, .. }
        | Piece::Trampoline { x0, top, .. } => (x0, top),
        Piece::LowBeam { x0, bottom, .. } => (x0, bottom),
        Piece::Bars { x0, y, .. } => (x0, y),
        Piece::Rope { x, top, .. } => (x, top),
        Piece::Cannon { x, y, .. } => (x, y),
    }
}

/// Where a piece is along the course, from `x0` to `x1`.
pub fn extent(piece: &Piece) -> (f32, f32) {
    match *piece {
        Piece::Ground { x0, x1, .. }
        | Piece::Wall { x0, x1, .. }
        | Piece::LowBeam { x0, x1, .. }
        | Piece::WarpedWall { x0, x1, .. }
        | Piece::Trampoline { x0, x1, .. } => (x0, x1),
        Piece::Bars {
            x0, spacing, count, ..
        } => (x0, x0 + spacing * f32::from(count.saturating_sub(1))),
        Piece::Rope { x, length, .. } => (x - length, x + length),
        // A cannon fires toward the start: its balls cover the lane behind it.
        Piece::Cannon { x, range, .. } => (x - range, x),
    }
}
```

`nudge` moves a piece along and up; `anchor` is the point it moves (a start and a height:
a top, an underside, a bar, an anchor), and `extent` is where along the course the piece
matters. A cannon's extent is the lane behind it, where its balls fly. A change is a
piece before and after, the same `Change` the editor's history stores (Chapter 16):

```rust
/// One piece of a course, before and after an edit.
#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    pub index: usize,
    pub before: Piece,
    pub after: Piece,
}

impl Change {
    /// How far the piece moved, m (along plus up).
    pub fn size(&self) -> f32 {
        let (a, b) = (anchor(&self.before), anchor(&self.after));
        (b.0 - a.0).abs() + (b.1 - a.1).abs()
    }
}

/// The changes that turn `base` into `edited`, one per piece that differs. Both must
/// have the same pieces in the same order.
pub fn changes(base: &Course, edited: &Course) -> Vec<Change> {
    base.pieces
        .iter()
        .zip(&edited.pieces)
        .enumerate()
        .filter(|(_, (a, b))| a != b)
        .map(|(index, (a, b))| Change {
            index,
            before: a.clone(),
            after: b.clone(),
        })
        .collect()
}

/// `course` with one piece moved, if the result is a valid course.
fn moved(course: &Course, index: usize, dx: f32, dy: f32) -> Option<Course> {
    let mut edited = course.clone();
    edited.pieces[index] = nudge(&course.pieces[index], dx, dy);
    edited.validate().ok().map(|()| edited)
}
```

`moved` applies one move and keeps the result only if `Course::validate` accepts it: a
move that lifts the ground from under the spawn is not a candidate.

What the helpers need to know about a course is three numbers: whether it has a route
and how long it takes, how far the search got if not, and the narrowest timing window of
the route and where it is. An `Evaluation` computes them, resumably, with the solver's
own parts:

```rust
/// What the solver says about a course.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Score {
    /// The route's time, if there is a route.
    pub ticks: Option<u32>,
    /// The farthest x the search reached (the finish, for a clearable course).
    pub farthest: f32,
    /// The narrowest timing window, ticks, and where the runner is at that press.
    pub narrowest: Option<(u32, f32)>,
}

/// A course judged by the solver a slice at a time: a quick search, then the windows
/// of its route if they are wanted.
pub struct Evaluation {
    track: Track,
    search: Search,
    windows: Option<(Solution, WindowSearch)>,
    want_windows: bool,
    route: Option<Solution>,
}

/// How far the windows of tuning are measured: a quarter of a second each way. A
/// window wider than that is easy enough; the candidates differ in the narrow ones.
const TUNE_REACH: u32 = 30;

impl Evaluation {
    pub fn new(course: &Course, want_windows: bool, max_nodes: usize) -> Evaluation {
        let track = Track::new(course);
        let limits = Limits {
            max_nodes,
            ..Limits::default()
        };
        Evaluation {
            search: Search::new(&track, Strategy::QUICK, limits),
            track,
            windows: None,
            want_windows,
            route: None,
        }
    }

    /// The route, once the search has found one.
    pub fn route(&self) -> Option<&Solution> {
        self.route.as_ref()
    }

    /// Spend about `budget` node expansions; the score once it is known.
    pub fn run(&mut self, budget: usize) -> Option<Score> {
        if let Some((route, windows)) = &mut self.windows {
            let found = windows.run(budget)?;
            let hardest = found.iter().min_by_key(|w| w.width());
            let narrowest = hardest.map(|w: &Window| {
                let s = state_at(&self.track, &route.plan, w.press.tick);
                (w.width(), s.x)
            });
            return Some(Score {
                ticks: Some(route.ticks),
                farthest: self.track.finish_x,
                narrowest,
            });
        }
        match self.search.run(budget).clone() {
            Status::Searching => None,
            Status::Solved(route) if self.want_windows => {
                let max = Limits::default().max_ticks;
                let windows =
                    WindowSearch::new(&self.track, route.plan.clone(), TUNE_REACH, max);
                self.route = Some(route.clone());
                self.windows = Some((route, windows));
                None
            }
            Status::Solved(route) => {
                let ticks = route.ticks;
                self.route = Some(route);
                Some(Score {
                    ticks: Some(ticks),
                    farthest: self.track.finish_x,
                    narrowest: None,
                })
            }
            Status::NoRoute | Status::OutOfNodes => Some(Score {
                ticks: None,
                farthest: self.search.stats().farthest,
                narrowest: None,
            }),
        }
    }
}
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
/// The moves "make it easier" tries on each piece: 10 cm along, 5 cm up or down.
const EASIER_MOVES: [(f32, f32); 4] =
    [(-0.1, 0.0), (0.1, 0.0), (0.0, -0.05), (0.0, 0.05)];
/// Pieces this close to the hardest press are candidates, m.
const EASIER_NEAR: f32 = 6.0;
/// At most this many rounds of moves.
const EASIER_ROUNDS: usize = 25;
/// Each candidate's search may expand this many nodes.
const EVAL_NODES: usize = 300_000;

/// What "make it easier" found.
#[derive(Clone, Debug, PartialEq)]
pub struct Easier {
    pub course: Course,
    pub changes: Vec<Change>,
    pub before: Score,
    pub after: Score,
}

/// Is `a` easier than `b`? A wider narrowest window, or the same and faster. A course
/// with no route is never easier.
fn easier_than(a: &Score, b: &Score) -> bool {
    match (a.narrowest, b.narrowest, a.ticks, b.ticks) {
        (Some((wa, _)), Some((wb, _)), Some(ta), Some(tb)) => {
            wa > wb || (wa == wb && ta < tb)
        }
        (Some(_), None, Some(_), _) => true,
        _ => false,
    }
}

/// Hill climbing: in each round, try every move of every piece near the hardest press,
/// keep the best one if it widens the narrowest window, and stop when none does.
pub struct MakeEasier {
    base: Course,
    current: Course,
    score: Option<Score>,
    first: Option<Score>,
    /// The candidates of this round still to judge, and the best judged so far.
    pending: Vec<Course>,
    best: Option<(Course, Score)>,
    eval: Option<(Evaluation, Option<Course>)>,
    rounds: usize,
    done: Option<Easier>,
}

impl MakeEasier {
    pub fn new(course: &Course) -> MakeEasier {
        MakeEasier {
            base: course.clone(),
            current: course.clone(),
            score: None,
            first: None,
            pending: Vec::new(),
            best: None,
            eval: Some((Evaluation::new(course, true, EVAL_NODES), None)),
            rounds: 0,
            done: None,
        }
    }

    /// The candidates of a round: each move of each piece near the hardest press.
    fn candidates(&self, at: f32) -> Vec<Course> {
        let near = |p: &Piece| {
            let (x0, x1) = extent(p);
            x1 >= at - EASIER_NEAR && x0 <= at + EASIER_NEAR
        };
        self.current
            .pieces
            .iter()
            .enumerate()
            .filter(|(_, p)| near(p))
            .flat_map(|(i, _)| {
                EASIER_MOVES.map(|(dx, dy)| moved(&self.current, i, dx, dy))
            })
            .flatten()
            .collect()
    }

    /// Spend about `budget` node expansions; the result once there is one.
    pub fn run(&mut self, budget: usize) -> Option<&Easier> {
        let mut left = budget;
        while self.done.is_none() && left > 0 {
            let Some((eval, candidate)) = &mut self.eval else {
                self.next();
                continue;
            };
            let chunk = left.min(2_000);
            left -= chunk;
            let Some(score) = eval.run(chunk) else {
                continue;
            };
            match candidate.take() {
                // The current course, judged at the start of a round.
                None => {
                    self.first.get_or_insert(score);
                    self.score = Some(score);
                    self.pending = match score.narrowest {
                        Some((_, at)) if self.rounds < EASIER_ROUNDS => {
                            self.candidates(at)
                        }
                        _ => Vec::new(),
                    };
                    self.pending.reverse();
                    self.best = None;
                }
                Some(course) => {
                    let better = self
                        .best
                        .as_ref()
                        .map_or(self.score.as_ref(), |b| Some(&b.1));
                    if better.is_some_and(|b| easier_than(&score, b)) {
                        self.best = Some((course, score));
                    }
                }
            }
            self.eval = None;
        }
        self.done.as_ref()
    }

    /// Judge the next candidate, or end the round.
    fn next(&mut self) {
        if let Some(course) = self.pending.pop() {
            let eval = Evaluation::new(&course, true, EVAL_NODES);
            self.eval = Some((eval, Some(course)));
            return;
        }
        match self.best.take() {
            Some((course, _)) => {
                // A move that made it easier: the next round starts from there.
                self.current = course;
                self.rounds += 1;
                self.eval =
                    Some((Evaluation::new(&self.current, true, EVAL_NODES), None));
            }
            None => {
                let (Some(before), Some(after)) = (self.first, self.score) else {
                    return;
                };
                self.done = Some(Easier {
                    changes: changes(&self.base, &self.current),
                    course: self.current.clone(),
                    before,
                    after,
                });
            }
        }
    }
}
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
missed, which is what local search gives up for speed. `candidates` keeps the indices
of the pieces near the press and maps each to its four moves; `moved` gives `None` for
a move that makes the course invalid, and `flatten` drops those.

The state machine is the same shape as the search's: an `Evaluation` in progress, the
candidates of the round still to judge, and the best so far. `run(budget)` advances
whichever evaluation is current by at most 2,000 nodes at a time, so the editor can
drive it a slice per frame.

### What it found

```sh
cargo run -p cc-cli --release -- easier bars
```

```text
before: clearable in 9.950 s; narrowest window 2 ticks (16 ms) at x = 22.7 m
after:  clearable in 9.900 s; narrowest window 5 ticks (41 ms) at x = 22.7 m
1 pieces moved, 8.7 s of search
  piece  2 Ground     (25.30, -0.50) -> (25.20, -0.60)  moved 0.20 m
```

The bars course's hardest press, on the route of the weighted search the helpers use,
is a let go over the monkey bars at x = 22.7 m, with 2 ticks of room. The climb
moved the platform beyond the monkey bars 10 cm earlier and 10 cm lower, and the let go
now has 5 ticks; the route became 0.05 s faster too. The likely reason is that flights
from releases a tick or two off the route's now still reach the platform, but the climb
doesn't say why; it measured it.

```sh
cargo run -p cc-cli --release -- easier rope
```

```text
before: clearable in 7.358 s; narrowest window 31 ticks (258 ms) at x = 24.7 m
after:  clearable in 7.358 s; narrowest window 35 ticks (291 ms) at x = 25.1 m
1 pieces moved, 3.4 s of search
  piece  1 Rope       (23.00, 7.20) -> (23.10, 7.25)  moved 0.15 m
```

On the rope course the hardest press, as the helpers measure it, is the release. It
can't come a tick early, and its late side is cut at 30 ticks, because the helpers
measure only a quarter of a second each way (Chapter 15's full measurement of this
window is 48 ticks). Hanging the rope 10 cm farther along and 5 cm higher lets the
release come up to four ticks early, at no cost to the route: a change a designer would
probably not have tried, which is the point of asking a search.

On a short course with a 2.9 m wall, which takes a jump and a grab of the top (the
test's course below, saved as a RON file and passed to `cc-cli easier` by its path):

```text
before: clearable in 5.233 s; narrowest window 19 ticks (158 ms) at x = 11.8 m
after:  clearable in 4.933 s; narrowest window 25 ticks (208 ms) at x = 11.8 m
1 pieces moved, 3.6 s of search
  piece  1 Wall       (12.00, 2.90) -> (12.00, 2.30)  moved 0.60 m
```

The climb lowered the wall 5 cm at a time. The window stopped widening at 25 ticks long
before the end (a 2.8 m wall already has it); the later rounds made the route faster
(the tie-break), 0.30 s in all. That is the climb's objective at work, and a reminder
that "easier" here means "a wider narrowest window, then faster", not necessarily what
a designer means.

On the warped course, the example when this chapter was first written, the climb now
finds nothing to widen:

```sh
cargo run -p cc-cli --release -- easier warped
```

```text
before: clearable in 11.775 s; narrowest window 2 ticks (16 ms) at x = 47.8 m
after:  clearable in 11.767 s; narrowest window 2 ticks (16 ms) at x = 47.8 m
1 pieces moved, 6.0 s of search
  piece  2 Ground     (33.00, 0.00) -> (33.00, -0.05)  moved 0.05 m
```

The warped course's hardest press is the grab of its last wall, 16 ms wide (Chapter 15),
and no single move of a piece near it widens that window. The one move the climb kept
lowered the ground the wall stands on (piece 2, from the back of the warped wall to the
end of the course) by 5 cm: the window stayed at 2 ticks, and the route became one tick
faster, which is the tie-break. In the next round no move was easier, and the climb
stopped. Why a lower floor saves a tick the climb doesn't say; it measured it.

When this chapter was first written, the arms reached 0.3 m farther and that wall was
2.2 m tall, and the same command moved the wall 20 cm earlier and made it 10 cm taller,
which widened the window from 16 ms to 216 ms, after 29 s of search. With today's reach
and a 1.9 m wall, the same move leaves the window at 2 ticks.

On the other built-in courses no single move helps. The bounce course's hardest press,
a 58 ms jump on the bed, is a local optimum for 10 cm and 5 cm moves. On gaps, training
and cannons the narrowest window, as the helpers measure it, is a press that can't come
a tick early and whose late side reaches the quarter of a second they look at
(31 ticks, 258 ms), and no move near it lets the press come earlier. The test
uses the 2.9 m wall, where the answer is known:

```rust
#[test]
fn make_easier_widens_the_narrowest_window_and_keeps_a_route() {
    // A wall that takes a jump and a grab of its top: lowering it makes the grab
    // easier, and the hill climb finds that. (At 2.8 m the window is already as wide
    // as lowering makes it; further rounds then only make the route faster.)
    let tall = Course {
        name: "Tall".into(),
        seed: 0,
        spawn: (1.0, 0.0),
        finish_x: 25.0,
        kill_y: -6.0,
        params: Default::default(),
        pieces: vec![
            Piece::Ground {
                x0: 0.0,
                x1: 30.0,
                top: 0.0,
            },
            Piece::Wall {
                x0: 12.0,
                x1: 12.6,
                top: 2.9,
            },
        ],
    };
    let mut search = MakeEasier::new(&tall);
    let result = loop {
        if let Some(found) = search.run(50_000) {
            break found.clone();
        }
    };
    let (before, _) = result.before.narrowest.unwrap();
    let (after, _) = result.after.narrowest.unwrap();
    assert!(after > before, "{before} -> {after}");
    assert!(!result.changes.is_empty());
    result.course.validate().unwrap();
}
```

Its first version started from a 2.6 m wall and failed: at 2.6 m the window was already
as wide as lowering makes it, and there was nothing to climb. The wall then stood at
3.2 m, until the arms were shortened (Chapter 20); a 3.2 m wall has no route now, and
the test's wall came down by the same 0.3 m as the courses.

## Suggest fixes

### A broken course

A course that can't be finished needs a different search: there is no window to widen,
only a place where every runner stops. `assets/courses/broken.course.ron` is one:

```ron
// Step 6: a course that cannot be cleared, for "suggest fixes". The wall at 45 m is
// 3.6 m tall; a jump and a grab of its top edge reach a wall of 2.95 m but not 3.0 m.
// Not in the game's menu; open it with `--course broken`.
(
    name: "Broken",
    spawn: (1.0, 0.0),
    finish_x: 60.0,
    pieces: [
        Ground(x0: 0.0, x1: 20.0, top: 0.0),
        // gap 20.0 .. 22.5
        Ground(x0: 22.5, x1: 35.0, top: 0.0),
        // gap 35.0 .. 37.5
        Ground(x0: 37.5, x1: 50.0, top: 0.0),
        Wall(x0: 45.0, x1: 45.6, top: 3.6),
        Ground(x0: 50.0, x1: 65.0, top: 0.0),
    ],
)
```

Making it took three tries, because the solver kept finishing it. A gap of 6.6 m, wider
than a jump at full speed carries (about 6 m), was crossed by catching the far edge with
the hands and pulling up; so were gaps of 7, 7.5, 8 and 8.5 m. A wall is a better
obstacle to break: with the arms of the time, a jump and a grab of its top cleared a
3.2 m wall and not a 3.4 m one, so at 3.6 m the course was broken by 0.2 to 0.4 m.
The shorter arms of Chapter 20 lowered that limit by 0.3 m, to between 2.95 m (which
the solver clears) and 3.0 m (which it doesn't), so the same course is now broken by
0.6 m or more. The numbers about it below are today's, except where they are marked as
the first version's.

```sh
cargo run -p cc-cli --release -- solve broken
```

```text
A*: 36434 expanded, 37489 kept, 123506 duplicates, 996174 steps, 0.046 s
NoRoute: no route found; the farthest state reached x = 44.80 m
```

A* proves there is no route by exhausting the reachable states, 36,434 of them; the
farthest any got is 44.80 m, the foot of the wall. (The editor's live verdict says the
same: "no route; stuck at x = 44.8 m".)

### Annealing

Simulated annealing explores by random moves, accepting every move that helps and, with
a probability that shrinks as the search cools, moves that don't, so that it can leave a
local optimum that hill climbing would be stuck in:

```rust
/// A clearable variant of an uncleared course.
#[derive(Clone, Debug, PartialEq)]
pub struct Proposal {
    pub course: Course,
    pub changes: Vec<Change>,
    /// The route on it.
    pub route: Solution,
}

impl Proposal {
    /// How much the course had to change, m.
    pub fn size(&self) -> f32 {
        self.changes.iter().map(Change::size).sum()
    }
}

/// Simulated annealing's settings. The defaults were measured on the broken course
/// (Chapter 17).
#[derive(Clone, Copy, Debug)]
pub struct FixSettings {
    pub seed: u64,
    /// Independent runs, each from the original course.
    pub chains: u32,
    pub steps: u32,
    /// Pieces from this far behind the stuck point to this far ahead may move, m.
    pub behind: f32,
    pub ahead: f32,
    /// A move is up to this far along or up, in steps of 5 cm.
    pub max_dx: f32,
    pub max_dy: f32,
    /// The temperature at the start, in meters of progress, and its decay per step.
    pub t0: f32,
    pub cooling: f32,
    /// Each candidate's search may expand this many nodes.
    pub nodes: usize,
    /// Polish this many of the smallest clearable courses found...
    pub polish: usize,
    /// ...and keep this many proposals, the smallest changes first.
    pub keep: usize,
}

impl Default for FixSettings {
    fn default() -> Self {
        FixSettings {
            seed: 0,
            chains: 3,
            steps: 120,
            behind: 4.0,
            ahead: 8.0,
            max_dx: 0.6,
            max_dy: 0.4,
            t0: 1.0,
            cooling: 0.97,
            nodes: 30_000,
            polish: 6,
            keep: 3,
        }
    }
}

/// The value annealing climbs: meters of progress for a course with no route; for a
/// clearable one, more than any course is long, less the size of the change.
fn energy(score: &Score, size: f32) -> f32 {
    match score.ticks {
        Some(_) => 10_000.0 - size,
        None => score.farthest,
    }
}

/// Changes rounded to millimeters: two courses with the same key are the same fix
/// (a nudge back and forth can leave a different last bit in a float).
fn fix_key(changes: &[Change]) -> Vec<(usize, i32, i32)> {
    changes
        .iter()
        .map(|c| {
            let (a, b) = (anchor(&c.before), anchor(&c.after));
            let mm = |v: f32| (v * 1000.0).round() as i32;
            (c.index, mm(b.0 - a.0), mm(b.1 - a.1))
        })
        .collect()
}

/// What the fixer is doing.
enum FixPhase {
    /// Judging the original course, to learn where it stops runners.
    Start,
    Anneal,
    /// Polishing the smallest clearable courses found, one after the other.
    Polish(Box<Polish>),
    Done,
}

/// Seeded simulated annealing over the positions of the pieces around where an
/// uncleared course stops its runners, then a polish of the best courses it found.
pub struct SuggestFixes {
    base: Course,
    settings: FixSettings,
    phase: FixPhase,
    /// The pieces that may move.
    movable: Vec<usize>,
    chain: u32,
    step: u32,
    counter: u64,
    current: Course,
    current_energy: f32,
    temperature: f32,
    eval: Option<(Evaluation, Course)>,
    /// Clearable courses met while annealing, the smallest changes first.
    found: Vec<(f32, Course)>,
    proposals: Vec<Proposal>,
    stuck: Option<Score>,
}

impl SuggestFixes {
    pub fn new(course: &Course, settings: FixSettings) -> SuggestFixes {
        SuggestFixes {
            base: course.clone(),
            settings,
            phase: FixPhase::Start,
            movable: Vec::new(),
            chain: 0,
            step: 0,
            counter: 0,
            current: course.clone(),
            current_energy: f32::NEG_INFINITY,
            temperature: settings.t0,
            eval: Some((
                Evaluation::new(course, false, settings.nodes),
                course.clone(),
            )),
            found: Vec::new(),
            proposals: Vec::new(),
            stuck: None,
        }
    }

    pub fn proposals(&self) -> &[Proposal] {
        &self.proposals
    }

    /// The original course's verdict: where runners stop.
    pub fn stuck(&self) -> Option<Score> {
        self.stuck
    }

    /// A number in [0, 1) from the seed and a counter: SplitMix64 as a counter-based
    /// generator, as for the cannons (Chapter 12).
    fn random(&mut self) -> f32 {
        self.counter += 1;
        let bits = splitmix64(self.settings.seed ^ splitmix64(self.counter));
        (bits >> 40) as f32 / (1u64 << 24) as f32
    }

    /// A random move of a random movable piece of the current course, if valid.
    fn neighbor(&mut self) -> Option<Course> {
        let last = self.movable.len().checked_sub(1)?;
        let pick = ((self.random() * self.movable.len() as f32) as usize).min(last);
        let index = self.movable[pick];
        let along = self.random() < 0.5;
        let max = if along {
            self.settings.max_dx
        } else {
            self.settings.max_dy
        };
        // A multiple of 5 cm between -max and +max, never zero.
        let steps = (max / 0.05).round().max(1.0);
        let k = ((self.random() * 2.0 - 1.0) * steps).round();
        let d = if k == 0.0 { 0.05 } else { k * 0.05 };
        let (dx, dy) = if along { (d, 0.0) } else { (0.0, d) };
        moved(&self.current, index, dx, dy)
    }

    /// Spend about `budget` node expansions; `true` once finished.
    pub fn run(&mut self, budget: usize) -> bool {
        let mut left = budget;
        while left > 0 {
            if let FixPhase::Polish(polish) = &mut self.phase {
                let chunk = left.min(2_000);
                left -= chunk;
                if let Some(done) = polish.run(chunk) {
                    self.finish_polish(done);
                }
                continue;
            }
            if matches!(self.phase, FixPhase::Done) {
                return true;
            }
            let Some((eval, candidate)) = &mut self.eval else {
                self.next();
                left = left.saturating_sub(1);
                continue;
            };
            let chunk = left.min(2_000);
            left -= chunk;
            let Some(score) = eval.run(chunk) else {
                continue;
            };
            let clearable = eval.route().is_some();
            let candidate = candidate.clone();
            self.eval = None;
            self.judge(candidate, score, clearable);
        }
        matches!(self.phase, FixPhase::Done)
    }

    /// A candidate's score is in: remember a clearable one, then accept or reject it.
    fn judge(&mut self, candidate: Course, score: Score, clearable: bool) {
        if matches!(self.phase, FixPhase::Start) {
            self.stuck = Some(score);
            if clearable {
                self.phase = FixPhase::Done; // Nothing to fix.
                return;
            }
            let (lo, hi) = (
                score.farthest - self.settings.behind,
                score.farthest + self.settings.ahead,
            );
            self.movable = self
                .base
                .pieces
                .iter()
                .enumerate()
                .filter(|(_, p)| {
                    let (x0, x1) = extent(p);
                    x1 >= lo && x0 <= hi
                })
                .map(|(i, _)| i)
                .collect();
            self.current_energy = energy(&score, 0.0);
            self.phase = FixPhase::Anneal;
            return;
        }
        let size: f32 = changes(&self.base, &candidate)
            .iter()
            .map(Change::size)
            .sum();
        if clearable {
            self.found.push((size, candidate.clone()));
            self.found.sort_by(|a, b| a.0.total_cmp(&b.0));
            self.found.dedup_by(|a, b| {
                fix_key(&changes(&self.base, &a.1))
                    == fix_key(&changes(&self.base, &b.1))
            });
            self.found.truncate(self.settings.polish);
        }
        let e = energy(&score, size);
        let accept = e >= self.current_energy
            || self.random() < libm::expf((e - self.current_energy) / self.temperature);
        if accept {
            self.current = candidate;
            self.current_energy = e;
        }
    }

    /// The next step of the current chain, the next chain, or the polish.
    fn next(&mut self) {
        if self.movable.is_empty() {
            self.phase = FixPhase::Done;
            return;
        }
        if self.step >= self.settings.steps {
            self.chain += 1;
            if self.chain >= self.settings.chains {
                self.start_polish();
                return;
            }
            self.step = 0;
            self.current = self.base.clone();
            self.current_energy = self.stuck.map_or(0.0, |s| energy(&s, 0.0));
            self.temperature = self.settings.t0;
        }
        self.step += 1;
        self.temperature *= self.settings.cooling;
        if let Some(candidate) = self.neighbor() {
            let eval = Evaluation::new(&candidate, false, self.settings.nodes);
            self.eval = Some((eval, candidate));
        }
    }

    fn start_polish(&mut self) {
        self.phase = match self.found.pop() {
            Some((_, course)) => FixPhase::Polish(Box::new(Polish::new(
                &self.base,
                course,
                self.settings.nodes,
            ))),
            None => FixPhase::Done,
        };
    }

    /// A polished course: keep it unless an equal fix is kept already.
    fn finish_polish(&mut self, (course, route): (Course, Option<Solution>)) {
        if let Some(route) = route {
            let changes = changes(&self.base, &course);
            let key = fix_key(&changes);
            if !self.proposals.iter().any(|p| fix_key(&p.changes) == key) {
                self.proposals.push(Proposal {
                    course,
                    changes,
                    route,
                });
                self.proposals.sort_by(|a, b| a.size().total_cmp(&b.size()));
                self.proposals.truncate(self.settings.keep);
            }
        }
        self.start_polish();
    }
}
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
fn the_same_seed_gives_the_same_fixes() {
    let broken = course("broken");
    let settings = FixSettings {
        chains: 1,
        steps: 60,
        seed: 0,
        ..FixSettings::default()
    };
    // Sliced differently, the same work: the seed and the counter decide every
    // random number, not the order in which frames happen to arrive.
    let run = |mut budget: usize| {
        let mut fixer = SuggestFixes::new(&broken, settings);
        while !fixer.run(budget) {
            budget = budget * 3 % 50_000 + 1_000;
        }
        fixer.proposals().to_vec()
    };
    let fixes = run(1_000);
    assert!(!fixes.is_empty());
    assert_eq!(fixes, run(37_000));
}
```

### Polishing

The first version kept every clearable course it met, the smallest three. On the broken
course, with the arms of the time, in 8.8 seconds:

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
/// Annealing wanders: a clearable course it finds often carries moves that don't
/// matter. The polish undoes every change that isn't needed (largest first), then
/// shrinks the rest toward the original, 5 cm at a time, as long as the solver still
/// finds a route. Each trial is an `Evaluation`, so the polish is resumable too.
struct Polish {
    base: Course,
    best: Course,
    route: Option<Solution>,
    nodes: usize,
    /// Pieces whose change to try undoing, the largest change last (popped first).
    undo: Vec<usize>,
    /// Pieces and axes still to shrink.
    shrink: Vec<(usize, Axis)>,
    shrinking: bool,
    trial: Option<(Evaluation, Course)>,
}

/// A direction a piece moves in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Axis {
    Along,
    Up,
}

impl Polish {
    fn new(base: &Course, course: Course, nodes: usize) -> Polish {
        let mut found = changes(base, &course);
        found.sort_by(|a, b| a.size().total_cmp(&b.size()));
        Polish {
            base: base.clone(),
            undo: found.iter().map(|c| c.index).collect(),
            // The course itself is judged first, to get its route.
            trial: Some((Evaluation::new(&course, false, nodes), course.clone())),
            best: course,
            route: None,
            nodes,
            shrink: Vec::new(),
            shrinking: false,
        }
    }

    /// The next course to try, if any is left.
    fn next_trial(&mut self) -> Option<Course> {
        if let Some(index) = self.undo.pop() {
            let mut undone = self.best.clone();
            undone.pieces[index] = self.base.pieces[index].clone();
            return Some(undone);
        }
        if !self.shrinking {
            self.shrinking = true;
            self.shrink = changes(&self.base, &self.best)
                .iter()
                .flat_map(|c| [(c.index, Axis::Along), (c.index, Axis::Up)])
                .collect();
        }
        while let Some(&(index, axis)) = self.shrink.last() {
            let (before, now) = (&self.base.pieces[index], &self.best.pieces[index]);
            let (a, b) = (anchor(before), anchor(now));
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let d = match axis {
                Axis::Along => dx,
                Axis::Up => dy,
            };
            if d.abs() < 0.049 {
                self.shrink.pop();
                continue;
            }
            let smaller = d - 0.05 * d.signum();
            let (tx, ty) = match axis {
                Axis::Along => (smaller, dy),
                Axis::Up => (dx, smaller),
            };
            let mut shrunk = self.best.clone();
            shrunk.pieces[index] = nudge(before, tx, ty);
            if shrunk.validate().is_err() {
                self.shrink.pop();
                continue;
            }
            return Some(shrunk);
        }
        None
    }

    /// Spend about `budget` node expansions; the polished course and its route once
    /// done (no route if even the course given had none within the node limit).
    fn run(&mut self, budget: usize) -> Option<(Course, Option<Solution>)> {
        let mut left = budget;
        while left > 0 {
            let Some((eval, course)) = &mut self.trial else {
                match self.next_trial() {
                    Some(course) => {
                        let eval = Evaluation::new(&course, false, self.nodes);
                        self.trial = Some((eval, course));
                        continue;
                    }
                    None => return Some((self.best.clone(), self.route.clone())),
                }
            };
            let chunk = left.min(2_000);
            left -= chunk;
            if eval.run(chunk).is_none() {
                continue;
            }
            let route = eval.route().cloned();
            let course = course.clone();
            self.trial = None;
            match route {
                Some(route) => {
                    self.best = course;
                    self.route = Some(route);
                }
                // A shrink that loses the route: that axis is as small as it gets.
                None if self.shrinking => {
                    self.shrink.pop();
                }
                None => {}
            }
        }
        None
    }
}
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
3 proposals in 10.8 s
proposal 1: clearable in 10.267 s, 0.65 m of change
  piece  2 Ground     (37.50, 0.00) -> (37.50, 0.65)  moved 0.65 m
proposal 2: clearable in 10.267 s, 0.65 m of change
  piece  2 Ground     (37.50, 0.00) -> (37.50, 0.60)  moved 0.60 m
  piece  3 Wall       (45.00, 3.60) -> (45.00, 3.55)  moved 0.05 m
proposal 3: clearable in 10.267 s, 0.65 m of change
  piece  2 Ground     (37.50, 0.00) -> (37.50, 0.30)  moved 0.30 m
  piece  3 Wall       (45.00, 3.60) -> (45.00, 3.25)  moved 0.35 m
```

Raise the ground before the wall by 65 cm, or raise it less and lower the wall by the
rest. Seeds 1 and 2 (`--seed 1`, `--seed 2`) give these proposals:

```text
proposal 1: clearable in 10.267 s, 0.65 m of change
  piece  2 Ground     (37.50, 0.00) -> (37.50, 0.40)  moved 0.40 m
  piece  3 Wall       (45.00, 3.60) -> (45.00, 3.35)  moved 0.25 m
```

```text
proposal 1: clearable in 10.267 s, 0.65 m of change
  piece  2 Ground     (37.50, 0.00) -> (37.50, 0.65)  moved 0.65 m
proposal 2: clearable in 10.267 s, 0.65 m of change
  piece  2 Ground     (37.50, 0.00) -> (37.50, 0.40)  moved 0.40 m
  piece  3 Wall       (45.00, 3.60) -> (45.00, 3.35)  moved 0.25 m
```

Every fix closes the same 65 cm, split differently between raising the ground and
lowering the wall: the wall may stand at most 2.95 m above the ground in front of it,
the limit given above for a jump and a grab. Annealing moved other pieces
too, and pieces along the course; the polish removed every one of those moves, because
none was needed. The suggestions together state the course's constraint more clearly
than any single one: an explanation a designer can use on the next course.

Each suggestion's route is real: the test of the fixer replays every proposal's route on
its course with the referee, and checks that only pieces near the stuck point moved:

```rust
#[test]
fn suggested_fixes_are_clearable_and_local() {
    let broken = course("broken");
    let settings = FixSettings {
        chains: 1,
        steps: 60,
        ..FixSettings::default()
    };
    let mut fixer = SuggestFixes::new(&broken, settings);
    while !fixer.run(50_000) {}
    let stuck = fixer.stuck().unwrap();
    assert_eq!(stuck.ticks, None);
    assert!(!fixer.proposals().is_empty());
    for p in fixer.proposals() {
        // The referee replays the route to a finish on the proposed course.
        let track = Track::new(&p.course);
        let (_, summary) = replay(&track, &p.route.tape, 72_000).unwrap();
        assert_eq!(summary.outcome, Outcome::Finished);
        // Only pieces near where the course stopped runners moved.
        for c in &p.changes {
            let (x0, x1) = extent(&c.before);
            assert!(x1 >= stuck.farthest - settings.behind, "{c:?}");
            assert!(x0 <= stuck.farthest + settings.ahead, "{c:?}");
        }
    }
}
```

## In the editor

Both helpers are buttons in the editor's panel (Chapter 16): "Make it easier" when the
verdict has a route, "Suggest fixes" when it has none. They run as `Work`, natively on
the async pool and a slice per frame in a browser. When they finish, the changes are
drawn as teal outlines where the pieces would go (for a fix, with the route found on
the changed course as a teal line), and the camera moves to them. "Apply" turns the
changes into one edit, which one undo takes back.

![The World Editor on the broken course after "Suggest fixes": the panel lists three fixes, the smallest (piece 2 raised by 0.65 m) shown in teal, its outline above the ground it replaces, and the teal line is the route the solver found on the fixed course: the second gap, then a jump onto the wall, a grab of its top, the climb and the drop beyond. The verdict for the course as it is still says "no route; stuck at x = 44.8 m".](../images/screens/ch17_suggest_fixes.png)

The first version of this screenshot was taken in headless Chrome (Chapter 16 explains
why), 150 seconds after the page started loading; this one was taken natively
(`--edit --course broken --edit-run fix`), once the fixes were found. Natively the
fixer takes about 11 seconds; in a browser it has one thread, 2,000 nodes per frame and
WebAssembly rather than native code.

## How it was built

The helpers were written and measured from the command line before the editor existed,
with `cc-cli easier` and `cc-cli fix`. The order of discoveries was: a broken course
that wasn't (the gaps), the wall's threshold, the first annealing results with their
noise, the polish, its cost, the duplicates, and the move of the polish to the end. Each
was visible in one run of `cc-cli fix`, which is why the command prints every change of
every proposal.

"Make it easier" was simpler: its only surprise was the test's first wall, already as
easy as lowering could make it. Its runs are slow because each candidate's windows are
measured with the scripted probes of Chapter 15 (29 s on the warped course, natively,
when the climb made several moves there; 6.3 s now that it stops after one); measuring
only a quarter of a second each way was the main saving.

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
  the hardest press, keeping the best move each round. It widened the bars course's
  hardest press from 16 to 41 ms by moving the platform after the monkey bars, the
  rope's release from 258 to 291 ms by moving the rope, and a 2.9 m wall's from 158 to
  208 ms by lowering it; on the warped course, whose 16 ms grab no single move widens,
  it only made the route a tick faster.
- "Suggest fixes" anneals the pieces around the stuck point, with SplitMix64 as a seeded
  counter-based generator, then polishes the six smallest results by undoing and
  shrinking changes. On the broken course every fix closes the same 0.65 m between the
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
