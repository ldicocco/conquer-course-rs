//! The rig against the referee: the file is current and valid, the skeleton has the
//! referee's reach, the poses fit the referee's boxes, and the hands go where the
//! referee says.

use cc_rig::body::{Surface, parts};
use cc_rig::clips::Placed;
use cc_rig::drive::{STRIDE, drive};
use cc_rig::{Bone, Clip, Pose, Skeleton, build};
use cc_sim::{Course, Hand, Mode, Params, Piece, SimState, Track};
use glam::{Vec2, Vec3};

const EARTH: Params = Params::EARTH;

// ANCHOR: asset_current
/// The committed character is what the builder writes now, byte for byte, like a
/// golden file. After a deliberate change: `cargo run -p cc-cli -- rig --write`.
#[test]
fn the_committed_asset_is_current() {
    let committed = include_bytes!("../../../assets/characters/runner.glb");
    let built = build(&EARTH);
    assert!(
        committed.as_slice() == built.as_slice(),
        "assets/characters/runner.glb is out of date ({} bytes, the builder writes \
         {}): run `cargo run -p cc-cli -- rig --write` if the change is deliberate",
        committed.len(),
        built.len()
    );
}
// ANCHOR_END: asset_current

#[test]
fn the_file_is_valid_gltf_with_the_skeleton_and_the_clips() {
    let bytes = build(&EARTH);
    let gltf = gltf::Gltf::from_slice(&bytes).expect("a valid glb");
    let skin = gltf.skins().next().expect("one skin");
    let joints: Vec<_> = skin.joints().map(|n| n.name().unwrap_or("")).collect();
    let names: Vec<_> = Bone::ALL.iter().map(|b| b.name()).collect();
    assert_eq!(joints, names);
    let clips: Vec<_> = gltf.animations().map(|a| a.name().unwrap_or("")).collect();
    let wanted: Vec<_> = Clip::ALL.iter().map(|c| c.name()).collect();
    assert_eq!(clips, wanted);
    assert_eq!(gltf.materials().count(), 4);
    let mesh = gltf.meshes().next().expect("one mesh");
    assert_eq!(mesh.primitives().count(), 4);
    // Every animation ends at DURATION, so a phase is a time.
    for animation in gltf.animations() {
        for channel in animation.channels() {
            let input = channel.sampler().input();
            let max = input.max().and_then(|m| m.as_array().cloned());
            assert_eq!(max.and_then(|m| m[0].as_f64()), Some(1.0));
        }
    }
}

// ANCHOR: file_reach
/// Read back from the file: the shoulders are at shoulder_height, and each grip is
/// arm_reach from its shoulder. A hand drawn on a bar is where the referee holds it.
#[test]
fn the_file_has_the_referees_reach() {
    let bytes = build(&EARTH);
    let gltf = gltf::Gltf::from_slice(&bytes).expect("a valid glb");
    let node = |name: &str| {
        gltf.nodes()
            .find(|n| n.name() == Some(name))
            .unwrap_or_else(|| panic!("no node {name}"))
    };
    // A joint's place at rest: the sum of the translations down from the root.
    let at = |bone: Bone| {
        let mut sum = Vec3::ZERO;
        let mut next = Some(bone);
        while let Some(b) = next {
            let (t, _, _) = node(b.name()).transform().decomposed();
            sum += Vec3::from(t);
            next = b.parent();
        }
        sum
    };
    for (shoulder, grip) in [
        (Bone::UpperArmL, Bone::GripL),
        (Bone::UpperArmR, Bone::GripR),
    ] {
        assert!((at(shoulder).y - EARTH.shoulder_height).abs() < 1e-5);
        let reach = (at(grip) - at(shoulder)).length();
        assert!((reach - EARTH.arm_reach).abs() < 1e-5, "reach {reach}");
    }
}
// ANCHOR_END: file_reach

/// Every vertex of the body in `pose`, in model space (feet at the origin).
fn points(pose: &Pose) -> Vec<Vec3> {
    let skeleton = Skeleton::new(&EARTH);
    let placed = pose.place(&skeleton);
    parts(&skeleton)
        .into_iter()
        .flat_map(|part| {
            let Placed { at, turn } = placed[part.bone.index()];
            let joint = skeleton.joint(part.bone);
            Surface::of(part.shape)
                .positions
                .into_iter()
                .map(move |v| at + turn * (v - joint))
        })
        .collect()
}

fn lowest(pose: &Pose) -> f32 {
    points(pose)
        .iter()
        .map(|v| v.y)
        .fold(f32::INFINITY, f32::min)
}

fn highest(pose: &Pose) -> f32 {
    points(pose)
        .iter()
        .map(|v| v.y)
        .fold(f32::NEG_INFINITY, f32::max)
}

/// Phases to check a clip at: every key and halfway between keys.
fn phases(clip: Clip) -> Vec<f32> {
    let keys: Vec<f32> = clip.keys().iter().map(|k| k.at).collect();
    let halves = keys.windows(2).map(|w| (w[0] + w[1]) * 0.5);
    keys.iter().copied().chain(halves).collect()
}

// ANCHOR: fits
#[test]
fn standing_fits_the_body_and_stands_on_the_ground() {
    let rest = Pose::REST;
    assert!(
        highest(&rest) <= EARTH.body_height + 1e-4,
        "{}",
        highest(&rest)
    );
    assert!(lowest(&rest).abs() < 1e-4, "{}", lowest(&rest));
    for phase in phases(Clip::Idle) {
        let pose = Clip::Idle.sample(phase);
        assert!(highest(&pose) <= EARTH.body_height + 1e-3);
        assert!(
            lowest(&pose).abs() < 0.02,
            "idle {phase}: {}",
            lowest(&pose)
        );
    }
}

#[test]
fn running_stays_on_the_ground() {
    // Never more than 3 cm into the ground, and never more than 12 cm above it (the
    // flight between two steps).
    for phase in phases(Clip::Run) {
        let low = lowest(&Clip::Run.sample(phase));
        assert!((-0.03..=0.12).contains(&low), "run {phase}: lowest {low}");
    }
}

#[test]
fn sliding_fits_under_a_beam() {
    // Once down (15% into the slide), the whole body is below slide_height, the
    // height of the referee's sliding box, and not below the ground.
    for phase in phases(Clip::Slide).into_iter().filter(|&t| t >= 0.15) {
        let pose = Clip::Slide.sample(phase);
        let (low, high) = (lowest(&pose), highest(&pose));
        assert!(high <= EARTH.slide_height, "slide {phase}: top at {high}");
        assert!(low >= -0.03, "slide {phase}: bottom at {low}");
    }
}
// ANCHOR_END: fits

#[test]
fn hanging_grips_are_at_overhead_reach() {
    // The Hang clip's arms put the grips where the referee hangs the body from:
    // overhead_reach above the feet, so IK has almost nothing to correct.
    let skeleton = Skeleton::new(&EARTH);
    for phase in phases(Clip::Hang) {
        let placed = Clip::Hang.sample(phase).place(&skeleton);
        for grip in [Bone::GripL, Bone::GripR] {
            let at = placed[grip.index()].at;
            let off = Vec2::new(at.x, at.y - EARTH.overhead_reach()).length();
            assert!(off < 0.08, "hang {phase} {grip:?}: {at}");
        }
    }
}

fn track(pieces: Vec<Piece>) -> Track {
    Track::new(&Course {
        name: "rig".to_string(),
        seed: 0,
        spawn: (1.0, 0.0),
        finish_x: 60.0,
        kill_y: -6.0,
        params: EARTH,
        pieces,
    })
}

// ANCHOR: drive_tests
#[test]
fn the_run_cycle_follows_the_distance_run() {
    let t = track(vec![Piece::Ground {
        x0: 0.0,
        x1: 60.0,
        top: 0.0,
    }]);
    let mut s = SimState::spawn(&t);
    let standing = drive(&t, &s);
    assert_eq!(standing.layers[1].clip, Clip::Idle);
    assert_eq!(standing.layers[1].weight, 1.0);
    s.vx = EARTH.run_speed;
    let a = drive(&t, &s).layers[0];
    s.x += STRIDE * 0.25;
    let b = drive(&t, &s).layers[0];
    assert_eq!((a.clip, a.weight), (Clip::Run, 1.0));
    assert!((b.phase - a.phase - 0.25).abs() < 1e-5);
}

#[test]
fn a_hanging_hand_is_on_the_bar_and_the_body_tilts() {
    let t = track(vec![
        Piece::Ground {
            x0: 0.0,
            x1: 3.0,
            top: 0.0,
        },
        Piece::Bars {
            x0: 5.0,
            y: 3.0,
            spacing: 2.5,
            count: 2,
        },
    ]);
    let mut s = SimState::spawn(&t);
    s.mode = Mode::Hanging {
        hold: 0,
        hand: Hand::Right,
        grip: 0.0,
        angle: 0.3,
        omega: 0.0,
    };
    let d = drive(&t, &s);
    assert_eq!(d.layers[0].clip, Clip::Hang);
    assert_eq!(d.tilt, 0.3);
    assert_eq!(d.hands[Hand::Right.index()], Some(Vec2::new(5.0, 3.0)));
    // The next bar is 2.5 m away: out of reach, so the free hand is the clip's.
    assert_eq!(d.hands[Hand::Left.index()], None);
}

// ANCHOR: reach_test
#[test]
fn free_hands_reach_only_what_the_referee_can_grab() {
    let t = track(vec![
        Piece::Ground {
            x0: 0.0,
            x1: 20.0,
            top: 0.0,
        },
        Piece::Bars {
            x0: 5.0,
            y: 3.0,
            spacing: 1.0,
            count: 1,
        },
    ]);
    let mut s = SimState::spawn(&t);
    s.mode = Mode::Airborne;
    // Shoulder at 1.0 + 1.4 = 2.4 m, the bar 0.6 m above it: in reach.
    (s.x, s.y) = (5.0, 1.0);
    assert_eq!(drive(&t, &s).hands, [Some(Vec2::new(5.0, 3.0)); 2]);
    // 0.5 m lower, the bar is 1.1 m away: the referee would not grab, and the arms
    // do not reach.
    s.y = 0.5;
    assert_eq!(drive(&t, &s).hands, [None; 2]);
}
// ANCHOR_END: reach_test

#[test]
fn a_pull_up_holds_the_ledge_and_climbs_by_height() {
    let t = track(vec![Piece::Ground {
        x0: 0.0,
        x1: 20.0,
        top: 0.0,
    }]);
    let mut s = SimState::spawn(&t);
    let top = 2.0;
    s.mode = Mode::Ledge {
        hand: Hand::Left,
        x: 5.0,
        top,
        face: 1,
    };
    s.y = top - EARTH.overhead_reach();
    let low = drive(&t, &s);
    assert_eq!(low.hands, [Some(Vec2::new(5.0, top)); 2]);
    assert_eq!(low.layers[0].phase, 0.0);
    s.y = top;
    assert_eq!(drive(&t, &s).layers[0].phase, 0.75);
}
// ANCHOR_END: drive_tests

// ANCHOR: golden_hands
/// Where `hand`'s grip ends up for state `s`: the clip's pose placed at the feet,
/// turned like the game turns the body, then bent by IK toward the drive's target.
/// Returns (grip, target), or `None` if the hand has no target.
fn reached(track: &Track, s: &SimState, hand: Hand) -> Option<(Vec3, Vec3)> {
    use cc_rig::{Arm, Chain, two_bone};
    use glam::Quat;
    let skeleton = Skeleton::new(&track.params);
    let d = drive(track, s);
    let at = d.hands[hand.index()]?;
    let main = d.layers[0];
    let placed = main.clip.sample(main.phase).place(&skeleton);
    let facing = if s.facing < 0 {
        std::f32::consts::PI
    } else {
        0.0
    };
    let body = Quat::from_rotation_z(d.tilt) * Quat::from_rotation_y(facing);
    let feet = Vec3::new(s.x, s.y, 0.0);
    let world = |b: Bone| feet + body * placed[b.index()].at;
    let arm = Arm::of(hand);
    let chain = Chain {
        root: world(arm.upper),
        mid: world(arm.fore),
        end: world(arm.grip),
    };
    let target = Vec3::new(at.x, at.y, chain.root.z);
    let back = body * placed[Bone::Chest.index()].turn * Vec3::NEG_X;
    Some((two_bone(chain, target, chain.mid + back * 0.3).end, target))
}

/// Replay a golden run and call `check` on every tick's state.
fn golden(name: &str, mut check: impl FnMut(&Track, &SimState)) {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let course =
        std::fs::read_to_string(format!("{root}/assets/courses/{name}.course.ron"))
            .expect("course");
    let course = Course::parse_with(&course, ron::from_str).expect("valid course");
    let track = Track::new(&course);
    let text = std::fs::read_to_string(format!(
        "{root}/crates/cc-sim/tests/golden/{name}.golden.ron"
    ))
    .expect("golden file");
    let golden: cc_sim::Golden = ron::from_str(&text).expect("golden");
    let mut s = SimState::spawn(&track);
    for tick in 0..golden.expected.ticks {
        cc_sim::step(&track, &mut s, golden.tape.input_at(tick));
        check(&track, &s);
    }
}

/// On every tick of the golden runs on bars and rope, every hand with a target
/// reaches it: the referee never asks the drawn arm for more than it has.
#[test]
fn hands_meet_every_hold_of_the_golden_runs() {
    for name in ["bars", "rope"] {
        let mut hanging = 0;
        golden(name, |track, s| {
            if !matches!(s.mode, Mode::Hanging { .. }) {
                return;
            }
            hanging += 1;
            for hand in Hand::BOTH {
                if let Some((grip, target)) = reached(track, s, hand) {
                    let miss = (grip - target).length();
                    assert!(
                        miss < 1e-3,
                        "{name} tick {}: {hand:?} {miss} m off",
                        s.tick
                    );
                }
            }
        });
        assert!(hanging > 100, "{name}: only {hanging} ticks hanging");
    }
}

/// On a ledge the hands reach the corner at the grab; as the body rises above it,
/// the corner leaves the arms' reach and the IK lets go (it never stretches).
#[test]
fn hands_take_the_ledge_at_every_grab_of_the_golden_run() {
    let mut grabs = 0;
    golden("warped", |track, s| {
        if s.events.has(cc_sim::Events::GRABBED) && matches!(s.mode, Mode::Ledge { .. })
        {
            grabs += 1;
            for hand in Hand::BOTH {
                let (grip, target) = reached(track, s, hand).expect("a target");
                assert!((grip - target).length() < 1e-3, "tick {}", s.tick);
            }
        }
    });
    assert_eq!(grabs, 2);
}
// ANCHOR_END: golden_hands
