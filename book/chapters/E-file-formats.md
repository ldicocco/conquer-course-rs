# Appendix E · File Formats

> [!NOTE]
> This appendix grows with the project. It covers the formats of Steps 0–2: courses,
> tapes and golden files. Share links (Step 4) and the server's records (Step 9) will
> be added here.

All three formats are RON (Rusty Object Notation), read and written with the `ron`
crate through `serde`. RON looks like Rust literals: structs in parentheses with named
fields, tuples in parentheses, lists in brackets, enum variants by name, and `//`
comments.

## Courses

A course lives in `assets/courses/<name>.course.ron`. The training course:

```ron
// Every Step 1 move once: gap, low wall, beam to slide under, step up, and a
// 3.1 m drop that needs a brace (hold S/↓ before landing).
(
    name: "Training",
    spawn: (1.0, 0.0),
    finish_x: 80.0,
    pieces: [
        Ground(x0: 0.0, x1: 20.0, top: 0.0),
        // gap 20.0 .. 22.5
        Ground(x0: 22.5, x1: 50.0, top: 0.0),
        Wall(x0: 30.0, x1: 30.6, top: 0.7),
        LowBeam(x0: 38.0, x1: 40.5, bottom: 1.0, thickness: 0.4),
        Ground(x0: 50.0, x1: 60.0, top: 0.6),
        Ground(x0: 60.0, x1: 85.0, top: -2.5),
    ],
)
```

| Field | Type | Meaning |
|---|---|---|
| `name` | string | shown in the HUD; not part of the fingerprint |
| `spawn` | `(x, y)` | where the feet start, m |
| `finish_x` | number | crossing this x finishes the run |
| `pieces` | list | the course, see below |
| `seed` | integer, optional | for random hazards (Step 3); default 0 |
| `kill_y` | number, optional | falling below this y ends the run; default −6.0 |
| `params` | `Params`, optional | the body's numbers; default `Params::EARTH`; any subset of fields |

Pieces, in the lane's coordinates (x along the course, y up, meters):

| Piece | Fields | Solid region |
|---|---|---|
| `Ground` | `x0`, `x1`, `top` | from `x0` to `x1`, from the kill plane up to `top` |
| `Wall` | `x0`, `x1`, `top` | the same; a separate kind for editors and the table |
| `LowBeam` | `x0`, `x1`, `bottom`, `thickness` | from `bottom` to `bottom + thickness` |

Gaps are not pieces: a gap is any stretch with no ground. Pieces may touch and overlap.

A course is validated when it is loaded (Chapter 3). It is rejected if a number is not
finite, a field of `params` fails `Params::check` (lengths, speeds and gravity must be
positive, the rest zero or more, `slide_height` at most `body_height`,
`stumble_speed_factor` at most 1, and `jump_buffer_ticks`, `slide_ticks` and
`stumble_ticks` at least 1), a piece has `x1 <= x0`, a beam has no thickness, the
finish is not ahead of the spawn, `kill_y` is not below the spawn, the body at the
spawn overlaps a piece, or the spawn doesn't stand on a surface.

The **fingerprint** of a course is a stable 64-bit hash of everything that affects a
run: seed, spawn, finish, kill plane, every field of `params` and every piece, in order.
The name is left out, so renaming a course keeps its tapes valid.

## Tapes

A tape is a run as its list of input changes (Chapter 5). `cc-game --record` and
`cc-cli autopilot --out` write it, one change per line (the start and the end of the
training course's tape):

```ron
(
    course: 1464760254159373225,
    changes: [
        (0, 2),
        (369, 6),
        (370, 2),
        (421, 10),
        (471, 2),
        // ...
        (1160, 2),
    ],
)
```

- `course` is the fingerprint of the course the tape was recorded on. Replaying on a
  course with another fingerprint is an error.
- `changes` is a list of `(tick, buttons)` pairs: from that tick on, hold those
  buttons. Ticks increase strictly; the first change is at tick 0.
- `buttons` is a bitmask:

| Bit | Value | Button | Keys |
|---|---|---|---|
| 0 | 1 | LEFT | A, ← |
| 1 | 2 | RIGHT | D, → |
| 2 | 4 | JUMP | W, ↑, Space |
| 3 | 8 | DOWN | S, ↓ |
| 4 | 16 | GRAB_L | Q |
| 5 | 32 | GRAB_R | E |

So `(369, 6)` means "from tick 369, hold RIGHT and JUMP", and `(370, 2)` "from tick
370, hold RIGHT only": a one-tick press of the jump button. Presses are not stored. The
simulator derives them from consecutive masks.

## Golden files

A golden file pairs a tape with the exact result it must reproduce. They live in
`crates/cc-sim/tests/golden/`, one per course, and are written by
`cc-cli golden --write`:

```ron
(
    course_file: "training.course.ron",
    expected: (
        outcome: Finished,
        ticks: 1406,
        final_hash: 5857112309105118899,
    ),
    tape: (
        course: 1464760254159373225,
        changes: [(0, 2), (369, 6), (370, 2), (421, 10), (471, 2), (506, 6), (507, 2), (558, 10), (608, 2), (672, 10), (673, 2), (864, 6), (865, 2), (916, 10), (944, 2), (1066, 10), (1160, 2)],
    ),
)
```

| Field | Meaning |
|---|---|
| `course_file` | the course's file name in `assets/courses/` |
| `expected.outcome` | `Finished`, `Fell` or `TimedOut` |
| `expected.ticks` | ticks until the run ended |
| `expected.final_hash` | stable hash of the final `SimState` |
| `tape` | the tape, as above |

`cargo test` (the `golden` test of `cc-sim`) and `cc-cli golden` replay every file and
require all three expected fields to match. The game's tests replay them through Bevy's
fixed-step schedule (Chapter 7). `cc-game --tape` accepts a golden file directly.
