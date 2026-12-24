// SPDX-License-Identifier: AGPL-3.0-only

//! How many of the messages that come while nobody looks at the phone it
//! hears of, and how late (docs/verification/12).
//!
//! The phone needs nobody else for it. A second account, made for this test
//! only, opens a private chat with the one on the phone and leaves messages
//! at the server, which sends each at its own time ([`plan`]). For that the
//! server has to take delayed events (MSC4140, `max_event_delay_duration`),
//! as the test servers do. The tester closes the app and uses the phone as
//! always. The native code writes down which message it has heard of and when,
//! before it does anything else. Later the phone asks the server which
//! messages there were ([`measure`]).

use std::collections::HashMap;
use std::time::Duration;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use usir_types::{Clock, EventId, Result, Rng, RoomId, Timestamp, UserId, UsirError};

use crate::Measurement;

/// The first message comes so long after [`plan`]: the tester sees that
/// notices come at all, and has the time to close the app.
const FIRST_AFTER: Duration = Duration::from_secs(60);

/// A message that the phone has not heard of for so long counts as lost. The
/// largest push services send again within minutes when a phone was gone.
const LOST_AFTER: Duration = Duration::from_secs(15 * 60);

/// Plain text: a push looks the same, and what the notice shows of it is not
/// measured here.
const MESSAGE: &str = "m.room.message";

/// Nobody's app knows it.
const CLOCK: &str = "org.usir.measure.clock";

/// How many messages one answer of the server has.
const PAGE: &str = "100";

/// What the server's list of events is asked for.
const PAGES: usize = 20;

/// The client API of a homeserver, with a login.
#[async_trait]
pub trait Homeserver: Send + Sync {
    /// Sends a request and gives the answer. `path` comes after
    /// `/_matrix/client/v3/`.
    async fn ask(&self, method: Method, path: &[&str], query: &[(&str, &str)]) -> Result<Value>;
}

/// What a request does, with its body.
pub enum Method {
    Get,
    Post(Value),
    Put(Value),
}

/// By which way the phone hears of messages.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Way {
    /// Apple's push service.
    Apple,
    /// Google's.
    Google,
    /// The user's UnifiedPush distributor.
    UnifiedPush,
    /// The app's own connection.
    OwnConnection,
}

impl Way {
    /// The step that the results are about.
    fn step(self) -> &'static str {
        match self {
            Self::Apple => "notice_apple",
            Self::Google => "notice_google",
            Self::UnifiedPush => "notice_unified_push",
            Self::OwnConnection => "notice_own_connection",
        }
    }
}

/// A test that is under way. It names a room, so it never leaves the phone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Plan {
    /// Where the messages come.
    pub room: RoomId,
    /// How the phone is to hear of them.
    pub way: Way,
    /// How many there will be.
    pub messages: u32,
    /// From when on none can come any more that counts.
    pub until: Timestamp,
}

/// Has the server send `messages` messages from the account of `sender` to
/// `user`, the one of `receiver`, the first in a minute and the others spread
/// over `time` by chance.
///
/// Fails with `M_FORBIDDEN` when the server does not send anything later.
#[allow(clippy::too_many_arguments, reason = "two accounts and what to plan")]
pub async fn plan(
    sender: &dyn Homeserver,
    receiver: &dyn Homeserver,
    user: &UserId,
    way: Way,
    messages: u32,
    time: Duration,
    clock: &dyn Clock,
    rng: &dyn Rng,
) -> Result<Plan> {
    // What a private chat of the app looks like: the server takes no other
    // rooms (usir_synapse.dm.template).
    let state = |kind: &str, content: Value| json!({ "type": kind, "state_key": "", "content": content });
    let chat = json!({
        "preset": "private_chat",
        "is_direct": true,
        "invite": [user],
        "initial_state": [
            state("m.room.encryption", json!({ "algorithm": "m.megolm.v1.aes-sha2" })),
            state("org.usir.dm", json!({ "v": 1 })),
        ],
    });
    let chat = sender.ask(Method::Post(chat), &["createRoom"], &[]).await?;
    let room = text(&chat, "room_id")?;
    receiver.ask(Method::Post(json!({})), &["join", room], &[]).await?;

    let slice = time / messages.max(1);
    for number in 0..messages {
        let after = match number {
            0 => FIRST_AFTER,
            _ => FIRST_AFTER.max(slice * number + slice.mul_f64(rng.next_f64())),
        };
        let after = after.as_millis().to_string();
        let content = json!({ "msgtype": "m.text", "body": "." });
        let path = ["rooms", room, "send", MESSAGE, &number.to_string()];
        let query = [("org.matrix.msc4140.delay", after.as_str())];
        sender.ask(Method::Put(content), &path, &query).await?;
    }
    Ok(Plan {
        room: room.into(),
        way,
        messages,
        until: clock.now() + time.max(FIRST_AFTER) + LOST_AFTER,
    })
}

/// How the messages of `plan` have come until now, the oldest first: how long
/// after the server had sent it the phone heard of each, or `missing`.
/// `arrived` is what the native code has written: on every line the ID of a
/// message and the time, in milliseconds since the epoch. Those that may
/// still come are left out.
pub async fn measure(
    receiver: &dyn Homeserver,
    plan: &Plan,
    arrived: &str,
    clock: &dyn Clock,
) -> Result<Vec<Measurement>> {
    let room = plan.room.as_str();
    let arrived = read(arrived);
    // The clocks of phones are off by seconds, some by minutes.
    let ahead = server_is_ahead(receiver, room, clock).await?;
    let now = clock.now().as_millis() + ahead;
    let mut results = Vec::new();
    for (event, sent) in sent(receiver, room).await? {
        let result = |at: i64, error: Option<&str>| Measurement {
            step: plan.way.step(),
            ms: (at + ahead - sent).max(0) as f64,
            at: Timestamp::from_millis(at),
            family: None,
            error: error.map(str::to_owned),
        };
        match arrived.get(&event) {
            Some(at) => results.push(result(*at, None)),
            None if now - sent < LOST_AFTER.as_millis() as i64 => {}
            None => results.push(result(now - ahead, Some("missing"))),
        }
    }
    Ok(results)
}

/// The first time counts: the push services send some more than once. The
/// system may have ended the app while it wrote, so a line that cannot be read
/// is left out.
fn read(arrived: &str) -> HashMap<EventId, i64> {
    let mut read = HashMap::new();
    for line in arrived.lines() {
        if let Some((event, at)) = line.split_once(' ')
            && let Ok(at) = at.parse()
        {
            read.entry(event.into()).or_insert(at);
        }
    }
    read
}

/// The messages in `room` and when the server has sent them, the oldest first.
async fn sent(receiver: &dyn Homeserver, room: &str) -> Result<Vec<(EventId, i64)>> {
    let filter = json!({ "types": [MESSAGE] }).to_string();
    let (mut sent, mut from) = (Vec::new(), None::<String>);
    for _ in 0..PAGES {
        let mut query = vec![("dir", "b"), ("limit", PAGE), ("filter", filter.as_str())];
        query.extend(from.as_deref().map(|from| ("from", from)));
        let page = receiver.ask(Method::Get, &["rooms", room, "messages"], &query).await?;
        for event in page["chunk"].as_array().into_iter().flatten() {
            sent.push((text(event, "event_id")?.into(), time(event)?));
        }
        from = page["end"].as_str().map(str::to_owned);
        if from.is_none() {
            break;
        }
    }
    sent.reverse();
    Ok(sent)
}

/// By how many milliseconds the clock of the server is ahead of the phone's.
/// It says so in an event that the phone sends itself.
async fn server_is_ahead(receiver: &dyn Homeserver, room: &str, clock: &dyn Clock) -> Result<i64> {
    let before = clock.now().as_millis();
    let path = ["rooms", room, "send", CLOCK, &before.to_string()];
    let event = receiver.ask(Method::Put(json!({})), &path, &[]).await?;
    let after = clock.now().as_millis();
    let path = ["rooms", room, "event", text(&event, "event_id")?];
    let there = time(&receiver.ask(Method::Get, &path, &[]).await?)?;
    Ok(there - (before + after) / 2)
}

fn text<'a>(answer: &'a Value, field: &str) -> Result<&'a str> {
    answer[field].as_str().ok_or_else(unreadable)
}

fn time(event: &Value) -> Result<i64> {
    event["origin_server_ts"].as_i64().ok_or_else(unreadable)
}

fn unreadable() -> UsirError {
    UsirError::internal("measure notices: the server sent something that cannot be read")
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use futures::executor::block_on;
    use usir_testkit::clock::ManualClock;
    use usir_testkit::platform::SeededRng;

    use super::*;

    const HOUR: Duration = Duration::from_secs(60 * 60);

    /// A homeserver with one room. It is `ahead` milliseconds ahead of the
    /// phone, and sends nothing later when `never_later`.
    #[derive(Default)]
    struct Server {
        clock: ManualClock,
        ahead: i64,
        never_later: bool,
        asked: Mutex<Vec<String>>,
        /// Those of [`MESSAGE`] with the time of the server, the oldest first.
        messages: Vec<(&'static str, i64)>,
    }

    #[async_trait]
    impl Homeserver for Server {
        async fn ask(&self, method: Method, path: &[&str], query: &[(&str, &str)]) -> Result<Value> {
            let now = self.clock.now().as_millis() + self.ahead;
            let (method, body) = match method {
                Method::Get => ("GET", Value::Null),
                Method::Post(body) => ("POST", body),
                Method::Put(body) => ("PUT", body),
            };
            self.asked.lock().unwrap().push(format!("{method} {}", path.join("/")));
            match path {
                ["createRoom"] => {
                    assert_eq!(body["invite"], json!(["@anna:a.usir.test"]));
                    assert_eq!(body["initial_state"][1]["type"], "org.usir.dm");
                    Ok(json!({ "room_id": "!room" }))
                }
                ["join", "!room"] => Ok(json!({ "room_id": "!room" })),
                ["rooms", "!room", "send", MESSAGE, _] if self.never_later => Err(UsirError::from_answer(
                    "send",
                    403,
                    &serde_json::from_value(json!({ "errcode": "M_FORBIDDEN" })).unwrap(),
                )),
                ["rooms", "!room", "send", MESSAGE, _] => {
                    assert_eq!(query.len(), 1);
                    assert_eq!(query[0].0, "org.matrix.msc4140.delay");
                    self.asked.lock().unwrap().push(query[0].1.to_owned());
                    Ok(json!({ "delay_id": "1" }))
                }
                ["rooms", "!room", "send", CLOCK, _] => Ok(json!({ "event_id": "$clock" })),
                ["rooms", "!room", "event", "$clock"] => Ok(json!({ "event_id": "$clock", "origin_server_ts": now })),
                ["rooms", "!room", "messages"] => {
                    // Two on each page, the newest first.
                    let from = query.iter().find(|(name, _)| *name == "from");
                    let from: usize = from.map_or(0, |(_, from)| from.parse().unwrap());
                    let event = |(id, at): &(&str, i64)| json!({ "event_id": id, "origin_server_ts": at });
                    let page: Vec<_> = self.messages.iter().rev().skip(from).take(2).map(event).collect();
                    let mut answer = json!({ "chunk": page });
                    if from + 2 < self.messages.len() {
                        answer["end"] = json!((from + 2).to_string());
                    }
                    Ok(answer)
                }
                _ => panic!("{method} {path:?}"),
            }
        }
    }

    fn plan_with(server: &Server) -> Result<Plan> {
        let anna = "@anna:a.usir.test".into();
        let (clock, rng) = (&server.clock, SeededRng::new(1));
        block_on(plan(server, server, &anna, Way::Google, 4, 4 * HOUR, clock, &rng))
    }

    #[test]
    fn the_messages_are_spread_over_the_time() {
        let server = Server::default();
        let plan = plan_with(&server).unwrap();
        assert_eq!(
            plan,
            Plan {
                room: "!room".into(),
                way: Way::Google,
                messages: 4,
                until: server.clock.now() + 4 * HOUR + LOST_AFTER,
            }
        );
        let asked = server.asked.into_inner().unwrap();
        assert_eq!(asked[..2], ["POST createRoom", "POST join/!room"]);
        let delays: Vec<u64> = asked[2..].iter().filter_map(|asked| asked.parse().ok()).collect();
        assert_eq!(delays.len(), 4);
        assert_eq!(delays[0], 60_000);
        for (hour, delay) in delays.iter().enumerate().skip(1) {
            assert_eq!(delay / 3_600_000, hour as u64, "{delays:?}");
        }
    }

    #[test]
    fn a_server_that_sends_nothing_later_says_so() {
        let server = Server {
            never_later: true,
            ..Server::default()
        };
        assert_eq!(plan_with(&server).unwrap_err().code, "M_FORBIDDEN");
    }

    #[test]
    fn it_tells_how_late_each_came_and_which_did_not() {
        let now = 1_790_000_000_000;
        let clock = ManualClock::default();
        clock.set(Timestamp::from_millis(now));
        // By the server's clock, which is five seconds ahead.
        let sent = |before: i64| now + 5_000 - before;
        let server = Server {
            clock: clock.clone(),
            ahead: 5_000,
            messages: vec![
                ("$first", sent(3_600_000)),
                ("$lost", sent(1_800_000)),
                ("$late", sent(1_200_000)),
                ("$may_come", sent(60_000)),
                ("$just_now", sent(30_000)),
            ],
            ..Server::default()
        };
        let plan = Plan {
            room: "!room".into(),
            way: Way::OwnConnection,
            messages: 6,
            until: Timestamp::from_millis(now + 1_000),
        };
        let arrived = [
            format!("$first {}", now - 3_600_000 + 250),
            // Once more, and one of another room.
            format!("$first {}", now - 3_500_000),
            format!("$other {}", now - 1_500_000),
            format!("$late {}", now - 1_200_000 + 420_000),
            format!("$just_now {}", now - 30_000 + 900),
            // The app was ended while it wrote.
            "$may".to_owned(),
        ];
        let results = block_on(measure(&server, &plan, &arrived.join("\n"), &clock)).unwrap();
        assert!(results.iter().all(|result| result.step == "notice_own_connection"));
        let results: Vec<_> = results.into_iter().map(|result| (result.ms, result.error)).collect();
        assert_eq!(
            results,
            [
                (250.0, None),
                (1_800_000.0, Some("missing".to_owned())),
                (420_000.0, None),
                (900.0, None),
            ]
        );
    }
}
