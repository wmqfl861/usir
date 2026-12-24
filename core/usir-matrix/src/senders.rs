// SPDX-License-Identifier: AGPL-3.0-only

//! Who encrypted what this device decrypted, as far as its crypto store
//! knows: for the app's client ([`crate::client`]) and for reading one event
//! beside it ([`crate::reader`]).

use std::collections::{HashMap, HashSet};

use matrix_sdk::deserialized_responses::{ProcessedToDeviceEvent, TimelineEvent, TimelineEventKind};
use matrix_sdk::ruma::{OwnedUserId, RoomId as MatrixRoomId, UserId as MatrixUserId};
use matrix_sdk_base::crypto::olm::SenderData;
use matrix_sdk_base::crypto::store::DynCryptoStore;
use matrix_sdk_base::crypto::{DeviceData, UserIdentityData};
use usir_types::{DeviceKey, MasterKey, Result, UsirError};

use crate::convert::{self, Senders, SendingDevice, SessionSender};
use crate::key_rules::{device_key, master_key_of, vouches_for};

/// Some events of one room, as the SDK made them.
pub(crate) type Timeline<'a> = (&'a MatrixRoomId, &'a [TimelineEvent]);

impl Senders {
    /// Who encrypted the decrypted events of `timelines` and the to-device
    /// messages `to_device`.
    ///
    /// The SDK keeps with a Megolm session the device it is from and the
    /// identity that signed it, but tells only the device. It never looks
    /// at the identity again, so this also finds the one that vouches for
    /// the device now: of a sender with a new identity, the SDK may have
    /// noted the old one for new messages too, when their room key came
    /// before the news.
    pub(crate) async fn of(
        store: &DynCryptoStore,
        timelines: &[Timeline<'_>],
        to_device: &[ProcessedToDeviceEvent],
    ) -> Result<Self> {
        let decrypted = timelines.iter().flat_map(|(room, events)| {
            let sessions = events.iter().filter_map(|event| match &event.kind {
                TimelineEventKind::Decrypted(decrypted) => decrypted.encryption_info.session_id(),
                _ => None,
            });
            sessions.map(|session_id| (*room, session_id))
        });
        Self::of_keys(store, decrypted.collect(), to_device).await
    }

    /// Who sent this device the key `session_id` of `room`.
    pub(crate) async fn of_key(store: &DynCryptoStore, room: &MatrixRoomId, session_id: &str) -> Result<Self> {
        Self::of_keys(store, HashSet::from([(room, session_id)]), &[]).await
    }

    async fn of_keys(
        store: &DynCryptoStore,
        decrypted: HashSet<(&MatrixRoomId, &str)>,
        to_device: &[ProcessedToDeviceEvent],
    ) -> Result<Self> {
        let mut sessions = HashMap::new();
        for (room, session_id) in decrypted {
            let session = store
                .get_inbound_group_session(room, session_id)
                .await
                .map_err(|e| UsirError::internal(format!("read who sent the room keys: {e}")))?;
            let Some(session) = session else {
                continue;
            };
            let key = DeviceKey::new(session.sender_key().to_base64());
            if let SenderData::SenderUnverified(noted)
            | SenderData::SenderVerified(noted)
            | SenderData::VerificationViolation(noted) = session.sender_data
            {
                sessions.insert((room.to_owned(), session_id.to_owned()), SessionSender { key, noted });
            }
        }
        let of_sessions = sessions.values().map(SessionSender::device);
        let of_messages = to_device.iter().filter_map(convert::olm_sender);
        let devices = device_signers(store, of_sessions.chain(of_messages)).await?;
        Ok(Self { sessions, devices })
    }
}

/// The master keys that vouch now for the devices `senders`, as far as
/// this device knows the identities.
///
/// The SDK names the sending device by an ID that the server can make
/// up, so this goes by the key of the device: the sender's identity has
/// signed a device with that key, either one this device knows or, for a
/// new one, the keys that came with the message.
async fn device_signers(
    store: &DynCryptoStore,
    senders: impl Iterator<Item = SendingDevice>,
) -> Result<HashMap<(OwnedUserId, DeviceKey), MasterKey>> {
    let mut by_user: HashMap<OwnedUserId, Vec<SendingDevice>> = HashMap::new();
    for sender in senders {
        by_user.entry(sender.user.clone()).or_default().push(sender);
    }
    let mut signers = HashMap::new();
    for (user, senders) in by_user {
        let Some(identity) = stored_identity(store, &user).await? else {
            continue;
        };
        let Some(master_key) = master_key_of(&identity) else {
            continue;
        };
        let known = store
            .get_user_devices(&user)
            .await
            .map_err(|e| UsirError::internal(format!("read devices: {e}")))?;
        for SendingDevice { key, device, .. } in senders {
            let signed = known
                .values()
                .map(DeviceData::as_device_keys)
                .chain(&device)
                .any(|device| device_key(device).as_ref() == Some(&key) && vouches_for(&identity, device));
            if signed {
                signers.insert((user.clone(), key), master_key.clone());
            }
        }
    }
    Ok(signers)
}

/// The identity of `user` as `store` has it now.
pub(crate) async fn stored_identity(store: &DynCryptoStore, user: &MatrixUserId) -> Result<Option<UserIdentityData>> {
    store
        .get_user_identity(user)
        .await
        .map_err(|e| UsirError::internal(format!("read identity: {e}")))
}
