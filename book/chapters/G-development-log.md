# Appendix G · Development Log

> [!NOTE]
> The dated record of the project: decisions, measurements, bugs, and how the bugs were
> found. The "How it was built" sections of the chapters tell these stories; this
> appendix keeps them in order. It was extended with every step, and covers the whole
> project: Steps 0–10, the start of this book, and the reviews and revisions between
> and after them.

## 2026-11-22 · The plan

- Read the ConquerCourse article and the table of contents of *Bevy Beyond Games*.
  Bevy 0.20.1 confirmed as the newest release on crates.io; the book's examples target
  it.
- Wrote `PLAN.md`: keep, replace and drop; the architecture (`cc-sim` pure, Bevy only
  wraps it); eleven steps with risks; crates. Ground rule from the owner: **no AI at
  runtime**, open-weight models at most as offline asset tools.
- Decided the character is kinematic, not driven by a physics engine: deterministic,
  cheap to clone for search, explainable in lessons. Avian kept for decoration only.

## 2026-11-22 · Steps 0 and 1: the table and the referee

- **Primitives table** first: 7 moves × 7 obstacle kinds = 49 cells. A first draft had
  10 × 9; cut to keep every cell a real decision. `listed_enum!` generates `ALL` so
  the completeness test can't miss a variant.
- **Body numbers** chosen backward from the courses: 6 m jump range at 7 m/s requires
  a take-off speed of about 4.2 m/s (apex 0.9 m); arm reach 1.0 m, not the 2.4 m the
  original allowed. A plausibility test protects them.
- **Course model:** `Course` (written) vs `Track` (compiled boxes); gaps as absence of
  ground; validation of spawn and pieces; a fingerprint that leaves out the name. The
  kill plane started as a constant at −3 m and became the course field `kill_y`
  (default −6 m) when the training course needed a 3.1 m drop.
- `SimState` is 32 bytes (`size_of`): cheap to clone at every branch of a search.
- **Step function** with a fixed order: input, velocity by mode, gravity, x, y, mode
  changes. Semi-implicit Euler at 1/120 s. Coyote time and jump buffer of 8 ticks each.
- **First compile error:** a test closure borrowed `a.tick` while `step` held `&mut a`
  (E0503). Fixed by reading the input into a local first.
- **First test failure, in the test:** `jump_buffer_and_coyote` was meant to press
  JUMP about 4 ticks before landing, but its loop (`while s.y > 0.02 || s.vy > 0.0`)
  could run until the landing itself, because a falling body moves about 3.5 cm per
  tick. The simulator was right; the loop was changed to stop at 0.15 m and to assert
  that the press happens in the air.
- **API:** `Course::parse_with(text, ron::from_str)` failed to compile with
  "implementation of `FnOnce` is not general enough". The parser's lifetime had to be
  tied to the text's:
  `parse_with<'a, E>(text: &'a str, parse: impl FnOnce(&'a str) -> …)`. An unused
  `from_ron` stub was removed in the same pass.
- **Autopilot**, to make golden tapes, in seven versions (Chapter 6). Each line gives
  the result on the gaps and training courses:

  | Version | Gaps | Training |
  |---|---|---|
  | 1: 180-tick time look-ahead | 1229 ticks, 13 presses | 1556 ticks, 13 presses, needless slides |
  | 2: act at the last moment | 1219 ticks, 16 presses | timed out at 72,000 ticks |
  | 3: 9 m distance look-ahead | 1200 ticks, 14 presses | 1416 ticks, 11 presses |
  | 4: any state at the goal counts | slides at x = 7.854 and 34.8 | 1416 ticks |
  | 5: goal counts only on the ground | slide at x = 6.221 | slide at tick 217 |
  | 6: 12 settle ticks after the goal | slide at x = 5.579 | slide at tick 206 |
  | 7: a press must gain 0.5 m | 1191 ticks, 13 presses | 1406 ticks, 9 presses |

  Versions 4–6 were each defeated by the phase of the last tick at a sharp boundary.
  Instrumenting the rollouts showed it: a goal at 16.796 m fell just before the point
  (16.8 m) where a falling body hits the far wall, and a goal at 15.1625 m just before
  the edge's last support point (15.2 m). The minimum gain removes the dependence on
  where a tick happens to land. The look-ahead costs about 257 extra steps per tick of
  the run (361 k for the 1,406-tick training run).
- **Golden files** written for three courses: flat (4.492 s), gaps (9.925 s), training
  (11.717 s, 9 presses, hash `5148a49ce1c74eb3`).
- **Benchmark:** 50.3 M steps/s, then 61.4 M steps/s on one core of an M-series Mac,
  release build. The first run printed a check value of zero because it XORed an
  even number of identical hashes; it now sums them. Chapter 6 quotes a later run of
  the same build (60.7 M steps/s), and the review after Step 2 measured 50.9 M: runs of
  30 to 60 ms vary that much.
- **Determinism lint:** `clippy.toml` bans `f32::sin`, `cos`, `tan`, `atan2`, `powf`,
  `exp`, `ln`, `hypot` and `mul_add`. Verified by adding a temporary `x.sin()`: Clippy
  reports "use of a disallowed method `f32::sin` … use libm::sinf (determinism)".
- Toolchain pinned to **Rust 1.100** at the owner's request. `README.md` and `CLAUDE.md`
  written.

## 2026-11-22 · Step 2: the Bevy shell

- Bevy 0.20.1 and leafwing-input-manager 0.22 (keyboard only) added to the workspace.
  `default-members` keeps plain `cargo build` free of Bevy. Profiles: our code at
  `opt-level = 1`, dependencies at 3.
- Bevy was **prebuilt in the background** from a stub `main` while the game's code was
  written, so compile time overlapped with writing.
- One compile error: `Action::variants()` doesn't exist in leafwing 0.22; replaced by
  an explicit `BUTTONS` list.
- leafwing 0.22 has its own mechanism for fixed updates (it swaps action states around
  `RunFixedMainLoop`). The project still samples held masks once per frame, so the
  simulator alone derives presses; a tap shorter than a frame is lost, an accepted
  limit (Chapter 7).
- **Wiring tests** pass on the first run: golden tapes replayed through `RunPlugin` at
  120, 60 and about 37 frames per second give the referee's hashes, and the live path
  (`HeldInput` set before each frame) records tapes identical to the golden ones. The
  first update of an app runs no tick.
- **Screenshots** of the real window, taken with `--tape … --screenshot … --shot-tick`,
  were checked by eye and found three problems: the default font has no `█ · ≈ ← →`
  (shown as boxes), the default text shadow made the HUD look doubled, and the
  sliding figure lay behind its hitbox because it pivoted at the feet. Fixed with an
  ASCII HUD on dark panels and a forward shift of the pose while sliding. The banner was
  moved to the middle of the screen so it can't overlap the stats.
- A screenshot requested at tick 690 is taken at tick 691: the capture system checks
  the tick in `Update`, after the frame's fixed steps.
- The real window replays the training tape to the golden hash `5148a49ce1c74eb3`, and
  the tape it records verifies in `cc-cli run`.
- Clippy flagged `f32::exp` in the camera smoothing. The lint protects the referee, not
  the view, so `cc-game` allows it at crate level, with a comment saying why.
- The HUD's "a jump now carries ~x m" is shown only when a jump is possible.

## 2026-11-22 · The book

- Started this book with the tooling of *Bevy Beyond Games* adapted to a single book:
  `tools/build_book.py`, the pandoc filter and the Typst template.
- `#[rustfmt::skip]` on the primitives table: rustfmt had spread each row over seven
  lines (270 lines in all).
- `cc-cli table --markdown` and `cc-cli params` added; Appendices C and D are generated
  from the code by `build_book.py generate`.
- `tools/anchor.py` inserts `ANCHOR` pairs, so chapters include code verbatim. An
  `ANCHOR_END` placed after a closing brace inside a match arm gets glued onto that
  line by rustfmt; such anchors mark the arm's body instead.
- Part II (Chapters 3–6) and Part III (Chapters 7–9) were written in parallel, each
  writer adding anchors only in the files its chapters own.
- `rustfmt.toml` with `max_width = 88`, so code lines fit a printed page; the whole
  workspace was reformatted, and tests, Clippy and the golden hashes were unchanged.
- Noticed while writing, not yet fixed: course files silently ignore unknown fields
  (`Ground(..., height: 2.0)` parses); `cc-cli bench` timings are noisy because a run
  lasts only 30–60 ms (a dev build once measured faster than release).

## 2026-11-23 · Review of Steps 0–2

A full review of the code, the plan and the book before Step 3. Three bugs fixed, none
of which changes a run on the existing courses (the golden hashes are unchanged):

- **A course could crash the referee.** `params: (stumble_ticks: 0)` underflowed the
  stumble counter: a panic in a debug build, a stumble of 65 535 ticks in a release
  build. The countdown now saturates like the slide's, and `Course::validate` checks
  the parameters (`Params::check`), checks that the spawn, finish and kill plane are
  finite, and checks that `kill_y` is below the spawn. Before, a NaN `finish_x` passed
  validation and made the run unfinishable.
- **`cc-game` could hang.** With `--screenshot` and a `--shot-tick` later than the end
  of the run, the shot was never due and `--exit-on-end` was skipped because a shot was
  pending. Now the end of the run also makes the shot due. Checked in the real window:
  the flat tape with `--shot-tick 99999` takes its shot at tick 539 and exits.
- **A restart could wait one frame.** `read_keys` and `restart_run` were both in
  `PreUpdate` with no order between them. `restart_run` is now in the set
  `ApplyRestart`, and the keyboard runs before it.
- **Five implemented cells had no test**, though `Implemented` is defined as "a test
  covers it": Jump × Wall, Jump × LowBeam, Slide × Gap, Slide × Wall and Brace × Wall.
  `crates/cc-sim/tests/cells.rs` now has one test per implemented cell (14), linked to
  the table by a list of function pointers that is checked against the table both ways.
  Changing the coyote check by one tick, or turning off the head bump, makes a cell test
  fail; so does marking a tested cell `Planned`. `wall_blocks_and_low_wall_is_jumpable`,
  which never jumped, was renamed `a_wall_blocks_a_runner`.
- **The jump buffer counts the press tick.** With `jump_buffer_ticks = 8`, a press
  seven ticks before the first tick on the ground jumps and a press eight ticks before
  doesn't. The behavior is unchanged; the doc comment of `jump_buffer_ticks` and
  Chapter 4 now say it exactly.
- **A test's mistake:** the first version of the beam test slid from x = 17 under a
  2 m beam at x = 20 and expected no crawl. A slide covers about 3.9 m, so it ended
  under the beam and crawled, as it should. The slide now starts at x = 19.
- **Two columns for Step 3.** Step 3 builds trampolines and cannonballs, but the table
  had no column for either. `ObstacleKind` gained `Trampoline` and `Cannonball`, and
  the table grew from 49 to 63 cells: 14 implemented, 21 planned, 28 not applicable.
  "S slides under cannonballs" is from the article. The trampoline rules (restitution,
  a jump on contact adds `jump_speed`, a brace kills the bounce) and "a hit is a
  stumble" are this project's decisions, to be confirmed while building Step 3.
- **The book checked against the code**, chapter by chapter. Fixed: claims that had
  drifted (courses read "through Bevy's asset system", "the 17 unit tests" of `sim.rs`,
  which has 8, `0.1 + 0.2` hashing unlike `0.3`, which is false for `f32`), one copied
  output that didn't match a real run, stale parse-error positions, inconsistent
  counts of screenshot problems, and mixed tape and trace ticks, now explained once in
  Chapter 5. The glossary gained four terms and is sorted. Included code and prose
  were brought within 88 columns, except the primitives table's rows, which stay one
  per line and wrap in the PDF.
- **`cc-cli run` reads golden files**, like `cc-game --tape`: the book's example of a
  golden tape rejected on another course had no command that produced it. Tapes
  written by `--out` and `--record` now end with a newline, like golden files.
- PLAN.md's contract and Step 0 now describe what was built, with a note on the first
  draft.

## 2026-11-23 · Idiomatic Rust

A refactoring pass with no change in behavior: the golden files regenerate byte for
byte, and the output of `cc-cli params`, `table` and `run --trace` is identical.

- **Flag types use the standard operators.** `Input` and `Events` implement `BitOr`
  and `BitOrAssign`, so code writes `Input::RIGHT | Input::JUMP` and
  `all |= s.events` instead of reaching into the bits. `Input::with` stays for `const`
  items, where trait operators can't be used. `Events::is_empty` replaces
  `events.0 != 0`, and their `Debug` output no longer allocates.
- **Errors convert with `From`.** `CourseError` implements `From<BadParam>`, so
  `validate` calls `self.params.check()?`.
- **Iterators instead of counters.** `replay` walks the tape with `Peekable::next_if`,
  `Tape::presses` zips each input with the one before it, and `Tape::record` matches on
  `last_mut` instead of calling `expect` on a state it had just checked.
- **One helper, not three copies.** `cc_sim::seconds` converts ticks for display in
  the CLI, the HUD and the capture plugin, and `InputSource::input_at` chooses the
  input for both the step and the debug view.
- **The game shell:** `EventLog` is a `VecDeque` (it dropped its oldest entry with
  `Vec::remove(0)`), `BUTTONS` pairs each action with its button instead of a list
  plus a lookup that returned `Option`, `spawn_box` takes an `Aabb` instead of
  needing `#[allow(clippy::too_many_arguments)]`, and `cc-cli params` builds its rows
  with a macro that takes each field's name from its identifier.

## 2026-11-23 · Step 3: obstacles

All 21 planned cells of the primitives table built and tested: 35 implemented, 0
planned, 28 not applicable. Chapters 10–12 tell the story; the record:

- **Structure first.** Five pieces (`WarpedWall`, `Bars`, `Rope`, `Trampoline`,
  `Cannon`), each validated by `Piece::check`; typed solids (`Surface`: firm, warped,
  bed); ledges, holds and cannons computed once in `Track::new`; eleven `Params`
  fields; three modes (`WallRun`, `Hanging`, `Ledge`) whose data lives in the
  variants; a per-hand `grab_buffer` in `SimState`. `SimState` grew from 32 to 48
  bytes, `Mode` from 4 to 16. `libm` added to `cc-sim` for `sinf`, `cosf`, `atan2f`.
- **`step` split** into a free path (`fly`, Step 1's five phases moved verbatim) and an
  attached path (`hang`, `climb`), followed by grabs, hits, the kill plane and the
  finish.
- **Old runs unchanged, proved by traces.** The previous commit was built in a
  temporary worktree, and the three golden tapes were traced on every tick with the old
  and the new binary (the new run with each tape's fingerprint patched): 541, 1,193 and
  1,408 lines, no difference. Only then were the golden files rewritten: new
  fingerprints (the `Params` fields) and new final hashes (`grab_buffer`), with the same
  `changes` lists. The autopilot, extended below, still makes the same decisions on
  those courses.
- **Warped wall:** rise $((k v_x)^2 + v_y^2)/2g$ with $k = 0.8$; 1.622 m measured at
  7 m/s against 1.598 m by the formula. A minimum speed of 3 m/s, so a body falling down
  the face while holding RIGHT isn't turned upward a little every tick. The HUD shows
  the speed a lip needs; its first wording ("lip needs out of reach running, 5.5 m/s
  with a jump") was read on a screenshot and rewritten.
- **Ledges:** one rule for walls, gap edges and warped walls (facing and touching the
  face, corner above the shoulder and within `arm_reach`, room to pull up). "Above the
  shoulder" keeps the training course's 0.7 m wall a jump.
- **Swing tuning,** measured by a probe (amplitude every 2 s over 14 s, farthest
  release): pump 2.5 with linear damping 0.1 hit the 80° stop in 8 s and threw a rope
  rider 13 m; pump 1.6 with damping 0.3 took 14 s to reach 0.9 rad. An energy balance
  showed that linear damping can't both cap a swing and let it build quickly; quadratic
  drag can, with a cap $\sqrt{3a/(4cg)}$ independent of length. Shipped: pump 2.0,
  drag 0.2 (0.87 rad by the formula, about 1.0 measured).
- **Reach from a swing.** The free hand reaches the next bar when $d \le 2r\sin\theta$,
  a consequence of "reach from the shoulder" that nobody coded; the probe found the
  first reach at 0.414 rad for $d = 0.8$, and the monkey-bar test checks the formula on
  573 ticks.
- **Grab and release placement, three versions.** Keeping the shoulder fixed on a grab
  turned a body that caught a bar beside its shoulder nearly horizontal (−1.51 rad, feet
  moved 2.2 m in a tick). Measuring the angle to the feet fixed that and exposed the
  release, which stood the body up on its feet and moved the shoulder 1.2 m forward at
  the top of a swing. Both now keep the center of mass continuous (0.9 m above the
  feet upright, `overhead_reach − swing_length`). Both bugs were found by the lache
  test.
- **A grip holds at most a swing to `max_swing_angle`**: added when the bars course
  showed that a catch at 7 m/s made a swing big enough to skip the second lache bar.
- **Test bugs, not referee bugs:** `run_until` checks before stepping (two tests ended
  at once); its `done` became `FnMut`; two rope tests needed more than its 10-second
  limit; a release test compared a release with D held against a pump without; the
  lache test let releases fly off the start of the ground, and classified them by the
  angular speed before the tick.
- **Autopilot:** `base_input` takes the track and holds on, takes holds ahead, switches
  hands on monkey bars and catches a lip at the top of a wall run; it doesn't brace
  above a bed. Decisions are a `Choice` enum (JUMP, DOWN, a grab, let go). A rollout
  fails on a hit too, and catching a hold ahead counts as success, so a lache is two
  one-decision steps.
- **The last-moment bug.** The autopilot waits while a decision still works one tick
  later, judged from the state after one base step; when that step was the hit, the
  rollout from the already-hit state looked fine and the autopilot waited through it.
  Found on the cannons course by printing every candidate; fixed by refusing to wait
  when the waited-for tick is `BLOCKED` or `HIT`. Same decisions on the old courses.
- **Courses** (each with a golden tape): `warped` (12.725 s), `bars` (12.850 s, six
  versions: landing too far, look-ahead spanning two obstacles, a jump that skipped the
  lache, bars out of reach, a swing that skipped the second bar, final), `rope`
  (8.633 s), `bounce` (6.633 s), `cannons` (11.000 s, four versions; a ball every
  1.25 s meant 24 hits, two balls per look-ahead).
- **Cannonballs** are a formula of the tick and the seed: SplitMix64 as a counter-based
  generator gives ball $k$'s firing tick directly; a hit counts on the first tick of
  contact, judged against the previous tick recomputed. No state.
- **The view.** Screenshots showed the 4.3 m warped wall floating 1.3 m above the pit
  (walls were drawn 3 m deep) and hiding the runner against its face (the camera leads
  the runner, so it sees the wall's near face at an angle). Walls are now drawn down to
  the pit floor and only 0.2 m toward the camera. The bars, seen almost end-on, got
  thicker and orange.
- **Black screenshots.** Many unattended screenshots came out entirely black (a
  15,057-byte PNG), in no pattern: the same command failed several times in a row and
  then succeeded, with no change to the code. The previous commit, built in a worktree
  to check, rendered its one test shot correctly. Retrying works; the cause (perhaps
  the new window not being presented while another app's window covers it) was not
  confirmed, and an always-on-top window for `--screenshot` was drafted and dropped
  rather than shipped unverified.
- **Numbers:** 36 cell tests (35 cells and the completeness check), 20 unit tests in
  `cc-sim`, eight golden courses replayed through Bevy at three frame rates;
  `cc-cli bench training` 58.6 M steps/s, `bench bars` 58.0 M steps/s.

## 2026-11-28 · Step 4: runs, ghosts and sharing

Phases, the ghost, share links, best runs and the browser build. Chapter 13 tells the
story; the record:

- **The referee changed by one function.** `Tape::check` (and `Input::ALL`) for tapes
  from outside; the golden test checks every golden tape with it. `Course::params` is
  no longer written when it is `Params::EARTH` (`skip_serializing_if`): reading, the
  fingerprint and every golden file are unchanged.
- **Measured before choosing a format.** `cc-cli link make` on the eight golden runs:
  RON 44–277 bytes, binary 11–65, deflated binary 13–70 (it saved 3–6 bytes on three
  tapes and cost 2–5 on five). Tapes are not compressed; the plan's zstd was dropped.
  A course in a link was 467 characters for the one-piece `flat`, almost all of it the
  31 `Params` fields; after `skip_serializing_if`, 120, and 224 for `training`.
- **New crate `cc-share`:** binary tape (format byte, fingerprint, varint pairs),
  base64url, deflated RON courses without their names (no free text in shared
  content), `Link::parse` with names that are never paths and a 64 KiB inflate limit.
  Tests: varints at every width, damaged bytes (every prefix, every single-byte change)
  never panic, links round-trip, and every golden run survives a link, named and
  inline.
- **`cc-cli link make` and `link check`;** a tampered link is rejected as "unknown
  button", a tape under another course's name as a fingerprint mismatch.
- **Golden replays on WebAssembly:** `tests/golden_wasm.rs`, the eight golden files
  compiled in, run under node by `wasm-bindgen-test-runner`. Passed on the first run.
- **Phases** on Bevy states (`Menu`, `Countdown`, `Running`, `Ended`). `RestartRun` and
  `ApplyRestart` removed: a restart is entering `Countdown`, and `StateTransition`
  (after `PreUpdate`, before the fixed loop) gives the guarantee the set gave.
- **Ghost:** `GhostRun` replays its tape once when made (check and time), then steps
  to the run's tick in `FixedUpdate`. Tests: lockstep with the run, bit for bit, at 60
  and about 37 frames per second; a restart rewinds both. Rule: the ghost is the
  fastest finished run known for the course.
- **Store:** best runs as link text, keyed by course fingerprint, in
  `~/.conquer-course/` or `localStorage`; replayed before they are believed.
- **Bevy error B0001 at start-up,** not caught by the headless tests: the camera's
  query had `Without<Figure>`, the runner's `With<PlayerView>`, and Bevy can't know
  every `PlayerView` is a `Figure`. Found from the backtrace; the camera also excludes
  `PlayerView` now.
- **Screenshots found:** a blank first menu shot (the menu never ticks; `--shot-wait`
  added), the ghost's solid shadow (`NotShadowCaster`), the banner on the edge of the
  stats panel and an empty first line in the results panel.
- **Browser build:** compiled for `wasm32-unknown-unknown` with no change to any
  crate. Release `.wasm` 136 MB (65 MB of `name` section, 54 MB of code); with
  `strip = true` 64 MB, but `wasm-bindgen` then lacked `target_features`; final: the
  `web` profile (opt-level `s`, thin LTO), `wasm-bindgen --remove-name-section`,
  `wasm-opt -Os`: 50 MB, 12.5 MB gzipped. About two minutes to build on an M4 Pro.
- **Checked in headless Chrome** over the DevTools protocol from a node script: the
  menu, a run on `flat` finished by holding → (4.49 s), the address bar becoming
  `?course=flat&tape=AVZPhpBlfuUNAAI`, the best time back from `localStorage` after a
  reload. The browser's run, checked natively, ended with hash `9006ce3c613b91f3`, the
  golden one.
- **Numbers:** 21 unit tests in `cc-sim`, 5 in `cc-share` and 1 golden-link test, 5
  game tests (golden at three frame rates, the live path, ghost lockstep, restart,
  built-in courses), the golden replays on wasm32.

## 2026-11-28 · Step 5: the solver

A search over decision points, timing windows, and the solver in the game. Chapters 14
and 15 tell the story; the record:

- **New crate `cc-solve`** (on `cc-sim`, and `libm` for one cosine). The autopilot's
  base input and choices moved into `cc_solve::policy`, shared by both. A plan is a list
  of `(tick, choice)`; `run_plan` plays it. A node expands into every useful choice on
  each tick of a 24-tick window of base policy, plus the pass.
- **First measurements.** Flat's route had four pointless jumps: ties now go to fewer
  presses (in the duplicate check and the open list). The bounce course gave 7.783 s
  against the autopilot's 6.633 s: on a bed a jump and a brace must be pressed in the
  air. With those fixed, plain A* ran out of nodes on warped, bars, rope and cannons
  (warped stuck at 29.80 m, the foot of the wall).
- **Weighted A\*** measured at w = 1, 1.5, 2, 3: no weight solved every course well
  (w = 3 solved warped, 1.6 to 2.4 s slow elsewhere).
- **The slack argument.** A* expands every node below the best route's cost; the
  bound misses the 385 ticks of climbing on warped, and slides on the 30 m runway make
  every way of wasting less than that a node. Slides are now offered only with a low
  solid within 6 m or a cannonball within 14 m. Plain A* then solves all eight courses:
  133 to 526,477 expansions, 0.000 to 2.55 s (release, one core).
- **The heuristic's premise, tested.** The search reports its largest one-tick move.
  On feet: 1.01 m at a grab on bars (the feet jump; the center of mass doesn't). On the
  center of mass (`SimState::center_of_mass`, new in `cc-sim`, read-only): 0.0593 m
  against 0.0583 m, a millimeter at the grab. A 5% speed margin fixed it and made A*
  much worse (flat 545 to 6,523 expansions; cannons out of nodes); a distance of 1 cm
  per hold, subtracted once, fixed it without cost. The bound is 7 m/s on seven
  courses and 11.46 m/s on rope (fastest step there: 7.16 m/s).
- **Routes.** A* matches the autopilot on flat, gaps, training, bounce and cannons (on
  training and gaps with the golden hashes) and beats it on warped (11.925 s against
  12.725), rope (7.350 against 8.633) and bars (9.708 against 12.850). Greedy: 23 to 240
  expansions, routes up to 7.8 s slower. Weighted A* (w = 1.5): within a tick of A* on
  seven courses, 3% slower on bars.
- **Timing windows, three definitions.** Later presses pinned: every bars window one
  tick. Free re-plan: every window as wide as the probe. Scripted re-plan (the same keys
  in order) with a pace limit (0.25 s; cannons' windows were all full without it) and a
  probe budget of 100,000 nodes (4,000 made warped's first jump 1 tick wide instead of
  91; 1,000,000 changes nothing). Narrowest windows: 16 ms (warped) to 491 ms
  (cannons).
- **A shortcut found:** on warped the route lets go when the feet reach the top of the
  pull-up and lands at once, 22 ticks sooner than holding on. Left as is; a decision for
  the primitives table.
- **A test was wrong:** a 3 m wall expected to stop the solver was climbed (jump, ledge
  grab); the wall in the test is 8 m.
- **The game:** `SolverPlugin` solves the active course with A* on the async compute
  pool natively (yielding every 10,000 nodes so a change of course cancels it) and 2,000
  nodes per frame in a browser; the HUD and the menu show the verdict; the route is the
  ideal ghost until you have a run of your own; the drum lane draws each window as a
  note and grades presses from the run's tape. Checked in headless Chrome: same verdict
  as native.
- **Numbers:** 6 solver tests (routes and the bound on all eight courses, A* against
  the others, slicing, windows, no route), 1 game test of the sliced solver.

## 2026-11-28 · Step 6: the World Editor

The editor, "make it easier" and "suggest fixes". Chapters 16 and 17 tell the story;
the record:

- **`cc_solve::tune`:** `nudge`, `anchor`, `extent`, `Change`; a resumable `Evaluation`
  (weighted A*, then windows measured 30 ticks each way); `MakeEasier` (hill climbing
  over 10 cm / 5 cm moves of the pieces within 6 m of the hardest press); `SuggestFixes`
  (seeded simulated annealing over the pieces 4 m behind to 8 m ahead of the stuck
  point, then a polish). `cc-cli easier` and `cc-cli fix`.
- **A broken course that wasn't:** gaps of 6.6 to 8.5 m were crossed by catching the far
  edge. A wall is cleared at 3.2 m and not at 3.4 m; `broken.course.ron` has one of
  3.6 m.
- **Annealing's raw fixes** (8.8 s) carried noise (0.80 m of change for a 0.35 m fix).
  A polish on every clearable candidate made the fixer take 143 to 192 s; polishing the
  six smallest at the end, resumably, 11 to 14 s. Duplicate fixes differed in a float's
  last bit; fixes are compared rounded to millimeters. Three seeds give fixes that close
  the same 0.35 m between the ground and the wall.
- **Make it easier:** warped's hardest press 16 ms to 216 ms (the second wall 20 cm
  earlier and 10 cm higher), 29 s; a 3.2 m wall 166 to 208 ms; bounce: no single move
  helps. The test's first wall (2.6 m) was already as easy as lowering makes it.
- **The editor:** `Phase::Edit` (F2, `--edit`, `&edit`); a `PieceView` root per piece;
  `MeshPickingPlugin` and four observers per piece; drags converted by a ray-plane
  intersection, snapped to 10 cm, committed at the end; `Edit` diffs and `History`
  (field edits merged); every edit validated and applied through `Switch::to`; the live
  verdict with `SolverSettings::EDIT` (weighted A*, 300,000 nodes); `Work<T>` for the
  helpers; previews as teal outlines and routes.
- **bevy_egui 0.43** (egui 0.36) without clipboard and URL features. `SidePanel` no
  longer exists; the panel is an anchored `egui::Window`, which also blocks picking
  beneath it.
- **Black screenshots again:** after the machine's input had been idle for 23 minutes,
  every native screenshot was the 15,057-byte black PNG, the plain menu included, while
  the display reported itself awake. Probably an idle session's windows not being
  presented; not confirmed. The editor's screenshots were taken in headless Chrome.
- **Numbers:** 4 tuning tests (nudge, make it easier, fixes local and clearable, same
  seed same fixes), 2 history tests.

## 2026-11-28 · Step 7: the Dojo and the Labs

Six lessons, computed by the referee. Chapters 18 and 19 tell the story; the record:

- **New crate `cc-lab`** (on `cc-sim` and `cc-solve`): `dojo` (jump, swing, energy) and
  `labs` (comparison of strategies, timing map, determinism). `cc-cli lab <lesson>`.
  The game's `Phase::Lab` (F3, `--lab`, `&lab=`): an egui window with tabs and
  egui_plot 0.37 plots. `cc-solve` gained `Search::explored`.
- **Jump:** the lab's copy of the integration rule at 120 Hz is the referee's flight bit
  for bit. Apex error halves with the step (-69.3, -34.7, -17.4, -8.7 mm); the range
  error does not (-43.9 mm at both 60 and 120 Hz for 7 m/s: both land at 0.85 s). The
  test's first version asserted a monotone range error and passed only by rounding.
- **Swing:** referee 4.267 s against exact 4.262 s at 8.6°; 4.600 against 4.798 at 77°,
  shorter because drag shrinks the swing. Exact period by the AGM.
- **Energy:** each bounce keeps 0.64 (0.8²); the integrator loses 0.8% of a 3 m fall's
  energy.
- **Search Lab:** greedy 112 expansions (17.717 s), weighted A* 465, A* 7,787 (9.925 s)
  on gaps; the explored states show greedy's staircase. Two trap courses measured and
  not kept (greedy 45 expansions on the first; 130,828 on the second, A* 145,580).
- **A hang:** `Comparison::run` returned `None` through `pending.pop()?` once done, so
  the wrapper looped forever; found by the first test run.
- **Timing map:** a rectangle on gaps (independent windows), a slanted shape on rope.
  egui_plot's heatmap replaced by painted cells after the first screenshot.
- **Determinism:** a jump a tick early, held a tick longer, or on open ground reconverges
  to the same final hash; RIGHT let go for one tick at tick 200 leaves the run 1.2 mm
  behind, so it lands at the drop on tick 1161, after the tape's brace ends at 1160, and
  finishes 85 ticks late. The first test expected every flip to change the hash.
- **Not blocking frames:** the comparison and the map were first one slice each; both
  are now resumable (node budget; a row per call).
- **Screenshots:** native again once the session was active; one more intermittent black
  shot (the swing), fine on retry.
- **Numbers:** 6 lesson tests.

## 2026-11-28 · Step 8: characters and animation

A rigged runner posed from the referee's state. Chapter 20 tells the story; the record:

- **Source of the character:** neither an asset pack nor motion capture, but a program.
  New crate `cc-rig` (on `cc-sim`, glam, libm, serde_json; no Bevy): a 16-joint skeleton
  built from `Params` (shoulders at 1.4 m, grips 1.0 m below them), 11 keyframed clips,
  a body of 21 solids each bound to one joint, written as `assets/characters/runner.glb`
  (277,404 bytes: 3,852 vertices, 6,468 triangles, 9,440 bytes of animation).
  `cc-cli rig` checks the committed file, `rig --write` rewrites it; a test compares
  the bytes like a golden file. Blender 4 imports it (16 bones, 11 actions, 4
  materials).
- **Long arms:** a reach of 1.0 m from the shoulder puts the hands at knee height
  (a person of 1.7 m reaches about 0.75 m). Kept: the skeleton shows the referee's
  reach instead of hiding it; a test reads the reach back from the file.
- **Determinism of a file:** quaternions and circle points from `libm`, JSON from serde
  structs (not `json!` maps, whose order depends on a feature cargo may unify in), no
  time stamps. The determinism lint applies to `cc-rig` with no `allow`.
- **Fit tests failed three times on the first run:** the Hang clip's arched back put
  the grips 21 cm off the referee's line; the slide's 1 m arms went 23 cm into the
  floor; the run cycle sank a foot 3.8 cm between keys. Fixed by a straight back while
  hanging, a forward and a planted arm in the slide, a mid-stance key in the run. One
  tuning step went the wrong way (-128° instead of -142°) and the probe showed it.
- **Clips from state:** `cc_rig::drive` maps a state to at most two clips with phases
  (the run from the distance run, 2.6 m per cycle; the jump from vy; slide and stumble
  from their ticks; the pull-up from the height climbed), the hanging tilt, and hand
  targets. Free hands reach only when `hold_in_reach`/`ledge_in_reach` say a grab
  would succeed: the pose prompts the key.
- **Two-bone IK** by the law of cosines, clamped to the bones (never stretches); pole
  30 cm behind the clip's elbow. Three unit tests.
- **The game:** `CharacterPlugin` embeds the file (`EmbeddedAssetRegistry`), loads the
  scene (`WorldAssetRoot`, Bevy 0.20's name for `SceneRoot`) and the clips into one
  `AnimationGraph`, starts every clip paused and seeks it each frame; weights
  cross-fade in about 1/15 s; `reach_hands` runs after `AnimationSystems` and before
  `TransformSystems::Propagate`, with `TransformHelper` in a `ParamSet`. The capsule
  figure and `pose_figures` left `view.rs` (Chapter 8 keeps them as listings).
- **A rebuild of all of Bevy:** glam's default features (`all-types`) are more than
  Bevy enables, and cargo unified them into Bevy's glam. `default-features = false`
  with `std` only: the next build compiled two crates in 10 s.
- **End to end over the golden runs:** every hand on its hold within 1 mm on 373
  hanging ticks of bars and 166 of rope, and at both ledge grabs of warped. Found a rope
  hand placed 15 cm above the holding one, 1.15 m from its shoulder; with the old line
  back, the test fails with "rope tick 412: Left 0.15000035 m off".
- **Script options:** `--zoom` (the follow camera closer) and `--no-ui` (no HUD, drum
  lane or screens), for close-ups; a ghost tape shifted 3 s keeps the ghost out of
  frame. Debug gizmos, drawn at z = 0.9 in front of the lane, look offset from the
  figure at close zoom (perspective), not a bug.
- **Screenshots:** three of about thirty native ones came out black (15,057 bytes) and
  were retaken. The browser build runs the character (headless Chrome, no console
  errors); module 55.5 MB, 14.5 MB with gzip.
- **Clippy:** two `too_many_arguments` allows replaced by a split observer and a
  `SystemParam` (`Referee`).
- **Numbers:** 16 tests in `cc-rig` (3 IK, 13 integration).

## 2026-11-28 · Step 9: the server

A server that replays every ranked run, and the game as its client. Chapter 21 tells
the story; the record:

- **The built-in courses moved** from `cc-game` to `cc-share` (`builtin.rs`): the
  server must compile in the same files and cannot link the game. `cc-game` re-exports
  them; its tests passed unchanged.
- **Messages in `cc_share::api`**, shared by both sides: runs and courses in their link
  encodings, 64-bit numbers as 16 hex digits (a browser would read the training
  course's fingerprint 14,462,520,036,437,671,733 as ...671,936).
- **New crate `cc-server`** (on `cc-sim`, `cc-share`; axum 0.8.9, tokio 1.54, rusqlite
  0.43 with bundled SQLite, tower_governor 0.8, tower-http 0.7, sha2, getrandom):
  `names` (64 adjectives × 64 animals × 90 numbers = 368,640 names), `policy`,
  `referee` (`judge_run` with the claim; `judge_course` with a proof), `db` (four tables,
  no address, no free text), `Service`, `http`; the binary has `serve`, `sweep` and
  `audit`.
- **Three changes from the plan.** rusqlite instead of sqlx: every write already runs on
  a blocking thread after a replay, SQLite takes one writer, and a plain `Db` opens in
  memory for tests. A course comes with a run that finishes it, replayed by the server,
  instead of a server-side search: a replay of the training run takes 21 µs (2,000 in
  0.042 s), A* on it 0.089 s and up to 2.55 s on the eight courses, and a search on
  request is a lever on the server's CPU. The game calls ehttp 0.7 directly instead of
  `bevy_http_client`, because its requests chain (a name, then the run).
- **Policy:** 30 ranked runs and 3 shared courses per player per day; 3 new players
  per address per day, counted in memory; 20 requests at once per address, then one
  every 250 ms; runs of at most 2 minutes; courses of at most 200 pieces; unlisted
  courses expire after 30 days, listed ones after 14, keepers (10 players) never; idle
  players after 30 days. Weekly (from Monday 00:00 UTC) and all-time boards from one
  table that keeps each player's best of each week.
- **Test failures, all in the tests:** a hash written from memory (`049e0f2e01b8a2b3`;
  the golden `332726385450833587` is `049e14e27c3256b3`); a limits test that forgot its
  clock had crossed midnight; a helper that replayed a tape for an unknown course to
  make its claim.
- **The real server** with curl, `sqlite3` and `cc-server audit` (`audited 1 runs and 0
  courses: 0 failed`).
- **The game's client** (`board.rs`): requests through ehttp into an inbox emptied once
  per frame; P publishes (asking for a name first, kept in the store as `cc-player`);
  B switches the board between all time and this week; the board's best is replayed
  before it races (`GhostOrigin::Board`); the editor's Share button sends the live
  verdict's route as the proof; the menu lists up to five community courses, each
  decoded, validated and checked against its id.
- **Two bugs found by the game's end-to-end test.** The run finished at 1,492 ticks
  instead of 1,406: the test waited for the first board by updating the app, and with
  one tick per update the runner stood still for 86 ticks. Then `415 Unsupported Media
  Type`: ehttp's `Request::post` sets `text/plain` and `with_header` appends a second
  content type; `Request::post_json` fixed it. Clippy then boxed the course in
  `BoardRequest::Share` (216 bytes against an empty variant).
- **The browser build** (module 55.5 to 55.7 MB) against `cc-server --web web/dist` in
  headless Chrome: a run published from the browser is stored with hash
  `9006ce3c613b91f3`, the golden flat hash; a course shared from the browser's editor was
  accepted with its 1,147-tick proof. The same session showed that nothing in the game
  could find a listed course; the community list in the menu was added after it.
- **Numbers:** `cc-server` 3 unit and 7 integration tests; `cc-share` one more unit test;
  `cc-game` 2 unit tests (the board's ghost, the community list) and 1 end-to-end test.

## 2026-11-28 · Step 10: the extras

The World Slicer, time of day, first person and films. Chapter 22 tells the story; the
record:

- **Time of day** (`sky.rs`): four presets of sun, sky and ambient light; noon is the
  old look (the sun at `(-4, 10, 6)`, 54.2° above the horizon, 56.3° from the lane);
  the light got a `Sun` marker. T, `--time-of-day`, `&time=`.
- **First person** (`view.rs`): the eyes from `SimState::shoulder` and the center of mass,
  interpolated between ticks; the camera 15 cm in front of the face; an 80° lens. C,
  `--camera first`, `&camera=first`. Bevy 0.20's run conditions have no `.and()` (their
  combinators are `and_then` and `and_eager`); two `run_if` calls.
- **Films** (`film.rs`, and a second app in `main.rs`): no window and no winit, a
  scheduler running frames back to back, `TimeUpdateStrategy::ManualDuration(1/fps)`,
  the camera drawing into an image, `Screenshot::image` every frame; the run starts
  after 30 warm-up frames and once the runner is rigged, and the film holds a second
  after the finish. It worked on the first run; the only change was to log nothing
  below warnings. Rope: 288 frames at 30 fps in 4.4 s (debug build). Bars: 415 frames,
  133 MB of PNG, a 772 KB MP4 of 13.83 s with ffmpeg. Two films of the training run:
  379 of 381 frames identical; two differ by one pixel each (channel differences 23 and
  6). Of 3,754 frames filmed, none black.
- **World Slicer** (`cc-slice`, `cc-cli slice`): Overpass JSON; meters from a flat
  projection with one `libm::cos`; edge crossings by sign change with `> 0`; a merged
  skyline; a course starting on the first roof; six scales judged by weighted A*
  (300,000 nodes). On the made-up block (test data in Overpass's format):
  `[(1, None), (2, Some(1147)), (3, Some(868)), (4, None), (6, Some(305)), (8,
  Some(242))]`, 0.19 s; 1:2 chosen.
- **A dead band in the rules,** found by 1:4's failure between two cleared scales: a
  probe of single steps cleared 0.85 m and 1.45 m and nothing from 0.90 m to 1.40 m.
  Above the jump's apex (0.899 m) and below the shoulder (1.4 m), neither a jump nor a
  ledge grab works. Not changed: a step-up move is a new cell of the primitives table,
  to be decided first.
- **No real map in the book:** the public Overpass server answered 502, "at capacity",
  and asked automated clients to run their own instance; a mirror gave no answer.
  The outputs use the made-up block; the repository keeps no map data.
- **Not built:** high and low paths, a roller coaster on a spline (both start in the
  primitives table and the course model), offline asset tools (nothing left to prepare
  after Step 8).
- **Clippy:** `rfind` instead of `filter(...).last()`; `as_chunks::<2>()` instead of
  `chunks_exact(2)`.
- **Numbers:** `cc-slice` 2 unit and 4 integration tests; `cc-game` 1 unit test (the shot
  list).

## 2026-11-28 · Checks at the end

- **`cc-cli golden` had failed since Step 6.** It listed the course files and expected
  a golden file for each; `broken.course.ron`, which no run can finish, has none, so the
  command stopped with "No such file or directory" after `bounce`. The golden test in
  `cc-sim`, which lists golden files instead, was unaffected, so nothing caught it.
  The command now reports `broken: no golden file` and goes on.
- **The whole workspace:** 128 tests pass (`cargo test --workspace`), the eight golden
  replays match their files (unchanged since Step 3), `cc-cli rig` confirms the
  committed character, and Clippy reports nothing.

## 2026-11-28 · Human arms, the swing, idiomatic Rust, and a revision of everything

- **Arms like a gibbon's.** Looking at the rigged runner, the owner found its arms too
  long. With `arm_reach = 1.0` m from shoulder to grip on a 1.7 m body, hands hanging
  straight came to 0.4 m above the feet, knee height; a real arm reaches about
  0.65–0.7 m to the middle of the hand (0.75 m to the fingertips). The skeleton is
  built from `Params` (rule 8), so the mesh could not be shortened alone: a hand drawn
  on a bar must be where the referee holds it. `arm_reach` is now 0.7 m: overhead reach
  2.1 m (was 2.4), about 3.0 m at the top of a jump (3.3), a warped wall's lip in reach
  at 3.7 m running and 4.6 m with a jump (4.0 and 4.9), monkey bars reachable when
  d ≤ 1.4·sin θ (2·sin θ). The `arm_reach` doc comment said "to fingertips"; the referee
  measures to the grip, and the comment now says so.
- **Measured in a separate worktree first.** With only the reach changed, the autopilot
  no longer finished bars, rope and warped, and A* found no route on rope (the farthest
  state at x = 29.3 m): the holds had been placed for a 2.4 m reach. Lowering every hold
  and wall top by the 0.3 m the arms lost puts a hanging body's feet back where they
  were: bars at 2.6 m and 2.3 m (2.9 and 2.6), the rope's top at 7.2 m (7.5), the warped
  wall 4.0 m (4.3) and the standing wall 1.9 m (2.2). The autopilot finished all eight
  courses again.
- **Seven tests were written for the old arms:** the plausible range of the overhead
  reach (now 2.0–2.3 m), five cell tests whose bars and walls stood at heights chosen
  for 1 m arms (lowered 0.3 m; the monkey bars spaced 0.6 m instead of 0.8 m, which
  needs about the same swing angle with the shorter arm: at 0.8 m the test reached only
  the fourth bar in its 10 s), and the "Tall" wall of the make-it-easier test (2.9 m,
  was 3.2 m).
- **Golden files and the character rewritten, deliberately.** A course's fingerprint
  hashes its `Params`, so every tape's course field changed and all eight golden files
  were regenerated (`golden --write`); `runner.glb` was regenerated too (277,424
  bytes). The close-ups of Chapter 20 were retaken (`--zoom 3`, a ghost shifted 3 s;
  two native shots came out black and were retaken), and an eight-panel montage
  rebuilt from them.
- **Every screenshot retaken,** so that no picture shows the old heights, the old arms
  or the placeholder figure: the native ones with `--screenshot` at ticks read from the
  referee's trace of each golden run (the moment each caption names), Chapter 22's
  montages from films (`--film`, 640 × 360 frames), and the browser and server pictures
  in headless Chrome driven over the DevTools protocol, against a fresh `cc-server
  --web`. Served by a plain file server, the browser build now shows "404 File not
  found" in its leaderboard panel (it asks its own origin for a board), so the browser
  pictures were taken from `cc-server`. A click on an egui button reached the lane
  instead, and selected the piece behind the panel, until the pointer hovered over the
  button for a few frames before the press.
- **A*'s bound broke on bars.** Revising Chapter 14, a probe found that plain A* on the
  bars course moved the center of mass 0.26 m in one tick, 0.20 m more than the bound
  allows: a grab hangs the center of mass `swing_length` from the bar, so a grab of a
  bar already passed, from close below it, pushes the body forward. With the 1 m arm it
  had already happened (18 steps, at most 8 cm), but the test only ran the weighted
  search, which never reaches those states. A second test now runs plain A* on bars,
  rope and warped, and `GRAB_SLACK` went from 1 cm per hold to 25 cm, then to 30 cm
  with the swing below (largest push 0.31 m, 0.25 m more than a tick at 7 m/s). Before
  the swing changed, the sound heuristic made A*'s bars route two ticks faster (9.692 s;
  it had returned 9.708 s). Rule 7 in `CLAUDE.md` now says what the tests check.
- **The swing, shortened with the arm.** With `swing_length` still 1.5 m, a hanging
  body's center of mass sat 0.6 m above its feet (0.9 m before), lower than a real
  body's (about 0.95 m). `swing_length` is now 1.2 m, so the center of mass is back at
  0.9 m, and `body_numbers_are_plausible` checks it (0.85–1.0 m), which would have
  caught the mismatch. A bar's swing is quicker (small swings: 2.20 s, was 2.46 s) and
  carries less: no release reached a bar 2.2 m away any more, so the `lache` test's
  bars are 1.9 m apart (49 releases catch the second, 134 fly backward). The golden
  runs after both changes: bars 13.425 s (12.850 before the revision), rope 8.617 s
  (8.633), warped 12.425 s (12.725), the other five unchanged. A* finishes bars in
  9.892 s and rope in 7.358 s; "make it easier" widens the bars course's hardest press
  from 16 to 41 ms and the rope's from 258 to 291 ms.
- **Idiomatic Rust, crate by crate,** with no change in behavior (the first pass, after
  Step 2, covered only Steps 0–2). Errors use the standard traits: `BadParam`
  implements `Display` and `Error`, `LinkError` converts from base64's error, `Refused`
  is an `Error`, `cc-game`'s `load_course` and `load_tape` return a `LoadError` instead
  of `String`, and the game's and the server's launch code return boxed errors instead
  of `map_err(|e| e.to_string())`. `Input` implements `BitXor` for the Labs' `flip`.
  Iterators replaced index loops and counters (`array_windows` in `Tape::check`,
  `next_multiple_of` and `repeat_n` in the glTF writer, `find_map` in the autopilot);
  repetition went (the center of mass computed in one place, the server's four copies
  of a limit check, five copies of the web build's query parsing); some allocations
  and clones went (course validation, one `SimState` clone per tick in A*'s expand,
  the editor's course per command). The strongest check: the golden files and the
  character regenerated from the refactored code are byte for byte those regenerated
  from the old code with the same change of reach.
- **Fixes found on the way.** The server's `in_transaction` left a transaction open if
  COMMIT failed (it now uses rusqlite's `Transaction`, which rolls back when dropped),
  and a shared course and its daily count were two separate writes (now one
  transaction, like a run). `golden --write` exited with a failure because `broken` has
  no golden file. `Tape::record`, called twice in one tick, could leave a repeated
  input that `check` refuses. Doc comments that disagreed with the code: `LinkError`'s
  variants, `cc-sim`'s dependencies ("nothing but `serde`"; `libm` too), the root
  `Cargo.toml` (addresses are not hashed: they are not stored), `restart_run` (also on
  entering `Edit`), the slide clip's far hand (no longer on the ground with the shorter
  arm), SplitMix64 (a counter, not the reference stream), the Labs' timing map label.
- **The book revised against the code**, chapter by chapter: every claim checked
  against the source, every output that the text presents as current re-run (traces,
  solver tables, timing windows, labs, links, the server's session, the slicer, the
  films), captions checked against their pictures, Bevy names against 0.20.1's source.
  Among the corrections: a finished run's hash changes once more if stepped again
  (events are cleared); the x test is swept, so no speed tunnels; only the apex error
  halves with the tick rate; Bevy 0.20 has `and_then`/`and_eager`, not `.and()`; the
  greedy search never jumps on gaps (it falls in and climbs out); the share link of the
  README and Chapters 13 and 21 was refused (its fingerprint predated the arm change).
- **Numbers:** 130 tests pass (`cargo test --workspace`; new: the plain-A* bound and
  `Tape::record` in one tick), Clippy reports nothing, the eight golden replays match
  natively and under wasm, `cc-cli rig` confirms the character.

## 2026-12-14 · Idiomatic Rust again, and a second revision

- **Standard traits over ad-hoc methods.** `Link` is written with `Display` and read
  with `FromStr` (`to_query` and `parse` went); the time of day, the camera, the
  Labs' tab, the editor's start and `LatLon` parse with `FromStr`, so clap reads
  `--time-of-day`, `--camera`, `--lab`, `--edit-run`, `--from` and `--to` itself and
  refuses a bad value before anything starts (one `UnknownName` error for the names).
  `cc-cli lab` takes a `ValueEnum`. The server's quota actions are an enum that is
  its own `ToSql`.
- **Types that say what they mean.** The solver's `Choice` is a closed enum with
  `button()`; `Input::GRABS` and `intersects` replace three spellings of "either hand";
  `NewBest` replaces an `Option<Option<u32>>`; the screenshot's `Shot` state replaces
  a flag and an option that could disagree; `direct` returns a `Framing`, not a
  triple; the glTF writer's accessor types are an enum that knows its width; the
  dojo's points are a struct; the Labs queue is a `VecDeque`. `Bone::ALL` and
  `Clip::ALL` are checked against `index()` at compile time.
- **Fixes found on the way.** `cannon::balls` overflowed for a ball that never
  expires; `wall_run_speed_needed` ignored its minimum speed; `Input`'s `Debug`
  dropped unknown bits; the slicer turned a slice with no roof into "no start" and
  read `building:levels` as meters, and now validates the course it builds; the
  server stores tapes cut at the finish (what a replay reads) and breaks ties in the
  boards and the sweep by id; a film of a replay that never finishes stops at the
  tape's end; the Labs reopened on the last tab instead of the one asked for and kept
  a search of the previous course; in the editor a field edit right after a drag was
  merged into the drag's undo; a name in a link no longer reads a local file.
- **Replays that never end.** A tape that neither finishes nor falls kept the game
  running forever, so `--exit-on-end` and a screenshot due at the end never came. A
  replay in the game now ends at `MAX_REPLAY_TICKS`, `TimedOut`, with the summary
  `cc-cli run` gives; the ghost stops where its own replay stopped, the results say
  "Out of time", and films no longer need an end tick of their own. A headless test
  replays ten minutes of standing still on `flat`.
- **Undo of the panel's numbers.** Field edits of one piece merged into one undo for
  as long as nothing else was edited, so two separate drags of the same number were
  one undo; and the spawn and finish fields were not merged at all, one undo per frame
  of a drag. Each field now reports whether it is still dragged or typed into
  (`FieldUse`, combined with `|`), the panel seals the history when none is, and
  `push_field` merges edits of the frame as it does those of a piece. Two tests drive
  a bare egui context to check what a dragged and a typed number report.
- **A run and the sweep.** A run is replayed outside the database lock, and the
  hourly sweep could remove its shared course in that time; the run was then recorded,
  and ranked, on a course that no longer existed. `submit_run` is now `replay_run` and
  `record_run`, and `record` checks in its transaction that a shared course is still
  there before it counts and keeps the run (`Db::has_course`); otherwise the run is
  refused as on an unknown course. A test runs the sweep between the two halves. Such a
  run already stored shows in `cc-server audit` as a run on an unknown course.
- **Unreadable requests in JSON.** A request axum's extractors couldn't read (broken
  JSON, a submission of the wrong shape, no content type, a body over the limit, an
  unknown `period`) was answered in plain text, which the game showed only as a status.
  Every handler now takes its input through `Readable<E>`, which keeps axum's status
  and sentence and answers with a `Refusal` like every other refusal.
- **IPv6 limits per /64.** The new-player count and the rate limiter counted each
  address, and an IPv6 subscriber has a /64 of them to pick from. Both now count a
  `Network`: an IPv4 address (also when it arrives as `::ffff:a.b.c.d`) or the /64 of
  an IPv6 one; the rate limiter gets it from a `KeyExtractor` of its own. Tests: the
  key itself, and the two limits over IPv6 through the router.
- **Unknown API routes in JSON.** A path under `/api` that is not a route got axum's
  empty 404, or a file's 404 with `--web`, and a route asked with another method an
  empty 405. `/api` and `/api/{*rest}` now answer `no such route` and a
  `method_not_allowed_fallback` answers `does not take`, both as a `Refusal`, the 405
  with its `Allow` header. A test runs them with a web directory, which still serves
  every path outside `/api`.
- **The slicer's verdicts.** `Attempt` had a `Result` for the course beside the
  route's ticks and the search's numbers, which were zeros when there was no course,
  and the CLI had to know which combinations happen. It is now a ratio and a
  `Verdict`: `Unmade(SliceError)`, `Cleared { course, ticks }` or
  `Stuck { course, farthest, expanded }`. The CLI's table is unchanged.
- **The autopilot's `Pilot`.** `rollout`, `worth_it` and `progress` took the track
  and a `&mut u64` of steps, and four places stepped the referee and counted by hand.
  They are now methods of `Pilot { track, steps }`, whose `step` is the only one that
  steps and counts. The autopilot's output on every course, the step counts included,
  is byte for byte the same.
- **Numbers:** 147 tests pass, Clippy reports nothing, the eight golden replays match,
  and `cc-cli rig` confirms the character byte for byte.
