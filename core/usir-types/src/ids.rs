// SPDX-License-Identifier: AGPL-3.0-only

//! Identifiers.
//!
//! Every identifier is a newtype around the string the server or the sender
//! uses, so that the compiler keeps a room ID from being passed as a user ID.
//! The types do not check the Matrix grammar; `usir-matrix` parses and
//! rejects malformed identifiers where they enter from the network. To the
//! UI every identifier is an opaque string (C1).

use crate::{Rng, Timestamp};

macro_rules! string_id {
    ($(#[$meta:meta])* $name:ident) => {
        $(#[$meta])*
        #[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord, ::serde::Serialize, ::serde::Deserialize)]
        #[serde(transparent)]
        pub struct $name(String);

        impl $name {
            /// Wraps a string without checking it.
            pub fn new(id: impl Into<String>) -> Self {
                Self(id.into())
            }

            /// The identifier as a string slice.
            pub fn as_str(&self) -> &str {
                &self.0
            }

            /// The identifier as a string.
            pub fn into_string(self) -> String {
                self.0
            }
        }

        impl ::std::fmt::Display for $name {
            fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
                f.write_str(&self.0)
            }
        }

        impl ::std::fmt::Debug for $name {
            fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
                write!(f, "{}({:?})", stringify!($name), self.0)
            }
        }

        impl AsRef<str> for $name {
            fn as_ref(&self) -> &str {
                &self.0
            }
        }

        impl From<&str> for $name {
            fn from(id: &str) -> Self {
                Self(id.to_owned())
            }
        }

        impl From<String> for $name {
            fn from(id: String) -> Self {
                Self(id)
            }
        }

        impl From<$name> for String {
            fn from(id: $name) -> Self {
                id.0
            }
        }
    };
}

/// Also used for other string newtypes of this crate.
pub(crate) use string_id;

string_id!(
    /// A Matrix user ID such as `@alice:a.usir.test`.
    UserId
);

string_id!(
    /// A Matrix device ID.
    DeviceId
);

string_id!(
    /// A Matrix room ID such as `!abc:a.usir.test`.
    RoomId
);

string_id!(
    /// A Matrix event ID such as `$abc`.
    EventId
);

string_id!(
    /// A conversation in the archive: a channel of a community or a direct
    /// chat. Not every conversation is backed by its own room.
    ConversationId
);

string_id!(
    /// A message of a conversation in the archive. That of a direct chat stays
    /// the same on all three delivery paths (direct, relayed and through the
    /// server), so that the archive can merge them into one timeline: the
    /// sender generates it, as a lowercase hyphenated UUID version 7
    /// ([`MessageId::generate`]). That of a channel is its event ID
    /// ([`MessageId::of_event`]), except on the phone that sends it: there it
    /// has one of its own before the server has it, and keeps that.
    MessageId
);

string_id!(
    /// A file in the archive. The archive makes it up: nothing in it says what
    /// the file is or whose.
    FileId
);

string_id!(
    /// The key of a Megolm session, with which one device encrypts what it
    /// sends to a room for a while. Only that device can write a message that
    /// others decrypt with it, whoever handed it to them.
    RoomKeyId
);

impl UserId {
    /// The part before the colon without the leading `@`, if well-formed.
    pub fn localpart(&self) -> Option<&str> {
        self.0.strip_prefix('@')?.split_once(':').map(|(local, _)| local)
    }

    /// The server name after the first colon, if well-formed.
    pub fn server_name(&self) -> Option<&str> {
        self.0.split_once(':').map(|(_, server)| server)
    }
}

impl ConversationId {
    /// The direct chat in `room`.
    pub fn of_direct_chat(room: &RoomId) -> Self {
        Self(format!("dm/{room}"))
    }

    /// The channel of a community in `room`.
    pub fn of_channel(room: &RoomId) -> Self {
        Self(format!("channel/{room}"))
    }

    /// The room of a direct chat; `None` for any other conversation.
    pub fn room_of_direct_chat(&self) -> Option<RoomId> {
        self.0.strip_prefix("dm/").map(RoomId::new)
    }
}

impl MessageId {
    /// The message that is the event `event` of a channel. A message of
    /// somebody else has this ID on every phone and in every backup. A sender
    /// cannot choose it, so nobody can pass off a message as another one. To
    /// find one of the account's own as well there is
    /// [`Archive::message_of_event`](crate::Archive::message_of_event).
    pub fn of_event(event: &EventId) -> Self {
        Self(event.0.clone())
    }

    /// A new UUID version 7 for a message sent at `now`.
    ///
    /// The time keeps IDs of one sender roughly in sending order; the random
    /// part comes from `rng`, so tests with a seeded generator get
    /// reproducible IDs.
    pub fn generate(now: Timestamp, rng: &dyn Rng) -> Self {
        let mut random = [0u8; 10];
        rng.fill_bytes(&mut random);
        let millis = u64::try_from(now.as_millis()).unwrap_or(0);
        let uuid = uuid::Builder::from_unix_timestamp_millis(millis, &random).into_uuid();
        Self(uuid.hyphenated().to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fixed(u8);

    impl Rng for Fixed {
        fn fill_bytes(&self, dest: &mut [u8]) {
            dest.fill(self.0);
        }
    }

    #[test]
    fn user_id_parts() {
        let id = UserId::new("@alice:a.usir.test");
        assert_eq!(id.localpart(), Some("alice"));
        assert_eq!(id.server_name(), Some("a.usir.test"));
        assert_eq!(UserId::new("alice").localpart(), None);
    }

    #[test]
    fn ids_serialize_as_plain_strings() {
        let id = RoomId::new("!r:a.usir.test");
        assert_eq!(serde_json::to_string(&id).unwrap(), "\"!r:a.usir.test\"");
        assert_eq!(format!("{id}"), "!r:a.usir.test");
        assert_eq!(format!("{id:?}"), "RoomId(\"!r:a.usir.test\")");
    }

    /// They are in the archives and backup files of the users.
    #[test]
    fn conversations_and_messages_are_named_after_rooms_and_events() {
        let room = RoomId::new("!r:a.usir.test");
        let (chat, channel) = (ConversationId::of_direct_chat(&room), ConversationId::of_channel(&room));
        assert_eq!(
            (chat.as_str(), channel.as_str()),
            ("dm/!r:a.usir.test", "channel/!r:a.usir.test")
        );
        assert_eq!(
            (chat.room_of_direct_chat(), channel.room_of_direct_chat()),
            (Some(room), None)
        );
        assert_eq!(MessageId::of_event(&EventId::new("$abc")).as_str(), "$abc");
    }

    #[test]
    fn message_id_is_uuid_v7_in_time_order() {
        let early = MessageId::generate(Timestamp::from_millis(1_700_000_000_000), &Fixed(0xff));
        let late = MessageId::generate(Timestamp::from_millis(1_700_000_000_001), &Fixed(0));
        let parsed = uuid::Uuid::parse_str(early.as_str()).unwrap();
        assert_eq!(parsed.get_version_num(), 7);
        assert_eq!(early.as_str(), early.as_str().to_lowercase());
        assert!(early < late);
    }

    #[test]
    fn message_id_before_epoch_uses_zero() {
        let id = MessageId::generate(Timestamp::from_millis(-5), &Fixed(1));
        let parsed = uuid::Uuid::parse_str(id.as_str()).unwrap();
        let (secs, _) = parsed.get_timestamp().unwrap().to_unix();
        assert_eq!(secs, 0);
    }
}
