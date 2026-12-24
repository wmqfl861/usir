// SPDX-License-Identifier: AGPL-3.0-only

//! State shared by [`crate::api::app::UsirApp`] and the interface objects it
//! hands out. Not part of the bindings.

use std::future::ready;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use futures::{Stream, StreamExt};
use tokio::runtime::Handle;
use tokio::sync::OnceCell;
use tokio::task::AbortHandle;
use usir_core::account::{Account, Parts};
use usir_core::login::Logins;
use usir_core::{Host, HttpServers, KeyBackup, MatrixDevices, Online, OsRng, PhoneFile, SystemClock};
use usir_notify::push::{Gateway, Registration};
use usir_types::{Clock, LifecycleState, NetworkState, SecretStore, ServerApi, UsirError};
use usir_update::{Installed, Updates};

use crate::api::app::{AppConfig, Connection, HostServices, NetworkKind, Notice, SessionState};
use crate::frb_generated::{SseEncode, StreamSink};
use crate::measure::Measurements;
use crate::session;

/// The opened core library.
pub(crate) struct Core {
    #[allow(dead_code, reason = "read by the modules that WP3 wires in")]
    pub(crate) config: AppConfig,
    pub(crate) host: HostServices,
    pub(crate) measurements: Measurements,
    pub(crate) secrets: Arc<dyn SecretStore>,
    pub(crate) account: Account,
    pub(crate) logins: Logins,
    pub(crate) key_backup: KeyBackup,
    pub(crate) push: Registration,
    _registering: Working,
    /// Once somebody has asked for them.
    updates: OnceCell<Arc<Updates>>,
    /// Whether the app is in front, and the network.
    phone: Host,
    /// Syncs for whoever is logged in, and has what works for the account:
    /// `online.with` for a call, `online.follow` for a stream, which
    /// [`Self::forward`] hands to the app.
    pub(crate) online: Online,
    /// The settings that belong to the phone.
    pub(crate) phone_file: PhoneFile,
    pub(crate) clock: Arc<dyn Clock>,
    /// Where everything runs. The functions of C1 that are not asynchronous
    /// are called from other threads.
    pub(crate) runtime: Handle,
    state: Mutex<CoreState>,
}

struct CoreState {
    notices: Vec<Notice>,
    notice_sinks: Vec<StreamSink<Vec<Notice>>>,
}

/// Something that can stop anywhere, and does when this is dropped.
struct Working(AbortHandle);

impl Drop for Working {
    fn drop(&mut self) {
        self.0.abort();
    }
}

impl Core {
    /// Opens the account that is in `host.data_dir`, which exists, with the
    /// phone's own secure storage, clock and network.
    pub(crate) async fn open(config: AppConfig, host: HostServices) -> Result<Self, UsirError> {
        usir_core::install_tls_provider();
        let data_dir = PathBuf::from(&host.data_dir);
        let clock: Arc<dyn Clock> = Arc::new(SystemClock);
        let parts = Parts {
            servers: Arc::new(HttpServers::new(clock.clone())?),
            devices: Arc::new(MatrixDevices::new(clock.clone())),
            secrets: secret_store(&data_dir),
            rng: Arc::new(OsRng),
            data_dir,
            clock,
        };
        Self::assemble(config, host, parts).await
    }

    pub(crate) async fn assemble(config: AppConfig, host: HostServices, parts: Parts) -> Result<Self, UsirError> {
        let (servers, secrets, clock) = (parts.servers.clone(), parts.secrets.clone(), parts.clock.clone());
        let rng = parts.rng.clone();
        let phone_file = PhoneFile::open(&parts.data_dir).await?;
        let account = Account::open(parts).await?;
        let phone = Host::new(lifecycle(host.foreground), host.network.into());
        let online = Online::start(&account, &phone, clock.clone(), rng.clone());
        let (gateway, runtime) = (Gateway::default(), Handle::current());
        let (push, work) = Registration::new(gateway, account.clone(), secrets.clone(), clock.clone(), &phone);
        Ok(Self {
            config,
            host,
            measurements: Measurements::default(),
            secrets,
            logins: Logins::new(&account, servers, clock.clone()),
            key_backup: KeyBackup::new(&account, clock.clone(), rng),
            account,
            push,
            _registering: Working(runtime.spawn(work).abort_handle()),
            updates: OnceCell::new(),
            phone,
            online,
            phone_file,
            clock,
            runtime,
            state: Mutex::new(CoreState {
                notices: Vec::new(),
                notice_sinks: Vec::new(),
            }),
        })
    }

    fn lock(&self) -> MutexGuard<'_, CoreState> {
        self.state.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// The account on this phone, if any, logged in or not.
    pub(crate) fn user_id(&self) -> Option<String> {
        let account = self.account.state().account;
        account.map(|known| known.user_id.into_string())
    }

    /// Asks the account's server with the login of this phone. When the
    /// server says that this login is over, it is here as well.
    pub(crate) async fn ask_server<T, F>(&self, request: impl FnOnce(Arc<dyn ServerApi>) -> F) -> Result<T, UsirError>
    where
        F: Future<Output = Result<T, UsirError>> + Send,
    {
        let login = self.account.state().login.ok_or_else(UsirError::no_session)?;
        let answer = request(login.server).await;
        if let Err(refusal) = &answer {
            self.account.refused(&login.device_id, refusal).await;
        }
        answer
    }

    /// The updates of the app, which is always the same one. Two of these would
    /// write the same files.
    pub(crate) async fn updates(&self, installed: Installed) -> Result<Arc<Updates>, UsirError> {
        let open = async || {
            let (data, cache) = (Path::new(&self.host.data_dir), Path::new(&self.host.cache_dir));
            Updates::open(data, cache, installed, self.clock.clone()).map(Arc::new)
        };
        self.updates.get_or_try_init(open).await.cloned()
    }

    /// Gives `sink` what `shown` brings, for as long as the app listens.
    pub(crate) fn forward<T>(&self, shown: impl Stream<Item = T> + Send + 'static, sink: StreamSink<T>)
    where
        T: SseEncode + Send + 'static,
    {
        let listener = move |now| sink.add(now).is_ok();
        self.runtime.spawn(forward(shown, listener));
    }

    /// Sends the current session state, then every change. A sink whose
    /// listener is gone is dropped.
    pub(crate) fn subscribe_session(&self, sink: StreamSink<SessionState>) {
        let listener = move |state| sink.add(state).is_ok();
        self.runtime
            .spawn(session::follow(self.account.states(), session::session_state, listener));
    }

    /// Sends how the connection is now, then every change, like
    /// [`Self::subscribe_session`].
    pub(crate) fn subscribe_connection(&self, sink: StreamSink<Connection>) {
        let listener = move |connection| sink.add(connection).is_ok();
        self.runtime
            .spawn(session::follow(self.online.connection(), |now| (*now).into(), listener));
    }

    /// Sends the current notices, then the whole list on every change.
    pub(crate) fn subscribe_notices(&self, sink: StreamSink<Vec<Notice>>) {
        let mut state = self.lock();
        if sink.add(state.notices.clone()).is_ok() {
            state.notice_sinks.push(sink);
        }
    }

    pub(crate) fn set_foreground(&self, foreground: bool) {
        self.phone.set_lifecycle(lifecycle(foreground));
    }

    pub(crate) fn set_network(&self, network: NetworkKind) {
        self.phone.set_network(network.into());
    }

    #[cfg(test)]
    pub(crate) fn host_state(&self) -> (LifecycleState, NetworkState) {
        use usir_types::{AppLifecycle, Connectivity};
        (AppLifecycle::current(&self.phone), Connectivity::current(&self.phone))
    }
}

/// Gives `listener` what `shown` brings, until nobody listens any more, which
/// `listener` answers.
async fn forward<T>(shown: impl Stream<Item = T>, listener: impl Fn(T) -> bool) {
    // `all` stops at the first one that nobody listens to.
    shown.map(listener).all(ready).await;
}

fn lifecycle(foreground: bool) -> LifecycleState {
    match foreground {
        true => LifecycleState::Foreground,
        false => LifecycleState::Background,
    }
}

impl From<NetworkKind> for NetworkState {
    fn from(network: NetworkKind) -> Self {
        match network {
            NetworkKind::None => Self::Offline,
            NetworkKind::Wifi => Self::Wifi,
            NetworkKind::Cellular => Self::Cellular,
            NetworkKind::Unknown => Self::Other,
        }
    }
}

/// The phone's own; on a computer, for tests, files beside the data.
#[cfg_attr(
    any(target_os = "android", target_os = "ios"),
    expect(unused_variables, reason = "a phone knows where")
)]
fn secret_store(data_dir: &Path) -> Arc<dyn SecretStore> {
    #[cfg(any(target_os = "android", target_os = "ios"))]
    return usir_platform::secret_store();
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    Arc::new(usir_core::FileSecretStore::new(data_dir.join("secrets")))
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU32, Ordering};

    use futures::FutureExt;
    use futures::stream::{iter, pending};

    use super::*;

    #[test]
    fn what_nobody_listens_to_ends() {
        let heard = Arc::new(AtomicU32::new(0));
        let sink = heard.clone();
        let listener = move |now| {
            sink.store(now, Ordering::Relaxed);
            now < 3
        };
        let for_ever = iter(1..5).chain(pending());
        assert_eq!(forward(for_ever, listener).now_or_never(), Some(()));
        assert_eq!(heard.load(Ordering::Relaxed), 3);
    }
}
