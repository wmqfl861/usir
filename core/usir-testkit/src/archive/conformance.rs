// SPDX-License-Identifier: AGPL-3.0-only

//! The archive conformance suite: [`MemoryArchive`](super::MemoryArchive)
//! and the SQLCipher archive must behave the same.
//!
//! Run it with [`archive_conformance_tests!`](crate::archive_conformance_tests)
//! and a harness that opens a new, empty archive for every case. A new case
//! is an `async fn` here plus its name in the macro.

use std::sync::Arc;

use async_trait::async_trait;
use futures::StreamExt;
use serde_json::json;
use usir_types::archive::{ArchiveChange, ConversationKind, ConversationRecord, MessageRecord, Mutation, Window};
use usir_types::{Archive, ConversationId, ErrorKind, MessageId, Timestamp, UserId};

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
            commit_is_all_or_nothing,
            unread_counts,
            settings_and_records,
            changes_follow_commits,
            delete_conversation_removes_its_messages,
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

fn ids(messages: &[MessageRecord]) -> Vec<&str> {
    messages.iter().map(|m| m.id.as_str()).collect()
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
            Mutation::SetRecord {
                module: "dm".into(),
                key: "peer/!r1".into(),
                value: Some(vec![1]),
            },
            Mutation::SetRecord {
                module: "dm".into(),
                key: "peer/!r2".into(),
                value: Some(vec![2]),
            },
            Mutation::SetRecord {
                module: "dm".into(),
                key: "probe".into(),
                value: Some(vec![3]),
            },
            Mutation::SetRecord {
                module: "security".into(),
                key: "peer/!r1".into(),
                value: Some(vec![4]),
            },
        ])
        .await
        .unwrap();
    assert_eq!(changes.len(), 5);
    assert_eq!(
        archive.setting("privacy.never_use_server").await.unwrap(),
        Some(json!(true))
    );
    assert_eq!(archive.record("dm", "peer/!r1").await.unwrap(), Some(vec![1]));
    assert_eq!(
        archive.records("dm", "peer/").await.unwrap(),
        [("peer/!r1".to_owned(), vec![1]), ("peer/!r2".to_owned(), vec![2])]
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
                key: "probe".into(),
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
                key: "probe".into()
            },
        ]
    );
    assert_eq!(archive.setting("privacy.never_use_server").await.unwrap(), None);
    assert_eq!(archive.record("security", "peer/!r1").await.unwrap(), Some(vec![4]));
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

/// Deleting a conversation removes its messages and unread count.
pub async fn delete_conversation_removes_its_messages(harness: &dyn ArchiveHarness) {
    let archive = harness.open().await;
    let c = ConversationId::new("c");
    archive
        .commit(vec![
            Mutation::PutConversation(conversation("c", 1)),
            Mutation::InsertMessage(message("c", "m1", 1, "hi")),
            Mutation::SetUnread {
                conversation: c.clone(),
                count: 2,
            },
        ])
        .await
        .unwrap();
    let changes = archive
        .commit(vec![Mutation::DeleteConversation(c.clone())])
        .await
        .unwrap();
    assert_eq!(changes, [ArchiveChange::ConversationDeleted { id: c.clone() }]);
    assert_eq!(archive.message(&c, &MessageId::new("m1")).await.unwrap(), None);
    assert_eq!(archive.total_unread().await.unwrap(), 0);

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
