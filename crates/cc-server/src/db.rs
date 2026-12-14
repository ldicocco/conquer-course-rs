//! The database: SQLite through rusqlite, synchronous. Every request already spends
//! its time in a replay on a blocking thread, and SQLite takes one writer at a time,
//! so the server keeps one connection behind a mutex and calls it from that thread.
//!
//! What is stored is only what is shared (the article's rule): players' names and the
//! hashes of their tokens, shared courses with their proofs, ranked runs and daily
//! counters. No network address and no free text.

use std::path::Path;

use rusqlite::types::{ToSql, ToSqlOutput};
use rusqlite::{
    Connection, OptionalExtension, Transaction, TransactionBehavior, params,
};

use crate::policy::{DAY, Policy};

// ANCHOR: schema
const SCHEMA: &str = "
PRAGMA foreign_keys = ON;
CREATE TABLE IF NOT EXISTS players (
    id         INTEGER PRIMARY KEY,
    name       TEXT NOT NULL UNIQUE,     -- word-word-number, made by the server
    token_hash TEXT NOT NULL UNIQUE,     -- SHA-256 of the token, hex
    created    INTEGER NOT NULL,         -- Unix seconds, UTC
    last_seen  INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS courses (
    id          TEXT PRIMARY KEY,        -- the fingerprint, 16 hex digits
    data        TEXT NOT NULL,           -- cc_share::encode_course (no name)
    proof       TEXT NOT NULL,           -- cc_share::encode_tape of a finishing run
    author      INTEGER REFERENCES players(id) ON DELETE SET NULL,
    created     INTEGER NOT NULL,
    last_played INTEGER NOT NULL,        -- the last ranked run on it
    listed      INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS runs (
    id        INTEGER PRIMARY KEY,
    course    TEXT NOT NULL,             -- a fingerprint: built in, or courses.id
    player    INTEGER NOT NULL REFERENCES players(id) ON DELETE CASCADE,
    week      INTEGER NOT NULL,          -- policy::week of the run
    ticks     INTEGER NOT NULL,
    hash      TEXT NOT NULL,             -- the final state's hash, hex
    tape      TEXT NOT NULL,             -- cc_share::encode_tape
    submitted INTEGER NOT NULL,
    UNIQUE (course, player, week)        -- each player's best of each week
);
CREATE INDEX IF NOT EXISTS runs_by_course ON runs (course, ticks, submitted);
CREATE TABLE IF NOT EXISTS quota (
    day    INTEGER NOT NULL,             -- policy::day
    player INTEGER NOT NULL REFERENCES players(id) ON DELETE CASCADE,
    action TEXT NOT NULL,                -- 'run' or 'course'
    used   INTEGER NOT NULL,
    PRIMARY KEY (day, player, action)
);
";
// ANCHOR_END: schema

pub type Result<T> = rusqlite::Result<T>;

/// What a player's daily limits count.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Run,
    Course,
}

/// The action as the quota table stores it.
impl ToSql for Action {
    fn to_sql(&self) -> Result<ToSqlOutput<'_>> {
        Ok(ToSqlOutput::from(match self {
            Action::Run => "run",
            Action::Course => "course",
        }))
    }
}

/// A player, as the server knows one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Player {
    pub id: i64,
    pub name: String,
}

/// A shared course as stored.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredCourse {
    pub id: String,
    pub data: String,
    pub proof: String,
    pub author: Option<String>,
    pub created: i64,
    pub last_played: i64,
    pub listed: bool,
    /// Players with a ranked run on it.
    pub players: u32,
    pub best_ticks: Option<u32>,
}

/// A board row before ranking: name, ticks, tape.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BoardRow {
    pub name: String,
    pub ticks: u32,
    pub tape: String,
}

/// One stored run, for the audit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredRun {
    pub id: i64,
    pub course: String,
    pub player: String,
    pub ticks: u32,
    pub hash: String,
    pub tape: String,
}

/// What a sweep removed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Swept {
    pub courses: usize,
    pub runs: usize,
    pub players: usize,
    pub counters: usize,
}

pub struct Db {
    conn: Connection,
}

impl Db {
    pub fn open(path: &Path) -> Result<Db> {
        let conn = Connection::open(path)?;
        // Readers do not wait for the writer.
        conn.pragma_update(None, "journal_mode", "WAL")?;
        Db::with(conn)
    }

    /// A database that lives only as long as the value: tests.
    pub fn in_memory() -> Result<Db> {
        Db::with(Connection::open_in_memory()?)
    }

    fn with(conn: Connection) -> Result<Db> {
        conn.execute_batch(SCHEMA)?;
        Ok(Db { conn })
    }

    /// Run `f` in one transaction: all of its writes, or none.
    pub fn in_transaction<T>(&mut self, f: impl FnOnce(&Db) -> Result<T>) -> Result<T> {
        // `&mut self` already rules out a nested transaction. Dropped without a
        // commit (an error from `f`, a panic), `tx` rolls back.
        let tx =
            Transaction::new_unchecked(&self.conn, TransactionBehavior::Immediate)?;
        let value = f(self)?;
        tx.commit()?;
        Ok(value)
    }

    // ANCHOR: players
    /// Add a player, unless the name is taken: `false` then, and the caller draws
    /// another name.
    pub fn add_player(&self, name: &str, token_hash: &str, now: i64) -> Result<bool> {
        let added = self.conn.execute(
            "INSERT INTO players (name, token_hash, created, last_seen)
             VALUES (?1, ?2, ?3, ?3) ON CONFLICT DO NOTHING",
            params![name, token_hash, now],
        )?;
        Ok(added == 1)
    }

    /// The player a token belongs to, if any; marks them as seen.
    pub fn player_by_token(
        &self,
        token_hash: &str,
        now: i64,
    ) -> Result<Option<Player>> {
        self.conn
            .query_row(
                "UPDATE players SET last_seen = ?2 WHERE token_hash = ?1
                 RETURNING id, name",
                params![token_hash, now],
                player_from_row,
            )
            .optional()
    }
    // ANCHOR_END: players

    pub fn player_by_name(&self, name: &str) -> Result<Option<Player>> {
        self.conn
            .query_row(
                "SELECT id, name FROM players WHERE name = ?1",
                params![name],
                player_from_row,
            )
            .optional()
    }

    // ANCHOR: quota
    /// How many times `player` did `action` on `day`.
    pub fn used(&self, day: i64, player: i64, action: Action) -> Result<u32> {
        let used = self
            .conn
            .query_row(
                "SELECT used FROM quota WHERE day = ?1 AND player = ?2 AND action = ?3",
                params![day, player, action],
                |row| row.get(0),
            )
            .optional()?;
        Ok(used.unwrap_or(0))
    }

    /// Count one more `action` for `player` on `day`.
    pub fn count(&self, day: i64, player: i64, action: Action) -> Result<()> {
        self.conn.execute(
            "INSERT INTO quota (day, player, action, used) VALUES (?1, ?2, ?3, 1)
             ON CONFLICT DO UPDATE SET used = used + 1",
            params![day, player, action],
        )?;
        Ok(())
    }
    // ANCHOR_END: quota

    pub fn course(&self, id: &str) -> Result<Option<StoredCourse>> {
        let sql = format!("{COURSE_SELECT} WHERE c.id = ?1");
        self.conn
            .query_row(&sql, params![id], course_from_row)
            .optional()
    }

    /// The listed courses, most played first.
    pub fn listed_courses(&self, limit: u32) -> Result<Vec<StoredCourse>> {
        let sql = format!(
            "{COURSE_SELECT} WHERE c.listed = 1
             ORDER BY players DESC, c.created DESC LIMIT ?1"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(params![limit], course_from_row)?;
        rows.collect()
    }

    pub fn all_courses(&self) -> Result<Vec<StoredCourse>> {
        let mut stmt = self.conn.prepare(COURSE_SELECT)?;
        let rows = stmt.query_map([], course_from_row)?;
        rows.collect()
    }

    pub fn add_course(
        &self,
        id: &str,
        data: &str,
        proof: &str,
        author: i64,
        now: i64,
    ) -> Result<bool> {
        let added = self.conn.execute(
            "INSERT INTO courses (id, data, proof, author, created, last_played)
             VALUES (?1, ?2, ?3, ?4, ?5, ?5) ON CONFLICT DO NOTHING",
            params![id, data, proof, author, now],
        )?;
        Ok(added == 1)
    }

    // ANCHOR: record_run
    /// Keep a ranked run if it is the player's best of the week on this course. The
    /// run is played: a shared course's clock restarts, and a course finished by
    /// anyone but its author is listed.
    pub fn record_run(&self, run: &NewRun, now: i64) -> Result<()> {
        self.conn.execute(
            "INSERT INTO runs (course, player, week, ticks, hash, tape, submitted)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT (course, player, week) DO UPDATE SET
                 ticks = excluded.ticks, hash = excluded.hash,
                 tape = excluded.tape, submitted = excluded.submitted
             WHERE excluded.ticks < runs.ticks",
            params![
                run.course, run.player, run.week, run.ticks, run.hash, run.tape, now
            ],
        )?;
        self.conn.execute(
            "UPDATE courses SET last_played = ?2,
                 listed = listed OR author IS NULL OR author != ?3
             WHERE id = ?1",
            params![run.course, now, run.player],
        )?;
        Ok(())
    }
    // ANCHOR_END: record_run

    /// Whether a shared course is on the server.
    pub fn has_course(&self, id: &str) -> Result<bool> {
        self.conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM courses WHERE id = ?1)",
            params![id],
            |row| row.get(0),
        )
    }

    /// A player's best on a course, all time.
    pub fn best(&self, course: &str, player: i64) -> Result<Option<u32>> {
        self.conn.query_row(
            "SELECT MIN(ticks) FROM runs WHERE course = ?1 AND player = ?2",
            params![course, player],
            |row| row.get(0),
        )
    }

    // ANCHOR: board
    /// Each player's best run on a course (in `week`, or all time), fastest first; a
    /// tie goes to the run submitted first (the run's id orders the same second).
    pub fn board(
        &self,
        course: &str,
        week: Option<i64>,
        limit: u32,
    ) -> Result<Vec<BoardRow>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT name, ticks, tape FROM (
                 SELECT p.name, r.ticks, r.tape, r.submitted, r.id,
                        ROW_NUMBER() OVER (
                            PARTITION BY r.player ORDER BY r.ticks, r.submitted, r.id
                        ) AS n
                 FROM runs r JOIN players p ON p.id = r.player
                 WHERE r.course = ?1 AND (?2 IS NULL OR r.week = ?2)
             )
             WHERE n = 1 ORDER BY ticks, submitted, id LIMIT ?3",
        )?;
        let rows = stmt.query_map(params![course, week, limit], |row| {
            Ok(BoardRow {
                name: row.get(0)?,
                ticks: row.get(1)?,
                tape: row.get(2)?,
            })
        })?;
        rows.collect()
    }

    /// The place of a player's best on the all-time board, if they have one.
    pub fn rank(&self, course: &str, player: i64) -> Result<Option<u32>> {
        self.conn
            .query_row(
                "SELECT rank FROM (
                     SELECT player,
                            ROW_NUMBER() OVER (ORDER BY ticks, submitted, id) AS rank
                     FROM (
                         SELECT player, ticks, submitted, id,
                                ROW_NUMBER() OVER (
                                    PARTITION BY player ORDER BY ticks, submitted, id
                                ) AS n
                         FROM runs WHERE course = ?1
                     )
                     WHERE n = 1
                 )
                 WHERE player = ?2",
                params![course, player],
                |row| row.get(0),
            )
            .optional()
    }
    // ANCHOR_END: board

    pub fn all_runs(&self) -> Result<Vec<StoredRun>> {
        let mut stmt = self.conn.prepare(
            "SELECT r.id, r.course, p.name, r.ticks, r.hash, r.tape
             FROM runs r JOIN players p ON p.id = r.player ORDER BY r.id",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(StoredRun {
                id: row.get(0)?,
                course: row.get(1)?,
                player: row.get(2)?,
                ticks: row.get(3)?,
                hash: row.get(4)?,
                tape: row.get(5)?,
            })
        })?;
        rows.collect()
    }

    // ANCHOR: sweep
    /// Apply the expiry rules at `now`, in one transaction:
    /// - daily counters of past days go;
    /// - a shared course that is not a keeper goes after `unlisted_days` (not listed)
    ///   or `listed_days` (listed) without a ranked run, with its runs;
    /// - a run from a past week goes unless it is its player's best on its course:
    ///   the weekly boards restart, the all-time board keeps everyone's best;
    /// - a player with no runs and no courses goes after `idle_player_days`.
    pub fn sweep(&mut self, now: i64, policy: &Policy) -> Result<Swept> {
        self.in_transaction(|db| {
            let conn = &db.conn;
            let counters = conn.execute(
                "DELETE FROM quota WHERE day < ?1",
                params![crate::policy::day(now)],
            )?;
            conn.execute(
                "CREATE TEMP TABLE expired AS
                 SELECT id FROM courses c
                 WHERE (SELECT COUNT(DISTINCT player) FROM runs
                        WHERE course = c.id) < ?1
                   AND last_played < ?2 - CASE listed WHEN 1 THEN ?4 ELSE ?3 END",
                params![
                    policy.keeper_players,
                    now,
                    policy.unlisted_days * DAY,
                    policy.listed_days * DAY
                ],
            )?;
            let mut runs = conn.execute(
                "DELETE FROM runs WHERE course IN (SELECT id FROM expired)",
                [],
            )?;
            let courses = conn.execute(
                "DELETE FROM courses WHERE id IN (SELECT id FROM expired)",
                [],
            )?;
            conn.execute("DROP TABLE expired", [])?;
            runs += conn.execute(
                "DELETE FROM runs WHERE week < ?1 AND id NOT IN (
                     SELECT id FROM (
                         SELECT id, ROW_NUMBER() OVER (
                             PARTITION BY course, player ORDER BY ticks, submitted, id
                         ) AS n
                         FROM runs
                     )
                     WHERE n = 1
                 )",
                params![crate::policy::week(now)],
            )?;
            let players = conn.execute(
                "DELETE FROM players
                 WHERE last_seen < ?1
                   AND id NOT IN (SELECT player FROM runs)
                   AND id NOT IN (SELECT author FROM courses WHERE author IS NOT NULL)",
                params![now - policy.idle_player_days * DAY],
            )?;
            Ok(Swept {
                courses,
                runs,
                players,
                counters,
            })
        })
    }
    // ANCHOR_END: sweep
}

/// A run to record.
pub struct NewRun<'a> {
    pub course: &'a str,
    pub player: i64,
    pub week: i64,
    pub ticks: u32,
    pub hash: &'a str,
    pub tape: &'a str,
}

const COURSE_SELECT: &str = "
    SELECT c.id, c.data, c.proof, p.name, c.created, c.last_played, c.listed,
           (SELECT COUNT(DISTINCT player) FROM runs WHERE course = c.id) AS players,
           (SELECT MIN(ticks) FROM runs WHERE course = c.id)
    FROM courses c LEFT JOIN players p ON p.id = c.author";

fn player_from_row(row: &rusqlite::Row<'_>) -> Result<Player> {
    Ok(Player {
        id: row.get(0)?,
        name: row.get(1)?,
    })
}

fn course_from_row(row: &rusqlite::Row<'_>) -> Result<StoredCourse> {
    Ok(StoredCourse {
        id: row.get(0)?,
        data: row.get(1)?,
        proof: row.get(2)?,
        author: row.get(3)?,
        created: row.get(4)?,
        last_played: row.get(5)?,
        listed: row.get(6)?,
        players: row.get(7)?,
        best_ticks: row.get(8)?,
    })
}
