//! The HTTP side: axum routes over [`Service`]. Handlers are thin: they take the
//! request apart, call the service on a blocking thread (a replay is CPU work, and
//! the database is synchronous), and turn its answer into JSON and a status.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use axum::extract::{
    ConnectInfo, DefaultBodyLimit, FromRequest, FromRequestParts, Path, Query, Request,
    State,
};
use axum::http::request::Parts;
use axum::http::{Method, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{any, get, post};
use axum::{Json, Router};
use cc_share::api::{CourseSubmission, Period, Refusal, RunSubmission};
use serde::Deserialize;
use tower_governor::governor::GovernorConfigBuilder;
use tower_governor::key_extractor::KeyExtractor;
use tower_governor::{GovernorError, GovernorLayer};
use tower_http::cors::{Any, CorsLayer};
use tower_http::services::ServeDir;

use crate::policy::Network;
use crate::{Refused, Service};

// ANCHOR: options
/// How the routes are served.
#[derive(Clone, Debug, Default)]
pub struct Options {
    /// Serve the browser build from this directory at `/`: the game and the API then
    /// share one origin.
    pub web: Option<PathBuf>,
    /// Requests per network address: a burst, then one more every `every`. `None`
    /// turns the limiter off (tests that do not set an address).
    pub rate: Option<Rate>,
}

#[derive(Clone, Copy, Debug)]
pub struct Rate {
    pub burst: u32,
    pub every: Duration,
}

impl Rate {
    /// Twenty requests at once, then four a second: a game sends a few per run.
    pub const DEFAULT: Rate = Rate {
        burst: 20,
        every: Duration::from_millis(250),
    };
}
// ANCHOR_END: options

// ANCHOR: status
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
// ANCHOR_END: status

// ANCHOR: readable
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
// ANCHOR_END: readable

// ANCHOR: router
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
// ANCHOR_END: router

// ANCHOR: no_route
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
// ANCHOR_END: no_route

// ANCHOR: rate_limit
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
// ANCHOR_END: rate_limit

// ANCHOR: handlers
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
// ANCHOR_END: handlers

async fn submit_course(
    State(service): State<Arc<Service>>,
    Readable(Json(sub)): Readable<Json<CourseSubmission>>,
) -> Response {
    let answer = blocking(move || service.submit_course(&sub)).await;
    log("course", &answer, |a| {
        format!("{}, proof {} ticks", a.id, a.proof_ticks)
    });
    answer.into_response()
}

async fn courses(State(service): State<Arc<Service>>) -> Response {
    blocking(move || service.courses()).await.into_response()
}

async fn course(
    State(service): State<Arc<Service>>,
    Readable(Path(id)): Readable<Path<String>>,
) -> Response {
    blocking(move || service.course(&id)).await.into_response()
}

#[derive(Deserialize)]
struct BoardQuery {
    #[serde(default)]
    period: Period,
    limit: Option<u32>,
}

async fn board(
    State(service): State<Arc<Service>>,
    Readable(Path(course)): Readable<Path<String>>,
    Readable(Query(query)): Readable<Query<BoardQuery>>,
) -> Response {
    let limit = query.limit.unwrap_or(10);
    blocking(move || service.board(&course, query.period, limit))
        .await
        .into_response()
}

async fn quota(
    State(service): State<Arc<Service>>,
    Readable(Path(name)): Readable<Path<String>>,
) -> Response {
    blocking(move || service.quota(&name)).await.into_response()
}

/// One line per submission on standard error: what was accepted, what was refused.
fn log<T>(
    what: &str,
    answer: &Result<Json<T>, Refused>,
    describe: impl Fn(&T) -> String,
) {
    match answer {
        Ok(Json(value)) => eprintln!("{what} accepted: {}", describe(value)),
        Err(refused) => eprintln!("{what} refused ({}): {refused}", refused.status()),
    }
}
