//! The ConquerCourse game shell (Step 2): Bevy around `cc-sim`.
//!
//! - [`run`]: the simulator stepped at 120 Hz in `FixedUpdate`. Headless; tests use it
//!   alone.
//! - [`keyboard`]: keys → held-button mask (leafwing-input-manager).
//! - [`view`]: the course in 3D, the figures placed between ticks; the camera.
//! - [`character`]: the runner and the ghost as a rigged glTF character, posed from
//!   the state, hands put on holds by IK (Step 8).
//! - [`debug`]: hitbox, velocity and predicted paths (Tab).
//! - [`hud`]: text on screen.
//! - [`capture`]: record tapes, screenshots, exit: for scripts.
//! - [`flow`]: menu, countdown, results, best runs and share links (Step 4).
//! - [`store`]: where best runs are kept, and the browser's address bar (Step 4).
//! - [`solver`]: the course solved in the background; the ideal ghost (Step 5).
//! - [`drum`]: the drum lane, the route's presses as notes (Step 5).
//! - [`editor`], [`edit`], [`work`]: the World Editor (Step 6).
//! - [`lab`]: the Dojo and the Labs (Step 7).

// ANCHOR: allow
// The determinism lint in clippy.toml protects the referee (cc-sim). The game only
// draws and smooths (camera, pose), and nothing it computes flows back into a run, so
// std's float functions are fine here.
#![allow(clippy::disallowed_methods)]
// ANCHOR_END: allow

pub mod capture;
pub mod character;
pub mod debug;
pub mod drum;
pub mod edit;
pub mod editor;
pub mod flow;
pub mod hud;
pub mod keyboard;
pub mod lab;
pub mod run;
pub mod solver;
pub mod store;
pub mod view;
pub mod work;

use std::fmt::Display;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use cc_sim::{Course, Golden, Tape};

// ANCHOR: builtin
/// The built-in courses, compiled in: the browser has no file system, and a share
/// link names a course only if every copy of the game has the same one.
macro_rules! builtin {
    ($($name:literal),+ $(,)?) => {
        [$((
            $name,
            include_str!(concat!("../../../assets/courses/", $name, ".course.ron")),
        )),+]
    };
}

/// `(name, RON)`, in the order of the menu.
pub const BUILTIN: [(&str, &str); 8] = builtin![
    "training", "flat", "gaps", "warped", "bars", "rope", "bounce", "cannons",
];

/// The built-in courses, parsed once.
pub fn builtin_courses() -> &'static [(&'static str, Course)] {
    static COURSES: OnceLock<Vec<(&'static str, Course)>> = OnceLock::new();
    COURSES.get_or_init(|| {
        BUILTIN
            .iter()
            .map(|&(name, text)| {
                let course = Course::parse_with(text, ron::from_str)
                    .unwrap_or_else(|e| panic!("built-in course {name}: {e}"));
                (name, course)
            })
            .collect()
    })
}

/// The name of the built-in course with this fingerprint, if any.
pub fn builtin_name(course: &Course) -> Option<&'static str> {
    let fingerprint = course.fingerprint();
    builtin_courses()
        .iter()
        .find(|(_, c)| c.fingerprint() == fingerprint)
        .map(|&(name, _)| name)
}

/// A course's name for the screen. Shared courses carry no name (shared content has
/// no free text), so they are called by their fingerprint.
pub fn display_name(course: &Course) -> String {
    if course.name.is_empty() {
        format!("Shared course {:08x}", course.fingerprint() >> 32)
    } else {
        course.name.clone()
    }
}
// ANCHOR_END: builtin

/// `assets/courses/` of the workspace.
pub fn courses_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/courses")
}

/// An error message prefixed with the path it came from.
fn at(path: &Path, e: impl Display) -> String {
    format!("{}: {e}", path.display())
}

// ANCHOR: loaders
/// Load a course by name (`training`) or path, and validate it. Natively, a name is
/// read from `assets/courses/` when the file is there, so an edited course plays
/// without a rebuild; otherwise (and always in the browser) it is the built-in copy.
pub fn load_course(name: &str) -> Result<Course, String> {
    let direct = PathBuf::from(name);
    let path = if direct.is_file() {
        direct
    } else {
        courses_dir().join(format!("{name}.course.ron"))
    };
    if cfg!(target_arch = "wasm32") || !path.is_file() {
        return builtin_courses()
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, course)| course.clone())
            .ok_or_else(|| format!("no course named {name}"));
    }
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
