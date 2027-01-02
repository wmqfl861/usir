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
//! Anyone can announce, in any server's name, and what a server hands over can be
//! large and slow to come. So every caller has a share of its own of what the
//! directory takes: of the announcements of a day, of the places where they wait and of
//! the size of the reports it keeps ([`crate::ratelimit`]). Refused servers cannot
//! announce at all.
//!
//! Tokens are held in memory only, until their pickup. The queue keeps the
//! details field by field as the contract has them: message keys, which the
//! copy for the directory never has, and anything else are left out. Nothing in
//! a copy names the reporter. The log has the directory's report IDs, counts
//! and fixed words only, never a server name, a token or content.

use std::collections::{HashMap, VecDeque};
use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use reqwest::StatusCode;
use serde::de::{Error as _, IgnoredAny, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::value::{RawValue, to_raw_value};
use serde_json::{Value, json};
use tokio::sync::{Notify, Semaphore, watch};
use tokio::task::JoinSet;

use crate::clock::{Clock, DAY_MS, HOUR_MS};
use crate::config::ReportsConfig;
use crate::discovery::Discovery;
use crate::fetch::{describe, endpoint_url};
use crate::ids;
use crate::net::BoxFuture;
use crate::ratelimit::{Caller, Place, Places, RateLimiter};
use crate::store::{Inserted, NewReport, Store};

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

/// `ReportId` of public-governance.yaml: `r_` and 22 base64url characters.
pub fn is_report_id(s: &str) -> bool {
    s.strip_prefix("r_")
        .is_some_and(|rest| rest.len() == 22 && ids::is_b64url(rest))
}

/// `PickupToken` of public-governance.yaml: 43 base64url characters.
pub fn is_pickup_token(s: &str) -> bool {
    ids::is_b64url_32(s)
}

/// `ReportReason` and the failure words: a lowercase word of up to 32 characters.
pub fn is_word(s: &str) -> bool {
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

fn is_ts(ts: i64) -> bool {
    (0..=MAX_TS).contains(&ts)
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
    let before = now_ms.saturating_sub(keep_days.saturating_mul(DAY_MS));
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
    let interval = Duration::from_millis(PURGE_INTERVAL_MS);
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
/// When an announcement that finds no place may be tried again.
const FULL_RETRY_MS: u64 = 60 * 1000;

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
                endpoint.connect_to.as_ref(),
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
#[derive(Debug, Clone)]
pub struct Details {
    /// The reported community.
    pub server_name: String,
    pub space_id: String,
    /// HandedOverReport with only the fields of the contract.
    pub report: Box<RawValue>,
    pub evidence: usize,
    /// Session keys left out: the copy for the directory should have none.
    pub keys_left_out: usize,
    /// Whether the copy named the reporter, which it never should.
    pub reporter_left_out: bool,
}

/// The body of a pickup.
///
/// Fields that the contract does not have are skipped, and what a message contains stays
/// text until [`content_to_keep`] takes it apart by itself: as values in memory, JSON made
/// for it needs a hundred times its size.
#[derive(Deserialize)]
struct Copy {
    v: i64,
    report: HandedOver,
}

/// `HandedOverReport` of the contract.
#[derive(Deserialize, Serialize)]
struct HandedOver {
    report_id: String,
    from_server: String,
    created_ts: i64,
    target: Target,
    reason: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    comment: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    listed: Option<bool>,
    #[serde(deserialize_with = "evidence_list")]
    evidence: Vec<Evidence>,
    #[serde(skip_serializing)]
    reporter: Option<IgnoredAny>,
}

/// `ReportTarget` of the contract, as far as the directory takes reports.
#[derive(Deserialize, Serialize)]
struct Target {
    kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    community: Option<Community>,
}

#[derive(Clone, Deserialize, Serialize)]
struct Community {
    server_name: String,
    space_id: String,
}

/// `EvidenceResult` of the contract.
#[derive(Default, Deserialize, Serialize)]
struct Evidence {
    r#type: String,
    status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    verified_by: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    room_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    event_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    sender: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    origin_server_ts: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    event_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    content: Option<Box<RawValue>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    failure: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    from: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    ts: Option<i64>,
    #[serde(skip_serializing)]
    message_key: Option<IgnoredAny>,
}

/// The evidence of a report, given up as soon as there is one entry too many: a long list
/// of short ones needs many times its size in memory too.
fn evidence_list<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<Evidence>, D::Error> {
    struct List;
    impl<'de> Visitor<'de> for List {
        type Value = Vec<Evidence>;

        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(f, "at most {MAX_EVIDENCE} entries")
        }

        fn visit_seq<A: SeqAccess<'de>>(self, mut entries: A) -> Result<Self::Value, A::Error> {
            let mut list = Vec::new();
            while let Some(entry) = entries.next_element()? {
                list.push(entry);
                if list.len() > MAX_EVIDENCE {
                    return Err(A::Error::invalid_length(list.len(), &self));
                }
            }
            Ok(list)
        }
    }
    deserializer.deserialize_seq(List)
}

/// Checks the body of a pickup field by field. The error is a fixed word.
pub fn check_copy(body: &[u8], a: &Announcement) -> Result<Details, &'static str> {
    let copy: Copy = serde_json::from_slice(body).map_err(|e| {
        if e.is_data() {
            "copy_invalid"
        } else {
            "copy_not_json"
        }
    })?;
    if copy.v < 1 {
        return Err("copy_invalid");
    }
    let mut report = copy.report;
    if report.report_id != a.report_id || report.from_server != a.from_server {
        return Err("copy_other_report");
    }
    if !is_ts(report.created_ts) {
        return Err("copy_created_ts");
    }
    if report.target.kind != "community" {
        return Err("not_a_community");
    }
    let community = report
        .target
        .community
        .clone()
        .filter(|c| ids::is_server_name(&c.server_name) && is_room_id(&c.space_id))
        .ok_or("copy_target")?;
    if !is_word(&report.reason) {
        return Err("copy_reason");
    }
    if let Some(comment) = &mut report.comment {
        if comment.chars().count() > MAX_COMMENT_CHARS {
            return Err("copy_comment");
        }
        replace_nul(comment);
    }
    let with_key = |e: &&Evidence| e.message_key.is_some();
    let keys_left_out = report.evidence.iter().filter(with_key).count();
    let evidence: Option<Vec<Evidence>> = std::mem::take(&mut report.evidence)
        .into_iter()
        .map(|item| evidence_to_keep(item, &a.from_server))
        .collect();
    report.evidence = evidence.ok_or("copy_evidence")?;
    Ok(Details {
        server_name: community.server_name,
        space_id: community.space_id,
        report: to_raw_value(&report).map_err(|_| "copy_invalid")?,
        evidence: report.evidence.len(),
        keys_left_out,
        reporter_left_out: report.reporter.is_some(),
    })
}

/// An entry with the fields of its type and never a message key; None for one that the
/// contract does not allow. The directory has no copy of any event, so whose check it was
/// is not for the reporting server to name: all of it is that server's word.
fn evidence_to_keep(item: Evidence, from_server: &str) -> Option<Evidence> {
    let kept = Evidence {
        r#type: item.r#type,
        status: item.status,
        ..Evidence::default()
    };
    match (kept.r#type.as_str(), kept.status.as_str()) {
        ("direct", "unverified") => {
            let content = match item.content {
                None => None,
                Some(content) => Some(direct_content(&content)?),
            };
            Some(Evidence {
                from: Some(item.from.filter(|f| f == "reported" || f == "reporter")?),
                ts: Some(item.ts.filter(|ts| is_ts(*ts))?),
                content,
                ..kept
            })
        }
        ("megolm" | "room", "verified" | "failed" | "not_found") => {
            let valid = item.room_id.as_deref().is_some_and(is_room_id)
                && item.event_id.as_deref().is_some_and(is_event_id)
                && item.verified_by.as_deref().is_none_or(ids::is_server_name)
                && item.sender.as_deref().is_none_or(is_user_id)
                && item.origin_server_ts.is_none_or(is_ts)
                && item.event_type.as_deref().is_none_or(is_event_type)
                && item.failure.as_deref().is_none_or(is_word)
                && item.content.as_deref().is_none_or(is_object);
            valid.then(|| Evidence {
                room_id: item.room_id,
                event_id: item.event_id,
                verified_by: Some(from_server.to_owned()),
                sender: item.sender.map(without_nul),
                origin_server_ts: item.origin_server_ts,
                event_type: item.event_type.map(without_nul),
                failure: item.failure,
                // One that the queue cannot keep is left out, not the report.
                content: item.content.as_deref().and_then(content_to_keep),
                ..kept
            })
        }
        _ => None,
    }
}

/// The content of a direct message has its body and nothing else.
fn direct_content(content: &RawValue) -> Option<Box<RawValue>> {
    #[derive(Deserialize, Serialize)]
    struct Body {
        body: String,
    }
    let mut content: Body = serde_json::from_str(content.get()).ok()?;
    if content.body.chars().count() > MAX_DIRECT_BODY_CHARS {
        return None;
    }
    replace_nul(&mut content.body);
    to_raw_value(&content).ok()
}

/// The content of an event as compact JSON that PostgreSQL keeps; None when it is too
/// long or cannot be read.
fn content_to_keep(content: &RawValue) -> Option<Box<RawValue>> {
    // Compact JSON has as many of these, so that a content with more of them is too long.
    // Any other has few enough values to be taken apart, which needs 45 MB at most.
    let structure = |b: &u8| b",:[]{}".contains(b);
    if content.get().bytes().filter(structure).count() > MAX_CONTENT_BYTES {
        return None;
    }
    let mut value: Value = serde_json::from_str(content.get()).ok()?;
    replace_nul_in(&mut value);
    let kept = value.to_string();
    if kept.len() > MAX_CONTENT_BYTES {
        return None;
    }
    RawValue::from_string(kept).ok()
}

fn is_object(content: &RawValue) -> bool {
    content.get().starts_with('{')
}

fn is_event_type(s: &str) -> bool {
    (1..=MAX_ID_LEN).contains(&s.chars().count())
}

/// U+FFFD for every U+0000: PostgreSQL keeps none in JSON, and the sender of a
/// message chose what is in it.
fn replace_nul(text: &mut String) {
    if text.contains('\0') {
        *text = text.replace('\0', "\u{fffd}");
    }
}

fn without_nul(mut text: String) -> String {
    replace_nul(&mut text);
    text
}

/// [`replace_nul`] in all strings and names. `serde_json` read `value`, so it is at most
/// 128 levels deep.
fn replace_nul_in(value: &mut Value) {
    match value {
        Value::String(text) => replace_nul(text),
        Value::Array(items) => items.iter_mut().for_each(replace_nul_in),
        Value::Object(map) => {
            if map.keys().any(|key| key.contains('\0')) {
                *map = std::mem::take(map)
                    .into_iter()
                    .map(|(key, value)| (without_nul(key), value))
                    .collect();
            }
            map.values_mut().for_each(replace_nul_in);
        }
        _ => {}
    }
}

/// What became of an announcement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Announced {
    /// Waiting for its pickup.
    Queued,
    /// The queue has the report already; nothing to fetch.
    Known,
    /// The directory takes nothing from this server.
    ServerRejected,
    /// Too many are waiting, or the caller or the server had its share: again after so
    /// many milliseconds.
    Later(u64),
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

/// An announcement that waits: the newest token for it, and the place it takes.
struct Entry {
    token: String,
    place: Place,
}

/// Announcements waiting for their pickup, oldest first.
#[derive(Default)]
struct Waiting {
    order: VecDeque<Key>,
    entries: HashMap<Key, Entry>,
}

struct Inner {
    store: Store,
    source: Arc<dyn ReportSource>,
    clock: Arc<dyn Clock>,
    waiting: Mutex<Waiting>,
    notify: Notify,
    /// The places of the announcements that wait or are being picked up.
    places: Arc<Places>,
    by_caller: RateLimiter,
    by_server: RateLimiter,
    /// How much of a caller's reports is kept.
    bytes_by_caller: RateLimiter,
    concurrency: usize,
    pickup_timeout: Duration,
    /// Copies are taken apart and stored one at a time: even so, one made for it needs
    /// several times its size in memory.
    keeping: tokio::sync::Mutex<()>,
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
        let limiter =
            |amount: u64, period_ms: i64| RateLimiter::new(amount, period_ms, Arc::clone(&clock));
        Inbox(Arc::new(Inner {
            waiting: Mutex::new(Waiting::default()),
            notify: Notify::new(),
            places: Places::new(config.waiting_max, config.waiting_per_caller),
            by_caller: limiter(config.per_caller_per_day.into(), DAY_MS),
            by_server: limiter(config.per_server_per_hour.into(), HOUR_MS),
            bytes_by_caller: limiter(config.bytes_per_caller_per_day, DAY_MS),
            concurrency: config.concurrency,
            pickup_timeout: Duration::from_millis(config.pickup_timeout_ms),
            keeping: tokio::sync::Mutex::new(()),
            store,
            source,
            clock,
        }))
    }

    fn waiting(&self) -> MutexGuard<'_, Waiting> {
        self.0.waiting.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Takes an announcement from `caller`, None for one without limits of its own. A
    /// newer announcement of one that is waiting brings the token that works now. Only
    /// one that is new and finds a place counts towards the limits, so that a server
    /// which has to ask again loses nothing by it.
    pub async fn announce(
        &self,
        a: Announcement,
        caller: Option<Caller>,
    ) -> Result<Announced, sqlx::Error> {
        let store = &self.0.store;
        if store.is_refused(&a.from_server).await? {
            return Ok(Announced::ServerRejected);
        }
        let key = (a.from_server.clone(), a.report_id.clone());
        if let Some(entry) = self.waiting().entries.get_mut(&key) {
            entry.token = a.pickup_token;
            return Ok(Announced::Queued);
        }
        if store.has_report(&a.from_server, &a.report_id).await? {
            return Ok(Announced::Known);
        }
        {
            let mut waiting = self.waiting();
            if let Some(entry) = waiting.entries.get_mut(&key) {
                entry.token = a.pickup_token;
                return Ok(Announced::Queued);
            }
            let Some(place) = self.0.places.take(caller) else {
                return Ok(Announced::Later(FULL_RETRY_MS));
            };
            if let Err(retry_after_ms) = self.within_limits(caller, &a.from_server) {
                return Ok(Announced::Later(retry_after_ms));
            }
            waiting.order.push_back(key.clone());
            let token = a.pickup_token;
            waiting.entries.insert(key, Entry { token, place });
        }
        self.0.notify.notify_one();
        Ok(Announced::Queued)
    }

    fn within_limits(&self, caller: Option<Caller>, from_server: &str) -> Result<(), u64> {
        if let Some(caller) = caller {
            self.0.bytes_by_caller.has_left(caller)?;
            self.0.by_caller.check(caller)?;
        }
        self.0.by_server.check_name(from_server)
    }

    /// Announcements waiting now.
    pub fn waiting_count(&self) -> usize {
        self.waiting().order.len()
    }

    fn next(&self) -> Option<(Announcement, Place)> {
        let mut waiting = self.waiting();
        while let Some(key) = waiting.order.pop_front() {
            if let Some(Entry { token, place }) = waiting.entries.remove(&key) {
                let announcement = Announcement {
                    from_server: key.0,
                    report_id: key.1,
                    pickup_token: token,
                };
                return Some((announcement, place));
            }
        }
        None
    }

    /// Picks up everything waiting now, `concurrency` at a time, and returns
    /// what each came to, in no particular order.
    pub async fn process_waiting(&self) -> Vec<Taken> {
        let permits = Arc::new(Semaphore::new(self.0.concurrency));
        let mut tasks = JoinSet::new();
        while let Some((a, place)) = self.next() {
            let Ok(permit) = Arc::clone(&permits).acquire_owned().await else {
                break;
            };
            let inbox = self.clone();
            tasks.spawn(async move {
                let _permit = permit;
                inbox.take(a, place).await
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
                Some((a, place)) => {
                    if self.waiting_count() > 0 {
                        // One wakeup was stored for several announcements.
                        self.0.notify.notify_one();
                    }
                    self.take(a, place).await;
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

    /// Picks one report up, checks it and puts it into the queue. The announcement
    /// keeps its place until then.
    async fn take(&self, a: Announcement, place: Place) -> Taken {
        let pickup = tokio::time::timeout(self.0.pickup_timeout, self.0.source.pickup(&a));
        match pickup
            .await
            .unwrap_or_else(|_| PickupOutcome::Unreachable("timeout".into()))
        {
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
            PickupOutcome::Copy(body) => self.keep(&a, &body, place.caller()).await,
        }
    }

    async fn keep(&self, a: &Announcement, body: &[u8], caller: Option<Caller>) -> Taken {
        let _turn = self.0.keeping.lock().await;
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
            Ok(Inserted::Kept) => {}
            Ok(Inserted::Known) => return Taken::Dropped("known"),
            Ok(Inserted::ServerRejected) => return Taken::Dropped("server_rejected"),
            Err(e) => {
                tracing::warn!(error = %e, "storing a report failed");
                return Taken::Dropped("database");
            }
        }
        if let Some(caller) = caller {
            let bytes = details.report.get().len() as u64;
            self.0.bytes_by_caller.charge(caller, bytes);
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
                {"type": "megolm", "status": "failed", "failure": "bad_mac", "verified_by": "hs1.usir.test",
                 "room_id": "!chat:hs2.usir.test", "event_id": "$a0"},
                {"type": "room", "status": "not_found", "verified_by": "hs1.usir.test",
                 "room_id": "!chat:hs2.usir.test", "event_id": "$gone"},
                {"type": "direct", "status": "unverified", "from": "reported", "ts": 5, "content": {"body": "等着"}},
            ],
        }})
    }

    fn check(body: &Value) -> Result<Details, &'static str> {
        check_copy(body.to_string().as_bytes(), &announcement())
    }

    fn kept(details: &Details) -> Value {
        serde_json::from_str(details.report.get()).expect("JSON")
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
    fn ids_have_the_characters_of_their_kind() {
        let long = |sigil: char, len: usize| format!("{sigil}{}", "a".repeat(len - 1));
        for (id, room, event) in [
            (SPACE, true, false),
            ("!chat:hs2.usir.test", true, false),
            ("$a._~+/=:-1", false, true),
            ("!", false, false),
            ("$", false, false),
            ("chat:hs2.usir.test", false, false),
            ("!群:hs2.usir.test", false, false),
            ("$a b", false, false),
            ("$a\0", false, false),
            ("!$a", false, false),
            (&long('!', 255), true, false),
            (&long('$', 255), false, true),
            (&long('!', 256), false, false),
            (&long('$', 256), false, false),
        ] {
            assert_eq!((is_room_id(id), is_event_id(id)), (room, event), "{id:?}");
        }
        assert!(is_directory_report_id(&new_report_id()));
        assert!(is_directory_report_id("dr_AAAAAAAAAAAA-_AAAAAA09"));
        for id in [
            "dr_",
            "dr_AAAAAAAAAAAAAAAAAAAAA",
            "dr_AAAAAAAAAAAAAAAAAAAAAAA",
            "dr_AAAAAAAAAAAAAAAAAAAAA.",
            "dr_AAAAAAAAAAAAAAAAAAAAA\0",
            REPORT,
        ] {
            assert!(!is_directory_report_id(id), "{id:?}");
        }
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
        assert_eq!(kept(&details), copy()["report"]);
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
        assert_eq!(kept(&details), copy()["report"]);
        assert_eq!(
            (details.keys_left_out, details.reporter_left_out),
            (1, true)
        );
        let text = details.report.get();
        assert!(!text.contains("a2V5") && !text.contains("@alice"));
    }

    #[test]
    fn every_check_is_the_word_of_the_reporting_server() {
        // It may name another server, this directory even, or nobody.
        for (index, name) in ["hs2.usir.test", "directory.usir.test"].iter().enumerate() {
            let pointer = format!("/report/evidence/{index}/verified_by");
            let details = check(&with(copy(), &pointer, json!(name))).expect("valid");
            assert_eq!(kept(&details), copy()["report"]);
        }
        let details = check(&without(copy(), "/report/evidence/2", "verified_by"));
        assert_eq!(kept(&details.expect("valid")), copy()["report"]);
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
            (without(copy(), "/report", "created_ts"), "copy_invalid"),
            (
                with(copy(), "/report/created_ts", json!(-1)),
                "copy_created_ts",
            ),
            (
                with(copy(), "/report/created_ts", json!(1.5)),
                "copy_invalid",
            ),
            (
                with(
                    copy(),
                    "/report/target",
                    json!({"kind": "dm", "room_id": "!r:x", "user_id": "@c:x"}),
                ),
                "not_a_community",
            ),
            (
                with(copy(), "/report/target/kind", json!(1)),
                "copy_invalid",
            ),
            (
                without(copy(), "/report/target", "community"),
                "copy_target",
            ),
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
            (with(copy(), "/report/listed", json!("yes")), "copy_invalid"),
            (
                with(
                    copy(),
                    "/report/evidence",
                    json!(vec![copy()["report"]["evidence"][0].clone(); 21]),
                ),
                "copy_invalid",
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
            assert_eq!(check(&body).err(), Some(why), "{body}");
        }
        let whole = copy().to_string();
        let twice = whole.replacen('{', "{\"v\":1,", 1);
        for (text, why) in [
            ("not json", "copy_not_json"),
            ("[1]", "copy_invalid"),
            (whole.trim_end_matches('}'), "copy_not_json"),
            (&twice, "copy_invalid"),
        ] {
            let checked = check_copy(text.as_bytes(), &announcement());
            assert_eq!(checked.err(), Some(why), "{text}");
        }
    }

    /// The first content of the evidence after a check of the whole copy, with `text`
    /// for it as a server may write it.
    fn first_content(text: &str) -> Option<Value> {
        let marked = with(copy(), "/report/evidence/0/content", json!({"mark": 1}));
        let body = marked.to_string().replace("{\"mark\":1}", text);
        assert!(body.contains(text));
        let details = check_copy(body.as_bytes(), &announcement()).expect("valid");
        assert_eq!(details.evidence, 4);
        kept(&details)["evidence"][0].get("content").cloned()
    }

    #[test]
    fn a_content_that_is_too_long_is_left_out_not_the_report() {
        // As compact JSON, whatever it is made of and however it was written.
        let longest = |unit: &str| {
            let count = (MAX_CONTENT_BYTES - r#"{"a":[]}"#.len() + 1) / (unit.len() + 1);
            format!(r#"{{"a":[{}]}}"#, vec![unit; count].join(","))
        };
        for unit in ["0", "[]", r#"{"":0}"#, "\"\\\"\"", "\",,,\""] {
            let text = longest(unit);
            let room = MAX_CONTENT_BYTES - text.len();
            assert!(room <= unit.len(), "{unit}");
            assert_eq!(
                first_content(&text),
                Some(serde_json::from_str(&text).expect("JSON")),
                "{unit}"
            );
            let longer = text.replacen("[", &format!("[{unit},"), 1);
            assert_eq!(first_content(&longer), None, "{unit}");
        }
        // {"body":""} takes 11 bytes.
        for (length, fits) in [
            (MAX_CONTENT_BYTES - 11, true),
            (MAX_CONTENT_BYTES - 10, false),
        ] {
            for written in ["x", "\\u0078", "\\u002c"] {
                let text = format!(r#"{{ "body" : "{}" }}"#, written.repeat(length));
                let content = first_content(&text);
                assert_eq!(content.is_some(), fits, "{written} {length}");
            }
        }
    }

    #[test]
    fn a_content_that_cannot_be_read_is_left_out_not_the_report() {
        let deep = format!(r#"{{"a":{}{}}}"#, "[".repeat(200), "]".repeat(200));
        for text in [r#"{"body":"\ud800"}"#, r#"{"n":1e999}"#, &deep] {
            assert_eq!(first_content(text), None, "{text}");
        }
    }

    #[test]
    fn postgresql_gets_no_nul() {
        let odd = json!({"body": "a\0b", "\0": [{"k\0": ["\0"]}], "n": 1});
        let body = with(copy(), "/report/evidence/0/content", odd);
        let body = with(body, "/report/comment", json!("\0"));
        let body = with(
            body,
            "/report/evidence/0/sender",
            json!("@b\0b:hs2.usir.test"),
        );
        let body = with(body, "/report/evidence/0/event_type", json!("t\0"));
        let body = with(body, "/report/evidence/3/content/body", json!("\0"));
        let details = check(&body).expect("valid");
        let report = kept(&details);
        let first = &report["evidence"][0];
        assert_eq!(
            first["content"],
            json!({"body": "a\u{fffd}b", "\u{fffd}": [{"k\u{fffd}": ["\u{fffd}"]}], "n": 1})
        );
        assert_eq!(first["sender"], json!("@b\u{fffd}b:hs2.usir.test"));
        assert_eq!(first["event_type"], json!("t\u{fffd}"));
        assert_eq!(report["evidence"][3]["content"]["body"], json!("\u{fffd}"));
        assert_eq!(report["comment"], json!("\u{fffd}"));
        assert!(!details.report.get().contains("\\u0000"));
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
            kept(&details)["evidence"][3]["content"],
            json!({"body": "等着"})
        );
    }
}
