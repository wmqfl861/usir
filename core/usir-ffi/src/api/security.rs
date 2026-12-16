// SPDX-License-Identifier: AGPL-3.0-only

//! [`SecurityApi`]: Logged-in devices, device verification, the recovery key and password, confirming identity changes, checking and rekeying the identity backup, and the account's own QR code.
//!
//! Defined and implemented by WP4, which adds the functions with their
//! mock in `app/lib/core_api/mock/`.

use std::sync::Arc;

use flutter_rust_bridge::frb;

use crate::core::Core;

/// See the module documentation. Obtained from [`crate::api::app::UsirApp`].
#[frb(opaque)]
pub struct SecurityApi {
    #[allow(dead_code, reason = "used once the defining work package adds functions")]
    core: Arc<Core>,
}

impl SecurityApi {
    pub(crate) fn new(core: Arc<Core>) -> Self {
        Self { core }
    }
}
