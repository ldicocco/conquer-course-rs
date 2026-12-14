//! The World Slicer (Step 10), without AI: buildings from OpenStreetMap along a line,
//! as a lane of rooftops, at a scale the referee can clear.
//!
//! - [`read_overpass`]: building outlines and heights from an Overpass API answer
//!   (`out geom;`), the JSON a developer fetches once with `curl`.
//! - [`profile`]: where the line runs over a roof, and how high: the intersections of
//!   a segment with polygons, merged into one skyline.
//! - [`course`]: the skyline as a course, starting on the first roof (the article's
//!   choice: the height differences between roofs are smaller than the height of the
//!   buildings above the street).
//! - [`slice`]: one course per scale, each judged by the solver; the largest scale
//!   the solver clears wins. Nothing guesses whether a lane can be cleared: the
//!   referee says so.
//!
//! Map data is © OpenStreetMap contributors, under the Open Database License: a
//! sliced course must say so where it is shown (its name does, by default).
//!
//! Like `cc-sim`, the slicer computes the same file on every platform: positions
//! use `+ - * /`, and the one cosine comes from `libm`.

use std::collections::BTreeMap;
use std::fmt;
use std::str::FromStr;

use cc_sim::{Course, CourseError, Params, Piece, Track};
use cc_solve::{Limits, Status, Strategy};
use serde::Deserialize;

// ANCHOR: input
/// A point on the map, degrees.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct LatLon {
    pub lat: f64,
    pub lon: f64,
}

/// The part of an Overpass answer the slicer reads: ways with their geometry and
/// tags. Everything else (nodes, relations, metadata) is skipped.
#[derive(Deserialize)]
struct Answer {
    elements: Vec<Element>,
}

#[derive(Deserialize)]
struct Element {
    #[serde(rename = "type")]
    kind: String,
    id: u64,
    #[serde(default)]
    geometry: Vec<LatLon>,
    #[serde(default)]
    tags: BTreeMap<String, String>,
}

/// A building's outline and height.
#[derive(Clone, Debug, PartialEq)]
pub struct Building {
    /// The OpenStreetMap way id.
    pub id: u64,
    pub outline: Vec<LatLon>,
    /// Meters above the street.
    pub height: f64,
    pub height_from: HeightFrom,
}

/// Where a height came from: a measured `height`, a count of `building:levels`, or
/// nothing (then [`DEFAULT_HEIGHT`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeightFrom {
    Height,
    Levels,
    Default,
}

/// A storey, m, for buildings tagged with levels only.
pub const LEVEL: f64 = 3.0;
/// A building with neither tag: three storeys.
pub const DEFAULT_HEIGHT: f64 = 9.0;
// ANCHOR_END: input

#[derive(Debug, Clone, PartialEq)]
pub enum SliceError {
    Json(String),
    /// Not `LAT,LON` in degrees, within -90..=90 and -180..=180.
    BadPoint(String),
    /// The line is shorter than a meter.
    ShortLine,
    /// No roof under the line.
    NoRoof,
    /// The first roof is too short to stand on at this scale.
    NoStart,
    /// The course made fails validation.
    Invalid(CourseError),
}

impl fmt::Display for SliceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SliceError::Json(e) => write!(f, "not an Overpass answer: {e}"),
            SliceError::BadPoint(text) => {
                write!(f, "{text}: not LAT,LON in degrees")
            }
            SliceError::ShortLine => write!(f, "the line is shorter than a meter"),
            SliceError::NoRoof => write!(f, "no building under the line"),
            SliceError::NoStart => write!(f, "no roof long enough to start on"),
            SliceError::Invalid(e) => write!(f, "not a valid course: {e}"),
        }
    }
}

impl std::error::Error for SliceError {}

impl From<CourseError> for SliceError {
    fn from(e: CourseError) -> Self {
        SliceError::Invalid(e)
    }
}

/// `LAT,LON` in degrees, as the command line writes a point.
impl FromStr for LatLon {
    type Err = SliceError;

    fn from_str(text: &str) -> Result<LatLon, SliceError> {
        let bad = || SliceError::BadPoint(text.to_string());
        let (lat, lon) = text.split_once(',').ok_or_else(bad)?;
        let point = LatLon {
            lat: lat.trim().parse().map_err(|_| bad())?,
            lon: lon.trim().parse().map_err(|_| bad())?,
        };
        let on_earth = (-90.0..=90.0).contains(&point.lat)
            && (-180.0..=180.0).contains(&point.lon);
        if on_earth { Ok(point) } else { Err(bad()) }
    }
}

// ANCHOR: read
/// The buildings of an Overpass answer: every way tagged `building` with a closed
/// outline. Heights: `height` (meters, or feet with `'` or `ft`), else
/// `building:levels` × [`LEVEL`], else [`DEFAULT_HEIGHT`].
pub fn read_overpass(json: &str) -> Result<Vec<Building>, SliceError> {
    let answer: Answer =
        serde_json::from_str(json).map_err(|e| SliceError::Json(e.to_string()))?;
    let buildings = answer
        .elements
        .into_iter()
        .filter(|e| e.kind == "way" && e.tags.contains_key("building"))
        .filter(|e| e.geometry.len() >= 4 && e.geometry.first() == e.geometry.last())
        .map(|e| {
            let (height, height_from) =
                if let Some(h) = e.tags.get("height").and_then(|h| meters(h)) {
                    (h, HeightFrom::Height)
                } else if let Some(n) =
                    e.tags.get("building:levels").and_then(|l| levels(l))
                {
                    (n * LEVEL, HeightFrom::Levels)
                } else {
                    (DEFAULT_HEIGHT, HeightFrom::Default)
                };
            Building {
                id: e.id,
                outline: e.geometry,
                height,
                height_from,
            }
        })
        .collect();
    Ok(buildings)
}

/// `12`, `12.5 m`, `40'`, `40 ft` as meters; `None` for anything else.
fn meters(text: &str) -> Option<f64> {
    let text = text.trim();
    let (number, feet) =
        match text.strip_suffix('\'').or_else(|| text.strip_suffix("ft")) {
            Some(n) => (n, true),
            None => (text.strip_suffix('m').unwrap_or(text), false),
        };
    let value: f64 = number.trim().parse().ok()?;
    let value = if feet { value * 0.3048 } else { value };
    (value.is_finite() && value > 0.0).then_some(value)
}

/// A count of storeys: a plain positive number, with no unit.
fn levels(text: &str) -> Option<f64> {
    let value: f64 = text.trim().parse().ok()?;
    (value.is_finite() && value > 0.0).then_some(value)
}
// ANCHOR_END: read

// ANCHOR: profile
/// A stretch of the line over a roof: `s0..s1` meters from the start, `height` m.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Roof {
    pub s0: f64,
    pub s1: f64,
    pub height: f64,
}

/// Mean radius of the Earth, m.
const EARTH: f64 = 6_371_008.8;

/// Meters east and north of `origin`: a flat map is exact enough over a few hundred
/// meters (the error grows with the square of the distance).
fn local(origin: LatLon, p: LatLon) -> (f64, f64) {
    let to_m = EARTH * std::f64::consts::PI / 180.0;
    let east = (p.lon - origin.lon) * to_m * libm::cos(origin.lat.to_radians());
    let north = (p.lat - origin.lat) * to_m;
    (east, north)
}

/// The skyline under the line from `from` to `to`: where it runs over a building,
/// the tallest one there. Returns the roofs in order and the line's length.
pub fn profile(
    buildings: &[Building],
    from: LatLon,
    to: LatLon,
) -> Result<(Vec<Roof>, f64), SliceError> {
    let (bx, by) = local(from, to);
    let length = (bx * bx + by * by).sqrt();
    if length < 1.0 {
        return Err(SliceError::ShortLine);
    }
    let (ux, uy) = (bx / length, by / length);
    // Every stretch inside each building, clipped to the line.
    let mut inside: Vec<Roof> = Vec::new();
    for building in buildings {
        // Along the line (s) and to its left (d), for every corner.
        let sd: Vec<(f64, f64)> = building
            .outline
            .iter()
            .map(|&p| local(from, p))
            .map(|(x, y)| (x * ux + y * uy, ux * y - uy * x))
            .collect();
        // An edge crosses the line where d changes sign; a corner exactly on the line
        // counts as being on the right, so it is never counted twice.
        let mut crossings: Vec<f64> = sd
            .windows(2)
            .filter(|w| (w[0].1 > 0.0) != (w[1].1 > 0.0))
            .map(|w| {
                let ((s0, d0), (s1, d1)) = (w[0], w[1]);
                s0 + (s1 - s0) * d0 / (d0 - d1)
            })
            .collect();
        crossings.sort_by(f64::total_cmp);
        // Inside between the first and second crossing, the third and fourth, ...
        for &[enter, leave] in crossings.as_chunks::<2>().0 {
            let (s0, s1) = (enter.max(0.0), leave.min(length));
            if s1 > s0 {
                inside.push(Roof {
                    s0,
                    s1,
                    height: building.height,
                });
            }
        }
    }
    Ok((skyline(&inside), length))
}

/// Overlapping stretches merged: the tallest wins, and touching stretches of the same
/// height become one roof.
fn skyline(stretches: &[Roof]) -> Vec<Roof> {
    let mut cuts: Vec<f64> = stretches.iter().flat_map(|r| [r.s0, r.s1]).collect();
    cuts.sort_by(f64::total_cmp);
    cuts.dedup();
    let mut roofs: Vec<Roof> = Vec::new();
    for w in cuts.windows(2) {
        let middle = (w[0] + w[1]) / 2.0;
        let tallest = stretches
            .iter()
            .filter(|r| r.s0 <= middle && middle <= r.s1)
            .map(|r| r.height)
            .max_by(f64::total_cmp);
        let Some(height) = tallest else { continue };
        match roofs.last_mut() {
            Some(last) if last.s1 == w[0] && last.height == height => last.s1 = w[1],
            _ => roofs.push(Roof {
                s0: w[0],
                s1: w[1],
                height,
            }),
        }
    }
    roofs
}
// ANCHOR_END: profile

// ANCHOR: course
/// The default name, which carries the attribution the map data requires.
pub const CREDIT: &str = "Rooftops (c) OpenStreetMap contributors";

/// Room to stand at the start, and the shortest roof kept, m (scaled).
const START_ROOM: f32 = 2.0;
const SHORTEST_ROOF: f32 = 0.3;

/// The skyline at `scale` (0.25 is 1:4) as a course. The run starts on the first roof
/// long enough to stand on, whose top is height 0; the street is a gap whose kill
/// plane lies 4 m below the lowest roof. Positions are rounded to centimeters, so a
/// file is short and the same everywhere. The course is validated.
pub fn course(roofs: &[Roof], scale: f64, name: &str) -> Result<Course, SliceError> {
    if roofs.is_empty() {
        return Err(SliceError::NoRoof);
    }
    let cm = |v: f64| ((v * scale * 100.0).round() / 100.0) as f32;
    let start = roofs
        .iter()
        .position(|r| cm(r.s1 - r.s0) >= START_ROOM)
        .ok_or(SliceError::NoStart)?;
    let (s_start, h_start) = (roofs[start].s0, roofs[start].height);
    // The roofs long enough to keep, as (x0, x1, top).
    let kept: Vec<(f32, f32, f32)> = roofs[start..]
        .iter()
        .map(|r| {
            (
                cm(r.s0 - s_start),
                cm(r.s1 - s_start),
                cm(r.height - h_start),
            )
        })
        .filter(|&(x0, x1, _)| x1 - x0 >= SHORTEST_ROOF)
        .collect();
    // The start roof is always kept: START_ROOM is longer than SHORTEST_ROOF.
    let (Some(&(_, end, _)), Some(lowest)) = (
        kept.last(),
        kept.iter().map(|&(_, _, top)| top).min_by(f32::total_cmp),
    ) else {
        return Err(SliceError::NoStart);
    };
    let course = Course {
        name: name.to_string(),
        seed: 0,
        spawn: (1.0, 0.0),
        finish_x: end - 0.5,
        kill_y: lowest.min(0.0) - 4.0,
        params: Params::EARTH,
        pieces: kept
            .into_iter()
            .map(|(x0, x1, top)| Piece::Ground { x0, x1, top })
            .collect(),
    };
    course.validate()?;
    Ok(course)
}
// ANCHOR_END: course

// ANCHOR: slice
/// The scales tried, largest first: 1:1 is the real city, 1:8 a model of it.
pub const SCALES: [(u32, f64); 6] = [
    (1, 1.0),
    (2, 0.5),
    (3, 1.0 / 3.0),
    (4, 0.25),
    (6, 1.0 / 6.0),
    (8, 0.125),
];

/// One scale, and what came of it.
#[derive(Clone, Debug)]
pub struct Attempt {
    /// 1:`ratio`.
    pub ratio: u32,
    pub verdict: Verdict,
}

/// What came of one scale: no course, or a course the solver cleared or not.
#[derive(Clone, Debug)]
pub enum Verdict {
    /// The skyline makes no course at this scale.
    Unmade(SliceError),
    /// The solver found a route of `ticks`.
    Cleared { course: Course, ticks: u32 },
    /// The solver found no route within its limit.
    Stuck {
        course: Course,
        /// The farthest the search got, m along the course.
        farthest: f32,
        expanded: u64,
    },
}

impl Verdict {
    /// The course, if one was made.
    pub fn course(&self) -> Option<&Course> {
        match self {
            Verdict::Unmade(_) => None,
            Verdict::Cleared { course, .. } | Verdict::Stuck { course, .. } => {
                Some(course)
            }
        }
    }

    /// The route's ticks, if the solver cleared the course.
    pub fn cleared(&self) -> Option<u32> {
        match self {
            Verdict::Cleared { ticks, .. } => Some(*ticks),
            Verdict::Unmade(_) | Verdict::Stuck { .. } => None,
        }
    }
}

/// Slice at every scale of [`SCALES`] and let the solver judge each one (weighted A*,
/// as the World Editor's live verdict). The first cleared attempt is the largest
/// clearable scale.
pub fn slice(roofs: &[Roof], name: &str, max_nodes: usize) -> Vec<Attempt> {
    let limits = Limits {
        max_nodes,
        ..Limits::default()
    };
    SCALES
        .iter()
        .map(|&(ratio, scale)| {
            let verdict = match course(roofs, scale, name) {
                Err(e) => Verdict::Unmade(e),
                Ok(course) => {
                    let track = Track::new(&course);
                    match cc_solve::solve(&track, Strategy::QUICK, limits) {
                        (Status::Solved(route), _) => Verdict::Cleared {
                            course,
                            ticks: route.ticks,
                        },
                        (_, stats) => Verdict::Stuck {
                            course,
                            farthest: stats.farthest,
                            expanded: stats.expanded,
                        },
                    }
                }
            };
            Attempt { ratio, verdict }
        })
        .collect()
}
// ANCHOR_END: slice

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn heights_in_meters_and_feet() {
        assert_eq!(meters("12"), Some(12.0));
        assert_eq!(meters(" 12.5 m"), Some(12.5));
        assert_eq!(meters("10'"), Some(3.048));
        assert_eq!(meters("10 ft"), Some(3.048));
        for bad in ["", "tall", "-3", "NaN", "inf"] {
            assert_eq!(meters(bad), None, "{bad}");
        }
    }

    #[test]
    fn the_tallest_roof_wins_and_equal_neighbors_merge() {
        let r = |s0, s1, height| Roof { s0, s1, height };
        let roofs =
            skyline(&[r(0.0, 10.0, 5.0), r(5.0, 15.0, 8.0), r(15.0, 20.0, 8.0)]);
        assert_eq!(roofs, [r(0.0, 5.0, 5.0), r(5.0, 20.0, 8.0)]);
    }
}
