//! Every golden run survives a trip through a share link: the tape that comes back
//! replays to the same result, bit for bit, with the course named or carried inline.

use std::path::Path;

use cc_share::{CourseRef, Link};
use cc_sim::{Course, Golden, Track, replay};

#[test]
// ANCHOR: golden_links
fn golden_runs_survive_a_link() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let dir = root.join("crates/cc-sim/tests/golden");
    let files: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    for file in &files {
        let text = std::fs::read_to_string(file).unwrap();
        let golden: Golden = ron::from_str(&text).unwrap();
        let path = root.join("assets/courses").join(&golden.course_file);
        let text = std::fs::read_to_string(path).unwrap();
        let course = Course::parse_with(&text, ron::from_str).unwrap();
        let name = golden.course_file.trim_end_matches(".course.ron");
        for course_ref in [
            CourseRef::Named(name.to_string()),
            CourseRef::Inline(course.clone()),
        ] {
            let link = Link {
                course: course_ref,
                tape: Some(golden.tape.clone()),
            };
            let back = link.to_string().parse::<Link>().unwrap();
            let carried = match &back.course {
                CourseRef::Named(_) => course.clone(),
                CourseRef::Inline(inline) => inline.clone(),
            };
            back.check_course(&carried).unwrap();
            let tape = back.tape.unwrap();
            let (_, got) = replay(&Track::new(&carried), &tape, 72_000).unwrap();
            assert_eq!(got, golden.expected, "{name}");
        }
    }
    assert!(files.len() >= 8);
}
// ANCHOR_END: golden_links
