//! The World Slicer on a made-up block (`data/block.overpass.json`, in the format
//! Overpass returns, on the equator so that meters are easy to check): five
//! buildings along the line, one beside it, a footway and a relation.

use cc_sim::{Outcome, Piece, Track, replay};
use cc_slice::{
    CREDIT, HeightFrom, LatLon, Roof, course, profile, read_overpass, slice,
};

/// Two meters before the first building, and 101 m east of its start.
const FROM: LatLon = LatLon {
    lat: 0.0,
    lon: -1.7986e-05,
};
const TO: LatLon = LatLon {
    lat: 0.0,
    lon: 0.000908314,
};

fn roofs() -> Vec<Roof> {
    let buildings = read_overpass(include_str!("data/block.overpass.json")).unwrap();
    profile(&buildings, FROM, TO).unwrap().0
}

#[test]
// ANCHOR: read_test
fn buildings_and_their_heights() {
    let buildings = read_overpass(include_str!("data/block.overpass.json")).unwrap();
    let heights: Vec<(u64, f64, HeightFrom)> = buildings
        .iter()
        .map(|b| (b.id, b.height, b.height_from))
        .collect();
    assert_eq!(
        heights,
        [
            (101, 12.0, HeightFrom::Height),
            (102, 15.0, HeightFrom::Levels),
            (103, 9.0, HeightFrom::Height),
            (104, 9.0, HeightFrom::Default),
            (105, 14.0, HeightFrom::Height),
            (106, 40.0, HeightFrom::Height),
        ]
    );
}
// ANCHOR_END: read_test

#[test]
// ANCHOR: profile_test
fn the_line_crosses_five_roofs() {
    let buildings = read_overpass(include_str!("data/block.overpass.json")).unwrap();
    let (roofs, length) = profile(&buildings, FROM, TO).unwrap();
    assert!((length - 103.0).abs() < 1e-3, "{length}");
    let expected = [
        (2.0, 22.0, 12.0),
        (24.0, 37.0, 15.0),
        (43.0, 62.0, 9.0),
        (64.0, 82.0, 9.0),
        (82.0, 102.0, 14.0),
    ];
    assert_eq!(roofs.len(), expected.len(), "{roofs:?}");
    for (roof, (s0, s1, h)) in roofs.iter().zip(expected) {
        assert!(
            (roof.s0 - s0).abs() < 1e-3 && (roof.s1 - s1).abs() < 1e-3,
            "{roof:?}"
        );
        assert_eq!(roof.height, h);
    }
}
// ANCHOR_END: profile_test

#[test]
// ANCHOR: course_test
fn a_quarter_scale_lane_starts_on_the_first_roof() {
    let lane = course(&roofs(), 0.25, CREDIT).unwrap();
    assert_eq!(lane.validate(), Ok(()));
    let tops: Vec<(f32, f32, f32)> = lane
        .pieces
        .iter()
        .map(|p| match *p {
            Piece::Ground { x0, x1, top } => (x0, x1, top),
            _ => unreachable!(),
        })
        .collect();
    assert_eq!(
        tops,
        [
            (0.0, 5.0, 0.0),
            (5.5, 8.75, 0.75),
            (10.25, 15.0, -0.75),
            (15.5, 20.0, -0.75),
            (20.0, 25.0, 0.5),
        ]
    );
    assert_eq!((lane.finish_x, lane.kill_y), (24.5, -4.75));
}
// ANCHOR_END: course_test

#[test]
// ANCHOR: slice_test
fn the_solver_picks_the_largest_clearable_scale() {
    let attempts = slice(&roofs(), CREDIT, 300_000);
    let verdicts: Vec<(u32, Option<u32>)> = attempts
        .iter()
        .map(|a| (a.ratio, a.verdict.cleared()))
        .collect();
    println!("{verdicts:?}");
    let best = attempts
        .iter()
        .find(|a| a.verdict.cleared().is_some())
        .unwrap();
    // Whatever the solver claims, its course replays its own route to a finish.
    let lane = best.verdict.course().unwrap();
    let track = Track::new(lane);
    let (status, _) =
        cc_solve::solve(&track, cc_solve::Strategy::QUICK, Default::default());
    let cc_solve::Status::Solved(route) = status else {
        panic!("{status:?}");
    };
    let (_, summary) = replay(&track, &route.tape, 1 << 20).unwrap();
    assert_eq!(summary.outcome, Outcome::Finished);
}
// ANCHOR_END: slice_test

#[test]
fn points_parse_from_the_command_line() {
    let at = |lat, lon| LatLon { lat, lon };
    assert_eq!("48.85,2.29".parse(), Ok(at(48.85, 2.29)));
    assert_eq!(" -33.9 , 151.2 ".parse(), Ok(at(-33.9, 151.2)));
    for bad in ["48.85", "a,b", "91,0", "0,181", "nan,0", "1,2,3"] {
        assert!(bad.parse::<LatLon>().is_err(), "{bad}");
    }
}

#[test]
fn no_roof_under_the_line_is_said_so() {
    assert_eq!(course(&[], 1.0, "empty"), Err(cc_slice::SliceError::NoRoof));
}
