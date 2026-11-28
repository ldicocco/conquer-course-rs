# Outline: *The Referee*

*Building a Deterministic Physics Obstacle-Course Game in Rust and Bevy*

This book describes how the project in this repository works and how it was developed.
It grew with the project: one or more chapters per step of [PLAN.md](../PLAN.md),
written when the step was built. All eleven steps are built and written; a chapter
listed in `src/SUMMARY.md` without a source file would be shown as planned by the
build. The appendices existed from the start and were extended with every step.

## The reader

An experienced programmer who knows Rust and wants to see a real project built end to
end: a deterministic simulation used as the referee for a game, its tools, and a
Bevy front end. Some Bevy knowledge helps. For Bevy itself the book refers to
*Bevy Beyond Games* (same author, Bevy 0.20) rather than re-teaching it.

Unlike *Bevy Beyond Games*, this book is about a game, so game vocabulary (player,
course, run, obstacle) is fine. Two threads run through every chapter:

- **How it works**: the design, the code, and why it is that way.
- **How it was developed**: the order of the work, the measurements, the bugs found
  and how they were found, and the decisions that were changed. The development log
  (Appendix G) keeps the dated record; chapters tell the story.

## Ground rules of the project the book must convey

1. One deterministic simulator at 120 Hz is the referee for everything.
2. No AI at runtime: search, optimization and fixed rules instead.
3. `cc-sim` depends on nothing but `serde` and `libm`; Bevy only wraps it.
4. Same inputs, same bits: golden files, stable hashes, a determinism lint.
5. The primitives table (moves × obstacles) is decided before the code.

## Parts and chapters

Status: every chapter is **written** (Steps 0–10).

### Front matter

- **Preface** (written). What the book is, who it is for, how the book and the
  project grow together, conventions, how to run the code.

### Part I · The Project

1. **A Referee for an Obstacle Course** (written). The original ConquerCourse and what
   made it work (one simulator as referee). What this project keeps, replaces and drops,
   and why there is no AI at runtime. The architecture: `cc-sim`, `cc-share`,
   `cc-solve`, `cc-lab`, `cc-rig`, `cc-slice`, `cc-cli`, `cc-server`, `cc-game`. The
   plan in eleven steps and how the book follows it. Sources: PLAN.md, workspace
   `Cargo.toml`.
2. **Primitives First: Moves × Obstacles** (written). Step 0. Why the original's
   author would start here. Moves and obstacle kinds, the `listed_enum!` macro, the
   table as data, statuses, the test that fails on an empty cell, `cc-cli table`. The
   body's numbers decided up front (arm reach 1 m, not 2.4 m; lowered to 0.7 m after
   Step 10, Chapter 20). Sources: `cc-sim/src/primitives.rs`, `params.rs`.

### Part II · The Referee

3. **A World in a Lane** (written). Units and axes. `Params` and why reach lives
   there. `Course` (what a designer writes, RON) and `Track` (what is stepped).
   Pieces: ground, wall, low beam; gaps as absence. Validation. The fingerprint and
   why the name is left out. Contact tolerance. Sources: `course.rs`, `params.rs`,
   `assets/courses/*.ron`.
4. **One Tick** (written). `SimState`, `Mode`, `Events`, `Input`. The fixed order
   inside `step`: input, velocity by mode, gravity, x, y, mode changes. Semi-implicit
   Euler. Axis-separated collision against boxes. Running, jumping (coyote time, jump
   buffer), sliding and crawling, bracing and stumbling. Held buttons in, presses
   derived inside; SOCD. Sources: `sim.rs`, `input.rs`.
5. **Same Keys, Same Bits** (written). What determinism requires of `f32`; the
   `clippy.toml` lint; the stable FNV-1a hash; tapes (run-length inputs) and replay;
   golden files and when to rewrite them; the textbook check (projectile range, apex,
   airtime within explained bounds; gravity scaling). Sources: `hash.rs`, `tape.rs`,
   `tests/golden.rs`, `tests/physics.rs`, `clippy.toml`.
6. **Headless Tools and a Greedy Autopilot** (written). `cc-cli`: table, run with
   trace, autopilot, golden, bench (over 60 M steps/s). The autopilot's development
   as a case study: time look-ahead, last-moment rule, distance look-ahead, the
   4-cm edge bug found by tracing, settle ticks, minimum gain. What it is not (the
   solver). Sources: `cc-cli/src/*.rs`.

### Part III · The Game Shell

7. **Bevy Around the Referee** (written). Step 2. Why `cc-game` never decides
   anything. `RunPlugin`: resources, `FixedUpdate` at 120 Hz, `HeldInput` vs
   `just_pressed`, restart. Input with leafwing-input-manager. The wiring test at
   three frame rates and through the live path. Workspace setup (default-members,
   profiles). Sources: `cc-game/src/run.rs`, `keyboard.rs`, `tests/replay.rs`,
   `Cargo.toml`.
8. **Seeing the Run** (written). The scene from boxes; the placeholder runner as a
   hierarchy; interpolation by the fixed clock's overstep; pose from state; the follow
   camera. Sources: `view.rs`.
9. **Instruments** (written). The debug view: hitbox, velocity, two predicted futures
   computed by cloning the simulator. The HUD and the ASCII-only default font.
   Unattended runs: `--tape`, `--record`, `--screenshot`, exit. How screenshot reviews
   found four problems. Sources: `debug.rs`, `hud.rs`, `capture.rs`, `main.rs`.

### Part IV · Obstacles (Step 3)

10. **Warped Walls and Ledges** (written). What Step 3 added to the referee (pieces,
    typed solids, modes, the grab buffer, a tick with free and attached paths) and how
    a trace diff proved old runs unchanged. The wall run and its formula; ledges, the
    four conditions of a grab, the pull-up; one rule for walls, gaps and warped walls.
    Sources: `course.rs`, `sim.rs`, `params.rs`, `tests/cells.rs`, `hud.rs`.
11. **Bars, Ropes and the Lache** (written). Holds; the pendulum with `libm`; pumping
    and quadratic drag chosen by an energy balance; reach from a swinging shoulder
    ($d \le 2r\sin\theta$); grabs and releases that keep the center of mass; the
    autopilot learns to hang. Sources: `sim.rs`, `tests/cells.rs`, `autopilot.rs`,
    `view.rs`, `debug.rs`.
12. **Trampolines and Cannonballs** (written). Restitution, jumps on contact and the
    brace; hazards with no state (SplitMix64 as a counter-based generator); hits counted
    once; the autopilot's one-decision limit and the last-moment bug. Step 3 in
    numbers. Sources: `sim.rs`, `cannon.rs`, `tests/cells.rs`, `autopilot.rs`.

### Part V · Runs Worth Sharing (Step 4)

13. **Ghosts, Share Links and the Browser** (written). Phases on Bevy states and the
    restart as a transition; the ghost in lockstep and the rule for which run it is;
    best runs kept by fingerprint; the binary tape (varints, base64url), measured
    before choosing; links as hostile input (`Tape::check`, names never paths); the
    browser build, the address bar and `localStorage`; golden replays on wasm32 and a
    browser run replayed natively. Sources: `cc-share`, `flow.rs`, `store.rs`,
    `run.rs`, `main.rs`, `web/`, `tests/golden_wasm.rs`.

### Part VI · The Solver (Step 5)

14. **Searching over Decision Points** (written). The base policy and choices shared
    with the autopilot; plans; nodes, windows of base policy and passes; quantized
    duplicates and ties by presses; A*'s bound from `Params`, the center of mass and the
    grab's millimeter; why the first search drowned (slack, not branching) and the
    slide filter; greedy, A*, weighted A* compared; resumable search, the game's two
    drivers, the ideal ghost. Sources: `cc-solve`, `cc-game/src/solver.rs`, tests.
15. **Timing Windows and the Drum Lane** (written). Three definitions of a window;
    scripted probes, the pace limit and the probe budget; resumable windows; what the
    eight courses' windows say (and the warped wall's shortcut); the drum lane. Sources:
    `cc-solve/src/windows.rs`, `cc-game/src/drum.rs`.

### Part VII · Making Courses (Step 6)

16. **The World Editor** (written). The Edit phase and a root per piece; picking and
    dragging with a ray-plane intersection and a snap; edits as diffs, undo and redo;
    the panel with bevy_egui 0.43 / egui 0.36 and collected commands; the live verdict
    with the solver's edit settings; `Work<T>`; black screenshots of an idle session.
    Sources: `cc-game/src/editor.rs`, `edit.rs`, `work.rs`, `view.rs`, `solver.rs`.
17. **Fixing Courses without AI** (written). Scoring a course resumably; "make it
    easier" by hill climbing around the hardest press; "suggest fixes" by seeded
    simulated annealing around the stuck point, and the polish; the broken course and
    the rule its fixes reveal. Sources: `cc-solve/src/tune.rs`, `tests/tune.rs`.

### Part VIII · Learning (Step 7)

18. **The Dojo** (written). `cc-lab`; the jump against the parabola and the referee's
    rule at other steps (checked bit for bit at 120 Hz); apex and range errors; the
    swing's period against the small-angle and exact (AGM) periods, and drag; stored
    energy, restitution² and the integrator's loss; the lab window. Sources:
    `cc-lab/src/dojo.rs`, `cc-game/src/lab.rs`, `tests/lessons.rs`.
19. **The Labs** (written). Greedy, weighted A* and A* compared resumably, with their
    explored states; the timing map (rectangle on gaps, slanted on rope); flipping one
    bit of a golden tape, flips that reconverge and one that costs 0.7 s. Sources:
    `cc-lab/src/labs.rs`, `cc-game/src/lab.rs`.

### Part IX · Characters and Community (Steps 8–10)

20. **Characters Driven by the Simulator** (written). Step 8. Where the character comes
    from (a program, `cc-rig`); one skeleton built from `Params`, and the arms it showed
    to be too long (reach lowered from 1 m to 0.7 m, the swing shortened with it to keep
    the center of mass at the hips); poses as data, `libm` quaternions, forward
    kinematics, fit tests against the referee's boxes; a GLB written by hand and
    checked like a golden file (and in Blender); `drive`: clips and phases from state
    with no clock, hands that reach only when the referee would grab; two-bone IK by the
    law of cosines, never stretching; the game side (embedded asset, paused clips seeked
    each frame, cross-fades, IK between animation and propagation); the end-to-end test
    over the golden runs and the rope hand it caught. Sources: `cc-rig`,
    `cc-game/src/character.rs`, `cc-rig/tests/rig.rs`.
21. **A Server that Replays Every Run** (written). Step 9. Only shared things go to the
    server; what it stores (no address, no free text); names from two word lists and
    hashed tokens; the messages in `cc-share` (64-bit numbers as hex); the referee on
    the server (the replay and the claim; a course proved by a run, not a search);
    `Service` and its order of checks and locks; daily quotas and the rate limit;
    weekly and all-time boards with window functions; expiry and keepers; the audit;
    axum and the blocking pool (why rusqlite, not sqlx); the game as a client (ehttp,
    an inbox, publishing, the board's best replayed before it races, sharing from the
    editor, the community list); tests through the router and end to end; the browser
    build against the server. Sources: `cc-server`, `cc-share/src/api.rs`,
    `builtin.rs`, `cc-game/src/board.rs`, `editor.rs`, `tests/board.rs`.
22. **Real Places, Time of Day and Film** (written). Step 10. The World Slicer without
    AI: Overpass data, crossings and a skyline, starting on a roof, the solver choosing
    the scale; the dead band between the jump's apex and the shoulder; four lighting
    presets; the first-person camera from the referee's shoulder; films rendered
    offscreen with a fixed clock and a shot list, and how reproducible they are; what
    Step 10 leaves out; a look back over the eleven steps. Sources: `cc-slice`,
    `cc-cli` (`slice`), `cc-game/src/sky.rs`, `view.rs`, `film.rs`, `main.rs`.

### Appendices (started at Step 0, extended with every step)

- **A. Setting Up and Building**: toolchain, platform needs, building and testing the
  workspace, the browser build, the server, the extras and the book.
- **B. Command Reference**: `cc-cli`, `cc-game` (with its keys and films),
  `cc-server`, the browser build, `tools/build_book.py`.
- **C. The Body's Numbers**: every field of `Params` with its value and the derived
  quantities.
- **D. The Primitives Table**: the full table, generated from the source.
- **E. File Formats**: courses, tapes, golden files, share links, stored runs and
  saved courses, the character's glTF file, the server's messages and database, shot
  lists, the slicer's input and its courses.
- **F. Glossary**.
- **G. Development Log**: dated decisions, measurements and bugs.
- **H. Further Reading**: the article, the chapters of *Bevy Beyond Games* each step
  relies on, simulation and determinism, search, the server, maps, light and film,
  characters and animation, crates.
