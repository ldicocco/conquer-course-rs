//! The solver inside the game, driven a slice per frame as in a browser: it reaches
//! the same route as the command line, measures its windows, and gives the course an
//! ideal ghost when there is none.

use std::time::Duration;

use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use bevy::time::TimeUpdateStrategy;
use cc_game::run::{Ghost, GhostOrigin, InputSource, Phase, RunPlugin};
use cc_game::solver::{SolveMode, SolverPlugin, Verdict};
use cc_sim::Track;
use cc_solve::{Limits, Status, Strategy, solve};

#[test]
// ANCHOR: sliced_test
fn a_sliced_solver_reaches_the_verdict_without_blocking_a_frame() {
    let course = cc_game::load_course("training").unwrap();
    let track = Track::new(&course);
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, StatesPlugin))
        .add_plugins(RunPlugin {
            course,
            source: InputSource::Live,
            start: Phase::Menu,
        })
        .add_plugins(SolverPlugin(SolveMode::Sliced { budget: 2_000 }))
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
            16,
        )));
    let mut frames = 0;
    while !matches!(app.world().resource::<Verdict>(), Verdict::Solved { .. }) {
        app.update();
        frames += 1;
        assert!(frames < 10_000, "no verdict after {frames} frames");
    }
    // More than one frame: the work was spread out.
    assert!(frames > 5, "{frames} frames");
    let Verdict::Solved { route, windows, .. } = app.world().resource::<Verdict>()
    else {
        unreachable!();
    };
    let Status::Solved(direct) = solve(&track, Strategy::AStar, Limits::default()).0
    else {
        panic!("training has a route");
    };
    assert_eq!(route, &direct);
    assert_eq!(windows.len(), route.plan.presses.len());
    let ghost = app.world().resource::<Ghost>().0.as_ref().unwrap();
    assert_eq!(ghost.origin, GhostOrigin::Ideal);
    assert_eq!(ghost.summary.ticks, route.ticks);
}
// ANCHOR_END: sliced_test
