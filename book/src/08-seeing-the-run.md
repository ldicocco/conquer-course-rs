# Seeing the Run

Chapter 7 connected the referee to Bevy's clock and the keyboard. The result was correct
and invisible: the replay tests ran entire courses without opening a window. This
chapter adds the part a player actually sees: the course as solid shapes, a runner
that leans and slides, motion that stays smooth whatever the frame rate, and a camera
that follows without swinging.

All of it lives in one file, `crates/cc-game/src/view.rs`, and all of it obeys the rule
of Chapter 7: the view reads the run and never writes it. The view is also deliberately
plain. The course is boxes, the runner is a capsule with a head, and the "animation" is
a lean and a squash. Proper rigged characters are Step 8 (Chapter 20). What Step 2
needs is a view that is *honest*, one that shows where the referee thinks the runner
is, and *smooth*, so that a 120 Hz simulation doesn't look like 120 Hz steps on a
screen that runs at 60 or 144.

**In this chapter you will learn:**

- how a lane in the simulator (x along the course, y up, no z) becomes a 3D scene, and
  which numbers are only for looks;
- how the runner is built as a small entity hierarchy, so that position and pose are
  written by different systems;
- how interpolation by the fixed clock's overstep gives smooth motion at any frame
  rate, and what it costs;
- how the pose follows the simulator's mode, and how exponential smoothing makes that
  independent of the frame rate;
- how the follow camera leads the runner and why it looks at a point tied to itself;
- how a screenshot review found that the sliding figure lay behind its own hitbox.

## From a lane to a scene

The simulator has no third dimension. A course is a list of pieces along x, with
heights in y (Chapter 3), and the body is a box `body_width` wide and `body_height`
tall. The view gives that lane depth, for the eye only. The constants at the top of
the file say so:

```rust
{{#include ../../crates/cc-game/src/view.rs:markers}}
```

`LANE_DEPTH` is how deep (in z) ground and walls are drawn, and `GROUND_DEPTH` is how
far below its top a ground box is drawn. In the simulator, ground is solid all the way
down to below the kill plane. Drawing it that deep would put a wall of green under every
platform. Three meters is enough to read as solid ground and leaves the pit visible.
`WALL_FRONT` came with Step 3's tall walls: walls stop just in front of the lane's
center, so a runner pressed against a 4 m face is not hidden behind it.

The same block declares the marker components. `PlayerView` marks the runner's root
entity, `Pose` the child that leans and crouches, and `FollowCamera` the camera.
(`Arms`, `RopeView` and `BallView` are Step 3's, for the figure's arms, ropes and
cannonballs. `Who`, `Figure` and `CourseView` are Step 4's: there are two figures since
then, the runner and the ghost, and the course can be replaced from the menu;
Chapter 13.) Bevy queries select entities by components, so markers are how systems
find "the runner" and "the camera". The `CameraTransform` alias is there for clippy; the
camera section explains it.

The plugin installs a sky color, ambient light and the systems:

```rust
{{#include ../../crates/cc-game/src/view.rs:plugin}}
```

Two startup systems build the camera, the light and the figures once. The course is
built in `Update` whenever `ActiveCourse` changes, which includes the first frame (a
resource that was just added counts as changed) and, since Step 4, every change of
course in the menu. Three update systems run every frame, chained so that they run in
order: place the figures, pose them, then move the camera to where the runner now is. Without the chain, the camera could follow last frame's
position, one frame of lag that shows up as jitter. The two systems outside the chain,
`swing_ropes` and `place_balls`, came with Step 3 (Chapters 11 and 12).

The camera and the sun:

```rust
{{#include ../../crates/cc-game/src/view.rs:spawn_scene}}
```

The camera is placed by `spawn_course`, so that it jumps to a new course's spawn: 11 m
in front of the lane (positive z), 2.6 m above the spawn and 3 m ahead of it, looking
slightly down at the lane. The directional light has shadows on,
coming from the upper left and slightly toward the camera so that shadows fall on the
ground in front of walls and beams, where the player can see them. A cascade shadow
configuration with a 60 m maximum distance keeps shadow resolution where the action is.
*Bevy Beyond Games*, Volume 1, Chapter 18 explains cameras, lights and cascades.

### The pieces

`spawn_course` turns the course's pieces into boxes, under one root entity that a
change of course despawns with everything below it (Chapter 13). It looks the course up
in
`ActiveCourse` (Chapter 7) and reads `Course`, not `Track`, because it needs to know
what each piece *is* (ground, wall or beam) to color it, while `Track` has only solid
boxes, which since Step 3 carry what touching them does but not what they are
(Chapter 10). The arms of the `match` after the beam draw Step 3's pieces:

```rust
{{#include ../../crates/cc-game/src/view.rs:pieces}}
```

Ground is green and walls are slate blue, both exactly as wide as the piece, so the
edges the runner falls from on screen are the edges the simulator uses. Ground is a box
from `top - GROUND_DEPTH` to `top`. In Step 2 walls were drawn the same way; since
Step 3 a small helper, `spawn_wall`, draws them from the pit's floor up to `top`, as
deep as `WALL_FRONT` allows. Low beams are orange, drawn at their real height and
thickness and a little deeper than the lane, so they read as a bar *across* the lane.
Each beam gets four gray posts outside the lane: pure decoration, since the simulator
knows nothing about them, and placed outside the lane so they never look like something
the runner could hit.

`spawn_box` is the main helper, a cuboid with a material at the right place. It takes
the box as the simulator's own `Aabb`, the type `Track` stored its solids in until
Step 3:

```rust
{{#include ../../crates/cc-game/src/view.rs:spawn_box}}
```

Its first version took the four coordinates as separate parameters, eight in all,
which clippy flags as too many. Passing one `Aabb` brought it down to five.

The pit is a dark plane just above the kill plane, so falling looks like falling into
something:

```rust
{{#include ../../crates/cc-game/src/view.rs:pit}}
```

The finish gate stands on whatever is under the finish line:

```rust
{{#include ../../crates/cc-game/src/view.rs:gate}}
```

The gate's floor is the highest top among the solids that span `finish_x`, computed from
the `Track`. On the training course the finish is on the lower ground at -2.5 m, after
the drop, and the gate stands there instead of floating at y = 0. The material is
slightly emissive, so the gate glows a little and stands out against the sky.

## The runner as a hierarchy

The placeholder runner is about as simple as a figure can be: a navy capsule for the
body, a red cylinder for the belt, a skin-colored sphere for the head, a red headband,
and a dark band for the eyes. Two details make it more than a capsule:

- It is 1.7 m tall, `body_height`, with the head's top at 1.70 m and the feet at 0, so
  the figure and the simulator's hitbox match when standing.
- The eye band is on the +x side of the head, so you can tell which way the runner
  faces.

Step 3 added a pair of raised arms, hidden unless the hands hold or reach. Step 4 made
the function build any figure from a palette, so the ghost is the same figure in one
see-through material (Chapter 13). The structure matters more than the shapes:

```rust
{{#include ../../crates/cc-game/src/view.rs:spawn_player}}
```

The root entity, with `Figure` (and, for the runner, `PlayerView`), has its origin at
the feet and is moved to the simulator's position every frame. Its only child, with `Pose`, also has its origin at
the feet and is rotated and scaled to show the runner's mode. The meshes are children of
`Pose`, positioned in the figure's own frame (the head at 1.55 m, and so on).

![A figure is a three-level hierarchy: place_figures writes the root's position, pose_figures writes the Pose child's rotation, scale and shift, and the meshes never move relative to Pose.](../images/ch08-runner.svg)

The split gives each system one transform to own. `place_figures` writes the root's
translation, `pose_figures` writes the pose's rotation, scale and translation, and
Bevy's transform propagation combines them. Because the pose pivots at the feet, a lean
tips the figure about the point where it touches the ground, as a person's would, and a
squash (scale in y below 1) makes the figure shorter from the top down, which reads as
crouching.

`children!` is Bevy's macro for spawning a hierarchy inline; *Bevy Beyond Games*,
Volume 1, Chapter 8 covers relationships and hierarchies. Each level carries a
`Visibility` so that visibility propagates down the tree.

## Smooth motion from a stepped world

The simulator advances in steps of 1/120 s. The screen refreshes at its own rate, 60 Hz
on many laptops, 120 or 144 on others, and not always steadily. If the view drew
`run.current` each frame, the runner would move in uneven jumps: at 60 fps, two ticks
per frame, 11.7 cm per frame at full speed; at 50 fps, sometimes two ticks and sometimes
three, so the runner would visibly stutter while moving at constant speed.

The standard fix is to draw a state *between* the last two ticks, weighted by how far
the clock has advanced past the last one:

```rust
{{#include ../../crates/cc-game/src/view.rs:place_player}}
```

`Time<Fixed>::overstep_fraction()` is the part of a timestep that the accumulator holds
after the fixed loop has run: 0 right after a tick, approaching 1 just before the next.
The runner is drawn at

$$p = p_{prev} + (p_{current} - p_{prev}) \cdot a, \qquad a = \frac{\text{overstep}}{\Delta t}$$

so its on-screen position advances continuously with real time, even when the number of
ticks per frame varies. *Bevy Beyond Games*, Volume 1, Chapter 9 introduces the
overstep, and Volume 2, Chapter 7 applies the same technique to Avian's physics step.

Interpolation has a price: the view is always up to one tick behind the simulation. What
you see at a given moment is a blend of the state 1/120 s ago and the current one, never
a state ahead of it. Extrapolating instead (drawing `current + velocity * overstep`)
would remove the lag, but it guesses, and at the moment a jump starts or the runner hits
a wall the guess is wrong and visibly snaps back. An 8.3 ms delay is below what a player
notices, while a snap is not, so the view interpolates.

Two details from Chapter 7 make the interpolation safe:

- A new run sets `prev = current` (in `Run::new`), so the first frame doesn't
  interpolate from wherever the previous run ended.
- When the run is over, `prev` is set to `current` (in Step 2 by `step_run` on every
  later tick, since Step 4 once on entering the `Ended` phase), so the runner doesn't
  keep sliding between its last two states.

Since Step 4, `states` returns the pair of states for either figure, the run's or the
ghost's, and a figure with no states (no ghost) is hidden. Only x and y are
interpolated. Everything else the view reads, such as the mode and the
facing, comes from `current`, because it is discrete: there is no "half airborne". The
pose smoothing below hides the moment a mode changes.

## A pose from the state

Step 8 will drive real animation clips from the simulator's state. Step 2 does the same
with three numbers: a lean angle, a vertical squash and, for slides, a forward shift.

```rust
{{#include ../../crates/cc-game/src/view.rs:pose_player}}
```

The table in the `match` is the whole "animation system" of Step 2. Step 3 added
rows for its modes, and draws a hanging body exactly at the simulator's angle, with no
smoothing, so that the hands stay on the hold (Chapter 11):

| Mode | Lean (rad) | Squash | Reads as |
|---|---|---|---|
| `Running` | -0.18 × speed fraction | 1.0 | leaning into the run, more when faster |
| `Airborne`, bracing | -0.1 | 0.78 | knees bent for landing |
| `Airborne` | -0.12 | 0.94 | a slight tuck |
| `Sliding` | 1.1 | 1.0 | lying back, feet first |
| `Stumbling` | -0.55 | 0.85 | pitched forward after a hard landing |

Negative angles tip the figure forward (toward +x when facing +x). Facing is a separate
rotation of π about y when the runner faces back, applied before the lean, so the lean
is always relative to the runner's own front.

The slide angle is chosen from the simulator's numbers. Lying back by 1.1 rad (63°) from
vertical, a 1.7 m figure reaches about $1.7 \cos(1.1) \approx 0.77$ m high, close to
`slide_height` of 0.8 m, the height the simulator uses for a sliding body. The figure
under a beam then looks like it fits, because in the simulator it does.

The forward shift was the newest line in Step 2's version of the function, added after a
screenshot showed a problem (see "How it was built"). The pose pivots at the feet, so
lying back moves the whole figure *behind* the feet, outside the hitbox the simulator
uses. Shifting the pose forward by 0.55 m while sliding moves the figure back over its
hitbox, with the feet leading.

The figure doesn't jump to its target pose. Each frame it moves part of the way:

```rust,ignore
let k = 1.0 - (-18.0 * time.delta_secs()).exp();
pose.rotation = pose.rotation.slerp(target, k);
```

This is exponential smoothing written to be independent of the frame rate. Moving a
fraction $k$ of the remaining distance each frame, with
$k = 1 - e^{-r \, \Delta t}$, leaves after $n$ frames a remaining fraction of

$$(1-k)^n = e^{-r \, n \, \Delta t} = e^{-r \, t},$$

which depends only on the elapsed time $t$, not on how many frames it took. A fixed
$k = 0.3$ per frame, by contrast, converges twice as fast at 120 fps as at 60. With
$r = 18$ per second the pose closes 95% of the gap in about 0.17 s ($\ln 20 / 18$), fast
enough to follow a jump, slow enough to hide the instant switch of a mode change.
Rotation uses `slerp` (spherical interpolation of quaternions), and scale and shift use
`lerp`.

![Mid-jump over the 0.7 m wall of the training course, with the debug view off: the figure leans forward slightly, the low beam waits ahead on the right, and the HUD shows the jump at 4.22 s.](../images/screens/ch08_wall_jump.png)

![Sliding under the low beam at 38.9 m: the figure lies back, feet first, across the white hitbox of the debug view (0.8 m tall), with the slide that started at 5.61 s at the top of the event list.](../images/screens/ch08_slide.png)

## A camera that follows

The camera is the last system in the chain:

```rust
{{#include ../../crates/cc-game/src/view.rs:follow_camera}}
```

It does three things:

1. **It leads the runner.** The target is 3 m ahead of the runner, so more of the course
   ahead is visible than behind. That is where the decisions are.
2. **It follows smoothly.** The camera moves toward its ideal position (11 m in front,
   2.6 m up) with the same frame-rate-independent smoothing as the pose, at a slower
   rate of 4 per second, a time constant of a quarter second. Steady running produces
   a steady offset, and a sudden change, such as a jump or a drop, is mostly caught up
   within half a second instead of jerking the view.
3. **It never swings.** The camera looks at a point at a fixed offset from *itself*
   (1.6 m below and 11 m behind its own position, which is the lane), not at the runner.
   Its orientation is therefore constant, and only its position moves. Looking at the
   runner directly would rotate the view every time the runner moved relative to the
   lagging camera, which on a side-scroller feels like the world tilting.

The camera's lag is visible in one situation: falling. After the 3.1 m drop near the
end of the training course, the camera catches up a little after the runner, so for a
moment the runner sits lower in the frame than usual.

![Falling from the 0.6 m step to the lower ground at -2.5 m, debug view off: the figure is squashed because DOWN is held (a brace), the edge of the step is on the left, and the camera, still catching up, shows the runner low in the frame.](../images/screens/ch08_brace.png)

The camera system's parameter type is long. It needs a mutable transform that is
provably not the runner's or the pose's, so the query excludes both:

```rust,ignore
// The first version of the parameter, before clippy's type_complexity warning:
mut camera: Single<
    &mut Transform,
    (With<FollowCamera>, Without<PlayerView>, Without<Pose>),
>,
```

The `Without` filters are needed because the same system reads the runner's transform,
and Bevy refuses to run a system whose queries could alias a mutable component. Clippy
called the type "very complex", and the `CameraTransform` alias in the markers block
gives it a name. Step 4 added `Without<Figure>`, because the pose and placement systems
now query every figure, and keeping `Without<PlayerView>` turned out to matter
(Chapter 13 tells how). *Bevy Beyond Games*, Volume 1, Chapter 3 explains disjoint
queries.
Volume 3, Chapter 4 builds full inspection cameras with orbit and zoom, which this
game doesn't need yet.

## How it was built

`view.rs` was written in one pass while Bevy compiled in the background (Chapter 7),
from a short list of decisions: draw the lane as boxes, keep the runner a hierarchy so
that position and pose are separate, interpolate by overstep, and make every smoothing
frame-rate independent. It compiled with the rest of the crate after the single
`variants()` error, and the first window showed the course, the runner and the camera
working.

The review that mattered was visual. The first unattended runs took screenshots of the
training course on the approach to the first gap (tick 330) and mid-slide (tick 690),
and the screenshots were
looked at before anything else was done. The slide screenshot showed the problem
described above: the figure lying back *behind* the white hitbox of the debug view, with
its head poking out
behind the near end of the beam. The simulator was right, as
the hitbox fitting under the beam showed. The picture was wrong.

The first version of `pose_player` had no shift:

```rust,ignore
// The first version: the figure pivots at the feet, so lying back moves it
// behind the hitbox.
let (lean, crouch) = match s.mode {
    Mode::Running => (-0.18 * speed, 1.0),
    // ...
    Mode::Sliding { .. } => (1.1, 1.0),
    // ...
};
let target = Quat::from_rotation_y(facing) * Quat::from_rotation_z(lean);
let k = 1.0 - (-18.0 * time.delta_secs()).exp();
pose.rotation = pose.rotation.slerp(target, k);
pose.scale = pose.scale.lerp(Vec3::new(1.0, crouch, 1.0), k);
```

The fix added the `shift` value and one more `lerp` on the pose's translation. The next
slide screenshot showed the figure over its hitbox, feet first, which is the
`ch08_slide.png` image in this chapter. A unit test could not have caught this. Nothing
was numerically wrong, the view just didn't show what the numbers said, and looking at
the picture was the test.

The second finding was clippy's. The determinism lint flagged the two `exp` calls (the
pose and the camera smoothing), and clippy's `type_complexity` lint flagged the camera
query. The first led to the documented crate-level allow of Chapter 7, the second to the
`CameraTransform` alias. Both changes left behavior untouched, and the replay tests and
window hashes stayed the same.

## Common pitfalls

- **Drawing `current` directly.** It looks fine at exactly 120 fps and stutters at every
  other frame rate. Interpolate between `prev` and `current` by the overstep fraction.
- **Forgetting `prev = current` on restart.** The runner would glide from the finish
  back to the start in the first frame of a new run.
- **Smoothing by a fixed fraction per frame.** `lerp(target, 0.2)` each frame converges
  at a speed that depends on the frame rate. Use $1 - e^{-r \Delta t}$.
- **Pivoting a lying pose at the feet without a shift.** The figure leaves its hitbox.
  Always compare the figure with the hitbox (Chapter 9's debug view draws it).
- **Pointing the camera at the runner.** With a lagging camera this rotates the view.
  Look at a point fixed relative to the camera.

## Summary

- The view reads `ActiveCourse` and `Run` and writes only transforms (and, since
  Step 3, the arms' visibility); it never feeds back into the simulation.
- The lane gets depth for the eye only (`LANE_DEPTH`, `GROUND_DEPTH`). Piece widths and
  heights are the simulator's, so on-screen edges are the referee's edges.
- The runner is a hierarchy: the root carries the interpolated position, the `Pose`
  child the lean, squash and slide shift, and the meshes are fixed relative to it.
- `place_figures` interpolates x and y between `prev` and `current` by
  `Time<Fixed>::overstep_fraction()`, trading one tick of latency for smooth motion at
  any frame rate.
- Pose and camera use exponential smoothing with $k = 1 - e^{-r \Delta t}$, which
  converges in the same time at every frame rate.
- The camera leads the runner by 3 m, follows with a time constant of a quarter second
  (mostly caught up within half a second), and keeps a fixed orientation by looking at
  a point tied to itself.
- A screenshot review, not a test, found that the sliding figure lay behind its hitbox.

## Exercises

1. Replace the interpolation in `place_figures` with extrapolation
   (`current + velocity * overstep`) and replay the training tape. Where does the
   runner visibly snap?
   *Hint:* look at the frames around the wall jump and the landing after the drop, when
   the velocity changes abruptly.
2. Make the pose depend on vertical speed in the air: lean back while rising and forward
   while falling.
   *Hint:* `run.current.vy` is available; keep the smoothing so the change of sign at
   the apex doesn't flip the figure.
3. Add a vertical dead zone to the camera so it follows small jumps less and big drops
   fully.
   *Hint:* smooth x and y separately, with a different target for y that only moves when
   the runner leaves a band around it.
4. Draw the distance markers of the course (a short post every 10 m outside the lane) in
   `spawn_course`.
   *Hint:* iterate from the spawn to `finish_x` and place thin cuboids at
   z = `LANE_DEPTH` / 2 + 0.3, like the beam posts.

