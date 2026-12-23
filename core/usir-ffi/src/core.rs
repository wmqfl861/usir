// SPDX-License-Identifier: AGPL-3.0-only

//! State shared by [`crate::api::app::UsirApp`] and the interface objects it
//! hands out. Not part of the bindings.

use std::sync::{Mutex, MutexGuard};

use crate::api::app::{AppConfig, HostServices, NetworkKind, Notice, SessionPhase, SessionState};
use crate::frb_generated::StreamSink;
use crate::measure::Measurements;

/// The opened core library.
pub(crate) struct Core {
    #[allow(dead_code, reason = "read by the modules that WP3 wires in")]
    pub(crate) config: AppConfig,
    #[allow(dead_code, reason = "read by the modules that WP3 wires in")]
    pub(crate) host: HostServices,
    pub(crate) measurements: Measurements,
    state: Mutex<CoreState>,
}

struct CoreState {
    session: SessionState,
    session_sinks: Vec<StreamSink<SessionState>>,
    notices: Vec<Notice>,
    notice_sinks: Vec<StreamSink<Vec<Notice>>>,
    foreground: bool,
    network: NetworkKind,
}

impl Core {
    pub(crate) fn new(config: AppConfig, host: HostServices) -> Self {
        let (foreground, network) = (host.foreground, host.network);
        Self {
            config,
            host,
            measurements: Measurements::default(),
            state: Mutex::new(CoreState {
                session: SessionState {
                    phase: SessionPhase::SignedOut,
                    user_id: None,
                    reason: None,
                    new_phone: None,
                },
                session_sinks: Vec::new(),
                notices: Vec::new(),
                notice_sinks: Vec::new(),
                foreground,
                network,
            }),
        }
    }

    fn lock(&self) -> MutexGuard<'_, CoreState> {
        self.state.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// The account on this phone, if any, logged in or not.
    pub(crate) fn user_id(&self) -> Option<String> {
        self.lock().session.user_id.clone()
    }

    /// Sends the current session state, then every change. A sink whose
    /// listener is gone is dropped.
    pub(crate) fn subscribe_session(&self, sink: StreamSink<SessionState>) {
        let mut state = self.lock();
        if sink.add(state.session.clone()).is_ok() {
            state.session_sinks.push(sink);
        }
    }

    /// Sends the current notices, then the whole list on every change.
    pub(crate) fn subscribe_notices(&self, sink: StreamSink<Vec<Notice>>) {
        let mut state = self.lock();
        if sink.add(state.notices.clone()).is_ok() {
            state.notice_sinks.push(sink);
        }
    }

    pub(crate) fn set_foreground(&self, foreground: bool) {
        self.lock().foreground = foreground;
    }

    pub(crate) fn set_network(&self, network: NetworkKind) {
        self.lock().network = network;
    }

    #[cfg(test)]
    pub(crate) fn host_state(&self) -> (bool, NetworkKind) {
        let state = self.lock();
        (state.foreground, state.network)
    }
}
