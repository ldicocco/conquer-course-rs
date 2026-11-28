//! "Make it easier" and "suggest fixes" against the referee: every course they return
//! is valid and clearable, its route replays to a finish, and they only move pieces
//! they are allowed to move.

use std::path::Path;

use cc_sim::{Course, Outcome, Piece, Track, replay};
use cc_solve::tune::{anchor, extent, nudge};
use cc_solve::{FixSettings, MakeEasier, SuggestFixes};

fn course(name: &str) -> Course {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(format!("../../assets/courses/{name}.course.ron"));
    let text = std::fs::read_to_string(path).unwrap();
    Course::parse_with(&text, ron::from_str).unwrap()
}

#[test]
fn nudge_moves_every_kind_of_piece_by_its_anchor() {
    let pieces = [
        Piece::Ground {
            x0: 1.0,
            x1: 2.0,
            top: 0.0,
        },
        Piece::Wall {
            x0: 1.0,
            x1: 2.0,
            top: 1.0,
        },
        Piece::LowBeam {
            x0: 1.0,
            x1: 2.0,
            bottom: 1.0,
            thickness: 0.4,
        },
        Piece::WarpedWall {
            x0: 1.0,
            x1: 2.0,
            top: 4.0,
        },
        Piece::Bars {
            x0: 1.0,
            y: 2.5,
            spacing: 0.8,
            count: 4,
        },
        Piece::Rope {
            x: 1.0,
            top: 7.0,
            length: 4.0,
        },
        Piece::Trampoline {
            x0: 1.0,
            x1: 2.0,
            top: 0.2,
            restitution: 0.8,
        },
        Piece::Cannon {
            x: 1.0,
            y: 1.0,
            radius: 0.3,
            speed: 8.0,
            every_ticks: 150,
            range: 20.0,
        },
    ];
    for piece in pieces {
        let moved = nudge(&piece, 0.5, -0.25);
        let (a, b) = (anchor(&piece), anchor(&moved));
        assert_eq!((b.0 - a.0, b.1 - a.1), (0.5, -0.25), "{piece:?}");
        let (e, f) = (extent(&piece), extent(&moved));
        assert_eq!((f.0 - e.0, f.1 - e.1), (0.5, 0.5), "{piece:?}");
    }
}

// ANCHOR: easier_test
#[test]
fn make_easier_widens_the_narrowest_window_and_keeps_a_route() {
    // A wall that takes a jump and a grab of its top: lowering it makes the grab
    // easier, and the hill climb finds that. (At 3.1 m the window is already as wide
    // as lowering makes it; further rounds then only make the route faster.)
    let tall = Course {
        name: "Tall".into(),
        seed: 0,
        spawn: (1.0, 0.0),
        finish_x: 25.0,
        kill_y: -6.0,
        params: Default::default(),
        pieces: vec![
            Piece::Ground {
                x0: 0.0,
                x1: 30.0,
                top: 0.0,
            },
            Piece::Wall {
                x0: 12.0,
                x1: 12.6,
                top: 3.2,
            },
        ],
    };
    let mut search = MakeEasier::new(&tall);
    let result = loop {
        if let Some(found) = search.run(50_000) {
            break found.clone();
        }
    };
    let (before, _) = result.before.narrowest.unwrap();
    let (after, _) = result.after.narrowest.unwrap();
    assert!(after > before, "{before} -> {after}");
    assert!(!result.changes.is_empty());
    result.course.validate().unwrap();
}
// ANCHOR_END: easier_test

// ANCHOR: fix_test
#[test]
fn suggested_fixes_are_clearable_and_local() {
    let broken = course("broken");
    let settings = FixSettings {
        chains: 1,
        steps: 60,
        ..FixSettings::default()
    };
    let mut fixer = SuggestFixes::new(&broken, settings);
    while !fixer.run(50_000) {}
    let stuck = fixer.stuck().unwrap();
    assert_eq!(stuck.ticks, None);
    assert!(!fixer.proposals().is_empty());
    for p in fixer.proposals() {
        // The referee replays the route to a finish on the proposed course.
        let track = Track::new(&p.course);
        let (_, summary) = replay(&track, &p.route.tape, 72_000).unwrap();
        assert_eq!(summary.outcome, Outcome::Finished);
        // Only pieces near where the course stopped runners moved.
        for c in &p.changes {
            let (x0, x1) = extent(&c.before);
            assert!(x1 >= stuck.farthest - settings.behind, "{c:?}");
            assert!(x0 <= stuck.farthest + settings.ahead, "{c:?}");
        }
    }
}
// ANCHOR_END: fix_test

#[test]
// ANCHOR: seed_test
fn the_same_seed_gives_the_same_fixes() {
    let broken = course("broken");
    let settings = FixSettings {
        chains: 1,
        steps: 60,
        seed: 0,
        ..FixSettings::default()
    };
    // Sliced differently, the same work: the seed and the counter decide every
    // random number, not the order in which frames happen to arrive.
    let run = |mut budget: usize| {
        let mut fixer = SuggestFixes::new(&broken, settings);
        while !fixer.run(budget) {
            budget = budget * 3 % 50_000 + 1_000;
        }
        fixer.proposals().to_vec()
    };
    let fixes = run(1_000);
    assert!(!fixes.is_empty());
    assert_eq!(fixes, run(37_000));
}
// ANCHOR_END: seed_test
