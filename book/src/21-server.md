# A Server that Replays Every Run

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
{{#include ../../crates/cc-server/src/db.rs:schema}}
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
{{#include ../../crates/cc-server/src/names.rs:words}}
```

```rust
{{#include ../../crates/cc-server/src/names.rs:make}}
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
{{#include ../../crates/cc-server/src/lib.rs:new_player}}
```

The count per address is a map from the address's network to the day it was counted
on and the players made that day; an entry from an earlier day starts again at zero.
"Address" means an IPv4 address, but not an IPv6 one:

```rust
{{#include ../../crates/cc-server/src/policy.rs:network}}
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
{{#include ../../crates/cc-share/src/api.rs:ids}}
```

A browser parses every JSON number as an `f64`, which holds integers exactly only up
to $2^{53}$. The training course's fingerprint, 13,168,240,218,446,304,794, would arrive
in a browser as 13,168,240,218,446,305,280. The game in a browser is a Rust program
and would parse it correctly, but any other client, a page of statistics or a test
written in JavaScript, would get it wrong without an error. Text has no such limit.

A run to rank carries the player's token, the tape, and the result the player's own
game computed:

```rust
{{#include ../../crates/cc-share/src/api.rs:run_messages}}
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
{{#include ../../crates/cc-server/src/referee.rs:claim}}
```

```rust
{{#include ../../crates/cc-server/src/referee.rs:judge_run}}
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
{{#include ../../crates/cc-server/src/referee.rs:judge_course}}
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
{{#include ../../crates/cc-server/src/lib.rs:service}}
```

Ranking a run is the longest of them, and its order is the point:

```rust
{{#include ../../crates/cc-server/src/lib.rs:submit_run}}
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
{{#include ../../crates/cc-server/src/lib.rs:refused}}
```

`http.rs` maps each to a status: 400 for a submission that is malformed (it cannot be
read, has too many pieces, or brings a proof for another course), 401 for an unknown
token, 404 for an unknown course or name, 409 for a course already shared, 422 for a
run the referee does not accept, 429 for a limit, 500 for the server's own failures.
The body of a refusal is always `{"error": ...}` with the sentence from `Display`:

```rust
{{#include ../../crates/cc-server/src/http.rs:status}}
```

A request can also fail before the service sees it: a body that is not JSON, or not a
submission, a `period` that is neither `week` nor `all`, a path that is not text.
axum's extractors answer those themselves, with the right status but a plain-text
sentence, which a client expecting `{"error": ...}` can't read. So every handler takes
its input through a wrapper:

```rust
{{#include ../../crates/cc-server/src/http.rs:readable}}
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
{{#include ../../crates/cc-server/tests/server.rs:unreadable_test}}
```

## Limits

The article's limits sat on "shared or paid actions", and its interface said "N of M
left today" so that a limit read as a rule and not as an error. This server has no paid
actions, but shared actions still fill shared space and cost a replay. The numbers are
one struct:

```rust
{{#include ../../crates/cc-server/src/policy.rs:policy}}
```

Thirty ranked runs a day is more than a player who means it will publish, and few
enough that a script cannot flood a board. Three courses a day is the article's spirit:
"with only a few makes a day, players choose carefully". The day is UTC, and so is the
week the boards use:

```rust
{{#include ../../crates/cc-server/src/policy.rs:calendar}}
```

`div_euclid` rather than `/` keeps days before 1970 in the right day, a detail no real
clock needs but a test of the calendar does. The daily counts are rows of the quota
table:

```rust
{{#include ../../crates/cc-server/src/db.rs:quota}}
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
{{#include ../../crates/cc-server/src/http.rs:rate_limit}}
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
{{#include ../../crates/cc-server/src/db.rs:record_run}}
```

The insert is an upsert with a condition: a second run in the same week replaces the
first only if it is faster (`WHERE excluded.ticks < runs.ticks`). The same call marks
the course as played (its expiry clock restarts) and lists a shared course the first
time someone other than its author finishes it.

A board is each player's best, fastest first, with ties going to the run submitted
first. SQL's window functions say exactly that:

```rust
{{#include ../../crates/cc-server/src/db.rs:board}}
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
{{#include ../../crates/cc-server/src/db.rs:sweep}}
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
{{#include ../../crates/cc-server/src/lib.rs:audit}}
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
{{#include ../../crates/cc-server/src/http.rs:router}}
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
{{#include ../../crates/cc-server/src/http.rs:no_route}}
```

Each handler runs its work on tokio's blocking pool:

```rust
{{#include ../../crates/cc-server/src/http.rs:handlers}}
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
{{#include ../../crates/cc-server/src/main.rs:commands}}
```

`serve` builds the router and hands axum a service that records each connection's peer
address, which the rate limiter and the count of new players read:

```rust
{{#include ../../crates/cc-server/src/main.rs:serve}}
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
{{#include ../../crates/cc-game/src/board.rs:settings}}
```

### Requests that don't block a frame

The game uses `ehttp`, a small HTTP client from the egui project that uses `ureq` on a
thread natively and the browser's `fetch` on the web, and calls back when the answer
arrives. A frame must never wait for it, so the callback only pushes the answer into an
inbox, and a system empties the inbox once per frame:

```rust
{{#include ../../crates/cc-game/src/board.rs:inbox}}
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
{{#include ../../crates/cc-game/src/board.rs:ask}}
```

Publishing needs a name. The first time you press P on the results screen, the game
asks the server for one and keeps the submission waiting; when the name and token
arrive, they are stored (`~/.conquer-course/cc-player`, or `localStorage`) and the run
is sent:

```rust
{{#include ../../crates/cc-game/src/board.rs:submit}}
```

What may be published is the game's own rule, checked before anything is sent: a
finished, live run. A replay is not your run.

```rust
{{#include ../../crates/cc-game/src/board.rs:send_requests}}
```

### The server is outside, too

Rule 6 of the project says that anything read from outside is checked and replayed
before it is believed. The server is outside. It replayed every row before ranking it,
but a game can't know that the answer came from an honest server, or from a server at
all. So the board's best run becomes the ghost only after the game's own referee has
replayed it, and the ghost's time is the game's result, not the row's:

```rust
{{#include ../../crates/cc-game/src/board.rs:receive}}
```

The ghost rule of Chapter 13 is unchanged: the ghost is the fastest finished run known
for the course (a ghost asked for with `--ghost` stays, and the solver's route only
stands in until there is a run to race). The board's best is now one more run the game
knows. A unit test gives
`board_ghost` a row that claims 1 tick for the golden training run, a row whose tape
falls, one recorded on another course and one that isn't a tape; the first races with
the replay's 1,406 ticks, and the others never race:

```rust
{{#include ../../crates/cc-game/src/board.rs:board_ghost_test}}
```

The board is drawn beside the menu and the results, in the HUD's ASCII:

```rust
{{#include ../../crates/cc-game/src/board.rs:draw_board}}
```

![The browser build served by cc-server, on the flat course: the leaderboard (top right) holds one run of 4.74 s by smart-gecko-12, and the menu shows it as the ghost, "the leaderboard's best", after the browser replayed it.](../images/screens/ch21_board_menu.png)

![After a run held on the right arrow and a press of P: the server named the player bright-shrew-66, replayed the run and ranked it first with 4.49 s; the board marks your row, and the status line reads "Ranked: 4.49 s, place 1 (29 of 30 left today)".](../images/screens/ch21_board_published.png)

### Sharing a course, and the community list

The World Editor gained a Share button. It is enabled when the live verdict has a
route, and it sends the course with that route as its proof:

```rust
{{#include ../../crates/cc-game/src/editor.rs:sharing}}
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
{{#include ../../crates/cc-game/src/board.rs:community}}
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
{{#include ../../crates/cc-server/tests/server.rs:ranked_test}}
```

The refusals, with every way a claim can be wrong:

```rust
{{#include ../../crates/cc-server/tests/server.rs:refused_test}}
```

The daily limits, which reset at midnight UTC (the test clock starts at noon):

```rust
{{#include ../../crates/cc-server/tests/server.rs:limits_test}}
```

Courses: a proof for another course, a proof that falls, a built-in course, a
duplicate; then the listing rule. A course reseeded from training is a different course
to the referee (the seed is part of the fingerprint) and the same run to the runner
(training has no cannons), which makes proofs easy to come by:

```rust
{{#include ../../crates/cc-server/tests/server.rs:course_test}}
```

And time: weekly boards, expiry after 14 and 30 days, a keeper with ten players, an
idle player:

```rust
{{#include ../../crates/cc-server/tests/server.rs:expiry_test}}
```

The game's side has an end-to-end test (`crates/cc-game/tests/board.rs`). It starts a
real server with an empty database on a free port, in a thread with its own tokio
runtime:

```rust
{{#include ../../crates/cc-game/tests/board.rs:start_server}}
```

and then plays the golden training run through the live input path, publishes it,
waits for the board, and checks the ghost:

```rust
{{#include ../../crates/cc-game/tests/board.rs:publish_test}}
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
