//! The server's messages (Step 9): what the game and `cc-server` send each other, as
//! JSON. Both sides use these types, so they cannot drift apart.
//!
//! ```text
//! POST /api/players                 -> NewPlayer      a name and a token proving it
//! POST /api/runs      RunSubmission -> RunAccepted    replayed; ranked if it finishes
//! GET  /api/boards/{course}?period=all|week&limit=10 -> Board
//! POST /api/courses   CourseSubmission -> CourseAccepted   its proof is replayed
//! GET  /api/courses                 -> Vec<CourseInfo>     the community list
//! GET  /api/courses/{id}            -> CourseInfo
//! GET  /api/quota/{name}            -> Quota          "N of M left today"
//! ```
//!
//! A refusal by the server is an HTTP error status with a [`Refusal`] body (a request
//! that is not even readable, such as bad JSON or an unknown `period`, gets axum's
//! plain-text answer instead). Runs and courses travel in this crate's link encodings
//! ([`crate::encode_tape`], [`crate::encode_course`]), so a ranked run is a link's
//! tape and a board row can be raced like a link. Numbers that can exceed 2^53
//! (hashes, fingerprints) are hex text: a browser reads every JSON number as an
//! `f64`.

use std::fmt;

use serde::{Deserialize, Serialize};

// ANCHOR: ids
/// A course's id on the server: its fingerprint as 16 lowercase hex digits. Built-in
/// courses may also be named (`training`).
pub fn course_id(fingerprint: u64) -> String {
    format!("{fingerprint:016x}")
}

/// The inverse of [`course_id`], and of [`hash_text`]: exactly 16 hex digits.
pub fn parse_hex64(text: &str) -> Option<u64> {
    let digits = text.len() == 16 && text.bytes().all(|b| b.is_ascii_hexdigit());
    digits.then(|| u64::from_str_radix(text, 16).ok()).flatten()
}

/// A state hash as text.
pub fn hash_text(hash: u64) -> String {
    format!("{hash:016x}")
}
// ANCHOR_END: ids

// ANCHOR: messages
// ANCHOR: run_messages
/// A new player: a name made by the server from its word lists (no free text), and a
/// secret token. The server keeps only a hash of the token.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewPlayer {
    pub name: String,
    pub token: String,
}

/// A run to rank. The tape names its course by fingerprint; `ticks` and `hash` are
/// what the player's own referee reported, and the server's replay must agree.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunSubmission {
    pub token: String,
    /// [`crate::encode_tape`].
    pub tape: String,
    pub ticks: u32,
    /// [`hash_text`] of the final state.
    pub hash: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunAccepted {
    /// [`course_id`].
    pub course: String,
    pub ticks: u32,
    /// Whether this run is the player's new best on the course (all time).
    pub improved: bool,
    /// The player's best on the course, and its place on the all-time board.
    pub best: u32,
    pub rank: u32,
    pub runs_left: Left,
}

// ANCHOR_END: run_messages

// ANCHOR: course_messages
/// A course to share, with a run that finishes it: the server replays the proof
/// instead of searching for one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CourseSubmission {
    pub token: String,
    /// [`crate::encode_course`]: no name.
    pub course: String,
    /// [`crate::encode_tape`] of a run that finishes it.
    pub proof: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CourseAccepted {
    pub id: String,
    pub proof_ticks: u32,
    pub courses_left: Left,
}

/// A shared course in the community list.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CourseInfo {
    pub id: String,
    /// [`crate::encode_course`].
    pub course: String,
    /// The author's name. The sweep never removes an author, so this is `None` only
    /// if a player was deleted by hand (the schema sets it to NULL then).
    pub author: Option<String>,
    /// Listed once a player other than its author has finished it.
    pub listed: bool,
    /// Finished by enough players to be kept for good.
    pub keeper: bool,
    /// Players with a finished run on it.
    pub players: u32,
    pub best_ticks: Option<u32>,
    /// Days left before it is removed if nobody plays it; `None` for a keeper.
    pub expires_in_days: Option<u32>,
}

// ANCHOR_END: course_messages

// ANCHOR: board_messages
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Period {
    /// Every run ever ranked.
    #[default]
    All,
    /// Runs since Monday 00:00 UTC.
    Week,
}

/// A leaderboard: each player's best run, fastest first.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Board {
    pub course: String,
    pub period: Period,
    pub rows: Vec<Row>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Row {
    pub rank: u32,
    pub name: String,
    pub ticks: u32,
    /// [`crate::encode_tape`]: race it as a ghost (after replaying it).
    pub tape: String,
}

// ANCHOR_END: board_messages

/// What a player may still do today.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Quota {
    pub runs: Left,
    pub courses: Left,
}

/// `left` of `of` actions left today; the count resets at 00:00 UTC.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Left {
    pub left: u32,
    pub of: u32,
}

impl fmt::Display for Left {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} of {} left today", self.left, self.of)
    }
}

/// The body of every refusal: a sentence for the player.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Refusal {
    pub error: String,
}
// ANCHOR_END: messages

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_ids_are_exactly_sixteen_digits() {
        for v in [0, 1, 0x0123_4567_89ab_cdef, u64::MAX] {
            assert_eq!(parse_hex64(&course_id(v)), Some(v));
        }
        assert_eq!(parse_hex64("abc"), None);
        // `from_str_radix` alone would accept a sign.
        assert_eq!(parse_hex64("+123456789abcdef"), None);
        assert_eq!(parse_hex64("0123456789abcdeg"), None);
    }
}
