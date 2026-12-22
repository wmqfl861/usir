// SPDX-License-Identifier: AGPL-3.0-only

//! Reports of listed communities (contracts/http/directory.yaml, `report`).
//!
//! A server announces a report with the report ID on that server and a one-time
//! pickup token. The directory answers at once and fetches the details back
//! from the server named in the announcement, found with the Matrix discovery
//! rules: `POST /_usir/public/v1/reports/{report_id}/pickup` of
//! public-governance.yaml, with the token in the body, never in the URL. It
//! keeps the report only if that works and the report is about a community the
//! directory knows. So an announcement in another server's name is dropped:
//! that server knows no such token.
//!
//! Tokens are held in memory only, until their pickup. The queue keeps the
//! details field by field as the contract has them: message keys, which the
//! copy for the directory never has, and anything else are left out. Nothing in
//! a copy names the reporter. The log has the directory's report IDs, counts
//! and fixed words only, never a server name, a token or content.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard};

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use reqwest::StatusCode;
use serde_json::{Map, Value, json};
use tokio::sync::{Notify, Semaphore, watch};
use tokio::task::JoinSet;

use crate::clock::Clock;
use crate::config::ReportsConfig;
use crate::discovery::Discovery;
use crate::fetch::{describe, endpoint_url};
use crate::ids;
use crate::net::BoxFuture;
use crate::store::{NewReport, Store};

/// Evidence entries of one report (EvidenceResult, at most 20).
pub const MAX_EVIDENCE: usize = 20;
/// Characters of the reporter's comment.
pub const MAX_COMMENT_CHARS: usize = 1000;
/// Characters of the body of a direct message.
pub const MAX_DIRECT_BODY_CHARS: usize = 4000;
/// Bytes of the content of one event, as compact JSON. An event has at most
/// 64 KiB; decoded and written again, its content can take up to four times
/// that, such as `1000000000000000.0` for `1e15`.
pub const MAX_CONTENT_BYTES: usize = 4 * 65_536;
/// Largest timestamp: the largest integer JSON numbers carry exactly.
const MAX_TS: i64 = (1 << 53) - 1;
/// Longest Matrix identifier and event type, in characters.
const MAX_ID_LEN: usize = 255;

const STATUSES: [&str; 4] = ["verified", "failed", "not_found", "unverified"];
const UNVERIFIED: &str = "unverified";
const DIRECT_SENDERS: [&str; 2] = ["reported", "reporter"];

/// `ReportId` of public-governance.yaml: `r_` and 22 base64url characters.
pub fn is_report_id(s: &str) -> bool {
    s.strip_prefix("r_")
        .is_some_and(|rest| rest.len() == 22 && is_b64url(rest))
}

/// `PickupToken` of public-governance.yaml: 43 base64url characters.
pub fn is_pickup_token(s: &str) -> bool {
    s.len() == 43 && is_b64url(s)
}

fn is_b64url(s: &str) -> bool {
    s.bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// `ReportReason` and the failure words: a lowercase word of up to 32 characters.
fn is_word(s: &str) -> bool {
    let mut bytes = s.bytes();
    bytes.next().is_some_and(|b| b.is_ascii_lowercase())
        && s.len() <= 32
        && bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

fn is_room_id(s: &str) -> bool {
    is_matrix_id(s, '!')
}

fn is_event_id(s: &str) -> bool {
    is_matrix_id(s, '$')
}

/// A room or event ID: the sigil, then characters of the identifier grammar.
fn is_matrix_id(s: &str, sigil: char) -> bool {
    s.len() <= MAX_ID_LEN
        && s.strip_prefix(sigil).is_some_and(|rest| {
            !rest.is_empty()
                && rest
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._~+/=:-".contains(&b))
        })
}

/// Any Matrix account: those of servers without the module may have other
/// characters than ours.
fn is_user_id(s: &str) -> bool {
    s.chars().count() <= MAX_ID_LEN && ids::user_server_name(s).is_some()
}

fn is_ts(v: &Value) -> bool {
    v.as_i64().is_some_and(|t| (0..=MAX_TS).contains(&t))
}

/// The directory's own ID of a report: `dr_` and 16 random bytes.
pub fn new_report_id() -> String {
    let mut bytes = [0u8; 16];
    rand::fill(&mut bytes[..]);
    format!("dr_{}", URL_SAFE_NO_PAD.encode(bytes))
}

/// Whether `s` has the shape of [`new_report_id`].
pub fn is_directory_report_id(s: &str) -> bool {
    s.strip_prefix("dr_").is_some_and(|rest| {
        rest.len() == 22
            && rest
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    })
}

/// Resolved reports leave the queue `keep_days` after they were resolved.
pub async fn purge_resolved_once(
    store: &Store,
    now_ms: i64,
    keep_days: i64,
) -> Result<u64, sqlx::Error> {
    let before = now_ms.saturating_sub(keep_days.saturating_mul(crate::clock::DAY_MS));
    let deleted = store.delete_resolved_reports(before).await?;
    if deleted > 0 {
        tracing::info!(reports = deleted, "resolved reports left the queue");
    }
    Ok(deleted)
}

/// [`purge_resolved_once`] every hour until shutdown.
pub async fn purge_resolved(
    store: Store,
    clock: Arc<dyn Clock>,
    keep_days: i64,
    mut shutdown: watch::Receiver<bool>,
) {
    let interval = std::time::Duration::from_millis(PURGE_INTERVAL_MS);
    loop {
        if *shutdown.borrow() {
            return;
        }
        if let Err(e) = purge_resolved_once(&store, clock.now_ms(), keep_days).await {
            tracing::warn!(error = %e, "deleting resolved reports failed");
        }
        tokio::select! {
            _ = tokio::time::sleep(interval) => {}
            _ = shutdown.changed() => {}
        }
    }
}

/// How often resolved reports are looked for.
const PURGE_INTERVAL_MS: u64 = 60 * 60 * 1000;

/// An announcement of `POST /v1/reports`, with checked fields.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Announcement {
    pub from_server: String,
    pub report_id: String,
    pub pickup_token: String,
}

/// What a pickup came back with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PickupOutcome {
    /// 200, with the body.
    Copy(Vec<u8>),
    /// The server would not hand it over: a 4xx, as for a token it never issued.
    Refused(u16),
    /// No usable answer; the reason is a fixed word.
    Unreachable(String),
}

/// Where reports are picked up: [`ReportFetcher`] in production, a fake in
/// tests of the queue.
pub trait ReportSource: Send + Sync + 'static {
    fn pickup<'a>(&'a self, announcement: &'a Announcement) -> BoxFuture<'a, PickupOutcome>;
}

/// Picks reports up from the servers that announced them.
pub struct ReportFetcher {
    discovery: Arc<Discovery>,
    max_bytes: usize,
}

impl ReportFetcher {
    pub fn new(discovery: Arc<Discovery>, max_bytes: usize) -> Self {
        ReportFetcher {
            discovery,
            max_bytes,
        }
    }

    async fn fetch(&self, a: &Announcement) -> PickupOutcome {
        let Ok(endpoint) = self.discovery.resolve(&a.from_server).await else {
            return PickupOutcome::Unreachable("discovery_failed".into());
        };
        let Some(url) = endpoint_url(&endpoint, &["reports", &a.report_id, "pickup"]) else {
            return PickupOutcome::Unreachable("bad_url".into());
        };
        let body = json!({"v": 1, "pickup_token": a.pickup_token}).to_string();
        let fetched = self
            .discovery
            .fetcher()
            .post_json(
                &url,
                endpoint.connect_to.as_deref(),
                body.into_bytes(),
                self.max_bytes,
            )
            .await;
        match fetched {
            Err(e) => PickupOutcome::Unreachable(describe(&e)),
            Ok(f) if f.status == StatusCode::OK => PickupOutcome::Copy(f.body.to_vec()),
            Ok(f) if f.status.is_client_error() => PickupOutcome::Refused(f.status.as_u16()),
            Ok(f) => PickupOutcome::Unreachable(format!("status_{}", f.status.as_u16())),
        }
    }
}

impl ReportSource for ReportFetcher {
    fn pickup<'a>(&'a self, announcement: &'a Announcement) -> BoxFuture<'a, PickupOutcome> {
        Box::pin(self.fetch(announcement))
    }
}

/// A picked-up report as the queue keeps it.
#[derive(Debug, Clone, PartialEq)]
pub struct Details {
    /// The reported community.
    pub server_name: String,
    pub space_id: String,
    /// HandedOverReport with only the fields of the contract.
    pub report: Value,
    pub evidence: usize,
    /// Session keys left out: the copy for the directory should have none.
    pub keys_left_out: usize,
    /// Whether the copy named the reporter, which it never should.
    pub reporter_left_out: bool,
}

/// Checks the body of a pickup field by field. The error is a fixed word.
pub fn check_copy(body: &[u8], a: &Announcement) -> Result<Details, &'static str> {
    let root: Value = serde_json::from_slice(body).map_err(|_| "copy_not_json")?;
    if !root
        .get("v")
        .and_then(Value::as_i64)
        .is_some_and(|v| v >= 1)
    {
        return Err("copy_invalid");
    }
    let report = root
        .get("report")
        .and_then(Value::as_object)
        .ok_or("copy_invalid")?;
    if report.get("report_id").and_then(Value::as_str) != Some(a.report_id.as_str())
        || report.get("from_server").and_then(Value::as_str) != Some(a.from_server.as_str())
    {
        return Err("copy_other_report");
    }
    let created_ts = report.get("created_ts").filter(|v| is_ts(v));
    let created_ts = created_ts.ok_or("copy_created_ts")?;
    let target = report
        .get("target")
        .and_then(Value::as_object)
        .ok_or("copy_target")?;
    match target.get("kind").and_then(Value::as_str) {
        Some("community") => {}
        Some(_) => return Err("not_a_community"),
        None => return Err("copy_target"),
    }
    let community = target
        .get("community")
        .and_then(Value::as_object)
        .ok_or("copy_target")?;
    let server_name = community
        .get("server_name")
        .and_then(Value::as_str)
        .filter(|s| ids::is_server_name(s))
        .ok_or("copy_target")?;
    let space_id = community
        .get("space_id")
        .and_then(Value::as_str)
        .filter(|s| is_room_id(s))
        .ok_or("copy_target")?;
    let reason = report
        .get("reason")
        .and_then(Value::as_str)
        .filter(|s| is_word(s))
        .ok_or("copy_reason")?;
    let mut kept = Map::new();
    kept.insert("report_id".into(), json!(a.report_id));
    kept.insert("from_server".into(), json!(a.from_server));
    kept.insert("created_ts".into(), created_ts.clone());
    kept.insert(
        "target".into(),
        json!({"kind": "community", "community": {"server_name": server_name, "space_id": space_id}}),
    );
    kept.insert("reason".into(), json!(reason));
    match report.get("comment") {
        None => {}
        Some(Value::String(c)) if c.chars().count() <= MAX_COMMENT_CHARS => {
            kept.insert("comment".into(), json!(c));
        }
        Some(_) => return Err("copy_comment"),
    }
    match report.get("listed") {
        None => {}
        Some(Value::Bool(listed)) => {
            kept.insert("listed".into(), json!(listed));
        }
        Some(_) => return Err("copy_listed"),
    }
    let evidence = report
        .get("evidence")
        .and_then(Value::as_array)
        .filter(|e| e.len() <= MAX_EVIDENCE)
        .ok_or("copy_evidence")?;
    let mut results = Vec::with_capacity(evidence.len());
    let mut keys_left_out = 0;
    for item in evidence {
        let item = item.as_object().ok_or("copy_evidence")?;
        if item.contains_key("message_key") {
            keys_left_out += 1;
        }
        results.push(Value::Object(check_result(item)?));
    }
    let count = results.len();
    kept.insert("evidence".into(), Value::Array(results));
    let mut kept = Value::Object(kept);
    replace_nul(&mut kept);
    Ok(Details {
        server_name: server_name.to_owned(),
        space_id: space_id.to_owned(),
        report: kept,
        evidence: count,
        keys_left_out,
        reporter_left_out: report.contains_key("reporter"),
    })
}

/// U+FFFD for every U+0000: PostgreSQL keeps none in JSON, and the sender of a
/// message chose what is in it. `serde_json` read `value`, so it is at most 128
/// levels deep.
fn replace_nul(value: &mut Value) {
    const REPLACEMENT: &str = "\u{fffd}";
    match value {
        Value::String(s) if s.contains('\0') => *s = s.replace('\0', REPLACEMENT),
        Value::Array(items) => items.iter_mut().for_each(replace_nul),
        Value::Object(map) => {
            if map.keys().any(|key| key.contains('\0')) {
                *map = std::mem::take(map)
                    .into_iter()
                    .map(|(key, value)| (key.replace('\0', REPLACEMENT), value))
                    .collect();
            }
            map.values_mut().for_each(replace_nul);
        }
        _ => {}
    }
}

/// A check of one optional field.
type Check = fn(&Value) -> bool;

/// One EvidenceResult, with the fields of the contract and never a message key.
fn check_result(item: &Map<String, Value>) -> Result<Map<String, Value>, &'static str> {
    const INVALID: &str = "copy_evidence";
    let kind = item
        .get("type")
        .and_then(Value::as_str)
        .filter(|k| ["megolm", "room", "direct"].contains(k))
        .ok_or(INVALID)?;
    let status = item
        .get("status")
        .and_then(Value::as_str)
        .filter(|s| STATUSES.contains(s))
        .ok_or(INVALID)?;
    let mut out = Map::new();
    out.insert("type".into(), json!(kind));
    out.insert("status".into(), json!(status));
    if kind == "direct" {
        let from = item
            .get("from")
            .and_then(Value::as_str)
            .filter(|f| DIRECT_SENDERS.contains(f));
        let ts = item.get("ts").filter(|t| is_ts(t));
        let (Some(from), Some(ts)) = (from, ts) else {
            return Err(INVALID);
        };
        if status != UNVERIFIED {
            return Err(INVALID);
        }
        out.insert("from".into(), json!(from));
        out.insert("ts".into(), ts.clone());
        if let Some(content) = item.get("content") {
            let body = content
                .get("body")
                .and_then(Value::as_str)
                .filter(|b| b.chars().count() <= MAX_DIRECT_BODY_CHARS)
                .ok_or(INVALID)?;
            out.insert("content".into(), json!({"body": body}));
        }
        return Ok(out);
    }
    if status == UNVERIFIED {
        return Err(INVALID);
    }
    let room_id = item
        .get("room_id")
        .and_then(Value::as_str)
        .filter(|r| is_room_id(r))
        .ok_or(INVALID)?;
    let event_id = item
        .get("event_id")
        .and_then(Value::as_str)
        .filter(|e| is_event_id(e))
        .ok_or(INVALID)?;
    out.insert("room_id".into(), json!(room_id));
    out.insert("event_id".into(), json!(event_id));
    let optional: [(&str, Check); 5] = [
        ("verified_by", |v| {
            v.as_str().is_some_and(ids::is_server_name)
        }),
        ("sender", |v| v.as_str().is_some_and(is_user_id)),
        ("origin_server_ts", is_ts),
        ("failure", |v| v.as_str().is_some_and(is_word)),
        ("event_type", |v| {
            v.as_str()
                .is_some_and(|t| (1..=MAX_ID_LEN).contains(&t.chars().count()))
        }),
    ];
    for (name, valid) in optional {
        if let Some(value) = item.get(name) {
            if !valid(value) {
                return Err(INVALID);
            }
            out.insert(name.into(), value.clone());
        }
    }
    if let Some(content) = item.get("content") {
        if !content.is_object() {
            return Err(INVALID);
        }
        // A longer one is left out, not the report.
        if content.to_string().len() <= MAX_CONTENT_BYTES {
            out.insert("content".into(), content.clone());
        }
    }
    Ok(out)
}

/// What became of an announcement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Announced {
    /// Waiting for its pickup.
    Queued,
    /// The queue has the report already; nothing to fetch.
    Known,
    /// Too many announcements are waiting.
    Full,
}

/// What a pickup came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Taken {
    /// In the queue, under the directory's own ID.
    Kept(String),
    /// Dropped; the fixed word says why.
    Dropped(&'static str),
}

type Key = (String, String);

/// Announcements waiting for their pickup, oldest first, with the newest token
/// announced for each.
#[derive(Default)]
struct Waiting {
    order: VecDeque<Key>,
    tokens: HashMap<Key, String>,
}

struct Inner {
    store: Store,
    source: Arc<dyn ReportSource>,
    clock: Arc<dyn Clock>,
    waiting: Mutex<Waiting>,
    notify: Notify,
    waiting_max: usize,
    concurrency: usize,
}

/// The announcements of `POST /v1/reports` and their pickups.
#[derive(Clone)]
pub struct Inbox(Arc<Inner>);

impl Inbox {
    pub fn new(
        store: Store,
        source: Arc<dyn ReportSource>,
        clock: Arc<dyn Clock>,
        config: &ReportsConfig,
    ) -> Self {
        Inbox(Arc::new(Inner {
            store,
            source,
            clock,
            waiting: Mutex::new(Waiting::default()),
            notify: Notify::new(),
            waiting_max: config.waiting_max,
            concurrency: config.concurrency,
        }))
    }

    fn waiting(&self) -> MutexGuard<'_, Waiting> {
        self.0.waiting.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Takes an announcement. A newer announcement of one that is waiting
    /// brings the token that works now.
    pub async fn announce(&self, a: Announcement) -> Result<Announced, sqlx::Error> {
        let key = (a.from_server.clone(), a.report_id.clone());
        if let Some(token) = self.waiting().tokens.get_mut(&key) {
            token.clone_from(&a.pickup_token);
            return Ok(Announced::Queued);
        }
        if self
            .0
            .store
            .has_report(&a.from_server, &a.report_id)
            .await?
        {
            return Ok(Announced::Known);
        }
        {
            let mut waiting = self.waiting();
            if let Some(token) = waiting.tokens.get_mut(&key) {
                token.clone_from(&a.pickup_token);
                return Ok(Announced::Queued);
            }
            if waiting.order.len() >= self.0.waiting_max {
                return Ok(Announced::Full);
            }
            waiting.order.push_back(key.clone());
            waiting.tokens.insert(key, a.pickup_token);
        }
        self.0.notify.notify_one();
        Ok(Announced::Queued)
    }

    /// Announcements waiting now.
    pub fn waiting_count(&self) -> usize {
        self.waiting().order.len()
    }

    fn next(&self) -> Option<Announcement> {
        let mut waiting = self.waiting();
        while let Some(key) = waiting.order.pop_front() {
            if let Some(pickup_token) = waiting.tokens.remove(&key) {
                return Some(Announcement {
                    from_server: key.0,
                    report_id: key.1,
                    pickup_token,
                });
            }
        }
        None
    }

    /// Picks up everything waiting now, `concurrency` at a time, and returns
    /// what each came to, in no particular order.
    pub async fn process_waiting(&self) -> Vec<Taken> {
        let permits = Arc::new(Semaphore::new(self.0.concurrency));
        let mut tasks = JoinSet::new();
        while let Some(a) = self.next() {
            let Ok(permit) = Arc::clone(&permits).acquire_owned().await else {
                break;
            };
            let inbox = self.clone();
            tasks.spawn(async move {
                let _permit = permit;
                inbox.take(a).await
            });
        }
        let mut taken = Vec::new();
        while let Some(joined) = tasks.join_next().await {
            match joined {
                Ok(t) => taken.push(t),
                Err(e) => tracing::warn!(error = %e, "a report pickup failed"),
            }
        }
        taken
    }

    /// Runs `concurrency` pickups at a time until `shutdown` turns true.
    pub async fn run(self, shutdown: watch::Receiver<bool>) {
        let mut tasks = JoinSet::new();
        for _ in 0..self.0.concurrency {
            let inbox = self.clone();
            let mut shutdown = shutdown.clone();
            tasks.spawn(async move { inbox.consume(&mut shutdown).await });
        }
        while tasks.join_next().await.is_some() {}
    }

    async fn consume(&self, shutdown: &mut watch::Receiver<bool>) {
        loop {
            if *shutdown.borrow() {
                return;
            }
            match self.next() {
                Some(a) => {
                    if self.waiting_count() > 0 {
                        // One wakeup was stored for several announcements.
                        self.0.notify.notify_one();
                    }
                    self.take(a).await;
                }
                None => {
                    tokio::select! {
                        _ = self.0.notify.notified() => {}
                        _ = shutdown.changed() => {}
                    }
                }
            }
        }
    }

    /// Picks one report up, checks it and puts it into the queue.
    async fn take(&self, a: Announcement) -> Taken {
        match self.0.source.pickup(&a).await {
            PickupOutcome::Refused(status) => {
                tracing::info!(status, "report announcement dropped: not handed over");
                Taken::Dropped("refused")
            }
            PickupOutcome::Unreachable(detail) => {
                tracing::info!(
                    detail,
                    "report announcement dropped: its server is out of reach"
                );
                Taken::Dropped("unreachable")
            }
            PickupOutcome::Copy(body) => self.keep(&a, &body).await,
        }
    }

    async fn keep(&self, a: &Announcement, body: &[u8]) -> Taken {
        let details = match check_copy(body, a) {
            Ok(details) => details,
            Err(reason) => {
                tracing::info!(reason, "handed-over report dropped");
                return Taken::Dropped(reason);
            }
        };
        match self
            .0
            .store
            .entry(&details.server_name, &details.space_id)
            .await
        {
            Ok(Some(_)) => {}
            Ok(None) => {
                tracing::info!(reason = "unknown_community", "handed-over report dropped");
                return Taken::Dropped("unknown_community");
            }
            Err(e) => {
                tracing::warn!(error = %e, "reading a reported community failed");
                return Taken::Dropped("database");
            }
        }
        let id = new_report_id();
        let new = NewReport {
            id: &id,
            from_server: &a.from_server,
            source_report_id: &a.report_id,
            server_name: &details.server_name,
            space_id: &details.space_id,
            report: &details.report,
        };
        match self
            .0
            .store
            .insert_report(&new, self.0.clock.now_ms())
            .await
        {
            Ok(true) => {}
            Ok(false) => return Taken::Dropped("known"),
            Err(e) => {
                tracing::warn!(error = %e, "storing a report failed");
                return Taken::Dropped("database");
            }
        }
        tracing::info!(
            report = id.as_str(),
            evidence = details.evidence,
            keys_left_out = details.keys_left_out,
            reporter_left_out = details.reporter_left_out,
            "report received"
        );
        Taken::Kept(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const REPORT: &str = "r_AAAAAAAAAAAAAAAAAAAAAA";
    const SPACE: &str = "!rc6MlFfypvz1vWbKpOUN3v5-zmP2vH7ZoX0uiA-1gCk";

    fn announcement() -> Announcement {
        Announcement {
            from_server: "hs1.usir.test".into(),
            report_id: REPORT.into(),
            pickup_token: "t".repeat(43),
        }
    }

    fn copy() -> Value {
        json!({"v": 1, "report": {
            "report_id": REPORT,
            "from_server": "hs1.usir.test",
            "created_ts": 1_765_900_000_000_i64,
            "target": {"kind": "community", "community": {"server_name": "hs2.usir.test", "space_id": SPACE}},
            "reason": "harassment",
            "comment": "群主骂人",
            "listed": true,
            "evidence": [
                {"type": "megolm", "status": "verified", "verified_by": "hs1.usir.test",
                 "room_id": "!chat:hs2.usir.test", "event_id": "$a1", "sender": "@bob:hs2.usir.test",
                 "origin_server_ts": 1_765_900_000_000_i64, "event_type": "m.room.message",
                 "content": {"msgtype": "m.text", "body": "辱骂"}},
                {"type": "megolm", "status": "failed", "failure": "bad_mac",
                 "room_id": "!chat:hs2.usir.test", "event_id": "$a0"},
                {"type": "room", "status": "not_found", "room_id": "!chat:hs2.usir.test", "event_id": "$gone"},
                {"type": "direct", "status": "unverified", "from": "reported", "ts": 5, "content": {"body": "等着"}},
            ],
        }})
    }

    fn check(body: &Value) -> Result<Details, &'static str> {
        check_copy(body.to_string().as_bytes(), &announcement())
    }

    fn with(mut body: Value, pointer: &str, value: Value) -> Value {
        *body.pointer_mut(pointer).expect("field") = value;
        body
    }

    fn adding(mut body: Value, pointer: &str, field: &str, value: Value) -> Value {
        body.pointer_mut(pointer)
            .and_then(Value::as_object_mut)
            .expect("object")
            .insert(field.into(), value);
        body
    }

    fn without(mut body: Value, pointer: &str, field: &str) -> Value {
        body.pointer_mut(pointer)
            .and_then(Value::as_object_mut)
            .expect("object")
            .remove(field);
        body
    }

    #[test]
    fn identifiers() {
        assert!(is_report_id(REPORT));
        assert!(!is_report_id("r_AAAA"));
        assert!(!is_report_id("x_AAAAAAAAAAAAAAAAAAAAAA"));
        assert!(!is_report_id("r_AAAAAAAAAAAAAAAAAAAAA+"));
        assert!(is_pickup_token(
            &"a-_".repeat(14).chars().chain(['z']).collect::<String>()
        ));
        assert!(!is_pickup_token(&"a".repeat(42)));
        assert!(!is_pickup_token(&format!("{}=", "a".repeat(42))));
        assert!(
            is_word("plaintext_not_json")
                && !is_word("Bad")
                && !is_word("")
                && !is_word(&"a".repeat(33))
        );
        let long = |n: usize| format!("@{}:hs2.usir.test", "é".repeat(n));
        assert!(is_user_id("@Bob!:matrix.example:8448") && is_user_id(&long(240)));
        assert!(!is_user_id(&long(241)) && !is_user_id("@:hs2.usir.test"));
        let id = new_report_id();
        assert!(id.starts_with("dr_") && id.len() == 25 && id != new_report_id());
    }

    #[test]
    fn a_valid_copy_is_kept_as_the_contract_has_it() {
        let details = check(&copy()).expect("valid");
        assert_eq!(details.server_name, "hs2.usir.test");
        assert_eq!(details.space_id, SPACE);
        assert_eq!(details.evidence, 4);
        assert_eq!(details.report, copy()["report"]);
        assert_eq!(
            (details.keys_left_out, details.reporter_left_out),
            (0, false)
        );
    }

    #[test]
    fn message_keys_the_reporter_and_unknown_fields_are_left_out() {
        let mut body = adding(copy(), "/report/evidence/0", "message_key", json!("a2V5"));
        body = adding(body, "/report", "reporter", json!("@alice:hs1.usir.test"));
        body = adding(body, "/report/evidence/1", "extra", json!(1));
        body = adding(body, "/report", "extra", json!({"x": 1}));
        let details = check(&body).expect("valid");
        assert_eq!(details.report, copy()["report"]);
        assert_eq!(
            (details.keys_left_out, details.reporter_left_out),
            (1, true)
        );
        let kept = details.report.to_string();
        assert!(!kept.contains("a2V5") && !kept.contains("@alice"));
    }

    #[test]
    fn copies_are_checked_field_by_field() {
        let bad = [
            (with(copy(), "/v", json!(0)), "copy_invalid"),
            (with(copy(), "/report", json!([])), "copy_invalid"),
            (
                with(
                    copy(),
                    "/report/report_id",
                    json!("r_BBBBBBBBBBBBBBBBBBBBBB"),
                ),
                "copy_other_report",
            ),
            (
                with(copy(), "/report/from_server", json!("hs9.usir.test")),
                "copy_other_report",
            ),
            (without(copy(), "/report", "created_ts"), "copy_created_ts"),
            (
                with(copy(), "/report/created_ts", json!(-1)),
                "copy_created_ts",
            ),
            (
                with(copy(), "/report/created_ts", json!(1.5)),
                "copy_created_ts",
            ),
            (
                with(
                    copy(),
                    "/report/target",
                    json!({"kind": "dm", "room_id": "!r:x", "user_id": "@c:x"}),
                ),
                "not_a_community",
            ),
            (with(copy(), "/report/target/kind", json!(1)), "copy_target"),
            (
                with(
                    copy(),
                    "/report/target/community/server_name",
                    json!("bad name"),
                ),
                "copy_target",
            ),
            (
                with(
                    copy(),
                    "/report/target/community/space_id",
                    json!("$not-a-room"),
                ),
                "copy_target",
            ),
            (
                with(copy(), "/report/reason", json!("Harassment")),
                "copy_reason",
            ),
            (
                with(copy(), "/report/comment", json!("长".repeat(1001))),
                "copy_comment",
            ),
            (with(copy(), "/report/listed", json!("yes")), "copy_listed"),
            (
                with(
                    copy(),
                    "/report/evidence",
                    json!(vec![json!({"type": "direct"}); 21]),
                ),
                "copy_evidence",
            ),
            (
                with(copy(), "/report/evidence/0/type", json!("photo")),
                "copy_evidence",
            ),
            (
                with(copy(), "/report/evidence/0/status", json!("maybe")),
                "copy_evidence",
            ),
            (
                with(copy(), "/report/evidence/0/status", json!("unverified")),
                "copy_evidence",
            ),
            (
                with(copy(), "/report/evidence/0/event_id", json!("a1")),
                "copy_evidence",
            ),
            (
                without(copy(), "/report/evidence/0", "room_id"),
                "copy_evidence",
            ),
            (
                with(copy(), "/report/evidence/0/sender", json!("bob")),
                "copy_evidence",
            ),
            (
                with(copy(), "/report/evidence/0/verified_by", json!("bad name")),
                "copy_evidence",
            ),
            (
                with(copy(), "/report/evidence/0/content", json!("text")),
                "copy_evidence",
            ),
            (
                with(copy(), "/report/evidence/0/event_type", json!("")),
                "copy_evidence",
            ),
            (
                with(copy(), "/report/evidence/1/failure", json!("Bad MAC")),
                "copy_evidence",
            ),
            (
                with(copy(), "/report/evidence/3/status", json!("verified")),
                "copy_evidence",
            ),
            (
                with(copy(), "/report/evidence/3/from", json!("someone")),
                "copy_evidence",
            ),
            (without(copy(), "/report/evidence/3", "ts"), "copy_evidence"),
            (
                with(
                    copy(),
                    "/report/evidence/3/content",
                    json!({"body": "长".repeat(4001)}),
                ),
                "copy_evidence",
            ),
        ];
        for (body, why) in bad {
            assert_eq!(check(&body), Err(why), "{body}");
        }
        assert_eq!(
            check_copy(b"not json", &announcement()),
            Err("copy_not_json")
        );
    }

    #[test]
    fn a_content_that_is_too_long_is_left_out_not_the_report() {
        // {"body":""} takes 11 bytes.
        for (length, kept) in [
            (MAX_CONTENT_BYTES - 11, true),
            (MAX_CONTENT_BYTES - 10, false),
        ] {
            let long = json!({"body": "x".repeat(length)});
            let body = with(copy(), "/report/evidence/0/content", long.clone());
            let details = check(&body).expect("valid");
            assert_eq!(details.evidence, 4);
            let content = details.report["evidence"][0].get("content");
            assert_eq!(content, kept.then_some(&long), "{length}");
        }
    }

    #[test]
    fn postgresql_gets_no_nul() {
        let odd = json!({"body": "a\0b", "\0": [{"k\0": ["\0"]}], "n": 1});
        let body = with(copy(), "/report/evidence/0/content", odd);
        let body = with(body, "/report/comment", json!("\0"));
        let details = check(&body).expect("valid");
        assert_eq!(
            details.report["evidence"][0]["content"],
            json!({"body": "a\u{fffd}b", "\u{fffd}": [{"k\u{fffd}": ["\u{fffd}"]}], "n": 1})
        );
        assert_eq!(details.report["comment"], json!("\u{fffd}"));
    }

    #[test]
    fn direct_messages_keep_only_their_body() {
        let body = with(
            copy(),
            "/report/evidence/3/content",
            json!({"body": "等着", "url": "mxc://x/y"}),
        );
        let details = check(&body).expect("valid");
        assert_eq!(
            details.report["evidence"][3]["content"],
            json!({"body": "等着"})
        );
    }
}
