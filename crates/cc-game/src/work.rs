//! Long work that must not stall a frame (Step 6): natively on Bevy's async compute
//! pool, in a browser a slice per frame. The solver's job (Step 5) is driven the same
//! way; this is the same idea made generic for the editor's "make it easier" and
//! "suggest fixes".

use bevy::tasks::futures::check_ready;
use bevy::tasks::futures_lite::future::yield_now;
use bevy::tasks::{AsyncComputeTaskPool, Task};

use crate::solver::SolveMode;

// ANCHOR: work
/// A piece of resumable work: `step(budget)` spends about `budget` node expansions and
/// returns the result once there is one.
type Step<T> = Box<dyn FnMut(usize) -> Option<T> + Send + Sync>;

#[derive(Default)]
pub enum Work<T> {
    #[default]
    Idle,
    Sliced(Step<T>, usize),
    Background(Task<T>),
}

impl<T: Send + 'static> Work<T> {
    pub fn start(
        mode: SolveMode,
        mut step: impl FnMut(usize) -> Option<T> + Send + Sync + 'static,
    ) -> Work<T> {
        match mode {
            SolveMode::Sliced { budget } => Work::Sliced(Box::new(step), budget),
            SolveMode::Background => {
                Work::Background(AsyncComputeTaskPool::get().spawn(async move {
                    loop {
                        if let Some(done) = step(10_000) {
                            return done;
                        }
                        // Dropping the task cancels it here.
                        yield_now().await;
                    }
                }))
            }
        }
    }

    /// Advance the work (sliced) or look at it (background); the result once done.
    pub fn poll(&mut self) -> Option<T> {
        let done = match self {
            Work::Idle => None,
            Work::Sliced(step, budget) => step(*budget),
            Work::Background(task) => check_ready(task),
        };
        if done.is_some() {
            *self = Work::Idle;
        }
        done
    }

    pub fn busy(&self) -> bool {
        !matches!(self, Work::Idle)
    }
}
// ANCHOR_END: work
