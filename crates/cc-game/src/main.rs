//! `cc-game`: play a course.
//!
//! ```sh
//! cargo run -p cc-game                                  # the menu, on training
//! cargo run -p cc-game -- --course gaps
//! cargo run -p cc-game -- --record /tmp/my.tape.ron     # keep your run
//! cargo run -p cc-game -- --tape crates/cc-sim/tests/golden/training.golden.ron
//! cargo run -p cc-game -- --tape … --screenshot /tmp/shot.png --shot-tick 600
//! cargo run -p cc-game -- --link '?course=training&tape=…'   # race a shared run
//! ```
//!
//! In a browser (`web/build.sh`), the page's query string is the link.

use std::path::PathBuf;
use std::process::ExitCode;

use bevy::prelude::*;
use cc_game::capture::{CapturePlugin, CaptureSettings};
use cc_game::character::CharacterPlugin;
use cc_game::debug::{DebugPlugin, DebugView};
use cc_game::drum::DrumPlugin;
use cc_game::editor::{EditorPlugin, EditorStart};
use cc_game::flow::{FlowPlugin, FlowSettings};
use cc_game::hud::HudPlugin;
use cc_game::keyboard::KeyboardPlugin;
use cc_game::lab::{LabPlugin, Tab};
use cc_game::run::{Ghost, GhostOrigin, GhostRun, InputSource, Phase, RunPlugin};
use cc_game::solver::{SolveMode, SolverPlugin};
use cc_game::store::{self, Store};
use cc_game::view::{CameraZoom, ViewPlugin};
use cc_share::{CourseRef, Link};
use cc_sim::{Course, Tape, Track};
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
    /// Take the screenshot this many frames after it is due.
    #[arg(long, default_value_t = 0)]
    shot_wait: u32,
    /// Exit when the run ends.
    #[arg(long)]
    exit_on_end: bool,
    /// Start with the debug view hidden.
    #[arg(long)]
    no_debug: bool,
    /// Race this tape as the ghost (a .tape.ron or a golden file).
    #[arg(long)]
    ghost: Option<PathBuf>,
    /// Play a share link: a whole URL or its query string (quote it in the shell).
    #[arg(long, conflicts_with = "course")]
    link: Option<String>,
    /// Keep no best runs: load none from ~/.conquer-course/, save none.
    #[arg(long)]
    fresh: bool,
    /// Printed in front of share links, e.g. the address of the web build.
    #[arg(long, default_value = "")]
    share_base: String,
    /// Open the World Editor at once (Step 6).
    #[arg(long)]
    edit: bool,
    /// With --edit: start "make it easier" (`easier`) or "suggest fixes" (`fix`).
    #[arg(long, requires = "edit")]
    edit_run: Option<String>,
    /// Take the screenshot this many seconds after the start, instead of at a tick.
    #[arg(long)]
    shot_after: Option<f32>,
    /// Open the Dojo and Labs on a tab: jump, swing, energy, search, timing or
    /// determinism (Step 7).
    #[arg(long)]
    lab: Option<String>,
    /// Follow the runner this many times closer than usual (e.g. 3 for a close-up
    /// of the character).
    #[arg(long, default_value_t = 1.0)]
    zoom: f32,
    /// Hide the HUD, the drum lane and the screens: pictures of the scene alone.
    #[arg(long)]
    no_ui: bool,
}
// ANCHOR_END: args

// ANCHOR: launch
/// Everything the app is built from, read from the command line or from the page.
struct Launch {
    course: Course,
    source: InputSource,
    ghost: Option<GhostRun>,
    flow: FlowSettings,
    capture: CaptureSettings,
    debug: bool,
    edit: EditorStart,
    start_editing: bool,
    /// Open the lab on this tab at start.
    lab: Option<Tab>,
    zoom: f32,
}

/// The course of a link, and the run in it as a ghost. A named course is the
/// built-in one (or, natively, the file in assets/courses/); the tape must have been
/// recorded on it, and the referee replays it before it may race.
fn open_link(text: &str) -> Result<(Course, Option<GhostRun>), String> {
    let link = Link::parse(text).map_err(|e| format!("link: {e}"))?;
    let course = match &link.course {
        CourseRef::Named(name) => cc_game::load_course(name)?,
        CourseRef::Inline(course) => course.clone(),
    };
    link.check_course(&course)
        .map_err(|e| format!("link: {e}"))?;
    let track = Track::new(&course);
    let ghost = link
        .tape
        .map(|tape| GhostRun::new(&track, tape, GhostOrigin::Shared))
        .transpose()
        .map_err(|e| format!("link: {e}"))?;
    Ok((course, ghost))
}
// ANCHOR_END: launch

// ANCHOR: native_launch
fn native_launch(args: Args) -> Result<Launch, String> {
    let (course, mut ghost) = match &args.link {
        Some(link) => open_link(link)?,
        None => (cc_game::load_course(&args.course)?, None),
    };
    let track = Track::new(&course);
    // ANCHOR: source
    // A tape recorded on another course would replay as nonsense: refuse it.
    let tape_for_course = |path: &PathBuf| -> Result<Tape, String> {
        let tape = cc_game::load_tape(path)?;
        if tape.course != course.fingerprint() {
            return Err(format!("{} was recorded on another course", path.display()));
        }
        Ok(tape)
    };
    let source = match &args.tape {
        None => InputSource::Live,
        Some(path) => InputSource::Replay(tape_for_course(path)?),
    };
    // ANCHOR_END: source
    if let Some(path) = &args.ghost {
        let tape = tape_for_course(path)?;
        ghost = Some(
            GhostRun::new(&track, tape, GhostOrigin::File)
                .map_err(|e| e.to_string())?,
        );
    }
    Ok(Launch {
        course,
        source,
        ghost,
        flow: FlowSettings {
            store: if args.fresh {
                Store::Off
            } else {
                Store::default_for_platform()
            },
            share_base: args.share_base,
            notice: None,
        },
        capture: CaptureSettings {
            record: args.record,
            screenshot: args.screenshot,
            shot_tick: args.shot_tick,
            shot_wait: args.shot_wait,
            shot_after: args.shot_after,
            exit_on_end: args.exit_on_end,
            hide_ui: args.no_ui,
        },
        debug: !args.no_debug,
        edit: match args.edit_run.as_deref() {
            Some("easier") => EditorStart::Easier,
            Some("fix") => EditorStart::Fix,
            Some(other) => {
                return Err(format!("--edit-run: easier or fix, not {other}"));
            }
            None => EditorStart::Nothing,
        },
        start_editing: args.edit,
        lab: match args.lab.as_deref() {
            Some(name) => {
                Some(Tab::named(name).ok_or(format!("--lab: no tab {name}"))?)
            }
            None => None,
        },
        zoom: args.zoom,
    })
}
// ANCHOR_END: native_launch

// ANCHOR: web_launch
/// In a browser: the page's query string, if it holds a link. A bad link must not
/// leave a blank page, so it falls back to the training course with a notice.
fn web_launch() -> Launch {
    let query = store::page_query().unwrap_or_default();
    let linked = query.contains("course=") || query.contains("custom=");
    let (course, ghost, notice) = match linked.then(|| open_link(&query)) {
        Some(Ok((course, ghost))) => (course, ghost, None),
        Some(Err(e)) => (default_course(), None, Some(e)),
        None => (default_course(), None, None),
    };
    // `&edit` opens the World Editor; `&edit=easier` or `&edit=fix` also starts a
    // helper (Step 6). A link ignores keys it doesn't know, so this one is ours.
    let edit = query
        .trim_start_matches('?')
        .split('&')
        .find_map(|pair| pair.strip_prefix("edit"));
    Launch {
        course,
        source: InputSource::Live,
        ghost,
        flow: FlowSettings {
            store: Store::default_for_platform(),
            share_base: String::new(),
            notice,
        },
        capture: CaptureSettings::default(),
        debug: true,
        edit: match edit {
            Some("=easier") => EditorStart::Easier,
            Some("=fix") => EditorStart::Fix,
            _ => EditorStart::Nothing,
        },
        start_editing: edit.is_some(),
        // `&lab=search` opens the Dojo and Labs on a tab.
        lab: query
            .trim_start_matches('?')
            .split('&')
            .find_map(|pair| pair.strip_prefix("lab="))
            .and_then(Tab::named),
        zoom: 1.0,
    }
}

fn default_course() -> Course {
    cc_game::builtin_courses()[0].1.clone()
}
// ANCHOR_END: web_launch

fn main() -> ExitCode {
    let launch = if cfg!(target_arch = "wasm32") {
        web_launch()
    } else {
        match native_launch(Args::parse()) {
            Ok(launch) => launch,
            Err(e) => {
                eprintln!("error: {e}");
                return ExitCode::FAILURE;
            }
        }
    };
    run(launch)
}

// ANCHOR: app
fn run(launch: Launch) -> ExitCode {
    // A replay starts at once (scripts, screenshots); play starts at the menu.
    let start = match launch.source {
        InputSource::Replay(_) => Phase::Running,
        InputSource::Live if launch.start_editing => Phase::Edit,
        InputSource::Live if launch.lab.is_some() => Phase::Lab,
        InputSource::Live => Phase::Menu,
    };
    let mut app = App::new();
    app.add_plugins(DefaultPlugins.set(WindowPlugin {
        primary_window: Some(Window {
            title: format!("ConquerCourse · {}", cc_game::display_name(&launch.course)),
            // In a browser: draw into the page's canvas and follow its size.
            canvas: Some("#game".to_string()),
            fit_canvas_to_parent: true,
            ..default()
        }),
        ..default()
    }))
    .add_plugins((
        RunPlugin {
            course: launch.course,
            source: launch.source,
            start,
        },
        KeyboardPlugin,
        ViewPlugin,
        CharacterPlugin,
        DebugPlugin,
        HudPlugin,
        FlowPlugin(launch.flow),
        CapturePlugin(launch.capture),
        SolverPlugin(SolveMode::for_platform()),
        DrumPlugin,
        EditorPlugin(launch.edit),
        LabPlugin(launch.lab.unwrap_or_default()),
    ))
    .insert_resource(Ghost(launch.ghost))
    .insert_resource(CameraZoom(launch.zoom))
    .insert_resource(DebugView {
        enabled: launch.debug,
    });
    match app.run() {
        AppExit::Success => ExitCode::SUCCESS,
        AppExit::Error(_) => ExitCode::FAILURE,
    }
}
// ANCHOR_END: app
