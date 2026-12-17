// SPDX-License-Identifier: AGPL-3.0-only

//! [`Community`]: A community: its profile, channels and members, every management action, resending invites, nicknames, files, pinned announcements and reports.
//!
//! Defined and implemented by WP6, which adds the functions with their
//! mock in `app/lib/core_api/mock/`. Opened with
//! [`crate::api::communities::CommunitiesApi::open_community`].

use std::sync::Arc;

use flutter_rust_bridge::frb;

use crate::core::Core;

/// See the module documentation.
#[frb(opaque)]
pub struct Community {
    #[allow(dead_code, reason = "used once the defining work package adds functions")]
    core: Arc<Core>,
}
