//! Films of a run (Step 10): a replay rendered offscreen, frame by frame, with a
//! scripted camera, as numbered PNG files.
//!
//! Two decisions make the film smooth and the same every time, the fix the article
//! describes ("after changing the filming clock, it waited for every frame"):
//! - the clock is not the wall clock: every frame advances the game by exactly
//!   1/fps s (`TimeUpdateStrategy::ManualDuration`), so at 60 fps every frame is two
//!   referee ticks however long it takes to render;
//! - there is no window: the camera draws into an image, which is saved every frame
//!   (*Bevy Beyond Games*, Vol 1 Ch 24). A window that is covered, or a session that
//!   is idle, cannot blank a frame (Chapter 16's black screenshots).

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use bevy::asset::RenderAssetUsages;
use bevy::camera::RenderTarget;
use bevy::prelude::*;
use bevy::render::render_resource::{TextureFormat, TextureUsages};
use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured, save_to_disk};
use serde::Deserialize;

use crate::character::Rig;
use crate::run::{Phase, Run};
use crate::sky::TimeOfDay;
use crate::view::{CameraMode, CameraZoom, FollowCamera};

// ANCHOR: script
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
// ANCHOR_END: script

#[derive(Clone, Debug)]
pub struct FilmSettings {
    pub dir: PathBuf,
    pub fps: u32,
    pub width: u32,
    pub height: u32,
    pub script: Vec<Shot>,
    /// The tick at which the replay ends: it finishes or falls there, or runs out of
    /// time (a tape may do neither).
    pub end_tick: u32,
}

/// Frames rendered before the run starts: assets load and pipelines compile.
const WARM_UP: u32 = 30;

#[derive(Resource)]
struct Film {
    settings: FilmSettings,
    target: Handle<Image>,
    /// Frames rendered so far, warm-up included.
    frames: u32,
    /// Files asked for, and files written (counted by the screenshots' observers).
    asked: u32,
    written: Arc<AtomicU32>,
    /// The file at which the run ended.
    ended: Option<u32>,
}

pub struct FilmPlugin(pub FilmSettings);

impl Plugin for FilmPlugin {
    fn build(&self, app: &mut App) {
        let settings = self.0.clone();
        app.insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
            std::time::Duration::from_secs_f64(1.0 / f64::from(settings.fps)),
        ))
        .add_systems(
            Startup,
            move |mut commands: Commands, mut images: ResMut<Assets<Image>>| {
                make_target(&mut commands, &mut images, settings.clone());
            },
        )
        .add_systems(PostStartup, aim_camera)
        .add_systems(Update, (direct_camera, shoot).chain());
    }
}

// ANCHOR: target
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
// ANCHOR_END: target

fn direct_camera(
    film: Res<Film>,
    run: Res<Run>,
    mut zoom: ResMut<CameraZoom>,
    mut mode: ResMut<CameraMode>,
    mut time: ResMut<TimeOfDay>,
) {
    let framing = direct(&film.settings.script, run.current.tick);
    zoom.0 = framing.zoom;
    if let Some(view) = framing.view {
        mode.set_if_neq(view);
    }
    if let Some(t) = framing.time {
        time.set_if_neq(t);
    }
}

// ANCHOR: shoot
/// Warm up, start the run, then save every frame until a second after the run
/// ends (or reaches the replay's end tick); exit once every file is written.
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
    let over = run.summary.is_some() || run.current.tick >= film.settings.end_tick;
    if over && film.ended.is_none() {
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
// ANCHOR_END: shoot

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zooms_ease_and_views_cut() {
        let script = vec![
            Shot {
                tick: 0,
                zoom: Some(0.5),
                view: None,
                time: None,
            },
            Shot {
                tick: 100,
                zoom: Some(1.5),
                view: Some(CameraMode::FirstPerson),
                time: None,
            },
            Shot {
                tick: 200,
                zoom: None,
                view: Some(CameraMode::Side),
                time: Some(TimeOfDay::Dusk),
            },
        ];
        let framing = |zoom, view, time| Framing { zoom, view, time };
        assert_eq!(direct(&script, 0), framing(0.5, None, None));
        // Halfway, smoothstep is halfway too.
        assert_eq!(direct(&script, 50).zoom, 1.0);
        assert_eq!(
            direct(&script, 100),
            framing(1.5, Some(CameraMode::FirstPerson), None)
        );
        assert_eq!(
            direct(&script, 250),
            framing(1.5, Some(CameraMode::Side), Some(TimeOfDay::Dusk))
        );
    }
}
