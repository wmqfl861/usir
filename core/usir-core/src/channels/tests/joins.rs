// SPDX-License-Identifier: AGPL-3.0-only

//! How much a phone has of a channel that it comes into.

use usir_types::matrix::ReplacedState;

use super::*;

const HISTORY_OFF: Option<Start> = Some(Start::Joined(SinceJoinedReason::HistoryOff));
const NO_KEYS: Option<Start> = Some(Start::Joined(SinceJoinedReason::WithoutHistoryKeys));

fn history_off() -> Vec<StateEvent> {
    let hidden = json!({ "history_visibility": "joined" });
    vec![StateEvent::new("m.room.history_visibility", hidden)]
}

#[tokio::test]
async fn a_new_phone_has_nothing_unread() {
    let community = Community::new(false).await;
    let bob = community.member("bob").await;
    community.let_in("alice");
    bob.says("one").await;
    bob.says("two").await;
    let alice = community.phone("alice").await;
    assert!(alice.channels.is_new().await.unwrap());
    alice.sync().await;
    assert!(!alice.channels.is_new().await.unwrap());
    assert_eq!(alice.stands().await, stand(&["…"], 0, None));

    alice.channels.fetch_older(&community.room).await.unwrap();
    let all = stand(&["one", "two"], 0, Some(Start::Beginning));
    assert_eq!(alice.stands().await, all);
    alice.channels.fetch_older(&community.room).await.unwrap();
    assert_eq!(alice.stands().await, all);
    let asked = community.server.pages_of(&community.room, &alice.me).unwrap();
    assert_eq!(asked.len(), 1);

    bob.says("three").await;
    alice.sync().await;
    let all = stand(&["one", "two", "three"], 1, Some(Start::Beginning));
    assert_eq!(alice.stands().await, all);
}

#[tokio::test]
async fn whoever_comes_in_gets_what_is_for_them() {
    // The gap is there as long as there is something to ask for.
    for (encrypted, state, start, older) in [
        (false, Vec::new(), None, "before"),
        (false, history_off(), HISTORY_OFF, ""),
        (true, Vec::new(), NO_KEYS, ""),
        (true, history_off(), HISTORY_OFF, ""),
    ] {
        let community = Community::with(encrypted, "chat", state).await;
        let bob = community.member("bob").await;
        bob.says("before").await;
        let alice = community.member("alice").await;
        bob.says("after").await;
        alice.sync().await;
        let gap: &[&str] = if start.is_none() { &["…"] } else { &[] };
        assert_eq!(alice.stands().await, stand(&[gap, &["after"]].concat(), 1, start));

        alice.channels.fetch_older(&community.room).await.unwrap();
        let asked = community.server.pages_of(&community.room, &alice.me).unwrap();
        let shown = match start {
            None => stand(&[older, "after"], 1, Some(Start::Beginning)),
            Some(_) => stand(&["after"], 1, start),
        };
        assert_eq!(alice.stands().await, shown);
        assert_eq!(asked.len(), usize::from(start.is_none()));
    }
}

#[tokio::test]
async fn an_invitation_brings_the_earlier_messages_along() {
    let community = Community::new(true).await;
    let bob = community.member("bob").await;
    bob.says("before").await;
    let alice = community.phone("alice").await;
    alice.matrix.bootstrap_cross_signing().await.unwrap();
    alice.sync().await;
    community.server.force_join(&community.space, &alice.me).unwrap();
    let since = Timestamp::from_millis(0);
    let invited = bob.matrix.invite_with_history(&community.room, &alice.me, since, None);
    invited.await.unwrap();
    alice.sync().await;
    assert_eq!(alice.stands().await, stand(&[], 0, None));
    alice.matrix.join(&community.room).await.unwrap();
    bob.says("after").await;
    alice.sync().await;
    assert_eq!(alice.stands().await, stand(&["…", "after"], 1, None));

    // Bob could have written that himself, whoever it is from.
    alice.channels.fetch_older(&community.room).await.unwrap();
    let all = stand(&["before, HandedOver", "after"], 1, Some(Start::Beginning));
    assert_eq!(alice.stands().await, all);
}

/// A sync shows what was before the account came as well.
#[tokio::test]
async fn what_was_before_goes_when_it_is_not_for_the_account() {
    let invited = ReplacedState {
        event_id: EventId::new("$invitation"),
        content: Some(json!({ "membership": "invite" })),
    };
    let by_server = json!({ "membership": "join", "org.usir.cause": { "v": 1, "event_id": "$cause" } });
    let joined = json!({ "membership": "join" });
    for (encrypted, state, content, replaces, start) in [
        (false, Vec::new(), &joined, None, Some(Start::Deleted)),
        (false, history_off(), &joined, Some(&invited), HISTORY_OFF),
        (true, Vec::new(), &joined, None, NO_KEYS),
        (true, Vec::new(), &joined, Some(&invited), Some(Start::Deleted)),
        // Whom the server joins has been in the community for long.
        (true, Vec::new(), &by_server, None, Some(Start::Deleted)),
    ] {
        let community = Community::with(encrypted, "chat", state).await;
        community.let_in("alice");
        let alice = community.phone("alice").await;
        alice.matrix.sync_once(Duration::ZERO).await.unwrap();
        alice.channels.has_begun().await.unwrap();
        let from = |event: RoomEvent, device: Option<&str>| RoomEvent {
            encryption: match encrypted {
                true => EventEncryption::Decrypted {
                    sender_device: device.map(Into::into),
                    sender_master_key: device.map(MasterKey::new),
                    room_key: RoomKeyId::new("key"),
                },
                false => EventEncryption::Plain,
            },
            ..event
        };
        let before = from(community.text("before", "bob"), None);
        let join = RoomEvent {
            state_key: Some(alice.me.to_string()),
            replaces: replaces.cloned(),
            ..community.event("join", "alice", "m.room.member", content.clone())
        };
        let after = from(community.text("after", "bob"), Some("BOB"));
        alice.hear_of(&[&before, &join, &after]).await;
        let handed_over = if encrypted { "before, HandedOver" } else { "before" };
        let shown = match start {
            Some(Start::Joined(_)) => stand(&["after"], 1, start),
            _ => stand(&[handed_over, "after"], 1, start),
        };
        assert_eq!(alice.stands().await, shown);
    }
}

/// Those who are in the community before there is the channel are in it from
/// its beginning.
#[tokio::test]
async fn a_new_channel_begins_with_its_founders() {
    let community = Community::with(true, "chat", history_off()).await;
    community.let_in("alice");
    let alice = community.phone("alice").await;
    let known = alice.matrix.sync_once(Duration::ZERO).await.unwrap();
    assert!(known.iter().any(|item| matches!(item, SyncItem::Gap { .. })));
    alice.channels.has_begun().await.unwrap();
    let state = |event: RoomEvent, key: &str| RoomEvent {
        state_key: Some(key.to_owned()),
        ..event
    };
    let creation = state(community.event("a", "usir-service", "m.room.create", json!({})), "");
    let encryption = json!({ "algorithm": "m.megolm.v1.aes-sha2" });
    let encryption = state(
        community.event("b", "usir-service", "m.room.encryption", encryption),
        "",
    );
    let join = community.event("c", "alice", "m.room.member", json!({ "membership": "join" }));
    let join = state(join, alice.me.as_str());
    alice.hear_of(&[&creation, &encryption, &join]).await;
    assert_eq!(alice.stands().await, stand(&[], 0, Some(Start::Beginning)));
}

#[tokio::test]
async fn whoever_comes_back_goes_on_where_they_were() {
    let community = Community::new(false).await;
    let (alice, bob) = (community.member("alice").await, community.member("bob").await);
    bob.says("one").await;
    alice.sync().await;
    alice.matrix.leave(&community.room).await.unwrap();
    alice.sync().await;
    bob.says("two").await;
    community.let_in("alice");
    bob.says("three").await;
    alice.sync().await;
    assert_eq!(alice.stands().await, stand(&["…", "one", "…", "three"], 1, None));

    let gap = alice.gap_after("one").await;
    alice.channels.fill_gap(&community.room, &gap).await.unwrap();
    assert_eq!(alice.stands().await, stand(&["…", "one", "two", "three"], 2, None));
    alice.channels.fetch_older(&community.room).await.unwrap();
    let all = stand(&["one", "two", "three"], 2, Some(Start::Beginning));
    assert_eq!(alice.stands().await, all);
}
