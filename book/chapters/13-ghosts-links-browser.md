# Chapter 13 · Ghosts, Share Links and the Browser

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
/// Where the game is. Ticks happen only while `Running`.
#[derive(States, Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Phase {
    /// Choose a course; the runner waits at the spawn.
    #[default]
    Menu,
    /// Entering it resets the run and rewinds the ghost; then 3, 2, 1.
    Countdown,
    Running,
    /// The run finished or fell. Entering it freezes the view.
    Ended,
    /// The World Editor (Step 6): the course is edited, the runner waits at the spawn.
    Edit,
    /// The Dojo and the Labs (Step 7): lessons over the scene.
    Lab,
}
```

The plan called the last phase `Finished`; a fall ends a run too, so it is `Ended`.
The last two variants came later: `Edit` with the World Editor (Chapter 16) and `Lab`
with the Dojo (Chapter 18). The plugin of Chapter 7 now inserts the state, chosen by
whoever builds the app: `Menu` for play, `Running` for replays, screenshots and tests,
which have no one to press Enter.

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

A few lines carry the phases. The step runs only `in_state(Phase::Running)`, so no
tick happens in the menu or during the countdown. Entering `Menu` or `Countdown` (and,
since Step 6, `Edit`) resets the run. Entering `Ended` freezes the view. `step_run`
asks for `Ended` itself, in the tick that ends the run.

### A restart is a transition

In Step 2 the R key sent a `RestartRun` message, and a system in a dedicated set
applied it before the fixed loop (Chapter 7 shows that version). With phases, a restart
is "enter `Countdown`", and the reset is a system on entering it:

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
/// The keys that move between phases. In `PreUpdate`, so a phase set here applies in
/// the same frame, before the fixed loop.
fn phase_keys(
    actions: Single<&ActionState<Action>>,
    phase: Res<State<Phase>>,
    mut next: ResMut<NextState<Phase>>,
    mut menu: ResMut<Menu>,
    source: Res<InputSource>,
    mut switch: Switch,
) {
    let pressed = |action| actions.just_pressed(&action);
    match phase.get() {
        Phase::Menu => {
            // A replay belongs to its course: no choosing then.
            let live = matches!(*source, InputSource::Live);
            let step = match (pressed(Action::MenuUp), pressed(Action::MenuDown)) {
                (true, false) if live => Some(menu.len() - 1),
                (false, true) if live => Some(1),
                _ => None,
            };
            if let Some(step) = step {
                menu.cursor = (menu.cursor + step) % menu.len();
                let (course, _) = menu.entry(menu.cursor);
                switch.to(course);
            }
            if pressed(Action::Start) {
                next.set(Phase::Countdown);
            } else if pressed(Action::Edit) && live {
                next.set(Phase::Edit);
            } else if pressed(Action::Lab) {
                next.set(Phase::Lab);
            }
        }
        Phase::Countdown | Phase::Running => {
            if pressed(Action::Back) {
                next.set(Phase::Menu);
            } else if pressed(Action::Restart) {
                next.set(Phase::Countdown);
            }
        }
        Phase::Ended => {
            if pressed(Action::Back) {
                next.set(Phase::Menu);
            } else if pressed(Action::Restart) || pressed(Action::Start) {
                next.set(Phase::Countdown);
            } else if pressed(Action::Share) {
                print_link(&switch.settings, &switch.active, &switch.ghost);
            } else if pressed(Action::Edit) && matches!(*source, InputSource::Live) {
                next.set(Phase::Edit);
            }
        }
        // The editor and the lab read their own keys, so that typing in their panels
        // is not a command.
        Phase::Edit | Phase::Lab => {}
    }
}
```

`just_pressed` is right here: these are frame events, read once per frame, and none of
them reaches the simulator. W and S move the menu's cursor as well as jumping and
sliding, which is harmless because nothing ticks in the menu.

Moving the cursor changes the course at once, so the scene behind the menu shows the
course you are about to play. A replay can't change course: its tape belongs to one.
The change itself replaces everything that depends on the course:

```rust
/// Everything a change of course replaces. The World Editor uses it too (Step 6).
#[derive(SystemParam)]
pub(crate) struct Switch<'w> {
    settings: Res<'w, FlowSettings>,
    active: ResMut<'w, ActiveCourse>,
    run: ResMut<'w, Run>,
    ghost: ResMut<'w, Ghost>,
    records: ResMut<'w, Records>,
}

impl Switch<'_> {
    pub(crate) fn active(&self) -> &ActiveCourse {
        &self.active
    }

    pub(crate) fn store(&self) -> &Store {
        &self.settings.store
    }

    /// Play `course` from now on: a fresh run, your best on it, and that as the ghost.
    pub(crate) fn to(&mut self, course: Course) {
        *self.active = ActiveCourse::new(course);
        *self.run = Run::new(&self.active.track);
        let best = load_best(&self.settings.store, &self.active.course);
        self.ghost.0 = best.clone().and_then(|(tape, _)| {
            GhostRun::new(&self.active.track, tape, GhostOrigin::Best).ok()
        });
        self.records.best = best;
        self.records.new_best = None;
        publish(&self.active, &self.ghost);
    }
}
```

`Switch` is a `SystemParam`, a struct of system parameters that Bevy fills like any
other parameter. It keeps `phase_keys` readable and gives "change course" one place.
The view notices the change through `resource_changed::<ActiveCourse>`: the course is
drawn under one root entity, and a new course despawns the old root, which takes all
its children with it, and builds a new one:

```rust
/// The course as meshes, under one root: when the menu changes the course, the old
/// root goes (with all its children) and a new one is built. The camera jumps to the
/// new spawn.
fn spawn_course(
    mut commands: Commands,
    active: Res<ActiveCourse>,
    old: Query<Entity, With<CourseView>>,
    mut camera: Single<&mut Transform, With<FollowCamera>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    for root in &old {
        commands.entity(root).despawn();
    }
    let (x, y) = active.course.spawn;
    **camera = Transform::from_xyz(x + 3.0, y + 2.6, 11.0)
        .looking_at(Vec3::new(x + 3.0, y + 1.0, 0.0), Vec3::Y);
    commands
        .spawn((CourseView, Transform::default(), Visibility::default()))
        .with_children(|root| build_course(root, &active, &mut meshes, &mut materials));
}
```

### The countdown and the screens

The countdown is three beats of half a second, measured in the frame's time, not in
ticks: no tick runs during the countdown, and the run's clock starts at tick 0 however
long it lasted. The plugin wires it up with the rest of the screens:

```rust
pub struct FlowPlugin(pub FlowSettings);

impl Plugin for FlowPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(self.0.clone())
            .init_resource::<Records>()
            .init_resource::<Menu>()
            .insert_resource(Countdown(Timer::new(BEAT * 3, TimerMode::Once)))
            .add_systems(Startup, (spawn_screens, set_up_menu, load_records).chain())
            .add_systems(PreUpdate, phase_keys.after(ReadKeys))
            .add_systems(OnEnter(Phase::Menu), refresh_menu)
            .add_systems(OnEnter(Phase::Countdown), |mut c: ResMut<Countdown>| {
                c.0.reset();
            })
            .add_systems(
                Update,
                (
                    count_down.run_if(in_state(Phase::Countdown)),
                    keep_records,
                    draw_screens,
                )
                    .chain(),
            );
    }
}
```

The screens are two text nodes centered across the window, a banner and a panel under
it, filled from the phase every frame:

```rust
/// What the banner and the screen are drawn from.
#[derive(SystemParam)]
struct ScreenData<'w> {
    phase: Res<'w, State<Phase>>,
    countdown: Res<'w, Countdown>,
    run: Res<'w, Run>,
    ghost: Res<'w, Ghost>,
    records: Res<'w, Records>,
    menu: Res<'w, Menu>,
    settings: Res<'w, FlowSettings>,
    verdict: Res<'w, Verdict>,
}

fn draw_screens(
    data: ScreenData,
    mut banner: Single<&mut Text, (With<Banner>, Without<Screen>)>,
    mut screen: ScreenText,
) {
    let (text, visibility) = &mut *screen;
    let (big, body) = match data.phase.get() {
        Phase::Menu => (
            "ConquerCourse".to_string(),
            menu_text(&data.menu, &data.ghost, &data.settings, &data.verdict),
        ),
        Phase::Countdown => {
            let left = data.countdown.0.remaining_secs() / BEAT.as_secs_f32();
            (format!("{}", left.ceil().max(1.0)), String::new())
        }
        Phase::Running if data.run.current.tick < 60 => {
            ("GO!".to_string(), String::new())
        }
        Phase::Running | Phase::Edit | Phase::Lab => (String::new(), String::new()),
        Phase::Ended => ended_text(&data.run, &data.ghost, &data.records),
    };
    banner.0 = big;
    **visibility = if body.is_empty() {
        Visibility::Hidden
    } else {
        Visibility::Inherited
    };
    text.0 = body;
}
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
/// A recorded run raced beside the live one. The same referee steps it, tick for
/// tick; it never touches the run (there is no collision between the two).
#[derive(Resource, Default)]
pub struct Ghost(pub Option<GhostRun>);

/// Where a ghost's tape came from, for the HUD.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GhostOrigin {
    /// The fastest run finished on this machine (or in this browser).
    Best,
    /// A run from a share link.
    Shared,
    /// A tape file given with `--ghost`.
    File,
    /// The solver's fastest route (Step 5), until you have a run of your own.
    Ideal,
    /// The fastest run on the server's leaderboard (Step 9).
    Board,
}

#[derive(Clone, Debug)]
pub struct GhostRun {
    pub tape: Tape,
    pub origin: GhostOrigin,
    /// The tape's result, by replaying it once when the ghost is made: the HUD can
    /// show the time to beat before the ghost gets there.
    pub summary: RunSummary,
    pub prev: SimState,
    pub current: SimState,
}

/// A replay never runs longer than this: 10 minutes, as in `cc-cli run`. A ghost, a
/// replayed tape and a film all stop here if the tape neither finishes nor falls.
pub const MAX_REPLAY_TICKS: u32 = 10 * 60 * TICK_HZ;

impl GhostRun {
    /// Replay `tape` on `track` once, to check it and learn its result.
    pub fn new(
        track: &Track,
        tape: Tape,
        origin: GhostOrigin,
    ) -> Result<Self, WrongCourse> {
        let (_, summary) = replay(track, &tape, MAX_REPLAY_TICKS)?;
        let spawn = SimState::spawn(track);
        Ok(GhostRun {
            tape,
            origin,
            summary,
            prev: spawn.clone(),
            current: spawn,
        })
    }

    pub fn rewind(&mut self, track: &Track) {
        self.current = SimState::spawn(track);
        self.prev = self.current.clone();
    }
}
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
/// The ghost catches up with the run's tick, so the two stay in lockstep however
/// many ticks a frame runs, and the ghost waits where its replay ended: it finished,
/// fell or ran out of time there.
fn step_ghost(active: Res<ActiveCourse>, run: Res<Run>, mut ghost: ResMut<Ghost>) {
    let Some(ghost) = &mut ghost.0 else {
        return;
    };
    ghost.prev = ghost.current.clone();
    let end = run.current.tick.min(ghost.summary.ticks);
    while ghost.current.tick < end {
        let input = ghost.tape.input_at(ghost.current.tick);
        step(&active.track, &mut ghost.current, input);
    }
}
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
#[test]
fn the_ghost_steps_in_lockstep_with_the_run() {
    // The ghost replays the same tape as the run: at every frame, at any frame rate,
    // the two must be the same state, bit for bit.
    for frame in [
        Duration::from_secs_f64(1.0 / 60.0),
        Duration::from_millis(27),
    ] {
        for name in ["training", "rope", "cannons"] {
            let g = golden(name);
            let mut app = app(name, InputSource::Replay(g.tape.clone()), frame);
            let track = Track::new(&cc_game::load_course(name).unwrap());
            let ghost =
                GhostRun::new(&track, g.tape.clone(), GhostOrigin::File).unwrap();
            assert_eq!(ghost.summary, g.expected, "{name}: the ghost's own replay");
            app.insert_resource(Ghost(Some(ghost)));
            for _ in 0..20_000 {
                app.update();
                let world = app.world();
                let run = &world.resource::<Run>().current;
                let ghost = &world.resource::<Ghost>().0.as_ref().unwrap().current;
                assert_eq!(ghost, run, "{name} at {frame:?}, tick {}", run.tick);
                if world.resource::<Run>().summary.is_some() {
                    break;
                }
            }
            assert_eq!(app.world().resource::<Run>().summary, Some(g.expected));
        }
    }
}
```

`assert_eq!` on two `SimState`s compares every field, floats included, so "in
lockstep" means bit for bit. A second test enters `Countdown` in the middle of a run
and checks that the run and the ghost are both back at the spawn, with no tick during
the countdown:

```rust
#[test]
fn entering_countdown_restarts_the_run_and_rewinds_the_ghost() {
    let g = golden("training");
    let frame = Duration::from_secs_f64(1.0 / 60.0);
    let mut app = app("training", InputSource::Replay(g.tape.clone()), frame);
    let track = Track::new(&cc_game::load_course("training").unwrap());
    let ghost = GhostRun::new(&track, g.tape.clone(), GhostOrigin::Shared).unwrap();
    app.insert_resource(Ghost(Some(ghost)));
    for _ in 0..100 {
        app.update();
    }
    assert!(app.world().resource::<Run>().current.tick > 100);
    app.world_mut()
        .resource_mut::<NextState<Phase>>()
        .set(Phase::Countdown);
    app.update();
    let world = app.world();
    assert_eq!(*world.resource::<State<Phase>>().get(), Phase::Countdown);
    let run = world.resource::<Run>();
    assert_eq!(run.current, SimState::spawn(&track));
    assert_eq!(run.tape, Tape::new(track.fingerprint));
    let ghost = world.resource::<Ghost>().0.as_ref().unwrap();
    assert_eq!(ghost.current, SimState::spawn(&track));
    // No tick happens during the countdown.
    app.update();
    assert_eq!(app.world().resource::<Run>().current.tick, 0);
}
```

### Drawing it

The view had one figure, marked `PlayerView`. Step 4 made it two, built by one
function with a palette: the runner in its navy gi, the ghost in a single pale,
see-through, unlit material. (Since Step 8 both figures are the rigged runner of
Chapter 20, and the ghost's copy gets the same pale material.) Each figure carries
`Figure(Who)`, and the systems that place and pose figures look up whose states to
draw:

```rust
/// The states before and after the last tick of a figure; `None` if there is no
/// ghost.
pub(crate) fn states<'a>(
    who: Who,
    run: &'a Run,
    ghost: &'a Ghost,
) -> Option<[&'a SimState; 2]> {
    match who {
        Who::Runner => Some([&run.prev, &run.current]),
        Who::Ghost => ghost.0.as_ref().map(|g| [&g.prev, &g.current]),
    }
}

/// Draw each figure between its last two ticks, by the fixed clock's overstep: smooth
/// motion at any frame rate from a 120 Hz simulation.
pub(crate) fn place_figures(
    run: Res<Run>,
    ghost: Res<Ghost>,
    fixed: Res<Time<Fixed>>,
    mut figures: Query<(&Figure, &mut Transform, &mut Visibility)>,
) {
    let a = fixed.overstep_fraction();
    for (&Figure(who), mut transform, mut visibility) in &mut figures {
        let Some([p, c]) = states(who, &run, &ghost) else {
            *visibility = Visibility::Hidden;
            continue;
        };
        *visibility = Visibility::Inherited;
        transform.translation =
            Vec3::new(p.x + (c.x - p.x) * a, p.y + (c.y - p.y) * a, 0.0);
    }
}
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
```

### Which run is the ghost

In Step 4 a ghost came from one of three places: your best run on this machine, a
share link, or a tape file given with `--ghost` (later steps add the solver's route
and the server's leaderboard). Two rules would be reasonable: "the ghost is your best"
or "the ghost is the run you were sent". The game uses a third, which covers both and
needs no setting:

```rust
/// The ghost is the run to beat: the fastest finished run known for this course,
/// yours or a shared one. A ghost from `--ghost` is kept as it is (it was asked for).
/// The solver's ideal run (Step 5) only stands in until you have a run of your own.
pub(crate) fn faster(ghost: Option<&GhostRun>, ticks: u32) -> bool {
    let Some(g) = ghost else {
        return true;
    };
    match g.origin {
        GhostOrigin::File => false,
        GhostOrigin::Ideal => true,
        GhostOrigin::Best | GhostOrigin::Shared | GhostOrigin::Board => {
            g.summary.outcome != Outcome::Finished || ticks < g.summary.ticks
        }
    }
}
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
/// When a live run finishes: a new best is kept, and a run faster than the ghost
/// becomes the ghost (and the link in the address bar).
fn keep_records(
    mut ended: MessageReader<RunEnded>,
    source: Res<InputSource>,
    settings: Res<FlowSettings>,
    active: Res<ActiveCourse>,
    run: Res<Run>,
    mut records: ResMut<Records>,
    mut ghost: ResMut<Ghost>,
) {
    for RunEnded(summary) in ended.read() {
        records.new_best = None;
        // A replay is not a new run, and only a finish has a time.
        if !matches!(*source, InputSource::Live) || summary.outcome != Outcome::Finished
        {
            continue;
        }
        let previous = records.best.as_ref().map(|(_, best)| best.ticks);
        if previous.is_none_or(|best| summary.ticks < best) {
            records.best = Some((run.tape.clone(), *summary));
            records.new_best = Some(
                previous
                    .map_or(NewBest::First, |previous| NewBest::Faster { previous }),
            );
            settings
                .store
                .save(active.track.fingerprint, &cc_share::encode_tape(&run.tape));
        }
        if faster(ghost.0.as_ref(), summary.ticks)
            && let Ok(mut you) =
                GhostRun::new(&active.track, run.tape.clone(), GhostOrigin::Best)
        {
            // Placed where the run ended, so it does not jump back to the start.
            you.prev = run.current.clone();
            you.current = run.current.clone();
            ghost.0 = Some(you);
            publish(&active, &ghost);
            print_link(&settings, &active, &ghost);
        }
    }
}
```

A replay never counts, and only a finish has a time. The new ghost starts where your
run ended, so it doesn't jump back to the start under the results screen.

![The end of the same replay: "Finished in 11.72 s", and the panel says -0.50 s against the ghost, which stands 3.5 m behind the finish line.](../images/screens/ch13_ended.png)

## Runs worth keeping

Your best run on each course is kept between sessions by a `Store`:

```rust
/// Where best runs live.
#[derive(Resource, Clone, Debug)]
pub enum Store {
    /// Keep nothing (`--fresh`, tests, screenshots).
    Off,
    /// One small file per course in this directory (native).
    Dir(PathBuf),
    /// The browser's `localStorage` (web).
    Browser,
}

fn key(fingerprint: u64) -> String {
    format!("cc-best-{fingerprint:016x}")
}

impl Store {
    /// The default for this platform: `~/.conquer-course/` natively, `localStorage`
    /// in a browser.
    pub fn default_for_platform() -> Store {
        if cfg!(target_arch = "wasm32") {
            return Store::Browser;
        }
        match std::env::home_dir() {
            Some(home) => Store::Dir(home.join(".conquer-course")),
            None => Store::Off,
        }
    }

    pub fn load(&self, fingerprint: u64) -> Option<String> {
        self.get(&key(fingerprint))
    }

    pub fn save(&self, fingerprint: u64, code: &str) {
        if let Err(e) = self.set(&key(fingerprint), code) {
            warn!("cannot keep the best run: {e}");
        }
    }

    /// The text kept under `key` (a file name natively): best runs, and since Step
    /// 9 your name on the server.
    pub fn get(&self, key: &str) -> Option<String> {
        let text = match self {
            Store::Off => None,
            Store::Dir(dir) => std::fs::read_to_string(dir.join(key)).ok(),
            Store::Browser => web::get(key),
        }?;
        Some(text.trim().to_string())
    }

    pub fn set(&self, key: &str, text: &str) -> Result<(), String> {
        match self {
            Store::Off => Ok(()),
            Store::Dir(dir) => std::fs::create_dir_all(dir)
                .and_then(|()| std::fs::write(dir.join(key), text))
                .map_err(|e| format!("{}: {e}", dir.display())),
            Store::Browser => web::set(key, text),
        }
    }
}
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
/// A best run kept by the store, if it decodes, belongs to this course and, replayed
/// by the referee, finishes. Anything else is ignored: the store is outside the game.
fn load_best(store: &Store, course: &Course) -> Option<(Tape, RunSummary)> {
    let fingerprint = course.fingerprint();
    let tape = cc_share::decode_tape(&store.load(fingerprint)?).ok()?;
    let ghost = GhostRun::new(&Track::new(course), tape, GhostOrigin::Best).ok()?;
    (ghost.summary.outcome == Outcome::Finished).then_some((ghost.tape, ghost.summary))
}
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
/// A tape as bytes: the format, the course fingerprint (8 bytes, little-endian), then
/// one pair of varints per change: ticks since the previous change, and the buttons.
pub fn tape_to_bytes(tape: &Tape) -> Vec<u8> {
    let mut out = Vec::with_capacity(9 + 3 * tape.changes.len());
    out.push(TAPE_FORMAT);
    out.extend_from_slice(&tape.course.to_le_bytes());
    let mut last = 0;
    for &(tick, input) in &tape.changes {
        put_varint(&mut out, tick - last);
        put_varint(&mut out, u32::from(input.0));
        last = tick;
    }
    out
}

/// The inverse of [`tape_to_bytes`], for bytes from anywhere: the result has passed
/// [`Tape::check`].
pub fn tape_from_bytes(mut bytes: &[u8]) -> Result<Tape, LinkError> {
    let (&format, rest) = bytes.split_first().ok_or(LinkError::Truncated)?;
    if format != TAPE_FORMAT {
        return Err(LinkError::Format(format));
    }
    let (course, rest) = rest.split_first_chunk().ok_or(LinkError::Truncated)?;
    bytes = rest;
    let mut tape = Tape {
        course: u64::from_le_bytes(*course),
        changes: Vec::new(),
    };
    let mut tick: u32 = 0;
    while !bytes.is_empty() {
        let delta = take_varint(&mut bytes)?;
        let buttons = take_varint(&mut bytes)?;
        tick = tick.checked_add(delta).ok_or(LinkError::Overflow)?;
        let buttons = u16::try_from(buttons).map_err(|_| LinkError::Overflow)?;
        tape.changes.push((tick, Input(buttons)));
    }
    tape.check()?;
    Ok(tape)
}
```

One byte of format, so a later layout can be told apart and old links keep working.
Eight bytes of course fingerprint, so a tape can't be raced on the wrong course. Then
one pair of numbers per change of input: the ticks since the previous change, and the
buttons. Both are LEB128 varints:

```rust
/// LEB128: seven bits per byte, low bits first, the high bit set on every byte but
/// the last. Numbers below 128 take one byte.
fn put_varint(out: &mut Vec<u8>, mut v: u32) {
    while v >= 0x80 {
        out.push((v as u8 & 0x7f) | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}

fn take_varint(bytes: &mut &[u8]) -> Result<u32, LinkError> {
    let mut v: u32 = 0;
    for shift in (0..35).step_by(7) {
        let (&b, rest) = bytes.split_first().ok_or(LinkError::Truncated)?;
        *bytes = rest;
        let bits = u32::from(b & 0x7f);
        if shift == 28 && bits > 0x0f {
            return Err(LinkError::Overflow);
        }
        v |= bits << shift;
        if b & 0x80 == 0 {
            return Ok(v);
        }
    }
    Err(LinkError::Overflow)
}
```

Seven bits per byte, low bits first, the high bit set on every byte except the last.
The buttons fit in six bits, so they always take one byte. A delta below 128 ticks
(about a second) takes one byte, below 16,384 (2 minutes 16 seconds) two. The decoder
refuses a fifth byte with more than four bits, which would not fit a `u32`, and a
sixth byte altogether.

Then base64url, the URL-safe alphabet without padding (`A-Z a-z 0-9 - _`), so the text
goes into a query string with no escaping:

```rust
/// A tape as URL-safe text.
pub fn encode_tape(tape: &Tape) -> String {
    URL_SAFE_NO_PAD.encode(tape_to_bytes(tape))
}

pub fn decode_tape(text: &str) -> Result<Tape, LinkError> {
    tape_from_bytes(&URL_SAFE_NO_PAD.decode(text)?)
}

/// A course as URL-safe text: compact RON, deflated. The name is left out: shared
/// content carries no free text (PLAN.md, Step 9), and the fingerprint, which the tape
/// is checked against, never included it.
pub fn encode_course(course: &Course) -> String {
    let anonymous = Course {
        name: String::new(),
        ..course.clone()
    };
    let ron = ron::to_string(&anonymous).expect("a course always serializes");
    URL_SAFE_NO_PAD.encode(miniz_oxide::deflate::compress_to_vec(ron.as_bytes(), 9))
}

/// The inverse of [`encode_course`]; the course is validated.
pub fn decode_course(text: &str) -> Result<Course, LinkError> {
    let packed = URL_SAFE_NO_PAD.decode(text)?;
    let ron =
        miniz_oxide::inflate::decompress_to_vec_with_limit(&packed, MAX_COURSE_BYTES)
            .map_err(|_| LinkError::Deflate)?;
    let ron = String::from_utf8(ron).map_err(|_| LinkError::Deflate)?;
    Ok(Course::parse_with(&ron, ron::from_str)?)
}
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
/// A course as written by a designer or an editor.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Course {
    pub name: String,
    /// Seed for anything random on the course (cannonballs, Step 3). Part of the
    /// fingerprint, so a replay on a reseeded course is rejected.
    #[serde(default)]
    pub seed: u64,
    /// Where the feet start.
    pub spawn: (f32, f32),
    /// Crossing this x finishes the run.
    pub finish_x: f32,
    /// Falling below this y ends the run.
    #[serde(default = "default_kill_y")]
    pub kill_y: f32,
    /// Left out when written if it is [`Params::EARTH`], as course files leave it out
    /// (Step 4: it is most of a shared course's size).
    #[serde(default, skip_serializing_if = "Params::is_earth")]
    pub params: Params,
    pub pieces: Vec<Piece>,
}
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
/// Which course a link plays.
#[derive(Debug, Clone, PartialEq)]
pub enum CourseRef {
    /// A built-in course, by its file stem.
    Named(String),
    /// A course carried in the link itself.
    Inline(Course),
}

/// A course, and optionally a run on it to race as a ghost.
#[derive(Debug, Clone, PartialEq)]
pub struct Link {
    pub course: CourseRef,
    pub tape: Option<Tape>,
}

/// A course name a link may use: a file stem, never a path.
pub fn valid_name(name: &str) -> bool {
    (1..=MAX_NAME).contains(&name.len())
        && name.bytes().all(|b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-'
        })
}

/// The query string, starting with `?`.
impl fmt::Display for Link {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.course {
            CourseRef::Named(name) => write!(f, "?course={name}")?,
            CourseRef::Inline(course) => {
                write!(f, "?custom={}", encode_course(course))?
            }
        }
        if let Some(tape) = &self.tape {
            write!(f, "&tape={}", encode_tape(tape))?;
        }
        Ok(())
    }
}

/// A whole URL or just its query string (with or without `?`). Unknown keys are
/// ignored. An inline course is validated and the tape is checked; a named course can
/// only be checked against its tape once the caller has loaded it (see
/// [`Link::check_course`]).
impl FromStr for Link {
    type Err = LinkError;

    fn from_str(url: &str) -> Result<Link, LinkError> {
        let query = url.split_once('?').map_or(url, |(_, q)| q);
        let query = query.split_once('#').map_or(query, |(q, _)| q);
        let mut course = None;
        let mut tape = None;
        for pair in query.split('&') {
            match pair.split_once('=') {
                Some(("course", name)) => {
                    if !valid_name(name) {
                        return Err(LinkError::BadName);
                    }
                    if course.is_some() {
                        return Err(LinkError::NoCourse);
                    }
                    course = Some(CourseRef::Named(name.to_string()));
                }
                Some(("custom", data)) => {
                    if course.is_some() {
                        return Err(LinkError::NoCourse);
                    }
                    course = Some(CourseRef::Inline(decode_course(data)?));
                }
                Some(("tape", data)) => tape = Some(decode_tape(data)?),
                _ => {}
            }
        }
        let link = Link {
            course: course.ok_or(LinkError::NoCourse)?,
            tape,
        };
        if let CourseRef::Inline(course) = &link.course {
            link.check_course(course)?;
        }
        Ok(link)
    }
}

impl Link {
    /// The tape, if any, must have been recorded on `course`.
    pub fn check_course(&self, course: &Course) -> Result<(), LinkError> {
        match &self.tape {
            Some(tape) if tape.course != course.fingerprint() => {
                Err(LinkError::WrongCourse {
                    tape: tape.course,
                    course: course.fingerprint(),
                })
            }
            _ => Ok(()),
        }
    }
}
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
fn hostile_bytes_are_rejected() {
    let bytes = tape_to_bytes(&sample_tape());
    assert_eq!(tape_from_bytes(&[]), Err(LinkError::Truncated));
    assert_eq!(tape_from_bytes(&[2]), Err(LinkError::Format(2)));
    assert_eq!(tape_from_bytes(&bytes[..5]), Err(LinkError::Truncated));
    // Cut in the middle of the last change.
    let cut = &bytes[..bytes.len() - 1];
    assert_eq!(tape_from_bytes(cut), Err(LinkError::Truncated));
    // Every prefix and every single-byte change either decodes to a tape that
    // passes the check, or is rejected; none panics.
    for end in 0..bytes.len() {
        let _ = tape_from_bytes(&bytes[..end]);
    }
    for i in 0..bytes.len() {
        for b in [0x00, 0x7f, 0x80, 0xff] {
            let mut bad = bytes.clone();
            bad[i] = b;
            if let Ok(tape) = tape_from_bytes(&bad) {
                assert_eq!(tape.check(), Ok(()));
            }
        }
    }
    assert_eq!(decode_tape("not base64!"), Err(LinkError::Base64));
}
```

Every prefix and every single-byte change must either decode to a tape that passes the
check, or be rejected. None may panic.

### What a server does

`cc-cli link check` does what Step 9's server does with a submitted run (Chapter 21):
decode, load the course, replay, and believe only the referee.

```rust
/// What a server would do with a submitted run: decode, load, replay, and believe
/// only the referee.
fn check_link(url: &str) -> Result<ExitCode> {
    let link: Link = url.parse()?;
    let (label, course) = match &link.course {
        CourseRef::Named(name) => {
            let path = courses_dir().join(format!("{name}.course.ron"));
            let text = std::fs::read_to_string(&path)
                .map_err(|e| format!("no course {name}: {e}"))?;
            (name.as_str(), Course::parse_with(&text, ron::from_str)?)
        }
        CourseRef::Inline(course) => ("carried in the link", course.clone()),
    };
    link.check_course(&course)?;
    println!(
        "course  {label} (fingerprint {:016x}), finish at x = {} m",
        course.fingerprint(),
        course.finish_x
    );
    let Some(tape) = &link.tape else {
        println!("no run in the link");
        return Ok(ExitCode::SUCCESS);
    };
    let (_, summary) = replay(&Track::new(&course), tape, MAX_TICKS)?;
    println!(
        "run     {:?} in {:.3} s ({} ticks, {} presses), final hash {:016x}",
        summary.outcome,
        seconds(summary.ticks),
        summary.ticks,
        tape.presses(),
        summary.final_hash
    );
    Ok(if summary.outcome == Outcome::Finished {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}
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
fn golden_runs_survive_a_link() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let dir = root.join("crates/cc-sim/tests/golden");
    let files: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    for file in &files {
        let text = std::fs::read_to_string(file).unwrap();
        let golden: Golden = ron::from_str(&text).unwrap();
        let path = root.join("assets/courses").join(&golden.course_file);
        let text = std::fs::read_to_string(path).unwrap();
        let course = Course::parse_with(&text, ron::from_str).unwrap();
        let name = golden.course_file.trim_end_matches(".course.ron");
        for course_ref in [
            CourseRef::Named(name.to_string()),
            CourseRef::Inline(course.clone()),
        ] {
            let link = Link {
                course: course_ref,
                tape: Some(golden.tape.clone()),
            };
            let back = link.to_string().parse::<Link>().unwrap();
            let carried = match &back.course {
                CourseRef::Named(_) => course.clone(),
                CourseRef::Inline(inline) => inline.clone(),
            };
            back.check_course(&carried).unwrap();
            let tape = back.tape.unwrap();
            let (_, got) = replay(&Track::new(&carried), &tape, 72_000).unwrap();
            assert_eq!(got, golden.expected, "{name}");
        }
    }
    assert!(files.len() >= 8);
}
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
/// The built-in courses, compiled in: the browser has no file system, and a share
/// link names a course only if every copy of the game has the same one.
macro_rules! builtin {
    ($($name:literal),+ $(,)?) => {
        [$((
            $name,
            include_str!(concat!("../../../assets/courses/", $name, ".course.ron")),
        )),+]
    };
}

/// `(name, RON)`, in the order of the menu.
pub const BUILTIN: [(&str, &str); 8] = builtin![
    "training", "flat", "gaps", "warped", "bars", "rope", "bounce", "cannons",
];

/// The built-in courses, parsed once.
pub fn builtin_courses() -> &'static [(&'static str, Course)] {
    static COURSES: OnceLock<Vec<(&'static str, Course)>> = OnceLock::new();
    COURSES.get_or_init(|| {
        BUILTIN
            .iter()
            .map(|&(name, text)| {
                let course = Course::parse_with(text, ron::from_str)
                    .unwrap_or_else(|e| panic!("built-in course {name}: {e}"));
                (name, course)
            })
            .collect()
    })
}

/// The name of the built-in course with this fingerprint, if any.
pub fn builtin_name(course: &Course) -> Option<&'static str> {
    builtin_by_fingerprint(course.fingerprint()).map(|(name, _)| name)
}

/// The built-in course with this fingerprint, and its name. The server asks for every
/// run it ranks, so the fingerprints are computed once.
pub fn builtin_by_fingerprint(
    fingerprint: u64,
) -> Option<(&'static str, &'static Course)> {
    static FINGERPRINTS: OnceLock<Vec<u64>> = OnceLock::new();
    let fingerprints = FINGERPRINTS.get_or_init(|| {
        builtin_courses()
            .iter()
            .map(|(_, c)| c.fingerprint())
            .collect()
    });
    builtin_courses()
        .iter()
        .zip(fingerprints)
        .find(|&(_, &f)| f == fingerprint)
        .map(|((name, course), _)| (*name, course))
}

/// The built-in course with this name.
pub fn builtin_course(name: &str) -> Option<&'static Course> {
    builtin_courses()
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, course)| course)
}
```

The game re-exports them and adds a name for the screen:

```rust
/// The built-in courses live in `cc-share` since Step 9: the server compiles the same
/// files in, so a link's `course=training` and a ranked run on it mean the same course
/// in every copy of the game and on the server.
pub use cc_share::builtin::{BUILTIN, builtin_course, builtin_courses, builtin_name};

/// A course's name for the screen. Shared courses carry no name (shared content has
/// no free text), so they are called by their fingerprint.
pub fn display_name(course: &Course) -> String {
    if course.name.is_empty() {
        format!("Shared course {:08x}", course.fingerprint() >> 32)
    } else {
        course.name.clone()
    }
}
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
/// In a browser: the page's query string, if it holds a link. A bad link must not
/// leave a blank page, so it falls back to the training course with a notice.
fn web_launch() -> Launch {
    let query = store::page_query().unwrap_or_default();
    let linked = query.contains("course=") || query.contains("custom=");
    let (course, ghost, notice) = match linked.then(|| open_link(&query)) {
        Some(Ok((course, ghost))) => (course, ghost, None),
        Some(Err(e)) => (default_course(), None, Some(e.to_string())),
        None => (default_course(), None, None),
    };
    // The rest of the query's first `key=value` pair that starts with `prefix`.
    let param = |prefix: &str| {
        query
            .trim_start_matches('?')
            .split('&')
            .find_map(|pair| pair.strip_prefix(prefix))
    };
    // `&edit` opens the World Editor; `&edit=easier` or `&edit=fix` also starts a
    // helper (Step 6). A link ignores keys it doesn't know, so this one is ours.
    let edit = param("edit");
    Launch {
        course,
        source: InputSource::Live,
        ghost,
        flow: FlowSettings {
            store: Store::default_for_platform(),
            share_base: String::new(),
            notice,
        },
        capture: CaptureSettings::default(),
        debug: true,
        edit: edit
            .and_then(|helper| helper.strip_prefix('=')?.parse().ok())
            .unwrap_or_default(),
        start_editing: edit.is_some(),
        // `&lab=search` opens the Dojo and Labs on a tab.
        lab: param("lab=").and_then(|tab| tab.parse().ok()),
        zoom: 1.0,
        // `&server=` names a leaderboard server; otherwise the page's own origin,
        // where `cc-server --web` serves the game and the API together.
        server: param("server=")
            .map(str::to_string)
            .or_else(store::page_origin),
        // `&time=dusk` and `&camera=first` (Step 10).
        time: param("time=")
            .and_then(|time| time.parse().ok())
            .unwrap_or_default(),
        camera: param("camera=")
            .and_then(|camera| camera.parse().ok())
            .unwrap_or_default(),
        film: None,
    }
}

fn default_course() -> Course {
    cc_game::builtin_courses()[0].1.clone()
}
```

A bad link in a browser must not leave a blank page, so it falls back to the training
course and shows the reason in the menu. Natively, a bad `--link` is an error on the
command line, like a bad `--tape`. Both paths open the link with the same function:

```rust
/// Everything the app is built from, read from the command line or from the page.
struct Launch {
    course: Course,
    source: InputSource,
    ghost: Option<GhostRun>,
    flow: FlowSettings,
    capture: CaptureSettings,
    debug: bool,
    edit: EditorStart,
    start_editing: bool,
    /// Open the lab on this tab at start.
    lab: Option<Tab>,
    zoom: f32,
    /// The leaderboard server, if any (Step 9).
    server: Option<String>,
    /// The time of day and the camera at start (Step 10).
    time: TimeOfDay,
    camera: CameraMode,
    /// Film the replay instead of showing it (Step 10).
    film: Option<FilmSettings>,
}

/// The course of a link, and the run in it as a ghost. A named course is the
/// built-in one (or, natively, the file in assets/courses/); the tape must have been
/// recorded on it, and the referee replays it before it may race.
fn open_link(text: &str) -> Result<(Course, Option<GhostRun>)> {
    let link: Link = text.parse().map_err(|e| format!("link: {e}"))?;
    let course = match &link.course {
        CourseRef::Named(name) => cc_game::load_named_course(name)?,
        CourseRef::Inline(course) => course.clone(),
    };
    link.check_course(&course)
        .map_err(|e| format!("link: {e}"))?;
    let track = Track::new(&course);
    let ghost = link
        .tape
        .map(|tape| GhostRun::new(&track, tape, GhostOrigin::Shared))
        .transpose()
        .map_err(|e| format!("link: {e}"))?;
    Ok((course, ghost))
}
```

**The canvas.** The window gets `canvas: Some("#game")` and
`fit_canvas_to_parent: true`. Natively Bevy ignores both; in a browser, Bevy draws
into the page's `<canvas id="game">` and follows its size.

**Storage and the address bar.** `store.rs` has a small `web` module with two
versions, chosen by `cfg(target_arch = "wasm32")`:

```rust
#[cfg(target_arch = "wasm32")]
mod web {
    use wasm_bindgen::JsValue;

    fn storage() -> Option<web_sys::Storage> {
        web_sys::window()?.local_storage().ok()?
    }

    pub fn get(key: &str) -> Option<String> {
        storage()?.get_item(key).ok()?
    }

    pub fn set(key: &str, value: &str) -> Result<(), String> {
        let storage = storage().ok_or("no localStorage")?;
        storage
            .set_item(key, value)
            .map_err(|e| format!("localStorage: {e:?}"))
    }

    pub fn query() -> Option<String> {
        web_sys::window()?.location().search().ok()
    }

    pub fn origin() -> Option<String> {
        web_sys::window()?.location().origin().ok()
    }

    pub fn set_query(query: &str) {
        let Some(window) = web_sys::window() else {
            return;
        };
        let path = window.location().pathname().unwrap_or_default();
        if let Ok(history) = window.history() {
            let url = format!("{path}{query}");
            let _ = history.replace_state_with_url(&JsValue::NULL, "", Some(&url));
        }
    }
}

/// Natively there is no browser: nothing to read, nothing to show.
#[cfg(not(target_arch = "wasm32"))]
mod web {
    pub fn get(_key: &str) -> Option<String> {
        None
    }

    pub fn set(_key: &str, _value: &str) -> Result<(), String> {
        Err("localStorage exists only in a browser".to_string())
    }

    pub fn query() -> Option<String> {
        None
    }

    pub fn origin() -> Option<String> {
        None
    }

    pub fn set_query(_query: &str) {}
}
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
#!/bin/sh
# Build the browser version of the game into web/dist/ (Step 4).
#
#   web/build.sh
#   python3 -m http.server --directory web/dist 8080    # then open localhost:8080
#
# Needs the wasm32-unknown-unknown target (rustup target add wasm32-unknown-unknown)
# and wasm-bindgen-cli at the version of the wasm-bindgen crate in Cargo.lock.
# wasm-opt (Binaryen) is optional: it makes the module smaller.
set -eu
cd "$(dirname "$0")/.."

cargo build --profile web --target wasm32-unknown-unknown -p cc-game
rm -rf web/dist
wasm-bindgen --target web --no-typescript --remove-name-section \
    --remove-producers-section --out-dir web/dist --out-name cc-game \
    target/wasm32-unknown-unknown/web/cc-game.wasm
if command -v wasm-opt >/dev/null 2>&1; then
    # The features Rust's wasm32 target turns on by default.
    wasm-opt -Os --enable-bulk-memory --enable-nontrapping-float-to-int \
        --enable-sign-ext --enable-reference-types --enable-multivalue \
        --enable-mutable-globals \
        -o web/dist/cc-game_bg.wasm web/dist/cc-game_bg.wasm
fi
cp web/index.html web/dist/
ls -l web/dist
echo "serve: python3 -m http.server --directory web/dist 8080"
```

The profile is in the workspace manifest:

```toml
# The browser build (web/build.sh): optimized for size, one LTO pass across all
# crates. Download size matters more on the web than build time. Symbols are removed
# by wasm-bindgen (--remove-name-section), not by `strip`, which would also remove
# the section that tells wasm-bindgen which wasm features the module uses.
[profile.web]
inherits = "release"
opt-level = "s"
lto = "thin"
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
/// `(course file, golden file)` for every golden tape, compiled in.
macro_rules! goldens {
    ($($name:literal),+ $(,)?) => {
        [$((
            include_str!(concat!("../../../assets/courses/", $name, ".course.ron")),
            include_str!(concat!("golden/", $name, ".golden.ron")),
        )),+]
    };
}

const GOLDENS: [(&str, &str); 8] = goldens![
    "flat", "gaps", "training", "warped", "bars", "rope", "bounce", "cannons",
];
```

```rust
fn golden_tapes_replay_exactly_on_wasm32() {
    for (course, golden) in GOLDENS {
        let golden: Golden = ron::from_str(golden).unwrap();
        let course = Course::parse_with(course, ron::from_str).unwrap();
        let track = Track::new(&course);
        let (_, got) = replay(&track, &golden.tape, 72_000).unwrap();
        assert_eq!(got, golden.expected, "{}", golden.course_file);
    }
}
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
