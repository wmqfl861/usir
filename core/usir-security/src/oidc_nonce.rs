// SPDX-License-Identifier: AGPL-3.0-only

//! The nonce of a Google or Apple identity token (contracts/formats/oidc-nonce.md).
//!
//! It binds the token to one server and one attempt: a login uses the
//! `server_nonce` of `POST /_usir/client/v1/auth/oidc/nonce`, a second
//! verification the `reauth_id` of `reauth/start`, each with its own label, so
//! a token got for one never passes for the other. `server_name` is the one
//! the app determined itself, as for key-login signatures.

use sha2::{Digest as _, Sha256};

use crate::b64;

/// The label of a login nonce, 18 bytes.
pub const LOGIN_LABEL: &[u8] = b"usir:oidc-nonce:v1";
/// The label of a second-verification nonce, 19 bytes.
pub const REAUTH_LABEL: &[u8] = b"usir:oidc-reauth:v1";

fn nonce(label: &[u8], random: &[u8; 32], server_name: &str) -> String {
    let digest = Sha256::new()
        .chain_update(label)
        .chain_update(random)
        .chain_update(server_name.as_bytes())
        .finalize();
    b64::encode(&digest)
}

/// The nonce of a login: `server_nonce` is the 32 decoded bytes.
pub fn login_nonce(server_nonce: &[u8; 32], server_name: &str) -> String {
    nonce(LOGIN_LABEL, server_nonce, server_name)
}

/// The nonce of a second verification: `reauth_id` is the 32 decoded bytes.
pub fn reauth_nonce(reauth_id: &[u8; 32], server_name: &str) -> String {
    nonce(REAUTH_LABEL, reauth_id, server_name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_labels_keep_logins_and_second_verifications_apart() {
        assert_eq!((LOGIN_LABEL.len(), REAUTH_LABEL.len()), (18, 19));
        assert_ne!(
            login_nonce(&[1; 32], "hs1.usir.test"),
            reauth_nonce(&[1; 32], "hs1.usir.test")
        );
        assert_eq!(login_nonce(&[1; 32], "hs1.usir.test").len(), 43);
    }
}
