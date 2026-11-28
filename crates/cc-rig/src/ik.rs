//! Two-bone inverse kinematics: put the end of an arm on a point.
//!
//! The article had a language model tune its IK. Here it is the law of cosines: a
//! shoulder, an elbow and a hand make a triangle whose three sides are known (two
//! bones and the distance to the target), so the elbow's place follows.

use glam::{Quat, Vec3};

// ANCHOR: chain
/// Three joints in world space: the root (shoulder), the middle joint (elbow) and
/// the end (the grip). The bones' lengths are the distances between them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Chain {
    pub root: Vec3,
    pub mid: Vec3,
    pub end: Vec3,
}

/// What the solver found: the rotations to put before the two bones' world
/// rotations, and where the middle joint and the end go.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bend {
    /// Turns the upper bone (root to middle) into place.
    pub upper: Quat,
    /// Turns the lower bone (middle to end) into place, its parent's turn included.
    pub lower: Quat,
    pub mid: Vec3,
    pub end: Vec3,
}
// ANCHOR_END: chain

// ANCHOR: two_bone
/// Bend `chain` so its end reaches `target`, with the middle joint on the side of
/// `pole`. A target out of reach gets a straight arm pointing at it: the bones keep
/// their lengths, so the drawing never reaches farther than the skeleton, and the
/// skeleton never farther than the referee's `arm_reach`.
pub fn two_bone(chain: Chain, target: Vec3, pole: Vec3) -> Bend {
    let Chain { root, mid, end } = chain;
    let upper = (mid - root).length();
    let lower = (end - mid).length();
    let to_target = target - root;
    let distance = to_target.length();
    if distance < 1e-6 || upper < 1e-6 || lower < 1e-6 {
        return Bend {
            upper: Quat::IDENTITY,
            lower: Quat::IDENTITY,
            mid,
            end,
        };
    }
    let along = to_target / distance;
    // The triangle's third side, kept inside what the two bones can span.
    let reach = distance.clamp((upper - lower).abs(), upper + lower);
    // The elbow's angle off the line to the target (law of cosines), and the side
    // it bends to: the pole's direction across that line.
    let cos = ((upper * upper + reach * reach - lower * lower) / (2.0 * upper * reach))
        .clamp(-1.0, 1.0);
    let sin = (1.0 - cos * cos).sqrt();
    let across = pole - root;
    let side = (across - along * across.dot(along))
        .try_normalize()
        .unwrap_or_else(|| along.any_orthonormal_vector());
    let new_mid = root + (along * cos + side * sin) * upper;
    let new_end = root + along * reach;

    let turn_upper =
        Quat::from_rotation_arc((mid - root) / upper, (new_mid - root) / upper);
    let lower_now = turn_upper * ((end - mid) / lower);
    let turn_lower = Quat::from_rotation_arc(lower_now, (new_end - new_mid) / lower);
    Bend {
        upper: turn_upper,
        lower: turn_lower * turn_upper,
        mid: new_mid,
        end: new_end,
    }
}
// ANCHOR_END: two_bone

#[cfg(test)]
mod tests {
    use super::*;

    fn arm() -> Chain {
        // A shoulder at 1.4 m, the arm hanging straight down: 0.5 + 0.5 m.
        Chain {
            root: Vec3::new(0.0, 1.4, 0.2),
            mid: Vec3::new(0.0, 0.9, 0.2),
            end: Vec3::new(0.0, 0.4, 0.2),
        }
    }

    fn close(a: Vec3, b: Vec3) -> bool {
        (a - b).length() < 1e-5
    }

    #[test]
    fn a_target_in_reach_is_reached() {
        let chain = arm();
        for target in [
            Vec3::new(0.6, 1.9, 0.2),
            Vec3::new(0.3, 1.2, 0.2),
            Vec3::new(-0.4, 2.1, 0.2),
            Vec3::new(0.0, 2.4, 0.2),
        ] {
            let pole = chain.root + Vec3::new(-1.0, -0.5, 0.0);
            let bend = two_bone(chain, target, pole);
            assert!(close(bend.end, target), "{target}: end at {}", bend.end);
            // Bones keep their lengths.
            assert!(((bend.mid - chain.root).length() - 0.5).abs() < 1e-5);
            assert!(((bend.end - bend.mid).length() - 0.5).abs() < 1e-5);
            // The rotations move the old bones onto the new ones.
            let upper = bend.upper * (chain.mid - chain.root);
            assert!(close(chain.root + upper, bend.mid));
            let lower = bend.lower * (chain.end - chain.mid);
            assert!(close(bend.mid + lower, bend.end));
        }
    }

    #[test]
    fn a_target_out_of_reach_gets_a_straight_arm() {
        let chain = arm();
        let target = Vec3::new(1.0, 2.6, 0.2);
        let bend = two_bone(chain, target, chain.root - Vec3::X);
        let direction = (target - chain.root).normalize();
        assert!(close(bend.end, chain.root + direction));
        assert!(close(bend.mid, chain.root + direction * 0.5));
    }

    #[test]
    fn the_elbow_bends_toward_the_pole() {
        let chain = arm();
        let target = Vec3::new(0.5, 1.6, 0.2);
        for pole_side in [Vec3::NEG_X, Vec3::X, Vec3::Y] {
            let pole = chain.root + pole_side;
            let bend = two_bone(chain, target, pole);
            let line = (target - chain.root).normalize();
            let off = bend.mid - chain.root;
            let across = off - line * off.dot(line);
            let wanted = pole_side - line * pole_side.dot(line);
            assert!(across.dot(wanted) > 0.0, "pole {pole_side}: elbow {off}");
        }
    }
}
