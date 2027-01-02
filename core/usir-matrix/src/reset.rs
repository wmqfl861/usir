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
//! Otherwise it asks for a second verification ([`crate::uia`]). Uploading
//! the very keys the account has needs none either, so an upload whose answer
//! was lost is simply repeated.
//!
//! The app can be closed before the answer comes. Were the keys in memory
//! alone, the account would then have some that nobody holds. So the crypto
//! store has them as well from right before an upload until its answer is
//! there ([`PendingReset::unanswered`]), encrypted like the ones that this
//! device holds. They count as none of its own for that: after a restart they
//! only make up for the answer, once the server shows that it has them.

use matrix_sdk::Client;
use matrix_sdk::ruma::api::client::keys::upload_signing_keys;
use matrix_sdk::ruma::api::client::uiaa::AuthData;
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{CanonicalJsonValue, OwnedUserId};
use matrix_sdk_base::crypto::store::DynCryptoStore;
use matrix_sdk_base::crypto::types::CrossSigningSecrets;
use matrix_sdk_base::crypto::vodozemac::Ed25519SecretKey;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use usir_types::crypto::{CrossSigningReset, ReauthCredential};
use usir_types::matrix::codes;
use usir_types::{ErrorKind, MasterKey, Result, UsirError};
use zeroize::Zeroizing;

use crate::error::stores_error;
use crate::uia;

/// What the upload is called in errors.
const STEP: &str = "upload the new cross-signing keys";

/// The custom value of the crypto store that has the private keys of an
/// upload without an answer.
const STORE_KEY: &str = "org.usir.cross_signing_reset";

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

/// The value of [`STORE_KEY`].
#[derive(Serialize, Deserialize)]
struct Kept {
    v: u32,
    keys: CrossSigningSecrets,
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

    /// The keys for `user` of an upload that had no answer before the app was
    /// closed. `None` when there are none, and when nobody can read them: then
    /// they are lost, and the user starts over once more.
    pub(crate) async fn unanswered(store: &DynCryptoStore, user: OwnedUserId) -> Result<Option<Self>> {
        let kept = store.get_custom_value(STORE_KEY).await;
        let kept = kept.map_err(|e| stores_error("read new cross-signing keys without an answer", &e))?;
        Ok(kept.and_then(|kept| Self::from_bytes(user, &Zeroizing::new(kept))))
    }

    /// Keeps the keys for [`Self::unanswered`].
    async fn keep(&self, store: &DynCryptoStore) -> Result<()> {
        let kept = store.set_custom_value(STORE_KEY, self.to_bytes()).await;
        kept.map_err(|e| stores_error("keep the new cross-signing keys", &e))
    }

    /// What [`Self::keep`] kept is not needed any more.
    pub(crate) async fn forget(store: &DynCryptoStore) -> Result<()> {
        let removed = store.remove_custom_value(STORE_KEY).await;
        removed.map_err(|e| stores_error("forget the new cross-signing keys", &e))
    }

    fn to_bytes(&self) -> Vec<u8> {
        let kept = Kept {
            v: 1,
            keys: self.secrets(),
        };
        // Large enough from the start: growing would leave a copy behind that
        // nobody wipes.
        let mut bytes = Vec::with_capacity(512);
        serde_json::to_writer(&mut bytes, &kept).expect("the keys are JSON");
        bytes
    }

    /// `None` for anything but what [`Self::to_bytes`] writes.
    fn from_bytes(user: OwnedUserId, bytes: &[u8]) -> Option<Self> {
        let Kept { v: 1, keys } = serde_json::from_slice(bytes).ok()? else {
            return None;
        };
        let key = |key: &str| Ed25519SecretKey::from_base64(key).ok();
        Some(Self {
            user,
            master: key(&keys.master_key)?,
            self_signing: key(&keys.self_signing_key)?,
            user_signing: key(&keys.user_signing_key)?,
            uia_session: None,
        })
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
    /// one with the session that the server gave. `store` has them until the
    /// server says that, and after it has taken them until this device has as
    /// well ([`crate::recovery::Recovery::take_keys`]).
    pub(crate) async fn submit(&mut self, client: &Client, store: &DynCryptoStore) -> Result<CrossSigningReset> {
        let request = self.request(None)?;
        self.keep(store).await?;
        let Err(error) = client.send(request).await else {
            return Ok(CrossSigningReset::Done);
        };
        let uia_session = uia::session_of(STEP, &error)?;
        Self::forget(store).await?;
        self.uia_session = Some(uia_session.clone());
        Ok(CrossSigningReset::NeedsReauth { uia_session })
    }

    /// Uploads the keys with `credential`, the second verification for the
    /// session that [`Self::submit`] got, and keeps them in `store` in the
    /// same way.
    pub(crate) async fn finish(
        &self,
        client: &Client,
        store: &DynCryptoStore,
        credential: &ReauthCredential,
    ) -> Result<()> {
        let uia_session = self.uia_session.as_deref().ok_or_else(not_started)?;
        let auth = uia::auth(&self.user, uia_session, credential)?;
        let request = self.request(Some(auth))?;
        self.keep(store).await?;
        let outcome = uia::outcome(STEP, client.send(request).await);
        if outcome.as_ref().is_err_and(|error| error.code == codes::REAUTH_REFUSED) {
            Self::forget(store).await?;
        }
        outcome
    }
}

fn raw<T>(json: &Value) -> Result<Raw<T>> {
    Raw::new(json)
        .map(Raw::cast_unchecked)
        .map_err(|e| UsirError::internal(format!("describe a cross-signing key: {e}")))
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
    use matrix_sdk::ruma::{device_id, owned_user_id};
    use matrix_sdk_base::crypto::OlmMachine;
    use matrix_sdk_base::crypto::olm::PrivateCrossSigningIdentity;
    use matrix_sdk_base::crypto::store::{IntoCryptoStore, MemoryStore};

    use super::*;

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
    /// It is the same when the app was closed in between.
    #[tokio::test]
    async fn a_repeated_upload_is_the_same() {
        let store = MemoryStore::new().into_crypto_store();
        let alice = owned_user_id!("@alice:hs1.usir.test");
        let pending = PendingReset::new(alice.clone());
        pending.keep(store.as_ref()).await.unwrap();
        let kept = PendingReset::unanswered(store.as_ref(), alice).await.unwrap();
        let body = |pending: &PendingReset| {
            let request = pending.request(None).unwrap();
            [
                request.master_key.unwrap().json().get().to_owned(),
                request.self_signing_key.unwrap().json().get().to_owned(),
                request.user_signing_key.unwrap().json().get().to_owned(),
            ]
        };
        assert_eq!(body(&pending), body(&pending));
        assert_eq!(body(&kept.unwrap()), body(&pending));
    }

    /// Whoever cannot read them has none, and the next ones take their place.
    #[tokio::test]
    async fn keys_that_cannot_be_read_are_lost() {
        let store = MemoryStore::new().into_crypto_store();
        let alice = owned_user_id!("@alice:hs1.usir.test");
        let pending = PendingReset::new(alice.clone());
        let unanswered = async || {
            let kept = PendingReset::unanswered(store.as_ref(), alice.clone()).await;
            kept.unwrap().map(|kept| kept.master_key())
        };
        assert_eq!(unanswered().await, None);
        let good = String::from_utf8(pending.to_bytes()).unwrap();
        for bad in [
            "not json".to_owned(),
            "{}".to_owned(),
            good.replace(r#""v":1"#, r#""v":2"#),
            good.replace(&pending.secrets().master_key, "short"),
        ] {
            assert_ne!(bad, good);
            store.set_custom_value(STORE_KEY, bad.into_bytes()).await.unwrap();
            assert_eq!(unanswered().await, None);
        }
        pending.keep(store.as_ref()).await.unwrap();
        assert_eq!(unanswered().await, Some(pending.master_key()));
        PendingReset::forget(store.as_ref()).await.unwrap();
        assert_eq!(unanswered().await, None);
    }
}
