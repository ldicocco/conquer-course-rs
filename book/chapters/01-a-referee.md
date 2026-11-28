# Chapter 1 · A Referee for an Obstacle Course

A sports referee doesn't play, but the game can't happen without one. Every player,
every coach and every spectator accepts one verdict about what happened, because there
is only one source of it. Software with many parts that must agree has the same
problem: a game, a course editor, a lesson that explains a jump, a solver that looks
for the fastest line and a server that checks a submitted record all have to agree
about whether a jump clears a gap. If each of them answers that question with its own
code, they will eventually disagree, and the disagreement will be found by a player.

This book follows a project built around a single answer to that problem: one
deterministic simulator that every other part asks. This chapter introduces the game
that inspired it, what the project keeps from that game and what it leaves out, how
the code is divided, and the plan the rest of the book follows.

**In this chapter you will learn:**

- what ConquerCourse is and why its author called its simulator "the linchpin";
- what a referee is in software, and what it requires: fixed steps, same inputs, same
  bits;
- what this project keeps, replaces and drops, and why no AI runs in it;
- how the Cargo workspace is divided, and why the simulator depends on almost nothing;
- the plan in eleven steps, and how the book grows with it.

## The game that started it

ConquerCourse is a browser game by Han Qi, built in ten days for a hackathon and
described in an article in Level Up Coding in November 2026. You run, jump, vault and
swing through a ninja-warrior course: warped walls, monkey bars, ropes, gaps,
trampolines. Each obstacle comes with the physics behind it. A **Dojo** teaches those
ideas to players from age 7 to 18, and a set of **Labs** goes on to computer science:
search, timing, determinism. A **World Editor** lets players build their own courses,
even from photos of real parks, share them, and race a **ghost** of the best run.

The article is mostly about how the game was made: coding agents running on several
machines, a project board, hackathon judging. AI is used almost everywhere. It writes
the code, generates the characters from text prompts, lifts photos into 3D meshes,
produces motion with a text-to-motion model, moderates uploaded pictures and suggests
how to fix a course that cannot be cleared.

Underneath all of that, one technical decision holds the game together. The author
describes it this way:

> The most important choice was a single simulator that runs at a fixed 120 steps per
> second and always gives the same result for the same keys.

and lists what that one simulator decides:

1. whether a course edited by a player can be cleared, and where the shortcuts are;
2. whether a submitted run is genuine, by replaying it on the server;
3. the ideal run, so a ghost can race you;
4. the lessons in the Dojo and the Labs;
5. the predicted jump path in the debug view;
6. how early or late a key press can be, which sets the difficulty.

The article's advice to other builders starts from the same idea: "Let a referee judge
the AI. Keep a checker that doesn't trust the AI's output." In ConquerCourse the
simulator was that checker. When the AI suggested a new position for an obstacle, the
simulator decided whether the course could still be cleared. Nothing unplayable
reached the players.

## What a referee needs

A simulator can only be a referee if it gives one answer. In practice that means
three properties, and the whole of Part II is about building them in.

**A fixed step.** The simulation advances in ticks of exactly 1/120 s, never by
"however long the last frame took". A variable step makes the result depend on the
frame rate: a jump on a fast machine lands somewhere else than on a slow one. With a
fixed step, time is a counter of ticks, and the frame rate only decides how many ticks
run before the next picture. *Bevy Beyond Games*, Volume 1, Chapter 9 explains fixed
timesteps in Bevy; Chapter 7 of this book shows how the game uses one.

**Inputs as data.** A run is defined by which buttons were held at which tick, and by
nothing else: not by the order in which events arrived, not by the time of day, not by
a random number drawn without a seed. A list of `(tick, buttons)` pairs is a complete
description of a run. This book calls that list a **tape**. Replaying a tape is how
ghosts, share links, golden tests and server checks all work.

**The same bits.** "The same result" has to mean bit for bit, not "close enough".
Floating-point arithmetic is deterministic when you are careful, and Chapter 5 is
about what careful means: which operations IEEE 754 guarantees, which functions differ
between platforms, and how a stable hash of the final state turns "same result" into
one number you can compare.

Once those three hold, the referee can be asked anything: run this tape and tell me
the outcome, start from this state and tell me what happens if I jump now, try ten
thousand variations of this course and tell me which ones can be cleared.

## Keep, replace, drop

The project in this repository is a *partial* equivalent of ConquerCourse. Its
guiding constraint came from the start: **no AI has a role at runtime.** Open-weight
models may appear as optional, offline tools for preparing assets, but the game and
the server never call them. That constraint shaped every decision about what to keep.

| ConquerCourse feature | In this project | Without AI, by |
|---|---|---|
| Fixed 120 Hz simulator | core | a pure Rust crate |
| Debug view, predicted landing | core | cloning the simulator and stepping ahead |
| Ghost, share link | core | replaying a tape |
| "Can this course be cleared?" | core | search over decision points |
| "Ask AI for ideas" | replaced | seeded local search, judged by the simulator |
| Dojo and Labs | core (a few lessons) | lessons computed by the simulator |
| Leaderboard and server replay | core (Step 9) | the same crate on a server |
| Rigged characters, motion | core (Step 8) | a skeleton generated from the referee's numbers, clips from state, a two-bone IK formula |
| World Slicer, demo films | extras (Step 10) | OpenStreetMap buildings cut along a line; a scripted camera on a replay |
| Photo to 3D, text to character | dropped | pieces built from primitives |
| AI moderation of uploads | dropped | no photos or free text in shared content |

Two rows deserve a comment.

The **"Ask AI for ideas"** button in ConquerCourse sends a course that cannot be
cleared to a language model, which suggests where to move obstacles; the simulator
then checks each suggestion. Here the suggestions come from a seeded optimizer
instead: move pieces a little, favor the changes that let the solver get farther, and
let the simulator judge every proposal (Chapter 17). The referee is the same. Only the
source of the proposals changes, and it becomes reproducible: the same course and the
same seed give the same suggestions.

**Moderation** is the second. ConquerCourse checks every uploaded photo with a model
before anything else happens. This project avoids the problem rather than solving it:
shared content consists of courses built from primitives, tapes, and player names
that the server makes from two word lists. The server accepts a course only with a run
that finishes it, and replays that run (Chapter 21). The article's own advice applies:
"Count the cost of 'share'."

The constraint costs features, but it gives the project two things in return. The
runtime is open and reproducible: anyone can rebuild it, run it offline, and get the
same results. And the part of ConquerCourse worth studying is the part with no AI in
it: the referee, the search around it, and the application that shows it.

## The architecture

The code is a Cargo workspace of nine crates. The diagram shows how they depend on
each other.

![The workspace: every crate depends on cc-sim, the referee; cc-share writes runs into links and holds the built-in courses and the server's messages, cc-solve searches for routes, cc-lab, cc-rig and cc-slice build lessons, the character and rooftop courses, cc-server replays every ranked run, and cc-cli and cc-game are built on top of them.](../images/ch01-architecture.svg)

- **`cc-sim`** is the referee: the course model, the body's numbers, the step function,
  tapes and hashes. It depends on `serde`, and since Step 3 on `libm`, a pure-Rust math
  library for the pendulum of bars and ropes (Chapter 5 explains why).
- **`cc-share`** (Step 4) turns a course and a run into a share link and back. It
  sits beside `cc-sim` because a link needs base64 and deflate, and the referee depends
  on no format crate. It also holds the built-in courses and the server's messages, so
  the game and the server compile in the same ones.
- **`cc-cli`** is a set of headless tools: print the table of moves and obstacles and
  the body's numbers, replay a tape with a trace, produce tapes with a simple
  autopilot, check the golden files, benchmark the simulator, make and check share
  links, and, from later steps, run the solver, tune courses, print lessons, check the
  runner's file and slice maps. Two appendices of this book are generated with it.
- **`cc-game`** is the Bevy application, natively and in a browser. It reads the
  keyboard, steps the simulator at 120 Hz, and draws; since Step 6 it also holds the
  World Editor, and since Step 7 the Dojo and the Labs. It never decides anything about
  the game.
- **`cc-solve`** (Step 5) searches for the fastest route and measures the timing
  window of every press; since Step 6 it also makes courses easier and proposes fixes.
  It depends on `cc-sim` only (and `libm`).
- **`cc-lab`** (Step 7) computes the Dojo's and the Labs' lessons with the referee;
  **`cc-rig`** (Step 8) builds the rigged runner from the referee's body numbers; and
  **`cc-slice`** (Step 10) turns buildings from OpenStreetMap into rooftop courses at a
  scale the solver clears. None of them depends on Bevy.
- **`cc-server`** (Step 9) replays submitted tapes with the same `cc-sim` and keeps the
  leaderboards, with axum and SQLite.

The workspace manifest says this in a few lines:

```toml
[workspace]
resolver = "3"
members = [
    "crates/cc-sim",
    "crates/cc-share",
    "crates/cc-solve",
    "crates/cc-lab",
    "crates/cc-rig",
    "crates/cc-slice",
    "crates/cc-cli",
    "crates/cc-server",
    "crates/cc-game",
]
# Plain `cargo build`/`cargo test` skip the game, so the simulator's loop stays fast
# without compiling Bevy. Use `-p cc-game` or `--workspace` for the game.
default-members = [
    "crates/cc-sim",
    "crates/cc-share",
    "crates/cc-solve",
    "crates/cc-lab",
    "crates/cc-rig",
    "crates/cc-slice",
    "crates/cc-cli",
    "crates/cc-server",
]
```

The `default-members` line matters more than it looks. Plain `cargo build` and
`cargo test` build every crate except the game; from a clean checkout that takes about
half a minute on the machine this book was written on. The game pulls in Bevy, whose
first build takes minutes; you ask for it explicitly with `-p cc-game` or
`--workspace`. Chapter 7 returns to this.

The shared dependencies are defined once:

```toml
[workspace.dependencies]
cc-sim = { path = "crates/cc-sim" }
cc-share = { path = "crates/cc-share" }
cc-solve = { path = "crates/cc-solve" }
cc-lab = { path = "crates/cc-lab" }
cc-rig = { path = "crates/cc-rig" }
cc-slice = { path = "crates/cc-slice" }
cc-server = { path = "crates/cc-server" }
serde = { version = "1.0", features = ["derive"] }
# Deterministic sin, cos and atan2 for the simulator (Step 3: pendulums).
libm = "0.2.16"
ron = "0.12"
clap = { version = "4.6", features = ["derive"] }
# Bevy is defined once for the whole workspace (Step 2 on).
bevy = "0.20.1"
# Only the keyboard: no gamepads, mouse or picking yet.
leafwing-input-manager = { version = "0.22.0", default-features = false, features = ["keyboard"] }
# The runner's rig (Step 8): vectors and quaternions from Bevy's own glam, so the
# game passes its types straight to cc-rig. Only `std`, which Bevy already turns on:
# any other feature (`libm` above all, which would change Bevy's math) would be
# unified into Bevy's glam and rebuild all of Bevy. JSON for the glTF it writes;
# `gltf` only reads that file back in tests.
glam = { version = "0.33.12", default-features = false, features = ["std"] }
serde_json = "1.0.154"
gltf = { version = "1.4.1", default-features = false, features = ["names", "utils"] }
# Share links (Step 4): pure Rust, so they build for wasm32 as well.
base64 = "0.23.1"
miniz_oxide = "0.9.1"
# The World Editor's panel (Step 6). bevy_egui 0.43 is the line for Bevy 0.20 (Bevy
# Beyond Games, Vol 1 Ch 23). No clipboard or URL opening: the editor needs neither.
bevy_egui = { version = "0.43.1", default-features = false, features = ["render", "default_fonts", "picking", "bevy_ui"] }
# Plots for the Dojo and the Labs (Step 7); 0.37 is on egui 0.36 (0.38 needs 0.37).
egui_plot = "0.37.0"
# The browser build: the address bar and localStorage (Step 4). wasm-bindgen must be
# the version of the installed wasm-bindgen CLI.
wasm-bindgen = "=0.2.130"
web-sys = { version = "0.3.107", features = ["Window", "Location", "History", "Storage"] }
# The server (Step 9): axum on tokio, SQLite through rusqlite (bundled: no system
# library), per-address rate limits from tower_governor, CORS and the web build's
# files from tower-http. Tokens are stored only as SHA-256 hashes; addresses are not
# stored at all (the limit on new players counts them in memory).
axum = "0.8.9"
tokio = { version = "1.54.1", features = ["rt-multi-thread", "macros", "net", "time", "signal"] }
tower = { version = "0.5.3", features = ["util"] }
tower-http = { version = "0.7.1", features = ["cors", "fs"] }
tower_governor = { version = "0.8.0", default-features = false, features = ["axum"] }
rusqlite = { version = "0.43.0", features = ["bundled"] }
sha2 = "0.11.2"
getrandom = "0.4.3"
# The game's client for the server: ureq natively, fetch in a browser.
ehttp = { version = "0.7.3", features = ["json"] }
```

### Why the referee knows nothing about Bevy

It would be natural to write the simulator as Bevy systems: components for position
and velocity, a system for gravity, another for collisions. The project deliberately
doesn't, for four reasons.

1. **Search.** The solver of Step 5 runs the simulator millions of times, branching
   at every decision. That needs a step that is a plain function on a small value you
   can `clone()`, with no `World`, no schedule and no allocation per tick. Chapter 6
   measures about 60 million steps per second on one core.
2. **The server.** A server that replays tapes should not link a game engine.
3. **Tests.** A pure function is tested with plain `#[test]` functions that run in
   milliseconds. *Bevy Beyond Games*, Volume 1, Chapter 14 calls this "level 1"
   testing, and it is the cheapest and most reliable level.
4. **Determinism.** Every source of nondeterminism you don't import is one you don't
   have to control. `cc-sim` has no threads, no clock and no hash maps to iterate.

Bevy is still the right tool for everything around the referee: windows, input,
rendering, interface, assets. The game *wraps* the simulator: a resource holds the
current state, a system in Bevy's fixed-step schedule calls `step()` once per tick, and
the rendering systems read the state and draw it. Chapter 7 shows that wrapper, and a
test that proves it gives exactly the referee's answer.

## The plan in eleven steps

The project follows a plan, written before the first line of code, in `PLAN.md` at
the repository root. Each step ends with something you can run.

| Step | What | Chapters |
|---|---|---|
| 0 | the moves × obstacles table | 2 |
| 1 | the headless simulator and its tools | 3–6 |
| 2 | the Bevy shell | 7–9 |
| 3 | obstacles: walls, ledges, bars, rope, trampolines | 10–12 |
| 4 | runs, ghosts, share links, the browser build | 13 |
| 5 | the solver: search and timing windows | 14–15 |
| 6 | the World Editor and fixes without AI | 16–17 |
| 7 | the Dojo and the Labs | 18–19 |
| 8 | characters and animation | 20 |
| 9 | the server and the leaderboard | 21 |
| 10 | extras: real places, time of day, film | 22 |

All eleven steps are built, and this edition of the book covers them. The order is not
arbitrary. The referee comes first because everything else depends on it, and it is
built headless because that is the fastest way to get it right. A window arrives only
in Step 2, once there is something correct to draw. The plan names Step 5, the solver,
as the riskiest: whether a search over a course finishes quickly enough depends on
decisions made much earlier, in the shape of the state and the speed of a step.

## A tour of the repository

```text
PLAN.md               the plan in eleven steps
README.md, CLAUDE.md  how to build and run; the project's rules
Cargo.toml            the workspace (Rust 1.100, edition 2024)
rust-toolchain.toml   pins Rust 1.100
clippy.toml           bans f32::sin and the like (Chapter 5)
assets/courses/       courses in RON
assets/characters/    the runner's glTF file, generated by cc-rig (Chapter 20)
assets/films/         shot lists for films (Chapter 22)
crates/cc-sim/        the referee
crates/cc-share/      links, the built-in courses, the server's messages
crates/cc-solve/      the solver, timing windows, tuning
crates/cc-lab/        the Dojo's and the Labs' lessons
crates/cc-rig/        builds the rigged runner from Params
crates/cc-slice/      the World Slicer
crates/cc-cli/        headless tools
crates/cc-server/     the leaderboard server
crates/cc-game/       the Bevy app
web/                  the page and build script of the browser build (Chapter 13)
book/                 this book; tools/ builds it
references/           a local copy of the article (ignored by git)
```

A first session with the project, from the repository root:

```sh
cargo test                       # all but the game: unit, physics and golden tests
cargo run -p cc-cli -- golden    # replay the golden tapes
cargo run -p cc-game             # play (the first build compiles Bevy)
```

The golden check replays the recorded run of each course and compares its result with
the one stored when the run was recorded. Eight of the nine courses have one; `broken`
is a course that can't be finished, kept for the fixes of Chapter 17:

```text
bars: ok (Finished in 13.425 s, hash 8d53f82fcad1eb1b)
bounce: ok (Finished in 6.633 s, hash 281a5be2c22a9e25)
broken: no golden file
cannons: ok (Finished in 11.000 s, hash 3c7c10c2fcc94543)
flat: ok (Finished in 4.492 s, hash 9006ce3c613b91f3)
gaps: ok (Finished in 9.925 s, hash 8090792e3ed3bbdc)
rope: ok (Finished in 8.617 s, hash db6d46626ccd3e34)
training: ok (Finished in 11.717 s, hash 049e14e27c3256b3)
warped: ok (Finished in 12.425 s, hash 8925cd3e8b5965a7)
```

The training line is the referee in miniature. A list of 17 input changes, replayed on
the training course, finishes in 1,406 ticks with a state whose hash is
`049e14e27c3256b3`. Replayed in the game's window, at whatever frame rate your
machine manages, the run ends with the same hash. Chapter 7 shows it.

## How it was built

The project started from two documents: the ConquerCourse article (Appendix H) and
*Bevy Beyond Games*. The book's index showed which Bevy topics were already covered by
tested chapters: fixed timesteps, headless applications, gizmos,
picking, egui, WebAssembly, reproducible physics with Avian, recording and replay,
input actions. It also showed what was missing: skeletal animation, inverse
kinematics and splines are not covered, so the plan points to Bevy's own examples for
Step 8 instead.

The first deliverable was not code but `PLAN.md`. It sets out what to keep, what to
replace and what to drop, the architecture, the steps with rough durations and risks,
and the crates to use. Writing it first forced the decision that shaped everything:
the simulator would be a pure crate, and the character would *not* use a physics
engine. ConquerCourse's character is kinematic. Moves have reach numbers ("grab if
the hands are within so much of the bar"), and the rope is a pendulum. A hand-written
state machine is deterministic, cheap to clone, and easy to explain in a lesson. Avian
remains available for decoration that never affects a result.

Two details from that first session became rules. The toolchain was pinned to Rust
1.100 at the owner's request, in both the manifest (`rust-version = "1.100"`) and
`rust-toolchain.toml`. And the repository received a `CLAUDE.md` file of rules for
future work sessions, next to the README. They are the ground rules this book keeps
repeating: no AI at runtime, no Bevy in the referee, determinism by construction,
golden files changed only deliberately, and the primitives table filled before code.

Steps 0 and 1 were built together, and the order inside them is the order of Part II:
the table, the body's numbers, the course model, the step function, tapes and hashes,
the tests, and finally the command-line tool. Step 2 followed, starting with a
background build of Bevy so the compile time overlapped with writing the game's code.
The chapters that follow tell those stories in detail, including the parts that went
wrong.

## Summary

- ConquerCourse's central decision was one deterministic simulator at 120 Hz, asked
  by every part of the game. This project rebuilds that idea in Rust.
- A referee needs a fixed step, inputs as data (tapes), and results that are the same
  bit for bit.
- No AI runs in the game or the server. Suggestions come from search, moderation from
  policy, the character from a program that builds it from the referee's numbers.
- `cc-sim` is a pure crate with two small dependencies, `serde` and `libm`. Bevy wraps
  it in `cc-game`; `cc-cli` tests and measures it; the solver, the lessons, the rig,
  the slicer and the server link it too.
- The project follows eleven steps, 0 to 10; all are built and covered by this
  edition.

## Exercises

1. List three features of a game you know that would disagree if each computed
   physics on its own (for example a replay system and a leaderboard).
   *Hint:* look for any feature that shows or checks a result after the fact.
2. Run `cargo run -p cc-cli -- golden`, then change `finish_x` in
   `assets/courses/flat.course.ron` from `30.0` to `30.5` and run it again. Explain
   the error before reading Chapter 5, then undo the change.
   *Hint:* the tape stores a fingerprint of the course it was recorded on.
3. ConquerCourse's "Ask AI for ideas" proposes course edits. Sketch in a paragraph how
   you would generate proposals without a model, and how the simulator would rank them.
   *Hint:* what can you measure about a run that fails? How far it got.
4. Look at `default-members` in `Cargo.toml` and time `cargo build` against
   `cargo build -p cc-game` on a clean checkout.
   *Hint:* `cargo clean` first, and expect minutes, not seconds, for the second.
