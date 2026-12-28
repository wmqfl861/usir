// SPDX-License-Identifier: AGPL-3.0-only

//! What Swift and Kotlin call: [`notice`] with what the app keeps on this
//! phone, the real clock and a runtime of its own. On Android also what comes
//! before it: the registration of the phone's address, the reading of a push,
//! or the app's own connection.

use std::path::Path;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use futures::FutureExt;
#[cfg(any(test, all(target_os = "android", debug_assertions)))]
use serde_json::json;
use tokio::runtime::Builder;
use usir_core::account::{KeptLogin, kept_login};
use usir_core::online::Announced;
use usir_core::{PhoneFile, SystemClock, install_tls_provider};
use usir_matrix::{MatrixConfig, MatrixReader};
use usir_store::SqlArchive;
use usir_types::matrix::EventReader;
use usir_types::{Result, SecretStore, UsirError};
#[cfg(any(target_os = "android", test))]
use {
    crate::connection::{Phone, Told, stay_connected},
    crate::push::{Gateway, PushTarget, keep, pusher},
    crate::webpush::PushKeys,
    tokio::sync::watch,
    usir_core::OsRng,
    usir_matrix::{MatrixPushers, MatrixWatch},
    usir_types::ErrorKind,
    usir_types::clock::timeout,
};

use crate::{AppData, Kept, Notice, Outcome, Text, notice};

/// The most that reading a message may put on the stack. It takes only as much
/// memory as it needs of this.
const STACK_BYTES: usize = 8 * 1024 * 1024;

// A build that aborts would end the process before [`on_own_thread`] can
// catch the panic.
#[cfg(not(panic = "unwind"))]
compile_error!("usir-notify needs panic = \"unwind\"");

/// The [`Notice`] for `event` of `room` as JSON. Blocks the calling thread
/// for `limit_ms` at most.
pub(crate) fn notice_json(
    data_dir: &str,
    secrets: &Arc<dyn SecretStore>,
    room: &str,
    event: &str,
    limit_ms: u32,
) -> String {
    let (room, event) = (room.into(), event.into());
    let limit = Duration::from_millis(limit_ms.into());
    let app = app_data(Path::new(data_dir), secrets);
    let notice = run(async || Ok(notice(app, &SystemClock, &room, &event, limit).await));
    let notice = notice.unwrap_or_else(|error| Notice::new(Outcome::from(&error), Text::default()));
    serde_json::to_string(&notice).unwrap_or_default()
}

/// What the app keeps in `data_dir`; `None` when nobody is logged in.
async fn app_data(data_dir: &Path, secrets: &Arc<dyn SecretStore>) -> Result<Option<AppData>> {
    if !data_dir.is_dir() {
        return Err(UsirError::internal("this process does not see the app's data"));
    }
    let Some(login) = kept_login(data_dir, secrets).await? else {
        return Ok(None);
    };
    let KeptLogin {
        account,
        session,
        store_dir,
        store_key,
        archive,
    } = login;
    let settings = PhoneFile::open(data_dir).await?.follow();
    let language = settings.borrow().language;
    let kept = SqlArchive::open_to_read(&archive, &**secrets).await?.map(|kept| Kept {
        announced: Announced::beside(&archive.dir),
        archive: Box::new(kept),
        key: store_key.clone(),
    });
    let reader = async move {
        let config = MatrixConfig::new(account.server.url, store_dir);
        let reader = MatrixReader::open(&config, &store_key, &session).await?;
        Ok(Box::new(reader) as Box<dyn EventReader>)
    };
    Ok(Some(AppData {
        me: account.user_id,
        language,
        archive: kept,
        reader: reader.boxed(),
    }))
}

/// Which message `push` is about, the body of a web push: a
/// [`Signal`](crate::webpush::Signal) as JSON. `None` when nobody on this phone
/// waits for it, or when it names no message.
#[cfg(any(target_os = "android", test))]
pub(crate) fn signal_json(secrets: &dyn SecretStore, push: &[u8]) -> Option<String> {
    let signal = run(async || match PushKeys::find(secrets).await? {
        Some(keys) => keys.read(push).map(Some),
        None => Ok(None),
    });
    serde_json::to_string(&signal.ok()??).ok()
}

/// The phone's push service gives out `address` for it now: sees to it that the
/// server of the account knows ([`keep`]), while the app does not run. Blocks
/// the calling thread for `limit_ms` at most, which gets to know how it ended:
///
/// - `done`: the server knows.
/// - `signed_out`: nobody is logged in, or not any more.
/// - `not_wanted`: the app itself has not registered this login yet. That is
///   for the app alone to begin: while an account is being taken over the other
///   phone still gets its messages.
/// - `refused`: the push gateway does not send to that address. The app tells
///   the user once it is opened.
/// - `failed`: worth another try later.
#[cfg(any(target_os = "android", test))]
pub(crate) fn register(data_dir: &str, secrets: &Arc<dyn SecretStore>, address: &str, limit_ms: u32) -> &'static str {
    let gateway = Gateway::default();
    let target = PushTarget::WebPush {
        endpoint: address.to_owned(),
    };
    if gateway.way(&target).is_err() {
        return "refused";
    }
    let tell = async || {
        let Some(login) = kept_login(Path::new(data_dir), secrets).await? else {
            return Ok("signed_out");
        };
        let device = &login.session.device_id;
        if !PushKeys::are_of(&**secrets, device).await? {
            return Ok("not_wanted");
        }
        let wanted = pusher(&gateway, device, &target, &**secrets).await?;
        let server = MatrixPushers::new(&login.account.server.url, &login.session)?;
        keep(&server, device, Some(&wanted)).await?;
        Ok("done")
    };
    let limit = Duration::from_millis(limit_ms.into());
    let ended = run(async || timeout(&SystemClock, limit, tell()).await?);
    ended.unwrap_or_else(|e| match e.kind {
        ErrorKind::Unauthorized => "signed_out",
        _ => "failed",
    })
}

/// Keeps the phone connected for whoever is logged in ([`stay_connected`]).
/// Blocks the calling thread, which gets to know how it ended:
///
/// - `stopped`: the sender of `told` is gone.
/// - `signed_out`: nobody is logged in, or not any more.
/// - `failed`: the phone could not do its part, as it may happen right after
///   it was started. Worth another try.
#[cfg(any(target_os = "android", test))]
pub(crate) fn stay(
    data_dir: &str,
    secrets: &Arc<dyn SecretStore>,
    mark: Option<&str>,
    phone: &(dyn Phone + Sync),
    told: watch::Receiver<Told>,
) -> &'static str {
    let ended = run(async || {
        let Some(login) = kept_login(Path::new(data_dir), secrets).await? else {
            return Ok("signed_out");
        };
        let mut server = MatrixWatch::new(&login.account.server.url, &login.session);
        let device = &login.session.device_id;
        stay_connected(&mut server, phone, told, device, mark, &SystemClock, &OsRng).await?;
        Ok("stopped")
    });
    ended.unwrap_or_else(|e| match e.kind {
        ErrorKind::Unauthorized => "signed_out",
        _ => "failed",
    })
}

/// A push about `event` of `room` for this phone, for the tests on an
/// emulator, which has no push service. Without an account it makes keys as if
/// there were one.
#[cfg(any(test, all(target_os = "android", debug_assertions)))]
pub(crate) fn seal(secrets: &dyn SecretStore, room: &str, event: &str) -> Result<Vec<u8>> {
    let signal = json!({ "room_id": room, "event_id": event }).to_string();
    run(async || {
        let keys = match PushKeys::find(secrets).await? {
            Some(keys) => keys,
            None => PushKeys::find_or_make(secrets, &"NOBODY".into()).await?,
        };
        Ok(keys.seal(signal.as_bytes()))
    })
}

/// Runs `work` on a thread with [`STACK_BYTES`]. The one that calls from Swift
/// has 512 KB, but reading a message whose key has not arrived yet took
/// 825 KB in a debug build.
fn on_own_thread<T: Send>(work: impl FnOnce() -> Result<T> + Send) -> Result<T> {
    thread::scope(|scope| {
        thread::Builder::new()
            .name("usir-notice".into())
            .stack_size(STACK_BYTES)
            .spawn_scoped(scope, work)
            .map_err(|e| UsirError::internal(format!("start a thread: {e}")))?
            .join()
            // A panic would end the process, on Android the app with it.
            .unwrap_or_else(|_| Err(UsirError::internal("panicked")))
    })
}

/// Runs `work` to its end, on a thread of its own.
pub(crate) fn run<T: Send>(work: impl AsyncFnOnce() -> Result<T> + Send) -> Result<T> {
    on_own_thread(|| {
        usir_platform::check_ready()?;
        install_tls_provider();
        // Ends with this function, and waits for the threads that close the
        // app's database: iOS ends a process that it suspends while it has a
        // file of the app group locked.
        Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| UsirError::internal(format!("start a runtime: {e}")))?
            .block_on(work())
    })
}

#[cfg(test)]
mod tests {
    use std::hint::black_box;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::sync::Mutex;

    use serde_json::Value;
    use usir_testkit::platform::MemorySecretStore;
    use usir_types::Clock;
    use usir_types::push::Arrived;

    use super::*;
    use crate::stand_in::{CHANNEL, CHAT, DEVICE, PEER, log_in, make_push_keys};

    #[test]
    fn the_callers_stack_does_not_matter() {
        /// Uses at least a kilobyte for each step.
        fn deep(steps: u32) -> u32 {
            let taken = black_box([1_u8; 1024]);
            match steps {
                0 => 0,
                _ => deep(steps - 1) + u32::from(taken[0]),
            }
        }
        let caller = thread::Builder::new()
            .stack_size(128 * 1024)
            .spawn(|| on_own_thread(|| Ok(deep(1024))));
        assert_eq!(caller.unwrap().join().unwrap().unwrap(), 1024);
    }

    #[test]
    fn a_panic_is_an_error() {
        let outcome = on_own_thread(|| -> Result<()> { panic!("on purpose") });
        assert_eq!(Outcome::from(&outcome.unwrap_err()), Outcome::Failed);
    }

    #[test]
    fn a_push_says_which_message_came() {
        let secrets = MemorySecretStore::new();
        let push_for = |secrets: &MemorySecretStore| seal(secrets, "!room:a.usir.test", "$event").unwrap();
        // No account, so no keys.
        let strangers = push_for(&MemorySecretStore::new());
        assert_eq!(signal_json(&secrets, &strangers), None);

        let push = push_for(&secrets);
        assert_eq!(
            signal_json(&secrets, &push).unwrap(),
            r#"{"room_id":"!room:a.usir.test","event_id":"$event"}"#
        );
        assert_eq!(signal_json(&secrets, &strangers), None);
        assert_eq!(signal_json(&secrets, b"anything"), None);
    }

    /// Whoever only waits: `stay_connected` has its tests in
    /// `tests/connection.rs`.
    struct Quiet;

    impl Phone for Quiet {
        fn stay_awake(&self) {}
        fn may_sleep(&self, _alarm: Option<Duration>) {}
        fn notify(&self, _arrived: &Arrived) {}
        fn remember(&self, _mark: &str) {}
    }

    #[test]
    fn a_connection_says_how_it_ended() {
        let secrets: Arc<dyn SecretStore> = Arc::new(MemorySecretStore::new());
        let dir = tempfile::tempdir().unwrap();
        let data_dir = dir.path().to_str().unwrap();
        let (phone, told) = watch::channel(Told {
            is_online: true,
            ..Told::default()
        });
        let stay = || super::stay(data_dir, &secrets, None, &Quiet, told.clone());
        assert_eq!(stay(), "signed_out");

        // A server that has ended the login of the first who asks, and has
        // nothing to say to the second.
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", server.local_addr().unwrap());
        log_in(data_dir, &secrets, &url, "token", false).unwrap();
        thread::spawn(move || {
            let body = r#"{"errcode":"M_UNKNOWN_TOKEN","error":""}"#;
            let (mut first, _) = server.accept().unwrap();
            let _ = first.read(&mut [0; 4096]).unwrap();
            write!(
                first,
                "HTTP/1.1 401 Unauthorized\r\ncontent-length: {}\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
            let (mut second, _) = server.accept().unwrap();
            let _ = second.read(&mut [0; 4096]).unwrap();
            drop(phone);
        });
        assert_eq!(stay(), "signed_out");
        assert_eq!(stay(), "stopped");

        std::fs::write(dir.path().join("account.json"), "damaged").unwrap();
        assert_eq!(stay(), "failed");
    }

    /// A request to a homeserver of [`serve`].
    struct Asked {
        /// The method and the path.
        what: String,
        /// The login it comes from.
        token: String,
        body: Value,
    }

    /// A homeserver on this machine that answers each request with the status
    /// and the body that `answer` has for it. Returns its address.
    fn serve(answer: impl Fn(Asked) -> (u16, Value) + Send + 'static) -> String {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", server.local_addr().unwrap());
        thread::spawn(move || {
            for connection in server.incoming() {
                let mut connection = BufReader::new(connection.unwrap());
                let mut line = String::new();
                connection.read_line(&mut line).unwrap();
                let what = line.trim_end().trim_end_matches(" HTTP/1.1").to_owned();
                let (mut token, mut length) = (String::new(), 0);
                loop {
                    line.clear();
                    connection.read_line(&mut line).unwrap();
                    let Some((name, value)) = line.trim_end().split_once(": ") else {
                        break;
                    };
                    match name.to_ascii_lowercase().as_str() {
                        "authorization" => token = value.trim_start_matches("Bearer ").to_owned(),
                        "content-length" => length = value.parse().unwrap(),
                        _ => {}
                    }
                }
                let mut body = vec![0; length];
                connection.read_exact(&mut body).unwrap();
                let body = serde_json::from_slice(&body).unwrap_or_default();
                let (status, body) = answer(Asked { what, token, body });
                let body = body.to_string();
                let length = body.len();
                let headers = format!("HTTP/1.1 {status} \r\nconnection: close\r\ncontent-length: {length}");
                write!(connection.get_mut(), "{headers}\r\n\r\n{body}").unwrap();
            }
        });
        url
    }

    #[test]
    fn a_new_address_reaches_the_server_while_the_app_is_closed() {
        const FIRST: &str = "https://fcm.googleapis.com/wp/first";
        const SECOND: &str = "https://fcm.googleapis.com/wp/second";
        let dir = tempfile::tempdir().unwrap();
        let data_dir = dir.path().to_str().unwrap();
        let secrets: Arc<dyn SecretStore> = Arc::new(MemorySecretStore::new());
        let register = |address: &str| register(data_dir, &secrets, address, 10_000);

        // One that knows the login "token", with what is registered there.
        let registered = Arc::new(Mutex::new(Vec::<Value>::new()));
        let asked = Arc::new(Mutex::new(Vec::new()));
        let (kept, seen) = (Arc::clone(&registered), Arc::clone(&asked));
        let url = serve(move |Asked { what, token, body }| {
            seen.lock().unwrap().push(what.clone());
            if token != "token" {
                return (401, json!({ "errcode": "M_UNKNOWN_TOKEN", "error": "" }));
            }
            let mut kept = kept.lock().unwrap();
            if what == "GET /_matrix/client/v3/pushers" {
                return (200, json!({ "pushers": *kept }));
            }
            assert_eq!(what, "POST /_matrix/client/v3/pushers/set");
            kept.retain(|old| (&old["app_id"], &old["pushkey"]) != (&body["app_id"], &body["pushkey"]));
            if !body["kind"].is_null() {
                kept.push(body);
            }
            (200, json!({}))
        });
        let addresses = || -> Vec<Value> {
            let registered = registered.lock().unwrap();
            registered.iter().map(|one| one["data"]["endpoint"].clone()).collect()
        };
        let requests = || std::mem::take(&mut *asked.lock().unwrap()).len();

        // Nobody is logged in, and then the app has not registered them yet:
        // what it left of an earlier login does not count.
        assert_eq!(register(FIRST), "signed_out");
        log_in(data_dir, &secrets, &url, "token", false).unwrap();
        assert_eq!(register(FIRST), "not_wanted");
        make_push_keys(&*secrets, "EARLIER").unwrap();
        assert_eq!(register(FIRST), "not_wanted");
        assert_eq!(requests(), 0);

        make_push_keys(&*secrets, DEVICE).unwrap();
        assert_eq!(register(FIRST), "done");
        assert_eq!(addresses(), [FIRST]);
        assert_eq!(registered.lock().unwrap()[0]["profile_tag"], DEVICE);
        assert_eq!(register(SECOND), "done");
        assert_eq!(addresses(), [SECOND]);
        assert_eq!(requests(), 4);
        // The server knows already.
        assert_eq!(register(SECOND), "done");
        assert_eq!(requests(), 1);

        // It has dropped the registration by mistake.
        registered.lock().unwrap().clear();
        assert_eq!(register(SECOND), "done");
        assert_eq!(addresses(), [SECOND]);
        requests();

        for elsewhere in ["https://push.usir.test/somebody", "nowhere", ""] {
            assert_eq!(register(elsewhere), "refused");
        }
        assert_eq!(requests(), 0);

        // The login is over.
        log_in(data_dir, &secrets, &url, "ended", false).unwrap();
        assert_eq!(register(FIRST), "signed_out");
        assert_eq!(addresses(), [SECOND]);
    }

    #[test]
    fn a_server_that_does_not_answer_is_asked_later() {
        let dir = tempfile::tempdir().unwrap();
        let data_dir = dir.path().to_str().unwrap();
        let secrets: Arc<dyn SecretStore> = Arc::new(MemorySecretStore::new());
        make_push_keys(&*secrets, DEVICE).unwrap();
        let register = |limit_ms| register(data_dir, &secrets, "https://fcm.googleapis.com/wp/phone", limit_ms);

        let silent = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", silent.local_addr().unwrap());
        log_in(data_dir, &secrets, &url, "token", false).unwrap();
        let start = SystemClock.now();
        assert_eq!(register(500), "failed");
        let took = SystemClock.now().saturating_duration_since(start);
        assert!(took < Duration::from_secs(10), "waited longer than it may");

        // Nobody is there.
        drop(silent);
        assert_eq!(register(10_000), "failed");
        let broken = serve(|_| (500, Value::Null));
        log_in(data_dir, &secrets, &broken, "token", false).unwrap();
        assert_eq!(register(10_000), "failed");
    }

    /// A homeserver with one message in each room that [`log_in`] leaves on
    /// the phone: a text of somebody whom the phone does not know, and a nudge.
    fn homeserver() -> String {
        const CAROL: &str = "@carol:a.usir.test";
        fn answer(path: &str) -> Value {
            let event = |event_type: &str, sender: &str, content: Value| {
                json!({
                    "event_id": "$event",
                    "type": event_type,
                    "sender": sender,
                    "origin_server_ts": 10,
                    "content": content,
                })
            };
            let rooms = "/_matrix/client/v3/rooms";
            if path == format!("{rooms}/{CHANNEL}/event/$event") {
                event("m.room.message", CAROL, json!({ "msgtype": "m.text", "body": "hello" }))
            } else if path == format!("{rooms}/{CHANNEL}/state/m.room.member/{CAROL}") {
                json!({ "membership": "join", "displayname": "Carol" })
            } else if path == format!("{rooms}/{CHAT}/event/$event") {
                event("org.usir.dm.nudge", PEER, json!({}))
            } else {
                Value::Null
            }
        }
        serve(|asked| {
            let body = answer(asked.what.trim_start_matches("GET "));
            (if body.is_null() { 404 } else { 200 }, body)
        })
    }

    #[test]
    fn a_notice_says_as_much_as_the_user_wants() {
        let dir = tempfile::tempdir().unwrap();
        let data_dir = dir.path().to_str().unwrap();
        let secrets: Arc<dyn SecretStore> = Arc::new(MemorySecretStore::new());
        let url = homeserver();
        let notice = |room: &str| -> Value {
            let notice = notice_json(data_dir, &secrets, room, "$event", 10_000);
            serde_json::from_str(&notice).unwrap()
        };

        log_in(data_dir, &secrets, &url, "token", false).unwrap();
        let little = json!({
            "outcome": "read",
            "is_news": true,
            "badge": 1,
            "number": 1,
            "title": "Garden",
            "community": "Birds",
            "mentions_me": false,
            "kind": "message",
        });
        assert_eq!(notice(CHANNEL), little);

        log_in(data_dir, &secrets, &url, "token", true).unwrap();
        std::fs::write(dir.path().join("phone.json"), r#"{ "language": "zh-Hans" }"#).unwrap();
        let much = json!({
            "outcome": "read",
            "is_news": true,
            "badge": 1,
            "number": 1,
            "language": "zh-Hans",
            "title": "Garden",
            "community": "Birds",
            "sender": "Carol",
            "mentions_me": false,
            "kind": "text",
            "text": "hello",
        });
        assert_eq!(notice(CHANNEL), much);
        let nudge = json!({
            "outcome": "read",
            "is_news": true,
            "badge": 1,
            "number": 0,
            "language": "zh-Hans",
            "title": "Bob",
            "mentions_me": false,
            "kind": "nudge",
        });
        assert_eq!(notice(CHAT), nudge);
    }

    #[test]
    fn nobody_is_logged_in_yet() {
        let dir = tempfile::tempdir().unwrap();
        let secrets: Arc<dyn SecretStore> = Arc::new(MemorySecretStore::new());
        let outcome = |dir: &Path| {
            let notice = notice_json(dir.to_str().unwrap(), &secrets, "!room:a.usir.test", "$event", 1_000);
            let notice: Value = serde_json::from_str(&notice).unwrap();
            notice["outcome"].clone()
        };
        assert_eq!(outcome(dir.path()), "not_set_up");
        assert_eq!(outcome(&dir.path().join("missing")), "failed");
    }
}
