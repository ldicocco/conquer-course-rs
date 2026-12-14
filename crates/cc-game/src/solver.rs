//! The solver in the game (Step 5): the active course is solved while you play, and
//! its fastest route becomes the drum lane and, until you have a run of your own, the
//! ghost.
//!
//! A search can take a second or two (the cannons course: about 1.7 s natively).
//! Natively it runs on Bevy's `AsyncComputeTaskPool`, on another thread; in a browser
//! there are no threads, so the same job is advanced a slice at a time, a node budget
//! per frame. Either way the frame never waits for the solver.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use bevy::prelude::*;
use bevy::tasks::futures::check_ready;
use bevy::tasks::futures_lite::future::yield_now;
use bevy::tasks::{AsyncComputeTaskPool, Task};
use cc_sim::Track;
use cc_solve::{
    Limits, Search, Solution, Stats, Status, Strategy, Window, WindowSearch,
};

use crate::run::{ActiveCourse, Ghost, GhostOrigin, GhostRun};

// ANCHOR: verdict
/// What the solver knows about the active course.
#[derive(Resource, Clone, Debug, Default)]
pub enum Verdict {
    #[default]
    Idle,
    /// Searching; `expanded` nodes so far.
    Searching { expanded: u64 },
    /// A route is found; its timing windows are being measured.
    Measuring { route: Solution, stats: Stats },
    Solved {
        route: Solution,
        stats: Stats,
        windows: Vec<Window>,
    },
    /// No route: the farthest the search got, m.
    NoRoute { farthest: f32, stats: Stats },
}

impl Verdict {
    /// Whether the job is done: solved, or no route.
    pub fn is_final(&self) -> bool {
        matches!(self, Verdict::Solved { .. } | Verdict::NoRoute { .. })
    }
}

/// How far each window is measured each way: half a second.
const REACH: u32 = 60;
/// The longest run the solver considers: two minutes.
const MAX_TICKS: u32 = 2 * 60 * cc_sim::TICK_HZ;
// ANCHOR_END: verdict

// ANCHOR: job
/// The whole work for one course: search, then windows. `advance` does a slice of it.
pub struct Job {
    search: Search,
    windows: Option<(Solution, Stats, WindowSearch)>,
    track: Track,
}

/// Which search the job runs. Play: A*, the fastest route. The editor: weighted A*
/// with a smaller limit, so that a verdict comes back while you edit (Step 6).
#[derive(Resource, Clone, Copy, Debug)]
pub struct SolverSettings {
    pub strategy: Strategy,
    pub max_nodes: usize,
}

impl SolverSettings {
    pub const PLAY: SolverSettings = SolverSettings {
        strategy: Strategy::AStar,
        max_nodes: 2_000_000,
    };
    pub const EDIT: SolverSettings = SolverSettings {
        strategy: Strategy::QUICK,
        max_nodes: 300_000,
    };
}

impl Default for SolverSettings {
    fn default() -> Self {
        SolverSettings::PLAY
    }
}

impl Job {
    pub fn new(track: &Track, settings: SolverSettings) -> Job {
        let limits = Limits {
            max_ticks: MAX_TICKS,
            max_nodes: settings.max_nodes,
        };
        Job {
            search: Search::new(track, settings.strategy, limits),
            windows: None,
            track: track.clone(),
        }
    }

    /// Spend about `budget` node expansions; the verdict so far.
    pub fn advance(&mut self, budget: usize) -> Verdict {
        if let Some((route, stats, windows)) = &mut self.windows {
            return match windows.run(budget) {
                Some(found) => Verdict::Solved {
                    route: route.clone(),
                    stats: *stats,
                    windows: found.to_vec(),
                },
                None => Verdict::Measuring {
                    route: route.clone(),
                    stats: *stats,
                },
            };
        }
        let stats = self.search.stats();
        match self.search.run(budget).clone() {
            Status::Searching => Verdict::Searching {
                expanded: stats.expanded,
            },
            Status::Solved(route) => {
                let stats = self.search.stats();
                let windows = WindowSearch::new(
                    &self.track,
                    route.plan.clone(),
                    REACH,
                    MAX_TICKS,
                );
                self.windows = Some((route.clone(), stats, windows));
                Verdict::Measuring { route, stats }
            }
            Status::NoRoute | Status::OutOfNodes => {
                let stats = self.search.stats();
                Verdict::NoRoute {
                    farthest: stats.farthest,
                    stats,
                }
            }
        }
    }
}
// ANCHOR_END: job

// ANCHOR: plugin
/// How the job is driven.
#[derive(Resource, Clone, Copy, Debug)]
pub enum SolveMode {
    /// On the async compute pool (native).
    Background,
    /// A slice of `budget` node expansions per frame (browser, tests).
    Sliced { budget: usize },
}

impl SolveMode {
    pub fn for_platform() -> SolveMode {
        if cfg!(target_arch = "wasm32") {
            // About 2,000 nodes take 2 to 4 ms in a browser.
            SolveMode::Sliced { budget: 2_000 }
        } else {
            SolveMode::Background
        }
    }
}

/// The job in progress.
#[derive(Resource, Default)]
enum Running {
    #[default]
    Nothing,
    Sliced(Box<Job>),
    /// The task, and the nodes it has expanded so far (for the HUD).
    Background(Task<Verdict>, Arc<AtomicU64>),
}

pub struct SolverPlugin(pub SolveMode);

impl Plugin for SolverPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(self.0)
            .init_resource::<SolverSettings>()
            .init_resource::<Verdict>()
            .init_resource::<Running>()
            .add_systems(
                Update,
                (
                    start_job.run_if(resource_changed::<ActiveCourse>),
                    advance_job,
                    ideal_ghost,
                )
                    .chain(),
            );
    }
}
// ANCHOR_END: plugin

// ANCHOR: start_job
/// A new course: drop the old job (a task is cancelled when it is dropped, at its next
/// yield) and start one for this course.
fn start_job(
    active: Res<ActiveCourse>,
    mode: Res<SolveMode>,
    settings: Res<SolverSettings>,
    mut running: ResMut<Running>,
    mut verdict: ResMut<Verdict>,
) {
    let mut job = Job::new(&active.track, *settings);
    *verdict = Verdict::Searching { expanded: 0 };
    *running = match *mode {
        SolveMode::Sliced { .. } => Running::Sliced(Box::new(job)),
        SolveMode::Background => {
            let expanded = Arc::new(AtomicU64::new(0));
            let progress = expanded.clone();
            let task = AsyncComputeTaskPool::get().spawn(async move {
                loop {
                    let verdict = job.advance(10_000);
                    if verdict.is_final() {
                        return verdict;
                    }
                    if let Verdict::Searching { expanded } = verdict {
                        progress.store(expanded, Ordering::Relaxed);
                    }
                    // Let the pool cancel the task here if the course changed.
                    yield_now().await;
                }
            });
            Running::Background(task, expanded)
        }
    };
}
// ANCHOR_END: start_job

// ANCHOR: advance_job
fn advance_job(
    mode: Res<SolveMode>,
    mut running: ResMut<Running>,
    mut verdict: ResMut<Verdict>,
) {
    let done = match &mut *running {
        Running::Nothing => return,
        Running::Sliced(job) => {
            let SolveMode::Sliced { budget } = *mode else {
                return;
            };
            *verdict = job.advance(budget);
            verdict.is_final()
        }
        Running::Background(task, expanded) => match check_ready(task) {
            Some(found) => {
                *verdict = found;
                true
            }
            None => {
                if let Verdict::Searching { .. } = *verdict {
                    *verdict = Verdict::Searching {
                        expanded: expanded.load(Ordering::Relaxed),
                    };
                }
                false
            }
        },
    };
    if done {
        *running = Running::Nothing;
    }
}
// ANCHOR_END: advance_job

// ANCHOR: ideal_ghost
/// With no ghost to race, the solver's route is the ghost: the ideal run, which shows
/// the way until you have a run of your own.
fn ideal_ghost(
    verdict: Res<Verdict>,
    active: Res<ActiveCourse>,
    mut ghost: ResMut<Ghost>,
) {
    if !verdict.is_changed() || ghost.0.is_some() {
        return;
    }
    let (Verdict::Measuring { route, .. } | Verdict::Solved { route, .. }) = &*verdict
    else {
        return;
    };
    if let Ok(ideal) =
        GhostRun::new(&active.track, route.tape.clone(), GhostOrigin::Ideal)
    {
        ghost.0 = Some(ideal);
    }
}
// ANCHOR_END: ideal_ghost
