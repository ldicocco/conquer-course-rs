//! The clips: poses keyframed by hand, each a function of a phase from 0 to 1.
//!
//! A clip never plays by itself. The game sets its phase from the simulator's state
//! (see [`crate::drive`]): the run cycle from the distance run, a jump from the
//! vertical speed, a slide from its ticks left. Angles are in degrees, written as
//! you would describe the pose from the side.

use glam::{Quat, Vec3};

use crate::skeleton::{Bone, Skeleton};

// ANCHOR: clip
/// One clip per kind of motion the referee has. The order is the order of the
/// animations in the glTF file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Clip {
    /// Standing: breathing, by the simulator's tick.
    Idle,
    /// The running cycle, by the distance run.
    Run,
    /// In the air: take-off, tuck, reach for the landing, by the vertical speed.
    Air,
    /// Knees bent for a hard landing (DOWN held in the air).
    Brace,
    /// Down onto the back and under, by the slide's ticks.
    Slide,
    /// Pitched forward, arms out, by the stumble's ticks.
    Stumble,
    /// Stepping up a warped wall, by the height climbed.
    WallRun,
    /// Hanging from a bar or a rope, legs by the swing's angular speed.
    Hang,
    /// Pulling up onto a ledge, by how far the feet have risen.
    Climb,
    Finish,
    Fall,
}

impl Clip {
    pub const COUNT: usize = 11;

    pub const ALL: [Clip; Clip::COUNT] = [
        Clip::Idle,
        Clip::Run,
        Clip::Air,
        Clip::Brace,
        Clip::Slide,
        Clip::Stumble,
        Clip::WallRun,
        Clip::Hang,
        Clip::Climb,
        Clip::Finish,
        Clip::Fall,
    ];

    /// Position in [`Clip::ALL`], and the animation's index in the glTF file.
    pub const fn index(self) -> usize {
        self as usize
    }

    pub const fn name(self) -> &'static str {
        match self {
            Clip::Idle => "Idle",
            Clip::Run => "Run",
            Clip::Air => "Air",
            Clip::Brace => "Brace",
            Clip::Slide => "Slide",
            Clip::Stumble => "Stumble",
            Clip::WallRun => "WallRun",
            Clip::Hang => "Hang",
            Clip::Climb => "Climb",
            Clip::Finish => "Finish",
            Clip::Fall => "Fall",
        }
    }
}

// `ALL` lists the clips in declaration order: `index` is a position in it.
const _: () = {
    let mut i = 0;
    while i < Clip::COUNT {
        assert!(Clip::ALL[i].index() == i);
        i += 1;
    }
};
// ANCHOR_END: clip

// ANCHOR: key
/// One keyframe: where in the clip it is, how far the hips move from their rest
/// position, and which joints turn.
#[derive(Clone, Debug, PartialEq)]
pub struct Key {
    /// Phase, 0 to 1.
    pub at: f32,
    /// Hips forward and up from rest, m.
    pub hips: (f32, f32),
    /// Joints turned from rest: degrees about x, y and z, applied in that order.
    /// About z, positive swings a hanging limb forward, bends an elbow, tilts the
    /// spine or the head back and lifts the toes; a knee bends with a negative
    /// angle. About x, positive moves the left arm out to the side.
    pub turns: Vec<(Bone, [f32; 3])>,
}

fn key(at: f32) -> Key {
    Key {
        at,
        hips: (0.0, 0.0),
        turns: Vec::new(),
    }
}

impl Key {
    fn hips(mut self, forward: f32, up: f32) -> Key {
        self.hips = (forward, up);
        self
    }

    /// Swing `bone` by `deg` about z, in the lane's plane: what a side view shows.
    fn z(mut self, bone: Bone, deg: f32) -> Key {
        self.turns.push((bone, [0.0, 0.0, deg]));
        self
    }

    /// Raise an arm `out` degrees to the side, then swing it `deg` about z. `out` is
    /// for the left arm; the right arm takes it mirrored.
    fn arm(mut self, bone: Bone, out: f32, deg: f32) -> Key {
        let out = if bone == Bone::UpperArmR { -out } else { out };
        self.turns.push((bone, [out, 0.0, deg]));
        self
    }

    /// The same pose with left and right swapped, at `at`: the second half of a
    /// cycle.
    fn mirrored(&self, at: f32) -> Key {
        let turns = self
            .turns
            .iter()
            .map(|&(bone, [x, y, z])| (bone.mirror(), [-x, -y, z]))
            .collect();
        Key {
            at,
            hips: self.hips,
            turns,
        }
    }

    /// The same pose at `at`.
    fn at(&self, at: f32) -> Key {
        Key { at, ..self.clone() }
    }

    /// The local rotation of `bone` in this key (identity if it is not turned).
    pub fn rotation(&self, bone: Bone) -> Quat {
        self.turns
            .iter()
            .find(|(b, _)| *b == bone)
            .map_or(Quat::IDENTITY, |&(_, deg)| euler(deg))
    }
}
// ANCHOR_END: key

// ANCHOR: euler
/// Degrees about x, then y, then z, as a quaternion. Built with `libm`, not with
/// glam's `from_rotation_*` (which use std's `sin` and `cos`): the glTF file is
/// compared byte for byte, so every float in it must be the same on every machine.
pub fn euler([x, y, z]: [f32; 3]) -> Quat {
    let about = |axis: Vec3, deg: f32| {
        let half = deg.to_radians() * 0.5;
        let s = libm::sinf(half);
        Quat::from_xyzw(axis.x * s, axis.y * s, axis.z * s, libm::cosf(half))
    };
    about(Vec3::Z, z) * about(Vec3::Y, y) * about(Vec3::X, x)
}
// ANCHOR_END: euler

/// A pose held for the whole clip.
fn hold(pose: Key) -> Vec<Key> {
    let end = pose.at(1.0);
    vec![pose, end]
}

/// A cycle from its first half: the second half mirrors it, and the end is the
/// start again.
fn cycle(half: Vec<Key>) -> Vec<Key> {
    let second: Vec<Key> = half.iter().map(|k| k.mirrored(k.at + 0.5)).collect();
    let end = half[0].at(1.0);
    half.into_iter().chain(second).chain([end]).collect()
}

use Bone::*;

impl Clip {
    // ANCHOR: keys
    /// The clip's keyframes, from phase 0 to phase 1.
    pub fn keys(self) -> Vec<Key> {
        match self {
            Clip::Idle => {
                let rest = key(0.0)
                    .arm(UpperArmL, 8.0, 3.0)
                    .arm(UpperArmR, 8.0, 3.0)
                    .z(ForearmL, 12.0)
                    .z(ForearmR, 12.0)
                    .z(ThighL, 4.0)
                    .z(ShinL, -6.0)
                    .z(FootL, 2.0)
                    .z(ThighR, 2.0)
                    .z(ShinR, -4.0)
                    .z(FootR, 2.0);
                let breath = key(0.5)
                    .hips(0.0, -0.005)
                    .z(Chest, -2.0)
                    .z(Head, 2.0)
                    .arm(UpperArmL, 9.0, 5.0)
                    .arm(UpperArmR, 9.0, 5.0)
                    .z(ForearmL, 14.0)
                    .z(ForearmR, 14.0)
                    .z(ThighL, 5.0)
                    .z(ShinL, -8.0)
                    .z(FootL, 3.0)
                    .z(ThighR, 3.0)
                    .z(ShinR, -6.0)
                    .z(FootR, 3.0);
                let end = rest.at(1.0);
                vec![rest, breath, end]
            }
            // ANCHOR: run
            // The left foot lands in front (0), takes the weight on a bent knee
            // (0.125), pushes off (0.25), and folds behind in the flight (0.375);
            // the right leg does the same half a cycle later. Arms swing against
            // the legs.
            Clip::Run => cycle(vec![
                key(0.0)
                    .hips(0.0, -0.035)
                    .z(Spine, -10.0)
                    .z(Chest, -4.0)
                    .z(Head, 12.0)
                    .z(ThighL, 25.0)
                    .z(ShinL, -15.0)
                    .z(FootL, -8.0)
                    .z(ThighR, -22.0)
                    .z(ShinR, -55.0)
                    .z(FootR, -20.0)
                    .z(UpperArmL, -40.0)
                    .z(ForearmL, 75.0)
                    .z(UpperArmR, 45.0)
                    .z(ForearmR, 80.0),
                key(0.125)
                    .hips(0.0, -0.05)
                    .z(Spine, -11.0)
                    .z(Chest, -4.0)
                    .z(Head, 12.0)
                    .z(ThighL, 5.0)
                    .z(ShinL, -35.0)
                    .z(FootL, 30.0)
                    .z(ThighR, 20.0)
                    .z(ShinR, -100.0)
                    .z(FootR, -10.0)
                    .z(UpperArmL, -25.0)
                    .z(ForearmL, 75.0)
                    .z(UpperArmR, 30.0)
                    .z(ForearmR, 80.0),
                key(0.25)
                    .z(Spine, -12.0)
                    .z(Chest, -3.0)
                    .z(Head, 12.0)
                    .z(ThighL, -20.0)
                    .z(ShinL, -20.0)
                    .z(FootL, -18.0)
                    .z(ThighR, 55.0)
                    .z(ShinR, -105.0)
                    .z(FootR, -5.0)
                    .z(UpperArmL, 0.0)
                    .z(ForearmL, 80.0)
                    .z(UpperArmR, 5.0)
                    .z(ForearmR, 80.0),
                key(0.375)
                    .hips(0.0, 0.02)
                    .z(Spine, -11.0)
                    .z(Chest, -3.0)
                    .z(Head, 12.0)
                    .z(ThighL, -25.0)
                    .z(ShinL, -60.0)
                    .z(FootL, -20.0)
                    .z(ThighR, 45.0)
                    .z(ShinR, -50.0)
                    .z(FootR, -5.0)
                    .z(UpperArmL, 25.0)
                    .z(ForearmL, 80.0)
                    .z(UpperArmR, -20.0)
                    .z(ForearmR, 75.0),
            ]),
            // ANCHOR_END: run
            Clip::Air => vec![
                // Take-off: the lead knee drives up, the arms swing up.
                key(0.0)
                    .z(Spine, -8.0)
                    .z(Head, 8.0)
                    .z(ThighL, 50.0)
                    .z(ShinL, -70.0)
                    .z(FootL, -10.0)
                    .z(ThighR, -20.0)
                    .z(ShinR, -40.0)
                    .z(FootR, -30.0)
                    .z(UpperArmL, 70.0)
                    .z(ForearmL, 30.0)
                    .z(UpperArmR, 100.0)
                    .z(ForearmR, 30.0),
                // The apex: tucked.
                key(0.5)
                    .z(Spine, -12.0)
                    .z(Head, 10.0)
                    .z(ThighL, 70.0)
                    .z(ShinL, -100.0)
                    .z(FootL, 10.0)
                    .z(ThighR, 45.0)
                    .z(ShinR, -95.0)
                    .z(FootR, 10.0)
                    .arm(UpperArmL, 20.0, 60.0)
                    .z(ForearmL, 40.0)
                    .arm(UpperArmR, 20.0, 80.0)
                    .z(ForearmR, 40.0),
                // Falling: legs reach for the ground, arms out for balance.
                key(1.0)
                    .z(Spine, -5.0)
                    .z(ThighL, 35.0)
                    .z(ShinL, -35.0)
                    .z(FootL, 10.0)
                    .z(ThighR, 25.0)
                    .z(ShinR, -45.0)
                    .z(FootR, 5.0)
                    .arm(UpperArmL, 35.0, 45.0)
                    .z(ForearmL, 25.0)
                    .arm(UpperArmR, 35.0, 55.0)
                    .z(ForearmR, 25.0),
            ],
            Clip::Brace => hold(
                key(0.0)
                    .hips(0.0, -0.35)
                    .z(Spine, -30.0)
                    .z(Chest, -5.0)
                    .z(Head, 20.0)
                    .z(ThighL, 75.0)
                    .z(ShinL, -105.0)
                    .z(FootL, 30.0)
                    .z(ThighR, 70.0)
                    .z(ShinR, -110.0)
                    .z(FootR, 40.0)
                    .arm(UpperArmL, 15.0, 70.0)
                    .z(ForearmL, 20.0)
                    .arm(UpperArmR, 15.0, 75.0)
                    .z(ForearmR, 20.0),
            ),
            // ANCHOR: slide
            // Down onto the back in the first 15% of the slide, then held: the lead
            // leg out in front, the other folded under it. The test
            // `sliding_fits_under_a_beam` keeps all of it below slide_height.
            Clip::Slide => {
                // The near arm (right) forward over the legs, the far one back and
                // down, its hand just above the ground.
                let down = key(0.15)
                    .hips(0.05, -0.6)
                    .z(Spine, 62.0)
                    .z(Chest, 12.0)
                    .z(Head, -35.0)
                    .z(ThighL, 82.0)
                    .z(ShinL, -4.0)
                    .z(FootL, 10.0)
                    .z(ThighR, 60.0)
                    .z(ShinR, -150.0)
                    .z(FootR, -90.0)
                    .arm(UpperArmL, 15.0, -142.0)
                    .z(ForearmL, 10.0)
                    .arm(UpperArmR, 20.0, 0.0)
                    .z(ForearmR, 10.0);
                let end = down.at(1.0);
                vec![
                    key(0.0)
                        .hips(0.0, -0.17)
                        .z(Spine, 20.0)
                        .z(Head, -10.0)
                        .z(ThighL, 50.0)
                        .z(ShinL, -30.0)
                        .z(FootL, -20.0)
                        .z(ThighR, 10.0)
                        .z(ShinR, -80.0)
                        .z(FootR, 70.0)
                        .z(UpperArmL, -20.0)
                        .z(UpperArmR, -30.0),
                    down,
                    end,
                ]
            }
            // ANCHOR_END: slide
            Clip::Stumble => vec![
                key(0.0)
                    .hips(0.0, -0.1)
                    .z(Spine, -35.0)
                    .z(Chest, -10.0)
                    .z(Head, 25.0)
                    .z(ThighL, 40.0)
                    .z(ShinL, -50.0)
                    .z(FootL, 10.0)
                    .z(ThighR, -10.0)
                    .z(ShinR, -30.0)
                    .z(FootR, 40.0)
                    .arm(UpperArmL, 30.0, 110.0)
                    .z(ForearmL, 20.0)
                    .arm(UpperArmR, 40.0, 60.0)
                    .z(ForearmR, 30.0),
                key(0.5)
                    .hips(0.0, -0.015)
                    .z(Spine, -25.0)
                    .z(Head, 15.0)
                    .z(ThighL, 10.0)
                    .z(ShinL, -20.0)
                    .z(FootL, 10.0)
                    .z(ThighR, 30.0)
                    .z(ShinR, -40.0)
                    .z(FootR, 10.0)
                    .arm(UpperArmL, 40.0, 50.0)
                    .z(ForearmL, 30.0)
                    .arm(UpperArmR, 30.0, 120.0)
                    .z(ForearmR, 20.0),
                key(1.0)
                    .hips(0.0, -0.003)
                    .z(Spine, -10.0)
                    .z(ThighL, 5.0)
                    .z(ShinL, -8.0)
                    .z(FootL, 3.0)
                    .z(ThighR, 3.0)
                    .z(ShinR, -6.0)
                    .z(FootR, 3.0)
                    .arm(UpperArmL, 15.0, 20.0)
                    .z(ForearmL, 20.0)
                    .arm(UpperArmR, 15.0, 20.0)
                    .z(ForearmR, 20.0),
            ],
            // High knees against the wall, one arm reaching up at a time.
            Clip::WallRun => cycle(vec![
                key(0.0)
                    .hips(-0.05, 0.0)
                    .z(Spine, -10.0)
                    .z(Head, 15.0)
                    .z(ThighL, 70.0)
                    .z(ShinL, -100.0)
                    .z(FootL, 20.0)
                    .z(ThighR, -15.0)
                    .z(ShinR, -30.0)
                    .z(FootR, -40.0)
                    .z(UpperArmR, 160.0)
                    .z(ForearmR, 10.0)
                    .z(UpperArmL, 40.0)
                    .z(ForearmL, 60.0),
                key(0.25)
                    .hips(-0.05, 0.0)
                    .z(Spine, -10.0)
                    .z(Head, 15.0)
                    .z(ThighL, 30.0)
                    .z(ShinL, -40.0)
                    .z(ThighR, 30.0)
                    .z(ShinR, -100.0)
                    .z(UpperArmR, 110.0)
                    .z(ForearmR, 30.0)
                    .z(UpperArmL, 110.0)
                    .z(ForearmL, 30.0),
            ]),
            // ANCHOR: hang
            // Arms straight up (the grips at overhead reach, where the referee hangs
            // the body) and the back straight, so the shoulders stay on the
            // referee's line; legs trail when swinging back (0), pike when swinging
            // forward (1).
            Clip::Hang => {
                let arms = |k: Key| {
                    k.arm(UpperArmL, 8.0, 178.0)
                        .arm(UpperArmR, 8.0, 178.0)
                        .z(Head, 10.0)
                };
                vec![
                    arms(key(0.0))
                        .z(ThighL, -20.0)
                        .z(ShinL, -30.0)
                        .z(FootL, -30.0)
                        .z(ThighR, -15.0)
                        .z(ShinR, -40.0)
                        .z(FootR, -30.0),
                    arms(key(0.5))
                        .z(ThighL, 5.0)
                        .z(ShinL, -10.0)
                        .z(FootL, -25.0)
                        .z(ShinR, -15.0)
                        .z(FootR, -25.0),
                    arms(key(1.0))
                        .z(ThighL, 45.0)
                        .z(ShinL, -10.0)
                        .z(FootL, -20.0)
                        .z(ThighR, 40.0)
                        .z(ShinR, -15.0)
                        .z(FootR, -20.0),
                ]
            }
            // ANCHOR_END: hang
            // ANCHOR: climb
            // Hanging at full reach (0), pulling with a knee up (0.35), chest over
            // the ledge (0.6), feet at the top (0.75), stepping onto it (1). The
            // hands are put on the ledge by IK while it is in reach.
            Clip::Climb => vec![
                key(0.0)
                    .arm(UpperArmL, 8.0, 175.0)
                    .arm(UpperArmR, 8.0, 175.0)
                    .z(Head, 15.0)
                    .z(ThighL, 10.0)
                    .z(ShinL, -20.0)
                    .z(FootL, -20.0)
                    .z(ShinR, -10.0)
                    .z(FootR, -20.0),
                key(0.35)
                    .z(Spine, -10.0)
                    .z(Head, 15.0)
                    .arm(UpperArmL, 10.0, 130.0)
                    .z(ForearmL, 70.0)
                    .arm(UpperArmR, 10.0, 130.0)
                    .z(ForearmR, 70.0)
                    .z(ThighL, 70.0)
                    .z(ShinL, -100.0)
                    .z(ThighR, 20.0)
                    .z(ShinR, -50.0),
                key(0.6)
                    .z(Spine, -35.0)
                    .z(Chest, -10.0)
                    .z(Head, 20.0)
                    .arm(UpperArmL, 10.0, 40.0)
                    .z(ForearmL, 90.0)
                    .arm(UpperArmR, 10.0, 40.0)
                    .z(ForearmR, 90.0)
                    .z(ThighL, 90.0)
                    .z(ShinL, -130.0)
                    .z(ThighR, 10.0)
                    .z(ShinR, -40.0),
                key(0.75)
                    .hips(0.0, -0.3)
                    .z(Spine, -30.0)
                    .z(Head, 20.0)
                    .arm(UpperArmL, 10.0, -10.0)
                    .z(ForearmL, 30.0)
                    .arm(UpperArmR, 10.0, -10.0)
                    .z(ForearmR, 30.0)
                    .z(ThighL, 95.0)
                    .z(ShinL, -140.0)
                    .z(FootL, 30.0)
                    .z(ThighR, 40.0)
                    .z(ShinR, -110.0)
                    .z(FootR, 40.0),
                key(1.0)
                    .hips(0.0, -0.15)
                    .z(Spine, -15.0)
                    .z(Head, 10.0)
                    .z(UpperArmL, 20.0)
                    .z(ForearmL, 20.0)
                    .z(UpperArmR, 20.0)
                    .z(ForearmR, 20.0)
                    .z(ThighL, 40.0)
                    .z(ShinL, -60.0)
                    .z(FootL, 20.0)
                    .z(ThighR, 35.0)
                    .z(ShinR, -55.0)
                    .z(FootR, 20.0),
            ],
            // ANCHOR_END: climb
            Clip::Finish => hold(
                key(0.0)
                    .z(Spine, 5.0)
                    .z(Head, 15.0)
                    .arm(UpperArmL, 25.0, 165.0)
                    .z(ForearmL, 10.0)
                    .arm(UpperArmR, 25.0, 165.0)
                    .z(ForearmR, 10.0)
                    .z(ThighL, 3.0)
                    .z(ShinL, -5.0)
                    .z(FootL, 2.0),
            ),
            Clip::Fall => hold(
                key(0.0)
                    .z(Spine, 15.0)
                    .z(Head, 20.0)
                    .arm(UpperArmL, 50.0, 140.0)
                    .z(ForearmL, 40.0)
                    .arm(UpperArmR, 50.0, 120.0)
                    .z(ForearmR, 50.0)
                    .z(ThighL, 30.0)
                    .z(ShinL, -60.0)
                    .z(ThighR, -10.0)
                    .z(ShinR, -40.0),
            ),
        }
    }
    // ANCHOR_END: keys

    // ANCHOR: sample
    /// The pose at `phase` (0 to 1): the two keys around it, interpolated the way a
    /// glTF player does (slerp for rotations, linear for the hips).
    pub fn sample(self, phase: f32) -> Pose {
        let keys = self.keys();
        let next = keys
            .iter()
            .position(|k| k.at >= phase)
            .unwrap_or(keys.len() - 1);
        let (a, b) = (&keys[next.saturating_sub(1)], &keys[next]);
        let t = if b.at > a.at {
            ((phase - a.at) / (b.at - a.at)).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let hips = (
            a.hips.0 + (b.hips.0 - a.hips.0) * t,
            a.hips.1 + (b.hips.1 - a.hips.1) * t,
        );
        Pose {
            hips: Vec3::new(hips.0, hips.1, 0.0),
            turns: Bone::ALL.map(|bone| a.rotation(bone).slerp(b.rotation(bone), t)),
        }
    }
    // ANCHOR_END: sample
}

// ANCHOR: pose
/// Local rotations of every joint and the hips' offset: what a clip sets at one
/// phase.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub hips: Vec3,
    pub turns: [Quat; Bone::COUNT],
}

/// A joint placed in model space.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placed {
    pub at: Vec3,
    pub turn: Quat,
}

impl Pose {
    pub const REST: Pose = Pose {
        hips: Vec3::ZERO,
        turns: [Quat::IDENTITY; Bone::COUNT],
    };

    /// Forward kinematics: every joint in model space, parents first.
    pub fn place(&self, skeleton: &Skeleton) -> [Placed; Bone::COUNT] {
        let mut placed = [Placed {
            at: Vec3::ZERO,
            turn: Quat::IDENTITY,
        }; Bone::COUNT];
        for bone in Bone::ALL {
            let turn = self.turns[bone.index()];
            placed[bone.index()] = match bone.parent() {
                None => Placed {
                    at: skeleton.joint(bone) + self.hips,
                    turn,
                },
                Some(parent) => {
                    let p = placed[parent.index()];
                    Placed {
                        at: p.at + p.turn * skeleton.offset(bone),
                        turn: p.turn * turn,
                    }
                }
            };
        }
        placed
    }
}
// ANCHOR_END: pose
