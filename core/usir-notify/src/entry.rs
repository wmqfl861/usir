// SPDX-License-Identifier: AGPL-3.0-only

//! What Swift and Kotlin call: [`notice`] with what the app keeps on this
//! phone, the real clock and a runtime of its own. On Android also what comes
//! before it: the reading of a push, or the app's own connection.

use std::path::Path;
use std::thread;
use std::time::Duration;

use async_trait::async_trait;
use tokio::runtime::Builder;
use usir_core::{SystemClock, install_tls_provider};
use usir_types::{Result, RoomId, UsirError};
#[cfg(any(target_os = "android", test))]
use {
    crate::connection::{Phone, Told, stay_connected},
    crate::webpush::PushKeys,
    std::sync::Arc,
    tokio::sync::watch,
    usir_core::{OsRng, account::kept_login},
    usir_matrix::MatrixWatch,
    usir_types::{ErrorKind, SecretStore},
};
#[cfg(any(test, all(target_os = "android", debug_assertions)))]
use {serde_json::json, usir_types::SecretBytes};

use crate::{AppData, Notice, Outcome, RoomAccess, notice};

/// The most that reading a message may put on the stack. It takes only as much
/// memory as it needs of this.
const STACK_BYTES: usize = 8 * 1024 * 1024;

// A build that aborts would end the process before [`on_own_thread`] can
// catch the panic.
#[cfg(not(panic = "unwind"))]
compile_error!("usir-notify needs panic = \"unwind\"");

/// The [`Notice`] for `event` of `room` as JSON. Blocks the calling thread
/// for `limit_ms` at most.
pub(crate) fn notice_json(data_dir: &str, room: &str, event: &str, limit_ms: u32) -> String {
    let (room, event) = (room.into(), event.into());
    let limit = Duration::from_millis(limit_ms.into());
    let data = DataDir(Path::new(data_dir));
    let outcome = run(async || Ok(notice(&data, &SystemClock, &room, &event, limit).await));
    let notice = outcome.unwrap_or_else(|error| Notice {
        outcome: Outcome::from(&error),
    });
    serde_json::to_string(&notice).unwrap_or_default()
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

/// Makes this phone look as if somebody had logged in with `token` at the
/// homeserver at `url`, for the tests of [`stay`] on an emulator. It keeps
/// what `usir_core::account` keeps of a login.
#[cfg(any(test, all(target_os = "android", debug_assertions)))]
pub(crate) fn log_in(data_dir: &str, secrets: &dyn SecretStore, url: &str, token: &str) -> Result<()> {
    const PLACE: &str = "0000000000000000";
    let (user, device) = ("@anna:a.usir.test", "STANDIN");
    let account = json!({
        "v": 1,
        "account": {
            "server": { "name": "a.usir.test", "url": url },
            "user_id": user,
            "archive": PLACE,
            "device": { "id": device, "stores": PLACE, "takeover": null },
        },
        "ended": null,
        "devices": [device],
        "forget_key": null,
    });
    let secret = json!({
        "store_key": "A".repeat(43),
        "session": { "user_id": user, "device_id": device, "access_token": token, "refresh_token": null },
    });
    std::fs::write(Path::new(data_dir).join("account.json"), account.to_string())
        .map_err(|e| UsirError::internal(format!("write a login: {e}")))?;
    let secret = SecretBytes::new(secret.to_string().into());
    run(async || secrets.put(&format!("matrix.{PLACE}"), secret).await)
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
fn run<T: Send>(work: impl AsyncFnOnce() -> Result<T> + Send) -> Result<T> {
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

/// The app's data directory.
struct DataDir<'a>(&'a Path);

#[async_trait]
impl AppData for DataDir<'_> {
    async fn access(&self, _room: &RoomId) -> Result<Option<RoomAccess>> {
        if !self.0.is_dir() {
            return Err(UsirError::internal("this process does not see the app's data"));
        }
        // The app keeps no login yet. Once it does (WP3), a
        // `usir_matrix::MatrixReader` with that login comes here, and the
        // rule of the room from the archive (WP5, WP6).
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use std::hint::black_box;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    use usir_testkit::platform::MemorySecretStore;
    use usir_types::push::Arrived;

    use super::*;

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
        log_in(data_dir, &*secrets, &url, "token").unwrap();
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

    #[test]
    fn nobody_is_logged_in_yet() {
        let dir = tempfile::tempdir().unwrap();
        let ask = |dir: &Path| notice_json(dir.to_str().unwrap(), "!room:a.usir.test", "$event", 1_000);
        assert_eq!(ask(dir.path()), r#"{"outcome":"not_set_up"}"#);
        assert_eq!(ask(&dir.path().join("missing")), r#"{"outcome":"failed"}"#);
    }
}
