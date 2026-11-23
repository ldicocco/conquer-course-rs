//! Unattended runs: record the tape, take a screenshot, exit. Used to check the game
//! from scripts (and later to film demos, Step 10).

use std::path::PathBuf;

use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};

use crate::run::{Run, RunEnded};

// ANCHOR: settings
#[derive(Resource, Clone, Debug, Default)]
pub struct CaptureSettings {
    /// Write the run's tape here when it ends.
    pub record: Option<PathBuf>,
    /// Save a screenshot here...
    pub screenshot: Option<PathBuf>,
    /// ...at this tick, or when the run ends if that comes first; then exit.
    pub shot_tick: Option<u32>,
    /// Exit when the run ends (after the screenshot, if any).
    pub exit_on_end: bool,
}

#[derive(Resource, Default)]
struct CaptureState {
    shot_taken: bool,
    /// Frames left before exiting, so the screenshot has time to reach the disk.
    exit_in: Option<u32>,
}
// ANCHOR_END: settings

// ANCHOR: plugin
pub struct CapturePlugin(pub CaptureSettings);

impl Plugin for CapturePlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(self.0.clone())
            .init_resource::<CaptureState>()
            .add_systems(Update, (on_run_ended, take_screenshot, count_down).chain());
    }
}
// ANCHOR_END: plugin

// ANCHOR: on_run_ended
fn on_run_ended(
    mut ended: MessageReader<RunEnded>,
    run: Res<Run>,
    settings: Res<CaptureSettings>,
    mut state: ResMut<CaptureState>,
) {
    for RunEnded(summary) in ended.read() {
        println!(
            "run ended: {:?} after {} ticks ({:.3} s), hash {:016x}, {} presses",
            summary.outcome,
            summary.ticks,
            summary.ticks as f32 / cc_sim::TICK_HZ as f32,
            summary.final_hash,
            run.tape.presses()
        );
        if let Some(path) = &settings.record {
            match ron::ser::to_string_pretty(
                &run.tape,
                ron::ser::PrettyConfig::new().depth_limit(2),
            ) {
                Ok(text) => match std::fs::write(path, text + "\n") {
                    Ok(()) => println!("tape written to {}", path.display()),
                    Err(e) => eprintln!("cannot write {}: {e}", path.display()),
                },
                Err(e) => eprintln!("cannot serialize the tape: {e}"),
            }
        }
        if settings.exit_on_end
            && settings.screenshot.is_none()
            && state.exit_in.is_none()
        {
            state.exit_in = Some(2);
        }
    }
}
// ANCHOR_END: on_run_ended

// ANCHOR: take_screenshot
fn take_screenshot(
    mut commands: Commands,
    run: Res<Run>,
    settings: Res<CaptureSettings>,
    mut state: ResMut<CaptureState>,
) {
    let Some(path) = &settings.screenshot else {
        return;
    };
    if state.shot_taken {
        return;
    }
    // At the shot tick, or at the end of the run: a run that ends before the shot
    // tick never reaches it, and the app would wait forever.
    let ended = run.summary.is_some();
    let due = ended
        || settings
            .shot_tick
            .is_some_and(|tick| run.current.tick >= tick);
    if due {
        commands
            .spawn(Screenshot::primary_window())
            .observe(save_to_disk(path.clone()));
        println!(
            "screenshot at tick {} → {}",
            run.current.tick,
            path.display()
        );
        state.shot_taken = true;
        state.exit_in = Some(30);
    }
}
// ANCHOR_END: take_screenshot

// ANCHOR: count_down
fn count_down(mut state: ResMut<CaptureState>, mut exit: MessageWriter<AppExit>) {
    if let Some(frames) = state.exit_in.as_mut() {
        if *frames == 0 {
            exit.write(AppExit::Success);
        } else {
            *frames -= 1;
        }
    }
}
// ANCHOR_END: count_down
