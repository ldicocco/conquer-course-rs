# Chapter 5 · Same Keys, Same Bits

A referee that is right most of the time is not a referee. Ghosts race you by replaying
someone's inputs, and if the replay drifts by a millimeter at the first jump, the ghost
lands in a pit the original run cleared. The server of Step 9 accepts a leaderboard
time only if replaying the submitted inputs reproduces it, so if the server's machine
disagrees with the player's browser in the last bit of one multiplication, an honest
run is rejected as a cheat. The solver of Step 5 proves a course can be cleared by
finding a sequence of inputs, which is only a proof if that sequence clears it again
when the player is shown it.

All of these depend on one property: **the same inputs on the same course give the same
run, bit for bit**. This chapter is about how the project gets that property, how it
checks that it still holds after every change, and how it checks that the bits are not
only repeatable but also *right*, by comparing the simulator with the physics
textbook.

**In this chapter you will learn:**

- what IEEE 754 guarantees for `f32` and what it doesn't, and how a lint keeps the
  simulator inside the guaranteed part;
- why the project hashes states with its own FNV-1a hasher instead of `std::hash`;
- what a tape is, why it stores input *changes*, and how `replay` reproduces a run;
- how golden files freeze the simulator's behavior, and when it is right to rewrite
  them;
- how the textbook check works: the exact error of semi-implicit Euler for a jump, and
  bounds that explain every centimeter of it.

## Three kinds of "the same"

*Bevy Beyond Games*, Volume 2, Chapter 11 sorts reproducibility into levels: on one
machine, across platforms, and across versions of the engine and the compiler, which it
calls not achievable for a physics engine. For a referee written from scratch, a
slightly different split is more useful:

1. **Within one process**: run the same thing twice, get the same result. This fails
   with uninitialized memory, iteration over hash maps with random seeds, threads
   racing, or anything that reads the clock.
2. **Across builds on one machine**: a new compile of the same source gives the same
   result. This fails if the compiler is allowed to reorder floating-point operations
   or fuse them, or if a dependency changes.
3. **Across platforms**: the same source on another OS or processor gives the same
   result. This fails wherever the platform's math library is involved.

The project needs all three: the player's browser (WebAssembly, Step 4), the developer's
Mac and the Linux server have to agree. The simulator is written so that all three hold
by construction, and the tests check what can be checked on one machine.

## What `f32` guarantees

IEEE 754 requires the basic operations (addition, subtraction, multiplication,
division and square root) to be **correctly rounded**: the result is the exact
mathematical result rounded to the nearest representable `f32`. There is exactly one
right answer, and every conforming processor gives it. x86-64 (with SSE, which Rust
always uses), ARM64 and WebAssembly all conform for these operations, so `a * b + c`
gives the same bits on all of them.

That guarantee has three holes that matter in practice:

- **Transcendental functions are not covered.** `sin`, `cos`, `exp`, `ln`, `powf`,
  `atan2` and `hypot` are only required to be close, and Rust's `std` implements them
  by calling the platform's math library. macOS, glibc, musl, Windows and the
  WebAssembly runtime each have their own, and they differ in the last bit for some
  inputs. *Bevy Beyond Games*, Volume 2, Chapter 11 measured exactly this between
  macOS and the `libm` crate.
- **Fused multiply-add** computes `a * b + c` with a single rounding instead of two. It
  gives a slightly different (more precise) result, and not every target has it in
  hardware. Rust never fuses operations on its own, but `f32::mul_add` asks for it
  explicitly.
- **NaN payloads** can differ between platforms. This doesn't matter as long as no NaN
  ever appears, which is one more reason why course validation rejects non-finite
  numbers (Chapter 3).

So the rule for `cc-sim` is: only `+ - * /` and `sqrt` on `f32`, plus comparisons,
`min`, `max` and `abs`, which are exact. When the rope of Step 3 needed `sin` for its
pendulum, it took it from the `libm` crate, a pure-Rust port of musl's math library
that gives the same bits everywhere, because it is made of nothing but correctly rounded
arithmetic and integer operations on the bits (Chapter 11).

## A lint that remembers the rule

Rules that live in people's heads are forgotten the first time someone is in a hurry.
This one lives in `clippy.toml` at the root of the workspace:

```toml
# Determinism: std's transcendental functions call the platform's math library,
# which differs in the last bits between macOS, Linux, Windows and wasm.
# cc-sim must use the `libm` crate for these (Plan, section 2).
disallowed-methods = [
    { path = "f32::sin", reason = "use libm::sinf (determinism)" },
    { path = "f32::cos", reason = "use libm::cosf (determinism)" },
    { path = "f32::tan", reason = "use libm::tanf (determinism)" },
    { path = "f32::atan2", reason = "use libm::atan2f (determinism)" },
    { path = "f32::powf", reason = "use libm::powf (determinism)" },
    { path = "f32::exp", reason = "use libm::expf (determinism)" },
    { path = "f32::ln", reason = "use libm::logf (determinism)" },
    { path = "f32::hypot", reason = "use libm::hypotf (determinism)" },
    { path = "f32::mul_add", reason = "fused multiply-add is not available everywhere; write a * b + c" },
]
```

Clippy's `disallowed_methods` lint turns any call to these methods into a warning with
the given reason, and the project's rule is that clippy must be warning-free. To check
that the lint really fires (a misspelled path in `clippy.toml` is silently ignored), a
throwaway line `x.sin()` was appended to `cc-sim`'s `lib.rs` and removed again right
after clippy ran:

```text
warning: use of a disallowed method `f32::sin`
   = note: use libm::sinf (determinism)
```

`clippy.toml` applies to the whole workspace, including the Bevy game, where the view's
smoothing uses `exp`. Those calls draw pictures and never feed back into a run, so
`cc-game` allows the lint explicitly at crate level, with a comment explaining why
(Chapter 7). The allow must never appear in `cc-sim`.

The other sources of nondeterminism are excluded by the shape of the code rather than
by a lint: `cc-sim` depends on nothing but `serde` and `libm`, contains no `HashMap`,
reads no clock and spawns no threads. Until Step 3 it had no random numbers either.
The cannonballs of Step 3 take theirs from a generator seeded by the course's `seed`,
which was part of the fingerprint from the start (Chapter 12; see also *Bevy Beyond
Games*, Volume 2, Chapter 2, on random streams that stay reproducible).

## A hash that stays the same

To compare two runs cheaply, compare hashes of their final states. That needs a hash
that is itself reproducible, and Rust's standard hashing is designed not to be: a
`HashMap` seeds its hasher randomly per process to resist denial-of-service attacks,
and even `DefaultHasher::new()`, which is not randomized, makes no promise that its
output stays the same across Rust releases. A golden file written today with one would
fail after a toolchain update.

The project uses 64-bit FNV-1a, a tiny, well-known hash with published test vectors.
It is in `crates/cc-sim/src/hash.rs`:

```rust
const OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const PRIME: u64 = 0x0000_0100_0000_01b3;

#[derive(Clone, Copy, Debug)]
pub struct StableHasher(u64);

impl Default for StableHasher {
    fn default() -> Self {
        Self(OFFSET)
    }
}

impl StableHasher {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn bytes(&mut self, bytes: &[u8]) -> &mut Self {
        for &b in bytes {
            self.0 ^= u64::from(b);
            self.0 = self.0.wrapping_mul(PRIME);
        }
        self
    }

    pub fn u8(&mut self, v: u8) -> &mut Self {
        self.bytes(&[v])
    }

    pub fn u16(&mut self, v: u16) -> &mut Self {
        self.bytes(&v.to_le_bytes())
    }

    pub fn u32(&mut self, v: u32) -> &mut Self {
        self.bytes(&v.to_le_bytes())
    }

    pub fn u64(&mut self, v: u64) -> &mut Self {
        self.bytes(&v.to_le_bytes())
    }

    pub fn f32(&mut self, v: f32) -> &mut Self {
        self.u32(v.to_bits())
    }

    pub fn finish(&self) -> u64 {
        self.0
    }
}
```

FNV-1a processes one byte at a time: XOR the byte into the state, multiply by a prime.
It is not cryptographic, and nothing uses it as if it were: the server of Step 9
compares hashes it computed itself, and keeps its one secret as a SHA-256 hash
(Chapter 21). For detecting *accidental* differences FNV-1a is all you need: any
change to any bit of any field changes the result with overwhelming probability.

Integers are written as little-endian bytes, so the hash is the same on big-endian
machines. Floats are written as their bit patterns, so two values hash alike only if
every bit agrees: `0.0` and `-0.0` compare equal, but they hash differently, as they
should. Two tests pin this down. The first checks the published FNV-1a reference
values, so a typo in a constant can't slip through; the second checks the sign of zero:

```rust
fn known_vectors() {
    // Reference values of 64-bit FNV-1a.
    assert_eq!(StableHasher::new().finish(), 0xcbf2_9ce4_8422_2325);
    assert_eq!(
        StableHasher::new().bytes(b"a").finish(),
        0xaf63_dc4c_8601_ec8c
    );
    assert_eq!(
        StableHasher::new().bytes(b"foobar").finish(),
        0x8594_4171_f739_67e8
    );
}
```

```rust
fn floats_hash_by_bits() {
    let a = StableHasher::new().f32(0.0).finish();
    let b = StableHasher::new().f32(-0.0).finish();
    assert_ne!(a, b);
}
```

The state hash writes every field of `SimState`, in a fixed order, including the data
inside the mode (a private `Mode::hash_into` writes a tag byte, then the variant's
fields) and the events of the last tick:

```rust
/// A stable hash of the whole state, field by field.
pub fn hash(&self) -> u64 {
    let mut h = StableHasher::new();
    h.u32(self.tick)
        .f32(self.x)
        .f32(self.y)
        .f32(self.vx)
        .f32(self.vy)
        .u8(self.facing.cast_unsigned());
    self.mode.hash_into(&mut h);
    h.u16(self.prev_input.0)
        .u8(self.coyote)
        .u8(self.jump_buffer)
        .u8(self.grab_buffer[0])
        .u8(self.grab_buffer[1])
        .u8(u8::from(self.bracing))
        .u16(self.events.0);
    h.finish()
}
```

Writing the fields by hand instead of deriving `Hash` keeps the format under control:
adding a field to `SimState` doesn't change the hash until someone decides to add it
here, and then every golden file changes at once, visibly. Step 3 did exactly that
with `grab_buffer` (Chapter 10).

## Tapes

A run is fully described by its course and its inputs. Positions, velocities and events
can all be recomputed. The record of a run is therefore a **tape**: the held-button mask
of every tick. Storing one `u16` per tick would take 240 bytes per second, which is
already small. But inputs change rarely: the autopilot's 11.7 s run on the training
course needs 17 entries, one for the start and one for each of 16 changes. So a tape
stores only the changes, from `crates/cc-sim/src/tape.rs`:

```rust
/// The inputs of a run, run-length encoded: `(tick, input)` means "from this tick on,
/// hold `input`". Ticks are strictly increasing; the first change is at tick 0.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tape {
    /// [`crate::Course::fingerprint`] of the course the tape was recorded on.
    pub course: u64,
    pub changes: Vec<(u32, Input)>,
}
```

The `course` field ties the tape to its course's fingerprint (Chapter 3). The
operations:

```rust
impl Tape {
    pub fn new(course_fingerprint: u64) -> Tape {
        Tape {
            course: course_fingerprint,
            changes: vec![(0, Input::NONE)],
        }
    }

    /// Append the input held at `tick`. Ticks must be recorded in order.
    pub fn record(&mut self, tick: u32, input: Input) {
        match self.changes.last_mut() {
            Some((_, last)) if *last == input => {}
            Some((t, last)) if *t == tick => {
                *last = input;
                // Recorded twice in one tick, the input may be back to the one before:
                // then this tick changes nothing, and `check` would refuse the repeat.
                if let [.., (_, before), (_, now)] = self.changes[..]
                    && before == now
                {
                    self.changes.pop();
                }
            }
            Some(&mut (t, _)) => {
                assert!(tick > t, "tape ticks must increase: {tick} after {t}");
                self.changes.push((tick, input));
            }
            None => self.changes.push((tick, input)),
        }
    }

    /// The input held at `tick`.
    pub fn input_at(&self, tick: u32) -> Input {
        match self.changes.binary_search_by_key(&tick, |&(t, _)| t) {
            Ok(i) => self.changes[i].1,
            Err(0) => Input::NONE,
            Err(i) => self.changes[i - 1].1,
        }
    }

    /// Check what [`Tape::record`] guarantees, for a tape that came from outside (a
    /// file, a share link, a submitted run): the first change is at tick 0, ticks
    /// strictly increase, no change repeats the input before it, and only known
    /// buttons are held.
    pub fn check(&self) -> Result<(), BadTape> {
        if self.changes.first().is_none_or(|&(tick, _)| tick != 0) {
            return Err(BadTape::NoStart);
        }
        // `index` is the position of the second change of each pair.
        for (index, &[(t0, a), (t1, b)]) in (1..).zip(self.changes.array_windows()) {
            if t1 <= t0 {
                return Err(BadTape::TicksOutOfOrder { index });
            }
            if a == b {
                return Err(BadTape::Repeated { index });
            }
        }
        match self
            .changes
            .iter()
            .position(|&(_, input)| input.0 & !Input::ALL.0 != 0)
        {
            Some(index) => Err(BadTape::UnknownButton { index }),
            None => Ok(()),
        }
    }

    /// Drop the changes at or after `end`: a replay that ends at tick `end` never
    /// reads them (the last step is tick `end - 1`). The first change always stays.
    pub fn truncate(&mut self, end: u32) {
        let kept = self.changes.partition_point(|&(tick, _)| tick < end);
        self.changes.truncate(kept.max(1));
    }

    /// Number of presses of any button (rising edges): a rough measure of how busy a
    /// run is.
    pub fn presses(&self) -> usize {
        let held = self.changes.iter().map(|&(_, input)| input);
        let before = iter::once(Input::NONE).chain(held.clone());
        held.zip(before)
            .map(|(now, prev)| now.pressed_since(prev).0.count_ones() as usize)
            .sum()
    }
}
```

`new` starts with `NONE` held at tick 0, so every tape has an entry there. `record`
appends a change only when the input differs from the last one. If two inputs are
recorded for the same tick, the later one replaces the earlier, which keeps the
invariant that ticks strictly increase; that is why the autopilot's first input, RIGHT
at tick 0, replaces the `NONE`. `input_at` finds the input held at any tick with a
binary search. `presses` counts rising edges of any button, a rough measure of how busy
a run is: the autopilot's training run has 9. It zips each input with the one held
before it (`NONE` before the first) and counts the buttons that went down, so a change
that only lets go counts nothing. `check` came with Step 4: it verifies what `record`
guarantees for a tape that arrives from outside (a file, a share link, a submitted
run), and Chapter 13 explains it.

Here is that run's tape, as stored in its golden file (the numbers are bitmasks: 2 is
RIGHT, 6 is RIGHT|JUMP, 10 is RIGHT|DOWN):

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

Seventeen pairs describe the whole run: start running at tick 0, jump the gap at 369,
jump the wall at 506, slide at 672 and jump onto the step at 864. The descent of each
jump is braced (421 to 471, 558 to 608 and 916 to 944), because the autopilot holds
DOWN whenever it falls, which is harmless on a soft landing. The last brace is the one
that matters: for the drop off the step, from 1066 to the landing at 1160.

A tape's tick is the tick an input is held *during*: `(369, 6)` means RIGHT|JUMP is held
for the step that starts at tick 369. That step leaves the state at tick 370, and a
trace (Chapter 6) prints the state after each step, so the same jump shows up there on
tick 370. This book gives tape ticks when it talks about presses, and says "trace
tick" when it quotes a trace.

### Replay and its summary

`replay` runs a tape from the spawn and reports what happened:

```rust
/// Replay a tape from the spawn until the run ends or `max_ticks` have passed.
pub fn replay(
    track: &Track,
    tape: &Tape,
    max_ticks: u32,
) -> Result<(SimState, RunSummary), WrongCourse> {
    if tape.course != track.fingerprint {
        return Err(WrongCourse {
            tape: tape.course,
            course: track.fingerprint,
        });
    }
    let mut s = SimState::spawn(track);
    let mut changes = tape.changes.iter().peekable();
    let mut input = Input::NONE;
    while !s.mode.is_final() && s.tick < max_ticks {
        // Walk the changes with a cursor instead of a binary search per tick.
        while let Some(&(_, held)) = changes.next_if(|&&(t, _)| t <= s.tick) {
            input = held;
        }
        step(track, &mut s, input);
    }
    let summary = summarize(&s);
    Ok((s, summary))
}
```

It first refuses a tape recorded on another course. Then it walks the changes with a
cursor instead of calling `input_at` every tick, because the changes are visited in
order anyway: `Peekable::next_if` takes the next change only once its tick has come. It
stops when the run ends or after `max_ticks`, so a tape that never reaches the finish
can't loop forever.

The result is a summary of three values that together identify a run:

```rust
pub enum Outcome {
    Finished,
    Fell,
    /// Still running when the tick limit was reached.
    TimedOut,
}

/// What a replay produced. Golden files and the server compare all three fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunSummary {
    pub outcome: Outcome,
    pub ticks: u32,
    pub final_hash: u64,
}
```

```rust
/// The summary of a run in its current state. A run that has not ended counts as
/// `TimedOut`.
pub fn summarize(s: &SimState) -> RunSummary {
    let outcome = match s.mode {
        Mode::Finished => Outcome::Finished,
        Mode::Fallen => Outcome::Fell,
        _ => Outcome::TimedOut,
    };
    RunSummary {
        outcome,
        ticks: s.tick,
        final_hash: s.hash(),
    }
}
```

`summarize` was factored out of `replay` in Step 2, when the game needed to build the
same summary from its own live run (Chapter 7). Two places building "the same" summary
by copy-paste would eventually disagree about what `TimedOut` means.

![A tape records the held inputs of a run; a golden file adds the summary the tape must reproduce, and every test run replays the tape from the spawn and compares the two summaries.](../images/ch05-tape-flow.svg)

## Golden files

A **golden file** is a tape together with the summary it must reproduce:

```rust
/// A golden file: a tape and the result it must reproduce, bit for bit. Written by
/// `cc-cli golden --write`, checked by `cargo test` and `cc-cli golden`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Golden {
    /// Course file name in `assets/courses/`.
    pub course_file: String,
    pub expected: RunSummary,
    pub tape: Tape,
}
```

There is one per course that can be finished (the `broken` course of Chapter 17 has
none), in `crates/cc-sim/tests/golden/`, and `cargo test` replays all of them
(`crates/cc-sim/tests/golden.rs`):

```rust
fn golden_tapes_replay_exactly() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let dir = root.join("tests/golden");
    let mut paths: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.to_string_lossy().ends_with(".golden.ron"))
        .collect();
    paths.sort();
    for path in &paths {
        let golden: Golden =
            ron::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        // Recorded tapes obey what a tape from a link is checked for (Step 4).
        golden.tape.check().unwrap();
        let course_path = root.join("../../assets/courses").join(&golden.course_file);
        let text = std::fs::read_to_string(&course_path).unwrap();
        let course = Course::parse_with(&text, ron::from_str).unwrap();
        let track = Track::new(&course);
        let (_, got) = replay(&track, &golden.tape, 72_000).unwrap();
        assert_eq!(got, golden.expected, "{}", path.display());
    }
    let checked = paths.len();
    assert!(
        checked >= 8,
        "expected at least 8 golden files, found {checked}"
    );
}
```

The test collects the paths of the `.golden.ron` files, sorts them so that failures
always come in the same order, and replays each one. Before replaying, it runs the
tape through `Tape::check`, which proves that recorded tapes pass the checks a tape
from a share link must pass (Step 4). At the end it insists on at least eight files
(three until Step 3), so losing them by accident fails loudly instead of passing
vacuously. A second test makes sure a tape is rejected on the wrong course:

```rust
fn a_tape_is_rejected_on_another_course() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let golden: Golden = ron::from_str(
        &std::fs::read_to_string(root.join("tests/golden/training.golden.ron"))
            .unwrap(),
    )
    .unwrap();
    let text =
        std::fs::read_to_string(root.join("../../assets/courses/flat.course.ron"))
            .unwrap();
    let track = Track::new(&Course::parse_with(&text, ron::from_str).unwrap());
    assert!(replay(&track, &golden.tape, 72_000).is_err());
}
```

`cc-cli golden` does the same from the command line and prints the hashes:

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

The golden tapes are produced by the autopilot (Chapter 6) with `cc-cli golden
--write` (in `crates/cc-cli/src/main.rs`), which refuses to write a golden file for a
course the autopilot can't finish. The command walks the course files, not the golden
files, so when it checks, a course without a golden file is reported and skipped:

```rust
fn golden(write: bool) -> Result<ExitCode> {
    let mut names: Vec<String> = std::fs::read_dir(courses_dir())?
        .flatten()
        .filter_map(|e| {
            e.file_name()
                .to_str()?
                .strip_suffix(".course.ron")
                .map(str::to_owned)
        })
        .collect();
    names.sort();
    let mut failures = 0;
    for name in names {
        let course = load_course(&name)?;
        let track = Track::new(&course);
        let path = golden_dir().join(format!("{name}.golden.ron"));
        if write {
            let tape = autopilot::autopilot(&track, MAX_TICKS).tape;
            let (_, expected) = replay(&track, &tape, MAX_TICKS)?;
            if expected.outcome != Outcome::Finished {
                eprintln!(
                    "{name}: the autopilot does not finish ({expected:?}); \
                     no golden file written"
                );
                // A course nobody can finish (`broken`, Step 6) never had a golden
                // file; one that had a file left behind is a failure.
                if path.exists() {
                    failures += 1;
                }
                continue;
            }
            let golden = Golden {
                course_file: format!("{name}.course.ron"),
                expected,
                tape,
            };
            std::fs::write(
                &path,
                ron::ser::to_string_pretty(&golden, pretty())? + "\n",
            )?;
            println!(
                "{name}: wrote {} ({:.3} s)",
                path.display(),
                seconds(expected.ticks)
            );
        } else if !path.exists() {
            // A course nobody can finish (`broken`, Step 6) has no golden run.
            println!("{name}: no golden file");
        } else {
            let golden: Golden = ron::from_str(&std::fs::read_to_string(&path)?)?;
            let (_, got) = replay(&track, &golden.tape, MAX_TICKS)?;
            if got == golden.expected {
                println!(
                    "{name}: ok ({:?} in {:.3} s, hash {:016x})",
                    got.outcome,
                    seconds(got.ticks),
                    got.final_hash
                );
            } else {
                println!(
                    "{name}: MISMATCH\n  expected {:?}\n  got      {got:?}",
                    golden.expected
                );
                failures += 1;
            }
        }
    }
    Ok(if failures == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}
```

### What a golden failure means

A golden test that fails means the simulator now does something different with the
same inputs. There are exactly two possibilities:

- **The change was not intended.** Something nondeterministic crept in, or a refactor
  changed the order of operations, or a constant moved. That is a bug; fix it.
- **The change was intended.** The rules changed on purpose: the jump got stronger, a
  new phase was added to the tick. Then regenerate with `cc-cli golden --write`, say in
  the commit message *why* the behavior changed, and commit the new golden files
  together with the change.

The one thing never to do is regenerate golden files to make a failing test pass without
knowing which of the two cases you are in. The project's `CLAUDE.md` states this rule
explicitly, for human and machine contributors alike.

The golden files also serve other tests. Chapter 7 replays them through the Bevy game at
three different frame rates and through the keyboard path, and requires the same hashes.
A golden file is the definition of a run, so anything that claims to run the simulator
can be checked against it.

> [!NOTE]
> The golden tests run on one machine at a time. Agreement *across* platforms (the
> third level above) follows from the rules in this chapter, and since Step 4 it is
> *checked*: the golden files are replayed on WebAssembly too, and a run recorded in a
> browser replays natively to the golden hash (Chapter 13).

## Checking against the textbook

Determinism proves that the simulator gives the same answer every time. It doesn't
prove the answer is right. For that, `crates/cc-sim/tests/physics.rs` compares a running
jump with the projectile formulas every physics student knows. The measurement:

```rust
/// Run to top speed, jump, and measure (horizontal range, apex, airtime in ticks).
fn running_jump(track: &Track) -> (f32, f32, u32) {
    let mut s = SimState::spawn(track);
    while s.vx < track.params.run_speed {
        step(track, &mut s, Input::RIGHT);
    }
    step(track, &mut s, Input::RIGHT | Input::JUMP);
    assert!(s.events.has(Events::JUMPED));
    // Take-off is measured from the start of the jump tick.
    let x0 = s.x - s.vx / TICK_HZ as f32;
    let t0 = s.tick - 1;
    let mut apex = s.y;
    loop {
        step(track, &mut s, Input::RIGHT);
        apex = apex.max(s.y);
        if s.events.has(Events::LANDED) {
            return (s.x - x0, apex, s.tick - t0);
        }
    }
}
```

The runner reaches top speed, jumps, and the test measures the horizontal distance from
the start of the jump tick to the landing, the highest point, and the number of ticks
in the air. The comparison:

```rust
fn running_jump_matches_projectile_formula() {
    let p = Params::EARTH;
    let (range, apex, ticks) = running_jump(&flat_track(p));

    // Continuous: T = 2·v/g, range = vx·T, apex = v²/2g.
    let t = 2.0 * p.jump_speed / p.gravity;
    let exact_range = p.run_speed * t;
    let exact_apex = p.jump_apex();

    // Semi-implicit Euler with dt = 1/120 lands within a tick or so of the formula, and
    // its apex is lower by about v·dt/2. Both errors shrink as dt does.
    let dt = DT;
    assert!(
        (range - exact_range).abs() <= 1.5 * p.run_speed * dt,
        "range {range} vs {exact_range}"
    );
    assert!(
        apex <= exact_apex && exact_apex - apex <= p.jump_speed * dt,
        "apex {apex} vs {exact_apex}"
    );
    assert!(
        (ticks as f32 - t * TICK_HZ as f32).abs() <= 1.5,
        "airtime {ticks} ticks vs {}",
        t * TICK_HZ as f32
    );
}
```

The tolerances are not "small enough to pass". They come from the exact behavior of the
integrator, which is worth working out once.

### The exact error of a jump

With semi-implicit Euler (Chapter 4), a jump that starts with vertical speed $v$ updates
velocity first, then position. After $n$ ticks of length $\Delta t$:

$$v_n = v - n g \Delta t, \qquad y_n = \Delta t \sum_{k=1}^{n} v_k = n v \Delta t - g \Delta t^2 \frac{n(n+1)}{2}$$

Writing $t = n \Delta t$ for the elapsed time:

$$y_n = v t - \frac{g t^2}{2} - \frac{g \Delta t}{2} t = \left(v - \frac{g \Delta t}{2}\right) t - \frac{g t^2}{2}$$

The discrete jump lies *exactly* on a continuous parabola, the one with a slightly
smaller launch speed $v' = v - g \Delta t / 2$. Every error follows from that:

- **Airtime.** The continuous jump lasts $2v/g$. The equivalent parabola lasts
  $2v'/g = 2v/g - \Delta t$: exactly one tick less. With $v = 4.2$ m/s, that is
  $102.75 - 1 = 101.75$ ticks, and since a landing is detected on the first tick that
  would go below the ground, the simulated jump lands on tick **102**. The test allows
  1.5 ticks of difference from the continuous 102.75.
- **Apex.** The continuous apex is $v^2/2g = 0.8991$ m. The equivalent parabola peaks
  at $v'^2/2g = 0.8817$ m, lower by almost exactly $v \Delta t / 2 = 0.0175$ m. The
  sample nearest that peak, $n = 51$, is at 0.8817 m too. The test requires the
  simulated apex to be below the formula and within $v \Delta t = 0.035$ m of it.
- **Range.** Horizontal speed is constant at 7 m/s, so the range is
  $102 \times 7/120 = 5.95$ m against the formula's $5.994$ m: 4.4 cm short, within the
  test's allowance of $1.5\, v_x \Delta t = 8.75$ cm.

The trace of the autopilot's first jump on the training course shows the same numbers
in a real run. The jump starts on trace tick 370 (tape tick 369); trace tick 420 is its
51st tick, with the body at its highest point, and the landing comes on trace tick 471,
the 102nd:

```text
   370    3.083  20.162   0.034   7.000   4.118  Airborne                 RIGHT|JUMP     JUMPED
   420    3.500  23.079   0.882   7.000   0.031  Airborne                 RIGHT          -
   471    3.925  26.054   0.000   7.000   0.000  Running                  RIGHT|DOWN     LANDED
```

The vertical speed on the jump tick is already 4.118, not 4.2: one tick of gravity was
applied before the first move. Averaged over the jump, that early tick of gravity is
where the $g \Delta t / 2$ offset comes from.

The apex error is proportional to $\Delta t$, so it halves if the tick rate doubles.
The airtime and range errors also depend on where the landing falls between two ticks,
so they don't shrink smoothly, but they stay below one tick's worth, a bound that
halves with $\Delta t$ (Chapter 18 shows the range error at 43.9 mm at both 60 Hz and
120 Hz). At 120 Hz the errors are a few centimeters at most (1.7 cm on the apex,
4.4 cm on the range), smaller than anything a player can see, and they are *the same
every time*, so a course designed with the simulator is designed with its errors
included. Chapter 18 turns this computation into a Dojo lesson: the simulator jumps
4.4 cm short of the textbook, and here is exactly why.

### Scaling

A second test checks a proportion instead of a value: halving gravity should double
the range.

```rust
fn lower_gravity_jumps_farther_in_proportion() {
    // Halving g doubles airtime and range, as the formula says.
    let earth = running_jump(&flat_track(Params::EARTH)).0;
    let half = running_jump(&flat_track(Params {
        gravity: Params::EARTH.gravity / 2.0,
        ..Params::EARTH
    }))
    .0;
    let ratio = half / earth;
    assert!((ratio - 2.0).abs() < 0.03, "ratio {ratio}");
}
```

Proportions catch a different kind of bug: a formula that is right at Earth gravity by
coincidence (a constant tuned until the jump "looked right") would fail this test.

### The same bits, many times

The last physics test is the simplest determinism check: a 3000-tick scripted run with
jumps, slides and pauses, done twice, compared hash by hash at every tick:

```rust
fn the_same_inputs_give_the_same_bits() {
    let track = flat_track(Params::EARTH);
    let script = |tick: u32| -> Input {
        match tick % 97 {
            0 => Input::RIGHT | Input::JUMP,
            40..=45 => Input::RIGHT | Input::DOWN,
            60..=70 => Input::NONE,
            _ => Input::RIGHT,
        }
    };
    let run = || {
        let mut s = SimState::spawn(&track);
        let mut hashes = Vec::new();
        for _ in 0..3000 {
            let input = script(s.tick);
            step(&track, &mut s, input);
            hashes.push(s.hash());
        }
        hashes
    };
    assert_eq!(run(), run());
}
```

Comparing at every tick instead of only at the end means that if it ever fails, the
two lists of hashes in the assertion's output show the tick where the runs parted.

## How it was built

The pieces of this chapter were written in this order, and the order mattered.

1. **The hash came first**, with its reference vectors, before any state existed to
   hash. Its core is ten lines; getting a constant wrong would have been invisible for
   a long time.
2. **Tapes and `replay`** were written together with `step` in Step 1, and the
   fingerprint check was in `replay` from the first version: a tape that silently
   replays on the wrong course is the most confusing bug a ghost can have.
3. **The physics tests** were written next, with the tolerances derived as above rather
   than tuned. They passed on the first run, which says less about luck than about
   deriving the bounds before running the test.
4. **The golden files** needed a producer of tapes that finish, and none existed. The
   first idea was to hand-write tapes, but that means tuning press ticks by trial and
   error. The autopilot (Chapter 6) was written instead, and `cc-cli golden --write`
   generated the three files. Step 2 (the whole Bevy game) and the anchor comments
   added for this book left every hash unchanged. Step 3 changed every hash and
   fingerprint without changing any run, and the files were rewritten after a
   tick-by-tick trace diff proved it (Chapter 10). The next rewrite was the second case
   of the rule above, an intended change: when the rigged runner of Chapter 20 showed
   arms far too long, `arm_reach` went from 1.0 to 0.7 m and three courses were lowered
   by 0.3 m, and `swing_length` went from 1.5 to 1.2 m so that a hanging body's center
   of mass stayed at 0.9 m. Every fingerprint changed (a course's fingerprint includes
   its `Params`); the warped run got faster, from 12.725 to 12.425 s, and the runs on
   the two courses you hang on changed: bars from 12.850 to 13.425 s, rope from 8.633
   to 8.617 s.
5. **The lint** came last in Step 1. The entries in `clippy.toml` were checked by the
   throwaway `x.sin()` line shown above.

Two smaller things happened later. In Step 2, `summarize` was pulled out of `replay` so
that the game builds its summary with the same code. And when the game was added, the
determinism lint correctly flagged its first use of `f32::exp` in camera smoothing,
which led to the crate-level allow in `cc-game` and its comment.

Agreement between native and WebAssembly builds was the one property left unchecked
here. Step 4 checks it: `tests/golden_wasm.rs` replays the golden files on `wasm32`
with `wasm-bindgen-test` (Chapter 13).

## Common pitfalls

- **Hashing with `std::hash`.** It works today and fails after a toolchain update. Use
  `StableHasher`.
- **Deriving `Hash` on a state with floats** (it doesn't compile for `f32` anyway) or
  writing floats as `as u32` casts instead of `to_bits()`: the cast truncates, and
  different states hash the same.
- **Regenerating golden files reflexively.** First decide whether the change was
  intended.
- **Tuning test tolerances until a test passes.** Derive them; a tolerance you can't
  explain will hide the next bug.
- **Using `sin` "just once" in the simulator.** The lint warns; the warning is right.

## Summary

- The basic `f32` operations are correctly rounded and identical across x86-64, ARM64
  and WebAssembly; transcendental functions and fused multiply-add are not, so
  `clippy.toml` forbids them in favor of `libm`.
- States and courses are hashed with FNV-1a, byte by byte, floats by their bits, in a
  fixed field order.
- A tape stores input changes plus the course fingerprint; `replay` reproduces the run
  and refuses the wrong course.
- Golden files freeze behavior: a failure is either a bug or an intended change, and
  only the second justifies `golden --write`.
- Semi-implicit Euler follows a parabola with launch speed $v - g\Delta t/2$ exactly, so
  the simulator's jump lasts 102 ticks instead of 102.75, peaks 1.7 cm lower and lands
  4.4 cm shorter than the textbook's, and the tests check those bounds.

## Exercises

1. Add a golden file for a course of your own and make sure `cargo test` picks it up.
   *Hint:* put the course in `assets/courses/`, run `cc-cli golden --write`, and check
   that the autopilot finishes it first.
2. Change `DT` to 1/240 s in a scratch branch and predict the new airtime, apex and
   range before running the physics test. Which golden files change?
   *Hint:* the apex error halves; for the airtime, find the first tick below the ground
   on the equivalent parabola. Every golden hash changes, because every tick does.
3. Write a test that hashes a `SimState`, serializes it to RON and back, and hashes it
   again. Does the hash survive the round trip?
   *Hint:* RON writes floats in decimal; check whether the decimal form round-trips
   every `f32` exactly.
4. Store tapes in a compact binary form: the tick deltas as variable-length integers and
   the masks as bytes. How many bytes is the training tape?
   *Hint:* 17 changes, deltas below 200 except one; Chapter 13 will need this for share
   links.
