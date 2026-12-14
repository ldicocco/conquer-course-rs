# Ghosts, Share Links and the Browser

Until Step 4 a run was something that happened once. You played, the banner showed a
time, and pressing R threw the run away. The original ConquerCourse made runs into
things you keep and pass on: the ghost of your best run races you, and a link carries
a course and a run to a friend, who opens it in a browser and races that run without
installing anything. The article credits that quick start with making playtesting
easy.

None of this needs new physics, and that is why it belongs right after the obstacles.
A ghost is a tape replayed by the same referee. A link is a tape written as text. The
browser build is the same referee compiled to WebAssembly. What Step 4 adds is around
the referee: the phases of a game (menu, countdown, run, results), a second runner that
nobody controls, a file format small enough for an address bar, and the discipline of
treating everything that arrives from outside as hostile until the referee has replayed
it.

**In this chapter you will learn:**

- how the game's phases sit on Bevy states, and why a restart is now a state
  transition;
- how a ghost stays in lockstep with the run at any frame rate, and which run the
  ghost is;
- how a 12-second run becomes 60 characters: a binary tape of varints, base64url, and
  why tapes are not compressed while courses are;
- how to read a link as hostile input: checks, limits, and names that are never paths;
- how the game runs in a browser, keeps best runs in `localStorage`, and puts the link
  in the address bar;
- how the golden hashes were checked on `wasm32`, in node and in a real browser.

## What Step 4 adds

The plan for this step had four items: states, the ghost, share links without a
server, and the WebAssembly build. They became one new crate and two new modules of the
game:

- `crates/cc-share`, which turns a course and a tape into a link and back. It is a
  crate of its own because `cc-sim` depends on no format crate (Chapter 1's rule), and
  a link needs base64 and deflate. The server of Step 9 links it too.
- `crates/cc-game/src/flow.rs`, the game around a run: the menu, the countdown, the
  results, best runs and the choice of ghost.
- `crates/cc-game/src/store.rs`, where best runs are kept (a file natively,
  `localStorage` in a browser) and the browser's address bar.

The referee itself changed by one function, `Tape::check`, and its golden files did not
change at all. Every new feature is a client of `cc_sim::step` and `cc_sim::replay`,
which is the point of having one referee.

![From a run to a link and back: the tape is written as bytes and base64url; the receiver parses and checks it, compares fingerprints, and believes the run only after cc_sim::replay has played it.](../images/ch13-link.svg)

## Phases

### Four states

A game needs to know whether it is waiting, counting down, running or showing a
result, and Bevy's states are made for that (*Bevy Beyond Games*, Volume 1,
Chapter 10). The phases are defined in `crates/cc-game/src/run.rs`, next to the run,
because the step depends on them:

```rust
{{#include ../../crates/cc-game/src/run.rs:phase}}
```

The plan called the last phase `Finished`; a fall ends a run too, so it is `Ended`.
The last two variants came later: `Edit` with the World Editor (Chapter 16) and `Lab`
with the Dojo (Chapter 18). The plugin of Chapter 7 now inserts the state, chosen by
whoever builds the app: `Menu` for play, `Running` for replays, screenshots and tests,
which have no one to press Enter.

```rust
{{#include ../../crates/cc-game/src/run.rs:plugin}}
```

A few lines carry the phases. The step runs only `in_state(Phase::Running)`, so no
tick happens in the menu or during the countdown. Entering `Menu` or `Countdown` (and,
since Step 6, `Edit`) resets the run. Entering `Ended` freezes the view. `step_run`
asks for `Ended` itself, in the tick that ends the run.

### A restart is a transition

In Step 2 the R key sent a `RestartRun` message, and a system in a dedicated set
applied it before the fixed loop (Chapter 7 shows that version). With phases, a restart
is "enter `Countdown`", and the reset is a system on entering it:

```rust
{{#include ../../crates/cc-game/src/run.rs:restart}}
```

The old set existed to guarantee one thing: the first tick after R is tick 0 of the
new run, never a tick of the old one. Bevy's main schedule gives the same guarantee
for free. `StateTransition` runs after `PreUpdate`, where the keys are read, and before
`RunFixedMainLoop`. A phase asked for in `PreUpdate` is entered, and the run reset, in
the same frame, before any tick. `NextState::set` triggers the transition even when
the state is already `Countdown`, so pressing R during the countdown restarts it.

`freeze` replaces a branch `step_run` had since Step 2, which copied `current` into
`prev` on every tick after the end, so the view would not interpolate between the
last two states forever. A frame can still run ticks after the end, before `Ended` is
entered in the next frame; `step_run` returns early for those, and `freeze` makes the
picture still once.

### The keys of the phases

The menu and results keys are actions like the others (Chapter 7's map gained
`Start`, `Back`, `MenuUp`, `MenuDown` and `Share`). `flow.rs` reads them in
`PreUpdate`, after the set `ReadKeys`:

```rust
{{#include ../../crates/cc-game/src/flow.rs:phase_keys}}
```

`just_pressed` is right here: these are frame events, read once per frame, and none of
them reaches the simulator. W and S move the menu's cursor as well as jumping and
sliding, which is harmless because nothing ticks in the menu.

Moving the cursor changes the course at once, so the scene behind the menu shows the
course you are about to play. A replay can't change course: its tape belongs to one.
The change itself replaces everything that depends on the course:

```rust
{{#include ../../crates/cc-game/src/flow.rs:switch}}
```

`Switch` is a `SystemParam`, a struct of system parameters that Bevy fills like any
other parameter. It keeps `phase_keys` readable and gives "change course" one place.
The view notices the change through `resource_changed::<ActiveCourse>`: the course is
drawn under one root entity, and a new course despawns the old root, which takes all
its children with it, and builds a new one:

```rust
{{#include ../../crates/cc-game/src/view.rs:spawn_course}}
```

### The countdown and the screens

The countdown is three beats of half a second, measured in the frame's time, not in
ticks: no tick runs during the countdown, and the run's clock starts at tick 0 however
long it lasted. The plugin wires it up with the rest of the screens:

```rust
{{#include ../../crates/cc-game/src/flow.rs:plugin}}
```

The screens are two text nodes centered across the window, a banner and a panel under
it, filled from the phase every frame:

```rust
{{#include ../../crates/cc-game/src/flow.rs:draw_screens}}
```

`ScreenData` is another `SystemParam`, for the same reason as `Switch`: eight resources
(the solver's `Verdict` joined them in Step 5) and two text nodes as separate arguments
would trip Clippy's `too_many_arguments`, and the struct says what the screens are
drawn from. The banner has a text shadow. Chapter 9 removed Bevy's default shadow from
the HUD because it doubled small text; at 44 pixels over a light sky, a shadow is what
makes the banner readable.

![The menu, opened from a link: the eight built-in courses with your best times (none yet), and the ghost, a shared run of 11.72 s. The runner waits at the spawn of the course under the cursor.](../images/screens/ch13_menu.png)

## The ghost

### A second state, the same referee

The ghost is a `SimState` that nobody controls. It is fed from a tape, and the same
`cc_sim::step` moves it:

```rust
{{#include ../../crates/cc-game/src/run.rs:ghost}}
```

`GhostRun::new` replays the tape once, from start to end, before the ghost exists.
That does two things. It checks the tape against the course (`replay` refuses a tape
with another fingerprint), and it learns the ghost's result, so the menu can say "a
shared run, 11.72 s" before the ghost has moved. A replay of a 12-second run is about
1,400 steps, a few tens of microseconds at Chapter 6's 60 million steps per second.

The ghost never touches the run. The two bodies don't collide, and the ghost's state
is not part of the run's hash. That is not only a design choice: if the ghost could
push the runner, a run's result would depend on which ghost was loaded, and a tape
would no longer determine its outcome.

### Lockstep

The ghost must be at the run's tick, always. The straightforward way is one ghost step
per run step, in the same `FixedUpdate`. The ghost's system does something slightly
different:

```rust
{{#include ../../crates/cc-game/src/run.rs:step_ghost}}
```

It steps the ghost until its tick equals the run's. When both run normally that is one
step per tick, the same thing. The difference shows at the edges. When the run ends,
`step_run` returns early for the ticks left in the frame, and the ghost, which
catches up only to the run's tick, waits too. When the ghost ends first, it stays
where its own replay ended, at `summary.ticks`: at the finish, where it fell, or, for
a tape that does neither, at `MAX_REPLAY_TICKS`, ten minutes in. And if a later step
ever adds a system that resets the run in the middle of a frame, the ghost can't
drift: its target is the run's tick, not a count of calls. The invariant is stated in the code, not maintained by
coincidence.

The test replays a golden tape as the run and the same tape as the ghost, at two frame
rates, and compares the two states after every frame:

```rust
{{#include ../../crates/cc-game/tests/replay.rs:ghost_lockstep}}
```

`assert_eq!` on two `SimState`s compares every field, floats included, so "in
lockstep" means bit for bit. A second test enters `Countdown` in the middle of a run
and checks that the run and the ghost are both back at the spawn, with no tick during
the countdown:

```rust
{{#include ../../crates/cc-game/tests/replay.rs:restart_test}}
```

### Drawing it

The view had one figure, marked `PlayerView`. Step 4 made it two, built by one
function with a palette: the runner in its navy gi, the ghost in a single pale,
see-through, unlit material. (Since Step 8 both figures are the rigged runner of
Chapter 20, and the ghost's copy gets the same pale material.) Each figure carries
`Figure(Who)`, and the systems that place and pose figures look up whose states to
draw:

```rust
{{#include ../../crates/cc-game/src/view.rs:place_player}}
```

`states` returns `None` when there is no ghost, and the ghost figure is hidden. The
system that poses the figures calls it too: in Step 4 for the lean, the crouch, the
hanging angle and the arms; since Chapter 20, to drive the rig. Ropes follow whoever
hangs on them, the runner first. Cannonballs need nothing: they are a formula of the
tick (Chapter 12), and the run and the ghost are at the same tick.

The first screenshot of the race showed the ghost casting a solid, dark shadow on the
ground, which looked wrong for something see-through. Step 4's `spawn_figure` took an
extra bundle that went on every mesh of the figure: `()` for the runner,
`NotShadowCaster` for the ghost. The rigged figures keep the rule: `glaze_ghost`, in
`character.rs`, gives every mesh of the ghost's scene the pale material and
`NotShadowCaster`.

![A replay of the training course racing a ghost that started half a second late: the see-through ghost is 3.5 m behind (0.5 s at 7 m/s), as the HUD says, and casts no shadow.](../images/screens/ch13_race.png)

The ghost used for that screenshot is the golden training tape with every change moved
60 ticks later. The course has nothing that moves on its own, so the delayed run is
the same run half a second later, which makes the 3.5 m easy to check.

The HUD gained one line:

```rust
{{#include ../../crates/cc-game/src/hud.rs:ghost_hud}}
```

### Which run is the ghost

In Step 4 a ghost came from one of three places: your best run on this machine, a
share link, or a tape file given with `--ghost` (later steps add the solver's route
and the server's leaderboard). Two rules would be reasonable: "the ghost is your best"
or "the ghost is the run you were sent". The game uses a third, which covers both and
needs no setting:

```rust
{{#include ../../crates/cc-game/src/flow.rs:ghost_rule}}
```

The ghost is the run to beat: the fastest finished run known for this course. Open a
link with a faster run than yours, and you race it. Beat it, and your run becomes the
ghost. A ghost that doesn't finish is replaced by any run that does. A tape given on
the command line is kept whatever its time, because it was asked for; that is what the
screenshots in this chapter use. The match on the origin is exhaustive, so each later
origin had to say where it stands: the solver's route gives way to any finished run of
yours (Chapter 14), and a leaderboard's run is compared by time like a shared one
(Chapter 21).

At the end of every live run, the records are kept by this rule:

```rust
{{#include ../../crates/cc-game/src/flow.rs:keep_records}}
```

A replay never counts, and only a finish has a time. The new ghost starts where your
run ended, so it doesn't jump back to the start under the results screen.

![The end of the same replay: "Finished in 11.72 s", and the panel says -0.50 s against the ghost, which stands 3.5 m behind the finish line.](../images/screens/ch13_ended.png)

## Runs worth keeping

Your best run on each course is kept between sessions by a `Store`:

```rust
{{#include ../../crates/cc-game/src/store.rs:store}}
```

Natively it is one small file per course in `~/.conquer-course/`, and in a browser
an entry in `localStorage`. `--fresh` turns it off, which every scripted run in this
book uses, so a best time left on the machine can't change a screenshot.

Two decisions make the store simple. The key is the course's fingerprint, not its
name. Edit a course and its old runs are simply not found, instead of loading as a
ghost that runs into a wall that has moved (Chapter 3 explains why the fingerprint
covers everything that affects a run and leaves out the name). And the value is the
same text a link carries for a tape, so there is one format to get right.

Whatever the store returns is treated like a link from a stranger:

```rust
{{#include ../../crates/cc-game/src/flow.rs:load_best}}
```

A file can be edited, truncated or written by an older version. `load_best` decodes it
with every check of the next section, and the referee replays it. A stored run that
doesn't finish is ignored. The menu's best times come from the same function, so a
time shown in the menu is always a time the referee measured on this build.

## A run in a URL

### How big is a run?

The plan expected "a few hundred bytes" and proposed zstd compression. Before
choosing a format, `cc-cli link make` was written to measure the candidates on the
eight golden runs:

```sh
cargo run -p cc-cli -- link make training crates/cc-sim/tests/golden/training.golden.ron
```

```text
run     Finished in 11.717 s; 17 changes of input, 9 presses
tape    RON 180 bytes, binary 45 bytes (deflated it would be 39), base64url 60 characters
link    82 characters
?course=training&tape=ARoWgdm1_L62AALxAgYBAjMKMgIjBgECMwoyAkAKAQK_AQYBAjMKHAJ6Cl4C
```

For all eight golden runs:

| Course | Changes | RON (bytes) | Binary (bytes) | Deflated binary |
|---|---|---|---|---|
| flat | 1 | 43 | 11 | 13 |
| gaps | 21 | 219 | 53 | 48 |
| training | 17 | 180 | 45 | 39 |
| warped | 11 | 133 | 35 | 40 |
| bars | 27 | 279 | 65 | 70 |
| rope | 8 | 105 | 27 | 29 |
| bounce | 7 | 95 | 24 | 26 |
| cannons | 11 | 130 | 33 | 30 |

A run is tens of bytes, not hundreds. Tapes are run-length encoded from the start
(Chapter 5), and a run changes its buttons a few times per second at most. At this
size compression doesn't pay: deflate saves up to 6 bytes on three tapes and adds up
to 5 on the other five, because its block header costs more than the repetition it
finds. So tapes are not compressed, and zstd, a C library that complicates the
WebAssembly build, was never needed.

### The binary tape

The format is the smallest thing that is easy to read back with checks:

```rust
{{#include ../../crates/cc-share/src/lib.rs:tape_bytes}}
```

One byte of format, so a later layout can be told apart and old links keep working.
Eight bytes of course fingerprint, so a tape can't be raced on the wrong course. Then
one pair of numbers per change of input: the ticks since the previous change, and the
buttons. Both are LEB128 varints:

```rust
{{#include ../../crates/cc-share/src/lib.rs:varint}}
```

Seven bits per byte, low bits first, the high bit set on every byte except the last.
The buttons fit in six bits, so they always take one byte. A delta below 128 ticks
(about a second) takes one byte, below 16,384 (2 minutes 16 seconds) two. The decoder
refuses a fifth byte with more than four bits, which would not fit a `u32`, and a
sixth byte altogether.

Then base64url, the URL-safe alphabet without padding (`A-Z a-z 0-9 - _`), so the text
goes into a query string with no escaping:

```rust
{{#include ../../crates/cc-share/src/lib.rs:text}}
```

The `?` after a base64 decode turns its error into `LinkError::Base64`, through a
`From` impl beside `LinkError`. A course that inflates past the limit, or to bytes that
are not UTF-8, is `LinkError::Deflate`; RON that doesn't parse, or a course that fails
validation, is `LinkError::Course`.

### Courses in a link

A built-in course is named: `?course=training`. Any other course is carried in the
link: `?custom=...`, its RON written compactly, deflated and base64url-encoded. Here
compression pays, because RON text repeats field names. The first measurement was
disappointing, though:

```text
course  RON 1039 bytes pretty, 658 compact; deflated and base64url 467 characters
```

That was `flat`, one piece of ground. Nearly all of it was the `params` block:
`Course` has `params: Params` with a serde default, so course files leave it out, but
serializing writes all 31 fields back. One attribute fixed it, in `cc-sim`'s course
model:

```rust
{{#include ../../crates/cc-sim/src/course.rs:course_struct}}
```

`skip_serializing_if` changes only what is written; reading, validation and the
fingerprint are untouched, and no golden file changed. After it:

```text
course  RON 161 bytes pretty, 102 compact; deflated and base64url 120 characters
```

The training course, six pieces, takes 224 characters, and a link with the course and
a run 298. Every major browser accepts URLs of many thousands of characters, and chat
programs keep links of this length intact.

`encode_course` also drops the course's name. PLAN.md's policy for shared content
(Step 9) is no free text: a name typed by one player and shown to another is
something to moderate, and this project moderates by not carrying it. The fingerprint
never included the name, so the tape still matches. The game shows a shared course as
"Shared course" followed by the first eight hex digits of its fingerprint.

### Reading a link as hostile input

A link is text from a stranger. The parser assumes the worst:

```rust
{{#include ../../crates/cc-share/src/lib.rs:link}}
```

Three of its checks deserve a word.

**A name is never a path.** The game loads a named course with `load_course(name)`,
which natively accepts a path as well as a name (Chapter 9). Without `valid_name`, a
link with `?course=../../somewhere/file` would make the game read a file of the
player's choosing, or rather of the link author's choosing. Names are 1 to 32
characters of `a-z 0-9 _ -`.

**Inflating has a limit.** `decompress_to_vec_with_limit` stops at 64 KiB. A few
hundred bytes of deflate can expand to gigabytes, and a link is exactly where someone
would try.

**A tape obeys what recording guarantees.** `Tape::record` (Chapter 5) only ever
produces tapes that start at tick 0, have strictly increasing ticks, never repeat an
input, and hold known buttons. Bytes from outside guarantee nothing, so `cc-sim`
gained a check, the one change to the referee in this step:

```rust
{{#include ../../crates/cc-sim/src/tape.rs:check}}
```

It is in `cc-sim`, not `cc-share`, because the invariants belong to `Tape`, and every
other way a tape arrives (a file, a run submitted to the server of Chapter 21) needs
the same check. `array_windows` gives each pair of neighboring changes as a
fixed-size array, so the pattern names both ticks and both inputs at once, and the
index starts at 1 because the error points at the second change of the pair. The
golden test now also checks every golden tape, which proves that recorded tapes pass.
`Input::ALL` is the mask of the six buttons that exist.

Does any of this matter, if the referee replays the tape anyway? A replay of an
unchecked tape would not crash: `replay` walks the changes with a cursor and `input_at`
searches them, both assuming sorted ticks, and on unsorted ticks they would pick some
input, deterministically, so the run would just be nonsense. The checks are there for
a different reason: two different byte strings should not mean the same run. With a
repeated change allowed, one run has many encodings. That is harmless in a ghost, but
the server of Step 9 stores a run as its text (Chapter 21), and one run should be one
text; a check made in Step 4 cost nothing then.

The test throws damaged bytes at the decoder:

```rust
{{#include ../../crates/cc-share/src/lib.rs:hostile_test}}
```

Every prefix and every single-byte change must either decode to a tape that passes the
check, or be rejected. None may panic.

### What a server does

`cc-cli link check` does what Step 9's server does with a submitted run (Chapter 21):
decode, load the course, replay, and believe only the referee.

```rust
{{#include ../../crates/cc-cli/src/main.rs:check_link}}
```

With the training link from above, then with the `4` near its end changed to `5`
(`...Cl5C`), then with the same tape under another course's name (gaps):

```text
course  training (fingerprint b6befcb5d981161a), finish at x = 80 m
run     Finished in 11.717 s (1406 ticks, 9 presses), final hash 049e14e27c3256b3
exit 0
error: bad tape: change 16: unknown button
exit 1
error: the tape was recorded on course b6befcb5d981161a, not cf336cf0acf1164e
exit 1
```

The final hash is the golden file's. A test makes that a rule for every golden run,
with the course named and carried inline; its last line requires at least eight golden
files, so an empty directory can't pass:

```rust
{{#include ../../crates/cc-share/tests/golden_links.rs:golden_links}}
```

## The browser

### What had to change

Very little, because of rules made in Step 0. `cc-sim` uses no platform math, no
clock, no threads and no files, so it compiled for `wasm32-unknown-unknown` without a
change. The game needed four things.

**Courses compiled in.** A browser has no `assets/` directory, and a named course in a
link must be the same course on every copy of the game. The built-in courses are
compiled into the binary (in Step 4 by `cc-game`; since Step 9 by `cc-share`, so that
the server compiles in the same files):

```rust
{{#include ../../crates/cc-share/src/builtin.rs:builtin}}
```

The game re-exports them and adds a name for the screen:

```rust
{{#include ../../crates/cc-game/src/lib.rs:builtin}}
```

`builtin_name` finds a course by fingerprint, so a course is "built in" only if it is
exactly the built-in one. Natively, `load_course` still prefers the file in
`assets/courses/`, so an edited course plays without a rebuild; its fingerprint then
differs from the built-in copy, and its links carry it inline, as they must, since
nobody else has the edit. A test checks that the compiled-in courses are the files.

**The page's address instead of the command line.** In a browser there is no `argv`.
`main` gathers everything into a `Launch`, from clap natively and from the query
string in a browser:

```rust
{{#include ../../crates/cc-game/src/main.rs:web_launch}}
```

A bad link in a browser must not leave a blank page, so it falls back to the training
course and shows the reason in the menu. Natively, a bad `--link` is an error on the
command line, like a bad `--tape`. Both paths open the link with the same function:

```rust
{{#include ../../crates/cc-game/src/main.rs:launch}}
```

**The canvas.** The window gets `canvas: Some("#game")` and
`fit_canvas_to_parent: true`. Natively Bevy ignores both; in a browser, Bevy draws
into the page's `<canvas id="game">` and follows its size.

**Storage and the address bar.** `store.rs` has a small `web` module with two
versions, chosen by `cfg(target_arch = "wasm32")`:

```rust
{{#include ../../crates/cc-game/src/store.rs:web}}
```

`web-sys` and `wasm-bindgen` are dependencies only for `wasm32`, so the native build
doesn't compile them. Natively the functions do nothing and the store uses files. The
address bar is the browser's share button: whenever the ghost changes, the game
replaces the page's address with a link to the ghost's run, using
`history.replaceState`, which changes the address without reloading. Copying the
address shares the run; reloading the page keeps the race.

### Building and serving

The build is a script, `web/build.sh`:

```sh
{{#include ../../web/build.sh}}
```

The profile is in the workspace manifest:

```toml
{{#include ../../Cargo.toml:web_profile}}
```

Its first version also had `strip = true`, and the measurements are the story of that
line. The release build's `.wasm` was 136 MB. Listing its sections showed 54 MB of code
and 65 MB of a `name` section, the function names, kept for debugging. With
`strip = true` the module dropped to 64 MB, but `wasm-bindgen` warned that the
`target_features` section was missing too, so it could not tell which WebAssembly
features the module uses. Its advice was to let it remove the names instead, which
`--remove-name-section` does. After `wasm-bindgen` and `wasm-opt -Os` the module is
50 MB, 12.5 MB compressed with gzip, which is what a browser downloads from a server
that compresses. That is large, and it is nearly all Bevy: the game uses Bevy's
default features, which include audio, glTF, image formats and more. Trimming them is
an exercise.

`wasm-bindgen` must be the exact version of the `wasm-bindgen` crate in `Cargo.lock`,
0.2.130 here, or it refuses the module; the workspace pins the crate to that version
with `=0.2.130`.

### Checking it in a browser

A web build that compiles is not a web build that works, so it was run. Chrome was
started headless with a remote-debugging port, and a short node script (node 22 has a
WebSocket client built in) drove it through the DevTools protocol: open a URL, wait,
send key events, read `location.search`, take a screenshot. The checks:

1. `http://localhost:8080/` showed the menu on the training course, and the address
   bar became `?course=training`. Bevy's log in the console listed what WebGL2 lacks
   (compute shaders, storage buffers) and the fallbacks it chose; nothing the game
   uses was missing.
2. `?course=flat`, Enter, then → held for 8 seconds. The run finished in 4.49 s, and
   the address bar became `?course=flat&tape=AVZPhpBlfuUNAAI`: course, run and all,
   in 15 characters of tape.
3. Reloading that address showed the menu with "best 4.49 s" on Flat, read back from
   `localStorage`, and the run as the ghost.
4. The run recorded in the browser, checked natively:

   ```text
   course  flat (fingerprint 0de57e6590864f56), finish at x = 30 m
   run     Finished in 4.492 s (539 ticks, 1 presses), final hash 9006ce3c613b91f3
   ```

   `0x9006ce3c613b91f3` is 10378209150046540275, the final hash in
   `flat.golden.ron`. A run recorded by a person's key presses in a browser, replayed
   by the native referee, gives the golden bits. (That link no longer opens: when
   Chapter 20 shortened the arms and the swing, `Params` changed, and with it every
   course's fingerprint. `link check` now refuses the tape as recorded on course
   `0de57e6590864f56`, not `07b262d9409ee51b`, which is what the fingerprint is for.)
5. `?course=nope/../x`, a link whose name is a path, opened the menu on the training
   course with the line "link: a course name is a-z, 0-9, _ and -" above the keys.

![The browser build, reloaded after a run on Flat: the menu shows the best time, 4.49 s, kept in localStorage, and that run as the ghost, loaded from the link the end screen put in the address bar ("a shared run"). The panel at the top right is the leaderboard of Chapter 21, empty here.](../images/screens/ch13_browser_best.png)

### Determinism across targets

The last check is the one the plan asked for: the golden replays on WebAssembly, as a
test that runs every time. The golden test reads files, and `wasm32-unknown-unknown`
has none, so a second test compiles the files in:

```rust
{{#include ../../crates/cc-sim/tests/golden_wasm.rs:embedded}}
```

```rust
{{#include ../../crates/cc-sim/tests/golden_wasm.rs:wasm_test}}
```

`wasm-bindgen-test` is a dev-dependency of `cc-sim` for `wasm32` only, so the library
still depends on nothing but `serde` and `libm`. `.cargo/config.toml` makes
`wasm-bindgen-test-runner` the runner for the target, which runs the module in node:

```sh
cargo test -p cc-sim --target wasm32-unknown-unknown --test golden_wasm
```

```text
     Running tests/golden_wasm.rs (target/wasm32-unknown-unknown/debug/build/cc-sim/7f7ecd04aebf6fdd/out/golden_wasm-7f7ecd04aebf6fdd.wasm)
running 1 test
test golden_tapes_replay_exactly_on_wasm32 ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 filtered out; finished in 0.01s
```

All eight golden runs, warped walls, pendulums with `libm` and cannonballs from
SplitMix64 included, give the same final hashes on WebAssembly as on an Apple M4 Pro.
Chapter 5 argued that they would; this is the measurement.

## How it was built

The order of the work was: the referee's check, the link crate with its measurements,
the command-line tool, the wasm test, then the game, then the browser.

The link format was decided by `cc-cli link make` before any game code used it. That
order changed two decisions of the plan. Compression was dropped for tapes, since the
measured runs were a tenth of the size the plan expected, and the plan's zstd, a C
dependency, never entered the build. And the course measurement exposed the `params`
block, a one-line fix that cut a shared course to a quarter.

The wasm golden test came next, before the game, because it was cheap and decided
whether the rest was worth doing: if `libm` or the float rules had failed on
WebAssembly, the browser build would have needed a different plan. It passed on the
first run.

The game went in four pieces: phases with the restart moved to `OnEnter(Countdown)`,
the ghost and its tests, the store and the screens, and `main`'s `Launch`. All tests
passed before the window was opened for the first time, and the window then panicked
at start-up with Bevy's error B0001, two queries that may access the same component
mutably. The backtrace named `follow_camera`: the camera's query excluded `Figure`,
and the runner's query asked for `PlayerView`. Every `PlayerView` is a `Figure`, but
Bevy can't know that, so it saw two queries that might both reach one `Transform`. The
camera's filter now also has `Without<PlayerView>`. Headless tests can't catch this:
the view isn't in them.

Screenshots found three more problems:

1. The first menu screenshot was a blank sky. A screenshot was due at `--shot-tick`,
   and the menu never ticks, so `--shot-tick 0` took it on the first frame, before
   the course existed. `--shot-wait N` delays the shot by N frames.
2. The ghost cast a dark shadow, solved with `NotShadowCaster`.
3. At the end of a run, the banner sat on the lower edge of the stats panel, whose
   event list makes it about 190 pixels tall, and the results panel began with an empty
   line when there was nothing to report. The banner moved from 20% to 28% of the
   height and the panel from 32% to 40%.

The browser build compiled on the first attempt, with no change to any crate. The
size took three builds to understand (the `strip` story above). The browser checks
were scripted rather than done by hand so that they could be repeated after every
change, and the last one, the browser's run replayed natively to the golden hash, is
the strongest evidence in this chapter that one referee judges everywhere.

## Common pitfalls

- **Stepping the ghost by counting calls.** "One ghost step per run step" drifts as
  soon as anything resets or skips a step. Step the ghost to the run's tick.
- **Letting the ghost interact.** A ghost that collides makes a run's result depend on
  which ghost was loaded.
- **Trusting stored or linked runs.** Decode with checks, compare fingerprints, then
  replay. A time the referee didn't measure is not a time.
- **Treating a link's course name as a path.** Validate names; a link chooses which
  file the game would read.
- **Inflating without a limit.** A tiny payload can expand without bound.
- **Compressing what is already small.** Measure first: at 30 bytes, deflate's header
  is bigger than its savings.
- **`strip = true` before `wasm-bindgen`.** It removes the section that tells
  `wasm-bindgen` the module's features. Let `wasm-bindgen` remove the names.
- **A mismatched `wasm-bindgen`.** The CLI and the crate must have the same version;
  pin the crate.

## Summary

- The game has four phases on Bevy states: `Menu`, `Countdown`, `Running`, `Ended`.
  Ticks happen only in `Running`. A restart is entering `Countdown`, which
  `StateTransition` applies after the keys are read and before the fixed loop.
- A ghost is a second `SimState` fed from a tape, checked and timed by one replay
  before it runs, stepped to the run's tick, and drawn see-through without a shadow.
  It is the fastest finished run known for the course, yours or a shared one.
- Best runs are kept by course fingerprint, natively in `~/.conquer-course/` and in
  `localStorage` in a browser, as link text, and replayed before they are believed.
- A link is `?course=<name>` or `?custom=<deflated RON>`, plus `&tape=<base64url>`.
  A tape is a format byte, the course fingerprint and varint pairs: 11 to 65 bytes for
  the golden runs, uncompressed because deflate doesn't help at that size.
- Links are hostile input: `Tape::check` in `cc-sim`, names that are never paths, a
  limit on inflating, and the referee's replay. `cc-cli link check` does what the
  server of Step 9 does.
- The browser build is the same game: courses compiled in, the query string as the
  command line, the address bar as the share button. The golden replays pass on
  `wasm32` in node, and a run recorded in Chrome replays natively to the golden hash.

## Exercises

1. Make the ghost optional: a key in the menu that cycles between "fastest known run",
   "your best" and "no ghost". Which function decides, and what must change so the
   address bar still holds a link worth sharing?
   *Hint:* `faster` is the rule; `publish` takes the ghost.
2. Pack each change into one varint, `(delta << 6) | buttons`, and measure the eight
   golden tapes again with `cc-cli link make`. Is the saving worth a new format
   number?
   *Hint:* a delta below 2 now fits in one byte, one below 256 in two; count the
   deltas in the golden tapes first.
3. Trim Bevy's features for the web build (no audio, no glTF, no image formats the
   game doesn't load), and measure the gzipped module before and after.
   *Hint:* set `default-features = false` on `bevy` and add back what the build asks
   for; the native build uses the same features unless you split them.
4. Write a fuzz-style test for `Link`'s `FromStr`: random strings over the base64url
   alphabet plus `?&=`, which must never panic and, when they parse, must give a tape
   that passes `Tape::check`.
   *Hint:* a seeded SplitMix64, like Chapter 12's cannons, makes the test
   reproducible without a new dependency.
5. Show the ghost's time split at each obstacle: when the run passes a piece's `x0`,
   print how far ahead or behind the ghost was there.
   *Hint:* the ghost's position at a tick is known by replaying it; record its tick
   at each `x0` once, when the ghost is created.
