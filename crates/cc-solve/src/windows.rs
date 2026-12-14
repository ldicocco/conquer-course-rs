//! Timing windows (Step 5): how far each press of a route can move and still leave
//! the course clearable.
//!
//! A press is moved one tick at a time, earlier and later. The presses before it stay
//! where they are; the run is played up to the moved press, and a small search asks
//! whether the route's remaining presses, the same keys in the same order, can still
//! be played at some ticks to the finish: a player adapts the timing of what follows,
//! not the keys. The window is the run of ticks around the press for which they can.
//! Its width is how precise a player has to be; the narrowest window of a route is its
//! hardest moment.

use std::ops::RangeInclusive;

use cc_sim::{Mode, Track};

use crate::plan::{Plan, Press, run_plan, state_at};
use crate::search::{Limits, Search, Status, Strategy};

// ANCHOR: window
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Window {
    pub press: Press,
    /// How many ticks earlier the press still lets the run finish.
    pub early: u32,
    /// How many ticks later.
    pub late: u32,
}

impl Window {
    /// Ticks in the window, the press's own included.
    pub fn width(&self) -> u32 {
        self.early + self.late + 1
    }

    /// The ticks the press may fall on.
    pub fn ticks(&self) -> RangeInclusive<u32> {
        self.press.tick.saturating_sub(self.early)..=self.press.tick + self.late
    }
}

/// Each probe's search may expand this many nodes; past it, the moved press counts as
/// a miss. A miss is the safe answer: a window is never shown wider than it is. At
/// 4,000 nodes, misses made some windows 1 tick wide that are about 90 wide; from
/// 100,000 to 1,000,000 no window of the eight courses changes.
const PROBE_NODES: usize = 100_000;

/// A moved press must still let the run finish within this many ticks of the route:
/// a quarter of a second. Without it, a jump over a cannonball would have a window of
/// any width, since a hit only knocks the runner back.
pub const PACE_TICKS: u32 = 30;
// ANCHOR_END: window

// ANCHOR: window_search
/// The windows of a route's presses, measured a slice at a time: a game can spread
/// the work over frames, as it does the search (Chapter 14).
pub struct WindowSearch {
    track: Track,
    plan: Plan,
    reach: u32,
    /// The route's own time plus `PACE_TICKS`.
    max_ticks: u32,
    done: Vec<Window>,
    /// The window of the press being measured, so far.
    early: u32,
    late: u32,
    probing_late: bool,
    /// The probe in progress, if any.
    probe: Option<Box<Search>>,
}

/// A probe of one moved press.
enum Probe {
    /// Decided without a search: the moved press finished, fell, or is out of range.
    Known(bool),
    /// A search to run: can the rest of the route still be played?
    Search(Box<Search>),
}

impl WindowSearch {
    /// Measure at most `reach` ticks each way. `max_ticks` is the longest run the plan
    /// may take; the windows allow its own time plus `PACE_TICKS`.
    pub fn new(track: &Track, plan: Plan, reach: u32, max_ticks: u32) -> WindowSearch {
        let route = run_plan(track, &plan, max_ticks).0.tick;
        WindowSearch {
            track: track.clone(),
            plan,
            reach,
            max_ticks: route + PACE_TICKS,
            done: Vec::new(),
            early: 0,
            late: 0,
            probing_late: false,
            probe: None,
        }
    }

    /// The next probe of press `i`: moved one tick farther on the current side. The
    /// presses before it stay; the ones after it become the script.
    fn next_probe(&self, i: usize) -> Probe {
        let presses = &self.plan.presses;
        let press = presses[i];
        let d = if self.probing_late {
            self.late
        } else {
            self.early
        } + 1;
        let floor = presses[..i].last().map_or(0, |p| p.tick + 1);
        let tick = if self.probing_late {
            Some(press.tick + d)
        } else {
            press.tick.checked_sub(d).filter(|&t| t >= floor)
        };
        let Some(tick) = tick.filter(|_| d <= self.reach) else {
            return Probe::Known(false);
        };
        let mut prefix = Plan {
            presses: presses[..=i].to_vec(),
        };
        prefix.presses[i].tick = tick;
        let s = state_at(&self.track, &prefix, tick + 1);
        match s.mode {
            Mode::Finished => Probe::Known(s.tick <= self.max_ticks),
            Mode::Fallen => Probe::Known(false),
            _ => {
                let limits = Limits {
                    max_nodes: PROBE_NODES,
                    max_ticks: self.max_ticks,
                };
                let rest = presses[i + 1..].iter().map(|p| p.choice).collect();
                let search =
                    Search::resume(&self.track, s, prefix, Strategy::QUICK, limits)
                        .with_script(rest);
                Probe::Search(Box::new(search))
            }
        }
    }

    /// The press being measured moved one tick farther on the current side, or not.
    fn record(&mut self, press: Press, fits: bool) {
        match (fits, self.probing_late) {
            (true, false) => self.early += 1,
            (true, true) => self.late += 1,
            (false, false) => self.probing_late = true,
            (false, true) => {
                self.done.push(Window {
                    press,
                    early: self.early,
                    late: self.late,
                });
                (self.early, self.late, self.probing_late) = (0, 0, false);
            }
        }
    }

    /// Spend about `budget` node expansions. `Some` with every window once all are
    /// measured.
    pub fn run(&mut self, budget: usize) -> Option<&[Window]> {
        let mut left = budget;
        while left > 0 {
            let i = self.done.len();
            let Some(&press) = self.plan.presses.get(i) else {
                break;
            };
            let fits = match self.probe.take() {
                Some(mut search) => {
                    let chunk = left.min(1_000);
                    left -= chunk;
                    match search.run(chunk) {
                        Status::Searching => {
                            self.probe = Some(search);
                            continue;
                        }
                        status => matches!(status, Status::Solved(_)),
                    }
                }
                None => {
                    // Playing the prefix costs about as much as expanding a node.
                    left -= 1;
                    match self.next_probe(i) {
                        Probe::Known(fits) => fits,
                        Probe::Search(search) => {
                            self.probe = Some(search);
                            continue;
                        }
                    }
                }
            };
            self.record(press, fits);
        }
        (self.done.len() == self.plan.presses.len()).then_some(&self.done)
    }
}

/// Every window at once.
pub fn timing_windows(
    track: &Track,
    plan: &Plan,
    reach: u32,
    max_ticks: u32,
) -> Vec<Window> {
    let mut search = WindowSearch::new(track, plan.clone(), reach, max_ticks);
    loop {
        if let Some(windows) = search.run(100_000) {
            return windows.to_vec();
        }
    }
}
// ANCHOR_END: window_search

// ANCHOR: difficulty
/// A route's difficulty, from its windows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Difficulty {
    pub presses: usize,
    /// The narrowest window, in ticks: the hardest moment of the route.
    pub narrowest: u32,
    /// The average window, in ticks.
    pub mean: f32,
}

pub fn difficulty(windows: &[Window]) -> Option<Difficulty> {
    let narrowest = windows.iter().map(Window::width).min()?;
    let total: u32 = windows.iter().map(Window::width).sum();
    Some(Difficulty {
        presses: windows.len(),
        narrowest,
        mean: total as f32 / windows.len() as f32,
    })
}
// ANCHOR_END: difficulty
