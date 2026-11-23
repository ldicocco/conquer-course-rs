//! The simulator against the textbook. These numbers are also the first Dojo lesson:
//! a stepped simulation is close to the formula, and the difference can be explained.

use cc_sim::{Course, Events, Input, Params, Piece, SimState, TICK_HZ, Track, step};

fn flat_track(params: Params) -> Track {
    let course = Course {
        name: "flat".into(),
        seed: 0,
        spawn: (1.0, 0.0),
        finish_x: 400.0,
        kill_y: -6.0,
        params,
        pieces: vec![Piece::Ground {
            x0: 0.0,
            x1: 500.0,
            top: 0.0,
        }],
    };
    course.validate().unwrap();
    Track::new(&course)
}

// ANCHOR: running_jump
/// Run to top speed, jump, and measure (horizontal range, apex, airtime in ticks).
fn running_jump(track: &Track) -> (f32, f32, u32) {
    let mut s = SimState::spawn(track);
    while s.vx < track.params.run_speed {
        step(track, &mut s, Input::RIGHT);
    }
    step(track, &mut s, Input::RIGHT.with(Input::JUMP));
    assert!(s.events.has(Events::JUMPED));
    // Take-off is measured from the start of the jump tick.
    let x0 = s.x - s.vx / TICK_HZ as f32;
    let t0 = s.tick - 1;
    let mut apex = s.y;
    loop {
        step(track, &mut s, Input::RIGHT);
        apex = apex.max(s.y);
        if s.events.has(Events::LANDED) {
            return (s.x - x0, apex, s.tick - t0);
        }
    }
}
// ANCHOR_END: running_jump

#[test]
// ANCHOR: formula_test
fn running_jump_matches_projectile_formula() {
    let p = Params::EARTH;
    let (range, apex, ticks) = running_jump(&flat_track(p));

    // Continuous: T = 2·v/g, range = vx·T, apex = v²/2g.
    let t = 2.0 * p.jump_speed / p.gravity;
    let exact_range = p.run_speed * t;
    let exact_apex = p.jump_apex();

    // Semi-implicit Euler with dt = 1/120 lands within a tick or so of the formula, and
    // its apex is lower by about v·dt/2. Both errors shrink as dt does.
    let dt = 1.0 / TICK_HZ as f32;
    assert!(
        (range - exact_range).abs() <= 1.5 * p.run_speed * dt,
        "range {range} vs {exact_range}"
    );
    assert!(
        apex <= exact_apex && exact_apex - apex <= p.jump_speed * dt,
        "apex {apex} vs {exact_apex}"
    );
    assert!(
        (ticks as f32 - t * TICK_HZ as f32).abs() <= 1.5,
        "airtime {ticks} ticks vs {}",
        t * TICK_HZ as f32
    );
}
// ANCHOR_END: formula_test

#[test]
// ANCHOR: gravity_test
fn lower_gravity_jumps_farther_in_proportion() {
    // Halving g doubles airtime and range, as the formula says.
    let earth = running_jump(&flat_track(Params::EARTH)).0;
    let half = running_jump(&flat_track(Params {
        gravity: Params::EARTH.gravity / 2.0,
        ..Params::EARTH
    }))
    .0;
    let ratio = half / earth;
    assert!((ratio - 2.0).abs() < 0.03, "ratio {ratio}");
}
// ANCHOR_END: gravity_test

#[test]
// ANCHOR: same_bits
fn the_same_inputs_give_the_same_bits() {
    let track = flat_track(Params::EARTH);
    let script = |tick: u32| -> Input {
        match tick % 97 {
            0 => Input::RIGHT.with(Input::JUMP),
            40..=45 => Input::RIGHT.with(Input::DOWN),
            60..=70 => Input::NONE,
            _ => Input::RIGHT,
        }
    };
    let run = || {
        let mut s = SimState::spawn(&track);
        let mut hashes = Vec::new();
        for _ in 0..3000 {
            let input = script(s.tick);
            step(&track, &mut s, input);
            hashes.push(s.hash());
        }
        hashes
    };
    assert_eq!(run(), run());
}
// ANCHOR_END: same_bits
