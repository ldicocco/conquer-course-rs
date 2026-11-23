//! `cc-game`: play a course.
//!
//! ```sh
//! cargo run -p cc-game                                  # the training course
//! cargo run -p cc-game -- --course gaps
//! cargo run -p cc-game -- --record /tmp/my.tape.ron     # keep your run
//! cargo run -p cc-game -- --tape crates/cc-sim/tests/golden/training.golden.ron
//! cargo run -p cc-game -- --tape … --screenshot /tmp/shot.png --shot-tick 600
//! ```

use std::path::PathBuf;
use std::process::ExitCode;

use bevy::prelude::*;
use cc_game::capture::{CapturePlugin, CaptureSettings};
use cc_game::debug::DebugPlugin;
use cc_game::hud::HudPlugin;
use cc_game::keyboard::KeyboardPlugin;
use cc_game::run::{InputSource, RunPlugin};
use cc_game::view::ViewPlugin;
use clap::Parser;

// ANCHOR: args
#[derive(Parser)]
#[command(about = "Play a ConquerCourse course")]
struct Args {
    /// Course name in assets/courses/ or a path.
    #[arg(long, default_value = "training")]
    course: String,
    /// Replay this tape (a .tape.ron or a golden file) instead of reading the keyboard.
    #[arg(long)]
    tape: Option<PathBuf>,
    /// Write the run's tape here when it ends.
    #[arg(long)]
    record: Option<PathBuf>,
    /// Save a screenshot here, then exit.
    #[arg(long)]
    screenshot: Option<PathBuf>,
    /// Tick of the screenshot (default, and at the latest: when the run ends).
    #[arg(long)]
    shot_tick: Option<u32>,
    /// Exit when the run ends.
    #[arg(long)]
    exit_on_end: bool,
    /// Start with the debug view hidden.
    #[arg(long)]
    no_debug: bool,
}
// ANCHOR_END: args

fn main() -> ExitCode {
    let args = Args::parse();
    let course = match cc_game::load_course(&args.course) {
        Ok(course) => course,
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::FAILURE;
        }
    };
    // ANCHOR: source
    let source = match &args.tape {
        None => InputSource::Live,
        Some(path) => match cc_game::load_tape(path) {
            Ok(tape) if tape.course == course.fingerprint() => {
                InputSource::Replay(tape)
            }
            Ok(_) => {
                eprintln!("error: {} was recorded on another course", path.display());
                return ExitCode::FAILURE;
            }
            Err(e) => {
                eprintln!("error: {e}");
                return ExitCode::FAILURE;
            }
        },
    };
    // ANCHOR_END: source

    // ANCHOR: app
    let mut app = App::new();
    app.add_plugins(DefaultPlugins.set(WindowPlugin {
        primary_window: Some(Window {
            title: format!("ConquerCourse · {}", course.name),
            ..default()
        }),
        ..default()
    }))
    .add_plugins((
        RunPlugin { course, source },
        KeyboardPlugin,
        ViewPlugin,
        DebugPlugin,
        HudPlugin,
        CapturePlugin(CaptureSettings {
            record: args.record,
            screenshot: args.screenshot,
            shot_tick: args.shot_tick,
            exit_on_end: args.exit_on_end,
        }),
    ));
    if args.no_debug {
        app.insert_resource(cc_game::debug::DebugView { enabled: false });
    }
    match app.run() {
        AppExit::Success => ExitCode::SUCCESS,
        AppExit::Error(_) => ExitCode::FAILURE,
    }
    // ANCHOR_END: app
}
