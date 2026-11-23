# Appendix G · Development Log

> [!NOTE]
> The dated record of the project: decisions, measurements, bugs, and how the bugs were
> found. The "How it was built" sections of the chapters tell these stories; this
> appendix keeps them in order. It is extended with every step. Entries so far cover
> Steps 0–2, the start of this book and the review that followed.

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
