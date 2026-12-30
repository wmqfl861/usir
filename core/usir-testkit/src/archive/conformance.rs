// SPDX-License-Identifier: AGPL-3.0-only

//! The archive conformance suite: [`MemoryArchive`](super::MemoryArchive)
//! and the SQLCipher archive must behave the same.
//!
//! Run it with [`archive_conformance_tests!`](crate::archive_conformance_tests)
//! and a harness that opens a new, empty archive for every case. A new case
//! is an `async fn` here plus its name in the macro.

mod files;

use std::sync::Arc;

use async_trait::async_trait;
use futures::StreamExt;
use serde_json::{Value, json};
use usir_types::archive::{
    ArchiveChange, ArchiveRow, ConversationKind, ConversationRecord, Doubt, Imported, Marks, MessageRecord, Mutation,
    RecalledBy, Unreadable, Window, codes, draft_record,
};
use usir_types::{Archive, ConversationId, ErrorKind, EventId, MessageId, Timestamp, UserId};

pub use self::files::*;

/// Opens archives for the suite.
#[async_trait]
pub trait ArchiveHarness: Send + Sync {
    /// A new, empty archive.
    async fn open(&self) -> Arc<dyn Archive>;
}

/// Turns every case of the archive conformance suite into a `#[test]`.
/// The argument is an expression that creates an [`ArchiveHarness`].
#[macro_export]
macro_rules! archive_conformance_tests {
    ($harness:expr) => {
        $crate::archive_conformance_tests!(@cases $harness;
            conversations_newest_first,
            insert_message_keeps_the_first,
            put_message_replaces,
            windows_are_oldest_first,
            messages_are_found_by_their_event,
            messages_are_found_by_their_stamp,
            commit_is_all_or_nothing,
            unread_counts,
            settings_and_records,
            changes_follow_commits,
            delete_conversation_removes_its_messages,
            only_registered_kinds_are_kept,
            what_would_not_come_back_is_refused,
            exports_go_on_from_any_row,
            exports_leave_out_what_stays_on_the_phone,
            imports_add_only_what_is_missing,
            imports_skip_what_does_not_belong,
            imports_know_a_message_by_its_event,
            imports_know_who_wrote_a_message,
            files_are_read_from_anywhere,
            files_belong_to_nothing_at_first,
            files_need_a_message,
            files_take_the_place_of_others,
            files_go_with_their_message,
            made_up_files_do_not_get_to_the_message_itself,
            files_of_a_message_in_doubt_stay_when_it_is_the_same,
            files_go_on_from_where_they_broke_off,
            files_are_cleared_by_their_role,
            files_have_notes,
            copies_go_the_oldest_first,
            files_take_space,
            files_change_their_message,
        );
    };
    (@cases $harness:expr; $($case:ident),* $(,)?) => {
        $(
            #[test]
            fn $case() {
                $crate::block_on(async {
                    let harness = $harness;
                    $crate::archive::conformance::$case(&harness).await;
                });
            }
        )*
    };
}

fn conversation(id: &str, last_activity: i64) -> ConversationRecord {
    ConversationRecord {
        id: ConversationId::new(id),
        kind: ConversationKind::Channel,
        room_id: None,
        last_activity: Timestamp::from_millis(last_activity),
        data: json!({ "name": id }),
    }
}

fn message(conversation: &str, id: &str, at: i64, body: &str) -> MessageRecord {
    MessageRecord {
        conversation: ConversationId::new(conversation),
        id: MessageId::new(id),
        sender: UserId::new("@alice:a.usir.test"),
        timestamp: Timestamp::from_millis(at),
        event_id: None,
        content: json!({ "body": body }),
    }
}

/// The message `id` that is the event `event` on the server.
fn event_message(conversation: &str, id: &str, at: i64, event: &str) -> MessageRecord {
    MessageRecord {
        event_id: Some(EventId::new(event)),
        ..message(conversation, id, at, id)
    }
}

fn ids(messages: &[MessageRecord]) -> Vec<&str> {
    messages.iter().map(|m| m.id.as_str()).collect()
}

fn record(module: &str, key: &str, value: u8) -> Mutation {
    Mutation::SetRecord {
        module: module.to_owned(),
        key: key.to_owned(),
        value: Some(vec![value]),
    }
}

fn setting(key: &str, value: Value) -> Mutation {
    Mutation::SetSetting {
        key: key.to_owned(),
        value: Some(value),
    }
}

/// Every row for a backup file, `limit` at a time.
async fn exported(archive: &dyn Archive, limit: usize) -> Vec<ArchiveRow> {
    let mut rows: Vec<ArchiveRow> = Vec::new();
    loop {
        let more = archive.export(rows.last(), limit).await.unwrap();
        assert!(more.len() <= limit);
        if more.is_empty() {
            return rows;
        }
        rows.extend(more);
    }
}

/// Conversations come newest activity first, then by ID.
pub async fn conversations_newest_first(harness: &dyn ArchiveHarness) {
    let archive = harness.open().await;
    archive
        .commit(vec![
            Mutation::PutConversation(conversation("b", 10)),
            Mutation::PutConversation(conversation("a", 10)),
            Mutation::PutConversation(conversation("c", 30)),
        ])
        .await
        .unwrap();
    let all = archive.conversations().await.unwrap();
    let order: Vec<_> = all.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(order, ["c", "a", "b"]);
    assert_eq!(
        archive.conversation(&ConversationId::new("a")).await.unwrap(),
        Some(conversation("a", 10))
    );
    assert_eq!(archive.conversation(&ConversationId::new("x")).await.unwrap(), None);
}

/// A message that arrives twice, for example directly and through the
/// server, is kept once, as it first arrived.
pub async fn insert_message_keeps_the_first(harness: &dyn ArchiveHarness) {
    let archive = harness.open().await;
    archive
        .commit(vec![Mutation::PutConversation(conversation("c", 1))])
        .await
        .unwrap();
    let first = archive
        .commit(vec![Mutation::InsertMessage(message("c", "m1", 5, "direct"))])
        .await
        .unwrap();
    assert_eq!(first.len(), 1);
    let second = archive
        .commit(vec![Mutation::InsertMessage(message("c", "m1", 6, "server"))])
        .await
        .unwrap();
    assert!(second.is_empty(), "{second:?}");
    let all = archive
        .messages(&ConversationId::new("c"), Window::Latest { limit: 10 })
        .await
        .unwrap();
    assert_eq!(all, [message("c", "m1", 5, "direct")]);
}

/// `PutMessage` replaces a message and may move it in the timeline.
pub async fn put_message_replaces(harness: &dyn ArchiveHarness) {
    let archive = harness.open().await;
    archive
        .commit(vec![
            Mutation::PutConversation(conversation("c", 1)),
            Mutation::PutMessage(message("c", "m1", 5, "v1")),
            Mutation::PutMessage(message("c", "m2", 6, "other")),
        ])
        .await
        .unwrap();
    let changes = archive
        .commit(vec![Mutation::PutMessage(message("c", "m1", 7, "v2"))])
        .await
        .unwrap();
    assert_eq!(
        changes,
        [ArchiveChange::MessageUpdated {
            conversation: ConversationId::new("c"),
            id: MessageId::new("m1")
        }]
    );
    let unchanged = archive
        .commit(vec![Mutation::PutMessage(message("c", "m1", 7, "v2"))])
        .await
        .unwrap();
    assert!(unchanged.is_empty());
    let all = archive
        .messages(&ConversationId::new("c"), Window::Latest { limit: 10 })
        .await
        .unwrap();
    assert_eq!(ids(&all), ["m2", "m1"]);
    let one = archive
        .message(&ConversationId::new("c"), &MessageId::new("m1"))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(one.content, json!({ "body": "v2" }));
}

/// Windows are ordered by time, then by ID, and returned oldest first.
pub async fn windows_are_oldest_first(harness: &dyn ArchiveHarness) {
    let archive = harness.open().await;
    let c = ConversationId::new("c");
    let mut mutations = vec![Mutation::PutConversation(conversation("c", 1))];
    // m3 and m4 share a time: the ID decides.
    for (id, at) in [("m5", 50), ("m1", 10), ("m4", 30), ("m3", 30), ("m2", 20)] {
        mutations.push(Mutation::InsertMessage(message("c", id, at, id)));
    }
    archive.commit(mutations).await.unwrap();

    let latest = archive.messages(&c, Window::Latest { limit: 3 }).await.unwrap();
    assert_eq!(ids(&latest), ["m3", "m4", "m5"]);
    let before = archive
        .messages(
            &c,
            Window::Before {
                anchor: MessageId::new("m3"),
                limit: 5,
            },
        )
        .await
        .unwrap();
    assert_eq!(ids(&before), ["m1", "m2"]);
    let after = archive
        .messages(
            &c,
            Window::After {
                anchor: MessageId::new("m2"),
                limit: 2,
            },
        )
        .await
        .unwrap();
    assert_eq!(ids(&after), ["m3", "m4"]);
    let everything = archive.messages(&c, Window::Latest { limit: 100 }).await.unwrap();
    assert_eq!(ids(&everything), ["m1", "m2", "m3", "m4", "m5"]);
    let all = ["m1", "m2", "m3", "m4", "m5"];
    let later: [(i64, usize, &[&str]); 7] = [
        (0, 9, &all),
        (0, 2, &all[..2]),
        (20, 9, &all[2..]),
        (29, 1, &all[2..3]),
        (30, 9, &all[4..]),
        (50, 9, &[]),
        (i64::MAX, 9, &[]),
    ];
    for (position, limit, expected) in later {
        let position = Timestamp::from_millis(position);
        let since = archive.messages(&c, Window::Since { position, limit }).await.unwrap();
        assert_eq!(ids(&since), expected, "{limit} since {position:?}");
    }

    let missing = archive
        .messages(
            &c,
            Window::Before {
                anchor: MessageId::new("nope"),
                limit: 5,
            },
        )
        .await;
    assert_eq!(missing.unwrap_err().kind, ErrorKind::NotFound);
    let no_conversation = archive
        .messages(&ConversationId::new("x"), Window::Latest { limit: 1 })
        .await;
    assert_eq!(no_conversation.unwrap_err().kind, ErrorKind::NotFound);
}

/// A message is found by its event, whether that is its ID, as with those of
/// others, or not, as with one that had its ID before it was sent.
pub async fn messages_are_found_by_their_event(harness: &dyn ArchiveHarness) {
    let archive = harness.open().await;
    let find = async |conversation: &str, event: &str| {
        let conversation = ConversationId::new(conversation);
        archive
            .message_of_event(&conversation, &EventId::new(event))
            .await
            .unwrap()
    };
    let (theirs, own) = (event_message("a", "$1", 1, "$1"), event_message("a", "own", 2, "$2"));
    let waiting = message("a", "waiting", 3, "not sent yet");
    archive
        .commit(vec![
            Mutation::PutConversation(conversation("a", 1)),
            Mutation::PutConversation(conversation("b", 1)),
            Mutation::InsertMessage(theirs.clone()),
            Mutation::InsertMessage(own.clone()),
            Mutation::InsertMessage(waiting.clone()),
        ])
        .await
        .unwrap();
    assert_eq!(find("a", "$1").await, Some(theirs));
    assert_eq!(find("a", "$2").await, Some(own));
    for (conversation, event) in [("a", "$3"), ("a", "own"), ("b", "$1"), ("b", "$2"), ("c", "$1")] {
        assert_eq!(find(conversation, event).await, None, "{event} in {conversation}");
    }

    // The server has it now, at another place in the timeline.
    let sent = event_message("a", "waiting", 5, "$3");
    archive.commit(vec![Mutation::PutMessage(sent.clone())]).await.unwrap();
    assert_eq!(find("a", "$3").await, Some(sent));
    let gone = Mutation::DeleteMessage {
        conversation: ConversationId::new("a"),
        id: MessageId::new("waiting"),
    };
    archive.commit(vec![gone]).await.unwrap();
    assert_eq!(find("a", "$3").await, None);
}

/// Every message with a stamp is found by it, in the order of the timeline.
pub async fn messages_are_found_by_their_stamp(harness: &dyn ArchiveHarness) {
    let archive = harness.open().await;
    let find = async |conversation: &str, stamp: &str| {
        let conversation = ConversationId::new(conversation);
        let found = archive.messages_stamped(&conversation, stamp).await.unwrap();
        found.iter().map(|m| m.id.to_string()).collect::<Vec<_>>()
    };
    let stamped = |conversation: &str, id: &str, at: i64, stamp: &str| {
        let mut message = message(conversation, id, at, id);
        let marks = Marks {
            stamp: Some(stamp.to_owned()),
            ..Marks::default()
        };
        assert!(message.set_marks(&marks));
        message
    };
    let mut odd = message("a", "odd", 1, "");
    odd.content = json!(["one", { "stamp": "one" }]);
    let mut commit = vec![
        Mutation::PutConversation(conversation("a", 1)),
        Mutation::PutConversation(conversation("b", 1)),
        Mutation::InsertMessage(message("a", "plain", 1, "one")),
        Mutation::InsertMessage(odd),
    ];
    let marked = [
        stamped("a", "2", 5, "one"),
        stamped("a", "1", 9, "one"),
        stamped("a", "3", 2, "one"),
        stamped("a", "4", 3, "two"),
        stamped("b", "5", 3, "one"),
    ];
    commit.extend(marked.map(Mutation::InsertMessage));
    archive.commit(commit).await.unwrap();
    assert_eq!(find("a", "one").await, ["3", "2", "1"]);
    assert_eq!(find("a", "two").await, ["4"]);
    assert_eq!(find("b", "one").await, ["5"]);
    assert_eq!(find("b", "two").await, [""; 0]);
    assert_eq!(find("c", "one").await, [""; 0]);

    // It goes by what the message says now.
    let changed = vec![
        Mutation::PutMessage(stamped("a", "2", 5, "two")),
        Mutation::PutMessage(message("a", "4", 3, "without one")),
    ];
    archive.commit(changed).await.unwrap();
    assert_eq!(find("a", "one").await, ["3", "1"]);
    assert_eq!(find("a", "two").await, ["2"]);
}

/// A commit that fails part-way changes nothing and notifies nobody.
pub async fn commit_is_all_or_nothing(harness: &dyn ArchiveHarness) {
    let archive = harness.open().await;
    let mut changes = archive.changes();
    let result = archive
        .commit(vec![
            Mutation::PutConversation(conversation("c", 1)),
            Mutation::InsertMessage(message("c", "m1", 1, "kept?")),
            Mutation::InsertMessage(message("missing", "m2", 1, "fails")),
        ])
        .await;
    assert_eq!(result.unwrap_err().kind, ErrorKind::NotFound);
    assert!(archive.conversations().await.unwrap().is_empty());

    archive
        .commit(vec![Mutation::PutConversation(conversation("d", 1))])
        .await
        .unwrap();
    let first = changes.next().await.unwrap();
    assert_eq!(
        first,
        [ArchiveChange::ConversationPut {
            id: ConversationId::new("d")
        }]
    );
}

/// Unread counts per conversation and in total.
pub async fn unread_counts(harness: &dyn ArchiveHarness) {
    let archive = harness.open().await;
    let (a, b) = (ConversationId::new("a"), ConversationId::new("b"));
    archive
        .commit(vec![
            Mutation::PutConversation(conversation("a", 1)),
            Mutation::PutConversation(conversation("b", 1)),
            Mutation::SetUnread {
                conversation: a.clone(),
                count: 3,
            },
            Mutation::SetUnread {
                conversation: b.clone(),
                count: 4,
            },
        ])
        .await
        .unwrap();
    assert_eq!(archive.unread(&a).await.unwrap(), 3);
    assert_eq!(archive.total_unread().await.unwrap(), 7);
    assert_eq!(archive.unread(&ConversationId::new("x")).await.unwrap(), 0);

    let same = archive
        .commit(vec![Mutation::SetUnread {
            conversation: a.clone(),
            count: 3,
        }])
        .await
        .unwrap();
    assert!(same.is_empty());
    let missing = archive
        .commit(vec![Mutation::SetUnread {
            conversation: ConversationId::new("x"),
            count: 1,
        }])
        .await;
    assert_eq!(missing.unwrap_err().kind, ErrorKind::NotFound);
}

/// Settings hold JSON; records hold bytes per module, listed by prefix.
pub async fn settings_and_records(harness: &dyn ArchiveHarness) {
    let archive = harness.open().await;
    let changes = archive
        .commit(vec![
            Mutation::SetSetting {
                key: "privacy.never_use_server".into(),
                value: Some(json!(true)),
            },
            record("dm", "known/!r1", 1),
            record("dm", "known/!r2", 2),
            record("dm", "later/", 3),
            record("identity", "root/!r1", 4),
        ])
        .await
        .unwrap();
    assert_eq!(changes.len(), 5);
    assert_eq!(
        archive.setting("privacy.never_use_server").await.unwrap(),
        Some(json!(true))
    );
    assert_eq!(archive.record("dm", "known/!r1").await.unwrap(), Some(vec![1]));
    assert_eq!(
        archive.records("dm", "known/").await.unwrap(),
        [("known/!r1".to_owned(), vec![1]), ("known/!r2".to_owned(), vec![2])]
    );
    assert_eq!(archive.records("dm", "").await.unwrap().len(), 3);
    assert!(archive.records("none", "").await.unwrap().is_empty());

    let removed = archive
        .commit(vec![
            Mutation::SetSetting {
                key: "privacy.never_use_server".into(),
                value: None,
            },
            Mutation::SetRecord {
                module: "dm".into(),
                key: "later/".into(),
                value: None,
            },
            Mutation::SetRecord {
                module: "dm".into(),
                key: "never-set".into(),
                value: None,
            },
        ])
        .await
        .unwrap();
    assert_eq!(
        removed,
        [
            ArchiveChange::SettingChanged {
                key: "privacy.never_use_server".into()
            },
            ArchiveChange::RecordChanged {
                module: "dm".into(),
                key: "later/".into()
            },
        ]
    );
    assert_eq!(archive.setting("privacy.never_use_server").await.unwrap(), None);
    assert_eq!(archive.record("identity", "root/!r1").await.unwrap(), Some(vec![4]));
}

/// Every subscriber gets the changes of each commit as one list, in order;
/// commits that change nothing are not sent.
pub async fn changes_follow_commits(harness: &dyn ArchiveHarness) {
    let archive = harness.open().await;
    let mut first = archive.changes();
    let mut second = archive.changes();
    let c = ConversationId::new("c");
    archive
        .commit(vec![
            Mutation::PutConversation(conversation("c", 1)),
            Mutation::InsertMessage(message("c", "m1", 1, "hi")),
            Mutation::SetUnread {
                conversation: c.clone(),
                count: 1,
            },
        ])
        .await
        .unwrap();
    archive
        .commit(vec![Mutation::SetUnread {
            conversation: c.clone(),
            count: 1,
        }])
        .await
        .unwrap();
    archive
        .commit(vec![Mutation::DeleteMessage {
            conversation: c.clone(),
            id: MessageId::new("m1"),
        }])
        .await
        .unwrap();

    let expected_first = vec![
        ArchiveChange::ConversationPut { id: c.clone() },
        ArchiveChange::MessageAdded {
            conversation: c.clone(),
            id: MessageId::new("m1"),
        },
        ArchiveChange::UnreadChanged {
            conversation: c.clone(),
            count: 1,
        },
    ];
    let expected_second = vec![ArchiveChange::MessageDeleted {
        conversation: c.clone(),
        id: MessageId::new("m1"),
    }];
    for subscription in [&mut first, &mut second] {
        assert_eq!(subscription.next().await.unwrap(), expected_first);
        assert_eq!(subscription.next().await.unwrap(), expected_second);
    }
}

/// Deleting a conversation removes its messages, its unread count and what the
/// user has begun to write there.
pub async fn delete_conversation_removes_its_messages(harness: &dyn ArchiveHarness) {
    let archive = harness.open().await;
    let c = ConversationId::new("c");
    let (module, draft) = draft_record(&c);
    let (_, other) = draft_record(&ConversationId::new("c2"));
    archive
        .commit(vec![
            Mutation::PutConversation(conversation("c", 1)),
            Mutation::InsertMessage(message("c", "m1", 1, "hi")),
            Mutation::SetUnread {
                conversation: c.clone(),
                count: 2,
            },
            record(module, &draft, 1),
            record(module, &other, 1),
        ])
        .await
        .unwrap();
    let changes = archive
        .commit(vec![Mutation::DeleteConversation(c.clone())])
        .await
        .unwrap();
    let no_draft = |key: &str| ArchiveChange::RecordChanged {
        module: module.to_owned(),
        key: key.to_owned(),
    };
    assert_eq!(
        changes,
        [no_draft(&draft), ArchiveChange::ConversationDeleted { id: c.clone() }]
    );
    assert_eq!(archive.message(&c, &MessageId::new("m1")).await.unwrap(), None);
    assert_eq!(archive.total_unread().await.unwrap(), 0);
    let drafts = archive.records(module, "").await.unwrap();
    assert_eq!(drafts, [(other.clone(), vec![1])]);
    // It can have a draft before there is anything else of it.
    let gone = Mutation::DeleteConversation(ConversationId::new("c2"));
    assert_eq!(archive.commit(vec![gone]).await.unwrap(), [no_draft(&other)]);

    // Put back, it starts empty.
    archive
        .commit(vec![Mutation::PutConversation(conversation("c", 2))])
        .await
        .unwrap();
    assert!(
        archive
            .messages(&c, Window::Latest { limit: 10 })
            .await
            .unwrap()
            .is_empty()
    );
    let again = archive
        .commit(vec![Mutation::DeleteConversation(ConversationId::new("never"))])
        .await
        .unwrap();
    assert!(again.is_empty());
}

/// A setting or a record needs a row in the tables of `usir_types::archive`,
/// which say whether a backup file takes it along. One that is there from
/// before can still be removed.
pub async fn only_registered_kinds_are_kept(harness: &dyn ArchiveHarness) {
    let archive = harness.open().await;
    for refused in [
        setting("no_such.setting", json!(1)),
        record("dm", "no_such/!r1", 1),
        record("no_such", "known/!r1", 1),
    ] {
        let good = setting("privacy.test", json!(1));
        let err = archive.commit(vec![good, refused]).await.unwrap_err();
        assert_eq!(err.kind, ErrorKind::InvalidInput);
    }
    assert_eq!(archive.setting("privacy.test").await.unwrap(), None, "all or nothing");
    let removed = archive
        .commit(vec![
            Mutation::SetSetting {
                key: "no_such.setting".into(),
                value: None,
            },
            Mutation::SetRecord {
                module: "no_such".into(),
                key: "x".into(),
                value: None,
            },
        ])
        .await;
    assert!(removed.unwrap().is_empty());
}

/// `levels` lists, one in the other.
fn nested(levels: usize) -> Value {
    (0..levels).fold(json!(1), |inner, _| json!([inner]))
}

/// Somebody can send a message that JSON readers take in and never read
/// again (nested deeper than they go). It is refused, rather than taking the
/// window that it is in with it.
pub async fn what_would_not_come_back_is_refused(harness: &dyn ArchiveHarness) {
    let archive = harness.open().await;
    let c = ConversationId::new("c");
    archive
        .commit(vec![
            Mutation::PutConversation(conversation("c", 1)),
            Mutation::InsertMessage(message("c", "m1", 1, "before")),
        ])
        .await
        .unwrap();
    let mut deep_message = message("c", "m2", 2, "");
    deep_message.content = json!({ "body": "hello", "x": nested(180) });
    let mut deep_conversation = conversation("d", 1);
    deep_conversation.data = nested(128);
    for refused in [
        Mutation::InsertMessage(deep_message.clone()),
        Mutation::PutMessage(deep_message),
        Mutation::PutConversation(deep_conversation),
        setting("privacy.test", nested(128)),
    ] {
        let after = Mutation::InsertMessage(message("c", "m3", 3, "after"));
        let err = archive.commit(vec![after, refused]).await.unwrap_err();
        assert_eq!(
            (err.kind, err.code.as_str()),
            (ErrorKind::InvalidInput, codes::NOT_STORABLE)
        );
    }
    let latest = archive.messages(&c, Window::Latest { limit: 10 }).await.unwrap();
    assert_eq!(ids(&latest), ["m1"]);
    let mut as_deep_as_it_goes = message("c", "m4", 4, "");
    as_deep_as_it_goes.content = nested(127);
    let kept = archive
        .commit(vec![Mutation::InsertMessage(as_deep_as_it_goes.clone())])
        .await;
    assert_eq!(kept.unwrap().len(), 1);
    let latest = archive.messages(&c, Window::Latest { limit: 1 }).await.unwrap();
    assert_eq!(latest, [as_deep_as_it_goes]);
}

/// Fills `archive` with a few rows of everything, and answers with the rows
/// of its backup file.
async fn filled(archive: &dyn Archive) -> Vec<ArchiveRow> {
    let direct = ConversationRecord {
        kind: ConversationKind::Direct,
        room_id: Some(usir_types::RoomId::new("!r:a.usir.test")),
        ..conversation("b", 7)
    };
    let mut with_event = message("b", "m2", 5, "second");
    with_event.event_id = Some(usir_types::EventId::new("$e"));
    let (id, count) = (ConversationId::new("b"), 2);
    archive
        .commit(vec![
            setting("privacy.b", json!({ "x": [1.5, null] })),
            setting("privacy.a", json!(true)),
            setting("device.a", json!("stays")),
            record("identity", "root/@z", 1),
            record("identity", "record_key/@z", 2),
            record("dm", "known/!r", 3),
            record("community", "space/!s", 4),
            // The newer activity comes first in the list, not in the file.
            Mutation::PutConversation(conversation("c", 9)),
            Mutation::PutConversation(direct.clone()),
            Mutation::PutConversation(conversation("a", 8)),
            Mutation::InsertMessage(with_event.clone()),
            Mutation::InsertMessage(message("b", "m3", 5, "third")),
            Mutation::InsertMessage(message("b", "m9", 4, "first")),
            Mutation::InsertMessage(message("c", "m1", 1, "other")),
            Mutation::SetUnread {
                conversation: id.clone(),
                count,
            },
        ])
        .await
        .unwrap();
    let kept = |module: &str, key: &str, value: u8| ArchiveRow::Record {
        module: module.to_owned(),
        key: key.to_owned(),
        value: vec![value],
    };
    let set = |key: &str, value: Value| ArchiveRow::Setting {
        key: key.to_owned(),
        value,
    };
    vec![
        set("privacy.a", json!(true)),
        set("privacy.b", json!({ "x": [1.5, null] })),
        kept("community", "space/!s", 4),
        kept("dm", "known/!r", 3),
        kept("identity", "root/@z", 1),
        ArchiveRow::Conversation(conversation("a", 8)),
        ArchiveRow::Conversation(direct),
        ArchiveRow::Unread {
            conversation: id,
            count,
        },
        ArchiveRow::Message(message("b", "m9", 4, "first")),
        ArchiveRow::Message(with_event),
        ArchiveRow::Message(message("b", "m3", 5, "third")),
        ArchiveRow::Conversation(conversation("c", 9)),
        ArchiveRow::Message(message("c", "m1", 1, "other")),
    ]
}

/// The rows of a backup file come in their order however many are asked for
/// at once, and also go on from a row that is gone by then.
pub async fn exports_go_on_from_any_row(harness: &dyn ArchiveHarness) {
    let archive = harness.open().await;
    assert!(exported(archive.as_ref(), 10).await.is_empty());
    let rows = filled(archive.as_ref()).await;
    for limit in [1, 2, 3, 7, 100, usize::MAX] {
        assert_eq!(exported(archive.as_ref(), limit).await, rows, "{limit} at a time");
    }
    assert!(archive.export(None, 0).await.unwrap().is_empty());

    let message = rows
        .iter()
        .position(|row| matches!(row, ArchiveRow::Message(m) if m.id.as_str() == "m2"));
    let message = message.expect("the message");
    let (b, m2) = (ConversationId::new("b"), MessageId::new("m2"));
    let gone = Mutation::DeleteMessage {
        conversation: b.clone(),
        id: m2,
    };
    archive.commit(vec![gone]).await.unwrap();
    let rest = archive.export(Some(&rows[message]), 100).await.unwrap();
    assert_eq!(rest, rows[message + 1..]);
    archive.commit(vec![Mutation::DeleteConversation(b)]).await.unwrap();
    let rest = archive.export(Some(&rows[message]), 100).await.unwrap();
    assert_eq!(rest, rows[message + 2..], "goes on with the next conversation");
}

/// A backup file leaves out what the tables say stays on this phone, and
/// there is nothing in it that cannot be taken in again.
pub async fn exports_leave_out_what_stays_on_the_phone(harness: &dyn ArchiveHarness) {
    let archive = harness.open().await;
    archive
        .commit(vec![
            setting("device.a", json!(1)),
            record("identity", "declaration", 1),
            record("identity", "check/@z", 1),
            record("community", "device/!s", 1),
        ])
        .await
        .unwrap();
    assert!(exported(archive.as_ref(), 10).await.is_empty());
    let rows = filled(archive.as_ref()).await;
    assert_eq!(exported(archive.as_ref(), 10).await, rows);
    assert!(rows.iter().all(ArchiveRow::is_carried));

    let other = harness.open().await;
    let mut changes = other.changes();
    let imported = other.import(rows.clone()).await.unwrap();
    let added = rows.len() as u64;
    assert_eq!(imported, Imported { added, skipped: 0 });
    assert_eq!(exported(other.as_ref(), 10).await, rows, "a copy");
    let changes = changes.next().await.unwrap();
    assert_eq!(changes.len(), rows.len());
    assert_eq!(
        changes[0],
        ArchiveChange::SettingChanged {
            key: "privacy.a".into()
        }
    );
    let list: Vec<_> = other.conversations().await.unwrap();
    assert_eq!(list.len(), 3);
    assert_eq!(other.unread(&ConversationId::new("b")).await.unwrap(), 2);
}

/// What the phone has stays as it is; a backup only adds to it, once.
pub async fn imports_add_only_what_is_missing(harness: &dyn ArchiveHarness) {
    let old = harness.open().await;
    let rows = filled(old.as_ref()).await;

    let phone = harness.open().await;
    let b = ConversationId::new("b");
    phone
        .commit(vec![
            setting("privacy.a", json!(false)),
            record("dm", "known/!r", 30),
            Mutation::PutConversation(conversation("b", 100)),
            Mutation::InsertMessage(message("b", "m3", 50, "as it came here")),
            // Read here since: the old count does not come back.
            Mutation::PutConversation(conversation("a", 100)),
        ])
        .await
        .unwrap();
    // All but the setting, the record, two conversations, one message and
    // the unread count.
    let added = rows.len() as u64 - 6;
    let imported = phone.import(rows.clone()).await.unwrap();
    assert_eq!(imported, Imported { added, skipped: 0 });
    assert_eq!(phone.setting("privacy.a").await.unwrap(), Some(json!(false)));
    assert_eq!(phone.record("dm", "known/!r").await.unwrap(), Some(vec![30]));
    assert_eq!(phone.conversation(&b).await.unwrap(), Some(conversation("b", 100)));
    assert_eq!(phone.unread(&b).await.unwrap(), 0);
    let messages = phone.messages(&b, Window::Latest { limit: 10 }).await.unwrap();
    assert_eq!(ids(&messages), ["m9", "m2", "m3"]);
    assert_eq!(messages[2], message("b", "m3", 50, "as it came here"));

    let before = exported(phone.as_ref(), 10).await;
    let again = phone.import(rows).await.unwrap();
    assert_eq!(again, Imported::default(), "the second time adds nothing");
    assert_eq!(exported(phone.as_ref(), 10).await, before);
}

/// A row that a backup file has no business to bring is left out and
/// counted, and takes nothing else with it.
pub async fn imports_skip_what_does_not_belong(harness: &dyn ArchiveHarness) {
    let archive = harness.open().await;
    let set = |key: &str, value: Value| ArchiveRow::Setting {
        key: key.to_owned(),
        value,
    };
    let kept = |module: &str, key: &str| ArchiveRow::Record {
        module: module.to_owned(),
        key: key.to_owned(),
        value: vec![1],
    };
    let mut deep = message("c", "m2", 2, "");
    deep.content = nested(128);
    let bad = vec![
        set("no_such.setting", json!(1)),
        set("device.a", json!(1)),
        set("privacy.deep", nested(128)),
        kept("no_such", "x"),
        kept("dm", "no_such/x"),
        // It comes from secret storage alone, never from a file.
        kept("identity", "record_key/@z"),
        ArchiveRow::Message(message("missing", "m1", 1, "nowhere to go")),
        ArchiveRow::Unread {
            conversation: ConversationId::new("missing"),
            count: 1,
        },
        ArchiveRow::Message(deep),
    ];
    let skipped = bad.len() as u64;
    let mut rows = vec![ArchiveRow::Conversation(conversation("c", 1))];
    rows.extend(bad);
    rows.push(ArchiveRow::Message(message("c", "m1", 1, "good")));
    let imported = archive.import(rows).await.unwrap();
    assert_eq!(imported, Imported { added: 2, skipped });
    assert_eq!(exported(archive.as_ref(), 10).await.len(), 2);
    assert_eq!(archive.setting("device.a").await.unwrap(), None);
    assert_eq!(archive.records("identity", "").await.unwrap(), []);
}

/// A message of a channel that the archive has under another ID is not taken
/// in once more: this account sent it, and one of the two phones had it from
/// the server.
pub async fn imports_know_a_message_by_its_event(harness: &dyn ArchiveHarness) {
    let direct = ConversationRecord {
        kind: ConversationKind::Direct,
        ..conversation("direct", 1)
    };
    for (there, comes) in [("$1", "own"), ("own", "$1")] {
        let archive = harness.open().await;
        archive
            .commit(vec![
                Mutation::PutConversation(conversation("a", 1)),
                Mutation::PutConversation(conversation("b", 1)),
                Mutation::PutConversation(direct.clone()),
                Mutation::InsertMessage(event_message("a", there, 1, "$1")),
                Mutation::InsertMessage(event_message("direct", there, 1, "$1")),
            ])
            .await
            .unwrap();
        let rows = vec![
            ArchiveRow::Message(event_message("a", comes, 2, "$1")),
            ArchiveRow::Message(event_message("a", "another", 2, "$2")),
            ArchiveRow::Message(event_message("b", comes, 2, "$1")),
            ArchiveRow::Message(event_message("direct", comes, 2, "$1")),
        ];
        let done = archive.import(rows).await.unwrap();
        assert_eq!(done, Imported { added: 3, skipped: 0 });
        let of = async |conversation: &str| {
            let latest = Window::Latest { limit: 9 };
            archive
                .messages(&ConversationId::new(conversation), latest)
                .await
                .unwrap()
        };
        assert_eq!(ids(&of("a").await), [there, "another"]);
        assert_eq!(ids(&of("b").await), [comes]);
        // There the IDs are the same on both, and the server, which says what
        // the events are, takes nothing away.
        assert_eq!(ids(&of("direct").await), [there, comes]);
    }
}

/// What the server gave this phone before the backup came, without anybody to
/// say who wrote it, gives way to the copy of the backup, under the ID that it
/// has here. Everything else stays.
pub async fn imports_know_who_wrote_a_message(harness: &dyn ArchiveHarness) {
    let with = |mut message: MessageRecord, marks: Marks| {
        assert!(message.set_marks(&marks));
        message
    };
    let handed_over = |message| {
        let doubt = Some(Doubt::HandedOver);
        with(
            message,
            Marks {
                doubt,
                ..Marks::default()
            },
        )
    };
    let sealed = |message| {
        let unreadable = Some(Unreadable::KeyMissing);
        with(
            message,
            Marks {
                unreadable,
                ..Marks::default()
            },
        )
    };
    let from_old_backup = |mut message: MessageRecord| {
        assert!(message.mark_from_old_backup());
        message
    };
    let taken_back = |mut message: MessageRecord| {
        message.recall(RecalledBy::Sender);
        message
    };
    for kind in [ConversationKind::Channel, ConversationKind::Direct] {
        let archive = harness.open().await;
        let here = |id| message("a", id, 5, "here");
        let comes = |id| message("a", id, 4, "in the backup");
        let better = |here, comes: MessageRecord| (here, comes.clone(), comes);
        let no_better = |here: MessageRecord, comes| (here.clone(), comes, here);
        let all = [
            better(handed_over(here("1")), comes("1")),
            better(from_old_backup(here("2")), comes("2")),
            better(sealed(here("3")), comes("3")),
            better(handed_over(here("4")), taken_back(comes("4"))),
            better(taken_back(handed_over(here("5"))), taken_back(comes("5"))),
            // It stays taken back.
            (taken_back(handed_over(here("6"))), comes("6"), taken_back(comes("6"))),
            no_better(here("7"), comes("7")),
            no_better(taken_back(here("8")), comes("8")),
            no_better(handed_over(here("9")), handed_over(comes("9"))),
            no_better(handed_over(here("a")), from_old_backup(comes("a"))),
            no_better(sealed(here("b")), sealed(comes("b"))),
        ];
        let a = conversation("a", 1);
        let mut mutations = vec![Mutation::PutConversation(ConversationRecord { kind, ..a })];
        mutations.extend(all.iter().map(|(here, ..)| Mutation::InsertMessage(here.clone())));
        archive.commit(mutations).await.unwrap();

        let mut changes = archive.changes();
        let rows: Vec<_> = all
            .iter()
            .map(|(_, comes, _)| ArchiveRow::Message(comes.clone()))
            .collect();
        assert_eq!(
            archive.import(rows.clone()).await.unwrap(),
            Imported { added: 6, skipped: 0 }
        );
        let (id, latest) = (ConversationId::new("a"), Window::Latest { limit: 99 });
        let mut now = archive.messages(&id, latest).await.unwrap();
        now.sort_by(|one, other| one.id.cmp(&other.id));
        let expected = all.iter().map(|(.., now)| now);
        assert_eq!(now.iter().collect::<Vec<_>>(), expected.collect::<Vec<_>>());
        let updated = ["1", "2", "3", "4", "5", "6"].map(|message| ArchiveChange::MessageUpdated {
            conversation: id.clone(),
            id: MessageId::new(message),
        });
        assert_eq!(changes.next().await, Some(updated.to_vec()));
        assert_eq!(archive.import(rows).await.unwrap(), Imported::default());
    }

    // What this account sent has another ID on the phone that sent it. The
    // stamp still tells it from what a server sends around again, and who has
    // deleted it since is news to that phone.
    let archive = harness.open().await;
    let marks = Marks {
        stamp: Some("s".to_owned()),
        doubt: Some(Doubt::HandedOver),
        deleted_by_operator: true,
        deleted_by: vec![UserId::new("@one:usir.test")],
        claimed_by: vec![UserId::new("@another:usir.test")],
        ..Marks::default()
    };
    let from_server = with(event_message("a", "$1", 5, "$1"), marks.clone());
    let put = Mutation::PutConversation(conversation("a", 1));
    let insert = Mutation::InsertMessage(from_server);
    archive.commit(vec![put.clone(), insert]).await.unwrap();
    let own = event_message("a", "own", 4, "$1");
    archive.import(vec![ArchiveRow::Message(own.clone())]).await.unwrap();
    let id = ConversationId::new("a");
    let now = archive.messages(&id, Window::Latest { limit: 9 }).await.unwrap();
    let own = MessageRecord {
        id: MessageId::new("$1"),
        ..own
    };
    assert_eq!(now, [with(own, Marks { doubt: None, ..marks })]);

    // An admin has deleted it. The old phone has that from them, and this one
    // from the server.
    let archive = harness.open().await;
    let admin = vec![UserId::new("@admin:usir.test")];
    let marks = Marks {
        doubt: Some(Doubt::HandedOver),
        deleted_by: admin.clone(),
        ..Marks::default()
    };
    let insert = Mutation::InsertMessage(with(event_message("a", "$1", 5, "$1"), marks));
    archive.commit(vec![put.clone(), insert]).await.unwrap();
    let marks = Marks {
        claimed_by: admin,
        ..Marks::default()
    };
    let there = with(event_message("a", "own", 4, "$1"), marks);
    archive.import(vec![ArchiveRow::Message(there)]).await.unwrap();
    let now = archive.messages(&id, Window::Latest { limit: 9 }).await.unwrap();
    let by: Vec<_> = now.iter().map(MessageRecord::recalled_by).collect();
    assert_eq!(by, [Some(RecalledBy::Admin)]);

    // The old phone had not heard yet where the server has it.
    let archive = harness.open().await;
    let marks = Marks {
        sent_at: Some(Timestamp::from_millis(3)),
        doubt: Some(Doubt::HandedOver),
        ..Marks::default()
    };
    let from_server = with(event_message("a", "$1", 5, "$1"), marks.clone());
    let insert = Mutation::InsertMessage(from_server);
    archive.commit(vec![put, insert]).await.unwrap();
    let unplaced = Marks {
        unplaced: true,
        ..Marks::default()
    };
    let own = with(event_message("a", "own", 9, "$1"), unplaced);
    archive.import(vec![ArchiveRow::Message(own.clone())]).await.unwrap();
    let now = archive.messages(&id, Window::Latest { limit: 9 }).await.unwrap();
    let own = MessageRecord {
        id: MessageId::new("$1"),
        timestamp: Timestamp::from_millis(5),
        ..own
    };
    assert_eq!(now, [with(own, Marks { doubt: None, ..marks })]);
}
