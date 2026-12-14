//! The run: `cc-sim` stepped by Bevy's fixed clock at 120 Hz, and the ghost beside it.
//!
//! This plugin needs no window, renderer or keyboard, so tests can drive it with
//! `MinimalPlugins` and `StatesPlugin` (see `tests/replay.rs`). Rendering and input
//! are separate plugins that only read [`Run`] and [`Ghost`], write [`HeldInput`] and
//! move between [`Phase`]s.

use std::collections::VecDeque;

use bevy::prelude::*;
use cc_sim::{
    Course, Events, Input, RunSummary, SimState, TICK_HZ, Tape, Track, WrongCourse,
    replay, step, summarize,
};

// ANCHOR: active_course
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
// ANCHOR_END: active_course

// ANCHOR: phase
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
// ANCHOR_END: phase

// ANCHOR: run_resource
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
// ANCHOR_END: run_resource

// ANCHOR: run_new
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
// ANCHOR_END: run_new

// ANCHOR: ghost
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
// ANCHOR_END: ghost

// ANCHOR: input_source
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
// ANCHOR_END: input_source

// ANCHOR: messages
/// Recent simulator events, newest last, for the HUD.
#[derive(Resource, Default)]
pub struct EventLog(pub VecDeque<(u32, Events)>);

/// Sent once when a run finishes or falls.
#[derive(Message, Clone, Copy, Debug)]
pub struct RunEnded(pub RunSummary);

/// The simulator steps inside `FixedUpdate`: the run, then the ghost.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct SimStep;
// ANCHOR_END: messages

// ANCHOR: plugin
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
// ANCHOR_END: plugin

const LOG_LEN: usize = 32;

// ANCHOR: step_run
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
// ANCHOR_END: step_run

// ANCHOR: step_ghost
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
// ANCHOR_END: step_ghost

// ANCHOR: restart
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
// ANCHOR_END: restart
