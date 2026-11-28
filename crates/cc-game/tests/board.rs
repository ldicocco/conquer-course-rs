//! The leaderboard end to end (Step 9): a real `cc-server` on a free port, the golden
//! training run played through the live input path, published by the game's board
//! plugin, and read back. The game then races the board's best, after its own
//! referee has replayed it.

use std::net::SocketAddr;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use bevy::time::TimeUpdateStrategy;
use cc_game::board::{BoardPlugin, BoardRequest, Leaderboard, ServerSettings};
use cc_game::run::{Ghost, GhostOrigin, HeldInput, InputSource, Phase, Run, RunPlugin};
use cc_game::store::Store;
use cc_server::db::Db;
use cc_server::http::{Options, router};
use cc_server::policy::Policy;
use cc_server::{Service, system_clock};
use cc_sim::{Golden, TICK_HZ};

// ANCHOR: start_server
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
// ANCHOR_END: start_server

/// Update the app until `done` holds, for at most ten seconds of wall time: answers
/// come from another thread.
fn wait_for(app: &mut App, what: &str, done: impl Fn(&World) -> bool) {
    let start = Instant::now();
    while !done(app.world()) {
        assert!(start.elapsed() < Duration::from_secs(10), "no {what}");
        std::thread::sleep(Duration::from_millis(5));
        app.update();
    }
}

#[test]
// ANCHOR: publish_test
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
// ANCHOR_END: publish_test
