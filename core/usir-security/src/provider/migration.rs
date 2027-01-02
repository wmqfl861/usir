// SPDX-License-Identifier: AGPL-3.0-only

//! What this device says of itself to the account's other phone face to face,
//! and how it knows that one (docs/protocol/wp4-migration.md, section 3).

use std::sync::Arc;

use futures::stream::BoxStream;
use serde_json::Value as Json;
use usir_types::matrix::DeviceTarget;
use usir_types::{Clock, DeviceId, Result, UsirError};

use super::DeviceIdentity;
use crate::b64;
use crate::backup::body::Front;
use crate::backup::origin::Origin;
use crate::canonical_json::Value;
use crate::contacts;
use crate::migration::frame::NONCE_BYTES;
use crate::migration::hello::{self, COMMIT_BYTES, Expected, ExpectedDevice, HANDSHAKE_BYTES, Hello, HelloError, Role};
use crate::signing;

/// What the old phone is bound to for the digits, if the account needs them;
/// or why the phone at the other end is not the one it should be.
type Checked = Result<Option<[u8; COMMIT_BYTES]>, HelloError>;

impl DeviceIdentity {
    /// This device, and the account that is logged in on it.
    pub(crate) fn this_device(&self) -> Result<DeviceTarget> {
        let session = self.matrix.session().ok_or_else(UsirError::no_session)?;
        Ok(DeviceTarget {
            user_id: session.user_id,
            device_id: session.device_id,
        })
    }

    /// Whether only digits that the user types tell the new phone for sure
    /// which one is the old phone: the account is no key identity, whose seed
    /// both have.
    pub(crate) fn needs_digits(&self) -> Result<bool> {
        Ok(contacts::root_id(&self.session_user()?).is_none())
    }

    pub(crate) fn clock(&self) -> &Arc<dyn Clock> {
        &self.clock
    }

    pub(crate) fn random(&self) -> [u8; NONCE_BYTES] {
        let mut bytes = [0; NONCE_BYTES];
        self.rng.fill_bytes(&mut bytes);
        bytes
    }

    /// Says that this device is the `role` of the two at the ends of the
    /// channel with the hash `handshake`: signed with the current key of the
    /// key identity, or else with the device's own.
    pub(crate) async fn sign_hello(
        &self,
        role: Role,
        handshake: &[u8; HANDSHAKE_BYTES],
        commit: Option<[u8; COMMIT_BYTES]>,
    ) -> Result<String> {
        let DeviceTarget { user_id, device_id } = self.this_device()?;
        let key_identity = !self.needs_digits()?;
        let hello = Hello {
            role,
            user_id,
            handshake: *handshake,
            device_id: (!key_identity).then_some(device_id),
            commit,
        };
        let not_canonical = |_| UsirError::internal("a hello that is not canonical JSON");
        let mut object = hello.to_object();
        if key_identity {
            self.own_session().await?;
            let key = self.own_key().await?;
            key.seed.identity_key().sign(&mut object).map_err(not_canonical)?;
        } else {
            let message = signing::signing_input(&object).map_err(not_canonical)?;
            let message = String::from_utf8(message).map_err(|_| UsirError::internal("JSON is text"))?;
            let signature = self.crypto.sign_with_device_key(&message).await?;
            object.insert(signing::SIG.to_owned(), b64::encode(&signature).into());
        }
        Value::Object(object).to_canonical().map_err(not_canonical)
    }

    /// Whether the hello `text` is of the account's new phone `device`, the
    /// one in the QR code. Fails when this phone cannot find out.
    pub(crate) async fn check_new_phone(
        &self,
        text: &str,
        device: &DeviceId,
        handshake: &[u8; HANDSHAKE_BYTES],
    ) -> Result<Checked> {
        self.check_hello(text, Role::New, ExpectedDevice::This(device), handshake)
            .await
    }

    /// Whether the hello `text` is of the account's old phone: for an account
    /// that is no key identity, only of some device of the account besides
    /// this one, `own`, as the server says. Fails when this phone cannot find
    /// out.
    pub(crate) async fn check_old_phone(
        &self,
        text: &str,
        own: &DeviceId,
        handshake: &[u8; HANDSHAKE_BYTES],
    ) -> Result<Checked> {
        self.check_hello(text, Role::Old, ExpectedDevice::NotThis(own), handshake)
            .await
    }

    async fn check_hello(
        &self,
        text: &str,
        role: Role,
        device: ExpectedDevice<'_>,
        handshake: &[u8; HANDSHAKE_BYTES],
    ) -> Result<Checked> {
        let user_id = self.session_user()?;
        let expected = Expected {
            role,
            user_id: &user_id,
            handshake,
            device: if self.needs_digits()? {
                device
            } else {
                ExpectedDevice::NoDevice
            },
        };
        let hello = match hello::read(text, &expected) {
            Ok(hello) => hello,
            Err(why) => return Ok(Err(why)),
        };
        let key = match hello.device_id() {
            None => Some(self.own_session().await?.chain.current_key()),
            Some(device_id) => self.crypto.own_device_signing_key(device_id).await?,
        };
        Ok(key.map_or(Err(HelloError::WrongDevice), |key| hello.verify(&key)))
    }

    /// Who wrote the backup that begins with `front` and comes from the old
    /// phone of the account, which this phone has recognized.
    ///
    /// The seed tells as for any backup. Without one it is the phone that
    /// tells, not the master key, which the server could have replaced, and
    /// which the old phone does not have after a login without the recovery
    /// key.
    pub(crate) async fn origin_from_old_phone(&self, front: &Front) -> Result<Origin> {
        if !self.needs_digits()? {
            return self.backup_origin(front).await;
        }
        let own = front.user_id == self.session_user()?;
        Ok(if own { Origin::Own } else { Origin::Unknown })
    }

    /// Every room key of this device, for the other phone.
    pub(crate) async fn export_room_keys(&self) -> Result<BoxStream<'static, Result<Json>>> {
        self.crypto.export_room_keys().await
    }
}
