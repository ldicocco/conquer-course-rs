//! The run: `cc-sim` stepped by Bevy's fixed clock at 120 Hz.
//!
//! This plugin needs no window, renderer or keyboard, so tests can drive it with
//! `MinimalPlugins` (see `tests/replay.rs`). Rendering and input are separate plugins
//! that only read [`Run`] or write [`HeldInput`].

use std::collections::VecDeque;

use bevy::prelude::*;
use cc_sim::{
    Course, Events, Input, RunSummary, SimState, TICK_HZ, Tape, Track, step, summarize,
};

// ANCHOR: active_course
/// The course being played, as written and as compiled for stepping.
#[derive(Resource)]
pub struct ActiveCourse {
    pub course: Course,
    pub track: Track,
}
// ANCHOR_END: active_course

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

/// Ask for a fresh run from the spawn.
#[derive(Message, Clone, Copy, Debug, Default)]
pub struct RestartRun;

/// Runs before and after the simulator step inside `FixedUpdate`.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct SimStep;

/// Applies [`RestartRun`] in `PreUpdate`. Systems that send it in `PreUpdate` run
/// before this set, so a restart never waits a frame.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct ApplyRestart;
// ANCHOR_END: messages

// ANCHOR: plugin
pub struct RunPlugin {
    pub course: Course,
    pub source: InputSource,
}

impl Plugin for RunPlugin {
    fn build(&self, app: &mut App) {
        let track = Track::new(&self.course);
        app.insert_resource(Time::<Fixed>::from_hz(f64::from(TICK_HZ)))
            .insert_resource(Run::new(&track))
            .insert_resource(ActiveCourse {
                course: self.course.clone(),
                track,
            })
            .insert_resource(self.source.clone())
            .init_resource::<HeldInput>()
            .init_resource::<EventLog>()
            .add_message::<RunEnded>()
            .add_message::<RestartRun>()
            .add_systems(FixedUpdate, step_run.in_set(SimStep))
            .add_systems(PreUpdate, restart_run.in_set(ApplyRestart));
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
) {
    let run = &mut *run;
    if run.current.mode.is_final() {
        // Keep the view still: no interpolation once the run is over.
        run.prev = run.current.clone();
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
    if run.current.mode.is_final() {
        let summary = summarize(&run.current);
        run.summary = Some(summary);
        ended.write(RunEnded(summary));
    }
}
// ANCHOR_END: step_run

// ANCHOR: restart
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
// ANCHOR_END: restart
