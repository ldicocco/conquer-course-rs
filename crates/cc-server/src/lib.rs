//! `cc-server` (Step 9): leaderboards whose every row was replayed by the referee.
//!
//! - [`referee`]: a run counts only if `cc_sim` replays it to a finish, to the tick and
//!   bit the player's game reported; a shared course comes with a run that finishes it.
//! - [`policy`]: daily limits, expiry, the calendar. Rules, not judgment.
//! - [`names`]: player names from two word lists: no free text anywhere.
//! - [`db`]: SQLite (rusqlite): players, shared courses, ranked runs, counters.
//! - [`Service`]: the server's operations as plain functions, with no HTTP in them.
//! - [`http`]: axum routes over [`Service`], rate limits, CORS, the web build.
//!
//! Like the solver and the game, the server judges nothing itself: it links `cc-sim`,
//! and a run is what `cc_sim::replay` says it is.

pub mod db;
pub mod http;
pub mod names;
pub mod policy;
pub mod referee;

use std::collections::HashMap;
use std::fmt::{self, Write as _};
use std::net::IpAddr;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use cc_share::api::{
    Board, CourseAccepted, CourseInfo, CourseSubmission, Left, NewPlayer, Period,
    Quota, Row, RunAccepted, RunSubmission, course_id, hash_text, parse_hex64,
};
use cc_share::builtin::{builtin_by_fingerprint, builtin_course};
use cc_share::{LinkError, decode_course, decode_tape};
use cc_sim::{Course, Outcome, RunSummary, seconds};
use sha2::{Digest, Sha256};

use crate::db::{Action, Db, NewRun, StoredCourse, StoredRun, Swept};
use crate::policy::{DAY, Network, Policy, day, week};
use crate::referee::{Claim, judge_course, judge_run};

// ANCHOR: refused
/// Why the server said no. Every refusal is a sentence a player can read, and an
/// HTTP status ([`Refused::status`]).
#[derive(Debug, Clone, PartialEq)]
pub enum Refused {
    /// The tape does not decode, or breaks a rule of recorded tapes.
    BadTape(LinkError),
    /// The course does not decode or fails validation.
    BadCourse(LinkError),
    TooManyPieces {
        pieces: usize,
        max: usize,
    },
    /// Not a built-in name and not 16 hex digits.
    BadCourseRef,
    /// The claimed hash is not 16 hex digits.
    BadHash,
    /// No such token.
    UnknownPlayer,
    UnknownName,
    /// Neither a built-in course nor a shared one.
    UnknownCourse(String),
    /// A course that is already on the server (or built in).
    AlreadyShared(String),
    ProofForAnotherCourse,
    /// The replay fell or ran out of time.
    NotFinished {
        outcome: Outcome,
        tick: u32,
    },
    /// The server's replay and the player's game disagree.
    Disagrees {
        server: RunSummary,
        claim: Claim,
    },
    /// A daily limit.
    Limit {
        what: &'static str,
        left: Left,
    },
    Internal(String),
}
// ANCHOR_END: refused

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Refused::BadTape(e) => write!(f, "the run cannot be read: {e}"),
            Refused::BadCourse(e) => write!(f, "the course cannot be read: {e}"),
            Refused::TooManyPieces { pieces, max } => {
                write!(f, "a shared course has at most {max} pieces, not {pieces}")
            }
            Refused::BadCourseRef => {
                write!(f, "a course is a built-in name or a 16-digit hex id")
            }
            Refused::BadHash => write!(f, "a hash is 16 hex digits"),
            Refused::UnknownPlayer => write!(f, "unknown player: ask for a new name"),
            Refused::UnknownName => write!(f, "no player has that name"),
            Refused::UnknownCourse(id) => write!(f, "no course {id} on this server"),
            Refused::AlreadyShared(id) => write!(f, "course {id} is already shared"),
            Refused::ProofForAnotherCourse => {
                write!(f, "the proof was recorded on another course")
            }
            Refused::NotFinished { outcome, tick } => match outcome {
                Outcome::Fell => write!(f, "the run falls at {:.2} s", seconds(*tick)),
                _ => write!(f, "the run does not finish in {:.0} s", seconds(*tick)),
            },
            Refused::Disagrees { server, claim } => write!(
                f,
                "the server's replay ends at tick {} with hash {}, your game said tick \
                 {} with hash {}: are both on the same version?",
                server.ticks,
                hash_text(server.final_hash),
                claim.ticks,
                hash_text(claim.hash)
            ),
            Refused::Limit { what, left } => {
                write!(f, "{what}: {left}; the count resets at 00:00 UTC")
            }
            Refused::Internal(e) => write!(f, "server error: {e}"),
        }
    }
}

impl std::error::Error for Refused {}

impl From<rusqlite::Error> for Refused {
    fn from(e: rusqlite::Error) -> Self {
        Refused::Internal(format!("database: {e}"))
    }
}

/// Unix seconds now. Tests pass their own clock.
pub type Clock = Arc<dyn Fn() -> i64 + Send + Sync>;

pub fn system_clock() -> Clock {
    Arc::new(|| {
        let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
        since.map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
    })
}

// ANCHOR: service
/// The server's operations, without HTTP. Each takes the lock only around database
/// calls: replays run outside it, so one slow request never holds up the others.
pub struct Service {
    db: Mutex<Db>,
    policy: Policy,
    clock: Clock,
    /// New players per network today (an IPv4 address or an IPv6 /64). Kept in
    /// memory only: no address is stored, and a restart forgets these counts (the
    /// rate limiter forgets too).
    addresses: Mutex<HashMap<Network, (i64, u32)>>,
}
// ANCHOR_END: service

/// SHA-256 as hex: tokens are stored only this way.
fn sha256_hex(text: &str) -> String {
    Sha256::digest(text)
        .iter()
        .fold(String::with_capacity(64), |mut hex, b| {
            // Writing to a `String` cannot fail.
            let _ = write!(hex, "{b:02x}");
            hex
        })
}

/// Lock `mutex` even if a panic poisoned it: what it guards stays usable (see
/// [`Service::db`]).
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The player whose token this is.
fn by_token(db: &Db, token: &str, now: i64) -> Result<db::Player, Refused> {
    db.player_by_token(&sha256_hex(token), now)?
        .ok_or(Refused::UnknownPlayer)
}

fn random_u64() -> Result<u64, Refused> {
    getrandom::u64().map_err(|e| Refused::Internal(format!("no randomness: {e}")))
}

impl Action {
    /// The limit, as a refusal names it.
    fn what(self) -> &'static str {
        match self {
            Action::Run => "ranked runs",
            Action::Course => "shared courses",
        }
    }

    /// How many a player may do per day.
    fn per_day(self, policy: &Policy) -> u32 {
        match self {
            Action::Run => policy.runs_per_day,
            Action::Course => policy.courses_per_day,
        }
    }
}

impl Service {
    pub fn new(db: Db, policy: Policy, clock: Clock) -> Service {
        Service {
            db: Mutex::new(db),
            policy,
            clock,
            addresses: Mutex::new(HashMap::new()),
        }
    }

    pub fn open(path: &Path, policy: Policy) -> Result<Service, Refused> {
        Ok(Service::new(Db::open(path)?, policy, system_clock()))
    }

    pub fn policy(&self) -> &Policy {
        &self.policy
    }

    fn db(&self) -> MutexGuard<'_, Db> {
        // A panic while holding the lock leaves SQLite consistent (every multi-step
        // write is one transaction), so a poisoned lock is still usable.
        lock(&self.db)
    }

    fn now(&self) -> i64 {
        (self.clock)()
    }

    // ANCHOR: new_player
    /// A new player: a free name from the word lists and a fresh token. At most
    /// `players_per_address_per_day` per [`Network`].
    pub fn new_player(&self, address: IpAddr) -> Result<NewPlayer, Refused> {
        let now = self.now();
        {
            let today = day(now);
            let of = self.policy.players_per_address_per_day;
            let mut addresses = lock(&self.addresses);
            let (counted_on, players) = addresses
                .entry(Network::from(address))
                .or_insert((today, 0));
            if *counted_on != today {
                (*counted_on, *players) = (today, 0);
            }
            if *players >= of {
                let left = Left { left: 0, of };
                return Err(Refused::Limit {
                    what: "new players from your address",
                    left,
                });
            }
            *players += 1;
        }
        let token = format!("{:016x}{:016x}", random_u64()?, random_u64()?);
        let token_hash = sha256_hex(&token);
        let db = self.db();
        for _ in 0..100 {
            let name = names::make(random_u64()?);
            if db.add_player(&name, &token_hash, now)? {
                return Ok(NewPlayer { name, token });
            }
        }
        Err(Refused::Internal(
            "no free name after 100 tries".to_string(),
        ))
    }
    // ANCHOR_END: new_player

    /// How many more times `player` may do `action` today.
    fn left(&self, db: &Db, player: i64, action: Action) -> Result<Left, Refused> {
        let of = action.per_day(&self.policy);
        let used = db.used(day(self.now()), player, action)?;
        Ok(Left {
            left: of.saturating_sub(used),
            of,
        })
    }

    /// Refused if `player` has no `action` left today.
    fn check_left(&self, db: &Db, player: i64, action: Action) -> Result<(), Refused> {
        let left = self.left(db, player, action)?;
        if left.left == 0 {
            return Err(Refused::Limit {
                what: action.what(),
                left,
            });
        }
        Ok(())
    }

    /// The course with this fingerprint: built in, or shared on this server.
    fn course_by_fingerprint(&self, fingerprint: u64) -> Result<Course, Refused> {
        if let Some((_, course)) = builtin_by_fingerprint(fingerprint) {
            return Ok(course.clone());
        }
        let id = course_id(fingerprint);
        let stored = self.db().course(&id)?.ok_or(Refused::UnknownCourse(id))?;
        decode_course(&stored.data).map_err(Refused::BadCourse)
    }

    // ANCHOR: submit_run
    /// Rank a run: replay it, then record it.
    pub fn submit_run(&self, sub: &RunSubmission) -> Result<RunAccepted, Refused> {
        let replayed = self.replay_run(sub)?;
        self.record_run(replayed)
    }

    /// The first half of [`Service::submit_run`]. The order matters: who (the
    /// token), whether they may (the count), what (the tape and its course), and only
    /// then the replay, outside the lock.
    pub fn replay_run(&self, sub: &RunSubmission) -> Result<Replayed, Refused> {
        let player = {
            let db = self.db();
            let player = by_token(&db, &sub.token, self.now())?;
            self.check_left(&db, player.id, Action::Run)?;
            player
        };
        let mut tape = decode_tape(&sub.tape).map_err(Refused::BadTape)?;
        let course = self.course_by_fingerprint(tape.course)?;
        let claim = Claim {
            ticks: sub.ticks,
            hash: parse_hex64(&sub.hash).ok_or(Refused::BadHash)?,
        };
        let summary = judge_run(&course, &tape, claim, self.policy.max_ticks)?;
        // Kept as this server encodes it, without the changes after the finish that
        // the replay never read: a row holds the run, nothing a client added.
        tape.truncate(summary.ticks);
        Ok(Replayed {
            player: player.id,
            course: course_id(tape.course),
            shared: builtin_by_fingerprint(tape.course).is_none(),
            summary,
            tape: cc_share::encode_tape(&tape),
        })
    }

    /// The second half of [`Service::submit_run`], under the lock: the count is
    /// checked again, and so is the course, which the sweep may have removed during
    /// the replay. The count and the record are written together.
    pub fn record_run(&self, run: Replayed) -> Result<RunAccepted, Refused> {
        let Replayed {
            player,
            course: id,
            shared,
            summary,
            tape,
        } = run;
        let now = self.now();
        let mut db = self.db();
        let previous = db.best(&id, player)?;
        self.check_left(&db, player, Action::Run)?;
        let course = Played { id: &id, shared };
        record(&mut db, course, player, &summary, &tape, now)?;
        let best = db.best(&id, player)?.unwrap_or(summary.ticks);
        let rank = db.rank(&id, player)?.unwrap_or(0);
        let runs_left = self.left(&db, player, Action::Run)?;
        Ok(RunAccepted {
            course: id,
            ticks: summary.ticks,
            improved: previous.is_none_or(|p| summary.ticks < p),
            best,
            rank,
            runs_left,
        })
    }
    // ANCHOR_END: submit_run

    // ANCHOR: submit_course
    /// Share a course. Its proof is replayed; a course already on the server (or
    /// built in) is refused, so a fingerprint is a stable id.
    pub fn submit_course(
        &self,
        sub: &CourseSubmission,
    ) -> Result<CourseAccepted, Refused> {
        let player = {
            let db = self.db();
            let player = by_token(&db, &sub.token, self.now())?;
            self.check_left(&db, player.id, Action::Course)?;
            player
        };
        let (course, mut proof, summary) =
            judge_course(&sub.course, &sub.proof, &self.policy)?;
        let id = course_id(course.fingerprint());
        if builtin_by_fingerprint(course.fingerprint()).is_some() {
            return Err(Refused::AlreadyShared(id));
        }
        // Stored as this server encodes it, whatever the client's encoder did.
        let data = cc_share::encode_course(&course);
        proof.truncate(summary.ticks);
        let proof = cc_share::encode_tape(&proof);
        let now = self.now();
        let mut db = self.db();
        self.check_left(&db, player.id, Action::Course)?;
        // The course and its count are written together, like a run and its count.
        let added = db.in_transaction(|db| {
            let added = db.add_course(&id, &data, &proof, player.id, now)?;
            if added {
                db.count(day(now), player.id, Action::Course)?;
            }
            Ok(added)
        })?;
        if !added {
            return Err(Refused::AlreadyShared(id));
        }
        Ok(CourseAccepted {
            id,
            proof_ticks: summary.ticks,
            courses_left: self.left(&db, player.id, Action::Course)?,
        })
    }
    // ANCHOR_END: submit_course

    /// A course reference from a URL: a built-in name, or a 16-digit hex id.
    pub fn resolve(&self, course: &str) -> Result<String, Refused> {
        if let Some(builtin) = builtin_course(course) {
            return Ok(course_id(builtin.fingerprint()));
        }
        let fingerprint = parse_hex64(course).ok_or(Refused::BadCourseRef)?;
        let id = course_id(fingerprint);
        if builtin_by_fingerprint(fingerprint).is_none()
            && self.db().course(&id)?.is_none()
        {
            return Err(Refused::UnknownCourse(id));
        }
        Ok(id)
    }

    // ANCHOR: board
    pub fn board(
        &self,
        course: &str,
        period: Period,
        limit: u32,
    ) -> Result<Board, Refused> {
        let id = self.resolve(course)?;
        let week = match period {
            Period::All => None,
            Period::Week => Some(week(self.now())),
        };
        let limit = limit.clamp(1, self.policy.max_rows);
        let rows = self.db().board(&id, week, limit)?;
        Ok(Board {
            course: id,
            period,
            rows: (1..)
                .zip(rows)
                .map(|(rank, row)| Row {
                    rank,
                    name: row.name,
                    ticks: row.ticks,
                    tape: row.tape,
                })
                .collect(),
        })
    }
    // ANCHOR_END: board

    fn course_info(&self, stored: StoredCourse) -> CourseInfo {
        let keeper = stored.players >= self.policy.keeper_players;
        let days = if stored.listed {
            self.policy.listed_days
        } else {
            self.policy.unlisted_days
        };
        let ends = stored.last_played + days * DAY;
        let left = (ends - self.now()).max(0);
        CourseInfo {
            id: stored.id,
            course: stored.data,
            author: stored.author,
            listed: stored.listed,
            keeper,
            players: stored.players,
            best_ticks: stored.best_ticks,
            expires_in_days: (!keeper)
                .then(|| u32::try_from((left + DAY - 1) / DAY).unwrap_or(u32::MAX)),
        }
    }

    /// The community list: shared courses that someone besides the author finished.
    pub fn courses(&self) -> Result<Vec<CourseInfo>, Refused> {
        let stored = self.db().listed_courses(self.policy.max_rows)?;
        Ok(stored.into_iter().map(|c| self.course_info(c)).collect())
    }

    /// One shared course, listed or not: whoever has its id may play it.
    pub fn course(&self, id: &str) -> Result<CourseInfo, Refused> {
        let fingerprint = parse_hex64(id).ok_or(Refused::BadCourseRef)?;
        let id = course_id(fingerprint);
        let stored = self.db().course(&id)?.ok_or(Refused::UnknownCourse(id))?;
        Ok(self.course_info(stored))
    }

    pub fn quota(&self, name: &str) -> Result<Quota, Refused> {
        if !names::is_valid(name) {
            return Err(Refused::UnknownName);
        }
        let db = self.db();
        let player = db.player_by_name(name)?.ok_or(Refused::UnknownName)?;
        Ok(Quota {
            runs: self.left(&db, player.id, Action::Run)?,
            courses: self.left(&db, player.id, Action::Course)?,
        })
    }

    /// Apply the expiry rules now.
    pub fn sweep(&self) -> Result<Swept, Refused> {
        let now = self.now();
        let today = day(now);
        lock(&self.addresses).retain(|_, (counted_on, _)| *counted_on == today);
        Ok(self.db().sweep(now, &self.policy)?)
    }

    // ANCHOR: audit
    /// Replay everything the server holds with this build's referee: every ranked
    /// run (to the same ticks and hash) and every course's proof (to a finish). After
    /// a change to `cc-sim`, this lists what the new referee judges differently.
    pub fn audit(&self) -> Result<Audit, Refused> {
        let (runs, courses) = {
            let db = self.db();
            (db.all_runs()?, db.all_courses()?)
        };
        let judge_stored_run = |run: &StoredRun| -> Result<RunSummary, Refused> {
            let tape = decode_tape(&run.tape).map_err(Refused::BadTape)?;
            let course = self.course_by_fingerprint(tape.course)?;
            let claim = Claim {
                ticks: run.ticks,
                hash: parse_hex64(&run.hash).ok_or(Refused::BadHash)?,
            };
            judge_run(&course, &tape, claim, self.policy.max_ticks)
        };
        let course_failures = courses.iter().filter_map(|course| {
            let verdict = judge_course(&course.data, &course.proof, &self.policy);
            verdict.err().map(|e| format!("course {}: {e}", course.id))
        });
        let run_failures = runs.iter().filter_map(|run| {
            let e = judge_stored_run(run).err()?;
            Some(format!(
                "run {} ({} on {}): {e}",
                run.id, run.player, run.course
            ))
        });
        let failures = course_failures.chain(run_failures).collect();
        Ok(Audit {
            runs: runs.len(),
            courses: courses.len(),
            failures,
        })
    }
    // ANCHOR_END: audit
}

/// Count the run and keep it, in one transaction.
/// A run the server has replayed and believes, not yet recorded: what
/// [`Service::replay_run`] gives and [`Service::record_run`] keeps. Only the server
/// makes one.
#[derive(Clone, Debug)]
pub struct Replayed {
    player: i64,
    course: String,
    /// A shared course, which the sweep can remove; a built-in one stays.
    shared: bool,
    summary: RunSummary,
    tape: String,
}

/// The course a run was played on.
#[derive(Clone, Copy, Debug)]
struct Played<'a> {
    id: &'a str,
    shared: bool,
}

/// Count and keep a run, in one transaction; refused if its shared course is gone.
fn record(
    db: &mut Db,
    course: Played,
    player: i64,
    summary: &RunSummary,
    tape: &str,
    now: i64,
) -> Result<(), Refused> {
    let hash = hash_text(summary.final_hash);
    let run = NewRun {
        course: course.id,
        player,
        week: week(now),
        ticks: summary.ticks,
        hash: &hash,
        tape,
    };
    let kept = db.in_transaction(|db| {
        if course.shared && !db.has_course(course.id)? {
            return Ok(false);
        }
        db.count(day(now), player, Action::Run)?;
        db.record_run(&run, now)?;
        Ok(true)
    })?;
    if kept {
        Ok(())
    } else {
        Err(Refused::UnknownCourse(course.id.to_string()))
    }
}

/// What [`Service::audit`] found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Audit {
    pub runs: usize,
    pub courses: usize,
    pub failures: Vec<String>,
}
