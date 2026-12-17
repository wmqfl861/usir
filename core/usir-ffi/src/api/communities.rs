// SPDX-License-Identifier: AGPL-3.0-only

//! [`CommunitiesApi`]: The communities the account belongs to; creating, previewing, joining, applying and leaving.
//!
//! Defined and implemented by WP6, which adds the functions with their
//! mock in `app/lib/core_api/mock/`.

use std::sync::Arc;

use flutter_rust_bridge::frb;
use usir_types::UsirError;

use crate::api::community::Community;
use crate::core::Core;

/// See the module documentation. Obtained from [`crate::api::app::UsirApp`].
#[frb(opaque)]
pub struct CommunitiesApi {
    core: Arc<Core>,
}

impl CommunitiesApi {
    pub(crate) fn new(core: Arc<Core>) -> Self {
        Self { core }
    }

    /// One community the account belongs to.
    pub async fn open_community(&self, community_id: String) -> Result<Community, UsirError> {
        let _ = (community_id, &self.core);
        Err(UsirError::unsupported("communities are not implemented yet"))
    }
}
