// SPDX-License-Identifier: AGPL-3.0-only

//! State shared by [`crate::api::app::UsirApp`] and the interface objects it
//! hands out. Not part of the bindings.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use futures::StreamExt;
use futures::stream::{self, BoxStream};
use tokio::runtime::Handle;
use tokio::sync::watch;
use usir_core::account::{Account, Parts};
use usir_core::login::Logins;
use usir_core::{HttpServers, KeyBackup, MatrixDevices, OsRng, SystemClock};
use usir_notify::push::{Gateway, Registration};
use usir_types::{Clock, Connectivity, NetworkState, SecretStore, UsirError};

use crate::api::app::{AppConfig, HostServices, NetworkKind, Notice, SessionState};
use crate::frb_generated::StreamSink;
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
    pub(crate) clock: Arc<dyn Clock>,
    /// Where everything runs. The functions of C1 that are not asynchronous
    /// are called from other threads.
    pub(crate) runtime: Handle,
    network: Network,
    state: Mutex<CoreState>,
}

struct CoreState {
    notices: Vec<Notice>,
    notice_sinks: Vec<StreamSink<Vec<Notice>>>,
    foreground: bool,
}

/// The phone's network, as the app says it.
struct Network(watch::Sender<NetworkState>);

impl Connectivity for Network {
    fn current(&self) -> NetworkState {
        *self.0.borrow()
    }

    fn subscribe(&self) -> BoxStream<'static, NetworkState> {
        let mut states = self.0.subscribe();
        states.mark_changed();
        let states = stream::unfold(states, |mut states| async {
            states.changed().await.ok()?;
            let state = *states.borrow_and_update();
            Some((state, states))
        });
        states.boxed()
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
        let account = Account::open(parts).await?;
        let network = Network(watch::Sender::new(host.network.into()));
        let gateway = Gateway::default();
        let (push, work) = Registration::new(gateway, account.clone(), secrets.clone(), clock.clone(), &network);
        let runtime = Handle::current();
        // Ends with the core library.
        runtime.spawn(work);
        let foreground = host.foreground;
        Ok(Self {
            config,
            host,
            measurements: Measurements::default(),
            secrets,
            logins: Logins::new(&account, servers, clock.clone()),
            key_backup: KeyBackup::new(&account, clock.clone(), rng),
            account,
            push,
            clock,
            runtime,
            network,
            state: Mutex::new(CoreState {
                notices: Vec::new(),
                notice_sinks: Vec::new(),
                foreground,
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

    /// Sends the current session state, then every change. A sink whose
    /// listener is gone is dropped.
    pub(crate) fn subscribe_session(&self, sink: StreamSink<SessionState>) {
        let listener = move |state| sink.add(state).is_ok();
        self.runtime
            .spawn(session::follow(self.account.states(), session::session_state, listener));
    }

    /// Sends the current notices, then the whole list on every change.
    pub(crate) fn subscribe_notices(&self, sink: StreamSink<Vec<Notice>>) {
        let mut state = self.lock();
        if sink.add(state.notices.clone()).is_ok() {
            state.notice_sinks.push(sink);
        }
    }

    pub(crate) fn set_foreground(&self, foreground: bool) {
        let before = std::mem::replace(&mut self.lock().foreground, foreground);
        if foreground && !before {
            self.account.wake();
        }
    }

    pub(crate) fn set_network(&self, network: NetworkKind) {
        let network = NetworkState::from(network);
        let changed = self
            .network
            .0
            .send_if_modified(|now| std::mem::replace(now, network) != network);
        if changed && network.is_online() {
            self.account.wake();
        }
    }

    #[cfg(test)]
    pub(crate) fn host_state(&self) -> (bool, NetworkState) {
        (self.lock().foreground, self.network.current())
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
