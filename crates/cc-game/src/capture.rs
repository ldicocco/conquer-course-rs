//! Unattended runs: record the tape, take a screenshot, exit. Used to check the game
//! from scripts (and later to film demos, Step 10).

use std::error::Error;
use std::path::{Path, PathBuf};

use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};

use cc_sim::Tape;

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
    /// ...and this many frames later (Step 4: the menu never ticks, and the results
    /// appear a frame after the run ends).
    pub shot_wait: u32,
    /// Or: this many seconds after the start (Step 6: the editor's searches take
    /// seconds, not ticks).
    pub shot_after: Option<f32>,
    /// Exit when the run ends (after the screenshot, if any).
    pub exit_on_end: bool,
    /// Hide the HUD, the drum lane and the screens: pictures of the scene alone
    /// (Step 8: the character's close-ups in the book).
    pub hide_ui: bool,
}

/// Where the screenshot is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Shot {
    #[default]
    Waiting,
    /// Due: taken this many frames from now.
    In(u32),
    Taken,
}

#[derive(Resource, Default)]
struct CaptureState {
    shot: Shot,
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
            .add_systems(Update, (on_run_ended, take_screenshot, count_down).chain())
            .add_systems(
                Update,
                hide_ui.run_if(|settings: Res<CaptureSettings>| settings.hide_ui),
            );
    }
}

/// Take every top-level UI node out of the layout. Other systems show and hide
/// parts of the UI with `Visibility`; `display` is left to this one.
fn hide_ui(mut roots: Query<&mut Node, Without<ChildOf>>) {
    for mut node in &mut roots {
        if node.display != Display::None {
            node.display = Display::None;
        }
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
            cc_sim::seconds(summary.ticks),
            summary.final_hash,
            run.tape.presses()
        );
        if let Some(path) = &settings.record {
            match write_tape(path, &run.tape) {
                Ok(()) => println!("tape written to {}", path.display()),
                Err(e) => eprintln!("cannot write {}: {e}", path.display()),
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

fn write_tape(path: &Path, tape: &Tape) -> Result<(), Box<dyn Error>> {
    let pretty = ron::ser::PrettyConfig::new().depth_limit(2);
    std::fs::write(path, ron::ser::to_string_pretty(tape, pretty)? + "\n")?;
    Ok(())
}

// ANCHOR: take_screenshot
fn take_screenshot(
    mut commands: Commands,
    time: Res<Time<Real>>,
    run: Res<Run>,
    settings: Res<CaptureSettings>,
    mut state: ResMut<CaptureState>,
) {
    let Some(path) = &settings.screenshot else {
        return;
    };
    if state.shot == Shot::Taken {
        return;
    }
    // At the shot tick, or at the end of the run: a run that ends before the shot
    // tick never reaches it, and the app would wait forever.
    let ended = run.summary.is_some();
    let due = match settings.shot_after {
        Some(seconds) => time.elapsed_secs() >= seconds,
        None => {
            ended
                || settings
                    .shot_tick
                    .is_some_and(|tick| run.current.tick >= tick)
        }
    };
    if due && state.shot == Shot::Waiting {
        state.shot = Shot::In(settings.shot_wait);
    }
    match state.shot {
        Shot::In(0) => {
            commands
                .spawn(Screenshot::primary_window())
                .observe(save_to_disk(path.clone()));
            println!(
                "screenshot at tick {} → {}",
                run.current.tick,
                path.display()
            );
            state.shot = Shot::Taken;
            state.exit_in = Some(30);
        }
        Shot::In(frames) => state.shot = Shot::In(frames - 1),
        Shot::Waiting | Shot::Taken => {}
    }
}
// ANCHOR_END: take_screenshot

// ANCHOR: count_down
fn count_down(mut state: ResMut<CaptureState>, mut exit: MessageWriter<AppExit>) {
    match &mut state.exit_in {
        Some(0) => {
            exit.write(AppExit::Success);
        }
        Some(frames) => *frames -= 1,
        None => {}
    }
}
// ANCHOR_END: count_down
