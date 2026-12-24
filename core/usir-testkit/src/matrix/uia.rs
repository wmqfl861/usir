// SPDX-License-Identifier: AGPL-3.0-only

//! What the server does only after a second verification: Matrix's
//! user-interactive auth, as `src/uia.rs` of `usir-matrix` finds it.

use usir_types::crypto::ReauthCredential;
use usir_types::matrix::codes;
use usir_types::{DeviceId, ErrorKind, Result, UserId, UsirError};

use super::Server;

/// A session of Matrix's user-interactive auth: the way through it to one
/// thing that the server guards.
pub(super) struct UiaSession {
    pub(super) user: UserId,
    /// The device that is to be logged out; `None` for a reset of
    /// cross-signing.
    device: Option<DeviceId>,
    /// The server has taken a credential for it.
    has_passed: bool,
}

impl Server {
    /// A new session, for `user` to log out `device`, or to reset
    /// cross-signing.
    pub(super) fn new_uia_session(&mut self, user: UserId, device: Option<DeviceId>) -> String {
        let id = format!("fakeuiasession{}", self.next());
        let session = UiaSession {
            user,
            device,
            has_passed: false,
        };
        self.uia_sessions.insert(id.clone(), session);
        id
    }

    /// Lets `user` through with `credential`, or without a word when the
    /// session `id` has passed before.
    pub(super) fn pass_uia(
        &mut self,
        id: &str,
        user: &UserId,
        device: Option<&DeviceId>,
        credential: &ReauthCredential,
    ) -> Result<()> {
        let session = self.uia_sessions.get_mut(id);
        let session = session.filter(|session| session.user == *user && session.device.as_ref() == device);
        let session = session.ok_or_else(refused)?;
        if !session.has_passed {
            let is_for_it = |of: &String| of == id;
            if !self.reauth_credentials.get(credential.expose()).is_some_and(is_for_it) {
                return Err(refused());
            }
            self.reauth_credentials.remove(credential.expose());
            session.has_passed = true;
        }
        Ok(())
    }
}

fn refused() -> UsirError {
    UsirError::new(
        ErrorKind::Forbidden,
        codes::REAUTH_REFUSED,
        "the server refused the credential of the second verification",
    )
}
