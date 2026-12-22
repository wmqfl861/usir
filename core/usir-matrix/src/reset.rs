// SPDX-License-Identifier: AGPL-3.0-only

//! New cross-signing keys for an account that has some already: the reset
//! methods of [`usir_types::CryptoGateway`].
//!
//! The keys are made and signed here, not by matrix-sdk: its own reset
//! uploads them in the call that makes them, while the caller has to store
//! the new master key before the server learns of it, to know after a crash
//! whether the reset was done (C7 `identity.md`). They stay in memory until
//! the server has taken them, and only then does this device take the
//! private keys ([`crate::recovery::Recovery::take_keys`]).
//!
//! A server takes the first keys of an account without another word.
//! Otherwise a U社 server asks for Matrix user-interactive auth with the
//! single stage `org.usir.reauth`, whose credential the app gets from the
//! server's second verification (C3 `reauth/start` and `reauth/verify`,
//! purpose `matrix_uia`). Uploading the very keys the account has needs no
//! auth either, so an upload whose answer was lost is simply repeated.

use matrix_sdk::Client;
use matrix_sdk::ruma::api::client::keys::upload_signing_keys;
use matrix_sdk::ruma::api::client::uiaa::{AuthData, UiaaInfo};
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{CanonicalJsonValue, OwnedUserId, UserId as MatrixUserId};
use matrix_sdk_base::crypto::types::CrossSigningSecrets;
use matrix_sdk_base::crypto::vodozemac::Ed25519SecretKey;
use serde_json::{Map, Value, json};
use usir_types::crypto::{CrossSigningReset, ReauthCredential};
use usir_types::matrix::codes;
use usir_types::{ErrorKind, MasterKey, Result, UsirError};

use crate::error::http_error;

/// The Matrix UIA stage of the second verification (C3).
const REAUTH_STAGE: &str = "org.usir.reauth";

/// What the upload is called in errors.
const STEP: &str = "upload the new cross-signing keys";

/// New cross-signing keys that the server has not taken yet. The private
/// keys are wiped when this is dropped.
pub(crate) struct PendingReset {
    user: OwnedUserId,
    master: Ed25519SecretKey,
    self_signing: Ed25519SecretKey,
    user_signing: Ed25519SecretKey,
    /// The UIA session of the last upload that the server asked a second
    /// verification for.
    uia_session: Option<String>,
}

impl PendingReset {
    /// New random keys for `user`.
    pub(crate) fn new(user: OwnedUserId) -> Self {
        Self {
            user,
            master: Ed25519SecretKey::new(),
            self_signing: Ed25519SecretKey::new(),
            user_signing: Ed25519SecretKey::new(),
            uia_session: None,
        }
    }

    /// The new master key.
    pub(crate) fn master_key(&self) -> MasterKey {
        MasterKey::new(self.master.public_key().to_base64())
    }

    /// The new private keys.
    pub(crate) fn secrets(&self) -> CrossSigningSecrets {
        CrossSigningSecrets {
            master_key: self.master.to_base64(),
            self_signing_key: self.self_signing.to_base64(),
            user_signing_key: self.user_signing.to_base64(),
        }
    }

    fn request(&self, auth: Option<AuthData>) -> Result<upload_signing_keys::v3::Request> {
        let mut request = upload_signing_keys::v3::Request::new();
        request.auth = auth;
        request.master_key = Some(raw(&self.signed("master", &self.master)?)?);
        request.self_signing_key = Some(raw(&self.signed("self_signing", &self.self_signing)?)?);
        request.user_signing_key = Some(raw(&self.signed("user_signing", &self.user_signing)?)?);
        Ok(request)
    }

    /// The public part of `key` for `usage`, signed by the master key. The
    /// same for the same key every time.
    fn signed(&self, usage: &str, key: &Ed25519SecretKey) -> Result<Value> {
        let named = |key: &Ed25519SecretKey, value: String| {
            Value::Object(Map::from_iter([(
                format!("ed25519:{}", key.public_key().to_base64()),
                Value::String(value),
            )]))
        };
        let mut object = json!({
            "user_id": self.user,
            "usage": [usage],
            "keys": named(key, key.public_key().to_base64()),
        });
        let canonical = CanonicalJsonValue::try_from(object.clone())
            .map_err(|e| UsirError::internal(format!("sign a cross-signing key: {e}")))?
            .to_string();
        let signature = self.master.sign(canonical.as_bytes()).to_base64();
        object["signatures"] = Value::Object(Map::from_iter([(
            self.user.to_string(),
            named(&self.master, signature),
        )]));
        Ok(object)
    }

    /// Uploads the keys without a second verification: done, or waiting for
    /// one with the session that the server gave.
    pub(crate) async fn submit(&mut self, client: &Client) -> Result<CrossSigningReset> {
        let Err(error) = client.send(self.request(None)?).await else {
            return Ok(CrossSigningReset::Done);
        };
        let Some(info) = error.as_uiaa_response() else {
            return Err(http_error(STEP, &error));
        };
        match &info.session {
            Some(uia_session) if offers_reauth(info) => {
                self.uia_session = Some(uia_session.clone());
                Ok(CrossSigningReset::NeedsReauth {
                    uia_session: uia_session.clone(),
                })
            }
            _ => Err(UsirError::unsupported(
                "the server asks for another verification than org.usir.reauth",
            )),
        }
    }

    /// Uploads the keys with `credential`, the second verification for the
    /// session that [`Self::submit`] got.
    pub(crate) async fn finish(&self, client: &Client, credential: &ReauthCredential) -> Result<()> {
        let uia_session = self.uia_session.clone().ok_or_else(not_started)?;
        let auth = reauth(&self.user, uia_session, credential)?;
        match client.send(self.request(Some(auth))?).await {
            Ok(_) => Ok(()),
            // Whether the server says why or only lists the stages again.
            Err(error) if error.as_uiaa_response().is_some() => Err(refused()),
            Err(error) => Err(http_error(STEP, &error)),
        }
    }
}

fn raw<T>(json: &Value) -> Result<Raw<T>> {
    Raw::new(json)
        .map(Raw::cast_unchecked)
        .map_err(|e| UsirError::internal(format!("describe a cross-signing key: {e}")))
}

/// Whether `info` offers a flow of the single stage [`REAUTH_STAGE`].
fn offers_reauth(info: &UiaaInfo) -> bool {
    info.flows
        .iter()
        .any(|flow| matches!(flow.stages.as_slice(), [stage] if stage.as_str() == REAUTH_STAGE))
}

/// The answer to the UIA session `uia_session` of `user`.
fn reauth(user: &MatrixUserId, uia_session: String, credential: &ReauthCredential) -> Result<AuthData> {
    let mut data = Map::new();
    data.insert("credential".to_owned(), Value::String(credential.expose().to_owned()));
    data.insert(
        "identifier".to_owned(),
        json!({ "type": "m.id.user", "user": user.as_str() }),
    );
    AuthData::new(REAUTH_STAGE, Some(uia_session), data)
        .map_err(|e| UsirError::internal(format!("describe the second verification: {e}")))
}

fn refused() -> UsirError {
    UsirError::new(
        ErrorKind::Forbidden,
        codes::REAUTH_REFUSED,
        "the server refused the credential of the second verification",
    )
}

/// No new keys wait for what was asked.
pub(crate) fn not_started() -> UsirError {
    UsirError::new(
        ErrorKind::Conflict,
        codes::CROSS_SIGNING_RESET_NOT_STARTED,
        "no new cross-signing keys wait for this step",
    )
}

#[cfg(test)]
mod tests {
    use matrix_sdk::ruma::api::client::keys::get_keys;
    use matrix_sdk::ruma::api::client::uiaa::{AuthFlow, AuthType};
    use matrix_sdk::ruma::{device_id, owned_user_id};
    use matrix_sdk_base::crypto::OlmMachine;
    use matrix_sdk_base::crypto::olm::PrivateCrossSigningIdentity;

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

    /// matrix-sdk takes the three public keys that the server shows for an
    /// identity of the account, which it does only with the right
    /// signatures, and finds the same public keys for the private ones that
    /// this device stores.
    #[tokio::test]
    async fn the_new_keys_are_an_identity_for_matrix_sdk() {
        let alice = owned_user_id!("@alice:hs1.usir.test");
        let pending = PendingReset::new(alice.clone());
        let uploaded = pending.request(None).unwrap();
        let mut shown = get_keys::v3::Response::new();
        shown.device_keys.insert(alice.clone(), Default::default());
        let keys = [
            (&mut shown.master_keys, uploaded.master_key),
            (&mut shown.self_signing_keys, uploaded.self_signing_key),
            (&mut shown.user_signing_keys, uploaded.user_signing_key),
        ];
        for (keys, key) in keys {
            keys.insert(alice.clone(), key.unwrap());
        }
        let machine = OlmMachine::new(&alice, device_id!("ALICEDEVICE")).await;
        let (query, _) = machine.query_keys_for_users([&*alice]);
        machine.mark_request_as_sent(&query, &shown).await.unwrap();
        let identity = machine.get_identity(&alice, None).await.unwrap().unwrap();
        let identity = identity.own().expect("the identity of the account itself");
        let master = identity.master_key().get_first_key().unwrap();
        assert_eq!(master.to_base64(), pending.master_key().as_str());

        let secrets = pending.secrets();
        let private = PrivateCrossSigningIdentity::empty(&alice);
        private
            .import_secrets_unchecked(
                Some(&secrets.master_key),
                Some(&secrets.self_signing_key),
                Some(&secrets.user_signing_key),
            )
            .await
            .unwrap();
        assert_eq!(private.master_public_key().await.as_ref(), Some(identity.master_key()));
        assert_eq!(
            private.self_signing_public_key().await.as_ref(),
            Some(identity.self_signing_key())
        );
        assert_eq!(
            private.user_signing_public_key().await.as_ref(),
            Some(identity.user_signing_key())
        );
    }

    /// An upload whose answer was lost is repeated as it was, so that the
    /// server finds nothing different and asks for no second verification.
    #[test]
    fn a_repeated_upload_is_the_same() {
        let pending = PendingReset::new(owned_user_id!("@alice:hs1.usir.test"));
        let body = || {
            let request = pending.request(None).unwrap();
            [
                request.master_key.unwrap().json().get().to_owned(),
                request.self_signing_key.unwrap().json().get().to_owned(),
                request.user_signing_key.unwrap().json().get().to_owned(),
            ]
        };
        assert_eq!(body(), body());
    }
}
