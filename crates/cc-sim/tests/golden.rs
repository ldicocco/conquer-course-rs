//! Golden replays: each committed tape must reproduce its recorded result bit for bit.
//!
//! A failure means the simulator's behavior changed. If the change was deliberate,
//! regenerate with `cargo run -p cc-cli -- golden --write` and commit the new files
//! together with the change; otherwise it is a determinism bug.

use std::path::Path;

use cc_sim::{Course, Golden, Track, replay};

#[test]
// ANCHOR: golden_test
fn golden_tapes_replay_exactly() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let dir = root.join("tests/golden");
    let mut checked = 0;
    let mut entries: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(Result::ok)
        .collect();
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let path = entry.path();
        if !path.to_string_lossy().ends_with(".golden.ron") {
            continue;
        }
        let golden: Golden =
            ron::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        // Recorded tapes obey what a tape from a link is checked for (Step 4).
        golden.tape.check().unwrap();
        let course_path = root.join("../../assets/courses").join(&golden.course_file);
        let text = std::fs::read_to_string(&course_path).unwrap();
        let course = Course::parse_with(&text, ron::from_str).unwrap();
        let track = Track::new(&course);
        let (_, got) = replay(&track, &golden.tape, 72_000).unwrap();
        assert_eq!(got, golden.expected, "{}", path.display());
        checked += 1;
    }
    assert!(
        checked >= 8,
        "expected at least 8 golden files, found {checked}"
    );
}
// ANCHOR_END: golden_test

#[test]
// ANCHOR: wrong_course
fn a_tape_is_rejected_on_another_course() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let golden: Golden = ron::from_str(
        &std::fs::read_to_string(root.join("tests/golden/training.golden.ron"))
            .unwrap(),
    )
    .unwrap();
    let text =
        std::fs::read_to_string(root.join("../../assets/courses/flat.course.ron"))
            .unwrap();
    let track = Track::new(&Course::parse_with(&text, ron::from_str).unwrap());
    assert!(replay(&track, &golden.tape, 72_000).is_err());
}
// ANCHOR_END: wrong_course
