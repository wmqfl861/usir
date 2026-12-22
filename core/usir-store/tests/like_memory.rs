// SPDX-License-Identifier: AGPL-3.0-only

//! Any sequence of commits gives the same answers, changes and errors in the
//! SQLCipher archive as in the one in memory, which the other modules are
//! tested with.

mod common;

use common::TestArchive;
use futures::{FutureExt, StreamExt};
use proptest::prelude::*;
use serde_json::{Value, json};
use usir_testkit::archive::MemoryArchive;
use usir_testkit::block_on;
use usir_types::archive::{ConversationKind, ConversationRecord, MessageRecord, Mutation, Window};
use usir_types::{Archive, ConversationId, EventId, MessageId, Result, RoomId, Timestamp, UserId};

/// Few of each, so that the mutations of a case meet the same rows. The
/// texts sort differently by byte, by code point and by locale, and have
/// what SQL's patterns would take for wildcards.
const CONVERSATIONS: [&str; 4] = ["b", "a", "Ä", "!room:hs1.usir.test"];
const MESSAGES: [&str; 6] = ["m1", "m10", "m2", "M2", "é", "\u{10ffff}"];
const KEYS: [&str; 9] = ["", "a", "a%", "a_", "a_b", "ab", "b", "é", "\u{10ffff}"];
const MODULES: [&str; 3] = ["dm", "dm2", "community"];

fn conversation_id() -> impl Strategy<Value = ConversationId> {
    prop::sample::select(&CONVERSATIONS[..]).prop_map(ConversationId::new)
}

fn message_id() -> impl Strategy<Value = MessageId> {
    prop::sample::select(&MESSAGES[..]).prop_map(MessageId::new)
}

fn key() -> impl Strategy<Value = String> {
    prop::sample::select(&KEYS[..]).prop_map(str::to_owned)
}

fn time() -> impl Strategy<Value = Timestamp> {
    prop_oneof![
        4 => -2..3_i64,
        1 => prop::sample::select(&[i64::MIN, i64::MAX][..]),
    ]
    .prop_map(Timestamp::from_millis)
}

fn json_value() -> impl Strategy<Value = Value> {
    prop_oneof![
        Just(Value::Null),
        any::<f64>()
            .prop_filter("finite, and not -0", |f| f.is_finite() && *f != 0.0)
            .prop_map(|f| json!(f)),
        any::<u64>().prop_map(|n| json!(n)),
        "\\PC{0,8}".prop_map(|text| json!({ "body": text, "a": [1, true] })),
        prop::sample::select(&["x", "y"][..]).prop_map(|text| json!(text)),
    ]
}

prop_compose! {
    fn conversation()(
        id in conversation_id(),
        direct in any::<bool>(),
        room in prop::option::of("[a-z]{1,3}"),
        last_activity in time(),
        data in json_value(),
    ) -> ConversationRecord {
        let kind = if direct { ConversationKind::Direct } else { ConversationKind::Channel };
        ConversationRecord { id, kind, room_id: room.map(RoomId::new), last_activity, data }
    }
}

prop_compose! {
    fn message()(
        conversation in conversation_id(),
        id in message_id(),
        sender in "[ab]",
        timestamp in time(),
        event_id in prop::option::of("[a-z]{1,3}"),
        content in json_value(),
    ) -> MessageRecord {
        MessageRecord {
            conversation, id, sender: UserId::new(sender), timestamp, event_id: event_id.map(EventId::new), content,
        }
    }
}

fn mutation() -> impl Strategy<Value = Mutation> {
    prop_oneof![
        4 => conversation().prop_map(Mutation::PutConversation),
        1 => conversation_id().prop_map(Mutation::DeleteConversation),
        6 => message().prop_map(Mutation::InsertMessage),
        4 => message().prop_map(Mutation::PutMessage),
        2 => (conversation_id(), message_id())
            .prop_map(|(conversation, id)| Mutation::DeleteMessage { conversation, id }),
        2 => (conversation_id(), 0..3_u32).prop_map(|(conversation, count)| Mutation::SetUnread { conversation, count }),
        2 => (key(), prop::option::of(json_value())).prop_map(|(key, value)| Mutation::SetSetting { key, value }),
        4 => (prop::sample::select(&MODULES[..]), key(), prop::option::of(prop::collection::vec(any::<u8>(), 0..2)))
            .prop_map(|(module, key, value)| Mutation::SetRecord { module: module.to_owned(), key, value }),
    ]
}

/// Every answer that an archive can give about these rows.
async fn everything(archive: &dyn Archive) -> Vec<String> {
    fn shown<T: std::fmt::Debug>(answer: Result<T>) -> String {
        match answer {
            Ok(answer) => format!("{answer:?}"),
            Err(err) => format!("{:?} {}", err.kind, err.code),
        }
    }
    let mut answers = vec![
        shown(archive.conversations().await),
        shown(archive.total_unread().await),
    ];
    for conversation in CONVERSATIONS.map(ConversationId::new) {
        answers.push(shown(archive.conversation(&conversation).await));
        answers.push(shown(archive.unread(&conversation).await));
        for limit in [0, 1, 3, usize::MAX] {
            answers.push(shown(archive.messages(&conversation, Window::Latest { limit }).await));
        }
        for anchor in MESSAGES.map(MessageId::new) {
            answers.push(shown(archive.message(&conversation, &anchor).await));
            for limit in [1, usize::MAX] {
                let (before, after) = (anchor.clone(), anchor.clone());
                answers.push(shown(
                    archive
                        .messages(&conversation, Window::Before { anchor: before, limit })
                        .await,
                ));
                answers.push(shown(
                    archive
                        .messages(&conversation, Window::After { anchor: after, limit })
                        .await,
                ));
            }
        }
    }
    for key in KEYS {
        answers.push(shown(archive.setting(key).await));
        for module in MODULES {
            answers.push(shown(archive.record(module, key).await));
            answers.push(shown(archive.records(module, key).await));
        }
    }
    answers
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 64, failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn any_commits_give_the_same_answers(commits in prop::collection::vec(prop::collection::vec(mutation(), 0..6), 1..16)) {
        block_on(async {
            let place = TestArchive::new();
            let mut sql = place.open().await.unwrap();
            let memory = MemoryArchive::new();
            let (mut sql_changes, mut memory_changes) = (sql.changes(), memory.changes());
            let half = commits.len() / 2;
            for (n, commit) in commits.into_iter().enumerate() {
                if n == half {
                    // The file holds everything there is.
                    drop(sql);
                    sql = place.open().await.unwrap();
                    sql_changes = sql.changes();
                }
                let failure = |err: usir_types::UsirError| (err.kind, err.code);
                let answer = sql.commit(commit.clone()).await.map_err(failure);
                prop_assert_eq!(&answer, &memory.commit(commit).await.map_err(failure));
                prop_assert_eq!(sql_changes.next().now_or_never(), memory_changes.next().now_or_never());
                prop_assert_eq!(everything(&sql).await, everything(&memory).await);
            }
            Ok(())
        })?;
    }
}
