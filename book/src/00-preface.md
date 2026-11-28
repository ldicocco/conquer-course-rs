# Preface

In November 2026, Han Qi published an article about ConquerCourse, a browser game
built in ten days for a hackathon. You run, jump, vault and swing through a
ninja-warrior course, and every obstacle teaches the physics behind it. The article
is mostly about process: AI coding agents, project boards, hackathon judging. One
technical decision runs underneath all of it, and the author calls it "the linchpin":
**a single simulator that runs at a fixed 120 steps per second and always gives the
same result for the same keys.** The game, the lessons, the course editor, the ghost
you race and the server that checks submitted runs all ask that one simulator, so they
never disagree.

This book is about rebuilding that idea in Rust. The project is a partial equivalent
of ConquerCourse. It keeps the simulator-as-referee design and replaces or drops
everything that depended on AI at runtime: suggestions come from search, moderation
from policy, the character from a program that builds it from the referee's numbers.
The rendering, input and interface are written with Bevy 0.20.

## A book that grows with its project

The book and the project are written together. The project follows a plan in eleven
steps, from a table of moves and obstacles (Step 0) to a server that replays every
ranked run (Step 9) and optional extras (Step 10). Each step became one or more
chapters once it was built, never before. This edition covers all of them, Steps 0
to 10:

- **Part I** explains the project and its first decision, the table of moves and
  obstacles.
- **Part II** is the referee itself: the world of the simulation, one tick of it,
  determinism, and the command-line tools built around it.
- **Part III** is the Bevy application that lets a person play: the fixed-step
  wiring, the 3D view, and the instruments (debug view and HUD).
- **Part IV** fills the table: warped walls and ledges, bars, ropes and the lache,
  trampolines and cannonballs.
- **Part V** makes runs worth sharing: a ghost, links that carry a run, and the game
  in a browser.
- **Part VI** asks the referee which keys to press: a search for the fastest route,
  and the timing window of every press.
- **Part VII** builds courses: a World Editor with a live verdict, and help from the
  solver to make a course easier or to fix one that can't be finished.
- **Part VIII** teaches: physics lessons (the Dojo) and computer-science lessons (the
  Labs), every number computed by the referee.
- **Part IX** adds the character, the community and the extras: a rigged runner
  built from the referee's numbers and posed by its state; a server that replays every
  ranked run and keeps the leaderboards; and rooftop courses sliced from real maps,
  times of day, a first-person camera and films made by a program.

The appendices started on the first day and grew with every step; they now cover the
whole project. The outline in `book/OUTLINE.md` gives every chapter's scope.

Every chapter follows two threads. One is **how it works**: the design, the code and
the reasons behind them. The other is **how it was developed**: what was built in
which order, what was measured, which bugs appeared and how they were found, and which
decisions changed. Projects are rarely explained this way, but the second thread is
often the more useful one. Appendix G keeps the dated record that those sections draw
on.

## Who this book is for

You are an experienced programmer who knows Rust. You may know some Bevy. The book
uses Bevy without teaching it from first principles. For that it points to *Bevy
Beyond Games*, a three-volume course on Bevy 0.20 by the same author, chapter by
chapter where it matters. If you have never written a game, that is fine: the
interesting parts of this project are a deterministic simulation, the tools that test
and search it, and an application that draws it.

## What you need

- Rust 1.100 (the repository pins it in `rust-toolchain.toml`).
- For the game: the platform libraries Bevy needs. On macOS the Xcode Command Line
  Tools are enough; Appendix A lists the rest.
- For rebuilding this book: Python 3.11+, pandoc 3, Typst 0.13+ and Graphviz.

Everything but the game (the simulator, its tools and the server) builds from a clean
checkout in about half a minute. The first build of the game compiles Bevy and takes a
few minutes.

```sh
cargo test                                  # everything but the game
cargo run -p cc-cli -- table                # the moves × obstacles table
cargo run -p cc-game                        # play: the menu opens on training
```

## Conventions

- Code shown as working code is included verbatim from the repository's source files
  when the book is built, so it is the code that runs. Paths are relative to the
  repository root, for example `crates/cc-sim/src/sim.rs`.
- Code that no longer exists (an earlier version, a mistake that was fixed) is marked
  as such in the text.
- Program output is copied from real runs. Long output is trimmed with `...`.
- Units are meters, seconds and meters per second. One tick is 1/120 of a second.

## Acknowledgments

The design this project follows comes from Han Qi's ConquerCourse and the candid
article about building it. This book and its code are an independent work and are not
affiliated with that project. The book's tooling is adapted from *Bevy Beyond Games*.
