# Chapter 2 · Primitives First: Moves × Obstacles

Near the end of the ConquerCourse article, under "How would I do it again", the author
names what would come first in a second attempt:

> The design of moves and their interactions with obstacles could have more thought put
> in. I built obstacles one at a time and discovered the rules along the way. [...] The
> simulator let a player grab a ledge when the hands were 2.4 m from the hips, but a
> real arm reaches about 1 m, so the animation had to cheat by blending. These
> primitives came too late, and an interaction table is still missing. If I started
> again, this would be first.

and turns it into advice for everyone: "List every pairing of your two core things, and
fail the build on an empty cell to prevent designing yourself into a corner."

This project took that advice literally. Step 0, before any physics, is a table: every
move the body can make against every kind of obstacle, each cell decided and written
down, and a test that fails the build when a cell is missing. This chapter covers that
table and the second decision made with it: the body's numbers, which cap what any move
can reach.

**In this chapter you will learn:**

- why the moves × obstacles table comes before the simulator;
- how to declare an enum that lists its own variants, with a twelve-line macro;
- how to keep a design table as data in the code, with a status per cell;
- how three tests turn the table into a build-time check, down to each cell's rule;
- how the body's numbers were chosen, and why reach belongs to them and not to a mesh;
- how the table feeds the tools and this book's Appendix D.

## Why a table first

A game like this has two kinds of primitives: what the body does (run, jump, slide,
grab, swing) and what the course is made of (ground, gaps, walls, bars, ropes). Every
pair of one and the other is a rule, even when the rule is "nothing happens". Run into a
wall: you stop. Jump at a wall: you clear it if the wall is lower than your jump, or you
hit it. Slide toward a gap: you slide off the edge and fall. Brace for a landing over a
gap: there is nothing to land on.

If those rules are discovered one obstacle at a time, as ConquerCourse's were, two
things go wrong. Rules that should be the same end up different, because each was
written for one obstacle. And some pairs are never considered at all, until a player
finds them. A table makes both problems visible: the rules sit side by side, and an
empty cell is a question nobody has answered yet.

The table is also a scope document. The cells marked *planned* were the work of Step 3,
most of them listed before Step 1 started. When an obstacle is built, its cells change
status and the table shows what is left. At the end of Step 3 nothing was left
(Chapter 10).

## Moves and obstacle kinds

The two lists are in `crates/cc-sim/src/primitives.rs`:

```rust
listed_enum! {
    /// What the body can do.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
    pub enum Move {
        Run,
        Jump,
        Slide,
        /// Bend the knees for a hard landing.
        Brace,
        /// Catch an edge with the hands and pull up.
        LedgeGrab,
        /// Hang and swing: monkey bars, rope.
        Swing,
        /// Let go in mid-swing and fly (lache).
        Release,
    }
}

listed_enum! {
    /// What a course is made of. `Gap` is not a piece (it is the absence of ground) but
    /// it is an obstacle, so it has a column. `Cannonball` is a moving obstacle: balls
    /// fired along the lane, timed from the course's seed (Step 3).
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
    pub enum ObstacleKind {
        Ground,
        Gap,
        Wall,
        LowBeam,
        WarpedWall,
        Bars,
        Rope,
        Trampoline,
        Cannonball,
    }
}
```

Seven moves and nine kinds of obstacle make 63 cells. A few choices in those lists are
worth explaining.

**`Gap` is a column even though it is not a piece.** In the course model of Chapter 3,
a gap is simply where there is no ground. But a gap is clearly an obstacle to the
player, and moves interact with it: running off an edge starts a fall, a jump clears
about six meters, a ledge grab can catch the far edge. Leaving it out of the table would
leave those rules undecided.

**`Bars` covers both monkey bars and the lache.** They are the same physical thing, a
horizontal bar you hang from, used with different moves: `Swing` moves hand over hand,
`Release` lets go in mid-swing and flies to the next bar. The table separates the
*moves*, not the obstacles.

**`Brace` is a move.** Bending the knees before a hard landing is something the player
does, by holding S in the air, and the result depends on it: a stumble or a clean
landing. Making it a row means every obstacle has to answer "what does bracing do
here?"

**`Run` is a row too**, although running is what happens when nothing else does. It
interacts with every column: running is stopped by a wall, ends at a gap's edge, is
blocked by a beam at head height.

The first draft of the plan had ten moves and nine obstacle kinds, which makes 90
cells. That is too many to decide carefully, and several of the extra ones (a roll, a
vault, a finish line as an obstacle) are not decisions at all. Seven moves by seven
kinds, 49 cells, kept every cell a real decision for Steps 1 and 2. The two kinds that
Step 3 needs and the first table lacked, trampolines and cannonballs, were added before
Step 3 began, as the section "Two columns for Step 3" describes. Adding a kind is
cheap, and the test turns it into a list of questions.

## An enum that lists itself

The test of the next section has to visit every move and every obstacle kind. Rust
doesn't give an enum a list of its variants, so the code needs one. Writing the list
by hand next to the enum would defeat the purpose: add a variant, forget the list, and
the test would never see the new variant, so it couldn't complain about its empty
cells.

The fix is a small declarative macro that generates both from the same tokens:

```rust
/// Declares an enum together with `ALL`, a list of its variants generated from the same
/// tokens, so the list can never miss one.
macro_rules! listed_enum {
    (
        $(#[$meta:meta])*
        pub enum $name:ident { $($(#[$vmeta:meta])* $variant:ident),+ $(,)? }
    ) => {
        $(#[$meta])*
        pub enum $name { $($(#[$vmeta])* $variant),+ }
        impl $name {
            pub const ALL: &'static [$name] = &[$($name::$variant),+];
        }
    };
}
```

The macro matches an enum declaration with its attributes, emits it unchanged, and adds
an associated constant `ALL` with one element per variant, in declaration order. The
`$(...)+` repetitions do the work: `$variant` appears once in the enum body and once in
the array. A variant can't be in one and not the other, because both come from the same
macro input.

Crates exist for this (`strum` and its `EnumIter` derive are the best known), but they
are a dependency, and `cc-sim` is kept to `serde` (and, since Step 3, `libm`) for the
reasons in Chapter 1. Twelve lines of `macro_rules!` are easier to read than a
procedural macro, and they will never fall behind a new Rust release.

## The table as data

Each cell is a value:

```rust
pub enum Status {
    /// The simulator implements this pair and tests cover it.
    Implemented,
    /// Designed, to be built in a later step.
    Planned,
    /// The pair has no meaning; `rule` says why.
    NotApplicable,
}

#[derive(Clone, Copy, Debug)]
pub struct Cell {
    pub mv: Move,
    pub on: ObstacleKind,
    pub status: Status,
    /// Keys involved, as the player sees them.
    pub keys: &'static str,
    /// The rule, in one line. Numbers refer to [`crate::Params`].
    pub rule: &'static str,
}
```

`Status` has three values, and the difference between them matters:

- **`Implemented`**: the simulator does this, and a test covers it.
- **`Planned`**: the rule is decided, and a later step will build it.
- **`NotApplicable`**: the pair has no meaning, and the `rule` field says why. "A rope
  is overhead" is a reason; an empty string is not.

The `keys` field records what the player presses, as the player sees it (`"W/↑/Space"`,
`"Q or E, held; A/D pump"`). It is part of the design: the article has a section on
keyboard layout (monkey bars use Q and E, for example, so that the left hand never has
to reach across to the right side of the keyboard), and the table is where those
decisions are written down. The `rule` field states the rule in one line, using the
names of the body's numbers where they apply (`coyote_ticks`, `arm_reach`), so the
table and `Params` stay connected.

The table itself is a constant slice of 63 calls to a small constructor, one per line.
A `const fn` constructor and a few short names keep each row on one line: `M` and `O`
for the two enums, and `Done` and `NA` for two of the statuses. Until Step 3, `Planned`
was imported too, under its own name; with no planned cell left, Step 3 dropped it:

```rust
const fn c(
    mv: Move,
    on: ObstacleKind,
    status: Status,
    keys: &'static str,
    rule: &'static str,
) -> Cell {
    Cell {
        mv,
        on,
        status,
        keys,
        rule,
    }
}

use Move as M;
use ObstacleKind as O;
use Status::{Implemented as Done, NotApplicable as NA};
```

The first rows read like this, with the rules as Step 3 left them:

```rust
// One row per line: this is data, and reads best as a table.
#[rustfmt::skip]
pub const TABLE: &[Cell] = &[
    // Run
    c(M::Run, O::Ground, Done, "A/D ←/→", "accelerate to run_speed; slow down when released; both held = neutral"),
    c(M::Run, O::Gap, Done, "", "running off an edge starts a fall; a jump is allowed for coyote_ticks more"),
    c(M::Run, O::Wall, Done, "", "a wall stops horizontal motion; the top of a wall is ground"),
    c(M::Run, O::LowBeam, Done, "", "a standing body hits a beam whose underside is below its head"),
    c(M::Run, O::WarpedWall, Done, "", "hitting the curved face at wall_run_min_speed or more runs up it: rise = (wall_run_factor·vx)²/2g"),
    c(M::Run, O::Bars, NA, "", "bars hang overhead; running passes beneath them"),
    c(M::Run, O::Rope, NA, "", "a rope hangs overhead; running passes beneath it"),
    c(M::Run, O::Trampoline, Done, "", "the bed is not ground: running onto it starts a low bounce at bounce_min_speed"),
    c(M::Run, O::Cannonball, Done, "", "a ball that hits the body knocks it back at knockback_speed into a stumble; each ball hits once"),
```

The `#[rustfmt::skip]` attribute keeps it that way: the table is data, and data reads
best as a table. Lookup is a linear search, which is fine for 63 entries consulted by
tools and tests, not by the step function:

```rust
pub fn cell(mv: Move, on: ObstacleKind) -> &'static Cell {
    TABLE
        .iter()
        .find(|c| c.mv == mv && c.on == on)
        .unwrap_or_else(|| panic!("primitives table has no cell for {mv:?} × {on:?}"))
}
```

The `panic!` in `cell` can't fire in practice, because the test in the next section
proves every pair is present.

## The test that fails on an empty cell

The first of the two tests is the one the article asked for:

```rust
fn every_cell_is_filled_exactly_once() {
    let mut missing = Vec::new();
    let mut doubled = Vec::new();
    for &mv in Move::ALL {
        for &on in ObstacleKind::ALL {
            match TABLE.iter().filter(|c| c.mv == mv && c.on == on).count() {
                0 => missing.push((mv, on)),
                1 => {}
                _ => doubled.push((mv, on)),
            }
        }
    }
    assert!(
        missing.is_empty(),
        "empty cells in the primitives table: {missing:?}"
    );
    assert!(doubled.is_empty(), "cells listed twice: {doubled:?}");
    assert_eq!(TABLE.len(), Move::ALL.len() * ObstacleKind::ALL.len());
}
```

It visits every pair through the generated `ALL` lists and counts the rows that match.
Zero is a missing cell, two or more a duplicate. The final assertion is a cross-check:
with no missing and no doubled cells, the table must have exactly 7 × 9 rows.

To see it work, add an obstacle kind. In a copy of the crate at the end of Step 0, a
`Trampoline` variant was added to the seven kinds of `ObstacleKind`, the change that
was later made for real before Step 3. The code still compiled, because nothing else
needed to know about the new kind yet. The test did not pass:

```text
running 2 tests
...
primitives::tests::every_cell_is_filled_exactly_once --- FAILED
...
empty cells in the primitives table: [(Run, Trampoline), (Jump, Trampoline), (Slide, Trampoline), (Brace, Trampoline), (LedgeGrab, Trampoline), (Swing, Trampoline), (Release, Trampoline)]
...
test result: FAILED. 1 passed; 1 failed; 0 ignored; 0 measured; 15 filtered out; finished in 0.00s
```

The failure is a to-do list: seven questions to answer before the trampoline exists.
What does running onto a trampoline do? Does a slide work on it? Can you brace on it?
That is the article's point. The questions come before the code, when answering them
costs a line of text.

The second test checks the quality of the answers:

```rust
fn every_cell_says_why() {
    for c in TABLE {
        assert!(!c.rule.is_empty(), "{:?} × {:?} has no rule", c.mv, c.on);
        if c.status != Status::NotApplicable && c.mv != Move::Run {
            // Every active move except plain running is triggered by a key...
            let passive = c.keys.is_empty();
            // ...or is the consequence of another move (falling off, being stopped).
            let consequence = matches!(
                c.on,
                ObstacleKind::Gap | ObstacleKind::Wall | ObstacleKind::WarpedWall
            );
            assert!(
                !passive || consequence,
                "{:?} × {:?} names no key",
                c.mv,
                c.on
            );
        }
    }
}
```

Every cell needs a rule. Every cell that isn't `NotApplicable` must name the keys that
trigger it, unless the move is plain running, or the obstacle is one you meet as a
consequence of another move (you fall into a gap, you are stopped by a wall). Without
that check, an incomplete row would still pass the first test.

## A test for every done cell

Neither test checks the word `Implemented`. Its definition says "a test covers it",
but a cell could be marked done with no test behind it, and nothing would notice. The
review after Step 2 found five such cells: the head bump under a beam, jumping over or
onto a wall, sliding off an edge, sliding into a wall, and bracing off a wall top. The
simulator did all five correctly. Nothing stopped a later change from breaking them.

The fix is a third guard, in its own test file, `crates/cc-sim/tests/cells.rs`. It holds
one test per implemented cell, each checking that cell's one-line rule, and a list that
links every cell to its test:

```rust
/// Every implemented cell and the test that checks its rule.
const CELLS: &[(M, O, fn())] = &[
    (M::Run, O::Ground, run_on_ground),
    (M::Run, O::Gap, run_off_an_edge),
    (M::Run, O::Wall, run_into_and_onto_a_wall),
    (M::Run, O::LowBeam, run_into_a_low_beam),
    (M::Jump, O::Ground, jump_on_ground),
    (M::Jump, O::Gap, jump_over_a_gap),
    (M::Jump, O::Wall, jump_over_or_onto_a_wall),
    (M::Jump, O::LowBeam, jump_under_a_beam),
    (M::Slide, O::Ground, slide_on_ground),
    (M::Slide, O::Gap, slide_off_an_edge),
    (M::Slide, O::Wall, slide_into_a_wall),
    (M::Slide, O::LowBeam, slide_under_a_beam),
    (M::Brace, O::Ground, brace_on_ground),
    (M::Brace, O::Wall, brace_off_a_wall),
    // Step 3.
    (M::Run, O::WarpedWall, run_up_a_warped_wall),
    (M::Jump, O::WarpedWall, jump_at_the_base_of_a_warped_wall),
    (M::Slide, O::WarpedWall, slide_into_a_warped_wall),
    (M::Brace, O::WarpedWall, brace_off_a_warped_wall),
    (M::LedgeGrab, O::WarpedWall, grab_the_lip_of_a_warped_wall),
    (M::LedgeGrab, O::Wall, grab_the_top_of_a_wall),
    (M::LedgeGrab, O::Gap, catch_the_far_edge),
    (M::Jump, O::Bars, jump_to_a_bar),
    (M::Swing, O::Bars, monkey_bars),
    (M::Release, O::Bars, lache),
    (M::Brace, O::Bars, brace_after_the_bars),
    (M::Jump, O::Rope, jump_to_a_rope),
    (M::Swing, O::Rope, swing_on_a_rope),
    (M::Release, O::Rope, release_a_rope),
    (M::Brace, O::Rope, brace_after_the_rope),
    (M::Run, O::Trampoline, run_onto_a_trampoline),
    (M::Jump, O::Trampoline, bounce_on_a_trampoline),
    (M::Brace, O::Trampoline, brace_on_a_trampoline),
    (M::Run, O::Cannonball, run_into_a_cannonball),
    (M::Jump, O::Cannonball, jump_over_a_cannonball),
    (M::Slide, O::Cannonball, slide_under_a_cannonball),
];

#[test]
fn every_implemented_cell_has_a_test() {
    for c in TABLE.iter().filter(|c| c.status == Status::Implemented) {
        let tests = CELLS
            .iter()
            .filter(|&&(mv, on, _)| mv == c.mv && on == c.on)
            .count();
        assert_eq!(tests, 1, "{:?} × {:?}: add one test to CELLS", c.mv, c.on);
    }
    for &(mv, on, _) in CELLS {
        let status = cell(mv, on).status;
        assert_eq!(status, Status::Implemented, "{mv:?} × {on:?} has a test");
    }
}
```

The list holds function pointers, not names, so it can't name a test that doesn't
exist. The test at the bottom compares the list with the table in both directions. A
cell marked `Implemented` needs exactly one entry, and an entry needs a cell marked
`Implemented`. Marking a cell done without a test fails, and so does leaving a test in
the list after a cell goes back to `Planned`. Here is the second case, with
`Slide × Gap` changed to `Planned` in a scratch copy:

```text
every_implemented_cell_has_a_test --- FAILED
assertion `left == right` failed: Slide × Gap has a test
```

The tests check the numbers in the rules, not just that something happens. The coyote
test presses jump on the eighth tick in the air, which must work, and on the ninth,
which must not. With the coyote check changed from `> 0` to `> 1`, one tick short, it
fails:

```text
assertion `left == right` failed: press on tick 8 in the air
```

The jump test does the same for the buffer, the gap test jumps a gap half a meter
shorter and half a meter longer than the formula's range, and the wall test uses walls
0.2 m below and 0.3 m above the apex. A rule in the table is a claim, and the claim's
numbers are what a test should pin down.

## Reading the table

The `table` command of `cc-cli` (Chapter 6) prints the grid. At the end of Step 2 it
looked like this:

```sh
cargo run -p cc-cli -- table
```

```text
               Ground        Gap       Wall    LowBeam WarpedWall       Bars       Rope Trampoline Cannonball
Run              done       done       done       done    planned          ·          ·    planned    planned
Jump             done       done       done       done    planned    planned    planned    planned    planned
Slide            done       done       done       done    planned          ·          ·          ·    planned
Brace            done          ·       done          ·    planned    planned    planned    planned          ·
LedgeGrab           ·    planned    planned          ·    planned          ·          ·          ·          ·
Swing               ·          ·          ·          ·          ·    planned    planned          ·          ·
Release             ·          ·          ·          ·          ·    planned    planned          ·          ·

14 implemented, 21 planned, 28 not applicable
```

The shape says a lot. The upper-left block (run, jump, slide and brace against ground,
gaps, walls and beams) is Step 1, and it was done. The planned cells were Step 3. The
block of swings and releases on bars and ropes is a separate world of hanging moves,
with its own physics: a pendulum. The two columns on the right are the ground moves
again, against obstacles that push back: a bed that throws you up and a ball that
knocks you over. The dots show where moves and obstacles never meet. Step 3 turned
every `planned` into `done`, and the last line now reads
`35 implemented, 0 planned, 28 not applicable` (Appendix D has the current table).

With `--rules`, each cell's rule follows the grid. These are the rules as they stood at
the end of Step 2; Step 3 reworded some of them as it built them:

```text
Run × Ground (Implemented) [A/D ←/→]: accelerate to run_speed; slow down when released; both held = neutral
Run × Gap (Implemented): running off an edge starts a fall; a jump is allowed for coyote_ticks more
...
LedgeGrab × Wall (Planned) [E]: catch the top of a wall too high to jump, then pull up
Swing × Rope (Planned) [hold E; A/D pump]: pendulum θ'' = −(g/L)·sin θ; letting go of E drops you
Release × Bars (Planned) [let go of Q/E]: lache: fly on with the swing's tangential velocity to the next bar
```

Appendix D of this book is generated from the same table by
`cargo run -p cc-cli -- table --markdown`, so the appendix can't fall out of date.

## Two columns for Step 3

Step 3 of the plan builds six things: the warped wall, monkey bars, the rope, the lache,
the trampoline and cannonballs. The first table had columns for four of them (the lache
is `Release` on `Bars`), but none for the last two. Building a trampoline without its
column would repeat the mistake the table exists to prevent: the rules for running,
sliding and bracing on it would be decided in the middle of writing the bounce, one
case at a time. So the two columns were added after the review of Steps 0–2, before
any of Step 3's code. The test listed fourteen empty cells, and each got an answer:

```text
Run × Trampoline (Planned): the bed is not ground: running onto it starts a low bounce
Run × Cannonball (Planned): a ball that hits the body knocks it back into a stumble
Jump × Trampoline (Planned) [W/↑/Space]: the bed returns its restitution × impact speed; a jump pressed on contact adds jump_speed
Jump × Cannonball (Planned) [W/↑/Space]: jump over a ball fired low enough that its top is below the apex
Slide × Cannonball (Planned) [S/↓ while running]: slide under a ball fired above slide_height
Brace × Trampoline (Planned) [hold S/↓ in the air]: bracing on landing absorbs the bounce: you stop on the bed
```

The other eight are `NotApplicable`: there is nothing to slide on in a bed that gives,
nothing to hang from on either, and a flying ball is neither a landing surface nor a
handhold.

One of these rules comes from the article: "If he is on ground and running, S slides
under cannonballs." The others are this project's decisions, made so that the
trampoline teaches the energy lesson the plan asks of it. Landing returns a fraction
of the impact speed, the bed's restitution, so each bounce is lower than the last.
Pressing jump on contact adds the take-off speed, so well-timed presses build height.
Bracing does the opposite and takes the energy out, the move gymnasts call a "kill".
The same key now means "less height" on the ground and on a bed, which is what it
already meant before a hard landing. A cannonball that hits the body uses the stumble
that hard landings already have, so being hit costs time, not the run.

These cells were `Planned`: decided, not yet built. Step 3 built them, adding the
numbers that the rules use (`bounce_min_speed`, `bounce_max_speed`, `knockback_speed`)
and changing one key: a brace on a bed is DOWN held on contact, not only in the air
(Chapter 12). A rule that turns out wrong in play is changed in the table first, and
the change shows in every tool that prints the table.

## The body's numbers, decided up front

The article's other regret was about reach: a grab allowed with the hands 2.4 m from
the hips, then animations that cheated to hide it. Reach, speed and jump height belong
in one place, fixed before any move is built, so every move uses the same body. In this
project that place is the `Params` struct in `crates/cc-sim/src/params.rs`, and its
values for an ordinary course are a constant:

```rust
pub const EARTH: Params = Params {
    gravity: 9.81,
    body_width: 0.4,
    body_height: 1.7,
    slide_height: 0.8,
    shoulder_height: 1.4,
    arm_reach: 0.7,
    run_speed: 7.0,
    run_accel: 10.0,
    ground_decel: 14.0,
    air_accel: 4.0,
    jump_speed: 4.2,
    coyote_ticks: 8,
    jump_buffer_ticks: 8,
    slide_min_speed: 3.0,
    slide_ticks: 72,
    slide_decel: 2.5,
    crawl_speed: 1.5,
    hard_landing_speed: 6.5,
    stumble_ticks: 48,
    stumble_speed_factor: 0.4,
    grab_buffer_ticks: 15,
    climb_speed: 2.0,
    wall_run_factor: 0.8,
    wall_run_min_speed: 3.0,
    swing_length: 1.2,
    pump_accel: 2.0,
    swing_drag: 0.2,
    max_swing_angle: 1.4,
    bounce_min_speed: 2.0,
    bounce_max_speed: 9.0,
    knockback_speed: 3.0,
};
```

The values describe a fit teenager about 1.7 m tall, a little generous where it makes
the game better. A running jump with a take-off speed of 4.2 m/s rises 0.9 m, which is
an athlete's jump, not a superhero's. The arm reaches 0.7 m from a shoulder at 1.4 m to
the grip, the middle of the closed hand, so the hands reach 2.1 m overhead, as a real
person of that height does. That is 2.1 m above the *feet*, where the original allowed
2.4 m from the hips. A landing faster than 6.5 m/s needs a brace, which means any drop
higher than about 2.15 m. The last eleven values, from `grab_buffer_ticks` on, were
added in Step 3 for walls, holds, trampolines and cannonballs (Chapter 10).

The reach was not 0.7 m at first. Step 0 set `arm_reach` to 1.0 m, taking the article's
"a real arm reaches about 1 m" at its word, for 2.4 m overhead. It stayed there until
the rigged runner of Step 8, whose arms are built from `Params`, showed arms that hung
to the knees; after Step 10 the reach was lowered to 0.7 m (Chapter 20). The numbers
here are the current ones; "How it was built" tells the story.

Some of those statements are derived quantities, and the struct computes them instead of
repeating them:

```rust
/// Highest point of a jump above take-off, m (continuous formula).
pub fn jump_apex(&self) -> f32 {
    self.jump_speed * self.jump_speed / (2.0 * self.gravity)
}

/// Time in the air of a jump that lands at its take-off height, s (continuous
/// formula).
pub fn jump_airtime(&self) -> f32 {
    2.0 * self.jump_speed / self.gravity
}

/// Height of a drop that lands exactly at `hard_landing_speed`, m.
pub fn safe_drop_height(&self) -> f32 {
    self.hard_landing_speed * self.hard_landing_speed / (2.0 * self.gravity)
}

/// Height of the hands above the feet, standing with arms up, m.
pub fn overhead_reach(&self) -> f32 {
    self.shoulder_height + self.arm_reach
}
```

A test keeps the numbers honest. Anyone who tunes a value later, say to make jumps feel
floatier, gets a failure when the body stops being plausible:

```rust
fn body_numbers_are_plausible() {
    let p = Params::EARTH;
    // A strong running jump, not a superhero's.
    assert!(
        (0.8..=1.0).contains(&p.jump_apex()),
        "apex {}",
        p.jump_apex()
    );
    // Hands overhead reach about 2.1 m standing, like a real 1.7 m person's.
    let overhead = p.overhead_reach();
    assert!((2.0..=2.3).contains(&overhead), "overhead reach {overhead}");
    // Hanging, the center of mass is about 0.9 m above the feet, at the hips, as
    // a real body's is (about 0.55 of its height).
    let com = overhead - p.swing_length;
    assert!((0.85..=1.0).contains(&com), "center of mass {com}");
    // Dropping off a wall top of about 2 m is fine; higher needs a brace.
    assert!((1.8..=2.5).contains(&p.safe_drop_height()));
    assert!(p.slide_height < p.body_height);
}
```

The bounds leave room for tuning but not for a different body: the test catches a jump
apex of 2 m, hands that reach 2.4 m overhead, as the first `arm_reach` gave, and a
hanging body whose center of mass is at its knees. (Until Step 8 the reach's range was
2.2 to 2.5 m, around that first value, and the center of mass wasn't checked.) The
`params` command of `cc-cli` prints every value together with the derived quantities:

```text
...
jump_speed                                    4.2 m/s
coyote_ticks                                    8 ticks
...
jump apex, v²/2g                            0.899 m
airtime of a jump on flat ground, 2v/g      0.856 s
jump range at run_speed                      5.99 m
time to run_speed from rest                  0.70 s
overhead reach, shoulder + arm               2.10 m
highest safe drop without a brace            2.15 m
slide duration                               0.60 s
coyote time                                    67 ms
jump buffer                                    67 ms
...
```

Appendix C is generated from that output. Note the "jump range at run_speed": 5.99 m by
the formula. The table's rule for `Jump × Gap` says "about 6 m", and Chapter 5 shows
what the simulator actually measures and why it differs by a few centimeters.

`Params` is a value, not a set of global constants, and a course can override it. That
is for experiments: a course file can lower gravity, and a physics test in Chapter 5
halves it and checks that the jump doubles in length. Because the parameters are part
of the course's fingerprint (Chapter 3), a tape recorded under one gravity can't be
replayed under another.

## How it was built

The table was the first file written, before `sim.rs` existed, and it changed three
times.

The **size** came first. The first draft listed ten moves and nine obstacle kinds,
including roll, vault and trampoline. Writing 90 rules before any of them could be
tested looked like the kind of work that ends with rules copied from one row to the
next without thought. The list was cut to seven moves and seven kinds, on the reasoning
that the test makes growing the table cheap and forces a decision for every new cell.
The cut went one step too far: it dropped the trampoline, and it never had a column
for cannonballs, though Step 3 builds both. The review after Step 2 noticed and added
the two columns before Step 3 began. A missing kind costs nothing until it is needed,
but it has to be added before its code, not with it.

The **listing problem** came second. The first idea was an exhaustive `match` in a
function that maps each variant to an index. The compiler would complain about a new
variant there, but nothing would force the new variant into the list the test iterates
over. The `listed_enum!` macro solved it by making the list impossible to forget.

The **layout** changed last, while this book was being written. `cargo fmt` had spread
each row of the table over seven lines, making the table 270 lines long and impossible
to read as a table. A `#[rustfmt::skip]` on the constant brought it back to one row per
line. At the same time, `cc-cli` gained `table --markdown` and `params --markdown`, so
that Appendices C and D could be generated rather than copied. A table copied by hand
into a book is out of date the first time someone changes a cell.

The body's numbers were chosen with the table, in the same sitting, by working back
from what the courses should demand. A gap of 2 to 4.5 m should be a normal jump, so
the range at full speed should be about 6 m, and $2 v_y v_x / g = 6$ with $v_x = 7$
gives $v_y \approx 4.2$. A wall of 0.7 m should be jumpable with room to spare, and the
apex of 0.9 m allows that. A drop of 3 m should need a brace, which puts the
hard-landing threshold between the speeds of a 2 m and a 3 m drop. The plausibility test
was written immediately after, to protect those choices from casual tuning.

The arm reach came from the article's own sentence, "a real arm reaches about 1 m":
1.0 m from the shoulder to the fingertips, so 2.4 m overhead. Nothing in Steps 1 to 7
questioned it, because nothing drew an arm: the placeholder runner of Chapter 8 is a
stack of boxes. The rigged runner of Step 8 builds its skeleton from `Params`, and
with a 1 m reach its hands hung 0.4 m above the soles, at the knees. A real person of
1.7 m reaches about 0.65 to 0.7 m from the shoulder to the middle of the hand, so
`arm_reach` became 0.7 m, now measured to the grip, and the plausibility range moved
down with it. A shorter arm alone would have lowered a hanging body's center of mass,
`overhead_reach − swing_length`, from 0.9 to 0.6 m, so `swing_length` went from 1.5 to
1.2 m in the same revision, and the test gained a range for the center of mass
(Chapter 11). The courses built around the reach (bars, rope and warped) were lowered
by the same 0.3 m, and every golden file was rewritten, because a course's fingerprint
covers its `Params` (Chapter 20). The number had been decided up front, as the article
advised, and it was still wrong; but because it lived in one place, the fix was two
values, three courses and a regenerated set of golden files, and every tool and test
followed.

## Summary

- Decide every move × obstacle pair before building any of them. An empty cell is an
  unanswered question.
- `listed_enum!` declares an enum and its `ALL` list from the same tokens, so the list
  can't miss a variant.
- The table is data in the code: each cell has a status (implemented, planned, not
  applicable), the keys involved and a one-line rule.
- One test fails on any empty or duplicate cell; a second requires a reason and keys
  where they apply. Adding an obstacle kind turns the failure into a to-do list.
- A third, in `tests/cells.rs`, links every `Implemented` cell to a test of its rule,
  so a cell can't be marked done without one.
- The body's numbers live in `Params`. Reach comes from there, never from a mesh, and a
  test keeps the values plausible. When the rigged runner showed that the first reach
  was too long, the fix went into `Params` too: 1.0 m became 0.7 m, and `swing_length`
  followed so that the center of mass stayed at the hips.
- `cc-cli table` and `cc-cli params` print both, and generate this book's Appendices C
  and D.
- The trampoline and cannonball columns were added before Step 3, so their fourteen
  rules were decided before any of their code.

## Exercises

1. `Slide × Trampoline` is `NotApplicable`. Write a rule that would make it a real
   cell, and decide whether it is worth a key.
   *Hint:* what would a slide's low body and fixed duration do on a surface that
   throws you back up?
2. The `every_cell_says_why` test exempts cells on gaps, walls and warped walls from
   naming a key. Find a cell where that exemption hides a real omission, or argue that
   there is none.
   *Hint:* look at `Slide × WarpedWall`, a cell with no keys.
3. Change `arm_reach` back to 1.0, the value of Step 0, and run
   `cargo test -p cc-sim --no-fail-fast`. Which tests fail, and why does each one?
   *Hint:* one compares shoulder height plus arm reach with a range; two in
   `tests/cells.rs` put a bar and a warped wall's lip just beyond what a 0.7 m arm
   reaches; and a golden tape's fingerprint covers every field of `Params`.
4. Write a test that checks every rule mentioning a `Params` field uses a real field
   name, for example `coyote_ticks`.
   *Hint:* collect the words of each rule that contain an underscore, and compare them
   with a list of field names.
