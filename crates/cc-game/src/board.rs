//! The leaderboard (Step 9): the game as a client of `cc-server`.
//!
//! The server ranks a run only after replaying it. The game, in turn, believes the
//! server only as far as it believes anything from outside: a board's best run is
//! replayed by the game's own referee before it may race as the ghost (CLAUDE.md,
//! rule 6). Requests go out through ehttp (ureq natively, `fetch` in a browser) and
//! answers come back on another thread or in a promise; a system takes them from an
//! inbox once per frame, so nothing here blocks a frame.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use cc_share::api::{
    Board, CourseAccepted, CourseInfo, CourseSubmission, NewPlayer, Period, Refusal,
    RunAccepted, RunSubmission, course_id, hash_text, parse_hex64,
};
use cc_sim::{Course, Outcome, Tape, Track, seconds};
use leafwing_input_manager::prelude::ActionState;
use serde::de::DeserializeOwned;

use crate::flow::{Menu, faster, publish};
use crate::hud::{label, panel};
use crate::keyboard::{Action, ReadKeys};
use crate::run::{ActiveCourse, Ghost, GhostOrigin, GhostRun, InputSource, Phase, Run};
use crate::store::Store;

// ANCHOR: settings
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
// ANCHOR_END: settings

// ANCHOR: inbox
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
// ANCHOR_END: inbox

pub struct BoardPlugin(pub ServerSettings);

impl Plugin for BoardPlugin {
    fn build(&self, app: &mut App) {
        let settings = self.0.clone();
        let identity = settings.store.get(IDENTITY_KEY).and_then(|text| {
            let (name, token) = text.split_once(' ')?;
            Some(Identity {
                name: name.to_string(),
                token: token.to_string(),
            })
        });
        app.insert_resource(settings)
            .insert_resource(Leaderboard {
                identity,
                ..default()
            })
            .init_resource::<Inbox>()
            .add_message::<BoardRequest>()
            .add_systems(PreUpdate, board_keys.after(ReadKeys))
            .add_systems(
                Update,
                (
                    ask_for_board.run_if(resource_changed::<ActiveCourse>),
                    send_requests,
                    receive,
                )
                    .chain(),
            )
            .add_systems(Startup, spawn_board)
            .add_systems(OnEnter(Phase::Menu), ask_for_community)
            .add_systems(Update, draw_board);
    }
}

/// Everything the board's systems touch on the server's side.
#[derive(SystemParam)]
struct Client<'w> {
    settings: Res<'w, ServerSettings>,
    board: ResMut<'w, Leaderboard>,
    inbox: Res<'w, Inbox>,
}

impl Client<'_> {
    fn url(&self, path: &str) -> Option<String> {
        let base = self.settings.url.as_deref()?;
        Some(format!("{}{path}", base.trim_end_matches('/')))
    }

    // ANCHOR: ask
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
    // ANCHOR_END: ask

    // ANCHOR: submit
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
    // ANCHOR_END: submit
}

fn ask_for_board(active: Res<ActiveCourse>, mut client: Client) {
    client.ask(&active);
}

// ANCHOR: community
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
// ANCHOR_END: community

/// P on the results screen publishes the run; B switches the board between all
/// time and this week.
fn board_keys(
    actions: Query<&ActionState<Action>>,
    phase: Res<State<Phase>>,
    mut requests: MessageWriter<BoardRequest>,
    active: Res<ActiveCourse>,
    mut client: Client,
) {
    let Ok(actions) = actions.single() else {
        return;
    };
    if client.settings.url.is_none() {
        return;
    }
    match phase.get() {
        Phase::Ended if actions.just_pressed(&Action::Publish) => {
            requests.write(BoardRequest::Publish);
        }
        Phase::Ended | Phase::Menu if actions.just_pressed(&Action::BoardPeriod) => {
            client.board.period = match client.board.period {
                Period::All => Period::Week,
                Period::Week => Period::All,
            };
            client.ask(&active);
        }
        _ => {}
    }
}

// ANCHOR: send_requests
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
// ANCHOR_END: send_requests

// ANCHOR: receive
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
// ANCHOR_END: receive

fn ranked(accepted: &RunAccepted) -> String {
    let run = format!("{:.2} s", seconds(accepted.ticks));
    if accepted.improved {
        format!(
            "Ranked: {run}, place {} ({})",
            accepted.rank, accepted.runs_left
        )
    } else {
        format!(
            "{run} counted; your best stays {:.2} s, place {} ({})",
            seconds(accepted.best),
            accepted.rank,
            accepted.runs_left
        )
    }
}

#[derive(Component)]
struct BoardText;

fn spawn_board(mut commands: Commands) {
    commands.spawn((
        BoardText,
        Text::new(""),
        label(16.0),
        panel(),
        Node {
            position_type: PositionType::Absolute,
            right: px(12),
            top: px(12),
            padding: UiRect::axes(px(12), px(8)),
            ..default()
        },
        Visibility::Hidden,
    ));
}

// ANCHOR: draw_board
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
// ANCHOR_END: draw_board

#[cfg(test)]
mod tests {
    use super::*;
    use cc_share::api::Row;

    fn training() -> (Track, Tape) {
        let course = crate::builtin_course("training").unwrap();
        let text = include_str!("../../cc-sim/tests/golden/training.golden.ron");
        let golden: cc_sim::Golden = ron::from_str(text).unwrap();
        (Track::new(course), golden.tape)
    }

    fn board(tape: &str) -> Board {
        Board {
            course: String::new(),
            period: Period::All,
            rows: vec![Row {
                rank: 1,
                name: "brave-otter-12".into(),
                ticks: 1,
                tape: tape.into(),
            }],
        }
    }

    #[test]
    // ANCHOR: board_ghost_test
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
    // ANCHOR_END: board_ghost_test

    #[test]
    fn the_community_list_keeps_only_courses_that_check_out() {
        let course = crate::builtin_course("gaps").unwrap();
        let info = |id: String, data: String| CourseInfo {
            id,
            course: data,
            author: None,
            listed: true,
            keeper: false,
            players: 2,
            best_ticks: None,
            expires_in_days: Some(14),
        };
        let good = info(
            course_id(course.fingerprint()),
            cc_share::encode_course(course),
        );
        let wrong_id = info(course_id(7), cc_share::encode_course(course));
        let garbage = info(course_id(course.fingerprint()), "eJwLy".into());
        let kept = community_courses(&[wrong_id, garbage, good]);
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].fingerprint(), course.fingerprint());
    }
}
