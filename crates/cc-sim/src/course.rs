//! Courses: what a designer writes ([`Course`], RON files in `assets/courses/`) and
//! what the simulator steps against ([`Track`], solid boxes compiled once).
//!
//! The world is a lane: x runs along the course, y is up, both in meters. The game
//! draws it in 3D, but the referee only needs the lane.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::hash::StableHasher;
use crate::params::{BadParam, Params};
use crate::primitives::ObstacleKind;

// ANCHOR: piece
/// One piece of a course. Gaps are not pieces: a gap is where there is no ground.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Piece {
    /// Solid ground from `x0` to `x1` with its surface at `top`; solid all the way
    /// down.
    Ground { x0: f32, x1: f32, top: f32 },
    /// A wall: like ground, but narrow and meant to be jumped over (or, from Step 3,
    /// climbed). A separate kind so that editors, lessons and the primitives table can
    /// tell them apart.
    Wall { x0: f32, x1: f32, top: f32 },
    /// A beam across the lane with its underside at `bottom`: slide under it.
    LowBeam {
        x0: f32,
        x1: f32,
        bottom: f32,
        thickness: f32,
    },
}
// ANCHOR_END: piece

impl Piece {
    pub fn kind(&self) -> ObstacleKind {
        match self {
            Piece::Ground { .. } => ObstacleKind::Ground,
            Piece::Wall { .. } => ObstacleKind::Wall,
            Piece::LowBeam { .. } => ObstacleKind::LowBeam,
        }
    }

    fn x_range(&self) -> (f32, f32) {
        match *self {
            Piece::Ground { x0, x1, .. }
            | Piece::Wall { x0, x1, .. }
            | Piece::LowBeam { x0, x1, .. } => (x0, x1),
        }
    }
}

fn default_kill_y() -> f32 {
    -6.0
}

// ANCHOR: course_struct
/// A course as written by a designer or an editor.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Course {
    pub name: String,
    /// Seed for anything random on the course (cannonballs, Step 3). Part of the
    /// fingerprint, so a replay on a reseeded course is rejected.
    #[serde(default)]
    pub seed: u64,
    /// Where the feet start.
    pub spawn: (f32, f32),
    /// Crossing this x finishes the run.
    pub finish_x: f32,
    /// Falling below this y ends the run.
    #[serde(default = "default_kill_y")]
    pub kill_y: f32,
    #[serde(default)]
    pub params: Params,
    pub pieces: Vec<Piece>,
}
// ANCHOR_END: course_struct

#[derive(Debug, Clone, PartialEq)]
pub enum CourseError {
    Parse(String),
    EmptyPiece {
        index: usize,
    },
    BadBeam {
        index: usize,
    },
    FinishBeforeSpawn,
    SpawnNotOnGround,
    SpawnInsideSolid,
    NotFinite {
        index: usize,
    },
    /// `spawn`, `finish_x` or `kill_y` is NaN or infinite.
    NotFiniteField {
        field: &'static str,
    },
    KillAboveSpawn,
    BadParam(BadParam),
}

impl fmt::Display for CourseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CourseError::Parse(e) => write!(f, "cannot parse course: {e}"),
            CourseError::EmptyPiece { index } => {
                write!(f, "piece {index}: x1 must be greater than x0")
            }
            CourseError::BadBeam { index } => {
                write!(f, "piece {index}: beam thickness must be positive")
            }
            CourseError::FinishBeforeSpawn => {
                write!(f, "finish_x must be ahead of the spawn")
            }
            CourseError::SpawnNotOnGround => {
                write!(f, "the spawn point is not on top of a piece")
            }
            CourseError::SpawnInsideSolid => {
                write!(f, "the body at the spawn point overlaps a piece")
            }
            CourseError::NotFinite { index } => {
                write!(f, "piece {index}: a number is NaN or infinite")
            }
            CourseError::NotFiniteField { field } => {
                write!(f, "{field}: a number is NaN or infinite")
            }
            CourseError::KillAboveSpawn => {
                write!(f, "kill_y must be below the spawn")
            }
            CourseError::BadParam(BadParam { field, rule }) => {
                write!(f, "params.{field} {rule}")
            }
        }
    }
}

impl std::error::Error for CourseError {}

impl From<BadParam> for CourseError {
    fn from(bad: BadParam) -> Self {
        CourseError::BadParam(bad)
    }
}

impl Course {
    // ANCHOR: parse_with
    /// Parse with any deserializer, e.g. `Course::parse_with(text, ron::from_str)`, then
    /// validate. The crate itself depends on no format: the game, the CLI and the tests
    /// use `ron`; the server may use JSON.
    pub fn parse_with<'a, E: fmt::Display>(
        text: &'a str,
        parse: impl FnOnce(&'a str) -> Result<Course, E>,
    ) -> Result<Course, CourseError> {
        let course = parse(text).map_err(|e| CourseError::Parse(e.to_string()))?;
        course.validate()?;
        Ok(course)
    }
    // ANCHOR_END: parse_with

    // ANCHOR: validate
    pub fn validate(&self) -> Result<(), CourseError> {
        let fields = [
            ("spawn", self.spawn.0),
            ("spawn", self.spawn.1),
            ("finish_x", self.finish_x),
            ("kill_y", self.kill_y),
        ];
        for (field, v) in fields {
            if !v.is_finite() {
                return Err(CourseError::NotFiniteField { field });
            }
        }
        self.params.check()?;
        for (index, piece) in self.pieces.iter().enumerate() {
            let finite = match *piece {
                Piece::Ground { x0, x1, top } | Piece::Wall { x0, x1, top } => {
                    [x0, x1, top].into_iter().all(f32::is_finite)
                }
                Piece::LowBeam {
                    x0,
                    x1,
                    bottom,
                    thickness,
                } => [x0, x1, bottom, thickness].into_iter().all(f32::is_finite),
            };
            if !finite {
                return Err(CourseError::NotFinite { index });
            }
            let (x0, x1) = piece.x_range();
            if x1 <= x0 {
                return Err(CourseError::EmptyPiece { index });
            }
            if let Piece::LowBeam { thickness, .. } = *piece
                && thickness <= 0.0
            {
                return Err(CourseError::BadBeam { index });
            }
        }
        if self.finish_x <= self.spawn.0 {
            return Err(CourseError::FinishBeforeSpawn);
        }
        if self.kill_y >= self.spawn.1 {
            return Err(CourseError::KillAboveSpawn);
        }
        let track = Track::new(self);
        let (x, y) = self.spawn;
        if track.overlaps(x, y, self.params.body_height) {
            return Err(CourseError::SpawnInsideSolid);
        }
        if !track.supported(x, y) {
            return Err(CourseError::SpawnNotOnGround);
        }
        Ok(())
    }
    // ANCHOR_END: validate

    // ANCHOR: fingerprint
    /// A stable fingerprint of everything that affects a run. The name is left out,
    /// so renaming a course keeps its tapes valid.
    pub fn fingerprint(&self) -> u64 {
        let mut h = StableHasher::new();
        h.u64(self.seed)
            .f32(self.spawn.0)
            .f32(self.spawn.1)
            .f32(self.finish_x)
            .f32(self.kill_y);
        self.params.hash_into(&mut h);
        h.u32(self.pieces.len() as u32);
        for piece in &self.pieces {
            match *piece {
                Piece::Ground { x0, x1, top } => h.u8(0).f32(x0).f32(x1).f32(top),
                Piece::Wall { x0, x1, top } => h.u8(1).f32(x0).f32(x1).f32(top),
                Piece::LowBeam {
                    x0,
                    x1,
                    bottom,
                    thickness,
                } => h.u8(2).f32(x0).f32(x1).f32(bottom).f32(thickness),
            };
        }
        h.finish()
    }
    // ANCHOR_END: fingerprint
}

// ANCHOR: aabb_eps
/// An axis-aligned solid box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Aabb {
    pub x0: f32,
    pub x1: f32,
    pub y0: f32,
    pub y1: f32,
}

/// Small tolerance for contacts, m. A body resting exactly on a surface is "on" it,
/// not "inside" it.
pub(crate) const EPS: f32 = 1e-4;
// ANCHOR_END: aabb_eps

// ANCHOR: track_struct
/// A course compiled for stepping: solid boxes sorted by `x0`, plus the constants.
#[derive(Clone, Debug)]
pub struct Track {
    pub params: Params,
    pub solids: Vec<Aabb>,
    pub spawn: (f32, f32),
    pub finish_x: f32,
    pub kill_y: f32,
    pub fingerprint: u64,
}
// ANCHOR_END: track_struct

impl Track {
    // ANCHOR: track_new
    pub fn new(course: &Course) -> Track {
        // Ground and walls are solid down to below the kill plane.
        let floor = course.kill_y - 1.0;
        let mut solids: Vec<Aabb> = course
            .pieces
            .iter()
            .map(|piece| match *piece {
                Piece::Ground { x0, x1, top } | Piece::Wall { x0, x1, top } => Aabb {
                    x0,
                    x1,
                    y0: floor,
                    y1: top,
                },
                Piece::LowBeam {
                    x0,
                    x1,
                    bottom,
                    thickness,
                } => Aabb {
                    x0,
                    x1,
                    y0: bottom,
                    y1: bottom + thickness,
                },
            })
            .collect();
        // A stable order (sort_by is stable) so that the same course always gives the
        // same track.
        solids.sort_by(|a, b| a.x0.total_cmp(&b.x0));
        Track {
            params: course.params,
            solids,
            spawn: course.spawn,
            finish_x: course.finish_x,
            kill_y: course.kill_y,
            fingerprint: course.fingerprint(),
        }
    }
    // ANCHOR_END: track_new

    // ANCHOR: overlaps
    /// Does a body with feet at (x, y) and the given height overlap any solid?
    pub fn overlaps(&self, x: f32, y: f32, height: f32) -> bool {
        let half = self.params.body_width * 0.5;
        let (l, r, b, t) = (x - half + EPS, x + half - EPS, y + EPS, y + height - EPS);
        self.solids
            .iter()
            .any(|s| s.x0 < r && s.x1 > l && s.y0 < t && s.y1 > b)
    }
    // ANCHOR_END: overlaps

    // ANCHOR: supported
    /// Is there a surface directly under feet at (x, y)?
    pub fn supported(&self, x: f32, y: f32) -> bool {
        let half = self.params.body_width * 0.5;
        let (l, r) = (x - half + EPS, x + half - EPS);
        self.solids
            .iter()
            .any(|s| s.x0 < r && s.x1 > l && (s.y1 - y).abs() <= 1e-3)
    }
    // ANCHOR_END: supported
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flat() -> Course {
        Course {
            name: "flat".into(),
            seed: 0,
            spawn: (1.0, 0.0),
            finish_x: 20.0,
            kill_y: -6.0,
            params: Params::EARTH,
            pieces: vec![Piece::Ground {
                x0: 0.0,
                x1: 30.0,
                top: 0.0,
            }],
        }
    }

    #[test]
    // ANCHOR: validation_test
    fn validation() {
        assert_eq!(flat().validate(), Ok(()));
        let mut c = flat();
        c.spawn = (1.0, 0.5);
        assert_eq!(c.validate(), Err(CourseError::SpawnNotOnGround));
        let mut c = flat();
        c.pieces.push(Piece::Wall {
            x0: 0.9,
            x1: 1.1,
            top: 1.0,
        });
        assert_eq!(c.validate(), Err(CourseError::SpawnInsideSolid));
        let mut c = flat();
        c.pieces[0] = Piece::Ground {
            x0: 5.0,
            x1: 5.0,
            top: 0.0,
        };
        assert_eq!(c.validate(), Err(CourseError::EmptyPiece { index: 0 }));
        let mut c = flat();
        c.finish_x = f32::NAN;
        let field = "finish_x";
        assert_eq!(c.validate(), Err(CourseError::NotFiniteField { field }));
        let mut c = flat();
        c.kill_y = 0.5;
        assert_eq!(c.validate(), Err(CourseError::KillAboveSpawn));
        let mut c = flat();
        c.params.stumble_ticks = 0;
        assert!(matches!(c.validate(), Err(CourseError::BadParam(_))));
    }
    // ANCHOR_END: validation_test

    #[test]
    // ANCHOR: fingerprint_test
    fn fingerprint_ignores_name_only() {
        let a = flat();
        let mut b = flat();
        b.name = "renamed".into();
        assert_eq!(a.fingerprint(), b.fingerprint());
        b.finish_x += 0.01;
        assert_ne!(a.fingerprint(), b.fingerprint());
    }
    // ANCHOR_END: fingerprint_test
}
