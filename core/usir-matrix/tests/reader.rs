// SPDX-License-Identifier: AGPL-3.0-only

//! What `MatrixReader` opens and asks for, against a small server in the
//! test. Whether it reads real messages, beside a running app too, is in
//! `devserver/reader.rs`.

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use serde_json::{Value, json};
use usir_matrix::{MatrixClient, MatrixConfig, MatrixReader};
use usir_types::error::codes;
use usir_types::matrix::{EventEncryption, EventReader, KeyRule, RoomEvent, Session};
use usir_types::{DeviceId, ErrorKind, EventId, MasterKey, MatrixGateway, Result, RoomId, UserId};

const ALICE: &str = "@alice:example.org";
const BOB: &str = "@bob:example.org";
const MALLORY: &str = "@mallory:example.org";
const ROOM: &str = "!room:example.org";
const EVENT: &str = "$event";
const KEY: [u8; 32] = [7; 32];

/// The status, further header lines and the body of an answer.
type Answer = (u16, String, String);

/// A homeserver that answers what is asked of a room as it was told to, and
/// everything else as for an account without rooms.
#[derive(Clone)]
struct Server {
    url: String,
    event: Arc<Mutex<Answer>>,
    /// The first lines of the requests since the last [`Self::requests`].
    asked: Arc<Mutex<Vec<String>>>,
}

impl Server {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("listen");
        let server = Self {
            url: format!("http://{}", listener.local_addr().expect("address")),
            event: Arc::default(),
            asked: Arc::default(),
        };
        let serving = server.clone();
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let server = serving.clone();
                thread::spawn(move || server.serve(stream));
            }
        });
        server
    }

    fn answer_event(&self, status: u16, headers: &str, body: String) {
        *self.event.lock().expect("the answer") = (status, headers.to_owned(), body);
    }

    /// The server has `event`, with the ID that the tests ask for.
    fn has(&self, mut event: Value) {
        event["event_id"] = json!(EVENT);
        event["origin_server_ts"] = json!(1);
        self.answer_event(200, "", event.to_string());
    }

    /// What was asked since the last call, without the names of the account.
    fn requests(&self) -> Vec<String> {
        std::mem::take(&mut *self.asked.lock().expect("the requests"))
    }

    /// Answers the requests of one connection until the client closes it.
    fn serve(&self, stream: TcpStream) {
        let mut writer = stream.try_clone().expect("the connection");
        let mut reader = BufReader::new(stream);
        loop {
            let mut head = Vec::new();
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 {
                    return;
                }
                if line == "\r\n" {
                    break;
                }
                head.push(line);
            }
            let length = head.iter().find_map(|line| {
                line.to_ascii_lowercase()
                    .strip_prefix("content-length:")?
                    .trim()
                    .parse()
                    .ok()
            });
            std::io::copy(
                &mut std::io::Read::take(&mut reader, length.unwrap_or(0)),
                &mut std::io::sink(),
            )
            .expect("the body");
            let line = head[0].trim_end_matches(" HTTP/1.1\r\n").to_owned();
            let (status, headers, body) = self.answer(&line);
            self.asked.lock().expect("the requests").push(line);
            let answer = format!(
                "HTTP/1.1 {status} Answer\r\nContent-Type: application/json\r\n{headers}Content-Length: {}\r\n\r\n{body}",
                body.len()
            );
            // A client may stop reading an answer that is too long for it.
            if writer.write_all(answer.as_bytes()).is_err() {
                return;
            }
        }
    }

    fn answer(&self, line: &str) -> Answer {
        let body = if line.contains("/versions") {
            json!({ "versions": ["v1.1", "v1.6", "v1.11"] })
        } else if line.contains("/keys/upload") {
            json!({ "one_time_key_counts": { "signed_curve25519": 50 } })
        } else if line.contains("/sync") {
            json!({ "next_batch": "after the app's sync" })
        } else if line.contains("/event/") || line.contains("/state/") {
            return self.event.lock().expect("the answer").clone();
        } else {
            json!({})
        };
        (200, String::new(), body.to_string())
    }
}

fn session(device: &str) -> Session {
    Session {
        user_id: UserId::new(ALICE),
        device_id: DeviceId::new(device),
        access_token: "token".to_owned(),
        refresh_token: Some("refresh".to_owned()),
    }
}

/// Where the app of alice's phone has synced once and was ended. What the app
/// was still asking for by then went to a server of its own, not to `server`.
async fn phone(server: &Server) -> (tempfile::TempDir, MatrixConfig) {
    let dir = tempfile::tempdir().expect("a directory");
    let config = MatrixConfig::new(&Server::start().url, dir.path());
    let app = MatrixClient::new(config, &KEY).await.expect("open the client");
    app.restore_session(session("PHONE"))
        .await
        .expect("restore the session");
    app.sync_once(Duration::ZERO).await.expect("sync");
    drop(app);
    let config = MatrixConfig::new(&server.url, dir.path());
    (dir, config)
}

async fn read(config: &MatrixConfig, rule: &KeyRule) -> Result<RoomEvent> {
    read_named(config, ROOM, EVENT, rule).await
}

async fn read_named(config: &MatrixConfig, room: &str, event: &str, rule: &KeyRule) -> Result<RoomEvent> {
    let reader = MatrixReader::open(config, &KEY, &session("PHONE")).await;
    let reader = reader.expect("open the reader");
    reader.event(&RoomId::new(room), &EventId::new(event), rule).await
}

fn community() -> KeyRule {
    KeyRule::Community {
        space: RoomId::new("!space:example.org"),
    }
}

fn message_from(sender: &str) -> Value {
    json!({ "type": "m.room.message", "sender": sender, "content": { "msgtype": "m.text", "body": "hi" } })
}

fn with_an_unknown_key() -> Value {
    json!({
        "type": "m.room.encrypted",
        "sender": BOB,
        "content": {
            "algorithm": "m.megolm.v1.aes-sha2",
            "ciphertext": "AwgAEnACgAkLmt6qF84IK++J7UDH2Za1YVchHyprqTqsg",
            "session_id": "unknown",
        },
    })
}

/// The app changes its stores to the form of a new version, not the reader,
/// and the reader never makes new keys for a device that has none.
#[test]
fn opens_only_what_the_app_left() {
    usir_testkit::block_on(async {
        let server = Server::start();
        let (dir, config) = phone(&server).await;
        let open = async |key: &[u8; 32], device: &str| {
            let opened = MatrixReader::open(&config, key, &session(device)).await;
            opened.map(|_| ()).map_err(|error| error.kind)
        };
        assert_eq!(open(&KEY, "PHONE").await, Ok(()));
        assert_eq!(open(&KEY, "OTHER").await, Err(ErrorKind::Unauthorized));
        assert_eq!(open(&[8; 32], "PHONE").await, Err(ErrorKind::Internal));

        let version = dir.path().join("sdk-version");
        let ours = std::fs::read(&version).expect("the app noted its version");
        std::fs::write(&version, "matrix-sdk 0.1.0").expect("write");
        assert_eq!(open(&KEY, "PHONE").await, Err(ErrorKind::Conflict));
        std::fs::remove_file(&version).expect("delete");
        assert_eq!(open(&KEY, "PHONE").await, Err(ErrorKind::Conflict));
        std::fs::write(&version, ours).expect("write");
        assert_eq!(open(&KEY, "PHONE").await, Ok(()));

        let nothing = tempfile::tempdir().expect("a directory");
        let empty = MatrixConfig::new(&server.url, nothing.path());
        let opened = MatrixReader::open(&empty, &KEY, &session("PHONE")).await;
        assert_eq!(opened.err().map(|error| error.kind), Some(ErrorKind::Conflict));
        let left = std::fs::read_dir(nothing.path()).expect("the directory").count();
        assert_eq!(left, 0, "the reader made a store");
        assert_eq!(server.requests(), [""; 0], "opening asks the server for nothing");
    });
}

/// The app takes its stores away when they are damaged, to have new ones, and
/// its note with them. It may do so while a message is on its way to the
/// reader, which then makes no empty one in their place.
#[test]
fn makes_no_store_in_place_of_the_app() {
    usir_testkit::block_on(async {
        let server = Server::start();
        let (dir, config) = phone(&server).await;
        server.has(with_an_unknown_key());
        let reader = MatrixReader::open(&config, &KEY, &session("PHONE")).await;
        let reader = reader.expect("open the reader");
        let others = || {
            let files = std::fs::read_dir(dir.path()).expect("the directory");
            let paths = files.map(|file| file.expect("a file").path());
            let is_other = |path: &PathBuf| !path.to_string_lossy().contains("crypto");
            paths.filter(is_other).collect::<Vec<_>>()
        };
        for file in others() {
            std::fs::remove_file(file).expect("delete");
        }
        let found = reader
            .event(&RoomId::new(ROOM), &EventId::new(EVENT), &community())
            .await;
        assert_eq!(found.err().map(|error| error.kind), Some(ErrorKind::Conflict));
        assert!(others().is_empty(), "the reader made a store");
        assert_eq!(server.requests().len(), 1, "it has asked for the message only");
    });
}

/// In a direct chat only the two themselves are heard; a message in the
/// clear comes as what it is, for the caller to compare with the rule.
#[test]
fn a_direct_chat_shows_only_its_two() {
    usir_testkit::block_on(async {
        let server = Server::start();
        let (_dir, config) = phone(&server).await;
        let direct = KeyRule::Direct {
            peer: UserId::new(BOB),
            master_key: MasterKey::new("bob's"),
        };
        for (sender, rule, shown) in [
            (ALICE, &direct, true),
            (BOB, &direct, true),
            (MALLORY, &direct, false),
            (MALLORY, &community(), true),
            (MALLORY, &KeyRule::Unencrypted, true),
        ] {
            server.has(message_from(sender));
            match read(&config, rule).await {
                Ok(event) => {
                    assert!(shown, "{sender} is shown");
                    assert_eq!(event.sender, UserId::new(sender));
                    assert_eq!(event.content["body"], "hi");
                    assert_eq!(event.encryption, EventEncryption::Plain);
                }
                Err(error) => {
                    assert!(!shown, "{sender} is not shown: {error:?}");
                    assert_eq!(
                        (error.kind, error.code.as_str()),
                        (ErrorKind::NotFound, codes::M_NOT_FOUND)
                    );
                }
            }
            let asked = server.requests();
            assert_eq!(asked.len(), 1, "one request for a message in the clear: {asked:?}");
        }
    });
}

/// Without the room key it asks once for the to-device messages that wait
/// for the app, from where the app's own sync ended, and shows nobody online.
/// It sends nothing.
#[test]
fn asks_for_waiting_keys_and_sends_nothing() {
    usir_testkit::block_on(async {
        let server = Server::start();
        let (_dir, config) = phone(&server).await;
        server.has(with_an_unknown_key());
        let event = read(&config, &community()).await.expect("the event");
        assert_eq!(event.encryption, EventEncryption::UnableToDecrypt);
        assert_eq!(event.event_type, "m.room.encrypted");
        let asked = server.requests();
        let [event, sync] = asked.as_slice() else {
            panic!("two requests expected: {asked:?}");
        };
        assert!(event.starts_with("GET /_matrix/client/v3/rooms/"), "{event}");
        assert!(sync.starts_with("GET /_matrix/client/v3/sync?"), "{sync}");
        for part in [
            "since=after+the+app%27s+sync",
            "timeout=0",
            "set_presence=offline",
            "filter=",
        ] {
            assert!(sync.contains(part), "{part} is missing: {sync}");
        }

        // No key would help with one that has no ciphertext.
        server.has(json!({ "type": "m.room.encrypted", "sender": BOB, "content": {} }));
        let event = read(&config, &community()).await.expect("the event");
        assert_eq!(event.encryption, EventEncryption::UnableToDecrypt);
        assert_eq!(server.requests().len(), 1);
    });
}

/// A deleted message is not there, encrypted or not, and nothing is asked for
/// it.
#[test]
fn deleted_messages_are_not_found() {
    usir_testkit::block_on(async {
        let server = Server::start();
        let (_dir, config) = phone(&server).await;
        for event_type in ["m.room.encrypted", "m.room.message"] {
            server.has(json!({
                "type": event_type,
                "sender": BOB,
                "content": {},
                "unsigned": { "redacted_because": { "type": "m.room.redaction", "sender": BOB } },
            }));
            let error = read(&config, &community()).await.expect_err("a deleted message");
            assert_eq!(
                (error.kind, error.code.as_str()),
                (ErrorKind::NotFound, codes::M_NOT_FOUND)
            );
            assert_eq!(server.requests().len(), 1);
        }
    });
}

/// It gives up at the first refusal: no new token and no second try.
#[test]
fn an_ended_session_stays_ended() {
    usir_testkit::block_on(async {
        let server = Server::start();
        let (_dir, config) = phone(&server).await;
        let refusal = json!({ "errcode": "M_UNKNOWN_TOKEN", "error": "Expired", "soft_logout": true });
        server.answer_event(401, "", refusal.to_string());
        let error = read(&config, &community()).await.expect_err("a refusal");
        assert_eq!(
            (error.kind, error.code.as_str()),
            (ErrorKind::Unauthorized, codes::M_UNKNOWN_TOKEN)
        );
        assert_eq!(server.requests().len(), 1);
    });
}

/// For somebody whom the app does not know yet.
#[test]
fn asks_the_server_for_the_name_of_a_member() {
    usir_testkit::block_on(async {
        let server = Server::start();
        let (_dir, config) = phone(&server).await;
        let reader = MatrixReader::open(&config, &KEY, &session("PHONE")).await;
        let reader = reader.expect("open the reader");
        let refusal = |code: &str| json!({ "errcode": code, "error": "" });
        for (status, answer, name) in [
            (
                200,
                json!({ "membership": "join", "displayname": "Bob" }),
                Ok(Some("Bob")),
            ),
            (200, json!({ "membership": "join" }), Ok(None)),
            (200, json!({ "membership": "join", "displayname": 5 }), Ok(None)),
            (404, refusal(codes::M_NOT_FOUND), Ok(None)),
            (403, refusal(codes::M_FORBIDDEN), Err(ErrorKind::Forbidden)),
        ] {
            server.answer_event(status, "", answer.to_string());
            let found = reader.member_name(&RoomId::new(ROOM), &UserId::new(BOB)).await;
            let found = found.map_err(|error| error.kind);
            assert_eq!(found, name.map(|name| name.map(str::to_owned)), "{answer}");
            let path = format!("GET /_matrix/client/v3/rooms/{ROOM}/state/m.room.member/{BOB}");
            assert_eq!(server.requests(), [path]);
        }
    });
}

/// Neither an endless answer nor another server's address gets it to do more
/// than it should: the token goes to the own server only.
#[test]
fn distrusts_strange_answers() {
    usir_testkit::block_on(async {
        let server = Server::start();
        let (_dir, config) = phone(&server).await;

        let mut long = message_from(BOB);
        long["unsigned"] = json!("x".repeat(600 * 1024));
        server.has(long);
        let error = read(&config, &community()).await.expect_err("too long");
        assert_eq!(error.kind, ErrorKind::Internal);

        let elsewhere = Server::start();
        elsewhere.has(message_from(BOB));
        let moved = format!("Location: {}/_matrix/client/v3/rooms/r/event/e\r\n", elsewhere.url);
        server.answer_event(302, &moved, "{}".to_owned());
        read(&config, &community()).await.expect_err("a redirect");
        assert_eq!(elsewhere.requests(), [""; 0], "the other server was asked");

        // Another message than the one that was asked for.
        let mut other = message_from(BOB);
        other["event_id"] = json!("$other");
        other["origin_server_ts"] = json!(1);
        server.answer_event(200, "", other.to_string());
        let error = read(&config, &community()).await.expect_err("another event");
        assert_eq!(error.kind, ErrorKind::Internal);

        for (room, event) in [("", EVENT), (ROOM, ""), (ROOM, ".."), ("..", EVENT)] {
            server.requests();
            let read = read_named(&config, room, event, &community()).await;
            assert_eq!(read.expect_err("no such ID").kind, ErrorKind::InvalidInput);
            assert_eq!(server.requests(), [""; 0]);
        }
    });
}
