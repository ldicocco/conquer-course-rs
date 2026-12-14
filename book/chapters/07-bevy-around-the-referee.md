# Chapter 7 · Bevy Around the Referee

By the end of Part II the project had a referee and no game. `cc-sim` could step a
run 60 million times a second, replay a tape bit for bit and judge a course, and
`cc-cli` could print all of that to a terminal. Nobody could play it. Step 2 of the plan
adds the game shell: a window, a keyboard, a 3D view, a debug overlay and a HUD, built
with Bevy 0.20.

The shell has one rule, and every design decision in this part follows from it:
**the game never decides anything.** It reads the keyboard and draws pictures. Every
rule of movement, every collision and every verdict lives in `cc-sim`, which doesn't
know Bevy exists. If the game and the command-line tool ever disagree about a run, the
game is wrong by definition, and a test should catch it.

This chapter covers the boundary between the two: how a 120 Hz simulator is driven by
Bevy's fixed clock, how keys become the held-button mask that `step` expects, and how
a headless test proves that the wiring doesn't change a single bit of a run. Chapter 8
covers the view, and Chapter 9 the instruments (debug view, HUD and unattended runs).

**In this chapter you will learn:**

- why the game crate (`cc-game`) is a thin shell, and what "never decides anything"
  means in code;
- how `RunPlugin` steps the simulator in `FixedUpdate` at exactly 120 Hz, and what it
  keeps for the view;
- why the fixed step reads a held mask (`HeldInput`) and not `just_pressed`, and how
  leafwing-input-manager fills that mask;
- how a headless Bevy app replays golden tapes at three frame rates and through the
  live input path, and what it proves;
- how the workspace keeps Bevy out of the simulator's fast build loop
  (`default-members`, profiles);
- how Step 2 was actually built: a background prebuild, one compile error, and tests
  that passed the first time.

## A shell, not a game engine

Bevy is a game engine, and the obvious way to build a platformer with it is to make the
runner an entity with a `Transform`, a velocity component and a physics body, and to
let systems move it. That design would give up everything Part II established. The
runner's position would be a `Transform`, written by systems whose order Bevy is free
to choose within the constraints you give it. The physics would run at whatever rate
the schedule runs it. A replay would need the whole ECS world, and the server of Step 9
would need Bevy to check a run.

The project inverts the relationship. The simulation state is a plain Rust value,
`cc_sim::SimState`, owned by a Bevy *resource*. Bevy's job is to call `cc_sim::step`
at the right moments with the right input, and to draw whatever state results. The
ECS is used for what it is good at (the scene, the camera, the text and the overlays)
and not for the thing that has to be exact.

In Step 2, `cc-game` had six modules, listed at the top of
`crates/cc-game/src/lib.rs`:

- `run`: the simulator stepped at 120 Hz in `FixedUpdate`. It needs no window, no
  renderer and no keyboard, so tests use it alone.
- `keyboard`: keys to the held-button mask, with leafwing-input-manager.
- `view`: the course and the runner in 3D, interpolated between ticks, and the camera
  (Chapter 8).
- `debug`, `hud` and `capture`: the instruments (Chapter 9).

Later steps added twelve more (the menu and its phases, the rigged character, the
solver, the editor, the labs, the leaderboard, the sky and films, and their helpers),
and the list at the top of `lib.rs` names them all. None of them changes the shape
described here. Only `run` and `keyboard` touch the simulator's inputs, and only `run`
advances the run. Everything else reads. Where another module calls `step` (the debug
view's predictions in Chapter 9, later the solver and the editor), it steps a copy.

The rule "the game never decides anything" has a precise meaning: no system in
`cc-game` writes a value that `step` later reads, except `HeldInput`, which is the
player's hands, and the fresh state at the spawn that a new run starts from. Smoothing,
camera motion, poses and predictions all happen downstream of the state and never flow
back into it. That is also what makes it safe to give `cc-game` a different lint policy
from `cc-sim`, as "How it was built" shows.

## The run as resources

`crates/cc-game/src/run.rs` starts with the data the shell keeps. The course is stored
twice, as the designer wrote it and as the simulator steps it:

```rust
/// The course being played, as written and as compiled for stepping.
#[derive(Resource)]
pub struct ActiveCourse {
    pub course: Course,
    pub track: Track,
    /// The name of the built-in course this is, if it is one, unchanged: share links
    /// then name it instead of carrying it.
    pub builtin: Option<&'static str>,
}

impl ActiveCourse {
    pub fn new(course: Course) -> ActiveCourse {
        ActiveCourse {
            track: Track::new(&course),
            builtin: crate::builtin_name(&course),
            course,
        }
    }
}
```

`Course` is what the HUD needs (the name, the finish line) and `Track` is what `step`
needs (the solid boxes, the parameters, the fingerprint). Chapter 3 explains why the two
are separate types. Here it is enough that `Track::new` runs once, when the plugin is
built (or when the course is changed), and never during a run. The third field,
`builtin`, came with Step 4's share links: a built-in course is named in a link instead
of being carried in it (Chapter 13).

The run itself is a second resource:

```rust
/// The run in progress. `prev` and `current` are the states before and after the last
/// tick; the view interpolates between them.
#[derive(Resource)]
pub struct Run {
    pub prev: SimState,
    pub current: SimState,
    /// Every input of this run, as it happened.
    pub tape: Tape,
    /// Set once, when the run ends (finish or fall).
    pub summary: Option<RunSummary>,
}
```

There are two states, not one. `current` is the state after the last tick, the only one
the referee cares about. `prev` is the state before it, kept for the view: the
simulator ticks 120 times a second and the screen refreshes at its own rate, so the
view draws the runner somewhere between `prev` and `current` (Chapter 8). Keeping
`prev` costs one `clone` per tick, which for a struct of a dozen numbers is nothing.

The `tape` records every input of the run as it happens, in the run-length format of
Chapter 5. It is what makes a live run reproducible: when the run ends, the tape plus
the course is a complete description of it, which the command-line tool, the ghost of
Step 4 or the server of Step 9 can replay. `summary` is set once, when the run ends;
until then it is `None`.

A new run starts from the spawn, with `prev` equal to `current`, so the first frame has
nothing to interpolate:

```rust
impl Run {
    pub fn new(track: &Track) -> Run {
        let spawn = SimState::spawn(track);
        Run {
            prev: spawn.clone(),
            current: spawn,
            tape: Tape::new(track.fingerprint),
            summary: None,
        }
    }
}
```

Where the inputs come from is a third resource:

```rust
/// Where the inputs of the run come from.
#[derive(Resource, Clone, Debug)]
pub enum InputSource {
    /// [`HeldInput`], written every frame by the keyboard plugin.
    Live,
    /// A recorded tape (ghost, demo, test).
    Replay(Tape),
}

impl InputSource {
    /// The input for `tick`: the `live` mask, or the tape's input at that tick.
    pub fn input_at(&self, tick: u32, live: Input) -> Input {
        match self {
            InputSource::Live => live,
            InputSource::Replay(tape) => tape.input_at(tick),
        }
    }
}

/// The buttons held right now. The simulator derives presses itself, so this is all
/// the fixed step needs from the keyboard: no `just_pressed` inside `FixedUpdate`.
#[derive(Resource, Default, Clone, Copy, Debug)]
pub struct HeldInput(pub Input);
```

`InputSource::Live` reads `HeldInput`, which the keyboard plugin writes every frame.
`InputSource::Replay` reads a tape, which is how `cc-game --tape` plays a golden file;
since Step 4 a second runner, the ghost, reads its own tape the same way (Chapter 13).
The fixed step doesn't care which source it gets: both produce an `Input` for the
current tick.

`HeldInput` is the whole interface between the keyboard and the referee: one `u16`
bitmask of the buttons held right now. Its doc comment states the design decision this
chapter spends a section on: no `just_pressed` inside `FixedUpdate`.

The remaining types are the messages and the event log:

```rust
/// Recent simulator events, newest last, for the HUD.
#[derive(Resource, Default)]
pub struct EventLog(pub VecDeque<(u32, Events)>);

/// Sent once when a run finishes or falls.
#[derive(Message, Clone, Copy, Debug)]
pub struct RunEnded(pub RunSummary);

/// The simulator steps inside `FixedUpdate`: the run, then the ghost.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct SimStep;
```

`EventLog` keeps the events of the last 32 ticks that had any, each with its tick, for
the HUD's "recent events" list. `RunEnded` is sent once, when the run finishes or
falls; Chapter 9's capture plugin listens for it to print the summary and write the
tape. `SimStep` is a system set around the step, so that later steps can order their
own fixed-step systems before or after it; since Step 4 it holds the run's step and the
ghost's (Chapter 13).
In Step 2 the file also had a `RestartRun` message, the request the R key sent; the
section on restarting below tells what replaced it. *Bevy Beyond Games*, Volume 1,
Chapter 7 covers messages, and Chapter 6 covers system sets.

## RunPlugin: the referee on Bevy's fixed clock

The plugin ties these together:

```rust
pub struct RunPlugin {
    pub course: Course,
    pub source: InputSource,
    /// The first phase: `Menu` for play, `Running` for replays and tests.
    pub start: Phase,
}

impl Plugin for RunPlugin {
    fn build(&self, app: &mut App) {
        let active = ActiveCourse::new(self.course.clone());
        app.insert_resource(Time::<Fixed>::from_hz(f64::from(TICK_HZ)))
            .insert_resource(Run::new(&active.track))
            .insert_resource(active)
            .insert_resource(self.source.clone())
            .insert_state(self.start)
            .init_resource::<Ghost>()
            .init_resource::<HeldInput>()
            .init_resource::<EventLog>()
            .add_message::<RunEnded>()
            .add_systems(
                FixedUpdate,
                (step_run, step_ghost)
                    .chain()
                    .in_set(SimStep)
                    .run_if(in_state(Phase::Running)),
            )
            .add_systems(OnEnter(Phase::Menu), restart_run)
            .add_systems(OnEnter(Phase::Edit), restart_run)
            .add_systems(OnEnter(Phase::Countdown), restart_run)
            .add_systems(OnEnter(Phase::Ended), freeze);
    }
}
```

The plugin as shown is the current one. Since Step 4 it also starts the game in a
`Phase` (a Bevy state), adds the ghost, runs the step only while the phase is `Running`,
and resets the run on entering a phase; Step 6 added the reset on entering the editor's
`Edit` phase. Chapter 13 explains the phases; this chapter is about the clock and the
step.

The first resource it inserts matters most. `Time::<Fixed>::from_hz` sets Bevy's fixed
timestep to 1/120 s, the simulator's tick (`cc_sim::TICK_HZ`, defined once in
`cc-sim`):

```rust
/// Ticks per simulated second.
pub const TICK_HZ: u32 = 120;
/// Length of one tick in seconds.
pub const DT: f32 = 1.0 / TICK_HZ as f32;
```

Bevy's default fixed rate is 64 Hz. Passing `f64::from(TICK_HZ)` rather than typing
`120.0` keeps the two in step if the tick rate ever changes; `f64::from` is a lossless
conversion from `u32`, so no `as` cast is needed.

Recall how Bevy's fixed timestep works (*Bevy Beyond Games*, Volume 1, Chapter 9
explains it in depth). Every frame, the main schedule runs `RunFixedMainLoop`, which
adds the frame's virtual-time delta to an accumulator and then runs the `FixedUpdate`
schedule as many times as whole timesteps fit in it, zero or more. What is left over is
the *overstep*. At 60 frames per second each frame adds 16.7 ms, so `FixedUpdate` runs
twice per frame. At 120 it runs once, and at 37 it runs three or four times. Each run
of `FixedUpdate` is one tick of the simulator, and the accumulator guarantees that over
time there are exactly 120 of them per second of virtual time, whatever the frame rate.

The step itself is one system:

```rust
/// One tick of the referee.
fn step_run(
    active: Res<ActiveCourse>,
    source: Res<InputSource>,
    held: Res<HeldInput>,
    mut run: ResMut<Run>,
    mut log: ResMut<EventLog>,
    mut ended: MessageWriter<RunEnded>,
    mut phase: ResMut<NextState<Phase>>,
) {
    let run = &mut *run;
    if run.summary.is_some() {
        // Ticks left in this frame after the end: `Ended` starts next frame.
        return;
    }
    let input = source.input_at(run.current.tick, held.0);
    run.tape.record(run.current.tick, input);
    run.prev = run.current.clone();
    step(&active.track, &mut run.current, input);

    if !run.current.events.is_empty() {
        log.0.push_back((run.current.tick, run.current.events));
        if log.0.len() > LOG_LEN {
            log.0.pop_front();
        }
    }
    // A replay that neither finishes nor falls runs out of time where
    // `cc_sim::replay` stops it, with the same summary. A live run never does.
    let out_of_time = matches!(*source, InputSource::Replay(_))
        && run.current.tick >= MAX_REPLAY_TICKS;
    if run.current.mode.is_final() || out_of_time {
        let summary = summarize(&run.current);
        run.summary = Some(summary);
        ended.write(RunEnded(summary));
        phase.set(Phase::Ended);
    }
}
```

In order:

1. If the run is over, return. A frame can hold several ticks, and the ones after the
   end must do nothing. (In Step 2 this branch also copied `current` into `prev`, so a
   finished run stood still on screen instead of being interpolated forever between its
   last two states; since Step 4 that is done once, on entering the `Ended` phase.)
2. Choose the input with `InputSource::input_at`: the held mask for a live run, the
   tape's input at the current tick for a replay. `tape.input_at(tick)` is the same
   lookup the command-line replay uses, so a replay inside Bevy and a replay in
   `cc-cli` read the same inputs.
3. Record the input on the run's own tape, at the tick it applies to. For a replay this
   rebuilds the input tape, and the wiring test below checks that it is identical.
4. Keep `prev`, then call `cc_sim::step`. This is the only place in the whole game that
   advances the run.
5. Log any events for the HUD, dropping the oldest entry beyond `LOG_LEN` (32).
6. If the run just ended, compute the summary with `cc_sim::summarize`, the same
   function `replay` uses, store it, send `RunEnded`, and ask for the `Ended` phase.
   The phase changes in the next frame's `StateTransition`, which is why the first
   branch must stop the ticks still left in this one. A replay also ends when it
   reaches `MAX_REPLAY_TICKS` (ten minutes, the limit of `cc-cli run`) without
   finishing or falling: `summarize` calls that `TimedOut`, as `replay` would, and
   scripts that wait for the end (Chapter 9) don't wait forever. A live run has no
   limit.

Each tick does a little bookkeeping around one call into the referee, and none of the
bookkeeping feeds back into it.

`let run = &mut *run;` at the top is a small Rust detail worth knowing. `ResMut<Run>`
dereferences to `Run`, but each access through it goes through `DerefMut`, and the
borrow checker can't see that `run.prev` and `run.current` are disjoint fields when
both are reached through the smart pointer. Reborrowing once as a plain `&mut Run`
lets the rest of the function borrow fields separately, as in
`step(&active.track, &mut run.current, input)` next to `run.tape.record(...)`.

Restarting is the other way the run changes. In Step 2 it was a system in `PreUpdate`
that read a `RestartRun` message:

```rust
// Step 2's restart (replaced in Step 4).
fn restart_run(
    mut requests: MessageReader<RestartRun>,
    active: Res<ActiveCourse>,
    mut run: ResMut<Run>,
    mut log: ResMut<EventLog>,
) {
    if !requests.is_empty() {
        requests.clear();
        *run = Run::new(&active.track);
        log.0.clear();
    }
}
```

The restart ran in `PreUpdate`, before the fixed loop, so it could never land between
two ticks. The keyboard system that sent `RestartRun` also ran in `PreUpdate`, and two
systems in the same schedule with no ordering between them may run in either order. So
`restart_run` sat in a public set, `ApplyRestart`, and the keyboard plugin ordered its
system `.before(ApplyRestart)`. Without that, the restart could wait
one frame while the old run went on ticking. With it, the first tick after R was
pressed was tick 0 of the new run.

Step 4 made restarting a change of phase, and the set went away. The R key now asks
for the `Countdown` phase, and the reset runs when the game enters it (or enters the
menu, or the editor):

```rust
/// Entering `Menu`, `Edit` or `Countdown`: a fresh run from the spawn, and the ghost
/// back at the start.
/// State transitions run after `PreUpdate` (where keys are read) and before the fixed
/// loop, so a restart never waits a frame and never lands between two ticks.
fn restart_run(
    active: Res<ActiveCourse>,
    mut run: ResMut<Run>,
    mut ghost: ResMut<Ghost>,
    mut log: ResMut<EventLog>,
) {
    *run = Run::new(&active.track);
    if let Some(ghost) = &mut ghost.0 {
        ghost.rewind(&active.track);
    }
    log.0.clear();
}

/// Entering `Ended`: nothing moves, so the view stops interpolating.
fn freeze(mut run: ResMut<Run>, mut ghost: ResMut<Ghost>) {
    run.prev = run.current.clone();
    if let Some(ghost) = &mut ghost.0 {
        ghost.prev = ghost.current.clone();
    }
}
```

The guarantee is the same, and now it comes from Bevy's main schedule instead of a set
of the project's own: `StatesPlugin` inserts `StateTransition` right after `PreUpdate`,
where keys are read, and so before `RunFixedMainLoop`. A phase asked for in `PreUpdate`
is entered, and the run reset, in the same frame, before any tick. The listing ends
with `freeze`, the copy of `current` into `prev` on entering `Ended` that the first item
of the list above mentioned. Chapter 13 has the rest of the phases.

![One frame of cc-game: the keyboard writes a held mask in PreUpdate, a phase asked for there is entered (and the run reset) before the fixed loop, the fixed loop calls cc_sim::step zero or more times, and the systems in Update only read the run.](../images/ch07-frame.svg)

## Held buttons, not presses

The design decision with the most consequences in this crate looks like a detail: the
fixed step reads `HeldInput`, a mask of buttons held *now*, and never asks "was jump
just pressed?".

The problem it avoids is a classic one. A key press is an event that happens in a
frame. Bevy's `ButtonInput<KeyCode>` (and leafwing's `ActionState`) report
`just_pressed` for exactly one frame. `FixedUpdate`, though, does not run once per
frame: it runs zero, one or several times. Read `just_pressed` inside a fixed system
naively and two things go wrong:

- In a frame where the accumulator holds less than one timestep, `FixedUpdate` doesn't
  run at all, and a press made in that frame is never seen. The jump is lost.
- In a frame where `FixedUpdate` runs twice, both ticks see the same `just_pressed`, and
  a single press acts twice.

Both depend on the frame rate, so the same keystrokes give different runs on a fast
machine and a slow one. That is exactly what Part II's determinism forbids.

leafwing-input-manager 0.22 knows about this problem and has its own answer. Its plugin
registers systems in `RunFixedMainLoop` (`swap_to_fixed_update` before the fixed loop,
`swap_to_update` after it) that keep a separate copy of the action state for fixed-step
systems, so that a press shows up as `just_pressed` in the first fixed tick that runs
after it. That would solve the lost and doubled presses for a game that reads actions
inside `FixedUpdate`.

The project still doesn't use it, for a reason that goes beyond correctness. The
simulator's contract, set in Chapter 4, is that `step` receives the buttons *held*
during the tick and derives presses itself, from `prev_input`:

```rust
/// Buttons held now that were not held in `previous`.
pub const fn pressed_since(self, previous: Input) -> Input {
    Input(self.0 & !previous.0)
}
```

A tape stores held masks, a replay feeds held masks, and the autopilot of Chapter 6
produces held masks. If the game handed the simulator presses computed by an input
library, there would be two definitions of "a press": leafwing's, for live play, and
`cc-sim`'s, for everything else. They might agree today and disagree after an update to
either crate. Passing held masks means there is only one definition, inside the
referee, and live play is just another source of held masks. The edge detection that
matters runs in the same code for a player, a tape, a test and, in Step 9, a server.

There is one remaining gap, and the code accepts it knowingly. The keyboard is sampled
once per frame. A key pressed and released between two frames, faster than about 8 ms
at 120 fps or 17 ms at 60, never shows up as held, so the simulator never sees it. In
practice a human tap lasts longer than a frame, and the development log (Appendix G)
records the gap as an accepted limit, to revisit if it shows up in play.

## Keys to a mask with leafwing-input-manager

`crates/cc-game/src/keyboard.rs` turns keys into that mask. The choice of crate follows
*Bevy Beyond Games*, Volume 3, Chapter 5: for one context with a fixed set of actions,
leafwing-input-manager's polling model is simpler than bevy_enhanced_input's contexts
and observers. The actions are an enum:

```rust
#[derive(Actionlike, Clone, Copy, PartialEq, Eq, Hash, Debug, Reflect)]
pub enum Action {
    Left,
    Right,
    Jump,
    Down,
    GrabLeft,
    GrabRight,
    Restart,
    ToggleDebug,
    // Step 4: the menu and the results screen (see `flow.rs`).
    Start,
    Back,
    MenuUp,
    MenuDown,
    Share,
    /// Step 6: open the World Editor.
    Edit,
    /// Step 7: open the Dojo and the Labs.
    Lab,
    /// Step 9: rank the run that just ended on the server.
    Publish,
    /// Step 9: the leaderboard of all time, or of this week.
    BoardPeriod,
    /// Step 10: the next time of day.
    TimeOfDay,
    /// Step 10: the side camera, or first person.
    Camera,
}

impl Action {
    /// The actions that hold a simulator button, and the button each one holds.
    const BUTTONS: [(Action, Input); 6] = [
        (Action::Left, Input::LEFT),
        (Action::Right, Input::RIGHT),
        (Action::Jump, Input::JUMP),
        (Action::Down, Input::DOWN),
        (Action::GrabLeft, Input::GRAB_L),
        (Action::GrabRight, Input::GRAB_R),
    ];
}
```

Six actions hold a simulator button. The others are commands for the shell and never
reach the simulator: `Restart` and `ToggleDebug` since Step 2; Step 4's `Start`,
`Back`, `MenuUp`, `MenuDown` and `Share` for the menu and the results (Chapter 13); and
the later steps' `Edit` (Chapter 16), `Lab` (Chapters 18 and 19), `Publish` and
`BoardPeriod` (Chapter 21), `TimeOfDay` and `Camera` (Chapter 22). `BUTTONS` pairs each of the six
with the button it holds. The list is explicit because leafwing 0.22's `Actionlike` no
longer provides a way to enumerate variants (see "How it was built" below), and an
explicit list is clearer anyway: it says which actions are part of the simulator's
input.

The bindings are a default input map:

```rust
pub fn default_map() -> InputMap<Action> {
    InputMap::new([
        (Action::Left, KeyCode::KeyA),
        (Action::Left, KeyCode::ArrowLeft),
        (Action::Right, KeyCode::KeyD),
        (Action::Right, KeyCode::ArrowRight),
        (Action::Jump, KeyCode::KeyW),
        (Action::Jump, KeyCode::ArrowUp),
        (Action::Jump, KeyCode::Space),
        (Action::Down, KeyCode::KeyS),
        (Action::Down, KeyCode::ArrowDown),
        (Action::GrabLeft, KeyCode::KeyQ),
        (Action::GrabRight, KeyCode::KeyE),
        (Action::Restart, KeyCode::KeyR),
        (Action::ToggleDebug, KeyCode::Tab),
        (Action::Start, KeyCode::Enter),
        (Action::Start, KeyCode::NumpadEnter),
        (Action::Back, KeyCode::Escape),
        // A key may serve two actions: W and S move the run and the menu's cursor.
        (Action::MenuUp, KeyCode::ArrowUp),
        (Action::MenuUp, KeyCode::KeyW),
        (Action::MenuDown, KeyCode::ArrowDown),
        (Action::MenuDown, KeyCode::KeyS),
        (Action::Share, KeyCode::KeyL),
        (Action::Edit, KeyCode::F2),
        (Action::Lab, KeyCode::F3),
        (Action::Publish, KeyCode::KeyP),
        (Action::BoardPeriod, KeyCode::KeyB),
        (Action::TimeOfDay, KeyCode::KeyT),
        (Action::Camera, KeyCode::KeyC),
    ])
}
```

Every direction has two keys, WASD for players who keep a hand on the left of the
keyboard and the arrows for those who don't, and jump has a third, the space bar. A key
may serve two actions: since Step 4, W, S and the up and down arrows also move the
menu's cursor, which is harmless because no tick runs in the menu. The hands are Q and
E, next to WASD, so the left hand never crosses to the other side of the keyboard. The
original game made the same choice for its monkey bars. In Step 2, Q and E didn't do
anything yet, though the simulator already had buttons for them (`GRAB_L`, `GRAB_R`);
Step 3 gave them the grabs (Chapter 10).

Two keys for the same action raise a question the simulator answers, not the input
layer: what if LEFT and RIGHT are held together? `Input::direction` returns 0
("neutral"), the usual rule for simultaneous opposite directions on keyboards (SOCD).
The rule lives in `cc-sim` (Chapter 4), so it applies identically to tapes.

The plugin adds leafwing's plugin for the action type, spawns one entity with the input
map, and schedules the reading system:

```rust
/// After this set in `PreUpdate`, `ActionState<Action>` holds this frame's keys.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct ReadKeys;

pub struct KeyboardPlugin;

impl Plugin for KeyboardPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(InputManagerPlugin::<Action>::default())
            .add_systems(Startup, |mut commands: Commands| {
                commands.spawn((Name::new("Player input"), default_map()));
            })
            .add_systems(
                PreUpdate,
                read_keys
                    .in_set(ReadKeys)
                    .after(InputManagerSystem::ManualControl),
            );
    }
}
```

Spawning an `InputMap<Action>` is enough. leafwing's `ActionState<Action>` is a
required component of the map and arrives with it. The ordering
`.after(InputManagerSystem::ManualControl)` puts `read_keys` after leafwing has updated
the action state for this frame (`ManualControl` is itself ordered after
`InputManagerSystem::Update` in leafwing's plugin), so the mask reflects the keys of
the current frame, not the previous one. The public set `ReadKeys` lets other plugins
read the actions after that point too; Step 4's phase keys do, and so does Step 10's
camera toggle.

The reading system builds the mask:

```rust
/// Once per frame: write the held mask, and toggle the debug view. Restarting and the
/// menu are phases of the game, handled in `flow.rs`.
fn read_keys(
    actions: Single<&ActionState<Action>>,
    mut held: ResMut<HeldInput>,
    mut debug: ResMut<DebugView>,
) {
    held.0 = Action::BUTTONS
        .iter()
        .filter(|(action, _)| actions.pressed(action))
        .fold(Input::NONE, |mask, &(_, button)| mask | button);
    if actions.just_pressed(&Action::ToggleDebug) {
        debug.enabled = !debug.enabled;
    }
}
```

The buttons of the actions that leafwing reports as pressed (held) are OR-ed into one
mask, starting from `Input::NONE`, with `Input`'s `|` operator (its `BitOr`), and the
mask is written to `HeldInput` with a plain assignment. This system runs once per frame
in `PreUpdate`, so every fixed tick in the frame's `FixedUpdate` sees the same mask.
That is the definition of "held during the tick" for a live run.

`Single<&ActionState<Action>>` is the system parameter for "exactly one entity has
this component". If there were none or several, Bevy would skip the system instead of
running it.

The debug toggle *does* use `just_pressed`, and so do the restart, menu and other
command keys added since Step 4, and that is correct: they run in `PreUpdate`, once per
frame, where a frame-based event is exactly what you want. The rule is not "never use
`just_pressed`". It is "never use it for the simulator's input".

## Proving the wiring: golden tapes through Bevy

Part II's golden files are tapes with the exact result they must reproduce (Chapter 5).
They give the shell a strong test: replay each golden tape through `RunPlugin` inside a
real Bevy app, and require the same final hash. If the fixed-step wiring dropped a tick,
doubled one, applied an input one tick late or restarted mid-run, the final state
would differ and so would its hash.

The test is in `crates/cc-game/tests/replay.rs`. Two helpers load a golden file and
build a headless app around `RunPlugin`:

```rust
fn golden(name: &str) -> Golden {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(format!("../cc-sim/tests/golden/{name}.golden.ron"));
    ron::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn app(name: &str, source: InputSource, frame: Duration) -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, StatesPlugin))
        .add_plugins(RunPlugin {
            course: cc_game::load_course(name).unwrap(),
            source,
            start: Phase::Running,
        })
        .insert_resource(TimeUpdateStrategy::ManualDuration(frame));
    app
}

const NAMES: [&str; 8] = [
    "flat", "gaps", "training", "warped", "bars", "rope", "bounce", "cannons",
];
```

`MinimalPlugins` gives the app a schedule runner, time, task pools and a frame
counter, but no window, renderer or input (*Bevy Beyond Games*, Volume 1, Chapter 11
builds headless apps this way, and Chapter 14 tests them). Besides those, `RunPlugin`
needs only `StatesPlugin`, which Step 4 added for its phases; keeping it apart from the
keyboard and the view is what makes that possible. The tests start it in
`Phase::Running`, as a replay does.

The interesting line is `TimeUpdateStrategy::ManualDuration(frame)`. Normally Bevy
measures how much real time passed between frames. With this strategy, every
`app.update()` advances time by exactly `frame`, so the test controls the frame rate
precisely and runs as fast as the machine allows.

The first test replays every golden tape at three frame rates:

```rust
#[test]
fn replayed_tapes_match_golden_at_any_frame_rate() {
    // 120, 60 and about 37 frames per second: 1, 2 or a varying number of ticks per
    // frame. The result must not depend on it.
    for frame in [
        Duration::from_secs_f64(1.0 / f64::from(TICK_HZ)),
        Duration::from_secs_f64(1.0 / 60.0),
        Duration::from_millis(27),
    ] {
        for name in NAMES {
            let g = golden(name);
            let mut app = app(name, InputSource::Replay(g.tape.clone()), frame);
            for _ in 0..20_000 {
                app.update();
                if app.world().resource::<Run>().summary.is_some() {
                    break;
                }
            }
            let got = app.world().resource::<Run>().summary;
            assert_eq!(got, Some(g.expected), "{name} at {frame:?} per frame");
        }
    }
}
```

The three durations are chosen to exercise the three behaviors of the accumulator:

- 1/120 s per frame: exactly one tick per frame.
- 1/60 s: two ticks per frame.
- 27 ms (about 37 fps): a varying number. 27 ms is 3.24 ticks, so most frames run three
  ticks and some run four, as the fractional overstep builds up.

The varying case is the one a fixed-step bug is most likely to break. A short
throwaway test that printed the tick count after each of the first eight updates
confirmed the pattern (it was run once to check this chapter's claims, and deleted):

```text
8.333333ms: [0, 1, 2, 3, 4, 5, 6, 7]
16.666667ms: [0, 2, 4, 6, 8, 10, 12, 14]
27ms: [0, 3, 6, 9, 12, 16, 19, 22]
```

At 27 ms per frame the steps are 3, 3, 3, 3, 4, 3, 3: the fourth tick appears when the
accumulated remainder passes a whole timestep. The first entry is 0 at every rate,
which is the detail the second test depends on.

The second test exercises the live path:

```rust
fn live_input_path_matches_golden() {
    // One tick per frame, the held mask set before each frame as the keyboard plugin
    // would; the recorded tape must also equal the golden one.
    for name in NAMES {
        let g = golden(name);
        let mut app = app(
            name,
            InputSource::Live,
            Duration::from_secs_f64(1.0 / f64::from(TICK_HZ)),
        );
        // The first update starts the clocks and runs no tick.
        app.update();
        for _ in 0..20_000 {
            let tick = app.world().resource::<Run>().current.tick;
            app.world_mut().resource_mut::<HeldInput>().0 = g.tape.input_at(tick);
            app.update();
            if app.world().resource::<Run>().summary.is_some() {
                break;
            }
        }
        let run = app.world().resource::<Run>();
        assert_eq!(run.summary, Some(g.expected), "{name}");
        assert_eq!(run.tape, g.tape, "{name}: recorded tape");
    }
}
```

Here the source is `InputSource::Live`, and the test plays the role of the keyboard.
Before each frame it writes into `HeldInput` the tape's input for the tick about to run,
exactly as `read_keys` would write the keys held during that frame. At one tick per
frame this is a faithful simulation of a player holding the right keys at the right
times. The test checks two things: the summary matches the golden one, and the tape
that `step_run` recorded is *identical* to the golden tape. So recording a live run is
lossless.

The first, extra `app.update()` before the loop deserves its explanation, since the
comment only states it. On its first update a Bevy app starts its clocks. The time
plugin establishes the starting instant, and the first frame's delta is zero. Zero
time means nothing in the fixed accumulator, so `FixedUpdate` doesn't run, and the
table above shows it: the tick count after the first update is 0 at every frame rate.
Without the extra update, the test would set `HeldInput` for tick 0, run a frame that
executes no tick, then set it for tick 0 again, and from there on everything would be
correct but one frame late. That doesn't change the result here, since the loop only
sets `HeldInput` from the current tick, but it would hide what is going on. Spending the
clock-starting frame explicitly keeps the test's model simple: after the first update,
each update is exactly one tick.

A real run of the suite at the end of Step 2, with three golden tapes:

```text
running 2 tests
test live_input_path_matches_golden ... ok
test replayed_tapes_match_golden_at_any_frame_rate ... ok
test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.35s
```

Nine replays at different frame rates plus three live runs, 12,544 ticks through a
full Bevy schedule, in a third of a second. Since Step 3, `NAMES` lists all eight
courses: 24 replays and eight live runs, 37,428 ticks at the time, which took 1.17 s
and 3.21 s in two runs after Step 3. (Since the arm and swing change of Chapter 20,
the bars run is longer and the warped and rope runs shorter, and the total is 37,552
ticks.) Step 4 added three tests
of its own, for the ghost, the restart and the built-in courses (Chapter 13); the five
tests now take 2.5 to 3 s.

### And in the real window

The headless tests cover the plugin. The real binary adds a window, a renderer and a
real frame clock, and a replay through it should still produce the same hash.
`cc-game` prints the summary when a run ends (Chapter 9 shows how), and replaying the
golden tapes of the three Step 1 courses in the window (with `--course`, `--tape` and
`--exit-on-end`, which Chapter 9 explains) gives:

```text
run ended: Finished after 539 ticks (4.492 s), hash 9006ce3c613b91f3, 1 presses
run ended: Finished after 1191 ticks (9.925 s), hash 8090792e3ed3bbdc, 13 presses
run ended: Finished after 1406 ticks (11.717 s), hash 049e14e27c3256b3, 9 presses
```

The golden files store the hashes in decimal; `cc-cli golden` prints them in
hexadecimal, and they are the same three. (These are the hashes since Step 3; at the
end of Step 2 the window printed that step's hashes, `9fb0f6ce17fb57f3`,
`3884d8169e812844` and `5148a49ce1c74eb3`, which matched that step's golden files in
the same way.) The run in the window, at whatever frame rate the machine happened to
produce, is the referee's run.

## Keeping Bevy out of the fast loop

Adding Bevy to the workspace changed how the workspace builds. The root `Cargo.toml`
now starts like this:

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

`default-members` lists the crates Cargo builds when you don't name one with `-p`.
Leaving `cc-game` out means `cargo build` and `cargo test` in the workspace root build
every crate except the game. In Step 2 that was only `cc-sim` and `cc-cli`; the crates
added since (the formats, the solver, the labs, the rig, the slicer and the server) are
in the list too, and none of them depends on Bevy. Most of the work in Parts II and IV
is in the simulator, and its edit-test loop should not pay for Bevy. To include the
game, pass `-p cc-game` or `--workspace`.

Every dependency is defined once, for the whole workspace. Bevy and leafwing joined
the list in Step 2, and most later entries say in a comment which step added them:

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

leafwing's default features would pull in gamepad, mouse, picking and asset support.
The game needs only the keyboard, so the dependency turns the defaults off and asks for
`keyboard` alone, the same choice *Bevy Beyond Games*, Volume 3, Chapter 5 made for
its trial.

The profiles follow *Bevy Beyond Games*, Volume 1, Appendix A and Chapter 28:

```toml
# Bevy is slow fully unoptimized: our code at opt-level 1, all dependencies
# (Bevy included) at 3 (as in Bevy Beyond Games, Vol 1 Appendix A).
[profile.dev]
opt-level = 1

[profile.dev.package."*"]
opt-level = 3
```

A fully unoptimized Bevy is too slow to use, so in dev builds all dependencies are
built at `opt-level = 3`, and the project's own crates at 1, which compiles quickly and
still runs at a reasonable speed. The dependency settings only cost time once: after the
first build Cargo reuses them, and an edit to `cc-game` recompiles only `cc-game`.

These profiles apply to `cc-sim` too, so its tests now run with `opt-level = 1` instead
of 0. That doesn't change any result. Optimization levels don't change IEEE `f32`
arithmetic in Rust, since the compiler doesn't contract `a * b + c` into a fused
multiply-add on its own, and the golden tests passed unchanged across the change.

## How it was built

Step 2 started where the plan said it would: with the order of work chosen so that the
slowest part, compiling Bevy, happened while code was being written. The first change
to the workspace added the `cc-game` crate with its `Cargo.toml` and a placeholder
`fn main() {}`, and started `cargo build -p cc-game` in the background. That build
compiled Bevy 0.20.1 and leafwing 0.22.0 from scratch and finished, with exit code 0,
while `run.rs`, `keyboard.rs`, `view.rs`, `debug.rs`, `hud.rs`, `capture.rs`,
`main.rs` and the replay test were being written. The first real compile then had only
the project's own code to build.

Before writing any Bevy code, the API names were checked against the 0.20 code of *Bevy
Beyond Games* rather than against memory: `GlobalAmbientLight` (the 0.20 name of the
ambient light resource), `shadow_maps_enabled` on `DirectionalLight`, `FontSize::Px`,
`Screenshot::primary_window` and `save_to_disk`, `MessageWriter` and `add_message`,
leafwing's `InputManagerSystem::ManualControl` ordering, and `Isometry3d` for gizmos.
Bevy's API moves quickly between releases, and most material online describes older
versions.

That first compile produced exactly one error:

```text
error[E0599]: no variant, associated function, or constant named `variants` found for enum `Action` in the current scope
  --> crates/cc-game/src/keyboard.rs:83:27
```

The first version of `read_keys` looped over every action with a method older leafwing
versions provided:

```rust
// The first version: Actionlike::variants() no longer exists in leafwing 0.22.
for action in Action::variants() {
    if let Some(button) = action.button()
        && actions.pressed(&action)
    {
        mask = mask.with(button);
    }
}
```

The fix was the explicit `Action::BUTTONS` list shown above, which turned out to be the
better design: it lists only the actions that are simulator buttons, instead of
iterating over all eight actions of the time and filtering.

With that fixed, `cargo test -p cc-game` ran the replay test for the first time, and
both tests passed on the first run: golden tapes replayed at 120 fps, 60 fps and one
frame every 27 ms (about 37 fps), and the live path, all with the right hashes and an
identical recorded tape. That was the moment the project had evidence, not just hope,
that putting a game around the referee hadn't changed the referee. The next step was the
real window: replaying the training tape in `cc-game` printed
`run ended: Finished after 1406 ticks (11.717 s), hash 5148a49ce1c74eb3`, the golden
hash. The tape the game recorded with `--record`, replayed by `cc-cli run`, printed
`RunSummary { outcome: Finished, ticks: 1406, final_hash: 5857112309105118899 }`, the
same value in decimal. The loop of Part II closed through Bevy: a run recorded in the
game is verified by the command-line tool, and vice versa.

Clippy had one more finding, which is the reason for the first lines of
`crates/cc-game/src/lib.rs`. The workspace's `clippy.toml` bans `f32::exp`, `sin` and
the other transcendental functions everywhere, because their results can differ in the
last bit between platforms (Chapter 5). The view uses `exp` for frame-rate-independent
smoothing (Chapter 8), and clippy flagged both uses:

```text
warning: use of a disallowed method `f32::exp`
   --> crates/cc-game/src/view.rs:300:47
    |
300 |     let k = 1.0 - (-18.0 * time.delta_secs()).exp();
    |                                               ^^^
    |
    = note: use libm::expf (determinism)
```

The lint was right to fire, and the right answer was not to switch to `libm`. The lint
protects the referee, and nothing in the view flows back into a run. So the game crate
allows it explicitly, with the reason written next to the attribute:

```rust
// The determinism lint in clippy.toml protects the referee (cc-sim). The game only
// draws and smooths (camera, pose), and nothing it computes flows back into a run, so
// std's float functions are fine here.
#![allow(clippy::disallowed_methods)]
```

The allow is crate-level and documented, and CLAUDE.md, the project's notes for future
work, records that it must never be copied into `cc-sim`. The same clippy run also
flagged a "very complex type" in the camera system's parameters, which became the
`CameraTransform` type alias shown in Chapter 8.

## Common pitfalls

- **Reading `just_pressed` for simulator input.** Even with leafwing's fixed-update
  support, it creates a second definition of a press next to the simulator's. Pass held
  masks and let `step` find the edges.
- **Forgetting the fixed rate.** Bevy's default fixed rate is 64 Hz. Without the
  `Time::<Fixed>::from_hz` resource the game would run the simulator at 64 ticks per
  second, slow motion by a factor of almost two, and every run would still replay
  correctly, so the mistake would be easy to miss.
- **Expecting a tick on the first update.** The first `app.update()` starts the clocks
  and runs no fixed tick. Tests that feed inputs per frame must account for it.
- **Mutating the run outside `step_run`.** Any system that writes `Run::current` makes
  the game a second referee. Only `step_run` advances it; the other writes replace it
  with a fresh run at the spawn: the resets on entering a phase and `Switch::to`, the
  change of course that the menu (Chapter 13) and the editor (Chapter 16) share.
- **Building Bevy for every simulator change.** Keep `default-members` free of the
  game crate, and use `-p cc-game` when you mean it.

## Summary

- `cc-game` is a shell around `cc-sim`: it reads the keyboard and draws, and the only
  value it feeds to the referee is the held-button mask (besides starting each run
  from the spawn).
- `RunPlugin` sets the fixed clock to `cc_sim::TICK_HZ`, keeps the run in resources
  (`ActiveCourse`, `Run` with `prev`, `current`, `tape` and `summary`, `InputSource`,
  `HeldInput`, `EventLog`), and calls `cc_sim::step` once per `FixedUpdate`.
- The simulator receives held masks and derives presses itself, so live play, tapes,
  tests and the server of Step 9 share one definition of a press.
- leafwing-input-manager maps two or three keys to each button action. `read_keys`
  runs once per frame in `PreUpdate`, after leafwing's update, and writes `HeldInput`.
- A headless test replays every golden tape through `RunPlugin` at 1, 2 and a varying
  number of ticks per frame, and through the live path, and requires identical hashes
  and an identical recorded tape. The real window reproduces the same hashes.
- `default-members` keeps Bevy out of the simulator's build loop. The dev profile
  optimizes dependencies at level 3 and the project's crates at 1.

## Exercises

1. Change the fixed rate in `RunPlugin` to 60 Hz and run `cargo test -p cc-game`. Which
   assertions fail, and why do the golden tapes still finish (or not)?
   *Hint:* the tapes were recorded tick by tick; ask what a tick is worth in seconds
   when the clock changes but `cc_sim::DT` doesn't.
2. Add a fourth frame duration to `replayed_tapes_match_golden_at_any_frame_rate`, one
   longer than Bevy's maximum frame delta of 250 ms. What happens to the run, and is the
   result still the golden one?
   *Hint:* `Time<Virtual>` clamps large deltas; count how many ticks each update runs.
3. Write a version of `read_keys` that reads leafwing's `just_pressed(&Action::Jump)`
   and sets a "jump pressed" flag, then a fixed system that clears it after one tick.
   Construct a frame duration at which it loses or doubles a jump compared to the held
   mask.
   *Hint:* without leafwing's fixed-update swap, a frame that runs zero ticks is where a
   press disappears.
4. Since Step 4, `R` restarts a replay as well as a live run. Extend
   `entering_countdown_restarts_the_run_and_rewinds_the_ghost` to let the restarted
   replay run to the end, and check that it reaches the golden hash.
   *Hint:* the countdown needs time to pass; in the test the phase can be set to
   `Running` directly, as the countdown would.

