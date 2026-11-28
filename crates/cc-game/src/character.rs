//! The runner and the ghost as a rigged character (Step 8): the glTF file written by
//! `cc-rig`, posed every frame from the referee's state.
//!
//! The order of a frame: `place_figures` (view.rs) puts each figure at its feet;
//! `animate_figures` asks [`cc_rig::drive`] which clips to show and seeks them;
//! Bevy's animation systems pose the bones; `reach_hands` bends the arms with
//! two-bone IK so the hands are where the referee holds; then transforms propagate.
//! Nothing here is read by the run.

use std::path::{Path, PathBuf};

use bevy::animation::graph::{
    AnimationGraph, AnimationGraphHandle, AnimationNodeIndex,
};
use bevy::app::AnimationSystems;
use bevy::asset::io::embedded::EmbeddedAssetRegistry;
use bevy::ecs::system::SystemParam;
use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use bevy::transform::TransformSystems;
use bevy::transform::helper::TransformHelper;
use bevy::world_serialization::{WorldAsset, WorldAssetRoot, WorldInstanceReady};
use cc_rig::{Arm, Bone, Chain, Clip, DURATION, between, drive, two_bone};
use cc_sim::{Hand, Mode, SimState};

use crate::run::{ActiveCourse, Ghost, Run};
use crate::view::{Figure, PlayerView, Who, states};

// ANCHOR: asset
/// The runner, compiled in like the built-in courses: the browser build has no
/// asset folder. Natively too, so a copy of the game always has its character.
const RUNNER_GLB: &[u8] = include_bytes!("../../../assets/characters/runner.glb");
/// Where the embedded file is found by the asset server.
const RUNNER_PATH: &str = "embedded://cc_game/runner.glb";

/// The character's scene and its clips, loaded once.
#[derive(Resource)]
struct RigAssets {
    scene: Handle<WorldAsset>,
    graph: Handle<AnimationGraph>,
    /// The graph's node of each clip, in [`Clip::ALL`] order.
    nodes: Vec<AnimationNodeIndex>,
}
// ANCHOR_END: asset

// ANCHOR: components
/// The part of a figure that turns: around y to face the way the runner faces, and
/// around z (at the feet) to the swing's angle while hanging.
#[derive(Component)]
struct Body;

/// On the scene's root: the figure it belongs to.
#[derive(Component)]
struct RigOf(Entity);

/// On a figure, once its scene is spawned: the entity with the animation player
/// and the entity of every joint, by [`Bone::index`].
#[derive(Component)]
pub(crate) struct Rig {
    player: Entity,
    bones: [Entity; Bone::COUNT],
}

/// On a figure: the clips' weights and phases as shown, and the IK's weight and
/// target for each hand. The state decides the targets; these only fade toward
/// them, so a change of mode cross-fades instead of popping.
#[derive(Component, Default)]
struct Animator {
    weights: [f32; Clip::COUNT],
    phases: [f32; Clip::COUNT],
    reach: [f32; 2],
    hands: [Vec2; 2],
    started: bool,
}
// ANCHOR_END: components

/// Cross-fades between clips take about 1/FADE s.
const FADE: f32 = 15.0;
/// A hand moves onto (or off) its target in about 1/REACH s.
const REACH: f32 = 25.0;

// ANCHOR: plugin
pub struct CharacterPlugin;

impl Plugin for CharacterPlugin {
    fn build(&self, app: &mut App) {
        app.world_mut()
            .resource_mut::<EmbeddedAssetRegistry>()
            .insert_asset(PathBuf::new(), Path::new("cc_game/runner.glb"), RUNNER_GLB);
        app.add_systems(Startup, (load_rig, spawn_figures).chain())
            .add_systems(Update, animate_figures.after(crate::view::place_figures))
            .add_systems(
                PostUpdate,
                reach_hands
                    .after(AnimationSystems)
                    .before(TransformSystems::Propagate),
            );
    }
}
// ANCHOR_END: plugin

// ANCHOR: load_rig
fn load_rig(
    mut commands: Commands,
    assets: Res<AssetServer>,
    mut graphs: ResMut<Assets<AnimationGraph>>,
) {
    let scene = assets.load(GltfAssetLabel::Scene(0).from_asset(RUNNER_PATH));
    let clips = Clip::ALL.map(|clip| {
        assets.load(GltfAssetLabel::Animation(clip.index()).from_asset(RUNNER_PATH))
    });
    let (graph, nodes) = AnimationGraph::from_clips(clips);
    commands.insert_resource(RigAssets {
        scene,
        graph: graphs.add(graph),
        nodes,
    });
}
// ANCHOR_END: load_rig

// ANCHOR: spawn_figures
/// Two figures, the runner and the ghost, each the character's scene under a body
/// that turns, under a root that `place_figures` moves.
fn spawn_figures(mut commands: Commands, rig: Res<RigAssets>) {
    for who in [Who::Runner, Who::Ghost] {
        let figure = commands
            .spawn((
                Figure(who),
                Animator::default(),
                Transform::default(),
                Visibility::Hidden,
            ))
            .id();
        let scene = commands
            .spawn((WorldAssetRoot(rig.scene.clone()), RigOf(figure)))
            .observe(rig_ready)
            .observe(glaze_ghost)
            .id();
        let body = commands
            .spawn((Body, Transform::default(), Visibility::default()))
            .add_child(scene)
            .id();
        commands.entity(figure).add_child(body);
        match who {
            Who::Runner => commands
                .entity(figure)
                .insert((Name::new("Runner"), PlayerView)),
            Who::Ghost => commands.entity(figure).insert(Name::new("Ghost")),
        };
    }
}
// ANCHOR_END: spawn_figures

// ANCHOR: rig_ready
/// When a figure's scene is spawned: find its joints by name and its animation
/// player, and start every clip, paused: the state, not the clock, sets their time.
fn rig_ready(
    ready: On<WorldInstanceReady>,
    mut commands: Commands,
    rig: Res<RigAssets>,
    owners: Query<&RigOf>,
    children: Query<&Children>,
    names: Query<&Name>,
    mut players: Query<&mut AnimationPlayer>,
) {
    let root = ready.entity;
    let Ok(&RigOf(figure)) = owners.get(root) else {
        return;
    };
    let mut bones = [Entity::PLACEHOLDER; Bone::COUNT];
    let mut player = None;
    for entity in children.iter_descendants(root) {
        if let Ok(name) = names.get(entity)
            && let Some(bone) = Bone::ALL.iter().find(|b| b.name() == name.as_str())
        {
            bones[bone.index()] = entity;
        }
        if players.contains(entity) {
            player = Some(entity);
        }
    }
    let Some(player) = player else {
        error!("the runner's glTF has no animation player");
        return;
    };
    if bones.contains(&Entity::PLACEHOLDER) {
        error!("the runner's glTF lacks a joint of cc_rig::Bone");
        return;
    }
    if let Ok(mut animation) = players.get_mut(player) {
        for &node in &rig.nodes {
            animation.play(node).pause().set_weight(0.0);
        }
    }
    commands
        .entity(player)
        .insert(AnimationGraphHandle(rig.graph.clone()));
    commands.entity(figure).insert(Rig { player, bones });
}

/// The ghost's scene, once spawned: every mesh in one pale glass, and no shadow.
fn glaze_ghost(
    ready: On<WorldInstanceReady>,
    mut commands: Commands,
    owners: Query<&RigOf>,
    figures: Query<&Figure>,
    children: Query<&Children>,
    meshes: Query<(), With<Mesh3d>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let root = ready.entity;
    let is_ghost = owners
        .get(root)
        .and_then(|&RigOf(figure)| figures.get(figure))
        .is_ok_and(|&Figure(who)| who == Who::Ghost);
    if !is_ghost {
        return;
    }
    let glass = materials.add(StandardMaterial {
        base_color: Color::srgba(0.8, 0.9, 1.0, 0.35),
        alpha_mode: AlphaMode::Blend,
        unlit: true,
        ..default()
    });
    for entity in children
        .iter_descendants(root)
        .filter(|&e| meshes.contains(e))
    {
        commands
            .entity(entity)
            .insert((MeshMaterial3d(glass.clone()), NotShadowCaster));
    }
}
// ANCHOR_END: rig_ready

// ANCHOR: referee
/// What the referee says about a figure at the frame's time.
#[derive(SystemParam)]
struct Referee<'w> {
    run: Res<'w, Run>,
    ghost: Res<'w, Ghost>,
    active: Res<'w, ActiveCourse>,
    fixed: Res<'w, Time<Fixed>>,
}

impl Referee<'_> {
    /// The state of `who` between its last two ticks, by the fixed clock's
    /// overstep; `None` if there is no ghost.
    fn state(&self, who: Who) -> Option<SimState> {
        let [before, after] = states(who, &self.run, &self.ghost)?;
        Some(between(before, after, self.fixed.overstep_fraction()))
    }
}
// ANCHOR_END: referee

// ANCHOR: animate
/// Each frame: the pose the state asks for, and the fades toward it; then the
/// clips' weights and times, and the body's turn.
fn animate_figures(
    referee: Referee,
    time: Res<Time>,
    assets: Res<RigAssets>,
    mut figures: Query<(&Figure, &Rig, &mut Animator, &Children)>,
    mut bodies: Query<&mut Transform, With<Body>>,
    mut players: Query<&mut AnimationPlayer>,
) {
    let dt = time.delta_secs();
    let fade = 1.0 - (-FADE * dt).exp();
    let reach = 1.0 - (-REACH * dt).exp();
    for (&Figure(who), rig, mut animator, children) in &mut figures {
        let Some(s) = referee.state(who) else {
            continue;
        };
        let pose = drive(&referee.active.track, &s);
        // The first frame shows the pose at once; later ones fade toward it.
        let (fade, reach) = if animator.started {
            (fade, reach)
        } else {
            (1.0, 1.0)
        };
        animator.started = true;

        // Clips: the layers' weights are where the fades go; a clip that is not
        // asked for fades out and keeps its last phase meanwhile.
        let mut wanted = [0.0; Clip::COUNT];
        for layer in pose.layers.iter().filter(|l| l.weight > 0.0) {
            wanted[layer.clip.index()] += layer.weight;
            animator.phases[layer.clip.index()] = layer.phase;
        }
        for (weight, target) in animator.weights.iter_mut().zip(wanted) {
            *weight += (target - *weight) * fade;
        }
        // Hands: fade the IK in toward a target; with none, fade it out where the
        // last target was.
        for hand in Hand::BOTH {
            let i = hand.index();
            let goal = match pose.hands[i] {
                Some(at) => {
                    animator.hands[i] = at;
                    1.0
                }
                None => 0.0,
            };
            animator.reach[i] += (goal - animator.reach[i]) * reach;
        }

        if let Ok(mut player) = players.get_mut(rig.player) {
            for (clip, &node) in Clip::ALL.iter().zip(&assets.nodes) {
                let weight = animator.weights[clip.index()];
                if let Some(playing) = player.animation_mut(node) {
                    playing
                        .set_seek_time(animator.phases[clip.index()] * DURATION)
                        .set_weight(if weight < 1e-3 { 0.0 } else { weight });
                }
            }
        }
        for child in children.iter() {
            if let Ok(mut body) = bodies.get_mut(child) {
                turn_body(&s, pose.tilt, fade, &mut body);
            }
        }
    }
}
// ANCHOR_END: animate

// ANCHOR: turn_body
/// Facing: a half turn about y when the runner faces the start, eased. Hanging: the
/// swing's angle about z, exact, so the body lies on the referee's line from the
/// feet to the hands.
fn turn_body(s: &SimState, tilt: f32, ease: f32, body: &mut Transform) {
    let facing = if s.facing < 0 {
        std::f32::consts::PI
    } else {
        0.0
    };
    let target = Quat::from_rotation_z(tilt) * Quat::from_rotation_y(facing);
    body.rotation = if matches!(s.mode, Mode::Hanging { .. }) {
        target
    } else {
        body.rotation.slerp(target, ease)
    };
}
// ANCHOR_END: turn_body

// ANCHOR: reach_hands
/// After the clips have posed the bones and before transforms propagate: bend each
/// arm that has a target so its grip is on it. The target is in the lane (x, y); the
/// hand stays in its shoulder's plane (z). The elbow bends toward the back.
fn reach_hands(
    figures: Query<(&Rig, &Animator)>,
    mut transforms: ParamSet<(TransformHelper, Query<&mut Transform>)>,
) {
    for (rig, animator) in &figures {
        for hand in Hand::BOTH {
            let weight = animator.reach[hand.index()];
            if weight < 1e-3 {
                continue;
            }
            let arm = Arm::of(hand);
            let bone = |b: Bone| rig.bones[b.index()];
            let helper = transforms.p0();
            let global = |b: Bone| helper.compute_global_transform(bone(b)).ok();
            let (Some(chest), Some(upper), Some(fore), Some(grip)) = (
                global(Bone::Chest),
                global(arm.upper),
                global(arm.fore),
                global(arm.grip),
            ) else {
                continue;
            };
            let chain = Chain {
                root: upper.translation(),
                mid: fore.translation(),
                end: grip.translation(),
            };
            let at = animator.hands[hand.index()];
            let target = Vec3::new(at.x, at.y, chain.root.z);
            let back = chest.rotation() * Vec3::NEG_X;
            let bend = two_bone(chain, target, chain.mid + back * 0.3);
            // World rotations after the bend, then back to each joint's parent.
            let upper_turn = bend.upper * upper.rotation();
            let fore_turn = bend.lower * fore.rotation();
            let local_upper = chest.rotation().inverse() * upper_turn;
            let local_fore = upper_turn.inverse() * fore_turn;
            let mut locals = transforms.p1();
            for (b, local) in [(arm.upper, local_upper), (arm.fore, local_fore)] {
                if let Ok(mut t) = locals.get_mut(bone(b)) {
                    t.rotation = t.rotation.slerp(local, weight);
                }
            }
        }
    }
}
// ANCHOR_END: reach_hands
