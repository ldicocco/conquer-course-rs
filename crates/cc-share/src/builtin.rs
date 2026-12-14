//! The built-in courses, compiled in (Step 4; moved here from `cc-game` in Step 9).
//!
//! A link names a built-in course (`?course=training`), and the server ranks runs on
//! the built-in courses (Step 9): the name and the course must be the same in every
//! copy of the game and on the server. They all compile these files in, so they are.

use std::sync::OnceLock;

use cc_sim::Course;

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
    builtin_by_fingerprint(course.fingerprint()).map(|(name, _)| name)
}

/// The built-in course with this fingerprint, and its name. The server asks for every
/// run it ranks, so the fingerprints are computed once.
pub fn builtin_by_fingerprint(
    fingerprint: u64,
) -> Option<(&'static str, &'static Course)> {
    static FINGERPRINTS: OnceLock<Vec<u64>> = OnceLock::new();
    let fingerprints = FINGERPRINTS.get_or_init(|| {
        builtin_courses()
            .iter()
            .map(|(_, c)| c.fingerprint())
            .collect()
    });
    builtin_courses()
        .iter()
        .zip(fingerprints)
        .find(|&(_, &f)| f == fingerprint)
        .map(|((name, course), _)| (*name, course))
}

/// The built-in course with this name.
pub fn builtin_course(name: &str) -> Option<&'static Course> {
    builtin_courses()
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, course)| course)
}
// ANCHOR_END: builtin
