//! Courses: what a designer writes ([`Course`], RON files in `assets/courses/`) and
//! what the simulator steps against ([`Track`], solid boxes compiled once).
//!
//! The world is a lane: x runs along the course, y is up, both in meters. The game
//! draws it in 3D, but the referee only needs the lane.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::TICK_HZ;
use crate::cannon::splitmix64;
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
    /// A wall: like ground, but narrow and meant to be jumped over or climbed. A
    /// separate kind so that editors, lessons and the primitives table can tell them
    /// apart.
    Wall { x0: f32, x1: f32, top: f32 },
    /// A beam across the lane with its underside at `bottom`: slide under it.
    LowBeam {
        x0: f32,
        x1: f32,
        bottom: f32,
        thickness: f32,
    },
    // ANCHOR: piece_step3
    /// A wall whose face at `x0` curves into the ground: running into it turns speed
    /// into height (Step 3). From the other side it is an ordinary wall.
    WarpedWall { x0: f32, x1: f32, top: f32 },
    /// `count` bars across the lane at height `y`, `spacing` apart from `x0` on: monkey
    /// bars, or a single bar to swing from.
    Bars {
        x0: f32,
        y: f32,
        spacing: f32,
        count: u16,
    },
    /// A rope hanging from (`x`, `top`), `length` m long.
    Rope { x: f32, top: f32, length: f32 },
    /// A trampoline whose bed, at `top`, returns `restitution` of the landing speed.
    Trampoline {
        x0: f32,
        x1: f32,
        top: f32,
        restitution: f32,
    },
    /// A cannon at (`x`, `y`) that fires balls of `radius` toward the start at `speed`
    /// m/s, about every `every_ticks` ticks; each ball flies `range` m. The exact
    /// times come from the course's seed. The cannon itself stands beside the lane.
    Cannon {
        x: f32,
        y: f32,
        radius: f32,
        speed: f32,
        every_ticks: u16,
        range: f32,
    },
    // ANCHOR_END: piece_step3
}
// ANCHOR_END: piece

impl Piece {
    /// The variant's name, as a course file writes it.
    pub fn name(&self) -> &'static str {
        match self {
            Piece::Ground { .. } => "Ground",
            Piece::Wall { .. } => "Wall",
            Piece::LowBeam { .. } => "LowBeam",
            Piece::WarpedWall { .. } => "WarpedWall",
            Piece::Bars { .. } => "Bars",
            Piece::Rope { .. } => "Rope",
            Piece::Trampoline { .. } => "Trampoline",
            Piece::Cannon { .. } => "Cannon",
        }
    }

    pub fn kind(&self) -> ObstacleKind {
        match self {
            Piece::Ground { .. } => ObstacleKind::Ground,
            Piece::Wall { .. } => ObstacleKind::Wall,
            Piece::LowBeam { .. } => ObstacleKind::LowBeam,
            Piece::WarpedWall { .. } => ObstacleKind::WarpedWall,
            Piece::Bars { .. } => ObstacleKind::Bars,
            Piece::Rope { .. } => ObstacleKind::Rope,
            Piece::Trampoline { .. } => ObstacleKind::Trampoline,
            Piece::Cannon { .. } => ObstacleKind::Cannonball,
        }
    }

    /// Is every number of the piece finite?
    fn is_finite(&self) -> bool {
        let finite = |numbers: &[f32]| numbers.iter().all(|n| n.is_finite());
        match *self {
            Piece::Ground { x0, x1, top }
            | Piece::Wall { x0, x1, top }
            | Piece::WarpedWall { x0, x1, top } => finite(&[x0, x1, top]),
            Piece::LowBeam {
                x0,
                x1,
                bottom,
                thickness,
            } => finite(&[x0, x1, bottom, thickness]),
            Piece::Bars { x0, y, spacing, .. } => finite(&[x0, y, spacing]),
            Piece::Rope { x, top, length } => finite(&[x, top, length]),
            Piece::Trampoline {
                x0,
                x1,
                top,
                restitution,
            } => finite(&[x0, x1, top, restitution]),
            Piece::Cannon {
                x,
                y,
                radius,
                speed,
                range,
                ..
            } => finite(&[x, y, radius, speed, range]),
        }
    }

    // ANCHOR: piece_check
    /// The rules a piece must follow on its own.
    fn check(&self, index: usize) -> Result<(), CourseError> {
        if !self.is_finite() {
            return Err(CourseError::NotFinite { index });
        }
        let bad = |rule| Err(CourseError::BadPiece { index, rule });
        match *self {
            Piece::Ground { x0, x1, .. }
            | Piece::Wall { x0, x1, .. }
            | Piece::WarpedWall { x0, x1, .. }
            | Piece::LowBeam { x0, x1, .. }
            | Piece::Trampoline { x0, x1, .. }
                if x1 <= x0 =>
            {
                Err(CourseError::EmptyPiece { index })
            }
            Piece::LowBeam { thickness, .. } if thickness <= 0.0 => {
                Err(CourseError::BadBeam { index })
            }
            Piece::Bars { count: 0, .. } => bad("bars need a count of at least 1"),
            Piece::Bars { spacing, count, .. } if count > 1 && spacing <= 0.0 => {
                bad("bars need a positive spacing")
            }
            Piece::Rope { length, .. } if length <= 0.0 => {
                bad("a rope needs a positive length")
            }
            Piece::Trampoline { restitution, .. }
                if !(0.0..=1.0).contains(&restitution) =>
            {
                bad("restitution must be between 0 and 1")
            }
            Piece::Cannon {
                radius,
                speed,
                range,
                every_ticks,
                ..
            } if radius <= 0.0 || speed <= 0.0 || range <= 0.0 || every_ticks < 2 => {
                bad("a cannon needs positive numbers and every_ticks >= 2")
            }
            _ => Ok(()),
        }
    }
    // ANCHOR_END: piece_check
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
    /// Left out when written if it is [`Params::EARTH`], as course files leave it out
    /// (Step 4: it is most of a shared course's size).
    #[serde(default, skip_serializing_if = "Params::is_earth")]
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
    /// A piece breaks a rule of its kind.
    BadPiece {
        index: usize,
        rule: &'static str,
    },
    /// More bars and ropes than a hold index can count.
    TooManyHolds,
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
            CourseError::BadPiece { index, rule } => write!(f, "piece {index}: {rule}"),
            CourseError::TooManyHolds => {
                write!(f, "a course can have at most {} bars and ropes", u16::MAX)
            }
            CourseError::NotFiniteField { field } => {
                write!(f, "{field}: a number is NaN or infinite")
            }
            CourseError::KillAboveSpawn => {
                write!(f, "kill_y must be below the spawn")
            }
            CourseError::BadParam(bad) => write!(f, "params.{bad}"),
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
    /// Parse with any deserializer, e.g. `Course::parse_with(text, ron::from_str)`,
    /// then validate. The crate itself depends on no format: the game, the CLI and the
    /// tests use `ron` (the server reads the RON of a share link carried in its JSON
    /// messages).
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
            piece.check(index)?;
        }
        if self.finish_x <= self.spawn.0 {
            return Err(CourseError::FinishBeforeSpawn);
        }
        if self.kill_y >= self.spawn.1 {
            return Err(CourseError::KillAboveSpawn);
        }
        let track = Track::new(self);
        if track.holds.len() > usize::from(u16::MAX) {
            return Err(CourseError::TooManyHolds);
        }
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
        // `validate` keeps a course far below 2^32 pieces.
        h.u32(u32::try_from(self.pieces.len()).unwrap_or(u32::MAX));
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
                Piece::WarpedWall { x0, x1, top } => h.u8(3).f32(x0).f32(x1).f32(top),
                Piece::Bars {
                    x0,
                    y,
                    spacing,
                    count,
                } => h.u8(4).f32(x0).f32(y).f32(spacing).u16(count),
                Piece::Rope { x, top, length } => h.u8(5).f32(x).f32(top).f32(length),
                Piece::Trampoline {
                    x0,
                    x1,
                    top,
                    restitution,
                } => h.u8(6).f32(x0).f32(x1).f32(top).f32(restitution),
                Piece::Cannon {
                    x,
                    y,
                    radius,
                    speed,
                    every_ticks,
                    range,
                } => h
                    .u8(7)
                    .f32(x)
                    .f32(y)
                    .f32(radius)
                    .f32(speed)
                    .u16(every_ticks)
                    .f32(range),
            };
        }
        h.finish()
    }
    // ANCHOR_END: fingerprint
}

// ANCHOR: aabb_eps
/// An axis-aligned box.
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

// ANCHOR: solid
/// What touching a solid does, besides stopping the body.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Surface {
    /// Ground, walls, beams.
    Firm,
    /// A warped wall: its face at `x0` turns a run into a wall run.
    Warped,
    /// A trampoline bed: landing on top bounces.
    Bed { restitution: f32 },
}

/// A solid box of the track.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Solid {
    pub x0: f32,
    pub x1: f32,
    pub y0: f32,
    pub y1: f32,
    pub surface: Surface,
}

/// A top corner that hands can hang from. `face` is the direction the body moves to
/// climb onto it: +1 for the corner at a solid's `x0`, -1 at its `x1`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ledge {
    pub x: f32,
    pub y: f32,
    pub face: i8,
}

/// Something to hang from: a bar at (`x`, `y`) when `length` is 0, or a rope hanging
/// `length` m from its anchor at (`x`, `y`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hold {
    pub x: f32,
    pub y: f32,
    pub length: f32,
}

/// A cannon, compiled: its piece's numbers, the ball's lifetime in ticks, and its own
/// seed (from the course's seed and the cannon's index).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cannon {
    pub x: f32,
    pub y: f32,
    pub radius: f32,
    pub speed: f32,
    pub every_ticks: u32,
    pub lifetime_ticks: u32,
    pub seed: u64,
}
// ANCHOR_END: solid

// ANCHOR: track_struct
/// A course compiled for stepping: solid boxes sorted by `x0`, the ledges, holds and
/// cannons found in it, plus the constants.
#[derive(Clone, Debug)]
pub struct Track {
    pub params: Params,
    pub solids: Vec<Solid>,
    pub ledges: Vec<Ledge>,
    pub holds: Vec<Hold>,
    pub cannons: Vec<Cannon>,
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
        let column = |x0, x1, top, surface| Solid {
            x0,
            x1,
            y0: floor,
            y1: top,
            surface,
        };
        let mut solids: Vec<Solid> = course
            .pieces
            .iter()
            .filter_map(|piece| match *piece {
                Piece::Ground { x0, x1, top } | Piece::Wall { x0, x1, top } => {
                    Some(column(x0, x1, top, Surface::Firm))
                }
                Piece::WarpedWall { x0, x1, top } => {
                    Some(column(x0, x1, top, Surface::Warped))
                }
                Piece::Trampoline {
                    x0,
                    x1,
                    top,
                    restitution,
                } => Some(column(x0, x1, top, Surface::Bed { restitution })),
                Piece::LowBeam {
                    x0,
                    x1,
                    bottom,
                    thickness,
                } => Some(Solid {
                    x0,
                    x1,
                    y0: bottom,
                    y1: bottom + thickness,
                    surface: Surface::Firm,
                }),
                Piece::Bars { .. } | Piece::Rope { .. } | Piece::Cannon { .. } => None,
            })
            .collect();
        // A stable order (sort_by is stable) so that the same course always gives the
        // same track.
        solids.sort_by(|a, b| a.x0.total_cmp(&b.x0));
        let mut track = Track {
            params: course.params,
            solids,
            ledges: Vec::new(),
            holds: holds(course),
            cannons: cannons(course),
            spawn: course.spawn,
            finish_x: course.finish_x,
            kill_y: course.kill_y,
            fingerprint: course.fingerprint(),
        };
        track.ledges = ledges(course, &track);
        track
    }
    // ANCHOR_END: track_new

    // ANCHOR: overlaps
    /// Does a body with feet at (x, y) and the given height overlap any solid?
    pub fn overlaps(&self, x: f32, y: f32, height: f32) -> bool {
        let half = self.params.body_width * 0.5;
        !self.free(x - half, x + half, y, y + height)
    }

    /// Is the box from (x0, y0) to (x1, y1) clear of every solid? Touching is clear.
    pub fn free(&self, x0: f32, x1: f32, y0: f32, y1: f32) -> bool {
        let (l, r, b, t) = (x0 + EPS, x1 - EPS, y0 + EPS, y1 - EPS);
        !self
            .solids
            .iter()
            .any(|s| s.x0 < r && s.x1 > l && s.y0 < t && s.y1 > b)
    }
    // ANCHOR_END: overlaps

    /// Is the point inside a solid?
    fn inside(&self, x: f32, y: f32) -> bool {
        self.solids
            .iter()
            .any(|s| s.x0 < x && x < s.x1 && s.y0 < y && y < s.y1)
    }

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

    /// Is the middle of the feet at (x, y) on a trampoline bed?
    pub fn on_bed(&self, x: f32, y: f32) -> bool {
        self.solids.iter().any(|s| {
            matches!(s.surface, Surface::Bed { .. })
                && (s.x0..=s.x1).contains(&x)
                && (s.y1 - y).abs() <= 1e-3
        })
    }
}

// ANCHOR: holds_ledges
/// Every bar and rope, in the order of the pieces.
fn holds(course: &Course) -> Vec<Hold> {
    let mut holds = Vec::new();
    for piece in &course.pieces {
        match *piece {
            Piece::Bars {
                x0,
                y,
                spacing,
                count,
            } => holds.extend((0..count).map(|i| Hold {
                x: x0 + f32::from(i) * spacing,
                y,
                length: 0.0,
            })),
            Piece::Rope { x, top, length } => holds.push(Hold { x, y: top, length }),
            _ => {}
        }
    }
    holds
}

/// The top corners of ground, walls and warped walls that have open air both beside
/// them and above them. A corner where two pieces meet at the same height is not a
/// ledge, and neither is a beam (it is crossed underneath) or a trampoline.
fn ledges(course: &Course, track: &Track) -> Vec<Ledge> {
    const PROBE: f32 = 0.01;
    let mut ledges: Vec<Ledge> = course
        .pieces
        .iter()
        .filter_map(|piece| match *piece {
            Piece::Ground { x0, x1, top }
            | Piece::Wall { x0, x1, top }
            | Piece::WarpedWall { x0, x1, top } => Some([(x0, top, 1), (x1, top, -1)]),
            _ => None,
        })
        .flatten()
        .filter(|&(x, y, face)| {
            let out = f32::from(face);
            !track.inside(x - out * PROBE, y - PROBE)
                && !track.inside(x + out * PROBE, y + PROBE)
        })
        .map(|(x, y, face)| Ledge { x, y, face })
        .collect();
    ledges.sort_by(|a, b| a.x.total_cmp(&b.x));
    ledges
}
// ANCHOR_END: holds_ledges

fn cannons(course: &Course) -> Vec<Cannon> {
    course
        .pieces
        .iter()
        .filter_map(|piece| match *piece {
            Piece::Cannon {
                x,
                y,
                radius,
                speed,
                every_ticks,
                range,
            } => Some(Cannon {
                x,
                y,
                radius,
                speed,
                every_ticks: u32::from(every_ticks),
                lifetime_ticks: (range / speed * TICK_HZ as f32).ceil() as u32,
                seed: 0,
            }),
            _ => None,
        })
        .zip(0u64..)
        .map(|(cannon, index)| Cannon {
            seed: splitmix64(course.seed ^ splitmix64(index)),
            ..cannon
        })
        .collect()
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
