# Chapter 6 · Headless Tools and a Greedy Autopilot

A simulator without a window is not a simulator without tools. Before the Bevy game of
Part III existed, the referee already had a command-line companion, `cc-cli`, that could
print the primitives table, replay a tape tick by tick, check the golden files, measure
how fast the referee runs, and play a course by itself. Those tools were how Step 1 was
debugged. They are also how every later step is checked: a script can run them in
continuous integration, and so can you, in a second, without compiling Bevy.

This chapter tours `cc-cli`, then spends most of its length on one of its commands: the
**autopilot**, a small policy that plays courses well enough to produce the golden tapes
of Chapter 5. In Step 1 the autopilot was about a hundred lines, and it took seven
versions to get right. Each version failed in an instructive way, and one failure was a
4 cm bug that no amount of staring at the code would have found. The traces and the
instrumentation that found it are the real subject of this chapter: how you debug a
policy that runs a deterministic simulator.

**In this chapter you will learn:**

- what the `cc-cli` commands of Step 1 do, and how to read a tick-by-tick trace;
- how a rollout policy decides when to press a button, by simulating the future;
- why a look-ahead measured in time can be fooled by slowing down, and one measured in
  distance can't;
- how a goal that falls a few centimeters before an edge makes success depend on where
  ticks happen to land, and how instrumenting the rollouts found it;
- why "press only if it clearly helps" is a better rule than "press if it works";
- how fast the referee is (tens of millions of ticks per second on one core) and how
  to measure it honestly.

## The command-line tool

`crates/cc-cli` is a plain Rust binary with `clap` for argument parsing. Its commands:

```rust
#[derive(Subcommand)]
enum Command {
    /// Print the moves × obstacles table (Step 0).
    Table {
        /// Also list every cell's rule.
        #[arg(long)]
        rules: bool,
        /// Print Markdown (the book's Appendix D is generated with this).
        #[arg(long)]
        markdown: bool,
    },
    /// Print the body's numbers (`Params::EARTH`) and the quantities derived from them.
    Params {
        /// Print Markdown (the book's Appendix C is generated with this).
        #[arg(long)]
        markdown: bool,
    },
    /// Replay a tape on a course and print the result.
    Run {
        /// Course name in assets/courses/ (e.g. `training`) or a path.
        course: String,
        /// A tape (`.tape.ron`) or a golden file.
        tape: PathBuf,
        /// Print the state every N ticks.
        #[arg(long)]
        trace: Option<u32>,
    },
    /// Make a tape with the greedy rollout policy.
    Autopilot {
        course: String,
        /// Write the tape here (RON).
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Check the golden files against the current simulator, or rewrite them.
    Golden {
        #[arg(long)]
        write: bool,
    },
    /// Measure simulator steps per second.
    Bench {
        course: String,
        #[arg(long, default_value_t = 2000)]
        runs: u32,
    },
    /// Search for the fastest route over decision points (Step 5).
    Solve {
        course: String,
        /// Greedy best-first (by distance) instead of A*.
        #[arg(long, conflicts_with = "weight")]
        greedy: bool,
        /// Weighted A*: multiply the heuristic by this (e.g. 1.5).
        #[arg(long)]
        weight: Option<f32>,
        /// Also measure the timing window of every press.
        #[arg(long)]
        windows: bool,
        /// Write the route's tape here (RON).
        #[arg(long)]
        out: Option<PathBuf>,
        /// Give up after this many nodes.
        #[arg(long, default_value_t = 2_000_000)]
        max_nodes: usize,
    },
    /// Widen a course's narrowest timing window by small moves of pieces (Step 6).
    Easier {
        course: String,
        /// Write the easier course here (RON).
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Propose small moves of pieces that make an uncleared course clearable (Step 6).
    Fix {
        course: String,
        /// Seed of the simulated annealing.
        #[arg(long, default_value_t = 0)]
        seed: u64,
        /// Write the smallest proposal here (RON).
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Print a lesson of the Dojo or the Labs as a table (Step 7).
    Lab {
        lesson: Lesson,
        /// The course, for search and timing (default: gaps).
        #[arg(long, default_value = "gaps")]
        course: String,
    },
    /// Check the runner's glTF file against the rig builder, or rewrite it (Step 8).
    Rig {
        #[arg(long)]
        write: bool,
    },
    /// Make a share link, or check one with the referee (Step 4).
    Link {
        #[command(subcommand)]
        action: LinkAction,
    },
    /// Slice OpenStreetMap buildings along a line into a rooftop course, at the
    /// largest scale the solver clears (Step 10).
    Slice {
        /// An Overpass API answer (`[out:json]` ... `out geom;`).
        overpass: PathBuf,
        /// Start of the line: LAT,LON.
        #[arg(long, allow_hyphen_values = true)]
        from: cc_slice::LatLon,
        /// End of the line: LAT,LON.
        #[arg(long, allow_hyphen_values = true)]
        to: cc_slice::LatLon,
        /// The course's name (it carries the map data's attribution).
        #[arg(long, default_value = cc_slice::CREDIT)]
        name: String,
        /// Write the chosen course here (RON).
        #[arg(long)]
        out: Option<PathBuf>,
        /// The solver's node limit for each scale.
        #[arg(long, default_value_t = 300_000)]
        max_nodes: usize,
    },
}

/// The lessons `cc-cli lab` prints.
#[derive(Clone, Copy, ValueEnum)]
enum Lesson {
    Jump,
    Swing,
    Energy,
    Search,
    Timing,
    Determinism,
}

#[derive(Subcommand)]
enum LinkAction {
    /// Encode a course, and optionally a run on it, as a link.
    Make {
        /// Course name in assets/courses/ or a path (a path is always inlined).
        course: String,
        /// A tape (`.tape.ron`) or a golden file.
        tape: Option<PathBuf>,
        /// Put the course itself in the link, even for a built-in course.
        #[arg(long)]
        inline: bool,
        /// Put this in front of the query string (e.g. the web build's address).
        #[arg(long, default_value = "")]
        base: String,
    },
    /// Decode a link, replay its run and print the result.
    Check {
        /// A whole URL or its query string; quote it in the shell.
        url: String,
    },
}
```

`cc-cli --help` prints the doc comments as a list:

```text
Headless tools for the ConquerCourse simulator

Usage: cc-cli <COMMAND>

Commands:
  table      Print the moves × obstacles table (Step 0)
  params     Print the body's numbers (`Params::EARTH`) and the quantities derived from them
  run        Replay a tape on a course and print the result
  autopilot  Make a tape with the greedy rollout policy
  golden     Check the golden files against the current simulator, or rewrite them
  bench      Measure simulator steps per second
  solve      Search for the fastest route over decision points (Step 5)
  easier     Widen a course's narrowest timing window by small moves of pieces (Step 6)
  fix        Propose small moves of pieces that make an uncleared course clearable (Step 6)
  lab        Print a lesson of the Dojo or the Labs as a table (Step 7)
  rig        Check the runner's glTF file against the rig builder, or rewrite it (Step 8)
  link       Make a share link, or check one with the referee (Step 4)
  slice      Slice OpenStreetMap buildings along a line into a rooftop course, at the largest scale the solver clears (Step 10)
  help       Print this message or the help of the given subcommand(s)

Options:
  -h, --help  Print help
```

The first six came with Steps 0 to 2. `table` and `params` were introduced in
Chapters 2 and 3; with `--markdown` they produce the tables of Appendices D and C, so
those appendices are generated from the code and can't fall out of date. `golden` was
the subject of Chapter 5; `run`, `autopilot` and `bench` are this chapter's. Each later
command belongs to the chapter of its step: `link` to Chapter 13, `solve` to Chapters 14
and 15, `easier` and `fix` to Chapter 17, `lab` to Chapters 18 and 19, `rig` to
Chapter 20 and `slice` to Chapter 22. Appendix B lists every option.

Every command that takes a course accepts either a name from `assets/courses/` or a
path:

```rust
fn load_course(name: &str) -> Result<Course> {
    let path = course_path(name);
    let text = std::fs::read_to_string(&path)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(Course::parse_with(&text, ron::from_str)?)
}
```

Loading always goes through `Course::parse_with`, so a course the tool accepts is a
course the simulator accepts, with the same validation errors (Chapter 3).

## Reading a trace

`cc-cli run COURSE TAPE` replays a tape and prints its summary. The tape can be a
`.tape.ron` file or a golden file, whose tape it reads. With `--trace N`, it also prints
the state every N ticks and on every tick with an event:

```rust
fn trace_run(track: &Track, tape: &Tape, every: u32) {
    println!(
        "{:>6} {:>8} {:>7} {:>7} {:>7} {:>7}  {:<24} {:<14} events",
        "tick", "t (s)", "x", "y", "vx", "vy", "mode", "input"
    );
    let mut s = SimState::spawn(track);
    while !s.mode.is_final() && s.tick < MAX_TICKS {
        let input = tape.input_at(s.tick);
        step(track, &mut s, input);
        if s.tick.is_multiple_of(every) || !s.events.is_empty() {
            println!(
                "{:>6} {:>8.3} {:>7.3} {:>7.3} {:>7.3} {:>7.3}  {:<24} {:<14} {:?}",
                s.tick,
                seconds(s.tick),
                s.x,
                s.y,
                s.vx,
                s.vy,
                format!("{:?}", s.mode),
                format!("{input:?}"),
                s.events
            );
        }
    }
}
```

The trace replays the tape itself with `input_at` and `step`, instead of calling
`replay`, so that it can print between ticks. Each line shows the state *after* the
tick, together with the input that was held *during* it. Printing every tick with an
event, not just every N, means no landing or slide is ever skipped. Here is the
autopilot's run of the training course, from its golden file, printed every 60 ticks
(half a second):

```sh
cargo run -p cc-cli --release -- run training \
    crates/cc-sim/tests/golden/training.golden.ron --trace 60
```

```text
  tick    t (s)       x       y      vx      vy  mode                     input          events
    60    0.500   2.271   0.000   5.000   0.000  Running                  RIGHT          -
   120    1.000   5.579   0.000   7.000   0.000  Running                  RIGHT          -
   180    1.500   9.079   0.000   7.000   0.000  Running                  RIGHT          -
...
   360    3.000  19.579   0.000   7.000   0.000  Running                  RIGHT          -
   370    3.083  20.162   0.034   7.000   4.118  Airborne                 RIGHT|JUMP     JUMPED
   420    3.500  23.079   0.882   7.000   0.031  Airborne                 RIGHT          -
   471    3.925  26.054   0.000   7.000   0.000  Running                  RIGHT|DOWN     LANDED
   480    4.000  26.579   0.000   7.000   0.000  Running                  RIGHT          -
   507    4.225  28.154   0.034   7.000   4.118  Airborne                 RIGHT|JUMP     JUMPED
   540    4.500  30.079   0.785   7.000   1.421  Airborne                 RIGHT          -
   600    5.000  33.579   0.248   7.000  -3.484  Airborne                 RIGHT|DOWN     -
   608    5.067  34.046   0.000   7.000   0.000  Running                  RIGHT|DOWN     LANDED
   660    5.500  37.079   0.000   7.000   0.000  Running                  RIGHT          -
   673    5.608  37.837   0.000   7.000   0.000  Sliding { ticks_left: 72 } RIGHT|DOWN     SLID
   720    6.000  40.383   0.000   6.021   0.000  Sliding { ticks_left: 25 } RIGHT          -
   780    6.500  43.517   0.000   7.000   0.000  Running                  RIGHT          -
   840    7.000  47.017   0.000   7.000   0.000  Running                  RIGHT          -
   865    7.208  48.475   0.034   7.000   4.118  Airborne                 RIGHT|JUMP     JUMPED
   900    7.500  50.517   0.806   7.000   1.257  Airborne                 RIGHT          -
   944    7.867  53.083   0.600   7.000   0.000  Running                  RIGHT|DOWN     LANDED
...
  1080    9.000  61.017   0.518   7.000  -1.226  Airborne                 RIGHT|DOWN     -
  1140    9.500  64.517  -1.342   7.000  -6.131  Airborne                 RIGHT|DOWN     -
  1160    9.667  65.684  -2.500   7.000   0.000  Running                  RIGHT|DOWN     LANDED|BRACED
...
  1406   11.717  80.034  -2.500   7.000   0.000  Finished                 RIGHT          FINISHED
RunSummary { outcome: Finished, ticks: 1406, final_hash: 332726385450833587 }  (11.717 s, 9 presses)
```

Read it with the course from Chapter 3 next to it. The runner gains 5 m/s in the first
half second (10 m/s²), reaches 7.000 m/s on tick 84 and keeps it. The first jump starts
from x = 20.104 (trace tick 369, not printed) and is at 20.162 after its first tick,
*past* the end of the first ground at 20.0: the body is 0.4 m wide and stays supported
until its center is 20 cm past the edge, and the autopilot uses that margin. On trace
tick 540 the feet are 0.785 m up, above the 0.7 m wall that starts at 30.0. The slide
shows on trace tick 673 (tape tick 672: Chapter 5 explains the difference of one). It
started from x = 37.779, with the front of the body (the center plus half the 0.4 m
width) 2 cm from the beam's face at 38.0: the last possible moment. By tick 780 the
runner has stood up and is back to full speed. The run off the step at 60.0 is a fall,
not a jump (no `JUMPED`), and the landing at -2.5 m is braced. A trace is the cheapest
debugger the project has, and the autopilot's story below is mostly a story of traces.

## A policy that looks ahead

The golden files of Chapter 5 needed tapes that finish their courses. Hand-writing tapes
means guessing on which tick to press and retrying until it works: tedious for three
courses and hopeless for thirty. The full solution is a search over all reasonable
sequences of presses, the solver of Step 5. In Step 1 something much simpler was enough:
a **greedy rollout policy**.

A rollout policy decides what to do *now* by simulating what would happen next. The
referee makes this cheap: clone the small state (32 bytes in Step 1, 48 since Step 3),
step the clone a few hundred times with some inputs, look at the result, throw the
clone away. The autopilot does this for every tick of a run:

1. Hold the **base input**: RIGHT, and DOWN while falling (a brace costs nothing on a
   soft landing and saves 0.7 s on a hard one, Chapter 4).
2. Simulate the base input into the future. If the future is fine, hold it.
3. If not, try pressing JUMP now, then DOWN now, each followed by the base input. Press
   the first one that makes the future fine.

Step 3 taught the same loop to grab and to let go, with two more candidates and a base
input that holds on (Chapter 11); for running, jumping and sliding it decides exactly as
before. That is the whole idea. The hard part, it turned out, is the word "fine".

![The autopilot's decision on every tick, as Step 1 built it: roll out the base input; if it fails, try JUMP, then DOWN, and press the first that succeeds and clearly helps, but only if waiting a tick would no longer work.](../images/ch06-autopilot.svg)

## Seven versions of "fine"

What follows are the versions in the order they were written, each with the result that
led to the next one. The earlier versions no longer exist in the code; they are shown as
they were. All numbers come from the runs at the time.

### Version 1: survive 1.5 seconds

The first definition: a future is fine if, over a horizon of 180 ticks (1.5 s), the
runner doesn't fall and is still moving at the end.

```rust
/// Look-ahead, in ticks (1.5 s).
const HORIZON: u32 = 180;
/// A rollout that ends slower than this is stuck (blocked or stumbling to a halt), m/s.
const MIN_END_SPEED: f32 = 1.0;

/// Apply `first` for one tick, then the base input; does the run survive the horizon?
fn survives(track: &Track, s: &SimState, first: Input, steps: &mut u64) -> bool {
    let mut r = s.clone();
    step(track, &mut r, first);
    for _ in 0..HORIZON {
        match r.mode {
            Mode::Finished => return true,
            Mode::Fallen => return false,
            _ => {}
        }
        let input = base_input(&r);
        step(track, &mut r, input);
    }
    match r.mode {
        Mode::Finished => true,
        Mode::Fallen => false,
        _ => r.vx > MIN_END_SPEED,
    }
}
```

All three courses finished: flat in 539 ticks with one press (RIGHT, at tick 0), gaps in
1229 ticks with 13 presses, training in 1556 ticks with 13 presses. But the tapes were
strange. The first action on the gaps course was a slide, at tick 132, more than 8 m
before the first gap. The training course started with a slide too, at tick 226.

The reason is visible in the definition. A gap 1.6 s ahead makes the base input fail,
because the fall happens inside the 1.5 s horizon. A jump *now* lands short, in the gap,
and fails too. But a slide now slows the runner down, so the fall moves just past
the horizon, and the future "survives". The policy found a way to make its own test
pass without making the run any better: it was hiding the problem behind the horizon.

### Version 2: act at the last moment

The first fix targeted the timing. A press that works now, and still works one tick
later, can wait: pressing as late as possible is what a good player does anyway, and it
should stop the early slides.

```rust
// Act at the last moment: if the same press still works one tick later, wait.
let mut later = s.clone();
step(track, &mut later, base);
let later_candidate = base_input(&later).with(extra);
let can_wait = !later.mode.is_final()
    && later_candidate.pressed_since(later.prev_input).has(extra)
    && survives(track, &later, later_candidate, &mut steps);
if !can_wait {
    choice = candidate;
}
break;
```

The gaps course got *worse*: 1219 ticks, 16 presses, still with slides. And the training
course never finished: the run hit the ten-minute limit (72,000 ticks) after 39,139,652
simulated steps of look-ahead. This version was not traced; it was replaced right away,
because both of its problems had the same root and the next version removed it. The
slides were still the horizon trick, now played one tick later each time. The timeout
came from the new rule having no floor: a runner that is not moving produces the same
future one tick later, so "this still works next tick" is true forever, and the policy
waits forever. The next version added a minimum speed for waiting (`MIN_WAIT_SPEED`,
0.5 m/s).

### Version 3: look ahead in distance

The real fix for the horizon trick is to measure the look-ahead in **distance**, not
time. A future is fine if the runner *covers the next 9 m* without falling or running
into anything. Slowing down can't fake that: the slower runner still has to cover the
same 9 m, and a gap in those 9 m is still there.

Three more changes came with it. Running into something (a `BLOCKED` event) became an
immediate failure, instead of waiting for the speed to drop. The goal counted only when
reached while `Running`. And a cap of 900 ticks kept a rollout from running forever,
long enough for a crawl under a long beam.

The training course finished in 1416 ticks with 11 presses. But the gaps course, 1200
ticks with 14 presses, still began with a slide:

```text
   131    1.092   6.221   0.000   7.000   0.000  Sliding { ticks_left: 72 } RIGHT|DOWN     SLID
```

That slide is at x = 6.2. The first gap starts at 15.0, so the 9 m goal, read from the
trace as 15.22, is just past it.

### Version 4: accept any state at the goal

The trace suggested a reason: with the goal at 15.22 and the ground ending at 15.0, the
base runner is already *in the air* when it reaches the goal, so "reached while
`Running`" can never be true, even though the runner has 6 m of ground left to jump
from. Version 4 accepted any non-fallen state at the goal, since the next ticks would
look again.

The slide moved instead of disappearing: now it started at tick 159, at x = 7.854, and a
second slide appeared at x = 34.8. The training course was unchanged at 1416 ticks. Two
fixes that didn't fix anything meant the explanation was wrong, and it was time to stop
guessing.

### Instrumenting the rollouts

The autopilot was instrumented with a few temporary lines, printing why each rollout
ended, behind an environment variable so that normal runs stayed quiet:

```rust
if r.events.has(Events::BLOCKED) {
    if std::env::var("AP_DEBUG").is_ok() {
        eprintln!(
            "  blocked at x={} y={} tick={} first={first:?} from x={}",
            r.x, r.y, r.tick, s.x
        );
    }
    return false;
}
```

Running `AP_DEBUG=1 cc-cli autopilot gaps` and filtering for rollouts that started near
x = 7.8 printed this:

```text
  blocked at x=16.8 y=-0.29634383 tick=313 first=RIGHT from x=7.795838
  blocked at x=16.8 y=-0.29634383 tick=313 first=RIGHT|JUMP from x=7.795838
  blocked at x=16.8 y=-0.29634383 tick=323 first=RIGHT|DOWN from x=7.8541713
  blocked at x=16.8 y=-0.29634383 tick=323 first=RIGHT from x=7.8541713
  ...
```

Every failing rollout ended the same way: the runner falls into the first gap and hits
the side of the far ground at x = 16.8 (its face is at 17.0, minus the half-width),
0.3 m below the top. Now look at the rollout that *succeeded*: the slide that started at
x = 7.7958. Its goal was $7.7958 + 9 = 16.7958$. The falling body reached 16.7958, four
millimeters before the wall stopped it at 16.8, and Version 4 counted any state at the
goal as success. A runner falling to its death passed the test because it crossed the
goal line a few millimeters before hitting the wall. The base runner from the same
point, moving a little faster, sampled its ticks differently and was blocked first.

### Version 5: the goal counts only on the ground

The fix for that was clear: reaching the goal counts only on the ground, in any grounded
mode. A body in mid-air past the goal may still be falling into a gap. The slide moved
back to tick 131 at x = 6.221, exactly where Version 3 had it, and the training course
still slid at tick 217. Another round of instrumentation, this time printing successful
slides:

```text
  slide ok from x=6.162503 -> x=15.166671 y=0 tick=294 mode=Running
```

The goal of that rollout was $6.1625 + 9 = 15.1625$. The ground ends at 15.0, and the
body stays supported until its center passes $15.0 + 0.2 = 15.2$. So the goal sat
**3.75 cm before the edge**. The sliding runner, moving at a slightly different speed,
had a tick that landed at x = 15.1667: past the goal, still on the ground, success. The
base runner from the same point, at 7 m/s, moves 5.83 cm per tick; its ticks straddled
that 3.75 cm window differently, and its first sample past the goal was already in the
air. Same course, same goal, opposite verdicts, decided by where the ticks happened to
fall.

This is the bug in its general form: **a pass/fail test at a sharp boundary, evaluated
on discrete samples, depends on the phase of the samples**. Slowing down changes the
phase. The policy had found, three times over, that changing the phase is a way to pass.

### Version 6: settle on the ground

The first attempt at removing the phase dependence asked for more than one sample: after
reaching the goal, the body has to stay on the ground for 12 more ticks (about 0.7 m). A
window of 0.7 m can't fit between the goal and an edge 3.75 cm away.

The gaps course now slid at tick 120 (x = 5.579), and the training course at tick 206.
The same artifact, at a different goal distance: any fixed window has a boundary, and
some starting point puts the boundary next to an edge.

### Version 7: press only if it clearly helps

The last change stopped asking only "does the press work?" and started asking "how much
does it help?". Each rollout now also reports its **reach**: the farthest x at which the
body stood on the ground before the rollout ended. This is the version in
`crates/cc-cli/src/autopilot.rs` today:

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

(The `HIT` failure and the success on catching a hold ahead are Step 3's additions,
Chapter 11.) The rollouts are methods of a `Pilot`, which holds the track and the
count of simulator steps the output below reports: every step, the run's own or a
look-ahead's, goes through `Pilot::step`, so none can be left out of the count. A
press is worth making only if its rollout succeeds *and* gets at least
0.5 m farther on the ground than not pressing:

```rust
impl Pilot<'_> {
    /// Does pressing `candidate` now succeed, and get clearly farther than `base`
    /// does?
    fn worth_it(&mut self, s: &SimState, candidate: Input, base: &Rollout) -> bool {
        let r = self.rollout(s, candidate);
        r.ok && r.reach >= base.reach + MIN_GAIN_M
    }
}
```

The slide toward a gap gains a few centimeters of reach: it succeeds by sampling one
tick on the right side of the boundary, but the ground it stands on is the same ground
the base runner stood on. It is rejected. A jump over the gap gains the whole gap and
the ground beyond it. It is accepted. A slide under a beam, where the base runner is
blocked at the beam's face, gains the length of the beam. It is accepted. The threshold
doesn't need tuning to be "about right", only to be much larger than one tick of travel
(5.8 cm) and much smaller than any real obstacle.

All three courses came out clean, and their golden tapes have held these inputs ever
since: flat in 539 ticks with one press, gaps in 1191 ticks with 13, training in 1406
ticks with 9. Every press in them has a purpose you can name.

## The autopilot as it is

The constants record the whole story:

```rust
/// Look-ahead distance, m. Distance, not time: with a time window, slowing down
/// "survives" by pushing the failure past the window.
const LOOKAHEAD_M: f32 = 9.0;
/// Give up a rollout after this many ticks (crawling under a long beam is slow).
const MAX_ROLLOUT_TICKS: u32 = 900;
/// After reaching the goal, the body must stay on the ground this many ticks. Without
/// it, a goal a few centimeters before an edge makes success depend on where the last
/// tick happens to land.
const SETTLE_TICKS: u32 = 12;
/// A press must get at least this much farther on the ground than not pressing, m.
const MIN_GAIN_M: f32 = 0.5;
/// Below this speed the policy never waits for a later press, m/s.
const MIN_WAIT_SPEED: f32 = 0.5;
```

The base input braces while falling. Since Step 3 it also holds on, grabs and catches
lips, which Chapter 11 explains. Since Step 5 it lives in
`crates/cc-solve/src/policy.rs`, because the solver uses the same policy between its
decisions (Chapter 14):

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

The block also holds two helpers. `over_bed` keeps the brace off a trampoline, where it
would stop the bounce (Chapter 12). `something_to_slide_under` is the solver's: it
decides where a slide is worth trying (Chapter 14), and the autopilot never calls it.

And the main loop puts the pieces together, with the last-moment rule and its speed
floor inside. In Step 1 the candidates were the two buttons `JUMP` and `DOWN`; the
`Choice` type that lists them now, with a grab and a release, is Step 3's (Chapter 11):

```rust
pub fn autopilot(track: &Track, max_ticks: u32) -> AutopilotResult {
    let mut pilot = Pilot { track, steps: 0 };
    let mut s = SimState::spawn(track);
    let mut tape = Tape::new(track.fingerprint);
    while !s.mode.is_final() && s.tick < max_ticks {
        let base = base_input(track, &s);
        let mut chosen = base;
        let base_run = pilot.rollout(&s, base);
        if !base_run.ok {
            // The first choice, in order, whose press is worth it.
            let found = Choice::ALL.into_iter().find_map(|choice| {
                let candidate = choice.input(base, &s)?;
                pilot
                    .worth_it(&s, candidate, &base_run)
                    .then_some((choice, candidate))
            });
            if let Some((choice, candidate)) = found {
                // Act at the last moment: if the same decision still works one tick
                // later, wait. Without this, the policy presses as early as possible
                // and, for example, slides toward a gap only because slowing down
                // postpones the fall past the look-ahead.
                let mut later = s.clone();
                pilot.step(&mut later, base);
                // Waiting must not itself fail: a hit (or a wall) on the tick waited
                // for is not undone by acting after it.
                let can_wait = s.vx.abs() >= MIN_WAIT_SPEED
                    && !later.mode.is_final()
                    && !later.events.has(Events::BLOCKED | Events::HIT)
                    && choice
                        .input(base_input(track, &later), &later)
                        .is_some_and(|c| pilot.worth_it(&later, c, &base_run));
                if !can_wait {
                    chosen = candidate;
                }
            }
        }
        tape.record(s.tick, chosen);
        pilot.step(&mut s, chosen);
    }
    AutopilotResult {
        tape,
        steps: pilot.steps,
    }
}
```

`find_map` walks `Choice::ALL` in order and stops at the first choice that is worth it.
Inside the closure, `?` skips a choice that does nothing in this state: `Choice::input`
returns `None` for a press of a button already held, because the simulator derives
presses itself (Chapter 4), and for a release with nothing to let go of. The
last-moment rule then asks whether the same choice, taken one tick later from the state
after one tick of base input, would still beat the base rollout measured now. If it
would, and the runner is moving at least `MIN_WAIT_SPEED`, and the waited tick neither
ends the run nor runs into a wall or a cannonball, the policy holds the base input and
asks again on the next tick. The output on the training course lists every input
change and the cost of all the looking ahead:

```text
RunSummary { outcome: Finished, ticks: 1406, final_hash: 332726385450833587 }  (11.717 s, 9 presses, 411160 steps of look-ahead)
      0    0.000 s  RIGHT
    369    3.075 s  RIGHT|JUMP
    370    3.083 s  RIGHT
    421    3.508 s  RIGHT|DOWN
    471    3.925 s  RIGHT
    506    4.217 s  RIGHT|JUMP
    507    4.225 s  RIGHT
    558    4.650 s  RIGHT|DOWN
    608    5.067 s  RIGHT
    672    5.600 s  RIGHT|DOWN
    673    5.608 s  RIGHT
    864    7.200 s  RIGHT|JUMP
    865    7.208 s  RIGHT
    916    7.633 s  RIGHT|DOWN
    944    7.867 s  RIGHT
   1066    8.883 s  RIGHT|DOWN
   1160    9.667 s  RIGHT
```

About 410,000 simulated ticks to choose the inputs of a 1406-tick run: roughly 290
ticks of thought per tick of action. At the speeds measured below, that is a few
milliseconds. At the end of Step 2 the same run took 361,086; Step 3's extra
candidates account for the difference, and the input changes are the same.

### What the autopilot is not

The autopilot is greedy: it considers one press at a time, looks one tick past it only
to decide whether to wait, and never plans a sequence. It can't find the faster of two
routes, it can't tell you how forgiving a course is, and on a course that needs two
presses in quick succession (jump, then immediately slide on landing) it may fail where
a person succeeds. It exists to make golden tapes and nothing more. Step 5's solver
(Chapter 14) searches over decision points with the same base policy and choices, and
its A* routes are as fast as the autopilot's on five courses and faster on three: by
0.66 s on `warped`, 1.26 s on `rope` and 3.53 s on `bars`.

## How fast is the referee?

`cc-cli bench` replays the autopilot's tape of a course many times and divides the total
number of ticks by the time:

```rust
let track = Track::new(&load_course(&course)?);
let tape = autopilot::autopilot(&track, MAX_TICKS).tape;
let start = Instant::now();
let mut ticks = 0u64;
let mut check = 0u64;
for _ in 0..runs {
    let (_, s) = replay(&track, &tape, MAX_TICKS)?;
    ticks += u64::from(s.ticks);
    check = check.wrapping_add(s.final_hash);
}
let secs = start.elapsed().as_secs_f64();
println!(
    "{runs} replays, {ticks} steps in {secs:.3} s: \
     {:.1} M steps/s on one core (check {check:016x})",
    ticks as f64 / secs / 1e6
);
```

```text
2000 replays, 2812000 steps in 0.042 s: 66.5 M steps/s on one core (check 1303296a49455670)
5000 replays, 5955000 steps in 0.077 s: 77.0 M steps/s on one core (check 05becf3b176d20e0)
```

The first line is the training course, the second the gaps course with `--runs 5000`,
both release builds on an Apple Silicon Mac (an M4 Pro). The numbers move around: three
runs in a row on the training course gave 66.2, 66.9 and 66.5 M steps/s, and two on the
gaps course 77.0 and 73.6. In Step 1 the same two commands measured 60.7 and
99.2 M steps/s, and a run of the dev build (our code at opt-level 1) gave 82.6 M steps/s
on the training course, *faster* than that release run, which says less about the builds
than about noise: a measurement of a few tens of milliseconds is short enough for
scheduling and frequency scaling to matter. Step 3 made the tick larger, and the numbers
barely moved (61.7 to 70.2 M steps/s on the training course right after it). Take the
order of magnitude: **tens of millions of ticks per second on one core**, around 10 to
16 nanoseconds per tick. For the solver of Step 5, that means a million candidate ticks
cost 10 to 20 ms, which is what makes searching on every edit in the World Editor
(Chapter 16) plausible.

The `check` value guards against a compiler too clever for the benchmark: if nothing
used the replay results, the optimizer could remove the replays. It sums the final
hashes, which it can't predict. The first version combined them with XOR and printed
`check 0000000000000000` on every run, because 2000 identical hashes XORed together
cancel out in pairs. A check that is always zero checks nothing, and is suspicious to
anyone reading the output, so it became a wrapping sum.

## How it was built

`cc-cli` was written right after `cc-sim`'s tests passed, in Step 1, with the commands
in the order they were needed: `table` first (Step 0's deliverable), then `run` with
`--trace` to look at what `step` did, then `autopilot` to get tapes, `golden` to freeze
them, and `bench` last. `params` and the `--markdown` options came later, when this book
needed generated appendices.

The autopilot's seven versions were written in one session, each prompted by the run
before it. Looking back, the order of evidence is the lesson:

- Versions 1 and 2 were fixes *guessed from the outputs* (a slide where there should be
  none, a timeout). The first guess was right about the cause, the horizon trick, and
  wrong about the fix.
- Version 3 fixed the cause properly (distance instead of time), and Version 4 was again
  a guess, prompted by a trace.
- Versions 5 to 7 came from *instrumentation*: printing, for each rollout, why it ended
  and where. The 4 mm and 3.75 cm boundaries were visible in the first screenful of
  output, and would have stayed invisible otherwise.

Two small fixes rode along: the golden paths printed by `cc-cli golden --write` came out
as `crates/cc-cli/../../crates/cc-sim/...` until the workspace root was canonicalized,
and clippy asked for `is_multiple_of` in the trace and a collapsed `if let` in
validation.

*Bevy Beyond Games*, Volume 1, Chapter 11 runs batch experiments on a headless
simulation; `cc-cli` is the same idea without Bevy at all, because the referee doesn't
need it.

## Common pitfalls

- **A binary test at a sharp boundary.** If a policy, a search or a test asks "did we
  get past X?" on discrete ticks, something will eventually pass by landing on the right
  side of X by a few millimeters. Measure progress and compare with a margin.
- **Looking ahead in time when the question is about space.** Anything that slows down
  can push a failure past a time horizon.
- **Waiting rules without a floor.** "Wait if waiting still works" never ends for a
  state that doesn't change.
- **Benchmarks whose results are never used.** Combine them into something printed, and
  make sure that something can't be constant.

## Summary

- `cc-cli` runs everything headless: the primitives table, the body's numbers, replays
  with traces, the autopilot, golden checks and a benchmark; later steps add their own
  commands.
- A trace prints the state after each tick with the input held during it, and every tick
  with an event; it is the project's cheapest debugger.
- The autopilot is a greedy rollout policy: hold RIGHT (and brace while falling),
  simulate ahead, and press JUMP or DOWN (since Step 3, also grab or let go) only when
  the base input fails.
- It took seven versions: from a time horizon to a distance goal, from "works" to "works
  and gains at least 0.5 m of ground", with a last-moment rule and a speed floor.
- The decisive bugs were phase effects at sharp boundaries, a 4 mm one and a 3.75 cm
  one, found by instrumenting the rollouts rather than by reading code.
- The referee runs at tens of millions of ticks per second on one core.

## Exercises

1. Remove the minimum gain (set `MIN_GAIN_M` to 0) and run `cc-cli autopilot gaps`.
   Where does the first slide appear now?
   *Hint:* it should reproduce one of the versions above. The autopilot lists tape
   ticks, one less than the trace ticks quoted for the versions (Chapter 5); compare
   with 120, 131 and 159.
2. Add an `--explain` flag to `cc-cli autopilot` that prints, for every press, the reach
   of the base rollout and of the chosen press.
   *Hint:* `Rollout` already has `reach`; return it from `worth_it` too.
3. Build a course the autopilot can't finish but a person can, and explain why.
   *Hint:* a low beam right after the landing of a jump needs DOWN within a few ticks of
   landing, while the autopilot holds DOWN during the fall.
4. Make `cc-cli bench` report the median of five measurements instead of one, and
   compare the spread of debug and release builds.
   *Hint:* `std::time::Instant` per batch; sort the five rates.
