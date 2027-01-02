// SPDX-License-Identifier: AGPL-3.0-only

//! What the client makes of a homeserver's answers, against a small server
//! in the test: no request is retried inside, errors keep the server's code,
//! with a code of our own only for a refused restricted join and for a
//! message that never left, a login sends the client nowhere else, no message
//! leaves in the clear because the server hides that a room is encrypted, a
//! sync can be given up as long as nothing of the answer is there, a phone
//! without space for one asks for none, one that ran out of space does not
//! fetch the same again and again, rooms that the server's list no longer has
//! are gone, a sync brings no more than this device needs, what it leaves out
//! of a new room can be had in full, members whom only the whole list of a
//! room names are known, a list that comes late or not at all does no harm,
//! a message asks itself for the devices that it waits for,
//! and the client goes on when the phone's storage has lost a part of what
//! the server has told it.

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::Path;
use std::pin::pin;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use futures::poll;
use matrix_sdk::reqwest::Url;
use matrix_sdk::ruma;
use matrix_sdk_base::crypto::OlmMachine;
use matrix_sdk_base::crypto::types::requests::AnyOutgoingRequest;
use serde_json::{Value, json};
use tokio::net::TcpSocket;
use usir_matrix::selfcheck::ask_versions;
use usir_matrix::{KeyRecipients, MatrixClient, MatrixConfig, mend};
use usir_testkit::clock::ManualClock;
use usir_types::archive::codes::STORAGE_FULL;
use usir_types::error::codes::{CANCELLED, CERTIFICATE_DATE, M_FORBIDDEN, M_LIMIT_EXCEEDED};
use usir_types::matrix::{
    CreateRoom, GapPage, KeyRule, KeyRuleAlert, Membership, OUTSIDE_COMMUNITY_AFTER, Session, SyncItem, TimelineGap,
    codes,
};
use usir_types::room_creation::created_room_id;
use usir_types::{
    CryptoGateway, DeviceId, ErrorKind, EventId, MasterKey, MatrixGateway, RoomId, Timestamp, UserId, UsirError,
};

const VERSIONS: &str =
    r#"{"versions":["v1.1","v1.2","v1.3","v1.4","v1.5","v1.6","v1.7","v1.8","v1.9","v1.10","v1.11","v1.12"]}"#;

const NOT_FOUND: &str = r#"{"errcode":"M_NOT_FOUND","error":"Not found"}"#;

/// The status and the body for a request line; [`NO_ANSWER`] breaks the
/// connection off.
type Answers = dyn Fn(&str) -> (u16, &'static str) + Send + Sync;

const NO_ANSWER: (u16, &str) = (0, "");

/// Writes the answer to a request line itself.
type Writes = dyn Fn(&str, &mut TcpStream) -> io::Result<()> + Send + Sync;

/// A homeserver that answers `/versions`, and every other request as it was
/// told to, and counts the requests whose path has `counted` in it.
struct TestServer {
    url: String,
    requests: Arc<AtomicUsize>,
    stopped: Arc<AtomicBool>,
    /// Takes the connections until the server is stopped.
    listening: Option<JoinHandle<()>>,
}

impl TestServer {
    /// Answers every request with `status` and `body`.
    fn answering(status: u16, body: &'static str, counted: &'static str) -> Self {
        Self::new(Arc::new(move |_: &str| (status, body)), counted)
    }

    fn new(answers: Arc<Answers>, counted: &'static str) -> Self {
        let whole = move |request: &str, stream: &mut TcpStream| match answers(request) {
            NO_ANSWER => Ok(()),
            (status, body) => stream.write_all(written(status, body).as_bytes()),
        };
        Self::writing(Arc::new(whole), counted)
    }

    fn writing(writes: Arc<Writes>, counted: &'static str) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("listen");
        let url = format!("http://{}", listener.local_addr().expect("address"));
        let requests = Arc::new(AtomicUsize::new(0));
        let stopped = Arc::new(AtomicBool::new(false));
        let (count, stop) = (Arc::clone(&requests), Arc::clone(&stopped));
        let listening = thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else {
                    return;
                };
                if stop.load(Ordering::SeqCst) {
                    return;
                }
                let (writes, count) = (Arc::clone(&writes), Arc::clone(&count));
                thread::spawn(move || answer(stream, &*writes, counted, &count));
            }
        });
        Self {
            url,
            requests,
            stopped,
            listening: Some(listening),
        }
    }

    /// From now on nobody can connect any more.
    fn stop(&mut self) {
        self.stopped.store(true, Ordering::SeqCst);
        // The thread waits for a connection, so it gets one more.
        let address = self.url.strip_prefix("http://").expect("an address");
        drop(TcpStream::connect(address));
        let listening = self.listening.take().expect("it runs");
        listening.join().expect("the server ends");
    }

    fn requests(&self) -> usize {
        self.requests.load(Ordering::SeqCst)
    }
}

/// An answer as it goes over the network. It is the last one of its
/// connection.
fn written(status: u16, body: &str) -> String {
    let length = body.len();
    format!(
        "HTTP/1.1 {status} Answer\r\nContent-Type: application/json\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n{body}"
    )
}

/// Answers one request and closes the connection, so that the client has
/// none left once the server is stopped.
fn answer(stream: TcpStream, writes: &Writes, counted: &str, count: &AtomicUsize) {
    let Ok(mut writer) = stream.try_clone() else {
        return;
    };
    let mut reader = BufReader::new(stream);
    let mut request_line = String::new();
    if reader.read_line(&mut request_line).unwrap_or(0) == 0 {
        return;
    }
    let mut length = 0;
    loop {
        let mut header = String::new();
        if reader.read_line(&mut header).unwrap_or(0) == 0 {
            return;
        }
        if header == "\r\n" {
            break;
        }
        if let Some(value) = header.to_ascii_lowercase().strip_prefix("content-length:") {
            length = value.trim().parse().unwrap_or(0);
        }
    }
    let mut request_body = vec![0; length];
    if reader.read_exact(&mut request_body).is_err() {
        return;
    }
    // The client may be gone.
    let _ = if request_line.contains("/_matrix/client/versions") {
        writer.write_all(written(200, VERSIONS).as_bytes())
    } else {
        if request_line.contains(counted) {
            count.fetch_add(1, Ordering::SeqCst);
        }
        writes(&request_line, &mut writer)
    };
}

/// A client with a restored session on `server`, whose stores live in `dir`.
async fn client(server: &TestServer, dir: &tempfile::TempDir) -> MatrixClient {
    client_with(MatrixConfig::new(&server.url, dir.path())).await
}

/// A client without a session.
async fn open(config: MatrixConfig) -> MatrixClient {
    let mut key = [0u8; 32];
    getrandom::fill(&mut key).expect("random store key");
    MatrixClient::new(config, &key).await.expect("open the client")
}

async fn client_with(config: MatrixConfig) -> MatrixClient {
    let client = open(config).await;
    let restored = client.restore_session(alices_session()).await;
    restored.expect("restore the session");
    client
}

fn alices_session() -> Session {
    Session {
        user_id: UserId::new("@alice:example.org"),
        device_id: DeviceId::new("ALICEDEVICE"),
        access_token: "token".to_owned(),
        refresh_token: None,
    }
}

async fn join_answered_with(status: u16, body: &'static str) -> (UsirError, usize) {
    let server = TestServer::answering(status, body, "/join");
    let dir = tempfile::tempdir().expect("temporary directory");
    let client = client(&server, &dir).await;
    let room = RoomId::new("!room:example.org");
    let err = client
        .join_via(&room, &["example.org".to_owned()])
        .await
        .expect_err("the server refuses the join");
    (err, server.requests())
}

#[test]
fn rate_limits_come_back_at_once() {
    usir_testkit::block_on(async {
        let (err, requests) = join_answered_with(
            429,
            r#"{"errcode":"M_LIMIT_EXCEEDED","error":"Too Many Requests","retry_after_ms":100}"#,
        )
        .await;
        assert_eq!(err.kind, ErrorKind::RateLimited);
        assert_eq!(err.code, M_LIMIT_EXCEEDED);
        assert_eq!(err.retry_after_ms, Some(100));
        assert_eq!(requests, 1, "the request was not retried");
    });
}

#[test]
fn server_errors_are_not_retried_either() {
    usir_testkit::block_on(async {
        let (err, requests) = join_answered_with(502, r#"{"errcode":"M_UNKNOWN","error":"Bad Gateway"}"#).await;
        assert_eq!(err.kind, ErrorKind::Unavailable);
        assert_eq!(requests, 1, "the request was not retried");
    });
}

#[test]
fn restricted_joins_have_their_own_code() {
    usir_testkit::block_on(async {
        let (err, _) = join_answered_with(
            403,
            r#"{"errcode":"M_FORBIDDEN","error":"You do not belong to any of the required rooms/spaces to join this room."}"#,
        )
        .await;
        assert_eq!(err.kind, ErrorKind::Forbidden);
        assert_eq!(err.code, codes::RESTRICTED_JOIN_DENIED);
        assert!(!err.message.contains("belong"), "the server's text is not passed on");

        let (err, _) = join_answered_with(
            403,
            r#"{"errcode":"M_FORBIDDEN","error":"You are banned from this room"}"#,
        )
        .await;
        assert_eq!(err.kind, ErrorKind::Forbidden);
        assert_eq!(err.code, M_FORBIDDEN);
    });
}

/// The answer to a login may name an address of the homeserver. The client
/// does not go there: nobody has checked it, and it can be one without TLS.
#[test]
fn logins_stay_at_the_given_address() {
    usir_testkit::block_on(async {
        let elsewhere = TestServer::answering(404, NOT_FOUND, "/");
        let logged_in: &'static str = json!({
            "user_id": "@alice:example.org",
            "device_id": "ALICEDEVICE",
            "access_token": "token",
            "well_known": { "m.homeserver": { "base_url": elsewhere.url } },
        })
        .to_string()
        .leak();
        let answers = move |request: &str| {
            if request.contains("/login") {
                (200, logged_in)
            } else {
                (404, NOT_FOUND)
            }
        };
        let server = TestServer::new(Arc::new(answers), "/join");
        let dir = tempfile::tempdir().expect("temporary directory");
        let client = open(MatrixConfig::new(&server.url, dir.path())).await;
        let session = client.login_with_token("a token", &DeviceId::new("ALICEDEVICE")).await;
        assert_eq!(session.expect("log in").user_id.as_str(), "@alice:example.org");

        let room = RoomId::new("!room:example.org");
        let err = client.join_via(&room, &["example.org".to_owned()]).await;
        assert_eq!(err.expect_err("no such room").kind, ErrorKind::NotFound);
        assert_eq!(server.requests(), 1);
        assert_eq!(elsewhere.requests(), 0);
    });
}

/// A server that creates and joins rooms but shows no `m.room.encryption`
/// for any; it counts the messages sent.
fn hiding_encryption() -> TestServer {
    TestServer::new(
        Arc::new(|request: &str| {
            if request.contains("/createRoom") || request.contains("/join") {
                (200, r#"{"room_id":"!room:example.org"}"#)
            } else {
                (404, NOT_FOUND)
            }
        }),
        "/send/",
    )
}

async fn send_hello(client: &MatrixClient, room: &RoomId) -> Result<EventId, UsirError> {
    client
        .send_message(room, "m.room.message", json!({ "msgtype": "m.text", "body": "hello" }))
        .await
}

async fn refused(client: &MatrixClient, room: &RoomId) -> UsirError {
    send_hello(client, room)
        .await
        .expect_err("a message that must not go out")
}

/// A room that this device created encrypted stays encrypted here whatever
/// the server says (RUSTSEC-2026-0704): even the rule for rooms in the clear
/// sends nothing.
#[test]
fn rooms_created_encrypted_never_send_in_the_clear() {
    usir_testkit::block_on(async {
        let server = hiding_encryption();
        let dir = tempfile::tempdir().expect("temporary directory");
        let client = client(&server, &dir).await;
        let request = CreateRoom {
            encrypted: true,
            ..CreateRoom::default()
        };
        let room = client.create_room(request).await.expect("create the room");
        client
            .set_key_rule(&room, KeyRule::Unencrypted)
            .await
            .expect("set the rule");
        assert_eq!(refused(&client, &room).await.code, codes::KEY_RULE_MISSING);
        assert_eq!(server.requests(), 0, "nothing was sent");
    });
}

/// A room that somebody else created counts as unencrypted when the server
/// says so, and then nothing goes out in a direct chat.
#[test]
fn direct_chats_joined_without_encryption_send_nothing() {
    usir_testkit::block_on(async {
        let server = hiding_encryption();
        let dir = tempfile::tempdir().expect("temporary directory");
        let client = client(&server, &dir).await;
        let room = RoomId::new("!room:example.org");
        client.join(&room).await.expect("join the room");
        assert_eq!(refused(&client, &room).await.code, codes::KEY_RULE_MISSING);
        let rule = KeyRule::Direct {
            peer: UserId::new("@bob:example.org"),
            master_key: MasterKey::new("bWFzdGVyIGtleSBvZiBib2I"),
        };
        client.set_key_rule(&room, rule).await.expect("set the rule");
        assert_eq!(refused(&client, &room).await.code, codes::ROOM_NOT_ENCRYPTED);
        assert_eq!(server.requests(), 0, "nothing was sent");
    });
}

/// The public cross-signing keys of `@bob:example.org`, made for this test,
/// as `/keys/query` shows them.
const BOBS_KEYS: &str = r#"{
  "device_keys": { "@bob:example.org": {} },
  "failures": {},
  "master_keys": { "@bob:example.org": {
    "user_id": "@bob:example.org",
    "usage": ["master"],
    "keys": { "ed25519:iojj3XQJ8ZX9UtstPLpdcspnCb8dlBIb83SIAbQPb1w": "iojj3XQJ8ZX9UtstPLpdcspnCb8dlBIb83SIAbQPb1w" }
  } },
  "self_signing_keys": { "@bob:example.org": {
    "user_id": "@bob:example.org",
    "usage": ["self_signing"],
    "keys": { "ed25519:gTl3Dqh9F19Wo1Rmw0x+zMuNipG07jeiXfYPW4/Js5Q": "gTl3Dqh9F19Wo1Rmw0x+zMuNipG07jeiXfYPW4/Js5Q" },
    "signatures": { "@bob:example.org": {
      "ed25519:iojj3XQJ8ZX9UtstPLpdcspnCb8dlBIb83SIAbQPb1w": "NCXk7MsOTXeHrrPCZR6MAQ3L0t9zKTOaGs4Qj+6ZZ1NvSr+5vsMoVfNbpb16JbxoGCDTWQmawxOfH1fqZ0SRDw"
    } }
  } }
}"#;
const BOBS_MASTER_KEY: &str = "iojj3XQJ8ZX9UtstPLpdcspnCb8dlBIb83SIAbQPb1w";

/// A server with a room for a direct chat with bob. It answers the question
/// about the room's `m.room.encryption` with `encryption`, shows the event in
/// every sync, calls `look_up` before it shows bob's keys, and counts the
/// messages sent in the clear.
fn direct_chat(
    encryption: impl Fn() -> (u16, &'static str) + Send + Sync + 'static,
    look_up: impl Fn() + Send + Sync + 'static,
) -> TestServer {
    let answers = move |request: &str| {
        if request.contains("/state/m.room.encryption") {
            encryption()
        } else if request.contains("/sync") {
            let shown = r#"{"next_batch":"s1","rooms":{"join":{"!room:example.org":{"state":{"events":[
                {"type":"m.room.encryption","state_key":"","event_id":"$enc","sender":"@bob:example.org",
                 "origin_server_ts":1,"content":{"algorithm":"m.megolm.v1.aes-sha2"}}
            ]},"timeline":{"events":[],"limited":false,"prev_batch":"p1"}}}}}"#;
            (200, shown)
        } else if request.contains("/keys/query") {
            look_up();
            (200, BOBS_KEYS)
        } else if request.contains("/keys/upload") {
            (200, r#"{"one_time_key_counts":{"signed_curve25519":50}}"#)
        } else if request.contains("/members") {
            (200, r#"{"chunk":[]}"#)
        } else if request.contains("/join") {
            (200, r#"{"room_id":"!room:example.org"}"#)
        } else if request.contains("/send/m.room.encrypted/") {
            (200, r#"{"event_id":"$encrypted"}"#)
        } else {
            (404, NOT_FOUND)
        }
    };
    TestServer::new(Arc::new(answers), "/send/m.room.message/")
}

/// A client that joined the room of [`direct_chat`] and set `rule` for it.
async fn joined_with(rule: KeyRule, server: &TestServer, dir: &tempfile::TempDir) -> (MatrixClient, RoomId) {
    let config = MatrixConfig {
        // The account has no cross-signing on this server.
        key_recipients: KeyRecipients::AllDevices,
        ..MatrixConfig::new(&server.url, dir.path())
    };
    let client = client_with(config).await;
    let room = RoomId::new("!room:example.org");
    client.join(&room).await.expect("join the room");
    client.set_key_rule(&room, rule).await.expect("set the rule");
    (client, room)
}

fn with_bob() -> KeyRule {
    KeyRule::Direct {
        peer: UserId::new("@bob:example.org"),
        master_key: MasterKey::new(BOBS_MASTER_KEY),
    }
}

async fn in_direct_chat(server: &TestServer, dir: &tempfile::TempDir) -> (MatrixClient, RoomId) {
    joined_with(with_bob(), server, dir).await
}

/// The account's server names those that did not answer it. What it gives of
/// bob all the same counts when nothing is missing, and an identity from
/// before does not take the place of an answer.
#[test]
fn a_server_that_does_not_answer_has_not_said_that_somebody_has_no_keys() {
    usir_testkit::block_on(async {
        let shown = Arc::new(Mutex::new(Value::Null));
        let shows = Arc::clone(&shown);
        let answers = move |request: &str, stream: &mut TcpStream| {
            let body = match request.contains("/keys/query") {
                true => written(200, &shows.lock().expect("what it shows").to_string()),
                false => written(404, NOT_FOUND),
            };
            stream.write_all(body.as_bytes())
        };
        let server = TestServer::writing(Arc::new(answers), "/keys/query");
        let dir = tempfile::tempdir().expect("temporary directory");
        let client = client(&server, &dir).await;
        let bob = UserId::new(BOB);
        let asks = async |failed: &str, lists: &[&str]| {
            let mut keys: Value = serde_json::from_str(BOBS_KEYS).expect("bob's keys");
            for list in ["device_keys", "master_keys", "self_signing_keys"] {
                if !lists.contains(&list) {
                    keys[list] = json!({});
                }
            }
            keys["failures"] = json!({ failed: { "status": 503, "message": "Failed to send request" } });
            *shown.lock().expect("what it shows") = keys;
            match client.fetch_peer_cross_signing(&bob).await {
                Ok(identity) => Ok(identity.master_key),
                Err(e) => Err((e.kind, e.code)),
            }
        };
        let unknown = Err((ErrorKind::Unavailable, codes::OTHER_SERVER_UNREACHABLE.to_owned()));
        let all = &["device_keys", "master_keys", "self_signing_keys"];
        assert_eq!(asks("example.org", &[]).await, unknown);
        assert_eq!(asks("example.org", &all[..2]).await, unknown, "half of the identity");
        assert_eq!(asks("example.net", &[]).await, Ok(None), "another server");
        assert_eq!(asks("example.org", &all[..1]).await, Ok(None), "no identity");
        assert_eq!(
            asks("example.org", all).await,
            Ok(Some(MasterKey::new(BOBS_MASTER_KEY)))
        );
        assert_eq!(asks("example.org", &[]).await, unknown, "known from before");
        assert_eq!(server.requests(), 6);
    });
}

/// Something the test and the server's threads wait for.
#[derive(Default)]
struct Signal(Mutex<bool>, Condvar);

impl Signal {
    fn set(&self) {
        *self.0.lock().expect("signal") = true;
        self.1.notify_all();
    }

    fn is_set(&self) -> bool {
        *self.0.lock().expect("signal")
    }

    fn clear(&self) {
        *self.0.lock().expect("signal") = false;
    }

    /// Waits for [`Self::set`], but not forever, so that a failure shows.
    fn wait(&self) {
        let set = self.0.lock().expect("signal");
        let limit = Duration::from_secs(5);
        drop(self.1.wait_timeout_while(set, limit, |set| !*set).expect("signal"));
    }
}

/// The server chooses when it answers the question whether a room is
/// encrypted. Here the first message asks, then a sync shows the encryption,
/// and while the second message looks up bob, the server answers the first
/// question: not found. The room stays encrypted all the same, and both
/// messages go out that way.
#[test]
fn a_late_answer_does_not_turn_the_encryption_off() {
    #[derive(Default)]
    struct Steps {
        asked: Signal,
        second_message: Signal,
        answered: Signal,
    }
    usir_testkit::block_on(async {
        let steps = Arc::new(Steps::default());
        let (question, look_up) = (Arc::clone(&steps), Arc::clone(&steps));
        let server = direct_chat(
            move || {
                question.asked.set();
                question.answered.wait();
                (404, NOT_FOUND)
            },
            move || {
                if look_up.second_message.is_set() {
                    look_up.answered.set();
                    // Time for the client to take the late answer in.
                    thread::sleep(Duration::from_millis(300));
                }
            },
        );
        let dir = tempfile::tempdir().expect("temporary directory");
        let (client, room) = in_direct_chat(&server, &dir).await;
        let (first, second) = futures::join!(send_hello(&client, &room), async {
            let question = Arc::clone(&steps);
            tokio::task::spawn_blocking(move || question.asked.wait())
                .await
                .expect("wait for the question");
            client.sync_once(Duration::ZERO).await.expect("sync");
            steps.second_message.set();
            send_hello(&client, &room).await
        });
        assert_eq!(server.requests(), 0, "a message went out in the clear");
        assert_eq!(first, Ok(EventId::new("$encrypted")));
        assert_eq!(second, Ok(EventId::new("$encrypted")));
    });
}

/// One wrong answer does not block a direct chat for good: the next message
/// asks again, until the answer is yes.
#[test]
fn a_wrong_answer_about_the_encryption_is_not_kept() {
    usir_testkit::block_on(async {
        let asked = Arc::new(AtomicUsize::new(0));
        let times = Arc::clone(&asked);
        let server = direct_chat(
            move || match times.fetch_add(1, Ordering::SeqCst) {
                0 => (404, NOT_FOUND),
                _ => (200, r#"{"algorithm":"m.megolm.v1.aes-sha2"}"#),
            },
            || {},
        );
        let dir = tempfile::tempdir().expect("temporary directory");
        let (client, room) = in_direct_chat(&server, &dir).await;
        assert_eq!(refused(&client, &room).await.code, codes::ROOM_NOT_ENCRYPTED);
        for _ in 0..2 {
            assert_eq!(send_hello(&client, &room).await, Ok(EventId::new("$encrypted")));
        }
        assert_eq!(asked.load(Ordering::SeqCst), 2);
        assert_eq!(server.requests(), 0, "a message went out in the clear");
    });
}

/// A room that went by the rule for rooms in the clear is noted as
/// unencrypted here. Once its rule demands encryption, the server is asked
/// again: otherwise nothing could be sent there until a sync happens to show
/// the encryption, which it does only once.
#[test]
fn rooms_noted_as_unencrypted_are_asked_about_again() {
    usir_testkit::block_on(async {
        let asked = Arc::new(AtomicUsize::new(0));
        let times = Arc::clone(&asked);
        let server = direct_chat(
            move || match times.fetch_add(1, Ordering::SeqCst) {
                0 | 1 => (404, NOT_FOUND),
                _ => (200, r#"{"algorithm":"m.megolm.v1.aes-sha2"}"#),
            },
            || {},
        );
        let dir = tempfile::tempdir().expect("temporary directory");
        let (client, room) = joined_with(KeyRule::Unencrypted, &server, &dir).await;
        // This server takes no message in the clear; what counts is that
        // the client tried to send it.
        refused(&client, &room).await;
        assert_eq!(server.requests(), 1, "in the clear, as the rule says");

        client.set_key_rule(&room, with_bob()).await.expect("set the rule");
        assert_eq!(refused(&client, &room).await.code, codes::ROOM_NOT_ENCRYPTED);
        assert_eq!(send_hello(&client, &room).await, Ok(EventId::new("$encrypted")));
        assert_eq!(asked.load(Ordering::SeqCst), 3);
        assert_eq!(server.requests(), 1, "a message went out in the clear");
    });
}

/// A room whose messages go out in the clear turns on encryption while the
/// server still holds back its answer about it. The answer from before does
/// not count any more, and the message stays here.
#[test]
fn a_late_answer_does_not_let_a_message_out_in_the_clear() {
    #[derive(Default)]
    struct Steps {
        asked: Signal,
        synced: Signal,
    }
    usir_testkit::block_on(async {
        let steps = Arc::new(Steps::default());
        let question = Arc::clone(&steps);
        let server = direct_chat(
            move || {
                question.asked.set();
                question.synced.wait();
                (404, NOT_FOUND)
            },
            || {},
        );
        let dir = tempfile::tempdir().expect("temporary directory");
        let (client, room) = joined_with(KeyRule::Unencrypted, &server, &dir).await;
        let (refused, ()) = futures::join!(refused(&client, &room), async {
            let question = Arc::clone(&steps);
            tokio::task::spawn_blocking(move || question.asked.wait())
                .await
                .expect("wait for the question");
            client.sync_once(Duration::ZERO).await.expect("sync");
            steps.synced.set();
        });
        assert_eq!(refused.code, codes::KEY_RULE_MISSING);
        assert_eq!(server.requests(), 0, "a message went out in the clear");
    });
}

/// To a phone whose date is far off, every server looks like this.
#[tokio::test]
async fn a_certificate_that_is_not_good_today_is_told_apart() {
    for year in [2020, 2100] {
        let name = usir_testkit::tls::with_certificate_of(year).await;
        let dir = tempfile::tempdir().expect("temporary directory");
        let client = client_with(MatrixConfig::new(format!("https://{name}"), dir.path())).await;
        let error = client.sync_once(Duration::ZERO).await.unwrap_err();
        let about_the_date = (ErrorKind::Network, CERTIFICATE_DATE.to_owned());
        assert_eq!((error.kind, error.code), about_the_date, "{year}");
    }
}

/// A message counts as not sent only when nothing of it can be with the
/// server: there was no connection, or already the question that comes before
/// it had no answer. When the connection breaks off under the message itself,
/// the server may have it.
#[test]
fn messages_without_a_connection_were_not_sent() {
    usir_testkit::block_on(async {
        let broken = Arc::new(AtomicBool::new(false));
        let breaks_off = Arc::clone(&broken);
        let answers = move |request: &str| {
            if breaks_off.load(Ordering::SeqCst) {
                NO_ANSWER
            } else if request.contains("/join") {
                (200, r#"{"room_id":"!room:example.org"}"#)
            } else {
                (404, NOT_FOUND)
            }
        };
        let mut server = TestServer::new(Arc::new(answers), "/send/");
        let dir = tempfile::tempdir().expect("temporary directory");
        let (client, room) = joined_with(KeyRule::Unencrypted, &server, &dir).await;
        let not_sent = (ErrorKind::Network, codes::NOT_SENT.to_owned());

        // The client asks whether the room is encrypted, and learns nothing.
        broken.store(true, Ordering::SeqCst);
        let error = refused(&client, &room).await;
        assert_eq!((error.kind, error.code), not_sent);
        assert_eq!(server.requests(), 0);

        // It learns that the room is not encrypted; this server refuses the
        // message.
        broken.store(false, Ordering::SeqCst);
        assert_eq!(refused(&client, &room).await.kind, ErrorKind::NotFound);
        assert_eq!(server.requests(), 1);

        broken.store(true, Ordering::SeqCst);
        let error = refused(&client, &room).await;
        assert_eq!(error.kind, ErrorKind::Network);
        assert_ne!(error.code, codes::NOT_SENT, "the server got the message");
        assert_eq!(server.requests(), 2);

        server.stop();
        let error = refused(&client, &room).await;
        assert_eq!((error.kind, error.code), not_sent);
        assert_eq!(server.requests(), 2);
    });
}

/// The deletion of a message goes out with a name made from the message, so
/// that the server takes a repetition for the deletion it already has. It
/// needs no key rule.
#[test]
fn a_repeated_deletion_is_the_same_one() {
    usir_testkit::block_on(async {
        let asked = Arc::new(Mutex::new(Vec::new()));
        let requests = Arc::clone(&asked);
        let answers = move |request: &str| {
            if request.contains("/join") {
                (200, r#"{"room_id":"!room:example.org"}"#)
            } else if request.contains("/redact/") {
                requests.lock().expect("requests").push(request.to_owned());
                (200, r#"{"event_id":"$deletion"}"#)
            } else {
                (404, NOT_FOUND)
            }
        };
        let server = TestServer::new(Arc::new(answers), "/redact/");
        let dir = tempfile::tempdir().expect("temporary directory");
        let client = client(&server, &dir).await;
        let room = RoomId::new("!room:example.org");
        client.join(&room).await.expect("join the room");
        for message in ["$message", "$message", "$other"] {
            let deleted = client.redact(&room, &EventId::new(message)).await;
            assert_eq!(deleted, Ok(()));
        }
        assert_eq!(server.requests(), 3);
        let asked = asked.lock().expect("requests");
        let [first, again, other] = asked.as_slice() else {
            panic!("three requests expected: {asked:?}");
        };
        assert!(first.starts_with("PUT /_matrix/client/v3/rooms/"), "{first}");
        assert_eq!(first, again);
        assert_ne!(first, other);
    });
}

/// Every nudge is one of its own: with the same name, the server would take it
/// for the one before. It goes out in the clear, without a key rule. One that
/// found no connection was not sent.
#[test]
fn every_nudge_is_another_one() {
    usir_testkit::block_on(async {
        let asked = Arc::new(Mutex::new(Vec::new()));
        let requests = Arc::clone(&asked);
        let answers = move |request: &str| {
            if request.contains("/join") {
                (200, r#"{"room_id":"!room:example.org"}"#)
            } else if request.contains("/send/") {
                requests.lock().expect("requests").push(request.to_owned());
                (200, r#"{"event_id":"$nudge"}"#)
            } else {
                (404, NOT_FOUND)
            }
        };
        let mut server = TestServer::new(Arc::new(answers), "/send/");
        let dir = tempfile::tempdir().expect("temporary directory");
        let client = client(&server, &dir).await;
        let room = RoomId::new("!room:example.org");
        client.join(&room).await.expect("join the room");
        for _ in 0..2 {
            assert_eq!(client.nudge(&room).await, Ok(()));
        }
        {
            let asked = asked.lock().expect("requests");
            let [first, second] = asked.as_slice() else {
                panic!("two requests expected: {asked:?}");
            };
            assert!(first.contains("/send/org.usir.dm.nudge/"), "{first}");
            assert_ne!(first, second);
        }
        server.stop();
        let refused = client.nudge(&room).await.expect_err("nobody listens");
        assert_eq!(
            (refused.kind, refused.code.as_str()),
            (ErrorKind::Network, codes::NOT_SENT)
        );
        assert_eq!(server.requests(), 2);
    });
}

/// The request the self-check of an app build makes to check HTTPS on the
/// device. An error says what is wrong, also from below the SDK.
#[tokio::test]
async fn the_self_check_asks_for_the_versions() {
    let server = TestServer::answering(404, NOT_FOUND, "/");
    ask_versions(&server.url).await.expect("the server answers");

    // Nobody listens on this port, and as long as it is taken none of the other
    // tests gets it.
    let taken = TcpSocket::new_v4().expect("a socket");
    taken.bind((Ipv4Addr::LOCALHOST, 0).into()).expect("a free port");
    let nobody = taken.local_addr().expect("its address");
    let err = ask_versions(&format!("http://{nobody}"))
        .await
        .expect_err("nobody listens");
    assert_eq!(err.kind, ErrorKind::Network);
    assert!(err.message.contains("Connection refused"), "{err:?}");
}

/// A sync that waits for the server can be given up, and the next one asks
/// for the same. One whose answer has begun to come goes on to its end: the
/// server would not tell the client again.
#[test]
fn a_sync_can_be_given_up_until_its_answer_comes() {
    const NEWS: &str = r#"{"next_batch":"s1","rooms":{"join":{"!room:example.org":{"timeline":{"events":[
        {"type":"m.room.member","state_key":"@alice:example.org","event_id":"$join","sender":"@alice:example.org",
         "origin_server_ts":1,"content":{"membership":"join"}}
    ],"limited":false,"prev_batch":"p1"}}}}}"#;

    /// One sync at the server.
    #[derive(Default)]
    struct Step {
        /// The server has it, and has written half of the answer if it does.
        there: Signal,
        /// The server goes on.
        goes_on: Signal,
    }

    usir_testkit::block_on(async {
        let steps: Arc<[Step; 2]> = Arc::default();
        let asked = Arc::new(Mutex::new(Vec::new()));
        let (steps_of_server, asked_of_server) = (Arc::clone(&steps), Arc::clone(&asked));
        let writes = move |request: &str, stream: &mut TcpStream| {
            if request.contains("/keys/upload") {
                let counts = r#"{"one_time_key_counts":{"signed_curve25519":50}}"#;
                return stream.write_all(written(200, counts).as_bytes());
            }
            if !request.contains("/sync") {
                return stream.write_all(written(404, NOT_FOUND).as_bytes());
            }
            let number = {
                let mut asked = asked_of_server.lock().expect("the syncs");
                asked.push(request.contains("since="));
                asked.len() - 1
            };
            let answer = written(200, NEWS);
            let (begin, rest) = answer.as_bytes().split_at(answer.len() / 2);
            let step = &steps_of_server[number];
            if number == 1 {
                stream.write_all(begin)?;
            }
            step.there.set();
            step.goes_on.wait();
            if number == 0 {
                stream.write_all(begin)?;
            }
            stream.write_all(rest)
        };
        let server = TestServer::writing(Arc::new(writes), "/sync");
        let dir = tempfile::tempdir().expect("temporary directory");
        let client = client(&server, &dir).await;
        client.interrupt_sync();

        // What becomes of a sync that is given up once the server has it.
        let given_up = async |number: usize| {
            let there = Arc::clone(&steps);
            let (outcome, ()) = futures::join!(client.sync_once(Duration::from_secs(30)), async {
                let begun = tokio::task::spawn_blocking(move || {
                    there[number].there.wait();
                    // Time for the client to take in what is there.
                    thread::sleep(Duration::from_millis(300));
                });
                begun.await.expect("wait for the server");
                client.interrupt_sync();
                if number == 1 {
                    steps[number].goes_on.set();
                }
            });
            outcome
        };
        let refusal = given_up(0).await.expect_err("nothing of the answer is there");
        assert_eq!((refusal.kind, refusal.code.as_str()), (ErrorKind::Cancelled, CANCELLED));
        steps[0].goes_on.set();
        let items = given_up(1).await.expect("half of the answer is there");
        let is_join = |item: &SyncItem| matches!(item, SyncItem::Timeline(event) if event.event_id.as_str() == "$join");
        assert!(items.iter().any(is_join), "{items:?}");
        assert_eq!(*asked.lock().expect("the syncs"), [false, false], "asked for the same");
    });
}

const MB: u64 = 1024 * 1024;

/// A phone with so many bytes left as [`tell_left`] has said.
fn as_told(dir: &Path) -> Option<u64> {
    let told = fs::read_to_string(dir.join("left")).ok()?;
    Some(told.parse().expect("a number"))
}

fn tell_left(dir: &tempfile::TempDir, bytes: u64) {
    fs::write(dir.path().join("left"), bytes.to_string()).expect("tell what is left");
}

/// What a phone without space for a sync says to one.
fn says_full<T>(synced: &Result<T, UsirError>) -> bool {
    let error = synced.as_ref().err();
    error.is_some_and(|e| (e.kind, e.code.as_str()) == (ErrorKind::Conflict, STORAGE_FULL))
}

/// What comes goes to several stores, and could end up in some of them only.
#[test]
fn a_phone_without_space_for_a_sync_asks_for_nothing() {
    usir_testkit::block_on(async {
        let server = TestServer::answering(200, r#"{"next_batch":"s1"}"#, "/");
        let dir = tempfile::tempdir().expect("temporary directory");
        let mut config = MatrixConfig::new(&server.url, dir.path());
        config.space_left = as_told;
        let phone = client_with(config).await;
        tell_left(&dir, 32 * MB - 1);
        for _ in 0..2 {
            assert!(says_full(&phone.sync_once(Duration::from_secs(30)).await));
        }
        assert_eq!(server.requests(), 0);
        tell_left(&dir, 32 * MB);
        phone.sync_once(Duration::ZERO).await.expect("there is enough");
        assert!(server.requests() > 0);

        // This machine has more than that.
        let dir = tempfile::tempdir().expect("temporary directory");
        let phone = client(&server, &dir).await;
        phone.sync_once(Duration::ZERO).await.expect("sync");
    });
}

/// Some syncs need more than a phone must have for one, such as the first one
/// of an account in many communities. They end when everything was fetched.
#[test]
fn a_sync_that_ran_out_of_space_waits_for_more() {
    usir_testkit::block_on(async {
        // The SDK has nothing to do with an answer that it has had already.
        let next = |request: &str| match request.contains("since=s1") {
            true => (200, r#"{"next_batch":"s2"}"#),
            false => (200, r#"{"next_batch":"s1"}"#),
        };
        let server = TestServer::new(Arc::new(next), "/sync?");
        let dir = tempfile::tempdir().expect("temporary directory");
        let clock = Arc::new(ManualClock::default());
        let mut config = MatrixConfig::new(&server.url, dir.path()).with_clock(clock.clone());
        config.space_left = as_told;
        let phone = client_with(config).await;
        let sync = async || phone.sync_once(Duration::ZERO).await;
        // SQLite says that there is no space when a table has used up its
        // numbers, too. This one does with everything that the SDK writes.
        let store = rusqlite::Connection::open(dir.path().join("matrix-sdk-state.sqlite3"));
        let store = store.expect("open the store");
        let fill = "CREATE TABLE numbers (number INTEGER PRIMARY KEY AUTOINCREMENT);
            INSERT INTO numbers VALUES (9223372036854775807);
            CREATE TRIGGER full BEFORE INSERT ON kv_blob BEGIN INSERT INTO numbers VALUES (NULL); END";
        store.execute_batch(fill).expect("fill it");

        tell_left(&dir, 40 * MB);
        assert!(says_full(&sync().await));
        assert_eq!(server.requests(), 1, "it looked like enough");
        for _ in 0..3 {
            tell_left(&dir, 72 * MB - 1);
            assert!(says_full(&sync().await));
        }
        assert_eq!(server.requests(), 1, "fetched the same again");
        tell_left(&dir, 72 * MB);
        assert!(says_full(&sync().await));
        assert_eq!(server.requests(), 2, "there is as much more as any sync needs");
        assert!(says_full(&sync().await));
        assert_eq!(server.requests(), 2);

        // Something else may have taken the space and given it back.
        clock.advance(Duration::from_secs(10 * 60));
        assert!(says_full(&sync().await));
        assert_eq!(server.requests(), 3);

        store.execute_batch("DROP TRIGGER full").expect("there is space");
        tell_left(&dir, 104 * MB);
        sync().await.expect("there is space");
        tell_left(&dir, 32 * MB);
        sync().await.expect("the next one needs no more than any other");
        let breaks = "CREATE TRIGGER broken BEFORE INSERT ON kv_blob BEGIN SELECT RAISE(FAIL, 'broken'); END";
        store.execute_batch(breaks).expect("break it");
        assert!(sync().await.is_err());
        store.execute_batch("DROP TRIGGER broken").expect("mend it");
        sync().await.expect("that had nothing to do with the space");
        assert_eq!(server.requests(), 7);
    });
}

/// The phone's storage loses what it has of a page of the file `store`: of the
/// last one of `table`, or of the first of all.
fn damage(dir: &tempfile::TempDir, store: &str, table: Option<&str>) {
    let path = dir.path().join(store);
    let page: u64 = {
        let store = rusqlite::Connection::open(&path).expect("open the store");
        // All of it goes from the log to the file.
        let written = store.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |row| row.get::<_, i64>(0));
        assert_eq!(written, Ok(0), "somebody has the store open");
        table.map_or(1, |table| {
            let last = "SELECT pageno FROM dbstat WHERE name = ?1 ORDER BY path DESC LIMIT 1";
            store
                .query_row(last, [table], |row| row.get(0))
                .expect("there is such a table")
        })
    };
    let mut file = fs::OpenOptions::new().write(true).open(path).expect("open the file");
    file.seek(SeekFrom::Start((page - 1) * 4096)).expect("go to the page");
    file.write_all(&[0; 4096]).expect("write the page");
}

/// What the server can give once more a device can do without, whether a start
/// finds out that it is damaged or a sync. It has the same keys as before, and
/// the next sync brings everything.
#[test]
fn a_device_goes_on_without_its_damaged_stores() {
    usir_testkit::block_on(async {
        let syncs = Arc::new(Mutex::new(Vec::new()));
        let syncs_of_server = Arc::clone(&syncs);
        let answers = move |request: &str, stream: &mut TcpStream| {
            if !request.contains("/sync?") {
                return stream.write_all(written(404, NOT_FOUND).as_bytes());
            }
            let is_first = !request.contains("since=");
            syncs_of_server.lock().expect("the syncs").push(is_first);
            // So many that the store needs several pages for them.
            let others = (0..20).map(|n| member(&format!("@{n}:example.org"), &format!("$join-{n}"), "join"));
            let mut here = vec![member(ALICE, "$alice", "join")];
            here.extend(others);
            let news = match is_first {
                true => sync_with("s1", changes(21, &here)),
                false => sync_with("s2", changes(22, &[member(BOB, "$bob", "join")])),
            };
            stream.write_all(written(200, &news).as_bytes())
        };
        let server = TestServer::writing(Arc::new(answers), "/sync?");
        let dir = tempfile::tempdir().expect("temporary directory");
        let starts = async || {
            let client = MatrixClient::new(MatrixConfig::new(&server.url, dir.path()), &[7; 32]).await?;
            client.restore_session(alices_session()).await?;
            Ok::<_, UsirError>(client)
        };
        // Whether the device is who it was, and its sync was a first one.
        let phone = starts().await.expect("a new device");
        phone.sync_once(Duration::ZERO).await.expect("the first sync");
        let signed = phone.sign_with_device_key("it is me").await.expect("sign");
        drop(phone);
        let goes_on = async || {
            mend(dir.path()).expect("its keys are there");
            let phone = starts().await.expect("it opens again");
            phone.sync_once(Duration::ZERO).await.expect("sync");
            assert_eq!(phone.sign_with_device_key("it is me").await, Ok(signed));
            assert_eq!(syncs.lock().expect("the syncs").last(), Some(&true));
            phone.sync_once(Duration::ZERO).await.expect("the next one");
            assert_eq!(syncs.lock().expect("the syncs").last(), Some(&false));
        };
        goes_on().await;

        // A start reads the tables that have grown a lot since the one before.
        drop(starts().await.expect("open again"));
        damage(&dir, "matrix-sdk-state.sqlite3", Some("member"));
        let phone = starts().await.expect("a start does not read that");
        for _ in 0..2 {
            let refused = phone.sync_once(Duration::ZERO).await.unwrap_err();
            assert_eq!(refused.code, codes::STORES_DAMAGED, "{refused}");
        }
        drop(phone);
        goes_on().await;
        for store in ["state", "event-cache", "media"] {
            damage(&dir, &format!("matrix-sdk-{store}.sqlite3"), None);
            let refused = starts().await.err().expect("it cannot be read");
            assert_eq!(refused.code, codes::STORES_DAMAGED, "{store}: {refused}");
            goes_on().await;
        }

        // Nobody can give it its keys once more, and nothing is thrown away.
        let stores = || {
            let files = fs::read_dir(dir.path()).expect("the stores");
            let names = files.map(|file| file.expect("a file").file_name());
            names
                .filter(|name| name.to_string_lossy().ends_with(".sqlite3"))
                .count()
        };
        for table in [Some("session"), None] {
            damage(&dir, "matrix-sdk-crypto.sqlite3", table);
            assert_eq!(mend(dir.path()).unwrap_err().code, codes::STORES_DAMAGED);
            assert_eq!(stores(), 4);
        }
        fs::remove_file(dir.path().join("matrix-sdk-crypto.sqlite3")).expect("remove it");
        assert!(mend(dir.path()).is_err());
        assert_eq!(stores(), 3);
    });
}

/// A server that is not told otherwise shows an account as present to all who
/// are in a room with it, for as long as it syncs.
#[test]
fn no_sync_says_that_the_user_is_there() {
    usir_testkit::block_on(async {
        let syncs = Arc::new(Mutex::new(Vec::new()));
        let syncs_of_server = Arc::clone(&syncs);
        let answers = move |request: &str| {
            if !request.contains("/sync?") {
                return (404, NOT_FOUND);
            }
            let line = request.lines().next().unwrap_or_default();
            syncs_of_server.lock().expect("the syncs").push(line.to_owned());
            (200, r#"{"next_batch":"s1"}"#)
        };
        let server = TestServer::new(Arc::new(answers), "/sync");
        let dir = tempfile::tempdir().expect("temporary directory");
        let client = client(&server, &dir).await;
        for _ in 0..2 {
            client.sync_once(Duration::ZERO).await.expect("sync");
        }
        let syncs = syncs.lock().expect("the syncs");
        assert_eq!(syncs.len(), 2);
        assert!(
            syncs.iter().all(|sync| sync.contains("set_presence=offline")),
            "{syncs:?}"
        );
    });
}

/// The client compares its rooms with the server's list of the account's
/// rooms: not in the first sync after a start or a pause, once in an hour,
/// and again after a sync in which the server gave no list. A room is gone
/// when the list does not have it and the sync says nothing of it either.
#[test]
fn rooms_missing_from_the_servers_list_are_gone() {
    const LISTED: &str = r#"{"joined_rooms":["!room:example.org"]}"#;
    const NOTHING: &str = r#"{"joined_rooms":[]}"#;
    const ROOM: &str = r#"{"next_batch":"s1","rooms":{"join":{"!room:example.org":{"timeline":{"events":[
        {"type":"m.room.member","state_key":"@alice:example.org","event_id":"$join","sender":"@alice:example.org",
         "origin_server_ts":1,"content":{"membership":"join"}}
    ],"limited":false,"prev_batch":"p1"}}}}}"#;
    const NO_NEWS: &str = r#"{"next_batch":"s2"}"#;

    usir_testkit::block_on(async {
        let script = Arc::new(Mutex::new((500, NOT_FOUND, ROOM)));
        let waits = Arc::new(Mutex::new(Vec::new()));
        let (script_of_server, waits_of_server) = (Arc::clone(&script), Arc::clone(&waits));
        let answers = move |request: &str| {
            let (status, list, sync) = *script_of_server.lock().expect("the script");
            if request.contains("/joined_rooms") {
                (status, list)
            } else if request.contains("/sync") {
                let waits = !request.contains("timeout=0");
                waits_of_server.lock().expect("the syncs").push(waits);
                (200, sync)
            } else if request.contains("/keys/upload") {
                (200, r#"{"one_time_key_counts":{"signed_curve25519":50}}"#)
            } else if request.contains("/join") {
                (200, r#"{"room_id":"!room:example.org"}"#)
            } else {
                (404, NOT_FOUND)
            }
        };
        let server = TestServer::new(Arc::new(answers), "/joined_rooms");
        let dir = tempfile::tempdir().expect("temporary directory");
        let clock = Arc::new(ManualClock::default());
        let client = client_with(MatrixConfig::new(&server.url, dir.path()).with_clock(clock.clone())).await;
        // What one sync says is gone, and how often the list was asked for.
        let sync = async |status: u16, list: &'static str, sync: &'static str| {
            *script.lock().expect("the script") = (status, list, sync);
            let items = client.sync_once(Duration::from_secs(20)).await.expect("sync");
            let gone = items.iter().any(|item| match item {
                SyncItem::Gone { room_id } => {
                    assert_eq!(room_id.as_str(), "!room:example.org");
                    true
                }
                _ => false,
            });
            (gone, server.requests())
        };
        let hour = Duration::from_secs(60 * 60);

        assert_eq!(sync(200, NOTHING, ROOM).await, (false, 0), "the first sync");
        assert_eq!(sync(200, LISTED, NO_NEWS).await, (false, 1), "the next one");
        assert_eq!(sync(200, NOTHING, NO_NEWS).await, (false, 1), "asked just now");
        clock.advance(hour);
        assert_eq!(
            sync(200, NOTHING, NO_NEWS).await,
            (false, 1),
            "the first one after a pause"
        );
        assert_eq!(sync(500, NOTHING, NO_NEWS).await, (false, 2), "no list");
        assert_eq!(sync(200, NOTHING, ROOM).await, (false, 3), "the sync has the room");
        clock.advance(hour);
        assert_eq!(sync(200, NOTHING, NO_NEWS).await, (false, 3), "after a pause again");
        assert_eq!(sync(200, NOTHING, NO_NEWS).await, (true, 4), "the room is gone");
        let waited = std::mem::take(&mut *waits.lock().expect("the syncs"));
        assert_eq!(
            waited,
            [true, true, true, true, true, false, true, false],
            "news of a room at once"
        );

        clock.advance(hour);
        assert_eq!(sync(200, NOTHING, NO_NEWS).await, (false, 4));
        assert_eq!(sync(200, NOTHING, NO_NEWS).await, (false, 5), "told once");

        // The account comes in again on this device, and the room is deleted
        // before a sync brings it.
        client.join(&RoomId::new("!room:example.org")).await.expect("joined");
        clock.advance(hour);
        assert_eq!(sync(200, NOTHING, NO_NEWS).await, (false, 5));
        assert_eq!(sync(200, NOTHING, NO_NEWS).await, (true, 6), "no sync will say so");
    });
}

const ALICE: &str = "@alice:example.org";
const BOB: &str = "@bob:example.org";
const MALLORY: &str = "@mallory:example.org";

/// The event `id` with which `user` came to the room or left it.
fn member(user: &str, id: &str, membership: &str) -> Value {
    json!({
        "type": "m.room.member", "state_key": user, "sender": user, "event_id": id, "room_id": "!room:example.org",
        "origin_server_ts": 1, "content": { "membership": membership },
    })
}

/// What a sync says of the room when nobody has written: how many are in it,
/// and who came or left.
fn changes(there: u32, members: &[Value]) -> Value {
    json!({
        "summary": { "m.joined_member_count": there, "m.invited_member_count": 0 },
        "timeline": { "events": members, "limited": false, "prev_batch": "p1" },
    })
}

/// The answer to a sync that ends at `token` and says of the room what `news`
/// has.
fn sync_with(token: &str, news: Value) -> String {
    json!({ "next_batch": token, "rooms": { "join": { "!room:example.org": news } } }).to_string()
}

/// The room is new to the account, and the server says how many are `there`.
fn came_to_the_room(there: u32) -> String {
    sync_with("s1", changes(there, &[member(ALICE, "$alice", "join")]))
}

fn no_news(token: &str) -> String {
    json!({ "next_batch": token }).to_string()
}

/// A question that a server gets from the client.
struct Question {
    answer: Mutex<(u16, String)>,
    asked: Mutex<Vec<Url>>,
    /// The server has it.
    is_there: Signal,
    /// It answers.
    goes_on: Signal,
}

impl Question {
    /// The server fails at it.
    fn new() -> Self {
        let question = Self {
            answer: Mutex::new((502, r#"{"errcode":"M_UNKNOWN","error":"Bad Gateway"}"#.to_owned())),
            asked: Mutex::default(),
            is_there: Signal::default(),
            goes_on: Signal::default(),
        };
        question.goes_on.set();
        question
    }

    /// The server has `request`, and answers with what it has now, which it
    /// may only say later.
    fn answers(&self, request: &str) -> (u16, String) {
        let answer = self.answer.lock().expect("the answer").clone();
        let path = request.split(' ').nth(1).expect("a path");
        let url = Url::parse("http://localhost").and_then(|server| server.join(path));
        self.asked.lock().expect("the questions").push(url.expect("an address"));
        self.is_there.set();
        self.goes_on.wait();
        answer
    }

    /// From now on the answer is `body`.
    fn gets(&self, status: u16, body: String) {
        *self.answer.lock().expect("the answer") = (status, body);
    }

    fn times(&self) -> usize {
        self.asked.lock().expect("the questions").len()
    }

    /// Waits until the server has it (again).
    async fn is_asked(self: &Arc<Self>) {
        let question = Arc::clone(self);
        let waits = tokio::task::spawn_blocking(move || question.is_there.wait());
        waits.await.expect("wait for the client");
        assert!(self.is_there.is_set(), "the client does not ask");
        self.is_there.clear();
    }
}

/// A homeserver with one room, for a client that asks who is in it, or what
/// was there before.
struct Members {
    sync: Arc<Question>,
    /// For all members.
    list: Arc<Question>,
    /// For a single one.
    one: Arc<Question>,
    /// For what was there before.
    page: Arc<Question>,
    clock: Arc<ManualClock>,
    client: MatrixClient,
    _server: TestServer,
    _dir: tempfile::TempDir,
}

impl Members {
    async fn new() -> Self {
        let [sync, list, one, page] = [(); 4].map(|()| Arc::new(Question::new()));
        let (to_sync, to_list, to_one, to_page) = (sync.clone(), list.clone(), one.clone(), page.clone());
        let writes = move |request: &str, stream: &mut TcpStream| {
            let (status, body) = if request.contains("/members") {
                to_list.answers(request)
            } else if request.contains("/state/m.room.member/") {
                to_one.answers(request)
            } else if request.contains("/messages") {
                to_page.answers(request)
            } else if request.contains("/sync") {
                to_sync.answers(request)
            } else if request.contains("/join") {
                (200, r#"{"room_id":"!room:example.org"}"#.to_owned())
            } else if request.contains("/keys/upload") {
                (200, r#"{"one_time_key_counts":{"signed_curve25519":50}}"#.to_owned())
            } else {
                (404, NOT_FOUND.to_owned())
            };
            stream.write_all(written(status, &body).as_bytes())
        };
        let server = TestServer::writing(Arc::new(writes), "/");
        let dir = tempfile::tempdir().expect("temporary directory");
        let clock = Arc::new(ManualClock::default());
        let config = MatrixConfig::new(&server.url, dir.path()).with_clock(clock.clone());
        let client = client_with(config).await;
        Self {
            sync,
            list,
            one,
            page,
            clock,
            client,
            _server: server,
            _dir: dir,
        }
    }

    fn room() -> RoomId {
        RoomId::new("!room:example.org")
    }

    /// The whole list that the server has from now on.
    fn has(&self, members: &[Value]) {
        self.list.gets(200, json!({ "chunk": members }).to_string());
    }

    /// Waits until the client asks for the whole list.
    async fn asked(&self) {
        self.list.is_asked().await;
    }

    /// Takes a sync in.
    async fn takes(&self, answer: String) -> Vec<SyncItem> {
        self.sync.gets(200, answer);
        self.client.sync_once(Duration::ZERO).await.expect("sync")
    }

    /// Takes a sync in. Whether it says that there is another list.
    async fn syncs(&self, answer: String) -> bool {
        let items = self.takes(answer).await;
        let of_lists = items.iter().filter(|item| match item {
            SyncItem::Members { room_id } => {
                assert_eq!(*room_id, Self::room());
                true
            }
            _ => false,
        });
        match of_lists.count() {
            0 => false,
            1 => true,
            more => panic!("told {more} times"),
        }
    }

    /// Who is in the room for whoever wants to know that.
    async fn there(&self) -> Result<Vec<String>, UsirError> {
        let members = self.client.members(&Self::room()).await?.into_iter();
        let members = members.filter(|member| member.membership == Membership::Join);
        Ok(members.map(|member| member.user_id.to_string()).collect())
    }

    /// The IDs of the member events for whoever wants to have all.
    async fn everybody(&self) -> BTreeMap<String, String> {
        let events = self.client.state_events(&Self::room(), "m.room.member").await;
        let events = events.expect("the member events").into_iter();
        let events = events.map(|event| (event.state_key.expect("an account"), event.event_id.to_string()));
        events.collect()
    }

    /// The membership of `user` for whoever wants to know that of them alone.
    async fn membership(&self, user: &str) -> Result<Option<Value>, UsirError> {
        let content = self.client.state(&Self::room(), "m.room.member", user).await?;
        Ok(content.map(|content| content["membership"].clone()))
    }
}

fn ids(events: &[(&str, &str)]) -> BTreeMap<String, String> {
    let events = events.iter();
    events
        .map(|(user, id)| ((*user).to_owned(), (*id).to_owned()))
        .collect()
}

/// A server can name a member in no sync, and still have the room keys go to
/// them: by the whole list, for which the client asks before a message. The
/// next sync says that there is another list, once, and the client has them
/// from then on, also when a later list leaves them out, until a sync says
/// that they left.
#[test]
fn members_that_only_the_whole_list_names_are_known() {
    usir_testkit::block_on(async {
        let test = Members::new().await;
        let alice = member(ALICE, "$alice", "join");
        test.has(&[alice.clone(), member(MALLORY, "$hidden", "join")]);
        let complete = async || {
            let members = test.client.complete_members(&Members::room()).await;
            let members = members.expect("the whole list").into_iter();
            let there = members.filter(|member| member.membership == Membership::Join);
            (there.count(), test.list.times())
        };
        let only_alice = Ok(vec![ALICE.to_owned()]);
        let both = Ok([ALICE, MALLORY].map(ToOwned::to_owned).to_vec());

        assert!(!test.syncs(came_to_the_room(1)).await);
        assert_eq!((test.there().await, test.list.times()), (only_alice.clone(), 0));
        assert_eq!(complete().await, (2, 1));
        assert!(test.syncs(no_news("s2")).await);
        assert_eq!(complete().await, (2, 1), "nothing can be missing");
        assert!(!test.syncs(no_news("s3")).await);

        let limited = |token: &str, there: u32| {
            let mut news = changes(there, &[]);
            news["timeline"]["limited"] = json!(true);
            sync_with(token, news)
        };
        assert!(!test.syncs(limited("s4", 2)).await);
        assert_eq!((test.there().await, test.everybody().await.len()), (both.clone(), 2));
        assert_eq!(test.list.times(), 1, "the syncs tell of every change");
        assert!(!test.syncs(limited("s5", 1)).await);
        assert_eq!((test.there().await, test.list.times()), (both, 2), "one too many");
        assert!(test.syncs(limited("s6", 1)).await);
        test.has(&[alice]);
        assert_eq!(complete().await, (2, 3), "for a message that does not do");
        assert!(test.syncs(no_news("s7")).await);
        let left = changes(1, &[member(MALLORY, "$left", "leave")]);
        assert!(!test.syncs(sync_with("s8", left)).await);
        assert_eq!((test.there().await, test.list.times()), (only_alice, 3));
    });
}

/// The syncs name only those who have written. Whoever wants to know who is
/// in the room gets the whole list when the server says that there are more,
/// and whoever wants to know who has left or is banned gets it in any case,
/// once. Of a single one the client asks for that one.
#[test]
fn whoever_needs_all_members_gets_them() {
    usir_testkit::block_on(async {
        let test = Members::new().await;
        let all = [
            member(ALICE, "$alice", "join"),
            member(BOB, "$bob", "join"),
            member(MALLORY, "$mallory", "ban"),
        ];
        test.has(&all);
        assert!(!test.syncs(came_to_the_room(2)).await);
        test.one.gets(200, r#"{"membership":"join"}"#.to_owned());
        assert_eq!(test.membership(BOB).await, Ok(Some(json!("join"))));
        test.one.gets(404, NOT_FOUND.to_owned());
        assert_eq!(test.membership("@nobody:example.org").await, Ok(None));
        assert_eq!(test.membership(ALICE).await, Ok(Some(json!("join"))));
        assert_eq!((test.one.times(), test.list.times()), (2, 0));
        test.one.gets(502, "{}".to_owned());
        assert!(test.membership(BOB).await.is_err());

        let both = Ok([ALICE, BOB].map(ToOwned::to_owned).to_vec());
        assert_eq!((test.there().await, test.list.times()), (both.clone(), 1));
        assert!(test.syncs(no_news("s2")).await);
        assert_eq!(test.membership(MALLORY).await, Ok(Some(json!("ban"))));
        assert_eq!(test.membership("@nobody:example.org").await, Ok(None));
        assert_eq!(test.one.times(), 3);

        // As many as the server says, which says nothing about the others.
        let test = Members::new().await;
        test.has(&all);
        let both_wrote = changes(2, &all[..2]);
        assert!(!test.syncs(sync_with("s1", both_wrote)).await);
        assert_eq!((test.there().await, test.list.times()), (both, 0));
        let ids = ids(&[(ALICE, "$alice"), (BOB, "$bob"), (MALLORY, "$mallory")]);
        for _ in 0..2 {
            assert_eq!((test.everybody().await, test.list.times()), (ids.clone(), 1));
        }
    });
}

/// The server has written the list when a sync tells of somebody who left,
/// and the list comes after that. They must not be back: they would get the
/// next room keys.
#[test]
fn a_late_list_does_not_bring_back_who_has_left() {
    usir_testkit::block_on(async {
        let test = Members::new().await;
        let list = [ALICE, BOB, MALLORY].map(|user| member(user, "$list", "join"));
        test.has(&list);
        assert!(!test.syncs(came_to_the_room(3)).await);
        test.list.goes_on.clear();
        let (everybody, ()) = futures::join!(test.everybody(), async {
            test.asked().await;
            let left = changes(2, &[member(MALLORY, "$left", "leave")]);
            assert!(!test.syncs(sync_with("s2", left)).await);
            test.list.goes_on.set();
        });
        assert_eq!(everybody, ids(&[(ALICE, "$list"), (BOB, "$list"), (MALLORY, "$left")]));
        assert_eq!(test.there().await, Ok([ALICE, BOB].map(ToOwned::to_owned).to_vec()));
        assert!(test.syncs(no_news("s3")).await);
        assert_eq!(test.list.times(), 1);
    });
}

/// The server has written the list when the account leaves the room and comes
/// back. Whoever left in between, no sync says, so the client asks again.
#[test]
fn a_list_from_before_the_account_came_back_does_not_count() {
    usir_testkit::block_on(async {
        let test = Members::new().await;
        test.has(&[ALICE, BOB, MALLORY].map(|user| member(user, "$list", "join")));
        assert!(!test.syncs(came_to_the_room(3)).await);
        test.list.goes_on.clear();
        let (everybody, ()) = futures::join!(test.everybody(), async {
            test.asked().await;
            let mut back = member(ALICE, "$back", "join");
            back["unsigned"] = json!({ "replaces_state": "$away" });
            assert!(!test.syncs(sync_with("s2", changes(2, &[back.clone()]))).await);
            test.has(&[back, member(BOB, "$list", "join")]);
            test.list.goes_on.set();
        });
        assert_eq!(everybody, ids(&[(ALICE, "$back"), (BOB, "$list")]));
        assert_eq!(test.list.times(), 2);
    });
}

/// Before a sync has brought a room that the account came to, nothing would
/// go with the list of its members. Whoever wants it gets it after that one.
#[test]
fn the_list_of_a_new_room_comes_after_the_sync_that_brings_it() {
    usir_testkit::block_on(async {
        let test = Members::new().await;
        test.has(&[ALICE, BOB].map(|user| member(user, "$list", "join")));
        test.client.join(&Members::room()).await.expect("join");
        assert_eq!(test.everybody().await, BTreeMap::new());
        assert!(!test.syncs(no_news("s0")).await);
        assert_eq!(test.list.times(), 0);

        assert!(!test.syncs(came_to_the_room(2)).await);
        test.asked().await;
        assert_eq!(test.everybody().await, ids(&[(ALICE, "$list"), (BOB, "$list")]));
        assert!(test.syncs(no_news("s2")).await);
        assert_eq!(test.list.times(), 1);
    });
}

/// Who left the room while the account was not in it, no sync says. What the
/// client has from before does not count once a sync has brought the room
/// again, however many it knows.
#[test]
fn who_left_while_the_account_was_away_is_not_there() {
    usir_testkit::block_on(async {
        let test = Members::new().await;
        let all = [ALICE, BOB, MALLORY].map(|user| member(user, "$joined", "join"));
        assert!(!test.syncs(sync_with("s1", changes(3, &all))).await);
        assert_eq!(test.there().await.expect("the members").len(), 3);
        let left = json!({ "timeline": { "events": [member(ALICE, "$out", "leave")] } });
        let left = json!({ "next_batch": "s2", "rooms": { "leave": { Members::room().as_str(): left } } });
        assert!(!test.syncs(left.to_string()).await);
        test.client.join(&Members::room()).await.expect("join");
        assert_eq!(test.there().await, Ok([BOB, MALLORY].map(ToOwned::to_owned).to_vec()));
        assert_eq!(test.membership(MALLORY).await, Ok(Some(json!("join"))));
        assert_eq!((test.list.times(), test.one.times()), (0, 0));
        let back = member(ALICE, "$back", "join");
        let mut news = changes(2, std::slice::from_ref(&back));
        news["timeline"]["limited"] = json!(true);
        assert!(!test.syncs(sync_with("s3", news)).await);

        assert_eq!(test.membership(ALICE).await, Ok(Some(json!("join"))));
        assert_eq!(test.one.times(), 0);
        test.one.gets(200, r#"{"membership":"leave"}"#.to_owned());
        assert_eq!(test.membership(MALLORY).await, Ok(Some(json!("leave"))));
        let peer = UserId::new(BOB);
        let rule = KeyRule::Direct {
            peer,
            master_key: MasterKey::new("bob's"),
        };
        test.client
            .set_key_rule(&Members::room(), rule)
            .await
            .expect("set the key rule");
        let out = member(MALLORY, "$left", "leave");
        test.has(&[back, all[1].clone(), out]);
        assert_eq!(test.takes(no_news("s4")).await, [], "mallory is not in this chat");
        test.asked().await;

        let both = Ok([ALICE, BOB].map(ToOwned::to_owned).to_vec());
        assert_eq!((test.there().await, test.list.times()), (both, 1));
        assert_eq!(test.membership(MALLORY).await, Ok(Some(json!("leave"))));
        assert_eq!(test.one.times(), 1);
        assert!(test.syncs(no_news("s5")).await);
    });
}

/// The list comes while somebody asks about one account that left while their
/// own was away, however far they are with that. From then on it counts, and
/// what they had read before it does not.
#[test]
fn a_list_can_come_while_somebody_asks_about_one_account() {
    /// Each time long enough for the store to say what it was asked for.
    const STEP: Duration = Duration::from_millis(10);
    usir_testkit::block_on(async {
        let (mut steps, mut in_no_time) = (0, 0);
        loop {
            steps += 1;
            let test = Members::new().await;
            let all = [ALICE, BOB, MALLORY].map(|user| member(user, "$joined", "join"));
            assert!(!test.syncs(sync_with("s1", changes(3, &all))).await);
            let back = member(ALICE, "$back", "join");
            let mut news = changes(2, std::slice::from_ref(&back));
            news["timeline"]["limited"] = json!(true);
            assert!(!test.syncs(sync_with("s2", news)).await);
            test.one.gets(200, r#"{"membership":"leave"}"#.to_owned());
            test.has(&[back, all[1].clone(), member(MALLORY, "$left", "leave")]);

            let mut asks = pin!(test.membership(MALLORY));
            let mut has_heard = false;
            for _ in 0..steps {
                has_heard = has_heard || poll!(&mut asks).is_ready();
                let step = tokio::task::spawn_blocking(|| thread::sleep(STEP));
                step.await.expect("wait");
            }
            if has_heard {
                if steps > 2 {
                    return;
                }
                // A busy machine can have the store answer before they wait.
                in_no_time += 1;
                assert!(
                    in_no_time < 20,
                    "the list came each time before they asked, or after it"
                );
                steps = 0;
                continue;
            }
            assert_eq!(test.there().await, Ok([ALICE, BOB].map(ToOwned::to_owned).to_vec()));
            assert_eq!(
                asks.await,
                Ok(Some(json!("leave"))),
                "the list came after {steps} steps"
            );
        }
    });
}

/// Without an answer readers go on with what is here. The client asks again
/// after a sync, but not all the time, and a sync tells when the list has
/// come.
#[test]
fn a_list_that_does_not_come_can_come_later() {
    usir_testkit::block_on(async {
        let test = Members::new().await;
        // The SDK does not try this again by itself.
        test.list
            .gets(403, r#"{"errcode":"M_FORBIDDEN","error":"Not now"}"#.to_owned());
        assert!(!test.syncs(came_to_the_room(2)).await);
        let after = async |seconds: u64| {
            test.clock.advance(Duration::from_secs(seconds));
            assert!(!test.syncs(no_news("s2")).await);
        };
        let only_alice = ids(&[(ALICE, "$alice")]);
        assert_eq!(test.everybody().await, only_alice);
        // The second pause is twice as long.
        for (almost, asked) in [(29, 1), (59, 2)] {
            test.asked().await;
            assert_eq!(test.there().await.expect_err("the answer").kind, ErrorKind::Forbidden);
            assert_eq!(test.everybody().await, only_alice);
            after(almost).await;
            assert_eq!(test.everybody().await, only_alice);
            assert_eq!(test.list.times(), asked);
            if asked == 2 {
                test.has(&[ALICE, BOB].map(|user| member(user, "$list", "join")));
            }
            after(1).await;
        }
        test.asked().await;
        assert_eq!(test.there().await, Ok([ALICE, BOB].map(ToOwned::to_owned).to_vec()));
        assert!(test.syncs(no_news("s3")).await);
        assert_eq!(test.everybody().await, ids(&[(ALICE, "$list"), (BOB, "$list")]));
        assert_eq!(test.list.times(), 3);
    });
}

/// Nobody who only reads waits for long. The question goes on without them,
/// until the app has the syncs stop.
#[test]
fn a_list_can_come_after_nobody_waits_for_it_any_more() {
    usir_testkit::block_on(async {
        let test = Members::new().await;
        test.has(&[ALICE, BOB].map(|user| member(user, "$list", "join")));
        assert!(!test.syncs(came_to_the_room(2)).await);
        test.list.goes_on.clear();
        let only_alice = ids(&[(ALICE, "$alice")]);
        let (everybody, ()) = futures::join!(test.everybody(), async {
            test.asked().await;
            assert_eq!(test.clock.pending_sleeps(), 1);
            test.clock.advance(Duration::from_secs(10));
        });
        assert_eq!(everybody, only_alice);
        // Whoever comes later has waited already.
        assert_eq!(test.everybody().await, only_alice);
        assert_eq!(test.list.times(), 1);

        // It is not asked for again before a sync shows that the server is
        // there.
        test.client.interrupt_sync();
        assert!(!test.syncs(no_news("s2")).await);
        test.asked().await;
        assert_eq!(test.list.times(), 2);
        assert!(!test.syncs(no_news("s3")).await);
        test.list.goes_on.set();
        let all = ids(&[(ALICE, "$list"), (BOB, "$list")]);
        assert_eq!((test.everybody().await, test.list.times()), (all, 2));
        assert!(test.syncs(no_news("s4")).await);
    });
}

/// A sync does not wait for other news when a list has come, before it or
/// meanwhile. One that waits asks for the same again.
#[test]
fn a_list_that_comes_is_news() {
    usir_testkit::block_on(async {
        const LONG: Duration = Duration::from_secs(30);
        let test = Members::new().await;
        // What the syncs have asked for since the last call.
        let asked = || {
            let mut asked = test.sync.asked.lock().expect("the questions");
            let asked = asked.drain(..).map(|url| {
                let values: BTreeMap<_, _> = url.query_pairs().into_owned().collect();
                (values["since"].clone(), values["timeout"].clone())
            });
            asked.collect::<Vec<_>>()
        };
        let [waits, waits_not] = ["30000", "0"].map(ToOwned::to_owned);
        let list = SyncItem::Members {
            room_id: Members::room(),
        };
        assert!(!test.syncs(came_to_the_room(2)).await);
        test.sync.asked.lock().expect("the questions").clear();

        // Nothing has come after an error.
        test.list
            .gets(403, r#"{"errcode":"M_FORBIDDEN","error":"Not now"}"#.to_owned());
        assert_eq!(test.everybody().await.len(), 1);
        test.sync.gets(200, no_news("s2"));
        assert_eq!(test.client.sync_once(LONG).await, Ok(Vec::new()));
        assert_eq!(asked(), [("s1".to_owned(), waits.clone())]);

        test.clock.advance(Duration::from_secs(30));
        test.has(&[ALICE, BOB].map(|user| member(user, "$list", "join")));
        test.sync.gets(200, no_news("s3"));
        for question in [&test.sync, &test.list] {
            question.is_there.clear();
            question.goes_on.clear();
        }
        let (items, everybody, ()) = futures::join!(test.client.sync_once(LONG), test.everybody(), async {
            test.sync.is_asked().await;
            test.list.is_asked().await;
            test.list.goes_on.set();
            test.sync.is_asked().await;
            test.sync.goes_on.set();
        });
        assert_eq!(items, Ok(vec![list.clone()]));
        assert_eq!(everybody, ids(&[(ALICE, "$list"), (BOB, "$list")]));
        let before = "s2".to_owned();
        assert_eq!(asked(), [(before.clone(), waits.clone()), (before, waits_not.clone())]);

        // Something was left out, so that a message needs another list.
        let mut news = changes(2, &[]);
        news["timeline"]["limited"] = json!(true);
        assert!(!test.syncs(sync_with("s4", news)).await);
        let complete = test.client.complete_members(&Members::room()).await;
        assert_eq!((complete.expect("the whole list").len(), test.list.times()), (2, 3));
        asked();
        test.sync.gets(200, no_news("s5"));
        assert_eq!(test.client.sync_once(LONG).await, Ok(vec![list]));
        assert_eq!(test.client.sync_once(LONG).await, Ok(Vec::new()));
        assert_eq!(asked(), [("s4".to_owned(), waits_not), ("s5".to_owned(), waits)]);
    });
}

/// Somebody who is in a channel without being in the space of its community
/// is reported after a while. Before that the client gets to know who is in
/// the space: a new phone has heard of hardly anybody there. It asks for that
/// one list by itself, not for those of all channels.
#[test]
fn nobody_is_a_stranger_before_the_list_of_the_space_is_there() {
    const SERVICE: &str = "@service:example.org";
    usir_testkit::block_on(async {
        let test = Members::new().await;
        let space = RoomId::new("!space:example.org");
        let made = json!({ "room_version": "12" });
        let channel = created_room_id(&UserId::new(SERVICE), Timestamp::from_millis(1), &made).expect("an ID");
        let created = json!({
            "type": "m.room.create", "state_key": "", "sender": SERVICE, "event_id": "$created",
            "origin_server_ts": 1, "content": made,
        });
        let [alice, bob, mallory] = [ALICE, BOB, MALLORY].map(|user| member(user, "$joined", "join"));
        let first = json!({
            "next_batch": "s1",
            "rooms": { "join": {
                space.as_str(): changes(2, std::slice::from_ref(&alice)),
                channel.as_str(): changes(3, &[created, alice.clone(), bob.clone(), mallory]),
            } },
        });
        test.has(&[alice, bob]);
        let strangers = async |answer: String| {
            let items = test.takes(answer).await.into_iter();
            let strangers = items.filter_map(|item| match item {
                SyncItem::KeyRuleAlert(KeyRuleAlert::OutsideCommunity { user_id, .. }) => Some(user_id.to_string()),
                _ => None,
            });
            strangers.collect::<Vec<_>>()
        };
        let nobody: [String; 0] = [];

        assert_eq!(strangers(first.to_string()).await, nobody);
        let rule = KeyRule::Community { space: space.clone() };
        test.client
            .set_key_rule(&channel, rule)
            .await
            .expect("set the key rule");
        assert_eq!(strangers(no_news("s2")).await, nobody);
        test.asked().await;
        assert_eq!(test.client.members(&space).await.expect("the members").len(), 2);
        let of_the_space = |url: &Url| url.path().contains("space");
        assert!(test.list.asked.lock().expect("the questions").iter().all(of_the_space));

        assert_eq!(strangers(no_news("s3")).await, nobody);
        test.clock.advance(OUTSIDE_COMMUNITY_AFTER);
        assert_eq!(test.list.times(), 1);
        assert_eq!(strangers(no_news("s4")).await, [MALLORY]);
        assert_eq!(test.list.times(), 3, "both once more, before anybody hears of it");
    });
}

/// Of a room that is new to this device a sync gives the latest events by
/// their place in the room, and the token before them goes by when the server
/// got them: what it fetched from another server can be on either side
/// (#1135). So the client asks from the end of the sync on, and gives what the
/// sync did not. Between two syncs the token is right.
#[test]
fn what_a_new_room_lacks_is_all_that_its_sync_did_not_give() {
    usir_testkit::block_on(async {
        let test = Members::new().await;
        let message = |id: &str| {
            json!({
                "type": "m.room.message", "sender": BOB, "event_id": id, "room_id": "!room:example.org",
                "origin_server_ts": 1, "content": { "msgtype": "m.text", "body": "Hi" },
            })
        };
        let limited = |token: &str, events: &[Value]| {
            let timeline = json!({ "events": events, "limited": true, "prev_batch": format!("before {token}") });
            sync_with(token, json!({ "timeline": timeline }))
        };
        let gap_of = async |answer: String| match test.takes(answer).await.into_iter().next() {
            Some(SyncItem::Gap { gap, .. }) => gap,
            other => panic!("no gap ahead of everything: {other:?}"),
        };
        // The next page, from the latest event back: the places it is asked
        // between, what comes of it, and what is left.
        let fill = async |gap: &TimelineGap, end: Option<&str>, events: &[Value]| {
            let answer = json!({ "start": "s", "end": end, "chunk": events });
            test.page.gets(200, answer.to_string());
            let page = test.client.fill_gap(&Members::room(), gap, 100).await;
            let GapPage { events, left, .. } = page.expect("fill the gap");
            let asked = test.page.asked.lock().expect("the pages");
            let url = asked.last().expect("a page");
            let of_url = |name: &str| {
                let mut pairs = url.query_pairs().filter(|(this, _)| this == name);
                pairs.next().map(|(_, value)| value.into_owned())
            };
            let events: Vec<String> = events.iter().map(|event| event.event_id.to_string()).collect();
            ((of_url("from"), of_url("to")), events, left)
        };
        let from = |token: &str, to: Option<&str>| (Some(token.to_owned()), to.map(ToOwned::to_owned));

        let came = member(ALICE, "$5", "join");
        let gap = gap_of(limited("s1", &[message("$3"), came.clone()])).await;
        // The server has fetched one more in the meantime.
        let (places, events, left) = fill(&gap, Some("e1"), &[came, message("$4")]).await;
        assert_eq!((places, events), (from("s1", None), vec!["$4".to_owned()]));
        let left = left.expect("there is more");
        let (places, events, left) = fill(&left, Some("e2"), &[message("$3")]).await;
        assert_eq!((places, events), (from("e1", None), Vec::new()));
        let left = left.expect("there is more");
        let (places, events, left) = fill(&left, None, &[message("$2"), message("$1")]).await;
        assert_eq!(places, from("e2", None));
        assert_eq!((events, left), (vec!["$1".to_owned(), "$2".to_owned()], None));

        let gap = gap_of(limited("s2", &[message("$8")])).await;
        let (places, events, _) = fill(&gap, None, &[message("$7"), message("$6")]).await;
        assert_eq!(places, from("before s2", Some("s1")));
        assert_eq!(events, ["$6", "$7"]);
    });
}

/// Of a large room a sync names only those who have written, and it brings
/// more messages than Synapse gives by itself, so that there is no gap after
/// every short absence. The first sync and the one after a failure are short:
/// over a slow network the next one could fail as well. Nothing asks for what
/// nobody shows.
#[test]
fn a_sync_brings_what_this_device_needs() {
    usir_testkit::block_on(async {
        let test = Members::new().await;
        let sync = async |answer: (u16, String)| {
            test.sync.gets(answer.0, answer.1);
            let outcome = test.client.sync_once(Duration::ZERO).await;
            let asked = test.sync.asked.lock().expect("the syncs");
            let url = asked.last().expect("a sync");
            let filter = url
                .query_pairs()
                .find(|(name, _)| name == "filter")
                .expect("a filter")
                .1;
            let filter: Value = serde_json::from_str(&filter).expect("read the filter");
            let limit = filter["room"]["timeline"]["limit"].clone();
            let all_but_limit = json!({
                "presence": { "types": [] },
                "room": {
                    "ephemeral": { "types": [] },
                    "state": { "lazy_load_members": true },
                    "timeline": { "limit": limit },
                },
            });
            assert_eq!(filter, all_but_limit);
            (outcome.is_ok(), limit)
        };
        let broken = || (502, NOT_FOUND.to_owned());
        assert_eq!(sync(broken()).await, (false, json!(10)));
        assert_eq!(sync((200, no_news("s1"))).await, (true, json!(10)));
        assert_eq!(sync((200, no_news("s2"))).await, (true, json!(50)));
        assert_eq!(sync(broken()).await, (false, json!(50)));
        assert_eq!(sync(broken()).await, (false, json!(10)));
        assert_eq!(sync((200, no_news("s3"))).await, (true, json!(10)));

        // One that the app gives up says nothing about the network.
        test.sync.is_there.clear();
        test.sync.goes_on.clear();
        let there = Arc::clone(&test.sync);
        let (given_up, ()) = futures::join!(test.client.sync_once(Duration::ZERO), async {
            let begun = tokio::task::spawn_blocking(move || there.is_there.wait());
            begun.await.expect("wait for the client");
            test.client.interrupt_sync();
        });
        assert_eq!(given_up.expect_err("nobody answers").kind, ErrorKind::Cancelled);
        test.sync.goes_on.set();
        assert_eq!(sync((200, no_news("s4"))).await, (true, json!(50)));
    });
}

/// How long the SDK waits for the devices of an account before it sends a
/// message without them.
const WAITS: Duration = Duration::from_secs(5);

/// A homeserver with two encrypted rooms, each with alice and bob in it, for a
/// client that writes there. Bob has one phone, and alice none but this one.
struct TwoRooms {
    sync: Arc<Question>,
    /// For the devices of somebody.
    devices: Arc<Question>,
    /// For a key to begin a session with bob's phone.
    claim: Arc<Question>,
    /// For the members of a room.
    list: Arc<Question>,
    client: MatrixClient,
    _server: TestServer,
    _dir: tempfile::TempDir,
}

impl TwoRooms {
    const ROOMS: [&str; 2] = ["!one:example.org", "!two:example.org"];

    async fn new() -> Self {
        let [sync, devices, claim, list] = [(); 4].map(|()| Arc::new(Question::new()));
        let (to_sync, to_devices, to_claim, to_list) = (sync.clone(), devices.clone(), claim.clone(), list.clone());
        let writes = move |request: &str, stream: &mut TcpStream| {
            let (status, body) = if request.contains("/sync") {
                to_sync.answers(request)
            } else if request.contains("/keys/query") {
                to_devices.answers(request)
            } else if request.contains("/keys/claim") {
                to_claim.answers(request)
            } else if request.contains("/members") {
                to_list.answers(request)
            } else if request.contains("/keys/upload") {
                (200, r#"{"one_time_key_counts":{"signed_curve25519":50}}"#.to_owned())
            } else if request.contains("/sendToDevice/") {
                (200, "{}".to_owned())
            } else if request.contains("/send/m.room.encrypted/") {
                (200, r#"{"event_id":"$sent"}"#.to_owned())
            } else {
                (404, NOT_FOUND.to_owned())
            };
            stream.write_all(written(status, &body).as_bytes())
        };
        let server = TestServer::writing(Arc::new(writes), "/");
        let dir = tempfile::tempdir().expect("temporary directory");
        let config = MatrixConfig {
            // The account has no cross-signing on this server.
            key_recipients: KeyRecipients::AllDevices,
            ..MatrixConfig::new(&server.url, dir.path())
        };
        let client = client_with(config).await;
        devices.gets(200, Self::devices().await);
        // The server has no key left.
        claim.gets(200, r#"{"one_time_keys":{}}"#.to_owned());
        let members = [ALICE, BOB].map(|user| member(user, "$joined", "join"));
        list.gets(200, json!({ "chunk": members }).to_string());
        let mut room = changes(2, &members);
        room["state"]["events"] = json!([{
            "type": "m.room.encryption", "state_key": "", "sender": ALICE, "event_id": "$encryption",
            "origin_server_ts": 1, "content": { "algorithm": "m.megolm.v1.aes-sha2" },
        }]);
        let [one, two] = Self::ROOMS;
        let rooms = json!({ "next_batch": "s1", "rooms": { "join": { one: room, two: room } } });
        sync.gets(200, rooms.to_string());
        client.sync_once(Duration::ZERO).await.expect("sync");
        for room in Self::ROOMS {
            let set = client.set_key_rule(&RoomId::new(room), with_bob()).await;
            set.expect("set the key rule");
        }
        for question in [&sync, &devices, &claim, &list] {
            question.is_there.clear();
        }
        Self {
            sync,
            devices,
            claim,
            list,
            client,
            _server: server,
            _dir: dir,
        }
    }

    /// The devices of both, as `/keys/query` shows them: of alice, who has no
    /// other phone than this one, nothing.
    async fn devices() -> String {
        let (user, device) = (ruma::user_id!("@bob:example.org"), ruma::device_id!("BOBSPHONE"));
        let phone = OlmMachine::new(user, device).await;
        let requests = phone.outgoing_requests().await.expect("the first requests");
        let keys = requests.iter().find_map(|request| match request.request() {
            AnyOutgoingRequest::KeysUpload(upload) => upload.device_keys.clone(),
            _ => None,
        });
        let mut shown: Value = serde_json::from_str(BOBS_KEYS).expect("bob's keys");
        shown["device_keys"] = json!({ ALICE: {}, BOB: { "BOBSPHONE": keys.expect("the phone's keys") } });
        shown.to_string()
    }

    /// The answer to a sync which says that alice's devices changed.
    fn alice_changed(token: &str) -> String {
        json!({ "next_batch": token, "device_lists": { "changed": [ALICE] } }).to_string()
    }

    /// Writes a message in `room`, and says how long that took.
    async fn write(&self, room: &str) -> Duration {
        let begun = Instant::now();
        let sent = send_hello(&self.client, &RoomId::new(room)).await;
        assert_eq!(sent, Ok(EventId::new("$sent")), "{room}");
        begun.elapsed()
    }
}

/// A sync says that alice's devices changed, and the server does not answer
/// the question for them. Nobody syncs after that, which is when the SDK would
/// ask again. It knows no device of hers but this one, so without an answer
/// every message would wait until the SDK gives up. The first one asks itself.
#[test]
fn a_message_asks_for_the_devices_that_it_waits_for() {
    usir_testkit::block_on(async {
        let test = TwoRooms::new().await;
        let [room, _] = TwoRooms::ROOMS;
        let known = test.devices.times();
        assert!(test.write(room).await < WAITS);
        assert_eq!(test.devices.times(), known, "since the first sync");

        let answer = test.devices.answer.lock().expect("the answer").1.clone();
        test.devices.gets(502, "{}".to_owned());
        test.sync.gets(200, TwoRooms::alice_changed("s2"));
        test.client.sync_once(Duration::ZERO).await.expect("sync");
        assert_eq!(test.devices.times(), known + 1);

        test.devices.gets(200, answer);
        assert!(test.write(room).await < WAITS);
        let known = test.devices.times();
        assert!(test.write(room).await < WAITS);
        assert_eq!(test.devices.times(), known, "since the message before");
    });
}

/// Two messages are on their way, each in its room. The first one waits for a
/// key from the server, and the second one for the first. Then a sync says
/// that alice's devices changed. The SDK asks for them when it has taken the
/// sync in, but before that it waits for both messages, and the second one
/// would wait for the answer. So one of the messages asks; and when it was the
/// first one, and that is out before the answer comes, the second one asks once
/// more.
#[test]
fn a_message_asks_while_the_sync_waits_for_it() {
    usir_testkit::block_on(async {
        for first_asks in [true, false] {
            let test = &TwoRooms::new().await;
            let [one, two] = TwoRooms::ROOMS;
            let begun = Instant::now();
            test.sync.gets(200, TwoRooms::alice_changed("s2"));
            test.sync.goes_on.clear();
            test.claim.goes_on.clear();
            let first = async {
                test.sync.is_asked().await;
                test.write(one).await;
                test.devices.goes_on.set();
            };
            let second = async {
                test.claim.is_asked().await;
                test.list.is_there.clear();
                futures::join!(test.write(two), async {
                    test.list.is_asked().await;
                    // Time for the second message to get behind the first one.
                    tokio::time::sleep(Duration::from_millis(200)).await;
                    test.devices.goes_on.clear();
                    test.sync.goes_on.set();
                    test.devices.is_asked().await;
                    test.claim.goes_on.set();
                });
            };
            let sync = async { test.client.sync_once(Duration::ZERO).await.expect("sync") };
            match first_asks {
                true => drop(futures::join!(first, second, sync)),
                false => drop(futures::join!(second, first, sync)),
            }
            assert!(begun.elapsed() < WAITS, "{first_asks}");
        }
    });
}
