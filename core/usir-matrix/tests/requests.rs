// SPDX-License-Identifier: AGPL-3.0-only

//! What the client makes of a homeserver's error answers, against a small
//! server in the test that answers every request the same way: no request
//! is retried inside, and errors keep the server's code, with a code of our
//! own only for a refused restricted join.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

use usir_matrix::{MatrixClient, MatrixConfig};
use usir_types::error::codes::{M_FORBIDDEN, M_LIMIT_EXCEEDED};
use usir_types::matrix::{Session, codes};
use usir_types::{DeviceId, ErrorKind, MatrixGateway, RoomId, UserId, UsirError};

const VERSIONS: &str =
    r#"{"versions":["v1.1","v1.2","v1.3","v1.4","v1.5","v1.6","v1.7","v1.8","v1.9","v1.10","v1.11","v1.12"]}"#;

/// A homeserver that answers `/versions` and every other request with
/// `status` and `body`, and counts the requests whose path has `counted`
/// in it.
struct TestServer {
    url: String,
    requests: Arc<AtomicUsize>,
}

impl TestServer {
    fn answering(status: u16, body: &'static str, counted: &'static str) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("listen");
        let url = format!("http://{}", listener.local_addr().expect("address"));
        let requests = Arc::new(AtomicUsize::new(0));
        let count = Arc::clone(&requests);
        thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else {
                    return;
                };
                let count = Arc::clone(&count);
                thread::spawn(move || answer(stream, status, body, counted, &count));
            }
        });
        Self { url, requests }
    }

    fn requests(&self) -> usize {
        self.requests.load(Ordering::SeqCst)
    }
}

/// Answers the requests of one connection until the client closes it.
fn answer(stream: TcpStream, status: u16, body: &str, counted: &str, count: &AtomicUsize) {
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
            (status, body)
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
