//! The runner's body: simple solids, each moved rigidly by one joint.
//!
//! No vertex is shared between two joints, so there are no weights to paint: a
//! wooden doll in a gi, which is all a side view at 11 m needs. A modeled
//! character would replace this file, not the skeleton or the clips.

use std::f32::consts::{FRAC_PI_2, PI};

use glam::Vec3;

use crate::skeleton::{Bone, HEAD_RADIUS, Skeleton};

// ANCHOR: paint
/// The four materials: navy gi, red belt and headband, skin, dark eyes and shoes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Paint {
    Gi,
    Red,
    Skin,
    Dark,
}

impl Paint {
    pub const ALL: [Paint; 4] = [Paint::Gi, Paint::Red, Paint::Skin, Paint::Dark];

    pub const fn name(self) -> &'static str {
        match self {
            Paint::Gi => "Gi",
            Paint::Red => "Red",
            Paint::Skin => "Skin",
            Paint::Dark => "Dark",
        }
    }

    /// The color as you would pick it (sRGB, 0 to 1); glTF stores it linear.
    pub const fn srgb(self) -> [f32; 3] {
        match self {
            Paint::Gi => [0.12, 0.17, 0.38],
            Paint::Red => [0.85, 0.12, 0.12],
            Paint::Skin => [0.93, 0.76, 0.62],
            Paint::Dark => [0.05, 0.05, 0.06],
        }
    }
}
// ANCHOR_END: paint

// ANCHOR: shape
/// A solid, in model space at rest.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    /// A cylinder from `a` to `b` with round ends.
    Capsule {
        a: Vec3,
        b: Vec3,
        r: f32,
    },
    /// A cylinder from `a` to `b` with flat ends.
    Cylinder {
        a: Vec3,
        b: Vec3,
        r: f32,
    },
    Sphere {
        c: Vec3,
        r: f32,
    },
    /// A box with center `c` and half-sizes `half`.
    Cuboid {
        c: Vec3,
        half: Vec3,
    },
}

/// A solid, its material, and the joint that moves it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Part {
    pub bone: Bone,
    pub paint: Paint,
    pub shape: Shape,
}
// ANCHOR_END: shape

// ANCHOR: parts
/// The body, built around the skeleton's joints.
pub fn parts(s: &Skeleton) -> Vec<Part> {
    use Bone::*;
    let j = |b: Bone| s.joint(b);
    let up = |b: Bone, dy: f32| j(b) + Vec3::Y * dy;
    let part = |bone, paint, shape| Part { bone, paint, shape };
    let capsule = |a, b, r| Shape::Capsule { a, b, r };
    let shoulder = j(UpperArmR).y;
    let head = Vec3::new(0.0, j(Head).y + 0.02 + HEAD_RADIUS, 0.0);
    let mut parts = vec![
        // Pelvis across the hips, belt, belly, chest and the line of the shoulders.
        part(Hips, Paint::Gi, capsule(j(ThighL), j(ThighR), 0.13)),
        part(
            Hips,
            Paint::Red,
            Shape::Cylinder {
                a: up(Hips, 0.08),
                b: up(Hips, 0.14),
                r: 0.155,
            },
        ),
        part(Spine, Paint::Gi, capsule(up(Hips, 0.1), j(Chest), 0.14)),
        part(
            Chest,
            Paint::Gi,
            capsule(j(Chest), Vec3::new(0.0, shoulder - 0.05, 0.0), 0.15),
        ),
        part(
            Chest,
            Paint::Gi,
            capsule(
                j(UpperArmL) + Vec3::new(0.0, -0.03, 0.05),
                j(UpperArmR) + Vec3::new(0.0, -0.03, -0.05),
                0.08,
            ),
        ),
        // Neck, head, headband, and a dark band where the eyes are: it shows which
        // way the runner looks.
        part(
            Head,
            Paint::Skin,
            Shape::Cylinder {
                a: Vec3::new(0.0, shoulder - 0.05, 0.0),
                b: up(Head, 0.06),
                r: 0.05,
            },
        ),
        part(
            Head,
            Paint::Skin,
            Shape::Sphere {
                c: head,
                r: HEAD_RADIUS,
            },
        ),
        part(
            Head,
            Paint::Red,
            Shape::Cylinder {
                a: head + Vec3::Y * 0.02,
                b: head + Vec3::Y * 0.06,
                r: HEAD_RADIUS + 0.004,
            },
        ),
        part(
            Head,
            Paint::Dark,
            Shape::Cuboid {
                c: head + Vec3::new(HEAD_RADIUS * 0.85, -0.005, 0.0),
                half: Vec3::new(0.03, 0.018, 0.07),
            },
        ),
    ];
    // Arms: sleeves to the wrists, mitten hands around the grip point.
    for (upper, fore, grip) in
        [(UpperArmL, ForearmL, GripL), (UpperArmR, ForearmR, GripR)]
    {
        let hand = Shape::Sphere {
            c: j(grip),
            r: 0.06,
        };
        parts.extend([
            part(upper, Paint::Gi, capsule(j(upper), j(fore), 0.055)),
            part(fore, Paint::Gi, capsule(j(fore), up(grip, 0.07), 0.045)),
            part(fore, Paint::Skin, hand),
        ]);
    }
    // Legs: the trousers, and flat dark shoes from heel to toe.
    for (thigh, shin, foot) in [(ThighL, ShinL, FootL), (ThighR, ShinR, FootR)] {
        let shoe = Shape::Cuboid {
            c: j(foot) + Vec3::new(0.06, -0.04, 0.0),
            half: Vec3::new(0.12, 0.04, 0.05),
        };
        parts.extend([
            part(thigh, Paint::Gi, capsule(j(thigh), j(shin), 0.08)),
            part(shin, Paint::Gi, capsule(j(shin), j(foot), 0.06)),
            part(foot, Paint::Dark, shoe),
        ]);
    }
    parts
}
// ANCHOR_END: parts

// ANCHOR: surface
/// Triangles of one solid: positions, outward normals, and indices into them,
/// counterclockwise seen from outside (glTF's front faces).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Surface {
    pub positions: Vec<Vec3>,
    pub normals: Vec<Vec3>,
    pub indices: Vec<u32>,
}

/// Points around a circle.
const AROUND: u32 = 16;
/// Rings from the equator to a pole of a sphere or a capsule's end.
const RINGS: u32 = 6;

/// A unit vector and two more that make a right-handed frame with it: `u × v = w`.
fn frame(w: Vec3) -> (Vec3, Vec3) {
    let helper = if w.y.abs() < 0.9 { Vec3::Y } else { Vec3::X };
    let u = helper.cross(w).normalize();
    (u, w.cross(u))
}

/// (cos, sin) of `turn` × 2π / AROUND, from libm: the file must be the same bytes
/// on every machine.
fn around(turn: u32) -> (f32, f32) {
    let a = 2.0 * PI * turn as f32 / AROUND as f32;
    (libm::cosf(a), libm::sinf(a))
}

impl Surface {
    pub fn of(shape: Shape) -> Surface {
        let mut out = Surface::default();
        match shape {
            Shape::Capsule { a, b, r } => out.rings(a, b, r, true),
            Shape::Sphere { c, r } => out.rings(c, c, r, true),
            Shape::Cylinder { a, b, r } => {
                out.rings(a, b, r, false);
                out.cap(b, (b - a).normalize(), r);
                out.cap(a, (a - b).normalize(), r);
            }
            Shape::Cuboid { c, half } => out.cuboid(c, half),
        }
        out
    }

    /// The index the next vertex pushed will get.
    pub(crate) fn next_index(&self) -> u32 {
        u32::try_from(self.positions.len()).expect("fewer than 2^32 vertices")
    }

    /// Rings of points from the pole below `a` to the pole above `b` (round ends),
    /// or just the side from `a` to `b`; consecutive rings are joined by quads.
    fn rings(&mut self, a: Vec3, b: Vec3, r: f32, round: bool) {
        let w = if a == b { Vec3::Y } else { (b - a).normalize() };
        let (u, v) = frame(w);
        // Latitudes: -90° to 0° around `a`, then 0° to 90° around `b`.
        let lats: Vec<(Vec3, f32)> = if round {
            let south = (0..=RINGS)
                .map(|i| (a, -FRAC_PI_2 + FRAC_PI_2 * i as f32 / RINGS as f32));
            let north = (0..=RINGS).map(|i| (b, FRAC_PI_2 * i as f32 / RINGS as f32));
            south.chain(north).collect()
        } else {
            vec![(a, 0.0), (b, 0.0)]
        };
        let first = self.next_index();
        for &(center, lat) in &lats {
            let (cl, sl) = (libm::cosf(lat), libm::sinf(lat));
            for j in 0..=AROUND {
                let (c, s) = around(j);
                let n = (u * c + v * s) * cl + w * sl;
                self.positions.push(center + n * r);
                self.normals.push(n);
            }
        }
        let row = AROUND + 1;
        let count = u32::try_from(lats.len()).expect("a few rings");
        for i in 0..count - 1 {
            for j in 0..AROUND {
                let p = first + i * row + j;
                let (q, s, t) = (p + 1, p + row + 1, p + row);
                self.indices.extend([p, q, s, p, s, t]);
            }
        }
    }

    /// A flat disc at `c` facing `n`.
    fn cap(&mut self, c: Vec3, n: Vec3, r: f32) {
        let (u, v) = frame(n);
        let first = self.next_index();
        self.positions.push(c);
        self.normals.push(n);
        for j in 0..=AROUND {
            let (cs, sn) = around(j);
            self.positions.push(c + (u * cs + v * sn) * r);
            self.normals.push(n);
        }
        for j in 0..AROUND {
            self.indices.extend([first, first + 1 + j, first + 2 + j]);
        }
    }

    fn cuboid(&mut self, c: Vec3, half: Vec3) {
        // Each face: its normal and two edges with t1 × t2 = normal.
        let faces = [
            (Vec3::X, Vec3::Y, Vec3::Z),
            (Vec3::NEG_X, Vec3::Z, Vec3::Y),
            (Vec3::Y, Vec3::Z, Vec3::X),
            (Vec3::NEG_Y, Vec3::X, Vec3::Z),
            (Vec3::Z, Vec3::X, Vec3::Y),
            (Vec3::NEG_Z, Vec3::Y, Vec3::X),
        ];
        for (n, t1, t2) in faces {
            let first = self.next_index();
            for (s1, s2) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                let corner = n + t1 * s1 + t2 * s2;
                self.positions.push(c + corner * half);
                self.normals.push(n);
            }
            self.indices.extend([
                first,
                first + 1,
                first + 2,
                first,
                first + 2,
                first + 3,
            ]);
        }
    }
}
// ANCHOR_END: surface
