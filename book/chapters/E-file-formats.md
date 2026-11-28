# Appendix E · File Formats

> [!NOTE]
> This appendix covers the formats of the whole project, Steps 0–10: courses, tapes,
> golden files, share links, stored best runs, saved courses, the character's glTF
> file, the server's messages and database (Step 9), and the shot lists, the slicer's
> input and its courses (Step 10).

Courses, tapes and golden files are RON (Rusty Object Notation), read and written with
the `ron` crate through `serde`. RON looks like Rust literals: structs in parentheses
with named fields, tuples in parentheses, lists in brackets, enum variants by name, and
`//` comments.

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
| `seed` | integer, optional | when cannonballs are fired (Step 3); default 0 |
| `kill_y` | number, optional | falling below this y ends the run; default −6.0 |
| `params` | `Params`, optional | the body's numbers; default `Params::EARTH`; any subset of fields |

Pieces, in the lane's coordinates (x along the course, y up, meters):

| Piece | Fields | Solid region |
|---|---|---|
| `Ground` | `x0`, `x1`, `top` | from `x0` to `x1`, from the kill plane up to `top` |
| `Wall` | `x0`, `x1`, `top` | the same; a separate kind for editors and the table |
| `LowBeam` | `x0`, `x1`, `bottom`, `thickness` | from `bottom` to `bottom + thickness` |
| `WarpedWall` | `x0`, `x1`, `top` | as `Wall`; its face at `x0` turns a run into a wall run |
| `Bars` | `x0`, `y`, `spacing`, `count` | none: `count` bars at height `y`, `spacing` apart from `x0` on |
| `Rope` | `x`, `top`, `length` | none: a rope hanging `length` m from (`x`, `top`) |
| `Trampoline` | `x0`, `x1`, `top`, `restitution` | as `Ground`; its top is a bed that returns `restitution` of the landing speed |
| `Cannon` | `x`, `y`, `radius`, `speed`, `every_ticks`, `range` | none: it stands beside the lane; its balls fly in it |

Gaps are not pieces: a gap is any stretch with no ground. Pieces may touch and overlap.

The last five pieces came with Step 3 (Chapters 10 to 12). These lines from the
Step 3 courses in `assets/courses/` show one of each:

```ron
WarpedWall(x0: 30.0, x1: 33.0, top: 4.0),                  // warped
Bars(x0: 21.0, y: 2.6, spacing: 0.75, count: 6),           // bars
Rope(x: 23.0, top: 7.2, length: 4.5),                      // rope
Trampoline(x0: 4.0, x1: 14.0, top: 0.0, restitution: 0.8), // bounce
Cannon(x: 40.0, y: 0.3, radius: 0.25, speed: 8.0, every_ticks: 360, range: 32.0),
```

A bar with `count: 1` is a single bar to swing from, and two bars far apart make a lache
(the `bars` course has monkey bars and then a lache). A cannon fires toward the start:
ball `k` leaves (`x`, `y`) at tick `k × every_ticks` plus a delay of up to half a
period, and flies at `speed` m/s until it has covered `range` m. The delays come from
the course's `seed`: each cannon gets its own SplitMix64 stream from the seed and the
cannon's index, so the same seed always fires the same balls, and a reseeded course is a
different course (Chapter 12). The `cannons` course sets `seed: 7`.

A course is validated when it is loaded (Chapter 3). It is rejected if a number is not
finite, a field of `params` fails `Params::check` (gravity, the body's dimensions, the
main speeds and accelerations, `swing_length` and a few factors must be positive, and
the rest, `arm_reach` and the minimum speeds among them, zero or more; `slide_height`
at most `body_height`, `stumble_speed_factor` at most 1, `max_swing_angle` less than a
quarter turn, `bounce_min_speed` at most `bounce_max_speed`, and `jump_buffer_ticks`,
`slide_ticks`, `stumble_ticks` and `grab_buffer_ticks` at least 1), a piece breaks a
rule of its kind, the finish is not ahead of the spawn, `kill_y` is not below the
spawn, the course has more than 65,535 bars and ropes, the body at the spawn overlaps a
piece, or the spawn doesn't stand on a surface. The rules of the pieces: `x1` greater than `x0` for every
piece that has both; a beam's `thickness` positive; bars need a `count` of at least 1
and, if there is more than one, a positive `spacing`; a rope's `length` positive; a
trampoline's `restitution` between 0 and 1; and a cannon's `radius`, `speed` and `range`
positive, with `every_ticks` at least 2.

The **fingerprint** of a course is a stable 64-bit hash of everything that affects a
run: seed, spawn, finish, kill plane, every field of `params` and every piece, in order.
The name is left out, so renaming a course keeps its tapes valid.

## Tapes

A tape is a run as its list of input changes (Chapter 5). `cc-game --record` and
`cc-cli autopilot --out` write it, one change per line (the start and the end of the
training course's tape):

```ron
(
    course: 13168240218446304794,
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
simulator derives them from consecutive masks. The hands appear in the tapes of Step 3:
on the `bars` course, 34 is RIGHT with E held, 18 RIGHT with Q, and 50 both hands.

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
        final_hash: 332726385450833587,
    ),
    tape: (
        course: 13168240218446304794,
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

## Share links

A share link (Step 4, Chapter 13) is a query string, alone or after any address:

```text
?course=training&tape=ARoWgdm1_L62AALxAgYBAjMKMgIjBgECMwoyAkAKAQK_AQYBAjMKHAJ6Cl4C
?custom=<course>&tape=<tape>
```

| Key | Value |
|---|---|
| `course` | a built-in course's name: 1 to 32 of `a-z 0-9 _ -`, never a path |
| `custom` | a whole course: compact RON with an empty name and without `params` if they are `Params::EARTH`, deflated (at most 64 KiB inflated), base64url |
| `tape` | optional: a binary tape, base64url |

A link has exactly one of `course` and `custom`. Other keys and a `#fragment` are
ignored. Base64url is the URL-safe alphabet `A-Z a-z 0-9 - _` with no `=` padding.

The binary tape, version 1:

| Bytes | Field |
|---|---|
| 1 | format: `1` |
| 8 | the course's fingerprint, little-endian `u64` |
| rest | for each change: ticks since the previous change (the first: its tick, 0), then the buttons; both LEB128 varints |

A varint holds seven bits per byte, low bits first, with the high bit set on every byte
except the last; a `u32` takes at most five bytes. The training run above is 45 bytes:
`01`, the fingerprint `1a 16 81 d9 b5 fc be b6`, then `00 02` (tick 0: RIGHT),
`f1 02 06` (369 ticks later: RIGHT and JUMP), `01 02` (one tick later: RIGHT), and so
on.

A decoded tape must pass `Tape::check`: the first change at tick 0, ticks strictly
increasing, no change repeating the previous buttons, only the six known buttons. A
tape that passes is still replayed before its time is believed.

## Stored best runs

The game keeps your best run on each course (Chapter 13). The value is a tape in the
link's text form (base64url of the binary tape), under a key made from the course's
fingerprint, `cc-best-<16 hex digits>`:

- natively, one file with that name in `~/.conquer-course/`;
- in a browser, a `localStorage` entry with that key.

A stored run is decoded, checked against the course and replayed like a link's; one
that fails or doesn't finish is ignored.

## Saved courses

The World Editor's "Save" (Step 6, Chapter 16) writes the course as RON, the course
format above (with `params` left out when they are `Params::EARTH`), to
`~/.conquer-course/courses/<fingerprint>.course.ron`, with the fingerprint as 16 hex
digits. `cc-game --course` and `cc-cli` accept the path. In a browser the course is
kept in the address bar instead, as a `custom=` share link; with `--fresh` nothing is
saved.

## The character

`assets/characters/runner.glb` (Step 8, Chapter 20) is a binary glTF 2.0 file written
by `cc-rig` from `Params::EARTH`. It is generated, not edited: `cargo run -p cc-cli --
rig` checks the committed bytes against the builder and `rig --write` rewrites them.
The game compiles it in and loads it from `embedded://cc_game/runner.glb`.

| Part | Content |
|---|---|
| scene 0 | node `Runner`, with children `Body` (the mesh) and `Hips` (the skeleton) |
| nodes | one per joint, named as `cc_rig::Bone::name` (`Hips`, `UpperArm.L`, `Grip.R`, ...), with its offset from its parent as translation and no rotation |
| mesh `Body` | four primitives, one per material (`Gi`, `Red`, `Skin`, `Dark`): `POSITION`, `NORMAL`, `JOINTS_0` (unsigned short), `WEIGHTS_0` (one joint at 1 per vertex), 16-bit indices |
| skin `Runner` | the 16 joints in `Bone::ALL` order; inverse bind matrices that translate by minus each joint's rest position |
| animations | 11, in `Clip::ALL` order and named as `Clip::name`; each 1 s long, with a `LINEAR` rotation curve per animated joint (all but the grips) and a translation curve for `Hips`, on the clip's key times |

A replacement character (a model made in Blender, say) must keep the joint names, the
grips at `arm_reach` from the shoulders and the shoulders at `shoulder_height`; its
clips, if any, must be in the same order with the same names.

## The server's messages

The game and `cc-server` exchange JSON (Step 9, Chapter 21); the types are in
`cc_share::api`, used by both. A tape is always the text of a share link's `tape=`
(`encode_tape`), a course the text of `custom=` (`encode_course`, with no name), and a
64-bit number (a hash, a fingerprint used as an id) is 16 lowercase hex digits, because
a browser reads JSON numbers as `f64`.

| Message | Fields |
|---|---|
| `NewPlayer` | `name` (word-word-number), `token` (32 hex digits; keep it secret) |
| `RunSubmission` | `token`, `tape`, `ticks`, `hash`: the result the player's game computed |
| `RunAccepted` | `course` (id), `ticks`, `improved`, `best`, `rank` (all time), `runs_left` |
| `CourseSubmission` | `token`, `course`, `proof` (a tape that finishes it) |
| `CourseAccepted` | `id`, `proof_ticks`, `courses_left` |
| `CourseInfo` | `id`, `course`, `author` (or null), `listed`, `keeper`, `players`, `best_ticks`, `expires_in_days` (null for a keeper) |
| `Board` | `course` (id), `period` (`all` or `week`), `rows` |
| `Row` | `rank`, `name`, `ticks`, `tape` |
| `Quota` | `runs`, `courses`, each a `Left`: `left`, `of` |
| `Refusal` | `error`: a sentence for the player |

A real answer to a ranked run:

```text
{"course":"b6befcb5d981161a","ticks":1406,"improved":true,"best":1406,"rank":1,
 "runs_left":{"left":29,"of":30}}
```

## The server's database

One SQLite file (`--db`), created on the first start, in WAL mode. Times are Unix
seconds, UTC; a day is `floor(time / 86400)`, and a week starts on Monday,
`floor((day + 3) / 7)`.

| Table | Columns | Notes |
|---|---|---|
| `players` | `id`, `name`, `token_hash`, `created`, `last_seen` | name from the word lists; SHA-256 of the token, hex |
| `courses` | `id`, `data`, `proof`, `author`, `created`, `last_played`, `listed` | id = fingerprint; data = `encode_course`; proof = `encode_tape` |
| `runs` | `id`, `course`, `player`, `week`, `ticks`, `hash`, `tape`, `submitted` | one row per course, player and week: the best of that week |
| `quota` | `day`, `player`, `action`, `used` | `action` is `run` or `course` |

No address and no free text is stored. The schema is `SCHEMA` in
`crates/cc-server/src/db.rs`, and Chapter 21 prints it.

## Shot lists

A film's shot list (Step 10, Chapter 22) is RON: a list of shots, each from a tick of
the run on. `zoom` is reached at its tick and eased (smoothstep) from the zoom before;
`view` (`Side` or `FirstPerson`) and `time` (`Morning`, `Noon`, `GoldenHour`, `Dusk`)
are cuts. Every field but `tick` is optional (`Some(...)` in RON).

```ron
[
    (tick: 0, zoom: Some(0.45), time: Some(GoldenHour)),
    (tick: 560, view: Some(FirstPerson)),
    (tick: 1000, view: Some(Side), zoom: Some(1.2), time: Some(Dusk)),
]
```

`assets/films/bars.shots.ron` is a complete example. A film's frames are
`frame_00000.png`, `frame_00001.png`, ... in the `--film` directory.

## The slicer's input

`cc-cli slice` reads an answer of the Overpass API in JSON (`[out:json]`) with
geometry inlined (`out geom;`). It uses the `elements` of `type` `way` that have a
`building` tag and a closed `geometry` (a list of `lat`, `lon`, first equal to last),
and of their tags only `height` (meters; `'` or `ft` for feet) and `building:levels`
(three meters each). Everything else is skipped. The data is © OpenStreetMap
contributors under the ODbL; the repository keeps none, only a made-up block for tests
(`crates/cc-slice/tests/data/block.overpass.json`).

## Sliced courses

A course written by `cc-cli slice --out` is an ordinary course file (above) of `Ground`
pieces, one per roof, spawn at `(1.0, 0.0)` on the first roof, finish half a meter
before the end of the last, kill plane 4 m below the lowest roof, positions rounded to
centimeters. Its name and a comment header carry the attribution the data requires:

```ron
// Sliced by `cc-cli slice` (Step 10) from OpenStreetMap data,
// (c) OpenStreetMap contributors, Open Database License 1.0:
// https://www.openstreetmap.org/copyright
// Line 0.000000,-0.000018 to 0.000000,0.000908, scale 1:2.
(
    name: "Rooftops (c) OpenStreetMap contributors",
```
