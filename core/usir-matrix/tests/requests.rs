// SPDX-License-Identifier: AGPL-3.0-only

//! What the client makes of a homeserver's answers, against a small server
//! in the test: no request is retried inside, errors keep the server's code,
//! with a code of our own only for a refused restricted join, and no message
//! leaves in the clear because the server hides that a room is encrypted.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

use serde_json::json;
use usir_matrix::{MatrixClient, MatrixConfig};
use usir_types::error::codes::{M_FORBIDDEN, M_LIMIT_EXCEEDED};
use usir_types::matrix::{CreateRoom, KeyRule, Session, codes};
use usir_types::{DeviceId, ErrorKind, MasterKey, MatrixGateway, RoomId, UserId, UsirError};

const VERSIONS: &str =
    r#"{"versions":["v1.1","v1.2","v1.3","v1.4","v1.5","v1.6","v1.7","v1.8","v1.9","v1.10","v1.11","v1.12"]}"#;

/// The status and the body for a request line.
type Answers = dyn Fn(&str) -> (u16, &'static str) + Send + Sync;

/// A homeserver that answers `/versions`, and every other request as it was
/// told to, and counts the requests whose path has `counted` in it.
struct TestServer {
    url: String,
    requests: Arc<AtomicUsize>,
}

impl TestServer {
    /// Answers every request with `status` and `body`.
    fn answering(status: u16, body: &'static str, counted: &'static str) -> Self {
        Self::new(Arc::new(move |_: &str| (status, body)), counted)
    }

    fn new(answers: Arc<Answers>, counted: &'static str) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("listen");
        let url = format!("http://{}", listener.local_addr().expect("address"));
        let requests = Arc::new(AtomicUsize::new(0));
        let count = Arc::clone(&requests);
        thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else {
                    return;
                };
                let (answers, count) = (Arc::clone(&answers), Arc::clone(&count));
                thread::spawn(move || answer(stream, &*answers, counted, &count));
            }
        });
        Self { url, requests }
    }

    fn requests(&self) -> usize {
        self.requests.load(Ordering::SeqCst)
    }
}

/// Answers the requests of one connection until the client closes it.
fn answer(stream: TcpStream, answers: &Answers, counted: &str, count: &AtomicUsize) {
    let Ok(mut writer) = stream.try_clone() else {
        return;
    };
    let mut reader = BufReader::new(stream);
    loop {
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
        let (status, body) = if request_line.contains("/_matrix/client/versions") {
            (200, VERSIONS)
        } else {
            if request_line.contains(counted) {
                count.fetch_add(1, Ordering::SeqCst);
            }
            answers(&request_line)
        };
        let response = format!(
            "HTTP/1.1 {status} Answer\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        );
        if writer.write_all(response.as_bytes()).is_err() {
            return;
        }
    }
}

/// A client with a restored session on `server`, whose stores live in `dir`.
async fn client(server: &TestServer, dir: &tempfile::TempDir) -> MatrixClient {
    let mut key = [0u8; 32];
    getrandom::fill(&mut key).expect("random store key");
    let config = MatrixConfig::new(&server.url, dir.path());
    let client = MatrixClient::new(config, &key).await.expect("open the client");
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

/// A server that creates and joins rooms but shows no `m.room.encryption`
/// for any; it counts the messages sent.
fn hiding_encryption() -> TestServer {
    TestServer::new(
        Arc::new(|request: &str| {
            if request.contains("/createRoom") || request.contains("/join") {
                (200, r#"{"room_id":"!room:example.org"}"#)
            } else {
                (404, r#"{"errcode":"M_NOT_FOUND","error":"Not found"}"#)
            }
        }),
        "/send/",
    )
}

async fn refused(client: &MatrixClient, room: &RoomId) -> UsirError {
    client
        .send_message(room, "m.room.message", json!({ "msgtype": "m.text", "body": "hello" }))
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
