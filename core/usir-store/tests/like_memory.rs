// SPDX-License-Identifier: AGPL-3.0-only

//! Any sequence of commits and imports gives the same answers, changes and
//! errors in the SQLCipher archive as in the one in memory, which the other
//! modules are tested with.

mod common;

use common::TestArchive;
use futures::{FutureExt, StreamExt};
use proptest::prelude::*;
use serde_json::{Value, json};
use usir_testkit::archive::MemoryArchive;
use usir_testkit::block_on;
use usir_types::archive::{ArchiveRow, ConversationKind, ConversationRecord, MessageRecord, Mutation, Window};
use usir_types::{Archive, ConversationId, ErrorKind, EventId, MessageId, Result, RoomId, Timestamp, UserId};

/// Few of each, so that the mutations of a case meet the same rows. The
/// texts sort differently by byte, by code point and by locale, and have
/// what SQL's patterns would take for wildcards.
const CONVERSATIONS: [&str; 4] = ["b", "a", "Ä", "!room:hs1.usir.test"];
const MESSAGES: [&str; 6] = ["m1", "m10", "m2", "M2", "é", "\u{10ffff}"];
const KEYS: [&str; 9] = ["", "a", "a%", "a_", "a_b", "ab", "b", "é", "\u{10ffff}"];
/// What the keys start with: kinds that backup files take along, kinds that
/// they do not, one of these about conversations, and one that no archive
/// takes.
const RECORDS: [(&str, &str); 6] = [
    ("dm", "known/"),
    ("dm", "out/"),
    ("community", "space/"),
    ("community", "device/"),
    ("conversation", "draft/"),
    ("dm", "no_such/"),
];
const SETTINGS: [&str; 3] = ["privacy.", "device.", "no_such."];

fn conversation_id() -> impl Strategy<Value = ConversationId> {
    prop::sample::select(&CONVERSATIONS[..]).prop_map(ConversationId::new)
}

fn message_id() -> impl Strategy<Value = MessageId> {
    prop::sample::select(&MESSAGES[..]).prop_map(MessageId::new)
}

fn setting_key() -> impl Strategy<Value = String> {
    (prop::sample::select(&SETTINGS[..]), prop::sample::select(&KEYS[..]))
        .prop_map(|(prefix, key)| format!("{prefix}{key}"))
}

fn record_key() -> impl Strategy<Value = (String, String)> {
    (prop::sample::select(&RECORDS[..]), prop::sample::select(&KEYS[..]))
        .prop_map(|((module, prefix), key)| (module.to_owned(), format!("{prefix}{key}")))
}

fn bytes() -> impl Strategy<Value = Vec<u8>> {
    prop::collection::vec(any::<u8>(), 0..2)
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
        2 => (setting_key(), prop::option::of(json_value()))
            .prop_map(|(key, value)| Mutation::SetSetting { key, value }),
        4 => (record_key(), prop::option::of(bytes()))
            .prop_map(|((module, key), value)| Mutation::SetRecord { module, key, value }),
    ]
}

fn row() -> impl Strategy<Value = ArchiveRow> {
    prop_oneof![
        2 => conversation().prop_map(ArchiveRow::Conversation),
        4 => message().prop_map(ArchiveRow::Message),
        1 => (conversation_id(), 0..3_u32)
            .prop_map(|(conversation, count)| ArchiveRow::Unread { conversation, count }),
        1 => (setting_key(), json_value()).prop_map(|(key, value)| ArchiveRow::Setting { key, value }),
        1 => (record_key(), bytes()).prop_map(|((module, key), value)| ArchiveRow::Record { module, key, value }),
    ]
}

/// What happens to an archive in one step.
#[derive(Clone, Debug)]
enum Step {
    Commit(Vec<Mutation>),
    Import(Vec<ArchiveRow>),
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        3 => prop::collection::vec(mutation(), 0..6).prop_map(Step::Commit),
        1 => prop::collection::vec(row(), 0..8).prop_map(Step::Import),
    ]
}

/// What a step answers, as far as archives must agree on it.
async fn take(archive: &dyn Archive, step: Step) -> std::result::Result<String, (ErrorKind, String)> {
    let answer = match step {
        Step::Commit(mutations) => archive.commit(mutations).await.map(|changes| format!("{changes:?}")),
        Step::Import(rows) => archive.import(rows).await.map(|imported| format!("{imported:?}")),
    };
    answer.map_err(|err| (err.kind, err.code))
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
        for prefix in SETTINGS {
            answers.push(shown(archive.setting(&format!("{prefix}{key}")).await));
        }
        for (module, prefix) in RECORDS {
            let key = format!("{prefix}{key}");
            answers.push(shown(archive.record(module, &key).await));
            answers.push(shown(archive.records(module, &key).await));
        }
    }
    answers.push(shown(archive.records("dm", "").await));
    answers.push(shown(archive.export(None, usize::MAX).await));
    let mut last = None;
    while let Ok(rows) = archive.export(last.as_ref(), 3).await
        && let Some(row) = rows.last()
    {
        answers.push(format!("{rows:?}"));
        last = Some(row.clone());
    }
    answers
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 64, failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn any_steps_give_the_same_answers(steps in prop::collection::vec(step(), 1..16)) {
        block_on(async {
            let place = TestArchive::new();
            let mut sql = place.open().await.unwrap();
            let memory = MemoryArchive::new();
            let (mut sql_changes, mut memory_changes) = (sql.changes(), memory.changes());
            let half = steps.len() / 2;
            for (n, step) in steps.into_iter().enumerate() {
                if n == half {
                    // The file holds everything there is.
                    drop(sql);
                    sql = place.open().await.unwrap();
                    sql_changes = sql.changes();
                }
                prop_assert_eq!(take(&sql, step.clone()).await, take(&memory, step).await);
                prop_assert_eq!(sql_changes.next().now_or_never(), memory_changes.next().now_or_never());
                prop_assert_eq!(everything(&sql).await, everything(&memory).await);
            }
            Ok(())
        })?;
    }
}
