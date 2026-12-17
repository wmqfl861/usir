// SPDX-License-Identifier: AGPL-3.0-only

//! One person's phone: a matrix-sdk client with its own store, cross-signing
//! set up, and a sync loop in the background.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use matrix_sdk::authentication::matrix::MatrixSession;
use matrix_sdk::config::SyncSettings;
use matrix_sdk::deserialized_responses::TimelineEventKind;
use matrix_sdk::room::MessagesOptions;
use matrix_sdk::ruma::api::error::{ErrorKind, RetryAfter};
use matrix_sdk::ruma::events::room::message::RoomMessageEventContent;
use matrix_sdk::ruma::{OwnedDeviceId, OwnedRoomId, OwnedServerName, OwnedUserId, RoomId, UInt, UserId};
use matrix_sdk::{Client, Room, RoomState, SessionMeta, SessionTokens, SqliteStoreConfig};
use matrix_sdk_base::crypto::CollectStrategy;
use serde_json::Value;
use tokio::task::JoinHandle;
use usir_testkit::devlogin::DevServer;

use crate::env::{Server, enc, wait_for};

pub struct Actor {
    pub name: String,
    pub server: &'static Server,
    pub client: Client,
    pub user_id: OwnedUserId,
    http: matrix_sdk::reqwest::Client,
    sync: Mutex<Option<JoinHandle<()>>>,
    _store: tempfile::TempDir,
}

/// What a member's app reads of a room's history.
#[derive(Debug, Default, Clone)]
pub struct History {
    /// Messages sent before the room was encrypted.
    pub plain: usize,
    pub decrypted: usize,
    pub undecryptable: usize,
    /// Bodies of the messages read, plain and decrypted.
    pub bodies: BTreeSet<String>,
}

async fn build_client(server: &Server, store: &tempfile::TempDir, share_history: bool) -> Result<Client> {
    Client::builder()
        .homeserver_url(server.url)
        .sqlite_store_with_config_and_cache_path(SqliteStoreConfig::new(store.path()), None::<PathBuf>)
        .with_room_key_recipient_strategy(CollectStrategy::IdentityBasedStrategy)
        .with_enable_share_history_on_invite(share_history)
        .build()
        .await
        .context("build the client")
}

impl Actor {
    /// A new account (or a new device of `localpart`), logged in through the
    /// development login, with cross-signing set up.
    pub async fn login(name: &str, server: &'static Server, localpart: &str) -> Result<Self> {
        let login = DevServer::new(server.url)
            .login_as(localpart)
            .await
            .map_err(|e| anyhow!("development login of {name}: {e}"))?;
        let store = tempfile::tempdir()?;
        let client = build_client(server, &store, true).await?;
        client
            .matrix_auth()
            .login_token(&login.login_token)
            .device_id(login.device_id.as_str())
            .initial_device_display_name(&format!("v05 {name}"))
            .send()
            .await
            .with_context(|| format!("log in {name}"))?;
        client
            .sync_once(SyncSettings::default().timeout(Duration::ZERO))
            .await?;
        client
            .encryption()
            .bootstrap_cross_signing_if_needed(None)
            .await
            .with_context(|| format!("cross-signing of {name}"))?;
        let user_id = client.user_id().context("no user id")?.to_owned();
        let actor = Self {
            name: name.to_owned(),
            server,
            client,
            user_id,
            http: matrix_sdk::reqwest::Client::new(),
            sync: Mutex::new(None),
            _store: store,
        };
        actor.start_sync();
        Ok(actor)
    }

    /// A device whose access token we already have (the service account).
    /// Its first sync uploads device keys if the device has none.
    pub async fn restore(
        name: &str,
        server: &'static Server,
        user_id: &str,
        device_id: &str,
        access_token: String,
    ) -> Result<Self> {
        let store = tempfile::tempdir()?;
        let client = build_client(server, &store, true).await?;
        let user_id: OwnedUserId = user_id.try_into()?;
        let device_id: OwnedDeviceId = device_id.into();
        client
            .matrix_auth()
            .restore_session(
                MatrixSession {
                    meta: SessionMeta {
                        user_id: user_id.clone(),
                        device_id,
                    },
                    tokens: SessionTokens {
                        access_token,
                        refresh_token: None,
                    },
                },
                matrix_sdk::store::RoomLoadSettings::default(),
            )
            .await?;
        client
            .sync_once(SyncSettings::default().timeout(Duration::ZERO))
            .await?;
        Ok(Self {
            name: name.to_owned(),
            server,
            client,
            user_id,
            http: matrix_sdk::reqwest::Client::new(),
            sync: Mutex::new(None),
            _store: store,
        })
    }

    pub fn start_sync(&self) {
        let client = self.client.clone();
        let handle = tokio::spawn(async move {
            loop {
                let settings = SyncSettings::default().timeout(Duration::from_secs(5));
                if let Err(e) = client.sync(settings).await {
                    eprintln!("sync stopped: {e}; again in 1 s");
                }
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
        });
        if let Some(old) = self.sync.lock().unwrap_or_else(|p| p.into_inner()).replace(handle) {
            old.abort();
        }
    }

    /// The phone goes offline: no more syncs, nothing sent.
    pub fn stop_sync(&self) {
        if let Some(handle) = self.sync.lock().unwrap_or_else(|p| p.into_inner()).take() {
            handle.abort();
        }
    }

    pub fn id(&self) -> &str {
        self.user_id.as_str()
    }

    fn token(&self) -> Result<String> {
        self.client.access_token().context("not logged in")
    }

    /// A raw client-server API call: (status, JSON body).
    pub async fn call(&self, method: &str, path: &str, body: Option<&Value>) -> Result<(u16, Value)> {
        let url = format!("{}{path}", self.server.url);
        let method = matrix_sdk::reqwest::Method::from_bytes(method.as_bytes())?;
        let mut request = self.http.request(method, url).bearer_auth(self.token()?);
        if let Some(body) = body {
            request = request
                .header("content-type", "application/json")
                .body(body.to_string());
        }
        let response = request.send().await.context("request")?;
        let status = response.status().as_u16();
        let bytes = response.bytes().await?;
        Ok((status, serde_json::from_slice(&bytes).unwrap_or(Value::Null)))
    }

    /// `call`, waiting out 429s and requiring a 2xx answer.
    pub async fn ok(&self, method: &str, path: &str, body: Option<&Value>) -> Result<Value> {
        loop {
            let (status, answer) = self.call(method, path, body).await?;
            if status == 429 {
                let ms = answer["retry_after_ms"].as_u64().unwrap_or(1000);
                tokio::time::sleep(Duration::from_millis(ms)).await;
                continue;
            }
            if !(200..300).contains(&status) {
                bail!("{} {method} {path}: HTTP {status} {answer}", self.name);
            }
            return Ok(answer);
        }
    }

    pub async fn state(&self, room: &RoomId, event_type: &str, key: &str) -> Result<Option<Value>> {
        let path = format!(
            "/_matrix/client/v3/rooms/{}/state/{}/{}",
            enc(room.as_str()),
            enc(event_type),
            enc(key)
        );
        let (status, body) = self.call("GET", &path, None).await?;
        match status {
            200 => Ok(Some(body)),
            404 => Ok(None),
            _ => bail!("{} read {event_type} in {room}: HTTP {status} {body}", self.name),
        }
    }

    pub async fn put_state(&self, room: &RoomId, event_type: &str, key: &str, content: &Value) -> Result<()> {
        let path = format!(
            "/_matrix/client/v3/rooms/{}/state/{}/{}",
            enc(room.as_str()),
            enc(event_type),
            enc(key)
        );
        self.ok("PUT", &path, Some(content)).await.map(|_| ())
    }

    pub async fn membership(&self, room: &RoomId, user: &str) -> Result<Option<String>> {
        Ok(self
            .state(room, "m.room.member", user)
            .await?
            .and_then(|c| c["membership"].as_str().map(ToOwned::to_owned)))
    }

    /// The room once this client has synced it in `state`.
    pub async fn room_in(&self, room_id: &RoomId, state: RoomState, timeout: Duration) -> Result<Room> {
        wait_for(
            &format!("{} to see {room_id} as {state:?}", self.name),
            timeout,
            || async { Ok(self.client.get_room(room_id).filter(|r| r.state() == state)) },
        )
        .await
    }

    /// Joins by the restricted rule (no invite), as the app does in the
    /// fallback and in unencrypted communities. Issue #76: right after joining
    /// the space, the community's server may not know yet and answers 403;
    /// wait 0.5 s and try again, up to 20 times. 429: wait as told.
    pub async fn self_join(&self, room: &RoomId, via: Option<&str>) -> Result<SelfJoin> {
        let suffix = via.map(|v| format!("?via={}", enc(v))).unwrap_or_default();
        let path = format!("/_matrix/client/v3/join/{}{suffix}", enc(room.as_str()));
        let mut outcome = SelfJoin::default();
        loop {
            let (status, body) = self.call("POST", &path, Some(&serde_json::json!({}))).await?;
            match status {
                200 => return Ok(outcome),
                429 => {
                    outcome.rate_limited += 1;
                    let ms = body["retry_after_ms"].as_u64().unwrap_or(1000);
                    tokio::time::sleep(Duration::from_millis(ms)).await;
                }
                403 if body["error"]
                    .as_str()
                    .is_some_and(|e| e.contains("required rooms/spaces"))
                    && outcome.too_early < 20 =>
                {
                    outcome.too_early += 1;
                    tokio::time::sleep(Duration::from_millis(500)).await;
                }
                _ => bail!("{} join {room}: HTTP {status} {body}", self.name),
            }
        }
    }

    /// Accepts an invite through the SDK, which looks for the inviter's key
    /// bundle. Waits for the invite to be synced first: the SDK reads the
    /// inviter from it.
    pub async fn accept_invite(&self, room_id: &RoomId, via: &[OwnedServerName]) -> Result<Duration> {
        self.room_in(room_id, RoomState::Invited, Duration::from_secs(120))
            .await?;
        let start = Instant::now();
        let mut attempt = 0;
        loop {
            match self.client.join_room_by_id_or_alias(room_id.into(), via).await {
                Ok(_) => return Ok(start.elapsed()),
                Err(e) => {
                    if let Some(ErrorKind::LimitExceeded(data)) = e.client_api_error_kind() {
                        let wait = match data.retry_after {
                            Some(RetryAfter::Delay(d)) => d,
                            _ => Duration::from_secs(1),
                        };
                        tokio::time::sleep(wait).await;
                        continue;
                    }
                    attempt += 1;
                    if attempt >= 5 {
                        return Err(e).with_context(|| format!("{} accept invite to {room_id}", self.name));
                    }
                    tokio::time::sleep(Duration::from_millis(500)).await;
                }
            }
        }
    }

    /// Waits until this client's member list of the room shows `user` as
    /// joined: only then does a new Megolm session go to their devices.
    pub async fn sees_joined(&self, room_id: &RoomId, user: &UserId) -> Result<()> {
        let room = self
            .room_in(room_id, RoomState::Joined, Duration::from_secs(120))
            .await?;
        wait_for(
            &format!("{} to see {user} joined", self.name),
            Duration::from_secs(120),
            || async {
                let member = room.get_member_no_sync(user).await?;
                Ok(member
                    .filter(|m| *m.membership() == matrix_sdk::ruma::events::room::member::MembershipState::Join)
                    .map(|_| ()))
            },
        )
        .await
    }

    /// Waits until this client has synced the room as encrypted.
    pub async fn wait_encrypted(&self, room_id: &RoomId) -> Result<Room> {
        let room = self
            .room_in(room_id, RoomState::Joined, Duration::from_secs(120))
            .await?;
        wait_for(
            &format!("{} to see {room_id} encrypted", self.name),
            Duration::from_secs(120),
            || async { Ok(room.encryption_state().is_encrypted().then_some(())) },
        )
        .await?;
        Ok(room)
    }

    /// Sends `count` messages, each in a Megolm session of its own: the room
    /// key is thrown away before each, as a rotation would.
    pub async fn send_sessions(&self, room_id: &RoomId, tag: &str, count: usize) -> Result<Vec<String>> {
        let room = self
            .room_in(room_id, RoomState::Joined, Duration::from_secs(120))
            .await?;
        let mut bodies = Vec::with_capacity(count);
        for i in 0..count {
            room.discard_room_key().await?;
            let body = format!("{tag}|{}|{i}", self.name);
            room.send(RoomMessageEventContent::text_plain(&body))
                .await
                .with_context(|| format!("{} send in {room_id}", self.name))?;
            bodies.push(body);
        }
        Ok(bodies)
    }

    /// Sends plain text messages in the current session.
    pub async fn send_texts(&self, room_id: &RoomId, tag: &str, count: usize) -> Result<Vec<String>> {
        let room = self
            .room_in(room_id, RoomState::Joined, Duration::from_secs(120))
            .await?;
        let mut bodies = Vec::with_capacity(count);
        for i in 0..count {
            let body = format!("{tag}|{}|{i}", self.name);
            room.send(RoomMessageEventContent::text_plain(&body)).await?;
            bodies.push(body);
        }
        Ok(bodies)
    }

    /// Reads the whole visible history of the room, newest first, and counts
    /// what it could read.
    pub async fn read_history(&self, room_id: &RoomId) -> Result<History> {
        let room = self
            .client
            .get_room(room_id)
            .ok_or_else(|| anyhow!("{} does not know {room_id}", self.name))?;
        let mut history = History::default();
        let mut from: Option<String> = None;
        loop {
            let mut options = MessagesOptions::backward().from(from.as_deref());
            options.limit = UInt::from(500u32);
            let page = room.messages(options).await?;
            for event in &page.chunk {
                match &event.kind {
                    TimelineEventKind::PlainText { event } => {
                        let json: Value = serde_json::from_str(event.json().get())?;
                        if json["type"] == "m.room.message" {
                            history.plain += 1;
                            if let Some(body) = json["content"]["body"].as_str() {
                                history.bodies.insert(body.to_owned());
                            }
                        }
                    }
                    TimelineEventKind::Decrypted(decrypted) => {
                        let json: Value = serde_json::from_str(decrypted.event.json().get())?;
                        if json["type"] == "m.room.message" {
                            history.decrypted += 1;
                            if let Some(body) = json["content"]["body"].as_str() {
                                history.bodies.insert(body.to_owned());
                            }
                        }
                    }
                    TimelineEventKind::UnableToDecrypt { .. } => history.undecryptable += 1,
                }
            }
            match page.end {
                Some(end) if !page.chunk.is_empty() => from = Some(end),
                _ => break,
            }
        }
        Ok(history)
    }

    /// Reads until every message in `expected` is readable, or the time is up.
    pub async fn read_until(
        &self,
        room_id: &RoomId,
        expected: &BTreeSet<String>,
        timeout: Duration,
    ) -> Result<(History, Option<Duration>)> {
        let start = Instant::now();
        loop {
            let history = self.read_history(room_id).await?;
            if expected.is_subset(&history.bodies) {
                return Ok((history, Some(start.elapsed())));
            }
            if start.elapsed() >= timeout {
                return Ok((history, None));
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
    }
}

/// How a self-join went (issue #76).
#[derive(Debug, Default, Clone, Copy)]
pub struct SelfJoin {
    /// 403 answers before the space join had reached the community's server.
    pub too_early: u32,
    pub rate_limited: u32,
}

pub fn room_id(value: &Value) -> Result<OwnedRoomId> {
    let s = value.as_str().ok_or_else(|| anyhow!("not a room id: {value}"))?;
    Ok(s.try_into()?)
}
