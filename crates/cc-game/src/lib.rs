//! The ConquerCourse game shell (Step 2): Bevy around `cc-sim`.
//!
//! - [`run`]: the simulator stepped at 120 Hz in `FixedUpdate`. Headless; tests use it
//!   alone.
//! - [`keyboard`]: keys → held-button mask (leafwing-input-manager).
//! - [`view`]: the course and the runner in 3D, interpolated between ticks; the camera.
//! - [`debug`]: hitbox, velocity and predicted paths (Tab).
//! - [`hud`]: text on screen.
//! - [`capture`]: record tapes, screenshots, exit: for scripts.

// ANCHOR: allow
// The determinism lint in clippy.toml protects the referee (cc-sim). The game only
// draws and smooths (camera, pose), and nothing it computes flows back into a run, so
// std's float functions are fine here.
#![allow(clippy::disallowed_methods)]
// ANCHOR_END: allow

pub mod capture;
pub mod debug;
pub mod hud;
pub mod keyboard;
pub mod run;
pub mod view;

use std::fmt::Display;
use std::path::{Path, PathBuf};

use cc_sim::{Course, Golden, Tape};

/// `assets/courses/` of the workspace.
pub fn courses_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/courses")
}

/// An error message prefixed with the path it came from.
fn at(path: &Path, e: impl Display) -> String {
    format!("{}: {e}", path.display())
}

// ANCHOR: loaders
/// Load a course by name (`training`) or path, and validate it.
pub fn load_course(name: &str) -> Result<Course, String> {
    let direct = PathBuf::from(name);
    let path = if direct.is_file() {
        direct
    } else {
        courses_dir().join(format!("{name}.course.ron"))
    };
    let text = std::fs::read_to_string(&path).map_err(|e| at(&path, e))?;
    Course::parse_with(&text, ron::from_str).map_err(|e| at(&path, e))
}
// ANCHOR_END: loaders

// ANCHOR: load_tape
/// Load a tape from a `.tape.ron` file or from a golden file.
pub fn load_tape(path: &Path) -> Result<Tape, String> {
    let text = std::fs::read_to_string(path).map_err(|e| at(path, e))?;
    if let Ok(golden) = ron::from_str::<Golden>(&text) {
        return Ok(golden.tape);
    }
    ron::from_str::<Tape>(&text).map_err(|e| at(path, e))
}
// ANCHOR_END: load_tape
