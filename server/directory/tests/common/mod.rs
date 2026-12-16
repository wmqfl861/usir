// SPDX-License-Identifier: AGPL-3.0-only

//! Test harness: a throwaway PostgreSQL database per test, fake homeservers
//! that serve listings, and a directory wired to them with a manual clock.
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
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use serde_json::{Value, json};
use url::Url;

use usir_directory::api::{self, AppState};
use usir_directory::clock::{Clock, ManualClock};
use usir_directory::config::Config;
use usir_directory::discovery::{Discovery, HttpsWellKnown};
use usir_directory::event::room_id_of_create_event;
use usir_directory::fetch::ListingFetcher;
use usir_directory::net::{Dns, HttpFetcher, StaticDns};
use usir_directory::store::Store;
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
    Json(Value),
    Status(u16),
    Slow(Duration, Value),
    Bytes(usize),
}

#[derive(Default)]
struct FakeState {
    answers: Mutex<HashMap<String, Answer>>,
    /// Answer of `/version`; `None` shows the module with the feature listing.
    version: Mutex<Option<Answer>>,
    down: Mutex<bool>,
    requests: AtomicUsize,
    version_requests: AtomicUsize,
}

/// A homeserver that only serves `GET /_usir/public/v1/version` and
/// `GET /_usir/public/v1/listing/{space_id}`.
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
    state.requests.fetch_add(1, Ordering::SeqCst);
    if *state.down.lock().expect("lock") {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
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

async fn respond(answer: Answer) -> Response {
    match answer {
        Answer::Json(v) => axum::Json(v).into_response(),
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

    /// Requests of listings.
    pub fn requests(&self) -> usize {
        self.state.requests.load(Ordering::SeqCst)
    }

    /// Requests of `/version`.
    pub fn version_requests(&self) -> usize {
        self.state.version_requests.load(Ordering::SeqCst)
    }

    /// How `/version` answers from now on; `None` shows the module again.
    pub fn set_version(&self, answer: Option<Answer>) {
        *self.state.version.lock().expect("lock") = answer;
    }

    /// Lists a community: serves its card and create event.
    pub fn list(&self, space: &Space, card: Value) {
        self.answer(
            &space.id,
            Answer::Json(json!({"v": 1, "card": card, "create_event": space.create_event})),
        );
    }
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

/// A running directory with a manual clock.
pub struct TestDirectory {
    pub db: Option<TestDb>,
    pub store: Store,
    pub worker: Worker,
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
        let discovery = Arc::new(Discovery::new(
            fetcher,
            well_known,
            hosts,
            Arc::clone(&clock_arc),
        ));
        let worker = Worker::new(
            store.clone(),
            Arc::new(ListingFetcher::new(discovery, Arc::clone(&clock_arc))),
            Arc::clone(&clock_arc),
            config.recheck.clone(),
        );
        let state = AppState::new(&config, store.clone(), worker.clone(), clock_arc);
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

    /// `POST /v1/submit`; returns the status and the JSON body.
    pub async fn submit(&self, server_name: &str, space_id: &str) -> (u16, Value) {
        let body = json!({"v": 1, "server_name": server_name, "space_id": space_id});
        self.post("/v1/submit", body).await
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
    pub async fn search(&self, query: &[(&str, &str)]) -> Vec<String> {
        let mut url = Url::parse(&format!("{}/v1/search", self.base)).expect("url");
        for (k, v) in query {
            url.query_pairs_mut().append_pair(k, v);
        }
        let response = self.client.get(url).send().await.expect("request");
        assert_eq!(response.status().as_u16(), 200, "search {query:?}");
        let body: Value =
            serde_json::from_slice(&response.bytes().await.expect("body")).expect("json");
        body["items"]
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

pub fn ip(s: &str) -> IpAddr {
    s.parse().expect("ip")
}
