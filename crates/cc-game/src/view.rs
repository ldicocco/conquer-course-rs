//! The 3D view: the course as boxes, a simple figure for the runner, a side camera
//! that follows. Nothing here feeds back into the simulator.

use std::f32::consts::FRAC_PI_2;

use bevy::light::CascadeShadowConfigBuilder;
use bevy::prelude::*;
use cc_sim::course::Aabb;
use cc_sim::{Ball, DT, Mode, Piece, balls};

use crate::run::{ActiveCourse, Run};

// ANCHOR: markers
/// Lane depth (z) of ground and walls, m. Only for looks: the simulator has no z.
const LANE_DEPTH: f32 = 3.0;
/// How far ground boxes are drawn below their top, m.
const GROUND_DEPTH: f32 = 3.0;
/// Walls reach only this far toward the camera (z), m: just in front of the runner.
/// The camera looks from ahead of the runner, so a wall as deep as the ground would
/// hide a runner standing against its face (Step 3's tall walls did).
const WALL_FRONT: f32 = 0.2;

/// The runner's root, at the feet, interpolated between ticks.
#[derive(Component)]
pub struct PlayerView;

/// The part of the figure that leans and crouches, pivoting at the feet.
#[derive(Component)]
struct Pose;

#[derive(Component)]
struct FollowCamera;

/// The arms, shown only while the hands hold or reach (Step 3).
#[derive(Component)]
struct Arms;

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
    (With<FollowCamera>, Without<PlayerView>, Without<Pose>),
>;
// ANCHOR_END: markers

// ANCHOR: plugin
pub struct ViewPlugin;

impl Plugin for ViewPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(ClearColor(Color::srgb(0.62, 0.78, 0.92)))
            .insert_resource(GlobalAmbientLight {
                brightness: 600.0,
                ..default()
            })
            .add_systems(Startup, (spawn_scene, spawn_course, spawn_player))
            .add_systems(Update, (place_player, pose_player, follow_camera).chain())
            .add_systems(Update, (swing_ropes, place_balls));
    }
}
// ANCHOR_END: plugin

// ANCHOR: spawn_scene
fn spawn_scene(mut commands: Commands, active: Res<ActiveCourse>) {
    let (x, y) = active.course.spawn;
    commands.spawn((
        FollowCamera,
        Camera3d::default(),
        Transform::from_xyz(x + 3.0, y + 2.6, 11.0)
            .looking_at(Vec3::new(x + 3.0, y + 1.0, 0.0), Vec3::Y),
    ));
    commands.spawn((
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
// ANCHOR_END: spawn_scene

fn spawn_course(
    mut commands: Commands,
    active: Res<ActiveCourse>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let ground = materials.add(StandardMaterial {
        base_color: Color::srgb(0.55, 0.70, 0.38),
        perceptual_roughness: 0.95,
        ..default()
    });
    let wall = materials.add(StandardMaterial {
        base_color: Color::srgb(0.45, 0.50, 0.62),
        perceptual_roughness: 0.8,
        ..default()
    });
    let beam = materials.add(StandardMaterial {
        base_color: Color::srgb(0.85, 0.35, 0.22),
        perceptual_roughness: 0.6,
        ..default()
    });
    let post = materials.add(Color::srgb(0.3, 0.3, 0.32));
    let warped = materials.add(StandardMaterial {
        base_color: Color::srgb(0.32, 0.36, 0.55),
        perceptual_roughness: 0.7,
        ..default()
    });
    let lip_color = materials.add(Color::srgb(0.9, 0.9, 0.85));
    // Bars run across the lane, so the camera sees them nearly end-on: a bright color
    // keeps them visible.
    let metal = materials.add(StandardMaterial {
        base_color: Color::srgb(0.98, 0.62, 0.15),
        metallic: 0.3,
        perceptual_roughness: 0.4,
        ..default()
    });
    let rope_color = materials.add(Color::srgb(0.62, 0.48, 0.3));
    let bed_color = materials.add(Color::srgb(0.12, 0.45, 0.85));
    let cannon_color = materials.add(Color::srgb(0.12, 0.12, 0.14));
    // The pool of cannonballs, hidden until a ball is in flight.
    let ball_mesh = meshes.add(Sphere::new(1.0));
    for i in 0..BALL_POOL {
        commands.spawn((
            BallView(i),
            Mesh3d(ball_mesh.clone()),
            MeshMaterial3d(cannon_color.clone()),
            Transform::default(),
            Visibility::Hidden,
        ));
    }

    // ANCHOR: pieces
    // Holds are numbered in the order of the pieces, as `Track::holds` numbers them.
    let mut holds = 0u16;
    // Walls are drawn down to the pit's floor (they are solid all the way down).
    let pit = active.course.kill_y + 0.5;
    for piece in &active.course.pieces {
        match *piece {
            Piece::Ground { x0, x1, top } => {
                let y0 = top - GROUND_DEPTH;
                let solid = Aabb {
                    x0,
                    x1,
                    y0,
                    y1: top,
                };
                spawn_box(
                    &mut commands,
                    &mut meshes,
                    ground.clone(),
                    solid,
                    LANE_DEPTH,
                );
            }
            Piece::Wall { x0, x1, top } => {
                let material = wall.clone();
                spawn_wall(&mut commands, &mut meshes, material, (x0, x1), top, pit);
            }
            Piece::LowBeam {
                x0,
                x1,
                bottom,
                thickness,
            } => {
                let (y0, y1) = (bottom, bottom + thickness);
                let solid = Aabb { x0, x1, y0, y1 };
                spawn_box(
                    &mut commands,
                    &mut meshes,
                    beam.clone(),
                    solid,
                    LANE_DEPTH + 0.6,
                );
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
            // ANCHOR: pieces_step3
            Piece::WarpedWall { x0, x1, top } => {
                let material = warped.clone();
                spawn_wall(&mut commands, &mut meshes, material, (x0, x1), top, pit);
                // A pale lip along the top of the face: what the hands grab.
                let material = lip_color.clone();
                let lip = (x0 - 0.03, x0 + 0.12);
                spawn_wall(
                    &mut commands,
                    &mut meshes,
                    material,
                    lip,
                    top + 0.02,
                    top - 0.1,
                );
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
                spawn_box(&mut commands, &mut meshes, post.clone(), frame, LANE_DEPTH);
                let bed = Aabb {
                    x0: x0 + 0.05,
                    x1: x1 - 0.05,
                    y0: top - 0.06,
                    y1: top,
                };
                spawn_box(
                    &mut commands,
                    &mut meshes,
                    bed_color.clone(),
                    bed,
                    LANE_DEPTH,
                );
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
        }
    }
    // ANCHOR_END: pieces

    // ANCHOR: pit
    // The pit: a dark floor just above the kill plane.
    let first = active.course.spawn.0 - 20.0;
    let last = active.course.finish_x + 40.0;
    commands.spawn((
        Mesh3d(meshes.add(Plane3d::default().mesh().size(last - first, 30.0))),
        MeshMaterial3d(materials.add(Color::srgb(0.18, 0.2, 0.24))),
        Transform::from_xyz((first + last) * 0.5, active.course.kill_y + 0.5, 0.0),
    ));
    // ANCHOR_END: pit

    // ANCHOR: gate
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
        .fold(f32::NEG_INFINITY, f32::max);
    let floor = if floor.is_finite() { floor } else { 0.0 };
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
    // ANCHOR_END: gate
}

// ANCHOR: spawn_box
/// A box covering `solid` in the lane, `depth` deep across it.
fn spawn_box(
    commands: &mut Commands,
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
// ANCHOR_END: spawn_box

/// A wall from `bottom` to `top`, from the back of the lane to WALL_FRONT.
fn spawn_wall(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    material: Handle<StandardMaterial>,
    (x0, x1): (f32, f32),
    top: f32,
    bottom: f32,
) {
    let (z0, z1) = (-LANE_DEPTH * 0.5, WALL_FRONT);
    commands.spawn((
        Mesh3d(meshes.add(Cuboid::new(x1 - x0, top - bottom, z1 - z0))),
        MeshMaterial3d(material),
        Transform::from_xyz((x0 + x1) * 0.5, (top + bottom) * 0.5, (z0 + z1) * 0.5),
    ));
}

// ANCHOR: spawn_player
/// A placeholder figure, 1.7 m tall: navy gi, red belt and headband. Proper rigged
/// characters come in Step 8.
fn spawn_player(
    mut commands: Commands,
    run: Res<Run>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let gi = materials.add(Color::srgb(0.12, 0.17, 0.38));
    let gi_arms = gi.clone();
    let red = materials.add(Color::srgb(0.85, 0.12, 0.12));
    let skin = materials.add(Color::srgb(0.93, 0.76, 0.62));
    let dark = materials.add(Color::srgb(0.05, 0.05, 0.06));
    commands.spawn((
        Name::new("Runner"),
        PlayerView,
        Transform::from_xyz(run.current.x, run.current.y, 0.0),
        Visibility::default(),
        children![(
            Pose,
            Transform::default(),
            Visibility::default(),
            children![
                // Body: capsule from 0.07 to 1.43 m.
                (
                    Mesh3d(meshes.add(Capsule3d::new(0.18, 1.0))),
                    MeshMaterial3d(gi),
                    Transform::from_xyz(0.0, 0.75, 0.0),
                ),
                (
                    Mesh3d(meshes.add(Cylinder::new(0.19, 0.07))),
                    MeshMaterial3d(red.clone()),
                    Transform::from_xyz(0.0, 0.85, 0.0),
                ),
                // Head: top at 1.70 m.
                (
                    Mesh3d(meshes.add(Sphere::new(0.15))),
                    MeshMaterial3d(skin),
                    Transform::from_xyz(0.0, 1.55, 0.0),
                ),
                (
                    Mesh3d(meshes.add(Cylinder::new(0.155, 0.05))),
                    MeshMaterial3d(red),
                    Transform::from_xyz(0.0, 1.62, 0.0),
                ),
                // Eyes: a dark band on the face, which shows where the runner looks.
                (
                    Mesh3d(meshes.add(Cuboid::new(0.04, 0.04, 0.16))),
                    MeshMaterial3d(dark),
                    Transform::from_xyz(0.14, 1.56, 0.0),
                ),
                // Arms raised from the shoulders (1.4 m) to the hands (2.4 m): shown
                // while hanging, climbing or running up a wall.
                (
                    Arms,
                    Mesh3d(meshes.add(Capsule3d::new(0.05, 0.9))),
                    MeshMaterial3d(gi_arms),
                    Transform::from_xyz(0.0, 1.9, 0.0),
                    Visibility::Hidden,
                ),
            ],
        )],
    ));
}
// ANCHOR_END: spawn_player

// ANCHOR: place_player
/// Draw the runner between the last two ticks, by the fixed clock's overstep: smooth
/// motion at any frame rate from a 120 Hz simulation.
fn place_player(
    run: Res<Run>,
    fixed: Res<Time<Fixed>>,
    mut player: Single<&mut Transform, With<PlayerView>>,
) {
    let a = fixed.overstep_fraction();
    let (p, c) = (&run.prev, &run.current);
    player.translation = Vec3::new(p.x + (c.x - p.x) * a, p.y + (c.y - p.y) * a, 0.0);
}
// ANCHOR_END: place_player

// ANCHOR: pose_player
/// Lean, crouch, slide and hang: a stand-in for animation (Step 8), driven by the
/// state.
fn pose_player(
    run: Res<Run>,
    active: Res<ActiveCourse>,
    time: Res<Time>,
    fixed: Res<Time<Fixed>>,
    mut pose: Single<&mut Transform, (With<Pose>, Without<PlayerView>)>,
    mut arms: Single<&mut Visibility, With<Arms>>,
) {
    let s = &run.current;
    let p = &active.track.params;
    let facing = if s.facing < 0 {
        std::f32::consts::PI
    } else {
        0.0
    };
    **arms = if matches!(
        s.mode,
        Mode::Hanging { .. } | Mode::Ledge { .. } | Mode::WallRun
    ) {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };
    // Hanging: the figure lies on the line from the feet to the hands, at the
    // simulator's angle, drawn exactly (no smoothing) so the hands stay on the hold.
    if let Mode::Hanging { angle, .. } = s.mode {
        let a = match run.prev.mode {
            Mode::Hanging { angle: before, .. } => {
                before + (angle - before) * fixed.overstep_fraction()
            }
            _ => angle,
        };
        pose.rotation = Quat::from_rotation_z(a) * Quat::from_rotation_y(facing);
        pose.scale = Vec3::ONE;
        pose.translation = Vec3::ZERO;
        return;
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
// ANCHOR_END: pose_player

// ANCHOR: follow_camera
/// A side view that leads the runner a little and follows smoothly.
fn follow_camera(
    time: Res<Time>,
    player: Single<&Transform, With<PlayerView>>,
    mut camera: CameraTransform,
) {
    let target = player.translation + Vec3::new(3.0, 0.0, 0.0);
    let eye = target + Vec3::new(0.0, 2.6, 11.0);
    let k = 1.0 - (-4.0 * time.delta_secs()).exp();
    camera.translation = camera.translation.lerp(eye, k);
    // Look at a point that follows the camera itself, so the view never swings.
    let look = camera.translation - Vec3::new(0.0, 1.6, 11.0);
    camera.look_at(look, Vec3::Y);
}
// ANCHOR_END: follow_camera

// ANCHOR: swing_ropes
/// A rope follows the simulator's angle while someone hangs from it. A free rope is not
/// simulated (the referee treats it as hanging straight); the view lets it settle back
/// smoothly, for looks only.
fn swing_ropes(
    run: Res<Run>,
    time: Res<Time>,
    fixed: Res<Time<Fixed>>,
    mut ropes: Query<(&mut RopeView, &mut Transform)>,
) {
    let held = |mode: Mode, rope: u16| match mode {
        Mode::Hanging { hold, angle, .. } if hold == rope => Some(angle),
        _ => None,
    };
    for (mut rope, mut transform) in &mut ropes {
        let (before, now) = (
            held(run.prev.mode, rope.hold),
            held(run.current.mode, rope.hold),
        );
        rope.drawn = match (before, now) {
            (Some(a), Some(b)) => a + (b - a) * fixed.overstep_fraction(),
            (None, Some(b)) => b,
            _ => rope.drawn * (-3.0 * time.delta_secs()).exp(),
        };
        transform.rotation = Quat::from_rotation_z(rope.drawn);
    }
}
// ANCHOR_END: swing_ropes

// ANCHOR: place_balls
/// Cannonballs, where the referee puts them: `cc_sim::balls` at the current tick, moved
/// back by the part of a tick not yet simulated.
fn place_balls(
    run: Res<Run>,
    active: Res<ActiveCourse>,
    fixed: Res<Time<Fixed>>,
    mut pool: Query<(&BallView, &mut Transform, &mut Visibility)>,
) {
    let track = &active.track;
    let behind = 1.0 - fixed.overstep_fraction();
    let in_flight: Vec<Ball> = balls(track, run.current.tick).take(BALL_POOL).collect();
    for (view, mut transform, mut visibility) in &mut pool {
        match in_flight.get(view.0) {
            Some(ball) => {
                let speed = track.cannons[ball.cannon].speed;
                let x = ball.x + speed * DT * behind;
                transform.translation = Vec3::new(x, ball.y, 0.0);
                transform.scale = Vec3::splat(ball.radius);
                *visibility = Visibility::Inherited;
            }
            None => *visibility = Visibility::Hidden,
        }
    }
}
// ANCHOR_END: place_balls
