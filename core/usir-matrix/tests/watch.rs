// SPDX-License-Identifier: AGPL-3.0-only

//! What `MatrixWatch` asks a homeserver, against a small server in the test.
//! What a real one answers to that is in `devserver/watch.rs`.

use std::collections::{HashSet, VecDeque};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::pin::pin;
use std::slice::from_ref;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use futures::future::{Either, select};
use serde_json::{Value, json};
use tokio::sync::Notify;
use usir_matrix::MatrixWatch;
use usir_types::matrix::Session;
use usir_types::push::{Arrived, MOST_ARRIVED, Watch};
use usir_types::{DeviceId, ErrorKind, EventId, RoomId, Timestamp, UserId};

/// How long a question may take that the server does not answer.
const LIMIT: Duration = Duration::from_secs(270);

/// One request as the server got it.
#[derive(Debug)]
struct Asked {
    /// Which connection it came over, counted from 0.
    connection: usize,
    /// The method and the address.
    line: String,
    token: String,
    body: Value,
}

/// A homeserver that gives the answers it was told to, one after the other,
/// and says nothing more once they are used up.
#[derive(Clone)]
struct Server {
    url: String,
    answers: Arc<Mutex<VecDeque<(u16, Value)>>>,
    /// Told of every request that gets no answer.
    is_silent: Arc<Notify>,
    asked: Arc<Mutex<Vec<Asked>>>,
}

impl Server {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("listen");
        let server = Self {
            url: format!("http://{}", listener.local_addr().expect("address")),
            answers: Arc::default(),
            is_silent: Arc::default(),
            asked: Arc::default(),
        };
        let serving = server.clone();
        thread::spawn(move || {
            for (connection, stream) in listener.incoming().flatten().enumerate() {
                let server = serving.clone();
                thread::spawn(move || server.serve(connection, &stream));
            }
        });
        server
    }

    fn will_answer(&self, status: u16, body: Value) {
        self.answers.lock().expect("the answers").push_back((status, body));
    }

    /// The requests since the last call.
    fn asked(&self) -> Vec<Asked> {
        std::mem::take(&mut *self.asked.lock().expect("the requests"))
    }

    fn serve(&self, connection: usize, mut stream: &TcpStream) {
        let mut reader = BufReader::new(stream);
        while let Some(asked) = read(connection, &mut reader) {
            self.asked.lock().expect("the requests").push(asked);
            let answer = self.answers.lock().expect("the answers").pop_front();
            let Some((status, body)) = answer else {
                self.is_silent.notify_one();
                // Waits until the client has given up.
                let _ = reader.read(&mut [0]);
                return;
            };
            let body = body.to_string();
            let length = body.len();
            write!(
                stream,
                "HTTP/1.1 {status} Answer\r\nContent-Length: {length}\r\n\r\n{body}"
            )
            .expect("answer");
        }
    }
}

/// The next request of a connection; `None` when the client has closed it.
fn read(connection: usize, reader: &mut impl BufRead) -> Option<Asked> {
    let mut head = Vec::new();
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap_or(0) == 0 {
            return None;
        }
        if line == "\r\n" {
            break;
        }
        head.push(line.trim_end().to_owned());
    }
    let header = |name: &str| {
        let mut values = head.iter().filter_map(|line| line.split_once(": "));
        let found = values.find(|(found, _)| found.eq_ignore_ascii_case(name));
        found.map(|(_, value)| value.to_owned()).unwrap_or_default()
    };
    let mut body = vec![0; header("content-length").parse().unwrap_or(0)];
    reader.read_exact(&mut body).expect("the body");
    Some(Asked {
        connection,
        line: head[0].trim_end_matches(" HTTP/1.1").to_owned(),
        token: header("authorization"),
        body: serde_json::from_slice(&body).unwrap_or_default(),
    })
}

fn watch(server: &Server) -> MatrixWatch {
    let session = Session {
        user_id: UserId::new("@alice:example.org"),
        device_id: DeviceId::new("PHONE"),
        access_token: "token".to_owned(),
        refresh_token: None,
    };
    MatrixWatch::new(&server.url, &session)
}

/// An answer to a question, with the next position.
fn news(position: &str, rooms: Value) -> Value {
    json!({ "pos": position, "rooms": rooms, "extensions": {} })
}

/// The same with the push rules of the account.
fn rules(position: &str, rooms: Value, rules: Value) -> Value {
    let mut news = news(position, rooms);
    news["extensions"]["account_data"]["global"] = json!([
        { "type": "m.direct", "content": {} },
        { "type": "m.push_rules", "content": { "global": rules } },
    ]);
    news
}

fn arrived(room: &str, event: &str, at: i64) -> Arrived {
    Arrived {
        room_id: RoomId::new(room),
        event_id: EventId::new(event),
        at: Timestamp::from_millis(at),
    }
}

/// `GET /notifications` with these, the newest first.
fn notifications(found: &[Arrived]) -> Value {
    let entries: Vec<Value> = found
        .iter()
        .map(|found| {
            json!({
                "actions": ["notify"],
                "event": { "event_id": found.event_id, "type": "m.room.encrypted", "content": {} },
                "profile_tag": null,
                "read": false,
                "room_id": found.room_id,
                "ts": found.at,
            })
        })
        .collect();
    json!({ "notifications": entries, "next_token": "more" })
}

/// Which rooms the question wants the latest events of: those of the whole
/// list, and those that it names.
fn heard(question: &Value) -> (u64, Vec<String>) {
    let named = question["room_subscriptions"].as_object().expect("the named rooms");
    for room in named.values() {
        assert_eq!(room["timeline_limit"], 1);
    }
    let list = &question["lists"]["rooms"]["timeline_limit"];
    (list.as_u64().expect("a number"), named.keys().cloned().collect())
}

/// It learns the rooms and which of them are muted from the answers. As long
/// as none is, it names none.
#[test]
fn waits_for_the_rooms_that_bring_notices() {
    usir_testkit::block_on(async {
        let server = Server::start();
        let mut watch = watch(&server);
        let nothing_muted = json!({
            "override": [
                { "rule_id": ".m.rule.master", "enabled": false, "actions": [], "conditions": [] },
                {
                    "rule_id": ".m.rule.is_user_mention",
                    "enabled": true,
                    "actions": ["notify", { "set_tweak": "highlight" }],
                    "conditions": [{ "kind": "event_property_contains", "key": "k", "value": "v" }],
                },
                // Not about everything in the room.
                {
                    "rule_id": "org.usir.a",
                    "enabled": true,
                    "actions": [],
                    "conditions": [
                        { "kind": "event_match", "key": "room_id", "pattern": "!a:example.org" },
                        { "kind": "event_match", "key": "type", "pattern": "m.reaction" },
                    ],
                },
                // Another app has switched it off.
                {
                    "rule_id": "org.usir.b",
                    "enabled": false,
                    "actions": [],
                    "conditions": [{ "kind": "event_match", "key": "room_id", "pattern": "!b:example.org" }],
                },
            ],
            // Louder than the others.
            "room": [{ "rule_id": "!c:example.org", "enabled": true, "actions": ["notify", { "set_tweak": "sound" }] }],
        });
        let rooms = json!({
            "!a:example.org": { "initial": true },
            "!b:example.org": { "initial": true },
            "!c:example.org": { "initial": true },
            "!invitation:example.org": { "initial": true, "invite_state": [] },
        });
        server.will_answer(200, rules("1", rooms, nothing_muted));
        // The time is over, and nothing has happened.
        server.will_answer(200, news("2", json!({})));
        let muted = json!({
            "override": [{
                "rule_id": "org.usir.a",
                "enabled": true,
                "actions": [],
                "conditions": [{ "kind": "event_match", "key": "room_id", "pattern": "!a:example.org" }],
            }],
            "room": [
                { "rule_id": "!b:example.org", "enabled": true, "actions": [] },
                // Left long ago.
                { "rule_id": "!gone:example.org", "enabled": true, "actions": ["dont_notify"] },
            ],
        });
        server.will_answer(200, rules("3", json!({}), muted));
        server.will_answer(200, news("4", json!({ "!d:example.org": { "initial": true } })));
        server.will_answer(200, news("5", json!({})));
        for _ in 0..5 {
            watch.wait(LIMIT).await.expect("an answer");
        }

        let asked = server.asked();
        let lines: Vec<&str> = asked.iter().map(|asked| asked.line.as_str()).collect();
        let path = concat!(
            "POST /_matrix/client/unstable/org.matrix.simplified_msc3575/sync",
            "?timeout=270000&set_presence=offline"
        );
        let next = |position: u8| format!("{path}&pos={position}");
        assert_eq!(lines, [path, &next(1), &next(2), &next(3), &next(4)]);
        for question in &asked {
            assert_eq!(question.token, "Bearer token");
            assert_eq!(question.body["conn_id"], "org.usir.notices");
            let extensions: Vec<&String> = question.body["extensions"].as_object().expect("them").keys().collect();
            assert_eq!(extensions, ["account_data"], "the app's messages stay on the server");
        }
        // Most of the time all go over one. A question that follows an answer at once may find its
        // connection still busy, and takes another.
        let connections: HashSet<usize> = asked.iter().map(|question| question.connection).collect();
        assert!(connections.len() < asked.len(), "each has its own connection");
        let heard: Vec<(u64, Vec<String>)> = asked.iter().map(|asked| heard(&asked.body)).collect();
        let named = |rooms: &[&str]| (0, rooms.iter().map(|room| format!("!{room}:example.org")).collect());
        let all = (1, Vec::new());
        assert_eq!(
            heard,
            [all.clone(), all.clone(), all, named(&["c"]), named(&["c", "d"])]
        );
    });
}

/// The server has been started anew, or keeps no more connections for the
/// device.
#[test]
fn begins_anew_when_the_server_has_forgotten() {
    usir_testkit::block_on(async {
        let server = Server::start();
        let mut watch = watch(&server);
        server.will_answer(200, news("1", json!({})));
        let forgotten = json!({ "errcode": "M_UNKNOWN_POS", "error": "Unknown position" });
        server.will_answer(400, forgotten.clone());
        server.will_answer(200, news("7", json!({})));
        for _ in 0..2 {
            watch.wait(LIMIT).await.expect("an answer");
        }
        let positions = |asked: &[Asked]| -> Vec<Option<String>> {
            let position = |asked: &Asked| asked.line.split_once("&pos=").map(|(_, position)| position.to_owned());
            asked.iter().map(position).collect()
        };
        assert_eq!(positions(&server.asked()), [None, Some("1".to_owned()), None]);

        // A server that knows no position at all is not asked over and over.
        server.will_answer(400, forgotten.clone());
        server.will_answer(400, forgotten);
        let error = watch.wait(LIMIT).await.expect_err("no answer");
        assert_eq!(error.code, "M_UNKNOWN_POS");
        assert_eq!(positions(&server.asked()), [Some("7".to_owned()), None]);
    });
}

/// Nothing tells a phone that a connection has died while it slept.
#[test]
fn takes_a_new_connection_after_a_failure() {
    usir_testkit::block_on(async {
        let server = Server::start();
        let mut watch = watch(&server);
        server.will_answer(200, news("1", json!({})));
        watch.wait(LIMIT).await.expect("an answer");
        // The server says nothing, and whoever waits gives up.
        {
            let is_silent = pin!(server.is_silent.notified());
            let given_up = select(watch.wait(LIMIT), is_silent).await;
            assert!(matches!(given_up, Either::Right(_)), "an answer");
        }
        server.will_answer(200, news("2", json!({})));
        watch.wait(LIMIT).await.expect("an answer");
        server.will_answer(200, notifications(&[]));
        watch.arrived(None).await.expect("the list");
        server.will_answer(502, json!({}));
        let error = watch.wait(LIMIT).await.expect_err("a failure");
        assert_eq!(error.kind, ErrorKind::Unavailable);
        server.will_answer(401, json!({ "errcode": "M_UNKNOWN_TOKEN", "error": "" }));
        let error = watch.wait(LIMIT).await.expect_err("logged out");
        assert_eq!(error.kind, ErrorKind::Unauthorized);

        let asked = server.asked();
        let connections: Vec<usize> = asked.iter().map(|asked| asked.connection).collect();
        let is_new = |at: usize| connections[..at].iter().all(|before| *before < connections[at]);
        assert!(is_new(2) && is_new(5), "{connections:?}");
        // The question that was given up goes on where it was.
        assert!(asked[2].line.ends_with("&pos=1"), "{}", asked[2].line);
        assert!(asked[4].line.ends_with("&pos=2"), "{}", asked[4].line);
    });
}

/// The server lists all that ever brought a notice, the newest first.
#[test]
fn tells_what_has_arrived_since() {
    usir_testkit::block_on(async {
        let server = Server::start();
        let mut watch = watch(&server);
        let list = |limit: usize| format!("GET /_matrix/client/v3/notifications?limit={limit}");
        let [first, second, third] = [("$1", 10), ("$2", 20), ("$3", 30)].map(|(id, at)| arrived("!a:b", id, at));

        // The first time only where to begin.
        server.will_answer(200, notifications(std::slice::from_ref(&second)));
        assert_eq!(watch.arrived(None).await.expect("the list"), from_ref(&second));
        // Nothing new, and then one.
        server.will_answer(200, notifications(&[second.clone(), first.clone()]));
        assert_eq!(watch.arrived(Some(&second)).await.expect("the list"), []);
        server.will_answer(200, notifications(&[third.clone(), second.clone()]));
        assert_eq!(watch.arrived(Some(&second)).await.expect("the list"), from_ref(&third));
        let lines: Vec<String> = server.asked().into_iter().map(|asked| asked.line).collect();
        assert_eq!(lines, [list(1), list(2), list(2)]);

        // More than one: it looks further back.
        server.will_answer(200, notifications(&[third.clone(), second.clone()]));
        server.will_answer(200, notifications(&[third.clone(), second.clone(), first.clone()]));
        let found = watch.arrived(Some(&first)).await.expect("the list");
        assert_eq!(found, [third.clone(), second.clone()]);
        let lines: Vec<String> = server.asked().into_iter().map(|asked| asked.line).collect();
        assert_eq!(lines, [list(2), list(MOST_ARRIVED)]);

        // The server no longer lists the last one; its time still says where to
        // stop.
        server.will_answer(200, notifications(&[third.clone(), first.clone()]));
        assert_eq!(watch.arrived(Some(&second)).await.expect("the list"), from_ref(&third));
        assert_eq!(server.asked().len(), 1);
        // The clock of the server has been set back.
        let early = arrived("!a:b", "$early", 25);
        server.will_answer(200, notifications(&[early.clone(), third.clone()]));
        assert_eq!(watch.arrived(Some(&third)).await.expect("the list"), [early]);
    });
}

/// A server that is not to be trusted cannot fill the memory of the phone,
/// and an answer that makes no sense is an error like any other.
#[test]
fn reads_only_what_it_can() {
    usir_testkit::block_on(async {
        let server = Server::start();
        let mut watch = watch(&server);
        server.will_answer(200, json!({ "rooms": {} }));
        let error = watch.wait(LIMIT).await.expect_err("without a position");
        assert_eq!(error.kind, ErrorKind::Internal);
        server.will_answer(200, json!({ "notifications": [{ "room_id": "!a:b" }] }));
        let error = watch.arrived(None).await.expect_err("half an entry");
        assert_eq!(error.kind, ErrorKind::Internal);
        // Push rules of a kind that this app does not know mute nothing.
        server.will_answer(200, rules("1", json!({ "!a:b": {} }), json!({ "room": "all" })));
        watch.wait(LIMIT).await.expect("an answer");
        server.will_answer(200, news("2", json!({})));
        watch.wait(LIMIT).await.expect("an answer");
        let asked = server.asked();
        assert_eq!(heard(&asked[3].body), (1, Vec::new()));
    });
}
