//! The lessons against what they teach: the numbers a lesson shows must be the ones
//! the referee produces, and must say what the lesson says they say.

use std::path::Path;

use cc_lab::dojo::{self, errors};
use cc_lab::labs::{self, diverge, flip};
use cc_sim::{Course, Golden, Input, Track};

fn load(name: &str) -> Course {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(format!("../../assets/courses/{name}.course.ron"));
    Course::parse_with(&std::fs::read_to_string(path).unwrap(), ron::from_str).unwrap()
}

fn golden(name: &str) -> Golden {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(format!("../cc-sim/tests/golden/{name}.golden.ron"));
    ron::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

#[test]
// ANCHOR: jump_test
fn the_lab_integrator_at_120_hz_is_the_referee() {
    for speed in [3.0, 5.0, 7.0] {
        let jump = dojo::jump(speed);
        let (_, at_120) = jump.steps.iter().find(|(hz, _)| *hz == 120).unwrap();
        // Bit for bit, up to the landing tick (where the referee stops on the ground
        // and the integrator clamps at zero).
        let n = jump.referee.len().min(at_120.len()) - 1;
        assert_eq!(&jump.referee[..n], &at_120[..n], "{speed} m/s");
        // The apex's error is proportional to the step (Chapter 5): it halves when the
        // rate doubles. The range's is not: the landing is found on a tick, so it is
        // off by up to one step's distance, and two rates can land on the same instant.
        let error = |hz: u32| {
            let (_, flight) = jump.steps.iter().find(|(h, _)| *h == hz).unwrap();
            errors(flight, speed)
        };
        for hz in [30, 60, 120] {
            let ratio = error(hz).0 / error(2 * hz).0;
            assert!((1.9..2.1).contains(&ratio), "{speed} m/s, {hz} Hz: {ratio}");
            let step = speed / hz as f32;
            assert!(error(hz).1.abs() <= step * 1.01, "{speed} m/s, {hz} Hz");
        }
    }
}
// ANCHOR_END: jump_test

#[test]
// ANCHOR: swing_test
fn the_referees_swing_is_close_to_the_exact_period() {
    for i in 1..=8 {
        let s = dojo::swing(0.15 * i as f32, 3.0);
        // Within 5%: the referee's swing has air drag, the textbook's doesn't. Drag
        // shrinks the swing as it goes, and a smaller swing is a shorter one, so the
        // referee falls below the exact period as the amplitude grows.
        assert!((s.referee - s.exact).abs() < 0.05 * s.exact, "{s:?}");
        // The small-angle formula drifts away from the exact period as the amplitude
        // grows; the exact period is always the longer.
        assert!(s.exact >= s.small_angle);
    }
}
// ANCHOR_END: swing_test

#[test]
fn a_bounce_keeps_about_restitution_squared() {
    let energy = dojo::bounce(3.0, 0.8, 5.0);
    let start = energy[0].total();
    // The first peak after the first bounce: where the potential is highest after the
    // body has left the bed.
    let bounced = energy
        .iter()
        .skip_while(|e| e.potential > 0.1)
        .skip_while(|e| e.potential <= 0.1)
        .map(|e| e.total())
        .fold(0.0f32, f32::max);
    let kept = bounced / start;
    assert!((0.55..0.75).contains(&kept), "kept {kept}");
}

#[test]
// ANCHOR: determinism_test
fn a_tape_replays_the_same_and_one_bit_changes_the_rest() {
    let course = load("training");
    let track = Track::new(&course);
    let g = golden("training");
    let same = diverge(&track, &g.tape, &g.tape, 72_000);
    assert_eq!(same.hashes.0, same.hashes.1);
    assert_eq!(same.first, None);
    assert_eq!(same.hashes.0, g.expected.final_hash);
    // The first jump is pressed on tick 369. Pressed one tick early instead: the runs
    // part on that tick (the state after it is tick 369)... and meet again. At full
    // speed x grows by the same step whether the body is in the air or not, so once
    // both have landed they are the same bits, and the final hashes are equal.
    let jump = g.tape.changes[1].0;
    let early = flip(&g.tape, jump - 1, Input::JUMP);
    let d = diverge(&track, &g.tape, &early, 72_000);
    assert_eq!(d.first, Some(jump));
    assert_eq!(d.hashes.0, d.hashes.1);
    // RIGHT let go for one tick on flat ground: the runner loses a little speed, every
    // later press comes at a slightly different place, and the run ends 85 ticks later.
    let lag = flip(&g.tape, 200, Input::RIGHT);
    let d = diverge(&track, &g.tape, &lag, 72_000);
    assert_eq!(d.first, Some(201));
    assert_ne!(d.hashes.0, d.hashes.1);
    assert_eq!((d.ends[0].0, d.ends[1].0), (1406, 1491));
}
// ANCHOR_END: determinism_test

#[test]
fn greedy_explores_less_and_finds_slower_routes_on_gaps() {
    let attempts = labs::compare(&load("gaps"), 500_000, 1_000);
    let [greedy, quick, astar] = attempts.as_slice() else {
        panic!("three strategies");
    };
    assert!(greedy.stats.expanded < astar.stats.expanded);
    assert!(greedy.ticks.unwrap() > astar.ticks.unwrap());
    assert!(quick.ticks.unwrap() >= astar.ticks.unwrap());
    assert!(astar.explored.len() <= 1_000 + 1);
}

#[test]
fn a_comparison_in_slices_is_the_same_comparison() {
    let course = load("gaps");
    let whole = labs::compare(&course, 500_000, 500);
    let mut sliced = labs::Comparison::new(&course, 500_000, 500);
    let parts = loop {
        if let Some(done) = sliced.run(777) {
            break done.to_vec();
        }
    };
    let key =
        |a: &labs::Attempt| (a.strategy, a.stats.expanded, a.ticks, a.explored.clone());
    let (w, p): (Vec<_>, Vec<_>) = (
        whole.iter().map(key).collect(),
        parts.iter().map(key).collect(),
    );
    assert_eq!(w, p);
}
