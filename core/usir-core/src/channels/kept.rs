// SPDX-License-Identifier: AGPL-3.0-only

//! What the archive has about a channel besides its messages.

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use usir_types::archive::{ConversationKind, ConversationRecord, Mutation};
use usir_types::{Archive, ConversationId, DeviceId, MessageId, Result, RoomId, RoomKeyId, Timestamp, UsirError};

use super::Start;

/// The module that these records belong to.
const MODULE: &str = "channel";

/// The record with the device that has taken in its first sync.
const DEVICE: &str = "device";

/// The data of the conversation. It is in backup files
/// (`contracts/formats/backup.md`).
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub(super) struct About {
    /// The space of the community.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) space: Option<RoomId>,
    /// The user has seen everything up to this place.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) read: Option<Timestamp>,
    /// Why the archive has nothing before the first message. It counts when
    /// there is no gap.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) start: Option<Start>,
    /// Everything is encrypted from this place on, although it was not when
    /// the channel was created.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) encrypted_from: Option<Timestamp>,
}

impl About {
    /// What `conversation` says. A field that cannot be read is as if it were
    /// not there.
    pub(super) fn of(conversation: &ConversationRecord) -> Self {
        fn field<T: DeserializeOwned>(data: &Value, name: &str) -> Option<T> {
            serde_json::from_value(data.get(name)?.clone()).ok()
        }
        let data = &conversation.data;
        Self {
            space: field(data, "space"),
            read: field(data, "read"),
            start: field(data, "start"),
            encrypted_from: field(data, "encrypted_from"),
        }
    }

    /// The conversation of the channel `room` with this data.
    pub(super) fn into_record(self, room: &RoomId, last_activity: Timestamp) -> Result<ConversationRecord> {
        Ok(ConversationRecord {
            id: ConversationId::of_channel(room),
            kind: ConversationKind::Channel,
            room_id: Some(room.clone()),
            last_activity,
            data: serde_json::to_value(self).map_err(not_written)?,
        })
    }
}

/// Since when this phone is in a channel. Another device of the account starts
/// anew with that, also on the same phone.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Here {
    pub(super) device: DeviceId,
    /// The keys of messages after this place come from the phones that wrote
    /// them, and those of earlier ones from whoever handed them over.
    pub(super) since: Timestamp,
}

impl Here {
    fn key(room: &RoomId) -> String {
        format!("here/{room}")
    }

    /// What the archive has for `device`.
    pub(super) async fn read(archive: &dyn Archive, room: &RoomId, device: &DeviceId) -> Result<Option<Self>> {
        let here: Option<Self> = read(archive, &Self::key(room)).await?;
        Ok(here.filter(|here| here.device == *device))
    }

    pub(super) fn write(&self, room: &RoomId) -> Result<Mutation> {
        write(Self::key(room), Some(self))
    }
}

/// Whether `device` has taken in its first sync, which brings every room that
/// the account is in.
pub(super) async fn has_begun(archive: &dyn Archive, device: &DeviceId) -> Result<bool> {
    let begun: Option<DeviceId> = read(archive, DEVICE).await?;
    Ok(begun.as_ref() == Some(device))
}

/// `device` has taken in its first sync.
pub(super) fn begun(device: &DeviceId) -> Result<Mutation> {
    write(DEVICE.to_owned(), Some(device))
}

/// A message that this phone cannot read, or of which it does not know whose
/// it is, before something more is known about its key.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Waiting {
    pub(super) room: RoomId,
    pub(super) key: RoomKeyId,
    pub(super) message: MessageId,
}

impl Waiting {
    const ALL: &str = "waits/";

    fn of(room: &RoomId, key: &RoomKeyId) -> String {
        format!("{}{room}/{key}/", Self::ALL)
    }

    fn record(&self) -> String {
        format!("{}{}", Self::of(&self.room, &self.key), self.message)
    }

    /// Those that wait for `key`.
    pub(super) async fn for_key(archive: &dyn Archive, room: &RoomId, key: &RoomKeyId) -> Result<Vec<Self>> {
        let mut waiting = Self::with(archive, &Self::of(room, key)).await?;
        // Whatever the names are made of.
        waiting.retain(|waiting| waiting.room == *room && waiting.key == *key);
        Ok(waiting)
    }

    /// All of them.
    pub(super) async fn all(archive: &dyn Archive) -> Result<Vec<Self>> {
        Self::with(archive, Self::ALL).await
    }

    async fn with(archive: &dyn Archive, prefix: &str) -> Result<Vec<Self>> {
        let records = archive.records(MODULE, prefix).await?;
        let read = |(_, record): (String, Vec<u8>)| serde_json::from_slice(&record).ok();
        Ok(records.into_iter().filter_map(read).collect())
    }

    pub(super) fn begins(&self) -> Result<Mutation> {
        write(self.record(), Some(self))
    }

    pub(super) fn ends(&self) -> Result<Mutation> {
        write(self.record(), None::<&Self>)
    }
}

async fn read<T: DeserializeOwned>(archive: &dyn Archive, key: &str) -> Result<Option<T>> {
    let record = archive.record(MODULE, key).await?;
    Ok(record.and_then(|record| serde_json::from_slice(&record).ok()))
}

fn write<T: Serialize>(key: String, value: Option<&T>) -> Result<Mutation> {
    let value = value.map(serde_json::to_vec).transpose().map_err(not_written)?;
    Ok(Mutation::SetRecord {
        module: MODULE.to_owned(),
        key,
        value,
    })
}

fn not_written(e: serde_json::Error) -> UsirError {
    UsirError::internal(format!("write what the archive has about a channel: {e}"))
}
