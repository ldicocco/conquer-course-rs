//! The solver against the referee: its routes replay to their times, it is never
//! slower than the autopilot's golden runs, its heuristic's premise holds on every
//! step it takes, and it gives the same answer however it is sliced.

use std::path::Path;

use cc_sim::{Course, DT, Golden, Outcome, Track, replay};
use cc_solve::search::GRAB_SLACK;
use cc_solve::{
    Limits, Search, Status, Strategy, WindowSearch, difficulty, run_plan, solve,
    speed_bound, timing_windows,
};

const COURSES: [&str; 8] = [
    "flat", "gaps", "training", "warped", "bars", "rope", "bounce", "cannons",
];

fn root() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
}

fn track(name: &str) -> Track {
    let path = root().join(format!("assets/courses/{name}.course.ron"));
    let text = std::fs::read_to_string(path).unwrap();
    Track::new(&Course::parse_with(&text, ron::from_str).unwrap())
}

fn golden(name: &str) -> Golden {
    let path = root().join(format!("crates/cc-sim/tests/golden/{name}.golden.ron"));
    ron::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

#[test]
// ANCHOR: routes_test
fn routes_replay_and_beat_the_autopilot() {
    for name in COURSES {
        let track = track(name);
        let (status, stats) = solve(&track, Strategy::QUICK, Limits::default());
        let Status::Solved(route) = status else {
            panic!("{name}: {status:?}");
        };
        // The referee replays the tape to a finish, at the route's tick.
        let (_, summary) = replay(&track, &route.tape, 72_000).unwrap();
        assert_eq!(summary.outcome, Outcome::Finished, "{name}");
        assert_eq!(summary.ticks, route.ticks, "{name}");
        // The plan, played by the policy, is the same run.
        let (end, tape) = run_plan(&track, &route.plan, 72_000);
        assert_eq!(
            (end.tick, tape),
            (route.ticks, route.tape.clone()),
            "{name}"
        );
        // Never slower than the greedy autopilot that made the golden tapes.
        let autopilot = golden(name).expected.ticks;
        assert!(
            route.ticks <= autopilot,
            "{name}: {} > {autopilot}",
            route.ticks
        );
        // The heuristic's premise: no step moves the center of mass faster than the
        // bound, give or take a grab's push.
        let bound = speed_bound(&track) * DT + GRAB_SLACK;
        assert!(
            stats.max_step <= bound,
            "{name}: a step of {} m, bound {bound} m",
            stats.max_step
        );
    }
}
// ANCHOR_END: routes_test

#[test]
// ANCHOR: astar_bound_test
fn astar_keeps_the_speed_bound_where_hands_grab() {
    // Plain A* explores states the weighted search never reaches, among them grabs of
    // bars already passed, which push the body forward: the bound must cover them.
    for name in ["bars", "rope", "warped"] {
        let track = track(name);
        let (status, stats) = solve(&track, Strategy::AStar, Limits::default());
        assert!(matches!(status, Status::Solved(_)), "{name}: {status:?}");
        let bound = speed_bound(&track) * DT + GRAB_SLACK;
        assert!(
            stats.max_step <= bound,
            "{name}: a step of {} m, bound {bound} m",
            stats.max_step
        );
    }
}
// ANCHOR_END: astar_bound_test

#[test]
// ANCHOR: astar_test
fn astar_is_never_slower_than_weighted_or_greedy() {
    // The small courses: plain A* finishes quickly there even in a debug build.
    for name in ["flat", "gaps", "bounce"] {
        let track = track(name);
        let ticks = |strategy| match solve(&track, strategy, Limits::default()).0 {
            Status::Solved(route) => route.ticks,
            other => panic!("{name} {strategy:?}: {other:?}"),
        };
        let astar = ticks(Strategy::AStar);
        assert!(astar <= ticks(Strategy::QUICK), "{name}");
        assert!(astar <= ticks(Strategy::Greedy), "{name}");
    }
}
// ANCHOR_END: astar_test

#[test]
// ANCHOR: resumable_test
fn a_search_in_slices_is_the_same_search() {
    let track = track("training");
    let (whole, whole_stats) = solve(&track, Strategy::QUICK, Limits::default());
    let mut search = Search::new(&track, Strategy::QUICK, Limits::default());
    let mut slices = 0;
    while *search.run(7) == Status::Searching {
        slices += 1;
    }
    assert!(
        slices > 10,
        "the test should cut the search into many slices"
    );
    assert_eq!(*search.status(), whole);
    assert_eq!(search.stats(), whole_stats);
}
// ANCHOR_END: resumable_test

#[test]
// ANCHOR: windows_test
fn windows_measure_each_press_of_the_route() {
    let track = track("gaps");
    let Status::Solved(route) = solve(&track, Strategy::QUICK, Limits::default()).0
    else {
        panic!("gaps has a route");
    };
    let windows = timing_windows(&track, &route.plan, 60, 72_000);
    let presses: Vec<_> = windows.iter().map(|w| w.press).collect();
    assert_eq!(presses, route.plan.presses);
    for w in &windows {
        // The route jumps each gap at the last moment: a tick later, it falls...
        assert_eq!(w.late, 0, "{w:?}");
        // ...but a jump can come a good third of a second earlier and still carry.
        assert!(w.early >= 30, "{w:?}");
    }
    // Measured in slices, the windows are the same.
    let mut search = WindowSearch::new(&track, route.plan.clone(), 60, 72_000);
    let sliced = loop {
        if let Some(found) = search.run(500) {
            break found.to_vec();
        }
    };
    assert_eq!(sliced, windows);
    let d = difficulty(&windows).unwrap();
    assert_eq!(
        d.narrowest,
        windows.iter().map(|w| w.width()).min().unwrap()
    );
}
// ANCHOR_END: windows_test

#[test]
// ANCHOR: no_route_test
fn a_course_with_no_route_says_where_it_stops() {
    // The training course with its 0.7 m wall raised to 8 m: no jump, and no jump and
    // a grab at the top, clears it. (At 3 m the solver climbed it: a jump and a ledge
    // grab, which the first version of this test didn't think of.)
    let path = root().join("assets/courses/training.course.ron");
    let text = std::fs::read_to_string(path).unwrap();
    let mut course = Course::parse_with(&text, ron::from_str).unwrap();
    for piece in &mut course.pieces {
        if let cc_sim::Piece::Wall { top, .. } = piece {
            *top = 8.0;
        }
    }
    let track = Track::new(&course);
    let (status, stats) = solve(&track, Strategy::QUICK, Limits::default());
    assert_eq!(status, Status::NoRoute);
    assert!((29.0..30.1).contains(&stats.farthest), "{}", stats.farthest);
}
// ANCHOR_END: no_route_test
