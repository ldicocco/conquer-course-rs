//! The runner's rig (Step 8): how the referee's body is drawn, and nothing more.
//!
//! - [`skeleton`]: sixteen joints placed by the referee's numbers (`Params`): the
//!   shoulders at `shoulder_height`, the grips `arm_reach` from them.
//! - [`clips`]: poses keyframed by hand, one clip per kind of motion.
//! - [`body`]: the mesh, simple solids each moved by one joint.
//! - [`glb`]: all of it written as a binary glTF file, the only thing the game loads.
//! - [`drive`]: which clips, at which phase, and where the hands go, as a function of
//!   the simulator's state. Animation follows the referee and never feeds back.
//! - [`ik`]: two-bone inverse kinematics, to put a hand on a bar or a ledge.
//!
//! The crate is offline tooling and view logic: the game links it to read the state
//! and bend the arms; `cc-cli rig --write` writes `assets/characters/runner.glb`
//! with it. Nothing here is part of a run's result.

pub mod body;
pub mod clips;
pub mod drive;
pub mod glb;
pub mod ik;
pub mod skeleton;

pub use clips::{Clip, Pose};
pub use drive::{Drive, Layer, between, drive};
pub use ik::{Bend, Chain, two_bone};
pub use skeleton::{Arm, Bone, Skeleton};

use cc_sim::Params;

// ANCHOR: build
/// Length of every clip in the file, s. The game never plays a clip by time; it
/// seeks it to `phase × DURATION`.
pub const DURATION: f32 = 1.0;

/// Where the character is kept, relative to the workspace.
pub const ASSET: &str = "assets/characters/runner.glb";

/// The runner as a binary glTF file, for a body with these numbers.
pub fn build(p: &Params) -> Vec<u8> {
    glb::write(&Skeleton::new(p))
}
// ANCHOR_END: build
