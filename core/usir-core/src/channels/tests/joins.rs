// SPDX-License-Identifier: AGPL-3.0-only

//! How much a phone has of a channel that it comes into.

use usir_types::matrix::{ReplacedState, TimelineGap};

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

/// `event` as it comes in a channel that is encrypted or not, from `device`,
/// or with a key from somebody else.
fn arrived(event: RoomEvent, encrypted: bool, device: Option<&str>) -> RoomEvent {
    RoomEvent {
        encryption: match encrypted {
            true => EventEncryption::Decrypted {
                sender_device: device.map(Into::into),
                sender_master_key: device.map(MasterKey::new),
                room_key: RoomKeyId::new("key"),
            },
            false => EventEncryption::Plain,
        },
        ..event
    }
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
        let before = arrived(community.text("before", "bob"), encrypted, None);
        let join = RoomEvent {
            state_key: Some(alice.me.to_string()),
            replaces: replaces.cloned(),
            ..community.event("join", "alice", "m.room.member", content.clone())
        };
        let after = arrived(community.text("after", "bob"), encrypted, Some("BOB"));
        alice.hear_of(&[&before, &join, &after]).await;
        let handed_over = if encrypted { "before, HandedOver" } else { "before" };
        let shown = match start {
            Some(Start::Joined(_)) => stand(&["after"], 1, start),
            _ => stand(&[handed_over, "after"], 1, start),
        };
        assert_eq!(alice.stands().await, shown);
    }
}

/// As soon as the phone knows the channel the user can write there, also while
/// the sync that brings it is not in the archive yet. The own server shows a
/// small channel from its beginning on.
#[tokio::test]
async fn the_user_can_be_faster_than_the_first_sync() {
    let beginning = Some(Start::Beginning);
    for (encrypted, has_gap, start) in [
        (false, false, beginning),
        (false, true, None),
        (true, false, NO_KEYS),
        (true, true, NO_KEYS),
    ] {
        for is_first in [false, true] {
            let community = Community::new(encrypted).await;
            community.let_in("alice");
            let alice = community.phone("alice").await;
            let came = alice.matrix.sync_once(Duration::ZERO).await.unwrap();
            if !is_first {
                alice.channels.has_begun().await.unwrap();
            }
            let creation = RoomEvent {
                state_key: Some(String::new()),
                ..community.event("creation", "usir-service", "m.room.create", json!({}))
            };
            let before = arrived(community.text("before", "bob"), encrypted, None);
            let join = RoomEvent {
                state_key: Some(alice.me.to_string()),
                ..community.event("join", "alice", "m.room.member", json!({ "membership": "join" }))
            };
            alice.channels.send(&alice.room, text("one")).await.unwrap();
            assert_eq!(alice.stands().await, stand(&["…", "one"], 0, None));
            let after = arrived(community.text("after", "bob"), encrypted, Some("BOB"));

            let is_its_gap = |item: &SyncItem| matches!(item, SyncItem::Gap { room_id, .. } if *room_id == alice.room);
            let begins = match has_gap {
                true => came.into_iter().find(is_its_gap).unwrap(),
                false => SyncItem::Timeline(creation),
            };
            let events = [before, join, after].map(SyncItem::Timeline);
            alice.hear(&[&[begins], &events[..]].concat()).await;
            let shown: &[&str] = match (encrypted, has_gap) {
                (true, _) => &["after", "one"],
                (false, true) => &["…", "before", "after", "one"],
                (false, false) => &["before", "after", "one"],
            };
            assert_eq!(alice.stands().await, stand(shown, u32::from(!is_first), start));
        }
    }
}

/// What the phone lacks of the time before the account left is still for the
/// account, unlike what the others said while it was away.
#[tokio::test]
async fn what_was_missing_stays_so_when_the_account_comes_back() {
    let community = Community::new(true).await;
    let (alice, bob) = (community.member("alice").await, community.member("bob").await);
    bob.says("one").await;
    alice.sync().await;
    bob.says("two").await;
    for _ in 0..12 {
        community.let_in("carol");
    }
    alice.sync().await;
    assert_eq!(alice.stands().await, stand(&["one", "…"], 1, NO_KEYS));

    alice.matrix.leave(&alice.room).await.unwrap();
    alice.sync().await;
    bob.says("away").await;
    community.let_in("alice");
    bob.says("three").await;
    alice.sync().await;
    assert_eq!(alice.stands().await, stand(&["one", "…", "three"], 1, NO_KEYS));
    alice.fills(&alice.gap_after("one").await).await;
    assert_eq!(alice.stands().await, stand(&["one", "two", "three"], 2, NO_KEYS));
}

/// Why there is nothing before the first message: that the account came back
/// says so only where nothing is left of the time before.
#[tokio::test]
async fn how_the_account_came_back_does_not_matter_behind_older_messages() {
    for (first, start) in [(Some("one"), Some(Start::Beginning)), (None, HISTORY_OFF)] {
        let community = Community::with(false, "chat", history_off()).await;
        community.let_in("alice");
        let alice = community.phone("alice").await;
        alice.matrix.sync_once(Duration::ZERO).await.unwrap();
        alice.channels.has_begun().await.unwrap();
        let hears = async |events: &[RoomEvent]| alice.hear_of(&events.iter().collect::<Vec<_>>()).await;
        let creation = RoomEvent {
            state_key: Some(String::new()),
            ..community.event("creation", "bob", "m.room.create", json!({}))
        };
        let mut events = vec![creation, community.alice_moves("came", "leave", "join")];
        events.extend(first.map(|body| community.text(body, "bob")));
        hears(&events).await;
        let mut has: Vec<&str> = first.into_iter().collect();
        let begins = Some(Start::Beginning);
        assert_eq!(alice.stands().await, stand(&has, has.len() as u32, begins));

        let left = community.alice_moves("left", "join", "leave");
        let is_back = community.alice_moves("is back", "leave", "join");
        hears(&[left, is_back, community.text("two", "bob")]).await;
        has.push("two");
        assert_eq!(alice.stands().await, stand(&has, has.len() as u32, start));
    }
}

impl Community {
    /// The membership of alice was `was` and is `is` from now on.
    pub(super) fn alice_moves(&self, id: &str, was: &str, is: &str) -> RoomEvent {
        let event = self.event(id, "alice", "m.room.member", json!({ "membership": is }));
        RoomEvent {
            state_key: Some(event.sender.to_string()),
            replaces: Some(ReplacedState {
                event_id: EventId::new(format!("$before {id}")),
                content: Some(json!({ "membership": was })),
            }),
            ..event
        }
    }
}

/// For a while after the account came into a channel its server may take it
/// for new there once more, and gives it the last events again: also how the
/// account was out of the channel before.
#[tokio::test]
async fn how_the_account_came_can_come_again() {
    for (encrypted, state, was, start) in [
        (false, Vec::new(), "leave", None),
        (false, history_off(), "leave", HISTORY_OFF),
        (true, Vec::new(), "leave", NO_KEYS),
        // The invitation has brought the keys along.
        (true, Vec::new(), "invite", None),
    ] {
        let community = Community::with(encrypted, "chat", state).await;
        community.let_in("alice");
        let alice = community.phone("alice").await;
        alice.matrix.sync_once(Duration::ZERO).await.unwrap();
        alice.channels.has_begun().await.unwrap();
        let own = |id: &str, was: &str, is: &str| community.alice_moves(id, was, is);
        let says = |body: &str| arrived(community.text(body, "bob"), encrypted, Some("BOB"));
        let hears = async |gap: &str, events: &[&RoomEvent]| {
            let gap = SyncItem::Gap {
                room_id: community.room.clone(),
                gap: TimelineGap::new(gap),
            };
            let events = events.iter().map(|event| SyncItem::Timeline((*event).clone()));
            alice.hear(&iter::once(gap).chain(events).collect::<Vec<_>>()).await;
        };
        let events = [
            &says("before"),
            &own("left", "join", "leave"),
            &own("invited", "leave", "invite"),
            &own("joined", was, "join"),
            &says("after"),
            &own("has another name", "join", "join"),
        ];
        hears("one", &events[..4]).await;
        alice.hear_of(&events[4..5]).await;
        let before: &[&str] = if start.is_none() { &["…", "before"] } else { &[] };
        let shown = stand(&[before, &["after"]].concat(), 1, start);
        assert_eq!(alice.stands().await, shown);
        for from in 0..4 {
            hears("another", &events[from..]).await;
            assert_eq!(alice.stands().await, shown, "{encrypted} {from}");
        }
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

    // The server gives what was before "one" along with "two".
    let gap = alice.gap_after("one").await;
    alice.channels.fill_gap(&community.room, &gap).await.unwrap();
    let all = stand(&["one", "two", "three"], 2, Some(Start::Beginning));
    assert_eq!(alice.stands().await, all);
}
