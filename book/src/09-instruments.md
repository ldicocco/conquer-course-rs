# Instruments

A referee you can't see is hard to trust, and a game you can't measure is hard to tune.
This chapter adds the instruments of the game shell: a debug view that draws what the
simulator sees and what it predicts, a heads-up display with the numbers of the run,
and a way to run the game unattended (replay a tape, record a run, take a screenshot,
exit) so that scripts, tests and this book can check what is on screen.

The original ConquerCourse started its debug view as a speed meter, to show whether a
player had enough speed for the warped wall, and found that showing where a jump would
land helped players without spoiling the game. The debug view here goes one step
further in the same direction. It doesn't compute the landing point with a formula: it
asks the referee, by running a copy of the simulator ahead of the real one. That is the
same technique the solver of Step 5 will use to search a whole course, and on screen,
at the scale of one jump, you can watch it work.

**In this chapter you will learn:**

- how the debug view draws the hitbox and velocity with gizmos, and why it draws the
  simulator's numbers rather than the figure's;
- how predictions are computed by cloning `SimState` and stepping it ahead, and why that
  is cheap enough to do twice per frame;
- how the HUD is built with `bevy_ui` text nodes, and why it is ASCII only;
- how `--tape`, `--record`, `--screenshot`, `--shot-tick` and `--exit-on-end` make the
  game scriptable, and how the capture plugin sequences them;
- how screenshot reviews found four problems, three of them in the HUD, that no test
  would have caught.

## The debug view

`crates/cc-game/src/debug.rs` holds the whole debug view. Its settings and plugin are
short:

```rust
{{#include ../../crates/cc-game/src/debug.rs:settings}}
```

`PREDICT_TICKS` sets how far ahead the prediction looks: 180 ticks, 1.5 s, which at full
speed covers about 10 m, more than a jump. It is a `usize` because it is only ever used
as a count, in `take`. `Z` puts the debug lines 0.9 m in front of the lane's center,
toward the camera, so the runner's body doesn't hide them. The view is on by default
(this is a game being built, and the instruments are part of the experience), and Tab
toggles it through the keyboard plugin of Chapter 7. `--no-debug` starts with it off.
The drawing system runs only when the view is enabled, through a `run_if` with an inline
condition; *Bevy Beyond Games*, Volume 1, Chapter 6 covers run conditions.

### What the simulator sees

The drawing system starts with the body:

```rust
{{#include ../../crates/cc-game/src/debug.rs:draw_body}}
```

The white rectangle is the body as the referee knows it: `body_width` wide and
`s.height(track)` tall, which is `body_height` standing and `slide_height` sliding
(Chapter 4). It is drawn at the runner's interpolated position (`place_figures` wrote
it, Chapter 8), so it moves smoothly with the figure. Its size comes from the
simulator. The figure is an approximation of the body and the rectangle is the body
itself, so when the two disagree, the rectangle is right. That is how Chapter 8's
slide-pose problem became visible.

The blue arrow is the velocity, scaled to show where the body will be in a quarter of a
second at its current speed. At 7 m/s it is 1.75 m long. When the runner is in the air
it tilts with the vertical speed, and at the apex of a jump it is horizontal.

`gizmos.rect` takes an `Isometry3d` (position and rotation) and a size. `gizmos.arrow`
takes two points. Gizmos are drawn fresh every frame, which is what you want for an
overlay whose content changes every frame; *Bevy Beyond Games*, Volume 1, Chapter 19 is
about gizmos as instruments.

### What the simulator predicts

The prediction is a small function:

```rust
{{#include ../../crates/cc-game/src/debug.rs:predict}}
```

It clones the current state and steps the clone with the real `cc_sim::step`, the same
function `step_run` calls and the same one `cc-cli` and the tests call. Each tick it
records the body's center, plus a landing point whenever the clone's events include
`LANDED`. It stops early in four cases:

- the body runs into something while on the ground (`BLOCKED` while `Running`): the
  prediction is a failure, red;
- the body falls below the kill plane (`Fallen`): also a failure;
- a cannonball hits the body (`HIT`, since Step 3): also a failure;
- the run ends (`Finished`): a success.

Blocked in the *air* doesn't end the prediction, because a jump that grazes a wall's
side may still land on top or fall past it. The fall decides.

The first input can differ from the rest (`first`, then `held`), which is how the "jump
now" prediction presses a key for exactly one tick, as a real tap would, and then keeps
holding what the player holds. The inputs are one iterator: `once(first)` followed by
`repeat(held)`, cut to `PREDICT_TICKS` by `take`, so the loop body has no tick counter
and no special case for the first tick.

The drawing code uses two predictions:

```rust
{{#include ../../crates/cc-game/src/debug.rs:draw_futures}}
```

The first future is "keep holding what you hold now": the held mask of a live run, or
the tape's input at the current tick for a replay. It is green if it ends well and red
if it ends in a fall, against a wall or (since Step 3) in a cannonball, and each
predicted landing gets a small circle.

The second future is "jump now". It is drawn only when a press would actually start a
jump, on the ground or within the coyote time after leaving it (Chapter 4), and only
when JUMP is not already held, since holding it doesn't jump again. It is yellow if it
ends well and orange if not, with larger circles at its landings. Since Step 3, while
the body hangs from a bar, a rope or a ledge, the second future is "let go now"
instead: the same held mask without Q and E. The debug view also draws the arm's reach
as a circle around the shoulder. Chapter 11 shows both; the two screenshots below are
from Step 2, before either existed.

![Running toward the 2.5 m gap of the training course at 17.8 m, full speed: the red line shows that holding RIGHT runs off the edge and hits the face of the far side, while the yellow arc shows that a jump pressed now clears the gap and lands about 6 m ahead (yellow circle).](../images/screens/ch09_debug_gap.png)

The screenshot shows the debug view doing its job. The runner is 2.2 m before the edge,
running at full speed. Holding RIGHT ends in the pit, against the far side of the gap,
so the line is red. Pressing jump now lands well past the gap. The HUD's line "a jump
now carries ~6.0 m" gives the textbook figure (Chapter 5's $v_x \cdot 2 v_y / g$), and
the yellow arc gives the simulator's. The two agree to within the tick-level error
Chapter 5 measured.

On the gaps course, a third of a second after the autopilot's jump, only one future
remains:

![In the air just past the first gap of the gaps course, 0.31 s after the jump: the green line is the only prediction, because a jump can't be pressed in the air, and it comes down on the far platform with a green landing circle; the velocity arrow points up and forward.](../images/screens/ch09_gaps_midjump.png)

The landing circles show only their upper halves. They are centered on the feet at
ground level, and the ground box hides the lower half. That turned out to be a good
marker, a half-moon sitting on the surface where the feet will touch.

### Is it cheap enough?

Two predictions of up to 180 ticks each are at most 360 calls to `step` per frame. The
benchmark of Chapter 6 measured about 60 million steps per second on one core in a
release build, so 360 steps take around 6 µs. Even several times that, in a dev build
at `opt-level = 1`, is invisible next to a frame of 8 to 16 ms. The prediction could
look ahead much further, but 1.5 s already shows one decision ahead, which is what a
player needs. Looking further would show what the player hasn't decided yet.

This cost is also the first measurement of the method the solver will rely on. Search,
in Step 5, will be the same loop (clone the state, try an input, step ahead, judge the
result) applied to every decision point of a course instead of to the next jump.

## The heads-up display

`crates/cc-game/src/hud.rs` puts text on the screen with `bevy_ui`. Two helper functions
define its look:

```rust
{{#include ../../crates/cc-game/src/hud.rs:label_panel}}
```

The comment is the main constraint. Bevy's built-in font covers ASCII only. A character
outside it, such as `→`, `≈`, `·` or `█`, renders as an empty box. *Bevy Beyond Games*
gives the same warning (Volume 1, Chapter 21), and so does this project's CLAUDE.md,
because the mistake was made once (see "How it was built"). The alternative is to
bundle a font and load it, which *Bevy Beyond Games* does for some of its examples. The
HUD sticks to ASCII instead, which keeps the game free of font assets (it still has
none).

The panel is a translucent dark background, so white text stays readable over the light
sky and the green ground alike.

Two text nodes make up the HUD:

```rust
{{#include ../../crates/cc-game/src/hud.rs:spawn_hud}}
```

- **Stats**, top left in a panel: course, time, position, speed, the ghost, the
  solver's verdict, mode and recent events.
- **Help**, bottom left in a panel: the keys (two lines since Step 3 added Q and E).

Both are absolutely positioned `Node`s with a `Text`. *Bevy Beyond Games*, Volume 1,
Chapter 21 explains `Node` layout and units. Until Step 4 there was a third node, a
banner in the middle of the screen that showed the result; it now belongs to the
game's phases, with the menu and the countdown (Chapter 13).

The update system rewrites the text every frame. The listing ends with `verdict_line`,
which it calls:

```rust
{{#include ../../crates/cc-game/src/hud.rs:update_hud}}
```

Line by line, the stats panel shows:

- the course name, and `[replay]` when the input comes from a tape;
- the run's time (`cc_sim::seconds`, ticks divided by 120) and the position against
  the finish line;
- the speed as a number and as a 20-character bar of `#` and `-`, full at `run_speed`;
- on the same line, while running, how far a jump pressed now would carry, from the
  formula. It is shown only in `Running`, because in the air a "jump now" makes no
  sense;
- since Step 3, on the approach to a warped wall within 30 m, the speed its lip needs,
  by the formula (Chapter 10);
- since Step 4, where the ghost is: so many meters ahead or behind, its time once it
  has finished, or that it fell (Chapter 13);
- since Step 5, the solver's verdict on the course, from `verdict_line` (Chapter 14);
- the mode in words (`running`, `in the air`, `sliding`, `crawling` for a slide that
  ended under a beam, `stumbling`, `fell`, `finished`, and Step 3's
  `running up the wall`, `hanging (Q)`, `hanging (E)` and `pulling up`);
- the last four events from the `EventLog`, newest first, with their times.

The bar's length, `bar_len`, is a `u8` so that it converts losslessly both to `f32`
for the arithmetic and to `usize` for `repeat` (`f32::from`, `usize::from`). The only
`as` left is the one that rounds the filled length from a float. `.min` caps that
length at `bar_len`, so a speed above `run_speed` can't make the subtraction underflow.

Rewriting a `String` every frame is not free, but it is a few hundred bytes. The HUD
does it unconditionally rather than tracking which values changed, because the time
changes every frame anyway.

![The end of the training course: the stats show 80.0 of 80 m and the event list shows the finish at 11.72 s and the braced landing at 9.67 s after the drop; the result in the middle ("Finished in 11.72 s") and the keys under it come from Step 4's phases, and the ghost, the solver's route, finished in the same time (+0.00 s).](../images/screens/ch09_finish.png)

## Unattended runs

The last instrument is not on screen. The game can run without a person:

```sh
cargo run -p cc-game -- --course gaps --tape crates/cc-sim/tests/golden/gaps.golden.ron \
    --record /tmp/gaps-again.tape.ron --screenshot /tmp/gaps-end.png
```

This replays the golden tape of the gaps course, records the run's own tape, takes a
screenshot when the run ends and exits. Every screenshot in Part III was taken this way,
and Chapter 7 used it to check that the window reproduces the golden hashes. Its output
now, run from the prebuilt binary with Bevy's start-up log lines removed and the
scratch directory shortened to `/tmp`:

```text
run ended: Finished after 1191 ticks (9.925 s), hash 8090792e3ed3bbdc, 13 presses
tape written to /tmp/gaps-again.tape.ron
screenshot at tick 1191 → /tmp/gaps-end.png
2026-11-28T18:34:12.731246Z  INFO bevy_render::view::window::screenshot: Screenshot saved to /tmp/gaps-end.png
```

Replaying the recorded tape with the command-line tool (`cc-cli run gaps
/tmp/gaps-again.tape.ron`) gives the same result, with the hash in decimal
(`0x8090792e3ed3bbdc` is 9264037673030630364):

```text
RunSummary { outcome: Finished, ticks: 1191, final_hash: 9264037673030630364 }  (9.925 s, 13 presses)
```

### The command line

`crates/cc-game/src/main.rs` declares the options with clap:

```rust
{{#include ../../crates/cc-game/src/main.rs:args}}
```

This chapter uses the first eight; the options of later steps (`--ghost`, `--link`,
`--edit`, `--lab`, `--zoom`, `--server`, `--film` and the rest) are explained in their
chapters, and Appendix B lists them all with the rest of the project's commands.
Courses are found by path, by name in `assets/courses/`, or else among the built-in
copies compiled into the game (always, in a browser; Chapter 13). Tapes can be plain
tapes or golden files. The loaders are in `lib.rs`:

```rust
{{#include ../../crates/cc-game/src/lib.rs:load_tape}}
```

A golden file is a tape plus its expected result (Chapter 5). Accepting both means the
golden files double as demos. `load_tape` tries the golden format first and falls back
to a plain tape, so an error reports why the text is not a tape. Both loaders return a
`LoadError`: `NoCourse` for a name that is neither a file nor a built-in course, or
`File` with the path and the cause of a file that could not be read or parsed. The
small helper `at(path)` returns the closure that `map_err` needs to wrap a cause with
its path, and the message prints the path, then the cause:

```text
error: /nonexistent.tape.ron: No such file or directory (os error 2)
```

A tape recorded on one course must not be replayed on another: the inputs would be
meaningless, and the result would look like a bug. The input source is chosen with that
check, in `native_launch`:

```rust
{{#include ../../crates/cc-game/src/main.rs:source}}
```

The tape carries the fingerprint of its course (Chapter 3), and the game compares it
with the loaded course's fingerprint before opening a window. The same closure checks a
`--ghost` tape. Its `Result` is `main.rs`'s alias for `Result<T, Box<dyn Error>>`, so
`?` turns a `LoadError` into the boxed error, and `main` prints whichever error ends
the launch and returns failure. Replaying the training tape on the gaps course:

```text
error: crates/cc-sim/tests/golden/training.golden.ron was recorded on another course
```

Since Step 4, `main` first gathers everything into a `Launch` (from these options
natively, from the page's address in a browser; Chapter 13), then assembles the app
from the plugins of this part and of the later steps:

```rust
{{#include ../../crates/cc-game/src/main.rs:app}}
```

A replay starts in `Phase::Running`, so a script needs no key to start it. `--no-debug`
works by inserting a `DebugView` resource after the plugins are added, which replaces
the default the debug plugin initialized; the ghost, the zoom and the camera mode are
put in place the same way. The exit code follows the app's: a scripted run that fails
to start or ends with an error returns failure to the shell.

### The capture plugin

`crates/cc-game/src/capture.rs` turns the options into behavior. Its settings mirror the
flags (`shot_wait` came with Step 4, `shot_after` with Step 6 and `hide_ui` with
Step 8), and its state tracks what has been done:

```rust
{{#include ../../crates/cc-game/src/capture.rs:settings}}
```

Three systems run in a chain every frame:

```rust
{{#include ../../crates/cc-game/src/capture.rs:plugin}}
```

The fourth, `hide_ui`, runs only with Step 8's `--no-ui`: it takes every top-level UI
node out of the layout, so a screenshot shows the scene alone (the close-ups of the
character in Chapter 20). It sets `display` rather than `Visibility`, because other
systems show and hide parts of the UI with `Visibility` and would undo it.

The first reacts to the end of a run:

```rust
{{#include ../../crates/cc-game/src/capture.rs:on_run_ended}}
```

It reads the `RunEnded` message that `step_run` sends from `FixedUpdate` (Chapter 7) and
prints the summary, the line you saw above. If `--record` was given, it writes the
run's tape as RON. If the game should exit at the end and no screenshot is pending, it
arms a two-frame countdown. A replayed tape that never finishes or falls still ends,
`TimedOut` after ten minutes of ticks (Chapter 7), so `--exit-on-end` always exits.

The second takes the screenshot:

```rust
{{#include ../../crates/cc-game/src/capture.rs:take_screenshot}}
```

A screenshot is due when the run reaches `--shot-tick` or when the run ends, whichever
comes first. The end of the run counts even when a tick was given: a run that ends
before its shot tick never reaches it, and the game would otherwise wait forever. (With
Step 6's `--shot-after S`, the shot is due instead S seconds of real time after the
start: the editor's searches take seconds, not ticks.) Taking it means spawning an
entity with `Screenshot::primary_window()` and attaching Bevy's
`save_to_disk` observer, which writes the PNG when the render world delivers the image
(*Bevy Beyond Games*, Volume 1, Chapter 24 explains the screenshot pipeline). The tick
is checked in `Update`, after the frame's fixed ticks have run, so a screenshot
requested at tick 690 at 60 fps can be taken at tick 691: the fixed loop ran two ticks
in that frame and passed 690 in between. The printed line reports the actual tick
(`screenshot at tick 691` for the slide in Chapter 8). Step 4 added `--shot-wait N`,
which takes the shot N frames after it is due: the menu never ticks, so a shot of it
is due at tick 0, before anything is drawn, and the results appear a frame after the
run ends.

The shot is a small state machine, `Shot`: `Waiting` until it is due, then
`In(frames)`, counted down once a frame, and `Taken` once `In(0)` has spawned the
screenshot. Taking it also arms the exit, 30 frames later,
whether or not `--exit-on-end` was given: `--screenshot` means "take this picture, then
exit".

The third exits:

```rust
{{#include ../../crates/cc-game/src/capture.rs:count_down}}
```

It counts down the same way and, at zero, writes `AppExit::Success`. The countdown
exists because the screenshot is not saved immediately. Capturing needs the frame to be
rendered, read back from the GPU and encoded, which takes some frames. Exiting in the
same frame would lose the file. Thirty frames is generous. The log shows the
`Screenshot saved` line before the process exits, every time so far.

## How it was built

The instruments were written with the rest of the shell, and they paid for themselves in
the first hour. The first two unattended runs, screenshots of the training course at
ticks 330 and 690, showed everything working (course, runner, predicted paths) and three
problems, two in the HUD and one in the view, none of which a test could have caught.

The first version of the HUD looked like this:

```rust,ignore
// The first version of the HUD style and the speed line.
fn label(size: f32) -> (TextFont, TextColor, TextShadow) {
    (
        TextFont { font_size: FontSize::Px(size), ..default() },
        TextColor(Color::srgb(0.97, 0.97, 0.98)),
        TextShadow::default(),
    )
}

let bar: String =
    "█".repeat(filled.min(bar_len)) + &"·".repeat(bar_len - filled.min(bar_len));
// ...
"speed {:>4.1} m/s {bar}   jump ≈ {:.1} m"
```

On screen:

1. **Boxes instead of characters.** The speed bar was a row of empty boxes, and the help
   line's arrows (`←/→`, `↑`, `↓`) and separators (`·`) were boxes too. The built-in
   font has no glyphs for them. The fix was ASCII everywhere: `#` and `-` for the bar,
   `~` for "about", the words "arrows", "Up" and "Down" in the help line, and `-` in the
   banner.
2. **Doubled text.** The default `TextShadow` is offset enough at this size that every
   line looked printed twice, slightly out of register. Removing the shadow and putting
   the text on a translucent panel made it readable over any background.
3. **The slide pose.** The figure lay behind its hitbox. Chapter 8 tells that story.

The banner moved twice, as a precaution rather than a fix. It started at a fixed offset
from the top, `top: px(190)`, then `px(200)`. With a full event list the
stats panel is about 175 pixels tall, so a fixed offset that close to it would collide
with the panel as soon as the panel grew. It moved to the middle of the screen,
`left: percent(30), top: percent(32)`, which can't collide with the panel. Step 4
centered it across the whole width and gave it, alone, a text shadow (Chapter 13).

The fourth problem, the third in the HUD, came from the next screenshot, mid-jump on
the gaps course. The stats line still gave the jump estimate, 6.0 m, while the runner
was already in the air, where a new jump is impossible. The line now appears only in
`Running`, which is why `update_hud` builds `reach` as an empty string in every other
mode.

Every fix was confirmed the same way the problems were found: rerun the same tape, take
the same screenshot, look at it. The screenshots in this part were first taken again
with the same commands once the fixes were in, at the end of Step 2, and retaken after
Step 10 with the same ticks, so they show today's game: the rigged runner of Chapter 20,
the solver's verdict in the HUD, its route as a pale ghost and the drum lane of
Chapter 15.

## Common pitfalls

- **Computing predictions with a formula.** A formula is what the textbook says, the
  clone is what the referee will do. They differ near edges, walls and beams, which is
  exactly where a player needs the prediction.
- **Mutating the real state while predicting.** `predict` takes `&SimState` and clones.
  A prediction that stepped `run.current` would make the debug view a second referee.
- **Unicode in Bevy's default font.** Anything outside ASCII renders as a box. Use ASCII
  or load a font.
- **Positioning by fixed pixels near content that grows.** Use percentages or layout
  relative to the window.
- **Exiting right after requesting a screenshot.** The image arrives some frames later.
  Wait, then exit.
- **Replaying a tape on the wrong course.** Check the fingerprint before starting.

## Summary

- The debug view draws the referee's body (hitbox) and velocity with gizmos, at the
  interpolated position, in front of the lane.
- Two futures are predicted every frame by cloning `SimState` and stepping it with
  `cc_sim::step`: keep holding (green or red) and jump now (yellow or orange; since
  Step 3, let go now while hanging), with landing markers. The cost is microseconds.
- The HUD is two `bevy_ui` text nodes: stats in a panel and a help line (Step 2 had a
  third, the result banner, which Step 4 moved to the game's phases). It uses ASCII
  only, because Bevy's built-in font has no other glyphs.
- `--tape`, `--record`, `--screenshot`, `--shot-tick`, `--exit-on-end` and `--no-debug`
  make the game scriptable. Tapes are checked against the course's fingerprint.
- The capture plugin prints the summary, writes the tape, takes the screenshot when due
  and waits 30 frames before exiting so the file reaches the disk.
- Screenshot reviews found four problems: missing glyphs, doubled text and a misleading
  jump estimate in the HUD, and a misplaced slide pose. Look at the pictures.

## Exercises

1. Add a third prediction, "slide now", drawn only when a slide could start (running at
   `slide_min_speed` or faster and DOWN not held).
   *Hint:* `predict(track, s, held | Input::DOWN, held)`; choose a color that is
   easy to tell from the other two.
2. Show the timing window of the next jump in the HUD: how many ticks earlier or later
   than now a jump would still succeed.
   *Hint:* call `predict` with JUMP pressed at offsets −10..=10 ticks (step the clone
   ahead first for positive offsets) and count the successes. Chapter 15 builds this
   properly.
3. Load a bundled font and bring back the arrows in the help line.
   *Hint:* `TextFont { font: FontSource::Handle(asset_server.load(...)), .. }`, as
   *Bevy Beyond Games* does for its examples; the font must have the glyphs.
4. Add `--shot-every N` to take a screenshot every N ticks, with numbered file names.
   *Hint:* replace the `Shot` state with the next due tick, and only arm the exit countdown
   after the run ends.
5. Make the capture plugin write the summary as RON next to the tape, so a script can
   compare it with a golden file without parsing the printed line.
   *Hint:* `RunSummary` already implements `Serialize`.

