//! The one skeleton: sixteen joints placed by the referee's numbers.
//!
//! Model space: the feet at the origin, x forward (the way the runner faces), y up, z
//! the runner's right side (toward the camera when facing the finish). In the rest
//! pose every joint has the identity rotation and the limbs hang straight down.

use cc_sim::{Hand, Params};
use glam::Vec3;

// ANCHOR: bone
/// The joints, parents before children. Every character drawn for the game uses
/// these names (the article's "one skeleton"): a clip or a mesh made for one fits
/// them all.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Bone {
    Hips,
    Spine,
    Chest,
    Head,
    UpperArmL,
    ForearmL,
    /// Where the left hand holds: the end of the arm. Not animated.
    GripL,
    UpperArmR,
    ForearmR,
    GripR,
    ThighL,
    ShinL,
    FootL,
    ThighR,
    ShinR,
    FootR,
}

impl Bone {
    pub const COUNT: usize = 16;

    pub const ALL: [Bone; Bone::COUNT] = [
        Bone::Hips,
        Bone::Spine,
        Bone::Chest,
        Bone::Head,
        Bone::UpperArmL,
        Bone::ForearmL,
        Bone::GripL,
        Bone::UpperArmR,
        Bone::ForearmR,
        Bone::GripR,
        Bone::ThighL,
        Bone::ShinL,
        Bone::FootL,
        Bone::ThighR,
        Bone::ShinR,
        Bone::FootR,
    ];

    /// Position in [`Bone::ALL`] (checked at compile time below).
    pub const fn index(self) -> usize {
        self as usize
    }

    /// The node's name in the glTF file; the game finds the joints by it.
    pub const fn name(self) -> &'static str {
        match self {
            Bone::Hips => "Hips",
            Bone::Spine => "Spine",
            Bone::Chest => "Chest",
            Bone::Head => "Head",
            Bone::UpperArmL => "UpperArm.L",
            Bone::ForearmL => "Forearm.L",
            Bone::GripL => "Grip.L",
            Bone::UpperArmR => "UpperArm.R",
            Bone::ForearmR => "Forearm.R",
            Bone::GripR => "Grip.R",
            Bone::ThighL => "Thigh.L",
            Bone::ShinL => "Shin.L",
            Bone::FootL => "Foot.L",
            Bone::ThighR => "Thigh.R",
            Bone::ShinR => "Shin.R",
            Bone::FootR => "Foot.R",
        }
    }

    pub const fn parent(self) -> Option<Bone> {
        match self {
            Bone::Hips => None,
            Bone::Spine | Bone::ThighL | Bone::ThighR => Some(Bone::Hips),
            Bone::Chest => Some(Bone::Spine),
            Bone::Head | Bone::UpperArmL | Bone::UpperArmR => Some(Bone::Chest),
            Bone::ForearmL => Some(Bone::UpperArmL),
            Bone::GripL => Some(Bone::ForearmL),
            Bone::ForearmR => Some(Bone::UpperArmR),
            Bone::GripR => Some(Bone::ForearmR),
            Bone::ShinL => Some(Bone::ThighL),
            Bone::FootL => Some(Bone::ShinL),
            Bone::ShinR => Some(Bone::ThighR),
            Bone::FootR => Some(Bone::ShinR),
        }
    }

    /// The same bone on the other side of the body (itself on the middle line).
    pub const fn mirror(self) -> Bone {
        match self {
            Bone::UpperArmL => Bone::UpperArmR,
            Bone::ForearmL => Bone::ForearmR,
            Bone::GripL => Bone::GripR,
            Bone::UpperArmR => Bone::UpperArmL,
            Bone::ForearmR => Bone::ForearmL,
            Bone::GripR => Bone::GripL,
            Bone::ThighL => Bone::ThighR,
            Bone::ShinL => Bone::ShinR,
            Bone::FootL => Bone::FootR,
            Bone::ThighR => Bone::ThighL,
            Bone::ShinR => Bone::ShinL,
            Bone::FootR => Bone::FootL,
            middle => middle,
        }
    }

    /// Clips turn every joint but the grips, which only mark where a hand holds.
    pub const fn is_animated(self) -> bool {
        !matches!(self, Bone::GripL | Bone::GripR)
    }
}

// `ALL` lists the joints in declaration order, so `index` is a position in it, and
// every parent comes before its children, as `Pose::place` needs.
const _: () = {
    let mut i = 0;
    while i < Bone::COUNT {
        let bone = Bone::ALL[i];
        assert!(bone.index() == i);
        if let Some(parent) = bone.parent() {
            assert!(parent.index() < i);
        }
        i += 1;
    }
};
// ANCHOR_END: bone

// ANCHOR: arm
/// The chain that two-bone IK bends: shoulder, elbow, and the grip at its end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Arm {
    pub upper: Bone,
    pub fore: Bone,
    pub grip: Bone,
}

impl Arm {
    /// The arm of a hand: Q closes the left, E the right.
    pub const fn of(hand: Hand) -> Arm {
        match hand {
            Hand::Left => Arm {
                upper: Bone::UpperArmL,
                fore: Bone::ForearmL,
                grip: Bone::GripL,
            },
            Hand::Right => Arm {
                upper: Bone::UpperArmR,
                fore: Bone::ForearmR,
                grip: Bone::GripR,
            },
        }
    }
}
// ANCHOR_END: arm

// ANCHOR: proportions
/// Height of the hip joints, as a fraction of the body's height.
const HIP: f32 = 0.52;
/// Height of the ankles above the soles, m.
const ANKLE: f32 = 0.08;
/// Radius of the head, m; its top is the body's height.
pub const HEAD_RADIUS: f32 = 0.12;
/// Distance of each hip joint from the middle line, m.
const HIP_SIDE: f32 = 0.1;
// ANCHOR_END: proportions

// ANCHOR: skeleton
/// Where every joint is in the rest pose, in model space.
#[derive(Clone, Debug, PartialEq)]
pub struct Skeleton {
    joints: [Vec3; Bone::COUNT],
}

impl Skeleton {
    /// The skeleton of a body with these numbers. The shoulders are at
    /// `shoulder_height`, each grip exactly `arm_reach` below its shoulder (an arm
    /// hanging straight), the top of the head at `body_height`, and the shoulders
    /// `body_width` apart: a hand drawn on a bar is where the referee says it is.
    pub fn new(p: &Params) -> Skeleton {
        let hip = HIP * p.body_height;
        let knee = (hip + ANKLE) * 0.5;
        let shoulder = p.shoulder_height;
        let elbow = shoulder - p.arm_reach * 0.5;
        let grip = shoulder - p.arm_reach;
        let side = p.body_width * 0.5;
        let neck = p.body_height - 2.0 * HEAD_RADIUS - 0.02;
        let at = |bone: Bone| match bone {
            Bone::Hips => Vec3::new(0.0, hip, 0.0),
            Bone::Spine => Vec3::new(0.0, hip + 0.12, 0.0),
            Bone::Chest => Vec3::new(0.0, shoulder - 0.22, 0.0),
            Bone::Head => Vec3::new(0.0, neck, 0.0),
            Bone::UpperArmL => Vec3::new(0.0, shoulder, -side),
            Bone::ForearmL => Vec3::new(0.0, elbow, -side),
            Bone::GripL => Vec3::new(0.0, grip, -side),
            Bone::UpperArmR => Vec3::new(0.0, shoulder, side),
            Bone::ForearmR => Vec3::new(0.0, elbow, side),
            Bone::GripR => Vec3::new(0.0, grip, side),
            Bone::ThighL => Vec3::new(0.0, hip, -HIP_SIDE),
            Bone::ShinL => Vec3::new(0.0, knee, -HIP_SIDE),
            Bone::FootL => Vec3::new(0.0, ANKLE, -HIP_SIDE),
            Bone::ThighR => Vec3::new(0.0, hip, HIP_SIDE),
            Bone::ShinR => Vec3::new(0.0, knee, HIP_SIDE),
            Bone::FootR => Vec3::new(0.0, ANKLE, HIP_SIDE),
        };
        Skeleton {
            joints: Bone::ALL.map(at),
        }
    }

    /// A joint's rest position, in model space.
    pub fn joint(&self, bone: Bone) -> Vec3 {
        self.joints[bone.index()]
    }

    /// A joint's rest position relative to its parent's: its translation in the
    /// glTF node tree.
    pub fn offset(&self, bone: Bone) -> Vec3 {
        match bone.parent() {
            Some(parent) => self.joint(bone) - self.joint(parent),
            None => self.joint(bone),
        }
    }
}
// ANCHOR_END: skeleton
