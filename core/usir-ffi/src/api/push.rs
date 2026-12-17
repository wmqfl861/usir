// SPDX-License-Identifier: AGPL-3.0-only

//! [`PushApi`]: Registering and unregistering push, handling a push signal in the foreground, and the unread count on the app icon.
//!
//! Defined and implemented by WP9, which adds the functions with their
//! mock in `app/lib/core_api/mock/`.

use std::sync::Arc;

use flutter_rust_bridge::frb;

use crate::core::Core;

/// See the module documentation. Obtained from [`crate::api::app::UsirApp`].
#[frb(opaque)]
pub struct PushApi {
    #[allow(dead_code, reason = "used once the defining work package adds functions")]
    core: Arc<Core>,
}

impl PushApi {
    pub(crate) fn new(core: Arc<Core>) -> Self {
        Self { core }
    }
}
