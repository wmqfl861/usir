// SPDX-License-Identifier: AGPL-3.0-only

//! Foreground and background.
//!
//! The UI pushes changes through a method of `UsirApp` (C1 `HostServices`);
//! `usir-core` turns them into this interface. Fake:
//! `usir_testkit::platform::ManualLifecycle`. WP9 adds states the platforms
//! need, for example the short time iOS grants after going to the background.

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
}

/// The current lifecycle state and its changes.
pub trait AppLifecycle: Send + Sync {
    /// The state now.
    fn current(&self) -> LifecycleState;

    /// The current state first, then every change.
    fn subscribe(&self) -> BoxStream<'static, LifecycleState>;
}
