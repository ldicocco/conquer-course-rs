//! One test for every cell of the primitives table marked `Implemented`.
//!
//! The table says what each move does on each obstacle; these tests check that the
//! simulator does it, one rule each. `CELLS` links every cell to its test, and
//! `every_implemented_cell_has_a_test` fails when a cell is marked `Implemented`
//! without one, or when a test claims a cell that is not marked `Implemented`.

use cc_sim::primitives::{Move as M, ObstacleKind as O, Status, TABLE, cell};
use cc_sim::{
    Course, DT, Events, Hand, Input, Mode, Params, Piece, SimState, TICK_HZ, Track,
    balls, hold_in_reach, ledge_in_reach, step,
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
    // ANCHOR: cells_step3
    // Step 3.
    (M::Run, O::WarpedWall, run_up_a_warped_wall),
    (M::Jump, O::WarpedWall, jump_at_the_base_of_a_warped_wall),
    (M::Slide, O::WarpedWall, slide_into_a_warped_wall),
    (M::Brace, O::WarpedWall, brace_off_a_warped_wall),
    (M::LedgeGrab, O::WarpedWall, grab_the_lip_of_a_warped_wall),
    (M::LedgeGrab, O::Wall, grab_the_top_of_a_wall),
    (M::LedgeGrab, O::Gap, catch_the_far_edge),
    (M::Jump, O::Bars, jump_to_a_bar),
    (M::Swing, O::Bars, monkey_bars),
    (M::Release, O::Bars, lache),
    (M::Brace, O::Bars, brace_after_the_bars),
    (M::Jump, O::Rope, jump_to_a_rope),
    (M::Swing, O::Rope, swing_on_a_rope),
    (M::Release, O::Rope, release_a_rope),
    (M::Brace, O::Rope, brace_after_the_rope),
    (M::Run, O::Trampoline, run_onto_a_trampoline),
    (M::Jump, O::Trampoline, bounce_on_a_trampoline),
    (M::Brace, O::Trampoline, brace_on_a_trampoline),
    (M::Run, O::Cannonball, run_into_a_cannonball),
    (M::Jump, O::Cannonball, jump_over_a_cannonball),
    (M::Slide, O::Cannonball, slide_under_a_cannonball),
    // ANCHOR_END: cells_step3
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
    mut done: impl FnMut(&SimState) -> bool,
) -> Events {
    let mut all = Events::default();
    for _ in 0..10 * TICK_HZ {
        if done(s) {
            return all;
        }
        let held = input(s);
        step(track, s, held);
        all |= s.events;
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
    for held in [Input::NONE, Input::LEFT | Input::RIGHT] {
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

// Step 3.

// ANCHOR: helpers_step3
fn warped(x0: f32, x1: f32, top: f32) -> Piece {
    Piece::WarpedWall { x0, x1, top }
}

fn bars(x0: f32, y: f32, spacing: f32, count: u16) -> Piece {
    Piece::Bars {
        x0,
        y,
        spacing,
        count,
    }
}

fn rope(x: f32, top: f32, length: f32) -> Piece {
    Piece::Rope { x, top, length }
}

fn trampoline(x0: f32, x1: f32, top: f32) -> Piece {
    let restitution = 0.8;
    Piece::Trampoline {
        x0,
        x1,
        top,
        restitution,
    }
}

/// A cannon at x = 30 firing a ball every 2 s at 8 m/s.
fn cannon(y: f32, radius: f32) -> Piece {
    Piece::Cannon {
        x: 30.0,
        y,
        radius,
        speed: 8.0,
        every_ticks: 240,
        range: 30.0,
    }
}

fn attached(s: &SimState) -> bool {
    s.mode.is_attached()
}

/// `base`, plus E while a hold or a ledge is in reach or the body hangs: a player
/// who presses E at the first chance and keeps holding it.
fn grab_when_in_reach(t: &Track, s: &SimState, base: Input) -> Input {
    let reach = hold_in_reach(t, s).is_some() || ledge_in_reach(t, s).is_some();
    if attached(s) || reach {
        base | Input::GRAB_R
    } else {
        base
    }
}

/// Spawn under a hold, jump, and hang from it with E.
fn hang_from(t: &Track) -> SimState {
    let mut s = SimState::spawn(t);
    step(t, &mut s, Input::JUMP);
    let input = |s: &SimState| grab_when_in_reach(t, s, Input::NONE);
    run_until(t, &mut s, input, |s| attached(s) || s.mode == Mode::Running);
    assert!(matches!(s.mode, Mode::Hanging { .. }), "{s:?}");
    s
}

/// The hanging angle and angular speed.
fn swing(s: &SimState) -> (f32, f32) {
    match s.mode {
        Mode::Hanging { angle, omega, .. } => (angle, omega),
        _ => panic!("not hanging: {s:?}"),
    }
}

/// Highest feet position until the body falls again.
fn peak(t: &Track, s: &mut SimState) -> f32 {
    let mut top = s.y;
    run_until(t, s, right, |s| {
        top = top.max(s.y);
        s.mode == Mode::Airborne && s.vy < 0.0
    });
    top
}
// ANCHOR_END: helpers_step3

// ANCHOR: warped_cells
#[test]
fn run_up_a_warped_wall() {
    // Hitting the curved face at wall_run_min_speed or more runs up it:
    // rise = (wall_run_factor·vx)²/2g.
    let p = Params::EARTH;
    let lane =
        |x0: f32| track(vec![ground(0.0, 100.0, 0.0), warped(x0, x0 + 3.0, 8.0)]);
    let mut rises = Vec::new();
    // A long run-up arrives at run_speed; shorter ones arrive slower.
    for x0 in [25.0, 3.0, 1.8] {
        let t = lane(x0);
        let mut s = SimState::spawn(&t);
        let mut vx = 0.0;
        let e = run_until(
            &t,
            &mut s,
            |s| {
                vx = (s.vx + p.run_accel * DT).min(p.run_speed);
                Input::RIGHT
            },
            |s| s.events.has(Events::WALL_RUN | Events::BLOCKED),
        );
        assert!(e.has(Events::WALL_RUN), "face at {x0}: {e:?}");
        assert_eq!(s.mode, Mode::WallRun);
        let rise = peak(&t, &mut s);
        let formula = p.wall_run_rise(vx, 0.0);
        assert!(
            (rise - formula).abs() < 0.05,
            "{vx} m/s: {rise} vs {formula}"
        );
        rises.push(rise);
    }
    assert!(rises[0] > rises[1] && rises[1] > rises[2], "{rises:?}");
    // Too slow: a warped wall is just a wall.
    let t = lane(1.4);
    let mut s = SimState::spawn(&t);
    let e = run_until(&t, &mut s, right, |s| s.tick >= 120);
    assert!(e.has(Events::BLOCKED) && !e.has(Events::WALL_RUN));
}

#[test]
fn jump_at_the_base_of_a_warped_wall() {
    // A jump just before the base adds its upward speed:
    // rise = ((wall_run_factor·vx)² + vy²)/2g.
    let p = Params::EARTH;
    let t = track(vec![ground(0.0, 100.0, 0.0), warped(25.0, 28.0, 8.0)]);
    let mut s = SimState::spawn(&t);
    run_until(&t, &mut s, right, |s| s.events.has(Events::WALL_RUN));
    let run_only = peak(&t, &mut s);

    let mut s = SimState::spawn(&t);
    run_until(&t, &mut s, right, |s| s.x >= 25.0 - HALF - 0.4);
    step(&t, &mut s, RIGHT_JUMP);
    let mut before = s.clone();
    run_until(&t, &mut s, right, |s| {
        let hit = s.events.has(Events::WALL_RUN);
        if !hit {
            before = s.clone();
        }
        hit
    });
    // The speeds add like perpendicular vectors.
    let up = p.wall_run_factor * before.vx;
    let vy = before.vy - p.gravity * DT;
    assert_eq!(s.vy, (up * up + vy * vy).sqrt());
    let from = s.y;
    let with_jump = peak(&t, &mut s) - from;
    let formula = p.wall_run_rise(before.vx, vy);
    assert!(
        (with_jump - formula).abs() < 0.05,
        "{with_jump} vs {formula}"
    );
    assert!(
        with_jump + from > run_only + 0.5,
        "{with_jump} vs {run_only}"
    );
}

#[test]
fn slide_into_a_warped_wall() {
    // Behaves like a wall: the slide stops at the base.
    let t = track(vec![ground(0.0, 50.0, 0.0), warped(20.0, 23.0, 4.0)]);
    let mut s = slide_at(&t, 17.0);
    let e = run_until(&t, &mut s, right, |s| s.events.has(Events::BLOCKED));
    assert!(!e.has(Events::WALL_RUN));
    assert!(sliding(&s), "still sliding when stopped");
    assert_eq!((s.x, s.vx), (20.0 - HALF, 0.0));
}

#[test]
fn brace_off_a_warped_wall() {
    // Dropping off the back platform: same rule as ground.
    let pieces = vec![warped(0.0, 5.0, 4.0), ground(5.0, 60.0, 0.0)];
    check_brace_rule(&track_from((1.0, 4.0), pieces));
}
// ANCHOR_END: warped_cells

// ANCHOR: ledge_cells
#[test]
fn grab_the_lip_of_a_warped_wall() {
    // Catch the lip at the top of the wall run; hold to pull up. A 4.3 m wall: the
    // run alone brings the hands to about 4.0 m, a jump at the base to about 4.9 m.
    let lip = 4.3;
    let t = track(vec![ground(0.0, 100.0, 0.0), warped(25.0, 28.0, lip)]);
    for jump in [false, true] {
        let mut s = SimState::spawn(&t);
        let mut reached = false;
        let input = |s: &SimState| {
            reached |= ledge_in_reach(&t, s).is_some();
            let take_off = s.mode == Mode::Running && s.x >= 25.0 - HALF - 0.4;
            let base = if jump && take_off {
                RIGHT_JUMP
            } else {
                Input::RIGHT
            };
            grab_when_in_reach(&t, s, base)
        };
        let done = |s: &SimState| {
            s.events.has(Events::CLIMBED) || (s.mode == Mode::Running && s.x > 25.0)
        };
        let e = run_until(&t, &mut s, input, |s| done(s) || s.tick > 900);
        assert_eq!(reached, jump, "jump = {jump}");
        assert_eq!(e.has(Events::CLIMBED), jump, "jump = {jump}: {e:?}");
        if jump {
            assert_eq!((s.mode, s.y), (Mode::Running, lip));
            assert_eq!(s.x, 25.0 + HALF, "standing on the top, at its edge");
        } else {
            assert_eq!(s.y, 0.0, "back on the ground");
        }
    }
}

#[test]
fn grab_the_top_of_a_wall() {
    // Touching a wall too high to jump, catch its top within arm_reach; hold to pull
    // up. Standing, the hands reach 2.4 m; with a jump, 3.3 m.
    let wall_of = |top: f32| track(vec![ground(0.0, 50.0, 0.0), wall(10.0, 10.5, top)]);
    let against = |t: &Track| {
        let mut s = SimState::spawn(t);
        run_until(t, &mut s, right, |s| s.events.has(Events::BLOCKED));
        run_until(t, &mut s, none, |s| s.vx == 0.0 && s.mode == Mode::Running);
        s
    };

    // 2.2 m: from standing.
    let t = wall_of(2.2);
    let mut s = against(&t);
    let climbed = |s: &SimState| s.events.has(Events::CLIMBED);
    let e = run_until(&t, &mut s, |_| Input::GRAB_R, climbed);
    assert!(e.has(Events::GRABBED), "{e:?}");
    assert_eq!(s.mode, Mode::Running);
    assert_eq!((s.x, s.y), (10.0 + HALF, 2.2));

    // 3.0 m: out of reach standing; a jump brings it within reach.
    let t = wall_of(3.0);
    let mut s = against(&t);
    let e = run_until(&t, &mut s, |_| Input::GRAB_R, |s| s.tick >= 60);
    assert!(!e.has(Events::GRABBED));
    step(&t, &mut s, Input::JUMP);
    let input = |s: &SimState| grab_when_in_reach(&t, s, Input::NONE);
    let e = run_until(&t, &mut s, input, |s| s.events.has(Events::CLIMBED));
    assert!(e.has(Events::GRABBED));
    assert_eq!(s.y, 3.0);

    // Letting go while hanging drops you.
    let mut s = against(&t);
    step(&t, &mut s, Input::JUMP);
    run_until(&t, &mut s, input, attached);
    step(&t, &mut s, Input::NONE);
    assert!(s.events.has(Events::RELEASED));
    run_until(&t, &mut s, none, |s| s.events.has(Events::LANDED));
    assert_eq!(s.y, 0.0);
}

#[test]
fn catch_the_far_edge() {
    // Falling short against the far edge, catch it once a hand is within arm_reach;
    // hold to pull up. A 7 m gap is about 1 m too long for a running jump.
    let t = track(vec![ground(0.0, 30.0, 0.0), ground(37.0, 300.0, 0.0)]);
    // Without a grab: the body hits the far face and falls.
    let (s, e) = jump_at(&t, 30.0);
    assert!(
        s.mode == Mode::Fallen && e.has(Events::BLOCKED),
        "short: {e:?}"
    );
    // With E pressed once the edge is in reach: hang, pull up, run on.
    let mut s = SimState::spawn(&t);
    run_until(&t, &mut s, right, |s| s.x >= 30.0);
    step(&t, &mut s, RIGHT_JUMP);
    let input = |s: &SimState| grab_when_in_reach(&t, s, Input::RIGHT);
    let e = run_until(&t, &mut s, input, |s| {
        s.events.has(Events::CLIMBED) || s.mode.is_final()
    });
    assert!(e.has(Events::GRABBED) && e.has(Events::CLIMBED), "{e:?}");
    assert_eq!((s.mode, s.x, s.y), (Mode::Running, 37.0 + HALF, 0.0));
}
// ANCHOR_END: ledge_cells

// ANCHOR: bar_cells
#[test]
fn jump_to_a_bar() {
    // Jump to bring a hand within arm_reach of a bar, and press Q or E to hang from
    // it. Standing, the hands reach 2.4 m; at the top of a jump, about 3.3 m.
    let p = Params::EARTH;
    for (y, reaches) in [(3.0, true), (3.5, false)] {
        let t = track(vec![ground(0.0, 50.0, 0.0), bars(1.0, y, 0.8, 1)]);
        // Standing is not enough.
        let mut s = SimState::spawn(&t);
        let e = run_until(&t, &mut s, |_| Input::GRAB_R, |s| s.tick >= 30);
        assert!(!e.has(Events::GRABBED));
        let mut s = SimState::spawn(&t);
        step(&t, &mut s, Input::JUMP);
        let input = |s: &SimState| grab_when_in_reach(&t, s, Input::NONE);
        run_until(&t, &mut s, input, |s| {
            attached(s) || s.mode == Mode::Running
        });
        assert_eq!(attached(&s), reaches, "bar at {y} m");
        if reaches {
            // Straight below the bar: the feet hang overhead_reach below it.
            assert_eq!(swing(&s).0, 0.0);
            assert!((s.y - (y - p.overhead_reach())).abs() < 1e-5);
        }
    }
}

#[test]
fn monkey_bars() {
    // Monkey bars: the free hand reaches the next bar only from a swing,
    // d ≤ 2·arm_reach·sin θ.
    let p = Params::EARTH;
    let d = 0.8;
    let t = track(vec![ground(0.0, 50.0, 0.0), bars(1.0, 3.0, d, 5)]);
    let mut s = hang_from(&t);
    assert_eq!(
        hold_in_reach(&t, &s),
        None,
        "hanging still, the next bar is too far"
    );
    // Pump with D, hold on with the holding hand, and press the free hand's key
    // whenever the next bar is in its reach.
    // (`run_until` checks before stepping, so skip the grab that hang_from saw.)
    step(&t, &mut s, Input::GRAB_R);
    let mut hands = vec![Hand::Right];
    let mut checked = 0;
    let input = |s: &SimState| {
        let Mode::Hanging {
            hold, hand, angle, ..
        } = s.mode
        else {
            return Input::RIGHT;
        };
        let next = hold_in_reach(&t, s).filter(|&i| i > hold);
        let formula = 2.0 * p.arm_reach * libm::sinf(angle) - d;
        if formula.abs() > 1e-3 {
            assert_eq!(next.is_some(), formula > 0.0, "angle {angle}");
            checked += 1;
        }
        let free = hand.other();
        if next.is_some() && !s.prev_input.has(free.key()) {
            Input::RIGHT | hand.key() | free.key()
        } else {
            Input::RIGHT | hand.key()
        }
    };
    let on_last = |s: &SimState| matches!(s.mode, Mode::Hanging { hold: 4, .. });
    let log = |s: &SimState| {
        if s.events.has(Events::GRABBED)
            && let Mode::Hanging { hand, .. } = s.mode
        {
            hands.push(hand);
        }
        on_last(s)
    };
    run_until(&t, &mut s, input, log);
    assert!(checked > 100);
    use Hand::{Left as L, Right as R};
    assert_eq!(hands, [R, L, R, L, R], "hands alternate");
}

/// Pump on hold 0 with D for `ticks`, holding E.
fn pumped(t: &Track, ticks: u32) -> SimState {
    let mut s = hang_from(t);
    let hold_on = Input::RIGHT | Input::GRAB_R;
    run_until(t, &mut s, |_| hold_on, |s| s.tick >= ticks);
    s
}

/// From a swing, let go at once and fly with D held, pressing Q when a hold comes
/// within reach. Returns the state when the body hangs again or lands.
fn let_go(t: &Track, from: &SimState) -> SimState {
    let mut s = from.clone();
    step(t, &mut s, Input::RIGHT);
    assert!(s.events.has(Events::RELEASED));
    let input = |s: &SimState| {
        let reach = hold_in_reach(t, s).is_some();
        if attached(s) || reach {
            Input::RIGHT | Input::GRAB_L
        } else {
            Input::RIGHT
        }
    };
    let done = |s: &SimState| attached(s) || s.mode.is_grounded() || s.mode.is_final();
    run_until(t, &mut s, input, done);
    s
}

#[test]
fn lache() {
    // Lache: fly on with the swing's tangential velocity and grab the next bar within
    // reach. Two bars 2.2 m apart, out of reach of each other's swing.
    let t = track(vec![ground(-20.0, 50.0, 0.0), bars(1.0, 3.0, 2.2, 2)]);
    let mut s = pumped(&t, 900);
    let hold_on = Input::RIGHT | Input::GRAB_R;
    let mut forward = 0;
    let mut backward = 0;
    for _ in 0..360 {
        // Releasing flies on with the swing's velocity, as computed by the same tick
        // holding on.
        let mut held = s.clone();
        step(&t, &mut held, hold_on);
        let mut flying = s.clone();
        step(&t, &mut flying, Input::RIGHT);
        assert_eq!((flying.vx, flying.vy), (held.vx, held.vy));
        assert_eq!(flying.mode, Mode::Airborne);

        let end = let_go(&t, &s);
        let caught = matches!(end.mode, Mode::Hanging { hold: 1, .. });
        if caught {
            // (Near the turnaround the speed is about zero either way.)
            assert!(
                flying.vx > -0.1,
                "caught after letting go on a backswing: {flying:?} {end:?}"
            );
            forward += 1;
        } else if flying.vx < -0.1 {
            backward += 1;
        }
        step(&t, &mut s, hold_on);
    }
    assert!(forward > 0, "no release reaches the second bar");
    assert!(backward > 0);
}

/// Let go of a hold over low ground and land, bracing in the air if asked.
fn drop_from(t: &Track, hanging: &SimState, brace: bool) -> (SimState, Events) {
    let mut s = hanging.clone();
    step(t, &mut s, Input::NONE);
    assert!(s.events.has(Events::RELEASED));
    let input = |_: &SimState| if brace { Input::DOWN } else { Input::NONE };
    let e = run_until(t, &mut s, input, |s| s.events.has(Events::LANDED));
    (s, e)
}

/// Dropping from a hold: landing faster than hard_landing_speed without a brace is a
/// stumble.
fn check_drop_rule(t: &Track, hanging: &SimState) {
    let (s, e) = drop_from(t, hanging, false);
    assert!(e.has(Events::HARD_LANDING), "{e:?}");
    assert!(matches!(s.mode, Mode::Stumbling { .. }));
    let (s, e) = drop_from(t, hanging, true);
    assert!(
        e.has(Events::BRACED) && !e.has(Events::HARD_LANDING),
        "{e:?}"
    );
    assert_eq!(s.mode, Mode::Running);
}

#[test]
fn brace_after_the_bars() {
    // Dropping from the bars: same rule as ground. A bar 3 m above a ledge, over
    // ground 3 m lower: the feet hang 0.6 m above the ledge's height, 3.6 m above
    // the ground.
    let t = track(vec![
        ground(0.0, 1.3, 0.0),
        ground(1.3, 60.0, -3.0),
        bars(1.0, 3.0, 0.8, 1),
    ]);
    let mut s = hang_from(&t);
    // Swing forward, out over the low ground.
    run_until(
        &t,
        &mut s,
        |_| Input::RIGHT | Input::GRAB_R,
        |s| s.x - HALF > 1.3,
    );
    check_drop_rule(&t, &s);
}
// ANCHOR_END: bar_cells

// ANCHOR: rope_cells
#[test]
fn jump_to_a_rope() {
    // Jump to bring a hand within arm_reach of the rope; the run's speed starts the
    // swing.
    let p = Params::EARTH;
    let t = track(vec![ground(0.0, 50.0, 0.0), rope(12.0, 7.0, 4.5)]);
    let mut s = SimState::spawn(&t);
    run_until(&t, &mut s, right, |s| s.x >= 10.0);
    step(&t, &mut s, RIGHT_JUMP);
    let mut before = s.clone();
    let input = |s: &SimState| grab_when_in_reach(&t, s, Input::RIGHT);
    run_until(&t, &mut s, input, |s| {
        if !attached(s) {
            before = s.clone();
        }
        attached(s)
    });
    let Mode::Hanging {
        grip, angle, omega, ..
    } = s.mode
    else {
        panic!("{s:?}")
    };
    assert!(
        grip > 0.0 && grip < 4.5,
        "holding the rope below its anchor: {grip}"
    );
    assert!(omega > 0.0, "swinging forward");
    // The part of the velocity along the swing is kept. (`before` is the state before
    // the grab's tick; that tick's air control and gravity change it a little.)
    let len = grip + p.swing_length;
    let along = before.vx * libm::cosf(angle) + before.vy * libm::sinf(angle);
    assert!(
        (omega * len - along).abs() < 0.15,
        "{} vs {along}",
        omega * len
    );
}

#[test]
fn swing_on_a_rope() {
    // Pendulum θ'' = −(g/L)·sin θ; letting go drops you.
    let p = Params::EARTH;
    let t = track_from(
        (12.0, 0.0),
        vec![ground(0.0, 50.0, 0.0), rope(12.0, 7.0, 4.5)],
    );
    let mut s = hang_from(&t);
    // Build a swing, then hold on without pumping and time it.
    let pump = Input::RIGHT | Input::GRAB_R;
    run_until(&t, &mut s, |_| pump, |s| s.tick >= 1000);
    let Mode::Hanging { grip, .. } = s.mode else {
        panic!()
    };
    let len = grip + p.swing_length;
    let mut crossings = Vec::new();
    let mut amplitude = 0.0f32;
    let mut prev = swing(&s).0;
    run_until(
        &t,
        &mut s,
        |_| Input::GRAB_R,
        |s| {
            let (angle, _) = swing(s);
            amplitude = amplitude.max(angle.abs());
            if prev < 0.0 && angle >= 0.0 {
                crossings.push(s.tick);
            }
            prev = angle;
            crossings.len() == 2
        },
    );
    let period = (crossings[1] - crossings[0]) as f32 / TICK_HZ as f32;
    let small = 2.0 * std::f32::consts::PI * (len / p.gravity).sqrt();
    // The period of a pendulum grows with the amplitude: T ≈ T₀·(1 + θ₀²/16).
    let expected = small * (1.0 + amplitude * amplitude / 16.0);
    assert!(amplitude > 0.3, "{amplitude}");
    assert!(
        (period - expected).abs() / expected < 0.02,
        "{period} s vs {expected} s"
    );
    // Letting go drops you.
    step(&t, &mut s, Input::NONE);
    assert!(s.events.has(Events::RELEASED));
    assert_eq!(s.mode, Mode::Airborne);
}

#[test]
fn release_a_rope() {
    // Fly off with the rope's tangential velocity.
    let t = track_from(
        (12.0, 0.0),
        vec![ground(0.0, 80.0, 0.0), rope(12.0, 7.0, 4.5)],
    );
    let mut s = hang_from(&t);
    let pump = Input::RIGHT | Input::GRAB_R;
    run_until(&t, &mut s, |_| pump, |s| s.tick >= 1000);
    let mut longest_forward = 0.0f32;
    let mut longest_backward = 0.0f32;
    for _ in 0..600 {
        let (angle, omega) = swing(&s);
        let mut held = s.clone();
        step(&t, &mut held, pump);
        let mut flying = s.clone();
        step(&t, &mut flying, Input::RIGHT);
        assert_eq!((flying.vx, flying.vy), (held.vx, held.vy));
        let x0 = flying.x;
        run_until(&t, &mut flying, none, |s| s.mode.is_grounded());
        let flight = flying.x - x0;
        if omega > 0.0 && angle > 0.0 {
            longest_forward = longest_forward.max(flight);
        } else if omega < 0.0 && angle < 0.0 {
            longest_backward = longest_backward.min(flight);
        }
        step(&t, &mut s, pump);
    }
    // Let go on the way up, forward or back, and you fly that way.
    assert!(longest_forward > 2.0, "{longest_forward}");
    assert!(longest_backward < -1.0, "{longest_backward}");
}

#[test]
fn brace_after_the_rope() {
    // Dropping from the rope: same rule as ground. The rope hangs over ground 3 m
    // below the take-off.
    let t = track(vec![
        ground(0.0, 11.0, 0.0),
        ground(11.0, 60.0, -3.0),
        rope(12.0, 7.0, 4.5),
    ]);
    let mut s = SimState::spawn(&t);
    run_until(&t, &mut s, right, |s| s.x >= 10.0);
    step(&t, &mut s, RIGHT_JUMP);
    let input = |s: &SimState| grab_when_in_reach(&t, s, Input::RIGHT);
    run_until(&t, &mut s, input, attached);
    run_until(&t, &mut s, |_| Input::GRAB_R, |s| s.x - HALF > 11.5);
    check_drop_rule(&t, &s);
}
// ANCHOR_END: rope_cells

// ANCHOR: trampoline_cells
#[test]
fn run_onto_a_trampoline() {
    // The bed is not ground: running onto it starts a low bounce at bounce_min_speed.
    let p = Params::EARTH;
    let t = track(vec![
        ground(0.0, 10.0, 0.0),
        trampoline(10.0, 14.0, 0.0),
        ground(14.0, 60.0, 0.0),
    ]);
    let mut s = SimState::spawn(&t);
    run_until(&t, &mut s, right, |s| s.events.has(Events::BOUNCED));
    assert_eq!((s.mode, s.vy), (Mode::Airborne, p.bounce_min_speed));
    assert!((10.0..=14.0).contains(&s.x));
    // DOWN can't start a slide on the bed: it braces instead.
    let mut s = SimState::spawn(&t);
    run_until(&t, &mut s, right, |s| s.x >= 9.0);
    let e = run_until(&t, &mut s, |_| RIGHT_DOWN, |s| s.x >= 13.0);
    assert!(e.has(Events::SLID), "the slide starts on the ground");
    let mut s = SimState::spawn(&t);
    let input = |s: &SimState| {
        if s.x >= 10.5 {
            RIGHT_DOWN
        } else {
            Input::RIGHT
        }
    };
    let e = run_until(&t, &mut s, input, |s| s.x >= 13.0);
    assert!(!e.has(Events::SLID), "{e:?}");
}

/// Step off a platform 2 m above a trampoline bed and fall onto it. Returns the
/// state just before the tick that touches the bed.
fn above_the_bed(t: &Track) -> SimState {
    let mut s = SimState::spawn(t);
    run_until(t, &mut s, right, |s| s.mode == Mode::Airborne);
    let mut probe = s.clone();
    let mut before = s.clone();
    run_until(t, &mut probe, none, |s| {
        let touched = s.events.has(Events::BOUNCED | Events::LANDED);
        if !touched {
            before = s.clone();
        }
        touched
    });
    before
}

fn bed_course() -> Track {
    track_from(
        (1.0, 2.0),
        vec![
            ground(0.0, 3.0, 2.0),
            trampoline(3.0, 12.0, 0.0),
            ground(12.0, 60.0, 0.0),
        ],
    )
}

#[test]
fn bounce_on_a_trampoline() {
    // The bed returns restitution × impact speed; a jump pressed on contact adds
    // jump_speed (at most bounce_max_speed).
    let p = Params::EARTH;
    let t = bed_course();
    let before = above_the_bed(&t);
    let impact = -(before.vy - p.gravity * DT);
    for (input, extra) in [(Input::NONE, 0.0), (Input::JUMP, p.jump_speed)] {
        let mut s = before.clone();
        step(&t, &mut s, input);
        assert!(s.events.has(Events::BOUNCED), "{:?}", s.events);
        assert_eq!(s.events.has(Events::JUMPED), extra > 0.0);
        let expected = (0.8 * impact).max(p.bounce_min_speed) + extra;
        assert_eq!(s.vy, expected.min(p.bounce_max_speed));
    }
    // A jump on every contact pumps the bounce up to the cap.
    let mut s = before.clone();
    let mut fastest = 0.0f32;
    let tap = |s: &SimState| {
        let falling = s.vy < 0.0 && s.y < 0.3;
        if falling && !s.prev_input.has(Input::JUMP) {
            Input::JUMP
        } else {
            Input::NONE
        }
    };
    run_until(&t, &mut s, tap, |s| {
        fastest = fastest.max(s.vy);
        s.tick > 1000
    });
    assert_eq!(fastest, p.bounce_max_speed);
}

#[test]
fn brace_on_a_trampoline() {
    // Holding DOWN on contact absorbs the bounce: you stand on the bed.
    let t = bed_course();
    let mut s = above_the_bed(&t);
    step(&t, &mut s, Input::DOWN);
    assert!(s.events.has(Events::LANDED | Events::BRACED));
    assert!(!s.events.has(Events::HARD_LANDING), "the bed is soft");
    assert_eq!((s.mode, s.vy, s.y), (Mode::Running, 0.0, 0.0));
    let e = run_until(&t, &mut s, |_| Input::DOWN, |s| s.tick >= 300);
    assert!(!e.has(Events::BOUNCED));
    assert_eq!(s.y, 0.0);
    // Let go of DOWN and the bed bounces you again.
    step(&t, &mut s, Input::NONE);
    assert!(s.events.has(Events::BOUNCED));
}
// ANCHOR_END: trampoline_cells

// ANCHOR: cannon_cells
/// Every ball hit while following `input` until ball 0 is gone.
fn hits(t: &Track, spawn: SimState, input: impl FnMut(&SimState) -> Input) -> u32 {
    let c = &t.cannons[0];
    let gone = c.fire_tick(0) + c.lifetime_ticks;
    let mut s = spawn;
    let mut count = 0;
    let mut input = input;
    run_until(
        t,
        &mut s,
        |s| input(s),
        |s| {
            count += u32::from(s.events.has(Events::HIT));
            s.tick >= gone
        },
    );
    count
}

/// Distance from the body's front to the nearest ball's front, m.
fn ball_gap(t: &Track, s: &SimState) -> f32 {
    balls(t, s.tick)
        .map(|b| b.x - b.radius - (s.x + HALF))
        .filter(|&gap| gap > -1.0)
        .fold(f32::INFINITY, f32::min)
}

#[test]
fn run_into_a_cannonball() {
    // A ball that hits the body knocks it back at knockback_speed into a stumble;
    // each ball hits once.
    let p = Params::EARTH;
    let t = track_from((3.0, 0.0), vec![ground(0.0, 60.0, 0.0), cannon(0.3, 0.25)]);
    let mut s = SimState::spawn(&t);
    run_until(&t, &mut s, none, |s| s.events.has(Events::HIT));
    assert!(matches!(s.mode, Mode::Stumbling { .. }));
    assert_eq!(s.vx, -p.knockback_speed);
    assert_eq!(hits(&t, SimState::spawn(&t), none), 1);
}

#[test]
fn jump_over_a_cannonball() {
    // Jump over a ball fired low enough that its top is below the apex.
    let apex = Params::EARTH.jump_apex();
    for (y, radius, clears) in [(0.3, 0.25, true), (1.2, 0.25, false)] {
        assert_eq!(y + radius < apex, clears);
        let t = track_from((3.0, 0.0), vec![ground(0.0, 60.0, 0.0), cannon(y, radius)]);
        let jump = |s: &SimState| {
            if ball_gap(&t, s) < 2.0 {
                Input::JUMP
            } else {
                Input::NONE
            }
        };
        let got = hits(&t, SimState::spawn(&t), jump);
        assert_eq!(got == 0, clears, "ball at {y} m: {got} hits");
    }
}

#[test]
fn slide_under_a_cannonball() {
    // Slide under a ball fired above slide_height.
    let p = Params::EARTH;
    for (y, radius, clears) in [(1.25, 0.2, true), (0.3, 0.25, false)] {
        assert_eq!(y - radius > p.slide_height, clears);
        let t = track(vec![ground(0.0, 60.0, 0.0), cannon(y, radius)]);
        // Wait for the ball, run toward it, slide when it is close.
        let input = |s: &SimState| {
            let gap = ball_gap(&t, s);
            if gap > 12.0 {
                Input::NONE
            } else if gap < 4.0 {
                RIGHT_DOWN
            } else {
                Input::RIGHT
            }
        };
        let got = hits(&t, SimState::spawn(&t), input);
        assert_eq!(got == 0, clears, "ball at {y} m: {got} hits");
    }
    // Standing, the high ball hits.
    let t = track(vec![ground(0.0, 60.0, 0.0), cannon(1.25, 0.2)]);
    assert_eq!(hits(&t, SimState::spawn(&t), none), 1);
}
// ANCHOR_END: cannon_cells
