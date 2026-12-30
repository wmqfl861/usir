// SPDX-License-Identifier: AGPL-3.0-only

//! What a phone notes about a message, beside what the sender wrote.

use serde_json::{Value, json};

use super::{MessageRecord, RecalledBy};
use crate::matrix::TimelineGap;
use crate::{Timestamp, UserId};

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
const DELETED_BY: &str = "deleted_by";
const CLAIMED_BY: &str = "claimed_by";

/// How many accounts [`Marks::deleted_by`] and [`Marks::claimed_by`] each have
/// at most, so that nobody fills the archive with them.
const MOST_ACCOUNTS: usize = 10;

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
    /// Who else deleted it there, by the word of the server: accounts that may
    /// delete the messages of others, or might at the time. The message goes
    /// once one of them says so as well ([`Self::claimed_by`]).
    pub deleted_by: Vec<UserId>,
    /// Who says in an encrypted event that they deleted it, and may not as far
    /// as this phone could tell then. The message goes once the server says
    /// that one of them did ([`Self::deleted_by`]).
    pub claimed_by: Vec<UserId>,
}

impl Marks {
    /// Notes that the server says that `user` deleted the message
    /// ([`Self::deleted_by`]).
    pub fn note_deletion(&mut self, user: &UserId) {
        add(&mut self.deleted_by, user);
    }

    /// Notes that `user` says that they did ([`Self::claimed_by`]).
    pub fn note_claim(&mut self, user: &UserId) {
        add(&mut self.claimed_by, user);
    }

    /// Whether the server says so of somebody who says it themself.
    pub fn is_deletion_certain(&self) -> bool {
        self.deleted_by.iter().any(|user| self.claimed_by.contains(user))
    }
}

/// Adds `user` to `accounts`, where the first one goes when there are enough.
fn add(accounts: &mut Vec<UserId>, user: &UserId) {
    if accounts.contains(user) {
        return;
    }
    if accounts.len() >= MOST_ACCOUNTS {
        accounts.remove(0);
    }
    accounts.push(user.clone());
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
        let accounts = |name| {
            let all = marks.get(name).and_then(Value::as_array);
            let all = all.into_iter().flatten().filter_map(Value::as_str);
            all.take(MOST_ACCOUNTS).map(UserId::new).collect()
        };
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
            deleted_by: accounts(DELETED_BY),
            claimed_by: accounts(CLAIMED_BY),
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
            deleted_by,
            claimed_by,
        } = marks;
        let accounts = |all: &Vec<UserId>| (!all.is_empty()).then(|| json!(all));
        let fields = [
            (SENT_AT, sent_at.map(|time| json!(time.as_millis()))),
            (STAMP, stamp.as_ref().map(|stamp| json!(stamp))),
            (DOUBT, doubt.map(|doubt| json!(doubt.as_str()))),
            (UNREADABLE, unreadable.map(|why| json!(why.as_str()))),
            (SEALED, sealed.clone()),
            (GAP, gap.as_ref().map(|gap| json!(gap))),
            (UNPLACED, unplaced.then(|| json!(true))),
            (DELETED_BY_OPERATOR, deleted_by_operator.then(|| json!(true))),
            (DELETED_BY, accounts(deleted_by)),
            (CLAIMED_BY, accounts(claimed_by)),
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
    /// message was taken back, the place of an own one, and who deleted it.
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
        here.deleted_by.iter().for_each(|user| marks.note_deletion(user));
        here.claimed_by.iter().for_each(|user| marks.note_claim(user));
        let _ = copy.set_marks(&marks);
        let by_admin = marks.is_deletion_certain().then_some(RecalledBy::Admin);
        if let Some(by) = self.recalled_by().or(by_admin) {
            copy.recall(by);
        }
        Some(copy)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::{ConversationId, EventId, MessageId};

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
            deleted_by: vec![UserId::new("@b:s")],
            claimed_by: vec![UserId::new("@c:s"), UserId::new("@d:s")],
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
            "deleted_by": ["@b:s"], "claimed_by": ["@c:s", "@d:s"],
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
        // As it was when there was less to note.
        let old = message(json!({ "org.usir.local": { "stamp": "s", "deleted_by_operator": true } }));
        let expected = Marks {
            stamp: Some("s".to_owned()),
            deleted_by_operator: true,
            ..Marks::default()
        };
        assert_eq!(old.marks(), expected);
        let odd = json!({
            "sent_at": "3", "stamp": 1, "gap": 2, "unplaced": "true", "deleted_by_operator": 1,
            "deleted_by": "@b:s", "claimed_by": [7],
        });
        let odd = message(json!({ "org.usir.local": odd }));
        assert_eq!(odd.marks(), Marks::default());
        let last = Timestamp::LAST_DATE;
        for (sent_at, shown) in [(last, last), (last + Duration::from_millis(1), odd.timestamp)] {
            let message = message(json!({ "org.usir.local": { "sent_at": sent_at } }));
            assert_eq!(message.sent_at(), shown, "a page can show every date, and nothing else");
        }
        assert_eq!(message(json!({ "org.usir.local": "doubt" })).marks(), Marks::default());
    }

    /// It takes the word of the server and that of the account itself.
    #[test]
    fn a_deletion_is_certain_when_both_name_the_same_account() {
        let user = |n: usize| UserId::new(format!("@{n}:s"));
        let mut marks = Marks::default();
        for _ in 0..2 {
            marks.note_deletion(&user(0));
            marks.note_claim(&user(1));
        }
        assert_eq!((marks.deleted_by.len(), marks.claimed_by.len()), (1, 1));
        assert!(!marks.is_deletion_certain());
        marks.note_claim(&user(0));
        assert!(marks.is_deletion_certain());

        // Of many accounts it has those that came last.
        for n in 1..=MOST_ACCOUNTS {
            marks.note_deletion(&user(n));
            marks.note_claim(&user(n + 100));
        }
        assert_eq!(marks.deleted_by, (1..=MOST_ACCOUNTS).map(user).collect::<Vec<_>>());
        assert_eq!(marks.claimed_by.len(), MOST_ACCOUNTS);
        assert!(!marks.is_deletion_certain());
        let all: Vec<_> = (0..=MOST_ACCOUNTS).map(user).collect();
        let written = message(json!({ "org.usir.local": { "deleted_by": all } }));
        assert_eq!(written.marks().deleted_by, all[..MOST_ACCOUNTS]);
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
