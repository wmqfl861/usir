// SPDX-License-Identifier: AGPL-3.0-only

//! The old phone of an account verifies the new one, which gets the keys of
//! the account that way (C1 `SecurityApi::start_verification`). The user has
//! both in front of them, and the new one has not taken the account over yet:
//! that logs the old one out.

use std::sync::Arc;

use futures::StreamExt;
use futures::stream::{self, BoxStream};
use usir_types::Result;
use usir_types::verification::{DeviceVerification, VerificationRequest};

use super::{Online, Present, changes_only};

impl Online {
    /// Asks the account's other phone to verify this one, which is new
    /// ([`DeviceIdentity::request_verification`]). Fails as that does, and as
    /// [`Self::with`]. What this gives does not hold on to the account.
    ///
    /// [`DeviceIdentity::request_verification`]: usir_security::provider::DeviceIdentity::request_verification
    pub async fn request_verification(&self) -> Result<Arc<dyn DeviceVerification>> {
        self.with(|modules| async move { modules.identity.request_verification().await })
            .await
    }

    /// The new phones of the account that ask this one, and wait for an
    /// answer: the whole list first, then on every change. Empty while the
    /// account is not logged in.
    pub fn verification_requests(&self) -> BoxStream<'static, Vec<VerificationRequest>> {
        changes_only(self.follow(|present| match present {
            Present::AtWork(modules) => modules.login.device.crypto.verification_requests(),
            Present::Nothing | Present::Kept(_) => stream::iter([Vec::new()]).boxed(),
        }))
    }

    /// Accepts the request with this ID
    /// ([`DeviceIdentity::accept_verification`]). For the rest see
    /// [`Self::request_verification`].
    ///
    /// [`DeviceIdentity::accept_verification`]: usir_security::provider::DeviceIdentity::accept_verification
    pub async fn accept_verification(&self, id: &str) -> Result<Arc<dyn DeviceVerification>> {
        self.with(|modules| async move { modules.identity.accept_verification(id).await })
            .await
    }

    /// Declines the request with this ID. Does nothing when it is gone. Fails
    /// as [`Self::with`].
    pub async fn decline_verification(&self, id: &str) -> Result<()> {
        self.with(|modules| async move { modules.login.device.crypto.decline_verification(id).await })
            .await
    }
}
