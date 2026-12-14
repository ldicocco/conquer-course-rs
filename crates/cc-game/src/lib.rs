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
//! - [`board`]: the leaderboard, as a client of `cc-server` (Step 9).
//! - [`sky`], [`film`]: time of day, and films of a run with a scripted camera
//!   (Step 10); the first-person camera is in [`view`].

// ANCHOR: allow
// The determinism lint in clippy.toml protects the referee (cc-sim). The game only
// draws and smooths (camera, pose), and nothing it computes flows back into a run, so
// std's float functions are fine here.
#![allow(clippy::disallowed_methods)]
// ANCHOR_END: allow

pub mod board;
pub mod capture;
pub mod character;
pub mod debug;
pub mod drum;
pub mod edit;
pub mod editor;
pub mod film;
pub mod flow;
pub mod hud;
pub mod keyboard;
pub mod lab;
pub mod run;
pub mod sky;
pub mod solver;
pub mod store;
pub mod view;
pub mod work;

use std::error::Error;
use std::fmt;
use std::path::{Path, PathBuf};

use cc_sim::{Course, Golden, Tape};

// ANCHOR: builtin
/// The built-in courses live in `cc-share` since Step 9: the server compiles the same
/// files in, so a link's `course=training` and a ranked run on it mean the same course
/// in every copy of the game and on the server.
pub use cc_share::builtin::{BUILTIN, builtin_course, builtin_courses, builtin_name};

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

/// Why a course or a tape did not load.
#[derive(Debug)]
pub enum LoadError {
    /// Neither a file nor a built-in course has this name.
    NoCourse(String),
    /// A file that could not be read or parsed, and why.
    File(PathBuf, Box<dyn Error + Send + Sync>),
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LoadError::NoCourse(name) => write!(f, "no course named {name}"),
            LoadError::File(path, e) => write!(f, "{}: {e}", path.display()),
        }
    }
}

// The message already includes the cause, so `source` stays `None`.
impl Error for LoadError {}

/// A name that is not one of a fixed few (a tab, a time of day, a camera, an editor
/// helper), from the command line or the page's query string.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnknownName {
    pub name: String,
    /// The names there are, e.g. `side or first`.
    pub expected: &'static str,
}

impl UnknownName {
    pub fn new(name: &str, expected: &'static str) -> UnknownName {
        UnknownName {
            name: name.to_owned(),
            expected,
        }
    }
}

impl fmt::Display for UnknownName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: expected {}", self.name, self.expected)
    }
}

impl Error for UnknownName {}

/// For `map_err`: an error from reading or parsing the file at `path`.
fn at<E: Into<Box<dyn Error + Send + Sync>>>(
    path: &Path,
) -> impl FnOnce(E) -> LoadError {
    move |e| LoadError::File(path.to_path_buf(), e.into())
}

// ANCHOR: loaders
/// Load a course by name (`training`) or path, and validate it. A name that is not
/// a file is looked up by [`load_named_course`].
pub fn load_course(name: &str) -> Result<Course, LoadError> {
    let direct = Path::new(name);
    if cfg!(target_arch = "wasm32") || !direct.is_file() {
        return load_named_course(name);
    }
    read_course(direct)
}

/// Load a course by name only, never as a path (a link names its course). Natively, it
/// is read from `assets/courses/` when the file is there, so an edited course plays
/// without a rebuild; otherwise (and always in the browser) it is the built-in copy.
pub fn load_named_course(name: &str) -> Result<Course, LoadError> {
    let path = courses_dir().join(format!("{name}.course.ron"));
    if cfg!(target_arch = "wasm32") || !path.is_file() {
        return builtin_course(name)
            .cloned()
            .ok_or_else(|| LoadError::NoCourse(name.to_owned()));
    }
    read_course(&path)
}

fn read_course(path: &Path) -> Result<Course, LoadError> {
    let text = std::fs::read_to_string(path).map_err(at(path))?;
    Course::parse_with(&text, ron::from_str).map_err(at(path))
}
// ANCHOR_END: loaders

// ANCHOR: load_tape
/// Load a tape from a `.tape.ron` file or from a golden file.
pub fn load_tape(path: &Path) -> Result<Tape, LoadError> {
    let text = std::fs::read_to_string(path).map_err(at(path))?;
    if let Ok(golden) = ron::from_str::<Golden>(&text) {
        return Ok(golden.tape);
    }
    ron::from_str::<Tape>(&text).map_err(at(path))
}
// ANCHOR_END: load_tape
