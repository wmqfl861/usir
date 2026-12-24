// SPDX-License-Identifier: AGPL-3.0-only

//! What the client makes of a homeserver's answers, against a small server
//! in the test: no request is retried inside, errors keep the server's code,
//! with a code of our own only for a refused restricted join and for a
//! message that never left, a login sends the client nowhere else, no message
//! leaves in the clear because the server hides that a room is encrypted, a
//! sync can be given up as long as nothing of the answer is there, rooms
//! that the server's list no longer has are gone, and members whom only the
//! whole list of a room names are known.

use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use serde_json::json;
use usir_matrix::selfcheck::ask_versions;
use usir_matrix::{KeyRecipients, MatrixClient, MatrixConfig};
use usir_testkit::clock::ManualClock;
use usir_types::error::codes::{CANCELLED, M_FORBIDDEN, M_LIMIT_EXCEEDED};
use usir_types::matrix::{CreateRoom, KeyRule, Membership, Session, SyncItem, codes};
use usir_types::{DeviceId, ErrorKind, EventId, MasterKey, MatrixGateway, RoomId, UserId, UsirError};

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
    let session = Session {
        user_id: UserId::new("@alice:example.org"),
        device_id: DeviceId::new("ALICEDEVICE"),
        access_token: "token".to_owned(),
        refresh_token: None,
    };
    client.restore_session(session).await.expect("restore the session");
    client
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

    let nobody = TcpListener::bind("127.0.0.1:0")
        .and_then(|listener| listener.local_addr())
        .expect("a free port");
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
    });
}

/// A server can name a member in no sync, and still have the room keys go to
/// them: by the whole list, for which the client asks before a message. The
/// next sync says that there is another list, once, and the client has them
/// from then on, also when a later list leaves them out, until a sync says
/// that they left.
#[test]
fn members_that_only_the_whole_list_names_are_known() {
    const ALICE: &str = "@alice:example.org";
    const MALLORY: &str = "@mallory:example.org";
    const JOINED: &str = r#"{"next_batch":"s1","rooms":{"join":{"!room:example.org":{"timeline":{"events":[
        {"type":"m.room.member","state_key":"@alice:example.org","event_id":"$alice","sender":"@alice:example.org",
         "origin_server_ts":1,"content":{"membership":"join"}}
    ],"limited":false,"prev_batch":"p1"}}}}}"#;
    const LIMITED: &str = r#"{"next_batch":"s2","rooms":{"join":{"!room:example.org":{"timeline":
        {"events":[],"limited":true,"prev_batch":"p2"}}}}}"#;
    const LEFT: &str = r#"{"next_batch":"s3","rooms":{"join":{"!room:example.org":{"timeline":{"events":[
        {"type":"m.room.member","state_key":"@mallory:example.org","event_id":"$left","sender":"@mallory:example.org",
         "origin_server_ts":3,"content":{"membership":"leave"}}
    ],"limited":false,"prev_batch":"p3"}}}}}"#;
    const NO_NEWS: &str = r#"{"next_batch":"s4"}"#;
    const BOTH: &str = r#"{"chunk":[
        {"type":"m.room.member","state_key":"@alice:example.org","event_id":"$alice","sender":"@alice:example.org",
         "room_id":"!room:example.org","origin_server_ts":1,"content":{"membership":"join"}},
        {"type":"m.room.member","state_key":"@mallory:example.org","event_id":"$hidden","sender":"@mallory:example.org",
         "room_id":"!room:example.org","origin_server_ts":2,"content":{"membership":"join"}}
    ]}"#;
    const ONLY_ALICE: &str = r#"{"chunk":[
        {"type":"m.room.member","state_key":"@alice:example.org","event_id":"$alice","sender":"@alice:example.org",
         "room_id":"!room:example.org","origin_server_ts":1,"content":{"membership":"join"}}
    ]}"#;

    usir_testkit::block_on(async {
        let script = Arc::new(Mutex::new((JOINED, BOTH)));
        let script_of_server = Arc::clone(&script);
        let answers = move |request: &str| {
            let (sync, list) = *script_of_server.lock().expect("the script");
            if request.contains("/members") {
                (200, list)
            } else if request.contains("/sync") {
                (200, sync)
            } else if request.contains("/keys/upload") {
                (200, r#"{"one_time_key_counts":{"signed_curve25519":50}}"#)
            } else {
                (404, NOT_FOUND)
            }
        };
        let server = TestServer::new(Arc::new(answers), "/members");
        let dir = tempfile::tempdir().expect("temporary directory");
        let client = client(&server, &dir).await;
        let room = RoomId::new("!room:example.org");
        // Whether this sync says that there is another list.
        let sync = async |answer: &'static str| {
            script.lock().expect("the script").0 = answer;
            let items = client.sync_once(Duration::ZERO).await.expect("sync");
            let of_lists = items.iter().filter(|item| match item {
                SyncItem::Members { room_id } => {
                    assert_eq!(*room_id, room);
                    true
                }
                _ => false,
            });
            of_lists.count()
        };
        // Who is in the room for all this device has, and how often it has
        // asked for the whole list.
        let known = async || {
            let members = client.members(&room).await.expect("the members").into_iter();
            let members = members.filter(|member| member.membership == Membership::Join);
            let members: Vec<_> = members.map(|member| member.user_id.to_string()).collect();
            let events = client.state_events(&room, "m.room.member").await.expect("their events");
            let events = events.into_iter().filter(|event| event.content["membership"] == "join");
            let mut named: Vec<_> = events.filter_map(|event| event.state_key).collect();
            named.sort();
            assert_eq!(named, members);
            (members, server.requests())
        };
        let only_alice = vec![ALICE.to_owned()];
        let both = vec![ALICE.to_owned(), MALLORY.to_owned()];

        assert_eq!(sync(JOINED).await, 0);
        assert_eq!(known().await, (only_alice.clone(), 0));
        client.complete_members(&room).await.expect("the whole list");
        assert_eq!(known().await, (both.clone(), 1));
        assert_eq!(sync(NO_NEWS).await, 1);
        client.complete_members(&room).await.expect("the same list");
        assert_eq!(known().await, (both.clone(), 1), "nothing can be missing");
        assert_eq!(sync(NO_NEWS).await, 0);

        assert_eq!(sync(LIMITED).await, 0);
        script.lock().expect("the script").1 = ONLY_ALICE;
        client.complete_members(&room).await.expect("another list");
        assert_eq!(known().await, (both, 2));
        assert_eq!(sync(NO_NEWS).await, 1);
        assert_eq!(sync(LEFT).await, 0);
        assert_eq!(known().await, (only_alice, 2));
    });
}
