// SPDX-License-Identifier: AGPL-3.0-only

//! What the archive has about a channel besides its messages.

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use usir_community::KeptCommunity;
use usir_types::archive::{ConversationKind, ConversationRecord, Mutation};
use usir_types::matrix::{KeyRule, RoomEvent};
use usir_types::{
    Archive, ConversationId, DeviceId, EventId, MessageId, Result, RoomId, RoomKeyId, Timestamp, UserId, UsirError,
};

use super::outgoing::Number;
use super::queue::{Back, Out};
use super::recalls::WAS;
use super::work::is_message;
use super::{Start, counts_as_unread, is_copy, read_up_to};
use crate::content::{names, names_everyone};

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

/// A channel as the archive has it, for whoever tells the user of one of its
/// messages while the app is not open.
pub struct KeptChannel {
    /// Its community.
    pub community: KeptCommunity,
    /// The rule that the app sets for the room keys of the channel, as far as
    /// the archive says.
    pub rule: KeyRule,
}

impl KeptChannel {
    /// Reads the one in `room`. `None` when the archive has no such channel,
    /// or not its community.
    pub async fn read(archive: &dyn Archive, room: &RoomId) -> Result<Option<Self>> {
        let Some(conversation) = archive.conversation(&ConversationId::of_channel(room)).await? else {
            return Ok(None);
        };
        let about = About::of(&conversation);
        let Some(space) = about.space else { return Ok(None) };
        let Some(community) = KeptCommunity::read(archive, &space).await? else {
            return Ok(None);
        };
        let rule = match community.is_unencrypted() && about.encrypted_from.is_none() {
            true => KeyRule::Unencrypted,
            false => KeyRule::Community { space },
        };
        Ok(Some(Self { community, rule }))
    }

    /// Whether `event` is something for the user `me` to hear of: a message of
    /// somebody else, not a copy of another one ([`is_copy`]), and none that
    /// they have seen in the app meanwhile. For one that this phone can read.
    pub async fn is_news(archive: &dyn Archive, me: &UserId, event: &RoomEvent) -> Result<bool> {
        let says_something = is_message(event) && event.content["msgtype"].is_string();
        if event.sender == *me || !says_something || is_copy(archive, event).await? {
            return Ok(false);
        }
        let id = ConversationId::of_channel(&event.room_id);
        let Some(kept) = archive.message_of_event(&id, &event.event_id).await? else {
            return Ok(true);
        };
        let seen = read_up_to(archive, &event.room_id).await?;
        Ok(counts_as_unread(&kept, me) && seen.is_none_or(|seen| kept.timestamp > seen))
    }

    /// Whether `event`, a message of somebody else for whom the rule vouches,
    /// mentions the user `me`: by name, or as the owner or an admin who
    /// mentions everyone.
    pub fn mentions(&self, me: &UserId, event: &RoomEvent) -> bool {
        let content = &event.content;
        let is_from_admin = || self.community.role_of(&event.sender).is_admin();
        names(content, me) || (names_everyone(content) && is_from_admin())
    }
}

/// Since when this phone is in a channel, and what the last sync brought.
/// Another device of the account starts anew with that, also on the same phone.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Here {
    pub(super) device: DeviceId,
    /// The keys of messages after this place come from the phones that wrote
    /// them, and those of earlier ones from whoever handed them over.
    pub(super) since: Timestamp,
    /// The last events that a sync brought, the latest first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) latest: Vec<EventId>,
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
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Waiting {
    pub(super) room: RoomId,
    pub(super) key: RoomKeyId,
    pub(super) message: MessageId,
    /// The event, when it takes a message back instead of being one: nothing
    /// else in the archive has it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) notice: Option<Held>,
}

/// An event that takes a message back (`recalls.rs`), as this phone sees it so
/// far.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Held {
    pub(super) sender: UserId,
    /// Its type, that of all encrypted events while this phone cannot read it.
    #[serde(rename = "type")]
    pub(super) event_type: String,
    pub(super) content: Value,
    /// Where it is among the messages.
    pub(super) place: Timestamp,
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
        let mut waiting: Vec<Self> = read_all(archive, &Self::of(room, key)).await?;
        // Whatever the names are made of.
        waiting.retain(|waiting| waiting.room == *room && waiting.key == *key);
        Ok(waiting)
    }

    /// Those in `room`.
    pub(super) async fn in_room(archive: &dyn Archive, room: &RoomId) -> Result<Vec<Self>> {
        let mut waiting: Vec<Self> = read_all(archive, &format!("{}{room}/", Self::ALL)).await?;
        waiting.retain(|waiting| waiting.room == *room);
        Ok(waiting)
    }

    /// All of them.
    pub(super) async fn all(archive: &dyn Archive) -> Result<Vec<Self>> {
        read_all(archive, Self::ALL).await
    }

    pub(super) fn begins(&self) -> Result<Mutation> {
        write(self.record(), Some(self))
    }

    pub(super) fn ends(&self) -> Result<Mutation> {
        write(self.record(), None::<&Self>)
    }
}

/// A record of what is still to do with a message, which the archive has for
/// as long as that is so.
pub(super) trait ToDo: PartialEq + Serialize {
    /// What the keys of all of them begin with.
    const ALL: &'static str;

    /// The room of the channel, and the message.
    fn of(&self) -> (&RoomId, &MessageId);

    fn key(&self) -> String {
        let (room, message) = self.of();
        format!("{}{room}/{message}", Self::ALL)
    }
}

/// What makes the records that were `before` in the archive those that are
/// there `now`.
pub(super) fn changes<T: ToDo>(before: &[T], now: &[T]) -> Result<Vec<Mutation>> {
    let is_there = |record: &&T| now.iter().any(|other| other.of() == record.of());
    let gone = before.iter().filter(|record| !is_there(record));
    let changed = now.iter().filter(|record| !before.contains(record));
    let gone = gone.map(|record| write(record.key(), None::<&T>));
    gone.chain(changed.map(|record| write(record.key(), Some(record))))
        .collect()
}

/// What takes the records about the channel `room` out of the archive.
pub(super) async fn without(archive: &dyn Archive, room: &RoomId) -> Result<Vec<Mutation>> {
    let mut keys = vec![Here::key(room), Number::key(room)];
    for of_messages in [Waiting::ALL, Out::ALL, Back::ALL, WAS] {
        let records = archive.records(MODULE, &format!("{of_messages}{room}/")).await?;
        keys.extend(records.into_iter().map(|(key, _)| key));
    }
    keys.into_iter().map(|key| write(key, None::<&()>)).collect()
}

pub(super) async fn read<T: DeserializeOwned>(archive: &dyn Archive, key: &str) -> Result<Option<T>> {
    let record = archive.record(MODULE, key).await?;
    Ok(record.and_then(|record| serde_json::from_slice(&record).ok()))
}

/// All records whose keys begin with `prefix`, except for those that cannot be
/// read.
pub(super) async fn read_all<T: DeserializeOwned>(archive: &dyn Archive, prefix: &str) -> Result<Vec<T>> {
    let records = archive.records(MODULE, prefix).await?;
    let read = |(_, record): (String, Vec<u8>)| serde_json::from_slice(&record).ok();
    Ok(records.into_iter().filter_map(read).collect())
}

pub(super) fn write<T: Serialize>(key: String, value: Option<&T>) -> Result<Mutation> {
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

/// What is written here is in the archives and backup files of the users
/// (`contracts/formats/backup.md`).
#[cfg(test)]
mod tests {
    use serde_json::json;
    use usir_community::view::SinceJoinedReason;
    use usir_testkit::archive::MemoryArchive;

    use super::*;

    const ROOM: &str = "!room:hs1.usir.test";

    #[test]
    fn the_conversation_says_what_is_known_of_the_channel() {
        let (room, last_activity) = (RoomId::new(ROOM), Timestamp::from_millis(9));
        let about = About {
            space: Some(RoomId::new("!space:hs1.usir.test")),
            read: Some(Timestamp::from_millis(5)),
            start: Some(Start::Beginning),
            encrypted_from: Some(Timestamp::from_millis(3)),
        };
        let mut record = about.clone().into_record(&room, last_activity).unwrap();
        let written = json!({ "space": "!space:hs1.usir.test", "read": 5, "start": "beginning", "encrypted_from": 3 });
        assert_eq!((&record.data, record.last_activity), (&written, last_activity));
        assert_eq!(About::of(&record), about);

        for (start, written) in [
            (Start::Deleted, json!("deleted")),
            (
                Start::Joined(SinceJoinedReason::HistoryOff),
                json!({ "joined": "history_off" }),
            ),
            (
                Start::Joined(SinceJoinedReason::WithoutHistoryKeys),
                json!({ "joined": "without_history_keys" }),
            ),
        ] {
            let about = About {
                start: Some(start),
                ..About::default()
            };
            let record = about.clone().into_record(&room, last_activity).unwrap();
            assert_eq!(record.data, json!({ "start": written }));
            assert_eq!(About::of(&record), about);
        }

        // One that a later version has written.
        record.data["start"] = json!("another");
        let start = None;
        assert_eq!(About::of(&record), About { start, ..about });
    }

    #[tokio::test]
    async fn a_message_waits_by_its_key() {
        let archive = MemoryArchive::new();
        let waiting = |key: &str, message: &str| Waiting {
            room: RoomId::new(ROOM),
            key: RoomKeyId::new(key),
            message: MessageId::new(message),
            notice: None,
        };
        let one = waiting("a/b", "$one");
        let begins = one.begins().unwrap();
        let Mutation::SetRecord { module, key, value } = &begins else {
            panic!("a record");
        };
        assert_eq!(
            (module.as_str(), key.as_str()),
            ("channel", "waits/!room:hs1.usir.test/a/b/$one")
        );
        let written: Value = serde_json::from_slice(value.as_ref().unwrap()).unwrap();
        assert_eq!(written, json!({ "room": ROOM, "key": "a/b", "message": "$one" }));

        let (two, other) = (waiting("a/b", "$two"), waiting("a", "$three"));
        let all = vec![begins, two.begins().unwrap(), other.begins().unwrap()];
        archive.commit(all).await.unwrap();
        let of = async |waiting: &Waiting| Waiting::for_key(&archive, &waiting.room, &waiting.key).await.unwrap();
        assert_eq!(of(&one).await, [one.clone(), two.clone()]);
        assert_eq!(of(&other).await, std::slice::from_ref(&other));
        archive.commit(vec![one.ends().unwrap()]).await.unwrap();
        assert_eq!(Waiting::all(&archive).await.unwrap(), [other, two]);
    }
}
