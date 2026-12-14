//! Search over decision points (Step 5): greedy best-first and A*.
//!
//! A node is a state of the referee and the presses that led to it. From a node, the
//! base policy runs for up to [`WINDOW`] ticks; at every one of those ticks each
//! useful choice (jump, slide, grab, let go) makes a child, and the state after the
//! whole window makes one more. A child is a state one tick after a press, so the
//! search decides *what* to press and *on which tick*, and never searches the ticks
//! in which nothing is decided.
//!
//! The search is resumable: [`Search::run`] expands at most a given number of nodes
//! and returns, so a game can call it once per frame without stalling (Chapter 14).

use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap};
use std::fmt;
use std::hash::{BuildHasherDefault, Hasher};

use cc_sim::{DT, Mode, SimState, TICK_HZ, Tape, Track, step};

use crate::plan::{Plan, Press, run_plan};
use crate::policy::{Choice, base_input};

// ANCHOR: constants
/// Ticks of base policy between two nodes when nothing is pressed: 0.2 s. Presses can
/// fall on any of these ticks.
pub const WINDOW: u32 = 24;

/// Quantization of the duplicate check: states closer than this are the same node.
const POS: f32 = 0.02;
const VEL: f32 = 0.05;
const ANGLE: f32 = 0.01;
// ANCHOR_END: constants

// ANCHOR: types
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Strategy {
    /// Best-first by distance to the finish: fast to find a route, not the fastest
    /// route.
    Greedy,
    /// Best-first by ticks so far plus a lower bound on the ticks left: the fastest
    /// route the decisions allow.
    AStar,
    /// A* with the bound multiplied by `tenths / 10` (15: 1.5): it trusts progress
    /// more than time, so it expands far fewer nodes, and its route is at most that
    /// many times slower than A*'s (in practice, within a tick on seven courses, and 7
    /// ticks slower on bars).
    Weighted { tenths: u16 },
}

impl Strategy {
    /// Fast enough for a probe or a live verdict, and close to A*.
    pub const QUICK: Strategy = Strategy::Weighted { tenths: 15 };
}

impl fmt::Display for Strategy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Strategy::Greedy => f.write_str("greedy"),
            Strategy::AStar => f.write_str("A*"),
            Strategy::Weighted { tenths } => {
                write!(f, "weighted A* (w = {}.{})", tenths / 10, tenths % 10)
            }
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// Give up after this many nodes (memory: about 100 bytes each).
    pub max_nodes: usize,
    /// No run longer than this.
    pub max_ticks: u32,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            max_nodes: 2_000_000,
            max_ticks: 2 * 60 * TICK_HZ,
        }
    }
}

/// A route to the finish: its plan, the tape it plays, and its time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Solution {
    pub plan: Plan,
    pub tape: Tape,
    pub ticks: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    /// Not finished: call [`Search::run`] again.
    Searching,
    Solved(Solution),
    /// Every reachable decision was tried; none finishes.
    NoRoute,
    /// The node limit was reached before an answer.
    OutOfNodes,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stats {
    /// Nodes taken from the open list and expanded.
    pub expanded: u64,
    /// Children kept (not duplicates).
    pub generated: u64,
    /// Children dropped because an equal state was already reached as early.
    pub duplicates: u64,
    /// Simulator steps, all included.
    pub steps: u64,
    /// The farthest x any state reached: where the course stops a failed search.
    pub farthest: f32,
    /// The largest move of the center of mass along x in one tick, m: A*'s heuristic
    /// is sound only while this stays within `speed_bound × DT` (plus `GRAB_SLACK`
    /// on the tick of a grab).
    pub max_step: f32,
}
// ANCHOR_END: types

// ANCHOR: speed_bound
/// The fastest the center of mass can move along x, m/s: A*'s heuristic divides the
/// distance left by it, and it must never be too low, or the heuristic would
/// overestimate.
///
/// Running and flying are capped at `run_speed` (the air only steers toward it, and a
/// release keeps the swing's speed). A swing is capped by its angle: the center of
/// mass, at L = grip + `swing_length` from the hold, is fastest at the bottom, with at
/// most the energy of the highest angle plus a quarter swing of pumping:
/// v² ≤ 2gL(1 − cos θmax) + 2·a_pump·L·θmax.
pub fn speed_bound(track: &Track) -> f32 {
    let p = &track.params;
    let theta = p.max_swing_angle;
    let swing = |grip: f32| {
        let l = grip + p.swing_length;
        (2.0 * p.gravity * l * (1.0 - libm::cosf(theta))
            + 2.0 * p.pump_accel * l * theta)
            .sqrt()
    };
    track
        .holds
        .iter()
        .flat_map(|h| [swing(0.0), swing(h.length)])
        .fold(p.run_speed, f32::max)
}

/// A grab puts the center of mass on the line from the hold, `swing_length` from it,
/// so a hand that takes a bar from closer than that pushes the body away from the
/// bar: forward, if the bar is behind. Measured with plain A* on the bars course:
/// 0.3089 m in one tick, 0.2506 m more than the 0.0583 m of a tick at 7 m/s (with
/// the 1 m arm of Steps 3–8, at most 8 cm). Not a speed, a distance per grab: the
/// heuristic subtracts this much per hold of the course from the distance left, which
/// is sound while no route grabs more often than the course has holds.
pub const GRAB_SLACK: f32 = 0.3;

/// How far along the course a state is, m: the center of mass's x, which a release
/// never moves and a grab moves by at most `GRAB_SLACK` beyond the tick's speed (the
/// feet's x can jump by a meter when the body is hung from a bar).
pub fn progress(track: &Track, s: &SimState) -> f32 {
    s.center_of_mass(track).0
}
// ANCHOR_END: speed_bound

// ANCHOR: key
/// A state, quantized for the duplicate check. Two states with the same key are
/// treated as the same node; the one reached at the earlier tick is kept.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Key {
    body: [i32; 4],
    tick: u32,
    mode: [i32; 6],
    flags: u64,
}

fn q(v: f32, step: f32) -> i32 {
    (v / step).round() as i32
}

/// `with_tick`: courses with cannons, where where-you-are does not decide what
/// happens next without when-you-are (the balls are a formula of the tick).
fn key(s: &SimState, with_tick: bool) -> Key {
    let hand = |h: cc_sim::Hand| i32::from(h == cc_sim::Hand::Right);
    let mode = match s.mode {
        Mode::Running => [0, 0, 0, 0, 0, 0],
        Mode::Airborne => [1, 0, 0, 0, 0, 0],
        Mode::Sliding { ticks_left } => [2, i32::from(ticks_left), 0, 0, 0, 0],
        Mode::Stumbling { ticks_left } => [3, i32::from(ticks_left), 0, 0, 0, 0],
        Mode::Fallen => [4, 0, 0, 0, 0, 0],
        Mode::Finished => [5, 0, 0, 0, 0, 0],
        Mode::WallRun => [6, 0, 0, 0, 0, 0],
        Mode::Hanging {
            hold,
            hand: h,
            grip,
            angle,
            omega,
        } => [
            7,
            i32::from(hold),
            hand(h),
            q(grip, POS),
            q(angle, ANGLE),
            q(omega, VEL),
        ],
        Mode::Ledge {
            hand: h,
            x,
            top,
            face,
        } => [8, hand(h), q(x, POS), q(top, POS), i32::from(face), 0],
    };
    let [g0, g1] = s.grab_buffer;
    let flags = u64::from(s.prev_input.0)
        | u64::from(s.coyote) << 16
        | u64::from(s.jump_buffer) << 24
        | u64::from(g0) << 32
        | u64::from(g1) << 40
        | u64::from(s.bracing) << 48
        | u64::from(s.facing.cast_unsigned()) << 56;
    Key {
        body: [q(s.x, POS), q(s.y, POS), q(s.vx, VEL), q(s.vy, VEL)],
        tick: if with_tick { s.tick } else { 0 },
        mode,
        flags,
    }
}

/// FxHash's mixing step: fast, and the same on every run (std's default hasher is
/// seeded randomly; the search never iterates the map, so only speed is at stake).
#[derive(Default)]
struct Fx(u64);

impl Hasher for Fx {
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.write_u64(u64::from(b));
        }
    }

    fn write_u64(&mut self, v: u64) {
        self.0 = (self.0.rotate_left(5) ^ v).wrapping_mul(0x517c_c1b7_2722_0a95);
    }

    fn write_u32(&mut self, v: u32) {
        self.write_u64(u64::from(v));
    }

    fn write_i32(&mut self, v: i32) {
        self.write_u64(u64::from(v.cast_unsigned()));
    }

    fn write_usize(&mut self, v: usize) {
        self.write_u64(v as u64);
    }

    fn finish(&self) -> u64 {
        self.0
    }
}
// ANCHOR_END: key

// ANCHOR: node
struct Node {
    state: SimState,
    parent: u32,
    /// The press that made this node, if any (a pass has none).
    press: Option<Press>,
    /// Presses on the path to this node.
    presses: u16,
}

/// What reaching a state cost: ticks first, then presses. Of two routes equally fast,
/// the one with fewer presses is kept, so a route has no presses that change nothing
/// (on flat ground a jump costs no time, and many routes would tie).
type Cost = (u32, u16);

/// An entry of the open list. The heap pops the lowest `priority`; among equals the
/// fewest presses, then the highest `g` (the deepest node, closest to an answer),
/// then the oldest.
#[derive(PartialEq, Eq)]
struct Entry {
    priority: u32,
    presses: u16,
    g: u32,
    node: u32,
}

impl Ord for Entry {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .priority
            .cmp(&self.priority)
            .then(other.presses.cmp(&self.presses))
            .then(self.g.cmp(&other.g))
            .then(other.node.cmp(&self.node))
    }
}

impl PartialOrd for Entry {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
// ANCHOR_END: node

// ANCHOR: search
pub struct Search {
    track: Track,
    strategy: Strategy,
    limits: Limits,
    /// Ticks per meter at the speed bound: A*'s heuristic is distance × this.
    ticks_per_m: f32,
    /// Distance the grabs ahead may cover beyond the speed bound, m.
    slack: f32,
    with_tick: bool,
    /// The presses that led to the root, when the search starts mid-run.
    prefix: Vec<Press>,
    /// If set, the only choices allowed, in this order, all of them (timing windows).
    script: Option<Vec<Choice>>,
    nodes: Vec<Node>,
    open: BinaryHeap<Entry>,
    /// The lowest cost at which each quantized state was reached.
    best: HashMap<Key, Cost, BuildHasherDefault<Fx>>,
    status: Status,
    stats: Stats,
}

impl Search {
    pub fn new(track: &Track, strategy: Strategy, limits: Limits) -> Search {
        Search::resume(
            track,
            SimState::spawn(track),
            Plan::default(),
            strategy,
            limits,
        )
    }

    /// Search from the middle of a run: `start` must be the state `prefix` reaches
    /// (`state_at(track, &prefix, start.tick)`), and a solution's plan is the prefix
    /// followed by the presses found. Timing windows use it to ask "can the run still
    /// finish from here?".
    pub fn resume(
        track: &Track,
        start: SimState,
        prefix: Plan,
        strategy: Strategy,
        limits: Limits,
    ) -> Search {
        let mut search = Search {
            ticks_per_m: 1.0 / (speed_bound(track) * DT),
            slack: GRAB_SLACK * track.holds.len() as f32,
            with_tick: !track.cannons.is_empty(),
            track: track.clone(),
            strategy,
            limits,
            prefix: prefix.presses,
            script: None,
            nodes: Vec::new(),
            open: BinaryHeap::new(),
            best: HashMap::default(),
            status: Status::Searching,
            stats: Stats {
                farthest: start.x,
                ..Stats::default()
            },
        };
        search.add(start, 0, None, 0);
        search
    }

    // ANCHOR: script
    /// Allow only these choices, in this order, and count a finish only once all of
    /// them are used: "can these presses, at some ticks, still finish the course?"
    /// Must be set before the first [`Search::run`].
    pub fn with_script(mut self, script: Vec<Choice>) -> Search {
        self.script = Some(script);
        self
    }
    // ANCHOR_END: script

    pub fn status(&self) -> &Status {
        &self.status
    }

    pub fn stats(&self) -> Stats {
        self.stats
    }

    pub fn strategy(&self) -> Strategy {
        self.strategy
    }

    // ANCHOR: explored
    /// Every state the search kept, in the order it kept them (Step 7: the Search Lab
    /// draws where a strategy looked).
    pub fn explored(&self) -> impl ExactSizeIterator<Item = &SimState> {
        self.nodes.iter().map(|n| &n.state)
    }
    // ANCHOR_END: explored

    /// The open list's order. A*: ticks so far plus the fewest ticks the distance
    /// left can take. Greedy: the distance left alone, in millimeters.
    fn priority(&self, s: &SimState) -> u32 {
        let left = (self.track.finish_x - progress(&self.track, s)).max(0.0);
        let bound = (left - self.slack).max(0.0) * self.ticks_per_m;
        match self.strategy {
            Strategy::AStar => s.tick + bound.ceil() as u32,
            Strategy::Weighted { tenths } => {
                let w = f32::from(tenths) / 10.0;
                s.tick + (w * bound).ceil() as u32
            }
            Strategy::Greedy => (left * 1000.0) as u32,
        }
    }

    /// Keep a child unless it fell, or its state was already reached at no more cost.
    fn add(
        &mut self,
        state: SimState,
        parent: u32,
        press: Option<Press>,
        presses: u16,
    ) {
        if state.mode == Mode::Fallen {
            return;
        }
        let k = self.key(&state, presses);
        let cost = (state.tick, presses);
        if self.best.get(&k).is_some_and(|&best| best <= cost) {
            self.stats.duplicates += 1;
            return;
        }
        self.best.insert(k, cost);
        self.stats.farthest = self.stats.farthest.max(state.x);
        let node = u32::try_from(self.nodes.len()).expect("fewer than 2^32 nodes");
        self.open.push(Entry {
            priority: self.priority(&state),
            presses,
            g: state.tick,
            node,
        });
        self.nodes.push(Node {
            state,
            parent,
            press,
            presses,
        });
        self.stats.generated += 1;
    }
    // ANCHOR_END: search

    // ANCHOR: run
    /// Expand at most `budget` nodes, then return the status. Call again while it is
    /// [`Status::Searching`].
    pub fn run(&mut self, budget: usize) -> &Status {
        for _ in 0..budget {
            if self.status != Status::Searching {
                break;
            }
            let Some(entry) = self.open.pop() else {
                self.status = Status::NoRoute;
                break;
            };
            let node = self.node(entry.node);
            let state = &node.state;
            // A state reached again, cheaper, after this entry was queued: skip it.
            let k = self.key(state, node.presses);
            if self
                .best
                .get(&k)
                .is_some_and(|&best| best < (state.tick, node.presses))
            {
                continue;
            }
            if state.mode == Mode::Finished {
                // With a script, a finish counts only once every press is used.
                let unused = self
                    .script
                    .as_ref()
                    .is_some_and(|script| script.len() != usize::from(node.presses));
                if unused {
                    continue;
                }
                let solution = self.solution(entry.node);
                self.status = Status::Solved(solution);
                break;
            }
            if self.nodes.len() >= self.limits.max_nodes {
                self.status = Status::OutOfNodes;
                break;
            }
            self.expand(entry.node);
        }
        &self.status
    }
    // ANCHOR_END: run

    // ANCHOR: expand
    /// The children of a node: every useful choice on every tick of the window, and
    /// the state after the window.
    fn expand(&mut self, parent: u32) {
        self.stats.expanded += 1;
        let node = self.node(parent);
        let mut s = node.state.clone();
        let presses = node.presses;
        for _ in 0..WINDOW {
            if s.tick >= self.limits.max_ticks {
                return;
            }
            let base = base_input(&self.track, &s);
            let from = progress(&self.track, &s);
            for choice in Choice::ALL {
                if !choice.useful(&self.track, &s) {
                    continue;
                }
                let Some(input) = choice.input(base, &s) else {
                    continue;
                };
                if self.script.as_ref().is_some_and(|script| {
                    script.get(usize::from(presses)) != Some(&choice)
                }) {
                    continue;
                }
                let mut child = s.clone();
                step(&self.track, &mut child, input);
                self.count_step(from, &child);
                let press = Press {
                    tick: s.tick,
                    choice,
                };
                self.add(child, parent, Some(press), presses.saturating_add(1));
            }
            step(&self.track, &mut s, base);
            self.count_step(from, &s);
            if s.mode.is_final() {
                // A finish (or a fall) inside the window ends the pass here.
                self.add(s, parent, None, presses);
                return;
            }
        }
        self.add(s, parent, None, presses);
    }
    // ANCHOR_END: expand

    /// A node by its id (ids are `u32`, so an entry of the open list stays small).
    fn node(&self, id: u32) -> &Node {
        // A `u32` always fits a `usize` on the targets the game builds for.
        &self.nodes[id as usize]
    }

    /// The duplicate check's key. With a script, where in the script a state is
    /// matters as much as the state: the same place with fewer presses used is not
    /// "cheaper", it is somewhere else.
    fn key(&self, s: &SimState, presses: u16) -> Key {
        let mut k = key(s, self.with_tick);
        if self.script.is_some() {
            k.mode[5] = i32::from(presses);
        }
        k
    }

    /// Count a step to `after` from a state whose [`progress`] was `from`, m.
    fn count_step(&mut self, from: f32, after: &SimState) {
        self.stats.steps += 1;
        if !after.mode.is_final() {
            let dx = progress(&self.track, after) - from;
            self.stats.max_step = self.stats.max_step.max(dx.abs());
        }
    }

    // ANCHOR: solution
    /// The presses on the path to `node`, played again from the spawn. The replay
    /// must end in the node's own state: the search and the plan share every function
    /// that decides a tick.
    fn solution(&self, node: u32) -> Solution {
        let mut presses = Vec::new();
        let mut i = node;
        while i != 0 {
            let n = self.node(i);
            presses.extend(n.press);
            i = n.parent;
        }
        presses.reverse();
        let plan = Plan {
            presses: [self.prefix.as_slice(), &presses].concat(),
        };
        let (end, tape) = run_plan(&self.track, &plan, self.limits.max_ticks);
        debug_assert_eq!(end, self.node(node).state);
        Solution {
            ticks: end.tick,
            plan,
            tape,
        }
    }
    // ANCHOR_END: solution
}

// ANCHOR: solve
/// Search until there is an answer.
pub fn solve(track: &Track, strategy: Strategy, limits: Limits) -> (Status, Stats) {
    let mut search = Search::new(track, strategy, limits);
    while *search.run(10_000) == Status::Searching {}
    (search.status().clone(), search.stats())
}
// ANCHOR_END: solve
