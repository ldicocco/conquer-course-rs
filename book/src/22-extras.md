# Real Places, Time of Day and Film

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
{{#include ../../crates/cc-slice/src/lib.rs:input}}
```

```rust
{{#include ../../crates/cc-slice/src/lib.rs:read}}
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
{{#include ../../crates/cc-slice/src/lib.rs:profile}}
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
{{#include ../../crates/cc-slice/tests/slice.rs:profile_test}}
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
{{#include ../../crates/cc-slice/src/lib.rs:course}}
```

At a quarter of the real size, the block becomes five roofs from 0 to 25 m, the
tallest 0.75 m above the start and the lowest 0.75 m below it:

```rust
{{#include ../../crates/cc-slice/tests/slice.rs:course_test}}
```

### The referee chooses the scale

Which scale? A real street at 1:1 has gaps of 6 m and more between roofs, and steps of
several meters; the runner's jump carries about 6 m at full speed and lifts the feet
0.9 m. The article's answer was to shrink the course. The slicer doesn't guess how
much: it builds the course at six scales and asks the solver about each, with the
settings of the World Editor's live verdict.

```rust
{{#include ../../crates/cc-slice/src/lib.rs:slice}}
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
{{#include ../../crates/cc-game/src/sky.rs:presets}}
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
{{#include ../../crates/cc-game/src/sky.rs:apply}}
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
{{#include ../../crates/cc-game/src/view.rs:first_person}}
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
{{#include ../../crates/cc-game/src/main.rs:film_app}}
```

Two settings are not obvious. `ExitCondition::DontExit` is needed because by default
an app exits once it has no window left, which here would be at the first frame; the
film sends `AppExit` itself when it is done. `synchronous_pipeline_compilation` asks
the renderer to compile each pipeline before the frame that needs it instead of in the
background, so no frame is drawn with a mesh missing (on macOS, Bevy always compiles
them that way). The camera draws into an image instead of a window:

```rust
{{#include ../../crates/cc-game/src/film.rs:target}}
```

and each frame asks for that image as a numbered PNG. The run starts in the menu
phase, where nothing ticks, and moves to `Running` only after 30 warm-up frames (time
for the assets to load and the pipelines to compile) and once the runner is rigged, so
the film begins when the run begins: its first frame shows the state after the first
frame's ticks. After the run ends the film holds for a second, then waits until the
screenshots' observers have counted every file written before it exits:

```rust
{{#include ../../crates/cc-game/src/film.rs:shoot}}
```

### A shot list

A shot list says what the camera does, by tick of the run: a zoom reached at a tick and
eased from the zoom before it, and cuts to another view or time of day.

```rust
{{#include ../../crates/cc-game/src/film.rs:script}}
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
{{#include ../../crates/cc-game/src/main.rs:film_settings}}
```

The repository has an example, for the bars course:

```ron
{{#include ../../assets/films/bars.shots.ron}}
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
