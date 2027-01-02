// SPDX-License-Identifier: AGPL-3.0-only

//! State shared by [`crate::api::app::UsirApp`] and the interface objects it
//! hands out. Not part of the bindings.

use std::collections::BTreeMap;
use std::future::ready;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::Duration;

use futures::{Stream, StreamExt};
use tokio::runtime::Handle;
use tokio::sync::{Mutex as AsyncMutex, OnceCell, watch};
use tokio::task::AbortHandle;
use usir_core::account::{Account, Parts};
use usir_core::login::Logins;
use usir_core::{Host, HttpServers, KeyBackup, MatrixDevices, Online, OsRng, PhoneFile, SystemClock, backup_files};
use usir_notify::push::{Gateway, Registration};
use usir_p2p::local::{LanConnector, LanTimeouts};
use usir_types::clock::timeout;
use usir_types::transport::LocalConnector;
use usir_types::{AppLifecycle, Clock, LifecycleState, NetworkState, Rng, RoomId, SecretStore, ServerApi, UsirError};
use usir_update::{Installed, Updates};

use crate::api::app::{AppConfig, HostServices, NetworkKind, Notice};
use crate::conversation::OnScreen;
use crate::frb_generated::{SseEncode, StreamSink};
use crate::measure::Measurements;
use crate::notices::notices;
use crate::session;

/// The core libraries that this process has opened, by their data directories.
/// Whoever opens one there holds its place meanwhile.
static OPENED: Mutex<BTreeMap<PathBuf, Arc<AsyncMutex<Weak<Core>>>>> = Mutex::new(BTreeMap::new());

/// How long one may take to close. After that, opening the next one says that
/// it is still there.
const CLOSES_WITHIN: Duration = Duration::from_secs(15);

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
    registering: Working,
    /// Whether this is closing ([`Self::closing`]).
    closes: watch::Sender<bool>,
    /// Once somebody has asked for them.
    updates: OnceCell<Arc<Updates>>,
    /// Whether the app is in front, and the network.
    phone: Host,
    /// Syncs for whoever is logged in, and has what works for the account:
    /// `online.with` for a call, `online.follow` for a stream, which
    /// [`Self::forward`] hands to the app.
    pub(crate) online: Online,
    /// Reaches another phone in the same local network.
    pub(crate) nearby: Arc<dyn LocalConnector>,
    /// The conversations whose pages are open.
    pub(crate) on_screen: OnScreen,
    /// The settings that belong to the phone.
    pub(crate) phone_file: PhoneFile,
    pub(crate) clock: Arc<dyn Clock>,
    pub(crate) rng: Arc<dyn Rng>,
    /// Where everything runs. The functions of C1 that are not asynchronous
    /// are called from other threads.
    pub(crate) runtime: Handle,
}

/// Something that can stop anywhere, and does when this is dropped.
pub(crate) struct Working(pub(crate) AbortHandle);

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
        let rng: Arc<dyn Rng> = Arc::new(OsRng);
        let nearby = LanConnector::new(clock.clone(), rng.clone(), LanTimeouts::default());
        let parts = Parts {
            servers: Arc::new(HttpServers::new(clock.clone())?),
            devices: Arc::new(MatrixDevices::new(clock.clone())),
            secrets: secret_store(&data_dir),
            rng,
            data_dir,
            clock,
        };
        Self::assemble(config, host, parts, Arc::new(nearby)).await
    }

    pub(crate) async fn assemble(
        config: AppConfig,
        host: HostServices,
        parts: Parts,
        nearby: Arc<dyn LocalConnector>,
    ) -> Result<Self, UsirError> {
        let (servers, secrets, clock) = (parts.servers.clone(), parts.secrets.clone(), parts.clock.clone());
        let rng = parts.rng.clone();
        let phone_file = PhoneFile::open(&parts.data_dir).await?;
        let account = Account::open(parts).await?;
        // What cannot be removed now goes with the next start.
        let _ = backup_files::clear(Path::new(&host.cache_dir)).await;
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
            key_backup: KeyBackup::new(Arc::new(account.clone()), clock.clone(), rng.clone()),
            account,
            push,
            registering: Working(runtime.spawn(work).abort_handle()),
            closes: watch::Sender::new(false),
            updates: OnceCell::new(),
            phone,
            online,
            nearby,
            on_screen: OnScreen::default(),
            phone_file,
            clock,
            rng,
            runtime,
        })
    }

    /// What `opens` a core library on the data in `data_dir`, once the one that
    /// this process has opened there before is closed. The system can take an
    /// app's pages and leave its process. What they had asked for may still wait
    /// for a network then, and keeps that core library.
    pub(crate) async fn open_anew(
        data_dir: &Path,
        opens: impl Future<Output = Result<Self, UsirError>>,
    ) -> Result<Arc<Self>, UsirError> {
        let data_dir = data_dir.canonicalize();
        let data_dir = data_dir.map_err(|e| UsirError::internal(format!("find the data directory: {e}")))?;
        let opened = {
            let mut opened = OPENED.lock().unwrap_or_else(PoisonError::into_inner);
            opened.entry(data_dir).or_default().clone()
        };
        let mut opened = opened.lock().await;
        if let Some(before) = opened.upgrade() {
            let _ = timeout(&*before.clock, CLOSES_WITHIN, before.close()).await;
        }
        let core = Arc::new(opens.await?);
        *opened = Arc::downgrade(&core);
        Ok(core)
    }

    /// Ends what goes on here and lets go of what is on the phone, whoever still
    /// has this. What they call from now on fails with `USIR_CLIENT_CLOSED`.
    pub(crate) async fn close(&self) {
        self.registering.0.abort();
        self.closes.send_replace(true);
        self.online.close().await;
        self.account.close().await;
    }

    /// Completes once this closes. For what goes on beside the account.
    pub(crate) fn closing(&self) -> impl Future<Output = ()> + Send + use<> {
        let mut closes = self.closes.subscribe();
        async move { drop(closes.wait_for(|closes| *closes).await) }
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

    /// Gives `sink` what `view` makes of `states`: what it is now, then every
    /// change. A sink whose listener is gone is dropped.
    pub(crate) fn watch<S, T>(&self, states: watch::Receiver<S>, view: fn(&S) -> T, sink: StreamSink<T>)
    where
        S: Send + Sync + 'static,
        T: Clone + PartialEq + SseEncode + Send + 'static,
    {
        let listener = move |now| sink.add(now).is_ok();
        self.runtime.spawn(session::follow(states, view, listener));
    }

    /// Sends the current notices, then the whole list on every change.
    pub(crate) fn subscribe_notices(&self, sink: StreamSink<Vec<Notice>>) {
        self.forward(notices(self), sink);
    }

    pub(crate) fn set_foreground(&self, foreground: bool) {
        self.phone.set_lifecycle(lifecycle(foreground));
    }

    pub(crate) fn set_network(&self, network: NetworkKind) {
        self.phone.set_network(network.into());
    }

    /// Whether the user is in the private chat or the channel in `room` right
    /// now: the app is in front, and has its page open.
    pub(crate) fn is_on_screen(&self, room: &RoomId) -> bool {
        self.phone.current() == LifecycleState::Foreground && self.on_screen.has(room)
    }

    #[cfg(test)]
    pub(crate) fn host_state(&self) -> (LifecycleState, NetworkState) {
        use usir_types::Connectivity;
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
