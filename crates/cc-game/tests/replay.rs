//! The game's fixed-step wiring must give the referee's result bit for bit.
//!
//! The golden tapes are replayed through `RunPlugin` in a headless app, once from the
//! tape and once through `HeldInput`, as the keyboard would deliver them. Any missed or
//! doubled tick, or input applied to the wrong tick, changes the final hash.

use std::path::Path;
use std::time::Duration;

use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use cc_game::run::{HeldInput, InputSource, Run, RunPlugin};
use cc_sim::{Golden, TICK_HZ};

// ANCHOR: helpers
fn golden(name: &str) -> Golden {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(format!("../cc-sim/tests/golden/{name}.golden.ron"));
    ron::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn app(name: &str, source: InputSource, frame: Duration) -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins)
        .add_plugins(RunPlugin {
            course: cc_game::load_course(name).unwrap(),
            source,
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
