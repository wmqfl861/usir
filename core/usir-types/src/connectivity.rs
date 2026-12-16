// SPDX-License-Identifier: AGPL-3.0-only

//! Network state.
//!
//! The UI pushes changes through a method of `UsirApp` (C1 `HostServices`);
//! `usir-core` turns them into this interface. Fake:
//! `usir_testkit::platform::ManualConnectivity`.

use futures::stream::BoxStream;
use serde::{Deserialize, Serialize};

/// How the phone is connected.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NetworkState {
    /// No network.
    Offline,
    /// Wi-Fi or Ethernet.
    Wifi,
    /// Mobile data.
    Cellular,
    /// Connected some other way, or the platform cannot tell.
    Other,
}

impl NetworkState {
    /// Whether any network is available.
    pub fn is_online(self) -> bool {
        self != Self::Offline
    }
}

/// The current network state and its changes.
pub trait Connectivity: Send + Sync {
    /// The state now.
    fn current(&self) -> NetworkState;

    /// The current state first, then every change.
    fn subscribe(&self) -> BoxStream<'static, NetworkState>;
}
