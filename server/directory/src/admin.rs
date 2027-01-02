// SPDX-License-Identifier: AGPL-3.0-only

//! The admin API (`/admin/v1` of contracts/http/directory.yaml), for the
//! official server's governance backend only.
//!
//! Every request carries a `DirectoryAssertion` as its bearer token, signed by
//! the official server for one backend session and valid for at most ten
//! minutes. [`check_assertion`] holds it against the issuer, audience and keys
//! of the `[admin]` configuration; anything else is 401
//! `USIR_DIRECTORY_ASSERTION_INVALID`, and without that section every request
//! is. The assertion names no account: what operators do goes into
//! `admin_actions` with its opaque session ID, in the transaction of the change.
//!
//! The backend runs in a browser on the official server's origin, so the admin
//! API answers CORS requests from the configured origins, with the
//! Authorization and Content-Type headers and without cookies.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use axum::Json;
use axum::extract::rejection::{PathRejection, QueryRejection};
use axum::extract::{Extension, Path, Query, Request, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use ed25519_dalek::VerifyingKey;
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
use serde_json::{Map, Value, json};

use crate::api::{AppState, JsonObject, check_v, decode_cursor, encode_cursor};
use crate::canonical;
use crate::card;
use crate::config::AdminConfig;
use crate::error::ApiError;
use crate::error_codes;
use crate::ids;
use crate::reports::is_word;
use crate::signing::{self, SignatureError};
use crate::store::{Entry, Operator, ReportRow, Status, Told, Waiting, list_revision};
use crate::text;

/// `ctx` of directory assertions (contracts/formats/signing.md).
pub const ASSERTION_CTX: &str = "usir:directory-assertion:v1";
/// An assertion may be issued this far in the future (clock skew).
pub const MAX_FUTURE_MS: i64 = 60 * 1000;
/// An assertion lives at most this long.
pub const MAX_LIFETIME_MS: i64 = 10 * 60 * 1000;
/// Bearer tokens are at most this long (`createDirectoryAssertion`).
const MAX_TOKEN_CHARS: usize = 2048;
/// The fields of an assertion, all required, no others.
const FIELDS: [&str; 9] = [
    "v",
    "ctx",
    "issuer",
    "audience",
    "session_id",
    "key_id",
    "issued_ts",
    "expires_ts",
    "sig",
];
/// Entries and reports per page.
const PAGE_SIZE: i64 = 50;
/// A page of reports ends before their details get longer than this, unless the first
/// one alone does: each can have megabytes, and anyone can make a server that hands
/// such reports over.
const MAX_REPORTS_PAGE_BYTES: i64 = 2 * 1024 * 1024;
/// Pages beyond this offset are not served.
const MAX_OFFSET: i64 = 100_000;
/// Longest operator note, in characters.
const MAX_NOTE_CHARS: usize = 1000;
/// Most refused servers and most keywords.
const MAX_LIST_ITEMS: usize = 10_000;
/// Longest keyword, in characters (`StringList` items).
const MAX_ITEM_CHARS: usize = 255;
/// Longest text to find a community by, in characters: a space ID has at most 255.
const MAX_FIND_CHARS: usize = 255;
/// Longest target of an action, in characters: a server name and a space ID.
const MAX_TARGET_CHARS: usize = 600;
/// Most interest categories.
const MAX_CATEGORIES: usize = 200;
/// Longest display name of a category, in characters.
const MAX_CATEGORY_NAME_CHARS: usize = 64;
/// Admin request bodies: the keyword and server lists can be long.
pub const MAX_BODY_BYTES: usize = 1024 * 1024;
/// How long browsers may cache a preflight answer, in seconds.
const PREFLIGHT_MAX_AGE: &str = "600";
/// The paths of the admin API.
const ADMIN_PREFIX: &str = "/admin/v1/";

/// The `[admin]` configuration with its keys decoded.
#[derive(Debug, Clone)]
pub struct AdminKeys {
    issuer: String,
    audience: String,
    origins: Vec<String>,
    keys: BTreeMap<String, VerifyingKey>,
}

impl AdminKeys {
    pub fn new(config: &AdminConfig) -> Result<AdminKeys, SignatureError> {
        let mut keys = BTreeMap::new();
        for (key_id, key) in &config.keys {
            keys.insert(key_id.clone(), signing::decode_public_key(key)?);
        }
        Ok(AdminKeys {
            issuer: config.issuer.clone(),
            audience: config.audience.clone(),
            origins: config.origins.clone(),
            keys,
        })
    }

    fn allows_origin(&self, origin: &str) -> bool {
        self.origins.iter().any(|o| o == origin)
    }
}

/// A valid assertion: who acts, as far as the directory knows.
#[derive(Debug, Clone, PartialEq)]
pub struct Assertion {
    /// The backend session, opaque.
    pub session_id: String,
    pub key_id: String,
    pub issued_ts: i64,
    pub expires_ts: i64,
    /// The assertion as the directory read it, `sig` included.
    pub object: Value,
}

fn is_session_id(text: &str) -> bool {
    text.len() == 22
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn timestamp(value: &Value) -> Option<i64> {
    value
        .as_i64()
        .filter(|ts| (0..=canonical::MAX_SAFE_INTEGER).contains(ts))
}

/// Checks a bearer token as contracts/http/directory.yaml describes. The error
/// is a fixed word for the log; the caller only ever gets 401.
pub fn check_assertion(
    token: &str,
    keys: &AdminKeys,
    now_ms: i64,
) -> Result<Assertion, &'static str> {
    if token.is_empty() || token.len() > MAX_TOKEN_CHARS {
        return Err("length");
    }
    let bytes = signing::b64url_decode(token).ok_or("not_base64url")?;
    let object = canonical::parse_strict(&bytes).map_err(|_| "not_json")?;
    let map = object.as_object().ok_or("not_an_object")?;
    if map.len() != FIELDS.len() || !FIELDS.iter().all(|f| map.contains_key(*f)) {
        return Err("fields");
    }
    if map["v"] != json!(1) {
        return Err("version");
    }
    if map["ctx"] != json!(ASSERTION_CTX) {
        return Err("ctx");
    }
    if map["issuer"].as_str() != Some(keys.issuer.as_str()) {
        return Err("issuer");
    }
    if map["audience"].as_str() != Some(keys.audience.as_str()) {
        return Err("audience");
    }
    let session_id = map["session_id"]
        .as_str()
        .filter(|s| is_session_id(s))
        .ok_or("session_id")?;
    let key_id = map["key_id"].as_str().ok_or("key_id")?;
    let key = keys.keys.get(key_id).ok_or("unknown_key")?;
    signing::verify(&object, ASSERTION_CTX, key).map_err(|_| "signature")?;
    let issued_ts = timestamp(&map["issued_ts"]).ok_or("issued_ts")?;
    let expires_ts = timestamp(&map["expires_ts"]).ok_or("expires_ts")?;
    if issued_ts > now_ms.saturating_add(MAX_FUTURE_MS) {
        return Err("issued_in_the_future");
    }
    if expires_ts <= now_ms {
        return Err("expired");
    }
    if expires_ts <= issued_ts || expires_ts - issued_ts > MAX_LIFETIME_MS {
        return Err("lifetime");
    }
    Ok(Assertion {
        session_id: session_id.to_owned(),
        key_id: key_id.to_owned(),
        issued_ts,
        expires_ts,
        object: object.clone(),
    })
}

fn assertion_invalid() -> ApiError {
    ApiError::usir(
        error_codes::USIR_DIRECTORY_ASSERTION_INVALID,
        "the assertion is missing, invalid or expired",
    )
}

fn bearer(headers: &HeaderMap) -> Option<&str> {
    let value = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    let (scheme, token) = value.split_once(' ')?;
    scheme.eq_ignore_ascii_case("bearer").then(|| token.trim())
}

/// Middleware of every admin route: a valid assertion or 401.
pub async fn authenticate(
    State(state): State<AppState>,
    mut request: Request,
    next: Next,
) -> Response {
    let Some(keys) = state.admin.as_deref() else {
        return assertion_invalid().into_response();
    };
    let checked = match bearer(request.headers()) {
        None => Err("no_bearer_token"),
        Some(token) => check_assertion(token, keys, state.clock.now_ms()),
    };
    match checked {
        Ok(assertion) => {
            request.extensions_mut().insert(Arc::new(assertion));
            next.run(request).await
        }
        Err(reason) => {
            tracing::info!(reason, "admin request refused");
            assertion_invalid().into_response()
        }
    }
}

/// Middleware around the whole API, for the admin paths only: answers
/// preflights and lets the configured origins read the answers. It never
/// allows credentials. It runs before routing, so that a preflight never meets
/// the answer to a method a route does not have.
pub async fn cors(State(state): State<AppState>, request: Request, next: Next) -> Response {
    if !request.uri().path().starts_with(ADMIN_PREFIX) {
        return next.run(request).await;
    }
    let allowed = request
        .headers()
        .get(header::ORIGIN)
        .and_then(|v| v.to_str().ok())
        .filter(|origin| {
            state
                .admin
                .as_deref()
                .is_some_and(|k| k.allows_origin(origin))
        })
        .and_then(|origin| HeaderValue::from_str(origin).ok());
    let preflight = request.method() == Method::OPTIONS;
    let mut response = if preflight {
        StatusCode::NO_CONTENT.into_response()
    } else {
        next.run(request).await
    };
    let headers = response.headers_mut();
    headers.append(header::VARY, HeaderValue::from_static("Origin"));
    if let Some(origin) = allowed {
        headers.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, origin);
        if preflight {
            headers.insert(
                header::ACCESS_CONTROL_ALLOW_METHODS,
                HeaderValue::from_static("GET, PUT, PATCH"),
            );
            headers.insert(
                header::ACCESS_CONTROL_ALLOW_HEADERS,
                HeaderValue::from_static("Authorization, Content-Type"),
            );
            headers.insert(
                header::ACCESS_CONTROL_MAX_AGE,
                HeaderValue::from_static(PREFLIGHT_MAX_AGE),
            );
        }
    }
    response
}

type Session = Extension<Arc<Assertion>>;

/// Who makes a change: the session goes into the directory's log with it.
fn operator<'a>(state: &AppState, session: &'a Assertion) -> Operator<'a> {
    Operator {
        session_id: &session.session_id,
        now: state.clock.now_ms(),
        read: None,
    }
}

/// The revision of what the operator read, where the request names it.
fn revision_in(body: &Map<String, Value>) -> Result<Option<&str>, ApiError> {
    match body.get("revision") {
        None => Ok(None),
        Some(Value::String(revision)) => Ok(Some(revision)),
        Some(_) => Err(ApiError::invalid_param("revision must be a string")),
    }
}

/// `ListingEntry` of the contract.
pub fn entry_json(entry: &Entry) -> Value {
    let mut out = Map::new();
    out.insert("server_name".into(), json!(entry.server_name));
    out.insert("space_id".into(), json!(entry.space_id));
    out.insert("status".into(), json!(entry.status.as_str()));
    if let Some(card) = &entry.card {
        out.insert("card".into(), json!(card));
    }
    let optional = [
        ("review_reason", &entry.review_reason),
        ("last_error", &entry.last_error),
        ("note", &entry.admin_note),
    ];
    for (key, value) in optional {
        if let Some(value) = value {
            out.insert(key.into(), json!(value));
        }
    }
    if let Some(told) = &entry.told {
        out.insert("told".into(), json!(told));
    }
    if let Some(ts) = entry.heard_ts {
        out.insert("heard_ts".into(), json!(ts));
    }
    let approved = entry.approved_hash.is_some() && entry.approved_hash == entry.content_hash;
    out.insert("approved".into(), json!(approved));
    out.insert("submitted_ts".into(), json!(entry.submitted_ts));
    out.insert("status_ts".into(), json!(entry.status_ts));
    if let Some(ts) = entry.last_ok_ts {
        out.insert("last_ok_ts".into(), json!(ts));
    }
    if let Some(ts) = entry.unreachable_since_ts {
        out.insert("unreachable_since_ts".into(), json!(ts));
    }
    out.insert("revision".into(), json!(entry.revision()));
    Value::Object(out)
}

/// `DirectoryReport` of the contract, with the community's entry as it is now.
#[derive(Serialize)]
pub struct DirectoryReport {
    id: String,
    from_server: String,
    report: Box<RawValue>,
    received_ts: i64,
    state: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    listing: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    note: Option<String>,
    revision: String,
}

/// A page of [`DirectoryReport`]s.
#[derive(Serialize)]
pub struct ReportPage {
    v: i32,
    items: Vec<DirectoryReport>,
    #[serde(skip_serializing_if = "Option::is_none")]
    next_cursor: Option<String>,
}

async fn with_listing(state: &AppState, row: ReportRow) -> Result<DirectoryReport, ApiError> {
    let entry = state.store.entry(&row.server_name, &row.space_id).await?;
    Ok(DirectoryReport {
        revision: row.revision(),
        id: row.id,
        from_server: row.from_server,
        report: row.report,
        received_ts: row.received_ts,
        state: row.state,
        listing: entry.as_ref().map(entry_json),
        note: row.note,
    })
}

#[derive(Debug, Deserialize)]
pub struct PageQuery {
    cursor: Option<String>,
    status: Option<String>,
    state: Option<String>,
    reason: Option<String>,
    find: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct ActionsQuery {
    cursor: Option<String>,
    session_id: Option<String>,
    target: Option<String>,
}

fn offset_of(query: &PageQuery) -> Result<i64, ApiError> {
    match &query.cursor {
        None => Ok(0),
        Some(c) => decode_cursor(c)
            .filter(|o| *o <= MAX_OFFSET)
            .ok_or_else(|| ApiError::invalid_param("cursor is not valid")),
    }
}

/// The cursor behind the `shown` rows from `offset` on, if there are more.
fn next_cursor(offset: i64, shown: usize, more: bool) -> Option<String> {
    let next = offset + i64::try_from(shown).unwrap_or(i64::MAX - offset);
    (more && next <= MAX_OFFSET).then(|| encode_cursor(next))
}

/// A page of `limit + 1` rows: the first `limit`, and the cursor if there are more.
fn page<T>(mut rows: Vec<T>, offset: i64) -> (Vec<T>, Option<String>) {
    let more = rows.len() as i64 > PAGE_SIZE;
    rows.truncate(usize::try_from(PAGE_SIZE).unwrap_or(0));
    let next = next_cursor(offset, rows.len(), more);
    (rows, next)
}

fn page_body(items: Vec<Value>, next: Option<String>) -> Json<Value> {
    let mut body = json!({"v": 1, "items": items});
    if let Some(next) = next {
        body["next_cursor"] = json!(next);
    }
    Json(body)
}

const ALL_STATUSES: [Status; 7] = [
    Status::Pending,
    Status::Listed,
    Status::Review,
    Status::Delisted,
    Status::Unreachable,
    Status::Removed,
    Status::RejectedServer,
];

fn statuses(text: Option<&str>) -> Result<Vec<Status>, ApiError> {
    let Some(text) = text.filter(|t| !t.is_empty()) else {
        return Ok(ALL_STATUSES.to_vec());
    };
    let mut out = Vec::new();
    for word in text.split(',') {
        let status = ALL_STATUSES
            .iter()
            .find(|s| s.as_str() == word)
            .ok_or_else(|| ApiError::invalid_param("status names an unknown status"))?;
        if !out.contains(status) {
            out.push(*status);
        }
    }
    Ok(out)
}

/// `GET /admin/v1/session`: the assertion as the directory read it.
pub async fn session(Extension(session): Session) -> Json<Value> {
    Json(json!({"v": 1, "assertion": session.object}))
}

/// `GET /admin/v1/listings`
pub async fn listings(
    State(state): State<AppState>,
    query: Result<Query<PageQuery>, QueryRejection>,
) -> Result<Json<Value>, ApiError> {
    let Query(query) = query?;
    let statuses = statuses(query.status.as_deref())?;
    let find = query.find.as_deref().filter(|f| !f.is_empty());
    if find.is_some_and(|f| f.chars().count() > MAX_FIND_CHARS || !text::is_storable(f)) {
        return Err(ApiError::invalid_param("find is too long or holds U+0000"));
    }
    let offset = offset_of(&query)?;
    let rows = state
        .store
        .list_entries(&statuses, find, PAGE_SIZE + 1, offset)
        .await?;
    let (rows, next) = page(rows, offset);
    Ok(page_body(rows.iter().map(entry_json).collect(), next))
}

/// `GET /admin/v1/review_queue`
pub async fn review_queue(
    State(state): State<AppState>,
    query: Result<Query<PageQuery>, QueryRejection>,
) -> Result<Json<Value>, ApiError> {
    let Query(query) = query?;
    let offset = offset_of(&query)?;
    let rows = state
        .store
        .list_entries(&[Status::Review], None, PAGE_SIZE + 1, offset)
        .await?;
    let (rows, next) = page(rows, offset);
    Ok(page_body(rows.iter().map(entry_json).collect(), next))
}

fn waiting_json(waiting: Waiting) -> Value {
    let mut out = json!({"count": waiting.count});
    if let Some(ts) = waiting.newest_ts {
        out["newest_ts"] = json!(ts);
    }
    out
}

/// `GET /admin/v1/waiting`: how much is in the two queues, without reading them.
pub async fn waiting(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let queues = state.store.waiting().await?;
    Ok(Json(json!({
        "v": 1,
        "review": waiting_json(queues.review),
        "reports": waiting_json(queues.reports),
        "reports_minors": waiting_json(queues.reports_minors),
    })))
}

fn note_of(body: &Map<String, Value>) -> Result<Option<&str>, ApiError> {
    match body.get("note") {
        None => Ok(None),
        Some(Value::String(note)) if note.chars().count() > MAX_NOTE_CHARS => {
            Err(ApiError::invalid_param("note is too long"))
        }
        Some(Value::String(note)) if !text::is_storable(note) => {
            Err(ApiError::invalid_param("note holds U+0000"))
        }
        Some(Value::String(note)) => Ok(Some(note)),
        Some(_) => Err(ApiError::invalid_param("note must be a string")),
    }
}

/// What the owner is told, or None where the request does not say it.
fn told_of(body: &Map<String, Value>) -> Result<Option<Told>, ApiError> {
    let told = match body.get("told") {
        None => return Ok(None),
        Some(Value::Object(told)) => told,
        Some(_) => return Err(ApiError::invalid_param("told must be an object")),
    };
    let reason = match told.get("reason") {
        None => None,
        Some(Value::String(reason)) if is_word(reason) => Some(reason.clone()),
        Some(_) => return Err(ApiError::invalid_param("told.reason is not a reason")),
    };
    let message = match told.get("message") {
        None => None,
        Some(Value::String(message)) if is_operator_message(message) => Some(message.clone()),
        Some(_) => {
            return Err(ApiError::invalid_param(
                "told.message is empty, too long or holds U+0000",
            ));
        }
    };
    Ok(Some(Told { reason, message }))
}

/// `OperatorMessage` of contracts/http/client-governance.yaml.
fn is_operator_message(text: &str) -> bool {
    !text.trim().is_empty() && text.chars().count() <= MAX_NOTE_CHARS && text::is_storable(text)
}

type ListingPath = Result<Path<(String, String)>, PathRejection>;

/// The server name and the space ID in the path; malformed ones are those of no community,
/// and so is a path that is not UTF-8.
fn listing_in(path: ListingPath) -> Result<(String, String), ApiError> {
    let Path((server_name, space_id)) = path.map_err(|_| no_such_community())?;
    if ids::is_server_name(&server_name) && ids::is_hashed_room_id(&space_id) {
        Ok((server_name, space_id))
    } else {
        Err(no_such_community())
    }
}

fn no_such_community() -> ApiError {
    ApiError::usir(
        error_codes::USIR_DIRECTORY_NOT_LISTED,
        "the directory knows no such community",
    )
}

/// `GET /admin/v1/listings/{server_name}/{space_id}`
pub async fn listing(
    State(state): State<AppState>,
    path: ListingPath,
) -> Result<Json<Value>, ApiError> {
    let (server_name, space_id) = listing_in(path)?;
    let entry = state
        .store
        .entry(&server_name, &space_id)
        .await?
        .ok_or_else(no_such_community)?;
    Ok(Json(entry_json(&entry)))
}

/// `PATCH /admin/v1/listings/{server_name}/{space_id}`
pub async fn update_listing(
    State(state): State<AppState>,
    Extension(session): Session,
    path: ListingPath,
    JsonObject(body): JsonObject,
) -> Result<Json<Value>, ApiError> {
    let (server_name, space_id) = listing_in(path)?;
    check_v(&body)?;
    let listed = match body.get("listed") {
        Some(Value::Bool(listed)) => *listed,
        Some(_) => return Err(ApiError::invalid_param("listed must be true or false")),
        None => return Err(ApiError::missing_param("listed is missing")),
    };
    let note = note_of(&body)?;
    let told = told_of(&body)?;
    let by = Operator {
        read: revision_in(&body)?,
        ..operator(&state, &session)
    };
    let entry = state
        .store
        .set_listed(&server_name, &space_id, listed, note, told.as_ref(), by)
        .await?
        .ok_or_else(no_such_community)?;
    Ok(Json(entry_json(&entry)))
}

/// The items of a `StringList` body, trimmed, without duplicates, in order.
fn string_items(body: &Map<String, Value>) -> Result<Vec<String>, ApiError> {
    let Some(Value::Array(items)) = body.get("items") else {
        return Err(ApiError::invalid_param("items must be a list"));
    };
    if items.len() > MAX_LIST_ITEMS {
        return Err(ApiError::invalid_param("items has too many entries"));
    }
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for item in items {
        let Value::String(item) = item else {
            return Err(ApiError::invalid_param("items must be strings"));
        };
        let item = item.trim();
        if item.is_empty() || item.chars().count() > MAX_ITEM_CHARS || !text::is_storable(item) {
            return Err(ApiError::invalid_param(
                "an item is empty, too long or holds U+0000",
            ));
        }
        if seen.insert(item.to_owned()) {
            out.push(item.to_owned());
        }
    }
    Ok(out)
}

fn list_body(items: &[String]) -> Json<Value> {
    Json(json!({"v": 1, "items": items, "revision": list_revision(items)}))
}

/// `GET /admin/v1/rejected_servers`
pub async fn rejected_servers(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    Ok(list_body(&state.store.rejected_servers().await?))
}

/// `PUT /admin/v1/rejected_servers`
pub async fn set_rejected_servers(
    State(state): State<AppState>,
    Extension(session): Session,
    JsonObject(body): JsonObject,
) -> Result<Json<Value>, ApiError> {
    check_v(&body)?;
    let entries: Option<Vec<String>> = string_items(&body)?
        .iter()
        .map(|item| ids::server_entry(item))
        .collect();
    let entries = entries.ok_or_else(|| {
        ApiError::invalid_param("items must be server names without a port, or *. and a domain")
    })?;
    let by = Operator {
        read: revision_in(&body)?,
        ..operator(&state, &session)
    };
    state.store.set_rejected_servers(&entries, by).await?;
    Ok(list_body(&state.store.rejected_servers().await?))
}

/// `GET /admin/v1/keywords`
pub async fn keywords(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    Ok(list_body(&state.store.keywords().await?))
}

/// `PUT /admin/v1/keywords`
pub async fn set_keywords(
    State(state): State<AppState>,
    Extension(session): Session,
    JsonObject(body): JsonObject,
) -> Result<Json<Value>, ApiError> {
    check_v(&body)?;
    let keywords = string_items(&body)?;
    let by = Operator {
        read: revision_in(&body)?,
        ..operator(&state, &session)
    };
    state.store.set_keywords(&keywords, by).await?;
    Ok(list_body(&state.store.keywords().await?))
}

/// The category list of a `Categories` body, checked.
fn categories_of(body: &Map<String, Value>) -> Result<Value, ApiError> {
    let invalid = |m| Err(ApiError::invalid_param(m));
    let Some(Value::Array(list)) = body.get("categories") else {
        return invalid("categories must be a list");
    };
    if list.is_empty() || list.len() > MAX_CATEGORIES {
        return invalid("categories must have 1 to 200 entries");
    }
    let mut keys = BTreeSet::new();
    let mut out = Vec::new();
    for item in list {
        let (Some(Value::String(key)), Some(Value::Object(names))) =
            (item.get("key"), item.get("names"))
        else {
            return invalid("a category needs a key and names");
        };
        if !card::is_category_key(key) || !keys.insert(key.clone()) {
            return invalid("a category key is not a key, or appears twice");
        }
        if !names.contains_key("zh-Hans") || !names.contains_key("en") {
            return invalid("a category needs names in zh-Hans and en");
        }
        for (lang, name) in names {
            let ok = card::is_lang(lang)
                && name.as_str().is_some_and(|n| {
                    !n.trim().is_empty()
                        && n.chars().count() <= MAX_CATEGORY_NAME_CHARS
                        && text::is_storable(n)
                });
            if !ok {
                return invalid("a category name is not a language tag with a short name");
            }
        }
        out.push(json!({"key": key, "names": names}));
    }
    Ok(Value::Array(out))
}

/// `GET /admin/v1/categories`: the list the public `/v1/categories` serves, for the
/// backend, which cannot read `/v1` across origins; without the public cache header, so
/// a change shows at once.
pub async fn categories(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let (version, list) = state.store.categories().await?;
    Ok(Json(
        json!({"v": 1, "version": version, "categories": list}),
    ))
}

/// `PUT /admin/v1/categories`: replaces the list of this version and bumps it.
pub async fn set_categories(
    State(state): State<AppState>,
    Extension(session): Session,
    JsonObject(body): JsonObject,
) -> Result<Json<Value>, ApiError> {
    check_v(&body)?;
    let list = categories_of(&body)?;
    let read = match body.get("version") {
        None => None,
        Some(Value::Number(version)) => Some(version.to_string()),
        Some(_) => return Err(ApiError::invalid_param("version must be a number")),
    };
    let by = Operator {
        read: read.as_deref(),
        ..operator(&state, &session)
    };
    let version = state.store.set_categories(&list, by).await?;
    Ok(Json(
        json!({"v": 1, "version": version, "categories": list}),
    ))
}

/// `GET /admin/v1/reports`
pub async fn reports(
    State(state): State<AppState>,
    query: Result<Query<PageQuery>, QueryRejection>,
) -> Result<Json<ReportPage>, ApiError> {
    let Query(query) = query?;
    let wanted = match query.state.as_deref() {
        None | Some("") => None,
        Some(s @ ("open" | "resolved")) => Some(s),
        Some(_) => return Err(ApiError::invalid_param("state must be open or resolved")),
    };
    let reason = query.reason.as_deref().filter(|r| !r.is_empty());
    if reason.is_some_and(|r| !crate::reports::is_word(r)) {
        return Err(ApiError::invalid_param("reason must be a word"));
    }
    let offset = offset_of(&query)?;
    let (rows, more) = state
        .store
        .list_reports(wanted, reason, PAGE_SIZE, MAX_REPORTS_PAGE_BYTES, offset)
        .await?;
    let next_cursor = next_cursor(offset, rows.len(), more);
    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        items.push(with_listing(&state, row).await?);
    }
    Ok(Json(ReportPage {
        v: 1,
        items,
        next_cursor,
    }))
}

/// `GET /admin/v1/reports/{id}`
pub async fn report(
    State(state): State<AppState>,
    path: Result<Path<String>, PathRejection>,
) -> Result<Json<DirectoryReport>, ApiError> {
    let Path(id) = path?;
    if !crate::reports::is_directory_report_id(&id) {
        return Err(ApiError::not_found());
    }
    let row = state
        .store
        .report(&id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    Ok(Json(with_listing(&state, row).await?))
}

/// `PUT /admin/v1/reports/{id}`
pub async fn resolve_report(
    State(state): State<AppState>,
    Extension(session): Session,
    path: Result<Path<String>, PathRejection>,
    JsonObject(body): JsonObject,
) -> Result<Json<DirectoryReport>, ApiError> {
    let Path(id) = path?;
    check_v(&body)?;
    let wanted = match body.get("state") {
        Some(Value::String(s)) if s == "open" || s == "resolved" => s.as_str(),
        Some(_) => return Err(ApiError::invalid_param("state must be open or resolved")),
        None => return Err(ApiError::missing_param("state is missing")),
    };
    let note = note_of(&body)?;
    if !crate::reports::is_directory_report_id(&id) {
        return Err(ApiError::not_found());
    }
    let by = Operator {
        read: revision_in(&body)?,
        ..operator(&state, &session)
    };
    let row = state
        .store
        .set_report_state(&id, wanted, note, by)
        .await?
        .ok_or_else(ApiError::not_found)?;
    Ok(Json(with_listing(&state, row).await?))
}

/// `GET /admin/v1/actions`: what operators did, newest first. The cursor is the ID of the
/// last action shown, so that new ones do not move the pages.
pub async fn actions(
    State(state): State<AppState>,
    query: Result<Query<ActionsQuery>, QueryRejection>,
) -> Result<Json<Value>, ApiError> {
    let Query(query) = query?;
    let session_id = query.session_id.as_deref();
    if session_id.is_some_and(|id| !is_session_id(id)) {
        return Err(ApiError::invalid_param("session_id is not valid"));
    }
    let target = query.target.as_deref();
    if target.is_some_and(|t| t.chars().count() > MAX_TARGET_CHARS || !text::is_storable(t)) {
        return Err(ApiError::invalid_param(
            "target is too long or holds U+0000",
        ));
    }
    let before = match &query.cursor {
        None => None,
        Some(c) => {
            Some(decode_cursor(c).ok_or_else(|| ApiError::invalid_param("cursor is not valid"))?)
        }
    };
    let mut rows = state
        .store
        .admin_actions(session_id, target, before, PAGE_SIZE + 1)
        .await?;
    let more = rows.len() as i64 > PAGE_SIZE;
    rows.truncate(usize::try_from(PAGE_SIZE).unwrap_or(0));
    let next = rows
        .last()
        .filter(|_| more)
        .map(|last| encode_cursor(last.id));
    let items = rows
        .iter()
        .map(|a| {
            json!({
                "action_id": a.id.to_string(),
                "ts": a.ts,
                "session_id": a.session_id,
                "action": a.action,
                "target": a.target,
            })
        })
        .collect();
    Ok(page_body(items, next))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::signing::b64url_decode;
    use base64::Engine;
    use base64::engine::general_purpose::URL_SAFE_NO_PAD;
    use ed25519_dalek::{Signer, SigningKey};

    const NOW: i64 = 1_800_000_000_000;

    fn signing_key(seed: u8) -> SigningKey {
        SigningKey::from_bytes(&[seed; 32])
    }

    fn keys() -> AdminKeys {
        let mut keys = BTreeMap::new();
        keys.insert("a1".to_owned(), signing_key(1).verifying_key());
        keys.insert("a2".to_owned(), signing_key(2).verifying_key());
        AdminKeys {
            issuer: "usir.test".into(),
            audience: "directory.usir.test".into(),
            origins: vec!["https://usir.test".into()],
            keys,
        }
    }

    fn assertion_object() -> Value {
        json!({
            "v": 1,
            "ctx": ASSERTION_CTX,
            "issuer": "usir.test",
            "audience": "directory.usir.test",
            "session_id": "c2Vzc2lvbi1vZi10aGUtYm",
            "key_id": "a1",
            "issued_ts": NOW - 1000,
            "expires_ts": NOW + 5 * 60 * 1000,
        })
    }

    fn sign(mut object: Value, key: &SigningKey) -> Value {
        let map = object.as_object_mut().expect("object");
        map.remove("sig");
        let input = canonical::to_canonical(&Value::Object(map.clone())).expect("canonical");
        let sig = key.sign(&input);
        map.insert("sig".into(), json!(URL_SAFE_NO_PAD.encode(sig.to_bytes())));
        object
    }

    fn token(object: &Value) -> String {
        URL_SAFE_NO_PAD.encode(canonical::to_canonical(object).expect("canonical"))
    }

    fn check(object: Value) -> Result<Assertion, &'static str> {
        check_assertion(&token(&sign(object, &signing_key(1))), &keys(), NOW)
    }

    /// The official server's module signs assertions in Python
    /// (usir_synapse.governance.assertions); this one it signed is accepted as
    /// long as it is valid.
    #[test]
    fn assertions_of_the_module_are_accepted() {
        let fixture: Value =
            serde_json::from_str(include_str!("../tests/fixtures/directory_assertion.json"))
                .expect("fixture");
        let text = |name: &str| fixture[name].as_str().expect(name).to_owned();
        let ts = |name: &str| fixture[name].as_i64().expect(name);
        let config = crate::config::Config::from_toml(&format!(
            "[database]\nurl = \"x\"\n[admin]\nissuer = \"{}\"\naudience = \"{}\"\n\
             [admin.keys]\n\"{}\" = \"{}\"\n",
            text("issuer"),
            text("audience"),
            text("key_id"),
            text("public_key")
        ))
        .expect("the configuration takes the module's key");
        let keys = AdminKeys::new(config.admin.as_ref().expect("admin")).expect("keys");
        let token = text("token");
        let checked = check_assertion(&token, &keys, ts("now")).expect("accepted");
        assert_eq!(checked.session_id, text("session_id"));
        assert_eq!(checked.key_id, text("key_id"));
        assert_eq!(checked.issued_ts, ts("now"));
        assert_eq!(checked.expires_ts, ts("expires_ts"));
        assert!(check_assertion(&token, &keys, ts("expires_ts") - 1).is_ok());
        assert_eq!(
            check_assertion(&token, &keys, ts("expires_ts")),
            Err("expired")
        );
        // The seed in the fixture is the key of the public key.
        let seed: [u8; 32] = b64url_decode(&text("seed"))
            .expect("seed")
            .try_into()
            .expect("32 bytes");
        assert_eq!(
            URL_SAFE_NO_PAD.encode(SigningKey::from_bytes(&seed).verifying_key().to_bytes()),
            text("public_key")
        );
    }

    #[test]
    fn a_signed_assertion_is_accepted() {
        let a = check(assertion_object()).expect("valid");
        assert_eq!(a.session_id, "c2Vzc2lvbi1vZi10aGUtYm");
        assert_eq!(a.key_id, "a1");
        assert_eq!(a.object["sig"].as_str().map(str::len), Some(86));
        // The second key, during a key change.
        let mut object = assertion_object();
        object["key_id"] = json!("a2");
        let token = token(&sign(object, &signing_key(2)));
        assert!(check_assertion(&token, &keys(), NOW).is_ok());
    }

    #[test]
    fn every_check_refuses() {
        let with = |key: &str, value: Value| {
            let mut object = assertion_object();
            object[key] = value;
            check(object)
        };
        assert_eq!(with("v", json!(2)), Err("version"));
        assert_eq!(with("ctx", json!("usir:test:v1")), Err("ctx"));
        assert_eq!(with("issuer", json!("hs1.usir.test")), Err("issuer"));
        assert_eq!(with("audience", json!("other.usir.test")), Err("audience"));
        assert_eq!(with("session_id", json!("short")), Err("session_id"));
        assert_eq!(with("session_id", json!(7)), Err("session_id"));
        assert_eq!(with("key_id", json!("a9")), Err("unknown_key"));
        assert_eq!(with("key_id", json!(1)), Err("key_id"));
        assert_eq!(with("issued_ts", json!("now")), Err("issued_ts"));
        assert_eq!(with("expires_ts", json!(-1)), Err("expires_ts"));
        assert_eq!(
            with("issued_ts", json!(NOW + 61_000)),
            Err("issued_in_the_future")
        );
        assert!(with("issued_ts", json!(NOW + 59_000)).is_ok());
        assert_eq!(with("expires_ts", json!(NOW)), Err("expired"));
        assert_eq!(
            with("issued_ts", json!(NOW - 6 * 60 * 1000)),
            Err("lifetime")
        );
        let mut object = assertion_object();
        object["issued_ts"] = json!(NOW);
        object["expires_ts"] = json!(NOW + MAX_LIFETIME_MS);
        assert!(check(object.clone()).is_ok(), "ten minutes exactly");
        object["expires_ts"] = json!(NOW + MAX_LIFETIME_MS + 1);
        assert_eq!(check(object), Err("lifetime"));
        let mut object = assertion_object();
        object["extra"] = json!(true);
        assert_eq!(check(object), Err("fields"));
        let mut object = assertion_object();
        object.as_object_mut().expect("object").remove("session_id");
        assert_eq!(check(object), Err("fields"));
    }

    #[test]
    fn forged_and_mangled_tokens_are_refused() {
        // Signed by a key the directory does not have for that key ID.
        let forged = token(&sign(assertion_object(), &signing_key(2)));
        assert_eq!(check_assertion(&forged, &keys(), NOW), Err("signature"));
        // Changed after signing.
        let mut changed = sign(assertion_object(), &signing_key(1));
        changed["expires_ts"] = json!(NOW + 9 * 60 * 1000);
        assert_eq!(
            check_assertion(&token(&changed), &keys(), NOW),
            Err("signature")
        );
        assert_eq!(check_assertion("", &keys(), NOW), Err("length"));
        assert_eq!(
            check_assertion(&"A".repeat(MAX_TOKEN_CHARS + 1), &keys(), NOW),
            Err("length")
        );
        assert_eq!(
            check_assertion("not base64!", &keys(), NOW),
            Err("not_base64url")
        );
        let padded = format!("{}=", token(&sign(assertion_object(), &signing_key(1))));
        assert_eq!(check_assertion(&padded, &keys(), NOW), Err("not_base64url"));
        let text = |s: &str| URL_SAFE_NO_PAD.encode(s);
        assert_eq!(
            check_assertion(&text("[1]"), &keys(), NOW),
            Err("not_an_object")
        );
        assert_eq!(
            check_assertion(&text("{\"v\":1.0}"), &keys(), NOW),
            Err("not_json")
        );
        assert_eq!(
            check_assertion(&text("{\"v\":1,\"v\":1}"), &keys(), NOW),
            Err("not_json")
        );
        assert!(b64url_decode(&forged).is_some());
    }

    #[test]
    fn a_token_in_another_order_or_spacing_still_verifies() {
        // The signature covers the canonical form, whatever the token's form.
        let signed = sign(assertion_object(), &signing_key(1));
        let pretty = serde_json::to_string_pretty(&signed).expect("json");
        let token = URL_SAFE_NO_PAD.encode(pretty);
        assert!(check_assertion(&token, &keys(), NOW).is_ok());
    }

    #[test]
    fn statuses_and_categories_are_checked() {
        assert_eq!(statuses(None).expect("all").len(), 7);
        assert_eq!(
            statuses(Some("review,listed,review")).expect("two"),
            vec![Status::Review, Status::Listed]
        );
        assert!(statuses(Some("listed,bogus")).is_err());
        let body = |categories: Value| {
            json!({"v": 1, "version": 9, "categories": categories})
                .as_object()
                .expect("object")
                .clone()
        };
        let good =
            json!([{"key": "games", "names": {"zh-Hans": "游戏", "en": "Games", "ja": "ゲーム"}}]);
        assert!(categories_of(&body(good)).is_ok());
        for bad in [
            json!([]),
            json!([{"key": "Games", "names": {"zh-Hans": "游戏", "en": "Games"}}]),
            json!([{"key": "games", "names": {"en": "Games"}}]),
            json!([{"key": "games", "names": {"zh-Hans": "", "en": "Games"}}]),
            json!([{"key": "games", "names": {"zh-Hans": "游戏", "en": "Games", "not a tag": "x"}}]),
            json!([{"key": "games", "names": {"zh-Hans": "游戏", "en": 1}}]),
            json!([
                {"key": "games", "names": {"zh-Hans": "游戏", "en": "Games"}},
                {"key": "games", "names": {"zh-Hans": "游戏", "en": "Games"}}
            ]),
        ] {
            assert!(categories_of(&body(bad.clone())).is_err(), "{bad}");
        }
    }
}
