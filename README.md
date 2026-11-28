# conquer-course-rs

A partial equivalent of *ConquerCourse*, a browser game in which you run, jump and
swing through a ninja-warrior course and every obstacle teaches the physics behind it
(Han Qi, Level Up Coding, Nov 2026; see [References](#references)). This version is
written in Rust, with Bevy 0.20 for the game.

The core of the original is one deterministic simulator that runs at a fixed 120 steps
per second and always gives the same result for the same keys. It decides whether a
course can be cleared, drives the ghost and the lessons, and checks submitted runs. That
simulator is the core of this project too. Unlike the original, **no AI runs in the
game or the server**: suggestions come from search and optimization, characters from
open assets.

[PLAN.md](PLAN.md) describes the whole project in eleven steps (0–10). The book
*The Referee* ([book/](book/README.md), PDF in `book/The-Referee.pdf`) explains how
the project works and how it was developed; it grows with every step.

## Status

| Step | | State |
|---|---|---|
| 0 | Moves × obstacles table | done: `cc-sim/src/primitives.rs`, `cc-cli table` |
| 1 | Headless simulator | done: run, jump (coyote time, jump buffer), slide, crawl, brace and stumble; gaps, walls, low beams; tapes; golden tests |
| 2 | Bevy shell | done: `cc-game` plays courses at 120 Hz from the keyboard or a tape; interpolated 3D view, follow camera, debug view with predicted paths, HUD |
| 3 | Obstacles | done: warped wall, ledges (walls, gap edges), monkey bars, rope, lache, trampoline, cannonballs; all 35 meaningful cells of the table implemented and tested; 8 courses with golden tapes |
| 4 | Runs, ghosts and sharing | done: menu, countdown, results; a ghost of the fastest known run; best runs kept; share links (`cc-share`, `cc-cli link`); the browser build (`web/`), with the golden replays checked on wasm32 |
| 5 | Solver | done: `cc-solve`, A* (and greedy, weighted A*) over decision points, solving all eight courses; timing windows and difficulty; `cc-cli solve`; the game solves in the background, races the ideal ghost and draws the drum lane |
| 6 | World Editor | done: F2 opens it; drag and snap pieces, edit numbers, undo/redo, live verdict; "make it easier" (hill climbing) and "suggest fixes" (seeded simulated annealing), judged by the solver; `cc-cli easier`, `cc-cli fix` |
| 7 | Dojo and Labs | done: F3; the jump, the swing and stored energy against the textbook; greedy vs A* with explored states, a timing map, a determinism lab; `cc-lab`, `cc-cli lab` |
| 8 | Characters and animation | next |
| 9–10 | Server, extras | planned |

## Layout

```text
Cargo.toml            workspace (Rust 1.100, edition 2024)
rust-toolchain.toml   pins Rust 1.100
clippy.toml           bans f32::sin and the like (determinism; use libm)
rustfmt.toml          max_width = 88 (code fits a printed page in the book)
book/                 the book: src/ (Markdown), generated chapters and PDF
tools/                build_book.py (the book), anchor.py (code anchors for it)
assets/courses/       courses in RON
crates/
  cc-sim/             the simulator: pure Rust, depends only on serde and libm
    src/primitives.rs   Step 0: the moves × obstacles table
    src/params.rs       the body's numbers (reach, speeds, jump)
    src/course.rs       Course (what you write) and Track (what is stepped)
    src/sim.rs          SimState and step(): one tick of 1/120 s
    src/cannon.rs       cannonballs as a formula of the tick and the seed (SplitMix64)
    src/tape.rs         input tapes, replay, golden files
    src/hash.rs         stable FNV-1a hash of states and courses
    tests/cells.rs      one test per implemented cell of the primitives table
    tests/golden/       committed tapes with the exact result they must reproduce
    tests/golden_wasm.rs  the golden replays again, on wasm32 (Step 4)
  cc-share/           share links: binary tapes, base64url, deflated courses (Step 4)
  cc-solve/           the solver: base policy, plans, A*/greedy search, timing windows (Step 5),
                      and tuning: make it easier, suggest fixes (Step 6)
  cc-lab/             the Dojo's and the Labs' lessons, computed by the referee (Step 7)
  cc-cli/             headless tools: table, params, run, autopilot, golden, bench, solve, link
  cc-game/            the Bevy 0.20 app
    src/run.rs          RunPlugin: cc-sim stepped in FixedUpdate (headless-capable)
    src/keyboard.rs     leafwing-input-manager: keys → held-button mask
    src/view.rs         course meshes, placeholder runner, interpolation, camera
    src/debug.rs        hitbox, velocity, predicted paths (Tab)
    src/hud.rs          time, speed, state, events, result
    src/capture.rs      --record, --screenshot, --exit-on-end
    src/flow.rs         menu, countdown, results, best runs, ghost, links (Step 4)
    src/store.rs        best runs (file or localStorage), the address bar (Step 4)
    src/solver.rs       the course solved in the background; the ideal ghost (Step 5)
    src/drum.rs         the drum lane: the route's presses as notes (Step 5)
    src/editor.rs       the World Editor: picking, dragging, panel, helpers (Step 6)
    src/edit.rs         course edits as diffs, undo and redo (Step 6)
    src/lab.rs          the Dojo and the Labs: lessons in an egui window (Step 7)
    tests/replay.rs     the game's wiring reproduces the golden hashes; the ghost
web/                  the browser build: index.html, build.sh (Step 4)
```

## Playing

```sh
cargo run -p cc-game                          # the menu: choose a course, Enter
cargo run -p cc-game -- --course gaps
cargo run -p cc-game -- --record /tmp/my.tape.ron           # keep your run
cargo run -p cc-cli -- run training /tmp/my.tape.ron        # verify it headless
cargo run -p cc-game -- --link '?course=training&tape=ATU_1vBYMbXIAALxAgYBAjMKMgIjBgECMwoyAkAKAQK_AQYBAjMKHAJ6Cl4C'
```

Keys: A/D or ←/→ run, W/↑/Space jump, S/↓ slide (hold it in the air to brace for a
hard landing), Q/E grab, R restart, Esc menu, Tab toggles the debug view. In the menu,
↑/↓ choose a course and Enter starts. Your best run on each course is kept in
`~/.conquer-course/` and races you as a ghost; `--fresh` keeps nothing. On the results
screen, L prints a share link to the ghost's run. F2 opens the World Editor (drag
pieces, edit their numbers, undo/redo, "make it easier", "suggest fixes");
`--edit --course broken` opens it on a course that can't be finished. F3 opens the
Dojo and the Labs (`--lab search`, `--lab timing --course rope`, ...).

### In a browser

```sh
rustup target add wasm32-unknown-unknown            # once
cargo install wasm-bindgen-cli --version 0.2.130    # once (the version in Cargo.lock)
web/build.sh                                        # about two minutes the first time
python3 -m http.server --directory web/dist 8080    # open http://localhost:8080/
```

The page reads a share link's query string (`?course=training&tape=...`), keeps best
runs in `localStorage`, and puts a link to the ghost's run in the address bar. The debug view draws the hitbox,
the velocity, where you go if you keep holding the same keys (green, or red if that
ends in a fall or against a wall) and where a jump pressed now would land (yellow).

Replay a tape, and capture a screenshot from a script:

```sh
cargo run -p cc-game -- --tape crates/cc-sim/tests/golden/training.golden.ron
cargo run -p cc-game -- --tape crates/cc-sim/tests/golden/training.golden.ron \
    --screenshot /tmp/shot.png --shot-tick 690          # exits after the shot
```

The first build of `cc-game` compiles Bevy and takes a few minutes. Plain
`cargo build`/`cargo test` skip the game (`default-members`); use `-p cc-game` or
`--workspace`.

## Tools and tests

```sh
cargo test --workspace                          # unit, cell, physics, golden and game-wiring tests
cargo run -p cc-cli -- table --rules            # the moves × obstacles table
cargo run -p cc-cli -- params                   # the body's numbers and what follows from them
cargo run -p cc-cli -- autopilot training --out /tmp/t.tape.ron
cargo run -p cc-cli -- run training /tmp/t.tape.ron --trace 12
cargo run -p cc-cli -- golden                   # check golden files
cargo run -p cc-cli -- golden --write           # regenerate after a deliberate change
cargo run -p cc-cli --release -- bench training # 50 to 60 M steps/s on one core (M-series Mac)
cargo run -p cc-cli --release -- solve training --windows   # fastest route, timing windows
cargo run -p cc-cli --release -- solve gaps --greedy        # or --weight 1.5
cargo run -p cc-cli --release -- easier warped              # widen the hardest press
cargo run -p cc-cli --release -- fix broken                 # fixes for a course with no route
cargo run -p cc-cli --release -- lab swing                  # a lesson as a table (jump, swing, ...)
cargo run -p cc-cli -- link make training crates/cc-sim/tests/golden/training.golden.ron
cargo run -p cc-cli -- link check '?course=training&tape=...'   # replay a link's run
cargo test -p cc-sim --target wasm32-unknown-unknown --test golden_wasm   # in node
cargo clippy --workspace --all-targets
```

The `autopilot` is a greedy rollout policy that holds RIGHT and presses JUMP or DOWN
at the last moment that still works. It exists to produce golden tapes. The solver
(`solve`) searches over the same decisions with A* and is faster on three courses.

## Writing a course

```ron
(
    name: "Training",
    spawn: (1.0, 0.0),          // feet position, m
    finish_x: 80.0,
    // optional: seed, kill_y (default -6.0), params (default: Params::EARTH)
    pieces: [
        Ground(x0: 0.0, x1: 20.0, top: 0.0),     // solid down to the kill plane
        Wall(x0: 30.0, x1: 30.6, top: 0.7),
        LowBeam(x0: 38.0, x1: 40.5, bottom: 1.0, thickness: 0.4),
    ],
)
```

Gaps are not pieces: a gap is a stretch with no ground. A course is validated on load:
the spawn must stand on a piece and must not overlap one.

## References

- The original article, Han Qi, "ConquerCourse: Building a Physics and Computer
  Science Ninja game", Level Up Coding, November 2026:
  <https://levelup.gitconnected.com/conquercourse-building-a-physics-and-computer-science-ninja-game-1b25ba567936>.
  It is not part of this repository; `references/` is ignored by git, for a local
  copy.
- *Bevy Beyond Games* (three volumes, Bevy 0.20), in `../bevy-beyond-games`. PLAN.md
  links each step to its chapters.

## License

MIT OR Apache-2.0.
