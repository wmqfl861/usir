// SPDX-License-Identifier: AGPL-3.0-only

//! What a phone notes about a message, beside what the sender wrote.

use serde_json::{Value, json};

use super::MessageRecord;
use crate::Timestamp;
use crate::matrix::TimelineGap;

/// The field of a message's content with the [`Marks`]. There is one for all
/// of them, also for those of later versions: a phone takes it out of what
/// comes in, whether or not it knows what it says.
pub(super) const FIELD: &str = "org.usir.local";

const SENT_AT: &str = "sent_at";
const STAMP: &str = "stamp";
const DOUBT: &str = "doubt";
const UNREADABLE: &str = "unreadable";
const SEALED: &str = "sealed";
const GAP: &str = "gap";
const UNPLACED: &str = "unplaced";
const DELETED_BY_OPERATOR: &str = "deleted_by_operator";

/// What a phone notes about a message ([`MessageRecord::marks`]). It stays
/// with the message, in backup files too, and never leaves the account's
/// phones otherwise.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Marks {
    /// When the message was sent, if that is not its place in the timeline.
    /// Always a time that has a date. See [`MessageRecord::sent_at`].
    pub sent_at: Option<Timestamp>,
    /// Which message of its sender's phone it is. A second one with the same
    /// stamp and the same content is a copy that a server made: only who has
    /// the room key can write a message, but whoever has seen it encrypted
    /// can send that around again.
    pub stamp: Option<String>,
    /// Why it is not certain who wrote the message; `None` when this phone
    /// checked that, and for a message that never was encrypted, where
    /// encryption is not to be expected.
    pub doubt: Option<Doubt>,
    /// Why there is nothing of what the message says.
    pub unreadable: Option<Unreadable>,
    /// The encrypted content of a message whose key is missing, which is all
    /// that it takes to read it later
    /// ([`crate::MatrixGateway::look_again`]).
    pub sealed: Option<Value>,
    /// It is no message, but stands for those that are missing in its place.
    pub gap: Option<TimelineGap>,
    /// The server has the message, which this account sent, but has not said
    /// yet where it is among the others: its place is only where this phone
    /// has put it, and nothing follows from that about what is before it.
    pub unplaced: bool,
    /// The operator of the community's server deleted it there. The word of a
    /// server alone takes nothing that is encrypted off a phone, so this one
    /// still has it.
    pub deleted_by_operator: bool,
}

/// Why it is not certain who wrote a message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Doubt {
    /// Its key did not come from the phone that wrote it, but from whoever
    /// handed over the history, or from the key backup. That is so with
    /// everything from before this phone was in the room.
    HandedOver,
    /// It came unencrypted into a room where everything is encrypted, so the
    /// server can have written it.
    NotEncrypted,
    /// No identity of the sender vouches for the phone that wrote it. Or its
    /// key came from somewhere else, although this phone was in the room when
    /// it was sent.
    UnknownDevice,
}

impl Doubt {
    const ALL: [Self; 3] = [Self::HandedOver, Self::NotEncrypted, Self::UnknownDevice];

    fn as_str(self) -> &'static str {
        match self {
            Self::HandedOver => "handed_over",
            Self::NotEncrypted => "not_encrypted",
            Self::UnknownDevice => "unknown_device",
        }
    }
}

/// Why this phone cannot read a message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unreadable {
    /// It has no key for it, which may still come.
    KeyMissing,
    /// It does not follow the format, or an archive cannot keep it.
    Damaged,
}

impl Unreadable {
    const ALL: [Self; 2] = [Self::KeyMissing, Self::Damaged];

    fn as_str(self) -> &'static str {
        match self {
            Self::KeyMissing => "key_missing",
            Self::Damaged => "damaged",
        }
    }
}

impl MessageRecord {
    /// What this phone has noted about it.
    pub fn marks(&self) -> Marks {
        let Some(marks) = self.content.get(FIELD) else {
            return Marks::default();
        };
        let text = |name| marks.get(name).and_then(Value::as_str);
        let sent_at = marks.get(SENT_AT).and_then(Value::as_i64);
        Marks {
            sent_at: sent_at.map(Timestamp::from_millis).filter(|time| time.has_date()),
            stamp: text(STAMP).map(str::to_owned),
            // What this version does not know is no reason to trust it.
            doubt: marks.get(DOUBT).map(|name| {
                let known = Doubt::ALL.into_iter().find(|doubt| name == doubt.as_str());
                known.unwrap_or(Doubt::UnknownDevice)
            }),
            unreadable: marks.get(UNREADABLE).map(|name| {
                let known = Unreadable::ALL.into_iter().find(|why| name == why.as_str());
                known.unwrap_or(Unreadable::Damaged)
            }),
            sealed: marks.get(SEALED).cloned(),
            gap: text(GAP).map(TimelineGap::new),
            unplaced: marks.get(UNPLACED) == Some(&Value::Bool(true)),
            deleted_by_operator: marks.get(DELETED_BY_OPERATOR) == Some(&Value::Bool(true)),
        }
    }

    /// Notes `marks` about it, and nothing else. `false`, and nothing
    /// changes, when the content is no object and has no room for them.
    #[must_use]
    pub fn set_marks(&mut self, marks: &Marks) -> bool {
        let Some(content) = self.content.as_object_mut() else {
            return false;
        };
        content.remove(FIELD);
        let Marks {
            sent_at,
            stamp,
            doubt,
            unreadable,
            sealed,
            gap,
            unplaced,
            deleted_by_operator,
        } = marks;
        let fields = [
            (SENT_AT, sent_at.map(|time| json!(time.as_millis()))),
            (STAMP, stamp.as_ref().map(|stamp| json!(stamp))),
            (DOUBT, doubt.map(|doubt| json!(doubt.as_str()))),
            (UNREADABLE, unreadable.map(|why| json!(why.as_str()))),
            (SEALED, sealed.clone()),
            (GAP, gap.as_ref().map(|gap| json!(gap))),
            (UNPLACED, unplaced.then(|| json!(true))),
            (DELETED_BY_OPERATOR, deleted_by_operator.then(|| json!(true))),
        ];
        let fields: serde_json::Map<String, Value> = fields
            .into_iter()
            .filter_map(|(name, value)| Some((name.to_owned(), value?)))
            .collect();
        if !fields.is_empty() {
            content.insert(FIELD.to_owned(), fields.into());
        }
        true
    }

    /// When it was sent, by the clock of whoever says so: the sender's phone
    /// in a direct chat, the sender's server in a channel, where it can be
    /// any time.
    pub fn sent_at(&self) -> Timestamp {
        self.marks().sent_at.unwrap_or(self.timestamp)
    }

    /// Whether nobody vouches for who wrote it: there is a [`Doubt`], or it is
    /// from an old backup ([`Self::is_from_old_backup`]).
    pub fn is_unproven(&self) -> bool {
        self.is_from_old_backup() || self.marks().doubt.is_some()
    }

    /// What takes the place of this message when a backup of the account has
    /// `copy` of it, under the ID of this one. `None` when this one stays.
    ///
    /// The copy is better when this phone cannot read the message or does not
    /// know who wrote it, and the phone that wrote the backup could and did.
    /// What that phone could not know yet is as this one says: that the
    /// message was taken back, the place of an own one, and that an operator
    /// deleted it.
    pub fn better_copy(&self, mut copy: MessageRecord) -> Option<MessageRecord> {
        let is_clear = |message: &Self| !message.is_unproven() && message.marks().unreadable.is_none();
        if is_clear(self) || !is_clear(&copy) {
            return None;
        }
        copy.id = self.id.clone();
        let (here, mut marks) = (self.marks(), copy.marks());
        if std::mem::take(&mut marks.unplaced) {
            // The server has told this phone where it is.
            copy.timestamp = self.timestamp;
            marks.sent_at = here.sent_at;
        }
        // It tells the message from what a server sends around again.
        marks.stamp = marks.stamp.or(here.stamp);
        marks.deleted_by_operator |= here.deleted_by_operator;
        let _ = copy.set_marks(&marks);
        if let Some(by) = self.recalled_by() {
            copy.recall(by);
        }
        Some(copy)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::super::RecalledBy;
    use super::*;
    use crate::{ConversationId, EventId, MessageId, UserId};

    fn message(content: Value) -> MessageRecord {
        MessageRecord {
            conversation: ConversationId::new("c"),
            id: MessageId::new("m"),
            sender: UserId::new("@a:s"),
            timestamp: Timestamp::from_millis(5),
            event_id: Some(EventId::new("$m")),
            content,
        }
    }

    fn all() -> Marks {
        Marks {
            sent_at: Some(Timestamp::from_millis(3)),
            stamp: Some("s".to_owned()),
            doubt: Some(Doubt::HandedOver),
            unreadable: Some(Unreadable::KeyMissing),
            sealed: Some(json!({ "session_id": "k" })),
            gap: Some(TimelineGap::new("g")),
            unplaced: true,
            deleted_by_operator: true,
        }
    }

    /// They are in the archives and backup files of the users.
    #[test]
    fn marks_go_into_the_content_and_out_again() {
        let said = json!({ "msgtype": "m.text", "body": "hi" });
        let mut marked = message(said.clone());
        assert_eq!((marked.marks(), marked.sent_at()), (Marks::default(), marked.timestamp));
        assert!(marked.set_marks(&all()));
        let mut content = said.clone();
        content["org.usir.local"] = json!({
            "sent_at": 3, "stamp": "s", "doubt": "handed_over", "unreadable": "key_missing",
            "sealed": { "session_id": "k" }, "gap": "g", "unplaced": true, "deleted_by_operator": true,
        });
        assert_eq!(marked.content, content);
        assert_eq!((marked.marks(), marked.sent_at()), (all(), Timestamp::from_millis(3)));

        for doubt in Doubt::ALL {
            let marks = Marks {
                doubt: Some(doubt),
                ..Marks::default()
            };
            assert!(marked.set_marks(&marks));
            assert_eq!(marked.marks(), marks, "and none of those from before");
        }
        for why in Unreadable::ALL {
            let marks = Marks {
                unreadable: Some(why),
                ..Marks::default()
            };
            assert!(marked.set_marks(&marks));
            assert_eq!(marked.marks(), marks);
        }
        assert!(marked.set_marks(&Marks::default()));
        assert_eq!(marked.content, said);

        let mut text = message(json!("hi"));
        assert!(!text.set_marks(&all()));
        assert_eq!((text.content.clone(), text.marks()), (json!("hi"), Marks::default()));
    }

    #[test]
    fn what_this_version_does_not_know_is_not_trusted() {
        for unknown in [json!("later"), json!(null), json!({ "why": 1 })] {
            let marks = message(json!({ "org.usir.local": { "doubt": unknown, "unreadable": unknown } })).marks();
            assert_eq!(
                (marks.doubt, marks.unreadable),
                (Some(Doubt::UnknownDevice), Some(Unreadable::Damaged))
            );
        }
        let odd = json!({ "sent_at": "3", "stamp": 1, "gap": 2, "unplaced": "true", "deleted_by_operator": 1 });
        let odd = message(json!({ "org.usir.local": odd }));
        assert_eq!(odd.marks(), Marks::default());
        let last = Timestamp::LAST_DATE;
        for (sent_at, shown) in [(last, last), (last + Duration::from_millis(1), odd.timestamp)] {
            let message = message(json!({ "org.usir.local": { "sent_at": sent_at } }));
            assert_eq!(message.sent_at(), shown, "a page can show every date, and nothing else");
        }
        assert_eq!(message(json!({ "org.usir.local": "doubt" })).marks(), Marks::default());
    }

    /// Whoever takes a message back leaves nothing of it, but where it is,
    /// what tells it from its copies, and whose it is said to be.
    #[test]
    fn a_recalled_message_keeps_its_place_its_stamp_and_the_doubt() {
        let mut recalled = message(json!({ "body": "a secret" }));
        assert!(recalled.set_marks(&all()));
        recalled.recall(RecalledBy::Admin);
        let kept = json!({ "sent_at": 3, "stamp": "s", "doubt": "handed_over", "unplaced": true });
        assert_eq!(
            recalled.content,
            json!({ "org.usir.recalled": "admin", "org.usir.local": kept })
        );
        assert_eq!(recalled.recalled_by(), Some(RecalledBy::Admin));
        assert!(recalled.mark_from_old_backup());
        assert_eq!(recalled.recalled_by(), Some(RecalledBy::Admin));
    }
}
