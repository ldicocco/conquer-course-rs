//! One test for every cell of the primitives table marked `Implemented`.
//!
//! The table says what each move does on each obstacle; these tests check that the
//! simulator does it, one rule each. `CELLS` links every cell to its test, and
//! `every_implemented_cell_has_a_test` fails when a cell is marked `Implemented`
//! without one, or when a test claims a cell that is not marked `Implemented`.

use cc_sim::primitives::{Move as M, ObstacleKind as O, Status, TABLE, cell};
use cc_sim::{
    Course, DT, Events, Input, Mode, Params, Piece, SimState, TICK_HZ, Track, step,
};

// ANCHOR: cells
/// Every implemented cell and the test that checks its rule.
const CELLS: &[(M, O, fn())] = &[
    (M::Run, O::Ground, run_on_ground),
    (M::Run, O::Gap, run_off_an_edge),
    (M::Run, O::Wall, run_into_and_onto_a_wall),
    (M::Run, O::LowBeam, run_into_a_low_beam),
    (M::Jump, O::Ground, jump_on_ground),
    (M::Jump, O::Gap, jump_over_a_gap),
    (M::Jump, O::Wall, jump_over_or_onto_a_wall),
    (M::Jump, O::LowBeam, jump_under_a_beam),
    (M::Slide, O::Ground, slide_on_ground),
    (M::Slide, O::Gap, slide_off_an_edge),
    (M::Slide, O::Wall, slide_into_a_wall),
    (M::Slide, O::LowBeam, slide_under_a_beam),
    (M::Brace, O::Ground, brace_on_ground),
    (M::Brace, O::Wall, brace_off_a_wall),
];

#[test]
fn every_implemented_cell_has_a_test() {
    for c in TABLE.iter().filter(|c| c.status == Status::Implemented) {
        let tests = CELLS
            .iter()
            .filter(|&&(mv, on, _)| mv == c.mv && on == c.on)
            .count();
        assert_eq!(tests, 1, "{:?} × {:?}: add one test to CELLS", c.mv, c.on);
    }
    for &(mv, on, _) in CELLS {
        let status = cell(mv, on).status;
        assert_eq!(status, Status::Implemented, "{mv:?} × {on:?} has a test");
    }
}
// ANCHOR_END: cells

// ANCHOR: helpers
fn track_from(spawn: (f32, f32), pieces: Vec<Piece>) -> Track {
    let course = Course {
        name: "cell".into(),
        seed: 0,
        spawn,
        finish_x: 200.0,
        kill_y: -6.0,
        params: Params::EARTH,
        pieces,
    };
    course.validate().unwrap();
    Track::new(&course)
}

fn track(pieces: Vec<Piece>) -> Track {
    track_from((1.0, 0.0), pieces)
}

fn ground(x0: f32, x1: f32, top: f32) -> Piece {
    Piece::Ground { x0, x1, top }
}

fn wall(x0: f32, x1: f32, top: f32) -> Piece {
    Piece::Wall { x0, x1, top }
}

fn beam(x0: f32, x1: f32, bottom: f32) -> Piece {
    let thickness = 0.3;
    Piece::LowBeam {
        x0,
        x1,
        bottom,
        thickness,
    }
}

/// Step with `input(s)` until `done(s)`, and return every event seen on the way.
/// Fails after 10 simulated seconds.
fn run_until(
    track: &Track,
    s: &mut SimState,
    mut input: impl FnMut(&SimState) -> Input,
    done: impl Fn(&SimState) -> bool,
) -> Events {
    let mut all = Events::default();
    for _ in 0..10 * TICK_HZ {
        if done(s) {
            return all;
        }
        let held = input(s);
        step(track, s, held);
        all.0 |= s.events.0;
    }
    panic!("not done after 10 s: {s:?}");
}

fn right(_: &SimState) -> Input {
    Input::RIGHT
}

fn none(_: &SimState) -> Input {
    Input::NONE
}

const RIGHT_JUMP: Input = Input::RIGHT.with(Input::JUMP);
const RIGHT_DOWN: Input = Input::RIGHT.with(Input::DOWN);
const HALF: f32 = Params::EARTH.body_width / 2.0;
// ANCHOR_END: helpers

/// Ticks from `from` until `done`, holding `held`.
fn ticks_until(
    t: &Track,
    from: &SimState,
    held: Input,
    done: impl Fn(f32) -> bool,
) -> u32 {
    let mut s = from.clone();
    let start = s.tick;
    run_until(t, &mut s, |_| held, |s| done(s.vx));
    s.tick - start
}

// ANCHOR: run_cells
#[test]
fn run_on_ground() {
    // Accelerate to run_speed; slow down when released; both held = neutral.
    let t = track(vec![ground(0.0, 300.0, 0.0)]);
    let p = t.params;
    let rest = SimState::spawn(&t);
    let to_top = (p.run_speed / p.run_accel * TICK_HZ as f32).round() as u32;
    let ticks = ticks_until(&t, &rest, Input::RIGHT, |vx| vx >= p.run_speed);
    assert!(
        (to_top..=to_top + 1).contains(&ticks),
        "{ticks} ticks to top speed"
    );

    let mut top = rest;
    run_until(&t, &mut top, right, |s| s.vx >= p.run_speed);
    step(&t, &mut top, Input::RIGHT);
    assert_eq!(top.vx, p.run_speed, "top speed holds");
    let to_stop = (p.run_speed / p.ground_decel * TICK_HZ as f32).round() as u32;
    for held in [Input::NONE, Input::LEFT.with(Input::RIGHT)] {
        let ticks = ticks_until(&t, &top, held, |vx| vx == 0.0);
        assert!(
            (to_stop..=to_stop + 1).contains(&ticks),
            "{held:?}: {ticks}"
        );
    }
}

#[test]
fn run_off_an_edge() {
    // Running off an edge starts a fall; a jump is allowed for coyote_ticks more.
    let t = track(vec![ground(0.0, 10.0, 0.0)]);
    let coyote = u32::from(t.params.coyote_ticks);
    let mut edge = SimState::spawn(&t);
    run_until(&t, &mut edge, right, |s| s.mode == Mode::Airborne);
    assert!(edge.vy < 0.0, "a fall, not a jump");
    for k in [coyote, coyote + 1] {
        // Press on the k-th tick in the air.
        let mut s = edge.clone();
        for _ in 1..k {
            step(&t, &mut s, Input::RIGHT);
        }
        step(&t, &mut s, RIGHT_JUMP);
        let jumped = s.events.has(Events::JUMPED);
        assert_eq!(jumped, k <= coyote, "press on tick {k} in the air");
    }
    run_until(&t, &mut edge, right, |s| s.mode.is_final());
    assert_eq!(edge.mode, Mode::Fallen);
}

#[test]
fn run_into_and_onto_a_wall() {
    // A wall stops horizontal motion...
    let t = track(vec![ground(0.0, 50.0, 0.0), wall(10.0, 10.5, 1.5)]);
    let mut s = SimState::spawn(&t);
    let e = run_until(&t, &mut s, right, |s| s.tick >= 300);
    assert!(e.has(Events::BLOCKED));
    assert_eq!((s.x, s.vx), (10.0 - HALF, 0.0));

    // ...and the top of a wall is ground: run along it and drop off its far end.
    let t = track_from(
        (1.0, 1.0),
        vec![ground(0.0, 50.0, 0.0), wall(0.5, 4.0, 1.0)],
    );
    let mut s = SimState::spawn(&t);
    let e = run_until(&t, &mut s, right, |s| s.x >= 4.0);
    assert_eq!((s.mode, s.y), (Mode::Running, 1.0));
    assert!(!e.has(Events::BLOCKED));
    run_until(&t, &mut s, right, |s| s.events.has(Events::LANDED));
    assert_eq!(s.y, 0.0);
}

#[test]
fn run_into_a_low_beam() {
    // A standing body hits a beam whose underside is below its head.
    let head = Params::EARTH.body_height;
    for (bottom, blocked) in [(1.0, true), (head + 0.1, false)] {
        let t = track(vec![ground(0.0, 60.0, 0.0), beam(12.0, 14.0, bottom)]);
        let mut s = SimState::spawn(&t);
        let e = run_until(&t, &mut s, right, |s| s.tick >= 400);
        assert_eq!(e.has(Events::BLOCKED), blocked, "underside at {bottom} m");
        if blocked {
            assert_eq!(s.x, 12.0 - HALF);
        } else {
            assert!(s.x > 14.0);
        }
    }
}
// ANCHOR_END: run_cells

// ANCHOR: jump_cells
#[test]
fn jump_on_ground() {
    // On press: vy = jump_speed (gravity acts in the same tick).
    let t = track(vec![ground(0.0, 300.0, 0.0)]);
    let p = t.params;
    let mut s = SimState::spawn(&t);
    step(&t, &mut s, Input::JUMP);
    assert!(s.events.has(Events::JUMPED));
    assert_eq!(s.vy, p.jump_speed - p.gravity * DT);

    // A press shortly before landing counts. The press tick is the first of the
    // buffer's jump_buffer_ticks, so the first tick on the ground must come less than
    // jump_buffer_ticks ticks after it.
    let mut probe = s.clone();
    run_until(&t, &mut probe, none, |s| s.events.has(Events::LANDED));
    let grounded = probe.tick + 1;
    let buffer = u32::from(p.jump_buffer_ticks);
    for lead in [buffer - 1, buffer] {
        let press = grounded - lead;
        let mut s = s.clone();
        let tap = |s: &SimState| {
            if s.tick + 1 == press {
                Input::JUMP
            } else {
                Input::NONE
            }
        };
        run_until(&t, &mut s, tap, |s| s.tick == grounded);
        let jumped = s.events.has(Events::JUMPED);
        assert_eq!(jumped, lead < buffer, "press {lead} ticks before");
    }
}

/// Run right, jump when the feet reach `x`, and stop at the landing or the end.
fn jump_at(t: &Track, x: f32) -> (SimState, Events) {
    let mut s = SimState::spawn(t);
    run_until(t, &mut s, right, |s| s.x >= x);
    assert_eq!(s.mode, Mode::Running, "take-off from the ground");
    step(t, &mut s, RIGHT_JUMP);
    assert!(s.events.has(Events::JUMPED));
    let landed = |s: &SimState| s.events.has(Events::LANDED) || s.mode.is_final();
    let e = run_until(t, &mut s, right, landed);
    (s, e)
}

#[test]
fn jump_over_a_gap() {
    // Clears about run_speed × 2·jump_speed/g at full speed.
    let p = Params::EARTH;
    let range = p.run_speed * 2.0 * p.jump_speed / p.gravity;
    for (gap, clears) in [(range - 0.5, true), (range + 0.5, false)] {
        let far = 30.0 + gap;
        let t = track(vec![ground(0.0, 30.0, 0.0), ground(far, 300.0, 0.0)]);
        // At x = 30 the feet are on the edge and half the body is still on the ground.
        let (s, _) = jump_at(&t, 30.0);
        assert_eq!(s.mode == Mode::Running, clears, "gap of {gap} m");
        assert_eq!(s.mode == Mode::Fallen, !clears, "gap of {gap} m");
    }
}

#[test]
fn jump_over_or_onto_a_wall() {
    // Clears a wall whose top is below the apex, or lands on it. The take-off 2.5 m
    // before the wall puts the body near its apex above the wall.
    let apex = Params::EARTH.jump_apex();
    let lane = || vec![ground(0.0, 100.0, 0.0)];
    let with = |w: Piece| track(lane().into_iter().chain([w]).collect());

    let (s, e) = jump_at(&with(wall(20.0, 20.6, apex - 0.2)), 17.5);
    assert!(!e.has(Events::BLOCKED));
    assert!(s.y == 0.0 && s.x - HALF > 20.6, "over the wall: {s:?}");

    let (s, e) = jump_at(&with(wall(20.0, 24.0, apex - 0.2)), 17.5);
    assert!(!e.has(Events::BLOCKED));
    assert_eq!(s.y, apex - 0.2, "on top of the wall");

    let (_, e) = jump_at(&with(wall(20.0, 20.6, apex + 0.3)), 17.5);
    assert!(
        e.has(Events::BLOCKED),
        "a wall above the apex stops the jump"
    );
}

#[test]
fn jump_under_a_beam() {
    // The head hits the underside; vertical speed drops to zero.
    let p = Params::EARTH;
    let bottom = 2.2;
    assert!(p.body_height < bottom && bottom < p.body_height + p.jump_apex());
    let t = track(vec![ground(0.0, 50.0, 0.0), beam(0.0, 3.0, bottom)]);
    let mut s = SimState::spawn(&t);
    step(&t, &mut s, Input::JUMP);
    run_until(&t, &mut s, none, |s| s.events.has(Events::HEAD_BUMP));
    assert_eq!(s.vy, 0.0);
    assert!(
        (s.y + p.body_height - bottom).abs() < 1e-5,
        "head at the underside"
    );
    run_until(&t, &mut s, none, |s| s.events.has(Events::LANDED));
    assert_eq!(s.y, 0.0);
}
// ANCHOR_END: jump_cells

// ANCHOR: slide_cells
/// Run right and press DOWN once the feet reach `x`.
fn slide_at(t: &Track, x: f32) -> SimState {
    let mut s = SimState::spawn(t);
    run_until(t, &mut s, right, |s| s.x >= x);
    step(t, &mut s, RIGHT_DOWN);
    assert!(s.events.has(Events::SLID));
    s
}

fn sliding(s: &SimState) -> bool {
    matches!(s.mode, Mode::Sliding { .. })
}

#[test]
fn slide_on_ground() {
    // Needs speed >= slide_min_speed; body slide_height tall for slide_ticks.
    let t = track(vec![ground(0.0, 300.0, 0.0)]);
    let p = t.params;
    let mut s = SimState::spawn(&t);
    run_until(&t, &mut s, right, |s| s.vx >= p.slide_min_speed - 1.0);
    step(&t, &mut s, RIGHT_DOWN);
    assert!(!s.events.has(Events::SLID), "too slow to slide");

    let mut s = slide_at(&t, 10.0);
    assert_eq!(s.height(&t), p.slide_height);
    let mut ticks = 1;
    while sliding(&s) {
        step(&t, &mut s, Input::RIGHT);
        ticks += u16::from(sliding(&s));
    }
    assert_eq!(ticks, p.slide_ticks);
    assert_eq!(s.height(&t), p.body_height);
}

#[test]
fn slide_off_an_edge() {
    // Sliding off an edge starts a fall, with no coyote time.
    let t = track(vec![ground(0.0, 20.0, 0.0)]);
    let mut s = slide_at(&t, 17.0);
    run_until(&t, &mut s, right, |s| !sliding(s));
    assert_eq!((s.mode, s.coyote), (Mode::Airborne, 0));
    step(&t, &mut s, RIGHT_JUMP);
    assert!(!s.events.has(Events::JUMPED), "no jump after sliding off");
}

#[test]
fn slide_into_a_wall() {
    // A wall stops the slide.
    let t = track(vec![ground(0.0, 50.0, 0.0), wall(20.0, 20.5, 1.5)]);
    let mut s = slide_at(&t, 17.0);
    run_until(&t, &mut s, right, |s| s.events.has(Events::BLOCKED));
    assert!(sliding(&s), "still sliding when stopped");
    assert_eq!((s.x, s.vx), (20.0 - HALF, 0.0));
}

#[test]
fn slide_under_a_beam() {
    // Passes beams higher than slide_height; crawls on if the slide ends beneath one.
    let p = Params::EARTH;
    let cases = [
        (1.0, 2.0, false, false),
        (p.slide_height - 0.1, 2.0, true, false),
        (1.0, 10.0, false, true),
    ];
    for (bottom, length, blocked, crawls) in cases {
        let end = 20.0 + length;
        let t = track(vec![ground(0.0, 80.0, 0.0), beam(20.0, end, bottom)]);
        // A slide covers about 3.9 m: from x = 19 it carries the body past a 2 m beam.
        let mut s = slide_at(&t, 19.0);
        let mut crawled = false;
        let watch = |s: &SimState| {
            crawled |= s.mode == Mode::Sliding { ticks_left: 0 };
            Input::RIGHT
        };
        let past = |s: &SimState| s.x - HALF > end || s.events.has(Events::BLOCKED);
        let e = run_until(&t, &mut s, watch, past);
        let case = format!("underside {bottom} m, {length} m long");
        assert_eq!(e.has(Events::BLOCKED), blocked, "{case}");
        assert_eq!(crawled, crawls, "{case}");
    }
}
// ANCHOR_END: slide_cells

// ANCHOR: brace_cells
/// Run off the spawn's edge and stop at the landing, bracing in the air if asked.
fn drop_landing(t: &Track, brace: bool) -> (SimState, Events) {
    let mut s = SimState::spawn(t);
    let input = |s: &SimState| {
        if brace && s.mode == Mode::Airborne {
            RIGHT_DOWN
        } else {
            Input::RIGHT
        }
    };
    let e = run_until(t, &mut s, input, |s| s.events.has(Events::LANDED));
    (s, e)
}

/// Landing faster than hard_landing_speed without a brace is a stumble.
fn check_brace_rule(t: &Track) {
    let (s, e) = drop_landing(t, false);
    assert!(e.has(Events::HARD_LANDING) && !e.has(Events::BRACED));
    assert!(matches!(s.mode, Mode::Stumbling { .. }));
    let (s, e) = drop_landing(t, true);
    assert!(e.has(Events::BRACED) && !e.has(Events::HARD_LANDING));
    assert_eq!(s.mode, Mode::Running);
}

#[test]
fn brace_on_ground() {
    let safe = Params::EARTH.safe_drop_height();
    let high = |drop: f32| track(vec![ground(0.0, 5.0, 0.0), ground(5.0, 60.0, -drop)]);
    assert!(3.0 > safe);
    check_brace_rule(&high(3.0));
    // A lower drop needs no brace.
    let (s, e) = drop_landing(&high(safe - 0.5), false);
    assert!(!e.has(Events::HARD_LANDING));
    assert_eq!(s.mode, Mode::Running);
}

#[test]
fn brace_off_a_wall() {
    // Dropping from a wall top: same rule as ground.
    let pieces = vec![wall(0.0, 5.0, 3.0), ground(5.0, 60.0, 0.0)];
    check_brace_rule(&track_from((1.0, 3.0), pieces));
}
// ANCHOR_END: brace_cells
