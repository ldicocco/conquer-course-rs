//! Tapes: a run as the list of input changes. A ghost, a share link, a golden test and
//! a ranked run on the server are all a tape replayed through [`crate::step`].

use serde::{Deserialize, Serialize};

use crate::course::Track;
use crate::input::Input;
use crate::sim::{Mode, SimState, step};

// ANCHOR: tape_struct
/// The inputs of a run, run-length encoded: `(tick, input)` means "from this tick on,
/// hold `input`". Ticks are strictly increasing; the first change is at tick 0.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tape {
    /// [`crate::Course::fingerprint`] of the course the tape was recorded on.
    pub course: u64,
    pub changes: Vec<(u32, Input)>,
}
// ANCHOR_END: tape_struct

// ANCHOR: tape_impl
impl Tape {
    pub fn new(course_fingerprint: u64) -> Tape {
        Tape {
            course: course_fingerprint,
            changes: vec![(0, Input::NONE)],
        }
    }

    /// Append the input held at `tick`. Ticks must be recorded in order.
    pub fn record(&mut self, tick: u32, input: Input) {
        match self.changes.last() {
            Some(&(_, last)) if last == input => {}
            Some(&(t, _)) if t == tick => {
                self.changes.last_mut().expect("non-empty").1 = input;
            }
            Some(&(t, _)) => {
                assert!(tick > t, "tape ticks must increase: {tick} after {t}");
                self.changes.push((tick, input));
            }
            None => self.changes.push((tick, input)),
        }
    }

    /// The input held at `tick`.
    pub fn input_at(&self, tick: u32) -> Input {
        match self.changes.binary_search_by_key(&tick, |&(t, _)| t) {
            Ok(i) => self.changes[i].1,
            Err(0) => Input::NONE,
            Err(i) => self.changes[i - 1].1,
        }
    }

    /// Number of presses of any button (rising edges): a rough measure of how busy a
    /// run is.
    pub fn presses(&self) -> usize {
        let mut prev = Input::NONE;
        let mut n = 0;
        for &(_, input) in &self.changes {
            n += input.pressed_since(prev).0.count_ones() as usize;
            prev = input;
        }
        n
    }
}
// ANCHOR_END: tape_impl

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
// ANCHOR: outcome
pub enum Outcome {
    Finished,
    Fell,
    /// Still running when the tick limit was reached.
    TimedOut,
}

/// What a replay produced. Golden files and the server compare all three fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunSummary {
    pub outcome: Outcome,
    pub ticks: u32,
    pub final_hash: u64,
}
// ANCHOR_END: outcome

// ANCHOR: golden
/// A golden file: a tape and the result it must reproduce, bit for bit. Written by
/// `cc-cli golden --write`, checked by `cargo test` and `cc-cli golden`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Golden {
    /// Course file name in `assets/courses/`.
    pub course_file: String,
    pub expected: RunSummary,
    pub tape: Tape,
}
// ANCHOR_END: golden

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WrongCourse {
    pub tape: u64,
    pub course: u64,
}

impl std::fmt::Display for WrongCourse {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "tape was recorded on course {:016x}, not {:016x}",
            self.tape, self.course
        )
    }
}

impl std::error::Error for WrongCourse {}

// ANCHOR: summarize
/// The summary of a run in its current state. A run that has not ended counts as
/// `TimedOut`.
pub fn summarize(s: &SimState) -> RunSummary {
    let outcome = match s.mode {
        Mode::Finished => Outcome::Finished,
        Mode::Fallen => Outcome::Fell,
        _ => Outcome::TimedOut,
    };
    RunSummary {
        outcome,
        ticks: s.tick,
        final_hash: s.hash(),
    }
}
// ANCHOR_END: summarize

// ANCHOR: replay
/// Replay a tape from the spawn until the run ends or `max_ticks` have passed.
pub fn replay(
    track: &Track,
    tape: &Tape,
    max_ticks: u32,
) -> Result<(SimState, RunSummary), WrongCourse> {
    if tape.course != track.fingerprint {
        return Err(WrongCourse {
            tape: tape.course,
            course: track.fingerprint,
        });
    }
    let mut s = SimState::spawn(track);
    let mut next = 0;
    let mut input = Input::NONE;
    while !s.mode.is_final() && s.tick < max_ticks {
        // Walk the changes with a cursor instead of a binary search per tick.
        while next < tape.changes.len() && tape.changes[next].0 <= s.tick {
            input = tape.changes[next].1;
            next += 1;
        }
        step(track, &mut s, input);
    }
    let summary = summarize(&s);
    Ok((s, summary))
}
// ANCHOR_END: replay

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn record_and_lookup() {
        let mut t = Tape::new(7);
        for tick in 0..10 {
            let input = if (3..6).contains(&tick) {
                Input::RIGHT
            } else {
                Input::NONE
            };
            t.record(tick, input);
        }
        assert_eq!(
            t.changes,
            vec![(0, Input::NONE), (3, Input::RIGHT), (6, Input::NONE)]
        );
        assert_eq!(t.input_at(2), Input::NONE);
        assert_eq!(t.input_at(3), Input::RIGHT);
        assert_eq!(t.input_at(5), Input::RIGHT);
        assert_eq!(t.input_at(100), Input::NONE);
        assert_eq!(t.presses(), 1);
    }
}
