//! What the server believes, and why. A submitted run is a tape; the server replays it
//! with `cc_sim`, the referee the game, the solver and the golden tests use, and ranks
//! it only if the replay finishes and ends exactly where the player's game said it did
//! (the article's layer 5). A shared course comes with a run that finishes it, which is
//! replayed the same way (layer 4). Nothing else about a submission is believed.

use cc_share::{decode_course, decode_tape};
use cc_sim::{Course, Outcome, RunSummary, Tape, Track, replay};

use crate::Refused;
use crate::policy::Policy;

// ANCHOR: claim
/// What the player's game reported about its run: its own referee's result.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Claim {
    pub ticks: u32,
    pub hash: u64,
}
// ANCHOR_END: claim

// ANCHOR: judge_run
/// Replay `tape` on `course`. A run counts if it finishes within `max_ticks` and the
/// server's replay agrees with the claim to the tick and to the bit.
pub fn judge_run(
    course: &Course,
    tape: &Tape,
    claim: Claim,
    max_ticks: u32,
) -> Result<RunSummary, Refused> {
    let track = Track::new(course);
    let (_, summary) = replay(&track, tape, max_ticks).map_err(|_| {
        // The caller found the course by the tape's fingerprint, so this is a bug.
        Refused::Internal("a tape replayed on another course".to_string())
    })?;
    if summary.outcome != Outcome::Finished {
        return Err(Refused::NotFinished {
            outcome: summary.outcome,
            tick: summary.ticks,
        });
    }
    if (summary.ticks, summary.final_hash) != (claim.ticks, claim.hash) {
        return Err(Refused::Disagrees {
            server: summary,
            claim,
        });
    }
    Ok(summary)
}
// ANCHOR_END: judge_run

// ANCHOR: judge_course
/// A course to share, and the run that proves it can be finished. The proof is a
/// replay of at most `max_ticks`: checking a route costs a fraction of a millisecond,
/// where finding one can take the solver seconds (Chapter 14).
pub fn judge_course(
    course_text: &str,
    proof_text: &str,
    policy: &Policy,
) -> Result<(Course, Tape, RunSummary), Refused> {
    let course = decode_course(course_text).map_err(Refused::BadCourse)?;
    if course.pieces.len() > policy.max_pieces {
        return Err(Refused::TooManyPieces {
            pieces: course.pieces.len(),
            max: policy.max_pieces,
        });
    }
    let proof = decode_tape(proof_text).map_err(Refused::BadTape)?;
    if proof.course != course.fingerprint() {
        return Err(Refused::ProofForAnotherCourse);
    }
    let (_, summary) = replay(&Track::new(&course), &proof, policy.max_ticks)
        .map_err(|_| Refused::ProofForAnotherCourse)?;
    if summary.outcome != Outcome::Finished {
        return Err(Refused::NotFinished {
            outcome: summary.outcome,
            tick: summary.ticks,
        });
    }
    Ok((course, proof, summary))
}
// ANCHOR_END: judge_course
