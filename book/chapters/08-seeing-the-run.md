# Chapter 8 · Seeing the Run

Chapter 7 connected the referee to Bevy's clock and the keyboard. The result was correct
and invisible: the replay tests ran entire courses without opening a window. This
chapter adds the part a player actually sees: the course as solid shapes, a runner
that leans and slides, motion that stays smooth whatever the frame rate, and a camera
that follows without swinging.

All of it lived in one file, `crates/cc-game/src/view.rs`, and all of it obeys the rule
of Chapter 7: the view reads the run and never writes it. The view is also deliberately
plain. The course is boxes, the runner is a capsule with a head, and the "animation" is
a lean and a squash. Proper rigged characters are Step 8 (Chapter 20), which moved the
figure out of `view.rs`; this chapter shows the placeholder as it was. What Step 2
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
/// Lane depth (z) of ground and walls, m. Only for looks: the simulator has no z.
const LANE_DEPTH: f32 = 3.0;
/// How far ground boxes are drawn below their top, m.
const GROUND_DEPTH: f32 = 3.0;
/// Walls reach only this far toward the camera (z), m: just in front of the runner.
/// The camera looks from ahead of the runner, so a wall as deep as the ground would
/// hide a runner standing against its face (Step 3's tall walls did).
const WALL_FRONT: f32 = 0.2;

/// Whose figure it is (Step 4): the live runner or the ghost.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Who {
    Runner,
    Ghost,
}

/// A figure's root, at the feet, interpolated between ticks.
#[derive(Component)]
pub struct Figure(pub Who);

/// The runner's root: the camera and the debug view follow it.
#[derive(Component)]
pub struct PlayerView;

#[derive(Component)]
pub struct FollowCamera;

/// The scene's directional light: `sky.rs` sets it for the time of day (Step 10).
#[derive(Component)]
pub struct Sun;

/// The root of one piece of the course, by its index in `Course::pieces` (Step 6: the
/// editor picks and drags it).
#[derive(Component)]
pub struct PieceView(pub usize);

/// The root of everything drawn for the course; replaced when the course changes.
#[derive(Component)]
struct CourseView;

/// A rope's pivot at its anchor; `hold` is its index in `Track::holds`, `drawn` the
/// angle it is drawn at.
#[derive(Component)]
struct RopeView {
    hold: u16,
    drawn: f32,
}

/// One sphere of the pool that draws cannonballs.
#[derive(Component)]
struct BallView(usize);

/// More balls than any course has in flight at once.
const BALL_POOL: usize = 32;

/// The camera's transform, kept apart from the runner's.
type CameraTransform<'w, 's> = Single<
    'w,
    's,
    &'static mut Transform,
    (With<FollowCamera>, Without<PlayerView>, Without<Figure>),
>;
```

`LANE_DEPTH` is how deep (in z) ground and walls are drawn, and `GROUND_DEPTH` is how
far below its top a ground box is drawn. In the simulator, ground is solid all the way
down to below the kill plane. Drawing it that deep would put a wall of green under every
platform. Three meters is enough to read as solid ground and leaves the pit visible.
`WALL_FRONT` came with Step 3's tall walls: walls stop just in front of the lane's
center, so a runner pressed against a 4 m face is not hidden behind it.

The same block declares the marker components. `PlayerView` marks the runner's root
entity and `FollowCamera` the camera. Until Step 8, `Pose` marked the child that leaned
and crouched, and `Arms` (Step 3's) the figure's arms; the rigged character that
replaced them has markers of its own (Chapter 20). The others came with later steps:
`RopeView`, `BallView` and its pool size `BALL_POOL` with Step 3, for ropes and
cannonballs (Chapters 11 and 12); `Who`, `Figure` and `CourseView` with Step 4, since
there are two figures, the runner and the ghost, and the course can be replaced from
the menu (Chapter 13); `PieceView` with Step 6, for the editor (Chapter 16); and `Sun`
with Step 10, for the time of day (Chapter 22). Bevy queries select entities by
components, so markers are how systems find "the runner" and "the camera". The
`CameraTransform` alias is there for clippy; the camera section explains it.

The plugin installs a sky color, ambient light (both of which Step 10's `sky.rs`
changes with the time of day) and the systems:

```rust
pub struct ViewPlugin;

impl Plugin for ViewPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(ClearColor(Color::srgb(0.62, 0.78, 0.92)))
            .init_resource::<CameraZoom>()
            .init_resource::<CameraMode>()
            .insert_resource(GlobalAmbientLight {
                brightness: 600.0,
                ..default()
            })
            .add_systems(Startup, spawn_scene)
            .add_systems(
                Update,
                spawn_course.run_if(resource_changed::<ActiveCourse>),
            )
            .add_systems(PreUpdate, toggle_camera.after(ReadKeys))
            .add_systems(
                Update,
                (
                    place_figures,
                    // The editor moves the camera itself (Step 6).
                    follow_camera
                        .run_if(not(in_state(Phase::Edit)))
                        .run_if(resource_equals(CameraMode::Side)),
                    // Step 10: or at the runner's eyes.
                    first_person
                        .run_if(not(in_state(Phase::Edit)))
                        .run_if(resource_equals(CameraMode::FirstPerson)),
                    lens.run_if(resource_changed::<CameraMode>),
                )
                    .chain(),
            )
            .add_systems(Update, (swing_ropes, place_balls));
    }
}
```

A startup system builds the camera and the light once; until Step 8 a second one built
the figures, which `CharacterPlugin` spawns now (Chapter 20). The course is built in
`Update` whenever `ActiveCourse` changes, which includes the first frame (a resource
that was just added counts as changed) and, since Step 4, every change of course, in
the menu or (since Step 6) in the editor. The update systems that move things run every
frame, chained so that they run in order: place the figures, then move the camera to
where the runner now is. Without the chain, the camera could follow last frame's
position, one frame of lag that shows up as jitter. Until Step 8 the chain had a pose
system between the two; the character's animation now runs after `place_figures`
(Chapter 20). Since Step 10 the camera is one of two systems, `follow_camera` beside
the lane or `first_person` at the runner's eyes, chosen by the `CameraMode` resource
that C toggles (`toggle_camera`, in `PreUpdate`), and `lens` sets the field of view
when the mode changes (Chapter 22). Neither runs in the editor, which moves the camera
itself (Chapter 16). The two systems outside the chain, `swing_ropes` and
`place_balls`, came with Step 3 (Chapters 11 and 12).

The camera and the sun:

```rust
fn spawn_scene(mut commands: Commands) {
    // Placed by `spawn_course`, at the course's spawn.
    commands.spawn((FollowCamera, Camera3d::default()));
    commands.spawn((
        Sun,
        DirectionalLight {
            illuminance: 9_000.0,
            shadow_maps_enabled: true,
            ..default()
        },
        // Sun from the upper left, slightly toward the camera, so shadows fall on the
        // ground in front of the walls.
        Transform::from_xyz(-4.0, 10.0, 6.0).looking_at(Vec3::ZERO, Vec3::Y),
        CascadeShadowConfigBuilder {
            maximum_distance: 60.0,
            ..default()
        }
        .build(),
    ));
}
```

The camera is placed by `spawn_course`, so that it jumps to a new course's spawn: 11 m
in front of the lane (positive z), 2.6 m above the spawn and 3 m ahead of it, looking
slightly down at the lane. The directional light has shadows on, coming from the upper
left and slightly toward the camera so that shadows fall on the ground in front of walls
and beams, where the player can see them. A cascade shadow configuration with a 60 m
maximum distance keeps shadow resolution where the action is. *Bevy Beyond Games*,
Volume 1, Chapter 18 explains cameras and lights, and Volume 3, Chapter 13 covers shadow
cascades.

### The pieces

`spawn_course` turns the course's pieces into boxes, under one root entity that a
change of course despawns with everything below it (Chapter 13); the work is done by
`build_course`, which it calls. It looks the course up in `ActiveCourse` (Chapter 7)
and reads `Course`, not `Track`, because it needs to know what each piece *is* (ground,
wall or beam) to color it, while `Track` has only solid boxes, which since Step 3 carry
what touching them does but not what they are (Chapter 10). Since Step 6 each piece
also has a root of its own, a `PieceView` with the piece's index, which the editor
picks and drags (Chapter 16). The arms of the `match` after the beam draw Step 3's
pieces, and `holds` numbers ropes the way `Track::holds` does (Chapter 11):

```rust
// Holds are numbered in the order of the pieces, as `Track::holds` numbers them.
let mut holds = 0u16;
// Walls are drawn down to the pit's floor (they are solid all the way down).
let pit = active.course.kill_y + 0.5;
for (index, piece) in active.course.pieces.iter().enumerate() {
    // Each piece under a root of its own: the editor picks and drags it (Step 6).
    let root = (
        PieceView(index),
        Transform::default(),
        Visibility::default(),
    );
    commands.spawn(root).with_children(|commands| match *piece {
        Piece::Ground { x0, x1, top } => {
            let y0 = top - GROUND_DEPTH;
            let solid = Aabb {
                x0,
                x1,
                y0,
                y1: top,
            };
            spawn_box(commands, meshes, ground.clone(), solid, LANE_DEPTH);
        }
        Piece::Wall { x0, x1, top } => {
            let material = wall.clone();
            spawn_wall(commands, meshes, material, (x0, x1), top, pit);
        }
        Piece::LowBeam {
            x0,
            x1,
            bottom,
            thickness,
        } => {
            let (y0, y1) = (bottom, bottom + thickness);
            let solid = Aabb { x0, x1, y0, y1 };
            spawn_box(commands, meshes, beam.clone(), solid, LANE_DEPTH + 0.6);
            // Posts at both ends, behind and in front of the lane: decoration only.
            for x in [x0 + 0.1, x1 - 0.1] {
                for z in [-(LANE_DEPTH * 0.5 + 0.2), LANE_DEPTH * 0.5 + 0.2] {
                    commands.spawn((
                        Mesh3d(meshes.add(Cuboid::new(
                            0.15,
                            bottom + thickness + 3.0,
                            0.15,
                        ))),
                        MeshMaterial3d(post.clone()),
                        Transform::from_xyz(x, (bottom + thickness - 3.0) * 0.5, z),
                    ));
                }
            }
        }
        Piece::WarpedWall { x0, x1, top } => {
            let material = warped.clone();
            spawn_wall(commands, meshes, material, (x0, x1), top, pit);
            // A pale lip along the top of the face: what the hands grab.
            let material = lip_color.clone();
            let lip = (x0 - 0.03, x0 + 0.12);
            spawn_wall(commands, meshes, material, lip, top + 0.02, top - 0.1);
        }
        Piece::Bars {
            x0,
            y,
            spacing,
            count,
        } => {
            let x1 = x0 + spacing * f32::from(count.saturating_sub(1));
            for i in 0..count {
                commands.spawn((
                    Mesh3d(meshes.add(Cylinder::new(0.06, LANE_DEPTH + 0.4))),
                    MeshMaterial3d(metal.clone()),
                    Transform::from_xyz(x0 + spacing * f32::from(i), y, 0.0)
                        .with_rotation(Quat::from_rotation_x(FRAC_PI_2)),
                ));
            }
            holds += count;
            // Side rails and four posts: decoration only.
            for z in [-(LANE_DEPTH * 0.5 + 0.2), LANE_DEPTH * 0.5 + 0.2] {
                let rail = Aabb {
                    x0: x0 - 0.3,
                    x1: x1 + 0.3,
                    y0: y - 0.04,
                    y1: y + 0.04,
                };
                let (cx, cy) = ((rail.x0 + rail.x1) * 0.5, y);
                commands.spawn((
                    Mesh3d(meshes.add(Cuboid::new(rail.x1 - rail.x0, 0.08, 0.08))),
                    MeshMaterial3d(post.clone()),
                    Transform::from_xyz(cx, cy, z),
                ));
                for x in [x0 - 0.3, x1 + 0.3] {
                    commands.spawn((
                        Mesh3d(meshes.add(Cuboid::new(0.12, 6.0, 0.12))),
                        MeshMaterial3d(post.clone()),
                        Transform::from_xyz(x, y - 3.0, z),
                    ));
                }
            }
        }
        Piece::Rope { x, top, length } => {
            // A beam across the lane to hang the rope from, and the rope itself
            // on a pivot at the anchor, so it can swing.
            commands.spawn((
                Mesh3d(meshes.add(Cuboid::new(0.2, 0.2, LANE_DEPTH + 0.6))),
                MeshMaterial3d(post.clone()),
                Transform::from_xyz(x, top + 0.1, 0.0),
            ));
            commands.spawn((
                RopeView {
                    hold: holds,
                    drawn: 0.0,
                },
                Transform::from_xyz(x, top, 0.0),
                Visibility::default(),
                children![(
                    Mesh3d(meshes.add(Cylinder::new(0.03, length))),
                    MeshMaterial3d(rope_color.clone()),
                    Transform::from_xyz(0.0, -length * 0.5, 0.0),
                )],
            ));
            holds += 1;
        }
        Piece::Trampoline { x0, x1, top, .. } => {
            let frame = Aabb {
                x0,
                x1,
                y0: top - GROUND_DEPTH,
                y1: top - 0.06,
            };
            spawn_box(commands, meshes, post.clone(), frame, LANE_DEPTH);
            let bed = Aabb {
                x0: x0 + 0.05,
                x1: x1 - 0.05,
                y0: top - 0.06,
                y1: top,
            };
            spawn_box(commands, meshes, bed_color.clone(), bed, LANE_DEPTH);
        }
        Piece::Cannon { x, y, radius, .. } => {
            // Beside the lane, pointing at the start; the balls fly in the lane.
            let z = -(LANE_DEPTH * 0.5 + 0.6);
            commands.spawn((
                Mesh3d(meshes.add(Cylinder::new(radius * 1.4, 1.4))),
                MeshMaterial3d(cannon_color.clone()),
                Transform::from_xyz(x + 0.3, y, z)
                    .with_rotation(Quat::from_rotation_z(FRAC_PI_2)),
            ));
            commands.spawn((
                Mesh3d(meshes.add(Cuboid::new(0.6, y.max(0.2), 0.6))),
                MeshMaterial3d(post.clone()),
                Transform::from_xyz(x + 0.5, y * 0.5 - 0.1, z),
            ));
        } // ANCHOR_END: pieces_step3
    });
}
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
/// A box covering `solid` in the lane, `depth` deep across it.
fn spawn_box(
    commands: &mut ChildSpawnerCommands,
    meshes: &mut Assets<Mesh>,
    material: Handle<StandardMaterial>,
    solid: Aabb,
    depth: f32,
) {
    let Aabb { x0, x1, y0, y1 } = solid;
    commands.spawn((
        Mesh3d(meshes.add(Cuboid::new(x1 - x0, y1 - y0, depth))),
        MeshMaterial3d(material),
        Transform::from_xyz((x0 + x1) * 0.5, (y0 + y1) * 0.5, 0.0),
    ));
}
```

Its first version took the four coordinates as separate parameters, eight in all,
which clippy flags as too many. Passing one `Aabb` brought it down to five.

The pit is a dark plane just above the kill plane, so falling looks like falling into
something:

```rust
// The pit: a dark floor just above the kill plane.
let first = active.course.spawn.0 - 20.0;
let last = active.course.finish_x + 40.0;
commands.spawn((
    Mesh3d(meshes.add(Plane3d::default().mesh().size(last - first, 30.0))),
    MeshMaterial3d(materials.add(Color::srgb(0.18, 0.2, 0.24))),
    Transform::from_xyz((first + last) * 0.5, active.course.kill_y + 0.5, 0.0),
));
```

The finish gate stands on whatever is under the finish line:

```rust
// The finish gate.
let gate = materials.add(StandardMaterial {
    base_color: Color::srgb(0.98, 0.82, 0.2),
    emissive: LinearRgba::rgb(0.6, 0.45, 0.0),
    ..default()
});
let fx = active.course.finish_x;
let floor = active
    .track
    .solids
    .iter()
    .filter(|s| s.x0 <= fx && s.x1 >= fx)
    .map(|s| s.y1)
    .reduce(f32::max)
    .unwrap_or(0.0);
for z in [-LANE_DEPTH * 0.5, LANE_DEPTH * 0.5] {
    commands.spawn((
        Mesh3d(meshes.add(Cylinder::new(0.08, 3.0))),
        MeshMaterial3d(gate.clone()),
        Transform::from_xyz(fx, floor + 1.5, z),
    ));
}
commands.spawn((
    Mesh3d(meshes.add(Cuboid::new(0.15, 0.35, LANE_DEPTH))),
    MeshMaterial3d(gate),
    Transform::from_xyz(fx, floor + 2.9, 0.0),
));
```

The gate's floor is the highest top among the solids that span `finish_x`, computed from
the `Track`, or 0 if no solid does. `reduce(f32::max)` starts from the first top it
finds rather than from 0, so a floor below zero is found too: on the training course
the finish is on the lower ground at -2.5 m, after the drop, and the gate stands there
instead of floating at y = 0. The material is slightly emissive, so the gate glows a
little and stands out against the sky.

## The runner as a hierarchy

The placeholder runner is about as simple as a figure can be: a navy capsule for the
body, a red cylinder for the belt, a skin-colored sphere for the head, a red headband,
and a dark band for the eyes. Two details make it more than a capsule:

- It is 1.7 m tall, `body_height`, with the head's top at 1.70 m and the feet at 0, so
  the figure and the simulator's hitbox match when standing.
- The eye band is on the +x side of the head, so you can tell which way the runner
  faces.

Step 3 added a pair of raised arms, hidden unless the hands hold or reach; they were
1 m long, the arm reach of the time, which Chapter 20 lowered to 0.7 m. Step 4 made
the function build any figure from a palette, so the ghost is the same figure in one
see-through material (Chapter 13). Step 8 replaced the whole figure with a rigged
character posed by clips (Chapter 20); the listing below is its last version, from
`view.rs` as of Step 7. The structure matters more than the shapes, and the rigged
character keeps it:

```rust
/// The figure's colors: navy gi, red belt and headband, skin, dark eyes.
struct Palette {
    gi: Handle<StandardMaterial>,
    red: Handle<StandardMaterial>,
    skin: Handle<StandardMaterial>,
    dark: Handle<StandardMaterial>,
}

/// Two figures: the runner, and the ghost in one pale, see-through material.
fn spawn_figures(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let runner = Palette {
        gi: materials.add(Color::srgb(0.12, 0.17, 0.38)),
        red: materials.add(Color::srgb(0.85, 0.12, 0.12)),
        skin: materials.add(Color::srgb(0.93, 0.76, 0.62)),
        dark: materials.add(Color::srgb(0.05, 0.05, 0.06)),
    };
    let glass = materials.add(StandardMaterial {
        base_color: Color::srgba(0.8, 0.9, 1.0, 0.35),
        alpha_mode: AlphaMode::Blend,
        unlit: true,
        ..default()
    });
    let ghost = Palette {
        gi: glass.clone(),
        red: glass.clone(),
        skin: glass.clone(),
        dark: glass,
    };
    let runner = spawn_figure(&mut commands, &mut meshes, runner, Who::Runner, ());
    commands
        .entity(runner)
        .insert((Name::new("Runner"), PlayerView));
    // A ghost casts no shadow.
    let ghost = spawn_figure(
        &mut commands,
        &mut meshes,
        ghost,
        Who::Ghost,
        NotShadowCaster,
    );
    commands.entity(ghost).insert(Name::new("Ghost"));
}

/// A placeholder figure, 1.7 m tall. Proper rigged characters come in Step 8.
/// `extra` goes on every mesh of it.
fn spawn_figure(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    palette: Palette,
    who: Who,
    extra: impl Bundle + Clone,
) -> Entity {
    let Palette {
        gi,
        red,
        skin,
        dark,
    } = palette;
    commands
        .spawn((
            Figure(who),
            Transform::default(),
            Visibility::Hidden,
            children![(
                Pose(who),
                Transform::default(),
                Visibility::default(),
                children![
                    // Body: capsule from 0.07 to 1.43 m.
                    (
                        Mesh3d(meshes.add(Capsule3d::new(0.18, 1.0))),
                        MeshMaterial3d(gi.clone()),
                        Transform::from_xyz(0.0, 0.75, 0.0),
                        extra.clone(),
                    ),
                    (
                        Mesh3d(meshes.add(Cylinder::new(0.19, 0.07))),
                        MeshMaterial3d(red.clone()),
                        Transform::from_xyz(0.0, 0.85, 0.0),
                        extra.clone(),
                    ),
                    // Head: top at 1.70 m.
                    (
                        Mesh3d(meshes.add(Sphere::new(0.15))),
                        MeshMaterial3d(skin),
                        Transform::from_xyz(0.0, 1.55, 0.0),
                        extra.clone(),
                    ),
                    (
                        Mesh3d(meshes.add(Cylinder::new(0.155, 0.05))),
                        MeshMaterial3d(red),
                        Transform::from_xyz(0.0, 1.62, 0.0),
                        extra.clone(),
                    ),
                    // Eyes: a dark band on the face, which shows where the runner
                    // looks.
                    (
                        Mesh3d(meshes.add(Cuboid::new(0.04, 0.04, 0.16))),
                        MeshMaterial3d(dark),
                        Transform::from_xyz(0.14, 1.56, 0.0),
                        extra.clone(),
                    ),
                    // Arms raised from the shoulders (1.4 m) to the hands (2.4 m):
                    // shown while hanging, climbing or running up a wall.
                    (
                        Arms(who),
                        Mesh3d(meshes.add(Capsule3d::new(0.05, 0.9))),
                        MeshMaterial3d(gi),
                        Transform::from_xyz(0.0, 1.9, 0.0),
                        extra.clone(),
                        Visibility::Hidden,
                    ),
                ],
            )],
        ))
        .id()
}
```

The root entity, with `Figure` (and, for the runner, `PlayerView`), has its origin at
the feet and is moved to the simulator's position every frame. Its only child, with
`Pose`, also has its origin at the feet and is rotated and scaled to show the runner's
mode. The meshes are children of `Pose`, positioned in the figure's own frame (the head
at 1.55 m, and so on).

![The placeholder figure of Steps 2 to 7 is a three-level hierarchy: place_figures writes the root's position, pose_figures writes the Pose child's rotation, scale and shift, and the meshes never move relative to Pose.](../images/ch08-runner.svg)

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
/// The states before and after the last tick of a figure; `None` if there is no
/// ghost.
pub(crate) fn states<'a>(
    who: Who,
    run: &'a Run,
    ghost: &'a Ghost,
) -> Option<[&'a SimState; 2]> {
    match who {
        Who::Runner => Some([&run.prev, &run.current]),
        Who::Ghost => ghost.0.as_ref().map(|g| [&g.prev, &g.current]),
    }
}

/// Draw each figure between its last two ticks, by the fixed clock's overstep: smooth
/// motion at any frame rate from a 120 Hz simulation.
pub(crate) fn place_figures(
    run: Res<Run>,
    ghost: Res<Ghost>,
    fixed: Res<Time<Fixed>>,
    mut figures: Query<(&Figure, &mut Transform, &mut Visibility)>,
) {
    let a = fixed.overstep_fraction();
    for (&Figure(who), mut transform, mut visibility) in &mut figures {
        let Some([p, c]) = states(who, &run, &ghost) else {
            *visibility = Visibility::Hidden;
            continue;
        };
        *visibility = Visibility::Inherited;
        transform.translation =
            Vec3::new(p.x + (c.x - p.x) * a, p.y + (c.y - p.y) * a, 0.0);
    }
}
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
interpolated. Everything else the view reads, such as the mode and the facing, comes
from `current`, because it is discrete: there is no "half airborne". The pose
smoothing below hides the moment a mode changes.

## A pose from the state

Step 8 drives real animation clips from the simulator's state (Chapter 20). Steps 2 to 7
did the same with three numbers: a lean angle, a vertical squash and, for slides, a
forward shift. This is the system as it was before Step 8 replaced it:

```rust
/// Lean, crouch, slide and hang: a stand-in for animation (Step 8), driven by the
/// state.
fn pose_figures(
    run: Res<Run>,
    ghost: Res<Ghost>,
    active: Res<ActiveCourse>,
    time: Res<Time>,
    fixed: Res<Time<Fixed>>,
    mut poses: Query<(&Pose, &mut Transform), Without<Figure>>,
    mut arms: Query<(&Arms, &mut Visibility)>,
) {
    let p = &active.track.params;
    for (&Arms(who), mut visibility) in &mut arms {
        let Some([_, s]) = states(who, &run, &ghost) else {
            continue;
        };
        *visibility = if matches!(
            s.mode,
            Mode::Hanging { .. } | Mode::Ledge { .. } | Mode::WallRun
        ) {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
    }
    for (&Pose(who), mut pose) in &mut poses {
        let Some([before, s]) = states(who, &run, &ghost) else {
            continue;
        };
        let facing = if s.facing < 0 {
            std::f32::consts::PI
        } else {
            0.0
        };
        // Hanging: the figure lies on the line from the feet to the hands, at the
        // simulator's angle, drawn exactly (no smoothing) so the hands stay on the
        // hold.
        if let Mode::Hanging { angle, .. } = s.mode {
            let a = match before.mode {
                Mode::Hanging { angle: was, .. } => {
                    was + (angle - was) * fixed.overstep_fraction()
                }
                _ => angle,
            };
            pose.rotation = Quat::from_rotation_z(a) * Quat::from_rotation_y(facing);
            pose.scale = Vec3::ONE;
            pose.translation = Vec3::ZERO;
            continue;
        }
        // Angles about z; positive leans back (toward -x when facing +x).
        let speed = (s.vx.abs() / p.run_speed).min(1.0);
        // While sliding the figure lies feet first: shift it forward over the hitbox.
        let shift = if matches!(s.mode, Mode::Sliding { .. }) {
            0.55 * f32::from(s.facing)
        } else {
            0.0
        };
        let (lean, crouch) = match s.mode {
            Mode::Running => (-0.18 * speed, 1.0),
            Mode::Airborne if s.bracing => (-0.1, 0.78),
            Mode::Airborne => (-0.12, 0.94),
            // Lying back so the figure is about slide_height tall.
            Mode::Sliding { .. } => (1.1, 1.0),
            Mode::Stumbling { .. } => (-0.55, 0.85),
            // Leaning into the wall, arms up.
            Mode::WallRun => (-0.2, 1.0),
            Mode::Ledge { .. } => (-0.08, 1.0),
            Mode::Hanging { .. } | Mode::Fallen | Mode::Finished => (0.0, 1.0),
        };
        let target = Quat::from_rotation_y(facing) * Quat::from_rotation_z(lean);
        let k = 1.0 - (-18.0 * time.delta_secs()).exp();
        pose.rotation = pose.rotation.slerp(target, k);
        pose.scale = pose.scale.lerp(Vec3::new(1.0, crouch, 1.0), k);
        pose.translation = pose.translation.lerp(Vec3::new(shift, 0.0, 0.0), k);
    }
}
```

The table in the `match` is the whole "animation system" of Step 2. Step 3 added
rows for its modes, and drew a hanging body exactly at the simulator's angle, with no
smoothing, so that the hands stayed on the hold (Chapter 11). Step 2's rows, besides
the neutral pose of `Fallen` and `Finished`, were:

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

```rust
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

![Mid-jump over the 0.7 m wall of the training course, with the debug view off: the runner tucks its legs over the wall, the low beam waits ahead on the right, and the HUD shows the jump at 4.22 s.](../images/screens/ch08_wall_jump.png)

![Sliding under the low beam at 38.9 m: the runner lies back, feet first, across the white hitbox of the debug view (0.8 m tall), with the slide that started at 5.61 s at the top of the event list.](../images/screens/ch08_slide.png)

## A camera that follows

The camera is the next system in the chain (since Step 10, a first-person camera can
take its place; Chapter 22):

```rust
/// How much closer than usual the camera follows: 1 is 11 m away, 3 is a close-up
/// of the runner (Step 8, `--zoom`).
#[derive(Resource)]
pub struct CameraZoom(pub f32);

impl Default for CameraZoom {
    fn default() -> CameraZoom {
        CameraZoom(1.0)
    }
}

/// A side view that leads the runner a little and follows smoothly.
fn follow_camera(
    time: Res<Time>,
    zoom: Res<CameraZoom>,
    player: Single<&Transform, With<PlayerView>>,
    mut camera: CameraTransform,
) {
    let z = zoom.0.max(0.1);
    let target = player.translation + Vec3::new(3.0 / z, 1.0, 0.0);
    let eye = target + Vec3::new(0.0, 1.6, 11.0) / z;
    let k = 1.0 - (-4.0 * time.delta_secs()).exp();
    camera.translation = camera.translation.lerp(eye, k);
    // Look at a point that follows the camera itself, so the view never swings.
    let look = camera.translation - Vec3::new(0.0, 1.6, 11.0) / z;
    camera.look_at(look, Vec3::Y);
}
```

It does three things:

1. **It leads the runner.** The target is 3 m ahead of the runner, so more of the course
   ahead is visible than behind. That is where the decisions are. (`CameraZoom`, from
   Step 8's `--zoom`, divides the lead and the distance, for close-ups of the
   character; it is 1 unless asked for.)
2. **It follows smoothly.** The camera moves toward its ideal position (11 m in front,
   2.6 m up) with the same frame-rate-independent smoothing as the pose, at a slower
   rate of 4 per second, a time constant of a quarter second. Steady running produces
   a steady offset, and a sudden change, such as a jump or a drop, is mostly caught up
   within half a second instead of jerking the view.
3. **It never swings.** The camera looks at a point at a fixed offset from *itself*
   (1.6 m below it and 11 m away in z, on the lane), not at the runner. Its
   orientation is therefore constant, and only its position moves. Looking at the
   runner directly would rotate the view every time the runner moved relative to the
   lagging camera, which on a side-scroller feels like the world tilting.

The camera's lag is visible in one situation: falling. After the 3.1 m drop near the
end of the training course, the camera catches up a little after the runner, so for a
moment the runner sits lower in the frame than usual.

![Falling from the 0.6 m step to the lower ground at -2.5 m, debug view off: the runner crouches with its arms forward because DOWN is held (a brace), the edge of the step is on the left, and the camera, still catching up, shows the runner low in the frame.](../images/screens/ch08_brace.png)

The camera system's parameter type is long. It needs a mutable transform that is
provably not the runner's or the pose's, so the query excludes both:

```rust
// The first version of the parameter, before clippy's type_complexity warning:
mut camera: Single<
    &mut Transform,
    (With<FollowCamera>, Without<PlayerView>, Without<Pose>),
>,
```

The `Without` filters are needed because the same system reads the runner's transform,
and Bevy rejects a system whose queries could alias a mutable component (error B0001).
Clippy called the type "very complex", and the `CameraTransform` alias in the markers
block gives it a name. Step 4 added `Without<Figure>`, because the pose and placement
systems now query every figure, and keeping `Without<PlayerView>` turned out to matter
(Chapter 13 tells how). Step 8 dropped `Without<Pose>` with the component, and Step 10's
`first_person` camera uses the same alias. *Bevy Beyond Games*, Volume 1, Chapter 3
explains disjoint queries. Volume 3, Chapter 4 builds full inspection cameras with orbit
and zoom, which this game doesn't need.

## How it was built

`view.rs` was written in one pass while Bevy compiled in the background (Chapter 7),
from a short list of decisions: draw the lane as boxes, keep the runner a hierarchy so
that position and pose are separate, interpolate by overstep, and make every smoothing
frame-rate independent. It compiled with the rest of the crate after the single
`variants()` error, and the first window showed the course, the runner and the camera
working.

The review that mattered was visual. The first unattended runs took screenshots of the
training course on the approach to the first gap (tick 330) and mid-slide (tick 690),
and the screenshots were looked at before anything else was done. The slide screenshot
showed the problem described above: the figure lying back *behind* the white hitbox of
the debug view, with its head poking out behind the near end of the beam. The simulator
was right, as the hitbox fitting under the beam showed. The picture was wrong.

The first version of `pose_player` (Step 4 renamed it `pose_figures`) had no shift:

```rust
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

- The view reads `ActiveCourse`, `Run` and `Ghost` and writes only transforms,
  visibility and (since Step 10) the camera's field of view; it never feeds back into
  the simulation.
- The lane gets depth for the eye only (`LANE_DEPTH`, `GROUND_DEPTH`). Piece widths and
  heights are the simulator's, so on-screen edges are the referee's edges.
- The placeholder runner of Steps 2 to 7 is a hierarchy: the root carries the
  interpolated position, the `Pose` child the lean, squash and slide shift, and the
  meshes are fixed relative to it. Step 8's rigged character keeps the root and a child
  that turns (Chapter 20).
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
2. Make the figure lean with vertical speed in the air: back while rising and forward
   while falling.
   *Hint:* Step 8's `turn_body` (Chapter 20) already eases the body toward a tilt about
   z; add a term in `s.vy` while airborne, and keep the easing so the change of sign at
   the apex doesn't flip the figure.
3. Add a vertical dead zone to the camera so it follows small jumps less and big drops
   fully.
   *Hint:* smooth x and y separately, with a different target for y that only moves when
   the runner leaves a band around it.
4. Draw the distance markers of the course (a short post every 10 m outside the lane) in
   `build_course`, which `spawn_course` calls.
   *Hint:* iterate from the spawn to `finish_x` and place thin cuboids at
   z = `LANE_DEPTH` / 2 + 0.2, where the beam posts stand.

