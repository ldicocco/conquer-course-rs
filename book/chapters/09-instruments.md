# Chapter 9 · Instruments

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
/// How far ahead the prediction looks: 1.5 s.
const PREDICT_TICKS: usize = 180;
/// Draw the debug lines a little in front of the lane, toward the camera.
const Z: f32 = 0.9;

#[derive(Resource)]
pub struct DebugView {
    pub enabled: bool,
}

impl Default for DebugView {
    fn default() -> Self {
        DebugView { enabled: true }
    }
}

pub struct DebugPlugin;

impl Plugin for DebugPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<DebugView>()
            .add_systems(Update, draw_debug.run_if(|d: Res<DebugView>| d.enabled));
    }
}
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
// Hitbox, as the simulator sees it.
let height = s.height(track);
let center = Vec3::new(at.x, at.y + height * 0.5, Z);
gizmos.rect(
    Isometry3d::from_translation(center),
    Vec2::new(p.body_width, height),
    Color::srgb(1.0, 1.0, 1.0),
);

// Velocity, 0.25 s worth.
if s.vx != 0.0 || s.vy != 0.0 {
    gizmos.arrow(
        center,
        center + Vec3::new(s.vx, s.vy, 0.0) * 0.25,
        Color::srgb(0.2, 0.4, 1.0),
    );
}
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
struct Prediction {
    path: Vec<Vec3>,
    landings: Vec<Vec3>,
    ok: bool,
}

/// Step a copy of the run ahead, holding `held` (after `first` for one tick).
fn predict(track: &Track, start: &SimState, first: Input, held: Input) -> Prediction {
    let mut s = start.clone();
    let mut path = vec![Vec3::new(s.x, s.y + s.height(track) * 0.5, Z)];
    let mut landings = Vec::new();
    let mut ok = true;
    let inputs = std::iter::once(first).chain(std::iter::repeat(held));
    for input in inputs.take(PREDICT_TICKS) {
        step(track, &mut s, input);
        path.push(Vec3::new(s.x, s.y + s.height(track) * 0.5, Z));
        if s.events.has(Events::LANDED) {
            landings.push(Vec3::new(s.x, s.y, Z));
        }
        let stopped = s.events.has(Events::BLOCKED) && s.mode == Mode::Running;
        if stopped || s.events.has(Events::HIT) || s.mode == Mode::Fallen {
            ok = false;
            break;
        }
        if s.mode.is_final() {
            break;
        }
    }
    Prediction { path, landings, ok }
}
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
let held = source.input_at(s.tick, held.0);
let keep = predict(track, s, held, held);
let good = Color::srgb(0.1, 0.75, 0.3);
let bad = Color::srgb(0.95, 0.2, 0.15);
gizmos.linestrip(keep.path, if keep.ok { good } else { bad });
for l in keep.landings {
    gizmos.circle(Isometry3d::from_translation(l), 0.15, good);
}

// "Jump now": only meaningful when a press would start a jump. Hanging, the
// other future is "let go now".
let can_jump =
    s.mode == Mode::Running || (s.mode == Mode::Airborne && s.coyote > 0);
let other = if s.mode.is_attached() {
    Some(held.without(Input::GRABS))
} else if can_jump && !held.has(Input::JUMP) {
    Some(held | Input::JUMP)
} else {
    None
};
if let Some(first) = other {
    let rest = first.without(Input::JUMP);
    let jump = predict(track, s, first, rest);
    let color = if jump.ok {
        Color::srgb(1.0, 0.85, 0.2)
    } else {
        Color::srgb(1.0, 0.5, 0.3)
    };
    gizmos.linestrip(jump.path, color.with_alpha(0.8));
    for l in jump.landings {
        gizmos.circle(Isometry3d::from_translation(l), 0.25, color);
    }
}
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
/// Bevy's built-in font covers ASCII only, so the HUD sticks to it.
pub(crate) fn label(size: f32) -> (TextFont, TextColor) {
    (
        TextFont {
            font_size: FontSize::Px(size),
            ..default()
        },
        TextColor(Color::srgb(0.97, 0.97, 0.98)),
    )
}

pub(crate) fn panel() -> BackgroundColor {
    BackgroundColor(Color::srgba(0.05, 0.06, 0.09, 0.6))
}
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
fn spawn_hud(mut commands: Commands) {
    commands.spawn((
        Stats,
        Text::new(""),
        label(17.0),
        panel(),
        Node {
            position_type: PositionType::Absolute,
            left: px(12),
            top: px(12),
            padding: UiRect::axes(px(10), px(6)),
            ..default()
        },
    ));
    commands.spawn((
        Text::new(HELP),
        label(15.0),
        panel(),
        Node {
            position_type: PositionType::Absolute,
            left: px(12),
            bottom: px(12),
            padding: UiRect::axes(px(10), px(4)),
            ..default()
        },
    ));
}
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
fn update_hud(
    run: Res<Run>,
    active: Res<ActiveCourse>,
    log: Res<EventLog>,
    source: Res<InputSource>,
    ghost: Res<Ghost>,
    verdict: Res<Verdict>,
    mut stats: Single<&mut Text, With<Stats>>,
) {
    let s = &run.current;
    let p = &active.track.params;
    let speed = s.vx.abs();
    let bar_len = 20u8;
    let filled = (((speed / p.run_speed) * f32::from(bar_len)).round() as usize)
        .min(bar_len.into());
    let bar = "#".repeat(filled) + &"-".repeat(usize::from(bar_len) - filled);
    // How far a jump started now would carry, by the formula (the debug view shows the
    // simulator's answer).
    let reach = if s.mode == Mode::Running {
        format!("  a jump now carries ~{:.1} m", speed * p.jump_airtime())
    } else {
        String::new()
    };
    // The next warped wall within 30 m, and the run it takes, by the formula.
    let warped = active
        .course
        .pieces
        .iter()
        .filter_map(|piece| match *piece {
            Piece::WarpedWall { x0, top, .. } if x0 > s.x && x0 - s.x < 30.0 => {
                Some((x0, top))
            }
            _ => None,
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .filter(|_| s.mode == Mode::Running)
        .map(|(_, top)| {
            let height = top - s.y;
            let lip = match (
                p.wall_run_speed_needed(height, false),
                p.wall_run_speed_needed(height, true),
            ) {
                (Some(run), Some(jump)) => {
                    format!("reach the lip at {run:.1} m/s, or {jump:.1} with a jump")
                }
                (None, Some(jump)) => {
                    format!("reach the lip only with a jump, at {jump:.1} m/s")
                }
                _ => "the lip is out of reach".to_string(),
            };
            format!("\nwarped wall {height:.1} m: {lip}")
        })
        .unwrap_or_default();
    let replay = if matches!(*source, InputSource::Replay(_)) {
        "  [replay]"
    } else {
        ""
    };
    // Where the ghost is: ahead or behind, or its time once it has finished.
    let ghost = match &ghost.0 {
        Some(g) if g.current.mode == Mode::Finished => {
            format!("\nghost finished in {:.2} s", seconds(g.current.tick))
        }
        Some(g) if g.current.mode == Mode::Fallen => "\nghost fell".to_string(),
        Some(g) => {
            let gap = g.current.x - s.x;
            let side = if gap >= 0.0 { "ahead" } else { "behind" };
            format!("\nghost {:.1} m {side}", gap.abs())
        }
        None => String::new(),
    };
    let recent: Vec<String> = log
        .0
        .iter()
        .rev()
        .take(4)
        .map(|&(tick, e)| format!("  {:>6.2} s  {}", seconds(tick), event_names(e)))
        .collect();
    stats.0 = format!(
        "{}{replay}\n\
         time {:>6.2} s    x {:>6.1} / {:.0} m\n\
         speed {:>4.1} m/s [{bar}]{reach}{warped}{ghost}\n\
         {}\n\
         {}\n\
         {}",
        crate::display_name(&active.course),
        seconds(s.tick),
        s.x,
        active.course.finish_x,
        speed,
        verdict_line(&verdict),
        mode_name(s.mode),
        recent.join("\n"),
    );
}

/// The solver's verdict in one line (Step 5).
pub fn verdict_line(verdict: &Verdict) -> String {
    match verdict {
        Verdict::Idle => String::new(),
        Verdict::Searching { expanded } => {
            format!("solver: searching ({expanded} nodes)")
        }
        Verdict::Measuring { route, .. } => format!(
            "solver: fastest {:.2} s; measuring the windows",
            seconds(route.ticks)
        ),
        Verdict::Solved { route, windows, .. } => {
            let hardest = cc_solve::difficulty(windows).map_or(String::new(), |d| {
                format!(
                    ", hardest press {} ms",
                    d.narrowest * 1000 / cc_sim::TICK_HZ
                )
            });
            format!("solver: fastest {:.2} s{hardest}", seconds(route.ticks))
        }
        Verdict::NoRoute { farthest, .. } => {
            format!("solver: no route; stuck at x = {farthest:.1} m")
        }
    }
}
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
#[derive(Parser)]
#[command(about = "Play a ConquerCourse course")]
struct Args {
    /// Course name in assets/courses/ or a path.
    #[arg(long, default_value = "training")]
    course: String,
    /// Replay this tape (a .tape.ron or a golden file) instead of reading the keyboard.
    #[arg(long)]
    tape: Option<PathBuf>,
    /// Write the run's tape here when it ends.
    #[arg(long)]
    record: Option<PathBuf>,
    /// Save a screenshot here, then exit.
    #[arg(long)]
    screenshot: Option<PathBuf>,
    /// Tick of the screenshot (default, and at the latest: when the run ends).
    #[arg(long)]
    shot_tick: Option<u32>,
    /// Take the screenshot this many frames after it is due.
    #[arg(long, default_value_t = 0)]
    shot_wait: u32,
    /// Exit when the run ends.
    #[arg(long)]
    exit_on_end: bool,
    /// Start with the debug view hidden.
    #[arg(long)]
    no_debug: bool,
    /// Race this tape as the ghost (a .tape.ron or a golden file).
    #[arg(long)]
    ghost: Option<PathBuf>,
    /// Play a share link: a whole URL or its query string (quote it in the shell).
    #[arg(long, conflicts_with = "course")]
    link: Option<String>,
    /// Keep no best runs: load none from ~/.conquer-course/, save none.
    #[arg(long)]
    fresh: bool,
    /// Printed in front of share links, e.g. the address of the web build.
    #[arg(long, default_value = "")]
    share_base: String,
    /// Open the World Editor at once (Step 6).
    #[arg(long)]
    edit: bool,
    /// With --edit: start "make it easier" (`easier`) or "suggest fixes" (`fix`).
    #[arg(long, requires = "edit")]
    edit_run: Option<EditorStart>,
    /// Take the screenshot this many seconds after the start, instead of at a tick.
    #[arg(long)]
    shot_after: Option<f32>,
    /// Open the Dojo and Labs on a tab: jump, swing, energy, search, timing or
    /// determinism (Step 7).
    #[arg(long)]
    lab: Option<Tab>,
    /// Follow the runner this many times closer than usual (e.g. 3 for a close-up
    /// of the character).
    #[arg(long, default_value_t = 1.0)]
    zoom: f32,
    /// Hide the HUD, the drum lane and the screens: pictures of the scene alone.
    #[arg(long)]
    no_ui: bool,
    /// The leaderboard server (Step 9), e.g. http://127.0.0.1:3000. Without it the
    /// game has no leaderboard.
    #[arg(long)]
    server: Option<String>,
    /// Time of day: morning, noon, golden or dusk (Step 10; T cycles them).
    #[arg(long, default_value = "noon")]
    time_of_day: TimeOfDay,
    /// Start beside the lane (`side`) or in first person (`first`; C switches).
    #[arg(long, default_value = "side")]
    camera: CameraMode,
    /// Film the --tape into this directory: one PNG per frame, rendered offscreen
    /// with a fixed clock (Step 10).
    #[arg(long, requires = "tape")]
    film: Option<PathBuf>,
    /// Frames per second of the film.
    #[arg(long, default_value_t = 60)]
    fps: u32,
    /// The film's shot list (RON); by default wide, following, then close.
    #[arg(long, requires = "film")]
    shots: Option<PathBuf>,
    /// The film's size in pixels.
    #[arg(long, default_value = "1280x720")]
    size: String,
}
```

This chapter uses the first eight; the options of later steps (`--ghost`, `--link`,
`--edit`, `--lab`, `--zoom`, `--server`, `--film` and the rest) are explained in their
chapters, and Appendix B lists them all with the rest of the project's commands.
Courses are found by path, by name in `assets/courses/`, or else among the built-in
copies compiled into the game (always, in a browser; Chapter 13). Tapes can be plain
tapes or golden files. The loaders are in `lib.rs`:

```rust
/// Load a tape from a `.tape.ron` file or from a golden file.
pub fn load_tape(path: &Path) -> Result<Tape, LoadError> {
    let text = std::fs::read_to_string(path).map_err(at(path))?;
    if let Ok(golden) = ron::from_str::<Golden>(&text) {
        return Ok(golden.tape);
    }
    ron::from_str::<Tape>(&text).map_err(at(path))
}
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
// A tape recorded on another course would replay as nonsense: refuse it.
let tape_for_course = |path: &Path| -> Result<Tape> {
    let tape = cc_game::load_tape(path)?;
    if tape.course != course.fingerprint() {
        let message = format!("{} was recorded on another course", path.display());
        return Err(message.into());
    }
    Ok(tape)
};
let source = match &args.tape {
    None => InputSource::Live,
    Some(path) => InputSource::Replay(tape_for_course(path)?),
};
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
fn run(launch: Launch) -> ExitCode {
    // A replay starts at once (scripts, screenshots); play starts at the menu.
    let start = match launch.source {
        InputSource::Replay(_) => Phase::Running,
        InputSource::Live if launch.start_editing => Phase::Edit,
        InputSource::Live if launch.lab.is_some() => Phase::Lab,
        InputSource::Live => Phase::Menu,
    };
    let mut app = App::new();
    app.add_plugins(DefaultPlugins.set(WindowPlugin {
        primary_window: Some(Window {
            title: format!("ConquerCourse · {}", cc_game::display_name(&launch.course)),
            // In a browser: draw into the page's canvas and follow its size.
            canvas: Some("#game".to_string()),
            fit_canvas_to_parent: true,
            ..default()
        }),
        ..default()
    }))
    .add_plugins((
        RunPlugin {
            course: launch.course,
            source: launch.source,
            start,
        },
        KeyboardPlugin,
        ViewPlugin,
        CharacterPlugin,
        DebugPlugin,
        HudPlugin,
        FlowPlugin(launch.flow.clone()),
        CapturePlugin(launch.capture),
        SolverPlugin(SolveMode::for_platform()),
        DrumPlugin,
        EditorPlugin(launch.edit),
        LabPlugin(launch.lab.unwrap_or_default()),
        BoardPlugin(ServerSettings {
            url: launch.server,
            store: launch.flow.store,
        }),
        SkyPlugin(launch.time),
    ))
    .insert_resource(launch.camera)
    .insert_resource(Ghost(launch.ghost))
    .insert_resource(CameraZoom(launch.zoom))
    .insert_resource(DebugView {
        enabled: launch.debug,
    });
    match app.run() {
        AppExit::Success => ExitCode::SUCCESS,
        AppExit::Error(_) => ExitCode::FAILURE,
    }
}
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
#[derive(Resource, Clone, Debug, Default)]
pub struct CaptureSettings {
    /// Write the run's tape here when it ends.
    pub record: Option<PathBuf>,
    /// Save a screenshot here...
    pub screenshot: Option<PathBuf>,
    /// ...at this tick, or when the run ends if that comes first; then exit.
    pub shot_tick: Option<u32>,
    /// ...and this many frames later (Step 4: the menu never ticks, and the results
    /// appear a frame after the run ends).
    pub shot_wait: u32,
    /// Or: this many seconds after the start (Step 6: the editor's searches take
    /// seconds, not ticks).
    pub shot_after: Option<f32>,
    /// Exit when the run ends (after the screenshot, if any).
    pub exit_on_end: bool,
    /// Hide the HUD, the drum lane and the screens: pictures of the scene alone
    /// (Step 8: the character's close-ups in the book).
    pub hide_ui: bool,
}

/// Where the screenshot is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Shot {
    #[default]
    Waiting,
    /// Due: taken this many frames from now.
    In(u32),
    Taken,
}

#[derive(Resource, Default)]
struct CaptureState {
    shot: Shot,
    /// Frames left before exiting, so the screenshot has time to reach the disk.
    exit_in: Option<u32>,
}
```

Three systems run in a chain every frame:

```rust
pub struct CapturePlugin(pub CaptureSettings);

impl Plugin for CapturePlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(self.0.clone())
            .init_resource::<CaptureState>()
            .add_systems(Update, (on_run_ended, take_screenshot, count_down).chain())
            .add_systems(
                Update,
                hide_ui.run_if(|settings: Res<CaptureSettings>| settings.hide_ui),
            );
    }
}

/// Take every top-level UI node out of the layout. Other systems show and hide
/// parts of the UI with `Visibility`; `display` is left to this one.
fn hide_ui(mut roots: Query<&mut Node, Without<ChildOf>>) {
    for mut node in &mut roots {
        if node.display != Display::None {
            node.display = Display::None;
        }
    }
}
```

The fourth, `hide_ui`, runs only with Step 8's `--no-ui`: it takes every top-level UI
node out of the layout, so a screenshot shows the scene alone (the close-ups of the
character in Chapter 20). It sets `display` rather than `Visibility`, because other
systems show and hide parts of the UI with `Visibility` and would undo it.

The first reacts to the end of a run:

```rust
fn on_run_ended(
    mut ended: MessageReader<RunEnded>,
    run: Res<Run>,
    settings: Res<CaptureSettings>,
    mut state: ResMut<CaptureState>,
) {
    for RunEnded(summary) in ended.read() {
        println!(
            "run ended: {:?} after {} ticks ({:.3} s), hash {:016x}, {} presses",
            summary.outcome,
            summary.ticks,
            cc_sim::seconds(summary.ticks),
            summary.final_hash,
            run.tape.presses()
        );
        if let Some(path) = &settings.record {
            match write_tape(path, &run.tape) {
                Ok(()) => println!("tape written to {}", path.display()),
                Err(e) => eprintln!("cannot write {}: {e}", path.display()),
            }
        }
        if settings.exit_on_end
            && settings.screenshot.is_none()
            && state.exit_in.is_none()
        {
            state.exit_in = Some(2);
        }
    }
}
```

It reads the `RunEnded` message that `step_run` sends from `FixedUpdate` (Chapter 7) and
prints the summary, the line you saw above. If `--record` was given, it writes the
run's tape as RON. If the game should exit at the end and no screenshot is pending, it
arms a two-frame countdown. A replayed tape that never finishes or falls still ends,
`TimedOut` after ten minutes of ticks (Chapter 7), so `--exit-on-end` always exits.

The second takes the screenshot:

```rust
fn take_screenshot(
    mut commands: Commands,
    time: Res<Time<Real>>,
    run: Res<Run>,
    settings: Res<CaptureSettings>,
    mut state: ResMut<CaptureState>,
) {
    let Some(path) = &settings.screenshot else {
        return;
    };
    if state.shot == Shot::Taken {
        return;
    }
    // At the shot tick, or at the end of the run: a run that ends before the shot
    // tick never reaches it, and the app would wait forever.
    let ended = run.summary.is_some();
    let due = match settings.shot_after {
        Some(seconds) => time.elapsed_secs() >= seconds,
        None => {
            ended
                || settings
                    .shot_tick
                    .is_some_and(|tick| run.current.tick >= tick)
        }
    };
    if due && state.shot == Shot::Waiting {
        state.shot = Shot::In(settings.shot_wait);
    }
    match state.shot {
        Shot::In(0) => {
            commands
                .spawn(Screenshot::primary_window())
                .observe(save_to_disk(path.clone()));
            println!(
                "screenshot at tick {} → {}",
                run.current.tick,
                path.display()
            );
            state.shot = Shot::Taken;
            state.exit_in = Some(30);
        }
        Shot::In(frames) => state.shot = Shot::In(frames - 1),
        Shot::Waiting | Shot::Taken => {}
    }
}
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
fn count_down(mut state: ResMut<CaptureState>, mut exit: MessageWriter<AppExit>) {
    match &mut state.exit_in {
        Some(0) => {
            exit.write(AppExit::Success);
        }
        Some(frames) => *frames -= 1,
        None => {}
    }
}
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

```rust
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

