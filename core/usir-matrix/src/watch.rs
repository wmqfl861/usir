// SPDX-License-Identifier: AGPL-3.0-only

//! [`MatrixWatch`]: hears that something has arrived, on a phone that no push
//! service reaches, while the app is closed.
//!
//! It asks the homeserver over and over, with requests that are answered when
//! there is news or when their time is over. The phone sleeps in between, so
//! every answer costs battery, and every byte of a request the user's data.
//!
//! # It takes nothing away from the app
//!
//! The homeserver hands out a to-device message, such as a room key, until the
//! device asks for what comes after it. A second `/sync` would take them away
//! from the app. So this asks with a simplified sliding sync (MSC4186), under
//! a name of its own ([`CONNECTION`]) and without the extension that hands out
//! to-device messages. What such an answer brings is thrown away. The list of
//! notifications says what the user wants a notice of: the server fills it by
//! the push rules of the account, as it tells a push gateway of messages.
//!
//! # What wakes the phone
//!
//! The server answers when a room has a new event of which the request wants
//! the latest (`timeline_limit`). As long as no room is muted it wants that of
//! all of them. Otherwise it names those that are not: the busiest rooms are
//! the ones that people mute. It is longer then, about 90 bytes for each room.
//! Where only a mention brings a notice, that waits for the next answer, at
//! the latest for the one that comes when the time is over.
//!
//! The server also answers when the account has joined a room, has been
//! invited to one, or has changed its push rules. So this knows the rooms and
//! which ones are muted without asking for them.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use async_trait::async_trait;
use matrix_sdk::reqwest::header::CONTENT_TYPE;
use matrix_sdk::reqwest::{Client, RequestBuilder, redirect, tls};
use serde::Deserialize;
use serde::de::{DeserializeOwned, IgnoredAny};
use serde_json::value::RawValue;
use serde_json::{Map, Value, json};
use usir_types::matrix::Session;
use usir_types::push::{Arrived, MOST_ARRIVED, Watch};
use usir_types::{EventId, Result, RoomId, Timestamp, UsirError};

use crate::request::{address, answer};

/// What the homeserver knows these requests by: it keeps apart what it has
/// told each connection of a device.
const CONNECTION: &str = "org.usir.notices";

/// Where the simplified sliding sync is until Matrix takes it up.
const SLIDING_SYNC: [&str; 2] = ["org.matrix.simplified_msc3575", "sync"];

/// More rooms than an account has.
const ALL: u32 = 99_999;

/// How long connecting may take.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// How long the list of notifications may take.
const LIST_WITHIN: Duration = Duration::from_secs(20);

/// The most bytes of an answer: the first one has the latest event of every
/// room, and an event has at most 65,536 bytes.
const MOST: usize = 32 * 1024 * 1024;

/// See the module documentation. It keeps nothing on the phone.
pub struct MatrixWatch {
    homeserver_url: String,
    access_token: String,
    /// `None` after a request that failed or was given up: its connection may
    /// be dead, and nothing would say so.
    http: Option<Client>,
    /// Where the next answer goes on.
    position: Option<String>,
    /// The rooms that the server has told of.
    rooms: BTreeSet<String>,
    /// Those that bring no notice, or only when the user is mentioned.
    muted: BTreeSet<String>,
}

impl MatrixWatch {
    /// For the device of `session` on the homeserver at `homeserver_url`.
    /// Makes no request.
    pub fn new(homeserver_url: &str, session: &Session) -> Self {
        Self {
            homeserver_url: homeserver_url.to_owned(),
            access_token: session.access_token.clone(),
            http: None,
            position: None,
            rooms: BTreeSet::new(),
            muted: BTreeSet::new(),
        }
    }

    async fn ask<T: DeserializeOwned>(
        &mut self,
        step: &str,
        request: impl FnOnce(&Client) -> RequestBuilder,
    ) -> Result<T> {
        let http = match self.http.take() {
            Some(http) => http,
            None => client()?,
        };
        let answered = answer(step, request(&http).bearer_auth(&self.access_token), MOST).await?;
        self.http = Some(http);
        Ok(answered)
    }

    /// What to answer: the server keeps nothing of it for the next request.
    fn question(&self) -> Value {
        let is_any_muted = !self.muted.is_empty();
        let room = json!({ "timeline_limit": 1, "required_state": [] });
        let heard = self.rooms.difference(&self.muted).filter(|_| is_any_muted);
        let heard: Map<String, Value> = heard.map(|id| (id.clone(), room.clone())).collect();
        json!({
            "conn_id": CONNECTION,
            "lists": {
                "invitations": {
                    "ranges": [[0, ALL]],
                    "timeline_limit": 0,
                    "required_state": [],
                    "filters": { "is_invite": true },
                },
                "rooms": {
                    "ranges": [[0, ALL]],
                    "timeline_limit": u8::from(!is_any_muted),
                    "required_state": [],
                    "filters": { "is_invite": false, "not_room_types": ["m.space"] },
                },
            },
            "room_subscriptions": heard,
            // Of the account, not of its rooms.
            "extensions": { "account_data": { "enabled": true, "lists": [], "rooms": [] } },
        })
    }

    fn take(&mut self, news: News) {
        self.position = Some(news.pos);
        let joined = news.rooms.into_iter().filter(|(_, room)| room.invite_state.is_none());
        self.rooms.extend(joined.map(|(id, _)| id));
        let data = news.extensions.account_data.global;
        let rules = data.iter().find(|data| data.kind == "m.push_rules");
        // Those that cannot be read mute nothing more.
        if let Some(rules) = rules.and_then(|rules| serde_json::from_str::<PushRules>(rules.content.get()).ok()) {
            self.muted = rules.global.muted();
        }
    }

    /// The newest `limit` that the user wants a notice of, the newest first.
    async fn newest(&mut self, limit: usize) -> Result<Vec<Arrived>> {
        let limit = limit.to_string();
        let url = address(
            &self.homeserver_url,
            ["client", "v3"],
            &["notifications"],
            &[("limit", &limit)],
        )?;
        let list: Notifications = self
            .ask("notifications", |http| http.get(url).timeout(LIST_WITHIN))
            .await?;
        Ok(list.notifications.into_iter().map(Into::into).collect())
    }
}

#[async_trait]
impl Watch for MatrixWatch {
    async fn wait(&mut self, limit: Duration) -> Result<()> {
        let limit = limit.as_millis().to_string();
        loop {
            // Without the second the server may take the user for online.
            let mut query = vec![("timeout", limit.as_str()), ("set_presence", "offline")];
            query.extend(self.position.as_deref().map(|position| ("pos", position)));
            let url = address(&self.homeserver_url, ["client", "unstable"], &SLIDING_SYNC, &query)?;
            let question = self.question().to_string();
            let ask = |http: &Client| http.post(url).header(CONTENT_TYPE, "application/json").body(question);
            match self.ask("sliding sync", ask).await {
                Ok(news) => {
                    self.take(news);
                    return Ok(());
                }
                // The server has forgotten the connection.
                Err(e) if e.code == "M_UNKNOWN_POS" && self.position.is_some() => self.position = None,
                Err(e) => return Err(e),
            }
        }
    }

    async fn arrived(&mut self, last: Option<&Arrived>) -> Result<Vec<Arrived>> {
        let Some(last) = last else {
            return self.newest(1).await;
        };
        // Mostly there is one, and then the last one.
        let few = since(last, self.newest(2).await?);
        if few.len() < 2 {
            return Ok(few);
        }
        Ok(since(last, self.newest(MOST_ARRIVED).await?))
    }
}

/// Those of `newest` that came after `last`: what is before it in the list. The
/// server drops old ones from the list, and then the time has to do.
fn since(last: &Arrived, mut newest: Vec<Arrived>) -> Vec<Arrived> {
    match newest.iter().position(|found| found.event_id == last.event_id) {
        Some(place) => newest.truncate(place),
        None => newest.retain(|found| found.at > last.at),
    }
    newest
}

fn client() -> Result<Client> {
    Client::builder()
        .user_agent("usir")
        .min_tls_version(tls::Version::TLS_1_2)
        .connect_timeout(CONNECT_TIMEOUT)
        .redirect(redirect::Policy::none())
        // The connection stays for the next request, and nothing asks over it
        // whether the server is there: each time that would wake the phone.
        .pool_idle_timeout(None)
        .tcp_keepalive(None)
        .build()
        .map_err(|_| UsirError::internal("watch: no client"))
}

/// The answer to a sliding sync, as far as it matters.
#[derive(Deserialize)]
struct News {
    pos: String,
    #[serde(default)]
    rooms: BTreeMap<String, Room>,
    #[serde(default)]
    extensions: Extensions,
}

#[derive(Deserialize)]
struct Room {
    /// Of a room that the account is only invited to.
    invite_state: Option<IgnoredAny>,
}

#[derive(Default, Deserialize)]
struct Extensions {
    #[serde(default)]
    account_data: AccountData,
}

#[derive(Default, Deserialize)]
struct AccountData {
    #[serde(default)]
    global: Vec<Data>,
}

#[derive(Deserialize)]
struct Data {
    #[serde(rename = "type")]
    kind: String,
    content: Box<RawValue>,
}

/// `m.push_rules`.
#[derive(Deserialize)]
struct PushRules {
    global: Rules,
}

#[derive(Deserialize)]
struct Rules {
    #[serde(default, rename = "override")]
    overrides: Vec<Rule>,
    #[serde(default)]
    room: Vec<Rule>,
}

#[derive(Deserialize)]
struct Rule {
    rule_id: String,
    enabled: bool,
    actions: Vec<Value>,
    #[serde(default)]
    conditions: Vec<Condition>,
}

#[derive(Deserialize)]
struct Condition {
    kind: String,
    key: Option<String>,
    pattern: Option<String>,
}

impl Rules {
    /// The rooms that bring no notice, or only when the user is mentioned: a
    /// rule for the room itself still lets those through.
    fn muted(self) -> BTreeSet<String> {
        let overrides = self.overrides.into_iter().filter(Rule::is_silent);
        let rooms = self.room.into_iter().filter(Rule::is_silent);
        let everything = overrides.filter_map(Rule::whole_room);
        everything.chain(rooms.map(|rule| rule.rule_id)).collect()
    }
}

impl Rule {
    fn is_silent(&self) -> bool {
        self.enabled && !self.actions.iter().any(|action| action == "notify")
    }

    /// The room all of whose events this is about.
    fn whole_room(self) -> Option<String> {
        let mut conditions = self.conditions.into_iter();
        let room = conditions.next().filter(|_| conditions.next().is_none())?;
        let is_room = room.kind == "event_match" && room.key.as_deref() == Some("room_id");
        room.pattern.filter(|_| is_room)
    }
}

/// The answer to `GET /notifications`.
#[derive(Deserialize)]
struct Notifications {
    notifications: Vec<Notification>,
}

#[derive(Deserialize)]
struct Notification {
    room_id: RoomId,
    ts: Timestamp,
    event: Event,
}

#[derive(Deserialize)]
struct Event {
    event_id: EventId,
}

impl From<Notification> for Arrived {
    fn from(found: Notification) -> Self {
        Self {
            room_id: found.room_id,
            event_id: found.event.event_id,
            at: found.ts,
        }
    }
}
