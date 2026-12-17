// SPDX-License-Identifier: AGPL-3.0-only

//! Resetting cross-signing with a second verification: the reset methods of
//! [`usir_types::CryptoGateway`].
//!
//! The SDK makes the new keys and tries to upload them without
//! authentication, which a server accepts only for an account without
//! cross-signing. Otherwise a U社 server asks for Matrix user-interactive
//! auth with the single stage `org.usir.reauth`, whose credential the app
//! gets from the server's second verification (C3 `reauth/start` and
//! `reauth/verify`, purpose `matrix_uia`). Until the upload with it
//! succeeds, the SDK's handle keeps the new keys in memory and nothing
//! changes on the server or in the stores; then the SDK stores the keys,
//! signs this device with them and uploads the signature.

use matrix_sdk::Client;
use matrix_sdk::encryption::{CrossSigningResetAuthType, CrossSigningResetHandle};
use matrix_sdk::ruma::UserId as MatrixUserId;
use matrix_sdk::ruma::api::client::uiaa::{AuthData, UiaaInfo};
use serde_json::{Map, Value, json};
use usir_types::crypto::{CrossSigningReset, ReauthCredential};
use usir_types::matrix::codes;
use usir_types::{ErrorKind, Result, UsirError};

use crate::error::sdk;

/// The Matrix UIA stage of the second verification (C3).
const REAUTH_STAGE: &str = "org.usir.reauth";

/// New cross-signing keys that wait for their second verification.
pub(crate) struct PendingReset {
    handle: CrossSigningResetHandle,
    uia_session: String,
}

impl PendingReset {
    /// Drops the waiting keys.
    pub(crate) async fn cancel(self) {
        self.handle.cancel().await;
    }
}

/// Makes new cross-signing keys and tries to upload them: done, or waiting
/// for the second verification of the returned session.
pub(crate) async fn start(client: &Client) -> Result<(CrossSigningReset, Option<PendingReset>)> {
    let handle = client
        .encryption()
        .reset_cross_signing()
        .await
        .map_err(|e| sdk("reset cross-signing", e))?;
    let Some(handle) = handle else {
        return Ok((CrossSigningReset::Done, None));
    };
    let uia_session = match handle.auth_type() {
        CrossSigningResetAuthType::Uiaa(info) if offers_reauth(info.auth_info()) => info.session().to_owned(),
        _ => {
            handle.cancel().await;
            return Err(UsirError::unsupported(
                "the server asks for another verification than org.usir.reauth",
            ));
        }
    };
    let outcome = CrossSigningReset::NeedsReauth {
        uia_session: uia_session.clone(),
    };
    Ok((outcome, Some(PendingReset { handle, uia_session })))
}

/// Whether `info` offers a flow of the single stage [`REAUTH_STAGE`].
fn offers_reauth(info: &UiaaInfo) -> bool {
    info.flows
        .iter()
        .any(|flow| matches!(flow.stages.as_slice(), [stage] if stage.as_str() == REAUTH_STAGE))
}

/// Uploads the keys of `pending` with `credential`, the second verification
/// of `user`.
pub(crate) async fn finish(pending: &PendingReset, user: &MatrixUserId, credential: &ReauthCredential) -> Result<()> {
    let mut data = Map::new();
    data.insert("credential".to_owned(), Value::String(credential.expose().to_owned()));
    data.insert(
        "identifier".to_owned(),
        json!({ "type": "m.id.user", "user": user.as_str() }),
    );
    let auth = AuthData::new(REAUTH_STAGE, Some(pending.uia_session.clone()), data)
        .map_err(|e| UsirError::internal(format!("describe the second verification: {e}")))?;
    pending.handle.auth(auth).await.map_err(|e| {
        // The stage failed: the server says why next to the flows. Without
        // an error the SDK asks again until the stage passes.
        if e.as_uiaa_response().is_some_and(|info| info.auth_error.is_some()) {
            refused()
        } else {
            sdk("upload the new cross-signing keys", e)
        }
    })
}

fn refused() -> UsirError {
    UsirError::new(
        ErrorKind::Forbidden,
        codes::REAUTH_REFUSED,
        "the server refused the credential of the second verification",
    )
}

/// No reset waits for its second verification.
pub(crate) fn not_started() -> UsirError {
    UsirError::new(
        ErrorKind::Conflict,
        codes::CROSS_SIGNING_RESET_NOT_STARTED,
        "no reset of cross-signing waits for a second verification",
    )
}

#[cfg(test)]
mod tests {
    use matrix_sdk::ruma::api::client::uiaa::{AuthFlow, AuthType};

    use super::*;

    fn info(flows: &[&[&str]]) -> UiaaInfo {
        UiaaInfo::new(
            flows
                .iter()
                .map(|stages| AuthFlow::new(stages.iter().map(|stage| AuthType::from(*stage)).collect()))
                .collect(),
        )
    }

    #[test]
    fn only_the_single_reauth_stage_is_offered() {
        assert!(offers_reauth(&info(&[&["org.usir.reauth"]])));
        assert!(offers_reauth(&info(&[&["m.login.password"], &["org.usir.reauth"]])));
        assert!(!offers_reauth(&info(&[&["m.login.password"]])));
        assert!(!offers_reauth(&info(&[&["org.usir.reauth", "m.login.terms"]])));
        assert!(!offers_reauth(&info(&[])));
    }
}
