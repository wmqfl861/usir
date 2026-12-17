// SPDX-License-Identifier: AGPL-3.0-only

//! [`AuthApi`]: Server information, the five ways to sign up and log in (third-party accounts with the web flow), logging out, deleting the account, the login protection passphrase, and the progress and completion of a takeover.
//!
//! Defined and implemented by WP3（密钥身份的部分由 WP4 提供）, which adds the functions with their
//! mock in `app/lib/core_api/mock/`.

use std::sync::Arc;

use flutter_rust_bridge::frb;

use crate::core::Core;

/// See the module documentation. Obtained from [`crate::api::app::UsirApp`].
#[frb(opaque)]
pub struct AuthApi {
    #[allow(dead_code, reason = "used once the defining work package adds functions")]
    core: Arc<Core>,
}

impl AuthApi {
    pub(crate) fn new(core: Arc<Core>) -> Self {
        Self { core }
    }
}
