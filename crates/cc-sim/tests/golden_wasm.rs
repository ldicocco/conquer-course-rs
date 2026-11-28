//! The golden replays again, on WebAssembly (Step 4).
//!
//! The browser build runs this same simulator, so its runs must give the same bits.
//! Run with:
//!
//! ```sh
//! cargo test -p cc-sim --target wasm32-unknown-unknown --test golden_wasm
//! ```
//!
//! `.cargo/config.toml` makes `wasm-bindgen-test-runner` the runner, which runs the
//! module in node. There is no file system there, so the course and golden files are
//! compiled in.
#![cfg(target_arch = "wasm32")]

use cc_sim::{Course, Golden, Track, replay};
use wasm_bindgen_test::wasm_bindgen_test;

// ANCHOR: embedded
/// `(course file, golden file)` for every golden tape, compiled in.
macro_rules! goldens {
    ($($name:literal),+ $(,)?) => {
        [$((
            include_str!(concat!("../../../assets/courses/", $name, ".course.ron")),
            include_str!(concat!("golden/", $name, ".golden.ron")),
        )),+]
    };
}

const GOLDENS: [(&str, &str); 8] = goldens![
    "flat", "gaps", "training", "warped", "bars", "rope", "bounce", "cannons",
];
// ANCHOR_END: embedded

#[wasm_bindgen_test]
// ANCHOR: wasm_test
fn golden_tapes_replay_exactly_on_wasm32() {
    for (course, golden) in GOLDENS {
        let golden: Golden = ron::from_str(golden).unwrap();
        let course = Course::parse_with(course, ron::from_str).unwrap();
        let track = Track::new(&course);
        let (_, got) = replay(&track, &golden.tape, 72_000).unwrap();
        assert_eq!(got, golden.expected, "{}", golden.course_file);
    }
}
// ANCHOR_END: wasm_test
