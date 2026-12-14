//! The server's rules, as data: daily limits, how long shared things are kept, and the
//! calendar they are counted in. No rule here judges a run; that is the referee's
//! job ([`crate::referee`]).

use std::fmt;
use std::net::{IpAddr, Ipv6Addr};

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
    /// New players per [`Network`] per day.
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

// ANCHOR: network
/// Where a request comes from, as the limits count it: an IPv4 address, or the /64
/// an IPv6 address is in. A single IPv6 subscriber usually gets a /64 or more, so
/// counting each address would let one machine take a fresh one for every request.
/// An IPv4 address seen through an IPv6 socket (`::ffff:a.b.c.d`) is that address.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Network(IpAddr);

impl From<IpAddr> for Network {
    fn from(address: IpAddr) -> Network {
        match address {
            IpAddr::V4(_) => Network(address),
            IpAddr::V6(v6) => Network(match v6.to_ipv4_mapped() {
                Some(v4) => IpAddr::V4(v4),
                None => IpAddr::V6(Ipv6Addr::from_bits(v6.to_bits() & u128::MAX << 64)),
            }),
        }
    }
}

impl fmt::Display for Network {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            IpAddr::V4(v4) => write!(f, "{v4}"),
            IpAddr::V6(v6) => write!(f, "{v6}/64"),
        }
    }
}
// ANCHOR_END: network

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_ipv6_network_is_its_64() {
        let network = |text: &str| Network::from(text.parse::<IpAddr>().unwrap());
        let home = network("2001:db8:1:2::1");
        assert_eq!(home, network("2001:db8:1:2:ffff:ffff:ffff:ffff"));
        assert_ne!(home, network("2001:db8:1:3::1"));
        assert_eq!(home.to_string(), "2001:db8:1:2::/64");
        // IPv4 is counted per address, however it arrives.
        assert_eq!(network("192.0.2.7"), network("::ffff:192.0.2.7"));
        assert_ne!(network("192.0.2.7"), network("192.0.2.8"));
        assert_eq!(network("192.0.2.7").to_string(), "192.0.2.7");
    }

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
