# Chapter 22 · Real Places, Time of Day and Film

Step 10 of the plan is a list of optional extras, things the original game had that
are fun rather than essential: a World Slicer that turned real cities into courses, a
dropdown for the time of day, a first-person camera, and demo films made by a program.
The article used AI for some of them and found the rest surprisingly simple. This
chapter builds four, each in the way the rest of the book would predict. The slicer
reads open map data and lets the solver choose the scale at which a lane can be
cleared. The time of day and the first-person camera are pure view, so they touch
nothing the referee sees. And a film is a replay with a fixed clock and no window.

Step 10 also has items this project leaves out: high and low paths through one course,
a roller coaster on a spline, and offline asset tools. The section "What Step 10
leaves out" says why. The chapter ends the book, so it closes with a short look back
at what the referee ended up judging.

**In this chapter you will learn:**

- how buildings from OpenStreetMap along a line become a lane of rooftops, with
  segment–polygon crossings and a merged skyline;
- how the solver picks the scale of a sliced lane, and what a non-monotonic result
  revealed about the rules of the referee;
- how four lighting presets and a first-person camera change the look without changing
  a tick;
- how a film is made offscreen with a fixed clock and a shot list, and how
  reproducible its frames are;
- which extras were left out, and why each would have to start in the primitives table.

## The World Slicer, without AI

The article's World Slicer cut a 3D city along a line and turned the cut into a
course. Its author met a design problem there that is really about the referee. Keep the
part of the city below the slice, and the skyline is a flat top; keep the part above,
and "the uneven skyline can make most of the course unsolvable, because the simulator
sets a physical limit on how high the character can jump. The whole course would have
to shrink to tiny proportions to be clearable." The fix was to start the character on
a roof: "Height differences between rooftops are smaller than the difference between
the sliced ground level and the tallest building in the lane, so the simulator found
many more solutions."

This project's slicer keeps both ideas and adds the solver's verdict to the second
one. The input is OpenStreetMap: building outlines and heights, which the Open Database
License lets anyone use with attribution. The output is a course file whose lane runs
along the line, roof by roof, starting on the first roof, at the largest scale the
solver can clear. The pipeline is a pure crate, `cc-slice`, and a command,
`cc-cli slice`.

![The World Slicer: an Overpass answer (fetched by hand) gives building outlines and heights; the profile crosses them with a line and keeps the tallest roof at each point; the skyline becomes a course at six scales, the solver judges each, and the largest cleared scale is written as a course file that carries the map data's credit.](../images/ch22-slicer.svg)

### Buildings from OpenStreetMap

OpenStreetMap stores a building as a closed way: a list of points with a `building`
tag, and often a `height` in meters or a count of `building:levels`. The Overpass API
answers queries for such ways as JSON, with each way's geometry inlined when the query
ends with `out geom;`. A developer fetches the buildings near a line once, by hand:

```sh
curl -s --data-urlencode 'data=[out:json][timeout:25];
  way["building"](around:15,48.8566,2.3412,48.8580,2.3480);
  out geom;' https://overpass-api.de/api/interpreter > street.json
```

`around:15` with two points keeps the buildings within 15 m of the segment between
them. The file is input to a tool, like a course file; nothing in the game or the
server fetches map data, and the repository keeps no map data at all. Its tests use a
made-up block instead (below). When this chapter was written, the public Overpass
server answered "currently at capacity" and asked automated clients to run their own
instance; the outputs below are the made-up block's.

The slicer reads only what it needs: ways with a `building` tag, a closed outline and a
height.

```rust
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
```

```rust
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
```

Heights come from `height` when it is there (`12`, `12.5 m`, and feet with `'` or `ft`),
from `building:levels` at three meters a storey, or default to three storeys. The
report says how many of each it used, because a skyline of defaults is a guess and the
player should know.

### A line through polygons

A building's outline is in degrees; the slicer works in meters east and north of the
line's start. Over a few hundred meters a flat map is accurate enough, so the
projection is one cosine of the latitude (from `libm`, like every transcendental the
project computes for a file):

```rust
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
```

Each corner of an outline is turned into two numbers: how far along the line it is
(`s`) and how far to its left (`d`). An edge crosses the line where `d` changes sign,
and the crossing is the edge's point where `d` is zero. Sorted along the line, the
crossings pair up: in, out, in, out. They are crossings of the whole line, so a
building that straddles either end of the segment still pairs up, and each stretch is
clipped to the segment afterward. The one subtle case is a corner exactly on the
line, which belongs to two edges and could be counted twice or not at all. The filter
`(w[0].1 > 0.0) != (w[1].1 > 0.0)` compares the signs of `d` at an edge's two ends
and counts a corner with `d = 0` as being on the right, for both of its edges, so a
line through a corner crosses once if the outline passes through and not at all if it
only touches. This is the crossing-number rule of point-in-polygon tests, used for a
segment.

Where buildings overlap along the line, the tallest is the roof. `skyline` cuts the
line at every start and end, keeps the tallest building over each piece, and merges
neighbors of equal height.

The tests use a block made up in the format Overpass returns, placed on the equator so
that meters are easy to check: five buildings along the line, one beside it, a footway
and a relation that must be skipped.

```rust
fn the_line_crosses_five_roofs() {
    let buildings = read_overpass(include_str!("data/block.overpass.json")).unwrap();
    let (roofs, length) = profile(&buildings, FROM, TO).unwrap();
    assert!((length - 103.0).abs() < 1e-3, "{length}");
    let expected = [
        (2.0, 22.0, 12.0),
        (24.0, 37.0, 15.0),
        (43.0, 62.0, 9.0),
        (64.0, 82.0, 9.0),
        (82.0, 102.0, 14.0),
    ];
    assert_eq!(roofs.len(), expected.len(), "{roofs:?}");
    for (roof, (s0, s1, h)) in roofs.iter().zip(expected) {
        assert!(
            (roof.s0 - s0).abs() < 1e-3 && (roof.s1 - s1).abs() < 1e-3,
            "{roof:?}"
        );
        assert_eq!(roof.height, h);
    }
}
```

### Start on a roof

The skyline becomes ground pieces. The first roof long enough to stand on (2 m at the
chosen scale) is height 0 and holds the spawn; every other roof is placed relative to
it, roofs shorter than 30 cm are dropped, the finish is half a meter before the end of
the last roof, and the street is a gap with the kill plane 4 m below the lowest roof.
Positions are rounded to centimeters, so the file is short and the same on every
machine. The kept roofs stay `(x0, x1, top)` tuples until the `Course` is built, so
one `let ... else` can take the last roof's end and the lowest top, or report that no
roof was kept:

```rust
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
```

At a quarter of the real size, the block becomes five roofs from 0 to 25 m, the
tallest 0.75 m above the start and the lowest 0.75 m below it:

```rust
fn a_quarter_scale_lane_starts_on_the_first_roof() {
    let lane = course(&roofs(), 0.25, CREDIT).unwrap();
    assert_eq!(lane.validate(), Ok(()));
    let tops: Vec<(f32, f32, f32)> = lane
        .pieces
        .iter()
        .map(|p| match *p {
            Piece::Ground { x0, x1, top } => (x0, x1, top),
            _ => unreachable!(),
        })
        .collect();
    assert_eq!(
        tops,
        [
            (0.0, 5.0, 0.0),
            (5.5, 8.75, 0.75),
            (10.25, 15.0, -0.75),
            (15.5, 20.0, -0.75),
            (20.0, 25.0, 0.5),
        ]
    );
    assert_eq!((lane.finish_x, lane.kill_y), (24.5, -4.75));
}
```

### The referee chooses the scale

Which scale? A real street at 1:1 has gaps of 6 m and more between roofs, and steps of
several meters; the runner's jump carries about 6 m at full speed and lifts the feet
0.9 m. The article's answer was to shrink the course. The slicer doesn't guess how
much: it builds the course at six scales and asks the solver about each, with the
settings of the World Editor's live verdict.

```rust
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
```

Each scale ends in one of three ways, and `Verdict` has a variant for each, holding
what that way has: the reason a skyline makes no course, or the course with its route's
ticks, or the course with how far the search got. A verdict can't claim a route
without a course, or carry a search's numbers for a course that was never searched.
`course()` and `cleared()` answer the two questions every caller asks.

On the made-up block:

```sh
cargo run -p cc-cli --release -- slice crates/cc-slice/tests/data/block.overpass.json \
    --from 0,-1.7986e-05 --to 0,0.000908314 --out block.course.ron
```

```text
6 buildings: 4 with a height, 1 with levels, 1 assumed 9 m
line 103.0 m: 5 roofs from 9.0 to 15.0 m high
scale  pieces  length    verdict
1:1         5    99.5 m  no route: stuck at 21.80 m (7463 nodes)
1:2         5    49.5 m  cleared in 9.56 s
1:3         5    32.8 m  cleared in 7.23 s
1:4         5    24.5 m  no route: stuck at 19.80 m (28614 nodes)
1:6         5    16.2 m  cleared in 2.54 s
1:8         5    12.0 m  cleared in 2.02 s
judged in 0.07 s
chosen: 1:2
wrote block.course.ron
```

The `length` column is where the finish is. 1:1 fails where you would expect, at
21.80 m, at the foot of the second roof's 3 m wall: at the top of a jump the hands
reach about 3.0 m (Appendix C), and from beside a wall a little less.

The chosen course is written with the credit the map data requires, in the file and
in the course's name:

```ron
// Sliced by `cc-cli slice` (Step 10) from OpenStreetMap data,
// (c) OpenStreetMap contributors, Open Database License 1.0:
// https://www.openstreetmap.org/copyright
// Line 0.000000,-0.000018 to 0.000000,0.000908, scale 1:2.
(
    name: "Rooftops (c) OpenStreetMap contributors",
    seed: 0,
    spawn: (1.0, 0.0),
    finish_x: 49.5,
    kill_y: -5.5,
    pieces: [
        Ground(x0: 0.0, x1: 10.0, top: 0.0),
```

(The block is made up; the header states what the slicer assumes its input is:
OpenStreetMap data.) The game plays the file like any course
(`--course block.course.ron`), and it is the course shared from the browser's editor
in Chapter 21. The solver's route at 1:2 takes 9.56 s and seven presses, among them a
ledge grab onto the taller second roof:

![The rooftop course at 1:2 at golden hour, from a film of the solver's route: the runner on the first roof; caught on the lip of the taller second roof by a ledge grab; running across the third; pulling up onto the last, with the finish gate beyond.](../images/screens/ch22_rooftops.png)

### A dead band in the rules

The verdicts above are not monotonic. Shrinking a course should only make it easier,
yet 1:3 clears and 1:4 doesn't, and 1:6 clears again. 1:4 is stuck at 19.80 m, at the
foot of the step from the fourth roof to the fifth, which is 5 m in the city and
1.25 m at 1:4. A probe with the solver (`cc-cli solve`) on courses of one step (flat
ground up to x = 10 m, the step, and the finish at 18 m) settled what is wrong with
1.25 m:

```text
step 0.85 m: route: Finished in 2.775 s (333 ticks), 1 presses, hash 94cbf0a06e3a375d
step 0.90 m: NoRoute: no route found; the farthest state reached x = 9.80 m
step 0.95 m: NoRoute: no route found; the farthest state reached x = 9.80 m
step 1.10 m: NoRoute: no route found; the farthest state reached x = 9.80 m
step 1.25 m: NoRoute: no route found; the farthest state reached x = 9.80 m
step 1.38 m: NoRoute: no route found; the farthest state reached x = 9.80 m
step 1.40 m: NoRoute: no route found; the farthest state reached x = 9.80 m
step 1.45 m: route: Finished in 3.875 s (465 ticks), 3 presses, hash ddfca9a943f50c4a
step 1.60 m: route: Finished in 3.858 s (463 ticks), 3 presses, hash 5c99c10896c2ae83
```

The referee has no way up a step between 0.9 m and 1.4 m. A jump lifts the feet 0.9 m
(the apex of Appendix C), so a higher step can't be jumped. A ledge grab needs the
corner above the shoulder (Chapter 10), which is 1.4 m above the feet, so a lower step
can't be grabbed. The ledge rule was written that way on purpose, so that the training
course's 0.7 m wall stays a jump instead of a grab; nobody asked what happens in
between, and no hand-made course had a step there. The slicer, which makes steps of
every height, found it in its first test.

The fix is not the slicer's to make. A step-up move (grab a corner below the shoulder
while in the air, or vault onto it) is a new cell of the primitives table, with its
own rule, test and, if a golden run ever passes such a step, golden files. Chapter 2's
rule is that such a cell is decided before it is coded. So the finding is recorded
here and in Appendix G, the table is unchanged, and the slicer does what the referee
allows: it picks a scale whose steps avoid the band. That is exactly the case for
letting the solver judge instead of a formula: a rule of thumb ("smaller is easier")
would have picked 1:4 over 1:3 and produced a course nobody can finish.

## Time of day

The article's author found that "a simple time of day dropdown to let the user choose
Morning, Noon, Golden Hour, Dusk added to the vibes". Here the four are presets of the
sun's direction, color and strength, the sky's color and the ambient light, in
`crates/cc-game/src/sky.rs`:

```rust
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq, serde::Deserialize)]
pub enum TimeOfDay {
    Morning,
    /// The look of Steps 2 to 9.
    #[default]
    Noon,
    GoldenHour,
    Dusk,
}

/// What a time of day sets: where the sun is, its color and strength, the sky, and
/// the light that comes from everywhere.
pub struct Preset {
    /// Elevation above the horizon and azimuth from the lane's axis, degrees. An
    /// azimuth of 0 puts the sun behind the start, 180 behind the finish.
    pub elevation: f32,
    pub azimuth: f32,
    pub sun: Color,
    pub illuminance: f32,
    pub sky: Color,
    pub ambient: Color,
    pub ambient_brightness: f32,
}

impl TimeOfDay {
    pub const ALL: [TimeOfDay; 4] = [
        TimeOfDay::Morning,
        TimeOfDay::Noon,
        TimeOfDay::GoldenHour,
        TimeOfDay::Dusk,
    ];

    pub fn preset(self) -> Preset {
        match self {
            TimeOfDay::Morning => Preset {
                elevation: 22.0,
                azimuth: 30.0,
                sun: Color::srgb(1.0, 0.93, 0.82),
                illuminance: 6_500.0,
                sky: Color::srgb(0.74, 0.82, 0.93),
                ambient: Color::srgb(0.85, 0.9, 1.0),
                ambient_brightness: 450.0,
            },
            // The values `view.rs` used before Step 10, so the default look is kept.
            TimeOfDay::Noon => Preset {
                elevation: 54.2,
                azimuth: 56.3,
                sun: Color::WHITE,
                illuminance: 9_000.0,
                sky: Color::srgb(0.62, 0.78, 0.92),
                ambient: Color::WHITE,
                ambient_brightness: 600.0,
            },
            TimeOfDay::GoldenHour => Preset {
                elevation: 12.0,
                azimuth: 150.0,
                sun: Color::srgb(1.0, 0.72, 0.42),
                illuminance: 5_000.0,
                sky: Color::srgb(0.96, 0.74, 0.52),
                ambient: Color::srgb(1.0, 0.82, 0.66),
                ambient_brightness: 380.0,
            },
            TimeOfDay::Dusk => Preset {
                elevation: 4.0,
                azimuth: 165.0,
                sun: Color::srgb(1.0, 0.48, 0.32),
                illuminance: 1_600.0,
                sky: Color::srgb(0.24, 0.22, 0.38),
                ambient: Color::srgb(0.55, 0.6, 0.95),
                ambient_brightness: 260.0,
            },
        }
    }

    /// The one after this in [`TimeOfDay::ALL`], back to the first after the last.
    fn next(self) -> TimeOfDay {
        match self {
            TimeOfDay::Morning => TimeOfDay::Noon,
            TimeOfDay::Noon => TimeOfDay::GoldenHour,
            TimeOfDay::GoldenHour => TimeOfDay::Dusk,
            TimeOfDay::Dusk => TimeOfDay::Morning,
        }
    }
}

/// `morning`, `noon`, `golden` (or `golden-hour`), `dusk`.
impl FromStr for TimeOfDay {
    type Err = UnknownName;

    fn from_str(name: &str) -> Result<TimeOfDay, UnknownName> {
        match name {
            "morning" => Ok(TimeOfDay::Morning),
            "noon" => Ok(TimeOfDay::Noon),
            "golden" | "golden-hour" => Ok(TimeOfDay::GoldenHour),
            "dusk" => Ok(TimeOfDay::Dusk),
            _ => Err(UnknownName::new(name, "morning, noon, golden or dusk")),
        }
    }
}

impl Preset {
    /// The sun's rotation: it shines from `elevation` above the horizon, from the
    /// side of the lane facing the camera so that shadows fall toward the walls.
    pub fn sun_rotation(&self) -> Quat {
        let (elevation, azimuth) =
            (self.elevation.to_radians(), self.azimuth.to_radians());
        let toward_sun = Vec3::new(
            -azimuth.cos() * elevation.cos(),
            elevation.sin(),
            azimuth.sin() * elevation.cos(),
        );
        Transform::default()
            .looking_to(-toward_sun, Vec3::Y)
            .rotation
    }
}
```

Noon is the look of Steps 2 to 9: its elevation and azimuth are the old sun's position,
`(-4, 10, 6)` from the origin, written as angles (54.2° above the horizon, 56.3° from
the lane's axis), and its sky and ambient light are the old values. Morning and golden
hour put a low sun behind the start and behind the finish, so shadows stretch along the
lane; dusk is nearly dark, with a blue ambient light that is strong for so weak a sun,
so the runner stays readable. A system applies a preset when the resource changes; T
cycles them (`next` walks `ALL` in order), and `--time-of-day dusk` or `&time=dusk`
chooses one at start.

```rust
/// Set the sun, the sky and the ambient light from the preset.
fn apply_time(
    time: Res<TimeOfDay>,
    mut sun: Query<(&mut DirectionalLight, &mut Transform), With<Sun>>,
    mut sky: ResMut<ClearColor>,
    mut ambient: ResMut<GlobalAmbientLight>,
) {
    let preset = time.preset();
    for (mut light, mut transform) in &mut sun {
        light.color = preset.sun;
        light.illuminance = preset.illuminance;
        transform.rotation = preset.sun_rotation();
    }
    sky.0 = preset.sky;
    ambient.color = preset.ambient;
    ambient.brightness = preset.ambient_brightness;
}
```

The light needed a name: `view.rs` spawns the directional light with a `Sun` marker
now, so this system can find it among the scene's lights.

![The same frame of the training run (the slide under the beam) at the four times of day: morning (top left), noon (top right), golden hour (bottom left) and dusk (bottom right). Each is frame 172 of a film made with --time-of-day.](../images/screens/ch22_time_of_day.png)

## First person

"I was surprised to make it through the lache pair completely in first-person view,"
the article says. The camera needs only one thing from the game: where the runner's
eyes are. That is a question about the body, and the referee answers it.
`SimState::shoulder` is the shoulder the referee uses for every grab, on the swing
while hanging; the eyes are 25 cm beyond it, along the body:

```rust
/// Where the camera is (Step 10): beside the lane, or at the runner's eyes. C
/// switches; `--camera first` or `&camera=first` starts in first person.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq, serde::Deserialize)]
pub enum CameraMode {
    #[default]
    Side,
    FirstPerson,
}

/// `side` or `first`, for `--camera` and `&camera=`.
impl std::str::FromStr for CameraMode {
    type Err = crate::UnknownName;

    fn from_str(name: &str) -> Result<CameraMode, crate::UnknownName> {
        match name {
            "side" => Ok(CameraMode::Side),
            "first" => Ok(CameraMode::FirstPerson),
            _ => Err(crate::UnknownName::new(name, "side or first")),
        }
    }
}

fn toggle_camera(actions: Query<&ActionState<Action>>, mut mode: ResMut<CameraMode>) {
    if let Ok(actions) = actions.single()
        && actions.just_pressed(&Action::Camera)
    {
        *mode = match *mode {
            CameraMode::Side => CameraMode::FirstPerson,
            CameraMode::FirstPerson => CameraMode::Side,
        };
    }
}

/// The runner's eyes, from the referee's state: a little beyond the shoulder along
/// the body, which leans while hanging; low while sliding.
fn eyes(track: &Track, s: &SimState) -> Vec3 {
    let (sx, sy) = s.shoulder(track);
    let eye = match s.mode {
        Mode::Sliding { .. } => Vec2::new(s.x, s.y + track.params.slide_height - 0.15),
        Mode::Hanging { .. } => {
            let (cx, cy) = s.center_of_mass(track);
            let up = Vec2::new(sx - cx, sy - cy).normalize_or_zero();
            Vec2::new(sx, sy) + 0.25 * up
        }
        _ => Vec2::new(sx, sy + 0.25),
    };
    eye.extend(0.0)
}

/// First person: the camera at the eyes, between ticks like the figures, a few
/// centimeters in front of the face, looking along the lane and a little down.
fn first_person(
    run: Res<Run>,
    active: Res<ActiveCourse>,
    fixed: Res<Time<Fixed>>,
    mut camera: CameraTransform,
) {
    let a = fixed.overstep_fraction();
    let (p, c) = (
        eyes(&active.track, &run.prev),
        eyes(&active.track, &run.current),
    );
    let facing = f32::from(run.current.facing);
    camera.translation = p.lerp(c, a) + Vec3::new(0.15 * facing, 0.0, 0.0);
    camera.look_to(Vec3::new(facing, -0.15, 0.0), Vec3::Y);
}

/// A wide lens at the eyes, Bevy's default beside the lane.
fn lens(
    mode: Res<CameraMode>,
    mut projection: Single<&mut Projection, With<FollowCamera>>,
) {
    if let Projection::Perspective(perspective) = &mut **projection {
        perspective.fov = match *mode {
            CameraMode::Side => PerspectiveProjection::default().fov,
            CameraMode::FirstPerson => 80f32.to_radians(),
        };
    }
}
```

While hanging, "along the body" is the direction from the center of mass to the
shoulder, so the view tilts with the swing; while sliding, the eyes are low. The
camera sits 15 cm in front of the face, looking along the lane and a little down, so
the head's own mesh is behind it and the arms are in front: a hand reaching for a bar
comes into view, as in the frames below. The position is interpolated between ticks
like the figures (Chapter 8), and the lens widens to 80°. C switches between the two cameras; `--camera first` or `&camera=first`
starts in first person. Nothing here is read back by the run.

![The bars course at the same ticks from beside the lane (left) and from the runner's eyes (right): jumping for the first lache bar with both hands in view (top), and hanging from it with the second bar and the platform ahead (bottom).](../images/screens/ch22_first_person.png)

## Film

The article made its demo videos with a program, and met the classic problem: "Filming
initially created laggy videos due to a slow renderer and the clock stepping in real
time. After changing the filming clock, it waited for every frame to complete rendering
to create smooth videos." The project's clock is already the cure. The referee steps at
120 Hz from the fixed clock (Chapter 7), and Bevy's `TimeUpdateStrategy::ManualDuration`
makes every frame advance that clock by an exact amount, however long the frame took to
render. At 60 frames per second every frame is two ticks, at 30 four. A film is a
replay with that clock and a screenshot of every frame.

The other half is where the frames come from. A native screenshot is a copy of the
window, and Chapter 16 found that an idle session's windows can come out black. A film
doesn't need a window at all (*Bevy Beyond Games*, Volume 1, Chapter 24). It builds a
different app: no window, no winit, a scheduler that runs frames back to back, and the
plugins that draw a run and nothing else.

```rust
/// A film: no window and no keyboard, a fixed clock, the camera drawing into an
/// image (*Bevy Beyond Games*, Vol 1 Ch 24). The run starts once the scene is ready.
fn film(launch: Launch, settings: FilmSettings) -> ExitCode {
    let mut app = App::new();
    app.add_plugins(
        DefaultPlugins
            .set(WindowPlugin {
                primary_window: None,
                exit_condition: ExitCondition::DontExit,
                ..default()
            })
            .set(RenderPlugin {
                synchronous_pipeline_compilation: true,
                ..default()
            })
            // Not a line per saved frame: warnings only.
            .set(LogPlugin {
                level: Level::WARN,
                ..default()
            })
            .disable::<WinitPlugin>(),
    )
    .add_plugins(ScheduleRunnerPlugin::run_loop(Duration::ZERO))
    .add_plugins((
        RunPlugin {
            course: launch.course,
            source: launch.source,
            start: Phase::Menu,
        },
        ViewPlugin,
        CharacterPlugin,
        SkyPlugin(launch.time),
        FilmPlugin(settings),
    ))
    .insert_resource(Ghost(launch.ghost))
    .insert_resource(CameraZoom(launch.zoom))
    .insert_resource(launch.camera);
    match app.run() {
        AppExit::Success => ExitCode::SUCCESS,
        AppExit::Error(_) => ExitCode::FAILURE,
    }
}
```

Two settings are not obvious. `ExitCondition::DontExit` is needed because by default
an app exits once it has no window left, which here would be at the first frame; the
film sends `AppExit` itself when it is done. `synchronous_pipeline_compilation` asks
the renderer to compile each pipeline before the frame that needs it instead of in the
background, so no frame is drawn with a mesh missing (on macOS, Bevy always compiles
them that way). The camera draws into an image instead of a window:

```rust
/// The image the camera draws into: COPY_SRC so a screenshot can copy it out.
fn make_target(
    commands: &mut Commands,
    images: &mut Assets<Image>,
    settings: FilmSettings,
) {
    let mut target = Image::new_target_texture(
        settings.width,
        settings.height,
        TextureFormat::Rgba8UnormSrgb,
        None,
    );
    target.texture_descriptor.usage |= TextureUsages::COPY_SRC;
    target.asset_usage = RenderAssetUsages::RENDER_WORLD;
    commands.insert_resource(Film {
        settings,
        target: images.add(target),
        frames: 0,
        asked: 0,
        written: Arc::new(AtomicU32::new(0)),
        ended: None,
    });
}

fn aim_camera(
    mut commands: Commands,
    film: Res<Film>,
    camera: Single<Entity, With<FollowCamera>>,
) {
    commands
        .entity(*camera)
        .insert(RenderTarget::Image(film.target.clone().into()));
}
```

and each frame asks for that image as a numbered PNG. The run starts in the menu
phase, where nothing ticks, and moves to `Running` only after 30 warm-up frames (time
for the assets to load and the pipelines to compile) and once the runner is rigged, so
the film begins when the run begins: its first frame shows the state after the first
frame's ticks. After the run ends the film holds for a second, then waits until the
screenshots' observers have counted every file written before it exits:

```rust
/// Warm up, start the run, then save every frame until a second after the run
/// ends (a replay that never finishes runs out of time); exit once every file is
/// written.
fn shoot(
    mut commands: Commands,
    mut film: ResMut<Film>,
    run: Res<Run>,
    rigs: Query<(), With<Rig>>,
    phase: Res<State<Phase>>,
    mut next: ResMut<NextState<Phase>>,
    mut exit: MessageWriter<AppExit>,
) {
    film.frames += 1;
    if *phase.get() == Phase::Menu {
        // The runner and the ghost are rigged once their scenes are spawned.
        if film.frames >= WARM_UP && !rigs.is_empty() {
            next.set(Phase::Running);
        }
        return;
    }
    if run.summary.is_some() && film.ended.is_none() {
        film.ended = Some(film.asked);
    }
    let hold = film.settings.fps;
    if film.ended.is_some_and(|end| film.asked >= end + hold) {
        let written = film.written.load(Ordering::SeqCst);
        if written >= film.asked {
            println!(
                "film: {written} frames at {} fps in {}",
                film.settings.fps,
                film.settings.dir.display()
            );
            exit.write(AppExit::Success);
        }
        return;
    }
    let path = film
        .settings
        .dir
        .join(format!("frame_{:05}.png", film.asked));
    let written = Arc::clone(&film.written);
    commands
        .spawn(Screenshot::image(film.target.clone()))
        .observe(save_to_disk(path))
        .observe(move |_: On<ScreenshotCaptured>| {
            written.fetch_add(1, Ordering::SeqCst);
        });
    film.asked += 1;
}
```

### A shot list

A shot list says what the camera does, by tick of the run: a zoom reached at a tick and
eased from the zoom before it, and cuts to another view or time of day.

```rust
/// One line of a shot list: from `tick` of the run on, the camera does this. A zoom
/// is reached at its tick, eased from the zoom before; a view or a time of day is a
/// cut.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Shot {
    pub tick: u32,
    #[serde(default)]
    pub zoom: Option<f32>,
    #[serde(default)]
    pub view: Option<CameraMode>,
    #[serde(default)]
    pub time: Option<TimeOfDay>,
}

/// What a shot list asks of the camera at one tick.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Framing {
    pub zoom: f32,
    /// The view to cut to; `None` keeps the current one.
    pub view: Option<CameraMode>,
    /// The time of day to cut to; `None` keeps the current one.
    pub time: Option<TimeOfDay>,
}

/// The camera at `tick`: the zoom eased between the shots around it, the latest view
/// and time of day at or before it.
pub fn direct(script: &[Shot], tick: u32) -> Framing {
    let zooms = script.iter().filter_map(|s| Some((s.tick, s.zoom?)));
    let before = zooms.clone().rfind(|&(t, _)| t <= tick);
    let after = zooms.clone().find(|&(t, _)| t > tick);
    let zoom = match (before, after) {
        (Some((t0, z0)), Some((t1, z1))) => {
            let a = (tick - t0) as f32 / (t1 - t0) as f32;
            z0 + (z1 - z0) * a * a * (3.0 - 2.0 * a)
        }
        (Some((_, z)), None) | (None, Some((_, z))) => z,
        (None, None) => 1.0,
    };
    let past = || script.iter().rev().filter(|s| s.tick <= tick);
    let view = past().find_map(|s| s.view);
    let time = past().find_map(|s| s.time);
    Framing { zoom, view, time }
}

/// A shot list for a run of `ticks`: wide at the start, following, then close for
/// the last two seconds.
pub fn default_script(ticks: u32) -> Vec<Shot> {
    let shot = |tick, zoom| Shot {
        tick,
        zoom: Some(zoom),
        view: None,
        time: None,
    };
    let close = ticks.saturating_sub(240).max(240);
    vec![
        shot(0, 0.5),
        shot(180, 1.0),
        shot(close, 1.0),
        shot(close + 120, 2.2),
    ]
}
```

`direct` is a pure function of the tick, which `direct_camera` calls every frame with
the run's current tick. The ease is smoothstep, $3a^2 - 2a^3$, so a zoom starts and
ends without a jolt. `past` walks the shots backward from the tick, so `find_map`
returns the latest view and the latest time of day set at or before it; a shot that
only zooms leaves both as they were.

Without a shot list, the film gets a default made for the run's length, which the
referee gives by replaying the tape before the app starts. The tape is the one
`native_launch` has already loaded and checked against the course:

```rust
/// The film's settings: its shot list from a file, or one made for the run's
/// length, which the referee gives by replaying the tape.
fn film_settings(
    args: &Args,
    dir: &Path,
    track: &Track,
    tape: &Tape,
) -> Result<FilmSettings> {
    let (width, height) = args
        .size
        .split_once('x')
        .and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)))
        .filter(|&(w, h)| w > 0 && h > 0)
        .ok_or_else(|| format!("--size: WIDTHxHEIGHT, not {}", args.size))?;
    // A tape that neither finishes nor falls ends when the replay runs out of time.
    let end_tick = cc_sim::replay(track, tape, MAX_REPLAY_TICKS)?.1.ticks;
    let mut script: Vec<Shot> = match &args.shots {
        Some(path) => {
            let text = std::fs::read_to_string(path)
                .map_err(|e| format!("{}: {e}", path.display()))?;
            ron::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?
        }
        None => default_script(end_tick),
    };
    // `direct` reads the shots in order of their ticks.
    script.sort_by_key(|shot| shot.tick);
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    Ok(FilmSettings {
        dir: dir.to_path_buf(),
        fps: args.fps.clamp(1, 240),
        width,
        height,
        script,
    })
}
```

The repository has an example, for the bars course:

```ron
// A shot list for `cc-game --film` (Step 10): from each tick of the run on, the
// camera does this. A zoom is reached at its tick, eased from the zoom before it; a
// view (Side or FirstPerson) and a time of day (Morning, Noon, GoldenHour, Dusk) are
// cuts. For the bars golden run (1,507 ticks):
//
//   cargo run -p cc-game --release -- --course bars \
//       --tape crates/cc-sim/tests/golden/bars.golden.ron \
//       --film /tmp/bars --shots assets/films/bars.shots.ron
[
    (tick: 0, zoom: Some(0.45), time: Some(GoldenHour)),
    (tick: 240, zoom: Some(1.0)),
    (tick: 420, zoom: Some(1.6)),
    (tick: 560, view: Some(FirstPerson)),
    (tick: 1000, view: Some(Side), zoom: Some(1.2), time: Some(Dusk)),
    (tick: 1300, zoom: Some(2.4)),
]
```

```sh
cargo run -p cc-game --release -- --course bars \
    --tape crates/cc-sim/tests/golden/bars.golden.ron \
    --film /tmp/bars --fps 30 --shots assets/films/bars.shots.ron
```

```text
film: 432 frames at 30 fps in /tmp/bars
```

The run's 1,611 ticks fill 403 frames at four ticks each, and the one-second hold,
which starts with the frame in which the run finishes, brings the film to 432. Turning
the frames into a video is ffmpeg's job; at 1280 × 720 the 432 frames are 140 MB of PNG
and a 681 KB MP4 of 14.40 s:

```sh
ffmpeg -framerate 30 -i /tmp/bars/frame_%05d.png -c:v libx264 -pix_fmt yuv420p bars.mp4
```

![Six frames of the bars film: the wide opening at golden hour; three frames after the cut to first person (the lane ahead, the bars coming closer); the cut to dusk beside the lane; and the close-up at the finish gate.](../images/screens/ch22_film.png)

### How reproducible is a film?

The referee is reproducible to the bit. A film adds a renderer, a GPU and a PNG
encoder. When this chapter was written, two films of the training run at noon at
30 fps, made one after the other from the same tape and shot list, had 381 frames
each, and 379 of them were identical files. The other two differed by one pixel each,
with a channel difference of 23 and of 6 out of 255. Four films made the same way
during a later revision were identical, file for file. The state in every frame is
identical, because the clock is exact; the GPU's rasterization usually is too, but
nothing promises it. For a demo video the difference is invisible. For a test that
compared films, it would mean comparing pixels with a tolerance, not files.

The film of the rope course, 288 frames at 30 fps (9.6 s of video), takes about 2 s
of wall time with start-up, on a debug build. Of the 3,754 frames filmed for this
chapter, none was black.

## What Step 10 leaves out

Three items of the plan's Step 10 were not built, and each would have had to start
somewhere other than the game:

- **High and low paths.** A course with two routes needs a course model where pieces
  can overlap in x at different heights (the editor and the slicer assume one lane),
  a solver whose progress is not just x, and boards keyed by path, with a rule for
  which path a run took. The article listed the same three problems and decided
  nothing. The rule belongs to the primitives table before it belongs to any code.
- **A roller coaster on a spline.** A new mode (riding) and a new obstacle kind mean a
  new row and column of the primitives table, a test per cell, new golden files and a
  new bound for the solver's speed (rule 7: a coaster can move the center of mass
  faster than running). It is a Step 3-sized piece of work, not an extra.
- **Offline asset tools.** The plan allowed open-weight models as offline tools for
  preparing assets. Step 8 left nothing for them to do: the character is a program's
  output, built from `Params`. The directory `tools/` holds the book's tools only.

The article's wallpaper option was left out too; it is the time of day's sky, with an
image.

## How it was built

The time of day and the first-person camera came first, each a few dozen lines of view.
Their only interaction with the rest of the game was a run condition: Bevy 0.20 has
no `.and()` on conditions (its combinators are `and_then` and `and_eager`), and two
`run_if` calls say the same thing.

The film worked on its first run, which is mostly *Bevy Beyond Games*' doing: the
windowless app of Volume 1, Chapter 24, carried over almost line for line. Its only
problem was noise, an info line from Bevy for every saved frame; the film app logs
warnings only. The frames were checked by eye, and the shot list's cuts were where the
ticks said.

The slicer was written with its tests and the made-up block. All four tests passed on
the first run, and the solver test, which only printed the verdicts at first, printed
`[(1, None), (2, Some(1147)), (3, Some(868)), (4, None), (6, Some(305)), (8,
Some(242))]`. The `None` at 1:4 between two cleared scales looked like a bug in the
slicer. The probe of single steps showed it was a gap in the referee's rules, the
dead band above. The slicer was right to let the solver choose. When the arm reach
was later lowered from 1.0 m to 0.7 m (Chapter 20), the verdicts stayed the same; only
the search at 1:1, which had climbed the second roof and stopped at the foot of the
fifth (79.80 m), now stops at the foot of the second.

A real slice was meant to illustrate the chapter. The public Overpass server answered
that it was at capacity and asked automated clients to back off, and a mirror gave no
answer. The chapter's outputs use the made-up block, and the curl command above is for
a developer to run by hand.

Clippy asked for `rfind` instead of `filter(...).last()` in the shot list, and for
`as_chunks::<2>()` instead of `chunks_exact(2)` for the pairs of crossings, which gives
each pair as an array and reads better: `for &[enter, leave] in ...`.

## Looking back

The plan's first page made one claim: one deterministic simulator at 120 Hz can be the
referee for everything. Eleven steps later, this is what asks it:

- the game, in `FixedUpdate` (Chapter 7), and its predicted paths (Chapter 9);
- the golden tests, natively and in WebAssembly (Chapters 5 and 13);
- the ghost and every share link, replayed before they race (Chapter 13);
- the solver, its timing windows and the drum lane (Chapters 14 and 15);
- the editor's live verdict, "make it easier" and "suggest fixes" (Chapters 16
  and 17);
- every number in the Dojo and the Labs (Chapters 18 and 19);
- the character's pose, as a function of the state (Chapter 20);
- the server's ranking, its proofs and its audit, and the game's replay of the server's
  answers (Chapter 21);
- the slicer's choice of scale, the first-person camera's eyes, and every frame of a
  film (this chapter).

None of them disagree, because none of them computes physics of its own. And none of
them uses AI. Where the article used a model (suggestions, moderation, characters,
filming), this project used search, a word list, a program and a fixed clock. Each
replacement was a choice with costs; each is explained in its chapter.

The project's other lesson is the article's own top regret, decide the table of moves
and obstacles first. It held to the end. The slicer's first test found a band of step
heights that no cell of the table covers, and the right response was the one Chapter 2
prescribes: write it down, decide the cell, then code it.

## Common pitfalls

- **Guessing the scale.** Smaller is not always easier: a step can shrink into a band
  the rules can't climb. Let the solver judge each candidate.
- **Counting a corner twice.** A line through a polygon's corner crosses two edges
  there. Decide which side a point on the line belongs to, and use the same test for
  both edges.
- **Forgetting the credit.** OpenStreetMap data requires attribution where it is shown.
  Put it in the course's name, and in the file.
- **Real time in a film.** A clock that follows the wall makes a slow renderer drop
  ticks between frames. Advance it by exactly one frame's time.
- **Filming a window.** A covered or idle window can blank a frame. Render into an
  image.
- **Comparing films as files.** The state is exact; the pixels are nearly so. Compare
  with a tolerance.
- **Starting the film too soon.** The first frames render before the character's scene
  is spawned. Start the run once the rig exists.

## Summary

- `cc-slice` reads buildings from an Overpass answer, crosses them with a line (the
  crossing-number rule for each edge), merges a skyline with the tallest roof at each
  point, and builds a course that starts on the first roof.
- `cc-cli slice` builds the course at six scales and lets weighted A* judge each; the
  largest cleared scale is written, with the ODbL credit in the file and the name.
- The slicer found a dead band in the rules: steps between the jump's 0.9 m apex and the
  1.4 m shoulder can't be climbed. It is recorded for the primitives table, not patched.
- Four presets (morning, noon, golden hour, dusk) set the sun, the sky and the ambient
  light; noon is the old look. T cycles them.
- The first-person camera places the eyes from the referee's `shoulder` and center of
  mass, interpolated between ticks; C switches.
- `--film` renders a replay offscreen with a fixed clock and a shot list, one PNG per
  frame; films of the same run are identical or differ by a few pixels (once, one
  pixel in each of two frames out of 381).
- High and low paths, a roller coaster and offline asset tools were left out; each would
  begin in the primitives table or had nothing left to do.

## Exercises

1. Choose the line as well as the scale: try parallel lines a few meters apart across a
   block, and keep the one that clears at the largest scale.
   *Hint:* `slice` takes 0.07 s on the made-up block; a few dozen lines are cheap.
   Report the line with the course.
2. Close the dead band. Design a step-up move for corners between the apex and the
   shoulder, write its cells in the primitives table and their tests, then the rule.
   *Hint:* Chapter 2 first; then check whether any golden run changes, and if one does,
   say why before rewriting it.
3. Draw a sliced course's roofs down to the street, so they look like buildings and not
   floating blocks.
   *Hint:* a view change only: the referee's ground is already solid to the kill plane.
   Decide how the view knows a course is sliced without a new field the referee would
   fingerprint.
4. Add a fifth time of day, night, with a lamp on the runner's head.
   *Hint:* a `SpotLight` as a child of the head joint, found by `Bone::name` as the rig
   finds its joints; view only.
5. Film the ghost and the runner side by side, each with its own follow camera, into one
   image.
   *Hint:* two cameras rendering into the same image with different `Camera::viewport`s;
   the shot list could say which figure each one follows.
