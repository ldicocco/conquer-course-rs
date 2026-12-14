//! The server end to end, through its HTTP routes, with no network: requests go
//! straight into the router (`tower::ServiceExt::oneshot`), and a test clock stands
//! in for the wall clock. The runs are the golden runs.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::{Request, StatusCode};
use cc_server::db::{Db, NewRun, Swept};
use cc_server::http::{Options, Rate, router};
use cc_server::policy::{DAY, Policy, week};
use cc_server::{Clock, Refused, Service};
use cc_share::api::{
    Board, CourseAccepted, CourseInfo, NewPlayer, Quota, Refusal, RunAccepted,
    RunSubmission,
};
use cc_share::{encode_course, encode_tape};
use cc_sim::{Course, Golden, Input, Tape, Track, replay};
use serde::Deserialize;
use serde_json::{Value, json};
use tower::ServiceExt;

/// 2026-11-25T12:00:00Z, a Wednesday.
const T0: i64 = 1_795_608_000;

struct Server {
    app: Router,
    service: Arc<Service>,
    clock: Arc<AtomicI64>,
}

impl Server {
    fn new(policy: Policy) -> Server {
        Server::with(Db::in_memory().unwrap(), policy, Options::default())
    }

    fn with(db: Db, policy: Policy, options: Options) -> Server {
        let clock = Arc::new(AtomicI64::new(T0));
        let read = Arc::clone(&clock);
        let now: Clock = Arc::new(move || read.load(Ordering::SeqCst));
        let service = Arc::new(Service::new(db, policy, now));
        Server {
            app: router(Arc::clone(&service), &options),
            service,
            clock,
        }
    }

    fn advance(&self, seconds: i64) {
        self.clock.fetch_add(seconds, Ordering::SeqCst);
    }

    /// The sweep is not a route: the server runs it on a timer, and on
    /// `cc-server sweep`.
    async fn sweep(&self) -> Swept {
        let service = Arc::clone(&self.service);
        tokio::task::spawn_blocking(move || service.sweep().unwrap())
            .await
            .unwrap()
    }

    /// A request from `peer`, with a JSON body if given: the status and the JSON
    /// answer.
    async fn call_from(
        &self,
        peer: u8,
        method: &str,
        uri: &str,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        let peer = IpAddr::V4(Ipv4Addr::new(192, 0, 2, peer));
        self.call_at(peer, method, uri, body).await
    }

    /// A request from the address `peer`.
    async fn call_at(
        &self,
        peer: IpAddr,
        method: &str,
        uri: &str,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        let request = Request::builder()
            .method(method)
            .uri(uri)
            .header("content-type", "application/json")
            .extension(ConnectInfo(SocketAddr::new(peer, 40_000)))
            .body(body.map_or(Body::empty(), |b| Body::from(b.to_string())))
            .unwrap();
        self.send(request).await
    }

    /// A POST of `body` as it is, with `content_type` if given: for requests that
    /// are not JSON, or not even text.
    async fn post_raw(
        &self,
        uri: &str,
        content_type: Option<&str>,
        body: impl Into<Body>,
    ) -> (StatusCode, Value) {
        let mut request = Request::builder().method("POST").uri(uri);
        if let Some(content_type) = content_type {
            request = request.header("content-type", content_type);
        }
        let request = request
            .extension(ConnectInfo(SocketAddr::new(
                IpAddr::V4(Ipv4Addr::new(192, 0, 2, 1)),
                40_000,
            )))
            .body(body.into())
            .unwrap();
        self.send(request).await
    }

    /// The status and the JSON answer; an answer that is not JSON comes back as a
    /// JSON string.
    async fn send(&self, request: Request<Body>) -> (StatusCode, Value) {
        let response = self.app.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let value = serde_json::from_slice(&bytes)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&bytes).into()));
        (status, value)
    }

    async fn call(
        &self,
        method: &str,
        uri: &str,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        self.call_from(1, method, uri, body).await
    }

    async fn new_player(&self, peer: u8) -> NewPlayer {
        let (status, body) = self.call_from(peer, "POST", "/api/players", None).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        serde_json::from_value(body).unwrap()
    }

    /// Submit a run with the claim the player's own referee would make.
    async fn submit(
        &self,
        player: &NewPlayer,
        course: &Course,
        tape: &Tape,
    ) -> (StatusCode, Value) {
        // A tape for another course has no honest claim: claim nothing.
        let (ticks, hash) = replay(&Track::new(course), tape, 1 << 20)
            .map_or((0, 0), |(_, s)| (s.ticks, s.final_hash));
        let body = json!({
            "token": player.token,
            "tape": encode_tape(tape),
            "ticks": ticks,
            "hash": format!("{hash:016x}"),
        });
        self.call("POST", "/api/runs", Some(body)).await
    }

    async fn board(&self, query: &str) -> Board {
        let (status, body) = self
            .call("GET", &format!("/api/boards/{query}"), None)
            .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        serde_json::from_value(body).unwrap()
    }
}

fn golden(name: &str) -> (Course, Tape) {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let path = format!("{root}/crates/cc-sim/tests/golden/{name}.golden.ron");
    let golden: Golden =
        ron::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let course = cc_share::builtin::builtin_course(name).unwrap().clone();
    (course, golden.tape)
}

/// The same run, started `delay` ticks later: standing still at the spawn changes
/// nothing on a course without cannons, so it finishes `delay` ticks later.
fn delayed(tape: &Tape, delay: u32) -> Tape {
    let mut changes = vec![(0, Input::NONE)];
    changes.extend(tape.changes.iter().map(|&(t, input)| (t + delay, input)));
    Tape {
        course: tape.course,
        changes,
    }
}

/// `course` with another seed: another fingerprint, the same run (no cannons).
fn reseeded(course: &Course, seed: u64) -> Course {
    Course {
        seed,
        ..course.clone()
    }
}

fn refusal(body: &Value) -> String {
    Refusal::deserialize(body).unwrap().error
}

#[tokio::test]
// ANCHOR: ranked_test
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
// ANCHOR_END: ranked_test

#[tokio::test]
// ANCHOR: refused_test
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
// ANCHOR_END: refused_test

#[tokio::test]
// ANCHOR: limits_test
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
// ANCHOR_END: limits_test

#[tokio::test]
// ANCHOR: course_test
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
// ANCHOR_END: course_test

#[tokio::test]
// ANCHOR: expiry_test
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
// ANCHOR_END: expiry_test

#[tokio::test]
async fn a_run_on_a_course_swept_during_its_replay_is_refused() {
    let server = Server::new(Policy::default());
    let (training, run) = golden("training");
    let author = server.new_player(2).await;
    let course = reseeded(&training, 7);
    let proof = Tape {
        course: course.fingerprint(),
        ..run
    };
    let body = json!({ "token": author.token, "course": encode_course(&course),
                       "proof": encode_tape(&proof) });
    let (status, body) = server.call("POST", "/api/courses", Some(body)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let runner = server.new_player(3).await;

    // A month on, nobody has played the unlisted course: the next sweep removes it.
    // A run on it is replayed, the sweep runs before it is recorded, then the
    // record must find the course gone and write nothing.
    server.advance(31 * DAY);
    let (_, summary) = replay(&Track::new(&course), &proof, 1 << 20).unwrap();
    let submission = RunSubmission {
        token: runner.token.clone(),
        tape: encode_tape(&proof),
        ticks: summary.ticks,
        hash: format!("{:016x}", summary.final_hash),
    };
    let replayed = server.service.replay_run(&submission).unwrap();
    assert_eq!(server.sweep().await.courses, 1);
    let refused = server.service.record_run(replayed).unwrap_err();
    let id = format!("{:016x}", course.fingerprint());
    assert!(
        matches!(&refused, Refused::UnknownCourse(gone) if *gone == id),
        "{refused}"
    );
    assert_eq!(
        server.service.audit().unwrap().runs,
        0,
        "no run without a course"
    );
    let (_, quota) = server
        .call("GET", &format!("/api/quota/{}", runner.name), None)
        .await;
    let quota: Quota = serde_json::from_value(quota).unwrap();
    assert_eq!(
        quota.runs.left, quota.runs.of,
        "a refused run is not counted"
    );
}

#[tokio::test]
// ANCHOR: audit_test
async fn the_audit_replays_everything_stored() {
    let (course, tape) = golden("training");
    let db = Db::in_memory().unwrap();
    assert!(db.add_player("brave-otter-12", "hash", T0).unwrap());
    let encoded = encode_tape(&tape);
    // A run whose stored result no longer matches what the referee computes.
    let id = format!("{:016x}", course.fingerprint());
    let run = NewRun {
        course: &id,
        player: 1,
        week: week(T0),
        ticks: 1406,
        hash: "0000000000000000",
        tape: &encoded,
    };
    db.record_run(&run, T0).unwrap();
    let service = Service::new(db, Policy::default(), Arc::new(|| T0));
    let audit = service.audit().unwrap();
    assert_eq!((audit.runs, audit.courses), (1, 0));
    assert_eq!(audit.failures.len(), 1);
    assert!(
        audit.failures[0].starts_with("run 1 (brave-otter-12 on "),
        "{audit:?}"
    );
}
// ANCHOR_END: audit_test

#[tokio::test]
// ANCHOR: unreadable_test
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
// ANCHOR_END: unreadable_test

#[tokio::test]
async fn unknown_api_routes_and_methods_are_refused_in_json() {
    // With a web directory, so that the browser build's files would answer any path
    // the API does not: this crate's own directory stands in for it.
    let options = Options {
        web: Some(env!("CARGO_MANIFEST_DIR").into()),
        rate: None,
    };
    let server = Server::with(Db::in_memory().unwrap(), Policy::default(), options);
    for path in ["/api", "/api/nope", "/api/courses/0123456789abcdef/runs"] {
        let (status, body) = server.call("GET", path, None).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{path}: {body}");
        assert_eq!(refusal(&body), format!("no such route: {path}"));
    }
    for (method, path, allowed) in [
        ("GET", "/api/runs", "POST"),
        ("DELETE", "/api/courses", "GET,HEAD,POST"),
    ] {
        let request = Request::builder()
            .method(method)
            .uri(path)
            .body(Body::empty())
            .unwrap();
        let response = server.app.clone().oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED, "{path}");
        let allow = response.headers()["allow"].to_str().unwrap().to_string();
        let mut allow: Vec<_> = allow.split(',').map(str::trim).collect();
        allow.sort_unstable();
        assert_eq!(allow.join(","), allowed, "{method} {path}");
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let body: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(refusal(&body), format!("{path} does not take {method}"));
    }
    // The routes still answer, and so do the files outside /api.
    assert_eq!(
        server.call("GET", "/api/health", None).await.0,
        StatusCode::OK
    );
    assert_eq!(
        server.call("GET", "/Cargo.toml", None).await.0,
        StatusCode::OK
    );
}

#[tokio::test]
async fn the_rate_limit_answers_in_json() {
    let options = Options {
        web: None,
        rate: Some(Rate {
            burst: 2,
            every: Duration::from_secs(3600),
        }),
    };
    let server = Server::with(Db::in_memory().unwrap(), Policy::default(), options);
    for _ in 0..2 {
        assert_eq!(
            server.call("GET", "/api/health", None).await.0,
            StatusCode::OK
        );
    }
    let (status, body) = server.call("GET", "/api/health", None).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    assert!(
        refusal(&body).starts_with("too many requests: try again in"),
        "{body}"
    );
    // Another address has its own bucket.
    assert_eq!(
        server.call_from(2, "GET", "/api/health", None).await.0,
        StatusCode::OK
    );
}

#[tokio::test]
async fn ipv6_addresses_are_limited_per_64() {
    let options = Options {
        web: None,
        rate: Some(Rate {
            burst: 4,
            every: Duration::from_secs(3600),
        }),
    };
    let server = Server::with(Db::in_memory().unwrap(), Policy::default(), options);
    let at = |text: &str| text.parse::<IpAddr>().unwrap();
    // Three new players a day from one /64, whichever of its addresses asks...
    for peer in ["2001:db8:1:2::1", "2001:db8:1:2::2", "2001:db8:1:2::3"] {
        let (status, body) =
            server.call_at(at(peer), "POST", "/api/players", None).await;
        assert_eq!(status, StatusCode::OK, "{peer}: {body}");
    }
    let (status, body) = server
        .call_at(at("2001:db8:1:2:ab:cd:ef:1"), "POST", "/api/players", None)
        .await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    assert!(
        refusal(&body).starts_with("new players from your address"),
        "{body}"
    );
    // ...and its fifth request is over the rate limit's burst of four.
    let (status, body) = server
        .call_at(at("2001:db8:1:2::9"), "GET", "/api/health", None)
        .await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    assert!(refusal(&body).starts_with("too many requests"), "{body}");
    // The next /64 is another network, with its own counts.
    let (status, body) = server
        .call_at(at("2001:db8:1:3::1"), "POST", "/api/players", None)
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
}
