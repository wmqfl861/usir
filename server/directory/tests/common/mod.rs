// SPDX-License-Identifier: AGPL-3.0-only

//! Test harness: a throwaway PostgreSQL database per test, fake homeservers
//! that serve listings and hand reports over, and a directory wired to them
//! with a manual clock.
//!
//! The database comes from USIR_DIRECTORY_TEST_DATABASE_URL, a PostgreSQL
//! URL whose user may create databases. Every test creates its own database
//! next to it and drops it at the end.

#![allow(dead_code)]

use std::collections::{BTreeMap, HashMap};
use std::net::{IpAddr, SocketAddr};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Router;
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use serde_json::{Value, json};
use tokio::sync::watch;
use tokio::task::JoinHandle;
use url::Url;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ed25519_dalek::{Signer, SigningKey};
use sha2::{Digest, Sha256};
use usir_directory::admin::ASSERTION_CTX;
use usir_directory::api::{self, AppState};
use usir_directory::canonical;
use usir_directory::clock::{Clock, ManualClock};
use usir_directory::config::Config;
use usir_directory::discovery::{Discovery, HttpsWellKnown};
use usir_directory::event::room_id_of_create_event;
use usir_directory::fetch::ListingFetcher;
use usir_directory::net::{Dns, HttpFetcher, StaticDns};
use usir_directory::reports::{Inbox, ReportFetcher, Taken};
use usir_directory::store::{Operator, Store};
use usir_directory::worker::Worker;

/// 2025-12-16, so that timestamps look real.
pub const START_MS: i64 = 1_765_900_000_000;
pub const HOUR_MS: i64 = 60 * 60 * 1000;
pub const DAY_MS: i64 = 24 * HOUR_MS;

pub struct TestDb {
    admin_url: String,
    name: String,
    pub url: String,
}

impl TestDb {
    pub async fn new() -> TestDb {
        let admin_url = std::env::var("USIR_DIRECTORY_TEST_DATABASE_URL").expect(
            "USIR_DIRECTORY_TEST_DATABASE_URL must point to a PostgreSQL database whose user may create \
             databases, e.g. postgres://directory@127.0.0.1:55432/directory (see server/directory/README.md)",
        );
        let mut suffix = [0u8; 6];
        rand::fill(&mut suffix[..]);
        let name = format!(
            "dirtest_{}",
            suffix
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<String>()
        );
        let admin = sqlx::PgPool::connect(&admin_url)
            .await
            .expect("connect to the test database server");
        sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
            "CREATE DATABASE {name} ENCODING 'UTF8' TEMPLATE template0"
        )))
        .execute(&admin)
        .await
        .expect("create test database");
        admin.close().await;
        let mut url = Url::parse(&admin_url).expect("database URL");
        url.set_path(&format!("/{name}"));
        TestDb {
            admin_url,
            name,
            url: url.to_string(),
        }
    }

    pub async fn drop_database(self) {
        let admin = sqlx::PgPool::connect(&self.admin_url)
            .await
            .expect("connect");
        let _ = sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
            "DROP DATABASE IF EXISTS {} WITH (FORCE)",
            self.name
        )))
        .execute(&admin)
        .await;
        admin.close().await;
    }
}

/// How a fake homeserver answers for one space.
#[derive(Clone)]
pub enum Answer {
    /// Nothing until the gate opens, then the other answer.
    Held(Gate, Box<Answer>),
    Json(Value),
    /// As Synapse writes JSON: characters other than ASCII as `\u` escapes.
    Escaped(Value),
    Status(u16),
    Slow(Duration, Value),
    Bytes(usize),
}

/// Holds [`Answer::Held`] back until it is opened.
#[derive(Clone)]
pub struct Gate(Arc<watch::Sender<bool>>);

impl Gate {
    pub fn closed() -> Gate {
        Gate(Arc::new(watch::channel(false).0))
    }

    pub fn open(&self) {
        self.0.send_replace(true);
    }

    pub fn hold(&self, answer: Answer) -> Answer {
        Answer::Held(self.clone(), Box::new(answer))
    }
}

/// Waits until `check` holds, and fails after ten seconds.
pub async fn eventually(what: &str, mut check: impl AsyncFnMut() -> bool) {
    for _ in 0..500 {
        if check().await {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("not within ten seconds: {what}");
}

#[derive(Default)]
struct FakeState {
    answers: Mutex<HashMap<String, Answer>>,
    /// Answer of `/version`; `None` shows the module with the feature listing.
    version: Mutex<Option<Answer>>,
    down: Mutex<bool>,
    /// Listings it still serves before it says that it is asked too often.
    allowance: Mutex<Option<usize>>,
    turned_away: AtomicUsize,
    /// The space IDs whose listing was asked for.
    asked: Mutex<Vec<String>>,
    version_requests: AtomicUsize,
    /// Report ID → its pickup token and what the pickup answers, once.
    reports: Mutex<HashMap<String, (String, Answer)>>,
    /// The request URI and body of every pickup.
    pickups: Mutex<Vec<(String, Value)>>,
}

/// A homeserver that only serves `GET /_usir/public/v1/version`,
/// `GET /_usir/public/v1/listing/{space_id}` and the pickup of reports,
/// `POST /_usir/public/v1/reports/{report_id}/pickup`.
pub struct FakeHomeserver {
    pub server_name: String,
    pub addr: SocketAddr,
    state: Arc<FakeState>,
}

async fn version(State(state): State<Arc<FakeState>>) -> Response {
    state.version_requests.fetch_add(1, Ordering::SeqCst);
    if *state.down.lock().expect("lock") {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    let answer = state.version.lock().expect("lock").clone();
    match answer {
        None => axum::Json(json!({
            "v": 1,
            "module_version": "0.1.0",
            "features": ["listing", "reports", "join_info"],
        }))
        .into_response(),
        Some(answer) => respond(answer).await,
    }
}

async fn listing(State(state): State<Arc<FakeState>>, Path(space_id): Path<String>) -> Response {
    state.asked.lock().expect("lock").push(space_id.clone());
    if *state.down.lock().expect("lock") {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    if let Some(left) = state.allowance.lock().expect("lock").as_mut() {
        if *left == 0 {
            state.turned_away.fetch_add(1, Ordering::SeqCst);
            return StatusCode::TOO_MANY_REQUESTS.into_response();
        }
        *left -= 1;
    }
    let answer = state.answers.lock().expect("lock").get(&space_id).cloned();
    match answer {
        None => (
            StatusCode::NOT_FOUND,
            axum::Json(json!({"errcode": "USIR_DIRECTORY_NOT_LISTED", "error": "not listed"})),
        )
            .into_response(),
        Some(answer) => respond(answer).await,
    }
}

/// A pickup works once, with the token of the report; anything else is 403.
async fn pickup(
    State(state): State<Arc<FakeState>>,
    Path(report_id): Path<String>,
    uri: Uri,
    body: Bytes,
) -> Response {
    let body: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    state
        .pickups
        .lock()
        .expect("lock")
        .push((uri.to_string(), body.clone()));
    if *state.down.lock().expect("lock") {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    let token = body.get("pickup_token").and_then(Value::as_str);
    let answer = {
        let mut reports = state.reports.lock().expect("lock");
        match reports.get(&report_id) {
            Some((t, _)) if Some(t.as_str()) == token => reports.remove(&report_id).map(|r| r.1),
            _ => None,
        }
    };
    match answer {
        Some(answer) => respond(answer).await,
        None => (
            StatusCode::FORBIDDEN,
            axum::Json(json!({
                "errcode": "USIR_GOVERNANCE_PICKUP_TOKEN_INVALID",
                "error": "The pickup token is not valid",
            })),
        )
            .into_response(),
    }
}

async fn respond(answer: Answer) -> Response {
    match answer {
        Answer::Held(gate, then) => {
            let _ = gate.0.subscribe().wait_for(|open| *open).await;
            Box::pin(respond(*then)).await
        }
        Answer::Json(v) => axum::Json(v).into_response(),
        Answer::Escaped(v) => {
            let json = [("content-type", "application/json")];
            (json, escaped(&v)).into_response()
        }
        Answer::Status(code) => StatusCode::from_u16(code).expect("status").into_response(),
        Answer::Slow(delay, v) => {
            tokio::time::sleep(delay).await;
            axum::Json(v).into_response()
        }
        Answer::Bytes(n) => {
            let mut body = String::from("{\"v\":1,\"pad\":\"");
            body.push_str(&"x".repeat(n));
            body.push_str("\"}");
            ([("content-type", "application/json")], body).into_response()
        }
    }
}

impl FakeHomeserver {
    pub async fn start(server_name: &str) -> FakeHomeserver {
        let state = Arc::new(FakeState::default());
        let app = Router::new()
            .route("/_usir/public/v1/version", get(version))
            .route("/_usir/public/v1/listing/{space_id}", get(listing))
            .route("/_usir/public/v1/reports/{report_id}/pickup", post(pickup))
            .with_state(Arc::clone(&state));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let addr = listener.local_addr().expect("addr");
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        FakeHomeserver {
            server_name: server_name.to_owned(),
            addr,
            state,
        }
    }

    pub fn base_url(&self) -> String {
        format!("http://{}", self.addr)
    }

    pub fn answer(&self, space_id: &str, answer: Answer) {
        self.state
            .answers
            .lock()
            .expect("lock")
            .insert(space_id.to_owned(), answer);
    }

    pub fn unlist(&self, space_id: &str) {
        self.state.answers.lock().expect("lock").remove(space_id);
    }

    pub fn set_down(&self, down: bool) {
        *self.state.down.lock().expect("lock") = down;
    }

    /// Answers `more` further requests of listings, then 429.
    pub fn allow(&self, more: usize) {
        *self
            .state
            .allowance
            .lock()
            .expect("lock")
            .get_or_insert_default() += more;
    }

    /// Requests of listings that got a 429 for it.
    pub fn turned_away(&self) -> usize {
        self.state.turned_away.load(Ordering::SeqCst)
    }

    /// The space ID of every request of a listing so far.
    pub fn asked(&self) -> Vec<String> {
        self.state.asked.lock().expect("lock").clone()
    }

    /// Requests of listings.
    pub fn requests(&self) -> usize {
        self.state.asked.lock().expect("lock").len()
    }

    /// Requests of `/version`.
    pub fn version_requests(&self) -> usize {
        self.state.version_requests.load(Ordering::SeqCst)
    }

    /// How `/version` answers from now on; `None` shows the module again.
    pub fn set_version(&self, answer: Option<Answer>) {
        *self.state.version.lock().expect("lock") = answer;
    }

    /// Makes a report that a pickup with `token` takes once, answering `answer`.
    pub fn offer(&self, report_id: &str, token: &str, answer: Answer) {
        self.state
            .reports
            .lock()
            .expect("lock")
            .insert(report_id.to_owned(), (token.to_owned(), answer));
    }

    /// The request URI and body of every pickup so far.
    pub fn pickups(&self) -> Vec<(String, Value)> {
        self.state.pickups.lock().expect("lock").clone()
    }

    /// Lists a community: serves its card and create event.
    pub fn list(&self, space: &Space, card: Value) {
        self.answer(&space.id, listed(space, card));
    }

    /// [`FakeHomeserver::list`] of a server that can show that a submission is its own:
    /// its listing has this as the hash of its secret, see [`ask`].
    pub fn list_asking(&self, space: &Space, card: Value, ask_sha256: &str) {
        self.answer(
            &space.id,
            Answer::Json(json!({
                "v": 1,
                "card": card,
                "create_event": space.create_event,
                "ask_sha256": ask_sha256,
            })),
        );
    }
}

/// The secret of a server for one of its communities, and its hash, both as the
/// contracts write them.
pub fn ask(seed: u8) -> (String, String) {
    let ask = URL_SAFE_NO_PAD.encode([seed; 32]);
    let hash = URL_SAFE_NO_PAD.encode(Sha256::digest(ask.as_bytes()));
    (ask, hash)
}

/// The answer for a listed community.
pub fn listed(space: &Space, card: Value) -> Answer {
    Answer::Json(json!({"v": 1, "card": card, "create_event": space.create_event}))
}

/// A space and its create event.
#[derive(Clone)]
pub struct Space {
    pub server_name: String,
    pub id: String,
    pub create_event: Value,
}

/// A room version 12 space created on `server_name` by its service account
/// and an owner; `seed` makes the ID unique.
pub fn space(server_name: &str, seed: i64) -> Space {
    let create_event = json!({
        "auth_events": [],
        "prev_events": [],
        "type": "m.room.create",
        "state_key": "",
        "sender": format!("@usir-service:{server_name}"),
        "content": {
            "room_version": "12",
            "type": "m.space",
            "additional_creators": [format!("@owner-{seed}:{server_name}")],
        },
        "depth": 1,
        "origin_server_ts": START_MS + seed,
        "hashes": {"sha256": "NAsrkOYSr2kF4X3ESi1Ea5oOFw4pR3GYtMeXEoqgbtg"},
        "signatures": {server_name: {"ed25519:a_abcd": "c2lnbmF0dXJl"}},
    });
    let id = room_id_of_create_event(create_event.as_object().expect("object")).expect("canonical");
    Space {
        server_name: server_name.to_owned(),
        id,
        create_event,
    }
}

pub fn card(
    space: &Space,
    name: &str,
    description: &str,
    category: &str,
    tags: &[&str],
    members: i64,
) -> Value {
    json!({
        "server_name": space.server_name,
        "space_id": space.id,
        "name": name,
        "description": description,
        "category": category,
        "tags": tags,
        "lang": "zh-Hans",
        "join_mode": "open",
        "member_count": members,
        "updated_ts": START_MS,
    })
}

/// Configuration of a directory behind one proxy, which tells it the callers.
pub const BEHIND_PROXY: &str = "[server]\ntrusted_proxy_hops = 1\n";

/// A running directory with a manual clock.
pub struct TestDirectory {
    pub db: Option<TestDb>,
    pub store: Store,
    pub worker: Worker,
    /// The announced reports; tests run their pickups with `pick_up`.
    pub inbox: Inbox,
    pub clock: ManualClock,
    pub base: String,
    client: reqwest::Client,
}

pub struct Options {
    /// Server name → fake homeserver URL, bypassing discovery.
    pub static_hosts: Vec<(String, String)>,
    pub allow_private: bool,
    pub dns: StaticDns,
    pub config: String,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            static_hosts: Vec::new(),
            allow_private: true,
            dns: StaticDns::default(),
            config: String::new(),
        }
    }
}

/// The answer to a submission whose pull came to `result`.
pub fn result(result: &str) -> (u16, Value) {
    (202, json!({"v": 1, "result": result}))
}

impl TestDirectory {
    pub async fn start(options: Options) -> TestDirectory {
        let db = TestDb::new().await;
        let mut text = format!("[database]\nurl = \"{}\"\n", db.url);
        text.push_str(&options.config);
        let mut config = Config::from_toml(&text).expect("test config");
        config.fetch.allow_private_addresses = options.allow_private;
        let clock = ManualClock::new(START_MS);
        let clock_arc: Arc<dyn Clock> = Arc::new(clock.clone());
        let store = Store::connect(&config.database.url, 5)
            .await
            .expect("connect");
        store.migrate(START_MS).await.expect("migrate");
        let dns: Arc<dyn Dns> = Arc::new(options.dns);
        let fetcher = HttpFetcher::new(&config.fetch, dns).expect("fetcher");
        let mut hosts = BTreeMap::new();
        for (name, base) in options.static_hosts {
            hosts.insert(name, Url::parse(&base).expect("url"));
        }
        let well_known = Arc::new(HttpsWellKnown(fetcher.clone()));
        let discovery = Arc::new(
            Discovery::new(fetcher, well_known, hosts, Arc::clone(&clock_arc))
                .with_own_server(config.fetch.own_server.clone()),
        );
        let inbox = Inbox::new(
            store.clone(),
            Arc::new(ReportFetcher::new(
                Arc::clone(&discovery),
                config.reports.max_copy_bytes,
            )),
            Arc::clone(&clock_arc),
            &config.reports,
        );
        let worker = Worker::new(
            store.clone(),
            Arc::new(ListingFetcher::new(discovery, Arc::clone(&clock_arc))),
            Arc::clone(&clock_arc),
            config.recheck.clone(),
        );
        let state = AppState::new(
            &config,
            store.clone(),
            worker.clone(),
            inbox.clone(),
            clock_arc,
        );
        let app = api::router(state).into_make_service_with_connect_info::<SocketAddr>();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let addr = listener.local_addr().expect("addr");
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        let client = reqwest::Client::builder()
            .no_proxy()
            .build()
            .expect("client");
        TestDirectory {
            db: Some(db),
            store,
            worker,
            inbox,
            clock,
            base: format!("http://{addr}"),
            client,
        }
    }

    pub async fn with_homeservers(homeservers: &[&FakeHomeserver], config: &str) -> TestDirectory {
        let static_hosts = homeservers
            .iter()
            .map(|h| (h.server_name.clone(), h.base_url()))
            .collect();
        TestDirectory::start(Options {
            static_hosts,
            config: config.to_owned(),
            ..Options::default()
        })
        .await
    }

    pub async fn finish(mut self) {
        self.store.pool().close().await;
        if let Some(db) = self.db.take() {
            db.drop_database().await;
        }
    }

    /// `POST /v1/submit`; returns the status and the JSON body ([`result`] in a 202).
    pub async fn submit(&self, server_name: &str, space_id: &str) -> (u16, Value) {
        let body = json!({"v": 1, "server_name": server_name, "space_id": space_id});
        self.post("/v1/submit", body).await
    }

    /// [`TestDirectory::submit`] with the secret of the server that asks.
    pub async fn submit_asking(
        &self,
        server_name: &str,
        space_id: &str,
        ask: &str,
    ) -> (u16, Value) {
        let body = json!({"v": 1, "server_name": server_name, "space_id": space_id, "ask": ask});
        self.post("/v1/submit", body).await
    }

    /// `POST /v1/reports`; returns the status and the JSON body.
    pub async fn announce(&self, from_server: &str, report_id: &str, token: &str) -> (u16, Value) {
        let body = json!({
            "v": 1,
            "from_server": from_server,
            "report_id": report_id,
            "pickup_token": token,
        });
        self.post("/v1/reports", body).await
    }

    /// `POST` from a caller at `ip`, as the proxy in front reports it: only with
    /// [`BEHIND_PROXY`].
    pub async fn post_from(&self, ip: &str, path: &str, body: Value) -> (u16, Value) {
        let headers = [("x-forwarded-for", ip)];
        let (status, body, _) = self.request("POST", path, &headers, Some(body)).await;
        (status, body)
    }

    /// [`TestDirectory::submit`] from a caller at `ip`.
    pub async fn submit_from(&self, ip: &str, server_name: &str, space_id: &str) -> (u16, Value) {
        let body = json!({"v": 1, "server_name": server_name, "space_id": space_id});
        self.post_from(ip, "/v1/submit", body).await
    }

    /// [`TestDirectory::submit_from`] without waiting for the answer, which comes once the
    /// pull is done. For a pull that the test holds up.
    pub fn submitting(&self, ip: &str, server_name: &str, space_id: &str) -> JoinHandle<u16> {
        let body = json!({"v": 1, "server_name": server_name, "space_id": space_id});
        let request = self
            .client
            .post(format!("{}/v1/submit", self.base))
            .header("x-forwarded-for", ip)
            .header("content-type", "application/json")
            .body(serde_json::to_vec(&body).expect("json"));
        tokio::spawn(async move { request.send().await.expect("request").status().as_u16() })
    }

    /// Announces the report `seed` of `from_server` from a caller at `ip`.
    pub async fn announce_from(&self, ip: &str, from_server: &str, seed: u8) -> (u16, Value) {
        let body = json!({
            "v": 1,
            "from_server": from_server,
            "report_id": report_id(seed),
            "pickup_token": token(seed),
        });
        self.post_from(ip, "/v1/reports", body).await
    }

    /// Runs the pickups of the waiting announcements.
    pub async fn pick_up(&self) -> Vec<Taken> {
        self.inbox.process_waiting().await
    }

    pub async fn post(&self, path: &str, body: Value) -> (u16, Value) {
        let response = self
            .client
            .post(format!("{}{path}", self.base))
            .header("content-type", "application/json")
            .body(serde_json::to_vec(&body).expect("json"))
            .send()
            .await
            .expect("request");
        let status = response.status().as_u16();
        let bytes = response.bytes().await.expect("body");
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        )
    }

    /// Any request, with headers and an optional JSON body: the status, the
    /// JSON body (Null when there is none) and the headers.
    pub async fn request(
        &self,
        method: &str,
        path_and_query: &str,
        headers: &[(&str, &str)],
        body: Option<Value>,
    ) -> (u16, Value, reqwest::header::HeaderMap) {
        let method = reqwest::Method::from_bytes(method.as_bytes()).expect("method");
        let mut request = self
            .client
            .request(method, format!("{}{path_and_query}", self.base));
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        if let Some(body) = body {
            request = request
                .header("content-type", "application/json")
                .body(serde_json::to_vec(&body).expect("json"));
        }
        let response = request.send().await.expect("request");
        let status = response.status().as_u16();
        let headers = response.headers().clone();
        let bytes = response.bytes().await.expect("body");
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
            headers,
        )
    }

    /// An admin request with a fresh assertion of `session`.
    pub async fn admin(
        &self,
        method: &str,
        path_and_query: &str,
        body: Option<Value>,
    ) -> (u16, Value) {
        let token = assertion(ADMIN_SESSION, self.clock.now_ms());
        let auth = format!("Bearer {token}");
        let (status, body, _) = self
            .request(method, path_and_query, &[("authorization", &auth)], body)
            .await;
        (status, body)
    }

    pub async fn get(&self, path_and_query: &str) -> (u16, Value, reqwest::header::HeaderMap) {
        let response = self
            .client
            .get(format!("{}{path_and_query}", self.base))
            .send()
            .await
            .expect("request");
        let status = response.status().as_u16();
        let headers = response.headers().clone();
        let bytes = response.bytes().await.expect("body");
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
            headers,
        )
    }

    /// Searches and returns the space IDs found, in order.
    pub async fn search(&self, filters: &[(&str, &str)]) -> Vec<String> {
        let mut body = json!({"v": 1});
        for (k, v) in filters {
            body[*k] = json!(v);
        }
        let (status, got) = self.post("/v1/search", body).await;
        assert_eq!(status, 200, "search {filters:?}");
        got["items"]
            .as_array()
            .expect("items")
            .iter()
            .map(|c| c["space_id"].as_str().expect("id").to_owned())
            .collect()
    }

    /// Advances the clock and runs the worker on what became due.
    pub async fn advance(&self, ms: i64) {
        self.clock.advance(ms);
        self.worker.run_once().await.expect("worker round");
    }

    pub async fn status(&self, server_name: &str, space_id: &str) -> Option<String> {
        self.store
            .entry(server_name, space_id)
            .await
            .expect("entry")
            .map(|e| e.status.as_str().to_owned())
    }
}

/// The answer of a pickup: a report of `space` made on `from_server`, with a
/// verified encrypted message of `sender` and a failed one.
pub fn handed_over(report_id: &str, from_server: &str, space: &Space, sender: &str) -> Value {
    json!({"v": 1, "report": {
        "report_id": report_id,
        "from_server": from_server,
        "created_ts": START_MS - 60_000,
        "target": {"kind": "community", "community": {"server_name": space.server_name, "space_id": space.id}},
        "reason": "harassment",
        "comment": "群主在频道里骂人",
        "listed": true,
        "evidence": [
            {"type": "megolm", "status": "verified", "verified_by": from_server,
             "room_id": format!("!chat:{}", space.server_name), "event_id": "$abuse",
             "sender": sender, "origin_server_ts": START_MS - 120_000,
             "event_type": "m.room.message", "content": {"msgtype": "m.text", "body": "滚出去"}},
            {"type": "megolm", "status": "failed", "failure": "bad_mac", "verified_by": from_server,
             "room_id": format!("!chat:{}", space.server_name), "event_id": "$earlier"},
        ],
    }})
}

fn escaped(value: &Value) -> String {
    let mut out = String::new();
    for c in value.to_string().chars() {
        if c.is_ascii() {
            out.push(c);
        } else {
            for unit in c.encode_utf16(&mut [0; 2]) {
                out.push_str(&format!("\\u{unit:04x}"));
            }
        }
    }
    out
}

/// The key of a reported message (client-governance.yaml, `MegolmMessageKey`),
/// which a copy for the directory never has.
pub const MESSAGE_KEY: &str = "bWVzc2FnZSBrZXkgb2YgdGhlIHJlcG9ydGVkIG9uZSE";

/// A report ID of the reporting server, unique per `seed`.
pub fn report_id(seed: u8) -> String {
    format!("r_{}", char::from(b'A' + seed % 26).to_string().repeat(22))
}

/// A pickup token, unique per `seed`.
pub fn token(seed: u8) -> String {
    format!("{}{}", char::from(b'a' + seed % 26), "t".repeat(42))
}

/// An operator's change at the start of a test, made without the admin API.
pub fn by_operator() -> Operator<'static> {
    Operator {
        session_id: ADMIN_SESSION,
        now: START_MS,
        read: None,
    }
}

/// How many of the directory's queries wait for another one.
pub async fn waiting(dir: &TestDirectory) -> i64 {
    sqlx::query_scalar(
        "SELECT count(*) FROM pg_stat_activity \
         WHERE datname = current_database() AND wait_event_type = 'Lock'",
    )
    .fetch_one(dir.store.pool())
    .await
    .expect("activity")
}

pub fn ip(s: &str) -> IpAddr {
    s.parse().expect("ip")
}

/// The official server of the admin tests, its assertion key and the origin
/// of its governance backend.
pub const OFFICIAL: &str = "usir.test";
pub const ADMIN_AUDIENCE: &str = "directory.usir.test";
pub const BACKEND_ORIGIN: &str = "https://usir.test";
pub const ADMIN_KEY_ID: &str = "k1";
pub const ADMIN_SESSION: &str = "QmFja2VuZC1zZXNzaW9uLT";

pub fn admin_key() -> SigningKey {
    SigningKey::from_bytes(&[7; 32])
}

/// The `[admin]` section that trusts [`admin_key`].
pub fn admin_config() -> String {
    let public = URL_SAFE_NO_PAD.encode(admin_key().verifying_key().to_bytes());
    format!(
        "[admin]\nissuer = \"{OFFICIAL}\"\naudience = \"{ADMIN_AUDIENCE}\"\n\
         origins = [\"{BACKEND_ORIGIN}\"]\n[admin.keys]\n\"{ADMIN_KEY_ID}\" = \"{public}\"\n"
    )
}

/// Signs `object` (any `sig` replaced) with `key`, as contracts/formats/signing.md says.
pub fn signed(mut object: Value, key: &SigningKey) -> Value {
    let map = object.as_object_mut().expect("object");
    map.remove("sig");
    let input = canonical::to_canonical(&Value::Object(map.clone())).expect("canonical");
    let sig = key.sign(&input).to_bytes();
    map.insert("sig".into(), json!(URL_SAFE_NO_PAD.encode(sig)));
    object
}

/// The unsigned assertion of `session`, issued at `now` for five minutes.
pub fn assertion_object(session: &str, now: i64) -> Value {
    json!({
        "v": 1,
        "ctx": ASSERTION_CTX,
        "issuer": OFFICIAL,
        "audience": ADMIN_AUDIENCE,
        "session_id": session,
        "key_id": ADMIN_KEY_ID,
        "issued_ts": now,
        "expires_ts": now + 5 * 60 * 1000,
    })
}

/// A bearer token: the canonical JSON of the signed object, base64url.
pub fn bearer_token(object: &Value) -> String {
    URL_SAFE_NO_PAD.encode(canonical::to_canonical(object).expect("canonical"))
}

/// A valid assertion of `session` at `now`, as a bearer token.
pub fn assertion(session: &str, now: i64) -> String {
    bearer_token(&signed(assertion_object(session, now), &admin_key()))
}
