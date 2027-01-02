// SPDX-License-Identifier: AGPL-3.0-only

//! The HTTP API (contracts/http/directory.yaml).
//!
//! Callers are the modules of servers, never apps. Caller addresses are used
//! for rate limiting in memory only (see [`crate::ratelimit`]), and the handlers do not
//! see them; nothing here logs a request.

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::body::Bytes;
use axum::extract::{ConnectInfo, DefaultBodyLimit, Extension, FromRequest, Request, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde_json::{Map, Value, json};

use crate::admin::{self, AdminKeys};
use crate::card;
use crate::clock::{Clock, HOUR_MS};
use crate::config::{Config, LimitsConfig, ServerConfig};
use crate::error::ApiError;
use crate::ids;
use crate::ratelimit::{Caller, Callers, Places, RateLimiter};
use crate::reports::{self, Announced, Announcement, Inbox};
use crate::store::{Store, SubmitResult};
use crate::text;
use crate::worker::Worker;

/// Request bodies are a few hundred bytes.
const MAX_BODY_BYTES: usize = 16 * 1024;
/// Longest search string, in characters.
const MAX_QUERY_CHARS: usize = 100;
const MINUTE_MS: i64 = 60 * 1000;
/// `/health` has no limit, so that a container's own check never meets one; its question
/// to the database is asked again only after this, however many ask.
const HEALTH_FRESH: Duration = Duration::from_secs(1);

/// Refusal reasons of `POST /v1/submit` that come from the directory's own
/// lists rather than from the pull.
pub const REASON_SERVER_REJECTED: &str = "server_rejected";
pub const REASON_REMOVED: &str = "removed";

#[derive(Clone)]
pub struct AppState {
    pub store: Store,
    pub worker: Worker,
    pub inbox: Inbox,
    pub clock: Arc<dyn Clock>,
    /// The `[admin]` configuration; None refuses every admin request.
    pub admin: Option<Arc<AdminKeys>>,
    server: Arc<ServerConfig>,
    limits: Arc<LimitsConfig>,
    pending_retry_ms: i64,
    callers: Arc<Callers>,
    requests: Arc<RateLimiter>,
    submissions_by_caller: Arc<RateLimiter>,
    submissions_by_server: Arc<RateLimiter>,
    /// The submissions that are pulled right away.
    pulls: Arc<Places>,
    /// When the database was last asked for `/health`, and whether it answered.
    health: Arc<tokio::sync::Mutex<Option<(Instant, bool)>>>,
}

/// The caller of a request as the limits know it, added by [`limit_callers`]; None for
/// one without limits of its own.
#[derive(Debug, Clone, Copy)]
struct CalledBy(Option<Caller>);

impl AppState {
    pub fn new(
        config: &Config,
        store: Store,
        worker: Worker,
        inbox: Inbox,
        clock: Arc<dyn Clock>,
    ) -> Self {
        let limits = &config.limits;
        let limiter = |amount: u32, period_ms: i64| {
            Arc::new(RateLimiter::new(
                amount.into(),
                period_ms,
                Arc::clone(&clock),
            ))
        };
        let requests = limiter(limits.requests_per_caller_per_minute, MINUTE_MS);
        let submissions_by_caller = limiter(limits.submit_per_caller_per_hour, HOUR_MS);
        let submissions_by_server = limiter(limits.submit_per_server_per_hour, HOUR_MS);
        let pulls = Places::new(limits.immediate_pulls, limits.immediate_pulls_per_caller);
        // Config::validate checked the keys.
        let admin = config
            .admin
            .as_ref()
            .and_then(|c| AdminKeys::new(c).ok())
            .map(Arc::new);
        AppState {
            store,
            worker,
            inbox,
            clock,
            admin,
            server: Arc::new(config.server.clone()),
            limits: Arc::new(config.limits.clone()),
            pending_retry_ms: config.recheck.pending_retry_ms,
            callers: Arc::new(Callers::default()),
            requests,
            submissions_by_caller,
            submissions_by_server,
            pulls,
            health: Arc::default(),
        }
    }
}

pub fn router(state: AppState) -> Router {
    let admin = Router::new()
        .route("/admin/v1/session", get(admin::session))
        .route("/admin/v1/listings", get(admin::listings))
        .route(
            "/admin/v1/listings/{server_name}/{space_id}",
            get(admin::listing).patch(admin::update_listing),
        )
        .route(
            "/admin/v1/rejected_servers",
            get(admin::rejected_servers).put(admin::set_rejected_servers),
        )
        .route("/admin/v1/reports", get(admin::reports))
        .route(
            "/admin/v1/reports/{id}",
            get(admin::report).put(admin::resolve_report),
        )
        .route("/admin/v1/review_queue", get(admin::review_queue))
        .route("/admin/v1/waiting", get(admin::waiting))
        .route(
            "/admin/v1/keywords",
            get(admin::keywords).put(admin::set_keywords),
        )
        .route(
            "/admin/v1/categories",
            get(admin::categories).put(admin::set_categories),
        )
        .route("/admin/v1/actions", get(admin::actions))
        .layer(middleware::from_fn_with_state(
            state.clone(),
            admin::authenticate,
        ))
        .layer(DefaultBodyLimit::max(admin::MAX_BODY_BYTES));
    Router::new()
        .route("/v1/categories", get(categories))
        .route("/v1/search", post(search))
        .route("/v1/submit", post(submit))
        .route("/v1/reports", post(report))
        .merge(admin)
        .layer(middleware::from_fn_with_state(state.clone(), limit_callers))
        .route("/health", get(health))
        .fallback(unrecognized)
        .method_not_allowed_fallback(method_not_allowed)
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
        .layer(middleware::from_fn_with_state(state.clone(), admin::cors))
        .with_state(state)
}

async fn unrecognized() -> ApiError {
    ApiError::unrecognized()
}

async fn method_not_allowed() -> ApiError {
    ApiError::method_not_allowed()
}

/// The caller's address: the peer, or with `hops` trusted reverse proxies in
/// front, the entry that the outermost proxy appended to X-Forwarded-For.
fn caller_ip(request: &Request, hops: usize) -> Option<IpAddr> {
    let peer = request
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|c| c.0.ip());
    if hops == 0 {
        return peer;
    }
    let forwarded: Vec<&str> = request
        .headers()
        .get_all("x-forwarded-for")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(','))
        .map(str::trim)
        .collect();
    match forwarded
        .len()
        .checked_sub(hops)
        .and_then(|i| forwarded.get(i))
    {
        Some(entry) => entry.parse().ok().or(peer),
        None => peer,
    }
}

async fn limit_callers(
    State(state): State<AppState>,
    mut request: Request,
    next: Next,
) -> Response {
    let caller = caller_ip(&request, state.server.trusted_proxy_hops)
        .filter(|ip| !state.limits.unlimited_callers.contains(ip))
        .map(|ip| state.callers.of(ip));
    if let Some(caller) = caller
        && let Err(retry_after_ms) = state.requests.check(caller)
    {
        return ApiError::limit_exceeded(retry_after_ms).into_response();
    }
    request.extensions_mut().insert(CalledBy(caller));
    next.run(request).await
}

async fn health(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let mut last = state.health.lock().await;
    let healthy = match *last {
        Some((asked, healthy)) if asked.elapsed() < HEALTH_FRESH => healthy,
        _ => {
            let answer = sqlx::query("SELECT 1").execute(state.store.pool()).await;
            if let Err(e) = &answer {
                tracing::warn!(error = %e, "the health check does not reach the database");
            }
            *last = Some((Instant::now(), answer.is_ok()));
            answer.is_ok()
        }
    };
    if healthy {
        Ok(Json(json!({"v": 1})))
    } else {
        Err(ApiError::unavailable())
    }
}

async fn categories(State(state): State<AppState>) -> Result<Response, ApiError> {
    let (version, list) = state.store.categories().await?;
    let mut response =
        Json(json!({"v": 1, "version": version, "categories": list})).into_response();
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("public, max-age=300"),
    );
    Ok(response)
}

pub(crate) fn encode_cursor(offset: i64) -> String {
    URL_SAFE_NO_PAD.encode(format!("o{offset}"))
}

pub(crate) fn decode_cursor(cursor: &str) -> Option<i64> {
    let bytes = URL_SAFE_NO_PAD.decode(cursor).ok()?;
    let text = std::str::from_utf8(&bytes).ok()?;
    let offset: i64 = text.strip_prefix('o')?.parse().ok()?;
    (offset >= 0).then_some(offset)
}

/// The search text and filters come in the body, so that they never appear in
/// a URL, which proxies and servers log.
async fn search(
    State(state): State<AppState>,
    JsonObject(body): JsonObject,
) -> Result<Json<Value>, ApiError> {
    check_v(&body)?;
    let mut required = Vec::new();
    if let Some(q) = filter_field(&body, "q")? {
        if q.chars().count() > MAX_QUERY_CHARS {
            return Err(ApiError::invalid_param("q is too long"));
        }
        required = text::query_tokens(q);
    }
    let name_tokens = required.clone();
    if let Some(category) = filter_field(&body, "category")? {
        if !card::is_category_key(category) {
            return Err(ApiError::invalid_param("category is not a category key"));
        }
        required.push(text::category_token(category));
    }
    if let Some(tag) = filter_field(&body, "tag")? {
        if tag.trim().chars().count() > card::MAX_TAG_CHARS || !text::is_storable(tag) {
            return Err(ApiError::invalid_param("tag is too long or holds U+0000"));
        }
        required.push(text::tag_token(tag));
    }
    if let Some(lang) = filter_field(&body, "lang")? {
        if !card::is_lang(lang) {
            return Err(ApiError::invalid_param("lang is not a language tag"));
        }
        required.push(text::lang_query_token(lang));
    }
    let offset = match filter_field(&body, "cursor")? {
        Some(c) => {
            decode_cursor(c).ok_or_else(|| ApiError::invalid_param("cursor is not valid"))?
        }
        None => 0,
    };
    let page = state.limits.page_size;
    if offset > state.limits.max_offset {
        return Ok(Json(json!({"v": 1, "items": []})));
    }
    let mut items = state
        .store
        .search(&required, &name_tokens, page + 1, offset)
        .await?;
    let more = items.len() as i64 > page;
    items.truncate(usize::try_from(page).unwrap_or(0));
    let mut body = json!({"v": 1, "items": items});
    let next = offset + page;
    if more && next <= state.limits.max_offset {
        body["next_cursor"] = Value::String(encode_cursor(next));
    }
    Ok(Json(body))
}

/// A JSON object body that arrived in time, with the Matrix error codes for what is wrong
/// with it.
pub struct JsonObject(pub Map<String, Value>);

impl FromRequest<AppState> for JsonObject {
    type Rejection = ApiError;

    async fn from_request(request: Request, state: &AppState) -> Result<Self, ApiError> {
        let limit = Duration::from_millis(state.server.body_timeout_ms);
        let read = Bytes::from_request(request, state);
        let body = match tokio::time::timeout(limit, read).await {
            Ok(Ok(body)) => body,
            Ok(Err(e)) if e.status() == StatusCode::PAYLOAD_TOO_LARGE => {
                return Err(ApiError::too_large());
            }
            Ok(Err(_)) | Err(_) => return Err(ApiError::bad_json("unreadable body")),
        };
        match serde_json::from_slice::<Value>(&body) {
            Ok(Value::Object(map)) => Ok(JsonObject(map)),
            Ok(_) => Err(ApiError::bad_json("the body must be a JSON object")),
            Err(_) => Err(ApiError::not_json()),
        }
    }
}

pub(crate) fn check_v(body: &Map<String, Value>) -> Result<(), ApiError> {
    match body.get("v") {
        None => Err(ApiError::missing_param("v is missing")),
        Some(v) if v.as_i64().is_some_and(|v| v >= 1) => Ok(()),
        Some(_) => Err(ApiError::invalid_param(
            "v must be an integer of at least 1",
        )),
    }
}

fn string_field<'a>(body: &'a Map<String, Value>, name: &str) -> Result<&'a str, ApiError> {
    match body.get(name) {
        None => Err(ApiError::missing_param("a required field is missing")),
        Some(Value::String(s)) => Ok(s),
        Some(_) => Err(ApiError::invalid_param("a field has the wrong type")),
    }
}

/// An optional string field of a search; blank text counts as absent.
fn filter_field<'a>(body: &'a Map<String, Value>, name: &str) -> Result<Option<&'a str>, ApiError> {
    match body.get(name) {
        None => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.as_str()).filter(|s| !s.trim().is_empty())),
        Some(_) => Err(ApiError::invalid_param("a field has the wrong type")),
    }
}

async fn submit(
    State(state): State<AppState>,
    Extension(CalledBy(caller)): Extension<CalledBy>,
    JsonObject(body): JsonObject,
) -> Result<Response, ApiError> {
    check_v(&body)?;
    let server_name = string_field(&body, "server_name")?;
    let space_id = string_field(&body, "space_id")?;
    if !ids::is_server_name(server_name) {
        return Err(ApiError::invalid_param("server_name is not a server name"));
    }
    if !ids::is_hashed_room_id(space_id) {
        return Err(ApiError::invalid_param(
            "space_id is not the ID of a room version 12 space",
        ));
    }
    let ask = match body.get("ask") {
        None => None,
        Some(Value::String(ask)) if ids::is_b64url_32(ask) => Some(ask.as_str()),
        Some(_) => {
            return Err(ApiError::invalid_param(
                "ask is not 32 bytes of unpadded base64url",
            ));
        }
    };
    // The caller's own share first: what is over it must not count for the server.
    if let Some(caller) = caller {
        state
            .submissions_by_caller
            .check(caller)
            .map_err(ApiError::limit_exceeded)?;
    }
    state
        .submissions_by_server
        .check_name(server_name)
        .map_err(ApiError::limit_exceeded)?;
    // What the caller hears while the pull is still to come.
    let later = || (StatusCode::ACCEPTED, Json(json!({"v": 1}))).into_response();
    // With a free place it is pulled right away, so that the caller hears what came of
    // it; a slow pull finishes in the background. Without one the worker does it.
    let place = state.pulls.take(caller);
    let lease_ms = place.as_ref().map(|_| state.worker.lease_ms());
    let now = state.clock.now_ms();
    let pending = state.limits.pending_per_server;
    let claimed = match state
        .store
        .submit(server_name, space_id, now, pending, lease_ms)
        .await?
    {
        SubmitResult::Claimed(claimed) => claimed,
        SubmitResult::Queued => return Ok(later()),
        SubmitResult::Removed => {
            // It takes a pull to know who asks, so without a free place nobody hears more.
            let ask = ask.filter(|_| place.is_some());
            return Err(removed(&state, server_name, space_id, ask).await?);
        }
        SubmitResult::ServerRejected => return Err(ApiError::rejected(REASON_SERVER_REJECTED)),
        SubmitResult::TooManyPending => {
            return Err(ApiError::limit_exceeded(
                u64::try_from(state.pending_retry_ms).unwrap_or(0),
            ));
        }
    };
    let worker = state.worker.clone();
    let pull = tokio::spawn(async move {
        let _place = place;
        worker.process(claimed).await
    });
    let wait = Duration::from_millis(state.server.submit_wait_ms);
    match tokio::time::timeout(wait, pull).await {
        Ok(Ok(Ok(processed))) => match processed.answer() {
            Ok(None) => {}
            Ok(Some(result)) => {
                let body = Json(json!({"v": 1, "result": result}));
                return Ok((StatusCode::ACCEPTED, body).into_response());
            }
            Err(reason) => return Err(ApiError::rejected(reason)),
        },
        Ok(Ok(Err(e))) => tracing::warn!(error = %e, "pulling a submission failed"),
        _ => {}
    }
    Ok(later())
}

/// The refusal of a community that an operator removed. What its owner is told goes to
/// its own server alone; everybody else hears only that it is removed.
async fn removed(
    state: &AppState,
    server_name: &str,
    space_id: &str,
    ask: Option<&str>,
) -> Result<ApiError, ApiError> {
    let refusal = ApiError::rejected(REASON_REMOVED);
    let Some(ask) = ask else {
        return Ok(refusal);
    };
    let wait = Duration::from_millis(state.server.submit_wait_ms);
    let is_own = state.worker.is_own(server_name, space_id, ask);
    if !tokio::time::timeout(wait, is_own).await.unwrap_or(false) {
        return Ok(refusal);
    }
    let now = state.clock.now_ms();
    let Some(removal) = state.store.hear_removal(server_name, space_id, now).await? else {
        return Ok(refusal);
    };
    let mut body = json!(removal.told);
    body["removed_ts"] = json!(removal.removed_ts);
    Ok(refusal.with_param("removal", body))
}

/// A server announces a report of a community. The answer comes before the
/// pickup; the token stays in memory until then. Error messages never repeat
/// the request.
async fn report(
    State(state): State<AppState>,
    Extension(CalledBy(caller)): Extension<CalledBy>,
    JsonObject(body): JsonObject,
) -> Result<Response, ApiError> {
    check_v(&body)?;
    let from_server = string_field(&body, "from_server")?;
    let report_id = string_field(&body, "report_id")?;
    let pickup_token = string_field(&body, "pickup_token")?;
    if !ids::is_server_name(from_server) {
        return Err(ApiError::invalid_param("from_server is not a server name"));
    }
    if !reports::is_report_id(report_id) {
        return Err(ApiError::invalid_param("report_id is not a report ID"));
    }
    if !reports::is_pickup_token(pickup_token) {
        return Err(ApiError::invalid_param(
            "pickup_token is not a pickup token",
        ));
    }
    let announcement = Announcement {
        from_server: from_server.to_owned(),
        report_id: report_id.to_owned(),
        pickup_token: pickup_token.to_owned(),
    };
    let known = match state.inbox.announce(announcement, caller).await? {
        Announced::Known => true,
        Announced::Queued => false,
        Announced::ServerRejected => return Err(ApiError::rejected(REASON_SERVER_REJECTED)),
        Announced::Later(retry_after_ms) => return Err(ApiError::limit_exceeded(retry_after_ms)),
    };
    Ok((StatusCode::ACCEPTED, Json(json!({"v": 1, "known": known}))).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cursors_round_trip() {
        assert_eq!(decode_cursor(&encode_cursor(40)), Some(40));
        assert_eq!(decode_cursor("not a cursor"), None);
        assert_eq!(decode_cursor(&URL_SAFE_NO_PAD.encode("o-1")), None);
    }

    #[test]
    fn caller_behind_proxies() {
        let request = |xff: &str| {
            let mut r = Request::new(axum::body::Body::empty());
            r.extensions_mut()
                .insert(ConnectInfo(SocketAddr::from(([10, 0, 0, 1], 4000))));
            if !xff.is_empty() {
                r.headers_mut().insert(
                    "x-forwarded-for",
                    HeaderValue::from_str(xff).expect("header"),
                );
            }
            r
        };
        let peer: IpAddr = "10.0.0.1".parse().expect("ip");
        assert_eq!(caller_ip(&request("198.51.100.9"), 0), Some(peer));
        assert_eq!(
            caller_ip(&request("1.1.1.1, 198.51.100.9"), 1),
            "198.51.100.9".parse().ok()
        );
        assert_eq!(
            caller_ip(&request("1.1.1.1, 198.51.100.9, 10.0.0.2"), 2),
            "198.51.100.9".parse().ok()
        );
        assert_eq!(caller_ip(&request(""), 1), Some(peer));
    }
}
