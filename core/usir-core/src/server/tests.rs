// SPDX-License-Identifier: AGPL-3.0-only

//! Servers on this machine that answer in ways that a U社 server does not.
//! What a real one does is in `tests/devserver.rs`.

mod communities;
mod own_data;
mod reports;
mod standing;

use std::net::{Ipv4Addr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::{TcpListener, TcpSocket, TcpStream};
use usir_testkit::clock::{ManualClock, PhoneClock};
use usir_types::crypto::ReauthCredential;
use usir_types::error::codes::{CERTIFICATE_DATE, M_UNKNOWN};
use usir_types::server_api::{
    CodeSession, FoundServer, LoginMethod, LoginResult, LoginService, OperatorContact, ReauthScope, ReauthSigner,
    ServerAddress, codes,
};
use usir_types::{DeviceId, ErrorKind, Result, ServerApi, Servers, Timestamp, UserId, UsirError};

use super::HttpServers;

/// The time on the servers here, as they write it and in milliseconds.
const DATE: &str = "Thu, 17 Dec 2026 00:00:00 GMT";
const DATE_MS: i64 = 1_797_465_600_000;

/// How far the clock of the phone is behind.
const BEHIND: Duration = Duration::from_secs(5 * 3600);

const TEN_MINUTES: Duration = Duration::from_secs(600);

/// A request as it came.
#[derive(Clone, Debug)]
struct Received {
    /// Method and path, such as `GET /`.
    line: String,
    host: String,
    authorization: Option<String>,
    body: Value,
}

impl Received {
    fn path(&self) -> &str {
        self.line.split_once(' ').expect("a method and a path").1
    }
}

#[derive(Clone)]
struct Reply {
    status: u16,
    date: Option<&'static str>,
    location: Option<String>,
    body: String,
}

fn reply(status: u16, body: impl ToString) -> Reply {
    Reply {
        status,
        date: Some(DATE),
        location: None,
        body: body.to_string(),
    }
}

fn redirect(to: impl Into<String>) -> Reply {
    Reply {
        location: Some(to.into()),
        ..reply(302, "")
    }
}

fn refusal(status: u16, code: &str) -> Reply {
    reply(status, json!({ "errcode": code, "error": "words of the server" }))
}

/// A server on this machine.
struct TestServer {
    address: SocketAddr,
    received: Arc<Mutex<Vec<Received>>>,
}

impl TestServer {
    async fn start(answer: impl Fn(&Received) -> Reply + Send + 'static) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("a free port");
        let address = listener.local_addr().expect("its address");
        let received = Arc::new(Mutex::new(Vec::new()));
        let log = Arc::clone(&received);
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                if let Some(request) = receive(&mut stream).await {
                    let reply = answer(&request);
                    log.lock().expect("not poisoned").push(request);
                    // The client may have stopped to read.
                    let _ = stream.write_all(written(&reply).as_bytes()).await;
                }
            }
        });
        Self { address, received }
    }

    /// A server that answers everything with `reply`.
    async fn always(reply: Reply) -> Self {
        Self::start(move |_| reply.clone()).await
    }

    fn url(&self) -> String {
        format!("http://{}", self.address)
    }

    fn address(&self) -> ServerAddress {
        ServerAddress {
            name: "example.org".to_owned(),
            url: self.url(),
        }
    }

    /// Its interfaces, without looking it up.
    fn api(&self, access_token: Option<&str>) -> Arc<dyn ServerApi> {
        servers().open(&self.address(), access_token)
    }

    fn received(&self) -> Vec<Received> {
        self.received.lock().expect("not poisoned").clone()
    }

    fn lines(&self) -> Vec<String> {
        self.received().into_iter().map(|request| request.line).collect()
    }
}

async fn receive(stream: &mut TcpStream) -> Option<Received> {
    let mut bytes = Vec::new();
    let end = loop {
        match bytes.windows(4).position(|four| four == b"\r\n\r\n") {
            Some(end) => break end + 4,
            None if stream.read_buf(&mut bytes).await.ok()? == 0 => return None,
            None => {}
        }
    };
    let head = String::from_utf8(bytes[..end].to_vec()).ok()?;
    let header = |wanted: &str| {
        let mut headers = head.lines().filter_map(|line| line.split_once(": "));
        let found = headers.find(|(name, _)| name.eq_ignore_ascii_case(wanted));
        found.map(|(_, value)| value.to_owned())
    };
    let length: usize = header("content-length").map_or(Some(0), |length| length.parse().ok())?;
    while bytes.len() < end + length {
        if stream.read_buf(&mut bytes).await.ok()? == 0 {
            return None;
        }
    }
    Some(Received {
        line: head.split_once(" HTTP/1.1\r\n")?.0.to_owned(),
        host: header("host")?,
        authorization: header("authorization"),
        body: serde_json::from_slice(&bytes[end..]).unwrap_or(Value::Null),
    })
}

fn written(reply: &Reply) -> String {
    let mut head = format!("HTTP/1.1 {} Test\r\nconnection: close\r\n", reply.status);
    if let Some(date) = reply.date {
        head.push_str(&format!("date: {date}\r\n"));
    }
    if let Some(location) = &reply.location {
        head.push_str(&format!("location: {location}\r\n"));
    }
    format!("{head}content-length: {}\r\n\r\n{}", reply.body.len(), reply.body)
}

/// The client of the app, except that it looks up servers without TLS. Its
/// clock is wrong.
fn servers() -> HttpServers {
    let clock = ManualClock::new(Timestamp::from_millis(DATE_MS).saturating_sub(BEHIND));
    let mut servers = HttpServers::new(Arc::new(clock)).expect("a client");
    servers.scheme = "http";
    servers
}

async fn find(server: &TestServer) -> Result<FoundServer> {
    servers().find(&server.address.to_string()).await
}

const WELL_KNOWN: &str = "/.well-known/matrix/client";
const SERVER_INFO: &str = "/_usir/client/v1/server_info";

fn info(server_name: &str) -> Value {
    json!({
        "v": 1,
        "server_name": server_name,
        "module_version": "1.2.3",
        "registration": { "methods": ["email"], "invite_code_required": false },
        "retention": {},
        "limits": {},
        "relay": { "available": false },
        "directory": false,
        "announcements": [],
    })
}

/// A U社 server that is where its name says, and has `well_known` written
/// down as its address.
async fn with_well_known(well_known: Reply) -> TestServer {
    TestServer::start(move |request| match request.path() {
        WELL_KNOWN => well_known.clone(),
        SERVER_INFO => reply(200, info(&request.host)),
        _ => refusal(404, "M_UNRECOGNIZED"),
    })
    .await
}

/// A server that answers `server_info` with `reply`.
async fn with_info(reply: Reply) -> TestServer {
    TestServer::start(move |request| match request.path() {
        SERVER_INFO => reply.clone(),
        _ => refusal(404, "M_UNRECOGNIZED"),
    })
    .await
}

/// The kind and the code of an error, whose text says nothing that must not
/// get into a log.
fn failure<T>(result: Result<T>) -> (ErrorKind, String) {
    let UsirError {
        kind, code, message, ..
    } = result.err().expect("an error");
    for hidden in ["127.0.0.1", "example.org", "s3cret", "words of the server"] {
        assert!(!message.contains(hidden), "{message}");
    }
    (kind, code)
}

fn unwell() -> (ErrorKind, String) {
    (ErrorKind::Unavailable, M_UNKNOWN.to_owned())
}

fn unsupported() -> (ErrorKind, String) {
    (ErrorKind::Unsupported, codes::SERVER_UNSUPPORTED.to_owned())
}

#[tokio::test]
async fn a_server_is_where_its_name_says() {
    let server = with_well_known(refusal(404, "M_UNRECOGNIZED")).await;
    let typed = format!(" LocalHost:{}\n", server.address.port());
    let found = servers().find(&typed).await.unwrap();
    let name = format!("localhost:{}", server.address.port());
    let address = ServerAddress {
        url: format!("http://{name}"),
        name,
    };
    assert_eq!(found.info.server_name, address.name);
    assert_eq!(found.info.version, "1.2.3");
    assert_eq!(*found.api.address(), address);
    assert_eq!(
        server.lines(),
        [format!("GET {WELL_KNOWN}"), format!("GET {SERVER_INFO}")]
    );
}

#[tokio::test]
async fn the_address_can_be_written_down_at_the_name() {
    let name = Arc::new(Mutex::new(String::new()));
    let named = Arc::clone(&name);
    let interfaces = TestServer::start(move |_| reply(200, info(&named.lock().expect("not poisoned")))).await;
    let base_url = format!("{}/chat/", interfaces.url());
    let site = with_well_known(reply(200, json!({ "m.homeserver": { "base_url": base_url } }))).await;
    *name.lock().unwrap() = site.address.to_string();

    let found = find(&site).await.unwrap();
    let address = ServerAddress {
        name: site.address.to_string(),
        url: format!("{}/chat", interfaces.url()),
    };
    assert_eq!(*found.api.address(), address);
    assert_eq!(site.lines(), [format!("GET {WELL_KNOWN}")]);
    // It stays the same server without looking it up again.
    let again = servers().open(&address, None);
    assert_eq!(again.server_info().await.unwrap(), found.info);
    assert_eq!(
        interfaces.lines(),
        [const { "GET /chat/_usir/client/v1/server_info" }; 2]
    );
}

#[tokio::test]
async fn an_address_that_is_none_does_not_count() {
    let written_down = |base_url: &str| json!({ "m.homeserver": { "base_url": base_url } }).to_string();
    let mut long = written_down("http://127.0.0.1:1");
    long.push_str(&" ".repeat(super::http::MAX_ANSWER_BYTES));
    for body in [
        String::new(),
        "<html></html>".to_owned(),
        "{}".to_owned(),
        json!({ "m.homeserver": "http://127.0.0.1:1" }).to_string(),
        written_down(""),
        written_down("127.0.0.1:1"),
        // The app has only `https`, which is `http` here.
        written_down("ftp://127.0.0.1:1"),
        written_down("http://user@127.0.0.1:1"),
        written_down("http://127.0.0.1:1/?query"),
        written_down("http://127.0.0.1:1/#fragment"),
        long,
    ] {
        let shown: String = body.chars().take(80).collect();
        let server = with_well_known(reply(200, body)).await;
        let found = find(&server).await.unwrap_or_else(|e| panic!("{shown}: {e}"));
        assert_eq!(found.api.address().url, server.url(), "{shown}");
    }
}

#[tokio::test]
async fn the_address_can_be_written_down_elsewhere() {
    // Three steps are enough for everybody; the last one says where it is.
    let server = TestServer::start(|request| match request.path() {
        WELL_KNOWN => redirect("/1"),
        "/1" => redirect(format!("http://{}/2", request.host)),
        "/2" => redirect("3"),
        "/3" => reply(
            200,
            json!({ "m.homeserver": { "base_url": format!("http://{}/chat", request.host) } }),
        ),
        "/chat/_usir/client/v1/server_info" => reply(200, info(&request.host)),
        _ => refusal(404, "M_UNRECOGNIZED"),
    })
    .await;
    let found = find(&server).await.unwrap();
    assert_eq!(found.api.address().url, format!("{}/chat", server.url()));

    // In a circle, without an end, and away from TLS.
    for (to, asked) in [(WELL_KNOWN, 4), ("ftp://127.0.0.1/", 1), ("http://", 1)] {
        let server = with_well_known(redirect(to)).await;
        let found = find(&server).await.unwrap();
        assert_eq!(found.api.address().url, server.url(), "{to}");
        assert_eq!(server.lines().len(), asked + 1, "{to}");
    }
}

#[tokio::test]
async fn not_every_server_is_one_of_ours() {
    for answer in [
        refusal(404, "M_UNRECOGNIZED"),
        refusal(403, "M_FORBIDDEN"),
        redirect("/login"),
        reply(200, "<html></html>"),
        reply(200, "{}"),
        reply(
            200,
            format!("{}{}", info(""), " ".repeat(super::http::MAX_ANSWER_BYTES)),
        ),
    ] {
        let status = answer.status;
        assert_eq!(
            failure(find(&with_info(answer).await).await),
            unsupported(),
            "HTTP {status}"
        );
    }
    let mismatch = (ErrorKind::Conflict, codes::SERVER_MISMATCH.to_owned());
    assert_eq!(
        failure(find(&with_info(reply(200, info("example.org"))).await).await),
        mismatch
    );

    // One that cannot answer now may still be one.
    let down = with_info(reply(502, "<html></html>")).await;
    assert_eq!(failure(find(&down).await), unwell());
    let busy = json!({ "errcode": "M_LIMIT_EXCEEDED", "error": "", "retry_after_ms": 1500 });
    let busy = find(&with_info(reply(429, busy)).await).await.err().unwrap();
    assert_eq!((busy.kind, busy.retry_after_ms), (ErrorKind::RateLimited, Some(1500)));
}

#[tokio::test]
async fn not_everything_is_the_name_of_a_server() {
    for name in [
        "",
        " ",
        "https://example.org",
        "example.org/",
        "@alice:example.org",
        "example .org",
        "例子.中国",
        "1.2.3.4.5",
    ] {
        let invalid = (
            ErrorKind::InvalidInput,
            usir_types::error::codes::INVALID_INPUT.to_owned(),
        );
        assert_eq!(failure(servers().find(name).await), invalid, "{name}");
    }
}

/// A name never leads to a server without TLS (ADR 0016). The other tests
/// here switch that off.
#[tokio::test]
async fn servers_are_looked_up_over_tls() {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("a free port");
    let name = listener.local_addr().expect("its address").to_string();
    let first_byte = tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.expect("somebody asks");
        stream.read_u8().await.expect("something is sent")
    });
    let servers = HttpServers::new(Arc::new(ManualClock::default())).expect("a client");
    assert_eq!(failure(servers.find(&name).await).0, ErrorKind::Network);
    // A handshake (RFC 8446, 5.1).
    assert_eq!(first_byte.await.expect("a byte"), 0x16);
}

/// To a phone whose date is far off, every server looks like this.
#[tokio::test]
async fn a_certificate_that_is_not_good_today_is_told_apart() {
    for year in [2020, 2100] {
        let name = usir_testkit::tls::with_certificate_of(year).await;
        let about_the_date = (ErrorKind::Network, CERTIFICATE_DATE.to_owned());
        let servers = HttpServers::new(Arc::new(ManualClock::default())).expect("a client");
        assert_eq!(failure(servers.find(&name).await), about_the_date, "{year}");
        let address = ServerAddress {
            url: format!("https://{name}"),
            name,
        };
        let server = servers.open(&address, None);
        assert_eq!(failure(server.server_info().await), about_the_date, "{year}");
    }
}

#[tokio::test]
async fn nothing_answers() {
    // Nobody listens on this port, and as long as it is taken none of the other
    // tests gets it.
    let taken = TcpSocket::new_v4().unwrap();
    taken.bind((Ipv4Addr::LOCALHOST, 0).into()).unwrap();
    let nobody = taken.local_addr().unwrap();
    let network = (ErrorKind::Network, usir_types::error::codes::NETWORK.to_owned());
    assert_eq!(failure(servers().find(&nobody.to_string()).await), network);
    let address = ServerAddress {
        name: "example.org".to_owned(),
        url: format!("http://{nobody}"),
    };
    let server = servers().open(&address, None);
    assert_eq!(failure(server.server_info().await), network);
    assert_eq!(server.server_time(), None);

    // One that hangs up in the middle of its answer.
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        receive(&mut stream).await;
        let begun = b"HTTP/1.1 200 OK\r\ncontent-length: 100\r\n\r\n{\"v\":";
        stream.write_all(begun).await.unwrap();
    });
    let server = servers().open(&ServerAddress { url, ..address }, None);
    assert_eq!(failure(server.server_info().await), network);
}

fn puzzle() -> Value {
    json!({
        "v": 1,
        "challenge_id": "id",
        "alg": "argon2id",
        "params": {
            "memory_kib": 1024, "iterations": 1, "parallelism": 1, "hash_bytes": 32,
            "salt": "AAECAwQFBgcICQoLDA0ODw", "difficulty": 8,
        },
        "expires_ts": DATE_MS + 600_000,
    })
}

/// The clock of the phone does not matter while the server says what time
/// it is.
#[tokio::test]
async fn times_are_those_of_the_server() {
    let server = TestServer::always(reply(200, puzzle())).await;
    let api = server.api(None);
    let challenge = api.challenge(LoginMethod::Email).await.unwrap();
    assert_eq!(challenge.valid_for, TEN_MINUTES);
    assert_eq!(challenge.salt, std::array::from_fn(|n| n as u8));
    assert_eq!(api.server_time(), Some(Timestamp::from_millis(DATE_MS)));

    // It goes on by itself, whatever the user does to the clock of the phone,
    // and a later answer sets it.
    let passes = ManualClock::new(Timestamp::from_millis(DATE_MS));
    let clock = PhoneClock::new(Arc::new(passes.clone()));
    let servers = HttpServers::new(Arc::new(clock.clone())).expect("a client");
    let api = servers.open(&server.address(), None);
    assert_eq!(api.server_time(), None);
    for minutes_ahead in [0, 3 * 24 * 60, -60] {
        api.challenge(LoginMethod::Email).await.unwrap();
        passes.advance(TEN_MINUTES);
        clock.set_ahead(minutes_ahead);
        let now = Timestamp::from_millis(DATE_MS).saturating_add(TEN_MINUTES);
        assert_eq!(api.server_time(), Some(now), "{minutes_ahead}");
        // The account that has just logged in knows it as well.
        assert_eq!(servers.open(&server.address(), Some("syt")).server_time(), Some(now));
    }
    let other = ServerAddress {
        url: "http://127.0.0.1:9".to_owned(),
        ..server.address()
    };
    assert_eq!(servers.open(&other, None).server_time(), None);

    for date in [None, Some("yesterday")] {
        let server = TestServer::always(Reply {
            date,
            ..reply(200, puzzle())
        })
        .await;
        let api = server.api(None);
        let challenge = api.challenge(LoginMethod::Email).await.unwrap();
        assert_eq!(challenge.valid_for, TEN_MINUTES + BEHIND);
        assert_eq!(api.server_time(), None);
    }

    // An end that has passed.
    let mut passed = puzzle();
    passed["expires_ts"] = json!(DATE_MS - 1);
    let server = TestServer::always(reply(200, passed)).await;
    let challenge = server.api(None).challenge(LoginMethod::Email).await.unwrap();
    assert_eq!(challenge.valid_for, Duration::ZERO);
}

#[tokio::test]
async fn a_phone_does_not_take_on_every_puzzle() {
    for (field, value, expected) in [
        ("/alg", json!("scrypt"), unsupported()),
        ("/params/parallelism", json!(2), unsupported()),
        ("/params/hash_bytes", json!(16), unsupported()),
        ("/params/memory_kib", json!(256 * 1024 + 1), unsupported()),
        ("/params/iterations", json!(17), unsupported()),
        ("/params/difficulty", json!(25), unsupported()),
        ("/params/salt", json!("AAEC"), unwell()),
        ("/params/salt", json!("AAECAwQFBgcICQoLDA0ODw=="), unwell()),
        ("/params/memory_kib", json!(-1), unwell()),
        ("/expires_ts", json!("later"), unwell()),
    ] {
        let mut changed = puzzle();
        *changed.pointer_mut(field).unwrap() = value;
        let server = TestServer::always(reply(200, &changed)).await;
        let result = server.api(None).challenge(LoginMethod::Email).await;
        assert_eq!(failure(result), expected, "{changed}");
    }
}

fn login() -> Value {
    json!({
        "v": 1,
        "login_token": "s3cret",
        "user_id": "@ualice:example.org",
        "device_id": "ABCDEFGHIJKLM234",
        "new_account": true,
        "takeover_required": false,
        "expires_in_ms": 120_000,
        "of_a_newer_server": true,
    })
}

fn code_session() -> CodeSession {
    CodeSession {
        method: LoginMethod::Email,
        id: "session".to_owned(),
    }
}

/// A server answers for its own accounts only, and a device ID is the name
/// of a directory.
#[tokio::test]
async fn a_login_is_one_of_this_server() {
    let server = TestServer::always(reply(200, login())).await;
    let result = server.api(None).verify_code(&code_session(), "123456", None).await;
    let expected = LoginResult {
        login_token: "s3cret".to_owned(),
        user_id: UserId::new("@ualice:example.org"),
        device_id: DeviceId::new("ABCDEFGHIJKLM234"),
        new_account: true,
        takeover_required: false,
        valid_for: Duration::from_secs(120),
    };
    assert_eq!(result.unwrap(), expected);

    for (field, value) in [
        ("user_id", json!("@ualice:other.example.org")),
        ("user_id", json!("@ualice")),
        ("user_id", json!("@:example.org")),
        ("user_id", json!("ualice:example.org")),
        ("device_id", json!("../../../../../..")),
        ("device_id", json!("abcdefghijklm234")),
        ("device_id", json!("ABCDEFGHIJKLM2345")),
        ("device_id", json!("")),
        ("login_token", json!(null)),
        ("new_account", json!("no")),
    ] {
        let mut changed = login();
        changed[field] = value;
        let server = TestServer::always(reply(200, &changed)).await;
        let result = server.api(None).verify_code(&code_session(), "123456", None).await;
        assert_eq!(failure(result), unwell(), "{changed}");
    }
}

#[tokio::test]
async fn refusals_keep_their_code() {
    let wrong = json!({ "errcode": "USIR_AUTH_CODE_INVALID", "error": "words of the server", "attempts_left": 3 });
    let server = TestServer::always(reply(400, wrong)).await;
    let refused = server.api(None).verify_code(&code_session(), "123456", None).await;
    assert_eq!(refused.clone().unwrap_err().params.unwrap().attempts_left, Some(3));
    let invalid = (ErrorKind::InvalidInput, "USIR_AUTH_CODE_INVALID".to_owned());
    assert_eq!(failure(refused), invalid);

    for status in [302, 204, 502] {
        let server = TestServer::always(reply(status, "words of the server")).await;
        let refused = server.api(None).verify_code(&code_session(), "123456", None).await;
        assert_eq!(failure(refused), unwell(), "HTTP {status}");
    }
}

#[tokio::test]
async fn only_what_needs_a_login_gets_the_token() {
    let server = TestServer::always(reply(200, json!({ "v": 1, "state": "none" }))).await;
    let credential = ReauthCredential::new("credential".to_owned());
    let api = server.api(Some("s3cret"));
    assert_eq!(api.takeover().await.unwrap(), None);
    // The server has just ended the takeover that it says goes on.
    assert_eq!(failure(api.keep_takeover().await), unwell());
    api.set_login_guard("passphrase", Some(&credential)).await.unwrap();
    api.remove_login_guard(&credential).await.unwrap();
    api.deactivate(&credential).await.unwrap();
    let bearer = Some("Bearer s3cret".to_owned());
    let received: Vec<_> = server
        .received()
        .into_iter()
        .map(|request| {
            let path = request.line.replace("/_usir/client/v1/", "");
            (path, request.authorization, request.body)
        })
        .collect();
    let with_credential = json!({ "v": 1, "credential": "credential" });
    assert_eq!(
        received,
        [
            ("GET auth/takeover/status".to_owned(), bearer.clone(), Value::Null),
            (
                "POST auth/takeover/progress".to_owned(),
                bearer.clone(),
                json!({ "v": 1 })
            ),
            (
                "PUT auth/login_guard".to_owned(),
                bearer.clone(),
                json!({ "v": 1, "passphrase": "passphrase", "credential": "credential" })
            ),
            ("DELETE auth/login_guard".to_owned(), bearer, with_credential.clone()),
            ("POST auth/deactivate".to_owned(), None, with_credential),
        ]
    );

    // Without one nothing is sent.
    let server = TestServer::always(reply(200, "{}")).await;
    let api = server.api(None);
    let no_session = UsirError::no_session();
    assert_eq!(api.takeover().await, Err(no_session.clone()));
    assert_eq!(api.rotate_key(&json!({})).await, Err(no_session.clone()));
    assert_eq!(api.relay_credentials().await, Err(no_session));
    assert!(server.received().is_empty());
}

#[tokio::test]
async fn a_second_verification_says_what_it_is_for() {
    let reauth_id = "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8";
    let started = json!({ "v": 1, "reauth_id": reauth_id, "method": "key", "expires_ts": DATE_MS + 600_000 });
    let server = TestServer::always(reply(200, started)).await;
    let api = server.api(Some("s3cret"));
    let user_id = UserId::new("@kalice:example.org");
    let session = "session".to_owned();
    let uia = ReauthScope::MatrixUia { session };
    let started = api.start_signed_reauth(&uia, &user_id, ReauthSigner::Key).await;
    let started = started.unwrap();
    assert_eq!(started.reauth_id, std::array::from_fn(|n| n as u8));
    assert_eq!(started.valid_for, TEN_MINUTES);
    let google = ReauthSigner::Service(LoginService::Google);
    api.start_signed_reauth(&ReauthScope::Deactivate, &user_id, google)
        .await
        .unwrap();
    let bodies: Vec<_> = server.received().into_iter().map(|request| request.body).collect();
    assert_eq!(
        bodies,
        [
            json!({
                "v": 1, "purpose": "matrix_uia", "uia_session": "session", "method": "key",
                "user_id": "@kalice:example.org",
            }),
            json!({ "v": 1, "purpose": "deactivate", "method": "google", "user_id": "@kalice:example.org" }),
        ]
    );
}

/// What a newer server says more, and what an operator got wrong, does not
/// lock anybody out.
#[tokio::test]
async fn what_a_server_says_about_itself() {
    let mut about = info("example.org");
    about["module_version"] = json!("9".repeat(100));
    about["registration"] = json!({
        "methods": ["key", "wallet", "email"], "login_methods": ["phone", "wallet"], "invite_code_required": true,
        "challenge": {},
    });
    about["retention"] = json!({ "community_days_default": 90, "community_days_min": -1, "dm_days": "ten" });
    about["limits"] = json!({
        "members": 5000, "channels": 1.5, "max_file_bytes": 10_737_418_240_u64, "of_a_newer_server": 1,
    });
    about["relay"] = json!({ "available": true, "max_file_bytes": 209_715_200 });
    let id = |n: usize| format!("{n:022}");
    let mut announcements = vec![
        json!({ "id": id(1), "ts": i64::MAX, "title": "Title", "body": "Text", "lang": "zh" }),
        json!({ "id": id(2), "ts": 19 }),
        json!({ "id": "no id of ours", "ts": 18, "body": "Text" }),
        json!({
            "id": id(3), "ts": 17, "title": "T\u{7}it\u{202e}le\n".repeat(100), "lang": "z\u{301}",
            "body": format!("One\r\n\tTwo\u{1b}[1m\u{2067}\u{2069}{}", "\u{7532}".repeat(10_000)),
        }),
        json!({ "id": id(4), "ts": 16, "title": "\n", "body": "Text" }),
    ];
    announcements.extend((5..30).map(|n| json!({ "id": id(n), "ts": 1, "body": "Text" })));
    about["announcements"] = json!(announcements);
    let server = TestServer::always(reply(200, about)).await;
    let info = server.api(None).server_info().await.unwrap();
    assert_eq!(info.version.len(), 64);
    assert_eq!(info.sign_up_methods, [LoginMethod::Email, LoginMethod::Key]);
    assert_eq!(
        info.login_methods,
        [LoginMethod::Email, LoginMethod::Phone, LoginMethod::Key]
    );
    assert!(info.invite_code_required && info.relay_available && !info.directory);
    assert_eq!(info.relay_max_file_bytes, Some(209_715_200));
    let retention = info.retention;
    assert_eq!(
        (
            retention.community_days_default,
            retention.community_days_min,
            retention.dm_days
        ),
        (Some(90), None, None)
    );
    assert_eq!((info.limits.members, info.limits.channels), (Some(5000), None));
    assert_eq!(info.limits.file_bytes, Some(10 << 30));
    let ids: Vec<_> = info.announcements.iter().map(|a| a.id.clone()).collect();
    assert_eq!(ids, [1, 3, 4, 5, 6, 7, 8, 9, 10, 11].map(id));
    let [plain, long, untitled, ..] = &info.announcements[..] else {
        panic!("{ids:?}");
    };
    assert_eq!((plain.title.as_deref(), plain.body.as_str()), (Some("Title"), "Text"));
    assert_eq!(plain.language.as_deref(), Some("zh"));
    assert_eq!(
        (plain.updated, long.updated),
        (Timestamp::LAST_DATE, Timestamp::from_millis(17))
    );
    assert_eq!(long.title.as_ref().unwrap(), &"Title".repeat(40));
    assert!(long.body.starts_with("One\n\tTwo[1m\u{7532}"), "{}", long.body);
    assert_eq!((long.body.chars().count(), &long.language), (10_000, &None));
    assert_eq!(untitled.title, None);

    // It has moved, and somebody else is there now.
    let server = TestServer::always(reply(200, self::info("other.example.org"))).await;
    let mismatch = (ErrorKind::Conflict, codes::SERVER_MISMATCH.to_owned());
    assert_eq!(failure(server.api(None).server_info().await), mismatch);
}

/// It is shown to people who look for help, so nothing in it can look like
/// something that it is not.
#[tokio::test]
async fn how_a_server_says_to_reach_its_operator() {
    async fn said(contact: Option<Value>) -> OperatorContact {
        let mut about = info("example.org");
        if let Some(contact) = contact {
            about["contact"] = contact;
        }
        let server = TestServer::always(reply(200, about)).await;
        server.api(None).server_info().await.unwrap().contact
    }
    // An older server has no such field, and an operator who has written
    // nothing an empty one.
    let nothing = [
        None,
        Some(json!({})),
        Some(json!(null)),
        Some(json!("help@example.org")),
        Some(json!({ "email": 1, "page": ["https://example.org/"] })),
    ];
    for contact in nothing {
        assert_eq!(said(contact).await, OperatorContact::default());
    }

    let label = "a".repeat(63);
    let emails = [
        "help@example.org".to_owned(),
        "a.b+c_d~e!#$%&'*/=?^`{|}-@xn--fiqs8s.example.org".to_owned(),
        format!("{}@{label}.example.org", "n".repeat(64)),
    ];
    let pages = [
        "https://example.org".to_owned(),
        "https://example.org:8443/help?a=1#appeal".to_owned(),
        "https://example.org?a@b".to_owned(),
        format!("https://{label}.example.org/{}", "p".repeat(500 - 85)),
    ];
    for email in emails {
        assert_eq!(said(Some(json!({ "email": email }))).await.email, Some(email));
    }
    for page in pages {
        assert_eq!(said(Some(json!({ "page": page }))).await.page, Some(page));
    }

    // One that does not fit does not take the other along.
    let no_emails = [
        String::new(),
        "help".to_owned(),
        "@example.org".to_owned(),
        "help@localhost".to_owned(),
        "help@example..org".to_owned(),
        "help@-example.org".to_owned(),
        "help@example.org\n".to_owned(),
        "help@example.org, me@example.org".to_owned(),
        "Help <help@example.org>".to_owned(),
        "\u{202e}help@example.org".to_owned(),
        "\u{5e2e}@example.org".to_owned(),
        "help@ex\u{e4}mple.org".to_owned(),
        format!("{}@example.org", "n".repeat(65)),
        format!("help@{}example.org", format!("{label}.").repeat(4)),
    ];
    let page = "https://example.org/help";
    for email in no_emails {
        let contact = said(Some(json!({ "email": email, "page": page }))).await;
        assert_eq!(
            (contact.email, contact.page.as_deref()),
            (None, Some(page)),
            "{email:?}"
        );
    }
    let no_pages = [
        String::new(),
        "example.org".to_owned(),
        "http://example.org/".to_owned(),
        "HTTPS://example.org/".to_owned(),
        "javascript:alert(1)".to_owned(),
        "https://".to_owned(),
        "https:///help".to_owned(),
        "https://localhost/".to_owned(),
        "https://[2001:db8::1]/".to_owned(),
        "https://example.org:/".to_owned(),
        "https://example.org:443:1/".to_owned(),
        "https://example.org:123456/".to_owned(),
        "https://usir.example@evil.example.org/".to_owned(),
        "https://usir.example:443@evil.example.org/".to_owned(),
        "https://example.org/ help".to_owned(),
        "https://example.org/\u{202e}pleh".to_owned(),
        "https://ex\u{e4}mple.org/".to_owned(),
        "https://example.org\\@evil.example.org/".to_owned(),
        format!("https://example.org/{}", "p".repeat(481)),
    ];
    for page in no_pages {
        let contact = said(Some(json!({ "email": "help@example.org", "page": page }))).await;
        assert_eq!(
            (contact.email.as_deref(), contact.page),
            (Some("help@example.org"), None),
            "{page:?}"
        );
    }
}

#[tokio::test]
async fn a_relay_has_an_address() {
    let mut relay = json!({
        "v": 1, "username": "1797465600:label", "password": "s3cret", "ttl_ms": 3_600_000,
        "uris": ["turn:turn.example.org:3478?transport=udp", "http://127.0.0.1/", "turns:turn.example.org:443"],
        "max_file_bytes": 209_715_200,
    });
    let server = TestServer::always(reply(200, &relay)).await;
    let credentials = server.api(Some("s3cret")).relay_credentials().await.unwrap();
    assert_eq!(credentials.valid_for, Duration::from_secs(3600));
    assert_eq!(
        credentials.uris,
        ["turn:turn.example.org:3478?transport=udp", "turns:turn.example.org:443"]
    );
    relay["uris"] = json!(["http://127.0.0.1/"]);
    let server = TestServer::always(reply(200, relay)).await;
    assert_eq!(failure(server.api(Some("s3cret")).relay_credentials().await), unwell());
}
