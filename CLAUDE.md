# CLAUDE.md

Guidance for working in this repository. Read [PLAN.md](PLAN.md) for the full plan
(steps 0–10) and [README.md](README.md) for the layout and commands.

## What this is

A partial Rust/Bevy equivalent of *ConquerCourse* (article in `references/`, a local
copy that git ignores because the article is copyrighted; never commit it): a
side-scrolling ninja-course game around **one deterministic 120 Hz simulator** that
judges everything: play, ghosts, solvability search, timing windows, lessons and
server-side checks of submitted runs.

Done: all of Steps 0–10 (`cc-sim`, `cc-share`, `cc-solve`, `cc-lab`, `cc-rig`,
`cc-slice`, `cc-cli`, `cc-server`, `cc-game`, `web/`; all obstacles of the primitives
table, eight courses with golden tapes; phases, ghost, best runs, share links, the
browser build; A* over decision points, timing windows, the drum lane; the World Editor
with "make it easier" and "suggest fixes"; the Dojo and Labs; the rigged runner; the
server that replays every ranked run and every shared course's proof, with boards,
limits and expiry; the World Slicer, times of day, first person and films). The book
covers every step (Chapters 1–22). Open item: the dead band in the rules (steps between
the jump's 0.9 m apex and the 1.4 m shoulder can't be climbed; Chapter 22), a decision
for the primitives table.

## Non-negotiable rules

1. **No AI at runtime.** The game, solver and server use only plain code: simulation,
   search, optimization and fixed rules. Open-weight models may appear only as optional
   offline asset tools under `tools/`, never called by shipped code. Features the
   article did with an LLM (course suggestions, moderation) are done by search and
   by policy.
2. **`cc-sim` never depends on Bevy** (or on any format crate; only `serde` and
   `libm`). Formats live beside it: `cc-share` (base64, deflate) for links. The game,
   the solver, the CLI and the server all link it. Keep `SimState`
   small and `Clone`, because search copies it at every branch; state that only one
   mode needs goes in that `Mode` variant.
3. **Determinism.** In `cc-sim`:
   - use only `+ - * /` and `sqrt` on `f32`. Take `sin`, `cos`, `atan2`, `powf`, `exp`
     and `ln` from the `libm` crate (a dependency since Step 3). `clippy.toml` bans the
     `std` versions and `mul_add`;
   - no `HashMap`/`HashSet` iteration, no wall-clock time, no unseeded randomness;
   - hash with `hash::StableHasher`, field by field, never with `std::hash`;
   - inputs are *held* bitmasks. Presses and releases are derived inside `step` from
     `prev_input`, never in the game's input code.
4. **Golden files** (`crates/cc-sim/tests/golden/`). If a golden test fails, either the
   change is a bug (fix it) or the behavior change is deliberate. In that case run
   `cargo run -p cc-cli -- golden --write`, say so explicitly, and commit the new files
   with the change. Never regenerate them just to make a test pass without explaining
   why the behavior changed.
5. **The primitives table** (`cc-sim/src/primitives.rs`). A new `Move` or
   `ObstacleKind` needs a row for every pair, or the test fails, and that is
   intended. When a pair becomes implemented, change its `Status` to `Implemented` and
   add its test to `CELLS` in `cc-sim/tests/cells.rs`;
   `every_implemented_cell_has_a_test` fails until you do.
6. **The game never decides anything.** `cc-game` only reads `Run`, writes
   `HeldInput`, and draws. Gameplay rules go into `cc-sim`. `RunPlugin` (src/run.rs)
   must stay headless-capable (`MinimalPlugins` + `StatesPlugin`, start in
   `Phase::Running`); `cc-game/tests/replay.rs` proves the fixed-step wiring reproduces
   the golden hashes at several frame rates and keeps the ghost in lockstep. Keep it
   passing. Anything read from outside (links, stored runs, the server's boards and
   community courses) is checked and replayed before it is believed.
7. **The solver shares the policy.** `cc_solve::policy` (base input, choices) is used
   by the autopilot, the search and the timing windows; `run_plan` is the only way a
   plan becomes ticks. `cc-solve/tests/solver.rs` checks that A*'s speed bound holds on
   every step of its searches (weighted A* on every course, plain A* on the courses
   where hands grab): a new obstacle that moves the center of mass faster than
   `speed_bound` (or a grab that pushes it farther than `GRAB_SLACK`) must update it.
8. **Reach comes from `Params`**, never from meshes or animations. Animation
   follows the simulator's state and never feeds back into it: `cc_rig::drive` is a
   function of a `SimState`, the IK is clamped to the bones, and the skeleton is
   built from `Params`. The character's file (`assets/characters/runner.glb`) is
   generated: after a deliberate change to `cc-rig`'s skeleton, clips or body, run
   `cargo run -p cc-cli -- rig --write`, say so, and commit it with the change
   (`the_committed_asset_is_current` fails until you do). Never edit the file by hand.

## Commands

```sh
cargo test --workspace                       # includes cc-game (compiles Bevy)
cargo run -p cc-game -- --course training    # play
# Check the window from a script: replay a tape, screenshot at a tick, exit.
cargo run -p cc-game -- --tape crates/cc-sim/tests/golden/training.golden.ron --screenshot /tmp/s.png --shot-tick 690
cargo clippy --workspace --all-targets      # must be warning-free
cargo fmt --all
cargo run -p cc-cli -- golden               # verify golden replays
cargo run -p cc-cli -- run <course> <tape> --trace 12
cargo run -p cc-cli --release -- bench training
cargo run -p cc-cli -- link check '?course=training&tape=...'
cargo run -p cc-cli --release -- solve <course> --windows   # A*; --greedy, --weight 1.5
cargo run -p cc-cli --release -- easier <course>   # / fix <course> (Step 6)
cargo run -p cc-game -- --edit --course broken     # the World Editor (F2 in the menu)
cargo run -p cc-cli --release -- lab <lesson>      # jump swing energy search timing determinism
cargo run -p cc-game -- --lab search --course gaps # the Dojo and Labs (F3)
cargo run -p cc-cli -- rig                         # check the runner's glTF (--write: rewrite)
cargo run -p cc-server --release -- serve --db /tmp/cc.sqlite [--web web/dist]  # Step 9
cargo run -p cc-game -- --server http://127.0.0.1:3000   # with a leaderboard (P, B)
cargo run -p cc-server -- audit --db /tmp/cc.sqlite      # replay everything stored
cargo run -p cc-cli --release -- slice street.json --from LAT,LON --to LAT,LON  # Step 10
cargo run -p cc-game -- --tape … --film /tmp/f --fps 30 [--shots assets/films/bars.shots.ron]
cargo run -p cc-game -- --time-of-day dusk --camera first   # T and C in play
cargo run -p cc-game -- --tape … --zoom 3 --no-ui --no-debug --screenshot /tmp/c.png  # close-up
cargo test -p cc-sim --target wasm32-unknown-unknown --test golden_wasm   # node
web/build.sh && python3 -m http.server --directory web/dist 8080          # browser
# Scripts: --fresh (no saved best runs), --ghost <tape>, --shot-wait N (menu shots).
```

Toolchain: Rust 1.100 (pinned in `rust-toolchain.toml`), edition 2024. Dev builds use
opt-level 1 for our code and 3 for dependencies (Bevy). `default-members` excludes
`cc-game`, so plain `cargo build`/`cargo test` don't compile Bevy; pass `-p cc-game` or
`--workspace`.

## Conventions

- Units: meters, seconds, m/s. x runs along the course toward the finish, y is up,
  and positions are the feet (center bottom of the body).
- One tick = `cc_sim::DT` = 1/120 s. Durations in `Params` that are counted in ticks
  are named `*_ticks`.
- Order inside `step` is fixed and documented: input → velocity by mode → gravity →
  move x → move y → mode changes. Changing the order changes every golden file.
- Courses are RON files in `assets/courses/<name>.course.ron`. The CLI accepts the bare
  name.
- Bevy (`0.20.1`) and leafwing-input-manager (`0.22`, keyboard only) are defined once in
  the root `Cargo.toml` (`[workspace.dependencies]`).
- Bevy's built-in font covers ASCII only: no arrows, bullets or block characters in
  HUD text.
- Lessons (`cc-lab`) compute with the referee only; a copy of a referee rule (the
  jump lesson's integrator) must be tested bit for bit against the referee. Long lab
  or editor work is resumable and runs as `Work<T>`, never in one slice.
- The editor changes courses only through `Edit` + `Switch::to` (validated, undoable);
  it never touches a run. egui is 0.36 (bevy_egui 0.43): `egui::Panel`, not
  `SidePanel`; UI systems go in `EguiPrimaryContextPass`.
- Native screenshots come out black (15,057 bytes) when the session has been idle; the
  browser build in headless Chrome (DevTools protocol from node) renders regardless.
- wasm-bindgen is pinned (`=0.2.130`) to the installed CLI; bump both together.
  Code for the browser only goes behind `cfg(target_arch = "wasm32")` (see
  `store.rs`); the built-in courses are compiled in (`cc_game::BUILTIN`).
- The `clippy.toml` determinism lint applies to the whole workspace. `cc-game` allows it
  at crate level (the view's smoothing is not part of the referee). Don't add that
  allow to `cc-sim`.
- `cc-rig` (Step 8) is pure (no Bevy) and obeys the determinism lint: its output file
  is compared byte for byte. glam is the workspace's `default-features = false,
  features = ["std"]`: any other glam feature is unified into Bevy's glam and rebuilds
  all of Bevy (`libm` would also change Bevy's math). Joints are found by
  `Bone::name`; clips are the file's animations in `Clip::ALL` order. In Bevy 0.20 a
  glTF scene is spawned with `WorldAssetRoot` and announced by `WorldInstanceReady`.
- leafwing 0.22: actions are polled from `ActionState<Action>` in `PreUpdate` after
  `InputManagerSystem::ManualControl`. `Actionlike` has no `variants()`; list actions
  explicitly.
- The built-in courses and the server's JSON messages live in `cc-share` (`builtin`,
  `api`), so the game and the server compile in the same courses and types;
  `cc_game::BUILTIN` re-exports them. 64-bit numbers travel as 16 hex digits.
- `cc-server` (Step 9): `Service` holds the logic without HTTP; handlers run it on the
  blocking pool; replays happen outside the database lock, and counts are re-checked
  where they are written. A course is accepted with a run that finishes it (a proof),
  never by searching on the server. No address and no free text is stored. Its tests
  use `tower::ServiceExt::oneshot` with a `ConnectInfo` extension and a test clock.
- The game's HTTP client is ehttp 0.7 (`board.rs`): answers go into an inbox drained
  once per frame; POST with `Request::post_json` (`post` + `with_header` sends two
  content types). In a test with a manual clock, every `app.update()` is a tick: never
  wait for the network by updating while a run is going.
- Films (`--film`) build a second app with no window or winit, `ManualDuration(1/fps)`
  and the camera rendering into an image; they are immune to the black screenshots.
  Frames are reproducible to within a pixel or two, not byte for byte.
- `cc-slice` (Step 10) reads Overpass JSON; the repository keeps no map data (ODbL),
  only a made-up block in `crates/cc-slice/tests/data/`. The public Overpass server
  refuses automated load; fetch by hand.
- `cc-cli golden` reports `broken` as having no golden file (it can't be finished).

## Reference book

*Bevy Beyond Games* (Bevy 0.20, three volumes) is in `../bevy-beyond-games`; the
chapters are under `volume-N/book/chapters/`. Use it for Bevy patterns: fixed timestep
(Vol 1 Ch 9), headless apps (Ch 11), testing (Ch 14), gizmos (Ch 19), picking (Ch 22),
egui (Ch 23), WASM (Ch 28), reproducible physics (Vol 2 Ch 11), replay (Vol 2 Ch 17),
input (Vol 3 Ch 5, which recommends leafwing-input-manager for a fixed set of actions).
It does not cover skeletal animation or IK; use Bevy's own examples for those.

## The book

`book/` holds *The Referee*, a book about this project (plan: `book/OUTLINE.md`,
conventions: `book/AUTHORING.md`). When a step of PLAN.md is built:

- write its chapters (never before the code exists) and extend the appendices
  (commands, formats, glossary, development log in `book/src/G-development-log.md`);
- include code with `{{#include ../../path:anchor}}`, adding anchors with
  `tools/anchor.py`; copy outputs from real runs;
- rebuild with `python3 tools/build_book.py all` (needs pandoc, Typst, Graphviz).

Anchor comments (`// ANCHOR: name`) in the sources are used by the book: don't remove
or rename them without updating the chapters (`build_book.py check` finds broken ones).
Keep lines within 88 columns (`rustfmt.toml`).
