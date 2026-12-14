//! The Labs (Step 7): computer-science lessons on the referee and the solver.

use std::collections::VecDeque;

use cc_sim::{Course, Input, SimState, Tape, Track, step};
use cc_solve::{Limits, Plan, Search, Stats, Status, Strategy, run_plan};

// ANCHOR: search
/// One strategy's attempt at a course.
#[derive(Clone, Debug)]
pub struct Attempt {
    pub strategy: Strategy,
    pub stats: Stats,
    /// The route's time, ticks, if it found one.
    pub ticks: Option<u32>,
    /// Where the search looked: (tick, x) of the states it kept, at most `sample`.
    pub explored: Vec<(u32, f32)>,
}

/// Each strategy on the same course with the same node limit, one after the other,
/// resumably: `run(budget)` expands about `budget` nodes and returns the attempts once
/// all three are done.
pub struct Comparison {
    track: Track,
    max_nodes: usize,
    sample: usize,
    /// The strategies still to run, in order.
    pending: VecDeque<Strategy>,
    current: Option<(Strategy, Search)>,
    done: Vec<Attempt>,
}

impl Comparison {
    pub fn new(course: &Course, max_nodes: usize, sample: usize) -> Comparison {
        Comparison {
            track: Track::new(course),
            max_nodes,
            sample,
            pending: VecDeque::from([
                Strategy::Greedy,
                Strategy::QUICK,
                Strategy::AStar,
            ]),
            current: None,
            done: Vec::new(),
        }
    }

    pub fn run(&mut self, budget: usize) -> Option<&[Attempt]> {
        let mut left = budget;
        while left > 0 {
            let Some((strategy, search)) = &mut self.current else {
                let Some(strategy) = self.pending.pop_front() else {
                    break;
                };
                let limits = Limits {
                    max_nodes: self.max_nodes,
                    ..Limits::default()
                };
                let search = Search::new(&self.track, strategy, limits);
                self.current = Some((strategy, search));
                continue;
            };
            let chunk = left.min(10_000);
            left -= chunk;
            let ticks = match search.run(chunk) {
                Status::Searching => continue,
                Status::Solved(route) => Some(route.ticks),
                Status::NoRoute | Status::OutOfNodes => None,
            };
            let all = search.explored();
            let every = all.len().div_ceil(self.sample.max(1)).max(1);
            self.done.push(Attempt {
                strategy: *strategy,
                stats: search.stats(),
                ticks,
                explored: all.step_by(every).map(|s| (s.tick, s.x)).collect(),
            });
            self.current = None;
        }
        (self.pending.is_empty() && self.current.is_none()).then_some(&self.done)
    }
}

/// All three at once: greedy, weighted A*, A*.
pub fn compare(course: &Course, max_nodes: usize, sample: usize) -> Vec<Attempt> {
    let mut comparison = Comparison::new(course, max_nodes, sample);
    loop {
        if let Some(done) = comparison.run(100_000) {
            return done.to_vec();
        }
    }
}
// ANCHOR_END: search

// ANCHOR: timing
/// The timing map: the outcome of a plan with two of its presses moved, on a grid of
/// offsets. `cells[i][j]` is the finish tick (or `None`, no finish) with press `a`
/// moved by `offsets[i]` and press `b` by `offsets[j]`; the other presses stay.
/// `timing_map` gives `None` if the plan has no press `a` or `b`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TimingMap {
    pub offsets: Vec<i32>,
    pub cells: Vec<Vec<Option<u32>>>,
}

/// The map a row at a time: a row is 81 replays of the plan, a few milliseconds.
pub struct TimingSearch {
    track: Track,
    plan: Plan,
    a: usize,
    b: usize,
    map: TimingMap,
}

impl TimingSearch {
    pub fn new(
        track: &Track,
        plan: &Plan,
        a: usize,
        b: usize,
        reach: i32,
    ) -> Option<Self> {
        (a.max(b) < plan.presses.len()).then(|| TimingSearch {
            track: track.clone(),
            plan: plan.clone(),
            a,
            b,
            map: TimingMap {
                offsets: (-reach..=reach).collect(),
                cells: Vec::new(),
            },
        })
    }

    /// The outcome with press `a` moved by `da` and press `b` by `db`.
    fn cell(&self, da: i32, db: i32) -> Option<u32> {
        let mut moved = self.plan.clone();
        let shifted = |tick: u32, d: i32| tick.checked_add_signed(d);
        moved.presses[self.a].tick = shifted(self.plan.presses[self.a].tick, da)?;
        moved.presses[self.b].tick = shifted(self.plan.presses[self.b].tick, db)?;
        moved.presses.sort_by_key(|p| p.tick);
        let (end, _) = run_plan(&self.track, &moved, 72_000);
        (end.mode == cc_sim::Mode::Finished).then_some(end.tick)
    }

    /// Compute the next row; the whole map once every row is done.
    pub fn run(&mut self) -> Option<&TimingMap> {
        let rows = self.map.offsets.len();
        if let Some(&da) = self.map.offsets.get(self.map.cells.len()) {
            let row = self
                .map
                .offsets
                .iter()
                .map(|&db| self.cell(da, db))
                .collect();
            self.map.cells.push(row);
        }
        (self.map.cells.len() == rows).then_some(&self.map)
    }
}

/// The whole map at once; `None` if the plan has no press `a` or `b`.
pub fn timing_map(
    track: &Track,
    plan: &Plan,
    a: usize,
    b: usize,
    reach: i32,
) -> Option<TimingMap> {
    let mut search = TimingSearch::new(track, plan, a, b, reach)?;
    loop {
        if let Some(map) = search.run() {
            return Some(map.clone());
        }
    }
}
// ANCHOR_END: timing

// ANCHOR: determinism
/// Two runs of a tape compared tick by tick.
pub struct Divergence {
    /// The final hashes of the two runs.
    pub hashes: (u64, u64),
    /// The first tick at which the states differ in any bit, if any.
    pub first: Option<u32>,
    /// How far apart the feet are, m, each tick until both runs end.
    pub distance: Vec<(u32, f32)>,
    /// The ticks at which each run ended, and whether it finished.
    pub ends: [(u32, bool); 2],
}

/// The tape with one button flipped on one tick: pressed where it was not, or not
/// pressed where it was. The smallest change of input there is.
pub fn flip(tape: &Tape, tick: u32, button: Input) -> Tape {
    let last = tape.changes.last().map_or(0, |&(t, _)| t);
    let mut out = Tape::new(tape.course);
    for t in 0..=last.max(tick) + 1 {
        let held = tape.input_at(t);
        let input = if t == tick { held ^ button } else { held };
        out.record(t, input);
    }
    out
}

/// Replay two tapes side by side on one course.
pub fn diverge(track: &Track, a: &Tape, b: &Tape, max_ticks: u32) -> Divergence {
    let mut s = [SimState::spawn(track), SimState::spawn(track)];
    let tapes = [a, b];
    let mut first = None;
    let mut distance = Vec::new();
    while (!s[0].mode.is_final() || !s[1].mode.is_final())
        && s[0].tick.max(s[1].tick) < max_ticks
    {
        for (state, tape) in s.iter_mut().zip(tapes) {
            if !state.mode.is_final() {
                let input: Input = tape.input_at(state.tick);
                step(track, state, input);
            }
        }
        let tick = s[0].tick.max(s[1].tick);
        if first.is_none() && s[0] != s[1] {
            first = Some(tick);
        }
        distance.push((tick, (s[0].x - s[1].x).abs()));
    }
    Divergence {
        hashes: (s[0].hash(), s[1].hash()),
        first,
        distance,
        ends: s
            .each_ref()
            .map(|state| (state.tick, state.mode == cc_sim::Mode::Finished)),
    }
}
// ANCHOR_END: determinism
