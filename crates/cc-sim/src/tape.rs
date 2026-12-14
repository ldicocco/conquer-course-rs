//! Tapes: a run as the list of input changes. A ghost, a share link, a golden test and
//! a ranked run on the server are all a tape replayed through [`crate::step`].

use std::fmt;
use std::iter;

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
        match self.changes.last_mut() {
            Some((_, last)) if *last == input => {}
            Some((t, last)) if *t == tick => {
                *last = input;
                // Recorded twice in one tick, the input may be back to the one before:
                // then this tick changes nothing, and `check` would refuse the repeat.
                if let [.., (_, before), (_, now)] = self.changes[..]
                    && before == now
                {
                    self.changes.pop();
                }
            }
            Some(&mut (t, _)) => {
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

    // ANCHOR: check
    /// Check what [`Tape::record`] guarantees, for a tape that came from outside (a
    /// file, a share link, a submitted run): the first change is at tick 0, ticks
    /// strictly increase, no change repeats the input before it, and only known
    /// buttons are held.
    pub fn check(&self) -> Result<(), BadTape> {
        if self.changes.first().is_none_or(|&(tick, _)| tick != 0) {
            return Err(BadTape::NoStart);
        }
        // `index` is the position of the second change of each pair.
        for (index, &[(t0, a), (t1, b)]) in (1..).zip(self.changes.array_windows()) {
            if t1 <= t0 {
                return Err(BadTape::TicksOutOfOrder { index });
            }
            if a == b {
                return Err(BadTape::Repeated { index });
            }
        }
        match self
            .changes
            .iter()
            .position(|&(_, input)| input.0 & !Input::ALL.0 != 0)
        {
            Some(index) => Err(BadTape::UnknownButton { index }),
            None => Ok(()),
        }
    }
    // ANCHOR_END: check

    /// Drop the changes at or after `end`: a replay that ends at tick `end` never
    /// reads them (the last step is tick `end - 1`). The first change always stays.
    pub fn truncate(&mut self, end: u32) {
        let kept = self.changes.partition_point(|&(tick, _)| tick < end);
        self.changes.truncate(kept.max(1));
    }

    /// Number of presses of any button (rising edges): a rough measure of how busy a
    /// run is.
    pub fn presses(&self) -> usize {
        let held = self.changes.iter().map(|&(_, input)| input);
        let before = iter::once(Input::NONE).chain(held.clone());
        held.zip(before)
            .map(|(now, prev)| now.pressed_since(prev).0.count_ones() as usize)
            .sum()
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

// ANCHOR: bad_tape
/// Why [`Tape::check`] rejected a tape. `index` is the position in `changes`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BadTape {
    /// The tape is empty or does not start at tick 0.
    NoStart,
    TicksOutOfOrder {
        index: usize,
    },
    /// A change that holds the same buttons as the change before it.
    Repeated {
        index: usize,
    },
    UnknownButton {
        index: usize,
    },
}
// ANCHOR_END: bad_tape

impl fmt::Display for BadTape {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BadTape::NoStart => write!(f, "a tape must start at tick 0"),
            BadTape::TicksOutOfOrder { index } => {
                write!(f, "change {index}: ticks must increase")
            }
            BadTape::Repeated { index } => {
                write!(f, "change {index}: same input as the change before")
            }
            BadTape::UnknownButton { index } => {
                write!(f, "change {index}: unknown button")
            }
        }
    }
}

impl std::error::Error for BadTape {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WrongCourse {
    pub tape: u64,
    pub course: u64,
}

impl fmt::Display for WrongCourse {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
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
    let mut changes = tape.changes.iter().peekable();
    let mut input = Input::NONE;
    while !s.mode.is_final() && s.tick < max_ticks {
        // Walk the changes with a cursor instead of a binary search per tick.
        while let Some(&(_, held)) = changes.next_if(|&&(t, _)| t <= s.tick) {
            input = held;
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
    fn truncating_keeps_what_a_replay_reads() {
        let mut tape = Tape {
            course: 0,
            changes: vec![(0, Input::RIGHT), (5, Input::JUMP), (9, Input::NONE)],
        };
        tape.truncate(9);
        assert_eq!(tape.changes, [(0, Input::RIGHT), (5, Input::JUMP)]);
        tape.truncate(0);
        assert_eq!(tape.changes, [(0, Input::RIGHT)]);
        assert_eq!(tape.check(), Ok(()));
    }

    #[test]
    fn a_second_record_in_one_tick_never_repeats_an_input() {
        let mut t = Tape::new(7);
        t.record(5, Input::RIGHT);
        t.record(5, Input::NONE);
        assert_eq!(t.changes, vec![(0, Input::NONE)]);
        assert_eq!(t.check(), Ok(()));
    }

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
        assert_eq!(t.check(), Ok(()));
    }

    #[test]
    // ANCHOR: check_test
    fn check_rejects_tapes_record_cannot_make() {
        let tape = |changes: &[(u32, Input)]| Tape {
            course: 7,
            changes: changes.to_vec(),
        };
        let (none, right) = (Input::NONE, Input::RIGHT);
        assert_eq!(tape(&[]).check(), Err(BadTape::NoStart));
        assert_eq!(tape(&[(5, right)]).check(), Err(BadTape::NoStart));
        assert_eq!(
            tape(&[(0, none), (9, right), (9, none)]).check(),
            Err(BadTape::TicksOutOfOrder { index: 2 })
        );
        assert_eq!(
            tape(&[(0, right), (4, right)]).check(),
            Err(BadTape::Repeated { index: 1 })
        );
        assert_eq!(
            tape(&[(0, none), (3, Input(1 << 9))]).check(),
            Err(BadTape::UnknownButton { index: 1 })
        );
    }
    // ANCHOR_END: check_test
}
