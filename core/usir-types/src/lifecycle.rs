// SPDX-License-Identifier: AGPL-3.0-only

//! Foreground and background.
//!
//! The UI pushes changes through a method of `UsirApp` (C1 `HostServices`);
//! `usir-core` turns them into this interface. Fake:
//! `usir_testkit::platform::ManualLifecycle`.

use futures::stream::BoxStream;
use serde::{Deserialize, Serialize};

/// Whether the app is in front of the user.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LifecycleState {
    /// The app is visible.
    Foreground,
    /// The app is not visible and may be suspended at any time.
    Background,
    /// The app is not visible, and the system is about to suspend it or has
    /// done so. Nothing goes on until the app is visible again: iOS ends an
    /// app that it suspends in the middle of a write.
    Suspending,
}

/// The current lifecycle state and its changes.
pub trait AppLifecycle: Send + Sync {
    /// The state now.
    fn current(&self) -> LifecycleState;

    /// The current state first, then every change.
    fn subscribe(&self) -> BoxStream<'static, LifecycleState>;
}
