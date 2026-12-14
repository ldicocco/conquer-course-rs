//! The game's fixed-step wiring must give the referee's result bit for bit.
//!
//! The golden tapes are replayed through `RunPlugin` in a headless app, once from the
//! tape and once through `HeldInput`, as the keyboard would deliver them. Any missed or
//! doubled tick, or input applied to the wrong tick, changes the final hash. Step 4
//! adds the ghost, which must match the run tick for tick, and the restart.

use std::path::Path;
use std::time::Duration;

use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use bevy::time::TimeUpdateStrategy;
use cc_game::run::{
    Ghost, GhostOrigin, GhostRun, HeldInput, InputSource, MAX_REPLAY_TICKS, Phase, Run,
    RunPlugin,
};
use cc_sim::{Golden, Outcome, SimState, TICK_HZ, Tape, Track};

// ANCHOR: helpers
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
// ANCHOR_END: helpers

// ANCHOR: frame_rates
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
// ANCHOR_END: frame_rates

#[test]
// ANCHOR: live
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
// ANCHOR_END: live

// ANCHOR: ghost_lockstep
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
// ANCHOR_END: ghost_lockstep

#[test]
fn a_replay_that_never_ends_runs_out_of_time() {
    // Standing still on the flat course neither finishes nor falls. The game must
    // stop the replay where `cc_sim::replay` does, with the same summary, so that
    // `--exit-on-end`, `--screenshot` and films end; the ghost waits there too.
    let track = Track::new(&cc_game::load_course("flat").unwrap());
    let tape = Tape::new(track.fingerprint);
    let (_, expected) = cc_sim::replay(&track, &tape, MAX_REPLAY_TICKS).unwrap();
    assert_eq!(expected.outcome, Outcome::TimedOut);
    assert_eq!(expected.ticks, MAX_REPLAY_TICKS);
    // A tenth of a second per frame: 12 ticks, so the ten minutes take 6,000 frames.
    let frame = Duration::from_millis(100);
    let mut app = app("flat", InputSource::Replay(tape.clone()), frame);
    let ghost = GhostRun::new(&track, tape, GhostOrigin::File).unwrap();
    app.insert_resource(Ghost(Some(ghost)));
    for _ in 0..7_000 {
        app.update();
        if app.world().resource::<Run>().summary.is_some() {
            break;
        }
    }
    // One more frame: no tick after the end, and the phase is `Ended`.
    app.update();
    let world = app.world();
    let run = world.resource::<Run>();
    assert_eq!(run.summary, Some(expected));
    assert_eq!(run.current.tick, MAX_REPLAY_TICKS);
    assert_eq!(*world.resource::<State<Phase>>().get(), Phase::Ended);
    let ghost = world.resource::<Ghost>().0.as_ref().unwrap();
    assert_eq!(ghost.current, run.current);
}

// ANCHOR: restart_test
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
// ANCHOR_END: restart_test

#[test]
fn builtin_courses_are_the_course_files() {
    for (name, course) in cc_game::builtin_courses() {
        let path = cc_game::courses_dir().join(format!("{name}.course.ron"));
        let text = std::fs::read_to_string(path).unwrap();
        let file = cc_sim::Course::parse_with(&text, ron::from_str).unwrap();
        assert_eq!(course, &file, "{name}");
        assert_eq!(cc_game::builtin_name(course), Some(*name));
    }
}
