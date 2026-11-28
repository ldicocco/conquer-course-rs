//! The server's rules, as data: daily limits, how long shared things are kept, and the
//! calendar they are counted in. No rule here judges a run; that is the referee's
//! job ([`crate::referee`]).

use cc_sim::TICK_HZ;

// ANCHOR: policy
/// Limits and expiry. The defaults follow the article where it gives numbers (14 and
/// 30 days, keepers at 10), and are this project's choice elsewhere.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Policy {
    /// Ranked runs a player may submit per day (counted when accepted).
    pub runs_per_day: u32,
    /// Courses a player may share per day.
    pub courses_per_day: u32,
    /// New players per network address per day.
    pub players_per_address_per_day: u32,
    /// The longest run the server replays: 2 minutes, as the solver's limit.
    pub max_ticks: u32,
    /// The most pieces a shared course may have.
    pub max_pieces: usize,
    /// The most rows a board returns.
    pub max_rows: u32,
    /// A shared course nobody but its author has finished is removed after this many
    /// days without a ranked run.
    pub unlisted_days: i64,
    /// A listed course is removed after this many days without a ranked run...
    pub listed_days: i64,
    /// ...unless this many players have finished it: then it is a keeper, kept for
    /// good.
    pub keeper_players: u32,
    /// A player with no runs and no courses is removed after this many days.
    pub idle_player_days: i64,
}

impl Default for Policy {
    fn default() -> Self {
        Policy {
            runs_per_day: 30,
            courses_per_day: 3,
            players_per_address_per_day: 3,
            max_ticks: 2 * 60 * TICK_HZ,
            max_pieces: 200,
            max_rows: 50,
            unlisted_days: 30,
            listed_days: 14,
            keeper_players: 10,
            idle_player_days: 30,
        }
    }
}
// ANCHOR_END: policy

// ANCHOR: calendar
/// Seconds in a day. Times are Unix seconds, UTC.
pub const DAY: i64 = 86_400;

/// The day number of a time: limits reset when it changes, at 00:00 UTC.
pub fn day(now: i64) -> i64 {
    now.div_euclid(DAY)
}

/// The week number of a time: weekly boards restart when it changes, on Monday at
/// 00:00 UTC. Day 0 (1 January 1970) was a Thursday, three days after a Monday.
pub fn week(now: i64) -> i64 {
    (day(now) + 3).div_euclid(7)
}
// ANCHOR_END: calendar

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weeks_start_on_monday() {
        let monday = 1_795_392_000; // 2026-11-23T00:00:00Z, a Monday
        assert_eq!((day(monday) + 3).rem_euclid(7), 0);
        assert_eq!(week(monday - 1) + 1, week(monday));
        assert_eq!(week(monday), week(monday + 7 * DAY - 1));
        assert_eq!(week(monday) + 1, week(monday + 7 * DAY));
        assert_eq!(day(-1), -1);
    }
}
