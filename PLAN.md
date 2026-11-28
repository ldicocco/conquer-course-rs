# ConquerCourse in Rust and Bevy: a step-by-step plan

A plan for a partial equivalent of *ConquerCourse* (Han Qi, Level Up Coding, Nov 2026;
a local copy may be kept in `references/`, which git ignores), built in Rust with
**Bevy 0.20.1** (the newest release on crates.io as of 2026-11-22), using *Bevy Beyond
Games* (`../bevy-beyond-games`, three volumes, written for Bevy 0.20) as the reference
text.

**Status (2026-11-28):** all eleven steps are done (`crates/cc-sim`, `crates/cc-share`,
`crates/cc-solve`, `crates/cc-lab`, `crates/cc-rig`, `crates/cc-slice`, `crates/cc-cli`,
`crates/cc-server`, `crates/cc-game`, `web/`; Rust 1.100, Bevy 0.20.1); see README.md.
Step 10 built four of its seven extras and left three out. Sections 2 and 3 describe
what was built where it differs from the first draft.

Constraint: **no AI in the runtime.** The article uses AI almost everywhere: Claude for
code and inverse kinematics, Tripo, SAM 3D and Muse Image for characters, Kimodo for
motion, Muse Spark for moderation and course suggestions. Every runtime feature below
is plain code: simulation, search, optimization and fixed rules. Open-weight models
appear only as optional, offline tools for preparing assets, never as part of the game.

---

## 1. What we keep, what we drop

The article's main point is technical: **one deterministic simulator at 120 Hz is the
referee for everything.** The game, the Dojo and Labs, the solvability check, the ghost,
the timing windows and the server-side run check all call the same code. That idea
needs no AI, and Rust suits it well. The plan is built around it.

| Article feature | In this project | Without AI, via |
|---|---|---|
| Fixed 120 Hz deterministic simulator | **Core** | Pure Rust crate, no Bevy dependency |
| Run / jump / slide / vault / wall / monkey bars / rope / lache | **Core** (a subset at first) | State machine plus a table of moves × obstacles |
| 3D look, side-scrolling lane | **Core** | Bevy 3D with a side camera (the article also settled on one lane) |
| Debug view: speed meter, predicted landing | **Core** | Gizmos; run a cloned copy of the simulator ahead |
| Taiko-style "drum lane" of key prompts | **Core** | Timing windows measured by the simulator |
| Ghost of the best run, share link | **Core** | Input tape replay; course and tape encoded in the URL |
| Solvability check (Search Lab: greedy vs A*) | **Core** | Search over input decisions |
| World Editor with undo | **Core** | Picking, gizmos, egui |
| "Make it easier" | **Core** | Local search that widens the narrowest timing window |
| "Ask AI for ideas" (fix an unclearable course) | **Replaced** | Seeded local search / simulated annealing over obstacle positions, checked by the simulator |
| Dojo (physics) and Labs (CS) | **Core** (a few lessons) | egui pages driven by the simulator |
| Leaderboard + server replay | **Later** | `axum` + SQLite; the server links the same simulator crate |
| Rigged characters, mocap, IK | **Later** | CC0 rigged models and clips, hand-written two-bone IK |
| Photo → 3D piece, text → character | **Dropped** (optional offline tool) | Pieces built from primitives; an optional offline open-weights pipeline, never in the runtime |
| World Slicer (real cities) | **Optional** | OpenStreetMap building footprints and heights → rooftop profile |
| AI moderation of uploads | **Dropped** | No photos or free text in shared content; names from a limited set |
| Demo filming | **Later** | Scripted camera on the replay; offscreen capture |

---

## 2. Architecture

```text
conquer-course-rs/                 Cargo workspace, bevy = "0.20.1" defined once
  crates/
    cc-sim/      PURE RUST. Course model, character state machine, step(), input tape,
                 state hash. Depends on serde and libm only (libm since Step 3).
    cc-solve/    Search (greedy, A*), timing windows, "make easier", "fix course".
                 Depends on cc-sim (and libm for one cosine).
    cc-share/    Share links: tapes and courses in a URL (Step 4); the built-in
                 courses and the server's messages (Step 9).
    cc-cli/      Headless: solve, verify, bench, write golden hashes.      (Vol 1 Ch 11)
    cc-game/     The Bevy app: render, input, camera, animation, UI, editor, Dojo, Labs.
    cc-server/   axum + SQLite (rusqlite): verify tapes, leaderboard, rate limits
                 (Step 9).
    cc-lab/, cc-rig/, cc-slice/   lessons (Step 7), the runner (Step 8), the World
                 Slicer (Step 10); pure crates, no Bevy.
  assets/
    courses/*.course.ron
```

Why `cc-sim` doesn't depend on Bevy:

- Search runs the simulator millions of times, so a step must be a plain function on a
  small `Clone` struct, with no `World` around it.
- The server and the CLI link it without Bevy (compare the slim headless build in Vol 1
  Ch 28 and `ecs-standalone` in Vol 1).
- Tests are plain `#[test]`s (level 1 in Vol 1 Ch 14).

Bevy only *wraps* it. A `Resource` holds the live `SimState`. A `FixedUpdate` system at
120 Hz pushes one input mask and calls `step()`. `Update` systems interpolate the
transforms between the previous and the current state.

### The simulator's contract

As built in Steps 1 and 2 (the first draft had a `Body` struct, an `UP` button, `step`
on a `Course` and a free `hash` function):

```rust
// cc-sim
#[derive(Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Input(pub u16);      // held: LEFT RIGHT JUMP DOWN GRAB_L GRAB_R

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SimState {
    pub tick: u32,
    pub x: f32,                 // feet, m (lane plane: x along, y up)
    pub y: f32,
    pub vx: f32,
    pub vy: f32,
    pub facing: i8,
    pub mode: Mode,             // Running, Airborne, Sliding, Stumbling, Fallen, Finished
    pub prev_input: Input,      // edges (press/release) are computed inside the sim
    pub coyote: u8,
    pub jump_buffer: u8,
    pub bracing: bool,
    pub events: Events,         // JUMPED, LANDED, BLOCKED, FELL, ... for audio/animation
}

// `Track` is a validated `Course` compiled to solid boxes.
pub fn step(track: &Track, s: &mut SimState, input: Input); // 1/120 s, pure
impl SimState { pub fn hash(&self) -> u64 }                 // FNV-1a, field by field

pub struct Tape { pub course: u64, pub changes: Vec<(u32, Input)> } // run-length
```

Step 3 added `WallRun`, `Hanging { hold, hand, grip, angle, omega }` and `Ledge {..}`
modes, a per-hand `grab_buffer`, typed solids (`Surface`), and cannonballs computed from
the tick and the seed instead of stored (book, Chapters 10–12).

Rules that keep it deterministic (Vol 2 Ch 11 covers the same rules for Avian):

- `f32` with only `+ - * / sqrt`, which IEEE 754 makes exact on every platform,
  WebAssembly included. Take `sin`, `cos`, `atan2` and `powf` from the `libm` crate,
  never from `std`, because `std` uses the platform's math library (Vol 2 Ch 11 measured
  the last-bit differences on macOS). glam came in with `cc-rig` (Step 8) with only its
  `std` feature: its `libm` feature would be unified into Bevy's glam and change Bevy's
  math, so `cc-rig` takes its sines and cosines from `libm` directly.
- No `HashMap` iteration in `step`. No wall-clock time. No `rand` without a seed
  (Vol 2 Ch 2).
- Golden tests: replay committed tapes and compare the final `hash`, natively and on
  `wasm32` (with `wasm-bindgen-test`, under node); in CI once the project has one.
- **Don't use a general physics engine for the character.** The article's character is
  kinematic: moves have reach numbers ("grab if hands are within X m"), and a pendulum
  for the rope. A hand-written state machine is deterministic, cheap to clone (search
  depends on that) and easy to explain in the Dojo. Avian (Vol 2 Ch 7–11) can still
  power decoration that never affects the result, such as debris or a ragdoll after a
  fall.

---

## 3. Step by step

Each step ends with something you can run. The chapter references are to *Bevy Beyond
Games*.

### Step 0: design the primitives first (half a day)

This is the article's own top regret, and the first thing it says it would do
differently: decide the *moves × obstacles* interaction table before writing any code.

- In `cc-sim`, `enum Move` (Run, Jump, Slide, Brace, LedgeGrab, Swing, Release) and
  `enum ObstacleKind` (Ground, Gap, Wall, LowBeam, WarpedWall, Bars, Rope, Trampoline,
  Cannonball). The first draft had ten moves (Roll, WallKick, Vault, ...) and nine
  kinds; it was cut to seven by seven, and Trampoline and Cannonball were added back
  before Step 3.
- `const TABLE: &[Cell]`: one cell per pair, with a `Status` (`Implemented`, `Planned`,
  `NotApplicable`), the keys involved and a one-line rule. (The first draft had an
  `Interaction` enum with `Allowed{reach, window}`; reach lives in `Params` instead.)
- A test fails when any pair is missing from the table (the article's takeaway 3: an
  empty cell fails the build), and `tests/cells.rs` requires a test for every
  `Implemented` cell.
- Fix the body numbers here: hip height, arm reach of about 1.0 m (the article cheated
  with 2.4 m and then had to fake the animation), jump impulse, run speed, gravity 9.81.
  (As built: 1.0 m until the rigged runner of Step 8 showed it was still too long; it
  is 0.7 m now, a real arm's length from shoulder to grip.)

### Step 1: the headless simulator (2–3 days)

- `cc-sim`: flat ground, gaps, a wall; Running, Airborne and Sliding modes; jump on the
  press edge; slide on DOWN while running; "brace" on DOWN in the air near landing (the
  article's S key does both).
- Semi-implicit Euler at dt = 1/120.
- `Tape`, `hash`, `serde` for courses (RON) and tapes.
- `cc-cli run course.ron tape.ron` prints the final state; `cc-cli bench` reports steps
  per second. Aim for well over a million steps per second for a single core, because
  search depends on it.
- Tests: projectile range matches `v²·sin(2θ)/g` within an error bound you can explain.
  That bound becomes a Dojo lesson about integration error.

Book: Vol 1 Ch 9 (fixed step, integrating a model), Ch 11 (headless), Ch 14 (testing).

### Step 2: the Bevy shell (2 days)

- `cc-game`: `Time::<Fixed>::from_hz(120.0)`. One `FixedUpdate` system:
  `sample_input → step → record tape`.
- **Pitfall:** don't read `just_pressed` in `FixedUpdate`. It can be missed or counted
  twice when frames and ticks don't line up. Sample the *held* state into the `Input`
  bitmask and let `cc-sim` derive the edges from `prev_input`. Replays then match by
  construction.
- Input mapping with **leafwing-input-manager** (0.22). Vol 3 Ch 5 recommends it for one
  context with a fixed set of actions, and its `ActionState` serializes. WASD plus the
  arrow keys, Q/E for left and right hands.
- Rendering: a capsule body or a procedural stick figure, boxes for obstacles, a side
  camera that follows with damping, and interpolation by
  `Time::<Fixed>::overstep_fraction()`.
- Debug gizmos: a velocity arrow, a speed bar against the speed needed for the wall, and
  a **predicted path**: clone the `SimState`, step it for 1.5 s with the current input
  held, and draw the polyline.

Book: Vol 1 Ch 4–6, 9, 18 (rendering), 19 (gizmos); Vol 3 Ch 4 (cameras) and Ch 5
(input).

### Step 3: obstacles, one row of the table at a time (4–6 days)

The order goes from simple to hard to tune:

1. **Gap / platform**: landing, falling, respawn.
2. **Trampoline**: restitution, a "stored energy" lesson.
3. **Warped wall**: convert run speed into wall-run height, then LedgeGrab within reach
   and a mantle. The required speed is a formula, so it shows up in the debug view.
4. **Monkey bars**: Q/E alternate; each grab checks reach from the current hand.
5. **Rope**: hold E to grab and keep holding. A pendulum, θ'' = −(g/L)·sin θ, using
   `libm::sinf`; pump by moving the hips; release keeps the tangential velocity.
6. **Lache pair**: swing on a bar, release, and grab the next within reach.
7. **Cannonballs**: deterministic spawns from the course's seed; slide under them.

For each obstacle: a row in the table, unit tests, a sample course in
`assets/courses/` and a golden tape.

As built: the gap row came with Step 1 (respawn is a restart). Ledges catch walls, gap
edges and the warped wall's lip with one rule; bars, ropes and the lache are one
pendulum model (`libm::sinf`/`cosf`/`atan2f`) whose reach comes from the swinging
shoulder; a grab is a buffered press of Q or E, held to keep the grip; trampolines
bounce at restitution × impact (+ jump, capped); cannonballs use SplitMix64 as a
counter-based generator, so they add no state. Courses: `warped`, `bars`, `rope`,
`bounce`, `cannons`.

Book: Vol 1 Ch 16 (assets: courses as asset files with hot reload), Vol 2 Ch 1 (data
formats).

### Step 4: runs, ghosts and sharing (2–3 days)

- States: `Menu → Countdown → Running → Finished` (Vol 1 Ch 10).
- On finish, keep the `Tape`. The ghost is a second `SimState` fed from a tape and drawn
  translucent.
- **Share link without a server:** `?course=<id or base64>&tape=<base64(zstd(tape))>`.
  A tape is a few hundred bytes, so a 30-second challenge fits in a URL, the same quick
  start the article gives.
- WebAssembly build: `wasm32-unknown-unknown`, `wasm-bindgen` and WebGL2 (Vol 1 Ch 28).
  Read the query string with `web-sys`. Do this early, as the article stresses: being
  playable in a browser made playtesting quick.

As built: phases are a Bevy state (`Menu`, `Countdown`, `Running`, `Ended`; a fall
ends a run too), and a restart is entering `Countdown`. The ghost is the fastest
finished run known for the course (yours or a shared one), stepped to the run's tick.
Best runs are kept by course fingerprint (`~/.conquer-course/` or `localStorage`).
Links are `?course=<name>` or `?custom=<deflated RON>` plus `&tape=<base64url>`; the
tape is a binary format of varints, 11–65 bytes for the golden runs, so it is not
compressed (zstd was not needed). The link code is a new crate, `cc-share`, because
`cc-sim` takes no format crates. `cc-cli link make/check`. The golden replays pass on
wasm32 (node), and a run recorded in Chrome replays natively to the golden hash
(book, Chapter 13).

Book: Vol 1 Ch 10, 15, 28; Vol 2 Ch 3 (saving) and Ch 17 (recording and replay).

### Step 5: the solver as referee (4–5 days), the heart of the project

- **Search space:** don't search frame by frame. Search over **decisions at decision
  points** (when grounded, at the top of a swing, near a grab): choose an action from
  a small set (jump now, jump in +k ticks, slide, grab, release at phase φ, ...), then
  step the simulator to the next decision point. A node is `(SimState, tape_so_far)`.
- **Deduplicate** by quantizing the state (position to 2 cm, velocity to 5 cm/s,
  mode).
- **Greedy:** the farthest progress each time. **A\*:** g = ticks so far, h = remaining
  distance divided by maximum run speed, which never overestimates. Count expansions for
  both, because the Search Lab displays those counts.
- **Outputs:** clearable or not, and the fastest tape, which becomes the "ideal ghost".
- **Timing windows:** for each press in the ideal tape, move it ±N ticks and record
  which shifts still clear. Window widths give a difficulty score and the beats of the
  **drum lane**: an egui or `bevy_ui` strip where notes scroll and their spacing shows
  time.
- **Never block the UI:** run search on `AsyncComputeTaskPool` natively. On the web
  there are no threads by default (Vol 1 Ch 28), so make the search *resumable*: a
  `Search` struct with `fn run(&mut self, budget: usize)`, called each frame with a node
  budget. The article mentions UI blocking from its simulator's searches. Plan for this
  from the start.

As built: the base policy and choices moved from the autopilot into `cc_solve::policy`;
a node expands into every useful choice on each tick of a 24-tick window, plus a pass;
duplicates by a quantized key, ties by fewer presses. A*'s heuristic uses the center of
mass (a grab moved the feet by a meter in one tick on the bars course) and a speed bound
from `Params`, less 1 cm per hold (30 cm since the arm and the swing were shortened: a
grab pushes the body farther). The first search drowned in slack (slides on open
ground); offering a slide only near something to slide under made plain A* solve all
eight courses (0.000–2.55 s then; under 2 s now). Greedy and weighted A* are strategies
too. A timing window is where a moved press still lets the route's remaining keys, in
order, finish within 0.25 s (a scripted re-plan); fixing later presses or re-planning
freely both gave nonsense. The game solves on the async pool natively and 2,000 nodes
per frame in a browser; the route is the ideal ghost and the drum lane (book, Chapters
14–15).

Book: Vol 1 Ch 12 (performance, parallelism), Ch 13 (async tasks); Vol 2 Ch 12
(routing and A*).

### Step 6: World Editor (4–6 days)

- Pick, drag and snap pieces in the lane (Vol 1 Ch 22 picking, Ch 19 transform gizmo;
  Vol 3 Ch 2 workbench, Ch 8 shapes as entities, Ch 10 selection).
- An egui side panel for each piece's parameters (Vol 1 Ch 23; Vol 3 Ch 1 inspectors
  from reflection).
- An undo/redo command stack holding course diffs.
- **Live verdict:** after each edit (debounced), restart the resumable search. Show
  "Clearable in 12.4 s" or "No route: stuck at x = 34 m".
- **"Make it easier"** (no AI): hill-climb over small moves of pieces (±10 cm, ±5 cm of
  height) to maximize the narrowest timing window, keeping only edits that stay
  clearable.
- **"Suggest fixes"**, replacing the article's "Ask AI for ideas": simulated annealing
  with a seeded RNG over piece positions near the point where the search got stuck.
  Score by progress reached, then by window width. Show each proposal as a teal ghost
  outline with a ghost run, and apply on click. This is the article's own "let a referee
  judge the suggestions" idea, minus the language model. The suggestions come from
  search, so they are reproducible and explainable, which a Lab can use.

As built: `Phase::Edit` (F2), a `PieceView` root per piece, mesh picking with observers,
drags snapped to 10 cm and committed at the end, `Edit` diffs with undo/redo, an
anchored egui window (egui 0.36 has no `SidePanel`), the live verdict with weighted A*
(300,000 nodes) while editing. `cc_solve::tune`: "make it easier" hill-climbs around the
hardest press (warped, when it was built: 16 ms to 216 ms); "suggest fixes" anneals
around the stuck point with a seeded SplitMix64, then polishes the best results by
undoing and shrinking changes (`broken`: the wall may be at most 2.95 m above the ground
before it; 3.25 m with the longer arms of the time). Both run on the async pool natively
and sliced in a browser; `cc-cli easier`, `cc-cli fix` (book, Chapters 16–17).

### Step 7: Dojo and Labs (3–5 days, more as you add lessons)

egui pages with sliders and live plots. Use `egui_plot` or gizmo plots (Vol 1 Ch 19).
Every number comes from `cc-sim`:

- **Gap jump:** the analytic parabola next to the simulator's trajectory, and the gap
  between them (integration error at 120 Hz against 30 Hz).
- **Rope swing:** pendulum period against amplitude; small-angle approximation against
  the exact solution.
- **Stored energy:** trampoline, PE ↔ KE bars.
- **Search Lab:** a trap course where greedy fails and A* clears it, with expansion
  counts side by side.
- **Timing Lab:** heat-map of press tick × outcome, showing how a timing window arises.
- **Determinism Lab:** run a tape twice and compare hashes, then flip one bit of input
  and show where the runs diverge.

As built: a pure crate, `cc-lab`, computes the lessons; the game draws them (F3, egui
window, egui_plot 0.37) and `cc-cli lab` prints them. Dojo: the jump (the referee's rule
re-run at 30–240 Hz, identical to the referee at 120 Hz), the swing (referee, small-angle
and exact period by the AGM; drag shortens large swings), stored energy (restitution²,
and the integrator's small loss). Labs: greedy, weighted A* and A* with their explored
states; a timing map of two presses; a determinism lab that flips one button on one tick
(most flips reconverge; RIGHT let go for one tick costs 0.71 s). Not done: the trap
course where greedy fails and A* clears it; the two candidates measured didn't show the
contrast (book, Chapters 18–19).

### Step 8: characters and animation (open-ended; the book doesn't cover this)

*Bevy Beyond Games* doesn't cover skeletal animation, so use Bevy's own examples
(`AnimationGraph`, `AnimationPlayer`, glTF skins) instead.

- **Simulation drives animation, never the reverse.** Map `(Mode, phase)` to a clip and a
  normalized time. Reach always comes from the simulator's numbers (the article's "one
  skeleton" rule).
- Assets: CC0 rigged humanoids and animation packs (for example Quaternius's, sold or
  given away as CC0; check each license), the CMU motion-capture database retargeted in
  Blender, or keyframes you make yourself. All of this preparation happens offline in
  Blender. The runtime loads only glTF.
- A hand-written **two-bone IK** (analytic, about 60 lines) puts the hands on the ledge or
  bar at the moment of the grab. In the article Claude tuned this; here it is a
  formula.
- Start with the procedural stick figure from Step 2. The article concluded that
  clumsy, silly movement "is part of the charm".

As built: no asset pack and no Blender work; a program makes the character. A new pure
crate, `cc-rig`, builds a 16-joint skeleton from `Params` (shoulders at
`shoulder_height`, grips `arm_reach` below them), keys 11 clips as data, makes a body
of simple solids bound rigidly to joints, and writes `assets/characters/runner.glb`
byte-identically (libm, serde structs); `cc-cli rig` checks it like a golden file and
`rig --write` rewrites it. `cc_rig::drive` maps a state to clips and phases with no
clock (the run cycle by distance, the jump by vy, ...) and to hand targets; free hands
reach only when the referee's reach test would let them grab. Two-bone IK by the law
of cosines, clamped to the bones. The game embeds the file, seeks paused clips each
frame, cross-fades weights, and runs the IK between Bevy's animation systems and
transform propagation. Tests hold poses to the referee's boxes and put every hand on
its hold over the golden runs (book, Chapter 20). The skeleton made the reach visible:
1.0 m arms put the hands at knee height. They were kept at first, to show the
referee's reach instead of hiding it; after Step 10 the rules changed, not the mesh,
which may never fake reach: `arm_reach` is 0.7 m and the overhead reach 2.1 m, and the
bars, the rope and the walls of the warped course were lowered 0.3 m so that a hanging
body's feet stay where they were. In the same revision `swing_length` went from 1.5 to
1.2 m, so that a hanging body's center of mass stays at the hips, 0.9 m above the feet;
the swings got shorter and faster. Every golden file (a course's fingerprint includes
its `Params`) and the character were regenerated.

### Step 9: server, leaderboard, abuse limits (3–4 days)

- `cc-server`: `axum` + `sqlx` (SQLite). `POST /runs {course_hash, tape, name}` replays the
  tape with `cc-sim` and stores the run only if it finishes and the hash matches. That is
  the article's layer 5, unchanged.
- Course submissions are accepted only if the server's solver finds a route (layer 4).
- Moderation without AI: no photos and no free text. Player names come from a
  "word-word-number" generator or pass a word-list filter. Per-IP and per-day limits
  (`tower_governor`). Expiry rules as in the article (14 and 30 days, "keepers").
- The client uses `bevy_http_client` or `reqwest` through `bevy_tokio_tasks`
  (Vol 2 Ch 5; Vol 1 Ch 13).

As built: `cc-server` on axum 0.8 and rusqlite 0.43 (bundled SQLite; every request
already runs on a blocking thread for its replay, so sqlx's async buys nothing), with
tower_governor (20 requests, then one per 250 ms, per address) and tower-http (CORS,
`--web` serves the browser build). A ranked run must finish and match the tick and hash
the game reported (the claim), or it is refused with both results. A shared course comes
with a run that finishes it, replayed instead of searched (21 µs against up to 2.55 s
then, about 2 s now), and is listed once another player finishes it. Names are
word-word-number from two lists of 64 words; tokens are kept as SHA-256 hashes; no
address and no free text is stored. Policy: 30 runs and 3 courses per player per day, 3
new players per address per day; boards of all time and of this week (Monday UTC);
expiry after 30 days (unlisted) or 14 (listed), keepers at 10 players; `cc-server sweep`
and `audit`. The messages and the built-in courses moved to `cc-share`. The game's
client is ehttp 0.7 with an inbox: P publishes, B switches the board, the board's best
is replayed before it races, the editor shares courses with the solver's route as proof,
and the menu lists community courses (book, Chapter 21).

### Step 10: optional extras

- **World Slicer without AI:** take OpenStreetMap building footprints and heights along a
  line and extrude them into rooftop platforms. Start the character on a roof, as the
  article decided. Data under ODbL, attribution required. Vol 3 Ch 11 covers maps and
  large worlds.
- Time of day (Morning, Noon, Golden Hour, Dusk) as light and atmosphere presets
  (Vol 3 Ch 13).
- A first-person camera, which the article found surprisingly playable.
- High and low paths: a course becomes a graph of segments, and the leaderboard has one
  board per path.
- Roller coaster on a spline: Bevy's `CubicCardinalSpline` and arc-length sampling in
  `cc-sim`.
- Demo capture: replay a tape with a scripted camera and save frames offscreen (Vol 1
  Ch 24). The fixed clock makes the video smooth, the same fix the article describes.
- *Optional offline* open-weights tools for making assets (image segmentation, depth or
  motion models) live in a separate `tools/` directory, are run by a developer, and
  produce glTF. They are never shipped or called by the game or the server.

As built: the **World Slicer** is `cc-slice` and `cc-cli slice`: an Overpass answer
(fetched by hand), segment–polygon crossings into a skyline, a course starting on the
first roof, built at 1:1 to 1:8 and judged by weighted A*; the largest cleared scale is
written with the ODbL credit. It found a dead band in the rules (steps between the
jump's 0.9 m apex and the 1.4 m shoulder can't be climbed), left for the primitives
table. **Time of day**: four presets (T, `--time-of-day`). **First person**: the eyes
from the referee's shoulder (C, `--camera first`). **Demo capture**: `--film` renders a
replay offscreen with `TimeUpdateStrategy::ManualDuration` and a RON shot list, one PNG
per frame. Not built: high and low paths and the roller coaster (both start in the
primitives table and the course model), offline asset tools (nothing left to prepare
after Step 8) (book, Chapter 22).

---

## 4. Rough budget and order of risk

| Step | Days | Risk |
|---|---|---|
| 0 Primitives table | 0.5 | Low, but skipping it is what hurt the article most |
| 1 Headless sim | 2–3 | Medium: the numbers decide whether it feels good |
| 2 Bevy shell | 2 | Low |
| 3 Obstacles | 4–6 | Medium: tuning the feel |
| 4 Runs, ghost, wasm | 2–3 | Low |
| 5 Solver | 4–5 | **High**: the design of the decision points decides whether search finishes in time |
| 6 Editor | 4–6 | Medium |
| 7 Dojo/Labs | 3–5 | Low |
| 8 Animation | open | High effort, can be postponed |
| 9 Server | 3–4 | Low technically; the policy is the hard part |

Steps 0–5 make a playable vertical slice: a few courses, ghost, drum lane, debug view and
solvability, in the browser. That is the part of the article whose design is still
worth reproducing.

## 5. Crates (check versions for Bevy 0.20 when you start)

`bevy 0.20.1`, `leafwing-input-manager 0.22`, `bevy_egui 0.43` (+ `egui_plot`),
`serde`, `ron`, `glam` (feature `libm`), `libm`, `bevy_common_assets` /
`bevy_asset_loader`, `bevy_rand` / `bevy_prng` (for cosmetic randomness only; `cc-sim`
needs a seeded generator for cannonballs, to be chosen in Step 3 within its serde-only
rule, for example a hand-written SplitMix64), `base64`, `zstd` (or `lz4_flex` for a
pure-Rust wasm build), `axum`, `sqlx`, `tower_governor`. Avian 0.8 only for decoration.

As built (the root `Cargo.toml` defines them once): `bevy 0.20.1`,
`leafwing-input-manager 0.22` (keyboard only), `bevy_egui 0.43` and `egui_plot 0.37`,
`serde`, `ron`, `clap`, `libm`; `glam` with only `std` (see section 2), `serde_json`,
and `gltf` in tests, for the character; `base64` and `miniz_oxide` (deflate) for links,
since tapes need no compression; `wasm-bindgen` and `web-sys` for the browser;
`axum`, `tokio`, `tower`, `tower-http`, `tower_governor`, `rusqlite` (not sqlx), `sha2`
and `getrandom` for the server; `ehttp` for the game's client. Courses load without an
asset plugin, cannonballs need no random crate (a SplitMix64 in `cc-sim`), and Avian
was not needed.
