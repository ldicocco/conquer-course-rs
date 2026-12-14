//! Tuning courses (Step 6), by search instead of a language model: "make it easier"
//! widens the narrowest timing window by hill climbing, and "suggest fixes" makes an
//! uncleared course clearable by seeded simulated annealing. The solver judges every
//! candidate, so every proposal comes with the route that proves it.
//!
//! Both are resumable, like the search: `run(budget)` spends about `budget` node
//! expansions and returns, so the editor can work while it draws.

use cc_sim::cannon::splitmix64;
use cc_sim::{Course, Piece, Track};

use crate::plan::state_at;
use crate::search::{Limits, Search, Solution, Status, Strategy};
use crate::windows::{Window, WindowSearch};

// ANCHOR: nudge
/// The piece moved by `dx` along the course and `dy` up, m.
pub fn nudge(piece: &Piece, dx: f32, dy: f32) -> Piece {
    match *piece {
        Piece::Ground { x0, x1, top } => Piece::Ground {
            x0: x0 + dx,
            x1: x1 + dx,
            top: top + dy,
        },
        Piece::Wall { x0, x1, top } => Piece::Wall {
            x0: x0 + dx,
            x1: x1 + dx,
            top: top + dy,
        },
        Piece::LowBeam {
            x0,
            x1,
            bottom,
            thickness,
        } => Piece::LowBeam {
            x0: x0 + dx,
            x1: x1 + dx,
            bottom: bottom + dy,
            thickness,
        },
        Piece::WarpedWall { x0, x1, top } => Piece::WarpedWall {
            x0: x0 + dx,
            x1: x1 + dx,
            top: top + dy,
        },
        Piece::Bars {
            x0,
            y,
            spacing,
            count,
        } => Piece::Bars {
            x0: x0 + dx,
            y: y + dy,
            spacing,
            count,
        },
        Piece::Rope { x, top, length } => Piece::Rope {
            x: x + dx,
            top: top + dy,
            length,
        },
        Piece::Trampoline {
            x0,
            x1,
            top,
            restitution,
        } => Piece::Trampoline {
            x0: x0 + dx,
            x1: x1 + dx,
            top: top + dy,
            restitution,
        },
        Piece::Cannon {
            x,
            y,
            radius,
            speed,
            every_ticks,
            range,
        } => Piece::Cannon {
            x: x + dx,
            y: y + dy,
            radius,
            speed,
            every_ticks,
            range,
        },
    }
}

/// A piece's reference point: its start along the course and the height that
/// matters (a top, an underside, a bar, an anchor). `nudge` moves it by (dx, dy).
pub fn anchor(piece: &Piece) -> (f32, f32) {
    match *piece {
        Piece::Ground { x0, top, .. }
        | Piece::Wall { x0, top, .. }
        | Piece::WarpedWall { x0, top, .. }
        | Piece::Trampoline { x0, top, .. } => (x0, top),
        Piece::LowBeam { x0, bottom, .. } => (x0, bottom),
        Piece::Bars { x0, y, .. } => (x0, y),
        Piece::Rope { x, top, .. } => (x, top),
        Piece::Cannon { x, y, .. } => (x, y),
    }
}

/// Where a piece is along the course, from `x0` to `x1`.
pub fn extent(piece: &Piece) -> (f32, f32) {
    match *piece {
        Piece::Ground { x0, x1, .. }
        | Piece::Wall { x0, x1, .. }
        | Piece::LowBeam { x0, x1, .. }
        | Piece::WarpedWall { x0, x1, .. }
        | Piece::Trampoline { x0, x1, .. } => (x0, x1),
        Piece::Bars {
            x0, spacing, count, ..
        } => (x0, x0 + spacing * f32::from(count.saturating_sub(1))),
        Piece::Rope { x, length, .. } => (x - length, x + length),
        // A cannon fires toward the start: its balls cover the lane behind it.
        Piece::Cannon { x, range, .. } => (x - range, x),
    }
}
// ANCHOR_END: nudge

// ANCHOR: change
/// One piece of a course, before and after an edit.
#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    pub index: usize,
    pub before: Piece,
    pub after: Piece,
}

impl Change {
    /// How far the piece moved, m (along plus up).
    pub fn size(&self) -> f32 {
        let (a, b) = (anchor(&self.before), anchor(&self.after));
        (b.0 - a.0).abs() + (b.1 - a.1).abs()
    }
}

/// The changes that turn `base` into `edited`, one per piece that differs. Both must
/// have the same pieces in the same order.
pub fn changes(base: &Course, edited: &Course) -> Vec<Change> {
    base.pieces
        .iter()
        .zip(&edited.pieces)
        .enumerate()
        .filter(|(_, (a, b))| a != b)
        .map(|(index, (a, b))| Change {
            index,
            before: a.clone(),
            after: b.clone(),
        })
        .collect()
}

/// `course` with one piece moved, if the result is a valid course.
fn moved(course: &Course, index: usize, dx: f32, dy: f32) -> Option<Course> {
    let mut edited = course.clone();
    edited.pieces[index] = nudge(&course.pieces[index], dx, dy);
    edited.validate().ok().map(|()| edited)
}
// ANCHOR_END: change

// ANCHOR: score
/// What the solver says about a course.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Score {
    /// The route's time, if there is a route.
    pub ticks: Option<u32>,
    /// The farthest x the search reached (the finish, for a clearable course).
    pub farthest: f32,
    /// The narrowest timing window, ticks, and where the runner is at that press.
    pub narrowest: Option<(u32, f32)>,
}

/// A course judged by the solver a slice at a time: a quick search, then the windows
/// of its route if they are wanted.
pub struct Evaluation {
    track: Track,
    search: Search,
    windows: Option<(Solution, WindowSearch)>,
    want_windows: bool,
    route: Option<Solution>,
}

/// How far the windows of tuning are measured: a quarter of a second each way. A
/// window wider than that is easy enough; the candidates differ in the narrow ones.
const TUNE_REACH: u32 = 30;

impl Evaluation {
    pub fn new(course: &Course, want_windows: bool, max_nodes: usize) -> Evaluation {
        let track = Track::new(course);
        let limits = Limits {
            max_nodes,
            ..Limits::default()
        };
        Evaluation {
            search: Search::new(&track, Strategy::QUICK, limits),
            track,
            windows: None,
            want_windows,
            route: None,
        }
    }

    /// The route, once the search has found one.
    pub fn route(&self) -> Option<&Solution> {
        self.route.as_ref()
    }

    /// Spend about `budget` node expansions; the score once it is known.
    pub fn run(&mut self, budget: usize) -> Option<Score> {
        if let Some((route, windows)) = &mut self.windows {
            let found = windows.run(budget)?;
            let hardest = found.iter().min_by_key(|w| w.width());
            let narrowest = hardest.map(|w: &Window| {
                let s = state_at(&self.track, &route.plan, w.press.tick);
                (w.width(), s.x)
            });
            return Some(Score {
                ticks: Some(route.ticks),
                farthest: self.track.finish_x,
                narrowest,
            });
        }
        match self.search.run(budget).clone() {
            Status::Searching => None,
            Status::Solved(route) if self.want_windows => {
                let max = Limits::default().max_ticks;
                let windows =
                    WindowSearch::new(&self.track, route.plan.clone(), TUNE_REACH, max);
                self.route = Some(route.clone());
                self.windows = Some((route, windows));
                None
            }
            Status::Solved(route) => {
                let ticks = route.ticks;
                self.route = Some(route);
                Some(Score {
                    ticks: Some(ticks),
                    farthest: self.track.finish_x,
                    narrowest: None,
                })
            }
            Status::NoRoute | Status::OutOfNodes => Some(Score {
                ticks: None,
                farthest: self.search.stats().farthest,
                narrowest: None,
            }),
        }
    }
}
// ANCHOR_END: score

// ANCHOR: easier
/// The moves "make it easier" tries on each piece: 10 cm along, 5 cm up or down.
const EASIER_MOVES: [(f32, f32); 4] =
    [(-0.1, 0.0), (0.1, 0.0), (0.0, -0.05), (0.0, 0.05)];
/// Pieces this close to the hardest press are candidates, m.
const EASIER_NEAR: f32 = 6.0;
/// At most this many rounds of moves.
const EASIER_ROUNDS: usize = 25;
/// Each candidate's search may expand this many nodes.
const EVAL_NODES: usize = 300_000;

/// What "make it easier" found.
#[derive(Clone, Debug, PartialEq)]
pub struct Easier {
    pub course: Course,
    pub changes: Vec<Change>,
    pub before: Score,
    pub after: Score,
}

/// Is `a` easier than `b`? A wider narrowest window, or the same and faster. A course
/// with no route is never easier.
fn easier_than(a: &Score, b: &Score) -> bool {
    match (a.narrowest, b.narrowest, a.ticks, b.ticks) {
        (Some((wa, _)), Some((wb, _)), Some(ta), Some(tb)) => {
            wa > wb || (wa == wb && ta < tb)
        }
        (Some(_), None, Some(_), _) => true,
        _ => false,
    }
}

/// Hill climbing: in each round, try every move of every piece near the hardest press,
/// keep the best one if it widens the narrowest window, and stop when none does.
pub struct MakeEasier {
    base: Course,
    current: Course,
    score: Option<Score>,
    first: Option<Score>,
    /// The candidates of this round still to judge, and the best judged so far.
    pending: Vec<Course>,
    best: Option<(Course, Score)>,
    eval: Option<(Evaluation, Option<Course>)>,
    rounds: usize,
    done: Option<Easier>,
}

impl MakeEasier {
    pub fn new(course: &Course) -> MakeEasier {
        MakeEasier {
            base: course.clone(),
            current: course.clone(),
            score: None,
            first: None,
            pending: Vec::new(),
            best: None,
            eval: Some((Evaluation::new(course, true, EVAL_NODES), None)),
            rounds: 0,
            done: None,
        }
    }

    /// The candidates of a round: each move of each piece near the hardest press.
    fn candidates(&self, at: f32) -> Vec<Course> {
        let near = |p: &Piece| {
            let (x0, x1) = extent(p);
            x1 >= at - EASIER_NEAR && x0 <= at + EASIER_NEAR
        };
        self.current
            .pieces
            .iter()
            .enumerate()
            .filter(|(_, p)| near(p))
            .flat_map(|(i, _)| {
                EASIER_MOVES.map(|(dx, dy)| moved(&self.current, i, dx, dy))
            })
            .flatten()
            .collect()
    }

    /// Spend about `budget` node expansions; the result once there is one.
    pub fn run(&mut self, budget: usize) -> Option<&Easier> {
        let mut left = budget;
        while self.done.is_none() && left > 0 {
            let Some((eval, candidate)) = &mut self.eval else {
                self.next();
                continue;
            };
            let chunk = left.min(2_000);
            left -= chunk;
            let Some(score) = eval.run(chunk) else {
                continue;
            };
            match candidate.take() {
                // The current course, judged at the start of a round.
                None => {
                    self.first.get_or_insert(score);
                    self.score = Some(score);
                    self.pending = match score.narrowest {
                        Some((_, at)) if self.rounds < EASIER_ROUNDS => {
                            self.candidates(at)
                        }
                        _ => Vec::new(),
                    };
                    self.pending.reverse();
                    self.best = None;
                }
                Some(course) => {
                    let better = self
                        .best
                        .as_ref()
                        .map_or(self.score.as_ref(), |b| Some(&b.1));
                    if better.is_some_and(|b| easier_than(&score, b)) {
                        self.best = Some((course, score));
                    }
                }
            }
            self.eval = None;
        }
        self.done.as_ref()
    }

    /// Judge the next candidate, or end the round.
    fn next(&mut self) {
        if let Some(course) = self.pending.pop() {
            let eval = Evaluation::new(&course, true, EVAL_NODES);
            self.eval = Some((eval, Some(course)));
            return;
        }
        match self.best.take() {
            Some((course, _)) => {
                // A move that made it easier: the next round starts from there.
                self.current = course;
                self.rounds += 1;
                self.eval =
                    Some((Evaluation::new(&self.current, true, EVAL_NODES), None));
            }
            None => {
                let (Some(before), Some(after)) = (self.first, self.score) else {
                    return;
                };
                self.done = Some(Easier {
                    changes: changes(&self.base, &self.current),
                    course: self.current.clone(),
                    before,
                    after,
                });
            }
        }
    }
}
// ANCHOR_END: easier

// ANCHOR: fix
/// A clearable variant of an uncleared course.
#[derive(Clone, Debug, PartialEq)]
pub struct Proposal {
    pub course: Course,
    pub changes: Vec<Change>,
    /// The route on it.
    pub route: Solution,
}

impl Proposal {
    /// How much the course had to change, m.
    pub fn size(&self) -> f32 {
        self.changes.iter().map(Change::size).sum()
    }
}

/// Simulated annealing's settings. The defaults were measured on the broken course
/// (Chapter 17).
#[derive(Clone, Copy, Debug)]
pub struct FixSettings {
    pub seed: u64,
    /// Independent runs, each from the original course.
    pub chains: u32,
    pub steps: u32,
    /// Pieces from this far behind the stuck point to this far ahead may move, m.
    pub behind: f32,
    pub ahead: f32,
    /// A move is up to this far along or up, in steps of 5 cm.
    pub max_dx: f32,
    pub max_dy: f32,
    /// The temperature at the start, in meters of progress, and its decay per step.
    pub t0: f32,
    pub cooling: f32,
    /// Each candidate's search may expand this many nodes.
    pub nodes: usize,
    /// Polish this many of the smallest clearable courses found...
    pub polish: usize,
    /// ...and keep this many proposals, the smallest changes first.
    pub keep: usize,
}

impl Default for FixSettings {
    fn default() -> Self {
        FixSettings {
            seed: 0,
            chains: 3,
            steps: 120,
            behind: 4.0,
            ahead: 8.0,
            max_dx: 0.6,
            max_dy: 0.4,
            t0: 1.0,
            cooling: 0.97,
            nodes: 30_000,
            polish: 6,
            keep: 3,
        }
    }
}

/// The value annealing climbs: meters of progress for a course with no route; for a
/// clearable one, more than any course is long, less the size of the change.
fn energy(score: &Score, size: f32) -> f32 {
    match score.ticks {
        Some(_) => 10_000.0 - size,
        None => score.farthest,
    }
}

/// Changes rounded to millimeters: two courses with the same key are the same fix
/// (a nudge back and forth can leave a different last bit in a float).
fn fix_key(changes: &[Change]) -> Vec<(usize, i32, i32)> {
    changes
        .iter()
        .map(|c| {
            let (a, b) = (anchor(&c.before), anchor(&c.after));
            let mm = |v: f32| (v * 1000.0).round() as i32;
            (c.index, mm(b.0 - a.0), mm(b.1 - a.1))
        })
        .collect()
}

/// What the fixer is doing.
enum FixPhase {
    /// Judging the original course, to learn where it stops runners.
    Start,
    Anneal,
    /// Polishing the smallest clearable courses found, one after the other.
    Polish(Box<Polish>),
    Done,
}

/// Seeded simulated annealing over the positions of the pieces around where an
/// uncleared course stops its runners, then a polish of the best courses it found.
pub struct SuggestFixes {
    base: Course,
    settings: FixSettings,
    phase: FixPhase,
    /// The pieces that may move.
    movable: Vec<usize>,
    chain: u32,
    step: u32,
    counter: u64,
    current: Course,
    current_energy: f32,
    temperature: f32,
    eval: Option<(Evaluation, Course)>,
    /// Clearable courses met while annealing, the smallest changes first.
    found: Vec<(f32, Course)>,
    proposals: Vec<Proposal>,
    stuck: Option<Score>,
}

impl SuggestFixes {
    pub fn new(course: &Course, settings: FixSettings) -> SuggestFixes {
        SuggestFixes {
            base: course.clone(),
            settings,
            phase: FixPhase::Start,
            movable: Vec::new(),
            chain: 0,
            step: 0,
            counter: 0,
            current: course.clone(),
            current_energy: f32::NEG_INFINITY,
            temperature: settings.t0,
            eval: Some((
                Evaluation::new(course, false, settings.nodes),
                course.clone(),
            )),
            found: Vec::new(),
            proposals: Vec::new(),
            stuck: None,
        }
    }

    pub fn proposals(&self) -> &[Proposal] {
        &self.proposals
    }

    /// The original course's verdict: where runners stop.
    pub fn stuck(&self) -> Option<Score> {
        self.stuck
    }

    /// A number in [0, 1) from the seed and a counter: SplitMix64 as a counter-based
    /// generator, as for the cannons (Chapter 12).
    fn random(&mut self) -> f32 {
        self.counter += 1;
        let bits = splitmix64(self.settings.seed ^ splitmix64(self.counter));
        (bits >> 40) as f32 / (1u64 << 24) as f32
    }

    /// A random move of a random movable piece of the current course, if valid.
    fn neighbor(&mut self) -> Option<Course> {
        let last = self.movable.len().checked_sub(1)?;
        let pick = ((self.random() * self.movable.len() as f32) as usize).min(last);
        let index = self.movable[pick];
        let along = self.random() < 0.5;
        let max = if along {
            self.settings.max_dx
        } else {
            self.settings.max_dy
        };
        // A multiple of 5 cm between -max and +max, never zero.
        let steps = (max / 0.05).round().max(1.0);
        let k = ((self.random() * 2.0 - 1.0) * steps).round();
        let d = if k == 0.0 { 0.05 } else { k * 0.05 };
        let (dx, dy) = if along { (d, 0.0) } else { (0.0, d) };
        moved(&self.current, index, dx, dy)
    }

    /// Spend about `budget` node expansions; `true` once finished.
    pub fn run(&mut self, budget: usize) -> bool {
        let mut left = budget;
        while left > 0 {
            if let FixPhase::Polish(polish) = &mut self.phase {
                let chunk = left.min(2_000);
                left -= chunk;
                if let Some(done) = polish.run(chunk) {
                    self.finish_polish(done);
                }
                continue;
            }
            if matches!(self.phase, FixPhase::Done) {
                return true;
            }
            let Some((eval, candidate)) = &mut self.eval else {
                self.next();
                left = left.saturating_sub(1);
                continue;
            };
            let chunk = left.min(2_000);
            left -= chunk;
            let Some(score) = eval.run(chunk) else {
                continue;
            };
            let clearable = eval.route().is_some();
            let candidate = candidate.clone();
            self.eval = None;
            self.judge(candidate, score, clearable);
        }
        matches!(self.phase, FixPhase::Done)
    }

    /// A candidate's score is in: remember a clearable one, then accept or reject it.
    fn judge(&mut self, candidate: Course, score: Score, clearable: bool) {
        if matches!(self.phase, FixPhase::Start) {
            self.stuck = Some(score);
            if clearable {
                self.phase = FixPhase::Done; // Nothing to fix.
                return;
            }
            let (lo, hi) = (
                score.farthest - self.settings.behind,
                score.farthest + self.settings.ahead,
            );
            self.movable = self
                .base
                .pieces
                .iter()
                .enumerate()
                .filter(|(_, p)| {
                    let (x0, x1) = extent(p);
                    x1 >= lo && x0 <= hi
                })
                .map(|(i, _)| i)
                .collect();
            self.current_energy = energy(&score, 0.0);
            self.phase = FixPhase::Anneal;
            return;
        }
        let size: f32 = changes(&self.base, &candidate)
            .iter()
            .map(Change::size)
            .sum();
        if clearable {
            self.found.push((size, candidate.clone()));
            self.found.sort_by(|a, b| a.0.total_cmp(&b.0));
            self.found.dedup_by(|a, b| {
                fix_key(&changes(&self.base, &a.1))
                    == fix_key(&changes(&self.base, &b.1))
            });
            self.found.truncate(self.settings.polish);
        }
        let e = energy(&score, size);
        let accept = e >= self.current_energy
            || self.random() < libm::expf((e - self.current_energy) / self.temperature);
        if accept {
            self.current = candidate;
            self.current_energy = e;
        }
    }

    /// The next step of the current chain, the next chain, or the polish.
    fn next(&mut self) {
        if self.movable.is_empty() {
            self.phase = FixPhase::Done;
            return;
        }
        if self.step >= self.settings.steps {
            self.chain += 1;
            if self.chain >= self.settings.chains {
                self.start_polish();
                return;
            }
            self.step = 0;
            self.current = self.base.clone();
            self.current_energy = self.stuck.map_or(0.0, |s| energy(&s, 0.0));
            self.temperature = self.settings.t0;
        }
        self.step += 1;
        self.temperature *= self.settings.cooling;
        if let Some(candidate) = self.neighbor() {
            let eval = Evaluation::new(&candidate, false, self.settings.nodes);
            self.eval = Some((eval, candidate));
        }
    }

    fn start_polish(&mut self) {
        self.phase = match self.found.pop() {
            Some((_, course)) => FixPhase::Polish(Box::new(Polish::new(
                &self.base,
                course,
                self.settings.nodes,
            ))),
            None => FixPhase::Done,
        };
    }

    /// A polished course: keep it unless an equal fix is kept already.
    fn finish_polish(&mut self, (course, route): (Course, Option<Solution>)) {
        if let Some(route) = route {
            let changes = changes(&self.base, &course);
            let key = fix_key(&changes);
            if !self.proposals.iter().any(|p| fix_key(&p.changes) == key) {
                self.proposals.push(Proposal {
                    course,
                    changes,
                    route,
                });
                self.proposals.sort_by(|a, b| a.size().total_cmp(&b.size()));
                self.proposals.truncate(self.settings.keep);
            }
        }
        self.start_polish();
    }
}
// ANCHOR_END: fix

// ANCHOR: polish
/// Annealing wanders: a clearable course it finds often carries moves that don't
/// matter. The polish undoes every change that isn't needed (largest first), then
/// shrinks the rest toward the original, 5 cm at a time, as long as the solver still
/// finds a route. Each trial is an `Evaluation`, so the polish is resumable too.
struct Polish {
    base: Course,
    best: Course,
    route: Option<Solution>,
    nodes: usize,
    /// Pieces whose change to try undoing, the largest change last (popped first).
    undo: Vec<usize>,
    /// Pieces and axes still to shrink.
    shrink: Vec<(usize, Axis)>,
    shrinking: bool,
    trial: Option<(Evaluation, Course)>,
}

/// A direction a piece moves in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Axis {
    Along,
    Up,
}

impl Polish {
    fn new(base: &Course, course: Course, nodes: usize) -> Polish {
        let mut found = changes(base, &course);
        found.sort_by(|a, b| a.size().total_cmp(&b.size()));
        Polish {
            base: base.clone(),
            undo: found.iter().map(|c| c.index).collect(),
            // The course itself is judged first, to get its route.
            trial: Some((Evaluation::new(&course, false, nodes), course.clone())),
            best: course,
            route: None,
            nodes,
            shrink: Vec::new(),
            shrinking: false,
        }
    }

    /// The next course to try, if any is left.
    fn next_trial(&mut self) -> Option<Course> {
        if let Some(index) = self.undo.pop() {
            let mut undone = self.best.clone();
            undone.pieces[index] = self.base.pieces[index].clone();
            return Some(undone);
        }
        if !self.shrinking {
            self.shrinking = true;
            self.shrink = changes(&self.base, &self.best)
                .iter()
                .flat_map(|c| [(c.index, Axis::Along), (c.index, Axis::Up)])
                .collect();
        }
        while let Some(&(index, axis)) = self.shrink.last() {
            let (before, now) = (&self.base.pieces[index], &self.best.pieces[index]);
            let (a, b) = (anchor(before), anchor(now));
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let d = match axis {
                Axis::Along => dx,
                Axis::Up => dy,
            };
            if d.abs() < 0.049 {
                self.shrink.pop();
                continue;
            }
            let smaller = d - 0.05 * d.signum();
            let (tx, ty) = match axis {
                Axis::Along => (smaller, dy),
                Axis::Up => (dx, smaller),
            };
            let mut shrunk = self.best.clone();
            shrunk.pieces[index] = nudge(before, tx, ty);
            if shrunk.validate().is_err() {
                self.shrink.pop();
                continue;
            }
            return Some(shrunk);
        }
        None
    }

    /// Spend about `budget` node expansions; the polished course and its route once
    /// done (no route if even the course given had none within the node limit).
    fn run(&mut self, budget: usize) -> Option<(Course, Option<Solution>)> {
        let mut left = budget;
        while left > 0 {
            let Some((eval, course)) = &mut self.trial else {
                match self.next_trial() {
                    Some(course) => {
                        let eval = Evaluation::new(&course, false, self.nodes);
                        self.trial = Some((eval, course));
                        continue;
                    }
                    None => return Some((self.best.clone(), self.route.clone())),
                }
            };
            let chunk = left.min(2_000);
            left -= chunk;
            if eval.run(chunk).is_none() {
                continue;
            }
            let route = eval.route().cloned();
            let course = course.clone();
            self.trial = None;
            match route {
                Some(route) => {
                    self.best = course;
                    self.route = Some(route);
                }
                // A shrink that loses the route: that axis is as small as it gets.
                None if self.shrinking => {
                    self.shrink.pop();
                }
                None => {}
            }
        }
        None
    }
}
// ANCHOR_END: polish
