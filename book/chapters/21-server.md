# Chapter 21 · A Server that Replays Every Run

A leaderboard is easy to build and easy to cheat. A row is a name and a time, and
anyone who can send an HTTP request can send a name and a time. The original
ConquerCourse closed that door with the same idea that runs through this whole book:
the server does not believe a time, it computes one. "A ranked run counts only if the
player published it and the server replays its keys to the same result" is the fifth of
the article's six layers of defense, and the only one that is about physics. The other
five are about people: who may share what, how often, and for how long.

This chapter builds Step 9: `cc-server`, a small axum service with a SQLite database
that links `cc-sim` like every other judge in the project, and the game's side of it,
a leaderboard beside the results screen. The referee part is short, because the
referee already exists: a submitted run is a tape, and `cc_sim::replay` says what it
is worth. Most of the chapter is the policy around it, which the plan called "the hard
part": what the server keeps, what it refuses, how a player gets a name without typing
one, how many things a player may do per day, and when shared things expire. None of
it uses AI. The article reviewed photos and the words players wrote with a language
model; this server has no photos and no free text to review.

**In this chapter you will learn:**

- why the server replays a run instead of trusting its time, and why it also checks
  the time and hash the player's game reported;
- how a shared course is proved clearable by a run that finishes it, which costs a
  replay instead of a search;
- how names from two word lists replace moderation, and how a token proves a name
  without the server storing anything secret;
- how daily limits, a rate limit per address (an IPv6 /64), weekly and all-time
  boards, expiry and "keepers" are written as plain rules over SQLite;
- how axum, a blocking thread pool and one mutex fit a service whose every request is a
  replay;
- how the game talks to the server without blocking a frame, and still replays every
  run the server sends before racing it.

## What the server is for

The plan's Step 9 has three duties. Rank runs, but only after replaying them (the
article's layer 5). Accept shared courses, but only those a referee has proved can be
finished (layer 4). And keep abuse bounded without AI: no photos, no free text, names
from a generator, limits per address and per day, and the article's expiry rules for
shared things (14 and 30 days, and "keepers" that stay).

Everything else follows from one rule that the article states as a database decision:
*only shared things go to the server.* Your best runs, your editor's course and its undo
history stay on your machine or in your browser (Chapter 13); the server sees a run
only when you publish it, and a course only when you share it. The figure below shows
the path of a published run, from the game that recorded it to the game that races it.

![A published run: the game sends its tape with the result its own referee computed; the server checks the rate limit, the token and the day's count, decodes and checks the tape, replays it with cc_sim, compares the result with the claim, and records it; a board's rows carry their tapes, and the game replays the best one again before it races it as the ghost.](../images/ch21-server.svg)

## What the server keeps

The database has four tables (`crates/cc-server/src/db.rs`), and their comments are
most of the policy:

```rust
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
```

A player is a name and the SHA-256 hash of a token. A shared course is its link
encoding (`cc_share::encode_course`, Chapter 13), which carries no name; the course's
fingerprint is its id, so the same course shared twice is the same row. A run is its
tape in link encoding, the result the referee gave it, and the week it was run in. The
quota table counts actions per player per day. There is no column for an address, an
e-mail, a free-text name or a description, because the server has no use for one.

The server never stores a network address. The one limit that needs an address, new
players per address per day, is counted in memory and forgotten at a restart; the rate
limiter, below, is in memory too. A leaked database therefore contains names from a
word list, hashes of random tokens, courses, runs and counters.

### Names without free text

In the article, a player typed a name to publish a run, and the words players wrote
went through a language model's safety check. Here there is nothing to check, because
nobody types a name: the server makes one from two lists and a number
(`crates/cc-server/src/names.rs`).

```rust
/// 64 adjectives and 64 animals, all plain and friendly: 64 × 64 × 90 = 368,640
/// names. A list is the whole moderation policy, so it is short enough to read.
const ADJECTIVES: [&str; 64] = [
    "agile", "amber", "bold", "brave", "breezy", "bright", "brisk", "calm", "clever",
    "cosmic", "crisp", "daring", "deft", "eager", "early", "fair", "fancy", "fast",
    "fleet", "gentle", "glad", "golden", "grand", "happy", "hardy", "jolly", "keen",
    "kind", "lively", "lucky", "merry", "mighty", "misty", "nimble", "noble", "plucky",
    "polite", "proud", "quick", "quiet", "rapid", "ready", "rosy", "rustic", "sharp",
    "shiny", "silver", "sleek", "smart", "snappy", "snowy", "sonic", "speedy", "spry",
    "steady", "sturdy", "sunny", "swift", "tidy", "true", "vivid", "warm", "witty",
    "zesty",
];

const ANIMALS: [&str; 64] = [
    "badger", "bat", "bear", "beaver", "bison", "camel", "cat", "cheetah", "crane",
    "crow", "deer", "dingo", "dolphin", "duck", "eagle", "eel", "elk", "falcon",
    "ferret", "finch", "fox", "frog", "gecko", "gibbon", "goat", "goose", "hare",
    "hawk", "heron", "ibex", "jackal", "jay", "koala", "lemur", "lion", "llama",
    "lynx", "magpie", "marten", "mole", "moose", "newt", "otter", "owl", "panda",
    "panther", "parrot", "puffin", "quail", "rabbit", "raven", "robin", "seal",
    "shrew", "sloth", "stoat", "swan", "tiger", "toad", "trout", "turtle", "walrus",
    "wolf", "yak",
];

/// The number at the end: two digits, so every name has the same shape.
const NUMBERS: std::ops::RangeInclusive<u32> = 10..=99;
```

```rust
/// The name for 64 random bits. Callers draw new bits until the name is free.
pub fn make(bits: u64) -> String {
    let adjective = ADJECTIVES[(bits % 64) as usize];
    let animal = ANIMALS[(bits / 64 % 64) as usize];
    let span = u64::from(NUMBERS.end() - NUMBERS.start() + 1);
    let number = u64::from(*NUMBERS.start()) + bits / 4096 % span;
    format!("{adjective}-{animal}-{number}")
}

/// Whether `name` is one [`make`] can produce: the only names the server accepts or
/// stores.
pub fn is_valid(name: &str) -> bool {
    let mut parts = name.split('-');
    let (Some(adjective), Some(animal), Some(number), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return false;
    };
    ADJECTIVES.contains(&adjective)
        && ANIMALS.contains(&animal)
        && number.len() == 2
        && number.parse().is_ok_and(|n: u32| NUMBERS.contains(&n))
}
```

`make` takes 64 random bits: six choose the adjective, six the animal, and the rest a
number from 10 to 99, so every name has the same shape. `is_valid` is the inverse
question, "could `make` have produced this?", and it is the only check a name ever
needs. The whole moderation policy is 128 words that fit on half a page, and a test
checks that no word appears twice and every word is lowercase ASCII. A list can still
contain a word that reads badly next to another; the fix is to edit the list, and the
list is short enough to read in full.

A new player gets a name and a token: 128 random bits from the operating system
(`getrandom`), as 32 hex digits. The server stores only the token's SHA-256 hash, so
even its own database cannot impersonate a player (`Service::new_player`, in
`crates/cc-server/src/lib.rs`):

```rust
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
```

The count per address is a map from the address's network to the day it was counted
on and the players made that day; an entry from an earlier day starts again at zero.
"Address" means an IPv4 address, but not an IPv6 one:

```rust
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
```

An IPv6 subscriber is usually given a whole /64, 2^64 addresses, and can pick a new
one for every request; counted per address, the limit would not limit anything. So an
IPv6 address counts as its /64, the top 64 bits with the rest cleared, and a /64 is as
much one household as an IPv4 address behind a home router. Many machines can share
one IPv4 address too (a school, a mobile carrier), which is why the limits are
generous; that is the trade-off either way. A dual-stack socket reports an IPv4 peer
as `::ffff:a.b.c.d`, which `to_ipv4_mapped` turns back into the IPv4 address it is, so
it doesn't escape as a /64 of its own. `lock` takes
the mutex even if a panic poisoned it, since the map stays usable. A name that is
already taken makes `add_player` return `false`, and the loop draws another; with
368,640 names, 100 misses in a row would mean the server is nearly full.

## The messages

The game and the server exchange JSON, and the types live in `cc-share` beside the
link format, so neither side can drift from the other (`crates/cc-share/src/api.rs`).
Two choices matter. A run and a course travel in the link encodings of Chapter 13, so
a ranked run is exactly the text of a share link's `tape=`, and a board's row can be
raced the way a link's run is. And every 64-bit number, a hash or a fingerprint, is
16 hex digits rather than a JSON number:

```rust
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
```

A browser parses every JSON number as an `f64`, which holds integers exactly only up
to $2^{53}$. The training course's fingerprint, 13,168,240,218,446,304,794, would arrive
in a browser as 13,168,240,218,446,305,280. The game in a browser is a Rust program
and would parse it correctly, but any other client, a page of statistics or a test
written in JavaScript, would get it wrong without an error. Text has no such limit.

A run to rank carries the player's token, the tape, and the result the player's own
game computed:

```rust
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
```

The built-in courses moved into `cc-share` in this step, too
(`crates/cc-share/src/builtin.rs`). A link names a built-in course (`course=training`),
and the server ranks runs on the built-in courses; both work only if every copy of
the game and the server compile in the same files. Before Step 9 the list was in
`cc-game`, which the server cannot link without Bevy. `cc-game` now re-exports it, so
its callers did not change.

## The referee on the server

Here is everything the server believes about a run:

```rust
/// What the player's game reported about its run: its own referee's result.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Claim {
    pub ticks: u32,
    pub hash: u64,
}
```

```rust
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
```

The server replays the tape on the course its fingerprint names, at most two minutes,
and ranks it only if it finishes. That alone makes cheating by editing a time useless:
there is no time in the submission that the server uses. The claim is a second check,
and it is not about cheating. If the player's game and the server disagree about a
tape, they are running different referees, an old client after a change to `cc-sim`,
or a platform where the determinism rules of Chapter 5 failed. Ranking the server's
result silently would hide that; refusing with both results makes it visible:

```text
{"error":"the server's replay ends at tick 1406 with hash 049e14e27c3256b3, your game
said tick 1300 with hash 049e14e27c3256b3: are both on the same version?"} 422
```

That refusal came from a real request with a tampered tick count; the hash matches
because the request claimed the right one. A claim with the right tick and a hash that
differs in its last hex digit is refused the same way, which a test checks.

### Proving a course with a run

The plan said a course would be accepted only "if the server's solver finds a route".
As built, the server does not search. A shared course comes with a run that finishes
it, and the server replays that run:

```rust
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
```

The reason is cost, and who pays it. Checking a route is a replay: on one core of an M4
Pro, 2,000 replays of the training run take 0.042 s, 21 µs each. Finding a route is a
search: A* takes 0.09 s on training and about 1.9 s on cannons, the slowest of the eight
courses (Chapter 14), and a course designed to be hard to search could hold a server
thread for as long as its node limit allows. A server that searches on request gives
anyone a way to burn its CPU. A server that checks proofs spends microseconds per
request, and the work of finding the route stays where it already happens: in the World
Editor, whose live verdict has a route ready before the Share button is enabled
(below). The proof is the solver's route or the author's own run; the server cannot
tell which and need not care.

The proof shows that the course *can* be finished, by a program if need be. Whether a
person can is the article's next rule: a shared course enters the community list only
after a player other than its author has finished it.

## The service, without HTTP

The server's operations are methods of `Service`, plain synchronous Rust that tests can
call directly, with one database connection behind a mutex:

```rust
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
```

Ranking a run is the longest of them, and its order is the point:

```rust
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
```

Cheap checks come first: who you are (the token), whether you may (the day's count),
and what you sent (the tape decodes, passes `Tape::check` and names a course the server
has). The replay comes next, *outside* the lock, so a slow replay never blocks another
request. Then the lock is taken again for the writes, and the day's count is checked a
second time: two requests from the same player can pass the first check together, and
only one may take the last run of the day. Both checks are `check_left` with
`Action::Run`, a small enum that knows each limited action's row in the quota table,
its name in a refusal and its number in `Policy`. The course is checked a second time
too: the hourly sweep may have removed a shared course while its run was being
replayed, and a run recorded then would belong to no course. The two halves are
public, `replay_run` and `record_run`, so a test can run the sweep between them. The
check of the course, the count and the record are one transaction (`record`, through
`Db::in_transaction`, which uses rusqlite's `Transaction`: dropped without a commit, it
rolls back), so a run is never counted without being kept, kept without being counted,
or kept without its course.

Every refusal is a variant of one enum, with a sentence for the player:

```rust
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
```

`http.rs` maps each to a status: 400 for a submission that is malformed (it cannot be
read, has too many pieces, or brings a proof for another course), 401 for an unknown
token, 404 for an unknown course or name, 409 for a course already shared, 422 for a
run the referee does not accept, 429 for a limit, 500 for the server's own failures.
The body of a refusal is always `{"error": ...}` with the sentence from `Display`:

```rust
impl Refused {
    pub fn status(&self) -> StatusCode {
        match self {
            Refused::BadTape(_)
            | Refused::BadCourse(_)
            | Refused::TooManyPieces { .. }
            | Refused::BadCourseRef
            | Refused::BadHash
            | Refused::ProofForAnotherCourse => StatusCode::BAD_REQUEST,
            Refused::UnknownPlayer => StatusCode::UNAUTHORIZED,
            Refused::UnknownName | Refused::UnknownCourse(_) => StatusCode::NOT_FOUND,
            Refused::AlreadyShared(_) => StatusCode::CONFLICT,
            Refused::NotFinished { .. } | Refused::Disagrees { .. } => {
                StatusCode::UNPROCESSABLE_ENTITY
            }
            Refused::Limit { .. } => StatusCode::TOO_MANY_REQUESTS,
            Refused::Internal(_) => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }
}

impl IntoResponse for Refused {
    fn into_response(self) -> Response {
        let body = Refusal {
            error: self.to_string(),
        };
        (self.status(), Json(body)).into_response()
    }
}
```

A request can also fail before the service sees it: a body that is not JSON, or not a
submission, a `period` that is neither `week` nor `all`, a path that is not text.
axum's extractors answer those themselves, with the right status but a plain-text
sentence, which a client expecting `{"error": ...}` can't read. So every handler takes
its input through a wrapper:

```rust
/// An extractor (`Json`, `Path`, `Query`) whose refusal of a request it can't read
/// is a [`Refusal`] like every other: axum's status (400 for broken JSON, 413 for a
/// body over the limit, 415 without the JSON content type, 422 for a body of the
/// wrong shape) with axum's sentence as the error.
struct Readable<E>(E);

/// axum's answer to a request it can't read, rewritten as a [`Refusal`].
struct Unreadable(Response);

impl Unreadable {
    async fn from(rejection: Response) -> Unreadable {
        let (parts, body) = rejection.into_parts();
        // A rejection's body is a sentence: a few hundred bytes at most.
        let text = axum::body::to_bytes(body, 64 * 1024)
            .await
            .unwrap_or_default();
        let error = String::from_utf8_lossy(&text).trim().to_string();
        Unreadable((parts.status, Json(Refusal { error })).into_response())
    }
}

impl IntoResponse for Unreadable {
    fn into_response(self) -> Response {
        self.0
    }
}

impl<S: Send + Sync, E: FromRequest<S>> FromRequest<S> for Readable<E> {
    type Rejection = Unreadable;

    async fn from_request(request: Request, state: &S) -> Result<Self, Unreadable> {
        // Made a response before the await: a rejection need not be `Send`.
        let rejection = match E::from_request(request, state).await {
            Ok(value) => return Ok(Readable(value)),
            Err(rejection) => rejection.into_response(),
        };
        Err(Unreadable::from(rejection).await)
    }
}

impl<S: Send + Sync, E: FromRequestParts<S>> FromRequestParts<S> for Readable<E> {
    type Rejection = Unreadable;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &S,
    ) -> Result<Self, Unreadable> {
        let rejection = match E::from_request_parts(parts, state).await {
            Ok(value) => return Ok(Readable(value)),
            Err(rejection) => rejection.into_response(),
        };
        Err(Unreadable::from(rejection).await)
    }
}
```

`Readable<Json<RunSubmission>>` is `Json` with another rejection: axum's own answer,
taken apart into its status and its sentence and put back together as a `Refusal`.
One wrapper serves all three extractors because it implements both of axum's
extractor traits: `FromRequest` for an extractor that reads the body (`Json`) and
`FromRequestParts` for one that reads only the head (`Path`, `Query`). The rejection
becomes a `Response` before the body is awaited, because an extractor's future must be
`Send` and a rejection need not be. A test sends broken JSON, a submission without its
fields, a body without a content type, one over the 64 KiB limit, an unknown period,
a limit that is not a number and a name that is not UTF-8, and reads a `Refusal` from
each:

```rust
async fn a_request_that_cannot_be_read_is_refused_in_json() {
    let server = Server::new(Policy::default());
    let json = Some("application/json");
    let cases = [
        (
            server.post_raw("/api/runs", json, "{\"token\": ").await,
            StatusCode::BAD_REQUEST,
        ),
        (
            server
                .post_raw("/api/runs", json, "{\"token\": \"t\"}")
                .await,
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
        (
            server.post_raw("/api/courses", None, "{}").await,
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
        ),
        (
            server
                .post_raw("/api/runs", json, vec![b' '; 65 * 1024])
                .await,
            StatusCode::PAYLOAD_TOO_LARGE,
        ),
        (
            server
                .call("GET", "/api/boards/training?period=year", None)
                .await,
            StatusCode::BAD_REQUEST,
        ),
        (
            server
                .call("GET", "/api/boards/training?limit=ten", None)
                .await,
            StatusCode::BAD_REQUEST,
        ),
        (
            server.call("GET", "/api/quota/%FF", None).await,
            StatusCode::BAD_REQUEST,
        ),
    ];
    for ((status, body), expected) in cases {
        assert_eq!(status, expected, "{body}");
        // A `Refusal`, with axum's sentence: not empty, and not plain text.
        assert!(!refusal(&body).is_empty(), "{body}");
    }
}
```

## Limits

The article's limits sat on "shared or paid actions", and its interface said "N of M
left today" so that a limit read as a rule and not as an error. This server has no paid
actions, but shared actions still fill shared space and cost a replay. The numbers are
one struct:

```rust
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
```

Thirty ranked runs a day is more than a player who means it will publish, and few
enough that a script cannot flood a board. Three courses a day is the article's spirit:
"with only a few makes a day, players choose carefully". The day is UTC, and so is the
week the boards use:

```rust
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
```

`div_euclid` rather than `/` keeps days before 1970 in the right day, a detail no real
clock needs but a test of the calendar does. The daily counts are rows of the quota
table:

```rust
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
```

A refusal names the limit and the reset, from a real test: `ranked runs: 0 of 2 left
today; the count resets at 00:00 UTC`. A successful answer carries the count too
(`runs_left`), and the game shows it after every publish.

Daily counts do not stop a burst. Twenty requests in a second from one address cost
little each, but nothing stops a thousand. That is the job of a rate limiter in front
of every route, `tower_governor`: a token bucket per peer network (the same `Network`,
an IPv4 address or an IPv6 /64), here twenty requests at once and then one every
250 ms. tower_governor keys by the full address by default; a `KeyExtractor` of our
own gives it the network instead.

```rust
/// The key of the rate limit: the peer's [`Network`], an IPv4 address or an IPv6 /64.
#[derive(Clone, Copy, Debug)]
struct PeerNetwork;

impl KeyExtractor for PeerNetwork {
    type Key = Network;

    fn extract<T>(&self, request: &Request<T>) -> Result<Network, GovernorError> {
        request
            .extensions()
            .get::<ConnectInfo<SocketAddr>>()
            .map(|ConnectInfo(peer)| Network::from(peer.ip()))
            .ok_or(GovernorError::UnableToExtractKey)
    }
}

/// tower_governor, keyed by the peer's network: a token bucket per IPv4 address or
/// IPv6 /64, in memory. Its refusals are JSON like the server's own.
fn rate_limited(api: Router, rate: Rate) -> Router {
    let config = GovernorConfigBuilder::default()
        .key_extractor(PeerNetwork)
        .period(rate.every)
        .burst_size(rate.burst)
        .finish()
        .expect("a rate limit has a burst and a period");
    // Forget networks that have refilled their bucket, once a minute.
    let limiter = config.limiter().clone();
    tokio::spawn(async move {
        let mut every = tokio::time::interval(Duration::from_secs(60));
        loop {
            every.tick().await;
            limiter.retain_recent();
        }
    });
    api.layer(GovernorLayer::new(config).error_handler(|e| {
        let error = match e {
            GovernorError::TooManyRequests { wait_time, .. } => {
                format!("too many requests: try again in {wait_time} s")
            }
            other => other.to_string(),
        };
        (StatusCode::TOO_MANY_REQUESTS, Json(Refusal { error })).into_response()
    }))
}
```

The limiter keeps its buckets in memory and is told to forget full ones once a minute;
its refusals use the server's JSON shape instead of governor's plain text, so the game
reads every refusal the same way. Behind a reverse proxy, every request would come from
the proxy's address and share one bucket; tower_governor's `SmartIpKeyExtractor` reads
the forwarded address instead, and must then only be used where the proxy is the only
way in, or anyone can claim any address.

## Boards, weekly and all time

The article names the trade-off without choosing: "If done too infrequently, new comers
feel hopeless in beating the records. If done too frequently, existing players feel like
their effort is wasted." This server keeps both boards. The all-time board never
forgets your best; the weekly board starts empty every Monday, so a newcomer can lead
something. Both come from one table, which keeps each player's best of each week:

```rust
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
```

The insert is an upsert with a condition: a second run in the same week replaces the
first only if it is faster (`WHERE excluded.ticks < runs.ticks`). The same call marks
the course as played (its expiry clock restarts) and lists a shared course the first
time someone other than its author finishes it.

A board is each player's best, fastest first, with ties going to the run submitted
first. SQL's window functions say exactly that:

```rust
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
```

`ROW_NUMBER() OVER (PARTITION BY player ORDER BY ticks, submitted)` numbers each
player's runs from their best; keeping `n = 1` keeps one row per player. With a week,
the filter keeps only that week's rows, and the same query is the weekly board. The
rank is the same ordering again, numbered. The rows carry their tapes, so the game can
race any of them.

## Expiry and keepers

The article's cleaning rules were for characters: removed after 30 days without use
while private, after 14 days without a pick while published, kept for good after 10
picks. This server has no characters; its shared things are courses, and the rules
map onto them directly. An unlisted course (nobody but its author has finished it)
goes after 30 days without a ranked run; a listed one after 14; a course that ten
players have finished is a keeper and stays. Runs and players are bounded too:

```rust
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
```

The sweep runs at start-up and every hour (`cc-server serve`), and on demand with
`cc-server sweep`. It is one transaction: a course and its runs go together. The
expired courses are collected once into a temporary table, because deleting the
courses first would leave no way to find their runs, and deleting the runs first would
change the count of players that decides which courses are keepers.

The rule for old runs keeps the all-time board whole while the weekly rows thin out:
a row from a past week survives only if it is its player's best on its course. So a
player's history is at most one row per course plus this week's.

## The audit

`cc-server audit` replays everything the server holds with the referee it was built
with:

```rust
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
```

The rows are read under the lock and replayed outside it, like a submission. A run
fails if its tape no longer decodes, if its course is gone, or if the replay disagrees
with the ticks and hash stored with it; a course fails if its proof no longer finishes
it. Each failure is one line that names the row.

This is the golden-file idea of Chapter 5, applied to a database. After a deliberate
change to `cc-sim`, the golden files are rewritten and the change is explained; the
audit then lists which ranked runs the new referee judges differently and which shared
courses its proofs no longer finish. What to do with them is a decision (re-rank with
new times, keep the old results under the old version, or drop them), but it is made
with a list in hand. On the server used for this chapter:

```text
audited 1 runs and 0 courses: 0 failed
```

The arm-reach change of Chapter 20 is such a change, and a blunt one. A course's
fingerprint includes its `Params`, so every built-in course got a new id, and a run
ranked before the change names a course the server no longer has. The training run
that an earlier version of this chapter ranked, put into a scratch database, audits
as:

```text
run 1 (warm-raven-88 on c8b53158f0d63f35): no course c8b53158f0d63f35 on this server
audited 1 runs and 0 courses: 1 failed
```

A test stores a run whose recorded hash is wrong and checks that the audit reports it.

## HTTP with axum

The routes are thin:

```rust
/// The server's routes. `/api/...` is the API, which answers every request it can't
/// serve with a [`Refusal`] too: an unknown route, or a known one with another
/// method. With [`Options::web`], everything else is a file of the browser build.
pub fn router(service: Arc<Service>, options: &Options) -> Router {
    let mut api = Router::new()
        .route("/api/health", get(|| async { "ok" }))
        .route("/api/players", post(new_player))
        .route("/api/runs", post(submit_run))
        .route("/api/courses", post(submit_course).get(courses))
        .route("/api/courses/{id}", get(course))
        .route("/api/boards/{course}", get(board))
        .route("/api/quota/{name}", get(quota))
        // Any other path under /api, before the browser build's files can answer it.
        .route("/api", any(no_route))
        .route("/api/{*rest}", any(no_route))
        .method_not_allowed_fallback(wrong_method)
        // A tape is tens of bytes and a course a few kilobytes.
        .layer(DefaultBodyLimit::max(64 * 1024))
        .with_state(service);
    if let Some(rate) = options.rate {
        api = rate_limited(api, rate);
    }
    if let Some(dir) = &options.web {
        api = api.fallback_service(ServeDir::new(dir));
    }
    // Any page may call the API: it has no cookies, a token travels in the body.
    api.layer(
        CorsLayer::new()
            .allow_origin(Any)
            .allow_methods([Method::GET, Method::POST])
            .allow_headers([header::CONTENT_TYPE]),
    )
}
```

Two decisions are visible here. With `--web web/dist`, the server also serves the
browser build, so the game and the API share one origin and the browser needs no
cross-origin permission; the CORS layer is for the other case, a game served from
elsewhere, and it allows any origin because the API has no cookies: a token travels in
the request body, so a hostile page can't borrow a visitor's identity. And every route
sits under `/api/`, so the static files and the API can't collide.

The last three lines keep that promise for the paths that are not routes. Without
them, `/api/nope` would fall through to the browser build's files, or to axum's empty
404, and `GET /api/runs` would get an empty 405: neither is a body the game can read.
`/api/{*rest}` matches any path under `/api` that no route takes (axum tries the more
specific routes first), and `method_not_allowed_fallback`, called after the routes so
that it applies to each of them, answers a route asked with another method; axum still
adds the `Allow` header that lists the methods it takes:

```rust
/// A path under /api that is not a route.
async fn no_route(uri: Uri) -> Response {
    let error = format!("no such route: {}", uri.path());
    (StatusCode::NOT_FOUND, Json(Refusal { error })).into_response()
}

/// A route asked with a method it doesn't take. axum still adds the `Allow` header.
async fn wrong_method(method: Method, uri: Uri) -> Response {
    let error = format!("{} does not take {method}", uri.path());
    (StatusCode::METHOD_NOT_ALLOWED, Json(Refusal { error })).into_response()
}
```

Each handler runs its work on tokio's blocking pool:

```rust
/// Run `f` on a blocking thread: replays and SQLite must not stall the async ones.
async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, Refused> + Send + 'static,
) -> Result<Json<T>, Refused> {
    let answer = tokio::task::spawn_blocking(f)
        .await
        .map_err(|e| Refused::Internal(e.to_string()))?;
    answer.map(Json)
}

async fn new_player(
    State(service): State<Arc<Service>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
) -> Response {
    let answer = blocking(move || service.new_player(peer.ip())).await;
    log("player", &answer, |p| p.name.clone());
    answer.into_response()
}

async fn submit_run(
    State(service): State<Arc<Service>>,
    Readable(Json(sub)): Readable<Json<RunSubmission>>,
) -> Response {
    let answer = blocking(move || service.submit_run(&sub)).await;
    log("run", &answer, |a| {
        format!("{} in {} ticks, rank {}", a.course, a.ticks, a.rank)
    });
    answer.into_response()
}
```

A replay is CPU work (21 µs on training, longer on a two-minute run), and rusqlite is
synchronous. Running either on an async worker would stall every other request that
worker is polling. `spawn_blocking` moves the whole operation to a thread that is
allowed to block, and the handler awaits it. This is also why the plan's `sqlx` was not
used. sqlx's value is an async database, but every write here already sits on a
blocking thread right after a replay, and SQLite takes one writer at a time anyway.
rusqlite with the `bundled` feature compiles SQLite into the binary (no system library),
needs no database at build time, and keeps `Db` a plain struct that tests open in
memory.

The binary has three commands:

```rust
#[derive(Subcommand)]
enum Command {
    /// Serve the API (and, with --web, the browser build).
    Serve {
        /// The SQLite file; created if missing.
        #[arg(long, default_value = "conquer-course.sqlite")]
        db: PathBuf,
        /// The address and port to listen on.
        #[arg(long, default_value = "127.0.0.1:3000")]
        addr: SocketAddr,
        /// Serve this directory (web/dist) at `/`.
        #[arg(long)]
        web: Option<PathBuf>,
        /// No per-address rate limit (local testing).
        #[arg(long)]
        no_rate_limit: bool,
    },
    /// Apply the expiry rules now (`serve` also does, every hour).
    Sweep {
        #[arg(long, default_value = "conquer-course.sqlite")]
        db: PathBuf,
    },
    /// Replay every stored run and course proof with this build's referee.
    Audit {
        #[arg(long, default_value = "conquer-course.sqlite")]
        db: PathBuf,
    },
}
```

`serve` builds the router and hands axum a service that records each connection's peer
address, which the rate limiter and the count of new players read:

```rust
#[tokio::main]
async fn serve(
    db: PathBuf,
    addr: SocketAddr,
    web: Option<PathBuf>,
    no_rate_limit: bool,
) -> Result<ExitCode> {
    let service = Arc::new(open(&db)?);
    // The expiry rules, now and every hour after.
    let sweeper = Arc::clone(&service);
    tokio::spawn(async move {
        let mut every = tokio::time::interval(Duration::from_secs(3600));
        loop {
            every.tick().await;
            let service = Arc::clone(&sweeper);
            match tokio::task::spawn_blocking(move || service.sweep()).await {
                Ok(Ok(swept)) => eprintln!("sweep: {swept:?}"),
                Ok(Err(e)) => eprintln!("sweep failed: {e}"),
                Err(e) => eprintln!("sweep failed: {e}"),
            }
        }
    });
    let options = Options {
        web,
        rate: (!no_rate_limit).then_some(Rate::DEFAULT),
    };
    let app = router(service, &options);
    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .map_err(|e| format!("{addr}: {e}"))?;
    eprintln!("cc-server on http://{addr}/ (database {})", db.display());
    // The rate limiter and new players are counted by the peer's address.
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(async {
        let _ = tokio::signal::ctrl_c().await;
    })
    .await?;
    Ok(ExitCode::SUCCESS)
}
```

The binary's `Result` is an alias whose error is a `Box<dyn Error>`, so `?` converts
the service's `Refused` (which implements `std::error::Error`), a failed bind and
axum's I/O errors alike, and `main` prints whichever arrives after `error:`. The
sweeper is a task of its own that hands each sweep to the blocking pool, like a
request; the first tick of tokio's `interval` completes at once, which is the sweep at
start-up.

A session with curl, against a server started on a fresh database with
`serve --db cc.sqlite --addr 127.0.0.1:3917` (the token is from a test server that no
longer exists):

```sh
curl -s -X POST localhost:3917/api/players
```

```text
{"name":"swift-moose-10","token":"8240bc1898995deb59eecb617732e853"}
```

```sh
curl -s -X POST localhost:3917/api/runs -H 'content-type: application/json' \
  -d '{"token":"8240...","tape":"ARoWgdm1_L62AALxAgYBAjMKMgIjBgECMwoyAkAKAQK_AQYBAjMKHAJ6Cl4C",
       "ticks":1406,"hash":"049e14e27c3256b3"}'
```

```text
{"course":"b6befcb5d981161a","ticks":1406,"improved":true,"best":1406,"rank":1,
 "runs_left":{"left":29,"of":30}}
```

```sh
curl -s "localhost:3917/api/boards/training?limit=5"
```

```text
{"course":"b6befcb5d981161a","period":"all","rows":[{"rank":1,"name":"swift-moose-10",
 "ticks":1406,"tape":"ARoWgdm1_L62AALxAgYBAjMKMgIjBgECMwoyAkAKAQK_AQYBAjMKHAJ6Cl4C"}]}
```

(Long lines are wrapped here.) The tape is the golden training run, the same 60
characters as the share link of Chapter 13. After two lines at start-up (the first
sweep, and the address it listens on), the server's log has one line per submission:

```text
player accepted: swift-moose-10
run accepted: b6befcb5d981161a in 1406 ticks, rank 1
run refused (422 Unprocessable Entity): the server's replay ends at tick 1406 with hash
049e14e27c3256b3, your game said tick 1300 with hash 049e14e27c3256b3: are both on the
same version?
```

and the database holds what the schema promised, and nothing else:

```text
id|name|token_hash|created
1|swift-moose-10|2901fdaf03cc4072…|1795902987
id|course|player|week|ticks|hash
1|b6befcb5d981161a|1|2969|1406|049e14e27c3256b3
day|player|action|used
20785|1|run|1
```

`cc-server audit` on that file gives the line shown earlier, and `cc-server sweep`
finds nothing to remove yet:

```text
removed 0 courses, 0 runs, 0 players, 0 counters
```

## The game as a client

The game's side is `crates/cc-game/src/board.rs`, a plugin added always and active
only when there is a server: `--server http://127.0.0.1:3000` natively; in a browser,
`&server=` in the address or else the page's own origin, which is the server when
`cc-server --web` serves the game.

```rust
/// Where the server is. With no `url`, the game has no leaderboard at all.
#[derive(Resource, Clone, Debug)]
pub struct ServerSettings {
    /// The server's address, e.g. `http://127.0.0.1:3000`.
    pub url: Option<String>,
    /// Where your name and token are kept (`cc-player`).
    pub store: Store,
}

/// You, on the server: a name from its word lists, and the token that proves it.
#[derive(Clone, Debug, PartialEq)]
struct Identity {
    name: String,
    token: String,
}

const IDENTITY_KEY: &str = "cc-player";

/// What the game knows from the server about the active course.
#[derive(Resource, Default)]
pub struct Leaderboard {
    /// The board of the active course (by fingerprint), once it has arrived.
    pub board: Option<(u64, Result<Board, String>)>,
    pub period: Period,
    /// The answer to your last publish or share, as a sentence for the screen.
    pub status: Option<String>,
    identity: Option<Identity>,
    /// Requests sent and not yet answered.
    pub waiting: u32,
}

impl Leaderboard {
    /// Your name on the server, once you have one.
    pub fn you(&self) -> Option<&str> {
        self.identity.as_ref().map(|i| i.name.as_str())
    }
}

/// Things the rest of the game asks of the server.
#[derive(Message, Clone, Debug)]
pub enum BoardRequest {
    /// Rank the run that just ended.
    Publish,
    /// Share a course, with a run that finishes it (the editor sends the solver's
    /// route).
    Share { course: Box<Course>, proof: Tape },
}
```

### Requests that don't block a frame

The game uses `ehttp`, a small HTTP client from the egui project that uses `ureq` on a
thread natively and the browser's `fetch` on the web, and calls back when the answer
arrives. A frame must never wait for it, so the callback only pushes the answer into an
inbox, and a system empties the inbox once per frame:

```rust
/// Answers arrive on ehttp's thread natively, in a promise in a browser; a system
/// takes them from here once per frame.
#[derive(Resource, Clone, Default)]
struct Inbox(Arc<Mutex<Vec<Reply>>>);

enum Reply {
    Board {
        course: u64,
        period: Period,
        answer: Result<Board, String>,
    },
    Player {
        answer: Result<NewPlayer, String>,
        then: Then,
    },
    Run(Result<RunAccepted, String>),
    Course(Result<CourseAccepted, String>),
    Community(Result<Vec<CourseInfo>, String>),
}

/// The menu lists at most this many community courses.
const COMMUNITY: usize = 5;

/// A submission waiting for a token: the first one is sent once the server has
/// given you a name.
enum Then {
    Run(RunSubmission),
    Course(CourseSubmission),
}

impl Inbox {
    /// The replies, even if a panic poisoned the lock: a `Vec` of replies stays
    /// usable.
    fn replies(&self) -> MutexGuard<'_, Vec<Reply>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn push(&self, reply: Reply) {
        self.replies().push(reply);
    }

    fn take(&self) -> Vec<Reply> {
        std::mem::take(&mut *self.replies())
    }

    /// Send `request`; its answer, read as `T` or as a refusal, goes into the inbox
    /// wrapped by `wrap`.
    fn send<T: DeserializeOwned>(
        &self,
        request: ehttp::Request,
        wrap: impl FnOnce(Result<T, String>) -> Reply + Send + 'static,
    ) {
        let inbox = self.clone();
        ehttp::fetch(request, move |result| {
            let answer = result
                .map_err(|e| format!("no answer from the server ({e})"))
                .and_then(|response| read(&response));
            inbox.push(wrap(answer));
        });
    }
}

/// The server's answer: the value, or the sentence of its refusal.
fn read<T: DeserializeOwned>(response: &ehttp::Response) -> Result<T, String> {
    if response.ok {
        return response
            .json()
            .map_err(|e| format!("a strange answer: {e}"));
    }
    match response.json::<Refusal>() {
        Ok(refusal) => Err(refusal.error),
        Err(_) => Err(format!("{} {}", response.status, response.status_text)),
    }
}
```

The plan named `bevy_http_client`, which *Bevy Beyond Games*, Volume 2, Chapter 5
uses: it wraps ehttp (0.5 there) in Bevy messages, one typed request and response per
message type. The game calls ehttp 0.7 directly instead, because its requests chain: a
publish without a name is a request for a name, then the run. A dozen lines of inbox
and one `match` keep that chain in one place, where typed messages would spread it over
a system per type.

The board of the active course is asked for whenever the course changes (a Bevy run
condition, `resource_changed::<ActiveCourse>`): a built-in course by name, any other by
its fingerprint.

```rust
/// Ask for the board of `active`: a built-in course by name, any other by id.
fn ask(&mut self, active: &ActiveCourse) {
    let reference = active
        .builtin
        .map_or_else(|| course_id(active.track.fingerprint), str::to_string);
    let period = self.board.period;
    let query = match period {
        Period::All => "",
        Period::Week => "&period=week",
    };
    let Some(url) = self.url(&format!("/api/boards/{reference}?limit=5{query}"))
    else {
        return;
    };
    let course = active.track.fingerprint;
    self.board.board = None;
    self.board.waiting += 1;
    self.inbox
        .send(ehttp::Request::get(url), move |answer| Reply::Board {
            course,
            period,
            answer,
        });
}
```

Publishing needs a name. The first time you press P on the results screen, the game
asks the server for one and keeps the submission waiting; when the name and token
arrive, they are stored (`~/.conquer-course/cc-player`, or `localStorage`) and the run
is sent:

```rust
/// Send a submission with your token; with no name yet, ask for one first.
fn submit(&mut self, then: Then) {
    match self.board.identity.clone() {
        Some(you) => self.send_with(then, &you.token),
        None => {
            let Some(url) = self.url("/api/players") else {
                return;
            };
            self.board.waiting += 1;
            let request = ehttp::Request::post(url, Vec::new());
            self.inbox
                .send(request, move |answer| Reply::Player { answer, then });
        }
    }
}

fn send_with(&mut self, then: Then, token: &str) {
    match then {
        Then::Run(mut run) => {
            run.token = token.to_string();
            if let Some(request) = self.post("/api/runs", &run) {
                self.inbox.send(request, Reply::Run);
            }
        }
        Then::Course(mut course) => {
            course.token = token.to_string();
            if let Some(request) = self.post("/api/courses", &course) {
                self.inbox.send(request, Reply::Course);
            }
        }
    }
}

/// A JSON `POST` to the server (ehttp's `post_json` sets the content type).
fn post(
    &mut self,
    path: &str,
    body: &impl serde::Serialize,
) -> Option<ehttp::Request> {
    let request = ehttp::Request::post_json(self.url(path)?, body).ok()?;
    self.board.waiting += 1;
    Some(request)
}
```

What may be published is the game's own rule, checked before anything is sent: a
finished, live run. A replay is not your run.

```rust
fn send_requests(
    mut requests: MessageReader<BoardRequest>,
    run: Res<Run>,
    source: Res<InputSource>,
    mut client: Client,
) {
    for request in requests.read() {
        match request {
            BoardRequest::Publish => {
                let finished = run.summary.filter(|s| s.outcome == Outcome::Finished);
                let Some(summary) = finished else {
                    client.board.status = Some("Only a finished run is ranked.".into());
                    continue;
                };
                if !matches!(*source, InputSource::Live) {
                    client.board.status = Some("A replay is not your run.".into());
                    continue;
                }
                client.board.status = Some("Sending your run...".into());
                client.submit(Then::Run(RunSubmission {
                    token: String::new(),
                    tape: cc_share::encode_tape(&run.tape),
                    ticks: summary.ticks,
                    hash: hash_text(summary.final_hash),
                }));
            }
            BoardRequest::Share { course, proof } => {
                client.board.status = Some("Sharing the course...".into());
                client.submit(Then::Course(CourseSubmission {
                    token: String::new(),
                    course: cc_share::encode_course(course),
                    proof: cc_share::encode_tape(proof),
                }));
            }
        }
    }
}
```

### The server is outside, too

Rule 6 of the project says that anything read from outside is checked and replayed
before it is believed. The server is outside. It replayed every row before ranking it,
but a game can't know that the answer came from an honest server, or from a server at
all. So the board's best run becomes the ghost only after the game's own referee has
replayed it, and the ghost's time is the game's result, not the row's:

```rust
/// Take the server's answers. A board's best run becomes the ghost only after this
/// game's referee has replayed it to a finish, and only if it is faster than the
/// ghost there is.
fn receive(
    mut client: Client,
    active: Res<ActiveCourse>,
    mut ghost: ResMut<Ghost>,
    mut menu: Option<ResMut<Menu>>,
) {
    for reply in client.inbox.take() {
        client.board.waiting = client.board.waiting.saturating_sub(1);
        match reply {
            Reply::Board {
                course,
                period,
                answer,
            } => {
                // An answer for a course or a period no longer shown is dropped.
                if course != active.track.fingerprint || period != client.board.period {
                    continue;
                }
                if let Ok(board) = &answer
                    && let Some(best) = board_ghost(&active.track, board)
                    && faster(ghost.0.as_ref(), best.summary.ticks)
                {
                    ghost.0 = Some(best);
                    publish(&active, &ghost);
                }
                client.board.board = Some((course, answer));
            }
            Reply::Player { answer, then } => match answer {
                Ok(player) => {
                    let you = Identity {
                        name: player.name,
                        token: player.token,
                    };
                    let kept = format!("{} {}", you.name, you.token);
                    if let Err(e) = client.settings.store.set(IDENTITY_KEY, &kept) {
                        warn!("cannot keep your name: {e}");
                    }
                    client.send_with(then, &you.token);
                    client.board.identity = Some(you);
                }
                Err(e) => client.board.status = Some(format!("No name: {e}")),
            },
            Reply::Run(answer) => {
                client.board.status = Some(match answer {
                    Ok(accepted) => ranked(&accepted),
                    Err(e) => format!("Not ranked: {e}"),
                });
                client.ask(&active);
            }
            Reply::Community(answer) => {
                if let (Ok(list), Some(menu)) = (answer, menu.as_mut()) {
                    menu.community = community_courses(&list);
                }
            }
            Reply::Course(answer) => {
                client.board.status = Some(match answer {
                    Ok(shared) => format!(
                        "Shared as {}; listed once someone else finishes it ({})",
                        shared.id, shared.courses_left
                    ),
                    Err(e) => format!("Not shared: {e}"),
                });
            }
        }
    }
}

/// The board's fastest run, replayed here: `None` unless it decodes, belongs to this
/// course and finishes.
pub fn board_ghost(track: &Track, board: &Board) -> Option<GhostRun> {
    let tape = cc_share::decode_tape(&board.rows.first()?.tape).ok()?;
    let ghost = GhostRun::new(track, tape, GhostOrigin::Board).ok()?;
    (ghost.summary.outcome == Outcome::Finished).then_some(ghost)
}
```

The ghost rule of Chapter 13 is unchanged: the ghost is the fastest finished run known
for the course (a ghost asked for with `--ghost` stays, and the solver's route only
stands in until there is a run to race). The board's best is now one more run the game
knows. A unit test gives
`board_ghost` a row that claims 1 tick for the golden training run, a row whose tape
falls, one recorded on another course and one that isn't a tape; the first races with
the replay's 1,406 ticks, and the others never race:

```rust
fn a_board_row_races_only_after_this_referee_replays_it() {
    let (track, tape) = training();
    // The row claims 1 tick; the replay says 1406, and that is what races.
    let ghost = board_ghost(&track, &board(&cc_share::encode_tape(&tape))).unwrap();
    assert_eq!(ghost.summary.ticks, 1406);
    // A run that falls, one for another course, and damaged text never race.
    let falls = Tape {
        course: tape.course,
        changes: vec![(0, cc_sim::Input::RIGHT)],
    };
    let elsewhere = Tape {
        course: 7,
        ..tape.clone()
    };
    for bad in [
        cc_share::encode_tape(&falls),
        cc_share::encode_tape(&elsewhere),
        "not a tape".to_string(),
    ] {
        assert!(board_ghost(&track, &board(&bad)).is_none(), "{bad}");
    }
}
```

The board is drawn beside the menu and the results, in the HUD's ASCII:

```rust
/// The board, beside the menu and the results: the top five, your name, and the
/// answer to your last publish.
fn draw_board(
    board: Res<Leaderboard>,
    settings: Res<ServerSettings>,
    phase: Res<State<Phase>>,
    active: Res<ActiveCourse>,
    text: Single<(&mut Text, &mut Visibility), With<BoardText>>,
) {
    let (mut text, mut visibility) = text.into_inner();
    let shown =
        settings.url.is_some() && matches!(phase.get(), Phase::Menu | Phase::Ended);
    *visibility = if shown {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };
    if !shown {
        return;
    }
    let (title, other) = match board.period {
        Period::All => ("all time", "this week"),
        Period::Week => ("this week", "all time"),
    };
    let mut lines = vec![format!("Leaderboard, {title}   (B: {other})")];
    match &board.board {
        Some((course, Ok(b))) if *course == active.track.fingerprint => {
            if b.rows.is_empty() {
                lines.push("No ranked run yet.".to_string());
            }
            for row in &b.rows {
                let mark = if Some(row.name.as_str()) == board.you() {
                    ">"
                } else {
                    " "
                };
                lines.push(format!(
                    "{mark}{:>2}  {:<20} {:>7.2} s",
                    row.rank,
                    row.name,
                    seconds(row.ticks)
                ));
            }
        }
        Some((_, Err(e))) => lines.push(e.clone()),
        _ => lines.push("Asking the server...".to_string()),
    }
    if let Some(you) = board.you() {
        lines.push(format!("You are {you}"));
    }
    if *phase.get() == Phase::Ended {
        lines.push("P: publish your run".to_string());
    }
    if let Some(status) = &board.status {
        lines.push(status.clone());
    }
    text.0 = lines.join("\n");
}
```

![The browser build served by cc-server, on the flat course: the leaderboard (top right) holds one run of 4.74 s by smart-gecko-12, and the menu shows it as the ghost, "the leaderboard's best", after the browser replayed it.](../images/screens/ch21_board_menu.png)

![After a run held on the right arrow and a press of P: the server named the player bright-shrew-66, replayed the run and ranked it first with 4.49 s; the board marks your row, and the status line reads "Ranked: 4.49 s, place 1 (29 of 30 left today)".](../images/screens/ch21_board_published.png)

### Sharing a course, and the community list

The World Editor gained a Share button. It is enabled when the live verdict has a
route, and it sends the course with that route as its proof:

```rust
/// The server, as the editor sees it (Step 9): whether there is one, what it last
/// said, and where to send a course.
#[derive(SystemParam)]
struct Sharing<'w> {
    settings: Res<'w, ServerSettings>,
    board: Res<'w, Leaderboard>,
    requests: MessageWriter<'w, BoardRequest>,
}

impl Sharing<'_> {
    /// Share `course` with the route the solver found on it: the server replays the
    /// route instead of searching again.
    fn share(&mut self, course: &Course, verdict: &Verdict) {
        if let Verdict::Measuring { route, .. } | Verdict::Solved { route, .. } =
            verdict
            && route.tape.course == course.fingerprint()
        {
            self.requests.write(BoardRequest::Share {
                course: Box::new(course.clone()),
                proof: route.tape.clone(),
            });
        }
    }
}
```

The check that the route belongs to the course (`route.tape.course ==
course.fingerprint()`) covers the frames between an edit and the next verdict, when the
editor shows a new course but the route is still the old one's. The server would
refuse such a proof anyway; the editor doesn't send it.

![The browser's World Editor on a course carried in a link (the rooftops of Chapter 22): the live verdict found a 9.56 s route, and after Share the panel shows the server's answer, "Shared as 3b3a95121336e00e; listed once someone else finishes it (2 of 3 left today)".](../images/screens/ch21_share.png)

A shared course is listed once another player finishes it, and the menu shows the
community list after the built-in courses. Like the board's rows, each course is
checked before it is shown: it must decode, pass validation and have the fingerprint
the server says it has.

```rust
/// The community list, each time the menu opens.
fn ask_for_community(mut client: Client) {
    if let Some(url) = client.url("/api/courses") {
        client.board.waiting += 1;
        client
            .inbox
            .send(ehttp::Request::get(url), Reply::Community);
    }
}

/// The courses of a community list that decode, pass validation and have the
/// fingerprint the server says: the rest is dropped, like any bad link.
fn community_courses(list: &[CourseInfo]) -> Vec<Course> {
    list.iter()
        .filter_map(|info| {
            let course = cc_share::decode_course(&info.course).ok()?;
            (parse_hex64(&info.id) == Some(course.fingerprint())).then_some(course)
        })
        .take(COMMUNITY)
        .collect()
}
```

![The native menu with a server: after the built-in courses, the community list holds the course shared above, which another player has finished since; selecting it loads it, and its board is the server's board for that fingerprint.](../images/screens/ch21_community.png)

## Testing the server

The server's tests (`crates/cc-server/tests/server.rs`) drive the real router with no
network: a request goes straight into it with `tower::ServiceExt::oneshot`, with the
peer address added as an extension, as axum's connection would add it. A test clock
replaces the wall clock, so days and weeks pass in a line of code. The submissions are
the golden runs, and slower runs are made by standing still first: on a course with no
cannons, holding nothing for 60 ticks at the spawn changes nothing else, so the run
finishes exactly 60 ticks later.

```rust
async fn a_golden_run_is_replayed_and_ranked() {
    let server = Server::new(Policy::default());
    let (course, tape) = golden("training");
    let alice = server.new_player(1).await;
    assert!(cc_server::names::is_valid(&alice.name), "{}", alice.name);

    let (status, body) = server.submit(&alice, &course, &tape).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let accepted: RunAccepted = serde_json::from_value(body).unwrap();
    assert_eq!(
        (accepted.ticks, accepted.rank, accepted.improved),
        (1406, 1, true)
    );
    assert_eq!(accepted.runs_left.to_string(), "29 of 30 left today");

    // A slower run is counted but changes nothing on the board.
    let (status, body) = server.submit(&alice, &course, &delayed(&tape, 60)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let slower: RunAccepted = serde_json::from_value(body).unwrap();
    assert_eq!(
        (slower.ticks, slower.best, slower.improved),
        (1466, 1406, false)
    );

    let bob = server.new_player(2).await;
    server.submit(&bob, &course, &delayed(&tape, 12)).await;
    let board = server.board("training").await;
    let rows: Vec<_> = board
        .rows
        .iter()
        .map(|r| (r.rank, r.name.as_str(), r.ticks))
        .collect();
    assert_eq!(
        rows,
        [(1, alice.name.as_str(), 1406), (2, bob.name.as_str(), 1418)]
    );
    // A row's tape is the run itself: anyone can replay it.
    let row = cc_share::decode_tape(&board.rows[0].tape).unwrap();
    assert_eq!(row, tape);
    // The same board by id.
    assert_eq!(server.board(&board.course).await, board);
}
```

The refusals, with every way a claim can be wrong:

```rust
async fn a_run_is_believed_only_if_the_replay_agrees() {
    let server = Server::new(Policy::default());
    let (course, tape) = golden("training");
    let alice = server.new_player(1).await;
    let honest = |ticks: u32, hash: &str| {
        json!({ "token": alice.token, "tape": encode_tape(&tape), "ticks": ticks,
                "hash": hash })
    };

    // The claim must match the server's replay to the tick and to the bit.
    let (status, body) = server
        .call("POST", "/api/runs", Some(honest(1405, "049e14e27c3256b3")))
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        refusal(&body),
        "the server's replay ends at tick 1406 with hash 049e14e27c3256b3, your game \
         said tick 1405 with hash 049e14e27c3256b3: are both on the same version?"
    );
    let (status, _) = server
        .call("POST", "/api/runs", Some(honest(1406, "049e14e27c3256b4")))
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let (status, _) = server
        .call("POST", "/api/runs", Some(honest(1406, "nonsense")))
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // A run that falls is not ranked, whatever it claims.
    let fall = Tape {
        course: tape.course,
        changes: vec![(0, Input::RIGHT)],
    };
    let (status, body) = server.submit(&alice, &course, &fall).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(refusal(&body).starts_with("the run falls at"), "{body}");

    // A tape for a course the server doesn't have; damaged bytes; a stranger.
    let elsewhere = Tape {
        course: 42,
        ..tape.clone()
    };
    let (status, _) = server.submit(&alice, &course, &elsewhere).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let damaged =
        json!({ "token": alice.token, "tape": "AAAA", "ticks": 1, "hash": "0" });
    let (status, _) = server.call("POST", "/api/runs", Some(damaged)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let stranger = NewPlayer {
        name: "brave-otter-12".into(),
        token: "0".repeat(32),
    };
    let (status, _) = server.submit(&stranger, &course, &tape).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    // Nothing of that reached the board.
    assert!(server.board("training").await.rows.is_empty());
}
```

The daily limits, which reset at midnight UTC (the test clock starts at noon):

```rust
async fn daily_limits_count_and_reset() {
    let policy = Policy {
        runs_per_day: 2,
        ..Policy::default()
    };
    let server = Server::new(policy);
    let (course, tape) = golden("gaps");
    let alice = server.new_player(1).await;
    for _ in 0..2 {
        assert_eq!(
            server.submit(&alice, &course, &tape).await.0,
            StatusCode::OK
        );
    }
    let (status, body) = server.submit(&alice, &course, &tape).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(
        refusal(&body),
        "ranked runs: 0 of 2 left today; the count resets at 00:00 UTC"
    );
    let (_, body) = server
        .call("GET", &format!("/api/quota/{}", alice.name), None)
        .await;
    let quota: Quota = serde_json::from_value(body).unwrap();
    assert_eq!((quota.runs.left, quota.courses.left), (0, 3));

    // T0 is noon: twelve hours later is a new day.
    server.advance(DAY / 2);
    assert_eq!(
        server.submit(&alice, &course, &tape).await.0,
        StatusCode::OK
    );

    // Three new players per address per day: Alice was yesterday's first.
    for _ in 0..3 {
        server.new_player(1).await;
    }
    let (status, body) = server.call_from(1, "POST", "/api/players", None).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(
        refusal(&body),
        "new players from your address: 0 of 3 left today; the count resets at 00:00 UTC"
    );
    server.new_player(2).await;
}
```

Courses: a proof for another course, a proof that falls, a built-in course, a
duplicate; then the listing rule. A course reseeded from training is a different course
to the referee (the seed is part of the fingerprint) and the same run to the runner
(training has no cannons), which makes proofs easy to come by:

```rust
async fn a_course_is_shared_with_a_proof_and_listed_when_someone_else_finishes() {
    let server = Server::new(Policy::default());
    let (training, run) = golden("training");
    let course = reseeded(&training, 7);
    let proof = Tape {
        course: course.fingerprint(),
        ..run.clone()
    };
    let author = server.new_player(1).await;
    let share = |course: &Course, proof: &Tape| {
        json!({ "token": author.token, "course": encode_course(course),
                "proof": encode_tape(proof) })
    };

    // A proof must finish the course it comes with.
    let (status, body) = server
        .call("POST", "/api/courses", Some(share(&course, &run)))
        .await;
    assert_eq!(
        (status, refusal(&body).as_str()),
        (
            StatusCode::BAD_REQUEST,
            "the proof was recorded on another course"
        )
    );
    let falls = Tape {
        course: course.fingerprint(),
        changes: vec![(0, Input::RIGHT)],
    };
    let (status, _) = server
        .call("POST", "/api/courses", Some(share(&course, &falls)))
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    // Built-in courses are not shared again.
    let (status, _) = server
        .call("POST", "/api/courses", Some(share(&training, &run)))
        .await;
    assert_eq!(status, StatusCode::CONFLICT);

    let (status, body) = server
        .call("POST", "/api/courses", Some(share(&course, &proof)))
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let accepted: CourseAccepted = serde_json::from_value(body).unwrap();
    assert_eq!(accepted.id, format!("{:016x}", course.fingerprint()));
    assert_eq!(
        (accepted.proof_ticks, accepted.courses_left.left),
        (1406, 2)
    );
    let (status, _) = server
        .call("POST", "/api/courses", Some(share(&course, &proof)))
        .await;
    assert_eq!(status, StatusCode::CONFLICT);

    // Not listed while only its author has finished it...
    server.submit(&author, &course, &proof).await;
    let (_, list) = server.call("GET", "/api/courses", None).await;
    assert_eq!(list, json!([]));
    // ...listed once someone else has.
    let other = server.new_player(2).await;
    assert_eq!(
        server.submit(&other, &course, &delayed(&proof, 30)).await.0,
        StatusCode::OK
    );
    let (_, list) = server.call("GET", "/api/courses", None).await;
    let list: Vec<CourseInfo> = serde_json::from_value(list).unwrap();
    assert_eq!(list.len(), 1);
    let info = &list[0];
    assert_eq!((info.listed, info.keeper, info.players), (true, false, 2));
    assert_eq!(
        (info.best_ticks, info.expires_in_days),
        (Some(1406), Some(14))
    );
    assert_eq!(info.author.as_deref(), Some(author.name.as_str()));
    // What is stored has no name: shared content carries no free text.
    let stored = cc_share::decode_course(&info.course).unwrap();
    assert_eq!(stored.name, "");
    assert_eq!(stored.fingerprint(), course.fingerprint());
    assert_eq!(server.board(&accepted.id).await.rows.len(), 2);
}
```

And time: weekly boards, expiry after 14 and 30 days, a keeper with ten players, an
idle player:

```rust
async fn weekly_boards_restart_and_shared_courses_expire() {
    let server = Server::new(Policy::default());
    let (training, run) = golden("training");
    let alice = server.new_player(1).await;
    let bob = server.new_player(1).await;

    // This week: Alice 1466 ticks. Next week: Bob 1418, then Alice 1426.
    server.submit(&alice, &training, &delayed(&run, 60)).await;
    server.advance(7 * DAY);
    server.submit(&bob, &training, &delayed(&run, 12)).await;
    server.submit(&alice, &training, &delayed(&run, 20)).await;
    let ticks = |board: Board| board.rows.iter().map(|r| r.ticks).collect::<Vec<_>>();
    assert_eq!(
        ticks(server.board("training?period=week").await),
        [1418, 1426]
    );
    assert_eq!(ticks(server.board("training").await), [1418, 1426]);

    // Three shared courses, on three days: one nobody plays, one another player
    // finished once, one ten players finished.
    let author = server.new_player(2).await;
    let mut ids = Vec::new();
    for seed in 1..=3 {
        let course = reseeded(&training, seed);
        let proof = Tape {
            course: course.fingerprint(),
            ..run.clone()
        };
        let body = json!({ "token": author.token, "course": encode_course(&course),
                           "proof": encode_tape(&proof) });
        let (status, body) = server.call("POST", "/api/courses", Some(body)).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        ids.push((course, proof));
    }
    server.submit(&alice, &ids[1].0, &ids[1].1).await;
    for peer in 10..20 {
        let player = server.new_player(peer).await;
        server.submit(&player, &ids[2].0, &ids[2].1).await;
    }
    let idle = server.new_player(3).await;

    // 15 days on: the listed course without players is gone; the unlisted one has 15
    // days left; the keeper stays. Old weeks keep only each player's best.
    server.advance(15 * DAY);
    let (_, list) = server.call("GET", "/api/courses", None).await;
    let list: Vec<CourseInfo> = serde_json::from_value(list).unwrap();
    assert_eq!(list.len(), 2);
    let swept = server.sweep().await;
    assert_eq!((swept.courses, swept.players), (1, 0));
    // Alice's 1466 of the first week was not her best.
    assert_eq!(swept.runs, 1 + 1);
    let gone = format!("/api/courses/{:016x}", ids[1].0.fingerprint());
    assert_eq!(
        server.call("GET", &gone, None).await.0,
        StatusCode::NOT_FOUND
    );
    let unlisted = format!("/api/courses/{:016x}", ids[0].0.fingerprint());
    let (_, info) = server.call("GET", &unlisted, None).await;
    let info: CourseInfo = serde_json::from_value(info).unwrap();
    assert_eq!((info.listed, info.expires_in_days), (false, Some(15)));

    // 16 more days: the unlisted course goes, the keeper stays, and so does every
    // player who has a run or a course; the idle one goes.
    server.advance(16 * DAY);
    let swept = server.sweep().await;
    assert_eq!((swept.courses, swept.players), (1, 1));
    let keeper = format!("/api/courses/{:016x}", ids[2].0.fingerprint());
    let (_, info) = server.call("GET", &keeper, None).await;
    let info: CourseInfo = serde_json::from_value(info).unwrap();
    assert_eq!(
        (info.keeper, info.players, info.expires_in_days),
        (true, 10, None)
    );
    let (status, _) = server
        .call("GET", &format!("/api/quota/{}", idle.name), None)
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(ticks(server.board("training").await), [1418, 1426]);
}
```

The game's side has an end-to-end test (`crates/cc-game/tests/board.rs`). It starts a
real server with an empty database on a free port, in a thread with its own tokio
runtime:

```rust
/// Start a server with an empty database on a free port; its address.
fn start_server() -> String {
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        runtime.block_on(async move {
            let db = Db::in_memory().unwrap();
            let service = Arc::new(Service::new(db, Policy::default(), system_clock()));
            let app = router(service, &Options::default());
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            sender.send(listener.local_addr().unwrap()).unwrap();
            let app = app.into_make_service_with_connect_info::<SocketAddr>();
            axum::serve(listener, app).await.unwrap();
        });
    });
    format!("http://{}", receiver.recv().unwrap())
}
```

and then plays the golden training run through the live input path, publishes it,
waits for the board, and checks the ghost:

```rust
fn a_live_run_is_published_ranked_and_raced() {
    let url = start_server();
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../cc-sim/tests/golden/training.golden.ron");
    let golden: Golden =
        ron::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, StatesPlugin))
        .add_plugins(RunPlugin {
            course: cc_game::load_course("training").unwrap(),
            source: InputSource::Live,
            start: Phase::Running,
        })
        .add_plugins(BoardPlugin(ServerSettings {
            url: Some(url),
            store: Store::Off,
        }))
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(
            1.0 / f64::from(TICK_HZ),
        )));

    // Play the golden run as the keyboard would. Every update is a tick, so nothing
    // may wait before it: the (empty) board's answer arrives whenever it does.
    app.update();
    while app.world().resource::<Run>().summary.is_none() {
        let tick = app.world().resource::<Run>().current.tick;
        app.world_mut().resource_mut::<HeldInput>().0 = golden.tape.input_at(tick);
        app.update();
    }
    assert_eq!(app.world().resource::<Run>().summary, Some(golden.expected));

    // P on the results screen: a name first, then the run, then the board again.
    app.world_mut().write_message(BoardRequest::Publish);
    wait_for(&mut app, "ranking", |w| {
        let board = w.resource::<Leaderboard>();
        board.waiting == 0
            && board
                .status
                .as_deref()
                .is_some_and(|s| s != "Sending your run...")
    });
    let board = app.world().resource::<Leaderboard>();
    let you = board.you().expect("a name from the server").to_string();
    assert_eq!(
        board.status.as_deref(),
        Some("Ranked: 11.72 s, place 1 (29 of 30 left today)")
    );
    let (_, answer) = board.board.as_ref().unwrap();
    let rows = &answer.as_ref().unwrap().rows;
    assert_eq!(
        (rows.len(), rows[0].name.as_str(), rows[0].ticks),
        (1, you.as_str(), 1406)
    );

    // The board's best is the ghost now, timed by this game's replay.
    let ghost = app.world().resource::<Ghost>().0.as_ref().unwrap();
    assert_eq!(ghost.origin, GhostOrigin::Board);
    assert_eq!(ghost.summary, golden.expected);
}
```

```text
test a_live_run_is_published_ranked_and_raced ... ok
```

## How it was built

The built-in courses moved first, from `cc-game` to `cc-share`, because the server
needed them and could not link the game. The game re-exports them, and its tests,
including the one that compares the compiled-in courses with the files, passed
unchanged. The API messages came next, in the same crate.

The server was written from the inside out: the pure parts (names, policy, the
referee's checks), then the database, then `Service`, then HTTP. The library compiled
on the first try; Clippy asked for `&Path` instead of `&PathBuf` in the binary. The
first run of the seven integration tests had two failures, both in the tests. One test
expected the training run's hash as a hex string written from memory,
`049e0f2e01b8a2b3`; the golden file's `332726385450833587` is `049e14e27c3256b3`. The
other forgot that its clock had crossed midnight, so the address that had used one of
its three new players the day before had three again. A third failure, on the next
run, was the test helper's: it replays each tape to make an honest claim, and a tape
for an unknown course has nothing to replay on; it now claims nothing, and the server's
404 is what the test checks.

Then the real server was tried with curl (the session above, run again after the
arm-reach change of Chapter 20 gave the courses new fingerprints), with `sqlite3` on
its file, and with `cc-server audit`.

The game's end-to-end test failed twice. First the run finished in 1,492 ticks instead
of 1,406. The test waited for the first (empty) board before playing, by updating the
app; with a manual clock of one tick per update, every update of the wait was a tick
with no key held, and the runner stood at the spawn for 86 of them. The test now plays
first; the board's answer arrives whenever it does. Second, every submission was
refused with `415 Unsupported Media Type`. ehttp's `Request::post` sets
`Content-Type: text/plain`, and `with_header` *adds* a header rather than replacing
one, so the request carried two content types and axum's `Json` extractor read the
first. `Request::post_json` sets the right one.

Clippy then flagged `BoardRequest::Share` as 216 bytes in an enum whose other variant
is empty; the course is boxed.

The browser build compiled with no change (the module grew from 55.5 to 55.7 MB), and
headless Chrome, driven over the DevTools protocol, played it against
`cc-server --web web/dist`: the screenshots above. The run published from the browser
is stored with the hash `9006ce3c613b91f3`, the golden hash of the flat course: the
browser's referee, the server's and the golden file agree to the bit, as they did in
Chapter 13 without a server. The same session shared a course from the editor, and it
showed what was missing: the course was on the server, but nothing in the game could
find it. The community list in the menu came last, with its own check.

A later review of the code found one error path in `Db::in_transaction`. The first
version wrote `BEGIN IMMEDIATE` and `COMMIT` itself and rolled back when the closure
returned an error, but a failed `COMMIT`, or a panic inside the closure, left the
transaction open on the server's one connection, and the next request's `BEGIN` would
have failed. It now holds a rusqlite `Transaction`, which rolls back when it is dropped
without a commit. It is made with `new_unchecked`, which borrows the connection shared,
so that the closure can still be handed the `Db`; the `&mut self` of `in_transaction`
already rules out a nested transaction.

## Common pitfalls

- **Trusting the time.** A leaderboard that stores the time a client sends is a
  leaderboard of whoever writes the best request. Store what the referee computes.
- **Ignoring disagreement.** Ranking the server's result when the client's differs hides
  a version mismatch or a determinism bug. Refuse and say why.
- **Searching on request.** A server that runs a search for every submission gives every
  caller a lever on its CPU. Ask for a proof and replay it.
- **64-bit numbers in JSON.** They arrive rounded in a browser. Send them as text.
- **Blocking an async worker.** A replay or a synchronous database call on an async
  thread stalls every request that thread is serving. Use the blocking pool.
- **Checking a limit once.** A count checked before a slow step can be passed by two
  requests at once. Check again where the count is written, in the same transaction.
- **Trusting a forwarded address.** `X-Forwarded-For` is written by whoever sends the
  request unless a proxy you control rewrites it.
- **Waiting by updating.** In a test with a manual clock, every `app.update()` is
  time passing. Don't spend ticks waiting for a network answer.
- **Adding instead of setting headers.** ehttp's `with_header` appends; a second
  `Content-Type` is not an override.

## Summary

- `cc-server` (axum, tokio, rusqlite, tower_governor) ranks a run only after replaying
  its tape with `cc-sim`, and only if the replay finishes and matches the tick and hash
  the player's game reported.
- A shared course comes with a run that finishes it; the server replays the proof
  (21 µs on training) instead of searching (0.09 s on training, about 1.9 s on cannons),
  and lists the course once another player has finished it.
- No free text and no addresses are stored: names come from 64 × 64 × 90 combinations
  of two word lists, tokens are kept as SHA-256 hashes, and new players per address are
  counted in memory. An IPv6 address counts as its /64, for both address limits.
- Policy is a struct: 30 ranked runs and 3 courses per player per day, 3 new players per
  address per day, a rate limit of 20 requests then one per 250 ms, two-minute runs,
  courses of at most 200 pieces.
- Boards are each player's best, all time and this week (from Monday 00:00 UTC), from
  one table and SQL window functions; the expiry rules (30 and 14 days, keepers at 10
  players) and the thinning of old weeks run in one transaction every hour.
- `cc-server audit` replays everything stored, the golden-file check for a database.
- The game publishes with P, keeps its name in its store, races the board's best only
  after its own replay, shares courses from the editor with the solver's route as proof,
  and lists community courses in the menu; nothing it does blocks a frame.

## Exercises

1. Add a route that returns one player's best run on a course, so a player can race a
   named rival instead of the board's best.
   *Hint:* `Db::board` with a filter on the player's name; the game replays the tape
   exactly as it replays a board row.
2. Give the high and the low path of a course their own boards (the article's first
   design problem).
   *Hint:* the server can tell which path a run took by replaying it and looking at the
   states it passes through (which holds were grabbed), a function of the tape; key the
   board by course and path.
3. Turn the audit into a migration: after a deliberate change to `cc-sim`, re-rank every
   run with its new result.
   *Hint:* decide first what happens to runs that no longer finish, and to boards whose
   order changes; write the decision down before the code.
4. Run the server behind a reverse proxy, with the rate limit still per player address.
   *Hint:* `SmartIpKeyExtractor`, and a firewall rule or a check of the peer address that
   makes the proxy the only way in.
5. Refresh the board on the results screen while you look at it.
   *Hint:* a timer in `board.rs` that calls `Client::ask` every ten seconds while in
   `Phase::Ended`; count it against the rate limit.
