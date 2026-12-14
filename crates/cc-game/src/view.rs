//! The 3D view: the course as boxes, where the runner and the ghost stand, and a
//! side camera that follows. The figures themselves are the rigged character of
//! `character.rs` (Step 8). Nothing here feeds back into the simulator.

use std::f32::consts::FRAC_PI_2;

use bevy::light::CascadeShadowConfigBuilder;
use bevy::prelude::*;
use cc_sim::course::Aabb;
use cc_sim::{Ball, DT, Mode, Piece, SimState, Track, balls};
use leafwing_input_manager::prelude::ActionState;

use crate::keyboard::{Action, ReadKeys};
use crate::run::{ActiveCourse, Ghost, Phase, Run};

// ANCHOR: markers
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
// ANCHOR_END: markers

// ANCHOR: plugin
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
// ANCHOR_END: plugin

// ANCHOR: spawn_scene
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
// ANCHOR_END: spawn_scene

// ANCHOR: spawn_course
/// The course as meshes, under one root: when the menu changes the course, the old
/// root goes (with all its children) and a new one is built. The camera jumps to the
/// new spawn.
fn spawn_course(
    mut commands: Commands,
    active: Res<ActiveCourse>,
    old: Query<Entity, With<CourseView>>,
    mut camera: Single<&mut Transform, With<FollowCamera>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    for root in &old {
        commands.entity(root).despawn();
    }
    let (x, y) = active.course.spawn;
    **camera = Transform::from_xyz(x + 3.0, y + 2.6, 11.0)
        .looking_at(Vec3::new(x + 3.0, y + 1.0, 0.0), Vec3::Y);
    commands
        .spawn((CourseView, Transform::default(), Visibility::default()))
        .with_children(|root| build_course(root, &active, &mut meshes, &mut materials));
}
// ANCHOR_END: spawn_course

fn build_course(
    commands: &mut ChildSpawnerCommands,
    active: &ActiveCourse,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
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
            }
        });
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
    // ANCHOR_END: gate
}

// ANCHOR: spawn_box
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
// ANCHOR_END: spawn_box

/// A wall from `bottom` to `top`, from the back of the lane to WALL_FRONT.
fn spawn_wall(
    commands: &mut ChildSpawnerCommands,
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

// ANCHOR: place_player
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
// ANCHOR_END: place_player

// ANCHOR: follow_camera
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
// ANCHOR_END: follow_camera

// ANCHOR: first_person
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
// ANCHOR_END: first_person

// ANCHOR: swing_ropes
/// A rope follows the simulator's angle while someone hangs from it: the runner, or
/// else the ghost. A free rope is not simulated (the referee treats it as hanging
/// straight); the view lets it settle back smoothly, for looks only.
fn swing_ropes(
    run: Res<Run>,
    ghost: Res<Ghost>,
    time: Res<Time>,
    fixed: Res<Time<Fixed>>,
    mut ropes: Query<(&mut RopeView, &mut Transform)>,
) {
    let held = |mode: Mode, rope: u16| match mode {
        Mode::Hanging { hold, angle, .. } if hold == rope => Some(angle),
        _ => None,
    };
    let pairs = [Who::Runner, Who::Ghost].map(|who| states(who, &run, &ghost));
    for (mut rope, mut transform) in &mut ropes {
        let swing = pairs.iter().flatten().find_map(|[p, c]| {
            held(c.mode, rope.hold).map(|now| (held(p.mode, rope.hold), now))
        });
        rope.drawn = match swing {
            Some((Some(a), b)) => a + (b - a) * fixed.overstep_fraction(),
            Some((None, b)) => b,
            None => rope.drawn * (-3.0 * time.delta_secs()).exp(),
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
